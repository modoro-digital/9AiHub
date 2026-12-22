// Live topology: tools (left) → 9AIHub (centre) → providers (right).
// Edge thickness follows traffic in the window; every `flow` event sends a
// comet along client → hub → provider (violet ok, amber fallback, red error).
// Pure SVG + DOM, animated with requestAnimationFrame outside React renders.
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type ReactNode } from "react";
import { useClients, useProviders, useTopology } from "@/lib/queries";
import { useFlow } from "@/lib/flow";
import type { FlowEvent, TopoNode, Topology } from "@/lib/types";
import { fmtCompact } from "@/lib/format";
import { cn } from "@/lib/utils";
import { ProviderLogo } from "@/components/common";
import { Logo } from "@/components/Logo";
import { Skeleton } from "@/components/ui/primitives";
import { ToolLogo, toolName, useProviderNames } from "./shared";

const MAX_SIDE = 6;
const ROW_H = 58;
const CARD_H = 46;
const HUB = 30; // hub half-size
const SEG_MS = 780;
const TAIL = [0, 0.035, 0.07, 0.105];

type Side = { key: string; requests: number; errors: number; fallbacks: number; last: number; models: Map<string, number> };

function usePrefersReducedMotion(): boolean {
  const [r, setR] = useState(() => typeof window !== "undefined" && window.matchMedia?.("(prefers-reduced-motion: reduce)").matches);
  useEffect(() => {
    const mq = window.matchMedia?.("(prefers-reduced-motion: reduce)");
    if (!mq) return;
    const on = () => setR(mq.matches);
    mq.addEventListener("change", on);
    return () => mq.removeEventListener("change", on);
  }, []);
  return !!r;
}

function fromTopo(nodes: TopoNode[], kind: "client" | "provider"): Map<string, Side> {
  const m = new Map<string, Side>();
  for (const n of nodes)
    if (n.kind === kind)
      m.set(n.key, {
        key: n.key,
        requests: n.requests,
        errors: n.errors,
        fallbacks: n.fallbacks,
        last: n.last_seen_ms,
        models: new Map((n.models ?? []).map((x) => [x.model, x.requests])),
      });
  return m;
}

function bump(m: Map<string, Side>, key: string, f: FlowEvent, model?: string | null) {
  const s = m.get(key) ?? { key, requests: 0, errors: 0, fallbacks: 0, last: 0, models: new Map() };
  s.requests += 1;
  if (!f.ok) s.errors += 1;
  if (f.fallback) s.fallbacks += 1;
  s.last = Math.max(s.last, f.ts_ms);
  if (model) s.models.set(model, (s.models.get(model) ?? 0) + 1);
  m.set(key, s);
}

const busiest = (a: Side, b: Side) => b.requests - a.requests || b.last - a.last || a.key.localeCompare(b.key);

function cssVar(el: Element, name: string, fallback: string): string {
  return getComputedStyle(el).getPropertyValue(name).trim() || fallback;
}

