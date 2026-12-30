//! Live cross-platform microphone capture (`cpal`) wired into [`VadStateMachine`] and [`SttEngine`].

use crate::VoiceError;
use crate::stt::SttEngine;
use crate::tts::TtsNarrator;
use crate::vad::{VadConfig, VadEvent, VadStateMachine};
use crate::wav::resample_to_16k_mono;
use cpal::Sample;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use freefall_core::EventBus;
use freefall_types::{EventKind, SessionId, UtteranceId};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::sync::mpsc;

#[derive(Debug, Clone)]
pub struct MicDeviceSummary {
    pub name: String,
    pub sample_rate: u32,
    pub channels: u16,
}

/// Inspect the default OS audio input device without holding the stream open.
pub fn probe_default_input_device() -> Result<MicDeviceSummary, VoiceError> {
    let host = cpal::default_host();
    let device = host
        .default_input_device()
        .ok_or_else(|| VoiceError::Audio("no default microphone input device found".into()))?;
    let name = device
        .description()
        .map(|d| d.name().to_owned())
        .unwrap_or_else(|_| "Default Microphone".to_owned());
    let cfg = device
        .default_input_config()
        .map_err(|e| VoiceError::Audio(format!("default input config: {e}")))?;
    Ok(MicDeviceSummary {
        name,
        sample_rate: cfg.sample_rate(),
        channels: cfg.channels(),
    })
}

#[derive(Debug, Clone)]
pub enum VoiceOutput {
    SpeechStarted(UtteranceId),
    Partial {
        id: UtteranceId,
        text: String,
    },
    /// Empty text resets the UI after unrecognized speech and must never launch a task.
    Final {
        id: UtteranceId,
        text: String,
    },
}

/// Handle to a running background microphone + VAD + STT listener.
pub struct LiveVoiceHandle {
    stop: Arc<AtomicBool>,
    ptt_state: Arc<std::sync::Mutex<Option<bool>>>,
}

impl std::fmt::Debug for LiveVoiceHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LiveVoiceHandle")
            .field("stopped", &self.stop.load(Ordering::Relaxed))
            .finish()
    }
}

