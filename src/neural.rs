use crate::{Pose, SHAPES};
use anyhow::{Context, Result, ensure};
use ort::{session::Session, value::Tensor};
use rustfft::{FftPlanner, num_complex::Complex32};
use std::f32::consts::TAU;

fn mel_filters() -> Vec<Vec<(usize, f32)>> {
    // Slaney's linear scale below 1 kHz and logarithmic scale above.
    let step = 6.4_f32.ln() / 27.;
    let max = 15. + 7.8_f32.ln() / step;
    let hz: Vec<_> = (0..82)
        .map(|i| {
            let mel = 0.96 + (max - 0.96) * i as f32 / 81.;
            if mel < 15. {
                mel * 1000. / 15.
            } else {
                1000. * ((mel - 15.) * step).exp()
            }
        })
        .collect();
    hz.windows(3)
        .map(|p| {
            (0..257)
                .filter_map(|k| {
                    let f = k as f32 * 16000. / 512.;
                    let w = ((f - p[0]) / (p[1] - p[0])).min((p[2] - f) / (p[2] - p[1]));
                    (w > 0.).then_some((k, w * 2. / (p[2] - p[0])))
                })
                .collect()
        })
        .collect()
}

fn features(samples: &[f32]) -> Vec<f32> {
    let power = |s: &[f32]| s.iter().map(|x| x * x).sum::<f32>() / s.len() as f32;
    let active: Vec<_> = samples
        .chunks(160)
        .map(power)
        .filter(|x| *x > 10f32.powf(-4.6))
        .collect();
    let gain = if active.is_empty() {
        1.
    } else {
        (10f32.powf(-0.9) / (active.iter().sum::<f32>() / active.len() as f32).sqrt()).min(10.)
    };
    let fft = FftPlanner::new().plan_fft_forward(512);
    let filters = mel_filters();
    let mut out = Vec::new();
    let mut buf = [Complex32::default(); 512];
    let window: Vec<_> = (0..400)
        .map(|i| gain * 0.5 * (1. - (TAU * i as f32 / 400.).cos()))
        .collect();
    for end in (160..=samples.len().div_ceil(320) * 320).step_by(160) {
        buf.fill(Complex32::default());
        for (i, w) in window.iter().enumerate() {
            if end + i >= 400 && end + i - 400 < samples.len() {
                buf[i].re = samples[end + i - 400] * w;
            }
        }
        fft.process(&mut buf);
        for band in &filters {
            let energy = band
                .iter()
                .map(|&(k, w)| w * buf[k].norm_sqr())
                .sum::<f32>();
            out.push((energy.max(1e-10).ln() + 6.) / 4.);
        }
    }
    out
}

#[cfg(test)]
pub(crate) fn at_24_fps(frames: &[Pose], n: usize) -> Vec<Pose> {
    (0..n)
        .map(|i| frames[((2 * i + 1) * 50 / 48).min(frames.len() - 1)])
        .collect()
}
pub struct Analysis {
    pub curves: Vec<[f32; 3]>,
    pub poses: Vec<Pose>,
    pub mouthpark: Vec<Pose>,
    pub transitions: Vec<usize>,
}
// Indices in the model's viseme15_logits output. The broad nine-class
// prediction keeps priority for pauses, lip closure and rounded vowels.
fn park_variant(base: Pose, viseme: usize, jaw: f32) -> Pose {
    const TH: usize = 3;
    const DD: usize = 4;
    const KK: usize = 5;
    const NN: usize = 8;
    const EH: usize = 11;
    const CH: usize = 6;
    const SS: usize = 7;
    const RR: usize = 9;
    const IH: usize = 12;
    match (base, viseme) {
        (Pose::Other | Pose::E, TH) => Pose::L,
        (Pose::Other | Pose::E, CH) => Pose::Hush,
        (Pose::Other | Pose::E, SS) => Pose::Clenched,
        (Pose::Other | Pose::E | Pose::O, RR) => Pose::Rr,
        (Pose::Other | Pose::E, IH) => Pose::E,
        (Pose::Other | Pose::E, DD | KK | NN) => Pose::Other,
        (Pose::Other, EH) | (Pose::E, _) => Pose::Medium,
        (Pose::Open, _) if jaw < 0.6 => Pose::Uh,
        _ => base,
    }
}
#[cfg(not(feature = "portable"))]
pub(crate) fn model_path(name: &str) -> Result<std::path::PathBuf> {
    let local = std::path::Path::new("models").join(name);
    if local.is_file() {
        return Ok(local);
    }
    let exe = std::env::current_exe()?;
    Ok(exe
        .parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.parent())
        .context("Could not locate the project folder")?
        .join(local))
}

