import { useEffect, useId, useMemo, useState, type ReactNode } from "react";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { ArrowRight, Monitor, Moon, Plus, Sun, X } from "lucide-react";
import { api } from "@/lib/api";
import { qk, useModels, useServerMode, useSettings, useStatus } from "@/lib/queries";
import type { Settings } from "@/lib/types";
import { fmtInt, fmtUptime } from "@/lib/format";
import { useTheme, type ThemePref } from "@/lib/theme";
import { cn } from "@/lib/utils";
import { Badge, Button, Card, ErrorState, Input, PageHeader, Skeleton, Switch } from "@/components/ui/primitives";
import { useToast } from "@/components/ui/overlay";
import { ShareSection } from "@/components/settings/ShareSection";
import { PublicAccessSection } from "@/components/settings/PublicAccessSection";
import { CatalogSection } from "@/components/settings/CatalogSection";
import { DecisionSection } from "@/components/settings/DecisionSection";

export function SettingsPage() {
  const settings = useSettings();
  const status = useStatus();
  const serverMode = useServerMode();
  const qc = useQueryClient();
  const toast = useToast();
  const [draft, setDraft] = useState<Settings | null>(null);

  useEffect(() => {
    if (settings.data && !draft) setDraft(structuredClone(settings.data));
  }, [settings.data, draft]);

  const dirty = useMemo(() => !!draft && JSON.stringify(draft) !== JSON.stringify(settings.data), [draft, settings.data]);

  const save = useMutation({
    mutationFn: (s: Settings) => api.saveSettings(s),
    onSuccess: (s) => {
      qc.setQueryData(qk.settings, s);
      setDraft(structuredClone(s));
      void qc.invalidateQueries({ queryKey: qk.status });
      toast({ tone: "success", title: "Settings saved" });
    },
    onError: (e) => toast({ tone: "error", title: "Couldn’t save settings", description: e instanceof Error ? e.message : String(e) }),
  });

  const invalid =
    !!draft &&
    (draft.squeeze.min_chars < 0 ||
      draft.squeeze.max_chars < draft.squeeze.min_chars ||
      draft.retention_days < 1 ||
      Object.keys(draft.model_map).some((k) => !k.trim()));

  return (
    <>
      <PageHeader
        title="Settings"
        description="Router behaviour, data retention, public access and appearance."
        actions={
          <>
            {dirty && (
              <Button variant="ghost" onClick={() => settings.data && setDraft(structuredClone(settings.data))}>
                Discard
              </Button>
            )}
            <Button variant="primary" disabled={!dirty || invalid} loading={save.isPending} onClick={() => draft && save.mutate(draft)}>
              Save changes
            </Button>
          </>
        }
      />

      <div className="max-w-[880px] space-y-4">
        {settings.isLoading || (!draft && !settings.isError) ? (
          <>
            <Skeleton className="h-48 rounded-xl" />
            <Skeleton className="h-32 rounded-xl" />
          </>
        ) : settings.isError ? (
          <ErrorState error={settings.error} onRetry={() => settings.refetch()} />
        ) : (
          draft && (
            <>
              <SqueezeSection draft={draft} setDraft={setDraft} />
              <ModelMapSection draft={draft} setDraft={setDraft} />
              <Section title="Data" description="Request logs are metadata only (no prompts or responses).">
                <Row label="Retention" htmlFor="ret" description="Older request logs are deleted automatically.">
                  <div className="flex items-center gap-2">
                    <Input
                      id="ret"
                      type="number"
                      min={1}
                      max={3650}
                      value={draft.retention_days}
                      onChange={(e) => setDraft({ ...draft, retention_days: Math.max(0, Math.floor(Number(e.target.value) || 0)) })}
                      className="h-8 w-[88px] text-right tabular"
                      aria-invalid={draft.retention_days < 1}
                    />
                    <span className="text-[12.5px] text-faint">days</span>
                  </div>
                </Row>
              </Section>
            </>
          )
        )}

        {/* Server mode: the reverse proxy is the public entrance; no tunnels or viewer links. */}
        {!serverMode && <PublicAccessSection />}

        {!serverMode && <ShareSection />}

        <DecisionSection />

        <CatalogSection />

        <AppearanceSection />

        <Section title="About">
          <dl className="grid grid-cols-2 gap-x-6 gap-y-3 px-5 py-4 text-[12.5px] md:grid-cols-4">
            <Info k="Version" v={status.data ? `v${status.data.version}` : "–"} />
            <Info k="Endpoint" v={status.data?.base_url ?? "–"} mono />
            <Info k="Uptime" v={status.data ? fmtUptime(status.data.uptime_s) : "–"} />
            <Info k="Secrets" v={status.data?.secrets_backend ?? "–"} />
          </dl>
        </Section>
      </div>
    </>
  );
}

