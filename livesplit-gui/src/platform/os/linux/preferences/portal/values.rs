//! Decode standard appearance and desktop-specific text-size preferences.
//!
//! Missing keys and unknown enum values use the portal's documented no-preference
//! semantics; wrong wire types keep the previous successful observation. This
//! module parses only the preference types exposed over the read-only portal.

use crate::{
    appearance::theme::{Contrast, Motion, TextScale},
    diagnostics,
    platform::desktop::preferences::Visual,
};
use std::collections::HashMap;
use zbus::zvariant::OwnedValue;

pub(crate) const NAMESPACE: &str = "org.freedesktop.appearance";
pub(crate) const GNOME: &str = "org.gnome.desktop.interface";
pub(crate) const KDE: &str = "org.kde.kdeglobals.General";
const GNOME_TEXT_SCALE: &str = "text-scaling-factor";
const KDE_FONT: &str = "font";
/// Plasma's default general font is 10 points. Express a configured point
/// size relative to that baseline to preserve the app's typography hierarchy.
const PLASMA_DEFAULT_POINTS: f64 = 10.0;
// GNOME defines this range for its accessibility multiplier. Plasma supplies
// a general-purpose font rather than a multiplier: bound that conversion so
// an extreme font cannot produce subpixel text or unbounded popup surfaces.
const MIN_TEXT_SCALE: f64 = 0.5;
const MAX_TEXT_SCALE: f64 = 3.0;
/// Qt's logical font-size conversion uses 96 logical pixels and 72 points
/// per inch, independently of the monitor's device pixel ratio.
const LOGICAL_PIXELS_PER_POINT: f64 = 96.0 / 72.0;
const MOTION: &str = "reduced-motion";
const CONTRAST: &str = "contrast";
// Both standardized enums assign one to the accessibility preference and zero
// to no preference. Unknown values also mean no preference, not a future mode.
const ACCESSIBILITY_PREFERENCE: u32 = 1;
const NO_PREFERENCE: u32 = 0;

pub(crate) type Settings = HashMap<String, HashMap<String, OwnedValue>>;

pub(crate) fn is_supported(namespace: &str, key: &str) -> bool {
    matches!(
        (namespace, key),
        (NAMESPACE, MOTION | CONTRAST) | (GNOME, GNOME_TEXT_SCALE) | (KDE, KDE_FONT)
    )
}

pub(crate) fn decode(settings: &Settings) -> Visual {
    Visual {
        text_scale: text_scale(settings),
        motion: read(settings, MOTION).map(|value| {
            if value == ACCESSIBILITY_PREFERENCE {
                Motion::Reduced
            } else {
                Motion::Full
            }
        }),
        contrast: read(settings, CONTRAST).map(|value| {
            if value == ACCESSIBILITY_PREFERENCE {
                Contrast::Increased
            } else {
                Contrast::Standard
            }
        }),
    }
}

fn text_scale(settings: &Settings) -> Option<TextScale> {
    // Plasma may also publish compatibility GTK settings. Its own general
    // font is authoritative when both are present.
    let scale = if let Some(font) = settings.get(KDE).and_then(|group| group.get(KDE_FONT)) {
        <&str>::try_from(font).ok().and_then(plasma_text_scale)
    } else if let Some(value) = settings
        .get(GNOME)
        .and_then(|group| group.get(GNOME_TEXT_SCALE))
    {
        f64::try_from(value)
            .ok()
            .filter(|factor| (MIN_TEXT_SCALE..=MAX_TEXT_SCALE).contains(factor))
            .and_then(TextScale::new)
    } else {
        return Some(TextScale::DEFAULT);
    };

    if scale.is_none() {
        diagnostics::report(format_args!("Invalid text size in Linux Settings portal"));
    }
    scale
}

fn plasma_text_scale(font: &str) -> Option<TextScale> {
    // QFont::toString stores family, pointSizeF, pixelSize, ... . A positive
    // pixel size takes precedence; a point-sized QFont uses -1 in that field.
    let mut fields = font.split(',').skip(1);
    let points = fields.next()?;
    let pixels = fields.next().and_then(|field| field.parse::<f64>().ok());
    let points = match pixels {
        Some(pixels) if pixels > 0.0 => pixels / LOGICAL_PIXELS_PER_POINT,
        _ => points.parse::<f64>().ok()?,
    };
    let factor = points / PLASMA_DEFAULT_POINTS;
    if !factor.is_finite() || factor <= 0.0 {
        return None;
    }
    TextScale::new(factor.clamp(MIN_TEXT_SCALE, MAX_TEXT_SCALE))
}

