import { useMemo, useState } from "react";
import { MessageSquarePlus, Pencil, Search, Trash2 } from "lucide-react";
import { ConfirmDialog } from "@/components/ui/overlay";
import { ProviderLogo } from "@/components/common";
import { cn, modKey } from "@/lib/utils";
import type { Conversation } from "./types";

const DAY = 86_400_000;
function bucket(ts: number, now: number): string {
  const start = new Date(now);
  start.setHours(0, 0, 0, 0);
  const t0 = start.getTime();
  if (ts >= t0) return "Today";
  if (ts >= t0 - DAY) return "Yesterday";
  if (ts >= t0 - 6 * DAY) return "Previous 7 days";
  if (ts >= t0 - 29 * DAY) return "Previous 30 days";
  return "Older";
}

export function ConversationList({
  items,
  activeId,
  onSelect,
  onNew,
  onRename,
  onDelete,
  streamingId,
}: {
  items: Conversation[];
  activeId: string | null;
  onSelect: (id: string) => void;
  onNew: () => void;
  onRename: (id: string, title: string) => void;
  onDelete: (id: string) => void;
  streamingId: string | null;
}) {
  const [q, setQ] = useState("");
  const [renaming, setRenaming] = useState<string | null>(null);
  const [draft, setDraft] = useState("");
  const [confirm, setConfirm] = useState<Conversation | null>(null);

  const groups = useMemo(() => {
    const terms = q.toLowerCase().split(/\s+/).filter(Boolean);
    const now = Date.now();
    const out: { label: string; items: Conversation[] }[] = [];
    for (const c of items) {
      if (terms.length) {
        const hay = `${c.title} ${c.model ?? ""} ${c.messages.map((m) => m.content).join(" ")}`.toLowerCase();
        if (!terms.every((t) => hay.includes(t))) continue;
      }
      const label = bucket(c.updatedAt, now);
      const g = out.find((x) => x.label === label);
      if (g) g.items.push(c);
      else out.push({ label, items: [c] });
    }
    return out;
  }, [items, q]);

  const commit = () => {
    if (renaming && draft.trim()) onRename(renaming, draft.trim());
    setRenaming(null);
  };

  return (
    <aside className="flex w-[256px] shrink-0 flex-col border-r border-line bg-surface/30" aria-label="Conversations">
      <div className="flex h-14 items-center justify-between gap-2 px-4">
        <h1 className="text-[14px] font-semibold tracking-[-0.01em]">Chats</h1>
        <button
          type="button"
          onClick={onNew}
          title={`New chat (${modKey === "⌘" ? "⌘" : "Ctrl+"}⇧O)`}
          aria-label="New chat"
          className="inline-flex h-7 items-center gap-1.5 rounded-lg border border-line bg-surface px-2 text-[12px] font-medium text-muted transition-colors hover:border-line-strong hover:text-fg"
        >
          <MessageSquarePlus className="size-3.5" /> New
        </button>
      </div>
      <div className="px-3 pb-2">
        <div className="relative">
          <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-faint" aria-hidden />
          <input
            value={q}
            onChange={(e) => setQ(e.target.value)}
            placeholder="Search chats"
            aria-label="Search chats"
            className="h-8 w-full rounded-lg border border-line bg-bg/50 pr-2.5 pl-8 text-[12.5px] text-fg outline-none placeholder:text-faint focus:border-accent focus:ring-3 focus:ring-accent/20 focus-visible:outline-none"
          />
        </div>
      </div>
      <nav className="flex-1 overflow-y-auto px-2 pb-3">
        {items.length === 0 && (
          <p className="px-3 py-6 text-center text-[12px] leading-relaxed text-faint">
            Your chats stay on this device.
            <br />
            Start one to see it here.
          </p>
        )}
        {items.length > 0 && groups.length === 0 && (
          <p className="px-3 py-6 text-center text-[12px] text-faint">No chats match “{q}”</p>
        )}
        {groups.map((g) => (
          <div key={g.label} className="mb-2">
            <p className="px-2.5 pt-2 pb-1 text-[11px] font-medium text-faint">{g.label}</p>
            <ul className="space-y-px">
              {g.items.map((c) => {
                const active = c.id === activeId;
                return (
                  <li key={c.id}>
                    {renaming === c.id ? (
                      <input
                        autoFocus
                        value={draft}
                        onChange={(e) => setDraft(e.target.value)}
                        onBlur={commit}
                        onKeyDown={(e) => {
                          if (e.key === "Enter") commit();
                          if (e.key === "Escape") {
                            e.stopPropagation();
                            setRenaming(null);
                          }
                        }}
                        aria-label="Chat title"
                        className="h-8.5 w-full rounded-lg border border-accent bg-surface px-2.5 text-[12.5px] text-fg ring-3 ring-accent/20 outline-none focus-visible:outline-none"
                      />
                    ) : (
                      <div
                        className={cn(
                          "group relative flex h-8.5 items-center gap-2 rounded-lg pr-1 pl-2.5 text-[12.5px] transition-colors",
                          active
                            ? "bg-surface-2 text-fg shadow-[inset_0_0_0_1px_var(--c-line)]"
                            : "text-muted hover:bg-surface-2/60 hover:text-fg",
                        )}
                      >
                        <button
                          type="button"
                          onClick={() => onSelect(c.id)}
                          onDoubleClick={() => {
                            setDraft(c.title);
                            setRenaming(c.id);
                          }}
                          aria-current={active ? "page" : undefined}
                          className="flex min-w-0 flex-1 items-center gap-2 text-left focus-visible:outline-offset-0"
                        >
                          {c.model ? (
                            <ProviderLogo id={c.model.split("/")[0]} size={16} className="opacity-90" />
                          ) : (
                            <span className="size-4 shrink-0" />
                          )}
                          <span className="truncate">{c.title}</span>
                          {streamingId === c.id && <span className="size-1.5 shrink-0 animate-pulse rounded-full bg-accent" />}
                        </button>
                        <span className="flex shrink-0 opacity-0 transition-opacity group-focus-within:opacity-100 group-hover:opacity-100">
                          <button
                            type="button"
                            aria-label={`Rename ${c.title}`}
                            title="Rename"
                            onClick={() => {
                              setDraft(c.title);
                              setRenaming(c.id);
                            }}
                            className="grid size-6 place-items-center rounded-md text-faint hover:bg-bg/60 hover:text-fg"
                          >
                            <Pencil className="size-3" />
                          </button>
                          <button
                            type="button"
                            aria-label={`Delete ${c.title}`}
                            title="Delete"
                            onClick={() => setConfirm(c)}
                            className="grid size-6 place-items-center rounded-md text-faint hover:bg-bg/60 hover:text-bad"
                          >
                            <Trash2 className="size-3" />
                          </button>
                        </span>
                      </div>
                    )}
                  </li>
                );
              })}
            </ul>
          </div>
        ))}
      </nav>
      <p className="border-t border-line px-4 py-2.5 text-[11px] text-faint">Stored locally · never synced</p>
      <ConfirmDialog
        open={!!confirm}
        onClose={() => setConfirm(null)}
        onConfirm={() => {
          if (confirm) onDelete(confirm.id);
          setConfirm(null);
        }}
        title="Delete this chat?"
        description={confirm ? `“${confirm.title}” and its ${confirm.messages.length} messages will be removed from this device.` : undefined}
      />
    </aside>
  );
}
