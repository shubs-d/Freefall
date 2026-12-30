import { create } from "zustand";
import type { AppConfigDto, DoctorReport, ProfileSummary, RuntimeSnapshot } from "../api";
import { getIpcMode, ipc, type ConnectionTest, type LocalModel } from "../lib/ipc";
import {
  CONFIRMATION_EXAMPLES,
  INITIAL_FILES,
  MODELS,
  VOICE_FINAL,
  VOICE_TRANSCRIPT,
  type Confirmation,
  type FileItem,
  type ModelOption
} from "../mock/data";
import { useSettings } from "./settings";

export type SurfaceId = "command" | "overlay" | "safety" | "onboarding" | "control";
export type ThemePref = "dark" | "light" | "system";
export type Preset = "careful" | "balanced" | "fast";
export type VoiceMode = "ptt" | "handsfree";
export type VoiceStage = "idle" | "listening" | "hearing" | "processing" | "muted";
export type AgentStatus = "idle" | "listening" | "thinking" | "acting" | "paused" | "done" | "stopped";
export type SceneId = "files" | "photos";

export interface LogEntry {
  id: number;
  t: number; // ms since run start
  clock: string; // HH:MM:SS
  kind: "intent" | "action" | "policy" | "verify" | "user" | "system";
  category: "commands" | "actions" | "system";
  text: string;
  detail?: string;
}

export interface Telemetry {
  captureMs: number;
  encodeMs: number;
  ttftMs: number;
  actuateMs: number;
  settleMs: number;
  fps: number;
  tokens: number;
  costUsd: number;
  steps: number;
}

export interface Annotation {
  id: string;
  target: string; // data-ff-target id
  step: number;
  label: string;
  detail?: string;
  placement: "left" | "right" | "top" | "bottom";
  shape: "box" | "circle";
}

interface FilesScene {
  items: FileItem[];
  selected: string | null;
  renaming: string | null;
  renameText: string;
}

const EMPTY_TELEMETRY: Telemetry = {
  captureMs: 0,
  encodeMs: 0,
  ttftMs: 0,
  actuateMs: 0,
  settleMs: 0,
  fps: 0,
  tokens: 0,
  costUsd: 0,
  steps: 0
};

const freshFiles = (): FilesScene => ({
  items: INITIAL_FILES.map((f) => ({ ...f })),
  selected: null,
  renaming: null,
  renameText: ""
});

/** Maps UI model option -> keychain / test_provider_connection provider key. */
export function providerKeyForModel(m: ModelOption): string {
  const p = m.provider.toLowerCase();
  if (p.includes("ollama")) return "ollama";
  if (p.includes("lm studio")) return "lmstudio";
  if (p.includes("gemini")) return "gemini";
  if (p.includes("anthropic")) return "anthropic";
  if (p.includes("openai")) return "openai";
  if (p.includes("groq")) return "groq";
  return p;
}

export interface ModelAvailability {
  available: boolean;
  label: string;
  tone: "success" | "warning" | "neutral";
}

/** Computes real host readiness for a model (server running + pulled, or API key stored). */
export function getModelAvailability(
  m: ModelOption,
  doctor: DoctorReport | null,
  localServers: LocalModel[],
  providerTests: Record<string, ConnectionTest>
): ModelAvailability {
  const key = providerKeyForModel(m);
  const tested = providerTests[key];

  if (m.local) {
    const srv = localServers.find((s) => s.server === key);
    if (!srv) {
      const running = key === "ollama" ? Boolean(doctor?.ollama_running) : Boolean(doctor?.lmstudio_running);
      return running
        ? { available: true, label: "Running", tone: "success" }
        : { available: false, label: "Offline", tone: "neutral" };
    }
    if (!srv.running) {
      return { available: false, label: "Offline", tone: "neutral" };
    }
    const pulled = srv.models.some((x) => x.id === m.id);
    if (!pulled) {
      return { available: false, label: "Not pulled", tone: "warning" };
    }
    return { available: true, label: "Ready", tone: "success" };
  }

  const hasKey = Boolean(doctor?.configured_keys.includes(key));
  if (!hasKey) {
    return { available: false, label: "No API key", tone: "neutral" };
  }
  if (tested) {
    return tested.ok
      ? { available: true, label: `Verified · ${tested.latencyMs}ms`, tone: "success" }
      : { available: false, label: "Auth failed", tone: "warning" };
  }
  return { available: true, label: "Key stored", tone: "success" };
}

