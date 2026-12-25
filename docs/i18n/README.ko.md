<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../../docs/images/brand/logo-b-lockup-dark-bg.png">
  <img alt="9AIHub" src="../../docs/images/brand/logo-b-lockup-light-bg.png" width="360">
</picture>

**회사에서 실제로 돌릴 수 있는 AI 라우터.**

**Rust로 만들었습니다 🦀.** Claude Code, Codex, Cline, OpenCode 등을 위한 하나의 로컬 엔드포인트.

약 15 MB짜리 네이티브 바이너리 하나, 메모리 안전, 유휴 시 RAM 약 26 MB. Node도 Docker도 필요 없습니다.<br>
똑똑한 폴백, 다중 계정 키, 설명 가능한 라우팅, 그리고 시끄러운 도구 출력에 낭비되는 토큰 절감.

[![CI](https://github.com/modoro-digital/9AiHub/actions/workflows/ci.yml/badge.svg)](https://github.com/modoro-digital/9AiHub/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/modoro-digital/9AiHub?include_prereleases&sort=semver)](https://github.com/modoro-digital/9AiHub/releases)
[![Downloads](https://img.shields.io/github/downloads/modoro-digital/9AiHub/total)](https://github.com/modoro-digital/9AiHub/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](../../LICENSE)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-dea584?logo=rust&logoColor=white)](https://www.rust-lang.org)
[![Platforms](https://img.shields.io/badge/platform-macOS%20%C2%B7%20Windows%20%C2%B7%20Linux-lightgrey)](https://github.com/modoro-digital/9AiHub/releases)
[![GitHub stars](https://img.shields.io/github/stars/modoro-digital/9AiHub?style=social)](https://github.com/modoro-digital/9AiHub/stargazers)

[빠른 시작](#quick-start) · [기능](#features) · [팀 / VPS](#run-it-for-your-team-vps--docker) · [지원 도구](#supported-tools) · [프로바이더](#providers) · [FAQ](#faq) · [변경 내역](../../CHANGELOG.md)

[🇬🇧 English](../../README.md) · [🇨🇳 简体中文](README.zh-CN.md) · [🇯🇵 日本語](README.ja.md) · 🇰🇷 **한국어** · [🇪🇸 Español](README.es.md) · [🇧🇷 Português (Brasil)](README.pt-BR.md) · [🇷🇺 Русский](README.ru.md) · [🇩🇪 Deutsch](README.de.md) · [🇫🇷 Français](README.fr.md) · [🇻🇳 Tiếng Việt](README.vi.md) · [🇮🇩 Bahasa Indonesia](README.id.md)

![9AIHub 데스크톱 앱: 개요](../../docs/images/overview.png)

</div>

> [!NOTE]
> 이 번역은 기준 문서인 영어 README보다 늦게 갱신될 수 있습니다. 풀 리퀘스트를 통한 개선을 환영합니다.

> **상태: v0.3.** 라우터, CLI, 데스크톱 앱, 서버 모드가 118개 프로바이더(로컬 서버 별도)의 API 키와 13개 코딩
> 도구로 처음부터 끝까지 동작합니다. 아직 초기 소프트웨어라 다듬어지지 않은 부분이 있고, 1.0 전에는 설정이
> 바뀔 수 있습니다.
> 버그와 아이디어는 [Issues](https://github.com/modoro-digital/9AiHub/issues)에 남겨 주세요.

**v0.3.0 새 기능:** [118개 프로바이더와 `hub/free`](#code-for-free) ·
[계정, 허브 키, 내 도메인](#remote-access-accounts-and-hub-keys) ·
[VPS에서 팀용 허브 운영(Docker + HTTPS)](#run-it-for-your-team-vps--docker) ·
[Runaway Guard](#runaway-guard-stop-agents-that-loop) · [Secret Shield](#secret-shield-keys-never-leave-your-machine) ·
[Prove](#prove-the-cheapest-model-that-can-do-your-work) · [쿼터 추적](#quota-tracking) ·
[콤보 모델](#combo-models) · [에이전트를 멈추지 않게 하는 라우팅](#routing-that-keeps-agents-working) ·
[CLI Bridge](#cli-bridge-experimental-opt-in) · Homebrew. 자세한 내용은 [changelog](../../CHANGELOG.md).

---

<a id="why-9aihub"></a>

## 왜 9AIHub인가

한 터미널에서는 Claude Code, 다른 터미널에서는 OpenCode, 에디터에서는 Cline을 씁니다. 도구마다 자기만의 키,
자기만의 base URL, 자기만의 설정 파일을 요구합니다. 키 하나가 rate limit에 걸리면 에이전트가 멈춥니다.
전체 비용이 얼마인지 알고 싶으면 대시보드 다섯 개를 열어야 합니다.

| 문제 | 9AIHub의 해법 |
|---|---|
| 도구마다 따로 설정해야 함 | `9aihub connect claude-code`가 백업과 함께 설정을 대신 써 줍니다. `9aihub disconnect`로 원래대로 돌립니다. |
| 429 한 번에 에이전트가 멈춤 | **프로필**이 첫 바이트가 도구에 도달하기 전에 티어와 프로바이더를 넘나들며 폴백합니다. |
| "왜 *그* 모델을 썼지?" | 모든 요청에 어디로 라우팅됐는지 **이유**가 기록됩니다. 어떤 후보를 왜 건너뛰었는지까지. |
| 한 프로바이더에 키가 여러 개 | 키별 쿨다운을 갖춘 **다중 계정** 라운드 로빈. rate limit에 걸린 키는 쉬고 나머지는 계속 일합니다. |
| 에이전트가 거대한 `git diff`, 테스트·빌드 로그를 컨텍스트에 붙여 넣음 | **Squeeze**가 전송 전에 시끄러운 도구 출력을 압축합니다. 파일 읽기는 절대 건드리지 않습니다. |
| 얼마 쓰는지 모름 | **절감 원장**이 토큰, 비용, Squeeze로 아낀 양을 요청별·일별로 추적합니다. |
| 비용 폭주 | 티어별 **일일 예산**. 상한에 닿은 티어는 건너뛰고 다음 티어로 라우팅합니다. |

프록시 속도가 핵심이 아닙니다. 지연 시간은 라우터가 아니라 모델에서 옵니다. 핵심은 명령 하나로 끝나는
설정, 설명할 수 있는 라우팅, 눈에 보이는 비용입니다.

<a id="how-it-works"></a>

## 동작 방식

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

1. 도구는 평범한 OpenAI Chat Completions, OpenAI Responses 또는 Anthropic Messages 요청을 보냅니다.
2. 9AIHub는 이를 하나의 내부 형식으로 디코딩하고, 도구 결과에 Squeeze를 적용한 뒤, 프로필에서
   순서가 정해진 후보 목록을 고릅니다.
3. 요청을 프로바이더의 와이어 포맷(OpenAI, Anthropic 또는 Gemini)으로 변환하고, 응답을 *사용 중인 도구의*
   형식으로 스트리밍해 돌려주며, 메타데이터를 로컬 SQLite 원장에 기록합니다.

<a id="quick-start"></a>

## 빠른 시작

### 1. 설치

```bash
# From source (Rust 1.85+; on Debian/Ubuntu first: sudo apt-get install pkg-config libdbus-1-dev)
cargo install --locked --git https://github.com/modoro-digital/9AiHub nineaihub
```

- Linux(x86_64, aarch64), macOS(Intel, Apple Silicon), Windows(x86_64)용 **사전 빌드 바이너리**가
  SHA-256 체크섬과 함께 각 [GitHub Release](https://github.com/modoro-digital/9AiHub/releases)에 첨부됩니다.
- **데스크톱 앱** 설치 파일(`.dmg`, `.msi`/`.exe`, `.AppImage`/`.deb`)도 같은 릴리스 페이지에 있습니다.
  현재는 서명되지 않았습니다.
- **Homebrew** (macOS와 Linux, 대시보드 내장 CLI):
  `brew install modoro-digital/tap/9aihub` 후 `9aihub serve` 또는 `brew services start nineaihub`.
  brew가 tap이 없다고 하면 아직 공개되지 않은 것이니, 그동안은 미리 빌드된 바이너리를 쓰세요. 데스크톱 앱은
  아직 서명·공증이 안 되어 cask가 없습니다([자세히](../../docs/getting-started.md#homebrew)).
- **Docker** (서버 모드, 팀이 함께 쓰는 허브용): `docker pull ghcr.io/modoro-digital/9aihub:0.3.0`, 또는
  자동 HTTPS가 포함된 compose 파일([팀용으로 운영하기](#run-it-for-your-team-vps--docker) 참고).

<a id="opening-the-unsigned-desktop-app"></a>

#### 서명되지 않은 데스크톱 앱 열기

데스크톱 빌드는 아직 코드 서명이 되어 있지 않아서, 처음 열 때 OS가 경고를 띄웁니다.
파일이 정말 우리 것인지 확인하려면 먼저 릴리스 페이지의 SHA-256 체크섬을 대조하세요.

- **macOS:** `.dmg`를 열고 9AIHub를 Applications로 드래그한 뒤 한 번 실행하세요. macOS가 차단합니다.
  **시스템 설정 → 개인정보 보호 및 보안**에서 아래로 스크롤해 **그래도 열기**를 누르고 확인하세요.
  (macOS 15 Sequoia부터는 서명되지 않은 앱을 우클릭 → 열기로 열 수 없습니다.)
  앱이 "손상되었다"는 메시지가 나오면 `xattr -dr com.apple.quarantine /Applications/9AIHub.app`을 한 번 실행하세요.
- **Windows:** SmartScreen에 "Windows protected your PC"가 뜹니다. **More info**, 이어서 **Run anyway**를 클릭합니다.
- **Linux:** `chmod +x 9AIHub_*.AppImage` 후 실행하거나 `.deb`를 설치합니다.

서명되지 않은 앱을 실행하고 싶지 않다면 CLI(위의 `cargo install`)를 쓰고, 브라우저에서
`http://127.0.0.1:31391/`의 대시보드를 여세요.

### 2. 실행하고, 키를 추가하고, 도구를 연결

```bash
9aihub                                          # start the router on http://127.0.0.1:31391
echo "$ANTHROPIC_API_KEY" | 9aihub add-key anthropic   # key is read from stdin, stored in your OS keychain
9aihub connect claude-code                      # point Claude Code at 9AIHub (backup + reversible)
```

`claude`를 재시작하고 `/status`를 실행하면 9AIHub base URL이 보일 것입니다. 끝입니다.
키를 더 추가하면(`openai`, `gemini`, `openrouter`, `deepseek`) 기본 `hub/balanced` 프로필이
이를 폴백으로 쓰기 시작합니다.

전체 안내: [docs/getting-started.md](../../docs/getting-started.md).

<a id="cli-at-a-glance"></a>

### CLI 한눈에 보기

| 명령 | 하는 일 |
|---|---|
| `9aihub` / `9aihub serve [--host H] [--port P]` | 라우터 실행(기본 명령) |
| `9aihub connect <client>` | 클라이언트가 9AIHub를 쓰도록 설정(자동 클라이언트)하거나, 정확한 수동 절차를 출력 |
| `9aihub disconnect <client>` | 9AIHub가 쓴 부분만 제거하고 덮어쓴 값을 복원 |
| `9aihub clients` | 지원 클라이언트 목록: 감지됨, 연결됨, 자동 또는 수동 |
| `9aihub status` | 라우터 실행 여부, 주소, 오늘의 수치 표시 |
| `9aihub key [--show]` | 로컬 `sk-hub-…` 클라이언트 키 출력(`--show` 없으면 마스킹) |
| `9aihub key create\|list\|revoke` | 토큰·비용·속도·모델 한도를 거는 허브 발급 키(`sk-hub-u-…`) |
| `9aihub user add\|list\|disable\|enable\|delete\|reset-password` | 웹 대시보드 계정(오너 + 일반 계정) |
| `9aihub public setup\|status\|stop` | Cloudflare Tunnel로 내 도메인에서 공개 접근(기본값 꺼짐) |
| `9aihub add-key <provider> [--label L] [--base-url URL]` | 프로바이더 계정 추가. 키는 stdin에서 읽음(또는 입력 요청) |
| `9aihub providers` | 프로바이더와 설정된 계정 목록 |
| `9aihub prove scan\|tasks\|run\|report` | Prove: 내 커밋을 여러 모델로 다시 풀게 하고 내 테스트로 채점(`scan`과 `run --dry-run`은 무료) |
| `9aihub doctor [--network]` | 설정, 포트, 데이터베이스, 시크릿, 클라이언트 설정 점검. `--network`는 계정마다 작은 테스트 요청도 보냄 |

<a id="features"></a>

## 기능

### 프로필: 모델이 아니라 전략을 고르세요

모델 이름으로 `hub/<profile>`을 보내면 9AIHub가 그 프로필의 티어를 순서대로 훑습니다. 티어 안에서는
타깃을 순서대로 시도하고, 각 프로바이더의 계정은 라운드 로빈으로 돌립니다. 구체적인 이름
(`anthropic/claude-sonnet-5-5` 또는 그냥 `claude-sonnet-5-5`)을 보내면 프로필을 거치지 않습니다.

**`hub/best`**: 가장 강한 모델 우선. 실패할 때만 폴백.

| 티어 | 타깃 |
|---|---|
| frontier | Claude Fable 5.2, GPT-6.3 Astra, Gemini 4 Carbon(직접, 그다음 OpenRouter 경유) |
| strong | Claude Opus 5.5, Gemini 4 Argon, OpenRouter 경유 Claude Opus 5.5 |

**`hub/balanced`**(기본값): 강한 중형 모델, 그다음 저렴한 프로바이더, 마지막으로 로컬.

| 티어 | 타깃 |
|---|---|
| primary | Claude Sonnet 5.5, GPT-6.2 Sol, Gemini Helium(직접, 그다음 OpenRouter 경유) |
| cheap | DeepSeek V4 Pro, DeepSeek V4.1 Flash(직접, 그다음 OpenRouter), Gemini 3.8 Flash, Claude Haiku 5.5, GPT-6 Luna, … |
| local | Ollama `qwen3-coder`, `qwen3.5` |

**`hub/cheap`**: 쓸 만한 가장 저렴한 모델 우선, 그다음 로컬.

| 티어 | 타깃 |
|---|---|
| cheap | DeepSeek V4.1 Flash, Claude Haiku 5.5, GPT-6 Luna, Gemini 3.5 Flash-Lite, DeepSeek V4 Pro(직접 및 OpenRouter 경유) |
| local | Ollama `qwen3-coder`, `qwen3.5` |

**`hub/free`**: 공식 무료 티어만 사용하며, 가장 강한 무료 코딩 모델부터 쓰고 마지막에 로컬. $0로 집계됩니다.

| 티어 | 타깃 |
|---|---|
| free | NVIDIA Kimi K3, NVIDIA DeepSeek V4 Pro, OpenRouter GLM-5.3 `:free`, NVIDIA GLM-5.3, Gemini 3.8 Flash, Cerebras / Groq Qwen 3.8 27B, Cohere Command A+, GPT-OSS 120B (Cerebras, Groq, SambaNova), Requesty Gemma 4 31B, Gemini 3.5 Flash-Lite |
| local | Ollama `qwen3-coder`, `qwen3.5` |

프로필은 그냥 설정입니다. 수정하고, 직접 만든 프로필을 추가하고, 티어별 일일 예산을 정할 수 있습니다.
자세히: [docs/profiles-and-routing.md](../../docs/profiles-and-routing.md).

<a id="code-for-free"></a>

### 무료로 코딩하기

`hub/free`는 프로바이더의 공식 무료 티어에 있는 모델로만 라우팅하므로, 카드 없이도 코딩 에이전트를 돌릴 수
있습니다. 아래 키 중 하나 이상을 받으세요(모두 무료이고 구독 토큰은 쓰지 않습니다):

| 키 | 받는 곳 | 얻는 것 |
|---|---|---|
| NVIDIA API Catalog | [build.nvidia.com](https://build.nvidia.com) | Kimi K3, DeepSeek V4 Pro, GLM-5.3를 토큰 과금 없는 체험으로(~40 RPM) |
| Google AI Studio | [aistudio.google.com](https://aistudio.google.com) | 결제 미연결 키로 Gemini 3.8 Flash와 3.5 Flash-Lite(일일 한도 작음) |
| Cerebras | [cloud.cerebras.ai](https://cloud.cerebras.ai) | Qwen 3.8 27B와 GPT-OSS 120B, 하루 약 100만 토큰 |
| Groq | [console.groq.com](https://console.groq.com) | GPT-OSS와 Qwen 3.8 27B, 모델당 하루 100회 요청 |
| OpenRouter | [openrouter.ai](https://openrouter.ai) | GLM-5.3 같은 `:free` 모델, 하루 50회 요청($10 충전 후 1,000회) |
| Cohere | [dashboard.cohere.com](https://dashboard.cohere.com) | Command A+, rate limit 안에서 무료 |
| SambaNova, Requesty | [cloud.sambanova.ai](https://cloud.sambanova.ai), [app.requesty.ai](https://app.requesty.ai) | GPT-OSS 120B / Gemma 4 31B, 일일 한도 작음 |

```bash
9aihub add-key nvidia        # paste the key when prompted; repeat for each provider
9aihub add-key gemini
9aihub connect claude-code --map opus=hub/free --map sonnet=hub/free --map haiku=hub/free
```

데스크톱 앱의 **Providers → Free tier** 필터에 모든 무료 티어가 한도와 가입 링크와 함께 나옵니다. `hub/free`를
거쳐 무료 티어 모델로 간 요청은 $0로 기록되고, 같은 모델을 다른 경로로 부르면(예: `gemini/gemini-3.8-flash`를
직접) 유료 가격이 그대로 적용됩니다. Gemini, Groq, Cerebras는 유료 키에서 같은 모델 id로 과금하기 때문입니다.
무료 티어는 자주 바뀌고 rate limit도 있으니, 프로바이더를 여러 개 추가해 `hub/free`가 폴백할 수 있게 하고
마지막 티어에는 로컬 모델을 두세요.

### 설명 가능한 라우팅

로그의 모든 요청에는 라우팅 이유가 붙습니다. 예:

```
model_map 'claude-*' → hub/balanced; balanced/cheap #2: deepseek/deepseek-flash via 'personal'
(skipped: anthropic key 'work' cooling down 42s for claude-sonnet-5-5, openai/gpt-6.2-sol: no enabled openai account, …)
```

에러는 먼저 분류한 다음 대응을 정합니다. 인증·할당량 실패는 **그 키**를 쿨다운하고,
rate limit은 **그 키와 모델**을 백오프하며, 5xx와 타임아웃은 짧게 쿨다운합니다. 잘못된 요청은
그대로 돌려주고 정상인 키를 쿨다운시키지 않습니다. 폴백은 첫 토큰이 스트리밍되기 전에만 일어나므로,
한 모델의 답 절반과 다른 모델의 답 절반을 받는 일은 없습니다.

<a id="routing-that-keeps-agents-working"></a>

### 에이전트를 멈추지 않게 하는 라우팅

- **세션 고정(session stickiness).** 대화의 다음 턴은 상태가 건강한 동안 이전 턴과 같은 키와 모델로 가서,
  Anthropic, OpenAI, DeepSeek, Gemini의 프롬프트 캐시가 계속 적중합니다. Claude Code와 Codex의 세션 id,
  `prompt_cache_key`가 오면 그것을 쓰고, 없으면 대화 시작 부분의 해시를 씁니다. 해시만, 메모리에, 한 시간 동안만
  보관합니다.
- **도구 호출 복구.** 저렴한 모델이나 오픈 모델이 도구 호출을 텍스트(`<tool_call>…`, `[TOOL_CALLS]…`, JSON
  블록)로 쓰면, 선언된 도구 이름이고 인자가 스키마에 맞을 때만 허브가 진짜 도구 호출로 바꿔 클라이언트에
  넘깁니다. 아니면 텍스트를 그대로 둡니다.
- **빈 응답 페일오버.** 텍스트도 도구 호출도 없는 200 응답은 도구에 무엇이든 전달되기 전에 다음 후보로
  재시도합니다. 스트리밍도 마찬가지입니다.

자세히: [docs/profiles-and-routing.md](../../docs/profiles-and-routing.md#session-stickiness).

<a id="runaway-guard-stop-agents-that-loop"></a>

### Runaway Guard: 무한 루프에 빠진 에이전트 멈추기

에이전트는 가끔 막힙니다. 같은 인자로 같은 도구를 부르고 같은 결과를 받는 일을 반복하거나, 한 세션에서 보통
작업으로는 말이 안 되는 양의 토큰을 씁니다. 허브는 에이전트 세션마다(해시만, 메모리에서) 똑같은 턴의 반복
(기본 6회), 분당 120회 초과 요청, 한 세션에서 5천만 토큰 / $20 초과를 지켜봅니다. 처음에는 **경고**(라우트 메모,
`x-9aihub-guard: warn`, 대시보드)하고, 루프가 계속되면 세션을 10분간 **차단**하며 도구 자체 형식으로 알기 쉬운
에러를 돌려줍니다. 차단된 요청은 프로바이더에 닿지 않습니다. 대시보드의 Guard 패널이나
`9aihub guard resume <id>`로 재개할 수 있고, 허브 키마다 세션 한도를 따로 둘 수 있습니다.
자세히: [docs/runaway-guard.md](../../docs/runaway-guard.md).

<a id="secret-shield-keys-never-leave-your-machine"></a>

### Secret Shield: 키는 내 컴퓨터 밖으로 나가지 않습니다

요청을 업스트림으로 보내기 전에, 허브는 프롬프트와 도구 결과에서 찾은 API 키와 토큰(OpenAI, Anthropic, Google,
AWS, GitHub, Slack, Stripe, JWT, 개인 키, 엔트로피가 높은 `.env` 시크릿, 9AIHub 키, 허브에 저장된 모든 프로바이더
키의 정확한 일치)을 `[REDACTED:openai_key:3f2a]` 같은 안정적인 플레이스홀더로 가립니다. 모델이 플레이스홀더를
다시 써 오면(예: 에이전트가 `.env`를 쓸 때) 도구로 돌아가는 길에 실제 값으로 복원합니다. 스트리밍도
마찬가지입니다. 매핑은 그 요청 동안만 존재합니다. 라우트 이유에는 `shield: masked 2 secrets`가 표시되고,
대시보드는 종류만 셀 뿐 값은 보여 주지 않습니다. `[shield] mode = "off" | "mask" | "mask_restore"`, 허용 목록
패턴을 지원하며, 서버에서는 허브 키에 필수로 걸 수 있습니다. 자세히: [docs/secret-shield.md](../../docs/secret-shield.md).

<a id="prove-the-cheapest-model-that-can-do-your-work"></a>

### Prove: *내* 일을 해낼 수 있는 가장 싼 모델

벤치마크는 내 코드베이스에 대해 거의 아무것도 말해 주지 않습니다. `9aihub prove scan`은 git 기록을 훑어 코드와
테스트를 함께 바꾼 커밋을 고르고, 일회용 복사본에서 하나씩 확인합니다. 커밋의 테스트가 부모 커밋에서는 실패하고
그 커밋에서는 통과해야 합니다(불안정한 테스트를 거르려고 두 번씩). 비용이 들지 않고 코드를 어디에도 보내지
않습니다. `9aihub prove run --models a/x,b/y --dry-run`은 계획과 카탈로그 가격 기준 비용 추정을 보여 줍니다. 실제
실행에서는 모든 모델이 같은 내장 하니스로 허브를 거쳐 작업을 다시 풀고(모델의 명령은 네트워크 없는 Docker 또는
bubblewrap 샌드박스에서 실행), 각 시도는 커밋의 원래 테스트로 채점됩니다. `9aihub prove report`는 모델별 통과율
(95% 구간 포함), 해결한 작업당 비용, 중앙값 소요 시간을 보여 줍니다.

**실제 실행은 돈이 들고 지정한 모델에 코드를 보내므로 기본값은 꺼짐입니다.** `[prove] allow_paid = true`, 명시적인
`--budget-usd`(실행 후 폐기되는 임시 허브 키로 강제)와 `--yes`가 필요합니다. 자세히: [docs/prove.md](../../docs/prove.md).

### Squeeze: 더 작은 도구 출력, 같은 신호

코딩 에이전트는 명령의 원시 출력을 그대로 컨텍스트에 붙여 넣습니다. 통과한 테스트 300줄, `npm install`
진행 표시, 재귀 디렉터리 목록, 거대한 diff. Squeeze는 그런 도구 결과를 업스트림으로 보내기 전에 다시 씁니다.
ANSI와 진행 표시 다시 그리기를 걷어내고, 실패한 테스트는 남기고 통과한 테스트는 버리며, 목록을 요약하고,
반복되는 빌드 줄을 합치고, 너무 긴 출력은 앞부분과 뒷부분만 남깁니다.

직접 기록한 실제 환경 픽스처 10개(cargo/pytest/go test, cargo build, npm install, git
diff/status/log, `ls -R`, `rg`)에서 Squeeze는 도구 결과 텍스트를 전체 **82.6%** 줄였습니다(픽스처별 64%에서
99.6%, `git diff`는 32%). 이 픽스처들은 일부러 시끄러운 것으로 골랐습니다. 실제 세션에는 Squeeze가 건드리지 않는
시스템 프롬프트, 코드, 파일 읽기도 들어 있으므로 **세션 단위 절감은 훨씬 적습니다. 설계 목표는 도구 호출이 많은
에이전트 세션에서 입력 토큰을 약 20~40% 줄이는 것입니다.** 전체 세션 벤치마크는 아직 하지 않았으니,
이 범위는 측정값이 아니라 목표로 보세요.

Squeeze는 파일 읽기 도구(`Read`, `read_file`, `view`, …)나 `cat`/`head`/`sed` 같은 명령의 출력을
**절대** 수정하지 않습니다. 에이전트의 다음 Edit 호출이 그 바이트와 정확히 일치해야 하기 때문입니다. 짧은 에러
(4,000자 미만)는 그대로 통과합니다. 출력이 더 길어지는 일은 없습니다.
자세히: [docs/squeeze.md](../../docs/squeeze.md).

### 절감 원장

모든 요청에 대해 입력/출력 토큰, 캐시 읽기/쓰기, 비용(프로바이더 TOML 가격 기준), Squeeze로 아낀 토큰과
그 금액을 기록합니다. 데스크톱 앱은 오늘, 7일, 30일 합계를 보여 줍니다.

### 다중 계정 라운드 로빈

같은 프로바이더에 키를 여러 개 추가하세요(`--label work`, `--label personal`). 라우터가 키를 번갈아 쓰면서
키별 상태를 추적합니다: 쿨다운 상태, 마지막 에러, 지연 시간, 성공·실패 횟수.

<a id="quota-tracking"></a>

### 쿼터 추적

**Quota** 페이지는 프로바이더 키와 허브 키마다 얼마나 썼고 언제 리셋되는지 보여 주며, 80 %에서 경고합니다.
숫자는 프로바이더가 원래 보내는 rate limit 헤더(OpenAI, Anthropic, Groq 등 OpenAI 스타일 API, `429` 때의
OpenRouter), 켜 두면 OpenRouter와 DeepSeek의 키 정보 엔드포인트, 또는 직접 입력한 한도(일/월 단위 요청 수,
토큰, 달러와 리셋 시각·날짜·시간대)를 허브가 세어서 얻습니다. 다 쓴 키는 리셋될 때까지 건너뜁니다. 쿼터를
확인하려고 요청을 소모하지 않으며, 구독 토큰을 읽지도 않습니다. 자세히: [docs/quota.md](../../docs/quota.md).

<a id="combo-models"></a>

### 콤보 모델

`my-coder` 같은 나만의 모델 이름을 붙이고, `provider/model` 타깃의 순서 있는 목록과 폴백, 가중 라운드 로빈,
최저가 우선 중 하나의 전략을 줍니다. 어떤 클라이언트든 `/v1`에서 호출할 수 있고, `/v1/models`에도 나오며, 허브
키의 모델 허용 목록은 그 타깃에도 적용됩니다.

```sh
9aihub combo add my-coder anthropic/claude-sonnet-5-5 openai/gpt-6.2-sol
```

**Combos** 페이지(드래그로 순서 변경, 어떤 타깃이 응답하는지 테스트)나 `9aihub combo add|list|rm|test`로
관리합니다. 자세히: [docs/combos.md](../../docs/combos.md).

<a id="free-model--price-updates"></a>

### 모델·가격 무료 업데이트

새 모델, 가격 변경, 컨텍스트 윈도, 무료 티어가 머지된 그날 업그레이드 없이 허브에 반영됩니다. 다른 라우터는
이걸 구독으로 팔지만 여기서는 무료입니다. [`providers/`](../../providers/)의 모든 변경은 서명된 카탈로그로
빌드되고, 허브는 하루 한 번 확인해 Ed25519 서명을 검증하고, 더 오래되었거나 너무 큰 파일은 거부하며, 오프라인일
때는 마지막 정상본을 유지합니다. 데이터만 업데이트할 뿐 쓰고 있는 프로바이더의 엔드포인트나 인증 방식은 바꾸지
않고, 내 프로바이더 파일이 항상 우선합니다. 요청은 익명입니다(id 없음, 텔레메트리 없음). `[catalog] auto_update =
false`로 끄거나, **Settings → Model catalog**와 `9aihub catalog status|update`에서 버전을 보고 **Check now**를 누를
수 있습니다. 확인은 카탈로그 공개 키가 들어간 빌드에서만 동작하며, 메인테이너가 그 키를 공개하기 전까지는
([메인테이너 설정](../../docs/catalog.md#maintainer-setup-one-time)) 허브가 요청을 보내지 않고 바이너리에 내장된
데이터를 씁니다. 자세히: [docs/catalog.md](../../docs/catalog.md).

### 예산

어떤 티어에든 `daily_budget_usd`를 설정할 수 있습니다. 그 티어의 오늘 지출이 상한에 닿으면
다음 날까지 그 티어를 건너뜁니다(라우팅 이유에도 그렇게 기록됩니다).

### 데스크톱 앱

라우터를 프로세스 안에서 돌리는 Tauri 2 트레이 앱(React + TypeScript)입니다. 개요, 라우팅 이유가 보이는
실시간 요청 스트림, 프로바이더와 키, 프로필, 원클릭 클라이언트 연결, 설정, ⌘K 명령 팔레트를 갖췄습니다.
창을 닫아도 라우터는 트레이에서 계속 돌아갑니다.

![실시간 요청](../../docs/images/live.png)

자세히: [docs/desktop.md](../../docs/desktop.md).

### 웹 대시보드와 읽기 전용 공유

`9aihub serve`는 `http://127.0.0.1:31391/`에서 대시보드도 제공합니다. `9aihub share`는 휴대폰이나 다른
컴퓨터용 **읽기 전용 링크**를 출력합니다. 실시간 흐름, 사용량, 프로바이더 상태는 보이지만 키, 프롬프트, 설정은
보이지 않습니다. `--tunnel cloudflare` 또는 `--tunnel tailscale`을 붙이면 다른 네트워크에서도 접근할 수 있습니다
(이미 설치한 도구를 사용하며, 아무것도 번들하지 않습니다). 언제든 `9aihub share --revoke`로 취소하세요.
자세히: [docs/remote-dashboard.md](../../docs/remote-dashboard.md).

<a id="remote-access-accounts-and-hub-keys"></a>

### 원격 접근, 계정, 허브 키

내 도메인(`https://hub.example.com`)으로 어디서든 허브를 쓸 수 있습니다. **Settings › Public access**에서
Cloudflare API 토큰을 붙여 넣고 존과 서브도메인을 고르면, 허브가 Cloudflare Tunnel과 DNS 레코드를 설정합니다.
설치된 `cloudflared`를 실행할 뿐 아무것도 번들하지 않습니다. 도메인이 없다면 빠른 `trycloudflare.com` 터널을
쓰세요. 공개 접근은 기본값이 꺼짐이고, 공개 호스트 이름에서 익명으로 쓸 수 있는 것은 없습니다:

- **계정.** 오너는 로그인(argon2id 비밀번호 + 선택적 TOTP 2FA)하면 대시보드 전체를 씁니다. 만들어 준 일반
  계정은 자기 키의 사용량을 보고 자기 키로 채팅할 수 있습니다.
- **허브 키**(`sk-hub-u-…`). 사람이나 도구마다 전용 키를 주고, 일/월 토큰 한도, USD 한도, 분당 요청 수, 모델
  glob, 만료일을 걸 수 있습니다. 한도를 넘으면 어떤 한도인지와 언제 리셋되는지를 담은 `429` 또는 `403`이
  클라이언트 자체 에러 형식으로 돌아갑니다. 키는 해시로 저장되고, 한 번만 보이며, 즉시 폐기됩니다.
- **감사 로그**: 로그인, 로그인 실패, 키·사용자·설정 변경을 클라이언트 IP와 함께 남깁니다.

자세히: [docs/remote-access.md](../../docs/remote-access.md).

<a id="run-it-for-your-team-vps--docker"></a>

### 팀용으로 운영하기 (VPS / Docker)

회사 전체가 허브 하나를 씁니다. 관리자는 회사가 비용을 내는 프로바이더 API 키를 추가하고, 직원마다 계정과
토큰·USD·속도·모델 한도가 걸린 허브 키를 받습니다. **서버 모드**는 모든 요청을 공개 요청으로 취급합니다:
대시보드는 오너 로그인(+ 2FA), `/v1`은 허브 키, HTTP로는 관리자 토큰 불가, CLI Bridge 없음(구독은 개인용).
프로바이더 키는 데이터 볼륨 밖에 보관하는 키로 암호화해 저장합니다. 서버에서는 `hub/free`가 NVIDIA NIM과
Cohere 체험 키를 건너뜁니다. 체험 약관은 키 주인의 개인 평가용이지 회사 공용 허브용이 아니기 때문입니다
(관리자가 다시 켤 수 있습니다).

```sh
git clone https://github.com/modoro-digital/9AiHub.git && cd 9AiHub/deploy
cp .env.example .env                                  # HUB_DOMAIN=hub.example.com
mkdir -p secrets && openssl rand -hex 32 > secrets/9aihub_secrets_key
sudo chown 10001:10001 secrets/9aihub_secrets_key && sudo chmod 400 secrets/9aihub_secrets_key
docker compose up -d                                  # 9AIHub + Caddy (automatic HTTPS)
docker compose exec 9aihub 9aihub user add admin --owner
```

compose 파일은 `ghcr.io/modoro-digital/9aihub`(linux/amd64, linux/arm64)를 받습니다. 버전을 고정하려면
`deploy/.env`에 `NINEAIHUB_VERSION=0.3.0`을 쓰세요. 이미지는 릴리스 워크플로가 푸시하므로 릴리스 파일보다 조금
늦게 올라옵니다. 이 체크아웃에서 직접 빌드하려면 `deploy/docker-compose.yml`의 `build:` 줄 주석을 해제하세요.

그다음 `https://hub.example.com`에서 로그인합니다. Docker 없이 쓰려면 TLS 리버스 프록시 뒤에서
`9aihub serve --server --public-url https://hub.example.com`을 [`deploy/9aihub.service`](../../deploy/9aihub.service)
systemd 유닛과 함께 실행하세요. 백업, 업그레이드, 키 교체, 방화벽: [docs/server-mode.md](../../docs/server-mode.md).

<a id="supported-tools"></a>

## 지원 도구

| 클라이언트 | 설정 | 방법 |
|---|---|---|
| **Claude Code** | 자동 + 모델 매핑 | `~/.claude/settings.json`에 `ANTHROPIC_BASE_URL`과 `ANTHROPIC_AUTH_TOKEN`을 설정합니다. 원하면 Opus / Sonnet / Haiku 티어, 서브에이전트, 시작 모델을 아무 9AIHub 타깃에 매핑할 수 있습니다(`9aihub connect claude-code --map opus=hub/best --map haiku=hub/cheap`). |
| **OpenCode** | 자동 + 모델 매핑 | `~/.config/opencode/opencode.json`에 `9aihub` 프로바이더(`@ai-sdk/openai-compatible`), `model`, 선택적으로 `small_model`을 추가합니다. |
| **Qwen Code** | 자동 + 모델 매핑 | `~/.qwen/settings.json`에 `modelProviders.openai` 항목을 추가하고, OpenAI 인증 방식을 선택하고, `model.name`을 설정합니다. |
| **Factory Droid** | 자동 + 모델 매핑 | `~/.factory/settings.json`의 `customModels`에 `9AIHub · <model>` 항목을 최대 세 개 추가합니다. |
| **DeepSeek Harness** | 자동 | `~/.dsh/.env`에 `DEEPSEEK_BASE_URL`과 `DEEPSEEK_API_KEY`를 설정합니다(`9aihub connect dsh`). DeepSeek 경로는 Anthropic Messages를 사용하며, `deepseek-*`는 `model_map`으로 매핑합니다. |
| **Cline**, **Roo Code**, **Kilo Code** | 수동 | base URL `http://127.0.0.1:31391/v1`과 `sk-hub-…` 키를 쓰는 OpenAI Compatible 프로바이더. 이 확장들은 설정을 에디터 저장소에 보관하므로 우리가 쓸 수 없습니다. |
| **Continue** | 수동 | `~/.continue/config.yaml`에 `apiBase`가 있는 `provider: openai` 모델. |
| **Zed** | 수동 | Zed 설정의 `language_models.openai_compatible`. 키는 Agent Panel에서 입력합니다. |
| **Crush**, **Goose**, **Aider** | 수동 | 사용자 정의 completions 프로바이더(`crushrc`), `OPENAI_HOST`를 쓰는 OpenAI 프로바이더(`goose configure`), 또는 `openai-api-base` + `openai/<model>`(aider). |
| **Codex CLI** | 자동 + 모델 매핑 | `~/.codex/config.toml`에 `wire_api = "responses"`인 `[model_providers.9aihub]` 프로바이더와 `model_provider`, `model`을 추가합니다. Codex는 9AIHub의 OpenAI **Responses API**(`/v1/responses`)와 통신하고, 여기서 어떤 프로바이더로든 라우팅됩니다. |
| **Cursor** | 지원 안 함 | Cursor는 사용자 정의 엔드포인트를 자사 서버에서 호출하므로, `127.0.0.1`에 있는 허브에 닿을 수 없습니다. 9AIHub를 인터넷에 노출하는 것은 지원하지 않으며 권장하지도 않습니다. |

`connect`는 원본 파일을 한 번 백업하고(`<file>.9aihub.bak`), 원자적으로 쓰고, 파싱할 수 없는 파일은 건드리지 않으며,
바꾼 내용을 정확히 기록해 `disconnect`가 그 부분만 복원하게 합니다.
클라이언트별 세부 사항과 출처: [docs/clients.md](../../docs/clients.md).

OpenAI Chat Completions, OpenAI Responses API(상태 비저장) 또는 Anthropic Messages를 말하는
다른 도구도 모두 동작합니다. `http://127.0.0.1:31391/v1`(OpenAI) 또는 `http://127.0.0.1:31391`(Anthropic)을
가리키고 `sk-hub-…` 키를 쓰면 됩니다.

<a id="providers"></a>
<a id="supported-providers"></a>

## 지원 프로바이더

[`providers/*.toml`](../../providers/)에서 생성: API·로컬 프로바이더 118개(옵트인 CLI Bridge 항목 3개는
[CLI Bridge](#cli-bridge-experimental-opt-in) 참고). 가격과 모델 목록은 2026-12-21과 2026-12-22에 확인했습니다.
id, 티어, 모델 수, 무료 티어, 메모가 담긴 전체 표는 [영어 README](../../README.md#providers)에 있습니다.

- **모델 연구소 (16):** OpenAI, Anthropic, Google Gemini, xAI, Mistral, Cohere, DeepSeek, Meta, Amazon Nova, AI21, Arcee, Reflection AI, Sakana AI, poolside, WRITER, Upstage
- **고속 추론 & GPU 클라우드 (28):** Groq, Cerebras, Fireworks, Together, Hyperbolic, Nebius, Chutes, SambaNova, DeepInfra, Novita, Baseten, Parasail, FriendliAI, Crusoe, GMI Cloud, Featherless, Inception, Morph, Doubleword, Tenstorrent, W&B (CoreWeave), Prime Intellect, NEAR AI, Phala, Tinfoil, Synthetic, Tinker, Ollama Cloud
- **게이트웨이 & 애그리게이터 (13):** OpenRouter, NVIDIA NIM, Vercel AI Gateway, Requesty, Hugging Face, AI/ML API, Kilo, LLM Gateway, OpenCode Console, Abacus.AI, Poe, Venice, Cortecs
- **하이퍼스케일러 & 플랫폼 (8):** Amazon Bedrock, Azure OpenAI, Cloudflare Workers AI, Oracle OCI, Snowflake Cortex, DigitalOcean, Vultr, Hetzner
- **유럽 (8):** Scaleway, OVHcloud, STACKIT, Infomaniak, evroc, Berget, Regolo, CloudFerro
- **중국 & 아시아 (22):** Qwen (Model Studio, Bailian), Z.ai / Zhipu, Moonshot Kimi (+ 중국), MiniMax (+ 중국), SiliconFlow (+ 중국), StepFun, Baidu Qianfan, Volcano Engine Ark, BytePlus, Tencent TokenHub, Huawei MaaS, SenseNova, Xiaomi MiMo, LongCat, Qiniu, ModelScope, Sarvam
- **로컬 서버, 키 불필요 (23):** Ollama, LM Studio, vLLM, llama.cpp, Jan, SGLang, LocalAI, TGI, Docker Model Runner, Xinference, LiteLLM Proxy, KoboldCpp, TabbyAPI, GPT4All, text-generation-webui, Lemonade, mistral.rs, exo, LMDeploy, llamafile, RamaLama, llama-swap, MLX LM

기존 와이어 포맷을 쓰는 프로바이더를 추가하려면 TOML 파일 하나와 내장 목록에 Rust 한 줄이면 됩니다.
[docs/adding-a-provider.md](../../docs/adding-a-provider.md)를 보세요.

<a id="configuration"></a>

## 설정

`config.toml`은 첫 실행 때 새 로컬 키와 내장 프로필을 담아 생성됩니다.

| OS | 설정(`config.toml`, `providers/`) | 데이터(`9aihub.db`) |
|---|---|---|
| Linux | `~/.config/9aihub/` | `~/.local/share/9aihub/` |
| macOS | `~/Library/Application Support/9aihub/` | 동일 |
| Windows | `%APPDATA%\9aihub\` | 동일 |

| 변수 | 효과 |
|---|---|
| `NINEAIHUB_HOME` | 모든 것(설정, 프로바이더, 데이터베이스, 시크릿 파일)을 이 디렉터리 하나에 둠 |
| `NINEAIHUB_SECRETS=file` | API 키를 OS 키체인 대신 `0600` 권한의 `secrets.json`에 저장(헤드리스 서버, CI) |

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

`profiles` 목록은 내장 프로필을 대체하므로, 계속 쓰고 싶다면 생성된 `best`/`balanced`/`cheap` 항목을 남겨 두세요.
전체 레퍼런스: [docs/configuration.md](../../docs/configuration.md).

<a id="privacy--security"></a>

## 개인정보와 보안

- **로컬 전용.** 라우터는 `127.0.0.1`에 바인딩되고, 이 컴퓨터를 가리키는 `Host` 이름에만 응답합니다
  (DNS 리바인딩 방어).
- **두 가지 시크릿.** AI 도구는 `/v1/*`에서만 동작하는 프록시 키(`sk-hub-…`)를 받습니다. 관리 API
  (`/api/*`: 계정, 설정, 클라이언트 설정)는 별도의 관리 토큰(`sk-hub-admin-…`)이 필요합니다. 이 토큰은 도구 설정에
  절대 쓰이지 않고, `Forwarded`/`X-Forwarded-For` 헤더가 없는 루프백 요청에만 응답하므로 터널을 통해서는 닿을 수
  없습니다. 도구 설정이 유출되어도 프로바이더 키를 읽거나 다른 곳으로 돌리는 데 쓸 수 없습니다.
- **키는 엔드포인트에 묶입니다.** 계정의 base URL을 다른 호스트로 바꾸려면 API 키를 다시 입력해야 합니다.
- **키는 OS 키체인에 저장됩니다**(macOS Keychain, Windows Credential Manager, Linux의 Secret Service).
  키체인을 쓸 수 없으면 `0600` 권한 파일에 저장하고 9AIHub가 경고합니다. 처음 선택된 백엔드를 기억하므로
  키체인 가용성이 바뀌어도 키가 "사라지지" 않습니다. 키는 SQLite나 로그에 절대 들어가지 않습니다.
- **로그는 메타데이터만.** 원장은 모델, 토큰, 비용, 지연 시간, 상태, 라우팅 이유를 저장하며 프롬프트나 응답은
  저장하지 않습니다. 업스트림 에러 텍스트는 300자로 자르고, 키처럼 보이는 것은 가립니다.
- **읽기 전용 공유는 옵트인.** 뷰어 토큰(`sk-hub-view-…`)은 `/view/api/*`의 가려진 메타데이터만 읽을 수 있고,
  rate limit이 걸려 있으며, `9aihub share --revoke`로 취소합니다.
- **채팅은 내 컴퓨터에 남습니다.** 데스크톱 앱의 Chat 화면은 대화를 앱의 로컬 IndexedDB에만 보관합니다.
  대화는 채팅 상대 프로바이더로 전송되지만, 허브 로그에 기록되거나 뷰어 링크로 공유되지 않습니다. 대화를 지우면 완전히 사라집니다.
- **시크릿은 나가기 전에 가립니다.** [Secret Shield](../../docs/secret-shield.md)는 요청이 어떤 프로바이더로
  가기 전에 API 키, 토큰, 개인 키, `.env` 시크릿, 허브에 저장된 모든 프로바이더 키를 플레이스홀더로 바꾸고,
  로컬 도구로 돌아가는 응답에서만 복원합니다. 매핑은 한 요청 동안 메모리에만 있고, 로그와 대시보드에는 개수와
  종류만 보입니다.
- **폭주하는 에이전트는 멈춥니다.** [Runaway Guard](../../docs/runaway-guard.md)는 루프에 빠지거나 과소비하는
  에이전트 세션을 먼저 경고하고 그다음 차단합니다. 메모리에서, 해시만 씁니다.
- **공개 접근은 옵트인이며 익명이 아닙니다.** 공개 호스트 이름에서는 대시보드에 계정(`Secure; HttpOnly;
  SameSite=Strict` 쿠키, CSRF 토큰, 로그인 rate limit과 잠금)이, `/v1/*`에는 허브 키가 필요합니다. 관리자 토큰은
  그곳에서 거부됩니다.
- **텔레메트리 없음.** 9AIHub는 설정한 프로바이더와만 통신합니다. 분석도 크래시 리포트도 없습니다. 유일한 예외는
  끌 수 있는 [모델 카탈로그](../../docs/catalog.md) 확인으로, 하루 한 번 GitHub의 공개 서명 파일을 익명으로
  `GET`합니다(식별자 없음, `User-Agent: 9aihub/<version>`만). `[catalog] auto_update = false`로 끕니다.

취약점을 발견했나요? [SECURITY.md](../../SECURITY.md)를 보세요.

<a id="subscriptions--terms-of-service"></a>

## 구독과 서비스 약관

9AIHub는 **구독 OAuth 토큰(Claude Pro/Max, ChatGPT Plus 등)을 절대 읽거나 저장하거나 프록시하지 않습니다.**
각 프로바이더의 **공식 API 키**로 동작합니다.

소비자용 구독은 벤더 자체 앱용으로 라이선스됩니다. 예를 들어 Anthropic은 서드파티 도구가 Free, Pro, Max 플랜
자격 증명으로 요청을 라우팅하거나 Claude.ai 세션 토큰을 중계하는 것을 허용하지 않습니다. Anthropic의
[Claude Code legal and compliance 페이지](https://code.claude.com/docs/en/legal-and-compliance)를 참고하세요.
구독 토큰을 프록시에 통과시키면 계정이 위험해지므로, 우리는 그런 기능을 만들지 않습니다.

<a id="cli-bridge-experimental-opt-in"></a>

### CLI Bridge (실험적, 옵트인)

*CLI Bridge*는 **직접 설치한, 수정하지 않은 공식 CLI**(Claude Code `claude -p`, `codex exec`, Gemini CLI)를
실행하며, 로그인은 벤더 자체 흐름으로 합니다. 9AIHub는 빈 임시 폴더에서 CLI를 하위 프로세스로 띄울 뿐이고,
CLI 자체 도구는 끄거나 제한합니다. CLI의 자격 증명 파일은 절대 읽지 않습니다.

```sh
claude login                      # the vendor's own sign-in, once
9aihub bridge test claude-cli
9aihub bridge enable claude-cli   # then use hub/subscription or claude-cli/default
```

알아 둘 제약: 텍스트만(클라이언트 도구가 있는 요청은 기본적으로 bridge를 건너뜀), 요청마다 몇 초의 시작 시간,
CLI마다 자체 시스템 프롬프트가 붙음, 로컬 요청만, CLI당 기본 동시 실행 2개, 비용은 $0 "subscription"으로 표시.
**실행되는 것은 당신의 공식 CLI이며, 벤더 약관 준수는 본인 책임이고, 개인적·대화형 수준의 사용을 위한
기능입니다.** 자세히: [docs/cli-bridge.md](../../docs/cli-bridge.md).

<a id="roadmap"></a>

## 로드맵

**다음**
- **컨텍스트 초과 시 자동 재라우팅** (더 큰 컨텍스트 모델로)
- **서명된 데스크톱 빌드** (macOS 공증, Windows 코드 서명), 이후 데스크톱 앱용 Homebrew cask

범위 밖: 웹 스크래핑 방식의 "무료" 프로바이더, MITM 가로채기, 구독 토큰 재사용, 이미지/오디오 엔드포인트.

<a id="faq"></a>

## 자주 묻는 질문

### 9AIHub는 무료이고 오픈 소스인가요?

네. 코드는 MIT 라이선스로 GitHub에 있습니다. 9AIHub 자체는 무료입니다. 내 API 키로 쓴 만큼 프로바이더에
직접 지불하거나, 무료 티어(Cohere, NVIDIA NIM)와 Ollama 로컬 모델을 쓰면 됩니다.

### 내가 고른 프로바이더 말고 다른 곳으로 프롬프트가 가나요?

아니요. 중간에 9AIHub 서버는 없습니다. 라우터는 내 컴퓨터에서 돌고, `127.0.0.1`에 바인딩하며, 각 요청을
프로필이 고른 프로바이더로 바로 보냅니다. 텔레메트리가 없고, 원장에는 메타데이터만 저장할 뿐 프롬프트나 응답은
저장하지 않습니다. 클라우드 프로바이더로 보내는 프롬프트는 프로바이더가 읽어야 하므로 당연히 내 컴퓨터를
떠나지만, 그 안의 API 키와 토큰은 먼저 [Secret Shield](../../docs/secret-shield.md)가 가립니다. 로컬에만 두고
싶다면 Ollama로 라우팅하세요. [개인정보와 보안](#privacy--security) 참고.

### 어떤 도구가 동작하나요?

Claude Code, Codex CLI, OpenCode, Qwen Code, Factory Droid, DeepSeek Harness는 자동으로 연결됩니다. Cline, Roo Code,
Kilo Code, Continue, Zed, Crush, Goose, Aider는 9AIHub가 출력해 주는 몇 가지 수동 단계가 필요합니다.
OpenAI Chat Completions, OpenAI Responses API, Anthropic Messages를 말하는 다른 도구도 동작합니다.
Cursor는 자사 서버에서 사용자 정의 엔드포인트를 호출하므로 동작하지 않습니다. [지원 도구](#supported-tools)를 참고하세요.

### Claude나 ChatGPT 구독을 쓸 수 있나요?

그 토큰으로는 안 됩니다. 9AIHub는 공식 API 키로 동작하며 구독 OAuth 토큰을 읽거나 저장하거나 프록시하지
않습니다. 실험적·옵트인인 [CLI Bridge](#cli-bridge-experimental-opt-in)는 대신 직접 설치한 공식 CLI를 구동합니다.
그 외에는 API 키, 무료 티어, 로컬 모델을 쓰세요. [구독과 서비스 약관](#subscriptions--terms-of-service) 참고.

### 팀이 허브 하나를 같이 쓸 수 있나요?

네. VPS에서 [서버 모드](#run-it-for-your-team-vps--docker)로 돌리면 됩니다. 관리자가 회사가 비용을 내는 API 키를
추가하고, 각자에게 계정과 토큰·USD·속도·모델 한도가 걸린 허브 키를 주며, 감사 로그도 남습니다. 이렇게 API 키를
공유하세요. 개인 구독은 공유하면 안 됩니다. Claude Pro/Max, ChatGPT Plus 같은 요금제는 사람 단위라서 서버
모드에서는 CLI Bridge가 꺼져 있습니다.

### 왜 Rust인가요?

라우터는 하루 종일 모든 요청 앞에 서 있으므로 작고, 예측 가능하고, 안전해야 합니다. Rust 덕분에 약 15 MB짜리
네이티브 바이너리 하나, 유휴 시 약 26 MB RAM, Node나 Docker 런타임 불필요, 모든 crate에서 `unsafe` 코드 금지를
달성했습니다. 데스크톱 앱 안에서도 같은 코어가 돌아갑니다.

### 프로바이더를 직접 호출하는 것과 무엇이 다른가요?

도구와 프로바이더마다 설정하는 대신, 모든 도구에 엔드포인트 하나와 로컬 키 하나면 됩니다. 여기에 더해
첫 바이트가 스트리밍되기 전 티어·프로바이더·키를 넘나드는 폴백, 시끄러운 도구 출력을 줄이는 Squeeze,
요청별 비용을 기록하는 절감 원장, 티어별 일일 예산, 모든 요청의 라우팅 이유를 얻습니다.

### 완전히 로컬로 돌릴 수 있나요?

네. Ollama는 키가 필요 없는 내장 프로바이더이고, `hub/balanced`와 `hub/cheap` 프로필은 이미 `local` 티어로
끝납니다. Ollama만 대상으로 하는 프로필을 만들면 어떤 요청도 컴퓨터 밖으로 나가지 않습니다.

### 데스크톱 빌드는 서명되어 있나요?

아직 아닙니다. 처음 열 때 OS가 경고합니다. [서명되지 않은 데스크톱 앱 열기](#opening-the-unsigned-desktop-app)를
따르거나, SHA-256 체크섬을 확인하거나, 대신 CLI와 브라우저 대시보드를 쓰세요.

<a id="contributing"></a>

## 기여하기

가장 빠르게 돕는 방법: **프로바이더를 추가하거나 모델 가격을 고치는 것. TOML 풀 리퀘스트 하나면 됩니다.**
[docs/adding-a-provider.md](../../docs/adding-a-provider.md)와 [CONTRIBUTING.md](../../CONTRIBUTING.md)에서 시작하세요.

문서(영어): [Getting started](../../docs/getting-started.md) · [Configuration](../../docs/configuration.md) ·
[Profiles & routing](../../docs/profiles-and-routing.md) · [Squeeze](../../docs/squeeze.md) ·
[Clients](../../docs/clients.md) · [Desktop app](../../docs/desktop.md) · [Remote dashboard](../../docs/remote-dashboard.md) ·
[Architecture](../../docs/architecture.md) · [Admin API](../../docs/admin-api.md) · [Changelog](../../CHANGELOG.md)

<a id="license"></a>

## 라이선스

[MIT](../../LICENSE). 서드파티 라이선스는 [NOTICE](../../NOTICE)를 보세요.
