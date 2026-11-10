//! French labels for application-owned UI text.
//! Locale selection and user-provided content stay with callers.

use crate::localization::Label;

pub const fn resolve(label: Label) -> &'static str {
    match label {
        Label::Rules => "Règles",
        Label::RulesTimedWithoutLoads => {
            "Les runs de ce jeu sont chronométrées sans les temps de chargement."
        }
        Label::RulesTimedWithGameTime => "Les runs de ce jeu sont chronométrées avec le Game Time.",
        Label::RulesRequireVideo => "Les runs de ce jeu exigent une preuve vidéo.",
        Label::RulesTimedWithoutLoadsVideo => {
            "Les runs de ce jeu sont chronométrées sans les temps de chargement et exigent une preuve vidéo."
        }
        Label::RulesTimedWithGameTimeVideo => {
            "Les runs de ce jeu sont chronométrées avec le Game Time et exigent une preuve vidéo."
        }
        Label::LoadingSpeedrunCatalogue => "Chargement des jeux de Speedrun.com…",
        Label::LoadingSpeedrunGame => "Chargement des détails du jeu depuis Speedrun.com…",
        Label::SpeedrunComLoadError => "Impossible de charger les données de Speedrun.com.",
        Label::SpeedrunComLoadErrorRetry => {
            "Impossible de charger les données de Speedrun.com. Cliquez pour réessayer."
        }
        Label::RetrySpeedrunCom => "Réessayer",
        Label::ChooseSpeedrunGame => "Sélectionnez un jeu pour afficher ses règles.",
        Label::SpeedrunGameNotFound => "Ce jeu est introuvable sur Speedrun.com.",
        Label::NoSpeedrunRules => "Aucune règle n’est disponible pour cette catégorie.",
        Label::LoadingRuleImages => "Chargement des images des règles…",
        Label::RuleImagesError => "Certaines images des règles n’ont pas pu être chargées.",
        Label::OpenRulesLinkError => "Impossible d’ouvrir le lien.",
        Label::SpeedrunComIntegration => "Intégration Speedrun.com",
        Label::Region => "Région",
        Label::RegionDescription => "La région du jeu joué.",
        Label::Platform => "Plateforme",
        Label::PlatformDescription => "La plateforme sur laquelle le jeu est joué.",
        Label::UsesEmulator => "Utilise un émulateur",
        Label::UsesEmulatorDescription => "Indique si un émulateur est utilisé.",
        Label::SpeedrunComVariableTooltip => "Variable speedrun.com spécifique au jeu.",
        Label::SpeedrunComIntegrationDescription => {
            "Interroge les noms des jeux, catégories, variables, plateformes, régions et règles depuis speedrun.com."
        }

        Label::MenuFile => "Fichier",
        Label::MenuCloseWindow => "Fermer la fenêtre",
        Label::MenuEdit => "Édition",
        Label::MenuWindow => "Fenêtre",
        Label::MenuAbout => "À propos de {app}",
        Label::MenuSettings => "Paramètres…",
        Label::MenuQuit => "Quitter {app}",
        Label::MenuHide => "Masquer {app}",
        Label::MenuHideOthers => "Masquer les autres",
        Label::MenuShowAll => "Tout afficher",
        Label::MenuServices => "Services",
        Label::MenuMinimize => "Placer dans le Dock",
        Label::MenuZoom => "Réduire/agrandir",
        Label::MenuBringAllToFront => "Tout ramener au premier plan",

        Label::TheRunGgUploadKeyDescription => {
            "Votre clé d’envoi permet à LiveSplit One d’envoyer les données de vos runs vers votre compte therun.gg. Utilisez le lien à côté de ce champ pour obtenir votre clé."
        }
        Label::TheRunGgUploadKey => "Clé d’envoi",
        Label::ShowText => "Afficher le texte",
        Label::HideText => "Masquer le texte",
        Label::TheRunGgIntegration => "Intégration TheRun.gg",
        Label::TheRunGgIntegrationDescription => {
            "S’intègre à therun.gg pour le suivi en direct des runs et l’envoi automatique des statistiques. Vous avez besoin d’une clé d’envoi therun.gg pour utiliser cette fonctionnalité."
        }
        Label::TheRunGgLiveTracking => "Suivi en direct",
        Label::TheRunGgLiveTrackingDescription => {
            "Lorsqu’il est activé, les données de split en direct sont envoyées à therun.gg après chaque action de split, ce qui permet un suivi en direct sur le site."
        }
        Label::TheRunGgStatsUploading => "Envoi des statistiques",
        Label::TheRunGgStatsUploadingDescription => {
            "Lorsqu’il est activé, le fichier de splits est envoyé à therun.gg après chaque réinitialisation ou run terminée, ce qui synchronise automatiquement vos runs avec le site."
        }
        Label::TheRunGgSetup => "Obtenir une clé d’envoi",
        Label::TheRunGgSetupFailed => "Impossible d’ouvrir la page de configuration de therun.gg.",
        Label::ActivateAutoSplitter => "Activer",
        Label::DeactivateAutoSplitter => "Désactiver",
        Label::AutoSplitterWebsite => "Site web",
        Label::UseLocalAutoSplitter => "Utiliser un auto splitter local",
        Label::LocalAutoSplitterDescription => {
            "Choisissez votre propre fichier WebAssembly. Les fichiers locaux ne sont jamais mis à jour automatiquement."
        }
        Label::AutoSplitterUsingCached => {
            "La mise à jour a échoué. L’auto splitter déjà installé est utilisé."
        }
        Label::AutoSplitterWebsiteFailed => "Impossible d’ouvrir le site web de l’auto splitter.",
        Label::NoCompatibleAutoSplitters => {
            "Aucun auto splitter compatible n’est disponible pour ce jeu."
        }
        Label::LoadAutoSplitterCatalog => "Réessayer",
        Label::LoadingAutoSplitterCatalog => "Recherche d’un auto splitter…",
        Label::InstallingAutoSplitter => "Activation de l’auto splitter…",
        Label::InvalidAutoSplitterDownload => {
            "Le fichier téléchargé n’est pas un module WebAssembly."
        }
        Label::AutoSplitterDataDirectoryUnavailable => {
            "Le dossier des données de l’application est introuvable."
        }
        Label::InvalidAutoSplitterCatalog => {
            "La liste des auto splitters est incomplète ou invalide."
        }
        Label::AutoSplitterCatalogFailed => "Impossible de charger la liste des auto splitters.",
        Label::AutoSplitter => "Découpage automatique",
        Label::ChooseAutoSplitterTitle => "Choisir un module de découpage automatique",
        Label::WebAssemblyModules => "Modules WebAssembly",
        Label::AutoSplitterPathPlaceholder => {
            "Laissez vide pour désactiver ou choisissez un fichier .wasm"
        }
        Label::AutoSplitterDefaultPlaceholder => {
            "Laissez vide pour utiliser la valeur par défaut du module"
        }
        Label::ResetToDefaults => "Rétablir les valeurs par défaut",
        Label::ApplySplitsFailedTitle => "Échec de l’application des segments",
        Label::AutoSplitterFailedTitle => "Échec du découpage automatique",
        Label::LoadConfiguredAutoSplitterFailed => {
            "Impossible de charger le module de découpage automatique configuré dans les segments actuels."
        }
        Label::LoadSelectedAutoSplitterFailed => {
            "Impossible de charger le module de découpage automatique sélectionné."
        }
        Label::UnloadAutoSplitterFailed => {
            "Impossible de décharger le module de découpage automatique actuel."
        }
        Label::EmptySplitsError => "Aucun segment n’est présent.",
        Label::SelectOption => "Choisissez une option",
        Label::FileTypePattern => "Fichiers {type}",
        Label::AudioFiles => "Fichiers audio",
        Label::VideoFiles => "Fichiers vidéo",
        Label::TextFiles => "Fichiers texte",
        Label::FontFiles => "Fichiers de polices",
        Label::Files => "Fichiers",
        Label::CreateGroup => "Créer un groupe",
        Label::RemoveGroup => "Supprimer le groupe",
        Label::SubsplitDisplayModeFlat => "À plat",
        Label::SubsplitDisplayModeCurrentGroupExpanded => "Groupe actuel déplié",
        Label::SubsplitDisplayModeAllGroupsExpanded => "Tous les groupes dépliés",

        Label::Yes => "Oui",
        Label::No => "Non",
        Label::Ok => "OK",
        Label::Cancel => "Annuler",
        Label::Undo => "Annuler",
        Label::Redo => "Rétablir",
        Label::Cut => "Couper",
        Label::Copy => "Copier",
        Label::Paste => "Coller",
        Label::Delete => "Supprimer",
        Label::SelectAll => "Tout sélectionner",
        Label::Settings => "Paramètres",
        Label::Language => "Langue",
        Label::LanguageDescription => "Définit la langue utilisée dans l'application.",
        Label::Theme => "Thème",
        Label::ThemeDescription => "Définit si l'application utilise le thème clair ou sombre.",
        Label::ThemeLightMode => "Mode clair",
        Label::ThemeDarkMode => "Mode sombre",
        Label::AlwaysOnTop => "Toujours au premier plan",
        Label::AlwaysOnTopDescription => "Garde la fenêtre au-dessus des autres fenêtres.",
        Label::SaveOnReset => "Enregistrer lors de la réinitialisation",
        Label::SaveOnResetDescription => {
            "Détermine s’il faut enregistrer automatiquement les splits lors de la réinitialisation du minuteur."
        }
        Label::HardwareAcceleration => "Utiliser l’accélération matérielle",
        Label::HardwareAccelerationDescription => {
            "Utilise le GPU pour le rendu. Désactivez cette option pour réduire l’utilisation de la mémoire ou résoudre des problèmes graphiques."
        }
        Label::RestartRequired => "Redémarrage nécessaire",
        Label::GeneralHeading => "Général",
        Label::HotkeysHeading => "Raccourcis",
        Label::InvalidHotkeyTitle => "Raccourci invalide",
        Label::InvalidHotkeyDescription => "Un ou plusieurs raccourcis n’ont pas pu être analysés.",
        Label::EnableGlobalHotkeys => "Activer les raccourcis clavier globaux...",
        Label::HotkeyInputMonitoringRequired => {
            "Autorisez la surveillance du clavier dans les réglages système de macOS pour activer les raccourcis clavier globaux. Vous pouvez toujours utiliser les commandes du chronomètre."
        }
        Label::HotkeyAccessibilityRequired => {
            "Autorisez l’accès aux fonctions d’accessibilité dans les réglages système de macOS pour activer les raccourcis clavier globaux. Vous pouvez toujours utiliser les commandes du chronomètre."
        }
        Label::HotkeyPermissionRetryHelp => {
            "Les raccourcis clavier globaux sont indisponibles. Utilisez le bouton ci-dessous pour autoriser l’accès ou réessayer. Les autres réglages peuvent toujours être enregistrés."
        }
        Label::HotkeysUnavailableTitle => "Raccourcis clavier globaux indisponibles",
        Label::HotkeysUnavailableDescription => {
            "Les raccourcis clavier globaux sont indisponibles. Vous pouvez toujours utiliser les commandes du chronomètre."
        }
        Label::ApplyHotkeysFailedTitle => "Échec de l’application des raccourcis",
        Label::SaveSettingsFailedTitle => "Impossible d’enregistrer les paramètres",
        Label::SaveSettingsFailedDescription => {
            "Vos modifications sont actives pour cette session, mais n’ont pas pu être enregistrées. Corrigez le problème ci-dessous et réessayez."
        }
        Label::LoadSettingsFailedTitle => "Impossible de charger les paramètres",
        Label::LoadSettingsFailedDescription => {
            "Le chronomètre utilise les paramètres par défaut pour cette session. Le fichier de paramètres d’origine a été conservé et ne sera pas écrasé."
        }
        Label::SettingsRecoveryRequired => {
            "Réparez ou déplacez le fichier de paramètres ci-dessous, puis redémarrez l’application avant d’enregistrer vos préférences."
        }
        Label::MainWindowTitle => "LiveSplit One",
        Label::About => "À propos",
        Label::AboutVersionPrefix => "Version :",
        Label::AboutDescription => {
            "LiveSplit One est une version multiplateforme de LiveSplit, le minuteur élégant et hautement personnalisable pour les speedrunners."
        }
        Label::OpenBrowserFailedTitle => "Impossible d’ouvrir le navigateur",
        Label::AboutViewSource => "Voir le code source sur GitHub",
        Label::SettingsWindowTitle => "Paramètres",
        Label::LayoutEditorTitle => "Éditeur de layout",
        Label::SplitsEditorTitle => "Éditeur de splits",
        Label::EditWhileRunningError => {
            "Vous ne pouvez pas modifier vos splits pendant que le minuteur fonctionne."
        }
        Label::StartTimer => "Démarrer le timer",
        Label::Split => "Split",
        Label::Pause => "Pause",
        Label::Resume => "Reprendre",
        Label::UndoSplit => "Annuler le split",
        Label::Reset => "Réinitialiser",
        Label::UndoAllPauses => "Annuler toutes les pauses",
        Label::SkipSplit => "Passer le split",
        Label::CompareAgainst => "Comparer à",
        Label::RealTime => "Temps réel",
        Label::GameTime => "Temps de jeu",
        Label::Variables => "Variables",
        Label::AddVariable => "Ajouter une variable",
        Label::NoVariables => "Il n’y a actuellement aucune variable personnalisée pour ce jeu.",
        Label::AddVariablePrompt => "Indiquez le nom de la variable personnalisée à ajouter :",
        Label::CustomVariableTooltip => {
            "Variable personnalisée que vous avez définie. Peut être affichée avec le composant texte."
        }
        Label::Splits => "Splits",
        Label::Layout => "Disposition",
        Label::Edit => "Modifier...",
        Label::New => "Nouveau",
        Label::Open => "Ouvrir...",
        Label::Save => "Enregistrer",
        Label::SaveAs => "Enregistrer sous...",
        Label::OpenSplitsTitle => "Ouvrir les splits",
        Label::OpenLayoutTitle => "Ouvrir Disposition",
        Label::SaveSplitsTitle => "Enregistrer Splits",
        Label::SaveLayoutTitle => "Enregistrer Disposition",
        Label::OpenSplitsFailedTitle => "Impossible d’ouvrir Splits",
        Label::OpenLayoutFailedTitle => "Impossible d’ouvrir Disposition",
        Label::SaveSplitsFailedTitle => "Impossible d’enregistrer Splits",
        Label::SaveLayoutFailedTitle => "Impossible d’enregistrer Disposition",
        Label::UpdateTimesQuestionTitle => "Mettre à jour les temps ?",
        Label::UpdateTimesQuestionDescription => {
            "Vous avez battu certains de vos meilleurs temps. Voulez-vous les mettre à jour ?"
        }
        Label::SaveSplitsQuestionTitle => "Enregistrer les splits ?",
        Label::SaveSplitsQuestionDescription => {
            "Vos splits ont été mis à jour, mais ne sont pas encore enregistrés. Voulez-vous les enregistrer maintenant ?"
        }
        Label::SaveLayoutQuestionTitle => "Enregistrer la disposition ?",
        Label::SaveLayoutQuestionDescription => {
            "Votre disposition a été mise à jour, mais n’est pas encore enregistrée. Voulez-vous l’enregistrer maintenant ?"
        }
        Label::LiveSplitSplits => "LiveSplit Splits",
        Label::LiveSplitLayouts => "LiveSplit Disposition",
        Label::LiveSplitOneLayouts => "LiveSplit One Disposition",
        Label::AllFiles => "Tous les fichiers",
        Label::Exit => "Quitter",
        Label::AddComponent => "Ajouter un composant",
        Label::RemoveComponent => "Supprimer le composant",
        Label::DuplicateComponent => "Dupliquer le composant",
        Label::MoveComponentUp => "Monter le composant",
        Label::MoveComponentDown => "Descendre le composant",
        Label::Component => "Composant",
        Label::Title => "Titre",
        Label::Graph => "Graphique",
        Label::CurrentComparison => "Comparaison actuelle",
        Label::CustomVariableNoneAvailable => "Aucune variable disponible",
        Label::CustomVariableNoneAvailableTooltip => {
            "Les variables personnalisées peuvent être définies dans l’onglet Variables lors de l’édition des splits. Des variables personnalisées supplémentaires peuvent être fournies automatiquement par les auto splitters."
        }
        Label::Text => "Texte",
        Label::Timer => "Timer",
        Label::DetailedTimer => "Timer détaillé",
        Label::SegmentTime => "Temps du segment",
        Label::TotalPlaytime => "Temps de jeu total",
        Label::CurrentPace => "Rythme actuel",
        Label::Delta => "Delta",
        Label::PbChance => "Chance de PB",
        Label::PossibleTimeSave => "Gain de temps possible",
        Label::PreviousSegment => "Segment précédent",
        Label::SumOfBest => "Somme des meilleurs",
        Label::Row => "Ligne",
        Label::Column => "Colonne",
        Label::Carousel => "Carrousel",
        Label::BlankSpace => "Espace vide",
        Label::Separator => "Séparateur",
        Label::Rename => "Renommer",
        Label::RenameComparison => "Renommer la comparaison",
        Label::CopyComparison => "Copier la comparaison",
        Label::InsertAbove => "Insérer au‑dessus",
        Label::InsertBelow => "Insérer au‑dessous",
        Label::RemoveSegment => "Supprimer le segment",
        Label::MoveUp => "Monter",
        Label::MoveDown => "Descendre",
        Label::SetSegmentIcon => "Définir l’icône",
        Label::RemoveSegmentIcon => "Retirer l’icône",
        Label::SetIcon => "Définir l’icône",
        Label::RemoveIcon => "Retirer l’icône",
        Label::ChooseGameIconTitle => "Choisir l’icône du jeu",
        Label::ChooseSegmentIconTitle => "Choisir l’icône du segment",
        Label::NoGameIcon => "Le jeu n’a pas d’icône.",
        Label::Current => "Actuel :",
        Label::ComparisonNameInvalidOrExists => {
            "Le nom de la comparaison est invalide ou existe déjà."
        }
        Label::Game => "Jeu",
        Label::GameName => "Nom du jeu",
        Label::Category => "Catégorie",
        Label::CategoryName => "Nom de la catégorie",
        Label::StartTimerAt => "Démarrer le timer à",
        Label::Attempts => "Tentatives",
        Label::NewName => "Nouveau nom",
        Label::ComparisonName => "Nom de la comparaison",
        Label::NoSettingsAvailable => "Aucun paramètre disponible pour la sélection actuelle.",
        Label::Automatic => "Automatique",
        Label::Auto => "Auto",
        Label::Left => "Gauche",
        Label::Center => "Centre",
        Label::Style => "Style",
        Label::Weight => "Graisse",
        Label::Stretch => "Étirement",
        Label::Brightness => "Luminosité",
        Label::Opacity => "Opacité",
        Label::Blur => "Flou",
        Label::Normal => "Normal",
        Label::Italic => "Italique",
        Label::Transparent => "Transparent",
        Label::Plain => "Uni",
        Label::Vertical => "Vertical",
        Label::Horizontal => "Horizontal",
        Label::Alternating => "Alterné",
        Label::Image => "Image",
        Label::Seconds => "Secondes",
        Label::Tenths => "Dixièmes",
        Label::Hundredths => "Centièmes",
        Label::Milliseconds => "Millisecondes",
        Label::Time => "Temps",
        Label::Variable => "Variable",
        Label::Empty => "Vide",
        Label::ComparisonTime => "Temps de comparaison",
        Label::ComparisonSegmentTime => "Temps du segment de comparaison",
        Label::DontUpdate => "Ne pas mettre à jour",
        Label::OnStartingSegment => "Au début du segment",
        Label::Contextual => "Contextuel",
        Label::OnEndingSegment => "À la fin du segment",
        Label::FontFamilyPlaceholder => "Famille de polices",
        Label::ChooseImage => "Choisir l’image...",
        Label::ChangeImage => "Changer l’image...",
        Label::FailedToOpenImageTitle => "Impossible d’ouvrir l’image",
        Label::ChooseBackgroundImageTitle => "Choisir l’image d’arrière-plan",
        Label::SplitTime => "Temps du split",
        Label::BestSegment => "Meilleur segment",
        Label::SegmentName => "Nom du segment",
        Label::Icon => "Icône",
        Label::HotkeyAlreadyInUseDescription => {
            "Ce raccourci est déjà attribué à une autre action."
        }
        Label::MoveComponent => "Déplacer le composant",
        Label::ApplySettingsControls => "Appliquer les commandes de paramètres",
        Label::Primary => "Principal",
        Label::Timers => "Timers",
        Label::TimeAnalysis => "Analyse du temps",
        Label::LayoutStructure => "Structure de la disposition",
        Label::RemoveComparison => "Supprimer la comparaison",
        Label::IncreaseValue => "Augmenter la valeur",
        Label::DecreaseValue => "Diminuer la valeur",
        Label::ShowSuggestions => "Afficher les suggestions",
        Label::ClearHotkey => "Effacer le raccourci",
        Label::HotkeyButtonTooltip => {
            "Cliquez pour enregistrer un raccourci. Les raccourcis globaux sont pris en charge. L'enregistrement des boutons de manette n'est pas encore implémenté."
        }
        Label::Oblique => "Oblique",
        Label::Thin => "Fin",
        Label::ExtraLight => "Extra léger",
        Label::Light => "Léger",
        Label::SemiLight => "Semi-léger",
        Label::Medium => "Moyen",
        Label::SemiBold => "Semi-gras",
        Label::Bold => "Gras",
        Label::ExtraBold => "Extra-gras",
        Label::Black => "Noir",
        Label::ExtraBlack => "Extra-noir",
        Label::UltraCondensed => "Ultra condensé",
        Label::ExtraCondensed => "Extra condensé",
        Label::Condensed => "Condensé",
        Label::SemiCondensed => "Semi condensé",
        Label::SemiExpanded => "Semi étendu",
        Label::Expanded => "Étendu",
        Label::ExtraExpanded => "Extra étendu",
        Label::UltraExpanded => "Ultra étendu",
        Label::DeltaOrSplitTime => "Delta ou temps du split",
        Label::SegmentDelta => "Delta du segment",
        Label::SegmentDeltaOrSegmentTime => "Delta du segment ou temps du segment",
        Label::GradientColor => "Couleur du dégradé",
        Label::GradientSecondaryColor => "Couleur secondaire du dégradé",
        Label::ListGradientPrimaryColor => "Couleur principale du dégradé de liste",
        Label::ListGradientSecondaryColor => "Couleur secondaire du dégradé de liste",
        Label::DeltaGradientPrimaryColor => "Couleur principale du dégradé delta",
        Label::DeltaGradientSecondaryColor => "Couleur secondaire du dégradé delta",
        Label::BackgroundPrimaryColor => "Couleur principale de l'arrière-plan",
        Label::BackgroundSecondaryColor => "Couleur secondaire de l'arrière-plan",
        Label::DeltaPlain => "Delta uni",
        Label::DeltaVertical => "Delta vertical",
        Label::DeltaHorizontal => "Delta horizontal",
        Label::IconDisplayModeHidden => "Masquée",
        Label::IconDisplayModeBothRows => "Les deux lignes",
        Label::IconDisplayModeFirstRow => "Première ligne",
        Label::CopySuffix => "Copie",
        Label::ComparisonsMenu => "Comparaisons...",
        Label::CleaningMenu => "Nettoyage…",
        Label::ClearOnlyHistory => "Effacer uniquement l’historique",
        Label::ClearOnlyHistoryDescription => {
            "Les splits stockent tout l’historique des runs, y compris chaque segment. Cette action efface l’historique sans affecter le PB, les meilleurs segments ni les comparaisons."
        }
        Label::ClearAllTimes => "Effacer tous les temps",
        Label::ClearAllTimesDescription => {
            "Supprime tous les temps et l’historique pour réinitialiser complètement les splits."
        }
        Label::CleanSumOfBest => "Nettoyer la somme des meilleurs",
        Label::CleanSumOfBestDescription => {
            "Permet de supprimer des anomalies dans l’historique des segments qui rendent la somme des meilleurs segments inexacte."
        }
        Label::AddComparison => "Ajouter une comparaison",
        Label::AddComparisonDescription => {
            "Ajoute une comparaison personnalisée où vous pouvez stocker des temps."
        }
        Label::ImportComparison => "Importer une comparaison",
        Label::ImportComparisonDescription => {
            "Importe le Personal Best d’un fichier de splits comme comparaison."
        }
        Label::GenerateGoalComparison => "Générer une comparaison d’objectif",
        Label::GenerateGoalComparisonDescription => {
            "Génère une comparaison d’objectif basée sur un temps cible."
        }
        Label::CopyComparisonDescription => {
            "Copie une comparaison existante en nouvelle comparaison personnalisée."
        }
        Label::AddComparisonPrompt => "Indiquez le nom de la comparaison à ajouter :",
        Label::ComparisonAddError => {
            "La comparaison n’a pas pu être ajoutée. Elle est peut-être en double ou réservée."
        }
        Label::ImportComparisonPrompt => "Indiquez le nom de la comparaison à importer :",
        Label::GenerateGoalComparisonPrompt => "Indiquez le temps à atteindre :",
        Label::GenerateGoalComparisonError => {
            "Échec de génération de la comparaison d’objectif. Vérifiez que le temps est valide."
        }
        Label::CopyComparisonPrompt => "Indiquez le nom de la comparaison à copier :",
        Label::CopyComparisonError => {
            "Échec de copie de la comparaison. Elle n’existe peut-être pas."
        }
        Label::NothingToCleanUp => "Il n’y a rien à nettoyer.",
        Label::CleanPrompt => "Nettoyer ?",
        Label::Add => "Ajouter",
        Label::Import => "Importer",
        Label::Generate => "Générer",
        Label::CopyAction => "Copier",
    }
}
