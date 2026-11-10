//! Spanish labels for application-owned UI text.
//! Locale selection and user-provided content stay with callers.

use crate::localization::Label;

pub const fn resolve(label: Label) -> &'static str {
    match label {
        Label::Rules => "Reglas",
        Label::RulesTimedWithoutLoads => {
            "Las runs de este juego se cronometran sin tiempos de carga."
        }
        Label::RulesTimedWithGameTime => "Las runs de este juego se cronometran con Game Time.",
        Label::RulesRequireVideo => "Las runs de este juego requieren prueba en vídeo.",
        Label::RulesTimedWithoutLoadsVideo => {
            "Las runs de este juego se cronometran sin tiempos de carga y requieren prueba en vídeo."
        }
        Label::RulesTimedWithGameTimeVideo => {
            "Las runs de este juego se cronometran con Game Time y requieren prueba en vídeo."
        }
        Label::LoadingSpeedrunCatalogue => "Cargando juegos de Speedrun.com…",
        Label::LoadingSpeedrunGame => "Cargando detalles del juego de Speedrun.com…",
        Label::SpeedrunComLoadError => "No se pudieron cargar los datos de Speedrun.com.",
        Label::SpeedrunComLoadErrorRetry => {
            "No se pudieron cargar los datos de Speedrun.com. Haz clic para reintentar."
        }
        Label::RetrySpeedrunCom => "Reintentar",
        Label::ChooseSpeedrunGame => "Selecciona un juego para ver sus reglas.",
        Label::SpeedrunGameNotFound => "No se encontró este juego en Speedrun.com.",
        Label::NoSpeedrunRules => "No hay reglas disponibles para esta categoría.",
        Label::LoadingRuleImages => "Cargando imágenes de las reglas…",
        Label::RuleImagesError => "No se pudieron cargar algunas imágenes de las reglas.",
        Label::OpenRulesLinkError => "No se pudo abrir el enlace.",
        Label::SpeedrunComIntegration => "Integración con Speedrun.com",
        Label::Region => "Región",
        Label::RegionDescription => "La región del juego que se está jugando.",
        Label::Platform => "Plataforma",
        Label::PlatformDescription => "La plataforma en la que se juega.",
        Label::UsesEmulator => "Usa emulador",
        Label::UsesEmulatorDescription => "Si se está usando un emulador para jugar.",
        Label::SpeedrunComVariableTooltip => "Variable de speedrun.com específica del juego.",
        Label::SpeedrunComIntegrationDescription => {
            "Consulta nombres de juegos, categorías, variables, plataformas, regiones y reglas de speedrun.com."
        }

        Label::MenuFile => "Archivo",
        Label::MenuCloseWindow => "Cerrar ventana",
        Label::MenuEdit => "Edición",
        Label::MenuWindow => "Ventana",
        Label::MenuAbout => "Acerca de {app}",
        Label::MenuSettings => "Configuración…",
        Label::MenuQuit => "Salir de {app}",
        Label::MenuHide => "Ocultar {app}",
        Label::MenuHideOthers => "Ocultar el resto",
        Label::MenuShowAll => "Mostrar todo",
        Label::MenuServices => "Servicios",
        Label::MenuMinimize => "Minimizar",
        Label::MenuZoom => "Zoom",
        Label::MenuBringAllToFront => "Traer todo al frente",

        Label::TheRunGgUploadKeyDescription => {
            "Tu clave de subida permite que LiveSplit One envíe los datos de tus runs a tu cuenta de therun.gg. Usa el enlace junto a este campo para obtener tu clave."
        }
        Label::TheRunGgUploadKey => "Clave de subida",
        Label::ShowText => "Mostrar texto",
        Label::HideText => "Ocultar texto",
        Label::TheRunGgIntegration => "Integración con TheRun.gg",
        Label::TheRunGgIntegrationDescription => {
            "Se integra con therun.gg para el seguimiento en vivo de tus runs y la subida automática de estadísticas. Necesitas una clave de subida de therun.gg para usar esta función."
        }
        Label::TheRunGgLiveTracking => "Seguimiento en vivo",
        Label::TheRunGgLiveTrackingDescription => {
            "Cuando está activado, los datos de splits en vivo se envían a therun.gg después de cada acción de split, lo que permite seguir la run en vivo en el sitio web."
        }
        Label::TheRunGgStatsUploading => "Subida de estadísticas",
        Label::TheRunGgStatsUploadingDescription => {
            "Cuando está activado, el archivo de splits se sube a therun.gg tras cada reinicio o run finalizada, sincronizando automáticamente tus runs con el sitio."
        }
        Label::TheRunGgSetup => "Obtener clave de subida",
        Label::TheRunGgSetupFailed => "No se pudo abrir la página de configuración de therun.gg.",
        Label::ActivateAutoSplitter => "Activar",
        Label::DeactivateAutoSplitter => "Desactivar",
        Label::AutoSplitterWebsite => "Sitio web",
        Label::UseLocalAutoSplitter => "Usar un auto splitter local",
        Label::LocalAutoSplitterDescription => {
            "Elige tu propio archivo WebAssembly. Los archivos locales nunca se actualizan automáticamente."
        }
        Label::AutoSplitterUsingCached => {
            "La actualización falló. Se usará el auto splitter instalado anteriormente."
        }
        Label::AutoSplitterWebsiteFailed => "No se pudo abrir el sitio web del auto splitter.",
        Label::NoCompatibleAutoSplitters => {
            "No hay ningún auto splitter compatible disponible para este juego."
        }
        Label::LoadAutoSplitterCatalog => "Reintentar",
        Label::LoadingAutoSplitterCatalog => "Buscando un auto splitter…",
        Label::InstallingAutoSplitter => "Activando auto splitter…",
        Label::InvalidAutoSplitterDownload => "El archivo descargado no es un módulo WebAssembly.",
        Label::AutoSplitterDataDirectoryUnavailable => {
            "No se pudo encontrar la carpeta de datos de la aplicación."
        }
        Label::InvalidAutoSplitterCatalog => {
            "La lista de auto splitters está incompleta o no es válida."
        }
        Label::AutoSplitterCatalogFailed => "No se pudo cargar la lista de auto splitters.",
        Label::AutoSplitter => "División automática",
        Label::ChooseAutoSplitterTitle => "Elegir módulo de división automática",
        Label::WebAssemblyModules => "Módulos WebAssembly",
        Label::AutoSplitterPathPlaceholder => {
            "Déjalo vacío para desactivar o elige un archivo .wasm"
        }
        Label::AutoSplitterDefaultPlaceholder => {
            "Déjalo vacío para usar el valor predeterminado del módulo"
        }
        Label::ResetToDefaults => "Restablecer valores predeterminados",
        Label::ApplySplitsFailedTitle => "No se pudieron aplicar los segmentos",
        Label::AutoSplitterFailedTitle => "Error de división automática",
        Label::LoadConfiguredAutoSplitterFailed => {
            "No se pudo cargar el módulo de división automática configurado en los segmentos actuales."
        }
        Label::LoadSelectedAutoSplitterFailed => {
            "No se pudo cargar el módulo de división automática seleccionado."
        }
        Label::UnloadAutoSplitterFailed => {
            "No se pudo descargar de memoria el módulo de división automática actual."
        }
        Label::EmptySplitsError => "No hay segmentos.",
        Label::SelectOption => "Selecciona una opción",
        Label::FileTypePattern => "Archivos {type}",
        Label::AudioFiles => "Archivos de audio",
        Label::VideoFiles => "Archivos de vídeo",
        Label::TextFiles => "Archivos de texto",
        Label::FontFiles => "Archivos de fuentes",
        Label::Files => "Archivos",
        Label::CreateGroup => "Crear grupo",
        Label::RemoveGroup => "Eliminar grupo",
        Label::SubsplitDisplayModeFlat => "Plano",
        Label::SubsplitDisplayModeCurrentGroupExpanded => "Grupo actual expandido",
        Label::SubsplitDisplayModeAllGroupsExpanded => "Todos los grupos expandidos",

        Label::Yes => "Sí",
        Label::No => "No",
        Label::Ok => "Aceptar",
        Label::Undo => "Deshacer",
        Label::Redo => "Rehacer",
        Label::Cut => "Cortar",
        Label::Copy => "Copiar",
        Label::Paste => "Pegar",
        Label::Delete => "Eliminar",
        Label::SelectAll => "Seleccionar todo",
        Label::Cancel => "Cancelar",
        Label::Settings => "Configuración",
        Label::Language => "Idioma",
        Label::LanguageDescription => "Establece el idioma utilizado en la aplicación.",
        Label::Theme => "Tema",
        Label::ThemeDescription => "Establece si la aplicación usa el tema claro u oscuro.",
        Label::ThemeLightMode => "Modo Claro",
        Label::ThemeDarkMode => "Modo Oscuro",
        Label::AlwaysOnTop => "Siempre encima",
        Label::AlwaysOnTopDescription => "Mantiene la ventana siempre encima de otras ventanas.",
        Label::SaveOnReset => "Guardar al reiniciar",
        Label::SaveOnResetDescription => {
            "Determina si los splits se guardan automáticamente al reiniciar el temporizador."
        }
        Label::HardwareAcceleration => "Usar aceleración por hardware",
        Label::HardwareAccelerationDescription => {
            "Usa la GPU para el renderizado. Desactiva esta opción para reducir el uso de memoria o solucionar problemas gráficos."
        }
        Label::RestartRequired => "Requiere reiniciar",
        Label::GeneralHeading => "General",
        Label::HotkeysHeading => "Atajos de teclado",
        Label::InvalidHotkeyTitle => "Atajo no válido",
        Label::InvalidHotkeyDescription => "No se pudo analizar uno o más atajos.",
        Label::EnableGlobalHotkeys => "Activar atajos globales...",
        Label::HotkeyInputMonitoringRequired => {
            "Permite la monitorización del teclado en los ajustes del sistema de macOS para activar los atajos globales. Puedes seguir usando los controles del temporizador."
        }
        Label::HotkeyAccessibilityRequired => {
            "Permite el acceso de accesibilidad en los ajustes del sistema de macOS para activar los atajos globales. Puedes seguir usando los controles del temporizador."
        }
        Label::HotkeyPermissionRetryHelp => {
            "Los atajos globales no están disponibles. Usa el botón de abajo para conceder acceso o reintentarlo. Los demás ajustes se pueden seguir guardando."
        }
        Label::HotkeysUnavailableTitle => "Atajos globales no disponibles",
        Label::HotkeysUnavailableDescription => {
            "Los atajos globales no están disponibles. Puedes seguir usando los controles del temporizador."
        }
        Label::ApplyHotkeysFailedTitle => "No se pudieron aplicar los atajos",
        Label::SaveSettingsFailedTitle => "No se pudo guardar la configuración",
        Label::SaveSettingsFailedDescription => {
            "Los cambios están activos durante esta sesión, pero no se pudieron guardar. Soluciona el problema indicado a continuación e inténtalo de nuevo."
        }
        Label::LoadSettingsFailedTitle => "No se han podido cargar los ajustes",
        Label::LoadSettingsFailedDescription => {
            "El temporizador usa los ajustes predeterminados en esta sesión. El archivo de ajustes original se ha conservado y no se sobrescribirá."
        }
        Label::SettingsRecoveryRequired => {
            "Repara o mueve el archivo de ajustes indicado a continuación y reinicia la aplicación antes de guardar las preferencias."
        }
        Label::MainWindowTitle => "LiveSplit One",
        Label::About => "Acerca de",
        Label::AboutVersionPrefix => "Versión:",
        Label::AboutDescription => {
            "LiveSplit One es una versión multiplataforma de LiveSplit, el elegante y altamente personalizable temporizador para speedrunners."
        }
        Label::OpenBrowserFailedTitle => "No se pudo abrir el navegador",
        Label::AboutViewSource => "Ver el código fuente en GitHub",
        Label::SettingsWindowTitle => "Configuración",
        Label::LayoutEditorTitle => "Editor de diseño",
        Label::SplitsEditorTitle => "Editor de splits",
        Label::EditWhileRunningError => {
            "No puedes editar los splits mientras el temporizador está en marcha."
        }
        Label::StartTimer => "Iniciar temporizador",
        Label::Split => "Split",
        Label::Pause => "Pausa",
        Label::Resume => "Reanudar",
        Label::UndoSplit => "Deshacer split",
        Label::Reset => "Reiniciar",
        Label::UndoAllPauses => "Deshacer todas las pausas",
        Label::SkipSplit => "Omitir split",
        Label::CompareAgainst => "Comparar con",
        Label::RealTime => "Tiempo real",
        Label::GameTime => "Tiempo de juego",
        Label::Variables => "Variables",
        Label::AddVariable => "Agregar variable",
        Label::NoVariables => "Actualmente no hay variables personalizadas para este juego.",
        Label::AddVariablePrompt => {
            "Especifica el nombre de la variable personalizada que quieres agregar:"
        }
        Label::CustomVariableTooltip => {
            "Variable personalizada definida por ti. Puede mostrarse con el componente de texto."
        }
        Label::Splits => "Splits",
        Label::Layout => "Diseño",
        Label::Edit => "Editar...",
        Label::New => "Nuevo",
        Label::Open => "Abrir...",
        Label::Save => "Guardar",
        Label::SaveAs => "Guardar como...",
        Label::OpenSplitsTitle => "Abrir splits",
        Label::OpenLayoutTitle => "Abrir Diseño",
        Label::SaveSplitsTitle => "Guardar Splits",
        Label::SaveLayoutTitle => "Guardar Diseño",
        Label::OpenSplitsFailedTitle => "No se pudo abrir Splits",
        Label::OpenLayoutFailedTitle => "No se pudo abrir Diseño",
        Label::SaveSplitsFailedTitle => "No se pudo guardar Splits",
        Label::SaveLayoutFailedTitle => "No se pudo guardar Diseño",
        Label::UpdateTimesQuestionTitle => "¿Actualizar tiempos?",
        Label::UpdateTimesQuestionDescription => {
            "Has superado algunos de tus mejores tiempos. ¿Quieres actualizarlos?"
        }
        Label::SaveSplitsQuestionTitle => "¿Guardar splits?",
        Label::SaveSplitsQuestionDescription => {
            "Tus splits se han actualizado, pero aún no se han guardado. ¿Quieres guardarlos ahora?"
        }
        Label::SaveLayoutQuestionTitle => "¿Guardar diseño?",
        Label::SaveLayoutQuestionDescription => {
            "Tu diseño se ha actualizado, pero aún no se ha guardado. ¿Quieres guardarlo ahora?"
        }
        Label::LiveSplitSplits => "LiveSplit Splits",
        Label::LiveSplitLayouts => "LiveSplit Diseño",
        Label::LiveSplitOneLayouts => "LiveSplit One Diseño",
        Label::AllFiles => "Todos los archivos",
        Label::Exit => "Salir",
        Label::AddComponent => "Agregar componente",
        Label::RemoveComponent => "Eliminar componente",
        Label::DuplicateComponent => "Duplicar componente",
        Label::MoveComponentUp => "Mover componente hacia arriba",
        Label::MoveComponentDown => "Mover componente hacia abajo",
        Label::Component => "Componente",
        Label::Title => "Título",
        Label::Graph => "Gráfico",
        Label::CurrentComparison => "Comparación actual",
        Label::CustomVariableNoneAvailable => "No hay variables disponibles",
        Label::CustomVariableNoneAvailableTooltip => {
            "Las variables personalizadas se pueden definir en la pestaña Variables al editar splits. Variables personalizadas adicionales pueden ser proporcionadas automáticamente por auto splitters."
        }
        Label::Text => "Texto",
        Label::Timer => "Temporizador",
        Label::DetailedTimer => "Temporizador detallado",
        Label::SegmentTime => "Tiempo de segmento",
        Label::TotalPlaytime => "Tiempo total de juego",
        Label::CurrentPace => "Ritmo actual",
        Label::Delta => "Diferencia",
        Label::PbChance => "Probabilidad de PB",
        Label::PossibleTimeSave => "Ahorro de tiempo posible",
        Label::PreviousSegment => "Segmento anterior",
        Label::SumOfBest => "Suma de mejores",
        Label::Row => "Fila",
        Label::Column => "Columna",
        Label::Carousel => "Carrusel",
        Label::BlankSpace => "Espacio en blanco",
        Label::Separator => "Separador",
        Label::Rename => "Renombrar",
        Label::RenameComparison => "Renombrar comparación",
        Label::CopyComparison => "Copiar comparación",
        Label::InsertAbove => "Insertar arriba",
        Label::InsertBelow => "Insertar abajo",
        Label::RemoveSegment => "Eliminar segmento",
        Label::MoveUp => "Subir",
        Label::MoveDown => "Bajar",
        Label::SetSegmentIcon => "Establecer icono",
        Label::RemoveSegmentIcon => "Quitar icono",
        Label::SetIcon => "Establecer icono",
        Label::RemoveIcon => "Quitar icono",
        Label::ChooseGameIconTitle => "Elegir icono del juego",
        Label::ChooseSegmentIconTitle => "Elegir icono del segmento",
        Label::NoGameIcon => "El juego no tiene icono.",
        Label::Current => "Actual:",
        Label::ComparisonNameInvalidOrExists => {
            "El nombre de la comparación no es válido o ya existe."
        }
        Label::Game => "Juego",
        Label::GameName => "Nombre del juego",
        Label::Category => "Categoría",
        Label::CategoryName => "Nombre de la categoría",
        Label::StartTimerAt => "Iniciar temporizador en",
        Label::Attempts => "Intentos",
        Label::NewName => "Nuevo nombre",
        Label::ComparisonName => "Nombre de la comparación",
        Label::NoSettingsAvailable => "No hay ajustes disponibles para la selección actual.",
        Label::Automatic => "Automático",
        Label::Auto => "Auto",
        Label::Left => "Izquierda",
        Label::Center => "Centro",
        Label::Style => "Estilo",
        Label::Weight => "Peso",
        Label::Stretch => "Estiramiento",
        Label::Brightness => "Brillo",
        Label::Opacity => "Opacidad",
        Label::Blur => "Desenfoque",
        Label::Normal => "Normal",
        Label::Italic => "Cursiva",
        Label::Transparent => "Transparente",
        Label::Plain => "Sólido",
        Label::Vertical => "Vertical",
        Label::Horizontal => "Horizontal",
        Label::Alternating => "Alternado",
        Label::Image => "Imagen",
        Label::Seconds => "Segundos",
        Label::Tenths => "Décimas",
        Label::Hundredths => "Centésimas",
        Label::Milliseconds => "Milisegundos",
        Label::Time => "Tiempo",
        Label::Variable => "Variable",
        Label::Empty => "Vacío",
        Label::ComparisonTime => "Tiempo de comparación",
        Label::ComparisonSegmentTime => "Tiempo de segmento de comparación",
        Label::DontUpdate => "No actualizar",
        Label::OnStartingSegment => "Al iniciar el segmento",
        Label::Contextual => "Contextual",
        Label::OnEndingSegment => "Al terminar el segmento",
        Label::FontFamilyPlaceholder => "Familia de fuentes",
        Label::ChooseImage => "Elegir imagen...",
        Label::ChangeImage => "Cambiar imagen...",
        Label::FailedToOpenImageTitle => "No se pudo abrir la imagen",
        Label::ChooseBackgroundImageTitle => "Elegir imagen de fondo",
        Label::SplitTime => "Tiempo del split",
        Label::BestSegment => "Mejor segmento",
        Label::SegmentName => "Nombre del segmento",
        Label::Icon => "Icono",
        Label::IconDisplayModeHidden => "Oculto",
        Label::IconDisplayModeBothRows => "Ambas filas",
        Label::IconDisplayModeFirstRow => "Primera fila",
        Label::CopySuffix => "Copia",
        Label::HotkeyAlreadyInUseDescription => {
            "Esa tecla de acceso rápido ya está asignada a otra acción."
        }
        Label::MoveComponent => "Mover componente",
        Label::ApplySettingsControls => "Aplicar controles de configuración",
        Label::Primary => "Principal",
        Label::Timers => "Temporizadores",
        Label::TimeAnalysis => "Análisis del tiempo",
        Label::LayoutStructure => "Estructura del diseño",
        Label::RemoveComparison => "Eliminar comparación",
        Label::IncreaseValue => "Aumentar valor",
        Label::DecreaseValue => "Disminuir valor",
        Label::ShowSuggestions => "Mostrar sugerencias",
        Label::ClearHotkey => "Borrar tecla de acceso rápido",
        Label::HotkeyButtonTooltip => {
            "Haz clic para grabar una tecla de acceso rápido. Se admiten accesos rápidos globales. La grabación de botones del mando aún no está implementada."
        }
        Label::Oblique => "Oblicuo",
        Label::Thin => "Fino",
        Label::ExtraLight => "Extra ligero",
        Label::Light => "Ligero",
        Label::SemiLight => "Semiligero",
        Label::Medium => "Medio",
        Label::SemiBold => "Seminegrita",
        Label::Bold => "Negrita",
        Label::ExtraBold => "Extra negrita",
        Label::Black => "Negro",
        Label::ExtraBlack => "Extra negro",
        Label::UltraCondensed => "Ultracondensado",
        Label::ExtraCondensed => "Extracondensado",
        Label::Condensed => "Condensado",
        Label::SemiCondensed => "Semicondensado",
        Label::SemiExpanded => "Semiexpandido",
        Label::Expanded => "Expandido",
        Label::ExtraExpanded => "Extra expandido",
        Label::UltraExpanded => "Ultraexpandido",
        Label::DeltaOrSplitTime => "Delta o tiempo del split",
        Label::SegmentDelta => "Delta del segmento",
        Label::SegmentDeltaOrSegmentTime => "Delta del segmento o tiempo del segmento",
        Label::GradientColor => "Color del degradado",
        Label::GradientSecondaryColor => "Color secundario del degradado",
        Label::ListGradientPrimaryColor => "Color primario del degradado de la lista",
        Label::ListGradientSecondaryColor => "Color secundario del degradado de la lista",
        Label::DeltaGradientPrimaryColor => "Color primario del degradado delta",
        Label::DeltaGradientSecondaryColor => "Color secundario del degradado delta",
        Label::BackgroundPrimaryColor => "Color primario del fondo",
        Label::BackgroundSecondaryColor => "Color secundario del fondo",
        Label::DeltaPlain => "Delta uniforme",
        Label::DeltaVertical => "Delta vertical",
        Label::DeltaHorizontal => "Delta horizontal",
        Label::ComparisonsMenu => "Comparaciones...",
        Label::CleaningMenu => "Limpieza…",
        Label::ClearOnlyHistory => "Borrar solo historial",
        Label::ClearOnlyHistoryDescription => {
            "Los splits guardan todo el historial de runs. Esto borra el historial sin afectar PB, mejores segmentos ni comparaciones."
        }
        Label::ClearAllTimes => "Borrar todos los tiempos",
        Label::ClearAllTimesDescription => {
            "Elimina todos los tiempos y el historial, dejando los splits vacíos."
        }
        Label::CleanSumOfBest => "Limpiar suma de mejores",
        Label::CleanSumOfBestDescription => {
            "Permite eliminar problemas en el historial de segmentos que hacen que la suma de mejores segmentos sea inexacta."
        }
        Label::AddComparison => "Agregar comparación",
        Label::AddComparisonDescription => {
            "Agrega una comparación personalizada donde puedes guardar tiempos."
        }
        Label::ImportComparison => "Importar comparación",
        Label::ImportComparisonDescription => {
            "Importa el Personal Best de un archivo de splits como comparación."
        }
        Label::GenerateGoalComparison => "Generar comparación de objetivo",
        Label::GenerateGoalComparisonDescription => {
            "Genera una comparación de objetivo basada en un tiempo objetivo."
        }
        Label::CopyComparisonDescription => {
            "Copia una comparación existente como nueva comparación personalizada."
        }
        Label::AddComparisonPrompt => "Especifica el nombre de la comparación que quieres agregar:",
        Label::ComparisonAddError => {
            "No se pudo agregar la comparación. Puede estar duplicada o ser un nombre reservado."
        }
        Label::ImportComparisonPrompt => {
            "Especifica el nombre de la comparación que quieres importar:"
        }
        Label::GenerateGoalComparisonPrompt => "Especifica el tiempo que quieres alcanzar:",
        Label::GenerateGoalComparisonError => {
            "Error al generar la comparación de objetivo. Asegúrate de indicar un tiempo válido."
        }
        Label::CopyComparisonPrompt => "Especifica el nombre de la comparación que quieres copiar:",
        Label::CopyComparisonError => {
            "Error al copiar la comparación. La comparación puede no existir."
        }
        Label::NothingToCleanUp => "No hay nada que limpiar.",
        Label::CleanPrompt => "¿Limpiar?",
        Label::Add => "Agregar",
        Label::Import => "Importar",
        Label::Generate => "Generar",
        Label::CopyAction => "Copiar",
    }
}
