//! The DJ entrance: a gust of wind rises from the DJ button, sweeps across the window
//! and leaves the DJ stage behind. Closing it lets the gust fall back into the button.
//!
//! Every part is a function of one spring, so pressing the button again halfway simply
//! turns the whole scene around.

use std::f32::consts::{PI, TAU};

use crate::{Motion, Spring};

/// Bands of color that run ahead of the stage. Higher numbers are further ahead.
pub const RIBBONS: usize = 3;
/// Loose leaves carried by the gust.
pub const GUST_LEAVES: usize = 14;

/// How much later the far side of the window follows the side with the button.
const SPREAD: f32 = 0.85;
/// How far the crest travels sideways while it rises. This is what makes the edge
/// sweep in an arc instead of rising like a shutter.
const DRIFT: f32 = 0.42;
/// How much gentler the slope behind the crest is than the one in front of it.
const TAIL: f32 = 0.66;

#[derive(Debug, Clone)]
pub struct Swoosh {
    motion: Motion,
    /// Where the button is, from 0 (left edge of the window) to 1 (right edge).
    origin: f32,
    reduced: bool,
}

impl Default for Swoosh {
    fn default() -> Self {
        Self {
            motion: Motion::resting(0.0),
            origin: 0.5,
            reduced: false,
        }
    }
}

impl Swoosh {
    pub fn is_open(&self) -> bool {
        self.motion.target() > 0.5
    }

    /// Opens or closes the stage. `reduced` replaces the movement with a short fade,
    /// for people who have turned animations off in Windows.
    pub fn set_open(&mut self, now: f64, open: bool, origin: f32, reduced: bool) {
        // Moving the origin of a gust that is already visible would make it jump.
        if self.motion.value(now) < 0.001 {
            self.origin = origin.clamp(0.0, 1.0);
        }
        self.reduced = reduced;
        let spring = match (reduced, open) {
            (true, _) => Spring::new(0.18, 0.0),
            (false, true) => Spring::new(0.80, 0.14),
            // Leaving is quicker than arriving: the listener has already decided.
            (false, false) => Spring::new(0.50, 0.0),
        };
        self.motion.go(now, if open { 1.0 } else { 0.0 }, spring);
    }

    pub fn is_moving(&self, now: f64) -> bool {
        self.motion.is_moving(now)
    }

    pub fn frame(&self, now: f64) -> SwooshFrame {
        SwooshFrame {
            progress: self.motion.value(now).max(0.0),
            origin: self.origin,
            reduced: self.reduced,
        }
    }
}

/// The page behind the stage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Backdrop {
    pub scale: f32,
    /// How much it is darkened, from 0 to 1.
    pub dim: f32,
}

/// A line of text or a control on the stage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Item {
    pub opacity: f32,
    /// How far below its place it still is, from 1 (start) to 0 (arrived). Slightly
    /// negative while it settles.
    pub offset: f32,
}

/// Positions are fractions of the stage, with `y` = 0 at its bottom and 1 at its top.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LeafPose {
    pub x: f32,
    pub y: f32,
    /// Radians, clockwise from upright.
    pub angle: f32,
    /// 1 is the normal size.
    pub size: f32,
    pub opacity: f32,
}

/// One moment of the animation.
#[derive(Debug, Clone, Copy)]
pub struct SwooshFrame {
    /// 0 is closed and 1 is open. Goes slightly past 1 while the stage settles.
    progress: f32,
    origin: f32,
    reduced: bool,
}

impl SwooshFrame {
    pub fn is_visible(&self) -> bool {
        self.progress > 0.001
    }

    /// Opacity of the whole stage. Only changes when motion is reduced.
    pub fn opacity(&self) -> f32 {
        if self.reduced {
            self.progress.min(1.0)
        } else {
            1.0
        }
    }

    /// Height of the stage's edge at `x`, from 0 (player bar) to 1 (top of the window).
    pub fn edge(&self, x: f32) -> f32 {
        if self.reduced {
            1.0
        } else {
            self.wave(self.progress, x)
        }
    }

    /// Height of a ribbon's front at `x`. At rest all ribbons hide behind the edge.
    pub fn ribbon(&self, index: usize, x: f32) -> f32 {
        if self.reduced {
            return 1.0;
        }
        let gust = self.gust();
        let step = (index + 1) as f32;
        let ripple = (TAU * (1.3 * x - 1.1 * self.progress + 0.21 * step)).sin();
        // The ripple stays smaller than the distance between two ribbons, so they
        // never cross.
        let lead = gust * (0.045 * step + 0.010 * ripple);
        self.wave(self.progress + lead, x).max(self.edge(x))
    }

