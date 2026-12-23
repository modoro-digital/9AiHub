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

[Schnellstart](#quick-start) · [Funktionen](#features) · [Unterstützte Tools](#supported-tools) · [Anbieter](#providers) · [FAQ](#faq) · [Changelog](../../CHANGELOG.md)

[🇬🇧 English](../../README.md) · [🇨🇳 简体中文](README.zh-CN.md) · [🇯🇵 日本語](README.ja.md) · [🇰🇷 한국어](README.ko.md) · [🇪🇸 Español](README.es.md) · [🇧🇷 Português (Brasil)](README.pt-BR.md) · [🇷🇺 Русский](README.ru.md) · 🇩🇪 **Deutsch** · [🇫🇷 Français](README.fr.md) · [🇻🇳 Tiếng Việt](README.vi.md) · [🇮🇩 Bahasa Indonesia](README.id.md)

> Diese Übersetzung beschreibt den Download v0.2.0. Neues auf `main` (118 Anbieter, Gratis-Kontingente, Quota-Tracking, Combo-Modelle, Konten und Hub-Schlüssel, Team-Hub auf einem VPS, CLI Bridge) steht im [englischen README](../../README.md).

![9AIHub-Desktop-App: Übersicht](../../docs/images/overview.png)

</div>

> [!NOTE]
> Diese Übersetzung kann hinter dem englischen README zurückliegen, das die maßgebliche Quelle ist. Verbesserungen per Pull Request sind willkommen.

> **Status: v0.2.** Router, CLI und Desktop-App funktionieren durchgängig mit API-Keys von 22 Anbietern
> und 13 Coding-Tools. Die Software ist noch jung: Rechnen Sie mit Ecken und Kanten und möglichen Konfigurationsänderungen vor 1.0.
> Bugs und Ideen sind in den [Issues](https://github.com/modoro-digital/9AiHub/issues) willkommen.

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
- **Homebrew** (macOS, Linux): `brew install modoro-digital/tap/9aihub` (CLI mit Dashboard; die Desktop-App hat noch keinen Cask, da sie nicht signiert ist).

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
| `9aihub add-key <provider> [--label L] [--base-url URL]` | Fügt ein Anbieterkonto hinzu; der Key wird von stdin gelesen (oder abgefragt) |
| `9aihub providers` | Listet Anbieter und Ihre konfigurierten Konten |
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

Profile sind schlichte Konfiguration: bearbeiten, eigene hinzufügen, ein Tagesbudget pro Stufe setzen.
Details: [docs/profiles-and-routing.md](../../docs/profiles-and-routing.md).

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

<a id="supported-tools"></a>

## Unterstützte Tools

| Client | Einrichtung | Wie |
|---|---|---|
| **Claude Code** | Automatisch + Modell-Mapping | Setzt `ANTHROPIC_BASE_URL` und `ANTHROPIC_AUTH_TOKEN` in `~/.claude/settings.json`. Optional werden die Stufen Opus / Sonnet / Haiku, Subagents und das Startmodell auf ein beliebiges 9AIHub-Ziel gemappt (`9aihub connect claude-code --map opus=hub/best --map haiku=hub/cheap`). |
| **OpenCode** | Automatisch + Modell-Mapping | Fügt einen `9aihub`-Provider (`@ai-sdk/openai-compatible`), `model` und optional `small_model` zu `~/.config/opencode/opencode.json` hinzu. |
| **Qwen Code** | Automatisch + Modell-Mapping | Fügt einen Eintrag `modelProviders.openai` hinzu, wählt den OpenAI-Authentifizierungstyp und setzt `model.name` in `~/.qwen/settings.json`. |
| **Factory Droid** | Automatisch + Modell-Mapping | Fügt bis zu drei Einträge `9AIHub · <model>` zu `customModels` in `~/.factory/settings.json` hinzu. |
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

Generiert aus [`providers/*.toml`](../../providers/). Preise und Modelllisten geprüft am 2026-12-21.

| Anbieter | Id | Standardstufe | Wire-Format | Modelle | Hinweise |
|---|---|---|---|---|---|
| Alibaba Cloud Model Studio (Qwen) | `dashscope` | cheap | `openai-chat` | 3 | Internationale Region (Singapur); Keys sind an die Region gebunden |
| Anthropic | `anthropic` | paid | `anthropic-messages` | 4 | |
| Cerebras | `cerebras` | cheap | `openai-chat` | 3 | Kontextlimits des kostenpflichtigen Tarifs |
| Chutes | `chutes` | paid | `openai-chat` | 4 | Offener Katalog |
| Cohere | `cohere` | free | `openai-chat` | 1 | OpenAI Compatibility API; Command A+ kostenlos bis zu den Rate Limits |
| DeepSeek | `deepseek` | cheap | `openai-chat` | 2 | |
| Fireworks AI | `fireworks` | paid | `openai-chat` | 4 | Offener Katalog: jeder Pfad `accounts/<owner>/models/<model>` |
| Google Gemini | `gemini` | paid | `gemini` | 6 | |
| Groq | `groq` | cheap | `openai-chat` | 3 | |
| Hyperbolic | `hyperbolic` | paid | `openai-chat` | 5 | Offener Katalog; Tool Calling nur für GLM-Modelle dokumentiert |
| MiniMax | `minimax` | cheap | `anthropic-messages` | 4 | Anthropic-kompatibler Endpunkt |
| Mistral AI | `mistral` | paid | `openai-chat` | 4 | |
| Moonshot AI (Kimi) | `moonshot` | cheap | `anthropic-messages` | 3 | Anthropic-kompatibler Endpunkt |
| Nebius Token Factory | `nebius` | paid | `openai-chat` | 8 | Offener Katalog |
| NVIDIA NIM (API Catalog) | `nvidia` | free | `openai-chat` | 3 | Offener Katalog; kostenlose Test-Endpunkte, kein Preis pro Token |
| Ollama (local) | `ollama` | local | `openai-chat` | 4 | Offener Katalog: jeder gepullte Modell-Tag; kein Key |
| OpenAI | `openai` | paid | `openai-chat` | 4 | |
| OpenRouter | `openrouter` | paid | `openai-chat` | 11 | Offener Katalog: jeder `vendor/model`-Slug |
| SiliconFlow | `siliconflow` | paid | `openai-chat` | 4 | Offener Katalog (internationale Seite) |
| Together AI | `together` | paid | `openai-chat` | 6 | Offener Katalog |
| xAI (Grok) | `xai` | paid | `openai-chat` | 3 | Preise verdoppeln sich für Prompts ab 200K Tokens |
| Z.ai (GLM) | `zai` | cheap | `anthropic-messages` | 4 | Anthropic-kompatibler Endpunkt |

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
- **Keine Telemetrie.** 9AIHub spricht mit den Anbietern, die Sie konfigurieren, und mit sonst niemandem: keine Analytics,
  kein Crash-Reporting, keine Update-Pings.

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

**Geplant, experimentell, noch nicht veröffentlicht:** eine *CLI Bridge*, die **Ihre eigene installierte, unveränderte
offizielle CLI** ausführt (zum Beispiel `claude -p`), die sich über den Anmeldeweg des Anbieters selbst anmeldet. 9AIHub sieht die
Zugangsdaten nie. Da diese CLIs Agents mit eigenen Tools und Prompts sind, eignet sich die Bridge eher für
Chat-, Planungs- und Review-Anfragen als für vollständige Agent-Schleifen. Sie wird Opt-in sein, nur lokal laufen
und einen Hinweis zu den Nutzungsbedingungen pro Anbieter enthalten.

<a id="roadmap"></a>

## Roadmap

**Als Nächstes**
- **CLI Bridge** für offizielle Anbieter-CLIs (Opt-in, experimentell)
- **Failover bei leerem Stream** und automatisches Umrouten auf ein Modell mit größerem Kontext bei Kontextüberlauf

Nicht geplant: per Web-Scraping „kostenlose“ Anbieter, MITM-Abfangen, Bild-/Audio-Endpunkte, Mehrbenutzer-Servermodus.

<a id="faq"></a>

## Häufige Fragen

### Ist 9AIHub kostenlos und Open Source?

Ja. Der Code steht unter MIT-Lizenz und liegt auf GitHub. 9AIHub selbst kostet nichts: Sie zahlen die Anbieter
direkt für das, was Sie mit Ihren eigenen API-Keys nutzen, oder Sie verwenden kostenlose Tarife (Cohere, NVIDIA NIM) und
lokale Modelle über Ollama.

### Schickt es meine Prompts irgendwohin außer zum gewählten Anbieter?

Nein. Es gibt keinen 9AIHub-Server dazwischen. Der Router läuft auf Ihrem Rechner, bindet an `127.0.0.1`
und schickt jede Anfrage direkt an den Anbieter, den Ihr Profil wählt. Es gibt keine Telemetrie, und das
Ledger speichert nur Metadaten, nie Prompts oder Antworten. Ein Prompt an einen Cloud-Anbieter verlässt
Ihren Rechner natürlich, denn der Anbieter muss ihn lesen. Routen Sie zu Ollama, wenn er lokal bleiben soll.
Siehe [Datenschutz & Sicherheit](#privacy--security).

### Welche Tools funktionieren?

Claude Code, Codex CLI, OpenCode, Qwen Code und Factory Droid verbinden sich automatisch. Cline, Roo
Code, Kilo Code, Continue, Zed, Crush, Goose und Aider brauchen ein paar manuelle Schritte, die 9AIHub für Sie
ausgibt. Jedes andere Tool, das OpenAI Chat Completions, die OpenAI Responses API oder Anthropic
Messages spricht, funktioniert ebenfalls. Cursor nicht, weil es eigene Endpunkte von seinen Servern aus aufruft.
Siehe [Unterstützte Tools](#supported-tools).

### Kann ich mein Claude- oder ChatGPT-Abo nutzen?

Derzeit nicht. 9AIHub arbeitet mit offiziellen API-Keys und liest, speichert oder proxyt nie OAuth-Tokens
von Abonnements. Eine *CLI Bridge*, die Ihre eigene installierte offizielle CLI steuert, ist als experimentelle
Opt-in-Funktion geplant, aber noch nicht veröffentlicht. Bis dahin nutzen Sie API-Keys, kostenlose Tarife oder lokale
Modelle. Siehe [Abonnements & Nutzungsbedingungen](#subscriptions--terms-of-service).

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
