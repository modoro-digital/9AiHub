import { useEffect, useState } from "react";

export const ROUTES = [
  "overview",
  "chat",
  "live",
  "usage",
  "keys",
  "providers",
  "profiles",
  "combos",
  "quota",
  "connect",
  "users",
  "audit",
  "settings",
  "me",
] as const;
export type Route = (typeof ROUTES)[number];

function parse(): Route {
  const h = window.location.hash.replace(/^#\/?/, "").split("?")[0] as Route;
  return (ROUTES as readonly string[]).includes(h) ? h : "overview";
}

export function navigate(r: Route) {
  if (parse() !== r) window.location.hash = `/${r}`;
}

export function useRoute(): Route {
  const [r, setR] = useState<Route>(parse);
  useEffect(() => {
    const on = () => setR(parse());
    window.addEventListener("hashchange", on);
    return () => window.removeEventListener("hashchange", on);
  }, []);
  return r;
}
