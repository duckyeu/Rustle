//! Invented music and a silent player, for trying Rustle without an account and for tests.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use rustle_core::engine::{Capabilities, Command, Engine, Event, EventSink, Role};
use rustle_core::{
    AlbumKind, AlbumRef, Artist, ArtistRef, Folder, Image, Kind, Length, Playlist, ReleaseDate, Track, Uri,
};
use rustle_spotify::{
    Change, Cover, DjSet, Favourites, Group, Head, Listed, LyricLine, Lyrics, Member, News, Outcome, Pick, Profile,
    Reach, Side, Someone, Source, Span, Talk, Together, Translation, Who,
};
use rustle_win::speech::silence;

const ARTISTS: [&str; 16] = [
    "Quillon Vey",
    "The Lantern Yard",
    "Mira Oskarl",
    "Tin Harbour",
    "Orla & the Fens",
    "Sable Kites",
    "Juno Ferrant",
    "North Pantry",
    "Velvet Ledger",
    "Ives Mallory",
    "Copper Saints",
    "Hollow Atlas",
    "Dela Quist",
    "Paper Weather",
    "Low Meridian",
    "Ambrose Lune",
];
const FIRST: [&str; 12] = [
    "Paper", "Slow", "Copper", "Midnight", "Borrowed", "Quiet", "Glass", "Northern", "Second", "Velvet", "Tin", "Last",
];
const SECOND: [&str; 11] =
    ["Lanterns", "Trains", "Weather", "Orchard", "Signals", "Harbour", "Rooms", "Static", "Summer", "Letters", "Tides"];
const PLAYLISTS: [&str; 12] = [
    "Rain on tin",
    "Kitchen dancing",
    "Long way home",
    "Sunday, slowly",
    "Deep focus, no words",
    "Loud in the car",
    "Songs for the balcony",
    "Old friends",
    "Night shift",
    "Warm static",
    "First coffee",
    "Autumn walks",
];
/// Those that are on the listener's profile, and those that nobody else can open.
const ON_PROFILE: [usize; 5] = [1, 4, 6, 7, 11];
const PRIVATE: [usize; 2] = [2, 8];
const PEOPLE: [&str; 14] = [
    "Juno Marsh",
    "Teo Lindgren",
    "Mira",
    "Ambrose Vale",
    "kettle.and.co",
    "Nadia P.",
    "Old Harbour Radio",
    "Sunniva",
    "Finn & Ida",
    "Paolo",
    "the quiet one",
    "Rosalind Achterberg-Montgomery the Younger",
    "Ziya",
    "Bo",
];
/// The person with more followers than anybody wants to look through, and the one who keeps
/// everything private.
const RADIO: usize = 6;
const QUIET: usize = 10;

fn uri(kind: Kind, number: usize) -> Uri {
    Uri::new(kind, &format!("1Demo{number:017}")).expect("22 letters and digits")
}

fn picture(number: usize) -> Arc<[Image]> {
    [Image { url: format!("demo:{number}").into(), width: 300 }].into()
}

pub fn track(number: usize) -> Track {
    let by = |number: usize| ArtistRef { uri: Some(uri(Kind::Artist, number)), name: ARTISTS[number].into() };
    let mut artists = vec![by(number * 7 % ARTISTS.len())];
    if number % 5 == 1 {
        artists.push(by((number * 7 + 3) % ARTISTS.len()));
    }
    let artists: Arc<[ArtistRef]> = artists.into();
    let album = number / 4;
    Track {
        uri: uri(Kind::Track, number),
        name: format!("{} {}", FIRST[number % FIRST.len()], SECOND[number % SECOND.len()]).into(),
        artists: artists.clone(),
        album: Arc::new(AlbumRef {
            uri: Some(uri(Kind::Album, album)),
            name: format!("{} {}", SECOND[album % SECOND.len()], FIRST[(album * 5 + 1) % FIRST.len()]).into(),
            kind: AlbumKind::Album,
            artists,
            released: Some(ReleaseDate {
                year: 1978 + (album * 7 % 48) as u16,
                month: (album % 12) as u8 + 1,
                day: (album % 28) as u8 + 1,
            }),
            images: picture(album),
        }),
        length: Length(150_000 + (number as u32 * 7919) % 160_000),
        disc: 1,
        number: (number % 4) as u16 + 1,
        explicit: number % 9 == 4,
        playable: true,
    }
}

