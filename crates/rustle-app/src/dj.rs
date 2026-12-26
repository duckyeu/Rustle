//! Rustle's DJ: picks short sets from the listener's own library and announces them.
//!
//! Everything is decided here, on this computer, by plain rules. Nothing is sent to an
//! AI service, and the DJ only says what Rustle knows for certain.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::Write;
use std::path::Path;
use std::sync::Arc;

use rustle_core::{Track, Uri};
use serde::{Deserialize, Serialize};

const HOUR: i64 = 3600;
/// About two years for somebody who listens every day.
const KEPT: usize = 30_000;
/// One song per line, so that nothing but the new line is written after each song.
const FILE: &str = "history.jsonl";
/// Where older versions kept the last thousand songs.
const OLD_FILE: &str = "history.json";
const EDITIONS: [&str; 9] = ["remaster", "live", "edit", "version", "mix", "deluxe", "mono", "stereo", "feat"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Heard {
    pub uri: Uri,
    /// Tells editions of one song apart from different songs.
    pub song: String,
    pub artist: String,
    /// Seconds since 1970, when it was over.
    pub at: i64,
    pub skipped: bool,
    /// How long it was heard, in milliseconds. 0 if an older version did not note it.
    #[serde(default)]
    pub ms: u32,
}

/// What was played, oldest first. Stays on this computer.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct History(VecDeque<Heard>);

impl History {
    pub fn load(folder: &Path) -> Self {
        if let Ok(text) = std::fs::read(folder.join(FILE)) {
            // A line may be cut off if the power failed. The others still count.
            let lines = text.split(|byte| *byte == b'\n').filter_map(|line| serde_json::from_slice(line).ok());
            let mut history = Self(lines.collect());
            if history.0.len() > KEPT + KEPT / 10 {
                history.0.drain(..history.0.len() - KEPT);
                history.write(folder);
            }
            return history;
        }
        let old = std::fs::read(folder.join(OLD_FILE)).ok();
        let history: Self = old.and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default();
        history.write(folder);
        history
    }

    /// Writes everything beside the old file first, so that a crash never costs it.
    fn write(&self, folder: &Path) {
        let mut text = Vec::new();
        for heard in &self.0 {
            let _ = serde_json::to_writer(&mut text, heard).map(|()| text.push(b'\n'));
        }
        let draft = folder.join("history.part");
        if std::fs::write(&draft, text).is_ok() {
            let _ = std::fs::rename(&draft, folder.join(FILE));
        }
    }

    /// Writes down the song that was added last.
    pub fn save_last(&self, folder: &Path) {
        let Some(mut line) = self.0.back().and_then(|heard| serde_json::to_vec(heard).ok()) else { return };
        line.push(b'\n');
        let file = std::fs::OpenOptions::new().create(true).append(true).open(folder.join(FILE));
        let _ = file.and_then(|mut file| file.write_all(&line));
    }

    pub fn add(&mut self, track: &Track, at: i64, skipped: bool, ms: u32) {
        let (song, artist) = (song_key(track), artist(track));
        self.0.push_back(Heard { uri: track.uri, song, artist, at, skipped, ms });
        while self.0.len() > KEPT {
            self.0.pop_front();
        }
    }

    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &Heard> {
        self.0.iter()
    }

    /// How often a song was heard, in any edition.
    pub fn times(&self, track: &Track) -> usize {
        let song = song_key(track);
        self.0.iter().filter(|heard| !heard.skipped && heard.song == song).count()
    }

    pub fn songs(&self) -> HashSet<Uri> {
        self.0.iter().map(|heard| heard.uri).collect()
    }

    /// Every song once, those played last first.
    pub fn lately(&self) -> impl Iterator<Item = Uri> {
        let mut seen = HashSet::new();
        self.0.iter().rev().map(|heard| heard.uri).filter(move |uri| seen.insert(*uri))
    }

    /// The last seven days, of which the last one began at `today`.
    pub fn week(&self, today: i64) -> Week {
        const DAY: i64 = 24 * HOUR;
        let mut week = Week::default();
        let mut artists: HashMap<&str, usize> = HashMap::new();
        for heard in self.0.iter().filter(|heard| !heard.skipped) {
            let ago = (today + DAY - 1 - heard.at).max(0) / DAY;
            if let Some(day) = 6_usize.checked_sub(ago as usize) {
                week.days[day] += 1;
                *artists.entry(&heard.artist).or_default() += 1;
            }
        }
        let best = artists.into_iter().filter(|(name, _)| !name.is_empty());
        // The name decides between equals, so that it does not change with every look.
        week.artist = best.max_by_key(|&(name, count)| (count, std::cmp::Reverse(name))).map(|(name, _)| name.into());
        week
    }

    /// What the listener thinks of each artist, from -1 (keeps skipping) to 1 (keeps
    /// listening). Fades with a half-life of two weeks, so one bad evening does not ban
    /// anybody.
    fn tastes(&self, now: i64) -> HashMap<&str, f32> {
        let mut tastes: HashMap<&str, f32> = HashMap::new();
        for heard in &self.0 {
            let days = (now - heard.at).max(0) as f32 / (24 * HOUR) as f32;
            let weight = 0.5_f32.powf(days / 14.0) * if heard.skipped { -0.6 } else { 0.15 };
            *tastes.entry(&heard.artist).or_default() += weight;
        }
        tastes.values_mut().for_each(|taste| *taste = taste.tanh());
        tastes
    }
}

/// What was heard in the last seven days, without skipped songs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Week {
    /// Songs on each day. Today is the last one.
    pub days: [usize; 7],
    /// Heard more often than anybody else.
    pub artist: Option<Arc<str>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    Favourite,
    Familiar,
    /// Saved, but not heard for a long time.
    Rediscovery,
    /// From a playlist, never saved and never heard here.
    Fresh,
}

