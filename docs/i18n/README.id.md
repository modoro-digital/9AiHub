<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../../docs/images/brand/logo-b-lockup-dark-bg.png">
  <img alt="9AIHub" src="../../docs/images/brand/logo-b-lockup-light-bg.png" width="360">
</picture>

**Router AI yang benar-benar bisa Anda jalankan di kantor.**

**Dibangun dengan Rust 🦀.** Satu endpoint lokal untuk Claude Code, Codex, Cline, OpenCode, dan lainnya.

Satu binary native ~15 MB, aman memori, sekitar 26 MB RAM saat idle. Tanpa Node, tanpa Docker.<br>
Fallback cerdas, banyak key per penyedia, routing yang bisa dijelaskan, dan lebih sedikit token terbuang untuk output tool yang berisik.

[![CI](https://github.com/modoro-digital/9AiHub/actions/workflows/ci.yml/badge.svg)](https://github.com/modoro-digital/9AiHub/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/modoro-digital/9AiHub?include_prereleases&sort=semver)](https://github.com/modoro-digital/9AiHub/releases)
[![Downloads](https://img.shields.io/github/downloads/modoro-digital/9AiHub/total)](https://github.com/modoro-digital/9AiHub/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](../../LICENSE)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-dea584?logo=rust&logoColor=white)](https://www.rust-lang.org)
[![Platforms](https://img.shields.io/badge/platform-macOS%20%C2%B7%20Windows%20%C2%B7%20Linux-lightgrey)](https://github.com/modoro-digital/9AiHub/releases)
[![GitHub stars](https://img.shields.io/github/stars/modoro-digital/9AiHub?style=social)](https://github.com/modoro-digital/9AiHub/stargazers)

[Mulai cepat](#quick-start) · [Fitur](#features) · [Tool yang didukung](#supported-tools) · [Penyedia](#providers) · [FAQ](#faq) · [Changelog](../../CHANGELOG.md)

[🇬🇧 English](../../README.md) · [🇨🇳 简体中文](README.zh-CN.md) · [🇯🇵 日本語](README.ja.md) · [🇰🇷 한국어](README.ko.md) · [🇪🇸 Español](README.es.md) · [🇧🇷 Português (Brasil)](README.pt-BR.md) · [🇷🇺 Русский](README.ru.md) · [🇩🇪 Deutsch](README.de.md) · [🇫🇷 Français](README.fr.md) · [🇻🇳 Tiếng Việt](README.vi.md) · 🇮🇩 **Bahasa Indonesia**

> Terjemahan ini mencakup unduhan v0.2.0. Fitur baru di `main` (118 penyedia, free tier, pelacakan kuota, model combo, akun dan kunci hub, hub tim di VPS, CLI Bridge) ada di [README bahasa Inggris](../../README.md).

![Aplikasi desktop 9AIHub: ringkasan](../../docs/images/overview.png)

</div>

> [!NOTE]
> Terjemahan ini mungkin tertinggal dari README berbahasa Inggris, yang menjadi sumber acuan utama. Perbaikan melalui pull request sangat kami sambut.

> **Status: v0.2.** Router, CLI, dan aplikasi desktop berjalan dari ujung ke ujung dengan API key dari 22 penyedia
> dan 13 tool coding. Ini masih perangkat lunak tahap awal: harap maklum jika ada yang belum mulus dan konfigurasi bisa berubah sebelum 1.0.
> Laporan bug dan ide silakan kirim ke [Issues](https://github.com/modoro-digital/9AiHub/issues).

---

<a id="why-9aihub"></a>

## Mengapa 9AIHub

Anda memakai Claude Code di satu terminal, OpenCode di terminal lain, dan Cline di editor. Masing-masing minta key sendiri,
base URL sendiri, file konfigurasi sendiri. Begitu satu key kena rate limit, agent Anda macet.
Kalau ingin tahu total biayanya, Anda harus membuka lima dashboard.

| Masalahnya | Yang dilakukan 9AIHub |
|---|---|
| Setiap tool perlu disetel terpisah | `9aihub connect claude-code` menuliskan konfigurasinya untuk Anda, lengkap dengan cadangan. `9aihub disconnect` mengembalikannya. |
| Satu 429 dan agent berhenti | **Profil** melakukan fallback lintas tier dan penyedia sebelum byte pertama sampai ke tool Anda. |
| "Kenapa pakai model *itu*?" | Setiap request mencatat **alasan** request itu di-routing ke sana: kandidat mana yang dilewati dan kenapa. |
| Beberapa key untuk satu penyedia | Round-robin **multi-akun** dengan cooldown per key. Key yang kena rate limit beristirahat; yang lain tetap bekerja. |
| Agent menempelkan `git diff`, log test, dan log build raksasa ke konteks | **Squeeze** memadatkan output tool yang berisik sebelum dikirim. Hasil baca file tidak pernah disentuh. |
| Tidak tahu berapa yang Anda habiskan | **Buku besar penghematan** mencatat token, biaya, dan hasil penghematan Squeeze, per request dan per hari. |
| Pengeluaran tak terkendali | **Anggaran harian** per tier. Saat sebuah tier mencapai batas, routing pindah ke tier berikutnya. |

Kecepatan proxy bukan nilai jualnya. Latensi Anda datang dari model, bukan dari router. Intinya adalah
penyiapan dengan satu perintah, routing yang bisa dijelaskan, dan biaya yang terlihat.

<a id="how-it-works"></a>

## Cara kerjanya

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

1. Tool Anda mengirim request OpenAI Chat Completions, OpenAI Responses, atau Anthropic Messages biasa.
2. 9AIHub men-decode-nya ke satu format internal, menjalankan Squeeze pada hasil tool, lalu memilih daftar kandidat
   berurutan dari profil Anda.
3. Request diterjemahkan ke wire format penyedia (OpenAI, Anthropic, atau Gemini), jawabannya di-stream balik dalam
   format *tool Anda*, dan metadatanya dicatat ke buku besar SQLite lokal.

<a id="quick-start"></a>

## Mulai cepat

### 1. Instalasi

```bash
# From source (Rust 1.85+; on Debian/Ubuntu first: sudo apt-get install pkg-config libdbus-1-dev)
cargo install --locked --git https://github.com/modoro-digital/9AiHub nineaihub
```

- **Binary siap pakai** untuk Linux (x86_64, aarch64), macOS (Intel, Apple Silicon), dan Windows (x86_64)
  dilampirkan di setiap [GitHub Release](https://github.com/modoro-digital/9AiHub/releases), beserta checksum SHA-256.
- Installer **aplikasi desktop** (`.dmg`, `.msi`/`.exe`, `.AppImage`/`.deb`) ada di halaman rilis yang sama.
  Untuk saat ini belum ditandatangani.
- **Homebrew** (macOS, Linux): `brew install modoro-digital/tap/9aihub` (CLI dengan dasbor bawaan; aplikasi desktop belum punya cask karena belum ditandatangani).

<a id="opening-the-unsigned-desktop-app"></a>

#### Membuka aplikasi desktop yang belum ditandatangani

Build desktop belum memiliki code signing, jadi OS Anda akan memberi peringatan saat pertama kali dibuka.
Jika ingin memastikan file itu memang dari kami, cocokkan dulu checksum SHA-256 dari halaman rilis.

- **macOS:** buka `.dmg`, seret 9AIHub ke Applications, lalu buka sekali; macOS akan memblokirnya.
  Buka **System Settings → Privacy & Security**, gulir ke bawah, klik **Open Anyway**, lalu konfirmasi.
  (Sejak macOS 15 Sequoia, klik kanan → Open tidak lagi berlaku untuk aplikasi yang belum ditandatangani.)
  Jika macOS bilang aplikasi "rusak" (damaged), jalankan `xattr -dr com.apple.quarantine /Applications/9AIHub.app` sekali.
- **Windows:** SmartScreen menampilkan "Windows protected your PC". Klik **More info**, lalu **Run anyway**.
- **Linux:** `chmod +x 9AIHub_*.AppImage` lalu jalankan, atau instal `.deb`.

Tidak mau menjalankan aplikasi yang belum ditandatangani? Pakai CLI (`cargo install` di atas) dan buka dashboard
di browser pada `http://127.0.0.1:31391/`.

### 2. Jalankan, tambahkan key, hubungkan tool Anda

```bash
9aihub                                          # start the router on http://127.0.0.1:31391
echo "$ANTHROPIC_API_KEY" | 9aihub add-key anthropic   # key is read from stdin, stored in your OS keychain
9aihub connect claude-code                      # point Claude Code at 9AIHub (backup + reversible)
```

Restart `claude`, jalankan `/status`, dan Anda seharusnya melihat base URL 9AIHub. Selesai.
Tambahkan key lain (`openai`, `gemini`, `openrouter`, `deepseek`) dan profil default `hub/balanced`
akan mulai memakainya sebagai fallback.

Panduan lengkap: [docs/getting-started.md](../../docs/getting-started.md).

<a id="cli-at-a-glance"></a>

### Sekilas tentang CLI

| Perintah | Fungsinya |
|---|---|
| `9aihub` / `9aihub serve [--host H] [--port P]` | Menjalankan router (perintah default) |
| `9aihub connect <client>` | Mengonfigurasi client agar memakai 9AIHub (client otomatis), atau mencetak langkah manual yang persis |
| `9aihub disconnect <client>` | Hanya menghapus yang ditulis 9AIHub dan memulihkan nilai yang tertimpa |
| `9aihub clients` | Menampilkan client yang didukung: terdeteksi, terhubung, otomatis atau manual |
| `9aihub status` | Menunjukkan apakah router berjalan, alamatnya, dan angka hari ini |
| `9aihub key [--show]` | Mencetak client key lokal `sk-hub-…` Anda (disamarkan kecuali dengan `--show`) |
| `9aihub add-key <provider> [--label L] [--base-url URL]` | Menambah akun penyedia; key dibaca dari stdin (atau ditanyakan) |
| `9aihub providers` | Menampilkan penyedia dan akun yang sudah Anda konfigurasi |
| `9aihub doctor [--network]` | Memeriksa konfigurasi, port, database, secret, dan penyiapan client; `--network` juga mengirim request uji kecil per akun |

<a id="features"></a>

## Fitur

### Profil: pilih strategi, bukan model

Kirim nama model `hub/<profile>` dan 9AIHub akan menelusuri tier profil itu secara berurutan. Di dalam satu tier,
target dicoba berurutan, dan akun setiap penyedia dirotasi secara round-robin. Kirim nama yang spesifik
(`anthropic/claude-sonnet-5-5`, atau cukup `claude-sonnet-5-5`) untuk melewati profil.

**`hub/best`**: model terkuat lebih dulu; fallback hanya saat gagal.

| Tier | Target |
|---|---|
| frontier | Claude Fable 5.2, GPT-6.3 Astra, Gemini 4 Carbon (langsung, lalu lewat OpenRouter) |
| strong | Claude Opus 5.5, Gemini 4 Argon, Claude Opus 5.5 lewat OpenRouter |

**`hub/balanced`** (default): model menengah yang kuat, lalu penyedia murah, lalu lokal.

| Tier | Target |
|---|---|
| primary | Claude Sonnet 5.5, GPT-6.2 Sol, Gemini Helium (langsung, lalu lewat OpenRouter) |
| cheap | DeepSeek V4 Pro, DeepSeek V4.1 Flash (langsung, lalu OpenRouter), Gemini 3.8 Flash, Claude Haiku 5.5, GPT-6 Luna, … |
| local | Ollama `qwen3-coder`, `qwen3.5` |

**`hub/cheap`**: model termurah yang masih mumpuni lebih dulu, lalu lokal.

| Tier | Target |
|---|---|
| cheap | DeepSeek V4.1 Flash, Claude Haiku 5.5, GPT-6 Luna, Gemini 3.5 Flash-Lite, DeepSeek V4 Pro (langsung dan lewat OpenRouter) |
| local | Ollama `qwen3-coder`, `qwen3.5` |

Profil hanyalah konfigurasi biasa: ubah, tambahkan profil Anda sendiri, tetapkan anggaran harian per tier.
Detail: [docs/profiles-and-routing.md](../../docs/profiles-and-routing.md).

### Routing yang bisa dijelaskan

Setiap request di log membawa alasan routing, misalnya:

```
model_map 'claude-*' → hub/balanced; balanced/cheap #2: deepseek/deepseek-flash via 'personal'
(skipped: anthropic key 'work' cooling down 42s for claude-sonnet-5-5, openai/gpt-6.2-sol: no enabled openai account, …)
```

Error diklasifikasikan dulu sebelum diputuskan tindakannya. Kegagalan autentikasi dan kuota membuat **key itu** cooldown;
rate limit memicu backoff untuk **key dan model itu**; 5xx dan timeout mendapat cooldown singkat; request yang salah
dikembalikan apa adanya kepada Anda dan tidak pernah membuat key yang sehat cooldown. Fallback hanya terjadi sebelum token pertama
di-stream, jadi Anda tidak akan pernah menerima setengah jawaban dari satu model dan setengahnya lagi dari model lain.

### Squeeze: output tool lebih kecil, sinyal tetap sama

Agent coding menempelkan output perintah mentah ke konteks: 300 baris test yang lolos, progres `npm install`,
daftar direktori rekursif, diff raksasa. Squeeze menulis ulang hasil tool itu sebelum dikirim ke penyedia:
membuang ANSI dan gambar ulang progres, menyimpan test yang gagal dan membuang yang lolos, meringkas
daftar file, menghapus baris build yang berulang, dan memotong output yang terlalu panjang menjadi bagian awal + akhir.

Pada 10 fixture dunia nyata yang kami rekam (cargo/pytest/go test, cargo build, npm install, git
diff/status/log, `ls -R`, `rg`), Squeeze memangkas teks hasil tool sebesar **82,6%** secara total (dari 64%
hingga 99,6% per fixture; `git diff` 32%). Fixture itu sengaja dipilih yang berisik. Sesi nyata juga
berisi system prompt, kode, dan hasil baca file yang tidak pernah disentuh Squeeze, jadi **per sesi penghematannya
jauh lebih kecil: target desainnya kira-kira 20 sampai 40% lebih sedikit token input pada sesi agent yang banyak memakai tool.**
Kami belum mem-benchmark sesi utuh; anggap rentang itu sebagai target, bukan hasil pengukuran.

Squeeze **tidak pernah** mengubah tool pembaca file (`Read`, `read_file`, `view`, …) atau perintah sejenis
`cat`/`head`/`sed`, karena panggilan Edit berikutnya dari agent Anda harus cocok persis dengan byte tersebut. Error pendek
(di bawah 4.000 karakter) diteruskan tanpa diubah. Output tidak pernah dibuat lebih panjang.
Detail: [docs/squeeze.md](../../docs/squeeze.md).

### Buku besar penghematan

Setiap request mencatat token masuk/keluar, baca/tulis cache, biaya (dari harga TOML penyedia),
token yang dihemat Squeeze, dan nilai dolar dari penghematan itu. Aplikasi desktop menampilkan total untuk
hari ini, 7 hari, dan 30 hari.

### Round-robin multi-akun

Tambahkan beberapa key untuk penyedia yang sama (`--label work`, `--label personal`). Router bergiliran
memakainya dan melacak kondisi tiap key: status cooldown, error terakhir, latensi, jumlah sukses dan gagal.

### Anggaran

Setel `daily_budget_usd` pada tier mana pun. Begitu pengeluaran hari ini di tier itu mencapai batas, tier tersebut
dilewati (dan alasan routing menyebutkannya) sampai hari berikutnya.

### Aplikasi desktop

Aplikasi tray Tauri 2 (React + TypeScript) dengan router berjalan di dalam prosesnya: ringkasan, aliran request
langsung beserta alasan routing, penyedia dan key, profil, hubungkan client sekali klik, pengaturan,
dan command palette ⌘K. Menutup jendela tidak menghentikan router; ia tetap berjalan di tray.

![Request langsung](../../docs/images/live.png)

Detail: [docs/desktop.md](../../docs/desktop.md).

### Dashboard web dan berbagi hanya-baca

`9aihub serve` juga menyajikan dashboard di `http://127.0.0.1:31391/`. `9aihub share` mencetak
**tautan hanya-baca** untuk ponsel atau komputer lain: alur langsung, pemakaian, dan kesehatan penyedia, tetapi tanpa
key, prompt, atau pengaturan. Tambahkan `--tunnel cloudflare` atau `--tunnel tailscale` untuk mengaksesnya dari
jaringan lain (memakai tool yang sudah Anda instal; tidak ada yang dibundel). Cabut kapan saja dengan
`9aihub share --revoke`. Detail: [docs/remote-dashboard.md](../../docs/remote-dashboard.md).

<a id="supported-tools"></a>

## Tool yang didukung

| Client | Penyiapan | Caranya |
|---|---|---|
| **Claude Code** | Otomatis + pemetaan model | Menyetel `ANTHROPIC_BASE_URL` dan `ANTHROPIC_AUTH_TOKEN` di `~/.claude/settings.json`. Opsional memetakan tier Opus / Sonnet / Haiku, subagent, dan model awal ke target 9AIHub mana pun (`9aihub connect claude-code --map opus=hub/best --map haiku=hub/cheap`). |
| **OpenCode** | Otomatis + pemetaan model | Menambahkan provider `9aihub` (`@ai-sdk/openai-compatible`), `model`, dan opsional `small_model` ke `~/.config/opencode/opencode.json`. |
| **Qwen Code** | Otomatis + pemetaan model | Menambahkan entri `modelProviders.openai`, memilih tipe autentikasi OpenAI, dan menyetel `model.name` di `~/.qwen/settings.json`. |
| **Factory Droid** | Otomatis + pemetaan model | Menambahkan hingga tiga entri `9AIHub · <model>` ke `customModels` di `~/.factory/settings.json`. |
| **Cline**, **Roo Code**, **Kilo Code** | Manual | Provider OpenAI Compatible dengan base URL `http://127.0.0.1:31391/v1` dan key `sk-hub-…` Anda. Ekstensi-ekstensi ini menyimpan pengaturan di penyimpanan editor, jadi kami tidak bisa menuliskannya. |
| **Continue** | Manual | Model `provider: openai` dengan `apiBase` di `~/.continue/config.yaml`. |
| **Zed** | Manual | `language_models.openai_compatible` di pengaturan Zed; key diisi di Agent Panel. |
| **Crush**, **Goose**, **Aider** | Manual | Provider completions kustom (`crushrc`), provider OpenAI dengan `OPENAI_HOST` (`goose configure`), atau `openai-api-base` + `openai/<model>` (aider). |
| **Codex CLI** | Otomatis + pemetaan model | Menambahkan provider `[model_providers.9aihub]` dengan `wire_api = "responses"` serta `model_provider` dan `model` ke `~/.codex/config.toml`. Codex berbicara dengan OpenAI **Responses API** milik 9AIHub (`/v1/responses`), yang me-routing ke penyedia mana pun. |
| **Cursor** | Tidak didukung | Cursor memanggil endpoint kustom dari server miliknya sendiri, jadi hub di `127.0.0.1` tidak bisa dijangkau Cursor. Membuka 9AIHub ke internet tidak didukung dan tidak disarankan. |

`connect` mencadangkan file asli sekali (`<file>.9aihub.bak`), menulis secara atomik, menolak menyentuh
file yang tidak bisa di-parse, dan mencatat persis apa yang diubah agar `disconnect` hanya memulihkan bagian itu.
Detail dan sumber per client: [docs/clients.md](../../docs/clients.md).

Tool lain apa pun yang berbicara OpenAI Chat Completions, OpenAI Responses API (stateless), atau Anthropic
Messages juga bisa dipakai: arahkan ke
`http://127.0.0.1:31391/v1` (OpenAI) atau `http://127.0.0.1:31391` (Anthropic) dengan key `sk-hub-…` Anda.

<a id="providers"></a>
<a id="supported-providers"></a>

## Penyedia yang didukung

Dihasilkan dari [`providers/*.toml`](../../providers/). Harga dan daftar model diverifikasi pada 2026-12-21.

| Penyedia | Id | Tier default | Wire format | Jumlah model | Catatan |
|---|---|---|---|---|---|
| Alibaba Cloud Model Studio (Qwen) | `dashscope` | cheap | `openai-chat` | 3 | Region internasional (Singapura); key terikat ke region |
| Anthropic | `anthropic` | paid | `anthropic-messages` | 4 | |
| Cerebras | `cerebras` | cheap | `openai-chat` | 3 | Batas konteks paket berbayar |
| Chutes | `chutes` | paid | `openai-chat` | 4 | Katalog terbuka |
| Cohere | `cohere` | free | `openai-chat` | 1 | OpenAI Compatibility API; Command A+ gratis hingga batas rate limit |
| DeepSeek | `deepseek` | cheap | `openai-chat` | 2 | |
| Fireworks AI | `fireworks` | paid | `openai-chat` | 4 | Katalog terbuka: path `accounts/<owner>/models/<model>` apa pun |
| Google Gemini | `gemini` | paid | `gemini` | 6 | |
| Groq | `groq` | cheap | `openai-chat` | 3 | |
| Hyperbolic | `hyperbolic` | paid | `openai-chat` | 5 | Katalog terbuka; tool calling hanya didokumentasikan untuk model GLM |
| MiniMax | `minimax` | cheap | `anthropic-messages` | 4 | Endpoint kompatibel Anthropic |
| Mistral AI | `mistral` | paid | `openai-chat` | 4 | |
| Moonshot AI (Kimi) | `moonshot` | cheap | `anthropic-messages` | 3 | Endpoint kompatibel Anthropic |
| Nebius Token Factory | `nebius` | paid | `openai-chat` | 8 | Katalog terbuka |
| NVIDIA NIM (API Catalog) | `nvidia` | free | `openai-chat` | 3 | Katalog terbuka; endpoint uji coba gratis, tanpa harga per token |
| Ollama (local) | `ollama` | local | `openai-chat` | 4 | Katalog terbuka: tag model apa pun yang sudah di-pull; tanpa key |
| OpenAI | `openai` | paid | `openai-chat` | 4 | |
| OpenRouter | `openrouter` | paid | `openai-chat` | 11 | Katalog terbuka: slug `vendor/model` apa pun |
| SiliconFlow | `siliconflow` | paid | `openai-chat` | 4 | Katalog terbuka (situs internasional) |
| Together AI | `together` | paid | `openai-chat` | 6 | Katalog terbuka |
| xAI (Grok) | `xai` | paid | `openai-chat` | 3 | Harga dua kali lipat untuk prompt ≥200K token |
| Z.ai (GLM) | `zai` | cheap | `anthropic-messages` | 4 | Endpoint kompatibel Anthropic |

Menambahkan penyedia yang memakai wire format yang sudah ada cukup dengan satu file TOML ditambah satu baris Rust di
daftar bawaan. Lihat [docs/adding-a-provider.md](../../docs/adding-a-provider.md).

<a id="configuration"></a>

## Konfigurasi

`config.toml` dibuat saat pertama kali dijalankan, berisi key lokal baru dan profil bawaan.

| OS | Konfigurasi (`config.toml`, `providers/`) | Data (`9aihub.db`) |
|---|---|---|
| Linux | `~/.config/9aihub/` | `~/.local/share/9aihub/` |
| macOS | `~/Library/Application Support/9aihub/` | sama |
| Windows | `%APPDATA%\9aihub\` | sama |

| Variabel | Efek |
|---|---|
| `NINEAIHUB_HOME` | Menaruh semuanya (konfigurasi, penyedia, database, file secret) di satu direktori ini |
| `NINEAIHUB_SECRETS=file` | Menyimpan API key di `secrets.json` dengan izin `0600`, bukan di keychain OS (server headless, CI) |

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

Daftar `profiles` menggantikan profil bawaan, jadi pertahankan entri `best`/`balanced`/`cheap` yang dihasilkan
jika Anda masih ingin memakainya. Referensi lengkap: [docs/configuration.md](../../docs/configuration.md).

<a id="privacy--security"></a>

## Privasi & keamanan

- **Hanya lokal.** Router bind ke `127.0.0.1` dan hanya menjawab nama `Host` yang mengarah ke
  mesin ini (pertahanan terhadap DNS rebinding).
- **Dua secret.** Tool AI mendapat proxy key (`sk-hub-…`), yang hanya berlaku di `/v1/*`. Admin
  API (`/api/*`: akun, pengaturan, konfigurasi client) butuh admin token terpisah
  (`sk-hub-admin-…`) yang tidak pernah ditulis ke konfigurasi tool, dan hanya menjawab request loopback
  tanpa header `Forwarded`/`X-Forwarded-For`, sehingga tidak bisa dijangkau lewat tunnel. Konfigurasi tool
  yang bocor tidak bisa dipakai untuk membaca atau mengalihkan key penyedia Anda.
- **Key terikat ke endpoint-nya.** Mengganti base URL sebuah akun ke host lain mengharuskan
  Anda memasukkan ulang API key-nya.
- **Key disimpan di keychain OS** (macOS Keychain, Windows Credential Manager, Secret Service di Linux).
  Jika keychain tidak tersedia, key disimpan ke file `0600` dan 9AIHub memperingatkan Anda. Backend yang dipilih pada
  pemakaian pertama diingat, jadi key tidak "hilang" saat ketersediaan keychain berubah. Key tidak pernah
  masuk ke SQLite atau log.
- **Log hanya berisi metadata.** Buku besar menyimpan model, token, biaya, latensi, status, dan alasan routing,
  bukan prompt atau jawaban Anda. Teks error dari penyedia dipotong menjadi 300 karakter dan apa pun yang
  tampak seperti key akan disamarkan.
- **Berbagi hanya-baca harus diaktifkan sendiri.** Viewer token (`sk-hub-view-…`) hanya membaca metadata yang sudah disamarkan
  di `/view/api/*`, dibatasi rate-nya, dan dicabut dengan `9aihub share --revoke`.
- **Chat tetap di mesin Anda.** Layar Chat di aplikasi desktop menyimpan percakapan hanya di IndexedDB
  lokal aplikasi. Percakapan dikirim ke penyedia yang Anda ajak chat dan tidak pernah ditulis ke log hub
  atau dibagikan lewat tautan viewer. Hapus percakapan dan ia benar-benar hilang.
- **Tanpa telemetri.** 9AIHub hanya berbicara dengan penyedia yang Anda konfigurasi, tidak dengan yang lain: tanpa analitik,
  tanpa laporan crash, tanpa ping pembaruan.

Menemukan celah keamanan? Lihat [SECURITY.md](../../SECURITY.md).

<a id="subscriptions--terms-of-service"></a>

## Langganan & Ketentuan Layanan

9AIHub **tidak pernah membaca, menyimpan, atau mem-proxy token OAuth langganan** (Claude Pro/Max, ChatGPT Plus,
dan sejenisnya). 9AIHub bekerja dengan **API key resmi** dari setiap penyedia.

Langganan konsumen dilisensikan untuk aplikasi milik vendor itu sendiri. Anthropic, misalnya, tidak mengizinkan
tool pihak ketiga me-routing request lewat kredensial paket Free, Pro, atau Max, atau menjadi perantara
token sesi Claude.ai. Lihat
[halaman Claude Code legal and compliance](https://code.claude.com/docs/en/legal-and-compliance) milik Anthropic.
Melewatkan token langganan Anda lewat proxy akan membahayakan akun Anda, jadi kami tidak membangunnya.

**Direncanakan, eksperimental, belum dirilis:** sebuah *CLI Bridge* yang menjalankan **CLI resmi milik Anda sendiri yang
terinstal dan tidak dimodifikasi** (misalnya `claude -p`), yang login lewat alur vendor itu sendiri. 9AIHub tidak pernah
melihat kredensialnya. Karena CLI ini adalah agent dengan tool dan prompt sendiri, bridge ini lebih cocok untuk
request chat, perencanaan, dan review daripada loop agent penuh. Fitur ini harus diaktifkan sendiri, hanya lokal,
dan disertai catatan Ketentuan Layanan per vendor.

<a id="roadmap"></a>

## Peta jalan

**Berikutnya**
- **CLI Bridge** untuk CLI resmi vendor (diaktifkan sendiri, eksperimental)
- **Failover saat stream kosong** dan routing ulang otomatis ke model berkonteks lebih besar saat konteks meluap

Di luar cakupan: penyedia "gratis" hasil scraping web, intersepsi MITM, endpoint gambar/audio, mode server multi-pengguna.

<a id="faq"></a>

## Pertanyaan umum

### Apakah 9AIHub gratis dan open source?

Ya. Kodenya berlisensi MIT dan ada di GitHub. 9AIHub sendiri tidak berbayar: Anda membayar penyedia
langsung sesuai pemakaian dengan API key Anda sendiri, atau memakai paket gratis (Cohere, NVIDIA NIM) dan model
lokal lewat Ollama.

### Apakah prompt saya dikirim ke tempat lain selain penyedia yang saya pilih?

Tidak. Tidak ada server 9AIHub di tengah. Router berjalan di mesin Anda, bind ke `127.0.0.1`,
dan mengirim setiap request langsung ke penyedia yang dipilih profil Anda. Tidak ada telemetri, dan
buku besar hanya menyimpan metadata, tidak pernah prompt atau jawaban. Prompt yang dikirim ke penyedia cloud tentu
keluar dari mesin Anda, karena penyedia itu harus membacanya. Routing ke Ollama jika Anda ingin semuanya tetap lokal.
Lihat [Privasi & keamanan](#privacy--security).

### Tool apa saja yang bisa dipakai?

Claude Code, Codex CLI, OpenCode, Qwen Code, dan Factory Droid terhubung otomatis. Cline, Roo
Code, Kilo Code, Continue, Zed, Crush, Goose, dan Aider butuh beberapa langkah manual yang dicetakkan
9AIHub untuk Anda. Tool lain apa pun yang berbicara OpenAI Chat Completions, OpenAI Responses API, atau Anthropic
Messages juga bisa. Cursor tidak, karena ia memanggil endpoint kustom dari servernya sendiri.
Lihat [Tool yang didukung](#supported-tools).

### Bisakah saya memakai langganan Claude atau ChatGPT saya?

Saat ini belum. 9AIHub bekerja dengan API key resmi dan tidak pernah membaca, menyimpan, atau mem-proxy token OAuth
langganan. *CLI Bridge* yang menjalankan CLI resmi yang Anda instal sendiri sedang direncanakan sebagai fitur
eksperimental yang diaktifkan sendiri, tetapi belum dirilis. Sampai saat itu, pakai API key, paket gratis, atau model
lokal. Lihat [Langganan & Ketentuan Layanan](#subscriptions--terms-of-service).

### Kenapa Rust?

Router berdiri di depan setiap request Anda sepanjang hari, jadi ia harus kecil, bisa diprediksi, dan
aman. Rust memberi kami satu binary native ~15 MB yang memakai sekitar 26 MB RAM saat idle, tidak butuh
runtime Node atau Docker, dan melarang kode `unsafe` di setiap crate. Inti yang sama berjalan di dalam aplikasi desktop.

### Apa bedanya dengan memanggil penyedia secara langsung?

Anda punya satu endpoint dan satu key lokal untuk semua tool, alih-alih konfigurasi per tool dan per penyedia.
Ditambah lagi: fallback lintas tier, penyedia, dan key sebelum byte pertama di-stream, Squeeze
untuk memangkas output tool yang berisik, buku besar penghematan dengan biaya per request, anggaran harian per tier, dan
alasan routing untuk setiap request.

### Bisakah dijalankan sepenuhnya lokal?

Bisa. Ollama adalah penyedia bawaan yang tidak butuh key, dan profil `hub/balanced` serta `hub/cheap`
sudah diakhiri dengan tier `local`. Buat profil yang hanya menargetkan Ollama, maka tidak ada request
yang keluar dari mesin Anda.

### Apakah build desktop sudah ditandatangani?

Belum. OS Anda akan memberi peringatan saat pertama kali dibuka; ikuti
[Membuka aplikasi desktop yang belum ditandatangani](#opening-the-unsigned-desktop-app), cek checksum SHA-256, atau pakai
CLI dan dashboard di browser sebagai gantinya.

<a id="contributing"></a>

## Berkontribusi

Cara tercepat untuk membantu: **tambahkan penyedia atau perbaiki harga model. Cukup satu pull request TOML.**
Mulailah dari [docs/adding-a-provider.md](../../docs/adding-a-provider.md) dan [CONTRIBUTING.md](../../CONTRIBUTING.md).

Dokumentasi (bahasa Inggris): [Getting started](../../docs/getting-started.md) · [Configuration](../../docs/configuration.md) ·
[Profiles & routing](../../docs/profiles-and-routing.md) · [Squeeze](../../docs/squeeze.md) ·
[Clients](../../docs/clients.md) · [Desktop app](../../docs/desktop.md) · [Remote dashboard](../../docs/remote-dashboard.md) ·
[Architecture](../../docs/architecture.md) · [Admin API](../../docs/admin-api.md) · [Changelog](../../CHANGELOG.md)

<a id="license"></a>

## Lisensi

[MIT](../../LICENSE). Lihat [NOTICE](../../NOTICE) untuk lisensi pihak ketiga.
