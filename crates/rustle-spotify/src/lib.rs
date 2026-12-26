//! Sign-in and the listener's Spotify library for Rustle.
//!
//! The library only changes through a [`Change`]. All work happens on threads of its
//! own, and results arrive as [`News`], so the interface never waits.

mod convert;
mod covers;
mod edits;
mod lyrics;
mod pictures;
mod reader;
mod signin;
mod stats;
mod together;

use std::path::PathBuf;
use std::sync::Arc;

pub use pictures::{SIDE as PICTURE_SIDE, read_picture};
use rustle_core::tuning::Tuning;
use rustle_core::{AlbumRef, Artist, Image, Playlist, Track, Uri};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

/// Something that has a page of its own.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Source {
    Liked,
    Item(Uri),
    Search(String),
    /// Songs that go well with this one, chosen by Spotify.
    Radio(Uri),
    /// Every song on the albums and singles of an artist.
    Songs(Uri),
    /// Put together by the app itself. The library never answers for it.
    Mix(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Account {
    SignedOut,
    /// Waiting for the listener in the browser.
    InBrowser,
    Connecting,
    Online,
    /// Spotify cannot be reached, with the reason as a sentence. The saved sign-in is fine,
    /// so trying again later is enough.
    Offline(Arc<str>),
    /// The sign-in did not work, with the reason as a sentence.
    Failed(Arc<str>),
}

/// The part of a page above the songs.
#[derive(Debug, Clone, Default)]
pub struct Head {
    pub title: String,
    pub subtitle: String,
    pub images: Arc<[Image]>,
    /// How many songs there will be in total, as far as it is known.
    pub total: usize,
}

/// Whose library this is, and what everybody can see about that person.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub name: String,
    pub images: Arc<[Image]>,
    /// Leads to the profile on the web.
    pub link: String,
    pub followers: Option<u64>,
    pub following: Option<u64>,
    /// How many playlists are on it, and the first of them.
    pub total: Option<u64>,
    pub playlists: Vec<Listed>,
    /// Heard lately, unless the listener keeps that private.
    pub recent: Vec<Artist>,
    /// The artists among those the listener follows.
    pub artists: Vec<Artist>,
    /// Spotify does not let every account change its picture.
    pub is_fixed: bool,
}

/// A playlist on a profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Listed {
    pub uri: Uri,
    pub name: Arc<str>,
    pub images: Arc<[Image]>,
    pub followers: u64,
}

/// How many people listen to an artist.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Reach {
    pub monthly: Option<u64>,
    pub followers: Option<u64>,
    /// Among all artists. Spotify only ranks the first few hundred.
    pub rank: Option<u64>,
}

/// Something the listener wants to change in the library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// Adds a song to the liked ones or an album to the saved ones, or takes it out.
    Like(Uri, bool),
    Create {
        name: String,
        songs: Vec<Uri>,
    },
    /// Adds songs at the end. Those that are there already only if `twice` is set.
    Add {
        playlist: Uri,
        songs: Vec<Uri>,
        twice: bool,
    },
    /// If a song is there more than once, `copy` counts which one is meant, from 0.
    Remove {
        playlist: Uri,
        song: Uri,
        copy: usize,
    },
    /// Puts a song right behind another one, or at the top without one. Both are named
    /// with the number of their copy.
    Move {
        playlist: Uri,
        song: (Uri, usize),
        after: Option<(Uri, usize)>,
    },
    Rename {
        playlist: Uri,
        name: String,
    },
    /// Gives a playlist a picture of its own, from a file on this PC.
    Picture {
        playlist: Uri,
        file: PathBuf,
    },
    /// Whether a playlist is in the library. One's own are deleted this way.
    Keep {
        playlist: Uri,
        keep: bool,
    },
    /// Gives the listener a new picture, or none. It stays on this PC under the address
    /// that comes with it, because Spotify takes a while to hand out its own.
    Portrait(Option<(Arc<str>, Cover)>),
}

/// People who hear the same music at the same time. Spotify calls it a Jam.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub id: Arc<str>,
    /// Whether the listener is the host, or a guest of somebody else.
    pub host: bool,
    /// Lets others in.
    pub link: Option<Arc<str>>,
    /// The host comes first.
    pub members: Vec<Member>,
    /// How many people fit in.
    pub most: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub id: Arc<str>,
    pub name: Arc<str>,
    pub images: Arc<[Image]>,
    pub host: bool,
    pub you: bool,
}

/// What to do about listening together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Together {
    /// Finds out whether there is a group, and who is in it.
    Look,
    Start,
    /// With the link of a friend.
    Join(String),
    /// Ends the group if it is the listener's own.
    Leave,
    /// Sends somebody away.
    Remove(Arc<str>),
    /// Adds a song to the ones that wait for everybody.
    Add(Uri),
}

/// Whether a text contains an invitation to listen together.
pub fn is_invite(text: &str) -> bool {
    together::invite(text).is_some()
}

/// How far back Spotify looks for the favourites of a listener.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Span {
    /// About four weeks.
    Weeks,
    /// About half a year.
    Months,
    Years,
}