impl Slot {
    /// Shown next to the song, so the choice is never a mystery.
    pub fn reason(self) -> &'static str {
        match self {
            Self::Favourite => "You play this artist often",
            Self::Familiar => "From your liked songs",
            Self::Rediscovery => "Liked, but not played here lately",
            Self::Fresh => "From your playlists, not liked yet",
        }
    }
}

fn artist(track: &Track) -> String {
    track.artists.first().map(|artist| artist.name.to_string()).unwrap_or_default()
}

fn song_key(track: &Track) -> String {
    format!("{}|{}", artist(track).to_lowercase(), plain_title(&track.name).to_lowercase())
}

/// The title without notes such as "(Live)" or "- 2011 Remaster".
fn plain_title(title: &str) -> &str {
    let starts = [" - ", " (", " ["].into_iter().filter_map(|mark| title.find(mark));
    let is_note = |&at: &usize| {
        let note = title[at..].to_lowercase();
        EDITIONS.iter().any(|word| note.contains(word))
    };
    starts.filter(is_note).min().map_or(title, |end| &title[..end])
}

/// Titles as a voice can read them: no notes and no symbols that would be spelled out.
fn speakable(text: &str) -> String {
    let words = plain_title(text).replace('&', " and ").replace(['_', '*', '#', '~', '|', '/', '<', '>'], " ");
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn jitter(seed: u64, uri: &Uri) -> f32 {
    let hash = uri
        .id()
        .bytes()
        .fold(seed ^ 0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3));
    // Similar addresses give similar sums, so the bits are stirred once more.
    let hash = (hash ^ hash >> 33).wrapping_mul(0xff51_afd7_ed55_8ccd);
    let hash = (hash ^ hash >> 33).wrapping_mul(0xc4ce_b9fe_1a85_ec53);
    (hash >> 40) as f32 / 16_777_216.0 * 0.25
}

