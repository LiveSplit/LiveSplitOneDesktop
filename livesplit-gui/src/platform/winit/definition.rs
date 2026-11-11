//! Translation of the GUI's window descriptions into winit's attributes.
//!
//! This module owns how a [`WindowDefinition`] and the descriptive window
//! types become winit's `WindowAttributes`, levels, themes and icons, and how
//! winit reports a theme back. It deliberately does not own window creation or
//! the platform-specific attributes applied afterwards (`platform::window`),
//! nor popup attributes, which the popup runtime still builds itself.

use crate::{
    ResizeDirection, WindowButtons, WindowIcon, WindowLevel, WindowTheme,
    application::WindowDefinition, diagnostics, window::IconSource,
};
use winit::{
    icon::{Icon, RgbaIcon},
    window::{self as native, WindowAttributes},
};

/// The attributes for creating `definition`'s window. The runner adds the
/// presentation-dependent ones (transparency, theme, level, visibility).
pub(crate) fn window_attributes(definition: &WindowDefinition) -> WindowAttributes {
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

/// Windows executables carry icon resources; winit loads them by ordinal.
#[cfg(target_os = "windows")]
fn resource_icon(ordinal: u16) -> Result<Option<Icon>, String> {
    use winit::platform::windows::WinIcon;

    WinIcon::from_resource(ordinal, None)
        .map(|icon| Some(icon.into()))
        .map_err(|error| error.to_string())
}

/// Other platforms have no icon resources; such icons show nothing there.
#[cfg(not(target_os = "windows"))]
fn resource_icon(_ordinal: u16) -> Result<Option<Icon>, String> {
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::WindowKey;
    use dpi::{LogicalSize, Size};

    #[test]
    fn definitions_carry_their_chrome_into_winit() {
        let definition = WindowDefinition::new(WindowKey::new(1), "Title")
            .surface_size(LogicalSize::new(300.0, 200.0))
            .min_surface_size(LogicalSize::new(100.0, 50.0))
            .resizable(false)
            .decorations(false)
            .dialog(WindowKey::new(2));
        let attributes = window_attributes(&definition);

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

        assert!(window_attributes(&definition).window_icon.is_some());
    }

    #[test]
    fn themes_round_trip_through_winit() {
        for theme in [WindowTheme::Light, WindowTheme::Dark] {
            assert_eq!(window_theme(native_theme(theme)), theme);
        }
    }
}
