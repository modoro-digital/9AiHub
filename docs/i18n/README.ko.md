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

[빠른 시작](#quick-start) · [기능](#features) · [지원 도구](#supported-tools) · [프로바이더](#providers) · [FAQ](#faq) · [변경 내역](../../CHANGELOG.md)

[🇬🇧 English](../../README.md) · [🇨🇳 简体中文](README.zh-CN.md) · [🇯🇵 日本語](README.ja.md) · 🇰🇷 **한국어** · [🇪🇸 Español](README.es.md) · [🇧🇷 Português (Brasil)](README.pt-BR.md) · [🇷🇺 Русский](README.ru.md) · [🇩🇪 Deutsch](README.de.md) · [🇫🇷 Français](README.fr.md) · [🇻🇳 Tiếng Việt](README.vi.md) · [🇮🇩 Bahasa Indonesia](README.id.md)

> 이 번역은 v0.2.0 다운로드 버전 기준입니다. `main`의 새 기능(118개 제공자, 무료 티어, 할당량 추적, 콤보 모델, 계정과 허브 키, VPS 팀 배포, CLI Bridge)은 [영어 README](../../README.md)를 참고하세요.

![9AIHub 데스크톱 앱: 개요](../../docs/images/overview.png)

</div>

> [!NOTE]
> 이 번역은 기준 문서인 영어 README보다 늦게 갱신될 수 있습니다. 풀 리퀘스트를 통한 개선을 환영합니다.

> **상태: v0.2.** 라우터, CLI, 데스크톱 앱이 22개 프로바이더의 API 키와 13개 코딩 도구로
> 처음부터 끝까지 동작합니다. 아직 초기 소프트웨어라 거친 부분이 있을 수 있고 1.0 이전에 설정이 바뀔 수 있습니다.
> 버그와 아이디어는 [Issues](https://github.com/modoro-digital/9AiHub/issues)에 남겨 주세요.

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
- **Homebrew** (macOS, Linux): `brew install modoro-digital/tap/9aihub` (대시보드 내장 CLI. 데스크톱 앱은 아직 서명되지 않아 cask가 없습니다).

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
| `9aihub add-key <provider> [--label L] [--base-url URL]` | 프로바이더 계정 추가. 키는 stdin에서 읽음(또는 입력 요청) |
| `9aihub providers` | 프로바이더와 설정된 계정 목록 |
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

프로필은 그냥 설정입니다. 수정하고, 직접 만든 프로필을 추가하고, 티어별 일일 예산을 정할 수 있습니다.
자세히: [docs/profiles-and-routing.md](../../docs/profiles-and-routing.md).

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

<a id="supported-tools"></a>

## 지원 도구

| 클라이언트 | 설정 | 방법 |
|---|---|---|
| **Claude Code** | 자동 + 모델 매핑 | `~/.claude/settings.json`에 `ANTHROPIC_BASE_URL`과 `ANTHROPIC_AUTH_TOKEN`을 설정합니다. 원하면 Opus / Sonnet / Haiku 티어, 서브에이전트, 시작 모델을 아무 9AIHub 타깃에 매핑할 수 있습니다(`9aihub connect claude-code --map opus=hub/best --map haiku=hub/cheap`). |
| **OpenCode** | 자동 + 모델 매핑 | `~/.config/opencode/opencode.json`에 `9aihub` 프로바이더(`@ai-sdk/openai-compatible`), `model`, 선택적으로 `small_model`을 추가합니다. |
| **Qwen Code** | 자동 + 모델 매핑 | `~/.qwen/settings.json`에 `modelProviders.openai` 항목을 추가하고, OpenAI 인증 방식을 선택하고, `model.name`을 설정합니다. |
| **Factory Droid** | 자동 + 모델 매핑 | `~/.factory/settings.json`의 `customModels`에 `9AIHub · <model>` 항목을 최대 세 개 추가합니다. |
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

[`providers/*.toml`](../../providers/)에서 생성했습니다. 가격과 모델 목록은 2026-12-21에 확인했습니다.

| 프로바이더 | Id | 기본 티어 | 와이어 포맷 | 모델 수 | 비고 |
|---|---|---|---|---|---|
| Alibaba Cloud Model Studio (Qwen) | `dashscope` | cheap | `openai-chat` | 3 | 국제(싱가포르) 리전. 키는 리전에 묶임 |
| Anthropic | `anthropic` | paid | `anthropic-messages` | 4 | |
| Cerebras | `cerebras` | cheap | `openai-chat` | 3 | 유료 티어 컨텍스트 한도 |
| Chutes | `chutes` | paid | `openai-chat` | 4 | 오픈 카탈로그 |
| Cohere | `cohere` | free | `openai-chat` | 1 | OpenAI Compatibility API. Command A+는 rate limit까지 무료 |
| DeepSeek | `deepseek` | cheap | `openai-chat` | 2 | |
| Fireworks AI | `fireworks` | paid | `openai-chat` | 4 | 오픈 카탈로그: 모든 `accounts/<owner>/models/<model>` 경로 |
| Google Gemini | `gemini` | paid | `gemini` | 6 | |
| Groq | `groq` | cheap | `openai-chat` | 3 | |
| Hyperbolic | `hyperbolic` | paid | `openai-chat` | 5 | 오픈 카탈로그. 도구 호출은 GLM 모델에만 문서화됨 |
| MiniMax | `minimax` | cheap | `anthropic-messages` | 4 | Anthropic 호환 엔드포인트 |
| Mistral AI | `mistral` | paid | `openai-chat` | 4 | |
| Moonshot AI (Kimi) | `moonshot` | cheap | `anthropic-messages` | 3 | Anthropic 호환 엔드포인트 |
| Nebius Token Factory | `nebius` | paid | `openai-chat` | 8 | 오픈 카탈로그 |
| NVIDIA NIM (API Catalog) | `nvidia` | free | `openai-chat` | 3 | 오픈 카탈로그. 무료 체험 엔드포인트, 토큰당 가격 없음 |
| Ollama (local) | `ollama` | local | `openai-chat` | 4 | 오픈 카탈로그: pull한 모든 모델 태그. 키 불필요 |
| OpenAI | `openai` | paid | `openai-chat` | 4 | |
| OpenRouter | `openrouter` | paid | `openai-chat` | 11 | 오픈 카탈로그: 모든 `vendor/model` 슬러그 |
| SiliconFlow | `siliconflow` | paid | `openai-chat` | 4 | 오픈 카탈로그(국제 사이트) |
| Together AI | `together` | paid | `openai-chat` | 6 | 오픈 카탈로그 |
| xAI (Grok) | `xai` | paid | `openai-chat` | 3 | 프롬프트가 200K 토큰 이상이면 가격 두 배 |
| Z.ai (GLM) | `zai` | cheap | `anthropic-messages` | 4 | Anthropic 호환 엔드포인트 |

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
- **텔레메트리 없음.** 9AIHub는 설정한 프로바이더와만 통신합니다. 분석도, 크래시 리포트도, 업데이트 확인 핑도 없습니다.

취약점을 발견했나요? [SECURITY.md](../../SECURITY.md)를 보세요.

<a id="subscriptions--terms-of-service"></a>

## 구독과 서비스 약관

9AIHub는 **구독 OAuth 토큰(Claude Pro/Max, ChatGPT Plus 등)을 절대 읽거나 저장하거나 프록시하지 않습니다.**
각 프로바이더의 **공식 API 키**로 동작합니다.

소비자용 구독은 벤더 자체 앱용으로 라이선스됩니다. 예를 들어 Anthropic은 서드파티 도구가 Free, Pro, Max 플랜
자격 증명으로 요청을 라우팅하거나 Claude.ai 세션 토큰을 중계하는 것을 허용하지 않습니다. Anthropic의
[Claude Code legal and compliance 페이지](https://code.claude.com/docs/en/legal-and-compliance)를 참고하세요.
구독 토큰을 프록시에 통과시키면 계정이 위험해지므로, 우리는 그런 기능을 만들지 않습니다.

**계획 중, 실험적, 아직 미출시:** **직접 설치한 수정되지 않은 공식 CLI**(예: `claude -p`)를 실행하는 *CLI Bridge*.
로그인은 벤더 자체 흐름으로 이뤄지며 9AIHub는 자격 증명을 보지 않습니다. 이 CLI들은 자체 도구와 프롬프트를 가진
에이전트이므로, 브리지는 완전한 에이전트 루프보다는 채팅, 계획, 리뷰 요청에 어울릴 것입니다. 옵트인, 로컬 전용이며
벤더별 약관 안내가 붙을 예정입니다.

<a id="roadmap"></a>

## 로드맵

**다음 단계**
- 벤더 공식 CLI를 위한 **CLI Bridge**(옵트인, 실험적)
- **빈 스트림 페일오버**와, 컨텍스트 초과 시 더 큰 컨텍스트 모델로 자동 재라우팅

범위 밖: 웹 스크래핑 방식의 "무료" 프로바이더, MITM 가로채기, 이미지/오디오 엔드포인트, 다중 사용자 서버 모드.

<a id="faq"></a>

## 자주 묻는 질문

### 9AIHub는 무료이고 오픈 소스인가요?

네. 코드는 MIT 라이선스로 GitHub에 있습니다. 9AIHub 자체는 무료입니다. 내 API 키로 쓴 만큼 프로바이더에
직접 지불하거나, 무료 티어(Cohere, NVIDIA NIM)와 Ollama 로컬 모델을 쓰면 됩니다.

### 내가 고른 프로바이더 말고 다른 곳으로 프롬프트가 가나요?

아니요. 중간에 9AIHub 서버는 없습니다. 라우터는 내 컴퓨터에서 `127.0.0.1`에 바인딩되어 돌아가고, 각 요청을
프로필이 고른 프로바이더로 곧장 보냅니다. 텔레메트리는 없고, 원장은 메타데이터만 저장하며 프롬프트나 응답은
저장하지 않습니다. 클라우드 프로바이더로 보낸 프롬프트는 프로바이더가 읽어야 하므로 당연히 컴퓨터 밖으로 나갑니다.
로컬에 두고 싶다면 Ollama로 라우팅하세요. [개인정보와 보안](#privacy--security)을 참고하세요.

### 어떤 도구가 동작하나요?

Claude Code, Codex CLI, OpenCode, Qwen Code, Factory Droid는 자동으로 연결됩니다. Cline, Roo Code,
Kilo Code, Continue, Zed, Crush, Goose, Aider는 9AIHub가 출력해 주는 몇 가지 수동 단계가 필요합니다.
OpenAI Chat Completions, OpenAI Responses API, Anthropic Messages를 말하는 다른 도구도 동작합니다.
Cursor는 자사 서버에서 사용자 정의 엔드포인트를 호출하므로 동작하지 않습니다. [지원 도구](#supported-tools)를 참고하세요.

### Claude나 ChatGPT 구독을 쓸 수 있나요?

지금은 안 됩니다. 9AIHub는 공식 API 키로 동작하며 구독 OAuth 토큰을 읽거나 저장하거나 프록시하지 않습니다.
직접 설치한 공식 CLI를 구동하는 *CLI Bridge*를 실험적 옵트인 기능으로 계획하고 있지만 아직 출시되지 않았습니다.
그때까지는 API 키, 무료 티어, 로컬 모델을 쓰세요. [구독과 서비스 약관](#subscriptions--terms-of-service)을 참고하세요.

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
