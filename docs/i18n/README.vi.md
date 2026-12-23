<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../../docs/images/brand/logo-b-lockup-dark-bg.png">
  <img alt="9AIHub" src="../../docs/images/brand/logo-b-lockup-light-bg.png" width="360">
</picture>

**Bộ định tuyến AI bạn thật sự có thể chạy ở công ty.**

**Viết bằng Rust 🦀.** Một endpoint cục bộ duy nhất cho Claude Code, Codex, Cline, OpenCode và nhiều công cụ khác.

Một file nhị phân native ~15 MB, an toàn bộ nhớ, chỉ khoảng 26 MB RAM khi rảnh. Không cần Node, không cần Docker.<br>
Fallback thông minh, nhiều key cho một nhà cung cấp, định tuyến giải thích được, và bớt token lãng phí cho output công cụ rườm rà.

[![CI](https://github.com/modoro-digital/9AiHub/actions/workflows/ci.yml/badge.svg)](https://github.com/modoro-digital/9AiHub/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/modoro-digital/9AiHub?include_prereleases&sort=semver)](https://github.com/modoro-digital/9AiHub/releases)
[![Downloads](https://img.shields.io/github/downloads/modoro-digital/9AiHub/total)](https://github.com/modoro-digital/9AiHub/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](../../LICENSE)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-dea584?logo=rust&logoColor=white)](https://www.rust-lang.org)
[![Platforms](https://img.shields.io/badge/platform-macOS%20%C2%B7%20Windows%20%C2%B7%20Linux-lightgrey)](https://github.com/modoro-digital/9AiHub/releases)
[![GitHub stars](https://img.shields.io/github/stars/modoro-digital/9AiHub?style=social)](https://github.com/modoro-digital/9AiHub/stargazers)

[Bắt đầu nhanh](#quick-start) · [Tính năng](#features) · [Công cụ hỗ trợ](#supported-tools) · [Nhà cung cấp](#providers) · [FAQ](#faq) · [Changelog](../../CHANGELOG.md)

[🇬🇧 English](../../README.md) · [🇨🇳 简体中文](README.zh-CN.md) · [🇯🇵 日本語](README.ja.md) · [🇰🇷 한국어](README.ko.md) · [🇪🇸 Español](README.es.md) · [🇧🇷 Português (Brasil)](README.pt-BR.md) · [🇷🇺 Русский](README.ru.md) · [🇩🇪 Deutsch](README.de.md) · [🇫🇷 Français](README.fr.md) · 🇻🇳 **Tiếng Việt** · [🇮🇩 Bahasa Indonesia](README.id.md)

> Bản dịch này mô tả bản tải v0.2.0. Tính năng mới trên `main` (118 nhà cung cấp, free tier, theo dõi quota, combo model, tài khoản và hub key, hub cho cả công ty trên VPS, CLI Bridge) xem ở [README tiếng Anh](../../README.md).

![Ứng dụng desktop 9AIHub: tổng quan](../../docs/images/overview.png)

</div>

> [!NOTE]
> Bản dịch này có thể chậm hơn README tiếng Anh, vốn là bản gốc chuẩn. Mọi cải thiện qua pull request đều được hoan nghênh.

> **Trạng thái: v0.2.** Router, CLI và ứng dụng desktop đã chạy trọn luồng với API key từ 22 nhà cung cấp
> và 13 công cụ lập trình. Đây là phần mềm còn sớm: sẽ có chỗ chưa mượt và cấu hình có thể thay đổi trước bản 1.0.
> Báo lỗi và góp ý xin gửi vào [Issues](https://github.com/modoro-digital/9AiHub/issues).

---

<a id="why-9aihub"></a>

## Vì sao cần 9AIHub

Bạn dùng Claude Code ở một terminal, OpenCode ở terminal khác, Cline trong editor. Công cụ nào cũng
đòi key riêng, base URL riêng, file cấu hình riêng. Một key dính rate limit là agent đứng hình.
Muốn biết tổng chi phí thì phải mở năm cái dashboard.

| Vấn đề | 9AIHub giải quyết thế nào |
|---|---|
| Mỗi công cụ phải cấu hình riêng | `9aihub connect claude-code` tự ghi cấu hình cho bạn, có sao lưu. `9aihub disconnect` trả lại như cũ. |
| Một lỗi 429 là agent dừng | **Profile** tự fallback qua các tier và nhà cung cấp trước khi byte đầu tiên tới công cụ của bạn. |
| "Sao nó lại chọn model *đó*?" | Mỗi request đều ghi lại **lý do** được định tuyến tới đâu: ứng viên nào bị bỏ qua và vì sao. |
| Nhiều key cho cùng một nhà cung cấp | Xoay vòng **nhiều tài khoản** với thời gian nghỉ riêng cho từng key. Key bị rate limit thì nghỉ, các key khác vẫn chạy. |
| Agent dán cả `git diff`, log test và log build khổng lồ vào context | **Squeeze** nén output công cụ rườm rà trước khi gửi đi. Không bao giờ đụng tới nội dung đọc file. |
| Không biết mình tiêu bao nhiêu | **Sổ cái tiết kiệm** theo dõi token, chi phí và phần Squeeze tiết kiệm được, theo từng request và từng ngày. |
| Chi phí vượt kiểm soát | **Ngân sách theo ngày** cho từng tier. Tier nào chạm trần thì định tuyến chuyển sang tier kế tiếp. |

Tốc độ proxy không phải điểm bán hàng. Độ trễ đến từ model chứ không phải router. Cái đáng giá là
cài đặt bằng một lệnh, định tuyến giải thích được và chi phí nhìn thấy được.

<a id="how-it-works"></a>

## Cách hoạt động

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

1. Công cụ của bạn gửi một request OpenAI Chat Completions, OpenAI Responses hoặc Anthropic Messages bình thường.
2. 9AIHub giải mã nó về một định dạng nội bộ chung, Squeeze các kết quả công cụ, rồi chọn danh sách
   ứng viên có thứ tự từ profile của bạn.
3. Nó dịch request sang wire format của nhà cung cấp (OpenAI, Anthropic hoặc Gemini), stream câu trả lời
   về theo đúng định dạng *của công cụ bạn dùng*, và ghi metadata vào một sổ cái SQLite cục bộ.

<a id="quick-start"></a>

## Bắt đầu nhanh

### 1. Cài đặt

```bash
# From source (Rust 1.85+; on Debian/Ubuntu first: sudo apt-get install pkg-config libdbus-1-dev)
cargo install --locked --git https://github.com/modoro-digital/9AiHub nineaihub
```

- **File nhị phân dựng sẵn** cho Linux (x86_64, aarch64), macOS (Intel, Apple Silicon) và Windows (x86_64)
  được đính kèm ở mỗi [GitHub Release](https://github.com/modoro-digital/9AiHub/releases), kèm checksum SHA-256.
- **Bộ cài ứng dụng desktop** (`.dmg`, `.msi`/`.exe`, `.AppImage`/`.deb`) nằm trên cùng trang release.
  Hiện chưa được ký số.
- **Homebrew** (macOS, Linux): `brew install modoro-digital/tap/9aihub` (CLI có sẵn dashboard; ứng dụng desktop chưa có cask vì chưa được ký số).

<a id="opening-the-unsigned-desktop-app"></a>

#### Mở ứng dụng desktop chưa ký số

Bản desktop chưa được ký mã (code-signed), nên hệ điều hành sẽ cảnh báo trong lần mở đầu tiên.
Nếu muốn chắc chắn file là của chúng tôi, hãy đối chiếu checksum SHA-256 trên trang release trước.

- **macOS:** mở file `.dmg`, kéo 9AIHub vào Applications rồi mở thử một lần, macOS sẽ chặn.
  Vào **System Settings → Privacy & Security**, kéo xuống, bấm **Open Anyway** rồi xác nhận.
  (Từ macOS 15 Sequoia, cách chuột phải → Open không còn dùng được cho ứng dụng chưa ký số.)
  Nếu macOS báo ứng dụng "is damaged", chạy `xattr -dr com.apple.quarantine /Applications/9AIHub.app` một lần.
- **Windows:** SmartScreen hiện "Windows protected your PC". Bấm **More info**, rồi **Run anyway**.
- **Linux:** `chmod +x 9AIHub_*.AppImage` rồi chạy, hoặc cài gói `.deb`.

Không muốn chạy ứng dụng chưa ký số? Hãy dùng CLI (`cargo install` ở trên) và mở dashboard
trong trình duyệt tại `http://127.0.0.1:31391/`.

### 2. Chạy, thêm key, kết nối công cụ

```bash
9aihub                                          # start the router on http://127.0.0.1:31391
echo "$ANTHROPIC_API_KEY" | 9aihub add-key anthropic   # key is read from stdin, stored in your OS keychain
9aihub connect claude-code                      # point Claude Code at 9AIHub (backup + reversible)
```

Khởi động lại `claude`, chạy `/status`, bạn sẽ thấy base URL của 9AIHub. Vậy là xong.
Thêm các key khác (`openai`, `gemini`, `openrouter`, `deepseek`) và profile mặc định `hub/balanced`
sẽ dùng chúng làm phương án dự phòng.

Hướng dẫn đầy đủ: [docs/getting-started.md](../../docs/getting-started.md).

<a id="cli-at-a-glance"></a>

### Tổng quan CLI

| Lệnh | Tác dụng |
|---|---|
| `9aihub` / `9aihub serve [--host H] [--port P]` | Chạy router (lệnh mặc định) |
| `9aihub connect <client>` | Cấu hình một client để dùng 9AIHub (client tự động), hoặc in ra từng bước thủ công |
| `9aihub disconnect <client>` | Chỉ gỡ những gì 9AIHub đã ghi và khôi phục giá trị bị ghi đè |
| `9aihub clients` | Liệt kê các client được hỗ trợ: đã phát hiện, đã kết nối, tự động hay thủ công |
| `9aihub status` | Cho biết router có đang chạy không, địa chỉ và số liệu hôm nay |
| `9aihub key [--show]` | In client key cục bộ `sk-hub-…` của bạn (bị che trừ khi có `--show`) |
| `9aihub add-key <provider> [--label L] [--base-url URL]` | Thêm tài khoản nhà cung cấp; key được đọc từ stdin (hoặc hỏi trực tiếp) |
| `9aihub providers` | Liệt kê nhà cung cấp và các tài khoản bạn đã cấu hình |
| `9aihub doctor [--network]` | Kiểm tra cấu hình, cổng, cơ sở dữ liệu, secret và thiết lập client; `--network` còn gửi một request thử nhỏ cho mỗi tài khoản |

<a id="features"></a>

## Tính năng

### Profile: chọn chiến lược, không phải chọn model

Gửi tên model `hub/<profile>` và 9AIHub sẽ duyệt lần lượt các tier của profile đó. Trong một tier,
các target được thử theo thứ tự, và các tài khoản của mỗi nhà cung cấp được xoay vòng round-robin. Gửi
tên cụ thể (`anthropic/claude-sonnet-5-5`, hoặc chỉ `claude-sonnet-5-5`) để bỏ qua profile.

**`hub/best`**: ưu tiên model mạnh nhất; chỉ fallback khi gặp lỗi.

| Tier | Target |
|---|---|
| frontier | Claude Fable 5.2, GPT-6.3 Astra, Gemini 4 Carbon (gọi trực tiếp, rồi qua OpenRouter) |
| strong | Claude Opus 5.5, Gemini 4 Argon, Claude Opus 5.5 qua OpenRouter |

**`hub/balanced`** (mặc định): model tầm trung mạnh, rồi tới nhà cung cấp giá rẻ, rồi tới model cục bộ.

| Tier | Target |
|---|---|
| primary | Claude Sonnet 5.5, GPT-6.2 Sol, Gemini Helium (gọi trực tiếp, rồi qua OpenRouter) |
| cheap | DeepSeek V4 Pro, DeepSeek V4.1 Flash (trực tiếp, rồi OpenRouter), Gemini 3.8 Flash, Claude Haiku 5.5, GPT-6 Luna, … |
| local | Ollama `qwen3-coder`, `qwen3.5` |

**`hub/cheap`**: ưu tiên model rẻ nhất mà vẫn đủ năng lực, rồi tới model cục bộ.

| Tier | Target |
|---|---|
| cheap | DeepSeek V4.1 Flash, Claude Haiku 5.5, GPT-6 Luna, Gemini 3.5 Flash-Lite, DeepSeek V4 Pro (trực tiếp và qua OpenRouter) |
| local | Ollama `qwen3-coder`, `qwen3.5` |

Profile chỉ là cấu hình thuần: sửa, thêm profile của riêng bạn, đặt ngân sách theo ngày cho từng tier.
Chi tiết: [docs/profiles-and-routing.md](../../docs/profiles-and-routing.md).

### Định tuyến giải thích được

Mỗi request trong log đều kèm lý do định tuyến, ví dụ:

```
model_map 'claude-*' → hub/balanced; balanced/cheap #2: deepseek/deepseek-flash via 'personal'
(skipped: anthropic key 'work' cooling down 42s for claude-sonnet-5-5, openai/gpt-6.2-sol: no enabled openai account, …)
```

Lỗi được phân loại trước khi quyết định xử lý. Lỗi xác thực và hết quota sẽ cho **riêng key đó** nghỉ;
rate limit thì lùi lại cho **key và model đó**; lỗi 5xx và timeout được nghỉ ngắn; request sai thì
được trả nguyên văn cho bạn và không bao giờ làm một key khỏe phải nghỉ. Fallback chỉ xảy ra trước
khi token đầu tiên được stream, nên bạn không bao giờ nhận nửa câu trả lời từ model này và nửa kia từ model khác.

### Squeeze: output công cụ gọn hơn, tín hiệu vẫn giữ nguyên

Agent lập trình hay dán nguyên output lệnh vào context: 300 dòng test pass, tiến trình `npm install`,
danh sách thư mục đệ quy, diff khổng lồ. Squeeze viết lại các kết quả công cụ đó trước khi gửi
lên nhà cung cấp: bỏ mã ANSI và các dòng vẽ lại tiến trình, giữ test lỗi và bỏ test pass, tóm tắt
danh sách file, gộp các dòng build lặp lại, và cắt output quá dài thành phần đầu + phần cuối.

Trên 10 fixture thực tế chúng tôi đã ghi lại (cargo/pytest/go test, cargo build, npm install, git
diff/status/log, `ls -R`, `rg`), Squeeze cắt tổng cộng **82,6%** văn bản kết quả công cụ (từ 64%
tới 99,6% mỗi fixture; `git diff` 32%). Các fixture này cố tình chọn loại nhiều nhiễu. Một phiên làm việc
thật còn có system prompt, code và nội dung đọc file mà Squeeze không bao giờ đụng tới, nên **mỗi phiên
sẽ giảm ít hơn nhiều: mục tiêu thiết kế là bớt khoảng 20 đến 40% token đầu vào với các phiên agent gọi công cụ nhiều.**
Chúng tôi chưa benchmark trọn phiên; hãy coi khoảng này là mục tiêu, không phải số đo.

Squeeze **không bao giờ** sửa các công cụ đọc file (`Read`, `read_file`, `view`, …) hay các lệnh kiểu
`cat`/`head`/`sed`, vì lệnh Edit tiếp theo của agent phải khớp chính xác từng byte. Lỗi ngắn
(dưới 4.000 ký tự) được giữ nguyên. Output không bao giờ bị làm dài thêm.
Chi tiết: [docs/squeeze.md](../../docs/squeeze.md).

### Sổ cái tiết kiệm

Mỗi request ghi lại token vào/ra, cache đọc/ghi, chi phí (theo bảng giá TOML của nhà cung cấp),
số token Squeeze tiết kiệm được và giá trị tiền tương ứng. Ứng dụng desktop hiển thị tổng cho
hôm nay, 7 ngày và 30 ngày.

### Xoay vòng nhiều tài khoản

Thêm nhiều key cho cùng một nhà cung cấp (`--label work`, `--label personal`). Router xoay vòng
giữa chúng và theo dõi tình trạng từng key: trạng thái nghỉ, lỗi gần nhất, độ trễ, số lần thành công và thất bại.

### Ngân sách

Đặt `daily_budget_usd` cho bất kỳ tier nào. Khi chi tiêu hôm nay của tier đó chạm trần, tier sẽ bị
bỏ qua (và lý do định tuyến ghi rõ điều này) cho tới ngày hôm sau.

### Ứng dụng desktop

Ứng dụng khay hệ thống Tauri 2 (React + TypeScript) chạy router ngay bên trong: tổng quan, luồng request
trực tiếp kèm lý do định tuyến, nhà cung cấp và key, profile, kết nối client bằng một cú nhấp, cài đặt,
và bảng lệnh ⌘K. Đóng cửa sổ thì router vẫn chạy dưới khay.

![Request trực tiếp](../../docs/images/live.png)

Chi tiết: [docs/desktop.md](../../docs/desktop.md).

### Dashboard web và chia sẻ chỉ-xem

`9aihub serve` cũng phục vụ dashboard tại `http://127.0.0.1:31391/`. `9aihub share` in ra một
**đường link chỉ-xem** cho điện thoại hoặc máy khác: luồng trực tiếp, mức sử dụng và tình trạng nhà cung cấp, nhưng
không có key, prompt hay cài đặt. Thêm `--tunnel cloudflare` hoặc `--tunnel tailscale` để truy cập từ
mạng khác (dùng công cụ bạn đã cài sẵn; không đóng gói kèm gì cả). Thu hồi bất cứ lúc nào bằng
`9aihub share --revoke`. Chi tiết: [docs/remote-dashboard.md](../../docs/remote-dashboard.md).

<a id="supported-tools"></a>

## Công cụ được hỗ trợ

| Client | Thiết lập | Cách làm |
|---|---|---|
| **Claude Code** | Tự động + ánh xạ model | Đặt `ANTHROPIC_BASE_URL` và `ANTHROPIC_AUTH_TOKEN` trong `~/.claude/settings.json`. Có thể ánh xạ các tier Opus / Sonnet / Haiku, subagent và model khởi động sang bất kỳ target nào của 9AIHub (`9aihub connect claude-code --map opus=hub/best --map haiku=hub/cheap`). |
| **OpenCode** | Tự động + ánh xạ model | Thêm provider `9aihub` (`@ai-sdk/openai-compatible`), `model` và tùy chọn `small_model` vào `~/.config/opencode/opencode.json`. |
| **Qwen Code** | Tự động + ánh xạ model | Thêm mục `modelProviders.openai`, chọn kiểu xác thực OpenAI và đặt `model.name` trong `~/.qwen/settings.json`. |
| **Factory Droid** | Tự động + ánh xạ model | Thêm tối đa ba mục `9AIHub · <model>` vào `customModels` trong `~/.factory/settings.json`. |
| **Cline**, **Roo Code**, **Kilo Code** | Thủ công | Provider OpenAI Compatible với base URL `http://127.0.0.1:31391/v1` và key `sk-hub-…` của bạn. Các extension này lưu cài đặt trong bộ nhớ của editor nên chúng tôi không ghi vào được. |
| **Continue** | Thủ công | Một model `provider: openai` có `apiBase` trong `~/.continue/config.yaml`. |
| **Zed** | Thủ công | `language_models.openai_compatible` trong cài đặt của Zed; key nhập ở Agent Panel. |
| **Crush**, **Goose**, **Aider** | Thủ công | Provider completions tùy chỉnh (`crushrc`), provider OpenAI với `OPENAI_HOST` (`goose configure`), hoặc `openai-api-base` + `openai/<model>` (aider). |
| **Codex CLI** | Tự động + ánh xạ model | Thêm provider `[model_providers.9aihub]` với `wire_api = "responses"` cùng `model_provider` và `model` vào `~/.codex/config.toml`. Codex nói chuyện với **Responses API** của OpenAI trên 9AIHub (`/v1/responses`), từ đó định tuyến tới bất kỳ nhà cung cấp nào. |
| **Cursor** | Không hỗ trợ | Cursor gọi endpoint tùy chỉnh từ máy chủ của chính họ, nên hub trên `127.0.0.1` không thể truy cập từ Cursor. Việc mở 9AIHub ra internet không được hỗ trợ và cũng không được khuyến nghị. |

`connect` sao lưu file gốc một lần (`<file>.9aihub.bak`), ghi theo kiểu nguyên tử, từ chối đụng vào
file nó không parse được, và ghi lại chính xác những gì đã thay đổi để `disconnect` chỉ khôi phục đúng phần đó.
Chi tiết và nguồn tham khảo cho từng client: [docs/clients.md](../../docs/clients.md).

Mọi công cụ khác nói được OpenAI Chat Completions, OpenAI Responses API (stateless) hoặc Anthropic
Messages cũng dùng được: trỏ nó tới
`http://127.0.0.1:31391/v1` (OpenAI) hoặc `http://127.0.0.1:31391` (Anthropic) với key `sk-hub-…` của bạn.

<a id="providers"></a>
<a id="supported-providers"></a>

## Nhà cung cấp được hỗ trợ

Sinh từ [`providers/*.toml`](../../providers/). Giá và danh sách model được kiểm tra ngày 2026-12-21.

| Nhà cung cấp | Id | Tier mặc định | Wire format | Số model | Ghi chú |
|---|---|---|---|---|---|
| Alibaba Cloud Model Studio (Qwen) | `dashscope` | cheap | `openai-chat` | 3 | Vùng quốc tế (Singapore); key gắn với vùng |
| Anthropic | `anthropic` | paid | `anthropic-messages` | 4 | |
| Cerebras | `cerebras` | cheap | `openai-chat` | 3 | Giới hạn context theo gói trả phí |
| Chutes | `chutes` | paid | `openai-chat` | 4 | Catalog mở |
| Cohere | `cohere` | free | `openai-chat` | 1 | OpenAI Compatibility API; Command A+ miễn phí tới khi chạm rate limit |
| DeepSeek | `deepseek` | cheap | `openai-chat` | 2 | |
| Fireworks AI | `fireworks` | paid | `openai-chat` | 4 | Catalog mở: mọi đường dẫn `accounts/<owner>/models/<model>` |
| Google Gemini | `gemini` | paid | `gemini` | 6 | |
| Groq | `groq` | cheap | `openai-chat` | 3 | |
| Hyperbolic | `hyperbolic` | paid | `openai-chat` | 5 | Catalog mở; tool calling chỉ được tài liệu hóa cho model GLM |
| MiniMax | `minimax` | cheap | `anthropic-messages` | 4 | Endpoint tương thích Anthropic |
| Mistral AI | `mistral` | paid | `openai-chat` | 4 | |
| Moonshot AI (Kimi) | `moonshot` | cheap | `anthropic-messages` | 3 | Endpoint tương thích Anthropic |
| Nebius Token Factory | `nebius` | paid | `openai-chat` | 8 | Catalog mở |
| NVIDIA NIM (API Catalog) | `nvidia` | free | `openai-chat` | 3 | Catalog mở; endpoint dùng thử miễn phí, không tính giá theo token |
| Ollama (local) | `ollama` | local | `openai-chat` | 4 | Catalog mở: mọi tag model đã pull; không cần key |
| OpenAI | `openai` | paid | `openai-chat` | 4 | |
| OpenRouter | `openrouter` | paid | `openai-chat` | 11 | Catalog mở: mọi slug `vendor/model` |
| SiliconFlow | `siliconflow` | paid | `openai-chat` | 4 | Catalog mở (trang quốc tế) |
| Together AI | `together` | paid | `openai-chat` | 6 | Catalog mở |
| xAI (Grok) | `xai` | paid | `openai-chat` | 3 | Giá tăng gấp đôi với prompt ≥200K token |
| Z.ai (GLM) | `zai` | cheap | `anthropic-messages` | 4 | Endpoint tương thích Anthropic |

Thêm một nhà cung cấp dùng wire format đã có chỉ cần một file TOML cộng một dòng Rust trong danh sách
built-in. Xem [docs/adding-a-provider.md](../../docs/adding-a-provider.md).

<a id="configuration"></a>

## Cấu hình

`config.toml` được tạo ở lần chạy đầu tiên, kèm một key cục bộ mới và các profile built-in.

| Hệ điều hành | Cấu hình (`config.toml`, `providers/`) | Dữ liệu (`9aihub.db`) |
|---|---|---|
| Linux | `~/.config/9aihub/` | `~/.local/share/9aihub/` |
| macOS | `~/Library/Application Support/9aihub/` | như bên trái |
| Windows | `%APPDATA%\9aihub\` | như bên trái |

| Biến môi trường | Tác dụng |
|---|---|
| `NINEAIHUB_HOME` | Đặt mọi thứ (cấu hình, provider, cơ sở dữ liệu, file secret) vào đúng một thư mục này |
| `NINEAIHUB_SECRETS=file` | Lưu API key trong file `secrets.json` quyền `0600` thay vì keychain của hệ điều hành (máy chủ headless, CI) |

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

Danh sách `profiles` sẽ thay thế các profile built-in, nên hãy giữ lại các mục `best`/`balanced`/`cheap`
đã được sinh ra nếu bạn vẫn muốn dùng chúng. Tham chiếu đầy đủ: [docs/configuration.md](../../docs/configuration.md).

<a id="privacy--security"></a>

## Quyền riêng tư & bảo mật

- **Chỉ chạy cục bộ.** Router bind vào `127.0.0.1` và chỉ trả lời các tên `Host` trỏ về chính
  máy này (chống tấn công DNS rebinding).
- **Hai loại secret.** Công cụ AI nhận proxy key (`sk-hub-…`), chỉ dùng được trên `/v1/*`. Admin
  API (`/api/*`: tài khoản, cài đặt, cấu hình client) cần một admin token riêng
  (`sk-hub-admin-…`) không bao giờ được ghi vào cấu hình công cụ, và chỉ trả lời request loopback
  không có header `Forwarded`/`X-Forwarded-For`, nên không thể truy cập qua tunnel. Một file cấu hình
  công cụ bị lộ không thể dùng để đọc hay chuyển hướng key nhà cung cấp của bạn.
- **Key gắn chặt với endpoint của nó.** Đổi base URL của một tài khoản sang host khác thì phải
  nhập lại API key.
- **Key nằm trong keychain của hệ điều hành** (macOS Keychain, Windows Credential Manager, Secret Service trên Linux).
  Nếu không có keychain, key được lưu vào file quyền `0600` và 9AIHub sẽ cảnh báo bạn. Backend được chọn ở
  lần dùng đầu tiên sẽ được ghi nhớ, nên key không "biến mất" khi tình trạng keychain thay đổi. Key không bao giờ
  đi vào SQLite hay log.
- **Log chỉ có metadata.** Sổ cái lưu model, token, chi phí, độ trễ, trạng thái và lý do định tuyến,
  không lưu prompt hay câu trả lời. Nội dung lỗi từ upstream bị cắt còn 300 ký tự và mọi thứ trông
  giống key đều bị che.
- **Chia sẻ chỉ-xem phải tự bật.** Viewer token (`sk-hub-view-…`) chỉ đọc được metadata đã che
  trên `/view/api/*`, bị giới hạn tần suất và được thu hồi bằng `9aihub share --revoke`.
- **Chat ở lại trên máy bạn.** Màn hình Chat của ứng dụng desktop chỉ giữ hội thoại trong IndexedDB
  cục bộ của ứng dụng. Chúng được gửi tới nhà cung cấp mà bạn đang chat cùng, không bao giờ được ghi vào log
  của hub hay chia sẻ qua link chỉ-xem. Xóa hội thoại là mất hẳn.
- **Không telemetry.** 9AIHub chỉ nói chuyện với các nhà cung cấp bạn cấu hình, ngoài ra không gì khác: không analytics,
  không báo cáo crash, không ping kiểm tra cập nhật.

Phát hiện lỗ hổng? Xem [SECURITY.md](../../SECURITY.md).

<a id="subscriptions--terms-of-service"></a>

## Gói thuê bao & Điều khoản dịch vụ

9AIHub **không bao giờ đọc, lưu hay proxy OAuth token của gói thuê bao** (Claude Pro/Max, ChatGPT Plus
và tương tự). Nó làm việc với **API key chính thức** của từng nhà cung cấp.

Gói thuê bao cá nhân được cấp phép cho ứng dụng của chính nhà cung cấp. Ví dụ, Anthropic không cho phép
công cụ bên thứ ba định tuyến request qua thông tin đăng nhập gói Free, Pro hay Max, hoặc làm trung gian cho
session token của Claude.ai. Xem trang
[Claude Code legal and compliance](https://code.claude.com/docs/en/legal-and-compliance) của Anthropic.
Cho token thuê bao đi qua proxy sẽ đặt tài khoản của bạn vào rủi ro, nên chúng tôi không làm tính năng đó.

**Đã lên kế hoạch, thử nghiệm, chưa phát hành:** một *CLI Bridge* chạy **CLI chính thức do bạn tự cài,
không chỉnh sửa** (ví dụ `claude -p`), đăng nhập bằng luồng của chính nhà cung cấp. 9AIHub không bao giờ
nhìn thấy thông tin đăng nhập. Vì các CLI này là agent có công cụ và prompt riêng, bridge sẽ hợp với
request chat, lập kế hoạch và review hơn là vòng lặp agent đầy đủ. Tính năng sẽ phải tự bật, chỉ chạy cục bộ,
và kèm ghi chú điều khoản dịch vụ cho từng nhà cung cấp.

<a id="roadmap"></a>

## Lộ trình

**Tiếp theo**
- **CLI Bridge** cho CLI chính thức của các nhà cung cấp (tự bật, thử nghiệm)
- **Failover khi stream rỗng** và tự định tuyến lại sang model có context lớn hơn khi tràn context

Ngoài phạm vi: nhà cung cấp "miễn phí" kiểu cào web, chặn bắt MITM, endpoint ảnh/âm thanh, chế độ máy chủ nhiều người dùng.

<a id="faq"></a>

## Câu hỏi thường gặp

### 9AIHub có miễn phí và mã nguồn mở không?

Có. Mã nguồn theo giấy phép MIT và nằm trên GitHub. Bản thân 9AIHub không tốn đồng nào: bạn trả tiền
trực tiếp cho nhà cung cấp theo mức dùng bằng API key của mình, hoặc dùng gói miễn phí (Cohere, NVIDIA NIM)
và model cục bộ qua Ollama.

### Nó có gửi prompt của tôi đi đâu khác ngoài nhà cung cấp tôi chọn không?

Không. Không có máy chủ 9AIHub nào đứng giữa. Router chạy trên máy bạn, bind vào `127.0.0.1`
và gửi thẳng từng request tới nhà cung cấp mà profile của bạn chọn. Không có telemetry, và sổ cái chỉ
lưu metadata, không bao giờ lưu prompt hay câu trả lời. Prompt gửi tới nhà cung cấp cloud thì đương nhiên
rời khỏi máy bạn, vì nhà cung cấp phải đọc nó. Muốn mọi thứ ở lại trên máy, hãy định tuyến sang Ollama.
Xem [Quyền riêng tư & bảo mật](#privacy--security).

### Những công cụ nào dùng được?

Claude Code, Codex CLI, OpenCode, Qwen Code và Factory Droid kết nối tự động. Cline, Roo Code,
Kilo Code, Continue, Zed, Crush, Goose và Aider cần vài bước thủ công mà 9AIHub in sẵn cho bạn.
Mọi công cụ khác nói được OpenAI Chat Completions, OpenAI Responses API hoặc Anthropic Messages cũng chạy.
Riêng Cursor thì không, vì nó gọi endpoint tùy chỉnh từ máy chủ của họ.
Xem [Công cụ được hỗ trợ](#supported-tools).

### Tôi có dùng được gói thuê bao Claude hay ChatGPT không?

Hiện tại thì không. 9AIHub làm việc với API key chính thức và không bao giờ đọc, lưu hay proxy OAuth token
của gói thuê bao. Một *CLI Bridge* điều khiển CLI chính thức do bạn tự cài đang được lên kế hoạch như một tính năng
thử nghiệm, tự bật, nhưng chưa phát hành. Trong lúc chờ, hãy dùng API key, gói miễn phí hoặc model cục bộ.
Xem [Gói thuê bao & Điều khoản dịch vụ](#subscriptions--terms-of-service).

### Sao lại là Rust?

Router đứng trước mọi request bạn gửi suốt cả ngày, nên nó cần nhỏ, ổn định và an toàn. Rust cho chúng tôi
một file nhị phân native ~15 MB, chỉ khoảng 26 MB RAM khi rảnh, không cần runtime Node hay Docker, và cấm
code `unsafe` trong mọi crate. Cùng phần lõi đó chạy bên trong ứng dụng desktop.

### Khác gì so với gọi thẳng nhà cung cấp?

Bạn có một endpoint và một key cục bộ cho mọi công cụ, thay vì mỗi công cụ một cấu hình cho từng nhà cung cấp.
Thêm vào đó: fallback qua các tier, nhà cung cấp và key trước khi byte đầu tiên được stream, Squeeze
để cắt bớt output công cụ rườm rà, sổ cái tiết kiệm với chi phí từng request, ngân sách theo ngày cho từng tier,
và lý do định tuyến cho mọi request.

### Có chạy hoàn toàn cục bộ được không?

Được. Ollama là nhà cung cấp built-in không cần key, và hai profile `hub/balanced` và `hub/cheap`
vốn đã kết thúc bằng tier `local`. Tạo một profile chỉ trỏ tới Ollama là không request nào rời khỏi máy bạn.

### Bản desktop đã được ký số chưa?

Chưa. Hệ điều hành sẽ cảnh báo ở lần mở đầu; hãy làm theo
[Mở ứng dụng desktop chưa ký số](#opening-the-unsigned-desktop-app), kiểm tra checksum SHA-256, hoặc dùng
CLI và dashboard trên trình duyệt thay thế.

<a id="contributing"></a>

## Đóng góp

Cách giúp nhanh nhất: **thêm một nhà cung cấp hoặc sửa giá model. Chỉ là một pull request TOML.**
Bắt đầu với [docs/adding-a-provider.md](../../docs/adding-a-provider.md) và [CONTRIBUTING.md](../../CONTRIBUTING.md).

Tài liệu (tiếng Anh): [Getting started](../../docs/getting-started.md) · [Configuration](../../docs/configuration.md) ·
[Profiles & routing](../../docs/profiles-and-routing.md) · [Squeeze](../../docs/squeeze.md) ·
[Clients](../../docs/clients.md) · [Desktop app](../../docs/desktop.md) · [Remote dashboard](../../docs/remote-dashboard.md) ·
[Architecture](../../docs/architecture.md) · [Admin API](../../docs/admin-api.md) · [Changelog](../../CHANGELOG.md)

<a id="license"></a>

## Giấy phép

[MIT](../../LICENSE). Xem [NOTICE](../../NOTICE) để biết giấy phép của bên thứ ba.
