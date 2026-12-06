//! Retained font controls, value extraction and supplied family-name normalization.
//!
//! Rows own widget composition; this module constructs no widgets or windows.
//! Callers supply available families and language on the UI thread; this module
//! does not discover fonts or look up a runtime. Unavailable current families stay
//! explicit options. Disabling the override preserves its selections, and fixed
//! style/weight/stretch index mappings remain independent of the host.

use crate::{layout::fonts as layout_fonts, localization::Label, ui::settings_table::tr};
use livesplit_core::{
    Lang,
    settings::{
        Font as SettingsFont, FontStretch as SettingsFontStretch, FontStyle as SettingsFontStyle,
        FontWeight as SettingsFontWeight, Value,
    },
};
use livesplit_gui::{
    graphics::text::FamilyStyles,
    widgets::{DropdownHandle, SegmentedControlHandle},
};

/// Own font choices together so hiding the override cannot discard a draft or
/// re-enumerate installed fonts. Enumeration remains a bounded construction cost;
/// extraction only reads these retained handles, as it does for other settings.
#[derive(Clone)]
pub struct FontBinding {
    pub mode: SegmentedControlHandle,
    pub family: DropdownHandle,
    pub style: DropdownHandle,
    pub weight: DropdownHandle,
    pub stretch: DropdownHandle,
}

impl FontBinding {
    pub fn new(
        value: Option<&SettingsFont>,
        families: impl IntoIterator<Item = String>,
        lang: Lang,
    ) -> Self {
        let mode = SegmentedControlHandle::new(
            [tr(Label::DefaultFont, lang), tr(Label::CustomFont, lang)],
            usize::from(value.is_some()),
        );
        let font = value.cloned().unwrap_or_default();
        let family_items = font_family_dropdown_items(&font.family, families);

        // Start a new custom draft with a usable, portable family. An
        // existing override with an unspecified family retains its fallback.
        let preferred = if value.is_none() {
            layout_fonts::TEXT_FAMILY
        } else {
            &font.family
        };
        let selected = family_items
            .iter()
            .position(|item| !preferred.is_empty() && item == preferred);
        let family = DropdownHandle::new(family_items, selected);

        Self {
            mode,
            family,
            style: STYLES.dropdown(font.style, lang),
            weight: WEIGHTS.dropdown(font.weight, lang),
            stretch: STRETCHES.dropdown(font.stretch, lang),
        }
    }

    pub fn is_custom(&self) -> bool {
        self.mode.selected() == 1
    }

    /// The disabled mode has no active face. Preserve its draft without
    /// confusing a dormant selection with the face shown in either preview.
    pub fn selection_key(&self) -> Option<[Option<usize>; 4]> {
        self.is_custom().then(|| {
            [&self.family, &self.style, &self.weight, &self.stretch]
                .map(DropdownHandle::selected_index)
        })
    }

    pub fn display_name(&self, lang: Lang) -> String {
        if !self.is_custom() {
            return tr(Label::DefaultFont, lang).into();
        }
        self.family
            .selected_text()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| tr(Label::CustomFont, lang).into())
    }

    /// Both preview and persistence resolve the same retained face selection.
    pub fn selected_font(&self) -> Option<SettingsFont> {
        if !self.is_custom() {
            return None;
        }
        Some(SettingsFont {
            family: self.family.selected_text().unwrap_or_default(),
            style: STYLES.at(self.style.selected_index()?)?,
            weight: WEIGHTS.at(self.weight.selected_index()?)?,
            stretch: STRETCHES.at(self.stretch.selected_index()?)?,
        })
    }

    /// Query each axis independently. A fallback stretch must not make a
    /// family's real or synthesized weights look unavailable as well.
    pub fn describe_faces(&self, mut family: Option<FamilyStyles>, lang: Lang) {
        let hint = tr(Label::FontVariantUnavailable, lang);
        self.style.set_muted_options(hint, |i| {
            !family
                .as_mut()
                .zip(STYLES.at(i))
                .is_some_and(|(family, style)| family.supports_slant(layout_fonts::slant(style)))
        });
        self.weight.set_muted_options(hint, |i| {
            !family
                .as_mut()
                .zip(WEIGHTS.at(i))
                .is_some_and(|(family, weight)| {
                    family.supports_weight(i32::from(weight.to_u16()).into())
                })
        });
        self.stretch.set_muted_options(hint, |i| {
            !family
                .as_mut()
                .zip(STRETCHES.at(i))
                .is_some_and(|(family, stretch)| {
                    family.supports_width(layout_fonts::width(stretch))
                })
        });
    }

    pub fn current_value(&self, current: &Value) -> Option<Value> {
        let Value::Font(current) = current else {
            return None;
        };

        if !self.is_custom() {
            current.is_some().then_some(Value::Font(None))
        } else {
            let next = self.selected_font()?;

            (current.as_ref() != Some(&next)).then_some(Value::Font(Some(next)))
        }
    }
}

