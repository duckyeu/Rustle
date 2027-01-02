//! The DJ at work. Spotify's DJ brings his songs, his words and his voice, and Rustle keeps
//! them in step. If he does not come, or is not wanted, Rustle's own DJ takes his place.

use std::collections::VecDeque;

use rustle_core::tuning::Loudness;
use rustle_engine::soloist::PROGRAM;
use rustle_spotify::{DjSet, Pick, Talk};
use rustle_win::ear::Ear;
use rustle_win::speech::{Line, Speech, speak};

use super::*;
use crate::dj::Slot;

/// How long the music waits for him. Spotify usually needs about two seconds.
const FOR_SONGS: Duration = Duration::from_secs(20);
const FOR_WORDS: Duration = Duration::from_secs(10);
/// Songs that were heard in this time are not new, in seconds.
const LATELY: i64 = 12 * 3600;
/// Playlists that Rustle's own DJ looks through, besides the liked songs.
const PLAYLISTS: usize = 6;
/// The meter of Windows stands this much higher than the loudness of music, in decibels, and
/// one song differs from the next by about this much.
const METER: f32 = 3.0;
const SPREAD: f32 = 2.0;
/// How the sound of a player follows its slider, as long as nothing better is known.
const USUAL_CURVE: f32 = 2.0;

/// What is played when he is done talking.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cue {
    /// The set that he has just announced.
    Set,
    /// One of the songs that wait in the queue.
    Song(usize),
}

enum Voice {
    Asked,
    Here(Arc<[u8]>),
    Missing,
}

#[derive(Default)]
pub struct Dj {
    pub swoosh: Swoosh,
    /// In charge of the music, whether or not the stage is open.
    pub on: bool,
    /// What he says, or has said last.
    pub line: Arc<str>,
    /// Waits for songs, from Spotify or from the library.
    pub waiting: bool,
    speaking: Option<Speech>,
    /// The listener has paused him.
    held: bool,
    /// Counts the lines. One may be reported as over after the next has begun.
    turn: u32,
    /// What he still has to say before the music goes on. Only Spotify's DJ says several things.
    lines: VecDeque<Talk>,
    cue: Option<Cue>,
    /// When the waiting ends, for his songs or for his voice.
    until: Option<Instant>,
    /// What Spotify's DJ plays, and where to ask for more of it.
    picks: Vec<Pick>,
    next: Option<Arc<str>>,
    coming: Option<DjSet>,
    is_asked: bool,
    /// He was asked to start anew. There is no other way to get songs from him then.
    is_fresh: bool,
    /// The listener wanted something else, and he knows what to say to that.
    is_wish: bool,
    /// He has not come this time.
    is_out: bool,
    voices: Vec<(Talk, Voice)>,
    ear: Option<Ear>,
    /// What Rustle's own DJ plays.
    set: Vec<(Slot, Track)>,
    host: dj::Host,
    greeted: bool,
}

impl Dj {
    /// From his first word to his last one, and while his voice is still on the way.
    pub fn is_talking(&self) -> bool {
        self.speaking.is_some() || !self.lines.is_empty()
    }

    /// Whether what plays next is up to him now, and comes without further ado.
    pub(super) fn decides(&self) -> bool {
        self.waiting || self.cue.is_some() || self.is_talking()
    }

    pub fn is_heard(&self) -> bool {
        self.speaking.is_some() && !self.held
    }

    /// How much of the line he has said, from 0 to 1.
    pub fn said(&self) -> f32 {
        match &self.speaking {
            Some(speech) => speech.part(),
            None if self.lines.is_empty() => 1.0,
            None => 0.0,
        }
    }

    /// Whether the songs on the stage are from Spotify's DJ.
    pub fn is_spotifys(&self) -> bool {
        !self.picks.is_empty()
    }

    fn pick(&self, song: Uri) -> Option<&Pick> {
        self.picks.iter().find(|pick| pick.track.uri == song)
    }

    /// He is silent at once. What was to be played after it stays as it is.
    fn hush(&mut self) {
        (self.speaking, self.until, self.held) = (None, None, false);
        self.lines.clear();
    }
}