fn playlists() -> Vec<Playlist> {
    let evenings: Arc<[Folder]> = [Folder { id: "e".into(), name: "Evenings".into() }].into();
    let playlist = |(number, name): (usize, &&str)| Playlist {
        uri: uri(Kind::Playlist, number),
        name: (*name).into(),
        description: "Invented for the demo".into(),
        owner_id: "demo".into(),
        owner_name: "Demo".into(),
        images: picture(100 + number),
        total: 40,
        public: ON_PROFILE.contains(&number),
        collaborative: false,
        folders: if (6..9).contains(&number) { evenings.clone() } else { Arc::default() },
        owned: number != 3,
        editable: number != 3,
        snapshot: "".into(),
    };
    PLAYLISTS.iter().enumerate().map(playlist).collect()
}

pub fn saved() -> News {
    News::Saved(Ok((60..71).map(|album| track(album * 4).album).collect()))
}

pub fn library() -> News {
    News::Playlists(playlists())
}

/// Six years of liked songs, more and more of them.
pub fn added() -> News {
    let ago = |i: i64| i * i * 10_800 + i * 40_000 + i % 7 * 90_000;
    News::Added((0..132).map(|i| (track(i).uri, crate::app::now() - ago(i as i64))).collect())
}

pub fn favourites(span: Span) -> Favourites {
    let start = match span {
        Span::Weeks => 3,
        Span::Months => 40,
        Span::Years => 77,
    };
    Favourites {
        songs: (0..30).map(|i| track(start + i * 4 % 90)).collect(),
        artists: (0..16).map(|i| artist((start + i * 5) % ARTISTS.len())).collect(),
    }
}

/// Spotify's DJ needs a moment for every answer.
pub const MOMENT: Duration = Duration::from_millis(500);

/// What an invented DJ plays. He has two sets, and begins again after them.
pub fn dj(after: Option<&str>) -> DjSet {
    let is_second = after == Some("second");
    let songs: Vec<Track> = (0..5).map(|i| track(if is_second { 31 } else { 12 } + i * 3)).collect();
    let (first, last) = (&songs[0], &songs[4]);
    let [intro, jump] = if is_second {
        [
            format!(
                "Alright, let's turn it up a little. The next few are for dancing around the kitchen, and nobody \
                 has to see it. {} go first, with {}.",
                first.artist_line(),
                first.name
            ),
            format!("Not your mood? I hear you. Let's try something with more life in it. {}.", first.name),
        ]
    } else {
        [
            format!(
                "Hey, good to have you back. I went through what you've had on repeat, and I found a few songs that \
                 belong right next to it. Here's {}, with {}.",
                first.artist_line(),
                first.name
            ),
            format!("No problem, let's go somewhere else. This is {}.", first.artist_line()),
        ]
    };
    let outro = Talk::invented(&format!("That was {}. Stay with me.", last.name));
    let mut picks: Vec<Pick> =
        songs.into_iter().map(|track| Pick { track, intro: None, jump: None, outro: None }).collect();
    (picks[0].intro, picks[0].jump) = (Some(Talk::invented(&intro)), Some(Talk::invented(&jump)));
    picks[4].outro = Some(outro);
    DjSet { picks, next: Some(if is_second { "first" } else { "second" }.into()) }
}

/// Takes as long as saying it, but nothing is heard.
pub fn voice(talk: &Talk) -> Arc<[u8]> {
    silence(Duration::from_millis(300 + 60 * talk.text.len() as u64))
}

fn artist(number: usize) -> Artist {
    Artist { uri: uri(Kind::Artist, number), name: ARTISTS[number].into(), images: picture(200 + number) }
}