    pub fn backdrop(&self) -> Backdrop {
        let amount = smooth(self.progress);
        let scale = if self.reduced {
            1.0
        } else {
            1.0 - 0.045 * amount
        };
        Backdrop {
            scale,
            dim: 0.55 * amount,
        }
    }

    /// Content arrives one after another, once there is a stage to stand on. The first
    /// eight items, 0 to 7, have all arrived when the stage is open.
    pub fn item(&self, index: usize) -> Item {
        if self.reduced {
            return Item {
                opacity: 1.0,
                offset: 0.0,
            };
        }
        let arrived = smooth((self.progress - 0.46 - 0.04 * index as f32) / 0.26);
        Item {
            opacity: arrived,
            offset: 1.0 - arrived - self.settling(),
        }
    }

    /// Leaves that ride just ahead of the edge and are gone when the air is still.
    pub fn gust_leaf(&self, index: usize) -> LeafPose {
        let [a, b, c, d] = scatter(index);
        let gust = if self.reduced { 0.0 } else { self.gust() };
        let along = smooth(self.progress * 1.5);
        let x = self.origin + (0.04 + 0.92 * a - self.origin) * along;
        LeafPose {
            x: x + 0.025 * (TAU * (self.progress * 1.5 + b)).sin(),
            y: self.wave(self.progress, x) + gust * (0.11 + 0.24 * b),
            angle: 0.9 * self.wind() + (c - 0.5) * 2.2 + self.progress * (2.0 + 3.0 * d),
            size: 0.55 + 0.7 * c,
            opacity: gust.powf(0.7),
        }
    }

    /// The three leaves of the Rustle mark, which land on the stage and then become
    /// the DJ's voice meter. `y` is relative to where they belong.
    pub fn mark_leaf(&self, index: usize) -> LeafPose {
        let start = 0.42 + 0.07 * index as f32;
        let arrived = if self.reduced {
            1.0
        } else {
            smooth((self.progress - start) / 0.42)
        };
        let still_to_go = 1.0 - arrived;
        LeafPose {
            x: still_to_go * 0.10 * -self.wind(),
            y: still_to_go * -0.30 + self.settling() * (1.0 + index as f32),
            angle: still_to_go * 1.3 * self.wind(),
            size: 0.6 + 0.4 * arrived,
            opacity: arrived.min(1.0),
        }
    }

    /// Strength of the glow around the button and the crest.
    pub fn glow(&self) -> f32 {
        if self.reduced { 0.0 } else { self.gust() }
    }

    /// 0 while everything is still, 1 in the middle of the sweep.
    fn gust(&self) -> f32 {
        (PI * self.progress.clamp(0.0, 1.0)).sin().max(0.0)
    }

    /// How far the spring has swung past its target.
    fn settling(&self) -> f32 {
        if self.reduced {
            0.0
        } else {
            (self.progress - 1.0).max(0.0)
        }
    }

    /// The gust always blows towards the wider side of the window.
    fn wind(&self) -> f32 {
        if self.origin > 0.5 { -1.0 } else { 1.0 }
    }

    fn wave(&self, progress: f32, x: f32) -> f32 {
        let crest = (self.origin + self.wind() * DRIFT * progress).clamp(0.0, 1.0);
        let ahead = (x - crest) * self.wind();
        let slope = if ahead > 0.0 { 1.0 } else { TAIL };
        let lag = slope * rounded(ahead.abs()) / rounded(crest.max(1.0 - crest));
        smooth(progress * (1.0 + SPREAD) - SPREAD * lag)
    }
}

/// Like the distance itself, but without the sharp corner at zero.
fn rounded(distance: f32) -> f32 {
    const CORNER: f32 = 0.16;
    distance.hypot(CORNER) - CORNER
}

fn smooth(amount: f32) -> f32 {
    let amount = amount.clamp(0.0, 1.0);
    amount * amount * (3.0 - 2.0 * amount)
}

