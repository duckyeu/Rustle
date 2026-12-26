//! How songs reach Rustle's own player.
//!
//! The player turns bytes into sound and does not know where they come from. A
//! [`Loader`] finds the bytes: one for Spotify, one for the listener's own files, and
//! one with made-up tones for tests.

use std::fmt;
use std::io::{Read, Seek};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::Uri;

pub trait Loader: Send + Sync {
    /// Blocks until the beginning of the item can be read, so it is only called on
    /// background threads. Two items may be opened at the same time: the one to play and
    /// the one after it.
    fn open(&self, item: Uri, cancel: &Cancel) -> Result<Opened, LoadError>;
}

/// An item that is ready to be decoded.
pub struct Opened {
    pub stream: Box<dyn Stream>,
    pub loudness: Option<Loudness>,
    /// For the quality display, such as "320 kbit/s".
    pub quality: Arc<str>,
}

impl fmt::Debug for Opened {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Opened")
            .field("loudness", &self.loudness)
            .field("quality", &self.quality)
            .finish_non_exhaustive()
    }
}

/// Encoded sound, readable from any position.
///
/// Reading may block while data is on its way. Once the [`Cancel`] given to
/// [`Loader::open`] is triggered, it must fail soon with `ErrorKind::ConnectionAborted`.
/// `Interrupted` would be wrong, because the standard library tries again when it sees it.
pub trait Stream: Read + Seek + Send {}

impl<T: Read + Seek + Send> Stream for T {}

/// Tells work in the background that its result is no longer needed, for example because
/// the listener has skipped the song.
#[derive(Debug, Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

/// How loud an item was made, so that songs can be played equally loud.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Loudness {
    /// Decibels to add so that the item plays at -14 LUFS.
    pub track_gain: f32,
    /// The loudest sample, where 1 is full scale.
    pub track_peak: f32,
    /// The same for the whole album, which keeps its quiet songs quieter than its loud ones.
    pub album_gain: f32,
    pub album_peak: f32,
}

/// Why an item could not be opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LoadError {
    /// This item cannot be played here. Others may work.
    Unavailable,
    /// Spotify does not unlock songs for this account in Rustle's player. Trying one song
    /// after another would not help, so the player must stop.
    Refused,
    /// Too many songs were opened in a short time. It works again after a pause.
    TooFast,
    NeedsPremium,
    SignedOut,
    Offline,
    Cancelled,
    Other(Arc<str>),
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unavailable => "This one cannot be played here.",
            Self::Refused => "Spotify does not unlock songs for this account in Rustle's player.",
            Self::TooFast => "Too many songs were opened in a short time. Please wait a moment.",
            Self::NeedsPremium => "Playing music needs Spotify Premium.",
            Self::SignedOut => "Please sign in again.",
            Self::Offline => "There is no connection to Spotify.",
            Self::Cancelled => "This is no longer needed.",
            Self::Other(what) => what,
        })
    }
}

impl std::error::Error for LoadError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelling_reaches_every_copy() {
        let mine = Cancel::default();
        let theirs = mine.clone();
        let other_song = Cancel::default();
        std::thread::spawn(move || theirs.cancel()).join().unwrap();
        assert!(mine.is_cancelled());
        assert!(!other_song.is_cancelled());
    }

    #[test]
    fn anything_readable_can_be_played() {
        let opened = Opened {
            stream: Box::new(std::io::Cursor::new(vec![1, 2, 3])),
            loudness: None,
            quality: "test".into(),
        };
        let mut bytes = Vec::new();
        { opened }.stream.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, [1, 2, 3]);
    }
}
