//! Italian labels for application-owned UI text.
//! Locale selection and user-provided content stay with callers.

use crate::localization::Label;

pub const fn resolve(label: Label) -> &'static str {
    match label {
        Label::Rules => "Regole",
        Label::RulesTimedWithoutLoads => {
            "Le run di questo gioco sono cronometrate senza tempi di caricamento."
        }
        Label::RulesTimedWithGameTime => {
            "Le run di questo gioco sono cronometrate con il tempo di gioco."
        }
        Label::RulesRequireVideo => "Le run di questo gioco richiedono prova video.",
        Label::RulesTimedWithoutLoadsVideo => {
            "Le run di questo gioco sono cronometrate senza tempi di caricamento e richiedono prova video."
        }
        Label::RulesTimedWithGameTimeVideo => {
            "Le run di questo gioco sono cronometrate con il tempo di gioco e richiedono prova video."
        }
        Label::LoadingSpeedrunCatalogue => "Caricamento dei giochi da Speedrun.com…",
        Label::LoadingSpeedrunGame => "Caricamento dei dettagli del gioco da Speedrun.com…",
        Label::SpeedrunComLoadError => "Impossibile caricare i dati da Speedrun.com.",
        Label::SpeedrunComLoadErrorRetry => {
            "Impossibile caricare i dati da Speedrun.com. Fai clic per riprovare."
        }
        Label::RetrySpeedrunCom => "Riprova",
        Label::ChooseSpeedrunGame => "Seleziona un gioco per visualizzarne le regole.",
        Label::SpeedrunGameNotFound => "Questo gioco non è stato trovato su Speedrun.com.",
        Label::NoSpeedrunRules => "Non sono disponibili regole per questa categoria.",
        Label::LoadingRuleImages => "Caricamento delle immagini delle regole…",
        Label::RuleImagesError => "Impossibile caricare alcune immagini delle regole.",
        Label::OpenRulesLinkError => "Impossibile aprire il collegamento.",
        Label::SpeedrunComIntegration => "Integrazione Speedrun.com",
        Label::Region => "Regione",
        Label::RegionDescription => "La regione del gioco che si sta giocando.",
        Label::Platform => "Piattaforma",
        Label::PlatformDescription => "La piattaforma su cui si gioca.",
        Label::UsesEmulator => "Usa emulatore",
        Label::UsesEmulatorDescription => "Se viene usato un emulatore per giocare.",
        Label::SpeedrunComVariableTooltip => "Variabile di Speedrun.com specifica del gioco.",
        Label::SpeedrunComIntegrationDescription => {
            "Richiede nomi dei giochi, categorie, variabili, piattaforme, regioni e regole da Speedrun.com."
        }

        Label::MenuFile => "File",
        Label::MenuCloseWindow => "Chiudi finestra",
        Label::MenuEdit => "Modifica",
        Label::MenuWindow => "Finestra",
        Label::MenuAbout => "Informazioni su {app}",
        Label::MenuSettings => "Impostazioni…",
        Label::MenuQuit => "Esci da {app}",
        Label::MenuHide => "Nascondi {app}",
        Label::MenuHideOthers => "Nascondi altre",
        Label::MenuShowAll => "Mostra tutte",
        Label::MenuServices => "Servizi",
        Label::MenuMinimize => "Contrai",
        Label::MenuZoom => "Ridimensiona",
        Label::MenuBringAllToFront => "Porta tutto in primo piano",

        Label::TheRunGgUploadKeyDescription => {
            "La chiave di upload consente a LiveSplit One di inviare i dati delle run al tuo account therun.gg. Usa il collegamento accanto a questo campo per ottenere la chiave."
        }
        Label::TheRunGgUploadKey => "Chiave di upload",
        Label::ShowText => "Mostra testo",
        Label::HideText => "Nascondi testo",
        Label::TheRunGgIntegration => "Integrazione therun.gg",
        Label::TheRunGgIntegrationDescription => {
            "Si integra con therun.gg per il tracciamento live delle run e il caricamento automatico delle statistiche. Per usare questa funzionalità è necessaria una chiave di upload di therun.gg."
        }
        Label::TheRunGgLiveTracking => "Tracciamento live",
        Label::TheRunGgLiveTrackingDescription => {
            "Quando è attivo, i dati live degli split vengono inviati a therun.gg dopo ogni azione di split, consentendo il tracciamento in tempo reale sul sito."
        }
        Label::TheRunGgStatsUploading => "Caricamento statistiche",
        Label::TheRunGgStatsUploadingDescription => {
            "Quando è attivo, il file degli split viene caricato su therun.gg dopo ogni reimpostazione o run completata, sincronizzando automaticamente le tue run con il sito."
        }
        Label::TheRunGgSetup => "Ottieni la chiave di upload",
        Label::TheRunGgSetupFailed => {
            "Impossibile aprire la pagina di configurazione di therun.gg."
        }
        Label::ActivateAutoSplitter => "Attiva",
        Label::DeactivateAutoSplitter => "Disattiva",
        Label::AutoSplitterWebsite => "Sito web",
        Label::UseLocalAutoSplitter => "Usa un auto splitter locale",
        Label::AutoSplitterUsingCached => {
            "Aggiornamento non riuscito. Verrà usato l’auto splitter già installato."
        }
        Label::AutoSplitterWebsiteFailed => "Impossibile aprire il sito web dell’auto splitter.",
        Label::NoCompatibleAutoSplitters => {
            "Non è disponibile un auto splitter compatibile per questo gioco."
        }
        Label::LoadAutoSplitterCatalog => "Riprova",
        Label::LoadingAutoSplitterCatalog => "Ricerca di un auto splitter…",
        Label::InstallingAutoSplitter => "Attivazione dell’auto splitter…",
        Label::InvalidAutoSplitterDownload => "Il file scaricato non è un modulo WebAssembly.",
        Label::AutoSplitterDataDirectoryUnavailable => {
            "Impossibile trovare la cartella dei dati dell’applicazione."
        }
        Label::InvalidAutoSplitterCatalog => {
            "L’elenco degli auto splitter è incompleto o non valido."
        }
        Label::AutoSplitterCatalogFailed => "Impossibile caricare l’elenco degli auto splitter.",
        Label::AutoSplitter => "Auto splitter",
        Label::AutoSplitterMenu => "Auto splitter…",
        Label::Apply => "Applica",
        Label::ChooseAutoSplitterTitle => "Scegli l’auto splitter",
        Label::WebAssemblyModules => "Moduli WebAssembly",
        Label::AutoSplitterPathPlaceholder => "Lascia vuoto per disattivare o scegli un file .wasm",
        Label::AutoSplitterDefaultPlaceholder => {
            "Lascia vuoto per usare il valore predefinito dell’auto splitter"
        }
        Label::ExpandSection => "Espandi",
        Label::CollapseSection => "Comprimi",
        Label::EnableAll => "Attiva tutto",
        Label::DisableAll => "Disattiva tutto",
        Label::ResetToDefaults => "Ripristina valori predefiniti",
        Label::ApplySplitsFailedTitle => "Impossibile applicare gli split",
        Label::AutoSplitterFailedTitle => "Errore dell’auto splitter",
        Label::LoadConfiguredAutoSplitterFailed => {
            "Impossibile caricare l’auto splitter configurato negli split attuali."
        }
        Label::LoadSelectedAutoSplitterFailed => {
            "Impossibile caricare l’auto splitter selezionato."
        }
        Label::UnloadAutoSplitterFailed => "Impossibile scaricare l’auto splitter attuale.",
        Label::EmptySplitsError => "Gli split non contengono alcun segmento.",
        Label::SelectOption => "Seleziona un’opzione",
        Label::FileTypePattern => "File {type}",
        Label::AudioFiles => "File audio",
        Label::VideoFiles => "File video",
        Label::TextFiles => "File di testo",
        Label::FontFiles => "File di caratteri",
        Label::Files => "File",
        Label::CreateGroup => "Crea gruppo",
        Label::RemoveGroup => "Rimuovi gruppo",
        Label::SubsplitDisplayModeFlat => "Elenco piatto",
        Label::SubsplitDisplayModeCurrentGroupExpanded => "Gruppo attuale espanso",
        Label::SubsplitDisplayModeAllGroupsExpanded => "Tutti i gruppi espansi",

        Label::Yes => "Sì",
        Label::No => "No",
        Label::Ok => "OK",
        Label::Undo => "Annulla",
        Label::Redo => "Ripeti",
        Label::Cut => "Taglia",
        Label::OpenLink => "Apri link",
        Label::CopyLinkAddress => "Copia indirizzo del link",
        Label::Copy => "Copia",
        Label::Paste => "Incolla",
        Label::Delete => "Elimina",
        Label::SelectAll => "Seleziona tutto",
        Label::Back => "Indietro",
        Label::Forward => "Avanti",
        Label::HistoryEmpty => "La cronologia di navigazione è vuota.",
        Label::HistoryBack => "Puoi tornare indietro.",
        Label::HistoryForward => "Puoi andare avanti.",
        Label::HistoryBoth => "Puoi tornare indietro o andare avanti.",
        Label::Cancel => "Annulla",
        Label::Settings => "Impostazioni",
        Label::Language => "Lingua",
        Label::LanguageDescription => "Imposta la lingua utilizzata nell’applicazione.",
        Label::Theme => "Tema",
        Label::ThemeDescription => "Imposta se l’applicazione usa il tema chiaro o scuro.",
        Label::ThemeLightMode => "Modalità chiara",
        Label::ThemeDarkMode => "Modalità scura",
        Label::AlwaysOnTop => "Sempre in primo piano",
        Label::AlwaysOnTopDescription => "Mantiene la finestra sempre sopra le altre finestre.",
        Label::SaveOnReset => "Salva alla reimpostazione",
        Label::SaveOnResetDescription => {
            "Determina se salvare automaticamente gli split quando si reimposta il timer."
        }
        Label::HardwareAcceleration => "Usa accelerazione hardware",
        Label::HardwareAccelerationDescription => {
            "Usa la GPU per il rendering. Disattiva questa opzione per ridurre l’uso della memoria o risolvere problemi grafici."
        }
        Label::RestartQuestionTitle => "Riavviare LiveSplit One adesso?",
        Label::RestartQuestionDescription => {
            "La modifica all’accelerazione hardware avrà effetto al prossimo avvio di LiveSplit One."
        }
        Label::RestartNow => "Riavvia adesso",
        Label::Later => "Più tardi",
        Label::RestartFailed => "Impossibile riavviare LiveSplit One. Riapri l’applicazione.",
        Label::GeneralHeading => "Generale",
        Label::HotkeysHeading => "Tasti rapidi",
        Label::InvalidHotkeyTitle => "Tasto rapido non valido",
        Label::InvalidHotkeyDescription => {
            "Non è stato possibile analizzare uno o più tasti rapidi."
        }
        Label::EnableGlobalHotkeys => "Abilita tasti rapidi globali…",
        Label::HotkeyInputMonitoringRequired => {
            "Consenti il monitoraggio della tastiera nelle impostazioni di sistema di macOS per abilitare i tasti rapidi globali. Puoi comunque usare i comandi del timer."
        }
        Label::HotkeyAccessibilityRequired => {
            "Consenti l’accesso alle funzioni di accessibilità nelle impostazioni di sistema di macOS per abilitare i tasti rapidi globali. Puoi comunque usare i comandi del timer."
        }
        Label::HotkeyPermissionRetryHelp => {
            "I tasti rapidi globali non sono disponibili. Usa il pulsante qui sotto per concedere l’accesso o riprovare. Le altre impostazioni possono comunque essere salvate."
        }
        Label::HotkeysUnavailableTitle => "Tasti rapidi globali non disponibili",
        Label::HotkeysUnavailableDescription => {
            "I tasti rapidi globali non sono disponibili. Puoi comunque usare i comandi del timer."
        }
        Label::ApplyHotkeysFailedTitle => "Applicazione dei tasti rapidi non riuscita",
        Label::SaveSettingsFailedTitle => "Impossibile salvare le impostazioni",
        Label::SaveSettingsFailedDescription => {
            "Le modifiche sono attive per questa sessione, ma non sono state salvate. Risolvi il problema riportato di seguito e riprova."
        }
        Label::LoadSettingsFailedTitle => "Impossibile caricare le impostazioni",
        Label::LoadSettingsFailedDescription => {
            "Il timer usa le impostazioni predefinite per questa sessione. Il file delle impostazioni originale è stato conservato e non verrà sovrascritto."
        }
        Label::SettingsRecoveryRequired => {
            "Ripara o sposta il file delle impostazioni indicato di seguito, poi riavvia l’applicazione prima di salvare le preferenze."
        }
        Label::MainWindowTitle => "LiveSplit One",
        Label::TimerMenu => "Menu del timer",
        Label::About => "Informazioni",
        Label::AboutVersionPrefix => "Versione:",
        Label::AboutDescription => {
            "LiveSplit One è una versione multipiattaforma di LiveSplit, il timer elegante e altamente personalizzabile per speedrunner."
        }
        Label::OpenBrowserFailedTitle => "Impossibile aprire il browser",
        Label::AboutViewSource => "Visualizza il codice sorgente su GitHub",
        Label::AboutRecentChanges => "Modifiche recenti",
        Label::AboutContributors => "Collaboratori",
        Label::SettingsWindowTitle => "Impostazioni",
        Label::LayoutEditorTitle => "Editor layout",
        Label::SplitsEditorTitle => "Editor degli split",
        Label::RunDetails => "Dettagli della run",
        Label::RegionLandmarkType => "regione",
        Label::EditorActions => "Azioni dell’editor",
        Label::EditWhileRunningError => {
            "Non puoi modificare gli split mentre il timer è in esecuzione."
        }
        Label::StartTimer => "Avvia timer",
        Label::Split => "Split",
        Label::Pause => "Pausa",
        Label::Resume => "Riprendi",
        Label::UndoSplit => "Annulla split",
        Label::Reset => "Reimposta",
        Label::UndoAllPauses => "Annulla tutte le pause",
        Label::SkipSplit => "Salta split",
        Label::CompareAgainst => "Confronta con",
        Label::RealTime => "Tempo reale",
        Label::GameTime => "Tempo di gioco",
        Label::Variables => "Variabili",
        Label::AddVariable => "Aggiungi variabile",
        Label::NoVariables => "Al momento non ci sono variabili personalizzate per questo gioco.",
        Label::AddVariablePrompt => {
            "Specifica il nome della variabile personalizzata da aggiungere:"
        }
        Label::CustomVariableTooltip => {
            "Variabile personalizzata definita da te. Può essere mostrata con il componente Testo."
        }
        Label::Splits => "Splits",
        Label::Layout => "Layout",
        Label::IgnoreMouseWhileRunning => "Ignora il mouse durante la corsa",
        Label::IgnoreMouseWhileRunningDescription => {
            "La finestra del timer ignora l’input del mouse mentre il timer è in esecuzione."
        }
        Label::Edit => "Modifica…",
        Label::New => "Nuovo",
        Label::Open => "Apri…",
        Label::OpenSubmenu => "Apri",
        Label::FromFile => "Da file…",
        Label::Save => "Salva",
        Label::SaveAs => "Salva come…",
        Label::OpenSplitsTitle => "Apri split",
        Label::OpenLayoutTitle => "Apri layout",
        Label::SaveSplitsTitle => "Salva split",
        Label::SaveLayoutTitle => "Salva layout",
        Label::OpenSplitsFailedTitle => "Impossibile aprire gli split",
        Label::OpenLayoutFailedTitle => "Impossibile aprire il layout",
        Label::FileSavedAsDifferentType => {
            "Il file è appena stato salvato come documento di un altro tipo."
        }
        Label::SaveSplitsFailedTitle => "Impossibile salvare gli split",
        Label::SaveLayoutFailedTitle => "Impossibile salvare il layout",
        Label::UpdateTimesQuestionTitle => "Aggiornare i tempi?",
        Label::UpdateTimesQuestionDescription => {
            "Hai battuto alcuni dei tuoi tempi migliori. Vuoi aggiornarli?"
        }
        Label::SaveSplitsQuestionTitle => "Salvare gli split?",
        Label::SaveSplitsQuestionDescription => {
            "I tuoi split sono stati aggiornati, ma non sono ancora stati salvati. Vuoi salvarli adesso?"
        }
        Label::SaveLayoutQuestionTitle => "Salvare il layout?",
        Label::SaveLayoutQuestionDescription => {
            "Il tuo layout è stato aggiornato, ma non è ancora stato salvato. Vuoi salvarlo adesso?"
        }
        Label::LiveSplitSplits => "Split di LiveSplit",
        Label::LiveSplitLayouts => "Layout di LiveSplit",
        Label::LiveSplitOneLayouts => "Layout di LiveSplit One",
        Label::AllFiles => "Tutti i file",
        Label::Exit => "Esci",
        Label::AddComponent => "Aggiungi componente",
        Label::RemoveComponent => "Rimuovi componente",
        Label::DuplicateComponent => "Duplica componente",
        Label::MoveComponentUp => "Sposta componente su",
        Label::MoveComponentDown => "Sposta componente giù",
        Label::Component => "Componente",
        Label::Title => "Titolo",
        Label::Graph => "Grafico",
        Label::CurrentComparison => "Confronto attuale",
        Label::CustomVariableNoneAvailable => "Nessuna variabile disponibile",
        Label::CustomVariableNoneAvailableTooltip => {
            "Le variabili personalizzate possono essere definite nella scheda Variabili durante la modifica degli split. Ulteriori variabili personalizzate possono essere fornite automaticamente dagli auto splitter."
        }
        Label::Text => "Testo",
        Label::Timer => "Timer",
        Label::DetailedTimer => "Timer dettagliato",
        Label::SegmentTime => "Tempo segmento",
        Label::TotalPlaytime => "Tempo di gioco totale",
        Label::CurrentPace => "Pace attuale",
        Label::Delta => "Delta",
        Label::PbChance => "Probabilità PB",
        Label::PossibleTimeSave => "Tempo risparmiabile",
        Label::PreviousSegment => "Segmento precedente",
        Label::SumOfBest => "Somma dei migliori",
        Label::Row => "Riga",
        Label::Column => "Colonna",
        Label::Carousel => "Carosello",
        Label::BlankSpace => "Spazio vuoto",
        Label::Separator => "Separatore",
        Label::Rename => "Rinomina",
        Label::RenameComparison => "Rinomina confronto",
        Label::CopyComparison => "Copia confronto",
        Label::InsertAbove => "Inserisci sopra",
        Label::InsertBelow => "Inserisci sotto",
        Label::RemoveSegment => "Rimuovi segmento",
        Label::MoveUp => "Sposta su",
        Label::MoveDown => "Sposta giù",
        Label::SetSegmentIcon => "Imposta icona del segmento",
        Label::RemoveSegmentIcon => "Rimuovi icona del segmento",
        Label::SetIcon => "Imposta icona",
        Label::RemoveIcon => "Rimuovi icona",
        Label::ChooseGameIconTitle => "Scegli icona del gioco",
        Label::ChooseSegmentIconTitle => "Scegli icona del segmento",
        Label::NoGameIcon => "Nessuna icona del gioco",
        Label::Current => "Attuale:",
        Label::ComparisonNameInvalidOrExists => "Il nome del confronto non è valido o esiste già.",
        Label::Game => "Gioco",
        Label::Category => "Categoria",
        Label::StartTimerAt => "Avvia timer a",
        Label::Attempts => "Tentativi",
        Label::InvalidTimerOffset => "Inserisci un tempo di partenza, ad esempio -0:05.",
        Label::InvalidAttemptCount => "Inserisci un numero intero compreso tra 0 e 4294967295.",
        Label::EnterInteger => "Inserisci un numero intero.",
        Label::EnterUnsignedInteger => "Inserisci zero o un numero intero positivo.",
        Label::EnterSmallerInteger => "Inserisci un numero intero più piccolo.",
        Label::EnterLargerInteger => "Inserisci un numero intero più grande.",
        Label::InvalidSegmentTime => {
            "Inserisci un tempo maggiore o uguale a zero oppure lascia vuoto il campo."
        }
        Label::NewName => "Nuovo nome",
        Label::ComparisonName => "Nome del confronto",
        Label::NoSettingsAvailable => "Nessuna impostazione disponibile per la selezione attuale.",
        Label::Automatic => "Automatico",
        Label::Auto => "Auto",
        Label::Left => "Sinistra",
        Label::Center => "Centro",
        Label::Style => "Stile",
        Label::Weight => "Peso",
        Label::Stretch => "Allungamento",
        Label::PercentSuffix => "%",
        Label::NotSpecified => "Non specificato",
        Label::CustomColor => "Colore personalizzato",
        Label::DefaultFont => "Carattere predefinito",
        Label::CustomFont => "Carattere personalizzato",
        Label::FontPreview => "Anteprima del carattere",
        Label::FontVariantUnavailable => {
            "Questa famiglia di caratteri non include una variante corrispondente."
        }
        Label::ImagePreview => "Anteprima immagine",
        Label::ImagePreviewUnavailable => "Anteprima immagine non disponibile",
        Label::Brightness => "Luminosità",
        Label::Opacity => "Opacità",
        Label::ColorPink => "Rosa",
        Label::ColorPurple => "Viola",
        Label::ColorDeepPurple => "Viola scuro",
        Label::ColorIndigo => "Indaco",
        Label::ColorLightBlue => "Azzurro",
        Label::ColorCyan => "Ciano",
        Label::ColorTeal => "Verde petrolio",
        Label::ColorLightGreen => "Verde chiaro",
        Label::ColorLime => "Verde lime",
        Label::ColorYellow => "Giallo",
        Label::ColorAmber => "Ambra",
        Label::ColorOrange => "Arancione",
        Label::ColorDeepOrange => "Arancione scuro",
        Label::ColorBrown => "Marrone",
        Label::ColorGrey => "Grigio",
        Label::ColorBlueGrey => "Grigio bluastro",
        Label::ColorBlack => "Nero",
        Label::ColorWhite => "Bianco",
        Label::ColorRed => "Rosso",
        Label::ColorGreen => "Verde",
        Label::ColorBlue => "Blu",
        Label::ColorHue => "Tonalità",
        Label::ColorSaturation => "Saturazione",
        Label::ColorAlpha => "Alfa",
        Label::ColorValue => "Valore",
        Label::ColorHexCode => "Esadecimale",
        Label::InvalidHexColor => {
            "Inserisci tre o sei cifre esadecimali, ad esempio #F80 o #FF8800."
        }
        Label::ColorChannelRange => "Inserisci un numero compreso tra 0 e {max}.",
        Label::ColorCopied => "Colore copiato negli appunti",
        Label::CopyColor => "Copia il colore negli appunti",
        Label::PickScreenColor => "Preleva un colore dallo schermo",
        Label::ColorFormat => "Formato colore",
        Label::Blur => "Sfocatura",
        Label::Normal => "Normale",
        Label::Italic => "Corsivo",
        Label::GradientFill => "Sfumatura",
        Label::RotateClockwise => "Ruota in senso orario",
        Label::RotateCounterclockwise => "Ruota in senso antiorario",
        Label::StartColor => "Colore iniziale",
        Label::EndColor => "Colore finale",
        Label::SwapColors => "Scambia colori",
        Label::Transparent => "Trasparente",
        Label::Plain => "Uniforme",
        Label::Vertical => "Verticale",
        Label::Horizontal => "Orizzontale",
        Label::Alternating => "Alternato",
        Label::Image => "Immagine",
        Label::Seconds => "Secondi",
        Label::Tenths => "Decimi",
        Label::Hundredths => "Centesimi",
        Label::Milliseconds => "Millisecondi",
        Label::Time => "Tempo",
        Label::Variable => "Variabile",
        Label::Empty => "Vuoto",
        Label::ComparisonTime => "Tempo di confronto",
        Label::ComparisonSegmentTime => "Tempo segmento di confronto",
        Label::DontUpdate => "Non aggiornare",
        Label::OnStartingSegment => "All’inizio del segmento",
        Label::Contextual => "Contestuale",
        Label::OnEndingSegment => "Alla fine del segmento",
        Label::FontFamilyPlaceholder => "Famiglia di caratteri",
        Label::ChooseImage => "Scegli immagine…",
        Label::ChangeImage => "Cambia immagine…",
        Label::FailedToOpenImageTitle => "Impossibile aprire l’immagine",
        Label::FileChooserFailedTitle => "Impossibile mostrare il selettore di file",
        Label::FileFormat => "Formato:",
        Label::FileChooserUnavailable => "Impossibile aprire il selettore di file.",
        Label::FileChooserInterrupted => {
            "Il selettore di file si è chiuso senza restituire un file."
        }
        Label::FileChooserNotLocal => "Il file scelto non è memorizzato su questo computer.",
        Label::ChooseBackgroundImageTitle => "Scegli immagine di sfondo",
        Label::SplitTime => "Tempo split",
        Label::BestSegment => "Miglior segmento",
        Label::SegmentName => "Nome segmento",
        Label::GroupName => "Nome gruppo",
        Label::NumberedRow => "Riga {number}",
        Label::Icon => "Icona",
        Label::HotkeyAlreadyInUseDescription => {
            "Quel tasto rapido è già assegnato a un’altra azione."
        }
        Label::MoveComponent => "Sposta componente",
        Label::ApplySettingsControls => "Applica controlli delle impostazioni",
        Label::MainComponents => "Componenti principali",
        Label::PaceAndComparisons => "Pace e confronti",
        Label::SegmentsAndStatistics => "Segmenti e statistiche",
        Label::TextAndLayout => "Testo e layout",
        Label::ComponentTitleDescription => {
            "Mostra nome gioco e categoria, oltre a icona, tentativi e run completate."
        }
        Label::ComponentSplitsDescription => {
            "Componente principale per gli split con icona, nome, delta e tempo; scorrevole."
        }
        Label::ComponentTimerDescription => {
            "Mostra il tempo totale come orologio digitale; colore in base al confronto."
        }
        Label::ComponentDetailedTimerDescription => {
            "Mostra tempo totale e del segmento, più info opzionali."
        }
        Label::ComponentCurrentComparisonDescription => "Mostra il nome del confronto attuale.",
        Label::ComponentCurrentPaceDescription => {
            "Predice il tempo finale in base al confronto scelto."
        }
        Label::ComponentDeltaDescription => {
            "Mostra quanto sei avanti o indietro rispetto al confronto."
        }
        Label::ComponentGraphDescription => {
            "Visualizza vantaggio/svantaggio della run rispetto al confronto."
        }
        Label::ComponentPbChanceDescription => {
            "Mostra la probabilità di battere il PB, dinamica durante la run."
        }
        Label::ComponentSegmentTimeDescription => {
            "Mostra il tempo del segmento per il confronto scelto."
        }
        Label::ComponentPreviousSegmentDescription => {
            "Mostra tempo guadagnato/perso nel segmento precedente e risparmio potenziale."
        }
        Label::ComponentPossibleTimeSaveDescription => {
            "Mostra il tempo risparmiabile nel segmento e totale."
        }
        Label::ComponentSumOfBestDescription => {
            "Mostra il tempo più veloce possibile basato sulla storia."
        }
        Label::ComponentTotalPlaytimeDescription => {
            "Mostra il tempo totale di gioco della categoria."
        }
        Label::ComponentTextDescription => {
            "Mostra testo centrato o sinistra/destra, oppure una variabile personalizzata."
        }
        Label::ComponentBlankSpaceDescription => "Componente vuoto usato come spaziatura.",
        Label::RowDescription => {
            "Una riga di componenti disposti orizzontalmente, che cambia la direzione del layout per i componenti al suo interno."
        }
        Label::ColumnDescription => {
            "Una colonna di componenti disposti verticalmente, che cambia la direzione del layout per i componenti al suo interno."
        }
        Label::ComponentCarouselDescription => {
            "Mostra un componente figlio alla volta e ruota tra di essi. Dà priorità a quelli il cui contenuto è cambiato, altrimenti passa in base a un intervallo."
        }
        Label::ComponentSeparatorDescription => "Rende un separatore tra componenti.",
        Label::ComponentVariableDescription => {
            "Crea un componente testo che mostra il valore della variabile «{name}»."
        }
        Label::RemoveComparison => "Rimuovi confronto",
        Label::IncreaseValue => "Aumenta valore",
        Label::DecreaseValue => "Diminuisci valore",
        Label::ShowSuggestions => "Mostra suggerimenti",
        Label::ClearHotkey => "Rimuovi tasto rapido",
        Label::HotkeyButtonTooltip => {
            "Attiva il pulsante, poi premi e rilascia la combinazione di tasti desiderata. I tasti rapidi globali sono supportati. La registrazione dei pulsanti del gamepad non è ancora implementata."
        }
        Label::Oblique => "Obliquo",
        Label::Thin => "Sottile",
        Label::ExtraLight => "Extra leggero",
        Label::Light => "Leggero",
        Label::SemiLight => "Semi leggero",
        Label::Medium => "Medio",
        Label::SemiBold => "Semi grassetto",
        Label::Bold => "Grassetto",
        Label::ExtraBold => "Extra grassetto",
        Label::Black => "Nero",
        Label::ExtraBlack => "Extra nero",
        Label::UltraCondensed => "Ultra condensato",
        Label::ExtraCondensed => "Extra condensato",
        Label::Condensed => "Condensato",
        Label::SemiCondensed => "Semi condensato",
        Label::SemiExpanded => "Semi espanso",
        Label::Expanded => "Espanso",
        Label::ExtraExpanded => "Extra espanso",
        Label::UltraExpanded => "Ultra espanso",
        Label::DeltaOrSplitTime => "Delta o tempo dello split",
        Label::SegmentDelta => "Delta del segmento",
        Label::SegmentDeltaOrSegmentTime => "Delta del segmento o tempo del segmento",
        Label::DeltaPlain => "Delta uniforme",
        Label::DeltaVertical => "Delta verticale",
        Label::DeltaHorizontal => "Delta orizzontale",
        Label::IconDisplayModeHidden => "Nascosta",
        Label::IconDisplayModeBothRows => "Entrambe le righe",
        Label::IconDisplayModeFirstRow => "Prima riga",
        Label::CopySuffix => " Copia",
        Label::ComparisonsMenu => "Confronti…",
        Label::CleaningMenu => "Pulizia…",
        Label::ClearOnlyHistory => "Cancella solo cronologia",
        Label::ClearOnlyHistoryDescription => {
            "Gli split memorizzano l’intera cronologia di tutte le run, compreso ogni tempo dei segmenti. Queste informazioni vengono usate da vari componenti. Con questa opzione puoi cancellare la cronologia. Il miglior tempo personale, i migliori tempi dei segmenti e i confronti non verranno modificati."
        }
        Label::ClearAllTimes => "Cancella tutti i tempi",
        Label::ClearAllTimesDescription => {
            "Rimuove tutti i tempi dagli split, compresa l’intera cronologia, in modo che gli split siano completamente vuoti, come se fossero appena stati creati."
        }
        Label::CleanSumOfBest => "Pulisci la somma dei migliori",
        Label::CleanSumOfBestDescription => {
            "Permette di rimuovere in modo interattivo i possibili problemi nella cronologia dei segmenti che rendono imprecisa la somma dei migliori segmenti. Se salti uno split, il tempo combinato del segmento allo split successivo potrebbe essere più veloce della somma dei migliori segmenti singoli. Questa funzione segnala tutti questi casi e ti permette di eliminarli singolarmente se qualcuno sembra errato."
        }
        Label::AddComparison => "Aggiungi confronto",
        Label::AddComparisonDescription => {
            "Aggiunge un nuovo confronto personalizzato in cui puoi salvare i tempi che vuoi."
        }
        Label::ImportComparison => "Importa confronto",
        Label::ImportComparisonDescription => {
            "Importa come confronto il miglior tempo personale di un file di split da te fornito."
        }
        Label::GenerateGoalComparison => "Genera confronto obiettivo",
        Label::GenerateGoalComparisonDescription => {
            "Genera un confronto obiettivo personalizzato in base a un tempo obiettivo che puoi specificare. I tempi del confronto vengono distribuiti automaticamente in base alla cronologia dei segmenti, in modo da rappresentare approssimativamente i tempi degli split per il tempo obiettivo. Poiché viene calcolato dalla cronologia dei segmenti, il tempo obiettivo è limitato all’intervallo tra la somma dei migliori segmenti e la somma dei peggiori segmenti. Il confronto viene generato solo per il metodo di cronometraggio selezionato. I tempi di confronto dell’altro metodo non vengono modificati, quindi puoi generarlo di nuovo con l’altro metodo per ottenere i tempi di confronto per entrambi i metodi di cronometraggio."
        }
        Label::CopyComparisonDescription => {
            "Copia un confronto esistente, compreso il miglior tempo personale o qualsiasi altro confronto fornito automaticamente, come nuovo confronto personalizzato. Ad esempio, puoi usarlo per conservare l’ultima run come confronto per tutto il tempo che vuoi."
        }
        Label::AddComparisonPrompt => "Specifica il nome del confronto da aggiungere:",
        Label::ComparisonAddError => {
            "Impossibile aggiungere il confronto. Il nome potrebbe essere duplicato o riservato."
        }
        Label::ImportComparisonPrompt => "Specifica il nome del confronto da importare:",
        Label::GenerateGoalComparisonPrompt => "Specifica il tempo che vuoi raggiungere:",
        Label::GenerateGoalComparisonError => {
            "Impossibile generare il confronto obiettivo. Specifica un tempo valido."
        }
        Label::CopyComparisonPrompt => "Seleziona il confronto da copiare:",
        Label::CopyComparisonError => {
            "Impossibile copiare il confronto. Il confronto potrebbe non esistere."
        }
        Label::NothingToCleanUp => "Non c’è nulla da pulire.",
        Label::CleanPrompt => "Pulire?",
        Label::Add => "Aggiungi",
        Label::Import => "Importa",
        Label::Generate => "Genera",
        Label::CopyAction => "Copia",
    }
}

/// Format a UTC changelog date with the month in its full date context.
pub fn long_date(year: i32, month: u8, day: u8) -> String {
    let month = [
        "gennaio",
        "febbraio",
        "marzo",
        "aprile",
        "maggio",
        "giugno",
        "luglio",
        "agosto",
        "settembre",
        "ottobre",
        "novembre",
        "dicembre",
    ][usize::from(month - 1)];
    format!("{day} {month} {year}")
}
