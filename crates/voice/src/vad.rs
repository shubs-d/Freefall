//! Hysteresis RMS Voice Activity Detector (VAD) + Push-to-Talk state machine.
//!
//! Processes 16 kHz mono PCM frames and emits:
//! - [`VadEvent::SpeechStart`] on voice onset (used for TTS barge-in)
//! - [`VadEvent::PartialWindow`] periodically during speech (for Requirement R3 speculation)
//! - [`VadEvent::SpeechEnd`] once trailing silence exceeds `end_silence_ms`

use crate::wav::TARGET_SAMPLE_RATE;
use freefall_types::UtteranceId;

#[derive(Debug, Clone, Copy)]
pub struct VadConfig {
    /// RMS threshold (`0.0..=1.0`) to trigger speech onset.
    pub start_rms: f32,
    /// Lower hysteresis RMS threshold to keep an active utterance open.
    pub continue_rms: f32,
    /// Minimum voiced duration required before emitting `SpeechEnd` (filters clicks/pops).
    pub min_speech_ms: u32,
    /// Trailing silence required to finalize an utterance.
    pub end_silence_ms: u32,
    /// Rolling interval for emitting `PartialWindow` snapshots during speech.
    pub partial_interval_ms: u32,
    /// Hard cap per utterance so continuous noise cannot buffer unboundedly.
    pub max_utterance_ms: u32,
}