impl LiveVoiceHandle {
    /// Set Push-to-Talk state (`Some(true)` = held, `Some(false)` = released, `None` = hands-free VAD).
    pub fn set_push_to_talk(&self, held: Option<bool>) {
        if let Ok(mut guard) = self.ptt_state.lock() {
            *guard = held;
        }
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Drop for LiveVoiceHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Spawn a live microphone + VAD + STT pipeline emitting [`VoiceOutput`] items and
/// publishing `TranscriptPartial` / `TranscriptFinal` onto `bus`.
pub fn start_live_voice(
    stt: Arc<dyn SttEngine>,
    vad_cfg: VadConfig,
    emit_partials: bool,
    initial_ptt: Option<bool>,
    bus: Arc<EventBus>,
    session: SessionId,
    tts: Option<Arc<TtsNarrator>>,
) -> Result<(LiveVoiceHandle, mpsc::Receiver<VoiceOutput>), VoiceError> {
    let stop = Arc::new(AtomicBool::new(false));
    let ptt_state = Arc::new(std::sync::Mutex::new(initial_ptt));
    let (pcm_tx, mut pcm_rx) = mpsc::channel::<Vec<i16>>(128);
    let (out_tx, out_rx) = mpsc::channel::<VoiceOutput>(32);

    // `cpal::Stream` is `!Send` on some platforms, so own it on a dedicated audio thread.
    let stop_audio = Arc::clone(&stop);
    let (init_tx, init_rx) = std::sync::mpsc::sync_channel::<Result<(), VoiceError>>(1);

    std::thread::Builder::new()
        .name("freefall-mic".into())
        .spawn(move || {
            let setup = (|| -> Result<cpal::Stream, VoiceError> {
                let host = cpal::default_host();
                let device = host.default_input_device().ok_or_else(|| {
                    VoiceError::Audio("no default microphone input device found".into())
                })?;
                let supported = device
                    .default_input_config()
                    .map_err(|e| VoiceError::Audio(format!("mic input config: {e}")))?;
                let sample_format = supported.sample_format();
                let config: cpal::StreamConfig = supported.into();
                let channels = config.channels;
                let rate = config.sample_rate;

                let err_fn = |err| {
                    tracing::warn!(error = %err, "cpal input stream warning");
                };

                let stream = match sample_format {
                    cpal::SampleFormat::F32 => device.build_input_stream(
                        config,
                        move |data: &[f32], _| {
                            let pcm = resample_to_16k_mono(data, channels, rate);
                            if !pcm.is_empty() {
                                let _ = pcm_tx.try_send(pcm);
                            }
                        },
                        err_fn,
                        None,
                    ),
                    cpal::SampleFormat::I16 => device.build_input_stream(
                        config,
                        move |data: &[i16], _| {
                            let floats: Vec<f32> =
                                data.iter().map(|&s| f32::from(s) / 32768.0).collect();
                            let pcm = resample_to_16k_mono(&floats, channels, rate);
                            if !pcm.is_empty() {
                                let _ = pcm_tx.try_send(pcm);
                            }
                        },
                        err_fn,
                        None,
                    ),
                    cpal::SampleFormat::U16 => device.build_input_stream(
                        config,
                        move |data: &[u16], _| {
                            let floats: Vec<f32> = data.iter().map(|&s| s.to_sample()).collect();
                            let pcm = resample_to_16k_mono(&floats, channels, rate);
                            if !pcm.is_empty() {
                                let _ = pcm_tx.try_send(pcm);
                            }
                        },
                        err_fn,
                        None,
                    ),
                    other => {
                        return Err(VoiceError::Audio(format!(
                            "unsupported mic sample format {other:?}"
                        )));
                    }
                }
                .map_err(|e| VoiceError::Audio(format!("build mic stream: {e}")))?;

                stream
                    .play()
                    .map_err(|e| VoiceError::Audio(format!("start mic stream: {e}")))?;
                Ok(stream)
            })();

            match setup {
                Ok(_stream) => {
                    let _ = init_tx.send(Ok(()));
                    while !stop_audio.load(Ordering::Relaxed) {
                        std::thread::sleep(Duration::from_millis(25));
                    }
                }
                Err(e) => {
                    let _ = init_tx.send(Err(e));
                }
            }
        })
        .map_err(|e| VoiceError::Audio(format!("spawn mic thread: {e}")))?;

    init_rx
        .recv()
        .map_err(|_| VoiceError::Audio("mic init channel closed".into()))??;

    let stop_worker = Arc::clone(&stop);
    let ptt_worker = Arc::clone(&ptt_state);

    tokio::spawn(async move {
        let mut vad = VadStateMachine::new(vad_cfg);
        let mut last_ptt = initial_ptt;
        let _ = vad.set_push_to_talk(initial_ptt);

        loop {
            if stop_worker.load(Ordering::Relaxed) {
                break;
            }
            let cur_ptt = ptt_worker.lock().ok().and_then(|g| *g);
            if cur_ptt != last_ptt {
                last_ptt = cur_ptt;
                if let Some(ev) = vad.set_push_to_talk(cur_ptt) {
                    process_vad_event(ev, &stt, emit_partials, &bus, session, &tts, &out_tx).await;
                }
            }

            match tokio::time::timeout(Duration::from_millis(40), pcm_rx.recv()).await {
                Ok(Some(pcm)) => {
                    for ev in vad.push_samples(&pcm) {
                        process_vad_event(ev, &stt, emit_partials, &bus, session, &tts, &out_tx)
                            .await;
                    }
                }
                Ok(None) => break,
                Err(_) => continue,
            }
        }
    });

    Ok((LiveVoiceHandle { stop, ptt_state }, out_rx))
}

async fn process_vad_event(
    ev: VadEvent,
    stt: &Arc<dyn SttEngine>,
    emit_partials: bool,
    bus: &Arc<EventBus>,
    session: SessionId,
    tts: &Option<Arc<TtsNarrator>>,
    out_tx: &mpsc::Sender<VoiceOutput>,
) {
    match ev {
        VadEvent::SpeechStart { id } => {
            if let Some(narrator) = tts {
                narrator.barge_in_stop();
            }
            let _ = out_tx.send(VoiceOutput::SpeechStarted(id)).await;
        }
        VadEvent::PartialWindow { id, pcm } => {
            if !emit_partials {
                return;
            }
            if let Ok(text) = stt.transcribe(&pcm).await
                && !text.is_empty()
            {
                bus.publish(
                    session,
                    EventKind::TranscriptPartial {
                        utterance: id,
                        text: text.clone(),
                    },
                );
                let _ = out_tx.send(VoiceOutput::Partial { id, text }).await;
            }
        }
        VadEvent::SpeechEnd { id, pcm } => {
            let text = stt.transcribe(&pcm).await.unwrap_or_else(|err| {
                tracing::warn!(error = %err, "utterance STT failed");
                String::new()
            });
            if !text.is_empty() {
                bus.publish(
                    session,
                    EventKind::TranscriptFinal {
                        utterance: id,
                        text: text.clone(),
                    },
                );
            }
            let _ = out_tx.send(VoiceOutput::Final { id, text }).await;
        }
    }
}
