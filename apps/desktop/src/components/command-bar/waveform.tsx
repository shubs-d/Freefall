import { cn } from "../../lib/utils";

const BARS = 28;

/** Compact live waveform shown while the mic is listening. CSS-only; static under reduced motion. */
export function Waveform({ active, className }: { active: boolean; className?: string }) {
  return (
    <div className={cn("flex h-4 items-center gap-[2px]", className)} aria-hidden>
      {Array.from({ length: BARS }, (_, i) => {
        const h = 0.35 + 0.65 * Math.abs(Math.sin(i * 1.7));
        return (
          <span
            key={i}
            className={cn(
              "w-[2px] origin-center rounded-full bg-accent transition-opacity",
              active ? "animate-ff-wave opacity-90" : "opacity-25"
            )}
            style={{
              height: `${Math.round(h * 100)}%`,
              animationDelay: `${(i % 7) * 90}ms`,
              animationDuration: `${700 + (i % 5) * 120}ms`
            }}
          />
        );
      })}
    </div>
  );
}
