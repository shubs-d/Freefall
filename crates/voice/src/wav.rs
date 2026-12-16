//! Pure-Rust 16 kHz mono PCM16 WAV codec and linear resampler.

use crate::VoiceError;

pub const TARGET_SAMPLE_RATE: u32 = 16_000;

/// Encode 16 kHz mono signed 16-bit PCM samples into a standard 44-byte RIFF WAV buffer.
pub fn encode_wav_16k_mono(pcm: &[i16]) -> Vec<u8> {
    let data_bytes = (pcm.len() * 2) as u32;
    let riff_size = 36u32.saturating_add(data_bytes);
    let byte_rate = TARGET_SAMPLE_RATE * 2;

    let mut out = Vec::with_capacity(44 + pcm.len() * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // PCM fmt chunk size
    out.extend_from_slice(&1u16.to_le_bytes()); // format = 1 (PCM)
    out.extend_from_slice(&1u16.to_le_bytes()); // channels = 1
    out.extend_from_slice(&TARGET_SAMPLE_RATE.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for &s in pcm {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

/// Decode a WAV file (16-bit PCM or 32-bit float, any channel count / sample rate)
/// into 16 kHz mono `i16` samples.
pub fn decode_wav_to_16k_mono(bytes: &[u8]) -> Result<Vec<i16>, VoiceError> {
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(VoiceError::Audio("invalid RIFF/WAVE header".into()));
    }
    let mut pos = 12usize;
    let mut audio_format = 0u16;
    let mut channels = 0u16;
    let mut sample_rate = 0u32;
    let mut bits_per_sample = 0u16;
    let mut data_slice: Option<&[u8]> = None;

    while pos + 8 <= bytes.len() {
        let tag = &bytes[pos..pos + 4];
        let sz = u32::from_le_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ]) as usize;
        pos += 8;
        let end = (pos + sz).min(bytes.len());
        if tag == b"fmt " && end - pos >= 16 {
            let chunk = &bytes[pos..end];
            audio_format = u16::from_le_bytes([chunk[0], chunk[1]]);
            channels = u16::from_le_bytes([chunk[2], chunk[3]]);
            sample_rate = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
            bits_per_sample = u16::from_le_bytes([chunk[14], chunk[15]]);
        } else if tag == b"data" {
            data_slice = Some(&bytes[pos..end]);
            break;
        }
        pos = end + (sz % 2);
    }

    let raw = data_slice.ok_or_else(|| VoiceError::Audio("WAV missing data chunk".into()))?;
    if channels == 0 || sample_rate == 0 {
        return Err(VoiceError::Audio("WAV missing fmt metadata".into()));
    }

    let floats: Vec<f32> = match (audio_format, bits_per_sample) {
        (1, 16) => {
            let (pairs, _) = raw.as_chunks::<2>();
            pairs
                .iter()
                .map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0)
                .collect()
        }
        (3, 32) => {
            let (quads, _) = raw.as_chunks::<4>();
            quads.iter().map(|b| f32::from_le_bytes(*b)).collect()
        }
        _ => {
            return Err(VoiceError::Audio(format!(
                "unsupported WAV encoding (format={audio_format}, bits={bits_per_sample})"
            )));
        }
    };

    Ok(resample_to_16k_mono(&floats, channels, sample_rate))
}

/// Downmix multi-channel interleaved `f32` (`-1.0..=1.0`) audio and linearly resample to 16 kHz.
pub fn resample_to_16k_mono(interleaved: &[f32], channels: u16, src_rate: u32) -> Vec<i16> {
    let ch = usize::from(channels.max(1));
    let frames = interleaved.len() / ch;
    if frames == 0 || src_rate == 0 {
        return Vec::new();
    }

    let mut mono = Vec::with_capacity(frames);
    for f in 0..frames {
        let base = f * ch;
        let mut sum = 0.0f32;
        for c in 0..ch {
            sum += interleaved[base + c];
        }
        mono.push(sum / ch as f32);
    }

    if src_rate == TARGET_SAMPLE_RATE {
        return mono.into_iter().map(f32_to_i16).collect();
    }

    let ratio = f64::from(src_rate) / f64::from(TARGET_SAMPLE_RATE);
    let out_len = ((frames as f64) / ratio).floor() as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let src_pos = i as f64 * ratio;
        let idx = src_pos.floor() as usize;
        let frac = (src_pos - idx as f64) as f32;
        let s0 = mono[idx.min(frames - 1)];
        let s1 = mono[(idx + 1).min(frames - 1)];
        out.push(f32_to_i16(s0 + (s1 - s0) * frac));
    }
    out
}

#[inline]
fn f32_to_i16(v: f32) -> i16 {
    (v.clamp(-1.0, 1.0) * 32767.0).round() as i16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_roundtrips_and_resamples_48k_stereo_to_16k_mono() {
        let stereo_48k: Vec<f32> = (0..4800)
            .flat_map(|i| {
                let s = ((i as f32) * 0.05).sin() * 0.5;
                [s, s]
            })
            .collect();
        let pcm16 = resample_to_16k_mono(&stereo_48k, 2, 48_000);
        assert_eq!(pcm16.len(), 1600); // 100 ms at 16 kHz

        let wav = encode_wav_16k_mono(&pcm16);
        let decoded = decode_wav_to_16k_mono(&wav).expect("decode");
        assert_eq!(decoded.len(), pcm16.len());
        for (a, b) in pcm16.iter().zip(decoded.iter()) {
            assert!((i32::from(*a) - i32::from(*b)).abs() <= 1);
        }
    }
}
