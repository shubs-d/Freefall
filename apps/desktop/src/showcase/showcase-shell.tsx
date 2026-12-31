import { AnimatePresence, LayoutGroup } from "framer-motion";
import { Command, Eye, Moon, ShieldAlert, SlidersHorizontal, Sparkles, Sun, X } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { ipc, getIpcMode } from "../lib/ipc";
import { cn } from "../lib/utils";
import { CONFIRMATION_EXAMPLES } from "../mock/data";
import { useFreefall, type SurfaceId } from "../store/freefall";
import { useSettings } from "../store/settings";
import { LogoMark } from "../components/brand/logo";
import { ActivityLogPanel } from "../components/command-bar/activity-log-panel";
import { CommandBar, SummonHint } from "../components/command-bar/command-bar";
import { OnboardingWizard } from "../components/onboarding/onboarding-wizard";
import { DesktopOverlay } from "../components/overlay/desktop-overlay";
import { ConfirmationCard } from "../components/safety/confirmation-card";
import { ControlCenter } from "../components/settings/control-center";
import { Button } from "../components/ui/button";
import { Badge, Kbd } from "../components/ui/primitives";
import { MockDesktop } from "./mock-desktop";

const PREVIEW_SURFACES: { id: SurfaceId; label: string; icon: typeof Command }[] = [
  { id: "command", label: "Command Bar", icon: Command },
  { id: "overlay", label: "Overlay & Guide", icon: Eye },
  { id: "safety", label: "Safety Card", icon: ShieldAlert },
  { id: "onboarding", label: "Onboarding", icon: Sparkles },
  { id: "control", label: "Control Center", icon: SlidersHorizontal }
];

const LIVE_SURFACES: { id: SurfaceId; label: string; icon: typeof Command }[] = [
  { id: "command", label: "Command", icon: Command },
  { id: "control", label: "Settings", icon: SlidersHorizontal },
  { id: "onboarding", label: "Setup", icon: Sparkles }
];

/**
 * Interactive Component Showcase Shell letting you switch between all 5 Freefall
 * surfaces, toggle Dark / Light themes, and test live animations & keyboard flows.
 */
