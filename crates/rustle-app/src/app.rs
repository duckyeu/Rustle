//! What the app knows, and what happens when something changes.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eframe::egui::{self, Color32, ColorImage, TextureHandle, TextureOptions};
use rustle_core::engine::{Command, Engine, Event, Problem};
use rustle_core::tuning::Tuning;
use rustle_core::{AlbumRef, Artist, Image, Kind, Playlist, Track, Uri};
use rustle_engine::soloist::Stage;
use rustle_motion::Swoosh;
use rustle_spotify::{Account, Change, Head, Library, Lyrics, News, Outcome, Profile, Reach, Source, Span, Together};
use rustle_win::SystemEvent;
use rustle_win::pick::pick_picture;
use rustle_win::speech::{Speech, speak};
use serde::{Deserialize, Serialize};

use crate::anim::Wash;
use crate::dialog::Dialog;
use crate::dj::{self, History, Slot, Week};
use crate::queue::{Queue, Repeat};
use crate::settings::Settings;
use crate::stats::Period;
use crate::whirl::Show;
use crate::{demo, discover, playback};

mod shelf;
mod stats;
mod together;

use shelf::Shelf;
pub use stats::{MOST_PLAYED, Stats, top_songs};
pub use together::{Busy, Party};

/// More textures than fit on screen by far, yet little enough memory.
const MOST_COVERS: usize = 400;
/// Playlists the DJ looks through, besides the liked songs.
const DJ_PLAYLISTS: usize = 6;
/// Seconds until the first try to connect again. Each later one waits twice as long, up to
/// a point.
const TRY_AGAIN: u64 = 5;
const LAST_DOUBLING: u32 = 4;
/// Changes are saved once the listener is done dragging.
const SAVE_AFTER: Duration = Duration::from_millis(800);
/// The player restarts for new sound settings, but only after this much silence.
const QUIET_FOR: Duration = Duration::from_secs(2);
/// Spotify counts a song as played after this time, and so does Rustle if nobody knows
/// why it was left.
const WORTH: Duration = Duration::from_secs(30);

pub enum Msg {
    News(News),
    Engine(Box<dyn Engine>),
    Event(Event),
    Stage(Stage),
    /// Getting the player ready did not work, or takes a while.
    Playback(Arc<str>),
    System(SystemEvent),
    /// The DJ finished talking.
    Spoken,
    /// Lyrics in Latin letters, line by line.
    Latin(Uri, Latin),
    /// The picture chosen for a playlist, if any.
    Picked(Uri, Option<PathBuf>),
}

/// Sends messages to the interface from any thread and wakes it up.
#[derive(Clone)]
pub struct Post {
    sender: Sender<Msg>,
    ctx: egui::Context,
}

impl Post {
    pub fn send(&self, message: Msg) {
        if self.sender.send(message).is_ok() {
            self.ctx.request_repaint();
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum View {
    Home,
    Discover,
    Settings,
    Lyrics,
    Albums,
    Stats,
    Page(Source),
}

/// The lyrics of a song, as far as they are here.
/// `None` for lines that need no other letters.
pub type Latin = Arc<[Option<String>]>;

pub enum Words {
    Asked,
    Here(Lyrics),
    Missing,
    Failed(Arc<str>),
}

/// One of the songs that come next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// It waits for everybody who listens together.
    Shared(usize),
    /// Counted over the songs added by hand, and then the rest of the list.
    Own(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    Plays,
    Newest,
}

/// Everything the listener can do. Drawing only collects these.
#[derive(Debug, Clone)]
pub enum Action {
    Open(View),
    /// Opens a page, or goes back if it is open already.
    Toggle(View),
    Back,
    Forward,
    Retry(Source),
    PlayPage(Source, Option<usize>),
    /// Plays a whole page, and loads it first if necessary.
    PlayAll(Source),
    Add(Track),
    RemoveAdded(usize),
    /// Plays one of the songs that come next.
    Jump(Place),
    /// Asks for a picture for a playlist.
    Picture(Uri),
    PlayPause,
    Next,
    Previous,
    /// From 0 to 1.
    Seek(f32),
    Volume(f32),
    Mute,
    Shuffle,
    Repeat,
    Dj,
    /// The DJ throws the set away and picks another one.
    OtherSongs,
    TogglePanel,
    SignIn,
    SignOut,
    /// Tries once more to reach Spotify.
    Reconnect,
    /// Shows or hides the lyrics in Latin letters.
    Romanize(bool),
    NeedCover(Arc<str>),
    Sort(Source, Order),
    Tune(Tuning),
    /// Restarts the player for the new sound, even while music is playing.
    TuneNow,
    Animations(bool),
    Autostart(bool),
    /// Likes a song, or takes the like back.
    Like(Track),
    /// Asks something before the library changes.
    Ask(Dialog),
    Change(Change),
    /// Copies a text and says so.
    Copy(String, &'static str),
    /// Switches lyrics on or off for good.
    Lyrics(bool),
    RetryLyrics,
    /// The lines chosen for sharing, from the first to before the last. `None` ends it.
    Quote(Option<(usize, usize)>),
    /// Lyrics on the whole screen.
    Immerse(bool),
    /// Saves an album, or takes it out of the library.
    Save(Arc<AlbumRef>),
    /// Opens or closes a folder in the library.
    Unfold(Arc<str>),
    /// Opens or closes the card for listening together.
    Friends,
    /// Opens that card with the link of a friend.
    Invited(String),
    Together(Together),
    /// How far back the statistics of this computer look, and those of Spotify.
    Period(Period),
    Span(Span),
    RetryFavourites,
}

/// A song on its way to another place, and the page and row it comes from.
pub struct Dragged {
    pub track: Track,
    /// `None` from the songs that come next.
    pub from: Option<(Source, usize)>,
}

/// The title of the page with the songs played last.
pub const RECENTLY: &str = "Recently played";
const RECENT: usize = 40;

/// What was played last, newest first. Stays on this computer.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Recent {
    pub songs: Vec<Track>,
    /// Playlists.
    pub lists: Vec<Uri>,
}

#[derive(Default)]
pub struct Page {
    pub head: Head,
    pub tracks: Vec<Track>,
    pub albums: Vec<Arc<AlbumRef>>,
    pub artists: Vec<Artist>,
    pub reach: Option<Reach>,
    pub order: Option<Order>,
    /// When the first songs arrived, for their entrance.
    pub since: Option<Instant>,
    /// When songs came, went or moved last.
    pub changed: Option<Instant>,
    pub complete: bool,
    pub failed: Option<Arc<str>>,
}

pub enum CoverState {
    Loading,
    Missing,
    /// With its average color, which tints the page around it.
    Ready(TextureHandle, Color32, Instant),
}

/// Ways to find music, beyond the listener's own lists.
#[derive(Default)]
pub struct Discoveries {
    /// Liked songs to start a radio from.
    pub seeds: Vec<Track>,
    /// Titles of the mixes. Their songs are ordinary pages.
    pub mixes: Vec<(String, String)>,
    pub releases: Vec<Arc<AlbumRef>>,
    pub similar: Vec<Artist>,
}

pub struct Dj {
    pub swoosh: Swoosh,
    /// In charge of the music, whether or not the stage is open.
    pub on: bool,
    pub line: String,
    pub speaking: Option<Speech>,
    pub set: Vec<(Slot, Track)>,
    host: dj::Host,
    greeted: bool,
    /// Started before the library was there.
    waiting: bool,
}

/// How far a change of the sound has come.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tuned {
    Done,
    /// Not saved yet.
    Changed,
    /// Waits for a pause, because the player has to restart for it.
    Waiting,
}

pub struct App {
    pub account: Account,
    pub playlists: Vec<Playlist>,
    pub pages: HashMap<Source, Page>,
    trail: Vec<View>,
    step: usize,
    pub covers: HashMap<Arc<str>, CoverState>,
    pub queue: Queue,
    pub playing: bool,
    position: Duration,
    position_at: Instant,
    /// How long the current song was heard until `position_at`, and whether it is in the
    /// history already.
    listened: Duration,
    noted: bool,
    /// Asked for, and not started yet.
    pub loading: Option<Uri>,
    /// Songs that came from outside, once their names are known. `None` while they are not.
    named: HashMap<Uri, Option<Track>>,
    /// Plays already, but its name is not known yet.
    foreign: Option<Uri>,
    pub party: Party,
    pub volume: f32,
    unmuted: f32,
    pub quality: Arc<str>,
    /// Shown above the player until it is solved.
    pub notice: Option<Arc<str>>,
    /// Shown above the player for a moment.
    pub said: Option<(Arc<str>, Instant)>,
    pub dialog: Option<Dialog>,
    pub words: Option<(Uri, Words)>,
    pub words_at: Instant,
    pub quote: Option<(usize, usize)>,
    liked: HashSet<Uri>,
    /// The saved albums, or why they are missing. `None` while they are on their way.
    pub albums: Option<Result<Vec<Arc<AlbumRef>>, Arc<str>>>,
    pub immersed: bool,
    /// The window for choosing a picture is open.
    picking: bool,
    /// The colors of each cover for backgrounds.
    pub washes: HashMap<Arc<str>, Wash>,
    pub dj: Dj,
    pub panel: bool,
    pub search: String,
    pub filter: String,
    pub focus_search: bool,
    pub reduced: bool,
    /// The window comes and goes with a short show.
    pub show: Show,
    pub discoveries: Discoveries,
    /// When the page on screen was opened, and which way it came from: 1 is forward.
    pub view_at: Instant,
    pub view_from: f32,
    /// When the current song started, and whether it came from ahead (1) or behind (-1).
    pub song_at: Instant,
    pub song_from: f32,
    /// How often songs were played on Spotify, as far as it is known.
    pub plays: HashMap<Uri, u64>,
    pub settings: Settings,
    pub autostart: bool,
    /// Name and picture of the account.
    pub profile: Option<Profile>,
    /// What the next start will show at first.
    shelf: Shelf,
    /// How often connecting did not work since the last time it did, and when to try again.
    tries: u32,
    try_at: Option<Instant>,
    /// When changed settings are written down.
    save_at: Option<Instant>,
    tuning: Tuned,
    play_when_ready: Option<Source>,
    history: History,
    /// How often the current song was heard before.
    pub times: usize,
    /// What Home needs to know about it, up to date whenever Home is opened.
    pub week: Week,
    pub stats: Stats,
    pub recent: Recent,
    pub latin: Option<(Uri, Latin)>,
    /// The hour of the day. Tests set their own.
    pub hour: fn() -> u8,
    post: Post,
    inbox: Receiver<Msg>,
    engine: Option<Box<dyn Engine>>,
    library: Option<Library>,
    folder: PathBuf,
    is_demo: bool,
}

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs() as i64)
}

