//! Decides what to tell Soloist and the app. No clock, no connection, no threads.
//!
//! Rustle owns the queue, but Soloist can only append to its own. So the next song is
//! handed over shortly before it is needed, and if plans change after that, Rustle steps
//! in just before the end, so that the wrong song is never heard.
//!
//! Soloist never says that a song cannot be played. It passes over it in silence and goes on
//! with a song of its own choice. That must not be taken for a choice of the listener, so
//! every song that was not asked for raises the question what became of the one that was.

use std::collections::VecDeque;
use std::time::Duration;

use rustle_core::Uri;
use rustle_core::engine::{Capabilities, Command, Event, Problem, Role};
use serde_json::{Value, json};

mod shared;

use shared::Shared;

/// When the next song is handed over, in milliseconds before the end.
const HAND_OVER: u64 = 15_000;
/// When to step in before the end. Soloist needs a moment to react.
const STEP_IN: u64 = 200;
/// The same for pausing, which takes longer: Soloist has already prepared a song of its
/// own choice by then, and a pause that comes too late lets it play.
const PAUSE_AT: u64 = 500;
/// How long after the end a song that starts counts as Soloist's own idea.
const QUIET: u64 = 4_000;
/// How much earlier than expected a song may end.
const NEAR_END: u64 = 3_000;
const START_LIMIT: u64 = 15_000;
const PAUSE_LIMIT: u64 = 1_000;
/// How long the wanted song may still take once another one has begun instead. That one may
/// only be late news, so a moment is needed.
const STRAY_LIMIT: u64 = 4_000;
/// A song that is left this soon, and of which no more than `HEARD` was played, did not work.
const FRESH: u64 = 10_000;
const HEARD: u64 = 2_000;
/// How long Soloist may do nothing with a song that has just begun.
const IDLE_LIMIT: u64 = 3_000;
/// When to ask for the next song if Soloist does not go on to it by itself.
const LATE: u64 = 5_000;
/// How long Soloist may still talk about songs that the listener has skipped since.
const LATE_NEWS: u64 = 5_000;
/// How many names of songs are kept in mind: those around the current one.
const MOST_NAMES: usize = 8;

pub enum Input {
    Do(Command),
    Heard(Value),
    Lost { process: bool },
    Tick,
}

#[derive(Debug, PartialEq)]
pub enum Output {
    Send(Value),
    Tell(Event),
}

struct Song {
    uri: Uri,
    length: Option<u64>,
}

/// A song that was asked for but has not started yet.
struct Wanted {
    uri: Uri,
    position: u64,
    playing: bool,
    /// When to give up. Only set once Soloist has been asked.
    until: Option<u64>,
    /// Nobody chose it: it is asked for because it was next. Plans may still change.
    was_next: bool,
}