impl App {
    /// Something is to be heard, or will be in a moment.
    pub fn is_busy(&self) -> bool {
        self.playing || (self.dj.is_talking() && !self.dj.held)
    }

    /// Whether Spotify's DJ is asked for the next songs.
    fn wants_spotifys_dj(&self) -> bool {
        !self.settings.own_dj && !self.dj.is_out
    }

    pub(super) fn dj_on(&mut self) {
        self.dj_off();
        self.play_when_ready = None;
        self.dj.on = true;
        self.dj.ear = (!self.is_demo).then(|| Ear::new(PROGRAM));
        self.command(Command::Pause);
        self.mark(self.position(), false);
        self.next_set(false);
    }

    pub fn dj_off(&mut self) {
        let Dj { swoosh, line, turn, host, .. } = std::mem::take(&mut self.dj);
        self.dj = Dj { swoosh, line, turn, host, ..Dj::default() };
    }

    /// Goes on with other songs. `is_wish` if the listener does not want these any more.
    pub(super) fn next_set(&mut self, is_wish: bool) {
        if !self.wants_spotifys_dj() {
            return self.own_set();
        }
        self.dj.is_wish = is_wish;
        if let Some(set) = self.dj.coming.take() {
            return self.begin(set);
        }
        self.dj.hush();
        (self.dj.waiting, self.dj.cue, self.dj.until) = (true, None, Some(Instant::now() + FOR_SONGS));
        self.dj.line = if is_wish { "Let me see what else there is ..." } else { "Your DJ is on the way ..." }.into();
        self.ask_for_picks();
    }

    fn ask_for_picks(&mut self) {
        if std::mem::replace(&mut self.dj.is_asked, true) {
            return;
        }
        let after = self.dj.next.take();
        self.dj.is_fresh = after.is_none();
        if self.is_demo {
            let post = self.post.clone();
            std::thread::spawn(move || {
                std::thread::sleep(demo::MOMENT);
                post.send(Msg::News(News::Picks(Ok(demo::dj(after.as_deref())))));
            });
            return;
        }
        let since = now() - LATELY;
        let heard = self.history.iter().rev().take_while(|heard| heard.at > since).map(|heard| heard.uri).collect();
        self.ask(|library| library.dj(after, heard));
    }

    pub(super) fn picks(&mut self, answer: Result<DjSet, Arc<str>>) {
        let was_asked = std::mem::take(&mut self.dj.is_asked);
        if !was_asked || !self.wants_spotifys_dj() {
            return;
        }
        match answer {
            Ok(set) if self.dj.waiting => self.begin(set),
            Ok(set) => {
                self.dj.coming = Some(set);
                self.prepare();
            }
            // He may have been here for so long that Spotify has forgotten him.
            Err(_) if !self.dj.is_fresh => self.ask_for_picks(),
            Err(reason) if self.dj.waiting => self.stand_in(&reason),
            // The songs that play now are not over yet, and then he is asked again.
            Err(_) => {}
        }
    }

    /// He says something about the first song of a set, and then plays it.
    fn begin(&mut self, set: DjSet) {
        let line = set.picks.first().and_then(|pick| match self.dj.is_wish {
            true => pick.jump.clone().or_else(|| pick.intro.clone()),
            false => pick.intro.clone().or_else(|| pick.jump.clone()),
        });
        self.dj.lines.extend(line);
        (self.dj.waiting, self.dj.picks, self.dj.next) = (false, set.picks, set.next);
        self.dj.cue = Some(Cue::Set);
        self.talk();
    }

    /// Says the next line as soon as its recording is here. After the last one, the music
    /// goes on.
    fn talk(&mut self) {
        self.dj.until = None;
        let Some(talk) = self.dj.lines.front().cloned() else { return self.play_cue() };
        if self.playing || self.loading.is_some() {
            self.command(Command::Pause);
            self.mark(self.position(), false);
        }
        // Shown at once, and lit up word by word when he says it.
        self.dj.line = talk.text.clone();
        self.fetch(&talk);
        match self.dj.voices.iter().find(|(known, _)| *known == talk) {
            Some((_, Voice::Here(file))) => {
                let line = Line::Recording { file: file.clone(), loudness: talk.loudness, peak: talk.peak };
                self.dj.lines.pop_front();
                self.say_aloud(line);
            }
            Some((_, Voice::Asked)) => self.dj.until = Some(Instant::now() + FOR_WORDS),
            Some((_, Voice::Missing)) | None => {
                self.dj.lines.pop_front();
                self.talk();
            }
        }
    }

