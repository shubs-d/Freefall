import type { HTMLAttributes, ReactNode } from "react";
import { cn } from "../../lib/utils";

/* ---------------------------------- Kbd ---------------------------------- */
export function Kbd({ children, className }: { children: ReactNode; className?: string }) {
  return (
    <kbd
      className={cn(
        "inline-flex h-5 min-w-5 items-center justify-center rounded-[5px] border border-line bg-fg/[0.04] px-1.5 font-mono text-[10.5px] font-medium leading-none text-fg-muted shadow-[inset_0_-1px_0_var(--ff-line)]",
        className
      )}
    >
      {children}
    </kbd>
  );
}

/** Renders "Ctrl+Shift+Space" as individual keycaps. */
export function Hotkey({ combo, className }: { combo: string; className?: string }) {
  const parts = combo.includes(" ") && !combo.includes("+") ? combo.split(" ") : combo.split("+");
  return (
    <span className={cn("inline-flex items-center gap-0.5", className)} aria-label={combo}>
      {parts.map((p, i) => (
        <Kbd key={`${p}-${i}`}>{p}</Kbd>
      ))}
    </span>
  );
}

/* --------------------------------- Badge --------------------------------- */
type Tone = "neutral" | "accent" | "success" | "warning" | "danger";

const toneClass: Record<Tone, string> = {
  neutral: "border-line bg-fg/[0.04] text-fg-muted",
  accent: "border-accent/25 bg-accent/10 text-accent-ink",
  success: "border-success/25 bg-success/10 text-success",
  warning: "border-warning/30 bg-warning/10 text-warning",
  danger: "border-danger/30 bg-danger/10 text-danger"
};

export function Badge({
  tone = "neutral",
  className,
  mono,
  ...props
}: HTMLAttributes<HTMLSpanElement> & { tone?: Tone; mono?: boolean }) {
  return (
    <span
      className={cn(
        "inline-flex h-5 items-center gap-1 whitespace-nowrap rounded-md border px-1.5 text-2xs font-medium",
        mono && "font-mono",
        toneClass[tone],
        className
      )}
      {...props}
    />
  );
}

/* ------------------------------- Status dot ------------------------------ */
const dotTone: Record<Tone, string> = {
  neutral: "bg-fg-subtle",
  accent: "bg-accent",
  success: "bg-success",
  warning: "bg-warning",
  danger: "bg-danger"
};

export function StatusDot({
  tone = "neutral",
  pulse,
  slow,
  className
}: {
  tone?: Tone;
  pulse?: boolean;
  slow?: boolean;
  className?: string;
}) {
  return (
    <span className={cn("relative inline-flex h-2 w-2 shrink-0", className)} aria-hidden>
      {pulse && (
        <span
          className={cn(
            "absolute inset-0 rounded-full",
            dotTone[tone],
            slow ? "animate-ff-pulse-slow" : "animate-ff-pulse"
          )}
        />
      )}
      <span className={cn("relative inline-flex h-2 w-2 rounded-full", dotTone[tone])} />
    </span>
  );
}

/* ------------------------------ Section card ----------------------------- */
export function Section({
  title,
  description,
  action,
  children,
  className
}: {
  title: string;
  description?: string;
  action?: ReactNode;
  children: ReactNode;
  className?: string;
}) {
  return (
    <section className={cn("ff-card overflow-hidden", className)}>
      <header className="flex items-start justify-between gap-4 border-b border-line px-5 py-4">
        <div>
          <h3 className="text-[13px] font-semibold text-fg">{title}</h3>
          {description && <p className="mt-0.5 text-xs text-fg-muted">{description}</p>}
        </div>
        {action}
      </header>
      <div className="px-5 py-4">{children}</div>
    </section>
  );
}

export function Row({ label, hint, children }: { label: string; hint?: string; children: ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-6 py-2.5">
      <div className="min-w-0">
        <div className="text-[13px] text-fg">{label}</div>
        {hint && <div className="text-xs text-fg-muted">{hint}</div>}
      </div>
      <div className="shrink-0">{children}</div>
    </div>
  );
}
