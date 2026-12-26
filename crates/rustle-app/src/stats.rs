//! The numbers behind the statistics page: what was heard in Rustle, and what is in the
//! library. All of it is calculated here, from the history and the liked songs.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use rustle_core::{ReleaseDate, Track, Uri};

use crate::dj::{Heard, History};

pub const DAY: i64 = 86_400;
/// Rustle is newer than this. Older entries come from a clock that was wrong.
const FIRST: i64 = 1_704_067_200;
const WEEKDAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
/// More artists than these are not listed, and more songs.
const BEST: usize = 8;
const MOST_SONGS: usize = 50;
const STEPS: i64 = 120;

/// How far back the numbers from this computer look.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Period {
    #[default]
    Week,
    Month,
    All,
}

impl Period {
    fn days(self) -> Option<i64> {
        match self {
            Self::Week => Some(7),
            Self::Month => Some(30),
            Self::All => None,
        }
    }
}

/// One column of the chart over time.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Column {
    /// What it stands for, such as "Tuesday, 22 December".
    pub name: String,
    /// The word below it. Not every column has one.
    pub tick: String,
    pub ms: u64,
    pub songs: usize,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Totals {
    pub ms: u64,
    /// Without skipped ones.
    pub songs: usize,
    pub skipped: usize,
    pub artists: usize,
}

/// What was heard in Rustle during a period.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Listening {
    /// The day of the first song that Rustle ever noted.
    pub since: String,
    /// How many days the period has.
    pub days: i64,
    pub totals: Totals,
    /// The same number of days before it, unless Rustle is too new for that.
    pub before: Option<Totals>,
    /// Older versions did not note for how long a song was heard.
    pub is_estimated: bool,
    /// Heard for the first time, unless all of them are.
    pub new_artists: Option<usize>,
    /// Days in a row with music, until now and at most.
    pub streak: (usize, usize),
    pub columns: Vec<Column>,
    /// Milliseconds for each weekday, from Monday on, and each hour.
    pub hours: [[u64; 24]; 7],
    /// With the time, most first.
    pub artists: Vec<(String, u64)>,
    /// How often each was heard, most first. Editions of a song count as one.
    pub songs: Vec<(Uri, usize)>,
}

fn length(heard: &Heard) -> u64 {
    match (heard.ms, heard.skipped) {
        (0, true) => 30_000,
        (0, false) => 200_000,
        (ms, _) => ms.into(),
    }
}

/// Most first. The name decides between equals, so that the order stays the same.
fn ranked<K: Ord, V: Ord + Copy>(counted: impl IntoIterator<Item = (K, V)>) -> Vec<(K, V)> {
    let mut ranked: Vec<(K, V)> = counted.into_iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    ranked
}

impl Listening {
    /// `clock` turns seconds since 1970 into what the clock on the wall showed then.
    pub fn new(history: &History, period: Period, now: i64, clock: impl Fn(i64) -> i64) -> Self {
        // It is the same for all songs of an hour.
        let mut ahead: HashMap<i64, i64> = HashMap::new();
        let mut local = |at: i64| at + *ahead.entry(at.div_euclid(3600)).or_insert_with(|| clock(at) - at);
        let today = local(now).div_euclid(DAY);
        let all: Vec<(i64, i64, &Heard)> = history
            .iter()
            .filter(|heard| heard.at >= FIRST)
            .map(|heard| (local(heard.at), heard))
            .map(|(at, heard)| (at.div_euclid(DAY), at.rem_euclid(DAY) / 3600, heard))
            .filter(|(day, ..)| *day <= today)
            .collect();
        let Some(first) = all.iter().map(|(day, ..)| *day).min() else { return Self::default() };
        let days = period.days().unwrap_or(today - first + 1);
        let from = today - days + 1;
        let within = |from: i64, to: i64| all.iter().filter(move |(day, ..)| (from..=to).contains(day));

        let mut hours = [[0; 24]; 7];
        let mut artists: HashMap<&str, u64> = HashMap::new();
        let mut songs: HashMap<&str, (usize, u64, Uri)> = HashMap::new();
        for (day, hour, heard) in within(from, today) {
            hours[weekday(*day)][*hour as usize] += length(heard);
            *artists.entry(&heard.artist).or_default() += length(heard);
            if !heard.skipped {
                let song = songs.entry(&heard.song).or_insert((0, 0, heard.uri));
                *song = (song.0 + 1, song.1 + length(heard), heard.uri);
            }
        }
        artists.remove("");
        let songs = ranked(songs);
        let mut known: HashMap<&str, i64> = HashMap::new();
        for (day, _, heard) in &all {
            let first = known.entry(&heard.artist).or_insert(*day);
            *first = (*first).min(*day);
        }
        let is_new = |day: &&i64| (from..=today).contains(*day);
        Self {
            since: short_date(first),
            days,
            totals: totals(within(from, today)),
            before: period.days().filter(|_| first <= from - days).map(|_| totals(within(from - days, from - 1))),
            is_estimated: within(from, today).any(|(.., heard)| heard.ms == 0),
            new_artists: (first < from).then(|| known.values().filter(is_new).count()),
            streak: streak(&all.iter().filter(|(.., heard)| !heard.skipped).map(|(day, ..)| *day).collect(), today),
            columns: columns(from, today, within(from, today)),
            hours,
            artists: ranked(artists).into_iter().take(BEST).map(|(name, ms)| (name.to_owned(), ms)).collect(),
            songs: songs.into_iter().map(|(_, (count, _, uri))| (uri, count)).take(MOST_SONGS).collect(),
        }
    }

