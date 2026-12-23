// Runaway Guard + Secret Shield panel (ADR-015). Owner only: shows warned and
// blocked agent sessions (hashed ids, never prompts), what blocking saved, and
// how many secrets were masked by type (never values).
import { Play, ShieldAlert, ShieldCheck } from "lucide-react";
import { useGuard, useNow, useResumeGuard } from "@/lib/queries";
import type { GuardSession } from "@/lib/types";
import { clientLabel, fmtCompact, fmtInt, fmtRelative, fmtUsd } from "@/lib/format";
import { Badge, Button, Card, CardHeader, ErrorState, Skeleton } from "@/components/ui/primitives";
import { cn } from "@/lib/utils";

const TYPE_LABELS: Record<string, string> = {
  openai_key: "OpenAI key",
  anthropic_key: "Anthropic key",
  api_key: "API key",
  hub_key: "9AIHub key",
  google_api_key: "Google API key",
  aws_access_key_id: "AWS key id",
  aws_secret_key: "AWS secret",
  github_token: "GitHub token",
  slack_token: "Slack token",
  stripe_key: "Stripe key",
  private_key: "Private key",
  jwt: "JWT",
  env_secret: ".env secret",
  stored_secret: "Stored provider key",
};

function left(ms: number | null, now: number): string {
  if (!ms) return "";
  const s = Math.max(0, Math.ceil((ms - now) / 1000));
  const m = Math.floor(s / 60);
  return m > 0 ? `${m}m ${s % 60}s left` : `${s}s left`;
}

function SessionRow({ s, now }: { s: GuardSession; now: number }) {
  const resume = useResumeGuard();
  const blocked = s.state === "blocked";
  return (
    <li className="flex items-start gap-3 rounded-lg px-3 py-2.5 hover:bg-surface-2/60">
      <span
        className={cn("mt-1.5 size-2 shrink-0 rounded-full", blocked ? "bg-bad" : "bg-warn")}
        aria-hidden
      />
      <div className="min-w-0 flex-1">
        <div className="flex flex-wrap items-center gap-1.5 text-[12.5px]">
          <Badge tone={blocked ? "bad" : "warn"}>{blocked ? "Blocked" : "Warned"}</Badge>
          <span className="font-mono text-[11.5px] text-faint">{s.id}</span>
          <span className="text-muted">
            {s.key_name ?? "owner"}
            {s.client ? ` · ${clientLabel(s.client)}` : ""} · <span className="font-mono">{s.model}</span>
          </span>
        </div>
        <p className="mt-1 text-[12.5px] text-fg">{s.reason}</p>
        <p className="mt-0.5 text-[11.5px] text-faint">
          {fmtInt(s.requests)} requests · {fmtCompact(s.tokens)} tok · {fmtUsd(s.cost_usd)} · seen{" "}
          {fmtRelative(s.last_seen_ms, now)}
          {blocked && ` · ${left(s.blocked_until_ms, now)} · ${fmtInt(s.blocked_requests)} blocked`}
        </p>
      </div>
      <Button
        size="sm"
        variant="ghost"
        disabled={resume.isPending}
        onClick={() => resume.mutate(s.id)}
        aria-label={`Resume session ${s.id}`}
      >
        <Play /> Resume
      </Button>
    </li>
  );
}

export function GuardPanel({ className }: { className?: string }) {
  const q = useGuard();
  const now = useNow(1000);
  const d = q.data;
  const types = Object.entries(d?.shield.stats.by_type ?? {}).sort((a, b) => b[1] - a[1]);
  return (
    <Card className={cn("flex flex-col", className)}>
      <CardHeader
        title={
          <span className="flex items-center gap-2">
            <ShieldAlert className="size-4 text-warn" /> Guard
          </span>
        }
        description="Runaway Guard stops looping agent sessions; Secret Shield masks keys before they leave this machine."
        actions={
          d && (
            <Badge tone={d.config.mode === "off" ? "outline" : "accent"}>
              guard {d.config.mode} · shield {d.shield.config.mode.replace("_", "+")}
            </Badge>
          )
        }
      />
      {q.isLoading ? (
        <div className="space-y-2 p-5">
          <Skeleton className="h-10" />
          <Skeleton className="h-10" />
        </div>
      ) : q.isError ? (
        <ErrorState error={q.error} onRetry={() => q.refetch()} className="m-4" />
      ) : d ? (
        <>
          <dl className="grid grid-cols-2 gap-3 px-5 pt-3 text-[12px] sm:grid-cols-4">
            <Stat label="Warnings" value={fmtInt(d.totals.warnings)} />
            <Stat label="Blocks" value={fmtInt(d.totals.blocks)} tone={d.totals.blocks ? "bad" : undefined} />
            <Stat
              label="Saved (est.)"
              value={`${fmtCompact(d.totals.saved_tokens)} tok`}
              sub={fmtUsd(d.totals.saved_usd)}
              tone={d.totals.saved_tokens ? "good" : undefined}
            />
            <Stat
              label="Secrets masked"
              value={fmtInt(d.shield.stats.secrets_masked)}
              sub={`${fmtInt(d.shield.stats.restored)} restored`}
            />
          </dl>
          <div className="flex-1 px-2 pt-2 pb-2">
            {d.sessions.length === 0 ? (
              <p className="flex items-center gap-2 px-3 py-3 text-[12.5px] text-faint">
                <ShieldCheck className="size-4 text-good" /> No looping sessions right now.
              </p>
            ) : (
              <ul>
                {d.sessions.map((s) => (
                  <SessionRow key={s.id} s={s} now={now} />
                ))}
              </ul>
            )}
          </div>
          {types.length > 0 && (
            <div className="flex flex-wrap gap-1.5 border-t border-line px-5 py-3" aria-label="Masked secrets by type">
              {types.map(([t, n]) => (
                <Badge key={t} tone="outline">
                  {TYPE_LABELS[t] ?? t} <span className="text-fg">{fmtInt(n)}</span>
                </Badge>
              ))}
            </div>
          )}
        </>
      ) : null}
    </Card>
  );
}

function Stat({ label, value, sub, tone }: { label: string; value: string; sub?: string; tone?: "good" | "bad" }) {
  return (
    <div>
      <dt className="text-faint">{label}</dt>
      <dd className={cn("mt-0.5 text-[15px] font-medium tabular-nums text-fg", tone === "good" && "text-good", tone === "bad" && "text-bad")}>
        {value}
      </dd>
      {sub && <dd className="text-[11.5px] text-faint">{sub}</dd>}
    </div>
  );
}
