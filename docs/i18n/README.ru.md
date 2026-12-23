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

[Быстрый старт](#quick-start) · [Возможности](#features) · [Поддерживаемые инструменты](#supported-tools) · [Провайдеры](#providers) · [FAQ](#faq) · [Changelog](../../CHANGELOG.md)

[🇬🇧 English](../../README.md) · [🇨🇳 简体中文](README.zh-CN.md) · [🇯🇵 日本語](README.ja.md) · [🇰🇷 한국어](README.ko.md) · [🇪🇸 Español](README.es.md) · [🇧🇷 Português (Brasil)](README.pt-BR.md) · 🇷🇺 **Русский** · [🇩🇪 Deutsch](README.de.md) · [🇫🇷 Français](README.fr.md) · [🇻🇳 Tiếng Việt](README.vi.md) · [🇮🇩 Bahasa Indonesia](README.id.md)

> Этот перевод описывает загрузку v0.2.0. Новое в `main` (118 провайдеров, бесплатные тарифы, отслеживание квот, комбо-модели, аккаунты и ключи хаба, командный хаб на VPS, CLI Bridge) — в [английском README](../../README.md).

![Десктопное приложение 9AIHub: обзор](../../docs/images/overview.png)

</div>

> [!NOTE]
> Этот перевод может отставать от английского README, который является основным источником. Улучшения через pull request приветствуются.

> **Статус: v0.2.** Роутер, CLI и десктопное приложение работают от начала до конца с API-ключами 22 провайдеров
> и 13 инструментами для программирования. Это ранняя версия: возможны шероховатости и изменения конфигурации до 1.0.
> Баги и идеи — в [Issues](https://github.com/modoro-digital/9AiHub/issues).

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
- **Homebrew** (macOS, Linux): `brew install modoro-digital/tap/9aihub` (CLI со встроенной панелью; для десктопного приложения cask пока нет, так как оно не подписано).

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
| `9aihub add-key <provider> [--label L] [--base-url URL]` | Добавляет аккаунт провайдера; ключ читается из stdin (или запрашивается) |
| `9aihub providers` | Список провайдеров и настроенных аккаунтов |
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

Профили — это обычная конфигурация: редактируйте их, добавляйте свои, задавайте дневной бюджет на уровень.
Подробнее: [docs/profiles-and-routing.md](../../docs/profiles-and-routing.md).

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

<a id="supported-tools"></a>

## Поддерживаемые инструменты

| Клиент | Настройка | Как |
|---|---|---|
| **Claude Code** | Авто + маппинг моделей | Прописывает `ANTHROPIC_BASE_URL` и `ANTHROPIC_AUTH_TOKEN` в `~/.claude/settings.json`. Может также сопоставить уровни Opus / Sonnet / Haiku, сабагентов и стартовую модель с любой целью 9AIHub (`9aihub connect claude-code --map opus=hub/best --map haiku=hub/cheap`). |
| **OpenCode** | Авто + маппинг моделей | Добавляет провайдера `9aihub` (`@ai-sdk/openai-compatible`), `model` и при желании `small_model` в `~/.config/opencode/opencode.json`. |
| **Qwen Code** | Авто + маппинг моделей | Добавляет запись `modelProviders.openai`, выбирает тип аутентификации OpenAI и задаёт `model.name` в `~/.qwen/settings.json`. |
| **Factory Droid** | Авто + маппинг моделей | Добавляет до трёх записей `9AIHub · <model>` в `customModels` в `~/.factory/settings.json`. |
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

Сгенерировано из [`providers/*.toml`](../../providers/). Цены и списки моделей проверены 2026-12-21.

| Провайдер | Id | Уровень по умолчанию | Wire format | Моделей | Примечания |
|---|---|---|---|---|---|
| Alibaba Cloud Model Studio (Qwen) | `dashscope` | cheap | `openai-chat` | 3 | Международный регион (Сингапур); ключи привязаны к региону |
| Anthropic | `anthropic` | paid | `anthropic-messages` | 4 | |
| Cerebras | `cerebras` | cheap | `openai-chat` | 3 | Лимиты контекста платного тарифа |
| Chutes | `chutes` | paid | `openai-chat` | 4 | Открытый каталог |
| Cohere | `cohere` | free | `openai-chat` | 1 | OpenAI Compatibility API; Command A+ бесплатен до rate limit |
| DeepSeek | `deepseek` | cheap | `openai-chat` | 2 | |
| Fireworks AI | `fireworks` | paid | `openai-chat` | 4 | Открытый каталог: любой путь `accounts/<owner>/models/<model>` |
| Google Gemini | `gemini` | paid | `gemini` | 6 | |
| Groq | `groq` | cheap | `openai-chat` | 3 | |
| Hyperbolic | `hyperbolic` | paid | `openai-chat` | 5 | Открытый каталог; вызов инструментов документирован только для моделей GLM |
| MiniMax | `minimax` | cheap | `anthropic-messages` | 4 | Anthropic-совместимый эндпоинт |
| Mistral AI | `mistral` | paid | `openai-chat` | 4 | |
| Moonshot AI (Kimi) | `moonshot` | cheap | `anthropic-messages` | 3 | Anthropic-совместимый эндпоинт |
| Nebius Token Factory | `nebius` | paid | `openai-chat` | 8 | Открытый каталог |
| NVIDIA NIM (API Catalog) | `nvidia` | free | `openai-chat` | 3 | Открытый каталог; бесплатные пробные эндпоинты, без цены за токен |
| Ollama (local) | `ollama` | local | `openai-chat` | 4 | Открытый каталог: любой скачанный тег модели; ключ не нужен |
| OpenAI | `openai` | paid | `openai-chat` | 4 | |
| OpenRouter | `openrouter` | paid | `openai-chat` | 11 | Открытый каталог: любой slug `vendor/model` |
| SiliconFlow | `siliconflow` | paid | `openai-chat` | 4 | Открытый каталог (международный сайт) |
| Together AI | `together` | paid | `openai-chat` | 6 | Открытый каталог |
| xAI (Grok) | `xai` | paid | `openai-chat` | 3 | Цены удваиваются для промптов от 200K токенов |
| Z.ai (GLM) | `zai` | cheap | `anthropic-messages` | 4 | Anthropic-совместимый эндпоинт |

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
- **Никакой телеметрии.** 9AIHub общается только с провайдерами, которые вы настроили: никакой аналитики,
  никаких отчётов о сбоях, никаких проверок обновлений.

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

**Запланировано, экспериментально, ещё не выпущено:** *CLI Bridge*, который запускает **вашу собственную установленную
немодифицированную официальную CLI** (например, `claude -p`), входящую через собственный механизм вендора. 9AIHub никогда
не видит учётные данные. Поскольку эти CLI — агенты со своими инструментами и промптами, мост подойдёт
скорее для чата, планирования и ревью, чем для полноценных агентных циклов. Он будет включаться явно, работать только локально
и сопровождаться заметкой об условиях использования для каждого вендора.

<a id="roadmap"></a>

## Дорожная карта

**Далее**
- **CLI Bridge** для официальных CLI вендоров (включается явно, экспериментально)
- **Фолбэк при пустом стриме** и автоматическая перемаршрутизация на модель с большим контекстом при переполнении контекста

Вне рамок проекта: «бесплатные» провайдеры через веб-скрейпинг, MITM-перехват, эндпоинты изображений и аудио, многопользовательский серверный режим.

<a id="faq"></a>

## Частые вопросы

### 9AIHub бесплатный и с открытым исходным кодом?

Да. Код под лицензией MIT и лежит на GitHub. Сам 9AIHub ничего не стоит: вы платите провайдерам напрямую
за то, что используете со своими API-ключами, или пользуетесь бесплатными тарифами (Cohere, NVIDIA NIM) и локальными
моделями через Ollama.

### Отправляет ли он мои промпты куда-то, кроме выбранного провайдера?

Нет. Никакого сервера 9AIHub посередине нет. Роутер работает на вашей машине, слушает `127.0.0.1`
и отправляет каждый запрос напрямую провайдеру, которого выбрал ваш профиль. Телеметрии нет, а журнал хранит
только метаданные, никогда не промпты и не ответы. Промпт, отправленный облачному провайдеру, конечно,
покидает вашу машину — провайдеру нужно его прочитать. Если хотите, чтобы всё оставалось локально, маршрутизируйте на Ollama.
См. [Приватность и безопасность](#privacy--security).

### Какие инструменты поддерживаются?

Claude Code, Codex CLI, OpenCode, Qwen Code и Factory Droid подключаются автоматически. Для Cline, Roo
Code, Kilo Code, Continue, Zed, Crush, Goose и Aider нужно несколько ручных шагов, которые 9AIHub
печатает за вас. Любой другой инструмент, говорящий на OpenAI Chat Completions, OpenAI Responses API или Anthropic
Messages, тоже работает. Cursor — нет, потому что он вызывает пользовательские эндпоинты со своих серверов.
См. [Поддерживаемые инструменты](#supported-tools).

### Можно ли использовать мою подписку Claude или ChatGPT?

Сейчас нет. 9AIHub работает с официальными API-ключами и никогда не читает, не хранит и не проксирует OAuth-токены
подписок. *CLI Bridge*, управляющий вашей собственной установленной официальной CLI, запланирован как экспериментальная
функция с явным включением, но пока не выпущен. До тех пор используйте API-ключи, бесплатные тарифы или локальные
модели. См. [Подписки и условия использования](#subscriptions--terms-of-service).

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