    /// The weekday and the hour with the most music.
    pub fn favourite_time(&self) -> Option<(&'static str, usize)> {
        let all =
            self.hours.iter().enumerate().flat_map(|(day, hours)| hours.iter().enumerate().map(move |it| (day, it)));
        let (day, (hour, ms)) = all.max_by_key(|(_, (_, ms))| **ms)?;
        (*ms > 0).then_some((WEEKDAYS[day], hour))
    }

    /// How many percent of the time was in the morning, afternoon, evening and night.
    pub fn times_of_day(&self) -> [(&'static str, u64); 4] {
        let time = |is_in: fn(usize) -> bool| -> u64 {
            let hours = self.hours.iter().flat_map(|day| day.iter().enumerate());
            hours.filter(|(hour, _)| is_in(*hour)).map(|(_, ms)| ms).sum()
        };
        let [morning, afternoon, evening, night] = percent([
            time(|hour| (5..12).contains(&hour)),
            time(|hour| (12..18).contains(&hour)),
            time(|hour| (18..23).contains(&hour)),
            time(|hour| !(5..23).contains(&hour)),
        ]);
        [("Morning", morning), ("Afternoon", afternoon), ("Evening", evening), ("Night", night)]
    }
}

/// Whole numbers that add up to 100. Those that would lose most are rounded up.
fn percent<const N: usize>(parts: [u64; N]) -> [u64; N] {
    let all = parts.iter().sum::<u64>();
    if all == 0 {
        return [0; N];
    }
    let mut shares = parts.map(|part| 100 * part / all);
    let missing = 100 - shares.iter().sum::<u64>();
    let mut order: Vec<usize> = (0..N).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(100 * parts[i] % all));
    order.into_iter().take(missing as usize).for_each(|i| shares[i] += 1);
    shares
}

fn totals<'a>(heard: impl Iterator<Item = &'a (i64, i64, &'a Heard)>) -> Totals {
    let mut totals = Totals::default();
    let mut artists = HashSet::new();
    for (.., heard) in heard {
        totals.ms += length(heard);
        *if heard.skipped { &mut totals.skipped } else { &mut totals.songs } += 1;
        if !heard.skipped && !heard.artist.is_empty() {
            artists.insert(&*heard.artist);
        }
    }
    Totals { artists: artists.len(), ..totals }
}

/// How many days in a row there was music: until now, and at most.
fn streak(days: &BTreeSet<i64>, today: i64) -> (usize, usize) {
    let (mut run, mut most, mut last) = (0, 0, i64::MIN);
    for day in days {
        run = if *day == last + 1 { run + 1 } else { 1 };
        (most, last) = (most.max(run), *day);
    }
    // Today is not over yet.
    (if last >= today - 1 { run } else { 0 }, most)
}

/// How much time one column stands for.
#[derive(Clone, Copy, PartialEq)]
enum Step {
    Day,
    Week,
    Month,
}

impl Step {
    fn start(self, day: i64) -> i64 {
        match self {
            Self::Day => day,
            Self::Week => day - weekday(day) as i64,
            Self::Month => day - date(day).2 + 1,
        }
    }

    fn next(self, start: i64) -> i64 {
        match self {
            Self::Day => start + 1,
            Self::Week => start + 7,
            // Somewhere in the first days of the next month.
            Self::Month => self.start(start + 32),
        }
    }

