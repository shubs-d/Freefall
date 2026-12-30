import { ArrowDownToLine, CheckCircle2, CircleAlert, Loader2, PauseCircle, Terminal, Trash2 } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { cn, formatMs } from "../../lib/utils";
import { useFreefall, type AgentStatus, type LogEntry } from "../../store/freefall";
import { Badge, StatusDot } from "../ui/primitives";

type LogFilter = "all" | "commands" | "actions" | "system";

const FILTERS: { id: LogFilter; label: string }[] = [
  { id: "all", label: "All" },
  { id: "commands", label: "Commands" },
  { id: "actions", label: "Actions" },
  { id: "system", label: "System" }
];

const STATE_META: Record<
  AgentStatus,
  { label: string; tone: "neutral" | "accent" | "success" | "warning" | "danger"; pulse: boolean }
> = {
  idle: { label: "Idle", tone: "neutral", pulse: false },
  listening: { label: "Listening", tone: "accent", pulse: true },
  thinking: { label: "Thinking", tone: "accent", pulse: true },
  acting: { label: "Acting", tone: "accent", pulse: true },
  paused: { label: "Paused", tone: "warning", pulse: false },
  done: { label: "Done", tone: "success", pulse: false },
  stopped: { label: "Stopped", tone: "danger", pulse: false }
};

const KIND_BADGE: Record<LogEntry["kind"], { tag: string; cls: string }> = {
  user: { tag: "CMD", cls: "border-accent/30 bg-accent/12 text-accent-ink" },
  intent: { tag: "PLAN", cls: "border-accent/25 bg-accent/10 text-accent-ink" },
  action: { tag: "ACT", cls: "border-line bg-fg/[0.05] text-fg" },
  policy: { tag: "POLICY", cls: "border-success/30 bg-success/10 text-success" },
  verify: { tag: "VERIFY", cls: "border-success/30 bg-success/10 text-success" },
  system: { tag: "SYS", cls: "border-line bg-fg/[0.04] text-fg-muted" }
};

/**
 * Persistent Live Activity & Command Log Panel anchored directly below the Command Bar.
 * Continuously streams commands, actions, policy decisions, and system events without
 * clearing between tasks.
 */
