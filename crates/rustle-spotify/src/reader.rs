//! Answers what the interface asks for.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use http::{Method, StatusCode};
use librespot_core::cache::Cache;
use librespot_core::http_client::HttpClientError;
use librespot_core::{Error, Session, SessionConfig, SpotifyId};
use librespot_protocol::autoplay_context_request::AutoplayContextRequest;
use librespot_protocol::extended_metadata::{BatchedEntityRequest, EntityRequest, ExtensionQuery};
use librespot_protocol::extension_kind::ExtensionKind;
use librespot_protocol::metadata as wire;
use librespot_protocol::playlist4_external::SelectedListContent;
use protobuf::{EnumOrUnknown, Message};
use rustle_core::{AlbumRef, Artist, Image, Kind, Uri};
use serde_json::Value;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::{Semaphore, watch};
use tokio::time::timeout;

use crate::signin::{self, Vault};
use crate::together::Table;
use crate::{
    Account, Ask, Change, Favourites, Head, Listed, News, NewsSink, Profile, Side, Someone, Source, Span, Together,
    Who, convert, covers, dj, edits, lyrics, stats,
};

/// For answers that a page can do without.
const STATS_PATIENCE: Duration = Duration::from_secs(8);
pub const PATIENCE: Duration = Duration::from_secs(30);
/// Spotify answers this many songs at once without trouble.
const BATCH: usize = 50;
const MOST_ALBUMS: usize = 60;
const MOST_FOUND: usize = 100;
const MOST_RELATED: usize = 12;
/// Playlists and artists that come with a profile. More playlists are asked for by
/// themselves, so many at once and so many in all.
const MOST_LISTED: u32 = 50;
const LISTED_AT_ONCE: usize = 200;
const ALL_LISTED: usize = 1000;
const MOST_RELEASES: usize = 24;
/// Guards against a list whose pages lead in a circle.
const MOST_PAGES: usize = 400;
const COVERS_AT_ONCE: usize = 8;

const NOT_CONNECTED: &str = "Rustle is not connected to your library.";

pub type Answer<T> = Result<T, Arc<str>>;

/// The way for answers about one listener. It ends when they sign out, so that nothing of
/// theirs reaches whoever signs in next.
struct Gate {
    is_open: Arc<AtomicBool>,
    sink: NewsSink,
}

impl Gate {
    fn new(sink: &NewsSink) -> Self {
        let is_open = Arc::new(AtomicBool::new(true));
        let (open, sink) = (is_open.clone(), sink.clone());
        let pass = move |news| {
            if open.load(Ordering::Acquire) {
                sink(news);
            }
        };
        Self { is_open, sink: Arc::new(pass) }
    }

    fn close(&self) {
        self.is_open.store(false, Ordering::Release);
    }
}

struct Reader {
    vault: Vault,
    /// For news about the account itself, and about changes.
    sink: NewsSink,
    gate: Gate,
    session: Option<Session>,
    /// Tells the covers about the session.
    shared: watch::Sender<Option<Session>>,
    changes: UnboundedSender<(Session, Change)>,
    together: UnboundedSender<(Session, Together, String)>,
}

/// One change after the other, in the order the listener made them.
async fn make_changes(mut inbox: UnboundedReceiver<(Session, Change)>, folder: PathBuf, sink: NewsSink) {
    while let Some((session, change)) = inbox.recv().await {
        let outcome = edits::make(&session, &folder, &change).await;
        sink(News::Changed(change, outcome));
    }
}

/// In turn, so that an answer about the group is never older than the one before.
async fn keep_together(mut inbox: UnboundedReceiver<(Session, Together, String)>, sink: NewsSink) {
    let mut table = Table::default();
    while let Some((session, ask, device)) = inbox.recv().await {
        let group = table.answer(&session, &device, &ask).await;
        sink(News::Together(ask, group));
    }
}

/// Covers that are on this PC come at once, even while there is no connection yet. The
/// others wait for it.
async fn bring_covers(
    mut inbox: UnboundedReceiver<Arc<str>>,
    folder: PathBuf,
    session: watch::Receiver<Option<Session>>,
    sink: NewsSink,
) {
    let at_once = Arc::new(Semaphore::new(COVERS_AT_ONCE));
    while let Some(url) = inbox.recv().await {
        let (folder, session, sink, at_once) = (folder.clone(), session.clone(), sink.clone(), at_once.clone());
        tokio::spawn(async move {
            let cover = cover(session, &folder, &url, &at_once).await;
            sink(News::Cover(url, cover));
        });
    }
}

pub async fn run(
    folder: PathBuf,
    mut inbox: UnboundedReceiver<Ask>,
    covers: UnboundedReceiver<Arc<str>>,
    sink: NewsSink,
) {
    let tidy = folder.clone();
    tokio::task::spawn_blocking(move || covers::tidy(&tidy));
    let (shared, session) = watch::channel(None);
    tokio::spawn(bring_covers(covers, folder.clone(), session, sink.clone()));
    let (changes, waiting) = unbounded_channel();
    tokio::spawn(make_changes(waiting, folder.clone(), sink.clone()));
    let (together, waiting) = unbounded_channel();
    tokio::spawn(keep_together(waiting, sink.clone()));
    let (vault, gate) = (Vault::new(&folder), Gate::new(&sink));
    let mut reader = Reader { changes, together, vault, sink, gate, session: None, shared };
    while let Some(ask) = inbox.recv().await {
        reader.answer(ask).await;
    }
    reader.leave();
}

impl Reader {
    fn tell(&self, account: Account) {
        (self.sink)(News::Account(account));
    }

    fn leave(&mut self) {
        if let Some(session) = self.session.take() {
            session.shutdown();
        }
        self.shared.send_replace(None);
    }