/// What a song is called, in small letters.
struct Name {
    uri: Uri,
    title: String,
    artist: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Ending {
    No,
    /// Everything is prepared, Soloist goes on by itself.
    Prepared,
    Pausing {
        until: u64,
    },
    Finished,
}

pub struct Brain {
    logged_in: Option<bool>,
    active: bool,
    song: Option<Song>,
    wanted: Option<Wanted>,
    next: Option<Uri>,
    hold: bool,
    /// Handed over to Soloist and not played yet.
    queued: VecDeque<Uri>,
    /// Started from a phone, so its end is not ours to manage.
    foreign: bool,
    ending: Ending,
    /// Until when anything that starts by itself is stopped again.
    quiet_until: u64,
    /// The song that Soloist moved on to by itself and that was stopped.
    intruder: Option<Uri>,
    names: VecDeque<Name>,
    /// What was asked for and when. Each of them may still begin for a moment, also after the
    /// listener has chosen another one.
    asked: VecDeque<(Uri, u64)>,
    /// A song that Spotify plays under another address: that address, and the song's own.
    alias: Option<(Uri, Uri)>,
    /// When the current song began.
    begun_at: u64,
    /// When a song that began but does not play is given up.
    idle_until: Option<u64>,
    /// When the next song should have begun by itself, while the ending is `Prepared`.
    late_at: u64,
    /// The listener paused when the next song was due, so it must not begin by itself.
    held: bool,
    playing: bool,
    position: u64,
    position_at: u64,
    quality: String,
    volume: Option<u64>,
    /// How long before the end of a song Soloist fades into the next one.
    overlap: u64,
    shared: Shared,
}

impl Default for Brain {
    fn default() -> Self {
        Self {
            logged_in: None,
            active: false,
            song: None,
            wanted: None,
            next: None,
            hold: false,
            queued: VecDeque::new(),
            foreign: false,
            ending: Ending::No,
            quiet_until: 0,
            intruder: None,
            names: VecDeque::new(),
            asked: VecDeque::new(),
            alias: None,
            begun_at: 0,
            idle_until: None,
            late_at: 0,
            held: false,
            playing: false,
            position: 0,
            position_at: 0,
            quality: String::new(),
            volume: None,
            overlap: 0,
            shared: Shared::default(),
        }
    }
}

type Outputs = Vec<Output>;

fn send(out: &mut Outputs, command: &str) {
    out.push(Output::Send(json!({ "type": "command", "command": command })));
}

fn send_with(out: &mut Outputs, command: &str, field: &str, value: impl Into<Value>) {
    out.push(Output::Send(json!({ "type": "command", "command": command, field: value.into() })));
}

fn tell(out: &mut Outputs, event: Event) {
    out.push(Output::Tell(event));
}

/// Rustle decides on the order of songs, so Soloist must not.
fn keep_order(out: &mut Outputs) {
    for command in ["set_shuffle", "set_repeat_track", "set_repeat_context"] {
        send_with(out, command, "enabled", false);
    }
}

fn tell_length(length: Option<u64>, out: &mut Outputs) {
    if let Some(length) = length {
        tell(out, Event::Length(Duration::from_millis(length)));
    }
}

impl Brain {
    pub fn logged_in(&self) -> Option<bool> {
        self.logged_in
    }

    /// When to call again with [`Input::Tick`] if nothing else happens.
    pub fn deadline(&self) -> Option<u64> {
        if let Some(wanted) = &self.wanted {
            return wanted.until;
        }
        match self.ending {
            Ending::Pausing { until } => return Some(until),
            Ending::Prepared => return (!self.held).then_some(self.late_at),
            Ending::Finished => return None,
            Ending::No => {}
        }
        if self.idle_until.is_some() {
            return self.idle_until;
        }
        let end = self.end()?;
        let lead = if self.should_hand_over() { self.hand_over() } else { self.lead() };
        Some(end.saturating_sub(lead))
    }

    pub fn handle(&mut self, input: Input, now: u64) -> Outputs {
        let mut out = Vec::new();
        match input {
            Input::Do(command) => self.obey(command, now, &mut out),
            Input::Heard(message) => self.hear(&message, now, &mut out),
            Input::Lost { process } => self.lost(process, now),
            Input::Tick => {}
        }
        self.tick(now, &mut out);
        out
    }

    fn position(&self, now: u64) -> u64 {
        let gone = if self.playing { now.saturating_sub(self.position_at) } else { 0 };
        let length = self.song.as_ref().and_then(|song| song.length).unwrap_or(u64::MAX);
        self.position.saturating_add(gone).min(length)
    }

    /// The moment the song ends, if it is playing and ours to manage.
    fn end(&self) -> Option<u64> {
        let length = self.song.as_ref()?.length?;
        let ours = self.playing && !self.foreign && !self.is_shared() && self.logged_in == Some(true);
        ours.then(|| self.position_at.saturating_add(length.saturating_sub(self.position)))
    }

    fn should_hand_over(&self) -> bool {
        self.next.is_some() && !self.hold && self.queued.is_empty()
    }

    /// The song that follows without a break.
    fn follows(&self) -> Option<Uri> {
        self.next.filter(|_| !self.hold)
    }

    fn lead(&self) -> u64 {
        self.overlap + if self.follows().is_some() { STEP_IN } else { PAUSE_AT }
    }

    fn hand_over(&self) -> u64 {
        HAND_OVER + self.overlap
    }

    /// A change of song this close to the end happened by itself.
    fn near_end(&self) -> u64 {
        NEAR_END + self.overlap
    }

    /// With crossfade, the end of a song is where the next one begins to be heard. If none
    /// follows, it has to stop there, or Soloist would fade into a song of its own choice.
    pub fn set_overlap(&mut self, overlap: u64) {
        self.overlap = overlap;
    }

    fn ready(&self) -> bool {
        self.logged_in == Some(true)
    }

    /// Paused when Soloist was restarted, and not touched since.
    fn is_asleep(&self) -> bool {
        self.ready() && self.wanted.as_ref().is_some_and(|wanted| wanted.until.is_none())
    }

