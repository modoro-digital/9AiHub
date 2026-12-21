import { useEffect, useState } from "react";
import { Sidebar, NAV } from "./components/Sidebar";
import { CommandPalette } from "./components/CommandPalette";
import { navigate, useRoute } from "./lib/router";
import { useHubEvents, useRequests } from "./lib/queries";
import { OverviewPage } from "./pages/Overview";
import { LivePage } from "./pages/Live";
import { ProvidersPage } from "./pages/Providers";
import { ProfilesPage } from "./pages/Profiles";
import { ConnectPage } from "./pages/Connect";
import { SettingsPage } from "./pages/Settings";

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
      if (mod && !e.shiftKey && !e.altKey && /^[1-6]$/.test(e.key)) {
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
      <main className="min-w-0 flex-1 overflow-y-auto" id="main">
        <div key={route} className="mx-auto w-full max-w-[1180px] animate-fade-in px-8 py-7">
          {route === "overview" && <OverviewPage requests={requests} />}
          {route === "live" && <LivePage requests={requests} live={live} />}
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
