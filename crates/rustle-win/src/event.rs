//! One vocabulary for everything Windows can ask the player to do.

use std::sync::Arc;
use std::time::Duration;

/// A request from outside the main window. Media keys, the volume flyout, taskbar
/// buttons, the tray icon and global hotkeys all end up here, so the player only
/// has to understand one set of commands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SystemEvent {
    Play,
    Pause,
    PlayPause,
    Next,
    Previous,
    Stop,
    /// Absolute position, from the seek bar in the Windows media flyout.
    SeekTo(Duration),
    VolumeUp,
    VolumeDown,
    ToggleLike,
    ToggleMiniPlayer,
    StartDj,
    ShowWindow,
    Quit,
    /// Rustle was started again while already running, with these arguments.
    /// They come from another process: treat them as untrusted input.
    Launched(Vec<String>),
}

/// Receives events. Called on a background thread, so it must not block.
pub type EventSink = Arc<dyn Fn(SystemEvent) + Send + Sync>;
