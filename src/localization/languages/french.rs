//! French labels for application-owned UI text.
//! Locale selection and user-provided content stay with callers.

use crate::localization::Label;

pub const fn resolve(label: Label) -> &'static str {
    match label {
        Label::Rules => "Règles",
        Label::RulesTimedWithoutLoads => {
            "Les runs de ce jeu sont chronométrées sans les temps de chargement."
        }
        Label::RulesTimedWithGameTime => "Les runs de ce jeu sont chronométrées en temps de jeu.",
        Label::RulesRequireVideo => "Les runs de ce jeu exigent une preuve vidéo.",
        Label::RulesTimedWithoutLoadsVideo => {
            "Les runs de ce jeu sont chronométrées sans les temps de chargement et exigent une preuve vidéo."
        }
        Label::RulesTimedWithGameTimeVideo => {
            "Les runs de ce jeu sont chronométrées en temps de jeu et exigent une preuve vidéo."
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
        Label::UsesEmulatorDescription => "Indique si un émulateur est utilisé pour jouer au jeu.",
        Label::SpeedrunComVariableTooltip => "Variable Speedrun.com spécifique au jeu.",
        Label::SpeedrunComIntegrationDescription => {
            "Interroge les noms des jeux, catégories, variables, plateformes, régions et règles depuis Speedrun.com."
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
        Label::TheRunGgIntegration => "Intégration therun.gg",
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
        Label::AutoSplitter => "Auto splitter",
        Label::AutoSplitterMenu => "Auto splitter…",
        Label::Apply => "Appliquer",
        Label::ChooseAutoSplitterTitle => "Choisir un auto splitter",
        Label::WebAssemblyModules => "Modules WebAssembly",
        Label::AutoSplitterPathPlaceholder => {
            "Laissez vide pour désactiver ou choisissez un fichier .wasm"
        }
        Label::AutoSplitterDefaultPlaceholder => {
            "Laissez vide pour utiliser la valeur par défaut de l’auto splitter"
        }
        Label::ExpandSection => "Développer",
        Label::CollapseSection => "Réduire",
        Label::EnableAll => "Tout activer",
        Label::DisableAll => "Tout désactiver",
        Label::ResetToDefaults => "Rétablir les valeurs par défaut",
        Label::ApplySplitsFailedTitle => "Échec de l’application des splits",
        Label::AutoSplitterFailedTitle => "Échec de l’auto splitter",
        Label::LoadConfiguredAutoSplitterFailed => {
            "Impossible de charger l’auto splitter configuré dans les splits actuels."
        }
        Label::LoadSelectedAutoSplitterFailed => {
            "Impossible de charger l’auto splitter sélectionné."
        }
        Label::UnloadAutoSplitterFailed => "Impossible de décharger l’auto splitter actuel.",
        Label::EmptySplitsError => "Les splits ne contiennent aucun segment.",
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
        Label::Back => "Précédent",
        Label::Forward => "Suivant",
        Label::HistoryEmpty => "Aucun historique de navigation.",
        Label::HistoryBack => "Vous pouvez revenir en arrière.",
        Label::HistoryForward => "Vous pouvez avancer.",
        Label::HistoryBoth => "Vous pouvez revenir en arrière ou avancer.",
        Label::Cancel => "Annuler",
        Label::Undo => "Annuler",
        Label::Redo => "Rétablir",
        Label::Cut => "Couper",
        Label::OpenLink => "Ouvrir le lien",
        Label::CopyLinkAddress => "Copier l’adresse du lien",
        Label::Copy => "Copier",
        Label::Paste => "Coller",
        Label::Delete => "Supprimer",
        Label::SelectAll => "Tout sélectionner",
        Label::Settings => "Paramètres",
        Label::Language => "Langue",
        Label::LanguageDescription => "Définit la langue utilisée dans l’application.",
        Label::Theme => "Thème",
        Label::ThemeDescription => "Définit si l’application utilise le thème clair ou sombre.",
        Label::ThemeLightMode => "Mode clair",
        Label::ThemeDarkMode => "Mode sombre",
        Label::AlwaysOnTop => "Toujours au premier plan",
        Label::AlwaysOnTopDescription => "Garde la fenêtre au-dessus des autres fenêtres.",
        Label::SaveOnReset => "Enregistrer lors de la réinitialisation",
        Label::SaveOnResetDescription => {
            "Détermine s’il faut enregistrer automatiquement les splits lors de la réinitialisation du timer."
        }
        Label::HardwareAcceleration => "Utiliser l’accélération matérielle",
        Label::HardwareAccelerationDescription => {
            "Utilise le GPU pour le rendu. Désactivez cette option pour réduire l’utilisation de la mémoire ou résoudre des problèmes graphiques."
        }
        Label::RestartQuestionTitle => "Redémarrer LiveSplit One maintenant ?",
        Label::RestartQuestionDescription => {
            "La modification de l’accélération matérielle prendra effet au prochain démarrage de LiveSplit One."
        }
        Label::RestartNow => "Redémarrer maintenant",
        Label::Later => "Plus tard",
        Label::RestartFailed => {
            "Impossible de redémarrer LiveSplit One. Veuillez rouvrir l’application."
        }
        Label::GeneralHeading => "Général",
        Label::HotkeysHeading => "Raccourcis",
        Label::InvalidHotkeyTitle => "Raccourci invalide",
        Label::InvalidHotkeyDescription => "Un ou plusieurs raccourcis n’ont pas pu être analysés.",
        Label::EnableGlobalHotkeys => "Activer les raccourcis globaux…",
        Label::HotkeyInputMonitoringRequired => {
            "Autorisez la surveillance du clavier dans les réglages système de macOS pour activer les raccourcis globaux. Vous pouvez toujours utiliser les commandes du timer."
        }
        Label::HotkeyAccessibilityRequired => {
            "Autorisez l’accès aux fonctions d’accessibilité dans les réglages système de macOS pour activer les raccourcis globaux. Vous pouvez toujours utiliser les commandes du timer."
        }
        Label::HotkeyPermissionRetryHelp => {
            "Les raccourcis globaux sont indisponibles. Utilisez le bouton ci-dessous pour autoriser l’accès ou réessayer. Les autres paramètres peuvent toujours être enregistrés."
        }
        Label::HotkeysUnavailableTitle => "Raccourcis globaux indisponibles",
        Label::HotkeysUnavailableDescription => {
            "Les raccourcis globaux sont indisponibles. Vous pouvez toujours utiliser les commandes du timer."
        }
        Label::ApplyHotkeysFailedTitle => "Échec de l’application des raccourcis",
        Label::SaveSettingsFailedTitle => "Impossible d’enregistrer les paramètres",
        Label::SaveSettingsFailedDescription => {
            "Vos modifications sont actives pour cette session, mais n’ont pas pu être enregistrées. Corrigez le problème ci-dessous et réessayez."
        }
        Label::LoadSettingsFailedTitle => "Impossible de charger les paramètres",
        Label::LoadSettingsFailedDescription => {
            "Le timer utilise les paramètres par défaut pour cette session. Le fichier de paramètres d’origine a été conservé et ne sera pas écrasé."
        }
        Label::SettingsRecoveryRequired => {
            "Réparez ou déplacez le fichier de paramètres ci-dessous, puis redémarrez l’application avant d’enregistrer vos préférences."
        }
        Label::MainWindowTitle => "LiveSplit One",
        Label::TimerMenu => "Menu du timer",
        Label::About => "À propos",
        Label::AboutVersionPrefix => "Version\u{a0}:",
        Label::AboutDescription => {
            "LiveSplit One est une version multiplateforme de LiveSplit, le timer élégant et hautement personnalisable pour les speedrunners."
        }
        Label::OpenBrowserFailedTitle => "Impossible d’ouvrir le navigateur",
        Label::AboutViewSource => "Voir le code source sur GitHub",
        Label::AboutRecentChanges => "Changements récents",
        Label::AboutContributors => "Contributeurs",
        Label::SettingsWindowTitle => "Paramètres",
        Label::LayoutEditorTitle => "Éditeur de layout",
        Label::SplitsEditorTitle => "Éditeur de splits",
        Label::RunDetails => "Détails du run",
        Label::RegionLandmarkType => "région",
        Label::EditorActions => "Actions de l’éditeur",
        Label::EditWhileRunningError => {
            "Vous ne pouvez pas modifier vos splits pendant que le timer tourne."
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
        Label::AddVariablePrompt => "Indiquez le nom de la variable personnalisée à ajouter\u{a0}:",
        Label::CustomVariableTooltip => {
            "Variable personnalisée que vous avez définie. Elle peut être affichée avec le composant Texte."
        }
        Label::Splits => "Splits",
        Label::Layout => "Layout",
        Label::IgnoreMouseWhileRunning => "Ignorer la souris pendant la course",
        Label::IgnoreMouseWhileRunningDescription => {
            "La fenêtre du minuteur ignore les entrées de la souris pendant que le minuteur est en cours d’exécution."
        }
        Label::Edit => "Modifier…",
        Label::New => "Nouveau",
        Label::Open => "Ouvrir…",
        Label::OpenSubmenu => "Ouvrir",
        Label::FromFile => "Depuis un fichier…",
        Label::Save => "Enregistrer",
        Label::SaveAs => "Enregistrer sous…",
        Label::OpenSplitsTitle => "Ouvrir des splits",
        Label::OpenLayoutTitle => "Ouvrir un layout",
        Label::SaveSplitsTitle => "Enregistrer les splits",
        Label::SaveLayoutTitle => "Enregistrer le layout",
        Label::OpenSplitsFailedTitle => "Impossible d’ouvrir les splits",
        Label::OpenLayoutFailedTitle => "Impossible d’ouvrir le layout",
        Label::FileSavedAsDifferentType => {
            "Ce fichier vient d’être enregistré sous un autre type de document."
        }
        Label::SaveSplitsFailedTitle => "Impossible d’enregistrer les splits",
        Label::SaveLayoutFailedTitle => "Impossible d’enregistrer le layout",
        Label::UpdateTimesQuestionTitle => "Mettre à jour les temps\u{a0}?",
        Label::UpdateTimesQuestionDescription => {
            "Vous avez battu certains de vos meilleurs temps. Voulez-vous les mettre à jour\u{a0}?"
        }
        Label::SaveSplitsQuestionTitle => "Enregistrer les splits\u{a0}?",
        Label::SaveSplitsQuestionDescription => {
            "Vos splits ont été mis à jour, mais ne sont pas encore enregistrés. Voulez-vous les enregistrer maintenant\u{a0}?"
        }
        Label::SaveLayoutQuestionTitle => "Enregistrer le layout\u{a0}?",
        Label::SaveLayoutQuestionDescription => {
            "Votre layout a été mis à jour, mais n’est pas encore enregistré. Voulez-vous l’enregistrer maintenant\u{a0}?"
        }
        Label::LiveSplitSplits => "Splits LiveSplit",
        Label::LiveSplitLayouts => "Layouts LiveSplit",
        Label::LiveSplitOneLayouts => "Layouts LiveSplit One",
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
        Label::InsertAbove => "Insérer au-dessus",
        Label::InsertBelow => "Insérer au-dessous",
        Label::RemoveSegment => "Supprimer le segment",
        Label::MoveUp => "Monter",
        Label::MoveDown => "Descendre",
        Label::SetSegmentIcon => "Définir l’icône du segment",
        Label::RemoveSegmentIcon => "Retirer l’icône du segment",
        Label::SetIcon => "Définir l’icône",
        Label::RemoveIcon => "Retirer l’icône",
        Label::ChooseGameIconTitle => "Choisir l’icône du jeu",
        Label::ChooseSegmentIconTitle => "Choisir l’icône du segment",
        Label::NoGameIcon => "Aucune icône de jeu",
        Label::Current => "Actuel\u{a0}:",
        Label::ComparisonNameInvalidOrExists => {
            "Le nom de la comparaison est invalide ou existe déjà."
        }
        Label::Game => "Jeu",
        Label::Category => "Catégorie",
        Label::StartTimerAt => "Démarrer le timer à",
        Label::Attempts => "Tentatives",
        Label::InvalidTimerOffset => "Saisissez un temps de départ, par exemple -0:05.",
        Label::InvalidAttemptCount => "Saisissez un nombre entier entre 0 et 4294967295.",
        Label::EnterInteger => "Saisissez un nombre entier.",
        Label::EnterUnsignedInteger => "Saisissez zéro ou un entier positif.",
        Label::EnterSmallerInteger => "Saisissez un nombre entier plus petit.",
        Label::EnterLargerInteger => "Saisissez un nombre entier plus grand.",
        Label::InvalidSegmentTime => {
            "Saisissez un temps supérieur ou égal à zéro, ou laissez le champ vide."
        }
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
        Label::PercentSuffix => "\u{202f}%",
        Label::NotSpecified => "Non spécifiée",
        Label::CustomColor => "Couleur personnalisée",
        Label::DefaultFont => "Police par défaut",
        Label::CustomFont => "Police personnalisée",
        Label::FontPreview => "Aperçu de la police",
        Label::FontVariantUnavailable => "Cette famille de polices ne propose pas cette variante.",
        Label::ImagePreview => "Aperçu de l’image",
        Label::ImagePreviewUnavailable => "Aperçu de l’image indisponible",
        Label::Brightness => "Luminosité",
        Label::Opacity => "Opacité",
        Label::ColorPink => "Rose",
        Label::ColorPurple => "Violet",
        Label::ColorDeepPurple => "Violet foncé",
        Label::ColorIndigo => "Indigo",
        Label::ColorLightBlue => "Bleu clair",
        Label::ColorCyan => "Cyan",
        Label::ColorTeal => "Bleu sarcelle",
        Label::ColorLightGreen => "Vert clair",
        Label::ColorLime => "Vert citron",
        Label::ColorYellow => "Jaune",
        Label::ColorAmber => "Ambre",
        Label::ColorOrange => "Orange",
        Label::ColorDeepOrange => "Orange foncé",
        Label::ColorBrown => "Marron",
        Label::ColorGrey => "Gris",
        Label::ColorBlueGrey => "Bleu-gris",
        Label::ColorBlack => "Noir",
        Label::ColorWhite => "Blanc",
        Label::ColorRed => "Rouge",
        Label::ColorGreen => "Vert",
        Label::ColorBlue => "Bleu",
        Label::ColorHue => "Teinte",
        Label::ColorSaturation => "Saturation",
        Label::ColorAlpha => "Alpha",
        Label::ColorValue => "Valeur",
        Label::ColorHexCode => "Hexadécimal",
        Label::InvalidHexColor => {
            "Saisissez trois ou six chiffres hexadécimaux, par exemple #F80 ou #FF8800."
        }
        Label::ColorChannelRange => "Saisissez un nombre entre 0 et {max}.",
        Label::ColorCopied => "Couleur copiée dans le presse-papiers",
        Label::CopyColor => "Copier la couleur dans le presse-papiers",
        Label::PickScreenColor => "Prélever une couleur à l’écran",
        Label::ColorFormat => "Format de couleur",
        Label::Blur => "Flou",
        Label::Normal => "Normal",
        Label::Italic => "Italique",
        Label::GradientFill => "Dégradé",
        Label::RotateClockwise => "Pivoter dans le sens horaire",
        Label::RotateCounterclockwise => "Pivoter dans le sens antihoraire",
        Label::StartColor => "Couleur de début",
        Label::EndColor => "Couleur de fin",
        Label::SwapColors => "Inverser les couleurs",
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
        Label::ChooseImage => "Choisir l’image…",
        Label::ChangeImage => "Changer l’image…",
        Label::FailedToOpenImageTitle => "Impossible d’ouvrir l’image",
        Label::FileChooserFailedTitle => "Impossible d’afficher le sélecteur de fichiers",
        Label::FileFormat => "Format\u{a0}:",
        Label::FileChooserUnavailable => "Le sélecteur de fichiers n’a pas pu être ouvert.",
        Label::FileChooserInterrupted => {
            "Le sélecteur de fichiers s’est fermé sans renvoyer de fichier."
        }
        Label::FileChooserNotLocal => "Le fichier choisi n’est pas enregistré sur cet ordinateur.",
        Label::ChooseBackgroundImageTitle => "Choisir l’image d’arrière-plan",
        Label::SplitTime => "Temps du split",
        Label::BestSegment => "Meilleur segment",
        Label::SegmentName => "Nom du segment",
        Label::GroupName => "Nom du groupe",
        Label::NumberedRow => "Ligne {number}",
        Label::Icon => "Icône",
        Label::HotkeyAlreadyInUseDescription => {
            "Ce raccourci est déjà attribué à une autre action."
        }
        Label::MoveComponent => "Déplacer le composant",
        Label::ApplySettingsControls => "Appliquer les commandes de paramètres",
        Label::MainComponents => "Composants principaux",
        Label::PaceAndComparisons => "Rythme et comparaisons",
        Label::SegmentsAndStatistics => "Segments et statistiques",
        Label::TextAndLayout => "Texte et layout",
        Label::ComponentTitleDescription => {
            "Affiche le nom du jeu et la catégorie, ainsi que l’icône, les tentatives et les runs terminées."
        }
        Label::ComponentSplitsDescription => {
            "Composant principal des splits avec icône, nom, delta et temps, défilable."
        }
        Label::ComponentTimerDescription => {
            "Affiche le temps total en horloge numérique, couleur selon la comparaison."
        }
        Label::ComponentDetailedTimerDescription => {
            "Affiche le temps total et celui du segment, plus des infos optionnelles."
        }
        Label::ComponentCurrentComparisonDescription => {
            "Affiche le nom de la comparaison en cours."
        }
        Label::ComponentCurrentPaceDescription => {
            "Prédit le temps final en fonction de la comparaison choisie."
        }
        Label::ComponentDeltaDescription => {
            "Affiche l’avance/le retard par rapport à la comparaison."
        }
        Label::ComponentGraphDescription => {
            "Visualise l’avance/le retard sur toute la run par rapport à la comparaison."
        }
        Label::ComponentPbChanceDescription => {
            "Affiche la probabilité de battre le PB, évolutive pendant la run."
        }
        Label::ComponentSegmentTimeDescription => {
            "Affiche le temps du segment pour la comparaison choisie."
        }
        Label::ComponentPreviousSegmentDescription => {
            "Affiche gain/perte sur le segment précédent et le gain potentiel."
        }
        Label::ComponentPossibleTimeSaveDescription => {
            "Affiche le temps gagnable sur le segment et le total possible."
        }
        Label::ComponentSumOfBestDescription => {
            "Affiche le temps minimal possible basé sur l’historique."
        }
        Label::ComponentTotalPlaytimeDescription => {
            "Affiche le temps total joué pour la catégorie."
        }
        Label::ComponentTextDescription => {
            "Affiche un texte centré ou gauche/droite, ou une variable personnalisée."
        }
        Label::ComponentBlankSpaceDescription => "Composant vide servant d’espacement.",
        Label::RowDescription => {
            "Une ligne de composants disposés horizontalement, changeant la direction du layout pour les composants à l’intérieur."
        }
        Label::ColumnDescription => {
            "Une colonne de composants disposés verticalement, changeant la direction du layout pour les composants à l’intérieur."
        }
        Label::ComponentCarouselDescription => {
            "Affiche un composant enfant à la fois et alterne entre eux. Il privilégie ceux dont le contenu a changé, sinon il bascule selon un intervalle."
        }
        Label::ComponentSeparatorDescription => "Affiche un séparateur entre les composants.",
        Label::ComponentVariableDescription => {
            "Crée un composant texte qui affiche la valeur de la variable «\u{a0}{name}\u{a0}»."
        }
        Label::RemoveComparison => "Supprimer la comparaison",
        Label::IncreaseValue => "Augmenter la valeur",
        Label::DecreaseValue => "Diminuer la valeur",
        Label::ShowSuggestions => "Afficher les suggestions",
        Label::ClearHotkey => "Effacer le raccourci",
        Label::HotkeyButtonTooltip => {
            "Activez ce bouton, puis appuyez sur la combinaison de touches souhaitée et relâchez-la. Les raccourcis globaux sont pris en charge. L’enregistrement des boutons de manette n’est pas encore implémenté."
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
        Label::DeltaPlain => "Delta uni",
        Label::DeltaVertical => "Delta vertical",
        Label::DeltaHorizontal => "Delta horizontal",
        Label::IconDisplayModeHidden => "Masquée",
        Label::IconDisplayModeBothRows => "Les deux lignes",
        Label::IconDisplayModeFirstRow => "Première ligne",
        Label::CopySuffix => " Copie",
        Label::ComparisonsMenu => "Comparaisons…",
        Label::CleaningMenu => "Nettoyage…",
        Label::ClearOnlyHistory => "Effacer uniquement l’historique",
        Label::ClearOnlyHistoryDescription => {
            "Les splits stockent l’historique complet de toutes les runs, y compris chaque temps de segment. Ces informations sont utilisées par divers composants. Cette action permet d’effacer l’historique. Le record personnel, les meilleurs temps de segment et les comparaisons ne sont pas affectés."
        }
        Label::ClearAllTimes => "Effacer tous les temps",
        Label::ClearAllTimesDescription => {
            "Supprime tous les temps des splits, y compris tout l’historique, de sorte que les splits soient complètement vides, comme s’ils venaient d’être créés."
        }
        Label::CleanSumOfBest => "Nettoyer la somme des meilleurs",
        Label::CleanSumOfBestDescription => {
            "Permet de supprimer de manière interactive les problèmes potentiels de l’historique des segments qui rendent la somme des meilleurs segments inexacte. Si vous passez un split, le temps de segment combiné obtenu au split suivant peut être plus rapide que la somme des meilleurs segments individuels. Cette fonction signale toutes ces occurrences et vous permet de les supprimer une par une si certaines semblent incorrectes."
        }
        Label::AddComparison => "Ajouter une comparaison",
        Label::AddComparisonDescription => {
            "Ajoute une nouvelle comparaison personnalisée dans laquelle vous pouvez stocker les temps de votre choix."
        }
        Label::ImportComparison => "Importer une comparaison",
        Label::ImportComparisonDescription => {
            "Importe comme comparaison le record personnel d’un fichier de splits que vous fournissez."
        }
        Label::GenerateGoalComparison => "Générer une comparaison d’objectif",
        Label::GenerateGoalComparisonDescription => {
            "Génère une comparaison d’objectif personnalisée à partir d’un temps cible que vous pouvez indiquer. Les temps de la comparaison sont automatiquement répartis selon l’historique des segments, de sorte qu’ils représentent approximativement les temps de split correspondant au temps cible. Comme la comparaison est calculée à partir de l’historique des segments, le temps cible est limité à l’intervalle entre la somme des meilleurs segments et la somme des pires segments. La comparaison n’est générée que pour la méthode de chronométrage sélectionnée. Les temps de comparaison de l’autre méthode ne sont pas modifiés\u{a0}: vous pouvez donc la générer à nouveau avec l’autre méthode pour obtenir des temps de comparaison pour les deux méthodes de chronométrage."
        }
        Label::CopyComparisonDescription => {
            "Copie une comparaison existante, y compris le record personnel ou toute autre comparaison fournie automatiquement, en tant que nouvelle comparaison personnalisée. Vous pouvez par exemple vous en servir pour conserver la dernière run comme comparaison aussi longtemps que vous le souhaitez."
        }
        Label::AddComparisonPrompt => "Indiquez le nom de la comparaison à ajouter\u{a0}:",
        Label::ComparisonAddError => {
            "La comparaison n’a pas pu être ajoutée. Le nom est peut-être en double ou réservé."
        }
        Label::ImportComparisonPrompt => "Indiquez le nom de la comparaison à importer\u{a0}:",
        Label::GenerateGoalComparisonPrompt => "Indiquez le temps à atteindre\u{a0}:",
        Label::GenerateGoalComparisonError => {
            "Impossible de générer la comparaison d’objectif. Vérifiez que le temps est valide."
        }
        Label::CopyComparisonPrompt => "Sélectionnez la comparaison à copier\u{a0}:",
        Label::CopyComparisonError => {
            "Impossible de copier la comparaison. Elle n’existe peut-être pas."
        }
        Label::NothingToCleanUp => "Il n’y a rien à nettoyer.",
        Label::CleanPrompt => "Nettoyer\u{a0}?",
        Label::Add => "Ajouter",
        Label::Import => "Importer",
        Label::Generate => "Générer",
        Label::CopyAction => "Copier",
    }
}

/// Format a UTC changelog date with the month in its full date context.
pub fn long_date(year: i32, month: u8, day: u8) -> String {
    let month = [
        "janvier",
        "février",
        "mars",
        "avril",
        "mai",
        "juin",
        "juillet",
        "août",
        "septembre",
        "octobre",
        "novembre",
        "décembre",
    ][usize::from(month - 1)];
    format!("{day} {month} {year}")
}
