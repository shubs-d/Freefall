import { ChevronDown, ChevronUp, CornerDownLeft, Hand, Play, RotateCcw, Sparkles } from "lucide-react";
import { useState, type RefObject } from "react";
import { getIpcMode } from "../../lib/ipc";
import { cn, formatMs } from "../../lib/utils";
import { useFreefall } from "../../store/freefall";
import { Button } from "../ui/button";
import { Input } from "../ui/controls";
import { GhostCursor } from "./ghost-cursor";
import { GuideAnnotations } from "./guide-annotations";
import { DevHud, StatusPill } from "./status-pill";

const LOG_TONE: Record<string, string> = {
  intent: "text-accent-ink",
  action: "text-fg",
  policy: "text-success",
  verify: "text-success",
  user: "text-warning",
  system: "text-fg-muted"
};

/**
 * Surface B — full-screen click-through overlay canvas with Ghost Cursor,
 * Guide Mode vector annotations, draggable Status Pill, Dev HUD, and live Action Log.
 */
export function DesktopOverlay({ stageRef }: { stageRef: RefObject<HTMLElement | null> }) {
  const status = useFreefall((s) => s.status);
  const log = useFreefall((s) => s.log);
  const devHud = useFreefall((s) => s.devHud);
  const setDevHud = useFreefall((s) => s.setDevHud);
  const startDemo = useFreefall((s) => s.startDemo);
  const simulateTakeover = useFreefall((s) => s.simulateTakeover);
  const resetRun = useFreefall((s) => s.resetRun);
  const submitCommand = useFreefall((s) => s.submitCommand);
  const [logOpen, setLogOpen] = useState(true);
  const [steerText, setSteerText] = useState("");
  const isLive = getIpcMode() === "tauri";

  const active = status === "thinking" || status === "acting";

  return (
    <div className="pointer-events-none absolute inset-0 z-20 flex flex-col justify-between p-4">
      {/* Top-center anchored Status Pill */}
      <div className="flex w-full justify-center pt-1">
        <StatusPill stageRef={stageRef} />
      </div>

      {/* Ghost cursor + Guide Mode vector annotations */}
      <GhostCursor stageRef={stageRef} />
      <GuideAnnotations stageRef={stageRef} />

      {/* Bottom row: Live Action Log (left) + Dev HUD & Demo Controls (right) */}
      <div className="flex items-end justify-between gap-4 pb-8">
        {/* Live Action Log */}
        <div className="pointer-events-auto w-[340px] max-w-[calc(100vw-32px)] overflow-hidden rounded-xl ff-glass shadow-pop">
          <button
            type="button"
            onClick={() => setLogOpen((o) => !o)}
            className="ff-focus flex w-full items-center justify-between px-3 py-2 text-left text-2xs font-medium uppercase tracking-wider text-fg-subtle hover:text-fg"
          >
            <span>Live Action Log ({log.length})</span>
            {logOpen ? <ChevronDown className="h-3.5 w-3.5" /> : <ChevronUp className="h-3.5 w-3.5" />}
          </button>
          {logOpen && (
            <div className="ff-scroll max-h-40 space-y-1 overflow-y-auto border-t border-line px-3 py-2 font-mono text-[11px]">
              {log.length === 0 ? (
                <div className="py-2 text-fg-subtle">Run a task or demo to stream live actions.</div>
              ) : (
                log.map((item) => (
                  <div key={item.id} className="flex items-baseline gap-2 leading-snug">
                    <span className="ff-num shrink-0 text-[10px] text-fg-subtle">{formatMs(item.t)}</span>
                    <span className={cn("min-w-0 flex-1 truncate", LOG_TONE[item.kind])}>
                      {item.text}
                      {item.detail && <span className="ml-1.5 text-fg-subtle">· {item.detail}</span>}
                    </span>
                  </div>
                ))
              )}
            </div>
          )}
        </div>

        {/* Right stack: Live Steer / Demo trigger strip + Dev HUD */}
        <div className="flex flex-col items-end gap-2">
          {isLive ? (
            <div className="pointer-events-auto ff-glass flex items-center gap-1.5 rounded-xl p-1.5 shadow-pop">
              {active && (
                <form
                  className="flex items-center gap-1.5"
                  onSubmit={(e) => {
                    e.preventDefault();
                    if (!steerText.trim()) return;
                    submitCommand(steerText);
                    setSteerText("");
                  }}
                >
                  <Input
                    value={steerText}
                    onChange={(e) => setSteerText(e.target.value)}
                    placeholder="Steer running task…"
                    className="h-7 w-52 text-xs"
                  />
                  <Button type="submit" size="xs" variant="primary">
                    Steer <CornerDownLeft className="h-3 w-3" />
                  </Button>
                </form>
              )}
              <Button size="xs" variant="ghost" onClick={() => setDevHud(!devHud)}>
                {devHud ? "Hide HUD" : "Dev HUD"}
              </Button>
              <Button size="xs" variant="ghost" onClick={resetRun} aria-label="Clear log">
                <RotateCcw className="h-3 w-3" />
              </Button>
            </div>
          ) : (
            <div className="pointer-events-auto ff-glass flex flex-wrap items-center gap-1.5 rounded-xl p-1.5 shadow-pop">
              <Button size="xs" variant="secondary" onClick={() => startDemo("files")}>
                <Play className="h-3 w-3" />
                Rename demo
              </Button>
              <Button size="xs" variant="secondary" onClick={() => startDemo("photos")}>
                <Sparkles className="h-3 w-3 text-accent-ink" />
                Guide crop demo
              </Button>
              <Button size="xs" variant="warning" disabled={!active} onClick={simulateTakeover}>
                <Hand className="h-3 w-3" />
                Simulate takeover
              </Button>
              <Button size="xs" variant="ghost" onClick={() => setDevHud(!devHud)}>
                {devHud ? "Hide HUD" : "Dev HUD"}
              </Button>
              <Button size="xs" variant="ghost" onClick={resetRun} aria-label="Reset demo">
                <RotateCcw className="h-3 w-3" />
              </Button>
            </div>
          )}
          <DevHud />
        </div>
      </div>
    </div>
  );
}
