//! WebView-based plugin editor using `wry` 0.38.
//!
//! # Architecture
//!
//! ```text
//! DAW window (parent HWND / NSView)
//!   └── wry WebView child (fills plugin area)
//!         ├── React/TypeScript UI  ← Vite single-file bundle embedded as HTML
//!         └── JSON IPC channel
//!               JS → Rust : window.ipc.postMessage(json)  [wry injection]
//!               Rust → JS : webview.evaluate_script(...)  [poll response]
//! ```
//!
//! # Platform support
//!
//! | Platform | WebView backend  | Status       |
//! |----------|-----------------|--------------|
//! | Windows  | WebView2        | ✅ primary   |
//! | macOS    | WKWebView       | ✅           |
//! | Linux    | WebKitGTK (X11) | planned      |
//!
//! # raw-window-handle bridging
//!
//! nih-plug uses `raw-window-handle 0.5`; wry 0.38 uses `raw-window-handle 0.6`.
//! We extract the platform-specific handle directly from `ParentWindowHandle`
//! (an enum, not a trait object) and wrap it in a thin struct that implements
//! wry's `raw_window_handle::HasWindowHandle` (0.6).

use std::sync::{Arc, Mutex};

use nih_plug::prelude::{Editor, GuiContext, Params, ParamPtr, ParentWindowHandle};
use wry::raw_window_handle::{HasWindowHandle, HandleError, RawWindowHandle, WindowHandle};

use crate::dsp::metering::MeteringOutput;
use crate::params::LimiterParams;
use crate::ui::data::{GrHistoryData, SpectrumData};
use super::ipc::{InMessage, MeterPayload, ParamPayload};

// ─── Window sizes ─────────────────────────────────────────────────────────────

const BASE_WIDTH:  u32 = 840;
const BASE_HEIGHT: u32 = 390;

// ─── HTML payload ─────────────────────────────────────────────────────────────

// The React bundle is always embedded at compile time.
// Run `npm run build` in ui-frontend/ before building Rust to refresh the UI.
fn ui_html() -> &'static str {
    include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/ui-frontend/dist/index.html"
    ))
}

// ─── Parent window wrappers (rwh 0.5 enum → rwh 0.6 HasWindowHandle) ─────────

// ─── Windows DPI helper ──────────────────────────────────────────────────────

/// Returns the physical pixel size of a Win32 window's client area.
///
/// `SetBounds` on `ICoreWebView2Controller` uses the *physical* pixel
/// coordinate system (same as `SetWindowPos`/`GetClientRect`). Using the
/// logical logical size we store internally would give the wrong bounds on
/// hi-DPI displays where the DPI scale ≠ 1.0.
#[cfg(target_os = "windows")]
fn parent_physical_client_size(hwnd: isize) -> Option<(u32, u32)> {
    #[repr(C)]
    struct Rc { left: i32, top: i32, right: i32, bottom: i32 }

    #[link(name = "user32")]
    extern "system" {
        fn GetClientRect(hWnd: isize, lpRect: *mut Rc) -> i32;
    }

    let mut r = Rc { left: 0, top: 0, right: 0, bottom: 0 };
    let ok = unsafe { GetClientRect(hwnd, &mut r) };
    if ok != 0 {
        let w = (r.right  - r.left).max(0) as u32;
        let h = (r.bottom - r.top ).max(0) as u32;
        if w > 0 && h > 0 { Some((w, h)) } else { None }
    } else {
        None
    }
}

/// Thin wrapper around a Win32 HWND (as `isize`) that satisfies wry's
/// `HasWindowHandle` (raw-window-handle 0.6).
#[cfg(target_os = "windows")]
struct Win32Parent(isize);

#[cfg(target_os = "windows")]
impl HasWindowHandle for Win32Parent {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        use std::num::NonZeroIsize;
        use wry::raw_window_handle::Win32WindowHandle;
        let hwnd = NonZeroIsize::new(self.0).ok_or(HandleError::Unavailable)?;
        let mut h = Win32WindowHandle::new(hwnd);
        h.hinstance = None;
        // SAFETY: The HWND is valid for the lifetime of the plugin editor window.
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::Win32(h)) })
    }
}

