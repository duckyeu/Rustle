//! The window comes and goes in a whirl of wind. There is no side it comes from: ribbons
//! wind around the middle on both sides at once, the interface appears between them at its
//! place, and they are gone. Leaving is the same the other way around, and quicker.

use std::f32::consts::{PI, TAU};

use crate::LeafPose;
use crate::swoosh::scatter;

/// Ribbons: three next to each other, on opposite sides of the middle.
pub const STRANDS: usize = 6;
/// Leaves that the wind carries around.
pub const WHIRL_LEAVES: usize = 18;

/// Next to each other on each side.
const LANES: usize = 3;
/// How far a ribbon winds around the middle, in radians.
const SWEEP: f32 = 3.7;

/// One moment of it. Places are measured from the middle of the window, which reaches from
/// -1 to 1 in both directions.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Whirl {
    /// 0 while everything is dark, and 1 when the interface is there.
    part: f32,
}

/// A point on the middle line of a ribbon.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Strand {
    pub x: f32,
    pub y: f32,
    /// From the middle line to the edge, in parts of half the shorter side of the window.
    pub width: f32,
    pub opacity: f32,
}

impl Whirl {
    /// Seconds until the interface is there.
    pub const COMES: f32 = 0.90;
    /// Seconds until the window may close. Nobody wants to wait for that.
    pub const GOES: f32 = 0.45;

    /// `None` once it is over.
    pub fn coming(seconds: f32) -> Option<Self> {
        let part = (seconds / Self::COMES).max(0.0);
        (part < 1.0).then_some(Self { part })
    }

    /// Everything stays dark at the end.
    pub fn leaving(seconds: f32) -> Self {
        Self {
            part: 1.0 - (seconds / Self::GOES).clamp(0.0, 1.0),
        }
    }

    /// Size of the interface, which settles at its place.
    pub fn scale(&self) -> f32 {
        1.0 - 0.07 * (1.0 - self.part).powi(3)
    }

    /// How much of the interface the dark hides at a place, from 0 to 1.
    pub fn fog(&self, x: f32, y: f32) -> f32 {
        const STREAKS: f32 = 0.42;
        let clear = ((self.part - 0.04) / 0.66).clamp(0.0, 1.0);
        let far = x.hypot(y);
        // The wind clears it in streaks that wind around the middle, too. There, all of
        // them meet, so they are weaker.
        let streaks = STREAKS * smooth(far * 1.6);
        let turned = 2.0 * (y.atan2(x) - 2.2 * clear) - 2.4 * far;
        1.0 - smooth(clear * (1.0 + 2.0 * streaks) - streaks + streaks * turned.cos())
    }

    /// A point on a ribbon, from its tail at 0 to its head at 1.
    pub fn strand(&self, index: usize, along: f32) -> Strand {
        let (arm, lane) = ((index / LANES) as f32, (index % LANES) as f32);
        let late = 0.045 * lane;
        // The head runs ahead and the tail catches up with it.
        let head = smooth((self.part - late) / 0.66);
        let tail = smooth((self.part - late - 0.20) / 0.70);
        let turned = tail + (head - tail) * along;
        let angle = PI * arm + 0.9 + SWEEP * turned;
        let far = 0.46 + 0.42 * turned + 0.105 * lane;
        let long = smooth((head - tail) * 2.2);
        Strand {
            x: far * angle.cos(),
            y: far * angle.sin(),
            width: 0.062 * long * (PI * along).sin().max(0.0).powf(0.75),
            opacity: smooth(along * 1.8),
        }
    }

    pub fn leaf(&self, index: usize) -> LeafPose {
        let [a, b, c, d] = scatter(index);
        let turned = smooth((self.part - 0.12 * b) / 0.86);
        let angle = TAU * (index as f32 + a) / WHIRL_LEAVES as f32 + (1.6 + 1.8 * c) * turned;
        let far = 0.28 + 0.55 * d + 0.34 * turned;
        LeafPose {
            x: far * angle.cos(),
            y: far * angle.sin(),
            angle: angle + PI + (3.0 + 3.0 * b) * turned,
            size: 0.5 + 0.7 * c,
            opacity: (PI * turned).sin().max(0.0).powf(0.8),
        }
    }
}

fn smooth(amount: f32) -> f32 {
    let amount = amount.clamp(0.0, 1.0);
    amount * amount * (3.0 - 2.0 * amount)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places() -> impl Iterator<Item = (f32, f32)> {
        (0..=20).flat_map(|i| (0..=20).map(move |k| (i as f32 / 10.0 - 1.0, k as f32 / 10.0 - 1.0)))
    }

    #[test]
    fn begins_in_the_dark_and_ends_with_the_interface() {
        let first = Whirl::coming(0.0).unwrap();
        assert!(places().all(|(x, y)| first.fog(x, y) == 1.0));
        let last = Whirl::coming(Whirl::COMES * 0.999).unwrap();
        assert!(places().all(|(x, y)| last.fog(x, y) == 0.0));
        assert!((last.scale() - 1.0).abs() < 1e-3);
        for whirl in [first, last] {
            assert!((0..STRANDS).all(|i| whirl.strand(i, 0.5).width < 1e-3));
            assert!((0..WHIRL_LEAVES).all(|i| whirl.leaf(i).opacity < 0.02));
        }
        assert_eq!(Whirl::coming(Whirl::COMES), None);
    }

    #[test]
    fn leaving_is_the_same_backwards() {
        assert_eq!(Whirl::leaving(0.0).scale(), 1.0);
        assert!(places().all(|(x, y)| Whirl::leaving(0.0).fog(x, y) == 0.0));
        for late in [Whirl::GOES, 10.0] {
            assert!(
                places().all(|(x, y)| Whirl::leaving(late).fog(x, y) == 1.0),
                "stays dark"
            );
        }
        let halfway = Whirl::coming(Whirl::COMES / 2.0).unwrap();
        assert!((halfway.part - Whirl::leaving(Whirl::GOES / 2.0).part).abs() < 1e-6);
    }

    #[test]
    fn it_has_no_side_that_it_comes_from() {
        for step in 0..=50 {
            let whirl = Whirl {
                part: step as f32 / 50.0,
            };
            for (x, y) in places() {
                assert!(
                    (whirl.fog(x, y) - whirl.fog(-x, -y)).abs() < 1e-3,
                    "at {x}, {y}"
                );
            }
            for i in 0..LANES {
                let (one, other) = (whirl.strand(i, 0.6), whirl.strand(i + LANES, 0.6));
                assert!((one.x + other.x).abs() < 1e-3 && (one.y + other.y).abs() < 1e-3);
            }
        }
    }

    #[test]
    fn the_dark_only_ever_gets_thinner() {
        for (x, y) in places() {
            let mut last = 1.0;
            for step in 0..=100 {
                let fog = Whirl {
                    part: step as f32 / 100.0,
                }
                .fog(x, y);
                assert!((0.0..=1.0).contains(&fog));
                assert!(fog <= last + 0.06, "comes back at {x}, {y}");
                last = fog.min(last);
            }
        }
    }
}
