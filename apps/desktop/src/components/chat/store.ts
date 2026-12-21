// Local-only persistence for chats: one IndexedDB record per conversation
// (images are data URIs, which would quickly exceed localStorage's quota).
// Falls back to in-memory storage when IndexedDB is unavailable.
import { useCallback, useEffect, useRef, useState } from "react";
import type { Conversation } from "./types";

const DB = "9aihub-chat";
const STORE = "conversations";
const LAST_MODEL_KEY = "9aihub.chat.lastModel";
const ACTIVE_KEY = "9aihub.chat.active";

let dbP: Promise<IDBDatabase | null> | null = null;
function db(): Promise<IDBDatabase | null> {
  if (!dbP) {
    dbP = new Promise((resolve) => {
      try {
        const req = indexedDB.open(DB, 1);
        req.onupgradeneeded = () => req.result.createObjectStore(STORE, { keyPath: "id" });
        req.onsuccess = () => resolve(req.result);
        req.onerror = () => resolve(null);
      } catch {
        resolve(null);
      }
    });
  }
  return dbP;
}

async function tx<T>(mode: IDBTransactionMode, fn: (s: IDBObjectStore) => IDBRequest<T>): Promise<T | undefined> {
  const d = await db();
  if (!d) return undefined;
  return new Promise((resolve, reject) => {
    const req = fn(d.transaction(STORE, mode).objectStore(STORE));
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
}

export const loadAll = async (): Promise<Conversation[]> =>
  ((await tx<Conversation[]>("readonly", (s) => s.getAll() as IDBRequest<Conversation[]>)) ?? []).sort(
    (a, b) => b.updatedAt - a.updatedAt,
  );
const put = (c: Conversation) => tx("readwrite", (s) => s.put(c));
const del = (id: string) => tx("readwrite", (s) => s.delete(id));

export function getLastModel(): string | null {
  try {
    return localStorage.getItem(LAST_MODEL_KEY);
  } catch {
    return null;
  }
}
export function setLastModel(m: string) {
  try {
    localStorage.setItem(LAST_MODEL_KEY, m);
  } catch {
    /* private mode */
  }
}

/**
 * All conversations, kept in React state and written through to IndexedDB.
 * Writes are coalesced per conversation (streaming updates many times a second).
 */
export function useConversations() {
  const [list, setList] = useState<Conversation[] | null>(null);
  const [activeId, setActiveIdState] = useState<string | null>(() => {
    try {
      return localStorage.getItem(ACTIVE_KEY);
    } catch {
      return null;
    }
  });
  const timers = useRef(new Map<string, ReturnType<typeof setTimeout>>());
  const latest = useRef(new Map<string, Conversation>());

  useEffect(() => {
    let alive = true;
    loadAll()
      .then((xs) => alive && setList(xs))
      .catch(() => alive && setList([]));
    return () => {
      alive = false;
    };
  }, []);

  // Flush pending writes on unmount.
  useEffect(() => {
    const t = timers.current;
    const l = latest.current;
    return () => {
      for (const [id, h] of t) {
        clearTimeout(h);
        const c = l.get(id);
        if (c) void put(c);
      }
    };
  }, []);

  const schedule = useCallback((c: Conversation, immediate = false) => {
    latest.current.set(c.id, c);
    const prev = timers.current.get(c.id);
    if (prev) clearTimeout(prev);
    const write = () => {
      timers.current.delete(c.id);
      const cur = latest.current.get(c.id);
      if (cur) void put(cur).catch(() => {});
    };
    if (immediate) write();
    else timers.current.set(c.id, setTimeout(write, 400));
  }, []);

  const setActiveId = useCallback((id: string | null) => {
    setActiveIdState(id);
    try {
      if (id) localStorage.setItem(ACTIVE_KEY, id);
      else localStorage.removeItem(ACTIVE_KEY);
    } catch {
      /* ignore */
    }
  }, []);

  const upsert = useCallback(
    (c: Conversation, opts: { immediate?: boolean } = {}) => {
      setList((xs) => {
        const rest = (xs ?? []).filter((x) => x.id !== c.id);
        return [c, ...rest].sort((a, b) => b.updatedAt - a.updatedAt);
      });
      schedule(c, opts.immediate);
    },
    [schedule],
  );

  /** Functional update of one conversation (safe to call from stream callbacks). */
  const update = useCallback(
    (id: string, fn: (c: Conversation) => Conversation, opts: { immediate?: boolean } = {}) => {
      setList((xs) => {
        if (!xs) return xs;
        const cur = xs.find((x) => x.id === id);
        if (!cur) return xs;
        const next = fn(cur);
        schedule(next, opts.immediate);
        return xs.map((x) => (x.id === id ? next : x)).sort((a, b) => b.updatedAt - a.updatedAt);
      });
    },
    [schedule],
  );

  const remove = useCallback((id: string) => {
    const h = timers.current.get(id);
    if (h) clearTimeout(h);
    timers.current.delete(id);
    latest.current.delete(id);
    setList((xs) => (xs ?? []).filter((x) => x.id !== id));
    void del(id).catch(() => {});
  }, []);

  return { list, activeId, setActiveId, upsert, update, remove };
}
