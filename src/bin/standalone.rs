//! Standalone runner for the Hybrid Limiter.
//!
//! ## WASAPI period size
//! On Windows + WASAPI shared-mode the OS frequently delivers ~1056-sample
//! buffers regardless of what we request. nih-plug's standalone backend has a
//! debug assertion that panics whenever the delivered buffer is larger than
//! the configured period size. We inject `--period-size 2048` by default.
//!
//! ## DPI awareness (the root cause of the partial-WebView bug)
//! baseview calls `SetProcessDpiAwarenessContext` AFTER its own `CreateWindowExW`.
//! By that point our `Editor::spawn()` has already run and `GetClientRect`
//! returned DPI-virtualized coordinates (840x390 instead of 1260x585 physical).
//! WebView2 always interprets `SetBounds` in physical pixels, causing a mismatch.
//!
//! Fix: call `SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)`
//! at the very top of `main()`.

use nih_plug::prelude::*;

const DEFAULT_PERIOD_SIZE: &str = "2048";

/// Promote the process to Per-Monitor DPI Aware v2 before any window is created.
#[cfg(target_os = "windows")]
fn set_per_monitor_dpi_aware() {
    #[link(name = "user32")]
    extern "system" {
        fn SetProcessDpiAwarenessContext(value: *mut std::ffi::c_void) -> i32;
    }
    // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 == (HANDLE)(intptr_t)(-4)
    unsafe { SetProcessDpiAwarenessContext(-4isize as *mut std::ffi::c_void) };
}

/// Return the primary-monitor DPI scale. Call after set_per_monitor_dpi_aware().
#[cfg(target_os = "windows")]
fn detect_dpi_scale() -> f32 {
    #[link(name = "user32")]
    extern "system" {
        fn GetDpiForSystem() -> u32;
    }
    let dpi = unsafe { GetDpiForSystem() };
    (dpi as f32 / 96.0).max(1.0)
}

fn main() {
    // MUST be the very first thing in main, before any Win32 call.
    #[cfg(target_os = "windows")]
    set_per_monitor_dpi_aware();

    let mut args: Vec<String> = std::env::args().collect();

    // ── WASAPI period size ───────────────────────────────────────────────────
    let user_specified_period = args
        .iter()
        .any(|a| a == "-p" || a == "--period-size" || a.starts_with("--period-size="));

    if !user_specified_period {
        args.push("--period-size".to_string());
        args.push(DEFAULT_PERIOD_SIZE.to_string());
    }

    // ── DPI scale for baseview ───────────────────────────────────────────────
    // Inject the actual DPI scale so baseview creates the parent HWND at the
    // correct physical size before Editor::spawn() is called.
    #[cfg(target_os = "windows")]
    {
        let user_specified_dpi = args
            .iter()
            .any(|a| a == "--dpi-scale" || a.starts_with("--dpi-scale="));

        if !user_specified_dpi {
            let scale = detect_dpi_scale();
            args.push("--dpi-scale".to_string());
            args.push(format!("{:.4}", scale));
        }
    }

    nih_export_standalone_with_args::<hybrid_limiter::HybridLimiter, _>(args);
}
