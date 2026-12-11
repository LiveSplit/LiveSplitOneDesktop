//! Portuguese labels for application-owned UI text.
//! Locale selection and user-provided content stay with callers.

use crate::localization::Label;

pub const fn resolve(label: Label) -> &'static str {
    match label {
        Label::Rules => "Regras",
        Label::RulesTimedWithoutLoads => {
            "As runs deste jogo são cronometradas sem tempos de carregamento."
        }
        Label::RulesTimedWithGameTime => "As runs deste jogo são cronometradas com tempo de jogo.",
        Label::RulesRequireVideo => "As runs deste jogo exigem prova em vídeo.",
        Label::RulesTimedWithoutLoadsVideo => {
            "As runs deste jogo são cronometradas sem tempos de carregamento e exigem prova em vídeo."
        }
        Label::RulesTimedWithGameTimeVideo => {
            "As runs deste jogo são cronometradas com tempo de jogo e exigem prova em vídeo."
        }
        Label::LoadingSpeedrunCatalogue => "A carregar jogos de Speedrun.com…",
        Label::LoadingSpeedrunGame => "A carregar detalhes do jogo de Speedrun.com…",
        Label::SpeedrunComLoadError => "Não foi possível carregar os dados de Speedrun.com.",
        Label::SpeedrunComLoadErrorRetry => {
            "Não foi possível carregar os dados de Speedrun.com. Clique para tentar novamente."
        }
        Label::RetrySpeedrunCom => "Tentar novamente",
        Label::ChooseSpeedrunGame => "Selecione um jogo para ver as respetivas regras.",
        Label::SpeedrunGameNotFound => "Este jogo não foi encontrado em Speedrun.com.",
        Label::NoSpeedrunRules => "Não há regras disponíveis para esta categoria.",
        Label::LoadingRuleImages => "A carregar imagens das regras…",
        Label::RuleImagesError => "Não foi possível carregar algumas imagens das regras.",
        Label::OpenRulesLinkError => "Não foi possível abrir a ligação.",
        Label::SpeedrunComIntegration => "Integração com Speedrun.com",
        Label::Region => "Região",
        Label::RegionDescription => "A região do jogo que está a ser jogado.",
        Label::Platform => "Plataforma",
        Label::PlatformDescription => "A plataforma onde o jogo é jogado.",
        Label::UsesEmulator => "Usa emulador",
        Label::UsesEmulatorDescription => "Se é usado um emulador para jogar.",
        Label::SpeedrunComVariableTooltip => "Variável de Speedrun.com específica do jogo.",
        Label::SpeedrunComIntegrationDescription => {
            "Obtém nomes de jogos, categorias, variáveis, plataformas, regiões e regras de Speedrun.com."
        }

        Label::MenuFile => "Ficheiro",
        Label::MenuCloseWindow => "Fechar janela",
        Label::MenuEdit => "Editar",
        Label::MenuWindow => "Janela",
        Label::MenuAbout => "Sobre {app}",
        Label::MenuSettings => "Definições…",
        Label::MenuQuit => "Sair de {app}",
        Label::MenuHide => "Ocultar {app}",
        Label::MenuHideOthers => "Ocultar outras",
        Label::MenuShowAll => "Mostrar tudo",
        Label::MenuServices => "Serviços",
        Label::MenuMinimize => "Minimizar",
        Label::MenuZoom => "Ampliar/reduzir",
        Label::MenuBringAllToFront => "Trazer tudo para a frente",

        Label::TheRunGgUploadKeyDescription => {
            "A chave de upload permite que o LiveSplit One envie dados das runs para a sua conta therun.gg. Utilize a ligação ao lado deste campo para obter a chave."
        }
        Label::TheRunGgUploadKey => "Chave de upload",
        Label::ShowText => "Mostrar texto",
        Label::HideText => "Ocultar texto",
        Label::TheRunGgIntegration => "Integração com therun.gg",
        Label::TheRunGgIntegrationDescription => {
            "Integra-se com o therun.gg para acompanhamento em direto das runs e envio automático de estatísticas. Precisa de uma chave de upload do therun.gg para utilizar esta funcionalidade."
        }
        Label::TheRunGgLiveTracking => "Acompanhamento em direto",
        Label::TheRunGgLiveTrackingDescription => {
            "Quando ativado, os dados de split em direto são enviados para o therun.gg após cada ação de split, permitindo acompanhar a run em direto no site."
        }
        Label::TheRunGgStatsUploading => "Envio de estatísticas",
        Label::TheRunGgStatsUploadingDescription => {
            "Quando ativado, o ficheiro de splits é enviado para o therun.gg após cada reinício ou run concluída, sincronizando automaticamente as suas runs com o site."
        }
        Label::TheRunGgSetup => "Obter chave de upload",
        Label::TheRunGgSetupFailed => {
            "Não foi possível abrir a página de configuração do therun.gg."
        }
        Label::ActivateAutoSplitter => "Ativar",
        Label::DeactivateAutoSplitter => "Desativar",
        Label::AutoSplitterWebsite => "Página web",
        Label::UseLocalAutoSplitter => "Utilizar um auto splitter local",
        Label::AutoSplitterUsingCached => {
            "A atualização falhou. Será utilizado o auto splitter já instalado."
        }
        Label::AutoSplitterWebsiteFailed => "Não foi possível abrir a página web do auto splitter.",
        Label::NoCompatibleAutoSplitters => {
            "Não há nenhum auto splitter compatível disponível para este jogo."
        }
        Label::LoadAutoSplitterCatalog => "Tentar novamente",
        Label::LoadingAutoSplitterCatalog => "A procurar um auto splitter…",
        Label::InstallingAutoSplitter => "A ativar o auto splitter…",
        Label::InvalidAutoSplitterDownload => "O ficheiro transferido não é um módulo WebAssembly.",
        Label::AutoSplitterDataDirectoryUnavailable => {
            "Não foi possível encontrar a pasta de dados da aplicação."
        }
        Label::InvalidAutoSplitterCatalog => {
            "A lista de auto splitters está incompleta ou é inválida."
        }
        Label::AutoSplitterCatalogFailed => "Não foi possível carregar a lista de auto splitters.",
        Label::AutoSplitter => "Auto splitter",
        Label::AutoSplitterMenu => "Auto splitter…",
        Label::Apply => "Aplicar",
        Label::ChooseAutoSplitterTitle => "Escolher auto splitter",
        Label::WebAssemblyModules => "Módulos WebAssembly",
        Label::AutoSplitterPathPlaceholder => {
            "Deixe vazio para desativar ou escolha um ficheiro .wasm"
        }
        Label::AutoSplitterDefaultPlaceholder => {
            "Deixe vazio para usar o valor predefinido do auto splitter"
        }
        Label::ExpandSection => "Expandir",
        Label::CollapseSection => "Recolher",
        Label::EnableAll => "Ativar tudo",
        Label::DisableAll => "Desativar tudo",
        Label::ResetToDefaults => "Repor valores predefinidos",
        Label::ApplySplitsFailedTitle => "Falha ao aplicar os splits",
        Label::AutoSplitterFailedTitle => "Falha do auto splitter",
        Label::LoadConfiguredAutoSplitterFailed => {
            "Não foi possível carregar o auto splitter configurado nos splits atuais."
        }
        Label::LoadSelectedAutoSplitterFailed => {
            "Não foi possível carregar o auto splitter selecionado."
        }
        Label::UnloadAutoSplitterFailed => "Não foi possível descarregar o auto splitter atual.",
        Label::EmptySplitsError => "Os splits não contêm nenhum segmento.",
        Label::SelectOption => "Selecione uma opção",
        Label::FileTypePattern => "Ficheiros {type}",
        Label::AudioFiles => "Ficheiros de áudio",
        Label::VideoFiles => "Ficheiros de vídeo",
        Label::TextFiles => "Ficheiros de texto",
        Label::FontFiles => "Ficheiros de tipos de letra",
        Label::Files => "Ficheiros",
        Label::CreateGroup => "Criar grupo",
        Label::RemoveGroup => "Remover grupo",
        Label::SubsplitDisplayModeFlat => "Plano",
        Label::SubsplitDisplayModeCurrentGroupExpanded => "Grupo atual expandido",
        Label::SubsplitDisplayModeAllGroupsExpanded => "Todos os grupos expandidos",

        Label::Yes => "Sim",
        Label::No => "Não",
        Label::Ok => "OK",
        Label::Undo => "Anular",
        Label::Redo => "Repetir",
        Label::Cut => "Cortar",
        Label::OpenLink => "Abrir ligação",
        Label::CopyLinkAddress => "Copiar endereço da ligação",
        Label::Copy => "Copiar",
        Label::Paste => "Colar",
        Label::Delete => "Eliminar",
        Label::SelectAll => "Selecionar tudo",
        Label::Back => "Voltar",
        Label::Forward => "Avançar",
        Label::HistoryEmpty => "Sem histórico de navegação.",
        Label::HistoryBack => "É possível voltar atrás.",
        Label::HistoryForward => "É possível avançar.",
        Label::HistoryBoth => "É possível voltar atrás ou avançar.",
        Label::Cancel => "Cancelar",
        Label::Settings => "Definições",
        Label::Language => "Idioma",
        Label::LanguageDescription => "Define o idioma utilizado na aplicação.",
        Label::Theme => "Tema",
        Label::ThemeDescription => "Define se a aplicação utiliza o tema claro ou escuro.",
        Label::ThemeLightMode => "Modo claro",
        Label::ThemeDarkMode => "Modo escuro",
        Label::AlwaysOnTop => "Sempre no topo",
        Label::AlwaysOnTopDescription => "Mantém a janela sempre acima das outras janelas.",
        Label::SaveOnReset => "Guardar ao reiniciar",
        Label::SaveOnResetDescription => {
            "Determina se os splits devem ser guardados automaticamente ao reiniciar o temporizador."
        }
        Label::HardwareAcceleration => "Usar aceleração por hardware",
        Label::HardwareAccelerationDescription => {
            "Utiliza a GPU para a renderização. Desative para reduzir a utilização de memória ou resolver problemas gráficos."
        }
        Label::RestartQuestionTitle => "Reiniciar o LiveSplit One agora?",
        Label::RestartQuestionDescription => {
            "A alteração à aceleração por hardware terá efeito da próxima vez que iniciar o LiveSplit One."
        }
        Label::RestartNow => "Reiniciar agora",
        Label::Later => "Mais tarde",
        Label::RestartFailed => {
            "Não foi possível reiniciar o LiveSplit One. Volte a abrir a aplicação."
        }
        Label::GeneralHeading => "Geral",
        Label::HotkeysHeading => "Teclas de atalho",
        Label::InvalidHotkeyTitle => "Atalho inválido",
        Label::InvalidHotkeyDescription => "Não foi possível analisar um ou mais atalhos.",
        Label::EnableGlobalHotkeys => "Ativar teclas de atalho globais…",
        Label::HotkeyInputMonitoringRequired => {
            "Permita a monitorização do teclado nas Definições do Sistema do macOS para ativar as teclas de atalho globais. Pode continuar a utilizar os controlos do temporizador."
        }
        Label::HotkeyAccessibilityRequired => {
            "Permita o acesso de acessibilidade nas Definições do Sistema do macOS para ativar as teclas de atalho globais. Pode continuar a utilizar os controlos do temporizador."
        }
        Label::HotkeyPermissionRetryHelp => {
            "As teclas de atalho globais estão indisponíveis. Utilize o botão abaixo para conceder acesso ou tentar novamente. As outras definições podem continuar a ser guardadas."
        }
        Label::HotkeysUnavailableTitle => "Teclas de atalho globais indisponíveis",
        Label::HotkeysUnavailableDescription => {
            "As teclas de atalho globais estão indisponíveis. Pode continuar a utilizar os controlos do temporizador."
        }
        Label::ApplyHotkeysFailedTitle => "Falha ao aplicar atalhos",
        Label::SaveSettingsFailedTitle => "Falha ao guardar as definições",
        Label::SaveSettingsFailedDescription => {
            "As alterações estão ativas nesta sessão, mas não foi possível guardá-las. Corrija o problema abaixo e tente novamente."
        }
        Label::LoadSettingsFailedTitle => "Não foi possível carregar as definições",
        Label::LoadSettingsFailedDescription => {
            "O temporizador utiliza as definições predefinidas nesta sessão. O ficheiro de definições original foi preservado e não será substituído."
        }
        Label::SettingsRecoveryRequired => {
            "Repare ou mova o ficheiro de definições indicado abaixo e reinicie a aplicação antes de guardar as preferências."
        }
        Label::MainWindowTitle => "LiveSplit One",
        Label::TimerMenu => "Menu do temporizador",
        Label::About => "Sobre",
        Label::AboutVersionPrefix => "Versão:",
        Label::AboutDescription => {
            "LiveSplit One é uma versão multiplataforma do LiveSplit, o temporizador elegante e altamente personalizável para speedrunners."
        }
        Label::OpenBrowserFailedTitle => "Falha ao abrir o navegador",
        Label::AboutViewSource => "Ver código-fonte no GitHub",
        Label::AboutRecentChanges => "Alterações recentes",
        Label::AboutContributors => "Contribuidores",
        Label::SettingsWindowTitle => "Definições",
        Label::LayoutEditorTitle => "Editor de layout",
        Label::SplitsEditorTitle => "Editor de splits",
        Label::RunDetails => "Detalhes da run",
        Label::RegionLandmarkType => "região",
        Label::EditorActions => "Ações do editor",
        Label::EditWhileRunningError => {
            "Não é possível editar os splits enquanto o temporizador estiver a correr."
        }
        Label::StartTimer => "Iniciar temporizador",
        Label::Split => "Split",
        Label::Pause => "Pausar",
        Label::Resume => "Retomar",
        Label::UndoSplit => "Desfazer split",
        Label::Reset => "Reiniciar",
        Label::UndoAllPauses => "Desfazer todas as pausas",
        Label::SkipSplit => "Ignorar split",
        Label::CompareAgainst => "Comparar com",
        Label::RealTime => "Tempo real",
        Label::GameTime => "Tempo de jogo",
        Label::Variables => "Variáveis",
        Label::AddVariable => "Adicionar variável",
        Label::NoVariables => "Atualmente não existem variáveis personalizadas para este jogo.",
        Label::AddVariablePrompt => {
            "Especifique o nome da variável personalizada que pretende adicionar:"
        }
        Label::CustomVariableTooltip => {
            "Variável personalizada definida por si. Pode ser mostrada com o componente Texto."
        }
        Label::Splits => "Splits",
        Label::Layout => "Layout",
        Label::IgnoreMouseWhileRunning => "Ignorar o rato durante a execução",
        Label::IgnoreMouseWhileRunningDescription => {
            "A janela do temporizador ignora a entrada do rato enquanto o temporizador está a correr."
        }
        Label::Edit => "Editar…",
        Label::New => "Novo",
        Label::Open => "Abrir…",
        Label::OpenSubmenu => "Abrir",
        Label::FromFile => "Do ficheiro…",
        Label::Save => "Guardar",
        Label::SaveAs => "Guardar como…",
        Label::OpenSplitsTitle => "Abrir splits",
        Label::OpenLayoutTitle => "Abrir layout",
        Label::SaveSplitsTitle => "Guardar splits",
        Label::SaveLayoutTitle => "Guardar layout",
        Label::OpenSplitsFailedTitle => "Falha ao abrir os splits",
        Label::OpenLayoutFailedTitle => "Falha ao abrir o layout",
        Label::FileSavedAsDifferentType => {
            "Este ficheiro acabou de ser guardado como um documento de outro tipo."
        }
        Label::SaveSplitsFailedTitle => "Falha ao guardar os splits",
        Label::SaveLayoutFailedTitle => "Falha ao guardar o layout",
        Label::UpdateTimesQuestionTitle => "Atualizar tempos?",
        Label::UpdateTimesQuestionDescription => {
            "Bateu alguns dos seus melhores tempos. Pretende atualizá-los?"
        }
        Label::SaveSplitsQuestionTitle => "Guardar splits?",
        Label::SaveSplitsQuestionDescription => {
            "Os seus splits foram atualizados, mas ainda não foram guardados. Pretende guardá-los agora?"
        }
        Label::SaveLayoutQuestionTitle => "Guardar layout?",
        Label::SaveLayoutQuestionDescription => {
            "O seu layout foi atualizado, mas ainda não foi guardado. Pretende guardá-lo agora?"
        }
        Label::LiveSplitSplits => "Splits do LiveSplit",
        Label::LiveSplitLayouts => "Layouts do LiveSplit",
        Label::LiveSplitOneLayouts => "Layouts do LiveSplit One",
        Label::AllFiles => "Todos os ficheiros",
        Label::Exit => "Sair",
        Label::AddComponent => "Adicionar componente",
        Label::RemoveComponent => "Remover componente",
        Label::DuplicateComponent => "Duplicar componente",
        Label::MoveComponentUp => "Mover componente para cima",
        Label::MoveComponentDown => "Mover componente para baixo",
        Label::Component => "Componente",
        Label::Title => "Título",
        Label::Graph => "Gráfico",
        Label::CurrentComparison => "Comparação atual",
        Label::CustomVariableNoneAvailable => "Não há variáveis disponíveis",
        Label::CustomVariableNoneAvailableTooltip => {
            "As variáveis personalizadas podem ser definidas no separador Variáveis ao editar os splits. Os auto splitters também podem fornecer automaticamente variáveis personalizadas adicionais."
        }
        Label::Text => "Texto",
        Label::Timer => "Temporizador",
        Label::DetailedTimer => "Temporizador detalhado",
        Label::SegmentTime => "Tempo do segmento",
        Label::TotalPlaytime => "Tempo total de jogo",
        Label::CurrentPace => "Ritmo atual",
        Label::Delta => "Delta",
        Label::PbChance => "Probabilidade de PB",
        Label::PossibleTimeSave => "Poupança de tempo possível",
        Label::PreviousSegment => "Segmento anterior",
        Label::SumOfBest => "Soma dos melhores",
        Label::Row => "Linha",
        Label::Column => "Coluna",
        Label::Carousel => "Carrossel",
        Label::BlankSpace => "Espaço em branco",
        Label::Separator => "Separador",
        Label::Rename => "Renomear",
        Label::RenameComparison => "Renomear comparação",
        Label::CopyComparison => "Copiar comparação",
        Label::InsertAbove => "Inserir acima",
        Label::InsertBelow => "Inserir abaixo",
        Label::RemoveSegment => "Remover segmento",
        Label::MoveUp => "Mover para cima",
        Label::MoveDown => "Mover para baixo",
        Label::SetSegmentIcon => "Definir ícone do segmento",
        Label::RemoveSegmentIcon => "Remover ícone do segmento",
        Label::SetIcon => "Definir ícone",
        Label::RemoveIcon => "Remover ícone",
        Label::ChooseGameIconTitle => "Escolher ícone do jogo",
        Label::ChooseSegmentIconTitle => "Escolher ícone do segmento",
        Label::NoGameIcon => "Sem ícone do jogo",
        Label::Current => "Atual:",
        Label::ComparisonNameInvalidOrExists => "O nome da comparação é inválido ou já existe.",
        Label::Game => "Jogo",
        Label::Category => "Categoria",
        Label::StartTimerAt => "Iniciar temporizador em",
        Label::Attempts => "Tentativas",
        Label::InvalidTimerOffset => "Introduza um tempo inicial, por exemplo -0:05.",
        Label::InvalidAttemptCount => "Introduza um número inteiro entre 0 e 4294967295.",
        Label::EnterInteger => "Introduza um número inteiro.",
        Label::EnterUnsignedInteger => "Introduza zero ou um número inteiro positivo.",
        Label::EnterSmallerInteger => "Introduza um número inteiro menor.",
        Label::EnterLargerInteger => "Introduza um número inteiro maior.",
        Label::InvalidSegmentTime => {
            "Introduza um tempo igual ou superior a zero ou deixe o campo vazio."
        }
        Label::NewName => "Novo nome",
        Label::ComparisonName => "Nome da comparação",
        Label::NoSettingsAvailable => "Não há definições disponíveis para a seleção atual.",
        Label::Automatic => "Automático",
        Label::Auto => "Auto",
        Label::Left => "Esquerda",
        Label::Center => "Centro",
        Label::Style => "Estilo",
        Label::Weight => "Peso",
        Label::Stretch => "Alongamento",
        Label::PercentSuffix => "\u{a0}%",
        Label::NotSpecified => "Não especificada",
        Label::CustomColor => "Cor personalizada",
        Label::DefaultFont => "Tipo de letra predefinido",
        Label::CustomFont => "Tipo de letra personalizado",
        Label::FontPreview => "Pré-visualização do tipo de letra",
        Label::FontVariantUnavailable => {
            "Esta família de tipos de letra não inclui uma variante correspondente."
        }
        Label::ImagePreview => "Pré-visualização da imagem",
        Label::ImagePreviewUnavailable => "Pré-visualização da imagem indisponível",
        Label::Brightness => "Brilho",
        Label::Opacity => "Opacidade",
        Label::ColorPink => "Rosa",
        Label::ColorPurple => "Roxo",
        Label::ColorDeepPurple => "Roxo escuro",
        Label::ColorIndigo => "Índigo",
        Label::ColorLightBlue => "Azul claro",
        Label::ColorCyan => "Ciano",
        Label::ColorTeal => "Verde-azulado",
        Label::ColorLightGreen => "Verde claro",
        Label::ColorLime => "Verde-lima",
        Label::ColorYellow => "Amarelo",
        Label::ColorAmber => "Âmbar",
        Label::ColorOrange => "Laranja",
        Label::ColorDeepOrange => "Laranja escuro",
        Label::ColorBrown => "Castanho",
        Label::ColorGrey => "Cinzento",
        Label::ColorBlueGrey => "Cinzento azulado",
        Label::ColorBlack => "Preto",
        Label::ColorWhite => "Branco",
        Label::ColorRed => "Vermelho",
        Label::ColorGreen => "Verde",
        Label::ColorBlue => "Azul",
        Label::ColorHue => "Matiz",
        Label::ColorSaturation => "Saturação",
        Label::ColorAlpha => "Alfa",
        Label::ColorValue => "Valor",
        Label::ColorHexCode => "Hexadecimal",
        Label::InvalidHexColor => {
            "Introduza três ou seis dígitos hexadecimais, por exemplo #F80 ou #FF8800."
        }
        Label::ColorChannelRange => "Introduza um número entre 0 e {max}.",
        Label::ColorCopied => "Cor copiada para a área de transferência",
        Label::CopyColor => "Copiar a cor para a área de transferência",
        Label::PickScreenColor => "Recolher uma cor do ecrã",
        Label::ColorFormat => "Formato de cor",
        Label::Blur => "Desfoque",
        Label::Normal => "Normal",
        Label::Italic => "Itálico",
        Label::GradientFill => "Gradiente",
        Label::RotateClockwise => "Rodar no sentido horário",
        Label::RotateCounterclockwise => "Rodar no sentido anti-horário",
        Label::StartColor => "Cor inicial",
        Label::EndColor => "Cor final",
        Label::SwapColors => "Trocar cores",
        Label::Transparent => "Transparente",
        Label::Plain => "Uniforme",
        Label::Vertical => "Vertical",
        Label::Horizontal => "Horizontal",
        Label::Alternating => "Alternado",
        Label::Image => "Imagem",
        Label::Seconds => "Segundos",
        Label::Tenths => "Décimos",
        Label::Hundredths => "Centésimos",
        Label::Milliseconds => "Milissegundos",
        Label::Time => "Tempo",
        Label::Variable => "Variável",
        Label::Empty => "Vazio",
        Label::ComparisonTime => "Tempo de comparação",
        Label::ComparisonSegmentTime => "Tempo de segmento de comparação",
        Label::DontUpdate => "Não atualizar",
        Label::OnStartingSegment => "Ao iniciar o segmento",
        Label::Contextual => "Contextual",
        Label::OnEndingSegment => "Ao terminar o segmento",
        Label::FontFamilyPlaceholder => "Família da fonte",
        Label::ChooseImage => "Escolher imagem…",
        Label::ChangeImage => "Alterar imagem…",
        Label::FailedToOpenImageTitle => "Falha ao abrir a imagem",
        Label::FileChooserFailedTitle => "Falha ao mostrar o seletor de ficheiros",
        Label::FileFormat => "Formato:",
        Label::FileChooserUnavailable => "Não foi possível abrir o seletor de ficheiros.",
        Label::FileChooserInterrupted => "O seletor de ficheiros fechou sem devolver um ficheiro.",
        Label::FileChooserNotLocal => "O ficheiro escolhido não está guardado neste computador.",
        Label::ChooseBackgroundImageTitle => "Escolher imagem de fundo",
        Label::SplitTime => "Tempo do split",
        Label::BestSegment => "Melhor segmento",
        Label::SegmentName => "Nome do segmento",
        Label::GroupName => "Nome do grupo",
        Label::NumberedRow => "Linha {number}",
        Label::Icon => "Ícone",
        Label::IconDisplayModeHidden => "Oculto",
        Label::IconDisplayModeBothRows => "Ambas as linhas",
        Label::IconDisplayModeFirstRow => "Primeira linha",
        Label::CopySuffix => " Cópia",
        Label::HotkeyAlreadyInUseDescription => {
            "Essa tecla de atalho já está atribuída a outra ação."
        }
        Label::MoveComponent => "Mover componente",
        Label::ApplySettingsControls => "Aplicar controlos das definições",
        Label::MainComponents => "Componentes principais",
        Label::PaceAndComparisons => "Ritmo e comparações",
        Label::SegmentsAndStatistics => "Segmentos e estatísticas",
        Label::TextAndLayout => "Texto e layout",
        Label::ComponentTitleDescription => {
            "Mostra o nome do jogo e categoria, ícones, tentativas e número de finalizações."
        }
        Label::ComponentSplitsDescription => {
            "O componente principal dos tempos de split. Apresenta uma tabela rolável."
        }
        Label::ComponentTimerDescription => {
            "Mostra o tempo total em formato digital; a cor depende da comparação."
        }
        Label::ComponentDetailedTimerDescription => {
            "Mostra o tempo total e o tempo do segmento atual."
        }
        Label::ComponentCurrentComparisonDescription => "Mostra o nome da comparação atual.",
        Label::ComponentCurrentPaceDescription => {
            "Prevê o tempo final com base na comparação selecionada."
        }
        Label::ComponentDeltaDescription => "Mostra o avanço/atraso em relação à comparação.",
        Label::ComponentGraphDescription => {
            "Mostra o avanço/atraso em relação à comparação ao longo dos splits."
        }
        Label::ComponentPbChanceDescription => "Mostra a probabilidade de alcançar um PB.",
        Label::ComponentSegmentTimeDescription => {
            "Mostra o tempo do segmento para a comparação selecionada."
        }
        Label::ComponentPreviousSegmentDescription => {
            "Mostra o ganho/perda e a poupança potencial do segmento anterior."
        }
        Label::ComponentPossibleTimeSaveDescription => {
            "Mostra o tempo que pode ser poupado no segmento atual."
        }
        Label::ComponentSumOfBestDescription => {
            "Mostra o tempo mais rápido possível com base no histórico."
        }
        Label::ComponentTotalPlaytimeDescription => "Mostra o tempo total de jogo na categoria.",
        Label::ComponentTextDescription => {
            "Mostra textos centrais/laterais e variáveis personalizadas."
        }
        Label::ComponentBlankSpaceDescription => "Componente vazio com apenas o fundo.",
        Label::RowDescription => {
            "Uma linha de componentes dispostos horizontalmente, alterando a direção do layout para os componentes no interior."
        }
        Label::ColumnDescription => {
            "Uma coluna de componentes dispostos verticalmente, alterando a direção do layout para os componentes no interior."
        }
        Label::ComponentCarouselDescription => {
            "Mostra um componente filho por vez e alterna entre eles. Dá prioridade aos que tiveram conteúdo alterado; caso contrário, troca em um intervalo definido."
        }
        Label::ComponentSeparatorDescription => "Mostra uma linha separadora entre componentes.",
        Label::ComponentVariableDescription => {
            "Cria texto que mostra o valor da variável personalizada “{name}”."
        }
        Label::RemoveComparison => "Remover comparação",
        Label::IncreaseValue => "Aumentar valor",
        Label::DecreaseValue => "Diminuir valor",
        Label::ShowSuggestions => "Mostrar sugestões",
        Label::ClearHotkey => "Limpar tecla de atalho",
        Label::HotkeyButtonTooltip => {
            "Ative este botão e, em seguida, prima e solte a combinação de teclas pretendida. As teclas de atalho globais são suportadas. A gravação de botões do comando ainda não está implementada."
        }
        Label::Oblique => "Oblíquo",
        Label::Thin => "Fino",
        Label::ExtraLight => "Extra leve",
        Label::Light => "Leve",
        Label::SemiLight => "Semileve",
        Label::Medium => "Médio",
        Label::SemiBold => "Seminegrito",
        Label::Bold => "Negrito",
        Label::ExtraBold => "Extra negrito",
        Label::Black => "Preto",
        Label::ExtraBlack => "Extra preto",
        Label::UltraCondensed => "Ultra condensado",
        Label::ExtraCondensed => "Extra condensado",
        Label::Condensed => "Condensado",
        Label::SemiCondensed => "Semicondensado",
        Label::SemiExpanded => "Semiexpandido",
        Label::Expanded => "Expandido",
        Label::ExtraExpanded => "Extra expandido",
        Label::UltraExpanded => "Ultra expandido",
        Label::DeltaOrSplitTime => "Delta ou tempo do split",
        Label::SegmentDelta => "Delta do segmento",
        Label::SegmentDeltaOrSegmentTime => "Delta do segmento ou tempo do segmento",
        Label::DeltaPlain => "Delta uniforme",
        Label::DeltaVertical => "Delta vertical",
        Label::DeltaHorizontal => "Delta horizontal",
        Label::ComparisonsMenu => "Comparações…",
        Label::CleaningMenu => "Limpeza…",
        Label::ClearOnlyHistory => "Limpar apenas histórico",
        Label::ClearOnlyHistoryDescription => {
            "Os splits guardam o histórico completo de todas as runs, incluindo cada tempo de segmento. Esta informação é utilizada por vários componentes. Com esta opção pode limpar o histórico. O recorde pessoal, os melhores tempos de segmento e as comparações não são afetados."
        }
        Label::ClearAllTimes => "Limpar todos os tempos",
        Label::ClearAllTimesDescription => {
            "Remove todos os tempos dos splits, incluindo todo o histórico, de modo que os splits fiquem completamente vazios, como se tivessem acabado de ser criados."
        }
        Label::CleanSumOfBest => "Limpar soma dos melhores",
        Label::CleanSumOfBestDescription => {
            "Permite remover de forma interativa potenciais problemas no histórico de segmentos que levam a uma soma dos melhores segmentos imprecisa. Se ignorar um split, o tempo de segmento combinado no split seguinte pode ser mais rápido do que a soma dos melhores segmentos individuais. Esta função assinala todas essas ocorrências e permite eliminá-las individualmente se alguma parecer incorreta."
        }
        Label::AddComparison => "Adicionar comparação",
        Label::AddComparisonDescription => {
            "Adiciona uma nova comparação personalizada onde pode guardar quaisquer tempos."
        }
        Label::ImportComparison => "Importar comparação",
        Label::ImportComparisonDescription => {
            "Importa como comparação o recorde pessoal de um ficheiro de splits que indicar."
        }
        Label::GenerateGoalComparison => "Gerar comparação de objetivo",
        Label::GenerateGoalComparisonDescription => {
            "Gera uma comparação de objetivo personalizada com base num tempo alvo que pode indicar. Os tempos da comparação são distribuídos automaticamente com base no histórico de segmentos, de modo a representarem aproximadamente os tempos de split para o tempo alvo. Como é calculada a partir do histórico de segmentos, o tempo alvo está limitado ao intervalo entre a soma dos melhores segmentos e a soma dos piores segmentos. A comparação só é gerada para o método de cronometragem selecionado. Os tempos de comparação do outro método não são alterados, pelo que pode gerá-la novamente com o outro método para obter tempos de comparação para ambos os métodos de cronometragem."
        }
        Label::CopyComparisonDescription => {
            "Copia qualquer comparação existente, incluindo o recorde pessoal ou qualquer outra comparação fornecida automaticamente, como uma nova comparação personalizada. Pode, por exemplo, utilizá-la para manter a última run como comparação durante o tempo que quiser."
        }
        Label::AddComparisonPrompt => "Especifique o nome da comparação que pretende adicionar:",
        Label::ComparisonAddError => {
            "Não foi possível adicionar a comparação. O nome pode estar duplicado ou ser reservado."
        }
        Label::ImportComparisonPrompt => "Especifique o nome da comparação que pretende importar:",
        Label::GenerateGoalComparisonPrompt => "Especifique o tempo que pretende alcançar:",
        Label::GenerateGoalComparisonError => {
            "Não foi possível gerar a comparação de objetivo. Indique um tempo válido."
        }
        Label::CopyComparisonPrompt => "Selecione a comparação que pretende copiar:",
        Label::CopyComparisonError => {
            "Não foi possível copiar a comparação. A comparação pode não existir."
        }
        Label::NothingToCleanUp => "Não há nada para limpar.",
        Label::CleanPrompt => "Limpar?",
        Label::Add => "Adicionar",
        Label::Import => "Importar",
        Label::Generate => "Gerar",
        Label::CopyAction => "Copiar",
    }
}

/// Format a UTC changelog date with the month in its full date context.
pub fn long_date(year: i32, month: u8, day: u8) -> String {
    let month = [
        "janeiro",
        "fevereiro",
        "março",
        "abril",
        "maio",
        "junho",
        "julho",
        "agosto",
        "setembro",
        "outubro",
        "novembro",
        "dezembro",
    ][usize::from(month - 1)];
    format!("{day} de {month} de {year}")
}