    fn fetch(&mut self, talk: &Talk) {
        if self.dj.voices.iter().any(|(known, _)| known == talk) {
            return;
        }
        self.dj.voices.push((talk.clone(), Voice::Asked));
        let talk = talk.clone();
        if self.is_demo {
            let post = self.post.clone();
            std::thread::spawn(move || {
                std::thread::sleep(demo::MOMENT);
                let recording = demo::voice(&talk);
                post.send(Msg::News(News::Voice(talk, Ok(recording))));
            });
        } else {
            self.ask(|library| library.voice(talk));
        }
    }

    pub(super) fn voice(&mut self, talk: &Talk, recording: Result<Arc<[u8]>, Arc<str>>) {
        if recording.is_err() && self.dj.lines.front() != Some(talk) {
            // There is still time. It is asked for again when he wants to say it.
            return self.dj.voices.retain(|(known, _)| known != talk);
        }
        let Some((_, voice)) = self.dj.voices.iter_mut().find(|(known, _)| known == talk) else { return };
        *voice = recording.map_or(Voice::Missing, Voice::Here);
        if self.dj.speaking.is_none() && !self.dj.held && self.dj.lines.front() == Some(talk) {
            self.talk();
        }
    }

    fn say_aloud(&mut self, line: Line) {
        self.learn_volume();
        self.dj.turn = self.dj.turn.wrapping_add(1);
        let (post, turn) = (self.post.clone(), self.dj.turn);
        let done = move || post.send(Msg::Spoken(turn));
        self.dj.speaking = Some(speak(line, self.loudness(), self.voice_volume(), done));
    }

    pub(super) fn spoken(&mut self, turn: u32) {
        if self.dj.turn == turn && self.dj.speaking.take().is_some() {
            self.talk();
        }
    }

    fn play_cue(&mut self) {
        let track = match self.dj.cue.take() {
            Some(Cue::Set) => {
                let set: Vec<Track> = if self.dj.is_spotifys() {
                    self.dj.picks.iter().map(|pick| pick.track.clone()).collect()
                } else {
                    self.dj.set.iter().map(|(_, track)| track.clone()).collect()
                };
                // The set has its own order, and it has to end so that the DJ can speak again.
                (self.queue.shuffle, self.queue.repeat) = (false, Repeat::Off);
                self.growing = None;
                self.queue.play(set, Some(0), 1)
            }
            // The queue may have become shorter while he was talking.
            Some(Cue::Song(index)) => self.queue.jump(index).or_else(|| self.queue.advance(true)),
            None => return,
        };
        match track {
            Some(track) => self.load(&track),
            None => self.next_set(false),
        }
    }

    /// The listener has heard enough of him and wants the music.
    pub(super) fn enough(&mut self) {
        self.dj.hush();
        self.play_cue();
    }

    /// The listener has chosen a song, so there is nothing more to say about the next one.
    pub(super) fn cut_in(&mut self) {
        self.dj.hush();
        self.dj.cue.take_if(|cue| matches!(cue, Cue::Song(_)));
    }

    /// Stops him in the middle of a word, or lets him go on.
    pub(super) fn hold_dj(&mut self) {
        self.dj.held = !self.dj.held;
        match &self.dj.speaking {
            Some(speech) => speech.hold(self.dj.held),
            None if !self.dj.held => self.talk(),
            // His voice is still on the way. While he is paused, nobody waits for it.
            None => self.dj.until = None,
        }
    }

    /// What he says between this song and the next one.
    fn between(&self) -> Vec<Talk> {
        // Nobody wants to hear that again and again.
        if !self.dj.on || self.queue.repeat != Repeat::Off {
            return Vec::new();
        }
        let pick = |track: Option<&Track>| track.and_then(|track| self.dj.pick(track.uri));
        let outro = pick(self.queue.current()).and_then(|pick| pick.outro.clone());
        let intro = pick(self.queue.next()).and_then(|pick| pick.intro.clone());
        outro.into_iter().chain(intro).collect()
    }

