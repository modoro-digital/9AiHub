import { useEffect, useId, useMemo, useRef, useState } from "react";
import { Check, ChevronDown, Eye, Search, Sparkles } from "lucide-react";
import { ProviderLogo } from "@/components/common";
import { Kbd } from "@/components/ui/primitives";
import { fmtContext } from "@/lib/format";
import { cn } from "@/lib/utils";
import { fmtPrice, type Catalog, type PickerModel } from "./catalog";

export function ModelBadge({
  model,
  id,
  className,
  placeholder = "Choose a model",
}: {
  model: PickerModel | undefined;
  id: string | null;
  className?: string;
  placeholder?: string;
}) {
  if (!id) return <span className={cn("truncate text-faint", className)}>{placeholder}</span>;
  return (
    <span className={cn("flex min-w-0 items-center gap-2", className)}>
      <ProviderLogo id={model?.provider ?? id.split("/")[0]} name={model?.providerName} size={20} />
      <span className="truncate font-medium text-fg">{model?.isProfile ? id : (model?.label ?? id)}</span>
    </span>
  );
}

function Row({ m, active, selected }: { m: PickerModel; active: boolean; selected: boolean }) {
  const vision = m.caps?.includes("vision");
  return (
    <div
      className={cn(
        "flex items-center gap-3 rounded-lg px-2.5 py-2 transition-colors",
        active ? "bg-surface-2" : "",
        !m.available && "opacity-45",
      )}
    >
      <ProviderLogo id={m.provider} name={m.providerName} size={26} />
      <div className="min-w-0 flex-1 leading-tight">
        <div className="flex items-center gap-1.5">
          <span className={cn("truncate text-[13px]", m.isProfile ? "font-mono text-[12.5px]" : "", active ? "text-fg" : "text-fg/90")}>
            {m.isProfile ? m.id : m.label}
          </span>
          {m.isDefault && (
            <span className="rounded-[5px] bg-accent-soft px-1.5 py-px text-[10px] font-medium text-accent">default</span>
          )}
          {!m.available && <span className="text-[10.5px] text-faint">no account</span>}
        </div>
        <p className={cn("mt-0.5 truncate text-[11.5px] text-faint", !m.isProfile && "font-mono text-[11px]")}>{m.sub}</p>
      </div>
      <div className="flex shrink-0 items-center gap-2.5 text-[11px] text-faint tabular">
        {vision && (
          <span title="Accepts images" className="text-muted">
            <Eye className="size-3.5" aria-label="Vision" />
          </span>
        )}
        {m.isProfile ? (
          <span className="inline-flex items-center gap-1 rounded-md border border-line px-1.5 py-0.5 text-[10.5px]">
            <Sparkles className="size-3 text-accent" aria-hidden /> auto-route
          </span>
        ) : (
          <>
            <span className="w-10 text-right" title="Context window">
              {fmtContext(m.context)}
            </span>
            <span className="w-[86px] text-right font-mono text-[10.5px]" title="Input / output price per 1M tokens">
              {m.input_per_mtok === 0 && m.output_per_mtok === 0 ? (
                <span className="text-good">free</span>
              ) : (
                <>
                  {fmtPrice(m.input_per_mtok)}
                  <span className="text-faint/60"> / </span>
                  {fmtPrice(m.output_per_mtok)}
                </>
              )}
            </span>
          </>
        )}
        <span className="w-3.5">{selected && <Check className="size-3.5 text-accent" aria-hidden />}</span>
      </div>
    </div>
  );
}

