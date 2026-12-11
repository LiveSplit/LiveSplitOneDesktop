//! German labels for application-owned UI text.
//! Locale selection and user-provided content stay with callers.

use crate::localization::Label;

pub fn resolve(label: Label) -> &'static str {
    match label {
        Label::Rules => "Regeln",
        Label::RulesTimedWithoutLoads => "Runs dieses Spiels werden ohne Ladezeiten getimt.",
        Label::RulesTimedWithGameTime => "Runs dieses Spiels werden mit Spielzeit getimt.",
        Label::RulesRequireVideo => "Runs dieses Spiels erfordern einen Videobeweis.",
        Label::RulesTimedWithoutLoadsVideo => {
            "Runs dieses Spiels werden ohne Ladezeiten getimt und erfordern einen Videobeweis."
        }
        Label::RulesTimedWithGameTimeVideo => {
            "Runs dieses Spiels werden mit Spielzeit getimt und erfordern einen Videobeweis."
        }
        Label::LoadingSpeedrunCatalogue => "Spiele von Speedrun.com werden geladen…",
        Label::LoadingSpeedrunGame => "Spieldetails von Speedrun.com werden geladen…",
        Label::SpeedrunComLoadError => "Daten von Speedrun.com konnten nicht geladen werden.",
        Label::SpeedrunComLoadErrorRetry => {
            "Daten von Speedrun.com konnten nicht geladen werden. Klicken, um es erneut zu versuchen."
        }
        Label::RetrySpeedrunCom => "Erneut versuchen",
        Label::ChooseSpeedrunGame => "Wähle ein Spiel aus, um seine Regeln anzuzeigen.",
        Label::SpeedrunGameNotFound => "Dieses Spiel wurde auf Speedrun.com nicht gefunden.",
        Label::NoSpeedrunRules => "Für diese Kategorie sind keine Regeln verfügbar.",
        Label::LoadingRuleImages => "Bilder der Regeln werden geladen…",
        Label::RuleImagesError => "Einige Bilder der Regeln konnten nicht geladen werden.",
        Label::OpenRulesLinkError => "Der Link konnte nicht geöffnet werden.",
        Label::SpeedrunComIntegration => "Speedrun.com-Integration",
        Label::Region => "Region",
        Label::RegionDescription => "Die Region des gespielten Spiels.",
        Label::Platform => "Plattform",
        Label::PlatformDescription => "Die Plattform, auf der das Spiel gespielt wird.",
        Label::UsesEmulator => "Emulator verwenden",
        Label::UsesEmulatorDescription => "Ob ein Emulator zum Spielen verwendet wird.",
        Label::SpeedrunComVariableTooltip => "Eine Speedrun.com-Variable, die zum Spiel gehört.",
        Label::SpeedrunComIntegrationDescription => {
            "Ruft Spielnamen, Kategorien, Variablen, Plattformen, Regionen und Regeln von Speedrun.com ab."
        }

        Label::MenuFile => "Ablage",
        Label::MenuCloseWindow => "Fenster schließen",
        Label::MenuEdit => "Bearbeiten",
        Label::MenuWindow => "Fenster",
        Label::MenuAbout => "Über {app}",
        Label::MenuSettings => "Einstellungen…",
        Label::MenuQuit => "{app} beenden",
        Label::MenuHide => "{app} ausblenden",
        Label::MenuHideOthers => "Andere ausblenden",
        Label::MenuShowAll => "Alle einblenden",
        Label::MenuServices => "Dienste",
        Label::MenuMinimize => "Im Dock ablegen",
        Label::MenuZoom => "Zoomen",
        Label::MenuBringAllToFront => "Alle nach vorne bringen",

        Label::TheRunGgUploadKeyDescription => {
            "Dein Upload-Schlüssel erlaubt LiveSplit One, Run-Daten an dein therun.gg-Konto zu senden. Über den Link neben diesem Feld erhältst du deinen Schlüssel."
        }
        Label::TheRunGgUploadKey => "Upload-Schlüssel",
        Label::ShowText => "Text anzeigen",
        Label::HideText => "Text verbergen",
        Label::TheRunGgIntegration => "therun.gg-Integration",
        Label::TheRunGgIntegrationDescription => {
            "Integriert sich mit therun.gg für Live-Run-Tracking und automatisches Hochladen von Statistiken. Für diese Funktion benötigst du einen Upload-Schlüssel von therun.gg."
        }
        Label::TheRunGgLiveTracking => "Live-Tracking",
        Label::TheRunGgLiveTrackingDescription => {
            "Wenn aktiviert, werden Live-Split-Daten nach jeder Split-Aktion an therun.gg gesendet, sodass der Run live auf der Website verfolgt werden kann."
        }
        Label::TheRunGgStatsUploading => "Statistik-Upload",
        Label::TheRunGgStatsUploadingDescription => {
            "Wenn aktiviert, wird die Splits-Datei nach jedem Reset oder abgeschlossenen Run zu therun.gg hochgeladen und deine Runs werden automatisch mit der Website synchronisiert."
        }
        Label::TheRunGgSetup => "Upload-Schlüssel erhalten",
        Label::TheRunGgSetupFailed => {
            "Die therun.gg-Einrichtungsseite konnte nicht geöffnet werden."
        }
        Label::ActivateAutoSplitter => "Aktivieren",
        Label::DeactivateAutoSplitter => "Deaktivieren",
        Label::AutoSplitterWebsite => "Website",
        Label::UseLocalAutoSplitter => "Lokalen Auto-Splitter verwenden",
        Label::AutoSplitterUsingCached => {
            "Die Aktualisierung ist fehlgeschlagen. Der zuvor installierte Auto-Splitter wird verwendet."
        }
        Label::AutoSplitterWebsiteFailed => {
            "Die Website des Auto-Splitters konnte nicht geöffnet werden."
        }
        Label::NoCompatibleAutoSplitters => {
            "Für dieses Spiel ist kein kompatibler Auto-Splitter verfügbar."
        }
        Label::LoadAutoSplitterCatalog => "Erneut versuchen",
        Label::LoadingAutoSplitterCatalog => "Auto-Splitter wird gesucht…",
        Label::InstallingAutoSplitter => "Auto-Splitter wird aktiviert…",
        Label::InvalidAutoSplitterDownload => {
            "Die heruntergeladene Datei ist kein WebAssembly-Modul."
        }
        Label::AutoSplitterDataDirectoryUnavailable => {
            "Der Anwendungsdatenordner konnte nicht gefunden werden."
        }
        Label::InvalidAutoSplitterCatalog => {
            "Die Auto-Splitter-Liste ist unvollständig oder ungültig."
        }
        Label::AutoSplitterCatalogFailed => "Die Auto-Splitter-Liste konnte nicht geladen werden.",
        Label::AutoSplitter => "Auto-Splitter",
        Label::AutoSplitterMenu => "Auto-Splitter…",
        Label::Apply => "Übernehmen",
        Label::ChooseAutoSplitterTitle => "Auto-Splitter auswählen",
        Label::WebAssemblyModules => "WebAssembly-Module",
        Label::AutoSplitterPathPlaceholder => {
            "Zum Deaktivieren leer lassen oder eine .wasm-Datei auswählen"
        }
        Label::AutoSplitterDefaultPlaceholder => {
            "Leer lassen, um den Standardwert des Auto-Splitters zu verwenden"
        }
        Label::ExpandSection => "Ausklappen",
        Label::CollapseSection => "Einklappen",
        Label::EnableAll => "Alle aktivieren",
        Label::DisableAll => "Alle deaktivieren",
        Label::ResetToDefaults => "Auf Standardwerte zurücksetzen",
        Label::ApplySplitsFailedTitle => "Splits konnten nicht übernommen werden",
        Label::AutoSplitterFailedTitle => "Auto-Splitter fehlgeschlagen",
        Label::LoadConfiguredAutoSplitterFailed => {
            "Der in den aktuellen Splits konfigurierte Auto-Splitter konnte nicht geladen werden."
        }
        Label::LoadSelectedAutoSplitterFailed => {
            "Der ausgewählte Auto-Splitter konnte nicht geladen werden."
        }
        Label::UnloadAutoSplitterFailed => {
            "Der aktuelle Auto-Splitter konnte nicht entladen werden."
        }
        Label::EmptySplitsError => "Die Splits enthalten keine Segmente.",
        Label::SelectOption => "Option auswählen",
        Label::FileTypePattern => "{type}-Dateien",
        Label::AudioFiles => "Audiodateien",
        Label::VideoFiles => "Videodateien",
        Label::TextFiles => "Textdateien",
        Label::FontFiles => "Schriftdateien",
        Label::Files => "Dateien",
        Label::CreateGroup => "Gruppe erstellen",
        Label::RemoveGroup => "Gruppe entfernen",
        Label::SubsplitDisplayModeFlat => "Flach",
        Label::SubsplitDisplayModeCurrentGroupExpanded => "Aktuelle Gruppe erweitert",
        Label::SubsplitDisplayModeAllGroupsExpanded => "Alle Gruppen erweitert",

        Label::Ok => "OK",
        Label::Back => "Zurück",
        Label::Forward => "Vorwärts",
        Label::HistoryEmpty => "Kein Navigationsverlauf vorhanden.",
        Label::HistoryBack => "Du kannst zurück navigieren.",
        Label::HistoryForward => "Du kannst vorwärts navigieren.",
        Label::HistoryBoth => "Du kannst zurück oder vorwärts navigieren.",
        Label::Cancel => "Abbrechen",
        Label::Yes => "Ja",
        Label::No => "Nein",
        Label::Undo => "Rückgängig",
        Label::Redo => "Wiederholen",
        Label::Cut => "Ausschneiden",
        Label::OpenLink => "Link öffnen",
        Label::CopyLinkAddress => "Link-Adresse kopieren",
        Label::Copy => "Kopieren",
        Label::Paste => "Einfügen",
        Label::Delete => "Löschen",
        Label::SelectAll => "Alles auswählen",
        Label::Settings => "Einstellungen",
        Label::Language => "Sprache",
        Label::LanguageDescription => "Legt die in der Anwendung verwendete Sprache fest.",
        Label::Theme => "Design",
        Label::ThemeDescription => {
            "Legt fest, ob die Anwendung das helle oder dunkle Design verwendet."
        }
        Label::ThemeLightMode => "Heller Modus",
        Label::ThemeDarkMode => "Dunkler Modus",
        Label::AlwaysOnTop => "Immer im Vordergrund",
        Label::AlwaysOnTopDescription => "Hält das Fenster immer über anderen Fenstern.",
        Label::SaveOnReset => "Beim Zurücksetzen speichern",
        Label::SaveOnResetDescription => {
            "Legt fest, ob die Splits beim Zurücksetzen des Timers automatisch gespeichert werden."
        }
        Label::HardwareAcceleration => "Hardwarebeschleunigung verwenden",
        Label::HardwareAccelerationDescription => {
            "Verwendet die GPU zum Rendern. Deaktivieren, um den Arbeitsspeicherverbrauch zu senken oder Grafikprobleme zu beheben."
        }
        Label::RestartQuestionTitle => "LiveSplit One jetzt neu starten?",
        Label::RestartQuestionDescription => {
            "Die Änderung an der Hardwarebeschleunigung wird beim nächsten Start von LiveSplit One wirksam."
        }
        Label::RestartNow => "Jetzt neu starten",
        Label::Later => "Später",
        Label::RestartFailed => {
            "LiveSplit One konnte nicht neu gestartet werden. Bitte öffne die Anwendung erneut."
        }
        Label::GeneralHeading => "Allgemein",
        Label::HotkeysHeading => "Hotkeys",
        Label::InvalidHotkeyTitle => "Ungültiger Hotkey",
        Label::InvalidHotkeyDescription => "Mindestens ein Hotkey konnte nicht verarbeitet werden.",
        Label::HotkeyAlreadyInUseDescription => {
            "Dieser Hotkey ist bereits einer anderen Aktion zugewiesen."
        }
        Label::EnableGlobalHotkeys => "Globale Hotkeys aktivieren…",
        Label::HotkeyInputMonitoringRequired => {
            "Erlaube in den macOS-Systemeinstellungen die Überwachung von Tastatureingaben, um globale Hotkeys zu aktivieren. Die Bedienelemente des Timers können weiterhin verwendet werden."
        }
        Label::HotkeyAccessibilityRequired => {
            "Erlaube in den macOS-Systemeinstellungen den Zugriff auf die Bedienungshilfen, um globale Hotkeys zu aktivieren. Die Bedienelemente des Timers können weiterhin verwendet werden."
        }
        Label::HotkeyPermissionRetryHelp => {
            "Globale Hotkeys sind nicht verfügbar. Mit der Schaltfläche unten kannst du den Zugriff erlauben oder es erneut versuchen. Andere Einstellungen können weiterhin gespeichert werden."
        }
        Label::HotkeysUnavailableTitle => "Globale Hotkeys nicht verfügbar",
        Label::HotkeysUnavailableDescription => {
            "Globale Hotkeys sind nicht verfügbar. Die Bedienelemente des Timers können weiterhin verwendet werden."
        }
        Label::ApplyHotkeysFailedTitle => "Hotkeys konnten nicht angewendet werden",
        Label::SaveSettingsFailedTitle => "Einstellungen konnten nicht gespeichert werden",
        Label::SaveSettingsFailedDescription => {
            "Die Änderungen sind für diese Sitzung aktiv, konnten aber nicht gespeichert werden. Behebe das unten angegebene Problem und versuche es erneut."
        }
        Label::LoadSettingsFailedTitle => "Einstellungen konnten nicht geladen werden",
        Label::LoadSettingsFailedDescription => {
            "Der Timer verwendet für diese Sitzung die Standardeinstellungen. Die ursprüngliche Einstellungsdatei bleibt erhalten und wird nicht überschrieben."
        }
        Label::SettingsRecoveryRequired => {
            "Repariere oder verschiebe die unten angegebene Einstellungsdatei und starte die Anwendung neu, bevor du Einstellungen speicherst."
        }
        Label::MainWindowTitle => "LiveSplit One",
        Label::TimerMenu => "Timer-Menü",
        Label::About => "Über",
        Label::AboutVersionPrefix => "Version:",
        Label::AboutDescription => {
            "LiveSplit One ist eine plattformübergreifende Version von LiveSplit, dem schlanken und hochgradig anpassbaren Timer für Speedrunner."
        }
        Label::OpenBrowserFailedTitle => "Browser konnte nicht geöffnet werden",
        Label::AboutViewSource => "Quellcode auf GitHub ansehen",
        Label::AboutRecentChanges => "Neueste Änderungen",
        Label::AboutContributors => "Mitwirkende",
        Label::SettingsWindowTitle => "Einstellungen",
        Label::LayoutEditorTitle => "Layout-Editor",
        Label::SplitsEditorTitle => "Splits-Editor",
        Label::RunDetails => "Run-Details",
        Label::RegionLandmarkType => "Region",
        Label::EditorActions => "Editoraktionen",
        Label::EditWhileRunningError => {
            "Du kannst deine Splits nicht bearbeiten, während der Timer läuft."
        }
        Label::StartTimer => "Timer starten",
        Label::Split => "Split",
        Label::Pause => "Pause",
        Label::Resume => "Fortsetzen",
        Label::UndoSplit => "Split rückgängig",
        Label::Reset => "Zurücksetzen",
        Label::UndoAllPauses => "Alle Pausen rückgängig",
        Label::SkipSplit => "Split überspringen",
        Label::CompareAgainst => "Vergleichen mit",
        Label::RealTime => "Echtzeit",
        Label::GameTime => "Spielzeit",
        Label::Variables => "Variablen",
        Label::AddVariable => "Variable hinzufügen",
        Label::NoVariables => {
            "Derzeit gibt es keine benutzerdefinierten Variablen für dieses Spiel."
        }
        Label::AddVariablePrompt => {
            "Gib den Namen der benutzerdefinierten Variable an, die du hinzufügen möchtest:"
        }
        Label::CustomVariableTooltip => {
            "Eine benutzerdefinierte Variable, die du festgelegt hast. Diese kann mit der Text-Komponente angezeigt werden."
        }
        Label::Splits => "Splits",
        Label::Layout => "Layout",
        Label::IgnoreMouseWhileRunning => "Maus während des Laufens ignorieren",
        Label::IgnoreMouseWhileRunningDescription => {
            "Das Timerfenster ignoriert Mauseingaben, während der Timer läuft."
        }
        Label::Edit => "Bearbeiten…",
        Label::New => "Neu",
        Label::Open => "Öffnen…",
        Label::OpenSubmenu => "Öffnen",
        Label::FromFile => "Aus Datei…",
        Label::Save => "Speichern",
        Label::SaveAs => "Speichern unter…",
        Label::OpenSplitsTitle => "Splits öffnen",
        Label::OpenLayoutTitle => "Layout öffnen",
        Label::SaveSplitsTitle => "Splits speichern",
        Label::SaveLayoutTitle => "Layout speichern",
        Label::OpenSplitsFailedTitle => "Splits konnten nicht geöffnet werden",
        Label::OpenLayoutFailedTitle => "Layout konnte nicht geöffnet werden",
        Label::FileSavedAsDifferentType => {
            "Diese Datei wurde gerade als anderer Dokumenttyp gespeichert."
        }
        Label::SaveSplitsFailedTitle => "Splits konnten nicht gespeichert werden",
        Label::SaveLayoutFailedTitle => "Layout konnte nicht gespeichert werden",
        Label::UpdateTimesQuestionTitle => "Zeiten aktualisieren?",
        Label::UpdateTimesQuestionDescription => {
            "Du hast einige deiner besten Zeiten geschlagen. Möchtest du sie aktualisieren?"
        }
        Label::SaveSplitsQuestionTitle => "Splits speichern?",
        Label::SaveSplitsQuestionDescription => {
            "Deine Splits wurden aktualisiert, aber noch nicht gespeichert. Möchtest du deine Splits jetzt speichern?"
        }
        Label::SaveLayoutQuestionTitle => "Layout speichern?",
        Label::SaveLayoutQuestionDescription => {
            "Dein Layout wurde aktualisiert, aber noch nicht gespeichert. Möchtest du dein Layout jetzt speichern?"
        }
        Label::LiveSplitSplits => "LiveSplit-Splits",
        Label::LiveSplitLayouts => "LiveSplit-Layouts",
        Label::LiveSplitOneLayouts => "LiveSplit-One-Layouts",
        Label::AllFiles => "Alle Dateien",
        Label::Exit => "Beenden",
        Label::AddComponent => "Komponente hinzufügen",
        Label::MoveComponent => "Komponente verschieben",
        Label::RemoveComponent => "Komponente entfernen",
        Label::DuplicateComponent => "Komponente duplizieren",
        Label::MoveComponentUp => "Komponente nach oben",
        Label::MoveComponentDown => "Komponente nach unten",
        Label::ApplySettingsControls => "Einstellungen anwenden",
        Label::Component => "Komponente",
        Label::MainComponents => "Hauptkomponenten",
        Label::PaceAndComparisons => "Tempo und Vergleiche",
        Label::SegmentsAndStatistics => "Segmente und Statistiken",
        Label::TextAndLayout => "Text und Layout",
        Label::ComponentTitleDescription => {
            "Zeigt Spielname und Kategorie sowie optional Icon, Versuche und abgeschlossene Runs."
        }
        Label::ComponentSplitsDescription => {
            "Hauptkomponente für Splits mit Icon, Name, Delta und Zeit; scrollbar."
        }
        Label::ComponentTimerDescription => {
            "Zeigt Gesamtzeit als digitale Uhr, Farbe je Vergleich."
        }
        Label::ComponentDetailedTimerDescription => {
            "Zeigt Gesamt- und Segmentzeit sowie optionale Infos."
        }
        Label::ComponentCurrentComparisonDescription => "Zeigt den Namen des aktuellen Vergleichs.",
        Label::ComponentCurrentPaceDescription => {
            "Prognostiziert die Endzeit basierend auf dem Vergleich."
        }
        Label::ComponentDeltaDescription => "Zeigt Vorsprung/Rückstand zum Vergleich.",
        Label::ComponentGraphDescription => {
            "Visualisiert den Vorsprung/Rückstand über den ganzen Run."
        }
        Label::ComponentPbChanceDescription => {
            "Zeigt die Wahrscheinlichkeit für ein PB, dynamisch während des Runs."
        }
        Label::ComponentSegmentTimeDescription => {
            "Zeigt die Segmentzeit für den gewählten Vergleich."
        }
        Label::ComponentPreviousSegmentDescription => {
            "Zeigt Gewinn/Verlust im vorherigen Segment und mögliche Ersparnis."
        }
        Label::ComponentPossibleTimeSaveDescription => {
            "Zeigt die mögliche Ersparnis im Segment und insgesamt."
        }
        Label::ComponentSumOfBestDescription => {
            "Zeigt die schnellstmögliche Zeit basierend auf der Verlauf."
        }
        Label::ComponentTotalPlaytimeDescription => "Zeigt die gesamte Spielzeit der Kategorie.",
        Label::ComponentTextDescription => {
            "Zeigt Text zentriert oder links/rechts, oder eine benutzerdefinierte Variable."
        }
        Label::ComponentBlankSpaceDescription => "Leere Komponente als Abstand zwischen anderen.",
        Label::RowDescription => {
            "Eine Zeile von Komponenten, die horizontal angeordnet sind und die Layoutrichtung für die enthaltenen Komponenten ändern."
        }
        Label::ColumnDescription => {
            "Eine Spalte von Komponenten, die vertikal angeordnet sind und die Layoutrichtung für die enthaltenen Komponenten ändern."
        }
        Label::ComponentCarouselDescription => {
            "Zeigt jeweils nur eine Kindkomponente und rotiert zwischen ihnen. Bevorzugt Komponenten mit inhaltlichen Änderungen, sonst wird nach Intervall gewechselt."
        }
        Label::ComponentSeparatorDescription => "Zeichnet einen Trenner zwischen Komponenten.",
        Label::ComponentVariableDescription => {
            "Erstellt eine Textkomponente, die den Wert der Variable „{name}“ zeigt."
        }
        Label::Title => "Titel",
        Label::Graph => "Graph",
        Label::CurrentComparison => "Aktueller Vergleich",
        Label::CustomVariableNoneAvailable => "Keine Variablen verfügbar",
        Label::CustomVariableNoneAvailableTooltip => {
            "Benutzerdefinierte Variablen können beim Bearbeiten der Splits im Tab „Variablen“ definiert werden. Zusätzliche benutzerdefinierte Variablen können automatisch durch Auto-Splitter bereitgestellt werden."
        }
        Label::Text => "Text",
        Label::Timer => "Timer",
        Label::DetailedTimer => "Detaillierter Timer",
        Label::SegmentTime => "Segmentzeit",
        Label::TotalPlaytime => "Gesamtspielzeit",
        Label::CurrentPace => "Aktuelles Tempo",
        Label::Delta => "Delta",
        Label::PbChance => "PB-Chance",
        Label::PossibleTimeSave => "Mögliche Zeitersparnis",
        Label::PreviousSegment => "Vorheriges Segment",
        Label::SumOfBest => "Summe der Besten",
        Label::Row => "Zeile",
        Label::Column => "Spalte",
        Label::Carousel => "Karussell",
        Label::BlankSpace => "Leerraum",
        Label::Separator => "Trenner",
        Label::Rename => "Umbenennen",
        Label::RenameComparison => "Vergleich umbenennen",
        Label::CopyComparison => "Vergleich kopieren",
        Label::RemoveComparison => "Vergleich entfernen",
        Label::InsertAbove => "Darüber einfügen",
        Label::InsertBelow => "Darunter einfügen",
        Label::RemoveSegment => "Segment entfernen",
        Label::MoveUp => "Nach oben",
        Label::MoveDown => "Nach unten",
        Label::SetSegmentIcon => "Segmentsymbol festlegen",
        Label::RemoveSegmentIcon => "Segmentsymbol entfernen",
        Label::SetIcon => "Symbol festlegen",
        Label::RemoveIcon => "Symbol entfernen",
        Label::ChooseGameIconTitle => "Spielsymbol auswählen",
        Label::ChooseSegmentIconTitle => "Segmentsymbol auswählen",
        Label::NoGameIcon => "Kein Spielsymbol",
        Label::Current => "Aktuell:",
        Label::ComparisonNameInvalidOrExists => {
            "Der Vergleichsname ist ungültig oder existiert bereits."
        }
        Label::Game => "Spiel",
        Label::Category => "Kategorie",
        Label::StartTimerAt => "Timer starten bei",
        Label::Attempts => "Versuche",
        Label::InvalidTimerOffset => "Gib eine Startzeit ein, zum Beispiel -0:05.",
        Label::InvalidAttemptCount => "Gib eine ganze Zahl zwischen 0 und 4294967295 ein.",
        Label::EnterInteger => "Gib eine ganze Zahl ein.",
        Label::EnterUnsignedInteger => "Gib null oder eine positive ganze Zahl ein.",
        Label::EnterSmallerInteger => "Gib eine kleinere ganze Zahl ein.",
        Label::EnterLargerInteger => "Gib eine größere ganze Zahl ein.",
        Label::InvalidSegmentTime => {
            "Gib eine Zeit größer oder gleich null ein oder lass das Feld leer."
        }
        Label::NewName => "Neuer Name",
        Label::ComparisonName => "Vergleichsname",
        Label::NoSettingsAvailable => {
            "Für die aktuelle Auswahl sind keine Einstellungen verfügbar."
        }
        Label::IncreaseValue => "Wert erhöhen",
        Label::DecreaseValue => "Wert verringern",
        Label::ShowSuggestions => "Vorschläge anzeigen",
        Label::ClearHotkey => "Hotkey entfernen",
        Label::HotkeyButtonTooltip => {
            "Die Schaltfläche aktivieren, dann die gewünschte Tastenkombination drücken und loslassen. Globale Hotkeys werden unterstützt. Das Aufzeichnen von Gamepad-Tasten ist noch nicht implementiert."
        }
        Label::Automatic => "Automatisch",
        Label::Auto => "Automatisch",
        Label::Left => "Links",
        Label::Center => "Zentriert",
        Label::Style => "Stil",
        Label::Weight => "Gewicht",
        Label::Stretch => "Streckung",
        Label::PercentSuffix => "\u{a0}%",
        Label::NotSpecified => "Nicht festgelegt",
        Label::CustomColor => "Eigene Farbe",
        Label::DefaultFont => "Standardschrift",
        Label::CustomFont => "Eigene Schrift",
        Label::FontPreview => "Schriftvorschau",
        Label::FontVariantUnavailable => {
            "Diese Schriftfamilie enthält keinen passenden Schriftschnitt."
        }
        Label::ImagePreview => "Bildvorschau",
        Label::ImagePreviewUnavailable => "Bildvorschau nicht verfügbar",
        Label::Brightness => "Helligkeit",
        Label::Opacity => "Deckkraft",
        Label::ColorPink => "Rosa",
        Label::ColorPurple => "Lila",
        Label::ColorDeepPurple => "Dunkelviolett",
        Label::ColorIndigo => "Indigo",
        Label::ColorLightBlue => "Hellblau",
        Label::ColorCyan => "Cyan",
        Label::ColorTeal => "Blaugrün",
        Label::ColorLightGreen => "Hellgrün",
        Label::ColorLime => "Limettengrün",
        Label::ColorYellow => "Gelb",
        Label::ColorAmber => "Bernstein",
        Label::ColorOrange => "Orange",
        Label::ColorDeepOrange => "Dunkelorange",
        Label::ColorBrown => "Braun",
        Label::ColorGrey => "Grau",
        Label::ColorBlueGrey => "Blaugrau",
        Label::ColorBlack => "Schwarz",
        Label::ColorWhite => "Weiß",
        Label::ColorRed => "Rot",
        Label::ColorGreen => "Grün",
        Label::ColorBlue => "Blau",
        Label::ColorHue => "Farbton",
        Label::ColorSaturation => "Sättigung",
        Label::ColorAlpha => "Alpha",
        Label::ColorValue => "Hellwert",
        Label::ColorHexCode => "Hexadezimal",
        Label::InvalidHexColor => {
            "Gib drei oder sechs Hexadezimalziffern ein, zum Beispiel #F80 oder #FF8800."
        }
        Label::ColorChannelRange => "Gib eine Zahl zwischen 0 und {max} ein.",
        Label::ColorCopied => "Farbe in die Zwischenablage kopiert",
        Label::CopyColor => "Farbe in die Zwischenablage kopieren",
        Label::PickScreenColor => "Farbe vom Bildschirm aufnehmen",
        Label::ColorFormat => "Farbformat",
        Label::Blur => "Weichzeichnung",
        Label::Normal => "Normal",
        Label::Italic => "Kursiv",
        Label::Oblique => "Schräg",
        Label::Thin => "Dünn",
        Label::ExtraLight => "Extraleicht",
        Label::Light => "Leicht",
        Label::SemiLight => "Halbleicht",
        Label::Medium => "Mittel",
        Label::SemiBold => "Halbfett",
        Label::Bold => "Fett",
        Label::ExtraBold => "Extrafett",
        Label::Black => "Schwarz",
        Label::ExtraBlack => "Extraschwarz",
        Label::UltraCondensed => "Ultrakondensiert",
        Label::ExtraCondensed => "Extrakondensiert",
        Label::Condensed => "Kondensiert",
        Label::SemiCondensed => "Halbkondensiert",
        Label::SemiExpanded => "Halbexpandiert",
        Label::Expanded => "Expandiert",
        Label::ExtraExpanded => "Extraexpandiert",
        Label::UltraExpanded => "Ultraexpandiert",
        Label::GradientFill => "Farbverlauf",
        Label::RotateClockwise => "Im Uhrzeigersinn drehen",
        Label::RotateCounterclockwise => "Gegen den Uhrzeigersinn drehen",
        Label::StartColor => "Startfarbe",
        Label::EndColor => "Endfarbe",
        Label::SwapColors => "Farben tauschen",
        Label::Transparent => "Transparent",
        Label::Plain => "Einfarbig",
        Label::Vertical => "Vertikal",
        Label::Horizontal => "Horizontal",
        Label::Alternating => "Abwechselnd",
        Label::Image => "Bild",
        Label::Seconds => "Sekunden",
        Label::Tenths => "Zehntel",
        Label::Hundredths => "Hundertstel",
        Label::Milliseconds => "Millisekunden",
        Label::Time => "Zeit",
        Label::Variable => "Variable",
        Label::Empty => "Leer",
        Label::ComparisonTime => "Vergleichszeit",
        Label::ComparisonSegmentTime => "Segmentzeit des Vergleichs",
        Label::DontUpdate => "Nicht aktualisieren",
        Label::DeltaOrSplitTime => "Zeit voraus / zurück oder Splitzeit, falls leer",
        Label::SegmentDelta => "Zeit gewonnen / verloren",
        Label::SegmentDeltaOrSegmentTime => "Zeit gewonnen / verloren oder Segmentzeit, falls leer",
        Label::OnStartingSegment => "Beim Start des Segments",
        Label::Contextual => "Kontextabhängig",
        Label::OnEndingSegment => "Beim Ende des Segments",
        Label::FontFamilyPlaceholder => "Schriftfamilie",
        Label::ChooseImage => "Bild auswählen…",
        Label::ChangeImage => "Bild ändern…",
        Label::FailedToOpenImageTitle => "Bild konnte nicht geöffnet werden",
        Label::FileChooserFailedTitle => "Dateiauswahl konnte nicht angezeigt werden",
        Label::FileFormat => "Format:",
        Label::FileChooserUnavailable => "Die Dateiauswahl konnte nicht geöffnet werden.",
        Label::FileChooserInterrupted => {
            "Die Dateiauswahl wurde geschlossen, ohne eine Datei zurückzugeben."
        }
        Label::FileChooserNotLocal => {
            "Die ausgewählte Datei ist nicht auf diesem Computer gespeichert."
        }
        Label::ChooseBackgroundImageTitle => "Hintergrundbild auswählen",
        Label::DeltaPlain => "Einfarbiges Delta",
        Label::DeltaVertical => "Vertikales Delta",
        Label::DeltaHorizontal => "Horizontales Delta",
        Label::SplitTime => "Splitzeit",
        Label::BestSegment => "Bestes Segment",
        Label::SegmentName => "Segmentname",
        Label::GroupName => "Gruppenname",
        Label::NumberedRow => "Zeile {number}",
        Label::Icon => "Symbol",
        Label::IconDisplayModeHidden => "Ausgeblendet",
        Label::IconDisplayModeBothRows => "Beide Zeilen",
        Label::IconDisplayModeFirstRow => "Erste Zeile",
        Label::CopySuffix => " Kopie",
        Label::ComparisonsMenu => "Vergleiche…",
        Label::CleaningMenu => "Bereinigen…",
        Label::ClearOnlyHistory => "Nur Verlauf löschen",
        Label::ClearOnlyHistoryDescription => {
            "Splits speichern den gesamten Verlauf aller Runs, einschließlich jeder Segmentzeit. Diese Informationen werden von verschiedenen Komponenten verwendet. Hiermit kannst du den Verlauf löschen. Die persönliche Bestzeit, die besten Segmentzeiten und die Vergleiche bleiben davon unberührt."
        }
        Label::ClearAllTimes => "Alle Zeiten löschen",
        Label::ClearAllTimesDescription => {
            "Entfernt alle Zeiten aus den Splits, einschließlich des gesamten Verlaufs, sodass die Splits komplett leer sind, als wären sie gerade erst erstellt worden."
        }
        Label::CleanSumOfBest => "Summe der Besten bereinigen",
        Label::CleanSumOfBestDescription => {
            "Ermöglicht es dir, mögliche Probleme im Segmentverlauf interaktiv zu entfernen, die zu einer ungenauen Summe der besten Segmente führen. Wenn du einen Split überspringst, kann die kombinierte Segmentzeit beim nächsten Split schneller sein als die Summe der einzelnen besten Segmente. Alle solchen Fälle werden aufgezeigt, sodass du sie einzeln löschen kannst, falls sie falsch erscheinen."
        }
        Label::AddComparison => "Vergleich hinzufügen",
        Label::AddComparisonDescription => {
            "Fügt einen neuen benutzerdefinierten Vergleich hinzu, in dem du beliebige Zeiten speichern kannst."
        }
        Label::ImportComparison => "Vergleich importieren",
        Label::ImportComparisonDescription => {
            "Importiert die persönliche Bestzeit einer von dir angegebenen Splits-Datei als Vergleich."
        }
        Label::GenerateGoalComparison => "Zielvergleich erzeugen",
        Label::GenerateGoalComparisonDescription => {
            "Erzeugt einen benutzerdefinierten Zielvergleich auf Basis einer Zielzeit, die du angeben kannst. Die Zeiten des Vergleichs werden anhand des Segmentverlaufs automatisch so verteilt, dass sie ungefähr den Splitzeiten für die Zielzeit entsprechen. Da der Vergleich aus dem Segmentverlauf berechnet wird, ist die Zielzeit auf den Bereich zwischen der Summe der besten und der Summe der schlechtesten Segmente begrenzt. Der Vergleich wird nur für die ausgewählte Zeitmessmethode erzeugt. Die Vergleichszeiten der anderen Zeitmessmethode bleiben unverändert, sodass du ihn mit der anderen Zeitmessmethode erneut erzeugen kannst, um Vergleichszeiten für beide Zeitmessmethoden zu erhalten."
        }
        Label::CopyComparisonDescription => {
            "Kopiert einen vorhandenen Vergleich, auch die persönliche Bestzeit oder einen anderen automatisch bereitgestellten Vergleich, als neuen benutzerdefinierten Vergleich. So kannst du zum Beispiel den letzten Run so lange als Vergleich behalten, wie du möchtest."
        }
        Label::AddComparisonPrompt => {
            "Gib den Namen des Vergleichs an, den du hinzufügen möchtest:"
        }
        Label::ComparisonAddError => {
            "Der Vergleich konnte nicht hinzugefügt werden. Möglicherweise ist der Name doppelt vergeben oder reserviert."
        }
        Label::ImportComparisonPrompt => {
            "Gib den Namen des Vergleichs an, den du importieren möchtest:"
        }
        Label::GenerateGoalComparisonPrompt => "Gib die Zeit an, die du erreichen möchtest:",
        Label::GenerateGoalComparisonError => {
            "Der Zielvergleich konnte nicht erzeugt werden. Gib eine gültige Zeit an."
        }
        Label::CopyComparisonPrompt => "Wähle den Vergleich aus, den du kopieren möchtest:",
        Label::CopyComparisonError => {
            "Der Vergleich konnte nicht kopiert werden. Möglicherweise existiert er nicht."
        }
        Label::NothingToCleanUp => "Es gibt nichts zu bereinigen.",
        Label::CleanPrompt => "Bereinigen?",
        Label::Add => "Hinzufügen",
        Label::Import => "Importieren",
        Label::Generate => "Erzeugen",
        Label::CopyAction => "Kopieren",
    }
}

/// Format a UTC changelog date with the month in its full date context.
pub fn long_date(year: i32, month: u8, day: u8) -> String {
    let month = [
        "Januar",
        "Februar",
        "März",
        "April",
        "Mai",
        "Juni",
        "Juli",
        "August",
        "September",
        "Oktober",
        "November",
        "Dezember",
    ][usize::from(month - 1)];
    format!("{day}. {month} {year}")
}
