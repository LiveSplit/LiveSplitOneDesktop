//! Russian labels for application-owned UI text.
//! Locale selection and user-provided content stay with callers.

use crate::localization::Label;

pub const fn resolve(label: Label) -> &'static str {
    match label {
        Label::Rules => "Правила",
        Label::RulesTimedWithoutLoads => "Забеги этой игры измеряются без времени загрузок.",
        Label::RulesTimedWithGameTime => "Забеги этой игры измеряются по игровому времени.",
        Label::RulesRequireVideo => "Забеги этой игры требуют видео-доказательство.",
        Label::RulesTimedWithoutLoadsVideo => {
            "Забеги этой игры измеряются без времени загрузок и требуют видео-доказательство."
        }
        Label::RulesTimedWithGameTimeVideo => {
            "Забеги этой игры измеряются по игровому времени и требуют видео-доказательство."
        }
        Label::LoadingSpeedrunCatalogue => "Загрузка игр с Speedrun.com…",
        Label::LoadingSpeedrunGame => "Загрузка сведений об игре с Speedrun.com…",
        Label::SpeedrunComLoadError => "Не удалось загрузить данные с Speedrun.com.",
        Label::SpeedrunComLoadErrorRetry => {
            "Не удалось загрузить данные с Speedrun.com. Нажмите, чтобы повторить."
        }
        Label::RetrySpeedrunCom => "Повторить",
        Label::ChooseSpeedrunGame => "Выберите игру, чтобы просмотреть её правила.",
        Label::SpeedrunGameNotFound => "Эта игра не найдена на Speedrun.com.",
        Label::NoSpeedrunRules => "Для этой категории нет доступных правил.",
        Label::LoadingRuleImages => "Загрузка изображений в правилах…",
        Label::RuleImagesError => "Не удалось загрузить некоторые изображения в правилах.",
        Label::OpenRulesLinkError => "Не удалось открыть ссылку.",
        Label::SpeedrunComIntegration => "Интеграция со Speedrun.com",
        Label::Region => "Регион",
        Label::RegionDescription => "Регион игры, в которую играют.",
        Label::Platform => "Платформа",
        Label::PlatformDescription => "Платформа, на которой играют.",
        Label::UsesEmulator => "Используется эмулятор",
        Label::UsesEmulatorDescription => "Используется ли эмулятор для игры.",
        Label::SpeedrunComVariableTooltip => "Переменная Speedrun.com, специфичная для игры.",
        Label::SpeedrunComIntegrationDescription => {
            "Загружает названия игр, категории, переменные, платформы, регионы и правила со Speedrun.com."
        }

        Label::MenuFile => "Файл",
        Label::MenuCloseWindow => "Закрыть окно",
        Label::MenuEdit => "Правка",
        Label::MenuWindow => "Окно",
        Label::MenuAbout => "О программе {app}",
        Label::MenuSettings => "Настройки…",
        Label::MenuQuit => "Завершить {app}",
        Label::MenuHide => "Скрыть {app}",
        Label::MenuHideOthers => "Скрыть остальные",
        Label::MenuShowAll => "Показать все",
        Label::MenuServices => "Службы",
        Label::MenuMinimize => "Свернуть",
        Label::MenuZoom => "Масштабировать",
        Label::MenuBringAllToFront => "Все окна на передний план",

        Label::TheRunGgUploadKeyDescription => {
            "Ключ загрузки позволяет LiveSplit One отправлять данные забегов в ваш аккаунт therun.gg. Чтобы получить ключ, воспользуйтесь ссылкой рядом с этим полем."
        }
        Label::TheRunGgUploadKey => "Ключ загрузки",
        Label::ShowText => "Показать текст",
        Label::HideText => "Скрыть текст",
        Label::TheRunGgIntegration => "Интеграция с therun.gg",
        Label::TheRunGgIntegrationDescription => {
            "Интегрируется с therun.gg для отслеживания забегов в реальном времени и автоматической загрузки статистики. Для использования этой функции нужен ключ загрузки из therun.gg."
        }
        Label::TheRunGgLiveTracking => "Отслеживание в реальном времени",
        Label::TheRunGgLiveTrackingDescription => {
            "Если включено, данные сплитов в реальном времени отправляются на therun.gg после каждого действия со сплитом, что позволяет отслеживать забег на сайте в реальном времени."
        }
        Label::TheRunGgStatsUploading => "Загрузка статистики",
        Label::TheRunGgStatsUploadingDescription => {
            "Если включено, файл сплитов загружается на therun.gg после каждого сброса или завершённого забега, автоматически синхронизируя ваши забеги с сайтом."
        }
        Label::TheRunGgSetup => "Получить ключ загрузки",
        Label::TheRunGgSetupFailed => "Не удалось открыть страницу настройки therun.gg.",
        Label::ActivateAutoSplitter => "Активировать",
        Label::DeactivateAutoSplitter => "Деактивировать",
        Label::AutoSplitterWebsite => "Сайт",
        Label::UseLocalAutoSplitter => "Использовать локальный автосплиттер",
        Label::AutoSplitterUsingCached => {
            "Обновление не удалось. Используется ранее установленный автосплиттер."
        }
        Label::AutoSplitterWebsiteFailed => "Не удалось открыть сайт автосплиттера.",
        Label::NoCompatibleAutoSplitters => "Для этой игры нет совместимого автосплиттера.",
        Label::LoadAutoSplitterCatalog => "Повторить",
        Label::LoadingAutoSplitterCatalog => "Поиск автосплиттера…",
        Label::InstallingAutoSplitter => "Активация автосплиттера…",
        Label::InvalidAutoSplitterDownload => "Скачанный файл не является модулем WebAssembly.",
        Label::AutoSplitterDataDirectoryUnavailable => "Не удалось найти папку данных приложения.",
        Label::InvalidAutoSplitterCatalog => "Список автосплиттеров неполон или некорректен.",
        Label::AutoSplitterCatalogFailed => "Не удалось загрузить список автосплиттеров.",
        Label::AutoSplitter => "Автосплиттер",
        Label::AutoSplitterMenu => "Автосплиттер…",
        Label::Apply => "Применить",
        Label::ChooseAutoSplitterTitle => "Выбрать автосплиттер",
        Label::WebAssemblyModules => "Модули WebAssembly",
        Label::AutoSplitterPathPlaceholder => {
            "Оставьте пустым для отключения или выберите файл .wasm"
        }
        Label::AutoSplitterDefaultPlaceholder => {
            "Оставьте пустым, чтобы использовать значение автосплиттера по умолчанию"
        }
        Label::ExpandSection => "Развернуть",
        Label::CollapseSection => "Свернуть",
        Label::EnableAll => "Включить все",
        Label::DisableAll => "Отключить все",
        Label::ResetToDefaults => "Восстановить значения по умолчанию",
        Label::ApplySplitsFailedTitle => "Не удалось применить сплиты",
        Label::AutoSplitterFailedTitle => "Ошибка автосплиттера",
        Label::LoadConfiguredAutoSplitterFailed => {
            "Не удалось загрузить автосплиттер, указанный в текущих сплитах."
        }
        Label::LoadSelectedAutoSplitterFailed => "Не удалось загрузить выбранный автосплиттер.",
        Label::UnloadAutoSplitterFailed => "Не удалось выгрузить текущий автосплиттер.",
        Label::EmptySplitsError => "Сплиты не содержат сегментов.",
        Label::SelectOption => "Выберите вариант",
        Label::FileTypePattern => "Файлы {type}",
        Label::AudioFiles => "Аудиофайлы",
        Label::VideoFiles => "Видеофайлы",
        Label::TextFiles => "Текстовые файлы",
        Label::FontFiles => "Файлы шрифтов",
        Label::Files => "Файлы",
        Label::CreateGroup => "Создать группу",
        Label::RemoveGroup => "Удалить группу",
        Label::SubsplitDisplayModeFlat => "Плоский список",
        Label::SubsplitDisplayModeCurrentGroupExpanded => "Текущая группа раскрыта",
        Label::SubsplitDisplayModeAllGroupsExpanded => "Все группы раскрыты",

        Label::Yes => "Да",
        Label::No => "Нет",
        Label::Ok => "ОК",
        Label::Back => "Назад",
        Label::Forward => "Вперёд",
        Label::HistoryEmpty => "История переходов пуста.",
        Label::HistoryBack => "Можно вернуться назад.",
        Label::HistoryForward => "Можно перейти вперёд.",
        Label::HistoryBoth => "Можно перейти назад или вперёд.",
        Label::Cancel => "Отмена",
        Label::Undo => "Отменить",
        Label::Redo => "Повторить",
        Label::Cut => "Вырезать",
        Label::OpenLink => "Открыть ссылку",
        Label::CopyLinkAddress => "Копировать адрес ссылки",
        Label::Copy => "Копировать",
        Label::Paste => "Вставить",
        Label::Delete => "Удалить",
        Label::SelectAll => "Выделить всё",
        Label::Settings => "Настройки",
        Label::Language => "Язык",
        Label::LanguageDescription => "Устанавливает язык, используемый в приложении.",
        Label::Theme => "Тема",
        Label::ThemeDescription => "Определяет, использует ли приложение светлую или тёмную тему.",
        Label::ThemeLightMode => "Светлый режим",
        Label::ThemeDarkMode => "Тёмный режим",
        Label::AlwaysOnTop => "Всегда поверх",
        Label::AlwaysOnTopDescription => "Держит окно поверх других окон.",
        Label::SaveOnReset => "Сохранять при сбросе",
        Label::SaveOnResetDescription => {
            "Определяет, следует ли автоматически сохранять сплиты при сбросе таймера."
        }
        Label::HardwareAcceleration => "Использовать аппаратное ускорение",
        Label::HardwareAccelerationDescription => {
            "Использует GPU для отрисовки. Отключите, чтобы снизить использование памяти или устранить проблемы с графикой."
        }
        Label::RestartQuestionTitle => "Перезапустить LiveSplit One сейчас?",
        Label::RestartQuestionDescription => {
            "Изменение настройки аппаратного ускорения вступит в силу при следующем запуске LiveSplit One."
        }
        Label::RestartNow => "Перезапустить сейчас",
        Label::Later => "Позже",
        Label::RestartFailed => {
            "Не удалось перезапустить LiveSplit One. Откройте приложение снова."
        }
        Label::GeneralHeading => "Общие",
        Label::HotkeysHeading => "Горячие клавиши",
        Label::InvalidHotkeyTitle => "Недопустимая горячая клавиша",
        Label::InvalidHotkeyDescription => {
            "Не удалось разобрать одну или несколько горячих клавиш."
        }
        Label::EnableGlobalHotkeys => "Включить глобальные горячие клавиши…",
        Label::HotkeyInputMonitoringRequired => {
            "Разрешите мониторинг клавиатуры в системных настройках macOS, чтобы включить глобальные горячие клавиши. Вы по-прежнему можете использовать элементы управления таймером."
        }
        Label::HotkeyAccessibilityRequired => {
            "Разрешите доступ к функциям универсального доступа в системных настройках macOS, чтобы включить глобальные горячие клавиши. Вы по-прежнему можете использовать элементы управления таймером."
        }
        Label::HotkeyPermissionRetryHelp => {
            "Глобальные горячие клавиши недоступны. Нажмите кнопку ниже, чтобы предоставить доступ или повторить попытку. Остальные настройки по-прежнему можно сохранить."
        }
        Label::HotkeysUnavailableTitle => "Глобальные горячие клавиши недоступны",
        Label::HotkeysUnavailableDescription => {
            "Глобальные горячие клавиши недоступны. Вы по-прежнему можете использовать элементы управления таймером."
        }
        Label::ApplyHotkeysFailedTitle => "Не удалось применить горячие клавиши",
        Label::SaveSettingsFailedTitle => "Не удалось сохранить настройки",
        Label::SaveSettingsFailedDescription => {
            "Изменения действуют в текущем сеансе, но сохранить их не удалось. Устраните указанную ниже проблему и повторите попытку."
        }
        Label::LoadSettingsFailedTitle => "Не удалось загрузить настройки",
        Label::LoadSettingsFailedDescription => {
            "В текущем сеансе таймер использует настройки по умолчанию. Исходный файл настроек сохранён и не будет перезаписан."
        }
        Label::SettingsRecoveryRequired => {
            "Исправьте или переместите указанный ниже файл настроек, затем перезапустите приложение, прежде чем сохранять настройки."
        }
        Label::MainWindowTitle => "LiveSplit One",
        Label::TimerMenu => "Меню таймера",
        Label::About => "О программе",
        Label::AboutVersionPrefix => "Версия:",
        Label::AboutDescription => {
            "LiveSplit One — это мультиплатформенная версия LiveSplit, элегантного и высоко настраиваемого таймера для спидраннеров."
        }
        Label::OpenBrowserFailedTitle => "Не удалось открыть браузер",
        Label::AboutViewSource => "Посмотреть исходный код на GitHub",
        Label::AboutRecentChanges => "Недавние изменения",
        Label::AboutContributors => "Участники",
        Label::SettingsWindowTitle => "Настройки",
        Label::LayoutEditorTitle => "Редактор макета",
        Label::SplitsEditorTitle => "Редактор сплитов",
        Label::RunDetails => "Сведения о забеге",
        Label::RegionLandmarkType => "регион",
        Label::EditorActions => "Действия редактора",
        Label::EditWhileRunningError => "Нельзя редактировать сплиты, пока таймер запущен.",
        Label::StartTimer => "Запустить таймер",
        Label::Split => "Сплит",
        Label::Pause => "Пауза",
        Label::Resume => "Продолжить",
        Label::UndoSplit => "Отменить сплит",
        Label::Reset => "Сброс",
        Label::UndoAllPauses => "Отменить все паузы",
        Label::SkipSplit => "Пропустить сплит",
        Label::CompareAgainst => "Сравнить с",
        Label::RealTime => "Реальное время",
        Label::GameTime => "Игровое время",
        Label::Variables => "Переменные",
        Label::AddVariable => "Добавить переменную",
        Label::NoVariables => "Сейчас нет пользовательских переменных для этой игры.",
        Label::AddVariablePrompt => "Укажите имя пользовательской переменной для добавления:",
        Label::CustomVariableTooltip => {
            "Пользовательская переменная, заданная вами. Её можно отображать в компоненте «Текст»."
        }
        Label::Splits => "Сплиты",
        Label::Layout => "Макет",
        Label::IgnoreMouseWhileRunning => "Игнорировать мышь во время прохождения",
        Label::IgnoreMouseWhileRunningDescription => {
            "Окно таймера игнорирует ввод мышью, пока таймер запущен."
        }
        Label::Edit => "Редактировать…",
        Label::New => "Новый",
        Label::Open => "Открыть…",
        Label::OpenSubmenu => "Открыть",
        Label::FromFile => "Из файла…",
        Label::Save => "Сохранить",
        Label::SaveAs => "Сохранить как…",
        Label::OpenSplitsTitle => "Открыть сплиты",
        Label::OpenLayoutTitle => "Открыть макет",
        Label::SaveSplitsTitle => "Сохранить сплиты",
        Label::SaveLayoutTitle => "Сохранить макет",
        Label::OpenSplitsFailedTitle => "Не удалось открыть сплиты",
        Label::OpenLayoutFailedTitle => "Не удалось открыть макет",
        Label::FileSavedAsDifferentType => {
            "Этот файл только что был сохранён как документ другого типа."
        }
        Label::SaveSplitsFailedTitle => "Не удалось сохранить сплиты",
        Label::SaveLayoutFailedTitle => "Не удалось сохранить макет",
        Label::UpdateTimesQuestionTitle => "Обновить времена?",
        Label::UpdateTimesQuestionDescription => {
            "Вы побили некоторые из своих лучших времён. Хотите обновить их?"
        }
        Label::SaveSplitsQuestionTitle => "Сохранить сплиты?",
        Label::SaveSplitsQuestionDescription => {
            "Ваши сплиты были обновлены, но ещё не сохранены. Хотите сохранить их сейчас?"
        }
        Label::SaveLayoutQuestionTitle => "Сохранить макет?",
        Label::SaveLayoutQuestionDescription => {
            "Ваш макет был обновлён, но ещё не сохранён. Хотите сохранить его сейчас?"
        }
        Label::LiveSplitSplits => "Сплиты LiveSplit",
        Label::LiveSplitLayouts => "Макеты LiveSplit",
        Label::LiveSplitOneLayouts => "Макеты LiveSplit One",
        Label::AllFiles => "Все файлы",
        Label::Exit => "Выход",
        Label::AddComponent => "Добавить компонент",
        Label::RemoveComponent => "Удалить компонент",
        Label::DuplicateComponent => "Дублировать компонент",
        Label::MoveComponentUp => "Переместить компонент вверх",
        Label::MoveComponentDown => "Переместить компонент вниз",
        Label::Component => "Компонент",
        Label::Title => "Заголовок",
        Label::Graph => "График",
        Label::CurrentComparison => "Текущее сравнение",
        Label::CustomVariableNoneAvailable => "Нет доступных переменных",
        Label::CustomVariableNoneAvailableTooltip => {
            "Пользовательские переменные можно определить на вкладке «Переменные» при редактировании сплитов. Дополнительные пользовательские переменные могут автоматически предоставляться автосплиттерами."
        }
        Label::Text => "Текст",
        Label::Timer => "Таймер",
        Label::DetailedTimer => "Детальный таймер",
        Label::SegmentTime => "Время сегмента",
        Label::TotalPlaytime => "Общее время игры",
        Label::CurrentPace => "Текущий темп",
        Label::Delta => "Разница",
        Label::PbChance => "Шанс PB",
        Label::PossibleTimeSave => "Возможная экономия времени",
        Label::PreviousSegment => "Предыдущий сегмент",
        Label::SumOfBest => "Сумма лучших",
        Label::Row => "Строка",
        Label::Column => "Столбец",
        Label::Carousel => "Карусель",
        Label::BlankSpace => "Пустое место",
        Label::Separator => "Разделитель",
        Label::Rename => "Переименовать",
        Label::RenameComparison => "Переименовать сравнение",
        Label::CopyComparison => "Копировать сравнение",
        Label::InsertAbove => "Вставить выше",
        Label::InsertBelow => "Вставить ниже",
        Label::RemoveSegment => "Удалить сегмент",
        Label::MoveUp => "Вверх",
        Label::MoveDown => "Вниз",
        Label::SetSegmentIcon => "Установить иконку сегмента",
        Label::RemoveSegmentIcon => "Удалить иконку сегмента",
        Label::SetIcon => "Установить иконку",
        Label::RemoveIcon => "Удалить иконку",
        Label::ChooseGameIconTitle => "Выбрать иконку игры",
        Label::ChooseSegmentIconTitle => "Выбрать иконку сегмента",
        Label::NoGameIcon => "Нет иконки игры",
        Label::Current => "Текущий:",
        Label::ComparisonNameInvalidOrExists => {
            "Название сравнения недопустимо или уже существует."
        }
        Label::Game => "Игра",
        Label::Category => "Категория",
        Label::StartTimerAt => "Старт таймера с",
        Label::Attempts => "Попытки",
        Label::InvalidTimerOffset => "Введите начальное время, например -0:05.",
        Label::InvalidAttemptCount => "Введите целое число от 0 до 4294967295.",
        Label::EnterInteger => "Введите целое число.",
        Label::EnterUnsignedInteger => "Введите ноль или положительное целое число.",
        Label::EnterSmallerInteger => "Введите меньшее целое число.",
        Label::EnterLargerInteger => "Введите большее целое число.",
        Label::InvalidSegmentTime => "Введите время не меньше нуля или оставьте поле пустым.",
        Label::NewName => "Новое имя",
        Label::ComparisonName => "Название сравнения",
        Label::NoSettingsAvailable => "Для текущего выбора нет доступных настроек.",
        Label::Automatic => "Автоматически",
        Label::Auto => "Авто",
        Label::Left => "Слева",
        Label::Center => "По центру",
        Label::Style => "Стиль",
        Label::Weight => "Вес",
        Label::Stretch => "Растяжение",
        Label::PercentSuffix => "\u{a0}%",
        Label::NotSpecified => "Не задан",
        Label::CustomColor => "Свой цвет",
        Label::DefaultFont => "Шрифт по умолчанию",
        Label::CustomFont => "Свой шрифт",
        Label::FontPreview => "Предпросмотр шрифта",
        Label::FontVariantUnavailable => "В этом семействе шрифтов нет подходящего начертания.",
        Label::ImagePreview => "Предпросмотр изображения",
        Label::ImagePreviewUnavailable => "Предпросмотр изображения недоступен",
        Label::Brightness => "Яркость",
        Label::Opacity => "Непрозрачность",
        Label::ColorPink => "Розовый",
        Label::ColorPurple => "Фиолетовый",
        Label::ColorDeepPurple => "Тёмно-фиолетовый",
        Label::ColorIndigo => "Индиго",
        Label::ColorLightBlue => "Голубой",
        Label::ColorCyan => "Циан",
        Label::ColorTeal => "Сине-зелёный",
        Label::ColorLightGreen => "Светло-зелёный",
        Label::ColorLime => "Лаймовый",
        Label::ColorYellow => "Жёлтый",
        Label::ColorAmber => "Янтарный",
        Label::ColorOrange => "Оранжевый",
        Label::ColorDeepOrange => "Тёмно-оранжевый",
        Label::ColorBrown => "Коричневый",
        Label::ColorGrey => "Серый",
        Label::ColorBlueGrey => "Серо-синий",
        Label::ColorBlack => "Чёрный",
        Label::ColorWhite => "Белый",
        Label::ColorRed => "Красный",
        Label::ColorGreen => "Зелёный",
        Label::ColorBlue => "Синий",
        Label::ColorHue => "Оттенок",
        Label::ColorSaturation => "Насыщенность",
        Label::ColorAlpha => "Альфа",
        Label::ColorValue => "Яркость",
        Label::ColorHexCode => "Шестнадцатеричный код",
        Label::InvalidHexColor => {
            "Введите три или шесть шестнадцатеричных цифр, например #F80 или #FF8800."
        }
        Label::ColorChannelRange => "Введите число от 0 до {max}.",
        Label::ColorCopied => "Цвет скопирован в буфер обмена",
        Label::CopyColor => "Скопировать цвет в буфер обмена",
        Label::PickScreenColor => "Взять цвет с экрана",
        Label::ColorFormat => "Формат цвета",
        Label::Blur => "Размытие",
        Label::Normal => "Обычный",
        Label::Italic => "Курсив",
        Label::GradientFill => "Градиент",
        Label::RotateClockwise => "Повернуть по часовой стрелке",
        Label::RotateCounterclockwise => "Повернуть против часовой стрелки",
        Label::StartColor => "Начальный цвет",
        Label::EndColor => "Конечный цвет",
        Label::SwapColors => "Поменять цвета местами",
        Label::Transparent => "Прозрачный",
        Label::Plain => "Однотонный",
        Label::Vertical => "Вертикальный",
        Label::Horizontal => "Горизонтальный",
        Label::Alternating => "Чередующийся",
        Label::Image => "Изображение",
        Label::Seconds => "Секунды",
        Label::Tenths => "Десятые",
        Label::Hundredths => "Сотые",
        Label::Milliseconds => "Миллисекунды",
        Label::Time => "Время",
        Label::Variable => "Переменная",
        Label::Empty => "Пусто",
        Label::ComparisonTime => "Время сравнения",
        Label::ComparisonSegmentTime => "Время сегмента сравнения",
        Label::DontUpdate => "Не обновлять",
        Label::OnStartingSegment => "При начале сегмента",
        Label::Contextual => "Контекстно",
        Label::OnEndingSegment => "При завершении сегмента",
        Label::FontFamilyPlaceholder => "Семейство шрифтов",
        Label::ChooseImage => "Выбрать изображение…",
        Label::ChangeImage => "Изменить изображение…",
        Label::FailedToOpenImageTitle => "Не удалось открыть изображение",
        Label::FileChooserFailedTitle => "Не удалось показать окно выбора файла",
        Label::FileFormat => "Формат:",
        Label::FileChooserUnavailable => "Не удалось открыть окно выбора файла.",
        Label::FileChooserInterrupted => "Окно выбора файла закрылось, не вернув файл.",
        Label::FileChooserNotLocal => "Выбранный файл не хранится на этом компьютере.",
        Label::ChooseBackgroundImageTitle => "Выбрать фоновое изображение",
        Label::SplitTime => "Время сплита",
        Label::BestSegment => "Лучший сегмент",
        Label::SegmentName => "Название сегмента",
        Label::GroupName => "Название группы",
        Label::NumberedRow => "Строка {number}",
        Label::Icon => "Иконка",
        Label::IconDisplayModeHidden => "Скрыта",
        Label::IconDisplayModeBothRows => "Обе строки",
        Label::IconDisplayModeFirstRow => "Первая строка",
        Label::CopySuffix => " Копия",
        Label::HotkeyAlreadyInUseDescription => {
            "Эта горячая клавиша уже назначена другому действию."
        }
        Label::MoveComponent => "Переместить компонент",
        Label::ApplySettingsControls => "Применить элементы управления настройками",
        Label::MainComponents => "Основные компоненты",
        Label::PaceAndComparisons => "Темп и сравнения",
        Label::SegmentsAndStatistics => "Сегменты и статистика",
        Label::TextAndLayout => "Текст и макет",
        Label::ComponentTitleDescription => {
            "Показывает название игры и категории, иконки, попытки и количество завершений."
        }
        Label::ComponentSplitsDescription => {
            "Основной компонент времен сплитов. Таблица с прокруткой."
        }
        Label::ComponentTimerDescription => {
            "Показывает общее время в цифровом виде; цвет зависит от сравнения."
        }
        Label::ComponentDetailedTimerDescription => {
            "Показывает общее время и время текущего сегмента."
        }
        Label::ComponentCurrentComparisonDescription => "Показывает имя текущего сравнения.",
        Label::ComponentCurrentPaceDescription => {
            "Прогнозирует финальное время на основе выбранного сравнения."
        }
        Label::ComponentDeltaDescription => {
            "Показывает опережение/отставание относительно сравнения."
        }
        Label::ComponentGraphDescription => {
            "Показывает опережение/отставание относительно сравнения по всем сплитам."
        }
        Label::ComponentPbChanceDescription => "Показывает вероятность получения PB.",
        Label::ComponentSegmentTimeDescription => {
            "Показывает время сегмента для выбранного сравнения."
        }
        Label::ComponentPreviousSegmentDescription => {
            "Показывает прирост/потерю и потенциальную экономию предыдущего сегмента."
        }
        Label::ComponentPossibleTimeSaveDescription => {
            "Показывает возможную экономию времени в текущем сегменте."
        }
        Label::ComponentSumOfBestDescription => {
            "Показывает самое быстрое возможное время на основе истории."
        }
        Label::ComponentTotalPlaytimeDescription => "Показывает общее время игры в категории.",
        Label::ComponentTextDescription => {
            "Показывает центральный/левый/правый текст и пользовательские переменные."
        }
        Label::ComponentBlankSpaceDescription => "Пустой компонент только с фоном.",
        Label::RowDescription => {
            "Строка компонентов, расположенных горизонтально, изменяющая направление разметки для компонентов внутри."
        }
        Label::ColumnDescription => {
            "Столбец компонентов, расположенных вертикально, изменяющий направление разметки для компонентов внутри."
        }
        Label::ComponentCarouselDescription => {
            "Показывает по одному дочернему компоненту и переключается между ними. Отдаёт приоритет тем, у которых изменилось содержимое, иначе меняет их по интервалу."
        }
        Label::ComponentSeparatorDescription => {
            "Показывает разделительную линию между компонентами."
        }
        Label::ComponentVariableDescription => {
            "Создает текст, показывающий значение пользовательской переменной «{name}»."
        }
        Label::RemoveComparison => "Удалить сравнение",
        Label::IncreaseValue => "Увеличить значение",
        Label::DecreaseValue => "Уменьшить значение",
        Label::ShowSuggestions => "Показать предложения",
        Label::ClearHotkey => "Удалить горячую клавишу",
        Label::HotkeyButtonTooltip => {
            "Активируйте эту кнопку, затем нажмите и отпустите нужное сочетание клавиш. Глобальные горячие клавиши поддерживаются. Запись кнопок геймпада пока не реализована."
        }
        Label::Oblique => "Наклонный",
        Label::Thin => "Тонкий",
        Label::ExtraLight => "Очень лёгкий",
        Label::Light => "Лёгкий",
        Label::SemiLight => "Полулёгкий",
        Label::Medium => "Средний",
        Label::SemiBold => "Полужирный",
        Label::Bold => "Жирный",
        Label::ExtraBold => "Очень жирный",
        Label::Black => "Чёрный",
        Label::ExtraBlack => "Сверхчёрный",
        Label::UltraCondensed => "Ультраузкий",
        Label::ExtraCondensed => "Очень узкий",
        Label::Condensed => "Узкий",
        Label::SemiCondensed => "Полуузкий",
        Label::SemiExpanded => "Полурасширенный",
        Label::Expanded => "Расширенный",
        Label::ExtraExpanded => "Очень расширенный",
        Label::UltraExpanded => "Ультрарасширенный",
        Label::DeltaOrSplitTime => "Дельта или время сплита",
        Label::SegmentDelta => "Дельта сегмента",
        Label::SegmentDeltaOrSegmentTime => "Дельта сегмента или время сегмента",
        Label::DeltaPlain => "Однотонная дельта",
        Label::DeltaVertical => "Вертикальная дельта",
        Label::DeltaHorizontal => "Горизонтальная дельта",
        Label::ComparisonsMenu => "Сравнения…",
        Label::CleaningMenu => "Очистка…",
        Label::ClearOnlyHistory => "Очистить только историю",
        Label::ClearOnlyHistoryDescription => {
            "Сплиты хранят полную историю всех забегов, включая время каждого сегмента. Эти данные используются различными компонентами. С помощью этой функции можно очистить историю. Личный рекорд, лучшие времена сегментов и сравнения не будут затронуты."
        }
        Label::ClearAllTimes => "Очистить все времена",
        Label::ClearAllTimesDescription => {
            "Удаляет из сплитов все времена, включая всю историю, так что сплиты становятся полностью пустыми, как будто их только что создали."
        }
        Label::CleanSumOfBest => "Очистить сумму лучших",
        Label::CleanSumOfBestDescription => {
            "Позволяет интерактивно устранить возможные проблемы в истории сегментов, из-за которых сумма лучших сегментов становится неточной. Если пропустить сплит, то при следующем сплите общее время сегментов может оказаться быстрее суммы отдельных лучших сегментов. Эта функция находит все такие случаи и позволяет удалить их по отдельности, если какие-то из них выглядят неверными."
        }
        Label::AddComparison => "Добавить сравнение",
        Label::AddComparisonDescription => {
            "Добавляет новое пользовательское сравнение, в котором можно хранить любые времена."
        }
        Label::ImportComparison => "Импортировать сравнение",
        Label::ImportComparisonDescription => {
            "Импортирует в качестве сравнения личный рекорд из указанного файла сплитов."
        }
        Label::GenerateGoalComparison => "Сгенерировать сравнение цели",
        Label::GenerateGoalComparisonDescription => {
            "Генерирует пользовательское сравнение цели на основе заданного целевого времени. Времена сравнения автоматически распределяются по истории сегментов так, чтобы примерно соответствовать временам сплитов для целевого времени. Поскольку сравнение рассчитывается по истории сегментов, целевое время ограничено диапазоном между суммой лучших и суммой худших сегментов. Сравнение генерируется только для выбранного метода тайминга. Времена сравнения для другого метода не изменяются, поэтому его можно сгенерировать повторно с другим методом, чтобы получить времена сравнения для обоих методов тайминга."
        }
        Label::CopyComparisonDescription => {
            "Копирует любое существующее сравнение, включая личный рекорд или любое другое автоматически предоставляемое сравнение, как новое пользовательское сравнение. Например, так можно сохранить последний забег в качестве сравнения на любой срок."
        }
        Label::AddComparisonPrompt => "Укажите имя сравнения, которое хотите добавить:",
        Label::ComparisonAddError => {
            "Не удалось добавить сравнение. Возможно, имя дублируется или зарезервировано."
        }
        Label::ImportComparisonPrompt => "Укажите имя сравнения, которое хотите импортировать:",
        Label::GenerateGoalComparisonPrompt => "Укажите время, которого хотите достичь:",
        Label::GenerateGoalComparisonError => {
            "Не удалось сгенерировать сравнение цели. Убедитесь, что время указано корректно."
        }
        Label::CopyComparisonPrompt => "Выберите сравнение, которое хотите скопировать:",
        Label::CopyComparisonError => {
            "Не удалось скопировать сравнение. Возможно, его не существует."
        }
        Label::NothingToCleanUp => "Нечего очищать.",
        Label::CleanPrompt => "Очистить?",
        Label::Add => "Добавить",
        Label::Import => "Импортировать",
        Label::Generate => "Сгенерировать",
        Label::CopyAction => "Копировать",
    }
}

/// Format a UTC changelog date with the month in its full date context.
pub fn long_date(year: i32, month: u8, day: u8) -> String {
    let month = [
        "января",
        "февраля",
        "марта",
        "апреля",
        "мая",
        "июня",
        "июля",
        "августа",
        "сентября",
        "октября",
        "ноября",
        "декабря",
    ][usize::from(month - 1)];
    format!("{day} {month} {year} г.")
}
