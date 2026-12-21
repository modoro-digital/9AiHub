import { lazy, Suspense, useEffect, useState } from "react";
import { Sidebar, NAV } from "./components/Sidebar";
import { CommandPalette } from "./components/CommandPalette";
import { navigate, useRoute } from "./lib/router";
import { useHubEvents, useRequests } from "./lib/queries";
import { OverviewPage } from "./pages/Overview";
import { LivePage } from "./pages/Live";
import { UsagePage } from "./pages/Usage";
import { ProvidersPage } from "./pages/Providers";
import { ProfilesPage } from "./pages/Profiles";
import { ConnectPage } from "./pages/Connect";
import { SettingsPage } from "./pages/Settings";

// Chat pulls in markdown + syntax highlighting: keep it out of the main bundle.
const ChatPage = lazy(() => import("./pages/Chat").then((m) => ({ default: m.ChatPage })));

export function App() {
  const route = useRoute();
  const [palette, setPalette] = useState(false);
  const { live } = useHubEvents();
  const requests = useRequests(live);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const mod = e.metaKey || e.ctrlKey;
      if (mod && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setPalette((p) => !p);
        return;
      }
      if (mod && !e.shiftKey && !e.altKey && /^[1-9]$/.test(e.key) && Number(e.key) <= NAV.length) {
        e.preventDefault();
        navigate(NAV[Number(e.key) - 1].id);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  useEffect(() => {
    const label = NAV.find((n) => n.id === route)?.label;
    document.title = label ? `${label} · 9AIHub` : "9AIHub";
  }, [route]);

  return (
    <div className="flex h-full overflow-hidden">
      <Sidebar
        route={route}
        live={live}
        liveCount={requests.data?.length ?? 0}
        onOpenPalette={() => setPalette(true)}
      />
      <main className={route === "chat" ? "min-w-0 flex-1 overflow-hidden" : "min-w-0 flex-1 overflow-y-auto"} id="main">
        {route === "chat" && (
          <Suspense fallback={null}>
            <ChatPage />
          </Suspense>
        )}
        <div key={route} hidden={route === "chat"} className="mx-auto w-full max-w-[1180px] animate-fade-in px-8 py-7">
          {route === "overview" && <OverviewPage requests={requests} />}
          {route === "live" && <LivePage requests={requests} live={live} />}
          {route === "usage" && <UsagePage />}
          {route === "providers" && <ProvidersPage />}
          {route === "profiles" && <ProfilesPage />}
          {route === "connect" && <ConnectPage />}
          {route === "settings" && <SettingsPage />}
        </div>
      </main>
      <CommandPalette open={palette} onClose={() => setPalette(false)} />
    </div>
  );
}
