import { useEffect, useMemo, useRef, useState, type ComponentType } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { ArrowRight, Copy, KeyRound, MessageSquarePlus, Moon, RefreshCw, Search, Sparkles, Sun } from "lucide-react";
import type { NavItem } from "./Sidebar";
import { navigate } from "@/lib/router";
import { useTheme } from "@/lib/theme";
import { dispatchAction } from "@/lib/actions";
import { getConnection } from "@/lib/connection";
import { api, getProxyKey } from "@/lib/api";
import { qk, useSettings } from "@/lib/queries";
import { useIsViewer, useRole } from "@/lib/session";
import { cn, copyText, modKey } from "@/lib/utils";
import { useToast } from "./ui/overlay";
import { Kbd } from "./ui/primitives";

interface Cmd {
  id: string;
  label: string;
  group: "Navigate" | "Actions";
  icon: ComponentType<{ className?: string }>;
  hint?: string;
  keywords?: string;
  run: () => void | Promise<void>;
}

/** Actions that work in view-only mode (everything else writes or reads secrets). */
const VIEWER_ACTIONS = new Set(["theme", "refresh"]);
/** Basic accounts (ADR-008) can also start a chat. */
const USER_ACTIONS = new Set(["theme", "refresh", "new-chat"]);

export function CommandPalette({ items, open, onClose }: { items: NavItem[]; open: boolean; onClose: () => void }) {
  const viewer = useIsViewer();
  const role = useRole();
  const ref = useRef<HTMLDialogElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const [q, setQ] = useState("");
  const [active, setActive] = useState(0);
  const { resolved, toggle } = useTheme();
  const toast = useToast();
  const qc = useQueryClient();
  const settings = useSettings();

  useEffect(() => {
    const d = ref.current;
    if (!d) return;
    if (open && !d.open) {
      d.showModal();
      setQ("");
      setActive(0);
      requestAnimationFrame(() => inputRef.current?.focus());
    }
    if (!open && d.open) d.close();
  }, [open]);

  const cmds = useMemo<Cmd[]>(() => {
    const nav: Cmd[] = items.map((n, i) => ({
      id: `go-${n.id}`,
      label: `Go to ${n.label}`,
      group: "Navigate",
      icon: n.icon,
      hint: modKey === "⌘" ? `⌘${i + 1}` : `Ctrl+${i + 1}`,
      run: () => navigate(n.id),
    }));
    const squeezeOn = settings.data?.squeeze.enabled;
    const actions: Cmd[] = [
      {
        id: "new-chat",
        label: "New chat",
        group: "Actions",
        icon: MessageSquarePlus,
        keywords: "conversation message ask model talk",
        run: () => {
          navigate("chat");
          dispatchAction({ type: "new-chat" });
        },
      },
      {
        id: "add-key",
        label: "Add provider API key…",
        group: "Actions",
        icon: KeyRound,
        keywords: "account new anthropic openai openrouter",
        run: () => {
          navigate("providers");
          dispatchAction({ type: "add-key" });
        },
      },
      {
        id: "copy-endpoint",
        label: "Copy endpoint URL",
        group: "Actions",
        icon: Copy,
        keywords: "base url",
        run: async () => {
          const c = await getConnection();
          await copyText(c.base_url);
          toast({ tone: "success", title: "Endpoint copied", description: c.base_url });
        },
      },
      {
        id: "copy-key",
        label: "Copy proxy API key",
        group: "Actions",
        icon: Copy,
        keywords: "token secret",
        run: async () => {
          await copyText(await getProxyKey());
          toast({ tone: "success", title: "Proxy API key copied" });
        },
      },
      {
        id: "toggle-squeeze",
        label: squeezeOn ? "Turn Squeeze off" : "Turn Squeeze on",
        group: "Actions",
        icon: Sparkles,
        keywords: "compression token saver",
        run: async () => {
          if (!settings.data) return;
          const next = { ...settings.data, squeeze: { ...settings.data.squeeze, enabled: !squeezeOn } };
          try {
            await api.saveSettings(next);
            await qc.invalidateQueries({ queryKey: qk.settings });
            await qc.invalidateQueries({ queryKey: qk.status });
            toast({ tone: "success", title: `Squeeze ${next.squeeze.enabled ? "enabled" : "disabled"}` });
          } catch (e) {
            toast({ tone: "error", title: "Couldn’t update Squeeze", description: String(e) });
          }
        },
      },
      {
        id: "theme",
        label: `Switch to ${resolved === "dark" ? "light" : "dark"} mode`,
        group: "Actions",
        icon: resolved === "dark" ? Sun : Moon,
        keywords: "theme appearance",
        run: toggle,
      },
      {
        id: "refresh",
        label: "Refresh all data",
        group: "Actions",
        icon: RefreshCw,
        keywords: "reload",
        run: () => qc.invalidateQueries(),
      },
    ];
    const allowed = viewer ? VIEWER_ACTIONS : role === "user" ? USER_ACTIONS : null;
    return [...nav, ...(allowed ? actions.filter((a) => allowed.has(a.id)) : actions)];
  }, [items, viewer, role, resolved, toggle, toast, qc, settings.data]);

  const filtered = useMemo(() => {
    const terms = q.toLowerCase().split(/\s+/).filter(Boolean);
    return cmds.filter((c) => {
      const hay = `${c.label} ${c.keywords ?? ""}`.toLowerCase();
      return terms.every((t) => hay.includes(t));
    });
  }, [cmds, q]);

  useEffect(() => setActive(0), [q]);

  const run = (c: Cmd | undefined) => {
    if (!c) return;
    onClose();
    void c.run();
  };

  let lastGroup = "";
  return (
    <dialog
      ref={ref}
      aria-label="Command palette"
      onCancel={(e) => {
        e.preventDefault();
        onClose();
      }}
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose();
      }}
      className="mx-auto mt-[14vh] w-[min(580px,calc(100vw-32px))] rounded-xl border-0 bg-elevated p-0 text-fg shadow-pop backdrop:bg-black/40 open:animate-pop-in"
    >
      <div className="flex items-center gap-2.5 border-b border-line px-4">
        <Search className="size-4 text-faint" aria-hidden />
        <input
          ref={inputRef}
          value={q}
          onChange={(e) => setQ(e.target.value)}
          placeholder="Type a command or search…"
          aria-label="Command"
          role="combobox"
          aria-expanded="true"
          aria-controls="cmdk-list"
          aria-activedescendant={filtered[active] ? `cmd-${filtered[active].id}` : undefined}
          onKeyDown={(e) => {
            if (e.key === "ArrowDown") {
              e.preventDefault();
              setActive((a) => Math.min(filtered.length - 1, a + 1));
            } else if (e.key === "ArrowUp") {
              e.preventDefault();
              setActive((a) => Math.max(0, a - 1));
            } else if (e.key === "Enter") {
              e.preventDefault();
              run(filtered[active]);
            }
          }}
          className="h-12 flex-1 bg-transparent text-[14px] outline-none placeholder:text-faint focus-visible:outline-none"
        />
        <Kbd>Esc</Kbd>
      </div>
      <ul id="cmdk-list" role="listbox" aria-label="Commands" className="max-h-[360px] overflow-y-auto p-1.5">
        {filtered.length === 0 && <li className="px-3 py-6 text-center text-[13px] text-faint">No results</li>}
        {filtered.map((c, i) => {
          const header = c.group !== lastGroup ? c.group : null;
          lastGroup = c.group;
          const Icon = c.icon;
          return (
            <li key={c.id} role="presentation">
              {header && (
                <div className="px-2.5 pt-2.5 pb-1 text-[11px] font-medium text-faint">{header}</div>
              )}
              <div
                id={`cmd-${c.id}`}
                role="option"
                aria-selected={i === active}
                onMouseMove={() => setActive(i)}
                onClick={() => run(c)}
                className={cn(
                  "flex h-9 cursor-pointer items-center gap-3 rounded-lg px-2.5 text-[13px]",
                  i === active ? "bg-surface-2 text-fg" : "text-muted",
                )}
              >
                <Icon className={cn("size-4", i === active ? "text-accent" : "text-faint")} />
                <span className="flex-1">{c.label}</span>
                {c.hint ? (
                  <span className="text-[11px] text-faint">{c.hint}</span>
                ) : (
                  i === active && <ArrowRight className="size-3.5 text-faint" />
                )}
              </div>
            </li>
          );
        })}
      </ul>
      <div className="flex items-center gap-4 border-t border-line px-4 py-2 text-[11px] text-faint">
        <span className="flex items-center gap-1">
          <Kbd>↑</Kbd>
          <Kbd>↓</Kbd> navigate
        </span>
        <span className="flex items-center gap-1">
          <Kbd>↵</Kbd> run
        </span>
      </div>
    </dialog>
  );
}
