import { clientIcon, monogram } from "@/lib/providerIcons";
import { cn } from "@/lib/utils";

/** Short marks for tools without a published logo in our icon set. */
const MARK: Record<string, string> = { droid: "FD", continue: "Co", zed: "Z", crush: "Cr", aider: "Ai" };

export function ClientLogo({ id, name, size = 40, className }: { id: string; name: string; size?: number; className?: string }) {
  const svg = clientIcon(id);
  const radius = Math.round(size * 0.27);
  if (!svg) {
    const { text, hue } = monogram(id, name);
    return (
      <span
        aria-hidden
        className={cn("grid shrink-0 place-items-center font-semibold tracking-tight text-white select-none", className)}
        style={{
          width: size,
          height: size,
          borderRadius: radius,
          fontSize: Math.max(10, Math.round(size * 0.34)),
          background: `linear-gradient(150deg, oklch(0.62 0.12 ${hue}), oklch(0.44 0.11 ${hue}))`,
          boxShadow: "inset 0 1px 0 rgb(255 255 255 / 0.18), 0 1px 2px rgb(0 0 0 / 0.25)",
        }}
      >
        {MARK[id] ?? text}
      </span>
    );
  }
  return (
    <span
      aria-hidden
      className={cn(
        "grid shrink-0 place-items-center border border-line bg-surface-2 text-fg [&>svg]:size-[58%]",
        "dark:border-white/[0.08] dark:bg-gradient-to-b dark:from-white/[0.09] dark:to-white/[0.03]",
        className,
      )}
      style={{ width: size, height: size, borderRadius: radius }}
      dangerouslySetInnerHTML={{ __html: svg }}
    />
  );
}
