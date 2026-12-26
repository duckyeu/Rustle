//! What Rustle talks about: music, playlists and playback.
//!
//! Plain data and rules only. Nothing in this crate reads a file, opens a connection
//! or looks at the clock, so all of it can be tested with made-up songs.

pub mod engine;
mod music;
pub mod sound;
pub mod tuning;
mod uri;

pub use music::{
    Album, AlbumKind, AlbumRef, Artist, ArtistRef, Entry, Episode, Folder, Image, Length, Playable,
    Playlist, ReleaseDate, Show, Track,
};
pub use uri::{Kind, Uri, UriError};
