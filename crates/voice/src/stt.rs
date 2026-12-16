//! Speech-to-Text backends:
//! - [`LocalWhisperStt`]: offline local Whisper (`voxtype` or `whisper-cli` / `whisper-cpp`)
//!   auto-discovering `ggml-*.bin` checkpoints on disk.
//! - [`CloudWhisperStt`]: OpenAI-compatible `/audio/transcriptions` over [`EgressClient`]
//!   (supports Groq `whisper-large-v3-turbo`, OpenAI `whisper-1`, or local Speaches/faster-whisper).
//! - [`ChainStt`]: tries primary STT and falls back cleanly on error.
//! - [`MockStt`]: deterministic queue for unit/integration tests.

use crate::VoiceError;
use crate::wav::encode_wav_16k_mono;
use freefall_core::{Secret, redact_secrets};
use freefall_providers::EgressClient;
use serde::Deserialize;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use url::Url;

pub trait SttEngine: Send + Sync + std::fmt::Debug {
    fn name(&self) -> &str;
    fn transcribe<'a>(
        &'a self,
        pcm_16k: &'a [i16],
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<String, VoiceError>> + Send + 'a>>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocalWhisperDriver {
    /// `voxtype` pre-built Whisper binary (common on Arch/Omarchy Linux).
    Voxtype { binary: PathBuf, model_tag: String },
    /// Standard `whisper.cpp` CLI (`whisper-cli` or `whisper-cpp`).
    WhisperCpp {
        binary: PathBuf,
        model_file: PathBuf,
    },
}

#[derive(Debug, Clone)]
pub struct LocalWhisperStt {
    driver: LocalWhisperDriver,
    language: String,
    threads: usize,
}

impl LocalWhisperStt {
    /// Auto-discover an installed local Whisper binary and `ggml` model file.
    pub fn discover(
        configured_model_path: Option<&Path>,
        language: Option<&str>,
    ) -> Result<Self, VoiceError> {
        let lang = language.unwrap_or("en").to_owned();
        let threads = std::thread::available_parallelism()
            .map(|n| n.get().clamp(2, 12))
            .unwrap_or(4);

        let model_file = configured_model_path
            .filter(|p| p.is_file())
            .map(Path::to_path_buf)
            .or_else(discover_ggml_model);

        // 1. Standard `whisper-cli` / `whisper-cpp` if installed + ggml file present.
        if let Some(ref mf) = model_file {
            for bin_name in ["whisper-cli", "whisper-cpp"] {
                if let Some(bin) = find_in_path(bin_name) {
                    return Ok(Self {
                        driver: LocalWhisperDriver::WhisperCpp {
                            binary: bin,
                            model_file: mf.clone(),
                        },
                        language: lang,
                        threads,
                    });
                }
            }
        }

        // 2. `voxtype` (installed on this host with `/home/shubs/.local/share/voxtype/models/ggml-base.en.bin`).
        let voxtype_bin = Path::new("/usr/lib/voxtype/voxtype-avx2")
            .is_file()
            .then(|| PathBuf::from("/usr/lib/voxtype/voxtype-avx2"))
            .or_else(|| find_in_path("voxtype"));

        if let Some(bin) = voxtype_bin {
            let tag = infer_voxtype_model_tag(model_file.as_deref());
            return Ok(Self {
                driver: LocalWhisperDriver::Voxtype {
                    binary: bin,
                    model_tag: tag,
                },
                language: lang,
                threads,
            });
        }

        Err(VoiceError::Stt(
            "no local Whisper CLI (`whisper-cli`, `whisper-cpp`, or `voxtype`) found; configure `--stt groq` or install whisper.cpp".into(),
        ))
    }

    pub fn driver(&self) -> &LocalWhisperDriver {
        &self.driver
    }
}

impl SttEngine for LocalWhisperStt {
    fn name(&self) -> &str {
        match self.driver {
            LocalWhisperDriver::Voxtype { .. } => "local-whisper(voxtype)",
            LocalWhisperDriver::WhisperCpp { .. } => "local-whisper(whisper.cpp)",
        }
    }

