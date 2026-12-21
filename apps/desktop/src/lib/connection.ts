import type { Connection } from "./types";

export const IS_MOCK = import.meta.env.VITE_MOCK === "1" || import.meta.env.VITE_MOCK === "true";

const TOKEN_KEY = "9aihub.token";

export function isTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

let cached: Promise<Connection> | null = null;

/**
 * Resolve where the hub lives and which admin token to present on `/api/*`.
 *  - Tauri: ask the shell (`get_connection`), which started (or attached to) the server
 *    and returns `{ base_url, api_key, admin_token }`.
 *  - Browser (dev / headless): `?token=<admin token>` from the URL is persisted to
 *    localStorage; base URL is VITE_HUB_URL or the page origin. The proxy `api_key`
 *    is then read from `/api/status` where needed.
 */
export function getConnection(): Promise<Connection> {
  if (!cached) {
    cached = resolve().catch((e) => {
      cached = null;
      throw e;
    });
  }
  return cached;
}

async function resolve(): Promise<Connection> {
  if (IS_MOCK) {
    return {
      base_url: "http://127.0.0.1:31391",
      api_key: "sk-hub-mock7Qp2xV9kLm4Zr8TnB3wYc6Hd1Fs5Ga0",
      admin_token: "sk-hub-admin-mockAdm1nT0kenXyZ123456789ab",
    };
  }
  if (isTauri()) {
    const { invoke } = await import("@tauri-apps/api/core");
    // The server may still be booting; retry briefly.
    let lastErr: unknown;
    for (let i = 0; i < 20; i++) {
      try {
        return await invoke<Connection>("get_connection");
      } catch (e) {
        lastErr = e;
        await new Promise((r) => setTimeout(r, 250));
      }
    }
    throw new Error(`Hub server did not start: ${String(lastErr)}`);
  }
  const url = new URL(window.location.href);
  const fromUrl = url.searchParams.get("token");
  if (fromUrl) {
    localStorage.setItem(TOKEN_KEY, fromUrl);
    url.searchParams.delete("token");
    window.history.replaceState(null, "", url.toString());
  }
  const admin_token = fromUrl ?? localStorage.getItem(TOKEN_KEY) ?? "";
  const envUrl = import.meta.env.VITE_HUB_URL as string | undefined;
  const base_url = (envUrl && envUrl.length > 0 ? envUrl : window.location.origin).replace(/\/$/, "");
  return { base_url, api_key: "", admin_token };
}