    async fn answer(&mut self, ask: Ask) {
        match ask {
            Ask::SignIn => self.sign_in().await,
            Ask::SignOut => {
                self.vault.forget();
                self.leave();
                self.part();
            }
            Ask::Reconnect => {
                self.leave();
                self.session().await;
            }
            Ask::Playlists => {
                if let Some(session) = self.session().await {
                    let sink = self.gate.sink.clone();
                    let (sink_too, session_too) = (sink.clone(), session.clone());
                    tokio::spawn(async move { sink_too(News::Saved(saved(&session_too, &sink_too).await)) });
                    let (sink_too, session_too) = (sink.clone(), session.clone());
                    tokio::spawn(async move { sink_too(News::Profile(profile(&session_too).await)) });
                    self.tell_followed(&session);
                    tokio::spawn(async move {
                        match playlists(&session).await {
                            Ok(list) => sink(News::Playlists(list)),
                            Err(reason) => sink(News::Account(Account::Offline(reason))),
                        }
                    });
                }
            }
            Ask::Profile => {
                let sink = self.gate.sink.clone();
                let Some(session) = self.session().await else {
                    return sink(News::Profile(Err(NOT_CONNECTED.into())));
                };
                self.tell_followed(&session);
                tokio::spawn(async move { sink(News::Profile(profile(&session).await)) });
            }
            Ask::Person(account) => {
                let sink = self.gate.sink.clone();
                let Some(session) = self.session().await else {
                    return sink(News::Person(account, Err(NOT_CONNECTED.into())));
                };
                tokio::spawn(async move {
                    let profile = person(&session, &account).await;
                    sink(News::Person(account, profile));
                });
            }
            Ask::Circle(account, side) => {
                let sink = self.gate.sink.clone();
                let Some(session) = self.session().await else {
                    return sink(News::Circle(account, side, Err(NOT_CONNECTED.into())));
                };
                if account.is_none() && side == Side::Following {
                    self.tell_followed(&session);
                }
                tokio::spawn(async move {
                    let list = circle(&session, account.as_deref(), side).await;
                    sink(News::Circle(account, side, list));
                });
            }
            Ask::Private(playlist) => {
                let sink = self.gate.sink.clone();
                let Some(session) = self.session().await else {
                    return sink(News::Private(playlist, Err(NOT_CONNECTED.into())));
                };
                tokio::spawn(async move {
                    sink(News::Private(playlist, edits::is_private(&session, playlist).await));
                });
            }
            Ask::Open(source) => {
                let sink = self.gate.sink.clone();
                let Some(session) = self.session().await else {
                    return sink(News::Failed(source, NOT_CONNECTED.into()));
                };
                tokio::spawn(async move {
                    match open(&session, &source, &sink).await {
                        Ok(()) => sink(News::Complete(source)),
                        Err(reason) => sink(News::Failed(source, reason)),
                    }
                });
            }
            Ask::Discover(artists) => {
                let sink = self.gate.sink.clone();
                if let Some(session) = self.session().await {
                    // Without an answer these shelves stay away; everything else works.
                    tokio::spawn(async move {
                        let _ = discover(&session, &artists, &sink).await;
                    });
                }
            }
            Ask::Tune(device, tuning) => {
                let sink = self.gate.sink.clone();
                let Some(session) = self.session.clone() else { return sink(News::Tuned(false)) };
                tokio::spawn(async move {
                    let stored = timeout(STATS_PATIENCE, stats::store(&session, &device, &tuning)).await;
                    sink(News::Tuned(matches!(stored, Ok(Ok(())))));
                });
            }
            Ask::Change(change) => match self.session().await {
                Some(session) => {
                    // Fails only when Rustle is closing.
                    let _ = self.changes.send((session, change));
                }
                None => (self.sink)(News::Changed(change, Err(NOT_CONNECTED.into()))),
            },
            Ask::Together(ask, device) => match self.session().await {
                Some(session) => {
                    let _ = self.together.send((session, ask, device));
                }
                None => (self.sink)(News::Together(ask, Err(NOT_CONNECTED.into()))),
            },
            Ask::Favourites(span) => {
                let sink = self.gate.sink.clone();
                let Some(session) = self.session().await else {
                    return sink(News::Favourites(span, Err(NOT_CONNECTED.into())));
                };
                tokio::spawn(async move { sink(News::Favourites(span, favourites(&session, span).await)) });
            }
            Ask::Songs(songs) => {
                let sink = self.gate.sink.clone();
                let Some(session) = self.session().await else { return sink(News::Named(songs, Vec::new())) };
                tokio::spawn(async move {
                    let known = tracks(&session, &songs).await.unwrap_or_default();
                    sink(News::Named(songs, known));
                });
            }
            Ask::Dj(after, heard) => {
                let sink = self.gate.sink.clone();
                let Some(session) = self.session().await else {
                    return sink(News::Picks(Err(NOT_CONNECTED.into())));
                };
                tokio::spawn(async move { sink(News::Picks(dj::set(&session, after.as_deref(), &heard).await)) });
            }
            Ask::Voice(talk) => {
                let sink = self.gate.sink.clone();
                let Some(session) = self.session().await else {
                    return sink(News::Voice(talk, Err(NOT_CONNECTED.into())));
                };
                tokio::spawn(async move {
                    let recording = dj::recording(&session, &talk).await;
                    sink(News::Voice(talk, recording));
                });
            }
            Ask::Lyrics { song, language, cover } => {
                let sink = self.gate.sink.clone();
                let Some(session) = self.session().await else {
                    return sink(News::Lyrics(song, language, Err("Rustle is not connected to Spotify.".into())));
                };
                tokio::spawn(async move {
                    let early = |words| sink(News::Lyrics(song, None, Ok(Some(words))));
                    let words = lyrics::read(&session, song, language.as_deref(), cover.as_deref(), early).await;
                    sink(News::Lyrics(song, language, words));
                });
            }
        }
    }

    /// The followed artists, from the place where Spotify keeps them. The list on the profile
    /// knows most of it, too, only a little later.
    fn tell_followed(&self, session: &Session) {
        let (sink, session) = (self.gate.sink.clone(), session.clone());
        tokio::spawn(async move {
            if let Ok(artists) = edits::collected(&session, edits::ARTISTS).await {
                sink(News::Followed(artists.into_iter().map(|(artist, _)| artist).collect()));
            }
        });
    }

    /// Nothing of the last listener reaches the next one.
    fn part(&mut self) {
        self.gate.close();
        self.gate = Gate::new(&self.sink);
        self.tell(Account::SignedOut);
    }

    async fn sign_in(&mut self) {
        self.tell(Account::InBrowser);
        let credentials = tokio::task::spawn_blocking(signin::in_browser).await.ok().flatten();
        let Some(credentials) = credentials else {
            return self.tell(Account::Failed("The sign-in in the browser was not finished.".into()));
        };
        self.leave();
        // After a refused sign-in there may still be a library, and this may be somebody else.
        self.part();
        self.connect(credentials).await;
    }