    fn name(self, start: i64) -> String {
        let (year, month, day) = date(start);
        match self {
            Self::Day => format!("{}, {day} {}", WEEKDAYS[weekday(start)], MONTHS[month - 1]),
            Self::Week => format!("{} to {}", short_date(start), short_date(start + 6)),
            Self::Month => format!("{} {year}", MONTHS[month - 1]),
        }
    }
}

fn columns<'a>(from: i64, today: i64, heard: impl Iterator<Item = &'a (i64, i64, &'a Heard)>) -> Vec<Column> {
    let step = match today - from {
        ..=31 => Step::Day,
        32..=200 => Step::Week,
        _ => Step::Month,
    };
    let mut sums: BTreeMap<i64, (u64, usize)> = BTreeMap::new();
    for (day, _, heard) in heard {
        let sum = sums.entry(step.start(*day)).or_default();
        *sum = (sum.0 + length(heard), sum.1 + usize::from(!heard.skipped));
    }
    let starts = std::iter::successors(Some(step.start(from)), |start| Some(step.next(*start)));
    let starts: Vec<i64> = starts.take_while(|start| *start <= today).collect();
    let short = |start: i64| {
        let (_, month, _) = date(start);
        &MONTHS[month - 1][..3]
    };
    let tick = |i: usize, start: i64| match step {
        Step::Day if starts.len() <= 7 => WEEKDAYS[weekday(start)][..3].to_owned(),
        Step::Day if (starts.len() - 1 - i).is_multiple_of(7) => format!("{} {}", date(start).2, short(start)),
        // The first week of a month carries its name.
        Step::Week if date(start).2 <= 7 => short(start).to_owned(),
        Step::Month if starts.len() <= 12 || date(start).1 % 3 == 1 => short(start).to_owned(),
        _ => String::new(),
    };
    let column = |(i, start): (usize, &i64)| {
        let (ms, songs) = sums.get(start).copied().unwrap_or_default();
        Column { name: step.name(*start), tick: tick(i, *start), ms, songs }
    };
    starts.iter().enumerate().map(column).collect()
}

/// Monday is 0. The first day of 1970 was a Thursday.
fn weekday(day: i64) -> usize {
    (day + 3).rem_euclid(7) as usize
}

/// Year, month and day of the month, in the calendar of today.
fn date(day: i64) -> (i64, usize, i64) {
    // Counts in years that begin in March, so that a leap day is the last one of its year.
    let day = day + 719_468;
    let era = day.div_euclid(146_097);
    let of_era = day.rem_euclid(146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    (year + era * 400 + i64::from(month <= 2), month as usize, day)
}

fn short_date(day: i64) -> String {
    let (_, month, of_month) = date(day);
    format!("{of_month} {}", &MONTHS[month - 1][..3])
}

/// With the year, for days that may be long ago.
pub fn long_date(at: i64) -> String {
    let day = at.div_euclid(DAY);
    format!("{} {}", short_date(day), date(day).0)
}

pub fn month_of(at: i64) -> String {
    let (year, month, _) = date(at.div_euclid(DAY));
    format!("{} {year}", MONTHS[month - 1])
}

/// An artist with the number of their liked songs.
#[derive(Debug, Clone, PartialEq)]
pub struct Liked {
    pub name: Arc<str>,
    pub uri: Option<Uri>,
    pub songs: usize,
}

/// A song that stands out among the liked ones.
#[derive(Debug, Clone, PartialEq)]
pub struct Record {
    pub what: &'static str,
    pub why: String,
    /// Its place among the liked songs.
    pub index: usize,
    pub track: Track,
}

/// What is in the library.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Collection {
    pub songs: usize,
    /// Those that were liked in the last thirty days.
    pub recent: usize,
    pub ms: u64,
    pub artists: usize,
    /// From the oldest one to the newest one, also those without a song.
    pub decades: Vec<(u16, usize)>,
    pub most_liked: Vec<Liked>,
    /// How many of today's liked songs there were at moments that are equally far apart.
    pub growth: Vec<(i64, usize)>,
    /// When years or months began in that time.
    pub calendar: Vec<(i64, String)>,
    /// The month with the most new ones.
    pub best_month: Option<(String, usize)>,
    pub records: Vec<Record>,
}