fn seed() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(1, |time| time.as_nanos() as u64) | 1
}

impl App {
    pub fn new(ctx: &egui::Context, folder: PathBuf, is_demo: bool) -> Self {
        crate::theme::install(ctx);
        let (sender, inbox) = channel();
        let post = Post { sender, ctx: ctx.clone() };
        let history = if is_demo { History::default() } else { History::load(&folder) };
        let recent = std::fs::read(folder.join("recent.json")).ok().filter(|_| !is_demo);
        let recent = recent.and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        let settings = if is_demo { Settings::default() } else { Settings::load(&folder) };
        let shelf = if is_demo { Shelf::default() } else { Shelf::load(&folder) };
        let program = std::env::current_exe().ok().filter(|_| !is_demo);
        let mut app = Self {
            account: Account::Connecting,
            playlists: shelf.playlists.clone(),
            pages: HashMap::new(),
            trail: vec![View::Home],
            step: 0,
            covers: HashMap::new(),
            queue: Queue::default(),
            playing: false,
            position: Duration::ZERO,
            position_at: Instant::now(),
            listened: Duration::ZERO,
            noted: true,
            loading: None,
            named: HashMap::new(),
            foreign: None,
            party: Party::default(),
            volume: settings.volume.unwrap_or(0.7),
            unmuted: settings.volume.filter(|volume| *volume > 0.0).unwrap_or(0.7),
            quality: "".into(),
            notice: None,
            said: None,
            dialog: None,
            words: None,
            words_at: Instant::now(),
            quote: None,
            liked: HashSet::new(),
            albums: None,
            immersed: false,
            picking: false,
            washes: HashMap::new(),
            dj: Dj {
                swoosh: Swoosh::default(),
                on: false,
                line: String::new(),
                speaking: None,
                set: Vec::new(),
                host: dj::Host::default(),
                greeted: false,
                waiting: false,
            },
            panel: true,
            search: String::new(),
            filter: String::new(),
            focus_search: false,
            reduced: !(settings.animations && rustle_win::animations_enabled()),
            show: Show::Coming(0.0),
            discoveries: Discoveries::default(),
            view_at: Instant::now(),
            view_from: 1.0,
            song_at: Instant::now(),
            song_from: 1.0,
            plays: HashMap::new(),
            settings,
            autostart: program.is_some_and(|exe| rustle_win::autostart::is_enabled(&exe).unwrap_or(false)),
            profile: shelf.profile.clone(),
            shelf,
            tries: 0,
            try_at: None,
            save_at: None,
            tuning: Tuned::Done,
            play_when_ready: None,
            history,
            times: 0,
            week: Week::default(),
            stats: Stats::default(),
            recent,
            latin: None,
            hour: rustle_win::local_hour,
            post,
            inbox,
            engine: None,
            library: None,
            folder,
            is_demo,
        };
        app.connect();
        app.summarize();
        app
    }

    fn connect(&mut self) {
        let events = self.post.clone();
        if self.is_demo {
            self.engine = Some(Box::new(demo::engine(Arc::new(move |event| events.send(Msg::Event(event))))));
            self.account = Account::Online;
            self.news(demo::library());
            self.news(demo::profile());
            self.news(demo::saved());
            self.news(demo::added());
            self.open(&Source::Liked);
            return;
        }
        playback::start(self.folder.join("soloist"), (self.settings.tuning, self.settings.volume), events.clone());
        match Library::start(self.folder.clone(), Arc::new(move |news| events.send(Msg::News(news)))) {
            Ok(library) => self.library = Some(library),
            Err(_) => self.account = Account::Failed("Windows did not let Rustle start its library.".into()),
        }
    }

    pub fn post(&self) -> Post {
        self.post.clone()
    }

    pub fn view(&self) -> &View {
        &self.trail[self.step]
    }

    pub fn can_go(&self, forward: bool) -> bool {
        if forward { self.step + 1 < self.trail.len() } else { self.step > 0 }
    }

    pub fn length(&self) -> Duration {
        self.queue.current().map_or(Duration::ZERO, |track| track.length.duration())
    }

    pub fn position(&self) -> Duration {
        let gone = if self.playing { self.position_at.elapsed() } else { Duration::ZERO };
        (self.position + gone).min(self.length())
    }

    pub fn is_liked(&self, uri: Uri) -> bool {
        self.liked.contains(&uri)
    }

    pub fn playlist(&self, uri: Uri) -> Option<&Playlist> {
        self.playlists.iter().find(|playlist| playlist.uri == uri)
    }

    /// Every change of the position goes through here. The time until then was listened to.
    fn mark(&mut self, position: Duration, playing: bool) {
        self.listened = self.heard();
        (self.position, self.position_at, self.playing) = (position, Instant::now(), playing);
    }

    /// How long the current song has been heard, without what was jumped over.
    fn heard(&self) -> Duration {
        self.listened + self.position().saturating_sub(self.position)
    }

    fn say(&mut self, text: impl Into<Arc<str>>) {
        self.said = Some((text.into(), Instant::now()));
    }

