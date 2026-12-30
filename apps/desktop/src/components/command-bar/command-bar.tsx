import { AnimatePresence, motion } from "framer-motion";
import { ImagePlus, AudioLines, CornerDownLeft, Eye, Mic, MicOff, Square } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { ipc, isTauriRuntime } from "../../lib/ipc";
import { cn } from "../../lib/utils";
import { useFreefall, type Preset, type VoiceStage } from "../../store/freefall";
import { Segmented, Tooltip } from "../ui/controls";
import { Hotkey, Kbd, StatusDot } from "../ui/primitives";
import { LogoMark } from "../brand/logo";
import { ModelMenu } from "./model-menu";
import { Waveform } from "./waveform";

export const COMMAND_LAYOUT_ID = "ff-command-surface";

const PRESETS: { value: Preset; label: string; title: string }[] = [
  { value: "careful", label: "Careful", title: "Higher resolution, verify every action" },
  { value: "balanced", label: "Balanced", title: "Default trade-off" },
  { value: "fast", label: "Fast", title: "Lower resolution, higher fps, batching" }
];

const VOICE_STAGE_LABEL: Record<VoiceStage, string> = {
  idle: "Idle",
  listening: "Listening…",
  hearing: "Hearing speech…",
  processing: "Processing…",
  muted: "Muted"
};

/**
 * Surface A — the floating command bar (720 px). Typing + dedicated one-click
 * Voice Mode (continuous hands-free listening) with live partial transcript strip.
 */
