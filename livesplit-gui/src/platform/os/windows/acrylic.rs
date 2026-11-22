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

use crate::{
    WindowTheme, diagnostics,
    platform::{backend::NativeWindow, os::windows::WINDOWS_11_BUILD, windowing::NativeWindowOps},
};
use std::{ffi::c_void, mem};
use windows_sys::{
    Win32::{
        Foundation::ERROR_SUCCESS,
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

/// Windows 11 22H2 introduced the modern acrylic accent recipe.
const MODERN_ACRYLIC_BUILD: u32 = 22621;

/// `WINDOWCOMPOSITIONATTRIB::WCA_ACCENT_POLICY`.
const WCA_ACCENT_POLICY: u32 = 19;

/// `ACCENT_STATE::ACCENT_ENABLE_ACRYLICBLURBEHIND`.
const ACCENT_ENABLE_ACRYLICBLURBEHIND: u32 = 4;

/// With the acrylic accent state this bit selects the modern luminosity
/// blend on Windows 11 22H2 and later. Without it, saturated colors and
/// even neutral grays show through much more strongly than in Explorer.
const ACCENT_FLAG_ENABLE_MODERN_ACRYLIC_RECIPE: u32 = 2;

/// WinUI's `AcrylicBackgroundFillColorDefaultBrush` tints, packed for the
/// accent policy as `0xAABBGGRR`. Dark uses #2C2C2C at 15% opacity. Light
/// uses #FCFCFC at zero tint opacity: the compositor still applies the
/// luminosity blend, so colored backgrounds show through a bright surface.
/// See Microsoft's [acrylic theme resources](https://github.com/microsoft/microsoft-ui-xaml/blob/main/controls/dev/Materials/Acrylic/AcrylicBrush_themeresources.xaml).
const DARK_TINT: u32 = 0x262C_2C2C;
const LIGHT_TINT: u32 = 0x00FC_FCFC;

/// The modern accent composites grain over its tint. One sRGB step below
/// WinUI's dark tint matches Explorer over middle gray and white. Reducing
/// the alpha by one step as well keeps saturated red within two channel
/// levels of Explorer with either presenter.
const MODERN_DARK_TINT: u32 = 0x252B_2B2B;

/// Windows 10's legacy acrylic can disappear with a zero alpha byte. Use
/// the smallest representable tint there until Windows 10 support ends.
/// The [window-vibrancy implementation](https://github.com/tauri-apps/window-vibrancy/blob/dev/src/windows.rs)
/// documents the same accent-policy limitation.
const LEGACY_LIGHT_TINT: u32 = LIGHT_TINT | (1 << 24);

fn tint(theme: WindowTheme, build: u32) -> Option<u32> {
    if build < FIRST_ACRYLIC_BUILD {
        return None;
    }

    Some(match theme {
        WindowTheme::Dark if build >= MODERN_ACRYLIC_BUILD => MODERN_DARK_TINT,
        WindowTheme::Dark => DARK_TINT,
        WindowTheme::Light if build < WINDOWS_11_BUILD => LEGACY_LIGHT_TINT,
        WindowTheme::Light => LIGHT_TINT,
    })
}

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

/// Install the material at popup creation if Windows transparency effects are on.
pub(crate) fn install_if_enabled(window: &NativeWindow, theme: WindowTheme) -> bool {
    transparency_effects_enabled() && install(window, theme)
}

/// Put acrylic in `theme`'s tint behind `window`, returning whether it is
/// there. Calling it again retints the material.
pub(crate) fn install(window: &NativeWindow, theme: WindowTheme) -> bool {
    let Some(tint) = build_number().and_then(|build| tint(theme, build)) else {
        return false;
    };
    let installed = set_accent(window, theme, tint);
    if !installed {
        diagnostics::report(format_args!(
            "[popup] Cannot apply the {theme:?} acrylic accent"
        ));
    }
    installed
}

fn set_accent(window: &NativeWindow, theme: WindowTheme, tint: u32) -> bool {
    let Some(set_attribute) = composition_attribute_setter() else {
        return false;
    };

    // Set the same explicit theme on the native border and the software
    // presenter's hit-test pixels before applying the accent. A popup can
    // follow an app-specific theme even when Windows uses another one.
    window.set_theme(Some(theme));
    let mut accent = AccentPolicy {
        state: ACCENT_ENABLE_ACRYLICBLURBEHIND,
        flags: ACCENT_FLAG_ENABLE_MODERN_ACRYLIC_RECIPE,
        tint,
        animation: 0,
    };
    let mut attribute = CompositionAttribute {
        attribute: WCA_ACCENT_POLICY,
        data: (&mut accent as *mut AccentPolicy).cast(),
        size: mem::size_of::<AccentPolicy>(),
    };
    // SAFETY: The function has this signature since Windows 7; the HWND is
    // live and both structures outlive the synchronous call.
    unsafe { set_attribute(window.hwnd(), &mut attribute) != 0 }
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

#[cfg(test)]
mod tests {
    use crate::{WindowTheme, platform::os::windows::acrylic::*};

    #[test]
    fn acrylic_tints_follow_the_theme_and_legacy_alpha_support() {
        for theme in [WindowTheme::Dark, WindowTheme::Light] {
            assert_eq!(tint(theme, FIRST_ACRYLIC_BUILD - 1), None);
        }
        for build in [FIRST_ACRYLIC_BUILD, MODERN_ACRYLIC_BUILD - 1] {
            assert_eq!(
                tint(WindowTheme::Dark, build).unwrap().to_le_bytes(),
                [44, 44, 44, 38]
            );
        }
        assert_eq!(
            tint(WindowTheme::Dark, MODERN_ACRYLIC_BUILD)
                .unwrap()
                .to_le_bytes(),
            [43, 43, 43, 37]
        );
        assert_eq!(
            tint(WindowTheme::Light, WINDOWS_11_BUILD - 1)
                .unwrap()
                .to_le_bytes(),
            [252, 252, 252, 1]
        );
        assert_eq!(
            tint(WindowTheme::Light, WINDOWS_11_BUILD)
                .unwrap()
                .to_le_bytes(),
            [252, 252, 252, 0]
        );
    }
}
