//! `freefall voice`: real-time voice-controlled computer-use session (Requirements R2, R3, R5).
//!
//! Captures live microphone audio (`cpal`), runs VAD + Whisper STT (local `voxtype`/`whisper.cpp`
//! by default, or cloud Groq `whisper-large-v3-turbo`), stages candidate
//! intents on partial transcripts while you are still speaking, executes the full task on your
//! live desktop (Wayland or X11), and listens continuously during actuation so spoken corrections
//! ("no, click the other tab") steer the running task mid-flight!

use crate::run::{self, BackendArg, RunArgs};
use crate::{PresetArg, ProviderArg};
use clap::ValueEnum;
use freefall_core::{AppPaths, Config, EventBus, KeyStore, OsKeychain};
use freefall_providers::{EgressClient, EgressPolicy};
use freefall_types::ActuationGate;
use freefall_types::{EventKind, SessionId};
use freefall_voice::{
    ChainStt, CloudWhisperStt, LocalWhisperStt, ReconcileDecision, SpeculativeIntent, SttEngine,
    TtsNarrator, VadConfig, VoiceOutput, classify_partial_transcript, decode_wav_to_16k_mono,
    reconcile_with_final, start_live_voice,
};
use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::sync::Arc;
use url::Url;

#[derive(Debug, Clone, Copy, Default, ValueEnum)]
pub enum SttModeArg {
    /// Prefer local offline Whisper (`voxtype`/`whisper-cli`), falling back to Groq Whisper if available.
    #[default]
    Auto,
    /// Strict 100%-offline local Whisper only.
    Local,
    /// Groq `whisper-large-v3-turbo` via allowlisted `EgressClient` (~200 ms latency).
    Groq,
}

#[derive(Debug)]
pub struct VoiceCmdArgs {
    pub provider: ProviderArg,
    pub model: Option<String>,
    pub fallback_provider: Option<ProviderArg>,
    pub fallback_model: Option<String>,
    pub backend: BackendArg,
    pub display: Option<String>,
    pub stt: SttModeArg,
    pub ptt: bool,
    pub once: bool,
    pub guide: bool,
    pub tts: bool,
    pub preset: Option<PresetArg>,
    pub max_steps: u32,
    pub wav: Option<PathBuf>,
}

pub fn build_stt_engine(
    mode: SttModeArg,
    cfg: &Config,
) -> Result<Arc<dyn SttEngine>, Box<dyn std::error::Error + Send + Sync>> {
    let lang = cfg.voice.language.clone().or_else(|| Some("en".into()));
    let build_groq = || -> Result<Arc<dyn SttEngine>, Box<dyn std::error::Error + Send + Sync>> {
        let key = OsKeychain.get("groq")?;
        let groq_origin = Url::parse("https://api.groq.com")?.origin();
        let egress = EgressClient::new(EgressPolicy::new(vec![groq_origin], true))?;
        let cloud = CloudWhisperStt::groq(key, lang.clone(), egress)?;
        Ok(Arc::new(cloud))
    };

    // Prefer the installed English worker. Never send its failed requests to a cloud fallback.
    if !matches!(mode, SttModeArg::Groq)
        && cfg.voice.whisper_model_path.is_none()
        && lang.as_deref() == Some("en")
        && let Some(engine) = freefall_voice::ResidentWhisper::discover()
    {
        let primary: Arc<dyn SttEngine> = Arc::new(engine);
        if let Ok(fallback) = LocalWhisperStt::discover(None, Some("en")) {
            return Ok(Arc::new(ChainStt::new(primary, Arc::new(fallback))));
        }
        return Ok(primary);
    }

    match mode {
        SttModeArg::Local => {
            let local = LocalWhisperStt::discover(
                cfg.voice.whisper_model_path.as_deref(),
                lang.as_deref(),
            )?;
            Ok(Arc::new(local))
        }
        SttModeArg::Groq => build_groq(),
        SttModeArg::Auto => {
            let local_opt =
                LocalWhisperStt::discover(cfg.voice.whisper_model_path.as_deref(), lang.as_deref())
                    .ok()
                    .map(|l| Arc::new(l) as Arc<dyn SttEngine>);
            let groq_opt = build_groq().ok();
            match (local_opt, groq_opt) {
                (Some(local), Some(cloud)) => Ok(Arc::new(ChainStt::new(local, cloud))),
                (Some(local), None) => Ok(local),
                (None, Some(cloud)) => Ok(cloud),
                (None, None) => Err(
                    "neither local Whisper (`voxtype`/`whisper-cli`) nor `groq` keychain key is configured"
                        .into(),
                ),
            }
        }
    }
}

