//! Polish labels for application-owned UI text.
//! Locale selection and user-provided content stay with callers.

use crate::localization::Label;

pub const fn resolve(label: Label) -> &'static str {
    match label {
        Label::Rules => "Zasady",
        Label::RulesTimedWithoutLoads => "Biegi tej gry są mierzone bez czasów ładowania.",
        Label::RulesTimedWithGameTime => "Biegi tej gry są mierzone według czasu gry.",
        Label::RulesRequireVideo => "Biegi tej gry wymagają wideo jako dowodu.",
        Label::RulesTimedWithoutLoadsVideo => {
            "Biegi tej gry są mierzone bez czasów ładowania i wymagają wideo jako dowodu."
        }
        Label::RulesTimedWithGameTimeVideo => {
            "Biegi tej gry są mierzone według czasu gry i wymagają wideo jako dowodu."
        }
        Label::LoadingSpeedrunCatalogue => "Wczytywanie gier ze Speedrun.com…",
        Label::LoadingSpeedrunGame => "Wczytywanie szczegółów gry ze Speedrun.com…",
        Label::SpeedrunComLoadError => "Nie udało się wczytać danych ze Speedrun.com.",
        Label::SpeedrunComLoadErrorRetry => {
            "Nie udało się wczytać danych ze Speedrun.com. Kliknij, aby spróbować ponownie."
        }
        Label::RetrySpeedrunCom => "Spróbuj ponownie",
        Label::ChooseSpeedrunGame => "Wybierz grę, aby zobaczyć jej zasady.",
        Label::SpeedrunGameNotFound => "Nie znaleziono tej gry na Speedrun.com.",
        Label::NoSpeedrunRules => "Brak zasad dla tej kategorii.",
        Label::LoadingRuleImages => "Wczytywanie obrazów w zasadach…",
        Label::RuleImagesError => "Nie udało się wczytać niektórych obrazów w zasadach.",
        Label::OpenRulesLinkError => "Nie udało się otworzyć łącza.",
        Label::SpeedrunComIntegration => "Integracja ze Speedrun.com",
        Label::Region => "Region",
        Label::RegionDescription => "Region gry, która jest rozgrywana.",
        Label::Platform => "Platforma",
        Label::PlatformDescription => "Platforma, na której grana jest gra.",
        Label::UsesEmulator => "Używa emulatora",
        Label::UsesEmulatorDescription => "Czy do grania używany jest emulator.",
        Label::SpeedrunComVariableTooltip => "Zmienna Speedrun.com specyficzna dla gry.",
        Label::SpeedrunComIntegrationDescription => {
            "Pobiera nazwy gier, kategorie, zmienne, platformy, regiony i zasady ze Speedrun.com."
        }

        Label::MenuFile => "Plik",
        Label::MenuCloseWindow => "Zamknij okno",
        Label::MenuEdit => "Edycja",
        Label::MenuWindow => "Okno",
        Label::MenuAbout => "O programie {app}",
        Label::MenuSettings => "Ustawienia…",
        Label::MenuQuit => "Zakończ {app}",
        Label::MenuHide => "Ukryj {app}",
        Label::MenuHideOthers => "Ukryj pozostałe",
        Label::MenuShowAll => "Pokaż wszystkie",
        Label::MenuServices => "Usługi",
        Label::MenuMinimize => "Minimalizuj",
        Label::MenuZoom => "Przybliż",
        Label::MenuBringAllToFront => "Wszystko na wierzch",

        Label::TheRunGgUploadKeyDescription => {
            "Klucz przesyłania pozwala LiveSplit One wysyłać dane biegów na Twoje konto therun.gg. Użyj łącza obok tego pola, aby uzyskać klucz."
        }
        Label::TheRunGgUploadKey => "Klucz przesyłania",
        Label::ShowText => "Pokaż tekst",
        Label::HideText => "Ukryj tekst",
        Label::TheRunGgIntegration => "Integracja z therun.gg",
        Label::TheRunGgIntegrationDescription => {
            "Integruje z therun.gg, zapewniając śledzenie biegu na żywo oraz automatyczne przesyłanie statystyk. Aby korzystać z tej funkcji, potrzebujesz klucza przesyłania z therun.gg."
        }
        Label::TheRunGgLiveTracking => "Śledzenie na żywo",
        Label::TheRunGgLiveTrackingDescription => {
            "Po włączeniu dane splitów na żywo są wysyłane do therun.gg po każdej akcji splitu, co umożliwia śledzenie biegu na żywo na stronie."
        }
        Label::TheRunGgStatsUploading => "Przesyłanie statystyk",
        Label::TheRunGgStatsUploadingDescription => {
            "Po włączeniu plik splitów jest przesyłany do therun.gg po każdym resecie lub ukończonym biegu, automatycznie synchronizując biegi ze stroną."
        }
        Label::TheRunGgSetup => "Uzyskaj klucz przesyłania",
        Label::TheRunGgSetupFailed => "Nie można otworzyć strony konfiguracji therun.gg.",
        Label::ActivateAutoSplitter => "Aktywuj",
        Label::DeactivateAutoSplitter => "Dezaktywuj",
        Label::AutoSplitterWebsite => "Strona internetowa",
        Label::UseLocalAutoSplitter => "Użyj lokalnego auto splittera",
        Label::LocalAutoSplitterDescription => {
            "Wybierz własny plik WebAssembly. Lokalne pliki nigdy nie są aktualizowane automatycznie."
        }
        Label::AutoSplitterUsingCached => {
            "Aktualizacja nie powiodła się. Zostanie użyty wcześniej zainstalowany auto splitter."
        }
        Label::AutoSplitterWebsiteFailed => "Nie udało się otworzyć strony auto splittera.",
        Label::NoCompatibleAutoSplitters => "Dla tej gry nie ma zgodnego auto splittera.",
        Label::LoadAutoSplitterCatalog => "Spróbuj ponownie",
        Label::LoadingAutoSplitterCatalog => "Wyszukiwanie auto splittera…",
        Label::InstallingAutoSplitter => "Aktywowanie auto splittera…",
        Label::InvalidAutoSplitterDownload => "Pobrany plik nie jest modułem WebAssembly.",
        Label::AutoSplitterDataDirectoryUnavailable => {
            "Nie udało się znaleźć folderu danych aplikacji."
        }
        Label::InvalidAutoSplitterCatalog => {
            "Lista auto splitterów jest niepełna lub nieprawidłowa."
        }
        Label::AutoSplitterCatalogFailed => "Nie udało się wczytać listy auto splitterów.",
        Label::AutoSplitter => "Auto splitter",
        Label::AutoSplitterMenu => "Auto splitter…",
        Label::Apply => "Zastosuj",
        Label::ChooseAutoSplitterTitle => "Wybierz auto splitter",
        Label::WebAssemblyModules => "Moduły WebAssembly",
        Label::AutoSplitterPathPlaceholder => {
            "Pozostaw puste, aby wyłączyć, lub wybierz plik .wasm"
        }
        Label::AutoSplitterDefaultPlaceholder => {
            "Pozostaw puste, aby użyć wartości domyślnej auto splittera"
        }
        Label::ResetToDefaults => "Przywróć wartości domyślne",
        Label::ApplySplitsFailedTitle => "Nie udało się zastosować splitów",
        Label::AutoSplitterFailedTitle => "Błąd auto splittera",
        Label::LoadConfiguredAutoSplitterFailed => {
            "Nie udało się wczytać auto splittera skonfigurowanego w bieżących splitach."
        }
        Label::LoadSelectedAutoSplitterFailed => "Nie udało się wczytać wybranego auto splittera.",
        Label::UnloadAutoSplitterFailed => "Nie udało się wyładować bieżącego auto splittera.",
        Label::EmptySplitsError => "Splity nie zawierają żadnych segmentów.",
        Label::SelectOption => "Wybierz opcję",
        Label::FileTypePattern => "Pliki {type}",
        Label::AudioFiles => "Pliki dźwiękowe",
        Label::VideoFiles => "Pliki wideo",
        Label::TextFiles => "Pliki tekstowe",
        Label::FontFiles => "Pliki czcionek",
        Label::Files => "Pliki",
        Label::CreateGroup => "Utwórz grupę",
        Label::RemoveGroup => "Usuń grupę",
        Label::SubsplitDisplayModeFlat => "Płasko",
        Label::SubsplitDisplayModeCurrentGroupExpanded => "Bieżąca grupa rozwinięta",
        Label::SubsplitDisplayModeAllGroupsExpanded => "Wszystkie grupy rozwinięte",

        Label::Yes => "Tak",
        Label::No => "Nie",
        Label::Ok => "OK",
        Label::Undo => "Cofnij",
        Label::Redo => "Przywróć",
        Label::Cut => "Wytnij",
        Label::Copy => "Kopiuj",
        Label::Paste => "Wklej",
        Label::Delete => "Usuń",
        Label::SelectAll => "Zaznacz wszystko",
        Label::Cancel => "Anuluj",
        Label::Settings => "Ustawienia",
        Label::Language => "Język",
        Label::LanguageDescription => "Ustawia język używany w aplikacji.",
        Label::Theme => "Motyw",
        Label::ThemeDescription => "Ustawia, czy aplikacja używa jasnego czy ciemnego motywu.",
        Label::ThemeLightMode => "Tryb jasny",
        Label::ThemeDarkMode => "Tryb ciemny",
        Label::AlwaysOnTop => "Zawsze na wierzchu",
        Label::AlwaysOnTopDescription => "Utrzymuje okno zawsze na wierzchu innych okien.",
        Label::SaveOnReset => "Zapisuj przy resecie",
        Label::SaveOnResetDescription => {
            "Określa, czy automatycznie zapisywać splity podczas resetowania timera."
        }
        Label::HardwareAcceleration => "Używaj przyspieszenia sprzętowego",
        Label::HardwareAccelerationDescription => {
            "Używa GPU do renderowania. Wyłącz, aby zmniejszyć zużycie pamięci lub rozwiązać problemy z grafiką."
        }
        Label::RestartRequired => "Wymagane ponowne uruchomienie",
        Label::GeneralHeading => "Ogólne",
        Label::HotkeysHeading => "Skróty klawiszowe",
        Label::InvalidHotkeyTitle => "Nieprawidłowy skrót",
        Label::InvalidHotkeyDescription => "Nie udało się odczytać co najmniej jednego skrótu.",
        Label::EnableGlobalHotkeys => "Włącz globalne skróty klawiszowe…",
        Label::HotkeyInputMonitoringRequired => {
            "Zezwól na monitorowanie klawiatury w ustawieniach systemowych macOS, aby włączyć globalne skróty klawiszowe. Nadal możesz korzystać z przycisków timera."
        }
        Label::HotkeyAccessibilityRequired => {
            "Zezwól na dostęp do funkcji dostępności w ustawieniach systemowych macOS, aby włączyć globalne skróty klawiszowe. Nadal możesz korzystać z przycisków timera."
        }
        Label::HotkeyPermissionRetryHelp => {
            "Globalne skróty klawiszowe są niedostępne. Użyj przycisku poniżej, aby przyznać dostęp lub spróbować ponownie. Pozostałe ustawienia nadal można zapisać."
        }
        Label::HotkeysUnavailableTitle => "Globalne skróty klawiszowe niedostępne",
        Label::HotkeysUnavailableDescription => {
            "Globalne skróty klawiszowe są niedostępne. Nadal możesz korzystać z przycisków timera."
        }
        Label::ApplyHotkeysFailedTitle => "Nie udało się zastosować skrótów",
        Label::SaveSettingsFailedTitle => "Nie udało się zapisać ustawień",
        Label::SaveSettingsFailedDescription => {
            "Zmiany obowiązują w tej sesji, ale nie zostały zapisane. Rozwiąż poniższy problem i spróbuj ponownie."
        }
        Label::LoadSettingsFailedTitle => "Nie udało się wczytać ustawień",
        Label::LoadSettingsFailedDescription => {
            "W tej sesji timer używa ustawień domyślnych. Oryginalny plik ustawień został zachowany i nie zostanie nadpisany."
        }
        Label::SettingsRecoveryRequired => {
            "Napraw lub przenieś wskazany poniżej plik ustawień, a następnie uruchom aplikację ponownie, zanim zapiszesz preferencje."
        }
        Label::MainWindowTitle => "LiveSplit One",
        Label::About => "O programie",
        Label::AboutVersionPrefix => "Wersja:",
        Label::AboutDescription => {
            "LiveSplit One to wieloplatformowa wersja LiveSplit — zgrabnego i bardzo konfigurowalnego timera dla speedrunnerów."
        }
        Label::OpenBrowserFailedTitle => "Nie udało się otworzyć przeglądarki",
        Label::AboutViewSource => "Zobacz kod źródłowy na GitHubie",
        Label::SettingsWindowTitle => "Ustawienia",
        Label::LayoutEditorTitle => "Edytor układu",
        Label::SplitsEditorTitle => "Edytor splitów",
        Label::EditWhileRunningError => "Nie możesz edytować splitów, gdy timer działa.",
        Label::StartTimer => "Uruchom timer",
        Label::Split => "Split",
        Label::Pause => "Pauza",
        Label::Resume => "Wznów",
        Label::UndoSplit => "Cofnij split",
        Label::Reset => "Reset",
        Label::UndoAllPauses => "Cofnij wszystkie pauzy",
        Label::SkipSplit => "Pomiń split",
        Label::CompareAgainst => "Porównaj z",
        Label::RealTime => "Czas rzeczywisty",
        Label::GameTime => "Czas gry",
        Label::Variables => "Zmienne",
        Label::AddVariable => "Dodaj zmienną",
        Label::NoVariables => "Obecnie brak niestandardowych zmiennych dla tej gry.",
        Label::AddVariablePrompt => "Podaj nazwę niestandardowej zmiennej, którą chcesz dodać:",
        Label::CustomVariableTooltip => {
            "Niestandardowa zmienna określona przez Ciebie. Można ją wyświetlać za pomocą komponentu Tekst."
        }
        Label::Splits => "Splity",
        Label::Layout => "Układ",
        Label::Edit => "Edytuj…",
        Label::New => "Nowy",
        Label::Open => "Otwórz…",
        Label::OpenSubmenu => "Otwórz",
        Label::FromFile => "Z pliku…",
        Label::Save => "Zapisz",
        Label::SaveAs => "Zapisz jako…",
        Label::OpenSplitsTitle => "Otwórz splity",
        Label::OpenLayoutTitle => "Otwórz układ",
        Label::SaveSplitsTitle => "Zapisz splity",
        Label::SaveLayoutTitle => "Zapisz układ",
        Label::OpenSplitsFailedTitle => "Nie udało się otworzyć splitów",
        Label::OpenLayoutFailedTitle => "Nie udało się otworzyć układu",
        Label::FileSavedAsDifferentType => {
            "Ten plik został właśnie zapisany jako dokument innego typu."
        }
        Label::SaveSplitsFailedTitle => "Nie udało się zapisać splitów",
        Label::SaveLayoutFailedTitle => "Nie udało się zapisać układu",
        Label::UpdateTimesQuestionTitle => "Zaktualizować czasy?",
        Label::UpdateTimesQuestionDescription => {
            "Niektóre z Twoich najlepszych czasów zostały pobite. Czy chcesz je zaktualizować?"
        }
        Label::SaveSplitsQuestionTitle => "Zapisać splity?",
        Label::SaveSplitsQuestionDescription => {
            "Twoje splity zostały zaktualizowane, ale nie zostały jeszcze zapisane. Czy chcesz je teraz zapisać?"
        }
        Label::SaveLayoutQuestionTitle => "Zapisać układ?",
        Label::SaveLayoutQuestionDescription => {
            "Twój układ został zaktualizowany, ale nie został jeszcze zapisany. Czy chcesz go teraz zapisać?"
        }
        Label::LiveSplitSplits => "Splity LiveSplit",
        Label::LiveSplitLayouts => "Układy LiveSplit",
        Label::LiveSplitOneLayouts => "Układy LiveSplit One",
        Label::AllFiles => "Wszystkie pliki",
        Label::Exit => "Wyjdź",
        Label::AddComponent => "Dodaj komponent",
        Label::RemoveComponent => "Usuń komponent",
        Label::DuplicateComponent => "Duplikuj komponent",
        Label::MoveComponentUp => "Przenieś komponent w górę",
        Label::MoveComponentDown => "Przenieś komponent w dół",
        Label::Component => "Komponent",
        Label::Title => "Tytuł",
        Label::Graph => "Wykres",
        Label::CurrentComparison => "Bieżące porównanie",
        Label::CustomVariableNoneAvailable => "Brak dostępnych zmiennych",
        Label::CustomVariableNoneAvailableTooltip => {
            "Zmienne niestandardowe można zdefiniować na karcie Zmienne podczas edycji splitów. Dodatkowe zmienne niestandardowe mogą być dostarczane automatycznie przez auto splittery."
        }
        Label::Text => "Tekst",
        Label::Timer => "Timer",
        Label::DetailedTimer => "Szczegółowy timer",
        Label::SegmentTime => "Czas segmentu",
        Label::TotalPlaytime => "Łączny czas gry",
        Label::CurrentPace => "Bieżące tempo",
        Label::Delta => "Delta",
        Label::PbChance => "Szansa PB",
        Label::PossibleTimeSave => "Możliwa oszczędność czasu",
        Label::PreviousSegment => "Poprzedni segment",
        Label::SumOfBest => "Suma najlepszych",
        Label::Row => "Wiersz",
        Label::Column => "Kolumna",
        Label::Carousel => "Karuzela",
        Label::BlankSpace => "Pusta przestrzeń",
        Label::Separator => "Separator",
        Label::Rename => "Zmień nazwę",
        Label::RenameComparison => "Zmień nazwę porównania",
        Label::CopyComparison => "Kopiuj porównanie",
        Label::InsertAbove => "Wstaw powyżej",
        Label::InsertBelow => "Wstaw poniżej",
        Label::RemoveSegment => "Usuń segment",
        Label::MoveUp => "Przenieś w górę",
        Label::MoveDown => "Przenieś w dół",
        Label::SetSegmentIcon => "Ustaw ikonę segmentu",
        Label::RemoveSegmentIcon => "Usuń ikonę segmentu",
        Label::SetIcon => "Ustaw ikonę",
        Label::RemoveIcon => "Usuń ikonę",
        Label::ChooseGameIconTitle => "Wybierz ikonę gry",
        Label::ChooseSegmentIconTitle => "Wybierz ikonę segmentu",
        Label::NoGameIcon => "Brak ikony gry",
        Label::Current => "Bieżący:",
        Label::ComparisonNameInvalidOrExists => {
            "Nazwa porównania jest nieprawidłowa lub już istnieje."
        }
        Label::Game => "Gra",
        Label::GameName => "Nazwa gry",
        Label::Category => "Kategoria",
        Label::CategoryName => "Nazwa kategorii",
        Label::StartTimerAt => "Uruchom timer od",
        Label::Attempts => "Próby",
        Label::NewName => "Nowa nazwa",
        Label::ComparisonName => "Nazwa porównania",
        Label::NoSettingsAvailable => "Brak ustawień dla bieżącego zaznaczenia.",
        Label::Automatic => "Automatyczny",
        Label::Auto => "Auto",
        Label::Left => "Lewo",
        Label::Center => "Środek",
        Label::Style => "Styl",
        Label::Weight => "Grubość",
        Label::Stretch => "Rozciągnięcie",
        Label::PercentSuffix => "%",
        Label::NotSpecified => "Nie określono",
        Label::CustomColor => "Własny kolor",
        Label::DefaultFont => "Czcionka domyślna",
        Label::CustomFont => "Czcionka niestandardowa",
        Label::FontPreview => "Podgląd czcionki",
        Label::FontVariantUnavailable => "Ta rodzina czcionek nie zawiera pasującej odmiany.",
        Label::ImagePreview => "Podgląd obrazu",
        Label::ImagePreviewUnavailable => "Podgląd obrazu niedostępny",
        Label::Brightness => "Jasność",
        Label::Opacity => "Krycie",
        Label::ColorRed => "Czerwony",
        Label::ColorGreen => "Zielony",
        Label::ColorBlue => "Niebieski",
        Label::ColorHue => "Odcień",
        Label::ColorSaturation => "Nasycenie",
        Label::ColorHexCode => "Kod szesnastkowy",
        Label::ColorFormat => "Format koloru",
        Label::Blur => "Rozmycie",
        Label::Normal => "Normalny",
        Label::Italic => "Kursywa",
        Label::GradientFill => "Gradient",
        Label::RotateClockwise => "Obróć w prawo",
        Label::RotateCounterclockwise => "Obróć w lewo",
        Label::StartColor => "Kolor początkowy",
        Label::EndColor => "Kolor końcowy",
        Label::SwapColors => "Zamień kolory",
        Label::Transparent => "Przezroczysty",
        Label::Plain => "Jednolity",
        Label::Vertical => "Pionowy",
        Label::Horizontal => "Poziomy",
        Label::Alternating => "Naprzemienny",
        Label::Image => "Obraz",
        Label::Seconds => "Sekundy",
        Label::Tenths => "Dziesiąte",
        Label::Hundredths => "Setne",
        Label::Milliseconds => "Milisekundy",
        Label::Time => "Czas",
        Label::Variable => "Zmienna",
        Label::Empty => "Puste",
        Label::ComparisonTime => "Czas porównania",
        Label::ComparisonSegmentTime => "Czas segmentu porównania",
        Label::DontUpdate => "Nie aktualizuj",
        Label::OnStartingSegment => "Przy rozpoczęciu segmentu",
        Label::Contextual => "Kontekstowo",
        Label::OnEndingSegment => "Przy zakończeniu segmentu",
        Label::FontFamilyPlaceholder => "Rodzina czcionek",
        Label::ChooseImage => "Wybierz obraz…",
        Label::ChangeImage => "Zmień obraz…",
        Label::FailedToOpenImageTitle => "Nie udało się otworzyć obrazu",
        Label::FileChooserFailedTitle => "Nie udało się wyświetlić okna wyboru pliku",
        Label::FileFormat => "Format:",
        Label::FileChooserUnavailable => "Nie udało się otworzyć okna wyboru pliku.",
        Label::FileChooserInterrupted => "Okno wyboru pliku zostało zamknięte bez zwrócenia pliku.",
        Label::FileChooserNotLocal => "Wybrany plik nie jest zapisany na tym komputerze.",
        Label::ChooseBackgroundImageTitle => "Wybierz obraz tła",
        Label::SplitTime => "Czas splitu",
        Label::BestSegment => "Najlepszy segment",
        Label::SegmentName => "Nazwa segmentu",
        Label::GroupName => "Nazwa grupy",
        Label::NumberedRow => "Wiersz {number}",
        Label::Icon => "Ikona",
        Label::IconDisplayModeHidden => "Ukryta",
        Label::IconDisplayModeBothRows => "Oba wiersze",
        Label::IconDisplayModeFirstRow => "Pierwszy wiersz",
        Label::CopySuffix => " Kopia",
        Label::HotkeyAlreadyInUseDescription => {
            "Ten skrót klawiszowy jest już przypisany do innej akcji."
        }
        Label::MoveComponent => "Przenieś komponent",
        Label::ApplySettingsControls => "Zastosuj elementy sterujące ustawień",
        Label::MainComponents => "Główne komponenty",
        Label::PaceAndComparisons => "Tempo i porównania",
        Label::SegmentsAndStatistics => "Segmenty i statystyki",
        Label::TextAndLayout => "Tekst i układ",
        Label::RemoveComparison => "Usuń porównanie",
        Label::IncreaseValue => "Zwiększ wartość",
        Label::DecreaseValue => "Zmniejsz wartość",
        Label::ShowSuggestions => "Pokaż sugestie",
        Label::ClearHotkey => "Usuń skrót klawiszowy",
        Label::HotkeyButtonTooltip => {
            "Kliknij, aby nagrać skrót klawiszowy. Globalne skróty klawiszowe są obsługiwane. Nagrywanie przycisków gamepada nie jest jeszcze zaimplementowane."
        }
        Label::Oblique => "Pochyły",
        Label::Thin => "Cienki",
        Label::ExtraLight => "Bardzo lekki",
        Label::Light => "Lekki",
        Label::SemiLight => "Półlekki",
        Label::Medium => "Średni",
        Label::SemiBold => "Półgruby",
        Label::Bold => "Pogrubiony",
        Label::ExtraBold => "Bardzo pogrubiony",
        Label::Black => "Czarny",
        Label::ExtraBlack => "Bardzo czarny",
        Label::UltraCondensed => "Bardzo skondensowany",
        Label::ExtraCondensed => "Ekstra skondensowany",
        Label::Condensed => "Skondensowany",
        Label::SemiCondensed => "Półskondensowany",
        Label::SemiExpanded => "Półrozszerzony",
        Label::Expanded => "Rozszerzony",
        Label::ExtraExpanded => "Bardzo rozszerzony",
        Label::UltraExpanded => "Ultra rozszerzony",
        Label::DeltaOrSplitTime => "Delta lub czas splitu",
        Label::SegmentDelta => "Delta segmentu",
        Label::SegmentDeltaOrSegmentTime => "Delta segmentu lub czas segmentu",
        Label::DeltaPlain => "Jednolita delta",
        Label::DeltaVertical => "Pionowa delta",
        Label::DeltaHorizontal => "Pozioma delta",
        Label::ComparisonsMenu => "Porównania…",
        Label::CleaningMenu => "Czyszczenie…",
        Label::ClearOnlyHistory => "Wyczyść tylko historię",
        Label::ClearOnlyHistoryDescription => {
            "Splity przechowują pełną historię wszystkich biegów, w tym każdy czas segmentu. Te informacje są używane przez różne komponenty. Za pomocą tej opcji możesz wyczyścić historię. Rekord osobisty, najlepsze czasy segmentów i porównania nie zostaną zmienione."
        }
        Label::ClearAllTimes => "Wyczyść wszystkie czasy",
        Label::ClearAllTimesDescription => {
            "Usuwa wszystkie czasy ze splitów, w tym całą historię, tak że splity są całkowicie puste, jakby zostały dopiero utworzone."
        }
        Label::CleanSumOfBest => "Wyczyść sumę najlepszych",
        Label::CleanSumOfBestDescription => {
            "Pozwala interaktywnie usunąć potencjalne problemy w historii segmentów, które prowadzą do nieprawidłowej sumy najlepszych segmentów. Jeśli pominiesz split, przy następnym splicie łączny czas segmentu może być szybszy niż suma najlepszych czasów poszczególnych segmentów. To wskaże wszystkie takie przypadki i pozwoli je usuwać pojedynczo, jeśli któreś z nich wydaje się błędne."
        }
        Label::AddComparison => "Dodaj porównanie",
        Label::AddComparisonDescription => {
            "Dodaje nowe niestandardowe porównanie, w którym możesz przechowywać dowolne czasy."
        }
        Label::ImportComparison => "Importuj porównanie",
        Label::ImportComparisonDescription => {
            "Importuje rekord osobisty z podanego pliku splitów jako porównanie."
        }
        Label::GenerateGoalComparison => "Wygeneruj porównanie celu",
        Label::GenerateGoalComparisonDescription => {
            "Generuje niestandardowe porównanie celu na podstawie podanego przez Ciebie czasu docelowego. Czasy porównania są automatycznie rozkładane na podstawie historii segmentów, tak aby w przybliżeniu odpowiadały czasom splitów dla czasu docelowego. Ponieważ porównanie jest obliczane na podstawie historii segmentów, czas docelowy jest ograniczony do zakresu między sumą najlepszych a sumą najgorszych segmentów. Porównanie jest generowane tylko dla wybranej metody pomiaru czasu. Czasy porównania drugiej metody nie są zmieniane, więc możesz wygenerować je ponownie z drugą metodą, aby uzyskać czasy porównania dla obu metod pomiaru czasu."
        }
        Label::CopyComparisonDescription => {
            "Kopiuje dowolne istniejące porównanie, w tym rekord osobisty lub inne automatycznie dostarczane porównanie, jako nowe niestandardowe porównanie. Możesz w ten sposób na przykład zachować ostatni bieg jako porównanie tak długo, jak chcesz."
        }
        Label::AddComparisonPrompt => "Podaj nazwę porównania, które chcesz dodać:",
        Label::ComparisonAddError => {
            "Nie udało się dodać porównania. Może to być duplikat lub nazwa zastrzeżona."
        }
        Label::ImportComparisonPrompt => "Podaj nazwę porównania, które chcesz zaimportować:",
        Label::GenerateGoalComparisonPrompt => "Podaj czas, który chcesz osiągnąć:",
        Label::GenerateGoalComparisonError => {
            "Nie udało się wygenerować porównania celu. Upewnij się, że podano prawidłowy czas."
        }
        Label::CopyComparisonPrompt => "Podaj nazwę porównania, które chcesz skopiować:",
        Label::CopyComparisonError => {
            "Nie udało się skopiować porównania. Porównanie może nie istnieć."
        }
        Label::NothingToCleanUp => "Nie ma nic do wyczyszczenia.",
        Label::CleanPrompt => "Wyczyścić?",
        Label::Add => "Dodaj",
        Label::Import => "Importuj",
        Label::Generate => "Generuj",
        Label::CopyAction => "Kopiuj",
    }
}