/// Works at once. `has` tells whether a playlist holds a song already.
pub fn change(change: Change, has: impl Fn(Uri, Uri) -> bool) -> News {
    let outcome = match &change {
        Change::Create { name, .. } => Outcome::Created(uri(Kind::Playlist, 500 + name.len())),
        Change::Add { playlist, songs, twice: false } if songs.iter().all(|song| has(*playlist, *song)) => {
            Outcome::Already
        }
        Change::Picture { .. } => Outcome::Pictured("demo:9".into()),
        Change::Portrait(Some((address, _))) => Outcome::Pictured(address.clone()),
        _ => Outcome::Done,
    };
    News::Changed(change, Ok(outcome))
}

/// Whether nobody else can open a playlist of the listener.
pub fn private(playlist: Uri) -> News {
    News::Private(playlist, Ok(PRIVATE.contains(&number(playlist))))
}

/// What an earlier start has found out about that.
pub fn known_private() -> [News; 2] {
    PRIVATE.map(|number| private(uri(Kind::Playlist, number)))
}

fn someone(number: usize) -> Someone {
    let name = PEOPLE[number % PEOPLE.len()];
    Someone {
        who: Who::Person(format!("person{number}").into()),
        name: if number < PEOPLE.len() { name.into() } else { format!("{name} {}", number / PEOPLE.len() + 1).into() },
        images: if number % 4 == 1 { Arc::default() } else { picture(210 + number % 60) },
        followers: number as u64 * 37 % 90,
    }
}

fn star(number: usize) -> Someone {
    let Artist { uri, name, images } = artist(number % ARTISTS.len());
    Someone { who: Who::Artist(uri), name, images, followers: 402_518 / (number as u64 + 1) }
}

/// Whom the demo listener follows.
fn follows() -> Vec<Someone> {
    [2, 3, 7, 11, 14, 1, 8].into_iter().map(star).chain([someone(3)]).collect()
}

fn number_of(account: &str) -> Option<usize> {
    account.strip_prefix("person")?.parse().ok()
}

/// The two lists of the listener or of somebody else.
pub fn circle(whose: Option<Arc<str>>, side: Side) -> News {
    let number = whose.as_deref().map(number_of);
    if number == Some(None) {
        return News::Circle(whose, side, Err("Spotify does not know this person.".into()));
    }
    let number = number.flatten();
    let list = match (number, side) {
        (None, Side::Followers) => (0..12).map(someone).collect(),
        (None, Side::Following) => follows(),
        (Some(QUIET), _) => Vec::new(),
        // Spotify never sends more than the first thousand.
        (Some(RADIO), Side::Followers) => (0..1000).map(someone).collect(),
        (Some(number), Side::Followers) => (number + 1..number + 7).map(someone).collect(),
        (Some(number), Side::Following) => {
            (number..number + 5).map(star).chain((number + 2..number + 5).map(someone)).collect()
        }
    };
    News::Circle(whose, side, Ok(list))
}

/// The page of somebody else.
pub fn person(account: &str) -> News {
    let Some(number) = number_of(account) else {
        return News::Person(account.into(), Err("Spotify does not know this person.".into()));
    };
    let Someone { who, name, images, .. } = someone(number);
    let is_quiet = number == QUIET;
    let listed = |i: usize| Listed {
        uri: uri(Kind::Playlist, 40 + number * 3 + i),
        name: PLAYLISTS[(number * 3 + i) % PLAYLISTS.len()].into(),
        images: picture(140 + number * 3 + i),
        followers: i as u64 * 7,
    };
    let count = |some: u64| (!is_quiet).then_some(some);
    let profile = Profile {
        account: account.into(),
        name: name.to_string(),
        images,
        link: who.web_url(),
        followers: count(if number == RADIO { 44_043 } else { 6 }),
        following: count(8),
        total: count(4),
        playlists: if is_quiet { Vec::new() } else { (0..4).map(listed).collect() },
        recent: if is_quiet { Vec::new() } else { (number..number + 6).map(|i| artist(i % ARTISTS.len())).collect() },
        follows: None,
        is_followed: follows().iter().any(|one| one.who == who),
        is_fixed: false,
    };
    News::Person(account.into(), Ok(profile))
}

