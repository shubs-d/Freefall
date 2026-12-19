import type { AuditSessionSummary, AuditTimelineItem, DoctorReport, NoteDto } from "../api";
import type { LocalModel } from "../lib/ipc";

/* ------------------------------------------------------------------------ */
/* Models                                                                    */
/* ------------------------------------------------------------------------ */
export interface ModelOption {
  id: string;
  label: string;
  provider: string;
  local: boolean;
  profile: string;
}

export const MODELS: ModelOption[] = [
  { id: "qwen3-vl:4b", label: "Qwen3-VL 4B", provider: "Ollama", local: true, profile: "ollama-qwen3-vl-4b" },
  { id: "qwen2.5vl:7b", label: "Qwen2.5-VL 7B", provider: "Ollama", local: true, profile: "ollama-qwen2.5-vl-7b" },
  { id: "ui-tars-1.5-7b", label: "UI-TARS 1.5 7B", provider: "LM Studio", local: true, profile: "local-ui-tars-1.5-7b" },
  { id: "gemini-3.5-flash-lite", label: "Gemini 3.5 Flash-Lite", provider: "Gemini", local: false, profile: "gemini-3.5-flash-lite" },
  { id: "claude-sonnet-4", label: "Claude Sonnet 4", provider: "Anthropic", local: false, profile: "anthropic-claude-sonnet-4" },
  { id: "gpt-4.1-mini", label: "GPT-4.1 mini", provider: "OpenAI", local: false, profile: "openai-gpt-4.1-mini" },
  { id: "qwen/qwen3.8-27b", label: "Qwen3.8 27B", provider: "Groq", local: false, profile: "groq-qwen3.8-27b" }
];

/* ------------------------------------------------------------------------ */
/* Mock desktop scene                                                        */
/* ------------------------------------------------------------------------ */
export interface FileItem {
  id: string;
  name: string;
  kind: "pdf" | "doc" | "image" | "folder" | "sheet";
  size: string;
  modified: string;
}

export const INITIAL_FILES: FileItem[] = [
  { id: "archive", name: "Archive", kind: "folder", size: "—", modified: "Dec 12" },
  { id: "invoices", name: "Invoices", kind: "folder", size: "—", modified: "Dec 15" },
  { id: "budget", name: "budget-2027.ods", kind: "sheet", size: "48 KB", modified: "Dec 17" },
  { id: "report", name: "report.pdf", kind: "pdf", size: "2.4 MB", modified: "Today 11:42" },
  { id: "notes", name: "meeting-notes.md", kind: "doc", size: "6 KB", modified: "Today 09:10" },
  { id: "photo", name: "IMG_2048.jpg", kind: "image", size: "3.1 MB", modified: "Yesterday" }
];

export const VOICE_TRANSCRIPT = "rename report dot pdf to Q4 report";
export const VOICE_FINAL = "Rename report.pdf to Q4-report.pdf";

/* ------------------------------------------------------------------------ */
/* Safety confirmations                                                      */
/* ------------------------------------------------------------------------ */
export interface Confirmation {
  id: string;
  category: string;
  title: string;
  explanation: string;
  preview: string;
  previewKind: "command" | "message" | "target";
  app: string;
  rule: string;
}

export const CONFIRMATION_EXAMPLES: Confirmation[] = [
  {
    id: "terminal",
    category: "Terminal command",
    title: "Run a command in Terminal",
    explanation: "Freefall wants to clear the build folder and rebuild the project.",
    preview: "rm -rf ./build && npm run build",
    previewKind: "command",
    app: "Terminal",
    rule: "Shell commands are always Sensitive"
  },
  {
    id: "email",
    category: "Send message",
    title: "Send an email",
    explanation: "This sends the drafted email. It can't be unsent.",
    preview: "To: finance@acme.example\nSubject: Q4 report\n\nHi team — attached is the Q4 report.",
    previewKind: "message",
    app: "Thunderbird",
    rule: "Sending messages is Sensitive"
  },
  {
    id: "delete",
    category: "Permanent deletion",
    title: "Delete 14 files permanently",
    explanation: "Files will skip the Trash and can't be recovered.",
    preview: "~/Downloads/*.dmg, *.iso  (14 files · 9.2 GB)",
    previewKind: "target",
    app: "Files",
    rule: "Permanent deletion is Sensitive"
  },
  {
    id: "purchase",
    category: "Purchase",
    title: "Click “Place order”",
    explanation: "This completes a purchase of $49.00 on store.example.",
    preview: "Button  “Place order — $49.00”",
    previewKind: "target",
    app: "Firefox · store.example",
    rule: "Purchases are Sensitive"
  }
];

