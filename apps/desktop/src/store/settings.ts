import { create } from "zustand";
import type { AppConfigDto } from "../api";
import { getIpcMode, ipc } from "../lib/ipc";
import {
  DEFAULT_ALLOW_APPS,
  DEFAULT_DENY_APPS,
  DEFAULT_DENY_SITES,
  POLICY_ROWS,
  type PolicyBehavior,
  type PolicyRow
} from "../mock/data";

export interface Redaction {
  id: string;
  label: string;
  x: number; // percentages of the primary display (0..100)
  y: number;
  w: number;
  h: number;
}

export interface Hotkeys {
  summon: string;
  pushToTalk: string;
  stop: string;
}

interface SettingsState {
  policy: PolicyRow[];
  allowApps: string[];
  denyApps: string[];
  denySites: string[];
  budgets: { maxSteps: number; maxMinutes: number; maxSpend: number; actionsPerSec: number };
  redactions: Redaction[];
  voice: { mic: string; engine: "whisper" | "moonshine" | "cloud"; model: string; tts: boolean; bargeIn: boolean };
  hotkeys: Hotkeys;
  twoTier: boolean;
  fastModel: string;
  plannerModel: string;
  webTools: boolean;
  storeScreenshots: boolean;
  rawConfig: AppConfigDto | null;

  syncFromConfig: (cfg: AppConfigDto) => void;
  persistConfig: (override?: Partial<AppConfigDto>) => Promise<void>;
  setBehavior: (id: string, b: PolicyBehavior) => void;
  addToList: (list: "allowApps" | "denyApps" | "denySites", value: string) => void;
  removeFromList: (list: "allowApps" | "denyApps" | "denySites", value: string) => void;
  setBudget: (key: keyof SettingsState["budgets"], value: number) => void;
  addRedaction: () => void;
  removeRedaction: (id: string) => void;
  setVoice: (patch: Partial<SettingsState["voice"]>) => void;
  setHotkey: (key: keyof Hotkeys, value: string) => void;
  patch: (p: Partial<Pick<SettingsState, "twoTier" | "fastModel" | "plannerModel" | "webTools" | "storeScreenshots">>) => void;
}

let redactionSeq = 2;

export const useSettings = create<SettingsState>((set, get) => {
  const persistLater = (override?: Partial<AppConfigDto>) => {
    if (getIpcMode() === "tauri") {
      void get().persistConfig(override);
    }
  };

  return {
    policy: POLICY_ROWS.map((r) => ({ ...r })),
    allowApps: [...DEFAULT_ALLOW_APPS],
    denyApps: [...DEFAULT_DENY_APPS],
    denySites: [...DEFAULT_DENY_SITES],
    budgets: { maxSteps: 40, maxMinutes: 10, maxSpend: 0.5, actionsPerSec: 4 },
    redactions: [
      { id: "r1", label: "Chat sidebar", x: 72, y: 8, w: 24, h: 60 },
      { id: "r2", label: "Notification area", x: 70, y: 0, w: 30, h: 6 }
    ],
    voice: { mic: "Built-in Mic (PipeWire)", engine: "whisper", model: "base.en", tts: false, bargeIn: true },
    hotkeys: { summon: "Ctrl+Shift+Space", pushToTalk: "Ctrl+Space", stop: "Esc Esc" },
    twoTier: true,
    fastModel: "qwen3-vl:4b",
    plannerModel: "gemini-3.5-flash-lite",
    webTools: false,
    storeScreenshots: false,
    rawConfig: null,

    syncFromConfig: (cfg) =>
      set((s) => ({
        rawConfig: cfg,
        allowApps: cfg.allow_apps,
        denyApps: cfg.deny_apps,
        webTools: cfg.allow_web_tools,
        redactions: cfg.redact_rects.map((r, idx) => ({
          id: `cfg-${idx}`,
          label: `Region ${idx + 1}`,
          x: Math.max(0, Math.min(95, Math.round((r.x / 1920) * 100))),
          y: Math.max(0, Math.min(95, Math.round((r.y / 1080) * 100))),
          w: Math.max(5, Math.min(100, Math.round((r.w / 1920) * 100))),
          h: Math.max(5, Math.min(100, Math.round((r.h / 1080) * 100)))
        })),
        budgets: {
          maxSteps: cfg.max_steps,
          maxMinutes: Math.max(1, Math.round(cfg.max_wall_secs / 60)),
          maxSpend: cfg.max_spend_usd,
          actionsPerSec: cfg.max_actions_per_sec
        },
        voice: { ...s.voice, tts: cfg.tts_enabled }
      })),

    persistConfig: async (override) => {
      if (getIpcMode() !== "tauri") return;
      const s = get();
      const base = s.rawConfig ?? (await ipc<AppConfigDto>("get_config"));
      const dto: AppConfigDto = {
        ...base,
        allow_web_tools: s.webTools,
        max_steps: Math.max(1, Math.round(s.budgets.maxSteps)),
        max_wall_secs: Math.max(30, Math.round(s.budgets.maxMinutes * 60)),
        max_spend_usd: Math.max(0, s.budgets.maxSpend),
        max_actions_per_sec: Math.max(0.2, s.budgets.actionsPerSec),
        allow_apps: s.allowApps,
        deny_apps: s.denyApps,
        tts_enabled: s.voice.tts,
        ...override
      };
      set({ rawConfig: dto });
      await ipc<void>("save_config", { dto });
    },

    setBehavior: (id, behavior) =>
      set((s) => ({ policy: s.policy.map((r) => (r.id === id && !r.locked ? { ...r, behavior } : r)) })),

    addToList: (list, value) => {
      set((s) => {
        const v = value.trim();
        if (!v || s[list].includes(v)) return {};
        return { [list]: [...s[list], v] } as Partial<SettingsState>;
      });
      if (list === "allowApps" || list === "denyApps") persistLater();
    },

    removeFromList: (list, value) => {
      set((s) => ({ [list]: s[list].filter((x) => x !== value) }) as Partial<SettingsState>);
      if (list === "allowApps" || list === "denyApps") persistLater();
    },

    setBudget: (key, value) => {
      set((s) => ({ budgets: { ...s.budgets, [key]: value } }));
      persistLater();
    },

    addRedaction: () =>
      set((s) => ({
        redactions: [
          ...s.redactions,
          { id: `r${++redactionSeq}`, label: `Region ${redactionSeq}`, x: 8 + ((redactionSeq * 9) % 50), y: 30, w: 22, h: 18 }
        ]
      })),

    removeRedaction: (id) => set((s) => ({ redactions: s.redactions.filter((r) => r.id !== id) })),

    setVoice: (patch) => {
      set((s) => ({ voice: { ...s.voice, ...patch } }));
      if ("tts" in patch) persistLater();
    },

    setHotkey: (key, value) => set((s) => ({ hotkeys: { ...s.hotkeys, [key]: value } })),

    patch: (p) => {
      set(p);
      if ("webTools" in p) persistLater();
    }
  };
});