    /// The song that follows without a break. None does if he has something to say first.
    pub(super) fn following(&self) -> Option<Uri> {
        let is_free = self.dj.cue.is_none() && self.between().is_empty();
        self.queue.next().filter(|_| is_free).map(|track| track.uri)
    }

    /// A song is over, and nothing follows by itself.
    pub(super) fn song_over(&mut self) {
        if !self.dj.on {
            return;
        }
        if self.dj.cue.is_some() {
            return self.talk();
        }
        if self.dj.is_spotifys() && self.queue.next().is_some() {
            (self.dj.lines, self.dj.cue) = (self.between().into(), Some(Cue::Song(0)));
            return self.talk();
        }
        // Those of the next set come after what he has to say about this one.
        self.dj.lines = self.between().into();
        self.next_set(false);
    }

    /// The listener has skipped a song. Whether the DJ takes over from here.
    pub(super) fn dj_skips(&mut self) -> bool {
        if !self.dj.on || self.dj.waiting {
            // He is about to say what comes next.
            return self.dj.waiting;
        }
        if self.dj.cue.is_some() {
            // He has said it already.
            self.play_cue();
            return true;
        }
        let Some(next) = self.queue.next().map(|track| track.uri) else {
            self.command(Command::Pause);
            self.mark(self.position(), false);
            self.next_set(true);
            return true;
        };
        let pick = self.dj.pick(next).filter(|_| self.queue.repeat == Repeat::Off);
        let Some(talk) = pick.and_then(|pick| pick.jump.clone().or_else(|| pick.intro.clone())) else { return false };
        (self.dj.lines, self.dj.cue) = ([talk].into(), Some(Cue::Song(0)));
        self.talk();
        true
    }

    /// Throws away what is left of these songs.
    pub(super) fn other_songs(&mut self) {
        if !self.dj.on {
            return self.dj_on();
        }
        self.play_when_ready = None;
        if self.dj.waiting {
            return;
        }
        self.command(Command::Pause);
        self.mark(self.position(), false);
        // His set may have a second part that he has something to say about.
        let part = |track: &Track| self.dj.pick(track.uri).is_some_and(|pick| pick.intro.is_some());
        let part = self.queue.upcoming().position(part).filter(|_| self.dj.cue != Some(Cue::Set));
        self.dj.hush();
        let Some(index) = part else { return self.next_set(true) };
        let pick = self.queue.upcoming().nth(index).and_then(|track| self.dj.pick(track.uri));
        let talk = pick.and_then(|pick| pick.jump.clone().or_else(|| pick.intro.clone()));
        self.dj.lines.extend(talk);
        self.dj.cue = Some(Cue::Song(self.queue.added().len() + index));
        self.talk();
    }

    /// Gets everything that he may want to say after this song, while it plays.
    pub(super) fn prepare(&mut self) {
        if !self.dj.is_spotifys() {
            return;
        }
        if self.queue.upcoming().len() < 2 && self.dj.coming.is_none() && self.wants_spotifys_dj() {
            self.ask_for_picks();
        }
        let next = match self.queue.next() {
            Some(track) => self.dj.pick(track.uri),
            None => self.dj.coming.as_ref().and_then(|set| set.picks.first()),
        };
        let outro = self.queue.current().and_then(|track| self.dj.pick(track.uri)?.outro.clone());
        let about = next.map(|pick| [pick.intro.clone(), pick.jump.clone()]);
        let talks: Vec<Talk> = outro.into_iter().chain(about.into_iter().flatten().flatten()).collect();
        let dj = &mut self.dj;
        dj.voices.retain(|(talk, _)| talks.contains(talk) || dj.lines.contains(talk));
        talks.iter().for_each(|talk| self.fetch(talk));
    }

    /// Ends the waiting if it takes too long. The music matters more.
    pub(super) fn keep_talking(&mut self) {
        if !self.is_due(self.dj.until) {
            return;
        }
        self.dj.until = None;
        if self.dj.waiting {
            return self.stand_in("Spotify's DJ did not answer in time.");
        }
        self.dj.lines.pop_front();
        self.talk();
    }

