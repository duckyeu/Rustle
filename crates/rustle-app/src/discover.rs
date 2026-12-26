//! Ways into music: mixes from the listener's own library, and where to look for more.

use std::collections::{HashMap, HashSet};

use rustle_core::{ReleaseDate, Track, Uri};

const MIX: usize = 50;
/// Fewer songs than this are not worth a mix of their own.
const ENOUGH: usize = 8;
const ARTIST_MIXES: usize = 5;

pub struct Mix {
    pub title: String,
    pub about: String,
    pub tracks: Vec<Track>,
}

fn shuffled<T>(mut items: Vec<T>, mut seed: u64) -> Vec<T> {
    seed |= 1;
    for i in (1..items.len()).rev() {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        items.swap(i, (seed % (i as u64 + 1)) as usize);
    }
    items
}

/// The artists with the most liked songs, most first.
pub fn top_artists(liked: &[Track]) -> Vec<(Uri, String)> {
    let mut counts: HashMap<Uri, (usize, &str)> = HashMap::new();
    for artist in liked.iter().filter_map(|track| track.artists.first()) {
        if let Some(uri) = artist.uri {
            counts.entry(uri).or_insert((0, &artist.name)).0 += 1;
        }
    }
    let mut artists: Vec<_> = counts.into_iter().collect();
    artists.sort_by(|a, b| b.1.0.cmp(&a.1.0).then_with(|| a.1.1.cmp(b.1.1)));
    artists.into_iter().map(|(uri, (_, name))| (uri, name.to_owned())).collect()
}

/// Songs by different artists to start a radio from.
pub fn seeds(liked: &[Track], count: usize, seed: u64) -> Vec<Track> {
    let mut artists = HashSet::new();
    let fresh = |track: &Track| artists.insert(track.artists.first().map(|artist| artist.name.clone()));
    let songs = liked.iter().filter(|track| track.playable).cloned().collect();
    shuffled(songs, seed).into_iter().filter(fresh).take(count).collect()
}

/// The title of the page with [`picks`].
pub const PICKS: &str = "Worth another listen";

/// Liked songs that were not played lately, each by another artist.
pub fn picks(liked: &[Track], heard: &HashSet<Uri>, count: usize, seed: u64) -> Vec<Track> {
    let missed: Vec<Track> = liked.iter().filter(|track| !heard.contains(&track.uri)).cloned().collect();
    seeds(&missed, count, seed)
}

/// How long ago something came out, as long as that is worth mentioning.
pub fn ago(released: ReleaseDate, today: i64) -> Option<String> {
    match today - released.days()? {
        0 => Some("out today".into()),
        1 => Some("out yesterday".into()),
        days @ 2..=13 => Some(format!("{days} days ago")),
        days @ 14..=59 => Some(format!("{} weeks ago", days / 7)),
        _ => None,
    }
}

pub fn mixes(liked: &[Track], heard: &HashSet<Uri>, seed: u64) -> Vec<Mix> {
    let mut mixes = Vec::new();
    let mut add = |title: String, about: &str, tracks: Vec<&Track>| {
        if tracks.len() >= ENOUGH {
            let tracks = shuffled(tracks, seed).into_iter().take(MIX).cloned().collect();
            mixes.push(Mix { title, about: about.into(), tracks });
        }
    };
    let missed = liked.iter().filter(|track| !heard.contains(&track.uri)).collect();
    add("Long time no hear".into(), "Liked songs you haven't played in Rustle lately", missed);
    for (uri, name) in top_artists(liked).into_iter().take(ARTIST_MIXES) {
        let by = |track: &&Track| track.artists.iter().any(|artist| artist.uri == Some(uri));
        add(format!("Your {name}"), "Every song of theirs you liked", liked.iter().filter(by).collect());
    }
    let decade = |track: &Track| track.album.released.map(|date| date.year / 10 * 10);
    let mut decades: Vec<u16> = liked.iter().filter_map(decade).collect::<HashSet<_>>().into_iter().collect();
    decades.sort_unstable_by(|a, b| b.cmp(a));
    for year in decades {
        let from = liked.iter().filter(|track| decade(track) == Some(year)).collect();
        add(format!("Your {year}s"), "Liked songs from this decade", from);
    }
    mixes
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo::track;

    #[test]
    fn mixes_hold_what_their_titles_say() {
        let liked: Vec<Track> = (0..160).map(track).collect();
        let heard = liked[..20].iter().map(|track| track.uri).collect();
        let mixes = mixes(&liked, &heard, 5);
        assert!(mixes.len() >= 4);
        assert!(mixes[0].tracks.iter().all(|track| !heard.contains(&track.uri)));
        for mix in &mixes {
            assert!((ENOUGH..=MIX).contains(&mix.tracks.len()), "{}", mix.title);
            if let Some(decade) =
                mix.title.strip_prefix("Your ").and_then(|rest| rest.strip_suffix('s')?.parse::<u16>().ok())
            {
                let year = |track: &Track| track.album.released.unwrap().year / 10 * 10;
                assert!(mix.tracks.iter().all(|track| year(track) == decade));
            }
        }
        assert!(super::mixes(&liked[..3], &HashSet::new(), 5).is_empty());
    }

    #[test]
    fn picks_were_not_heard_lately_and_new_music_says_how_new() {
        let liked: Vec<Track> = (0..160).map(track).collect();
        let heard = liked[..80].iter().map(|track| track.uri).collect();
        let picks = picks(&liked, &heard, 12, 3);
        assert_eq!(picks.len(), 12);
        assert!(picks.iter().all(|track| !heard.contains(&track.uri)));
        let date: ReleaseDate = "2026-12-20".parse().unwrap();
        let after = |days: i64| ago(date, date.days().unwrap() + days);
        assert_eq!((after(0).unwrap(), after(6).unwrap()), ("out today".into(), "6 days ago".into()));
        assert_eq!((after(21).unwrap(), after(200), after(-3)), ("3 weeks ago".into(), None, None));
    }

    #[test]
    fn radios_start_from_different_artists() {
        let liked: Vec<Track> = (0..160).map(track).collect();
        let seeds = seeds(&liked, 10, 3);
        let artists: HashSet<_> = seeds.iter().map(|track| track.artist_line()).collect();
        assert_eq!((seeds.len(), artists.len()), (10, 10));
        assert_eq!(top_artists(&liked).len(), 16);
    }
}
