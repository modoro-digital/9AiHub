import {
  Activity,
  Cable,
  ChartColumn,
  Combine,
  Eye,
  Gauge,
  Globe,
  KeyRound,
  LayoutDashboard,
  Layers,
  LogOut,
  MessageSquare,
  Moon,
  ScrollText,
  Search,
  Server,
  Settings,
  Sun,
  UserRound,
  Users,
} from "lucide-react";
import type { ComponentType } from "react";
import { navigate, type Route } from "@/lib/router";
import { useTheme } from "@/lib/theme";
import { cn, modKey } from "@/lib/utils";
import { usePublic, useServerMode, useStatus } from "@/lib/queries";
import { currentSession, IS_MOCK, isTauri } from "@/lib/connection";
import { useIsViewer, useRole, useSignOut } from "@/lib/session";
import type { Role } from "@/lib/types";
import { Kbd, StatusDot } from "./ui/primitives";
import { Logo } from "./Logo";

export { Logo };

export interface NavItem {
  id: Route;
  label: string;
  icon: ComponentType<{ className?: string }>;
}

export const NAV: NavItem[] = [
  { id: "overview", label: "Overview", icon: LayoutDashboard },
  { id: "chat", label: "Chat", icon: MessageSquare },
  { id: "live", label: "Live", icon: Activity },
  { id: "usage", label: "Usage", icon: ChartColumn },
  { id: "keys", label: "Keys", icon: KeyRound },
  { id: "providers", label: "Providers", icon: Server },
  { id: "profiles", label: "Profiles", icon: Layers },
  { id: "combos", label: "Combos", icon: Combine },
  { id: "quota", label: "Quota", icon: Gauge },
  { id: "connect", label: "Connect tools", icon: Cable },
  { id: "users", label: "Users", icon: Users },
  { id: "audit", label: "Audit log", icon: ScrollText },
  { id: "settings", label: "Settings", icon: Settings },
];

/** A basic account (ADR-008): its own keys and usage, and Chat through them. */
export const USER_NAV: NavItem[] = [
  { id: "me", label: "My usage", icon: UserRound },
  { id: "quota", label: "My quota", icon: Gauge },
  { id: "chat", label: "Chat", icon: MessageSquare },
];

/** Pages a read-only viewer can open (everything else writes or needs secrets). */
export const VIEWER_ROUTES: readonly Route[] = ["overview", "live", "usage", "providers", "quota"];

export function navFor(role: Role, serverMode = false): NavItem[] {
  if (role === "user") return USER_NAV;
  // On a server, client tools are configured on each person's own computer.
  if (serverMode) return navFor(role).filter((n) => n.id !== "connect");
  if (role === "viewer")
    return NAV.filter((n) => VIEWER_ROUTES.includes(n.id)).map((n) => (n.id === "providers" ? { ...n, label: "Provider health" } : n));
  // The owner signed in with an account also manages their own password and 2FA.
  return currentSession() ? [...NAV, { id: "me", label: "My account", icon: UserRound }] : NAV;
}

/**
 * Shown while the hub is reachable from the internet (Cloudflare public
 * access is on). Click: the Public access card in Settings.
 */
