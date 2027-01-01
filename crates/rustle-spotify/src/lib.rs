//! Sign-in and the listener's Spotify library for Rustle.
//!
//! The library only changes through a [`Change`]. All work happens on threads of its
//! own, and results arrive as [`News`], so the interface never waits.

mod convert;
mod covers;
mod dj;
mod edits;
mod lyrics;
mod pictures;
mod reader;
mod signin;
mod stats;
mod together;

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

pub use dj::{DjSet, Pick, Talk};
pub use pictures::{PORTRAIT_SIDE, read_picture};
use rustle_core::tuning::Tuning;
use rustle_core::{AlbumRef, Artist, Image, Playlist, Track, Uri};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

use crate::reader::encoded;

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

/// Somebody who can be followed.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Who {
    Artist(Uri),
    /// Known by the name of the account, which is rarely the one that people see.
    Person(Arc<str>),
}

impl Who {
    /// The public web page, for "Copy link".
    pub fn web_url(&self) -> String {
        match self {
            Self::Artist(uri) => uri.web_url(),
            Self::Person(account) => format!("https://open.spotify.com/user/{}", encoded(account)),
        }
    }
}

/// An entry in a list of followers, or of those who are followed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Someone {
    pub who: Who,
    pub name: Arc<str>,
    pub images: Arc<[Image]>,
    pub followers: u64,
}

/// The two lists of people on a profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    Followers,
    Following,
}

/// Who can see a playlist.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Audience {
    /// The listener, and those whom they have invited.
    Private,
    /// Everybody who has the link.
    Public,
    /// Everybody, because it is on the listener's profile, too.
    Profile,
}

