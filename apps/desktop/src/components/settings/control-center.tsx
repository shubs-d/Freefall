import {
  Activity,
  Check,
  Cpu,
  History,
  KeyRound,
  Keyboard,
  Loader2,
  Lock,
  Mic,
  Moon,
  Monitor,
  NotebookPen,
  Play,
  Plus,
  RefreshCw,
  ShieldCheck,
  Sun,
  Trash2,
  Volume2,
  X
} from "lucide-react";
import { useEffect, useState } from "react";
import type { AuditSessionSummary, AuditTimelineItem, NoteDto } from "../../api";
import { getIpcMode, ipc } from "../../lib/ipc";
import { useIpcQuery } from "../../lib/useIpc";
import { cn } from "../../lib/utils";
import { MODELS, type PolicyBehavior } from "../../mock/data";
import {
  getModelAvailability,
  providerKeyForModel,
  selectModel,
  useFreefall,
  type ThemePref
} from "../../store/freefall";
import { useSettings, type Hotkeys } from "../../store/settings";
import { Wordmark } from "../brand/logo";
import { Button } from "../ui/button";
import { Input, Segmented, Select, Slider, Switch } from "../ui/controls";
import { Badge, Hotkey, Row, Section, StatusDot } from "../ui/primitives";
import { EnvironmentPane } from "./environment-pane";

type SettingsTab = "models" | "environment" | "voice" | "safety" | "notes" | "history" | "hotkeys";

const NAV: { id: SettingsTab; label: string; icon: typeof Cpu }[] = [
  { id: "models", label: "Models & Providers", icon: Cpu },
  { id: "environment", label: "Environment & Shortcuts", icon: Monitor },
  { id: "voice", label: "Voice", icon: Mic },
  { id: "safety", label: "Safety & Privacy", icon: ShieldCheck },
  { id: "notes", label: "App Notes", icon: NotebookPen },
  { id: "history", label: "History & Audit", icon: History },
  { id: "hotkeys", label: "Hotkeys & Look", icon: Keyboard }
];

/**
 * Surface E — Control Center & Settings Window (220px left sidebar + scrolling pane).
 */
export function ControlCenter() {
  const [tab, setTab] = useState<SettingsTab>("models");

  return (
    <div
      role="application"
      aria-label="Freefall Control Center"
      className="ff-card flex h-[min(740px,calc(100vh-112px))] w-[min(1060px,calc(100vw-32px))] overflow-hidden shadow-window"
    >
      {/* 220px Left Sidebar */}
      <aside className="flex w-[220px] shrink-0 flex-col border-r border-line bg-sunken/40 p-3">
        <div className="px-2 py-2">
          <Wordmark />
        </div>
        <nav className="mt-3 flex-1 space-y-0.5" aria-label="Control Center sections">
          {NAV.map((item) => {
            const Icon = item.icon;
            const active = tab === item.id;
            return (
              <button
                key={item.id}
                type="button"
                onClick={() => setTab(item.id)}
                aria-current={active ? "page" : undefined}
                className={cn(
                  "ff-focus flex w-full items-center gap-2.5 rounded-lg px-2.5 py-2 text-[13px] font-medium transition-colors",
                  active ? "bg-fg/[0.08] text-fg" : "text-fg-muted hover:bg-fg/[0.04] hover:text-fg"
                )}
              >
                <Icon className={cn("h-4 w-4 shrink-0", active ? "text-accent-ink" : "text-fg-subtle")} />
                {item.label}
              </button>
            );
          })}
        </nav>
        <div className="mt-auto rounded-lg border border-line bg-surface/60 px-3 py-2 text-2xs text-fg-subtle">
          <div className="flex items-center gap-1.5 font-medium text-fg-muted">
            <StatusDot tone="success" /> Apache-2.0 · v0.0.1
          </div>
          <div className="mt-0.5">No telemetry · Local keychain</div>
        </div>
      </aside>

      {/* Spacious Scrolling Content Pane */}
      <main className="ff-scroll min-w-0 flex-1 overflow-y-auto p-6">
        {tab === "models" && <ModelsPane />}
        {tab === "environment" && <EnvironmentPane />}
        {tab === "voice" && <VoicePane />}
        {tab === "safety" && <SafetyPane />}
        {tab === "notes" && <NotesPane />}
        {tab === "history" && <HistoryPane />}
        {tab === "hotkeys" && <HotkeysPane />}
      </main>
    </div>
  );
}

