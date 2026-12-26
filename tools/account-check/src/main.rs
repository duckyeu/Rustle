//! Answers one question: does Spotify unlock songs for this account in an independent
//! player?
//!
//! A throw-away tool. It plays nothing, saves nothing and changes nothing, and it never
//! shows names, tokens or keys.

use std::io::{self, IsTerminal, Read, Write};
use std::net::TcpListener;
use std::process::{Command, ExitCode};
use std::sync::{Mutex, mpsc};
use std::time::Duration;

use librespot_audio::{AudioDecrypt, AudioFile};
use librespot_core::authentication::Credentials;
use librespot_core::{FileId, Session, SessionConfig, SpotifyId, SpotifyUri};
use librespot_metadata::audio::{AudioFileFormat, AudioItem};
use librespot_oauth::OAuthClientBuilder;
use librespot_protocol::context_track::ContextTrack;
use librespot_protocol::playlist4_external::SelectedListContent;
use protobuf::Message;
use tokio::time::{sleep, timeout};

const INTRO: &str = "
Rustle account check

This finds out whether Spotify unlocks songs for your account in Rustle's own player.

What happens:
  1. Your browser opens and you sign in at Spotify. Rustle never sees your password.
  2. Rustle asks Spotify to unlock up to three songs from your library.
  3. The result appears here. Nothing is played, saved or changed.

Good to know before you start:
  Independent players get no identity of their own from Spotify, so this sign-in uses
  the one of Spotify's desktop app. Spotify's terms do not allow independent players.
  Spotify may refuse songs, and it could also restrict your account.
";

const SONGS: usize = 3;
const PATIENCE: Duration = Duration::from_secs(30);
/// Spotify puts this many bytes of its own in front of the actual Ogg file.
const EXTRA_BYTES: usize = 0xa7;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Works,
    Partly,
    Refused,
    TooFast,
    Unreadable,
    NoSongs,
    NotSignedIn,
    NoConnection,
    NeedsPremium,
    Unexpected,
}

impl Outcome {
    const ALL: [Self; 10] = [
        Self::Works,
        Self::Partly,
        Self::Refused,
        Self::TooFast,
        Self::Unreadable,
        Self::NoSongs,
        Self::NotSignedIn,
        Self::NoConnection,
        Self::NeedsPremium,
        Self::Unexpected,
    ];

    /// How the worker tells its result to the window that started it.
    const fn exit_code(self) -> u8 {
        match self {
            // The connection library ends the whole program with 1 if there is no Premium.
            Self::NeedsPremium => 1,
            Self::Works => 20,
            Self::Partly => 21,
            Self::Refused => 22,
            Self::TooFast => 23,
            Self::Unreadable => 24,
            Self::NoSongs => 25,
            Self::NotSignedIn => 26,
            Self::NoConnection => 27,
            Self::Unexpected => 28,
        }
    }

    fn from_exit_code(code: Option<i32>) -> Self {
        let known = Self::ALL
            .into_iter()
            .find(|outcome| code == Some(outcome.exit_code().into()));
        known.unwrap_or(Self::Unexpected)
    }

    const fn explain(self) -> (&'static str, &'static str) {
        match self {
            Self::Works => (
                "WORKS",
                "Spotify unlocks songs for your account, so Rustle's own player can play them.",
            ),
            Self::Partly => (
                "PARTLY",
                "Spotify unlocked some of the songs, but not all of them.",
            ),
            Self::Refused => (
                "REFUSED",
                "Spotify does not unlock songs for your account in independent players.",
            ),
            Self::TooFast => (
                "TOO FAST",
                "Spotify wants fewer requests right now. Please try again in an hour.",
            ),
            Self::Unreadable => (
                "UNREADABLE",
                "Spotify unlocked the songs, but their data could not be read.",
            ),
            Self::NoSongs => (
                "NO SONGS",
                "There was no song to try. Like a song in Spotify and run this again.",
            ),
            Self::NotSignedIn => (
                "NOT SIGNED IN",
                "The sign-in in the browser was not completed.",
            ),
            Self::NoConnection => (
                "NO CONNECTION",
                "Spotify could not be reached or did not accept the sign-in.",
            ),
            Self::NeedsPremium => (
                "NEEDS PREMIUM",
                "This account has no Premium, which playing music requires.",
            ),
            Self::Unexpected => (
                "UNEXPECTED",
                "Something went wrong that this check did not expect.",
            ),
        }
    }
}

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let has = |name: &str| arguments.iter().any(|argument| argument == name);
    if has("--worker") {
        return worker(&arguments);
    }
    println!("{INTRO}");
    let keyboard = io::stdin().is_terminal();
    if !has("--yes") && !(keyboard && confirmed()) {
        println!("Nothing was done.");
        return ExitCode::SUCCESS;
    }
    let (word, meaning) = run_worker(&arguments).explain();
    println!("\nRESULT: {word}\n{meaning}");
    if keyboard {
        print!("\nPress Enter to close.");
        let _ = io::stdout().flush();
        let _ = io::stdin().read_line(&mut String::new());
    }
    ExitCode::SUCCESS
}

