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

[Mulai cepat](#quick-start) · [Fitur](#features) · [Tim / VPS](#run-it-for-your-team-vps--docker) · [Tool yang didukung](#supported-tools) · [Penyedia](#providers) · [FAQ](#faq) · [Changelog](../../CHANGELOG.md)

[🇬🇧 English](../../README.md) · [🇨🇳 简体中文](README.zh-CN.md) · [🇯🇵 日本語](README.ja.md) · [🇰🇷 한국어](README.ko.md) · [🇪🇸 Español](README.es.md) · [🇧🇷 Português (Brasil)](README.pt-BR.md) · [🇷🇺 Русский](README.ru.md) · [🇩🇪 Deutsch](README.de.md) · [🇫🇷 Français](README.fr.md) · [🇻🇳 Tiếng Việt](README.vi.md) · 🇮🇩 **Bahasa Indonesia**

![Aplikasi desktop 9AIHub: ringkasan](../../docs/images/overview.png)

</div>

> [!NOTE]
> Terjemahan ini mungkin tertinggal dari README berbahasa Inggris, yang menjadi sumber acuan utama. Perbaikan melalui pull request sangat kami sambut.

> **Status: v0.3.** Router, CLI, aplikasi desktop, dan mode server berjalan dari ujung ke ujung dengan API key dari
> 118 penyedia (plus server lokal) dan 13 tool coding. Ini masih perangkat lunak tahap awal: wajar jika ada bagian
> yang belum mulus dan konfigurasi bisa berubah sebelum 1.0.
> Laporan bug dan ide silakan kirim ke [Issues](https://github.com/modoro-digital/9AiHub/issues).

**Baru di v0.3.0:** [118 penyedia dan `hub/free`](#code-for-free) ·
[akun, hub key, dan domain sendiri](#remote-access-accounts-and-hub-keys) ·
[hub tim di VPS (Docker + HTTPS)](#run-it-for-your-team-vps--docker) ·
[Runaway Guard](#runaway-guard-stop-agents-that-loop) · [Secret Shield](#secret-shield-keys-never-leave-your-machine) ·
[Prove](#prove-the-cheapest-model-that-can-do-your-work) · [pelacakan kuota](#quota-tracking) ·
[model combo](#combo-models) · [routing yang menjaga agent tetap bekerja](#routing-that-keeps-agents-working) ·
[CLI Bridge](#cli-bridge-experimental-opt-in) · Homebrew. Lihat [changelog](../../CHANGELOG.md).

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
- **Homebrew** (macOS dan Linux, CLI dengan dasbor bawaan):
  `brew install modoro-digital/tap/9aihub`, lalu `9aihub serve` atau `brew services start nineaihub`.
  Jika brew bilang tap tidak ada, berarti tap belum dipublikasikan: sementara itu pakai binary siap pakai.
  Aplikasi desktop belum punya cask karena belum ditandatangani dan dinotarisasi
  ([detail](../../docs/getting-started.md#homebrew)).
- **Docker** (mode server, untuk hub bersama tim): `docker pull ghcr.io/modoro-digital/9aihub:0.3.0`, atau file
  compose dengan HTTPS otomatis di [Jalankan untuk tim Anda](#run-it-for-your-team-vps--docker).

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
| `9aihub key create\|list\|revoke` | Key terbitan hub (`sk-hub-u-…`) dengan batas token, biaya, laju, dan model |
| `9aihub user add\|list\|disable\|enable\|delete\|reset-password` | Akun untuk dasbor web (owner + akun biasa) |
| `9aihub public setup\|status\|stop` | Akses publik di domain Anda sendiri lewat Cloudflare Tunnel (default mati) |
| `9aihub add-key <provider> [--label L] [--base-url URL]` | Menambah akun penyedia; key dibaca dari stdin (atau ditanyakan) |
| `9aihub providers` | Menampilkan penyedia dan akun yang sudah Anda konfigurasi |
| `9aihub prove scan\|tasks\|run\|report` | Prove: memutar ulang commit Anda sendiri di beberapa model, dinilai oleh test Anda (`scan` dan `run --dry-run` gratis) |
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

**`hub/free`**: hanya free tier resmi, model coding gratis terkuat lebih dulu, lalu lokal. Dicatat $0.

| Tier | Target |
|---|---|
| free | NVIDIA Kimi K3, NVIDIA DeepSeek V4 Pro, OpenRouter GLM-5.3 `:free`, NVIDIA GLM-5.3, Gemini 3.8 Flash, Cerebras / Groq Qwen 3.8 27B, Cohere Command A+, GPT-OSS 120B (Cerebras, Groq, SambaNova), Requesty Gemma 4 31B, Gemini 3.5 Flash-Lite |
| local | Ollama `qwen3-coder`, `qwen3.5` |

Profil hanyalah konfigurasi biasa: ubah, tambahkan profil Anda sendiri, tetapkan anggaran harian per tier.
Detail: [docs/profiles-and-routing.md](../../docs/profiles-and-routing.md).

<a id="code-for-free"></a>

### Coding gratis

`hub/free` hanya me-routing ke model yang tercantum di free tier resmi sebuah penyedia, jadi Anda bisa menjalankan
agent coding tanpa kartu kredit. Ambil satu atau beberapa key berikut (semuanya gratis, tanpa token langganan):

| Key | Di mana | Yang Anda dapat |
|---|---|---|
| NVIDIA API Catalog | [build.nvidia.com](https://build.nvidia.com) | Kimi K3, DeepSeek V4 Pro, GLM-5.3 dalam trial tanpa biaya per token (~40 RPM) |
| Google AI Studio | [aistudio.google.com](https://aistudio.google.com) | Gemini 3.8 Flash dan 3.5 Flash-Lite dengan key tanpa billing (batas harian kecil) |
| Cerebras | [cloud.cerebras.ai](https://cloud.cerebras.ai) | Qwen 3.8 27B dan GPT-OSS 120B, sekitar 1 juta token/hari |
| Groq | [console.groq.com](https://console.groq.com) | GPT-OSS dan Qwen 3.8 27B, 100 request/hari per model |
| OpenRouter | [openrouter.ai](https://openrouter.ai) | Model `:free` seperti GLM-5.3, 50 request/hari (1.000 setelah top-up $10) |
| Cohere | [dashboard.cohere.com](https://dashboard.cohere.com) | Command A+, gratis sampai rate limit |
| SambaNova, Requesty | [cloud.sambanova.ai](https://cloud.sambanova.ai), [app.requesty.ai](https://app.requesty.ai) | GPT-OSS 120B / Gemma 4 31B, batas harian kecil |

```bash
9aihub add-key nvidia        # paste the key when prompted; repeat for each provider
9aihub add-key gemini
9aihub connect claude-code --map opus=hub/free --map sonnet=hub/free --map haiku=hub/free
```

Filter **Providers → Free tier** di aplikasi desktop menampilkan setiap free tier beserta batas dan tautan
pendaftarannya. Request yang lewat `hub/free` dicatat $0 untuk model free tier; model yang sama lewat jalur lain
(misalnya langsung `gemini/gemini-3.8-flash`) tetap memakai harga berbayar, karena Gemini, Groq, dan Cerebras menagih
id model yang sama pada key berbayar. Free tier sering berubah dan dibatasi laju: tambahkan beberapa penyedia supaya
`hub/free` punya tempat fallback, dan jadikan model lokal tier terakhir.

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

<a id="routing-that-keeps-agents-working"></a>

### Routing yang menjaga agent tetap bekerja

- **Session stickiness.** Giliran lanjutan dalam satu percakapan dikirim ke key dan model yang sama dengan giliran
  sebelumnya selama masih sehat, sehingga prompt cache Anthropic, OpenAI, DeepSeek, dan Gemini tetap kena. Session id
  Claude Code, session id Codex, dan `prompt_cache_key` dipakai jika dikirim; jika tidak, hash dari awal percakapan.
  Hanya hash, di memori, selama satu jam.
- **Pemulihan tool call.** Saat model murah atau terbuka menulis tool call sebagai teks (`<tool_call>…`,
  `[TOOL_CALLS]…`, blok JSON), hub mengubahnya menjadi tool call sungguhan untuk client Anda, tetapi hanya jika ia
  menyebut tool yang dideklarasikan dan argumennya cocok dengan schema. Jika tidak, teksnya dibiarkan.
- **Failover saat jawaban kosong.** Jawaban 200 tanpa teks dan tanpa tool call dicoba ulang pada kandidat berikutnya
  sebelum apa pun sampai ke tool Anda, termasuk saat streaming.

Detail: [docs/profiles-and-routing.md](../../docs/profiles-and-routing.md#session-stickiness).

<a id="runaway-guard-stop-agents-that-loop"></a>

### Runaway Guard: hentikan agent yang berputar-putar

Agent kadang macet: tool call yang sama dengan argumen yang sama dan hasil yang sama, berulang-ulang, atau satu sesi
yang menghabiskan token jauh melebihi tugas normal. Hub mengawasi setiap sesi agent (hanya hash, di memori) untuk
giliran identik yang berulang (default 6), lebih dari 120 request per menit, atau lebih dari 50 juta token / $20 dalam
satu sesi. Pertama kali ia **memperingatkan** (catatan route, `x-9aihub-guard: warn`, dasbor); jika loop berlanjut, ia
**memblokir** sesi selama 10 menit dengan pesan error yang jelas dalam format tool Anda sendiri. Request yang diblokir
tidak pernah sampai ke penyedia. Lanjutkan dari panel Guard di dasbor atau dengan `9aihub guard resume <id>`; hub key
bisa punya batas sesi sendiri. Detail: [docs/runaway-guard.md](../../docs/runaway-guard.md).

<a id="secret-shield-keys-never-leave-your-machine"></a>

### Secret Shield: key tidak pernah keluar dari mesin Anda

Sebelum request dikirim ke upstream, hub menyamarkan API key dan token yang ditemukan di prompt dan hasil tool (OpenAI,
Anthropic, Google, AWS, GitHub, Slack, Stripe, JWT, private key, secret ber-entropi tinggi di `.env`, key 9AIHub, dan
setiap key penyedia yang tersimpan di hub lewat pencocokan persis) dengan placeholder tetap seperti
`[REDACTED:openai_key:3f2a]`. Saat model menulis kembali placeholder (misalnya agent yang sedang menulis `.env` Anda),
hub mengembalikan nilai aslinya dalam perjalanan ke tool Anda, termasuk saat streaming. Pemetaan hanya hidup selama
request itu. Alasan route menulis `shield: masked 2 secrets`; dasbor hanya menghitung jenis, tidak pernah menampilkan
nilai. `[shield] mode = "off" | "mask" | "mask_restore"`, pola allowlist, dan di server bisa diwajibkan untuk hub key.
Detail: [docs/secret-shield.md](../../docs/secret-shield.md).

<a id="prove-the-cheapest-model-that-can-do-your-work"></a>

### Prove: model termurah yang sanggup mengerjakan pekerjaan *Anda*

Benchmark hanya sedikit bercerita tentang codebase Anda. `9aihub prove scan` menelusuri riwayat git Anda, memilih
commit yang mengubah kode dan test sekaligus, lalu memeriksa masing-masing di salinan sekali pakai: test commit itu
harus gagal di parent dan lulus di commit tersebut (masing-masing dua kali, untuk menyaring test yang tidak stabil).
Tidak ada biaya dan kode Anda tidak dikirim ke mana pun. `9aihub prove run --models a/x,b/y --dry-run` menampilkan
rencana dan perkiraan biaya dari harga katalog. Run sungguhan mengulang tugas di setiap model lewat hub dengan harness
bawaan yang sama (perintah model berjalan di sandbox Docker atau bubblewrap tanpa jaringan), menilai setiap percobaan
dengan test asli commit, dan `9aihub prove report` menampilkan tingkat kelulusan dengan interval 95%, biaya per tugas
yang terselesaikan, dan waktu median per model.

**Run sungguhan memakan biaya dan mengirim kode Anda ke model yang Anda sebutkan, jadi default-nya mati.** Dibutuhkan
`[prove] allow_paid = true`, `--budget-usd` yang eksplisit (ditegakkan lewat hub key sementara yang dicabut sesudahnya),
dan `--yes`. Detail: [docs/prove.md](../../docs/prove.md).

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

<a id="quota-tracking"></a>

### Pelacakan kuota

Halaman **Quota** menunjukkan berapa banyak setiap key penyedia dan setiap hub key sudah terpakai dan kapan di-reset,
dengan peringatan di 80 %. Angkanya berasal dari header rate limit yang memang dikirim penyedia (OpenAI, Anthropic,
Groq, dan API bergaya OpenAI lainnya, serta OpenRouter saat `429`), dari endpoint info key OpenRouter dan DeepSeek jika
Anda menyalakannya, atau dari batas yang Anda isi sendiri (request, token, atau dolar harian atau bulanan, dengan jam,
hari, dan zona waktu reset), dihitung oleh hub. Key yang habis dilewati sampai di-reset. Hub tidak pernah memakai
request hanya untuk mengecek kuota dan tidak pernah membaca token langganan. Detail: [docs/quota.md](../../docs/quota.md).

<a id="combo-models"></a>

### Model combo

Beri nama model Anda sendiri, misalnya `my-coder`, dan berikan daftar target `provider/model` yang berurutan dengan
strategi fallback, round-robin berbobot, atau termurah dulu. Client mana pun bisa memanggilnya di `/v1`, ia muncul di
`/v1/models`, dan allowlist model pada hub key juga berlaku untuk target-targetnya.

```sh
9aihub combo add my-coder anthropic/claude-sonnet-5-5 openai/gpt-6.2-sol
```

Kelola combo di halaman **Combos** (seret untuk mengubah urutan, uji target mana yang menjawab) atau dengan
`9aihub combo add|list|rm|test`. Detail: [docs/combos.md](../../docs/combos.md).

<a id="free-model--price-updates"></a>

### Pembaruan model & harga gratis

Model baru, perubahan harga, context window, dan free tier sampai ke hub Anda di hari yang sama saat di-merge, tanpa
upgrade. Router lain menjualnya sebagai langganan; di sini gratis. Setiap perubahan di [`providers/`](../../providers/)
dibangun menjadi katalog bertanda tangan; hub memeriksanya sekali sehari, memverifikasi tanda tangan Ed25519, menolak
file yang lebih lama atau terlalu besar, dan menyimpan salinan baik terakhir saat offline. Ia hanya memperbarui data:
tidak pernah mengubah endpoint atau autentikasi penyedia yang sudah Anda pakai, dan file penyedia milik Anda selalu
menang. Request-nya anonim (tanpa id, tanpa telemetri). Matikan dengan `[catalog] auto_update = false`, atau lihat
versi dan klik **Check now** di **Settings → Model catalog** serta di `9aihub catalog status|update`. Pemeriksaan hanya
berjalan di build yang membawa public key katalog; sampai maintainer menerbitkannya
([setup maintainer](../../docs/catalog.md#maintainer-setup-one-time)), hub tidak mengirim request apa pun dan memakai
data bawaan binary. Detail: [docs/catalog.md](../../docs/catalog.md).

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

<a id="remote-access-accounts-and-hub-keys"></a>

### Akses jarak jauh, akun, dan hub key

Pakai hub dari mana saja di domain Anda sendiri (`https://hub.example.com`). Di **Settings › Public access**, tempel
Cloudflare API token, pilih zone dan subdomain, lalu hub menyiapkan Cloudflare Tunnel beserta record DNS-nya. Ia
menjalankan `cloudflared` yang sudah Anda pasang; tidak ada yang dibundel. Tidak punya domain? Pakai tunnel cepat
`trycloudflare.com`. Akses publik default-nya mati, dan tidak ada yang anonim di nama host publik:

- **Akun.** Owner mendapat dasbor penuh setelah login (password argon2id plus 2FA TOTP opsional). Akun biasa yang Anda
  buat melihat pemakaian key mereka sendiri dan bisa chat lewat key mereka.
- **Hub key** (`sk-hub-u-…`). Beri setiap orang atau tool key sendiri, dengan batas token harian dan bulanan, batas
  USD, request per menit, glob model, dan tanggal kedaluwarsa. Saat melewati batas, request mendapat `429` atau `403`
  dalam format error client itu sendiri, menyebutkan batasnya dan kapan di-reset. Key disimpan sebagai hash,
  ditampilkan sekali, dan dicabut seketika.
- **Audit log** untuk login, login gagal, serta perubahan key, pengguna, dan konfigurasi, lengkap dengan IP client.

Detail: [docs/remote-access.md](../../docs/remote-access.md).

<a id="run-it-for-your-team-vps--docker"></a>

### Jalankan untuk tim Anda (VPS / Docker)

Satu hub untuk seluruh perusahaan: admin menambahkan API key yang dibayar perusahaan, dan setiap karyawan mendapat akun
serta hub key sendiri dengan batas token, USD, laju, dan model. **Mode server** memperlakukan setiap request sebagai
publik: login owner (+ 2FA) untuk dasbor, hub key untuk `/v1`, tidak ada admin token lewat HTTP, dan tidak ada CLI
Bridge (langganan bersifat pribadi). Key penyedia dienkripsi saat disimpan dengan kunci yang Anda simpan di luar
volume data. Di server, `hub/free` melewati key trial NVIDIA NIM dan Cohere, karena ketentuan trial-nya hanya mencakup
evaluasi oleh pemilik key sendiri, bukan hub bersama perusahaan (admin bisa menyalakannya lagi).

```sh
git clone https://github.com/modoro-digital/9AiHub.git && cd 9AiHub/deploy
cp .env.example .env                                  # HUB_DOMAIN=hub.example.com
mkdir -p secrets && openssl rand -hex 32 > secrets/9aihub_secrets_key
sudo chown 10001:10001 secrets/9aihub_secrets_key && sudo chmod 400 secrets/9aihub_secrets_key
docker compose up -d                                  # 9AIHub + Caddy (automatic HTTPS)
docker compose exec 9aihub 9aihub user add admin --owner
```

File compose menarik `ghcr.io/modoro-digital/9aihub` (linux/amd64 dan linux/arm64; kunci versinya dengan
`NINEAIHUB_VERSION=0.3.0` di `deploy/.env`). Image didorong oleh workflow rilis, jadi muncul sedikit setelah file
rilis. Untuk membangunnya dari checkout ini, hapus komentar baris `build:` di `deploy/docker-compose.yml`.

Lalu login di `https://hub.example.com`. Tanpa Docker: `9aihub serve --server --public-url https://hub.example.com`
di belakang reverse proxy TLS apa pun, dengan unit systemd di [`deploy/9aihub.service`](../../deploy/9aihub.service).
Backup, upgrade, rotasi key, dan firewall: [docs/server-mode.md](../../docs/server-mode.md).

<a id="supported-tools"></a>

## Tool yang didukung

| Client | Penyiapan | Caranya |
|---|---|---|
| **Claude Code** | Otomatis + pemetaan model | Menyetel `ANTHROPIC_BASE_URL` dan `ANTHROPIC_AUTH_TOKEN` di `~/.claude/settings.json`. Opsional memetakan tier Opus / Sonnet / Haiku, subagent, dan model awal ke target 9AIHub mana pun (`9aihub connect claude-code --map opus=hub/best --map haiku=hub/cheap`). |
| **OpenCode** | Otomatis + pemetaan model | Menambahkan provider `9aihub` (`@ai-sdk/openai-compatible`), `model`, dan opsional `small_model` ke `~/.config/opencode/opencode.json`. |
| **Qwen Code** | Otomatis + pemetaan model | Menambahkan entri `modelProviders.openai`, memilih tipe autentikasi OpenAI, dan menyetel `model.name` di `~/.qwen/settings.json`. |
| **Factory Droid** | Otomatis + pemetaan model | Menambahkan hingga tiga entri `9AIHub · <model>` ke `customModels` di `~/.factory/settings.json`. |
| **DeepSeek Harness** | Otomatis | Mengatur `DEEPSEEK_BASE_URL` dan `DEEPSEEK_API_KEY` di `~/.dsh/.env` (`9aihub connect dsh`). Rute DeepSeek-nya memakai Anthropic Messages; petakan `deepseek-*` dengan `model_map`. |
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

Dihasilkan dari [`providers/*.toml`](../../providers/): 118 penyedia API dan lokal (tiga entri CLI Bridge yang harus
diaktifkan sendiri dibahas di [CLI Bridge](#cli-bridge-experimental-opt-in)). Harga dan daftar model diverifikasi pada
2026-12-21 dan 2026-12-22. Tabel lengkap dengan id, tier, jumlah model, free tier, dan catatan ada di
[README bahasa Inggris](../../README.md#providers).

- **Lab model (16):** OpenAI, Anthropic, Google Gemini, xAI, Mistral, Cohere, DeepSeek, Meta, Amazon Nova, AI21, Arcee, Reflection AI, Sakana AI, poolside, WRITER, Upstage
- **Inferensi cepat & cloud GPU (28):** Groq, Cerebras, Fireworks, Together, Hyperbolic, Nebius, Chutes, SambaNova, DeepInfra, Novita, Baseten, Parasail, FriendliAI, Crusoe, GMI Cloud, Featherless, Inception, Morph, Doubleword, Tenstorrent, W&B (CoreWeave), Prime Intellect, NEAR AI, Phala, Tinfoil, Synthetic, Tinker, Ollama Cloud
- **Gateway & agregator (13):** OpenRouter, NVIDIA NIM, Vercel AI Gateway, Requesty, Hugging Face, AI/ML API, Kilo, LLM Gateway, OpenCode Console, Abacus.AI, Poe, Venice, Cortecs
- **Hyperscaler & platform (8):** Amazon Bedrock, Azure OpenAI, Cloudflare Workers AI, Oracle OCI, Snowflake Cortex, DigitalOcean, Vultr, Hetzner
- **Eropa (8):** Scaleway, OVHcloud, STACKIT, Infomaniak, evroc, Berget, Regolo, CloudFerro
- **Tiongkok & Asia (22):** Qwen (Model Studio, Bailian), Z.ai / Zhipu, Moonshot Kimi (+ Tiongkok), MiniMax (+ Tiongkok), SiliconFlow (+ Tiongkok), StepFun, Baidu Qianfan, Volcano Engine Ark, BytePlus, Tencent TokenHub, Huawei MaaS, SenseNova, Xiaomi MiMo, LongCat, Qiniu, ModelScope, Sarvam
- **Server lokal, tanpa key (23):** Ollama, LM Studio, vLLM, llama.cpp, Jan, SGLang, LocalAI, TGI, Docker Model Runner, Xinference, LiteLLM Proxy, KoboldCpp, TabbyAPI, GPT4All, text-generation-webui, Lemonade, mistral.rs, exo, LMDeploy, llamafile, RamaLama, llama-swap, MLX LM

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
- **Secret disamarkan sebelum keluar.** [Secret Shield](../../docs/secret-shield.md) mengganti API key, token,
  private key, secret `.env`, dan setiap key penyedia yang tersimpan di hub dengan placeholder sebelum request dikirim
  ke penyedia mana pun, dan hanya mengembalikannya di jawaban untuk tool lokal Anda. Pemetaannya hidup di memori untuk
  satu request; log dan dasbor hanya melihat jumlah dan jenis.
- **Agent yang lepas kendali dihentikan.** [Runaway Guard](../../docs/runaway-guard.md) memperingatkan, lalu memblokir
  sesi agent yang berputar-putar atau boros, di memori dan hanya dari hash.
- **Akses publik harus dinyalakan sendiri dan tidak pernah anonim.** Di nama host publik, dasbor butuh akun (cookie
  `Secure; HttpOnly; SameSite=Strict`, token CSRF, rate limit dan penguncian login) dan `/v1/*` butuh hub key. Admin
  token ditolak di sana.
- **Tanpa telemetri.** 9AIHub hanya berbicara dengan penyedia yang Anda konfigurasi: tanpa analytics, tanpa laporan
  crash. Satu-satunya pengecualian adalah pengecekan [katalog model](../../docs/catalog.md) yang bisa dimatikan: sekali
  sehari, `GET` anonim ke file publik bertanda tangan di GitHub (tanpa identitas, hanya
  `User-Agent: 9aihub/<version>`). Matikan dengan `[catalog] auto_update = false`.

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

<a id="cli-bridge-experimental-opt-in"></a>

### CLI Bridge (eksperimental, opt-in)

*CLI Bridge* menjalankan **CLI resmi yang Anda pasang sendiri, tanpa modifikasi** (Claude Code `claude -p`,
`codex exec`, Gemini CLI), yang login lewat alur milik vendor sendiri. 9AIHub hanya menjalankan CLI sebagai
subproses, di folder sementara yang kosong, dengan tool bawaan CLI dimatikan atau dibatasi. Ia tidak pernah membaca
file kredensial CLI.

```sh
claude login                      # the vendor's own sign-in, once
9aihub bridge test claude-cli
9aihub bridge enable claude-cli   # then use hub/subscription or claude-cli/default
```

Keterbatasannya, terus terang: hanya teks (request dengan tool client melewati bridge secara default), beberapa detik
waktu mulai per request, setiap CLI menambahkan system prompt-nya sendiri, hanya request lokal, default dua run
bersamaan per CLI, dan biaya tampil sebagai $0 "subscription". **Ini menjalankan CLI resmi Anda; Anda bertanggung jawab
atas ketentuan vendor Anda, dan fitur ini ditujukan untuk pemakaian pribadi yang interaktif.**
Detail: [docs/cli-bridge.md](../../docs/cli-bridge.md).

<a id="roadmap"></a>

## Peta jalan

**Berikutnya**
- **Reroute otomatis saat context meluap** ke model dengan context lebih besar
- **Build desktop bertanda tangan** (notarisasi macOS, code signing Windows), lalu Homebrew cask untuk aplikasi desktop

Di luar cakupan: penyedia "gratis" hasil scraping web, intersepsi MITM, memakai ulang token langganan, endpoint gambar/audio.

<a id="faq"></a>

## Pertanyaan umum

### Apakah 9AIHub gratis dan open source?

Ya. Kodenya berlisensi MIT dan ada di GitHub. 9AIHub sendiri tidak berbayar: Anda membayar penyedia
langsung sesuai pemakaian dengan API key Anda sendiri, atau memakai paket gratis (Cohere, NVIDIA NIM) dan model
lokal lewat Ollama.

### Apakah prompt saya dikirim ke tempat lain selain penyedia yang saya pilih?

Tidak. Tidak ada server 9AIHub di tengah. Router berjalan di mesin Anda, bind ke `127.0.0.1`, dan mengirim setiap
request langsung ke penyedia yang dipilih profil Anda. Tidak ada telemetri, dan ledger hanya menyimpan metadata, tidak
pernah prompt atau jawaban. Prompt yang dikirim ke penyedia cloud tentu keluar dari mesin Anda, karena penyedia itu
perlu membacanya, tetapi API key dan token di dalamnya sudah disamarkan lebih dulu oleh
[Secret Shield](../../docs/secret-shield.md). Route ke Ollama jika ingin semuanya tetap lokal.
Lihat [Privasi & keamanan](#privacy--security).

### Tool apa saja yang bisa dipakai?

Claude Code, Codex CLI, OpenCode, Qwen Code, Factory Droid, dan DeepSeek Harness terhubung otomatis. Cline, Roo
Code, Kilo Code, Continue, Zed, Crush, Goose, dan Aider butuh beberapa langkah manual yang dicetakkan
9AIHub untuk Anda. Tool lain apa pun yang berbicara OpenAI Chat Completions, OpenAI Responses API, atau Anthropic
Messages juga bisa. Cursor tidak, karena ia memanggil endpoint kustom dari servernya sendiri.
Lihat [Tool yang didukung](#supported-tools).

### Bisakah saya memakai langganan Claude atau ChatGPT saya?

Tidak lewat token langganannya. 9AIHub bekerja dengan API key resmi dan tidak pernah membaca, menyimpan, atau mem-proxy
token OAuth langganan. [CLI Bridge](#cli-bridge-experimental-opt-in) yang eksperimental dan opt-in justru menjalankan
CLI resmi yang Anda pasang sendiri. Selain itu, pakai API key, free tier, atau model lokal. Lihat
[Langganan & Ketentuan Layanan](#subscriptions--terms-of-service).

### Bisakah tim saya memakai satu hub bersama?

Bisa. Jalankan di VPS dalam [mode server](#run-it-for-your-team-vps--docker): admin menambahkan API key yang dibayar
perusahaan dan memberi setiap orang akun serta hub key dengan batas token, USD, laju, dan model masing-masing, lengkap
dengan audit log. Bagikan API key dengan cara ini, bukan langganan pribadi: Claude Pro/Max, ChatGPT Plus, dan paket
serupa berlaku per orang, karena itu CLI Bridge dimatikan di mode server.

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
