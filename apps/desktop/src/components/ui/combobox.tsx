import { useEffect, useId, useMemo, useRef, useState, type ReactNode } from "react";
import { Search } from "lucide-react";
import { cn } from "@/lib/utils";

export interface ComboItem {
  value: string;
  label: string;
  hint?: ReactNode;
  group?: string;
  disabled?: boolean;
  keywords?: string;
}

/** Searchable single-select. Renders inline as an input; list pops below. */
export function Combobox({
  items,
  onSelect,
  placeholder = "Search…",
  label,
  autoFocus,
  className,
}: {
  items: ComboItem[];
  onSelect: (value: string) => void;
  placeholder?: string;
  label: string;
  autoFocus?: boolean;
  className?: string;
}) {
  const [q, setQ] = useState("");
  const [open, setOpen] = useState(false);
  const [active, setActive] = useState(0);
  const id = useId();
  const listRef = useRef<HTMLUListElement>(null);
  const wrapRef = useRef<HTMLDivElement>(null);

  const filtered = useMemo(() => {
    const terms = q.toLowerCase().split(/\s+/).filter(Boolean);
    return items
      .filter((it) => {
        const hay = `${it.value} ${it.label} ${it.keywords ?? ""}`.toLowerCase();
        return terms.every((t) => hay.includes(t));
      })
      .slice(0, 80);
  }, [items, q]);

  useEffect(() => setActive(0), [q]);
  useEffect(() => {
    const el = listRef.current?.querySelector<HTMLElement>(`[data-idx="${active}"]`);
    el?.scrollIntoView({ block: "nearest" });
  }, [active]);
  useEffect(() => {
    const on = (e: MouseEvent) => {
      if (!wrapRef.current?.contains(e.target as Node)) setOpen(false);
    };
    document.addEventListener("mousedown", on);
    return () => document.removeEventListener("mousedown", on);
  }, []);

  const choose = (it: ComboItem | undefined) => {
    if (!it || it.disabled) return;
    onSelect(it.value);
    setQ("");
    setOpen(false);
  };

  let lastGroup: string | undefined;
  return (
    <div ref={wrapRef} className={cn("relative", className)}>
      <div className="relative">
        <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-faint" aria-hidden />
        <input
          role="combobox"
          aria-label={label}
          aria-expanded={open}
          aria-controls={`${id}-list`}
          aria-activedescendant={open && filtered[active] ? `${id}-${active}` : undefined}
          aria-autocomplete="list"
          autoFocus={autoFocus}
          value={q}
          placeholder={placeholder}
          onChange={(e) => {
            setQ(e.target.value);
            setOpen(true);
          }}
          onFocus={() => setOpen(true)}
          onKeyDown={(e) => {
            if (e.key === "ArrowDown") {
              e.preventDefault();
              setOpen(true);
              setActive((a) => Math.min(filtered.length - 1, a + 1));
            } else if (e.key === "ArrowUp") {
              e.preventDefault();
              setActive((a) => Math.max(0, a - 1));
            } else if (e.key === "Enter") {
              e.preventDefault();
              choose(filtered[active]);
            } else if (e.key === "Escape" && open) {
              e.stopPropagation();
              setOpen(false);
            }
          }}
          className="h-8 w-full rounded-lg border border-dashed border-line-strong bg-transparent pr-3 pl-8 text-[12.5px] text-fg outline-none placeholder:text-faint focus:border-solid focus:border-accent focus:ring-3 focus:ring-accent/20"
        />
      </div>
      {open && (
        <ul
          ref={listRef}
          id={`${id}-list`}
          role="listbox"
          aria-label={label}
          className="absolute top-full right-0 left-0 z-30 mt-1 max-h-64 animate-pop-in overflow-y-auto rounded-lg bg-elevated p-1 shadow-pop"
        >
          {filtered.length === 0 && <li className="px-3 py-2 text-[12.5px] text-faint">No matches</li>}
          {filtered.map((it, i) => {
            const header = it.group && it.group !== lastGroup ? it.group : null;
            lastGroup = it.group;
            return (
              <li key={it.value} role="presentation">
                {header && (
                  <div className="px-2 pt-2 pb-1 text-[10.5px] font-medium tracking-wider text-faint uppercase">
                    {header}
                  </div>
                )}
                <div
                  id={`${id}-${i}`}
                  data-idx={i}
                  role="option"
                  aria-selected={i === active}
                  aria-disabled={it.disabled}
                  onMouseEnter={() => setActive(i)}
                  onMouseDown={(e) => {
                    e.preventDefault();
                    choose(it);
                  }}
                  className={cn(
                    "flex cursor-pointer items-center justify-between gap-3 rounded-md px-2 py-1.5 text-[12.5px]",
                    i === active ? "bg-surface-2 text-fg" : "text-muted",
                    it.disabled && "cursor-not-allowed opacity-50",
                  )}
                >
                  <span className="truncate font-mono text-[12px]">{it.label}</span>
                  {it.hint && <span className="shrink-0 text-[11px] text-faint">{it.hint}</span>}
                </div>
              </li>
            );
          })}
        </ul>
      )}
    </div>
  );
}
