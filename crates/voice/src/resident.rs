//! Optional per-listener Whisper worker. A dropped or cancelled request kills
//! its worker so stale text can never be returned for the next command.
use crate::{SttEngine, VoiceError, extract_clean_transcript};
use std::{path::PathBuf, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, Command},
    sync::Mutex,
};

#[derive(Debug)]
pub struct ResidentWhisper {
    python: PathBuf,
    weights: PathBuf,
    cuda: bool,
    handsfree: bool,
    worker: Mutex<Option<Child>>,
}
impl ResidentWhisper {
    pub fn discover() -> Option<Self> {
        Self::discover_for_voice(false)
    }

    pub fn discover_for_voice(handsfree: bool) -> Option<Self> {
        let dir = freefall_core::AppPaths::detect().ok()?.data_dir;
        let native = dir.join("speech-cuda/native/_pywhispercpp.so").is_file();
        let cuda = std::env::var("FREEFALL_SPEECH_DEVICE").as_deref() != Ok("cpu")
            && std::path::Path::new("/dev/nvidiactl").exists()
            && native;
        let python = dir.join("speech-env/bin/python");
        let weights = dir.join("models/ggml-small.en-q5_1.bin");
        if !python.is_file() || !weights.is_file() {
            return None;
        }
        let mut engine = Self {
            python,
            weights,
            cuda,
            handsfree,
            worker: Mutex::new(None),
        };
        if tokio::runtime::Handle::try_current().is_ok() {
            let child = engine.start().ok()?;
            *engine.worker.get_mut() = Some(child);
        }
        Some(engine)
    }

    fn start(&self) -> std::io::Result<Child> {
        Command::new(&self.python)
            .args(["-I", "-u", "-c", include_str!("worker.py")])
            .arg(&self.weights)
            .arg(if self.cuda { "cuda" } else { "cpu" })
            .arg(if self.handsfree {
                "handsfree"
            } else {
                "general"
            })
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
    }

    async fn request(&self, pcm: &[i16]) -> std::io::Result<String> {
        let mut slot = self.worker.lock().await;
        let mut child = match slot.take() {
            Some(child) => child,
            None => self.start()?,
        };
        let bytes: Vec<u8> = pcm.iter().flat_map(|s| s.to_le_bytes()).collect();
        let input = child
            .stdin
            .as_mut()
            .ok_or_else(|| std::io::Error::other("missing speech input"))?;
        input.write_all(&(bytes.len() as u32).to_le_bytes()).await?;
        input.write_all(&bytes).await?;
        input.flush().await?;
        let output = child
            .stdout
            .as_mut()
            .ok_or_else(|| std::io::Error::other("missing speech output"))?;
        let mut line = String::new();
        BufReader::new(output).read_line(&mut line).await?;
        let text: String = serde_json::from_str(&line)?;
        *slot = Some(child);
        Ok(extract_clean_transcript(&text))
    }
}
impl SttEngine for ResidentWhisper {
    fn name(&self) -> &str {
        if self.cuda {
            "local-whisper(cuda-small.en-q5_1)"
        } else {
            "local-whisper(small.en-q5_1)"
        }
    }
    fn transcribe<'a>(
        &'a self,
        pcm: &'a [i16],
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<String, VoiceError>> + Send + 'a>>
    {
        Box::pin(async move {
            if pcm.is_empty() {
                return Ok(String::new());
            }
            if pcm.len() > 120 * 16000 {
                return Err(VoiceError::Stt("speech too long".into()));
            }
            tokio::time::timeout(Duration::from_secs(20), self.request(pcm))
                .await
                .map_err(|_| VoiceError::Stt("local worker timed out".into()))?
                .map_err(|e| VoiceError::Stt(format!("local worker: {e}")))
        })
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "needs installed CUDA module, NVIDIA GPU and FREEFALL_TEST_WAV"]
    async fn cuda_transcribes_locally() -> Result<(), Box<dyn std::error::Error>> {
        let engine = ResidentWhisper::discover().ok_or("worker not installed")?;
        assert!(engine.cuda);
        let audio = std::fs::read(std::env::var("FREEFALL_TEST_WAV")?)?;
        let pcm = crate::decode_wav_to_16k_mono(&audio)?;
        let transcript = engine.transcribe(&pcm).await?;
        assert!(!transcript.is_empty());
        if let Ok(expected) = std::env::var("FREEFALL_TEST_TEXT") {
            assert_eq!(
                transcript.to_lowercase().trim_end_matches('.'),
                expected.to_lowercase()
            );
        }
        let pid = engine
            .worker
            .lock()
            .await
            .as_ref()
            .and_then(Child::id)
            .ok_or("missing worker")?;
        let output = std::process::Command::new("nvidia-smi")
            .args([
                "--query-compute-apps=pid,used_memory",
                "--format=csv,noheader,nounits",
            ])
            .output()?;
        assert!(output.status.success());
        assert!(String::from_utf8(output.stdout)?.lines().any(|line| {
            line.split_once(',').is_some_and(|(id, memory)| {
                id.trim().parse::<u32>() == Ok(pid)
                    && memory.trim().parse::<u64>().is_ok_and(|mb| mb > 0)
            })
        }));
        Ok(())
    }
}
