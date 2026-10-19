//! Build script — compiles the React/TypeScript UI before the Rust crate.
//!
//! In **release** builds (`cargo build --release`) the Vite bundle is built
//! and the resulting `ui-frontend/dist/index.html` is embedded via
//! `include_str!` in `src/ui/webview_editor.rs`.
//!
//! In **debug** builds the build script is a no-op: the Vite dev server
//! (`npm run dev`) serves the UI at `http://localhost:5173` instead, which
//! enables hot-module replacement during UI development.

use std::env;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let ui_dir       = manifest_dir.join("ui-frontend");
    let dist_dir     = ui_dir.join("dist");
    let dist_html    = dist_dir.join("index.html");

    // Tell cargo to re-run this script only when the UI source changes.
    println!("cargo:rerun-if-changed=ui-frontend/src");
    println!("cargo:rerun-if-changed=ui-frontend/index.html");
    println!("cargo:rerun-if-changed=ui-frontend/vite.config.ts");

    // Only build the frontend for release builds; dev uses the Vite dev server.
    let profile = env::var("PROFILE").unwrap_or_default();
    if profile == "debug" {
        // For debug builds, create a minimal placeholder if dist/index.html
        // doesn't exist yet, so the include_str! in webview_editor.rs compiles.
        if !dist_html.exists() {
            std::fs::create_dir_all(&dist_dir).ok();
            std::fs::write(
                &dist_html,
                "<!doctype html><html><body><p>Run <code>npm run build</code> in ui-frontend/ or start <code>npm run dev</code> for hot-reload.</p></body></html>",
            ).ok();
        }
        return;
    }

    // ── Release: ensure Node is available ──────────────────────────────────
    let npm = if cfg!(target_os = "windows") { "npm.cmd" } else { "npm" };

    // Install dependencies if node_modules is missing.
    if !ui_dir.join("node_modules").exists() {
        let status = Command::new(npm)
            .args(["install", "--prefer-offline"])
            .current_dir(&ui_dir)
            .status()
            .expect("Failed to run `npm install` — is Node.js installed?");
        assert!(status.success(), "`npm install` failed");
    }

    // Build the Vite bundle.
    let status = Command::new(npm)
        .args(["run", "build"])
        .current_dir(&ui_dir)
        .status()
        .expect("Failed to run `npm run build`");
    assert!(status.success(), "`npm run build` failed");

    assert!(
        dist_html.exists(),
        "Vite build finished but dist/index.html was not produced"
    );
}