/// Invented words with a break in the middle, and what they mean in other languages. Every
/// fifth song is Spanish, and the one after it Japanese.
pub fn lyrics(song: Uri, language: Option<Arc<str>>) -> News {
    type Lines = &'static [&'static str];
    let (own, words, others): (&str, Lines, Vec<(&str, Lines)>) = match number(song) % 5 {
        3 => ("es", &SPANISH, vec![("en", &SPANISH_IN_ENGLISH), ("de", &SPANISH_IN_GERMAN)]),
        4 => ("ja", &JAPANESE, vec![("en", &JAPANESE_IN_ENGLISH)]),
        _ => ("en", &WORDS, vec![("de", &WORDS_IN_GERMAN)]),
    };
    let line = |(i, text): (usize, &&str)| LyricLine { at: i as u32 * 4200, text: (*text).into() };
    let translation = |(language, lines): (&str, &[&str])| Translation {
        language: language.into(),
        lines: lines.iter().map(|line| (*line).into()).collect(),
    };
    let lyrics = Lyrics {
        lines: words.iter().enumerate().map(line).collect(),
        synced: true,
        by: "the demo".into(),
        language: own.into(),
        translations: others.into_iter().filter(|_| language.is_some()).map(translation).collect(),
        trouble: None,
    };
    News::Lyrics(song, language, Ok(Some(lyrics)))
}

const WORDS: [&str; 19] = [
    "",
    "I left the kettle singing to the wall",
    "And took the long way over Harbour Street",
    "The radio was dreaming in the hall",
    "Of paper boats and pavement in the heat",
    "Oh, carry me slowly",
    "Carry me slowly home",
    "",
    "There's copper in the gutter when it rains",
    "A pocketful of buttons and a key, and nobody remembers what for",
    "We counted all the windows of the trains",
    "And every seventh window looked like me",
    "Oh, carry me slowly",
    "Carry me slowly home",
    "",
    "If the morning asks, I'm sleeping",
    "If the evening asks, I'm gone",
    "Leave a little lantern on",
    "Унеси меня домой, где ещё горит окно",
];
const WORDS_IN_GERMAN: [&str; 19] = [
    "",
    "Ich ließ den Kessel singen für die Wand",
    "Und nahm den langen Weg am Hafen lang",
    "Das Radio im Flur hat leis geträumt",
    "Von Booten aus Papier und heißem Teer",
    "Oh, trag mich langsam",
    "Trag mich langsam nach Haus",
    "",
    "Im Rinnstein liegt Kupfer, wenn es regnet",
    "Eine Tasche voller Knöpfe und ein Schlüssel, und niemand weiß noch, wofür",
    "Wir zählten alle Fenster aller Züge",
    "Und jedes siebte Fenster sah aus wie ich",
    "Oh, trag mich langsam",
    "Trag mich langsam nach Haus",
    "",
    "Fragt der Morgen, sag, ich schlafe",
    "Fragt der Abend, bin ich fort",
    "Lass eine kleine Laterne an",
    "Trag mich nach Haus, wo noch ein Fenster brennt",
];
const SPANISH: [&str; 12] = [
    "",
    "Dejé la luna encendida en la cocina",
    "Y el gato aprendió a cantar",
    "La calle huele a naranjas y a gasolina",
    "Y yo no sé regresar",
    "Vuela, papel, vuela",
    "Que el viento sabe leer",
    "",
    "Tu nombre escrito en un billete de tren",
    "Se borra cuando va a llover",
    "Vuela, papel, vuela",
    "Que mañana es ayer",
];
const SPANISH_IN_ENGLISH: [&str; 12] = [
    "",
    "I left the moon on in the kitchen",
    "And the cat learned how to sing",
    "The street smells of oranges and gasoline",
    "And I don't know the way back",
    "Fly, paper, fly",
    "The wind knows how to read",
    "",
    "Your name, written on a train ticket",
    "Fades whenever it is about to rain",
    "Fly, paper, fly",
    "Tomorrow is yesterday",
];
const SPANISH_IN_GERMAN: [&str; 12] = [
    "",
    "Ich ließ den Mond in der Küche an",
    "Und die Katze lernte singen",
    "Die Straße riecht nach Orangen und Benzin",
    "Und ich finde nicht zurück",
    "Flieg, Papier, flieg",
    "Der Wind kann lesen",
    "",
    "Dein Name auf einem Fahrschein",
    "Verblasst, wenn der Regen kommt",
    "Flieg, Papier, flieg",
    "Denn morgen ist gestern",
];
const JAPANESE: [&str; 8] = [
    "",
    "紙の舟が川をくだる",
    "よるの まどに あかりが ひとつ",
    "ゆっくり かえろう",
    "",
    "あめの においが する",
    "傘はまだ駅にある",
    "ゆっくり かえろう",
];
const JAPANESE_IN_ENGLISH: [&str; 8] = [
    "",
    "A paper boat drifts down the river",
    "One light in the window of the night",
    "Let's go home slowly",
    "",
    "It smells of rain",
    "The umbrella is still at the station",
    "Let's go home slowly",
];

