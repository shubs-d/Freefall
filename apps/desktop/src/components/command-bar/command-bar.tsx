import { motion } from "framer-motion";
import { CornerDownLeft, Eye, Mic } from "lucide-react";
import { useEffect, useRef } from "react";
import { cn } from "../../lib/utils";
import { useFreefall, type Preset } from "../../store/freefall";
import { Segmented, Tooltip } from "../ui/controls";
import { Hotkey, Kbd } from "../ui/primitives";
import { LogoMark } from "../brand/logo";
import { ModelMenu } from "./model-menu";
import { Waveform } from "./waveform";

export const COMMAND_LAYOUT_ID = "ff-command-surface";

const PRESETS: { value: Preset; label: string; title: string }[] = [
  { value: "careful", label: "Careful", title: "Higher resolution, verify every action" },
  { value: "balanced", label: "Balanced", title: "Default trade-off" },
  { value: "fast", label: "Fast", title: "Lower resolution, higher fps, batching" }
];

/**
 * Surface A — the floating command bar (640 px). Typing + voice in one input,
 * with model / preset / Guide mode controls in a compact metadata strip.
 */
export function CommandBar({ onClose }: { onClose: () => void }) {
  const draft = useFreefall((s) => s.draft);
  const setDraft = useFreefall((s) => s.setDraft);
  const listening = useFreefall((s) => s.listening);
  const preset = useFreefall((s) => s.preset);
  const setPreset = useFreefall((s) => s.setPreset);
  const guideMode = useFreefall((s) => s.guideMode);
  const setGuideMode = useFreefall((s) => s.setGuideMode);
  const voiceMode = useFreefall((s) => s.voiceMode);
  const setVoiceMode = useFreefall((s) => s.setVoiceMode);
  const simulateVoice = useFreefall((s) => s.simulateVoice);
  const cancelVoice = useFreefall((s) => s.cancelVoice);
  const submit = useFreefall((s) => s.submitCommand);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    inputRef.current?.focus();
  }, []);

  const toggleMic = () => (listening ? cancelVoice() : simulateVoice());

  return (
    <motion.div
      layoutId={COMMAND_LAYOUT_ID}
      role="dialog"
      aria-label="Freefall command bar"
      initial={{ opacity: 0, y: -12, scale: 0.98 }}
      animate={{ opacity: 1, y: 0, scale: 1 }}
      exit={{ opacity: 0, y: -8, scale: 0.98 }}
      transition={{ type: "spring", stiffness: 420, damping: 34, mass: 0.8 }}
      className="ff-glass w-[640px] max-w-[calc(100vw-48px)] overflow-hidden rounded-2xl shadow-glass"
      onKeyDown={(e) => {
        if (e.key === "Escape") {
          e.preventDefault();
          if (listening) cancelVoice();
          else onClose();
        }
      }}
    >
      <form
        className="flex items-center gap-3 px-4 pt-3.5 pb-3"
        onSubmit={(e) => {
          e.preventDefault();
          submit();
        }}
      >
        <LogoMark className="h-[22px] w-[22px]" />
        <div className="relative min-w-0 flex-1">
          <label htmlFor="ff-command-input" className="sr-only">
            Tell Freefall what to do
          </label>
          <input
            id="ff-command-input"
            ref={inputRef}
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            placeholder={listening ? "Listening…" : "Tell Freefall what to do…"}
            autoComplete="off"
            spellCheck={false}
            className={cn(
              "h-9 w-full bg-transparent text-[17px] tracking-[-0.01em] text-fg outline-none placeholder:text-fg-subtle",
              listening && "text-fg-muted"
            )}
          />
        </div>

        {listening && <Waveform active className="w-[84px]" />}

        <Tooltip content={voiceMode === "ptt" ? "Hold Ctrl+Space to talk" : "Hands-free: listening until you pause"}>
          <button
            type="button"
            onClick={toggleMic}
            aria-pressed={listening}
            aria-label={listening ? "Stop listening" : "Start voice input"}
            className={cn(
              "ff-focus relative flex h-8 w-8 items-center justify-center rounded-lg transition-colors",
              listening ? "bg-accent/15 text-accent-ink" : "text-fg-muted hover:bg-fg/[0.06] hover:text-fg"
            )}
          >
            {listening && <span className="absolute inset-0 animate-ff-pulse-slow rounded-lg ring-1 ring-accent/50" />}
            <Mic className="h-4 w-4" />
          </button>
        </Tooltip>

        <button
          type="submit"
          disabled={!draft.trim()}
          aria-label="Run command"
          className="ff-focus flex h-8 items-center gap-1 rounded-lg bg-fg px-2.5 text-xs font-medium text-bg transition-opacity disabled:opacity-25"
        >
          Run <CornerDownLeft className="h-3 w-3" />
        </button>
      </form>

      <div className="flex items-center gap-1.5 border-t border-line bg-fg/[0.02] px-2.5 py-1.5">
        <ModelMenu />
        <span className="h-4 w-px shrink-0 bg-line" aria-hidden />
        <Segmented<Preset>
          size="sm"
          label="Speed preset"
          value={preset}
          onValueChange={setPreset}
          options={PRESETS.map((p) => ({ value: p.value, label: p.label, title: p.title }))}
        />
        <span className="h-4 w-px shrink-0 bg-line" aria-hidden />
        <Tooltip content="Point & explain without clicking">
          <button
            type="button"
            role="switch"
            aria-checked={guideMode}
            onClick={() => setGuideMode(!guideMode)}
            className={cn(
              "ff-focus inline-flex h-6 shrink-0 items-center gap-1.5 rounded-md border px-2 text-2xs font-medium transition-colors",
              guideMode
                ? "border-accent/40 bg-accent/15 text-accent-ink"
                : "border-transparent text-fg-muted hover:bg-fg/[0.05] hover:text-fg"
            )}
          >
            <Eye className="h-3 w-3" />
            Guide
          </button>
        </Tooltip>
        <div className="ml-auto flex shrink-0 items-center gap-2 pr-0.5">
          <Tooltip content={voiceMode === "ptt" ? "Push-to-talk (click to switch)" : "Hands-free VAD (click to switch)"}>
            <button
              type="button"
              onClick={() => setVoiceMode(voiceMode === "ptt" ? "handsfree" : "ptt")}
              className="ff-focus rounded-md px-1.5 py-0.5 font-mono text-[10.5px] text-fg-subtle hover:bg-fg/[0.05] hover:text-fg"
              aria-label={`Voice mode: ${voiceMode === "ptt" ? "push-to-talk" : "hands-free"}. Click to switch.`}
            >
              {voiceMode === "ptt" ? "PTT" : "Auto"}
            </button>
          </Tooltip>
          <span className="flex items-center gap-1 text-2xs text-fg-subtle">
            <Kbd>Esc</Kbd>
          </span>
        </div>
      </div>
    </motion.div>
  );
}

/** Idle hint rendered on the desktop when the bar is dismissed. */
export function SummonHint({ combo, onSummon }: { combo: string; onSummon: () => void }) {
  return (
    <motion.button
      initial={{ opacity: 0, y: 6 }}
      animate={{ opacity: 1, y: 0 }}
      exit={{ opacity: 0 }}
      onClick={onSummon}
      className="ff-focus ff-glass flex items-center gap-2 rounded-full px-3 py-1.5 text-xs text-fg-muted shadow-pop hover:text-fg"
    >
      Press <Hotkey combo={combo} /> to summon Freefall
    </motion.button>
  );
}