/* ----------------------------- 1. Models Pane ----------------------------- */
const CLOUD_PROVIDERS = [
  { key: "gemini", label: "Google Gemini" },
  { key: "groq", label: "Groq" },
  { key: "anthropic", label: "Anthropic" },
  { key: "openai", label: "OpenAI" },
  { key: "openrouter", label: "OpenRouter" }
];

function ModelsPane() {
  const modelId = useFreefall((s) => s.modelId);
  const activeModel = useFreefall(selectModel);
  const setModel = useFreefall((s) => s.setModel);
  const doctor = useFreefall((s) => s.doctor);
  const localServers = useFreefall((s) => s.localServers);
  const providerTests = useFreefall((s) => s.providerTests);
  const refreshReadiness = useFreefall((s) => s.refreshReadiness);
  const testProvider = useFreefall((s) => s.testProvider);
  const removeProviderKey = useFreefall((s) => s.removeProviderKey);
  const { twoTier, fastModel, plannerModel, patch } = useSettings();
  const isLive = getIpcMode() === "tauri";

  const [refreshing, setRefreshing] = useState(false);
  const [testingKey, setTestingKey] = useState<string | null>(null);
  const [keyDrafts, setKeyDrafts] = useState<Record<string, string>>({});

  const handleRefresh = async () => {
    setRefreshing(true);
    try {
      await refreshReadiness();
    } finally {
      setRefreshing(false);
    }
  };

  const handleTest = async (providerKey: string, model?: string) => {
    setTestingKey(providerKey);
    try {
      const secret = keyDrafts[providerKey]?.trim();
      await testProvider(providerKey, { model, secret: secret || undefined });
      if (secret) {
        setKeyDrafts((d) => ({ ...d, [providerKey]: "" }));
      }
    } finally {
      setTestingKey(null);
    }
  };

  const activeKey = providerKeyForModel(activeModel);
  const activeTest = providerTests[activeKey];

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div>
          <h2 className="text-base font-semibold text-fg">Models & Providers</h2>
          <p className="mt-0.5 text-xs text-fg-muted">
            Only models with a running local server or a stored OS Keychain API key can be activated.
          </p>
        </div>
        <div className="flex items-center gap-2">
          <Button size="sm" variant="secondary" onClick={() => void handleRefresh()} disabled={refreshing}>
            <RefreshCw className={cn("h-3.5 w-3.5", refreshing && "animate-spin")} />
            Refresh Status
          </Button>
          <Button
            size="sm"
            variant="primary"
            onClick={() => void handleTest(activeKey, activeModel.id)}
            disabled={testingKey !== null}
          >
            {testingKey === activeKey ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
            ) : (
              <Activity className="h-3.5 w-3.5" />
            )}
            Test Active Provider
          </Button>
        </div>
      </div>

      {activeTest && (
        <div
          className={cn(
            "flex flex-wrap items-center gap-2 rounded-xl border px-4 py-2.5 text-xs",
            activeTest.ok
              ? "border-success/35 bg-success/[0.06] text-fg"
              : "border-danger/35 bg-danger/[0.06] text-danger"
          )}
        >
          <Badge tone={activeTest.ok ? "success" : "danger"} mono>
            {activeTest.ok ? "OK" : "FAILED"} · {activeTest.latencyMs}ms
          </Badge>
          <span>{activeTest.message}</span>
        </div>
      )}

      {/* Real API Key Management & Live HTTP Verification */}
      <Section
        title="Provider API Keys (OS Keychain)"
        description="Keys are stored strictly in your OS Keychain and verified with a live authenticated request."
      >
        <div className="divide-y divide-line">
          {CLOUD_PROVIDERS.map((p) => {
            const hasKey = Boolean(doctor?.configured_keys.includes(p.key));
            const testRes = providerTests[p.key];
            const draft = keyDrafts[p.key] ?? "";
            const busy = testingKey === p.key;
            return (
              <div key={p.key} className="flex flex-wrap items-center justify-between gap-3 py-2.5">
                <div className="min-w-[165px]">
                  <div className="flex items-center gap-2 text-[13px] font-medium text-fg">
                    <KeyRound className="h-3.5 w-3.5 text-fg-subtle" />
                    {p.label}
                  </div>
                  <div className="mt-0.5 flex items-center gap-1.5 text-2xs">
                    {testRes ? (
                      <span className={testRes.ok ? "text-success" : "text-danger"}>
                        {testRes.message} ({testRes.latencyMs}ms)
                      </span>
                    ) : hasKey ? (
                      <span className="flex items-center gap-1 text-success">
                        <Lock className="h-2.5 w-2.5" /> Stored in Keychain (unverified)
                      </span>
                    ) : (
                      <span className="text-fg-subtle">Not configured</span>
                    )}
                  </div>
                </div>
                <div className="flex flex-1 items-center justify-end gap-2">
                  <Input
                    type="password"
                    value={draft}
                    onChange={(e) => setKeyDrafts((d) => ({ ...d, [p.key]: e.target.value }))}
                    placeholder={hasKey ? "Paste new key to replace…" : `Paste ${p.label} API key…`}
                    className="max-w-[230px] font-mono text-xs"
                  />
                  <Button
                    size="sm"
                    variant={draft.trim() ? "primary" : "secondary"}
                    disabled={busy || (!hasKey && !draft.trim())}
                    onClick={() => void handleTest(p.key)}
                  >
                    {busy ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : null}
                    {draft.trim() ? "Save & Test" : "Test API"}
                  </Button>
                  {hasKey && (
                    <Button
                      size="icon-sm"
                      variant="ghost"
                      aria-label={`Remove ${p.label} API key`}
                      onClick={() => void removeProviderKey(p.key)}
                    >
                      <Trash2 className="h-3.5 w-3.5 text-fg-subtle" />
                    </Button>
                  )}
                </div>
              </div>
            );
          })}
        </div>
      </Section>

      {/* Model Profiles gated on real availability */}
      <Section
        title="Model Profiles"
        description="Local models require Ollama (:11434) or LM Studio (:1234) running with the model pulled; cloud models require a stored API key."
      >
        <div className="divide-y divide-line">
          {MODELS.map((m) => {
            const selected = m.id === modelId;
            const avail = getModelAvailability(m, doctor, localServers, providerTests);
            const canSelect = !isLive || avail.available;
            return (
              <div key={m.id} className="flex items-center justify-between gap-4 py-2.5">
                <div className="flex min-w-0 items-center gap-2.5">
                  <StatusDot tone={avail.available ? (m.local ? "success" : "accent") : "neutral"} />
                  <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-2 text-[13px] font-medium text-fg">
                      {m.label}
                      <Badge tone={m.local ? "success" : "neutral"}>{m.local ? "Local" : "BYOK"}</Badge>
                      <Badge tone={avail.tone} mono>
                        {avail.label}
                      </Badge>
                    </div>
                    <div className="font-mono text-[11px] text-fg-subtle">
                      {m.provider} · {m.profile}.yaml
                    </div>
                  </div>
                </div>
                <Button
                  size="sm"
                  variant={selected ? (avail.available ? "accent" : "warning") : "secondary"}
                  disabled={!canSelect && !selected}
                  onClick={() => {
                    if (canSelect) setModel(m.id);
                  }}
                >
                  {selected
                    ? avail.available
                      ? "Active"
                      : `Selected (${avail.label})`
                    : canSelect
                      ? "Select"
                      : avail.label}
                </Button>
              </div>
            );
          })}
        </div>
      </Section>

      <Section title="Two-Tier Routing" description="Use a fast model for routine steps and escalate on stalls or recovery.">
        <Row label="Enable two-tier escalation" hint="Escalates automatically after 2 consecutive no-op turns">
          <Switch checked={twoTier} onCheckedChange={(v) => patch({ twoTier: v })} label="Two-tier escalation" />
        </Row>
        {twoTier && (
          <div className="mt-3 grid grid-cols-1 gap-3 border-t border-line pt-3 sm:grid-cols-2">
            <div>
              <label className="ff-label mb-1 block">Fast Executor</label>
              <Select value={fastModel} onChange={(e) => patch({ fastModel: e.target.value })}>
                {MODELS.map((m) => (
                  <option key={m.id} value={m.id}>
                    {m.label} ({m.provider})
                  </option>
                ))}
              </Select>
            </div>
            <div>
              <label className="ff-label mb-1 block">Planner / Recovery</label>
              <Select value={plannerModel} onChange={(e) => patch({ plannerModel: e.target.value })}>
                {MODELS.map((m) => (
                  <option key={m.id} value={m.id}>
                    {m.label} ({m.provider})
                  </option>
                ))}
              </Select>
            </div>
          </div>
        )}
      </Section>
    </div>
  );
}

