//! Application language tables, explicit selection inputs and GUI label projections.
//!
//! Production OS observation belongs to platform/locale and composition injects its
//! lazy application-owned result. Table and label projections require resolved Lang;
//! selection owners resolve Automatic before calling them, without UI side effects.
//! Application preference propagation owns publication to GUI label contexts.

pub mod languages;

mod automatic_language;
pub mod hotkeys;
mod live_language;

use livesplit_core::Lang;
use livesplit_gui::{
    text_input::TextInputContextMenuLabels,
    widgets::{
        ColorMenuLabels, ColorPickerLabels, LinkMenuLabels, PresetColor, PresetNames,
        TextInputActionLabels,
    },
};

pub use automatic_language::AutomaticLanguage;
pub use live_language::{LanguageHandle, LiveLanguage};

pub const SUPPORTED_LANGUAGES: &[Lang] = &[
    Lang::English,
    Lang::Dutch,
    Lang::French,
    Lang::German,
    Lang::Italian,
    Lang::Portuguese,
    Lang::Polish,
    Lang::Russian,
    Lang::Spanish,
    Lang::BrazilianPortuguese,
    Lang::ChineseSimplified,
    Lang::ChineseTraditional,
    Lang::Japanese,
    Lang::Korean,
];

/// Build display choices in a resolved language; selection indices remain separate.
pub fn dropdown_items_for(lang: Lang) -> Vec<String> {
    let mut items = Vec::with_capacity(SUPPORTED_LANGUAGES.len() + 1);
    items.push(resolve(Label::Automatic, lang).to_owned());

    items.extend(
        SUPPORTED_LANGUAGES
            .iter()
            .map(|lang| lang.name().to_owned()),
    );

    items
}

pub fn dropdown_selected_index(lang: Option<Lang>) -> Option<usize> {
    match lang {
        None => Some(0),
        Some(lang) => SUPPORTED_LANGUAGES
            .iter()
            .position(|candidate| locale(*candidate) == locale(lang))
            .map(|index| index + 1),
    }
}

pub fn dropdown_lang(selected: Option<usize>) -> Option<Lang> {
    match selected {
        Some(0) | None => None,
        Some(index) => SUPPORTED_LANGUAGES.get(index.saturating_sub(1)).copied(),
    }
}

pub fn get_locale_opt(lang: Option<Lang>) -> Option<&'static str> {
    lang.map(locale)
}

pub fn from_locale_opt(locale: Option<&str>) -> Option<Lang> {
    locale.map(Lang::parse_locale)
}

/// A day in the Gregorian calendar, as the build metadata records a change.
///
/// The fields are not validated here. Callers must pass a real date: a month
/// from 1 to 12 and a day that exists in that month. The language modules
/// index their month names with `month - 1`, so another month panics. In
/// production every value comes from the build script, which derives it from
/// a real timestamp.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CalendarDate {
    pub year: i32,
    /// January is 1.
    pub month: u8,
    /// The first day of the month is 1.
    pub day: u8,
}

/// Format a date in the language's long date format. Most languages spell the
/// month out; others, such as Japanese, Chinese and Korean, write it as a
/// number, as their long form does.
pub fn long_date(lang: Lang, date: CalendarDate) -> String {
    let CalendarDate { year, month, day } = date;

    match lang {
        Lang::ChineseSimplified => languages::chinese_simplified::long_date(year, month, day),
        Lang::ChineseTraditional => languages::chinese_traditional::long_date(year, month, day),
        Lang::BrazilianPortuguese => languages::brazilian_portuguese::long_date(year, month, day),
        Lang::English => languages::english::long_date(year, month, day),
        Lang::Dutch => languages::dutch::long_date(year, month, day),
        Lang::French => languages::french::long_date(year, month, day),
        Lang::German => languages::german::long_date(year, month, day),
        Lang::Italian => languages::italian::long_date(year, month, day),
        Lang::Japanese => languages::japanese::long_date(year, month, day),
        Lang::Korean => languages::korean::long_date(year, month, day),
        Lang::Polish => languages::polish::long_date(year, month, day),
        Lang::Portuguese => languages::portuguese::long_date(year, month, day),
        Lang::Russian => languages::russian::long_date(year, month, day),
        Lang::Spanish => languages::spanish::long_date(year, month, day),
    }
}