/// Thin wrapper around a macOS NSView raw pointer for wry.
#[cfg(target_os = "macos")]
struct MacOsParent(*mut std::ffi::c_void);

#[cfg(target_os = "macos")]
impl HasWindowHandle for MacOsParent {
    fn window_handle(&self) -> Result<WindowHandle<'_>, HandleError> {
        use wry::raw_window_handle::AppKitWindowHandle;
        let ptr = std::ptr::NonNull::new(self.0).ok_or(HandleError::Unavailable)?;
        let h = AppKitWindowHandle::new(ptr);
        // SAFETY: The NSView pointer is valid for the lifetime of the editor.
        Ok(unsafe { WindowHandle::borrow_raw(RawWindowHandle::AppKit(h)) })
    }
}

// ─── ParamMap ─────────────────────────────────────────────────────────────────

type ParamMap = Arc<std::collections::HashMap<String, ParamPtr>>;

fn build_param_map(params: &LimiterParams) -> ParamMap {
    let map = params
        .param_map()
        .into_iter()
        .map(|(id, ptr, _path)| (id, ptr))
        .collect();
    Arc::new(map)
}

// ─── Editor struct ────────────────────────────────────────────────────────────

/// nih-plug `Editor` implementation backed by a wry WebView child window.
pub struct WebViewEditor {
    params:    Arc<LimiterParams>,
    metering:  Arc<MeteringOutput>,
    spectrum:  Arc<Mutex<triple_buffer::Output<SpectrumData>>>,
    gr_history:Arc<Mutex<triple_buffer::Output<GrHistoryData>>>,
    /// Current logical size (width, height). Updated on resize requests.
    size: Arc<Mutex<(u32, u32)>>,
}

impl WebViewEditor {
    pub fn new(
        params:     Arc<LimiterParams>,
        metering:   Arc<MeteringOutput>,
        spectrum:   Arc<Mutex<triple_buffer::Output<SpectrumData>>>,
        gr_history: Arc<Mutex<triple_buffer::Output<GrHistoryData>>>,
    ) -> Self {
        Self {
            params,
            metering,
            spectrum,
            gr_history,
            size: Arc::new(Mutex::new((BASE_WIDTH, BASE_HEIGHT))),
        }
    }
}

// SAFETY: All fields are Arc, Mutex, or atomics — sharing across threads is safe.
unsafe impl Send for WebViewEditor {}
unsafe impl Sync for WebViewEditor {}

// ─── Editor trait ─────────────────────────────────────────────────────────────