/// What the listener played most on Spotify, on any device.
#[derive(Debug, Clone, Default)]
pub struct Favourites {
    pub songs: Vec<Track>,
    pub artists: Vec<Artist>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Done,
    /// The address of the new picture.
    Pictured(Arc<str>),
    Created(Uri),
    /// Nothing was added, because all of it is in the playlist already.
    Already,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LyricLine {
    /// Milliseconds from the start of the song.
    pub at: u32,
    /// Empty while nobody sings.
    pub text: Arc<str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lyrics {
    pub lines: Vec<LyricLine>,
    /// Whether it is known when each line is sung.
    pub synced: bool,
    /// Who provides them.
    pub by: Arc<str>,
}

#[derive(Debug, Clone)]
pub enum News {
    Account(Account),
    Profile(Result<Profile, Arc<str>>),
    Playlists(Vec<Playlist>),
    Head(Source, Head),
    /// More songs for a page, in order, after those that came before.
    Songs(Source, Vec<Track>),
    Albums(Source, Vec<Arc<AlbumRef>>),
    /// Artists similar to the one on the page.
    Artists(Source, Vec<Artist>),
    Reach(Source, Reach),
    /// How often songs have been played on Spotify.
    Plays(Vec<(Uri, u64)>),
    /// Whether Spotify stored the sound settings for this player.
    Tuned(bool),
    /// The latest albums and singles by the artists asked about, newest first.
    Releases(Vec<Arc<AlbumRef>>),
    /// Artists similar to several that were asked about.
    Similar(Vec<Artist>),
    /// The albums the listener has saved, newest first.
    Saved(Result<Vec<Arc<AlbumRef>>, Arc<str>>),
    /// When the liked songs were added, in seconds since 1970.
    Added(Vec<(Uri, i64)>),
    Favourites(Span, Result<Favourites, Arc<str>>),
    /// The songs that were asked about, and those of them that Spotify knows.
    Named(Vec<Uri>, Vec<Track>),
    /// The group after a request. Adding a song is answered without it.
    Together(Together, Result<Option<Group>, Arc<str>>),
    /// What became of a change, or why it did not work.
    Changed(Change, Result<Outcome, Arc<str>>),
    /// `None` if there are no lyrics for the song.
    Lyrics(Uri, Result<Option<Lyrics>, Arc<str>>),
    /// Everything there is has arrived.
    Complete(Source),
    Failed(Source, Arc<str>),
    /// Straight RGBA pixels, or `None` if there is no usable picture at the address.
    Cover(Arc<str>, Option<Cover>),
}

#[derive(Clone, PartialEq, Eq)]
pub struct Cover {
    pub width: u32,
    pub height: u32,
    pub rgba: Arc<[u8]>,
}

impl std::fmt::Debug for Cover {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Cover({} x {})", self.width, self.height)
    }
}

pub(crate) enum Ask {
    SignIn,
    SignOut,
    Reconnect,
    Playlists,
    Profile,
    Open(Source),
    Discover(Vec<Uri>),
    Tune(String, Tuning),
    Change(Change),
    Lyrics(Uri),
    Favourites(Span),
    Songs(Vec<Uri>),
    Together(Together, String),
}

/// Receives news on a background thread, so it must not block.
pub type NewsSink = Arc<dyn Fn(News) + Send + Sync>;

/// The connection to the listener's library. Ends when dropped.
pub struct Library {
    asks: UnboundedSender<Ask>,
    /// These do not wait behind the others, because most of them are on this PC already.
    covers: UnboundedSender<Arc<str>>,
}

impl Library {
    /// `folder` keeps the encrypted sign-in and the covers. Connects right away if the
    /// listener signed in before.
    pub fn start(folder: PathBuf, sink: NewsSink) -> std::io::Result<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(3).enable_all().build()?;
        let (asks, inbox) = unbounded_channel();
        let (covers, wanted) = unbounded_channel();
        std::thread::Builder::new().name("library".into()).spawn(move || {
            runtime.block_on(reader::run(folder, inbox, wanted, sink));
            // The browser sign-in may still be waiting; it must not hold up the exit.
            runtime.shutdown_background();
        })?;
        let library = Self { asks, covers };
        library.ask(Ask::Reconnect);
        Ok(library)
    }

    fn ask(&self, ask: Ask) {
        // Fails only if the thread has ended, when there is nobody left to answer.
        let _ = self.asks.send(ask);
    }

    /// Opens the browser. Rustle never sees the password.
    pub fn sign_in(&self) {
        self.ask(Ask::SignIn);
    }

    /// Forgets the saved sign-in.
    pub fn sign_out(&self) {
        self.ask(Ask::SignOut);
    }

    pub fn reconnect(&self) {
        self.ask(Ask::Reconnect);
    }

    pub fn playlists(&self) {
        self.ask(Ask::Playlists);
    }

    /// Reads the listener's profile again. Comes with the playlists, too.
    pub fn profile(&self) {
        self.ask(Ask::Profile);
    }

    pub fn open(&self, source: Source) {
        self.ask(Ask::Open(source));
    }

    /// Looks for new releases by these artists, and for artists like them.
    pub fn discover(&self, artists: Vec<Uri>) {
        self.ask(Ask::Discover(artists));
    }

    /// Stores the sound settings with Spotify, for the player with this id only.
    /// Always answered with [`News::Tuned`].
    pub fn tune(&self, device: String, tuning: Tuning) {
        self.ask(Ask::Tune(device, tuning));
    }

    /// Changes happen one after the other. Each is answered with [`News::Changed`].
    pub fn change(&self, change: Change) {
        self.ask(Ask::Change(change));
    }

    pub fn lyrics(&self, song: Uri) {
        self.ask(Ask::Lyrics(song));
    }

    pub fn cover(&self, url: Arc<str>) {
        let _ = self.covers.send(url);
    }

    pub fn favourites(&self, span: Span) {
        self.ask(Ask::Favourites(span));
    }

    /// Looks up some songs. Always answered with [`News::Named`].
    pub fn songs(&self, songs: Vec<Uri>) {
        self.ask(Ask::Songs(songs));
    }

    /// Requests are answered one after the other, with [`News::Together`]. `device` is the
    /// player on this computer.
    pub fn together(&self, ask: Together, device: String) {
        self.ask(Ask::Together(ask, device));
    }
}
