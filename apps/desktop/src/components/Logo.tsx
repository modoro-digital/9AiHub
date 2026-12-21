import { useId } from "react";

/** The 9AIHub mark. The gradient id is per instance: a hidden copy (e.g. the
 *  collapsed sidebar on phones) must not break the visible one. */
export function Logo({ className }: { className?: string }) {
  const id = `lg9-${useId().replace(/:/g, "")}`;
  return (
    <svg viewBox="0 0 64 64" className={className} aria-hidden>
      <defs>
        <linearGradient id={id} x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stopColor="#9d8ff8" />
          <stop offset="1" stopColor="#5b45e0" />
        </linearGradient>
      </defs>
      <rect width="64" height="64" rx="15" fill={`url(#${id})`} />
      <rect x="0.5" y="0.5" width="63" height="63" rx="14.5" fill="none" stroke="white" strokeOpacity=".18" />
      <text
        x="32"
        y="45.5"
        textAnchor="middle"
        fontFamily="Inter, ui-sans-serif, system-ui, sans-serif"
        fontSize="38"
        fontWeight="700"
        fill="#fff"
      >
        9
      </text>
    </svg>
  );
}
