//! Compile-time capabilities derived from the target platform.
//!
//! `native_text`: the platform's own text system edits every text box. The
//! retained editing engine (pointer selection, keyboard and IME editing, the
//! custom context menu and the portable text body) is then not compiled at all, so
//! no code path can fall back to it. Shared code selects its editing backend
//! modules with this capability instead of naming operating systems. It must
//! match the platforms for which `platform::text_editor` selects a native
//! backend, which is macOS (AppKit's NSTextView and NSSecureTextField).
//!
//! `skia_backend` / `direct2d_backend`: the graphics backend `graphics`
//! names. Exactly one is set. Windows draws with Direct2D and DirectWrite
//! unless the `skia-windows` feature asks for Skia; every other platform
//! draws with Skia, and the feature has no effect there.
//!
//! `winit_backend` / `win32_backend`: the windowing backend `platform::backend`
//! names. Exactly one is set. Windows uses the GUI's own Win32 backend; every
//! other platform uses winit. Code that only exists to feed winit (attribute
//! builders, winit-driven test harnesses) is gated on `winit_backend` rather
//! than on the target, so it says which backend it serves and stays correct
//! when another platform gets a native backend.

use std::env;

fn main() {
    // The result depends only on the target and the enabled features, which
    // Cargo already tracks, so sources need no rerun.
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rustc-check-cfg=cfg(native_text)");
    println!("cargo::rustc-check-cfg=cfg(native_scroll_regions)");
    println!("cargo::rustc-check-cfg=cfg(winit_backend)");
    println!("cargo::rustc-check-cfg=cfg(win32_backend)");
    println!("cargo::rustc-check-cfg=cfg(skia_backend)");
    println!("cargo::rustc-check-cfg=cfg(direct2d_backend)");

    // Build scripts run on the host, so the target comes from Cargo's
    // environment rather than from `cfg!`.
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();

    if target_os == "macos" {
        let document = "src/platform/os/macos/document/view.m";
        println!("cargo::rerun-if-changed={document}");
        cc::Build::new()
            .file(document)
            .flag("-fobjc-arc")
            .flag("-fblocks")
            .compile("lso_document");
        println!("cargo::rustc-cfg=native_text");
        // Only a compiled native region backend needs one frame to mount a
        // newly constructed viewport. Actual attachment can still be declined.
        println!("cargo::rustc-cfg=native_scroll_regions");
    }

    // Cargo exposes each enabled feature to the build script as an
    // environment variable.
    if target_os == "windows" && env::var_os("CARGO_FEATURE_SKIA_WINDOWS").is_none() {
        println!("cargo::rustc-cfg=direct2d_backend");
    } else {
        println!("cargo::rustc-cfg=skia_backend");
    }

    if target_os == "windows" {
        println!("cargo::rustc-cfg=win32_backend");
    } else {
        println!("cargo::rustc-cfg=winit_backend");
    }
}
