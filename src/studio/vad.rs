//! Offline 16 kHz Silero VAD sequence model. One recurrent state per recording.
use anyhow::{Context, Result, ensure};
use ort::{session::Session, value::Tensor};
#[cfg(any(test, not(feature = "portable")))]
use std::path::Path;

const FRAME: usize = 512;
const CONTEXT: usize = 64;

fn windows(samples: &[f32]) -> Vec<f32> {
    let mut buffer = vec![0.; samples.len().div_ceil(FRAME) * (FRAME + CONTEXT)];
    for (i, current) in samples.chunks(FRAME).enumerate() {
        let offset = i * (FRAME + CONTEXT);
        if i > 0 {
            buffer[offset..offset + CONTEXT]
                .copy_from_slice(&samples[i * FRAME - CONTEXT..i * FRAME]);
        }
        buffer[offset + CONTEXT..offset + CONTEXT + current.len()].copy_from_slice(current);
    }
    buffer
}

#[cfg(any(test, not(feature = "portable")))]
pub(super) fn predict(path: &Path, samples: &[f32]) -> Result<Vec<f32>> {
    predict_bytes(&std::fs::read(path)?, samples)
}

pub(super) fn predict_bytes(bytes: &[u8], samples: &[f32]) -> Result<Vec<f32>> {
    ensure!(!samples.is_empty(), "empty VAD input");
    let mut session = Session::builder()?
        .with_intra_threads(1)
        .map_err(|e| anyhow::anyhow!("{e}"))?
        .commit_from_memory(bytes)?;
    // Limit intermediate activations while preserving the acoustic context
    // and both recurrent states across 16.384 second block boundaries.
    let mut scores = Vec::with_capacity(samples.len().div_ceil(FRAME));
    let mut h = vec![0f32; 128];
    let mut c = vec![0f32; 128];
    let mut previous = [0f32; CONTEXT];
    for block in samples.chunks(512 * FRAME) {
        let count = block.len().div_ceil(FRAME);
        let mut data = windows(block);
        data[..CONTEXT].copy_from_slice(&previous);
        if block.len() >= CONTEXT {
            previous.copy_from_slice(&block[block.len() - CONTEXT..]);
        }
        let input = Tensor::from_array(([count, FRAME + CONTEXT], data))?;
        let hidden = Tensor::from_array(([1usize, 1, 128], h))?;
        let cell = Tensor::from_array(([1usize, 1, 128], c))?;
        let outputs = session.run(ort::inputs!["input" => input, "h" => hidden, "c" => cell])?;
        let (_, values) = outputs
            .get("speech_probs")
            .context("missing speech_probs")?
            .try_extract_tensor::<f32>()?;
        ensure!(
            values.len() == count && values.iter().all(|p| (0.0..=1.0).contains(p)),
            "invalid Silero output"
        );
        scores.extend_from_slice(values);
        h = outputs
            .get("hn")
            .context("missing hn")?
            .try_extract_tensor::<f32>()?
            .1
            .to_vec();
        c = outputs
            .get("cn")
            .context("missing cn")?
            .try_extract_tensor::<f32>()?
            .1
            .to_vec();
    }
    Ok(scores)
}

#[test]
fn context_and_partial_tail() {
    let input: Vec<_> = (1..=514).map(|i| i as f32).collect();
    let w = windows(&input);
    assert_eq!(&w[..64], &[0.; 64]);
    assert_eq!(&w[64..576], &input[..512]);
    assert_eq!(&w[576..642], &input[448..]);
    assert!(w[642..].iter().all(|&x| x == 0.));
}

// A 32 ms window may contain a quiet consonant. Only gate the interior of
// a sustained low-probability run. Never mute an entire uncertain recording.
pub(super) fn pauses(scores: &[f32], strict: bool) -> Vec<bool> {
    if scores.is_empty() {
        return Vec::new();
    }
    let mut silent = vec![false; scores.len()];
    if scores.windows(2).any(|s| s.iter().all(|&x| x >= 0.5)) {
        if strict {
            for (p, s) in scores.iter().zip(&mut silent) {
                *s = *p < 0.5;
            }
        } else {
            let mut first = 0;
            for i in 0..=scores.len() {
                if i < scores.len() && scores[i] < 0.10 {
                    continue;
                }
                // Require a continuous 192 ms core below 0.05 within the
                // 256 ms candidate. Shallow dips can be quiet speech.
                if i - first >= 8
                    && scores[first..i]
                        .windows(6)
                        .any(|s| s.iter().all(|&p| p < 0.05))
                {
                    let from = if first == 0 { 0 } else { first + 2 };
                    let to = if i == scores.len() { i } else { i - 2 };
                    silent[from..to].fill(true);
                }
                first = i + 1;
            }
        }
    }
    silent
}

pub(super) fn in_pause(silent: &[bool], i: usize, fps: usize) -> bool {
    let index = (2 * i + 1) * 16000 / (2 * fps * FRAME);
    silent
        .get(index.min(silent.len().saturating_sub(1)))
        .copied()
        .unwrap_or(false)
}

#[cfg(test)]
pub(super) fn mask(scores: &[f32], frames: usize, strict: bool) -> Vec<bool> {
    let silent = pauses(scores, strict);
    (0..frames).map(|i| in_pause(&silent, i, 24)).collect()
}

#[test]
fn guard_weak_clips_and_short_breaks() {
    for strict in [false, true] {
        assert!(!mask(&[0.01; 12], 10, strict).contains(&true));
    }
    assert_eq!(mask(&[], 3, false), vec![false; 3]);
    let mut scores = [0.99; 32];
    scores[12..24].fill(0.06);
    scores[14..19].fill(0.01);
    assert!(!mask(&scores, 25, false).contains(&true));
    scores[19] = 0.01;
    assert!(mask(&scores, 25, false).contains(&true));
    scores[2..9].fill(0.01);
    scores[12..24].fill(0.01);
    let muted = mask(&scores, 25, false);
    for (i, &gate) in muted.iter().enumerate() {
        let t = (i as f64 + 0.5) / 24.;
        assert_eq!(gate, (0.448..0.704).contains(&t));
    }
    assert!(
        mask(&scores, 25, true).iter().filter(|&&m| m).count()
            > muted.iter().filter(|&&m| m).count()
    );
}

#[test]
fn gate_leading_trailing_and_partial_frame() {
    let mut scores = [0.; 33];
    scores[10..20].fill(0.8);
    let m = mask(&scores, 26, false);
    assert!(m[0] && m[25] && !m[12]);
}
