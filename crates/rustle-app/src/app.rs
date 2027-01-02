//! What the app knows, and what happens when something changes.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use eframe::egui::{self, Color32, ColorImage};
use rustle_core::engine::{Command, Engine, Event, Problem};
use rustle_core::tuning::Tuning;
use rustle_core::{AlbumRef, Artist, Image, Kind, Playlist, Track, Uri};
use rustle_engine::soloist::Stage;
use rustle_motion::Swoosh;
use rustle_spotify::{
    Account, Change, Head, Library, News, Outcome, Profile, Reach, Side, Someone, Source, Span, Together,
};
use rustle_win::notify::{Notifier, Toast};
use rustle_win::pick::pick_picture;
use rustle_win::{SystemEvent, identity};
use serde::{Deserialize, Serialize};

use crate::anim::Wash;
use crate::art::Art;
use crate::chooser::{Chooser, Photo};
use crate::dialog::Dialog;
use crate::dj::{self, History, Week};
use crate::figures::Sheet;
use crate::queue::{Queue, Repeat};
use crate::settings::Settings;
use crate::stats::Period;
use crate::update::{self, Progress, Version};
use crate::whirl::Show;
use crate::{demo, discover, playback};

mod booth;
mod face;
mod people;
mod shelf;
mod stats;
mod together;
mod updates;
mod words;

pub use booth::Dj;
pub use face::{Face, Portrait};
pub use people::{People, Whose};
use shelf::Shelf;
pub use stats::{MOST_PLAYED, Stats, top_songs};
pub use together::{Busy, Party};
pub use words::{Latin, Meaning, Translating, Words};

