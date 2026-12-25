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

[快速开始](#quick-start) · [功能](#features) · [团队 / VPS](#run-it-for-your-team-vps--docker) · [支持的工具](#supported-tools) · [服务商](#providers) · [FAQ](#faq) · [更新日志](../../CHANGELOG.md)

[🇬🇧 English](../../README.md) · 🇨🇳 **简体中文** · [🇯🇵 日本語](README.ja.md) · [🇰🇷 한국어](README.ko.md) · [🇪🇸 Español](README.es.md) · [🇧🇷 Português (Brasil)](README.pt-BR.md) · [🇷🇺 Русский](README.ru.md) · [🇩🇪 Deutsch](README.de.md) · [🇫🇷 Français](README.fr.md) · [🇻🇳 Tiếng Việt](README.vi.md) · [🇮🇩 Bahasa Indonesia](README.id.md)

![9AIHub 桌面应用：总览](../../docs/images/overview.png)

</div>

> [!NOTE]
> 本译文可能落后于英文 README，英文版为唯一权威来源。欢迎通过 pull request 改进译文。

> **状态：v0.3。** 路由器、CLI、桌面应用和服务器模式均已端到端可用，支持 118 家服务商的 API 密钥
> （另有本地服务器）和 13 款编程工具。这是早期软件：难免有粗糙之处，1.0 之前配置也可能变化。
> 欢迎在 [Issues](https://github.com/modoro-digital/9AiHub/issues) 反馈 bug 和想法。

**v0.3.0 新增：**[118 家服务商与 `hub/free`](#code-for-free) ·
[账号、Hub 密钥与自有域名](#remote-access-accounts-and-hub-keys) ·
[在 VPS 上为团队部署 hub（Docker + HTTPS）](#run-it-for-your-team-vps--docker) ·
[Runaway Guard](#runaway-guard-stop-agents-that-loop) · [Secret Shield](#secret-shield-keys-never-leave-your-machine) ·
[Prove](#prove-the-cheapest-model-that-can-do-your-work) · [配额跟踪](#quota-tracking) ·
[组合模型](#combo-models) · [让 agent 持续工作的路由](#routing-that-keeps-agents-working) ·
[CLI Bridge](#cli-bridge-experimental-opt-in) · Homebrew。详见 [changelog](../../CHANGELOG.md)。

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
- **Homebrew**（macOS 和 Linux，内置仪表盘的 CLI）：
  `brew install modoro-digital/tap/9aihub`，然后运行 `9aihub serve` 或 `brew services start nineaihub`。
  如果 brew 提示 tap 不存在，说明它还没有发布：请先使用预编译二进制文件。桌面应用还没有 cask，
  因为它尚未签名和公证（[详情](../../docs/getting-started.md#homebrew)）。
- **Docker**（服务器模式，用于团队共享的 hub）：`docker pull ghcr.io/modoro-digital/9aihub:0.3.0`，
  或使用自带自动 HTTPS 的 compose 文件，见[为团队部署](#run-it-for-your-team-vps--docker)。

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
| `9aihub key create\|list\|revoke` | Hub 签发的密钥（`sk-hub-u-…`），可限制 token、花费、速率和模型 |
| `9aihub user add\|list\|disable\|enable\|delete\|reset-password` | Web 仪表盘账号（owner + 普通账号） |
| `9aihub public setup\|status\|stop` | 通过 Cloudflare Tunnel 在自有域名上公开访问（默认关闭） |
| `9aihub add-key <provider> [--label L] [--base-url URL]` | 添加服务商账号；密钥从 stdin 读取（或交互输入） |
| `9aihub providers` | 列出服务商和你已配置的账号 |
| `9aihub prove scan\|tasks\|run\|report` | Prove：在多个模型上重放你自己的提交，用你的测试评分（`scan` 和 `run --dry-run` 免费） |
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

**`hub/free`**：只使用官方免费额度，最强的免费编程模型优先，然后是本地模型。按 $0 计费。

| 层级 | Target |
|---|---|
| free | NVIDIA Kimi K3、NVIDIA DeepSeek V4 Pro、OpenRouter GLM-5.3 `:free`、NVIDIA GLM-5.3、Gemini 3.8 Flash、Cerebras / Groq Qwen 3.8 27B、Cohere Command A+、GPT-OSS 120B（Cerebras、Groq、SambaNova）、Requesty Gemma 4 31B、Gemini 3.5 Flash-Lite |
| local | Ollama `qwen3-coder`、`qwen3.5` |

Profile 就是普通配置：可以修改、添加自己的 profile，或为每个层级设置每日预算。
详见：[docs/profiles-and-routing.md](../../docs/profiles-and-routing.md)。

<a id="code-for-free"></a>

### 免费写代码

`hub/free` 只路由到服务商官方免费额度中列出的模型，所以不用绑卡也能跑编程 agent。
申请下面一个或几个密钥（全部免费，与订阅令牌无关）：

| 密钥 | 地址 | 能得到什么 |
|---|---|---|
| NVIDIA API Catalog | [build.nvidia.com](https://build.nvidia.com) | Kimi K3、DeepSeek V4 Pro、GLM-5.3 试用，不按 token 收费（约 40 RPM） |
| Google AI Studio | [aistudio.google.com](https://aistudio.google.com) | 未开通计费的密钥可用 Gemini 3.8 Flash 和 3.5 Flash-Lite（每日额度较小） |
| Cerebras | [cloud.cerebras.ai](https://cloud.cerebras.ai) | Qwen 3.8 27B 和 GPT-OSS 120B，约每天 100 万 token |
| Groq | [console.groq.com](https://console.groq.com) | GPT-OSS 和 Qwen 3.8 27B，每个模型每天 100 次请求 |
| OpenRouter | [openrouter.ai](https://openrouter.ai) | GLM-5.3 等 `:free` 模型，每天 50 次请求（充值 $10 后 1,000 次） |
| Cohere | [dashboard.cohere.com](https://dashboard.cohere.com) | Command A+，在速率限制内免费 |
| SambaNova、Requesty | [cloud.sambanova.ai](https://cloud.sambanova.ai)、[app.requesty.ai](https://app.requesty.ai) | GPT-OSS 120B / Gemma 4 31B，每日额度较小 |

```bash
9aihub add-key nvidia        # paste the key when prompted; repeat for each provider
9aihub add-key gemini
9aihub connect claude-code --map opus=hub/free --map sonnet=hub/free --map haiku=hub/free
```

桌面应用的 **Providers → Free tier** 筛选会列出所有免费额度、限制和注册链接。经 `hub/free` 路由到免费
模型的请求按 $0 记账；同一模型通过其他方式调用（例如直接用 `gemini/gemini-3.8-flash`）仍按付费价格计算，
因为 Gemini、Groq 和 Cerebras 在付费密钥上对相同的模型 id 收费。免费额度经常变化且有速率限制：
多加几家服务商让 `hub/free` 有回退余地，并把本地模型留作最后一层。

### 可解释的路由

日志中的每个请求都附带路由原因，例如：

```
model_map 'claude-*' → hub/balanced; balanced/cheap #2: deepseek/deepseek-flash via 'personal'
(skipped: anthropic key 'work' cooling down 42s for claude-sonnet-5-5, openai/gpt-6.2-sol: no enabled openai account, …)
```

先对错误分类，再决定怎么处理。认证和配额错误只冷却**该密钥**；限流只对**该密钥和该模型**退避；
5xx 和超时短暂冷却；错误的请求原样返回给你，绝不会让健康的密钥进入冷却。故障转移只发生在
第一个 token 流出之前，所以你永远不会收到一半来自这个模型、一半来自另一个模型的回答。

<a id="routing-that-keeps-agents-working"></a>

### 让 agent 持续工作的路由

- **会话粘性（session stickiness）。** 同一对话的后续轮次在健康时会走与上一轮相同的密钥和模型，
  让 Anthropic、OpenAI、DeepSeek 和 Gemini 的 prompt 缓存持续命中。客户端发送时会使用 Claude Code
  的 session id、Codex 的 session id 和 `prompt_cache_key`，否则使用对话开头的哈希。只保存哈希，
  仅在内存中，保留一小时。
- **工具调用恢复。** 当廉价或开源模型把工具调用写成文本（`<tool_call>…`、`[TOOL_CALLS]…`、一段 JSON）时，
  hub 会把它转换成真正的工具调用交给客户端，但前提是它调用的是已声明的工具且参数符合 schema，
  否则原样保留文本。
- **空回复故障转移。** 状态码 200 却既没有文本也没有工具调用的回复，会在任何内容到达你的工具之前
  换下一个候选重试，流式响应也一样。

详见：[docs/profiles-and-routing.md](../../docs/profiles-and-routing.md#session-stickiness)。

<a id="runaway-guard-stop-agents-that-loop"></a>

### Runaway Guard：拦住陷入死循环的 agent

agent 有时会卡住：同样的工具调用、同样的参数、同样的结果，一遍又一遍；或者一个会话消耗的 token 远超
任何正常任务。hub 会监视每个 agent 会话（只用哈希，只在内存中）：连续重复相同的轮次（默认 6 次）、
每分钟超过 120 次请求，或单个会话超过 5000 万 token / $20。第一次它会**警告**（路由备注、
`x-9aihub-guard: warn`、仪表盘）；如果循环继续，就**阻止**该会话 10 分钟，并以你的工具自己的格式
返回清晰的错误。被阻止的请求永远不会到达服务商。可在仪表盘的 Guard 面板或用 `9aihub guard resume <id>`
恢复；Hub 密钥可以带有自己的会话上限。详见：[docs/runaway-guard.md](../../docs/runaway-guard.md)。

<a id="secret-shield-keys-never-leave-your-machine"></a>

### Secret Shield：密钥绝不离开你的机器

请求发往上游之前，hub 会把提示词和工具结果中找到的 API 密钥和令牌（OpenAI、Anthropic、Google、AWS、
GitHub、Slack、Stripe、JWT、私钥、`.env` 中的高熵密钥、9AIHub 密钥，以及 hub 中保存的每个服务商密钥，
按精确匹配）替换成稳定的占位符，例如 `[REDACTED:openai_key:3f2a]`。当模型把占位符写回来时（比如 agent
正在写你的 `.env`），hub 会在返回给工具的路上恢复真实值，流式响应也一样。映射表只在该请求内存在。
路由原因会写 `shield: masked 2 secrets`；仪表盘只统计类型，从不显示值。`[shield] mode = "off" | "mask" |
"mask_restore"`，支持 allowlist，在服务器上还可以对 Hub 密钥强制启用。
详见：[docs/secret-shield.md](../../docs/secret-shield.md)。

<a id="prove-the-cheapest-model-that-can-do-your-work"></a>

### Prove：找出能胜任*你的*工作的最便宜模型

基准测试很难说明你的代码库的情况。`9aihub prove scan` 遍历你的 git 历史，挑出同时修改代码和测试的提交，
并在一次性副本中逐个检查：该提交的测试必须在父提交上失败、在该提交上通过（跑两次，排除不稳定的测试）。
这一步不花钱，也不会把代码发到任何地方。`9aihub prove run --models a/x,b/y --dry-run` 会显示计划和按目录
价格估算的成本。真正运行时，每个模型都通过 hub、用同一个内置 harness 重做这些任务（模型执行的命令在
无网络的 Docker 或 bubblewrap 沙箱中运行），用提交原有的测试为每次尝试评分，`9aihub prove report` 按模型
显示通过率（含 95% 区间）、每个已解决任务的成本和中位耗时。

**真实运行会花钱，并把你的代码发送给你列出的模型，所以默认关闭。** 需要 `[prove] allow_paid = true`、
明确的 `--budget-usd`（由一个运行后即撤销的临时 Hub 密钥强制执行）以及 `--yes`。
详见：[docs/prove.md](../../docs/prove.md)。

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

<a id="quota-tracking"></a>

### 配额跟踪

**Quota** 页面显示每个服务商密钥和每个 Hub 密钥已用多少、何时重置，用到 80 % 时给出警告。数据来自服务商
本来就会返回的速率限制响应头（OpenAI、Anthropic、Groq 等 OpenAI 风格的 API，以及 OpenRouter 的 `429`），
来自 OpenRouter 和 DeepSeek 的密钥信息接口（需手动开启），或来自你自己填写的限额（按日或按月的请求数、
token 或美元，可设重置的时刻、日期和时区），由 hub 自行计数。耗尽的密钥会被跳过直到重置。hub 从不为查配额
而额外发请求，也从不读取订阅令牌。详见：[docs/quota.md](../../docs/quota.md)。

<a id="combo-models"></a>

### 组合模型

给你自己的模型起个名字，比如 `my-coder`，再给它一个有序的 `provider/model` target 列表，选择回退、加权轮询
或最便宜优先策略。任何客户端都能在 `/v1` 上调用它，它会出现在 `/v1/models` 中，Hub 密钥的模型白名单也会
作用到它的 target 上。

```sh
9aihub combo add my-coder anthropic/claude-sonnet-5-5 openai/gpt-6.2-sol
```

在 **Combos** 页面管理组合（拖拽排序，测试哪个 target 会应答），或使用 `9aihub combo add|list|rm|test`。
详见：[docs/combos.md](../../docs/combos.md)。

<a id="free-model--price-updates"></a>

### 免费的模型与价格更新

新模型、价格变动、上下文窗口和免费额度，合并当天就能到达你的 hub，无需升级。别的路由器把这当订阅卖，
这里免费。[`providers/`](../../providers/) 的每次改动都会构建成一个签名的目录（catalog）；hub 每天检查一次，
校验 Ed25519 签名，拒绝更旧或过大的文件，离线时保留最后一份有效副本。它只更新数据：从不改变你正在使用的
服务商的端点或认证方式，你自己的 provider 文件永远优先。请求是匿名的（无 id、无遥测）。用
`[catalog] auto_update = false` 关闭，或在 **Settings → Model catalog** 和 `9aihub catalog status|update` 中
查看版本、点 **Check now**。只有内置了目录公钥的构建才会执行检查；在维护者发布该公钥之前
（[维护者设置](../../docs/catalog.md#maintainer-setup-one-time)），hub 不发任何请求，只使用二进制内置的数据。
详见：[docs/catalog.md](../../docs/catalog.md)。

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

<a id="remote-access-accounts-and-hub-keys"></a>

### 远程访问、账号与 Hub 密钥

通过你自己的域名（`https://hub.example.com`）随时随地使用 hub。在 **Settings › Public access** 中粘贴一个
Cloudflare API 令牌，选择 zone 和子域名，hub 就会建立 Cloudflare Tunnel 及其 DNS 记录。它运行你已安装的
`cloudflared`，不捆绑任何东西。没有域名？改用快速的 `trycloudflare.com` 隧道。公开访问默认关闭，
公共主机名上没有任何匿名可用的内容：

- **账号。** owner 登录后（argon2id 密码，可选 TOTP 两步验证）获得完整仪表盘。你创建的普通账号只能看到
  自己密钥的用量，并通过自己的密钥聊天。
- **Hub 密钥**（`sk-hub-u-…`）。给每个人或每个工具一把自己的密钥，可设每日和每月 token 上限、美元上限、
  每分钟请求数、模型 glob 和过期时间。超限时请求会以客户端自己的错误格式收到 `429` 或 `403`，并写明是哪项
  限制、何时重置。密钥以哈希存储，只显示一次，撤销立即生效。
- **审计日志**记录登录、登录失败，以及密钥、用户和配置的变更，附带客户端 IP。

详见：[docs/remote-access.md](../../docs/remote-access.md)。

<a id="run-it-for-your-team-vps--docker"></a>

### 为团队部署（VPS / Docker）

为整个公司运行一个 hub：管理员添加公司付费的服务商 API 密钥，每位员工拥有一个账号和自己的 Hub 密钥，
带 token、美元、速率和模型限制。**服务器模式**把每个请求都视为公网请求：仪表盘需要 owner 登录（+ 2FA），
`/v1` 需要 Hub 密钥，HTTP 上不接受管理令牌，也没有 CLI Bridge（订阅是个人的）。服务商密钥用一把保存在
数据卷之外的密钥加密存储。在服务器上，`hub/free` 会跳过 NVIDIA NIM 和 Cohere 的试用密钥，因为其试用条款
只覆盖密钥所有者自己的评估，而不是公司共享的 hub（管理员可以重新开启）。

```sh
git clone https://github.com/modoro-digital/9AiHub.git && cd 9AiHub/deploy
cp .env.example .env                                  # HUB_DOMAIN=hub.example.com
mkdir -p secrets && openssl rand -hex 32 > secrets/9aihub_secrets_key
sudo chown 10001:10001 secrets/9aihub_secrets_key && sudo chmod 400 secrets/9aihub_secrets_key
docker compose up -d                                  # 9AIHub + Caddy (automatic HTTPS)
docker compose exec 9aihub 9aihub user add admin --owner
```

compose 文件会拉取 `ghcr.io/modoro-digital/9aihub`（linux/amd64 和 linux/arm64；在 `deploy/.env` 中用
`NINEAIHUB_VERSION=0.3.0` 固定版本）。镜像由发布工作流推送，所以会比发布文件稍晚出现。若想从源码构建镜像，
取消 `deploy/docker-compose.yml` 中 `build:` 一行的注释。

然后在 `https://hub.example.com` 登录。不用 Docker：在任意 TLS 反向代理后运行 `9aihub serve --server
--public-url https://hub.example.com`，配合 [`deploy/9aihub.service`](../../deploy/9aihub.service) 中的 systemd
单元。备份、升级、密钥轮换和防火墙：[docs/server-mode.md](../../docs/server-mode.md)。

<a id="supported-tools"></a>

## 支持的工具

| 客户端 | 配置方式 | 做法 |
|---|---|---|
| **Claude Code** | 自动 + 模型映射 | 在 `~/.claude/settings.json` 中设置 `ANTHROPIC_BASE_URL` 和 `ANTHROPIC_AUTH_TOKEN`。可选地把 Opus / Sonnet / Haiku 层级、subagent 和启动模型映射到任意 9AIHub target（`9aihub connect claude-code --map opus=hub/best --map haiku=hub/cheap`）。 |
| **OpenCode** | 自动 + 模型映射 | 在 `~/.config/opencode/opencode.json` 中添加 `9aihub` provider（`@ai-sdk/openai-compatible`）、`model`，以及可选的 `small_model`。 |
| **Qwen Code** | 自动 + 模型映射 | 在 `~/.qwen/settings.json` 中添加 `modelProviders.openai` 条目，选择 OpenAI 认证类型并设置 `model.name`。 |
| **Factory Droid** | 自动 + 模型映射 | 在 `~/.factory/settings.json` 的 `customModels` 中添加最多三个 `9AIHub · <model>` 条目。 |
| **DeepSeek Harness** | 自动 | 在 `~/.dsh/.env` 中设置 `DEEPSEEK_BASE_URL` 和 `DEEPSEEK_API_KEY`（`9aihub connect dsh`）。其 DeepSeek 路由使用 Anthropic Messages；可用 `model_map` 映射 `deepseek-*`。 |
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

由 [`providers/*.toml`](../../providers/) 生成：118 家 API 与本地服务商（三个需手动开启的 CLI Bridge 条目见
[CLI Bridge](#cli-bridge-experimental-opt-in)）。价格和模型列表核对于 2026-12-21 和 2026-12-22。
包含 id、层级、模型数量、免费额度和备注的完整表格见[英文 README](../../README.md#providers)。

- **模型实验室（16）：** OpenAI、Anthropic、Google Gemini、xAI、Mistral、Cohere、DeepSeek、Meta、Amazon Nova、AI21、Arcee、Reflection AI、Sakana AI、poolside、WRITER、Upstage
- **高速推理与 GPU 云（28）：** Groq、Cerebras、Fireworks、Together、Hyperbolic、Nebius、Chutes、SambaNova、DeepInfra、Novita、Baseten、Parasail、FriendliAI、Crusoe、GMI Cloud、Featherless、Inception、Morph、Doubleword、Tenstorrent、W&B (CoreWeave)、Prime Intellect、NEAR AI、Phala、Tinfoil、Synthetic、Tinker、Ollama Cloud
- **网关与聚合器（13）：** OpenRouter、NVIDIA NIM、Vercel AI Gateway、Requesty、Hugging Face、AI/ML API、Kilo、LLM Gateway、OpenCode Console、Abacus.AI、Poe、Venice、Cortecs
- **超大规模云与平台（8）：** Amazon Bedrock、Azure OpenAI、Cloudflare Workers AI、Oracle OCI、Snowflake Cortex、DigitalOcean、Vultr、Hetzner
- **欧洲（8）：** Scaleway、OVHcloud、STACKIT、Infomaniak、evroc、Berget、Regolo、CloudFerro
- **中国与亚洲（22）：** 通义千问 Qwen（Model Studio、百炼）、Z.ai / 智谱、Moonshot Kimi（+ 国内站）、MiniMax（+ 国内站）、SiliconFlow 硅基流动（+ 国内站）、阶跃星辰 StepFun、百度千帆、火山方舟、BytePlus、腾讯 TokenHub、华为 MaaS、商汤 SenseNova、小米 MiMo、LongCat、七牛云、魔搭 ModelScope、Sarvam
- **本地服务器，无需密钥（23）：** Ollama、LM Studio、vLLM、llama.cpp、Jan、SGLang、LocalAI、TGI、Docker Model Runner、Xinference、LiteLLM Proxy、KoboldCpp、TabbyAPI、GPT4All、text-generation-webui、Lemonade、mistral.rs、exo、LMDeploy、llamafile、RamaLama、llama-swap、MLX LM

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
- **密钥在离开前就被遮蔽。** [Secret Shield](../../docs/secret-shield.md) 会在请求发往任何服务商之前，
  把 API 密钥、令牌、私钥、`.env` 中的密钥以及 hub 中保存的每个服务商密钥替换成占位符，只在返回给你本地
  工具的回答里恢复。映射只在一个请求的内存中存在；日志和仪表盘只看得到数量和类型。
- **失控的 agent 会被拦住。** [Runaway Guard](../../docs/runaway-guard.md) 会先警告，再阻止陷入循环或超支的
  agent 会话，只在内存中、只基于哈希。
- **公开访问需手动开启，且从不匿名。** 在公共主机名上，仪表盘需要账号（`Secure; HttpOnly; SameSite=Strict`
  cookie、CSRF 令牌、登录速率限制和锁定），`/v1/*` 需要 Hub 密钥。管理令牌在那里会被拒绝。
- **没有遥测。** 9AIHub 只与你配置的服务商通信：没有统计分析，没有崩溃上报。唯一的例外是可关闭的
  [模型目录](../../docs/catalog.md)检查：每天一次匿名 `GET`，获取 GitHub 上一个公开的签名文件（不带任何
  标识，只有 `User-Agent: 9aihub/<version>`）。用 `[catalog] auto_update = false` 关闭。

发现漏洞？请参阅 [SECURITY.md](../../SECURITY.md)。

<a id="subscriptions--terms-of-service"></a>

## 订阅与服务条款

9AIHub **从不读取、存储或代理订阅的 OAuth 令牌**（Claude Pro/Max、ChatGPT Plus 等）。
它使用各服务商的**官方 API 密钥**。

消费级订阅只授权用于厂商自己的应用。例如，Anthropic 不允许第三方工具通过 Free、Pro 或 Max
套餐凭据转发请求，也不允许代理 Claude.ai 会话令牌。参见 Anthropic 的
[Claude Code legal and compliance 页面](https://code.claude.com/docs/en/legal-and-compliance)。
让订阅令牌经过代理会让你的账号面临风险，所以我们不做这个功能。

<a id="cli-bridge-experimental-opt-in"></a>

### CLI Bridge（实验性，需手动开启）

*CLI Bridge* 运行**你自己安装的、未经修改的官方 CLI**（Claude Code `claude -p`、`codex exec`、Gemini CLI），
由厂商自己的流程完成登录。9AIHub 只把 CLI 作为子进程启动，放在一个空的临时目录中，并关闭或限制 CLI 自带的
工具。它从不读取 CLI 的凭据文件。

```sh
claude login                      # the vendor's own sign-in, once
9aihub bridge test claude-cli
9aihub bridge enable claude-cli   # then use hub/subscription or claude-cli/default
```

需要知道的限制：只支持文本（带客户端工具的请求默认绕过 bridge），每个请求有几秒的启动时间，每个 CLI 会加上
自己的系统提示词，只接受本地请求，默认每个 CLI 最多两个并发，费用显示为 $0 "subscription"。**它运行的是你的
官方 CLI；遵守厂商条款是你自己的责任，它面向个人、交互频率的使用。**
详见：[docs/cli-bridge.md](../../docs/cli-bridge.md)。

<a id="roadmap"></a>

## 路线图

**下一步**
- **上下文溢出时自动改道**到更大上下文的模型
- **签名的桌面构建**（macOS 公证、Windows 代码签名），之后为桌面应用提供 Homebrew cask

不在范围内：网页抓取式“免费”服务商、MITM 拦截、复用订阅令牌、图像/音频端点。

<a id="faq"></a>

## 常见问题

### 9AIHub 免费且开源吗？

是的。代码采用 MIT 许可证，托管在 GitHub。9AIHub 本身不收费：你用自己的 API 密钥直接向服务商
按用量付费，或者使用免费档（Cohere、NVIDIA NIM）以及通过 Ollama 运行的本地模型。

### 它会把我的提示词发到我选择的服务商以外的地方吗？

不会。中间没有任何 9AIHub 服务器。路由器运行在你的机器上，绑定 `127.0.0.1`，把每个请求直接发给 profile
选中的服务商。没有遥测，账本只存元数据，从不存提示词或回复。发给云服务商的提示词当然会离开你的机器，
因为服务商需要读取它，但其中的 API 密钥和令牌会先被 [Secret Shield](../../docs/secret-shield.md) 遮蔽。
想让数据完全留在本地，就路由到 Ollama。参见[隐私与安全](#privacy--security)。

### 哪些工具可以用？

Claude Code、Codex CLI、OpenCode、Qwen Code、Factory Droid 和 DeepSeek Harness 可以自动连接。Cline、Roo Code、
Kilo Code、Continue、Zed、Crush、Goose 和 Aider 需要几个手动步骤，9AIHub 会把步骤打印出来。
其他支持 OpenAI Chat Completions、OpenAI Responses API 或 Anthropic Messages 的工具也能用。
Cursor 不行，因为它从自己的服务器调用自定义端点。参见[支持的工具](#supported-tools)。

### 能用我的 Claude 或 ChatGPT 订阅吗？

不能通过订阅令牌来用。9AIHub 使用官方 API 密钥，从不读取、存储或代理订阅的 OAuth 令牌。实验性、需手动
开启的 [CLI Bridge](#cli-bridge-experimental-opt-in) 则改为驱动你自己安装的官方 CLI。除此之外，请使用
API 密钥、免费额度或本地模型。参见[订阅与服务条款](#subscriptions--terms-of-service)。

### 团队能共用一个 hub 吗？

可以。在 VPS 上以[服务器模式](#run-it-for-your-team-vps--docker)运行：管理员添加公司付费的 API 密钥，给每个人
一个账号和一把 Hub 密钥，各自带 token、美元、速率和模型限制，并有审计日志。请用这种方式共享 API 密钥，
而不是共享个人订阅：Claude Pro/Max、ChatGPT Plus 等套餐是按人授权的，所以服务器模式下 CLI Bridge 是关闭的。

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
