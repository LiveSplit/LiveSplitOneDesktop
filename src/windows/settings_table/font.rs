//! Font option labels/index mappings and normalization of supplied family names.
//!
//! Rows own font controls and bindings apply the mappings; no widgets or windows
//! are constructed here. Family lookup keeps an unavailable current family as an
//! explicit option. Callers supply available families and language; this module
//! does not discover fonts or look up a runtime. Family ordering and fixed
//! style/weight/stretch label-to-index mappings are independent of the host.

use super::{Label, Lang, SettingsFontStretch, SettingsFontStyle, SettingsFontWeight, tr};

pub(super) fn font_family_dropdown_items(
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

pub(super) fn font_style_labels(lang: Option<Lang>) -> Vec<&'static str> {
    vec![
        tr(Label::Normal, lang),
        tr(Label::Italic, lang),
        tr(Label::Oblique, lang),
    ]
}

pub(super) const fn font_style_index(style: SettingsFontStyle) -> usize {
    match style {
        SettingsFontStyle::Normal => 0,
        SettingsFontStyle::Italic => 1,
        SettingsFontStyle::Oblique => 2,
    }
}

pub(super) const fn font_style_from_index(index: usize) -> Option<SettingsFontStyle> {
    match index {
        0 => Some(SettingsFontStyle::Normal),
        1 => Some(SettingsFontStyle::Italic),
        2 => Some(SettingsFontStyle::Oblique),
        _ => None,
    }
}

pub(super) fn font_weight_labels(lang: Option<Lang>) -> Vec<&'static str> {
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

pub(super) const fn font_weight_index(weight: SettingsFontWeight) -> usize {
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

pub(super) const fn font_weight_from_index(index: usize) -> Option<SettingsFontWeight> {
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

pub(super) fn font_stretch_labels(lang: Option<Lang>) -> Vec<&'static str> {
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

pub(super) const fn font_stretch_index(stretch: SettingsFontStretch) -> usize {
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

pub(super) const fn font_stretch_from_index(index: usize) -> Option<SettingsFontStretch> {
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

    use super::font_family_dropdown_items;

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