export function PublicBadge({ className }: { className?: string }) {
  const role = useRole();
  const pub = usePublic();
  const server = useServerMode();
  const p = pub.data;
  if (server) return <ServerBadge className={className} />;
  if (role !== "admin" || !p?.enabled) return null;
  const up = p.tunnel.state === "running";
  const host = p.hostname ?? p.quick_hosts[0] ?? p.tunnel.url?.replace(/^https?:\/\//, "") ?? "public";
  return (
    <a
      href="#/settings"
      onClick={(e) => {
        e.preventDefault();
        navigate("settings");
        setTimeout(() => document.getElementById("public-access")?.scrollIntoView({ behavior: "smooth" }), 60);
      }}
      title={`Public access is on: ${host}${up ? "" : ` (tunnel ${p.tunnel.state})`}. Click to manage.`}
      className={cn(
        "inline-flex h-5 shrink-0 items-center gap-1 rounded-full border px-2 text-[10.5px] font-semibold tracking-wide whitespace-nowrap uppercase",
        up ? "border-good/30 bg-good/10 text-good" : "border-warn/30 bg-warn/10 text-warn",
        className,
      )}
    >
      <Globe className="size-3" aria-hidden /> Public
    </a>
  );
}

/** Shown while the hub runs in server mode (company hub behind a reverse proxy). */
export function ServerBadge({ className }: { className?: string }) {
  const status = useStatus();
  const url = status.data?.public_url;
  return (
    <span
      title={`Server mode${url ? `: ${url}` : ""}. Everyone signs in or uses a hub key; CLI Bridge and tunnels are off.`}
      className={cn(
        "inline-flex h-5 shrink-0 items-center gap-1 rounded-full border border-accent/30 bg-accent-soft px-2 text-[10.5px] font-semibold tracking-wide whitespace-nowrap text-accent uppercase",
        className,
      )}
    >
      <Server className="size-3" aria-hidden /> Server
    </span>
  );
}

/** Small pill shown wherever the UI is in read-only mode. */
export function ViewOnlyBadge({ className }: { className?: string }) {
  return (
    <span
      className={cn(
        "inline-flex h-5 shrink-0 items-center gap-1 rounded-full border whitespace-nowrap border-accent/30 bg-accent-soft px-2 text-[10.5px] font-semibold tracking-wide text-accent uppercase",
        className,
      )}
      title="Read-only: nothing can be changed from this dashboard"
    >
      <Eye className="size-3" aria-hidden /> View only
    </span>
  );
}

function ThemeButton({ className }: { className?: string }) {
  const { resolved, toggle } = useTheme();
  return (
    <button
      onClick={toggle}
      aria-label={`Switch to ${resolved === "dark" ? "light" : "dark"} mode`}
      title="Toggle theme"
      className={cn(
        "grid size-7 place-items-center rounded-md text-faint transition-colors hover:bg-surface-2 hover:text-fg",
        className,
      )}
    >
      {resolved === "dark" ? <Sun className="size-4" /> : <Moon className="size-4" />}
    </button>
  );
}

function SignOutButton({ className }: { className?: string }) {
  const signOut = useSignOut();
  if (isTauri()) return null;
  return (
    <button
      onClick={signOut}
      aria-label="Sign out"
      title="Sign out"
      className={cn(
        "grid size-7 place-items-center rounded-md text-faint transition-colors hover:bg-surface-2 hover:text-fg",
        className,
      )}
    >
      <LogOut className="size-4" />
    </button>
  );
}

export function Sidebar({
  items,
  route,
  live,
  liveCount,
  onOpenPalette,
}: {
  items: NavItem[];
  route: Route;
  live: boolean;
  liveCount: number;
  onOpenPalette: () => void;
}) {
  const status = useStatus();
  const viewer = useIsViewer();
  const role = useRole();
  const account = currentSession()?.user;
  const online = status.isSuccess || role === "user";

  return (
    <aside className="hidden w-[232px] shrink-0 flex-col border-r border-line bg-surface/40 md:flex">
      <div className="flex h-14 items-center gap-2.5 px-4">
        <Logo className="size-7 rounded-[8px] shadow-[0_2px_8px_-2px_rgb(109_85_240/0.6)]" />
        <div className="flex min-w-0 flex-col leading-tight">
          <span className="text-[14px] font-semibold tracking-[-0.01em]">9AIHub</span>
          <span className="truncate text-[11px] text-faint">
            {status.data?.version ? `v${status.data.version}` : "local router"}
            {IS_MOCK && " · mock"}
          </span>
        </div>
        {viewer && <ViewOnlyBadge className="ml-auto" />}
        <PublicBadge className="ml-auto" />
      </div>

      <div className="px-3 pb-2">
        <button
          onClick={onOpenPalette}
          className="flex h-8 w-full items-center gap-2 rounded-lg border border-line bg-bg/50 px-2.5 text-[12.5px] text-faint transition-colors hover:border-line-strong hover:text-muted"
          aria-label="Open command palette"
        >
          <Search className="size-3.5" aria-hidden />
          <span className="flex-1 text-left">Search or jump…</span>
          <span className="flex gap-0.5">
            <Kbd>{modKey}</Kbd>
            <Kbd>K</Kbd>
          </span>
        </button>
      </div>

      <nav aria-label="Main" className="flex-1 px-3 py-2">
        <ul className="space-y-0.5">
          {items.map((n, i) => {
            const active = route === n.id;
            const Icon = n.icon;
            return (
              <li key={n.id}>
                <a
                  href={`#/${n.id}`}
                  onClick={(e) => {
                    e.preventDefault();
                    navigate(n.id);
                  }}
                  aria-current={active ? "page" : undefined}
                  className={cn(
                    "group flex h-8 items-center gap-2.5 rounded-lg px-2.5 text-[13px] transition-colors",
                    active
                      ? "bg-surface-2 font-medium text-fg shadow-[inset_0_0_0_1px_var(--c-line)]"
                      : "text-muted hover:bg-surface-2/60 hover:text-fg",
                  )}
                >
                  <Icon className={cn("size-4", active ? "text-accent" : "text-faint group-hover:text-muted")} />
                  <span className="flex-1">{n.label}</span>
                  {n.id === "live" && live && liveCount > 0 ? (
                    <span className="flex items-center gap-1.5 text-[11px] text-faint tabular">
                      <StatusDot state="ok" pulse />
                    </span>
                  ) : (
                    <span className="text-[11px] text-faint opacity-0 transition-opacity group-hover:opacity-100">
                      {modKey === "⌘" ? "⌘" : "Ctrl+"}
                      {i + 1}
                    </span>
                  )}
                </a>
              </li>
            );
          })}
        </ul>
      </nav>

      <div className="space-y-2 border-t border-line p-3">
        <div className="flex items-center gap-2 rounded-lg px-2 py-1.5">
          <StatusDot state={online ? "ok" : status.isLoading ? "idle" : "error"} pulse={online} />
          <div className="min-w-0 flex-1 leading-tight">
            <p className="truncate text-[12px] font-medium text-fg">
              {account
                ? account.username
                : online
                  ? viewer
                    ? "Hub online"
                    : "Router running"
                  : status.isLoading
                    ? "Connecting…"
                    : "Router offline"}
            </p>
            <p className="truncate font-mono text-[11px] text-faint">
              {account
                ? account.role === "owner"
                  ? "owner account"
                  : "basic account"
                : viewer
                  ? "read-only link"
                  : status.data?.host
                    ? `${status.data.host}:${status.data.port}`
                    : "127.0.0.1:31391"}
            </p>
          </div>
          <SignOutButton />
          <ThemeButton />
        </div>
      </div>
    </aside>
  );
}

/** Phone layout: compact top bar + bottom tab bar (replaces the sidebar below `md`). */
export function MobileTopBar({ live }: { live: boolean }) {
  const viewer = useIsViewer();
  const role = useRole();
  const status = useStatus();
  return (
    <header className="sticky top-0 z-30 flex h-13 shrink-0 items-center gap-2.5 border-b border-line bg-bg/85 px-4 backdrop-blur md:hidden">
      <Logo className="size-7 rounded-[8px]" />
      <span className="text-[14px] font-semibold tracking-[-0.01em]">9AIHub</span>
      {viewer && <ViewOnlyBadge />}
      <PublicBadge />
      <span className="ml-auto flex items-center gap-1">
        {role === "user" ? (
          <span className="mr-1 truncate text-[11.5px] text-faint">{currentSession()?.user.username}</span>
        ) : (
          <span className="mr-1 flex items-center gap-1.5 text-[11.5px] text-faint" aria-live="polite">
            <StatusDot state={status.isSuccess ? "ok" : status.isLoading ? "idle" : "error"} pulse={live} />
            {status.isSuccess ? (live ? "Live" : "Online") : status.isLoading ? "…" : "Offline"}
          </span>
        )}
        <SignOutButton />
        <ThemeButton />
      </span>
    </header>
  );
}

export function MobileNav({ items, route }: { items: NavItem[]; route: Route }) {
  // Keep the bar to five tabs; the rest stay reachable from the palette.
  const tabs = items.length <= 5 ? items : items.filter((n) => n.id !== "chat").slice(0, 5);
  return (
    <nav
      aria-label="Main"
      className="fixed inset-x-0 bottom-0 z-30 border-t border-line bg-surface/90 pb-[env(safe-area-inset-bottom)] backdrop-blur md:hidden"
    >
      <ul className="mx-auto flex max-w-md">
        {tabs.map((n) => {
          const active = route === n.id;
          const Icon = n.icon;
          return (
            <li key={n.id} className="flex-1">
              <a
                href={`#/${n.id}`}
                onClick={(e) => {
                  e.preventDefault();
                  navigate(n.id);
                }}
                aria-current={active ? "page" : undefined}
                className={cn(
                  "flex h-14 flex-col items-center justify-center gap-1 text-[10.5px] font-medium transition-colors",
                  active ? "text-accent" : "text-faint hover:text-fg",
                )}
              >
                <span
                  className={cn(
                    "grid h-6 w-11 place-items-center rounded-full transition-colors",
                    active && "bg-accent-soft",
                  )}
                >
                  <Icon className="size-[18px]" />
                </span>
                <span className="max-w-[72px] truncate">
                  {n.label.replace("Provider health", "Health").replace("Connect tools", "Connect").replace("My usage", "Usage")}
                </span>
              </a>
            </li>
          );
        })}
      </ul>
    </nav>
  );
}
