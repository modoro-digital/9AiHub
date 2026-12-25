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

[Inicio rápido](#quick-start) · [Funciones](#features) · [Equipo / VPS](#run-it-for-your-team-vps--docker) · [Herramientas compatibles](#supported-tools) · [Proveedores](#providers) · [FAQ](#faq) · [Changelog](../../CHANGELOG.md)

[🇬🇧 English](../../README.md) · [🇨🇳 简体中文](README.zh-CN.md) · [🇯🇵 日本語](README.ja.md) · [🇰🇷 한국어](README.ko.md) · 🇪🇸 **Español** · [🇧🇷 Português (Brasil)](README.pt-BR.md) · [🇷🇺 Русский](README.ru.md) · [🇩🇪 Deutsch](README.de.md) · [🇫🇷 Français](README.fr.md) · [🇻🇳 Tiếng Việt](README.vi.md) · [🇮🇩 Bahasa Indonesia](README.id.md)

![App de escritorio de 9AIHub: resumen](../../docs/images/overview.png)

</div>

> [!NOTE]
> Esta traducción puede ir por detrás del README en inglés, que es la fuente de verdad. Las mejoras mediante pull request son bienvenidas.

> **Estado: v0.3.** El router, la CLI, la app de escritorio y el modo servidor funcionan de punta a punta con
> claves de API de 118 proveedores (más servidores locales) y 13 herramientas de programación. Es software
> temprano: espera asperezas y posibles cambios de configuración antes de la 1.0.
> Los bugs y las ideas son bienvenidos en [Issues](https://github.com/modoro-digital/9AiHub/issues).

**Novedades de v0.3.0:** [118 proveedores y `hub/free`](#code-for-free) ·
[cuentas, claves del hub y tu propio dominio](#remote-access-accounts-and-hub-keys) ·
[hub de equipo en un VPS (Docker + HTTPS)](#run-it-for-your-team-vps--docker) ·
[Runaway Guard](#runaway-guard-stop-agents-that-loop) · [Secret Shield](#secret-shield-keys-never-leave-your-machine) ·
[Prove](#prove-the-cheapest-model-that-can-do-your-work) · [seguimiento de cuota](#quota-tracking) ·
[modelos combo](#combo-models) · [enrutamiento que mantiene a los agentes trabajando](#routing-that-keeps-agents-working) ·
[CLI Bridge](#cli-bridge-experimental-opt-in) · Homebrew. Consulta el [changelog](../../CHANGELOG.md).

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
- **Homebrew** (macOS y Linux, la CLI con el panel incluido):
  `brew install modoro-digital/tap/9aihub`, y luego `9aihub serve` o `brew services start nineaihub`.
  Si brew dice que el tap no existe, aún no se ha publicado: mientras tanto usa los binarios precompilados.
  La app de escritorio todavía no tiene cask porque no está firmada ni notarizada
  ([detalles](../../docs/getting-started.md#homebrew)).
- **Docker** (modo servidor, para un hub compartido por el equipo): `docker pull ghcr.io/modoro-digital/9aihub:0.3.0`,
  o el archivo compose con HTTPS automático de [Ejecútalo para tu equipo](#run-it-for-your-team-vps--docker).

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
| `9aihub key create\|list\|revoke` | Claves emitidas por el hub (`sk-hub-u-…`) con límites de tokens, gasto, ritmo y modelos |
| `9aihub user add\|list\|disable\|enable\|delete\|reset-password` | Cuentas del panel web (propietario + cuentas básicas) |
| `9aihub public setup\|status\|stop` | Acceso público en tu propio dominio mediante un Cloudflare Tunnel (desactivado por defecto) |
| `9aihub add-key <provider> [--label L] [--base-url URL]` | Añade una cuenta de proveedor; la clave se lee de stdin (o se pide) |
| `9aihub providers` | Lista los proveedores y tus cuentas configuradas |
| `9aihub prove scan\|tasks\|run\|report` | Prove: repite tus propios commits con varios modelos, evaluados por tus tests (`scan` y `run --dry-run` son gratis) |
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

**`hub/free`**: solo niveles gratuitos oficiales, primero los modelos de programación gratuitos más potentes y luego los locales. Costeado a $0.

| Nivel | Destinos |
|---|---|
| free | NVIDIA Kimi K3, NVIDIA DeepSeek V4 Pro, OpenRouter GLM-5.3 `:free`, NVIDIA GLM-5.3, Gemini 3.8 Flash, Cerebras / Groq Qwen 3.8 27B, Cohere Command A+, GPT-OSS 120B (Cerebras, Groq, SambaNova), Requesty Gemma 4 31B, Gemini 3.5 Flash-Lite |
| local | Ollama `qwen3-coder`, `qwen3.5` |

Los perfiles son configuración simple: edítalos, añade los tuyos y fija un presupuesto diario por nivel.
Detalles: [docs/profiles-and-routing.md](../../docs/profiles-and-routing.md).

<a id="code-for-free"></a>

### Programa gratis

`hub/free` solo enruta a modelos incluidos en el nivel gratuito oficial de un proveedor, así que puedes usar un
agente de programación sin tarjeta. Consigue una o varias de estas claves (todas gratuitas, sin tokens de
suscripción de por medio):

| Clave | Dónde | Qué obtienes |
|---|---|---|
| NVIDIA API Catalog | [build.nvidia.com](https://build.nvidia.com) | Kimi K3, DeepSeek V4 Pro y GLM-5.3 en una prueba sin cobro por token (~40 RPM) |
| Google AI Studio | [aistudio.google.com](https://aistudio.google.com) | Gemini 3.8 Flash y 3.5 Flash-Lite con una clave sin facturación (límites diarios pequeños) |
| Cerebras | [cloud.cerebras.ai](https://cloud.cerebras.ai) | Qwen 3.8 27B y GPT-OSS 120B, alrededor de 1M de tokens/día |
| Groq | [console.groq.com](https://console.groq.com) | GPT-OSS y Qwen 3.8 27B, 100 peticiones/día por modelo |
| OpenRouter | [openrouter.ai](https://openrouter.ai) | Modelos `:free` como GLM-5.3, 50 peticiones/día (1.000 tras recargar $10) |
| Cohere | [dashboard.cohere.com](https://dashboard.cohere.com) | Command A+, gratis hasta los límites de ritmo |
| SambaNova, Requesty | [cloud.sambanova.ai](https://cloud.sambanova.ai), [app.requesty.ai](https://app.requesty.ai) | GPT-OSS 120B / Gemma 4 31B, límites diarios pequeños |

```bash
9aihub add-key nvidia        # paste the key when prompted; repeat for each provider
9aihub add-key gemini
9aihub connect claude-code --map opus=hub/free --map sonnet=hub/free --map haiku=hub/free
```

El filtro **Providers → Free tier** de la app de escritorio muestra cada nivel gratuito con sus límites y un
enlace de registro. Las peticiones enrutadas por `hub/free` se registran a $0 para los modelos gratuitos; el
mismo modelo usado de otra forma (por ejemplo `gemini/gemini-3.8-flash` directamente) conserva su precio de pago,
porque Gemini, Groq y Cerebras cobran los mismos ids de modelo en claves de pago. Los niveles gratuitos cambian a
menudo y tienen límites de ritmo: añade varios proveedores para que `hub/free` pueda hacer fallback y deja los
modelos locales como último nivel.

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

<a id="routing-that-keeps-agents-working"></a>

### Enrutamiento que mantiene a los agentes trabajando

- **Session stickiness.** Los turnos siguientes de una conversación van a la misma clave y el mismo modelo que el
  turno anterior mientras sigan sanos, para que las cachés de prompt de Anthropic, OpenAI, DeepSeek y Gemini sigan
  acertando. Se usan el session id de Claude Code, el de Codex y `prompt_cache_key` cuando se envían; si no, un
  hash del inicio de la conversación. Solo hashes, en memoria, durante una hora.
- **Recuperación de tool calls.** Cuando un modelo barato o abierto escribe una llamada a herramienta como texto
  (`<tool_call>…`, `[TOOL_CALLS]…`, un bloque JSON), el hub la convierte en una tool call real para tu cliente,
  pero solo si nombra una herramienta declarada y sus argumentos encajan en el esquema. Si no, el texto se deja tal cual.
- **Failover ante respuestas vacías.** Una respuesta 200 sin texto ni tool call se reintenta con el siguiente
  candidato antes de que nada llegue a tu herramienta, también en streaming.

Detalles: [docs/profiles-and-routing.md](../../docs/profiles-and-routing.md#session-stickiness).

<a id="runaway-guard-stop-agents-that-loop"></a>

### Runaway Guard: frena a los agentes en bucle

A veces los agentes se atascan: la misma llamada a herramienta con los mismos argumentos y el mismo resultado,
una y otra vez, o una sesión que quema muchos más tokens que cualquier tarea normal. El hub vigila cada sesión de
agente (solo hashes, en memoria) en busca de turnos idénticos repetidos (6 por defecto), más de 120 peticiones por
minuto o más de 50 M de tokens / $20 en una sesión. La primera vez **avisa** (nota en la ruta,
`x-9aihub-guard: warn`, panel); si el bucle sigue, **bloquea** la sesión durante 10 minutos con un error claro en
el formato de tu propia herramienta. Las peticiones bloqueadas nunca llegan a un proveedor. Reanuda desde el panel
Guard o con `9aihub guard resume <id>`; las claves del hub pueden llevar sus propios límites por sesión.
Detalles: [docs/runaway-guard.md](../../docs/runaway-guard.md).

<a id="secret-shield-keys-never-leave-your-machine"></a>

### Secret Shield: las claves nunca salen de tu máquina

Antes de que una petición salga hacia el proveedor, el hub enmascara las claves de API y tokens que encuentra en
los prompts y resultados de herramientas (OpenAI, Anthropic, Google, AWS, GitHub, Slack, Stripe, JWT, claves
privadas, secretos de alta entropía en `.env`, claves de 9AIHub y, por coincidencia exacta, cada clave de proveedor
guardada en el hub) con marcadores estables como `[REDACTED:openai_key:3f2a]`. Cuando el modelo devuelve un
marcador (por ejemplo, un agente escribiendo tu `.env`), el hub restaura el valor real camino de tu herramienta,
también en streaming. El mapa solo vive durante esa petición. La razón de ruta dice `shield: masked 2 secrets`; el
panel cuenta tipos, nunca valores. `[shield] mode = "off" | "mask" | "mask_restore"`, patrones de lista de
permitidos y, en un servidor, puede hacerse obligatorio para las claves del hub.
Detalles: [docs/secret-shield.md](../../docs/secret-shield.md).

<a id="prove-the-cheapest-model-that-can-do-your-work"></a>

### Prove: el modelo más barato que sabe hacer *tu* trabajo

Los benchmarks dicen poco sobre tu código. `9aihub prove scan` recorre tu historial de git, elige commits que
cambian código y tests a la vez y comprueba cada uno en una copia desechable: los tests del commit deben fallar en
el padre y pasar en el commit (dos veces, para descartar tests inestables). No cuesta nada y no envía tu código a
ninguna parte. `9aihub prove run --models a/x,b/y --dry-run` muestra el plan y una estimación de coste con los
precios del catálogo. Una ejecución real repite las tareas con cada modelo a través del hub con el mismo harness
integrado (los comandos del modelo se ejecutan en un sandbox de Docker o bubblewrap sin red), evalúa cada intento
con los tests originales del commit, y `9aihub prove report` muestra por modelo la tasa de aciertos con un
intervalo del 95%, el coste por tarea resuelta y el tiempo mediano.

**Las ejecuciones reales cuestan dinero y envían tu código a los modelos que indiques, así que están desactivadas
por defecto.** Necesitan `[prove] allow_paid = true`, un `--budget-usd` explícito (aplicado con una clave del hub
temporal que se revoca al terminar) y `--yes`. Detalles: [docs/prove.md](../../docs/prove.md).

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

<a id="quota-tracking"></a>

### Seguimiento de cuota

La página **Quota** muestra cuánto se ha usado de cada clave de proveedor y de cada clave del hub, y cuándo se
reinicia, con un aviso al 80 %. Los datos vienen de las cabeceras de límite de ritmo que los proveedores ya envían
(OpenAI, Anthropic, Groq y otras APIs estilo OpenAI, y OpenRouter en un `429`), de los endpoints de información de
clave de OpenRouter y DeepSeek si los activas, o de límites que introduces tú (peticiones, tokens o dólares diarios
o mensuales, con hora, día y zona horaria de reinicio), contados por el hub. Una clave agotada se omite hasta que se
reinicia. El hub nunca gasta una petición en consultar la cuota y nunca lee tokens de suscripción.
Detalles: [docs/quota.md](../../docs/quota.md).

<a id="combo-models"></a>

### Modelos combo

Ponle nombre a tu propio modelo, por ejemplo `my-coder`, y dale una lista ordenada de destinos `provider/model`
con una estrategia de fallback, round-robin ponderado o el más barato primero. Cualquier cliente puede llamarlo en
`/v1`, aparece en `/v1/models` y las listas de modelos permitidos de las claves del hub también se aplican a sus
destinos.

```sh
9aihub combo add my-coder anthropic/claude-sonnet-5-5 openai/gpt-6.2-sol
```

Gestiona los combos en la página **Combos** (arrastra para reordenar, prueba qué destino responde) o con
`9aihub combo add|list|rm|test`. Detalles: [docs/combos.md](../../docs/combos.md).

<a id="free-model--price-updates"></a>

### Actualizaciones gratuitas de modelos y precios

Los modelos nuevos, los cambios de precio, las ventanas de contexto y los niveles gratuitos llegan a tu hub el
mismo día en que se fusionan, sin actualizar. Otros routers lo venden como suscripción; aquí es gratis. Cada cambio
en [`providers/`](../../providers/) se compila en un catálogo firmado; el hub lo comprueba una vez al día, verifica
la firma Ed25519, rechaza archivos más antiguos o demasiado grandes y conserva la última copia buena sin conexión.
Solo actualiza datos: nunca cambia el endpoint ni la autenticación de un proveedor que ya usas, y tus propios
archivos de proveedor siempre ganan. La petición es anónima (sin ids, sin telemetría). Desactívalo con
`[catalog] auto_update = false`, o consulta la versión y pulsa **Check now** en **Settings → Model catalog** y en
`9aihub catalog status|update`. La comprobación solo se ejecuta en compilaciones que incluyen la clave pública del
catálogo; hasta que los mantenedores la publiquen ([configuración para mantenedores](../../docs/catalog.md#maintainer-setup-one-time)),
el hub no hace ninguna petición y usa los datos incluidos en el binario. Detalles: [docs/catalog.md](../../docs/catalog.md).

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

<a id="remote-access-accounts-and-hub-keys"></a>

### Acceso remoto, cuentas y claves del hub

Usa el hub desde cualquier lugar en tu propio dominio (`https://hub.example.com`). En **Settings › Public access**,
pega un token de API de Cloudflare, elige una zona y un subdominio, y el hub configura un Cloudflare Tunnel y su
registro DNS. Ejecuta tu `cloudflared` instalado; no incluye nada. ¿Sin dominio? Usa un túnel rápido de
`trycloudflare.com`. El acceso público está desactivado por defecto y nada en el nombre de host público es anónimo:

- **Cuentas.** El propietario obtiene el panel completo al iniciar sesión (contraseña argon2id y 2FA TOTP
  opcional). Las cuentas básicas que crees ven el uso de sus propias claves y pueden chatear con ellas.
- **Claves del hub** (`sk-hub-u-…`). Da a cada persona o herramienta su propia clave, con topes diarios y mensuales
  de tokens, topes en USD, peticiones por minuto, globs de modelos y caducidad. Al superar un límite, la petición
  recibe `429` o `403` en el formato de error del propio cliente, indicando el límite y cuándo se reinicia. Las
  claves se guardan como hashes, se muestran una sola vez y se revocan al instante.
- **Registro de auditoría** de inicios de sesión, intentos fallidos y cambios de claves, usuarios y configuración,
  con la IP del cliente.

Detalles: [docs/remote-access.md](../../docs/remote-access.md).

<a id="run-it-for-your-team-vps--docker"></a>

### Ejecútalo para tu equipo (VPS / Docker)

Un solo hub para toda la empresa: el administrador añade las claves de API que paga la empresa y cada empleado
recibe una cuenta y su propia clave del hub con límites de tokens, USD, ritmo y modelos. El **modo servidor** trata
cada petición como pública: inicio de sesión del propietario (+ 2FA) para el panel, claves del hub para `/v1`, sin
token de administración por HTTP y sin CLI Bridge (las suscripciones son personales). Las claves de proveedor se
cifran en reposo con una clave que guardas fuera del volumen de datos. En un servidor, `hub/free` omite las claves
de prueba de NVIDIA NIM y Cohere, porque sus condiciones cubren la evaluación propia del titular de la clave, no un
hub compartido de empresa (el administrador puede volver a activarlas).

```sh
git clone https://github.com/modoro-digital/9AiHub.git && cd 9AiHub/deploy
cp .env.example .env                                  # HUB_DOMAIN=hub.example.com
mkdir -p secrets && openssl rand -hex 32 > secrets/9aihub_secrets_key
sudo chown 10001:10001 secrets/9aihub_secrets_key && sudo chmod 400 secrets/9aihub_secrets_key
docker compose up -d                                  # 9AIHub + Caddy (automatic HTTPS)
docker compose exec 9aihub 9aihub user add admin --owner
```

El archivo compose descarga `ghcr.io/modoro-digital/9aihub` (linux/amd64 y linux/arm64; fija una versión con
`NINEAIHUB_VERSION=0.3.0` en `deploy/.env`). La imagen la publica el workflow de release, así que aparece un poco
después que los archivos del release. Para construirla desde este checkout, descomenta la línea `build:` en
`deploy/docker-compose.yml`.

Después inicia sesión en `https://hub.example.com`. Sin Docker: `9aihub serve --server --public-url
https://hub.example.com` detrás de cualquier proxy inverso con TLS, con la unidad de systemd de
[`deploy/9aihub.service`](../../deploy/9aihub.service). Copias de seguridad, actualizaciones, rotación de claves y
firewall: [docs/server-mode.md](../../docs/server-mode.md).

<a id="supported-tools"></a>

## Herramientas compatibles

| Cliente | Configuración | Cómo |
|---|---|---|
| **Claude Code** | Automática + mapeo de modelos | Define `ANTHROPIC_BASE_URL` y `ANTHROPIC_AUTH_TOKEN` en `~/.claude/settings.json`. Opcionalmente mapea los niveles Opus / Sonnet / Haiku, los subagentes y el modelo de arranque a cualquier target de 9AIHub (`9aihub connect claude-code --map opus=hub/best --map haiku=hub/cheap`). |
| **OpenCode** | Automática + mapeo de modelos | Añade un proveedor `9aihub` (`@ai-sdk/openai-compatible`), `model` y opcionalmente `small_model` a `~/.config/opencode/opencode.json`. |
| **Qwen Code** | Automática + mapeo de modelos | Añade una entrada `modelProviders.openai`, selecciona el tipo de autenticación OpenAI y define `model.name` en `~/.qwen/settings.json`. |
| **Factory Droid** | Automática + mapeo de modelos | Añade hasta tres entradas `9AIHub · <model>` a `customModels` en `~/.factory/settings.json`. |
| **DeepSeek Harness** | Automática | Define `DEEPSEEK_BASE_URL` y `DEEPSEEK_API_KEY` en `~/.dsh/.env` (`9aihub connect dsh`). Su ruta DeepSeek habla Anthropic Messages; mapea `deepseek-*` con `model_map`. |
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

Generado a partir de [`providers/*.toml`](../../providers/): 118 proveedores de API y locales (las tres entradas
opcionales de CLI Bridge se tratan en [CLI Bridge](#cli-bridge-experimental-opt-in)). Precios y listas de modelos
verificados el 2026-12-21 y el 2026-12-22. La tabla completa con ids, niveles, número de modelos, niveles gratuitos
y notas está en el [README en inglés](../../README.md#providers).

- **Laboratorios de modelos (16):** OpenAI, Anthropic, Google Gemini, xAI, Mistral, Cohere, DeepSeek, Meta, Amazon Nova, AI21, Arcee, Reflection AI, Sakana AI, poolside, WRITER, Upstage
- **Inferencia rápida y nubes de GPU (28):** Groq, Cerebras, Fireworks, Together, Hyperbolic, Nebius, Chutes, SambaNova, DeepInfra, Novita, Baseten, Parasail, FriendliAI, Crusoe, GMI Cloud, Featherless, Inception, Morph, Doubleword, Tenstorrent, W&B (CoreWeave), Prime Intellect, NEAR AI, Phala, Tinfoil, Synthetic, Tinker, Ollama Cloud
- **Gateways y agregadores (13):** OpenRouter, NVIDIA NIM, Vercel AI Gateway, Requesty, Hugging Face, AI/ML API, Kilo, LLM Gateway, OpenCode Console, Abacus.AI, Poe, Venice, Cortecs
- **Hiperescaladores y plataformas (8):** Amazon Bedrock, Azure OpenAI, Cloudflare Workers AI, Oracle OCI, Snowflake Cortex, DigitalOcean, Vultr, Hetzner
- **Europa (8):** Scaleway, OVHcloud, STACKIT, Infomaniak, evroc, Berget, Regolo, CloudFerro
- **China y Asia (22):** Qwen (Model Studio, Bailian), Z.ai / Zhipu, Moonshot Kimi (+ China), MiniMax (+ China), SiliconFlow (+ China), StepFun, Baidu Qianfan, Volcano Engine Ark, BytePlus, Tencent TokenHub, Huawei MaaS, SenseNova, Xiaomi MiMo, LongCat, Qiniu, ModelScope, Sarvam
- **Servidores locales, sin clave (23):** Ollama, LM Studio, vLLM, llama.cpp, Jan, SGLang, LocalAI, TGI, Docker Model Runner, Xinference, LiteLLM Proxy, KoboldCpp, TabbyAPI, GPT4All, text-generation-webui, Lemonade, mistral.rs, exo, LMDeploy, llamafile, RamaLama, llama-swap, MLX LM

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
- **Los secretos se enmascaran antes de salir.** El [Secret Shield](../../docs/secret-shield.md) sustituye claves
  de API, tokens, claves privadas, secretos de `.env` y cada clave de proveedor guardada en el hub por marcadores
  antes de que la petición llegue a cualquier proveedor, y solo los restaura en la respuesta a tu herramienta
  local. El mapa vive en memoria durante una petición; los logs y el panel solo ven recuentos y tipos.
- **Los agentes desbocados se detienen.** El [Runaway Guard](../../docs/runaway-guard.md) avisa y luego bloquea una
  sesión de agente que entra en bucle o gasta de más, en memoria y solo a partir de hashes.
- **El acceso público es opcional y nunca anónimo.** En el nombre de host público, el panel exige una cuenta
  (cookies `Secure; HttpOnly; SameSite=Strict`, tokens CSRF, límite de ritmo y bloqueo de inicio de sesión) y
  `/v1/*` exige una clave del hub. El token de administración se rechaza allí.
- **Sin telemetría.** 9AIHub solo habla con los proveedores que configuras: sin analítica ni informes de fallos.
  La única excepción es la comprobación del [catálogo de modelos](../../docs/catalog.md), que puedes desactivar:
  una vez al día, un `GET` anónimo de un archivo público y firmado en GitHub (sin identificadores, solo
  `User-Agent: 9aihub/<version>`). Desactívala con `[catalog] auto_update = false`.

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

<a id="cli-bridge-experimental-opt-in"></a>

### CLI Bridge (experimental, opcional)

El *CLI Bridge* ejecuta **tu propia CLI oficial instalada, sin modificar** (Claude Code `claude -p`, `codex exec`,
Gemini CLI), que inicia sesión con el flujo del propio proveedor. 9AIHub solo arranca la CLI como subproceso, en
una carpeta temporal vacía y con las herramientas propias de la CLI desactivadas o restringidas. Nunca lee los
archivos de credenciales de la CLI.

```sh
claude login                      # the vendor's own sign-in, once
9aihub bridge test claude-cli
9aihub bridge enable claude-cli   # then use hub/subscription or claude-cli/default
```

Limitaciones, sin rodeos: solo texto (las peticiones con herramientas del cliente se saltan el bridge por
defecto), unos segundos de arranque por petición, cada CLI añade su propio prompt de sistema, solo peticiones
locales, dos ejecuciones simultáneas por CLI por defecto y el coste aparece como $0 "subscription". **Ejecuta tu
CLI oficial; tú eres responsable de cumplir las condiciones de tu proveedor, y está pensado para uso personal e
interactivo.** Detalles: [docs/cli-bridge.md](../../docs/cli-bridge.md).

<a id="roadmap"></a>

## Hoja de ruta

**Próximamente**
- **Reenrutamiento automático por desbordamiento de contexto** a un modelo con más contexto
- **Builds de escritorio firmadas** (notarización en macOS, firma de código en Windows) y después un cask de Homebrew para la app de escritorio

Fuera de alcance: proveedores "gratuitos" basados en scraping web, interceptación MITM, reutilizar tokens de suscripción, endpoints de imagen/audio.

<a id="faq"></a>

## Preguntas frecuentes

### ¿9AIHub es gratis y de código abierto?

Sí. El código tiene licencia MIT y está en GitHub. 9AIHub en sí no cuesta nada: pagas directamente a los proveedores
por lo que usas con tus propias claves de API, o usas planes gratuitos (Cohere, NVIDIA NIM) y modelos
locales con Ollama.

### ¿Envía mis prompts a algún sitio además del proveedor que elijo?

No. No hay ningún servidor de 9AIHub en medio. El router se ejecuta en tu máquina, escucha en `127.0.0.1` y envía
cada petición directamente al proveedor que elige tu perfil. No hay telemetría, y el registro solo guarda metadatos,
nunca prompts ni respuestas. Un prompt enviado a un proveedor en la nube sí sale de tu máquina, porque ese proveedor
tiene que leerlo, pero las claves de API y los tokens que contenga se enmascaran antes con el
[Secret Shield](../../docs/secret-shield.md). Enruta a Ollama si quieres que se quede en local.
Consulta [Privacidad y seguridad](#privacy--security).

### ¿Qué herramientas funcionan?

Claude Code, Codex CLI, OpenCode, Qwen Code, Factory Droid y DeepSeek Harness se conectan automáticamente. Cline, Roo
Code, Kilo Code, Continue, Zed, Crush, Goose y Aider necesitan unos pocos pasos manuales que 9AIHub te imprime.
Cualquier otra herramienta que hable OpenAI Chat Completions, la OpenAI Responses API o Anthropic
Messages también funciona. Cursor no, porque llama a los endpoints personalizados desde sus propios servidores.
Consulta [Herramientas compatibles](#supported-tools).

### ¿Puedo usar mi suscripción de Claude o ChatGPT?

No a través de sus tokens. 9AIHub funciona con claves de API oficiales y nunca lee, guarda ni hace de proxy de
tokens OAuth de suscripción. El [CLI Bridge](#cli-bridge-experimental-opt-in), experimental y opcional, maneja en su
lugar tu propia CLI oficial instalada. Si no, usa claves de API, niveles gratuitos o modelos locales. Consulta
[Suscripciones y Términos de Servicio](#subscriptions--terms-of-service).

### ¿Puede mi equipo compartir un solo hub?

Sí. Ejecútalo en un VPS en [modo servidor](#run-it-for-your-team-vps--docker): el administrador añade las claves de
API que paga la empresa y da a cada persona una cuenta y una clave del hub con sus propios límites de tokens, USD,
ritmo y modelos, con registro de auditoría. Comparte claves de API de esta forma, no suscripciones personales:
Claude Pro/Max, ChatGPT Plus y planes similares son por persona, por eso el CLI Bridge está desactivado en modo
servidor.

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
