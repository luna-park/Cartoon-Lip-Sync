use super::{Format, Settings};
use anyhow::{Result, ensure};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

// A cancellation and the final rename compete for the same transition.
const CANCELLED: usize = 101;
const COMMITTING: usize = 100;

#[derive(Default)]
pub struct Progress(AtomicUsize);

impl Progress {
    pub fn percent(&self) -> usize {
        self.0.load(Relaxed).min(100)
    }
    pub fn cancelled(&self) -> bool {
        self.0.load(Relaxed) == CANCELLED
    }
    pub fn cancel(&self) {
        let _ = self
            .0
            .try_update(Relaxed, Relaxed, |n| (n < COMMITTING).then_some(CANCELLED));
    }
    pub(super) fn check(&self) -> Result<()> {
        ensure!(!self.cancelled(), "Export cancelled");
        Ok(())
    }
    pub(super) fn frame(&self, index: usize, total: usize) -> Result<()> {
        self.0.fetch_max(index * 99 / total.max(1), Relaxed);
        self.check()
    }
    pub(super) fn commit(&self) -> Result<()> {
        self.0.fetch_max(COMMITTING, Relaxed);
        self.check()
    }
}

// Compressed size depends on the scene. Include the temporary stereo PCM
// for video and leave the final choice to the user.
pub fn estimate(s: Settings, samples: usize) -> u64 {
    let frames = (samples as u64 * s.fps as u64).div_ceil(96_000);
    let pixels = frames * u64::from(s.width) * u64::from(s.height);
    let pcm = samples as u64 * 4;
    match s.format {
        Format::Png => pixels,
        Format::Dat => 32 + frames * 16,
        Format::Mov => pcm + pcm / 2 + pixels / 2,
        Format::Mp4 | Format::Webm => pcm + pcm / 16 + pixels / 32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cancellation_and_commit_are_mutually_exclusive() {
        let p = Progress::default();
        p.frame(5, 10).unwrap();
        assert_eq!(p.percent(), 49);
        p.cancel();
        assert!(p.frame(6, 10).is_err());
        assert!(p.commit().is_err());
        let done = Progress::default();
        done.commit().unwrap();
        done.cancel();
        assert!(!done.cancelled());
    }
}