export function ShowcaseShell() {
  const surface = useFreefall((s) => s.surface);
  const setSurface = useFreefall((s) => s.setSurface);
  const theme = useFreefall((s) => s.theme);
  const setTheme = useFreefall((s) => s.setTheme);
  const commandOpen = useFreefall((s) => s.commandOpen);
  const setCommandOpen = useFreefall((s) => s.setCommandOpen);
  const confirmation = useFreefall((s) => s.confirmation);
  const lastDecision = useFreefall((s) => s.lastDecision);
  const requestConfirmation = useFreefall((s) => s.requestConfirmation);
  const resolveConfirmation = useFreefall((s) => s.resolveConfirmation);
  const stop = useFreefall((s) => s.stop);
  const status = useFreefall((s) => s.status);
  const startDemo = useFreefall((s) => s.startDemo);
  const hydrateFromBackend = useFreefall((s) => s.hydrateFromBackend);
  const pollBackendSnapshot = useFreefall((s) => s.pollBackendSnapshot);
  const lastError = useFreefall((s) => s.lastError);
  const clearError = useFreefall((s) => s.clearError);
  const hotkeys = useSettings((s) => s.hotkeys);
  const isLive = getIpcMode() === "tauri";

  const stageRef = useRef<HTMLDivElement>(null);
  const lastEsc = useRef(0);

  // Hydrate real Rust config/doctor/profiles and poll live runtime snapshot
  useEffect(() => {
    void hydrateFromBackend();
  }, [hydrateFromBackend]);
  const taskActive = status === "thinking" || status === "acting" || status === "paused";
  useEffect(() => {
    if (!isLive) return;
    let cancelled = false;
    let timer: number;
    const refresh = async () => {
      await pollBackendSnapshot();
      if (cancelled) return;
      timer = window.setTimeout(refresh, taskActive ? 100 : 450);
    };
    timer = window.setTimeout(refresh, taskActive ? 100 : 450);
    return () => {
      cancelled = true;
      window.clearTimeout(timer);
    };
  }, [pollBackendSnapshot, isLive, taskActive]);

  // Sync Tailwind dark class with theme preference
  useEffect(() => {
    const root = document.documentElement;
    const apply = () => {
      const dark =
        theme === "dark" || (theme === "system" && window.matchMedia("(prefers-color-scheme: dark)").matches);
      root.classList.toggle("dark", dark);
    };
    apply();
    if (theme !== "system") return;
    const mq = window.matchMedia("(prefers-color-scheme: dark)");
    mq.addEventListener("change", apply);
    return () => mq.removeEventListener("change", apply);
  }, [theme]);

  const [zoom, setZoom] = useState(() => Math.min(160, Math.max(70, Number(localStorage.getItem("ff.zoom")) || 100)));
  useEffect(() => {
    localStorage.setItem("ff.zoom", String(zoom));
    if (isLive) void ipc("set_app_zoom", { percent: zoom }).catch((e) => useFreefall.setState({lastError: String(e)}));
    else document.documentElement.style.zoom = String(zoom / 100);
  }, [zoom, isLive]);

  // Global Double-Esc emergency stop + Ctrl+Shift+Space summon shortcut
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (isLive && e.ctrlKey && e.shiftKey && (e.code === "KeyH" || e.key.toLowerCase() === "h")) {
        e.preventDefault();
        const voice = useFreefall.getState();
        if (voice.listening) voice.stopVoiceMode();
        else voice.startVoiceMode();
        return;
      }
      if (e.ctrlKey && !e.altKey && ["+", "=", "-", "0"].includes(e.key)) {
        e.preventDefault();
        setZoom((z) => e.key === "0" ? 100 : Math.min(160, Math.max(70, z + (e.key === "-" ? -10 : 10))));
        return;
      }
      if (e.key === "Escape") {
        const now = Date.now();
        if (now - lastEsc.current < 450 && (status === "thinking" || status === "acting" || status === "paused")) {
          stop("Stopped via Double-Esc");
        }
        lastEsc.current = now;
      }
      if (e.ctrlKey && e.shiftKey && e.code === "Space") {
        e.preventDefault();
        setSurface("command");
        setCommandOpen(true);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [status, stop, setSurface, setCommandOpen]);

  // Kick off the scripted Files demo automatically only in browser mock preview
  useEffect(() => {
    if (!isLive && surface === "overlay" && status === "idle") {
      startDemo("files");
    }
  }, [isLive, surface, status, startDemo]);

  const isDark = theme !== "light";

  return (
    <div className="flex h-screen w-screen flex-col overflow-hidden bg-bg text-fg">
      {/* Top Showcase Bar */}
      <header className="z-40 flex h-12 shrink-0 items-center justify-between gap-3 border-b border-line bg-surface/90 px-4 backdrop-blur">
        <div className="flex items-center gap-2.5">
          <LogoMark className="h-5 w-5" />
          <span className="text-xs font-semibold tracking-[0.12em] text-fg">FREEFALL</span>
          <Badge tone={isLive ? "success" : "neutral"}>{isLive ? "Connected" : "UI Preview"}</Badge>
        </div>

        <nav className="flex items-center gap-1 overflow-x-auto" aria-label="Navigation">
          {(isLive ? LIVE_SURFACES : PREVIEW_SURFACES).map((s) => {
            const Icon = s.icon;
            const active = surface === s.id;
            return (
              <button
                key={s.id}
                type="button"
                onClick={() => setSurface(s.id)}
                aria-current={active ? "page" : undefined}
                className={cn(
                  "ff-focus flex h-8 items-center gap-1.5 whitespace-nowrap rounded-lg px-2.5 text-xs font-medium transition-colors",
                  active ? "bg-fg/[0.09] text-fg" : "text-fg-muted hover:bg-fg/[0.04] hover:text-fg"
                )}
              >
                <Icon className={cn("h-3.5 w-3.5", active && "text-accent-ink")} />
                {s.label}
              </button>
            );
          })}
        </nav>

        <div className="flex items-center gap-2">
          <button className="ff-focus rounded px-1 text-xs text-fg-muted hover:text-fg" title="Ctrl + / Ctrl − to zoom · Ctrl 0 to reset" onClick={() => setZoom(100)}>{zoom}%</button>
          <span className="hidden items-center gap-1 text-2xs text-fg-subtle lg:flex">
            <Kbd>Esc</Kbd>
            <Kbd>Esc</Kbd> stop
          </span>
          <Button
            size="sm"
            variant="secondary"
            onClick={() => setTheme(isDark ? "light" : "dark")}
            aria-label={`Switch to ${isDark ? "light" : "dark"} mode`}
          >
            {isDark ? <Sun className="h-3.5 w-3.5" /> : <Moon className="h-3.5 w-3.5" />}
            {isDark ? "Light" : "Dark"}
          </Button>
        </div>
      </header>

      {/* Main Interactive Stage */}
      <div ref={stageRef} className="relative flex-1 overflow-hidden ff-wallpaper">
        {!isLive && <MockDesktop />}

        {lastError && (
          <div
            role="alert"
            className="ff-glass absolute right-4 top-4 z-50 flex max-w-md items-center gap-2.5 rounded-xl border-danger/40 bg-danger/10 px-3.5 py-2.5 text-xs text-fg shadow-pop"
          >
            <span className="min-w-0 flex-1 break-words">{lastError}</span>
            <button
              type="button"
              onClick={clearError}
              aria-label="Dismiss error"
              className="ff-focus rounded p-0.5 text-fg-muted hover:text-fg"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>
        )}

        <LayoutGroup>
          {/* Surface A: Floating Command Bar + Continuous Live Activity Log */}
          {surface === "command" && (
            <div className="relative z-20 flex h-full w-full flex-col items-center justify-start gap-4 overflow-y-auto px-4 pb-6 pt-[5vh] [&>*]:shrink-0">
              <AnimatePresence mode="wait">
                {commandOpen ? (
                  <CommandBar key="cmd-bar" onClose={() => setCommandOpen(false)} />
                ) : (
                  <SummonHint key="summon" combo={hotkeys.summon} onSummon={() => setCommandOpen(true)} />
                )}
              </AnimatePresence>
              <ActivityLogPanel />
            </div>
          )}

          {/* Surface B: Transparent Desktop Overlay & Status Pill */}
          {surface === "overlay" && <DesktopOverlay stageRef={stageRef} />}

          {/* Surface C: Safety & Action Confirmation Card */}
          {surface === "safety" && (
            <div className="relative z-20 flex h-full w-full flex-col items-center justify-center gap-4 bg-black/25 p-4 backdrop-blur-[2px]">
              <div className="ff-glass flex flex-wrap items-center gap-1.5 rounded-xl p-1.5 shadow-pop">
                {CONFIRMATION_EXAMPLES.map((ex) => (
                  <Button
                    key={ex.id}
                    size="xs"
                    variant={confirmation?.id === ex.id ? "warning" : "ghost"}
                    onClick={() => requestConfirmation(ex.id)}
                  >
                    {ex.category}
                  </Button>
                ))}
              </div>

              <AnimatePresence mode="wait">
                {confirmation ? (
                  <ConfirmationCard
                    key={confirmation.id}
                    item={confirmation}
                    onAllow={(always) => resolveConfirmation("allow", always)}
                    onDeny={() => resolveConfirmation("deny")}
                  />
                ) : (
                  <div className="ff-glass flex flex-col items-center gap-3 rounded-2xl px-6 py-5 text-center shadow-glass">
                    <div className="text-sm font-medium text-fg">{lastDecision ?? "Decision recorded"}</div>
                    <Button size="sm" variant="secondary" onClick={() => requestConfirmation(CONFIRMATION_EXAMPLES[0].id)}>
                      Show another confirmation
                    </Button>
                  </div>
                )}
              </AnimatePresence>
            </div>
          )}

          {/* Surface D: 5-Minute Onboarding Wizard */}
          {surface === "onboarding" && (
            <div className="relative z-20 flex h-full w-full items-center justify-center bg-black/30 p-4 backdrop-blur-[3px]">
              <OnboardingWizard onComplete={() => setSurface("command")} />
            </div>
          )}

          {/* Surface E: Control Center & Settings Window */}
          {surface === "control" && (
            <div className="relative z-20 flex h-full w-full items-center justify-center p-4">
              <ControlCenter />
            </div>
          )}
        </LayoutGroup>
      </div>
    </div>
  );
}
