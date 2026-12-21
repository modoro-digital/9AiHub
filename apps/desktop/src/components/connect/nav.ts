import { useEffect, useState } from "react";

/** `#/connect?client=<id>`: the open client detail (deep-linkable, back button works). */
function parseClient(): string | null {
  const q = window.location.hash.split("?")[1];
  return q ? new URLSearchParams(q).get("client") : null;
}

export function openClient(id: string | null) {
  window.location.hash = id ? `/connect?client=${encodeURIComponent(id)}` : "/connect";
}

export function useOpenClient(): string | null {
  const [id, setId] = useState<string | null>(parseClient);
  useEffect(() => {
    const on = () => setId(parseClient());
    window.addEventListener("hashchange", on);
    return () => window.removeEventListener("hashchange", on);
  }, []);
  return id;
}
