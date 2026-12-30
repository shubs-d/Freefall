import type {
  AppConfigDto,
  AuditSessionSummary,
  AuditTimelineItem,
  DoctorReport,
  NoteDto,
  ProfileSummary,
  RuntimeSnapshot
} from "../api";
import { MOCK_DOCTOR, MOCK_LOCAL_MODELS, MOCK_NOTES, MOCK_SESSIONS, MOCK_TIMELINES } from "../mock/data";
import { sleep } from "./utils";

/**
 * Thin IPC layer used by every UI surface.
 *
 * - Automatically defaults to `"tauri"` when running inside the native Tauri 2
 *   webview (`__TAURI_INTERNALS__` present), forwarding directly to the Rust
 *   `#[tauri::command]` handlers in `apps/desktop/src-tauri/src/main.rs`.
 * - Defaults to `"mock"` in a regular browser (`bun run dev`) so all 5 surfaces
 *   remain previewable without a Rust host.
 */
export type IpcMode = "mock" | "tauri";

export const isTauriRuntime =
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in (window as unknown as Record<string, unknown>);

let mode: IpcMode = isTauriRuntime ? "tauri" : "mock";
export const getIpcMode = () => mode;
export const setIpcMode = (next: IpcMode) => {
  if (next === "tauri" && !isTauriRuntime) throw new Error("Not running inside Tauri");
  mode = next;
};

export interface LocalModel {
  server: "ollama" | "lmstudio";
  port: number;
  running: boolean;
  models: { id: string; vision: boolean; sizeGb: number }[];
}

export interface ConnectionTest {
  ok: boolean;
  latencyMs: number;
  vision: boolean;
  toolCalling: boolean;
  message: string;
}

export interface EnvironmentProfileDto {
  schema_version: number;
  id: string;
  display_name: string;
  window_manager: {
    style: "tiling" | "floating";
    has_titlebars: boolean;
    focus_follows_mouse: boolean;
  };
  clipboard: {
    copy: string;
    paste: string;
    cut: string;
    terminal_paste: string;
    select_all: string;
  };
  navigation: {
    launcher: string;
    close_window: string;
    switch_window: string;
    focus_directions: { left: string; right: string; up: string; down: string };
    workspace_switch: string;
    toggle_fullscreen: string;
    toggle_float: string;
  };
  apps: {
    name: string;
    category: string;
    launch_shortcut: string;
    launch_command: string;
    notes: string;
  }[];
  restricted_shortcuts: {
    keys: string;
    reason: string;
    policy_action: "confirm" | "deny";
  }[];
  custom_instructions: string[];
}

export interface ResolvedEnvironmentDto {
  profile: EnvironmentProfileDto;
  detected_id: string;
  live_bindings_count: number;
  user_override_applied: boolean;
  collisions: {
    configured_hotkey: string;
    conflicting_binding: string;
    description: string;
  }[];
}

export interface CalibrationResult {
  meanStepMs: number;
  groundingHits: number;
  groundingTotal: number;
  recommendedPreset: "careful" | "balanced" | "fast" | null;
}

// In-memory state so mock mutations persist for the lifetime of a browser preview.
let notes: NoteDto[] = structuredClone(MOCK_NOTES);
let sessions: AuditSessionSummary[] = structuredClone(MOCK_SESSIONS);

type Handler = (args: Record<string, unknown>) => unknown;