    /// The open connection, or a new one with the saved sign-in.
    async fn session(&mut self) -> Option<Session> {
        if let Some(session) = self.session.as_ref().filter(|session| !session.is_invalid()) {
            return Some(session.clone());
        }
        let Some(credentials) = self.vault.load() else {
            self.tell(Account::SignedOut);
            return None;
        };
        self.connect(credentials).await;
        self.session.clone()
    }

    async fn connect(&mut self, credentials: librespot_core::authentication::Credentials) {
        self.session = None;
        self.tell(Account::Connecting);
        // Kept in memory only: the vault is what writes it to disk, encrypted.
        let nowhere: Option<&Path> = None;
        let cache = Cache::new(nowhere, nowhere, nowhere, None).ok().map(Cache::with_memory_credentials);
        let session = Session::new(SessionConfig::default(), cache.clone());
        match timeout(PATIENCE, session.connect(credentials.clone(), true)).await {
            Ok(Ok(())) => {}
            Ok(Err(error)) if is_refused(&error) => return self.tell(Account::Failed(explain(&error))),
            Ok(Err(_)) | Err(_) => {
                // The next try needs them, and those from the browser are not saved yet.
                self.vault.save(&credentials);
                return self.tell(Account::Offline("Spotify could not be reached.".into()));
            }
        }
        if let Some(credentials) = cache.and_then(|cache| cache.credentials()) {
            self.vault.save(&credentials);
        }
        self.shared.send_replace(Some(session.clone()));
        self.session = Some(session);
        self.tell(Account::Online);
    }
}

/// Whether trying again would only end in the same way.
fn is_refused(error: &Error) -> bool {
    use librespot_core::error::ErrorKind;
    matches!(error.kind, ErrorKind::Unauthenticated | ErrorKind::PermissionDenied | ErrorKind::ResourceExhausted)
}

const PUZZLED: &str = "Spotify gave an answer that Rustle does not understand.";

pub fn plain(error: &Error) -> &'static str {
    use librespot_core::error::ErrorKind;
    match error.kind {
        ErrorKind::Unauthenticated | ErrorKind::PermissionDenied => "Spotify wants you to sign in again.",
        ErrorKind::ResourceExhausted => "Spotify wants fewer requests right now. Try again in a few minutes.",
        ErrorKind::NotFound => "Spotify no longer has this.",
        ErrorKind::Unavailable | ErrorKind::DeadlineExceeded => "Spotify could not be reached.",
        _ => PUZZLED,
    }
}

pub fn explain(error: &Error) -> Arc<str> {
    match plain(error) {
        // These words alone help nobody to find out what is wrong.
        PUZZLED => numbered(PUZZLED, error, ""),
        words => words.into(),
    }
}

/// With what Spotify answered, if it did.
pub fn status(error: &Error) -> Option<StatusCode> {
    let HttpClientError::StatusCode(status) = error.error.downcast_ref()?;
    Some(*status)
}

/// Adds the number of Spotify's answer, and in which step it came.
pub fn numbered(words: &str, error: &Error, step: &str) -> Arc<str> {
    let Some(status) = status(error) else { return words.into() };
    let number = format!("{} {step}", status.as_u16());
    format!("{} ({}).", words.trim_end_matches('.'), number.trim_end()).into()
}

pub async fn within<T>(work: impl Future<Output = Result<T, Error>>) -> Answer<T> {
    match timeout(PATIENCE, work).await {
        Ok(result) => result.map_err(|error| explain(&error)),
        Err(_) => Err("Spotify did not answer in time.".into()),
    }
}

pub fn unreadable<E>(_: E) -> Arc<str> {
    PUZZLED.into()
}

/// The listener's own profile.
async fn profile(session: &Session) -> Answer<Profile> {
    let account = session.username();
    let (profile, follows) = tokio::join!(person(session, &account), circle(session, None, Side::Following));
    // Without the second answer only one shelf stays away.
    Ok(Profile { follows: follows.ok(), ..profile? })
}

async fn person(session: &Session, account: &str) -> Answer<Profile> {
    let name = encoded(account);
    let answer = session.spclient().get_user_profile(&name, Some(MOST_LISTED), Some(MOST_LISTED));
    let mut profile = read_profile(&within(answer).await?, account).ok_or_else(|| unreadable(()))?;
    let total = profile.total.map_or(0, |total| total as usize);
    if total > MOST_LISTED as usize {
        // Without this answer, the first ones have to do.
        let all = timeout(STATS_PATIENCE, all_listed(session, &name, total)).await;
        if let Some(all) = all.ok().flatten().filter(|all| all.len() > profile.playlists.len()) {
            profile.playlists = all;
        }
    }
    Ok(profile)
}

/// Every public playlist of somebody who has many.
async fn all_listed(session: &Session, name: &str, total: usize) -> Option<Vec<Listed>> {
    let mut all = Vec::new();
    for offset in (0..total.min(ALL_LISTED)).step_by(LISTED_AT_ONCE) {
        let path = format!("/user-profile-view/v3/profile/{name}/playlists?offset={offset}&limit={LISTED_AT_ONCE}");
        let answer = session.spclient().request_as_json(&Method::GET, &path, None, None).await.ok()?;
        let answer: Value = serde_json::from_slice(&answer).ok()?;
        all.extend(playlists_in(&answer));
    }
    Some(all)
}

/// The playlists of a profile, which look the same in both kinds of answers.
fn playlists_in(answer: &Value) -> impl Iterator<Item = Listed> {
    let entries = answer["public_playlists"].as_array().into_iter().flatten();
    entries.filter_map(|entry| on_profile(entry, Kind::Playlist))
}

/// One of the lists on a profile. Spotify always sends the whole of it.
async fn circle(session: &Session, account: Option<&str>, side: Side) -> Answer<Vec<Someone>> {
    let name = encoded(account.unwrap_or(&session.username()));
    let spotify = session.spclient();
    let answer = match side {
        Side::Followers => within(spotify.get_user_followers(&name)).await?,
        Side::Following => within(spotify.get_user_following(&name)).await?,
    };
    read_circle(&answer).ok_or_else(|| unreadable(()))
}

fn images_at(address: &Value) -> Arc<[Image]> {
    let address = address.as_str().and_then(covers::address);
    address.map(|url| Image { url: url.into(), width: 0 }).into_iter().collect()
}