function Section({ title, description, children, actions }: { title: string; description?: ReactNode; children: ReactNode; actions?: ReactNode }) {
  return (
    <Card>
      <div className="flex items-start justify-between gap-4 border-b border-line px-5 py-3.5">
        <div>
          <h2 className="text-[13.5px] font-semibold">{title}</h2>
          {description && <p className="mt-0.5 text-[12.5px] text-faint">{description}</p>}
        </div>
        {actions}
      </div>
      {children}
    </Card>
  );
}

function Row({ label, description, children, htmlFor }: { label: string; description?: ReactNode; children: ReactNode; htmlFor?: string }) {
  return (
    <div className="flex items-center justify-between gap-6 border-b border-line/70 px-5 py-3.5 last:border-0">
      <div className="min-w-0">
        <label htmlFor={htmlFor} className="text-[13px] font-medium text-fg">
          {label}
        </label>
        {description && <p className="mt-0.5 text-[12px] text-faint">{description}</p>}
      </div>
      <div className="shrink-0">{children}</div>
    </div>
  );
}

function Info({ k, v, mono }: { k: string; v: string; mono?: boolean }) {
  return (
    <div className="min-w-0">
      <dt className="text-faint">{k}</dt>
      <dd className={cn("mt-0.5 truncate text-fg", mono && "font-mono text-[12px]")}>{v}</dd>
    </div>
  );
}

function SqueezeSection({ draft, setDraft }: { draft: Settings; setDraft: (s: Settings) => void }) {
  const sq = draft.squeeze;
  const set = (p: Partial<Settings["squeeze"]>) => setDraft({ ...draft, squeeze: { ...sq, ...p } });
  const [tool, setTool] = useState("");
  const addTool = () => {
    const t = tool.trim();
    if (t && !sq.exempt_tools.some((x) => x.toLowerCase() === t.toLowerCase())) set({ exempt_tools: [...sq.exempt_tools, t] });
    setTool("");
  };
  return (
    <Section
      title="Squeeze"
      description="Compresses noisy tool output (git, test runners, build logs) before it reaches the model. File reads are never modified."
      actions={<Switch checked={sq.enabled} onChange={(v) => set({ enabled: v })} label="Enable Squeeze" />}
    >
      <div className={cn(!sq.enabled && "pointer-events-none opacity-50")} aria-disabled={!sq.enabled}>
        <Row label="Minimum size" htmlFor="sq-min" description="Tool results shorter than this are left untouched.">
          <NumberWithUnit id="sq-min" value={sq.min_chars} onChange={(v) => set({ min_chars: v })} unit="chars" invalid={sq.min_chars < 0} />
        </Row>
        <Row
          label="Maximum size"
          htmlFor="sq-max"
          description={
            sq.max_chars < sq.min_chars ? (
              <span className="text-bad">Must be at least the minimum size.</span>
            ) : (
              `Hard cap per tool result after filtering; head and tail are kept (~${fmtInt(sq.max_chars / 4)} tokens).`
            )
          }
        >
          <NumberWithUnit id="sq-max" value={sq.max_chars} onChange={(v) => set({ max_chars: v })} unit="chars" step={1000} invalid={sq.max_chars < sq.min_chars} />
        </Row>
        <div className="px-5 py-3.5">
          <label htmlFor="sq-ex" className="text-[13px] font-medium">
            Exempt tools
          </label>
          <p className="mt-0.5 text-[12px] text-faint">
            Extra tool names to never compress. Built-in read tools (Read, read_file, view…) are always exempt.
          </p>
          <div className="mt-2.5 flex flex-wrap items-center gap-1.5">
            {sq.exempt_tools.map((t) => (
              <Badge key={t} tone="neutral" className="h-6 gap-1 pr-1 font-mono text-[11.5px]">
                {t}
                <button
                  onClick={() => set({ exempt_tools: sq.exempt_tools.filter((x) => x !== t) })}
                  aria-label={`Remove ${t}`}
                  className="grid size-4 place-items-center rounded text-faint hover:bg-line hover:text-fg"
                >
                  <X className="size-3" />
                </button>
              </Badge>
            ))}
            <div className="flex items-center gap-1">
              <Input
                id="sq-ex"
                value={tool}
                onChange={(e) => setTool(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") {
                    e.preventDefault();
                    addTool();
                  }
                }}
                placeholder="tool_name"
                className="h-7 w-[150px] font-mono text-[12px]"
              />
              <Button size="sm" variant="ghost" onClick={addTool} disabled={!tool.trim()}>
                <Plus /> Add
              </Button>
            </div>
          </div>
        </div>
      </div>
    </Section>
  );
}

