//! Movement for Rustle's interface, independent of how it is drawn.
//!
//! Everything is computed from the time alone, so an animation looks the same at 60
//! and at 240 frames per second. Times are seconds on any steady clock.

mod spring;
mod swoosh;
mod whirl;

pub use spring::{Motion, Spring};
pub use swoosh::{Backdrop, GUST_LEAVES, Item, LeafPose, RIBBONS, Swoosh, SwooshFrame};
pub use whirl::{STRANDS, Strand, WHIRL_LEAVES, Whirl};