/// What Spotify says about a playlist or a person on a profile, if it is of this kind.
fn on_profile(entry: &Value, kind: Kind) -> Option<Listed> {
    Some(Listed {
        uri: entry["uri"].as_str()?.parse().ok().filter(|uri: &Uri| uri.kind() == kind)?,
        name: entry["name"].as_str().filter(|name| !name.is_empty())?.into(),
        images: images_at(&entry["image_url"]),
        followers: entry["followers_count"].as_u64().unwrap_or(0),
    })
}

fn artists_in(entries: &Value) -> Vec<Artist> {
    let entries = entries.as_array().into_iter().flatten().filter_map(|entry| on_profile(entry, Kind::Artist));
    entries.map(|Listed { uri, name, images, .. }| Artist { uri, name, images }).collect()
}

/// Somebody in a list of people and artists.
fn someone(entry: &Value) -> Option<Someone> {
    if let Some(Listed { uri, name, images, followers }) = on_profile(entry, Kind::Artist) {
        return Some(Someone { who: Who::Artist(uri), name, images, followers });
    }
    let account = entry["uri"].as_str()?.strip_prefix("spotify:user:").filter(|account| !account.is_empty())?;
    let account = convert::decoded(account);
    let name = entry["name"].as_str().filter(|name| !name.is_empty()).unwrap_or(&account);
    Some(Someone {
        name: name.into(),
        images: images_at(&entry["image_url"]),
        followers: entry["followers_count"].as_u64().unwrap_or(0),
        who: Who::Person(account.as_str().into()),
    })
}

fn read_circle(bytes: &[u8]) -> Option<Vec<Someone>> {
    let answer: Value = serde_json::from_slice(bytes).ok()?;
    // Spotify leaves out a list with nobody in it.
    let entries = answer.as_object()?.get("profiles").and_then(Value::as_array);
    Some(entries.into_iter().flatten().filter_map(someone).collect())
}

fn read_profile(bytes: &[u8], account: &str) -> Option<Profile> {
    let answer: Value = serde_json::from_slice(bytes).ok()?;
    let name = answer["name"].as_str().filter(|name| !name.is_empty());
    // Whoever has no name goes by the one of the account. An answer about nobody is none.
    let name = name.or_else(|| answer["uri"].is_string().then_some(account))?;
    let playlists: Vec<Listed> = playlists_in(&answer).collect();
    Some(Profile {
        account: account.into(),
        name: name.into(),
        images: images_at(&answer["image_url"]),
        link: Who::Person(account.into()).web_url(),
        // Spotify leaves out what is zero.
        followers: Some(answer["followers_count"].as_u64().unwrap_or(0)),
        following: Some(answer["following_count"].as_u64().unwrap_or(0)),
        total: Some(answer["total_public_playlists_count"].as_u64().unwrap_or(0).max(playlists.len() as u64)),
        playlists,
        recent: artists_in(&answer["recently_played_artists"]),
        follows: None,
        is_followed: answer["is_following"].as_bool() == Some(true),
        is_fixed: answer["edit_image_disabled"].as_bool() == Some(true),
    })
}

async fn playlists(session: &Session) -> Answer<Vec<rustle_core::Playlist>> {
    let (mut all, mut open) = (Vec::new(), Vec::new());
    let mut from = 0;
    for _ in 0..MOST_PAGES {
        let bytes = within(session.spclient().get_rootlist(from, None)).await?;
        let list = SelectedListContent::parse_from_bytes(&bytes).map_err(unreadable)?;
        let count = list.contents.items.len();
        all.extend(convert::playlists(&list, &session.username(), &mut open));
        from += count;
        if count == 0 || from >= list.length().max(0) as usize {
            break;
        }
    }
    Ok(all)
}

/// The saved albums. When songs were liked is in the same answer.
async fn saved(session: &Session, sink: &NewsSink) -> Answer<Vec<Arc<AlbumRef>>> {
    let liked = edits::collected(session, edits::LIKED).await?;
    let (uris, songs): (Vec<_>, Vec<_>) = liked.into_iter().partition(|(uri, _)| uri.kind() == Kind::Album);
    sink(News::Added(songs.into_iter().filter(|(uri, _)| uri.kind() == Kind::Track).collect()));
    let uris: Vec<Uri> = uris.into_iter().map(|(uri, _)| uri).collect();
    let mut all = Vec::with_capacity(uris.len());
    for part in uris.chunks(BATCH) {
        let found: Vec<wire::Album> = details(session, ExtensionKind::ALBUM_V4, part).await?;
        all.extend(found.iter().map(|album| Arc::new(convert::album(album))));
    }
    Ok(all)
}

async fn open(session: &Session, source: &Source, sink: &NewsSink) -> Answer<()> {
    match source {
        Source::Liked => {
            let songs = listed(session, &format!("spotify:user:{}:collection", session.username()), usize::MAX).await?;
            let head = Head { title: "Liked songs".into(), total: songs.len(), ..Head::default() };
            sink(News::Head(source.clone(), head));
            songs_in_turn(session, source, &songs, sink).await
        }
        Source::Search(words) => {
            let songs = listed(session, &search_address(words), MOST_FOUND).await?;
            sink(News::Head(source.clone(), Head { title: words.clone(), total: songs.len(), ..Head::default() }));
            songs_in_turn(session, source, &songs, sink).await
        }
        Source::Radio(song) => radio(session, source, *song, sink).await,
        Source::Songs(artist) => all_songs(session, source, *artist, sink).await,
        Source::Mix(_) => Ok(()),
        Source::Item(uri) => match uri.kind() {
            Kind::Playlist => playlist(session, source, uri, sink).await,
            Kind::Album => album(session, source, *uri, sink).await,
            Kind::Artist => artist(session, source, *uri, sink).await,
            Kind::Track => {
                sink(News::Head(source.clone(), Head { title: "Song".into(), total: 1, ..Head::default() }));
                songs_in_turn(session, source, &[*uri], sink).await
            }
            _ => Err("Rustle can only show music so far, no podcasts or audiobooks.".into()),
        },
    }
}

async fn playlist(session: &Session, source: &Source, uri: &Uri, sink: &NewsSink) -> Answer<()> {
    let id = SpotifyId::from_base62(uri.id()).map_err(unreadable)?;
    let bytes = within(session.spclient().get_playlist(&id)).await?;
    let list = SelectedListContent::parse_from_bytes(&bytes).map_err(unreadable)?;
    let mut songs: Vec<Uri> = list.contents.items.iter().filter_map(|item| song(item.uri())).collect();
    if list.contents.truncated() {
        songs = listed(session, &uri.to_string(), usize::MAX).await?;
    }
    let head = Head {
        title: list.attributes.name().into(),
        subtitle: list.attributes.description().into(),
        images: convert::playlist_images(&list.attributes),
        total: songs.len(),
    };
    sink(News::Head(source.clone(), head));
    songs_in_turn(session, source, &songs, sink).await
}