/* ------------------------------ 2. Voice Pane ----------------------------- */
function VoicePane() {
  const { voice, setVoice } = useSettings();
  const voiceMode = useFreefall((s) => s.voiceMode);
  const setVoiceMode = useFreefall((s) => s.setVoiceMode);
  const doctor = useFreefall((s) => s.doctor);
  const listening = useFreefall((s) => s.listening);
  const voiceStage = useFreefall((s) => s.voiceStage);

  const detectedMic = doctor?.microphone ?? voice.mic;
  const detectedWhisper = doctor?.local_whisper ?? "No local Whisper binary detected";

  return (
    <div className="space-y-5">
      <div>
        <h2 className="text-base font-semibold text-fg">Voice & Speech</h2>
        <p className="mt-0.5 text-xs text-fg-muted">Local Whisper by default with live VAD, partial-transcript speculation, and optional TTS.</p>
      </div>

      <Section title="Microphone & Local STT Status">
        <div className="divide-y divide-line">
          <Row label="Active Input Device" hint="Detected automatically via PipeWire / ALSA / WASAPI">
            <Badge tone={doctor?.microphone ? "success" : "neutral"} mono>
              {detectedMic}
            </Badge>
          </Row>
          <Row label="Local STT Backend" hint="Runs 100% offline on your machine">
            <Badge tone={doctor?.local_whisper ? "success" : "warning"} mono>
              {detectedWhisper}
            </Badge>
          </Row>
          <Row label="Live Voice State" hint="Start or stop hands-free listening from the Command Bar">
            <Badge tone={listening ? "accent" : "neutral"}>
              <StatusDot tone={listening ? "accent" : "neutral"} pulse={listening} />
              {listening ? voiceStage : "idle"}
            </Badge>
          </Row>
        </div>
      </Section>

      <Section title="Speech-to-Text & Trigger Mode">
        <div className="divide-y divide-line">
          <Row label="Trigger mode" hint="Push-to-talk holds a hotkey; hands-free listens via VAD">
            <Segmented<"ptt" | "handsfree">
              size="sm"
              label="Voice trigger mode"
              value={voiceMode}
              onValueChange={setVoiceMode}
              options={[
                { value: "ptt", label: "Push-to-talk" },
                { value: "handsfree", label: "Hands-free" }
              ]}
            />
          </Row>
          <Row label="STT Engine" hint="Local engines keep audio completely offline">
            <Segmented<"whisper" | "moonshine" | "cloud">
              size="sm"
              label="STT engine"
              value={voice.engine}
              onValueChange={(engine) => setVoice({ engine })}
              options={[
                { value: "whisper", label: "Whisper (Local)" },
                { value: "moonshine", label: "Moonshine" },
                { value: "cloud", label: "Cloud STT" }
              ]}
            />
          </Row>
          <Row label="Voice narration (TTS)" hint="Speak short intent captions aloud with barge-in">
            <div className="flex items-center gap-2">
              <Volume2 className="h-3.5 w-3.5 text-fg-subtle" />
              <Switch checked={voice.tts} onCheckedChange={(tts) => setVoice({ tts })} label="Enable TTS narration" />
            </div>
          </Row>
        </div>
      </Section>
    </div>
  );
}