/// How long a new picture of the listener is on its way.
pub const UPLOAD: Duration = Duration::from_millis(900);

pub fn profile() -> News {
    let listed = |(i, number): (usize, usize)| Listed {
        uri: uri(Kind::Playlist, number),
        name: PLAYLISTS[number].into(),
        images: picture(100 + number),
        followers: [3, 1, 0, 1204, 0][i],
    };
    News::Profile(Ok(Profile {
        account: "inventedforthedemo".into(),
        name: "Demo listener".into(),
        images: picture(3),
        link: "https://open.spotify.com/user/inventedforthedemo".into(),
        followers: Some(12),
        following: Some(8),
        total: Some(5),
        playlists: ON_PROFILE.into_iter().enumerate().map(listed).collect(),
        recent: [6, 9, 2, 13, 0, 5].map(artist).into(),
        follows: Some(follows()),
        is_followed: false,
        is_fixed: false,
    }))
}

/// Friends who come to the listener's own group one after the other.
const FRIENDS: [&str; 4] = ["Juno", "Teo", "Mira", "Ambrose"];

fn member(number: usize, host: bool) -> Member {
    let images = if number == 1 { Arc::default() } else { picture(210 + number) };
    let name = FRIENDS[number];
    Member { id: name.into(), name: name.into(), images, host, you: false }
}

/// Answers like Spotify, at once. With every look, one more friend is there.
pub fn together(ask: &Together, group: Option<&Group>) -> Result<Option<Group>, Arc<str>> {
    let you = |host| Member { id: "you".into(), name: "Demo listener".into(), images: picture(3), host, you: true };
    let new = |host, members| Group {
        id: "demo".into(),
        host,
        link: Some("https://open.spotify.com/socialsession/0InventedForTheDemo00".into()),
        members,
        most: 32,
    };
    let mut group = group.cloned();
    match ask {
        Together::Start => group = Some(new(true, vec![you(true)])),
        Together::Join(link) if !rustle_spotify::is_invite(link) => return Err("That is not an invitation.".into()),
        Together::Join(_) => group = Some(new(false, vec![member(0, true), you(false), member(1, false)])),
        Together::Leave | Together::Add(_) => group = None,
        Together::Remove(id) => {
            group.iter_mut().for_each(|group| group.members.retain(|member| member.id != *id));
        }
        Together::Look => {
            if let Some(group) = group.as_mut().filter(|group| group.host && group.members.len() < 4) {
                group.members.push(member(group.members.len() - 1, false));
            }
        }
    }
    Ok(group)
}

pub fn named(songs: &[Uri]) -> Vec<Track> {
    songs.iter().map(|song| track(number(*song))).collect()
}