async fn album(session: &Session, source: &Source, uri: Uri, sink: &NewsSink) -> Answer<()> {
    let found: Vec<wire::Album> = details(session, ExtensionKind::ALBUM_V4, &[uri]).await?;
    let album = found.first().ok_or_else(|| unreadable(()))?;
    let info = convert::album(album);
    let songs = songs_on(album);
    let names: Vec<&str> = info.artists.iter().map(|artist| &*artist.name).collect();
    let year = info.released.map(|date| format!(" · {}", date.year)).unwrap_or_default();
    let head = Head {
        title: info.name.to_string(),
        subtitle: format!("{}{year}", names.join(", ")),
        images: info.images.clone(),
        total: songs.len(),
    };
    sink(News::Head(source.clone(), head));
    songs_in_turn(session, source, &songs, sink).await?;
    count_plays(session.clone(), vec![uri], sink.clone());
    Ok(())
}

fn songs_on(album: &wire::Album) -> Vec<Uri> {
    album.disc.iter().flat_map(|disc| &disc.track).filter_map(|t| convert::uri(Kind::Track, t.gid())).collect()
}

/// Looks up play counts after a page is complete, because nothing has to wait for them.
fn count_plays(session: Session, albums: Vec<Uri>, sink: NewsSink) {
    tokio::spawn(async move {
        for album in albums {
            // One after the other: a burst of requests would be refused.
            match timeout(STATS_PATIENCE, stats::album(&session, album)).await {
                Ok(Ok(plays)) => sink(News::Plays(plays)),
                _ => return,
            }
        }
    });
}

/// The addresses of the albums and singles of an artist. The first of a group is the
/// edition that is current here.
fn released(artist: &wire::Artist) -> impl Iterator<Item = Uri> {
    let groups = artist.album_group.iter().chain(&artist.single_group);
    groups.filter_map(|group| convert::uri(Kind::Album, group.album.first()?.gid()))
}

async fn all_songs(session: &Session, source: &Source, uri: Uri, sink: &NewsSink) -> Answer<()> {
    let found: Vec<wire::Artist> = details(session, ExtensionKind::ARTIST_V4, &[uri]).await?;
    let artist = found.first().ok_or_else(|| unreadable(()))?;
    let addresses: Vec<Uri> = released(artist).take(MOST_ALBUMS).collect();
    let mut songs = Vec::new();
    for part in addresses.chunks(BATCH) {
        let albums: Vec<wire::Album> = details(session, ExtensionKind::ALBUM_V4, part).await?;
        songs.extend(albums.iter().flat_map(songs_on));
    }
    let head = Head {
        title: artist.name().into(),
        subtitle: "Every song on their albums and singles".into(),
        images: convert::artist(artist).map(|artist| artist.images).unwrap_or_default(),
        total: songs.len(),
    };
    sink(News::Head(source.clone(), head));
    songs_in_turn(session, source, &songs, sink).await?;
    count_plays(session.clone(), addresses, sink.clone());
    Ok(())
}

async fn artist(session: &Session, source: &Source, uri: Uri, sink: &NewsSink) -> Answer<()> {
    let names = [uri];
    let (found, stats) = tokio::join!(
        details::<wire::Artist>(session, ExtensionKind::ARTIST_V4, &names),
        timeout(STATS_PATIENCE, stats::artist(session, uri))
    );
    let found = found?;
    let (reach, plays) = stats.ok().and_then(Result::ok).unwrap_or_default();
    let artist = found.first().ok_or_else(|| unreadable(()))?;
    let country = session.country();
    let best = artist.top_track.iter().find(|top| top.country() == country).or_else(|| artist.top_track.first());
    let mut songs: Vec<Uri> = best
        .map(|top| top.track.iter().filter_map(|track| convert::uri(Kind::Track, track.gid())).take(10).collect())
        .unwrap_or_default();
    if !plays.is_empty() {
        // The same songs, but certain to be the ones that were counted.
        songs = plays.iter().map(|(song, _)| *song).collect();
    }
    let head = Head {
        title: artist.name().into(),
        subtitle: "Popular songs".into(),
        images: convert::artist(artist).map(|artist| artist.images).unwrap_or_default(),
        total: songs.len(),
    };
    sink(News::Head(source.clone(), head));
    sink(News::Reach(source.clone(), reach));
    sink(News::Plays(plays));
    songs_in_turn(session, source, &songs, sink).await?;
    let albums: Vec<Uri> = released(artist).take(MOST_ALBUMS).collect();
    for part in albums.chunks(BATCH) {
        let found: Vec<wire::Album> = details(session, ExtensionKind::ALBUM_V4, part).await?;
        let found: Vec<Arc<AlbumRef>> = found.iter().map(|album| Arc::new(convert::album(album))).collect();
        sink(News::Albums(source.clone(), found));
    }
    let related: Vec<Uri> = related(artist).take(MOST_RELATED).collect();
    if !related.is_empty() {
        sink(News::Artists(source.clone(), artists(session, &related).await?));
    }
    Ok(())
}

fn related(artist: &wire::Artist) -> impl Iterator<Item = Uri> {
    artist.related.iter().filter_map(|other| convert::uri(Kind::Artist, other.gid()))
}

async fn artists(session: &Session, uris: &[Uri]) -> Answer<Vec<rustle_core::Artist>> {
    if uris.is_empty() {
        return Ok(Vec::new());
    }
    let found: Vec<wire::Artist> = details(session, ExtensionKind::ARTIST_V4, uris).await?;
    Ok(found.iter().filter_map(convert::artist).collect())
}

/// Spotify answers with a playlist made for the song. If it has none, it can still say
/// what it would play after the song.
async fn radio(session: &Session, source: &Source, song_: Uri, sink: &NewsSink) -> Answer<()> {
    let name = librespot_core::SpotifyUri::from_uri(&song_.to_string()).map_err(unreadable)?;
    let answer = within(session.spclient().get_radio_for_track(&name)).await;
    if let Some(list) = answer.ok().and_then(|bytes| radio_list(&bytes)) {
        return playlist(session, source, &list, sink).await;
    }
    let mut request = AutoplayContextRequest::new();
    request.set_context_uri(song_.to_string());
    request.recent_track_uri.push(song_.to_string());
    let context = within(session.spclient().get_autoplay_context(&request)).await?;
    let mut songs: Vec<Uri> =
        context.pages.iter().flat_map(|page| &page.tracks).filter_map(|track| song(track.uri())).collect();
    songs.truncate(MOST_FOUND);
    let head = Head { title: "Song radio".into(), total: songs.len(), ..Head::default() };
    sink(News::Head(source.clone(), head));
    songs_in_turn(session, source, &songs, sink).await
}

