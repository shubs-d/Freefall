//! Offline transcription only. No microphone, provider, or action dispatch.
use freefall_voice::{LocalWhisperStt, ResidentWhisper, SttEngine, decode_wav_to_16k_mono};
use std::io::Write;
use std::time::Instant;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let clips = std::env::args_os()
        .skip(1)
        .map(|path| {
            let bytes = std::fs::read(path)?;
            Ok(decode_wav_to_16k_mono(&bytes)?)
        })
        .collect::<Result<Vec<_>, Box<dyn std::error::Error>>>()?;
    if clips.is_empty() {
        return Err("pass one or more WAV files".into());
    }
    let baseline = LocalWhisperStt::discover(None, Some("en"))?;
    measure(&baseline, &clips).await?;
    let resident = ResidentWhisper::discover().ok_or("resident model not installed")?;
    measure(&resident, &clips).await?;
    measure(&resident, &clips).await?;
    Ok(())
}
async fn measure(
    engine: &dyn SttEngine,
    clips: &[Vec<i16>],
) -> Result<(), freefall_voice::VoiceError> {
    let _ = writeln!(std::io::stdout(), "{}", engine.name());
    for clip in clips {
        let start = Instant::now();
        let text = engine.transcribe(clip).await?;
        let _ = writeln!(
            std::io::stdout(),
            "{} ms  {}",
            start.elapsed().as_millis(),
            text
        );
    }
    Ok(())
}
