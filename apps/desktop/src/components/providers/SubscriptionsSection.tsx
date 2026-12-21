// "Subscriptions (experimental)": CLI bridges that run the user's own, official vendor CLI
// (Claude Code, Codex, Gemini CLI) as a subprocess. See docs/cli-bridge.md and ADR-009.
import type { ReactNode } from "react";
import { AlertTriangle, ArrowUpRight, CircleCheck, CircleX, FlaskConical, ShieldCheck, Terminal } from "lucide-react";
import { useBridgeMutations, useBridges, useBridgeTest } from "@/lib/queries";
import type { BridgeView } from "@/lib/types";
import { CLI_ICONS } from "@/lib/providerIcons";
import { fmtMs } from "@/lib/format";
import { cn } from "@/lib/utils";
import { Badge, Button, ErrorState, Skeleton, Switch } from "@/components/ui/primitives";

const ICON: Record<string, string> = {
  claude: CLI_ICONS.claudeCode,
  codex: CLI_ICONS.codex,
  gemini: CLI_ICONS.geminiCli,
};

export const TERMS_NOTE =
  "This runs your official CLI. You are responsible for following your vendor’s terms; it is meant for personal, interactive-rate use.";

export function SubscriptionsSection({ docsUrl }: { docsUrl: string }) {
  const { data, isLoading, isError, error, refetch } = useBridges();

  return (
    <div className="space-y-3">
      <div className="flex items-start gap-2.5 rounded-lg border border-warn/30 bg-warn/8 px-3.5 py-2.5 text-[12.5px] leading-relaxed">
        <AlertTriangle className="mt-0.5 size-4 shrink-0 text-warn" aria-hidden />
        <p className="text-fg">
          <span className="font-medium">Experimental, off by default.</span> {TERMS_NOTE} 9AIHub never reads, copies or
          proxies the CLI’s login tokens. It only starts the CLI with its own tools off, in an empty folder. Requests
          from the public host or hub-issued keys never reach a bridge.{" "}
          <a href={docsUrl} target="_blank" rel="noreferrer" className="inline-flex items-center gap-0.5 text-accent hover:underline">
            How it works <ArrowUpRight className="size-3" />
          </a>
        </p>
      </div>

      {isLoading ? (
        <div className="grid gap-3 lg:grid-cols-3">
          {[0, 1, 2].map((i) => (
            <Skeleton key={i} className="h-[188px] rounded-xl" />
          ))}
        </div>
      ) : isError ? (
        <ErrorState error={error} onRetry={() => refetch()} />
      ) : !data?.length ? (
        <p className="text-[12.5px] text-muted">No subscription bridges are available in this hub.</p>
      ) : (
        <div className="grid gap-3 lg:grid-cols-3">
          {data.map((b) => (
            <BridgeCard key={b.id} bridge={b} />
          ))}
        </div>
      )}
    </div>
  );
}

function BridgeCard({ bridge: b }: { bridge: BridgeView }) {
  const { patch } = useBridgeMutations();
  const test = useBridgeTest(b.id);
  const found = !!b.detected.path;
  const cooling = b.health?.state === "cooldown";
  const result = test.data;

  return (
    <article
      aria-label={`${b.cli_name} bridge`}
      className={cn(
        "flex flex-col rounded-xl border bg-surface p-4 transition-colors",
        b.enabled ? "border-accent/40" : "border-line",
      )}
    >
      <header className="flex items-start gap-3">
        <span
          className="grid size-9 shrink-0 place-items-center rounded-[10px] border border-line bg-elevated [&>svg]:size-5"
          dangerouslySetInnerHTML={{ __html: ICON[b.vendor] ?? "" }}
          aria-hidden
        />
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-2">
            <h3 className="truncate text-[13.5px] font-semibold">{b.cli_name}</h3>
            <Badge tone="outline">$0 · subscription</Badge>
          </div>
          <p className="mt-0.5 font-mono text-[11.5px] text-faint">{b.id}</p>
        </div>
        <Switch
          checked={b.enabled}
          label={`${b.enabled ? "Disable" : "Enable"} ${b.cli_name} bridge`}
          disabled={patch.isPending}
          onChange={(v) => patch.mutate({ id: b.id, enabled: v })}
        />
      </header>

      <dl className="mt-3.5 space-y-1.5 text-[12px]">
        <Row label="CLI">
          {found ? (
            <span className="flex min-w-0 items-center gap-1.5">
              <CircleCheck className="size-3.5 shrink-0 text-good" aria-hidden />
              <span className="truncate" title={b.detected.path ?? undefined}>
                {b.detected.version ?? "found"}
              </span>
            </span>
          ) : (
            <span className="flex min-w-0 items-center gap-1.5 text-muted">
              <CircleX className="size-3.5 shrink-0 text-bad" aria-hidden />
              <span className="truncate" title={b.detected.error ?? undefined}>
                Not found: install <span className="font-mono">{b.command}</span>
              </span>
            </span>
          )}
        </Row>
        <Row label="Sign in">
          <span className="text-muted">
            run <code className="rounded bg-surface-2 px-1 font-mono text-[11px] text-fg">{b.login}</code> in a terminal
          </span>
        </Row>
        <Row label="Status">
          {!b.enabled ? (
            <span className="text-faint">Off</span>
          ) : cooling ? (
            <span className="truncate text-warn" title={b.health?.last_error}>
              Cooling down{b.health?.last_error ? `: ${b.health.last_error}` : ""}
            </span>
          ) : (
            <span className="text-muted">
              On · {b.running}/{b.max_concurrency} running · {b.timeout_secs}s timeout
            </span>
          )}
        </Row>
        <Row label="Tools">
          <span className="text-muted">
            {b.tools === "skip" ? "Requests with tools skip this bridge" : "Client tools are dropped"}
          </span>
        </Row>
      </dl>

      <div className="mt-auto pt-3.5">
        {result && (
          <p
            role="status"
            className={cn(
              "mb-2.5 rounded-md px-2.5 py-1.5 text-[11.5px] leading-snug",
              result.ok ? "bg-good/10 text-good" : "bg-bad/10 text-bad",
            )}
          >
            {result.ok
              ? `OK in ${fmtMs(result.latency_ms)}${result.reply ? `: “${result.reply}”` : ""}`
              : (result.error ?? "Test failed")}
          </p>
        )}
        <div className="flex items-center gap-2">
          <Button size="sm" variant="outline" loading={test.isPending} onClick={() => test.mutate(undefined)} disabled={!found}>
            <FlaskConical className="size-3.5" /> Test
          </Button>
          {b.terms_url && (
            <a
              href={b.terms_url}
              target="_blank"
              rel="noreferrer"
              className="ml-auto inline-flex items-center gap-1 text-[11.5px] text-muted hover:text-fg"
            >
              Vendor terms <ArrowUpRight className="size-3" />
            </a>
          )}
        </div>
      </div>
    </article>
  );
}

function Row({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex items-center gap-3">
      <dt className="w-16 shrink-0 text-faint">{label}</dt>
      <dd className="flex min-w-0 flex-1 items-center">{children}</dd>
    </div>
  );
}

/** Header chips for the section. */
export function SubscriptionsBadges() {
  return (
    <span className="inline-flex items-center gap-1.5">
      <Badge tone="warn">
        <Terminal className="size-3" /> Experimental
      </Badge>
      <Badge tone="neutral">
        <ShieldCheck className="size-3" /> Local only
      </Badge>
    </span>
  );
}
