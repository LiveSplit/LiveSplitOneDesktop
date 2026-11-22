//! Decode only standardized appearance keys, preserving independent failures.
//!
//! Missing keys and unknown enum values use the portal's documented no-preference
//! semantics; wrong wire types keep the previous successful observation. This
//! module performs no native calls and does not inspect vendor-private settings.

use crate::{
    appearance::theme::{Contrast, Motion},
    diagnostics,
    platform::os::linux::preferences::cache::Observation,
};
use std::collections::HashMap;
use zbus::zvariant::OwnedValue;

pub(crate) const NAMESPACE: &str = "org.freedesktop.appearance";
const MOTION: &str = "reduced-motion";
const CONTRAST: &str = "contrast";
// Both standardized enums assign one to the accessibility preference and zero
// to no preference. Unknown values also mean no preference, not a future mode.
const ACCESSIBILITY_PREFERENCE: u32 = 1;
const NO_PREFERENCE: u32 = 0;

pub(crate) type Settings = HashMap<String, HashMap<String, OwnedValue>>;

pub(crate) fn is_supported(key: &str) -> bool {
    matches!(key, MOTION | CONTRAST)
}

pub(crate) fn decode(settings: &Settings) -> Observation {
    Observation {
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
    fn missing_and_unknown_keys_use_defaults_and_bad_types_fail_independently() {
        let defaults = Observation {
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
            Observation {
                motion: Some(Motion::Reduced),
                contrast: Some(Contrast::Increased)
            }
        );

        settings
            .get_mut(NAMESPACE)
            .unwrap()
            .insert(MOTION.into(), OwnedValue::from(true));

        assert_eq!(
            decode(&settings),
            Observation {
                motion: None,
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
        assert!(!is_supported("color-scheme"));
        assert!(!is_supported("enable-animations"));
    }
}