export function CommandBar({ onClose }: { onClose: () => void }) {
  const draft = useFreefall((s) => s.draft);
  const setDraft = useFreefall((s) => s.setDraft);
  const listening = useFreefall((s) => s.listening);
  const voiceStage = useFreefall((s) => s.voiceStage);
  const voicePartial = useFreefall((s) => s.voicePartial);
  const voiceMuted = useFreefall((s) => s.voiceMuted);
  const preset = useFreefall((s) => s.preset);
  const setPreset = useFreefall((s) => s.setPreset);
  const guideMode = useFreefall((s) => s.guideMode);
  const setGuideMode = useFreefall((s) => s.setGuideMode);
  const voiceMode = useFreefall((s) => s.voiceMode);
  const setVoiceMode = useFreefall((s) => s.setVoiceMode);
  const startVoiceMode = useFreefall((s) => s.startVoiceMode);
  const stopVoiceMode = useFreefall((s) => s.stopVoiceMode);
  const toggleVoiceMute = useFreefall((s) => s.toggleVoiceMute);
  const submit = useFreefall((s) => s.submitCommand);
  const workflow = /^\/workflow(?:\s|$)/.test(draft);
  const [choosing, setChoosing] = useState(false);
  const choosePhoto = async () => {
    setChoosing(true);
    try {
      const path = await ipc<string | null>("choose_photo");
      if (path) {
        setDraft('Remove the background from "' + path + '"');
        inputRef.current?.focus();
      }
    } catch (error) {
      useFreefall.setState({lastError: String(error)});
    } finally {
      setChoosing(false);
    }
  };
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    inputRef.current?.focus();
  }, []);

  return (
    <motion.div
      layoutId={COMMAND_LAYOUT_ID}
      role="dialog"
      aria-label="Freefall command bar"
      initial={{ opacity: 0, y: -12, scale: 0.98 }}
      animate={{ opacity: 1, y: 0, scale: 1 }}
      exit={{ opacity: 0, y: -8, scale: 0.98 }}
      transition={{ type: "spring", stiffness: 420, damping: 34, mass: 0.8 }}
      className={cn(
        "ff-glass w-[720px] max-w-[calc(100vw-32px)] overflow-hidden rounded-2xl shadow-glass transition-[border-color] duration-200",
        listening && !voiceMuted && "border-accent/40"
      )}
      onKeyDown={(e) => {
        if (e.key === "Escape") {
          e.preventDefault();
          if (listening) stopVoiceMode();
          else onClose();
        }
      }}
    >
      {/* Primary input row + Run + dedicated Voice Mode button */}
      <form
        className="flex items-center gap-2.5 px-4 pb-3 pt-3.5"
        onSubmit={(e) => {
          e.preventDefault();
          submit();
        }}
      >
        <LogoMark className="h-[22px] w-[22px]" />
        {navigator.userAgent.includes("Linux") && !guideMode && !listening && (
          <Tooltip content="Hyprland workflows · browser, text, move, crop, cutout, preview">
            <button
              type="button"
              aria-pressed={workflow}
              className={cn("ff-focus shrink-0 rounded-md border px-2 py-1 text-2xs",
                workflow ? "border-accent/40 bg-accent/15 text-accent-ink" : "border-line text-fg-muted")}
              onClick={() => {
                setDraft(workflow ? draft.replace(/^\/workflow\s*/, "") : "/workflow " + draft);
                inputRef.current?.focus();
              }}
            >
              Workflow
            </button>
          </Tooltip>
        )}
        <div className="relative min-w-0 flex-1">
          <label htmlFor="ff-command-input" className="sr-only">
            Tell Freefall what to do
          </label>
          <input
            id="ff-command-input"
            ref={inputRef}
            value={draft}
            onChange={(e) => setDraft(e.target.value)}
            placeholder={listening ? "Voice Mode active — speak or type anytime…" : "Tell Freefall what to do…"}
            autoComplete="off"
            spellCheck={false}
            className="h-9 w-full bg-transparent text-[16px] tracking-[-0.01em] text-fg outline-none placeholder:text-fg-subtle"
          />
        </div>

        <button
          type="submit"
          disabled={!draft.trim()}
          aria-label="Run command"
          className="ff-focus flex h-8 shrink-0 items-center gap-1 rounded-lg bg-fg px-3 text-xs font-medium text-bg transition-opacity disabled:opacity-25"
        >
          Run <CornerDownLeft className="h-3 w-3" />
        </button>

        <Tooltip
          content={
            listening
              ? "Stop continuous hands-free Voice Mode (Esc)"
              : "Start continuous hands-free Voice Mode"
          }
        >
          <button
            type="button"
            onClick={listening ? stopVoiceMode : startVoiceMode}
            aria-pressed={listening}
            aria-label={listening ? "Stop Voice Mode" : "Start Voice Mode"}
            className={cn(
              "ff-focus relative inline-flex h-8 shrink-0 items-center gap-1.5 rounded-lg border px-3 text-xs font-medium transition-colors",
              listening
                ? "border-danger/60 bg-danger text-white hover:bg-danger/90"
                : "border-accent/35 bg-accent/12 text-accent-ink hover:bg-accent/20"
            )}
          >
            {listening ? (
              <>
                <Square className="h-2.5 w-2.5 fill-current" />
                Stop Voice
              </>
            ) : (
              <>
                <AudioLines className="h-3.5 w-3.5" />
                Voice Mode
              </>
            )}
          </button>
        </Tooltip>
      </form>

      {/* Slim live Voice Mode strip (waveform + stage + live partial transcript + Mute) */}
      <AnimatePresence initial={false}>
        {listening && (
          <motion.div
            key="voice-strip"
            initial={{ height: 0, opacity: 0 }}
            animate={{ height: "auto", opacity: 1 }}
            exit={{ height: 0, opacity: 0 }}
            transition={{ duration: 0.18, ease: [0.22, 1, 0.36, 1] }}
            className="overflow-hidden border-t border-accent/20 bg-accent/[0.06]"
          >
            <div className="flex items-center gap-3 px-4 py-2">
              <div className="flex shrink-0 items-center gap-2">
                <StatusDot
                  tone={voiceMuted ? "warning" : voiceStage === "hearing" || voiceStage === "processing" ? "accent" : "success"}
                  pulse={!voiceMuted}
                />
                <Waveform active={!voiceMuted} className="w-[68px]" />
                <span className="font-mono text-[11px] font-medium text-fg">
                  {VOICE_STAGE_LABEL[voiceStage]}
                </span>
              </div>

              <span className="h-3.5 w-px shrink-0 bg-line-strong" aria-hidden />

              <div className="min-w-0 flex-1 truncate text-xs text-fg-muted" aria-live="polite">
                {voiceMuted ? (
                  <span className="text-warning">Microphone muted — click Unmute to resume</span>
                ) : voicePartial ? (
                  <span className="font-medium text-fg">“{voicePartial}”</span>
                ) : (
                  <span className="text-fg-subtle">Speak naturally — live partial transcript appears here…</span>
                )}
              </div>

              <button
                type="button"
                onClick={toggleVoiceMute}
                aria-pressed={voiceMuted}
                className={cn(
                  "ff-focus inline-flex h-6 shrink-0 items-center gap-1 rounded-md border px-2 text-2xs font-medium transition-colors",
                  voiceMuted
                    ? "border-warning/40 bg-warning/15 text-warning"
                    : "border-line bg-surface/70 text-fg-muted hover:text-fg"
                )}
              >
                {voiceMuted ? <MicOff className="h-3 w-3" /> : <Mic className="h-3 w-3" />}
                {voiceMuted ? "Unmute" : "Mute"}
              </button>
            </div>
          </motion.div>
        )}
      </AnimatePresence>

      {isTauriRuntime && navigator.userAgent.includes("Linux") && !guideMode && !listening && (
        <div className="flex items-center gap-3 px-4 pb-3">
          <button type="button" disabled={choosing} onClick={choosePhoto}
            className="ff-focus inline-flex shrink-0 items-center gap-1.5 rounded-md border border-accent/30 bg-accent/10 px-2.5 py-1 text-xs font-medium text-accent-ink hover:bg-accent/20">
            <ImagePlus className="h-4 w-4" />{choosing ? "Choosing…" : "Select photo"}
          </button>
          <span className="text-xs text-fg-muted">
            {draft.startsWith('Remove the background from "/') ? "Press Run to save a transparent PNG beside the original." : "Remove a background locally, or say “Remove the background from sunset in Pictures”."}
          </span>
        </div>
      )}
      {/* Compact metadata strip */}
      <div className="flex flex-wrap items-center gap-1.5 border-t border-line bg-fg/[0.02] px-2.5 py-1.5">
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
              {voiceMode === "ptt" ? "PTT" : "Hands-free"}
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
