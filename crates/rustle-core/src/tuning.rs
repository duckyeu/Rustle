//! How the listener wants the music to sound.

use serde::{Deserialize, Serialize};

/// The middle of each equalizer band, from low to high.
pub const BANDS: [&str; 6] = ["60 Hz", "150 Hz", "400 Hz", "1 kHz", "2.4 kHz", "15 kHz"];
/// As far as a band goes up or down, in decibels.
pub const MOST_GAIN: f32 = 12.0;
/// The longest time two songs overlap, in seconds.
pub const MOST_CROSSFADE: u8 = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Quality {
    /// Spotify decides, depending on the connection.
    #[default]
    Auto,
    Normal,
    High,
    VeryHigh,
    Lossless,
}

/// How loud songs are made if they all play at the same loudness.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Loudness {
    Quiet,
    Normal,
    #[default]
    Loud,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tuning {
    pub quality: Quality,
    /// Evens out quiet and loud songs.
    pub same_loudness: bool,
    pub loudness: Loudness,
    pub equalizer: bool,
    /// Decibels, in the order of [`BANDS`].
    pub bands: [f32; 6],
    /// Seconds in which one song turns into the next. 0 is off.
    pub crossfade: u8,
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            quality: Quality::Auto,
            same_loudness: true,
            loudness: Loudness::Loud,
            equalizer: false,
            bands: [0.0; 6],
            crossfade: 0,
        }
    }
}

impl Tuning {
    /// Milliseconds that two songs overlap.
    pub fn overlap(&self) -> u64 {
        u64::from(self.crossfade.min(MOST_CROSSFADE)) * 1000
    }

    /// The bands within their limits. A settings file can contain anything.
    pub fn gains(&self) -> [f32; 6] {
        self.bands.map(|gain| {
            if gain.is_finite() {
                gain.clamp(-MOST_GAIN, MOST_GAIN)
            } else {
                0.0
            }
        })
    }
}