pub const fn locale(lang: Lang) -> &'static str {
    match lang {
        Lang::ChineseSimplified => "zh-Hans",
        Lang::ChineseTraditional => "zh-Hant",
        Lang::Dutch => "nl",
        Lang::French => "fr",
        Lang::German => "de",
        Lang::Italian => "it",
        Lang::Japanese => "ja",
        Lang::Korean => "ko",
        Lang::Polish => "pl",
        Lang::Portuguese => "pt",
        Lang::BrazilianPortuguese => "pt-BR",
        Lang::Russian => "ru",
        Lang::Spanish => "es",
        Lang::English => "en",
    }
}

// FIXME: Every language module repeats the same `Label -> &str` match. That is
// good for compile-time coverage today, but it is also a lot of duplicate code
// and makes consistency checks such as ellipsis usage or hotkey-name wording
// manual. Move the source strings into typed translation tables or generated
// modules, while preserving the important property that adding a new `Label`
// fails the build until every language provides a translation.
#[derive(Clone, Copy)]
pub enum Label {
    SpeedrunComIntegration,
    Region,
    RegionDescription,
    Platform,
    PlatformDescription,
    UsesEmulator,
    UsesEmulatorDescription,
    SpeedrunComVariableTooltip,
    SpeedrunComIntegrationDescription,
    SpeedrunComLoadError,
    SpeedrunComLoadErrorRetry,
    Rules,
    // Complete sentence templates: each language owns conjunction, punctuation
    // and clause order for the entire combination, never translated fragments.
    RulesTimedWithoutLoads,
    RulesTimedWithGameTime,
    RulesRequireVideo,
    RulesTimedWithoutLoadsVideo,
    RulesTimedWithGameTimeVideo,
    LoadingSpeedrunCatalogue,
    LoadingSpeedrunGame,
    RetrySpeedrunCom,
    ChooseSpeedrunGame,
    SpeedrunGameNotFound,
    NoSpeedrunRules,
    LoadingRuleImages,
    RuleImagesError,
    OpenRulesLinkError,

    MenuFile,
    MenuCloseWindow,
    MenuEdit,
    MenuWindow,
    MenuAbout,
    MenuSettings,
    MenuQuit,
    MenuHide,
    MenuHideOthers,
    MenuShowAll,
    MenuServices,
    MenuMinimize,
    MenuZoom,
    MenuBringAllToFront,

    ActivateAutoSplitter,
    DeactivateAutoSplitter,
    AutoSplitterWebsite,
    UseLocalAutoSplitter,
    AutoSplitterUsingCached,
    AutoSplitterWebsiteFailed,
    LoadAutoSplitterCatalog,
    LoadingAutoSplitterCatalog,
    InstallingAutoSplitter,
    NoCompatibleAutoSplitters,
    AutoSplitterCatalogFailed,
    InvalidAutoSplitterDownload,
    AutoSplitterDataDirectoryUnavailable,
    InvalidAutoSplitterCatalog,
    AutoSplitter,
    AutoSplitterMenu,
    Apply,
    ChooseAutoSplitterTitle,
    WebAssemblyModules,
    AutoSplitterPathPlaceholder,
    AutoSplitterDefaultPlaceholder,
    ExpandSection,
    CollapseSection,
    EnableAll,
    DisableAll,
    ResetToDefaults,
    ApplySplitsFailedTitle,
    AutoSplitterFailedTitle,
    LoadConfiguredAutoSplitterFailed,
    LoadSelectedAutoSplitterFailed,
    UnloadAutoSplitterFailed,
    EmptySplitsError,
    SelectOption,
    FileTypePattern,
    AudioFiles,
    VideoFiles,
    TextFiles,
    FontFiles,
    Files,
    CreateGroup,
    RemoveGroup,
    SubsplitDisplayModeFlat,
    SubsplitDisplayModeCurrentGroupExpanded,
    SubsplitDisplayModeAllGroupsExpanded,