function NumberWithUnit({
  id,
  value,
  onChange,
  unit,
  step = 50,
  invalid,
}: {
  id: string;
  value: number;
  onChange: (v: number) => void;
  unit: string;
  step?: number;
  invalid?: boolean;
}) {
  return (
    <div className="flex items-center gap-2">
      <Input
        id={id}
        type="number"
        min={0}
        step={step}
        value={value}
        onChange={(e) => onChange(Math.max(0, Math.floor(Number(e.target.value) || 0)))}
        className="h-8 w-[110px] text-right tabular"
        aria-invalid={invalid}
      />
      <span className="w-9 text-[12.5px] text-faint">{unit}</span>
    </div>
  );
}

function ModelMapSection({ draft, setDraft }: { draft: Settings; setDraft: (s: Settings) => void }) {
  const id = useId();
  const models = useModels();
  // Keep as ordered rows locally so editing a key doesn't reorder.
  const [rows, setRows] = useState<[string, string][]>(() => Object.entries(draft.model_map));
  useEffect(() => {
    const fromDraft = JSON.stringify(draft.model_map);
    const fromRows = JSON.stringify(Object.fromEntries(rows));
    if (fromDraft !== fromRows) setRows(Object.entries(draft.model_map));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [draft.model_map]);
  const commit = (next: [string, string][]) => {
    setRows(next);
    setDraft({ ...draft, model_map: Object.fromEntries(next) });
  };
  return (
    <Section
      title="Model map"
      description="Rewrite model names clients send. Handy when a tool hard-codes a model you don’t have a key for."
      actions={
        <Button size="sm" variant="outline" onClick={() => commit([...rows, ["", ""]])}>
          <Plus /> Add mapping
        </Button>
      }
    >
      <datalist id={`${id}-models`}>
        {(models.data ?? []).map((m) => (
          <option key={m.id} value={m.id} />
        ))}
      </datalist>
      {rows.length === 0 ? (
        <p className="px-5 py-6 text-center text-[12.5px] text-faint">No mappings. Requests use the model name as sent.</p>
      ) : (
        <ul className="divide-y divide-line/70">
          {rows.map(([from, to], i) => (
            <li key={i} className="flex items-center gap-3 px-5 py-2.5">
              <Input
                value={from}
                onChange={(e) => commit(rows.map((r, j) => (j === i ? [e.target.value, r[1]] : r)))}
                placeholder="model a client sends"
                aria-label="Requested model"
                aria-invalid={!from.trim()}
                className="h-8 flex-1 font-mono text-[12.5px]"
              />
              <ArrowRight className="size-4 shrink-0 text-faint" aria-hidden />
              <Input
                value={to}
                list={`${id}-models`}
                onChange={(e) => commit(rows.map((r, j) => (j === i ? [r[0], e.target.value] : r)))}
                placeholder="hub/balanced or provider/model"
                aria-label="Route to"
                className="h-8 flex-1 font-mono text-[12.5px]"
              />
              <Button size="icon-sm" variant="ghost" aria-label={`Remove mapping ${from}`} onClick={() => commit(rows.filter((_, j) => j !== i))} className="hover:text-bad">
                <X />
              </Button>
            </li>
          ))}
        </ul>
      )}
    </Section>
  );
}

function AppearanceSection() {
  const { pref, setPref } = useTheme();
  const opts: { value: ThemePref; label: string; icon: ReactNode }[] = [
    { value: "system", label: "System", icon: <Monitor /> },
    { value: "dark", label: "Dark", icon: <Moon /> },
    { value: "light", label: "Light", icon: <Sun /> },
  ];
  return (
    <Section title="Appearance">
      <div className="flex items-center justify-between gap-6 px-5 py-3.5">
        <div>
          <p className="text-[13px] font-medium" id="theme-label">
            Theme
          </p>
          <p className="mt-0.5 text-[12px] text-faint">System follows your OS; dark when it has no preference.</p>
        </div>
        <div role="radiogroup" aria-labelledby="theme-label" className="flex gap-2">
          {opts.map((o) => (
            <button
              key={o.value}
              role="radio"
              aria-checked={pref === o.value}
              onClick={() => setPref(o.value)}
              className={cn(
                "flex h-8 items-center gap-1.5 rounded-lg border px-3 text-[12.5px] transition-colors [&_svg]:size-3.5",
                pref === o.value ? "border-accent bg-accent-soft text-fg" : "border-line text-muted hover:border-line-strong hover:text-fg",
              )}
            >
              {o.icon}
              {o.label}
            </button>
          ))}
        </div>
      </div>
    </Section>
  );
}