fn radio_list(bytes: &[u8]) -> Option<Uri> {
    let answer: Value = serde_json::from_slice(bytes).ok()?;
    let mut items = answer["mediaItems"].as_array()?.iter().filter_map(|item| item["uri"].as_str()?.parse().ok());
    items.find(|uri: &Uri| uri.kind() == Kind::Playlist)
}

async fn discover(session: &Session, asked: &[Uri], sink: &NewsSink) -> Answer<()> {
    let found: Vec<wire::Artist> = details(session, ExtensionKind::ARTIST_V4, asked).await?;
    // The newest come first in each group; two of each kind leave room for every artist.
    let newest = |artist: &wire::Artist| {
        let groups = artist.album_group.iter().take(2).chain(artist.single_group.iter().take(2));
        groups.filter_map(|group| convert::uri(Kind::Album, group.album.first()?.gid())).collect::<Vec<_>>()
    };
    let albums: Vec<Uri> = found.iter().flat_map(newest).take(BATCH).collect();
    if !albums.is_empty() {
        let albums: Vec<wire::Album> = details(session, ExtensionKind::ALBUM_V4, &albums).await?;
        sink(News::Releases(latest(albums.iter().map(|album| Arc::new(convert::album(album))).collect())));
    }
    // Named by several of the listener's artists first.
    let mut counts: Vec<(usize, Uri)> = Vec::new();
    for other in found.iter().flat_map(related).filter(|other| !asked.contains(other)) {
        match counts.iter_mut().find(|(_, uri)| *uri == other) {
            Some((count, _)) => *count += 1,
            None => counts.push((1, other)),
        }
    }
    counts.sort_by_key(|(count, _)| std::cmp::Reverse(*count));
    let similar: Vec<Uri> = counts.into_iter().map(|(_, uri)| uri).take(2 * MOST_RELATED).collect();
    if !similar.is_empty() {
        sink(News::Similar(artists(session, &similar).await?));
    }
    Ok(())
}

/// Newest first, each release once.
fn latest(mut albums: Vec<Arc<AlbumRef>>) -> Vec<Arc<AlbumRef>> {
    let mut seen = std::collections::HashSet::new();
    albums.retain(|album| seen.insert((album.name.to_lowercase(), album.artists.first().map(|a| a.name.clone()))));
    albums.sort_by_key(|album| std::cmp::Reverse(album.released));
    albums.truncate(MOST_RELEASES);
    albums
}

async fn favourites(session: &Session, span: Span) -> Answer<Favourites> {
    let (songs, artists_) = stats::favourites(session, span).await?;
    if songs.is_empty() && artists_.is_empty() {
        return Err("Spotify has not counted enough yet.".into());
    }
    let (songs, artists_) = tokio::join!(tracks(session, &songs), artists(session, &artists_));
    Ok(Favourites { songs: songs?, artists: artists_? })
}

/// Sends the songs in portions, so that the first ones appear quickly.
async fn songs_in_turn(session: &Session, source: &Source, songs: &[Uri], sink: &NewsSink) -> Answer<()> {
    for part in songs.chunks(BATCH) {
        sink(News::Songs(source.clone(), tracks(session, part).await?));
    }
    Ok(())
}