    fn command(&self, command: Command) {
        if let Some(engine) = &self.engine {
            engine.send(command);
        }
    }

    /// Takes in everything that arrived since the last frame.
    pub fn receive(&mut self) -> Vec<SystemEvent> {
        self.save_and_tune();
        self.look_around();
        if self.try_at.take_if(|at| *at <= Instant::now()).is_some() {
            self.ask(Library::reconnect);
        }
        let mut system = Vec::new();
        while let Ok(message) = self.inbox.try_recv() {
            match message {
                Msg::News(news) => self.news(news),
                Msg::Engine(engine) => {
                    self.engine = Some(engine);
                    self.notice = None;
                    self.share_again();
                }
                Msg::Event(event) => self.event(event),
                Msg::Stage(stage) => self.stage(stage),
                Msg::Playback(text) => self.notice = Some(text),
                Msg::System(event) => system.push(event),
                Msg::Spoken => self.spoken(),
                Msg::Latin(song, lines) => self.latin = Some((song, lines)),
                Msg::Picked(playlist, file) => {
                    self.picking = false;
                    if let Some(file) = file {
                        self.say("Uploading the picture ...");
                        self.change(Change::Picture { playlist, file });
                    }
                }
            }
        }
        self.want_lyrics();
        self.keep_counting();
        system
    }

    fn news(&mut self, news: News) {
        match news {
            News::Account(account) => {
                if account != Account::Connecting {
                    self.try_at = None;
                }
                if let Account::Offline(reason) = &account {
                    let wait = Duration::from_secs(TRY_AGAIN << self.tries.min(LAST_DOUBLING));
                    (self.tries, self.try_at) = (self.tries + 1, Some(Instant::now() + wait));
                    self.post.ctx.request_repaint_after(wait);
                    self.notice = Some(format!("{reason} Trying again ...").into());
                } else if account != Account::Connecting && std::mem::take(&mut self.tries) > 0 {
                    self.notice = None;
                }
                if account == Account::Online {
                    self.ask(|library| library.playlists());
                    self.open(&Source::Liked);
                    // A group may have begun on the phone.
                    self.look_in(Duration::ZERO);
                }
                if account == Account::SignedOut {
                    self.disband();
                    self.playlists.clear();
                    self.pages.clear();
                    self.liked.clear();
                    (self.words, self.dialog, self.albums) = (None, None, None);
                    (self.profile, self.shelf) = (None, Shelf::default());
                    if !self.is_demo {
                        Shelf::forget(&self.folder);
                    }
                    (self.discoveries, self.stats) = (Discoveries::default(), Stats::default());
                    (self.trail, self.step) = (vec![View::Home], 0);
                }
                self.account = account;
            }
            News::Playlists(playlists) => {
                self.playlists = playlists;
                self.keep_library();
            }
            News::Head(source, head) => self.pages.entry(source).or_default().head = head,
            News::Songs(source, songs) => {
                if source == Source::Liked {
                    self.liked.extend(songs.iter().map(|song| song.uri));
                }
                let page = self.pages.entry(source).or_default();
                page.since.get_or_insert_with(Instant::now);
                page.tracks.extend(songs);
            }
            News::Albums(source, albums) => self.pages.entry(source).or_default().albums.extend(albums),
            News::Artists(source, artists) => self.pages.entry(source).or_default().artists.extend(artists),
            News::Reach(source, reach) => self.pages.entry(source).or_default().reach = Some(reach),
            News::Plays(plays) => {
                self.plays.extend(plays);
                let by_plays = |page: &&mut Page| page.order == Some(Order::Plays);
                for page in self.pages.values_mut().filter(by_plays) {
                    sort(&mut page.tracks, Order::Plays, &self.plays);
                    page.changed = Some(Instant::now());
                }
            }
            // The settings file of the player holds the same choices.
            News::Tuned(_) => {}
            News::Profile(profile) => {
                self.profile = Some(profile);
                self.keep_library();
            }
            News::Saved(albums) => self.albums = Some(albums),
            News::Changed(change, outcome) => self.changed(change, outcome),
            News::Named(asked, songs) => self.name(&asked, songs),
            News::Together(ask, group) => self.gathered(ask, group),
            News::Added(songs) => self.take_added(songs),
            News::Favourites(span, answer) => self.take_favourites(span, answer),
            News::Lyrics(song, answer) => {
                let words = match answer {
                    Ok(Some(lyrics)) => {
                        self.rewrite(song, &lyrics);
                        Words::Here(lyrics)
                    }
                    Ok(None) => Words::Missing,
                    Err(reason) => Words::Failed(reason),
                };
                // Another song may be playing by now.
                if self.words.as_ref().is_some_and(|(asked, _)| *asked == song) {
                    (self.words, self.words_at) = (Some((song, words)), Instant::now());
                }
            }
            News::Releases(albums) => self.discoveries.releases = albums,
            News::Similar(artists) => self.discoveries.similar = artists,
            News::Complete(source) => {
                let page = self.pages.entry(source.clone()).or_default();
                page.complete = true;
                if matches!(source, Source::Search(_)) {
                    page.albums = albums_of(&page.tracks);
                }
                if source == Source::Liked {
                    if self.is_demo {
                        for (track, at, skipped, ms) in demo::history(now(), rustle_win::today(now())) {
                            self.history.add(&track, at, skipped, ms);
                        }
                    }
                    self.count_again();
                    self.discover();
                    self.summarize();
                }
                if self.play_when_ready.as_ref() == Some(&source) {
                    self.play_when_ready = None;
                    self.play_page(&source, None);
                }
                if self.dj.waiting && !self.library_loading() {
                    self.next_set();
                }
            }
            News::Failed(source, reason) => self.pages.entry(source).or_default().failed = Some(reason),
            News::Cover(url, cover) => {
                let wash = cover.as_ref().map(washed);
                let state = cover.map_or(CoverState::Missing, |cover| {
                    let size = [cover.width as usize, cover.height as usize];
                    let picture = ColorImage::from_rgba_unmultiplied(size, &cover.rgba);
                    CoverState::Ready(
                        self.post.ctx.load_texture(&*url, picture, TextureOptions::LINEAR),
                        average(&cover.rgba),
                        Instant::now(),
                    )
                });
                if self.covers.len() > MOST_COVERS {
                    // Whatever is on screen asks again, and comes from the disk.
                    self.covers.retain(|_, state| matches!(state, CoverState::Loading));
                    self.washes.clear();
                }
                if let Some(wash) = wash {
                    self.washes.insert(url.clone(), wash);
                }
                self.covers.insert(url, state);
            }
        }
    }

    /// Prepares the mixes and asks for new music, once the liked songs are known.
    fn discover(&mut self) {
        let Some(liked) = self.pages.get(&Source::Liked).map(|page| &page.tracks) else { return };
        let mixes = discover::mixes(liked, &self.history.songs(), seed());
        self.discoveries.seeds = discover::seeds(liked, 14, seed());
        let artists: Vec<Uri> = discover::top_artists(liked).into_iter().take(16).map(|(uri, _)| uri).collect();
        let picks = discover::picks(liked, &self.history.songs(), 12, seed());
        self.discoveries.mixes = mixes.iter().map(|mix| (mix.title.clone(), mix.about.clone())).collect();
        let about = "Liked songs you haven't played in Rustle lately".to_owned();
        let picks = (!picks.is_empty()).then(|| discover::Mix { title: discover::PICKS.into(), about, tracks: picks });
        for mix in mixes.into_iter().chain(picks) {
            let images = mix.tracks[0].album.images.clone();
            let head = Head { title: mix.title.clone(), subtitle: mix.about, images, total: mix.tracks.len() };
            let since = Some(Instant::now());
            let page = Page { head, tracks: mix.tracks, since, complete: true, ..Page::default() };
            self.pages.insert(Source::Mix(mix.title), page);
        }
        if self.is_demo {
            demo::discoveries().into_iter().for_each(|news| self.news(news));
        } else if !artists.is_empty() {
            self.ask(|library| library.discover(artists));
        }
    }