    fn transcribe<'a>(
        &'a self,
        pcm_16k: &'a [i16],
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<String, VoiceError>> + Send + 'a>>
    {
        Box::pin(async move {
            if pcm_16k.is_empty() {
                return Ok(String::new());
            }
            let wav = encode_wav_16k_mono(pcm_16k);
            let driver = self.driver.clone();
            let lang = self.language.clone();
            let threads = self.threads;

            let raw_text = tokio::task::spawn_blocking(move || -> Result<String, VoiceError> {
                let tmp = tempfile::Builder::new()
                    .prefix("freefall-utt-")
                    .suffix(".wav")
                    .tempfile()
                    .map_err(|e| VoiceError::Stt(format!("temp wav: {e}")))?;
                std::fs::write(tmp.path(), &wav)
                    .map_err(|e| VoiceError::Stt(format!("write temp wav: {e}")))?;

                let output = match driver {
                    LocalWhisperDriver::Voxtype { binary, model_tag } => {
                        std::process::Command::new(binary)
                            .args([
                                "--model",
                                &model_tag,
                                "--language",
                                &lang,
                                "--threads",
                                &threads.to_string(),
                                "-q",
                                "transcribe",
                                "--engine",
                                "whisper",
                            ])
                            .arg(tmp.path())
                            .output()
                            .map_err(|e| VoiceError::Stt(format!("voxtype exec: {e}")))?
                    }
                    LocalWhisperDriver::WhisperCpp { binary, model_file } => {
                        std::process::Command::new(binary)
                            .arg("-m")
                            .arg(model_file)
                            .args(["-l", &lang, "-t", &threads.to_string(), "-np", "-nt", "-f"])
                            .arg(tmp.path())
                            .output()
                            .map_err(|e| VoiceError::Stt(format!("whisper-cli exec: {e}")))?
                    }
                };

                if !output.status.success() {
                    return Err(VoiceError::Stt(format!(
                        "local whisper exited {}: {}",
                        output.status,
                        String::from_utf8_lossy(&output.stderr).trim()
                    )));
                }
                Ok(extract_clean_transcript(&String::from_utf8_lossy(
                    &output.stdout,
                )))
            })
            .await
            .map_err(|e| VoiceError::Stt(format!("stt join: {e}")))??;

            Ok(raw_text)
        })
    }
}

/// OpenAI-compatible `/audio/transcriptions` client routed strictly through [`EgressClient`].
#[derive(Debug, Clone)]
pub struct CloudWhisperStt {
    endpoint: Url,
    model: String,
    language: Option<String>,
    api_key: Option<Secret>,
    egress: EgressClient,
}

#[derive(Debug, Deserialize)]
struct TranscriptionResponse {
    text: String,
}

impl CloudWhisperStt {
    pub fn new(
        base_url: &Url,
        model: impl Into<String>,
        language: Option<String>,
        api_key: Option<Secret>,
        egress: EgressClient,
    ) -> Result<Self, VoiceError> {
        let base_str = base_url.as_str().trim_end_matches('/');
        let endpoint = Url::parse(&format!("{base_str}/audio/transcriptions"))
            .map_err(|e| VoiceError::Stt(format!("bad transcription URL: {e}")))?;
        Ok(Self {
            endpoint,
            model: model.into(),
            language,
            api_key,
            egress,
        })
    }

    pub fn groq(
        api_key: Secret,
        language: Option<String>,
        egress: EgressClient,
    ) -> Result<Self, VoiceError> {
        let base = Url::parse("https://api.groq.com/openai/v1").expect("static Groq URL is valid");
        Self::new(
            &base,
            "whisper-large-v3-turbo",
            language,
            Some(api_key),
            egress,
        )
    }
}

impl SttEngine for CloudWhisperStt {
    fn name(&self) -> &str {
        "cloud-whisper"
    }