/// Where the account is at home. Spotify says so a moment after the sign-in, and the first
/// lists are asked for before that. Without it, no song would be known to be locked.
async fn country(session: &Session) -> String {
    const LOOKS: u32 = 30;
    for _ in 0..LOOKS {
        let country = session.country();
        if !country.is_empty() || session.is_invalid() {
            return country;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    String::new()
}

pub async fn tracks(session: &Session, uris: &[Uri]) -> Answer<Vec<rustle_core::Track>> {
    if uris.is_empty() {
        return Ok(Vec::new());
    }
    let country = country(session).await;
    let found: Vec<wire::Track> = details(session, ExtensionKind::TRACK_V4, uris).await?;
    Ok(found.iter().filter_map(|track| convert::track(track, &country)).collect())
}

/// Looks up many items with one request. The answers come back in the order of `uris`,
/// whatever order Spotify chooses.
async fn details<M: Message>(session: &Session, kind: ExtensionKind, uris: &[Uri]) -> Answer<Vec<M>> {
    let query = ExtensionQuery { extension_kind: EnumOrUnknown::new(kind), ..Default::default() };
    // Asking for the same song twice in one request is an error for some servers.
    let mut names: Vec<String> = uris.iter().map(Uri::to_string).collect();
    names.sort_unstable();
    names.dedup();
    let entity = |name: String| EntityRequest { entity_uri: name, query: vec![query.clone()], ..Default::default() };
    let request =
        BatchedEntityRequest { entity_request: names.into_iter().map(entity).collect(), ..Default::default() };
    let answer = within(session.spclient().get_extended_metadata(request)).await?;
    let found: std::collections::HashMap<&str, &[u8]> = answer
        .extended_metadata
        .iter()
        .flat_map(|array| &array.extension_data)
        .filter(|data| !data.extension_data.value.is_empty())
        .map(|data| (&*data.entity_uri, &*data.extension_data.value))
        .collect();
    let read = |uri: &Uri| M::parse_from_bytes(found.get(&*uri.to_string())?).ok();
    Ok(uris.iter().filter_map(read).collect())
}

fn song(text: &str) -> Option<Uri> {
    text.parse().ok().filter(|uri: &Uri| uri.kind() == Kind::Track)
}

/// All songs of a list that Spotify resolves page by page.
async fn listed(session: &Session, address: &str, most: usize) -> Answer<Vec<Uri>> {
    let context = within(session.spclient().get_context(address)).await?;
    let mut songs = Vec::new();
    let mut open_pages = Vec::new();
    for page in &context.pages {
        let named = |track: &librespot_protocol::context_track::ContextTrack| {
            song(track.uri()).or_else(|| convert::uri(Kind::Track, track.gid()))
        };
        songs.extend(page.tracks.iter().filter_map(named));
        if page.tracks.is_empty() && !page.page_url().is_empty() {
            open_pages.push(page.page_url().to_owned());
        }
        if !page.next_page_url().is_empty() {
            open_pages.push(page.next_page_url().to_owned());
        }
    }
    open_pages.reverse();
    for _ in 0..MOST_PAGES {
        let Some(address) = open_pages.pop().filter(|_| songs.len() < most) else {
            break;
        };
        let bytes = within(session.spclient().get_next_page(&address)).await?;
        let (more, next) = page(&bytes).ok_or_else(|| unreadable(()))?;
        songs.extend(more);
        open_pages.extend(next);
    }
    songs.truncate(most);
    Ok(songs)
}

/// The songs on a page, and the address of the page after it.
fn page(bytes: &[u8]) -> Option<(Vec<Uri>, Option<String>)> {
    let page: Value = serde_json::from_slice(bytes).ok()?;
    let songs = page["tracks"].as_array().into_iter().flatten().filter_map(|track| song(track["uri"].as_str()?));
    let next = page["next_page_url"].as_str().or_else(|| page["nextPageUrl"].as_str());
    Some((songs.collect(), next.filter(|next| !next.is_empty()).map(str::to_owned)))
}

pub fn encoded(text: &str) -> String {
    let safe = |byte: u8| byte.is_ascii_alphanumeric() || b"-._~".contains(&byte);
    text.bytes().map(|byte| if safe(byte) { char::from(byte).to_string() } else { format!("%{byte:02X}") }).collect()
}

fn search_address(words: &str) -> String {
    let mut address = String::from("spotify:search:");
    for byte in words.trim().bytes() {
        match byte {
            b' ' => address.push('+'),
            _ if byte.is_ascii_alphanumeric() => address.push(byte.into()),
            _ => address.push_str(&format!("%{byte:02X}")),
        }
    }
    address
}

async fn cover(
    mut session: watch::Receiver<Option<Session>>,
    folder: &Path,
    url: &Arc<str>,
    at_once: &Semaphore,
) -> Option<crate::Cover> {
    let path = covers::file(folder, url);
    let saved = path.clone();
    let turn = at_once.acquire().await;
    let known = tokio::task::spawn_blocking(move || covers::decode(&std::fs::read(saved).ok()?)).await.ok().flatten();
    // Whoever waits for the connection must not keep others from the disk.
    drop(turn);
    if known.is_some() {
        return known;
    }
    if !covers::is_allowed(url) {
        return None;
    }
    let session = timeout(PATIENCE, session.wait_for(Option::is_some)).await.ok()?.ok()?.clone()?;
    let _turn = at_once.acquire().await;
    let bytes = within(session.spclient().request_url(url)).await.ok()?;
    tokio::task::spawn_blocking(move || {
        let cover = covers::decode(&bytes)?;
        covers::keep(&path, &bytes);
        Some(cover)
    })
    .await
    .ok()
    .flatten()
}

/// Keeps the two notions of an address apart in tests.
#[cfg(test)]
fn same_address(uri: &Uri) -> bool {
    librespot_core::SpotifyUri::from_uri(&uri.to_string()).is_ok_and(|other| other.to_uri() == uri.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Starts what brings the covers, without any connection.
    fn without_connection(work: impl AsyncFnOnce(PathBuf, UnboundedSender<Arc<str>>, UnboundedReceiver<News>)) {
        let folder = std::env::temp_dir().join(format!("rustle-covers-{}", std::process::id()));
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        runtime.block_on(async {
            let (ask, inbox) = unbounded_channel();
            let (tell, answers) = unbounded_channel();
            let sink: NewsSink = Arc::new(move |news| drop(tell.send(news)));
            let (_connection, session) = watch::channel(None);
            tokio::spawn(bring_covers(inbox, folder.clone(), session, sink));
            work(folder.clone(), ask, answers).await;
        });
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn covers_from_this_pc_do_not_wait_for_the_connection() {
        without_connection(async |folder, ask, mut answers| {
            let mut png = Vec::new();
            let picture = image::RgbaImage::from_pixel(3, 2, image::Rgba([9, 8, 7, 255]));
            picture.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
            covers::keep(&covers::file(&folder, "https://i.scdn.co/image/known"), &png);
            // More than may be read at once, and all of them have to wait.
            for i in 0..2 * COVERS_AT_ONCE {
                ask.send(format!("https://i.scdn.co/image/{i}").into()).unwrap();
            }
            ask.send("https://i.scdn.co/image/known".into()).unwrap();
            let first = timeout(Duration::from_secs(10), answers.recv()).await.unwrap().unwrap();
            let News::Cover(url, Some(cover)) = first else { panic!("no cover") };
            assert_eq!((&*url, cover.width), ("https://i.scdn.co/image/known", 3));
            // Addresses of others are refused without waiting for anything.
            ask.send("https://example.com/a.jpg".into()).unwrap();
            let next = timeout(Duration::from_secs(10), answers.recv()).await.unwrap().unwrap();
            assert!(matches!(next, News::Cover(url, None) if &*url == "https://example.com/a.jpg"));
        });
    }

    #[test]
    fn answers_about_somebody_who_left_go_nowhere() {
        let (tell, mut answers) = unbounded_channel();
        let sink: NewsSink = Arc::new(move |news| drop(tell.send(news)));
        let gate = Gate::new(&sink);
        // Whoever is still waiting for Spotify has a way of their own.
        let late = gate.sink.clone();
        late(News::Complete(Source::Liked));
        assert!(matches!(answers.try_recv(), Ok(News::Complete(Source::Liked))));
        gate.close();
        let next = Gate::new(&sink);
        late(News::Complete(Source::Liked));
        (gate.sink)(News::Playlists(Vec::new()));
        assert!(answers.try_recv().is_err());
        (next.sink)(News::Playlists(Vec::new()));
        assert!(matches!(answers.try_recv(), Ok(News::Playlists(_))));
    }

    #[test]
    fn writes_search_words_as_an_address() {
        assert_eq!(search_address(" paper  lanterns "), "spotify:search:paper++lanterns");
        assert_eq!(encoded("some.one/é"), "some.one%2F%C3%A9");
        assert_eq!(search_address("a/b?c:é"), "spotify:search:a%2Fb%3Fc%3A%C3%A9");
    }

    /// The page with more of them looks like the profile, only without the rest.
    #[test]
    fn reads_more_playlists_of_a_profile() {
        let entry = |i: usize| {
            json!({
                "uri": format!("spotify:playlist:{i:022}"), "name": format!("List {i}"), "followers_count": i,
                "image_url": "https://i.scdn.co/image/ab", "owner_name": "Someone", "owner_uri": "spotify:user:someone",
            })
        };
        let answer = json!({ "public_playlists": (0..200).map(entry).collect::<Vec<_>>() });
        let lists: Vec<Listed> = playlists_in(&answer).collect();
        assert_eq!((lists.len(), &*lists[199].name, lists[199].images.len()), (200, "List 199", 1));
        for strange in [json!({}), json!([]), json!({ "public_playlists": null }), json!({ "public_playlists": [7] })] {
            assert_eq!(playlists_in(&strange).count(), 0, "{strange}");
        }
    }

    #[test]
    fn reads_a_profile_with_and_without_a_picture() {
        let id = "2".repeat(22);
        let entry = |kind: &str, name: &str| json!({ "uri": format!("spotify:{kind}:{id}"), "name": name });
        let full = json!({
            "uri": "spotify:user:someone", "name": "Someone", "image_url": "https://i.scdn.co/image/ab",
            "followers_count": 3, "following_count": 7, "total_public_playlists_count": 12,
            "public_playlists": [entry("playlist", "Roads"), entry("playlist", ""), entry("album", "No playlist")],
            "recently_played_artists": [entry("artist", "Somebody"), { "uri": "spotify:artist:broken" }],
        });
        let read = |text: &str| read_profile(text.as_bytes(), "account");
        let profile = read(&full.to_string()).unwrap();
        assert_eq!((&*profile.name, profile.images.len(), profile.is_fixed), ("Someone", 1, false));
        assert_eq!((profile.followers, profile.following, profile.total), (Some(3), Some(7), Some(12)));
        assert_eq!((&*profile.account, &*profile.link), ("account", "https://open.spotify.com/user/account"));
        assert!(!profile.is_followed && profile.follows.is_none());
        let names: Vec<&str> = profile.playlists.iter().map(|playlist| &*playlist.name).collect();
        assert_eq!((names, profile.recent.len(), &*profile.recent[0].name), (vec!["Roads"], 1, "Somebody"));

        let bare = read(r#"{"name":"Someone","image_url":"","edit_image_disabled":true}"#).unwrap();
        assert!(bare.images.is_empty() && bare.is_fixed);
        assert_eq!((bare.followers, bare.total), (Some(0), Some(0)));
        let other = r#"{"name":"Someone","image_url":"https://example.com/me.jpg","edit_profile_disabled":true}"#;
        let other = read(other).unwrap();
        assert!(other.images.is_empty() && !other.is_fixed, "the name is fixed, but not the picture");
        assert_eq!(&*read(r#"{"uri":"spotify:user:account"}"#).unwrap().name, "account");
        assert!(["{}", "nonsense", r#"{"error":{"status":404}}"#].into_iter().all(|text| read(text).is_none()));
        assert!(read(r#"{"name":"Someone","is_following":true}"#).unwrap().is_followed);
    }

    #[test]
    fn reads_people_and_artists_in_one_list() {
        let artist = format!("spotify:artist:{}", "2".repeat(22));
        let answer = json!({ "profiles": [
            { "uri": artist, "name": "Somebody", "image_url": "https://i.scdn.co/image/ab", "followers_count": 1204,
              "is_following": true },
            { "uri": "spotify:user:some%20one%2F1", "name": "Some One", "image_url": "https://example.com/me.jpg" },
            { "uri": "spotify:user:nameless" },
            { "uri": "spotify:artist:broken", "name": "Broken" },
            { "uri": "spotify:user:", "name": "Nobody" },
            { "uri": artist },
            {},
        ] });
        let list = read_circle(answer.to_string().as_bytes()).unwrap();
        let names: Vec<_> = list.iter().map(|one| (&*one.name, one.images.len(), one.followers)).collect();
        assert_eq!(names, [("Somebody", 1, 1204), ("Some One", 0, 0), ("nameless", 0, 0)]);
        assert_eq!(list[0].who, Who::Artist(artist.parse().unwrap()));
        assert_eq!(list[1].who, Who::Person("some one/1".into()));
        assert_eq!(list[1].who.web_url(), "https://open.spotify.com/user/some%20one%2F1");
        assert_eq!(read_circle(b"{}"), Some(Vec::new()), "nobody is there");
        assert!(read_circle(b"nonsense").is_none() && read_circle(b"[]").is_none());
    }

    #[test]
    fn finds_the_radio_playlist() {
        let id = "1".repeat(22);
        let text =
            format!(r#"{{"total":2,"mediaItems":[{{"uri":"spotify:track:{id}"}},{{"uri":"spotify:playlist:{id}"}}]}}"#);
        assert_eq!(radio_list(text.as_bytes()).unwrap().kind(), Kind::Playlist);
        assert!(radio_list(b"{}").is_none() && radio_list(b"").is_none());
    }

    #[test]
    fn releases_are_newest_first_and_named_once() {
        let album = |name: &str, date: Option<&str>| {
            Arc::new(AlbumRef {
                uri: None,
                name: name.into(),
                kind: rustle_core::AlbumKind::Album,
                artists: [].into(),
                released: date.map(|date| date.parse().unwrap()),
                images: [].into(),
            })
        };
        let list = latest(vec![
            album("Old", Some("1999")),
            album("Unknown", None),
            album("New", Some("2026-11-02")),
            album("new", Some("2026-11-02")),
        ]);
        assert_eq!(list.iter().map(|album| &*album.name).collect::<Vec<_>>(), ["New", "Old", "Unknown"]);
    }

    #[test]
    fn reads_pages_and_skips_what_is_not_a_song() {
        let id = "1".repeat(22);
        let text = format!(
            r#"{{"tracks":[{{"uri":"spotify:track:{id}"}},{{"uri":"spotify:episode:{id}"}},{{"uid":"x"}}],"next_page_url":"hm://p/2"}}"#
        );
        let (songs, next) = page(text.as_bytes()).unwrap();
        assert_eq!((songs.len(), next.as_deref()), (1, Some("hm://p/2")));
        assert!(same_address(&songs[0]));
        assert_eq!(page(b"{}").unwrap(), (vec![], None));
        assert!(page(b"nonsense").is_none());
    }
}
