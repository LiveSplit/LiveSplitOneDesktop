//! Boolean edits compare against each widget's effective value. A section uses
//! the module's published widget order. Expansion and draft publication belong
//! to its callers and have no bearing on which settings are descendants.

use livesplit_core::auto_splitting::settings::{Map, Value, WidgetKind};

/// Keep an untouched default implicit, but store a real edit even when the new
/// value equals the default. Module updates can change defaults in later runs.
pub fn change(stored: Option<&Value>, default: bool, enabled: bool) -> Option<Value> {
    let current = stored.and_then(Value::to_bool).unwrap_or(default);
    (enabled != current).then_some(Value::Bool(enabled))
}

/// Build one copy-on-write map for the entire edit. A missing or repurposed
/// heading is a no-op, as is an ambiguous key or a value every switch already has.
pub fn set_section<'a>(
    live: &Map,
    mut widgets: impl Iterator<Item = (&'a str, &'a WidgetKind)> + Clone,
    heading: &str,
    enabled: bool,
) -> Map {
    let mut next = live.clone();
    let Some((_, WidgetKind::Title { heading_level })) = widgets.find(|(key, _)| *key == heading)
    else {
        return next;
    };

    // The module API requires unique keys but accepts duplicate registrations.
    // Validate the target before writing, including collisions beyond this section.
    if widgets.clone().any(|(key, _)| key == heading) {
        return next;
    }

    for (key, kind) in widgets {
        match kind {
            WidgetKind::Title {
                heading_level: level,
            } if level <= heading_level => break,
            WidgetKind::Bool { default_value } => {
                if let Some(value) = change(live.get(key), *default_value, enabled) {
                    next.insert(key.into(), value);
                }
            }
            _ => {}
        }
    }

    next
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ambiguous_heading_keys_leave_both_sections_untouched() {
        let title = WidgetKind::Title { heading_level: 0 };
        let switch = WidgetKind::Bool {
            default_value: false,
        };
        let live = Map::new();
        for duplicate in [&title, &switch] {
            let widgets = [
                ("group", &title),
                ("first", &switch),
                ("peer", &title),
                ("group", duplicate),
                ("second", &switch),
            ];
            let result = set_section(&live, widgets.into_iter(), "group", true);
            assert!(live.is_unchanged(&result));
        }
    }

    #[test]
    fn edits_include_nested_switches_and_stop_at_peer_or_shallower_headings() {
        let off = WidgetKind::Bool {
            default_value: false,
        };
        let on = WidgetKind::Bool {
            default_value: true,
        };
        let outer = WidgetKind::Title { heading_level: 0 };
        let inner = WidgetKind::Title { heading_level: 3 };
        let widgets = [
            ("ungrouped", &off),
            ("parent", &outer),
            ("first", &off),
            ("child", &inner),
            ("second", &on),
            (
                "text",
                &WidgetKind::TextInput {
                    default_value: "value".into(),
                },
            ),
            (
                "file",
                &WidgetKind::FileSelect {
                    filters: Default::default(),
                },
            ),
            (
                "choice",
                &WidgetKind::Choice {
                    default_option_key: "a".into(),
                    options: Default::default(),
                },
            ),
            ("peer", &inner),
            ("third", &off),
            ("sibling", &outer),
            ("outside", &on),
        ];
        let mut original = Map::new();
        for key in ["text", "file", "choice", "unpublished"] {
            original.insert(key.into(), Value::String(key.into()));
        }

        let apply =
            |map, heading, enabled| set_section(map, widgets.iter().copied(), heading, enabled);
        let all_on = apply(&original, "parent", true);
        let mut expected = original.clone();
        for key in ["first", "third"] {
            expected.insert(key.into(), Value::Bool(true));
        }
        assert_eq!(all_on, expected);
        assert!(all_on.is_unchanged(&apply(&all_on, "parent", true)));

        let child_off = apply(&all_on, "child", false);
        expected.insert("second".into(), Value::Bool(false));
        assert_eq!(child_off, expected);
        let all_off = apply(&child_off, "parent", false);
        for key in ["first", "third"] {
            expected.insert(key.into(), Value::Bool(false));
        }
        assert_eq!(all_off, expected);
        for stale in ["missing", "first"] {
            assert!(all_off.is_unchanged(&apply(&all_off, stale, true)));
        }
    }
}
