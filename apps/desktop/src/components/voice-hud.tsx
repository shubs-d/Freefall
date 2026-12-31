import { useEffect, useState } from "react";
import { AudioLines, Square } from "lucide-react";
import type { RuntimeSnapshot } from "../api";
import { ipc } from "../lib/ipc";

export function VoiceHud() {
  const [snap, setSnap] = useState<RuntimeSnapshot>();
  useEffect(() => {
    let closed = false;
    let timer: number;
    const refresh = async () => {
      try {
        const value = await ipc<RuntimeSnapshot>("get_runtime_snapshot");
        if (!closed) setSnap(value);
      } finally {
        if (!closed) timer = window.setTimeout(refresh, 350);
      }
    };
    void refresh();
    return () => { closed = true; clearTimeout(timer); };
  }, []);
  const [engine, awake, transcript] = snap?.voice_session ?? ["Local", false, ""];
  const working = snap?.status === "running";
  const outcome = awake && !working && snap?.last_outcome === snap?.caption ? snap?.outcome_kind : null;
  const status = snap?.voice_muted ? "Muted" : working ? "Working" :
    !awake ? "Say Hey Freefall" : snap?.voice_stage === "hearing" ? "Hearing you" :
    snap?.voice_stage === "processing" ? "Transcribing" : "Listening";
  const caption = snap?.caption ?? "";
  const result = outcome === "done" && caption.startsWith("/")
    ? "Saved · " + caption.split("/").pop()
    : caption;
  return (
    <section className="flex h-screen flex-col justify-center gap-2 border border-cyan-400/30 bg-[#091723] px-4 text-white">
      <div className="flex items-center gap-2 text-xs font-semibold text-cyan-300">
        <AudioLines size={16} />{status}
        <span className="ml-auto truncate text-[10px] text-slate-300">{engine} · {working ? snap?.route ?? "Routing…" : "On device"}</span>
        <button title="Stop Voice Mode" onClick={() => void ipc("stop_voice_mode")} className="rounded bg-red-400/20 p-1.5 text-red-300"><Square size={12}/></button>
      </div>
      <div className="truncate text-sm">{snap?.voice_partial || transcript || "Ready for your voice"}</div>
      <div className="flex items-center gap-2 text-xs" role="status" aria-live="polite">
        {outcome && (
          <span className={outcome === "failed" ? "text-amber-300" : "text-emerald-300"}>
            {outcome === "failed" ? "Try again" : "Done"}
          </span>
        )}
        <span className="line-clamp-2 text-slate-300" title={caption}>{result}</span>
      </div>
    </section>
  );
}