    fn play_page(&mut self, source: &Source, start: Option<usize>) {
        let Some(tracks) = self.pages.get(source).map(|page| page.tracks.clone()) else { return };
        let start = if self.queue.shuffle { start } else { start.or(Some(0)) };
        self.dj_off();
        self.skipped();
        if let Source::Item(uri) = source
            && uri.kind() == Kind::Playlist
        {
            self.recent.lists.retain(|list| list != uri);
            self.recent.lists.insert(0, *uri);
            self.recent.lists.truncate(12);
            self.save_recent();
        }
        if let Some(track) = self.queue.play(tracks, start, seed()) {
            self.load(&track);
        }
    }

    /// Writes down what the next start shows first, if anything about it is new.
    fn keep_library(&mut self) {
        let is_same = self.shelf.playlists == self.playlists && self.shelf.profile == self.profile;
        if self.is_demo || is_same || self.account != Account::Online {
            return;
        }
        self.shelf = Shelf { playlists: self.playlists.clone(), profile: self.profile.clone() };
        self.shelf.save(&self.folder);
    }

    fn save_recent(&self) {
        if self.is_demo {
            return;
        }
        if let Ok(text) = serde_json::to_vec(&self.recent) {
            let _ = std::fs::write(self.folder.join("recent.json"), text);
        }
    }

    /// Prepares what Home shows about the last days.
    fn summarize(&mut self) {
        self.week = self.history.week(rustle_win::today(now()).0);
        if self.recent.songs.is_empty() {
            // Older versions only kept which songs were played, not what they look like.
            let Some(liked) = self.pages.get(&Source::Liked) else { return };
            let known: HashMap<Uri, &Track> = liked.tracks.iter().map(|track| (track.uri, track)).collect();
            let found = self.history.lately().filter_map(|uri| known.get(&uri).map(|track| (*track).clone()));
            self.recent.songs = found.take(RECENT).collect();
        }
        if self.recent.songs.is_empty() {
            return;
        }
        let tracks = self.recent.songs.clone();
        let head = Head {
            title: RECENTLY.into(),
            subtitle: "In Rustle, newest first".into(),
            images: tracks[0].album.images.clone(),
            total: tracks.len(),
        };
        let page = Page { head, tracks, since: Some(Instant::now()), complete: true, ..Page::default() };
        self.pages.insert(Source::Mix(RECENTLY.into()), page);
    }

    /// Asks Windows for the lyrics in Latin letters, on a thread of its own.
    fn rewrite(&mut self, song: Uri, lyrics: &Lyrics) {
        self.latin = None;
        let lines: Vec<Arc<str>> = lyrics.lines.iter().map(|line| line.text.clone()).collect();
        let post = self.post.clone();
        std::thread::spawn(move || {
            let lines: Vec<&str> = lines.iter().map(|line| &**line).collect();
            let latin = rustle_win::latin(&lines);
            if latin.iter().any(Option::is_some) {
                post.send(Msg::Latin(song, latin.into()));
            }
        });
    }

    fn ask(&self, question: impl FnOnce(&Library)) {
        if let Some(library) = &self.library {
            question(library);
        }
    }

    /// Loads a page unless it is there already.
    fn open(&mut self, source: &Source) {
        if self.pages.get(source).is_some_and(|page| page.failed.is_none()) {
            return;
        }
        self.pages.insert(source.clone(), Page::default());
        if *source == Source::Liked {
            self.liked.clear();
        }
        if self.is_demo {
            for news in demo::open(source) {
                self.news(news);
            }
        } else {
            self.ask(|library| library.open(source.clone()));
        }
    }

    /// Reads a page again after a change that did not go as expected.
    fn reopen(&mut self, source: &Source) {
        if self.pages.remove(source).is_some() {
            self.open(source);
        }
    }

    /// Gets the lyrics of the current song while they are on screen.
    fn want_lyrics(&mut self) {
        if !self.settings.lyrics || *self.view() != View::Lyrics {
            return;
        }
        let Some(song) = self.queue.current().map(|track| track.uri) else { return };
        if self.words.as_ref().is_some_and(|(asked, _)| *asked == song) {
            return;
        }
        (self.words, self.quote) = (Some((song, Words::Asked)), None);
        if self.is_demo {
            self.news(demo::lyrics(song));
        } else {
            self.ask(|library| library.lyrics(song));
        }
    }

    fn change(&mut self, change: Change) {
        if let Change::Move { playlist, song, after } = &change {
            self.relocate(*playlist, *song, *after);
        }
        if self.is_demo {
            let has = |playlist, song| {
                self.pages.get(&Source::Item(playlist)).is_some_and(|page| songs(page).any(|uri| uri == song))
            };
            let news = demo::change(change, has);
            self.news(news);
        } else {
            self.ask(|library| library.change(change));
        }
    }

    /// Shows the change at once. If Spotify refuses it, the list is read again.
    fn like(&mut self, track: Track) {
        let Some(page) = self.pages.get_mut(&Source::Liked).filter(|page| page.complete) else {
            return self.say("Your liked songs are still loading. Try again in a moment.");
        };
        let uri = track.uri;
        let like = self.liked.insert(uri);
        if like {
            page.tracks.insert(0, track);
        } else {
            self.liked.remove(&uri);
            page.tracks.retain(|track| track.uri != uri);
        }
        page.changed = Some(Instant::now());
        page.head.total = page.tracks.len();
        self.note_like(uri, like);
        self.change(Change::Like(uri, like));
    }

    pub fn is_saved(&self, album: Uri) -> bool {
        matches!(&self.albums, Some(Ok(albums)) if albums.iter().any(|saved| saved.uri == Some(album)))
    }

    fn save_album(&mut self, album: Arc<AlbumRef>) {
        let (Some(uri), Some(Ok(albums))) = (album.uri, &mut self.albums) else {
            return self.say("Your albums are still loading. Try again in a moment.");
        };
        let before = albums.len();
        albums.retain(|saved| saved.uri != Some(uri));
        let save = albums.len() == before;
        if save {
            albums.insert(0, album);
        }
        self.change(Change::Like(uri, save));
    }

    /// Shows a song at its new place before Spotify has answered.
    fn relocate(&mut self, playlist: Uri, song: (Uri, usize), after: Option<(Uri, usize)>) {
        let Some(page) = self.pages.get_mut(&Source::Item(playlist)) else { return };
        let find = |(uri, copy): (Uri, usize)| {
            let mut places = page.tracks.iter().enumerate().filter(|(_, track)| track.uri == uri);
            places.nth(copy).map(|(index, _)| index)
        };
        let (Some(from), target) = (find(song), after.map(find)) else { return };
        let to = match target {
            None => 0,
            Some(Some(index)) => index + 1 - usize::from(index >= from),
            Some(None) => return,
        };
        let track = page.tracks.remove(from);
        page.tracks.insert(to, track);
        page.changed = Some(Instant::now());
    }

    fn track(&self, uri: Uri) -> Option<&Track> {
        let pages = self.pages.values().flat_map(|page| &page.tracks);
        self.queue.current().into_iter().chain(pages).find(|track| track.uri == uri)
    }