const mockHandlers: Record<string, Handler> = {
  get_doctor_report: (): DoctorReport => MOCK_DOCTOR,
  get_config: (): AppConfigDto => ({
    preset: "balanced",
    provider_name: "ollama",
    base_url: "http://127.0.0.1:11434/v1",
    model: "qwen3-vl:4b",
    allow_web_tools: false,
    max_steps: 40,
    max_wall_secs: 600,
    max_spend_usd: 0.5,
    max_actions_per_sec: 4,
    first_run_acknowledged: true,
    allow_apps: ["Files", "Text Editor", "Firefox", "Notepad"],
    deny_apps: ["KeePassXC", "1Password", "Bitwarden", "Seahorse", "Windows Security"],
    redact_rects: [],
    tts_enabled: false
  }),
  save_config: () => undefined,
  acknowledge_first_run: () => undefined,
  list_profiles: (): ProfileSummary[] => [],
  set_keychain_key: () => undefined,
  delete_keychain_key: () => undefined,
  start_task: () => undefined,
  steer_task: () => undefined,
  pause_task: () => undefined,
  resume_task: () => undefined,
  stop_task: () => undefined,
  get_runtime_snapshot: (): RuntimeSnapshot => ({
    status: "idle",
    voice_listening: false,
    voice_stage: "idle",
    voice_partial: "",
    voice_muted: false,
    caption: "Ready",
    last_outcome: null,
    outcome_kind: null,
    route: null,
    elapsed_ms: 0,
    events: [],
    timings: []
  }),
  toggle_voice_listener: () => false,
  start_voice_mode: () => true,
  stop_voice_mode: () => false,
  set_voice_muted: ({ muted }) => Boolean(muted),
  clear_activity_log: () => undefined,
  list_notes: (): NoteDto[] => notes,
  save_note: ({ app, content }) => {
    const idx = notes.findIndex((n) => n.app === app);
    const next = { app: String(app), content: String(content) };
    notes = idx >= 0 ? notes.map((n, i) => (i === idx ? next : n)) : [...notes, next];
  },
  delete_note: ({ app }) => {
    notes = notes.filter((n) => n.app !== app);
  },
  list_audit_sessions: (): AuditSessionSummary[] => sessions,
  load_audit_timeline: ({ path }): AuditTimelineItem[] => MOCK_TIMELINES[String(path)] ?? [],
  delete_all_audits: (): number => {
    const n = sessions.length;
    sessions = [];
    return n;
  },
  list_local_models: (): LocalModel[] => MOCK_LOCAL_MODELS,
  test_provider_connection: ({ provider }): ConnectionTest => ({
    ok: true,
    latencyMs: provider === "ollama" ? 186 : 412,
    vision: true,
    toolCalling: true,
    message: "Connected"
  }),
  run_calibration: (): CalibrationResult => ({
    meanStepMs: 1848,
    groundingHits: 2,
    groundingTotal: 2,
    recommendedPreset: "balanced"
  }),
  get_environment_profile: (): ResolvedEnvironmentDto => ({
    detected_id: "omarchy-hyprland",
    live_bindings_count: 42,
    user_override_applied: false,
    collisions: [],
    profile: {
      schema_version: 1,
      id: "omarchy-hyprland",
      display_name: "Omarchy · Hyprland (Wayland)",
      window_manager: { style: "tiling", has_titlebars: false, focus_follows_mouse: true },
      clipboard: {
        copy: "Super+C",
        paste: "Super+V",
        cut: "Super+X",
        terminal_paste: "Super+V",
        select_all: "Ctrl+A"
      },
      navigation: {
        launcher: "Super+Space",
        close_window: "Super+W",
        switch_window: "Alt+Tab",
        focus_directions: { left: "Super+Left", right: "Super+Right", up: "Super+Up", down: "Super+Down" },
        workspace_switch: "Super+1..0",
        toggle_fullscreen: "Super+F",
        toggle_float: "Super+T"
      },
      apps: [
        { name: "Terminal", category: "terminal", launch_shortcut: "Super+Return", launch_command: "xdg-terminal-exec", notes: "Paste with Super+V." },
        { name: "Browser", category: "browser", launch_shortcut: "Super+Shift+B", launch_command: "omarchy-launch-browser", notes: "Primary browser." },
        { name: "File Manager", category: "files", launch_shortcut: "Super+Shift+F", launch_command: "uwsm-app -- nautilus --new-window", notes: "Rename with F2." }
      ],
      restricted_shortcuts: [
        { keys: "Ctrl+Alt+Delete", reason: "Closes all open windows immediately", policy_action: "deny" },
        { keys: "Super+Escape", reason: "Opens Omarchy power/lock menu", policy_action: "confirm" },
        { keys: "Super+Ctrl+L", reason: "Locks the desktop session", policy_action: "deny" },
        { keys: "Super+Shift+/", reason: "Opens password manager", policy_action: "deny" }
      ],
      custom_instructions: [
        "Windows are tiled without titlebars; use Super+W to close and Super+Arrows to switch focus.",
        "Use Super+C / Super+V for copy and paste universally (including inside terminals)."
      ]
    }
  }),
  save_environment_override: () => "~/.config/freefall/environment.yaml",
  preview_environment_prompt: ({ profile }) => {
    const p = profile as EnvironmentProfileDto;
    return `## Desktop Environment: ${p.display_name} (${p.id})\n- Window manager: ${p.window_manager.style}\n- Clipboard: copy=${p.clipboard.copy}, paste=${p.clipboard.paste}, terminal_paste=${p.clipboard.terminal_paste}`;
  }
};

const MOCK_LATENCY: Record<string, number> = {
  list_local_models: 900,
  test_provider_connection: 700,
  run_calibration: 2600
};

export async function ipc<T>(cmd: string, args: Record<string, unknown> = {}): Promise<T> {
  if (mode === "tauri") {
    const { invoke } = await import("@tauri-apps/api/core");

    if (cmd === "list_local_models") {
      const raw = await invoke<
        { server: "ollama" | "lmstudio"; port: number; running: boolean; models: { id: string; vision: boolean; size_gb: number }[] }[]
      >("list_local_models");
      return raw.map((s) => ({
        server: s.server,
        port: s.port,
        running: s.running,
        models: s.models.map((m) => ({ id: m.id, vision: m.vision, sizeGb: m.size_gb }))
      })) as T;
    }

    if (cmd === "test_provider_connection") {
      const raw = await invoke<{
        ok: boolean;
        latency_ms: number;
        vision: boolean;
        tool_calling: boolean;
        message: string;
      }>("test_provider_connection", {
        provider: String(args.provider ?? "ollama"),
        model: typeof args.model === "string" ? args.model : null,
        secret: typeof args.secret === "string" ? args.secret : null
      });
      return {
        ok: raw.ok,
        latencyMs: raw.latency_ms,
        vision: raw.vision,
        toolCalling: raw.tool_calling,
        message: raw.message
      } as T;
    }

    if (cmd === "run_calibration") {
      const provider = String(args.provider ?? "gemini");
      const res = await ipc<ConnectionTest>("test_provider_connection", { provider });
      return {
        meanStepMs: res.latencyMs,
        groundingHits: res.ok ? 2 : 0,
        groundingTotal: 2,
        recommendedPreset: res.ok ? (res.latencyMs < 500 ? "fast" : "balanced") : null
      } as T;
    }

    return invoke<T>(cmd, args);
  }

  const handler = mockHandlers[cmd];
  if (!handler) throw new Error(`[mock ipc] no handler for "${cmd}"`);
  await sleep(MOCK_LATENCY[cmd] ?? 140 + Math.random() * 120);
  return handler(args) as T;
}
