//! Spanish labels for application-owned UI text.
//! Locale selection and user-provided content stay with callers.

use crate::localization::Label;

pub const fn resolve(label: Label) -> &'static str {
    match label {
        Label::Rules => "Reglas",
        Label::RulesTimedWithoutLoads => {
            "Las runs de este juego se cronometran sin tiempos de carga."
        }
        Label::RulesTimedWithGameTime => {
            "Las runs de este juego se cronometran con tiempo de juego."
        }
        Label::RulesRequireVideo => "Las runs de este juego requieren prueba en vídeo.",
        Label::RulesTimedWithoutLoadsVideo => {
            "Las runs de este juego se cronometran sin tiempos de carga y requieren prueba en vídeo."
        }
        Label::RulesTimedWithGameTimeVideo => {
            "Las runs de este juego se cronometran con tiempo de juego y requieren prueba en vídeo."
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
        Label::SpeedrunComVariableTooltip => "Variable de Speedrun.com específica del juego.",
        Label::SpeedrunComIntegrationDescription => {
            "Consulta nombres de juegos, categorías, variables, plataformas, regiones y reglas de Speedrun.com."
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
        Label::TheRunGgIntegration => "Integración con therun.gg",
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
        Label::AutoSplitter => "Auto splitter",
        Label::AutoSplitterMenu => "Auto splitter…",
        Label::Apply => "Aplicar",
        Label::ChooseAutoSplitterTitle => "Elegir auto splitter",
        Label::WebAssemblyModules => "Módulos WebAssembly",
        Label::AutoSplitterPathPlaceholder => {
            "Déjalo vacío para desactivar o elige un archivo .wasm"
        }
        Label::AutoSplitterDefaultPlaceholder => {
            "Déjalo vacío para usar el valor predeterminado del auto splitter"
        }
        Label::ExpandSection => "Expandir",
        Label::CollapseSection => "Contraer",
        Label::EnableAll => "Activar todo",
        Label::DisableAll => "Desactivar todo",
        Label::ResetToDefaults => "Restablecer valores predeterminados",
        Label::ApplySplitsFailedTitle => "No se pudieron aplicar los splits",
        Label::AutoSplitterFailedTitle => "Error del auto splitter",
        Label::LoadConfiguredAutoSplitterFailed => {
            "No se pudo cargar el auto splitter configurado en los splits actuales."
        }
        Label::LoadSelectedAutoSplitterFailed => "No se pudo cargar el auto splitter seleccionado.",
        Label::UnloadAutoSplitterFailed => {
            "No se pudo descargar de memoria el auto splitter actual."
        }
        Label::EmptySplitsError => "Los splits no contienen ningún segmento.",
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
        Label::OpenLink => "Abrir enlace",
        Label::CopyLinkAddress => "Copiar dirección del enlace",
        Label::Copy => "Copiar",
        Label::Paste => "Pegar",
        Label::Delete => "Eliminar",
        Label::SelectAll => "Seleccionar todo",
        Label::Back => "Atrás",
        Label::Forward => "Adelante",
        Label::HistoryEmpty => "No hay historial de navegación.",
        Label::HistoryBack => "Puedes retroceder.",
        Label::HistoryForward => "Puedes avanzar.",
        Label::HistoryBoth => "Puedes retroceder o avanzar.",
        Label::Cancel => "Cancelar",
        Label::Settings => "Configuración",
        Label::Language => "Idioma",
        Label::LanguageDescription => "Establece el idioma utilizado en la aplicación.",
        Label::Theme => "Tema",
        Label::ThemeDescription => "Establece si la aplicación usa el tema claro u oscuro.",
        Label::ThemeLightMode => "Modo claro",
        Label::ThemeDarkMode => "Modo oscuro",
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
        Label::RestartQuestionTitle => "¿Reiniciar LiveSplit One ahora?",
        Label::RestartQuestionDescription => {
            "El cambio en la aceleración de hardware se aplicará la próxima vez que se inicie LiveSplit One."
        }
        Label::RestartNow => "Reiniciar ahora",
        Label::Later => "Más tarde",
        Label::RestartFailed => "No se pudo reiniciar LiveSplit One. Vuelve a abrir la aplicación.",
        Label::GeneralHeading => "General",
        Label::HotkeysHeading => "Atajos de teclado",
        Label::InvalidHotkeyTitle => "Atajo no válido",
        Label::InvalidHotkeyDescription => "No se pudo analizar uno o más atajos.",
        Label::EnableGlobalHotkeys => "Activar atajos globales…",
        Label::HotkeyInputMonitoringRequired => {
            "Permite la monitorización del teclado en los ajustes del sistema de macOS para activar los atajos globales. Puedes seguir usando los controles del temporizador."
        }
        Label::HotkeyAccessibilityRequired => {
            "Permite el acceso de accesibilidad en los ajustes del sistema de macOS para activar los atajos globales. Puedes seguir usando los controles del temporizador."
        }
        Label::HotkeyPermissionRetryHelp => {
            "Los atajos globales no están disponibles. Usa el botón de abajo para conceder acceso o reintentarlo. Puedes seguir guardando el resto de la configuración."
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
        Label::LoadSettingsFailedTitle => "No se pudo cargar la configuración",
        Label::LoadSettingsFailedDescription => {
            "El temporizador usa la configuración predeterminada en esta sesión. El archivo de configuración original se ha conservado y no se sobrescribirá."
        }
        Label::SettingsRecoveryRequired => {
            "Repara o mueve el archivo de configuración indicado a continuación y reinicia la aplicación antes de guardar las preferencias."
        }
        Label::MainWindowTitle => "LiveSplit One",
        Label::TimerMenu => "Menú del temporizador",
        Label::About => "Acerca de",
        Label::AboutVersionPrefix => "Versión:",
        Label::AboutDescription => {
            "LiveSplit One es una versión multiplataforma de LiveSplit, el elegante y altamente personalizable temporizador para speedrunners."
        }
        Label::OpenBrowserFailedTitle => "No se pudo abrir el navegador",
        Label::AboutViewSource => "Ver el código fuente en GitHub",
        Label::AboutRecentChanges => "Cambios recientes",
        Label::AboutContributors => "Colaboradores",
        Label::SettingsWindowTitle => "Configuración",
        Label::LayoutEditorTitle => "Editor de layout",
        Label::SplitsEditorTitle => "Editor de splits",
        Label::RunDetails => "Detalles de la run",
        Label::RegionLandmarkType => "región",
        Label::EditorActions => "Acciones del editor",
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
            "Variable personalizada que has definido. Puede mostrarse con el componente Texto."
        }
        Label::Splits => "Splits",
        Label::Layout => "Layout",
        Label::IgnoreMouseWhileRunning => "Ignorar el ratón mientras se ejecuta",
        Label::IgnoreMouseWhileRunningDescription => {
            "La ventana del temporizador ignora la entrada del ratón mientras el temporizador está en marcha."
        }
        Label::Edit => "Editar…",
        Label::New => "Nuevo",
        Label::Open => "Abrir…",
        Label::OpenSubmenu => "Abrir",
        Label::FromFile => "Desde un archivo…",
        Label::Save => "Guardar",
        Label::SaveAs => "Guardar como…",
        Label::OpenSplitsTitle => "Abrir splits",
        Label::OpenLayoutTitle => "Abrir layout",
        Label::SaveSplitsTitle => "Guardar splits",
        Label::SaveLayoutTitle => "Guardar layout",
        Label::OpenSplitsFailedTitle => "No se pudieron abrir los splits",
        Label::OpenLayoutFailedTitle => "No se pudo abrir el layout",
        Label::FileSavedAsDifferentType => {
            "Este archivo se acaba de guardar como un documento de otro tipo."
        }
        Label::SaveSplitsFailedTitle => "No se pudieron guardar los splits",
        Label::SaveLayoutFailedTitle => "No se pudo guardar el layout",
        Label::UpdateTimesQuestionTitle => "¿Actualizar tiempos?",
        Label::UpdateTimesQuestionDescription => {
            "Has superado algunos de tus mejores tiempos. ¿Quieres actualizarlos?"
        }
        Label::SaveSplitsQuestionTitle => "¿Guardar splits?",
        Label::SaveSplitsQuestionDescription => {
            "Tus splits se han actualizado, pero aún no se han guardado. ¿Quieres guardarlos ahora?"
        }
        Label::SaveLayoutQuestionTitle => "¿Guardar layout?",
        Label::SaveLayoutQuestionDescription => {
            "Tu layout se ha actualizado, pero aún no se ha guardado. ¿Quieres guardarlo ahora?"
        }
        Label::LiveSplitSplits => "Splits de LiveSplit",
        Label::LiveSplitLayouts => "Layouts de LiveSplit",
        Label::LiveSplitOneLayouts => "Layouts de LiveSplit One",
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
        Label::Delta => "Delta",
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
        Label::SetSegmentIcon => "Establecer icono del segmento",
        Label::RemoveSegmentIcon => "Quitar icono del segmento",
        Label::SetIcon => "Establecer icono",
        Label::RemoveIcon => "Quitar icono",
        Label::ChooseGameIconTitle => "Elegir icono del juego",
        Label::ChooseSegmentIconTitle => "Elegir icono del segmento",
        Label::NoGameIcon => "Sin icono del juego",
        Label::Current => "Actual:",
        Label::ComparisonNameInvalidOrExists => {
            "El nombre de la comparación no es válido o ya existe."
        }
        Label::Game => "Juego",
        Label::Category => "Categoría",
        Label::StartTimerAt => "Iniciar temporizador en",
        Label::Attempts => "Intentos",
        Label::InvalidTimerOffset => "Introduce un tiempo de inicio, por ejemplo -0:05.",
        Label::InvalidAttemptCount => "Introduce un número entero entre 0 y 4294967295.",
        Label::EnterInteger => "Introduce un número entero.",
        Label::EnterUnsignedInteger => "Introduce cero o un número entero positivo.",
        Label::EnterSmallerInteger => "Introduce un número entero menor.",
        Label::EnterLargerInteger => "Introduce un número entero mayor.",
        Label::InvalidSegmentTime => {
            "Introduce un tiempo mayor o igual que cero o deja el campo vacío."
        }
        Label::NewName => "Nuevo nombre",
        Label::ComparisonName => "Nombre de la comparación",
        Label::NoSettingsAvailable => "No hay configuración disponible para la selección actual.",
        Label::Automatic => "Automático",
        Label::Auto => "Auto",
        Label::Left => "Izquierda",
        Label::Center => "Centro",
        Label::Style => "Estilo",
        Label::Weight => "Peso",
        Label::Stretch => "Estiramiento",
        Label::PercentSuffix => "\u{a0}%",
        Label::NotSpecified => "Sin especificar",
        Label::CustomColor => "Color personalizado",
        Label::DefaultFont => "Fuente predeterminada",
        Label::CustomFont => "Fuente personalizada",
        Label::FontPreview => "Vista previa de la fuente",
        Label::FontVariantUnavailable => {
            "Esta familia tipográfica no incluye una variante coincidente."
        }
        Label::ImagePreview => "Vista previa de la imagen",
        Label::ImagePreviewUnavailable => "Vista previa de la imagen no disponible",
        Label::Brightness => "Brillo",
        Label::Opacity => "Opacidad",
        Label::ColorPink => "Rosa",
        Label::ColorPurple => "Morado",
        Label::ColorDeepPurple => "Morado oscuro",
        Label::ColorIndigo => "Índigo",
        Label::ColorLightBlue => "Azul claro",
        Label::ColorCyan => "Cian",
        Label::ColorTeal => "Verde azulado",
        Label::ColorLightGreen => "Verde claro",
        Label::ColorLime => "Verde lima",
        Label::ColorYellow => "Amarillo",
        Label::ColorAmber => "Ámbar",
        Label::ColorOrange => "Naranja",
        Label::ColorDeepOrange => "Naranja oscuro",
        Label::ColorBrown => "Marrón",
        Label::ColorGrey => "Gris",
        Label::ColorBlueGrey => "Gris azulado",
        Label::ColorBlack => "Negro",
        Label::ColorWhite => "Blanco",
        Label::ColorRed => "Rojo",
        Label::ColorGreen => "Verde",
        Label::ColorBlue => "Azul",
        Label::ColorHue => "Tono",
        Label::ColorSaturation => "Saturación",
        Label::ColorAlpha => "Alfa",
        Label::ColorValue => "Valor",
        Label::ColorHexCode => "Hexadecimal",
        Label::InvalidHexColor => {
            "Introduce tres o seis dígitos hexadecimales, por ejemplo #F80 o #FF8800."
        }
        Label::ColorChannelRange => "Introduce un número entre 0 y {max}.",
        Label::ColorCopied => "Color copiado al portapapeles",
        Label::CopyColor => "Copiar el color al portapapeles",
        Label::PickScreenColor => "Tomar un color de la pantalla",
        Label::ColorFormat => "Formato de color",
        Label::Blur => "Desenfoque",
        Label::Normal => "Normal",
        Label::Italic => "Cursiva",
        Label::GradientFill => "Degradado",
        Label::RotateClockwise => "Girar en sentido horario",
        Label::RotateCounterclockwise => "Girar en sentido antihorario",
        Label::StartColor => "Color inicial",
        Label::EndColor => "Color final",
        Label::SwapColors => "Intercambiar colores",
        Label::Transparent => "Transparente",
        Label::Plain => "Uniforme",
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
        Label::ChooseImage => "Elegir imagen…",
        Label::ChangeImage => "Cambiar imagen…",
        Label::FailedToOpenImageTitle => "No se pudo abrir la imagen",
        Label::FileChooserFailedTitle => "No se pudo mostrar el selector de archivos",
        Label::FileFormat => "Formato:",
        Label::FileChooserUnavailable => "No se pudo abrir el selector de archivos.",
        Label::FileChooserInterrupted => {
            "El selector de archivos se cerró sin devolver ningún archivo."
        }
        Label::FileChooserNotLocal => "El archivo elegido no está guardado en este equipo.",
        Label::ChooseBackgroundImageTitle => "Elegir imagen de fondo",
        Label::SplitTime => "Tiempo del split",
        Label::BestSegment => "Mejor segmento",
        Label::SegmentName => "Nombre del segmento",
        Label::GroupName => "Nombre del grupo",
        Label::NumberedRow => "Fila {number}",
        Label::Icon => "Icono",
        Label::IconDisplayModeHidden => "Oculto",
        Label::IconDisplayModeBothRows => "Ambas filas",
        Label::IconDisplayModeFirstRow => "Primera fila",
        Label::CopySuffix => " Copia",
        Label::HotkeyAlreadyInUseDescription => "Ese atajo ya está asignado a otra acción.",
        Label::MoveComponent => "Mover componente",
        Label::ApplySettingsControls => "Aplicar controles de configuración",
        Label::MainComponents => "Componentes principales",
        Label::PaceAndComparisons => "Ritmo y comparaciones",
        Label::SegmentsAndStatistics => "Segmentos y estadísticas",
        Label::TextAndLayout => "Texto y layout",
        Label::ComponentTitleDescription => {
            "Muestra el nombre del juego y la categoría, iconos, intentos y número de finalizaciones."
        }
        Label::ComponentSplitsDescription => {
            "El componente principal de los tiempos de split. Muestra una tabla desplazable."
        }
        Label::ComponentTimerDescription => {
            "Muestra el tiempo total en formato digital; el color depende de la comparación."
        }
        Label::ComponentDetailedTimerDescription => {
            "Muestra el tiempo total y el tiempo del segmento actual."
        }
        Label::ComponentCurrentComparisonDescription => {
            "Muestra el nombre de la comparación actual."
        }
        Label::ComponentCurrentPaceDescription => {
            "Predice el tiempo final según la comparación seleccionada."
        }
        Label::ComponentDeltaDescription => {
            "Muestra el adelanto/retraso respecto a la comparación."
        }
        Label::ComponentGraphDescription => {
            "Muestra el adelanto/retraso respecto a la comparación en todos los splits."
        }
        Label::ComponentPbChanceDescription => "Muestra la probabilidad de conseguir un PB.",
        Label::ComponentSegmentTimeDescription => {
            "Muestra el tiempo del segmento para la comparación seleccionada."
        }
        Label::ComponentPreviousSegmentDescription => {
            "Muestra la ganancia/pérdida y el ahorro potencial del segmento anterior."
        }
        Label::ComponentPossibleTimeSaveDescription => {
            "Muestra el tiempo que se puede ahorrar en el segmento actual."
        }
        Label::ComponentSumOfBestDescription => {
            "Muestra el tiempo más rápido posible según el historial."
        }
        Label::ComponentTotalPlaytimeDescription => {
            "Muestra el tiempo total jugado en la categoría."
        }
        Label::ComponentTextDescription => {
            "Muestra texto central/izquierda/derecha y variables personalizadas."
        }
        Label::ComponentBlankSpaceDescription => "Componente vacío con solo el fondo.",
        Label::RowDescription => {
            "Una fila de componentes dispuestos horizontalmente, cambiando la dirección del layout para los componentes interiores."
        }
        Label::ColumnDescription => {
            "Una columna de componentes dispuestos verticalmente, cambiando la dirección del layout para los componentes interiores."
        }
        Label::ComponentCarouselDescription => {
            "Muestra un componente hijo a la vez y va rotando entre ellos. Prioriza los que cambiaron de contenido y, en caso contrario, cambia según un intervalo."
        }
        Label::ComponentSeparatorDescription => "Muestra una línea separadora entre componentes.",
        Label::ComponentVariableDescription => {
            "Crea texto que muestra el valor de la variable personalizada «{name}»."
        }
        Label::RemoveComparison => "Eliminar comparación",
        Label::IncreaseValue => "Aumentar valor",
        Label::DecreaseValue => "Disminuir valor",
        Label::ShowSuggestions => "Mostrar sugerencias",
        Label::ClearHotkey => "Borrar atajo",
        Label::HotkeyButtonTooltip => {
            "Activa este botón, pulsa la combinación de teclas que quieras usar y suéltala. Se admiten atajos globales. La grabación de botones del mando aún no está implementada."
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
        Label::DeltaPlain => "Delta uniforme",
        Label::DeltaVertical => "Delta vertical",
        Label::DeltaHorizontal => "Delta horizontal",
        Label::ComparisonsMenu => "Comparaciones…",
        Label::CleaningMenu => "Limpieza…",
        Label::ClearOnlyHistory => "Borrar solo historial",
        Label::ClearOnlyHistoryDescription => {
            "Los splits guardan el historial completo de todas las runs, incluido cada tiempo de segmento. Varios componentes usan esta información. Con esto puedes borrar el historial. La mejor marca personal, los mejores tiempos de segmento y las comparaciones no se verán afectados."
        }
        Label::ClearAllTimes => "Borrar todos los tiempos",
        Label::ClearAllTimesDescription => {
            "Elimina todos los tiempos de los splits, incluido todo el historial, de modo que los splits quedan completamente vacíos, como si se acabaran de crear."
        }
        Label::CleanSumOfBest => "Limpiar suma de mejores",
        Label::CleanSumOfBestDescription => {
            "Permite eliminar de forma interactiva posibles problemas en el historial de segmentos que provocan una suma de mejores segmentos inexacta. Si omites un split, el tiempo de segmento combinado del siguiente split puede ser más rápido que la suma de los mejores segmentos individuales. Esto señala todos esos casos y te permite eliminarlos uno por uno si alguno parece incorrecto."
        }
        Label::AddComparison => "Agregar comparación",
        Label::AddComparisonDescription => {
            "Agrega una nueva comparación personalizada en la que puedes guardar los tiempos que quieras."
        }
        Label::ImportComparison => "Importar comparación",
        Label::ImportComparisonDescription => {
            "Importa como comparación la mejor marca personal de un archivo de splits que proporciones."
        }
        Label::GenerateGoalComparison => "Generar comparación de objetivo",
        Label::GenerateGoalComparisonDescription => {
            "Genera una comparación de objetivo personalizada a partir de un tiempo objetivo que puedes indicar. Los tiempos de la comparación se reparten automáticamente según el historial de segmentos, de modo que representen aproximadamente los tiempos de split para el tiempo objetivo. Como se calcula a partir del historial de segmentos, el tiempo objetivo está limitado al rango entre la suma de los mejores segmentos y la suma de los peores segmentos. La comparación solo se genera para el método de cronometraje seleccionado. Los tiempos de comparación del otro método no se modifican, así que puedes generarla de nuevo con el otro método para obtener tiempos de comparación para ambos métodos de cronometraje."
        }
        Label::CopyComparisonDescription => {
            "Copia cualquier comparación existente, incluida la mejor marca personal o cualquier otra comparación proporcionada automáticamente, como una nueva comparación personalizada. Por ejemplo, puedes usarlo para conservar la última run como comparación durante el tiempo que quieras."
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
            "No se pudo generar la comparación de objetivo. Asegúrate de indicar un tiempo válido."
        }
        Label::CopyComparisonPrompt => "Selecciona la comparación que quieres copiar:",
        Label::CopyComparisonError => {
            "No se pudo copiar la comparación. Puede que la comparación no exista."
        }
        Label::NothingToCleanUp => "No hay nada que limpiar.",
        Label::CleanPrompt => "¿Limpiar?",
        Label::Add => "Agregar",
        Label::Import => "Importar",
        Label::Generate => "Generar",
        Label::CopyAction => "Copiar",
    }
}

/// Format a UTC changelog date with the month in its full date context.
pub fn long_date(year: i32, month: u8, day: u8) -> String {
    let month = [
        "enero",
        "febrero",
        "marzo",
        "abril",
        "mayo",
        "junio",
        "julio",
        "agosto",
        "septiembre",
        "octubre",
        "noviembre",
        "diciembre",
    ][usize::from(month - 1)];
    format!("{day} de {month} de {year}")
}