fn confirmed() -> bool {
    print!("Start? Type y and press Enter: ");
    let _ = io::stdout().flush();
    let mut answer = String::new();
    io::stdin().read_line(&mut answer).is_ok() && matches!(answer.trim(), "y" | "Y" | "yes")
}

/// The work happens in a second process, because the connection library ends its process
/// without a word if the account has no Premium.
fn run_worker(arguments: &[String]) -> Outcome {
    let status = std::env::current_exe().and_then(|program| {
        Command::new(program)
            .arg("--worker")
            .args(arguments)
            .status()
    });
    status.map_or(Outcome::Unexpected, |status| {
        Outcome::from_exit_code(status.code())
    })
}

fn worker(arguments: &[String]) -> ExitCode {
    let pretend = arguments
        .iter()
        .find_map(|argument| argument.strip_prefix("--pretend="));
    if let Some(code) = pretend.and_then(|code| code.parse::<u8>().ok()) {
        return ExitCode::from(code);
    }
    let _ = log::set_logger(&KEY_ERRORS).map(|()| log::set_max_level(log::LevelFilter::Error));
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build();
    let outcome = runtime.map_or(Outcome::Unexpected, |runtime| runtime.block_on(check()));
    ExitCode::from(outcome.exit_code())
}

async fn check() -> Outcome {
    println!("\nWaiting for you to sign in in the browser (up to 5 minutes) ...");
    let Some(token) = tokio::task::spawn_blocking(sign_in).await.ok().flatten() else {
        return Outcome::NotSignedIn;
    };
    println!("Signed in. Connecting to Spotify ...");
    let session = Session::new(SessionConfig::default(), None);
    match timeout(
        PATIENCE,
        session.connect(Credentials::with_access_token(token), false),
    )
    .await
    {
        Ok(Ok(())) => {}
        Ok(Err(error)) => {
            println!("The connection was not accepted ({:?}).", error.kind);
            return Outcome::NoConnection;
        }
        Err(_) => return Outcome::NoConnection,
    }
    // Spotify names the type of account shortly after connecting. Without Premium, the
    // library ends this process at that moment.
    for _ in 0..50 {
        if session.get_user_attribute("type").is_some() {
            println!("Premium account found.");
            break;
        }
        sleep(Duration::from_millis(200)).await;
    }

    let songs = some_songs(&session).await;
    let mut results = Vec::new();
    for (index, song) in songs.into_iter().enumerate() {
        if index > 0 {
            sleep(Duration::from_millis(1500)).await;
        }
        let result = try_song(&session, song).await;
        println!("Song {}: {}", index + 1, result.describe());
        results.push(result);
        // Asking on after two refusals would only add load without telling us more.
        if results
            .iter()
            .filter(|result| matches!(result, Try::Refused(_)))
            .count()
            == 2
        {
            break;
        }
    }
    session.shutdown();
    summary(&results)
}

/// Returns the access token, or nothing if the listener did not finish in time.
fn sign_in() -> Option<String> {
    let port = TcpListener::bind("127.0.0.1:0")
        .ok()?
        .local_addr()
        .ok()?
        .port();
    let (sender, receiver) = mpsc::channel();
    // The library waits for the browser without a time limit, so it gets its own thread,
    // which ends with this process.
    std::thread::spawn(move || {
        let address = format!("http://127.0.0.1:{port}/login");
        let client = OAuthClientBuilder::new(
            &SessionConfig::default().client_id,
            &address,
            vec!["streaming"],
        )
        .open_in_browser()
        .with_custom_message("You are signed in. Close this tab and go back to the Rustle window.")
        .build();
        let token = client
            .ok()
            .and_then(|client| client.get_access_token().ok());
        let _ = sender.send(token.map(|token| token.access_token));
    });
    receiver
        .recv_timeout(Duration::from_secs(300))
        .ok()
        .flatten()
}