    fn tick(&mut self, now: u64, out: &mut Outputs) {
        if let Some(wanted) = &self.wanted {
            if wanted.until.is_some_and(|until| until <= now) {
                self.give_up(wanted.uri, now, out);
            }
            return;
        }
        if self.idle_until.is_some_and(|until| until <= now)
            && let Some(song) = &self.song
        {
            return self.give_up(song.uri, now, out);
        }
        if let Ending::Pausing { until } = self.ending {
            if until <= now {
                self.finish(now, out);
            }
            return;
        }
        if self.ending == Ending::Prepared && self.late_at <= now && !self.held {
            match self.follows() {
                Some(next) => self.go_on(next, now, out),
                None => self.finish(now, out),
            }
            return;
        }
        let Some(end) = self.end().filter(|_| self.ending == Ending::No) else { return };
        if self.should_hand_over()
            && end <= now + self.hand_over()
            && let Some(next) = self.next
        {
            send_with(out, "add_to_queue", "uri", next.to_string());
            self.queued.push_back(next);
        }
        if end > now + self.lead() {
            return;
        }
        match self.follows() {
            None => {
                send(out, "pause");
                self.ending = Ending::Pausing { until: now + PAUSE_LIMIT };
            }
            Some(next) if self.queued.front() == Some(&next) => {
                (self.ending, self.late_at) = (Ending::Prepared, end.max(now) + LATE);
            }
            Some(next) => self.go_on(next, now, out),
        }
    }

    fn finish(&mut self, now: u64, out: &mut Outputs) {
        self.ending = Ending::Finished;
        self.quiet_until = now + QUIET;
        self.intruder = None;
        self.playing = false;
        self.hold = false;
        if let Some(song) = &self.song {
            tell(out, Event::Finished(song.uri));
        }
    }

    /// Nothing will come of this song. The app says what to play instead, and until then
    /// nothing else is accepted.
    fn give_up(&mut self, uri: Uri, now: u64, out: &mut Outputs) {
        (self.wanted, self.idle_until) = (None, None);
        if !self.is_shared() {
            (self.ending, self.playing) = (Ending::Finished, false);
            self.quiet_until = now + QUIET;
            self.queued.retain(|queued| *queued != uri);
            self.next.take_if(|next| *next == uri);
        }
        tell(out, Event::Problem(Problem::Unavailable(uri)));
    }

    /// Another song began instead of the wanted one. The next moments decide.
    fn doubt(&mut self, instead: Option<Uri>, now: u64) {
        let Some(wanted) = &mut self.wanted else { return };
        if let Some(until) = &mut wanted.until {
            *until = (*until).min(now + STRAY_LIMIT);
            self.intruder = instead.or(self.intruder);
        }
    }

    /// Whether the current song has only just begun and hardly anything of it was played.
    fn is_unheard(&self, now: u64) -> bool {
        let is_ours = self.song.is_some() && !self.foreign && !self.is_shared() && self.ending == Ending::No;
        is_ours && now < self.begun_at + FRESH && self.position(now) < HEARD
    }

    fn name(&mut self, uri: Uri, title: &str, artist: &str) {
        self.names.retain(|name| name.uri != uri);
        self.names.truncate(MOST_NAMES - 1);
        self.names.push_front(Name { uri, title: title.to_lowercase(), artist: artist.to_lowercase() });
    }

    /// Whether this song was asked for a moment ago, before the one that counts now.
    fn is_late_news(&self, uri: Uri, now: u64) -> bool {
        self.asked.iter().any(|(asked, at)| *asked == uri && now < at + LATE_NEWS)
    }

    /// Which song this is. One with another address may still be the one that was asked for,
    /// from another release.
    fn recognise(&mut self, item: &Value) -> Option<Uri> {
        let uri: Uri = item["uri"].as_str()?.parse().ok()?;
        // The next song may have the same name, so this comes first while nothing changes.
        let current = self.song.as_ref().map(|song| song.uri);
        let is_current = self.alias.is_some_and(|(address, song)| address == uri && Some(song) == current);
        if is_current && self.wanted.is_none() && self.ending == Ending::No {
            return current;
        }
        let expected =
            [self.wanted.as_ref().map(|wanted| wanted.uri), self.queued.front().copied(), self.next, current];
        let text = |value: &Value| value["decorations"]["identity"]["name"].as_str().map(str::to_lowercase);
        let Some(title) = text(item).filter(|_| !self.is_shared() && !expected.contains(&Some(uri))) else {
            return Some(uri);
        };
        let artist = text(&item["decorations"]["creators"][0]["entity"]);
        let is_it = |song: &Uri| {
            let same = |name: &Name| {
                name.uri == *song && name.title == title && artist.as_ref().is_none_or(|artist| name.artist == *artist)
            };
            self.names.iter().any(same)
        };
        let found = expected.into_iter().flatten().find(is_it);
        if let Some(song) = found {
            self.alias = Some((uri, song));
        }
        found.or(Some(uri))
    }

