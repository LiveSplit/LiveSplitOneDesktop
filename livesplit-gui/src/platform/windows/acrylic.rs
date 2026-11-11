//! The acrylic material behind popup windows, as Windows draws behind its
//! own menus and flyouts.
//!
//! This module only asks the compositor to blur and tint what lies behind a
//! window; it owns no window, presenter or content. The popup still paints
//! its rows on a transparent surface above the material, which DWM composites
//! over the blur.
//!
//! # Why the undocumented accent
//!
//! Windows 11's documented system backdrop (`DWMWA_SYSTEMBACKDROP_TYPE` with
//! the transient-window acrylic) only shows the material while the window is
//! active and falls back to a flat color otherwise. Tooltips, suggestion lists
//! and owner-focused menus never activate, so they would never show glass.
//! The `SetWindowCompositionAttribute` acrylic accent blurs regardless of
//! activation and has existed since Windows 10 1803, which also gives Windows
//! 10 the material. It is undocumented, so it is looked up at runtime and
//! every failure leaves the popup without a material, which its content then
//! replaces with its own opaque panel.
//!
//! The material is skipped when the user turned off transparency effects,
//! like the system's own acrylic, and before Windows 10 1803, whose accent
//! states do not include acrylic.

use crate::{WindowTheme, platform::win32::WindowHandle};
use std::{ffi::c_void, mem};
use windows_sys::{
    Win32::{
        Foundation::ERROR_SUCCESS,
        Graphics::Dwm::DwmSetWindowAttribute,
        System::{
            LibraryLoader::{GetModuleHandleW, GetProcAddress},
            Registry::{
                HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RRF_RT_REG_SZ,
                RegGetValueW,
            },
        },
    },
    core::{PCWSTR, s, w},
};

/// Windows 10 1803, the first build whose accent states include acrylic.
const FIRST_ACRYLIC_BUILD: u32 = 17134;

/// `WINDOWCOMPOSITIONATTRIB::WCA_ACCENT_POLICY`.
const WCA_ACCENT_POLICY: u32 = 19;

/// `ACCENT_STATE::ACCENT_ENABLE_ACRYLICBLURBEHIND`.
const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;

/// Accent flag that draws the tint across the whole window, not only
/// within a border the accent would otherwise add.
const ACCENT_FLAG_DRAW_ALL: u32 = 2;

/// The window's dark-mode preference, which themes the 1-pixel border DWM
/// draws around rounded Windows 11 windows.
const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;

/// Tints over the blur, as `0xAABBGGRR`. The accent sets the material's
/// brightness from the tint's lightness and keeps the hue of what lies
/// behind, much like the luminosity layer of Windows 11's own acrylic, so the
/// tint's color matters far more than its alpha. Measured against Explorer's
/// dark context menu, `#404040` at a low alpha lifts a dark wallpaper by the
/// same ~15 levels while keeping its color, and caps a white window behind
/// at a gray dark enough for white text (about 7:1). Light popups keep a
/// near-white tint at the same low alpha, so the backdrop's hue shows as
/// much as in dark popups.
const DARK_TINT: u32 = 0x2040_4040;
const LIGHT_TINT: u32 = 0x20F9_F9F9;

#[repr(C)]
struct AccentPolicy {
    state: u32,
    flags: u32,
    tint: u32,
    animation: u32,
}

#[repr(C)]
struct CompositionAttribute {
    attribute: u32,
    data: *mut c_void,
    size: usize,
}

type SetWindowCompositionAttribute =
    unsafe extern "system" fn(*mut c_void, *mut CompositionAttribute) -> i32;

/// Whether this system draws acrylic behind windows: Windows 10 1803 or
/// later, with transparency effects on. Reads two registry values, so call it
/// when a popup opens, not per frame.
pub(crate) fn available() -> bool {
    transparency_effects_enabled()
        && build_number().is_some_and(|build| build >= FIRST_ACRYLIC_BUILD)
}

/// Put acrylic in `theme`'s tint behind `window`, returning whether it is
/// there. Calling it again retints the material.
pub(crate) fn install(window: WindowHandle, theme: WindowTheme) -> bool {
    let Some(set_attribute) = composition_attribute_setter() else {
        return false;
    };

    let dark: i32 = (theme == WindowTheme::Dark).into();
    // SAFETY: The borrowed HWND is live on this UI thread; the attribute
    // buffer is alive and exactly as large as passed. An unsupported
    // attribute (before Windows 10 20H1) only leaves the border untinted.
    unsafe {
        DwmSetWindowAttribute(
            window.as_raw() as _,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&dark as *const i32).cast(),
            mem::size_of_val(&dark) as u32,
        );
    }

    let mut accent = AccentPolicy {
        state: ACCENT_ENABLE_ACRYLICBLURBEHIND,
        flags: ACCENT_FLAG_DRAW_ALL,
        tint: match theme {
            WindowTheme::Dark => DARK_TINT,
            WindowTheme::Light => LIGHT_TINT,
        },
        animation: 0,
    };
    let mut attribute = CompositionAttribute {
        attribute: WCA_ACCENT_POLICY,
        data: (&mut accent as *mut AccentPolicy).cast(),
        size: mem::size_of::<AccentPolicy>(),
    };
    // SAFETY: The function has this signature since Windows 7; the HWND is
    // live and both structures outlive the synchronous call.
    unsafe { set_attribute(window.as_raw() as _, &mut attribute) != 0 }
}

/// The undocumented `user32` export, if this Windows has it.
fn composition_attribute_setter() -> Option<SetWindowCompositionAttribute> {
    // SAFETY: user32 is loaded in every GUI process; looking up an export by
    // name has no other preconditions.
    let address = unsafe {
        let user32 = GetModuleHandleW(w!("user32.dll"));
        if user32.is_null() {
            return None;
        }
        GetProcAddress(user32, s!("SetWindowCompositionAttribute"))?
    };
    // SAFETY: The export has had this signature since it appeared, and the
    // function pointer types have the same size and calling convention.
    Some(unsafe {
        mem::transmute::<unsafe extern "system" fn() -> isize, SetWindowCompositionAttribute>(
            address,
        )
    })
}

/// The user's "Transparency effects" setting; on when it was never set.
fn transparency_effects_enabled() -> bool {
    registry_dword(
        HKEY_CURRENT_USER,
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
        w!("EnableTransparency"),
    )
    .is_none_or(|enabled| enabled != 0)
}

/// The OS build number, which unlike the version Windows reports to
/// applications is not capped for compatibility.
fn build_number() -> Option<u32> {
    let mut buffer = [0u16; 16];
    let mut size = mem::size_of_val(&buffer) as u32;
    // SAFETY: The buffer and size describe each other for the call.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),
            w!("CurrentBuildNumber"),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if status != ERROR_SUCCESS {
        return None;
    }

    let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    String::from_utf16(&buffer[..len]).ok()?.parse().ok()
}

fn registry_dword(
    key: windows_sys::Win32::System::Registry::HKEY,
    path: PCWSTR,
    name: PCWSTR,
) -> Option<u32> {
    let mut value = 0u32;
    let mut size = mem::size_of_val(&value) as u32;
    // SAFETY: The value and size describe each other for the call.
    let status = unsafe {
        RegGetValueW(
            key,
            path,
            name,
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&mut value as *mut u32).cast(),
            &mut size,
        )
    };
    (status == ERROR_SUCCESS).then_some(value)
}