/* ----------------------------- 3. Safety Pane ----------------------------- */
function SafetyPane() {
  const { policy, setBehavior, allowApps, denyApps, denySites, addToList, removeFromList, budgets, setBudget, redactions, addRedaction, removeRedaction } =
    useSettings();
  const [newDeny, setNewDeny] = useState("");
  const [newAllow, setNewAllow] = useState("");

  return (
    <div className="space-y-5">
      <div>
        <h2 className="text-base font-semibold text-fg">Safety & Privacy</h2>
        <p className="mt-0.5 text-xs text-fg-muted">Enforced deterministically outside the model. Models can never weaken these rules.</p>
      </div>

      <Section title="Action Policy Matrix">
        <div className="divide-y divide-line">
          {policy.map((row) => (
            <div key={row.id} className="flex flex-wrap items-center justify-between gap-3 py-2.5">
              <div className="min-w-0">
                <div className="flex items-center gap-2 text-[13px] font-medium text-fg">
                  {row.label}
                  <Badge tone={row.risk === "sensitive" ? "warning" : row.risk === "read-only" ? "success" : "neutral"}>
                    {row.risk}
                  </Badge>
                </div>
                <div className="text-xs text-fg-muted">{row.locked ?? row.description}</div>
              </div>
              {row.locked ? (
                <Badge tone="danger">Always Hand Off</Badge>
              ) : (
                <Segmented<PolicyBehavior>
                  size="sm"
                  label={`Policy for ${row.label}`}
                  value={row.behavior}
                  onValueChange={(b) => setBehavior(row.id, b)}
                  options={[
                    { value: "auto", label: "Auto" },
                    { value: "confirm", label: "Confirm" },
                    { value: "block", label: "Block" }
                  ]}
                />
              )}
            </div>
          ))}
        </div>
      </Section>

      <Section title="App & Site Allow / Deny Lists" description="Password managers and banking sites are denied by default.">
        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
          <div>
            <div className="ff-label mb-2">Denied Apps & Sites</div>
            <div className="flex flex-wrap gap-1.5">
              {[...denyApps, ...denySites].map((item) => (
                <Badge key={item} tone="danger" className="pr-1">
                  {item}
                  <button
                    type="button"
                    aria-label={`Remove ${item}`}
                    onClick={() => (denyApps.includes(item) ? removeFromList("denyApps", item) : removeFromList("denySites", item))}
                    className="ml-0.5 rounded hover:bg-danger/20"
                  >
                    <X className="h-3 w-3" />
                  </button>
                </Badge>
              ))}
            </div>
            <form
              className="mt-2.5 flex gap-1.5"
              onSubmit={(e) => {
                e.preventDefault();
                addToList("denyApps", newDeny);
                setNewDeny("");
              }}
            >
              <Input value={newDeny} onChange={(e) => setNewDeny(e.target.value)} placeholder="Add app or domain…" />
              <Button type="submit" size="sm">
                <Plus className="h-3.5 w-3.5" />
              </Button>
            </form>
          </div>

          <div>
            <div className="ff-label mb-2">Allowed Apps</div>
            <div className="flex flex-wrap gap-1.5">
              {allowApps.map((item) => (
                <Badge key={item} tone="success" className="pr-1">
                  {item}
                  <button
                    type="button"
                    aria-label={`Remove ${item}`}
                    onClick={() => removeFromList("allowApps", item)}
                    className="ml-0.5 rounded hover:bg-success/20"
                  >
                    <X className="h-3 w-3" />
                  </button>
                </Badge>
              ))}
            </div>
            <form
              className="mt-2.5 flex gap-1.5"
              onSubmit={(e) => {
                e.preventDefault();
                addToList("allowApps", newAllow);
                setNewAllow("");
              }}
            >
              <Input value={newAllow} onChange={(e) => setNewAllow(e.target.value)} placeholder="Add app…" />
              <Button type="submit" size="sm">
                <Plus className="h-3.5 w-3.5" />
              </Button>
            </form>
          </div>
        </div>
      </Section>

      <Section title="Session Budgets" description="Hard caps enforced per task.">
        <div className="grid grid-cols-2 gap-4 sm:grid-cols-4">
          {[
            { key: "maxSteps" as const, label: "Max steps", suffix: "" },
            { key: "maxMinutes" as const, label: "Max minutes", suffix: "m" },
            { key: "maxSpend" as const, label: "Max spend", suffix: "USD" },
            { key: "actionsPerSec" as const, label: "Rate limit", suffix: "/s" }
          ].map((b) => (
            <div key={b.key}>
              <label className="ff-label mb-1 block">{b.label}</label>
              <Input
                type="number"
                step={b.key === "maxSpend" ? "0.1" : "1"}
                value={budgets[b.key]}
                onChange={(e) => setBudget(b.key, Number(e.target.value) || 0)}
                className="ff-num font-mono"
              />
            </div>
          ))}
        </div>
      </Section>

      <Section
        title="Visual Region Redaction"
        description="Masked before JPEG encoding so redacted pixels never leave the machine."
        action={
          <Button size="sm" variant="secondary" onClick={addRedaction}>
            <Plus className="h-3.5 w-3.5" />
            Add Region
          </Button>
        }
      >
        <div className="relative h-40 w-full overflow-hidden rounded-lg border border-line ff-wallpaper">
          {redactions.map((r) => (
            <div
              key={r.id}
              className="absolute flex items-start justify-between rounded border border-warning/60 bg-[#0B0D10]/85 px-2 py-1 text-[10px] font-mono text-warning"
              style={{ left: `${r.x}%`, top: `${r.y}%`, width: `${r.w}%`, height: `${r.h}%` }}
            >
              <span className="truncate">{r.label}</span>
              <button
                type="button"
                aria-label={`Remove ${r.label}`}
                onClick={() => removeRedaction(r.id)}
                className="rounded hover:bg-warning/20"
              >
                <X className="h-3 w-3" />
              </button>
            </div>
          ))}
        </div>
      </Section>
    </div>
  );
}