    fn start(&mut self, uri: Uri, position: u64, playing: bool, now: u64, out: &mut Outputs) {
        self.ending = Ending::No;
        (self.idle_until, self.held) = (None, false);
        if self.next == Some(uri) {
            self.next = None;
        }
        let until = self.ready().then_some(now + START_LIMIT);
        self.wanted = Some(Wanted { uri, position, playing, until, was_next: false });
        self.asked.truncate(MOST_NAMES - 1);
        self.asked.push_front((uri, now));
        if !self.ready() {
            return;
        }
        if !self.active {
            send(out, "activate");
        }
        if self.queued.front() == Some(&uri) {
            // Already waiting in Soloist's queue, where it would otherwise stay behind.
            send(out, "skip_next");
            send(out, "play");
        } else {
            send_with(out, "play", "uri", uri.to_string());
        }
    }

    /// Starts the song that follows, because Soloist does not do it.
    fn go_on(&mut self, next: Uri, now: u64, out: &mut Outputs) {
        self.start(next, 0, true, now, out);
        if let Some(wanted) = &mut self.wanted {
            wanted.was_next = true;
        }
    }

    /// The song that is on its way was only the next one, and now something else is.
    fn change_next(&mut self, next: Option<Uri>, now: u64, out: &mut Outputs) {
        match (next, &mut self.wanted) {
            // It is not asked for before the connection is back, or before Play.
            (Some(next), Some(wanted)) if wanted.until.is_none() => wanted.uri = next,
            (Some(next), _) => {
                let playing = self.wanted.as_ref().is_none_or(|wanted| wanted.playing);
                self.go_on(next, now, out);
                if let Some(wanted) = &mut self.wanted {
                    wanted.playing = playing;
                }
            }
            (None, _) => {
                self.wanted = None;
                send(out, "pause");
                self.finish(now, out);
            }
        }
    }

    fn obey(&mut self, command: Command, now: u64, out: &mut Outputs) {
        match command {
            Command::Load { item, position, playing, next } => {
                self.hold = false;
                let position = position.as_millis() as u64;
                if self.is_shared() {
                    self.start_for_all(item, position, playing, now, out);
                } else {
                    self.start(item, position, playing, now, out);
                }
                self.next = next;
            }
            Command::SetNext(next) if self.is_shared() => self.plan(next, out),
            Command::SetNext(next) => match self.wanted.as_ref().filter(|wanted| wanted.was_next) {
                Some(wanted) if next == Some(wanted.uri) => {}
                Some(_) => self.change_next(next, now, out),
                None => {
                    self.next = next;
                    self.plan_again();
                }
            },
            Command::Name { item, title, artist } => self.name(item, &title, &artist),
            Command::Activate => {
                if self.ready() && !self.active {
                    send(out, "activate");
                }
            }
            Command::Share(role) => self.share(role, out),
            Command::Skip { forward } => self.skip(forward, now, out),
            Command::Enqueue(uri) => self.enqueue(uri, out),
            Command::HoldAfterCurrent(hold) => {
                self.hold = hold;
                if hold && self.wanted.as_ref().is_some_and(|wanted| wanted.was_next) {
                    return self.change_next(None, now, out);
                }
                self.plan_again();
            }
            Command::Play => self.play(now, out),
            Command::Pause => match &mut self.wanted {
                Some(wanted) => {
                    wanted.playing = false;
                    // What is heard now is not the wanted song, and that may never come.
                    if self.intruder.is_some() {
                        send(out, "pause");
                    }
                }
                None => {
                    (self.idle_until, self.held) = (None, self.ending == Ending::Prepared);
                    send(out, "pause");
                }
            },
            Command::Seek(position) => {
                let position = position.as_millis() as u64;
                let is_over = self.ending == Ending::Finished && !self.is_shared();
                match &mut self.wanted {
                    Some(wanted) => wanted.position = position,
                    // Soloist may have a song of its own there by now. The one that is over waits
                    // for Play instead.
                    None if is_over => {
                        if let Some(uri) = self.song.as_ref().map(|song| song.uri).filter(|_| !self.foreign) {
                            let (playing, until) = (false, None);
                            self.wanted = Some(Wanted { uri, position, playing, until, was_next: false });
                        }
                    }
                    None => {
                        self.ending = Ending::No;
                        send_with(out, "seek", "position_ms", position);
                    }
                }
            }
            Command::SetVolume(volume) => {
                let percent = (volume.clamp(0.0, 1.0) * 100.0).round() as u64;
                send_with(out, "set_volume", "volume", percent);
            }
            // The process is restarted for this, which the worker does.
            Command::Tune(_) => {}
            Command::Stop => {
                (self.wanted, self.next, self.idle_until) = (None, None, None);
                self.ending = Ending::Finished;
                send(out, "pause");
            }
        }
    }