/* ------------------------------------------------------------------------ */
/* Policy matrix                                                             */
/* ------------------------------------------------------------------------ */
export type RiskClass = "read-only" | "reversible" | "sensitive";
export type PolicyBehavior = "auto" | "confirm" | "block";

export interface PolicyRow {
  id: string;
  label: string;
  description: string;
  risk: RiskClass;
  behavior: PolicyBehavior;
  locked?: string;
}

export const POLICY_ROWS: PolicyRow[] = [
  { id: "read", label: "Read the screen", description: "Capture, OCR, accessibility tree", risk: "read-only", behavior: "auto" },
  { id: "navigate", label: "Navigate & scroll", description: "Switch apps, tabs, scroll, focus windows", risk: "reversible", behavior: "auto" },
  { id: "type", label: "Type & edit text", description: "Typing, pasting, undoable edits", risk: "reversible", behavior: "auto" },
  { id: "files", label: "Move & rename files", description: "Reversible file operations", risk: "reversible", behavior: "auto" },
  { id: "send", label: "Send messages & posts", description: "Email, chat, social posts", risk: "sensitive", behavior: "confirm" },
  { id: "delete", label: "Permanent deletion", description: "Empty trash, shift-delete, drop data", risk: "sensitive", behavior: "confirm" },
  { id: "terminal", label: "Terminal commands", description: "bash, PowerShell, cmd", risk: "sensitive", behavior: "confirm" },
  { id: "purchase", label: "Purchases & payments", description: "Checkout, subscriptions, transfers", risk: "sensitive", behavior: "confirm" },
  { id: "system", label: "System & security settings", description: "Firewall, users, updates, installs", risk: "sensitive", behavior: "confirm" },
  {
    id: "credentials",
    label: "Passwords, 2FA & OS auth",
    description: "UAC, polkit, sudo, password fields",
    risk: "sensitive",
    behavior: "block",
    locked: "Always handed off to you"
  }
];

export const DEFAULT_DENY_APPS = ["KeePassXC", "1Password", "Bitwarden", "Seahorse", "Windows Security"];
export const DEFAULT_DENY_SITES = ["*.bank.*", "paypal.com", "accounts.google.com/signin"];
export const DEFAULT_ALLOW_APPS = ["Files", "Text Editor", "Firefox", "Notepad"];

/* ------------------------------------------------------------------------ */
/* IPC fixtures (shapes match the Rust commands)                              */
/* ------------------------------------------------------------------------ */
export const MOCK_DOCTOR: DoctorReport = {
  os_arch: "linux-x86_64",
  config_path: "~/.config/freefall/config.toml",
  keychain_ok: true,
  keychain_detail: "Secret Service (gnome-keyring)",
  configured_keys: ["gemini", "groq"],
  display_backend: "Wayland · Hyprland 0.57",
  uinput_writable: true,
  evdev_readable_count: 27,
  microphone: "PipeWire · Built-in Mic (48 kHz)",
  local_whisper: "voxtype",
  whisper_models: ["ggml-base.en.bin"],
  tesseract_ocr: true,
  ollama_running: true,
  lmstudio_running: false,
  loaded_profiles: 7
};

export const MOCK_LOCAL_MODELS: LocalModel[] = [
  {
    server: "ollama",
    port: 11434,
    running: true,
    models: [
      { id: "qwen3-vl:4b", vision: true, sizeGb: 3.3 },
      { id: "qwen2.5vl:7b", vision: true, sizeGb: 6.0 },
      { id: "qwen2.5-coder:7b", vision: false, sizeGb: 4.7 }
    ]
  },
  { server: "lmstudio", port: 1234, running: false, models: [] }
];