/// A person on Spotify, and what everybody can see about them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    /// The name of the account.
    pub account: Arc<str>,
    pub name: String,
    pub images: Arc<[Image]>,
    /// Leads to the profile on the web.
    pub link: String,
    pub followers: Option<u64>,
    pub following: Option<u64>,
    /// How many playlists are on it, and the first of them.
    pub total: Option<u64>,
    pub playlists: Vec<Listed>,
    /// Heard lately, unless they keep that private.
    pub recent: Vec<Artist>,
    /// Everybody whom the listener follows, on their own profile only. `None` if Spotify did
    /// not say it.
    pub follows: Option<Vec<Someone>>,
    /// Whether the listener follows this person.
    pub is_followed: bool,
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
    /// Follows somebody, or no longer does.
    Follow(Who, bool),
    Create {
        name: String,
        songs: Vec<Uri>,
        /// Nobody else can see it, from the first moment on.
        private: bool,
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
    /// Decides who can see one of the listener's own playlists.
    Show {
        playlist: Uri,
        to: Audience,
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
    /// Spotify has the new picture: Rustle has looked. This is its address.
    Pictured(Arc<str>),
    Created(Uri),
    /// Nothing was added, because all of it is in the playlist already.
    Already,
    /// It was sent, but no clear answer came back. It may have worked all the same.
    Unclear,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LyricLine {
    /// Milliseconds from the start of the song.
    pub at: u32,
    /// Empty while nobody sings.
    pub text: Arc<str>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Lyrics {
    pub lines: Vec<LyricLine>,
    /// Whether it is known when each line is sung.
    pub synced: bool,
    /// Who provides them.
    pub by: Arc<str>,
    /// A short code for the language of the song, such as `en`. Empty if Spotify does not
    /// name it.
    pub language: Arc<str>,
    /// Only there if they were asked for.
    pub translations: Vec<Translation>,
    /// Why there may be more translations than these.
    pub trouble: Option<Arc<str>>,
}

/// Lyrics in another language.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Translation {
    pub language: Arc<str>,
    /// One text for each line of the lyrics. Empty if it would only repeat the line.
    pub lines: Vec<Arc<str>>,
}

impl Lyrics {
    /// The one for this very country if there is one, or else for another.
    pub fn translation(&self, language: &str) -> Option<&Translation> {
        let find = |fits: fn(&str, &str) -> bool| self.translations.iter().find(|one| fits(&one.language, language));
        find(str::eq_ignore_ascii_case).or_else(|| find(is_same_language))
    }

    /// Takes over the translations of a later answer about the same words.
    pub fn add(&mut self, more: Self) {
        if more.lines != self.lines {
            return;
        }
        self.trouble = more.trouble;
        for translation in more.translations {
            if !self.translations.iter().any(|known| known.language == translation.language) {
                self.translations.push(translation);
            }
        }
    }

    /// Whether the song is in this language already.
    pub fn is_in(&self, language: &str) -> bool {
        let repeats = |translation: &Translation| translation.lines.iter().all(|line| line.is_empty());
        is_same_language(&self.language, language) || self.translation(language).is_some_and(repeats)
    }
}

/// Whether two codes mean the same language. What comes after a hyphen is a country or a
/// way of writing, such as in `pt-BR`.
pub fn is_same_language(one: &str, other: &str) -> bool {
    let first = |code: &str| {
        let code = code.split(['-', '_']).next().unwrap_or_default().to_lowercase();
        // Some languages have more than one code.
        match &*code {
            "nb" | "nn" => "no".to_owned(),
            "tl" => "fil".to_owned(),
            "in" => "id".to_owned(),
            _ => code,
        }
    };
    !one.is_empty() && first(one) == first(other)
}

#[derive(Debug, Clone)]
pub enum News {
    Account(Account),
    Profile(Result<Profile, Arc<str>>),
    /// The profile of somebody else, by the name of the account.
    Person(Arc<str>, Result<Profile, Arc<str>>),
    /// The artists whom the listener follows.
    Followed(Vec<Uri>),
    /// A list from the profile of somebody. `None` stands for the listener.
    Circle(Option<Arc<str>>, Side, Result<Vec<Someone>, Arc<str>>),
    Playlists(Vec<Playlist>),
    /// Whether nobody else can see one of the listener's playlists.
    Private(Uri, Result<bool, Arc<str>>),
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
    /// What Spotify's DJ wants to play, or why he does not come.
    Picks(Result<DjSet, Arc<str>>),
    /// An MP3 file of what he says.
    Voice(Talk, Result<Arc<[u8]>, Arc<str>>),
    /// The group after a request. Adding a song is answered without it.
    Together(Together, Result<Option<Group>, Arc<str>>),
    /// What became of a change, or why it did not work.
    Changed(Change, Result<Outcome, Arc<str>>),
    /// With the language that was asked for along with them. `Ok(None)` if there are no lyrics
    /// for the song.
    Lyrics(Uri, Option<Arc<str>>, Result<Option<Lyrics>, Arc<str>>),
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
    Person(Arc<str>),
    Circle(Option<Arc<str>>, Side),
    Private(Uri),
    Open(Source),
    Discover(Vec<Uri>),
    Tune(String, Tuning),
    Change(Change),
    Lyrics { song: Uri, language: Option<Arc<str>>, cover: Option<Arc<str>> },
    Favourites(Span),
    Songs(Vec<Uri>),
    Dj(Option<Arc<str>>, HashSet<Uri>),
    Voice(Talk),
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

    /// Reads the profile of somebody else. Answered with [`News::Person`].
    pub fn person(&self, account: Arc<str>) {
        self.ask(Ask::Person(account));
    }

    /// Reads one of the lists on a profile, always the whole of it. `None` stands for the
    /// listener. Answered with [`News::Circle`].
    pub fn circle(&self, account: Option<Arc<str>>, side: Side) {
        self.ask(Ask::Circle(account, side));
    }

    /// Asks who can see one of the listener's playlists. Answered with [`News::Private`].
    pub fn private(&self, playlist: Uri) {
        self.ask(Ask::Private(playlist));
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

    /// With a `language`, translations are asked for as well: the one into this language, and
    /// any others there are. Spotify's own apps name the cover of the song when they do that.
    pub fn lyrics(&self, song: Uri, language: Option<Arc<str>>, cover: Option<Arc<str>>) {
        self.ask(Ask::Lyrics { song, language, cover });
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

    /// Asks Spotify's DJ for songs. `after` comes with every set and leads to the next one.
    /// Without it he starts with songs that are not among those in `heard`. Answered with
    /// [`News::Picks`].
    pub fn dj(&self, after: Option<Arc<str>>, heard: HashSet<Uri>) {
        self.ask(Ask::Dj(after, heard));
    }

    /// Lets the DJ say something. Answered with [`News::Voice`] within a few seconds.
    pub fn voice(&self, talk: Talk) {
        self.ask(Ask::Voice(talk));
    }

    /// Requests are answered one after the other, with [`News::Together`]. `device` is the
    /// player on this computer.
    pub fn together(&self, ask: Together, device: String) {
        self.ask(Ask::Together(ask, device));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_are_the_same_in_every_country() {
        for (one, other) in [("en", "en"), ("en", "en-US"), ("pt-BR", "pt"), ("zh_Hans", "ZH-hant"), ("nb", "no")] {
            assert!(is_same_language(one, other), "{one} {other}");
        }
        for (one, other) in [("en", "de"), ("fi", "fil"), ("", ""), ("", "en")] {
            assert!(!is_same_language(one, other), "{one} {other}");
        }
    }

    #[test]
    fn a_translation_that_only_repeats_the_song_is_none() {
        let translation = |language: &str, lines: &[&str]| Translation {
            language: language.into(),
            lines: lines.iter().map(|line| (*line).into()).collect(),
        };
        let translations = vec![translation("en-GB", &["", ""]), translation("de", &["", "Ein Boot aus Papier"])];
        let mut lyrics = Lyrics { translations, ..Lyrics::default() };
        assert!(lyrics.is_in("en") && !lyrics.is_in("de") && !lyrics.is_in("fr"));
        assert!(lyrics.translation("de-AT").is_some() && lyrics.translation("fr").is_none());
        lyrics.language = "fr".into();
        assert!(lyrics.is_in("fr-CA"));

        let more = vec![translation("de", &["", "?"]), translation("de-CH", &["", "Es Boot us Papier"])];
        lyrics.add(Lyrics { translations: more.clone(), trouble: Some("Late.".into()), ..Lyrics::default() });
        let found = |language: &str| lyrics.translation(language).map(|one| (&*one.language, &*one.lines[1]));
        assert_eq!(found("de-CH"), Some(("de-CH", "Es Boot us Papier")), "the very same country comes first");
        assert_eq!(found("de"), Some(("de", "Ein Boot aus Papier")), "what is there stays");
        assert_eq!((lyrics.translations.len(), lyrics.trouble.as_deref()), (3, Some("Late.")));
        let other = vec![LyricLine { at: 0, text: "Another song".into() }];
        lyrics.add(Lyrics { lines: other, translations: vec![translation("sv", &[""])], ..Lyrics::default() });
        assert_eq!(lyrics.translations.len(), 3, "those belong to other lines");
    }

    #[test]
    fn people_have_a_page_on_the_web_as_well() {
        assert_eq!(Who::Person("some.one/\u{e9}".into()).web_url(), "https://open.spotify.com/user/some.one%2F%C3%A9");
        let artist = Uri::new(rustle_core::Kind::Artist, &"1".repeat(22)).unwrap();
        assert_eq!(Who::Artist(artist).web_url(), artist.web_url());
    }
}