impl Editor for WebViewEditor {
    fn spawn(
        &self,
        parent: ParentWindowHandle,
        context: Arc<dyn GuiContext>,
    ) -> Box<dyn std::any::Any + Send> {
        use wry::{WebViewBuilder, Rect};

        let param_map   = build_param_map(&self.params);
        let metering    = Arc::clone(&self.metering);
        let spectrum    = Arc::clone(&self.spectrum);
        let gr_hist     = Arc::clone(&self.gr_history);
        let size_arc    = Arc::clone(&self.size);
        let ctx         = Arc::clone(&context);

        // Arc<Mutex<Option<WebView>>> — set after construction so the IPC closure
        // can call evaluate_script() on it without a deadlock.
        let webview_holder: Arc<Mutex<Option<wry::WebView>>> =
            Arc::new(Mutex::new(None));

        let wv_ipc  = Arc::clone(&webview_holder);
        let ctx_ipc = Arc::clone(&ctx);
        let pm_ipc  = Arc::clone(&param_map);

        let ipc_handler = move |req: wry::http::Request<String>| {
            let body = req.body().trim();
            let msg: InMessage = match serde_json::from_str(body) {
                Ok(m)  => m,
                Err(e) => {
                    eprintln!("[HybridLimiter] IPC parse error: {e}  body={body:?}");
                    return;
                }
            };

            match msg {
                InMessage::Init => {
                    let pp  = collect_params(&pm_ipc);
                    let js  = format!(
                        "window.__bridge && window.__bridge.onParams({})",
                        serde_json::to_string(&pp).unwrap_or_default()
                    );
                    if let Some(wv) = wv_ipc.lock().unwrap().as_ref() {
                        let _ = wv.evaluate_script(&js);
                    }
                }

                InMessage::BeginParam { id } => {
                    if let Some(&ptr) = pm_ipc.get(&id) {
                        // SAFETY: ptr is a valid ParamPtr from the same LimiterParams.
                        unsafe { ctx_ipc.raw_begin_set_parameter(ptr) };
                    }
                }
                InMessage::SetParam { id, normalized } => {
                    if let Some(&ptr) = pm_ipc.get(&id) {
                        // SAFETY: same.
                        unsafe { ctx_ipc.raw_set_parameter_normalized(ptr, normalized) };
                    }
                }
                InMessage::EndParam { id } => {
                    if let Some(&ptr) = pm_ipc.get(&id) {
                        // SAFETY: same.
                        unsafe { ctx_ipc.raw_end_set_parameter(ptr) };
                    }
                }

                InMessage::Resize { scale } => {
                    let new_w = ((BASE_WIDTH  as f32) * scale).round() as u32;
                    let new_h = ((BASE_HEIGHT as f32) * scale).round() as u32;
                    *size_arc.lock().unwrap() = (new_w, new_h);
                    ctx_ipc.request_resize();
                    if let Some(wv) = wv_ipc.lock().unwrap().as_ref() {
                        let _ = wv.set_bounds(Rect { x: 0, y: 0, width: new_w, height: new_h });
                    }
                }

                InMessage::ReqMeters => {
                    let payload = collect_meters(&metering, &spectrum, &gr_hist);
                    let js = format!(
                        "window.__bridge && window.__bridge.onMeter({})",
                        serde_json::to_string(&payload).unwrap_or_default()
                    );
                    if let Some(wv) = wv_ipc.lock().unwrap().as_ref() {
                        let _ = wv.evaluate_script(&js);
                    }
                }
            }
        };

        let (logical_w, logical_h) = *self.size.lock().unwrap();

        // Build the wry WebView as a child of the DAW's parent window.
        //
        // We serve the embedded HTML via a custom protocol ("hl://localhost/") rather
        // than NavigateToString(). This gives WebView2 a real origin, which:
        //   - Avoids CSP/CORS restrictions that apply to null-origin pages
        //   - Makes the IPC injection (window.ipc) work reliably
        //   - Is the recommended pattern for Tauri/wry production apps
        let html_bytes: &'static [u8] = ui_html().as_bytes();

        // Theme background colour (matches --bg-darkest: #141416).
        // Setting this here ensures the WebView shows our dark background
        // immediately while the page is loading, instead of a white flash.
        let bg: wry::RGBA = (20, 20, 22, 255);

        macro_rules! make_webview {
            ($wrapper:expr, $bounds:expr) => {{
                let wrapper = $wrapper;
                WebViewBuilder::new_as_child(&wrapper)
                    .with_bounds($bounds)
                    .with_background_color(bg)
                    .with_ipc_handler(ipc_handler)
                    .with_devtools(true)
                    .with_custom_protocol("hl".to_string(), move |_req| {
                        wry::http::Response::builder()
                            .header("Content-Type", "text/html; charset=utf-8")
                            .body(std::borrow::Cow::Borrowed(html_bytes))
                            .unwrap()
                    })
                    .with_url("hl://localhost/")
                    .build()
                    .expect("[HybridLimiter] Failed to create wry WebView")
            }};
        }

        let webview = match parent {
            #[cfg(target_os = "windows")]
            ParentWindowHandle::Win32Hwnd(hwnd) => {
                let (pw, ph) = parent_physical_client_size(hwnd as isize)
                    .unwrap_or((logical_w, logical_h));
                make_webview!(Win32Parent(hwnd as isize), Rect { x: 0, y: 0, width: pw, height: ph })
            }
            #[cfg(target_os = "macos")]
            ParentWindowHandle::AppKitNsView(ns_view) => {
                make_webview!(MacOsParent(ns_view), Rect { x: 0, y: 0, width: logical_w, height: logical_h })
            }
            other => {
                panic!("[HybridLimiter] Unsupported ParentWindowHandle variant: {other:?}")
            }
        };

        *webview_holder.lock().unwrap() = Some(webview);

        Box::new(WebViewGuard { _holder: webview_holder })
    }

