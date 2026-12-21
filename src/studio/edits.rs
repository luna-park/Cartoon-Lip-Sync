//! Overrides use 48 kHz stereo pair indices, independent of the display frame rate.
use super::project::POSES;
use crate::{Pose, eyes::EyePose};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{ops::Range, sync::Arc};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Span<T = u8> {
    start: u64,
    end: u64,
    pose: T,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    deleted: bool,
}

// A deleted interval follows the pause setting. Explicit Rest and Hide never do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edit {
    Fixed(Option<Pose>),
    Gap,
}

const HIDDEN: u8 = POSES.len() as u8;

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Edits {
    pub(super) mouth: Arc<Vec<Span>>,
    pub(super) eyes: Arc<Vec<Span<EyePose>>>,
}

fn replace<T: Copy + PartialEq>(
    spans: &mut Arc<Vec<Span<T>>>,
    frames: Range<usize>,
    fps: usize,
    samples: usize,
    value: Option<(T, bool)>,
    merge: bool,
) {
    let at = |frame: usize| (frame as u64 * 48000 / fps as u64).min(samples as u64);
    let (start, end) = (at(frames.start), at(frames.end));
    if start >= end {
        return;
    }
    let mut result = Vec::<Span<T>>::new();
    let mut push = |s: Span<T>| {
        if merge
            && let Some(prev) = result.last_mut()
            && prev.end == s.start
            && prev.pose == s.pose
            && prev.deleted == s.deleted
        {
            prev.end = s.end;
        } else {
            result.push(s);
        }
    };
    for s in spans.iter().filter(|s| s.start < start) {
        push(Span {
            end: s.end.min(start),
            ..*s
        });
    }
    if let Some((pose, deleted)) = value {
        push(Span {
            start,
            end,
            pose,
            deleted,
        });
    }
    for s in spans.iter().filter(|s| s.end > end) {
        push(Span {
            start: s.start.max(end),
            ..*s
        });
    }
    *spans = Arc::new(result);
}

fn lookup<T>(spans: &[Span<T>], frame: usize, fps: usize, samples: usize) -> Option<usize> {
    let t = ((2 * frame as u64 + 1) * 24000 / fps as u64).min(samples.saturating_sub(1) as u64);
    let index = spans.partition_point(|s| s.end <= t);
    (t >= spans.get(index)?.start).then_some(index)
}

impl Edits {
    pub fn has_mouth_edits(&self) -> bool {
        !self.mouth.is_empty()
    }
    pub(super) fn validate(&self, samples: usize) -> Result<()> {
        let mut last = 0;
        for s in self.mouth.iter() {
            ensure!(
                last <= s.start
                    && s.start < s.end
                    && s.end <= samples as u64
                    && usize::from(s.pose) <= POSES.len(),
                "Invalid manual viseme edits"
            );
            last = s.end;
        }
        last = 0;
        for s in self.eyes.iter() {
            ensure!(
                last <= s.start && s.start < s.end && s.end <= samples as u64 && !s.deleted,
                "Invalid eye intervals"
            );
            super::project::validate_placement(s.pose.placement)?;
            ensure!(
                (crate::eyes::MIN_SPACING..=crate::eyes::MAX_SPACING).contains(&s.pose.spacing),
                "Invalid eye interval spacing"
            );
            last = s.end;
        }
        Ok(())
    }

    // Keep an ordinary Rest/Hidden code for readers that ignore the optional flag.
    pub(super) fn for_project(&self, hide: bool) -> Vec<Span> {
        let mut spans = self.mouth.as_ref().clone();
        for s in &mut spans {
            if s.deleted {
                s.pose = if hide { HIDDEN } else { 0 };
            }
        }
        spans
    }

    pub(super) fn from_project(mut spans: Vec<Span>) -> Result<Self> {
        for s in &mut spans {
            if s.deleted {
                ensure!(matches!(s.pose, 0 | HIDDEN), "Invalid deleted viseme");
                s.pose = 0;
            }
        }
        Ok(Self {
            mouth: Arc::new(spans),
            ..Default::default()
        })
    }

    #[cfg(test)]
    pub fn assign(
        &mut self,
        frames: Range<usize>,
        fps: usize,
        samples: usize,
        value: Option<Option<Pose>>,
    ) {
        self.set(frames, fps, samples, value.map(Edit::Fixed));
    }

