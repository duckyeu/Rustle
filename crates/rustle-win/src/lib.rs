//! Windows integration for Rustle.
//!
//! Everything here talks to Windows directly and knows nothing about the user
//! interface or the player: requests from the system come out as [`SystemEvent`]s.

pub mod autostart;
pub mod backdrop;
mod event;
pub mod host;
pub mod hotkey;
pub mod identity;
pub mod instance;
pub mod jumplist;
pub mod media;
pub mod notify;
mod registry;
pub mod secret;
pub mod taskbar;

pub use event::{EventSink, SystemEvent};
