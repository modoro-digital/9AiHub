<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../../docs/images/brand/logo-b-lockup-dark-bg.png">
  <img alt="9AIHub" src="../../docs/images/brand/logo-b-lockup-light-bg.png" width="360">
</picture>

**AI-роутер, который действительно можно запустить на работе.**

**Написан на Rust 🦀.** Один локальный эндпоинт для Claude Code, Codex, Cline, OpenCode и других.

Один нативный бинарник размером ~15 МБ, безопасная работа с памятью, около 26 МБ RAM в простое. Без Node, без Docker.<br>
Умный фолбэк, несколько ключей на провайдера, объяснимая маршрутизация и меньше токенов на шумный вывод инструментов.

[![CI](https://github.com/modoro-digital/9AiHub/actions/workflows/ci.yml/badge.svg)](https://github.com/modoro-digital/9AiHub/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/modoro-digital/9AiHub?include_prereleases&sort=semver)](https://github.com/modoro-digital/9AiHub/releases)
[![Downloads](https://img.shields.io/github/downloads/modoro-digital/9AiHub/total)](https://github.com/modoro-digital/9AiHub/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](../../LICENSE)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-dea584?logo=rust&logoColor=white)](https://www.rust-lang.org)
[![Platforms](https://img.shields.io/badge/platform-macOS%20%C2%B7%20Windows%20%C2%B7%20Linux-lightgrey)](https://github.com/modoro-digital/9AiHub/releases)
[![GitHub stars](https://img.shields.io/github/stars/modoro-digital/9AiHub?style=social)](https://github.com/modoro-digital/9AiHub/stargazers)

[Быстрый старт](#quick-start) · [Возможности](#features) · [Команда / VPS](#run-it-for-your-team-vps--docker) · [Поддерживаемые инструменты](#supported-tools) · [Провайдеры](#providers) · [FAQ](#faq) · [Changelog](../../CHANGELOG.md)

[🇬🇧 English](../../README.md) · [🇨🇳 简体中文](README.zh-CN.md) · [🇯🇵 日本語](README.ja.md) · [🇰🇷 한국어](README.ko.md) · [🇪🇸 Español](README.es.md) · [🇧🇷 Português (Brasil)](README.pt-BR.md) · 🇷🇺 **Русский** · [🇩🇪 Deutsch](README.de.md) · [🇫🇷 Français](README.fr.md) · [🇻🇳 Tiếng Việt](README.vi.md) · [🇮🇩 Bahasa Indonesia](README.id.md)

![Десктопное приложение 9AIHub: обзор](../../docs/images/overview.png)

</div>

> [!NOTE]
> Этот перевод может отставать от английского README, который является основным источником. Улучшения через pull request приветствуются.

> **Статус: v0.3.** Роутер, CLI, десктопное приложение и серверный режим работают от начала до конца с API-ключами
> 118 провайдеров (плюс локальные серверы) и 13 инструментами для программирования. Это ранняя версия: возможны
> шероховатости и изменения конфигурации до 1.0.
> Баги и идеи приветствуются в [Issues](https://github.com/modoro-digital/9AiHub/issues).

**Новое в v0.3.0:** [118 провайдеров и `hub/free`](#code-for-free) ·
[аккаунты, ключи хаба и свой домен](#remote-access-accounts-and-hub-keys) ·
[хаб для команды на VPS (Docker + HTTPS)](#run-it-for-your-team-vps--docker) ·
[Runaway Guard](#runaway-guard-stop-agents-that-loop) · [Secret Shield](#secret-shield-keys-never-leave-your-machine) ·
[Prove](#prove-the-cheapest-model-that-can-do-your-work) · [учёт квот](#quota-tracking) ·
[комбо-модели](#combo-models) · [маршрутизация, которая не даёт агентам встать](#routing-that-keeps-agents-working) ·
[CLI Bridge](#cli-bridge-experimental-opt-in) · Homebrew. Подробнее в [changelog](../../CHANGELOG.md).

---

<a id="why-9aihub"></a>

## Зачем нужен 9AIHub

В одном терминале у вас Claude Code, в другом OpenCode, в редакторе Cline. Каждому нужен свой ключ,
свой base URL, свой файл конфигурации. Один ключ упёрся в rate limit, и агент встал.
Хотите узнать, во что всё это обходится, — открываете пять панелей.

| Проблема | Что делает 9AIHub |
|---|---|
| Каждый инструмент настраивается отдельно | `9aihub connect claude-code` сам пишет конфигурацию и делает резервную копию. `9aihub disconnect` всё возвращает. |
| Один 429, и агент остановился | **Профили** переключаются между уровнями и провайдерами до того, как первый байт дойдёт до инструмента. |
| «Почему он выбрал *эту* модель?» | Для каждого запроса записывается, **почему** он ушёл именно туда: какие кандидаты пропущены и по какой причине. |
| Несколько ключей у одного провайдера | **Мультиаккаунтный** round-robin с паузой для каждого ключа. Ключ, упёршийся в лимит, отдыхает, остальные работают. |
| Агенты вставляют в контекст огромные `git diff`, логи тестов и сборки | **Squeeze** сжимает шумный вывод инструментов перед отправкой. Чтение файлов он не трогает никогда. |
| Непонятно, сколько вы тратите | **Журнал экономии** учитывает токены, стоимость и то, что сэкономил Squeeze, по запросам и по дням. |
| Расходы выходят из-под контроля | **Дневные бюджеты** для каждого уровня. Уровень, достигший лимита, пропускается, и маршрутизация идёт дальше. |

Скорость прокси здесь не главное. Задержка зависит от модели, а не от роутера. Главное — настройка
одной командой, маршрутизация, которую можно объяснить, и расходы, которые видно.

<a id="how-it-works"></a>

## Как это работает

```
  Claude Code ─┐                    ┌───────────────── 9aihub (127.0.0.1:31391) ─────────────────┐
  OpenCode    ─┤  OpenAI Chat or    │                                                             │
  Cline       ─┼─ Anthropic ───────▶│  decode ─▶ Squeeze ─▶ Router ─▶ translate ─▶ upstream call   │
  Qwen Code   ─┤  Messages          │   (IR)    (tool output)  │       (wire format)              │
  Codex CLI   ─┘  or Responses      │                          │                                  │
                                    │        ledger: tokens · cost · savings · route reason      │
                                    └──────────────────────────┼──────────────────────────────────┘
                                                               │  profile hub/balanced
                         ┌─────────────────────────────────────┼──────────────────────────┐
                         ▼                                     ▼                          ▼
                 tier "primary"                         tier "cheap"                tier "local"
        Anthropic · OpenAI · Gemini · OpenRouter   DeepSeek · Haiku · Luna · …     Ollama
```

1. Ваш инструмент отправляет обычный запрос OpenAI Chat Completions, OpenAI Responses или Anthropic Messages.
2. 9AIHub декодирует его во внутренний формат, применяет Squeeze к результатам инструментов и выбирает
   упорядоченный список кандидатов по вашему профилю.
3. Он переводит запрос в wire format провайдера (OpenAI, Anthropic или Gemini), стримит ответ обратно
   в формате *вашего инструмента* и пишет метаданные в локальный журнал SQLite.

<a id="quick-start"></a>

## Быстрый старт

### 1. Установка

```bash
# From source (Rust 1.85+; on Debian/Ubuntu first: sudo apt-get install pkg-config libdbus-1-dev)
cargo install --locked --git https://github.com/modoro-digital/9AiHub nineaihub
```

- **Готовые бинарники** для Linux (x86_64, aarch64), macOS (Intel, Apple Silicon) и Windows (x86_64)
  прикладываются к каждому [GitHub Release](https://github.com/modoro-digital/9AiHub/releases) вместе с суммами SHA-256.
- Установщики **десктопного приложения** (`.dmg`, `.msi`/`.exe`, `.AppImage`/`.deb`) лежат на той же странице релиза.
  Пока они не подписаны.
- **Homebrew** (macOS и Linux, CLI со встроенной панелью):
  `brew install modoro-digital/tap/9aihub`, затем `9aihub serve` или `brew services start nineaihub`.
  Если brew сообщает, что tap не существует, значит, он ещё не опубликован: пока используйте готовые бинарники.
  Для десктопного приложения cask пока нет, потому что оно не подписано и не нотаризовано
  ([подробнее](../../docs/getting-started.md#homebrew)).
- **Docker** (серверный режим, для общего хаба команды): `docker pull ghcr.io/modoro-digital/9aihub:0.3.0`
  или compose-файл с автоматическим HTTPS из раздела [Хаб для всей команды](#run-it-for-your-team-vps--docker).

<a id="opening-the-unsigned-desktop-app"></a>

#### Запуск неподписанного десктопного приложения

Десктопные сборки пока не подписаны, поэтому при первом запуске ОС выдаст предупреждение.
Если хотите убедиться, что файл от нас, сначала сверьте сумму SHA-256 со страницы релиза.

- **macOS:** откройте `.dmg`, перетащите 9AIHub в «Программы» и запустите один раз — macOS его заблокирует.
  Откройте **Системные настройки → Конфиденциальность и безопасность**, прокрутите вниз и нажмите **Всё равно открыть**, затем подтвердите.
  (Начиная с macOS 15 Sequoia, правый клик → «Открыть» для неподписанных приложений больше не работает.)
  Если macOS пишет, что приложение «повреждено», выполните `xattr -dr com.apple.quarantine /Applications/9AIHub.app`.
- **Windows:** SmartScreen покажет «Windows protected your PC». Нажмите **More info**, затем **Run anyway**.
- **Linux:** `chmod +x 9AIHub_*.AppImage` и запустите, либо установите `.deb`.

Не хотите запускать неподписанные приложения? Используйте CLI (`cargo install` выше) и откройте панель
в браузере по адресу `http://127.0.0.1:31391/`.

### 2. Запустите, добавьте ключ, подключите инструмент

```bash
9aihub                                          # start the router on http://127.0.0.1:31391
echo "$ANTHROPIC_API_KEY" | 9aihub add-key anthropic   # key is read from stdin, stored in your OS keychain
9aihub connect claude-code                      # point Claude Code at 9AIHub (backup + reversible)
```

Перезапустите `claude`, выполните `/status` — вы должны увидеть base URL 9AIHub. Готово.
Добавьте ещё ключи (`openai`, `gemini`, `openrouter`, `deepseek`), и профиль по умолчанию `hub/balanced`
начнёт использовать их как запасные.

Полное руководство: [docs/getting-started.md](../../docs/getting-started.md).

<a id="cli-at-a-glance"></a>

### CLI вкратце

| Команда | Что делает |
|---|---|
| `9aihub` / `9aihub serve [--host H] [--port P]` | Запускает роутер (команда по умолчанию) |
| `9aihub connect <client>` | Настраивает клиент на работу через 9AIHub (автоматические клиенты) или печатает точные ручные шаги |
| `9aihub disconnect <client>` | Удаляет только то, что записал 9AIHub, и восстанавливает перезаписанные значения |
| `9aihub clients` | Список поддерживаемых клиентов: обнаружен, подключён, автоматический или ручной |
| `9aihub status` | Показывает, запущен ли роутер, его адрес и сегодняшние цифры |
| `9aihub key [--show]` | Печатает ваш локальный клиентский ключ `sk-hub-…` (замаскирован без `--show`) |
| `9aihub key create\|list\|revoke` | Ключи, выданные хабом (`sk-hub-u-…`), с лимитами токенов, расходов, частоты и моделей |
| `9aihub user add\|list\|disable\|enable\|delete\|reset-password` | Аккаунты веб-панели (владелец + обычные аккаунты) |
| `9aihub public setup\|status\|stop` | Публичный доступ на своём домене через Cloudflare Tunnel (по умолчанию выключен) |
| `9aihub add-key <provider> [--label L] [--base-url URL]` | Добавляет аккаунт провайдера; ключ читается из stdin (или запрашивается) |
| `9aihub providers` | Список провайдеров и настроенных аккаунтов |
| `9aihub prove scan\|tasks\|run\|report` | Prove: прогоняет ваши собственные коммиты на нескольких моделях и оценивает вашими тестами (`scan` и `run --dry-run` бесплатны) |
| `9aihub doctor [--network]` | Проверяет конфигурацию, порт, базу данных, секреты и настройку клиентов; `--network` также шлёт крошечный тестовый запрос для каждого аккаунта |

<a id="features"></a>

## Возможности

### Профили: выбирайте стратегию, а не модель

Укажите имя модели `hub/<profile>`, и 9AIHub пройдёт уровни профиля по порядку. Внутри уровня
цели перебираются по порядку, а аккаунты каждого провайдера чередуются по round-robin. Укажите конкретное имя
(`anthropic/claude-sonnet-5-5` или просто `claude-sonnet-5-5`), чтобы обойти профили.

**`hub/best`**: сначала самые сильные модели; фолбэк только при сбое.

| Уровень | Цели |
|---|---|
| frontier | Claude Fable 5.2, GPT-6.3 Astra, Gemini 4 Carbon (напрямую, затем через OpenRouter) |
| strong | Claude Opus 5.5, Gemini 4 Argon, Claude Opus 5.5 через OpenRouter |

**`hub/balanced`** (по умолчанию): сильные модели среднего размера, затем дешёвые провайдеры, затем локальные.

| Уровень | Цели |
|---|---|
| primary | Claude Sonnet 5.5, GPT-6.2 Sol, Gemini Helium (напрямую, затем через OpenRouter) |
| cheap | DeepSeek V4 Pro, DeepSeek V4.1 Flash (напрямую, затем OpenRouter), Gemini 3.8 Flash, Claude Haiku 5.5, GPT-6 Luna, … |
| local | Ollama `qwen3-coder`, `qwen3.5` |

**`hub/cheap`**: сначала самые дешёвые из достаточно способных моделей, затем локальные.

| Уровень | Цели |
|---|---|
| cheap | DeepSeek V4.1 Flash, Claude Haiku 5.5, GPT-6 Luna, Gemini 3.5 Flash-Lite, DeepSeek V4 Pro (напрямую и через OpenRouter) |
| local | Ollama `qwen3-coder`, `qwen3.5` |

**`hub/free`**: только официальные бесплатные тарифы, сначала самые сильные бесплатные модели для кода, затем локальные. Учитывается как $0.

| Уровень | Цели |
|---|---|
| free | NVIDIA Kimi K3, NVIDIA DeepSeek V4 Pro, OpenRouter GLM-5.3 `:free`, NVIDIA GLM-5.3, Gemini 3.8 Flash, Cerebras / Groq Qwen 3.8 27B, Cohere Command A+, GPT-OSS 120B (Cerebras, Groq, SambaNova), Requesty Gemma 4 31B, Gemini 3.5 Flash-Lite |
| local | Ollama `qwen3-coder`, `qwen3.5` |

Профили — это обычная конфигурация: редактируйте их, добавляйте свои, задавайте дневной бюджет на уровень.
Подробнее: [docs/profiles-and-routing.md](../../docs/profiles-and-routing.md).

<a id="code-for-free"></a>

### Код бесплатно

`hub/free` маршрутизирует только на модели из официального бесплатного тарифа провайдера, так что агент для
программирования можно запускать без карты. Получите один или несколько ключей (все бесплатные, токены подписок
не используются):

| Ключ | Где | Что получаете |
|---|---|---|
| NVIDIA API Catalog | [build.nvidia.com](https://build.nvidia.com) | Kimi K3, DeepSeek V4 Pro, GLM-5.3 на пробном доступе без оплаты за токены (~40 RPM) |
| Google AI Studio | [aistudio.google.com](https://aistudio.google.com) | Gemini 3.8 Flash и 3.5 Flash-Lite на ключе без биллинга (небольшие дневные лимиты) |
| Cerebras | [cloud.cerebras.ai](https://cloud.cerebras.ai) | Qwen 3.8 27B и GPT-OSS 120B, около 1M токенов в день |
| Groq | [console.groq.com](https://console.groq.com) | GPT-OSS и Qwen 3.8 27B, 100 запросов в день на модель |
| OpenRouter | [openrouter.ai](https://openrouter.ai) | `:free`-модели, например GLM-5.3, 50 запросов в день (1 000 после пополнения на $10) |
| Cohere | [dashboard.cohere.com](https://dashboard.cohere.com) | Command A+, бесплатно в пределах rate limit |
| SambaNova, Requesty | [cloud.sambanova.ai](https://cloud.sambanova.ai), [app.requesty.ai](https://app.requesty.ai) | GPT-OSS 120B / Gemma 4 31B, небольшие дневные лимиты |

```bash
9aihub add-key nvidia        # paste the key when prompted; repeat for each provider
9aihub add-key gemini
9aihub connect claude-code --map opus=hub/free --map sonnet=hub/free --map haiku=hub/free
```

Фильтр **Providers → Free tier** в десктопном приложении показывает все бесплатные тарифы с лимитами и ссылкой на
регистрацию. Запросы через `hub/free` к бесплатным моделям учитываются как $0; та же модель, вызванная иначе
(например, напрямую `gemini/gemini-3.8-flash`), сохраняет платную цену, потому что Gemini, Groq и Cerebras
выставляют счёт за те же id моделей на платных ключах. Бесплатные тарифы часто меняются и ограничены по частоте:
добавьте несколько провайдеров, чтобы `hub/free` было куда переключаться, и оставьте локальные модели последним уровнем.

### Объяснимая маршрутизация

Каждый запрос в логе несёт причину маршрутизации, например:

```
model_map 'claude-*' → hub/balanced; balanced/cheap #2: deepseek/deepseek-flash via 'personal'
(skipped: anthropic key 'work' cooling down 42s for claude-sonnet-5-5, openai/gpt-6.2-sol: no enabled openai account, …)
```

Ошибки сначала классифицируются, а потом решается, что делать. Ошибки аутентификации и квоты ставят на паузу **этот ключ**;
rate limit включает backoff для **этого ключа и этой модели**; 5xx и таймауты дают короткую паузу; некорректный запрос
возвращается вам как есть и никогда не отправляет на паузу исправный ключ. Фолбэк происходит только до того, как
пошёл первый токен, поэтому вы никогда не получите половину ответа от одной модели и половину от другой.

<a id="routing-that-keeps-agents-working"></a>

### Маршрутизация, которая не даёт агентам встать

- **Привязка к сессии (session stickiness).** Следующие ходы разговора идут на тот же ключ и ту же модель, что и
  предыдущий, пока они исправны, поэтому prompt-кэши Anthropic, OpenAI, DeepSeek и Gemini продолжают срабатывать.
  Используются session id Claude Code и Codex и `prompt_cache_key`, если клиент их передаёт, иначе хеш начала
  разговора. Хранятся только хеши, в памяти, один час.
- **Восстановление tool call.** Когда дешёвая или открытая модель пишет вызов инструмента текстом (`<tool_call>…`,
  `[TOOL_CALLS]…`, JSON-блок), хаб превращает его в настоящий tool call для клиента, но только если в нём указан
  объявленный инструмент и аргументы соответствуют схеме. Иначе текст остаётся как есть.
- **Failover при пустом ответе.** Ответ 200 без текста и без tool call повторяется на следующем кандидате до того,
  как что-либо дойдёт до вашего инструмента, в том числе при стриминге.

Подробнее: [docs/profiles-and-routing.md](../../docs/profiles-and-routing.md#session-stickiness).

<a id="runaway-guard-stop-agents-that-loop"></a>

### Runaway Guard: останавливает зациклившихся агентов

Агенты иногда застревают: один и тот же вызов инструмента с теми же аргументами и тем же результатом снова и снова
или сессия, которая сжигает куда больше токенов, чем любая нормальная задача. Хаб следит за каждой сессией агента
(только хеши, в памяти): повтор одинаковых ходов (по умолчанию 6), больше 120 запросов в минуту или больше 50 M
токенов / $20 за сессию. В первый раз он **предупреждает** (пометка в маршруте, `x-9aihub-guard: warn`, панель);
если цикл продолжается, он **блокирует** сессию на 10 минут с понятной ошибкой в формате вашего инструмента.
Заблокированные запросы никогда не доходят до провайдера. Возобновить можно в панели Guard или командой
`9aihub guard resume <id>`; у ключей хаба могут быть свои лимиты на сессию.
Подробнее: [docs/runaway-guard.md](../../docs/runaway-guard.md).

<a id="secret-shield-keys-never-leave-your-machine"></a>

### Secret Shield: ключи не покидают ваш компьютер

Перед отправкой запроса провайдеру хаб маскирует найденные в промптах и результатах инструментов API-ключи и токены
(OpenAI, Anthropic, Google, AWS, GitHub, Slack, Stripe, JWT, приватные ключи, высокоэнтропийные секреты из `.env`,
ключи 9AIHub и, по точному совпадению, каждый ключ провайдера, сохранённый в хабе) стабильными плейсхолдерами вида
`[REDACTED:openai_key:3f2a]`. Когда модель пишет плейсхолдер обратно (например, агент записывает ваш `.env`), хаб
восстанавливает настоящее значение на пути к вашему инструменту, в том числе при стриминге. Таблица соответствий
живёт только в рамках запроса. В причине маршрута написано `shield: masked 2 secrets`; панель считает типы, но
никогда не показывает значения. `[shield] mode = "off" | "mask" | "mask_restore"`, шаблоны allowlist, а на сервере
защиту можно сделать обязательной для ключей хаба. Подробнее: [docs/secret-shield.md](../../docs/secret-shield.md).

<a id="prove-the-cheapest-model-that-can-do-your-work"></a>

### Prove: самая дешёвая модель, которая справится с *вашей* работой

Бенчмарки мало что говорят о вашем коде. `9aihub prove scan` проходит по истории git, выбирает коммиты, которые
меняют код и тесты вместе, и проверяет каждый в одноразовой копии: тесты коммита должны падать на родителе и
проходить на самом коммите (дважды, чтобы отсеять нестабильные тесты). Это бесплатно, и код никуда не отправляется.
`9aihub prove run --models a/x,b/y --dry-run` показывает план и оценку стоимости по ценам каталога. Настоящий
прогон заново решает задачи на каждой модели через хаб с одним и тем же встроенным harness (команды модели
выполняются в песочнице Docker или bubblewrap без сети), оценивает каждую попытку исходными тестами коммита, а
`9aihub prove report` показывает по моделям долю успешных решений с 95% интервалом, стоимость решённой задачи и
медианное время.

**Настоящие прогоны стоят денег и отправляют ваш код указанным моделям, поэтому по умолчанию выключены.** Нужны
`[prove] allow_paid = true`, явный `--budget-usd` (соблюдается через временный ключ хаба, который отзывается после
прогона) и `--yes`. Подробнее: [docs/prove.md](../../docs/prove.md).

### Squeeze: меньше вывода инструментов, тот же сигнал

Агенты для программирования вставляют сырой вывод команд в контекст: 300 строк прошедших тестов, прогресс `npm install`,
рекурсивные листинги, гигантские диффы. Squeeze переписывает эти результаты перед отправкой провайдеру:
убирает ANSI и перерисовку прогресса, оставляет упавшие тесты и выбрасывает прошедшие, сворачивает
листинги, убирает повторяющиеся строки сборки и обрезает слишком длинный вывод до начала и конца.

На наших 10 записанных реальных фикстурах (cargo/pytest/go test, cargo build, npm install, git
diff/status/log, `ls -R`, `rg`) Squeeze суммарно сокращает текст результатов инструментов на **82,6%** (от 64%
до 99,6% на фикстуру; `git diff` — 32%). Эти фикстуры намеренно шумные. В реальной сессии есть ещё
системные промпты, код и чтение файлов, которые Squeeze не трогает, поэтому **на сессию экономия будет гораздо
меньше: целевое значение — примерно на 20–40% меньше входных токенов в агентных сессиях с активным использованием инструментов.**
Полные сессии мы ещё не измеряли; считайте этот диапазон целью, а не измерением.

Squeeze **никогда** не изменяет инструменты чтения файлов (`Read`, `read_file`, `view`, …) и команды вроде
`cat`/`head`/`sed`, потому что следующий вызов Edit вашего агента должен в точности совпасть с этими байтами. Короткие ошибки
(до 4 000 символов) проходят без изменений. Вывод никогда не становится длиннее.
Подробнее: [docs/squeeze.md](../../docs/squeeze.md).

### Журнал экономии

Для каждого запроса записываются входные и выходные токены, чтение и запись кеша, стоимость (по ценам из TOML провайдера),
токены, сэкономленные Squeeze, и денежная оценка этой экономии. Десктопное приложение показывает итоги за
сегодня, 7 и 30 дней.

### Мультиаккаунтный round-robin

Добавьте несколько ключей одного провайдера (`--label work`, `--label personal`). Роутер чередует
их и следит за состоянием каждого ключа: пауза, последняя ошибка, задержка, число успехов и сбоев.

<a id="quota-tracking"></a>

### Учёт квот

Страница **Quota** показывает, сколько израсходовано по каждому ключу провайдера и каждому ключу хаба и когда
произойдёт сброс, с предупреждением на 80 %. Цифры берутся из заголовков rate limit, которые провайдеры и так
присылают (OpenAI, Anthropic, Groq и другие API в стиле OpenAI, OpenRouter при `429`), из эндпоинтов информации о
ключе OpenRouter и DeepSeek, если вы их включите, или из лимитов, которые вы задаёте сами (запросы, токены или
доллары в день или месяц, с часом, днём и часовым поясом сброса), и считаются хабом. Исчерпанный ключ пропускается до
сброса. Хаб никогда не тратит запрос на проверку квоты и никогда не читает токены подписок.
Подробнее: [docs/quota.md](../../docs/quota.md).

<a id="combo-models"></a>

### Комбо-модели

Дайте своей модели имя, например `my-coder`, и задайте ей упорядоченный список целей `provider/model` со стратегией
fallback, взвешенного round-robin или «сначала самая дешёвая». Любой клиент может вызывать её через `/v1`, она видна
в `/v1/models`, а списки разрешённых моделей у ключей хаба применяются и к её целям.

```sh
9aihub combo add my-coder anthropic/claude-sonnet-5-5 openai/gpt-6.2-sol
```

Управляйте комбо на странице **Combos** (перетаскивание для порядка, проверка, какая цель ответит) или командами
`9aihub combo add|list|rm|test`. Подробнее: [docs/combos.md](../../docs/combos.md).

<a id="free-model--price-updates"></a>

### Бесплатные обновления моделей и цен

Новые модели, изменения цен, контекстные окна и бесплатные тарифы попадают в ваш хаб в день слияния, без
обновления. Другие роутеры продают это по подписке, здесь это бесплатно. Каждое изменение в
[`providers/`](../../providers/) собирается в подписанный каталог; хаб раз в день проверяет его, сверяет подпись
Ed25519, отклоняет более старые или слишком большие файлы и без сети держит последнюю исправную копию. Обновляются
только данные: эндпоинт и аутентификация провайдера, которым вы уже пользуетесь, не меняются никогда, а ваши
собственные файлы провайдеров всегда в приоритете. Запрос анонимный (без id, без телеметрии). Выключается через
`[catalog] auto_update = false`; версию и кнопку **Check now** найдёте в **Settings → Model catalog** и в
`9aihub catalog status|update`. Проверка работает только в сборках, где есть публичный ключ каталога; пока
мейнтейнеры его не опубликуют ([настройка для мейнтейнеров](../../docs/catalog.md#maintainer-setup-one-time)), хаб
не делает запросов и использует данные, встроенные в бинарник. Подробнее: [docs/catalog.md](../../docs/catalog.md).

### Бюджеты

Задайте `daily_budget_usd` для любого уровня. Когда сегодняшние траты на этом уровне достигнут лимита, уровень
будет пропускаться (и причина маршрутизации это укажет) до следующего дня.

### Десктопное приложение

Приложение в трее на Tauri 2 (React + TypeScript) с роутером внутри процесса: обзор, живой поток запросов
с причинами маршрутизации, провайдеры и ключи, профили, подключение клиентов в один клик, настройки
и палитра команд ⌘K. Если закрыть окно, роутер продолжит работать в трее.

![Живые запросы](../../docs/images/live.png)

Подробнее: [docs/desktop.md](../../docs/desktop.md).

### Веб-панель и доступ только для чтения

`9aihub serve` также отдаёт панель по адресу `http://127.0.0.1:31391/`. `9aihub share` печатает
**ссылку только для просмотра** для телефона или другого компьютера: живой поток, использование и состояние провайдеров, но без
ключей, промптов и настроек. Добавьте `--tunnel cloudflare` или `--tunnel tailscale`, чтобы открыть её из другой
сети (с помощью уже установленных у вас инструментов; ничего не встроено). Отозвать доступ можно в любой момент командой
`9aihub share --revoke`. Подробнее: [docs/remote-dashboard.md](../../docs/remote-dashboard.md).

<a id="remote-access-accounts-and-hub-keys"></a>

### Удалённый доступ, аккаунты и ключи хаба

Пользуйтесь хабом откуда угодно на своём домене (`https://hub.example.com`). В **Settings › Public access** вставьте
API-токен Cloudflare, выберите зону и поддомен, и хаб настроит Cloudflare Tunnel и DNS-запись. Запускается ваш
установленный `cloudflared`, ничего не поставляется в комплекте. Нет домена? Используйте быстрый туннель
`trycloudflare.com`. Публичный доступ по умолчанию выключен, и на публичном имени хоста ничего не доступно анонимно:

- **Аккаунты.** Владелец после входа получает полную панель (пароль argon2id и необязательная 2FA TOTP). Обычные
  аккаунты, которые вы создаёте, видят расход своих ключей и могут общаться в чате через свои ключи.
- **Ключи хаба** (`sk-hub-u-…`). У каждого человека или инструмента свой ключ с дневными и месячными лимитами
  токенов, лимитами в USD, запросами в минуту, glob-масками моделей и сроком действия. При превышении лимита запрос
  получает `429` или `403` в формате ошибок самого клиента с указанием лимита и времени сброса. Ключи хранятся в виде
  хешей, показываются один раз и отзываются мгновенно.
- **Журнал аудита** входов, неудачных входов и изменений ключей, пользователей и настроек с IP клиента.

Подробнее: [docs/remote-access.md](../../docs/remote-access.md).

<a id="run-it-for-your-team-vps--docker"></a>

### Хаб для всей команды (VPS / Docker)

Один хаб на всю компанию: администратор добавляет API-ключи, за которые платит компания, а каждый сотрудник
получает аккаунт и собственный ключ хаба с лимитами токенов, USD, частоты и моделей. **Серверный режим** считает
каждый запрос публичным: вход владельца (+ 2FA) для панели, ключи хаба для `/v1`, никакого admin-токена по HTTP и
никакого CLI Bridge (подписки личные). Ключи провайдеров шифруются при хранении ключом, который вы держите вне тома
с данными. На сервере `hub/free` пропускает пробные ключи NVIDIA NIM и Cohere, потому что условия пробного доступа
покрывают личную оценку владельцем ключа, а не общий хаб компании (администратор может включить их обратно).

```sh
git clone https://github.com/modoro-digital/9AiHub.git && cd 9AiHub/deploy
cp .env.example .env                                  # HUB_DOMAIN=hub.example.com
mkdir -p secrets && openssl rand -hex 32 > secrets/9aihub_secrets_key
sudo chown 10001:10001 secrets/9aihub_secrets_key && sudo chmod 400 secrets/9aihub_secrets_key
docker compose up -d                                  # 9AIHub + Caddy (automatic HTTPS)
docker compose exec 9aihub 9aihub user add admin --owner
```

Compose-файл скачивает `ghcr.io/modoro-digital/9aihub` (linux/amd64 и linux/arm64; закрепить версию можно через
`NINEAIHUB_VERSION=0.3.0` в `deploy/.env`). Образ публикует release-workflow, поэтому он появляется чуть позже
файлов релиза. Чтобы собрать образ из этого checkout, раскомментируйте строку `build:` в `deploy/docker-compose.yml`.

Затем войдите на `https://hub.example.com`. Без Docker: `9aihub serve --server --public-url
https://hub.example.com` за любым обратным прокси с TLS, с unit-файлом systemd из
[`deploy/9aihub.service`](../../deploy/9aihub.service). Резервные копии, обновления, ротация ключей и файрвол:
[docs/server-mode.md](../../docs/server-mode.md).

<a id="supported-tools"></a>

## Поддерживаемые инструменты

| Клиент | Настройка | Как |
|---|---|---|
| **Claude Code** | Авто + маппинг моделей | Прописывает `ANTHROPIC_BASE_URL` и `ANTHROPIC_AUTH_TOKEN` в `~/.claude/settings.json`. Может также сопоставить уровни Opus / Sonnet / Haiku, сабагентов и стартовую модель с любой целью 9AIHub (`9aihub connect claude-code --map opus=hub/best --map haiku=hub/cheap`). |
| **OpenCode** | Авто + маппинг моделей | Добавляет провайдера `9aihub` (`@ai-sdk/openai-compatible`), `model` и при желании `small_model` в `~/.config/opencode/opencode.json`. |
| **Qwen Code** | Авто + маппинг моделей | Добавляет запись `modelProviders.openai`, выбирает тип аутентификации OpenAI и задаёт `model.name` в `~/.qwen/settings.json`. |
| **Factory Droid** | Авто + маппинг моделей | Добавляет до трёх записей `9AIHub · <model>` в `customModels` в `~/.factory/settings.json`. |
| **DeepSeek Harness** | Авто | Задаёт `DEEPSEEK_BASE_URL` и `DEEPSEEK_API_KEY` в `~/.dsh/.env` (`9aihub connect dsh`). Маршрут DeepSeek работает по Anthropic Messages; `deepseek-*` можно перенаправить через `model_map`. |
| **Cline**, **Roo Code**, **Kilo Code** | Вручную | Провайдер OpenAI Compatible с base URL `http://127.0.0.1:31391/v1` и вашим ключом `sk-hub-…`. Эти расширения хранят настройки в хранилище редактора, поэтому записать их мы не можем. |
| **Continue** | Вручную | Модель `provider: openai` с `apiBase` в `~/.continue/config.yaml`. |
| **Zed** | Вручную | `language_models.openai_compatible` в настройках Zed; ключ вводится в Agent Panel. |
| **Crush**, **Goose**, **Aider** | Вручную | Собственный completions-провайдер (`crushrc`), провайдер OpenAI с `OPENAI_HOST` (`goose configure`) или `openai-api-base` + `openai/<model>` (aider). |
| **Codex CLI** | Авто + маппинг моделей | Добавляет провайдера `[model_providers.9aihub]` с `wire_api = "responses"`, а также `model_provider` и `model` в `~/.codex/config.toml`. Codex общается с OpenAI **Responses API** в 9AIHub (`/v1/responses`), который маршрутизирует к любому провайдеру. |
| **Cursor** | Не поддерживается | Cursor вызывает пользовательские эндпоинты со своих серверов, поэтому хаб на `127.0.0.1` для него недоступен. Открывать 9AIHub в интернет не поддерживается и не рекомендуется. |

`connect` один раз сохраняет резервную копию исходного файла (`<file>.9aihub.bak`), пишет атомарно, отказывается трогать
файл, который не может разобрать, и точно записывает, что изменил, чтобы `disconnect` восстановил только это.
Подробности и источники по каждому клиенту: [docs/clients.md](../../docs/clients.md).

Любой другой инструмент, который говорит на OpenAI Chat Completions, OpenAI Responses API (без состояния) или Anthropic
Messages, тоже работает: укажите ему
`http://127.0.0.1:31391/v1` (OpenAI) или `http://127.0.0.1:31391` (Anthropic) и ваш ключ `sk-hub-…`.

<a id="providers"></a>
<a id="supported-providers"></a>

## Поддерживаемые провайдеры

Сгенерировано из [`providers/*.toml`](../../providers/): 118 API- и локальных провайдеров (три подключаемые по
желанию записи CLI Bridge описаны в разделе [CLI Bridge](#cli-bridge-experimental-opt-in)). Цены и списки моделей
проверены 2026-12-21 и 2026-12-22. Полная таблица с id, уровнями, числом моделей, бесплатными тарифами и примечаниями
есть в [английском README](../../README.md#providers).

- **Лаборатории моделей (16):** OpenAI, Anthropic, Google Gemini, xAI, Mistral, Cohere, DeepSeek, Meta, Amazon Nova, AI21, Arcee, Reflection AI, Sakana AI, poolside, WRITER, Upstage
- **Быстрый инференс и GPU-облака (28):** Groq, Cerebras, Fireworks, Together, Hyperbolic, Nebius, Chutes, SambaNova, DeepInfra, Novita, Baseten, Parasail, FriendliAI, Crusoe, GMI Cloud, Featherless, Inception, Morph, Doubleword, Tenstorrent, W&B (CoreWeave), Prime Intellect, NEAR AI, Phala, Tinfoil, Synthetic, Tinker, Ollama Cloud
- **Шлюзы и агрегаторы (13):** OpenRouter, NVIDIA NIM, Vercel AI Gateway, Requesty, Hugging Face, AI/ML API, Kilo, LLM Gateway, OpenCode Console, Abacus.AI, Poe, Venice, Cortecs
- **Гиперскейлеры и платформы (8):** Amazon Bedrock, Azure OpenAI, Cloudflare Workers AI, Oracle OCI, Snowflake Cortex, DigitalOcean, Vultr, Hetzner
- **Европа (8):** Scaleway, OVHcloud, STACKIT, Infomaniak, evroc, Berget, Regolo, CloudFerro
- **Китай и Азия (22):** Qwen (Model Studio, Bailian), Z.ai / Zhipu, Moonshot Kimi (+ Китай), MiniMax (+ Китай), SiliconFlow (+ Китай), StepFun, Baidu Qianfan, Volcano Engine Ark, BytePlus, Tencent TokenHub, Huawei MaaS, SenseNova, Xiaomi MiMo, LongCat, Qiniu, ModelScope, Sarvam
- **Локальные серверы, без ключа (23):** Ollama, LM Studio, vLLM, llama.cpp, Jan, SGLang, LocalAI, TGI, Docker Model Runner, Xinference, LiteLLM Proxy, KoboldCpp, TabbyAPI, GPT4All, text-generation-webui, Lemonade, mistral.rs, exo, LMDeploy, llamafile, RamaLama, llama-swap, MLX LM

Чтобы добавить провайдера с уже поддерживаемым wire format, нужен один TOML-файл и одна строка на Rust во
встроенном списке. См. [docs/adding-a-provider.md](../../docs/adding-a-provider.md).

<a id="configuration"></a>

## Конфигурация

`config.toml` создаётся при первом запуске со свежим локальным ключом и встроенными профилями.

| ОС | Конфигурация (`config.toml`, `providers/`) | Данные (`9aihub.db`) |
|---|---|---|
| Linux | `~/.config/9aihub/` | `~/.local/share/9aihub/` |
| macOS | `~/Library/Application Support/9aihub/` | там же |
| Windows | `%APPDATA%\9aihub\` | там же |

| Переменная | Действие |
|---|---|
| `NINEAIHUB_HOME` | Хранить всё (конфигурацию, провайдеров, базу данных, файл секретов) в одном этом каталоге |
| `NINEAIHUB_SECRETS=file` | Хранить API-ключи в `secrets.json` с правами `0600` вместо системного хранилища ключей (headless-серверы, CI) |

```toml
host = "127.0.0.1"
port = 31391
api_key = "sk-hub-…"          # generated proxy key; clients send it as Bearer / x-api-key on /v1
admin_token = "sk-hub-admin-…" # generated; desktop app and CLI only, for /api (never put it in a tool)
retention_days = 30

[router]
default_profile = "balanced"

# Rewrite client model names before routing. Longest matching glob wins.
[router.model_map]
"claude-*" = "hub/balanced"
"gpt-*"    = "hub/cheap"

[[router.profiles]]
id = "work"
description = "Sonnet first, DeepSeek as a capped fallback"

  [[router.profiles.tiers]]
  name = "primary"
  targets = ["anthropic/claude-sonnet-5-5", "openrouter/anthropic/claude-sonnet-5.5"]

  [[router.profiles.tiers]]
  name = "cheap"
  targets = ["deepseek/deepseek-flash"]
  daily_budget_usd = 2.0

[squeeze]
enabled = true
min_chars = 400
max_chars = 24000
exempt_tools = []
```

Список `profiles` заменяет встроенные профили, поэтому сохраните сгенерированные записи `best`/`balanced`/`cheap`,
если они вам ещё нужны. Полный справочник: [docs/configuration.md](../../docs/configuration.md).

<a id="privacy--security"></a>

## Приватность и безопасность

- **Только локально.** Роутер слушает `127.0.0.1` и отвечает только на имена `Host`, указывающие на
  эту машину (защита от DNS rebinding).
- **Два секрета.** AI-инструменты получают прокси-ключ (`sk-hub-…`), который работает только на `/v1/*`. Административному
  API (`/api/*`: аккаунты, настройки, конфигурации клиентов) нужен отдельный админский токен
  (`sk-hub-admin-…`), который никогда не записывается в конфигурацию инструментов и отвечает только на loopback-запросы
  без заголовков `Forwarded`/`X-Forwarded-For`, поэтому через туннели он недоступен. Утёкшая конфигурация
  инструмента не позволит прочитать или перенаправить ваши ключи провайдеров.
- **Ключи привязаны к своему эндпоинту.** Чтобы сменить base URL аккаунта на другой хост, нужно
  заново ввести его API-ключ.
- **Ключи в системном хранилище** (macOS Keychain, Windows Credential Manager, Secret Service в Linux).
  Если хранилища нет, ключи пишутся в файл `0600`, и 9AIHub вас предупреждает. Бэкенд, выбранный при
  первом использовании, запоминается, чтобы ключи не «пропадали», если доступность хранилища изменится. Ключи никогда
  не попадают в SQLite и логи.
- **В логах только метаданные.** Журнал хранит модель, токены, стоимость, задержку, статус и причину маршрутизации,
  но не ваши промпты и ответы. Текст ошибок провайдера обрезается до 300 символов, а всё, что
  похоже на ключ, маскируется.
- **Доступ только для чтения включается явно.** Токен просмотра (`sk-hub-view-…`) читает только замаскированные
  метаданные на `/view/api/*`, ограничен по частоте и отзывается командой `9aihub share --revoke`.
- **Чат остаётся на вашей машине.** Экран Chat десктопного приложения хранит переписку только в локальном
  IndexedDB приложения. Она отправляется провайдеру, с которым вы общаетесь, и никогда не пишется в логи хаба
  и не передаётся по ссылке просмотра. Удалили переписку — её больше нет.
- **Секреты маскируются до отправки.** [Secret Shield](../../docs/secret-shield.md) заменяет API-ключи, токены,
  приватные ключи, секреты из `.env` и каждый сохранённый в хабе ключ провайдера плейсхолдерами до того, как запрос
  уйдёт к любому провайдеру, и восстанавливает их только в ответе вашему локальному инструменту. Таблица
  соответствий живёт в памяти в рамках одного запроса; логи и панель видят только количество и типы.
- **Вышедшие из-под контроля агенты останавливаются.** [Runaway Guard](../../docs/runaway-guard.md) предупреждает,
  а затем блокирует сессию агента, которая зациклилась или перерасходует, в памяти и только по хешам.
- **Публичный доступ включается вручную и никогда не бывает анонимным.** На публичном имени хоста панель требует
  аккаунт (cookie `Secure; HttpOnly; SameSite=Strict`, CSRF-токены, ограничение частоты входа и блокировка), а
  `/v1/*` требует ключ хаба. Admin-токен там отклоняется.
- **Никакой телеметрии.** 9AIHub общается только с провайдерами, которые вы настроили: никакой аналитики, никаких
  отчётов о сбоях. Единственное исключение, которое можно отключить, это проверка [каталога моделей](../../docs/catalog.md):
  раз в день анонимный `GET` публичного подписанного файла на GitHub (без идентификаторов, только
  `User-Agent: 9aihub/<version>`). Отключается через `[catalog] auto_update = false`.

Нашли уязвимость? См. [SECURITY.md](../../SECURITY.md).

<a id="subscriptions--terms-of-service"></a>

## Подписки и условия использования

9AIHub **никогда не читает, не хранит и не проксирует OAuth-токены подписок** (Claude Pro/Max, ChatGPT Plus
и подобные). Он работает с **официальными API-ключами** каждого провайдера.

Потребительские подписки лицензированы для собственных приложений вендора. Например, Anthropic не разрешает
сторонним инструментам маршрутизировать запросы через учётные данные планов Free, Pro или Max или выступать посредником для
сессионных токенов Claude.ai. См. страницу Anthropic
[Claude Code legal and compliance](https://code.claude.com/docs/en/legal-and-compliance).
Пропуск токена подписки через прокси поставит ваш аккаунт под угрозу, поэтому мы этого не делаем.

<a id="cli-bridge-experimental-opt-in"></a>

### CLI Bridge (экспериментально, включается вручную)

*CLI Bridge* запускает **ваш собственный установленный официальный CLI без изменений** (Claude Code `claude -p`,
`codex exec`, Gemini CLI), который входит в аккаунт через штатный механизм вендора. 9AIHub лишь запускает CLI
подпроцессом в пустой временной папке, отключая или ограничивая собственные инструменты CLI. Файлы с учётными данными
CLI он никогда не читает.

```sh
claude login                      # the vendor's own sign-in, once
9aihub bridge test claude-cli
9aihub bridge enable claude-cli   # then use hub/subscription or claude-cli/default
```

Ограничения, о которых стоит знать: только текст (запросы с инструментами клиента по умолчанию идут мимо bridge), несколько секунд
на запуск каждого запроса, каждый CLI добавляет свой системный промпт, только локальные запросы, по умолчанию два
одновременных запуска на CLI, стоимость отображается как $0 "subscription". **Запускается ваш официальный CLI; за
соблюдение условий вендора отвечаете вы, и функция рассчитана на личное интерактивное использование.**
Подробнее: [docs/cli-bridge.md](../../docs/cli-bridge.md).

<a id="roadmap"></a>

## Дорожная карта

**Дальше**
- **Автоматическое перенаправление при переполнении контекста** на модель с бо́льшим контекстом
- **Подписанные десктопные сборки** (нотаризация на macOS, подпись кода на Windows), затем Homebrew cask для десктопного приложения

Вне рамок проекта: «бесплатные» провайдеры на основе веб-скрейпинга, MITM-перехват, повторное использование токенов подписок, эндпоинты для изображений и аудио.

<a id="faq"></a>

## Частые вопросы

### 9AIHub бесплатный и с открытым исходным кодом?

Да. Код под лицензией MIT и лежит на GitHub. Сам 9AIHub ничего не стоит: вы платите провайдерам напрямую
за то, что используете со своими API-ключами, или пользуетесь бесплатными тарифами (Cohere, NVIDIA NIM) и локальными
моделями через Ollama.

### Отправляет ли он мои промпты куда-то, кроме выбранного провайдера?

Нет. Никакого сервера 9AIHub посередине нет. Роутер работает на вашем компьютере, слушает `127.0.0.1` и отправляет
каждый запрос прямо провайдеру, которого выбрал профиль. Телеметрии нет, а журнал хранит только метаданные, никогда
промпты или ответы. Промпт, отправленный облачному провайдеру, конечно, покидает ваш компьютер, ведь провайдер должен
его прочитать, но API-ключи и токены в нём сначала маскирует [Secret Shield](../../docs/secret-shield.md). Если нужно,
чтобы всё оставалось локально, маршрутизируйте на Ollama. См. [Приватность и безопасность](#privacy--security).

### Какие инструменты поддерживаются?

Claude Code, Codex CLI, OpenCode, Qwen Code, Factory Droid и DeepSeek Harness подключаются автоматически. Для Cline, Roo
Code, Kilo Code, Continue, Zed, Crush, Goose и Aider нужно несколько ручных шагов, которые 9AIHub
печатает за вас. Любой другой инструмент, говорящий на OpenAI Chat Completions, OpenAI Responses API или Anthropic
Messages, тоже работает. Cursor — нет, потому что он вызывает пользовательские эндпоинты со своих серверов.
См. [Поддерживаемые инструменты](#supported-tools).

### Можно ли использовать мою подписку Claude или ChatGPT?

Не через её токены. 9AIHub работает с официальными API-ключами и никогда не читает, не хранит и не проксирует
OAuth-токены подписок. Экспериментальный, включаемый вручную [CLI Bridge](#cli-bridge-experimental-opt-in) вместо
этого управляет вашим собственным установленным официальным CLI. В остальном используйте API-ключи, бесплатные тарифы
или локальные модели. См. [Подписки и условия использования](#subscriptions--terms-of-service).

### Может ли команда пользоваться одним хабом?

Да. Запустите его на VPS в [серверном режиме](#run-it-for-your-team-vps--docker): администратор добавляет API-ключи,
за которые платит компания, и выдаёт каждому аккаунт и ключ хаба с собственными лимитами токенов, USD, частоты и
моделей, плюс журнал аудита. Делитесь так API-ключами, а не личными подписками: Claude Pro/Max, ChatGPT Plus и
похожие планы персональные, поэтому в серверном режиме CLI Bridge выключен.

### Почему Rust?

Роутер весь день стоит перед каждым вашим запросом, поэтому он должен быть маленьким, предсказуемым и
безопасным. Rust даёт нам один нативный бинарник ~15 МБ, который в простое занимает около 26 МБ RAM, не требует
среды выполнения Node или Docker и запрещает `unsafe`-код во всех crate. То же ядро работает внутри десктопного приложения.

### Чем это отличается от прямых вызовов провайдеров?

Вы получаете один эндпоинт и один локальный ключ для всех инструментов вместо отдельной конфигурации на каждый инструмент и провайдера.
Кроме того: фолбэк между уровнями, провайдерами и ключами до отправки первого байта, Squeeze
для сокращения шумного вывода инструментов, журнал экономии со стоимостью каждого запроса, дневные бюджеты по уровням и
причина маршрутизации для каждого запроса.

### Можно ли работать полностью локально?

Да. Ollama — встроенный провайдер, которому не нужен ключ, а профили `hub/balanced` и `hub/cheap`
уже заканчиваются уровнем `local`. Создайте профиль только с Ollama, и ни один запрос
не покинет вашу машину.

### Подписаны ли десктопные сборки?

Пока нет. При первом запуске ОС выдаст предупреждение; следуйте разделу
[Запуск неподписанного десктопного приложения](#opening-the-unsigned-desktop-app), проверьте сумму SHA-256 или используйте
CLI и панель в браузере.

<a id="contributing"></a>

## Участие в разработке

Самый быстрый способ помочь: **добавить провайдера или исправить цену модели. Это pull request с TOML.**
Начните с [docs/adding-a-provider.md](../../docs/adding-a-provider.md) и [CONTRIBUTING.md](../../CONTRIBUTING.md).

Документация (на английском): [Getting started](../../docs/getting-started.md) · [Configuration](../../docs/configuration.md) ·
[Profiles & routing](../../docs/profiles-and-routing.md) · [Squeeze](../../docs/squeeze.md) ·
[Clients](../../docs/clients.md) · [Desktop app](../../docs/desktop.md) · [Remote dashboard](../../docs/remote-dashboard.md) ·
[Architecture](../../docs/architecture.md) · [Admin API](../../docs/admin-api.md) · [Changelog](../../CHANGELOG.md)

<a id="license"></a>

## Лицензия

[MIT](../../LICENSE). Лицензии сторонних компонентов см. в [NOTICE](../../NOTICE).