export const MOCK_NOTES: NoteDto[] = [
  {
    app: "GIMP",
    content:
      "# GIMP\n\n- Crop tool: `Shift+C`, then drag handles, `Enter` to apply\n- Export (not Save): `Ctrl+Shift+E`\n- Scale image: Image → Scale Image…\n\n_Learned from docs.gimp.org · Dec 18_"
  },
  {
    app: "Files",
    content: "# Files (Nautilus)\n\n- Rename: `F2`\n- New folder: `Ctrl+Shift+N`\n- Show hidden: `Ctrl+H`\n- Path bar: `Ctrl+L`"
  },
  {
    app: "LibreOffice Calc",
    content: "# LibreOffice Calc\n\n- Go to cell: `Ctrl+Shift+T` then type `B12`\n- Autosum: `Alt+=`\n- Quirk: autocomplete fights typed text — press `Delete` after typing."
  }
];

export const MOCK_SESSIONS: AuditSessionSummary[] = [
  { filename: "2026-12-19T13-02-11.jsonl", path: "s1", verified_records: 21, error: null },
  { filename: "2026-12-19T11-47-03.jsonl", path: "s2", verified_records: 12, error: null },
  { filename: "2026-12-18T21-15-40.jsonl", path: "s3", verified_records: 9, error: null }
];

const t = (seq: number, at: string, event: string, detail: string): AuditTimelineItem => ({
  seq,
  at,
  event,
  detail,
  hash_prefix: (0x3a7f00 + seq * 7919).toString(16).slice(0, 6)
});

export const MOCK_TIMELINES: Record<string, AuditTimelineItem[]> = {
  s1: [
    t(1, "13:02:11.204", "TranscriptFinal", "Rename report.pdf to Q4-report.pdf"),
    t(2, "13:02:11.950", "Intent", "Selecting report.pdf in Files"),
    t(3, "13:02:12.120", "PolicyDecision", "click → reversible · auto"),
    t(4, "13:02:12.480", "ActionFinished", "click (812, 341) · a11y match ListItem “report.pdf”"),
    t(5, "13:02:12.900", "ActionFinished", "key F2"),
    t(6, "13:02:13.610", "ActionFinished", "type “Q4-report.pdf”"),
    t(7, "13:02:13.820", "ActionFinished", "key Enter"),
    t(8, "13:02:14.560", "Verify", "frame diff 3.1% · name updated"),
    t(9, "13:02:14.600", "Usage", "in 4,812 · out 196 · $0.0000 (local)"),
    t(10, "13:02:14.610", "Done", "Renamed report.pdf → Q4-report.pdf")
  ],
  s2: [
    t(1, "11:47:03.010", "TranscriptFinal", "Show me how to crop this photo"),
    t(2, "11:47:03.800", "Intent", "Finding the crop tool (Guide mode)"),
    t(3, "11:47:04.410", "ActionFinished", "read_screen · OCR 38 boxes"),
    t(4, "11:47:05.020", "ActionFinished", "annotate box “Crop tool” + callout"),
    t(5, "11:47:05.030", "PolicyDecision", "Guide mode · clicking disabled"),
    t(6, "11:47:05.300", "Usage", "in 6,204 · out 312 · $0.0005"),
    t(7, "11:47:05.310", "Done", "Guidance shown")
  ],
  s3: [
    t(1, "21:15:40.100", "TranscriptFinal", "Clean the build folder and rebuild"),
    t(2, "21:15:41.020", "Intent", "Running build in Terminal"),
    t(3, "21:15:41.200", "PolicyDecision", "terminal command → sensitive · confirm"),
    t(4, "21:15:44.870", "UserDecision", "Denied by user"),
    t(5, "21:15:44.900", "Stopped", "User denied a sensitive action")
  ]
};

export const WINDOWS_READINESS = [
  { id: "dpi", label: "Per-Monitor V2 DPI awareness", detail: "Enabled · 2 displays (150%, 100%)", status: "ok" as const },
  { id: "wda", label: "Overlay capture exclusion", detail: "WDA_EXCLUDEFROMCAPTURE · build 22631 ≥ 19041", status: "ok" as const },
  {
    id: "uipi",
    label: "UIPI / elevation",
    detail: "Running non-elevated — admin windows hand off to you",
    status: "warn" as const,
    fix: "Expected. Freefall never elevates itself; approve UAC prompts yourself."
  },
  { id: "cred", label: "Windows Credential Manager", detail: "Available", status: "ok" as const },
  { id: "uia", label: "UI Automation", detail: "IUIAutomation ready", status: "ok" as const },
  { id: "mic", label: "Microphone", detail: "WASAPI · Realtek Audio", status: "ok" as const }
];