    /// Spotify has answered a change: what is on screen follows.
    fn changed(&mut self, change: Change, outcome: Result<Outcome, Arc<str>>) {
        let outcome = match outcome {
            Ok(outcome) => outcome,
            Err(reason) => return self.not_changed(&change, &reason),
        };
        match change {
            Change::Like(uri, saved) if uri.kind() == Kind::Album => {
                self.say(if saved { "Added to your albums" } else { "Removed from your albums" });
            }
            Change::Move { .. } => {}
            Change::Like(_, true) => self.say("Added to your liked songs"),
            Change::Like(_, false) => self.say("Removed from your liked songs"),
            Change::Create { name, songs } => {
                let Outcome::Created(uri) = outcome else { return };
                let tracks: Vec<Track> = songs.iter().filter_map(|song| self.track(*song).cloned()).collect();
                let images = tracks.first().map(|track| track.album.images.clone()).unwrap_or_default();
                let head = Head { title: name.clone(), images: images.clone(), total: tracks.len(), ..Head::default() };
                self.enlist(uri, &head, true);
                let since = Some(Instant::now());
                let page = Page { head, tracks, since, complete: true, ..Page::default() };
                self.pages.insert(Source::Item(uri), page);
                self.say(format!("Created {name}"));
                if songs.is_empty() {
                    self.go(View::Page(Source::Item(uri)));
                }
            }
            Change::Add { playlist, songs, .. } => {
                let name = self.playlist(playlist).map(|playlist| playlist.name.to_string()).unwrap_or_default();
                if outcome == Outcome::Already {
                    self.dialog = Some(Dialog::Twice { playlist, name, songs });
                    return;
                }
                let tracks: Vec<Track> = songs.iter().filter_map(|song| self.track(*song).cloned()).collect();
                if let Some(page) = self.pages.get_mut(&Source::Item(playlist)).filter(|page| page.complete) {
                    page.tracks.extend(tracks);
                    page.changed = Some(Instant::now());
                }
                self.count(playlist, songs.len() as i64);
                self.say(format!("Added to {name}"));
            }
            Change::Remove { playlist, song, copy } => {
                if let Some(page) = self.pages.get_mut(&Source::Item(playlist)) {
                    let place = page.tracks.iter().enumerate().filter(|(_, track)| track.uri == song).nth(copy);
                    if let Some(index) = place.map(|(index, _)| index) {
                        page.tracks.remove(index);
                        page.changed = Some(Instant::now());
                    }
                }
                self.count(playlist, -1);
                self.say("Removed from the playlist");
            }
            Change::Rename { playlist, name } => {
                if let Some(entry) = self.playlists.iter_mut().find(|entry| entry.uri == playlist) {
                    entry.name = name.as_str().into();
                }
                if let Some(page) = self.pages.get_mut(&Source::Item(playlist)) {
                    page.head.title = name;
                }
            }
            Change::Picture { playlist, .. } => {
                let Outcome::Pictured(url) = outcome else { return };
                let images: Arc<[Image]> = [Image { url, width: 640 }].into();
                if let Some(entry) = self.playlists.iter_mut().find(|entry| entry.uri == playlist) {
                    entry.images = images.clone();
                }
                if let Some(page) = self.pages.get_mut(&Source::Item(playlist)) {
                    page.head.images = images;
                }
                self.say("The playlist has a new picture");
            }
            Change::Keep { playlist, keep: true } => {
                if let Some(head) = self.pages.get(&Source::Item(playlist)).map(|page| page.head.clone()) {
                    self.enlist(playlist, &head, false);
                }
                self.say("Added to your library");
            }
            Change::Keep { playlist, keep: false } => {
                self.playlists.retain(|entry| entry.uri != playlist);
                let view = View::Page(Source::Item(playlist));
                if *self.view() == view {
                    self.go(View::Home);
                }
                self.say("Removed from your library");
            }
        }
    }

    fn not_changed(&mut self, change: &Change, reason: &str) {
        self.say(format!("That did not work. {reason}"));
        match change {
            Change::Like(uri, _) if uri.kind() == Kind::Track => self.reopen(&Source::Liked),
            Change::Add { playlist, .. } | Change::Remove { playlist, .. } | Change::Move { playlist, .. } => {
                self.reopen(&Source::Item(*playlist));
            }
            // Part of it may have worked.
            Change::Like(..)
            | Change::Create { .. }
            | Change::Rename { .. }
            | Change::Picture { .. }
            | Change::Keep { .. } => self.ask(Library::playlists),
        }
    }

    /// Puts a playlist at the top of the library, where Spotify puts it too.
    fn enlist(&mut self, uri: Uri, head: &Head, owned: bool) {
        let playlist = Playlist {
            uri,
            name: head.title.as_str().into(),
            description: head.subtitle.as_str().into(),
            owner_id: "".into(),
            owner_name: "".into(),
            images: head.images.clone(),
            total: head.total as u32,
            public: false,
            collaborative: false,
            owned,
            editable: owned,
            folders: Arc::default(),
            snapshot: "".into(),
        };
        self.playlists.retain(|entry| entry.uri != uri);
        self.playlists.insert(0, playlist);
    }

    fn count(&mut self, playlist: Uri, more: i64) {
        if let Some(entry) = self.playlists.iter_mut().find(|entry| entry.uri == playlist) {
            entry.total = entry.total.saturating_add_signed(more as i32);
        }
        if let Some(page) = self.pages.get_mut(&Source::Item(playlist)) {
            page.head.total = page.head.total.saturating_add_signed(more as isize);
        }
    }

    fn cover(&mut self, url: Arc<str>) {
        if self.covers.contains_key(&url) {
            return;
        }
        self.covers.insert(url.clone(), CoverState::Loading);
        if self.is_demo {
            self.news(News::Cover(url.clone(), Some(demo::cover(&url))));
        } else {
            self.ask(|library| library.cover(url));
        }
    }

    fn event(&mut self, event: Event) {
        match event {
            Event::Ready(_) => self.notice = None,
            Event::Started(uri) => self.started(uri),
            Event::Position { position, playing } => self.mark(position, playing),
            Event::Finished(_) => {
                self.remember(false);
                self.mark(Duration::ZERO, false);
                if self.dj.on {
                    self.next_set();
                }
            }
            Event::Volume(volume) => {
                self.volume = volume;
                self.keep_volume();
            }
            Event::Quality(quality) => self.quality = quality,
            Event::Coming(songs) => self.coming(songs),
            Event::Length(_) => {}
            Event::Problem(problem) => self.problem(problem),
        }
    }

    fn started(&mut self, uri: Uri) {
        (self.notice, self.foreign) = (None, None);
        let is_current = self.queue.current().is_some_and(|track| track.uri == uri);
        let is_next = !self.is_guest() && self.queue.next().is_some_and(|track| track.uri == uri);
        let is_asked = self.loading.take() == Some(uri) && is_current;
        if !is_asked {
            self.song_from = 1.0;
        }
        if is_asked {
            // It has begun, and everything about it is known already.
        } else if is_next {
            self.over();
            self.queue.advance(false);
        } else if is_current {
            self.over(); // Once more from the start.
        } else {
            self.follow(uri);
        }
        self.song_at = Instant::now();
        self.mark(Duration::ZERO, true);
        (self.listened, self.noted) = (Duration::ZERO, self.foreign.is_some());
        self.times = self.queue.current().map_or(0, |track| self.history.times(track));
        self.announce_next();
    }

    /// Somebody chose another song: the listener on a phone, or a friend in the group.
    fn follow(&mut self, uri: Uri) {
        if self.is_shared() {
            self.over();
        } else {
            self.dj_off();
            self.skipped();
            // Maybe a group began there, too.
            self.look_in(Duration::ZERO);
        }
        if self.is_host() && self.queue.follow(uri) {
            return;
        }
        match self.known(uri).cloned() {
            Some(track) => self.visit(track),
            None => {
                self.foreign = Some(uri);
                self.look_up(vec![uri]);
            }
        }
    }

    /// Shows a song from outside as the one that plays.
    fn visit(&mut self, track: Track) {
        if self.is_shared() { self.queue.visit(track) } else { self.queue.replace(track) }
    }

    fn known(&self, uri: Uri) -> Option<&Track> {
        self.track(uri).or_else(|| self.named.get(&uri)?.as_ref())
    }

    /// Asks for the names of songs that came from outside.
    fn look_up(&mut self, mut songs: Vec<Uri>) {
        songs.retain(|song| !self.named.contains_key(song));
        if songs.is_empty() {
            return;
        }
        self.named.extend(songs.iter().map(|song| (*song, None)));
        if self.is_demo {
            self.name(&songs, demo::named(&songs));
        } else {
            self.ask(|library| library.songs(songs));
        }
    }

