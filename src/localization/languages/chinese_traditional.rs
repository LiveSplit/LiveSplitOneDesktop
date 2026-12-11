//! Traditional Chinese labels for application-owned UI text.
//! Locale selection and user-provided content stay with callers.

use crate::localization::Label;

pub const fn resolve(label: Label) -> &'static str {
    match label {
        Label::Rules => "規則",
        Label::RulesTimedWithoutLoads => "此遊戲的跑圖計時不含載入時間。",
        Label::RulesTimedWithGameTime => "此遊戲的跑圖以遊戲時間計時。",
        Label::RulesRequireVideo => "此遊戲的跑圖需要影片證明。",
        Label::RulesTimedWithoutLoadsVideo => "此遊戲的跑圖計時不含載入時間，並且需要影片證明。",
        Label::RulesTimedWithGameTimeVideo => "此遊戲的跑圖以遊戲時間計時，並且需要影片證明。",
        Label::LoadingSpeedrunCatalogue => "正在載入 Speedrun.com 遊戲…",
        Label::LoadingSpeedrunGame => "正在載入 Speedrun.com 遊戲詳情…",
        Label::SpeedrunComLoadError => "無法載入 Speedrun.com 資料。",
        Label::SpeedrunComLoadErrorRetry => "無法載入 Speedrun.com 資料。點擊以重試。",
        Label::RetrySpeedrunCom => "重試",
        Label::ChooseSpeedrunGame => "選擇遊戲以檢視規則。",
        Label::SpeedrunGameNotFound => "在 Speedrun.com 上找不到此遊戲。",
        Label::NoSpeedrunRules => "此分類暫無規則。",
        Label::LoadingRuleImages => "正在載入規則圖片…",
        Label::RuleImagesError => "部分規則圖片無法載入。",
        Label::OpenRulesLinkError => "無法開啟連結。",
        Label::SpeedrunComIntegration => "Speedrun.com 整合",
        Label::Region => "地區",
        Label::RegionDescription => "正在遊玩的遊戲所屬地區。",
        Label::Platform => "平台",
        Label::PlatformDescription => "正在遊玩的遊戲所使用的平台。",
        Label::UsesEmulator => "使用模擬器",
        Label::UsesEmulatorDescription => "是否使用模擬器遊玩遊戲。",
        Label::SpeedrunComVariableTooltip => "Speedrun.com 上此遊戲專用的變數。",
        Label::SpeedrunComIntegrationDescription => {
            "從 Speedrun.com 查詢遊戲名稱、類別、變數、平台、地區和規則。"
        }

        Label::MenuFile => "檔案",
        Label::MenuCloseWindow => "關閉視窗",
        Label::MenuEdit => "編輯",
        Label::MenuWindow => "視窗",
        Label::MenuAbout => "關於 {app}",
        Label::MenuSettings => "設定…",
        Label::MenuQuit => "結束 {app}",
        Label::MenuHide => "隱藏 {app}",
        Label::MenuHideOthers => "隱藏其他",
        Label::MenuShowAll => "全部顯示",
        Label::MenuServices => "服務",
        Label::MenuMinimize => "縮到最小",
        Label::MenuZoom => "縮放",
        Label::MenuBringAllToFront => "將所有視窗移到最前",

        Label::TheRunGgUploadKeyDescription => {
            "上傳金鑰可讓 LiveSplit One 將跑圖資料傳送到你的 therun.gg 帳號。點擊此輸入框旁的連結以取得金鑰。"
        }
        Label::TheRunGgUploadKey => "上傳金鑰",
        Label::ShowText => "顯示文字",
        Label::HideText => "隱藏文字",
        Label::TheRunGgIntegration => "therun.gg 整合",
        Label::TheRunGgIntegrationDescription => {
            "與 therun.gg 整合，用於即時追蹤跑圖並自動上傳統計資料。使用此功能需要 therun.gg 的上傳金鑰。"
        }
        Label::TheRunGgLiveTracking => "即時追蹤",
        Label::TheRunGgLiveTrackingDescription => {
            "啟用後，每次分段操作後都會將即時分段資料傳送到 therun.gg，讓你在網站上即時追蹤跑圖。"
        }
        Label::TheRunGgStatsUploading => "上傳統計資料",
        Label::TheRunGgStatsUploadingDescription => {
            "啟用後，每次重設或完成跑圖後都會將分段檔案上傳到 therun.gg，自動將你的跑圖與網站同步。"
        }
        Label::TheRunGgSetup => "取得上傳金鑰",
        Label::TheRunGgSetupFailed => "無法開啟 therun.gg 設定頁面。",
        Label::ActivateAutoSplitter => "啟用",
        Label::DeactivateAutoSplitter => "停用",
        Label::AutoSplitterWebsite => "網站",
        Label::UseLocalAutoSplitter => "使用本機自動分段器",
        Label::AutoSplitterUsingCached => "更新失敗。正在使用先前安裝的自動分段器。",
        Label::AutoSplitterWebsiteFailed => "無法開啟自動分段器網站。",
        Label::NoCompatibleAutoSplitters => "此遊戲沒有相容的自動分段器。",
        Label::LoadAutoSplitterCatalog => "重試",
        Label::LoadingAutoSplitterCatalog => "正在尋找自動分段器…",
        Label::InstallingAutoSplitter => "正在啟用自動分段器…",
        Label::InvalidAutoSplitterDownload => "下載的檔案不是 WebAssembly 模組。",
        Label::AutoSplitterDataDirectoryUnavailable => "找不到應用程式資料資料夾。",
        Label::InvalidAutoSplitterCatalog => "自動分段器列表不完整或無效。",
        Label::AutoSplitterCatalogFailed => "無法載入自動分段器列表。",
        Label::AutoSplitter => "自動分段器",
        Label::AutoSplitterMenu => "自動分段器…",
        Label::Apply => "套用",
        Label::ChooseAutoSplitterTitle => "選擇自動分段器",
        Label::WebAssemblyModules => "WebAssembly 模組",
        Label::AutoSplitterPathPlaceholder => "留空以停用，或選擇 .wasm 檔案",
        Label::AutoSplitterDefaultPlaceholder => "留空以使用自動分段器的預設值",
        Label::ExpandSection => "展開",
        Label::CollapseSection => "摺疊",
        Label::EnableAll => "全部啟用",
        Label::DisableAll => "全部停用",
        Label::ResetToDefaults => "還原預設值",
        Label::ApplySplitsFailedTitle => "套用分段失敗",
        Label::AutoSplitterFailedTitle => "自動分段器發生錯誤",
        Label::LoadConfiguredAutoSplitterFailed => "無法載入目前分段中設定的自動分段器。",
        Label::LoadSelectedAutoSplitterFailed => "無法載入所選的自動分段器。",
        Label::UnloadAutoSplitterFailed => "無法卸載目前的自動分段器。",
        Label::EmptySplitsError => "分段檔案中沒有任何分段。",
        Label::SelectOption => "請選擇一個選項",
        Label::FileTypePattern => "{type} 檔案",
        Label::AudioFiles => "音訊檔案",
        Label::VideoFiles => "影片檔案",
        Label::TextFiles => "文字檔案",
        Label::FontFiles => "字型檔案",
        Label::Files => "檔案",
        Label::CreateGroup => "建立群組",
        Label::RemoveGroup => "移除群組",
        Label::SubsplitDisplayModeFlat => "平鋪",
        Label::SubsplitDisplayModeCurrentGroupExpanded => "目前群組展開",
        Label::SubsplitDisplayModeAllGroupsExpanded => "全部群組展開",

        Label::Yes => "是",
        Label::No => "否",
        Label::Ok => "確定",
        Label::Back => "上一頁",
        Label::Forward => "下一頁",
        Label::HistoryEmpty => "沒有瀏覽紀錄。",
        Label::HistoryBack => "可以回到上一頁。",
        Label::HistoryForward => "可以前往下一頁。",
        Label::HistoryBoth => "可以回到上一頁或前往下一頁。",
        Label::Cancel => "取消",
        Label::Undo => "復原",
        Label::Redo => "重做",
        Label::Cut => "剪下",
        Label::OpenLink => "開啟連結",
        Label::CopyLinkAddress => "複製連結網址",
        Label::Copy => "複製",
        Label::Paste => "貼上",
        Label::Delete => "刪除",
        Label::SelectAll => "全選",
        Label::Settings => "設定",
        Label::Language => "語言",
        Label::LanguageDescription => "設定應用程式使用的語言。",
        Label::Theme => "主題",
        Label::ThemeDescription => "設定應用程式要使用淺色或深色主題。",
        Label::ThemeLightMode => "淺色模式",
        Label::ThemeDarkMode => "深色模式",
        Label::AlwaysOnTop => "置頂",
        Label::AlwaysOnTopDescription => "讓視窗一律位於其他視窗之上。",
        Label::SaveOnReset => "重設時儲存",
        Label::SaveOnResetDescription => "決定在重設計時器時是否自動儲存分段。",
        Label::HardwareAcceleration => "使用硬體加速",
        Label::HardwareAccelerationDescription => {
            "使用 GPU 進行算繪。關閉此選項可減少記憶體使用量或排查圖形問題。"
        }
        Label::RestartQuestionTitle => "要立即重新啟動 LiveSplit One 嗎？",
        Label::RestartQuestionDescription => {
            "硬體加速設定的變更將在下次啟動 LiveSplit One 時生效。"
        }
        Label::RestartNow => "立即重新啟動",
        Label::Later => "稍後",
        Label::RestartFailed => "無法重新啟動 LiveSplit One。請重新開啟應用程式。",
        Label::GeneralHeading => "一般",
        Label::HotkeysHeading => "快捷鍵",
        Label::InvalidHotkeyTitle => "無效的快捷鍵",
        Label::InvalidHotkeyDescription => "無法解析一個或多個快捷鍵。",
        Label::EnableGlobalHotkeys => "啟用全域快捷鍵…",
        Label::HotkeyInputMonitoringRequired => {
            "請在 macOS 系統設定中允許監控鍵盤輸入，以啟用全域快捷鍵。你仍然可以使用計時器的控制項。"
        }
        Label::HotkeyAccessibilityRequired => {
            "請在 macOS 系統設定中允許輔助使用存取權限，以啟用全域快捷鍵。你仍然可以使用計時器的控制項。"
        }
        Label::HotkeyPermissionRetryHelp => {
            "全域快捷鍵無法使用。請使用下方的按鈕授予存取權限或重試；其他設定仍然可以儲存。"
        }
        Label::HotkeysUnavailableTitle => "全域快捷鍵無法使用",
        Label::HotkeysUnavailableDescription => {
            "全域快捷鍵無法使用。你仍然可以使用計時器的控制項。"
        }
        Label::ApplyHotkeysFailedTitle => "套用快捷鍵失敗",
        Label::SaveSettingsFailedTitle => "無法儲存設定",
        Label::SaveSettingsFailedDescription => {
            "變更已在目前工作階段中生效，但無法儲存。請解決下方問題後再試一次。"
        }
        Label::LoadSettingsFailedTitle => "無法載入設定",
        Label::LoadSettingsFailedDescription => {
            "計時器將在本次工作階段中使用預設設定。原設定檔已保留，不會被覆寫。"
        }
        Label::SettingsRecoveryRequired => {
            "請修復或移動下方的設定檔，然後重新啟動應用程式，再儲存偏好設定。"
        }
        Label::MainWindowTitle => "LiveSplit One",
        Label::TimerMenu => "計時器選單",
        Label::About => "關於",
        Label::AboutVersionPrefix => "版本：",
        Label::AboutDescription => {
            "LiveSplit One 是 LiveSplit 的跨平台版本，是為速通玩家打造的簡潔且高度可定製的計時器。"
        }
        Label::OpenBrowserFailedTitle => "無法開啟瀏覽器",
        Label::AboutViewSource => "在 GitHub 上查看原始碼",
        Label::AboutRecentChanges => "最近的變更",
        Label::AboutContributors => "貢獻者",
        Label::SettingsWindowTitle => "設定",
        Label::LayoutEditorTitle => "版面配置編輯器",
        Label::SplitsEditorTitle => "分段編輯器",
        Label::RunDetails => "跑圖詳情",
        Label::RegionLandmarkType => "區域",
        Label::EditorActions => "編輯器操作",
        Label::EditWhileRunningError => "計時器執行時無法編輯分段。",
        Label::StartTimer => "開始計時",
        Label::Split => "分段",
        Label::Pause => "暫停",
        Label::Resume => "繼續",
        Label::UndoSplit => "撤銷分段",
        Label::Reset => "重設",
        Label::UndoAllPauses => "撤銷全部暫停",
        Label::SkipSplit => "跳過分段",
        Label::CompareAgainst => "比較對象",
        Label::RealTime => "實際時間",
        Label::GameTime => "遊戲時間",
        Label::Variables => "變數",
        Label::AddVariable => "新增變數",
        Label::NoVariables => "目前沒有此遊戲的自訂變數。",
        Label::AddVariablePrompt => "請輸入要新增的自訂變數名稱：",
        Label::CustomVariableTooltip => "由你指定的自訂變數。可以透過文字元件顯示。",
        Label::Splits => "分段列表",
        Label::Layout => "版面配置",
        Label::IgnoreMouseWhileRunning => "計時器執行時忽略滑鼠",
        Label::IgnoreMouseWhileRunningDescription => "計時器執行時，計時器視窗會忽略滑鼠輸入。",
        Label::Edit => "編輯…",
        Label::New => "新建",
        Label::Open => "開啟…",
        Label::OpenSubmenu => "開啟",
        Label::FromFile => "從檔案…",
        Label::Save => "儲存",
        Label::SaveAs => "另存新檔…",
        Label::OpenSplitsTitle => "開啟分段",
        Label::OpenLayoutTitle => "開啟版面配置",
        Label::SaveSplitsTitle => "儲存分段",
        Label::SaveLayoutTitle => "儲存版面配置",
        Label::OpenSplitsFailedTitle => "無法開啟分段",
        Label::OpenLayoutFailedTitle => "無法開啟版面配置",
        Label::FileSavedAsDifferentType => "此檔案剛剛被儲存為另一種類型的文件。",
        Label::SaveSplitsFailedTitle => "無法儲存分段",
        Label::SaveLayoutFailedTitle => "無法儲存版面配置",
        Label::UpdateTimesQuestionTitle => "更新時間？",
        Label::UpdateTimesQuestionDescription => "你刷新了部分最佳時間。要更新它們嗎？",
        Label::SaveSplitsQuestionTitle => "儲存分段？",
        Label::SaveSplitsQuestionDescription => {
            "你的分段已更新，但尚未儲存。要立即儲存你的分段嗎？"
        }
        Label::SaveLayoutQuestionTitle => "儲存版面配置？",
        Label::SaveLayoutQuestionDescription => {
            "你的版面配置已更新，但尚未儲存。要立即儲存你的版面配置嗎？"
        }
        Label::LiveSplitSplits => "LiveSplit 分段",
        Label::LiveSplitLayouts => "LiveSplit 版面配置",
        Label::LiveSplitOneLayouts => "LiveSplit One 版面配置",
        Label::AllFiles => "所有檔案",
        Label::Exit => "結束",
        Label::AddComponent => "新增元件",
        Label::RemoveComponent => "移除元件",
        Label::DuplicateComponent => "複製元件",
        Label::MoveComponentUp => "元件上移",
        Label::MoveComponentDown => "元件下移",
        Label::Component => "元件",
        Label::Title => "標題",
        Label::Graph => "圖表",
        Label::CurrentComparison => "目前比較",
        Label::CustomVariableNoneAvailable => "沒有可用變數",
        Label::CustomVariableNoneAvailableTooltip => {
            "可在編輯分段時的「變數」分頁中定義自訂變數。自動分段器也可以自動提供額外的自訂變數。"
        }
        Label::Text => "文字",
        Label::Timer => "計時器",
        Label::DetailedTimer => "詳細計時器",
        Label::SegmentTime => "分段時間",
        Label::TotalPlaytime => "總遊玩時間",
        Label::CurrentPace => "目前配速",
        Label::Delta => "時間差",
        Label::PbChance => "刷新個人最佳的機率",
        Label::PossibleTimeSave => "可節省時間",
        Label::PreviousSegment => "上一個分段",
        Label::SumOfBest => "最佳分段總和",
        Label::Row => "列",
        Label::Column => "欄",
        Label::Carousel => "輪播",
        Label::BlankSpace => "空白",
        Label::Separator => "分隔線",
        Label::Rename => "重新命名",
        Label::RenameComparison => "重新命名比較",
        Label::CopyComparison => "複製比較",
        Label::InsertAbove => "在上方插入",
        Label::InsertBelow => "在下方插入",
        Label::RemoveSegment => "刪除分段",
        Label::MoveUp => "上移",
        Label::MoveDown => "下移",
        Label::SetSegmentIcon => "設定分段圖示",
        Label::RemoveSegmentIcon => "移除分段圖示",
        Label::SetIcon => "設定圖示",
        Label::RemoveIcon => "移除圖示",
        Label::ChooseGameIconTitle => "選擇遊戲圖示",
        Label::ChooseSegmentIconTitle => "選擇分段圖示",
        Label::NoGameIcon => "無遊戲圖示",
        Label::Current => "目前：",
        Label::ComparisonNameInvalidOrExists => "比較名稱無效或已存在。",
        Label::Game => "遊戲",
        Label::Category => "類別",
        Label::StartTimerAt => "計時起始時間",
        Label::Attempts => "嘗試次數",
        Label::InvalidTimerOffset => "請輸入起始時間，例如 -0:05。",
        Label::InvalidAttemptCount => "請輸入 0 到 4294967295 之間的整數。",
        Label::EnterInteger => "請輸入整數。",
        Label::EnterUnsignedInteger => "請輸入零或正整數。",
        Label::EnterSmallerInteger => "請輸入較小的整數。",
        Label::EnterLargerInteger => "請輸入較大的整數。",
        Label::InvalidSegmentTime => "請輸入大於或等於零的時間，或將此欄位留白。",
        Label::NewName => "新名稱",
        Label::ComparisonName => "比較名稱",
        Label::NoSettingsAvailable => "目前的選取項目沒有可用的設定。",
        Label::Automatic => "自動",
        Label::Auto => "自動",
        Label::Left => "左",
        Label::Center => "置中",
        Label::Style => "樣式",
        Label::Weight => "字重",
        Label::Stretch => "延展",
        Label::PercentSuffix => "%",
        Label::NotSpecified => "未指定",
        Label::CustomColor => "自訂顏色",
        Label::DefaultFont => "預設字型",
        Label::CustomFont => "自訂字型",
        Label::FontPreview => "字型預覽",
        Label::FontVariantUnavailable => "此字型家族沒有相符的樣式。",
        Label::ImagePreview => "圖片預覽",
        Label::ImagePreviewUnavailable => "無法預覽圖片",
        Label::Brightness => "亮度",
        Label::Opacity => "不透明度",
        Label::ColorPink => "粉紅",
        Label::ColorPurple => "紫",
        Label::ColorDeepPurple => "深紫",
        Label::ColorIndigo => "靛藍",
        Label::ColorLightBlue => "淺藍",
        Label::ColorCyan => "青",
        Label::ColorTeal => "藍綠",
        Label::ColorLightGreen => "淺綠",
        Label::ColorLime => "萊姆綠",
        Label::ColorYellow => "黃",
        Label::ColorAmber => "琥珀色",
        Label::ColorOrange => "橙",
        Label::ColorDeepOrange => "深橙",
        Label::ColorBrown => "棕",
        Label::ColorGrey => "灰",
        Label::ColorBlueGrey => "藍灰",
        Label::ColorBlack => "黑",
        Label::ColorWhite => "白",
        Label::ColorRed => "紅",
        Label::ColorGreen => "綠",
        Label::ColorBlue => "藍",
        Label::ColorHue => "色相",
        Label::ColorSaturation => "飽和度",
        Label::ColorAlpha => "Alpha",
        Label::ColorValue => "明度",
        Label::ColorHexCode => "十六進位",
        Label::InvalidHexColor => "請輸入三位或六位十六進位數，例如 #F80 或 #FF8800。",
        Label::ColorChannelRange => "請輸入 0 到 {max} 之間的數值。",
        Label::ColorCopied => "已將顏色複製到剪貼簿",
        Label::CopyColor => "將顏色複製到剪貼簿",
        Label::PickScreenColor => "從螢幕擷取顏色",
        Label::ColorFormat => "色彩格式",
        Label::Blur => "模糊",
        Label::Normal => "標準",
        Label::Italic => "斜體",
        Label::GradientFill => "漸層",
        Label::RotateClockwise => "順時針旋轉",
        Label::RotateCounterclockwise => "逆時針旋轉",
        Label::StartColor => "起始顏色",
        Label::EndColor => "結束顏色",
        Label::SwapColors => "交換顏色",
        Label::Transparent => "透明",
        Label::Plain => "純色",
        Label::Vertical => "垂直",
        Label::Horizontal => "水平",
        Label::Alternating => "交替",
        Label::Image => "圖片",
        Label::Seconds => "秒",
        Label::Tenths => "十分之一秒",
        Label::Hundredths => "百分之一秒",
        Label::Milliseconds => "毫秒",
        Label::Time => "時間",
        Label::Variable => "變數",
        Label::Empty => "空",
        Label::ComparisonTime => "比較時間",
        Label::ComparisonSegmentTime => "比較分段時間",
        Label::DontUpdate => "不更新",
        Label::OnStartingSegment => "分段開始時",
        Label::Contextual => "依情境",
        Label::OnEndingSegment => "分段結束時",
        Label::FontFamilyPlaceholder => "字型家族",
        Label::ChooseImage => "選擇圖片…",
        Label::ChangeImage => "變更圖片…",
        Label::FailedToOpenImageTitle => "無法開啟圖片",
        Label::FileChooserFailedTitle => "無法顯示檔案選擇器",
        Label::FileFormat => "格式：",
        Label::FileChooserUnavailable => "無法開啟檔案選擇器。",
        Label::FileChooserInterrupted => "檔案選擇器已關閉，未傳回檔案。",
        Label::FileChooserNotLocal => "所選檔案不在這台電腦上。",
        Label::ChooseBackgroundImageTitle => "選擇背景圖片",
        Label::SplitTime => "累計時間",
        Label::BestSegment => "最佳分段",
        Label::SegmentName => "分段名稱",
        Label::GroupName => "群組名稱",
        Label::NumberedRow => "第 {number} 列",
        Label::Icon => "圖示",
        Label::IconDisplayModeHidden => "隱藏",
        Label::IconDisplayModeBothRows => "兩列",
        Label::IconDisplayModeFirstRow => "第一列",
        Label::CopySuffix => " 副本",
        Label::HotkeyAlreadyInUseDescription => "此快捷鍵已指派給其他動作。",
        Label::MoveComponent => "移動元件",
        Label::ApplySettingsControls => "套用設定控制項",
        Label::MainComponents => "主要元件",
        Label::PaceAndComparisons => "配速與比較",
        Label::SegmentsAndStatistics => "分段與統計",
        Label::TextAndLayout => "文字與版面配置",
        Label::ComponentTitleDescription => {
            "顯示正在進行的遊戲名稱和類別。也可以顯示遊戲圖示、嘗試次數和成功完成的跑圖次數。"
        }
        Label::ComponentSplitsDescription => {
            "顯示所有累計時間的主要元件。每個分段以表格列呈現，包含分段圖示、名稱、與所選比較的時間差以及累計時間。清單支援捲動，因此不必一直顯示所有分段。"
        }
        Label::ComponentTimerDescription => {
            "以數位時鐘顯示目前跑圖的總時間。時間的顏色會根據目前跑圖相對於所選比較的表現變化。"
        }
        Label::ComponentDetailedTimerDescription => {
            "顯示兩個計時器，分別呈現目前跑圖的總時間和目前分段的時間。也可以顯示最多兩個比較的分段時間、分段圖示和名稱等資訊。"
        }
        Label::ComponentCurrentComparisonDescription => "顯示計時器目前使用的比較名稱。",
        Label::ComponentCurrentPaceDescription => {
            "預測目前跑圖的最終時間。剩餘部分會根據此元件選擇的比較預測。例如，選擇「最佳分段」比較，可根據最佳分段總和顯示目前跑圖最快可能達成的最終時間。"
        }
        Label::ComponentDeltaDescription => "顯示目前跑圖相對於所選比較領先或落後多少時間。",
        Label::ComponentGraphDescription => {
            "以圖表呈現整次跑圖相對於所選比較的領先或落後情況。各個時間差都會顯示為圖表上的點。"
        }
        Label::ComponentPbChanceDescription => {
            "顯示目前跑圖打破個人最佳的機率。沒有正在進行的跑圖時，顯示打破個人最佳的一般機率。跑圖進行中，機率會根據表現即時變化。"
        }
        Label::ComponentSegmentTimeDescription => {
            "顯示所選比較中目前分段的時間。若未指定比較，則使用計時器目前的比較。"
        }
        Label::ComponentPreviousSegmentDescription => {
            "根據所選比較顯示上一分段節省或損失的時間，也可以顯示上一分段的潛在可節省時間。當目前分段正在損失時間時，會切換到「即時分段」檢視，顯示正在損失的時間。"
        }
        Label::ComponentPossibleTimeSaveDescription => {
            "根據目前分段的最佳分段時間，顯示相對於所選比較還能節省多少時間。也可以顯示目前跑圖剩餘部分的「總可節省時間」。"
        }
        Label::ComponentSumOfBestDescription => {
            "根據過去所有跑圖收集的資訊，顯示完成目前類別最快可能達成的時間。這通常等於所有分段的最佳分段時間總和，但不一定如此：跳過分段可能產生合併分段，其時間可能比個別最佳分段時間的總和更快。因此這個名稱略有誤導，但基於歷史原因仍沿用。"
        }
        Label::ComponentTotalPlaytimeDescription => "顯示目前類別累計遊玩的總時間。",
        Label::ComponentTextDescription => {
            "顯示你指定的文字。可以是置中的單一文字，也可以分成左右兩部分，適合顯示標籤和數值。還可以顯示在分段編輯器中指定的自訂變數。"
        }
        Label::ComponentBlankSpaceDescription => {
            "除了背景之外不顯示任何內容的空白元件，主要用於在其他元件之間保留間距。"
        }
        Label::RowDescription => "水平排列的一列元件，將內部元件的版面配置方向改為水平。",
        Label::ColumnDescription => "垂直排列的一欄元件，將內部元件的版面配置方向改為垂直。",
        Label::ComponentCarouselDescription => {
            "一次顯示一個子元件並依序輪換。優先顯示內容有變更的子元件，否則依設定的時間間隔切換。"
        }
        Label::ComponentSeparatorDescription => "在元件之間繪製分隔線的簡單元件。",
        Label::ComponentVariableDescription => "建立文字元件，顯示自訂變數「{name}」的值。",
        Label::RemoveComparison => "移除比較",
        Label::IncreaseValue => "增加數值",
        Label::DecreaseValue => "減少數值",
        Label::ShowSuggestions => "顯示建議",
        Label::ClearHotkey => "清除快捷鍵",
        Label::HotkeyButtonTooltip => {
            "啟用此按鈕，然後按下並放開所需的快捷鍵。支援全域快捷鍵。尚未實作遊戲控制器按鈕的錄製。"
        }
        Label::Oblique => "傾斜",
        Label::Thin => "極細",
        Label::ExtraLight => "特細",
        Label::Light => "細體",
        Label::SemiLight => "偏細",
        Label::Medium => "中等",
        Label::SemiBold => "半粗",
        Label::Bold => "粗體",
        Label::ExtraBold => "特粗",
        Label::Black => "極粗",
        Label::ExtraBlack => "超粗",
        Label::UltraCondensed => "超窄",
        Label::ExtraCondensed => "特窄",
        Label::Condensed => "窄體",
        Label::SemiCondensed => "半窄",
        Label::SemiExpanded => "半寬",
        Label::Expanded => "寬體",
        Label::ExtraExpanded => "特寬",
        Label::UltraExpanded => "超寬",
        Label::DeltaOrSplitTime => "時間差或累計時間",
        Label::SegmentDelta => "分段時間差",
        Label::SegmentDeltaOrSegmentTime => "分段時間差或分段時間",
        Label::DeltaPlain => "純色時間差",
        Label::DeltaVertical => "垂直時間差",
        Label::DeltaHorizontal => "水平時間差",
        Label::ComparisonsMenu => "比較…",
        Label::CleaningMenu => "清理…",
        Label::ClearOnlyHistory => "僅清除歷史",
        Label::ClearOnlyHistoryDescription => {
            "分段會儲存所有跑圖的完整歷史，包括每個分段時間。這些資訊會被多個元件使用。你可以透過此操作清除歷史。個人最佳、最佳分段時間和比較不會受到影響。"
        }
        Label::ClearAllTimes => "清除所有時間",
        Label::ClearAllTimesDescription => {
            "移除分段中的所有時間，包括全部歷史，使分段完全清空，如同剛建立一樣。"
        }
        Label::CleanSumOfBest => "清理最佳分段總和",
        Label::CleanSumOfBestDescription => {
            "以互動方式移除分段歷史中可能導致最佳分段總和不準確的問題。如果你跳過了一個分段，那麼在下一次分段時，合併後的分段時間可能會快於各個最佳分段之和。此功能會列出所有此類情況，並在其中某些看起來有誤時讓你逐一刪除。"
        }
        Label::AddComparison => "新增比較",
        Label::AddComparisonDescription => "新增自訂比較，可在其中儲存任意時間。",
        Label::ImportComparison => "匯入比較",
        Label::ImportComparisonDescription => "將你提供的分段檔案中的個人最佳作為比較匯入。",
        Label::GenerateGoalComparison => "產生目標比較",
        Label::GenerateGoalComparisonDescription => {
            "根據你指定的目標時間產生自訂目標比較。比較中的時間會根據分段歷史自動分配，大致反映達到目標時間時各分段的累計時間。由於它是根據分段歷史計算的，目標時間會被限制在最佳分段總和與最差分段總和之間。比較只會針對目前選擇的計時方式產生。另一種計時方式的比較時間不會被修改，因此你可以使用另一種計時方式再次產生，以取得兩種計時方式的比較時間。"
        }
        Label::CopyComparisonDescription => {
            "將任何現有比較（包括個人最佳或任何其他自動提供的比較）複製為新的自訂比較。例如，你可以藉此將最近一次跑圖作為比較保留任意長的時間。"
        }
        Label::AddComparisonPrompt => "請輸入要新增的比較名稱：",
        Label::ComparisonAddError => "無法新增比較，名稱可能重複或為保留名稱。",
        Label::ImportComparisonPrompt => "請輸入要匯入的比較名稱：",
        Label::GenerateGoalComparisonPrompt => "請輸入要達到的時間：",
        Label::GenerateGoalComparisonError => "無法產生目標比較，請確認時間有效。",
        Label::CopyComparisonPrompt => "請選擇要複製的比較：",
        Label::CopyComparisonError => "無法複製比較，比較可能不存在。",
        Label::NothingToCleanUp => "沒有需要清理的內容。",
        Label::CleanPrompt => "清理？",
        Label::Add => "新增",
        Label::Import => "匯入",
        Label::Generate => "產生",
        Label::CopyAction => "複製",
    }
}

/// Format a UTC changelog date with the month in its full date context.
pub fn long_date(year: i32, month: u8, day: u8) -> String {
    format!("{year}年{month}月{day}日")
}
