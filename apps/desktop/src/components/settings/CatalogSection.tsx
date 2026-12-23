import { useMutation, useQueryClient } from "@tanstack/react-query";
import { RefreshCw } from "lucide-react";
import { api } from "@/lib/api";
import { qk, useCatalog } from "@/lib/queries";
import type { CatalogStatus } from "@/lib/types";
import { fmtRelative } from "@/lib/format";
import { cn } from "@/lib/utils";
import { Badge, Button, Card, ErrorState, Skeleton, Switch } from "@/components/ui/primitives";
import { useToast } from "@/components/ui/overlay";

/** Version (unix seconds) → "2026-12-23". */
function versionDate(v: number): string {
  return v > 0 ? new Date(v * 1000).toISOString().slice(0, 10) : "unknown";
}

function when(ms: number | null): string {
  return ms ? fmtRelative(ms) : "never";
}

/** Settings card for the free, signed model & price catalog (ADR-013). */
export function CatalogSection() {
  const catalog = useCatalog();
  const qc = useQueryClient();
  const toast = useToast();
  const set = (s: CatalogStatus) => qc.setQueryData(qk.catalog, s);

  const refresh = useMutation({
    mutationFn: api.refreshCatalog,
    onSuccess: (s) => {
      set(s);
      void qc.invalidateQueries({ queryKey: qk.providers });
      void qc.invalidateQueries({ queryKey: qk.models });
      toast({
        tone: "success",
        title: s.source === "remote" ? `Catalog ${versionDate(s.version)} is in use` : "Catalog checked",
        description: s.source === "remote" ? `${s.providers_updated} providers updated, ${s.providers_added} added.` : "This build’s data is the newest.",
      });
    },
    onError: (e) => {
      void catalog.refetch();
      toast({ tone: "error", title: "Couldn’t update the catalog", description: e instanceof Error ? e.message : String(e) });
    },
  });
  const auto = useMutation({
    mutationFn: api.setCatalogAutoUpdate,
    onSuccess: set,
    onError: (e) => toast({ tone: "error", title: "Couldn’t save", description: e instanceof Error ? e.message : String(e) }),
  });

  const s = catalog.data;
  return (
    <Card>
      <div className="flex items-start justify-between gap-4 border-b border-line px-5 py-3.5">
        <div>
          <h2 className="flex items-center gap-2 text-[13.5px] font-semibold">
            Model catalog
            {s && (s.source === "remote" ? <Badge tone="good">Signed update</Badge> : <Badge tone="outline">Built-in</Badge>)}
          </h2>
          <p className="mt-0.5 text-[12.5px] text-faint">
            Models, prices, context windows and free tiers. Free daily updates, signed and verified; no telemetry.
          </p>
        </div>
        <Button
          size="sm"
          variant="outline"
          loading={refresh.isPending}
          disabled={!s?.key_configured}
          title={s && !s.key_configured ? "Signed updates are not enabled in this build yet" : undefined}
          onClick={() => refresh.mutate()}
        >
          {!refresh.isPending && <RefreshCw aria-hidden />}
          Check now
        </Button>
      </div>

      {catalog.isLoading ? (
        <Skeleton className="m-5 h-20" />
      ) : catalog.isError ? (
        <ErrorState error={catalog.error} onRetry={() => catalog.refetch()} className="m-5" />
      ) : (
        s && (
          <>
            <dl className="grid grid-cols-2 gap-x-6 gap-y-3 border-b border-line/70 px-5 py-4 text-[12.5px] md:grid-cols-4">
              <Item k="Version" v={versionDate(s.version)} title={String(s.version)} />
              <Item k="Source" v={s.source === "remote" ? "Signed catalog" : "This build"} />
              <Item k="Last check" v={when(s.last_checked_ms)} />
              <Item
                k="Signature"
                v={s.signature_ok === null ? "–" : s.signature_ok ? "Valid" : "Rejected"}
                className={cn(s.signature_ok === false && "text-bad")}
              />
            </dl>
            {s.source === "remote" && (
              <p className="border-b border-line/70 px-5 py-3 text-[12px] text-faint">
                {s.providers_updated} providers updated and {s.providers_added} added by the catalog. Your own provider files and
                account settings always win.
              </p>
            )}
            {s.last_error && (
              <p role="status" className="border-b border-line/70 px-5 py-3 text-[12px] text-warn">
                Last check failed: {s.last_error}. The current catalog stays in use.
              </p>
            )}
            {s.key_configured ? (
              <div className="flex items-center justify-between gap-6 px-5 py-3.5">
                <div className="min-w-0">
                  <p className="text-[13px] font-medium">Check daily</p>
                  <p className="mt-0.5 text-[12px] text-faint">
                    {s.auto_update_locked
                      ? "Set by NINEAIHUB_CATALOG_AUTO_UPDATE in the environment."
                      : "One anonymous request a day to GitHub; only a signed, newer catalog is applied."}
                  </p>
                </div>
                <Switch
                  label="Check for catalog updates daily"
                  checked={s.auto_update}
                  disabled={s.auto_update_locked || auto.isPending}
                  onChange={(v) => auto.mutate(v)}
                />
              </div>
            ) : (
              <p className="px-5 py-3.5 text-[12px] text-faint">Signed updates arrive in a later release; this build uses its built-in data.</p>
            )}
          </>
        )
      )}
    </Card>
  );
}

function Item({ k, v, title, className }: { k: string; v: string; title?: string; className?: string }) {
  return (
    <div className="min-w-0">
      <dt className="text-faint">{k}</dt>
      <dd className={cn("mt-0.5 truncate text-fg", className)} title={title}>
        {v}
      </dd>
    </div>
  );
}
