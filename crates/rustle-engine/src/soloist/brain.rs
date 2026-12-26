//! Decides what to tell Soloist and the app. No clock, no connection, no threads.
//!
//! Rustle owns the queue, but Soloist can only append to its own. So the next song is
//! handed over shortly before it is needed, and if plans change after that, Rustle steps
//! in just before the end, so that the wrong song is never heard.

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
            Ending::Finished | Ending::Prepared => return None,
            Ending::No => {}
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
                tell(out, Event::Problem(Problem::Unavailable(wanted.uri)));
                self.wanted = None;
            }
            return;
        }
        if let Ending::Pausing { until } = self.ending {
            if until <= now {
                self.finish(now, out);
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
            Some(next) if self.queued.front() == Some(&next) => self.ending = Ending::Prepared,
            Some(next) => self.start(next, 0, true, now, out),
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

    fn start(&mut self, uri: Uri, position: u64, playing: bool, now: u64, out: &mut Outputs) {
        self.ending = Ending::No;
        if self.next == Some(uri) {
            self.next = None;
        }
        let until = self.ready().then_some(now + START_LIMIT);
        self.wanted = Some(Wanted { uri, position, playing, until });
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
            Command::SetNext(next) => {
                self.next = next;
                if self.ending == Ending::Prepared {
                    self.ending = Ending::No;
                }
            }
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
                if self.ending == Ending::Prepared {
                    self.ending = Ending::No;
                }
            }
            Command::Play => self.play(now, out),
            Command::Pause => match &mut self.wanted {
                Some(wanted) => wanted.playing = false,
                None => send(out, "pause"),
            },
            Command::Seek(position) => {
                let position = position.as_millis() as u64;
                match &mut self.wanted {
                    Some(wanted) => wanted.position = position,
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
                self.wanted = None;
                self.next = None;
                self.ending = Ending::Finished;
                send(out, "pause");
            }
        }
    }

    fn play(&mut self, now: u64, out: &mut Outputs) {
        let asleep = self.is_asleep();
        if let Some(wanted) = self.wanted.take_if(|_| asleep) {
            self.start(wanted.uri, wanted.position, true, now, out);
        } else if let Some(wanted) = &mut self.wanted {
            wanted.playing = true;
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

    fn lost(&mut self, process: bool, now: u64) {
        self.logged_in = None;
        self.active = false;
        if !process {
            return;
        }
        self.queued.clear();
        self.forget_waiting();
        let position = self.position(now);
        if self.shared.role == Role::Guest {
            // Spotify knows what the others hear. This song may be over by then.
            self.wanted = None;
        } else if let Some(wanted) = &mut self.wanted {
            wanted.until = None;
        } else if let Some(song) = &self.song
            && self.ending != Ending::Finished
            && !self.foreign
        {
            self.wanted = Some(Wanted { uri: song.uri, position, playing: self.playing, until: None });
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
                let same = |song: &Song| message["item"]["uri"].as_str() == Some(&*song.uri.to_string());
                if self.song.as_ref().is_some_and(same) {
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
            "device_changed" => self.active = message["is_active"].as_bool().unwrap_or(self.active),
            _ => {}
        }
    }

    fn signed(&mut self, logged_in: bool, now: u64, out: &mut Outputs) {
        let before = self.logged_in.replace(logged_in);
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
        let Some(uri) = item["uri"].as_str().and_then(|uri| uri.parse::<Uri>().ok()) else { return };
        let length = item["decorations"]["playback"]["duration_ms"].as_u64().filter(|length| *length > 0);
        if self.is_asleep() {
            if self.song.as_ref().is_some_and(|song| song.uri == uri) {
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
            return; // On the way to the wanted song.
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
        if !by_itself {
            self.next = None;
            self.begin(uri, length, now, out);
            self.foreign = true;
            return;
        }
        // Not what was planned, for example a similar song that Spotify picked.
        match self.follows() {
            Some(next) => self.start(next, 0, true, now, out),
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
        let ended = status == "idle" && self.end().is_some_and(|end| end <= now + self.near_end());
        if playing != self.playing {
            (self.position, self.position_at) = (self.position(now), now);
            self.playing = playing;
            self.report_position(now, out);
        }
        if ended && self.wanted.is_none() {
            self.finish(now, out);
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
