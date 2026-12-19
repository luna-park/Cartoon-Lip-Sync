use crate::Pose;

/// Final override on the preview/export timeline, using unfiltered stereo PCM.
pub fn apply_silence(poses: &mut [Option<Pose>], stereo: &[f32], fps: usize, hide: bool) {
    const RATE: usize = 48_000;
    const CLOSE: usize = RATE * 45 / 1000;
    const HIDE: usize = RATE * 150 / 1000;
    let threshold = 10_f32.powf(-35.0 / 20.0);
    let samples = stereo.as_chunks::<2>().0;
    // First frame whose centre is at or after this sample.
    let first_frame = |sample: usize| (sample * fps).saturating_sub(RATE / 2).div_ceil(RATE);
    let mut apply = |start: usize, end: usize| {
        let duration = end - start;
        if duration < CLOSE {
            return;
        }
        // Apply to the entire interval, without delaying its start by the threshold.
        let pose = if hide && duration >= HIDE {
            None
        } else {
            Some(Pose::Rest)
        };
        let stop = if end == samples.len() {
            poses.len()
        } else {
            first_frame(end)
        };
        poses[first_frame(start)..stop].fill(pose);
    };
    let mut start = 0;
    for (i, &[left, right]) in samples.iter().enumerate() {
        if left.abs() < threshold && right.abs() < threshold {
            continue;
        }
        apply(start, i);
        start = i + 1;
    }
    apply(start, samples.len());
}

// The model uses 80 log-Mel bands every 10 ms. Combine adjacent bands
// to reduce sensitivity to pitch, then remove the overall signal level.
pub fn transitions(mel: &[f32]) -> Vec<usize> {
    let bands: Vec<[f32; 20]> = mel
        .as_chunks::<80>()
        .0
        .iter()
        .map(|row| {
            let mut shape: [f32; 20] = std::array::from_fn(|i| {
                row[i * 4..i * 4 + 4]
                    .iter()
                    .map(|v| (4. * v - 6.).exp())
                    .sum::<f32>()
                    .sqrt()
            });
            let norm = shape.iter().map(|v| v * v).sum::<f32>().sqrt();
            for v in &mut shape {
                *v /= norm;
            }
            shape
        })
        .collect();
    // Compare 30 ms before and after the candidate, skipping its centre.
    let scores: Vec<f32> = bands
        .windows(7)
        .map(|w| {
            let (mut aa, mut ab, mut bb) = (0., 0., 0.);
            let sum = |rows: &[[f32; 20]]| -> [f32; 20] {
                std::array::from_fn(|k| rows.iter().map(|row| row[k]).sum())
            };
            for (a, b) in sum(&w[..3]).into_iter().zip(sum(&w[4..])) {
                aa += a * a;
                ab += a * b;
                bb += b * b;
            }
            1. - ab / (aa * bb).sqrt()
        })
        .collect();
    scores
        .windows(5)
        .enumerate()
        .filter_map(|(i, w)| {
            // Local peak with a substantial change in spectral shape.
            (w[2] >= 0.45 && w[2] > w[0].max(w[1]) && w[2] >= w[3].max(w[4])).then_some(i + 5)
        })
        .collect()
}

pub fn enhance(poses: &mut [Pose], stereo: &[f32], fps: usize, transitions: &[usize]) {
    let boundary = |i: usize| (i * 48000 / fps * 2).min(stereo.len());
    let power: Vec<_> = (0..poses.len())
        .map(|i| {
            let samples = &stereo[boundary(i)..boundary(i + 1)];
            samples.iter().map(|x| x * x).sum::<f32>() / samples.len().max(1) as f32
        })
        .collect();
    insert_closures(poses, &power, fps, transitions);
}