    /// What follows has changed just before the end. Once the song is over, only its time limit
    /// is left to act on that.
    fn plan_again(&mut self) {
        if self.ending == Ending::Prepared && self.playing {
            self.ending = Ending::No;
        }
    }

    fn play(&mut self, now: u64, out: &mut Outputs) {
        let asleep = self.is_asleep();
        if std::mem::take(&mut self.held) {
            self.late_at = now + LATE;
        }
        if let Some(wanted) = self.wanted.take_if(|_| asleep) {
            self.start(wanted.uri, wanted.position, true, now, out);
        } else if let Some(wanted) = &mut self.wanted {
            // The pause may have reached Soloist after the song had been asked for.
            if !std::mem::replace(&mut wanted.playing, true) && wanted.until.is_some() && self.intruder.is_some() {
                send_with(out, "play", "uri", wanted.uri.to_string());
            }
        } else if self.ending == Ending::Finished {
            let again = self.song.as_ref().map(|song| song.uri);
            if let Some(uri) = self.next.or(again) {
                self.start(uri, 0, true, now, out);
            }
        } else if let Some(song) = self.song.as_ref().filter(|_| self.shared.is_uncertain && !self.playing) {
            self.start(song.uri, self.position(now), true, now, out);
        } else {
            send(out, "play");
        }
    }

    /// A song that does not start without a connection is not to blame. It is asked for again.
    fn wait_for_connection(&mut self) {
        self.idle_until = None;
        if let Some(wanted) = &mut self.wanted {
            wanted.until = None;
        }
    }

    fn lost(&mut self, process: bool, now: u64) {
        self.logged_in = None;
        self.active = false;
        self.wait_for_connection();
        if !process {
            return;
        }
        self.queued.clear();
        self.forget_waiting();
        let position = self.position(now);
        if self.shared.role == Role::Guest {
            // Spotify knows what the others hear. This song may be over by then.
            self.wanted = None;
        } else if self.wanted.is_none()
            && let Some(song) = &self.song
            && self.ending != Ending::Finished
            && !self.foreign
        {
            let (uri, playing) = (song.uri, self.playing);
            self.wanted = Some(Wanted { uri, position, playing, until: None, was_next: false });
        }
        self.position = position;
        self.playing = false;
    }

    fn hear(&mut self, message: &Value, now: u64, out: &mut Outputs) {
        match message["type"].as_str().unwrap_or_default() {
            "auth_state" => {
                self.active = message["is_active"].as_bool().unwrap_or(false);
                self.signed(message["logged_in"].as_bool().unwrap_or(false), now, out);
            }
            "playback_state" => {
                self.active = message["is_active"].as_bool().unwrap_or(self.active);
                let status = message["status"].as_str();
                if self.song.is_some() || self.wanted.is_some() || status == Some("playing") {
                    self.item(&message["item"], now, out);
                }
                self.hear_volume(&message["volume"], out);
                self.hear_quality(&message["audio_quality"], out);
                self.hear_position(&message["position"], now);
                self.hear_status(status, now, out);
            }
            "track_changed" => {
                let uri = self.recognise(&message["item"]);
                if uri.is_some() && uri == self.song.as_ref().map(|song| song.uri) {
                    self.repeat(now, out);
                }
                self.item(&message["item"], now, out);
            }
            "playback_changed" => self.hear_status(message["status"].as_str(), now, out),
            "position_sync" => {
                self.hear_position(&message["position"], now);
                if self.ending == Ending::Prepared && self.position < NEAR_END {
                    self.repeat(now, out);
                    self.hear_position(&message["position"], now);
                }
                self.report_position(now, out);
            }
            "queue_changed" => self.hear_queue(&message["upcoming"], out),
            "volume_changed" => self.hear_volume(&message["volume"], out),
            // Only the last command can be meant, but nothing says so. If the song begins all
            // the same, it was another one.
            "error" if !self.is_shared() => self.doubt(None, now),
            "device_changed" => self.active = message["is_active"].as_bool().unwrap_or(self.active),
            _ => {}
        }
    }