    fn transcribe<'a>(
        &'a self,
        pcm_16k: &'a [i16],
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<String, VoiceError>> + Send + 'a>>
    {
        Box::pin(async move {
            if pcm_16k.is_empty() {
                return Ok(String::new());
            }
            let wav = encode_wav_16k_mono(pcm_16k);
            let boundary = "----FreefallWhisperBoundary9a7c3e1b";
            let body = build_multipart_wav(boundary, &wav, &self.model, self.language.as_deref());

            let mut req = self
                .egress
                .post(&self.endpoint)
                .map_err(|e| VoiceError::Stt(e.to_string()))?
                .header(
                    "Content-Type",
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .body(body);

            if let Some(ref key) = self.api_key {
                req = req.bearer_auth(key.expose());
            }

            let resp = req.send().await.map_err(|e| {
                let msg = e.to_string();
                let redacted = match &self.api_key {
                    Some(k) => redact_secrets(&msg, &[k]),
                    None => msg,
                };
                VoiceError::Stt(format!("HTTP error: {redacted}"))
            })?;

            let status = resp.status();
            let resp_bytes = resp
                .bytes()
                .await
                .map_err(|e| VoiceError::Stt(format!("read response: {e}")))?;
            if !status.is_success() {
                let raw = String::from_utf8_lossy(&resp_bytes);
                let redacted = match &self.api_key {
                    Some(k) => redact_secrets(&raw, &[k]),
                    None => raw.into_owned(),
                };
                return Err(VoiceError::Stt(format!("HTTP {status}: {redacted}")));
            }

            let parsed: TranscriptionResponse = serde_json::from_slice(&resp_bytes)
                .map_err(|e| VoiceError::Stt(format!("parse transcription JSON: {e}")))?;
            Ok(extract_clean_transcript(&parsed.text))
        })
    }
}

/// Primary + fallback STT wrapper.
#[derive(Debug)]
pub struct ChainStt {
    primary: Arc<dyn SttEngine>,
    fallback: Arc<dyn SttEngine>,
    label: String,
}

impl ChainStt {
    pub fn new(primary: Arc<dyn SttEngine>, fallback: Arc<dyn SttEngine>) -> Self {
        let label = format!("{}+{}", primary.name(), fallback.name());
        Self {
            primary,
            fallback,
            label,
        }
    }
}

impl SttEngine for ChainStt {
    fn name(&self) -> &str {
        &self.label
    }

    fn transcribe<'a>(
        &'a self,
        pcm_16k: &'a [i16],
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<String, VoiceError>> + Send + 'a>>
    {
        Box::pin(async move {
            match self.primary.transcribe(pcm_16k).await {
                Ok(t) => Ok(t),
                Err(err) => {
                    tracing::warn!(error = %err, "primary STT failed; falling back");
                    self.fallback.transcribe(pcm_16k).await
                }
            }
        })
    }
}

/// Deterministic mock STT for automated tests.
#[derive(Debug, Default)]
pub struct MockStt {
    queue: Mutex<VecDeque<String>>,
}

impl MockStt {
    pub fn from_transcripts(items: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self {
            queue: Mutex::new(items.into_iter().map(Into::into).collect()),
        }
    }
}

impl SttEngine for MockStt {
    fn name(&self) -> &str {
        "mock-stt"
    }

    fn transcribe<'a>(
        &'a self,
        _pcm_16k: &'a [i16],
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<String, VoiceError>> + Send + 'a>>
    {
        Box::pin(async move {
            let next = self
                .queue
                .lock()
                .map_err(|_| VoiceError::Stt("mock lock poisoned".into()))?
                .pop_front()
                .unwrap_or_default();
            Ok(next)
        })
    }
}

fn build_multipart_wav(
    boundary: &str,
    wav_bytes: &[u8],
    model: &str,
    language: Option<&str>,
) -> Vec<u8> {
    let mut buf = Vec::with_capacity(wav_bytes.len() + 512);
    buf.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"utterance.wav\"\r\nContent-Type: audio/wav\r\n\r\n"
        )
        .as_bytes(),
    );
    buf.extend_from_slice(wav_bytes);
    buf.extend_from_slice(b"\r\n");

    buf.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"model\"\r\n\r\n{model}\r\n"
        )
        .as_bytes(),
    );
    if let Some(lang) = language {
        buf.extend_from_slice(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"language\"\r\n\r\n{lang}\r\n"
            )
            .as_bytes(),
        );
    }
    buf.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"response_format\"\r\n\r\njson\r\n--{boundary}--\r\n"
        )
        .as_bytes(),
    );
    buf
}

