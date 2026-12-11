//! Japanese labels for application-owned UI text.
//! Locale selection and user-provided content stay with callers.

use crate::localization::Label;

pub const fn resolve(label: Label) -> &'static str {
    match label {
        Label::Rules => "ルール",
        Label::RulesTimedWithoutLoads => "このゲームのランはロード時間を除いて計測されます。",
        Label::RulesTimedWithGameTime => "このゲームのランはゲーム時間で計測されます。",
        Label::RulesRequireVideo => "このゲームのランには証明動画が必要です。",
        Label::RulesTimedWithoutLoadsVideo => {
            "このゲームのランはロード時間を除いて計測され、証明動画が必要です。"
        }
        Label::RulesTimedWithGameTimeVideo => {
            "このゲームのランはゲーム時間で計測され、証明動画が必要です。"
        }
        Label::LoadingSpeedrunCatalogue => "Speedrun.com のゲームを読み込み中…",
        Label::LoadingSpeedrunGame => "Speedrun.com のゲーム情報を読み込み中…",
        Label::SpeedrunComLoadError => "Speedrun.com のデータを読み込めませんでした。",
        Label::SpeedrunComLoadErrorRetry => {
            "Speedrun.com のデータを読み込めませんでした。クリックして再試行します。"
        }
        Label::RetrySpeedrunCom => "再試行",
        Label::ChooseSpeedrunGame => "ルールを表示するゲームを選択してください。",
        Label::SpeedrunGameNotFound => "このゲームは Speedrun.com で見つかりませんでした。",
        Label::NoSpeedrunRules => "このカテゴリーのルールはありません。",
        Label::LoadingRuleImages => "ルールの画像を読み込み中…",
        Label::RuleImagesError => "ルールの一部の画像を読み込めませんでした。",
        Label::OpenRulesLinkError => "リンクを開けませんでした。",
        Label::SpeedrunComIntegration => "Speedrun.com 連携",
        Label::Region => "地域",
        Label::RegionDescription => "プレイしているゲームの地域。",
        Label::Platform => "プラットフォーム",
        Label::PlatformDescription => "ゲームをプレイするプラットフォーム。",
        Label::UsesEmulator => "エミュレーター使用",
        Label::UsesEmulatorDescription => "エミュレーターを使用しているかどうか。",
        Label::SpeedrunComVariableTooltip => "Speedrun.com のゲーム固有の変数。",
        Label::SpeedrunComIntegrationDescription => {
            "Speedrun.com からゲーム名、カテゴリー、変数、プラットフォーム、地域、ルールを取得します。"
        }

        Label::MenuFile => "ファイル",
        Label::MenuCloseWindow => "ウインドウを閉じる",
        Label::MenuEdit => "編集",
        Label::MenuWindow => "ウインドウ",
        Label::MenuAbout => "{app}について",
        Label::MenuSettings => "設定…",
        Label::MenuQuit => "{app}を終了",
        Label::MenuHide => "{app}を非表示",
        Label::MenuHideOthers => "ほかを非表示",
        Label::MenuShowAll => "すべてを表示",
        Label::MenuServices => "サービス",
        Label::MenuMinimize => "しまう",
        Label::MenuZoom => "拡大／縮小",
        Label::MenuBringAllToFront => "すべてを手前に移動",

        Label::TheRunGgUploadKeyDescription => {
            "アップロードキーを使用すると、LiveSplit One から therun.gg アカウントにランのデータを送信できます。この欄の横にあるリンクからキーを取得してください。"
        }
        Label::TheRunGgUploadKey => "アップロードキー",
        Label::ShowText => "テキストを表示",
        Label::HideText => "テキストを非表示",
        Label::TheRunGgIntegration => "therun.gg 連携",
        Label::TheRunGgIntegrationDescription => {
            "therun.gg と連携し、ランのライブ追跡と統計情報の自動アップロードを行います。この機能を使うには therun.gg のアップロードキーが必要です。"
        }
        Label::TheRunGgLiveTracking => "ライブ追跡",
        Label::TheRunGgLiveTrackingDescription => {
            "有効にすると、スプリット操作のたびにライブスプリットデータが therun.gg に送信され、サイト上でランをライブ追跡できます。"
        }
        Label::TheRunGgStatsUploading => "統計のアップロード",
        Label::TheRunGgStatsUploadingDescription => {
            "有効にすると、リセット時またはラン完了時にスプリットファイルが therun.gg にアップロードされ、ランがサイトと自動的に同期されます。"
        }
        Label::TheRunGgSetup => "アップロードキーを取得",
        Label::TheRunGgSetupFailed => "therun.gg の設定ページを開けませんでした。",
        Label::ActivateAutoSplitter => "有効化",
        Label::DeactivateAutoSplitter => "無効化",
        Label::AutoSplitterWebsite => "ウェブサイト",
        Label::UseLocalAutoSplitter => "ローカルのオートスプリッターを使用",
        Label::AutoSplitterUsingCached => {
            "更新に失敗しました。以前インストールしたオートスプリッターを使用します。"
        }
        Label::AutoSplitterWebsiteFailed => "オートスプリッターのウェブサイトを開けませんでした。",
        Label::NoCompatibleAutoSplitters => "このゲームに対応したオートスプリッターはありません。",
        Label::LoadAutoSplitterCatalog => "再試行",
        Label::LoadingAutoSplitterCatalog => "オートスプリッターを検索中…",
        Label::InstallingAutoSplitter => "オートスプリッターを有効化中…",
        Label::InvalidAutoSplitterDownload => {
            "ダウンロードしたファイルは WebAssembly モジュールではありません。"
        }
        Label::AutoSplitterDataDirectoryUnavailable => {
            "アプリケーションのデータフォルダーが見つかりませんでした。"
        }
        Label::InvalidAutoSplitterCatalog => "オートスプリッターの一覧が不完全か無効です。",
        Label::AutoSplitterCatalogFailed => "オートスプリッターの一覧を読み込めませんでした。",
        Label::AutoSplitter => "オートスプリッター",
        Label::AutoSplitterMenu => "オートスプリッター…",
        Label::Apply => "適用",
        Label::ChooseAutoSplitterTitle => "オートスプリッターを選択",
        Label::WebAssemblyModules => "WebAssembly モジュール",
        Label::AutoSplitterPathPlaceholder => {
            "空欄にすると無効になります。または .wasm ファイルを選択してください"
        }
        Label::AutoSplitterDefaultPlaceholder => {
            "空欄にするとオートスプリッターの既定値を使用します"
        }
        Label::ExpandSection => "展開",
        Label::CollapseSection => "折りたたむ",
        Label::EnableAll => "すべて有効にする",
        Label::DisableAll => "すべて無効にする",
        Label::ResetToDefaults => "既定値に戻す",
        Label::ApplySplitsFailedTitle => "スプリットの適用に失敗しました",
        Label::AutoSplitterFailedTitle => "オートスプリッターでエラーが発生しました",
        Label::LoadConfiguredAutoSplitterFailed => {
            "現在のスプリットに設定されているオートスプリッターを読み込めませんでした。"
        }
        Label::LoadSelectedAutoSplitterFailed => {
            "選択したオートスプリッターを読み込めませんでした。"
        }
        Label::UnloadAutoSplitterFailed => "現在のオートスプリッターをアンロードできませんでした。",
        Label::EmptySplitsError => "スプリットに区間が含まれていません。",
        Label::SelectOption => "項目を選択",
        Label::FileTypePattern => "{type} ファイル",
        Label::AudioFiles => "音声ファイル",
        Label::VideoFiles => "動画ファイル",
        Label::TextFiles => "テキストファイル",
        Label::FontFiles => "フォントファイル",
        Label::Files => "ファイル",
        Label::CreateGroup => "グループを作成",
        Label::RemoveGroup => "グループを解除",
        Label::SubsplitDisplayModeFlat => "フラット",
        Label::SubsplitDisplayModeCurrentGroupExpanded => "現在のグループを展開",
        Label::SubsplitDisplayModeAllGroupsExpanded => "すべてのグループを展開",

        Label::Yes => "はい",
        Label::No => "いいえ",
        Label::Ok => "OK",
        Label::Back => "戻る",
        Label::Forward => "進む",
        Label::HistoryEmpty => "移動履歴はありません。",
        Label::HistoryBack => "前に戻れます。",
        Label::HistoryForward => "先に進めます。",
        Label::HistoryBoth => "前に戻ったり先に進んだりできます。",
        Label::Cancel => "キャンセル",
        Label::Undo => "元に戻す",
        Label::Redo => "やり直し",
        Label::Cut => "切り取り",
        Label::OpenLink => "リンクを開く",
        Label::CopyLinkAddress => "リンクのアドレスをコピー",
        Label::Copy => "コピー",
        Label::Paste => "貼り付け",
        Label::Delete => "削除",
        Label::SelectAll => "すべて選択",
        Label::Settings => "設定",
        Label::Language => "言語",
        Label::LanguageDescription => "アプリケーションで使用される言語を設定します。",
        Label::Theme => "テーマ",
        Label::ThemeDescription => {
            "アプリケーションでライトテーマまたはダークテーマのどちらを使用するかを設定します。"
        }
        Label::ThemeLightMode => "ライトモード",
        Label::ThemeDarkMode => "ダークモード",
        Label::AlwaysOnTop => "常に最前面",
        Label::AlwaysOnTopDescription => "ウィンドウを常に他のウィンドウの前面に表示します。",
        Label::SaveOnReset => "リセット時に保存",
        Label::SaveOnResetDescription => {
            "タイマーをリセットしたときにスプリットを自動的に保存するかどうかを決定します。"
        }
        Label::HardwareAcceleration => "ハードウェアアクセラレーションを使用",
        Label::HardwareAccelerationDescription => {
            "描画に GPU を使用します。メモリ使用量を減らす場合やグラフィックスの問題を解決する場合は無効にしてください。"
        }
        Label::RestartQuestionTitle => "LiveSplit One を今すぐ再起動しますか？",
        Label::RestartQuestionDescription => {
            "ハードウェアアクセラレーションの設定変更は、次回 LiveSplit One を起動したときに反映されます。"
        }
        Label::RestartNow => "今すぐ再起動",
        Label::Later => "後で",
        Label::RestartFailed => {
            "LiveSplit One を再起動できませんでした。アプリをもう一度開いてください。"
        }
        Label::GeneralHeading => "一般",
        Label::HotkeysHeading => "ホットキー",
        Label::InvalidHotkeyTitle => "無効なホットキー",
        Label::InvalidHotkeyDescription => "1 つ以上のホットキーを解析できませんでした。",
        Label::EnableGlobalHotkeys => "グローバルホットキーを有効にする…",
        Label::HotkeyInputMonitoringRequired => {
            "グローバルホットキーを有効にするには、macOS のシステム設定でキーボード入力の監視を許可してください。タイマーの操作ボタンは引き続き使用できます。"
        }
        Label::HotkeyAccessibilityRequired => {
            "グローバルホットキーを有効にするには、macOS のシステム設定でアクセシビリティへのアクセスを許可してください。タイマーの操作ボタンは引き続き使用できます。"
        }
        Label::HotkeyPermissionRetryHelp => {
            "グローバルホットキーを使用できません。下のボタンでアクセスを許可するか、再試行してください。他の設定は引き続き保存できます。"
        }
        Label::HotkeysUnavailableTitle => "グローバルホットキーを使用できません",
        Label::HotkeysUnavailableDescription => {
            "グローバルホットキーを使用できません。タイマーの操作ボタンは引き続き使用できます。"
        }
        Label::ApplyHotkeysFailedTitle => "ホットキーの適用に失敗しました",
        Label::SaveSettingsFailedTitle => "設定を保存できませんでした",
        Label::SaveSettingsFailedDescription => {
            "変更内容は現在のセッションでは有効ですが、保存できませんでした。以下の問題を解決してから、もう一度お試しください。"
        }
        Label::LoadSettingsFailedTitle => "設定を読み込めませんでした",
        Label::LoadSettingsFailedDescription => {
            "このセッションでは既定の設定を使用します。元の設定ファイルは保持され、上書きされません。"
        }
        Label::SettingsRecoveryRequired => {
            "以下の設定ファイルを修復または移動し、アプリケーションを再起動してから設定を保存してください。"
        }
        Label::MainWindowTitle => "LiveSplit One",
        Label::TimerMenu => "タイマーメニュー",
        Label::About => "このアプリについて",
        Label::AboutVersionPrefix => "バージョン：",
        Label::AboutDescription => {
            "LiveSplit One は LiveSplit のマルチプラットフォーム版で、スピードランナー向けの洗練された高いカスタマイズ性を持つタイマーです。"
        }
        Label::OpenBrowserFailedTitle => "ブラウザーを開けませんでした",
        Label::AboutViewSource => "GitHub でソースコードを見る",
        Label::AboutRecentChanges => "最近の変更",
        Label::AboutContributors => "貢献者",
        Label::SettingsWindowTitle => "設定",
        Label::LayoutEditorTitle => "レイアウト編集",
        Label::SplitsEditorTitle => "スプリット編集",
        Label::RunDetails => "ランの詳細",
        Label::RegionLandmarkType => "セクション",
        Label::EditorActions => "エディターの操作",
        Label::EditWhileRunningError => "タイマーが動作中はスプリットを編集できません。",
        Label::StartTimer => "タイマーを開始",
        Label::Split => "スプリット",
        Label::Pause => "ポーズ",
        Label::Resume => "再開",
        Label::UndoSplit => "スプリットを取り消す",
        Label::Reset => "リセット",
        Label::UndoAllPauses => "すべてのポーズを取り消す",
        Label::SkipSplit => "スプリットをスキップ",
        Label::CompareAgainst => "比較対象",
        Label::RealTime => "実時間",
        Label::GameTime => "ゲーム時間",
        Label::Variables => "変数",
        Label::AddVariable => "変数を追加",
        Label::NoVariables => "このゲームには現在カスタム変数がありません。",
        Label::AddVariablePrompt => "追加するカスタム変数名を入力してください：",
        Label::CustomVariableTooltip => {
            "あなたが指定したカスタム変数。テキストコンポーネントで表示できます。"
        }
        Label::Splits => "スプリット",
        Label::Layout => "レイアウト",
        Label::IgnoreMouseWhileRunning => "実行中はマウスを無視",
        Label::IgnoreMouseWhileRunningDescription => {
            "タイマーの実行中は、タイマーウィンドウがマウス入力を無視します。"
        }
        Label::Edit => "編集…",
        Label::New => "新規",
        Label::Open => "開く…",
        Label::OpenSubmenu => "開く",
        Label::FromFile => "ファイルから…",
        Label::Save => "保存",
        Label::SaveAs => "名前を付けて保存…",
        Label::OpenSplitsTitle => "スプリットを開く",
        Label::OpenLayoutTitle => "レイアウトを開く",
        Label::SaveSplitsTitle => "スプリットを保存",
        Label::SaveLayoutTitle => "レイアウトを保存",
        Label::OpenSplitsFailedTitle => "スプリットを開けませんでした",
        Label::OpenLayoutFailedTitle => "レイアウトを開けませんでした",
        Label::FileSavedAsDifferentType => {
            "このファイルは別の種類のドキュメントとして保存されました。"
        }
        Label::SaveSplitsFailedTitle => "スプリットを保存できませんでした",
        Label::SaveLayoutFailedTitle => "レイアウトを保存できませんでした",
        Label::UpdateTimesQuestionTitle => "タイムを更新しますか？",
        Label::UpdateTimesQuestionDescription => {
            "ベストタイムのいくつかを更新しました。これらを更新しますか？"
        }
        Label::SaveSplitsQuestionTitle => "スプリットを保存しますか？",
        Label::SaveSplitsQuestionDescription => {
            "スプリットは更新されていますが、まだ保存されていません。今すぐ保存しますか？"
        }
        Label::SaveLayoutQuestionTitle => "レイアウトを保存しますか？",
        Label::SaveLayoutQuestionDescription => {
            "レイアウトは更新されていますが、まだ保存されていません。今すぐ保存しますか？"
        }
        Label::LiveSplitSplits => "LiveSplit スプリット",
        Label::LiveSplitLayouts => "LiveSplit レイアウト",
        Label::LiveSplitOneLayouts => "LiveSplit One レイアウト",
        Label::AllFiles => "すべてのファイル",
        Label::Exit => "終了",
        Label::AddComponent => "コンポーネントを追加",
        Label::RemoveComponent => "コンポーネントを削除",
        Label::DuplicateComponent => "コンポーネントを複製",
        Label::MoveComponentUp => "コンポーネントを上へ",
        Label::MoveComponentDown => "コンポーネントを下へ",
        Label::Component => "コンポーネント",
        Label::Title => "タイトル",
        Label::Graph => "グラフ",
        Label::CurrentComparison => "現在の比較対象",
        Label::CustomVariableNoneAvailable => "利用可能な変数がありません",
        Label::CustomVariableNoneAvailableTooltip => {
            "スプリット編集時の「変数」タブでカスタム変数を定義できます。追加のカスタム変数はオートスプリッターが自動的に提供する場合があります。"
        }
        Label::Text => "テキスト",
        Label::Timer => "タイマー",
        Label::DetailedTimer => "詳細タイマー",
        Label::SegmentTime => "区間タイム",
        Label::TotalPlaytime => "総プレイタイム",
        Label::CurrentPace => "現在のペース",
        Label::Delta => "タイム差",
        Label::PbChance => "更新確率",
        Label::PossibleTimeSave => "更新余地",
        Label::PreviousSegment => "前の区間",
        Label::SumOfBest => "合計区間ベスト",
        Label::Row => "行",
        Label::Column => "列",
        Label::Carousel => "カルーセル",
        Label::BlankSpace => "余白",
        Label::Separator => "区切り",
        Label::Rename => "名前を変更",
        Label::RenameComparison => "比較対象名を変更",
        Label::CopyComparison => "比較対象をコピー",
        Label::InsertAbove => "上に挿入",
        Label::InsertBelow => "下に挿入",
        Label::RemoveSegment => "区間を削除",
        Label::MoveUp => "上へ移動",
        Label::MoveDown => "下へ移動",
        Label::SetSegmentIcon => "区間アイコンを設定",
        Label::RemoveSegmentIcon => "区間アイコンを削除",
        Label::SetIcon => "アイコンを設定",
        Label::RemoveIcon => "アイコンを削除",
        Label::ChooseGameIconTitle => "ゲームアイコンを選択",
        Label::ChooseSegmentIconTitle => "区間アイコンを選択",
        Label::NoGameIcon => "ゲームアイコンなし",
        Label::Current => "現在：",
        Label::ComparisonNameInvalidOrExists => "比較対象名が無効か、すでに存在します。",
        Label::Game => "ゲーム",
        Label::Category => "カテゴリー",
        Label::StartTimerAt => "開始タイム",
        Label::Attempts => "試行回数",
        Label::InvalidTimerOffset => "開始タイムを入力してください（例：-0:05）。",
        Label::InvalidAttemptCount => "0 から 4294967295 までの整数を入力してください。",
        Label::EnterInteger => "整数を入力してください。",
        Label::EnterUnsignedInteger => "0 以上の整数を入力してください。",
        Label::EnterSmallerInteger => "もっと小さな整数を入力してください。",
        Label::EnterLargerInteger => "もっと大きな整数を入力してください。",
        Label::InvalidSegmentTime => "0 以上のタイムを入力するか、空欄にしてください。",
        Label::NewName => "新しい名前",
        Label::ComparisonName => "比較対象名",
        Label::NoSettingsAvailable => "現在の選択に利用できる設定はありません。",
        Label::Automatic => "自動",
        Label::Auto => "自動",
        Label::Left => "左",
        Label::Center => "中央",
        Label::Style => "スタイル",
        Label::Weight => "太さ",
        Label::Stretch => "幅",
        Label::PercentSuffix => "%",
        Label::NotSpecified => "指定なし",
        Label::CustomColor => "カスタムカラー",
        Label::DefaultFont => "既定のフォント",
        Label::CustomFont => "カスタムフォント",
        Label::FontPreview => "フォントのプレビュー",
        Label::FontVariantUnavailable => "このフォントファミリーには対応する書体がありません。",
        Label::ImagePreview => "画像のプレビュー",
        Label::ImagePreviewUnavailable => "画像をプレビューできません",
        Label::Brightness => "明るさ",
        Label::Opacity => "不透明度",
        Label::ColorPink => "ピンク",
        Label::ColorPurple => "紫",
        Label::ColorDeepPurple => "濃い紫",
        Label::ColorIndigo => "藍色",
        Label::ColorLightBlue => "水色",
        Label::ColorCyan => "シアン",
        Label::ColorTeal => "青緑",
        Label::ColorLightGreen => "黄緑",
        Label::ColorLime => "ライムグリーン",
        Label::ColorYellow => "黄",
        Label::ColorAmber => "琥珀色",
        Label::ColorOrange => "オレンジ",
        Label::ColorDeepOrange => "濃いオレンジ",
        Label::ColorBrown => "茶色",
        Label::ColorGrey => "灰色",
        Label::ColorBlueGrey => "青灰色",
        Label::ColorBlack => "黒",
        Label::ColorWhite => "白",
        Label::ColorRed => "赤",
        Label::ColorGreen => "緑",
        Label::ColorBlue => "青",
        Label::ColorHue => "色相",
        Label::ColorSaturation => "彩度",
        Label::ColorAlpha => "アルファ",
        Label::ColorValue => "明度",
        Label::ColorHexCode => "16進数",
        Label::InvalidHexColor => {
            "3 桁または 6 桁の 16 進数を入力してください（例：#F80、#FF8800）。"
        }
        Label::ColorChannelRange => "0 から {max} までの数値を入力してください。",
        Label::ColorCopied => "色をクリップボードにコピーしました",
        Label::CopyColor => "色をクリップボードにコピー",
        Label::PickScreenColor => "画面から色を取得",
        Label::ColorFormat => "カラー形式",
        Label::Blur => "ぼかし",
        Label::Normal => "標準",
        Label::Italic => "イタリック",
        Label::GradientFill => "グラデーション",
        Label::RotateClockwise => "時計回りに回転",
        Label::RotateCounterclockwise => "反時計回りに回転",
        Label::StartColor => "開始色",
        Label::EndColor => "終了色",
        Label::SwapColors => "色を入れ替え",
        Label::Transparent => "透明",
        Label::Plain => "単色",
        Label::Vertical => "垂直",
        Label::Horizontal => "水平",
        Label::Alternating => "交互",
        Label::Image => "画像",
        Label::Seconds => "秒",
        Label::Tenths => "1/10 秒",
        Label::Hundredths => "1/100 秒",
        Label::Milliseconds => "ミリ秒",
        Label::Time => "タイム",
        Label::Variable => "変数",
        Label::Empty => "空",
        Label::ComparisonTime => "比較対象タイム",
        Label::ComparisonSegmentTime => "比較対象区間タイム",
        Label::DontUpdate => "更新しない",
        Label::OnStartingSegment => "区間開始時",
        Label::Contextual => "状況に応じて",
        Label::OnEndingSegment => "区間終了時",
        Label::FontFamilyPlaceholder => "フォントファミリー",
        Label::ChooseImage => "画像を選択…",
        Label::ChangeImage => "画像を変更…",
        Label::FailedToOpenImageTitle => "画像を開けませんでした",
        Label::FileChooserFailedTitle => "ファイル選択ダイアログを表示できませんでした",
        Label::FileFormat => "フォーマット：",
        Label::FileChooserUnavailable => "ファイル選択ダイアログを開けませんでした。",
        Label::FileChooserInterrupted => "ファイル選択ダイアログがファイルを返さずに閉じました。",
        Label::FileChooserNotLocal => "選択したファイルはこのコンピューター上にありません。",
        Label::ChooseBackgroundImageTitle => "背景画像を選択",
        Label::SplitTime => "スプリットタイム",
        Label::BestSegment => "区間ベスト",
        Label::SegmentName => "区間名",
        Label::GroupName => "グループ名",
        Label::NumberedRow => "{number} 行目",
        Label::Icon => "アイコン",
        Label::IconDisplayModeHidden => "非表示",
        Label::IconDisplayModeBothRows => "両方の行",
        Label::IconDisplayModeFirstRow => "最初の行",
        Label::CopySuffix => " コピー",
        Label::HotkeyAlreadyInUseDescription => {
            "そのホットキーはすでに別の操作に割り当てられています。"
        }
        Label::MoveComponent => "コンポーネントを移動",
        Label::ApplySettingsControls => "設定コントロールを適用",
        Label::MainComponents => "主要コンポーネント",
        Label::PaceAndComparisons => "ペースと比較対象",
        Label::SegmentsAndStatistics => "区間と統計",
        Label::TextAndLayout => "テキストとレイアウト",
        Label::ComponentTitleDescription => {
            "ゲーム名とカテゴリー、アイコン、試行回数、完走数を表示します。"
        }
        Label::ComponentSplitsDescription => {
            "スプリットタイムを表示する主要コンポーネント。区間アイコン、区間名、タイム差やスプリットタイムを表形式で表示し、スクロールできます。"
        }
        Label::ComponentTimerDescription => {
            "タイマースタートからのタイムを表示します。タイムの色は比較対象とのタイム差に基づきます。"
        }
        Label::ComponentDetailedTimerDescription => {
            "タイマースタートからのタイムと、現在の区間タイムの2つを表示します。比較対象の区間タイム、区間アイコン、区間名などの情報も表示可能です。"
        }
        Label::ComponentCurrentComparisonDescription => "現在の比較対象名を表示します。",
        Label::ComponentCurrentPaceDescription => {
            "選択した比較対象に基づきゴールタイムを予測します。例えば「区間ベスト」を選択すると、残りの区間全てで区間ベストペースだった場合のゴールタイムが表示されます。"
        }
        Label::ComponentDeltaDescription => "比較対象に対するリード/遅れを表示します。",
        Label::ComponentGraphDescription => {
            "比較対象に対するリード/遅れを全体を通して可視化します。"
        }
        Label::ComponentPbChanceDescription => {
            "自己ベストの更新確率を表示します。計測中はそのペースに応じてリアルタイムで変化します。"
        }
        Label::ComponentSegmentTimeDescription => "選択した比較対象の区間タイムを表示します。",
        Label::ComponentPreviousSegmentDescription => {
            "前の区間での比較対象に対するタイムの増減を表示します。前の区間での更新余地も表示できます。現在の区間でタイムをロスしている場合に、ロス分の実時間リアルタイム表示に切り替わります。"
        }
        Label::ComponentPossibleTimeSaveDescription => {
            "その区間における更新余地を表示します。ゴールタイムの更新余地も表示できます。"
        }
        Label::ComponentSumOfBestDescription => {
            "履歴に基づく最速のゴールタイムを表示します。通常はすべての区間ベストの合計タイムと一致しますが、スキップにより複数の区間が結合して記録された場合に一致しなくなる可能性があります。"
        }
        Label::ComponentTotalPlaytimeDescription => "カテゴリーの総プレイタイムを表示します。",
        Label::ComponentTextDescription => {
            "中央あるいは左右に指定したテキストを表示します。スプリット編集で指定したカスタム変数を表示するオプションもあります。"
        }
        Label::ComponentBlankSpaceDescription => {
            "背景のみの空コンポーネントです。コンポーネント間の余白として使います。"
        }
        Label::RowDescription => {
            "水平に配置されたコンポーネントの行で、内部のコンポーネントのレイアウト方向を変更します。"
        }
        Label::ColumnDescription => {
            "垂直に配置されたコンポーネントの列で、内部のコンポーネントのレイアウト方向を変更します。"
        }
        Label::ComponentCarouselDescription => {
            "子コンポーネントを一度に1つだけ表示し、順番に切り替えます。内容が変化した子を優先し、そうでなければ一定間隔で切り替えます。"
        }
        Label::ComponentSeparatorDescription => "コンポーネント間の区切り線を表示します。",
        Label::ComponentVariableDescription => {
            "カスタム変数「{name}」の値を表示するテキストを作成します。"
        }
        Label::RemoveComparison => "比較対象を削除",
        Label::IncreaseValue => "値を増やす",
        Label::DecreaseValue => "値を減らす",
        Label::ShowSuggestions => "候補を表示",
        Label::ClearHotkey => "ホットキーを削除",
        Label::HotkeyButtonTooltip => {
            "このボタンを有効にしてから、設定したいキーの組み合わせを押して離します。グローバルホットキーに対応しています。ゲームパッドボタンの記録はまだ実装されていません。"
        }
        Label::Oblique => "オブリーク",
        Label::Thin => "シン",
        Label::ExtraLight => "エクストラライト",
        Label::Light => "ライト",
        Label::SemiLight => "セミライト",
        Label::Medium => "ミディアム",
        Label::SemiBold => "セミボールド",
        Label::Bold => "ボールド",
        Label::ExtraBold => "エクストラボールド",
        Label::Black => "ブラック",
        Label::ExtraBlack => "エクストラブラック",
        Label::UltraCondensed => "超狭幅",
        Label::ExtraCondensed => "極狭幅",
        Label::Condensed => "狭幅",
        Label::SemiCondensed => "やや狭幅",
        Label::SemiExpanded => "やや拡張",
        Label::Expanded => "拡張",
        Label::ExtraExpanded => "極拡張",
        Label::UltraExpanded => "超拡張",
        Label::DeltaOrSplitTime => "差分またはスプリットタイム",
        Label::SegmentDelta => "区間差分",
        Label::SegmentDeltaOrSegmentTime => "区間差分または区間タイム",
        Label::DeltaPlain => "単色差分",
        Label::DeltaVertical => "縦方向差分",
        Label::DeltaHorizontal => "横方向差分",
        Label::ComparisonsMenu => "比較対象…",
        Label::CleaningMenu => "クリーンアップ…",
        Label::ClearOnlyHistory => "履歴のみ削除",
        Label::ClearOnlyHistoryDescription => {
            "スプリットには、各区間タイムを含むすべてのランの履歴が保存されています。この情報はさまざまなコンポーネントで使用されます。この操作で履歴を削除できます。自己ベスト、区間ベスト、比較対象には影響しません。"
        }
        Label::ClearAllTimes => "すべてのタイムを削除",
        Label::ClearAllTimesDescription => {
            "履歴を含むすべてのタイムをスプリットから削除し、作成したばかりのような完全に空の状態にします。"
        }
        Label::CleanSumOfBest => "合計区間ベストをクリーンアップ",
        Label::CleanSumOfBestDescription => {
            "区間の履歴にある、合計区間ベストを不正確にする問題を対話的に取り除けます。スプリットをスキップすると、次のスプリットで記録される結合された区間タイムが、個々の区間ベストの合計よりも速くなることがあります。この機能はそのような箇所をすべて示し、誤っていると思われるものを個別に削除できるようにします。"
        }
        Label::AddComparison => "比較対象を追加",
        Label::AddComparisonDescription => {
            "任意のタイムを保存できる新しいカスタム比較対象を追加します。"
        }
        Label::ImportComparison => "比較対象をインポート",
        Label::ImportComparisonDescription => {
            "指定したスプリットファイルの自己ベストを比較対象としてインポートします。"
        }
        Label::GenerateGoalComparison => "目標比較対象を生成",
        Label::GenerateGoalComparisonDescription => {
            "指定した目標タイムに基づいて、カスタムの目標比較対象を生成します。比較対象のタイムは区間の履歴に基づいて自動的に配分され、目標タイムを達成する場合のおおよそのスプリットタイムを表します。区間の履歴から算出されるため、目標タイムは合計区間ベストから最遅区間の合計までの範囲に制限されます。比較対象は選択中の計測方法についてのみ生成されます。もう一方の計測方法の比較対象タイムは変更されないため、もう一方の計測方法で再度生成すると、両方の計測方法の比較対象タイムを作成できます。"
        }
        Label::CopyComparisonDescription => {
            "自己ベストやその他の自動的に提供される比較対象を含め、既存の比較対象を新しいカスタム比較対象としてコピーします。たとえば、最新のランを好きなだけ比較対象として残しておくことができます。"
        }
        Label::AddComparisonPrompt => "追加する比較対象の名前を入力してください：",
        Label::ComparisonAddError => {
            "比較対象を追加できませんでした。重複または予約名の可能性があります。"
        }
        Label::ImportComparisonPrompt => "インポートする比較対象の名前を入力してください：",
        Label::GenerateGoalComparisonPrompt => "目標タイムを入力してください：",
        Label::GenerateGoalComparisonError => {
            "目標比較対象の生成に失敗しました。タイムが正しいか確認してください。"
        }
        Label::CopyComparisonPrompt => "コピーする比較対象を選択してください：",
        Label::CopyComparisonError => {
            "比較対象のコピーに失敗しました。比較対象が存在しない可能性があります。"
        }
        Label::NothingToCleanUp => "クリーンアップするものはありません。",
        Label::CleanPrompt => "クリーンアップしますか？",
        Label::Add => "追加",
        Label::Import => "インポート",
        Label::Generate => "生成",
        Label::CopyAction => "コピー",
    }
}

/// Format a UTC changelog date with the month in its full date context.
pub fn long_date(year: i32, month: u8, day: u8) -> String {
    format!("{year}年{month}月{day}日")
}
