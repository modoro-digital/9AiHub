<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../../docs/images/brand/logo-b-lockup-dark-bg.png">
  <img alt="9AIHub" src="../../docs/images/brand/logo-b-lockup-light-bg.png" width="360">
</picture>

**El router de IA que de verdad puedes usar en el trabajo.**

**Hecho en Rust 🦀.** Un único endpoint local para Claude Code, Codex, Cline, OpenCode y más.

Un solo binario nativo de ~15 MB, seguro en memoria, con unos 26 MB de RAM en reposo. Sin Node, sin Docker.<br>
Fallback inteligente, varias claves por proveedor, enrutamiento explicable y menos tokens gastados en salida ruidosa de herramientas.

[![CI](https://github.com/modoro-digital/9AiHub/actions/workflows/ci.yml/badge.svg)](https://github.com/modoro-digital/9AiHub/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/modoro-digital/9AiHub?include_prereleases&sort=semver)](https://github.com/modoro-digital/9AiHub/releases)
[![Downloads](https://img.shields.io/github/downloads/modoro-digital/9AiHub/total)](https://github.com/modoro-digital/9AiHub/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](../../LICENSE)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-dea584?logo=rust&logoColor=white)](https://www.rust-lang.org)
[![Platforms](https://img.shields.io/badge/platform-macOS%20%C2%B7%20Windows%20%C2%B7%20Linux-lightgrey)](https://github.com/modoro-digital/9AiHub/releases)
[![GitHub stars](https://img.shields.io/github/stars/modoro-digital/9AiHub?style=social)](https://github.com/modoro-digital/9AiHub/stargazers)

[Inicio rápido](#quick-start) · [Funciones](#features) · [Herramientas compatibles](#supported-tools) · [Proveedores](#providers) · [FAQ](#faq) · [Changelog](../../CHANGELOG.md)

[🇬🇧 English](../../README.md) · [🇨🇳 简体中文](README.zh-CN.md) · [🇯🇵 日本語](README.ja.md) · [🇰🇷 한국어](README.ko.md) · 🇪🇸 **Español** · [🇧🇷 Português (Brasil)](README.pt-BR.md) · [🇷🇺 Русский](README.ru.md) · [🇩🇪 Deutsch](README.de.md) · [🇫🇷 Français](README.fr.md) · [🇻🇳 Tiếng Việt](README.vi.md) · [🇮🇩 Bahasa Indonesia](README.id.md)

> Esta traducción cubre la descarga v0.2.0. Para lo nuevo en `main` (118 proveedores, niveles gratuitos, seguimiento de cuota, modelos combo, cuentas y claves del hub, hub de equipo en un VPS, CLI Bridge) consulta el [README en inglés](../../README.md).

![App de escritorio de 9AIHub: resumen](../../docs/images/overview.png)

</div>

> [!NOTE]
> Esta traducción puede ir por detrás del README en inglés, que es la fuente de verdad. Las mejoras mediante pull request son bienvenidas.

> **Estado: v0.2.** El router, la CLI y la app de escritorio funcionan de punta a punta con claves de API de 22 proveedores
> y 13 herramientas de programación. Es software temprano: espera asperezas y posibles cambios de configuración antes de la 1.0.
> Los errores y las ideas son bienvenidos en [Issues](https://github.com/modoro-digital/9AiHub/issues).

---

<a id="why-9aihub"></a>

## Por qué 9AIHub

Usas Claude Code en una terminal, OpenCode en otra y Cline en tu editor. Cada uno quiere su propia clave,
su propia base URL y su propio archivo de configuración. Cuando una clave choca con un rate limit, tu agente se queda parado.
Cuando quieres saber cuánto cuesta todo esto, abres cinco paneles.

| El problema | Qué hace 9AIHub |
|---|---|
| Cada herramienta se configura por separado | `9aihub connect claude-code` escribe la configuración por ti, con copia de seguridad. `9aihub disconnect` la deja como estaba. |
| Un 429 y tu agente se detiene | Los **perfiles** hacen fallback entre niveles y proveedores antes de que el primer byte llegue a tu herramienta. |
| "¿Por qué usó *ese* modelo?" | Cada petición registra **por qué** se enrutó adonde se enrutó: qué candidatos se saltaron y el motivo. |
| Varias claves para un proveedor | Round-robin **multicuenta** con enfriamiento por clave. Una clave limitada descansa; las demás siguen trabajando. |
| Los agentes pegan `git diff`, logs de tests y de build enormes en el contexto | **Squeeze** comprime la salida ruidosa de las herramientas antes de enviarla. Nunca toca las lecturas de archivos. |
| No sabes cuánto gastas | Un **registro de ahorro** lleva la cuenta de tokens, coste y lo que ahorró Squeeze, por petición y por día. |
| Gasto descontrolado | **Presupuestos diarios** por nivel. Cuando un nivel llega a su tope, el enrutamiento pasa al siguiente. |

La velocidad del proxy no es el argumento de venta. La latencia la pone el modelo, no el router. Lo que importa
es configurar con un comando, un enrutamiento que puedes explicar y costes que puedes ver.

<a id="how-it-works"></a>

## Cómo funciona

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

1. Tu herramienta envía una petición normal de OpenAI Chat Completions, OpenAI Responses o Anthropic Messages.
2. 9AIHub la decodifica a un formato interno único, aplica Squeeze a los resultados de herramientas y elige una lista
   ordenada de candidatos según tu perfil.
3. Traduce la petición al wire format del proveedor (OpenAI, Anthropic o Gemini), devuelve la respuesta en streaming
   en el formato *de tu herramienta* y guarda metadatos en un registro SQLite local.

<a id="quick-start"></a>

## Inicio rápido

### 1. Instalación

```bash
# From source (Rust 1.85+; on Debian/Ubuntu first: sudo apt-get install pkg-config libdbus-1-dev)
cargo install --locked --git https://github.com/modoro-digital/9AiHub nineaihub
```

- **Binarios precompilados** para Linux (x86_64, aarch64), macOS (Intel, Apple Silicon) y Windows (x86_64),
  adjuntos a cada [GitHub Release](https://github.com/modoro-digital/9AiHub/releases) con sumas SHA-256.
- Los instaladores de la **app de escritorio** (`.dmg`, `.msi`/`.exe`, `.AppImage`/`.deb`) están en la misma página de release.
  Por ahora no están firmados.
- **Homebrew** (macOS, Linux): `brew install modoro-digital/tap/9aihub` (CLI con el panel incluido; la app de escritorio aún no tiene cask porque no está firmada).

<a id="opening-the-unsigned-desktop-app"></a>

#### Abrir la app de escritorio sin firmar

Las builds de escritorio todavía no tienen firma de código, así que tu sistema operativo avisará la primera vez que las abras.
Si quieres asegurarte de que el archivo es nuestro, verifica antes la suma SHA-256 de la página de release.

- **macOS:** abre el `.dmg`, arrastra 9AIHub a Aplicaciones y ábrelo una vez; macOS lo bloqueará.
  Ve a **Ajustes del Sistema → Privacidad y seguridad**, desplázate y pulsa **Abrir igualmente**; luego confirma.
  (Desde macOS 15 Sequoia, clic derecho → Abrir ya no funciona con apps sin firmar.)
  Si macOS dice que la app "está dañada", ejecuta `xattr -dr com.apple.quarantine /Applications/9AIHub.app` una vez.
- **Windows:** SmartScreen muestra "Windows protected your PC". Haz clic en **More info** y luego en **Run anyway**.
- **Linux:** `chmod +x 9AIHub_*.AppImage` y ejecútalo, o instala el `.deb`.

¿Prefieres no ejecutar apps sin firmar? Usa la CLI (`cargo install` de arriba) y abre el panel
en tu navegador en `http://127.0.0.1:31391/`.

### 2. Ejecútalo, añade una clave, conecta tu herramienta

```bash
9aihub                                          # start the router on http://127.0.0.1:31391
echo "$ANTHROPIC_API_KEY" | 9aihub add-key anthropic   # key is read from stdin, stored in your OS keychain
9aihub connect claude-code                      # point Claude Code at 9AIHub (backup + reversible)
```

Reinicia `claude`, ejecuta `/status` y deberías ver la base URL de 9AIHub. Eso es todo.
Añade más claves (`openai`, `gemini`, `openrouter`, `deepseek`) y el perfil por defecto `hub/balanced`
empezará a usarlas como fallback.

Guía completa: [docs/getting-started.md](../../docs/getting-started.md).

<a id="cli-at-a-glance"></a>

### La CLI de un vistazo

| Comando | Qué hace |
|---|---|
| `9aihub` / `9aihub serve [--host H] [--port P]` | Ejecuta el router (comando por defecto) |
| `9aihub connect <client>` | Configura un cliente para usar 9AIHub (clientes automáticos) o imprime los pasos manuales exactos |
| `9aihub disconnect <client>` | Quita solo lo que escribió 9AIHub y restaura los valores sobrescritos |
| `9aihub clients` | Lista los clientes compatibles: detectados, conectados, automáticos o manuales |
| `9aihub status` | Muestra si el router está en marcha, su dirección y los números de hoy |
| `9aihub key [--show]` | Imprime tu clave de cliente local `sk-hub-…` (enmascarada salvo con `--show`) |
| `9aihub add-key <provider> [--label L] [--base-url URL]` | Añade una cuenta de proveedor; la clave se lee de stdin (o se pide) |
| `9aihub providers` | Lista los proveedores y tus cuentas configuradas |
| `9aihub doctor [--network]` | Revisa configuración, puerto, base de datos, secretos y la configuración de clientes; `--network` además envía una pequeña petición de prueba por cuenta |

<a id="features"></a>

## Funciones

### Perfiles: elige una estrategia, no un modelo

Envía el nombre de modelo `hub/<profile>` y 9AIHub recorre en orden los niveles del perfil. Dentro de un nivel,
los targets se prueban en orden y las cuentas de cada proveedor se rotan en round-robin. Envía un nombre concreto
(`anthropic/claude-sonnet-5-5`, o simplemente `claude-sonnet-5-5`) para saltarte los perfiles.

**`hub/best`**: los modelos más potentes primero; solo hace fallback si algo falla.

| Nivel | Targets |
|---|---|
| frontier | Claude Fable 5.2, GPT-6.3 Astra, Gemini 4 Carbon (directo y luego vía OpenRouter) |
| strong | Claude Opus 5.5, Gemini 4 Argon, Claude Opus 5.5 vía OpenRouter |

**`hub/balanced`** (por defecto): modelos medianos potentes, luego proveedores baratos, luego local.

| Nivel | Targets |
|---|---|
| primary | Claude Sonnet 5.5, GPT-6.2 Sol, Gemini Helium (directo y luego vía OpenRouter) |
| cheap | DeepSeek V4 Pro, DeepSeek V4.1 Flash (directo y luego OpenRouter), Gemini 3.8 Flash, Claude Haiku 5.5, GPT-6 Luna, … |
| local | Ollama `qwen3-coder`, `qwen3.5` |

**`hub/cheap`**: primero los modelos capaces más baratos, luego local.

| Nivel | Targets |
|---|---|
| cheap | DeepSeek V4.1 Flash, Claude Haiku 5.5, GPT-6 Luna, Gemini 3.5 Flash-Lite, DeepSeek V4 Pro (directo y vía OpenRouter) |
| local | Ollama `qwen3-coder`, `qwen3.5` |

Los perfiles son configuración simple: edítalos, añade los tuyos y fija un presupuesto diario por nivel.
Detalles: [docs/profiles-and-routing.md](../../docs/profiles-and-routing.md).

### Enrutamiento explicable

Cada petición del log lleva un motivo de enrutamiento, por ejemplo:

```
model_map 'claude-*' → hub/balanced; balanced/cheap #2: deepseek/deepseek-flash via 'personal'
(skipped: anthropic key 'work' cooling down 42s for claude-sonnet-5-5, openai/gpt-6.2-sol: no enabled openai account, …)
```

Los errores se clasifican antes de decidir qué hacer. Los fallos de autenticación y de cuota enfrían **esa clave**;
los rate limits aplican backoff a **esa clave y ese modelo**; los 5xx y los timeouts reciben un enfriamiento corto; una petición
incorrecta se te devuelve tal cual y nunca enfría una clave sana. El fallback solo ocurre antes de que se emita el primer
token, así que nunca recibes media respuesta de un modelo y la otra mitad de otro.

### Squeeze: salida de herramientas más pequeña, la misma señal

Los agentes de programación pegan la salida en bruto de los comandos en el contexto: 300 líneas de tests que pasan, el progreso
de `npm install`, listados recursivos, diffs gigantes. Squeeze reescribe esos resultados antes de enviarlos al proveedor:
quita ANSI y redibujados de progreso, conserva los tests que fallan y descarta los que pasan, resume
listados, deduplica líneas de build repetidas y recorta la salida demasiado larga a cabeza + cola.

En nuestros 10 fixtures reales grabados (cargo/pytest/go test, cargo build, npm install, git
diff/status/log, `ls -R`, `rg`), Squeeze reduce el texto de los resultados de herramientas un **82,6%** en total (del 64%
al 99,6% por fixture; `git diff` un 32%). Esos fixtures son ruidosos a propósito. Una sesión real también
lleva prompts de sistema, código y lecturas de archivos que Squeeze nunca toca, así que **espera mucho menos por
sesión: el objetivo de diseño es aproximadamente entre un 20 y un 40% menos de tokens de entrada en sesiones de agente con muchas herramientas.**
Aún no hemos medido sesiones completas; toma ese rango como un objetivo, no como una medición.

Squeeze **nunca** modifica herramientas de lectura de archivos (`Read`, `read_file`, `view`, …) ni comandos del estilo
`cat`/`head`/`sed`, porque la siguiente llamada Edit de tu agente debe coincidir exactamente con esos bytes. Los errores cortos
(menos de 4.000 caracteres) pasan intactos. La salida nunca se alarga.
Detalles: [docs/squeeze.md](../../docs/squeeze.md).

### Registro de ahorro

Cada petición registra tokens de entrada y salida, lecturas y escrituras de caché, coste (según los precios TOML del proveedor),
tokens ahorrados por Squeeze y el valor en dólares de ese ahorro. La app de escritorio muestra totales de
hoy, 7 y 30 días.

### Round-robin multicuenta

Añade varias claves para el mismo proveedor (`--label work`, `--label personal`). El router rota
entre ellas y sigue el estado de cada clave: enfriamiento, último error, latencia, éxitos y fallos.

### Presupuestos

Pon `daily_budget_usd` en cualquier nivel. Cuando el gasto de hoy en ese nivel llega al tope, el nivel se
salta (y el motivo de enrutamiento lo indica) hasta el día siguiente.

### App de escritorio

Una app de bandeja con Tauri 2 (React + TypeScript) con el router corriendo dentro del proceso: resumen, flujo de peticiones
en vivo con motivos de enrutamiento, proveedores y claves, perfiles, conexión de clientes en un clic, ajustes
y una paleta de comandos ⌘K. Al cerrar la ventana, el router sigue corriendo en la bandeja.

![Peticiones en vivo](../../docs/images/live.png)

Detalles: [docs/desktop.md](../../docs/desktop.md).

### Panel web y compartir en solo lectura

`9aihub serve` también sirve el panel en `http://127.0.0.1:31391/`. `9aihub share` imprime un
**enlace de solo lectura** para tu móvil u otro ordenador: flujo en vivo, uso y estado de proveedores, pero sin
claves, prompts ni ajustes. Añade `--tunnel cloudflare` o `--tunnel tailscale` para acceder desde otra
red (con herramientas que ya tengas instaladas; no se incluye nada). Revócalo cuando quieras con
`9aihub share --revoke`. Detalles: [docs/remote-dashboard.md](../../docs/remote-dashboard.md).

<a id="supported-tools"></a>

## Herramientas compatibles

| Cliente | Configuración | Cómo |
|---|---|---|
| **Claude Code** | Automática + mapeo de modelos | Define `ANTHROPIC_BASE_URL` y `ANTHROPIC_AUTH_TOKEN` en `~/.claude/settings.json`. Opcionalmente mapea los niveles Opus / Sonnet / Haiku, los subagentes y el modelo de arranque a cualquier target de 9AIHub (`9aihub connect claude-code --map opus=hub/best --map haiku=hub/cheap`). |
| **OpenCode** | Automática + mapeo de modelos | Añade un proveedor `9aihub` (`@ai-sdk/openai-compatible`), `model` y opcionalmente `small_model` a `~/.config/opencode/opencode.json`. |
| **Qwen Code** | Automática + mapeo de modelos | Añade una entrada `modelProviders.openai`, selecciona el tipo de autenticación OpenAI y define `model.name` en `~/.qwen/settings.json`. |
| **Factory Droid** | Automática + mapeo de modelos | Añade hasta tres entradas `9AIHub · <model>` a `customModels` en `~/.factory/settings.json`. |
| **Cline**, **Roo Code**, **Kilo Code** | Manual | Proveedor OpenAI Compatible con base URL `http://127.0.0.1:31391/v1` y tu clave `sk-hub-…`. Estas extensiones guardan la configuración en el almacenamiento del editor, así que no podemos escribirla. |
| **Continue** | Manual | Un modelo `provider: openai` con `apiBase` en `~/.continue/config.yaml`. |
| **Zed** | Manual | `language_models.openai_compatible` en los ajustes de Zed; la clave va en el Agent Panel. |
| **Crush**, **Goose**, **Aider** | Manual | Proveedor de completions personalizado (`crushrc`), proveedor OpenAI con `OPENAI_HOST` (`goose configure`), o `openai-api-base` + `openai/<model>` (aider). |
| **Codex CLI** | Automática + mapeo de modelos | Añade un proveedor `[model_providers.9aihub]` con `wire_api = "responses"` más `model_provider` y `model` a `~/.codex/config.toml`. Codex habla con la **Responses API** de OpenAI de 9AIHub (`/v1/responses`), que enruta a cualquier proveedor. |
| **Cursor** | No compatible | Cursor llama a los endpoints personalizados desde sus propios servidores, así que un hub en `127.0.0.1` es inalcanzable para Cursor. Exponer 9AIHub a internet no está soportado ni recomendado. |

`connect` hace una copia de seguridad del archivo original una vez (`<file>.9aihub.bak`), escribe de forma atómica, se niega a tocar
un archivo que no puede parsear y registra exactamente qué cambió para que `disconnect` restaure solo eso.
Detalles y fuentes por cliente: [docs/clients.md](../../docs/clients.md).

Cualquier otra herramienta que hable OpenAI Chat Completions, la OpenAI Responses API (sin estado) o Anthropic
Messages también funciona: apúntala a
`http://127.0.0.1:31391/v1` (OpenAI) o `http://127.0.0.1:31391` (Anthropic) con tu clave `sk-hub-…`.

<a id="providers"></a>
<a id="supported-providers"></a>

## Proveedores compatibles

Generado a partir de [`providers/*.toml`](../../providers/). Precios y listas de modelos verificados el 2026-12-21.

| Proveedor | Id | Nivel por defecto | Wire format | Modelos | Notas |
|---|---|---|---|---|---|
| Alibaba Cloud Model Studio (Qwen) | `dashscope` | cheap | `openai-chat` | 3 | Región internacional (Singapur); las claves están ligadas a la región |
| Anthropic | `anthropic` | paid | `anthropic-messages` | 4 | |
| Cerebras | `cerebras` | cheap | `openai-chat` | 3 | Límites de contexto del plan de pago |
| Chutes | `chutes` | paid | `openai-chat` | 4 | Catálogo abierto |
| Cohere | `cohere` | free | `openai-chat` | 1 | OpenAI Compatibility API; Command A+ gratis hasta los rate limits |
| DeepSeek | `deepseek` | cheap | `openai-chat` | 2 | |
| Fireworks AI | `fireworks` | paid | `openai-chat` | 4 | Catálogo abierto: cualquier ruta `accounts/<owner>/models/<model>` |
| Google Gemini | `gemini` | paid | `gemini` | 6 | |
| Groq | `groq` | cheap | `openai-chat` | 3 | |
| Hyperbolic | `hyperbolic` | paid | `openai-chat` | 5 | Catálogo abierto; tool calling documentado solo para modelos GLM |
| MiniMax | `minimax` | cheap | `anthropic-messages` | 4 | Endpoint compatible con Anthropic |
| Mistral AI | `mistral` | paid | `openai-chat` | 4 | |
| Moonshot AI (Kimi) | `moonshot` | cheap | `anthropic-messages` | 3 | Endpoint compatible con Anthropic |
| Nebius Token Factory | `nebius` | paid | `openai-chat` | 8 | Catálogo abierto |
| NVIDIA NIM (API Catalog) | `nvidia` | free | `openai-chat` | 3 | Catálogo abierto; endpoints de prueba gratuitos, sin precio por token |
| Ollama (local) | `ollama` | local | `openai-chat` | 4 | Catálogo abierto: cualquier tag de modelo descargado; sin clave |
| OpenAI | `openai` | paid | `openai-chat` | 4 | |
| OpenRouter | `openrouter` | paid | `openai-chat` | 11 | Catálogo abierto: cualquier slug `vendor/model` |
| SiliconFlow | `siliconflow` | paid | `openai-chat` | 4 | Catálogo abierto (sitio internacional) |
| Together AI | `together` | paid | `openai-chat` | 6 | Catálogo abierto |
| xAI (Grok) | `xai` | paid | `openai-chat` | 3 | Los precios se duplican para prompts de ≥200K tokens |
| Z.ai (GLM) | `zai` | cheap | `anthropic-messages` | 4 | Endpoint compatible con Anthropic |

Añadir un proveedor que hable un wire format existente es un archivo TOML más una línea de Rust en la
lista integrada. Consulta [docs/adding-a-provider.md](../../docs/adding-a-provider.md).

<a id="configuration"></a>

## Configuración

`config.toml` se crea en la primera ejecución con una clave local nueva y los perfiles integrados.

| SO | Configuración (`config.toml`, `providers/`) | Datos (`9aihub.db`) |
|---|---|---|
| Linux | `~/.config/9aihub/` | `~/.local/share/9aihub/` |
| macOS | `~/Library/Application Support/9aihub/` | igual |
| Windows | `%APPDATA%\9aihub\` | igual |

| Variable | Efecto |
|---|---|
| `NINEAIHUB_HOME` | Pone todo (configuración, proveedores, base de datos, archivo de secretos) en este único directorio |
| `NINEAIHUB_SECRETS=file` | Guarda las claves de API en un `secrets.json` con permisos `0600` en lugar del llavero del sistema (servidores headless, CI) |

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

La lista `profiles` reemplaza a los perfiles integrados, así que conserva las entradas generadas `best`/`balanced`/`cheap`
si aún las quieres. Referencia completa: [docs/configuration.md](../../docs/configuration.md).

<a id="privacy--security"></a>

## Privacidad y seguridad

- **Solo local.** El router escucha en `127.0.0.1` y solo responde a nombres de `Host` que apunten a
  esta máquina (defensa contra DNS rebinding).
- **Dos secretos.** Las herramientas de IA reciben la clave de proxy (`sk-hub-…`), que solo funciona en `/v1/*`. La API
  de administración (`/api/*`: cuentas, ajustes, configuración de clientes) necesita un token de administración aparte
  (`sk-hub-admin-…`) que nunca se escribe en la configuración de las herramientas, y solo responde a peticiones de loopback
  sin cabeceras `Forwarded`/`X-Forwarded-For`, así que es inalcanzable a través de túneles. Una configuración de herramienta
  filtrada no sirve para leer ni redirigir tus claves de proveedor.
- **Las claves quedan ligadas a su endpoint.** Cambiar la base URL de una cuenta a otro host exige
  volver a introducir su clave de API.
- **Claves en el llavero del sistema** (macOS Keychain, Windows Credential Manager, Secret Service en Linux).
  Si no hay llavero disponible, las claves van a un archivo `0600` y 9AIHub te avisa. El backend elegido en el
  primer uso se recuerda, para que las claves no "desaparezcan" si cambia la disponibilidad del llavero. Las claves nunca
  van a SQLite ni a los logs.
- **Logs solo con metadatos.** El registro guarda modelo, tokens, coste, latencia, estado y motivo de enrutamiento,
  no tus prompts ni las respuestas. El texto de error del proveedor se recorta a 300 caracteres y todo lo que
  parezca una clave se oculta.
- **Compartir en solo lectura es opcional.** El token de visor (`sk-hub-view-…`) solo lee metadatos ocultados
  en `/view/api/*`, tiene rate limit y se revoca con `9aihub share --revoke`.
- **El chat se queda en tu máquina.** La pantalla Chat de la app de escritorio guarda las conversaciones solo en el
  IndexedDB local de la app. Se envían al proveedor con el que chateas y nunca se escriben en los logs del hub
  ni se comparten por el enlace de visor. Borra una conversación y desaparece.
- **Sin telemetría.** 9AIHub habla con los proveedores que configuras y con nada más: sin analítica,
  sin informes de fallos, sin comprobaciones de actualización.

¿Has encontrado una vulnerabilidad? Consulta [SECURITY.md](../../SECURITY.md).

<a id="subscriptions--terms-of-service"></a>

## Suscripciones y Términos de Servicio

9AIHub **nunca lee, guarda ni hace de proxy de tokens OAuth de suscripciones** (Claude Pro/Max, ChatGPT Plus
y similares). Funciona con **claves de API oficiales** de cada proveedor.

Las suscripciones de consumo están licenciadas para las propias apps del proveedor. Anthropic, por ejemplo, no permite
que herramientas de terceros enruten peticiones con credenciales de los planes Free, Pro o Max ni que hagan de intermediarias de
tokens de sesión de Claude.ai. Consulta la
[página de Claude Code legal and compliance](https://code.claude.com/docs/en/legal-and-compliance) de Anthropic.
Pasar tu token de suscripción por un proxy pondría tu cuenta en riesgo, así que no lo construimos.

**Planeado, experimental, aún sin publicar:** un *CLI Bridge* que ejecuta **tu propia CLI oficial instalada y sin
modificar** (por ejemplo `claude -p`), que inicia sesión con el flujo del propio proveedor. 9AIHub nunca
ve la credencial. Como estas CLI son agentes con sus propias herramientas y prompts, el bridge encajará mejor
con peticiones de chat, planificación y revisión que con bucles de agente completos. Será opcional, solo local,
y llevará una nota de Términos de Servicio por proveedor.

<a id="roadmap"></a>

## Hoja de ruta

**Lo siguiente**
- **CLI Bridge** para las CLI oficiales de los proveedores (opcional, experimental)
- **Failover ante streams vacíos** y reenrutado automático a un modelo con más contexto cuando el contexto se desborda

Fuera de alcance: proveedores "gratuitos" basados en scraping web, intercepción MITM, endpoints de imagen/audio, modo servidor multiusuario.

<a id="faq"></a>

## Preguntas frecuentes

### ¿9AIHub es gratis y de código abierto?

Sí. El código tiene licencia MIT y está en GitHub. 9AIHub en sí no cuesta nada: pagas directamente a los proveedores
por lo que usas con tus propias claves de API, o usas planes gratuitos (Cohere, NVIDIA NIM) y modelos
locales con Ollama.

### ¿Envía mis prompts a algún sitio además del proveedor que elijo?

No. No hay ningún servidor de 9AIHub en medio. El router corre en tu máquina, escucha en `127.0.0.1`
y envía cada petición directamente al proveedor que elige tu perfil. No hay telemetría, y el
registro guarda solo metadatos, nunca prompts ni respuestas. Un prompt enviado a un proveedor en la nube sí
sale de tu máquina, porque ese proveedor tiene que leerlo. Enruta a Ollama si quieres que se quede en local.
Consulta [Privacidad y seguridad](#privacy--security).

### ¿Qué herramientas funcionan?

Claude Code, Codex CLI, OpenCode, Qwen Code y Factory Droid se conectan automáticamente. Cline, Roo
Code, Kilo Code, Continue, Zed, Crush, Goose y Aider necesitan unos pocos pasos manuales que 9AIHub te imprime.
Cualquier otra herramienta que hable OpenAI Chat Completions, la OpenAI Responses API o Anthropic
Messages también funciona. Cursor no, porque llama a los endpoints personalizados desde sus propios servidores.
Consulta [Herramientas compatibles](#supported-tools).

### ¿Puedo usar mi suscripción de Claude o ChatGPT?

Hoy no. 9AIHub funciona con claves de API oficiales y nunca lee, guarda ni hace de proxy de tokens OAuth
de suscripciones. Hay un *CLI Bridge* planeado que maneja tu propia CLI oficial instalada, como función experimental
y opcional, pero no está publicado. Mientras tanto, usa claves de API, planes gratuitos o modelos
locales. Consulta [Suscripciones y Términos de Servicio](#subscriptions--terms-of-service).

### ¿Por qué Rust?

Un router se pone delante de cada petición que haces durante todo el día, así que debe ser pequeño, predecible y
seguro. Rust nos da un único binario nativo de ~15 MB que en reposo usa unos 26 MB de RAM, no necesita
runtime de Node ni de Docker y prohíbe el código `unsafe` en todos los crates. El mismo núcleo corre dentro de la app de escritorio.

### ¿En qué se diferencia de llamar a los proveedores directamente?

Tienes un endpoint y una clave local para todas tus herramientas en lugar de una configuración por herramienta y proveedor.
Y además: fallback entre niveles, proveedores y claves antes de que se emita el primer byte, Squeeze
para recortar la salida ruidosa de herramientas, un registro de ahorro con el coste de cada petición, presupuestos diarios por nivel y un
motivo de enrutamiento para cada petición.

### ¿Puedo ejecutarlo todo en local?

Sí. Ollama es un proveedor integrado que no necesita clave, y los perfiles `hub/balanced` y `hub/cheap`
ya terminan con un nivel `local`. Crea un perfil que apunte solo a Ollama y ninguna petición
saldrá de tu máquina.

### ¿Las builds de escritorio están firmadas?

Todavía no. Tu sistema operativo avisará la primera vez que las abras; sigue
[Abrir la app de escritorio sin firmar](#opening-the-unsigned-desktop-app), comprueba la suma SHA-256 o usa
la CLI y el panel en el navegador.

<a id="contributing"></a>

## Contribuir

La forma más rápida de ayudar: **añadir un proveedor o corregir el precio de un modelo. Es un pull request de TOML.**
Empieza por [docs/adding-a-provider.md](../../docs/adding-a-provider.md) y [CONTRIBUTING.md](../../CONTRIBUTING.md).

Documentación (en inglés): [Getting started](../../docs/getting-started.md) · [Configuration](../../docs/configuration.md) ·
[Profiles & routing](../../docs/profiles-and-routing.md) · [Squeeze](../../docs/squeeze.md) ·
[Clients](../../docs/clients.md) · [Desktop app](../../docs/desktop.md) · [Remote dashboard](../../docs/remote-dashboard.md) ·
[Architecture](../../docs/architecture.md) · [Admin API](../../docs/admin-api.md) · [Changelog](../../CHANGELOG.md)

<a id="license"></a>

## Licencia

[MIT](../../LICENSE). Consulta [NOTICE](../../NOTICE) para las licencias de terceros.
