//! Compile-time capabilities derived from the target platform.
//!
//! `native_text`: the platform's own text system edits every text box. The
//! retained editing engine (pointer selection, keyboard and IME editing, the
//! custom context menu and the Skia text body) is then not compiled at all, so
//! no code path can fall back to it. Shared code selects its editing backend
//! modules with this capability instead of naming operating systems. It must
//! match the platforms for which `platform::text_editor` selects a native
//! backend, which is macOS (AppKit's NSTextView and NSSecureTextField).

use std::env;

fn main() {
    // The result depends only on the target, so sources need no rerun.
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rustc-check-cfg=cfg(native_text)");

    // Build scripts run on the host, so the target comes from Cargo's
    // environment rather than from `cfg!`.
    if env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "macos") {
        println!("cargo::rustc-cfg=native_text");
    }
}