    pub fn set(&mut self, frames: Range<usize>, fps: usize, samples: usize, value: Option<Edit>) {
        let value = value.map(|edit| {
            let pose = match edit {
                Edit::Gap => 0,
                Edit::Fixed(None) => HIDDEN,
                Edit::Fixed(Some(p)) => {
                    POSES.iter().position(|v| *v == p).expect("registered pose") as u8
                }
            };
            (pose, edit == Edit::Gap)
        });
        replace(&mut self.mouth, frames, fps, samples, value, true);
    }

    pub fn set_eye(
        &mut self,
        frames: Range<usize>,
        fps: usize,
        samples: usize,
        value: Option<EyePose>,
    ) {
        replace(
            &mut self.eyes,
            frames,
            fps,
            samples,
            value.map(|e| (e, false)),
            false,
        );
    }
    pub fn eye_at(&self, frame: usize, fps: usize, samples: usize) -> Option<EyePose> {
        self.eye_index(frame, fps, samples)
            .map(|i| self.eyes[i].pose)
    }
    pub fn eye_index(&self, frame: usize, fps: usize, samples: usize) -> Option<usize> {
        lookup(&self.eyes, frame, fps, samples)
    }
    pub fn update_eye(&mut self, index: usize, pose: EyePose) {
        Arc::make_mut(&mut self.eyes)[index].pose = pose;
    }
    pub fn has_eyes(&self) -> bool {
        !self.eyes.is_empty()
    }
    pub fn clear_eyes(&mut self) {
        self.eyes = Default::default();
    }
    pub fn at(&self, frame: usize, fps: usize, samples: usize) -> Option<Edit> {
        let s = &self.mouth[lookup(&self.mouth, frame, fps, samples)?];
        Some(if s.deleted {
            Edit::Gap
        } else {
            Edit::Fixed(POSES.get(s.pose as usize).copied())
        })
    }

    pub fn apply(&self, frames: &mut [Option<Pose>], fps: usize, samples: usize, hide: bool) {
        if !self.has_mouth_edits() {
            return;
        }
        for (i, p) in frames.iter_mut().enumerate() {
            if let Some(edit) = self.at(i, fps, samples) {
                *p = match edit {
                    Edit::Gap => (!hide).then_some(Pose::Rest),
                    Edit::Fixed(pose) => pose,
                };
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
        assert_eq!(e.at(3, 24, 48001), Some(Edit::Fixed(None)));
        assert_eq!(e.at(24, 24, 48001), paint.map(Edit::Fixed));
        e.assign(3..8, 24, 48001, paint);
        assert_eq!(e.mouth.len(), 1);
        e.assign(2..22, 24, 48001, None);
        assert_eq!(e.at(2, 24, 48001), None);
        assert_eq!(e.at(22, 24, 48001), paint.map(Edit::Fixed));
        assert!(e.validate(48001).is_ok());
        assert!(e.validate(48000).is_err());
        e.assign(0..25, 24, 48001, None);
        assert!(!e.has_mouth_edits());
    }
    #[test]
    fn deleted_span_keeps_old_player_fallback_and_stays_distinct_from_manual_rest() -> Result<()> {
        let mut edits = Edits::default();
        edits.assign(0..1, 24, 48000, Some(Some(Pose::Rest)));
        edits.set(1..3, 24, 48000, Some(Edit::Gap));
        edits.assign(3..4, 24, 48000, Some(None));
        for hide in [true, false] {
            let saved = edits.for_project(hide);
            assert_eq!(saved.len(), 3);
            assert_eq!(saved[1].pose, if hide { HIDDEN } else { 0 });
            let loaded = Edits::from_project(saved)?;
            assert_eq!(loaded, edits);
            let mut frames = [Some(Pose::E); 5];
            loaded.apply(&mut frames, 24, 48000, hide);
            let gap = (!hide).then_some(Pose::Rest);
            assert_eq!(frames, [Some(Pose::Rest), gap, gap, None, Some(Pose::E)]);
        }
        let mut invalid = edits.for_project(false);
        invalid[1].pose = 3;
        assert!(Edits::from_project(invalid).is_err());
        Ok(())
    }

    #[test]
    fn rejects_bad_intervals() {
        let a = Span {
            start: 0,
            end: 320,
            pose: 0,
            deleted: false,
        };
        for b in [
            Span {
                start: 300,
                end: 400,
                pose: 1,
                deleted: false,
            },
            Span {
                start: 350,
                end: 350,
                pose: 0,
                deleted: false,
            },
            Span {
                start: 350,
                end: 420,
                pose: 16,
                deleted: false,
            },
        ] {
            assert!(
                Edits {
                    mouth: Arc::new(vec![a, b]),
                    ..Default::default()
                }
                .validate(1000)
                .is_err()
            );
        }
    }
}