fn number(uri: Uri) -> usize {
    uri.id()[5..].parse().unwrap_or(0)
}

pub fn discoveries() -> [News; 2] {
    let albums = (40..54).map(|album| track(album * 4).album).collect();
    [News::Releases(albums), News::Similar((2..16).map(artist).collect())]
}

/// Answers like the real library, at once.
pub fn open(source: &Source) -> Vec<News> {
    let (title, subtitle, images, songs): (String, String, _, Vec<Track>) = match source {
        Source::Liked => ("Liked songs".into(), String::new(), Arc::default(), (0..132).map(track).collect()),
        Source::Search(words) => {
            let wanted = words.to_lowercase();
            let fits =
                |track: &Track| format!("{} {}", track.name, track.artist_line()).to_lowercase().contains(&wanted);
            (words.clone(), String::new(), Arc::default(), (0..132).map(track).filter(fits).collect())
        }
        Source::Radio(song) => {
            let number = number(*song);
            let first = track(number);
            let songs = (0..30).map(|i| track(number + 300 + i * 13)).collect();
            (format!("{} Radio", first.name), "Goes well together".into(), first.album.images.clone(), songs)
        }
        Source::Songs(artist) => {
            let number = number(*artist);
            let songs = (0..500).map(track).filter(|track| track.artists[0].uri == Some(*artist)).collect();
            (ARTISTS[number].into(), "Every song on their albums and singles".into(), picture(200 + number), songs)
        }
        Source::Mix(_) => return Vec::new(),
        Source::Item(uri) => {
            let number = number(*uri);
            match uri.kind() {
                Kind::Playlist => (
                    PLAYLISTS[number % PLAYLISTS.len()].into(),
                    "Invented for the demo".into(),
                    picture(100 + number),
                    (0..40).map(|i| track(number * 11 + i)).collect(),
                ),
                Kind::Artist => (
                    ARTISTS[number % ARTISTS.len()].into(),
                    "Popular songs".into(),
                    picture(200 + number),
                    (0..200).map(track).filter(|track| track.artists[0].uri == Some(*uri)).take(10).collect(),
                ),
                _ => {
                    let songs: Vec<Track> = (number * 4..number * 4 + 4).map(track).collect();
                    (songs[0].album.name.to_string(), songs[0].artist_line(), picture(number), songs)
                }
            }
        }
    };
    let mut news = vec![News::Head(source.clone(), Head { title, subtitle, images, total: songs.len() })];
    if matches!(source, Source::Item(uri) if uri.kind() == Kind::Artist) {
        news.push(News::Albums(source.clone(), songs.iter().map(|track| track.album.clone()).collect()));
        news.push(News::Artists(source.clone(), (3..9).map(artist).collect()));
        let reach = Reach { monthly: Some(1_284_093), followers: Some(402_518), rank: Some(312) };
        news.push(News::Reach(source.clone(), reach));
    }
    let plays = |track: &Track| (track.uri, 900 + number(track.uri) as u64 * 7_368_787 % 48_000_000);
    news.push(News::Plays(songs.iter().map(plays).collect()));
    news.push(News::Songs(source.clone(), songs));
    news.push(News::Complete(source.clone()));
    news
}