/// Picks up to five songs by five artists. `library` may name a song more than once.
pub fn plan(library: &[Track], liked: &HashSet<Uri>, history: &History, now: i64, seed: u64) -> Vec<(Slot, Track)> {
    let last: HashMap<&str, i64> = history.0.iter().map(|heard| (&*heard.song, heard.at)).collect();
    let tastes = history.tastes(now);
    let taste = |track: &Track| tastes.get(&*artist(track)).copied().unwrap_or(0.0);
    let mut artists: HashSet<String> = history.0.iter().rev().take(4).map(|heard| heard.artist.clone()).collect();
    let keyed: Vec<(String, &Track)> = library
        .iter()
        .filter(|track| track.playable && (60_000..=600_000).contains(&track.length.0))
        .map(|track| (song_key(track), track))
        .collect();
    let mut used = HashSet::new();
    let mut set = Vec::new();
    for slot in [Slot::Favourite, Slot::Familiar, Slot::Rediscovery, Slot::Fresh, Slot::Favourite] {
        let score = |(key, track): &(String, &Track)| {
            let hours = last.get(&**key).map(|at| (now - at) / HOUR);
            if hours.is_some_and(|hours| hours < 4) || used.contains(key) || artists.contains(&artist(track)) {
                return None;
            }
            let (saved, taste) = (liked.contains(&track.uri), taste(track));
            let fits = match slot {
                Slot::Favourite => taste.max(0.0) + if saved { 0.3 } else { 0.0 },
                Slot::Familiar => f32::from(u8::from(saved)),
                Slot::Rediscovery => f32::from(u8::from(saved && hours.is_none_or(|hours| hours > 24 * 14))),
                Slot::Fresh => f32::from(u8::from(!saved && hours.is_none())),
            };
            let rested = hours.map_or(1.0, |hours| (hours as f32 / 168.0).min(1.0));
            Some(fits * (0.4 + 0.6 * rested) + 0.7 * taste + jitter(seed, &track.uri))
        };
        let best = keyed.iter().filter_map(|song| Some((score(song)?, song))).max_by(|a, b| a.0.total_cmp(&b.0));
        let Some((_, (key, track))) = best else { break };
        used.insert(key.clone());
        artists.insert(artist(track));
        let slot = honest(slot, liked.contains(&track.uri), last.contains_key(&**key), taste(track));
        set.push((slot, (*track).clone()));
    }
    set
}

/// A small library cannot fill every slot properly, and the label must still be true.
fn honest(slot: Slot, saved: bool, heard: bool, taste: f32) -> Slot {
    match (slot, saved) {
        (Slot::Favourite, _) if taste > 0.2 => Slot::Favourite,
        (Slot::Rediscovery, true) if !heard => Slot::Rediscovery,
        (_, true) => Slot::Familiar,
        (_, false) => Slot::Fresh,
    }
}

const OPENERS: [&str; 3] = [
    "Good {part}. I've gone through your library and picked a few songs. First up, {artist}, with {title}.",
    "Good {part}, nice to have you here. Let's start with {title}, by {artist}.",
    "Hey. The next few songs are all yours. We open with {artist}. This is {title}.",
];
const FAMILIAR: [&str; 4] = [
    "Next up, {artist}, with {title}.",
    "Let's keep it moving. Here's {title}, by {artist}.",
    "Stay right there. {artist} is up next.",
    "On we go, with {title}, by {artist}.",
];
const REDISCOVERY: [&str; 3] = [
    "This one has been waiting in your library. {title}, by {artist}.",
    "Let's dust something off. {artist}, with {title}.",
    "Remember liking this one? {title}, by {artist}.",
];
const FRESH: [&str; 3] = [
    "Here's one from your playlists that you haven't liked yet. {artist}, with {title}.",
    "Let's dig a little deeper into your playlists. This is {artist}.",
    "Something from further down the pile. {title}, by {artist}.",
];

#[derive(Default)]
pub struct Host {
    said: VecDeque<&'static str>,
}