    /// Spotify's DJ does not come.
    fn stand_in(&mut self, reason: &str) {
        self.say(format!("{reason} Rustle's own DJ takes over."));
        self.dj.is_out = true;
        self.own_set();
    }

    /// Rustle's own DJ needs the library for his songs.
    fn own_set(&mut self) {
        let playlists = self.playlists.iter().take(PLAYLISTS).map(|playlist| Source::Item(playlist.uri));
        let sources: Vec<Source> = std::iter::once(Source::Liked).chain(playlists).collect();
        sources.iter().for_each(|source| self.open(source));
        self.dj.hush();
        self.dj.waiting = true;
        self.dj.line = "Give me a moment to look through your library ...".into();
        self.look_through_library();
    }

    /// Plans five songs as soon as all pages are here, and announces the first one.
    pub(super) fn look_through_library(&mut self) {
        if !self.dj.waiting || self.wants_spotifys_dj() || self.library_loading() {
            return;
        }
        self.dj.waiting = false;
        let liked: HashSet<Uri> = self.pages.get(&Source::Liked).into_iter().flat_map(songs).collect();
        let is_list = |source: &Source| match source {
            Source::Liked => true,
            Source::Item(uri) => uri.kind() == Kind::Playlist,
            Source::Search(_) | Source::Radio(_) | Source::Songs(_) | Source::Mix(_) => false,
        };
        let pages = self.pages.iter().filter(|(source, _)| is_list(source));
        let library: Vec<Track> = pages.flat_map(|(_, page)| page.tracks.iter().cloned()).collect();
        let set = dj::plan(&library, &liked, &self.history, now(), seed());
        let Some((slot, first)) = set.first().cloned() else {
            self.dj_off();
            self.dj.line = "I couldn't find enough songs. Like a few songs or add some playlists first.".into();
            return;
        };
        let hour = (self.hour)().into();
        let line = self.dj.host.line(!self.dj.greeted, slot, &first, hour, seed() >> 8);
        (self.dj.greeted, self.dj.line) = (true, line.as_str().into());
        (self.dj.set, self.dj.cue) = (set, Some(Cue::Set));
        (self.dj.picks, self.dj.coming) = (Vec::new(), None);
        self.say_aloud(Line::Text(line));
    }

    pub(super) fn choose_dj(&mut self, own: bool) {
        (self.settings.own_dj, self.dj.is_out) = (own, false);
        self.save_soon();
        // Otherwise the songs that play now come to their end first.
        if self.dj.waiting {
            self.next_set(false);
        }
    }

    /// The songs on the stage, each with a few words about it.
    pub fn on_stage(&self) -> Vec<(&Track, &str)> {
        let dj = &self.dj;
        if !dj.is_spotifys() {
            return dj.set.iter().map(|(slot, track)| (track, slot.reason())).collect();
        }
        let coming = |index: usize| self.queue.added().chain(self.queue.upcoming()).nth(index);
        let songs = match dj.cue {
            Some(Cue::Set) => [None, None],
            Some(Cue::Song(index)) => [coming(index), None],
            // One that was added by hand is not from him.
            None => [self.queue.current(), coming(self.queue.added().len())],
        };
        let place = |song: &Track| dj.picks.iter().position(|pick| pick.track.uri == song.uri);
        let at = songs.into_iter().flatten().find_map(place).unwrap_or(0);
        // A set may have several parts, and he introduces each of them.
        let is_start = |index: &usize| dj.picks[*index].intro.is_some();
        let from = (0..=at).rev().find(is_start).unwrap_or(0).max(at.saturating_sub(2));
        let to = (at + 1..dj.picks.len()).find(is_start).unwrap_or(dj.picks.len());
        dj.picks[from..to].iter().map(|pick| (&pick.track, &*pick.track.album.name)).collect()
    }

    /// How loud the music is at full volume, in decibels.
    fn loudness(&self) -> f32 {
        match self.settings.tuning {
            None => -14.0,
            // Most songs are made to be loud.
            Some(tuning) if !tuning.same_loudness => -9.0,
            Some(tuning) => match tuning.loudness {
                Loudness::Quiet => -19.0,
                Loudness::Normal => -14.0,
                Loudness::Loud => -11.0,
            },
        }
    }