    Ok,
    Back,
    Forward,
    HistoryEmpty,
    HistoryBack,
    HistoryForward,
    HistoryBoth,
    Cancel,
    Yes,
    No,
    Undo,
    Redo,
    Cut,
    Copy,
    OpenLink,
    CopyLinkAddress,
    Paste,
    Delete,
    SelectAll,
    Settings,
    Language,
    LanguageDescription,
    Theme,
    ThemeDescription,
    ThemeLightMode,
    ThemeDarkMode,
    AlwaysOnTop,
    AlwaysOnTopDescription,
    SaveOnReset,
    SaveOnResetDescription,
    TheRunGgIntegration,
    TheRunGgIntegrationDescription,
    TheRunGgUploadKey,
    TheRunGgUploadKeyDescription,
    TheRunGgLiveTracking,
    TheRunGgLiveTrackingDescription,
    TheRunGgStatsUploading,
    TheRunGgStatsUploadingDescription,
    TheRunGgSetup,
    TheRunGgSetupFailed,
    ShowText,
    HideText,
    HardwareAcceleration,
    HardwareAccelerationDescription,
    RestartQuestionTitle,
    RestartQuestionDescription,
    RestartNow,
    Later,
    RestartFailed,
    GeneralHeading,
    HotkeysHeading,
    InvalidHotkeyTitle,
    InvalidHotkeyDescription,
    HotkeyAlreadyInUseDescription,
    ApplyHotkeysFailedTitle,
    SaveSettingsFailedTitle,
    SaveSettingsFailedDescription,
    LoadSettingsFailedTitle,
    LoadSettingsFailedDescription,
    SettingsRecoveryRequired,
    HotkeysUnavailableTitle,
    HotkeysUnavailableDescription,
    EnableGlobalHotkeys,
    HotkeyInputMonitoringRequired,
    HotkeyAccessibilityRequired,
    HotkeyPermissionRetryHelp,
    MainWindowTitle,
    TimerMenu,
    About,
    AboutVersionPrefix,
    AboutDescription,
    AboutViewSource,
    AboutRecentChanges,
    AboutContributors,
    OpenBrowserFailedTitle,
    SettingsWindowTitle,
    LayoutEditorTitle,
    SplitsEditorTitle,
    RunDetails,
    EditorActions,
    /// Spoken type of a named accessibility region, independent of its heading.
    RegionLandmarkType,
    EditWhileRunningError,
    StartTimer,
    Split,
    Pause,
    Resume,
    UndoSplit,
    Reset,
    UndoAllPauses,
    SkipSplit,
    CompareAgainst,
    RealTime,
    GameTime,
    Variables,
    AddVariable,
    NoVariables,
    AddVariablePrompt,
    CustomVariableTooltip,
    Splits,
    Layout,
    IgnoreMouseWhileRunning,
    IgnoreMouseWhileRunningDescription,
    Edit,
    New,
    Open,
    /// "Open" as the title of a submenu, without the ellipsis of an item that
    /// opens a dialog.
    OpenSubmenu,
    /// The item in the Open submenu that opens a file dialog.
    FromFile,
    Save,
    SaveAs,
    OpenSplitsTitle,
    OpenLayoutTitle,
    SaveSplitsTitle,
    SaveLayoutTitle,
    OpenSplitsFailedTitle,
    OpenLayoutFailedTitle,
    FileSavedAsDifferentType,
    SaveSplitsFailedTitle,
    SaveLayoutFailedTitle,
    UpdateTimesQuestionTitle,
    UpdateTimesQuestionDescription,
    SaveSplitsQuestionTitle,
    SaveSplitsQuestionDescription,
    SaveLayoutQuestionTitle,
    SaveLayoutQuestionDescription,
    LiveSplitSplits,
    LiveSplitLayouts,
    LiveSplitOneLayouts,
    AllFiles,
    Exit,
    AddComponent,
    MoveComponent,
    RemoveComponent,
    DuplicateComponent,
    MoveComponentUp,
    MoveComponentDown,
    ApplySettingsControls,
    Component,
    MainComponents,
    PaceAndComparisons,
    SegmentsAndStatistics,
    TextAndLayout,
    ComponentTitleDescription,
    ComponentSplitsDescription,
    ComponentTimerDescription,
    ComponentDetailedTimerDescription,
    ComponentCurrentComparisonDescription,
    ComponentCurrentPaceDescription,
    ComponentDeltaDescription,
    ComponentGraphDescription,
    ComponentPbChanceDescription,
    ComponentSegmentTimeDescription,
    ComponentPreviousSegmentDescription,
    ComponentPossibleTimeSaveDescription,
    ComponentSumOfBestDescription,
    ComponentTotalPlaytimeDescription,
    ComponentTextDescription,
    ComponentBlankSpaceDescription,
    RowDescription,
    ColumnDescription,
    ComponentCarouselDescription,
    ComponentSeparatorDescription,
    ComponentVariableDescription,
    Title,
    Graph,
    CurrentComparison,
    CustomVariableNoneAvailable,
    CustomVariableNoneAvailableTooltip,
    Text,
    Timer,
    DetailedTimer,
    SegmentTime,
    TotalPlaytime,
    CurrentPace,
    Delta,
    PbChance,
    PossibleTimeSave,
    PreviousSegment,
    SumOfBest,
    Row,
    Column,
    Carousel,
    BlankSpace,
    Separator,
    Rename,
    RenameComparison,
    CopyComparison,
    RemoveComparison,
    InsertAbove,
    InsertBelow,
    RemoveSegment,
    MoveUp,
    MoveDown,
    ComparisonsMenu,
    CleaningMenu,
    AddComparison,
    AddComparisonDescription,
    ImportComparison,
    ImportComparisonDescription,
    GenerateGoalComparison,
    GenerateGoalComparisonDescription,
    CopyComparisonDescription,
    ClearOnlyHistory,
    ClearOnlyHistoryDescription,
    ClearAllTimes,
    ClearAllTimesDescription,
    CleanSumOfBest,
    CleanSumOfBestDescription,
    SetSegmentIcon,
    RemoveSegmentIcon,
    SetIcon,
    RemoveIcon,
    AddComparisonPrompt,
    ComparisonAddError,
    ImportComparisonPrompt,
    GenerateGoalComparisonPrompt,
    GenerateGoalComparisonError,
    CopyComparisonPrompt,
    CopyComparisonError,
    NothingToCleanUp,
    CleanPrompt,
    Add,
    Import,
    Generate,
    CopyAction,
    ChooseGameIconTitle,
    ChooseSegmentIconTitle,
    NoGameIcon,
    Current,
    ComparisonNameInvalidOrExists,
    Game,
    Category,
    StartTimerAt,
    Attempts,
    InvalidTimerOffset,
    InvalidAttemptCount,
    EnterInteger,
    EnterUnsignedInteger,
    EnterSmallerInteger,
    EnterLargerInteger,
    InvalidSegmentTime,
    NewName,
    ComparisonName,
    NoSettingsAvailable,
    HotkeyButtonTooltip,
    ClearHotkey,
    IncreaseValue,
    DecreaseValue,
    ShowSuggestions,
    Automatic,
    Auto,
    Left,
    Center,
    Style,
    Weight,
    Stretch,
    PercentSuffix,
    FontPreview,
    FontVariantUnavailable,
    ImagePreview,
    ImagePreviewUnavailable,
    NotSpecified,
    CustomColor,
    DefaultFont,
    CustomFont,
    Brightness,
    Opacity,
    ColorPink,
    ColorPurple,
    ColorDeepPurple,
    ColorIndigo,
    ColorLightBlue,
    ColorCyan,
    ColorTeal,
    ColorLightGreen,
    ColorLime,
    ColorYellow,
    ColorAmber,
    ColorOrange,
    ColorDeepOrange,
    ColorBrown,
    ColorGrey,
    ColorBlueGrey,
    ColorBlack,
    ColorWhite,
    ColorRed,
    ColorGreen,
    ColorBlue,
    ColorHue,
    ColorSaturation,
    ColorAlpha,
    ColorValue,
    ColorHexCode,
    InvalidHexColor,
    ColorChannelRange,
    ColorFormat,
    PickScreenColor,
    CopyColor,
    ColorCopied,
    Blur,
    Normal,
    Italic,
    Oblique,
    Thin,
    ExtraLight,
    Light,
    SemiLight,
    Medium,
    SemiBold,
    Bold,
    ExtraBold,
    Black,
    ExtraBlack,
    UltraCondensed,
    ExtraCondensed,
    Condensed,
    SemiCondensed,
    SemiExpanded,
    Expanded,
    ExtraExpanded,
    UltraExpanded,
    GradientFill,
    RotateClockwise,
    RotateCounterclockwise,
    StartColor,
    EndColor,
    SwapColors,
    Transparent,
    Plain,
    Vertical,
    Horizontal,
    Alternating,
    Image,
    Seconds,
    Tenths,
    Hundredths,
    Milliseconds,
    Time,
    Variable,
    Empty,
    ComparisonTime,
    ComparisonSegmentTime,
    DontUpdate,
    DeltaOrSplitTime,
    SegmentDelta,
    SegmentDeltaOrSegmentTime,
    OnStartingSegment,
    Contextual,
    OnEndingSegment,
    FontFamilyPlaceholder,
    ChooseImage,
    ChangeImage,
    FailedToOpenImageTitle,
    FileChooserFailedTitle,
    FileFormat,
    FileChooserUnavailable,
    FileChooserInterrupted,
    FileChooserNotLocal,
    ChooseBackgroundImageTitle,
    DeltaPlain,
    DeltaVertical,
    DeltaHorizontal,
    SplitTime,
    BestSegment,
    SegmentName,
    GroupName,
    NumberedRow,
    Icon,
    IconDisplayModeHidden,
    IconDisplayModeBothRows,
    IconDisplayModeFirstRow,
    CopySuffix,
}

