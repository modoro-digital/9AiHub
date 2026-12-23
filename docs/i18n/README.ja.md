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

[クイックスタート](#quick-start) · [機能](#features) · [対応ツール](#supported-tools) · [プロバイダー](#providers) · [FAQ](#faq) · [変更履歴](../../CHANGELOG.md)

[🇬🇧 English](../../README.md) · [🇨🇳 简体中文](README.zh-CN.md) · 🇯🇵 **日本語** · [🇰🇷 한국어](README.ko.md) · [🇪🇸 Español](README.es.md) · [🇧🇷 Português (Brasil)](README.pt-BR.md) · [🇷🇺 Русский](README.ru.md) · [🇩🇪 Deutsch](README.de.md) · [🇫🇷 Français](README.fr.md) · [🇻🇳 Tiếng Việt](README.vi.md) · [🇮🇩 Bahasa Indonesia](README.id.md)

> この翻訳は v0.2.0 のダウンロード版に対応しています。`main` の新機能（118 プロバイダー、無料枠、クォータ追跡、コンボモデル、アカウントと Hub キー、VPS でのチーム運用、CLI Bridge）は[英語の README](../../README.md) を参照してください。

![9AIHub デスクトップアプリ：概要](../../docs/images/overview.png)

</div>

> [!NOTE]
> この翻訳は英語版 README より更新が遅れている場合があります。正となるのは英語版です。プルリクエストによる改善を歓迎します。

> **ステータス：v0.2。** ルーター、CLI、デスクトップアプリは、22 プロバイダーの API キーと
> 13 のコーディングツールでエンドツーエンドに動作します。まだ初期段階のソフトウェアなので、粗い部分や 1.0 までの設定変更があり得ます。
> バグ報告やアイデアは [Issues](https://github.com/modoro-digital/9AiHub/issues) へどうぞ。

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
- **Homebrew**（macOS、Linux）：`brew install modoro-digital/tap/9aihub`（ダッシュボード内蔵の CLI。デスクトップアプリは未署名のため cask はまだありません）。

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
| `9aihub add-key <provider> [--label L] [--base-url URL]` | プロバイダーのアカウントを追加。キーは stdin から読み込み（または入力を促す） |
| `9aihub providers` | プロバイダーと設定済みアカウントを一覧表示 |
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

プロファイルはただの設定です。編集も、独自プロファイルの追加も、ティアごとの日次予算の設定もできます。
詳細：[docs/profiles-and-routing.md](../../docs/profiles-and-routing.md)。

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

<a id="supported-tools"></a>

## 対応ツール

| クライアント | セットアップ | 方法 |
|---|---|---|
| **Claude Code** | 自動 + モデルマッピング | `~/.claude/settings.json` に `ANTHROPIC_BASE_URL` と `ANTHROPIC_AUTH_TOKEN` を設定します。Opus / Sonnet / Haiku のティア、サブエージェント、起動時のモデルを任意の 9AIHub ターゲットにマッピングすることもできます（`9aihub connect claude-code --map opus=hub/best --map haiku=hub/cheap`）。 |
| **OpenCode** | 自動 + モデルマッピング | `~/.config/opencode/opencode.json` に `9aihub` プロバイダー（`@ai-sdk/openai-compatible`）、`model`、必要に応じて `small_model` を追加します。 |
| **Qwen Code** | 自動 + モデルマッピング | `~/.qwen/settings.json` に `modelProviders.openai` エントリを追加し、OpenAI 認証タイプを選んで `model.name` を設定します。 |
| **Factory Droid** | 自動 + モデルマッピング | `~/.factory/settings.json` の `customModels` に最大 3 つの `9AIHub · <model>` エントリを追加します。 |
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

[`providers/*.toml`](../../providers/) から生成しています。価格とモデル一覧は 2026-12-21 に確認済みです。

| プロバイダー | Id | デフォルトティア | ワイヤーフォーマット | モデル数 | 備考 |
|---|---|---|---|---|---|
| Alibaba Cloud Model Studio (Qwen) | `dashscope` | cheap | `openai-chat` | 3 | 国際（シンガポール）リージョン。キーはリージョンに紐づく |
| Anthropic | `anthropic` | paid | `anthropic-messages` | 4 | |
| Cerebras | `cerebras` | cheap | `openai-chat` | 3 | 有料プランのコンテキスト上限 |
| Chutes | `chutes` | paid | `openai-chat` | 4 | オープンカタログ |
| Cohere | `cohere` | free | `openai-chat` | 1 | OpenAI Compatibility API。Command A+ はレート制限まで無料 |
| DeepSeek | `deepseek` | cheap | `openai-chat` | 2 | |
| Fireworks AI | `fireworks` | paid | `openai-chat` | 4 | オープンカタログ：任意の `accounts/<owner>/models/<model>` パス |
| Google Gemini | `gemini` | paid | `gemini` | 6 | |
| Groq | `groq` | cheap | `openai-chat` | 3 | |
| Hyperbolic | `hyperbolic` | paid | `openai-chat` | 5 | オープンカタログ。ツール呼び出しのドキュメントは GLM モデルのみ |
| MiniMax | `minimax` | cheap | `anthropic-messages` | 4 | Anthropic 互換エンドポイント |
| Mistral AI | `mistral` | paid | `openai-chat` | 4 | |
| Moonshot AI (Kimi) | `moonshot` | cheap | `anthropic-messages` | 3 | Anthropic 互換エンドポイント |
| Nebius Token Factory | `nebius` | paid | `openai-chat` | 8 | オープンカタログ |
| NVIDIA NIM (API Catalog) | `nvidia` | free | `openai-chat` | 3 | オープンカタログ。無料トライアルのエンドポイントで、トークン単価なし |
| Ollama (local) | `ollama` | local | `openai-chat` | 4 | オープンカタログ：pull 済みの任意のモデルタグ。キー不要 |
| OpenAI | `openai` | paid | `openai-chat` | 4 | |
| OpenRouter | `openrouter` | paid | `openai-chat` | 11 | オープンカタログ：任意の `vendor/model` スラッグ |
| SiliconFlow | `siliconflow` | paid | `openai-chat` | 4 | オープンカタログ（国際サイト） |
| Together AI | `together` | paid | `openai-chat` | 6 | オープンカタログ |
| xAI (Grok) | `xai` | paid | `openai-chat` | 3 | 200K トークン以上のプロンプトは価格が 2 倍 |
| Z.ai (GLM) | `zai` | cheap | `anthropic-messages` | 4 | Anthropic 互換エンドポイント |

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
- **テレメトリなし。** 9AIHub が通信するのは設定したプロバイダーだけです。アナリティクスも、クラッシュレポートも、
  アップデート確認の通信もありません。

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

**計画中・実験的・未リリース：** **ご自身でインストールした改変なしの公式 CLI**（たとえば `claude -p`）を実行する
*CLI Bridge*。サインインはベンダー自身のフローで行い、9AIHub が認証情報を目にすることはありません。これらの CLI は
独自のツールとプロンプトを持つエージェントなので、ブリッジは完全なエージェントループよりも、チャット、計画、レビューの
リクエストに向いています。オプトイン、ローカル限定で、ベンダーごとの利用規約に関する注記が付く予定です。

<a id="roadmap"></a>

## ロードマップ

**次の予定**
- ベンダー公式 CLI 向けの **CLI Bridge**（オプトイン、実験的）
- **空ストリーム時のフェイルオーバー**と、コンテキスト超過時により大きなコンテキストのモデルへ自動で振り替える機能

対象外：Web スクレイピングによる「無料」プロバイダー、MITM による傍受、画像・音声エンドポイント、マルチユーザーのサーバーモード。

<a id="faq"></a>

## よくある質問

### 9AIHub は無料でオープンソースですか？

はい。コードは MIT ライセンスで GitHub にあります。9AIHub 自体は無料です。自分の API キーで使った分を
プロバイダーに直接支払うか、無料枠（Cohere、NVIDIA NIM）や Ollama のローカルモデルを使います。

### 選んだプロバイダー以外にプロンプトが送られることはありますか？

ありません。間に 9AIHub のサーバーはありません。ルーターはあなたのマシンで動き、`127.0.0.1` にバインドして、
プロファイルが選んだプロバイダーに各リクエストを直接送ります。テレメトリはなく、台帳はメタデータのみを保存し、
プロンプトや応答は保存しません。クラウドプロバイダーに送るプロンプトは、プロバイダーが読む必要があるので当然マシンの外に出ます。
ローカルに留めたい場合は Ollama にルーティングしてください。[プライバシーとセキュリティ](#privacy--security)を参照。

### どのツールが使えますか？

Claude Code、Codex CLI、OpenCode、Qwen Code、Factory Droid は自動で接続できます。Cline、Roo Code、
Kilo Code、Continue、Zed、Crush、Goose、Aider は、9AIHub が表示する手順に沿って少し手作業が必要です。
OpenAI Chat Completions、OpenAI Responses API、Anthropic Messages を話すツールなら他のものも動きます。
Cursor は自社サーバーからカスタムエンドポイントを呼ぶため使えません。[対応ツール](#supported-tools)を参照。

### Claude や ChatGPT のサブスクリプションは使えますか？

現時点では使えません。9AIHub は公式 API キーで動作し、サブスクリプションの OAuth トークンを読み取り、保存、
プロキシすることはありません。インストール済みの公式 CLI を動かす *CLI Bridge* を、実験的なオプトイン機能として
計画していますが、まだリリースされていません。それまでは API キー、無料枠、ローカルモデルを使ってください。
[サブスクリプションと利用規約](#subscriptions--terms-of-service)を参照。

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