    /// The names have arrived, as far as Spotify knows them.
    fn name(&mut self, asked: &[Uri], songs: Vec<Track>) {
        // Those without an answer may be asked about again.
        asked.iter().for_each(|song| drop(self.named.remove(song)));
        for track in songs {
            let waiting = self.party.waiting.iter_mut().filter(|song| song.uri == track.uri);
            waiting.for_each(|song| song.track = Some(track.clone()));
            if self.foreign.take_if(|song| *song == track.uri).is_some() {
                self.visit(track.clone());
                (self.noted, self.times) = (false, self.history.times(&track));
                self.announce_next();
            }
            self.named.insert(track.uri, Some(track));
        }
        self.count_again();
    }

    /// The page of an artist of whom only the name is known, or a search for it.
    pub fn artist_page(&self, name: &str) -> Source {
        let mut artists = self.pages.values().flat_map(|page| &page.tracks).flat_map(|track| track.artists.iter());
        let found = artists.find_map(|artist| artist.uri.filter(|_| *artist.name == *name));
        found.map_or_else(|| Source::Search(name.into()), Source::Item)
    }

    /// What Rustle plays next. A guest leaves that to the others.
    fn announce_next(&self) {
        let next = self.queue.next().filter(|_| !self.is_guest());
        self.command(Command::SetNext(next.map(|track| track.uri)));
    }

    fn stage(&mut self, stage: Stage) {
        match stage {
            Stage::Starting | Stage::Ready => self.notice = None,
            Stage::WaitingForPairing => {
                self.notice =
                    Some("One step left: play a song in the Spotify app and choose Rustle as the device.".into());
            }
            Stage::KeyRejected => {
                self.notice = Some(
                    "Spotify does not accept the saved key. Run rustle-playback-check.exe and enter a new one.".into(),
                );
            }
            Stage::Stopped => self.mark(self.position(), false),
        }
    }

    fn problem(&mut self, problem: Problem) {
        let text: Arc<str> = match problem {
            Problem::Unavailable(_) => {
                // Try the next one, but do not run through a whole list that is unavailable.
                let first_time = self.notice.is_none();
                self.notice = Some("Spotify could not play that song.".into());
                if first_time && let Some(next) = self.queue.advance(true) {
                    self.load(&next);
                }
                return;
            }
            Problem::NeedsSetup => "Playback is not set up yet. Run rustle-playback-check.exe once.".into(),
            Problem::NeedsUpdate => {
                self.engine = None;
                playback::update(
                    self.folder.join("soloist"),
                    (self.settings.tuning, self.settings.volume),
                    self.post.clone(),
                );
                "Getting the current version of Spotify's player ...".into()
            }
            Problem::NeedsPremium => "Playing music needs Spotify Premium.".into(),
            Problem::Offline => "The connection to Spotify is down. Trying again ...".into(),
            Problem::Crashed { .. } => "Spotify's player stopped. Starting it again ...".into(),
            Problem::Other(text) => text,
        };
        self.notice = Some(text);
    }

    fn load(&mut self, track: &Track) {
        self.song_from = 1.0;
        self.mark(Duration::ZERO, false);
        (self.listened, self.noted, self.foreign) = (Duration::ZERO, false, None);
        self.loading = Some(track.uri);
        let next = self.queue.next().map(|track| track.uri);
        self.command(Command::Load { item: track.uri, position: Duration::ZERO, playing: true, next });
        if self.engine.is_none() && self.notice.is_none() {
            self.notice = Some("The player is still starting. Try again in a moment.".into());
        }
    }

    /// The window closes. What was heard of the last song counts too, and so does a setting
    /// that was changed a moment ago.
    pub fn leave(&mut self) {
        if self.heard() >= WORTH {
            self.remember(false);
        }
        if self.save_at.take().is_some() && !self.is_demo {
            self.settings.save(&self.folder);
        }
        self.keep_library();
    }

    /// Notes what became of the current song, for the DJ and the statistics.
    fn remember(&mut self, skipped: bool) {
        let heard = self.heard();
        let Some(track) = self.queue.current().filter(|_| !self.noted).cloned() else { return };
        self.noted = true;
        self.history.add(&track, now(), skipped, (heard.as_millis() as u32).max(1));
        // A song that was only touched on the way to another one was not played.
        if !skipped || heard >= WORTH {
            self.recent.songs.retain(|song| song.uri != track.uri);
            self.recent.songs.insert(0, track);
            self.recent.songs.truncate(RECENT);
            self.save_recent();
        }
        self.summarize();
        self.count_again();
        if !self.is_demo {
            self.history.save_last(&self.folder);
        }
    }

