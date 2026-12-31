//! Translation of the GUI's window descriptions into winit's attributes.
//!
//! This module owns how window and popup specs, and the descriptive window
//! types, become winit's `WindowAttributes`, levels, themes and icons, and how
//! winit reports a theme back. It applies each OS's attribute policy
//! (`platform::window` and `platform::window::popup`) and presentation's creation-time
//! requirements. It deliberately does not own window creation, which belongs
//! to the event loop.

use crate::{
    ResizeDirection, WindowButtons, WindowDefinition, WindowIcon, WindowLevel, WindowTheme,
    diagnostics,
    host::window::{IconSource, anchor::PopupAnchor},
    platform::{
        backend::NativeWindow,
        window::{
            apply_platform_window_attributes, native_owner_window,
            popup::{
                apply_platform_popup_attributes,
                placement::{self, Area},
                popup_definition_attributes,
            },
        },
        windowing::{MonitorBounds, NativeWindowOps, PopupSpec, SurfaceRequirements, WindowSpec},
    },
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::{
    icon::{Icon, RgbaIcon},
    window::{self as native, WindowAttributes},
};

/// The attributes for creating an application window from `spec`, hidden
/// until the runner has set it up.
pub(crate) fn window_attributes(spec: &WindowSpec<'_>) -> WindowAttributes {
    let definition = spec.definition;
    let attributes = definition_attributes(definition)
        .with_transparent(spec.transparent)
        .with_theme(definition.theme.map(native_theme))
        .with_window_level(window_level(definition.window_level))
        .with_visible(false);
    let attributes = apply_platform_window_attributes(
        attributes,
        spec.owner.and_then(native_owner_window),
        definition.show_in_taskbar,
        definition.supports_fullscreen_modes,
    );

    // Presentation's requirements come last so they keep the owner, taskbar
    // and decoration options the platform policy set.
    with_surface_requirements(attributes, spec.surface)
}

/// The attributes for creating a popup from `spec` as a child of the window
/// with the `parent` handle.
pub(crate) fn popup_attributes(
    spec: &PopupSpec,
    owner: &NativeWindow,
) -> crate::GuiResult<WindowAttributes> {
    let parent = Some(owner.window_handle()?.as_raw());
    let attributes = apply_platform_popup_attributes(
        popup_placement_attributes(spec, parent, || (owner.scale_factor(), owner.popup_area())),
        spec.native_owner,
        parent,
    );

    Ok(with_surface_requirements(attributes, spec.surface))
}

/// A popup's placement, before attaching its native parent. Keeping that
/// boundary explicit lets tests inspect handle variants without ever passing
/// their synthetic tokens to native attachment or window creation.
pub(crate) fn popup_placement_attributes(
    spec: &PopupSpec,
    parent: Option<RawWindowHandle>,
    desktop: impl FnOnce() -> (f64, MonitorBounds),
) -> WindowAttributes {
    popup_definition_attributes(
        parent,
        || spec.wants_focus,
        || spec.logical_size,
        || spec.anchor,
        || {
            // X11 needs the owner's monitor to fit rectangle-anchored popups.
            // Point menus retain their window manager's placement.
            if !matches!(spec.anchor, PopupAnchor::Point(_)) {
                let (scale, monitor) = desktop();
                let area = monitor.known().map(|(origin, size)| Area {
                    left: origin.x,
                    top: origin.y,
                    right: origin.x.saturating_add_unsigned(size.width),
                    bottom: origin.y.saturating_add_unsigned(size.height),
                });
                placement::position(
                    spec.screen_position,
                    spec.anchor,
                    scale,
                    spec.logical_size.to_physical(scale),
                    area,
                )
            } else {
                spec.screen_position
            }
        },
        || spec.role,
    )
}

/// The platforms winit serves have no creation-time presentation
/// requirements; only Windows has one (no redirection bitmap for GPU windows),
/// and the Win32 backend applies it.
pub(crate) fn with_surface_requirements(
    attributes: WindowAttributes,
    _surface: SurfaceRequirements,
) -> WindowAttributes {
    attributes
}

/// The attributes `definition` itself describes.
fn definition_attributes(definition: &WindowDefinition) -> WindowAttributes {
    let mut attributes = WindowAttributes::default()
        .with_title(definition.title.clone())
        .with_resizable(definition.resizable)
        .with_decorations(definition.decorations)
        .with_enabled_buttons(buttons(definition.buttons))
        .with_window_icon(definition.icon.as_ref().and_then(icon));

    if let Some(size) = definition.surface_size {
        attributes = attributes.with_surface_size(size);
    }

    if let Some(size) = definition.min_surface_size {
        attributes = attributes.with_min_surface_size(size);
    }

    attributes
}

pub(crate) fn resize_direction(direction: ResizeDirection) -> native::ResizeDirection {
    match direction {
        ResizeDirection::East => native::ResizeDirection::East,
        ResizeDirection::North => native::ResizeDirection::North,
        ResizeDirection::NorthEast => native::ResizeDirection::NorthEast,
        ResizeDirection::NorthWest => native::ResizeDirection::NorthWest,
        ResizeDirection::South => native::ResizeDirection::South,
        ResizeDirection::SouthEast => native::ResizeDirection::SouthEast,
        ResizeDirection::SouthWest => native::ResizeDirection::SouthWest,
        ResizeDirection::West => native::ResizeDirection::West,
    }
}

pub(crate) fn window_level(level: WindowLevel) -> native::WindowLevel {
    match level {
        WindowLevel::Normal => native::WindowLevel::Normal,
        WindowLevel::AlwaysOnTop => native::WindowLevel::AlwaysOnTop,
    }
}

pub(crate) fn native_theme(theme: WindowTheme) -> native::Theme {
    match theme {
        WindowTheme::Light => native::Theme::Light,
        WindowTheme::Dark => native::Theme::Dark,
    }
}

pub(crate) fn window_theme(theme: native::Theme) -> WindowTheme {
    match theme {
        native::Theme::Light => WindowTheme::Light,
        native::Theme::Dark => WindowTheme::Dark,
    }
}

fn buttons(buttons: WindowButtons) -> native::WindowButtons {
    let mut native = native::WindowButtons::empty();
    native.set(
        native::WindowButtons::CLOSE,
        buttons.contains(WindowButtons::CLOSE),
    );
    native.set(
        native::WindowButtons::MINIMIZE,
        buttons.contains(WindowButtons::MINIMIZE),
    );
    native.set(
        native::WindowButtons::MAXIMIZE,
        buttons.contains(WindowButtons::MAXIMIZE),
    );
    native
}

/// Load an icon for a window being created. An icon that cannot be loaded is
/// reported and left out: the window still opens, just without it.
fn icon(icon: &WindowIcon) -> Option<Icon> {
    let result = match icon.source() {
        IconSource::Rgba {
            rgba,
            width,
            height,
        } => RgbaIcon::new(rgba.to_vec(), *width, *height)
            .map(|icon| Some(Icon::from(icon)))
            .map_err(|error| error.to_string()),
        IconSource::Resource(ordinal) => resource_icon(*ordinal),
    };

    result
        .inspect_err(|error| {
            diagnostics::report(format_args!("Cannot load the window icon: {error}"));
        })
        .ok()
        .flatten()
}

/// Only Windows executables carry icon resources, and the Win32 backend loads
/// those; on the platforms winit serves such icons show nothing.
fn resource_icon(_ordinal: u16) -> Result<Option<Icon>, String> {
    Ok(None)
}

#[cfg(test)]
mod tests {
    use crate::{WindowKey, platform::windowing::winit::definition::*};
    use dpi::{LogicalSize, Size};

    #[cfg(target_os = "macos")]
    use std::any::Any;
    #[cfg(target_os = "macos")]
    use winit::platform::macos::WindowAttributesMacOS;

    #[cfg(target_os = "macos")]
    #[track_caller]
    fn native_attributes(attributes: &WindowAttributes) -> &WindowAttributesMacOS {
        (attributes.platform.as_deref().unwrap() as &dyn Any)
            .downcast_ref::<WindowAttributesMacOS>()
            .unwrap()
    }

    // Check that only fullscreen-capable windows use panels at either window level.
    #[cfg(target_os = "macos")]
    #[test]
    fn only_windows_supporting_fullscreen_modes_use_panels_at_every_level() {
        for decorations in [true, false] {
            let ordinary =
                WindowDefinition::new(WindowKey::new(1), "Ordinary").decorations(decorations);
            assert!(!ordinary.supports_fullscreen_modes);
            assert!(definition_attributes(&ordinary).platform.is_none());
        }

        for level in [WindowLevel::Normal, WindowLevel::AlwaysOnTop] {
            let mut overlay =
                WindowDefinition::new(WindowKey::new(1), "Overlay").window_level(level);
            overlay.supports_fullscreen_modes = true;
            let attributes = apply_platform_window_attributes(
                definition_attributes(&overlay),
                None,
                true,
                overlay.supports_fullscreen_modes,
            );
            assert_eq!(
                native_attributes(&attributes),
                &WindowAttributesMacOS::default().with_panel(true)
            );
        }
    }

    // Check that enabling fullscreen modes preserves other native window options.
    #[cfg(target_os = "macos")]
    #[test]
    fn fullscreen_mode_support_preserves_other_native_options() {
        let requested = WindowAttributesMacOS::default().with_has_shadow(false);
        for overlay in [false, true] {
            let attributes = apply_platform_window_attributes(
                WindowAttributes::default().with_platform_attributes(Box::new(requested.clone())),
                None,
                true,
                overlay,
            );
            assert_eq!(
                native_attributes(&attributes),
                &requested.clone().with_panel(overlay)
            );
        }
    }

    #[test]
    fn definitions_carry_their_chrome_into_winit() {
        let definition = WindowDefinition::new(WindowKey::new(1), "Title")
            .surface_size(LogicalSize::new(300.0, 200.0))
            .min_surface_size(LogicalSize::new(100.0, 50.0))
            .resizable(false)
            .decorations(false)
            .dialog(WindowKey::new(2));
        let attributes = definition_attributes(&definition);

        assert_eq!(attributes.title, "Title");
        assert_eq!(
            attributes.surface_size,
            Some(Size::Logical(LogicalSize::new(300.0, 200.0)))
        );
        assert_eq!(
            attributes.min_surface_size,
            Some(Size::Logical(LogicalSize::new(100.0, 50.0)))
        );
        assert!(!attributes.resizable);
        assert!(!attributes.decorations);
        assert_eq!(attributes.enabled_buttons, native::WindowButtons::CLOSE);
        assert!(attributes.window_icon.is_none());
    }

    #[test]
    fn rgba_icons_reach_winit() {
        let icon = WindowIcon::from_rgba(vec![255; 2 * 2 * 4], 2, 2).unwrap();
        let definition = WindowDefinition::new(WindowKey::new(1), "Icon").icon(Some(icon));

        assert!(definition_attributes(&definition).window_icon.is_some());
    }

    #[test]
    fn themes_round_trip_through_winit() {
        for theme in [WindowTheme::Light, WindowTheme::Dark] {
            assert_eq!(window_theme(native_theme(theme)), theme);
        }
    }
}