pub fn analyze(samples: &[f32]) -> Result<Analysis> {
    let mel = features(samples);
    let transitions = crate::articulation::transitions(&mel);
    let input = Tensor::from_array(([1, mel.len() / 80, 80], mel))?;
    let mut builder = Session::builder()?
        .with_intra_threads(2)
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    #[cfg(feature = "portable")]
    let mut session = builder.commit_from_memory(include_bytes!("../models/offline.onnx"))?;
    #[cfg(not(feature = "portable"))]
    let mut session = {
        let model = model_path("offline.onnx")?;
        builder
            .commit_from_file(&model)
            .with_context(|| format!("Could not load model {}", model.display()))?
    };
    let outputs = session.run(ort::inputs![input])?;
    let (shape, data) = outputs
        .get("rhubarb9_logits")
        .context("missing logits")?
        .try_extract_tensor::<f32>()?;
    ensure!(
        shape.len() == 3
            && shape[0] == 1
            && shape[2] == 9
            && data.len() == samples.len().div_ceil(320) * 9
            && data.iter().all(|v| v.is_finite()),
        "unexpected logits {shape:?}"
    );
    let frames: Vec<_> = data
        .as_chunks::<9>()
        .0
        .iter()
        .map(|row| {
            let i = (0..9).max_by(|&a, &b| row[a].total_cmp(&row[b])).unwrap();
            SHAPES[i]
        })
        .collect();
    let (vs, visemes) = outputs
        .get("viseme15_logits")
        .context("missing viseme15")?
        .try_extract_tensor::<f32>()?;
    let (cs, curves) = outputs
        .get("mouth_curves")
        .context("missing mouth curves")?
        .try_extract_tensor::<f32>()?;
    ensure!(
        vs.len() == 3
            && vs[0] == 1
            && vs[2] == 15
            && visemes.len() == frames.len() * 15
            && cs.len() == 3
            && cs[0] == 1
            && cs[2] == 3
            && curves.len() == frames.len() * 3
            && curves.iter().all(|v| (0.0..=1.0).contains(v)),
        "unexpected mouth outputs"
    );
    let mouthpark = frames
        .iter()
        .zip(visemes.as_chunks::<15>().0)
        .zip(curves.as_chunks::<3>().0)
        .map(|((&base, row), curve)| {
            let index = (0..15).max_by(|&a, &b| row[a].total_cmp(&row[b])).unwrap();
            park_variant(base, index, curve[0])
        })
        .collect();
    Ok(Analysis {
        curves: curves.as_chunks::<3>().0.to_vec(),
        poses: frames,
        mouthpark,
        transitions,
    })
}
#[test]
fn mouthpark_distinguishes_consonants_and_vowels() {
    assert_ne!(
        park_variant(Pose::Other, 7, 0.2),
        park_variant(Pose::Other, 4, 0.2)
    );
    assert_ne!(
        park_variant(Pose::E, 11, 0.5),
        park_variant(Pose::E, 12, 0.5)
    );
}
#[test]
fn mouthpark_variants_only_refine_matching_classes() {
    for (index, expected) in [
        (3, Pose::L),
        (4, Pose::Other),
        (5, Pose::Other),
        (6, Pose::Hush),
        (7, Pose::Clenched),
        (8, Pose::Other),
        (9, Pose::Rr),
        (11, Pose::Medium),
        (12, Pose::E),
    ] {
        for base in [Pose::Other, Pose::E] {
            assert_eq!(park_variant(base, index, 0.3), expected);
        }
    }
    assert_eq!(park_variant(Pose::Other, 9, 0.2), Pose::Rr);
    assert_eq!(park_variant(Pose::Other, 4, 0.2), Pose::Other);
    assert_eq!(park_variant(Pose::Open, 10, 0.4), Pose::Uh);
    assert_eq!(park_variant(Pose::Open, 10, 0.8), Pose::Open);
    for pose in [Pose::Closed, Pose::Rest, Pose::Teeth, Pose::L] {
        assert_eq!(park_variant(pose, 9, 0.3), pose);
    }
}
#[test]
fn spectral_change_at_constant_volume() {
    let tone = |second: f32| {
        let samples: Vec<_> = (0..16000)
            .map(|i| {
                let hz = if i < 8000 { 400. } else { second };
                (TAU * hz * (i % 8000) as f32 / 16000.).sin() * 0.1
            })
            .collect();
        crate::articulation::transitions(&features(&samples))
    };
    assert!(tone(400.).is_empty());
    assert!(tone(1800.).iter().any(|&hop| hop.abs_diff(50) <= 2));
}
#[cfg(test)]
#[test]
fn silence_is_finite() {
    let v = features(&[0.; 16000]);
    assert_eq!(v.len(), 8000);
    assert!(v.iter().all(|x| x.is_finite() && *x == v[0]));
}
