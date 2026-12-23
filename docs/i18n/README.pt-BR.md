<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../../docs/images/brand/logo-b-lockup-dark-bg.png">
  <img alt="9AIHub" src="../../docs/images/brand/logo-b-lockup-light-bg.png" width="360">
</picture>

**O roteador de IA que você realmente pode rodar no trabalho.**

**Feito em Rust 🦀.** Um único endpoint local para Claude Code, Codex, Cline, OpenCode e muito mais.

Um único binário nativo de ~15 MB, seguro em memória, com cerca de 26 MB de RAM em repouso. Sem Node, sem Docker.<br>
Fallback inteligente, várias chaves por provedor, roteamento explicável e menos tokens gastos com saída barulhenta de ferramentas.

[![CI](https://github.com/modoro-digital/9AiHub/actions/workflows/ci.yml/badge.svg)](https://github.com/modoro-digital/9AiHub/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/modoro-digital/9AiHub?include_prereleases&sort=semver)](https://github.com/modoro-digital/9AiHub/releases)
[![Downloads](https://img.shields.io/github/downloads/modoro-digital/9AiHub/total)](https://github.com/modoro-digital/9AiHub/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](../../LICENSE)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-dea584?logo=rust&logoColor=white)](https://www.rust-lang.org)
[![Platforms](https://img.shields.io/badge/platform-macOS%20%C2%B7%20Windows%20%C2%B7%20Linux-lightgrey)](https://github.com/modoro-digital/9AiHub/releases)
[![GitHub stars](https://img.shields.io/github/stars/modoro-digital/9AiHub?style=social)](https://github.com/modoro-digital/9AiHub/stargazers)

[Início rápido](#quick-start) · [Recursos](#features) · [Ferramentas suportadas](#supported-tools) · [Provedores](#providers) · [FAQ](#faq) · [Changelog](../../CHANGELOG.md)

[🇬🇧 English](../../README.md) · [🇨🇳 简体中文](README.zh-CN.md) · [🇯🇵 日本語](README.ja.md) · [🇰🇷 한국어](README.ko.md) · [🇪🇸 Español](README.es.md) · 🇧🇷 **Português (Brasil)** · [🇷🇺 Русский](README.ru.md) · [🇩🇪 Deutsch](README.de.md) · [🇫🇷 Français](README.fr.md) · [🇻🇳 Tiếng Việt](README.vi.md) · [🇮🇩 Bahasa Indonesia](README.id.md)

> Esta tradução cobre o download v0.2.0. Para as novidades em `main` (118 provedores, camadas gratuitas, acompanhamento de cota, modelos combo, contas e chaves do hub, hub da equipe em VPS, CLI Bridge) veja o [README em inglês](../../README.md).

![App desktop do 9AIHub: visão geral](../../docs/images/overview.png)

</div>

> [!NOTE]
> Esta tradução pode estar atrás do README em inglês, que é a fonte oficial. Melhorias via pull request são bem-vindas.

> **Status: v0.2.** Roteador, CLI e app desktop funcionam de ponta a ponta com chaves de API de 22 provedores
> e 13 ferramentas de programação. É um software jovem: espere arestas e possíveis mudanças de configuração antes da 1.0.
> Bugs e ideias são bem-vindos em [Issues](https://github.com/modoro-digital/9AiHub/issues).

---

<a id="why-9aihub"></a>

## Por que 9AIHub

Você usa o Claude Code em um terminal, o OpenCode em outro e o Cline no editor. Cada um quer sua própria chave,
sua própria base URL, seu próprio arquivo de configuração. Quando uma chave bate no rate limit, seu agente trava.
Quando você quer saber quanto tudo isso custa, abre cinco painéis.

| O problema | O que o 9AIHub faz |
|---|---|
| Cada ferramenta precisa de configuração separada | `9aihub connect claude-code` escreve a configuração para você, com backup. `9aihub disconnect` desfaz. |
| Um 429 e seu agente para | Os **perfis** fazem fallback entre camadas e provedores antes que o primeiro byte chegue à sua ferramenta. |
| "Por que ele usou *aquele* modelo?" | Toda requisição registra **por que** foi roteada para onde foi: quais candidatos foram pulados e o motivo. |
| Várias chaves para um provedor | Round-robin **multiconta** com cooldown por chave. Uma chave limitada descansa; as outras continuam trabalhando. |
| Agentes colam `git diff`, logs de teste e de build enormes no contexto | O **Squeeze** comprime a saída barulhenta das ferramentas antes do envio. Nunca mexe em leituras de arquivo. |
| Nenhuma ideia de quanto você gasta | Um **livro-razão de economia** registra tokens, custo e o que o Squeeze economizou, por requisição e por dia. |
| Gasto fora de controle | **Orçamentos diários** por camada. Quando uma camada atinge o teto, o roteamento segue para a próxima. |

Velocidade de proxy não é o argumento aqui. Sua latência vem do modelo, não do roteador. O que importa
é configurar com um comando, um roteamento que você consegue explicar e custos que você consegue ver.

<a id="how-it-works"></a>

## Como funciona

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

1. Sua ferramenta envia uma requisição normal de OpenAI Chat Completions, OpenAI Responses ou Anthropic Messages.
2. O 9AIHub a decodifica para um formato interno único, aplica o Squeeze nos resultados de ferramentas e escolhe uma lista
   ordenada de candidatos a partir do seu perfil.
3. Ele traduz a requisição para o wire format do provedor (OpenAI, Anthropic ou Gemini), devolve a resposta em streaming
   no formato *da sua ferramenta* e grava metadados em um livro-razão SQLite local.

<a id="quick-start"></a>

## Início rápido

### 1. Instalação

```bash
# From source (Rust 1.85+; on Debian/Ubuntu first: sudo apt-get install pkg-config libdbus-1-dev)
cargo install --locked --git https://github.com/modoro-digital/9AiHub nineaihub
```

- **Binários pré-compilados** para Linux (x86_64, aarch64), macOS (Intel, Apple Silicon) e Windows (x86_64)
  são anexados a cada [GitHub Release](https://github.com/modoro-digital/9AiHub/releases), com somas SHA-256.
- Os instaladores do **app desktop** (`.dmg`, `.msi`/`.exe`, `.AppImage`/`.deb`) estão na mesma página de release.
  Por enquanto não são assinados.
- **Homebrew** (macOS, Linux): `brew install modoro-digital/tap/9aihub` (CLI com o painel embutido; o app desktop ainda não tem cask porque não é assinado).

<a id="opening-the-unsigned-desktop-app"></a>

#### Abrindo o app desktop não assinado

As builds desktop ainda não têm assinatura de código, então seu sistema operacional vai avisar na primeira vez que você abri-las.
Se quiser ter certeza de que o arquivo é nosso, confira antes a soma SHA-256 na página de release.

- **macOS:** abra o `.dmg`, arraste o 9AIHub para Aplicativos e abra-o uma vez; o macOS vai bloquear.
  Vá em **Ajustes do Sistema → Privacidade e Segurança**, role para baixo e clique em **Abrir Mesmo Assim**; depois confirme.
  (A partir do macOS 15 Sequoia, clique direito → Abrir não funciona mais para apps não assinados.)
  Se o macOS disser que o app "está danificado", rode `xattr -dr com.apple.quarantine /Applications/9AIHub.app` uma vez.
- **Windows:** o SmartScreen mostra "Windows protected your PC". Clique em **More info** e depois em **Run anyway**.
- **Linux:** `chmod +x 9AIHub_*.AppImage` e execute, ou instale o `.deb`.

Prefere não rodar apps não assinados? Use a CLI (`cargo install` acima) e abra o painel
no navegador em `http://127.0.0.1:31391/`.

### 2. Rode, adicione uma chave, conecte sua ferramenta

```bash
9aihub                                          # start the router on http://127.0.0.1:31391
echo "$ANTHROPIC_API_KEY" | 9aihub add-key anthropic   # key is read from stdin, stored in your OS keychain
9aihub connect claude-code                      # point Claude Code at 9AIHub (backup + reversible)
```

Reinicie o `claude`, rode `/status` e você deve ver a base URL do 9AIHub. Pronto.
Adicione mais chaves (`openai`, `gemini`, `openrouter`, `deepseek`) e o perfil padrão `hub/balanced`
passa a usá-las como fallback.

Passo a passo completo: [docs/getting-started.md](../../docs/getting-started.md).

<a id="cli-at-a-glance"></a>

### A CLI em resumo

| Comando | O que faz |
|---|---|
| `9aihub` / `9aihub serve [--host H] [--port P]` | Roda o roteador (comando padrão) |
| `9aihub connect <client>` | Configura um cliente para usar o 9AIHub (clientes automáticos) ou imprime os passos manuais exatos |
| `9aihub disconnect <client>` | Remove apenas o que o 9AIHub escreveu e restaura os valores sobrescritos |
| `9aihub clients` | Lista os clientes suportados: detectados, conectados, automáticos ou manuais |
| `9aihub status` | Mostra se o roteador está rodando, o endereço e os números de hoje |
| `9aihub key [--show]` | Imprime sua chave de cliente local `sk-hub-…` (mascarada, exceto com `--show`) |
| `9aihub add-key <provider> [--label L] [--base-url URL]` | Adiciona uma conta de provedor; a chave é lida do stdin (ou solicitada) |
| `9aihub providers` | Lista os provedores e suas contas configuradas |
| `9aihub doctor [--network]` | Verifica configuração, porta, banco de dados, segredos e setup dos clientes; `--network` também envia uma pequena requisição de teste por conta |

<a id="features"></a>

## Recursos

### Perfis: escolha uma estratégia, não um modelo

Envie o nome de modelo `hub/<profile>` e o 9AIHub percorre as camadas do perfil em ordem. Dentro de uma camada,
os targets são tentados em ordem, e as contas de cada provedor giram em round-robin. Envie um nome concreto
(`anthropic/claude-sonnet-5-5`, ou só `claude-sonnet-5-5`) para ignorar os perfis.

**`hub/best`**: os modelos mais fortes primeiro; só faz fallback em caso de falha.

| Camada | Targets |
|---|---|
| frontier | Claude Fable 5.2, GPT-6.3 Astra, Gemini 4 Carbon (direto, depois via OpenRouter) |
| strong | Claude Opus 5.5, Gemini 4 Argon, Claude Opus 5.5 via OpenRouter |

**`hub/balanced`** (padrão): modelos médios fortes, depois provedores baratos, depois local.

| Camada | Targets |
|---|---|
| primary | Claude Sonnet 5.5, GPT-6.2 Sol, Gemini Helium (direto, depois via OpenRouter) |
| cheap | DeepSeek V4 Pro, DeepSeek V4.1 Flash (direto, depois OpenRouter), Gemini 3.8 Flash, Claude Haiku 5.5, GPT-6 Luna, … |
| local | Ollama `qwen3-coder`, `qwen3.5` |

**`hub/cheap`**: os modelos capazes mais baratos primeiro, depois local.

| Camada | Targets |
|---|---|
| cheap | DeepSeek V4.1 Flash, Claude Haiku 5.5, GPT-6 Luna, Gemini 3.5 Flash-Lite, DeepSeek V4 Pro (direto e via OpenRouter) |
| local | Ollama `qwen3-coder`, `qwen3.5` |

Perfis são configuração simples: edite, adicione os seus e defina um orçamento diário por camada.
Detalhes: [docs/profiles-and-routing.md](../../docs/profiles-and-routing.md).

### Roteamento explicável

Cada requisição no log traz um motivo de roteamento, por exemplo:

```
model_map 'claude-*' → hub/balanced; balanced/cheap #2: deepseek/deepseek-flash via 'personal'
(skipped: anthropic key 'work' cooling down 42s for claude-sonnet-5-5, openai/gpt-6.2-sol: no enabled openai account, …)
```

Os erros são classificados antes de decidir o que fazer. Falhas de autenticação e de cota colocam **aquela chave** em cooldown;
rate limits aplicam backoff **naquela chave e naquele modelo**; 5xx e timeouts recebem um cooldown curto; uma requisição
inválida volta para você tal como veio e nunca coloca uma chave saudável em cooldown. O fallback só acontece antes do primeiro
token ser transmitido, então você nunca recebe metade de uma resposta de um modelo e metade de outro.

### Squeeze: saída de ferramentas menor, mesmo sinal

Agentes de programação colam a saída bruta de comandos no contexto: 300 linhas de testes passando, progresso do `npm install`,
listagens recursivas, diffs gigantes. O Squeeze reescreve esses resultados antes de irem para o provedor:
remove ANSI e redesenhos de progresso, mantém os testes que falham e descarta os que passam, resume
listagens, elimina linhas de build repetidas e corta saídas grandes demais em início + fim.

Nos nossos 10 fixtures reais gravados (cargo/pytest/go test, cargo build, npm install, git
diff/status/log, `ls -R`, `rg`), o Squeeze reduz o texto dos resultados de ferramentas em **82,6%** no total (de 64%
a 99,6% por fixture; `git diff` 32%). Esses fixtures são barulhentos de propósito. Uma sessão real também
carrega prompts de sistema, código e leituras de arquivo que o Squeeze nunca toca, então **espere bem menos por
sessão: a meta de projeto é algo entre 20 e 40% menos tokens de entrada em sessões de agente com uso intenso de ferramentas.**
Ainda não medimos sessões completas; trate essa faixa como meta, não como medição.

O Squeeze **nunca** modifica ferramentas de leitura de arquivo (`Read`, `read_file`, `view`, …) nem comandos no estilo
`cat`/`head`/`sed`, porque a próxima chamada Edit do seu agente precisa bater exatamente com esses bytes. Erros curtos
(menos de 4.000 caracteres) passam intactos. A saída nunca fica maior.
Detalhes: [docs/squeeze.md](../../docs/squeeze.md).

### Livro-razão de economia

Cada requisição registra tokens de entrada/saída, leituras/escritas de cache, custo (pelos preços TOML do provedor),
tokens economizados pelo Squeeze e o valor em dólares dessa economia. O app desktop mostra totais de
hoje, 7 e 30 dias.

### Round-robin multiconta

Adicione várias chaves para o mesmo provedor (`--label work`, `--label personal`). O roteador alterna
entre elas e acompanha a saúde de cada chave: estado de cooldown, último erro, latência, sucessos e falhas.

### Orçamentos

Defina `daily_budget_usd` em qualquer camada. Quando o gasto de hoje nessa camada atinge o teto, a camada é
pulada (e o motivo de roteamento diz isso) até o dia seguinte.

### App desktop

Um app de bandeja em Tauri 2 (React + TypeScript) com o roteador rodando no mesmo processo: visão geral, fluxo de requisições
ao vivo com motivos de roteamento, provedores e chaves, perfis, conexão de clientes com um clique, configurações
e uma paleta de comandos ⌘K. Fechar a janela mantém o roteador rodando na bandeja.

![Requisições ao vivo](../../docs/images/live.png)

Detalhes: [docs/desktop.md](../../docs/desktop.md).

### Painel web e compartilhamento somente leitura

`9aihub serve` também serve o painel em `http://127.0.0.1:31391/`. `9aihub share` imprime um
**link somente leitura** para o seu celular ou outro computador: fluxo ao vivo, uso e saúde dos provedores, mas sem
chaves, prompts ou configurações. Adicione `--tunnel cloudflare` ou `--tunnel tailscale` para acessar de outra
rede (usando ferramentas que você já tem instaladas; nada vem embutido). Revogue quando quiser com
`9aihub share --revoke`. Detalhes: [docs/remote-dashboard.md](../../docs/remote-dashboard.md).

<a id="supported-tools"></a>

## Ferramentas suportadas

| Cliente | Configuração | Como |
|---|---|---|
| **Claude Code** | Automática + mapeamento de modelos | Define `ANTHROPIC_BASE_URL` e `ANTHROPIC_AUTH_TOKEN` em `~/.claude/settings.json`. Opcionalmente mapeia as camadas Opus / Sonnet / Haiku, os subagentes e o modelo inicial para qualquer target do 9AIHub (`9aihub connect claude-code --map opus=hub/best --map haiku=hub/cheap`). |
| **OpenCode** | Automática + mapeamento de modelos | Adiciona um provedor `9aihub` (`@ai-sdk/openai-compatible`), `model` e opcionalmente `small_model` em `~/.config/opencode/opencode.json`. |
| **Qwen Code** | Automática + mapeamento de modelos | Adiciona uma entrada `modelProviders.openai`, seleciona o tipo de autenticação OpenAI e define `model.name` em `~/.qwen/settings.json`. |
| **Factory Droid** | Automática + mapeamento de modelos | Adiciona até três entradas `9AIHub · <model>` em `customModels` no `~/.factory/settings.json`. |
| **Cline**, **Roo Code**, **Kilo Code** | Manual | Provedor OpenAI Compatible com base URL `http://127.0.0.1:31391/v1` e sua chave `sk-hub-…`. Essas extensões guardam as configurações no armazenamento do editor, então não conseguimos escrevê-las. |
| **Continue** | Manual | Um modelo `provider: openai` com `apiBase` em `~/.continue/config.yaml`. |
| **Zed** | Manual | `language_models.openai_compatible` nas configurações do Zed; a chave vai no Agent Panel. |
| **Crush**, **Goose**, **Aider** | Manual | Provedor de completions personalizado (`crushrc`), provedor OpenAI com `OPENAI_HOST` (`goose configure`), ou `openai-api-base` + `openai/<model>` (aider). |
| **Codex CLI** | Automática + mapeamento de modelos | Adiciona um provedor `[model_providers.9aihub]` com `wire_api = "responses"` mais `model_provider` e `model` em `~/.codex/config.toml`. O Codex conversa com a **Responses API** da OpenAI no 9AIHub (`/v1/responses`), que roteia para qualquer provedor. |
| **Cursor** | Não suportado | O Cursor chama endpoints personalizados a partir dos próprios servidores, então um hub em `127.0.0.1` fica inacessível para ele. Expor o 9AIHub à internet não é suportado nem recomendado. |

O `connect` faz backup do arquivo original uma vez (`<file>.9aihub.bak`), grava de forma atômica, se recusa a mexer em
um arquivo que não consegue interpretar e registra exatamente o que mudou para que o `disconnect` restaure só isso.
Detalhes e fontes por cliente: [docs/clients.md](../../docs/clients.md).

Qualquer outra ferramenta que fale OpenAI Chat Completions, a OpenAI Responses API (sem estado) ou Anthropic
Messages também funciona: aponte-a para
`http://127.0.0.1:31391/v1` (OpenAI) ou `http://127.0.0.1:31391` (Anthropic) com sua chave `sk-hub-…`.

<a id="providers"></a>
<a id="supported-providers"></a>

## Provedores suportados

Gerado a partir de [`providers/*.toml`](../../providers/). Preços e listas de modelos verificados em 2026-12-21.

| Provedor | Id | Camada padrão | Wire format | Modelos | Observações |
|---|---|---|---|---|---|
| Alibaba Cloud Model Studio (Qwen) | `dashscope` | cheap | `openai-chat` | 3 | Região internacional (Singapura); as chaves são vinculadas à região |
| Anthropic | `anthropic` | paid | `anthropic-messages` | 4 | |
| Cerebras | `cerebras` | cheap | `openai-chat` | 3 | Limites de contexto do plano pago |
| Chutes | `chutes` | paid | `openai-chat` | 4 | Catálogo aberto |
| Cohere | `cohere` | free | `openai-chat` | 1 | OpenAI Compatibility API; Command A+ grátis até os rate limits |
| DeepSeek | `deepseek` | cheap | `openai-chat` | 2 | |
| Fireworks AI | `fireworks` | paid | `openai-chat` | 4 | Catálogo aberto: qualquer caminho `accounts/<owner>/models/<model>` |
| Google Gemini | `gemini` | paid | `gemini` | 6 | |
| Groq | `groq` | cheap | `openai-chat` | 3 | |
| Hyperbolic | `hyperbolic` | paid | `openai-chat` | 5 | Catálogo aberto; tool calling documentado só para modelos GLM |
| MiniMax | `minimax` | cheap | `anthropic-messages` | 4 | Endpoint compatível com Anthropic |
| Mistral AI | `mistral` | paid | `openai-chat` | 4 | |
| Moonshot AI (Kimi) | `moonshot` | cheap | `anthropic-messages` | 3 | Endpoint compatível com Anthropic |
| Nebius Token Factory | `nebius` | paid | `openai-chat` | 8 | Catálogo aberto |
| NVIDIA NIM (API Catalog) | `nvidia` | free | `openai-chat` | 3 | Catálogo aberto; endpoints de teste gratuitos, sem preço por token |
| Ollama (local) | `ollama` | local | `openai-chat` | 4 | Catálogo aberto: qualquer tag de modelo baixada; sem chave |
| OpenAI | `openai` | paid | `openai-chat` | 4 | |
| OpenRouter | `openrouter` | paid | `openai-chat` | 11 | Catálogo aberto: qualquer slug `vendor/model` |
| SiliconFlow | `siliconflow` | paid | `openai-chat` | 4 | Catálogo aberto (site internacional) |
| Together AI | `together` | paid | `openai-chat` | 6 | Catálogo aberto |
| xAI (Grok) | `xai` | paid | `openai-chat` | 3 | Os preços dobram para prompts de ≥200K tokens |
| Z.ai (GLM) | `zai` | cheap | `anthropic-messages` | 4 | Endpoint compatível com Anthropic |

Adicionar um provedor que fala um wire format existente é um arquivo TOML mais uma linha de Rust na
lista embutida. Veja [docs/adding-a-provider.md](../../docs/adding-a-provider.md).

<a id="configuration"></a>

## Configuração

O `config.toml` é criado na primeira execução com uma chave local nova e os perfis embutidos.

| SO | Configuração (`config.toml`, `providers/`) | Dados (`9aihub.db`) |
|---|---|---|
| Linux | `~/.config/9aihub/` | `~/.local/share/9aihub/` |
| macOS | `~/Library/Application Support/9aihub/` | igual |
| Windows | `%APPDATA%\9aihub\` | igual |

| Variável | Efeito |
|---|---|
| `NINEAIHUB_HOME` | Coloca tudo (configuração, provedores, banco de dados, arquivo de segredos) neste único diretório |
| `NINEAIHUB_SECRETS=file` | Guarda as chaves de API em um `secrets.json` com permissão `0600` em vez do chaveiro do sistema (servidores headless, CI) |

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

A lista `profiles` substitui os perfis embutidos, então mantenha as entradas geradas `best`/`balanced`/`cheap`
se ainda quiser usá-las. Referência completa: [docs/configuration.md](../../docs/configuration.md).

<a id="privacy--security"></a>

## Privacidade e segurança

- **Apenas local.** O roteador escuta em `127.0.0.1` e só responde a nomes de `Host` que apontam para
  esta máquina (defesa contra DNS rebinding).
- **Dois segredos.** As ferramentas de IA recebem a chave de proxy (`sk-hub-…`), que só funciona em `/v1/*`. A API
  de administração (`/api/*`: contas, configurações, configs de clientes) precisa de um token de administração separado
  (`sk-hub-admin-…`) que nunca é escrito em configs de ferramentas, e só responde a requisições de loopback
  sem cabeçalhos `Forwarded`/`X-Forwarded-For`, então fica inacessível através de túneis. Uma config de ferramenta
  vazada não pode ser usada para ler ou redirecionar suas chaves de provedor.
- **As chaves ficam presas ao seu endpoint.** Mudar a base URL de uma conta para outro host exige
  digitar a chave de API de novo.
- **Chaves no chaveiro do sistema** (macOS Keychain, Windows Credential Manager, Secret Service no Linux).
  Se não houver chaveiro disponível, as chaves vão para um arquivo `0600` e o 9AIHub avisa você. O backend escolhido no
  primeiro uso é lembrado, para que as chaves não "sumam" quando a disponibilidade do chaveiro muda. As chaves nunca
  vão para o SQLite nem para os logs.
- **Logs só com metadados.** O livro-razão guarda modelo, tokens, custo, latência, status e motivo de roteamento,
  não seus prompts nem as respostas. O texto de erro do provedor é cortado em 300 caracteres e qualquer coisa que
  pareça uma chave é ocultada.
- **Compartilhamento somente leitura é opcional.** O token de visualização (`sk-hub-view-…`) só lê metadados ocultados
  em `/view/api/*`, tem rate limit e é revogado com `9aihub share --revoke`.
- **O chat fica na sua máquina.** A tela Chat do app desktop guarda as conversas só no IndexedDB
  local do app. Elas são enviadas ao provedor com quem você conversa e nunca são gravadas nos logs do hub
  nem compartilhadas pelo link de visualização. Apague uma conversa e ela some.
- **Sem telemetria.** O 9AIHub conversa com os provedores que você configura e com mais nada: sem analytics,
  sem relatórios de falha, sem checagem de atualização.

Encontrou uma vulnerabilidade? Veja [SECURITY.md](../../SECURITY.md).

<a id="subscriptions--terms-of-service"></a>

## Assinaturas e Termos de Serviço

O 9AIHub **nunca lê, armazena ou faz proxy de tokens OAuth de assinaturas** (Claude Pro/Max, ChatGPT Plus
e similares). Ele funciona com **chaves de API oficiais** de cada provedor.

Assinaturas de consumidor são licenciadas para os próprios apps do fornecedor. A Anthropic, por exemplo, não permite
que ferramentas de terceiros roteiem requisições usando credenciais dos planos Free, Pro ou Max nem que intermediem
tokens de sessão do Claude.ai. Veja a
[página de Claude Code legal and compliance](https://code.claude.com/docs/en/legal-and-compliance) da Anthropic.
Passar seu token de assinatura por um proxy colocaria sua conta em risco, então não construímos isso.

**Planejado, experimental, ainda não lançado:** um *CLI Bridge* que roda **a sua própria CLI oficial instalada e sem
modificações** (por exemplo `claude -p`), que faz login pelo fluxo do próprio fornecedor. O 9AIHub nunca
vê a credencial. Como essas CLIs são agentes com ferramentas e prompts próprios, o bridge vai servir melhor para
requisições de chat, planejamento e revisão do que para loops de agente completos. Será opcional, apenas local,
e terá uma nota de Termos de Serviço por fornecedor.

<a id="roadmap"></a>

## Roadmap

**Próximos passos**
- **CLI Bridge** para CLIs oficiais dos fornecedores (opcional, experimental)
- **Failover em stream vazio** e reroteamento automático para um modelo com mais contexto quando o contexto estoura

Fora do escopo: provedores "gratuitos" via scraping web, interceptação MITM, endpoints de imagem/áudio, modo servidor multiusuário.

<a id="faq"></a>

## Perguntas frequentes

### O 9AIHub é gratuito e open source?

Sim. O código tem licença MIT e está no GitHub. O 9AIHub em si não custa nada: você paga os provedores
diretamente pelo que usa com suas próprias chaves de API, ou usa planos gratuitos (Cohere, NVIDIA NIM) e modelos
locais via Ollama.

### Ele envia meus prompts para algum lugar além do provedor que eu escolho?

Não. Não existe servidor do 9AIHub no meio. O roteador roda na sua máquina, escuta em `127.0.0.1`
e envia cada requisição direto para o provedor que o seu perfil escolhe. Não há telemetria, e o
livro-razão guarda só metadados, nunca prompts ou respostas. Um prompt enviado a um provedor na nuvem sai, sim,
da sua máquina, porque esse provedor precisa lê-lo. Roteie para o Ollama se quiser que ele fique local.
Veja [Privacidade e segurança](#privacy--security).

### Quais ferramentas funcionam?

Claude Code, Codex CLI, OpenCode, Qwen Code e Factory Droid se conectam automaticamente. Cline, Roo
Code, Kilo Code, Continue, Zed, Crush, Goose e Aider pedem alguns passos manuais que o 9AIHub imprime
para você. Qualquer outra ferramenta que fale OpenAI Chat Completions, a OpenAI Responses API ou Anthropic
Messages também funciona. O Cursor não, porque chama endpoints personalizados a partir dos próprios servidores.
Veja [Ferramentas suportadas](#supported-tools).

### Posso usar minha assinatura do Claude ou do ChatGPT?

Hoje, não. O 9AIHub funciona com chaves de API oficiais e nunca lê, armazena ou faz proxy de tokens OAuth
de assinatura. Um *CLI Bridge* que controla a sua própria CLI oficial instalada está planejado como recurso
experimental e opcional, mas não foi lançado. Até lá, use chaves de API, planos gratuitos ou modelos
locais. Veja [Assinaturas e Termos de Serviço](#subscriptions--terms-of-service).

### Por que Rust?

Um roteador fica na frente de toda requisição que você faz, o dia inteiro, então ele precisa ser pequeno, previsível e
seguro. O Rust nos dá um único binário nativo de ~15 MB que usa cerca de 26 MB de RAM em repouso, não precisa de
runtime Node ou Docker e proíbe código `unsafe` em todos os crates. O mesmo núcleo roda dentro do app desktop.

### Qual a diferença para chamar os provedores diretamente?

Você tem um endpoint e uma chave local para todas as ferramentas, em vez de uma config por ferramenta e provedor.
Além disso: fallback entre camadas, provedores e chaves antes de o primeiro byte ser transmitido, Squeeze
para enxugar saída barulhenta de ferramentas, um livro-razão de economia com o custo de cada requisição, orçamentos diários por camada e um
motivo de roteamento para cada requisição.

### Dá para rodar tudo localmente?

Sim. O Ollama é um provedor embutido que não precisa de chave, e os perfis `hub/balanced` e `hub/cheap`
já terminam com uma camada `local`. Crie um perfil que aponte só para o Ollama e nenhuma requisição
sai da sua máquina.

### As builds desktop são assinadas?

Ainda não. Seu sistema operacional vai avisar na primeira vez que você abri-las; siga
[Abrindo o app desktop não assinado](#opening-the-unsigned-desktop-app), confira a soma SHA-256 ou use
a CLI e o painel no navegador.

<a id="contributing"></a>

## Contribuindo

O jeito mais rápido de ajudar: **adicionar um provedor ou corrigir o preço de um modelo. É um pull request de TOML.**
Comece por [docs/adding-a-provider.md](../../docs/adding-a-provider.md) e [CONTRIBUTING.md](../../CONTRIBUTING.md).

Documentação (em inglês): [Getting started](../../docs/getting-started.md) · [Configuration](../../docs/configuration.md) ·
[Profiles & routing](../../docs/profiles-and-routing.md) · [Squeeze](../../docs/squeeze.md) ·
[Clients](../../docs/clients.md) · [Desktop app](../../docs/desktop.md) · [Remote dashboard](../../docs/remote-dashboard.md) ·
[Architecture](../../docs/architecture.md) · [Admin API](../../docs/admin-api.md) · [Changelog](../../CHANGELOG.md)

<a id="license"></a>

## Licença

[MIT](../../LICENSE). Veja [NOTICE](../../NOTICE) para as licenças de terceiros.
