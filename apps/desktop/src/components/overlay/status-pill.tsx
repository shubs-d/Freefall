import { AnimatePresence, motion } from "framer-motion";
import { Activity, GripVertical, Hand, Pause, Play, Square } from "lucide-react";
import type { RefObject } from "react";
import { cn, formatMs, formatUsd } from "../../lib/utils";
import { useFreefall, type AgentStatus } from "../../store/freefall";
import { COMMAND_LAYOUT_ID } from "../command-bar/command-bar";
import { Button } from "../ui/button";
import { Tooltip } from "../ui/controls";
import { Kbd, StatusDot } from "../ui/primitives";

const STATUS_META: Record<AgentStatus, { label: string; tone: "neutral" | "accent" | "success" | "warning" | "danger"; pulse: boolean }> = {
  idle: { label: "Ready", tone: "neutral", pulse: false },
  listening: { label: "Listening", tone: "accent", pulse: true },
  thinking: { label: "Thinking", tone: "accent", pulse: true },
  acting: { label: "Acting", tone: "accent", pulse: true },
  paused: { label: "Paused", tone: "warning", pulse: false },
  done: { label: "Done", tone: "success", pulse: false },
  stopped: { label: "Stopped", tone: "danger", pulse: false }
};

/**
 * Draggable floating HUD pill anchored on the transparent overlay.
 * Shifts into an amber takeover banner when physical input is detected.
 */
export function StatusPill({ stageRef }: { stageRef: RefObject<HTMLElement | null> }) {
  const status = useFreefall((s) => s.status);
  const caption = useFreefall((s) => s.caption);
  const takeover = useFreefall((s) => s.takeover);
  const guideMode = useFreefall((s) => s.guideMode);
  const pause = useFreefall((s) => s.pause);
  const resume = useFreefall((s) => s.resume);
  const stop = useFreefall((s) => s.stop);

  const meta = STATUS_META[status];
  const running = status === "thinking" || status === "acting" || status === "listening";

  return (
    <motion.div
      layoutId={COMMAND_LAYOUT_ID}
      drag
      dragConstraints={stageRef}
      dragElastic={0.08}
      dragMomentum={false}
      role="status"
      aria-live="polite"
      className={cn(
        "pointer-events-auto flex max-w-[min(640px,calc(100vw-32px))] cursor-grab items-center gap-2.5 rounded-full px-3 py-1.5 shadow-glass active:cursor-grabbing",
        takeover
          ? "border border-warning/45 bg-warning/15 text-fg backdrop-blur-xl"
          : "ff-glass"
      )}
    >
      <GripVertical className="h-3.5 w-3.5 shrink-0 text-fg-subtle" aria-hidden />

      {takeover ? (
        <>
          <span className="flex h-6 w-6 shrink-0 items-center justify-center rounded-full bg-warning/20 text-warning">
            <Hand className="h-3.5 w-3.5" />
          </span>
          <div className="min-w-0 pr-1">
            <div className="text-xs font-semibold text-warning">You have control</div>
            <div className="truncate text-2xs text-fg-muted">Physical input detected · paused in 38 ms</div>
          </div>
          <Button size="sm" variant="warning" onClick={resume} className="ml-1">
            <Play className="h-3 w-3 fill-current" />
            Resume
          </Button>
          <Tooltip content={<span className="flex items-center gap-1">Kill switch <Kbd>Esc</Kbd><Kbd>Esc</Kbd></span>}>
            <Button size="sm" variant="danger" onClick={() => stop("Stopped by you")} aria-label="Stop agent">
              <Square className="h-3 w-3 fill-current" />
              Stop
            </Button>
          </Tooltip>
        </>
      ) : (
        <>
          <div className="flex shrink-0 items-center gap-2">
            <StatusDot tone={meta.tone} pulse={meta.pulse} />
            <span className="text-xs font-semibold text-fg">{meta.label}</span>
            {guideMode && (
              <span className="rounded bg-accent/15 px-1.5 py-0.5 text-[10px] font-medium text-accent-ink">
                Guide
              </span>
            )}
          </div>

          <span className="h-3.5 w-px shrink-0 bg-line" aria-hidden />

          <AnimatePresence mode="wait" initial={false}>
            <motion.span
              key={caption}
              initial={{ opacity: 0, y: 3 }}
              animate={{ opacity: 1, y: 0 }}
              exit={{ opacity: 0, y: -3 }}
              transition={{ duration: 0.16 }}
              className="min-w-0 flex-1 truncate text-xs text-fg-muted"
            >
              {caption}
            </motion.span>
          </AnimatePresence>

          <div className="ml-1 flex shrink-0 items-center gap-1">
            {running && (
              <Tooltip content="Pause">
                <Button size="icon-sm" variant="ghost" onClick={pause} aria-label="Pause agent">
                  <Pause className="h-3.5 w-3.5" />
                </Button>
              </Tooltip>
            )}
            {status === "paused" && (
              <Button size="sm" variant="secondary" onClick={resume}>
                <Play className="h-3 w-3 fill-current" />
                Resume
              </Button>
            )}
            <Tooltip content={<span className="flex items-center gap-1">Emergency stop <Kbd>Esc</Kbd><Kbd>Esc</Kbd></span>}>
              <Button
                size="sm"
                variant="danger"
                onClick={() => stop("Stopped via Stop button")}
                aria-label="Stop Freefall"
              >
                <Square className="h-2.5 w-2.5 fill-current" />
                Stop
              </Button>
            </Tooltip>
          </div>
        </>
      )}
    </motion.div>
  );
}

/** Optional monospace corner chip with per-stage timings, FPS, tokens, and cost. */
export function DevHud() {
  const telemetry = useFreefall((s) => s.telemetry);
  const devHud = useFreefall((s) => s.devHud);
  if (!devHud) return null;

  return (
    <div
      role="region"
      aria-label="Developer performance HUD"
      className="pointer-events-auto ff-glass ff-num flex items-center gap-2.5 rounded-lg px-2.5 py-1.5 font-mono text-[11px] text-fg-muted shadow-pop"
    >
      <Activity className="h-3.5 w-3.5 shrink-0 text-accent-ink" />
      <span>
        Cap <strong className="text-fg">{formatMs(telemetry.captureMs + telemetry.encodeMs)}</strong>
      </span>
      <span className="text-line-strong">|</span>
      <span>
        TTFT <strong className="text-fg">{formatMs(telemetry.ttftMs)}</strong>
      </span>
      <span className="text-line-strong">|</span>
      <span>
        Act <strong className="text-fg">{formatMs(telemetry.actuateMs)}</strong>
      </span>
      <span className="text-line-strong">|</span>
      <span>
        <strong className="text-fg">{telemetry.fps}</strong> fps
      </span>
      <span className="text-line-strong">|</span>
      <span>
        <strong className="text-fg">{telemetry.tokens.toLocaleString()}</strong> tok
      </span>
      <span className="text-line-strong">|</span>
      <span className="text-success">{formatUsd(telemetry.costUsd)}</span>
    </div>
  );
}