fn font_family_dropdown_items(
    current_family: &str,
    families: impl IntoIterator<Item = String>,
) -> Vec<String> {
    let mut families = families.into_iter().collect::<Vec<_>>();
    families.sort_unstable();
    families.dedup();

    if !current_family.is_empty() && !families.iter().any(|family| family == current_family) {
        families.insert(0, current_family.to_owned());
    }

    families
}

/// The choices of one face axis's dropdown, in dropdown order, each with the
/// text it shows. A choice's position is its position in the dropdown, so the
/// labels, the selection for a value and the value for a selection cannot
/// drift apart.
struct AxisChoices<T: 'static>(&'static [(T, Label)]);

impl<T: Copy + PartialEq> AxisChoices<T> {
    /// A dropdown over these choices with `current` selected.
    fn dropdown(&self, current: T, lang: Lang) -> DropdownHandle {
        let labels = self.0.iter().map(|&(_, label)| tr(label, lang));
        let selected = self.0.iter().position(|&(value, _)| value == current);

        DropdownHandle::new(labels, selected)
    }

    /// The value of the choice at `index`, if there is one.
    fn at(&self, index: usize) -> Option<T> {
        self.0.get(index).map(|&(value, _)| value)
    }
}

const STYLES: AxisChoices<SettingsFontStyle> = AxisChoices(&[
    (SettingsFontStyle::Normal, Label::Normal),
    (SettingsFontStyle::Italic, Label::Italic),
    (SettingsFontStyle::Oblique, Label::Oblique),
]);

const WEIGHTS: AxisChoices<SettingsFontWeight> = AxisChoices(&[
    (SettingsFontWeight::Thin, Label::Thin),
    (SettingsFontWeight::ExtraLight, Label::ExtraLight),
    (SettingsFontWeight::Light, Label::Light),
    (SettingsFontWeight::SemiLight, Label::SemiLight),
    (SettingsFontWeight::Normal, Label::Normal),
    (SettingsFontWeight::Medium, Label::Medium),
    (SettingsFontWeight::SemiBold, Label::SemiBold),
    (SettingsFontWeight::Bold, Label::Bold),
    (SettingsFontWeight::ExtraBold, Label::ExtraBold),
    (SettingsFontWeight::Black, Label::Black),
    (SettingsFontWeight::ExtraBlack, Label::ExtraBlack),
]);

const STRETCHES: AxisChoices<SettingsFontStretch> = AxisChoices(&[
    (SettingsFontStretch::UltraCondensed, Label::UltraCondensed),
    (SettingsFontStretch::ExtraCondensed, Label::ExtraCondensed),
    (SettingsFontStretch::Condensed, Label::Condensed),
    (SettingsFontStretch::SemiCondensed, Label::SemiCondensed),
    (SettingsFontStretch::Normal, Label::Normal),
    (SettingsFontStretch::SemiExpanded, Label::SemiExpanded),
    (SettingsFontStretch::Expanded, Label::Expanded),
    (SettingsFontStretch::ExtraExpanded, Label::ExtraExpanded),
    (SettingsFontStretch::UltraExpanded, Label::UltraExpanded),
]);

