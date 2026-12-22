import { lazy, Suspense, useEffect, useMemo, useState } from "react";
import { Sidebar, MobileNav, MobileTopBar, navFor } from "./components/Sidebar";
import { CommandPalette } from "./components/CommandPalette";
import { navigate, useRoute } from "./lib/router";
import { useHubEvents, useRequests, useServerMode } from "./lib/queries";
import { useRole } from "./lib/session";
import { OverviewPage } from "./pages/Overview";
import { LivePage } from "./pages/Live";
import { UsagePage } from "./pages/Usage";
import { ProvidersPage } from "./pages/Providers";
import { ProviderHealthPage } from "./pages/ProviderHealth";
import { ProfilesPage } from "./pages/Profiles";
import { CombosPage } from "./pages/Combos";
import { QuotaPage } from "./pages/Quota";
import { ConnectPage } from "./pages/Connect";
import { SettingsPage } from "./pages/Settings";
import { KeysPage } from "./pages/Keys";
import { UsersPage } from "./pages/Users";
import { AuditPage } from "./pages/Audit";
import { MePage } from "./pages/Me";

// Chat pulls in markdown + syntax highlighting: keep it out of the main bundle.
const ChatPage = lazy(() => import("./pages/Chat").then((m) => ({ default: m.ChatPage })));

export function App() {
  const role = useRole();
  const viewer = role === "viewer";
  const serverMode = useServerMode();
  const nav = useMemo(() => navFor(role, serverMode), [role, serverMode]);
  const raw = useRoute();
  // Viewers and basic accounts never render admin pages, even from a typed URL.
  const route = nav.some((n) => n.id === raw) ? raw : nav[0].id;
  const [palette, setPalette] = useState(false);
  // Basic accounts only reach `/api/me*`: no hub-wide event stream.
  const { live } = useHubEvents(role !== "user");
  const requests = useRequests(live);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const mod = e.metaKey || e.ctrlKey;
      if (mod && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setPalette((p) => !p);
        return;
      }
      if (mod && !e.shiftKey && !e.altKey && /^[1-9]$/.test(e.key) && Number(e.key) <= nav.length) {
        e.preventDefault();
        navigate(nav[Number(e.key) - 1].id);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [nav]);

  useEffect(() => {
    const label = nav.find((n) => n.id === route)?.label;
    const suffix = viewer ? "9AIHub (view only)" : "9AIHub";
    document.title = label ? `${label} · ${suffix}` : suffix;
  }, [route, nav, viewer]);

  return (
    <div className="flex h-full overflow-hidden">
      <Sidebar
        items={nav}
        route={route}
        live={live}
        liveCount={requests.data?.length ?? 0}
        onOpenPalette={() => setPalette(true)}
      />
      <main
        className={
          route === "chat"
            ? "flex min-w-0 flex-1 flex-col overflow-hidden"
            : "flex min-w-0 flex-1 flex-col overflow-y-auto"
        }
        id="main"
      >
        <MobileTopBar live={live} />
        {route === "chat" && (
          <div className="min-h-0 flex-1">
            <Suspense fallback={null}>
              <ChatPage />
            </Suspense>
          </div>
        )}
        <div
          key={route}
          hidden={route === "chat"}
          className="mx-auto w-full max-w-[1180px] animate-fade-in px-4 pt-5 pb-24 sm:px-6 md:px-8 md:py-7"
        >
          {route === "overview" && <OverviewPage requests={requests} />}
          {route === "live" && <LivePage requests={requests} live={live} />}
          {route === "usage" && <UsagePage />}
          {route === "providers" && (viewer ? <ProviderHealthPage /> : <ProvidersPage />)}
          {route === "profiles" && <ProfilesPage />}
          {route === "combos" && <CombosPage />}
          {route === "quota" && <QuotaPage />}
          {route === "connect" && <ConnectPage />}
          {route === "settings" && <SettingsPage />}
          {route === "keys" && <KeysPage />}
          {route === "users" && <UsersPage />}
          {route === "audit" && <AuditPage />}
          {route === "me" && <MePage />}
        </div>
      </main>
      <MobileNav items={nav} route={route} />
      <CommandPalette items={nav} open={palette} onClose={() => setPalette(false)} />
    </div>
  );
}