    /// Tests and the demo stay silent, but take the time a line needs.
    fn voice_volume(&self) -> f32 {
        let curve = self.settings.curve.unwrap_or(USUAL_CURVE);
        if self.is_demo { 0.0 } else { self.volume.clamp(0.0, 1.0).powf(curve) }
    }

    /// The voice follows the slider like the music does.
    pub(super) fn volume_changed(&self) {
        if let Some(speech) = &self.dj.speaking {
            speech.set_volume(self.voice_volume());
        }
        self.dj.ear.iter().for_each(Ear::forget);
    }

    /// Nobody says how the sound of the player follows its slider, but it can be heard.
    fn learn_volume(&mut self) {
        let Some(ear) = &self.dj.ear else { return };
        let level = ear.level();
        ear.forget();
        let Some(level) = level else { return };
        let full = 10_f32.powf((self.loudness() + METER) / 20.0);
        if let Some(curve) = curve(self.volume, level / full, self.settings.curve) {
            self.settings.curve = Some(curve);
            self.save_soon();
        }
    }
}

/// By which power of the slider the sound gets smaller, judging by the `level` that was heard
/// compared to full volume. Songs differ, so one of them alone does not decide it.
fn curve(volume: f32, level: f32, before: Option<f32>) -> Option<f32> {
    // Near full volume all curves meet.
    if !(0.05..0.9).contains(&volume) {
        return None;
    }
    let seen = (level.ln() / volume.ln()).clamp(0.5, 6.0);
    let doubt = SPREAD / (-20.0 * volume.log10());
    let known: f32 = if before.is_some() { 0.3 } else { 1.0 };
    let weight = known.powi(2) / (known.powi(2) + doubt.powi(2));
    let before = before.unwrap_or(USUAL_CURVE);
    Some(before + (seen - before) * weight)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui;

    #[test]
    fn a_pause_lasts_while_his_voice_is_on_the_way() {
        let folder = std::env::temp_dir().join("rustle-tests-without-files");
        let mut app = App::new(&egui::Context::default(), folder, true);
        let set = demo::dj(None);
        let talk = set.picks.iter().find_map(|pick| pick.intro.clone()).unwrap();
        (app.dj.on, app.dj.cue) = (true, Some(Cue::Set));
        (app.dj.picks, app.dj.lines) = (set.picks, [talk.clone()].into());
        app.dj.voices.push((talk, Voice::Asked));
        app.dj.until = Some(Instant::now());
        app.play_pause();
        app.keep_talking();
        assert!(app.dj.held && app.dj.is_talking() && app.queue.current().is_none(), "it stays silent");
        app.play_pause();
        assert!(!app.dj.held && app.dj.is_talking() && app.dj.until.is_some(), "and then he goes on");
    }

    #[test]
    fn learns_how_the_player_follows_its_slider() {
        // Some songs are louder and some are quieter than expected, by up to 2.5 decibels.
        let songs = [2.0, -1.5, 0.5, -2.5, 1.0, 2.5, -1.0, -2.0, 1.5, 0.0];
        for real in [1.0_f32, 2.0, 3.0, 4.5] {
            for volume in [0.2_f32, 0.5, 0.75] {
                let mut learned = None;
                for (i, song) in songs.iter().enumerate() {
                    learned = curve(volume, volume.powf(real) * 10_f32.powf(song / 20.0), learned);
                    let off = 20.0 * volume.powf(learned.unwrap() - real).log10();
                    let most = if i < 3 { 4.0 } else { 2.5 };
                    assert!(off.abs() < most, "{real} at {volume}: {off} decibels off after song {i}");
                }
            }
        }
        assert_eq!(curve(1.0, 0.9, Some(2.2)), None, "nothing to learn there");
        assert_eq!(curve(0.0, 0.1, None), None);
        assert!(curve(0.5, 0.0, None).unwrap() <= 6.0 && curve(0.5, 9.0, None).unwrap() >= 0.5);
    }
}
