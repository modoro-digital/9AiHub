import { cn } from "@/lib/utils";
import { STATUS_LABEL, type ClientStatus } from "./status";

const STYLE: Record<ClientStatus, { pill: string; dot: string }> = {
  connected: { pill: "bg-good/12 text-good", dot: "bg-good" },
  detected: { pill: "bg-accent-soft text-accent", dot: "bg-accent" },
  manual: { pill: "bg-surface-2 text-muted ring-1 ring-line ring-inset", dot: "bg-warn" },
  missing: { pill: "text-faint ring-1 ring-line ring-inset", dot: "bg-faint/50" },
};

export function StatusPill({ status, className }: { status: ClientStatus; className?: string }) {
  const s = STYLE[status];
  return (
    <span
      className={cn(
        "inline-flex h-5 shrink-0 items-center gap-1.5 rounded-full px-2 text-[11px] font-medium whitespace-nowrap",
        s.pill,
        className,
      )}
    >
      <span className={cn("size-1.5 rounded-full", s.dot)} aria-hidden />
      {STATUS_LABEL[status]}
    </span>
  );
}