export function ActivityLogPanel() {
  const status = useFreefall((s) => s.status);
  const listening = useFreefall((s) => s.listening);
  const log = useFreefall((s) => s.log);
  const clearLog = useFreefall((s) => s.clearLog);

  const [filter, setFilter] = useState<LogFilter>("all");
  const [autoScroll, setAutoScroll] = useState(true);
  const scrollRef = useRef<HTMLDivElement>(null);

  const effectiveStatus: AgentStatus = status === "idle" && listening ? "listening" : status;
  const progress = useFreefall((s) => s.taskProgress);
  const caption = useFreefall((s) => s.caption);
  const result = useFreefall((s) => s.lastOutcome);
  const tokens = useFreefall((s) => s.telemetry.tokens);
  const running = status === "thinking" || status === "acting";
  const paused = status === "paused";
  const failed = status === "stopped" && progress?.outcome_kind === "failed";
  const stateMeta = STATE_META[effectiveStatus];
  const Icon = running ? Loader2 : paused ? PauseCircle : status === "done" ? CheckCircle2 : CircleAlert;
  const message = paused ? "Paused · Waiting for you" : running ? caption : result;

  const filtered = filter === "all" ? log : log.filter((item) => item.category === filter);

  useEffect(() => {
    if (!autoScroll || !scrollRef.current) return;
    scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
  }, [filtered.length, autoScroll]);

  const handleScroll = () => {
    const el = scrollRef.current;
    if (!el) return;
    const atBottom = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
    if (atBottom !== autoScroll) {
      setAutoScroll(atBottom);
    }
  };

  return (
    <section
      aria-label="Live Activity Log"
      className="ff-glass flex w-[720px] max-w-[calc(100vw-32px)] flex-col overflow-hidden rounded-2xl shadow-pop"
    >
      {/* Panel Header */}
      <header className="flex flex-wrap items-center justify-between gap-2 border-b border-line bg-fg/[0.02] px-3.5 py-2">
        <div className="flex items-center gap-2.5">
          <span className="flex items-center gap-1.5 text-xs font-semibold text-fg">
            <Terminal className="h-3.5 w-3.5 text-accent-ink" />
            Live Activity
          </span>
          <Badge tone={stateMeta.tone}>
            <StatusDot tone={stateMeta.tone} pulse={stateMeta.pulse} />
            {failed ? "Failed" : stateMeta.label}
          </Badge>
        </div>

        {/* Filter pills */}
        <div className="flex items-center gap-1" role="tablist" aria-label="Filter activity log">
          {FILTERS.map((f) => {
            const active = filter === f.id;
            const count =
              f.id === "all" ? log.length : log.filter((item) => item.category === f.id).length;
            return (
              <button
                key={f.id}
                type="button"
                role="tab"
                aria-selected={active}
                onClick={() => setFilter(f.id)}
                className={cn(
                  "ff-focus inline-flex h-6 items-center gap-1 rounded-md px-2 text-2xs font-medium transition-colors",
                  active
                    ? "bg-fg/[0.1] text-fg"
                    : "text-fg-muted hover:bg-fg/[0.05] hover:text-fg"
                )}
              >
                {f.label}
                {count > 0 && (
                  <span className="ff-num font-mono text-[10px] text-fg-subtle">{count}</span>
                )}
              </button>
            );
          })}
        </div>

        {/* Auto-scroll indicator + manual clear */}
        <div className="flex items-center gap-1.5">
          <button
            type="button"
            onClick={() => {
              setAutoScroll(true);
              if (scrollRef.current) {
                scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
              }
            }}
            className={cn(
              "ff-focus inline-flex h-6 items-center gap-1 rounded-md border px-2 font-mono text-[10.5px] transition-colors",
              autoScroll
                ? "border-accent/30 bg-accent/10 text-accent-ink"
                : "border-line text-fg-subtle hover:text-fg"
            )}
            title="Toggle auto-scroll to newest events"
          >
            <ArrowDownToLine className="h-3 w-3" />
            Auto-scroll
          </button>
          {log.length > 0 && (
            <button
              type="button"
              onClick={clearLog}
              aria-label="Clear activity log"
              title="Clear log"
              className="ff-focus inline-flex h-6 w-6 items-center justify-center rounded-md text-fg-subtle hover:bg-fg/[0.06] hover:text-fg"
            >
              <Trash2 className="h-3 w-3" />
            </button>
          )}
        </div>
      </header>

      {progress && message && (
        <div className="flex shrink-0 items-start gap-2.5 border-b border-line bg-fg/[0.025] px-3.5 py-3">
          <Icon
            aria-hidden
            className={cn(
              "mt-0.5 h-4 w-4 shrink-0",
              running ? "text-accent-ink motion-safe:animate-spin" :
                paused ? "text-warning" : status === "done" ? "text-success" : "text-danger"
            )}
          />
          <div className="min-w-0 flex-1">
            <div role="status" aria-live="polite" className="max-h-20 overflow-auto whitespace-pre-wrap break-words text-xs font-medium text-fg">
              {message}
            </div>
            <div className="mt-1 flex flex-wrap gap-x-2 text-2xs text-fg-muted">
              {progress.route && <span>{progress.route}</span>}
              {!running && !paused && tokens > 0 && <span>· {tokens.toLocaleString()} tokens</span>}
            </div>
          </div>
          <span className="ff-num shrink-0 font-mono text-xs tabular-nums text-fg-muted">
            {formatMs(progress.elapsed_ms)}
          </span>
        </div>
      )}

      {/* Continuous Scrollable Log Feed */}
      <div
        ref={scrollRef}
        onScroll={handleScroll}
        className="ff-scroll ff-num h-[min(340px,42vh)] overflow-y-auto px-3.5 py-2 font-mono text-[11.5px]"
      >
        {filtered.length === 0 ? (
          <div className="flex h-full flex-col items-center justify-center gap-1 text-center text-xs text-fg-subtle">
            <div>No activity recorded yet.</div>
            <div className="text-2xs">
              Type a command above or click <strong className="font-medium text-fg-muted">Voice Mode</strong> to stream live actions here.
            </div>
          </div>
        ) : (
          <div className="divide-y divide-line/60">
            {filtered.map((item) => {
              const badge = KIND_BADGE[item.kind];
              return (
                <div key={item.id} className="flex items-baseline gap-2.5 py-1.5 leading-snug">
                  <span className="shrink-0 text-[10.5px] text-fg-subtle">{item.clock}</span>
                  <span
                    className={cn(
                      "inline-flex w-[50px] shrink-0 justify-center rounded border px-1 py-px text-[9.5px] font-semibold tracking-wider",
                      badge.cls
                    )}
                  >
                    {badge.tag}
                  </span>
                  <span className="min-w-0 flex-1 break-words text-fg">
                    {item.text}
                    {item.detail && <span className="ml-1.5 text-fg-subtle">· {item.detail}</span>}
                  </span>
                  {item.t > 0 && (
                    <span className="shrink-0 text-[10px] text-fg-subtle">+{formatMs(item.t)}</span>
                  )}
                </div>
              );
            })}
          </div>
        )}
      </div>
    </section>
  );
}