/// Filter diagnostic lines (`Loading audio file:...`) and Whisper non-speech artifacts.
pub fn extract_clean_transcript(raw: &str) -> String {
    let mut kept = Vec::new();
    for line in raw.lines() {
        let t = line.trim();
        if t.is_empty()
            || t.starts_with("Loading audio file:")
            || t.starts_with("Audio format:")
            || t.starts_with("Processing ")
        {
            continue;
        }
        // Strip bracketed/parenthesized non-speech markers like `[BLANK_AUDIO]`, `(silence)`.
        if (t.starts_with('[') && t.ends_with(']')) || (t.starts_with('(') && t.ends_with(')')) {
            continue;
        }
        let lower = t.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "thank you." | "thanks for watching!" | "you" | "."
        ) {
            continue;
        }
        kept.push(t);
    }
    kept.join(" ").trim().to_owned()
}

pub fn discover_ggml_model() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    let candidates = [
        home.join(".local/share/voxtype/models/ggml-base.en.bin"),
        home.join(".local/share/voxtype/models/ggml-small.en.bin"),
        home.join(".local/share/voxtype/models/ggml-base.bin"),
        home.join(".local/share/freefall/models/ggml-base.en.bin"),
        home.join(".local/share/voxtype/models/whisper-small-marathi/ggml-model.bin"),
    ];
    candidates.into_iter().find(|p| p.is_file())
}

fn infer_voxtype_model_tag(model_file: Option<&Path>) -> String {
    if let Some(p) = model_file
        && let Some(stem) = p.file_stem().and_then(|s| s.to_str())
        && let Some(stripped) = stem.strip_prefix("ggml-")
        && stripped != "model"
    {
        return stripped.to_owned();
    }
    // Prefer `base.en` if installed on disk for fast low-latency command recognition.
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from)
        && home
            .join(".local/share/voxtype/models/ggml-base.en.bin")
            .is_file()
    {
        return "base.en".to_owned();
    }
    "base.en".to_owned()
}

fn find_in_path(bin: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(bin);
        if candidate.is_file() {
            return Some(candidate);
        }
        #[cfg(target_os = "windows")]
        {
            let exe = dir.join(format!("{bin}.exe"));
            if exe.is_file() {
                return Some(exe);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use freefall_providers::EgressPolicy;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn cleans_voxtype_headers_and_blank_audio_hallucinations() {
        let raw = "Loading audio file: \"/tmp/a.wav\"\nAudio format: 16000 Hz\nProcessing 16000 samples...\n\n[BLANK_AUDIO]\nOpen Firefox and search Rust\n";
        assert_eq!(
            extract_clean_transcript(raw),
            "Open Firefox and search Rust"
        );
        assert_eq!(extract_clean_transcript("[BLANK_AUDIO]"), "");
    }

    #[tokio::test]
    async fn cloud_whisper_posts_multipart_wav_through_egress_client() {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");

        let server = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.expect("accept");
            let mut buf = vec![0u8; 8192];
            let n = sock.read(&mut buf).await.expect("read");
            let req = String::from_utf8_lossy(&buf[..n]);
            assert!(req.starts_with("POST /v1/audio/transcriptions "));
            assert!(req.contains("multipart/form-data; boundary="));
            assert!(req.contains("whisper-large-v3-turbo"));
            let body = "{\"text\":\"open calculator\"}";
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            sock.write_all(resp.as_bytes()).await.expect("write");
        });

        let egress = EgressClient::new(EgressPolicy::new(vec![], true)).expect("egress");
        let base = Url::parse(&format!("http://{addr}/v1")).expect("url");
        let stt = CloudWhisperStt::new(
            &base,
            "whisper-large-v3-turbo",
            Some("en".into()),
            Some(Secret::new("test-key")),
            egress,
        )
        .expect("stt");

        let text = stt.transcribe(&[100i16; 3200]).await.expect("transcribe");
        assert_eq!(text, "open calculator");
        server.await.expect("server");
    }
}
