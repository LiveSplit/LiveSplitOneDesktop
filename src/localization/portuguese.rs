//! Portuguese labels for application-owned UI text.
//! Locale selection and user-provided content stay with callers.

use crate::localization::Label;

pub const fn resolve(label: Label) -> &'static str {
    match label {
        Label::Rules => "Regras",
        Label::RulesTimedWithoutLoads => {
            "As runs deste jogo são cronometradas sem tempos de carregamento."
        }
        Label::RulesTimedWithGameTime => "As runs deste jogo são cronometradas com Game Time.",
        Label::RulesRequireVideo => "As runs deste jogo exigem prova em vídeo.",
        Label::RulesTimedWithoutLoadsVideo => {
            "As runs deste jogo são cronometradas sem tempos de carregamento e exigem prova em vídeo."
        }
        Label::RulesTimedWithGameTimeVideo => {
            "As runs deste jogo são cronometradas com Game Time e exigem prova em vídeo."
        }
        Label::LoadingSpeedrunCatalogue => "A carregar jogos de Speedrun.com…",
        Label::LoadingSpeedrunGame => "A carregar detalhes do jogo de Speedrun.com…",
        Label::SpeedrunComLoadError => "Não foi possível carregar os dados de Speedrun.com.",
        Label::SpeedrunComLoadErrorRetry => {
            "Não foi possível carregar os dados de Speedrun.com. Clique para tentar novamente."
        }
        Label::RetrySpeedrunCom => "Tentar novamente",
        Label::ChooseSpeedrunGame => "Seleciona um jogo para veres as suas regras.",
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
        Label::SpeedrunComVariableTooltip => "Variável do speedrun.com específica do jogo.",
        Label::SpeedrunComIntegrationDescription => {
            "Obtém nomes de jogos, categorias, variáveis, plataformas, regiões e regras de speedrun.com."
        }

        Label::MenuFile => "Ficheiro",
        Label::MenuCloseWindow => "Fechar janela",
        Label::MenuEdit => "Editar",
        Label::MenuWindow => "Janela",
        Label::MenuAbout => "Sobre {app}",
        Label::MenuSettings => "Configurações…",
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
        Label::TheRunGgIntegration => "Integração com TheRun.gg",
        Label::TheRunGgIntegrationDescription => {
            "Integra-se ao therun.gg para rastreamento ao vivo das runs e envio automático de estatísticas. Você precisa de uma chave de upload do therun.gg para usar este recurso."
        }
        Label::TheRunGgLiveTracking => "Rastreamento ao vivo",
        Label::TheRunGgLiveTrackingDescription => {
            "Quando ativado, os dados de split ao vivo são enviados para o therun.gg após cada ação de split, permitindo o rastreamento da run em tempo real no site."
        }
        Label::TheRunGgStatsUploading => "Envio de estatísticas",
        Label::TheRunGgStatsUploadingDescription => {
            "Quando ativado, o arquivo de splits é enviado ao therun.gg após cada reset ou run concluída, sincronizando automaticamente suas runs com o site."
        }
        Label::TheRunGgSetup => "Obter chave de upload",
        Label::TheRunGgSetupFailed => {
            "Não foi possível abrir a página de configuração do therun.gg."
        }
        Label::ActivateAutoSplitter => "Ativar",
        Label::DeactivateAutoSplitter => "Desativar",
        Label::AutoSplitterWebsite => "Página web",
        Label::UseLocalAutoSplitter => "Utilizar um auto splitter local",
        Label::LocalAutoSplitterDescription => {
            "Escolhe o teu ficheiro WebAssembly. Os ficheiros locais nunca são atualizados automaticamente."
        }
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
        Label::AutoSplitter => "Divisão automática",
        Label::ChooseAutoSplitterTitle => "Escolher módulo de divisão automática",
        Label::WebAssemblyModules => "Módulos WebAssembly",
        Label::AutoSplitterPathPlaceholder => {
            "Deixe vazio para desativar ou escolha um ficheiro .wasm"
        }
        Label::AutoSplitterDefaultPlaceholder => {
            "Deixe vazio para usar o valor predefinido do módulo"
        }
        Label::ResetToDefaults => "Repor valores predefinidos",
        Label::ApplySplitsFailedTitle => "Falha ao aplicar os segmentos",
        Label::AutoSplitterFailedTitle => "Falha na divisão automática",
        Label::LoadConfiguredAutoSplitterFailed => {
            "Não foi possível carregar o módulo de divisão automática configurado nos segmentos atuais."
        }
        Label::LoadSelectedAutoSplitterFailed => {
            "Não foi possível carregar o módulo de divisão automática selecionado."
        }
        Label::UnloadAutoSplitterFailed => {
            "Não foi possível descarregar o módulo de divisão automática atual."
        }
        Label::EmptySplitsError => "Não existem segmentos.",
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
        Label::Undo => "Desfazer",
        Label::Redo => "Refazer",
        Label::Cut => "Cortar",
        Label::Copy => "Copiar",
        Label::Paste => "Colar",
        Label::Delete => "Excluir",
        Label::SelectAll => "Selecionar tudo",
        Label::Cancel => "Cancelar",
        Label::Settings => "Configurações",
        Label::Language => "Idioma",
        Label::LanguageDescription => "Define o idioma usado no aplicativo.",
        Label::Theme => "Tema",
        Label::ThemeDescription => "Define se o aplicativo usa o tema claro ou escuro.",
        Label::ThemeLightMode => "Modo Claro",
        Label::ThemeDarkMode => "Modo Escuro",
        Label::AlwaysOnTop => "Sempre no topo",
        Label::AlwaysOnTopDescription => "Mantém a janela sempre acima das outras janelas.",
        Label::SaveOnReset => "Guardar ao reiniciar",
        Label::SaveOnResetDescription => {
            "Determina se os splits devem ser guardados automaticamente ao reiniciar o temporizador."
        }
        Label::HardwareAcceleration => "Usar aceleração por hardware",
        Label::HardwareAccelerationDescription => {
            "Usa a GPU para a renderização. Desative para reduzir o uso de memória ou resolver problemas gráficos."
        }
        Label::RestartRequired => "É necessário reiniciar",
        Label::GeneralHeading => "Geral",
        Label::HotkeysHeading => "Teclas de atalho",
        Label::InvalidHotkeyTitle => "Atalho inválido",
        Label::InvalidHotkeyDescription => "Não foi possível analisar um ou mais atalhos.",
        Label::EnableGlobalHotkeys => "Ativar teclas de atalho globais...",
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
        Label::SaveSettingsFailedTitle => "Falha ao guardar as configurações",
        Label::SaveSettingsFailedDescription => {
            "As alterações estão ativas nesta sessão, mas não foi possível guardá-las. Corrija o problema abaixo e tente novamente."
        }
        Label::LoadSettingsFailedTitle => "Não foi possível carregar as configurações",
        Label::LoadSettingsFailedDescription => {
            "O temporizador utiliza as configurações predefinidas nesta sessão. O ficheiro de configurações original foi preservado e não será substituído."
        }
        Label::SettingsRecoveryRequired => {
            "Repare ou mova o ficheiro de configurações indicado abaixo e reinicie a aplicação antes de guardar as preferências."
        }
        Label::MainWindowTitle => "LiveSplit One",
        Label::About => "Sobre",
        Label::AboutVersionPrefix => "Versão:",
        Label::AboutDescription => {
            "LiveSplit One é uma versão multiplataforma do LiveSplit, o timer elegante e altamente personalizável para speedrunners."
        }
        Label::OpenBrowserFailedTitle => "Falha ao abrir o navegador",
        Label::AboutViewSource => "Ver código-fonte no GitHub",
        Label::SettingsWindowTitle => "Configurações",
        Label::LayoutEditorTitle => "Editor de layout",
        Label::SplitsEditorTitle => "Editor de splits",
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
            "Variável personalizada definida por si. Pode ser mostrada no componente de texto."
        }
        Label::Splits => "Splits",
        Label::Layout => "Layout",
        Label::Edit => "Editar...",
        Label::New => "Novo",
        Label::Open => "Abrir...",
        Label::Save => "Guardar",
        Label::SaveAs => "Guardar como...",
        Label::OpenSplitsTitle => "Abrir splits",
        Label::OpenLayoutTitle => "Abrir Layout",
        Label::SaveSplitsTitle => "Guardar Splits",
        Label::SaveLayoutTitle => "Guardar Layout",
        Label::OpenSplitsFailedTitle => "Falha ao abrir Splits",
        Label::OpenLayoutFailedTitle => "Falha ao abrir Layout",
        Label::SaveSplitsFailedTitle => "Falha ao guardar Splits",
        Label::SaveLayoutFailedTitle => "Falha ao guardar Layout",
        Label::UpdateTimesQuestionTitle => "Atualizar tempos?",
        Label::UpdateTimesQuestionDescription => {
            "Bateste alguns dos teus melhores tempos. Queres atualizá-los?"
        }
        Label::SaveSplitsQuestionTitle => "Guardar splits?",
        Label::SaveSplitsQuestionDescription => {
            "Os teus splits foram atualizados, mas ainda não foram guardados. Queres guardá-los agora?"
        }
        Label::SaveLayoutQuestionTitle => "Guardar layout?",
        Label::SaveLayoutQuestionDescription => {
            "O teu layout foi atualizado, mas ainda não foi guardado. Queres guardá-lo agora?"
        }
        Label::LiveSplitSplits => "LiveSplit Splits",
        Label::LiveSplitLayouts => "LiveSplit Layout",
        Label::LiveSplitOneLayouts => "LiveSplit One Layout",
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
            "Variáveis personalizadas podem ser definidas na aba Variáveis ao editar splits. Variáveis personalizadas adicionais podem ser fornecidas automaticamente por auto splitters."
        }
        Label::Text => "Texto",
        Label::Timer => "Temporizador",
        Label::DetailedTimer => "Temporizador detalhado",
        Label::SegmentTime => "Tempo do segmento",
        Label::TotalPlaytime => "Tempo total de jogo",
        Label::CurrentPace => "Ritmo atual",
        Label::Delta => "Diferença",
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
        Label::SetSegmentIcon => "Definir ícone",
        Label::RemoveSegmentIcon => "Remover ícone",
        Label::SetIcon => "Definir ícone",
        Label::RemoveIcon => "Remover ícone",
        Label::ChooseGameIconTitle => "Escolher ícone do jogo",
        Label::ChooseSegmentIconTitle => "Escolher ícone do segmento",
        Label::NoGameIcon => "O jogo não tem ícone.",
        Label::Current => "Atual:",
        Label::ComparisonNameInvalidOrExists => "O nome da comparação é inválido ou já existe.",
        Label::Game => "Jogo",
        Label::GameName => "Nome do jogo",
        Label::Category => "Categoria",
        Label::CategoryName => "Nome da categoria",
        Label::StartTimerAt => "Iniciar temporizador em",
        Label::Attempts => "Tentativas",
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
        Label::Brightness => "Brilho",
        Label::Opacity => "Opacidade",
        Label::Blur => "Desfoque",
        Label::Normal => "Normal",
        Label::Italic => "Itálico",
        Label::Transparent => "Transparente",
        Label::Plain => "Sólido",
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
        Label::ChooseImage => "Escolher imagem...",
        Label::ChangeImage => "Alterar imagem...",
        Label::FailedToOpenImageTitle => "Falha ao abrir a imagem",
        Label::ChooseBackgroundImageTitle => "Escolher imagem de fundo",
        Label::SplitTime => "Tempo do split",
        Label::BestSegment => "Melhor segmento",
        Label::SegmentName => "Nome do segmento",
        Label::Icon => "Ícone",
        Label::IconDisplayModeHidden => "Oculto",
        Label::IconDisplayModeBothRows => "Ambas as linhas",
        Label::IconDisplayModeFirstRow => "Primeira linha",
        Label::CopySuffix => "Cópia",
        Label::HotkeyAlreadyInUseDescription => {
            "Essa tecla de atalho já está atribuída a outra ação."
        }
        Label::MoveComponent => "Mover componente",
        Label::ApplySettingsControls => "Aplicar controlos das definições",
        Label::Primary => "Principal",
        Label::Timers => "Temporizadores",
        Label::TimeAnalysis => "Análise do tempo",
        Label::LayoutStructure => "Estrutura do layout",
        Label::RemoveComparison => "Remover comparação",
        Label::IncreaseValue => "Aumentar valor",
        Label::DecreaseValue => "Diminuir valor",
        Label::ShowSuggestions => "Mostrar sugestões",
        Label::ClearHotkey => "Limpar tecla de atalho",
        Label::HotkeyButtonTooltip => {
            "Clique para gravar uma tecla de atalho. As teclas de atalho globais são suportadas. A gravação de botões do comando ainda não está implementada."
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
        Label::GradientColor => "Cor do gradiente",
        Label::GradientSecondaryColor => "Cor secundária do gradiente",
        Label::ListGradientPrimaryColor => "Cor primária do gradiente da lista",
        Label::ListGradientSecondaryColor => "Cor secundária do gradiente da lista",
        Label::DeltaGradientPrimaryColor => "Cor primária do gradiente delta",
        Label::DeltaGradientSecondaryColor => "Cor secundária do gradiente delta",
        Label::BackgroundPrimaryColor => "Cor primária do fundo",
        Label::BackgroundSecondaryColor => "Cor secundária do fundo",
        Label::DeltaPlain => "Delta simples",
        Label::DeltaVertical => "Delta vertical",
        Label::DeltaHorizontal => "Delta horizontal",
        Label::ComparisonsMenu => "Comparações...",
        Label::CleaningMenu => "Limpeza…",
        Label::ClearOnlyHistory => "Limpar apenas histórico",
        Label::ClearOnlyHistoryDescription => {
            "Os splits guardam todo o histórico de runs. Pode limpar o histórico sem afetar o PB, melhores segmentos e comparações."
        }
        Label::ClearAllTimes => "Limpar todos os tempos",
        Label::ClearAllTimesDescription => {
            "Remove todos os tempos e histórico, deixando os splits vazios."
        }
        Label::CleanSumOfBest => "Limpar soma dos melhores",
        Label::CleanSumOfBestDescription => {
            "Permite remover problemas no histórico de segmentos que tornam a soma dos melhores segmentos imprecisa."
        }
        Label::AddComparison => "Adicionar comparação",
        Label::AddComparisonDescription => {
            "Adiciona uma comparação personalizada onde pode guardar tempos."
        }
        Label::ImportComparison => "Importar comparação",
        Label::ImportComparisonDescription => {
            "Importa o Personal Best de um ficheiro de splits como comparação."
        }
        Label::GenerateGoalComparison => "Gerar comparação de objetivo",
        Label::GenerateGoalComparisonDescription => {
            "Gera uma comparação de objetivo com base num tempo alvo."
        }
        Label::CopyComparisonDescription => {
            "Copia uma comparação existente como nova comparação personalizada."
        }
        Label::AddComparisonPrompt => "Especifique o nome da comparação que pretende adicionar:",
        Label::ComparisonAddError => {
            "Não foi possível adicionar a comparação. Pode ser duplicada ou reservada."
        }
        Label::ImportComparisonPrompt => "Especifique o nome da comparação que pretende importar:",
        Label::GenerateGoalComparisonPrompt => "Especifique o tempo que pretende alcançar:",
        Label::GenerateGoalComparisonError => {
            "Falha ao gerar a comparação de objetivo. Indique um tempo válido."
        }
        Label::CopyComparisonPrompt => "Especifique o nome da comparação que pretende copiar:",
        Label::CopyComparisonError => {
            "Falha ao copiar a comparação. A comparação pode não existir."
        }
        Label::NothingToCleanUp => "Não há nada para limpar.",
        Label::CleanPrompt => "Limpar?",
        Label::Add => "Adicionar",
        Label::Import => "Importar",
        Label::Generate => "Gerar",
        Label::CopyAction => "Copiar",
    }
}
