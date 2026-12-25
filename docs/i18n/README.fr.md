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

[Démarrage rapide](#quick-start) · [Fonctionnalités](#features) · [Équipe / VPS](#run-it-for-your-team-vps--docker) · [Outils pris en charge](#supported-tools) · [Fournisseurs](#providers) · [FAQ](#faq) · [Changelog](../../CHANGELOG.md)

[🇬🇧 English](../../README.md) · [🇨🇳 简体中文](README.zh-CN.md) · [🇯🇵 日本語](README.ja.md) · [🇰🇷 한국어](README.ko.md) · [🇪🇸 Español](README.es.md) · [🇧🇷 Português (Brasil)](README.pt-BR.md) · [🇷🇺 Русский](README.ru.md) · [🇩🇪 Deutsch](README.de.md) · 🇫🇷 **Français** · [🇻🇳 Tiếng Việt](README.vi.md) · [🇮🇩 Bahasa Indonesia](README.id.md)

![Application de bureau 9AIHub : vue d'ensemble](../../docs/images/overview.png)

</div>

> [!NOTE]
> Cette traduction peut être en retard sur le README anglais, qui fait foi. Les améliorations par pull request sont les bienvenues.

> **Statut : v0.3.** Le routeur, la CLI, l'application de bureau et le mode serveur fonctionnent de bout en bout avec
> des clés d'API de 118 fournisseurs (plus des serveurs locaux) et 13 outils de code. C'est un logiciel jeune :
> attendez-vous à quelques aspérités et à de possibles changements de configuration avant la 1.0.
> Bugs et idées sont les bienvenus dans les [Issues](https://github.com/modoro-digital/9AiHub/issues).

**Nouveautés de la v0.3.0 :** [118 fournisseurs et `hub/free`](#code-for-free) ·
[comptes, clés du hub et votre propre domaine](#remote-access-accounts-and-hub-keys) ·
[hub d'équipe sur un VPS (Docker + HTTPS)](#run-it-for-your-team-vps--docker) ·
[Runaway Guard](#runaway-guard-stop-agents-that-loop) · [Secret Shield](#secret-shield-keys-never-leave-your-machine) ·
[Prove](#prove-the-cheapest-model-that-can-do-your-work) · [suivi des quotas](#quota-tracking) ·
[modèles combo](#combo-models) · [un routage qui garde vos agents au travail](#routing-that-keeps-agents-working) ·
[CLI Bridge](#cli-bridge-experimental-opt-in) · Homebrew. Voir le [changelog](../../CHANGELOG.md).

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
- **Homebrew** (macOS et Linux, la CLI avec le tableau de bord intégré) :
  `brew install modoro-digital/tap/9aihub`, puis `9aihub serve` ou `brew services start nineaihub`.
  Si brew indique que le tap n'existe pas, c'est qu'il n'est pas encore publié : utilisez les binaires précompilés
  en attendant. L'application de bureau n'a pas encore de cask, car elle n'est ni signée ni notarisée
  ([détails](../../docs/getting-started.md#homebrew)).
- **Docker** (mode serveur, pour un hub partagé par l'équipe) : `docker pull ghcr.io/modoro-digital/9aihub:0.3.0`,
  ou le fichier compose avec HTTPS automatique de [Faites-le tourner pour votre équipe](#run-it-for-your-team-vps--docker).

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
| `9aihub key create\|list\|revoke` | Clés émises par le hub (`sk-hub-u-…`) avec limites de tokens, de dépense, de débit et de modèles |
| `9aihub user add\|list\|disable\|enable\|delete\|reset-password` | Comptes du tableau de bord web (propriétaire + comptes de base) |
| `9aihub public setup\|status\|stop` | Accès public sur votre propre domaine via un Cloudflare Tunnel (désactivé par défaut) |
| `9aihub add-key <provider> [--label L] [--base-url URL]` | Ajoute un compte fournisseur ; la clé est lue sur stdin (ou demandée) |
| `9aihub providers` | Liste les fournisseurs et vos comptes configurés |
| `9aihub prove scan\|tasks\|run\|report` | Prove : rejoue vos propres commits sur plusieurs modèles, notés par vos tests (`scan` et `run --dry-run` sont gratuits) |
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

**`hub/free`** : uniquement les offres gratuites officielles, les modèles de code gratuits les plus forts d'abord, puis le local. Comptabilisé à $0.

| Niveau | Cibles |
|---|---|
| free | NVIDIA Kimi K3, NVIDIA DeepSeek V4 Pro, OpenRouter GLM-5.3 `:free`, NVIDIA GLM-5.3, Gemini 3.8 Flash, Cerebras / Groq Qwen 3.8 27B, Cohere Command A+, GPT-OSS 120B (Cerebras, Groq, SambaNova), Requesty Gemma 4 31B, Gemini 3.5 Flash-Lite |
| local | Ollama `qwen3-coder`, `qwen3.5` |

Les profils sont de la simple configuration : modifiez-les, ajoutez les vôtres, fixez un budget journalier par niveau.
Détails : [docs/profiles-and-routing.md](../../docs/profiles-and-routing.md).

<a id="code-for-free"></a>

### Coder gratuitement

`hub/free` ne route que vers des modèles figurant dans l'offre gratuite officielle d'un fournisseur : vous pouvez
donc faire tourner un agent de code sans carte bancaire. Récupérez une ou plusieurs de ces clés (toutes gratuites,
sans aucun token d'abonnement) :

| Clé | Où | Ce que vous obtenez |
|---|---|---|
| NVIDIA API Catalog | [build.nvidia.com](https://build.nvidia.com) | Kimi K3, DeepSeek V4 Pro, GLM-5.3 en essai sans facturation au token (~40 RPM) |
| Google AI Studio | [aistudio.google.com](https://aistudio.google.com) | Gemini 3.8 Flash et 3.5 Flash-Lite avec une clé sans facturation (petits plafonds quotidiens) |
| Cerebras | [cloud.cerebras.ai](https://cloud.cerebras.ai) | Qwen 3.8 27B et GPT-OSS 120B, environ 1 M de tokens/jour |
| Groq | [console.groq.com](https://console.groq.com) | GPT-OSS et Qwen 3.8 27B, 100 requêtes/jour par modèle |
| OpenRouter | [openrouter.ai](https://openrouter.ai) | Modèles `:free` comme GLM-5.3, 50 requêtes/jour (1 000 après une recharge de $10) |
| Cohere | [dashboard.cohere.com](https://dashboard.cohere.com) | Command A+, gratuit jusqu'aux limites de débit |
| SambaNova, Requesty | [cloud.sambanova.ai](https://cloud.sambanova.ai), [app.requesty.ai](https://app.requesty.ai) | GPT-OSS 120B / Gemma 4 31B, petits plafonds quotidiens |

```bash
9aihub add-key nvidia        # paste the key when prompted; repeat for each provider
9aihub add-key gemini
9aihub connect claude-code --map opus=hub/free --map sonnet=hub/free --map haiku=hub/free
```

Le filtre **Providers → Free tier** de l'application de bureau liste chaque offre gratuite avec ses limites et un lien
d'inscription. Les requêtes routées par `hub/free` sont comptées à $0 pour les modèles gratuits ; le même modèle
atteint autrement (par exemple `gemini/gemini-3.8-flash` en direct) garde son prix payant, car Gemini, Groq et Cerebras
facturent les mêmes identifiants de modèle sur les clés payantes. Les offres gratuites changent souvent et sont
limitées en débit : ajoutez plusieurs fournisseurs pour que `hub/free` puisse basculer, et gardez des modèles locaux
comme dernier niveau.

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

<a id="routing-that-keeps-agents-working"></a>

### Un routage qui garde vos agents au travail

- **Session stickiness.** Les tours suivants d'une conversation partent vers la même clé et le même modèle que le
  tour précédent tant qu'ils sont sains, pour que les caches de prompt d'Anthropic, OpenAI, DeepSeek et Gemini
  continuent de servir. Le session id de Claude Code, celui de Codex et `prompt_cache_key` sont utilisés s'ils sont
  envoyés, sinon un hash du début de la conversation. Uniquement des hashes, en mémoire, pendant une heure.
- **Récupération des tool calls.** Quand un modèle bon marché ou ouvert écrit un appel d'outil sous forme de texte
  (`<tool_call>…`, `[TOOL_CALLS]…`, un bloc JSON), le hub le transforme en vrai tool call pour votre client, mais
  seulement s'il nomme un outil déclaré et si ses arguments respectent le schéma. Sinon, le texte reste tel quel.
- **Basculement sur réponse vide.** Une réponse 200 sans texte ni tool call est relancée sur le candidat suivant
  avant que quoi que ce soit n'atteigne votre outil, streaming compris.

Détails : [docs/profiles-and-routing.md](../../docs/profiles-and-routing.md#session-stickiness).

<a id="runaway-guard-stop-agents-that-loop"></a>

### Runaway Guard : arrêter les agents qui tournent en boucle

Les agents se bloquent parfois : le même appel d'outil avec les mêmes arguments et le même résultat, encore et encore,
ou une session qui brûle bien plus de tokens que n'importe quelle tâche normale. Le hub surveille chaque session
d'agent (hashes uniquement, en mémoire) : tours identiques répétés (6 par défaut), plus de 120 requêtes par minute ou
plus de 50 M de tokens / $20 dans une session. La première fois, il **avertit** (note de route,
`x-9aihub-guard: warn`, tableau de bord) ; si la boucle continue, il **bloque** la session pendant 10 minutes avec une
erreur claire dans le format de votre outil. Les requêtes bloquées n'atteignent jamais un fournisseur. Reprenez
depuis le panneau Guard du tableau de bord ou avec `9aihub guard resume <id>` ; les clés du hub peuvent avoir leurs
propres plafonds par session. Détails : [docs/runaway-guard.md](../../docs/runaway-guard.md).

<a id="secret-shield-keys-never-leave-your-machine"></a>

### Secret Shield : vos clés ne quittent jamais votre machine

Avant qu'une requête parte chez le fournisseur, le hub masque les clés d'API et tokens trouvés dans les prompts et
résultats d'outils (OpenAI, Anthropic, Google, AWS, GitHub, Slack, Stripe, JWT, clés privées, secrets à forte entropie
dans `.env`, clés 9AIHub et, par correspondance exacte, chaque clé de fournisseur stockée dans le hub) par des
marqueurs stables comme `[REDACTED:openai_key:3f2a]`. Quand le modèle réécrit un marqueur (par exemple un agent qui
écrit votre `.env`), le hub restaure la vraie valeur sur le chemin du retour vers votre outil, streaming compris. La
table de correspondance ne vit que le temps de la requête. La raison de routage indique `shield: masked 2 secrets` ;
le tableau de bord compte les types, jamais les valeurs. `[shield] mode = "off" | "mask" | "mask_restore"`, motifs
d'allowlist et, sur un serveur, obligation possible pour les clés du hub.
Détails : [docs/secret-shield.md](../../docs/secret-shield.md).

<a id="prove-the-cheapest-model-that-can-do-your-work"></a>

### Prove : le modèle le moins cher capable de faire *votre* travail

Les benchmarks disent peu de choses sur votre code. `9aihub prove scan` parcourt votre historique git, choisit les
commits qui modifient code et tests ensemble, puis vérifie chacun dans une copie jetable : les tests du commit doivent
échouer sur le parent et passer sur le commit (deux fois, pour écarter les tests instables). Ça ne coûte rien et
n'envoie votre code nulle part. `9aihub prove run --models a/x,b/y --dry-run` affiche le plan et une estimation du
coût d'après les prix du catalogue. Une vraie exécution fait refaire les tâches à chaque modèle via le hub avec le
même harness intégré (les commandes du modèle tournent dans un sandbox Docker ou bubblewrap sans réseau), note chaque
tentative avec les tests d'origine du commit, et `9aihub prove report` affiche par modèle le taux de réussite avec un
intervalle à 95 %, le coût par tâche résolue et le temps médian.

**Les vraies exécutions coûtent de l'argent et envoient votre code aux modèles indiqués : elles sont donc désactivées
par défaut.** Il faut `[prove] allow_paid = true`, un `--budget-usd` explicite (appliqué par une clé du hub temporaire,
révoquée ensuite) et `--yes`. Détails : [docs/prove.md](../../docs/prove.md).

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

<a id="quota-tracking"></a>

### Suivi des quotas

La page **Quota** montre la consommation de chaque clé de fournisseur et de chaque clé du hub, ainsi que la date de
remise à zéro, avec une alerte à 80 %. Les chiffres viennent des en-têtes de limite de débit que les fournisseurs
envoient déjà (OpenAI, Anthropic, Groq et autres API de style OpenAI, et OpenRouter sur un `429`), des endpoints
d'informations de clé d'OpenRouter et de DeepSeek si vous les activez, ou de limites que vous saisissez vous-même
(requêtes, tokens ou dollars par jour ou par mois, avec heure, jour et fuseau de remise à zéro), comptées par le hub.
Une clé épuisée est ignorée jusqu'à sa remise à zéro. Le hub ne dépense jamais une requête pour vérifier un quota et
ne lit jamais de tokens d'abonnement. Détails : [docs/quota.md](../../docs/quota.md).

<a id="combo-models"></a>

### Modèles combo

Donnez un nom à votre propre modèle, par exemple `my-coder`, et associez-lui une liste ordonnée de cibles
`provider/model` avec une stratégie de fallback, de round-robin pondéré ou du moins cher d'abord. N'importe quel
client peut l'appeler sur `/v1`, il apparaît dans `/v1/models`, et les listes de modèles autorisés des clés du hub
s'appliquent aussi à ses cibles.

```sh
9aihub combo add my-coder anthropic/claude-sonnet-5-5 openai/gpt-6.2-sol
```

Gérez les combos sur la page **Combos** (glisser-déposer pour réordonner, tester quelle cible répond) ou avec
`9aihub combo add|list|rm|test`. Détails : [docs/combos.md](../../docs/combos.md).

<a id="free-model--price-updates"></a>

### Mises à jour gratuites des modèles et des prix

Nouveaux modèles, changements de prix, fenêtres de contexte et offres gratuites arrivent sur votre hub le jour même
de leur fusion, sans mise à niveau. D'autres routeurs vendent ça sous abonnement ; ici, c'est gratuit. Chaque
modification de [`providers/`](../../providers/) produit un catalogue signé ; le hub le vérifie une fois par jour,
contrôle la signature Ed25519, refuse les fichiers plus anciens ou trop gros et conserve la dernière copie valide hors
ligne. Il ne met à jour que des données : il ne change jamais l'endpoint ni l'authentification d'un fournisseur que
vous utilisez déjà, et vos propres fichiers de fournisseur l'emportent toujours. La requête est anonyme (aucun
identifiant, aucune télémétrie). Désactivez-la avec `[catalog] auto_update = false`, ou consultez la version et
cliquez sur **Check now** dans **Settings → Model catalog** et via `9aihub catalog status|update`. La vérification ne
tourne que dans les builds qui embarquent la clé publique du catalogue ; tant que les mainteneurs ne l'ont pas publiée
([configuration mainteneur](../../docs/catalog.md#maintainer-setup-one-time)), le hub n'envoie aucune requête et
utilise les données intégrées au binaire. Détails : [docs/catalog.md](../../docs/catalog.md).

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

<a id="remote-access-accounts-and-hub-keys"></a>

### Accès à distance, comptes et clés du hub

Utilisez le hub de partout sur votre propre domaine (`https://hub.example.com`). Dans **Settings › Public access**,
collez un token d'API Cloudflare, choisissez une zone et un sous-domaine, et le hub configure un Cloudflare Tunnel et
son enregistrement DNS. Il lance votre `cloudflared` installé ; rien n'est embarqué. Pas de domaine ? Utilisez un
tunnel rapide `trycloudflare.com`. L'accès public est désactivé par défaut, et rien n'est anonyme sur le nom d'hôte
public :

- **Comptes.** Le propriétaire obtient le tableau de bord complet après connexion (mot de passe argon2id et 2FA TOTP
  facultative). Les comptes de base que vous créez voient la consommation de leurs propres clés et peuvent discuter
  via leurs clés.
- **Clés du hub** (`sk-hub-u-…`). Donnez à chaque personne ou outil sa propre clé, avec plafonds de tokens quotidiens
  et mensuels, plafonds en USD, requêtes par minute, globs de modèles et date d'expiration. Au-delà d'une limite, la
  requête reçoit un `429` ou un `403` au format d'erreur du client, qui indique la limite et sa remise à zéro. Les
  clés sont stockées sous forme de hash, affichées une seule fois et révoquées instantanément.
- **Journal d'audit** des connexions, échecs de connexion et modifications de clés, d'utilisateurs et de
  configuration, avec l'IP du client.

Détails : [docs/remote-access.md](../../docs/remote-access.md).

<a id="run-it-for-your-team-vps--docker"></a>

### Faites-le tourner pour votre équipe (VPS / Docker)

Un seul hub pour toute l'entreprise : l'admin ajoute les clés d'API que paie l'entreprise, et chaque salarié reçoit un
compte et sa propre clé du hub avec des limites de tokens, d'USD, de débit et de modèles. Le **mode serveur** traite
chaque requête comme publique : connexion du propriétaire (+ 2FA) pour le tableau de bord, clés du hub pour `/v1`,
pas de token d'admin en HTTP et pas de CLI Bridge (les abonnements sont personnels). Les clés de fournisseur sont
chiffrées au repos avec une clé que vous gardez hors du volume de données. Sur un serveur, `hub/free` ignore les clés
d'essai NVIDIA NIM et Cohere, car leurs conditions d'essai couvrent l'évaluation personnelle du titulaire de la clé,
pas un hub d'entreprise partagé (l'admin peut les réactiver).

```sh
git clone https://github.com/modoro-digital/9AiHub.git && cd 9AiHub/deploy
cp .env.example .env                                  # HUB_DOMAIN=hub.example.com
mkdir -p secrets && openssl rand -hex 32 > secrets/9aihub_secrets_key
sudo chown 10001:10001 secrets/9aihub_secrets_key && sudo chmod 400 secrets/9aihub_secrets_key
docker compose up -d                                  # 9AIHub + Caddy (automatic HTTPS)
docker compose exec 9aihub 9aihub user add admin --owner
```

Le fichier compose récupère `ghcr.io/modoro-digital/9aihub` (linux/amd64 et linux/arm64 ; épinglez une version avec
`NINEAIHUB_VERSION=0.3.0` dans `deploy/.env`). L'image est poussée par le workflow de release : elle apparaît donc un
peu après les fichiers de la release. Pour la construire depuis ce checkout, décommentez la ligne `build:` de
`deploy/docker-compose.yml`.

Connectez-vous ensuite sur `https://hub.example.com`. Sans Docker : `9aihub serve --server --public-url
https://hub.example.com` derrière n'importe quel reverse proxy TLS, avec l'unité systemd de
[`deploy/9aihub.service`](../../deploy/9aihub.service). Sauvegardes, mises à niveau, rotation des clés et pare-feu :
[docs/server-mode.md](../../docs/server-mode.md).

<a id="supported-tools"></a>

## Outils pris en charge

| Client | Configuration | Comment |
|---|---|---|
| **Claude Code** | Automatique + mappage de modèles | Définit `ANTHROPIC_BASE_URL` et `ANTHROPIC_AUTH_TOKEN` dans `~/.claude/settings.json`. Peut aussi mapper les niveaux Opus / Sonnet / Haiku, les sous-agents et le modèle de démarrage vers n'importe quelle cible 9AIHub (`9aihub connect claude-code --map opus=hub/best --map haiku=hub/cheap`). |
| **OpenCode** | Automatique + mappage de modèles | Ajoute un fournisseur `9aihub` (`@ai-sdk/openai-compatible`), `model` et éventuellement `small_model` à `~/.config/opencode/opencode.json`. |
| **Qwen Code** | Automatique + mappage de modèles | Ajoute une entrée `modelProviders.openai`, sélectionne le type d'authentification OpenAI et définit `model.name` dans `~/.qwen/settings.json`. |
| **Factory Droid** | Automatique + mappage de modèles | Ajoute jusqu'à trois entrées `9AIHub · <model>` à `customModels` dans `~/.factory/settings.json`. |
| **DeepSeek Harness** | Automatique | Définit `DEEPSEEK_BASE_URL` et `DEEPSEEK_API_KEY` dans `~/.dsh/.env` (`9aihub connect dsh`). Sa route DeepSeek parle Anthropic Messages ; mappez `deepseek-*` avec `model_map`. |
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

Généré à partir de [`providers/*.toml`](../../providers/) : 118 fournisseurs d'API et locaux (les trois entrées CLI
Bridge à activer soi-même sont traitées dans [CLI Bridge](#cli-bridge-experimental-opt-in)). Prix et listes de
modèles vérifiés les 2026-12-21 et 2026-12-22. Le tableau complet avec identifiants, niveaux, nombre de modèles,
offres gratuites et notes se trouve dans le [README en anglais](../../README.md#providers).

- **Labos de modèles (16) :** OpenAI, Anthropic, Google Gemini, xAI, Mistral, Cohere, DeepSeek, Meta, Amazon Nova, AI21, Arcee, Reflection AI, Sakana AI, poolside, WRITER, Upstage
- **Inférence rapide et clouds GPU (28) :** Groq, Cerebras, Fireworks, Together, Hyperbolic, Nebius, Chutes, SambaNova, DeepInfra, Novita, Baseten, Parasail, FriendliAI, Crusoe, GMI Cloud, Featherless, Inception, Morph, Doubleword, Tenstorrent, W&B (CoreWeave), Prime Intellect, NEAR AI, Phala, Tinfoil, Synthetic, Tinker, Ollama Cloud
- **Passerelles et agrégateurs (13) :** OpenRouter, NVIDIA NIM, Vercel AI Gateway, Requesty, Hugging Face, AI/ML API, Kilo, LLM Gateway, OpenCode Console, Abacus.AI, Poe, Venice, Cortecs
- **Hyperscalers et plateformes (8) :** Amazon Bedrock, Azure OpenAI, Cloudflare Workers AI, Oracle OCI, Snowflake Cortex, DigitalOcean, Vultr, Hetzner
- **Europe (8) :** Scaleway, OVHcloud, STACKIT, Infomaniak, evroc, Berget, Regolo, CloudFerro
- **Chine et Asie (22) :** Qwen (Model Studio, Bailian), Z.ai / Zhipu, Moonshot Kimi (+ Chine), MiniMax (+ Chine), SiliconFlow (+ Chine), StepFun, Baidu Qianfan, Volcano Engine Ark, BytePlus, Tencent TokenHub, Huawei MaaS, SenseNova, Xiaomi MiMo, LongCat, Qiniu, ModelScope, Sarvam
- **Serveurs locaux, sans clé (23) :** Ollama, LM Studio, vLLM, llama.cpp, Jan, SGLang, LocalAI, TGI, Docker Model Runner, Xinference, LiteLLM Proxy, KoboldCpp, TabbyAPI, GPT4All, text-generation-webui, Lemonade, mistral.rs, exo, LMDeploy, llamafile, RamaLama, llama-swap, MLX LM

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
- **Les secrets sont masqués avant de partir.** Le [Secret Shield](../../docs/secret-shield.md) remplace les clés
  d'API, tokens, clés privées, secrets de `.env` et chaque clé de fournisseur stockée dans le hub par des marqueurs
  avant qu'une requête parte chez un fournisseur, et ne les restaure que dans la réponse à votre outil local. La
  correspondance vit en mémoire le temps d'une requête ; les journaux et le tableau de bord ne voient que des
  nombres et des types.
- **Les agents incontrôlables sont arrêtés.** Le [Runaway Guard](../../docs/runaway-guard.md) avertit, puis bloque
  une session d'agent qui boucle ou dépense trop, en mémoire et uniquement à partir de hashes.
- **L'accès public est opt-in et jamais anonyme.** Sur le nom d'hôte public, le tableau de bord exige un compte
  (cookies `Secure; HttpOnly; SameSite=Strict`, tokens CSRF, limite de débit et verrouillage à la connexion) et
  `/v1/*` exige une clé du hub. Le token d'admin y est refusé.
- **Aucune télémétrie.** 9AIHub ne parle qu'aux fournisseurs que vous configurez : pas d'analytics, pas de rapports de
  plantage. Seule exception, désactivable : la vérification du [catalogue de modèles](../../docs/catalog.md), une fois
  par jour, un `GET` anonyme d'un fichier public et signé sur GitHub (aucun identifiant, seulement
  `User-Agent: 9aihub/<version>`). Désactivez-la avec `[catalog] auto_update = false`.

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

<a id="cli-bridge-experimental-opt-in"></a>

### CLI Bridge (expérimental, opt-in)

Le *CLI Bridge* lance **votre propre CLI officielle installée, non modifiée** (Claude Code `claude -p`, `codex exec`,
Gemini CLI), qui se connecte via le parcours du fournisseur lui-même. 9AIHub se contente de lancer la CLI en
sous-processus, dans un dossier temporaire vide, avec les outils propres de la CLI désactivés ou restreints. Il ne lit
jamais les fichiers d'identifiants de la CLI.

```sh
claude login                      # the vendor's own sign-in, once
9aihub bridge test claude-cli
9aihub bridge enable claude-cli   # then use hub/subscription or claude-cli/default
```

Les limites, sans détour : texte uniquement (les requêtes avec des outils client contournent le bridge par défaut),
quelques secondes de démarrage par requête, chaque CLI ajoute son propre prompt système, requêtes locales
uniquement, deux exécutions simultanées par CLI par défaut, et le coût apparaît à $0 "subscription". **Il lance votre
CLI officielle ; vous êtes responsable du respect des conditions de votre fournisseur, et l'usage visé est personnel
et interactif.** Détails : [docs/cli-bridge.md](../../docs/cli-bridge.md).

<a id="roadmap"></a>

## Feuille de route

**Prochaines étapes**
- **Reroutage automatique en cas de dépassement de contexte** vers un modèle à plus grand contexte
- **Builds de bureau signés** (notarisation macOS, signature de code Windows), puis un cask Homebrew pour l'application de bureau

Hors périmètre : fournisseurs « gratuits » par scraping web, interception MITM, réutilisation de tokens d'abonnement, endpoints image/audio.

<a id="faq"></a>

## Questions fréquentes

### 9AIHub est-il gratuit et open source ?

Oui. Le code est sous licence MIT et se trouve sur GitHub. 9AIHub lui-même ne coûte rien : vous payez directement les fournisseurs
pour ce que vous consommez avec vos propres clés d'API, ou vous utilisez des offres gratuites (Cohere, NVIDIA NIM) et des modèles
locaux via Ollama.

### Envoie-t-il mes prompts ailleurs que chez le fournisseur que je choisis ?

Non. Il n'y a aucun serveur 9AIHub au milieu. Le routeur tourne sur votre machine, écoute sur `127.0.0.1` et envoie
chaque requête directement au fournisseur choisi par votre profil. Il n'y a pas de télémétrie, et le registre ne
stocke que des métadonnées, jamais de prompts ni de réponses. Un prompt envoyé à un fournisseur cloud quitte bien sûr
votre machine, puisque ce fournisseur doit le lire, mais les clés d'API et tokens qu'il contient sont d'abord masqués
par le [Secret Shield](../../docs/secret-shield.md). Routez vers Ollama si vous voulez que tout reste en local.
Voir [Confidentialité et sécurité](#privacy--security).

### Quels outils fonctionnent ?

Claude Code, Codex CLI, OpenCode, Qwen Code, Factory Droid et DeepSeek Harness se connectent automatiquement. Cline, Roo
Code, Kilo Code, Continue, Zed, Crush, Goose et Aider demandent quelques étapes manuelles que 9AIHub affiche
pour vous. Tout autre outil qui parle OpenAI Chat Completions, l'OpenAI Responses API ou Anthropic
Messages fonctionne aussi. Cursor, non, car il appelle les endpoints personnalisés depuis ses propres serveurs.
Voir [Outils pris en charge](#supported-tools).

### Puis-je utiliser mon abonnement Claude ou ChatGPT ?

Pas via ses tokens. 9AIHub fonctionne avec des clés d'API officielles et ne lit, ne stocke ni ne relaie jamais les
tokens OAuth d'abonnement. Le [CLI Bridge](#cli-bridge-experimental-opt-in), expérimental et opt-in, pilote à la place
votre propre CLI officielle installée. Sinon, utilisez des clés d'API, des offres gratuites ou des modèles locaux.
Voir [Abonnements et conditions d'utilisation](#subscriptions--terms-of-service).

### Mon équipe peut-elle partager un seul hub ?

Oui. Faites-le tourner sur un VPS en [mode serveur](#run-it-for-your-team-vps--docker) : l'admin ajoute les clés d'API
que paie l'entreprise et donne à chacun un compte et une clé du hub avec ses propres limites de tokens, d'USD, de
débit et de modèles, avec un journal d'audit. Partagez des clés d'API de cette façon, pas des abonnements personnels :
Claude Pro/Max, ChatGPT Plus et les offres similaires sont nominatifs, c'est pourquoi le CLI Bridge est désactivé en
mode serveur.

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