pub async fn exec(args: VoiceCmdArgs) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let paths = AppPaths::detect()?;
    let cfg = Config::load_or_default(&paths.config_file())?;
    let stt = build_stt_engine(args.stt, &cfg)?;

    // Optional WAV file mode (deterministic E2E verification of Whisper STT -> Agent pipeline).
    if let Some(ref wav_path) = args.wav {
        let raw_bytes = std::fs::read(wav_path)?;
        let pcm = decode_wav_to_16k_mono(&raw_bytes)?;
        let transcript = stt.transcribe(&pcm).await?;
        let _ = writeln!(
            io::stdout().lock(),
            "[voice/{}] transcript ({} samples): {:?}",
            stt.name(),
            pcm.len(),
            transcript
        );
        if transcript.trim().is_empty() {
            return Ok(());
        }
        run::exec(RunArgs {
            prompt: transcript,
            provider: Some(args.provider),
            model: args.model,
            fallback_provider: args.fallback_provider,
            fallback_model: args.fallback_model,
            base_url: None,
            api_key_account: None,
            backend: args.backend,
            display: args.display,
            dry_run: false,
            guide: args.guide,
            sandbox_xvfb: false,
            tts: args.tts,
            max_steps: args.max_steps,
            preset: args.preset.map(Into::into),
            auto_approve_sensitive: false,
            fixture: None,
            audit_dir: None,
            external_bus: None,
            external_gate: None,
            out_timings: None,
        })
        .await?;
        return Ok(());
    }

    let bus = Arc::new(EventBus::new());
    let listen_session = SessionId::new();
    let narrator = Arc::new(TtsNarrator::new(
        args.tts || cfg.voice.tts_enabled,
        cfg.voice.tts_binary.clone(),
    ));

    let initial_ptt = if args.ptt { Some(false) } else { None };
    let (voice_handle, mut voice_rx) = start_live_voice(
        Arc::clone(&stt),
        VadConfig::default(),
        true,
        initial_ptt,
        Arc::clone(&bus),
        listen_session,
        Some(Arc::clone(&narrator)),
    )?;

    {
        let mut out = io::stdout().lock();
        writeln!(
            out,
            "Freefall Live Voice Ready (STT={}, provider={:?}, mode={})",
            stt.name(),
            args.provider,
            if args.ptt {
                "Push-to-Talk [press Enter to start/stop speaking]"
            } else {
                "Hands-Free VAD [speak naturally; Double-Esc or Ctrl+C to stop]"
            }
        )?;
    }

    if args.ptt {
        let ptt_handle_flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag_clone = Arc::clone(&ptt_handle_flag);
        // Background stdin reader toggling push-to-talk on Enter key.
        let (toggle_tx, mut toggle_rx) = tokio::sync::mpsc::unbounded_channel::<bool>();
        std::thread::Builder::new()
            .name("ptt-stdin".into())
            .spawn(move || {
                let stdin = io::stdin();
                let mut line = String::new();
                while stdin.lock().read_line(&mut line).is_ok_and(|n| n > 0) {
                    let next = !flag_clone.load(std::sync::atomic::Ordering::Relaxed);
                    flag_clone.store(next, std::sync::atomic::Ordering::Relaxed);
                    let _ = toggle_tx.send(next);
                    line.clear();
                }
            })?;

        let mut speculated: Option<SpeculativeIntent> = None;
        loop {
            tokio::select! {
                Some(held) = toggle_rx.recv() => {
                    voice_handle.set_push_to_talk(Some(held));
                    let _ = writeln!(
                        io::stdout().lock(),
                        "{}",
                        if held { "[PTT] Recording... press Enter when done." } else { "[PTT] Transcribing..." }
                    );
                }
                maybe_ev = voice_rx.recv() => {
                    let Some(ev) = maybe_ev else { break; };
                    if handle_idle_voice_event(ev, &mut speculated, &args, &bus).await? && args.once {
                        break;
                    }
                }
                _ = tokio::signal::ctrl_c() => break,
            }
        }
        return Ok(());
    }

    // Hands-free continuous VAD loop with real-time mid-task voice steering!
    let mut speculated: Option<SpeculativeIntent> = None;
    let mut gate = Arc::new(ActuationGate::new());
    let mut active_task: Option<(
        SessionId,
        tokio::task::JoinHandle<Result<(), run::RunError>>,
    )> = None;

    loop {
        if active_task.as_ref().is_some_and(|(_, h)| h.is_finished())
            && let Some((_, h)) = active_task.take()
        {
            match h.await {
                Ok(Ok(())) => {}
                Ok(Err(err)) => {
                    let _ = writeln!(io::stderr().lock(), "[voice task error] {err}");
                }
                Err(join_err) => {
                    let _ = writeln!(io::stderr().lock(), "[voice task join error] {join_err}");
                }
            }
            if args.once {
                break;
            }
        }

        tokio::select! {
            maybe_ev = voice_rx.recv() => {
                let Some(ev) = maybe_ev else { break; };
                if let Some((running_session, _)) = active_task.as_ref() {
                    if let VoiceOutput::Final { text, .. } = ev {
                        let trimmed = text.trim();
                        if !trimmed.is_empty() {
                            match trimmed.trim_end_matches(['.', '!']).to_ascii_lowercase().as_str(){
                                "stop" | "cancel" => { gate.stop(); continue; }
                                "pause" => { gate.pause(); continue; }
                                "resume" => { gate.resume(); continue; }
                                _=>{}
                            }
                            let _ = writeln!(io::stdout().lock(), "[mid-task voice steering] {trimmed}");
                            bus.publish(
                                *running_session,
                                EventKind::UserInterrupt { text: trimmed.to_owned() },
                            );
                        }
                    }
                    continue;
                }

                match ev {
                    VoiceOutput::SpeechStarted(_) => {
                        speculated = None;
                        let _ = writeln!(io::stdout().lock(), "[listening...]");
                    }
                    VoiceOutput::Partial { text, .. } => {
                        let _ = writeln!(io::stdout().lock(), "  (partial) {text}");
                        if speculated.is_none()
                            && !args.guide
                            && let Some(intent) = classify_partial_transcript(&text)
                        {
                            apply_safe_speculation(&intent);
                            speculated = Some(intent);
                        }
                    }
                    VoiceOutput::Final { text, .. } => {
                        let trimmed = text.trim();
                        if trimmed.is_empty() {
                            continue;
                        }
                        if matches!(
                            trimmed.to_ascii_lowercase().as_str(),
                            "exit" | "quit freefall" | "stop listening"
                        ) {
                            let _ = writeln!(io::stdout().lock(), "[voice] Stopping voice listener.");
                            break;
                        }
                        if let Some(prev_spec) = speculated.take() {
                            match reconcile_with_final(&prev_spec, trimmed, (640.0, 360.0)) {
                                ReconcileDecision::Keep => {
                                    let _ = writeln!(
                                        io::stdout().lock(),
                                        "  [R3 speculation reconciled: kept {prev_spec:?}]"
                                    );
                                }
                                ReconcileDecision::Undo(_) => {
                                    let _ = writeln!(
                                        io::stdout().lock(),
                                        "  [R3 speculation reconciled: discarded {prev_spec:?}]"
                                    );
                                }
                            }
                        }

                        let _ = writeln!(io::stdout().lock(), "[command] {trimmed}");
                        let session_id = SessionId::new();
                        gate=Arc::new(ActuationGate::new());
                        let run_args = RunArgs {
                            prompt: trimmed.to_owned(),
                            provider: Some(args.provider),
                            model: args.model.clone(),
                            fallback_provider: args.fallback_provider,
                            fallback_model: args.fallback_model.clone(),
                            base_url: None,
                            api_key_account: None,
                            backend: args.backend,
                            display: args.display.clone(),
                            dry_run: false,
                            guide: args.guide,
                            sandbox_xvfb: false,
                            tts: args.tts,
                            max_steps: args.max_steps,
                            preset: args.preset.map(Into::into),
                            auto_approve_sensitive: false,
                            fixture: None,
                            audit_dir: None,
                            external_bus: Some((session_id, Arc::clone(&bus))),
                            external_gate: Some(gate.clone()),
                            out_timings: None,
                        };
                        active_task = Some((session_id, tokio::spawn(run::exec(run_args))));
                    }
                }
            }
            _ = tokio::time::sleep(std::time::Duration::from_millis(120)), if active_task.is_some() => {}
            _ = tokio::signal::ctrl_c() => {
                let _ = writeln!(io::stdout().lock(), "\n[voice] Shutting down.");
                break;
            }
        }
    }
    Ok(())
}

