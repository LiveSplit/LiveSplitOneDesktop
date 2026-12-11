//! Brazilian Portuguese labels for application-owned UI text.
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
        Label::LoadingSpeedrunCatalogue => "Carregando jogos do Speedrun.com…",
        Label::LoadingSpeedrunGame => "Carregando detalhes do jogo do Speedrun.com…",
        Label::SpeedrunComLoadError => "Não foi possível carregar os dados do Speedrun.com.",
        Label::SpeedrunComLoadErrorRetry => {
            "Não foi possível carregar os dados do Speedrun.com. Clique para tentar novamente."
        }
        Label::RetrySpeedrunCom => "Tentar novamente",
        Label::ChooseSpeedrunGame => "Selecione um jogo para ver suas regras.",
        Label::SpeedrunGameNotFound => "Este jogo não foi encontrado no Speedrun.com.",
        Label::NoSpeedrunRules => "Não há regras disponíveis para esta categoria.",
        Label::LoadingRuleImages => "Carregando imagens das regras…",
        Label::RuleImagesError => "Não foi possível carregar algumas imagens das regras.",
        Label::OpenRulesLinkError => "Não foi possível abrir o link.",
        Label::SpeedrunComIntegration => "Integração com Speedrun.com",
        Label::Region => "Região",
        Label::RegionDescription => "A região do jogo que está sendo jogado.",
        Label::Platform => "Plataforma",
        Label::PlatformDescription => "A plataforma em que o jogo é jogado.",
        Label::UsesEmulator => "Usa emulador",
        Label::UsesEmulatorDescription => "Se um emulador está sendo usado para jogar.",
        Label::SpeedrunComVariableTooltip => "Variável do Speedrun.com específica do jogo.",
        Label::SpeedrunComIntegrationDescription => {
            "Consulta nomes de jogos, categorias, variáveis, plataformas, regiões e regras do Speedrun.com."
        }

        Label::MenuFile => "Arquivo",
        Label::MenuCloseWindow => "Fechar janela",
        Label::MenuEdit => "Editar",
        Label::MenuWindow => "Janela",
        Label::MenuAbout => "Sobre {app}",
        Label::MenuSettings => "Configurações…",
        Label::MenuQuit => "Encerrar {app}",
        Label::MenuHide => "Ocultar {app}",
        Label::MenuHideOthers => "Ocultar outros",
        Label::MenuShowAll => "Mostrar tudo",
        Label::MenuServices => "Serviços",
        Label::MenuMinimize => "Minimizar",
        Label::MenuZoom => "Ampliar/reduzir",
        Label::MenuBringAllToFront => "Trazer tudo para frente",

        Label::TheRunGgUploadKeyDescription => {
            "Sua chave de upload permite que o LiveSplit One envie dados das runs para sua conta therun.gg. Use o link ao lado deste campo para obter sua chave."
        }
        Label::TheRunGgUploadKey => "Chave de upload",
        Label::ShowText => "Mostrar texto",
        Label::HideText => "Ocultar texto",
        Label::TheRunGgIntegration => "Integração com therun.gg",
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
        Label::AutoSplitterWebsite => "Site",
        Label::UseLocalAutoSplitter => "Usar um auto splitter local",
        Label::AutoSplitterUsingCached => {
            "A atualização falhou. Será usado o auto splitter já instalado."
        }
        Label::AutoSplitterWebsiteFailed => "Não foi possível abrir o site do auto splitter.",
        Label::NoCompatibleAutoSplitters => {
            "Não há nenhum auto splitter compatível disponível para este jogo."
        }
        Label::LoadAutoSplitterCatalog => "Tentar novamente",
        Label::LoadingAutoSplitterCatalog => "Procurando um auto splitter…",
        Label::InstallingAutoSplitter => "Ativando auto splitter…",
        Label::InvalidAutoSplitterDownload => "O arquivo baixado não é um módulo WebAssembly.",
        Label::AutoSplitterDataDirectoryUnavailable => {
            "Não foi possível encontrar a pasta de dados do aplicativo."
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
            "Deixe vazio para desativar ou escolha um arquivo .wasm"
        }
        Label::AutoSplitterDefaultPlaceholder => {
            "Deixe vazio para usar o valor padrão do auto splitter"
        }
        Label::ExpandSection => "Expandir",
        Label::CollapseSection => "Recolher",
        Label::EnableAll => "Ativar tudo",
        Label::DisableAll => "Desativar tudo",
        Label::ResetToDefaults => "Restaurar valores padrão",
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
        Label::FileTypePattern => "Arquivos {type}",
        Label::AudioFiles => "Arquivos de áudio",
        Label::VideoFiles => "Arquivos de vídeo",
        Label::TextFiles => "Arquivos de texto",
        Label::FontFiles => "Arquivos de fontes",
        Label::Files => "Arquivos",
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
        Label::OpenLink => "Abrir link",
        Label::CopyLinkAddress => "Copiar endereço do link",
        Label::Copy => "Copiar",
        Label::Paste => "Colar",
        Label::Delete => "Excluir",
        Label::SelectAll => "Selecionar tudo",
        Label::Back => "Voltar",
        Label::Forward => "Avançar",
        Label::HistoryEmpty => "Não há histórico de navegação.",
        Label::HistoryBack => "Você pode voltar.",
        Label::HistoryForward => "Você pode avançar.",
        Label::HistoryBoth => "Você pode voltar ou avançar.",
        Label::Cancel => "Cancelar",
        Label::Settings => "Configurações",
        Label::Language => "Idioma",
        Label::LanguageDescription => "Define o idioma usado no aplicativo.",
        Label::Theme => "Tema",
        Label::ThemeDescription => "Define se o aplicativo usa o tema claro ou escuro.",
        Label::ThemeLightMode => "Modo claro",
        Label::ThemeDarkMode => "Modo escuro",
        Label::AlwaysOnTop => "Sempre no topo",
        Label::AlwaysOnTopDescription => "Mantém a janela sempre acima das outras janelas.",
        Label::SaveOnReset => "Salvar ao resetar",
        Label::SaveOnResetDescription => {
            "Determina se os splits devem ser salvos automaticamente ao resetar o cronômetro."
        }
        Label::HardwareAcceleration => "Usar aceleração por hardware",
        Label::HardwareAccelerationDescription => {
            "Usa a GPU para a renderização. Desative para reduzir o uso de memória ou resolver problemas gráficos."
        }
        Label::RestartQuestionTitle => "Reiniciar o LiveSplit One agora?",
        Label::RestartQuestionDescription => {
            "A alteração na aceleração de hardware entrará em vigor na próxima vez que o LiveSplit One for iniciado."
        }
        Label::RestartNow => "Reiniciar agora",
        Label::Later => "Mais tarde",
        Label::RestartFailed => {
            "Não foi possível reiniciar o LiveSplit One. Abra o aplicativo novamente."
        }
        Label::GeneralHeading => "Geral",
        Label::HotkeysHeading => "Teclas de atalho",
        Label::InvalidHotkeyTitle => "Atalho inválido",
        Label::InvalidHotkeyDescription => "Não foi possível analisar um ou mais atalhos.",
        Label::EnableGlobalHotkeys => "Ativar teclas de atalho globais…",
        Label::HotkeyInputMonitoringRequired => {
            "Permita o monitoramento do teclado nos Ajustes do Sistema do macOS para ativar as teclas de atalho globais. Você ainda pode usar os controles do cronômetro."
        }
        Label::HotkeyAccessibilityRequired => {
            "Permita o acesso de acessibilidade nos Ajustes do Sistema do macOS para ativar as teclas de atalho globais. Você ainda pode usar os controles do cronômetro."
        }
        Label::HotkeyPermissionRetryHelp => {
            "As teclas de atalho globais estão indisponíveis. Use o botão abaixo para conceder acesso ou tentar novamente. As outras configurações ainda podem ser salvas."
        }
        Label::HotkeysUnavailableTitle => "Teclas de atalho globais indisponíveis",
        Label::HotkeysUnavailableDescription => {
            "As teclas de atalho globais estão indisponíveis. Você ainda pode usar os controles do cronômetro."
        }
        Label::ApplyHotkeysFailedTitle => "Falha ao aplicar atalhos",
        Label::SaveSettingsFailedTitle => "Falha ao salvar as configurações",
        Label::SaveSettingsFailedDescription => {
            "Suas alterações estão ativas nesta sessão, mas não foi possível salvá-las. Corrija o problema abaixo e tente novamente."
        }
        Label::LoadSettingsFailedTitle => "Não foi possível carregar as configurações",
        Label::LoadSettingsFailedDescription => {
            "O cronômetro está usando as configurações padrão nesta sessão. O arquivo de configurações original foi preservado e não será sobrescrito."
        }
        Label::SettingsRecoveryRequired => {
            "Corrija ou mova o arquivo de configurações indicado abaixo e reinicie o aplicativo antes de salvar as preferências."
        }
        Label::MainWindowTitle => "LiveSplit One",
        Label::TimerMenu => "Menu do timer",
        Label::About => "Sobre",
        Label::AboutVersionPrefix => "Versão:",
        Label::AboutDescription => {
            "LiveSplit One é uma versão multiplataforma do LiveSplit, o cronômetro elegante e altamente personalizável para speedrunners."
        }
        Label::OpenBrowserFailedTitle => "Falha ao abrir o navegador",
        Label::AboutViewSource => "Ver código-fonte no GitHub",
        Label::AboutRecentChanges => "Alterações recentes",
        Label::AboutContributors => "Contribuidores",
        Label::SettingsWindowTitle => "Configurações",
        Label::LayoutEditorTitle => "Editor de layout",
        Label::SplitsEditorTitle => "Editor de splits",
        Label::RunDetails => "Detalhes da run",
        Label::RegionLandmarkType => "região",
        Label::EditorActions => "Ações do editor",
        Label::EditWhileRunningError => {
            "Não é possível editar os splits enquanto o cronômetro estiver em execução."
        }
        Label::StartTimer => "Iniciar cronômetro",
        Label::Split => "Split",
        Label::Pause => "Pausar",
        Label::Resume => "Retomar",
        Label::UndoSplit => "Desfazer split",
        Label::Reset => "Resetar",
        Label::UndoAllPauses => "Desfazer todas as pausas",
        Label::SkipSplit => "Pular split",
        Label::CompareAgainst => "Comparar com",
        Label::RealTime => "Tempo real",
        Label::GameTime => "Tempo de jogo",
        Label::Variables => "Variáveis",
        Label::AddVariable => "Adicionar variável",
        Label::NoVariables => "No momento não há variáveis personalizadas para este jogo.",
        Label::AddVariablePrompt => {
            "Especifique o nome da variável personalizada que deseja adicionar:"
        }
        Label::CustomVariableTooltip => {
            "Variável personalizada definida por você. Pode ser exibida com o componente Texto."
        }
        Label::Splits => "Splits",
        Label::Layout => "Layout",
        Label::IgnoreMouseWhileRunning => "Ignorar o mouse enquanto estiver em execução",
        Label::IgnoreMouseWhileRunningDescription => {
            "A janela do cronômetro ignora a entrada do mouse enquanto o cronômetro está em execução."
        }
        Label::Edit => "Editar…",
        Label::New => "Novo",
        Label::Open => "Abrir…",
        Label::OpenSubmenu => "Abrir",
        Label::FromFile => "Do arquivo…",
        Label::Save => "Salvar",
        Label::SaveAs => "Salvar como…",
        Label::OpenSplitsTitle => "Abrir splits",
        Label::OpenLayoutTitle => "Abrir layout",
        Label::SaveSplitsTitle => "Salvar splits",
        Label::SaveLayoutTitle => "Salvar layout",
        Label::OpenSplitsFailedTitle => "Falha ao abrir os splits",
        Label::OpenLayoutFailedTitle => "Falha ao abrir o layout",
        Label::FileSavedAsDifferentType => {
            "Este arquivo acabou de ser salvo como um documento de outro tipo."
        }
        Label::SaveSplitsFailedTitle => "Falha ao salvar os splits",
        Label::SaveLayoutFailedTitle => "Falha ao salvar o layout",
        Label::UpdateTimesQuestionTitle => "Atualizar tempos?",
        Label::UpdateTimesQuestionDescription => {
            "Você superou alguns dos seus melhores tempos. Deseja atualizá-los?"
        }
        Label::SaveSplitsQuestionTitle => "Salvar splits?",
        Label::SaveSplitsQuestionDescription => {
            "Seus splits foram atualizados, mas ainda não foram salvos. Deseja salvá-los agora?"
        }
        Label::SaveLayoutQuestionTitle => "Salvar layout?",
        Label::SaveLayoutQuestionDescription => {
            "Seu layout foi atualizado, mas ainda não foi salvo. Deseja salvá-lo agora?"
        }
        Label::LiveSplitSplits => "Splits do LiveSplit",
        Label::LiveSplitLayouts => "Layouts do LiveSplit",
        Label::LiveSplitOneLayouts => "Layouts do LiveSplit One",
        Label::AllFiles => "Todos os arquivos",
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
        Label::Timer => "Timer",
        Label::DetailedTimer => "Timer detalhado",
        Label::SegmentTime => "Tempo do segmento",
        Label::TotalPlaytime => "Tempo total de jogo",
        Label::CurrentPace => "Ritmo atual",
        Label::Delta => "Delta",
        Label::PbChance => "Chance de PB",
        Label::PossibleTimeSave => "Tempo possível de economizar",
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
        Label::StartTimerAt => "Iniciar cronômetro em",
        Label::Attempts => "Tentativas",
        Label::InvalidTimerOffset => "Digite um tempo inicial, por exemplo -0:05.",
        Label::InvalidAttemptCount => "Digite um número inteiro entre 0 e 4294967295.",
        Label::EnterInteger => "Digite um número inteiro.",
        Label::EnterUnsignedInteger => "Digite zero ou um número inteiro positivo.",
        Label::EnterSmallerInteger => "Digite um número inteiro menor.",
        Label::EnterLargerInteger => "Digite um número inteiro maior.",
        Label::InvalidSegmentTime => {
            "Digite um tempo maior ou igual a zero ou deixe o campo vazio."
        }
        Label::NewName => "Novo nome",
        Label::ComparisonName => "Nome da comparação",
        Label::NoSettingsAvailable => "Não há configurações disponíveis para a seleção atual.",
        Label::Automatic => "Automático",
        Label::Auto => "Auto",
        Label::Left => "Esquerda",
        Label::Center => "Centro",
        Label::Style => "Estilo",
        Label::Weight => "Peso",
        Label::Stretch => "Alongamento",
        Label::PercentSuffix => "%",
        Label::NotSpecified => "Não especificada",
        Label::CustomColor => "Cor personalizada",
        Label::DefaultFont => "Fonte padrão",
        Label::CustomFont => "Fonte personalizada",
        Label::FontPreview => "Prévia da fonte",
        Label::FontVariantUnavailable => {
            "Esta família de fontes não inclui uma variante correspondente."
        }
        Label::ImagePreview => "Prévia da imagem",
        Label::ImagePreviewUnavailable => "Prévia da imagem indisponível",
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
        Label::ColorLime => "Verde-limão",
        Label::ColorYellow => "Amarelo",
        Label::ColorAmber => "Âmbar",
        Label::ColorOrange => "Laranja",
        Label::ColorDeepOrange => "Laranja escuro",
        Label::ColorBrown => "Marrom",
        Label::ColorGrey => "Cinza",
        Label::ColorBlueGrey => "Cinza azulado",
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
            "Digite três ou seis dígitos hexadecimais, por exemplo #F80 ou #FF8800."
        }
        Label::ColorChannelRange => "Digite um número entre 0 e {max}.",
        Label::ColorCopied => "Cor copiada para a área de transferência",
        Label::CopyColor => "Copiar cor para a área de transferência",
        Label::PickScreenColor => "Selecionar uma cor da tela",
        Label::ColorFormat => "Formato de cor",
        Label::Blur => "Desfoque",
        Label::Normal => "Normal",
        Label::Italic => "Itálico",
        Label::GradientFill => "Gradiente",
        Label::RotateClockwise => "Girar no sentido horário",
        Label::RotateCounterclockwise => "Girar no sentido anti-horário",
        Label::StartColor => "Cor inicial",
        Label::EndColor => "Cor final",
        Label::SwapColors => "Inverter cores",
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
        Label::FileChooserFailedTitle => "Falha ao mostrar o seletor de arquivos",
        Label::FileFormat => "Formato:",
        Label::FileChooserUnavailable => "Não foi possível abrir o seletor de arquivos.",
        Label::FileChooserInterrupted => {
            "O seletor de arquivos foi fechado sem retornar um arquivo."
        }
        Label::FileChooserNotLocal => "O arquivo escolhido não está salvo neste computador.",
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
        Label::ApplySettingsControls => "Aplicar controles das configurações",
        Label::MainComponents => "Componentes principais",
        Label::PaceAndComparisons => "Ritmo e comparações",
        Label::SegmentsAndStatistics => "Segmentos e estatísticas",
        Label::TextAndLayout => "Texto e layout",
        Label::ComponentTitleDescription => {
            "Mostra o nome do jogo e categoria, ícones, tentativas e número de finalizações."
        }
        Label::ComponentSplitsDescription => {
            "O principal componente de tempos de split. Mostra uma tabela rolável."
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
            "Mostra o avanço/atraso em relação à comparação em todos os splits."
        }
        Label::ComponentPbChanceDescription => "Mostra a chance de obter um PB.",
        Label::ComponentSegmentTimeDescription => {
            "Mostra o tempo do segmento para a comparação selecionada."
        }
        Label::ComponentPreviousSegmentDescription => {
            "Mostra o ganho/perda e a economia potencial do segmento anterior."
        }
        Label::ComponentPossibleTimeSaveDescription => {
            "Mostra o tempo que pode ser economizado no segmento atual."
        }
        Label::ComponentSumOfBestDescription => {
            "Mostra o tempo mais rápido possível com base no histórico."
        }
        Label::ComponentTotalPlaytimeDescription => "Mostra o tempo total de jogo na categoria.",
        Label::ComponentTextDescription => {
            "Mostra textos central/esquerda/direita e variáveis personalizadas."
        }
        Label::ComponentBlankSpaceDescription => "Componente vazio com apenas o fundo.",
        Label::RowDescription => {
            "Uma linha de componentes dispostos horizontalmente, alterando a direção do layout para os componentes internos."
        }
        Label::ColumnDescription => {
            "Uma coluna de componentes dispostos verticalmente, alterando a direção do layout para os componentes internos."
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
            "Ative este botão e, em seguida, pressione e solte a combinação de teclas desejada. As teclas de atalho globais são suportadas. A gravação de botões de controle ainda não está implementada."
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
            "Os splits armazenam o histórico completo de todas as runs, incluindo cada tempo de segmento. Essas informações são usadas por vários componentes. Com esta opção você pode limpar o histórico. O recorde pessoal, os melhores tempos de segmento e as comparações não serão afetados."
        }
        Label::ClearAllTimes => "Limpar todos os tempos",
        Label::ClearAllTimesDescription => {
            "Remove todos os tempos dos splits, incluindo todo o histórico, de modo que os splits fiquem completamente vazios, como se tivessem acabado de ser criados."
        }
        Label::CleanSumOfBest => "Limpar soma dos melhores",
        Label::CleanSumOfBestDescription => {
            "Permite remover de forma interativa possíveis problemas no histórico dos segmentos que deixam a soma dos melhores segmentos imprecisa. Se você pular um split, o tempo de segmento combinado no split seguinte pode ser mais rápido do que a soma dos melhores segmentos individuais. Esta função aponta todas essas ocorrências e permite excluí-las individualmente se alguma parecer incorreta."
        }
        Label::AddComparison => "Adicionar comparação",
        Label::AddComparisonDescription => {
            "Adiciona uma nova comparação personalizada para armazenar os tempos que você quiser."
        }
        Label::ImportComparison => "Importar comparação",
        Label::ImportComparisonDescription => {
            "Importa como comparação o recorde pessoal de um arquivo de splits que você fornecer."
        }
        Label::GenerateGoalComparison => "Gerar comparação de meta",
        Label::GenerateGoalComparisonDescription => {
            "Gera uma comparação de meta personalizada com base em um tempo alvo que você pode especificar. Os tempos da comparação são distribuídos automaticamente com base no histórico dos segmentos, de modo a representar aproximadamente os tempos de split para o tempo alvo. Como é calculada a partir do histórico dos segmentos, o tempo alvo é limitado ao intervalo entre a soma dos melhores segmentos e a soma dos piores segmentos. A comparação só é gerada para o método de cronometragem selecionado. Os tempos de comparação do outro método não são alterados, então você pode gerá-la novamente com o outro método para obter tempos de comparação para ambos os métodos de cronometragem."
        }
        Label::CopyComparisonDescription => {
            "Copia qualquer comparação existente, incluindo o recorde pessoal ou qualquer outra comparação fornecida automaticamente, como uma nova comparação personalizada. Você pode, por exemplo, usá-la para manter a última run como comparação pelo tempo que quiser."
        }
        Label::AddComparisonPrompt => "Especifique o nome da comparação que deseja adicionar:",
        Label::ComparisonAddError => {
            "Não foi possível adicionar a comparação. O nome pode estar duplicado ou ser reservado."
        }
        Label::ImportComparisonPrompt => "Especifique o nome da comparação que deseja importar:",
        Label::GenerateGoalComparisonPrompt => "Especifique o tempo que deseja alcançar:",
        Label::GenerateGoalComparisonError => {
            "Falha ao gerar a comparação de meta. Verifique se o tempo é válido."
        }
        Label::CopyComparisonPrompt => "Selecione a comparação que deseja copiar:",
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