/// A few songs from different places in the liked songs, or else from the playlists.
async fn some_songs(session: &Session) -> Vec<SpotifyUri> {
    let liked = songs_in(
        session,
        &format!("spotify:user:{}:collection", session.username()),
    )
    .await;
    if !liked.is_empty() {
        return spread(liked);
    }
    let Ok(Ok(bytes)) = timeout(PATIENCE, session.spclient().get_rootlist(0, None)).await else {
        return Vec::new();
    };
    let Ok(list) = SelectedListContent::parse_from_bytes(&bytes) else {
        return Vec::new();
    };
    let playlists = list
        .contents
        .items
        .iter()
        .filter(|item| item.uri().starts_with("spotify:playlist:"));
    for playlist in playlists.take(5) {
        let songs = songs_in(session, playlist.uri()).await;
        if !songs.is_empty() {
            return spread(songs);
        }
    }
    Vec::new()
}

async fn songs_in(session: &Session, list: &str) -> Vec<SpotifyUri> {
    match timeout(PATIENCE, session.spclient().get_context(list)).await {
        Ok(Ok(context)) => context
            .pages
            .iter()
            .flat_map(|page| &page.tracks)
            .filter_map(address)
            .collect(),
        _ => Vec::new(),
    }
}

fn address(track: &ContextTrack) -> Option<SpotifyUri> {
    let named = SpotifyUri::from_uri(track.uri()).ok();
    let numbered = || {
        SpotifyId::from_raw(track.gid())
            .ok()
            .map(|id| SpotifyUri::Track { id })
    };
    named
        .or_else(numbered)
        .filter(|uri| matches!(uri, SpotifyUri::Track { .. }))
}

fn spread<T: Clone>(all: Vec<T>) -> Vec<T> {
    if all.len() <= SONGS {
        return all;
    }
    (0..SONGS)
        .map(|n| all[n * (all.len() - 1) / (SONGS - 1)].clone())
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Try {
    Unlocked,
    /// Unlocked, but what came out is not a song.
    Unreadable,
    /// With the second number of Spotify's answer.
    Refused(u8),
    NoAnswer,
    /// Not offered to this listener, which says nothing about the account.
    NotOffered,
}

impl Try {
    fn describe(self) -> String {
        match self {
            Self::Unlocked => "unlocked and readable".into(),
            Self::Unreadable => "unlocked, but not readable".into(),
            Self::Refused(code) => format!("refused by Spotify (code {code})"),
            Self::NoAnswer => "no answer from Spotify".into(),
            Self::NotOffered => "not offered in your country, skipped".into(),
        }
    }
}

fn summary(results: &[Try]) -> Outcome {
    let count = |wanted: fn(&Try) -> bool| results.iter().filter(|result| wanted(result)).count();
    let unlocked = count(|result| *result == Try::Unlocked);
    let asked = count(|result| *result != Try::NotOffered);
    if asked == 0 {
        Outcome::NoSongs
    } else if unlocked == asked {
        Outcome::Works
    } else if unlocked > 0 {
        Outcome::Partly
    } else if count(|result| *result == Try::Unreadable) > 0 {
        Outcome::Unreadable
    } else if count(|result| matches!(result, Try::Refused(2))) > 0 {
        Outcome::TooFast
    } else if count(|result| matches!(result, Try::Refused(_))) > 0 {
        Outcome::Refused
    } else {
        Outcome::NoConnection
    }
}

async fn try_song(session: &Session, song: SpotifyUri) -> Try {
    let Some((id, file)) = find_file(session, song).await else {
        return Try::NotOffered;
    };
    KEY_ERRORS.take();
    let mut key = session.audio_key().request(id, file).await;
    if key.is_err() && KEY_ERRORS.peek().is_none() {
        // No refusal, just silence: worth one more try.
        sleep(Duration::from_secs(2)).await;
        key = session.audio_key().request(id, file).await;
    }
    let Ok(key) = key else {
        return KEY_ERRORS.take().map_or(Try::NoAnswer, Try::Refused);
    };
    let Ok(Ok(encrypted)) = timeout(PATIENCE, AudioFile::open(session, file, 40_000)).await else {
        return Try::NoAnswer;
    };
    let beginning = tokio::task::spawn_blocking(move || {
        let mut bytes = [0; EXTRA_BYTES + 4];
        AudioDecrypt::new(Some(key), encrypted)
            .read_exact(&mut bytes)
            .map(|()| bytes)
    });
    match timeout(PATIENCE, beginning).await {
        Ok(Ok(Ok(bytes))) if bytes.ends_with(b"OggS") => Try::Unlocked,
        Ok(Ok(Ok(_))) => Try::Unreadable,
        _ => Try::NoAnswer,
    }
}

/// The song itself, or another release of it if this one is not offered here.
async fn find_file(session: &Session, song: SpotifyUri) -> Option<(SpotifyId, FileId)> {
    let item = timeout(PATIENCE, AudioItem::get_file(session, song))
        .await
        .ok()?
        .ok()?;
    if let Some(found) = usable(&item) {
        return Some(found);
    }
    for other in item
        .alternatives
        .iter()
        .flat_map(|tracks| tracks.iter())
        .take(3)
    {
        let other = timeout(PATIENCE, AudioItem::get_file(session, other.clone())).await;
        if let Some(found) = other.ok().and_then(Result::ok).as_ref().and_then(usable) {
            return Some(found);
        }
    }
    None
}

fn usable(item: &AudioItem) -> Option<(SpotifyId, FileId)> {
    let SpotifyUri::Track { id } = &item.track_id else {
        return None;
    };
    item.availability.as_ref().ok()?;
    [
        AudioFileFormat::OGG_VORBIS_320,
        AudioFileFormat::OGG_VORBIS_160,
        AudioFileFormat::OGG_VORBIS_96,
    ]
    .iter()
    .find_map(|format| item.files.get(format))
    .map(|file| (*id, *file))
}

/// The library reports a refusal without its number, which it only writes to the log.
struct KeyErrors(Mutex<Option<u8>>);

static KEY_ERRORS: KeyErrors = KeyErrors(Mutex::new(None));

impl KeyErrors {
    fn take(&self) -> Option<u8> {
        self.0.lock().ok()?.take()
    }

    fn peek(&self) -> Option<u8> {
        *self.0.lock().ok()?
    }
}

impl log::Log for KeyErrors {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() == log::Level::Error
    }

    fn log(&self, record: &log::Record) {
        if let (Some(code), Ok(mut last)) = (key_error(&record.args().to_string()), self.0.lock()) {
            *last = Some(code);
        }
    }

    fn flush(&self) {}
}