    fn size(&self) -> (u32, u32) {
        *self.size.lock().unwrap()
    }

    fn set_scale_factor(&self, _factor: f32) -> bool {
        // DPI scaling is handled natively by the WebView runtime.
        false
    }

    fn param_value_changed(&self, _id: &str, _normalized_value: f32) {}
    fn param_modulation_changed(&self, _id: &str, _modulation_offset: f32) {}
    fn param_values_changed(&self) {}
}

// ─── Guard ────────────────────────────────────────────────────────────────────

/// Keeps the wry WebView alive until the DAW closes the editor window.
struct WebViewGuard {
    _holder: Arc<Mutex<Option<wry::WebView>>>,
}

// SAFETY: wry::WebView is Send on Windows and macOS.
unsafe impl Send for WebViewGuard {}

// ─── Meter collection ────────────────────────────────────────────────────────

fn collect_meters(
    metering:    &MeteringOutput,
    spectrum:    &Mutex<triple_buffer::Output<SpectrumData>>,
    _gr_history: &Mutex<triple_buffer::Output<GrHistoryData>>,
) -> MeterPayload {
    use std::sync::atomic::Ordering::Relaxed;
    fn af(a: &std::sync::atomic::AtomicU32) -> f32 {
        f32::from_bits(a.load(Relaxed))
    }

    let (pre_256, post_256, sr) = {
        let mut guard = spectrum.lock().unwrap();
        let data = guard.read();
        let n    = data.pre_magnitude_db.len();
        let step = (n / 256).max(1);
        let pre: Vec<f32>  = (0..256).map(|i| data.pre_magnitude_db[(i * step).min(n - 1)]).collect();
        let post: Vec<f32> = (0..256).map(|i| data.post_magnitude_db[(i * step).min(n - 1)]).collect();
        (pre, post, data.sample_rate)
    };

    let gr = af(&metering.gain_reduction_db);
    MeterPayload {
        gr_l: gr,
        gr_r: gr,
        lufs_m: af(&metering.lufs_m),
        lufs_s: af(&metering.lufs_s),
        lufs_i: af(&metering.lufs_i),
        lra:    af(&metering.lra),
        true_peak_dbtp: af(&metering.true_peak_dbtp),
        correlation:    af(&metering.correlation),
        crest_db:       af(&metering.crest_factor_db),
        spectrum_pre:  pre_256,
        spectrum_post: post_256,
        sample_rate: sr,
    }
}

// ─── Param collection ────────────────────────────────────────────────────────

fn collect_params(param_map: &ParamMap) -> ParamPayload {
    fn n(pm: &ParamMap, id: &str) -> f32 {
        pm.get(id)
          .map(|&ptr| {
              // SAFETY: ParamPtr is valid and stable for the plugin lifetime.
              unsafe { ptr.unmodulated_normalized_value() }
          })
          .unwrap_or(0.0)
    }
    ParamPayload {
        input_gain:        n(param_map, "input_gain"),
        threshold:         n(param_map, "threshold"),
        ceiling:           n(param_map, "ceiling"),
        lookahead_ms:      n(param_map, "lookahead_ms"),
        release_ms:        n(param_map, "release_ms"),
        character_amount:  n(param_map, "character_amount"),
        transient_link:    n(param_map, "transient_link"),
        release_link:      n(param_map, "release_link"),
        dc_removal:        n(param_map, "dc_removal"),
        release_mode:      n(param_map, "release_mode"),
        character_mode:    n(param_map, "character_mode"),
        character_routing: n(param_map, "character_routing"),
        style:             n(param_map, "style"),
        oversampling:      n(param_map, "oversampling"),
        stereo_mode:       n(param_map, "stereo_mode"),
        dither_mode:       n(param_map, "dither_mode"),
        routing_mode:      n(param_map, "routing_mode"),
    }
}
