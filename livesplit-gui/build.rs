//! Compile-time capabilities derived from the target platform.
//!
//! `native_text`: the platform's own text system edits every text box. The
//! retained editing engine (pointer selection, keyboard and IME editing, the
//! custom context menu and the Skia text body) is then not compiled at all, so
//! no code path can fall back to it. Shared code selects its editing backend
//! modules with this capability instead of naming operating systems. It must
//! match the platforms for which `platform::text_editor` selects a native
//! backend. No platform has one yet, so the capability is declared but never
//! set, and every platform builds the retained engine.

fn main() {
    // The result depends only on the target, so sources need no rerun.
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rustc-check-cfg=cfg(native_text)");
}
