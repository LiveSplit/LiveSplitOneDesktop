//! Simplified Chinese labels for application-owned UI text.
//! Locale selection and user-provided content stay with callers.

use crate::localization::Label;

pub const fn resolve(label: Label) -> &'static str {
    match label {
        Label::Rules => "规则",
        Label::RulesTimedWithoutLoads => "此游戏的跑图计时不含加载时间。",
        Label::RulesTimedWithGameTime => "此游戏的跑图以游戏时间计时。",
        Label::RulesRequireVideo => "此游戏的跑图需要视频证明。",
        Label::RulesTimedWithoutLoadsVideo => "此游戏的跑图计时不含加载时间，并且需要视频证明。",
        Label::RulesTimedWithGameTimeVideo => "此游戏的跑图以游戏时间计时，并且需要视频证明。",
        Label::LoadingSpeedrunCatalogue => "正在加载 Speedrun.com 游戏…",
        Label::LoadingSpeedrunGame => "正在加载 Speedrun.com 游戏详情…",
        Label::SpeedrunComLoadError => "无法加载 Speedrun.com 数据。",
        Label::SpeedrunComLoadErrorRetry => "无法加载 Speedrun.com 数据。点击以重试。",
        Label::RetrySpeedrunCom => "重试",
        Label::ChooseSpeedrunGame => "选择游戏以查看规则。",
        Label::SpeedrunGameNotFound => "在 Speedrun.com 上找不到此游戏。",
        Label::NoSpeedrunRules => "此分类暂无规则。",
        Label::LoadingRuleImages => "正在加载规则图片…",
        Label::RuleImagesError => "部分规则图片无法加载。",
        Label::OpenRulesLinkError => "无法打开链接。",
        Label::SpeedrunComIntegration => "Speedrun.com 集成",
        Label::Region => "地区",
        Label::RegionDescription => "正在游玩的游戏地区。",
        Label::Platform => "平台",
        Label::PlatformDescription => "游玩的游戏平台。",
        Label::UsesEmulator => "使用模拟器",
        Label::UsesEmulatorDescription => "是否使用模拟器进行游戏。",
        Label::SpeedrunComVariableTooltip => "Speedrun.com 上与游戏相关的变量。",
        Label::SpeedrunComIntegrationDescription => {
            "从 Speedrun.com 查询游戏名称、类别、变量、平台、地区和规则。"
        }

        Label::MenuFile => "文件",
        Label::MenuCloseWindow => "关闭窗口",
        Label::MenuEdit => "编辑",
        Label::MenuWindow => "窗口",
        Label::MenuAbout => "关于 {app}",
        Label::MenuSettings => "设置…",
        Label::MenuQuit => "退出 {app}",
        Label::MenuHide => "隐藏 {app}",
        Label::MenuHideOthers => "隐藏其他",
        Label::MenuShowAll => "全部显示",
        Label::MenuServices => "服务",
        Label::MenuMinimize => "最小化",
        Label::MenuZoom => "缩放",
        Label::MenuBringAllToFront => "前置全部窗口",

        Label::TheRunGgUploadKeyDescription => {
            "上传密钥允许 LiveSplit One 将跑图数据发送到你的 therun.gg 账户。点击此输入框旁的链接获取密钥。"
        }
        Label::TheRunGgUploadKey => "上传密钥",
        Label::ShowText => "显示文本",
        Label::HideText => "隐藏文本",
        Label::TheRunGgIntegration => "therun.gg 集成",
        Label::TheRunGgIntegrationDescription => {
            "与 therun.gg 集成，用于实时追踪跑图并自动上传统计数据。使用此功能需要 therun.gg 的上传密钥。"
        }
        Label::TheRunGgLiveTracking => "实时追踪",
        Label::TheRunGgLiveTrackingDescription => {
            "启用后，每次分段操作后都会将实时分段数据发送到 therun.gg，从而可以在网站上实时追踪跑图。"
        }
        Label::TheRunGgStatsUploading => "统计上传",
        Label::TheRunGgStatsUploadingDescription => {
            "启用后，每次重置或完成跑图后都会将分段文件上传到 therun.gg，自动将你的跑图与网站同步。"
        }
        Label::TheRunGgSetup => "获取上传密钥",
        Label::TheRunGgSetupFailed => "无法打开 therun.gg 设置页面。",
        Label::ActivateAutoSplitter => "启用",
        Label::DeactivateAutoSplitter => "停用",
        Label::AutoSplitterWebsite => "网站",
        Label::UseLocalAutoSplitter => "使用本地自动分段器",
        Label::AutoSplitterUsingCached => "更新失败。正在使用之前安装的自动分段器。",
        Label::AutoSplitterWebsiteFailed => "无法打开自动分段器网站。",
        Label::NoCompatibleAutoSplitters => "此游戏没有兼容的自动分段器。",
        Label::LoadAutoSplitterCatalog => "重试",
        Label::LoadingAutoSplitterCatalog => "正在查找自动分段器…",
        Label::InstallingAutoSplitter => "正在启用自动分段器…",
        Label::InvalidAutoSplitterDownload => "下载的文件不是 WebAssembly 模块。",
        Label::AutoSplitterDataDirectoryUnavailable => "无法找到应用程序数据文件夹。",
        Label::InvalidAutoSplitterCatalog => "自动分段器列表不完整或无效。",
        Label::AutoSplitterCatalogFailed => "无法加载自动分段器列表。",
        Label::AutoSplitter => "自动分段器",
        Label::AutoSplitterMenu => "自动分段器…",
        Label::Apply => "应用",
        Label::ChooseAutoSplitterTitle => "选择自动分段器",
        Label::WebAssemblyModules => "WebAssembly 模块",
        Label::AutoSplitterPathPlaceholder => "留空以禁用，或选择 .wasm 文件",
        Label::AutoSplitterDefaultPlaceholder => "留空以使用自动分段器的默认值",
        Label::ExpandSection => "展开",
        Label::CollapseSection => "折叠",
        Label::EnableAll => "全部启用",
        Label::DisableAll => "全部禁用",
        Label::ResetToDefaults => "恢复默认值",
        Label::ApplySplitsFailedTitle => "应用分段失败",
        Label::AutoSplitterFailedTitle => "自动分段器出错",
        Label::LoadConfiguredAutoSplitterFailed => "无法加载当前分段中配置的自动分段器。",
        Label::LoadSelectedAutoSplitterFailed => "无法加载所选的自动分段器。",
        Label::UnloadAutoSplitterFailed => "无法卸载当前的自动分段器。",
        Label::EmptySplitsError => "分段文件中没有任何分段。",
        Label::SelectOption => "请选择一个选项",
        Label::FileTypePattern => "{type} 文件",
        Label::AudioFiles => "音频文件",
        Label::VideoFiles => "视频文件",
        Label::TextFiles => "文本文件",
        Label::FontFiles => "字体文件",
        Label::Files => "文件",
        Label::CreateGroup => "建立群组",
        Label::RemoveGroup => "移除群组",
        Label::SubsplitDisplayModeFlat => "平铺",
        Label::SubsplitDisplayModeCurrentGroupExpanded => "当前分组展开",
        Label::SubsplitDisplayModeAllGroupsExpanded => "全部分组展开",

        Label::Yes => "是",
        Label::No => "否",
        Label::Ok => "确定",
        Label::Back => "后退",
        Label::Forward => "前进",
        Label::HistoryEmpty => "没有导航历史记录。",
        Label::HistoryBack => "可以后退。",
        Label::HistoryForward => "可以前进。",
        Label::HistoryBoth => "可以后退或前进。",
        Label::Cancel => "取消",
        Label::Undo => "撤销",
        Label::Redo => "重做",
        Label::Cut => "剪切",
        Label::OpenLink => "打开链接",
        Label::CopyLinkAddress => "复制链接地址",
        Label::Copy => "复制",
        Label::Paste => "粘贴",
        Label::Delete => "删除",
        Label::SelectAll => "全选",
        Label::Settings => "设置",
        Label::Language => "语言",
        Label::LanguageDescription => "设置应用程序使用的语言。",
        Label::Theme => "主题",
        Label::ThemeDescription => "设置应用程序使用浅色还是深色主题。",
        Label::ThemeLightMode => "浅色模式",
        Label::ThemeDarkMode => "深色模式",
        Label::AlwaysOnTop => "置顶",
        Label::AlwaysOnTopDescription => "使窗口始终位于其他窗口之上。",
        Label::SaveOnReset => "重置时保存",
        Label::SaveOnResetDescription => "确定在重置计时器时是否自动保存分段。",
        Label::HardwareAcceleration => "使用硬件加速",
        Label::HardwareAccelerationDescription => {
            "使用 GPU 进行渲染。关闭此选项可减少内存使用或排查图形问题。"
        }
        Label::RestartQuestionTitle => "现在重启 LiveSplit One 吗？",
        Label::RestartQuestionDescription => {
            "硬件加速设置的更改将在下次启动 LiveSplit One 时生效。"
        }
        Label::RestartNow => "立即重启",
        Label::Later => "稍后",
        Label::RestartFailed => "无法重启 LiveSplit One。请重新打开应用。",
        Label::GeneralHeading => "常规",
        Label::HotkeysHeading => "快捷键",
        Label::InvalidHotkeyTitle => "无效快捷键",
        Label::InvalidHotkeyDescription => "一个或多个快捷键无法解析。",
        Label::EnableGlobalHotkeys => "启用全局快捷键…",
        Label::HotkeyInputMonitoringRequired => {
            "请在 macOS 系统设置中允许监控键盘输入，以启用全局快捷键。你仍然可以使用计时器的控件。"
        }
        Label::HotkeyAccessibilityRequired => {
            "请在 macOS 系统设置中允许辅助功能访问，以启用全局快捷键。你仍然可以使用计时器的控件。"
        }
        Label::HotkeyPermissionRetryHelp => {
            "全局快捷键不可用。请使用下方的按钮授予访问权限或重试；其他设置仍然可以保存。"
        }
        Label::HotkeysUnavailableTitle => "全局快捷键不可用",
        Label::HotkeysUnavailableDescription => "全局快捷键不可用。你仍然可以使用计时器的控件。",
        Label::ApplyHotkeysFailedTitle => "应用快捷键失败",
        Label::SaveSettingsFailedTitle => "无法保存设置",
        Label::SaveSettingsFailedDescription => {
            "更改已在当前会话中生效，但无法保存。请解决下方问题后重试。"
        }
        Label::LoadSettingsFailedTitle => "无法加载设置",
        Label::LoadSettingsFailedDescription => {
            "计时器将在本次会话中使用默认设置。原设置文件已保留，不会被覆盖。"
        }
        Label::SettingsRecoveryRequired => {
            "请修复或移动下方的设置文件，然后重新启动应用程序，再保存偏好设置。"
        }
        Label::MainWindowTitle => "LiveSplit One",
        Label::TimerMenu => "计时器菜单",
        Label::About => "关于",
        Label::AboutVersionPrefix => "版本：",
        Label::AboutDescription => {
            "LiveSplit One 是 LiveSplit 的跨平台版本，是为速通玩家打造的简洁且高度可定制的计时器。"
        }
        Label::OpenBrowserFailedTitle => "无法打开浏览器",
        Label::AboutViewSource => "在 GitHub 上查看源代码",
        Label::AboutRecentChanges => "近期更改",
        Label::AboutContributors => "贡献者",
        Label::SettingsWindowTitle => "设置",
        Label::LayoutEditorTitle => "布局编辑器",
        Label::SplitsEditorTitle => "分段编辑器",
        Label::RunDetails => "跑图详情",
        Label::RegionLandmarkType => "区域",
        Label::EditorActions => "编辑器操作",
        Label::EditWhileRunningError => "计时器运行时无法编辑分段。",
        Label::StartTimer => "开始计时器",
        Label::Split => "分段",
        Label::Pause => "暂停",
        Label::Resume => "继续",
        Label::UndoSplit => "撤销分段",
        Label::Reset => "重置",
        Label::UndoAllPauses => "撤销全部暂停",
        Label::SkipSplit => "跳过分段",
        Label::CompareAgainst => "比较对象",
        Label::RealTime => "实时时间",
        Label::GameTime => "游戏时间",
        Label::Variables => "变量",
        Label::AddVariable => "添加变量",
        Label::NoVariables => "当前没有此游戏的自定义变量。",
        Label::AddVariablePrompt => "请输入要添加的自定义变量名称：",
        Label::CustomVariableTooltip => "由你指定的自定义变量。可以通过文本组件显示。",
        Label::Splits => "分段列表",
        Label::Layout => "布局",
        Label::IgnoreMouseWhileRunning => "计时器运行时忽略鼠标",
        Label::IgnoreMouseWhileRunningDescription => "计时器运行时，计时器窗口会忽略鼠标输入。",
        Label::Edit => "编辑…",
        Label::New => "新建",
        Label::Open => "打开…",
        Label::OpenSubmenu => "打开",
        Label::FromFile => "从文件…",
        Label::Save => "保存",
        Label::SaveAs => "另存为…",
        Label::OpenSplitsTitle => "打开分段",
        Label::OpenLayoutTitle => "打开布局",
        Label::SaveSplitsTitle => "保存分段",
        Label::SaveLayoutTitle => "保存布局",
        Label::OpenSplitsFailedTitle => "无法打开分段",
        Label::OpenLayoutFailedTitle => "无法打开布局",
        Label::FileSavedAsDifferentType => "此文件刚刚被保存为另一种类型的文档。",
        Label::SaveSplitsFailedTitle => "无法保存分段",
        Label::SaveLayoutFailedTitle => "无法保存布局",
        Label::UpdateTimesQuestionTitle => "更新时间？",
        Label::UpdateTimesQuestionDescription => "你刷新了自己的一些最佳时间。要更新它们吗？",
        Label::SaveSplitsQuestionTitle => "保存分段？",
        Label::SaveSplitsQuestionDescription => "你的分段已更新，但尚未保存。要现在保存吗？",
        Label::SaveLayoutQuestionTitle => "保存布局？",
        Label::SaveLayoutQuestionDescription => "你的布局已更新，但尚未保存。要现在保存吗？",
        Label::LiveSplitSplits => "LiveSplit 分段",
        Label::LiveSplitLayouts => "LiveSplit 布局",
        Label::LiveSplitOneLayouts => "LiveSplit One 布局",
        Label::AllFiles => "所有文件",
        Label::Exit => "退出",
        Label::AddComponent => "添加组件",
        Label::RemoveComponent => "移除组件",
        Label::DuplicateComponent => "复制组件",
        Label::MoveComponentUp => "组件上移",
        Label::MoveComponentDown => "组件下移",
        Label::Component => "组件",
        Label::Title => "标题",
        Label::Graph => "图表",
        Label::CurrentComparison => "当前比较",
        Label::CustomVariableNoneAvailable => "没有可用变量",
        Label::CustomVariableNoneAvailableTooltip => {
            "可在编辑分段时的变量标签页中定义自定义变量。自动分段器也可自动提供额外的自定义变量。"
        }
        Label::Text => "文本",
        Label::Timer => "计时器",
        Label::DetailedTimer => "详细计时器",
        Label::SegmentTime => "分段时间",
        Label::TotalPlaytime => "总游玩时间",
        Label::CurrentPace => "当前配速",
        Label::Delta => "差值",
        Label::PbChance => "PB概率",
        Label::PossibleTimeSave => "可节省时间",
        Label::PreviousSegment => "上一个分段",
        Label::SumOfBest => "最佳分段总和",
        Label::Row => "行",
        Label::Column => "列",
        Label::Carousel => "轮播",
        Label::BlankSpace => "空白",
        Label::Separator => "分隔线",
        Label::Rename => "重命名",
        Label::RenameComparison => "重命名比较",
        Label::CopyComparison => "复制比较",
        Label::InsertAbove => "在上方插入",
        Label::InsertBelow => "在下方插入",
        Label::RemoveSegment => "删除分段",
        Label::MoveUp => "上移",
        Label::MoveDown => "下移",
        Label::SetSegmentIcon => "设置分段图标",
        Label::RemoveSegmentIcon => "移除分段图标",
        Label::SetIcon => "设置图标",
        Label::RemoveIcon => "移除图标",
        Label::ChooseGameIconTitle => "选择游戏图标",
        Label::ChooseSegmentIconTitle => "选择分段图标",
        Label::NoGameIcon => "无游戏图标",
        Label::Current => "当前：",
        Label::ComparisonNameInvalidOrExists => "比较名称无效或已存在。",
        Label::Game => "游戏",
        Label::Category => "类别",
        Label::StartTimerAt => "开始计时于",
        Label::Attempts => "尝试次数",
        Label::InvalidTimerOffset => "请输入起始时间，例如 -0:05。",
        Label::InvalidAttemptCount => "请输入 0 到 4294967295 之间的整数。",
        Label::EnterInteger => "请输入整数。",
        Label::EnterUnsignedInteger => "请输入零或正整数。",
        Label::EnterSmallerInteger => "请输入较小的整数。",
        Label::EnterLargerInteger => "请输入较大的整数。",
        Label::InvalidSegmentTime => "请输入大于或等于零的时间，或将此字段留空。",
        Label::NewName => "新名称",
        Label::ComparisonName => "比较名称",
        Label::NoSettingsAvailable => "当前选择没有可用设置。",
        Label::Automatic => "自动",
        Label::Auto => "自动",
        Label::Left => "左",
        Label::Center => "居中",
        Label::Style => "样式",
        Label::Weight => "字重",
        Label::Stretch => "拉伸",
        Label::PercentSuffix => "%",
        Label::NotSpecified => "未指定",
        Label::CustomColor => "自定义颜色",
        Label::DefaultFont => "默认字体",
        Label::CustomFont => "自定义字体",
        Label::FontPreview => "字体预览",
        Label::FontVariantUnavailable => "此字体系列没有匹配的字型。",
        Label::ImagePreview => "图像预览",
        Label::ImagePreviewUnavailable => "无法预览图像",
        Label::Brightness => "亮度",
        Label::Opacity => "不透明度",
        Label::ColorPink => "粉红",
        Label::ColorPurple => "紫",
        Label::ColorDeepPurple => "深紫",
        Label::ColorIndigo => "靛蓝",
        Label::ColorLightBlue => "浅蓝",
        Label::ColorCyan => "青",
        Label::ColorTeal => "蓝绿",
        Label::ColorLightGreen => "浅绿",
        Label::ColorLime => "青柠绿",
        Label::ColorYellow => "黄",
        Label::ColorAmber => "琥珀色",
        Label::ColorOrange => "橙",
        Label::ColorDeepOrange => "深橙",
        Label::ColorBrown => "棕",
        Label::ColorGrey => "灰",
        Label::ColorBlueGrey => "蓝灰",
        Label::ColorBlack => "黑",
        Label::ColorWhite => "白",
        Label::ColorRed => "红",
        Label::ColorGreen => "绿",
        Label::ColorBlue => "蓝",
        Label::ColorHue => "色相",
        Label::ColorSaturation => "饱和度",
        Label::ColorAlpha => "Alpha",
        Label::ColorValue => "明度",
        Label::ColorHexCode => "十六进制",
        Label::InvalidHexColor => "请输入三位或六位十六进制数，例如 #F80 或 #FF8800。",
        Label::ColorChannelRange => "请输入 0 到 {max} 之间的数值。",
        Label::ColorCopied => "颜色已复制到剪贴板",
        Label::CopyColor => "将颜色复制到剪贴板",
        Label::PickScreenColor => "从屏幕拾取颜色",
        Label::ColorFormat => "颜色格式",
        Label::Blur => "模糊",
        Label::Normal => "常规",
        Label::Italic => "斜体",
        Label::GradientFill => "渐变",
        Label::RotateClockwise => "顺时针旋转",
        Label::RotateCounterclockwise => "逆时针旋转",
        Label::StartColor => "起始颜色",
        Label::EndColor => "结束颜色",
        Label::SwapColors => "交换颜色",
        Label::Transparent => "透明",
        Label::Plain => "纯色",
        Label::Vertical => "垂直",
        Label::Horizontal => "水平",
        Label::Alternating => "交替",
        Label::Image => "图片",
        Label::Seconds => "秒",
        Label::Tenths => "十分之一秒",
        Label::Hundredths => "百分之一秒",
        Label::Milliseconds => "毫秒",
        Label::Time => "时间",
        Label::Variable => "变量",
        Label::Empty => "空",
        Label::ComparisonTime => "比较时间",
        Label::ComparisonSegmentTime => "比较分段时间",
        Label::DontUpdate => "不更新",
        Label::OnStartingSegment => "分段开始时",
        Label::Contextual => "上下文",
        Label::OnEndingSegment => "分段结束时",
        Label::FontFamilyPlaceholder => "字体族",
        Label::ChooseImage => "选择图片…",
        Label::ChangeImage => "更改图片…",
        Label::FailedToOpenImageTitle => "无法打开图片",
        Label::FileChooserFailedTitle => "无法显示文件选择器",
        Label::FileFormat => "格式：",
        Label::FileChooserUnavailable => "无法打开文件选择器。",
        Label::FileChooserInterrupted => "文件选择器已关闭，未返回文件。",
        Label::FileChooserNotLocal => "所选文件不在这台计算机上。",
        Label::ChooseBackgroundImageTitle => "选择背景图片",
        Label::SplitTime => "累计时间",
        Label::BestSegment => "最佳分段",
        Label::SegmentName => "分段名称",
        Label::GroupName => "群组名称",
        Label::NumberedRow => "第 {number} 行",
        Label::Icon => "图标",
        Label::IconDisplayModeHidden => "隐藏",
        Label::IconDisplayModeBothRows => "两行",
        Label::IconDisplayModeFirstRow => "第一行",
        Label::CopySuffix => " 副本",
        Label::HotkeyAlreadyInUseDescription => "该快捷键已分配给其他操作。",
        Label::MoveComponent => "移动组件",
        Label::ApplySettingsControls => "应用设置控件",
        Label::MainComponents => "主要组件",
        Label::PaceAndComparisons => "配速与比较",
        Label::SegmentsAndStatistics => "分段与统计",
        Label::TextAndLayout => "文本与布局",
        Label::ComponentTitleDescription => {
            "显示游戏名称与类别，可显示游戏图标、尝试次数和完成次数。"
        }
        Label::ComponentSplitsDescription => {
            "显示所有分段时间的主要组件，表格展示图标、名称、差值与时间，可滚动。"
        }
        Label::ComponentTimerDescription => "以数字时钟显示总时间，颜色随跑图表现变化。",
        Label::ComponentDetailedTimerDescription => {
            "显示总时间与当前分段时间，还可显示比较时间、分段图标和名称等。"
        }
        Label::ComponentCurrentComparisonDescription => "显示当前计时器比较对象名称。",
        Label::ComponentCurrentPaceDescription => {
            "预测本次跑图最终时间，可基于选定比较（如最佳分段）进行预测。"
        }
        Label::ComponentDeltaDescription => "显示相比较较的领先/落后。",
        Label::ComponentGraphDescription => "可视化整段跑图相比较较的领先/落后，显示各分段差值点。",
        Label::ComponentPbChanceDescription => "显示当前跑图击败个人最佳的概率，跑图中动态变化。",
        Label::ComponentSegmentTimeDescription => {
            "显示当前分段相对选定比较的时间，未指定时使用当前比较。"
        }
        Label::ComponentPreviousSegmentDescription => {
            "显示上一分段得失时间，可显示潜在节省时间，并在当前分段落后时显示实时分段。"
        }
        Label::ComponentPossibleTimeSaveDescription => {
            "显示当前分段可节省时间，并可显示剩余总可节省时间。"
        }
        Label::ComponentSumOfBestDescription => "基于历史跑图显示完成本类别的最快可能时间。",
        Label::ComponentTotalPlaytimeDescription => "显示当前类别的总游玩时长。",
        Label::ComponentTextDescription => {
            "显示指定文本，可单行居中或左右文本，也可显示自定义变量。"
        }
        Label::ComponentBlankSpaceDescription => "仅显示背景的空组件，用作间距。",
        Label::RowDescription => "一行水平排列的组件，改变内部组件的布局方向。",
        Label::ColumnDescription => "一列垂直排列的组件，改变内部组件的布局方向。",
        Label::ComponentCarouselDescription => {
            "一次只显示一个子组件并在它们之间轮换。会优先显示内容发生变化的子组件，否则按设定时间间隔切换。"
        }
        Label::ComponentSeparatorDescription => "在组件之间渲染分隔线。",
        Label::ComponentVariableDescription => "创建显示自定义变量“{name}”的文本组件。",
        Label::RemoveComparison => "移除比较",
        Label::IncreaseValue => "增大数值",
        Label::DecreaseValue => "减小数值",
        Label::ShowSuggestions => "显示建议",
        Label::ClearHotkey => "清除快捷键",
        Label::HotkeyButtonTooltip => {
            "激活此按钮，然后按下并松开所需的快捷键。支持全局快捷键。尚未实现游戏手柄按钮的录制。"
        }
        Label::Oblique => "倾斜",
        Label::Thin => "极细",
        Label::ExtraLight => "特细",
        Label::Light => "细体",
        Label::SemiLight => "偏细",
        Label::Medium => "中等",
        Label::SemiBold => "半粗",
        Label::Bold => "粗体",
        Label::ExtraBold => "特粗",
        Label::Black => "极粗",
        Label::ExtraBlack => "超粗",
        Label::UltraCondensed => "超窄",
        Label::ExtraCondensed => "特窄",
        Label::Condensed => "窄体",
        Label::SemiCondensed => "半窄",
        Label::SemiExpanded => "半扩展",
        Label::Expanded => "扩展",
        Label::ExtraExpanded => "特扩展",
        Label::UltraExpanded => "超扩展",
        Label::DeltaOrSplitTime => "差值或累计时间",
        Label::SegmentDelta => "分段差值",
        Label::SegmentDeltaOrSegmentTime => "分段差值或分段时间",
        Label::DeltaPlain => "纯色差值",
        Label::DeltaVertical => "垂直差值",
        Label::DeltaHorizontal => "水平差值",
        Label::ComparisonsMenu => "比较…",
        Label::CleaningMenu => "清理…",
        Label::ClearOnlyHistory => "仅清除历史",
        Label::ClearOnlyHistoryDescription => {
            "分段会保存所有跑图的完整历史，包括每个分段时间。这些信息会被多个组件使用。你可以通过此操作清除历史。个人最佳、最佳分段时间和比较不会受到影响。"
        }
        Label::ClearAllTimes => "清除所有时间",
        Label::ClearAllTimesDescription => {
            "移除分段中的所有时间，包括全部历史，使分段完全清空，如同刚刚创建一样。"
        }
        Label::CleanSumOfBest => "清理最佳分段总和",
        Label::CleanSumOfBestDescription => {
            "以交互方式移除分段历史中可能导致最佳分段总和不准确的问题。如果你跳过了一个分段，那么在下一次分段时，合并后的分段时间可能会快于各个最佳分段之和。此功能会列出所有此类情况，并在其中某些看起来有误时让你逐个删除。"
        }
        Label::AddComparison => "添加比较",
        Label::AddComparisonDescription => "添加新的自定义比较，可存放任意时间。",
        Label::ImportComparison => "导入比较",
        Label::ImportComparisonDescription => "将你提供的分段文件中的个人最佳作为比较导入。",
        Label::GenerateGoalComparison => "生成目标比较",
        Label::GenerateGoalComparisonDescription => {
            "根据你指定的目标时间生成自定义目标比较。比较中的时间会根据分段历史自动分配，大致反映达到目标时间时各分段的累计时间。由于它是根据分段历史计算的，目标时间被限制在最佳分段总和与最差分段总和之间。比较只会针对当前选择的计时方式生成。另一种计时方式的比较时间不会被修改，因此你可以使用另一种计时方式再次生成，以获得两种计时方式的比较时间。"
        }
        Label::CopyComparisonDescription => {
            "将任何现有比较（包括个人最佳或任何其他自动提供的比较）复制为新的自定义比较。例如，你可以借此将最近一次跑图作为比较保留任意长的时间。"
        }
        Label::AddComparisonPrompt => "请输入要添加的比较名称：",
        Label::ComparisonAddError => "无法添加比较，可能重复或为保留名称。",
        Label::ImportComparisonPrompt => "请输入要导入的比较名称：",
        Label::GenerateGoalComparisonPrompt => "请输入要达到的时间：",
        Label::GenerateGoalComparisonError => "生成目标比较失败，请确保时间有效。",
        Label::CopyComparisonPrompt => "请选择要复制的比较：",
        Label::CopyComparisonError => "复制比较失败，比较可能不存在。",
        Label::NothingToCleanUp => "没有需要清理的内容。",
        Label::CleanPrompt => "清理？",
        Label::Add => "添加",
        Label::Import => "导入",
        Label::Generate => "生成",
        Label::CopyAction => "复制",
    }
}

/// Format a UTC changelog date with the month in its full date context.
pub fn long_date(year: i32, month: u8, day: u8) -> String {
    format!("{year}年{month}月{day}日")
}
