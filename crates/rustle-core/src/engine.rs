//! What the rest of the app may expect from whatever makes the sound.
//!
//! Engines come and go: Spotify's official headless player, another device controlled
//! from here, or a silent one for demos and tests. Nothing outside an engine depends on
//! which one is running. The app owns the queue and only tells the engine what is next.

use std::sync::Arc;
use std::time::Duration;

use crate::Uri;
use crate::tuning::Tuning;

/// What an engine can do. The interface hides what is missing instead of showing
/// controls that do nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Capabilities {
    pub volume: bool,
    pub seek: bool,
    /// Can stop exactly between two songs, which the DJ needs in order to speak.
    pub breaks: bool,
    /// Runs on this computer, as opposed to a phone or a speaker elsewhere.
    pub local: bool,
}

/// Who leads the music while several people listen together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Role {
    /// Nobody else is there: the app alone decides what comes next.
    #[default]
    Alone,
    /// Others hear what plays here, and may add songs and skip them.
    Host,
    /// Follows the music of somebody else.
    Guest,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Play this now, followed by `next` without a gap if the engine can do that.
    Load {
        item: Uri,
        position: Duration,
        playing: bool,
        next: Option<Uri>,
    },
    /// Replaces what follows the current item.
    SetNext(Option<Uri>),
    /// What a song is called. Spotify sometimes plays the same song from another release,
    /// under another address, and then only the names tell that it is the right one.
    Name {
        item: Uri,
        title: Arc<str>,
        artist: Arc<str>,
    },
    Play,
    Pause,
    Seek(Duration),
    /// From 0 to 1, as the listener sees it on the slider.
    SetVolume(f32),
    /// Pause at the end of the current item instead of going on to the next.
    HoldAfterCurrent(bool),
    /// Changes the sound. The music may stop for a moment.
    Tune(Tuning),
    /// Becomes the player that Spotify uses for the account.
    Activate,
    /// From now on others listen too, or no longer. What waits then belongs to all of
    /// them and is reported as [`Event::Coming`].
    Share(Role),
    /// To the next song that waits for everybody, or back. Only while others listen too.
    Skip {
        forward: bool,
    },
    /// Puts a song behind those that wait for everybody. Only while others listen too.
    Enqueue(Uri),
    Stop,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Ready(Capabilities),
    /// The engine moved on to this item, whoever asked for it.
    Started(Uri),
    /// How long the item that just started is.
    Length(Duration),
    /// The truth about the position. Between two of these the app counts on by itself.
    Position {
        position: Duration,
        playing: bool,
    },
    /// The item ended and nothing follows, or a break was requested.
    Finished(Uri),
    Volume(f32),
    /// For the quality display, such as "Lossless, 24-bit".
    Quality(Arc<str>),
    /// The songs that wait for everybody who listens together, the next one first.
    Coming(Vec<Uri>),
    Problem(Problem),
}

/// Why nothing is playing. Each one has its own explanation and next step on screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Problem {
    /// This item cannot be played. Others may work. The engine is silent or about to be, and
    /// waits for the next command.
    Unavailable(Uri),
    /// The engine is not installed or not paired yet.
    NeedsSetup,
    /// The engine is too old to be accepted.
    NeedsUpdate,
    NeedsPremium,
    /// The connection is down. The engine keeps trying.
    Offline,
    /// The engine stopped by itself and is being restarted.
    Crashed {
        attempts: u32,
    },
    Other(Arc<str>),
}

pub trait Engine: Send {
    /// Never blocks. Results arrive as [`Event`]s.
    fn send(&self, command: Command);
}

/// Receives events on a background thread, so it must not block.
pub type EventSink = Arc<dyn Fn(Event) + Send + Sync>;