/** Maps UI model option -> Rust `parse_provider` key. */
export function providerArgForModel(m: ModelOption): string {
  const p = m.provider.toLowerCase();
  if (p.includes("gemini")) return "gemini";
  if (p.includes("anthropic")) return "anthropic";
  if (p.includes("groq")) return "groq";
  return "openai_compat";
}

function classifyBackendEvent(line: string): { kind: LogEntry["kind"]; category: LogEntry["category"] } {
  if (line.startsWith("[command]") || line.startsWith("[steering]") || line.startsWith("[voice")) {
    return { kind: "user", category: "commands" };
  }
  if (line.startsWith("[policy:")) return { kind: "policy", category: "actions" };
  if (line.startsWith("[complete]") || line.startsWith("[result]")) return { kind: "verify", category: "actions" };
  if (line.startsWith("[act]")) return { kind: "action", category: "actions" };
  if (line.startsWith("[narration]")) return { kind: "intent", category: "actions" };
  if (line.startsWith("[takeover]")) return { kind: "user", category: "system" };
  return { kind: "system", category: "system" };
}

function nowClock(): string {
  return new Date().toTimeString().slice(0, 8);
}

function categoryForKind(kind: LogEntry["kind"]): LogEntry["category"] {
  if (kind === "user") return "commands";
  if (kind === "action" || kind === "intent" || kind === "policy" || kind === "verify") return "actions";
  return "system";
}

export interface FreefallState {
  // Shell
  surface: SurfaceId;
  theme: ThemePref;
  // Backend metadata (populated in live Tauri mode)
  doctor: DoctorReport | null;
  profiles: ProfileSummary[];
  localServers: LocalModel[];
  providerTests: Record<string, ConnectionTest>;
  lastError: string | null;
  lastOutcome: string | null;
  taskProgress: Pick<RuntimeSnapshot, "outcome_kind" | "route" | "elapsed_ms"> | null;
  // Command bar
  commandOpen: boolean;
  draft: string;
  preset: Preset;
  guideMode: boolean;
  voiceMode: VoiceMode;
  listening: boolean;
  voiceStage: VoiceStage;
  voicePartial: string;
  voiceMuted: boolean;
  modelId: string;
  // Runtime
  status: AgentStatus;
  resumeStatus: AgentStatus | null;
  caption: string;
  takeover: boolean;
  scene: SceneId;
  files: FilesScene;
  cursorTarget: string | null;
  clickSeq: number;
  annotations: Annotation[];
  log: LogEntry[];
  telemetry: Telemetry;
  devHud: boolean;
  cursorSpeed: number; // 0.5 (slow) .. 2 (fast)
  // Safety
  confirmation: Confirmation | null;
  lastDecision: string | null;
  // Onboarding
  onboardingStep: number;

  setSurface: (s: SurfaceId) => void;
  setTheme: (t: ThemePref) => void;
  setCommandOpen: (open: boolean) => void;
  setDraft: (d: string) => void;
  setPreset: (p: Preset) => void;
  setGuideMode: (g: boolean) => void;
  setVoiceMode: (m: VoiceMode) => void;
  setModel: (id: string) => void;
  setDevHud: (v: boolean) => void;
  setCursorSpeed: (v: number) => void;
  setOnboardingStep: (n: number) => void;
  clearError: () => void;

  hydrateFromBackend: () => Promise<void>;
  refreshReadiness: () => Promise<void>;
  testProvider: (provider: string, opts?: { model?: string; secret?: string }) => Promise<ConnectionTest>;
  removeProviderKey: (provider: string) => Promise<void>;
  pollBackendSnapshot: () => Promise<void>;
  submitCommand: (text?: string) => void;
  startDemo: (scene: SceneId, prompt?: string) => void;
  simulateVoice: () => void;
  cancelVoice: () => void;
  startVoiceMode: () => void;
  stopVoiceMode: () => void;
  toggleVoiceMute: () => void;
  clearLog: () => void;
  pause: () => void;
  resume: () => void;
  stop: (reason?: string) => void;
  simulateTakeover: () => void;
  resetRun: () => void;
  requestConfirmation: (id: string) => void;
  resolveConfirmation: (decision: "allow" | "deny", always?: boolean) => void;
}

