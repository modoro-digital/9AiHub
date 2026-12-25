# Model radar (daily new-model and price check)

New models and price changes are easy to miss. The model radar compares our provider files
([`providers/*.toml`](../providers/)) with the public [models.dev](https://models.dev) catalog once
a day and, when something differs, opens **one pull request** with the proposed edits and a summary
for a person to review. It never merges anything and never pushes to `main`.

Design and trade-offs: [ADR-020](../.10x/adrs/020-model-radar.md).

## The source

[models.dev](https://github.com/sst/models.dev) is an open-source (MIT) database of model specs and
prices, published as one JSON file, `https://models.dev/api.json`: an object keyed by provider id,
each with a `models` object keyed by model id. The radar reads `cost.input`, `cost.output`,
`cost.cache_read`, `cost.cache_write` (USD per 1M tokens, the same unit as our files),
`limit.context`, `limit.output`, `release_date`, `status`, `modalities`, `tool_call`, `reasoning`
and `attachment`. No account or key is needed.

It is a community catalog: treat every number as a lead to check on the provider's own price page,
which the summary links next to each change.

## What a run does

| Upstream says | The radar |
|---|---|
| A price of a model we list changed (input, output, cache read, cache write) | updates the value in place, keeps comments |
| Context window or max output changed | updates the value in place |
| A model we do not list, released in the last 60 days (provider policy `add`) | appends it, preceded by `# from models.dev YYYY-MM-DD, unverified`; at most 5 per provider |
| Same, for a host or aggregator (policy `report`) | lists it in the PR body only |
| A model we list is not there | lists it (report only, **never deleted**) |

Differences smaller than 1% for a price or 5% for a limit are treated as rounding and ignored
(currency conversion, or 1,000,000 vs 1,048,576 tokens); the summary counts them.
Only fields both sides have are compared: the radar never adds a cache price or a `max_output`
that our file leaves out. New models get `caps` from upstream flags (`tools` from `tool_call`,
`vision` from image input, `thinking` from `reasoning`, `prompt_cache` when a cache price is
listed, always `streaming`); check them. Deprecated models, models without text output and models
without a context window or price are skipped.

### Guard rails

Listed under **Needs check** in the PR body and **not** applied:

- a price that changes by more than **5×** either way,
- a price that drops to 0, or rises from 0 (we record no price),
- a new model whose upstream price is 0.

At most **40** edits per run; the rest are listed as deferred and come back the next day. Every
edited file is re-parsed with the registry's own validator before anything is proposed.

### Opting out: `# model-radar: pinned`

Some of our numbers differ from models.dev on purpose (a regional price, peak vs off-peak, a
long-context tier). Add a comment:

```toml
# verified: 2026-12-21 https://example.com/pricing
# model-radar: pinned          <- before the first [[models]]: the whole file is skipped
id = "example"

# model-radar: pinned          <- directly above (or inside) a [[models]] table: that model
[[models]]
id = "example-large"
```

Pinned files and models are listed in the summary and never touched. To stop one upstream model
from being proposed again, add it to `ignore_models` for that provider in the mapping (an exact id,
or a prefix ending in `*`).

## The mapping

[`crates/hub-registry/model-radar.toml`](../crates/hub-registry/model-radar.toml) maps our provider
ids to models.dev provider ids, for example:

```toml
[providers]
gemini = { upstream = "google", new_models = "add" }
openrouter = { upstream = "openrouter" }                  # new_models = "report" (default)
together = { upstream = "togetherai", ignore_models = ["meta-llama/*"] }
```

Providers that are not mapped (local servers, CLI Bridge, providers models.dev does not cover) are
never compared. An `upstream` id that is not in the source is listed under "Mapping" in the summary;
fix it with a one-line PR. Model ids match by our `id` or any alias, ignoring case.

## The workflow

[`.github/workflows/model-radar.yml`](../.github/workflows/model-radar.yml) runs daily at 02:00 UTC
and on demand (**Actions → Model radar → Run workflow**):

1. Download `api.json` with `curl` (HTTPS only, ≤ 64 MiB).
2. Run `model-radar`. The report always goes to the job summary.
3. If `providers/` changed: run `cargo test -p hub-registry`, then force-push the edits to
   `bot/model-radar` (rebuilt from `main`) and open or update one PR labelled `model-radar`, with
   the report as its body.

A pull request that changes the radar itself (its code, mapping or workflow) gets a **dry run**:
the same comparison against today's models.dev, with the report in the job summary and log, but
nothing is pushed and no PR is opened. Use it to check a mapping change.

If someone other than the bot has pushed to `bot/model-radar` (for example a reviewer fixing a
price), the run leaves the branch and PR alone and says so in the job summary, so review work is
never overwritten. Merge or close that PR and the next run starts fresh.

### CI on radar PRs

GitHub does not start workflows for events caused by `GITHUB_TOKEN`, so CI does not run on the
radar's PR by itself. The radar runs the registry tests itself before opening the PR (the PR body
says so). To run the full CI on it, **close and reopen the PR**, or push a commit. Optionally, add a
repository secret `MODEL_RADAR_TOKEN` (fine-grained token for this repo with Contents and Pull
requests read/write); the workflow then uses it and CI runs normally. Nothing else needs a secret.

### Maintainer setup (one time)

- **Settings → Actions → General → Workflow permissions:** enable **"Allow GitHub Actions to create
  and approve pull requests"**. Without it, the run fails at `gh pr create`.
- Keep branch protection on `main` with a required review: the radar never asks for auto-merge.

### After merging

Nothing else to do: the merge changes `providers/`, so the existing
[catalog workflow](catalog.md) builds and signs a new catalog and hubs pick it up within a day.
The radar itself never signs or publishes anything.

## Running it locally

```sh
curl -fsSL -o /tmp/api.json https://models.dev/api.json
cargo run -p hub-registry --bin model-radar -- \
  --source /tmp/api.json --providers providers --date "$(date -u +%F)" \
  --summary /tmp/radar.md --dry-run true
```

`--dry-run true` writes only the summary. Other options: `--mapping FILE`, `--max-changes 40`,
`--max-new-per-provider 5`, `--max-ratio 5`, `--new-within-days 60`, `--min-price-change 0.01`,
`--min-limit-change 0.05`. The tool itself makes no
network requests.
