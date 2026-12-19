//! Overrides use 48 kHz stereo pair indices, independent of the display frame rate.
use super::project::POSES;
use crate::Pose;
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{ops::Range, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Span {
    start: u64,
    end: u64,
    pose: u8,
}

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct Edits(pub(super) Arc<Vec<Span>>);

impl Edits {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    pub(super) fn validate(&self, samples: usize) -> Result<()> {
        let mut last = 0;
        for s in self.0.iter() {
            ensure!(
                last <= s.start
                    && s.start < s.end
                    && s.end <= samples as u64
                    && usize::from(s.pose) <= POSES.len(),
                "Некорректная ручная разметка"
            );
            last = s.end;
        }
        Ok(())
    }

    pub fn assign(
        &mut self,
        frames: Range<usize>,
        fps: usize,
        samples: usize,
        value: Option<Option<Pose>>,
    ) {
        let at = |frame: usize| (frame as u64 * 48000 / fps as u64).min(samples as u64);
        let (start, end) = (at(frames.start), at(frames.end));
        if start >= end {
            return;
        }
        let mut result = Vec::<Span>::new();
        let mut push = |s: Span| {
            if let Some(prev) = result.last_mut()
                && prev.end == s.start
                && prev.pose == s.pose
            {
                prev.end = s.end;
            } else {
                result.push(s);
            }
        };
        for s in self.0.iter().filter(|s| s.start < start) {
            push(Span {
                end: s.end.min(start),
                ..*s
            });
        }
        if let Some(pose) = value {
            let pose = pose.map_or(POSES.len(), |p| {
                POSES.iter().position(|v| *v == p).expect("registered pose")
            }) as u8;
            push(Span { start, end, pose });
        }
        for s in self.0.iter().filter(|s| s.end > end) {
            push(Span {
                start: s.start.max(end),
                ..*s
            });
        }
        self.0 = Arc::new(result);
    }

    pub fn at(&self, frame: usize, fps: usize, samples: usize) -> Option<Option<Pose>> {
        let t = ((2 * frame as u64 + 1) * 24000 / fps as u64).min(samples.saturating_sub(1) as u64);
        let s = self.0.get(self.0.partition_point(|s| s.end <= t))?;
        (t >= s.start).then(|| POSES.get(s.pose as usize).copied())
    }

    pub fn apply(&self, frames: &mut [Option<Pose>], fps: usize, samples: usize) {
        if self.is_empty() {
            return;
        }
        for (i, p) in frames.iter_mut().enumerate() {
            if let Some(edit) = self.at(i, fps, samples) {
                *p = edit;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn split_merge_hide_and_partial_last_frame() {
        let mut e = Edits::default();
        let paint = Some(Some(Pose::O));
        e.assign(0..25, 24, 48001, paint);
        e.assign(3..8, 24, 48001, Some(None));
        assert_eq!(e.at(3, 24, 48001), Some(None));
        assert_eq!(e.at(24, 24, 48001), paint);
        e.assign(3..8, 24, 48001, paint);
        assert_eq!(e.0.len(), 1);
        e.assign(2..22, 24, 48001, None);
        assert_eq!(e.at(2, 24, 48001), None);
        assert_eq!(e.at(22, 24, 48001), paint);
        assert!(e.validate(48001).is_ok());
        assert!(e.validate(48000).is_err());
        e.assign(0..25, 24, 48001, None);
        assert!(e.is_empty());
    }
    #[test]
    fn rejects_bad_intervals() {
        let a = Span {
            start: 0,
            end: 320,
            pose: 0,
        };
        for b in [
            Span {
                start: 300,
                end: 400,
                pose: 1,
            },
            Span {
                start: 350,
                end: 350,
                pose: 0,
            },
            Span {
                start: 350,
                end: 420,
                pose: 16,
            },
        ] {
            assert!(Edits(Arc::new(vec![a, b])).validate(1000).is_err());
        }
    }
}