/* ------------------------------ 4. Notes Pane ----------------------------- */
function NotesPane() {
  const { data: notes, reload } = useIpcQuery<NoteDto[]>("list_notes");
  const [selected, setSelected] = useState<string>("GIMP");
  const [content, setContent] = useState("");
  const [newAppName, setNewAppName] = useState("");
  const [saved, setSaved] = useState(false);

  const active = notes?.find((n) => n.app === selected) ?? notes?.[0];

  useEffect(() => {
    if (active) {
      setSelected(active.app);
      setContent(active.content);
    }
  }, [active?.app, active?.content]); // eslint-disable-line react-hooks/exhaustive-deps

  const save = async () => {
    if (!selected) return;
    await ipc("save_note", { app: selected, content });
    await reload();
    setSaved(true);
    setTimeout(() => setSaved(false), 1400);
  };

  const remove = async (app: string) => {
    await ipc("delete_note", { app });
    await reload();
  };

  return (
    <div className="space-y-4">
      <div>
        <h2 className="text-base font-semibold text-fg">App Notes</h2>
        <p className="mt-0.5 text-xs text-fg-muted">Per-app Markdown notes loaded automatically when that app is frontmost.</p>
      </div>

      <div className="grid h-[460px] grid-cols-[190px_1fr] overflow-hidden rounded-xl border border-line bg-surface">
        <div className="flex flex-col border-r border-line bg-sunken/40 p-2">
          <form
            className="mb-2 flex gap-1"
            onSubmit={async (e) => {
              e.preventDefault();
              const name = newAppName.trim();
              if (!name) return;
              await ipc("save_note", { app: name, content: `# ${name}\n\n- ` });
              setNewAppName("");
              setSelected(name);
              setContent(`# ${name}\n\n- `);
              await reload();
            }}
          >
            <Input
              value={newAppName}
              onChange={(e) => setNewAppName(e.target.value)}
              placeholder="New app…"
              className="h-7 text-xs"
            />
            <Button type="submit" size="icon-sm" variant="secondary" aria-label="Create note">
              <Plus className="h-3.5 w-3.5" />
            </Button>
          </form>
          <div className="ff-scroll flex-1 space-y-0.5 overflow-y-auto">
            {(notes ?? []).map((n) => (
              <button
                key={n.app}
                type="button"
                onClick={() => {
                  setSelected(n.app);
                  setContent(n.content);
                }}
                className={cn(
                  "ff-focus flex w-full items-center justify-between rounded-md px-2.5 py-1.5 text-left text-xs font-medium",
                  n.app === selected ? "bg-fg/[0.08] text-fg" : "text-fg-muted hover:text-fg"
                )}
              >
                <span className="truncate">{n.app}</span>
              </button>
            ))}
          </div>
        </div>

        <div className="flex flex-col">
          <div className="flex items-center justify-between border-b border-line px-4 py-2.5">
            <span className="font-mono text-xs font-medium text-fg">{selected || "No note selected"}.md</span>
            <div className="flex items-center gap-1.5">
              {selected && (
                <Button size="xs" variant="danger-soft" onClick={() => remove(selected)}>
                  <Trash2 className="h-3 w-3" />
                  Delete
                </Button>
              )}
              <Button size="xs" variant="primary" onClick={save}>
                {saved ? <Check className="h-3 w-3" /> : null}
                {saved ? "Saved" : "Save"}
              </Button>
            </div>
          </div>
          <textarea
            aria-label="App note markdown editor"
            value={content}
            onChange={(e) => setContent(e.target.value)}
            className="ff-focus ff-scroll flex-1 resize-none bg-transparent p-4 font-mono text-xs leading-relaxed text-fg"
          />
        </div>
      </div>
    </div>
  );
}