export const selectModel = (s: FreefallState): ModelOption =>
  MODELS.find((m) => m.id === s.modelId) ?? MODELS[0];

/* ------------------------------------------------------------------------ */
/* Scripted mock runner (browser preview only)                               */
/* ------------------------------------------------------------------------ */
class Cancelled extends Error {}
let runToken = 0;
let runStartedAt = 0;
let logSeq = 0;
let voiceToken = 0;

const PRESET_FACTOR: Record<Preset, number> = { careful: 1.4, balanced: 1, fast: 0.7 };
const PRESET_FPS: Record<Preset, number> = { careful: 5, balanced: 8, fast: 12 };

export const useFreefall = create<FreefallState>((set, get) => {
  const wait = async (ms: number, token: number) => {
    let left = ms * PRESET_FACTOR[get().preset];
    while (left > 0) {
      await new Promise((r) => setTimeout(r, 40));
      if (token !== runToken) throw new Cancelled();
      if (get().status !== "paused") left -= 40;
    }
  };

  const apply = (partial: Partial<FreefallState>) => {
    const s = get();
    if (s.status === "paused" && partial.status) {
      const { status, ...rest } = partial;
      set({ ...rest, resumeStatus: status });
    } else {
      set(partial);
    }
  };

  const log = (kind: LogEntry["kind"], text: string, detail?: string) => {
    const entry: LogEntry = {
      id: ++logSeq,
      t: runStartedAt ? Date.now() - runStartedAt : 0,
      clock: nowClock(),
      kind,
      category: categoryForKind(kind),
      text,
      detail
    };
    set((s) => ({ log: [...s.log.slice(-200), entry] }));
  };

  const tick = (action: boolean) => {
    const p = get().preset;
    const f = PRESET_FACTOR[p];
    const local = selectModel(get()).local;
    const jitter = (base: number, spread: number) => Math.round(base + Math.random() * spread);
    set((s) => ({
      telemetry: {
        captureMs: jitter(9 * f, 6),
        encodeMs: jitter(8 * f, 5),
        ttftMs: jitter((local ? 640 : 380) * f, 160),
        actuateMs: action ? jitter(32, 30) : 0,
        settleMs: action ? jitter(180 * f, 90) : 0,
        fps: PRESET_FPS[p],
        tokens: s.telemetry.tokens + jitter(1500, 600),
        costUsd: local ? 0 : s.telemetry.costUsd + 0.00011 + Math.random() * 0.00006,
        steps: s.telemetry.steps + 1
      }
    }));
  };

  const typeInto = async (text: string, token: number) => {
    for (let i = 1; i <= text.length; i++) {
      await wait(48, token);
      set((s) => ({ files: { ...s.files, renameText: text.slice(0, i) } }));
    }
  };

  const runFiles = async (token: number) => {
    apply({ status: "thinking", caption: "Reading the screen" });
    log("intent", "Plan: rename report.pdf → Q4-report.pdf", "3 steps · batchable");
    tick(false);
    await wait(900, token);

    apply({ status: "acting", caption: "Selecting report.pdf in Files", cursorTarget: "file-report" });
    log("policy", "click → reversible · auto");
    await wait(750, token);
    set((s) => ({ clickSeq: s.clickSeq + 1, files: { ...s.files, selected: "report" } }));
    log("action", "click “report.pdf”", "a11y match · ListItem");
    tick(true);
    await wait(450, token);

    apply({ caption: "Renaming with F2" });
    set((s) => ({ files: { ...s.files, renaming: "report", renameText: "" } }));
    log("action", "key F2");
    await wait(300, token);

    apply({ caption: "Typing the new name", cursorTarget: "file-report-name" });
    await typeInto("Q4-report.pdf", token);
    log("action", "type “Q4-report.pdf”");
    tick(true);
    await wait(250, token);

    apply({ caption: "Confirming the rename" });
    set((s) => ({
      files: {
        ...s.files,
        renaming: null,
        items: s.files.items.map((f) => (f.id === "report" ? { ...f, name: "Q4-report.pdf" } : f))
      }
    }));
    log("action", "key Enter");
    await wait(400, token);

    apply({ status: "thinking", caption: "Verifying the result" });
    tick(false);
    await wait(700, token);
    log("verify", "Frame diff 3.1% · name updated");
    apply({ status: "done", caption: "Renamed to Q4-report.pdf" });
    log("system", "Done");
  };

  const runPhotos = async (token: number) => {
    apply({ status: "thinking", caption: "Finding the crop tool" });
    log("intent", "Guide mode: point & explain, no clicks");
    log("policy", "Guide mode · mutating input blocked");
    tick(false);
    await wait(900, token);

    apply({ status: "acting", caption: "Pointing at the Crop tool", cursorTarget: "tool-crop" });
    log("action", "read_screen", "OCR 38 boxes · a11y 112 nodes");
    await wait(700, token);
    set({
      annotations: [
        {
          id: "a1",
          target: "tool-crop",
          step: 1,
          label: "Pick the Crop tool",
          detail: "Shortcut: Shift + C",
          placement: "right",
          shape: "box"
        }
      ]
    });
    log("action", "annotate box “Crop tool”");
    tick(false);
    await wait(1100, token);

    apply({ caption: "Drag the corners to frame it", cursorTarget: "photo-handle" });
    set((s) => ({
      annotations: [
        ...s.annotations,
        {
          id: "a2",
          target: "photo-handle",
          step: 2,
          label: "Drag a corner handle",
          detail: "Hold Shift to keep the ratio",
          placement: "left",
          shape: "circle"
        }
      ]
    }));
    log("action", "annotate circle “corner handle”");
    await wait(1100, token);

    apply({ caption: "Press Enter to apply the crop", cursorTarget: "btn-apply" });
    set((s) => ({
      annotations: [
        ...s.annotations,
        { id: "a3", target: "btn-apply", step: 3, label: "Apply", detail: "or press Enter", placement: "top", shape: "box" }
      ]
    }));
    log("action", "annotate box “Apply”");
    tick(false);
    await wait(600, token);
    apply({ status: "done", caption: "Your turn — follow the 3 steps" });
    log("system", "Guidance shown · 0 clicks executed");
  };

  return {
    surface: "command",
    theme: "dark",
    doctor: null,
    profiles: [],
    localServers: [],
    providerTests: {},
    lastError: null,
    lastOutcome: null,
    taskProgress: null,
    commandOpen: true,
    draft: "",
    preset: "balanced",
    guideMode: false,
    voiceMode: "ptt",
    listening: false,
    voiceStage: "idle",
    voicePartial: "",
    voiceMuted: false,
    modelId: MODELS[0].id,
    status: "idle",
    resumeStatus: null,
    caption: "Ready",
    takeover: false,
    scene: "files",
    files: freshFiles(),
    cursorTarget: null,
    clickSeq: 0,
    annotations: [],
    log: [],
    telemetry: EMPTY_TELEMETRY,
    devHud: true,
    cursorSpeed: 1,
    confirmation: null,
    lastDecision: null,
    onboardingStep: 0,

    setSurface: (surface) => {
      set({ surface });
      if (surface === "command") set({ commandOpen: true });
      if (surface === "safety" && !get().confirmation) get().requestConfirmation(CONFIRMATION_EXAMPLES[0].id);
    },
    setTheme: (theme) => set({ theme }),
    setCommandOpen: (commandOpen) => set({ commandOpen }),
    setDraft: (draft) => set({ draft }),
    setPreset: (preset) => {
      set({ preset });
      if (getIpcMode() === "tauri") {
        void useSettings.getState().persistConfig({ preset });
      }
    },
    setGuideMode: (guideMode) => set({ guideMode }),
    setVoiceMode: (voiceMode) => set({ voiceMode }),
    setModel: (modelId) => {
      set({ modelId });
      if (getIpcMode() === "tauri") {
        const m = MODELS.find((x) => x.id === modelId);
        if (m) {
          void useSettings.getState().persistConfig({
            model: m.id,
            provider_name: m.provider.toLowerCase(),
            ...(m.local
              ? {
                  base_url:
                    m.provider === "LM Studio" ? "http://127.0.0.1:1234/v1" : "http://127.0.0.1:11434/v1"
                }
              : {})
          });
        }
      }
    },
    setDevHud: (devHud) => set({ devHud }),
    setCursorSpeed: (cursorSpeed) => set({ cursorSpeed }),
    setOnboardingStep: (onboardingStep) => set({ onboardingStep }),
    clearError: () => set({ lastError: null }),

    hydrateFromBackend: async () => {
      try {
        const [doctor, cfg, profiles, localServers] = await Promise.all([
          ipc<DoctorReport>("get_doctor_report"),
          ipc<AppConfigDto>("get_config"),
          ipc<ProfileSummary[]>("list_profiles"),
          ipc<LocalModel[]>("list_local_models")
        ]);
        useSettings.getState().syncFromConfig(cfg);
        const matched = MODELS.find((m) => m.id === cfg.model)?.id ?? MODELS[0].id;
        set({
          doctor,
          profiles,
          localServers,
          preset: cfg.preset,
          modelId: matched,
          ...(getIpcMode() === "tauri" && !cfg.first_run_acknowledged ? { surface: "onboarding" } : {})
        });
      } catch (err) {
        set({ lastError: `Backend startup: ${String(err)}` });
      }
    },

    refreshReadiness: async () => {
      try {
        const [doctor, localServers] = await Promise.all([
          ipc<DoctorReport>("get_doctor_report"),
          ipc<LocalModel[]>("list_local_models")
        ]);
        set({ doctor, localServers });
      } catch (err) {
        set({ lastError: `Readiness check failed: ${String(err)}` });
      }
    },

    testProvider: async (provider, opts) => {
      const res = await ipc<ConnectionTest>("test_provider_connection", {
        provider,
        model: opts?.model ?? null,
        secret: opts?.secret ?? null
      });
      set((s) => ({
        providerTests: { ...s.providerTests, [provider.toLowerCase()]: res }
      }));
      await get().refreshReadiness();
      return res;
    },

    removeProviderKey: async (provider) => {
      await ipc<void>("delete_keychain_key", { account: provider.toLowerCase() });
      set((s) => {
        const next = { ...s.providerTests };
        delete next[provider.toLowerCase()];
        return { providerTests: next };
      });
      await get().refreshReadiness();
    },

    pollBackendSnapshot: async () => {
      if (getIpcMode() !== "tauri") return;
      try {
        const snap = await ipc<RuntimeSnapshot>("get_runtime_snapshot");
        const mappedStatus: AgentStatus =
          snap.status === "running"
            ? "acting"
            : snap.status === "paused"
              ? "paused"
              : snap.status === "stopped" || snap.outcome_kind === "failed" || snap.outcome_kind === "stopped"
                ? "stopped"
                : snap.outcome_kind === "done"
                  ? "done"
                  : "idle";

        const latest = snap.timings[snap.timings.length - 1];
        const totalTokens = snap.timings.reduce((acc, t) => acc + t.usage.input_tokens + t.usage.output_tokens, 0);
        const totalCost = snap.timings.reduce((acc, t) => acc + t.cost_usd, 0);
        const takeover =
          snap.status === "paused" && snap.events.some((line) => line.text.includes("[takeover]"));

        let started: number | undefined;
        const mappedLog: LogEntry[] = snap.events.map(({text, at_ms}, idx) => {
          if (text.startsWith("[command]")) started = at_ms;
          const elapsed = started === undefined ? 0 : Math.max(0, at_ms - started);
          if (/^\[(result|failed|stopped)\]/.test(text)) started = undefined;
          const { kind, category } = classifyBackendEvent(text);
          return {
            id: idx + 1,
            t: elapsed,
            clock: new Date(at_ms).toTimeString().slice(0, 8),
            kind,
            category,
            text
          };
        });

        set({
          status: mappedStatus,
          listening: snap.voice_listening,
          voiceStage: snap.voice_stage ?? (snap.voice_listening ? "listening" : "idle"),
          voicePartial: snap.voice_partial ?? "",
          voiceMuted: snap.voice_muted ?? false,
          caption: snap.caption || "Ready",
          lastOutcome: snap.last_outcome,
          taskProgress: { route: snap.route, outcome_kind: snap.outcome_kind, elapsed_ms: snap.elapsed_ms },
          takeover,
          log: mappedLog,
          telemetry: latest
            ? {
                captureMs: latest.capture_ms,
                encodeMs: latest.encode_ms,
                ttftMs: latest.ttft_ms,
                actuateMs: latest.actuate_ms,
                settleMs: latest.settle_ms,
                fps: PRESET_FPS[get().preset],
                tokens: totalTokens,
                costUsd: totalCost,
                steps: snap.timings.length
              }
            : EMPTY_TELEMETRY
        });
      } catch {
        // Ignore transient poll errors
      }
    },

    submitCommand: (text) => {
      const prompt = (text ?? get().draft).trim();
      if (!prompt) return;

      if (getIpcMode() === "tauri") {
        const s = get();
        set({ draft: "", lastError: null });
        if (s.status === "acting" || s.status === "thinking") {
          void ipc<void>("steer_task", { text: prompt }).catch((err) =>
            set({ lastError: `Steer failed: ${String(err)}` })
          );
          return;
        }
        const model = selectModel(s);
        const provider = providerArgForModel(model);
        set({ status: "thinking", caption: "Choosing how to run the command", lastOutcome: null, taskProgress: null });
        void ipc<void>("start_task", {
          prompt,
          provider,
          model: model.id,
          preset: s.preset,
          guide: s.guideMode,
          dryRun: false
        }).catch((err) => set({ lastError: `Start failed: ${String(err)}`, status: "idle" }));
        return;
      }

      get().cancelVoice();
      const scene: SceneId = get().guideMode || /crop|photo|show me/i.test(prompt) ? "photos" : "files";
      set({ surface: "overlay", draft: "" });
      get().startDemo(scene, prompt);
    },

    startDemo: (scene, prompt) => {
      if (getIpcMode() === "tauri") {
        const defaultPrompt =
          scene === "photos" ? "Show me how to crop this photo" : "Describe what is currently on my screen";
        const model = selectModel(get());
        set({
          scene,
          guideMode: scene === "photos" ? true : get().guideMode,
          status: "thinking",
          caption: (prompt ?? defaultPrompt).slice(0, 48),
          lastError: null
        });
        void ipc<void>("start_task", {
          prompt: prompt ?? defaultPrompt,
          provider: providerArgForModel(model),
          model: model.id,
          preset: get().preset,
          guide: scene === "photos" ? true : get().guideMode,
          dryRun: scene === "files"
        }).catch((err) => set({ lastError: `Demo failed: ${String(err)}`, status: "idle" }));
        return;
      }

      const token = ++runToken;
      runStartedAt = Date.now();
      set({
        scene,
        guideMode: scene === "photos" ? true : get().guideMode,
        files: freshFiles(),
        annotations: [],
        cursorTarget: null,
        telemetry: EMPTY_TELEMETRY,
        takeover: false,
        resumeStatus: null,
        status: "thinking",
        caption: "Starting…"
      });
      log(
        "user",
        prompt ?? (scene === "photos" ? "Show me how to crop this photo" : "Rename report.pdf to Q4-report.pdf")
      );
      const runner = scene === "photos" ? runPhotos : runFiles;
      runner(token).catch((err) => {
        if (!(err instanceof Cancelled)) console.error(err);
      });
    },

    startVoiceMode: () => {
      if (getIpcMode() === "tauri") {
        const model = selectModel(get());
        set({ listening: true, voiceStage: "listening", voiceMuted: false, voicePartial: "", lastError: null });
        const mode = get().draft.trim().match(/^\/workflow(?: --(?:model|ollama|local))?(?=\s|$)/)?.[0];
        void ipc<boolean>("start_voice_mode", {
          model: model.id,
          workflow: get().guideMode ? null : mode ?? null,
          provider: providerArgForModel(model),
          guide: get().guideMode
        })
          .then((active) =>
            set({
              listening: active,
              voiceStage: active ? "listening" : "idle",
              lastError: null
            })
          )
          .catch((err) =>
            set({
              lastError: `Voice Mode error: ${String(err)}`,
              listening: false,
              voiceStage: "idle"
            })
          );
        return;
      }

      const token = ++voiceToken;
      set({
        listening: true,
        voiceMode: "handsfree",
        voiceStage: "listening",
        voiceMuted: false,
        voicePartial: "",
        commandOpen: true
      });
      log("system", "Voice Mode started (hands-free)");
      const words = VOICE_TRANSCRIPT.split(" ");
      setTimeout(() => {
        if (token !== voiceToken || get().voiceMuted) return;
        set({ voiceStage: "hearing" });
      }, 300);
      words.forEach((_, i) => {
        setTimeout(() => {
          if (token !== voiceToken || get().voiceMuted) return;
          set({ voiceStage: "processing", voicePartial: words.slice(0, i + 1).join(" ") });
        }, 280 * (i + 1) + 200);
      });
      setTimeout(() => {
        if (token !== voiceToken || get().voiceMuted) return;
        set({ voicePartial: VOICE_FINAL, voiceStage: "listening" });
        log("user", VOICE_FINAL, "voice");
      }, 280 * (words.length + 1) + 450);
    },

    stopVoiceMode: () => {
      voiceToken++;
      if (getIpcMode() === "tauri") {
        void ipc<boolean>("stop_voice_mode").catch(() => {});
      } else if (get().listening) {
        log("system", "Voice Mode stopped");
      }
      set({ listening: false, voiceStage: "idle", voicePartial: "", voiceMuted: false });
    },

    toggleVoiceMute: () => {
      const next = !get().voiceMuted;
      if (getIpcMode() === "tauri") {
        void ipc<boolean>("set_voice_muted", { muted: next }).catch(() => {});
      } else {
        log("system", next ? "Voice Mode muted" : "Voice Mode unmuted");
      }
      set({
        voiceMuted: next,
        voiceStage: next ? "muted" : get().listening ? "listening" : "idle",
        voicePartial: next ? "" : get().voicePartial
      });
    },

    clearLog: () => {
      if (getIpcMode() === "tauri") {
        void ipc<void>("clear_activity_log").catch(() => {});
      }
      set({ log: [] });
    },

    simulateVoice: () => {
      get().startVoiceMode();
    },

    cancelVoice: () => {
      get().stopVoiceMode();
    },

    pause: () => {
      if (getIpcMode() === "tauri") {
        void ipc<void>("pause_task");
        set({ status: "paused" });
        return;
      }
      const s = get();
      if (s.status === "paused" || s.status === "idle" || s.status === "done" || s.status === "stopped") return;
      set({ resumeStatus: s.status, status: "paused" });
    },

    resume: () => {
      if (getIpcMode() === "tauri") {
        void ipc<void>("resume_task");
        set({ status: "acting", takeover: false });
        return;
      }
      const s = get();
      if (s.status !== "paused") return;
      set({ status: s.resumeStatus ?? "acting", resumeStatus: null, takeover: false });
      log("user", "Resumed");
    },

    stop: (reason = "Stopped by you") => {
      if (getIpcMode() === "tauri") {
        void ipc<void>("stop_task");
        set({ status: "stopped", caption: reason, takeover: false });
        return;
      }
      runToken++;
      const s = get();
      if (s.status === "idle") return;
      set({ status: "stopped", caption: reason, takeover: false, resumeStatus: null, cursorTarget: null });
      log("system", reason);
    },

    simulateTakeover: () => {
      const s = get();
      if (s.status !== "thinking" && s.status !== "acting") return;
      set({ resumeStatus: s.status, status: "paused", takeover: true });
      log("user", "Physical input detected · paused in 38 ms");
    },

    resetRun: () => {
      runToken++;
      set({
        status: "idle",
        caption: "Ready",
        files: freshFiles(),
        annotations: [],
        cursorTarget: null,
        log: [],
        telemetry: EMPTY_TELEMETRY,
        takeover: false,
        lastError: null
      });
    },

    requestConfirmation: (id) => {
      const c = CONFIRMATION_EXAMPLES.find((x) => x.id === id) ?? CONFIRMATION_EXAMPLES[0];
      set({ confirmation: c, lastDecision: null });
    },

    resolveConfirmation: (decision, always) => {
      const c = get().confirmation;
      if (!c) return;
      const msg =
        decision === "allow"
          ? `Allowed once${always ? ` · always allow in ${c.app}` : ""}`
          : "Denied — Freefall will find another way or ask you";
      set({ confirmation: null, lastDecision: msg });
    }
  };
});
