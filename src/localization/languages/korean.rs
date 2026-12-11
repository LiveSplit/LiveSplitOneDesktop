//! Korean labels for application-owned UI text.
//! Locale selection and user-provided content stay with callers.

use crate::localization::Label;

pub const fn resolve(label: Label) -> &'static str {
    match label {
        Label::Rules => "규칙",
        Label::RulesTimedWithoutLoads => "이 게임의 런은 로드 시간을 제외하여 측정됩니다.",
        Label::RulesTimedWithGameTime => "이 게임의 런은 게임 시간으로 측정됩니다.",
        Label::RulesRequireVideo => "이 게임의 런에는 영상 증명이 필요합니다.",
        Label::RulesTimedWithoutLoadsVideo => {
            "이 게임의 런은 로드 시간을 제외하여 측정되며, 영상 증명이 필요합니다."
        }
        Label::RulesTimedWithGameTimeVideo => {
            "이 게임의 런은 게임 시간으로 측정되며, 영상 증명이 필요합니다."
        }
        Label::LoadingSpeedrunCatalogue => "Speedrun.com 게임을 불러오는 중…",
        Label::LoadingSpeedrunGame => "Speedrun.com 게임 정보를 불러오는 중…",
        Label::SpeedrunComLoadError => "Speedrun.com 데이터를 불러오지 못했습니다.",
        Label::SpeedrunComLoadErrorRetry => {
            "Speedrun.com 데이터를 불러오지 못했습니다. 클릭하여 다시 시도합니다."
        }
        Label::RetrySpeedrunCom => "다시 시도",
        Label::ChooseSpeedrunGame => "규칙을 보려면 게임을 선택하세요.",
        Label::SpeedrunGameNotFound => "Speedrun.com에서 이 게임을 찾을 수 없습니다.",
        Label::NoSpeedrunRules => "이 카테고리에 대한 규칙이 없습니다.",
        Label::LoadingRuleImages => "규칙 이미지를 불러오는 중…",
        Label::RuleImagesError => "일부 규칙 이미지를 불러오지 못했습니다.",
        Label::OpenRulesLinkError => "링크를 열 수 없습니다.",
        Label::SpeedrunComIntegration => "Speedrun.com 통합",
        Label::Region => "지역",
        Label::RegionDescription => "플레이 중인 게임의 지역입니다.",
        Label::Platform => "플랫폼",
        Label::PlatformDescription => "게임을 플레이하는 플랫폼입니다.",
        Label::UsesEmulator => "에뮬레이터 사용",
        Label::UsesEmulatorDescription => "에뮬레이터 사용 여부입니다.",
        Label::SpeedrunComVariableTooltip => "게임에 대한 Speedrun.com 변수입니다.",
        Label::SpeedrunComIntegrationDescription => {
            "Speedrun.com에서 게임 이름, 카테고리, 변수, 플랫폼, 지역 및 규칙을 조회합니다."
        }

        Label::MenuFile => "파일",
        Label::MenuCloseWindow => "창 닫기",
        Label::MenuEdit => "편집",
        Label::MenuWindow => "윈도우",
        Label::MenuAbout => "{app}에 관하여",
        Label::MenuSettings => "설정…",
        Label::MenuQuit => "{app} 종료",
        Label::MenuHide => "{app} 가리기",
        Label::MenuHideOthers => "기타 가리기",
        Label::MenuShowAll => "모두 보기",
        Label::MenuServices => "서비스",
        Label::MenuMinimize => "최소화",
        Label::MenuZoom => "확대/축소",
        Label::MenuBringAllToFront => "모두 앞으로 가져오기",

        Label::TheRunGgUploadKeyDescription => {
            "업로드 키를 사용하면 LiveSplit One에서 therun.gg 계정으로 런 데이터를 보낼 수 있습니다. 이 입력란 옆의 링크에서 키를 받으세요."
        }
        Label::TheRunGgUploadKey => "업로드 키",
        Label::ShowText => "텍스트 표시",
        Label::HideText => "텍스트 숨기기",
        Label::TheRunGgIntegration => "therun.gg 통합",
        Label::TheRunGgIntegrationDescription => {
            "therun.gg와 통합하여 런 실시간 추적과 통계 자동 업로드를 제공합니다. 이 기능을 사용하려면 therun.gg 업로드 키가 필요합니다."
        }
        Label::TheRunGgLiveTracking => "실시간 추적",
        Label::TheRunGgLiveTrackingDescription => {
            "활성화하면 스플릿 동작을 할 때마다 실시간 스플릿 데이터가 therun.gg로 전송되어 웹사이트에서 런을 실시간으로 추적할 수 있습니다."
        }
        Label::TheRunGgStatsUploading => "통계 업로드",
        Label::TheRunGgStatsUploadingDescription => {
            "활성화하면 리셋하거나 런을 완료할 때마다 스플릿 파일이 therun.gg에 업로드되어 런 기록이 웹사이트와 자동으로 동기화됩니다."
        }
        Label::TheRunGgSetup => "업로드 키 받기",
        Label::TheRunGgSetupFailed => "therun.gg 설정 페이지를 열 수 없습니다.",
        Label::ActivateAutoSplitter => "활성화",
        Label::DeactivateAutoSplitter => "비활성화",
        Label::AutoSplitterWebsite => "웹사이트",
        Label::UseLocalAutoSplitter => "로컬 자동 스플리터 사용",
        Label::AutoSplitterUsingCached => {
            "업데이트에 실패했습니다. 이전에 설치된 자동 스플리터를 사용합니다."
        }
        Label::AutoSplitterWebsiteFailed => "자동 스플리터 웹사이트를 열지 못했습니다.",
        Label::NoCompatibleAutoSplitters => "이 게임에 호환되는 자동 스플리터가 없습니다.",
        Label::LoadAutoSplitterCatalog => "다시 시도",
        Label::LoadingAutoSplitterCatalog => "자동 스플리터를 찾는 중…",
        Label::InstallingAutoSplitter => "자동 스플리터를 활성화하는 중…",
        Label::InvalidAutoSplitterDownload => "다운로드한 파일이 WebAssembly 모듈이 아닙니다.",
        Label::AutoSplitterDataDirectoryUnavailable => {
            "애플리케이션 데이터 폴더를 찾을 수 없습니다."
        }
        Label::InvalidAutoSplitterCatalog => "자동 스플리터 목록이 불완전하거나 유효하지 않습니다.",
        Label::AutoSplitterCatalogFailed => "자동 스플리터 목록을 불러오지 못했습니다.",
        Label::AutoSplitter => "자동 스플리터",
        Label::AutoSplitterMenu => "자동 스플리터…",
        Label::Apply => "적용",
        Label::ChooseAutoSplitterTitle => "자동 스플리터 선택",
        Label::WebAssemblyModules => "WebAssembly 모듈",
        Label::AutoSplitterPathPlaceholder => "비워서 비활성화하거나 .wasm 파일을 선택하세요",
        Label::AutoSplitterDefaultPlaceholder => "자동 스플리터의 기본값을 사용하려면 비워 두세요",
        Label::ExpandSection => "펼치기",
        Label::CollapseSection => "접기",
        Label::EnableAll => "모두 활성화",
        Label::DisableAll => "모두 비활성화",
        Label::ResetToDefaults => "기본값으로 초기화",
        Label::ApplySplitsFailedTitle => "스플릿 적용 실패",
        Label::AutoSplitterFailedTitle => "자동 스플리터 실패",
        Label::LoadConfiguredAutoSplitterFailed => {
            "현재 스플릿에 설정된 자동 스플리터를 불러오지 못했습니다."
        }
        Label::LoadSelectedAutoSplitterFailed => "선택한 자동 스플리터를 불러오지 못했습니다.",
        Label::UnloadAutoSplitterFailed => "현재 자동 스플리터를 언로드하지 못했습니다.",
        Label::EmptySplitsError => "스플릿에 세그먼트가 없습니다.",
        Label::SelectOption => "옵션 선택",
        Label::FileTypePattern => "{type} 파일",
        Label::AudioFiles => "오디오 파일",
        Label::VideoFiles => "비디오 파일",
        Label::TextFiles => "텍스트 파일",
        Label::FontFiles => "글꼴 파일",
        Label::Files => "파일",
        Label::CreateGroup => "그룹 만들기",
        Label::RemoveGroup => "그룹 해제",
        Label::SubsplitDisplayModeFlat => "플랫",
        Label::SubsplitDisplayModeCurrentGroupExpanded => "현재 그룹 펼침",
        Label::SubsplitDisplayModeAllGroupsExpanded => "모든 그룹 펼침",

        Label::Yes => "예",
        Label::No => "아니요",
        Label::Ok => "확인",
        Label::Back => "뒤로",
        Label::Forward => "앞으로",
        Label::HistoryEmpty => "탐색 기록이 없습니다.",
        Label::HistoryBack => "뒤로 갈 수 있습니다.",
        Label::HistoryForward => "앞으로 갈 수 있습니다.",
        Label::HistoryBoth => "뒤로 또는 앞으로 갈 수 있습니다.",
        Label::Cancel => "취소",
        Label::Undo => "실행 취소",
        Label::Redo => "다시 실행",
        Label::Cut => "잘라내기",
        Label::OpenLink => "링크 열기",
        Label::CopyLinkAddress => "링크 주소 복사",
        Label::Copy => "복사",
        Label::Paste => "붙여넣기",
        Label::Delete => "삭제",
        Label::SelectAll => "모두 선택",
        Label::Settings => "설정",
        Label::Language => "언어",
        Label::LanguageDescription => "애플리케이션에서 사용되는 언어를 설정합니다.",
        Label::Theme => "테마",
        Label::ThemeDescription => "애플리케이션에서 라이트 또는 다크 테마를 사용할지 설정합니다.",
        Label::ThemeLightMode => "라이트 모드",
        Label::ThemeDarkMode => "다크 모드",
        Label::AlwaysOnTop => "항상 위",
        Label::AlwaysOnTopDescription => "창을 항상 다른 창 위에 표시합니다.",
        Label::SaveOnReset => "리셋 시 저장",
        Label::SaveOnResetDescription => {
            "타이머를 리셋할 때 스플릿을 자동으로 저장할지 여부를 결정합니다."
        }
        Label::HardwareAcceleration => "하드웨어 가속 사용",
        Label::HardwareAccelerationDescription => {
            "렌더링에 GPU를 사용합니다. 메모리 사용량을 줄이거나 그래픽 문제를 해결하려면 끄세요."
        }
        Label::RestartQuestionTitle => "지금 LiveSplit One을 다시 시작할까요?",
        Label::RestartQuestionDescription => {
            "하드웨어 가속 설정 변경 사항은 다음에 LiveSplit One을 시작할 때 적용됩니다."
        }
        Label::RestartNow => "지금 다시 시작",
        Label::Later => "나중에",
        Label::RestartFailed => "LiveSplit One을 다시 시작할 수 없습니다. 앱을 다시 열어 주세요.",
        Label::GeneralHeading => "일반",
        Label::HotkeysHeading => "단축키",
        Label::InvalidHotkeyTitle => "잘못된 단축키",
        Label::InvalidHotkeyDescription => "하나 이상의 단축키를 해석할 수 없습니다.",
        Label::EnableGlobalHotkeys => "전역 단축키 활성화…",
        Label::HotkeyInputMonitoringRequired => {
            "전역 단축키를 활성화하려면 macOS 시스템 설정에서 키보드 입력 모니터링을 허용하세요. 타이머의 컨트롤은 계속 사용할 수 있습니다."
        }
        Label::HotkeyAccessibilityRequired => {
            "전역 단축키를 활성화하려면 macOS 시스템 설정에서 손쉬운 사용 접근을 허용하세요. 타이머의 컨트롤은 계속 사용할 수 있습니다."
        }
        Label::HotkeyPermissionRetryHelp => {
            "전역 단축키를 사용할 수 없습니다. 아래 버튼으로 접근을 허용하거나 다시 시도하세요. 다른 설정은 계속 저장할 수 있습니다."
        }
        Label::HotkeysUnavailableTitle => "전역 단축키를 사용할 수 없음",
        Label::HotkeysUnavailableDescription => {
            "전역 단축키를 사용할 수 없습니다. 타이머의 컨트롤은 계속 사용할 수 있습니다."
        }
        Label::ApplyHotkeysFailedTitle => "단축키 적용 실패",
        Label::SaveSettingsFailedTitle => "설정 저장 실패",
        Label::SaveSettingsFailedDescription => {
            "변경 사항이 현재 세션에 적용되었지만 저장하지 못했습니다. 아래 문제를 해결한 후 다시 시도하세요."
        }
        Label::LoadSettingsFailedTitle => "설정 불러오기 실패",
        Label::LoadSettingsFailedDescription => {
            "이번 세션에서는 타이머가 기본 설정을 사용합니다. 원래 설정 파일은 보존되며 덮어쓰지 않습니다."
        }
        Label::SettingsRecoveryRequired => {
            "아래 설정 파일을 복구하거나 이동한 후, 애플리케이션을 다시 시작한 다음 설정을 저장하세요."
        }
        Label::MainWindowTitle => "LiveSplit One",
        Label::TimerMenu => "타이머 메뉴",
        Label::About => "정보",
        Label::AboutVersionPrefix => "버전:",
        Label::AboutDescription => {
            "LiveSplit One은 LiveSplit의 멀티플랫폼 버전으로, 스피드러너를 위한 세련되고 높은 사용자 지정이 가능한 타이머입니다."
        }
        Label::OpenBrowserFailedTitle => "브라우저 열기 실패",
        Label::AboutViewSource => "GitHub에서 소스 코드 보기",
        Label::AboutRecentChanges => "최근 변경 사항",
        Label::AboutContributors => "기여자",
        Label::SettingsWindowTitle => "설정",
        Label::LayoutEditorTitle => "레이아웃 편집기",
        Label::SplitsEditorTitle => "스플릿 편집기",
        Label::RunDetails => "런 세부 정보",
        Label::RegionLandmarkType => "지역",
        Label::EditorActions => "편집기 작업",
        Label::EditWhileRunningError => "타이머가 실행 중일 때는 스플릿을 편집할 수 없습니다.",
        Label::StartTimer => "타이머 시작",
        Label::Split => "스플릿",
        Label::Pause => "일시정지",
        Label::Resume => "재개",
        Label::UndoSplit => "스플릿 되돌리기",
        Label::Reset => "리셋",
        Label::UndoAllPauses => "모든 일시정지 취소",
        Label::SkipSplit => "스플릿 건너뛰기",
        Label::CompareAgainst => "비교 기준",
        Label::RealTime => "실시간",
        Label::GameTime => "게임 시간",
        Label::Variables => "변수",
        Label::AddVariable => "변수 추가",
        Label::NoVariables => "이 게임에는 현재 사용자 지정 변수가 없습니다.",
        Label::AddVariablePrompt => "추가할 사용자 지정 변수 이름을 입력하세요:",
        Label::CustomVariableTooltip => {
            "사용자가 지정한 변수입니다. 텍스트 컴포넌트로 표시할 수 있습니다."
        }
        Label::Splits => "스플릿",
        Label::Layout => "레이아웃",
        Label::IgnoreMouseWhileRunning => "실행 중 마우스 무시",
        Label::IgnoreMouseWhileRunningDescription => {
            "타이머가 실행되는 동안 타이머 창이 마우스 입력을 무시합니다."
        }
        Label::Edit => "편집…",
        Label::New => "새로 만들기",
        Label::Open => "열기…",
        Label::OpenSubmenu => "열기",
        Label::FromFile => "파일에서…",
        Label::Save => "저장",
        Label::SaveAs => "다른 이름으로 저장…",
        Label::OpenSplitsTitle => "스플릿 열기",
        Label::OpenLayoutTitle => "레이아웃 열기",
        Label::SaveSplitsTitle => "스플릿 저장",
        Label::SaveLayoutTitle => "레이아웃 저장",
        Label::OpenSplitsFailedTitle => "스플릿 열기 실패",
        Label::OpenLayoutFailedTitle => "레이아웃 열기 실패",
        Label::FileSavedAsDifferentType => "이 파일은 방금 다른 문서 형식으로 저장되었습니다.",
        Label::SaveSplitsFailedTitle => "스플릿 저장 실패",
        Label::SaveLayoutFailedTitle => "레이아웃 저장 실패",
        Label::UpdateTimesQuestionTitle => "기록을 업데이트할까요?",
        Label::UpdateTimesQuestionDescription => {
            "최고 기록 중 일부를 갱신했습니다. 지금 업데이트할까요?"
        }
        Label::SaveSplitsQuestionTitle => "스플릿을 저장할까요?",
        Label::SaveSplitsQuestionDescription => {
            "스플릿이 업데이트되었지만 아직 저장되지 않았습니다. 지금 저장할까요?"
        }
        Label::SaveLayoutQuestionTitle => "레이아웃을 저장할까요?",
        Label::SaveLayoutQuestionDescription => {
            "레이아웃이 업데이트되었지만 아직 저장되지 않았습니다. 지금 저장할까요?"
        }
        Label::LiveSplitSplits => "LiveSplit 스플릿",
        Label::LiveSplitLayouts => "LiveSplit 레이아웃",
        Label::LiveSplitOneLayouts => "LiveSplit One 레이아웃",
        Label::AllFiles => "모든 파일",
        Label::Exit => "종료",
        Label::AddComponent => "컴포넌트 추가",
        Label::RemoveComponent => "컴포넌트 제거",
        Label::DuplicateComponent => "컴포넌트 복제",
        Label::MoveComponentUp => "컴포넌트 위로",
        Label::MoveComponentDown => "컴포넌트 아래로",
        Label::Component => "컴포넌트",
        Label::Title => "제목",
        Label::Graph => "그래프",
        Label::CurrentComparison => "현재 비교",
        Label::CustomVariableNoneAvailable => "사용 가능한 변수가 없습니다",
        Label::CustomVariableNoneAvailableTooltip => {
            "스플릿 편집의 변수 탭에서 사용자 지정 변수를 정의할 수 있습니다. 추가 사용자 지정 변수는 자동 스플리터가 자동으로 제공할 수 있습니다."
        }
        Label::Text => "텍스트",
        Label::Timer => "타이머",
        Label::DetailedTimer => "상세 타이머",
        Label::SegmentTime => "세그먼트 시간",
        Label::TotalPlaytime => "총 플레이 시간",
        Label::CurrentPace => "현재 페이스",
        Label::Delta => "차이",
        Label::PbChance => "PB 가능성",
        Label::PossibleTimeSave => "가능한 시간 절약",
        Label::PreviousSegment => "이전 세그먼트",
        Label::SumOfBest => "최고 합계",
        Label::Row => "행",
        Label::Column => "열",
        Label::Carousel => "캐러셀",
        Label::BlankSpace => "빈 공간",
        Label::Separator => "구분선",
        Label::Rename => "이름 변경",
        Label::RenameComparison => "비교 이름 변경",
        Label::CopyComparison => "비교 복사",
        Label::InsertAbove => "위에 삽입",
        Label::InsertBelow => "아래에 삽입",
        Label::RemoveSegment => "세그먼트 삭제",
        Label::MoveUp => "위로",
        Label::MoveDown => "아래로",
        Label::SetSegmentIcon => "세그먼트 아이콘 설정",
        Label::RemoveSegmentIcon => "세그먼트 아이콘 제거",
        Label::SetIcon => "아이콘 설정",
        Label::RemoveIcon => "아이콘 제거",
        Label::ChooseGameIconTitle => "게임 아이콘 선택",
        Label::ChooseSegmentIconTitle => "세그먼트 아이콘 선택",
        Label::NoGameIcon => "게임 아이콘 없음",
        Label::Current => "현재:",
        Label::ComparisonNameInvalidOrExists => "비교 이름이 잘못되었거나 이미 존재합니다.",
        Label::Game => "게임",
        Label::Category => "카테고리",
        Label::StartTimerAt => "타이머 시작 시간",
        Label::Attempts => "시도 횟수",
        Label::InvalidTimerOffset => "시작 시간을 입력하세요. 예: -0:05",
        Label::InvalidAttemptCount => "0에서 4294967295 사이의 정수를 입력하세요.",
        Label::EnterInteger => "정수를 입력하세요.",
        Label::EnterUnsignedInteger => "0 이상의 정수를 입력하세요.",
        Label::EnterSmallerInteger => "더 작은 정수를 입력하세요.",
        Label::EnterLargerInteger => "더 큰 정수를 입력하세요.",
        Label::InvalidSegmentTime => "0 이상의 시간을 입력하거나 입력란을 비워 두세요.",
        Label::NewName => "새 이름",
        Label::ComparisonName => "비교 이름",
        Label::NoSettingsAvailable => "현재 선택에 사용할 수 있는 설정이 없습니다.",
        Label::Automatic => "자동",
        Label::Auto => "자동",
        Label::Left => "왼쪽",
        Label::Center => "가운데",
        Label::Style => "스타일",
        Label::Weight => "굵기",
        Label::Stretch => "늘림",
        Label::PercentSuffix => "%",
        Label::NotSpecified => "지정하지 않음",
        Label::CustomColor => "사용자 지정 색상",
        Label::DefaultFont => "기본 글꼴",
        Label::CustomFont => "사용자 지정 글꼴",
        Label::FontPreview => "글꼴 미리 보기",
        Label::FontVariantUnavailable => "이 글꼴 모음에 일치하는 서체가 없습니다.",
        Label::ImagePreview => "이미지 미리 보기",
        Label::ImagePreviewUnavailable => "이미지를 미리 볼 수 없습니다",
        Label::Brightness => "밝기",
        Label::Opacity => "불투명도",
        Label::ColorPink => "분홍",
        Label::ColorPurple => "보라",
        Label::ColorDeepPurple => "진한 보라",
        Label::ColorIndigo => "남색",
        Label::ColorLightBlue => "하늘색",
        Label::ColorCyan => "시안",
        Label::ColorTeal => "청록",
        Label::ColorLightGreen => "연두",
        Label::ColorLime => "라임",
        Label::ColorYellow => "노랑",
        Label::ColorAmber => "호박색",
        Label::ColorOrange => "주황",
        Label::ColorDeepOrange => "진한 주황",
        Label::ColorBrown => "갈색",
        Label::ColorGrey => "회색",
        Label::ColorBlueGrey => "청회색",
        Label::ColorBlack => "검정",
        Label::ColorWhite => "하양",
        Label::ColorRed => "빨강",
        Label::ColorGreen => "초록",
        Label::ColorBlue => "파랑",
        Label::ColorHue => "색조",
        Label::ColorSaturation => "채도",
        Label::ColorAlpha => "알파",
        Label::ColorValue => "명도",
        Label::ColorHexCode => "16진수",
        Label::InvalidHexColor => "세 자리 또는 여섯 자리 16진수를 입력하세요. 예: #F80, #FF8800",
        Label::ColorChannelRange => "0에서 {max} 사이의 숫자를 입력하세요.",
        Label::ColorCopied => "클립보드에 색상을 복사했습니다",
        Label::CopyColor => "클립보드에 색상 복사",
        Label::PickScreenColor => "화면에서 색상 선택",
        Label::ColorFormat => "색상 형식",
        Label::Blur => "흐림",
        Label::Normal => "보통",
        Label::Italic => "이탤릭",
        Label::GradientFill => "그라데이션",
        Label::RotateClockwise => "시계 방향으로 회전",
        Label::RotateCounterclockwise => "시계 반대 방향으로 회전",
        Label::StartColor => "시작 색상",
        Label::EndColor => "끝 색상",
        Label::SwapColors => "색상 맞바꾸기",
        Label::Transparent => "투명",
        Label::Plain => "단색",
        Label::Vertical => "수직",
        Label::Horizontal => "수평",
        Label::Alternating => "교대",
        Label::Image => "이미지",
        Label::Seconds => "초",
        Label::Tenths => "0.1초",
        Label::Hundredths => "0.01초",
        Label::Milliseconds => "밀리초",
        Label::Time => "시간",
        Label::Variable => "변수",
        Label::Empty => "비어 있음",
        Label::ComparisonTime => "비교 시간",
        Label::ComparisonSegmentTime => "비교 세그먼트 시간",
        Label::DontUpdate => "업데이트 안 함",
        Label::OnStartingSegment => "세그먼트 시작 시",
        Label::Contextual => "상황에 따라",
        Label::OnEndingSegment => "세그먼트 종료 시",
        Label::FontFamilyPlaceholder => "글꼴 패밀리",
        Label::ChooseImage => "이미지 선택…",
        Label::ChangeImage => "이미지 변경…",
        Label::FailedToOpenImageTitle => "이미지 열기 실패",
        Label::FileChooserFailedTitle => "파일 선택기 표시 실패",
        Label::FileFormat => "포맷:",
        Label::FileChooserUnavailable => "파일 선택기를 열 수 없습니다.",
        Label::FileChooserInterrupted => "파일 선택기가 파일을 반환하지 않고 닫혔습니다.",
        Label::FileChooserNotLocal => "선택한 파일이 이 컴퓨터에 저장되어 있지 않습니다.",
        Label::ChooseBackgroundImageTitle => "배경 이미지 선택",
        Label::SplitTime => "스플릿 시간",
        Label::BestSegment => "최고 세그먼트",
        Label::SegmentName => "세그먼트 이름",
        Label::GroupName => "그룹 이름",
        Label::NumberedRow => "{number}행",
        Label::Icon => "아이콘",
        Label::IconDisplayModeHidden => "숨김",
        Label::IconDisplayModeBothRows => "두 행 모두",
        Label::IconDisplayModeFirstRow => "첫 번째 행",
        Label::CopySuffix => " 복사본",
        Label::HotkeyAlreadyInUseDescription => "해당 단축키는 이미 다른 동작에 할당되어 있습니다.",
        Label::MoveComponent => "컴포넌트 이동",
        Label::ApplySettingsControls => "설정 컨트롤 적용",
        Label::MainComponents => "주요 컴포넌트",
        Label::PaceAndComparisons => "페이스 및 비교",
        Label::SegmentsAndStatistics => "세그먼트 및 통계",
        Label::TextAndLayout => "텍스트 및 레이아웃",
        Label::ComponentTitleDescription => {
            "게임/카테고리, 아이콘, 시도 횟수, 완주 횟수를 표시합니다."
        }
        Label::ComponentSplitsDescription => {
            "스플릿 시간의 주요 컴포넌트입니다. 표 형식으로 스크롤할 수 있습니다."
        }
        Label::ComponentTimerDescription => {
            "전체 시간을 디지털로 표시하며, 색상은 비교 결과에 따라 결정됩니다."
        }
        Label::ComponentDetailedTimerDescription => "전체 시간과 현재 세그먼트 시간을 표시합니다.",
        Label::ComponentCurrentComparisonDescription => "현재 비교의 이름을 표시합니다.",
        Label::ComponentCurrentPaceDescription => "선택된 비교를 기반으로 최종 시간을 예측합니다.",
        Label::ComponentDeltaDescription => "비교 대비 앞섬/뒤처짐을 표시합니다.",
        Label::ComponentGraphDescription => "전체 스플릿에 걸친 비교 대비 앞/뒤를 표시합니다.",
        Label::ComponentPbChanceDescription => "PB를 갱신할 가능성을 표시합니다.",
        Label::ComponentSegmentTimeDescription => "선택된 비교의 세그먼트 시간을 표시합니다.",
        Label::ComponentPreviousSegmentDescription => {
            "이전 세그먼트의 증가/감소와 잠재적 절약을 표시합니다."
        }
        Label::ComponentPossibleTimeSaveDescription => {
            "현재 세그먼트에서 절약 가능한 시간을 표시합니다."
        }
        Label::ComponentSumOfBestDescription => "기록을 기반으로 가장 빠른 완주 시간을 표시합니다.",
        Label::ComponentTotalPlaytimeDescription => "카테고리의 총 플레이 시간을 표시합니다.",
        Label::ComponentTextDescription => "중앙/좌우 텍스트와 사용자 지정 변수를 표시합니다.",
        Label::ComponentBlankSpaceDescription => "배경만 있는 빈 컴포넌트입니다.",
        Label::RowDescription => {
            "수평으로 배치된 컴포넌트의 행으로, 내부 컴포넌트의 레이아웃 방향을 변경합니다."
        }
        Label::ColumnDescription => {
            "수직으로 배치된 컴포넌트의 열로, 내부 컴포넌트의 레이아웃 방향을 변경합니다."
        }
        Label::ComponentCarouselDescription => {
            "하위 컴포넌트를 한 번에 하나씩만 표시하며 순환합니다. 내용이 바뀐 항목을 우선 보여 주고, 그렇지 않으면 일정 간격으로 전환합니다."
        }
        Label::ComponentSeparatorDescription => "컴포넌트 사이의 구분선을 표시합니다.",
        Label::ComponentVariableDescription => {
            "사용자 지정 변수 “{name}”의 값을 표시하는 텍스트를 만듭니다."
        }
        Label::RemoveComparison => "비교 제거",
        Label::IncreaseValue => "값 증가",
        Label::DecreaseValue => "값 감소",
        Label::ShowSuggestions => "제안 표시",
        Label::ClearHotkey => "단축키 지우기",
        Label::HotkeyButtonTooltip => {
            "이 버튼을 누른 다음 원하는 키 조합을 눌렀다가 놓으세요. 전역 단축키가 지원됩니다. 게임패드 버튼 기록은 아직 구현되지 않았습니다."
        }
        Label::Oblique => "기울임",
        Label::Thin => "얇게",
        Label::ExtraLight => "매우 가늘게",
        Label::Light => "가늘게",
        Label::SemiLight => "약간 가늘게",
        Label::Medium => "중간",
        Label::SemiBold => "약간 굵게",
        Label::Bold => "굵게",
        Label::ExtraBold => "매우 굵게",
        Label::Black => "아주 굵게",
        Label::ExtraBlack => "가장 굵게",
        Label::UltraCondensed => "매우 좁게",
        Label::ExtraCondensed => "더 좁게",
        Label::Condensed => "좁게",
        Label::SemiCondensed => "약간 좁게",
        Label::SemiExpanded => "약간 넓게",
        Label::Expanded => "넓게",
        Label::ExtraExpanded => "더 넓게",
        Label::UltraExpanded => "매우 넓게",
        Label::DeltaOrSplitTime => "델타 또는 스플릿 시간",
        Label::SegmentDelta => "세그먼트 델타",
        Label::SegmentDeltaOrSegmentTime => "세그먼트 델타 또는 세그먼트 시간",
        Label::DeltaPlain => "단색 델타",
        Label::DeltaVertical => "세로 델타",
        Label::DeltaHorizontal => "가로 델타",
        Label::ComparisonsMenu => "비교…",
        Label::CleaningMenu => "정리…",
        Label::ClearOnlyHistory => "기록만 지우기",
        Label::ClearOnlyHistoryDescription => {
            "스플릿에는 모든 세그먼트 시간을 포함하여 모든 런의 전체 기록이 저장됩니다. 이 정보는 여러 컴포넌트에서 사용됩니다. 이 기능으로 기록을 지울 수 있습니다. 개인 최고 기록, 최고 세그먼트 시간, 비교는 영향을 받지 않습니다."
        }
        Label::ClearAllTimes => "모든 시간 지우기",
        Label::ClearAllTimesDescription => {
            "모든 기록을 포함하여 스플릿의 모든 시간을 제거해, 방금 만든 것처럼 스플릿을 완전히 비웁니다."
        }
        Label::CleanSumOfBest => "최고 합계 정리",
        Label::CleanSumOfBestDescription => {
            "최고 세그먼트 합계를 부정확하게 만드는 세그먼트 기록의 잠재적인 문제를 대화형으로 제거할 수 있습니다. 스플릿을 건너뛰면 다음 스플릿에서 합쳐진 세그먼트 시간이 개별 최고 세그먼트의 합보다 빨라질 수 있습니다. 이 기능은 이러한 경우를 모두 찾아 보여 주며, 잘못된 것으로 보이는 항목을 하나씩 삭제할 수 있게 해 줍니다."
        }
        Label::AddComparison => "비교 추가",
        Label::AddComparisonDescription => {
            "임의의 시간을 저장할 수 있는 새 사용자 지정 비교를 추가합니다."
        }
        Label::ImportComparison => "비교 가져오기",
        Label::ImportComparisonDescription => {
            "지정한 스플릿 파일의 개인 최고 기록을 비교로 가져옵니다."
        }
        Label::GenerateGoalComparison => "목표 비교 생성",
        Label::GenerateGoalComparisonDescription => {
            "지정한 목표 시간을 바탕으로 사용자 지정 목표 비교를 생성합니다. 비교의 시간은 세그먼트 기록을 바탕으로 자동으로 배분되어, 목표 시간을 달성할 때의 스플릿 시간을 대략적으로 나타냅니다. 세그먼트 기록을 바탕으로 계산되므로 목표 시간은 최고 세그먼트 합계와 최악 세그먼트 합계 사이의 범위로 제한됩니다. 비교는 선택한 타이밍 방법에 대해서만 생성됩니다. 다른 타이밍 방법의 비교 시간은 변경되지 않으므로, 다른 타이밍 방법으로 다시 생성하면 두 타이밍 방법 모두의 비교 시간을 만들 수 있습니다."
        }
        Label::CopyComparisonDescription => {
            "개인 최고 기록이나 자동으로 제공되는 다른 비교를 포함하여 기존 비교를 새 사용자 지정 비교로 복사합니다. 예를 들어 최근 런을 원하는 기간 동안 비교로 유지할 수 있습니다."
        }
        Label::AddComparisonPrompt => "추가할 비교의 이름을 입력하세요:",
        Label::ComparisonAddError => {
            "비교를 추가할 수 없습니다. 중복이거나 예약된 이름일 수 있습니다."
        }
        Label::ImportComparisonPrompt => "가져올 비교의 이름을 입력하세요:",
        Label::GenerateGoalComparisonPrompt => "달성할 시간을 입력하세요:",
        Label::GenerateGoalComparisonError => {
            "목표 비교 생성에 실패했습니다. 유효한 시간을 입력하세요."
        }
        Label::CopyComparisonPrompt => "복사할 비교를 선택하세요:",
        Label::CopyComparisonError => "비교 복사에 실패했습니다. 비교가 없을 수 있습니다.",
        Label::NothingToCleanUp => "정리할 항목이 없습니다.",
        Label::CleanPrompt => "정리할까요?",
        Label::Add => "추가",
        Label::Import => "가져오기",
        Label::Generate => "생성",
        Label::CopyAction => "복사",
    }
}

/// Format a UTC changelog date with the month in its full date context.
pub fn long_date(year: i32, month: u8, day: u8) -> String {
    let month = [
        "1월", "2월", "3월", "4월", "5월", "6월", "7월", "8월", "9월", "10월", "11월", "12월",
    ][usize::from(month - 1)];
    format!("{year}년 {month} {day}일")
}
