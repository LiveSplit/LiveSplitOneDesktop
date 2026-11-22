//! Retained font controls, value extraction and supplied family-name normalization.
//!
//! Rows own widget composition; this module constructs no widgets or windows.
//! Callers supply available families and language on the UI thread; this module
//! does not discover fonts or look up a runtime. Unavailable current families stay
//! explicit options. Disabling the override preserves its selections, and fixed
//! style/weight/stretch index mappings remain independent of the host.

use crate::{
    layout::fonts as layout_fonts,
    ui::windows::settings_table::{
        DropdownHandle, Label, Lang, SettingsFont, SettingsFontStretch, SettingsFontStyle,
        SettingsFontWeight, Value, tr,
    },
};

use livesplit_gui::{graphics::text::FamilyStyles, widgets::SegmentedControlHandle};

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
            style: DropdownHandle::new(font_style_labels(lang), Some(font_style_index(font.style))),
            weight: DropdownHandle::new(
                font_weight_labels(lang),
                Some(font_weight_index(font.weight)),
            ),
            stretch: DropdownHandle::new(
                font_stretch_labels(lang),
                Some(font_stretch_index(font.stretch)),
            ),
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
            style: font_style_from_index(self.style.selected_index()?)?,
            weight: font_weight_from_index(self.weight.selected_index()?)?,
            stretch: font_stretch_from_index(self.stretch.selected_index()?)?,
        })
    }

    /// Query each axis independently. A fallback stretch must not make a
    /// family's real or synthesized weights look unavailable as well.
    pub fn describe_faces(&self, mut family: Option<FamilyStyles>, lang: Lang) {
        let hint = tr(Label::FontVariantUnavailable, lang);
        self.style.set_muted_options(hint, |i| {
            !family
                .as_mut()
                .zip(font_style_from_index(i))
                .is_some_and(|(family, style)| family.supports_slant(layout_fonts::slant(style)))
        });
        self.weight.set_muted_options(hint, |i| {
            !family
                .as_mut()
                .zip(font_weight_from_index(i))
                .is_some_and(|(family, weight)| {
                    family.supports_weight(i32::from(weight.to_u16()).into())
                })
        });
        self.stretch.set_muted_options(hint, |i| {
            !family
                .as_mut()
                .zip(font_stretch_from_index(i))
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

fn font_style_labels(lang: Lang) -> Vec<&'static str> {
    vec![
        tr(Label::Normal, lang),
        tr(Label::Italic, lang),
        tr(Label::Oblique, lang),
    ]
}

const fn font_style_index(style: SettingsFontStyle) -> usize {
    match style {
        SettingsFontStyle::Normal => 0,
        SettingsFontStyle::Italic => 1,
        SettingsFontStyle::Oblique => 2,
    }
}

const fn font_style_from_index(index: usize) -> Option<SettingsFontStyle> {
    match index {
        0 => Some(SettingsFontStyle::Normal),
        1 => Some(SettingsFontStyle::Italic),
        2 => Some(SettingsFontStyle::Oblique),
        _ => None,
    }
}

fn font_weight_labels(lang: Lang) -> Vec<&'static str> {
    vec![
        tr(Label::Thin, lang),
        tr(Label::ExtraLight, lang),
        tr(Label::Light, lang),
        tr(Label::SemiLight, lang),
        tr(Label::Normal, lang),
        tr(Label::Medium, lang),
        tr(Label::SemiBold, lang),
        tr(Label::Bold, lang),
        tr(Label::ExtraBold, lang),
        tr(Label::Black, lang),
        tr(Label::ExtraBlack, lang),
    ]
}

const fn font_weight_index(weight: SettingsFontWeight) -> usize {
    match weight {
        SettingsFontWeight::Thin => 0,
        SettingsFontWeight::ExtraLight => 1,
        SettingsFontWeight::Light => 2,
        SettingsFontWeight::SemiLight => 3,
        SettingsFontWeight::Normal => 4,
        SettingsFontWeight::Medium => 5,
        SettingsFontWeight::SemiBold => 6,
        SettingsFontWeight::Bold => 7,
        SettingsFontWeight::ExtraBold => 8,
        SettingsFontWeight::Black => 9,
        SettingsFontWeight::ExtraBlack => 10,
    }
}

const fn font_weight_from_index(index: usize) -> Option<SettingsFontWeight> {
    match index {
        0 => Some(SettingsFontWeight::Thin),
        1 => Some(SettingsFontWeight::ExtraLight),
        2 => Some(SettingsFontWeight::Light),
        3 => Some(SettingsFontWeight::SemiLight),
        4 => Some(SettingsFontWeight::Normal),
        5 => Some(SettingsFontWeight::Medium),
        6 => Some(SettingsFontWeight::SemiBold),
        7 => Some(SettingsFontWeight::Bold),
        8 => Some(SettingsFontWeight::ExtraBold),
        9 => Some(SettingsFontWeight::Black),
        10 => Some(SettingsFontWeight::ExtraBlack),
        _ => None,
    }
}

fn font_stretch_labels(lang: Lang) -> Vec<&'static str> {
    vec![
        tr(Label::UltraCondensed, lang),
        tr(Label::ExtraCondensed, lang),
        tr(Label::Condensed, lang),
        tr(Label::SemiCondensed, lang),
        tr(Label::Normal, lang),
        tr(Label::SemiExpanded, lang),
        tr(Label::Expanded, lang),
        tr(Label::ExtraExpanded, lang),
        tr(Label::UltraExpanded, lang),
    ]
}

const fn font_stretch_index(stretch: SettingsFontStretch) -> usize {
    match stretch {
        SettingsFontStretch::UltraCondensed => 0,
        SettingsFontStretch::ExtraCondensed => 1,
        SettingsFontStretch::Condensed => 2,
        SettingsFontStretch::SemiCondensed => 3,
        SettingsFontStretch::Normal => 4,
        SettingsFontStretch::SemiExpanded => 5,
        SettingsFontStretch::Expanded => 6,
        SettingsFontStretch::ExtraExpanded => 7,
        SettingsFontStretch::UltraExpanded => 8,
    }
}

const fn font_stretch_from_index(index: usize) -> Option<SettingsFontStretch> {
    match index {
        0 => Some(SettingsFontStretch::UltraCondensed),
        1 => Some(SettingsFontStretch::ExtraCondensed),
        2 => Some(SettingsFontStretch::Condensed),
        3 => Some(SettingsFontStretch::SemiCondensed),
        4 => Some(SettingsFontStretch::Normal),
        5 => Some(SettingsFontStretch::SemiExpanded),
        6 => Some(SettingsFontStretch::Expanded),
        7 => Some(SettingsFontStretch::ExtraExpanded),
        8 => Some(SettingsFontStretch::UltraExpanded),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    //! Host-independent family-choice contracts; no discovery, widgets or runtime.

    use crate::ui::windows::settings_table::font::font_family_dropdown_items;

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