/* ----------------------------- 5. History Pane ---------------------------- */
function HistoryPane() {
  const { data: sessions, reload } = useIpcQuery<AuditSessionSummary[]>("list_audit_sessions");
  const [openPath, setOpenPath] = useState<string | null>("s1");
  const [timeline, setTimeline] = useState<AuditTimelineItem[]>([]);

  useEffect(() => {
    if (!openPath) {
      setTimeline([]);
      return;
    }
    ipc<AuditTimelineItem[]>("load_audit_timeline", { path: openPath })
      .then(setTimeline)
      .catch(() => setTimeline([]));
  }, [openPath]);

  const clearAll = async () => {
    await ipc("delete_all_audits");
    setOpenPath(null);
    await reload();
  };

  return (
    <div className="space-y-4">
      <div className="flex items-start justify-between gap-4">
        <div>
          <h2 className="text-base font-semibold text-fg">Session History & Audit Log</h2>
          <p className="mt-0.5 text-xs text-fg-muted">Local append-only SHA-256 hash-chained JSONL. Screenshots are not stored by default.</p>
        </div>
        <Button size="sm" variant="danger-soft" onClick={clearAll} disabled={!sessions?.length}>
          <Trash2 className="h-3.5 w-3.5" />
          Clear All History
        </Button>
      </div>

      <div className="space-y-2.5">
        {!sessions?.length ? (
          <div className="ff-card p-8 text-center text-xs text-fg-subtle">No audit sessions stored on disk.</div>
        ) : (
          sessions.map((s) => {
            const expanded = openPath === s.path;
            return (
              <div key={s.path} className="ff-card overflow-hidden">
                <button
                  type="button"
                  onClick={() => setOpenPath(expanded ? null : s.path)}
                  className="ff-focus flex w-full items-center justify-between px-4 py-3 text-left hover:bg-fg/[0.02]"
                >
                  <div>
                    <div className="font-mono text-xs font-medium text-fg">{s.filename}</div>
                    <div className="mt-0.5 text-2xs text-fg-muted">{s.verified_records} verified hash-chain records</div>
                  </div>
                  <Badge tone="success">SHA-256 Verified</Badge>
                </button>
                {expanded && (
                  <div className="divide-y divide-line border-t border-line bg-sunken/40 px-4 py-2 font-mono text-[11px]">
                    {timeline.map((item) => (
                      <div key={item.seq} className="flex items-baseline gap-3 py-1.5">
                        <span className="ff-num shrink-0 text-fg-subtle">{item.at}</span>
                        <span className="w-28 shrink-0 font-medium text-accent-ink">{item.event}</span>
                        <span className="min-w-0 flex-1 truncate text-fg">{item.detail}</span>
                        <span className="shrink-0 text-[10px] text-fg-subtle">#{item.hash_prefix}</span>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            );
          })
        )}
      </div>
    </div>
  );
}

/* ----------------------------- 6. Hotkeys Pane ---------------------------- */
function HotkeysPane() {
  const { hotkeys, setHotkey } = useSettings();
  const theme = useFreefall((s) => s.theme);
  const setTheme = useFreefall((s) => s.setTheme);
  const cursorSpeed = useFreefall((s) => s.cursorSpeed);
  const setCursorSpeed = useFreefall((s) => s.setCursorSpeed);
  const [recording, setRecording] = useState<keyof Hotkeys | null>(null);
  const [previewRight, setPreviewRight] = useState(false);

  useEffect(() => {
    if (!recording) return;
    const onKey = (e: KeyboardEvent) => {
      e.preventDefault();
      const parts: string[] = [];
      if (e.ctrlKey) parts.push("Ctrl");
      if (e.shiftKey) parts.push("Shift");
      if (e.altKey) parts.push("Alt");
      const k = e.key.length === 1 ? e.key.toUpperCase() : e.key === " " ? "Space" : e.key;
      if (!["Control", "Shift", "Alt", "Meta"].includes(e.key)) {
        parts.push(k);
        setHotkey(recording, parts.join("+"));
        setRecording(null);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [recording, setHotkey]);

  return (
    <div className="space-y-5">
      <div>
        <h2 className="text-base font-semibold text-fg">Hotkeys & Appearance</h2>
        <p className="mt-0.5 text-xs text-fg-muted">Global shortcuts, ghost cursor speed, and theme preferences.</p>
      </div>

      <Section title="Global Shortcuts">
        <div className="divide-y divide-line">
          {(
            [
              ["summon", "Summon Command Bar", "Opens Freefall from any app"],
              ["pushToTalk", "Push-to-Talk", "Hold to speak a command"],
              ["stop", "Emergency Kill Switch", "Global double-tap stop (always active)"]
            ] as const
          ).map(([key, label, hint]) => (
            <Row key={key} label={label} hint={hint}>
              <div className="flex items-center gap-2">
                {recording === key ? (
                  <Badge tone="accent">Press keys…</Badge>
                ) : (
                  <Hotkey combo={hotkeys[key]} />
                )}
                {key !== "stop" && (
                  <Button size="xs" variant="secondary" onClick={() => setRecording(recording === key ? null : key)}>
                    {recording === key ? "Cancel" : "Record"}
                  </Button>
                )}
              </div>
            </Row>
          ))}
        </div>
      </Section>

      <Section
        title="Ghost Cursor Speed"
        description="Controls how fast the visible cursor travels before clicking."
        action={
          <Button size="xs" variant="secondary" onClick={() => setPreviewRight((p) => !p)}>
            <Play className="h-3 w-3" />
            Preview
          </Button>
        }
      >
        <div className="space-y-3">
          <div className="flex items-center gap-4">
            <Slider value={cursorSpeed} onValueChange={setCursorSpeed} min={0.5} max={2} step={0.1} label="Cursor speed" />
            <span className="ff-num w-12 text-right font-mono text-xs text-fg">{cursorSpeed.toFixed(1)}×</span>
          </div>
          <div className="relative h-10 overflow-hidden rounded-lg border border-line bg-sunken/50">
            <div
              className="absolute top-1/2 flex -translate-y-1/2 items-center gap-1.5"
              style={{
                left: previewRight ? "calc(100% - 88px)" : "12px",
                transition: `left ${Math.round(700 / cursorSpeed)}ms cubic-bezier(0.33, 1, 0.68, 1)`
              }}
            >
              <span className="h-3 w-3 rounded-full bg-accent shadow-[0_0_10px_rgba(34,211,238,0.6)]" />
              <span className="rounded bg-accent px-1.5 py-0.5 text-[10px] font-semibold text-[#04141A]">Freefall</span>
            </div>
          </div>
        </div>
      </Section>

      <Section title="Theme">
        <Row label="Appearance" hint="Dark obsidian default or crisp light mode">
          <Segmented<ThemePref>
            label="Theme"
            value={theme}
            onValueChange={setTheme}
            options={[
              { value: "dark", label: "Dark", icon: <Moon className="h-3 w-3" /> },
              { value: "light", label: "Light", icon: <Sun className="h-3 w-3" /> },
              { value: "system", label: "System", icon: <Monitor className="h-3 w-3" /> }
            ]}
          />
        </Row>
      </Section>
    </div>
  );
}
