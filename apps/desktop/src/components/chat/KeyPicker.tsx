// Account sessions (ADR-008): pick which of your hub keys the Chat uses. The
// hub applies that key's limits and model allowlist to every message.
import { useEffect, useMemo } from "react";
import { KeyRound } from "lucide-react";
import { useChatKeyId } from "@/lib/chatKey";
import { currentSession } from "@/lib/connection";
import { useMyKeys } from "@/lib/queries";
import { navigate } from "@/lib/router";
import { cn } from "@/lib/utils";

export function ChatKeyPicker({ className }: { className?: string }) {
  const session = currentSession();
  const keys = useMyKeys(!!session);
  const [id, setId] = useChatKeyId();
  const mine = useMemo(
    () =>
      (keys.data ?? []).filter(
        (k) => k.status === "active" && (session?.user.role !== "owner" || k.user_id === session.user.id || !k.user_id),
      ),
    [keys.data, session],
  );

  useEffect(() => {
    if (keys.data && mine.length && !mine.some((k) => k.id === id)) setId(mine[0].id);
  }, [keys.data, mine, id, setId]);

  if (!session) return null;
  if (keys.isSuccess && !mine.length)
    return (
      <span className={cn("flex items-center gap-1.5 text-[12px] text-warn", className)}>
        <KeyRound className="size-3.5" aria-hidden />
        {session.user.role === "owner" ? (
          <button className="underline underline-offset-2" onClick={() => navigate("keys")}>
            Create a hub key to chat
          </button>
        ) : (
          "No active hub key: ask the hub owner for one"
        )}
      </span>
    );
  return (
    <label className={cn("flex items-center gap-1.5 text-[12px] text-faint", className)}>
      <KeyRound className="size-3.5" aria-hidden />
      <span className="sr-only">Hub key used by this chat</span>
      <select
        value={id}
        onChange={(e) => setId(e.target.value)}
        className="h-7 max-w-[180px] truncate rounded-md border border-line bg-bg/60 px-1.5 text-[12px] text-fg outline-none focus:border-accent"
        title="Hub key used for these messages (its limits apply)"
      >
        {mine.map((k) => (
          <option key={k.id} value={k.id}>
            {k.name}
          </option>
        ))}
      </select>
    </label>
  );
}
