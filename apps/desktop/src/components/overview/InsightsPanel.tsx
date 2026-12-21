import type { ReactNode } from "react";
import { Gauge, PiggyBank, Server, ShieldCheck, Sparkles, TerminalSquare, Zap } from "lucide-react";
import type { Insights, Stats } from "@/lib/types";
import { fmtCompact, fmtMs, fmtUsd } from "@/lib/format";
import { cn } from "@/lib/utils";
import { ProviderLogo } from "@/components/common";
import { Skeleton } from "@/components/ui/primitives";
import { pctText, ShareBar, ToolLogo, toolName, useProviderNames } from "./shared";

/** Highlights for the selected range: speed, usage, savings, reliability. */
export function InsightsPanel({ insights, stats, loading }: { insights?: Insights; stats?: Stats; loading?: boolean }) {
  const names = useProviderNames();
  if (loading)
    return (
      <div className="space-y-3 p-4">
        {[0, 1, 2, 3, 4].map((i) => (
          <Skeleton key={i} className="h-12" />
        ))}
      </div>
    );
  const i = insights;
  const s = stats;
  const nothing = !s?.requests;
  if (nothing)
    return (
      <p className="px-5 py-10 text-center text-[12.5px] text-faint">
        Insights appear once requests flow through the hub in this range.
      </p>
    );
  const cachedShare = s && s.input_tokens ? (s.cached_tokens ?? 0) / (s.input_tokens + (s.cached_tokens ?? 0)) : 0;
  return (
    <ul className="divide-y divide-line/70">
      {i?.fastest_provider && (
        <Row
          icon={<Zap />}
          color="var(--c-warn)"
          label="Fastest provider"
          logo={<ProviderLogo id={i.fastest_provider.key} size={18} />}
          value={names(i.fastest_provider.key)}
          meta={`${fmtMs(i.fastest_provider.p50_ms ?? 0)} p50`}
        />
      )}
      {i?.most_used_provider && (
        <Row
          icon={<Server />}
          color="var(--c-accent)"
          label="Most used provider"
          logo={<ProviderLogo id={i.most_used_provider.key} size={18} />}
          value={names(i.most_used_provider.key)}
          meta={pctText(i.most_used_provider.share, 0)}
          bar={i.most_used_provider.share}
        />
      )}
      {i?.most_used_model && (
        <Row
          icon={<Sparkles />}
          color="var(--c-series-1)"
          label="Most used model"
          logo={<ProviderLogo id={i.most_used_model.provider ?? ""} size={18} />}
          value={<span className="font-mono text-[12px]">{i.most_used_model.key.replace(/^.*\//, "")}</span>}
          meta={`${fmtCompact(i.most_used_model.requests)} req`}
        />
      )}
      {i?.most_used_client && (
        <Row
          icon={<TerminalSquare />}
          color="var(--c-series-1)"
          label="Top tool"
          logo={<ToolLogo id={i.most_used_client.key} size={18} />}
          value={toolName(i.most_used_client.key)}
          meta={pctText(i.most_used_client.share, 0)}
          bar={i.most_used_client.share}
        />
      )}
      {i?.biggest_saver && (
        <Row
          icon={<PiggyBank />}
          color="var(--c-good)"
          label="Biggest saver"
          logo={<ToolLogo id={i.biggest_saver.key} size={18} />}
          value={toolName(i.biggest_saver.key)}
          meta={<span className="text-good">{fmtUsd(i.biggest_saver.saved_usd)}</span>}
        />
      )}
      <Row
        icon={<Gauge />}
        color="var(--c-series-2)"
        label="Prompt cache"
        value={`${pctText(cachedShare, 0)} of input`}
        meta={`${fmtCompact(s?.cached_tokens ?? 0)} tok`}
        bar={cachedShare}
        barColor="var(--c-series-2)"
      />
      <Row
        icon={<ShieldCheck />}
        color={(s?.error_rate ?? 0) > 0.05 ? "var(--c-bad)" : "var(--c-good)"}
        label="Reliability"
        value={`${pctText(1 - (s?.error_rate ?? 0))} success`}
        meta={`${pctText(s?.fallback_rate ?? 0)} fell back`}
      />
    </ul>
  );
}

function Row({
  icon,
  color,
  label,
  logo,
  value,
  meta,
  bar,
  barColor,
}: {
  icon: ReactNode;
  color: string;
  label: string;
  logo?: ReactNode;
  value: ReactNode;
  meta?: ReactNode;
  bar?: number;
  barColor?: string;
}) {
  return (
    <li className="flex items-center gap-3 px-4 py-2.5">
      <span
        className="grid size-7 shrink-0 place-items-center rounded-lg [&_svg]:size-3.5"
        style={{ background: `color-mix(in oklab, ${color} 14%, transparent)`, color }}
        aria-hidden
      >
        {icon}
      </span>
      <div className="min-w-0 flex-1">
        <p className="text-[11px] text-faint">{label}</p>
        <div className="mt-0.5 flex items-center gap-1.5">
          {logo}
          <span className="truncate text-[12.5px] font-medium text-fg">{value}</span>
          {meta && <span className={cn("ml-auto shrink-0 pl-2 text-[11.5px] text-muted tabular")}>{meta}</span>}
        </div>
        {bar !== undefined && <ShareBar value={bar} color={barColor ?? color} className="mt-1.5" />}
      </div>
    </li>
  );
}
