<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../../docs/images/brand/logo-b-lockup-dark-bg.png">
  <img alt="9AIHub" src="../../docs/images/brand/logo-b-lockup-light-bg.png" width="360">
</picture>

**Der KI-Router, den Sie wirklich in der Firma betreiben können.**

**Gebaut in Rust 🦀.** Ein lokaler Endpunkt für Claude Code, Codex, Cline, OpenCode und mehr.

Ein einziges natives Binary von ~15 MB, speichersicher, etwa 26 MB RAM im Leerlauf. Kein Node, kein Docker.<br>
Intelligentes Fallback, mehrere Keys pro Anbieter, nachvollziehbares Routing und weniger Tokens für verrauschte Tool-Ausgaben.

[![CI](https://github.com/modoro-digital/9AiHub/actions/workflows/ci.yml/badge.svg)](https://github.com/modoro-digital/9AiHub/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/modoro-digital/9AiHub?include_prereleases&sort=semver)](https://github.com/modoro-digital/9AiHub/releases)
[![Downloads](https://img.shields.io/github/downloads/modoro-digital/9AiHub/total)](https://github.com/modoro-digital/9AiHub/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](../../LICENSE)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-dea584?logo=rust&logoColor=white)](https://www.rust-lang.org)
[![Platforms](https://img.shields.io/badge/platform-macOS%20%C2%B7%20Windows%20%C2%B7%20Linux-lightgrey)](https://github.com/modoro-digital/9AiHub/releases)
[![GitHub stars](https://img.shields.io/github/stars/modoro-digital/9AiHub?style=social)](https://github.com/modoro-digital/9AiHub/stargazers)

[Schnellstart](#quick-start) · [Funktionen](#features) · [Team / VPS](#run-it-for-your-team-vps--docker) · [Unterstützte Tools](#supported-tools) · [Anbieter](#providers) · [FAQ](#faq) · [Changelog](../../CHANGELOG.md)

[🇬🇧 English](../../README.md) · [🇨🇳 简体中文](README.zh-CN.md) · [🇯🇵 日本語](README.ja.md) · [🇰🇷 한국어](README.ko.md) · [🇪🇸 Español](README.es.md) · [🇧🇷 Português (Brasil)](README.pt-BR.md) · [🇷🇺 Русский](README.ru.md) · 🇩🇪 **Deutsch** · [🇫🇷 Français](README.fr.md) · [🇻🇳 Tiếng Việt](README.vi.md) · [🇮🇩 Bahasa Indonesia](README.id.md)

![9AIHub-Desktop-App: Übersicht](../../docs/images/overview.png)

</div>

> [!NOTE]
> Diese Übersetzung kann hinter dem englischen README zurückliegen, das die maßgebliche Quelle ist. Verbesserungen per Pull Request sind willkommen.

> **Status: v0.3.** Router, CLI, Desktop-App und Servermodus funktionieren durchgängig mit API-Keys von 118 Anbietern
> (plus lokale Server) und 13 Coding-Tools. Es ist frühe Software: Rechnen Sie mit Ecken und Kanten und möglichen
> Konfigurationsänderungen vor 1.0.
> Bugs und Ideen sind in den [Issues](https://github.com/modoro-digital/9AiHub/issues) willkommen.

**Neu in v0.3.0:** [118 Anbieter und `hub/free`](#code-for-free) ·
[Konten, Hub-Keys und eigene Domain](#remote-access-accounts-and-hub-keys) ·
[Team-Hub auf einem VPS (Docker + HTTPS)](#run-it-for-your-team-vps--docker) ·
[Runaway Guard](#runaway-guard-stop-agents-that-loop) · [Secret Shield](#secret-shield-keys-never-leave-your-machine) ·
[Prove](#prove-the-cheapest-model-that-can-do-your-work) · [Quota-Tracking](#quota-tracking) ·
[Combo-Modelle](#combo-models) · [Routing, das Agents am Laufen hält](#routing-that-keeps-agents-working) ·
[CLI Bridge](#cli-bridge-experimental-opt-in) · Homebrew. Siehe [Changelog](../../CHANGELOG.md).

---

<a id="why-9aihub"></a>

## Warum 9AIHub

Sie nutzen Claude Code in einem Terminal, OpenCode in einem anderen und Cline im Editor. Jedes Tool will seinen
eigenen Key, seine eigene Base-URL, seine eigene Konfigurationsdatei. Läuft ein Key ins Rate Limit, bleibt Ihr Agent stehen.
Und wer wissen will, was das alles kostet, öffnet fünf Dashboards.

| Das Problem | Was 9AIHub tut |
|---|---|
| Jedes Tool braucht eine eigene Einrichtung | `9aihub connect claude-code` schreibt die Konfiguration für Sie, mit Backup. `9aihub disconnect` stellt sie wieder her. |
| Ein 429 und Ihr Agent steht | **Profile** weichen über Stufen und Anbieter aus, bevor das erste Byte Ihr Tool erreicht. |
| „Warum hat er *dieses* Modell genommen?“ | Jede Anfrage protokolliert, **warum** sie dorthin geroutet wurde: welche Kandidaten übersprungen wurden und aus welchem Grund. |
| Mehrere Keys für einen Anbieter | **Multi-Account**-Round-Robin mit Cooldown pro Key. Ein limitierter Key pausiert, die anderen arbeiten weiter. |
| Agents kippen riesige `git diff`-, Test- und Build-Logs in den Kontext | **Squeeze** komprimiert verrauschte Tool-Ausgaben vor dem Senden. Dateilesezugriffe fasst es nie an. |
| Keine Ahnung, was Sie ausgeben | Ein **Einsparungs-Ledger** erfasst Tokens, Kosten und die Squeeze-Einsparung pro Anfrage und pro Tag. |
| Ausufernde Kosten | **Tagesbudgets** pro Stufe. Erreicht eine Stufe ihr Limit, geht das Routing zur nächsten Stufe weiter. |

Proxy-Geschwindigkeit ist hier nicht das Verkaufsargument. Die Latenz kommt vom Modell, nicht vom Router. Es geht
um Einrichtung mit einem Befehl, Routing, das Sie erklären können, und Kosten, die Sie sehen.

<a id="how-it-works"></a>

## So funktioniert es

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

1. Ihr Tool sendet eine normale Anfrage im Format OpenAI Chat Completions, OpenAI Responses oder Anthropic Messages.
2. 9AIHub dekodiert sie in ein einheitliches internes Format, wendet Squeeze auf die Tool-Ergebnisse an und wählt aus
   Ihrem Profil eine geordnete Liste von Kandidaten.
3. Es übersetzt die Anfrage in das Wire-Format des Anbieters (OpenAI, Anthropic oder Gemini), streamt die Antwort
   im Format *Ihres Tools* zurück und schreibt Metadaten in ein lokales SQLite-Ledger.

<a id="quick-start"></a>

## Schnellstart

### 1. Installation

```bash
# From source (Rust 1.85+; on Debian/Ubuntu first: sudo apt-get install pkg-config libdbus-1-dev)
cargo install --locked --git https://github.com/modoro-digital/9AiHub nineaihub
```

- **Vorgefertigte Binaries** für Linux (x86_64, aarch64), macOS (Intel, Apple Silicon) und Windows (x86_64)
  hängen an jedem [GitHub Release](https://github.com/modoro-digital/9AiHub/releases), mit SHA-256-Prüfsummen.
- Installer für die **Desktop-App** (`.dmg`, `.msi`/`.exe`, `.AppImage`/`.deb`) finden Sie auf derselben Release-Seite.
  Sie sind vorerst nicht signiert.
- **Homebrew** (macOS und Linux, CLI mit eingebautem Dashboard):
  `brew install modoro-digital/tap/9aihub`, danach `9aihub serve` oder `brew services start nineaihub`.
  Meldet brew, dass der Tap nicht existiert, ist er noch nicht veröffentlicht: Nutzen Sie bis dahin die fertigen
  Binaries. Für die Desktop-App gibt es noch keinen Cask, weil sie weder signiert noch notarisiert ist
  ([Details](../../docs/getting-started.md#homebrew)).
- **Docker** (Servermodus, für einen gemeinsamen Team-Hub): `docker pull ghcr.io/modoro-digital/9aihub:0.3.0`,
  oder die Compose-Datei mit automatischem HTTPS unter [Für Ihr Team betreiben](#run-it-for-your-team-vps--docker).

<a id="opening-the-unsigned-desktop-app"></a>

#### Die unsignierte Desktop-App öffnen

Die Desktop-Builds sind noch nicht code-signiert, daher warnt Ihr Betriebssystem beim ersten Öffnen.
Wenn Sie sicher sein wollen, dass die Datei von uns stammt, prüfen Sie zuerst die SHA-256-Prüfsumme auf der Release-Seite.

- **macOS:** Öffnen Sie die `.dmg`, ziehen Sie 9AIHub in „Programme“ und starten Sie es einmal – macOS blockiert es.
  Gehen Sie zu **Systemeinstellungen → Datenschutz & Sicherheit**, scrollen Sie nach unten, klicken Sie auf **Dennoch öffnen** und bestätigen Sie.
  (Seit macOS 15 Sequoia funktioniert Rechtsklick → Öffnen für unsignierte Apps nicht mehr.)
  Meldet macOS, die App sei „beschädigt“, führen Sie einmal `xattr -dr com.apple.quarantine /Applications/9AIHub.app` aus.
- **Windows:** SmartScreen zeigt „Windows protected your PC“. Klicken Sie auf **More info** und dann auf **Run anyway**.
- **Linux:** `chmod +x 9AIHub_*.AppImage` und starten, oder das `.deb` installieren.

Sie möchten keine unsignierten Apps ausführen? Nutzen Sie die CLI (`cargo install` oben) und öffnen Sie das Dashboard
im Browser unter `http://127.0.0.1:31391/`.

### 2. Starten, Key hinzufügen, Tool verbinden

```bash
9aihub                                          # start the router on http://127.0.0.1:31391
echo "$ANTHROPIC_API_KEY" | 9aihub add-key anthropic   # key is read from stdin, stored in your OS keychain
9aihub connect claude-code                      # point Claude Code at 9AIHub (backup + reversible)
```

Starten Sie `claude` neu, führen Sie `/status` aus, und Sie sollten die Base-URL von 9AIHub sehen. Das war's.
Fügen Sie weitere Keys hinzu (`openai`, `gemini`, `openrouter`, `deepseek`), und das Standardprofil `hub/balanced`
nutzt sie als Fallbacks.

Vollständige Anleitung: [docs/getting-started.md](../../docs/getting-started.md).

<a id="cli-at-a-glance"></a>

### Die CLI auf einen Blick

| Befehl | Was er tut |
|---|---|
| `9aihub` / `9aihub serve [--host H] [--port P]` | Startet den Router (Standardbefehl) |
| `9aihub connect <client>` | Konfiguriert einen Client für 9AIHub (automatische Clients) oder gibt die genauen manuellen Schritte aus |
| `9aihub disconnect <client>` | Entfernt nur, was 9AIHub geschrieben hat, und stellt überschriebene Werte wieder her |
| `9aihub clients` | Listet unterstützte Clients: erkannt, verbunden, automatisch oder manuell |
| `9aihub status` | Zeigt, ob der Router läuft, seine Adresse und die heutigen Zahlen |
| `9aihub key [--show]` | Gibt Ihren lokalen Client-Key `sk-hub-…` aus (maskiert, außer mit `--show`) |
| `9aihub key create\|list\|revoke` | Vom Hub ausgegebene Keys (`sk-hub-u-…`) mit Limits für Tokens, Kosten, Rate und Modelle |
| `9aihub user add\|list\|disable\|enable\|delete\|reset-password` | Konten für das Web-Dashboard (Owner + Basiskonten) |
| `9aihub public setup\|status\|stop` | Öffentlicher Zugriff auf Ihrer eigenen Domain über einen Cloudflare Tunnel (standardmäßig aus) |
| `9aihub add-key <provider> [--label L] [--base-url URL]` | Fügt ein Anbieterkonto hinzu; der Key wird von stdin gelesen (oder abgefragt) |
| `9aihub providers` | Listet Anbieter und Ihre konfigurierten Konten |
| `9aihub prove scan\|tasks\|run\|report` | Prove: spielt Ihre eigenen Commits auf mehreren Modellen nach, bewertet von Ihren Tests (`scan` und `run --dry-run` sind kostenlos) |
| `9aihub doctor [--network]` | Prüft Konfiguration, Port, Datenbank, Secrets und Client-Einrichtung; `--network` sendet zusätzlich eine winzige Testanfrage pro Konto |

<a id="features"></a>

## Funktionen

### Profile: eine Strategie wählen, nicht ein Modell

Senden Sie den Modellnamen `hub/<profile>`, und 9AIHub geht die Stufen des Profils der Reihe nach durch. Innerhalb einer Stufe
werden die Ziele nacheinander probiert, und die Konten jedes Anbieters rotieren per Round-Robin. Senden Sie stattdessen einen konkreten Namen
(`anthropic/claude-sonnet-5-5` oder einfach `claude-sonnet-5-5`), um Profile zu umgehen.

**`hub/best`**: die stärksten Modelle zuerst; Fallback nur bei Fehlern.

| Stufe | Ziele |
|---|---|
| frontier | Claude Fable 5.2, GPT-6.3 Astra, Gemini 4 Carbon (direkt, dann über OpenRouter) |
| strong | Claude Opus 5.5, Gemini 4 Argon, Claude Opus 5.5 über OpenRouter |

**`hub/balanced`** (Standard): starke mittelgroße Modelle, dann günstige Anbieter, dann lokal.

| Stufe | Ziele |
|---|---|
| primary | Claude Sonnet 5.5, GPT-6.2 Sol, Gemini Helium (direkt, dann über OpenRouter) |
| cheap | DeepSeek V4 Pro, DeepSeek V4.1 Flash (direkt, dann OpenRouter), Gemini 3.8 Flash, Claude Haiku 5.5, GPT-6 Luna, … |
| local | Ollama `qwen3-coder`, `qwen3.5` |

**`hub/cheap`**: die günstigsten fähigen Modelle zuerst, dann lokal.

| Stufe | Ziele |
|---|---|
| cheap | DeepSeek V4.1 Flash, Claude Haiku 5.5, GPT-6 Luna, Gemini 3.5 Flash-Lite, DeepSeek V4 Pro (direkt und über OpenRouter) |
| local | Ollama `qwen3-coder`, `qwen3.5` |

**`hub/free`**: nur offizielle Gratis-Kontingente, die stärksten kostenlosen Coding-Modelle zuerst, dann lokal. Mit $0 verbucht.

| Stufe | Ziele |
|---|---|
| free | NVIDIA Kimi K3, NVIDIA DeepSeek V4 Pro, OpenRouter GLM-5.3 `:free`, NVIDIA GLM-5.3, Gemini 3.8 Flash, Cerebras / Groq Qwen 3.8 27B, Cohere Command A+, GPT-OSS 120B (Cerebras, Groq, SambaNova), Requesty Gemma 4 31B, Gemini 3.5 Flash-Lite |
| local | Ollama `qwen3-coder`, `qwen3.5` |

Profile sind schlichte Konfiguration: bearbeiten, eigene hinzufügen, ein Tagesbudget pro Stufe setzen.
Details: [docs/profiles-and-routing.md](../../docs/profiles-and-routing.md).

<a id="code-for-free"></a>

### Kostenlos coden

`hub/free` routet nur zu Modellen, die im offiziellen Gratis-Kontingent eines Anbieters stehen. So können Sie einen
Coding-Agent ohne Kreditkarte betreiben. Holen Sie sich einen oder mehrere dieser Keys (alle kostenlos, ohne
Abo-Tokens):

| Key | Wo | Was Sie bekommen |
|---|---|---|
| NVIDIA API Catalog | [build.nvidia.com](https://build.nvidia.com) | Kimi K3, DeepSeek V4 Pro, GLM-5.3 als Testzugang ohne Abrechnung pro Token (~40 RPM) |
| Google AI Studio | [aistudio.google.com](https://aistudio.google.com) | Gemini 3.8 Flash und 3.5 Flash-Lite mit einem Key ohne Billing (kleine Tageslimits) |
| Cerebras | [cloud.cerebras.ai](https://cloud.cerebras.ai) | Qwen 3.8 27B und GPT-OSS 120B, etwa 1 Mio. Tokens/Tag |
| Groq | [console.groq.com](https://console.groq.com) | GPT-OSS und Qwen 3.8 27B, 100 Requests/Tag pro Modell |
| OpenRouter | [openrouter.ai](https://openrouter.ai) | `:free`-Modelle wie GLM-5.3, 50 Requests/Tag (1.000 nach $10 Guthaben) |
| Cohere | [dashboard.cohere.com](https://dashboard.cohere.com) | Command A+, kostenlos bis zu den Rate Limits |
| SambaNova, Requesty | [cloud.sambanova.ai](https://cloud.sambanova.ai), [app.requesty.ai](https://app.requesty.ai) | GPT-OSS 120B / Gemma 4 31B, kleine Tageslimits |

```bash
9aihub add-key nvidia        # paste the key when prompted; repeat for each provider
9aihub add-key gemini
9aihub connect claude-code --map opus=hub/free --map sonnet=hub/free --map haiku=hub/free
```

Der Filter **Providers → Free tier** in der Desktop-App listet jedes Gratis-Kontingent mit Limits und Anmeldelink.
Über `hub/free` geroutete Requests werden für Gratis-Modelle mit $0 verbucht; dasselbe Modell auf anderem Weg (etwa
direkt `gemini/gemini-3.8-flash`) behält seinen bezahlten Preis, weil Gemini, Groq und Cerebras dieselben Modell-IDs
auf bezahlten Keys abrechnen. Gratis-Kontingente ändern sich oft und sind rate-limitiert: Fügen Sie mehrere Anbieter
hinzu, damit `hub/free` ausweichen kann, und behalten Sie lokale Modelle als letzte Stufe.

### Nachvollziehbares Routing

Jede Anfrage im Log trägt einen Routing-Grund, zum Beispiel:

```
model_map 'claude-*' → hub/balanced; balanced/cheap #2: deepseek/deepseek-flash via 'personal'
(skipped: anthropic key 'work' cooling down 42s for claude-sonnet-5-5, openai/gpt-6.2-sol: no enabled openai account, …)
```

Fehler werden klassifiziert, bevor entschieden wird, was passiert. Authentifizierungs- und Quotenfehler versetzen **diesen Key** in den Cooldown;
Rate Limits lösen Backoff für **diesen Key und dieses Modell** aus; 5xx und Timeouts bekommen einen kurzen Cooldown; eine fehlerhafte Anfrage
wird Ihnen unverändert zurückgegeben und schickt nie einen gesunden Key in den Cooldown. Fallback passiert nur, bevor das erste
Token gestreamt wird, sodass Sie nie eine halbe Antwort von einem Modell und die andere Hälfte von einem anderen bekommen.

<a id="routing-that-keeps-agents-working"></a>

### Routing, das Agents am Laufen hält

- **Session Stickiness.** Folge-Turns eines Gesprächs gehen an denselben Key und dasselbe Modell wie der vorige
  Turn, solange beide gesund sind. So treffen die Prompt-Caches von Anthropic, OpenAI, DeepSeek und Gemini weiter.
  Genutzt werden die Session-ID von Claude Code und Codex sowie `prompt_cache_key`, falls gesendet, sonst ein Hash
  des Gesprächsanfangs. Nur Hashes, im Speicher, für eine Stunde.
- **Tool-Call-Recovery.** Schreibt ein günstiges oder offenes Modell einen Tool-Call als Text (`<tool_call>…`,
  `[TOOL_CALLS]…`, ein JSON-Block), macht der Hub daraus einen echten Tool-Call für Ihren Client, aber nur, wenn er
  ein deklariertes Tool nennt und die Argumente zum Schema passen. Sonst bleibt der Text unverändert.
- **Failover bei leerer Antwort.** Eine 200-Antwort ohne Text und ohne Tool-Call wird beim nächsten Kandidaten
  wiederholt, bevor irgendetwas Ihr Tool erreicht, auch beim Streaming.

Details: [docs/profiles-and-routing.md](../../docs/profiles-and-routing.md#session-stickiness).

<a id="runaway-guard-stop-agents-that-loop"></a>

### Runaway Guard: stoppt Agents in Endlosschleifen

Agents bleiben manchmal hängen: derselbe Tool-Call mit denselben Argumenten und demselben Ergebnis, immer wieder,
oder eine Session, die weit mehr Tokens verbrennt als jede normale Aufgabe. Der Hub beobachtet jede Agent-Session
(nur Hashes, im Speicher) auf wiederholte identische Turns (standardmäßig 6), mehr als 120 Requests pro Minute oder
mehr als 50 Mio. Tokens / $20 in einer Session. Beim ersten Mal **warnt** er (Routing-Hinweis,
`x-9aihub-guard: warn`, Dashboard); läuft die Schleife weiter, **blockiert** er die Session für 10 Minuten mit einer
klaren Fehlermeldung im Format Ihres Tools. Blockierte Requests erreichen nie einen Anbieter. Fortsetzen lässt sich
über das Guard-Panel im Dashboard oder mit `9aihub guard resume <id>`; Hub-Keys können eigene Session-Limits haben.
Details: [docs/runaway-guard.md](../../docs/runaway-guard.md).

<a id="secret-shield-keys-never-leave-your-machine"></a>

### Secret Shield: Keys verlassen nie Ihren Rechner

Bevor ein Request zum Anbieter geht, maskiert der Hub API-Keys und Tokens, die er in Prompts und Tool-Ergebnissen
findet (OpenAI, Anthropic, Google, AWS, GitHub, Slack, Stripe, JWTs, private Schlüssel, hochentropische `.env`-Secrets,
9AIHub-Keys und per exaktem Abgleich jeden im Hub gespeicherten Anbieter-Key), mit stabilen Platzhaltern wie
`[REDACTED:openai_key:3f2a]`. Schreibt das Modell einen Platzhalter zurück (etwa ein Agent, der Ihre `.env` schreibt),
setzt der Hub auf dem Weg zu Ihrem Tool den echten Wert wieder ein, auch beim Streaming. Die Zuordnung lebt nur für
diesen Request. Der Routing-Grund lautet `shield: masked 2 secrets`; das Dashboard zählt Typen, zeigt nie Werte.
`[shield] mode = "off" | "mask" | "mask_restore"`, Allowlist-Muster, und auf einem Server lässt es sich für Hub-Keys
verpflichtend machen. Details: [docs/secret-shield.md](../../docs/secret-shield.md).

<a id="prove-the-cheapest-model-that-can-do-your-work"></a>

### Prove: das günstigste Modell, das *Ihre* Arbeit schafft

Benchmarks sagen wenig über Ihre Codebasis. `9aihub prove scan` geht Ihre Git-Historie durch, wählt Commits, die
Code und Tests gemeinsam ändern, und prüft jeden in einer Wegwerf-Kopie: Die Tests des Commits müssen auf dem Parent
fehlschlagen und auf dem Commit bestehen (je zweimal, um wackelige Tests auszusortieren). Das kostet nichts und
schickt Ihren Code nirgendwohin. `9aihub prove run --models a/x,b/y --dry-run` zeigt den Plan und eine
Kostenschätzung anhand der Katalogpreise. Ein echter Lauf lässt jedes Modell die Aufgaben über den Hub mit demselben
eingebauten Harness neu lösen (die Befehle des Modells laufen in einer Docker- oder bubblewrap-Sandbox ohne
Netzwerk), bewertet jeden Versuch mit den Original-Tests des Commits, und `9aihub prove report` zeigt pro Modell die
Erfolgsquote mit 95%-Intervall, die Kosten pro gelöster Aufgabe und die Median-Zeit.

**Echte Läufe kosten Geld und schicken Ihren Code an die angegebenen Modelle, deshalb sind sie standardmäßig aus.**
Sie brauchen `[prove] allow_paid = true`, ein explizites `--budget-usd` (durchgesetzt über einen temporären Hub-Key,
der danach widerrufen wird) und `--yes`. Details: [docs/prove.md](../../docs/prove.md).

### Squeeze: kleinere Tool-Ausgabe, gleiches Signal

Coding-Agents kippen rohe Befehlsausgaben in den Kontext: 300 Zeilen bestandener Tests, `npm install`-Fortschritt,
rekursive Verzeichnislisten, riesige Diffs. Squeeze schreibt diese Tool-Ergebnisse um, bevor sie zum Anbieter gehen:
Es entfernt ANSI-Codes und Fortschritts-Redraws, behält fehlschlagende Tests und verwirft bestandene, fasst
Listen zusammen, dedupliziert wiederholte Build-Zeilen und kürzt übergroße Ausgaben auf Anfang + Ende.

Auf unseren 10 aufgezeichneten Praxis-Fixtures (cargo/pytest/go test, cargo build, npm install, git
diff/status/log, `ls -R`, `rg`) kürzt Squeeze den Text der Tool-Ergebnisse insgesamt um **82,6 %** (von 64 %
bis 99,6 % pro Fixture; `git diff` 32 %). Diese Fixtures sind absichtlich verrauscht. Eine echte Sitzung enthält außerdem
System-Prompts, Code und Dateilesezugriffe, die Squeeze nie anfasst, daher **ist pro Sitzung deutlich weniger zu erwarten:
Das Designziel liegt bei etwa 20 bis 40 % weniger Input-Tokens in tool-lastigen Agent-Sitzungen.**
Vollständige Sitzungen haben wir noch nicht gebenchmarkt; betrachten Sie diesen Bereich als Ziel, nicht als Messwert.

Squeeze verändert **nie** Dateilese-Tools (`Read`, `read_file`, `view`, …) oder Befehle im Stil von
`cat`/`head`/`sed`, denn der nächste Edit-Aufruf Ihres Agents muss genau diese Bytes treffen. Kurze Fehler
(unter 4.000 Zeichen) bleiben unverändert. Die Ausgabe wird nie länger.
Details: [docs/squeeze.md](../../docs/squeeze.md).

### Einsparungs-Ledger

Jede Anfrage erfasst Input-/Output-Tokens, Cache-Lese- und Schreibzugriffe, Kosten (aus den TOML-Preisen des Anbieters),
die von Squeeze gesparten Tokens und deren Dollarwert. Die Desktop-App zeigt Summen für
heute, 7 und 30 Tage.

### Multi-Account-Round-Robin

Fügen Sie mehrere Keys für denselben Anbieter hinzu (`--label work`, `--label personal`). Der Router wechselt
zwischen ihnen und verfolgt den Zustand pro Key: Cooldown, letzter Fehler, Latenz, Erfolgs- und Fehlerzahlen.

<a id="quota-tracking"></a>

### Quota-Tracking

Die Seite **Quota** zeigt, wie viel jeder Anbieter-Key und jeder Hub-Key verbraucht hat und wann er zurückgesetzt
wird, mit einer Warnung bei 80 %. Die Zahlen stammen aus den Rate-Limit-Headern, die Anbieter ohnehin senden (OpenAI,
Anthropic, Groq und andere OpenAI-artige APIs, OpenRouter bei `429`), aus den Key-Info-Endpoints von OpenRouter und
DeepSeek, wenn Sie sie einschalten, oder aus Limits, die Sie selbst eintragen (Requests, Tokens oder Dollar pro Tag
oder Monat, mit Reset-Stunde, -Tag und Zeitzone), vom Hub mitgezählt. Ein erschöpfter Key wird bis zum Reset
übersprungen. Der Hub verbraucht nie einen Request, um die Quota zu prüfen, und liest nie Abo-Tokens.
Details: [docs/quota.md](../../docs/quota.md).

<a id="combo-models"></a>

### Combo-Modelle

Geben Sie Ihrem eigenen Modell einen Namen, etwa `my-coder`, und hinterlegen Sie eine geordnete Liste von
`provider/model`-Zielen mit der Strategie Fallback, gewichtetes Round-Robin oder günstigstes zuerst. Jeder Client kann
es über `/v1` aufrufen, es erscheint in `/v1/models`, und die Modell-Allowlists von Hub-Keys gelten auch für seine Ziele.

```sh
9aihub combo add my-coder anthropic/claude-sonnet-5-5 openai/gpt-6.2-sol
```

Verwalten Sie Combos auf der Seite **Combos** (Reihenfolge per Drag & Drop, testen, welches Ziel antwortet) oder mit
`9aihub combo add|list|rm|test`. Details: [docs/combos.md](../../docs/combos.md).

<a id="free-model--price-updates"></a>

### Kostenlose Modell- und Preis-Updates

Neue Modelle, Preisänderungen, Kontextfenster und Gratis-Kontingente erreichen Ihren Hub am Tag des Merges, ohne
Upgrade. Andere Router verkaufen das als Abo; hier ist es kostenlos. Jede Änderung in [`providers/`](../../providers/)
wird zu einem signierten Katalog gebaut; der Hub prüft ihn einmal täglich, verifiziert die Ed25519-Signatur, lehnt
ältere oder zu große Dateien ab und behält offline die letzte gültige Kopie. Aktualisiert werden nur Daten: Endpoint
und Authentifizierung eines Anbieters, den Sie schon nutzen, ändern sich nie, und Ihre eigenen Provider-Dateien haben
immer Vorrang. Der Request ist anonym (keine IDs, keine Telemetrie). Abschalten mit `[catalog] auto_update = false`;
Version und **Check now** finden Sie unter **Settings → Model catalog** und in `9aihub catalog status|update`. Die
Prüfung läuft nur in Builds, die den öffentlichen Schlüssel des Katalogs enthalten; bis die Maintainer ihn
veröffentlichen ([Einrichtung für Maintainer](../../docs/catalog.md#maintainer-setup-one-time)), sendet der Hub keinen
Request und nutzt die im Binary enthaltenen Daten. Details: [docs/catalog.md](../../docs/catalog.md).

### Budgets

Setzen Sie `daily_budget_usd` für eine beliebige Stufe. Sobald die heutigen Ausgaben dieser Stufe das Limit erreichen, wird die Stufe
bis zum nächsten Tag übersprungen (und der Routing-Grund sagt das auch).

### Desktop-App

Eine Tray-App auf Basis von Tauri 2 (React + TypeScript), in der der Router im selben Prozess läuft: Übersicht, Live-Anfragestrom
mit Routing-Gründen, Anbieter und Keys, Profile, Client-Verbindung per Klick, Einstellungen
und eine ⌘K-Befehlspalette. Schließen Sie das Fenster, läuft der Router im Tray weiter.

![Live-Anfragen](../../docs/images/live.png)

Details: [docs/desktop.md](../../docs/desktop.md).

### Web-Dashboard und schreibgeschütztes Teilen

`9aihub serve` stellt das Dashboard auch unter `http://127.0.0.1:31391/` bereit. `9aihub share` gibt einen
**Nur-Lesen-Link** für Ihr Handy oder einen anderen Rechner aus: Live-Verkehr, Nutzung und Anbieterzustand, aber keine
Keys, Prompts oder Einstellungen. Mit `--tunnel cloudflare` oder `--tunnel tailscale` erreichen Sie es aus einem anderen
Netzwerk (mit Tools, die Sie bereits installiert haben; nichts ist gebündelt). Widerrufen Sie den Zugriff jederzeit mit
`9aihub share --revoke`. Details: [docs/remote-dashboard.md](../../docs/remote-dashboard.md).

<a id="remote-access-accounts-and-hub-keys"></a>

### Fernzugriff, Konten und Hub-Keys

Nutzen Sie den Hub von überall unter Ihrer eigenen Domain (`https://hub.example.com`). Fügen Sie unter
**Settings › Public access** einen Cloudflare-API-Token ein, wählen Sie Zone und Subdomain, und der Hub richtet einen
Cloudflare Tunnel samt DNS-Eintrag ein. Er startet Ihr installiertes `cloudflared`; nichts ist mitgeliefert. Keine
Domain? Dann ein schneller `trycloudflare.com`-Tunnel. Öffentlicher Zugriff ist standardmäßig aus, und auf dem
öffentlichen Hostnamen ist nichts anonym zugänglich:

- **Konten.** Der Owner bekommt nach der Anmeldung (argon2id-Passwort plus optionale TOTP-2FA) das volle Dashboard.
  Basiskonten, die Sie anlegen, sehen die Nutzung ihrer eigenen Keys und können über ihre Keys chatten.
- **Hub-Keys** (`sk-hub-u-…`). Jede Person und jedes Tool bekommt einen eigenen Key mit täglichen und monatlichen
  Token-Limits, USD-Limits, Requests pro Minute, Modell-Globs und Ablaufdatum. Über dem Limit bekommt ein Request
  `429` oder `403` im Fehlerformat des Clients, mit Angabe des Limits und des Reset-Zeitpunkts. Keys werden als Hash
  gespeichert, einmal angezeigt und sofort widerrufen.
- **Audit-Log** von Anmeldungen, fehlgeschlagenen Anmeldungen sowie Änderungen an Keys, Nutzern und Konfiguration,
  mit der IP des Clients.

Details: [docs/remote-access.md](../../docs/remote-access.md).

<a id="run-it-for-your-team-vps--docker"></a>

### Für Ihr Team betreiben (VPS / Docker)

Ein Hub für die ganze Firma: Der Admin hinterlegt die API-Keys, die die Firma bezahlt, und jede Mitarbeiterin und
jeder Mitarbeiter bekommt ein Konto und einen eigenen Hub-Key mit Limits für Tokens, USD, Rate und Modelle. Der
**Servermodus** behandelt jeden Request als öffentlich: Owner-Anmeldung (+ 2FA) fürs Dashboard, Hub-Keys für `/v1`,
kein Admin-Token über HTTP und keine CLI Bridge (Abos sind persönlich). Anbieter-Keys werden verschlüsselt gespeichert,
mit einem Schlüssel, den Sie außerhalb des Daten-Volumes aufbewahren. Auf einem Server überspringt `hub/free` die
Test-Keys von NVIDIA NIM und Cohere, weil deren Testbedingungen die eigene Evaluierung des Key-Inhabers abdecken,
nicht einen geteilten Firmen-Hub (der Admin kann sie wieder zulassen).

```sh
git clone https://github.com/modoro-digital/9AiHub.git && cd 9AiHub/deploy
cp .env.example .env                                  # HUB_DOMAIN=hub.example.com
mkdir -p secrets && openssl rand -hex 32 > secrets/9aihub_secrets_key
sudo chown 10001:10001 secrets/9aihub_secrets_key && sudo chmod 400 secrets/9aihub_secrets_key
docker compose up -d                                  # 9AIHub + Caddy (automatic HTTPS)
docker compose exec 9aihub 9aihub user add admin --owner
```

Die Compose-Datei zieht `ghcr.io/modoro-digital/9aihub` (linux/amd64 und linux/arm64; eine Version pinnen Sie mit
`NINEAIHUB_VERSION=0.3.0` in `deploy/.env`). Das Image wird vom Release-Workflow gepusht und erscheint daher kurz nach
den Release-Dateien. Um es aus diesem Checkout zu bauen, kommentieren Sie die Zeile `build:` in
`deploy/docker-compose.yml` ein.

Melden Sie sich dann unter `https://hub.example.com` an. Ohne Docker: `9aihub serve --server --public-url
https://hub.example.com` hinter einem beliebigen TLS-Reverse-Proxy, mit der systemd-Unit aus
[`deploy/9aihub.service`](../../deploy/9aihub.service). Backups, Upgrades, Schlüsselrotation und Firewall:
[docs/server-mode.md](../../docs/server-mode.md).

<a id="supported-tools"></a>

## Unterstützte Tools

| Client | Einrichtung | Wie |
|---|---|---|
| **Claude Code** | Automatisch + Modell-Mapping | Setzt `ANTHROPIC_BASE_URL` und `ANTHROPIC_AUTH_TOKEN` in `~/.claude/settings.json`. Optional werden die Stufen Opus / Sonnet / Haiku, Subagents und das Startmodell auf ein beliebiges 9AIHub-Ziel gemappt (`9aihub connect claude-code --map opus=hub/best --map haiku=hub/cheap`). |
| **OpenCode** | Automatisch + Modell-Mapping | Fügt einen `9aihub`-Provider (`@ai-sdk/openai-compatible`), `model` und optional `small_model` zu `~/.config/opencode/opencode.json` hinzu. |
| **Qwen Code** | Automatisch + Modell-Mapping | Fügt einen Eintrag `modelProviders.openai` hinzu, wählt den OpenAI-Authentifizierungstyp und setzt `model.name` in `~/.qwen/settings.json`. |
| **Factory Droid** | Automatisch + Modell-Mapping | Fügt bis zu drei Einträge `9AIHub · <model>` zu `customModels` in `~/.factory/settings.json` hinzu. |
| **DeepSeek Harness** | Automatisch | Setzt `DEEPSEEK_BASE_URL` und `DEEPSEEK_API_KEY` in `~/.dsh/.env` (`9aihub connect dsh`). Die DeepSeek-Route spricht Anthropic Messages; `deepseek-*` per `model_map` umleiten. |
| **Cline**, **Roo Code**, **Kilo Code** | Manuell | OpenAI-Compatible-Provider mit Base-URL `http://127.0.0.1:31391/v1` und Ihrem `sk-hub-…`-Key. Diese Erweiterungen speichern Einstellungen im Editor-Speicher, daher können wir sie nicht schreiben. |
| **Continue** | Manuell | Ein `provider: openai`-Modell mit `apiBase` in `~/.continue/config.yaml`. |
| **Zed** | Manuell | `language_models.openai_compatible` in den Zed-Einstellungen; der Key kommt ins Agent Panel. |
| **Crush**, **Goose**, **Aider** | Manuell | Eigener Completions-Provider (`crushrc`), OpenAI-Provider mit `OPENAI_HOST` (`goose configure`) oder `openai-api-base` + `openai/<model>` (aider). |
| **Codex CLI** | Automatisch + Modell-Mapping | Fügt einen `[model_providers.9aihub]`-Provider mit `wire_api = "responses"` sowie `model_provider` und `model` zu `~/.codex/config.toml` hinzu. Codex spricht mit der OpenAI **Responses API** von 9AIHub (`/v1/responses`), die zu jedem Anbieter routet. |
| **Cursor** | Nicht unterstützt | Cursor ruft eigene Endpunkte von seinen eigenen Servern aus auf, daher ist ein Hub auf `127.0.0.1` für Cursor nicht erreichbar. 9AIHub ins Internet zu stellen wird weder unterstützt noch empfohlen. |

`connect` sichert die Originaldatei einmal (`<file>.9aihub.bak`), schreibt atomar, fasst keine Datei an,
die es nicht parsen kann, und protokolliert genau, was es geändert hat, damit `disconnect` nur das wiederherstellt.
Details und Quellen pro Client: [docs/clients.md](../../docs/clients.md).

Jedes andere Tool, das OpenAI Chat Completions, die OpenAI Responses API (zustandslos) oder Anthropic
Messages spricht, funktioniert ebenfalls: Richten Sie es auf
`http://127.0.0.1:31391/v1` (OpenAI) oder `http://127.0.0.1:31391` (Anthropic) mit Ihrem `sk-hub-…`-Key.

<a id="providers"></a>
<a id="supported-providers"></a>

## Unterstützte Anbieter

Erzeugt aus [`providers/*.toml`](../../providers/): 118 API- und lokale Anbieter (die drei optionalen CLI-Bridge-Einträge
stehen unter [CLI Bridge](#cli-bridge-experimental-opt-in)). Preise und Modelllisten geprüft am 2026-12-21
und 2026-12-22. Die vollständige Tabelle mit IDs, Stufen, Modellanzahl, Gratis-Kontingenten und Hinweisen steht im
[englischen README](../../README.md#providers).

- **Modell-Labs (16):** OpenAI, Anthropic, Google Gemini, xAI, Mistral, Cohere, DeepSeek, Meta, Amazon Nova, AI21, Arcee, Reflection AI, Sakana AI, poolside, WRITER, Upstage
- **Schnelle Inferenz & GPU-Clouds (28):** Groq, Cerebras, Fireworks, Together, Hyperbolic, Nebius, Chutes, SambaNova, DeepInfra, Novita, Baseten, Parasail, FriendliAI, Crusoe, GMI Cloud, Featherless, Inception, Morph, Doubleword, Tenstorrent, W&B (CoreWeave), Prime Intellect, NEAR AI, Phala, Tinfoil, Synthetic, Tinker, Ollama Cloud
- **Gateways & Aggregatoren (13):** OpenRouter, NVIDIA NIM, Vercel AI Gateway, Requesty, Hugging Face, AI/ML API, Kilo, LLM Gateway, OpenCode Console, Abacus.AI, Poe, Venice, Cortecs
- **Hyperscaler & Plattformen (8):** Amazon Bedrock, Azure OpenAI, Cloudflare Workers AI, Oracle OCI, Snowflake Cortex, DigitalOcean, Vultr, Hetzner
- **Europa (8):** Scaleway, OVHcloud, STACKIT, Infomaniak, evroc, Berget, Regolo, CloudFerro
- **China & Asien (22):** Qwen (Model Studio, Bailian), Z.ai / Zhipu, Moonshot Kimi (+ China), MiniMax (+ China), SiliconFlow (+ China), StepFun, Baidu Qianfan, Volcano Engine Ark, BytePlus, Tencent TokenHub, Huawei MaaS, SenseNova, Xiaomi MiMo, LongCat, Qiniu, ModelScope, Sarvam
- **Lokale Server, ohne Key (23):** Ollama, LM Studio, vLLM, llama.cpp, Jan, SGLang, LocalAI, TGI, Docker Model Runner, Xinference, LiteLLM Proxy, KoboldCpp, TabbyAPI, GPT4All, text-generation-webui, Lemonade, mistral.rs, exo, LMDeploy, llamafile, RamaLama, llama-swap, MLX LM

Ein Anbieter, der ein vorhandenes Wire-Format spricht, braucht nur eine TOML-Datei plus eine Zeile Rust in der
eingebauten Liste. Siehe [docs/adding-a-provider.md](../../docs/adding-a-provider.md).

<a id="configuration"></a>

## Konfiguration

`config.toml` wird beim ersten Start mit einem frischen lokalen Key und den eingebauten Profilen angelegt.

| OS | Konfiguration (`config.toml`, `providers/`) | Daten (`9aihub.db`) |
|---|---|---|
| Linux | `~/.config/9aihub/` | `~/.local/share/9aihub/` |
| macOS | `~/Library/Application Support/9aihub/` | ebenda |
| Windows | `%APPDATA%\9aihub\` | ebenda |

| Variable | Wirkung |
|---|---|
| `NINEAIHUB_HOME` | Legt alles (Konfiguration, Anbieter, Datenbank, Secrets-Datei) in genau dieses eine Verzeichnis |
| `NINEAIHUB_SECRETS=file` | Speichert API-Keys in einer `secrets.json` mit Rechten `0600` statt im Schlüsselbund des Betriebssystems (Headless-Server, CI) |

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

Die Liste `profiles` ersetzt die eingebauten Profile; behalten Sie also die generierten Einträge `best`/`balanced`/`cheap`,
wenn Sie sie weiter nutzen wollen. Vollständige Referenz: [docs/configuration.md](../../docs/configuration.md).

<a id="privacy--security"></a>

## Datenschutz & Sicherheit

- **Nur lokal.** Der Router bindet an `127.0.0.1` und antwortet nur auf `Host`-Namen, die auf
  diesen Rechner zeigen (Schutz vor DNS-Rebinding).
- **Zwei Secrets.** KI-Tools bekommen den Proxy-Key (`sk-hub-…`), der nur auf `/v1/*` funktioniert. Die Admin-API
  (`/api/*`: Konten, Einstellungen, Client-Konfigurationen) braucht ein separates Admin-Token
  (`sk-hub-admin-…`), das nie in Tool-Konfigurationen geschrieben wird, und sie antwortet nur auf Loopback-Anfragen
  ohne `Forwarded`/`X-Forwarded-For`-Header, ist also über Tunnel nicht erreichbar. Eine geleakte Tool-Konfiguration
  kann nicht benutzt werden, um Ihre Anbieter-Keys auszulesen oder umzuleiten.
- **Keys bleiben an ihren Endpunkt gebunden.** Wer die Base-URL eines Kontos auf einen anderen Host ändert, muss
  dessen API-Key neu eingeben.
- **Keys im Schlüsselbund des Betriebssystems** (macOS Keychain, Windows Credential Manager, Secret Service unter Linux).
  Ist kein Schlüsselbund verfügbar, landen Keys in einer `0600`-Datei und 9AIHub warnt Sie. Das beim ersten Einsatz gewählte
  Backend wird gemerkt, damit Keys nicht „verschwinden“, wenn sich die Verfügbarkeit des Schlüsselbunds ändert. Keys gelangen nie
  in SQLite oder Logs.
- **Logs nur mit Metadaten.** Das Ledger speichert Modell, Tokens, Kosten, Latenz, Status und Routing-Grund,
  nicht Ihre Prompts oder Antworten. Fehlertexte vom Anbieter werden auf 300 Zeichen gekürzt, und alles, was
  wie ein Key aussieht, wird geschwärzt.
- **Schreibgeschütztes Teilen ist Opt-in.** Das Viewer-Token (`sk-hub-view-…`) liest nur geschwärzte
  Metadaten auf `/view/api/*`, ist rate-limitiert und wird mit `9aihub share --revoke` widerrufen.
- **Der Chat bleibt auf Ihrem Rechner.** Der Chat-Bildschirm der Desktop-App speichert Unterhaltungen nur in der lokalen
  IndexedDB der App. Sie gehen an den Anbieter, mit dem Sie chatten, werden aber nie in die Logs des Hubs geschrieben
  oder über den Viewer-Link geteilt. Löschen Sie eine Unterhaltung, ist sie weg.
- **Secrets werden vor dem Versand maskiert.** Der [Secret Shield](../../docs/secret-shield.md) ersetzt API-Keys,
  Tokens, private Schlüssel, `.env`-Secrets und jeden im Hub gespeicherten Anbieter-Key durch Platzhalter, bevor ein
  Request an irgendeinen Anbieter geht, und setzt sie nur in der Antwort an Ihr lokales Tool wieder ein. Die Zuordnung
  liegt für einen Request im Speicher; Logs und Dashboard sehen nur Anzahl und Typen.
- **Außer Kontrolle geratene Agents werden gestoppt.** Der [Runaway Guard](../../docs/runaway-guard.md) warnt und
  blockiert dann eine Agent-Session, die in einer Schleife hängt oder zu viel ausgibt, im Speicher und nur anhand
  von Hashes.
- **Öffentlicher Zugriff ist Opt-in und nie anonym.** Auf dem öffentlichen Hostnamen braucht das Dashboard ein Konto
  (Cookies mit `Secure; HttpOnly; SameSite=Strict`, CSRF-Tokens, Rate Limit und Sperre bei der Anmeldung) und `/v1/*`
  einen Hub-Key. Der Admin-Token wird dort abgelehnt.
- **Keine Telemetrie.** 9AIHub spricht nur mit den Anbietern, die Sie konfigurieren: keine Analytics, keine
  Crash-Reports. Die einzige Ausnahme ist die abschaltbare Prüfung des [Modellkatalogs](../../docs/catalog.md): einmal
  täglich ein anonymer `GET` einer öffentlichen, signierten Datei auf GitHub (keine Kennungen, nur
  `User-Agent: 9aihub/<version>`). Abschalten mit `[catalog] auto_update = false`.

Eine Schwachstelle gefunden? Siehe [SECURITY.md](../../SECURITY.md).

<a id="subscriptions--terms-of-service"></a>

## Abonnements & Nutzungsbedingungen

9AIHub **liest, speichert oder proxyt niemals OAuth-Tokens von Abonnements** (Claude Pro/Max, ChatGPT Plus
und Ähnliches). Es arbeitet mit **offiziellen API-Keys** des jeweiligen Anbieters.

Verbraucher-Abonnements sind für die eigenen Apps des Anbieters lizenziert. Anthropic etwa erlaubt Drittanbieter-Tools
nicht, Anfragen über Zugangsdaten der Free-, Pro- oder Max-Pläne zu routen oder als Vermittler für
Claude.ai-Session-Tokens aufzutreten. Siehe Anthropics
[Seite zu Claude Code legal and compliance](https://code.claude.com/docs/en/legal-and-compliance).
Ihr Abo-Token durch einen Proxy zu schleusen würde Ihr Konto gefährden, deshalb bauen wir das nicht.

<a id="cli-bridge-experimental-opt-in"></a>

### CLI Bridge (experimentell, Opt-in)

Die *CLI Bridge* startet **Ihre eigene installierte, unveränderte offizielle CLI** (Claude Code `claude -p`,
`codex exec`, Gemini CLI), die sich über den Login des Anbieters anmeldet. 9AIHub startet die CLI nur als
Unterprozess in einem leeren temporären Ordner, mit abgeschalteten oder eingeschränkten CLI-eigenen Tools. Die
Zugangsdaten-Dateien der CLI liest es nie.

```sh
claude login                      # the vendor's own sign-in, once
9aihub bridge test claude-cli
9aihub bridge enable claude-cli   # then use hub/subscription or claude-cli/default
```

Die Einschränkungen im Klartext: nur Text (Requests mit Client-Tools umgehen die Bridge standardmäßig), ein paar Sekunden
Startzeit pro Request, jede CLI fügt ihren eigenen System-Prompt hinzu, nur lokale Requests, standardmäßig zwei
gleichzeitige Läufe pro CLI, und die Kosten erscheinen als $0 "subscription". **Sie startet Ihre offizielle CLI; für
die Bedingungen Ihres Anbieters sind Sie verantwortlich, und gedacht ist sie für persönliche, interaktive Nutzung.**
Details: [docs/cli-bridge.md](../../docs/cli-bridge.md).

<a id="roadmap"></a>

## Roadmap

**Als Nächstes**
- **Automatisches Umrouten bei Kontextüberlauf** auf ein Modell mit größerem Kontext
- **Signierte Desktop-Builds** (macOS-Notarisierung, Windows-Codesignatur), danach ein Homebrew-Cask für die Desktop-App

Nicht geplant: per Web-Scraping „kostenlose“ Anbieter, MITM-Abfangen, Wiederverwendung von Abo-Tokens, Bild-/Audio-Endpoints.

<a id="faq"></a>

## Häufige Fragen

### Ist 9AIHub kostenlos und Open Source?

Ja. Der Code steht unter MIT-Lizenz und liegt auf GitHub. 9AIHub selbst kostet nichts: Sie zahlen die Anbieter
direkt für das, was Sie mit Ihren eigenen API-Keys nutzen, oder Sie verwenden kostenlose Tarife (Cohere, NVIDIA NIM) und
lokale Modelle über Ollama.

### Schickt es meine Prompts irgendwohin außer zum gewählten Anbieter?

Nein. Es gibt keinen 9AIHub-Server dazwischen. Der Router läuft auf Ihrem Rechner, bindet an `127.0.0.1` und schickt
jeden Request direkt an den Anbieter, den Ihr Profil auswählt. Es gibt keine Telemetrie, und das Ledger speichert nur
Metadaten, nie Prompts oder Antworten. Ein Prompt an einen Cloud-Anbieter verlässt Ihren Rechner natürlich, weil der
Anbieter ihn lesen muss, aber API-Keys und Tokens darin maskiert vorher der [Secret Shield](../../docs/secret-shield.md).
Routen Sie zu Ollama, wenn alles lokal bleiben soll. Siehe [Datenschutz & Sicherheit](#privacy--security).

### Welche Tools funktionieren?

Claude Code, Codex CLI, OpenCode, Qwen Code, Factory Droid und DeepSeek Harness verbinden sich automatisch. Cline, Roo
Code, Kilo Code, Continue, Zed, Crush, Goose und Aider brauchen ein paar manuelle Schritte, die 9AIHub für Sie
ausgibt. Jedes andere Tool, das OpenAI Chat Completions, die OpenAI Responses API oder Anthropic
Messages spricht, funktioniert ebenfalls. Cursor nicht, weil es eigene Endpunkte von seinen Servern aus aufruft.
Siehe [Unterstützte Tools](#supported-tools).

### Kann ich mein Claude- oder ChatGPT-Abo nutzen?

Nicht über dessen Tokens. 9AIHub arbeitet mit offiziellen API-Keys und liest, speichert oder proxyt nie OAuth-Tokens
von Abos. Die experimentelle, optionale [CLI Bridge](#cli-bridge-experimental-opt-in) steuert stattdessen Ihre eigene
installierte offizielle CLI. Ansonsten nutzen Sie API-Keys, Gratis-Kontingente oder lokale Modelle. Siehe
[Abonnements & Nutzungsbedingungen](#subscriptions--terms-of-service).

### Kann sich mein Team einen Hub teilen?

Ja. Betreiben Sie ihn auf einem VPS im [Servermodus](#run-it-for-your-team-vps--docker): Der Admin hinterlegt die
API-Keys, die die Firma bezahlt, und gibt jeder Person ein Konto und einen Hub-Key mit eigenen Limits für Tokens, USD,
Rate und Modelle, inklusive Audit-Log. Teilen Sie auf diese Weise API-Keys, keine persönlichen Abos: Claude Pro/Max,
ChatGPT Plus und ähnliche Pläne gelten pro Person, deshalb ist die CLI Bridge im Servermodus aus.

### Warum Rust?

Ein Router steht den ganzen Tag vor jeder Ihrer Anfragen, also sollte er klein, berechenbar und
sicher sein. Rust liefert uns ein einziges natives Binary von ~15 MB, das im Leerlauf etwa 26 MB RAM braucht, keine
Node- oder Docker-Laufzeit benötigt und `unsafe`-Code in jedem Crate verbietet. Derselbe Kern läuft in der Desktop-App.

### Was ist der Unterschied zum direkten Aufruf der Anbieter?

Sie haben einen Endpunkt und einen lokalen Key für alle Tools statt einer Konfiguration pro Tool und Anbieter.
Dazu kommen: Fallback über Stufen, Anbieter und Keys, bevor das erste Byte gestreamt wird, Squeeze
gegen verrauschte Tool-Ausgaben, ein Einsparungs-Ledger mit den Kosten jeder Anfrage, Tagesbudgets pro Stufe und ein
Routing-Grund für jede Anfrage.

### Kann ich es komplett lokal betreiben?

Ja. Ollama ist ein eingebauter Anbieter, der keinen Key braucht, und die Profile `hub/balanced` und `hub/cheap`
enden bereits mit einer `local`-Stufe. Legen Sie ein Profil an, das nur Ollama anspricht, und keine Anfrage
verlässt Ihren Rechner.

### Sind die Desktop-Builds signiert?

Noch nicht. Ihr Betriebssystem warnt beim ersten Öffnen; folgen Sie
[Die unsignierte Desktop-App öffnen](#opening-the-unsigned-desktop-app), prüfen Sie die SHA-256-Prüfsumme oder nutzen Sie
stattdessen die CLI und das Browser-Dashboard.

<a id="contributing"></a>

## Mitwirken

Der schnellste Weg zu helfen: **einen Anbieter hinzufügen oder einen Modellpreis korrigieren. Das ist ein TOML-Pull-Request.**
Starten Sie mit [docs/adding-a-provider.md](../../docs/adding-a-provider.md) und [CONTRIBUTING.md](../../CONTRIBUTING.md).

Dokumentation (auf Englisch): [Getting started](../../docs/getting-started.md) · [Configuration](../../docs/configuration.md) ·
[Profiles & routing](../../docs/profiles-and-routing.md) · [Squeeze](../../docs/squeeze.md) ·
[Clients](../../docs/clients.md) · [Desktop app](../../docs/desktop.md) · [Remote dashboard](../../docs/remote-dashboard.md) ·
[Architecture](../../docs/architecture.md) · [Admin API](../../docs/admin-api.md) · [Changelog](../../CHANGELOG.md)

<a id="license"></a>

## Lizenz

[MIT](../../LICENSE). Lizenzen von Drittanbietern siehe [NOTICE](../../NOTICE).