fn read(settings: &Settings, key: &str) -> Option<u32> {
    let Some(value) = settings
        .get(NAMESPACE)
        .and_then(|settings| settings.get(key))
    else {
        return Some(NO_PREFERENCE);
    };

    match u32::try_from(value) {
        Ok(value) => Some(value),
        Err(error) => {
            diagnostics::report(format_args!(
                "Invalid Linux appearance preference {key}: {error}"
            ));
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::platform::os::linux::preferences::portal::values::*;

    #[test]
    fn extreme_general_fonts_keep_plasma_controls_usable() {
        assert_eq!(
            plasma_text_scale("Family,72,-1"),
            TextScale::new(MAX_TEXT_SCALE)
        );
        assert_eq!(
            plasma_text_scale("Family,-1,1"),
            TextScale::new(MIN_TEXT_SCALE)
        );
        assert_eq!(plasma_text_scale("Family,-1,-1"), None);
    }

    #[test]
    fn text_scale_uses_available_desktop_units_independently_of_display_dpi() {
        use zbus::zvariant::Str;
        let mut settings = Settings::new();
        assert_eq!(text_scale(&settings), Some(TextScale::DEFAULT));
        settings.insert(
            GNOME.into(),
            HashMap::from([(GNOME_TEXT_SCALE.into(), OwnedValue::from(1.25_f64))]),
        );
        assert_eq!(text_scale(&settings), TextScale::new(1.25));
        settings.insert(
            KDE.into(),
            HashMap::from([(
                KDE_FONT.into(),
                OwnedValue::from(Str::from("Noto Sans,15,-1,5,50,0,0,0,0,0")),
            )]),
        );
        assert_eq!(text_scale(&settings), TextScale::new(1.5));
        // A 20 logical pixel QFont and a 15 point one are the same size.
        settings.get_mut(KDE).unwrap().insert(
            KDE_FONT.into(),
            OwnedValue::from(Str::from("Noto Sans,-1,20,5,50,0,0,0,0,0")),
        );
        assert_eq!(text_scale(&settings), TextScale::new(1.5));
        settings
            .get_mut(KDE)
            .unwrap()
            .insert(KDE_FONT.into(), OwnedValue::from(false));
        assert_eq!(text_scale(&settings), None);
        settings.remove(KDE);
        settings
            .get_mut(GNOME)
            .unwrap()
            .insert(GNOME_TEXT_SCALE.into(), OwnedValue::from(f64::NAN));
        assert_eq!(text_scale(&settings), None);
    }

    #[test]
    fn missing_and_unknown_keys_use_defaults_and_bad_types_fail_independently() {
        let defaults = Visual {
            text_scale: Some(TextScale::DEFAULT),
            motion: Some(Motion::Full),
            contrast: Some(Contrast::Standard),
        };

        assert_eq!(decode(&Settings::new()), defaults);
        let mut settings = Settings::from([(
            NAMESPACE.into(),
            HashMap::from([
                (MOTION.into(), OwnedValue::from(1_u32)),
                (CONTRAST.into(), OwnedValue::from(1_u32)),
            ]),
        )]);

        assert_eq!(
            decode(&settings),
            Visual {
                motion: Some(Motion::Reduced),
                text_scale: Some(TextScale::DEFAULT),
                contrast: Some(Contrast::Increased)
            }
        );

        settings
            .get_mut(NAMESPACE)
            .unwrap()
            .insert(MOTION.into(), OwnedValue::from(true));

        assert_eq!(
            decode(&settings),
            Visual {
                motion: None,
                text_scale: Some(TextScale::DEFAULT),
                contrast: Some(Contrast::Increased)
            }
        );

        settings
            .get_mut(NAMESPACE)
            .unwrap()
            .insert(MOTION.into(), OwnedValue::from(u32::MAX));
        settings
            .get_mut(NAMESPACE)
            .unwrap()
            .insert(CONTRAST.into(), OwnedValue::from(u32::MAX));
        assert_eq!(decode(&settings), defaults);
        assert!(!is_supported(NAMESPACE, "color-scheme"));
        assert!(!is_supported(NAMESPACE, "enable-animations"));
    }
}