/// Look up a label in exactly the supplied table, without observing UI or OS state.
pub fn resolve(label: Label, lang: Lang) -> &'static str {
    match lang {
        Lang::BrazilianPortuguese => languages::brazilian_portuguese::resolve(label),
        Lang::ChineseSimplified => languages::chinese_simplified::resolve(label),
        Lang::ChineseTraditional => languages::chinese_traditional::resolve(label),
        Lang::Dutch => languages::dutch::resolve(label),
        Lang::French => languages::french::resolve(label),
        Lang::German => languages::german::resolve(label),
        Lang::Italian => languages::italian::resolve(label),
        Lang::Japanese => languages::japanese::resolve(label),
        Lang::Korean => languages::korean::resolve(label),
        Lang::Polish => languages::polish::resolve(label),
        Lang::Portuguese => languages::portuguese::resolve(label),
        Lang::Russian => languages::russian::resolve(label),
        Lang::Spanish => languages::spanish::resolve(label),
        Lang::English => languages::english::resolve(label),
    }
}

/// Project resolved language into the toolkit's caller-owned inline action names.
pub fn text_input_action_labels(lang: Lang) -> TextInputActionLabels {
    TextInputActionLabels {
        increment: resolve(Label::IncreaseValue, lang),
        decrement: resolve(Label::DecreaseValue, lang),
        suggestions: resolve(Label::ShowSuggestions, lang),
    }
}