/** Searchable model combobox: profiles first, then one group per provider with an enabled account. */
export function ModelPicker({
  catalog,
  value,
  onChange,
  open,
  onOpenChange,
  align = "left",
  triggerClassName,
  placeholder,
  ariaLabel,
}: {
  catalog: Catalog;
  value: string | null;
  onChange: (id: string) => void;
  open: boolean;
  onOpenChange: (o: boolean) => void;
  align?: "left" | "center" | "right";
  /** Extra classes for the trigger button (e.g. a form-field look). */
  triggerClassName?: string;
  /** Trigger text when `value` is null. */
  placeholder?: string;
  ariaLabel?: string;
}) {
  const [q, setQ] = useState("");
  const [active, setActive] = useState(0);
  const wrap = useRef<HTMLDivElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const id = useId();
  const current = catalog.get(value);

  const groups = useMemo(() => {
    const terms = q.toLowerCase().split(/\s+/).filter(Boolean);
    return catalog.groups
      .map((g) => ({
        ...g,
        items: g.items.filter((m) => {
          const hay = `${m.id} ${m.label} ${m.sub} ${m.providerName} ${m.caps?.join(" ") ?? ""}`.toLowerCase();
          return terms.every((t) => hay.includes(t));
        }),
      }))
      .filter((g) => g.items.length);
  }, [catalog.groups, q]);
  const flat = useMemo(() => groups.flatMap((g) => g.items), [groups]);

  useEffect(() => {
    if (!open) return;
    setQ("");
    const i = flat.findIndex((m) => m.id === value);
    setActive(Math.max(0, i));
    requestAnimationFrame(() => {
      input.current?.focus();
      list.current?.querySelector<HTMLElement>('[aria-selected="true"]')?.scrollIntoView({ block: "center" });
    });
    // Only when opening.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);
  useEffect(() => setActive(0), [q]);
  useEffect(() => {
    list.current?.querySelector<HTMLElement>(`[data-idx="${active}"]`)?.scrollIntoView({ block: "nearest" });
  }, [active]);
  useEffect(() => {
    if (!open) return;
    const on = (e: MouseEvent) => {
      if (!wrap.current?.contains(e.target as Node)) onOpenChange(false);
    };
    document.addEventListener("mousedown", on);
    return () => document.removeEventListener("mousedown", on);
  }, [open, onOpenChange]);

  const choose = (m: PickerModel | undefined) => {
    if (!m) return;
    onChange(m.id);
    onOpenChange(false);
  };

  let idx = -1;
  return (
    <div ref={wrap} className="relative">
      <button
        type="button"
        onClick={() => onOpenChange(!open)}
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-label={ariaLabel}
        className={cn(
          "group flex h-9 max-w-[340px] items-center gap-2 rounded-xl border px-2.5 text-[13px] transition-colors",
          open ? "border-line-strong bg-surface-2" : "border-transparent hover:border-line hover:bg-surface-2/70",
          triggerClassName,
        )}
      >
        <ModelBadge model={current} id={value} placeholder={placeholder} />
        {current && !current.isProfile && (
          <span className="hidden text-[11px] text-faint tabular md:inline">{fmtContext(current.context)}</span>
        )}
        {current?.isProfile && <span className="hidden text-[11px] text-faint md:inline">auto-route</span>}
        <ChevronDown className={cn("ml-auto size-3.5 shrink-0 text-faint transition-transform", open && "rotate-180")} />
      </button>

      {open && (
        <div
          className={cn(
            "absolute top-full z-40 mt-2 w-[560px] animate-pop-in overflow-hidden rounded-2xl bg-elevated shadow-pop",
            align === "center" ? "left-1/2 -translate-x-1/2" : align === "right" ? "right-0" : "left-0",
          )}
        >
          <div className="flex items-center gap-2.5 border-b border-line px-3.5">
            <Search className="size-4 text-faint" aria-hidden />
            <input
              ref={input}
              role="combobox"
              aria-label="Search models"
              aria-expanded
              aria-controls={`${id}-list`}
              aria-activedescendant={flat[active] ? `${id}-${active}` : undefined}
              value={q}
              onChange={(e) => setQ(e.target.value)}
              placeholder="Search models, providers, “vision”…"
              onKeyDown={(e) => {
                if (e.key === "ArrowDown") {
                  e.preventDefault();
                  setActive((a) => Math.min(flat.length - 1, a + 1));
                } else if (e.key === "ArrowUp") {
                  e.preventDefault();
                  setActive((a) => Math.max(0, a - 1));
                } else if (e.key === "Enter") {
                  e.preventDefault();
                  choose(flat[active]);
                } else if (e.key === "Escape") {
                  e.preventDefault();
                  e.stopPropagation();
                  onOpenChange(false);
                }
              }}
              className="h-11 flex-1 bg-transparent text-[13.5px] outline-none placeholder:text-faint focus-visible:outline-none"
            />
            <Kbd>Esc</Kbd>
          </div>
          <div ref={list} id={`${id}-list`} role="listbox" aria-label="Models" className="max-h-[420px] overflow-y-auto p-1.5">
            {flat.length === 0 && <p className="px-3 py-8 text-center text-[12.5px] text-faint">No models match “{q}”</p>}
            {groups.map((g) => (
              <div key={g.key} role="group" aria-label={g.label} className="pb-1">
                <div className="sticky top-0 z-10 flex items-center gap-2 bg-elevated/95 px-2.5 pt-2.5 pb-1.5 backdrop-blur">
                  <span className="text-[11px] font-medium text-faint">{g.label}</span>
                  <span className="h-px flex-1 bg-line/70" />
                  <span className="text-[10.5px] text-faint tabular">{g.items.length}</span>
                </div>
                {g.items.map((m) => {
                  idx += 1;
                  const i = idx;
                  return (
                    <div
                      key={m.id}
                      id={`${id}-${i}`}
                      data-idx={i}
                      role="option"
                      aria-selected={m.id === value}
                      aria-disabled={!m.available}
                      onMouseMove={() => setActive(i)}
                      onClick={() => choose(m)}
                      className="cursor-pointer"
                    >
                      <Row m={m} active={i === active} selected={m.id === value} />
                    </div>
                  );
                })}
              </div>
            ))}
          </div>
          <div className="flex items-center gap-4 border-t border-line px-3.5 py-2 text-[11px] text-faint">
            <span className="flex items-center gap-1">
              <Kbd>↑</Kbd>
              <Kbd>↓</Kbd> navigate
            </span>
            <span className="flex items-center gap-1">
              <Kbd>↵</Kbd> select
            </span>
            <span className="ml-auto flex items-center gap-1.5">
              <Eye className="size-3" aria-hidden /> vision · context · $ in / out per 1M tokens
            </span>
          </div>
        </div>
      )}
    </div>
  );
}
