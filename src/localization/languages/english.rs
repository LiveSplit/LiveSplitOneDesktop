//! English labels for application-owned UI text.
//! Locale selection and user-provided content stay with callers.

use crate::localization::Label;

pub const fn resolve(label: Label) -> &'static str {
    match label {
        Label::Rules => "Rules",
        Label::RulesTimedWithoutLoads => "Runs of this game are timed without the loading times.",
        Label::RulesTimedWithGameTime => "Runs of this game are timed with Game Time.",
        Label::RulesRequireVideo => "Runs of this game require video proof.",
        Label::RulesTimedWithoutLoadsVideo => {
            "Runs of this game are timed without the loading times and require video proof."
        }
        Label::RulesTimedWithGameTimeVideo => {
            "Runs of this game are timed with Game Time and require video proof."
        }
        Label::LoadingSpeedrunCatalogue => "Loading Speedrun.com games…",
        Label::LoadingSpeedrunGame => "Loading Speedrun.com game details…",
        Label::SpeedrunComLoadError => "Could not load Speedrun.com data.",
        Label::SpeedrunComLoadErrorRetry => "Could not load Speedrun.com data. Click to retry.",
        Label::RetrySpeedrunCom => "Retry",
        Label::ChooseSpeedrunGame => "Choose a game to view its rules.",
        Label::SpeedrunGameNotFound => "This game was not found on Speedrun.com.",
        Label::NoSpeedrunRules => "No rules are available for this category.",
        Label::LoadingRuleImages => "Loading rule images…",
        Label::RuleImagesError => "Some rule images could not be loaded.",
        Label::OpenRulesLinkError => "Could not open the link.",
        Label::SpeedrunComIntegration => "Speedrun.com Integration",
        Label::Region => "Region",
        Label::RegionDescription => "The region of the game that is being played.",
        Label::Platform => "Platform",
        Label::PlatformDescription => "The platform that the game is being played on.",
        Label::UsesEmulator => "Uses Emulator",
        Label::UsesEmulatorDescription => "Whether an emulator is being used to play the game.",
        Label::SpeedrunComVariableTooltip => "A variable on Speedrun.com specific to the game.",
        Label::SpeedrunComIntegrationDescription => {
            "Queries game names, categories, variables, platforms, regions, and rules from Speedrun.com."
        }

        Label::MenuFile => "File",
        Label::MenuCloseWindow => "Close Window",
        Label::MenuEdit => "Edit",
        Label::MenuWindow => "Window",
        Label::MenuAbout => "About {app}",
        Label::MenuSettings => "Settings…",
        Label::MenuQuit => "Quit {app}",
        Label::MenuHide => "Hide {app}",
        Label::MenuHideOthers => "Hide Others",
        Label::MenuShowAll => "Show All",
        Label::MenuServices => "Services",
        Label::MenuMinimize => "Minimize",
        Label::MenuZoom => "Zoom",
        Label::MenuBringAllToFront => "Bring All to Front",

        Label::TheRunGgUploadKeyDescription => {
            "Your upload key allows LiveSplit One to send run data to your therun.gg account. Use the link beside this field to get your key."
        }
        Label::TheRunGgUploadKey => "Upload Key",
        Label::ShowText => "Show text",
        Label::HideText => "Hide text",
        Label::TheRunGgIntegration => "therun.gg Integration",
        Label::TheRunGgIntegrationDescription => {
            "Integrates with therun.gg for live run tracking and automatic stats uploading. You need an upload key from therun.gg to use this feature."
        }
        Label::TheRunGgLiveTracking => "Live Tracking",
        Label::TheRunGgLiveTrackingDescription => {
            "When enabled, live split data is sent to therun.gg after every split action, enabling live run tracking on the website."
        }
        Label::TheRunGgStatsUploading => "Stats Uploading",
        Label::TheRunGgStatsUploadingDescription => {
            "When enabled, the splits file is uploaded to therun.gg after every reset or finished run, automatically syncing your runs with the site."
        }
        Label::TheRunGgSetup => "Get Upload Key",
        Label::TheRunGgSetupFailed => "Could not open the therun.gg setup page.",
        Label::ActivateAutoSplitter => "Activate",
        Label::DeactivateAutoSplitter => "Deactivate",
        Label::AutoSplitterWebsite => "Website",
        Label::UseLocalAutoSplitter => "Use Local Auto Splitter",
        Label::AutoSplitterUsingCached => {
            "The update failed. Using the previously installed auto splitter."
        }
        Label::AutoSplitterWebsiteFailed => "Could not open the auto splitter website.",
        Label::NoCompatibleAutoSplitters => {
            "No compatible auto splitter is available for this game."
        }
        Label::LoadAutoSplitterCatalog => "Retry",
        Label::LoadingAutoSplitterCatalog => "Checking for an auto splitter…",
        Label::InstallingAutoSplitter => "Activating auto splitter…",
        Label::InvalidAutoSplitterDownload => "The downloaded file is not a WebAssembly module.",
        Label::AutoSplitterDataDirectoryUnavailable => {
            "The application data folder could not be located."
        }
        Label::InvalidAutoSplitterCatalog => "The auto splitter list is incomplete or invalid.",
        Label::AutoSplitterCatalogFailed => "Could not load the auto splitter list.",
        Label::AutoSplitter => "Auto Splitter",
        Label::AutoSplitterMenu => "Auto Splitter…",
        Label::Apply => "Apply",
        Label::ChooseAutoSplitterTitle => "Choose Auto Splitter",
        Label::WebAssemblyModules => "WebAssembly Modules",
        Label::AutoSplitterPathPlaceholder => "Leave empty to disable or choose a .wasm file",
        Label::AutoSplitterDefaultPlaceholder => "Leave empty to use the auto splitter default",
        Label::ExpandSection => "Expand",
        Label::CollapseSection => "Collapse",
        Label::EnableAll => "Enable All",
        Label::DisableAll => "Disable All",
        Label::ResetToDefaults => "Reset to Defaults",
        Label::ApplySplitsFailedTitle => "Apply Splits Failed",
        Label::AutoSplitterFailedTitle => "Auto Splitter Failed",
        Label::LoadConfiguredAutoSplitterFailed => {
            "Could not load the auto splitter configured in the current splits."
        }
        Label::LoadSelectedAutoSplitterFailed => "Could not load the selected auto splitter.",
        Label::UnloadAutoSplitterFailed => "Could not unload the current auto splitter.",
        Label::EmptySplitsError => "The splits do not contain any segments.",
        Label::SelectOption => "Select an option",
        Label::FileTypePattern => "{type} files",
        Label::AudioFiles => "Audio files",
        Label::VideoFiles => "Video files",
        Label::TextFiles => "Text files",
        Label::FontFiles => "Font files",
        Label::Files => "Files",
        Label::CreateGroup => "Create Group",
        Label::RemoveGroup => "Remove Group",
        Label::SubsplitDisplayModeFlat => "Flat",
        Label::SubsplitDisplayModeCurrentGroupExpanded => "Current Group Expanded",
        Label::SubsplitDisplayModeAllGroupsExpanded => "All Groups Expanded",

        Label::Ok => "OK",
        Label::Back => "Back",
        Label::Forward => "Forward",
        Label::HistoryEmpty => "No navigation history.",
        Label::HistoryBack => "You can go back.",
        Label::HistoryForward => "You can go forward.",
        Label::HistoryBoth => "You can go back or forward.",
        Label::Cancel => "Cancel",
        Label::Yes => "Yes",
        Label::No => "No",
        Label::Undo => "Undo",
        Label::Redo => "Redo",
        Label::Cut => "Cut",
        Label::OpenLink => "Open Link",
        Label::CopyLinkAddress => "Copy Link Address",
        Label::Copy => "Copy",
        Label::Paste => "Paste",
        Label::Delete => "Delete",
        Label::SelectAll => "Select All",
        Label::Settings => "Settings",
        Label::Language => "Language",
        Label::LanguageDescription => "Sets the language used in the application.",
        Label::Theme => "Theme",
        Label::ThemeDescription => "Sets whether the application uses the light or dark theme.",
        Label::ThemeLightMode => "Light Mode",
        Label::ThemeDarkMode => "Dark Mode",
        Label::AlwaysOnTop => "Always On Top",
        Label::AlwaysOnTopDescription => "Keeps the window always on top of other windows.",
        Label::SaveOnReset => "Save On Reset",
        Label::SaveOnResetDescription => {
            "Determines whether to automatically save the splits when resetting the timer."
        }
        Label::HardwareAcceleration => "Use Hardware Acceleration",
        Label::HardwareAccelerationDescription => {
            "Uses the GPU for rendering. Turn off for lower memory use or to troubleshoot graphics problems."
        }
        Label::RestartQuestionTitle => "Restart LiveSplit One now?",
        Label::RestartQuestionDescription => {
            "Your hardware acceleration change takes effect the next time LiveSplit One starts."
        }
        Label::RestartNow => "Restart now",
        Label::Later => "Later",
        Label::RestartFailed => "LiveSplit One could not restart. Please open it again.",
        Label::GeneralHeading => "General",
        Label::HotkeysHeading => "Hotkeys",
        Label::InvalidHotkeyTitle => "Invalid Hotkey",
        Label::InvalidHotkeyDescription => "One or more hotkeys could not be parsed.",
        Label::HotkeyAlreadyInUseDescription => {
            "That hotkey is already assigned to another action."
        }
        Label::EnableGlobalHotkeys => "Enable Global Hotkeys…",
        Label::HotkeyInputMonitoringRequired => {
            "Allow keyboard input monitoring in macOS System Settings to enable global hotkeys. You can still use the timer's controls."
        }
        Label::HotkeyAccessibilityRequired => {
            "Allow Accessibility access in macOS System Settings to enable global hotkeys. You can still use the timer's controls."
        }
        Label::HotkeyPermissionRetryHelp => {
            "Global hotkeys are unavailable. Use the button below to grant access or retry; other settings can still be saved."
        }
        Label::HotkeysUnavailableTitle => "Global Hotkeys Unavailable",
        Label::HotkeysUnavailableDescription => {
            "Global hotkeys are unavailable. You can still use the timer's controls."
        }
        Label::ApplyHotkeysFailedTitle => "Apply Hotkeys Failed",
        Label::SaveSettingsFailedTitle => "Save Settings Failed",
        Label::SaveSettingsFailedDescription => {
            "Your changes are active for this session, but could not be saved. Fix the problem below and try again."
        }
        Label::LoadSettingsFailedTitle => "Load Settings Failed",
        Label::LoadSettingsFailedDescription => {
            "The timer is using default settings for this session. The original settings file has been preserved and will not be overwritten."
        }
        Label::SettingsRecoveryRequired => {
            "Repair or move the settings file below, then restart the application before saving preferences."
        }
        Label::MainWindowTitle => "LiveSplit One",
        Label::TimerMenu => "Timer menu",
        Label::About => "About",
        Label::AboutVersionPrefix => "Version:",
        Label::AboutDescription => {
            "LiveSplit One is a multiplatform version of LiveSplit, the sleek, highly-customizable timer for speedrunners."
        }
        Label::OpenBrowserFailedTitle => "Open Browser Failed",
        Label::AboutViewSource => "View Source Code on GitHub",
        Label::AboutRecentChanges => "Recent Changes",
        Label::AboutContributors => "Contributors",
        Label::SettingsWindowTitle => "Settings",
        Label::LayoutEditorTitle => "Layout Editor",
        Label::SplitsEditorTitle => "Splits Editor",
        Label::RunDetails => "Run details",
        Label::RegionLandmarkType => "region",
        Label::EditorActions => "Editor actions",
        Label::EditWhileRunningError => "You cannot edit your splits while the timer is running.",
        Label::StartTimer => "Start Timer",
        Label::Split => "Split",
        Label::Pause => "Pause",
        Label::Resume => "Resume",
        Label::UndoSplit => "Undo Split",
        Label::Reset => "Reset",
        Label::UndoAllPauses => "Undo All Pauses",
        Label::SkipSplit => "Skip Split",
        Label::CompareAgainst => "Compare Against",
        Label::RealTime => "Real Time",
        Label::GameTime => "Game Time",
        Label::Variables => "Variables",
        Label::AddVariable => "Add Variable",
        Label::NoVariables => "There are currently no custom variables for this game.",
        Label::AddVariablePrompt => "Specify the name of the custom variable you want to add:",
        Label::CustomVariableTooltip => {
            "A custom variable specified by you. These can be displayed with the text component."
        }
        Label::Splits => "Splits",
        Label::Layout => "Layout",
        Label::IgnoreMouseWhileRunning => "Ignore Mouse While Running",
        Label::IgnoreMouseWhileRunningDescription => {
            "The timer window ignores mouse input while the timer is running."
        }
        Label::Edit => "Edit…",
        Label::New => "New",
        Label::Open => "Open…",
        Label::OpenSubmenu => "Open",
        Label::FromFile => "From File…",
        Label::Save => "Save",
        Label::SaveAs => "Save As…",
        Label::OpenSplitsTitle => "Open Splits",
        Label::OpenLayoutTitle => "Open Layout",
        Label::SaveSplitsTitle => "Save Splits",
        Label::SaveLayoutTitle => "Save Layout",
        Label::OpenSplitsFailedTitle => "Open Splits Failed",
        Label::OpenLayoutFailedTitle => "Open Layout Failed",
        Label::FileSavedAsDifferentType => "This file was just saved as a different document type.",
        Label::SaveSplitsFailedTitle => "Save Splits Failed",
        Label::SaveLayoutFailedTitle => "Save Layout Failed",
        Label::UpdateTimesQuestionTitle => "Update Times?",
        Label::UpdateTimesQuestionDescription => {
            "You have beaten some of your best times. Do you want to update them?"
        }
        Label::SaveSplitsQuestionTitle => "Save Splits?",
        Label::SaveSplitsQuestionDescription => {
            "Your splits have been updated but not yet saved. Do you want to save your splits now?"
        }
        Label::SaveLayoutQuestionTitle => "Save Layout?",
        Label::SaveLayoutQuestionDescription => {
            "Your layout has been updated but not yet saved. Do you want to save your layout now?"
        }
        Label::LiveSplitSplits => "LiveSplit Splits",
        Label::LiveSplitLayouts => "LiveSplit Layouts",
        Label::LiveSplitOneLayouts => "LiveSplit One Layouts",
        Label::AllFiles => "All Files",
        Label::Exit => "Exit",
        Label::AddComponent => "Add component",
        Label::MoveComponent => "Move component",
        Label::RemoveComponent => "Remove component",
        Label::DuplicateComponent => "Duplicate component",
        Label::MoveComponentUp => "Move component up",
        Label::MoveComponentDown => "Move component down",
        Label::ApplySettingsControls => "Apply settings controls",
        Label::Component => "Component",
        Label::MainComponents => "Main Components",
        Label::PaceAndComparisons => "Pace & Comparisons",
        Label::SegmentsAndStatistics => "Segments & Statistics",
        Label::TextAndLayout => "Text & Layout",
        Label::ComponentTitleDescription => {
            "Shows the name of the game and the category that is being run. Additionally, the game icon, the attempt count, and the total number of successfully finished runs can be shown."
        }
        Label::ComponentSplitsDescription => {
            "The main component for visualizing all the split times. Each segment is shown in a tabular fashion showing the segment icon, segment name, the delta compared to the chosen comparison, and the split time. The list provides scrolling functionality, so not every segment needs to be shown all the time."
        }
        Label::ComponentTimerDescription => {
            "Shows the total time of the current run as a digital clock. The color of the time shown is based on how well the current run is doing compared to the chosen comparison."
        }
        Label::ComponentDetailedTimerDescription => {
            "Shows two timers, one for the total time of the current run and one showing the time of just the current segment. Other information, like segment times of up to two comparisons, the segment icon, and the segment name, can also be shown."
        }
        Label::ComponentCurrentComparisonDescription => {
            "Shows the name of the comparison that the timer is currently comparing against."
        }
        Label::ComponentCurrentPaceDescription => {
            "Shows a prediction for the current run's final time. The remainder of the run is predicted based on the chosen comparison for the component. For example, the “Best Segments” comparison can be chosen to show the best possible final time for the current run based on the Sum of Best Segments."
        }
        Label::ComponentDeltaDescription => {
            "Shows how far ahead or behind the current run is compared to the chosen comparison."
        }
        Label::ComponentGraphDescription => {
            "Visualizes how far the current run has been ahead or behind the chosen comparison throughout the whole run. All the individual deltas are shown as points on the graph."
        }
        Label::ComponentPbChanceDescription => {
            "Shows how likely it is for the active run to beat the personal best. If there is no active run, it shows the general chance of beating the personal best. During a run, it actively changes based on how well the run is going."
        }
        Label::ComponentSegmentTimeDescription => {
            "Shows the time for the current segment for the chosen comparison. If no comparison is specified it uses the timer's current comparison."
        }
        Label::ComponentPreviousSegmentDescription => {
            "Shows how much time was saved or lost during the previous segment based on the chosen comparison. Additionally, the potential time save for the previous segment can be displayed. This component switches to a “Live Segment” view that shows the active time loss whenever you are losing time on the current segment."
        }
        Label::ComponentPossibleTimeSaveDescription => {
            "Shows how much time you can save on the current segment compared to the chosen comparison, based on the best segment time of the segment. This component also allows showing the “Total Possible Time Save” for the remainder of the current run."
        }
        Label::ComponentSumOfBestDescription => {
            "Shows the fastest possible time to complete a run of the current category, based on information collected from all the previous runs. This often matches up with the sum of the best segment times of all the segments, but that may not always be the case, as skipped segments may introduce combined segments that may be faster than the actual sum of their best segment times. The name is therefore a bit misleading, but sticks around for historical reasons."
        }
        Label::ComponentTotalPlaytimeDescription => {
            "Shows the total amount of time that the current category has been played for."
        }
        Label::ComponentTextDescription => {
            "Shows the text that you specify. This can either be a single centered text, or split up into a left and right text, which is suitable for a situation where you have a label and a value. There is also the option of showing a custom variable that you specify in the splits editor."
        }
        Label::ComponentBlankSpaceDescription => {
            "An empty component that doesn't show anything other than a background. It mostly serves as padding between other components."
        }
        Label::RowDescription => {
            "A row of components laid out horizontally, changing the layout direction for the components inside."
        }
        Label::ColumnDescription => {
            "A column of components laid out vertically, changing the layout direction for the components inside."
        }
        Label::ComponentCarouselDescription => {
            "Shows one child component at a time and rotates through them. It prioritizes children whose content changed and otherwise switches on a timed interval."
        }
        Label::ComponentSeparatorDescription => {
            "A simple component that just renders a separator between components."
        }
        Label::ComponentVariableDescription => {
            "Creates a text component that shows the value of the custom variable “{name}”."
        }
        Label::Title => "Title",
        Label::Graph => "Graph",
        Label::CurrentComparison => "Current Comparison",
        Label::CustomVariableNoneAvailable => "No variables available",
        Label::CustomVariableNoneAvailableTooltip => {
            "Custom variables can be defined in the Variables tab when editing splits. Additional custom variables can be provided automatically by auto splitters."
        }
        Label::Text => "Text",
        Label::Timer => "Timer",
        Label::DetailedTimer => "Detailed Timer",
        Label::SegmentTime => "Segment Time",
        Label::TotalPlaytime => "Total Playtime",
        Label::CurrentPace => "Current Pace",
        Label::Delta => "Delta",
        Label::PbChance => "PB Chance",
        Label::PossibleTimeSave => "Possible Time Save",
        Label::PreviousSegment => "Previous Segment",
        Label::SumOfBest => "Sum of Best",
        Label::Row => "Row",
        Label::Column => "Column",
        Label::Carousel => "Carousel",
        Label::BlankSpace => "Blank Space",
        Label::Separator => "Separator",
        Label::Rename => "Rename",
        Label::RenameComparison => "Rename Comparison",
        Label::CopyComparison => "Copy Comparison",
        Label::RemoveComparison => "Remove Comparison",
        Label::InsertAbove => "Insert Above",
        Label::InsertBelow => "Insert Below",
        Label::RemoveSegment => "Remove Segment",
        Label::MoveUp => "Move Up",
        Label::MoveDown => "Move Down",
        Label::ComparisonsMenu => "Comparisons…",
        Label::CleaningMenu => "Cleaning…",
        Label::ClearOnlyHistory => "Clear Only History",
        Label::ClearOnlyHistoryDescription => {
            "Splits store the entire history of all runs, including every segment time. This information is used by various components. You can clear the history with this. The personal best, the best segment times, and the comparisons will not be affected."
        }
        Label::ClearAllTimes => "Clear All Times",
        Label::ClearAllTimesDescription => {
            "This removes all the times from the splits, including all the history, such that the splits are completely empty, as if they were just created."
        }
        Label::CleanSumOfBest => "Clean Sum of Best",
        Label::CleanSumOfBestDescription => {
            "Allows you to interactively remove potential issues in the segment history that lead to an inaccurate Sum of Best Segments. If you skip a split, whenever you will do the next split, the combined segment time might be faster than the sum of the individual best segments. This will point out all such occurrences and allow you to delete them individually if any of them seem wrong."
        }
        Label::AddComparison => "Add Comparison",
        Label::AddComparisonDescription => {
            "Adds a new custom comparison where you can store any times that you would like."
        }
        Label::ImportComparison => "Import Comparison",
        Label::ImportComparisonDescription => {
            "Imports the Personal Best of a splits file you provide as a comparison."
        }
        Label::GenerateGoalComparison => "Generate Goal Comparison",
        Label::GenerateGoalComparisonDescription => {
            "Generates a custom goal comparison based on a goal time that you can specify. The comparison's times are automatically balanced based on the segment history such that it roughly represents what the split times for the goal time would look like. Since it is populated by the segment history, the goal times are capped to a range between the sum of the best segments and the sum of the worst segments. The comparison is only populated for the selected timing method. The other timing method's comparison times are not modified by this, so you can generate it again with the other timing method to generate the comparison times for both timing methods."
        }
        Label::CopyComparisonDescription => {
            "Copies any existing comparison, including the Personal Best or even any other automatically provided comparison as a new custom comparison. You could for example use this to keep the Latest Run around as a comparison that exists for as long as you want it to."
        }
        Label::SetSegmentIcon => "Set Segment Icon",
        Label::RemoveSegmentIcon => "Remove Segment Icon",
        Label::SetIcon => "Set Icon",
        Label::RemoveIcon => "Remove Icon",
        Label::AddComparisonPrompt => "Specify the name of the comparison you want to add:",
        Label::ComparisonAddError => {
            "The comparison could not be added. It may be a duplicate or a reserved name."
        }
        Label::ImportComparisonPrompt => "Specify the name of the comparison you want to import:",
        Label::GenerateGoalComparisonPrompt => "Specify the time you want to achieve:",
        Label::GenerateGoalComparisonError => {
            "Could not generate the goal comparison. Make sure to specify a valid time."
        }
        Label::CopyComparisonPrompt => "Select the comparison you want to copy:",
        Label::CopyComparisonError => {
            "Could not copy the comparison. The comparison may not exist."
        }
        Label::NothingToCleanUp => "There is nothing to clean up.",
        Label::CleanPrompt => "Clean?",
        Label::Add => "Add",
        Label::Import => "Import",
        Label::Generate => "Generate",
        Label::CopyAction => "Copy",
        Label::ChooseGameIconTitle => "Choose Game Icon",
        Label::ChooseSegmentIconTitle => "Choose Segment Icon",
        Label::NoGameIcon => "No Game Icon",
        Label::Current => "Current:",
        Label::ComparisonNameInvalidOrExists => "The comparison name is invalid or already exists.",
        Label::Game => "Game",
        Label::Category => "Category",
        Label::StartTimerAt => "Start Timer At",
        Label::Attempts => "Attempts",
        Label::InvalidTimerOffset => "Enter a start time, for example -0:05.",
        Label::InvalidAttemptCount => "Enter a whole number from 0 to 4294967295.",
        Label::EnterInteger => "Enter a whole number.",
        Label::EnterUnsignedInteger => "Enter zero or a positive whole number.",
        Label::EnterSmallerInteger => "Enter a smaller whole number.",
        Label::EnterLargerInteger => "Enter a larger whole number.",
        Label::InvalidSegmentTime => "Enter a time of zero or greater, or leave the field empty.",
        Label::NewName => "New Name",
        Label::ComparisonName => "Comparison name",
        Label::NoSettingsAvailable => "No settings available for the current selection.",
        Label::IncreaseValue => "Increase value",
        Label::DecreaseValue => "Decrease value",
        Label::ShowSuggestions => "Show suggestions",
        Label::ClearHotkey => "Clear hotkey",
        Label::HotkeyButtonTooltip => {
            "Activate this button, then press and release the desired key combination. Global hotkeys are supported. Gamepad button recording is not implemented yet."
        }
        Label::Automatic => "Automatic",
        Label::Auto => "Auto",
        Label::Left => "Left",
        Label::Center => "Center",
        Label::Style => "Style",
        Label::Weight => "Weight",
        Label::Stretch => "Stretch",
        Label::PercentSuffix => "%",
        Label::NotSpecified => "Not specified",
        Label::CustomColor => "Custom color",
        Label::DefaultFont => "Default font",
        Label::CustomFont => "Custom font",
        Label::FontPreview => "Font preview",
        Label::FontVariantUnavailable => "This font family has no matching face.",
        Label::ImagePreview => "Image preview",
        Label::ImagePreviewUnavailable => "Image preview unavailable",
        Label::Brightness => "Brightness",
        Label::Opacity => "Opacity",
        Label::ColorPink => "Pink",
        Label::ColorPurple => "Purple",
        Label::ColorDeepPurple => "Deep Purple",
        Label::ColorIndigo => "Indigo",
        Label::ColorLightBlue => "Light Blue",
        Label::ColorCyan => "Cyan",
        Label::ColorTeal => "Teal",
        Label::ColorLightGreen => "Light Green",
        Label::ColorLime => "Lime",
        Label::ColorYellow => "Yellow",
        Label::ColorAmber => "Amber",
        Label::ColorOrange => "Orange",
        Label::ColorDeepOrange => "Deep Orange",
        Label::ColorBrown => "Brown",
        Label::ColorGrey => "Grey",
        Label::ColorBlueGrey => "Blue Grey",
        Label::ColorBlack => "Black",
        Label::ColorWhite => "White",
        Label::ColorRed => "Red",
        Label::ColorGreen => "Green",
        Label::ColorBlue => "Blue",
        Label::ColorHue => "Hue",
        Label::ColorSaturation => "Saturation",
        Label::ColorAlpha => "Alpha",
        Label::ColorValue => "Value",
        Label::ColorHexCode => "Hexadecimal",
        Label::InvalidHexColor => {
            "Enter three or six hexadecimal digits, for example #F80 or #FF8800."
        }
        Label::ColorChannelRange => "Enter a number from 0 to {max}.",
        Label::ColorCopied => "Color copied to clipboard",
        Label::CopyColor => "Copy color to clipboard",
        Label::PickScreenColor => "Pick a color from the screen",
        Label::ColorFormat => "Color Format",
        Label::Blur => "Blur",
        Label::Normal => "Normal",
        Label::Italic => "Italic",
        Label::Oblique => "Oblique",
        Label::Thin => "Thin",
        Label::ExtraLight => "Extra Light",
        Label::Light => "Light",
        Label::SemiLight => "Semi Light",
        Label::Medium => "Medium",
        Label::SemiBold => "Semi Bold",
        Label::Bold => "Bold",
        Label::ExtraBold => "Extra Bold",
        Label::Black => "Black",
        Label::ExtraBlack => "Extra Black",
        Label::UltraCondensed => "Ultra Condensed",
        Label::ExtraCondensed => "Extra Condensed",
        Label::Condensed => "Condensed",
        Label::SemiCondensed => "Semi Condensed",
        Label::SemiExpanded => "Semi Expanded",
        Label::Expanded => "Expanded",
        Label::ExtraExpanded => "Extra Expanded",
        Label::UltraExpanded => "Ultra Expanded",
        Label::GradientFill => "Gradient",
        Label::RotateClockwise => "Rotate clockwise",
        Label::RotateCounterclockwise => "Rotate counterclockwise",
        Label::StartColor => "Start color",
        Label::EndColor => "End color",
        Label::SwapColors => "Swap colors",
        Label::Transparent => "Transparent",
        Label::Plain => "Plain",
        Label::Vertical => "Vertical",
        Label::Horizontal => "Horizontal",
        Label::Alternating => "Alternating",
        Label::Image => "Image",
        Label::Seconds => "Seconds",
        Label::Tenths => "Tenths",
        Label::Hundredths => "Hundredths",
        Label::Milliseconds => "Milliseconds",
        Label::Time => "Time",
        Label::Variable => "Variable",
        Label::Empty => "Empty",
        Label::ComparisonTime => "Comparison Time",
        Label::ComparisonSegmentTime => "Comparison Segment Time",
        Label::DontUpdate => "Don't Update",
        Label::DeltaOrSplitTime => "Delta or Split Time",
        Label::SegmentDelta => "Segment Delta",
        Label::SegmentDeltaOrSegmentTime => "Segment Delta or Segment Time",
        Label::OnStartingSegment => "On Starting Segment",
        Label::Contextual => "Contextual",
        Label::OnEndingSegment => "On Ending Segment",
        Label::FontFamilyPlaceholder => "Font family",
        Label::ChooseImage => "Choose Image…",
        Label::ChangeImage => "Change Image…",
        Label::FailedToOpenImageTitle => "Open Image Failed",
        Label::FileChooserFailedTitle => "File Chooser Failed",
        Label::FileFormat => "Format:",
        Label::FileChooserUnavailable => "The file chooser could not be opened.",
        Label::FileChooserInterrupted => "The file chooser closed without returning a file.",
        Label::FileChooserNotLocal => "The chosen file is not stored on this computer.",
        Label::ChooseBackgroundImageTitle => "Choose Background Image",
        Label::DeltaPlain => "Delta Plain",
        Label::DeltaVertical => "Delta Vertical",
        Label::DeltaHorizontal => "Delta Horizontal",
        Label::SplitTime => "Split Time",
        Label::BestSegment => "Best Segment",
        Label::SegmentName => "Segment Name",
        Label::GroupName => "Group Name",
        Label::NumberedRow => "Row {number}",
        Label::Icon => "Icon",
        Label::IconDisplayModeHidden => "Hidden",
        Label::IconDisplayModeBothRows => "Both Rows",
        Label::IconDisplayModeFirstRow => "First Row",
        Label::CopySuffix => " Copy",
    }
}

/// Format a UTC changelog date with the month in its full date context.
pub fn long_date(year: i32, month: u8, day: u8) -> String {
    let month = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ][usize::from(month - 1)];
    format!("{month} {day}, {year}")
}
