import { AnimatePresence, motion } from "framer-motion";
import {
  AlertTriangle,
  ArrowLeft,
  ArrowRight,
  Check,
  Cloud,
  HardDrive,
  KeyRound,
  Loader2,
  Lock,
  Play,
  RefreshCw,
  Server,
  ShieldCheck,
  Sparkles
} from "lucide-react";
import { useState } from "react";
import { getIpcMode, ipc, type ConnectionTest, type LocalModel } from "../../lib/ipc";
import { cn } from "../../lib/utils";
import { MOCK_DOCTOR, WINDOWS_READINESS } from "../../mock/data";
import { useFreefall } from "../../store/freefall";
import { LogoMark } from "../brand/logo";
import { Button } from "../ui/button";
import { Input, Segmented, Select } from "../ui/controls";
import { Badge, Kbd, StatusDot } from "../ui/primitives";

const STEPS = ["Privacy", "System Check", "Connect Model", "Safe Demo"];

/**
 * Surface D — 4-step 5-minute onboarding wizard with a thin top progress bar.
 */
export function OnboardingWizard({ onComplete }: { onComplete: () => void }) {
  const step = useFreefall((s) => s.onboardingStep);
  const setStep = useFreefall((s) => s.setOnboardingStep);
  const startDemo = useFreefall((s) => s.startDemo);
  const setSurface = useFreefall((s) => s.setSurface);
  const setModel = useFreefall((s) => s.setModel);
  const doctor = useFreefall((s) => s.doctor) ?? MOCK_DOCTOR;
  const isLive = getIpcMode() === "tauri";

  // Step 2: OS preview toggle (Linux / Windows)
  const [osView, setOsView] = useState<"linux" | "windows">("linux");

  // Step 3: Local scan + BYOK state
  const [mode, setMode] = useState<"local" | "byok">("local");
  const [scanning, setScanning] = useState(false);
  const [servers, setServers] = useState<LocalModel[] | null>(null);
  const [selectedLocal, setSelectedLocal] = useState("qwen3-vl:4b");
  const [byokProvider, setByokProvider] = useState("gemini");
  const [apiKey, setApiKey] = useState("");
  const [testing, setTesting] = useState(false);
  const [testResult, setTestResult] = useState<ConnectionTest | null>(null);

  const scanLocal = async () => {
    setScanning(true);
    setTestResult(null);
    try {
      const found = await ipc<LocalModel[]>("list_local_models");
      setServers(found);
    } finally {
      setScanning(false);
    }
  };

  const runTest = async (provider: string) => {
    setTesting(true);
    setTestResult(null);
    try {
      const res = await ipc<ConnectionTest>("test_provider_connection", {
        provider,
        secret: provider === "ollama" ? "" : apiKey
      });
      setTestResult(res);
      if (provider === "ollama" && res.ok) {
        setModel(selectedLocal);
      }
    } finally {
      setTesting(false);
    }
  };

  const linuxChecks = [
    { id: "display", label: "Display & compositor", detail: doctor.display_backend, status: "ok" as const },
    {
      id: "keychain",
      label: "OS Keychain",
      detail: doctor.keychain_detail,
      status: doctor.keychain_ok ? ("ok" as const) : ("warn" as const),
      fix: doctor.keychain_ok ? undefined : "Start gnome-keyring or KWallet for secure API key storage."
    },
    {
      id: "input",
      label: "Virtual input & physical takeover",
      detail: `${doctor.uinput_writable ? "uinput writable" : "uinput restricted"} · ${doctor.evdev_readable_count} evdev devices`,
      status: doctor.uinput_writable ? ("ok" as const) : ("warn" as const),
      fix: doctor.uinput_writable ? undefined : "Add your user to the input/uinput group for Wayland takeover."
    },
    {
      id: "mic",
      label: "Microphone & local STT",
      detail: `${doctor.microphone ?? "No microphone detected"} · ${doctor.local_whisper ?? "no local whisper"}`,
      status: doctor.microphone ? ("ok" as const) : ("warn" as const),
      fix: doctor.microphone ? undefined : "Connect a microphone or configure Cloud STT in Voice settings."
    },
    {
      id: "local",
      label: "Local LLM & OCR",
      detail: `Ollama: ${doctor.ollama_running ? "running" : "stopped"} · Tesseract OCR: ${doctor.tesseract_ocr ? "ready" : "missing"}`,
      status: doctor.ollama_running ? ("ok" as const) : ("warn" as const),
      fix: doctor.ollama_running ? undefined : "Start `ollama serve` for offline local models, or paste a BYOK key."
    }
  ];

  const checks = osView === "linux" ? linuxChecks : WINDOWS_READINESS;
  const pct = ((step + 1) / STEPS.length) * 100;

  return (
    <div
      role="dialog"
      aria-label="Freefall onboarding wizard"
      className="ff-card relative flex w-[680px] max-w-[calc(100vw-32px)] flex-col overflow-hidden shadow-window"
    >
      {/* Thin top progress bar */}
      <div className="h-[2px] w-full bg-fg/[0.06]">
        <motion.div
          className="h-full bg-accent"
          initial={false}
          animate={{ width: `${pct}%` }}
          transition={{ duration: 0.3, ease: [0.22, 1, 0.36, 1] }}
        />
      </div>

      {/* Header */}
      <div className="flex items-center justify-between border-b border-line px-6 py-4">
        <div className="flex items-center gap-2.5">
          <LogoMark className="h-6 w-6" />
          <div>
            <div className="text-[13px] font-semibold text-fg">Freefall Setup</div>
            <div className="text-2xs text-fg-subtle">
              Step {step + 1} of {STEPS.length} · {STEPS[step]}
            </div>
          </div>
        </div>
        <div className="flex items-center gap-1.5">
          {STEPS.map((label, idx) => (
            <button
              key={label}
              type="button"
              onClick={() => setStep(idx)}
              aria-label={`Go to step ${idx + 1}: ${label}`}
              className={cn(
                "ff-focus h-1.5 rounded-full transition-all",
                idx === step ? "w-6 bg-accent" : idx < step ? "w-2 bg-success/70" : "w-2 bg-fg/15"
              )}
            />
          ))}
        </div>
      </div>

      {/* Body */}
      <div className="min-h-[380px] px-6 py-6">
        <AnimatePresence mode="wait" initial={false}>
          {step === 0 && (
            <motion.div
              key="step-0"
              initial={{ opacity: 0, x: 10 }}
              animate={{ opacity: 1, x: 0 }}
              exit={{ opacity: 0, x: -10 }}
              transition={{ duration: 0.18 }}
              className="space-y-5"
            >
              <div>
                <h2 className="text-lg font-semibold tracking-[-0.015em] text-fg">
                  You bring the model. You keep control.
                </h2>
                <p className="mt-1 text-[13px] leading-relaxed text-fg-muted">
                  Freefall has no accounts, no cloud backend, and zero telemetry. Choose exactly where your screen frames go.
                </p>
              </div>

              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                <div className="rounded-xl border border-success/30 bg-success/[0.04] p-4">
                  <div className="flex items-center justify-between">
                    <span className="flex h-8 w-8 items-center justify-center rounded-lg bg-success/15 text-success">
                      <HardDrive className="h-4 w-4" />
                    </span>
                    <Badge tone="success">100% Offline</Badge>
                  </div>
                  <h3 className="mt-3 text-[13px] font-semibold text-fg">Local Model Mode</h3>
                  <p className="mt-1 text-xs leading-relaxed text-fg-muted">
                    Connect Ollama, LM Studio, or llama.cpp on your own GPU.{" "}
                    <strong className="font-medium text-fg">Zero data leaves your PC.</strong>
                  </p>
                </div>

                <div className="rounded-xl border border-line bg-elevated/40 p-4">
                  <div className="flex items-center justify-between">
                    <span className="flex h-8 w-8 items-center justify-center rounded-lg bg-accent/15 text-accent-ink">
                      <Cloud className="h-4 w-4" />
                    </span>
                    <Badge tone="neutral">Direct BYOK</Badge>
                  </div>
                  <h3 className="mt-3 text-[13px] font-semibold text-fg">Bring Your Own Key</h3>
                  <p className="mt-1 text-xs leading-relaxed text-fg-muted">
                    Use Gemini, Anthropic, OpenAI, or OpenRouter.{" "}
                    <strong className="font-medium text-fg">Frames go only to your chosen provider.</strong>
                  </p>
                </div>
              </div>

              <div className="flex items-center gap-3 rounded-xl border border-line bg-fg/[0.02] px-4 py-3 text-xs text-fg-muted">
                <ShieldCheck className="h-4 w-4 shrink-0 text-success" />
                <span>
                  Move your mouse or type at any moment to pause Freefall in under <span className="font-mono text-fg">100 ms</span>. Press{" "}
                  <Kbd>Esc</Kbd> <Kbd>Esc</Kbd> anywhere to stop immediately.
                </span>
              </div>
            </motion.div>
          )}

          {step === 1 && (
            <motion.div
              key="step-1"
              initial={{ opacity: 0, x: 10 }}
              animate={{ opacity: 1, x: 0 }}
              exit={{ opacity: 0, x: -10 }}
              transition={{ duration: 0.18 }}
              className="space-y-4"
            >
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div>
                  <h2 className="text-base font-semibold text-fg">System readiness check</h2>
                  <p className="mt-0.5 text-xs text-fg-muted">Verifying capture, input isolation, keychain, and mic permissions.</p>
                </div>
                {!isLive && (
                  <Segmented<"linux" | "windows">
                    size="sm"
                    label="Preview OS checks"
                    value={osView}
                    onValueChange={setOsView}
                    options={[
                      { value: "linux", label: "Linux" },
                      { value: "windows", label: "Windows" }
                    ]}
                  />
                )}
              </div>

              <div className="divide-y divide-line overflow-hidden rounded-xl border border-line bg-surface">
                {checks.map((c) => (
                  <div key={c.id} className="flex items-start gap-3 px-4 py-3">
                    {c.status === "ok" ? (
                      <span className="mt-0.5 flex h-5 w-5 shrink-0 items-center justify-center rounded-full bg-success/15 text-success">
                        <Check className="h-3 w-3" strokeWidth={3} />
                      </span>
                    ) : (
                      <span className="mt-0.5 flex h-5 w-5 shrink-0 items-center justify-center rounded-full bg-warning/15 text-warning">
                        <AlertTriangle className="h-3 w-3" />
                      </span>
                    )}
                    <div className="min-w-0 flex-1">
                      <div className="text-[13px] font-medium text-fg">{c.label}</div>
                      <div className="font-mono text-[11px] text-fg-muted">{c.detail}</div>
                      {"fix" in c && c.fix && <div className="mt-1 text-2xs text-warning">{c.fix}</div>}
                    </div>
                  </div>
                ))}
              </div>
            </motion.div>
          )}

          {step === 2 && (
            <motion.div
              key="step-2"
              initial={{ opacity: 0, x: 10 }}
              animate={{ opacity: 1, x: 0 }}
              exit={{ opacity: 0, x: -10 }}
              transition={{ duration: 0.18 }}
              className="space-y-4"
            >
              <div>
                <h2 className="text-base font-semibold text-fg">Connect a vision model</h2>
                <p className="mt-0.5 text-xs text-fg-muted">Detect a local runtime or store a provider API key in your OS keychain.</p>
              </div>

              <div className="grid grid-cols-2 gap-3">
                <button
                  type="button"
                  onClick={() => {
                    setMode("local");
                    setTestResult(null);
                  }}
                  className={cn(
                    "ff-focus flex items-center gap-3 rounded-xl border p-3.5 text-left transition-colors",
                    mode === "local" ? "border-accent/60 bg-accent/[0.06]" : "border-line bg-surface hover:border-line-strong"
                  )}
                >
                  <Server className={cn("h-4 w-4", mode === "local" ? "text-accent-ink" : "text-fg-muted")} />
                  <div>
                    <div className="text-[13px] font-semibold text-fg">Detect Local Server</div>
                    <div className="text-2xs text-fg-muted">Ollama :11434 · LM Studio :1234</div>
                  </div>
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setMode("byok");
                    setTestResult(null);
                  }}
                  className={cn(
                    "ff-focus flex items-center gap-3 rounded-xl border p-3.5 text-left transition-colors",
                    mode === "byok" ? "border-accent/60 bg-accent/[0.06]" : "border-line bg-surface hover:border-line-strong"
                  )}
                >
                  <KeyRound className={cn("h-4 w-4", mode === "byok" ? "text-accent-ink" : "text-fg-muted")} />
                  <div>
                    <div className="text-[13px] font-semibold text-fg">Paste API Key</div>
                    <div className="text-2xs text-fg-muted">Gemini, Anthropic, OpenAI, Custom</div>
                  </div>
                </button>
              </div>

              {mode === "local" ? (
                <div className="space-y-3 rounded-xl border border-line bg-sunken/50 p-4">
                  <div className="flex items-center justify-between">
                    <span className="text-xs font-medium text-fg">Local endpoints</span>
                    <Button size="sm" variant="secondary" onClick={scanLocal} disabled={scanning}>
                      {scanning ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <RefreshCw className="h-3.5 w-3.5" />}
                      {scanning ? "Scanning…" : "Scan ports"}
                    </Button>
                  </div>
                  {servers ? (
                    <div className="space-y-2">
                      {servers.map((srv) => (
                        <div key={srv.server} className="rounded-lg border border-line bg-surface p-3">
                          <div className="flex items-center justify-between">
                            <div className="flex items-center gap-2 text-xs font-medium text-fg">
                              <StatusDot tone={srv.running ? "success" : "neutral"} />
                              {srv.server === "ollama" ? "Ollama" : "LM Studio"}
                              <span className="font-mono text-2xs text-fg-subtle">:{srv.port}</span>
                            </div>
                            <Badge tone={srv.running ? "success" : "neutral"}>
                              {srv.running ? "Running" : "Not detected"}
                            </Badge>
                          </div>
                          {srv.models.length > 0 && (
                            <div className="mt-2.5 flex flex-wrap gap-1.5">
                              {srv.models.map((m) => (
                                <button
                                  key={m.id}
                                  type="button"
                                  disabled={!m.vision}
                                  onClick={() => setSelectedLocal(m.id)}
                                  className={cn(
                                    "ff-focus flex items-center gap-1.5 rounded-md border px-2 py-1 font-mono text-[11px] transition-colors disabled:opacity-40",
                                    selectedLocal === m.id
                                      ? "border-accent bg-accent/15 text-fg"
                                      : "border-line bg-fg/[0.02] text-fg-muted hover:text-fg"
                                  )}
                                >
                                  {m.id}
                                  <span className="text-[10px] text-fg-subtle">{m.sizeGb}GB</span>
                                  {!m.vision && <span className="text-[10px] text-warning">no vision</span>}
                                </button>
                              ))}
                            </div>
                          )}
                        </div>
                      ))}
                    </div>
                  ) : (
                    <p className="text-xs text-fg-subtle">Click “Scan ports” to auto-detect Ollama and LM Studio models.</p>
                  )}

                  <div className="flex items-center justify-between pt-1">
                    <Button size="sm" variant="primary" onClick={() => runTest("ollama")} disabled={testing}>
                      {testing ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <Play className="h-3 w-3" />}
                      Test connection
                    </Button>
                    {testResult && (
                      <Badge tone="success" mono>
                        <Check className="h-3 w-3" /> {testResult.latencyMs}ms · Vision + Tools
                      </Badge>
                    )}
                  </div>
                </div>
              ) : (
                <div className="space-y-3 rounded-xl border border-line bg-sunken/50 p-4">
                  <div className="grid grid-cols-3 gap-2.5">
                    <div>
                      <label className="ff-label mb-1 block">Provider</label>
                      <Select value={byokProvider} onChange={(e) => setByokProvider(e.target.value)}>
                        <option value="gemini">Google Gemini</option>
                        <option value="anthropic">Anthropic</option>
                        <option value="openai">OpenAI</option>
                        <option value="openrouter">OpenRouter</option>
                        <option value="custom">Custom OpenAI-compat</option>
                      </Select>
                    </div>
                    <div className="col-span-2">
                      <label className="ff-label mb-1 block">API Key</label>
                      <Input
                        type="password"
                        value={apiKey}
                        onChange={(e) => setApiKey(e.target.value)}
                        placeholder="Paste your key (never logged or synced)"
                        className="font-mono text-xs"
                      />
                    </div>
                  </div>
                  <div className="flex items-center justify-between pt-1">
                    <span className="flex items-center gap-1.5 text-2xs text-fg-muted">
                      <Lock className="h-3 w-3 text-success" />
                      Stored only in OS Keychain
                    </span>
                    <div className="flex items-center gap-2">
                      {testResult && (
                        <Badge tone="success" mono>
                          <Check className="h-3 w-3" /> {testResult.latencyMs}ms · Vision + Tools
                        </Badge>
                      )}
                      <Button size="sm" variant="primary" onClick={() => runTest(byokProvider)} disabled={testing}>
                        {testing ? <Loader2 className="h-3.5 w-3.5 animate-spin" /> : <Play className="h-3 w-3" />}
                        Test key
                      </Button>
                    </div>
                  </div>
                </div>
              )}
            </motion.div>
          )}

          {step === 3 && (
            <motion.div
              key="step-3"
              initial={{ opacity: 0, x: 10 }}
              animate={{ opacity: 1, x: 0 }}
              exit={{ opacity: 0, x: -10 }}
              transition={{ duration: 0.18 }}
              className="flex flex-col items-center justify-center py-6 text-center"
            >
              <span className="flex h-12 w-12 items-center justify-center rounded-2xl border border-accent/30 bg-accent/10 text-accent-ink">
                <Sparkles className="h-6 w-6" />
              </span>
              <h2 className="mt-4 text-lg font-semibold text-fg">
                {isLive ? "Freefall is ready" : "Try a zero-risk guided demo"}
              </h2>
              <p className="mt-1.5 max-w-md text-[13px] leading-relaxed text-fg-muted">
                {isLive
                  ? "Type a command or click Voice Mode from the Command Bar. Move your mouse or press Esc twice at any moment to stop immediately."
                  : "Watch the ghost cursor move, see live captions in the status pill, and test pausing or stopping mid-task before letting Freefall touch your real apps."}
              </p>
              <div className="mt-6 flex flex-wrap items-center justify-center gap-2.5">
                {isLive ? (
                  <Button
                    size="lg"
                    variant="accent"
                    onClick={() => {
                      void ipc("acknowledge_first_run").catch(() => {});
                      onComplete();
                    }}
                  >
                    <Play className="h-4 w-4 fill-current" />
                    Open Command Bar
                  </Button>
                ) : (
                  <>
                    <Button
                      size="lg"
                      variant="accent"
                      onClick={() => {
                        setSurface("overlay");
                        startDemo("files", "Rename report.pdf to Q4-report.pdf");
                      }}
                    >
                      <Play className="h-4 w-4 fill-current" />
                      Launch Safe Demo
                    </Button>
                    <Button
                      size="lg"
                      variant="secondary"
                      onClick={() => {
                        setSurface("overlay");
                        startDemo("photos", "Show me how to crop this photo");
                      }}
                    >
                      Try Guide Mode Demo
                    </Button>
                  </>
                )}
              </div>
            </motion.div>
          )}
        </AnimatePresence>
      </div>

      {/* Footer */}
      <div className="flex items-center justify-between border-t border-line bg-fg/[0.02] px-6 py-3.5">
        <Button variant="ghost" onClick={() => setStep(Math.max(0, step - 1))} disabled={step === 0}>
          <ArrowLeft className="h-3.5 w-3.5" />
          Back
        </Button>
        {step < STEPS.length - 1 ? (
          <Button variant="primary" onClick={() => setStep(step + 1)}>
            Continue
            <ArrowRight className="h-3.5 w-3.5" />
          </Button>
        ) : (
          <Button
            variant="primary"
            onClick={() => {
              void ipc("acknowledge_first_run").catch(() => {});
              onComplete();
            }}
          >
            Finish Setup
          </Button>
        )}
      </div>
    </div>
  );
}
