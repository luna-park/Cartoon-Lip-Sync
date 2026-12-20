//! Continuous facial controls, independent of the window, renderer and audio decoder.
//! Each raw triple is [jawOpen, lipRound, lipClose] at 50 Hz.
use crate::Pose;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mouth {
    pub open: f32,
    pub round: f32,
    pub spread: f32,
    pub upper: f32,
    pub lower: f32,
    pub tongue: f32,
    pub tip: f32,
    pub bite: f32,
    pub press: f32,
    // Interpolated articulation cues for artwork with distinct tooth and tongue patterns.
    pub ah: f32,
    pub mid: f32,
    pub soft: f32,
    pub trill: f32,
    pub grin: f32,
    pub clench: f32,
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
fn unit(x: f32) -> f32 {
    x.clamp(0., 1.)
}

impl Mouth {
    /// Pose landmarks keep consonants legible and define exact manual overrides.
    pub fn landmark(pose: Pose) -> Self {
        use Pose::*;
        // Opening, rounding, spread, upper/lower teeth, tongue, tip, lower lip, pressure.
        let [open, round, spread, upper, lower, tongue, tip, bite, press] = match pose {
            Rest => [0., 0., 0., 0., 0., 0., 0., 0., 0.],
            Closed => [0., 0., 0.2, 0., 0., 0., 0., 0., 1.],
            Other => [0.19, 0., 0.15, 0., 0., 0., 0., 0., 0.],
            Medium => [0.5, 0.04, 0.52, 0.27, 0., 0.19, 0., 0., 0.],
            Open => [1., 0.02, 0.6, 0.20, 0., 0.32, 0., 0., 0.],
            E => [0.33, 0., 1., 0.38, 0.23, 0., 0., 0., 0.],
            Clenched => [0.26, 0., 0.78, 0.45, 0.44, 0., 0., 0., 0.],
            Teeth => [0.3, 0., 0.18, 0.78, 0., 0., 0., 1., 0.],
            L => [0.65, 0.06, 0.41, 0.23, 0., 0.30, 1., 0., 0.],
            Rr => [0.54, 0.38, 0.28, 0.21, 0., 0.43, 0., 0., 0.],
            Hush => [0.44, 0.5, 0.34, 0.34, 0., 0., 0., 0., 0.],
            Uh => [0.72, 0.25, 0.36, 0.18, 0., 0.25, 0., 0., 0.],
            O => [0.95, 0.72, 0.3, 0., 0., 0.18, 0., 0., 0.],
            U => [0.66, 0.97, 0., 0., 0., 0., 0., 0., 0.],
            Pucker => [0.29, 1., 0., 0., 0., 0., 0., 0., 0.],
        };
        Self {
            open,
            round,
            spread,
            upper,
            lower,
            tongue,
            tip,
            bite,
            press,
            ah: f32::from(pose == Open),
            mid: f32::from(pose == Medium),
            soft: f32::from(pose == Uh),
            trill: f32::from(pose == Rr),
            grin: f32::from(pose == E),
            clench: f32::from(pose == Clenched),
        }
    }

    fn lerp(self, b: Self, t: f32) -> Self {
        Self {
            open: mix(self.open, b.open, t),
            round: mix(self.round, b.round, t),
            spread: mix(self.spread, b.spread, t),
            upper: mix(self.upper, b.upper, t),
            lower: mix(self.lower, b.lower, t),
            tongue: mix(self.tongue, b.tongue, t),
            tip: mix(self.tip, b.tip, t),
            bite: mix(self.bite, b.bite, t),
            press: mix(self.press, b.press, t),
            ah: mix(self.ah, b.ah, t),
            mid: mix(self.mid, b.mid, t),
            soft: mix(self.soft, b.soft, t),
            trill: mix(self.trill, b.trill, t),
            grin: mix(self.grin, b.grin, t),
            clench: mix(self.clench, b.clench, t),
        }
    }

    fn driven(pose: Pose, [jaw, round, close]: [f32; 3]) -> Self {
        let mut m = Self::landmark(pose);
        if m.open == 0. {
            return m;
        }
        // FV often has as much predicted closure as MBP. Preserve the teeth.
        let pressure = unit((close - 0.18) / 0.70) * (1. - m.bite);
        let jaw = unit((jaw - 0.04) / 0.78);
        let rounded = unit((round - 0.035) / 0.67);
        let weight = match pose {
            Pose::Teeth | Pose::L | Pose::Clenched => 0.23,
            Pose::Other | Pose::Medium | Pose::Open => 0.76,
            _ => 0.5,
        };
        m.open = mix(m.open, jaw, weight) * (1. - pressure * 0.83);
        m.round = mix(m.round, rounded, 0.47);
        m.spread = mix(m.spread, 0.25 + 0.5 * jaw, 0.4) * (1. - pressure * 0.5);
        m.press = pressure;
        m
    }

    /// Interpolate between the centres of network windows with a short symmetric
    /// smoothing kernel. Sampling by absolute time also works for random seeks.
    pub fn sample(
        curves: &[[f32; 3]],
        poses: &[Pose],
        time: f64,
        pose: Pose,
        manual: bool,
    ) -> Self {
        if manual || matches!(pose, Pose::Rest | Pose::Closed) {
            return Self::landmark(pose);
        }
        let t = (time * 50. - 0.5).max(0.);
        let at = |i: usize| {
            Self::driven(
                poses[i.min(poses.len() - 1)],
                curves[i.min(curves.len() - 1)],
            )
        };
        let smooth = |i: usize| at(i).lerp(at(i.saturating_sub(1)).lerp(at(i + 1), 0.5), 0.34);
        let i = t as usize;
        let mut m = smooth(i).lerp(smooth(i + 1), t.fract() as f32);
        // Keep short consonants visible even if they last only one sample.
        if matches!(pose, Pose::L | Pose::Teeth | Pose::Clenched | Pose::Hush) {
            m = m.lerp(Self::landmark(pose), 0.38);
        }
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn each_channel_changes_a_shape_without_switching_pose() {
        let base = Mouth::driven(Pose::Other, [0.3, 0., 0.]);
        assert!(Mouth::driven(Pose::Other, [0.7, 0., 0.]).open > base.open);
        assert!(Mouth::driven(Pose::Other, [0.3, 0.65, 0.]).round > base.round);
        assert!(Mouth::driven(Pose::Other, [0.3, 0., 0.9]).open < base.open);
        assert!(Mouth::driven(Pose::Teeth, [0.1, 0., 0.9]).upper > 0.6);
    }
    #[test]
    fn interpolates_at_frame_centres_and_honours_overrides() {
        let sample = |time, pose, manual| {
            Mouth::sample(
                &[[0.2, 0., 0.], [0.8, 0., 0.]],
                &[Pose::Open; 2],
                time,
                pose,
                manual,
            )
        };
        let a = sample(0.01, Pose::Open, false);
        let b = sample(0.02, Pose::Open, false);
        let c = sample(0.03, Pose::Open, false);
        assert!(a.open < b.open && b.open < c.open);
        assert_eq!(sample(0.01, Pose::Open, true), Mouth::landmark(Pose::Open));
        assert_eq!(sample(0.03, Pose::Closed, false).open, 0.);
        assert_eq!(sample(0.05, Pose::Rest, false).open, 0.);
        assert_eq!(sample(0.01, Pose::Open, false), a);
    }
}