    pub fn act(&mut self, action: Action, time: f64, dj_button: f32) {
        match action {
            Action::Open(view) => {
                if let View::Page(source) = &view {
                    self.open(source);
                }
                self.dj_stage(false, time, dj_button);
                let searching = |view: &View| matches!(view, View::Page(Source::Search(_)));
                if *self.view() == view {
                    return;
                }
                if searching(self.view()) && searching(&view) {
                    // Typing on is one search, not one step per letter.
                    self.trail[self.step] = view;
                    return;
                }
                self.go(view);
            }
            Action::Toggle(view) => {
                // Behind the DJ's stage nobody sees that the page is open.
                let is_open = *self.view() == view && !self.dj.swoosh.is_open();
                let action = match is_open {
                    true if self.can_go(false) => Action::Back,
                    true => Action::Open(View::Home),
                    false => Action::Open(view),
                };
                self.act(action, time, dj_button);
            }
            Action::Like(track) => self.like(track),
            Action::Ask(dialog) => self.dialog = Some(dialog),
            Action::Change(change) => self.change(change),
            Action::Copy(text, said) => {
                self.post.ctx.copy_text(text);
                self.say(said);
            }
            Action::Lyrics(on) => {
                self.settings.lyrics = on;
                (self.words, self.quote) = (None, None);
                self.save_soon();
            }
            Action::RetryLyrics => self.words = None,
            Action::Quote(quote) => self.quote = quote,
            Action::Back if self.can_go(false) => {
                self.step -= 1;
                self.turn_page(-1.0);
            }
            Action::Forward if self.can_go(true) => {
                self.step += 1;
                self.turn_page(1.0);
            }
            Action::Back | Action::Forward => {}
            Action::Retry(source) => self.open(&source),
            Action::Friends => self.show_friends(!self.party.is_open),
            Action::Invited(link) => {
                self.search.clear();
                self.show_friends(true);
                if self.party.group.is_none() {
                    self.party.link = link;
                } else {
                    self.say("Leave this group first to join another one");
                }
            }
            Action::Together(ask) => {
                if matches!(ask, Together::Start | Together::Join(_)) {
                    self.dj_stage(false, time, dj_button);
                }
                self.gather(ask);
            }
            Action::PlayPage(source, Some(index)) if self.is_guest() => {
                let track = self.pages.get(&source).and_then(|page| page.tracks.get(index)).cloned();
                track.into_iter().for_each(|track| self.add_for_all(track));
            }
            Action::PlayPage(..) | Action::PlayAll(_) if self.is_guest() => {
                self.say("Only the host plays whole lists. Add single songs with a double click.");
            }
            Action::Shuffle | Action::Repeat if self.is_guest() => {
                self.say("The host decides about the order of the songs");
            }
            Action::PlayPage(source, start) => {
                self.play_when_ready = None;
                self.play_page(&source, start);
            }
            Action::PlayAll(source) => {
                self.play_when_ready = None;
                self.open(&source);
                if self.pages.get(&source).is_some_and(|page| page.complete) {
                    self.play_page(&source, None);
                } else {
                    self.play_when_ready = Some(source);
                }
            }
            Action::Add(track) if self.is_shared() => self.add_for_all(track),
            Action::Add(track) => {
                self.queue.add(track);
                self.announce_next();
            }
            Action::RemoveAdded(index) => {
                self.queue.remove_added(index);
                self.announce_next();
            }
            Action::Jump(Place::Shared(index)) => {
                self.skipped();
                (0..=index).for_each(|_| self.command(Command::Skip { forward: true }));
            }
            Action::Jump(Place::Own(index)) => {
                self.dj.speaking = None;
                self.skipped();
                if let Some(track) = self.queue.jump(index) {
                    self.load(&track);
                }
            }
            Action::Picture(playlist) => {
                // One such window is enough.
                if !std::mem::replace(&mut self.picking, true) {
                    let post = self.post.clone();
                    pick_picture("Choose a picture for the playlist".into(), move |file| {
                        post.send(Msg::Picked(playlist, file));
                    });
                }
            }
            Action::PlayPause => self.play_pause(),
            Action::Next if self.is_shared() => {
                self.skipped();
                self.command(Command::Skip { forward: true });
            }
            Action::Previous if self.is_guest() => self.command(Command::Skip { forward: false }),
            Action::Next => {
                if self.dj.speaking.take().is_some() {
                    return self.spoken();
                }
                self.skipped();
                match self.queue.advance(true) {
                    Some(track) => self.load(&track),
                    None if self.dj.on => {
                        self.command(Command::Pause);
                        self.next_set();
                    }
                    None => self.command(Command::Pause),
                }
            }
            Action::Previous => {
                let again = self.position() > Duration::from_secs(3);
                match if again { None } else { self.queue.back() } {
                    Some(track) => {
                        self.load(&track);
                        self.song_from = -1.0;
                    }
                    None => self.command(Command::Seek(Duration::ZERO)),
                }
            }
            Action::Seek(part) => {
                let position = self.length().mul_f32(part.clamp(0.0, 1.0));
                self.mark(position, self.playing);
                self.command(Command::Seek(position));
            }
            Action::Volume(volume) => self.set_volume(volume),
            Action::Mute => {
                let volume = if self.volume > 0.0 { 0.0 } else { self.unmuted.max(0.05) };
                if self.volume > 0.0 {
                    self.unmuted = self.volume;
                }
                self.set_volume(volume);
            }
            Action::Shuffle => {
                self.queue.set_shuffle(!self.queue.shuffle, seed());
                self.announce_next();
            }
            Action::Repeat => {
                self.queue.repeat = match self.queue.repeat {
                    Repeat::Off => Repeat::All,
                    Repeat::All => Repeat::One,
                    Repeat::One => Repeat::Off,
                };
                self.announce_next();
            }
            Action::Dj | Action::OtherSongs if self.is_shared() && !self.dj.swoosh.is_open() => {
                self.say("The DJ takes a break while you listen together");
            }
            Action::Dj => {
                let open = !self.dj.swoosh.is_open();
                self.dj_stage(open, time, dj_button);
                if open && !self.dj.on {
                    self.dj_on();
                }
            }
            Action::OtherSongs if self.is_shared() => {}
            Action::OtherSongs => {
                self.command(Command::Pause);
                self.mark(self.position(), false);
                if self.dj.on { self.next_set() } else { self.dj_on() }
            }
            // The panel makes room for the lyrics, so asking for it closes them.
            Action::TogglePanel if *self.view() == View::Lyrics => {
                self.panel = true;
                self.act(Action::Toggle(View::Lyrics), time, dj_button);
            }
            Action::TogglePanel => self.panel = !self.panel,
            Action::Immerse(on) => {
                self.immersed = on;
                self.post.ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(on));
            }
            Action::Save(album) => self.save_album(album),
            Action::Unfold(folder) => {
                if !self.settings.folders.remove(&folder) {
                    self.settings.folders.insert(folder);
                }
                self.save_soon();
            }
            Action::Period(period) => self.set_period(period),
            Action::Span(span) => self.stats.span = span,
            Action::RetryFavourites => self.ask_favourites_again(),
            Action::SignIn => self.ask(Library::sign_in),
            Action::Reconnect => self.ask(Library::reconnect),
            Action::SignOut => {
                self.recent = Recent::default();
                if !self.is_demo {
                    let _ = std::fs::remove_file(self.folder.join("recent.json"));
                }
                self.ask(Library::sign_out);
            }
            Action::Romanize(on) => {
                self.settings.romanize = on;
                self.save_soon();
            }
            Action::NeedCover(url) => self.cover(url),
            Action::Sort(source, order) => {
                if let Some(page) = self.pages.get_mut(&source) {
                    page.order = Some(order);
                    page.changed = Some(Instant::now());
                    sort(&mut page.tracks, order, &self.plays);
                }
            }
            Action::Tune(tuning) => {
                (self.settings.tuning, self.tuning) = (Some(tuning), Tuned::Changed);
                self.save_soon();
            }
            Action::TuneNow if self.is_shared() => {}
            Action::TuneNow => self.retune(),
            Action::Animations(on) => {
                self.settings.animations = on;
                self.reduced = !(on && rustle_win::animations_enabled());
                if !self.is_demo {
                    self.settings.save(&self.folder);
                }
            }
            Action::Autostart(on) => {
                let program = std::env::current_exe().ok().filter(|_| !self.is_demo);
                let done = program.is_some_and(|exe| {
                    use rustle_win::autostart::{disable, enable};
                    if on { enable(&exe) } else { disable() }.is_ok()
                });
                if done || self.is_demo {
                    self.autostart = on;
                }
            }
        }
    }

    fn save_soon(&mut self) {
        self.save_at = Some(Instant::now() + SAVE_AFTER);
        self.post.ctx.request_repaint_after(SAVE_AFTER + Duration::from_millis(20));
    }

    fn keep_volume(&mut self) {
        if self.settings.volume != Some(self.volume) {
            self.settings.volume = Some(self.volume);
            self.save_soon();
        }
    }

    pub fn is_tuning(&self) -> bool {
        self.tuning != Tuned::Done
    }

    /// Saves changes, and brings a new sound to the player without disturbing the music.
    fn save_and_tune(&mut self) {
        if self.save_at.is_some_and(|at| at <= Instant::now()) {
            self.save_at = None;
            if !self.is_demo {
                self.settings.save(&self.folder);
            }
            if self.tuning == Tuned::Changed {
                self.tuning = Tuned::Waiting;
                let device = playback::device(self.folder.join("soloist")).filter(|_| !self.is_demo);
                if let (Some(tuning), Some(device)) = (self.settings.tuning, device) {
                    self.ask(|library| library.tune(device, tuning));
                }
            }
        }
        // The player would lose the group on the way.
        if self.tuning != Tuned::Waiting || self.playing || self.dj.speaking.is_some() || self.is_shared() {
            return;
        }
        match QUIET_FOR.checked_sub(self.position_at.elapsed()) {
            Some(left) if !left.is_zero() => self.post.ctx.request_repaint_after(left + Duration::from_millis(20)),
            _ => self.retune(),
        }
    }

    fn retune(&mut self) {
        if let (Some(tuning), Some(engine)) = (self.settings.tuning, &self.engine) {
            engine.send(Command::Tune(tuning));
            self.tuning = Tuned::Done;
        }
    }

    fn go(&mut self, view: View) {
        self.trail.truncate(self.step + 1);
        self.trail.push(view);
        self.step += 1;
        self.turn_page(1.0);
    }

    fn turn_page(&mut self, from: f32) {
        (self.view_at, self.view_from) = (Instant::now(), from);
        // Another day may have begun since the numbers were counted.
        self.count_again();
    }

    /// The listener wants another song now.
    fn skipped(&mut self) {
        // Leaving a song that is nearly over, or was paused, says nothing about it.
        let is_early = self.position() < self.length().mul_f32(0.6);
        if !self.length().is_zero() && (self.playing || !is_early || self.heard() >= WORTH) {
            self.remember(is_early && self.playing);
        }
        self.noted = true;
    }

    /// The song has ended. In a group, somebody else may have ended it early, which says
    /// nothing about it either.
    fn over(&mut self) {
        if !self.is_shared() || self.heard() >= WORTH || self.position() >= self.length().mul_f32(0.6) {
            self.remember(false);
        }
        self.noted = true;
    }

    pub fn play_pause(&mut self) {
        if self.dj.speaking.take().is_some() {
            return self.spoken();
        }
        if self.playing {
            self.mark(self.position(), false);
            self.command(Command::Pause);
        } else if self.queue.current().is_some() {
            self.command(Command::Play);
        } else if let Some(track) = self.queue.advance(true) {
            // Nothing has played yet, but songs are waiting.
            self.load(&track);
        }
    }

    fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.0);
        self.keep_volume();
        self.command(Command::SetVolume(self.volume));
    }

    pub fn system(&mut self, event: &SystemEvent, time: f64) {
        let action = match event {
            SystemEvent::Play if !self.playing => Action::PlayPause,
            SystemEvent::Pause | SystemEvent::Stop if self.playing => Action::PlayPause,
            SystemEvent::PlayPause => Action::PlayPause,
            SystemEvent::Next => Action::Next,
            SystemEvent::Previous => Action::Previous,
            SystemEvent::SeekTo(position) if !self.length().is_zero() => {
                Action::Seek(position.as_secs_f32() / self.length().as_secs_f32())
            }
            SystemEvent::VolumeUp => Action::Volume(self.volume + 0.05),
            SystemEvent::VolumeDown => Action::Volume(self.volume - 0.05),
            SystemEvent::StartDj if !self.dj.swoosh.is_open() => Action::Dj,
            _ => return,
        };
        self.act(action, time, 0.8);
    }

    fn dj_stage(&mut self, open: bool, time: f64, button: f32) {
        if self.dj.swoosh.is_open() != open {
            self.dj.swoosh.set_open(time, open, button, self.reduced);
        }
    }

    fn library_loading(&self) -> bool {
        self.pages.values().any(|page| !page.complete && page.failed.is_none())
    }

    fn dj_on(&mut self) {
        (self.dj.on, self.dj.greeted) = (true, false);
        let playlists: Vec<Source> =
            self.playlists.iter().take(DJ_PLAYLISTS).map(|playlist| Source::Item(playlist.uri)).collect();
        self.open(&Source::Liked);
        for source in &playlists {
            self.open(source);
        }
        self.command(Command::Pause);
        self.mark(self.position(), false);
        if self.library_loading() {
            self.dj.waiting = true;
            self.dj.line = "Give me a moment to look through your library ...".into();
        } else {
            self.next_set();
        }
    }

    pub fn dj_off(&mut self) {
        (self.dj.on, self.dj.waiting, self.dj.speaking) = (false, false, None);
        self.dj.set.clear();
    }

    /// Plans five songs and announces the first one. The music starts when the line is over.
    fn next_set(&mut self) {
        self.dj.waiting = false;
        let liked: HashSet<Uri> = self.pages.get(&Source::Liked).into_iter().flat_map(songs).collect();
        let is_list = |source: &Source| match source {
            Source::Liked => true,
            Source::Item(uri) => uri.kind() == Kind::Playlist,
            Source::Search(_) | Source::Radio(_) | Source::Songs(_) | Source::Mix(_) => false,
        };
        let library: Vec<Track> = self
            .pages
            .iter()
            .filter(|(source, _)| is_list(source))
            .flat_map(|(_, page)| page.tracks.iter().cloned())
            .collect();
        self.dj.set = dj::plan(&library, &liked, &self.history, now(), seed());
        let Some((slot, first)) = self.dj.set.first().cloned() else {
            self.dj_off();
            self.dj.line = "I couldn't find enough songs. Like a few songs or add some playlists first.".into();
            return;
        };
        let hour = (self.hour)().into();
        self.dj.line = self.dj.host.line(!self.dj.greeted, slot, &first, hour, seed() >> 8);
        self.dj.greeted = true;
        let post = self.post.clone();
        // Tests and the demo stay silent, but take the time a line needs.
        let volume = if self.is_demo { 0.0 } else { f64::from(self.volume.max(0.2)) };
        self.dj.speaking = Some(speak(self.dj.line.clone(), volume, move || post.send(Msg::Spoken)));
    }

    fn spoken(&mut self) {
        self.dj.speaking = None;
        if !self.dj.on || self.dj.set.is_empty() {
            return;
        }
        let set: Vec<Track> = self.dj.set.iter().map(|(_, track)| track.clone()).collect();
        // The set has its own order, and it has to end so that the DJ can speak again.
        (self.queue.shuffle, self.queue.repeat) = (false, Repeat::Off);
        if let Some(track) = self.queue.play(set, Some(0), 1) {
            self.load(&track);
        }
    }
}