impl Default for VadConfig {
    fn default() -> Self {
        Self {
            start_rms: 0.018,
            continue_rms: 0.011,
            min_speech_ms: 240,
            end_silence_ms: 420,
            partial_interval_ms: 1600,
            max_utterance_ms: 18_000,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VadEvent {
    SpeechStart { id: UtteranceId },
    PartialWindow { id: UtteranceId, pcm: Vec<i16> },
    SpeechEnd { id: UtteranceId, pcm: Vec<i16> },
}

#[derive(Debug)]
pub struct VadStateMachine {
    cfg: VadConfig,
    active_id: Option<UtteranceId>,
    buffer: Vec<i16>,
    voiced_samples: usize,
    trailing_silent_samples: usize,
    samples_since_partial: usize,
    ptt_forced: Option<bool>,
}

impl VadStateMachine {
    pub fn new(cfg: VadConfig) -> Self {
        Self {
            cfg,
            active_id: None,
            buffer: Vec::new(),
            voiced_samples: 0,
            trailing_silent_samples: 0,
            samples_since_partial: 0,
            ptt_forced: None,
        }
    }

    /// Override automatic VAD with explicit Push-to-Talk state (`Some(true)` = held,
    /// `Some(false)` = released, `None` = hands-free automatic VAD).
    pub fn set_push_to_talk(&mut self, state: Option<bool>) -> Option<VadEvent> {
        let prev = self.ptt_forced;
        if self.active_id.is_none() && state != prev {
            self.buffer.clear();
        }
        self.ptt_forced = state;
        if prev == Some(true) && state == Some(false) {
            return self.flush_active();
        }
        None
    }

    /// Feed 16 kHz mono PCM samples (recommended chunk: 20–40 ms = 320–640 samples).
    pub fn push_samples(&mut self, samples: &[i16]) -> Vec<VadEvent> {
        let mut out = Vec::new();
        if samples.is_empty() {
            return out;
        }

        // Process in 20 ms (320-sample) sub-frames for accurate timing.
        for chunk in samples.chunks(320) {
            let rms = frame_rms(chunk);
            let is_voiced = match self.ptt_forced {
                Some(held) => held,
                None => {
                    if self.active_id.is_some() {
                        rms >= self.cfg.continue_rms
                    } else {
                        rms >= self.cfg.start_rms
                    }
                }
            };

            if self.active_id.is_none() {
                if is_voiced {
                    let id = UtteranceId::new();
                    self.active_id = Some(id);
                    self.buffer.extend_from_slice(chunk);
                    self.voiced_samples = chunk.len();
                    self.trailing_silent_samples = 0;
                    self.samples_since_partial = chunk.len();
                    out.push(VadEvent::SpeechStart { id });
                } else if self.ptt_forced.is_none() {
                    // Keep quiet initial consonants without recording outside push-to-talk.
                    self.buffer.extend_from_slice(chunk);
                    let excess = self.buffer.len().saturating_sub(ms_to_samples(100));
                    self.buffer.drain(..excess);
                }
                continue;
            }

            let id = self.active_id.expect("checked active_id.is_some");
            self.buffer.extend_from_slice(chunk);
            self.samples_since_partial += chunk.len();

            if is_voiced {
                self.voiced_samples += chunk.len();
                self.trailing_silent_samples = 0;
            } else {
                self.trailing_silent_samples += chunk.len();
            }

            let partial_samples = ms_to_samples(self.cfg.partial_interval_ms);
            if is_voiced
                && self.samples_since_partial >= partial_samples
                && self.buffer.len() < ms_to_samples(self.cfg.max_utterance_ms)
            {
                self.samples_since_partial = 0;
                out.push(VadEvent::PartialWindow {
                    id,
                    pcm: self.buffer.clone(),
                });
            }

            let end_silence = ms_to_samples(self.cfg.end_silence_ms);
            let max_samples = ms_to_samples(self.cfg.max_utterance_ms);
            let should_finalize = (self.ptt_forced.is_none()
                && self.trailing_silent_samples >= end_silence)
                || self.buffer.len() >= max_samples;

            if should_finalize && let Some(ev) = self.flush_active() {
                out.push(ev);
            }
        }
        out
    }

    /// Force-finalize any in-progress utterance (e.g. on stream close or PTT release).
    pub fn flush_active(&mut self) -> Option<VadEvent> {
        let Some(id) = self.active_id.take() else {
            self.buffer.clear();
            return None;
        };
        let pcm = std::mem::take(&mut self.buffer);
        let voiced = self.voiced_samples;
        self.voiced_samples = 0;
        self.trailing_silent_samples = 0;
        self.samples_since_partial = 0;

        if voiced >= ms_to_samples(self.cfg.min_speech_ms) {
            Some(VadEvent::SpeechEnd { id, pcm })
        } else {
            None
        }
    }
}

fn ms_to_samples(ms: u32) -> usize {
    ((u64::from(ms) * u64::from(TARGET_SAMPLE_RATE)) / 1000) as usize
}

pub fn frame_rms(samples: &[i16]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f64 = samples
        .iter()
        .map(|&s| {
            let v = f64::from(s) / 32768.0;
            v * v
        })
        .sum();
    (sum_sq / samples.len() as f64).sqrt() as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn onset_preserves_only_recent_audio_in_hands_free_mode() {
        for mode in [None, Some(true)] {
            let mut vad = VadStateMachine::new(VadConfig::default());
            vad.push_samples(&[20; 3200]);
            vad.set_push_to_talk(mode);
            vad.push_samples(&[4000; 6400]);
            let Some(VadEvent::SpeechEnd { pcm, .. }) = vad.flush_active() else {
                panic!("missing speech");
            };
            let prefix = if mode.is_none() { 1600 } else { 0 };
            assert_eq!(pcm.len(), prefix + 6400);
            assert!(pcm[..prefix].iter().all(|s| *s == 20));
        }
    }

    #[test]
    fn vad_detects_speech_emits_partial_and_finalizes_after_silence() {
        let mut vad = VadStateMachine::new(VadConfig {
            start_rms: 0.02,
            continue_rms: 0.01,
            min_speech_ms: 200,
            end_silence_ms: 400,
            partial_interval_ms: 500,
            max_utterance_ms: 10_000,
        });

        // 200 ms silence -> no events
        let silence_200ms = vec![0i16; 3200];
        assert!(vad.push_samples(&silence_200ms).is_empty());

        // 700 ms speech (amplitude ~4000 -> RMS ~0.12) -> SpeechStart + PartialWindow
        let speech_700ms: Vec<i16> = (0..11_200)
            .map(|i| if i % 20 < 10 { 4000 } else { -4000 })
            .collect();
        let evs = vad.push_samples(&speech_700ms);
        assert!(
            evs.iter()
                .any(|e| matches!(e, VadEvent::SpeechStart { .. }))
        );
        assert!(
            evs.iter()
                .any(|e| matches!(e, VadEvent::PartialWindow { .. }))
        );

        // 500 ms trailing silence -> SpeechEnd
        let silence_500ms = vec![0i16; 8000];
        let end_evs = vad.push_samples(&silence_500ms);
        assert!(
            end_evs
                .iter()
                .any(|e| matches!(e, VadEvent::SpeechEnd { .. }))
        );
    }

    #[test]
    fn vad_drops_short_clicks_and_supports_push_to_talk() {
        let mut vad = VadStateMachine::new(VadConfig::default());
        // 40 ms click pop (< 240 ms min_speech_ms) followed by 1s silence -> ignored
        let pop = vec![8000i16; 640];
        let _ = vad.push_samples(&pop);
        let end = vad.push_samples(&vec![0i16; 16_000]);
        assert!(end.is_empty());

        // Push-to-talk held for 400 ms then released -> emits SpeechEnd immediately
        assert!(vad.set_push_to_talk(Some(true)).is_none());
        let ptt_audio = vec![1500i16; 6400];
        let _ = vad.push_samples(&ptt_audio);
        let released = vad.set_push_to_talk(Some(false));
        assert!(matches!(released, Some(VadEvent::SpeechEnd { .. })));
    }
}
