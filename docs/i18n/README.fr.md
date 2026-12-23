<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../../docs/images/brand/logo-b-lockup-dark-bg.png">
  <img alt="9AIHub" src="../../docs/images/brand/logo-b-lockup-light-bg.png" width="360">
</picture>

**Le routeur IA que vous pouvez vraiment faire tourner au travail.**

**Écrit en Rust 🦀.** Un seul endpoint local pour Claude Code, Codex, Cline, OpenCode et bien d'autres.

Un seul binaire natif d'environ 15 Mo, sûr en mémoire, environ 26 Mo de RAM au repos. Ni Node, ni Docker.<br>
Fallback intelligent, plusieurs clés par fournisseur, routage explicable et moins de tokens gaspillés dans les sorties d'outils bruyantes.

[![CI](https://github.com/modoro-digital/9AiHub/actions/workflows/ci.yml/badge.svg)](https://github.com/modoro-digital/9AiHub/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/modoro-digital/9AiHub?include_prereleases&sort=semver)](https://github.com/modoro-digital/9AiHub/releases)
[![Downloads](https://img.shields.io/github/downloads/modoro-digital/9AiHub/total)](https://github.com/modoro-digital/9AiHub/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](../../LICENSE)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-dea584?logo=rust&logoColor=white)](https://www.rust-lang.org)
[![Platforms](https://img.shields.io/badge/platform-macOS%20%C2%B7%20Windows%20%C2%B7%20Linux-lightgrey)](https://github.com/modoro-digital/9AiHub/releases)
[![GitHub stars](https://img.shields.io/github/stars/modoro-digital/9AiHub?style=social)](https://github.com/modoro-digital/9AiHub/stargazers)

[Démarrage rapide](#quick-start) · [Fonctionnalités](#features) · [Outils pris en charge](#supported-tools) · [Fournisseurs](#providers) · [FAQ](#faq) · [Changelog](../../CHANGELOG.md)

[🇬🇧 English](../../README.md) · [🇨🇳 简体中文](README.zh-CN.md) · [🇯🇵 日本語](README.ja.md) · [🇰🇷 한국어](README.ko.md) · [🇪🇸 Español](README.es.md) · [🇧🇷 Português (Brasil)](README.pt-BR.md) · [🇷🇺 Русский](README.ru.md) · [🇩🇪 Deutsch](README.de.md) · 🇫🇷 **Français** · [🇻🇳 Tiếng Việt](README.vi.md) · [🇮🇩 Bahasa Indonesia](README.id.md)

> Cette traduction couvre le téléchargement v0.2.0. Pour les nouveautés sur `main` (118 fournisseurs, offres gratuites, suivi des quotas, modèles combo, comptes et clés du hub, hub d'équipe sur un VPS, CLI Bridge), voir le [README en anglais](../../README.md).

![Application de bureau 9AIHub : vue d'ensemble](../../docs/images/overview.png)

</div>

> [!NOTE]
> Cette traduction peut être en retard sur le README anglais, qui fait foi. Les améliorations par pull request sont les bienvenues.

> **Statut : v0.2.** Le routeur, la CLI et l'application de bureau fonctionnent de bout en bout avec des clés d'API de 22 fournisseurs
> et 13 outils de développement. C'est un logiciel jeune : attendez-vous à quelques aspérités et à de possibles changements de configuration avant la 1.0.
> Bugs et idées sont les bienvenus dans les [Issues](https://github.com/modoro-digital/9AiHub/issues).

---

<a id="why-9aihub"></a>

## Pourquoi 9AIHub

Vous utilisez Claude Code dans un terminal, OpenCode dans un autre, Cline dans votre éditeur. Chacun veut sa propre clé,
sa propre base URL, son propre fichier de configuration. Quand une clé atteint sa limite de débit, votre agent se bloque.
Quand vous voulez savoir combien tout cela coûte, vous ouvrez cinq tableaux de bord.

| Le problème | Ce que fait 9AIHub |
|---|---|
| Chaque outil se configure séparément | `9aihub connect claude-code` écrit la configuration pour vous, avec une sauvegarde. `9aihub disconnect` remet tout en place. |
| Un 429 et votre agent s'arrête | Les **profils** basculent entre niveaux et fournisseurs avant que le premier octet n'atteigne votre outil. |
| « Pourquoi a-t-il utilisé *ce* modèle ? » | Chaque requête enregistre **pourquoi** elle a été routée là : quels candidats ont été écartés et pour quelle raison. |
| Plusieurs clés pour un même fournisseur | Round-robin **multi-comptes** avec temps de repos par clé. Une clé limitée se repose ; les autres continuent. |
| Les agents collent d'énormes `git diff`, logs de tests et de build dans le contexte | **Squeeze** compresse les sorties d'outils bruyantes avant l'envoi. Il ne touche jamais aux lectures de fichiers. |
| Aucune idée de ce que vous dépensez | Un **registre d'économies** suit les tokens, le coût et ce que Squeeze a économisé, par requête et par jour. |
| Dépenses qui s'emballent | **Budgets journaliers** par niveau. Quand un niveau atteint son plafond, le routage passe au niveau suivant. |

La vitesse du proxy n'est pas l'argument ici. Votre latence vient du modèle, pas du routeur. L'intérêt, c'est
une installation en une commande, un routage que vous pouvez expliquer et des coûts que vous voyez.

<a id="how-it-works"></a>

## Fonctionnement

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

1. Votre outil envoie une requête OpenAI Chat Completions, OpenAI Responses ou Anthropic Messages tout à fait normale.
2. 9AIHub la décode dans un format interne unique, applique Squeeze aux résultats d'outils et choisit une liste
   ordonnée de candidats à partir de votre profil.
3. Il traduit la requête dans le wire format du fournisseur (OpenAI, Anthropic ou Gemini), renvoie la réponse en streaming
   dans le format *de votre outil* et consigne des métadonnées dans un registre SQLite local.

<a id="quick-start"></a>

## Démarrage rapide

### 1. Installation

```bash
# From source (Rust 1.85+; on Debian/Ubuntu first: sudo apt-get install pkg-config libdbus-1-dev)
cargo install --locked --git https://github.com/modoro-digital/9AiHub nineaihub
```

- Des **binaires précompilés** pour Linux (x86_64, aarch64), macOS (Intel, Apple Silicon) et Windows (x86_64)
  sont joints à chaque [GitHub Release](https://github.com/modoro-digital/9AiHub/releases), avec leurs sommes SHA-256.
- Les installateurs de l'**application de bureau** (`.dmg`, `.msi`/`.exe`, `.AppImage`/`.deb`) sont sur la même page de release.
  Ils ne sont pas signés pour l'instant.
- **Homebrew** (macOS, Linux) : `brew install modoro-digital/tap/9aihub` (CLI avec le tableau de bord intégré ; pas encore de cask pour l'app de bureau, qui n'est pas signée).

<a id="opening-the-unsigned-desktop-app"></a>

#### Ouvrir l'application de bureau non signée

Les builds de bureau ne sont pas encore signés, votre système affichera donc un avertissement à la première ouverture.
Pour être sûr que le fichier vient bien de nous, vérifiez d'abord la somme SHA-256 indiquée sur la page de release.

- **macOS :** ouvrez le `.dmg`, glissez 9AIHub dans Applications et lancez-le une fois ; macOS le bloquera.
  Allez dans **Réglages Système → Confidentialité et sécurité**, faites défiler et cliquez sur **Ouvrir quand même**, puis confirmez.
  (Depuis macOS 15 Sequoia, clic droit → Ouvrir ne fonctionne plus pour les apps non signées.)
  Si macOS indique que l'app « est endommagée », exécutez une fois `xattr -dr com.apple.quarantine /Applications/9AIHub.app`.
- **Windows :** SmartScreen affiche « Windows protected your PC ». Cliquez sur **More info**, puis sur **Run anyway**.
- **Linux :** `chmod +x 9AIHub_*.AppImage` puis lancez-le, ou installez le `.deb`.

Vous préférez ne pas exécuter d'applications non signées ? Utilisez la CLI (`cargo install` ci-dessus) et ouvrez le tableau de bord
dans votre navigateur à l'adresse `http://127.0.0.1:31391/`.

### 2. Lancez-le, ajoutez une clé, connectez votre outil

```bash
9aihub                                          # start the router on http://127.0.0.1:31391
echo "$ANTHROPIC_API_KEY" | 9aihub add-key anthropic   # key is read from stdin, stored in your OS keychain
9aihub connect claude-code                      # point Claude Code at 9AIHub (backup + reversible)
```

Redémarrez `claude`, lancez `/status` et vous devriez voir la base URL de 9AIHub. C'est tout.
Ajoutez d'autres clés (`openai`, `gemini`, `openrouter`, `deepseek`) et le profil par défaut `hub/balanced`
commencera à les utiliser comme solutions de repli.

Guide complet : [docs/getting-started.md](../../docs/getting-started.md).

<a id="cli-at-a-glance"></a>

### La CLI en un coup d'œil

| Commande | Rôle |
|---|---|
| `9aihub` / `9aihub serve [--host H] [--port P]` | Lance le routeur (commande par défaut) |
| `9aihub connect <client>` | Configure un client pour utiliser 9AIHub (clients automatiques), ou affiche les étapes manuelles exactes |
| `9aihub disconnect <client>` | Retire uniquement ce que 9AIHub a écrit et restaure les valeurs écrasées |
| `9aihub clients` | Liste les clients pris en charge : détectés, connectés, automatiques ou manuels |
| `9aihub status` | Indique si le routeur tourne, son adresse et les chiffres du jour |
| `9aihub key [--show]` | Affiche votre clé client locale `sk-hub-…` (masquée sauf avec `--show`) |
| `9aihub add-key <provider> [--label L] [--base-url URL]` | Ajoute un compte fournisseur ; la clé est lue sur stdin (ou demandée) |
| `9aihub providers` | Liste les fournisseurs et vos comptes configurés |
| `9aihub doctor [--network]` | Vérifie la configuration, le port, la base de données, les secrets et la configuration des clients ; `--network` envoie en plus une minuscule requête de test par compte |

<a id="features"></a>

## Fonctionnalités

### Profils : choisir une stratégie, pas un modèle

Envoyez le nom de modèle `hub/<profile>` et 9AIHub parcourt les niveaux du profil dans l'ordre. Au sein d'un niveau,
les cibles sont essayées dans l'ordre, et les comptes de chaque fournisseur tournent en round-robin. Envoyez plutôt un nom précis
(`anthropic/claude-sonnet-5-5`, ou simplement `claude-sonnet-5-5`) pour contourner les profils.

**`hub/best`** : les modèles les plus puissants d'abord ; repli uniquement en cas d'échec.

| Niveau | Cibles |
|---|---|
| frontier | Claude Fable 5.2, GPT-6.3 Astra, Gemini 4 Carbon (en direct, puis via OpenRouter) |
| strong | Claude Opus 5.5, Gemini 4 Argon, Claude Opus 5.5 via OpenRouter |

**`hub/balanced`** (par défaut) : de solides modèles de taille moyenne, puis des fournisseurs bon marché, puis du local.

| Niveau | Cibles |
|---|---|
| primary | Claude Sonnet 5.5, GPT-6.2 Sol, Gemini Helium (en direct, puis via OpenRouter) |
| cheap | DeepSeek V4 Pro, DeepSeek V4.1 Flash (en direct, puis OpenRouter), Gemini 3.8 Flash, Claude Haiku 5.5, GPT-6 Luna, … |
| local | Ollama `qwen3-coder`, `qwen3.5` |

**`hub/cheap`** : les modèles compétents les moins chers d'abord, puis du local.

| Niveau | Cibles |
|---|---|
| cheap | DeepSeek V4.1 Flash, Claude Haiku 5.5, GPT-6 Luna, Gemini 3.5 Flash-Lite, DeepSeek V4 Pro (en direct et via OpenRouter) |
| local | Ollama `qwen3-coder`, `qwen3.5` |

Les profils sont de la simple configuration : modifiez-les, ajoutez les vôtres, fixez un budget journalier par niveau.
Détails : [docs/profiles-and-routing.md](../../docs/profiles-and-routing.md).

### Routage explicable

Chaque requête du journal porte une raison de routage, par exemple :

```
model_map 'claude-*' → hub/balanced; balanced/cheap #2: deepseek/deepseek-flash via 'personal'
(skipped: anthropic key 'work' cooling down 42s for claude-sonnet-5-5, openai/gpt-6.2-sol: no enabled openai account, …)
```

Les erreurs sont classées avant de décider quoi faire. Les échecs d'authentification et de quota mettent au repos **cette clé** ;
les limites de débit déclenchent un backoff sur **cette clé et ce modèle** ; les 5xx et les timeouts reçoivent un court repos ; une requête
invalide vous est renvoyée telle quelle et ne met jamais au repos une clé saine. Le repli n'a lieu qu'avant l'envoi du premier
token, vous ne recevez donc jamais la moitié d'une réponse d'un modèle et l'autre moitié d'un autre.

### Squeeze : des sorties d'outils plus petites, le même signal

Les agents de code collent la sortie brute des commandes dans le contexte : 300 lignes de tests qui passent, la progression de `npm install`,
des listings récursifs, des diffs gigantesques. Squeeze réécrit ces résultats d'outils avant qu'ils ne partent chez le fournisseur :
il retire l'ANSI et les rafraîchissements de progression, garde les tests en échec et écarte ceux qui passent, résume
les listings, dédoublonne les lignes de build répétées et tronque les sorties trop longues en début + fin.

Sur nos 10 fixtures réelles enregistrées (cargo/pytest/go test, cargo build, npm install, git
diff/status/log, `ls -R`, `rg`), Squeeze réduit le texte des résultats d'outils de **82,6 %** au total (de 64 %
à 99,6 % par fixture ; `git diff` 32 %). Ces fixtures sont volontairement bruyantes. Une vraie session contient aussi
des prompts système, du code et des lectures de fichiers auxquels Squeeze ne touche jamais, donc **attendez-vous à bien moins par
session : l'objectif de conception est d'environ 20 à 40 % de tokens d'entrée en moins sur les sessions d'agent qui sollicitent beaucoup les outils.**
Nous n'avons pas encore mesuré de sessions complètes ; considérez cette fourchette comme un objectif, pas comme une mesure.

Squeeze ne modifie **jamais** les outils de lecture de fichiers (`Read`, `read_file`, `view`, …) ni les commandes du type
`cat`/`head`/`sed`, car le prochain appel Edit de votre agent doit correspondre exactement à ces octets. Les erreurs courtes
(moins de 4 000 caractères) passent intactes. La sortie n'est jamais rallongée.
Détails : [docs/squeeze.md](../../docs/squeeze.md).

### Registre d'économies

Chaque requête enregistre les tokens en entrée et en sortie, les lectures et écritures de cache, le coût (d'après les tarifs TOML du fournisseur),
les tokens économisés par Squeeze et la valeur en dollars de cette économie. L'application de bureau affiche les totaux pour
aujourd'hui, 7 et 30 jours.

### Round-robin multi-comptes

Ajoutez plusieurs clés pour le même fournisseur (`--label work`, `--label personal`). Le routeur alterne
entre elles et suit l'état de chaque clé : repos en cours, dernière erreur, latence, nombre de succès et d'échecs.

### Budgets

Définissez `daily_budget_usd` sur n'importe quel niveau. Une fois les dépenses du jour sur ce niveau arrivées au plafond, le niveau est
ignoré (et la raison de routage l'indique) jusqu'au lendemain.

### Application de bureau

Une application de barre système Tauri 2 (React + TypeScript) qui fait tourner le routeur dans son propre processus : vue d'ensemble, flux de requêtes
en direct avec les raisons de routage, fournisseurs et clés, profils, connexion des clients en un clic, réglages
et une palette de commandes ⌘K. Fermer la fenêtre laisse le routeur tourner dans la barre système.

![Requêtes en direct](../../docs/images/live.png)

Détails : [docs/desktop.md](../../docs/desktop.md).

### Tableau de bord web et partage en lecture seule

`9aihub serve` sert aussi le tableau de bord à l'adresse `http://127.0.0.1:31391/`. `9aihub share` affiche un
**lien en lecture seule** pour votre téléphone ou un autre ordinateur : flux en direct, usage et santé des fournisseurs, mais ni
clés, ni prompts, ni réglages. Ajoutez `--tunnel cloudflare` ou `--tunnel tailscale` pour y accéder depuis un autre
réseau (avec des outils déjà installés chez vous ; rien n'est embarqué). Révoquez-le à tout moment avec
`9aihub share --revoke`. Détails : [docs/remote-dashboard.md](../../docs/remote-dashboard.md).

<a id="supported-tools"></a>

## Outils pris en charge

| Client | Configuration | Comment |
|---|---|---|
| **Claude Code** | Automatique + mappage de modèles | Définit `ANTHROPIC_BASE_URL` et `ANTHROPIC_AUTH_TOKEN` dans `~/.claude/settings.json`. Peut aussi mapper les niveaux Opus / Sonnet / Haiku, les sous-agents et le modèle de démarrage vers n'importe quelle cible 9AIHub (`9aihub connect claude-code --map opus=hub/best --map haiku=hub/cheap`). |
| **OpenCode** | Automatique + mappage de modèles | Ajoute un fournisseur `9aihub` (`@ai-sdk/openai-compatible`), `model` et éventuellement `small_model` à `~/.config/opencode/opencode.json`. |
| **Qwen Code** | Automatique + mappage de modèles | Ajoute une entrée `modelProviders.openai`, sélectionne le type d'authentification OpenAI et définit `model.name` dans `~/.qwen/settings.json`. |
| **Factory Droid** | Automatique + mappage de modèles | Ajoute jusqu'à trois entrées `9AIHub · <model>` à `customModels` dans `~/.factory/settings.json`. |
| **Cline**, **Roo Code**, **Kilo Code** | Manuel | Fournisseur OpenAI Compatible avec la base URL `http://127.0.0.1:31391/v1` et votre clé `sk-hub-…`. Ces extensions stockent leurs réglages dans le stockage de l'éditeur, nous ne pouvons donc pas les écrire. |
| **Continue** | Manuel | Un modèle `provider: openai` avec `apiBase` dans `~/.continue/config.yaml`. |
| **Zed** | Manuel | `language_models.openai_compatible` dans les réglages de Zed ; la clé se saisit dans l'Agent Panel. |
| **Crush**, **Goose**, **Aider** | Manuel | Fournisseur de completions personnalisé (`crushrc`), fournisseur OpenAI avec `OPENAI_HOST` (`goose configure`), ou `openai-api-base` + `openai/<model>` (aider). |
| **Codex CLI** | Automatique + mappage de modèles | Ajoute un fournisseur `[model_providers.9aihub]` avec `wire_api = "responses"` ainsi que `model_provider` et `model` à `~/.codex/config.toml`. Codex dialogue avec la **Responses API** d'OpenAI exposée par 9AIHub (`/v1/responses`), qui route vers n'importe quel fournisseur. |
| **Cursor** | Non pris en charge | Cursor appelle les endpoints personnalisés depuis ses propres serveurs, un hub sur `127.0.0.1` lui est donc inaccessible. Exposer 9AIHub sur Internet n'est ni pris en charge ni recommandé. |

`connect` sauvegarde le fichier d'origine une fois (`<file>.9aihub.bak`), écrit de façon atomique, refuse de toucher à
un fichier qu'il ne sait pas analyser et consigne exactement ce qu'il a modifié pour que `disconnect` ne restaure que cela.
Détails et sources par client : [docs/clients.md](../../docs/clients.md).

Tout autre outil qui parle OpenAI Chat Completions, l'OpenAI Responses API (sans état) ou Anthropic
Messages fonctionne aussi : pointez-le vers
`http://127.0.0.1:31391/v1` (OpenAI) ou `http://127.0.0.1:31391` (Anthropic) avec votre clé `sk-hub-…`.

<a id="providers"></a>
<a id="supported-providers"></a>

## Fournisseurs pris en charge

Généré à partir de [`providers/*.toml`](../../providers/). Prix et listes de modèles vérifiés le 2026-12-21.

| Fournisseur | Id | Niveau par défaut | Wire format | Modèles | Remarques |
|---|---|---|---|---|---|
| Alibaba Cloud Model Studio (Qwen) | `dashscope` | cheap | `openai-chat` | 3 | Région internationale (Singapour) ; les clés sont liées à la région |
| Anthropic | `anthropic` | paid | `anthropic-messages` | 4 | |
| Cerebras | `cerebras` | cheap | `openai-chat` | 3 | Limites de contexte de l'offre payante |
| Chutes | `chutes` | paid | `openai-chat` | 4 | Catalogue ouvert |
| Cohere | `cohere` | free | `openai-chat` | 1 | OpenAI Compatibility API ; Command A+ gratuit jusqu'aux limites de débit |
| DeepSeek | `deepseek` | cheap | `openai-chat` | 2 | |
| Fireworks AI | `fireworks` | paid | `openai-chat` | 4 | Catalogue ouvert : n'importe quel chemin `accounts/<owner>/models/<model>` |
| Google Gemini | `gemini` | paid | `gemini` | 6 | |
| Groq | `groq` | cheap | `openai-chat` | 3 | |
| Hyperbolic | `hyperbolic` | paid | `openai-chat` | 5 | Catalogue ouvert ; appel d'outils documenté pour les modèles GLM uniquement |
| MiniMax | `minimax` | cheap | `anthropic-messages` | 4 | Endpoint compatible Anthropic |
| Mistral AI | `mistral` | paid | `openai-chat` | 4 | |
| Moonshot AI (Kimi) | `moonshot` | cheap | `anthropic-messages` | 3 | Endpoint compatible Anthropic |
| Nebius Token Factory | `nebius` | paid | `openai-chat` | 8 | Catalogue ouvert |
| NVIDIA NIM (API Catalog) | `nvidia` | free | `openai-chat` | 3 | Catalogue ouvert ; endpoints d'essai gratuits, sans prix au token |
| Ollama (local) | `ollama` | local | `openai-chat` | 4 | Catalogue ouvert : n'importe quel tag de modèle téléchargé ; pas de clé |
| OpenAI | `openai` | paid | `openai-chat` | 4 | |
| OpenRouter | `openrouter` | paid | `openai-chat` | 11 | Catalogue ouvert : n'importe quel slug `vendor/model` |
| SiliconFlow | `siliconflow` | paid | `openai-chat` | 4 | Catalogue ouvert (site international) |
| Together AI | `together` | paid | `openai-chat` | 6 | Catalogue ouvert |
| xAI (Grok) | `xai` | paid | `openai-chat` | 3 | Les prix doublent pour les prompts ≥200K tokens |
| Z.ai (GLM) | `zai` | cheap | `anthropic-messages` | 4 | Endpoint compatible Anthropic |

Ajouter un fournisseur qui parle un wire format existant, c'est un fichier TOML plus une ligne de Rust dans la
liste intégrée. Voir [docs/adding-a-provider.md](../../docs/adding-a-provider.md).

<a id="configuration"></a>

## Configuration

`config.toml` est créé au premier lancement avec une nouvelle clé locale et les profils intégrés.

| OS | Configuration (`config.toml`, `providers/`) | Données (`9aihub.db`) |
|---|---|---|
| Linux | `~/.config/9aihub/` | `~/.local/share/9aihub/` |
| macOS | `~/Library/Application Support/9aihub/` | idem |
| Windows | `%APPDATA%\9aihub\` | idem |

| Variable | Effet |
|---|---|
| `NINEAIHUB_HOME` | Place tout (configuration, fournisseurs, base de données, fichier de secrets) dans ce seul répertoire |
| `NINEAIHUB_SECRETS=file` | Stocke les clés d'API dans un `secrets.json` en `0600` au lieu du trousseau du système (serveurs headless, CI) |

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

La liste `profiles` remplace les profils intégrés : conservez donc les entrées générées `best`/`balanced`/`cheap`
si vous voulez toujours les utiliser. Référence complète : [docs/configuration.md](../../docs/configuration.md).

<a id="privacy--security"></a>

## Confidentialité et sécurité

- **Local uniquement.** Le routeur écoute sur `127.0.0.1` et ne répond qu'aux noms `Host` qui pointent vers
  cette machine (protection contre le DNS rebinding).
- **Deux secrets.** Les outils IA reçoivent la clé de proxy (`sk-hub-…`), qui ne fonctionne que sur `/v1/*`. L'API
  d'administration (`/api/*` : comptes, réglages, configurations des clients) exige un jeton d'administration distinct
  (`sk-hub-admin-…`) qui n'est jamais écrit dans la configuration des outils, et elle ne répond qu'aux requêtes en loopback
  sans en-têtes `Forwarded`/`X-Forwarded-For` : elle est donc inaccessible à travers un tunnel. Une configuration d'outil
  divulguée ne permet ni de lire ni de rediriger vos clés de fournisseur.
- **Les clés restent liées à leur endpoint.** Changer la base URL d'un compte vers un autre hôte oblige à
  ressaisir sa clé d'API.
- **Clés dans le trousseau du système** (macOS Keychain, Windows Credential Manager, Secret Service sous Linux).
  Sans trousseau disponible, les clés vont dans un fichier `0600` et 9AIHub vous prévient. Le backend choisi à la
  première utilisation est mémorisé, pour que les clés ne « disparaissent » pas si la disponibilité du trousseau change. Les clés ne vont
  jamais dans SQLite ni dans les journaux.
- **Journaux limités aux métadonnées.** Le registre stocke le modèle, les tokens, le coût, la latence, le statut et la raison de routage,
  pas vos prompts ni les réponses. Le texte d'erreur du fournisseur est tronqué à 300 caractères et tout ce qui
  ressemble à une clé est masqué.
- **Le partage en lecture seule est opt-in.** Le jeton de lecture (`sk-hub-view-…`) ne lit que des métadonnées masquées
  sur `/view/api/*`, est limité en débit et se révoque avec `9aihub share --revoke`.
- **Le chat reste sur votre machine.** L'écran Chat de l'application de bureau conserve les conversations uniquement dans
  l'IndexedDB locale de l'application. Elles sont envoyées au fournisseur avec lequel vous discutez et ne sont jamais écrites dans les journaux du hub
  ni partagées via le lien de lecture. Supprimez une conversation et elle disparaît.
- **Aucune télémétrie.** 9AIHub ne parle qu'aux fournisseurs que vous configurez : pas d'analytics,
  pas de rapports de plantage, pas de vérification de mises à jour.

Vous avez trouvé une vulnérabilité ? Voir [SECURITY.md](../../SECURITY.md).

<a id="subscriptions--terms-of-service"></a>

## Abonnements et conditions d'utilisation

9AIHub **ne lit, ne stocke et ne relaie jamais les jetons OAuth d'abonnement** (Claude Pro/Max, ChatGPT Plus
et équivalents). Il fonctionne avec les **clés d'API officielles** de chaque fournisseur.

Les abonnements grand public sont concédés pour les propres applications de l'éditeur. Anthropic, par exemple, n'autorise pas
les outils tiers à router des requêtes via les identifiants des offres Free, Pro ou Max, ni à servir d'intermédiaire pour
les jetons de session Claude.ai. Voir la
[page Claude Code legal and compliance](https://code.claude.com/docs/en/legal-and-compliance) d'Anthropic.
Faire passer votre jeton d'abonnement par un proxy mettrait votre compte en danger, nous ne le construisons donc pas.

**Prévu, expérimental, pas encore publié :** un *CLI Bridge* qui exécute **votre propre CLI officielle installée, non
modifiée** (par exemple `claude -p`), qui se connecte via le parcours de l'éditeur lui-même. 9AIHub ne voit jamais
l'identifiant. Comme ces CLI sont des agents avec leurs propres outils et prompts, le bridge conviendra mieux
aux requêtes de chat, de planification et de revue qu'aux boucles d'agent complètes. Il sera opt-in, local uniquement,
et accompagné d'une note sur les conditions d'utilisation de chaque éditeur.

<a id="roadmap"></a>

## Feuille de route

**Prochainement**
- **CLI Bridge** pour les CLI officielles des éditeurs (opt-in, expérimental)
- **Basculement sur flux vide** et reroutage automatique vers un modèle à plus grand contexte en cas de dépassement

Hors périmètre : fournisseurs « gratuits » par scraping web, interception MITM, endpoints image/audio, mode serveur multi-utilisateur.

<a id="faq"></a>

## Questions fréquentes

### 9AIHub est-il gratuit et open source ?

Oui. Le code est sous licence MIT et se trouve sur GitHub. 9AIHub lui-même ne coûte rien : vous payez directement les fournisseurs
pour ce que vous consommez avec vos propres clés d'API, ou vous utilisez des offres gratuites (Cohere, NVIDIA NIM) et des modèles
locaux via Ollama.

### Envoie-t-il mes prompts ailleurs que chez le fournisseur que je choisis ?

Non. Il n'y a aucun serveur 9AIHub au milieu. Le routeur tourne sur votre machine, écoute sur `127.0.0.1`
et envoie chaque requête directement au fournisseur choisi par votre profil. Il n'y a aucune télémétrie, et le
registre ne stocke que des métadonnées, jamais les prompts ni les réponses. Un prompt envoyé à un fournisseur cloud quitte bien
votre machine, puisque ce fournisseur doit le lire. Routez vers Ollama si vous voulez qu'il reste en local.
Voir [Confidentialité et sécurité](#privacy--security).

### Quels outils fonctionnent ?

Claude Code, Codex CLI, OpenCode, Qwen Code et Factory Droid se connectent automatiquement. Cline, Roo
Code, Kilo Code, Continue, Zed, Crush, Goose et Aider demandent quelques étapes manuelles que 9AIHub affiche
pour vous. Tout autre outil qui parle OpenAI Chat Completions, l'OpenAI Responses API ou Anthropic
Messages fonctionne aussi. Cursor, non, car il appelle les endpoints personnalisés depuis ses propres serveurs.
Voir [Outils pris en charge](#supported-tools).

### Puis-je utiliser mon abonnement Claude ou ChatGPT ?

Pas aujourd'hui. 9AIHub fonctionne avec des clés d'API officielles et ne lit, ne stocke ni ne relaie jamais les jetons OAuth
d'abonnement. Un *CLI Bridge* qui pilote votre propre CLI officielle installée est prévu comme fonctionnalité expérimentale
et opt-in, mais il n'est pas publié. D'ici là, utilisez des clés d'API, des offres gratuites ou des modèles
locaux. Voir [Abonnements et conditions d'utilisation](#subscriptions--terms-of-service).

### Pourquoi Rust ?

Un routeur se place devant chacune de vos requêtes toute la journée : il doit être petit, prévisible et
sûr. Rust nous donne un seul binaire natif d'environ 15 Mo qui consomme environ 26 Mo de RAM au repos, ne demande
ni runtime Node ni Docker, et interdit le code `unsafe` dans tous les crates. Le même cœur tourne dans l'application de bureau.

### Quelle différence avec un appel direct aux fournisseurs ?

Vous avez un endpoint et une clé locale pour tous vos outils au lieu d'une configuration par outil et par fournisseur.
En plus : repli entre niveaux, fournisseurs et clés avant l'envoi du premier octet, Squeeze
pour alléger les sorties d'outils bruyantes, un registre d'économies avec le coût de chaque requête, des budgets journaliers par niveau et une
raison de routage pour chaque requête.

### Puis-je tout faire tourner en local ?

Oui. Ollama est un fournisseur intégré qui ne demande aucune clé, et les profils `hub/balanced` et `hub/cheap`
se terminent déjà par un niveau `local`. Créez un profil qui ne cible qu'Ollama et aucune requête
ne quittera votre machine.

### Les builds de bureau sont-ils signés ?

Pas encore. Votre système affichera un avertissement à la première ouverture ; suivez
[Ouvrir l'application de bureau non signée](#opening-the-unsigned-desktop-app), vérifiez la somme SHA-256 ou utilisez
plutôt la CLI et le tableau de bord dans le navigateur.

<a id="contributing"></a>

## Contribuer

Le moyen le plus rapide d'aider : **ajouter un fournisseur ou corriger le prix d'un modèle. C'est une pull request TOML.**
Commencez par [docs/adding-a-provider.md](../../docs/adding-a-provider.md) et [CONTRIBUTING.md](../../CONTRIBUTING.md).

Documentation (en anglais) : [Getting started](../../docs/getting-started.md) · [Configuration](../../docs/configuration.md) ·
[Profiles & routing](../../docs/profiles-and-routing.md) · [Squeeze](../../docs/squeeze.md) ·
[Clients](../../docs/clients.md) · [Desktop app](../../docs/desktop.md) · [Remote dashboard](../../docs/remote-dashboard.md) ·
[Architecture](../../docs/architecture.md) · [Admin API](../../docs/admin-api.md) · [Changelog](../../CHANGELOG.md)

<a id="license"></a>

## Licence

[MIT](../../LICENSE). Voir [NOTICE](../../NOTICE) pour les licences tierces.