#[cfg(test)]
mod tests {
    //! Host-independent family-choice contracts; no discovery, widgets or runtime.

    use crate::{
        localization::Label,
        ui::settings_table::{
            bindings::font::{AxisChoices, STRETCHES, STYLES, WEIGHTS, font_family_dropdown_items},
            tr,
        },
    };
    use livesplit_core::{
        Lang,
        settings::{
            Font as SettingsFont, FontStretch as SettingsFontStretch,
            FontStyle as SettingsFontStyle, FontWeight as SettingsFontWeight,
        },
    };

    #[track_caller]
    fn assert_round_trips<T: Copy + PartialEq + std::fmt::Debug>(choices: &AxisChoices<T>) {
        for (index, &(value, label)) in choices.0.iter().enumerate() {
            let dropdown = choices.dropdown(value, Lang::German);
            assert_eq!(dropdown.selected_index(), Some(index));
            assert_eq!(
                dropdown.selected_text().as_deref(),
                Some(tr(label, Lang::German))
            );
            assert_eq!(choices.at(index), Some(value));
        }

        assert_eq!(choices.at(choices.0.len()), None);
    }

    #[test]
    fn every_face_choice_selects_itself_with_its_label() {
        assert_round_trips(&STYLES);
        assert_round_trips(&WEIGHTS);
        assert_round_trips(&STRETCHES);
    }

    #[test]
    fn the_default_face_is_selected_on_every_axis() {
        let font = SettingsFont::default();

        for selected in [
            STYLES.dropdown(font.style, Lang::English).selected_text(),
            WEIGHTS.dropdown(font.weight, Lang::English).selected_text(),
            STRETCHES
                .dropdown(font.stretch, Lang::English)
                .selected_text(),
        ] {
            assert_eq!(selected.as_deref(), Some(tr(Label::Normal, Lang::English)));
        }
    }

    #[test]
    fn faces_away_from_the_default_show_their_own_labels() {
        // Checked against the localization directly, since a table pairing a
        // value with a neighbor's label would still select itself.
        for (selected, label) in [
            (
                STYLES.dropdown(SettingsFontStyle::Oblique, Lang::English),
                Label::Oblique,
            ),
            (
                WEIGHTS.dropdown(SettingsFontWeight::SemiLight, Lang::English),
                Label::SemiLight,
            ),
            (
                STRETCHES.dropdown(SettingsFontStretch::SemiExpanded, Lang::English),
                Label::SemiExpanded,
            ),
        ] {
            assert_eq!(
                selected.selected_text().as_deref(),
                Some(tr(label, Lang::English))
            );
        }
    }

    #[test]
    fn supplied_families_are_sorted_and_deduplicated_with_existing_current_in_place() {
        let families = ["Zulu", "Alpha", "Middle", "Alpha", "Zulu"].map(String::from);

        assert_eq!(
            font_family_dropdown_items("Middle", families),
            ["Alpha", "Middle", "Zulu"]
        );
    }

    #[test]
    fn missing_current_family_is_retained_before_available_families() {
        assert_eq!(
            font_family_dropdown_items("Unavailable", [String::from("Available")]),
            ["Unavailable", "Available"]
        );

        assert_eq!(
            font_family_dropdown_items("Unavailable", []),
            ["Unavailable"]
        );
    }

    #[test]
    fn empty_current_family_adds_no_option_and_inventories_are_independent() {
        assert_eq!(
            font_family_dropdown_items("", [String::from("First")]),
            ["First"]
        );

        assert_eq!(
            font_family_dropdown_items("", [String::from("Second")]),
            ["Second"]
        );

        assert!(font_family_dropdown_items("", []).is_empty());
    }
}
