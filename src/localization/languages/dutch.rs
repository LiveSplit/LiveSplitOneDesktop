//! Dutch labels for application-owned UI text.
//! Locale selection and user-provided content stay with callers.

use crate::localization::Label;

pub const fn resolve(label: Label) -> &'static str {
    match label {
        Label::Rules => "Regels",
        Label::RulesTimedWithoutLoads => "Runs van dit spel worden getimed zonder laadtijden.",
        Label::RulesTimedWithGameTime => "Runs van dit spel worden getimed met speltijd.",
        Label::RulesRequireVideo => "Runs van dit spel vereisen videobewijs.",
        Label::RulesTimedWithoutLoadsVideo => {
            "Runs van dit spel worden getimed zonder laadtijden en vereisen videobewijs."
        }
        Label::RulesTimedWithGameTimeVideo => {
            "Runs van dit spel worden getimed met speltijd en vereisen videobewijs."
        }
        Label::LoadingSpeedrunCatalogue => "Spellen van Speedrun.com laden…",
        Label::LoadingSpeedrunGame => "Spelgegevens van Speedrun.com laden…",
        Label::SpeedrunComLoadError => "Gegevens van Speedrun.com konden niet worden geladen.",
        Label::SpeedrunComLoadErrorRetry => {
            "Gegevens van Speedrun.com konden niet worden geladen. Klik om het opnieuw te proberen."
        }
        Label::RetrySpeedrunCom => "Opnieuw proberen",
        Label::ChooseSpeedrunGame => "Kies een spel om de regels te bekijken.",
        Label::SpeedrunGameNotFound => "Dit spel is niet gevonden op Speedrun.com.",
        Label::NoSpeedrunRules => "Er zijn geen regels beschikbaar voor deze categorie.",
        Label::LoadingRuleImages => "Afbeeldingen bij de regels laden…",
        Label::RuleImagesError => "Sommige afbeeldingen bij de regels konden niet worden geladen.",
        Label::OpenRulesLinkError => "De link kon niet worden geopend.",
        Label::SpeedrunComIntegration => "Speedrun.com-integratie",
        Label::Region => "Regio",
        Label::RegionDescription => "De regio van het spel dat wordt gespeeld.",
        Label::Platform => "Platform",
        Label::PlatformDescription => "Het platform waarop het spel wordt gespeeld.",
        Label::UsesEmulator => "Emulator gebruikt",
        Label::UsesEmulatorDescription => "Of er een emulator wordt gebruikt om te spelen.",
        Label::SpeedrunComVariableTooltip => "Een Speedrun.com-variabele specifiek voor het spel.",
        Label::SpeedrunComIntegrationDescription => {
            "Vraagt spelnamen, categorieën, variabelen, platforms, regio’s en regels op van Speedrun.com."
        }

        Label::MenuFile => "Archief",
        Label::MenuCloseWindow => "Sluit venster",
        Label::MenuEdit => "Wijzig",
        Label::MenuWindow => "Venster",
        Label::MenuAbout => "Over {app}",
        Label::MenuSettings => "Instellingen…",
        Label::MenuQuit => "Stop {app}",
        Label::MenuHide => "Verberg {app}",
        Label::MenuHideOthers => "Verberg andere",
        Label::MenuShowAll => "Toon alles",
        Label::MenuServices => "Voorzieningen",
        Label::MenuMinimize => "Minimaliseer",
        Label::MenuZoom => "Zoom",
        Label::MenuBringAllToFront => "Alles naar voren",

        Label::TheRunGgUploadKeyDescription => {
            "Met je uploadsleutel kan LiveSplit One rungegevens naar je therun.gg-account sturen. Gebruik de link naast dit veld om je sleutel op te halen."
        }
        Label::TheRunGgUploadKey => "Uploadsleutel",
        Label::ShowText => "Tekst tonen",
        Label::HideText => "Tekst verbergen",
        Label::TheRunGgIntegration => "therun.gg-integratie",
        Label::TheRunGgIntegrationDescription => {
            "Integreert met therun.gg voor live run-tracking en automatisch uploaden van statistieken. Je hebt een uploadsleutel van therun.gg nodig om deze functie te gebruiken."
        }
        Label::TheRunGgLiveTracking => "Live tracking",
        Label::TheRunGgLiveTrackingDescription => {
            "Wanneer ingeschakeld, worden live splitgegevens na elke splitactie naar therun.gg gestuurd, zodat de run live op de website gevolgd kan worden."
        }
        Label::TheRunGgStatsUploading => "Statistieken uploaden",
        Label::TheRunGgStatsUploadingDescription => {
            "Wanneer ingeschakeld, wordt het splitsbestand na elke reset of voltooide run naar therun.gg geüpload, zodat je runs automatisch met de site worden gesynchroniseerd."
        }
        Label::TheRunGgSetup => "Uploadsleutel ophalen",
        Label::TheRunGgSetupFailed => "De therun.gg-instelpagina kon niet worden geopend.",
        Label::ActivateAutoSplitter => "Activeren",
        Label::DeactivateAutoSplitter => "Deactiveren",
        Label::AutoSplitterWebsite => "Website",
        Label::UseLocalAutoSplitter => "Een lokale auto splitter gebruiken",
        Label::AutoSplitterUsingCached => {
            "Bijwerken mislukt. De eerder geïnstalleerde auto splitter wordt gebruikt."
        }
        Label::AutoSplitterWebsiteFailed => {
            "De website van de auto splitter kon niet worden geopend."
        }
        Label::NoCompatibleAutoSplitters => {
            "Er is geen compatibele auto splitter beschikbaar voor dit spel."
        }
        Label::LoadAutoSplitterCatalog => "Opnieuw proberen",
        Label::LoadingAutoSplitterCatalog => "Zoeken naar een auto splitter…",
        Label::InstallingAutoSplitter => "Auto splitter activeren…",
        Label::InvalidAutoSplitterDownload => "Het gedownloade bestand is geen WebAssembly-module.",
        Label::AutoSplitterDataDirectoryUnavailable => {
            "De map met applicatiegegevens kon niet worden gevonden."
        }
        Label::InvalidAutoSplitterCatalog => {
            "De lijst met auto splitters is onvolledig of ongeldig."
        }
        Label::AutoSplitterCatalogFailed => "De lijst met auto splitters kon niet worden geladen.",
        Label::AutoSplitter => "Auto splitter",
        Label::AutoSplitterMenu => "Auto splitter…",
        Label::Apply => "Toepassen",
        Label::ChooseAutoSplitterTitle => "Auto splitter kiezen",
        Label::WebAssemblyModules => "WebAssembly-modules",
        Label::AutoSplitterPathPlaceholder => {
            "Laat leeg om uit te schakelen of kies een .wasm-bestand"
        }
        Label::AutoSplitterDefaultPlaceholder => {
            "Laat leeg om de standaardwaarde van de auto splitter te gebruiken"
        }
        Label::ExpandSection => "Uitklappen",
        Label::CollapseSection => "Inklappen",
        Label::EnableAll => "Alles inschakelen",
        Label::DisableAll => "Alles uitschakelen",
        Label::ResetToDefaults => "Standaardwaarden herstellen",
        Label::ApplySplitsFailedTitle => "Splits toepassen mislukt",
        Label::AutoSplitterFailedTitle => "Auto splitter mislukt",
        Label::LoadConfiguredAutoSplitterFailed => {
            "De auto splitter die in de huidige splits is ingesteld, kon niet worden geladen."
        }
        Label::LoadSelectedAutoSplitterFailed => {
            "De geselecteerde auto splitter kon niet worden geladen."
        }
        Label::UnloadAutoSplitterFailed => "De huidige auto splitter kon niet worden ontladen.",
        Label::EmptySplitsError => "De splits bevatten geen segmenten.",
        Label::SelectOption => "Kies een optie",
        Label::FileTypePattern => "{type}-bestanden",
        Label::AudioFiles => "Audiobestanden",
        Label::VideoFiles => "Videobestanden",
        Label::TextFiles => "Tekstbestanden",
        Label::FontFiles => "Lettertypebestanden",
        Label::Files => "Bestanden",
        Label::CreateGroup => "Groep aanmaken",
        Label::RemoveGroup => "Groep verwijderen",
        Label::SubsplitDisplayModeFlat => "Plat",
        Label::SubsplitDisplayModeCurrentGroupExpanded => "Huidige groep uitgeklapt",
        Label::SubsplitDisplayModeAllGroupsExpanded => "Alle groepen uitgeklapt",

        Label::Yes => "Ja",
        Label::No => "Nee",
        Label::Ok => "OK",
        Label::Undo => "Ongedaan maken",
        Label::Redo => "Opnieuw",
        Label::Cut => "Knippen",
        Label::OpenLink => "Link openen",
        Label::CopyLinkAddress => "Linkadres kopiëren",
        Label::Copy => "Kopiëren",
        Label::Paste => "Plakken",
        Label::Delete => "Verwijderen",
        Label::SelectAll => "Alles selecteren",
        Label::Back => "Terug",
        Label::Forward => "Vooruit",
        Label::HistoryEmpty => "Geen navigatiegeschiedenis.",
        Label::HistoryBack => "Je kunt teruggaan.",
        Label::HistoryForward => "Je kunt vooruitgaan.",
        Label::HistoryBoth => "Je kunt teruggaan of vooruitgaan.",
        Label::Cancel => "Annuleren",
        Label::Settings => "Instellingen",
        Label::Language => "Taal",
        Label::LanguageDescription => "Stelt de taal in die in de applicatie wordt gebruikt.",
        Label::Theme => "Thema",
        Label::ThemeDescription => {
            "Stelt in of de applicatie het lichte of donkere thema gebruikt."
        }
        Label::ThemeLightMode => "Lichte modus",
        Label::ThemeDarkMode => "Donkere modus",
        Label::AlwaysOnTop => "Altijd bovenaan",
        Label::AlwaysOnTopDescription => "Houdt het venster altijd boven andere vensters.",
        Label::SaveOnReset => "Opslaan bij reset",
        Label::SaveOnResetDescription => {
            "Bepaalt of de splits automatisch worden opgeslagen bij het resetten van de timer."
        }
        Label::HardwareAcceleration => "Hardwareversnelling gebruiken",
        Label::HardwareAccelerationDescription => {
            "Gebruikt de GPU voor de weergave. Schakel dit uit om het geheugengebruik te verminderen of grafische problemen op te lossen."
        }
        Label::RestartQuestionTitle => "LiveSplit One nu opnieuw starten?",
        Label::RestartQuestionDescription => {
            "De wijziging in de hardwareversnelling wordt van kracht wanneer je LiveSplit One opnieuw start."
        }
        Label::RestartNow => "Nu opnieuw starten",
        Label::Later => "Later",
        Label::RestartFailed => {
            "LiveSplit One kon niet opnieuw worden gestart. Open de toepassing opnieuw."
        }
        Label::GeneralHeading => "Algemeen",
        Label::HotkeysHeading => "Sneltoetsen",
        Label::InvalidHotkeyTitle => "Ongeldige sneltoets",
        Label::InvalidHotkeyDescription => "Een of meer sneltoetsen konden niet worden verwerkt.",
        Label::EnableGlobalHotkeys => "Globale sneltoetsen inschakelen…",
        Label::HotkeyInputMonitoringRequired => {
            "Sta het volgen van toetsenbordinvoer toe in de systeeminstellingen van macOS om globale sneltoetsen in te schakelen. Je kunt de bediening van de timer nog steeds gebruiken."
        }
        Label::HotkeyAccessibilityRequired => {
            "Sta toegankelijkheidstoegang toe in de systeeminstellingen van macOS om globale sneltoetsen in te schakelen. Je kunt de bediening van de timer nog steeds gebruiken."
        }
        Label::HotkeyPermissionRetryHelp => {
            "Globale sneltoetsen zijn niet beschikbaar. Gebruik de knop hieronder om toegang te verlenen of het opnieuw te proberen. Andere instellingen kunnen nog steeds worden opgeslagen."
        }
        Label::HotkeysUnavailableTitle => "Globale sneltoetsen niet beschikbaar",
        Label::HotkeysUnavailableDescription => {
            "Globale sneltoetsen zijn niet beschikbaar. Je kunt de bediening van de timer nog steeds gebruiken."
        }
        Label::ApplyHotkeysFailedTitle => "Toepassen van sneltoetsen mislukt",
        Label::SaveSettingsFailedTitle => "Instellingen opslaan mislukt",
        Label::SaveSettingsFailedDescription => {
            "Je wijzigingen zijn actief voor deze sessie, maar konden niet worden opgeslagen. Los het onderstaande probleem op en probeer het opnieuw."
        }
        Label::LoadSettingsFailedTitle => "Instellingen konden niet worden geladen",
        Label::LoadSettingsFailedDescription => {
            "De timer gebruikt de standaardinstellingen voor deze sessie. Het oorspronkelijke instellingenbestand is behouden en wordt niet overschreven."
        }
        Label::SettingsRecoveryRequired => {
            "Herstel of verplaats het onderstaande instellingenbestand en start de applicatie opnieuw voordat je voorkeuren opslaat."
        }
        Label::MainWindowTitle => "LiveSplit One",
        Label::TimerMenu => "Timermenu",
        Label::About => "Over",
        Label::AboutVersionPrefix => "Versie:",
        Label::AboutDescription => {
            "LiveSplit One is een multiplatform-versie van LiveSplit, de strakke en zeer aanpasbare timer voor speedrunners."
        }
        Label::OpenBrowserFailedTitle => "Browser openen mislukt",
        Label::AboutViewSource => "Bekijk de broncode op GitHub",
        Label::AboutRecentChanges => "Recente wijzigingen",
        Label::AboutContributors => "Bijdragers",
        Label::SettingsWindowTitle => "Instellingen",
        Label::LayoutEditorTitle => "Lay-outeditor",
        Label::SplitsEditorTitle => "Splits-editor",
        Label::RunDetails => "Rundetails",
        Label::RegionLandmarkType => "regio",
        Label::EditorActions => "Editoracties",
        Label::EditWhileRunningError => "Je kunt je splits niet bewerken terwijl de timer loopt.",
        Label::StartTimer => "Timer starten",
        Label::Split => "Split",
        Label::Pause => "Pauze",
        Label::Resume => "Hervatten",
        Label::UndoSplit => "Split ongedaan maken",
        Label::Reset => "Reset",
        Label::UndoAllPauses => "Alle pauzes ongedaan maken",
        Label::SkipSplit => "Split overslaan",
        Label::CompareAgainst => "Vergelijken met",
        Label::RealTime => "Echte tijd",
        Label::GameTime => "Speltijd",
        Label::Variables => "Variabelen",
        Label::AddVariable => "Variabele toevoegen",
        Label::NoVariables => "Er zijn momenteel geen aangepaste variabelen voor dit spel.",
        Label::AddVariablePrompt => {
            "Geef de naam van de aangepaste variabele op die je wilt toevoegen:"
        }
        Label::CustomVariableTooltip => {
            "Een door jou opgegeven variabele. Deze kan worden weergegeven met de component Tekst."
        }
        Label::Splits => "Splits",
        Label::Layout => "Lay-out",
        Label::IgnoreMouseWhileRunning => "Muis negeren tijdens het lopen",
        Label::IgnoreMouseWhileRunningDescription => {
            "Het timer venster negeert muisinvoer terwijl de timer loopt."
        }
        Label::Edit => "Bewerken…",
        Label::New => "Nieuw",
        Label::Open => "Openen…",
        Label::OpenSubmenu => "Openen",
        Label::FromFile => "Uit bestand…",
        Label::Save => "Opslaan",
        Label::SaveAs => "Opslaan als…",
        Label::OpenSplitsTitle => "Splits openen",
        Label::OpenLayoutTitle => "Lay-out openen",
        Label::SaveSplitsTitle => "Splits opslaan",
        Label::SaveLayoutTitle => "Lay-out opslaan",
        Label::OpenSplitsFailedTitle => "Splits openen mislukt",
        Label::OpenLayoutFailedTitle => "Lay-out openen mislukt",
        Label::FileSavedAsDifferentType => {
            "Dit bestand is zojuist als een ander documenttype opgeslagen."
        }
        Label::SaveSplitsFailedTitle => "Splits opslaan mislukt",
        Label::SaveLayoutFailedTitle => "Lay-out opslaan mislukt",
        Label::UpdateTimesQuestionTitle => "Tijden bijwerken?",
        Label::UpdateTimesQuestionDescription => {
            "Je hebt enkele van je beste tijden verbeterd. Wil je ze bijwerken?"
        }
        Label::SaveSplitsQuestionTitle => "Splits opslaan?",
        Label::SaveSplitsQuestionDescription => {
            "Je splits zijn bijgewerkt, maar nog niet opgeslagen. Wil je ze nu opslaan?"
        }
        Label::SaveLayoutQuestionTitle => "Lay-out opslaan?",
        Label::SaveLayoutQuestionDescription => {
            "Je lay-out is bijgewerkt, maar nog niet opgeslagen. Wil je deze nu opslaan?"
        }
        Label::LiveSplitSplits => "LiveSplit-splits",
        Label::LiveSplitLayouts => "LiveSplit-lay-outs",
        Label::LiveSplitOneLayouts => "LiveSplit One-lay-outs",
        Label::AllFiles => "Alle bestanden",
        Label::Exit => "Afsluiten",
        Label::AddComponent => "Component toevoegen",
        Label::RemoveComponent => "Component verwijderen",
        Label::DuplicateComponent => "Component dupliceren",
        Label::MoveComponentUp => "Component omhoog",
        Label::MoveComponentDown => "Component omlaag",
        Label::Component => "Component",
        Label::Title => "Titel",
        Label::Graph => "Grafiek",
        Label::CurrentComparison => "Huidige vergelijking",
        Label::CustomVariableNoneAvailable => "Geen variabelen beschikbaar",
        Label::CustomVariableNoneAvailableTooltip => {
            "Aangepaste variabelen kunnen worden gedefinieerd op het tabblad Variabelen bij het bewerken van splits. Extra aangepaste variabelen kunnen automatisch worden geleverd door auto splitters."
        }
        Label::Text => "Tekst",
        Label::Timer => "Timer",
        Label::DetailedTimer => "Gedetailleerde timer",
        Label::SegmentTime => "Segmenttijd",
        Label::TotalPlaytime => "Totale speeltijd",
        Label::CurrentPace => "Huidige pace",
        Label::Delta => "Delta",
        Label::PbChance => "PB-kans",
        Label::PossibleTimeSave => "Mogelijke tijdbesparing",
        Label::PreviousSegment => "Vorig segment",
        Label::SumOfBest => "Som van beste",
        Label::Row => "Rij",
        Label::Column => "Kolom",
        Label::Carousel => "Carrousel",
        Label::BlankSpace => "Lege ruimte",
        Label::Separator => "Scheiding",
        Label::Rename => "Hernoemen",
        Label::RenameComparison => "Vergelijking hernoemen",
        Label::CopyComparison => "Vergelijking kopiëren",
        Label::InsertAbove => "Boven invoegen",
        Label::InsertBelow => "Onder invoegen",
        Label::RemoveSegment => "Segment verwijderen",
        Label::MoveUp => "Omhoog",
        Label::MoveDown => "Omlaag",
        Label::SetSegmentIcon => "Segmentpictogram instellen",
        Label::RemoveSegmentIcon => "Segmentpictogram verwijderen",
        Label::SetIcon => "Pictogram instellen",
        Label::RemoveIcon => "Pictogram verwijderen",
        Label::ChooseGameIconTitle => "Spelpictogram kiezen",
        Label::ChooseSegmentIconTitle => "Segmentpictogram kiezen",
        Label::NoGameIcon => "Geen spelpictogram",
        Label::Current => "Huidig:",
        Label::ComparisonNameInvalidOrExists => {
            "De naam van de vergelijking is ongeldig of bestaat al."
        }
        Label::Game => "Spel",
        Label::Category => "Categorie",
        Label::StartTimerAt => "Timer starten op",
        Label::Attempts => "Pogingen",
        Label::InvalidTimerOffset => "Voer een starttijd in, bijvoorbeeld -0:05.",
        Label::InvalidAttemptCount => "Voer een geheel getal van 0 tot en met 4294967295 in.",
        Label::EnterInteger => "Voer een geheel getal in.",
        Label::EnterUnsignedInteger => "Voer nul of een positief geheel getal in.",
        Label::EnterSmallerInteger => "Voer een kleiner geheel getal in.",
        Label::EnterLargerInteger => "Voer een groter geheel getal in.",
        Label::InvalidSegmentTime => "Voer een tijd van nul of meer in, of laat het veld leeg.",
        Label::NewName => "Nieuwe naam",
        Label::ComparisonName => "Vergelijkingsnaam",
        Label::NoSettingsAvailable => "Geen instellingen beschikbaar voor de huidige selectie.",
        Label::Automatic => "Automatisch",
        Label::Auto => "Auto",
        Label::Left => "Links",
        Label::Center => "Midden",
        Label::Style => "Stijl",
        Label::Weight => "Gewicht",
        Label::Stretch => "Rek",
        Label::PercentSuffix => "%",
        Label::NotSpecified => "Niet ingesteld",
        Label::CustomColor => "Aangepaste kleur",
        Label::DefaultFont => "Standaardlettertype",
        Label::CustomFont => "Aangepast lettertype",
        Label::FontPreview => "Lettertypevoorbeeld",
        Label::FontVariantUnavailable => "Deze lettertypefamilie bevat geen bijpassende variant.",
        Label::ImagePreview => "Afbeeldingsvoorbeeld",
        Label::ImagePreviewUnavailable => "Afbeeldingsvoorbeeld niet beschikbaar",
        Label::Brightness => "Helderheid",
        Label::Opacity => "Ondoorzichtigheid",
        Label::ColorPink => "Roze",
        Label::ColorPurple => "Paars",
        Label::ColorDeepPurple => "Donkerpaars",
        Label::ColorIndigo => "Indigo",
        Label::ColorLightBlue => "Lichtblauw",
        Label::ColorCyan => "Cyaan",
        Label::ColorTeal => "Blauwgroen",
        Label::ColorLightGreen => "Lichtgroen",
        Label::ColorLime => "Limoengroen",
        Label::ColorYellow => "Geel",
        Label::ColorAmber => "Amber",
        Label::ColorOrange => "Oranje",
        Label::ColorDeepOrange => "Donkeroranje",
        Label::ColorBrown => "Bruin",
        Label::ColorGrey => "Grijs",
        Label::ColorBlueGrey => "Blauwgrijs",
        Label::ColorBlack => "Zwart",
        Label::ColorWhite => "Wit",
        Label::ColorRed => "Rood",
        Label::ColorGreen => "Groen",
        Label::ColorBlue => "Blauw",
        Label::ColorHue => "Tint",
        Label::ColorSaturation => "Verzadiging",
        Label::ColorAlpha => "Alfa",
        Label::ColorValue => "Helderheid",
        Label::ColorHexCode => "Hexadecimaal",
        Label::InvalidHexColor => {
            "Voer drie of zes hexadecimale cijfers in, bijvoorbeeld #F80 of #FF8800."
        }
        Label::ColorChannelRange => "Voer een getal van 0 tot en met {max} in.",
        Label::ColorCopied => "Kleur naar het klembord gekopieerd",
        Label::CopyColor => "Kleur naar het klembord kopiëren",
        Label::PickScreenColor => "Kleur van het scherm kiezen",
        Label::ColorFormat => "Kleurformaat",
        Label::Blur => "Vervaging",
        Label::Normal => "Normaal",
        Label::Italic => "Cursief",
        Label::GradientFill => "Kleurverloop",
        Label::RotateClockwise => "Rechtsom draaien",
        Label::RotateCounterclockwise => "Linksom draaien",
        Label::StartColor => "Beginkleur",
        Label::EndColor => "Eindkleur",
        Label::SwapColors => "Kleuren omwisselen",
        Label::Transparent => "Transparant",
        Label::Plain => "Effen",
        Label::Vertical => "Verticaal",
        Label::Horizontal => "Horizontaal",
        Label::Alternating => "Afwisselend",
        Label::Image => "Afbeelding",
        Label::Seconds => "Seconden",
        Label::Tenths => "Tienden",
        Label::Hundredths => "Honderdsten",
        Label::Milliseconds => "Milliseconden",
        Label::Time => "Tijd",
        Label::Variable => "Variabele",
        Label::Empty => "Leeg",
        Label::ComparisonTime => "Vergelijkingstijd",
        Label::ComparisonSegmentTime => "Segmenttijd van vergelijking",
        Label::DontUpdate => "Niet bijwerken",
        Label::OnStartingSegment => "Bij start van segment",
        Label::Contextual => "Contextueel",
        Label::OnEndingSegment => "Bij einde van segment",
        Label::FontFamilyPlaceholder => "Lettertypefamilie",
        Label::ChooseImage => "Afbeelding kiezen…",
        Label::ChangeImage => "Afbeelding wijzigen…",
        Label::FailedToOpenImageTitle => "Afbeelding openen mislukt",
        Label::FileChooserFailedTitle => "Bestandskiezer weergeven mislukt",
        Label::FileFormat => "Formaat:",
        Label::FileChooserUnavailable => "De bestandskiezer kon niet worden geopend.",
        Label::FileChooserInterrupted => {
            "De bestandskiezer is gesloten zonder een bestand terug te geven."
        }
        Label::FileChooserNotLocal => "Het gekozen bestand staat niet op deze computer.",
        Label::ChooseBackgroundImageTitle => "Achtergrondafbeelding kiezen",
        Label::SplitTime => "Splittijd",
        Label::BestSegment => "Beste segment",
        Label::SegmentName => "Segmentnaam",
        Label::GroupName => "Groepsnaam",
        Label::NumberedRow => "Rij {number}",
        Label::Icon => "Pictogram",
        Label::HotkeyAlreadyInUseDescription => {
            "Die sneltoets is al aan een andere actie toegewezen."
        }
        Label::MoveComponent => "Component verplaatsen",
        Label::ApplySettingsControls => "Instellingsbediening toepassen",
        Label::MainComponents => "Hoofdcomponenten",
        Label::PaceAndComparisons => "Pace en vergelijkingen",
        Label::SegmentsAndStatistics => "Segmenten en statistieken",
        Label::TextAndLayout => "Tekst en lay-out",
        Label::ComponentTitleDescription => {
            "Toont de naam van de spel en de categorie, plus eventueel icoon, pogingen en voltooide runs."
        }
        Label::ComponentSplitsDescription => {
            "Hoofdcomponent voor split-tijden met icoon, naam, delta en tijd; bevat scrollen."
        }
        Label::ComponentTimerDescription => {
            "Toont totale tijd als digitale klok, kleur gebaseerd op vergelijking."
        }
        Label::ComponentDetailedTimerDescription => {
            "Toont totale tijd en segmenttijd, plus optioneel vergelijkingen, icoon en naam."
        }
        Label::ComponentCurrentComparisonDescription => {
            "Toont de naam van de huidige vergelijking."
        }
        Label::ComponentCurrentPaceDescription => {
            "Voorspelt de eindtijd op basis van de gekozen vergelijking."
        }
        Label::ComponentDeltaDescription => {
            "Toont hoeveel je voor/achter ligt t.o.v. de vergelijking."
        }
        Label::ComponentGraphDescription => {
            "Visualiseert hoe ver de run voor/achter ligt t.o.v. de vergelijking, met punten per delta."
        }
        Label::ComponentPbChanceDescription => {
            "Toont de kans om PB te halen; verandert tijdens de run."
        }
        Label::ComponentSegmentTimeDescription => {
            "Toont segmenttijd voor de gekozen vergelijking; anders huidige vergelijking."
        }
        Label::ComponentPreviousSegmentDescription => {
            "Toont winst/verlies in vorig segment en potentiële besparing; kan Live Segment tonen."
        }
        Label::ComponentPossibleTimeSaveDescription => {
            "Toont mogelijke besparing op het huidige segment en totaal."
        }
        Label::ComponentSumOfBestDescription => {
            "Toont de snelst mogelijke eindtijd op basis van historische runs."
        }
        Label::ComponentTotalPlaytimeDescription => "Toont de totale speeltijd van de categorie.",
        Label::ComponentTextDescription => {
            "Toont tekst; gecentreerd of links/rechts, of een aangepaste variabele."
        }
        Label::ComponentBlankSpaceDescription => "Leeg component voor padding tussen onderdelen.",
        Label::RowDescription => {
            "Een rij componenten die horizontaal zijn ingedeeld, waardoor de lay-outrichting voor de componenten binnenin verandert."
        }
        Label::ColumnDescription => {
            "Een kolom componenten die verticaal zijn ingedeeld, waardoor de lay-outrichting voor de componenten binnenin verandert."
        }
        Label::ComponentCarouselDescription => {
            "Toont steeds één onderliggend component en wisselt daartussen. Geeft voorrang aan componenten waarvan de inhoud is veranderd en schakelt anders na een interval."
        }
        Label::ComponentSeparatorDescription => "Tekent een scheidingslijn tussen componenten.",
        Label::ComponentVariableDescription => {
            "Maakt een tekstcomponent die de waarde van variabele “{name}” toont."
        }
        Label::RemoveComparison => "Vergelijking verwijderen",
        Label::IncreaseValue => "Waarde verhogen",
        Label::DecreaseValue => "Waarde verlagen",
        Label::ShowSuggestions => "Suggesties tonen",
        Label::ClearHotkey => "Sneltoets wissen",
        Label::HotkeyButtonTooltip => {
            "Activeer deze knop, druk op de gewenste toetsencombinatie en laat de toetsen los. Globale sneltoetsen worden ondersteund. Het opnemen van gamepadknoppen is nog niet geïmplementeerd."
        }
        Label::Oblique => "Schuin",
        Label::Thin => "Dun",
        Label::ExtraLight => "Extra licht",
        Label::Light => "Licht",
        Label::SemiLight => "Halflicht",
        Label::Medium => "Middel",
        Label::SemiBold => "Halfvet",
        Label::Bold => "Vet",
        Label::ExtraBold => "Extra vet",
        Label::Black => "Zwart",
        Label::ExtraBlack => "Extra zwart",
        Label::UltraCondensed => "Ultra gecondenseerd",
        Label::ExtraCondensed => "Extra gecondenseerd",
        Label::Condensed => "Gecondenseerd",
        Label::SemiCondensed => "Half gecondenseerd",
        Label::SemiExpanded => "Half uitgebreid",
        Label::Expanded => "Uitgebreid",
        Label::ExtraExpanded => "Extra uitgebreid",
        Label::UltraExpanded => "Ultra uitgebreid",
        Label::DeltaOrSplitTime => "Delta of splittijd",
        Label::SegmentDelta => "Segmentdelta",
        Label::SegmentDeltaOrSegmentTime => "Segmentdelta of segmenttijd",
        Label::DeltaPlain => "Effen delta",
        Label::DeltaVertical => "Verticale delta",
        Label::DeltaHorizontal => "Horizontale delta",
        Label::IconDisplayModeHidden => "Verborgen",
        Label::IconDisplayModeBothRows => "Beide rijen",
        Label::IconDisplayModeFirstRow => "Eerste rij",
        Label::CopySuffix => " Kopie",
        Label::ComparisonsMenu => "Vergelijkingen…",
        Label::CleaningMenu => "Opschonen…",
        Label::ClearOnlyHistory => "Alleen geschiedenis wissen",
        Label::ClearOnlyHistoryDescription => {
            "Splits bewaren de volledige geschiedenis van alle runs, inclusief elke segmenttijd. Deze informatie wordt door verschillende componenten gebruikt. Hiermee kun je de geschiedenis wissen. Het persoonlijk record, de beste segmenttijden en de vergelijkingen blijven ongewijzigd."
        }
        Label::ClearAllTimes => "Alle tijden wissen",
        Label::ClearAllTimesDescription => {
            "Verwijdert alle tijden uit de splits, inclusief de volledige geschiedenis, zodat de splits volledig leeg zijn, alsof ze net zijn aangemaakt."
        }
        Label::CleanSumOfBest => "Som van beste opschonen",
        Label::CleanSumOfBestDescription => {
            "Laat je interactief mogelijke problemen in de segmentgeschiedenis verwijderen die tot een onjuiste som van beste segmenten leiden. Als je een split overslaat, kan de gecombineerde segmenttijd bij de volgende split sneller zijn dan de som van de afzonderlijke beste segmenten. Alle zulke gevallen worden aangewezen, zodat je ze afzonderlijk kunt verwijderen als ze onjuist lijken."
        }
        Label::AddComparison => "Vergelijking toevoegen",
        Label::AddComparisonDescription => {
            "Voegt een nieuwe aangepaste vergelijking toe waarin je tijden kunt opslaan."
        }
        Label::ImportComparison => "Vergelijking importeren",
        Label::ImportComparisonDescription => {
            "Importeert het persoonlijk record van een splitsbestand dat je opgeeft als vergelijking."
        }
        Label::GenerateGoalComparison => "Doelvergelijking genereren",
        Label::GenerateGoalComparisonDescription => {
            "Genereert een aangepaste doelvergelijking op basis van een doeltijd die je kunt opgeven. De tijden van de vergelijking worden automatisch verdeeld op basis van de segmentgeschiedenis, zodat ze ongeveer weergeven hoe de splittijden voor de doeltijd eruit zouden zien. Omdat de vergelijking uit de segmentgeschiedenis wordt berekend, is de doeltijd beperkt tot het bereik tussen de som van de beste segmenten en de som van de slechtste segmenten. De vergelijking wordt alleen voor de geselecteerde timingmethode gegenereerd. De vergelijkingstijden van de andere timingmethode worden niet gewijzigd, dus je kunt hem opnieuw genereren met de andere timingmethode om vergelijkingstijden voor beide timingmethoden te krijgen."
        }
        Label::CopyComparisonDescription => {
            "Kopieert een bestaande vergelijking, inclusief het persoonlijk record of een andere automatisch geleverde vergelijking, als nieuwe aangepaste vergelijking. Zo kun je bijvoorbeeld de laatste run als vergelijking bewaren zolang je wilt."
        }
        Label::AddComparisonPrompt => "Geef de naam van de vergelijking op die je wilt toevoegen:",
        Label::ComparisonAddError => {
            "De vergelijking kon niet worden toegevoegd. Mogelijk is de naam een duplicaat of gereserveerd."
        }
        Label::ImportComparisonPrompt => {
            "Geef de naam van de vergelijking op die je wilt importeren:"
        }
        Label::GenerateGoalComparisonPrompt => "Geef de tijd op die je wilt behalen:",
        Label::GenerateGoalComparisonError => {
            "Doelvergelijking genereren mislukt. Controleer of de tijd geldig is."
        }
        Label::CopyComparisonPrompt => "Selecteer de vergelijking die je wilt kopiëren:",
        Label::CopyComparisonError => {
            "Kopiëren van de vergelijking mislukt. Mogelijk bestaat de vergelijking niet."
        }
        Label::NothingToCleanUp => "Er is niets op te schonen.",
        Label::CleanPrompt => "Opschonen?",
        Label::Add => "Toevoegen",
        Label::Import => "Importeren",
        Label::Generate => "Genereren",
        Label::CopyAction => "Kopiëren",
    }
}

/// Format a UTC changelog date with the month in its full date context.
pub fn long_date(year: i32, month: u8, day: u8) -> String {
    let month = [
        "januari",
        "februari",
        "maart",
        "april",
        "mei",
        "juni",
        "juli",
        "augustus",
        "september",
        "oktober",
        "november",
        "december",
    ][usize::from(month - 1)];
    format!("{day} {month} {year}")
}
