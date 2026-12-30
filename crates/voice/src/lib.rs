//! Cross-platform microphone capture, hysteresis VAD, local/cloud Whisper STT,
//! speculative partial-transcript prefetch (Requirement R3), and barge-in TTS.

pub mod mic;
mod resident;
pub mod speculate;
pub use resident::ResidentWhisper;
pub mod stt;
pub mod tts;
pub mod vad;
pub mod wav;

#[derive(Debug, thiserror::Error)]
pub enum VoiceError {
    #[error("audio error: {0}")]
    Audio(String),
    #[error("speech-to-text error: {0}")]
    Stt(String),
}

pub use mic::{
    LiveVoiceHandle, MicDeviceSummary, VoiceOutput, probe_default_input_device, start_live_voice,
};
pub use speculate::{
    ReconcileDecision, SpeculativeIntent, classify_partial_transcript, reconcile_with_final,
};
pub use stt::{
    ChainStt, CloudWhisperStt, LocalWhisperDriver, LocalWhisperStt, MockStt, SttEngine,
    discover_ggml_model, extract_clean_transcript,
};
pub use tts::TtsNarrator;
pub use vad::{VadConfig, VadEvent, VadStateMachine, frame_rms};
pub use wav::{
    TARGET_SAMPLE_RATE, decode_wav_to_16k_mono, encode_wav_16k_mono, resample_to_16k_mono,
};
