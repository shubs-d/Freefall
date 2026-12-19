import {
  AlertTriangle,
  Check,
  Eye,
  Monitor,
  Plus,
  RefreshCw,
  Save,
  ShieldAlert,
  Trash2
} from "lucide-react";
import { useEffect, useState } from "react";
import { ipc, type EnvironmentProfileDto, type ResolvedEnvironmentDto } from "../../lib/ipc";
import { Button } from "../ui/button";
import { Input, Segmented, Select } from "../ui/controls";
import { Badge, Section, StatusDot } from "../ui/primitives";

const BUILTIN_IDS = [
  { id: "omarchy-hyprland", label: "Omarchy · Hyprland (Wayland)" },
  { id: "windows", label: "Windows 10/11" },
  { id: "linux-gnome", label: "Linux · GNOME" },
  { id: "linux-generic", label: "Linux · Generic Desktop" }
];

export function EnvironmentPane() {
  const [resolved, setResolved] = useState<ResolvedEnvironmentDto | null>(null);
  const [profile, setProfile] = useState<EnvironmentProfileDto | null>(null);
  const [syncing, setSyncing] = useState(false);
  const [saving, setSaving] = useState(false);
  const [savedMsg, setSavedMsg] = useState<string | null>(null);
  const [promptPreview, setPromptPreview] = useState<string | null>(null);

  const load = async (preferredId?: string) => {
    setSyncing(true);
    try {
      const res = await ipc<ResolvedEnvironmentDto>("get_environment_profile", {
        preferredId: preferredId ?? null
      });
      setResolved(res);
      setProfile(res.profile);
    } finally {
      setSyncing(false);
    }
  };

  useEffect(() => {
    void load();
  }, []);

  const handleSave = async () => {
    if (!profile) return;
    setSaving(true);
    setSavedMsg(null);
    try {
      const path = await ipc<string>("save_environment_override", { profile });
      setSavedMsg(`Saved to ${path}`);
      setTimeout(() => setSavedMsg(null), 3000);
    } finally {
      setSaving(false);
    }
  };

  const handlePreviewPrompt = async () => {
    if (!profile) return;
    if (promptPreview !== null) {
      setPromptPreview(null);
      return;
    }
    const text = await ipc<string>("preview_environment_prompt", { profile });
    setPromptPreview(text);
  };

  if (!profile || !resolved) {
    return <div className="py-10 text-center text-xs text-fg-subtle">Loading environment profile…</div>;
  }

  const approxTokens = Math.ceil((promptPreview?.length ?? 0) / 4);

  return (
    <div className="space-y-5">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div>
          <h2 className="text-base font-semibold text-fg">Environment & Shortcuts</h2>
          <p className="mt-0.5 text-xs text-fg-muted">
            Desktop-aware keybindings, clipboard rules, and restricted shortcuts compiled into Freefall&apos;s cached prompt prefix.
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <Button size="sm" variant="secondary" onClick={() => void load(profile.id)} disabled={syncing}>
            <RefreshCw className={syncing ? "h-3.5 w-3.5 animate-spin" : "h-3.5 w-3.5"} />
            Sync Live Bindings
          </Button>
          <Button size="sm" variant="secondary" onClick={() => void handlePreviewPrompt()}>
            <Eye className="h-3.5 w-3.5" />
            {promptPreview !== null ? "Hide Prompt" : "Preview Compiled Prompt"}
          </Button>
          <Button size="sm" variant="primary" onClick={() => void handleSave()} disabled={saving}>
            {savedMsg ? <Check className="h-3.5 w-3.5" /> : <Save className="h-3.5 w-3.5" />}
            {saving ? "Saving…" : "Save Override"}
          </Button>
        </div>
      </div>

      {/* Detection banner + Profile Selector */}
      <div className="ff-card flex flex-wrap items-center justify-between gap-4 px-5 py-3.5">
        <div className="flex flex-wrap items-center gap-2.5">
          <Monitor className="h-4 w-4 text-accent-ink" />
          <Badge tone="accent">
            <StatusDot tone="accent" />
            Detected: {resolved.profile.display_name}
          </Badge>
          <Badge tone="neutral" mono>
            {profile.window_manager.style} · titlebars:{profile.window_manager.has_titlebars ? "on" : "off"}
          </Badge>
          <Badge tone={resolved.live_bindings_count > 0 ? "success" : "neutral"} mono>
            {resolved.live_bindings_count} live bindings
          </Badge>
          {savedMsg && <Badge tone="success">{savedMsg}</Badge>}
        </div>
        <div className="w-56">
          <Select
            aria-label="Select environment profile"
            value={profile.id}
            onChange={(e) => void load(e.target.value)}
          >
            {BUILTIN_IDS.map((b) => (
              <option key={b.id} value={b.id}>
                {b.label}
              </option>
            ))}
          </Select>
        </div>
      </div>

      {/* Hotkey collision warning */}
      {resolved.collisions.length > 0 && (
        <div className="flex items-start gap-2.5 rounded-xl border border-warning/40 bg-warning/10 px-4 py-3 text-xs text-warning">
          <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
          <div>
            <div className="font-semibold">Hotkey collision detected</div>
            {resolved.collisions.map((c, idx) => (
              <div key={idx} className="mt-0.5 font-mono text-[11px] text-fg-muted">
                {c.configured_hotkey} conflicts with {c.conflicting_binding} ({c.description})
              </div>
            ))}
          </div>
        </div>
      )}

      {/* Compiled Prompt Preview */}
      {promptPreview !== null && (
        <Section
          title="Compiled System Prompt Prefix"
          description={`Injected once into the static cached system prompt (~${approxTokens} tokens, ${promptPreview.length} chars).`}
        >
          <pre className="ff-scroll max-h-64 overflow-auto rounded-lg border border-line bg-sunken/70 p-3.5 font-mono text-[11px] leading-relaxed text-fg whitespace-pre-wrap">
            {promptPreview}
          </pre>
        </Section>
      )}

      {/* Clipboard Keys */}
      <Section
        title="Clipboard Keys"
        description="Used by the input layer for long/non-ASCII paste instead of hardcoded Ctrl+V."
      >
        <div className="grid grid-cols-2 gap-3 sm:grid-cols-5">
          {(
            [
              ["copy", "Copy"],
              ["paste", "Paste"],
              ["cut", "Cut"],
              ["terminal_paste", "Terminal Paste"],
              ["select_all", "Select All"]
            ] as const
          ).map(([key, label]) => (
            <div key={key}>
              <label className="ff-label mb-1 block">{label}</label>
              <Input
                value={profile.clipboard[key]}
                onChange={(e) =>
                  setProfile({ ...profile, clipboard: { ...profile.clipboard, [key]: e.target.value } })
                }
                className="font-mono text-xs"
              />
            </div>
          ))}
        </div>
      </Section>

      {/* App Shortcuts Table */}
      <Section
        title="App Shortcuts"
        description="Shortcuts and launch commands preferred over clicking desktop icons."
        action={
          <Button
            size="xs"
            variant="secondary"
            onClick={() =>
              setProfile({
                ...profile,
                apps: [
                  ...profile.apps,
                  { name: "New App", category: "custom", launch_shortcut: "", launch_command: "", notes: "" }
                ]
              })
            }
          >
            <Plus className="h-3 w-3" />
            Add App
          </Button>
        }
      >
        <div className="space-y-2">
          <div className="grid grid-cols-[1.2fr_1fr_1.5fr_32px] gap-2 px-1 ff-label">
            <span>App Name</span>
            <span>Shortcut</span>
            <span>Launch Command</span>
            <span />
          </div>
          {profile.apps.map((app, i) => (
            <div key={i} className="grid grid-cols-[1.2fr_1fr_1.5fr_32px] items-center gap-2">
              <Input
                value={app.name}
                onChange={(e) => {
                  const apps = [...profile.apps];
                  apps[i] = { ...apps[i], name: e.target.value };
                  setProfile({ ...profile, apps });
                }}
              />
              <Input
                value={app.launch_shortcut}
                onChange={(e) => {
                  const apps = [...profile.apps];
                  apps[i] = { ...apps[i], launch_shortcut: e.target.value };
                  setProfile({ ...profile, apps });
                }}
                placeholder="Super+Return"
                className="font-mono text-xs"
              />
              <Input
                value={app.launch_command}
                onChange={(e) => {
                  const apps = [...profile.apps];
                  apps[i] = { ...apps[i], launch_command: e.target.value };
                  setProfile({ ...profile, apps });
                }}
                placeholder="command"
                className="font-mono text-xs"
              />
              <Button
                size="icon-sm"
                variant="ghost"
                aria-label={`Remove ${app.name}`}
                onClick={() =>
                  setProfile({ ...profile, apps: profile.apps.filter((_, idx) => idx !== i) })
                }
              >
                <Trash2 className="h-3.5 w-3.5 text-fg-subtle" />
              </Button>
            </div>
          ))}
        </div>
      </Section>

      {/* Restricted Shortcuts */}
      <Section
        title="Restricted Shortcuts"
        description="Enforced outside the model by PolicyEngine. Deny blocks immediately; Confirm pauses for approval."
        action={
          <Button
            size="xs"
            variant="secondary"
            onClick={() =>
              setProfile({
                ...profile,
                restricted_shortcuts: [
                  ...profile.restricted_shortcuts,
                  { keys: "Super+L", reason: "Session lock", policy_action: "deny" }
                ]
              })
            }
          >
            <Plus className="h-3 w-3" />
            Add Rule
          </Button>
        }
      >
        <div className="space-y-2">
          {profile.restricted_shortcuts.map((r, i) => (
            <div key={i} className="grid grid-cols-[150px_1fr_140px_32px] items-center gap-2">
              <div className="relative">
                <Input
                  value={r.keys}
                  onChange={(e) => {
                    const list = [...profile.restricted_shortcuts];
                    list[i] = { ...list[i], keys: e.target.value };
                    setProfile({ ...profile, restricted_shortcuts: list });
                  }}
                  className="font-mono text-xs"
                />
              </div>
              <Input
                value={r.reason}
                onChange={(e) => {
                  const list = [...profile.restricted_shortcuts];
                  list[i] = { ...list[i], reason: e.target.value };
                  setProfile({ ...profile, restricted_shortcuts: list });
                }}
                placeholder="Why this shortcut is restricted"
              />
              <Segmented<"confirm" | "deny">
                size="sm"
                label={`Policy for ${r.keys}`}
                value={r.policy_action}
                onValueChange={(policy_action) => {
                  const list = [...profile.restricted_shortcuts];
                  list[i] = { ...list[i], policy_action };
                  setProfile({ ...profile, restricted_shortcuts: list });
                }}
                options={[
                  { value: "confirm", label: "Confirm" },
                  { value: "deny", label: "Deny" }
                ]}
              />
              <Button
                size="icon-sm"
                variant="ghost"
                aria-label={`Remove restricted shortcut ${r.keys}`}
                onClick={() =>
                  setProfile({
                    ...profile,
                    restricted_shortcuts: profile.restricted_shortcuts.filter((_, idx) => idx !== i)
                  })
                }
              >
                <ShieldAlert className="h-3.5 w-3.5 text-fg-subtle" />
              </Button>
            </div>
          ))}
        </div>
      </Section>

      {/* Custom Instructions */}
      <Section
        title="Custom Instructions"
        description="One concise behavioral rule per line, appended to the environment prompt block."
      >
        <textarea
          aria-label="Custom environment instructions"
          rows={4}
          value={profile.custom_instructions.join("\n")}
          onChange={(e) =>
            setProfile({
              ...profile,
              custom_instructions: e.target.value.split("\n")
            })
          }
          className="ff-focus ff-scroll w-full rounded-lg border border-line bg-surface p-3 font-mono text-xs leading-relaxed text-fg"
        />
      </Section>
    </div>
  );
}