async fn handle_idle_voice_event(
    ev: VoiceOutput,
    speculated: &mut Option<SpeculativeIntent>,
    args: &VoiceCmdArgs,
    shared_bus: &Arc<EventBus>,
) -> Result<bool, Box<dyn std::error::Error + Send + Sync>> {
    match ev {
        VoiceOutput::SpeechStarted(_) => {
            *speculated = None;
            let _ = writeln!(io::stdout().lock(), "[listening...]");
            Ok(false)
        }
        VoiceOutput::Partial { text, .. } => {
            let _ = writeln!(io::stdout().lock(), "  (partial) {text}");
            if speculated.is_none()
                && !args.guide
                && let Some(intent) = classify_partial_transcript(&text)
            {
                apply_safe_speculation(&intent);
                *speculated = Some(intent);
            }
            Ok(false)
        }
        VoiceOutput::Final { text, .. } => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                return Ok(false);
            }
            if matches!(
                trimmed.to_ascii_lowercase().as_str(),
                "exit" | "quit freefall" | "stop listening"
            ) {
                let _ = writeln!(io::stdout().lock(), "[voice] Stopping voice listener.");
                return Ok(true);
            }

            if let Some(prev_spec) = speculated.take() {
                match reconcile_with_final(&prev_spec, trimmed, (640.0, 360.0)) {
                    ReconcileDecision::Keep => {
                        let _ = writeln!(
                            io::stdout().lock(),
                            "  [R3 speculation reconciled: kept {prev_spec:?}]"
                        );
                    }
                    ReconcileDecision::Undo(_) => {
                        let _ = writeln!(
                            io::stdout().lock(),
                            "  [R3 speculation reconciled: discarded {prev_spec:?}]"
                        );
                    }
                }
            }

            let _ = writeln!(io::stdout().lock(), "[command] {trimmed}");
            let res = run::exec(RunArgs {
                prompt: trimmed.to_owned(),
                provider: Some(args.provider),
                model: args.model.clone(),
                fallback_provider: args.fallback_provider,
                fallback_model: args.fallback_model.clone(),
                base_url: None,
                api_key_account: None,
                backend: args.backend,
                display: args.display.clone(),
                dry_run: false,
                guide: args.guide,
                sandbox_xvfb: false,
                tts: args.tts,
                max_steps: args.max_steps,
                preset: args.preset.map(Into::into),
                auto_approve_sensitive: false,
                fixture: None,
                audit_dir: None,
                external_bus: Some((SessionId::new(), Arc::clone(shared_bus))),
                external_gate: None,
                out_timings: None,
            })
            .await;

            if let Err(err) = res {
                let _ = writeln!(io::stderr().lock(), "[voice task error] {err}");
            }
            Ok(true)
        }
    }
}

fn apply_safe_speculation(intent: &SpeculativeIntent) {
    // A partial transcript may be negated or corrected. Stage only the intent.
    let _ = writeln!(io::stdout().lock(), "  [voice] staged {intent:?}");
}
