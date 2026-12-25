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

[Início rápido](#quick-start) · [Recursos](#features) · [Equipe / VPS](#run-it-for-your-team-vps--docker) · [Ferramentas suportadas](#supported-tools) · [Provedores](#providers) · [FAQ](#faq) · [Changelog](../../CHANGELOG.md)

[🇬🇧 English](../../README.md) · [🇨🇳 简体中文](README.zh-CN.md) · [🇯🇵 日本語](README.ja.md) · [🇰🇷 한국어](README.ko.md) · [🇪🇸 Español](README.es.md) · 🇧🇷 **Português (Brasil)** · [🇷🇺 Русский](README.ru.md) · [🇩🇪 Deutsch](README.de.md) · [🇫🇷 Français](README.fr.md) · [🇻🇳 Tiếng Việt](README.vi.md) · [🇮🇩 Bahasa Indonesia](README.id.md)

![App desktop do 9AIHub: visão geral](../../docs/images/overview.png)

</div>

> [!NOTE]
> Esta tradução pode estar atrás do README em inglês, que é a fonte oficial. Melhorias via pull request são bem-vindas.

> **Status: v0.3.** Roteador, CLI, app desktop e modo servidor funcionam de ponta a ponta com chaves de API de
> 118 provedores (além de servidores locais) e 13 ferramentas de programação. É software em estágio inicial:
> espere arestas e possíveis mudanças de configuração antes da 1.0.
> Bugs e ideias são bem-vindos nas [Issues](https://github.com/modoro-digital/9AiHub/issues).

**Novo na v0.3.0:** [118 provedores e `hub/free`](#code-for-free) ·
[contas, chaves do hub e seu próprio domínio](#remote-access-accounts-and-hub-keys) ·
[hub da equipe em uma VPS (Docker + HTTPS)](#run-it-for-your-team-vps--docker) ·
[Runaway Guard](#runaway-guard-stop-agents-that-loop) · [Secret Shield](#secret-shield-keys-never-leave-your-machine) ·
[Prove](#prove-the-cheapest-model-that-can-do-your-work) · [acompanhamento de cota](#quota-tracking) ·
[modelos combo](#combo-models) · [roteamento que mantém os agentes trabalhando](#routing-that-keeps-agents-working) ·
[CLI Bridge](#cli-bridge-experimental-opt-in) · Homebrew. Veja o [changelog](../../CHANGELOG.md).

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
- **Homebrew** (macOS e Linux, a CLI com o painel embutido):
  `brew install modoro-digital/tap/9aihub`, depois `9aihub serve` ou `brew services start nineaihub`.
  Se o brew disser que o tap não existe, ele ainda não foi publicado: enquanto isso, use os binários prontos.
  O app desktop ainda não tem cask porque não é assinado nem notarizado
  ([detalhes](../../docs/getting-started.md#homebrew)).
- **Docker** (modo servidor, para um hub compartilhado pela equipe): `docker pull ghcr.io/modoro-digital/9aihub:0.3.0`,
  ou o arquivo compose com HTTPS automático de [Rode para sua equipe](#run-it-for-your-team-vps--docker).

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
| `9aihub key create\|list\|revoke` | Chaves emitidas pelo hub (`sk-hub-u-…`) com limites de tokens, gasto, taxa e modelos |
| `9aihub user add\|list\|disable\|enable\|delete\|reset-password` | Contas do painel web (dono + contas básicas) |
| `9aihub public setup\|status\|stop` | Acesso público no seu próprio domínio via Cloudflare Tunnel (desligado por padrão) |
| `9aihub add-key <provider> [--label L] [--base-url URL]` | Adiciona uma conta de provedor; a chave é lida do stdin (ou solicitada) |
| `9aihub providers` | Lista os provedores e suas contas configuradas |
| `9aihub prove scan\|tasks\|run\|report` | Prove: refaz seus próprios commits em vários modelos, avaliados pelos seus testes (`scan` e `run --dry-run` são grátis) |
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

**`hub/free`**: só camadas gratuitas oficiais, primeiro os modelos gratuitos de programação mais fortes, depois os locais. Custo registrado como $0.

| Camada | Destinos |
|---|---|
| free | NVIDIA Kimi K3, NVIDIA DeepSeek V4 Pro, OpenRouter GLM-5.3 `:free`, NVIDIA GLM-5.3, Gemini 3.8 Flash, Cerebras / Groq Qwen 3.8 27B, Cohere Command A+, GPT-OSS 120B (Cerebras, Groq, SambaNova), Requesty Gemma 4 31B, Gemini 3.5 Flash-Lite |
| local | Ollama `qwen3-coder`, `qwen3.5` |

Perfis são configuração simples: edite, adicione os seus e defina um orçamento diário por camada.
Detalhes: [docs/profiles-and-routing.md](../../docs/profiles-and-routing.md).

<a id="code-for-free"></a>

### Programe de graça

O `hub/free` só roteia para modelos listados na camada gratuita oficial de um provedor, então você pode rodar um
agente de programação sem cartão. Pegue uma ou mais destas chaves (todas grátis, sem tokens de assinatura
envolvidos):

| Chave | Onde | O que você ganha |
|---|---|---|
| NVIDIA API Catalog | [build.nvidia.com](https://build.nvidia.com) | Kimi K3, DeepSeek V4 Pro e GLM-5.3 em um trial sem cobrança por token (~40 RPM) |
| Google AI Studio | [aistudio.google.com](https://aistudio.google.com) | Gemini 3.8 Flash e 3.5 Flash-Lite em uma chave sem faturamento (limites diários pequenos) |
| Cerebras | [cloud.cerebras.ai](https://cloud.cerebras.ai) | Qwen 3.8 27B e GPT-OSS 120B, cerca de 1M de tokens/dia |
| Groq | [console.groq.com](https://console.groq.com) | GPT-OSS e Qwen 3.8 27B, 100 requisições/dia por modelo |
| OpenRouter | [openrouter.ai](https://openrouter.ai) | Modelos `:free` como o GLM-5.3, 50 requisições/dia (1.000 depois de uma recarga de $10) |
| Cohere | [dashboard.cohere.com](https://dashboard.cohere.com) | Command A+, grátis até os rate limits |
| SambaNova, Requesty | [cloud.sambanova.ai](https://cloud.sambanova.ai), [app.requesty.ai](https://app.requesty.ai) | GPT-OSS 120B / Gemma 4 31B, limites diários pequenos |

```bash
9aihub add-key nvidia        # paste the key when prompted; repeat for each provider
9aihub add-key gemini
9aihub connect claude-code --map opus=hub/free --map sonnet=hub/free --map haiku=hub/free
```

O filtro **Providers → Free tier** do app desktop lista todas as camadas gratuitas com seus limites e um link de
cadastro. Requisições roteadas pelo `hub/free` são registradas a $0 para modelos gratuitos; o mesmo modelo acessado
de outro jeito (por exemplo `gemini/gemini-3.8-flash` direto) mantém o preço pago, porque Gemini, Groq e Cerebras
cobram os mesmos ids de modelo em chaves pagas. Camadas gratuitas mudam com frequência e têm rate limit: adicione
vários provedores para o `hub/free` ter fallback e deixe os modelos locais como última camada.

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

<a id="routing-that-keeps-agents-working"></a>

### Roteamento que mantém os agentes trabalhando

- **Session stickiness.** Os turnos seguintes de uma conversa vão para a mesma chave e o mesmo modelo do turno
  anterior enquanto estiverem saudáveis, para que os caches de prompt da Anthropic, OpenAI, DeepSeek e Gemini
  continuem acertando. O session id do Claude Code, o do Codex e o `prompt_cache_key` são usados quando enviados;
  senão, um hash do início da conversa. Só hashes, em memória, por uma hora.
- **Recuperação de tool calls.** Quando um modelo barato ou aberto escreve uma chamada de ferramenta como texto
  (`<tool_call>…`, `[TOOL_CALLS]…`, um bloco JSON), o hub a transforma em uma tool call de verdade para o seu
  cliente, mas só se ela nomear uma ferramenta declarada e os argumentos baterem com o schema. Caso contrário, o
  texto fica como está.
- **Failover em resposta vazia.** Uma resposta 200 sem texto e sem tool call é repetida no próximo candidato antes
  que qualquer coisa chegue à sua ferramenta, inclusive em streaming.

Detalhes: [docs/profiles-and-routing.md](../../docs/profiles-and-routing.md#session-stickiness).

<a id="runaway-guard-stop-agents-that-loop"></a>

### Runaway Guard: pare agentes em loop

Às vezes os agentes empacam: a mesma chamada de ferramenta, com os mesmos argumentos e o mesmo resultado, de novo e
de novo, ou uma sessão que queima muito mais tokens do que qualquer tarefa normal. O hub observa cada sessão de
agente (só hashes, em memória) em busca de turnos idênticos repetidos (6 por padrão), mais de 120 requisições por
minuto ou mais de 50 M de tokens / $20 em uma sessão. Na primeira vez ele **avisa** (nota na rota,
`x-9aihub-guard: warn`, painel); se o loop continuar, ele **bloqueia** a sessão por 10 minutos com um erro claro no
formato da sua própria ferramenta. Requisições bloqueadas nunca chegam a um provedor. Retome pelo painel Guard ou
com `9aihub guard resume <id>`; chaves do hub podem ter seus próprios limites por sessão.
Detalhes: [docs/runaway-guard.md](../../docs/runaway-guard.md).

<a id="secret-shield-keys-never-leave-your-machine"></a>

### Secret Shield: as chaves nunca saem da sua máquina

Antes de uma requisição subir para o provedor, o hub mascara as chaves de API e tokens que encontra nos prompts e
nos resultados de ferramentas (OpenAI, Anthropic, Google, AWS, GitHub, Slack, Stripe, JWTs, chaves privadas, segredos
de alta entropia em `.env`, chaves do 9AIHub e, por correspondência exata, toda chave de provedor guardada no hub)
com marcadores estáveis como `[REDACTED:openai_key:3f2a]`. Quando o modelo escreve um marcador de volta (por
exemplo, um agente escrevendo o seu `.env`), o hub restaura o valor real no caminho até a sua ferramenta, inclusive
em streaming. O mapa só existe durante aquela requisição. A razão da rota diz `shield: masked 2 secrets`; o painel
conta tipos, nunca valores. `[shield] mode = "off" | "mask" | "mask_restore"`, padrões de allowlist e, em um
servidor, pode ser obrigatório para chaves do hub. Detalhes: [docs/secret-shield.md](../../docs/secret-shield.md).

<a id="prove-the-cheapest-model-that-can-do-your-work"></a>

### Prove: o modelo mais barato que dá conta do *seu* trabalho

Benchmarks dizem pouco sobre o seu código. O `9aihub prove scan` percorre seu histórico do git, escolhe commits que
mudam código e testes juntos e confere cada um em uma cópia descartável: os testes do commit precisam falhar no pai
e passar no commit (duas vezes, para descartar testes instáveis). Não custa nada e não envia seu código para lugar
nenhum. `9aihub prove run --models a/x,b/y --dry-run` mostra o plano e uma estimativa de custo pelos preços do
catálogo. Uma execução real refaz as tarefas em cada modelo pelo hub com o mesmo harness embutido (os comandos do
modelo rodam em um sandbox Docker ou bubblewrap sem rede), avalia cada tentativa com os testes originais do commit,
e o `9aihub prove report` mostra por modelo a taxa de acerto com intervalo de 95%, o custo por tarefa resolvida e o
tempo mediano.

**Execuções reais custam dinheiro e enviam seu código aos modelos que você listar, então ficam desligadas por
padrão.** Elas exigem `[prove] allow_paid = true`, um `--budget-usd` explícito (garantido por uma chave do hub
temporária, revogada ao final) e `--yes`. Detalhes: [docs/prove.md](../../docs/prove.md).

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

<a id="quota-tracking"></a>

### Acompanhamento de cota

A página **Quota** mostra quanto de cada chave de provedor e de cada chave do hub já foi usado e quando reinicia,
com aviso em 80 %. Os números vêm dos cabeçalhos de rate limit que os provedores já enviam (OpenAI, Anthropic, Groq e
outras APIs no estilo OpenAI, e o OpenRouter em um `429`), dos endpoints de informação de chave do OpenRouter e do
DeepSeek se você ligar, ou de limites que você mesmo informa (requisições, tokens ou dólares por dia ou mês, com
hora, dia e fuso de reinício), contados pelo hub. Uma chave esgotada é pulada até reiniciar. O hub nunca gasta uma
requisição para checar cota e nunca lê tokens de assinatura. Detalhes: [docs/quota.md](../../docs/quota.md).

<a id="combo-models"></a>

### Modelos combo

Dê nome ao seu próprio modelo, como `my-coder`, e atribua a ele uma lista ordenada de destinos `provider/model` com
estratégia de fallback, round-robin ponderado ou mais barato primeiro. Qualquer cliente pode chamá-lo em `/v1`, ele
aparece em `/v1/models` e as allowlists de modelos das chaves do hub também valem para os seus destinos.

```sh
9aihub combo add my-coder anthropic/claude-sonnet-5-5 openai/gpt-6.2-sol
```

Gerencie combos na página **Combos** (arraste para reordenar, teste qual destino responde) ou com
`9aihub combo add|list|rm|test`. Detalhes: [docs/combos.md](../../docs/combos.md).

<a id="free-model--price-updates"></a>

### Atualizações gratuitas de modelos e preços

Novos modelos, mudanças de preço, janelas de contexto e camadas gratuitas chegam ao seu hub no mesmo dia em que são
mesclados, sem atualizar. Outros roteadores vendem isso como assinatura; aqui é grátis. Toda mudança em
[`providers/`](../../providers/) vira um catálogo assinado; o hub confere uma vez por dia, verifica a assinatura
Ed25519, recusa arquivos mais antigos ou grandes demais e mantém a última cópia boa quando está offline. Só atualiza
dados: nunca muda o endpoint nem a autenticação de um provedor que você já usa, e seus próprios arquivos de provedor
sempre vencem. A requisição é anônima (sem ids, sem telemetria). Desligue com `[catalog] auto_update = false`, ou
veja a versão e clique em **Check now** em **Settings → Model catalog** e em `9aihub catalog status|update`. A
verificação só roda em builds que trazem a chave pública do catálogo; até os mantenedores a publicarem
([configuração dos mantenedores](../../docs/catalog.md#maintainer-setup-one-time)), o hub não faz nenhuma requisição
e usa os dados embutidos no binário. Detalhes: [docs/catalog.md](../../docs/catalog.md).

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

<a id="remote-access-accounts-and-hub-keys"></a>

### Acesso remoto, contas e chaves do hub

Use o hub de qualquer lugar no seu próprio domínio (`https://hub.example.com`). Em **Settings › Public access**, cole
um token de API da Cloudflare, escolha uma zona e um subdomínio, e o hub configura um Cloudflare Tunnel e o registro
DNS. Ele roda o `cloudflared` que você instalou; nada vem embutido. Sem domínio? Use um túnel rápido do
`trycloudflare.com`. O acesso público vem desligado e nada no host público é anônimo:

- **Contas.** O dono tem o painel completo depois de entrar (senha argon2id e 2FA TOTP opcional). Contas básicas
  que você criar veem o uso das próprias chaves e podem conversar pelo chat com elas.
- **Chaves do hub** (`sk-hub-u-…`). Dê a cada pessoa ou ferramenta a sua própria chave, com limites diários e
  mensais de tokens, limites em USD, requisições por minuto, globs de modelos e validade. Acima de um limite, a
  requisição recebe `429` ou `403` no formato de erro do próprio cliente, dizendo qual limite e quando reinicia. As
  chaves são guardadas como hash, exibidas uma única vez e revogadas na hora.
- **Log de auditoria** de logins, logins com falha e mudanças de chaves, usuários e configuração, com o IP do cliente.

Detalhes: [docs/remote-access.md](../../docs/remote-access.md).

<a id="run-it-for-your-team-vps--docker"></a>

### Rode para sua equipe (VPS / Docker)

Um hub para a empresa toda: o admin adiciona as chaves de API que a empresa paga e cada funcionário recebe uma conta
e sua própria chave do hub com limites de tokens, USD, taxa e modelos. O **modo servidor** trata toda requisição como
pública: login do dono (+ 2FA) para o painel, chaves do hub para `/v1`, nada de token de admin via HTTP e nada de CLI
Bridge (assinaturas são pessoais). As chaves de provedor ficam criptografadas em repouso com uma chave que você
guarda fora do volume de dados. Em um servidor, o `hub/free` pula as chaves de trial da NVIDIA NIM e da Cohere,
porque os termos de trial cobrem a avaliação do próprio dono da chave, não um hub compartilhado da empresa (o admin
pode reativar).

```sh
git clone https://github.com/modoro-digital/9AiHub.git && cd 9AiHub/deploy
cp .env.example .env                                  # HUB_DOMAIN=hub.example.com
mkdir -p secrets && openssl rand -hex 32 > secrets/9aihub_secrets_key
sudo chown 10001:10001 secrets/9aihub_secrets_key && sudo chmod 400 secrets/9aihub_secrets_key
docker compose up -d                                  # 9AIHub + Caddy (automatic HTTPS)
docker compose exec 9aihub 9aihub user add admin --owner
```

O arquivo compose baixa `ghcr.io/modoro-digital/9aihub` (linux/amd64 e linux/arm64; fixe uma versão com
`NINEAIHUB_VERSION=0.3.0` em `deploy/.env`). A imagem é publicada pelo workflow de release, então aparece um pouco
depois dos arquivos do release. Para construí-la a partir deste checkout, descomente a linha `build:` em
`deploy/docker-compose.yml`.

Depois entre em `https://hub.example.com`. Sem Docker: `9aihub serve --server --public-url
https://hub.example.com` atrás de qualquer proxy reverso com TLS, com a unit do systemd em
[`deploy/9aihub.service`](../../deploy/9aihub.service). Backups, atualizações, rotação de chaves e firewall:
[docs/server-mode.md](../../docs/server-mode.md).

<a id="supported-tools"></a>

## Ferramentas suportadas

| Cliente | Configuração | Como |
|---|---|---|
| **Claude Code** | Automática + mapeamento de modelos | Define `ANTHROPIC_BASE_URL` e `ANTHROPIC_AUTH_TOKEN` em `~/.claude/settings.json`. Opcionalmente mapeia as camadas Opus / Sonnet / Haiku, os subagentes e o modelo inicial para qualquer target do 9AIHub (`9aihub connect claude-code --map opus=hub/best --map haiku=hub/cheap`). |
| **OpenCode** | Automática + mapeamento de modelos | Adiciona um provedor `9aihub` (`@ai-sdk/openai-compatible`), `model` e opcionalmente `small_model` em `~/.config/opencode/opencode.json`. |
| **Qwen Code** | Automática + mapeamento de modelos | Adiciona uma entrada `modelProviders.openai`, seleciona o tipo de autenticação OpenAI e define `model.name` em `~/.qwen/settings.json`. |
| **Factory Droid** | Automática + mapeamento de modelos | Adiciona até três entradas `9AIHub · <model>` em `customModels` no `~/.factory/settings.json`. |
| **DeepSeek Harness** | Automática | Define `DEEPSEEK_BASE_URL` e `DEEPSEEK_API_KEY` em `~/.dsh/.env` (`9aihub connect dsh`). A rota DeepSeek fala Anthropic Messages; mapeie `deepseek-*` com `model_map`. |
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

Gerado a partir de [`providers/*.toml`](../../providers/): 118 provedores de API e locais (as três entradas opcionais
do CLI Bridge estão em [CLI Bridge](#cli-bridge-experimental-opt-in)). Preços e listas de modelos conferidos em
2026-12-21 e 2026-12-22. A tabela completa com ids, camadas, número de modelos, camadas gratuitas e notas está no
[README em inglês](../../README.md#providers).

- **Laboratórios de modelos (16):** OpenAI, Anthropic, Google Gemini, xAI, Mistral, Cohere, DeepSeek, Meta, Amazon Nova, AI21, Arcee, Reflection AI, Sakana AI, poolside, WRITER, Upstage
- **Inferência rápida e nuvens de GPU (28):** Groq, Cerebras, Fireworks, Together, Hyperbolic, Nebius, Chutes, SambaNova, DeepInfra, Novita, Baseten, Parasail, FriendliAI, Crusoe, GMI Cloud, Featherless, Inception, Morph, Doubleword, Tenstorrent, W&B (CoreWeave), Prime Intellect, NEAR AI, Phala, Tinfoil, Synthetic, Tinker, Ollama Cloud
- **Gateways e agregadores (13):** OpenRouter, NVIDIA NIM, Vercel AI Gateway, Requesty, Hugging Face, AI/ML API, Kilo, LLM Gateway, OpenCode Console, Abacus.AI, Poe, Venice, Cortecs
- **Hyperscalers e plataformas (8):** Amazon Bedrock, Azure OpenAI, Cloudflare Workers AI, Oracle OCI, Snowflake Cortex, DigitalOcean, Vultr, Hetzner
- **Europa (8):** Scaleway, OVHcloud, STACKIT, Infomaniak, evroc, Berget, Regolo, CloudFerro
- **China e Ásia (22):** Qwen (Model Studio, Bailian), Z.ai / Zhipu, Moonshot Kimi (+ China), MiniMax (+ China), SiliconFlow (+ China), StepFun, Baidu Qianfan, Volcano Engine Ark, BytePlus, Tencent TokenHub, Huawei MaaS, SenseNova, Xiaomi MiMo, LongCat, Qiniu, ModelScope, Sarvam
- **Servidores locais, sem chave (23):** Ollama, LM Studio, vLLM, llama.cpp, Jan, SGLang, LocalAI, TGI, Docker Model Runner, Xinference, LiteLLM Proxy, KoboldCpp, TabbyAPI, GPT4All, text-generation-webui, Lemonade, mistral.rs, exo, LMDeploy, llamafile, RamaLama, llama-swap, MLX LM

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
- **Segredos são mascarados antes de sair.** O [Secret Shield](../../docs/secret-shield.md) troca chaves de API,
  tokens, chaves privadas, segredos de `.env` e toda chave de provedor guardada no hub por marcadores antes que a
  requisição vá a qualquer provedor, e só os restaura na resposta para a sua ferramenta local. O mapa vive em
  memória durante uma requisição; logs e painel veem só contagens e tipos.
- **Agentes descontrolados são parados.** O [Runaway Guard](../../docs/runaway-guard.md) avisa e depois bloqueia
  uma sessão de agente que entra em loop ou gasta demais, em memória e só a partir de hashes.
- **Acesso público é opcional e nunca anônimo.** No host público, o painel exige uma conta (cookies
  `Secure; HttpOnly; SameSite=Strict`, tokens CSRF, rate limit e bloqueio de login) e `/v1/*` exige uma chave do hub.
  O token de admin é recusado lá.
- **Sem telemetria.** O 9AIHub só conversa com os provedores que você configura: sem analytics, sem relatório de
  falhas. A única exceção é a checagem do [catálogo de modelos](../../docs/catalog.md), que pode ser desligada: uma vez
  por dia, um `GET` anônimo de um arquivo público e assinado no GitHub (sem identificadores, só
  `User-Agent: 9aihub/<version>`). Desligue com `[catalog] auto_update = false`.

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

<a id="cli-bridge-experimental-opt-in"></a>

### CLI Bridge (experimental, opcional)

O *CLI Bridge* roda **a sua própria CLI oficial instalada, sem modificações** (Claude Code `claude -p`,
`codex exec`, Gemini CLI), que faz login pelo fluxo do próprio fornecedor. O 9AIHub só inicia a CLI como
subprocesso, em uma pasta temporária vazia, com as ferramentas da própria CLI desligadas ou restritas. Ele nunca lê
os arquivos de credenciais da CLI.

```sh
claude login                      # the vendor's own sign-in, once
9aihub bridge test claude-cli
9aihub bridge enable claude-cli   # then use hub/subscription or claude-cli/default
```

Limitações, sem rodeios: só texto (requisições com ferramentas do cliente pulam o bridge por padrão), alguns
segundos de inicialização por requisição, cada CLI adiciona seu próprio system prompt, só requisições locais, duas
execuções simultâneas por CLI por padrão e o custo aparece como $0 "subscription". **Ele roda a sua CLI oficial; você
é responsável pelos termos do seu fornecedor, e o uso pretendido é pessoal e interativo.**
Detalhes: [docs/cli-bridge.md](../../docs/cli-bridge.md).

<a id="roadmap"></a>

## Roadmap

**Próximos passos**
- **Rerroteamento automático em estouro de contexto** para um modelo com contexto maior
- **Builds desktop assinados** (notarização no macOS, assinatura de código no Windows) e depois um cask do Homebrew para o app desktop

Fora do escopo: provedores "gratuitos" baseados em web scraping, interceptação MITM, reutilizar tokens de assinatura, endpoints de imagem/áudio.

<a id="faq"></a>

## Perguntas frequentes

### O 9AIHub é gratuito e open source?

Sim. O código tem licença MIT e está no GitHub. O 9AIHub em si não custa nada: você paga os provedores
diretamente pelo que usa com suas próprias chaves de API, ou usa planos gratuitos (Cohere, NVIDIA NIM) e modelos
locais via Ollama.

### Ele envia meus prompts para algum lugar além do provedor que eu escolho?

Não. Não existe nenhum servidor do 9AIHub no meio. O roteador roda na sua máquina, escuta em `127.0.0.1` e envia
cada requisição direto ao provedor que o seu perfil escolhe. Não há telemetria, e o registro guarda só metadados,
nunca prompts ou respostas. Um prompt enviado a um provedor na nuvem sai da sua máquina, sim, porque esse provedor
precisa lê-lo, mas as chaves de API e tokens nele são mascarados antes pelo
[Secret Shield](../../docs/secret-shield.md). Roteie para o Ollama se quiser que fique local.
Veja [Privacidade e segurança](#privacy--security).

### Quais ferramentas funcionam?

Claude Code, Codex CLI, OpenCode, Qwen Code, Factory Droid e DeepSeek Harness se conectam automaticamente. Cline, Roo
Code, Kilo Code, Continue, Zed, Crush, Goose e Aider pedem alguns passos manuais que o 9AIHub imprime
para você. Qualquer outra ferramenta que fale OpenAI Chat Completions, a OpenAI Responses API ou Anthropic
Messages também funciona. O Cursor não, porque chama endpoints personalizados a partir dos próprios servidores.
Veja [Ferramentas suportadas](#supported-tools).

### Posso usar minha assinatura do Claude ou do ChatGPT?

Não pelos tokens dela. O 9AIHub funciona com chaves de API oficiais e nunca lê, guarda ou faz proxy de tokens OAuth
de assinatura. O [CLI Bridge](#cli-bridge-experimental-opt-in), experimental e opcional, aciona a sua própria CLI
oficial instalada. Fora isso, use chaves de API, camadas gratuitas ou modelos locais. Veja
[Assinaturas e Termos de Serviço](#subscriptions--terms-of-service).

### Minha equipe pode compartilhar um hub?

Pode. Rode-o em uma VPS no [modo servidor](#run-it-for-your-team-vps--docker): o admin adiciona as chaves de API que a
empresa paga e dá a cada pessoa uma conta e uma chave do hub com seus próprios limites de tokens, USD, taxa e
modelos, com log de auditoria. Compartilhe chaves de API desse jeito, não assinaturas pessoais: Claude Pro/Max,
ChatGPT Plus e planos parecidos são por pessoa, por isso o CLI Bridge fica desligado no modo servidor.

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
