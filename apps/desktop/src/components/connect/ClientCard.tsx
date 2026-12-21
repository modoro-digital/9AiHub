import { ArrowRight, ClipboardList, Layers, Wand2 } from "lucide-react";
import type { ClientInfo } from "@/lib/types";
import { cn } from "@/lib/utils";
import { ClientLogo } from "./ClientLogo";
import { StatusPill } from "./StatusPill";
import { clientStatus } from "./status";

export function ClientCard({ client: c, onOpen }: { client: ClientInfo; onOpen: () => void }) {
  const status = clientStatus(c);
  const auto = c.mode === "auto";
  return (
    <button
      type="button"
      onClick={onOpen}
      aria-label={`${c.name}: ${status === "missing" ? "not installed" : status}. Open setup`}
      className={cn(
        "group relative flex h-full flex-col rounded-xl border bg-surface p-4 text-left transition-[border-color,background-color,transform] duration-150",
        "hover:-translate-y-px hover:border-line-strong hover:bg-surface-2/40 focus-visible:border-accent",
        status === "connected" ? "border-good/25" : "border-line",
        status === "missing" && "bg-surface/60",
      )}
    >
      {status === "connected" && (
        <span
          aria-hidden
          className="pointer-events-none absolute inset-x-6 top-0 h-px bg-gradient-to-r from-transparent via-good/70 to-transparent"
        />
      )}
      <div className="flex items-start gap-3">
        <ClientLogo id={c.id} name={c.name} size={40} className={cn(status === "missing" && "opacity-70 grayscale-[35%]")} />
        <div className="min-w-0 flex-1 pt-0.5">
          <div className="flex items-center justify-between gap-2">
            <h3 className="truncate text-[14px] font-semibold tracking-[-0.005em] text-fg">{c.name}</h3>
            <StatusPill status={status} />
          </div>
          <p className="mt-1 flex items-center gap-1.5 text-[11.5px] text-faint">
            {auto ? <Wand2 className="size-3" aria-hidden /> : <ClipboardList className="size-3" aria-hidden />}
            {auto ? "One-click setup" : "Copy-paste setup"}
            {c.mappable && (
              <>
                <span className="text-faint/50">·</span>
                <Layers className="size-3" aria-hidden /> Model mapping
              </>
            )}
          </p>
        </div>
      </div>
      <p className="mt-3 line-clamp-2 min-h-[2.6em] text-[12.5px] leading-[1.3] text-muted">{c.description || c.config_path}</p>
      <div className="mt-auto flex items-center justify-between pt-3.5 text-[11.5px]">
        <span className="truncate font-mono text-[11px] text-faint">{c.config_path ?? "Configured in the app"}</span>
        <span className="flex shrink-0 items-center gap-1 pl-2 font-medium text-muted transition-colors group-hover:text-fg">
          {status === "connected" ? "Manage" : "Set up"}
          <ArrowRight className="size-3.5 transition-transform group-hover:translate-x-0.5" aria-hidden />
        </span>
      </div>
    </button>
  );
}