/// Highest first. Songs without a number or date go to the end.
fn sort(tracks: &mut [Track], order: Order, plays: &HashMap<Uri, u64>) {
    match order {
        Order::Plays => tracks.sort_by_key(|track| std::cmp::Reverse(plays.get(&track.uri).copied())),
        Order::Newest => tracks.sort_by_key(|track| std::cmp::Reverse(track.album.released)),
    }
}

/// The albums that a list of songs comes from, each once.
fn albums_of(tracks: &[Track]) -> Vec<Arc<AlbumRef>> {
    let mut seen = HashSet::new();
    let fresh = |album: &&Arc<AlbumRef>| album.uri.is_some_and(|uri| seen.insert(uri));
    tracks.iter().map(|track| &track.album).filter(fresh).take(12).cloned().collect()
}

fn washed(cover: &rustle_spotify::Cover) -> Wash {
    let (wide, tall) = (cover.width as usize, cover.height as usize);
    std::array::from_fn(|cell| {
        let (left, top) = (cell % 4 * wide / 4, cell / 4 * tall / 4);
        let mut sum = [0.0_f32; 3];
        // Eight by eight points of each part are plenty for an average.
        for i in 0..64 {
            let (x, y) = (left + i % 8 * wide / 32, top + i / 8 * tall / 32);
            let pixel = cover.rgba.get(4 * (y * wide + x)..).unwrap_or_default();
            (0..3).for_each(|c| sum[c] += f32::from(pixel.get(c).copied().unwrap_or(0)) / 64.0);
        }
        crate::anim::deep(sum)
    })
}

fn average(rgba: &[u8]) -> Color32 {
    let step = 4 * (rgba.len() / 4 / 1000).max(1);
    let mut sum = [0_u32; 4];
    for pixel in rgba.as_chunks::<4>().0.iter().step_by(step / 4) {
        (0..3).for_each(|i| sum[i] += u32::from(pixel[i]));
        sum[3] += 1;
    }
    let part = |i: usize| (sum[i] / sum[3].max(1)) as u8;
    Color32::from_rgb(part(0), part(1), part(2))
}

fn songs(page: &Page) -> impl Iterator<Item = Uri> {
    page.tracks.iter().map(|track| track.uri)
}

/// The address of the picture to show at this many pixels.
pub fn picture(images: &[Image], pixels: f32) -> Option<Arc<str>> {
    Image::best(images, pixels as u32).map(|image| image.url.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_song_counts_when_the_window_closes() {
        let folder = std::env::temp_dir().join("rustle-tests-without-files");
        let mut app = App::new(&egui::Context::default(), folder, true);
        let song = crate::demo::track(1);
        let before = app.history.times(&song);
        app.queue.play(vec![song.clone()], Some(0), 0);
        (app.noted, app.listened) = (false, WORTH / 2);
        app.leave();
        assert_eq!(app.history.times(&song), before, "that was hardly heard");
        app.listened = WORTH;
        app.leave();
        app.leave();
        assert_eq!(app.history.times(&song), before + 1, "and nothing counts twice");
    }
}
