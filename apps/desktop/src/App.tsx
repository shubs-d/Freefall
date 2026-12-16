import React, { useEffect, useState } from "react";
import {
  AppConfigDto,
  AuditSessionSummary,
  AuditTimelineItem,
  DoctorReport,
  NoteDto,
  ProfileSummary,
  RuntimeSnapshot,
  api
} from "./api";

type TabId = "command" | "models" | "safety" | "notes" | "history" | "doctor";

export function App(): React.ReactElement {
  const [theme, setTheme] = useState<"dark" | "light">("dark");
  const [tab, setTab] = useState<TabId>("command");
  const [doctor, setDoctor] = useState<DoctorReport | null>(null);
  const [cfg, setCfg] = useState<AppConfigDto | null>(null);
  const [profiles, setProfiles] = useState<ProfileSummary[]>([]);
  const [snap, setSnap] = useState<RuntimeSnapshot>({
    status: "idle",
    voice_listening: false,
    caption: "Ready",
    last_outcome: null,
    events: [],
    timings: []
  });

  // Command bar controls
  const [prompt, setPrompt] = useState("");
  const [steering, setSteering] = useState("");
  const [provider, setProvider] = useState("openai_compat");
  const [modelOverride, setModelOverride] = useState("");
  const [preset, setPreset] = useState<"careful" | "balanced" | "fast">("fast");
  const [guideMode, setGuideMode] = useState(false);
  const [dryRun, setDryRun] = useState(false);

  // Keychain form
  const [keyAccount, setKeyAccount] = useState("gemini");
  const [keyValue, setKeyValue] = useState("");
  const [statusMsg, setStatusMsg] = useState<string | null>(null);

  // Notes & Audit state
  const [notes, setNotes] = useState<NoteDto[]>([]);
  const [noteApp, setNoteApp] = useState("");
  const [noteBody, setNoteBody] = useState("");
  const [audits, setAudits] = useState<AuditSessionSummary[]>([]);
  const [selectedTimeline, setSelectedTimeline] = useState<AuditTimelineItem[]>([]);

  // Safety text helpers
  const [allowAppsText, setAllowAppsText] = useState("");
  const [denyAppsText, setDenyAppsText] = useState("");
  const [redactText, setRedactText] = useState("");

  useEffect(() => {
    document.documentElement.setAttribute("data-theme", theme);
  }, [theme]);

  const refreshAll = async () => {
    try {
      const [d, c, p] = await Promise.all([
        api.getDoctor(),
        api.getConfig(),
        api.listProfiles()
      ]);
      setDoctor(d);
      setCfg(c);
      setPreset(c.preset);
      if (
        c.provider_name.toLowerCase().includes("ollama") ||
        c.base_url.includes("127.0.0.1") ||
        c.base_url.includes("localhost")
      ) {
        setProvider("openai_compat");
      } else if (c.provider_name.toLowerCase().includes("groq")) {
        setProvider("groq");
      } else if (c.provider_name.toLowerCase().includes("anthropic")) {
        setProvider("anthropic");
      } else if (c.provider_name.toLowerCase().includes("gemini")) {
        setProvider("gemini");
      }
      if (c.model) {
        setModelOverride(c.model);
      }
      setAllowAppsText(c.allow_apps.join(", "));
      setDenyAppsText(c.deny_apps.join(", "));
      setRedactText(
        c.redact_rects.map((r) => `${r.x},${r.y},${r.w},${r.h}`).join("\n")
      );
      setProfiles(p);
    } catch (err) {
      setStatusMsg(`Startup warning: ${String(err)}`);
    }
  };

  useEffect(() => {
    void refreshAll();
    const timer = window.setInterval(() => {
      api
        .getSnapshot()
        .then(setSnap)
        .catch(() => {});
    }, 450);
    return () => window.clearInterval(timer);
  }, []);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape" && snap.status === "running") {
        void api.stopTask();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [snap.status]);

  const handleRun = async (customPrompt?: string) => {
    const text = (customPrompt ?? prompt).trim();
    if (!text) return;
    setStatusMsg(null);
    try {
      await api.startTask({
        prompt: text,
        provider,
        model: modelOverride.trim() || null,
        preset,
        guide: guideMode,
        dryRun
      });
    } catch (err) {
      setStatusMsg(`Failed to start task: ${String(err)}`);
    }
  };

  const handleSteer = async () => {
    if (!steering.trim()) return;
    await api.steerTask(steering.trim());
    setSteering("");
  };

  const handleSaveSafety = async () => {
    if (!cfg) return;
    const rects = redactText
      .split("\n")
      .map((line) => line.trim())
      .filter(Boolean)
      .map((line) => {
        const [x, y, w, h] = line.split(",").map((n) => Number.parseInt(n.trim(), 10));
        return { x: x || 0, y: y || 0, w: Math.max(1, w || 1), h: Math.max(1, h || 1) };
      });
    const next: AppConfigDto = {
      ...cfg,
      preset,
      allow_apps: allowAppsText
        .split(",")
        .map((s) => s.trim())
        .filter(Boolean),
      deny_apps: denyAppsText
        .split(",")
        .map((s) => s.trim())
        .filter(Boolean),
      redact_rects: rects
    };
    await api.saveConfig(next);
    setCfg(next);
    setStatusMsg("Saved safety & privacy settings to config.toml.");
  };

  const totalSpend = snap.timings.reduce((acc, t) => acc + t.cost_usd, 0);

  return (
    <div className="app-shell">
      <header className="topbar">
        <div className="brand">
          <span aria-hidden="true">🪂</span>
          <span>Freefall</span>
          <span
            className={`status-pill ${snap.status === "paused" ? "paused" : snap.status === "running" ? "running" : ""}`}
            role="status"
            aria-live="polite"
          >
            {snap.status === "paused"
              ? "YOU HAVE CONTROL"
              : snap.voice_listening
                ? `VOICE LISTENING · ${snap.status.toUpperCase()}`
                : `${snap.status.toUpperCase()} · ${snap.caption}`}
          </span>
        </div>

        <div className="row">
          {snap.status === "paused" && (
            <button
              onClick={() => void api.resumeTask()}
              aria-label="Resume paused task"
            >
              Resume
            </button>
          )}
          {snap.status === "running" && (
            <button
              onClick={() => void api.pauseTask()}
              aria-label="Pause task and take control"
            >
              Pause
            </button>
          )}
          <button
            className="danger"
            onClick={() => void api.stopTask()}
            aria-label="Emergency Stop (Double-Esc)"
          >
            STOP
          </button>
          <button
            onClick={() => setTheme(theme === "dark" ? "light" : "dark")}
            aria-label="Toggle light and dark theme"
          >
            {theme === "dark" ? "Light" : "Dark"}
          </button>
        </div>
      </header>

      {cfg && !cfg.first_run_acknowledged && (
        <section
          className="card disclosure-banner"
          aria-label="First-run privacy disclosure"
        >
          <h3 style={{ marginTop: 0 }}>Privacy & Data Disclosure (First Run)</h3>
          <p className="muted">
            <strong>Zero Freefall backend, zero accounts, zero telemetry.</strong>{" "}
            When you choose a <strong>local model</strong> (Ollama, LM Studio, llama.cpp, vLLM),{" "}
            <strong>nothing leaves your machine</strong>. When you choose a{" "}
            <strong>hosted provider</strong> (Gemini, Groq, OpenAI, Anthropic), downscaled screen
            frames, active window titles, and your command go <em>only</em> to the API endpoint you
            configured using your OS keychain secret. Redacted regions are scrubbed before encoding,
            and screenshots are never stored on disk by default.
          </p>
          <div className="row">
            <button
              className="primary"
              onClick={async () => {
                await api.ackFirstRun();
                await refreshAll();
              }}
            >
              I Understand — Enable Freefall
            </button>
            <button
              onClick={() => {
                setProvider("fake");
                setDryRun(true);
                void handleRun("Run deterministic onboarding demo task");
              }}
            >
              Try Safe Offline Demo Task
            </button>
          </div>
        </section>
      )}

      {statusMsg && (
        <div className="card" role="alert">
          {statusMsg}
        </div>
      )}

      <nav className="tabs" role="tablist" aria-label="Freefall navigation">
        {(
          [
            ["command", "Command & HUD"],
            ["models", "Models & Keys"],
            ["safety", "Safety & Redaction"],
            ["notes", "App Notes"],
            ["history", "Audit & Replay"],
            ["doctor", "Platform Doctor"]
          ] as [TabId, string][]
        ).map(([id, label]) => (
          <button
            key={id}
            role="tab"
            aria-selected={tab === id}
            className={tab === id ? "tab-active" : ""}
            onClick={() => {
              setTab(id);
              if (id === "notes") void api.listNotes().then(setNotes);
              if (id === "history") void api.listAudits().then(setAudits);
              if (id === "doctor") void refreshAll();
            }}
          >
            {label}
          </button>
        ))}
      </nav>

      {tab === "command" && (
        <main>
          <section className="card" aria-label="Command bar">
            <div className="row" style={{ marginBottom: 10 }}>
              <input
                type="text"
                className="grow"
                aria-label="Task instruction"
                placeholder="Say or type what you want done (e.g. 'Open text editor and draft meeting notes')..."
                value={prompt}
                onChange={(e) => setPrompt(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") void handleRun();
                }}
              />
              <button
                className="primary"
                onClick={() => void handleRun()}
                disabled={snap.status === "running"}
              >
                {guideMode ? "Guide Me" : "Run"}
              </button>
              <button
                className={snap.voice_listening ? "tab-active" : ""}
                onClick={() => void api.toggleVoice(provider, guideMode)}
                aria-pressed={snap.voice_listening}
                aria-label="Toggle live microphone voice control"
              >
                {snap.voice_listening ? "🎙 Mic On" : "🎙 Voice"}
              </button>
            </div>

            <div className="row">
              <label>
                Provider:{" "}
                <select
                  aria-label="Model provider"
                  value={provider}
                  onChange={(e) => setProvider(e.target.value)}
                >
                  <option value="gemini">Google Gemini</option>
                  <option value="groq">Groq</option>
                  <option value="openai_compat">OpenAI-Compatible / Ollama</option>
                  <option value="anthropic">Anthropic</option>
                  <option value="fake">Deterministic Fake (Demo)</option>
                </select>
              </label>

              <label>
                Preset:{" "}
                <select
                  aria-label="Execution preset"
                  value={preset}
                  onChange={(e) =>
                    setPreset(e.target.value as "careful" | "balanced" | "fast")
                  }
                >
                  <option value="careful">Careful (1280px + OCR)</option>
                  <option value="balanced">Balanced (1024px)</option>
                  <option value="fast">Fast (960px + rapid cursor)</option>
                </select>
              </label>

              <label className="row">
                <input
                  type="checkbox"
                  checked={guideMode}
                  onChange={(e) => setGuideMode(e.target.checked)}
                />
                Guide Mode (annotate & explain only)
              </label>

              <label className="row">
                <input
                  type="checkbox"
                  checked={dryRun}
                  onChange={(e) => setDryRun(e.target.checked)}
                />
                Dry-run
              </label>
            </div>

            <div className="row" style={{ marginTop: 12 }}>
              <input
                type="text"
                className="grow"
                aria-label="Mid-task steering correction"
                placeholder="Mid-task steering ('no, click the second tab instead')..."
                value={steering}
                onChange={(e) => setSteering(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === "Enter") void handleSteer();
                }}
              />
              <button onClick={() => void handleSteer()}>Steer Live</button>
            </div>
          </section>

          <div className="grid-2">
            <section className="card" aria-label="Live action log">
              <h3 style={{ marginTop: 0 }}>Live Action & Policy Stream</h3>
              {snap.last_outcome && (
                <p className="muted">Last outcome: {snap.last_outcome}</p>
              )}
              <div className="log-box" role="log" aria-live="polite">
                {snap.events.length === 0 ? (
                  <span className="muted">No events yet in this session.</span>
                ) : (
                  snap.events.map((line, i) => <div key={i}>{line}</div>)
                )}
              </div>
            </section>

            <section className="card" aria-label="Developer performance HUD">
              <h3 style={{ marginTop: 0 }}>
                Dev HUD (Est. Spend: ${totalSpend.toFixed(5)})
              </h3>
              <table className="hud-table">
                <thead>
                  <tr>
                    <th>#</th>
                    <th>Cap</th>
                    <th>Enc</th>
                    <th>TTFT</th>
                    <th>1stAct</th>
                    <th>Act</th>
                    <th>Settle</th>
                    <th>Tok (in/out)</th>
                  </tr>
                </thead>
                <tbody>
                  {snap.timings.map((t) => (
                    <tr key={t.step}>
                      <td>{t.step}</td>
                      <td>{t.capture_ms}ms</td>
                      <td>{t.encode_ms}ms</td>
                      <td>{t.ttft_ms}ms</td>
                      <td>{t.first_action_ms}ms</td>
                      <td>{t.actuate_ms}ms</td>
                      <td>{t.settle_ms}ms</td>
                      <td>
                        {t.usage.input_tokens}/{t.usage.output_tokens}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </section>
          </div>
        </main>
      )}

      {tab === "models" && (
        <section className="card">
          <h3 style={{ marginTop: 0 }}>OS Keychain Credentials (`dev.freefall.app`)</h3>
          <p className="muted">
            Keys live strictly in your OS keychain (GNOME Keyring / KWallet / Windows Credential
            Manager) and are never written to config files or logs.
          </p>
          <div className="row" style={{ marginBottom: 14 }}>
            <select
              aria-label="Keychain account"
              value={keyAccount}
              onChange={(e) => setKeyAccount(e.target.value)}
            >
              <option value="gemini">gemini</option>
              <option value="groq">groq</option>
              <option value="openai">openai</option>
              <option value="anthropic">anthropic</option>
              <option value="openrouter">openrouter</option>
            </select>
            <input
              type="password"
              className="grow"
              aria-label="API key value"
              placeholder="Paste API key (stored directly in OS keychain)..."
              value={keyValue}
              onChange={(e) => setKeyValue(e.target.value)}
            />
            <button
              className="primary"
              onClick={async () => {
                if (!keyValue.trim()) return;
                await api.setKey(keyAccount, keyValue.trim());
                setKeyValue("");
                await refreshAll();
                setStatusMsg(`Saved '${keyAccount}' key in OS keychain.`);
              }}
            >
              Save Key
            </button>
            <button
              onClick={async () => {
                await api.deleteKey(keyAccount);
                await refreshAll();
                setStatusMsg(`Removed '${keyAccount}' key from OS keychain.`);
              }}
            >
              Delete Key
            </button>
          </div>

          <div className="row" style={{ marginBottom: 14 }}>
            <label className="grow">
              Optional Model ID Override:{" "}
              <input
                type="text"
                value={modelOverride}
                onChange={(e) => setModelOverride(e.target.value)}
                placeholder="e.g. gemini-3.5-flash-lite or qwen2.5vl:7b"
              />
            </label>
          </div>

          <h4>Validated YAML Model Profiles (`profiles/*.yaml`)</h4>
          <table className="hud-table">
            <thead>
              <tr>
                <th>Profile ID</th>
                <th>Provider</th>
                <th>Model</th>
                <th>Preset</th>
                <th>Max Edge</th>
                <th>FPS</th>
              </tr>
            </thead>
            <tbody>
              {profiles.map((p) => (
                <tr key={p.id}>
                  <td>{p.id}</td>
                  <td>{p.provider}</td>
                  <td>{p.model}</td>
                  <td>{p.recommended_preset}</td>
                  <td>{p.max_long_edge}px</td>
                  <td>{p.target_fps}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </section>
      )}

      {tab === "safety" && cfg && (
        <section className="card">
          <h3 style={{ marginTop: 0 }}>Policy Allow/Deny Lists, Frame Redaction & Budgets</h3>
          <div className="grid-2">
            <div>
              <label>
                Allowed Apps (comma-separated, empty = all non-denied):
                <input
                  type="text"
                  style={{ width: "100%", marginTop: 6 }}
                  value={allowAppsText}
                  onChange={(e) => setAllowAppsText(e.target.value)}
                  placeholder="e.g. firefox, gimp, code"
                />
              </label>
              <div style={{ height: 12 }} />
              <label>
                Extra Denied Apps/Titles (password managers & polkit/UAC are always denied):
                <input
                  type="text"
                  style={{ width: "100%", marginTop: 6 }}
                  value={denyAppsText}
                  onChange={(e) => setDenyAppsText(e.target.value)}
                  placeholder="e.g. signal, ledger, bank"
                />
              </label>
              <div style={{ height: 12 }} />
              <label className="row">
                <input
                  type="checkbox"
                  checked={cfg.allow_web_tools}
                  onChange={(e) =>
                    setCfg({ ...cfg, allow_web_tools: e.target.checked })
                  }
                />
                Allow opt-in `web_fetch` documentation lookup (Requirement R7)
              </label>
              <label className="row" style={{ marginTop: 8 }}>
                <input
                  type="checkbox"
                  checked={cfg.tts_enabled}
                  onChange={(e) =>
                    setCfg({ ...cfg, tts_enabled: e.target.checked })
                  }
                />
                Enable TTS spoken narration with barge-in
              </label>
            </div>

            <div>
              <label>
                Pre-Encode Redaction Rectangles (`x,y,w,h` per line, scrubbed before JPEG encode):
                <textarea
                  value={redactText}
                  onChange={(e) => setRedactText(e.target.value)}
                  placeholder="0,1040,1920,40"
                />
              </label>
              <div className="row" style={{ marginTop: 10 }}>
                <label>
                  Max Steps:{" "}
                  <input
                    type="number"
                    style={{ width: 80 }}
                    value={cfg.max_steps}
                    onChange={(e) =>
                      setCfg({ ...cfg, max_steps: Number(e.target.value) || 15 })
                    }
                  />
                </label>
                <label>
                  Max Spend ($):{" "}
                  <input
                    type="number"
                    step="0.1"
                    style={{ width: 90 }}
                    value={cfg.max_spend_usd}
                    onChange={(e) =>
                      setCfg({
                        ...cfg,
                        max_spend_usd: Number(e.target.value) || 1.0
                      })
                    }
                  />
                </label>
              </div>
            </div>
          </div>
          <div style={{ marginTop: 14 }}>
            <button className="primary" onClick={() => void handleSaveSafety()}>
              Save Safety & Budget Config
            </button>
          </div>
        </section>
      )}

      {tab === "notes" && (
        <section className="card">
          <h3 style={{ marginTop: 0 }}>Per-App Learned Notes (Requirement R7)</h3>
          <p className="muted">
            Markdown notes are automatically injected into the system prompt when that app is
            frontmost.
          </p>
          <div className="grid-2">
            <div>
              <h4>Stored Apps ({notes.length})</h4>
              {notes.map((n) => (
                <div
                  key={n.app}
                  className="row"
                  style={{ justifyContent: "space-between", marginBottom: 6 }}
                >
                  <button
                    onClick={() => {
                      setNoteApp(n.app);
                      setNoteBody(n.content);
                    }}
                  >
                    {n.app}
                  </button>
                  <button
                    onClick={async () => {
                      await api.deleteNote(n.app);
                      setNotes(await api.listNotes());
                    }}
                  >
                    Delete
                  </button>
                </div>
              ))}
            </div>
            <div>
              <input
                type="text"
                style={{ width: "100%", marginBottom: 8 }}
                placeholder="Application name (e.g. gimp, blender, firefox)"
                value={noteApp}
                onChange={(e) => setNoteApp(e.target.value)}
              />
              <textarea
                value={noteBody}
                onChange={(e) => setNoteBody(e.target.value)}
                placeholder="# Shortcuts & Tips..."
              />
              <button
                className="primary"
                style={{ marginTop: 8 }}
                onClick={async () => {
                  if (!noteApp.trim()) return;
                  await api.saveNote(noteApp.trim(), noteBody);
                  setNotes(await api.listNotes());
                  setStatusMsg(`Saved notes for '${noteApp.trim()}'.`);
                }}
              >
                Save App Note
              </button>
            </div>
          </div>
        </section>
      )}

      {tab === "history" && (
        <section className="card">
          <div className="row" style={{ justifyContent: "space-between" }}>
            <h3 style={{ marginTop: 0 }}>
              Tamper-Evident SHA-256 Session Audit Logs ({audits.length})
            </h3>
            <button
              className="danger"
              onClick={async () => {
                const count = await api.deleteAllAudits();
                setAudits([]);
                setSelectedTimeline([]);
                setStatusMsg(`Deleted ${count} audit session log(s).`);
              }}
            >
              One-Click Delete All Logs
            </button>
          </div>
          <div className="grid-2">
            <div className="log-box">
              {audits.map((a) => (
                <div
                  key={a.path}
                  className="row"
                  style={{ justifyContent: "space-between", marginBottom: 6 }}
                >
                  <button
                    onClick={async () =>
                      setSelectedTimeline(await api.loadTimeline(a.path))
                    }
                  >
                    {a.filename}
                  </button>
                  <span className={a.error ? "badge-warn" : "badge-ok"}>
                    {a.error ? "TAMPERED" : `✓ ${a.verified_records} verified`}
                  </span>
                </div>
              ))}
            </div>
            <div className="log-box">
              {selectedTimeline.length === 0 ? (
                <span className="muted">Select a session to replay its verified timeline.</span>
              ) : (
                selectedTimeline.map((item) => (
                  <div key={item.seq} style={{ marginBottom: 6 }}>
                    <strong>#{item.seq}</strong> [{item.event}]{" "}
                    <span className="muted">{item.hash_prefix}..</span>
                    <div>{item.detail}</div>
                  </div>
                ))
              )}
            </div>
          </div>
        </section>
      )}

      {tab === "doctor" && doctor && (
        <section className="card">
          <h3 style={{ marginTop: 0 }}>Platform Readiness Diagnostics</h3>
          <table className="hud-table">
            <tbody>
              <tr>
                <th>OS / Arch</th>
                <td>{doctor.os_arch}</td>
              </tr>
              <tr>
                <th>Display Backend</th>
                <td>{doctor.display_backend}</td>
              </tr>
              <tr>
                <th>OS Keychain</th>
                <td>
                  {doctor.keychain_detail} (keys:{" "}
                  {doctor.configured_keys.join(", ") || "none"})
                </td>
              </tr>
              <tr>
                <th>Wayland uinput / evdev</th>
                <td>
                  uinput writable: {String(doctor.uinput_writable)} · physical evdev
                  devices: {doctor.evdev_readable_count}
                </td>
              </tr>
              <tr>
                <th>Microphone</th>
                <td>{doctor.microphone ?? "none detected"}</td>
              </tr>
              <tr>
                <th>Local Whisper Driver</th>
                <td>
                  {doctor.local_whisper ?? "not found"} ({doctor.whisper_models.length}{" "}
                  ggml model(s))
                </td>
              </tr>
              <tr>
                <th>Tesseract Local OCR</th>
                <td>{doctor.tesseract_ocr ? "Available" : "Not installed"}</td>
              </tr>
              <tr>
                <th>Local Model Servers</th>
                <td>
                  Ollama (:11434): {doctor.ollama_running ? "Listening" : "Offline"} ·
                  LM Studio (:1234): {doctor.lmstudio_running ? "Listening" : "Offline"}
                </td>
              </tr>
            </tbody>
          </table>
        </section>
      )}
    </div>
  );
}