impl Collection {
    /// `added` says when the songs were liked, as far as that is known.
    pub fn new(liked: &[Track], added: &HashMap<Uri, i64>, now: i64) -> Self {
        let mut artists: HashMap<&str, (usize, Option<Uri>)> = HashMap::new();
        for artist in liked.iter().filter_map(|track| track.artists.first()) {
            let entry = artists.entry(&artist.name).or_insert((0, artist.uri));
            entry.0 += 1;
        }
        let count = artists.len();
        let most_liked = ranked(artists).into_iter().filter(|(name, (songs, _))| !name.is_empty() && *songs > 1);
        let mut times: Vec<i64> = liked.iter().filter_map(|track| added.get(&track.uri)).copied().collect();
        times.sort_unstable();
        Self {
            songs: liked.len(),
            recent: times.len() - times.partition_point(|time| *time < now - 30 * DAY),
            ms: liked.iter().map(|track| u64::from(track.length.0)).sum(),
            artists: count,
            decades: decades(liked),
            most_liked: most_liked
                .take(BEST)
                .map(|(name, (songs, uri))| Liked { name: name.into(), uri, songs })
                .collect(),
            growth: growth(&times, now),
            calendar: times.first().map(|first| calendar(*first, now)).unwrap_or_default(),
            best_month: best_month(&times),
            records: records(liked, added),
        }
    }
}

fn decades(liked: &[Track]) -> Vec<(u16, usize)> {
    let mut counted: BTreeMap<u16, usize> = BTreeMap::new();
    for date in liked.iter().filter_map(|track| track.album.released) {
        *counted.entry(date.year / 10 * 10).or_default() += 1;
    }
    let (Some(first), Some(last)) = (counted.keys().next(), counted.keys().next_back()) else { return Vec::new() };
    (*first..=*last).step_by(10).map(|decade| (decade, counted.get(&decade).copied().unwrap_or(0))).collect()
}

/// `times` are in order.
fn growth(times: &[i64], now: i64) -> Vec<(i64, usize)> {
    let Some(first) = times.first().filter(|_| times.len() > 1) else { return Vec::new() };
    let span = (now - first).max(1);
    let at = |i: i64| first + span * i / STEPS;
    (0..=STEPS).map(|i| (at(i), times.partition_point(|time| *time <= at(i)))).collect()
}

/// Where years begin. In a time that is not so long, where months begin.
fn calendar(from: i64, to: i64) -> Vec<(i64, String)> {
    let is_long = to - from > 700 * DAY;
    let first = Step::Month.next(Step::Month.start(from.div_euclid(DAY)));
    let months = std::iter::successors(Some(first), |start| Some(Step::Month.next(*start)));
    let named = |start: i64| match date(start) {
        (year, 1, _) => Some((start * DAY, year.to_string())),
        (_, month, _) => (!is_long).then(|| (start * DAY, MONTHS[month - 1][..3].to_owned())),
    };
    months.take_while(|start| start * DAY <= to).filter_map(named).collect()
}

fn best_month(times: &[i64]) -> Option<(String, usize)> {
    let month = |time: &i64| Step::Month.start(time.div_euclid(DAY));
    let runs = times.chunk_by(|a, b| month(a) == month(b));
    let best = runs.max_by_key(|run| run.len())?;
    Some((month_of(best[0]), best.len()))
}