/// Reads the second number of "error audio key 0 1".
fn key_error(message: &str) -> Option<u8> {
    let (_, code) = message.strip_prefix("error audio key ")?.split_once(' ')?;
    u8::from_str_radix(code, 16).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_outcome_survives_the_way_between_the_processes() {
        for outcome in Outcome::ALL {
            assert_eq!(
                Outcome::from_exit_code(Some(outcome.exit_code().into())),
                outcome
            );
        }
        // Killed, crashed, or an unknown number.
        for code in [None, Some(101), Some(0), Some(-1_073_741_819)] {
            assert_eq!(Outcome::from_exit_code(code), Outcome::Unexpected);
        }
    }

    #[test]
    fn reads_the_number_of_a_refusal() {
        assert_eq!(key_error("error audio key 0 1"), Some(1));
        assert_eq!(key_error("error audio key 0 2"), Some(2));
        assert_eq!(key_error("Audio key response timeout"), None);
        assert_eq!(key_error("error audio key"), None);
    }

    #[test]
    fn sums_up_what_happened() {
        use Try::*;
        assert_eq!(summary(&[Unlocked, Unlocked, Unlocked]), Outcome::Works);
        assert_eq!(summary(&[Unlocked, NotOffered]), Outcome::Works);
        assert_eq!(summary(&[Refused(1), Unlocked, NoAnswer]), Outcome::Partly);
        assert_eq!(summary(&[Refused(1), Refused(1)]), Outcome::Refused);
        assert_eq!(summary(&[Refused(2), Refused(1)]), Outcome::TooFast);
        assert_eq!(summary(&[Unreadable, Refused(1)]), Outcome::Unreadable);
        assert_eq!(summary(&[NoAnswer]), Outcome::NoConnection);
        assert_eq!(
            (summary(&[]), summary(&[NotOffered])),
            (Outcome::NoSongs, Outcome::NoSongs)
        );
    }

    #[test]
    fn picks_songs_from_the_whole_list() {
        assert_eq!(spread((0..101).collect()), [0, 50, 100]);
        assert_eq!(spread(vec![7, 8]), [7, 8]);
        assert!(spread(Vec::<u8>::new()).is_empty());
    }
}
