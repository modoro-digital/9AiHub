<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../../docs/images/brand/logo-b-lockup-dark-bg.png">
  <img alt="9AIHub" src="../../docs/images/brand/logo-b-lockup-light-bg.png" width="360">
</picture>

**職場で本当に動かせる AI ルーター。**

**Rust 製 🦀。** Claude Code、Codex、Cline、OpenCode などに、ローカルのエンドポイントをひとつ。

約 15 MB のネイティブバイナリ 1 つ、メモリ安全、アイドル時のメモリは約 26 MB。Node も Docker も不要です。<br>
賢いフォールバック、複数アカウントのキー、説明できるルーティング、そしてノイズの多いツール出力に使うトークンの削減。

[![CI](https://github.com/modoro-digital/9AiHub/actions/workflows/ci.yml/badge.svg)](https://github.com/modoro-digital/9AiHub/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/modoro-digital/9AiHub?include_prereleases&sort=semver)](https://github.com/modoro-digital/9AiHub/releases)
[![Downloads](https://img.shields.io/github/downloads/modoro-digital/9AiHub/total)](https://github.com/modoro-digital/9AiHub/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](../../LICENSE)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-dea584?logo=rust&logoColor=white)](https://www.rust-lang.org)
[![Platforms](https://img.shields.io/badge/platform-macOS%20%C2%B7%20Windows%20%C2%B7%20Linux-lightgrey)](https://github.com/modoro-digital/9AiHub/releases)
[![GitHub stars](https://img.shields.io/github/stars/modoro-digital/9AiHub?style=social)](https://github.com/modoro-digital/9AiHub/stargazers)

[クイックスタート](#quick-start) · [機能](#features) · [チーム / VPS](#run-it-for-your-team-vps--docker) · [対応ツール](#supported-tools) · [プロバイダー](#providers) · [FAQ](#faq) · [変更履歴](../../CHANGELOG.md)

[🇬🇧 English](../../README.md) · [🇨🇳 简体中文](README.zh-CN.md) · 🇯🇵 **日本語** · [🇰🇷 한국어](README.ko.md) · [🇪🇸 Español](README.es.md) · [🇧🇷 Português (Brasil)](README.pt-BR.md) · [🇷🇺 Русский](README.ru.md) · [🇩🇪 Deutsch](README.de.md) · [🇫🇷 Français](README.fr.md) · [🇻🇳 Tiếng Việt](README.vi.md) · [🇮🇩 Bahasa Indonesia](README.id.md)

![9AIHub デスクトップアプリ：概要](../../docs/images/overview.png)

</div>

> [!NOTE]
> この翻訳は英語版 README より更新が遅れている場合があります。正となるのは英語版です。プルリクエストによる改善を歓迎します。

> **ステータス：v0.3。** ルーター、CLI、デスクトップアプリ、サーバーモードは、118 のプロバイダー（加えてローカル
> サーバー）の API キーと 13 のコーディングツールでエンドツーエンドに動作します。まだ初期のソフトウェアなので、
> 粗い部分や 1.0 までの設定変更はありえます。
> バグ報告やアイデアは [Issues](https://github.com/modoro-digital/9AiHub/issues) へどうぞ。

**v0.3.0 の新機能：** [118 プロバイダーと `hub/free`](#code-for-free) ·
[アカウント、ハブキー、独自ドメイン](#remote-access-accounts-and-hub-keys) ·
[VPS でチーム用ハブ（Docker + HTTPS）](#run-it-for-your-team-vps--docker) ·
[Runaway Guard](#runaway-guard-stop-agents-that-loop) · [Secret Shield](#secret-shield-keys-never-leave-your-machine) ·
[Prove](#prove-the-cheapest-model-that-can-do-your-work) · [クォータ追跡](#quota-tracking) ·
[コンボモデル](#combo-models) · [エージェントを止めないルーティング](#routing-that-keeps-agents-working) ·
[CLI Bridge](#cli-bridge-experimental-opt-in) · Homebrew。詳しくは [changelog](../../CHANGELOG.md)。

---

<a id="why-9aihub"></a>

## なぜ 9AIHub なのか

ある端末では Claude Code、別の端末では OpenCode、エディタでは Cline。どれも専用のキー、専用の
base URL、専用の設定ファイルを求めてきます。キーがひとつレート制限にかかればエージェントは止まり、
全体でいくらかかっているか知りたければダッシュボードを 5 つ開くことになります。

| 課題 | 9AIHub の解決策 |
|---|---|
| ツールごとに個別の設定が必要 | `9aihub connect claude-code` がバックアップを取ったうえで設定を書き込みます。`9aihub disconnect` で元に戻ります。 |
| 429 がひとつ出るとエージェントが止まる | **プロファイル**が、最初のバイトがツールに届く前に、ティアやプロバイダーをまたいでフォールバックします。 |
| 「なぜ*その*モデルを使ったの？」 | すべてのリクエストに、そこへルーティングされた**理由**が記録されます。どの候補をなぜスキップしたかも分かります。 |
| 1 つのプロバイダーに複数のキー | キーごとのクールダウン付きで**複数アカウント**をラウンドロビン。レート制限中のキーは休み、他のキーが働き続けます。 |
| エージェントが巨大な `git diff`、テストやビルドのログをコンテキストに貼る | **Squeeze** が送信前にノイズの多いツール出力を圧縮します。ファイル読み込みには一切触れません。 |
| いくら使っているのか分からない | **節約台帳**が、トークン、コスト、Squeeze による節約をリクエストごと・日ごとに記録します。 |
| 支出の暴走 | ティアごとの**日次予算**。上限に達したティアは飛ばして次のティアへルーティングします。 |

プロキシの速さが売りではありません。レイテンシを決めるのはルーターではなくモデルです。価値は、
コマンド 1 つで済むセットアップ、説明できるルーティング、見えるコストにあります。

<a id="how-it-works"></a>

## 仕組み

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

1. ツールは普通の OpenAI Chat Completions、OpenAI Responses、または Anthropic Messages リクエストを送ります。
2. 9AIHub はそれを共通の内部形式にデコードし、ツール結果に Squeeze をかけ、プロファイルから順序付きの
   候補リストを選びます。
3. リクエストをプロバイダーのワイヤーフォーマット（OpenAI、Anthropic、Gemini）に変換し、応答を*ツール側の*
   形式でストリーミングで返し、メタデータをローカルの SQLite 台帳に記録します。

<a id="quick-start"></a>

## クイックスタート

### 1. インストール

```bash
# From source (Rust 1.85+; on Debian/Ubuntu first: sudo apt-get install pkg-config libdbus-1-dev)
cargo install --locked --git https://github.com/modoro-digital/9AiHub nineaihub
```

- Linux（x86_64、aarch64）、macOS（Intel、Apple Silicon）、Windows（x86_64）向けの**ビルド済みバイナリ**を、
  SHA-256 チェックサム付きで各 [GitHub Release](https://github.com/modoro-digital/9AiHub/releases) に添付しています。
- **デスクトップアプリ**のインストーラー（`.dmg`、`.msi`/`.exe`、`.AppImage`/`.deb`）も同じリリースページにあります。
  現時点では未署名です。
- **Homebrew**（macOS と Linux、ダッシュボード内蔵の CLI）：
  `brew install modoro-digital/tap/9aihub` のあと `9aihub serve` または `brew services start nineaihub`。
  brew が tap が存在しないと言う場合は、まだ公開されていません。その間はビルド済みバイナリを使ってください。
  デスクトップアプリは署名・公証がまだのため cask はありません（[詳細](../../docs/getting-started.md#homebrew)）。
- **Docker**（サーバーモード、チームで共有するハブ向け）：`docker pull ghcr.io/modoro-digital/9aihub:0.3.0`、
  または自動 HTTPS 付きの compose ファイル（[チームで運用する](#run-it-for-your-team-vps--docker)を参照）。

<a id="opening-the-unsigned-desktop-app"></a>

#### 未署名のデスクトップアプリを開く

デスクトップ版はまだコード署名されていないため、初回起動時に OS から警告が出ます。
ファイルが本物か確かめたい場合は、先にリリースページの SHA-256 チェックサムを照合してください。

- **macOS:** `.dmg` を開いて 9AIHub を Applications にドラッグし、一度起動します（macOS にブロックされます）。
  **システム設定 → プライバシーとセキュリティ** を下にスクロールし、**このまま開く** をクリックして確認してください。
  （macOS 15 Sequoia 以降、未署名アプリは右クリック → 開く では起動できません。）
  「壊れている」と表示された場合は `xattr -dr com.apple.quarantine /Applications/9AIHub.app` を一度実行してください。
- **Windows:** SmartScreen に「Windows protected your PC」と表示されます。**More info**、続けて **Run anyway** をクリックします。
- **Linux:** `chmod +x 9AIHub_*.AppImage` してから実行するか、`.deb` をインストールします。

未署名アプリを動かしたくない場合は、CLI（上記の `cargo install`）を使い、ブラウザで
`http://127.0.0.1:31391/` のダッシュボードを開いてください。

### 2. 起動、キーの追加、ツールの接続

```bash
9aihub                                          # start the router on http://127.0.0.1:31391
echo "$ANTHROPIC_API_KEY" | 9aihub add-key anthropic   # key is read from stdin, stored in your OS keychain
9aihub connect claude-code                      # point Claude Code at 9AIHub (backup + reversible)
```

`claude` を再起動して `/status` を実行すると、9AIHub の base URL が表示されるはずです。これで完了です。
さらにキー（`openai`、`gemini`、`openrouter`、`deepseek`）を追加すると、デフォルトの `hub/balanced`
プロファイルがそれらをフォールバック先として使い始めます。

詳しい手順：[docs/getting-started.md](../../docs/getting-started.md)。

<a id="cli-at-a-glance"></a>

### CLI 早見表

| コマンド | 内容 |
|---|---|
| `9aihub` / `9aihub serve [--host H] [--port P]` | ルーターを起動（デフォルトのコマンド） |
| `9aihub connect <client>` | クライアントを 9AIHub 向けに設定（自動クライアント）、または正確な手動手順を表示 |
| `9aihub disconnect <client>` | 9AIHub が書き込んだ部分だけを削除し、上書きした値を復元 |
| `9aihub clients` | 対応クライアントを一覧表示：検出済み、接続済み、自動か手動か |
| `9aihub status` | ルーターが動作中か、アドレス、今日の数値を表示 |
| `9aihub key [--show]` | ローカルの `sk-hub-…` クライアントキーを表示（`--show` なしではマスク） |
| `9aihub key create\|list\|revoke` | トークン・費用・レート・モデルの上限を付けられるハブ発行キー（`sk-hub-u-…`） |
| `9aihub user add\|list\|disable\|enable\|delete\|reset-password` | Web ダッシュボードのアカウント（オーナー + 一般アカウント） |
| `9aihub public setup\|status\|stop` | Cloudflare Tunnel 経由で独自ドメインから公開アクセス（デフォルトはオフ） |
| `9aihub add-key <provider> [--label L] [--base-url URL]` | プロバイダーのアカウントを追加。キーは stdin から読み込み（または入力を促す） |
| `9aihub providers` | プロバイダーと設定済みアカウントを一覧表示 |
| `9aihub prove scan\|tasks\|run\|report` | Prove：自分のコミットを複数のモデルで再現し、自分のテストで採点（`scan` と `run --dry-run` は無料） |
| `9aihub doctor [--network]` | 設定、ポート、データベース、シークレット、クライアント設定を確認。`--network` ではアカウントごとに小さなテストリクエストも送信 |

<a id="features"></a>

## 機能

### プロファイル：モデルではなく戦略を選ぶ

モデル名に `hub/<profile>` を指定すると、9AIHub はそのプロファイルのティアを順にたどります。ティア内では
ターゲットを順番に試し、各プロバイダーのアカウントはラウンドロビンで回します。具体的な名前
（`anthropic/claude-sonnet-5-5`、または単に `claude-sonnet-5-5`）を送ればプロファイルを経由しません。

**`hub/best`**：最も強いモデルを優先。失敗したときだけフォールバック。

| ティア | ターゲット |
|---|---|
| frontier | Claude Fable 5.2、GPT-6.3 Astra、Gemini 4 Carbon（直接、次に OpenRouter 経由） |
| strong | Claude Opus 5.5、Gemini 4 Argon、OpenRouter 経由の Claude Opus 5.5 |

**`hub/balanced`**（デフォルト）：強力な中型モデル、次に安価なプロバイダー、最後にローカル。

| ティア | ターゲット |
|---|---|
| primary | Claude Sonnet 5.5、GPT-6.2 Sol、Gemini Helium（直接、次に OpenRouter 経由） |
| cheap | DeepSeek V4 Pro、DeepSeek V4.1 Flash（直接、次に OpenRouter）、Gemini 3.8 Flash、Claude Haiku 5.5、GPT-6 Luna、… |
| local | Ollama `qwen3-coder`、`qwen3.5` |

**`hub/cheap`**：十分な能力を持つ最安のモデルを優先し、次にローカル。

| ティア | ターゲット |
|---|---|
| cheap | DeepSeek V4.1 Flash、Claude Haiku 5.5、GPT-6 Luna、Gemini 3.5 Flash-Lite、DeepSeek V4 Pro（直接および OpenRouter 経由） |
| local | Ollama `qwen3-coder`、`qwen3.5` |

**`hub/free`**：公式の無料枠だけを使い、最も強い無料のコーディングモデルから順に、最後にローカル。$0 で計上。

| ティア | ターゲット |
|---|---|
| free | NVIDIA Kimi K3、NVIDIA DeepSeek V4 Pro、OpenRouter GLM-5.3 `:free`、NVIDIA GLM-5.3、Gemini 3.8 Flash、Cerebras / Groq Qwen 3.8 27B、Cohere Command A+、GPT-OSS 120B（Cerebras、Groq、SambaNova）、Requesty Gemma 4 31B、Gemini 3.5 Flash-Lite |
| local | Ollama `qwen3-coder`、`qwen3.5` |

プロファイルはただの設定です。編集も、独自プロファイルの追加も、ティアごとの日次予算の設定もできます。
詳細：[docs/profiles-and-routing.md](../../docs/profiles-and-routing.md)。

<a id="code-for-free"></a>

### 無料でコーディング

`hub/free` はプロバイダーの公式無料枠に載っているモデルだけにルーティングするので、カードなしでコーディング
エージェントを動かせます。次のキーを 1 つ以上取得してください（どれも無料で、サブスクリプションのトークンは
使いません）：

| キー | 取得先 | 使えるもの |
|---|---|---|
| NVIDIA API Catalog | [build.nvidia.com](https://build.nvidia.com) | Kimi K3、DeepSeek V4 Pro、GLM-5.3 をトークン課金なしのトライアルで（約 40 RPM） |
| Google AI Studio | [aistudio.google.com](https://aistudio.google.com) | 課金なしのキーで Gemini 3.8 Flash と 3.5 Flash-Lite（1 日の上限は小さめ） |
| Cerebras | [cloud.cerebras.ai](https://cloud.cerebras.ai) | Qwen 3.8 27B と GPT-OSS 120B、1 日約 100 万トークン |
| Groq | [console.groq.com](https://console.groq.com) | GPT-OSS と Qwen 3.8 27B、モデルごとに 1 日 100 リクエスト |
| OpenRouter | [openrouter.ai](https://openrouter.ai) | GLM-5.3 などの `:free` モデル、1 日 50 リクエスト（$10 チャージ後は 1,000） |
| Cohere | [dashboard.cohere.com](https://dashboard.cohere.com) | Command A+、レート制限の範囲で無料 |
| SambaNova、Requesty | [cloud.sambanova.ai](https://cloud.sambanova.ai)、[app.requesty.ai](https://app.requesty.ai) | GPT-OSS 120B / Gemma 4 31B、1 日の上限は小さめ |

```bash
9aihub add-key nvidia        # paste the key when prompted; repeat for each provider
9aihub add-key gemini
9aihub connect claude-code --map opus=hub/free --map sonnet=hub/free --map haiku=hub/free
```

デスクトップアプリの **Providers → Free tier** フィルターに、すべての無料枠が上限と登録リンク付きで並びます。
`hub/free` 経由で無料枠のモデルに送ったリクエストは $0 で記録されます。同じモデルを別の経路で呼んだ場合
（たとえば `gemini/gemini-3.8-flash` を直接）は有料価格のままです。Gemini、Groq、Cerebras は有料キーでも同じ
モデル ID で課金するためです。無料枠は頻繁に変わり、レート制限もあります。複数のプロバイダーを追加して
`hub/free` がフォールバックできるようにし、最後のティアにはローカルモデルを残しておきましょう。

### 説明できるルーティング

ログ内の各リクエストにはルーティング理由が付きます。例：

```
model_map 'claude-*' → hub/balanced; balanced/cheap #2: deepseek/deepseek-flash via 'personal'
(skipped: anthropic key 'work' cooling down 42s for claude-sonnet-5-5, openai/gpt-6.2-sol: no enabled openai account, …)
```

エラーは分類してから対処を決めます。認証やクォータの失敗は**そのキー**をクールダウンし、
レート制限は**そのキーとモデル**をバックオフ、5xx とタイムアウトは短いクールダウン、不正なリクエストは
そのまま返し、健全なキーをクールダウンさせることはありません。フォールバックは最初のトークンが
ストリーミングされる前にしか起きないので、あるモデルの回答の途中から別のモデルに切り替わることはありません。

<a id="routing-that-keeps-agents-working"></a>

### エージェントを止めないルーティング

- **セッションスティッキネス。** 会話の続きのターンは、健全な間は前のターンと同じキーとモデルに送られるので、
  Anthropic、OpenAI、DeepSeek、Gemini のプロンプトキャッシュが当たり続けます。Claude Code と Codex の
  セッション ID や `prompt_cache_key` が送られてくればそれを使い、なければ会話冒頭のハッシュを使います。
  保持するのはハッシュだけで、メモリ上に 1 時間だけです。
- **ツール呼び出しの復元。** 安価なモデルやオープンモデルがツール呼び出しをテキスト（`<tool_call>…`、
  `[TOOL_CALLS]…`、JSON ブロック）で書いてきたとき、宣言済みのツール名でスキーマに合う引数の場合に限り、
  ハブが本物のツール呼び出しに変換してクライアントに渡します。そうでなければテキストはそのままです。
- **空応答のフェイルオーバー。** テキストもツール呼び出しもない 200 応答は、ツールに何かが届く前に次の候補で
  再試行されます。ストリーミングでも同じです。

詳細：[docs/profiles-and-routing.md](../../docs/profiles-and-routing.md#session-stickiness)。

<a id="runaway-guard-stop-agents-that-loop"></a>

### Runaway Guard：ループするエージェントを止める

エージェントはときどき行き詰まります。同じ引数で同じツールを呼び、同じ結果を受け取る、の繰り返し。あるいは
普通のタスクではありえない量のトークンを 1 セッションで消費する。ハブはエージェントのセッションごとに
（ハッシュのみ、メモリ上で）同一ターンの繰り返し（デフォルト 6 回）、1 分あたり 120 リクエスト超、1 セッションで
5,000 万トークン / $20 超を監視します。最初は**警告**（ルートの注記、`x-9aihub-guard: warn`、ダッシュボード）、
ループが続けばセッションを 10 分間**ブロック**し、ツール自身の形式でわかりやすいエラーを返します。ブロックされた
リクエストがプロバイダーに届くことはありません。ダッシュボードの Guard パネルか `9aihub guard resume <id>` で
再開でき、ハブキーごとにセッション上限も設定できます。詳細：[docs/runaway-guard.md](../../docs/runaway-guard.md)。

<a id="secret-shield-keys-never-leave-your-machine"></a>

### Secret Shield：キーはマシンの外に出ない

リクエストを上流に送る前に、ハブはプロンプトとツール結果の中にある API キーやトークン（OpenAI、Anthropic、
Google、AWS、GitHub、Slack、Stripe、JWT、秘密鍵、`.env` の高エントロピーなシークレット、9AIHub のキー、ハブに
保存されたすべてのプロバイダーキーの完全一致）を `[REDACTED:openai_key:3f2a]` のような安定したプレースホルダーに
置き換えます。モデルがプレースホルダーを書き戻したとき（たとえばエージェントが `.env` を書くとき）は、ツールへ
返す途中で本来の値に戻します。ストリーミングでも同じです。対応表はそのリクエストの間しか存在しません。ルート理由
には `shield: masked 2 secrets` と出て、ダッシュボードは種類を数えるだけで値は表示しません。
`[shield] mode = "off" | "mask" | "mask_restore"`、許可リストのパターンがあり、サーバーではハブキーに対して
必須にもできます。詳細：[docs/secret-shield.md](../../docs/secret-shield.md)。

<a id="prove-the-cheapest-model-that-can-do-your-work"></a>

### Prove：*あなたの*仕事をこなせる最安のモデル

ベンチマークはあなたのコードベースについてほとんど何も語りません。`9aihub prove scan` は git の履歴をたどって
コードとテストを一緒に変更したコミットを選び、使い捨てのコピーで 1 つずつ確認します。コミットのテストが親では
失敗し、そのコミットでは通ること（不安定なテストを除くため 2 回ずつ）。費用はかからず、コードはどこにも送られ
ません。`9aihub prove run --models a/x,b/y --dry-run` は計画とカタログ価格による費用見積もりを表示します。本番の
実行では、各モデルが同じ組み込みハーネスでハブ経由でタスクをやり直し（モデルのコマンドはネットワークなしの
Docker または bubblewrap サンドボックスで実行）、各試行はコミットの元のテストで採点されます。`9aihub prove report`
はモデルごとに合格率（95% 区間付き）、解けたタスクあたりの費用、所要時間の中央値を表示します。

**本番の実行は費用がかかり、指定したモデルにコードを送るため、デフォルトでオフです。** `[prove] allow_paid = true`、
明示的な `--budget-usd`（実行後に失効する一時的なハブキーで強制）と `--yes` が必要です。
詳細：[docs/prove.md](../../docs/prove.md)。

### Squeeze：ツール出力は小さく、シグナルはそのまま

コーディングエージェントはコマンドの生の出力をコンテキストに貼り付けます。300 行の成功したテスト、`npm install`
の進捗、再帰的なファイル一覧、巨大な diff。Squeeze はそうしたツール結果を上流に送る前に書き換えます。
ANSI や進捗の再描画を取り除き、失敗したテストを残して成功したテストを落とし、一覧を要約し、
繰り返されるビルド行をまとめ、長すぎる出力は先頭と末尾だけに切り詰めます。

記録した 10 個の実環境フィクスチャ（cargo/pytest/go test、cargo build、npm install、git
diff/status/log、`ls -R`、`rg`）では、Squeeze はツール結果のテキストを合計で **82.6%** 削減しました（フィクスチャごとに
64% から 99.6%、`git diff` は 32%）。これらのフィクスチャは意図的にノイズの多いものです。実際のセッションには
Squeeze が触れないシステムプロンプト、コード、ファイル読み込みも含まれるため、**セッション単位の削減はずっと小さくなります。
設計目標は、ツールを多用するエージェントセッションで入力トークンを約 20〜40% 減らすことです。**
完全なセッションのベンチマークはまだ取っていません。この範囲は測定値ではなく目標として扱ってください。

Squeeze はファイル読み込み系ツール（`Read`、`read_file`、`view`、…）や `cat`/`head`/`sed`
のようなコマンドを**決して**変更しません。エージェントが次に行う Edit がそのバイト列と完全に一致する必要があるからです。
短いエラー（4,000 文字未満）はそのまま通します。出力が長くなることもありません。
詳細：[docs/squeeze.md](../../docs/squeeze.md)。

### 節約台帳

すべてのリクエストについて、入出力トークン、キャッシュの読み書き、コスト（プロバイダーの TOML 価格に基づく）、
Squeeze で節約したトークンとその金額を記録します。デスクトップアプリでは今日、7 日間、30 日間の合計を表示します。

### 複数アカウントのラウンドロビン

同じプロバイダーに複数のキーを追加できます（`--label work`、`--label personal`）。ルーターはそれらを順番に使い、
キーごとの状態（クールダウン、直近のエラー、レイテンシ、成功・失敗回数）を追跡します。

<a id="quota-tracking"></a>

### クォータ追跡

**Quota** ページには、プロバイダーキーとハブキーごとの使用量とリセット時刻が表示され、80 % で警告が出ます。
数値の出どころは、プロバイダーがもともと返しているレート制限ヘッダー（OpenAI、Anthropic、Groq などの
OpenAI 互換 API、`429` 時の OpenRouter）、オンにした場合の OpenRouter と DeepSeek のキー情報エンドポイント、
または自分で入力した上限（日次・月次のリクエスト数、トークン、ドル。リセットの時刻・日・タイムゾーン付き）を
ハブが数えたものです。使い切ったキーはリセットまでスキップされます。クォータ確認のためにリクエストを消費する
ことはなく、サブスクリプションのトークンを読むこともありません。詳細：[docs/quota.md](../../docs/quota.md)。

<a id="combo-models"></a>

### コンボモデル

`my-coder` のような独自のモデル名を付け、`provider/model` ターゲットの順序付きリストと、フォールバック、
重み付きラウンドロビン、最安優先のいずれかの戦略を割り当てます。どのクライアントからも `/v1` で呼べて、
`/v1/models` にも載り、ハブキーのモデル許可リストはそのターゲットにも適用されます。

```sh
9aihub combo add my-coder anthropic/claude-sonnet-5-5 openai/gpt-6.2-sol
```

**Combos** ページ（ドラッグで並べ替え、どのターゲットが応答するかテスト）か `9aihub combo add|list|rm|test` で
管理します。詳細：[docs/combos.md](../../docs/combos.md)。

<a id="free-model--price-updates"></a>

### モデルと価格の無料アップデート

新しいモデル、価格の変更、コンテキストウィンドウ、無料枠は、マージされたその日にアップグレードなしでハブに
届きます。ほかのルーターではサブスクリプションとして売られていますが、ここでは無料です。
[`providers/`](../../providers/) への変更はすべて署名付きカタログにビルドされ、ハブは 1 日 1 回それを確認し、
Ed25519 署名を検証し、古いファイルや大きすぎるファイルを拒否し、オフライン時は最後の正常なコピーを使い続けます。
更新するのはデータだけで、使用中のプロバイダーのエンドポイントや認証方式は変えず、自分のプロバイダーファイルが
常に優先されます。リクエストは匿名です（ID なし、テレメトリなし）。`[catalog] auto_update = false` でオフにでき、
**Settings → Model catalog** と `9aihub catalog status|update` でバージョンの確認や **Check now** ができます。
確認が動くのはカタログの公開鍵を含むビルドだけで、メンテナーが公開鍵を公開するまで
（[メンテナー向け設定](../../docs/catalog.md#maintainer-setup-one-time)）、ハブはリクエストを送らずバイナリ内蔵の
データを使います。詳細：[docs/catalog.md](../../docs/catalog.md)。

### 予算

任意のティアに `daily_budget_usd` を設定できます。そのティアの今日の支出が上限に達すると、
翌日までそのティアはスキップされます（ルーティング理由にもそう記録されます）。

### デスクトップアプリ

ルーターをプロセス内で動かす Tauri 2 のトレイアプリ（React + TypeScript）です。概要、ルーティング理由付きの
リアルタイムのリクエスト一覧、プロバイダーとキー、プロファイル、ワンクリックでのクライアント接続、設定、
⌘K コマンドパレットを備えています。ウィンドウを閉じてもルーターはトレイで動き続けます。

![ライブリクエスト](../../docs/images/live.png)

詳細：[docs/desktop.md](../../docs/desktop.md)。

### Web ダッシュボードと閲覧専用の共有

`9aihub serve` は `http://127.0.0.1:31391/` でダッシュボードも提供します。`9aihub share` は
スマートフォンや別のコンピューター向けの**閲覧専用リンク**を表示します。ライブのフロー、使用量、プロバイダーの状態は見えますが、
キー、プロンプト、設定は見えません。`--tunnel cloudflare` または `--tunnel tailscale` を付けると別のネットワークから
アクセスできます（インストール済みのツールを使い、何も同梱しません）。`9aihub share --revoke` でいつでも取り消せます。
詳細：[docs/remote-dashboard.md](../../docs/remote-dashboard.md)。

<a id="remote-access-accounts-and-hub-keys"></a>

### リモートアクセス、アカウント、ハブキー

独自ドメイン（`https://hub.example.com`）でどこからでもハブを使えます。**Settings › Public access** で
Cloudflare API トークンを貼り付け、ゾーンとサブドメインを選ぶと、ハブが Cloudflare Tunnel と DNS レコードを
設定します。動かすのはインストール済みの `cloudflared` で、何も同梱しません。ドメインがなければ
`trycloudflare.com` のクイックトンネルも使えます。公開アクセスはデフォルトでオフで、公開ホスト名で匿名で使える
ものはありません：

- **アカウント。** オーナーはサインイン（argon2id パスワード + 任意の TOTP 2FA）するとダッシュボードの全機能を
  使えます。作成した一般アカウントは自分のキーの使用量を見て、自分のキーでチャットできます。
- **ハブキー**（`sk-hub-u-…`）。人やツールごとに専用のキーを発行し、日次・月次のトークン上限、USD 上限、
  毎分のリクエスト数、モデルの glob、有効期限を設定できます。上限を超えたリクエストには、どの上限でいつリセット
  されるかを示す `429` または `403` がクライアント自身のエラー形式で返ります。キーはハッシュで保存され、表示は
  1 回だけ、失効は即時です。
- **監査ログ**：サインイン、サインイン失敗、キー・ユーザー・設定の変更を、クライアントの IP 付きで記録します。

詳細：[docs/remote-access.md](../../docs/remote-access.md)。

<a id="run-it-for-your-team-vps--docker"></a>

### チームで運用する（VPS / Docker）

会社全体で 1 つのハブを運用できます。管理者は会社が支払うプロバイダーの API キーを登録し、社員はそれぞれ
アカウントと、トークン・USD・レート・モデルの上限付きの自分のハブキーを受け取ります。**サーバーモード**では
すべてのリクエストを公開扱いにします：ダッシュボードはオーナーのサインイン（+ 2FA）、`/v1` はハブキー、HTTP
経由の管理トークンはなし、CLI Bridge もなし（サブスクリプションは個人のもの）。プロバイダーキーは、データボリュームの
外で管理する鍵で暗号化して保存されます。サーバーでは `hub/free` は NVIDIA NIM と Cohere のトライアルキーを
スキップします。トライアルの規約が対象とするのはキー所有者自身の評価であり、会社で共有するハブではないから
です（管理者が再度有効にできます）。

```sh
git clone https://github.com/modoro-digital/9AiHub.git && cd 9AiHub/deploy
cp .env.example .env                                  # HUB_DOMAIN=hub.example.com
mkdir -p secrets && openssl rand -hex 32 > secrets/9aihub_secrets_key
sudo chown 10001:10001 secrets/9aihub_secrets_key && sudo chmod 400 secrets/9aihub_secrets_key
docker compose up -d                                  # 9AIHub + Caddy (automatic HTTPS)
docker compose exec 9aihub 9aihub user add admin --owner
```

compose ファイルは `ghcr.io/modoro-digital/9aihub`（linux/amd64 と linux/arm64）を取得します。バージョンを固定
するには `deploy/.env` に `NINEAIHUB_VERSION=0.3.0` を書きます。イメージはリリースワークフローが push するので、
リリースのファイルより少し遅れて公開されます。このチェックアウトからビルドする場合は
`deploy/docker-compose.yml` の `build:` 行のコメントを外してください。

あとは `https://hub.example.com` でサインインします。Docker なしなら、任意の TLS リバースプロキシの背後で
`9aihub serve --server --public-url https://hub.example.com` を
[`deploy/9aihub.service`](../../deploy/9aihub.service) の systemd ユニットと一緒に使います。バックアップ、
アップグレード、鍵のローテーション、ファイアウォール：[docs/server-mode.md](../../docs/server-mode.md)。

<a id="supported-tools"></a>

## 対応ツール

| クライアント | セットアップ | 方法 |
|---|---|---|
| **Claude Code** | 自動 + モデルマッピング | `~/.claude/settings.json` に `ANTHROPIC_BASE_URL` と `ANTHROPIC_AUTH_TOKEN` を設定します。Opus / Sonnet / Haiku のティア、サブエージェント、起動時のモデルを任意の 9AIHub ターゲットにマッピングすることもできます（`9aihub connect claude-code --map opus=hub/best --map haiku=hub/cheap`）。 |
| **OpenCode** | 自動 + モデルマッピング | `~/.config/opencode/opencode.json` に `9aihub` プロバイダー（`@ai-sdk/openai-compatible`）、`model`、必要に応じて `small_model` を追加します。 |
| **Qwen Code** | 自動 + モデルマッピング | `~/.qwen/settings.json` に `modelProviders.openai` エントリを追加し、OpenAI 認証タイプを選んで `model.name` を設定します。 |
| **Factory Droid** | 自動 + モデルマッピング | `~/.factory/settings.json` の `customModels` に最大 3 つの `9AIHub · <model>` エントリを追加します。 |
| **DeepSeek Harness** | 自動 | `~/.dsh/.env` に `DEEPSEEK_BASE_URL` と `DEEPSEEK_API_KEY` を設定します（`9aihub connect dsh`）。DeepSeek ルートは Anthropic Messages を使います。`deepseek-*` は `model_map` で割り当てます。 |
| **Cline**、**Roo Code**、**Kilo Code** | 手動 | OpenAI Compatible プロバイダーで base URL を `http://127.0.0.1:31391/v1`、キーを `sk-hub-…` にします。これらの拡張機能は設定をエディタのストレージに保存するため、こちらからは書き込めません。 |
| **Continue** | 手動 | `~/.continue/config.yaml` に `apiBase` 付きの `provider: openai` モデルを追加します。 |
| **Zed** | 手動 | Zed の設定の `language_models.openai_compatible`。キーは Agent Panel で入力します。 |
| **Crush**、**Goose**、**Aider** | 手動 | カスタム completions プロバイダー（`crushrc`）、`OPENAI_HOST` 付きの OpenAI プロバイダー（`goose configure`）、または `openai-api-base` + `openai/<model>`（aider）。 |
| **Codex CLI** | 自動 + モデルマッピング | `~/.codex/config.toml` に `wire_api = "responses"` の `[model_providers.9aihub]` プロバイダーと、`model_provider`、`model` を追加します。Codex は 9AIHub の OpenAI **Responses API**（`/v1/responses`）と通信し、任意のプロバイダーへルーティングされます。 |
| **Cursor** | 非対応 | Cursor はカスタムエンドポイントを自社サーバーから呼び出すため、`127.0.0.1` 上のハブには到達できません。9AIHub をインターネットに公開することはサポート外で、推奨もしません。 |

`connect` は元のファイルを一度だけバックアップし（`<file>.9aihub.bak`）、アトミックに書き込み、解析できないファイルには
手を付けず、変更内容を正確に記録するので、`disconnect` はその部分だけを元に戻します。
クライアントごとの詳細と出典：[docs/clients.md](../../docs/clients.md)。

OpenAI Chat Completions、OpenAI Responses API（ステートレス）、Anthropic Messages のいずれかを話す
ツールなら他のものでも動きます。`http://127.0.0.1:31391/v1`（OpenAI）または `http://127.0.0.1:31391`（Anthropic）
を指定し、`sk-hub-…` キーを使ってください。

<a id="providers"></a>
<a id="supported-providers"></a>

## 対応プロバイダー

[`providers/*.toml`](../../providers/) から生成：API とローカルのプロバイダーが 118（オプトインの CLI Bridge
3 件は [CLI Bridge](#cli-bridge-experimental-opt-in) を参照）。価格とモデル一覧は 2026-12-21 と 2026-12-22 に確認
しました。ID、ティア、モデル数、無料枠、注記を含む完全な表は[英語版 README](../../README.md#providers) にあります。

- **モデルラボ（16）：** OpenAI、Anthropic、Google Gemini、xAI、Mistral、Cohere、DeepSeek、Meta、Amazon Nova、AI21、Arcee、Reflection AI、Sakana AI、poolside、WRITER、Upstage
- **高速推論と GPU クラウド（28）：** Groq、Cerebras、Fireworks、Together、Hyperbolic、Nebius、Chutes、SambaNova、DeepInfra、Novita、Baseten、Parasail、FriendliAI、Crusoe、GMI Cloud、Featherless、Inception、Morph、Doubleword、Tenstorrent、W&B (CoreWeave)、Prime Intellect、NEAR AI、Phala、Tinfoil、Synthetic、Tinker、Ollama Cloud
- **ゲートウェイとアグリゲーター（13）：** OpenRouter、NVIDIA NIM、Vercel AI Gateway、Requesty、Hugging Face、AI/ML API、Kilo、LLM Gateway、OpenCode Console、Abacus.AI、Poe、Venice、Cortecs
- **ハイパースケーラーとプラットフォーム（8）：** Amazon Bedrock、Azure OpenAI、Cloudflare Workers AI、Oracle OCI、Snowflake Cortex、DigitalOcean、Vultr、Hetzner
- **ヨーロッパ（8）：** Scaleway、OVHcloud、STACKIT、Infomaniak、evroc、Berget、Regolo、CloudFerro
- **中国とアジア（22）：** Qwen（Model Studio、Bailian）、Z.ai / Zhipu、Moonshot Kimi（+ 中国）、MiniMax（+ 中国）、SiliconFlow（+ 中国）、StepFun、Baidu Qianfan、Volcano Engine Ark、BytePlus、Tencent TokenHub、Huawei MaaS、SenseNova、Xiaomi MiMo、LongCat、Qiniu、ModelScope、Sarvam
- **ローカルサーバー、キー不要（23）：** Ollama、LM Studio、vLLM、llama.cpp、Jan、SGLang、LocalAI、TGI、Docker Model Runner、Xinference、LiteLLM Proxy、KoboldCpp、TabbyAPI、GPT4All、text-generation-webui、Lemonade、mistral.rs、exo、LMDeploy、llamafile、RamaLama、llama-swap、MLX LM

既存のワイヤーフォーマットを話すプロバイダーの追加は、TOML ファイル 1 つと組み込みリストへの Rust 1 行で済みます。
[docs/adding-a-provider.md](../../docs/adding-a-provider.md) を参照してください。

<a id="configuration"></a>

## 設定

`config.toml` は初回起動時に、新しいローカルキーと組み込みプロファイル付きで作成されます。

| OS | 設定（`config.toml`、`providers/`） | データ（`9aihub.db`） |
|---|---|---|
| Linux | `~/.config/9aihub/` | `~/.local/share/9aihub/` |
| macOS | `~/Library/Application Support/9aihub/` | 同じ |
| Windows | `%APPDATA%\9aihub\` | 同じ |

| 環境変数 | 効果 |
|---|---|
| `NINEAIHUB_HOME` | すべて（設定、プロバイダー、データベース、シークレットファイル）をこの 1 つのディレクトリに置く |
| `NINEAIHUB_SECRETS=file` | API キーを OS のキーチェーンではなくパーミッション `0600` の `secrets.json` に保存（ヘッドレスサーバー、CI 向け） |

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

`profiles` のリストは組み込みプロファイルを置き換えるので、引き続き使いたい場合は生成された `best`/`balanced`/`cheap`
のエントリを残してください。完全なリファレンス：[docs/configuration.md](../../docs/configuration.md)。

<a id="privacy--security"></a>

## プライバシーとセキュリティ

- **ローカルのみ。** ルーターは `127.0.0.1` にバインドし、このマシンを指す `Host` 名にだけ応答します
  （DNS リバインディング対策）。
- **2 種類のシークレット。** AI ツールに渡すのはプロキシキー（`sk-hub-…`）で、`/v1/*` でしか使えません。管理
  API（`/api/*`：アカウント、設定、クライアント設定）には別の管理トークン（`sk-hub-admin-…`）が必要で、
  これはツールの設定に書き込まれることはなく、`Forwarded`/`X-Forwarded-For` ヘッダーのないループバックリクエストにしか
  応答しないため、トンネル経由では到達できません。ツールの設定が漏れても、プロバイダーキーの読み取りや転送先の変更には使えません。
- **キーはエンドポイントに紐づく。** アカウントの base URL を別ホストに変える場合は、API キーの再入力が必要です。
- **キーは OS のキーチェーンに保存**（macOS Keychain、Windows Credential Manager、Linux の Secret Service）。
  キーチェーンが使えない場合はパーミッション `0600` のファイルに保存し、9AIHub が警告します。初回使用時に選ばれた
  バックエンドは記憶されるので、キーチェーンの可用性が変わってもキーが「消える」ことはありません。キーが SQLite や
  ログに入ることはありません。
- **ログはメタデータのみ。** 台帳に保存するのはモデル、トークン、コスト、レイテンシ、ステータス、ルーティング理由で、
  プロンプトや応答は保存しません。上流のエラーテキストは 300 文字までに切り詰め、キーらしきものは伏せ字にします。
- **閲覧専用の共有はオプトイン。** ビューアートークン（`sk-hub-view-…`）は `/view/api/*` 上の伏せ字済みメタデータを
  読めるだけで、レート制限があり、`9aihub share --revoke` で取り消せます。
- **チャットはあなたのマシンに残る。** デスクトップアプリの Chat 画面は、会話をアプリのローカル IndexedDB にのみ保存します。
  会話はチャット相手のプロバイダーには送られますが、ハブのログに書かれたり閲覧用リンクで共有されたりすることはありません。
  会話を削除すれば完全に消えます。
- **シークレットは送信前にマスク。** [Secret Shield](../../docs/secret-shield.md) は、リクエストがどの
  プロバイダーに送られる前にも API キー、トークン、秘密鍵、`.env` のシークレット、ハブに保存されたすべての
  プロバイダーキーをプレースホルダーに置き換え、ローカルのツールへ返す応答の中でだけ元に戻します。対応表は
  1 リクエストの間だけメモリ上にあり、ログとダッシュボードに見えるのは件数と種類だけです。
- **暴走するエージェントは止める。** [Runaway Guard](../../docs/runaway-guard.md) は、ループや使いすぎの
  エージェントセッションをまず警告し、次にブロックします。メモリ上で、ハッシュだけを使います。
- **公開アクセスはオプトインで、匿名にはならない。** 公開ホスト名では、ダッシュボードにはアカウント
  （`Secure; HttpOnly; SameSite=Strict` の Cookie、CSRF トークン、サインインのレート制限とロックアウト）、
  `/v1/*` にはハブキーが必要です。管理トークンはそこでは拒否されます。
- **テレメトリなし。** 9AIHub が通信するのは設定したプロバイダーだけで、アナリティクスもクラッシュレポートも
  ありません。唯一の例外はオフにできる[モデルカタログ](../../docs/catalog.md)の確認で、1 日 1 回、GitHub 上の
  公開された署名付きファイルを匿名で `GET` します（識別子なし、送るのは `User-Agent: 9aihub/<version>` のみ）。
  `[catalog] auto_update = false` でオフにできます。

脆弱性を見つけた場合は [SECURITY.md](../../SECURITY.md) を参照してください。

<a id="subscriptions--terms-of-service"></a>

## サブスクリプションと利用規約

9AIHub は**サブスクリプションの OAuth トークン（Claude Pro/Max、ChatGPT Plus など）を読み取らず、保存せず、
プロキシもしません**。各プロバイダーの**公式 API キー**で動作します。

消費者向けサブスクリプションは、ベンダー自身のアプリ向けにライセンスされています。たとえば Anthropic は、
サードパーティのツールが Free、Pro、Max プランの認証情報を通してリクエストをルーティングすることや、Claude.ai の
セッショントークンを仲介することを認めていません。Anthropic の
[Claude Code legal and compliance ページ](https://code.claude.com/docs/en/legal-and-compliance)を参照してください。
サブスクリプションのトークンをプロキシに通すとアカウントを危険にさらすため、私たちはその機能を作りません。

<a id="cli-bridge-experimental-opt-in"></a>

### CLI Bridge（実験的、オプトイン）

*CLI Bridge* は、**自分でインストールした改変なしの公式 CLI**（Claude Code の `claude -p`、`codex exec`、
Gemini CLI）を実行します。サインインはベンダー自身のフローで行います。9AIHub は空の一時フォルダーで CLI を
サブプロセスとして起動するだけで、CLI 自身のツールはオフまたは制限されます。CLI の認証情報ファイルを読むことは
ありません。

```sh
claude login                      # the vendor's own sign-in, once
9aihub bridge test claude-cli
9aihub bridge enable claude-cli   # then use hub/subscription or claude-cli/default
```

知っておきたい制約：テキストのみ（クライアントのツールを含むリクエストはデフォルトで bridge を使いません）、リクエスト
ごとに数秒の起動時間、CLI ごとに独自のシステムプロンプトが加わる、ローカルのリクエストのみ、CLI ごとの同時実行は
デフォルトで 2、費用は $0 の "subscription" と表示。**動かすのはあなたの公式 CLI です。ベンダーの規約を守る責任は
あなたにあり、個人の対話的な利用を想定しています。** 詳細：[docs/cli-bridge.md](../../docs/cli-bridge.md)。

<a id="roadmap"></a>

## ロードマップ

**次の予定**
- **コンテキスト超過時の自動再ルーティング**（より大きなコンテキストのモデルへ）
- **署名付きデスクトップビルド**（macOS の公証、Windows のコード署名）、その後デスクトップアプリの Homebrew cask

対象外：Web スクレイピングによる「無料」プロバイダー、MITM による傍受、サブスクリプションのトークンの再利用、画像/音声のエンドポイント。

<a id="faq"></a>

## よくある質問

### 9AIHub は無料でオープンソースですか？

はい。コードは MIT ライセンスで GitHub にあります。9AIHub 自体は無料です。自分の API キーで使った分を
プロバイダーに直接支払うか、無料枠（Cohere、NVIDIA NIM）や Ollama のローカルモデルを使います。

### 選んだプロバイダー以外にプロンプトが送られることはありますか？

いいえ。間に 9AIHub のサーバーはありません。ルーターはあなたのマシンで動き、`127.0.0.1` にバインドし、
各リクエストをプロファイルが選んだプロバイダーに直接送ります。テレメトリはなく、台帳に保存するのはメタデータだけで、
プロンプトや応答は保存しません。クラウドのプロバイダーに送るプロンプトは、プロバイダーが読む必要があるので当然
マシンの外に出ますが、その中の API キーやトークンは先に [Secret Shield](../../docs/secret-shield.md) がマスク
します。手元から出したくなければ Ollama にルーティングしてください。
[プライバシーとセキュリティ](#privacy--security)を参照。

### どのツールが使えますか？

Claude Code、Codex CLI、OpenCode、Qwen Code、Factory Droid、DeepSeek Harness は自動で接続できます。Cline、Roo Code、
Kilo Code、Continue、Zed、Crush、Goose、Aider は、9AIHub が表示する手順に沿って少し手作業が必要です。
OpenAI Chat Completions、OpenAI Responses API、Anthropic Messages を話すツールなら他のものも動きます。
Cursor は自社サーバーからカスタムエンドポイントを呼ぶため使えません。[対応ツール](#supported-tools)を参照。

### Claude や ChatGPT のサブスクリプションは使えますか？

そのトークンを通しては使えません。9AIHub は公式の API キーで動き、サブスクリプションの OAuth トークンを読んだり、
保存したり、プロキシしたりすることはありません。実験的でオプトインの [CLI Bridge](#cli-bridge-experimental-opt-in)
は、代わりに自分でインストールした公式 CLI を動かします。それ以外は API キー、無料枠、ローカルモデルを使って
ください。[サブスクリプションと利用規約](#subscriptions--terms-of-service)を参照。

### チームで 1 つのハブを共有できますか？

できます。VPS で[サーバーモード](#run-it-for-your-team-vps--docker)で動かします。管理者が会社の支払う API キーを
登録し、各メンバーにアカウントと、トークン・USD・レート・モデルの上限付きのハブキーを渡します。監査ログも
残ります。共有するのは API キーにしてください。Claude Pro/Max や ChatGPT Plus などのプランは個人向けなので、
サーバーモードでは CLI Bridge はオフです。

### なぜ Rust なのですか？

ルーターは一日中あらゆるリクエストの前に立つので、小さく、予測可能で、安全であるべきです。Rust のおかげで、
約 15 MB のネイティブバイナリ 1 つ、アイドル時約 26 MB のメモリ、Node や Docker のランタイム不要、
すべての crate で `unsafe` コードを禁止、という形にできています。デスクトップアプリの中でも同じコアが動いています。

### プロバイダーを直接呼ぶのと何が違うのですか？

ツールやプロバイダーごとに設定する代わりに、すべてのツールでエンドポイントとローカルキーが 1 つで済みます。
さらに、最初のバイトがストリーミングされる前のティア・プロバイダー・キーをまたいだフォールバック、
ノイズの多いツール出力を削る Squeeze、リクエストごとのコストを記録する節約台帳、ティアごとの日次予算、
すべてのリクエストのルーティング理由が手に入ります。

### 完全にローカルで動かせますか？

はい。Ollama はキー不要の組み込みプロバイダーで、`hub/balanced` と `hub/cheap` のプロファイルは最初から
`local` ティアで終わります。Ollama だけを対象にしたプロファイルを作れば、どのリクエストもマシンの外に出ません。

### デスクトップ版は署名されていますか？

まだです。初回起動時に OS が警告を出します。[未署名のデスクトップアプリを開く](#opening-the-unsigned-desktop-app)
の手順に従うか、SHA-256 チェックサムを確認するか、代わりに CLI とブラウザのダッシュボードを使ってください。

<a id="contributing"></a>

## コントリビュート

いちばん手早い協力方法：**プロバイダーの追加か、モデル価格の修正です。TOML のプルリクエストだけで済みます。**
[docs/adding-a-provider.md](../../docs/adding-a-provider.md) と [CONTRIBUTING.md](../../CONTRIBUTING.md) から始めてください。

ドキュメント（英語）：[Getting started](../../docs/getting-started.md) · [Configuration](../../docs/configuration.md) ·
[Profiles & routing](../../docs/profiles-and-routing.md) · [Squeeze](../../docs/squeeze.md) ·
[Clients](../../docs/clients.md) · [Desktop app](../../docs/desktop.md) · [Remote dashboard](../../docs/remote-dashboard.md) ·
[Architecture](../../docs/architecture.md) · [Admin API](../../docs/admin-api.md) · [Changelog](../../CHANGELOG.md)

<a id="license"></a>

## ライセンス

[MIT](../../LICENSE)。サードパーティのライセンスは [NOTICE](../../NOTICE) を参照してください。