/// After this many songs in a row that did not play, the songs are hardly the reason.
const MOST_MISSES: usize = 5;
/// A song that was heard for this long did play.
const PLAYED: Duration = Duration::from_secs(3);
/// More textures than fit on screen by far, yet little enough memory.
const MOST_COVERS: usize = 400;
/// Seconds until the first try to connect again. Each later one waits twice as long, up to
/// a point.
const TRY_AGAIN: u64 = 5;
const LAST_DOUBLING: u32 = 4;
/// Ends the note about it, which goes away once the connection is back.
const KEEPS_TRYING: &str = "Rustle keeps trying.";
const NOTHING_TO_PLAY: &str = "There is nothing in it that can be played";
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
    /// How far looking for a new version of Rustle has come.
    Update(Progress),
    /// The DJ is done with the line of this number.
    Spoken(u32),
    /// Lyrics in Latin letters, line by line.
    Latin(Uri, Latin),
    /// The picture chosen for a playlist, if any.
    Picked(Uri, Option<PathBuf>),
    /// The photo chosen for the listener's own picture, if any, and then what is in it.
    PickedPhoto(Option<PathBuf>),
    Photo(Option<Photo>),
    /// Ready-made pictures: all of them small, or one of them large.
    Sheet(Option<usize>, Sheet),
    /// The listener's new picture is painted.
    Face(Option<rustle_spotify::Cover>),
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

    pub fn context(&self) -> &egui::Context {
        &self.ctx
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum View {
    Home,
    Discover,
    Settings,
    Lyrics,
    Albums,
    Stats,
    /// The listener's own page.
    Profile,
    /// The one of somebody else, by the name of their account.
    Person(Arc<str>),
    /// Who follows somebody, and whom they follow.
    Circle(Whose, Side),
    Page(Source),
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
    /// Whether Rustle's own DJ plays instead of Spotify's.
    OwnDj(bool),
    TogglePanel,
    SignIn,
    SignOut,
    /// Tries once more to reach Spotify.
    Reconnect,
    /// Shows or hides the lyrics in Latin letters.
    Romanize(bool),
    /// Shows what they mean in a language, or stops that.
    Translate(Option<Arc<str>>),
    /// The listener looks at the languages: finds out which ones there are for this song.
    Languages,
    NeedCover(Arc<str>),
    Sort(Source, Order),
    Tune(Tuning),
    /// Restarts the player for the new sound, even while music is playing.
    TuneNow,
    Animations(bool),
    Autostart(bool),
    /// Whether new versions of Rustle are fetched without asking.
    Updates(bool),
    /// Looks for a new version now.
    Update,
    /// Closes Rustle and starts it again, as the new version.
    Restart,
    /// Likes a song, or takes the like back.
    Like(Track),
    /// Follows somebody, or no longer does.
    Follow(Someone),
    /// The listener looks at a playlist of their own: finds out who else can.
    NeedAudience(Uri),
    /// Reads the page of somebody once more.
    RetryPeople,
    RetryAlbums,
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
    RetryProfile,
    /// Opens the window for choosing a picture of oneself.
    ChooseFace,
    /// Asks Windows for a photo, opens one, and turns it.
    PickPhoto,
    Photo(PathBuf),
    TurnPhoto,
    /// Takes what was chosen. `None` goes back to the first letter of the name.
    Face(Option<Portrait>),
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
    Ready(Art, Color32, Instant),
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
    /// Songs that Spotify would not play since Rustle was started. Lists leave them out, but
    /// the listener may try one again.
    refused: HashSet<Uri>,
    /// The songs in a row that did not play until now.
    missed: Vec<Uri>,
    /// The queue before the first of them, at that song, in case the songs are not to blame.
    before_misses: Option<Queue>,
    /// The first of the songs that Rustle has given a second chance.
    tried_again: Option<Uri>,
    /// The music stopped because of that, so the player has nothing to go on with.
    is_stuck: bool,
    /// The listener has paused, so a song that is skipped starts no other one.
    paused: bool,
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
    /// How many changes Spotify has not answered yet.
    unanswered: usize,
    /// How many of them were made by somebody who has signed out since then.
    orphans: usize,
    /// The window is closed, and only what is still on its way keeps Rustle here.
    is_away: bool,
    /// The colors of each cover for backgrounds.
    pub washes: HashMap<Arc<str>, Wash>,
    pub dj: Dj,
    pub panel: bool,
    /// The panel lies on the page, in a window without room for both side by side.
    pub peek: bool,
    pub is_narrow: bool,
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
    pub update: Progress,
    /// The new version that the next start will use.
    waiting_version: Option<Version>,
    /// When to look for one again.
    look_at: Option<Instant>,
    /// Where Rustle is installed, if it can be replaced there.
    program: Option<PathBuf>,
    /// Whether Rustle starts again once it has ended. `main` reads it.
    pub restarts: Arc<AtomicBool>,
    /// Whose library this is, and what everybody can see about that person.
    pub profile: Option<Profile>,
    pub face: Face,
    pub people: People,
    pub chooser: Option<Chooser>,
    /// What the next start will show at first.
    shelf: Shelf,
    /// The playlists are here, from Spotify or from last time.
    is_listed: bool,
    /// How often connecting did not work since the last time it did, and when to try again.
    tries: u32,
    /// The same, but it only ends when the library has come. Otherwise Rustle would hurry if
    /// Spotify lets it in every time and then does not answer.
    waits: u32,
    try_at: Option<Instant>,
    /// When changed settings are written down.
    save_at: Option<Instant>,
    tuning: Tuned,
    /// Plays as soon as its first songs are here.
    play_when_ready: Option<Source>,
    /// The list that plays, while songs of it are still on their way. They join the queue.
    growing: Option<Source>,
    /// Playlists that were removed a moment ago, in case that was a mistake.
    removed: HashMap<Uri, Playlist>,
    /// The listener has signed out, and nobody has signed in since then.
    is_gone: bool,
    pub history: History,
    /// How often the current song was heard before.
    pub times: usize,
    /// What Home needs to know about it, up to date whenever Home is opened.
    pub week: Week,
    pub stats: Stats,
    pub recent: Recent,
    pub latin: Option<(Uri, Latin)>,
    pub translating: Translating,
    /// The language of the region that Windows is set to.
    pub region: String,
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
        let installed = updates::program(is_demo);
        installed.iter().for_each(|program| update::clean_up(program.clone()));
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
            refused: HashSet::new(),
            missed: Vec::new(),
            before_misses: None,
            tried_again: None,
            is_stuck: false,
            paused: false,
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
            unanswered: 0,
            orphans: 0,
            is_away: false,
            washes: HashMap::new(),
            dj: Dj::default(),
            panel: true,
            peek: false,
            is_narrow: false,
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
            translating: Translating::new(settings.translate.clone()),
            settings,
            region: if is_demo { "de-DE".into() } else { rustle_win::language() },
            autostart: program.is_some_and(|exe| rustle_win::autostart::is_enabled(&exe).unwrap_or(false)),
            update: Progress::default(),
            waiting_version: None,
            look_at: Some(Instant::now() + update::FIRST_LOOK),
            program: installed,
            restarts: Arc::default(),
            profile: shelf.profile.clone(),
            face: Face::new(shelf.swap.clone()),
            people: People::new(shelf.profile.as_ref(), &shelf.private),
            chooser: None,
            is_listed: !shelf.playlists.is_empty(),
            shelf,
            tries: 0,
            waits: 0,
            try_at: None,
            save_at: None,
            tuning: Tuned::Done,
            play_when_ready: None,
            growing: None,
            removed: HashMap::new(),
            is_gone: false,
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

    fn start_player(&mut self) {
        let events = self.post.clone();
        if self.is_demo {
            self.engine = Some(Box::new(demo::engine(Arc::new(move |event| events.send(Msg::Event(event))))));
        } else {
            playback::start(self.folder.join("soloist"), (self.settings.tuning, self.settings.volume), events);
        }
    }

    fn connect(&mut self) {
        self.start_player();
        if self.is_demo {
            self.account = Account::Online;
            self.news(demo::library());
            self.news(demo::profile());
            demo::known_private().into_iter().for_each(|news| self.news(news));
            self.news(demo::saved());
            self.news(demo::added());
            self.open(&Source::Liked);
            return;
        }
        let events = self.post.clone();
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

    /// The panel with the song and what comes next. The lyrics need its room.
    pub fn is_panel_open(&self) -> bool {
        *self.view() != View::Lyrics && if self.is_narrow { self.peek } else { self.panel }
    }

    /// Whether there is an account, also while Spotify cannot be reached.
    pub fn is_signed_in(&self) -> bool {
        matches!(self.account, Account::Online | Account::Connecting | Account::Offline(_))
    }

    /// Spotify could not be reached, and no try since then has worked.
    pub fn is_cut_off(&self) -> bool {
        self.tries > 0
    }

    /// The library is on its way for the first time.
    pub fn is_filling(&self) -> bool {
        self.is_signed_in() && !self.is_listed && !self.is_cut_off()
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
                Msg::Update(progress) => self.updating(progress),
                Msg::Spoken(turn) => self.spoken(turn),
                // Another song may be playing by now.
                Msg::Latin(song, lines) if self.words.as_ref().is_some_and(|(shown, _)| *shown == song) => {
                    self.latin = Some((song, lines));
                }
                Msg::Latin(..) => {}
                Msg::Picked(playlist, file) => {
                    self.picking = false;
                    if let Some(file) = file {
                        self.say("Uploading the picture ...");
                        self.change(Change::Picture { playlist, file });
                    }
                }
                Msg::PickedPhoto(file) => {
                    self.picking = false;
                    file.into_iter().for_each(|file| self.read_photo(file));
                }
                Msg::Photo(photo) => {
                    if let Some(chooser) = &mut self.chooser {
                        chooser.take_photo(photo);
                    }
                }
                Msg::Sheet(figure, sheet) => {
                    if let Some(chooser) = &mut self.chooser {
                        chooser.take_sheet(figure, sheet);
                    }
                }
                Msg::Face(picture) => self.painted(picture),
            }
        }
        self.want_lyrics();
        self.keep_counting();
        // After the news, which may have started one of these waits.
        self.save_and_tune();
        self.look_around();
        self.keep_trying();
        self.keep_profile();
        self.keep_people();
        self.keep_talking();
        self.keep_updated();
        system
    }

    /// Whether it is time for something. If not, the window asks to be woken up when it is. It
    /// does so in every frame, because one that comes earlier takes the place of the other.
    fn is_due(&self, at: Option<Instant>) -> bool {
        let Some(at) = at else { return false };
        let left = at.saturating_duration_since(Instant::now());
        if !left.is_zero() {
            self.post.ctx.request_repaint_after(left + Duration::from_millis(20));
        }
        left.is_zero()
    }

    /// Tries to reach Spotify again when it is time to.
    fn keep_trying(&mut self) {
        if self.is_due(self.try_at) {
            self.try_at = None;
            self.ask(Library::reconnect);
        }
    }

    fn account(&mut self, account: Account) {
        if account != Account::Connecting {
            self.try_at = None;
        }
        match &account {
            Account::Connecting => {}
            Account::Offline(reason) => {
                let wait = Duration::from_secs(TRY_AGAIN << self.waits.min(LAST_DOUBLING));
                (self.tries, self.waits) = (self.tries + 1, self.waits + 1);
                self.try_at = Some(Instant::now() + wait);
                self.notice = Some(format!("{reason} {KEEPS_TRYING}").into());
            }
            _ => {
                self.notice.take_if(|notice| notice.ends_with(KEEPS_TRYING));
                if std::mem::take(&mut self.tries) > 0 && account == Account::Online {
                    self.make_up();
                }
            }
        }
        if account == Account::Online {
            if std::mem::take(&mut self.is_gone) {
                // Whatever was tried without an account has to be read now.
                self.clear();
                if let View::Page(source) = self.view().clone() {
                    self.open(&source);
                }
            }
            self.ask(|library| library.playlists());
            self.open(&Source::Liked);
            // A group may have begun on the phone.
            self.look_in(Duration::ZERO);
        }
        // It is said again for every question without an account. Nobody has left since then.
        if account == Account::SignedOut && !self.is_gone {
            self.forget();
        }
        self.account = account;
    }

    /// The connection is back: asks again for what could not be had without it.
    fn make_up(&mut self) {
        if let View::Page(source) = self.view().clone() {
            self.open(&source);
        }
        self.ask_favourites_again();
        self.retry_lyrics();
        self.people.retry();
        self.covers.retain(|_, state| !matches!(state, CoverState::Missing));
    }

    /// Nothing of a listener who has signed out stays.
    fn forget(&mut self) {
        self.disband();
        self.dj_off();
        self.clear();
        (self.orphans, self.waits) = (self.unanswered, 0);
        if !self.is_demo {
            Shelf::forget(&self.folder);
        }
        (self.trail, self.step) = (vec![View::Home], 0);
        self.is_gone = true;
    }

    /// Empties everything that belongs to an account.
    fn clear(&mut self) {
        self.playlists.clear();
        self.pages.clear();
        self.liked.clear();
        self.removed.clear();
        self.refused.clear();
        (self.words, self.dialog, self.albums) = (None, None, None);
        (self.profile, self.face, self.chooser) = (None, Face::default(), None);
        (self.growing, self.play_when_ready) = (None, None);
        self.people = People::default();
        (self.shelf, self.is_listed) = (Shelf::default(), false);
        (self.discoveries, self.stats) = (Discoveries::default(), Stats::default());
    }

    fn news(&mut self, news: News) {
        // What was asked for before the listener signed out may still arrive afterwards.
        if self.is_gone && !matches!(news, News::Account(_) | News::Cover(..) | News::Changed(..)) {
            return;
        }
        match news {
            News::Account(account) => self.account(account),
            News::Playlists(playlists) => {
                (self.playlists, self.is_listed, self.waits) = (playlists, true, 0);
                self.keep_library();
            }
            News::Head(source, head) => {
                if let Source::Item(uri) = source {
                    self.name_playlist(uri, &head);
                }
                self.pages.entry(source).or_default().head = head;
            }
            News::Songs(source, songs) => self.take_songs(source, songs),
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
            News::Profile(answer) => self.take_profile(answer),
            News::Person(account, answer) => self.take_person(account, answer),
            News::Followed(artists) => self.take_followed(artists),
            News::Circle(whose, side, answer) => self.take_circle(whose, side, answer),
            News::Private(playlist, answer) => self.take_private(playlist, answer),
            // What is here is better than nothing.
            News::Saved(Err(_)) if matches!(self.albums, Some(Ok(_))) => {}
            News::Saved(albums) => self.albums = Some(albums),
            News::Changed(change, outcome) => self.changed(change, outcome),
            News::Named(asked, songs) => self.name(&asked, songs),
            News::Together(ask, group) => self.gathered(ask, group),
            News::Added(songs) => self.take_added(songs),
            News::Favourites(span, answer) => self.take_favourites(span, answer),
            News::Lyrics(song, language, answer) => self.take_lyrics(song, language, answer),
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
                self.growing.take_if(|growing| *growing == source);
                if self.play_when_ready.take_if(|wanted| *wanted == source).is_some() {
                    // Its first songs would be playing already.
                    self.say(NOTHING_TO_PLAY);
                }
                self.look_through_library();
            }
            News::Failed(source, reason) => {
                self.growing.take_if(|growing| *growing == source);
                if self.play_when_ready.take_if(|wanted| *wanted == source).is_some() {
                    self.say(format!("That cannot be played now. {reason}"));
                }
                self.pages.entry(source).or_default().failed = Some(reason);
                self.look_through_library();
            }
            News::Picks(answer) => self.picks(answer),
            News::Voice(talk, recording) => self.voice(&talk, recording),
            News::Cover(url, cover) => {
                let wash = cover.as_ref().map(washed);
                let state = cover.map_or(CoverState::Missing, |cover| {
                    let size = [cover.width as usize, cover.height as usize];
                    let picture = ColorImage::from_rgba_unmultiplied(size, &cover.rgba);
                    let art = Art::new(&self.post.ctx, &url, picture);
                    CoverState::Ready(art, average(&cover.rgba), Instant::now())
                });
                if self.covers.len() > MOST_COVERS {
                    // Whatever is on screen asks again, and comes from the disk.
                    self.covers.retain(|_, state| matches!(state, CoverState::Loading));
                    self.washes.clear();
                }
                if let Some(wash) = wash {
                    self.washes.insert(url.clone(), wash);
                }
                let is_ready = matches!(state, CoverState::Ready(..));
                self.covers.insert(url.clone(), state);
                self.face_arrived(&url, is_ready);
            }
        }
    }

    /// More songs of a page. If it plays already, or should, they are for the queue as well.
    fn take_songs(&mut self, source: Source, songs: Vec<Track>) {
        if source == Source::Liked {
            self.liked.extend(songs.iter().map(|song| song.uri));
        }
        if self.growing.as_ref() == Some(&source) {
            let more = self.playable(songs.clone(), None);
            if let Some(before) = &mut self.before_misses {
                before.extend(more.clone());
            }
            self.queue.extend(more);
            self.announce_next();
        }
        let page = self.pages.entry(source.clone()).or_default();
        page.since.get_or_insert_with(Instant::now);
        page.tracks.extend(songs);
        if let Some(order) = page.order {
            sort(&mut page.tracks, order, &self.plays);
            page.changed = Some(Instant::now());
        }
        let can_play = page.tracks.iter().any(|track| track.playable);
        let is_wanted = can_play && self.play_when_ready.take_if(|wanted| *wanted == source).is_some();
        // The listener may have joined a group in the meantime.
        if is_wanted && !self.is_guest() {
            self.play_page(&source, None);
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
        let about = "Not played here lately".to_owned();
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
        let Some(page) = self.pages.get(source) else { return };
        let (tracks, is_growing) = (page.tracks.clone(), !page.complete && page.failed.is_none());
        if !tracks.iter().any(|track| track.playable) {
            // Whatever plays now goes on.
            if is_growing {
                self.play_when_ready = Some(source.clone());
            } else {
                self.say(NOTHING_TO_PLAY);
            }
            return;
        }
        let tracks = self.playable(tracks, start);
        let start = if self.queue.shuffle { start } else { start.or(Some(0)) };
        self.missed.clear();
        self.dj_off();
        self.skipped();
        self.growing = is_growing.then(|| source.clone());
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

    /// Marks the songs that Spotify has refused, so that the list does not stop at them again.
    /// The one that the listener picked gets another chance, and so do all if nothing is left.
    fn playable(&mut self, mut tracks: Vec<Track>, picked: Option<usize>) -> Vec<Track> {
        if let Some(track) = picked.and_then(|picked| tracks.get(picked)) {
            self.refused.remove(&track.uri);
        }
        if tracks.iter().any(|track| track.playable && !self.refused.contains(&track.uri)) {
            tracks.iter_mut().for_each(|track| track.playable &= !self.refused.contains(&track.uri));
        }
        tracks
    }

    /// Writes down what the next start shows first, if anything about it is new.
    fn keep_library(&mut self) {
        // A picture that Spotify may still refuse is not worth remembering.
        if self.is_demo || self.account != Account::Online || self.face.is_sending() {
            return;
        }
        let (shelf, private) = (&self.shelf, self.people.known_private());
        let is_same = shelf.playlists == self.playlists && shelf.profile == self.profile;
        if is_same && shelf.swap == self.face.swap && shelf.private == private {
            return;
        }
        let (playlists, profile) = (self.playlists.clone(), self.profile.clone());
        self.shelf = Shelf { playlists, profile, swap: self.face.swap.clone(), private };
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
        if self.is_gone {
            // Nobody is there who could ask. It is opened as soon as somebody has signed in.
            return;
        }
        self.pages.insert(source.clone(), Page::default());
        // Its songs come once more from the start, and most of them are in the queue already.
        self.growing.take_if(|growing| growing == source);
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
        // While it is being read, a second answer would bring every song twice.
        if self.pages.get(source).is_some_and(|page| page.complete || page.failed.is_some()) {
            self.pages.remove(source);
            self.open(source);
        }
    }

    fn change(&mut self, change: Change) {
        match &change {
            Change::Move { playlist, song, after } => self.relocate(*playlist, *song, *after),
            Change::Show { playlist, .. } => self.show(*playlist),
            Change::Keep { playlist, keep: true } => self.keep_playlist(*playlist),
            _ => {}
        }
        // Without a library, nobody would ever answer.
        self.unanswered += usize::from(self.is_demo || self.library.is_some());
        if self.is_demo {
            let has = |playlist, song| {
                self.pages.get(&Source::Item(playlist)).is_some_and(|page| songs(page).any(|uri| uri == song))
            };
            let is_slow = matches!(change, Change::Portrait(_) | Change::Picture { .. } | Change::Show { .. });
            let news = demo::change(change, has);
            if !is_slow {
                return self.news(news);
            }
            let post = self.post.clone();
            std::thread::spawn(move || {
                std::thread::sleep(demo::UPLOAD);
                post.send(Msg::News(news));
            });
        } else {
            self.ask(|library| library.change(change));
        }
    }

    /// Shows the change at once. If Spotify refuses it, the list is read again.
    fn like(&mut self, track: Track) {
        if let Some(reason) = self.pages.get(&Source::Liked).and_then(|page| page.failed.clone()) {
            self.say(format!("{reason} Reading your liked songs again ..."));
            return self.open(&Source::Liked);
        }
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

    /// An album that has come up somewhere.
    pub fn album(&self, uri: Uri) -> Option<Arc<AlbumRef>> {
        let saved = self.albums.iter().flatten().flatten();
        let pages =
            self.pages.values().flat_map(|page| page.albums.iter().chain(page.tracks.iter().map(|it| &it.album)));
        saved.chain(&self.discoveries.releases).chain(pages).find(|album| album.uri == Some(uri)).cloned()
    }

    pub fn is_saved(&self, album: Uri) -> bool {
        matches!(&self.albums, Some(Ok(albums)) if albums.iter().any(|saved| saved.uri == Some(album)))
    }

    fn save_album(&mut self, album: Arc<AlbumRef>) {
        if let Some(Err(reason)) = &self.albums {
            let text = format!("{reason} Reading your albums again ...");
            self.say(text);
            return self.retry_albums();
        }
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

    fn retry_albums(&mut self) {
        self.albums = None;
        if self.is_demo {
            self.news(demo::saved());
        } else {
            self.ask(Library::playlists);
        }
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
        let queue = self.queue.current().into_iter().chain(self.queue.added()).chain(self.queue.upcoming());
        let stage = self.on_stage().into_iter().map(|(track, _)| track);
        queue.chain(pages).chain(stage).find(|track| track.uri == uri)
    }

    /// Spotify has answered a change: what is on screen follows.
    fn changed(&mut self, change: Change, outcome: Result<Outcome, Arc<str>>) {
        self.unanswered = self.unanswered.saturating_sub(1);
        if self.orphans > 0 || self.is_gone {
            // It was the last wish of somebody who has signed out by now. Answers come in order.
            self.orphans = self.orphans.saturating_sub(1);
            return;
        }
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
            Change::Follow(who, follow) => self.followed(&who, follow),
            Change::Show { playlist, to } => self.shown(playlist, to, &outcome),
            Change::Create { name, songs, private } => {
                let Outcome::Created(uri) = outcome else { return };
                let tracks: Vec<Track> = songs.iter().filter_map(|song| self.track(*song).cloned()).collect();
                let images = tracks.first().map(|track| track.album.images.clone()).unwrap_or_default();
                let head = Head { title: name.clone(), images: images.clone(), total: songs.len(), ..Head::default() };
                self.enlist(uri, &head, true);
                // If Rustle does not know all of its songs, the page is read when it is opened.
                if tracks.len() == songs.len() {
                    let since = Some(Instant::now());
                    let page = Page { head, tracks, since, complete: true, ..Page::default() };
                    self.pages.insert(Source::Item(uri), page);
                }
                if private {
                    self.is_new_and_private(uri);
                }
                self.say(if private { format!("Created {name}, just for you") } else { format!("Created {name}") });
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
                let is_known = tracks.len() == songs.len();
                if let Some(page) = self.pages.get_mut(&Source::Item(playlist)).filter(|page| page.complete) {
                    page.tracks.extend(tracks);
                    page.changed = Some(Instant::now());
                }
                self.count(playlist, songs.len() as i64);
                if !is_known {
                    self.reopen(&Source::Item(playlist));
                }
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
                let Outcome::Pictured(url) = outcome else {
                    self.say("Spotify did not confirm it. The playlist may have its new picture all the same.");
                    return self.ask(Library::playlists);
                };
                let images: Arc<[Image]> = [Image { url, width: 640 }].into();
                if let Some(entry) = self.playlists.iter_mut().find(|entry| entry.uri == playlist) {
                    entry.images = images.clone();
                }
                if let Some(page) = self.pages.get_mut(&Source::Item(playlist)) {
                    page.head.images = images;
                }
                self.say("The new picture is saved on Spotify");
            }
            Change::Keep { playlist, keep: true } => {
                // A list that was read a moment too early may have taken it away again.
                self.keep_playlist(playlist);
                self.removed.remove(&playlist);
                self.say("Added to your library");
            }
            Change::Keep { playlist, keep: false } => {
                if let Some(index) = self.playlists.iter().position(|entry| entry.uri == playlist) {
                    let entry = self.playlists.remove(index);
                    self.removed.insert(playlist, entry);
                }
                self.unlist(playlist);
                let view = View::Page(Source::Item(playlist));
                if *self.view() == view {
                    self.go(View::Home);
                }
                self.say("Removed from your library");
            }
            Change::Portrait(_) if outcome == Outcome::Unclear => self.face_unclear(),
            Change::Portrait(picture) => self.face_taken(picture.is_some(), outcome != Outcome::Done),
        }
    }

    fn not_changed(&mut self, change: &Change, reason: &str) {
        self.say(format!("That did not work. {reason}"));
        match change {
            Change::Portrait(_) => self.face_refused(reason),
            Change::Follow(who, follow) => self.not_followed(who, *follow),
            Change::Show { playlist, .. } => self.not_shown(*playlist),
            Change::Like(uri, _) if uri.kind() == Kind::Track => self.reopen(&Source::Liked),
            Change::Add { playlist, .. } | Change::Remove { playlist, .. } | Change::Move { playlist, .. } => {
                self.reopen(&Source::Item(*playlist));
            }
            Change::Keep { playlist, keep: true } => {
                self.playlists.retain(|entry| entry.uri != *playlist);
                self.ask(Library::playlists);
            }
            // Part of it may have worked.
            Change::Like(..)
            | Change::Create { .. }
            | Change::Rename { .. }
            | Change::Picture { .. }
            | Change::Keep { .. } => self.ask(Library::playlists),
        }
        if self.is_away && !self.is_demo {
            self.notify();
        }
    }

    /// Lets Windows say it, because the window is closed.
    fn notify(&self) {
        let (Some((text, _)), Ok(notifier)) = (&self.said, Notifier::new(identity::APP_ID)) else { return };
        let toast = Toast { title: "One change is not on Spotify", body: text, picture: None, tag: "change" };
        let _ = notifier.show(&toast, Arc::new(|_| {}));
    }

    /// Shows a playlist in the library as soon as it is added, so that nobody presses twice.
    fn keep_playlist(&mut self, playlist: Uri) {
        if self.playlist(playlist).is_some() {
            return;
        }
        // One that was only just removed is the same as before. An own one stays the
        // listener's own, but it comes back to the top and is not on the profile any more.
        if let Some(entry) = self.removed.get(&playlist).cloned() {
            return self.playlists.insert(0, Playlist { public: false, folders: Arc::default(), ..entry });
        }
        let head = self.pages.get(&Source::Item(playlist)).map(|page| page.head.clone()).unwrap_or_default();
        let head = if head.title.is_empty() { self.listed(playlist).unwrap_or(head) } else { head };
        self.enlist(playlist, &head, false);
    }

    /// More about a playlist has come. Maybe it was put into the library without that.
    fn name_playlist(&mut self, uri: Uri, head: &Head) {
        let is_vague = |entry: &&mut Playlist| entry.uri == uri && (entry.name.is_empty() || entry.total == 0);
        // A page without a name knows no better.
        if head.title.is_empty() {
            return;
        }
        if let Some(entry) = self.playlists.iter_mut().find(is_vague) {
            entry.name = head.title.as_str().into();
            entry.description = head.subtitle.as_str().into();
            (entry.images, entry.total) = (head.images.clone(), head.total as u32);
            self.keep_library();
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
            Event::Position { position, playing } => {
                self.paused &= !playing;
                self.mark(position, playing);
            }
            Event::Finished(_) => {
                self.remember(false);
                self.mark(Duration::ZERO, false);
                self.song_over();
            }
            Event::Volume(volume) => {
                if (self.volume - volume).abs() > 0.004 {
                    self.volume = volume;
                    self.volume_changed();
                }
                self.keep_volume();
            }
            Event::Quality(quality) => self.quality = quality,
            Event::Coming(songs) => self.coming(songs),
            Event::Length(_) => {}
            Event::Problem(problem) => self.problem(problem),
        }
    }

    fn started(&mut self, uri: Uri) {
        (self.notice, self.foreign, self.is_stuck) = (None, None, false);
        if self.heard() >= PLAYED {
            self.missed.clear();
        }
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
        self.prepare();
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
        if self.is_shared() {
            return self.queue.visit(track);
        }
        self.growing = None;
        self.queue.replace(track);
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
        self.introduce(self.queue.next());
        self.command(Command::SetNext(self.following().filter(|_| !self.is_guest())));
    }

    /// Tells the player what a song is called, in case Spotify plays it from another release.
    fn introduce(&self, track: Option<&Track>) {
        if let Some(track) = track {
            let artist = track.artists.first().map_or_else(|| "".into(), |artist| artist.name.clone());
            self.command(Command::Name { item: track.uri, title: track.name.clone(), artist });
        }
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
            Problem::Unavailable(song) => return self.pass_over(song),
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

    /// Spotify does not play this song: leaves it out and goes on with the one after it. The
    /// rest of the queue stays as it is.
    fn pass_over(&mut self, song: Uri) {
        let is_current = self.queue.current().is_some_and(|track| track.uri == song);
        let is_next = self.queue.next().is_some_and(|track| track.uri == song);
        // The listener may have chosen another one in the meantime.
        if self.loading.is_some_and(|loading| loading != song) || !is_current && !is_next {
            return;
        }
        if self.is_guest() {
            return self.say("Spotify could not play that song");
        }
        if self.heard() >= PLAYED {
            self.missed.clear();
        }
        if self.missed.is_empty() {
            let mut before = self.queue.clone();
            if !is_current {
                before.advance(false);
            }
            self.before_misses = Some(before);
        }
        self.missed.push(song);
        if is_current {
            self.noted = true;
        } else {
            self.over(); // The song before it has played to its end.
        }
        let name = self.track(song).map(|track| track.name.clone());
        self.refused.insert(song);
        self.queue.refuse(song);
        self.loading = None;
        if self.missed.len() >= MOST_MISSES {
            self.give_back();
            self.fall_silent();
            self.notice =
                Some("Spotify did not play the last songs, so Rustle has stopped. Press Play to go on.".into());
            return;
        }
        match name {
            Some(name) => self.say(format!("Skipped {name}, because Spotify cannot play it now")),
            None => self.say("Skipped a song that Spotify cannot play now"),
        }
        if self.dj.decides() {
            return; // What he says or brings next goes on by itself.
        }
        match self.queue.advance(true).filter(|next| next.uri != song) {
            // Play begins with the one that is shown now.
            Some(_) if self.paused => self.fall_silent(),
            Some(next) => self.load(&next),
            None if self.dj.on => {
                // Spotify's player may be playing something of its own by now.
                self.command(Command::Pause);
                self.next_set(false);
            }
            None => self.fall_silent(),
        }
    }

    /// So many songs in a row are hardly to blame. They get their places back and are tried once
    /// more when the listener presses Play. If that does not help either, they are left out.
    fn give_back(&mut self) {
        let missed = std::mem::take(&mut self.missed);
        let first = missed.first().copied();
        if let Some(before) = self.before_misses.take().filter(|_| first != self.tried_again) {
            self.refused.retain(|song| !missed.contains(song));
            (self.queue, self.tried_again) = (before, first);
        }
    }

    /// Nothing is left to play. Without this, the player would go on with songs of its own.
    fn fall_silent(&mut self) {
        self.command(Command::Stop);
        self.mark(Duration::ZERO, false);
        self.is_stuck = true;
    }

    fn load(&mut self, track: &Track) {
        (self.is_stuck, self.paused) = (false, false);
        self.song_from = 1.0;
        self.mark(Duration::ZERO, false);
        (self.listened, self.noted, self.foreign) = (Duration::ZERO, false, None);
        self.loading = Some(track.uri);
        let next = self.following();
        self.introduce(self.queue.next());
        self.introduce(Some(track));
        self.command(Command::Load { item: track.uri, position: Duration::ZERO, playing: true, next });
        if self.engine.is_none() && self.notice.is_none() {
            self.notice = Some("The player is still starting. Try again in a moment.".into());
        }
    }

    /// Whether something the listener has changed is still on its way to Spotify.
    pub fn is_sending(&self) -> bool {
        self.unanswered > 0
    }

    /// The window closes, but something is still on its way. The music ends all the same.
    pub fn vanish(&mut self) {
        (self.show, self.is_away) = (Show::Over, true);
        self.dj_off();
        self.engine = None;
        self.mark(self.position(), false);
    }

    /// Somebody wants to see the window again before that was over.
    pub fn come_back(&mut self) {
        self.show = if self.reduced { Show::Over } else { Show::Coming(0.0) };
        self.is_away = false;
        self.restarts.store(false, Ordering::Relaxed);
        self.start_player();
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
        if matches!(action, Action::PlayPause | Action::Next | Action::Previous | Action::Jump(_)) {
            // The listener does not wait any more for the list that was to play next.
            self.play_when_ready = None;
            self.missed.clear();
        }
        if matches!(action, Action::Add(_) | Action::RemoveAdded(_) | Action::Shuffle | Action::Repeat) {
            // An older queue must not undo what the listener does to it now.
            self.before_misses = None;
        }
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
                if let (View::Circle(one, _), View::Circle(other, side)) = (self.view(), &view)
                    && one == other
                {
                    // The other half of the same page.
                    let from = if *side == Side::Following { 1.0 } else { -1.0 };
                    self.trail[self.step] = view;
                    return self.turn_page(from);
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
            Action::Follow(someone) => self.toggle_follow(someone),
            Action::NeedAudience(playlist) => self.need_audience(playlist),
            Action::RetryPeople => self.retry_people(),
            Action::RetryAlbums => self.retry_albums(),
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
            // What is on top goes first.
            Action::Back if self.dj.swoosh.is_open() => self.dj_stage(false, time, dj_button),
            Action::Back if self.can_go(false) => {
                self.step -= 1;
                self.turn_page(-1.0);
            }
            Action::Forward if self.can_go(true) => {
                self.dj_stage(false, time, dj_button);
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
                self.play_page(&source, None);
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
                self.cut_in();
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
                if self.dj.is_talking() {
                    return self.enough();
                }
                self.skipped();
                if self.dj_skips() {
                    return;
                }
                match self.queue.advance(true) {
                    Some(track) => self.load(&track),
                    None => self.command(Command::Pause),
                }
            }
            // Once more the song that he is talking about.
            Action::Previous if self.dj.is_talking() && self.queue.current().is_some() => {
                self.cut_in();
                if let Some(track) = self.queue.current().cloned() {
                    self.load(&track);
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
            Action::OtherSongs => self.other_songs(),
            Action::OwnDj(own) => self.choose_dj(own),
            Action::TogglePanel => {
                // Behind the DJ's stage nobody sees that it is open.
                let open = self.dj.swoosh.is_open() || !self.is_panel_open();
                self.dj_stage(false, time, dj_button);
                // The panel makes room for the lyrics, so asking for it closes them.
                if *self.view() == View::Lyrics {
                    self.act(Action::Toggle(View::Lyrics), time, dj_button);
                }
                let shown = if self.is_narrow { &mut self.peek } else { &mut self.panel };
                *shown = open;
            }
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
            Action::RetryProfile => self.read_profile(),
            Action::ChooseFace => self.open_chooser(),
            Action::PickPhoto => self.pick_photo(),
            Action::Photo(file) => self.read_photo(file),
            Action::TurnPhoto => self.turn_photo(),
            Action::Face(portrait) => self.choose_face(portrait),
            Action::SignIn => self.ask(Library::sign_in),
            Action::Reconnect => {
                self.try_at = None;
                self.ask(Library::reconnect);
            }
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
            Action::Translate(language) => self.translate(language),
            Action::Languages => self.look_for_languages(),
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
            Action::Updates(on) => {
                self.settings.updates = on;
                self.look_at = Some(Instant::now());
                self.save_soon();
            }
            Action::Update => self.look_for_update(),
            Action::Restart => self.restart(),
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
        if self.is_due(self.save_at) {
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
        let is_busy = self.playing || self.dj.is_talking() || self.dj.waiting;
        if self.tuning != Tuned::Waiting || is_busy || self.is_shared() {
            return;
        }
        if self.is_due(Some(self.position_at + QUIET_FOR)) {
            self.retune();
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
        (self.quote, self.peek) = (None, false);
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
        if self.dj.is_talking() {
            return self.hold_dj();
        }
        self.paused = self.playing;
        if self.playing {
            self.mark(self.position(), false);
            self.command(Command::Pause);
        } else if self.is_stuck {
            self.notice = None;
            let here = self.queue.current().cloned();
            let again = here.clone().filter(|track| !self.refused.contains(&track.uri));
            if let Some(track) = again.or_else(|| self.queue.advance(true)).or(here) {
                self.load(&track);
            }
        } else if self.queue.current().is_some() {
            self.command(Command::Play);
        } else if let Some(track) = self.queue.advance(true) {
            // Nothing has played yet, but songs are waiting.
            self.load(&track);
        }
    }

    fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 1.0);
        self.volume_changed();
        self.keep_volume();
        self.command(Command::SetVolume(self.volume));
    }

    pub fn system(&mut self, event: &SystemEvent, time: f64) {
        let action = match event {
            SystemEvent::Play if !self.is_busy() => Action::PlayPause,
            SystemEvent::Pause | SystemEvent::Stop if self.is_busy() => Action::PlayPause,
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

    fn app() -> App {
        App::new(&egui::Context::default(), std::env::temp_dir().join("rustle-tests-without-files"), true)
    }

    /// A long playlist of which nothing has come yet.
    fn on_its_way(app: &mut App) -> Source {
        let source = Source::Item(Uri::new(Kind::Playlist, "1OnItsWay0000000000001").unwrap());
        app.pages.insert(source.clone(), Page::default());
        source
    }

    fn songs(numbers: std::ops::Range<usize>) -> Vec<Track> {
        numbers.map(demo::track).collect()
    }

    fn said(app: &App) -> &str {
        app.said.as_ref().map_or("", |(text, _)| text)
    }

    #[test]
    fn a_list_plays_before_all_of_it_is_here() {
        let mut app = app();
        let source = on_its_way(&mut app);
        app.act(Action::PlayAll(source.clone()), 0.0, 0.8);
        assert!(app.queue.current().is_none());
        app.news(News::Songs(source.clone(), songs(0..5)));
        assert_eq!(app.queue.current().unwrap().uri, demo::track(0).uri, "it begins with the first songs");
        app.news(News::Songs(source.clone(), songs(5..9)));
        assert_eq!(app.queue.upcoming().len(), 8, "and the others join");
        app.news(News::Complete(source.clone()));
        app.news(News::Songs(source, songs(9..12)));
        assert_eq!(app.queue.upcoming().len(), 8);

        // Nor do they join another list.
        let source = on_its_way(&mut app);
        app.news(News::Songs(source.clone(), songs(0..5)));
        app.act(Action::PlayPage(source.clone(), Some(2)), 0.0, 0.8);
        app.act(Action::PlayPage(Source::Liked, Some(0)), 0.0, 0.8);
        let count = app.queue.upcoming().len();
        app.news(News::Songs(source, songs(5..9)));
        assert_eq!(app.queue.upcoming().len(), count);
    }

    #[test]
    fn a_list_that_cannot_be_played_says_so_and_does_not_start_later() {
        let mut app = app();
        let source = on_its_way(&mut app);
        app.act(Action::PlayAll(source.clone()), 0.0, 0.8);
        app.news(News::Failed(source.clone(), "Spotify did not answer in time.".into()));
        assert_eq!(said(&app), "That cannot be played now. Spotify did not answer in time.");
        app.news(News::Songs(source.clone(), songs(0..5)));
        assert!(app.queue.current().is_none(), "opening it later is no wish to hear it");

        let source = on_its_way(&mut app);
        app.act(Action::PlayAll(source.clone()), 0.0, 0.8);
        app.news(News::Complete(source));
        assert_eq!(said(&app), NOTHING_TO_PLAY);

        // Whoever does something else in the meantime does not wait for it any more.
        let source = on_its_way(&mut app);
        app.act(Action::PlayAll(source.clone()), 0.0, 0.8);
        app.act(Action::Next, 0.0, 0.8);
        app.news(News::Songs(source, songs(0..5)));
        assert!(app.queue.current().is_none());
    }

    #[test]
    fn a_sorted_page_stays_sorted_while_it_grows() {
        let mut app = app();
        let source = on_its_way(&mut app);
        app.news(News::Songs(source.clone(), songs(0..10)));
        app.act(Action::Sort(source.clone(), Order::Newest), 0.0, 0.8);
        app.news(News::Songs(source.clone(), songs(10..40)));
        let dates: Vec<_> = app.pages[&source].tracks.iter().map(|track| track.album.released).collect();
        assert!(dates.len() == 40 && dates.is_sorted_by(|one, next| one >= next), "{dates:?}");
    }

    #[test]
    fn nothing_comes_back_after_signing_out() {
        let mut app = app();
        assert!(!app.playlists.is_empty() && !app.liked.is_empty());
        app.news(News::Account(Account::SignedOut));
        for news in [demo::library(), demo::profile(), demo::saved(), News::Songs(Source::Liked, songs(0..5))] {
            app.news(news);
        }
        let create = Change::Create { name: "Too late".into(), songs: Vec::new(), private: false };
        let uri = Uri::new(Kind::Playlist, "1TooLate00000000000001").unwrap();
        app.news(News::Changed(create, Ok(Outcome::Created(uri))));
        assert!(app.playlists.is_empty() && app.profile.is_none() && app.albums.is_none() && app.liked.is_empty());

        // A page that was opened in between is read again for whoever signs in.
        app.pages.insert(Source::Liked, Page::default());
        app.news(News::Account(Account::Online));
        app.news(demo::library());
        assert!(!app.playlists.is_empty() && app.pages[&Source::Liked].complete);
    }

    /// An app that waits for Spotify, which the demo never has to. Nobody answers.
    fn waiting() -> App {
        let mut app = app();
        app.is_demo = false;
        app
    }

    #[test]
    fn a_page_that_was_opened_too_early_is_read_once() {
        let mut app = waiting();
        app.news(News::Account(Account::SignedOut));
        app.act(Action::Open(View::Page(Source::Liked)), 0.0, 0.8);
        assert!(app.pages.is_empty(), "nobody is there who could ask");
        // Asking without an account says so again, which does not change the page.
        app.news(News::Account(Account::SignedOut));
        assert_eq!(*app.view(), View::Page(Source::Liked));
        app.news(News::Account(Account::Connecting));
        app.news(News::Account(Account::Online));
        assert!(app.pages.contains_key(&Source::Liked));
    }

    #[test]
    fn two_failures_read_a_list_once() {
        let mut app = waiting();
        let refused = || News::Changed(Change::Like(demo::track(3).uri, false), Err("No.".into()));
        app.news(refused());
        assert!(app.pages[&Source::Liked].tracks.is_empty(), "it is read again");
        app.news(News::Songs(Source::Liked, songs(0..5)));
        app.news(refused());
        app.news(News::Songs(Source::Liked, songs(5..9)));
        assert_eq!(app.pages[&Source::Liked].tracks.len(), 9, "the first answer goes on");
    }

    #[test]
    fn rustle_waits_longer_while_spotify_lets_it_in_but_does_not_answer() {
        let mut app = waiting();
        let wait = |app: &mut App| {
            app.news(News::Account(Account::Online));
            app.news(News::Account(Account::Offline("Spotify did not answer in time.".into())));
            app.try_at.unwrap().saturating_duration_since(Instant::now()).as_secs()
        };
        let waits = [0; 4].map(|_| wait(&mut app));
        assert!(waits.is_sorted_by(|one, next| *next > one + 3), "{waits:?}");
        app.news(demo::library());
        assert!(wait(&mut app) <= TRY_AGAIN);
    }

    #[test]
    fn songs_that_only_wait_in_the_queue_are_known_too() {
        let mut app = app();
        // None of the pages has this one.
        let new = Track { uri: Uri::new(Kind::Track, "1OnlyInTheQueue0000001").unwrap(), ..demo::track(0) };
        app.act(Action::Add(new.clone()), 0.0, 0.8);
        let create = |songs| Change::Create { name: "New".into(), songs, private: false };
        let uri = |number: usize| Uri::new(Kind::Playlist, &format!("1New{number:018}")).unwrap();
        app.news(News::Changed(create(vec![new.uri]), Ok(Outcome::Created(uri(1)))));
        assert_eq!((app.playlists[0].total, app.pages[&Source::Item(uri(1))].tracks.len()), (1, 1));
        // And what nobody knows is not called empty.
        let unknown = Uri::new(Kind::Track, "1NobodyKnowsThis000001").unwrap();
        app.news(News::Changed(create(vec![unknown]), Ok(Outcome::Created(uri(2)))));
        assert!(app.playlists[0].total == 1 && !app.pages.contains_key(&Source::Item(uri(2))));
    }

    #[test]
    fn a_list_without_playable_songs_leaves_the_music_alone() {
        let mut app = app();
        app.act(Action::PlayPage(Source::Liked, Some(0)), 0.0, 0.8);
        let playing = app.queue.current().unwrap().uri;
        let source = on_its_way(&mut app);
        let locked = songs(0..5).into_iter().map(|song| Track { playable: false, ..song }).collect();
        app.news(News::Songs(source.clone(), locked));
        app.news(News::Complete(source.clone()));
        app.act(Action::PlayPage(source, None), 0.0, 0.8);
        assert_eq!(said(&app), NOTHING_TO_PLAY);
        assert_eq!(app.queue.current().map(|song| song.uri), Some(playing));
    }

    fn refuse(app: &mut App, song: Uri) {
        app.event(Event::Problem(Problem::Unavailable(song)));
    }

    /// The songs that play now and next, by their numbers in the demo.
    fn order(app: &App, songs: &[Track]) -> Vec<usize> {
        let all = app.queue.current().into_iter().chain(app.queue.upcoming());
        all.map(|track| songs.iter().position(|song| song.uri == track.uri).unwrap()).collect()
    }

    #[test]
    fn a_song_that_does_not_play_is_left_out_and_the_queue_stays() {
        let mut app = waiting();
        let source = on_its_way(&mut app);
        let songs = songs(0..8);
        app.news(News::Songs(source.clone(), songs.clone()));
        app.news(News::Complete(source.clone()));
        app.act(Action::PlayPage(source.clone(), Some(1)), 0.0, 0.8);
        app.event(Event::Started(songs[1].uri));
        // The next one is refused at the end of the song before it.
        refuse(&mut app, songs[2].uri);
        assert_eq!(order(&app, &songs), [3, 4, 5, 6, 7]);
        assert_eq!(app.loading, Some(songs[3].uri));
        assert!(said(&app).starts_with("Skipped ") && said(&app).contains(&*songs[2].name));
        assert!(app.notice.is_none(), "{:?}", app.notice);
        // And one that began for a moment.
        app.event(Event::Started(songs[3].uri));
        refuse(&mut app, songs[3].uri);
        assert_eq!(order(&app, &songs), [4, 5, 6, 7]);
        // Late news about a song that nobody waits for changes nothing.
        refuse(&mut app, songs[2].uri);
        assert_eq!((order(&app, &songs), app.loading), (vec![4, 5, 6, 7], Some(songs[4].uri)));

        // The same list leaves them out from now on, unless the listener picks one.
        app.act(Action::PlayPage(source.clone(), Some(0)), 0.0, 0.8);
        assert_eq!(order(&app, &songs), [0, 1, 4, 5, 6, 7]);
        app.act(Action::PlayPage(source, Some(2)), 0.0, 0.8);
        assert_eq!(order(&app, &songs), [2, 4, 5, 6, 7]);
    }

    #[test]
    fn a_pause_outlives_a_song_that_is_skipped() {
        let mut app = waiting();
        let source = on_its_way(&mut app);
        let songs = songs(0..5);
        app.news(News::Songs(source.clone(), songs.clone()));
        app.act(Action::PlayPage(source, Some(0)), 0.0, 0.8);
        app.event(Event::Started(songs[0].uri));
        // While the next one does not begin, the listener pauses.
        app.play_pause();
        refuse(&mut app, songs[1].uri);
        assert_eq!(order(&app, &songs), [2, 3, 4]);
        assert!(app.loading.is_none() && !app.playing);
        app.play_pause();
        assert_eq!(app.loading, Some(songs[2].uri));
        app.event(Event::Started(songs[2].uri));
        refuse(&mut app, songs[2].uri);
        assert_eq!(app.loading, Some(songs[3].uri), "that pause is over");
    }

    #[test]
    fn rustle_stops_when_nothing_plays_any_more() {
        let mut app = waiting();
        let source = on_its_way(&mut app);
        let songs = songs(0..12);
        app.news(News::Songs(source.clone(), songs.clone()));
        app.act(Action::PlayPage(source, Some(0)), 0.0, 0.8);
        for is_second in [false, true] {
            for song in &songs[..MOST_MISSES] {
                assert!(app.loading == Some(song.uri) && !app.is_stuck, "second time: {is_second}");
                refuse(&mut app, song.uri);
            }
            assert!(app.is_stuck && app.loading.is_none() && !app.playing);
            assert!(app.notice.as_ref().is_some_and(|notice| notice.contains("has stopped")));
            if !is_second {
                // Maybe Spotify was not well, so nothing is lost.
                assert_eq!(order(&app, &songs), (0..12).collect::<Vec<_>>());
            }
            app.play_pause();
        }
        assert_eq!(app.loading, Some(songs[MOST_MISSES].uri), "then it goes on with the next one");

        // A song that plays in between shows that it is not Spotify as a whole.
        for song in &songs[5..11] {
            refuse(&mut app, song.uri);
            let next = app.loading.unwrap();
            app.event(Event::Started(next));
            app.listened = PLAYED;
        }
        assert!(!app.is_stuck);
        refuse(&mut app, songs[11].uri);
        assert!(app.is_stuck && app.notice.is_none(), "the list is over");
    }

    #[test]
    fn a_refused_song_does_not_start_music_under_the_dj() {
        let mut app = waiting();
        let source = on_its_way(&mut app);
        let songs = songs(0..4);
        app.news(News::Songs(source.clone(), songs.clone()));
        app.act(Action::PlayPage(source, Some(0)), 0.0, 0.8);
        (app.dj.on, app.dj.waiting) = (true, true);
        refuse(&mut app, songs[0].uri);
        assert!(app.loading.is_none() && !app.is_stuck);
        assert_eq!(app.queue.upcoming().len(), 3, "nothing has moved on");
    }

    #[test]
    fn a_new_version_waits_for_the_next_start() {
        let mut app = app();
        let version = Version::parse("9.0.0").unwrap();
        app.updating(Progress::Loading(version));
        app.updating(Progress::Ready(version));
        assert_eq!(said(&app), "Rustle 9.0.0 is ready for the next start");
        for later in [Progress::Newest, Progress::Failed("No.".into())] {
            app.updating(later);
            assert_eq!(app.update, Progress::Ready(version), "it still waits");
        }
        // Coming back to the window takes the restart back.
        app.act(Action::Restart, 0.0, 0.8);
        assert!(app.restarts.load(Ordering::Relaxed));
        app.come_back();
        assert!(!app.restarts.load(Ordering::Relaxed));
        // The demo and builds of developers never replace themselves.
        assert!(app.program.is_none() && updates::program(false).is_none());
    }

    #[test]
    fn signing_out_ends_the_dj_and_what_was_still_asked_for() {
        let mut app = waiting();
        app.act(Action::Dj, 0.0, 0.8);
        assert!(app.dj.on);
        app.unanswered = 1;
        app.news(News::Account(Account::SignedOut));
        assert!(!app.dj.on && !app.dj.waiting);
        app.news(News::Account(Account::Online));
        app.news(demo::library());
        let count = app.playlists.len();
        let create = || Change::Create { name: "New".into(), songs: Vec::new(), private: false };
        let uri = Uri::new(Kind::Playlist, "1TooLate00000000000001").unwrap();
        app.news(News::Changed(create(), Ok(Outcome::Created(uri))));
        assert_eq!(app.playlists.len(), count, "the one before wanted that");
        app.news(News::Changed(create(), Ok(Outcome::Created(uri))));
        assert_eq!(app.playlists.len(), count + 1);
    }

    #[test]
    fn what_is_here_stays_when_reading_it_again_goes_wrong() {
        let mut app = app();
        app.news(News::Saved(Err("No.".into())));
        assert!(matches!(&app.albums, Some(Ok(albums)) if !albums.is_empty()));

        // A list from before the press does not have the new playlist yet.
        let uri = Uri::new(Kind::Playlist, "1JustAdded000000000001").unwrap();
        app.keep_playlist(uri);
        app.news(demo::library());
        assert!(app.playlist(uri).is_none());
        app.news(News::Changed(Change::Keep { playlist: uri, keep: true }, Ok(Outcome::Done)));
        assert!(app.playlist(uri).is_some());
    }

    #[test]
    fn a_deleted_playlist_can_be_brought_back() {
        let mut app = app();
        let own = app.playlists.iter().rfind(|playlist| playlist.owned && playlist.public).unwrap().clone();
        let on_profile = |app: &App| {
            let you = app.profile.as_ref().unwrap();
            (you.playlists.iter().any(|listed| listed.uri == own.uri), you.total.unwrap())
        };
        let (was_there, total) = on_profile(&app);
        assert!(was_there);
        app.change(Change::Keep { playlist: own.uri, keep: false });
        assert!(app.playlist(own.uri).is_none());
        assert_eq!(on_profile(&app), (false, total - 1));
        app.change(Change::Keep { playlist: own.uri, keep: true });
        let back = &app.playlists[0];
        assert_eq!((back.uri, &back.name, back.total), (own.uri, &own.name, own.total));
        assert!(back.owned && back.editable, "it is still the listener's own");
    }

    #[test]
    fn a_playlist_that_is_added_shows_at_once_and_gets_its_name() {
        let mut app = app();
        let uri = Uri::new(Kind::Playlist, "1Unknown00000000000001").unwrap();
        app.keep_playlist(uri);
        app.keep_playlist(uri);
        assert_eq!(app.playlists.iter().filter(|entry| entry.uri == uri).count(), 1, "pressed twice");
        assert!(app.playlists[0].name.is_empty());
        let head = Head { title: "Far away".into(), total: 31, ..Head::default() };
        app.news(News::Head(Source::Item(uri), head));
        assert_eq!((&*app.playlists[0].name, app.playlists[0].total), ("Far away", 31));
        app.playlists[0].total = 0;
        app.news(News::Head(Source::Item(uri), Head::default()));
        assert_eq!(&*app.playlists[0].name, "Far away", "a name is not lost again");
        app.news(News::Changed(Change::Keep { playlist: uri, keep: true }, Err("No.".into())));
        assert!(app.playlist(uri).is_none(), "Spotify did not want it");

        // A profile that is open tells the name sooner.
        app.act(Action::Open(View::Person("person2".into())), 0.0, 0.8);
        app.keep_people();
        let listed = app.person("person2").unwrap().here.as_ref().unwrap().playlists[0].clone();
        app.keep_playlist(listed.uri);
        assert_eq!(app.playlists[0].name, listed.name);
    }

    #[test]
    fn hearts_tell_why_they_do_not_work_and_try_again() {
        let mut app = app();
        let song = demo::track(3);
        let page = app.pages.get_mut(&Source::Liked).unwrap();
        (page.complete, page.failed) = (false, Some("Spotify did not answer in time.".into()));
        app.like(song.clone());
        assert_eq!(said(&app), "Spotify did not answer in time. Reading your liked songs again ...");
        assert!(app.pages[&Source::Liked].complete);

        let album = demo::track(3).album;
        app.albums = Some(Err("Spotify did not answer in time.".into()));
        app.save_album(album);
        assert_eq!(said(&app), "Spotify did not answer in time. Reading your albums again ...");
        assert!(matches!(&app.albums, Some(Ok(albums)) if !albums.is_empty()));
    }

    #[test]
    fn the_last_song_counts_when_the_window_closes() {
        let mut app = app();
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