/// Use the same Edit-menu verbs for every single-color swatch.
pub fn color_menu_labels(lang: Lang) -> ColorMenuLabels {
    ColorMenuLabels {
        copy: resolve(Label::Copy, lang),
        paste: resolve(Label::Paste, lang),
    }
}

/// Name a color picker's controls for assistive technology in `lang`.
pub fn color_picker_labels(lang: Lang) -> ColorPickerLabels {
    let label = |label| resolve(label, lang).to_owned();
    let range = |max| resolve(Label::ColorChannelRange, lang).replace("{max}", max);
    ColorPickerLabels {
        presets: PresetNames::new(|color| {
            label(match color {
                PresetColor::Red => Label::ColorRed,
                PresetColor::Pink => Label::ColorPink,
                PresetColor::Purple => Label::ColorPurple,
                PresetColor::DeepPurple => Label::ColorDeepPurple,
                PresetColor::Indigo => Label::ColorIndigo,
                PresetColor::Blue => Label::ColorBlue,
                PresetColor::LightBlue => Label::ColorLightBlue,
                PresetColor::Cyan => Label::ColorCyan,
                PresetColor::Teal => Label::ColorTeal,
                PresetColor::Green => Label::ColorGreen,
                PresetColor::LightGreen => Label::ColorLightGreen,
                PresetColor::Lime => Label::ColorLime,
                PresetColor::Yellow => Label::ColorYellow,
                PresetColor::Amber => Label::ColorAmber,
                PresetColor::Orange => Label::ColorOrange,
                PresetColor::DeepOrange => Label::ColorDeepOrange,
                PresetColor::Brown => Label::ColorBrown,
                PresetColor::Grey => Label::ColorGrey,
                PresetColor::BlueGrey => Label::ColorBlueGrey,
                PresetColor::Black => Label::ColorBlack,
                PresetColor::White => Label::ColorWhite,
            })
        }),
        red: label(Label::ColorRed),
        green: label(Label::ColorGreen),
        blue: label(Label::ColorBlue),
        hue: label(Label::ColorHue),
        saturation: label(Label::ColorSaturation),
        brightness: label(Label::Brightness),
        opacity: label(Label::Opacity),
        alpha: label(Label::ColorAlpha),
        value: label(Label::ColorValue),
        hex: label(Label::ColorHexCode),
        invalid_hex: label(Label::InvalidHexColor),
        invalid_rgb: range("255"),
        invalid_hue: range("360"),
        invalid_percentage: range("100"),
        format: label(Label::ColorFormat),
        eyedropper: label(Label::PickScreenColor),
        copy_color: label(Label::CopyColor),
        clipboard_menu: color_menu_labels(lang),
        color_copied: label(Label::ColorCopied),
        transparent: label(Label::Transparent),
    }
}