    fn signed(&mut self, logged_in: bool, now: u64, out: &mut Outputs) {
        let before = self.logged_in.replace(logged_in);
        if !logged_in {
            self.wait_for_connection();
        }
        if !logged_in || before == Some(true) {
            return;
        }
        let capabilities = Capabilities { volume: true, seek: true, breaks: true, local: true };
        tell(out, Event::Ready(capabilities));
        if self.shared.role != Role::Guest {
            keep_order(out);
        }
        self.ask_queue(out);
        // A paused song stays where it is. Starting it only to pause it would be heard.
        if let Some(wanted) = self.wanted.take_if(|wanted| wanted.playing) {
            self.start(wanted.uri, wanted.position, true, now, out);
        }
    }

    fn item(&mut self, item: &Value, now: u64, out: &mut Outputs) {
        let Some(uri) = self.recognise(item) else { return };
        let length = item["decorations"]["playback"]["duration_ms"].as_u64().filter(|length| *length > 0);
        if self.is_asleep() {
            let is_stopped = self.ending == Ending::Finished && self.intruder == Some(uri);
            if is_stopped || self.song.as_ref().is_some_and(|song| song.uri == uri) {
                return;
            }
            self.wanted = None;
        }
        if let Some(wanted) = self.wanted.take_if(|wanted| wanted.uri == uri) {
            self.begin(uri, length, now, out);
            if wanted.position > 0 {
                send_with(out, "seek", "position_ms", wanted.position);
            }
            if !wanted.playing {
                send(out, "pause");
            }
            return;
        }
        if let Some(song) = self.song.as_mut().filter(|song| song.uri == uri) {
            if length.is_some() && song.length != length {
                song.length = length;
                tell_length(length, out);
            }
            return;
        }
        if self.is_shared() {
            return self.follow(uri, length, now, out);
        }
        if self.wanted.is_some() {
            // On the way to the wanted song, or not going there at all.
            if !self.is_late_news(uri, now) && self.intruder != Some(uri) {
                self.doubt(Some(uri), now);
            }
            return;
        }
        if self.ending == Ending::Finished {
            if self.intruder == Some(uri) {
                return;
            }
            if now < self.quiet_until {
                self.queued.retain(|queued| *queued != uri);
                self.intruder = Some(uri);
                return send(out, "pause");
            }
        }
        let by_itself = self.end().is_some_and(|end| end <= now + self.near_end())
            || matches!(self.ending, Ending::Prepared | Ending::Pausing { .. });
        if self.queued.front() == Some(&uri) {
            self.queued.pop_front();
            if self.next == Some(uri) && !self.hold {
                self.next = None;
                return self.begin(uri, length, now, out);
            }
        }
        if !by_itself && self.is_unheard(now) && self.is_late_news(uri, now) {
            return;
        }
        if !by_itself
            && self.is_unheard(now)
            && let Some(song) = self.song.as_ref().map(|song| song.uri)
        {
            self.intruder = Some(uri);
            return self.give_up(song, now, out);
        }
        if !by_itself {
            self.next = None;
            self.begin(uri, length, now, out);
            self.foreign = true;
            return;
        }
        // Not what was planned, for example a similar song that Spotify picked.
        match self.follows() {
            Some(next) => {
                // Soloist has passed over it, so it does not wait there any more.
                let was_waiting = self.queued.front() == Some(&next);
                if was_waiting {
                    self.queued.pop_front();
                }
                self.go_on(next, now, out);
                if was_waiting {
                    self.doubt(Some(uri), now);
                }
            }
            None => {
                send(out, "pause");
                self.finish(now, out);
                self.intruder = Some(uri);
            }
        }
    }