/// Soft shapes in warm and cool colors, different for each address.
pub fn cover(url: &str) -> Cover {
    const SIDE: u32 = 160;
    const COLORS: [[f32; 3]; 7] = [
        [214.0, 116.0, 78.0],
        [74.0, 104.0, 122.0],
        [146.0, 84.0, 98.0],
        [222.0, 172.0, 112.0],
        [84.0, 88.0, 132.0],
        [108.0, 124.0, 96.0],
        [58.0, 48.0, 60.0],
    ];
    let number: usize = url.trim_start_matches("demo:").parse().unwrap_or(0);
    let pick = |step: usize| COLORS[(number * 3 + step) % COLORS.len()];
    let (ground, shape, light) = (pick(0), pick(1 + number % 3), pick(5));
    let (cx, cy) = (0.25 + 0.5 * ((number * 37 % 10) as f32 / 10.0), 0.3 + 0.4 * ((number * 53 % 10) as f32 / 10.0));
    let mut rgba = Vec::with_capacity((SIDE * SIDE * 4) as usize);
    for y in 0..SIDE {
        for x in 0..SIDE {
            let (u, v) = (x as f32 / SIDE as f32, y as f32 / SIDE as f32);
            let disc = ((0.27 - (u - cx).hypot(v - cy)) * 90.0).clamp(0.0, 1.0);
            let wave = ((v - 0.68 - 0.08 * (u * 7.0 + number as f32).sin()) * 90.0).clamp(0.0, 1.0);
            for i in 0..3 {
                let base = ground[i] * (1.0 - 0.35 * v);
                let base = base + (light[i] - base) * disc;
                rgba.push((base + (shape[i] - base) * wave) as u8);
            }
            rgba.push(255);
        }
    }
    Cover { width: SIDE, height: SIDE, rgba: rgba.into() }
}

/// Behaves like a player, without a sound.
pub struct SilentEngine(Sender<Command>);

impl Engine for SilentEngine {
    fn send(&self, command: Command) {
        let _ = self.0.send(command);
    }
}

struct Silent {
    now: Option<(Uri, Duration)>,
    next: Option<Uri>,
    hold: bool,
    playing: bool,
    position: Duration,
    since: Instant,
    role: Role,
    /// The songs that wait for everybody in a group.
    waiting: VecDeque<Uri>,
}

fn length(uri: Uri) -> Duration {
    track(number(uri)).length.duration()
}

impl Silent {
    fn position(&self) -> Duration {
        self.position + if self.playing { self.since.elapsed() } else { Duration::ZERO }
    }

    fn set(&mut self, position: Duration, playing: bool) -> Event {
        (self.position, self.playing, self.since) = (position, playing, Instant::now());
        Event::Position { position, playing }
    }

    fn start(&mut self, uri: Uri, position: Duration, playing: bool, tell: &EventSink) {
        self.now = Some((uri, length(uri)));
        tell(Event::Started(uri));
        tell(self.set(position, playing));
        if let Some(place) = self.waiting.iter().position(|waiting| *waiting == uri) {
            self.waiting.drain(..=place);
        }
        self.refill(tell);
    }

    /// There is always something that waits: the next song of the host.
    fn refill(&mut self, tell: &EventSink) {
        match self.role {
            Role::Alone => return,
            Role::Host if self.waiting.is_empty() && self.now.is_some() => self.waiting.extend(self.next.take()),
            Role::Host => {}
            Role::Guest => {
                let last = self.waiting.back().copied().or(self.now.map(|(uri, _)| uri)).map_or(0, number);
                let missing = 4_usize.saturating_sub(self.waiting.len());
                self.waiting.extend((1..=missing).map(|i| track(last + i * 5).uri));
            }
        }
        tell(Event::Coming(self.waiting.iter().copied().collect()));
    }

    fn share(&mut self, role: Role, tell: &EventSink) {
        self.role = role;
        self.waiting.clear();
        if role == Role::Guest {
            // The friends are in the middle of a song.
            self.start(track(151).uri, Duration::from_secs(48), true, tell);
        }
        self.refill(tell);
    }

    fn obey(&mut self, command: Command, tell: &EventSink) {
        match command {
            Command::Load { item, position, playing, next } => {
                (self.next, self.hold) = (next, false);
                self.start(item, position, playing, tell);
            }
            Command::SetNext(next) => {
                self.next = next.filter(|next| !self.waiting.contains(next));
                self.refill(tell);
            }
            Command::Activate | Command::Name { .. } => {}
            Command::Share(role) => self.share(role, tell),
            Command::Enqueue(uri) => {
                self.waiting.push_back(uri);
                self.refill(tell);
            }
            Command::Skip { forward: true } => {
                if let Some(next) = self.waiting.front().copied().or(self.next.take()) {
                    self.start(next, Duration::ZERO, true, tell);
                }
            }
            Command::Skip { forward: false } => tell(self.set(Duration::ZERO, self.playing)),
            Command::HoldAfterCurrent(hold) => self.hold = hold,
            Command::Play => tell(self.set(self.position(), self.now.is_some())),
            Command::Pause | Command::Stop => tell(self.set(self.position(), false)),
            Command::Tune(_) => {}
            Command::Seek(position) => tell(self.set(position, self.playing)),
            Command::SetVolume(volume) => tell(Event::Volume(volume)),
        }
    }