/// Resolve the same destination actions for every link surface.
pub fn link_menu_labels(lang: Lang) -> LinkMenuLabels {
    LinkMenuLabels {
        open: resolve(Label::OpenLink, lang),
        copy_address: resolve(Label::CopyLinkAddress, lang),
    }
}

/// Project every standard editing action from the supplied resolved language.
/// Resolving labels does not change the current application language or GUI context.
pub fn text_input_context_menu_labels(lang: Lang) -> TextInputContextMenuLabels {
    TextInputContextMenuLabels {
        undo: resolve(Label::Undo, lang).to_owned(),
        redo: resolve(Label::Redo, lang).to_owned(),
        cut: resolve(Label::Cut, lang).to_owned(),
        copy: resolve(Label::Copy, lang).to_owned(),
        paste: resolve(Label::Paste, lang).to_owned(),
        delete: resolve(Label::Delete, lang).to_owned(),
        select_all: resolve(Label::SelectAll, lang).to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use crate::localization::*;
    use livesplit_core::TimeSpan;
    use std::{fs, path::Path};

    #[test]
    fn finder_document_names_match_every_application_language() {
        // Finder reads these resources before running our code. Keep its static
        // translations in sync with the labels used by the app's file choosers,
        // including language additions, without parsing Rust in the build tool.
        let resources = Path::new(env!("CARGO_MANIFEST_DIR")).join("packaging/macos");

        assert_eq!(
            fs::read_dir(&resources).unwrap().count(),
            SUPPORTED_LANGUAGES.len()
        );

        for &lang in SUPPORTED_LANGUAGES {
            let actual = fs::read_to_string(
                resources.join(format!("{}.lproj/InfoPlist.strings", locale(lang))),
            )
            .unwrap();
            let mut expected = String::new();

            for (identifier, label) in [
                ("org.livesplit.splits", Label::LiveSplitSplits),
                ("org.livesplit.layout", Label::LiveSplitLayouts),
                ("org.livesplit.one.layout", Label::LiveSplitOneLayouts),
            ] {
                // These existing labels contain neither quotes nor escapes.
                // Fail explicitly if a future translation needs plist escaping.
                let label = resolve(label, lang);
                assert!(!label.contains(['"', '\\', '\n', '\r']));
                expected.push_str(&format!("\"{identifier}\" = \"{label}\";\n"));
            }

            assert_eq!(
                actual.lines().collect::<Vec<_>>(),
                expected.lines().collect::<Vec<_>>(),
                "{} Finder names",
                locale(lang)
            );
        }
    }

    #[test]
    fn language_choices_keep_automatic_separate_from_resolved_display_language() {
        for &display_language in SUPPORTED_LANGUAGES {
            let choices = dropdown_items_for(display_language);
            assert_eq!(choices.len(), SUPPORTED_LANGUAGES.len() + 1);
            assert_eq!(choices[0], resolve(Label::Automatic, display_language));
            assert_eq!(dropdown_selected_index(None), Some(0));
            assert!(dropdown_lang(Some(0)).is_none());

            for (index, &selected_language) in SUPPORTED_LANGUAGES.iter().enumerate() {
                let selected_index = Some(index + 1);
                assert_eq!(choices[index + 1], selected_language.name());

                assert_eq!(
                    dropdown_selected_index(Some(selected_language)),
                    selected_index
                );

                assert_eq!(
                    get_locale_opt(dropdown_lang(selected_index)),
                    Some(locale(selected_language))
                );
            }
        }
    }

    #[test]
    fn file_filter_templates_preserve_the_format_placeholder_in_every_language() {
        for &lang in SUPPORTED_LANGUAGES {
            let template = resolve(Label::FileTypePattern, lang);

            assert_eq!(
                template.matches("{type}").count(),
                1,
                "{}: {template}",
                locale(lang)
            );

            assert!(!template.replace("{type}", "").contains(['{', '}']));
        }
    }

    #[test]
    fn copy_suffix_separates_the_copy_from_the_original_name() {
        // The suffix is appended directly to a comparison name such as
        // "Personal Best", so it must carry its own separating space.
        for &lang in SUPPORTED_LANGUAGES {
            let suffix = resolve(Label::CopySuffix, lang);
            assert!(
                suffix.starts_with(' ') && suffix.trim() == &suffix[1..],
                "{}: {suffix:?}",
                locale(lang)
            );
        }
    }

    #[test]
    fn labels_offered_side_by_side_stay_distinguishable() {
        // Each group is shown together in one dropdown, table header or
        // context: identical translations would make the choices ambiguous.
        let groups: &[&[Label]] = &[
            &[Label::SplitTime, Label::SegmentTime],
            &[Label::SetIcon, Label::SetSegmentIcon],
            &[Label::RemoveIcon, Label::RemoveSegmentIcon],
            &[Label::Normal, Label::Italic, Label::Oblique],
            &[
                Label::Thin,
                Label::ExtraLight,
                Label::Light,
                Label::SemiLight,
                Label::Normal,
                Label::Medium,
                Label::SemiBold,
                Label::Bold,
                Label::ExtraBold,
                Label::Black,
                Label::ExtraBlack,
            ],
            &[
                Label::UltraCondensed,
                Label::ExtraCondensed,
                Label::Condensed,
                Label::SemiCondensed,
                Label::Normal,
                Label::SemiExpanded,
                Label::Expanded,
                Label::ExtraExpanded,
                Label::UltraExpanded,
            ],
        ];

        for &lang in SUPPORTED_LANGUAGES {
            for group in groups {
                let texts: Vec<_> = group.iter().map(|&label| resolve(label, lang)).collect();

                for (index, text) in texts.iter().enumerate() {
                    assert!(
                        !texts[..index].contains(text),
                        "{}: {text:?} is used twice in {texts:?}",
                        locale(lang)
                    );
                }
            }
        }
    }

    #[test]
    fn labels_that_open_a_dialog_end_with_one_typographic_ellipsis() {
        // Mixing "..." and "…" made menus look inconsistent; keep the single
        // ellipsis character everywhere, as the macOS and Windows menus do.
        for &lang in SUPPORTED_LANGUAGES {
            for label in [
                Label::MenuSettings,
                Label::EnableGlobalHotkeys,
                Label::Edit,
                Label::Open,
                Label::FromFile,
                Label::SaveAs,
                Label::ComparisonsMenu,
                Label::CleaningMenu,
                Label::ChooseImage,
                Label::ChangeImage,
            ] {
                let text = resolve(label, lang);
                assert!(
                    text.ends_with('…') && !text.contains("..."),
                    "{}: {text:?}",
                    locale(lang)
                );
            }
        }
    }

    #[test]
    fn submenu_titles_have_no_ellipsis() {
        // An ellipsis promises a dialog; a submenu title only reveals more items.
        for &lang in SUPPORTED_LANGUAGES {
            let text = resolve(Label::OpenSubmenu, lang);
            assert!(
                !text.contains('…') && !text.contains("..."),
                "{}: {text:?}",
                locale(lang)
            );
        }
    }

    #[test]
    fn automatic_test_locale_is_english() {
        let automatic = AutomaticLanguage::from_system_locales(|| Some("en".to_owned()));
        assert_eq!(locale(automatic.resolve(None)), "en");
        assert_eq!(locale(automatic.resolve(None)), "en");

        assert_eq!(
            resolve(Label::CreateGroup, automatic.resolve(None)),
            "Create Group"
        );

        assert_eq!(
            TimeSpan::parse_opt_with_lang("12.5", automatic.resolve(None)).unwrap(),
            Some(TimeSpan::from_seconds(12.5))
        );
    }

    #[test]
    fn explicit_locale_still_controls_labels_and_decimal_parsing() {
        assert_eq!(
            resolve(Label::CreateGroup, Lang::German),
            "Gruppe erstellen"
        );

        assert_eq!(
            TimeSpan::parse_opt_with_lang("12,5", Lang::German).unwrap(),
            Some(TimeSpan::from_seconds(12.5))
        );

        assert!(TimeSpan::parse_opt_with_lang("12.5", Lang::German).is_err());
    }
}
