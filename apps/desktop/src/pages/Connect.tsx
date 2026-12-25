import { useMemo, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { Cable, Eye, EyeOff, Search, SearchX } from "lucide-react";
import { getConnection } from "@/lib/connection";
import { useClients, useStatus } from "@/lib/queries";
import { maskKey } from "@/lib/format";
import { cn } from "@/lib/utils";
import { Button, Card, CopyButton, EmptyState, ErrorState, PageHeader, Skeleton, StatusDot } from "@/components/ui/primitives";
import { ClientCard } from "@/components/connect/ClientCard";
import { ClientDetail } from "@/components/connect/ClientDetail";
import { openClient, useOpenClient } from "@/components/connect/nav";
import { matchesFilter, matchesQuery, sortClients, type Filter } from "@/components/connect/status";

export function ConnectPage() {
  const open = useOpenClient();
  if (open) return <ClientDetail id={open} onBack={() => openClient(null)} />;
  return <ClientGrid />;
}

function ClientGrid() {
  const clients = useClients();
  const [filter, setFilter] = useState<Filter>("all");
  const [query, setQuery] = useState("");
  const list = useMemo(() => sortClients(clients.data ?? []), [clients.data]);
  const counts = useMemo(
    () => ({
      all: list.length,
      detected: list.filter((c) => matchesFilter(c, "detected")).length,
      connected: list.filter((c) => c.connected).length,
    }),
    [list],
  );
  const shown = list.filter((c) => matchesFilter(c, filter) && matchesQuery(c, query));

  return (
    <>
      <PageHeader
        title="Connect tools"
        description="Point your coding tools at 9AIHub. One-click setup backs up the original config and can be undone."
      />
      <HubStrip />

      <div className="mb-4 flex flex-wrap items-center justify-between gap-3">
        <div role="radiogroup" aria-label="Filter tools" className="flex items-center gap-1.5">
          {(["all", "detected", "connected"] as const).map((f) => (
            <button
              key={f}
              type="button"
              role="radio"
              aria-checked={filter === f}
              onClick={() => setFilter(f)}
              className={cn(
                "inline-flex h-7.5 items-center gap-1.5 rounded-full border px-3 text-[12.5px] font-medium transition-colors",
                filter === f
                  ? "border-transparent bg-fg text-bg"
                  : "border-line text-muted hover:border-line-strong hover:text-fg",
              )}
            >
              {f === "all" ? "All" : f === "detected" ? "Detected" : "Connected"}
              <span className={cn("tabular text-[11px]", filter === f ? "text-bg/60" : "text-faint")}>{counts[f]}</span>
            </button>
          ))}
        </div>
        <label className="relative block w-full max-w-[260px]">
          <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-faint" aria-hidden />
          <input
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Search tools"
            aria-label="Search tools"
            className="h-8 w-full rounded-lg border border-line bg-surface pr-3 pl-8 text-[12.5px] text-fg outline-none placeholder:text-faint focus:border-accent focus:ring-3 focus:ring-accent/20"
          />
        </label>
      </div>

      {clients.isLoading ? (
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 xl:grid-cols-3">
          {Array.from({ length: 6 }, (_, i) => (
            <Skeleton key={i} className="h-[150px] rounded-xl" />
          ))}
        </div>
      ) : clients.isError ? (
        <ErrorState error={clients.error} onRetry={() => clients.refetch()} />
      ) : list.length === 0 ? (
        <Card>
          <EmptyState icon={<Cable />} title="No supported tools found" />
        </Card>
      ) : shown.length === 0 ? (
        <Card>
          <EmptyState
            icon={<SearchX />}
            title={filter === "connected" && !query ? "Nothing connected yet" : "No tools match"}
            description={
              filter === "connected" && !query
                ? "Open a tool below and connect it in one click, or follow its setup steps."
                : "Try another filter or search term."
            }
            action={
              <Button
                size="sm"
                variant="outline"
                onClick={() => {
                  setFilter("all");
                  setQuery("");
                }}
              >
                Show all tools
              </Button>
            }
          />
        </Card>
      ) : (
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2 xl:grid-cols-3">
          {shown.map((c) => (
            <ClientCard key={c.id} client={c} onOpen={() => openClient(c.id)} />
          ))}
        </div>
      )}

      <p className="mt-6 text-center text-[12px] text-faint">
        Using something else? Any tool that speaks OpenAI Chat Completions or Anthropic Messages works with the base URL
        and key above.
      </p>
    </>
  );
}

/** The three values every tool needs, always one click away. */
function HubStrip() {
  const status = useStatus();
  const conn = useQuery({ queryKey: ["connection"], queryFn: getConnection, staleTime: Infinity });
  const base = conn.data?.base_url;
  const online = status.isSuccess;
  return (
    <Card className="mb-6 overflow-hidden">
      <div className="grid grid-cols-1 divide-y divide-line md:grid-cols-[minmax(0,1fr)_minmax(0,1fr)_minmax(0,1.1fr)] md:divide-x md:divide-y-0">
        <EndpointField label="Anthropic base URL" hint="Claude Code, Droid, DeepSeek Harness" value={base} />
        <EndpointField label="OpenAI base URL" hint="OpenCode, Qwen Code, Cline, Continue, …" value={base ? `${base}/v1` : undefined} />
        <KeyField value={conn.data?.api_key || status.data?.api_key} />
      </div>
      <div className="flex flex-wrap items-center gap-x-2 gap-y-1 border-t border-line bg-surface-2/40 px-5 py-2 text-[12px] text-faint">
        <StatusDot state={online ? "ok" : "idle"} pulse={online} />
        <span className="text-muted">{online ? "Router running" : "Router offline"}</span>
        <span className="text-faint/50">·</span>
        default model
        <code className="rounded bg-surface-2 px-1.5 py-0.5 font-mono text-[11.5px] text-fg">
          hub/{status.data?.default_profile ?? "balanced"}
        </code>
        <span>or any</span>
        <code className="rounded bg-surface-2 px-1.5 py-0.5 font-mono text-[11.5px] text-fg">provider/model</code>
      </div>
    </Card>
  );
}

function EndpointField({ label, hint, value }: { label: string; hint: string; value?: string }) {
  return (
    <div className="min-w-0 px-5 py-3.5">
      <p className="text-[11.5px] text-faint">{label}</p>
      <div className="mt-1 flex items-center gap-2">
        {value ? (
          <code className="min-w-0 flex-1 truncate font-mono text-[13px] text-fg">{value}</code>
        ) : (
          <Skeleton className="h-5 flex-1" />
        )}
        {value && <CopyButton value={value} label={`Copy ${label}`} />}
      </div>
      <p className="mt-0.5 truncate text-[11.5px] text-faint">{hint}</p>
    </div>
  );
}

function KeyField({ value }: { value?: string }) {
  const [show, setShow] = useState(false);
  return (
    <div className="min-w-0 px-5 py-3.5">
      <p className="text-[11.5px] text-faint">API key for your tools</p>
      <div className="mt-1 flex items-center gap-1">
        {value ? (
          <code className="min-w-0 flex-1 truncate font-mono text-[13px] text-fg" aria-label={show ? "API key" : "API key (hidden)"}>
            {show ? value : maskKey(value)}
          </code>
        ) : (
          <Skeleton className="h-5 flex-1" />
        )}
        {value && (
          <>
            <Button size="icon-sm" variant="ghost" onClick={() => setShow((s) => !s)} aria-label={show ? "Hide API key" : "Reveal API key"} title={show ? "Hide" : "Reveal"}>
              {show ? <EyeOff /> : <Eye />}
            </Button>
            <CopyButton value={value} label="Copy API key" />
          </>
        )}
      </div>
      <p className="mt-0.5 truncate text-[11.5px] text-faint">Only valid on /v1. The dashboard uses a separate admin token.</p>
    </div>
  );
}
