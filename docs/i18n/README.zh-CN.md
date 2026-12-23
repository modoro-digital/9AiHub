<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../../docs/images/brand/logo-b-lockup-dark-bg.png">
  <img alt="9AIHub" src="../../docs/images/brand/logo-b-lockup-light-bg.png" width="360">
</picture>

**一个真正能在公司里跑起来的 AI 路由器。**

**用 Rust 构建 🦀。** 一个本地端点，同时服务 Claude Code、Codex、Cline、OpenCode 等工具。

单个约 15 MB 的原生二进制文件，内存安全，空闲时约占 26 MB 内存。无需 Node，无需 Docker。<br>
智能故障转移、多账号密钥、可解释的路由，并减少嘈杂工具输出消耗的 token。

[![CI](https://github.com/modoro-digital/9AiHub/actions/workflows/ci.yml/badge.svg)](https://github.com/modoro-digital/9AiHub/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/modoro-digital/9AiHub?include_prereleases&sort=semver)](https://github.com/modoro-digital/9AiHub/releases)
[![Downloads](https://img.shields.io/github/downloads/modoro-digital/9AiHub/total)](https://github.com/modoro-digital/9AiHub/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](../../LICENSE)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-dea584?logo=rust&logoColor=white)](https://www.rust-lang.org)
[![Platforms](https://img.shields.io/badge/platform-macOS%20%C2%B7%20Windows%20%C2%B7%20Linux-lightgrey)](https://github.com/modoro-digital/9AiHub/releases)
[![GitHub stars](https://img.shields.io/github/stars/modoro-digital/9AiHub?style=social)](https://github.com/modoro-digital/9AiHub/stargazers)

[快速开始](#quick-start) · [功能](#features) · [支持的工具](#supported-tools) · [服务商](#providers) · [FAQ](#faq) · [更新日志](../../CHANGELOG.md)

[🇬🇧 English](../../README.md) · 🇨🇳 **简体中文** · [🇯🇵 日本語](README.ja.md) · [🇰🇷 한국어](README.ko.md) · [🇪🇸 Español](README.es.md) · [🇧🇷 Português (Brasil)](README.pt-BR.md) · [🇷🇺 Русский](README.ru.md) · [🇩🇪 Deutsch](README.de.md) · [🇫🇷 Français](README.fr.md) · [🇻🇳 Tiếng Việt](README.vi.md) · [🇮🇩 Bahasa Indonesia](README.id.md)

> 本译文对应 v0.2.0 下载版。`main` 上的新功能（118 个提供商、免费额度、配额跟踪、组合模型、账户与 Hub 密钥、VPS 团队部署、CLI Bridge）请见[英文 README](../../README.md)。

![9AIHub 桌面应用：总览](../../docs/images/overview.png)

</div>

> [!NOTE]
> 本译文可能落后于英文 README，英文版为唯一权威来源。欢迎通过 pull request 改进译文。

> **状态：v0.2。** 路由器、CLI 和桌面应用已完整打通，支持 22 家服务商的 API 密钥
> 和 13 款编程工具。这仍是早期软件：难免有粗糙之处，1.0 之前配置也可能变化。
> 欢迎在 [Issues](https://github.com/modoro-digital/9AiHub/issues) 中反馈问题和想法。

---

<a id="why-9aihub"></a>

## 为什么需要 9AIHub

你在一个终端里用 Claude Code，另一个终端里用 OpenCode，编辑器里还开着 Cline。每个工具都要自己的密钥、
自己的 base URL、自己的配置文件。一个密钥触发限流，agent 就卡住了。想知道这些加起来花了多少钱，
得打开五个控制台。

| 问题 | 9AIHub 的做法 |
|---|---|
| 每个工具都要单独配置 | `9aihub connect claude-code` 帮你写好配置并做备份。`9aihub disconnect` 恢复原样。 |
| 一个 429，agent 就停了 | **Profile** 在第一个字节到达你的工具之前，跨层级和服务商自动故障转移。 |
| “为什么用了*那个*模型？” | 每个请求都会记录路由到这里的**原因**：哪些候选被跳过、为什么跳过。 |
| 同一服务商有多个密钥 | **多账号**轮询，按密钥冷却。被限流的密钥休息，其余继续工作。 |
| Agent 把巨大的 `git diff`、测试和构建日志塞进上下文 | **Squeeze** 在发送前压缩嘈杂的工具输出，从不改动文件读取内容。 |
| 不知道花了多少钱 | **节省账本**按请求、按天记录 token、费用以及 Squeeze 节省的部分。 |
| 开销失控 | 每个层级设置**每日预算**。某层级达到上限后，路由转到下一层级。 |

代理速度不是卖点。延迟来自模型，而不是路由器。真正的价值在于：一条命令完成配置、
路由可以解释、费用一目了然。

<a id="how-it-works"></a>

## 工作原理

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

1. 你的工具发出一个普通的 OpenAI Chat Completions、OpenAI Responses 或 Anthropic Messages 请求。
2. 9AIHub 将其解码为统一的内部格式，对工具结果执行 Squeeze，再根据你的 profile 选出一组有序的候选。
3. 它把请求翻译成服务商的 wire format（OpenAI、Anthropic 或 Gemini），以*你的工具*所用的格式流式返回结果，
   并把元数据写入本地 SQLite 账本。

<a id="quick-start"></a>

## 快速开始

### 1. 安装

```bash
# From source (Rust 1.85+; on Debian/Ubuntu first: sudo apt-get install pkg-config libdbus-1-dev)
cargo install --locked --git https://github.com/modoro-digital/9AiHub nineaihub
```

- **预编译二进制文件**覆盖 Linux（x86_64、aarch64）、macOS（Intel、Apple Silicon）和 Windows（x86_64），
  附在每个 [GitHub Release](https://github.com/modoro-digital/9AiHub/releases) 中，并带有 SHA-256 校验值。
- **桌面应用**安装包（`.dmg`、`.msi`/`.exe`、`.AppImage`/`.deb`）在同一发布页面，目前尚未签名。
- **Homebrew**（macOS、Linux）：`brew install modoro-digital/tap/9aihub`（内置仪表盘的 CLI；桌面应用尚未签名，暂无 cask）。

<a id="opening-the-unsigned-desktop-app"></a>

#### 打开未签名的桌面应用

桌面版目前还没有代码签名，所以第一次打开时系统会发出警告。
如果想确认文件确实来自我们，请先核对发布页面上的 SHA-256 校验值。

- **macOS：** 打开 `.dmg`，把 9AIHub 拖到 Applications，然后先打开一次，macOS 会拦截。
  进入 **系统设置 → 隐私与安全性**，向下滚动并点击 **仍要打开**，然后确认。
  （从 macOS 15 Sequoia 起，右键 → 打开 对未签名应用已不再有效。）
  如果 macOS 提示应用"已损坏"，运行一次 `xattr -dr com.apple.quarantine /Applications/9AIHub.app`。
- **Windows：** SmartScreen 显示 “Windows protected your PC”。点击 **More info**，然后点 **Run anyway**。
- **Linux：** `chmod +x 9AIHub_*.AppImage` 后运行，或安装 `.deb` 包。

不想运行未签名的应用？使用 CLI（上面的 `cargo install`），然后在浏览器中打开
`http://127.0.0.1:31391/` 查看控制台。

### 2. 运行、添加密钥、连接工具

```bash
9aihub                                          # start the router on http://127.0.0.1:31391
echo "$ANTHROPIC_API_KEY" | 9aihub add-key anthropic   # key is read from stdin, stored in your OS keychain
9aihub connect claude-code                      # point Claude Code at 9AIHub (backup + reversible)
```

重启 `claude`，运行 `/status`，应该能看到 9AIHub 的 base URL。就这么简单。
再添加更多密钥（`openai`、`gemini`、`openrouter`、`deepseek`），默认的 `hub/balanced` profile
就会把它们用作后备。

完整教程：[docs/getting-started.md](../../docs/getting-started.md)。

<a id="cli-at-a-glance"></a>

### CLI 速览

| 命令 | 作用 |
|---|---|
| `9aihub` / `9aihub serve [--host H] [--port P]` | 运行路由器（默认命令） |
| `9aihub connect <client>` | 把客户端配置为使用 9AIHub（自动客户端），或打印精确的手动步骤 |
| `9aihub disconnect <client>` | 只移除 9AIHub 写入的内容，并恢复被覆盖的值 |
| `9aihub clients` | 列出支持的客户端：已检测、已连接、自动或手动 |
| `9aihub status` | 显示路由器是否在运行、地址以及今天的数据 |
| `9aihub key [--show]` | 打印本地 `sk-hub-…` 客户端密钥（除非加 `--show`，否则打码） |
| `9aihub add-key <provider> [--label L] [--base-url URL]` | 添加服务商账号；密钥从 stdin 读取（或交互输入） |
| `9aihub providers` | 列出服务商和你已配置的账号 |
| `9aihub doctor [--network]` | 检查配置、端口、数据库、密钥和客户端设置；`--network` 还会为每个账号发送一个很小的测试请求 |

<a id="features"></a>

## 功能

### Profile：选策略，而不是选模型

把模型名设为 `hub/<profile>`，9AIHub 会按顺序遍历该 profile 的各个层级。在一个层级内，
按顺序尝试各个 target，每个服务商的多个账号轮询使用。如果直接写具体模型名
（`anthropic/claude-sonnet-5-5`，或只写 `claude-sonnet-5-5`），则绕过 profile。

**`hub/best`**：最强模型优先；仅在失败时回退。

| 层级 | Target |
|---|---|
| frontier | Claude Fable 5.2、GPT-6.3 Astra、Gemini 4 Carbon（先直连，再经 OpenRouter） |
| strong | Claude Opus 5.5、Gemini 4 Argon、经 OpenRouter 的 Claude Opus 5.5 |

**`hub/balanced`**（默认）：强力的中型模型，然后是低价服务商，最后是本地模型。

| 层级 | Target |
|---|---|
| primary | Claude Sonnet 5.5、GPT-6.2 Sol、Gemini Helium（先直连，再经 OpenRouter） |
| cheap | DeepSeek V4 Pro、DeepSeek V4.1 Flash（先直连，再 OpenRouter）、Gemini 3.8 Flash、Claude Haiku 5.5、GPT-6 Luna、… |
| local | Ollama `qwen3-coder`、`qwen3.5` |

**`hub/cheap`**：最便宜且够用的模型优先，然后是本地模型。

| 层级 | Target |
|---|---|
| cheap | DeepSeek V4.1 Flash、Claude Haiku 5.5、GPT-6 Luna、Gemini 3.5 Flash-Lite、DeepSeek V4 Pro（直连及经 OpenRouter） |
| local | Ollama `qwen3-coder`、`qwen3.5` |

Profile 就是普通配置：可以修改、添加自己的 profile，或为每个层级设置每日预算。
详见：[docs/profiles-and-routing.md](../../docs/profiles-and-routing.md)。

### 可解释的路由

日志中的每个请求都附带路由原因，例如：

```
model_map 'claude-*' → hub/balanced; balanced/cheap #2: deepseek/deepseek-flash via 'personal'
(skipped: anthropic key 'work' cooling down 42s for claude-sonnet-5-5, openai/gpt-6.2-sol: no enabled openai account, …)
```

先对错误分类，再决定怎么处理。认证和配额错误只冷却**该密钥**；限流只对**该密钥和该模型**退避；
5xx 和超时短暂冷却；错误的请求原样返回给你，绝不会让健康的密钥进入冷却。故障转移只发生在
第一个 token 流出之前，所以你永远不会收到一半来自这个模型、一半来自另一个模型的回答。

### Squeeze：更小的工具输出，同样的信号

编程 agent 会把原始命令输出直接塞进上下文：300 行全部通过的测试、`npm install` 进度条、
递归目录列表、巨大的 diff。Squeeze 在这些工具结果发往上游之前重写它们：去掉 ANSI 和进度重绘，
保留失败的测试并丢掉通过的测试，汇总目录列表，合并重复的构建行，并对超长输出只保留开头和结尾。

在我们录制的 10 个真实场景 fixture 上（cargo/pytest/go test、cargo build、npm install、git
diff/status/log、`ls -R`、`rg`），Squeeze 总共削减了 **82.6%** 的工具结果文本（单个 fixture 从 64%
到 99.6%；`git diff` 为 32%）。这些 fixture 是刻意挑选的嘈杂样本。真实会话中还有系统提示词、代码和
文件读取内容，Squeeze 从不触碰它们，所以**按会话计算的节省会小得多：设计目标是在大量调用工具的 agent
会话中减少约 20% 到 40% 的输入 token。** 我们还没有对完整会话做基准测试；请把这个区间当作目标，而不是测量结果。

Squeeze **从不**修改文件读取类工具（`Read`、`read_file`、`view`、…）或 `cat`/`head`/`sed`
这类命令，因为 agent 接下来的 Edit 调用必须逐字节匹配这些内容。短错误信息
（少于 4,000 个字符）原样通过。输出永远不会变长。
详见：[docs/squeeze.md](../../docs/squeeze.md)。

### 节省账本

每个请求都会记录输入/输出 token、缓存读写、费用（来自服务商 TOML 中的定价）、
Squeeze 节省的 token 以及对应的金额。桌面应用显示今天、7 天和 30 天的汇总。

### 多账号轮询

为同一服务商添加多个密钥（`--label work`、`--label personal`）。路由器在它们之间轮换，
并按密钥跟踪健康状态：冷却状态、最近错误、延迟、成功和失败次数。

### 预算

在任意层级上设置 `daily_budget_usd`。当天该层级的花费达到上限后，该层级会被跳过
（路由原因中也会注明），直到第二天。

### 桌面应用

一个 Tauri 2 托盘应用（React + TypeScript），路由器在进程内运行：总览、带路由原因的实时请求流、
服务商与密钥、profile、一键连接客户端、设置，以及 ⌘K 命令面板。关闭窗口后路由器仍在托盘中运行。

![实时请求](../../docs/images/live.png)

详见：[docs/desktop.md](../../docs/desktop.md)。

### Web 控制台与只读分享

`9aihub serve` 同时在 `http://127.0.0.1:31391/` 提供控制台。`9aihub share` 会打印一个
**只读链接**，供手机或另一台电脑查看：实时流量、用量和服务商健康状态，但不包含密钥、提示词或设置。
加上 `--tunnel cloudflare` 或 `--tunnel tailscale` 可以从其他网络访问（使用你已安装的工具，不内置任何东西）。
随时可以用 `9aihub share --revoke` 撤销。详见：[docs/remote-dashboard.md](../../docs/remote-dashboard.md)。

<a id="supported-tools"></a>

## 支持的工具

| 客户端 | 配置方式 | 做法 |
|---|---|---|
| **Claude Code** | 自动 + 模型映射 | 在 `~/.claude/settings.json` 中设置 `ANTHROPIC_BASE_URL` 和 `ANTHROPIC_AUTH_TOKEN`。可选地把 Opus / Sonnet / Haiku 层级、subagent 和启动模型映射到任意 9AIHub target（`9aihub connect claude-code --map opus=hub/best --map haiku=hub/cheap`）。 |
| **OpenCode** | 自动 + 模型映射 | 在 `~/.config/opencode/opencode.json` 中添加 `9aihub` provider（`@ai-sdk/openai-compatible`）、`model`，以及可选的 `small_model`。 |
| **Qwen Code** | 自动 + 模型映射 | 在 `~/.qwen/settings.json` 中添加 `modelProviders.openai` 条目，选择 OpenAI 认证类型并设置 `model.name`。 |
| **Factory Droid** | 自动 + 模型映射 | 在 `~/.factory/settings.json` 的 `customModels` 中添加最多三个 `9AIHub · <model>` 条目。 |
| **Cline**、**Roo Code**、**Kilo Code** | 手动 | OpenAI Compatible provider，base URL 为 `http://127.0.0.1:31391/v1`，配上你的 `sk-hub-…` 密钥。这些扩展把设置存在编辑器存储里，我们无法写入。 |
| **Continue** | 手动 | 在 `~/.continue/config.yaml` 中添加一个带 `apiBase` 的 `provider: openai` 模型。 |
| **Zed** | 手动 | Zed 设置中的 `language_models.openai_compatible`；密钥在 Agent Panel 中填写。 |
| **Crush**、**Goose**、**Aider** | 手动 | 自定义 completions provider（`crushrc`）、带 `OPENAI_HOST` 的 OpenAI provider（`goose configure`），或 `openai-api-base` + `openai/<model>`（aider）。 |
| **Codex CLI** | 自动 + 模型映射 | 在 `~/.codex/config.toml` 中添加 `wire_api = "responses"` 的 `[model_providers.9aihub]` provider，以及 `model_provider` 和 `model`。Codex 使用 9AIHub 的 OpenAI **Responses API**（`/v1/responses`），可路由到任意服务商。 |
| **Cursor** | 不支持 | Cursor 从它自己的服务器调用自定义端点，因此无法访问位于 `127.0.0.1` 的 hub。不支持也不建议把 9AIHub 暴露到公网。 |

`connect` 会把原始文件备份一次（`<file>.9aihub.bak`），以原子方式写入，拒绝修改无法解析的文件，
并精确记录改动内容，因此 `disconnect` 只恢复那部分。
各客户端的细节和来源：[docs/clients.md](../../docs/clients.md)。

任何支持 OpenAI Chat Completions、OpenAI Responses API（无状态）或 Anthropic Messages 的工具也都能用：
把它指向 `http://127.0.0.1:31391/v1`（OpenAI）或 `http://127.0.0.1:31391`（Anthropic），并使用你的 `sk-hub-…` 密钥。

<a id="providers"></a>
<a id="supported-providers"></a>

## 支持的服务商

由 [`providers/*.toml`](../../providers/) 生成。价格和模型列表核实于 2026-12-21。

| 服务商 | Id | 默认层级 | Wire format | 模型数 | 备注 |
|---|---|---|---|---|---|
| Alibaba Cloud Model Studio (Qwen) | `dashscope` | cheap | `openai-chat` | 3 | 国际站（新加坡）区域；密钥与区域绑定 |
| Anthropic | `anthropic` | paid | `anthropic-messages` | 4 | |
| Cerebras | `cerebras` | cheap | `openai-chat` | 3 | 付费档的上下文限制 |
| Chutes | `chutes` | paid | `openai-chat` | 4 | 开放目录 |
| Cohere | `cohere` | free | `openai-chat` | 1 | OpenAI Compatibility API；Command A+ 在触及限流前免费 |
| DeepSeek | `deepseek` | cheap | `openai-chat` | 2 | |
| Fireworks AI | `fireworks` | paid | `openai-chat` | 4 | 开放目录：任意 `accounts/<owner>/models/<model>` 路径 |
| Google Gemini | `gemini` | paid | `gemini` | 6 | |
| Groq | `groq` | cheap | `openai-chat` | 3 | |
| Hyperbolic | `hyperbolic` | paid | `openai-chat` | 5 | 开放目录；工具调用仅对 GLM 模型有文档说明 |
| MiniMax | `minimax` | cheap | `anthropic-messages` | 4 | Anthropic 兼容端点 |
| Mistral AI | `mistral` | paid | `openai-chat` | 4 | |
| Moonshot AI (Kimi) | `moonshot` | cheap | `anthropic-messages` | 3 | Anthropic 兼容端点 |
| Nebius Token Factory | `nebius` | paid | `openai-chat` | 8 | 开放目录 |
| NVIDIA NIM (API Catalog) | `nvidia` | free | `openai-chat` | 3 | 开放目录；免费试用端点，不按 token 计价 |
| Ollama (local) | `ollama` | local | `openai-chat` | 4 | 开放目录：任意已拉取的模型 tag；无需密钥 |
| OpenAI | `openai` | paid | `openai-chat` | 4 | |
| OpenRouter | `openrouter` | paid | `openai-chat` | 11 | 开放目录：任意 `vendor/model` slug |
| SiliconFlow | `siliconflow` | paid | `openai-chat` | 4 | 开放目录（国际站） |
| Together AI | `together` | paid | `openai-chat` | 6 | 开放目录 |
| xAI (Grok) | `xai` | paid | `openai-chat` | 3 | 提示词 ≥200K token 时价格翻倍 |
| Z.ai (GLM) | `zai` | cheap | `anthropic-messages` | 4 | Anthropic 兼容端点 |

添加一个使用现有 wire format 的服务商，只需要一个 TOML 文件，再在内置列表中加一行 Rust。
参见 [docs/adding-a-provider.md](../../docs/adding-a-provider.md)。

<a id="configuration"></a>

## 配置

首次运行时会创建 `config.toml`，其中包含新生成的本地密钥和内置 profile。

| 操作系统 | 配置（`config.toml`、`providers/`） | 数据（`9aihub.db`） |
|---|---|---|
| Linux | `~/.config/9aihub/` | `~/.local/share/9aihub/` |
| macOS | `~/Library/Application Support/9aihub/` | 同左 |
| Windows | `%APPDATA%\9aihub\` | 同左 |

| 环境变量 | 作用 |
|---|---|
| `NINEAIHUB_HOME` | 把所有内容（配置、服务商、数据库、密钥文件）放在这一个目录里 |
| `NINEAIHUB_SECRETS=file` | 把 API 密钥存放在权限为 `0600` 的 `secrets.json` 中，而不是系统钥匙串（无头服务器、CI） |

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

`profiles` 列表会替换内置 profile，所以如果你仍想使用它们，请保留自动生成的 `best`/`balanced`/`cheap` 条目。
完整参考：[docs/configuration.md](../../docs/configuration.md)。

<a id="privacy--security"></a>

## 隐私与安全

- **仅限本地。** 路由器绑定 `127.0.0.1`，只响应指向本机的 `Host` 名称（防御 DNS 重绑定）。
- **两种密钥。** AI 工具拿到的是代理密钥（`sk-hub-…`），只能用于 `/v1/*`。管理 API
  （`/api/*`：账号、设置、客户端配置）需要另一个管理令牌（`sk-hub-admin-…`），它从不写入工具配置，
  并且只响应不带 `Forwarded`/`X-Forwarded-For` 头的回环请求，因此无法通过隧道访问。
  即使工具配置泄露，也无法用来读取或重定向你的服务商密钥。
- **密钥与端点绑定。** 把某个账号的 base URL 改到另一个主机，需要重新输入它的 API 密钥。
- **密钥保存在系统钥匙串中**（macOS Keychain、Windows Credential Manager、Linux 上的 Secret Service）。
  如果没有可用的钥匙串，密钥会写入权限为 `0600` 的文件，9AIHub 会给出警告。首次使用时选定的后端会被记住，
  因此钥匙串可用性变化时密钥不会“消失”。密钥从不进入 SQLite 或日志。
- **日志只含元数据。** 账本存储模型、token、费用、延迟、状态和路由原因，不存储提示词或回复。
  上游错误文本截断为 300 个字符，任何看起来像密钥的内容都会被遮蔽。
- **只读分享需手动开启。** 查看令牌（`sk-hub-view-…`）只能读取 `/view/api/*` 上已脱敏的元数据，
  有速率限制，可用 `9aihub share --revoke` 撤销。
- **聊天留在你的机器上。** 桌面应用的 Chat 界面只把对话保存在应用本地的 IndexedDB 中。
  它们会发送给你正在对话的服务商，但从不写入 hub 日志，也不会通过只读链接分享。删除对话即彻底删除。
- **没有遥测。** 9AIHub 只与你配置的服务商通信，别无其他：没有统计分析、没有崩溃上报、没有更新检查请求。

发现漏洞？请参阅 [SECURITY.md](../../SECURITY.md)。

<a id="subscriptions--terms-of-service"></a>

## 订阅与服务条款

9AIHub **从不读取、存储或代理订阅的 OAuth 令牌**（Claude Pro/Max、ChatGPT Plus 等）。
它使用各服务商的**官方 API 密钥**。

消费级订阅只授权用于厂商自己的应用。例如，Anthropic 不允许第三方工具通过 Free、Pro 或 Max
套餐凭据转发请求，也不允许代理 Claude.ai 会话令牌。参见 Anthropic 的
[Claude Code legal and compliance 页面](https://code.claude.com/docs/en/legal-and-compliance)。
让订阅令牌经过代理会让你的账号面临风险，所以我们不做这个功能。

**已计划、实验性、尚未发布：** 一个 *CLI Bridge*，运行**你自己安装的、未经修改的官方 CLI**
（例如 `claude -p`），由厂商自己的流程完成登录。9AIHub 永远看不到凭据。由于这些 CLI 本身是带有
自己工具和提示词的 agent，bridge 更适合聊天、规划和代码审查类请求，而不是完整的 agent 循环。
它将需要手动开启、仅限本地，并附带针对各厂商的服务条款说明。

<a id="roadmap"></a>

## 路线图

**下一步**
- 面向厂商官方 CLI 的 **CLI Bridge**（需手动开启，实验性）
- **空流故障转移**，以及上下文溢出时自动改道到更大上下文的模型

不在范围内：网页抓取式“免费”服务商、MITM 拦截、图像/音频端点、多用户服务器模式。

<a id="faq"></a>

## 常见问题

### 9AIHub 免费且开源吗？

是的。代码采用 MIT 许可证，托管在 GitHub。9AIHub 本身不收费：你用自己的 API 密钥直接向服务商
按用量付费，或者使用免费档（Cohere、NVIDIA NIM）以及通过 Ollama 运行的本地模型。

### 它会把我的提示词发到我选择的服务商以外的地方吗？

不会。中间没有任何 9AIHub 服务器。路由器运行在你的机器上，绑定 `127.0.0.1`，把每个请求直接发给
profile 选中的服务商。没有遥测，账本只存元数据，从不存提示词或回复。发给云端服务商的提示词当然会
离开你的机器，因为服务商必须读取它。如果希望留在本地，请路由到 Ollama。
参见[隐私与安全](#privacy--security)。

### 哪些工具可以用？

Claude Code、Codex CLI、OpenCode、Qwen Code 和 Factory Droid 可以自动连接。Cline、Roo Code、
Kilo Code、Continue、Zed、Crush、Goose 和 Aider 需要几个手动步骤，9AIHub 会把步骤打印出来。
其他支持 OpenAI Chat Completions、OpenAI Responses API 或 Anthropic Messages 的工具也能用。
Cursor 不行，因为它从自己的服务器调用自定义端点。参见[支持的工具](#supported-tools)。

### 能用我的 Claude 或 ChatGPT 订阅吗？

目前不能。9AIHub 使用官方 API 密钥，从不读取、存储或代理订阅 OAuth 令牌。一个驱动你本机已安装
官方 CLI 的 *CLI Bridge* 已在计划中，作为实验性、需手动开启的功能，但尚未发布。在此之前，请使用
API 密钥、免费档或本地模型。参见[订阅与服务条款](#subscriptions--terms-of-service)。

### 为什么用 Rust？

路由器整天挡在你的每个请求前面，所以它应该小巧、可预测、安全。Rust 让我们得到一个约 15 MB 的
原生二进制文件，空闲时约 26 MB 内存，不需要 Node 或 Docker 运行时，并且每个 crate 都禁止 `unsafe` 代码。
桌面应用内部运行的也是同一个核心。

### 和直接调用服务商有什么区别？

所有工具共用一个端点和一个本地密钥，而不是每个工具、每个服务商各配一套。此外还有：在第一个字节
流出前跨层级、服务商和密钥的故障转移；用 Squeeze 精简嘈杂的工具输出；记录每个请求费用的节省账本；
按层级的每日预算；以及每个请求的路由原因。

### 可以完全在本地运行吗？

可以。Ollama 是内置服务商，不需要密钥，而且 `hub/balanced` 和 `hub/cheap` 这两个 profile
本身就以 `local` 层级结尾。建一个只指向 Ollama 的 profile，就没有任何请求会离开你的机器。

### 桌面版有签名吗？

还没有。第一次打开时系统会警告；请按照[打开未签名的桌面应用](#opening-the-unsigned-desktop-app)
操作、核对 SHA-256 校验值，或者改用 CLI 加浏览器控制台。

<a id="contributing"></a>

## 参与贡献

最快的帮忙方式：**添加一个服务商或修正一个模型价格。只需一个 TOML pull request。**
从 [docs/adding-a-provider.md](../../docs/adding-a-provider.md) 和 [CONTRIBUTING.md](../../CONTRIBUTING.md) 开始。

文档（英文）：[Getting started](../../docs/getting-started.md) · [Configuration](../../docs/configuration.md) ·
[Profiles & routing](../../docs/profiles-and-routing.md) · [Squeeze](../../docs/squeeze.md) ·
[Clients](../../docs/clients.md) · [Desktop app](../../docs/desktop.md) · [Remote dashboard](../../docs/remote-dashboard.md) ·
[Architecture](../../docs/architecture.md) · [Admin API](../../docs/admin-api.md) · [Changelog](../../CHANGELOG.md)

<a id="license"></a>

## 许可证

[MIT](../../LICENSE)。第三方许可证见 [NOTICE](../../NOTICE)。