fn records(liked: &[Track], added: &HashMap<Uri, i64>) -> Vec<Record> {
    type Dated<T> = (T, usize);
    let all = || liked.iter().enumerate();
    let liking = || all().filter_map(|(i, track)| Some((*added.get(&track.uri)?, i)));
    let release = || all().filter_map(|(i, track)| Some((track.album.released?, i)));
    let length = || all().filter(|(_, track)| track.length.0 > 0).map(|(i, track)| (track.length, i));
    let record = |what, why: String, index: usize| Record { what, why, index, track: liked[index].clone() };
    let year = |(date, _): &Dated<ReleaseDate>| date.year.to_string();
    [
        liking().min().map(|(at, i)| record("First liked", long_date(at), i)),
        release().min().map(|it| record("Oldest", year(&it), it.1)),
        release().max().map(|it| record("Newest", year(&it), it.1)),
        length().max().map(|(length, i)| record("Longest", length.to_string(), i)),
        length().min().map(|(length, i)| record("Shortest", length.to_string(), i)),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// A time as one would say it: "42 min", "3 h 5 min" or "2 days 4 h".
pub fn spoken(ms: u64) -> String {
    let minutes = (ms + 30_000) / 60_000;
    match (minutes / 1440, minutes / 60 % 24, minutes % 60) {
        (0, 0, minutes) => format!("{minutes} min"),
        (0, hours, 0) => format!("{hours} h"),
        (0, hours, minutes) => format!("{hours} h {minutes} min"),
        (1, 0, _) => "1 day".into(),
        (1, hours, _) => format!("1 day {hours} h"),
        (days, 0, _) => format!("{days} days"),
        (days, hours, _) => format!("{days} days {hours} h"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo::track;

    /// A Wednesday at noon.
    const NOW: i64 = 20_810 * DAY + 12 * 3600;

    fn heard(entries: &[(usize, i64, bool, u32)]) -> History {
        let mut history = History::default();
        entries.iter().for_each(|&(song, ago, skipped, ms)| history.add(&track(song), NOW - ago, skipped, ms));
        history
    }

    #[test]
    fn knows_the_calendar() {
        assert_eq!(date(0), (1970, 1, 1));
        assert_eq!((date(-1), date(59)), ((1969, 12, 31), (1970, 3, 1)));
        assert_eq!([19_781, 19_782, 19_783].map(date), [(2024, 2, 28), (2024, 2, 29), (2024, 3, 1)]);
        assert_eq!((weekday(0), weekday(4), weekday(-3)), (3, 0, 0));
        assert_eq!((long_date(NOW), month_of(NOW)), ("23 Dec 2026".into(), "December 2026".into()));
        assert_eq!(WEEKDAYS[weekday(NOW.div_euclid(DAY))], "Wednesday");
        // All days of eight years follow each other.
        let mut last = date(18_000);
        for day in 18_001..21_000 {
            let next = date(day);
            assert!(next.2 == last.2 + 1 && next.1 == last.1 || next.2 == 1 && next.1 == last.1 % 12 + 1, "{next:?}");
            last = next;
        }
    }

    #[test]
    fn counts_a_week_and_compares_it_with_the_one_before() {
        let history = heard(&[
            (3, 16 * DAY, false, 60_000),
            (3, 8 * DAY, false, 120_000),
            (4, 6 * DAY, false, 180_000),
            (3, DAY, false, 60_000),
            (3, 3 * 3600, false, 60_000),
            (6, 2 * 3600, true, 5_000),
        ]);
        let week = Listening::new(&history, Period::Week, NOW, |at| at);
        assert_eq!(week.totals, Totals { ms: 305_000, songs: 3, skipped: 1, artists: 2 });
        assert_eq!(week.before.unwrap().ms, 120_000);
        assert_eq!(week.new_artists, Some(2), "one of them was skipped");
        assert_eq!(week.streak, (2, 2));
        assert_eq!(week.columns.iter().map(|column| column.ms / 1000).collect::<Vec<_>>(), [180, 0, 0, 0, 0, 60, 65]);
        assert_eq!(week.columns[6].name, "Wednesday, 23 December");
        assert_eq!((&*week.columns[0].tick, &*week.columns[6].tick), ("Thu", "Wed"));
        assert_eq!(week.songs[0], (track(3).uri, 2));
        assert_eq!(week.favourite_time(), Some(("Thursday", 12)));
        assert_eq!((week.hours[2][9], week.hours[2][10]), (60_000, 5_000));
        assert_eq!(week.times_of_day().map(|(_, share)| share), [21, 79, 0, 0]);
        assert_eq!(Listening::new(&History::default(), Period::All, NOW, |at| at), Listening::default());
    }

    #[test]
    fn follows_the_clock_on_the_wall() {
        // Eleven at night there is one o'clock on the next day here.
        let history = heard(&[(1, 13 * 3600, false, 0)]);
        let there = Listening::new(&history, Period::Week, NOW, |at| at);
        let here = Listening::new(&history, Period::Week, NOW, |at| at + 2 * 3600);
        assert_eq!((there.columns[5].songs, here.columns[6].songs), (1, 1));
        assert!(here.is_estimated && here.totals.ms == 200_000);
        assert_eq!((there.favourite_time(), here.favourite_time()), (Some(("Tuesday", 23)), Some(("Wednesday", 1))));
    }

    #[test]
    fn longer_times_get_wider_columns() {
        let since = |days: i64| Listening::new(&heard(&[(1, days * DAY, false, 1000)]), Period::All, NOW, |at| at);
        assert_eq!((since(9).columns.len(), since(9).days), (10, 10));
        let weeks = since(100);
        assert!((14..=16).contains(&weeks.columns.len()) && weeks.columns[0].songs == 1);
        let months = since(700);
        assert_eq!((months.columns.len(), &*months.columns.last().unwrap().name), (24, "December 2026"));
        let ticks: Vec<_> = months.columns.iter().map(|column| &*column.tick).filter(|tick| !tick.is_empty()).collect();
        assert_eq!(ticks, ["Jan", "Apr", "Jul", "Oct", "Jan", "Apr", "Jul", "Oct"]);
        // A clock that was wrong once.
        let mut odd = heard(&[(1, 3 * DAY, false, 1000), (1, -40 * DAY, false, 1000)]);
        odd.add(&track(2), 86_400, false, 1000);
        let odd = Listening::new(&odd, Period::All, NOW, |at| at);
        assert_eq!((odd.columns.len(), odd.totals.songs), (4, 1));
    }

    #[test]
    fn counts_a_full_history_quickly() {
        let mut history = History::default();
        (0..30_000).rev().for_each(|i| history.add(&track(i % 400), NOW - i as i64 * 2100, false, 1000));
        let start = std::time::Instant::now();
        let all = Listening::new(&history, Period::All, NOW, rustle_win::clock_at);
        assert!(all.totals.songs == 30_000 && start.elapsed().as_secs() < 5);
    }

    #[test]
    fn shares_always_add_up() {
        // Each of these would be rounded up alone, which makes 101.
        assert_eq!(percent([185, 235, 490, 90]), [19, 23, 49, 9]);
        assert_eq!(percent([1, 1, 1]), [34, 33, 33]);
        assert_eq!((percent([0, 0]), percent([0, 7])), ([0, 0], [0, 100]));
    }

    #[test]
    fn counts_days_in_a_row() {
        let streak = |days: &[i64]| streak(&days.iter().copied().collect(), 100);
        assert_eq!(streak(&[]), (0, 0));
        assert_eq!(streak(&[90, 91, 92, 99, 100]), (2, 3));
        assert_eq!(streak(&[98, 99]), (2, 2), "today is not over yet");
        assert_eq!(streak(&[97, 98]), (0, 2));
    }

    #[test]
    fn describes_the_library() {
        let mut liked: Vec<Track> = (0..60).map(track).collect();
        liked[7].length.0 = 900_000;
        liked[9].length.0 = 0;
        let added = liked.iter().enumerate().map(|(i, track)| (track.uri, NOW - i as i64 * 9 * DAY)).collect();
        let library = Collection::new(&liked, &added, NOW);
        assert_eq!((library.songs, library.artists, library.recent), (60, 16, 4));
        assert_eq!(library.decades.iter().map(|(_, songs)| songs).sum::<usize>(), 60);
        assert!(library.decades.windows(2).all(|pair| pair[1].0 == pair[0].0 + 10));
        assert!(library.most_liked.is_sorted_by(|a, b| a.songs >= b.songs) && library.most_liked.len() == BEST);
        assert_eq!((library.growth[0].1, library.growth.last().unwrap().1), (1, 60));
        assert!(library.growth.is_sorted());
        let months: Vec<_> = library.calendar.iter().map(|(_, name)| &**name).collect();
        assert_eq!(months[..3], ["Aug", "Sep", "Oct"], "from July 2025 on");
        assert_eq!(calendar(NOW - 3000 * DAY, NOW).iter().map(|(_, name)| &**name).next_back(), Some("2026"));
        assert_eq!(library.best_month.unwrap().1, 4);
        let names: Vec<_> = library.records.iter().map(|record| record.what).collect();
        assert_eq!(names, ["First liked", "Oldest", "Newest", "Longest", "Shortest"]);
        assert_eq!(library.records[0].track, liked[59]);
        assert_eq!((&*library.records[3].why, library.records[3].track.uri), ("15:00", liked[7].uri));
        assert_ne!(library.records[4].track.uri, liked[9].uri, "a length of zero is an unknown one");
        assert_eq!(Collection::new(&[], &HashMap::new(), NOW), Collection::default());
    }

    #[test]
    fn says_times_like_a_person() {
        let minutes = [0, 1, 59, 60, 125, 1440, 1500, 3000, 2880].map(|minutes| spoken(minutes * 60_000));
        assert_eq!(
            minutes,
            ["0 min", "1 min", "59 min", "1 h", "2 h 5 min", "1 day", "1 day 1 h", "2 days 2 h", "2 days"]
        );
    }
}