fn insert_closures(poses: &mut [Pose], power: &[f32], fps: usize, transitions: &[usize]) {
    let min_run = (fps * 125).div_ceil(1000).max(3);
    let spacing = (fps * 120).div_ceil(1000);
    let width = ((fps + 12) / 24).clamp(1, 2);
    let radius = (fps * 80).div_ceil(1000);
    let mut spectral = vec![false; poses.len()];
    for &hop in transitions {
        if let Some(flag) = spectral.get_mut(hop * fps / 100) {
            *flag = true;
        }
    }
    let mut candidates = Vec::new();
    let mut start = 0;
    for run in poses.chunk_by(|a, b| a == b) {
        let end = start + run.len();
        if run[0] == Pose::Other && run.len() >= min_run {
            for i in start + 1..end - 1 {
                let peak = |s: &[f32]| s.iter().copied().fold(0., f32::max);
                let before = peak(&power[start.max(i.saturating_sub(radius))..i]);
                let after = peak(&power[i + 1..end.min(i + 1 + radius)]);
                let shoulder = before.min(after);
                if shoulder < 10f32.powf(-4.6) {
                    continue;
                }
                let dip = power[i] < power[i - 1]
                    && power[i] <= power[i + 1]
                    && shoulder >= power[i] * 10f32.powf(0.15);
                if spectral[i] || dip {
                    candidates.push((i, (i + width).min(end - 1)));
                }
            }
        }
        start = end;
    }
    // Reserve the strongest evidence first. A nearby energy dip must not
    // displace a change of sound or trigger a second closure.
    let mut blocked = vec![false; poses.len()];
    for prefer_spectrum in [true, false] {
        for &(i, stop) in &candidates {
            if spectral[i] != prefer_spectrum || blocked[i] {
                continue;
            }
            poses[i..stop].fill(Pose::Closed);
            blocked[i.saturating_sub(spacing - 1)..(i + spacing).min(poses.len())].fill(true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Pose::{Closed, Open, Other, Rest};
    #[test]
    fn change_of_sound_without_energy_dip() {
        let mut p = [Other; 24];
        insert_closures(&mut p, &[0.3; 24], 24, &[50]);
        assert_eq!(p[12], Closed);
        assert_eq!(p.iter().filter(|&&v| v == Closed).count(), 1);
        let mut p = [Other; 24];
        let mut power = [0.3; 24];
        power[11] = 0.01;
        insert_closures(&mut p, &power, 24, &[50]);
        assert_eq!((p[11], p[12]), (Other, Closed));
        let mut p = [Open; 24];
        insert_closures(&mut p, &power, 24, &[50]);
        assert_eq!(p, [Open; 24]);
    }
    #[test]
    fn only_long_runs_and_real_dips() {
        let mut p = [
            Rest, Other, Other, Open, Other, Other, Other, Open, Other, Other, Other,
        ];
        let power = [0., 0.4, 0., 0.5, 0.5, 0.1, 0.5, 0.5, 0.5, 0.49, 0.5];
        insert_closures(&mut p, &power, 24, &[]);
        assert_eq!(
            p,
            [
                Rest, Other, Other, Open, Other, Closed, Other, Open, Other, Other, Other
            ]
        );
        for flat in [0., 0.2, 0.000001] {
            let mut p = [Other; 12];
            let mut x = [flat; 12];
            if flat < 0.01 {
                x[5] = 0.;
            }
            insert_closures(&mut p, &x, 24, &[]);
            assert_eq!(p, [Other; 12]);
        }
    }
    #[test]
    fn timing_and_edges_at_all_rates() {
        for fps in [24usize, 25, 30, 60] {
            let len = (fps * 125).div_ceil(1000);
            let mut x = vec![0.4; len];
            x[1] = 0.01;
            let mut short = vec![Other; len - 1];
            insert_closures(&mut short, &x[..len - 1], fps, &[]);
            assert!(short.iter().all(|p| *p == Other));
            let mut p = vec![Other; len];
            insert_closures(&mut p, &x, fps, &[]);
            assert_eq!(p[1], Closed);
            assert_eq!((p[0], p[len - 1]), (Other, Other));
            let mut p = vec![Other; fps];
            let x: Vec<_> = (0..fps)
                .map(|i| if i % 2 == 0 { 0.4 } else { 0.01 })
                .collect();
            insert_closures(&mut p, &x, fps, &[]);
            let starts: Vec<_> = (1..fps)
                .filter(|&i| p[i] == Closed && p[i - 1] == Other)
                .collect();
            assert!(
                starts.len() > 1 && starts.windows(2).all(|s| (s[1] - s[0]) * 1000 >= 120 * fps)
            );
            assert!(
                p.chunk_by(|a, b| a == b)
                    .all(|r| r[0] != Closed || r.len() <= 2)
            );
        }
    }
}