export function LiveFlow({ className }: { className?: string }) {
  const topo = useTopology("15m");
  const clientsQ = useClients();
  const providersQ = useProviders();
  const names = useProviderNames();
  const reduced = usePrefersReducedMotion();
  const clientNames = useMemo(() => new Map((clientsQ.data ?? []).map((c) => [c.id, c.name])), [clientsQ.data]);

  const wrapRef = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(720);
  useLayoutEffect(() => {
    const el = wrapRef.current;
    if (!el) return;
    setWidth(el.clientWidth);
    const ro = new ResizeObserver(() => setWidth(el.clientWidth));
    ro.observe(el);
    return () => ro.disconnect();
    // Re-attach once the skeleton is replaced by the graph.
  }, [topo.isLoading]);

  // Flows newer than the last topology snapshot, merged in live.
  const [recent, setRecent] = useState<FlowEvent[]>([]);
  const generated = topo.data?.generated_ms ?? 0;
  const live = useMemo(() => recent.filter((f) => f.ts_ms > generated), [recent, generated]);

  const graph = useMemo(() => {
    const t: Topology | undefined = topo.data;
    const clients = fromTopo(t?.nodes ?? [], "client");
    const providers = fromTopo(t?.nodes ?? [], "provider");
    let total = t?.nodes.find((n) => n.kind === "hub")?.requests ?? 0;
    for (const f of live) {
      total += 1;
      bump(clients, f.client, f);
      if (f.provider) bump(providers, f.provider, f, f.model);
    }
    // Idle but configured: connected tools and providers with an enabled key.
    for (const c of clientsQ.data ?? []) if (c.connected && !clients.has(c.id)) clients.set(c.id, { key: c.id, requests: 0, errors: 0, fallbacks: 0, last: 0, models: new Map() });
    for (const p of providersQ.data ?? [])
      if (p.accounts.some((a) => a.enabled) && !providers.has(p.id))
        providers.set(p.id, { key: p.id, requests: 0, errors: 0, fallbacks: 0, last: 0, models: new Map() });
    const cl = [...clients.values()].sort(busiest);
    const pr = [...providers.values()].sort(busiest);
    return {
      total,
      clients: cl.slice(0, MAX_SIDE),
      providers: pr.slice(0, MAX_SIDE),
      moreClients: Math.max(0, cl.length - MAX_SIDE),
      moreProviders: Math.max(0, pr.length - MAX_SIDE),
    };
  }, [topo.data, live, clientsQ.data, providersQ.data]);

  const rows = Math.max(4, graph.clients.length, graph.providers.length);
  const H = rows * ROW_H + 8;
  // Phones: shrink the side cards so both columns and the hub fit.
  const cardW = Math.round(Math.min(208, Math.max(Math.min(148, (width - HUB * 2 - 28) / 2), width * 0.25)));
  const hx = width / 2;
  const hy = H / 2;
  const yAt = (i: number, n: number) => (n <= 0 ? hy : hy + (i - (n - 1) / 2) * ROW_H);
  const maxReq = Math.max(1, ...graph.clients.map((c) => c.requests), ...graph.providers.map((p) => p.requests));
  const strokeW = (req: number) => (req > 0 ? 1.25 + 5.5 * Math.sqrt(req / maxReq) : 1);

  const clientPath = (i: number) => {
    const y = yAt(i, graph.clients.length);
    const x0 = cardW;
    const x1 = hx - HUB - 4;
    const dx = (x1 - x0) * 0.55;
    return `M${x0},${y} C${x0 + dx},${y} ${x1 - dx},${hy} ${x1},${hy}`;
  };
  const providerPath = (i: number) => {
    const y = yAt(i, graph.providers.length);
    const x0 = hx + HUB + 4;
    const x1 = width - cardW;
    const dx = (x1 - x0) * 0.55;
    return `M${x0},${hy} C${x0 + dx},${hy} ${x1 - dx},${y} ${x1},${y}`;
  };

  // ---- particles
  const pathRefs = useRef(new Map<string, SVGPathElement>());
  const nodeRefs = useRef(new Map<string, HTMLElement>());
  const layerRef = useRef<SVGGElement>(null);
  const hubRingRef = useRef<SVGCircleElement>(null);
  type Particle = {
    g: SVGGElement;
    segs: { path: SVGPathElement; len: number; end: string }[];
    start: number;
    color: string;
    /** Segments whose target node has been pulsed. */
    hit: number;
  };
  const particles = useRef<Particle[]>([]);
  const raf = useRef<number | null>(null);

  const pulse = useCallback(
    (id: string, color: string) => {
      const el = nodeRefs.current.get(id);
      if (!el?.animate) return;
      if (reduced) {
        el.animate([{ borderColor: color }, { borderColor: "var(--c-line)" }], { duration: 900, easing: "ease-out" });
        return;
      }
      el.animate(
        [
          { boxShadow: `0 0 0 0 color-mix(in oklab, ${color} 55%, transparent)`, borderColor: color },
          { boxShadow: `0 0 0 7px color-mix(in oklab, ${color} 0%, transparent)`, borderColor: "var(--c-line)" },
        ],
        { duration: 700, easing: "cubic-bezier(0.2, 0.7, 0.3, 1)" },
      );
    },
    [reduced],
  );

  const frame = useCallback(
    (now: number) => {
      const ps = particles.current;
      for (let i = ps.length - 1; i >= 0; i--) {
        const p = ps[i];
        const t = Math.max(0, (now - p.start) / SEG_MS);
        const seg = Math.floor(t);
        while (p.hit < Math.min(seg, p.segs.length)) pulse(p.segs[p.hit++].end, p.color);
        if (seg >= p.segs.length) {
          p.g.remove();
          ps.splice(i, 1);
          continue;
        }
        const s = p.segs[seg];
        const circles = p.g.childNodes;
        TAIL.forEach((lag, k) => {
          const f = Math.max(0, Math.min(1, t - seg - lag));
          const e = f < 0.5 ? 2 * f * f : 1 - (-2 * f + 2) ** 2 / 2;
          const pt = s.path.getPointAtLength(s.len * e);
          const x = pt.x.toFixed(1);
          const y = pt.y.toFixed(1);
          const c = circles[k + 1] as SVGCircleElement | undefined;
          c?.setAttribute("cx", x);
          c?.setAttribute("cy", y);
          if (k === 0) {
            const halo = circles[0] as SVGCircleElement;
            halo.setAttribute("cx", x);
            halo.setAttribute("cy", y);
          }
        });
      }
      raf.current = ps.length ? requestAnimationFrame(frame) : null;
    },
    [pulse],
  );

  useEffect(
    () => () => {
      if (raf.current) cancelAnimationFrame(raf.current);
      for (const p of particles.current) p.g.remove();
      particles.current = [];
    },
    [],
  );

  const spawn = useCallback(
    (f: FlowEvent) => {
      const root = wrapRef.current;
      const layer = layerRef.current;
      if (!root || !layer) return;
      const color = !f.ok
        ? cssVar(root, "--c-bad", "#eb6263")
        : f.fallback
          ? cssVar(root, "--c-warn", "#fbb315")
          : cssVar(root, "--c-accent", "#8572f4");
      const cPath = pathRefs.current.get(`client:${f.client}`);
      const pPath = f.provider ? pathRefs.current.get(`provider:${f.provider}`) : undefined;
      const segs: Particle["segs"] = [];
      if (cPath) segs.push({ path: cPath, len: cPath.getTotalLength(), end: "hub" });
      // Failed requests stop at the hub unless the provider answered (4xx).
      if (pPath && (f.ok || f.status < 500)) segs.push({ path: pPath, len: pPath.getTotalLength(), end: `provider:${f.provider}` });
      if (reduced || !segs.length) {
        pulse(segs[segs.length - 1]?.end ?? "hub", color);
        return;
      }
      const ns = "http://www.w3.org/2000/svg";
      const g = document.createElementNS(ns, "g");
      const halo = document.createElementNS(ns, "circle");
      halo.setAttribute("r", "9");
      halo.setAttribute("fill", color);
      halo.setAttribute("opacity", "0.16");
      g.appendChild(halo);
      TAIL.forEach((_, k) => {
        const c = document.createElementNS(ns, "circle");
        c.setAttribute("r", String(3.4 - k * 0.7));
        c.setAttribute("fill", color);
        c.setAttribute("opacity", String(1 - k * 0.26));
        g.appendChild(c);
      });
      // Off-canvas until the first frame positions it.
      for (const c of Array.from(g.childNodes)) (c as SVGCircleElement).setAttribute("cx", "-50");
      layer.appendChild(g);
      particles.current.push({ g, segs, start: performance.now(), color, hit: 0 });
      if (particles.current.length > 40) particles.current.shift()?.g.remove();
      if (raf.current == null) raf.current = requestAnimationFrame(frame);
      const ring = hubRingRef.current;
      ring?.animate?.(
        [
          { r: String(HUB + 2), opacity: 0.6 },
          { r: String(HUB + 16), opacity: 0 },
        ],
        { duration: 900, delay: segs.length > 1 ? SEG_MS : 0, easing: "ease-out" },
      );
    },
    [frame, pulse, reduced],
  );

  useFlow((f) => {
    setRecent((prev) => [...prev.filter((x) => x.ts_ms > generated), f].slice(-400));
    // Wait a frame so a brand-new node's edge exists before animating along it.
    requestAnimationFrame(() => spawn(f));
  });

  const now = Date.now();
  const perMin = live.filter((f) => now - f.ts_ms < 60_000).length;

  if (topo.isLoading) return <Skeleton className={cn("h-[260px] w-full", className)} />;

  const empty = graph.clients.length === 0 && graph.providers.length === 0;

  return (
    <div ref={wrapRef} className={cn("relative w-full select-none", className)} style={{ height: H }}>
      <svg className="absolute inset-0 overflow-visible" width={width} height={H} aria-hidden>
        <defs>
          <linearGradient id="lf-in" x1="0" x2="1">
            <stop offset="0%" stopColor="var(--c-accent)" stopOpacity={0.05} />
            <stop offset="100%" stopColor="var(--c-accent)" stopOpacity={0.5} />
          </linearGradient>
          <linearGradient id="lf-out" x1="0" x2="1">
            <stop offset="0%" stopColor="var(--c-accent)" stopOpacity={0.5} />
            <stop offset="100%" stopColor="var(--c-accent)" stopOpacity={0.05} />
          </linearGradient>
          <radialGradient id="lf-hub-glow">
            <stop offset="0%" stopColor="var(--c-accent)" stopOpacity={0.28} />
            <stop offset="100%" stopColor="var(--c-accent)" stopOpacity={0} />
          </radialGradient>
        </defs>
        <circle cx={hx} cy={hy} r={HUB * 3.2} fill="url(#lf-hub-glow)" />
        {graph.clients.map((c, i) => (
          <Edge
            key={`c-${c.key}`}
            d={clientPath(i)}
            w={strokeW(c.requests)}
            grad="lf-in"
            active={c.requests > 0}
            pathRef={(el) => {
              if (el) pathRefs.current.set(`client:${c.key}`, el);
              else pathRefs.current.delete(`client:${c.key}`);
            }}
          />
        ))}
        {graph.providers.map((p, i) => (
          <Edge
            key={`p-${p.key}`}
            d={providerPath(i)}
            w={strokeW(p.requests)}
            grad="lf-out"
            active={p.requests > 0}
            pathRef={(el) => {
              if (el) pathRefs.current.set(`provider:${p.key}`, el);
              else pathRefs.current.delete(`provider:${p.key}`);
            }}
          />
        ))}
        <circle ref={hubRingRef} cx={hx} cy={hy} r={HUB + 2} fill="none" stroke="var(--c-accent)" strokeWidth={1.5} opacity={0} />
        <g ref={layerRef} />
      </svg>

      {graph.clients.map((c, i) => (
        <NodeCard
          key={c.key}
          refCb={(el) => (el ? nodeRefs.current.set(`client:${c.key}`, el) : nodeRefs.current.delete(`client:${c.key}`))}
          style={{ left: 0, top: yAt(i, graph.clients.length) - CARD_H / 2, width: cardW }}
          logo={<ToolLogo id={c.key} size={26} />}
          title={clientNames.get(c.key) ?? toolName(c.key)}
          sub={c.requests ? `${fmtCompact(c.requests)} req${c.errors ? ` · ${c.errors} err` : ""}` : "Connected · idle"}
          idle={c.requests === 0}
          errors={c.errors}
        />
      ))}
      {graph.providers.map((p, i) => {
        const top = [...p.models.entries()].sort((a, b) => b[1] - a[1])[0]?.[0];
        return (
          <NodeCard
            key={p.key}
            align="right"
            refCb={(el) => (el ? nodeRefs.current.set(`provider:${p.key}`, el) : nodeRefs.current.delete(`provider:${p.key}`))}
            style={{ left: width - cardW, top: yAt(i, graph.providers.length) - CARD_H / 2, width: cardW }}
            logo={<ProviderLogo id={p.key} name={names(p.key)} size={26} />}
            title={names(p.key)}
            sub={top ? top.replace(/^.*\//, "") : p.requests ? "" : "Ready · idle"}
            mono={!!top}
            count={p.requests ? fmtCompact(p.requests) : undefined}
            idle={p.requests === 0}
            errors={p.errors}
          />
        );
      })}

      {/* Hub */}
      <div
        ref={(el) => {
          if (el) nodeRefs.current.set("hub", el);
          else nodeRefs.current.delete("hub");
        }}
        className="absolute grid place-items-center rounded-[18px] border border-transparent"
        style={{ left: hx - HUB, top: hy - HUB, width: HUB * 2, height: HUB * 2 }}
      >
        <Logo large className="size-full rounded-[18px] shadow-[0_8px_28px_-8px_rgb(109_85_240/0.75)]" />
      </div>
      <div className="pointer-events-none absolute text-center" style={{ left: hx - 80, top: hy + HUB + 8, width: 160 }}>
        <p className="text-[12px] font-semibold tracking-[-0.01em] text-fg">9AIHub</p>
        <p className="text-[11px] text-faint tabular">
          {fmtCompact(graph.total)} req · {perMin}/min
        </p>
      </div>

      {(graph.moreClients > 0 || graph.moreProviders > 0) && (
        <div className="pointer-events-none absolute bottom-0 flex w-full justify-between text-[11px] text-faint">
          <span>{graph.moreClients > 0 ? `+${graph.moreClients} more tools` : ""}</span>
          <span>{graph.moreProviders > 0 ? `+${graph.moreProviders} more providers` : ""}</span>
        </div>
      )}
      {empty && (
        <div className="absolute inset-x-0 bottom-3 text-center text-[12px] text-faint">
          Waiting for traffic. Requests from your tools will flow through here.
        </div>
      )}
    </div>
  );
}

function Edge({
  d,
  w,
  grad,
  active,
  pathRef,
}: {
  d: string;
  w: number;
  grad: string;
  active: boolean;
  pathRef: (el: SVGPathElement | null) => void;
}) {
  return (
    <g>
      <path
        ref={pathRef}
        d={d}
        fill="none"
        stroke="var(--c-line-strong)"
        strokeWidth={w}
        strokeLinecap="round"
        strokeDasharray={active ? undefined : "2 4"}
        className="transition-[stroke-width] duration-500"
      />
      {active && <path d={d} fill="none" stroke={`url(#${grad})`} strokeWidth={w} strokeLinecap="round" className="transition-[stroke-width] duration-500" />}
    </g>
  );
}

function NodeCard({
  style,
  logo,
  title,
  sub,
  count,
  idle,
  errors,
  align,
  mono,
  refCb,
}: {
  style: CSSProperties;
  logo: ReactNode;
  title: string;
  sub: string;
  count?: string;
  idle?: boolean;
  errors?: number;
  align?: "right";
  mono?: boolean;
  refCb: (el: HTMLElement | null) => void;
}) {
  return (
    <div
      ref={(el) => {
        refCb(el);
      }}
      className={cn(
        "absolute flex items-center gap-2.5 rounded-xl border border-line bg-surface px-2.5 shadow-[0_1px_2px_rgb(0_0_0/0.06)] transition-[top,left,opacity] duration-500",
        "dark:bg-[linear-gradient(180deg,rgb(255_255_255/0.035),rgb(255_255_255/0.01))] dark:bg-surface",
        idle && "opacity-60",
        align === "right" && "flex-row",
      )}
      style={{ ...style, height: CARD_H }}
      title={title}
    >
      {logo}
      <div className="min-w-0 flex-1 leading-tight">
        <p className="truncate text-[12.5px] font-medium text-fg">{title}</p>
        <p className={cn("truncate text-[11px] text-faint", mono && "font-mono text-[10.5px]")}>{sub}</p>
      </div>
      {count && (
        <span className="flex shrink-0 flex-col items-end leading-tight">
          <span className="text-[12px] font-medium text-fg tabular">{count}</span>
          {errors ? <span className="text-[10.5px] text-bad tabular">{errors} err</span> : <span className="text-[10.5px] text-faint">req</span>}
        </span>
      )}
    </div>
  );
}