    /// Begins the same song once more, if it was also waiting in the queue.
    fn repeat(&mut self, now: u64, out: &mut Outputs) {
        let Some((uri, length)) = self.song.as_ref().map(|song| (song.uri, song.length)) else { return };
        let is_due = self.ending == Ending::Prepared && self.queued.front() == Some(&uri);
        if self.wanted.is_none() && (is_due || self.is_first_waiting(uri)) {
            if is_due {
                self.next = None;
            }
            self.begin(uri, length, now, out);
        }
    }

    fn begin(&mut self, uri: Uri, length: Option<u64>, now: u64, out: &mut Outputs) {
        if self.queued.front() == Some(&uri) {
            self.queued.pop_front();
        }
        self.song = Some(Song { uri, length });
        self.foreign = false;
        self.ending = Ending::No;
        (self.position, self.position_at) = (0, now);
        (self.begun_at, self.idle_until, self.held) = (now, None, false);
        tell(out, Event::Started(uri));
        tell_length(length, out);
        self.passed(uri, out);
    }

    fn hear_position(&mut self, position: &Value, now: u64) {
        let Some(at) = position["position_ms"].as_u64() else { return };
        self.position = at;
        self.position_at = position["timestamp_ms"].as_u64().map_or(now, |time| time.min(now));
    }

    fn hear_status(&mut self, status: Option<&str>, now: u64, out: &mut Outputs) {
        let Some(status) = status else { return };
        let playing = status == "playing";
        if playing && self.is_asleep() {
            self.wanted = None; // Somebody pressed play on a phone.
        }
        if let Ending::Pausing { .. } = self.ending {
            // Not "buffering": that is Soloist loading a song of its own choice.
            if matches!(status, "paused" | "idle") {
                self.finish(now, out);
            }
            return;
        }
        if playing && self.is_shared() && self.ending == Ending::Finished {
            self.ending = Ending::No; // Somebody lets the last song play again.
        }
        if playing && self.ending == Ending::Finished && self.wanted.is_none() {
            if now < self.quiet_until {
                return send(out, "pause");
            }
            // Later than that, somebody pressed play on a phone.
            if let Some(uri) = self.intruder.take() {
                self.next = None;
                self.begin(uri, None, now, out);
                self.foreign = true;
            }
        }
        if status != "idle" {
            self.idle_until = None;
        } else if self.wanted.is_none() && self.is_unheard(now) {
            self.idle_until.get_or_insert(now + IDLE_LIMIT);
        }
        let ended = status == "idle" && self.end().is_some_and(|end| end <= now + self.near_end());
        if playing != self.playing {
            (self.position, self.position_at) = (self.position(now), now);
            self.playing = playing;
            self.report_position(now, out);
        }
        if ended && self.wanted.is_none() {
            match self.follows() {
                // It should go on, and maybe it does in a moment.
                Some(_) if self.ending == Ending::Prepared => {}
                Some(_) => (self.ending, self.late_at) = (Ending::Prepared, now + IDLE_LIMIT),
                None => self.finish(now, out),
            }
        }
    }

    fn report_position(&self, now: u64, out: &mut Outputs) {
        if self.wanted.is_none() && self.song.is_some() && self.ending != Ending::Finished {
            let position = Duration::from_millis(self.position(now));
            tell(out, Event::Position { position, playing: self.playing });
        }
    }

    fn hear_volume(&mut self, volume: &Value, out: &mut Outputs) {
        let Some(percent) = volume.as_u64().map(|percent| percent.min(100)) else { return };
        if self.volume.replace(percent) != Some(percent) {
            tell(out, Event::Volume(percent as f32 / 100.0));
        }
    }

    fn hear_quality(&mut self, quality: &Value, out: &mut Outputs) {
        let text = match (quality["tier"].as_str(), quality["source_bit_depth"].as_u64()) {
            (Some("lossless"), Some(bits)) => format!("Lossless, {bits}-bit"),
            (Some("lossless"), None) => "Lossless".into(),
            (Some("very_high"), _) => "Very high".into(),
            (Some("high"), _) => "High".into(),
            (Some("normal"), _) => "Normal".into(),
            (Some("low"), _) => "Low".into(),
            _ => return,
        };
        if text != self.quality {
            tell(out, Event::Quality(text.as_str().into()));
            self.quality = text;
        }
    }
}

#[cfg(test)]
mod tests;