    fn finish(&mut self, uri: Uri, tell: &EventSink) {
        match self.waiting.front().copied().or(self.next.take()).filter(|_| !self.hold) {
            Some(next) => self.start(next, Duration::ZERO, true, tell),
            None => {
                self.set(Duration::ZERO, false);
                tell(Event::Finished(uri));
            }
        }
    }
}

pub fn engine(tell: EventSink) -> SilentEngine {
    let (sender, inbox) = mpsc::channel();
    std::thread::spawn(move || {
        tell(Event::Ready(Capabilities { volume: true, seek: true, breaks: true, local: true }));
        tell(Event::Volume(0.7));
        let mut silent = Silent {
            now: None,
            next: None,
            hold: false,
            playing: false,
            position: Duration::ZERO,
            since: Instant::now(),
            role: Role::Alone,
            waiting: VecDeque::new(),
        };
        loop {
            let left = match silent.now.filter(|_| silent.playing) {
                Some((uri, length)) if silent.position() >= length => {
                    silent.finish(uri, &tell);
                    continue;
                }
                Some((_, length)) => length - silent.position(),
                None => Duration::from_secs(3600),
            };
            match inbox.recv_timeout(left) {
                Ok(command) => silent.obey(command, &tell),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    });
    SilentEngine(sender)
}

/// Eleven weeks of music, oldest first: mostly evenings, and more of it at weekends. Each
/// song with the moment it was over, whether it was skipped, and for how many milliseconds
/// it was heard. `today` is when the day began, and its weekday from Sunday on.
pub fn history(now: i64, today: (i64, usize)) -> Vec<(Track, i64, bool, u32)> {
    const DAY: i64 = 86_400;
    /// How likely each hour is, on working days and at weekends.
    const HOURS: [[u32; 24]; 2] = [
        [1, 0, 0, 0, 0, 0, 1, 4, 3, 1, 1, 1, 2, 2, 1, 1, 3, 6, 8, 9, 10, 8, 5, 2],
        [4, 2, 1, 0, 0, 0, 0, 0, 1, 3, 6, 7, 5, 4, 5, 6, 6, 5, 6, 8, 10, 11, 9, 7],
    ];
    let mut last = 7_u32;
    let mut pick = |below: u32| {
        last = last.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (last >> 16) % below
    };
    let mut all = Vec::new();
    for ago in 0..77 {
        let weekday = (today.1 as i64 - ago).rem_euclid(7);
        let is_free = weekday == 0 || weekday == 6;
        // Some older days had none at all.
        let songs = if ago > 9 && pick(6) == 0 { 0 } else { 4 + pick(if is_free { 17 } else { 9 }) };
        for _ in 0..songs {
            let hours = HOURS[usize::from(is_free)];
            let mut left = pick(hours.iter().sum());
            let hour = hours.iter().position(|part| {
                let is_it = left < *part;
                left = left.saturating_sub(*part);
                is_it
            });
            let at = today.0 - ago * DAY + hour.unwrap_or(0) as i64 * 3600 + i64::from(pick(3600));
            // Some songs come back again and again.
            let track = track(40 + (pick(90) * pick(90) / 90) as usize);
            let skipped = pick(9) == 0;
            let ms = if skipped { 6_000 + pick(40_000) } else { track.length.0 / 100 * (76 + pick(25)) };
            all.push((track, at, skipped, ms));
        }
    }
    all.retain(|(_, at, ..)| *at < now - 900);
    all.sort_by_key(|(_, at, ..)| *at);
    all
}
