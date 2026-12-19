import { cn } from "../../lib/utils";

/**
 * Freefall mark: an inverted free-falling figure with cyan motion lines, on an
 * obsidian rounded square. Pure SVG so it stays crisp at 14–512 px.
 */
export function LogoMark({ className, title = "Freefall" }: { className?: string; title?: string }) {
  return (
    <svg viewBox="0 0 64 64" className={cn("h-6 w-6 shrink-0", className)} role="img" aria-label={title}>
      <rect width="64" height="64" rx="16" fill="#0B0D10" />
      <rect x="0.5" y="0.5" width="63" height="63" rx="15.5" fill="none" stroke="rgba(255,255,255,0.08)" />
      <g stroke="#22D3EE" strokeLinecap="round">
        <line x1="21" y1="11" x2="21" y2="27" strokeWidth="1.8" />
        <line x1="43" y1="11" x2="43" y2="27" strokeWidth="1.8" />
        <line x1="17.5" y1="15" x2="17.5" y2="24" strokeWidth="1.4" opacity="0.55" />
        <line x1="46.5" y1="15" x2="46.5" y2="24" strokeWidth="1.4" opacity="0.55" />
      </g>
      <g stroke="#E8ECF2" strokeLinecap="round" strokeLinejoin="round" fill="none">
        <path d="M30 9.5 L30.9 28" strokeWidth="3.2" />
        <path d="M34 9.5 L33.1 28" strokeWidth="3.2" />
        <path d="M32 28 L32 40" strokeWidth="6.4" />
        <path d="M29.2 37.5 L23 29" strokeWidth="2.4" />
        <path d="M34.8 37.5 L41 29" strokeWidth="2.4" />
      </g>
      <circle cx="32" cy="46" r="3.6" fill="#E8ECF2" />
    </svg>
  );
}

export function Wordmark({ className }: { className?: string }) {
  return (
    <span className={cn("inline-flex items-center gap-2", className)}>
      <LogoMark />
      <span className="text-[13px] font-semibold tracking-[0.14em] text-fg">FREEFALL</span>
    </span>
  );
}