impl Host {
    /// Says hello, or introduces the next set, without repeating the last few lines.
    pub fn line(&mut self, first: bool, slot: Slot, track: &Track, hour: i64, seed: u64) -> String {
        let bank: &[&'static str] = match slot {
            _ if first => &OPENERS,
            Slot::Rediscovery => &REDISCOVERY,
            Slot::Fresh => &FRESH,
            Slot::Favourite | Slot::Familiar => &FAMILIAR,
        };
        let start = (seed % bank.len() as u64) as usize;
        let mut lines = bank.iter().cycle().skip(start).take(bank.len());
        let line = *lines.find(|line| !self.said.contains(line)).unwrap_or(&bank[start]);
        self.said.push_back(line);
        if self.said.len() > 2 {
            self.said.pop_front();
        }
        let part = match hour {
            5..=11 => "morning",
            12..=17 => "afternoon",
            _ => "evening",
        };
        let line = line.replace("{part}", part);
        line.replace("{title}", &speakable(&track.name)).replace("{artist}", &speakable(&artist(track)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo::track;

    const NOW: i64 = 1_800_000_000;

    fn library() -> (Vec<Track>, HashSet<Uri>) {
        let songs: Vec<Track> = (0..80).map(track).collect();
        let liked = songs.iter().step_by(2).map(|track| track.uri).collect();
        (songs, liked)
    }

    #[test]
    fn counts_the_songs_of_a_week() {
        let (songs, _) = library();
        let mut history = History::default();
        let day = 24 * HOUR;
        for (song, at) in [(1, -7 * day), (2, -6 * day), (3, -1), (3, 0), (3, HOUR)] {
            history.add(&songs[song], NOW + at, false, 0);
        }
        history.add(&songs[4], NOW + 2, true, 0);
        let week = history.week(NOW);
        assert_eq!(week.days, [1, 0, 0, 0, 0, 1, 2]);
        assert_eq!(week.artist.as_deref(), Some(&*artist(&songs[3])));
        assert_eq!(history.lately().take(2).collect::<Vec<_>>(), [songs[4].uri, songs[3].uri]);
    }

    #[test]
    fn the_history_survives_a_new_version_and_a_power_cut() {
        let folder = std::env::temp_dir().join(format!("rustle-history-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (songs, _) = library();
        // As older versions wrote it.
        let old = format!(r#"[{{"uri":"{}","song":"a|b","artist":"a","at":5,"skipped":false}}]"#, songs[0].uri);
        std::fs::write(folder.join(OLD_FILE), old).unwrap();
        let mut history = History::load(&folder);
        assert_eq!(history.iter().map(|heard| (heard.at, heard.ms)).collect::<Vec<_>>(), [(5, 0)]);
        history.add(&songs[1], 9, true, 4000);
        history.save_last(&folder);
        let cut = std::fs::OpenOptions::new().append(true).open(folder.join(FILE)).unwrap();
        (&cut).write_all(br#"{"uri":"spotify:tr"#).unwrap();
        let read = History::load(&folder);
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(read.iter().map(|heard| (heard.at, heard.ms)).collect::<Vec<_>>(), [(5, 0), (9, 4000)]);
        assert_eq!(read.iter().next_back().unwrap().uri, songs[1].uri);
    }

    #[test]
    fn a_set_has_five_songs_by_five_artists() {
        let (songs, liked) = library();
        let set = plan(&songs, &liked, &History::default(), NOW, 3);
        let artists: HashSet<_> = set.iter().map(|(_, track)| artist(track)).collect();
        assert_eq!((set.len(), artists.len()), (5, 5));
        for (slot, track) in &set {
            assert_eq!(*slot == Slot::Fresh, !liked.contains(&track.uri), "the reason has to be true");
        }
        assert!(plan(&[], &liked, &History::default(), NOW, 3).is_empty());
    }

    #[test]
    fn does_not_repeat_itself_all_evening() {
        let (songs, liked) = library();
        let (mut history, mut seen) = (History::default(), HashSet::new());
        for round in 0..8 {
            for (_, track) in plan(&songs, &liked, &history, NOW + round, round as u64) {
                assert!(seen.insert(song_key(&track)), "{}", track.name);
                history.add(&track, NOW + round, false, 0);
            }
        }
        assert!(seen.len() >= 35, "{}", seen.len());
    }

    #[test]
    fn skipping_an_artist_counts_for_a_while() {
        let (songs, liked) = library();
        let skipped = artist(&songs[0]);
        let mut history = History::default();
        for _ in 0..3 {
            history.add(&songs[0], NOW - 6 * HOUR, true, 0);
        }
        for song in &songs[1..6] {
            history.add(song, NOW - 5 * HOUR, false, 0);
        }
        assert!(history.tastes(NOW)[&*skipped] < -0.8);
        assert!(history.tastes(NOW + 60 * 24 * HOUR)[&*skipped] > -0.2);
        assert!(plan(&songs, &liked, &history, NOW, 1).iter().all(|(_, track)| artist(track) != skipped));
    }

    #[test]
    fn lines_vary_and_can_be_read_aloud() {
        let mut song = track(1);
        song.name = "Paper & Wire (Live at the Pier) - 2011 Remaster".into();
        let (mut host, mut before) = (Host::default(), String::new());
        for round in 0..40 {
            let slot = [Slot::Favourite, Slot::Rediscovery, Slot::Fresh][round % 3];
            let line = host.line(round == 0, slot, &song, 20, 7);
            assert!(!line.contains(['{', '&', '(']) && !line.contains("Remaster"), "{line}");
            assert!(line.split_whitespace().count() <= 30 && line != before, "{line}");
            before = line;
        }
        assert_eq!(speakable("Été Café (Live)"), "Été Café");
        assert_eq!(plain_title("Placeholder (Part Two)"), "Placeholder (Part Two)");
    }
}