/// Four numbers from 0 to 1 that look random but are the same every time.
pub(crate) fn scatter(index: usize) -> [f32; 4] {
    let mut state = (index as u32 + 1).wrapping_mul(0x9E37_79B9);
    std::array::from_fn(|_| {
        state ^= state >> 15;
        state = state.wrapping_mul(0x2C1B_3C6D);
        state ^= state >> 12;
        state = state.wrapping_mul(0x297A_2D39);
        state ^= state >> 15;
        (state >> 8) as f32 / (1 << 24) as f32
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORIGINS: [f32; 5] = [0.0, 0.3, 0.5, 0.72, 1.0];

    fn across() -> impl Iterator<Item = f32> {
        (0..=40).map(|i| i as f32 / 40.0)
    }

    fn at(progress: f32, origin: f32) -> SwooshFrame {
        SwooshFrame {
            progress,
            origin,
            reduced: false,
        }
    }

    #[test]
    fn closed_shows_nothing_and_open_covers_everything() {
        for origin in ORIGINS {
            for x in across() {
                assert_eq!(at(0.0, origin).edge(x), 0.0);
                assert!((at(1.0, origin).edge(x) - 1.0).abs() < 1e-4);
                for ribbon in 0..RIBBONS {
                    assert_eq!(at(0.0, origin).ribbon(ribbon, x), 0.0);
                    assert!((at(1.0, origin).ribbon(ribbon, x) - 1.0).abs() < 1e-4);
                }
            }
            for leaf in 0..GUST_LEAVES {
                assert!(at(0.0, origin).gust_leaf(leaf).opacity < 1e-3);
                assert!(at(1.0, origin).gust_leaf(leaf).opacity < 1e-3);
            }
        }
    }

    #[test]
    fn the_edge_only_ever_rises_while_opening() {
        for origin in ORIGINS {
            for x in across() {
                let mut last = 0.0;
                for step in 0..=200 {
                    let edge = at(step as f32 / 200.0, origin).edge(x);
                    assert!(edge >= last - 1e-4, "falls at x {x}, origin {origin}");
                    last = edge;
                }
            }
        }
    }

    #[test]
    fn ribbons_keep_their_order() {
        for origin in ORIGINS {
            for step in 0..=100 {
                let frame = at(step as f32 / 100.0, origin);
                for x in across() {
                    let mut last = frame.edge(x);
                    for ribbon in 0..RIBBONS {
                        let height = frame.ribbon(ribbon, x);
                        assert!(height >= last - 1e-4 && height <= 1.0);
                        last = height;
                    }
                }
            }
        }
    }

    #[test]
    fn it_starts_at_the_button() {
        for origin in ORIGINS {
            let frame = at(0.12, origin);
            let highest = across().map(|x| frame.edge(x)).fold(0.0, f32::max);
            assert!(frame.edge(origin) > 0.6 * highest);
            assert_eq!(frame.edge(if origin > 0.5 { 0.0 } else { 1.0 }), 0.0);
        }
    }

    #[test]
    fn finishes_quickly_and_then_stays_still() {
        let mut swoosh = Swoosh::default();
        assert!(!swoosh.is_moving(0.0));
        swoosh.set_open(1.0, true, 0.7, false);
        assert!(swoosh.is_open() && swoosh.is_moving(1.1));
        assert!(!swoosh.is_moving(2.4), "still moving after 1.4 s");
        swoosh.set_open(3.0, false, 0.7, false);
        assert!(!swoosh.is_moving(4.0) && !swoosh.frame(4.0).is_visible());
    }

    #[test]
    fn a_second_press_midway_turns_it_around_without_a_jump() {
        let mut swoosh = Swoosh::default();
        swoosh.set_open(0.0, true, 0.7, false);
        let before = swoosh.frame(0.2);
        // The button may have moved, for example because the window was resized.
        swoosh.set_open(0.2, false, 0.1, false);
        let after = swoosh.frame(0.2);
        for x in across() {
            assert!((before.edge(x) - after.edge(x)).abs() < 1e-4);
        }
        assert!(!swoosh.frame(2.0).is_visible());
    }

    #[test]
    fn reduced_motion_only_fades() {
        let mut swoosh = Swoosh::default();
        swoosh.set_open(0.0, true, 0.7, true);
        let frame = swoosh.frame(0.05);
        assert!(frame.opacity() > 0.0 && frame.opacity() < 1.0);
        assert!(across().all(|x| frame.edge(x) == 1.0 && frame.ribbon(2, x) == 1.0));
        assert_eq!(frame.backdrop().scale, 1.0);
        assert_eq!(
            frame.item(5),
            Item {
                opacity: 1.0,
                offset: 0.0
            }
        );
        assert_eq!(frame.gust_leaf(0).opacity, 0.0);
        assert!(!swoosh.is_moving(0.6));
    }

    #[test]
    fn everything_has_arrived_when_the_stage_is_open() {
        let mut swoosh = Swoosh::default();
        swoosh.set_open(0.0, true, 0.8, false);
        let frame = swoosh.frame(10.0);
        for index in 0..8 {
            assert!(frame.item(index).opacity > 0.999, "item {index}");
            assert!(frame.item(index).offset.abs() < 0.01, "item {index}");
        }
    }
}
