//! Local cross-platform OCR grounding via Tesseract TSV (`tesseract stdin stdout --oem 1 -l eng tsv`).
//!
//! Sends in-memory PNG bytes over stdin (no temporary files on disk) and parses word-level
//! bounding boxes in `CapturePx`. Degrades cleanly to an empty result if `tesseract` is
//! not installed on the system.

use crate::RawFrame;
use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::process::{Command, Stdio};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OcrWord {
    pub text: String,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    /// Confidence `0..=100`.
    pub conf: i32,
}

impl OcrWord {
    pub fn center(&self) -> (f64, f64) {
        (
            f64::from(self.x) + f64::from(self.w) * 0.5,
            f64::from(self.y) + f64::from(self.h) * 0.5,
        )
    }
}

/// Check if `tesseract` is available on `PATH`.
pub fn is_tesseract_available() -> bool {
    Command::new("tesseract")
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Run local OCR over `raw`, returning word boxes with confidence >= `min_conf`.
pub fn extract_ocr_words(raw: &RawFrame, min_conf: i32) -> Vec<OcrWord> {
    let expected = raw.width as usize * raw.height as usize * 4;
    if raw.width == 0 || raw.height == 0 || raw.rgba.len() != expected {
        return Vec::new();
    }

    let mut png_bytes = Vec::with_capacity(64 * 1024);
    if PngEncoder::new(&mut png_bytes)
        .write_image(&raw.rgba, raw.width, raw.height, ExtendedColorType::Rgba8)
        .is_err()
    {
        return Vec::new();
    }

    let Ok(mut child) = Command::new("tesseract")
        .args(["stdin", "stdout", "--oem", "1", "-l", "eng", "tsv"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    else {
        return Vec::new();
    };

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(&png_bytes);
    }
    let Ok(out) = child.wait_with_output() else {
        return Vec::new();
    };
    if !out.status.success() {
        return Vec::new();
    }
    parse_tesseract_tsv(&String::from_utf8_lossy(&out.stdout), min_conf)
}

/// Parse Tesseract TSV output (`level page_num block_num par_num line_num word_num left top width height conf text`).
pub fn parse_tesseract_tsv(tsv: &str, min_conf: i32) -> Vec<OcrWord> {
    let mut words = Vec::new();
    for (idx, line) in tsv.lines().enumerate() {
        if idx == 0 {
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 12 {
            continue;
        }
        let text = cols[11].trim();
        if text.is_empty() {
            continue;
        }
        let conf = cols[10]
            .parse::<f32>()
            .map(|f| f.round() as i32)
            .unwrap_or(-1);
        if conf < min_conf {
            continue;
        }
        let (Ok(x), Ok(y), Ok(w), Ok(h)) = (
            cols[6].parse::<i32>(),
            cols[7].parse::<i32>(),
            cols[8].parse::<i32>(),
            cols[9].parse::<i32>(),
        ) else {
            continue;
        };
        if w > 0 && h > 0 {
            words.push(OcrWord {
                text: text.to_owned(),
                x,
                y,
                w,
                h,
                conf,
            });
        }
    }
    words
}

/// Match a target UI label (e.g. `"Save Draft"`) against OCR word boxes, supporting both
/// single-word and adjacent multi-word phrases on the same horizontal line.
pub fn find_ocr_target(words: &[OcrWord], query: &str) -> Option<(f64, f64)> {
    let q_tokens: Vec<String> = query
        .split_whitespace()
        .map(|s| {
            s.trim_matches(|c: char| !c.is_alphanumeric())
                .to_ascii_lowercase()
        })
        .filter(|s| !s.is_empty())
        .collect();
    if q_tokens.is_empty() || words.is_empty() {
        return None;
    }

    // 1. Multi-word phrase match across adjacent words.
    if q_tokens.len() >= 2 && words.len() >= q_tokens.len() {
        for win in words.windows(q_tokens.len()) {
            let matches_all = win.iter().zip(&q_tokens).all(|(w, qt)| {
                let wt = w
                    .text
                    .trim_matches(|c: char| !c.is_alphanumeric())
                    .to_ascii_lowercase();
                wt == *qt || wt.contains(qt.as_str())
            });
            let same_line = win
                .windows(2)
                .all(|pair| (pair[0].y - pair[1].y).abs() <= pair[0].h.max(16));
            if matches_all && same_line {
                let min_x = win.iter().map(|w| w.x).min().unwrap_or(0);
                let min_y = win.iter().map(|w| w.y).min().unwrap_or(0);
                let max_x = win.iter().map(|w| w.x + w.w).max().unwrap_or(min_x);
                let max_y = win.iter().map(|w| w.y + w.h).max().unwrap_or(min_y);
                return Some((
                    f64::from(min_x + max_x) * 0.5,
                    f64::from(min_y + max_y) * 0.5,
                ));
            }
        }
    }

    // 2. Exact single-token match, then substring match.
    let joined_q = q_tokens.join("");
    for w in words {
        let wt = w
            .text
            .trim_matches(|c: char| !c.is_alphanumeric())
            .to_ascii_lowercase();
        if wt == q_tokens[0] || wt == joined_q {
            return Some(w.center());
        }
    }
    for w in words {
        let wt = w.text.to_ascii_lowercase();
        if wt.contains(&q_tokens[0]) && q_tokens[0].len() >= 3 {
            return Some(w.center());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tsv_and_grounds_multi_word_button_label() {
        let sample = "\
level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext
5\t1\t1\t1\t1\t1\t100\t200\t48\t20\t95.4\tSave
5\t1\t1\t1\t1\t2\t154\t201\t56\t20\t93.1\tDraft
5\t1\t1\t1\t1\t3\t300\t200\t50\t20\t91.0\tSend
";
        let words = parse_tesseract_tsv(sample, 60);
        assert_eq!(words.len(), 3);

        let pt = find_ocr_target(&words, "Save Draft").expect("save draft");
        assert!((pt.0 - 155.0).abs() < 2.0);
        assert!((pt.1 - 210.5).abs() < 2.0);

        let send = find_ocr_target(&words, "Send").expect("send");
        assert_eq!(send, (325.0, 210.0));
    }
}
