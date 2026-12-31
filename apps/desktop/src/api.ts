import { invoke } from "@tauri-apps/api/core";

export interface DoctorReport {
  os_arch: string;
  config_path: string;
  keychain_ok: boolean;
  keychain_detail: string;
  configured_keys: string[];
  display_backend: string;
  uinput_writable: boolean;
  evdev_readable_count: number;
  microphone: string | null;
  local_whisper: string | null;
  whisper_models: string[];
  tesseract_ocr: boolean;
  ollama_running: boolean;
  lmstudio_running: boolean;
  loaded_profiles: number;
}

export interface StepTiming {
  step: number;
  capture_ms: number;
  encode_ms: number;
  ttft_ms: number;
  first_action_ms: number;
  model_ms: number;
  actuate_ms: number;
  settle_ms: number;
  total_ms: number;
  usage: {
    input_tokens: number;
    output_tokens: number;
    cached_input_tokens: number;
  };
  cost_usd: number;
}

export interface RuntimeSnapshot {
  status: "idle" | "running" | "paused" | "stopped";
  voice_session?: [string, boolean, string] | null;
  voice_listening: boolean;
  voice_stage?: "idle" | "listening" | "hearing" | "processing" | "muted";
  voice_partial?: string;
  voice_muted?: boolean;
  caption: string;
  last_outcome: string | null;
  outcome_kind: "done" | "failed" | "stopped" | null;
  route: string | null;
  elapsed_ms: number;
  events: {text: string; at_ms: number}[];
  timings: StepTiming[];
}

export interface RedactionRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface AppConfigDto {
  preset: "careful" | "balanced" | "fast";
  provider_name: string;
  base_url: string;
  model: string;
  allow_web_tools: boolean;
  max_steps: number;
  max_wall_secs: number;
  max_spend_usd: number;
  max_actions_per_sec: number;
  first_run_acknowledged: boolean;
  allow_apps: string[];
  deny_apps: string[];
  redact_rects: RedactionRect[];
  tts_enabled: boolean;
}

export interface ProfileSummary {
  id: string;
  provider: string;
  model: string;
  recommended_preset: string;
  max_long_edge: number;
  target_fps: number;
  quirks: string[];
}

export interface NoteDto {
  app: string;
  content: string;
}

export interface AuditSessionSummary {
  filename: string;
  path: string;
  verified_records: number | null;
  error: string | null;
}

export interface AuditTimelineItem {
  seq: number;
  at: string;
  event: string;
  hash_prefix: string;
  detail: string;
}

export const api = {
  getDoctor: () => invoke<DoctorReport>("get_doctor_report"),
  getConfig: () => invoke<AppConfigDto>("get_config"),
  saveConfig: (cfg: AppConfigDto) => invoke<void>("save_config", { dto: cfg }),
  ackFirstRun: () => invoke<void>("acknowledge_first_run"),
  listProfiles: () => invoke<ProfileSummary[]>("list_profiles"),
  setKey: (account: string, secret: string) =>
    invoke<void>("set_keychain_key", { account, secret }),
  deleteKey: (account: string) => invoke<void>("delete_keychain_key", { account }),
  startTask: (params: {
    prompt: string;
    provider: string;
    model: string | null;
    preset: string;
    guide: boolean;
    dryRun: boolean;
  }) => invoke<void>("start_task", params),
  steerTask: (text: string) => invoke<void>("steer_task", { text }),
  pauseTask: () => invoke<void>("pause_task"),
  resumeTask: () => invoke<void>("resume_task"),
  stopTask: () => invoke<void>("stop_task"),
  getSnapshot: () => invoke<RuntimeSnapshot>("get_runtime_snapshot"),
  toggleVoice: (provider: string, guide: boolean) =>
    invoke<boolean>("toggle_voice_listener", { provider, guide }),
  listNotes: () => invoke<NoteDto[]>("list_notes"),
  saveNote: (app: string, content: string) =>
    invoke<void>("save_note", { app, content }),
  deleteNote: (app: string) => invoke<void>("delete_note", { app }),
  listAudits: () => invoke<AuditSessionSummary[]>("list_audit_sessions"),
  loadTimeline: (path: string) =>
    invoke<AuditTimelineItem[]>("load_audit_timeline", { path }),
  deleteAllAudits: () => invoke<number>("delete_all_audits")
};
