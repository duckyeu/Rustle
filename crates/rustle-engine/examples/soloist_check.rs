//! Sets up Soloist and tries everything Rustle needs from it, on the listener's own
//! computer. Never shows the key or names of songs.

use std::io::{Write, stdin, stdout};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant, SystemTime};

use rustle_core::engine::{Command, Engine, Event};
use rustle_core::{Kind, Uri};
use rustle_engine::soloist::{Config, Home, SoloistEngine, Stage};

const DEVICE: &str = "Rustle";

enum News {
    Event(Event),
    Stage(Stage),
}

fn main() {
    println!("\nRustle playback check\n");
    match check() {
        Ok(true) => println!("\nRESULT: WORKS"),
        Ok(false) => println!("\nRESULT: PARTLY (see the lines marked NO)"),
        Err(why) => println!("\nRESULT: STOPPED\n{why}"),
    }
    ask("\nPress Enter to close.");
}

fn ask(question: &str) -> String {
    print!("{question} ");
    let _ = stdout().flush();
    let mut answer = String::new();
    let _ = stdin().read_line(&mut answer);
    answer.trim().into()
}

fn check() -> Result<bool, String> {
    let local = std::env::var_os("LOCALAPPDATA").ok_or("Windows did not name a folder for app data.")?;
    let home = Home::new(std::path::Path::new(&local).join("Rustle").join("soloist"));
    let today = SystemTime::UNIX_EPOCH.elapsed().map_or(0, |time| time.as_secs());
    let build = match home.installed().filter(|build| build.expires() > today + 7 * 86_400) {
        Some(build) => build,
        None => {
            println!("Downloading Soloist, Spotify's own background player, from Spotify ...");
            home.download().map_err(|error| error.to_string())?
        }
    };
    println!("Soloist {} is ready and signed by Spotify.", build.version);

    let forced = std::env::args().any(|argument| argument.replace('_', "-") == "--new-key");
    let replace =
        || ask("A key is already saved. Press Enter to use it, or type n for a new one:").to_lowercase() == "n";
    if !home.has_key() || forced || replace() {
        println!("\nCreate or copy your key here: https://developer.spotify.com/dashboard/soloist");
        println!("Paste it ONCE below (right-click or Ctrl+V) and press Enter.");
        println!("Nothing appears while you paste. That is normal: Soloist hides the key.\n");
        if !home.ask_for_key(&build).map_err(|error| error.to_string())? {
            return Err("No key was saved.".into());
        }
        println!("A key was saved. Whether Spotify accepts it shows when you connect.");
    }

    let (sender, news) = mpsc::channel();
    let stages = sender.clone();
    let config = Config {
        program: build.program,
        data: home.data(),
        cache: home.cache(),
        device_name: DEVICE.into(),
        tuning: None,
        volume: None,
    };
    let engine = SoloistEngine::start(
        config,
        Arc::new(move |event| drop(sender.send(News::Event(event)))),
        Arc::new(move |stage| drop(stages.send(News::Stage(stage)))),
    );
    println!("\nStarting. If Windows asks about network access, allow it for private networks.");
    pair(&news)?;

    println!("\nNow choose two songs. In Spotify: right-click a song, Share, Copy link.");
    let (first, second) = (ask_song("First link: "), ask_song("Second link:"));
    println!("\nThe check takes about a minute and you will hear music.\n");
    Ok(tour(&engine, &news, first, second))
}

fn pair(news: &Receiver<News>) -> Result<(), String> {
    let end = Instant::now() + Duration::from_secs(600);
    while let Ok(what) = news.recv_timeout(end.saturating_duration_since(Instant::now())) {
        match what {
            News::Stage(Stage::Ready) => {
                println!("Connected to your account.");
                return Ok(());
            }
            News::Stage(Stage::WaitingForPairing) => {
                println!("\nOne step in the Spotify app on this computer:");
                println!("  1. Play any song.");
                println!("  2. Click the devices button at the bottom right and choose \"{DEVICE}\".");
                println!("Waiting (up to 10 minutes) ...");
            }
            News::Stage(Stage::KeyRejected) => {
                return Err("Spotify does not accept the key. Start this again and type n for a new one. Use the \
                            key from the Soloist page, not a Client ID or Client Secret."
                    .into());
            }
            News::Event(Event::Problem(problem)) => println!("Problem: {problem:?}"),
            _ => {}
        }
    }
    Err("Nobody chose Rustle in the Spotify app in time.".into())
}

fn ask_song(question: &str) -> Uri {
    loop {
        match ask(question).parse::<Uri>() {
            Ok(uri) if uri.kind() == Kind::Track => return uri,
            Ok(_) => println!("This is not a link to a song."),
            Err(error) => println!("{error}"),
        }
    }
}

/// Goes through everything the app will do and prints one line for each.
fn tour(engine: &SoloistEngine, news: &Receiver<News>, first: Uri, second: Uri) -> bool {
    let mut all = true;
    let mut step = |name: &str, result: Option<Duration>| {
        match result {
            Some(time) => println!("  yes  {name} ({} ms)", time.as_millis()),
            None => println!("  NO   {name}"),
        }
        all &= result.is_some();
    };
    let moves = |event: &Event| matches!(event, Event::Position { playing: true, .. });
    let near = |wanted: u64| move |event: &Event| matches!(event, Event::Position { position, .. } if position.as_secs().abs_diff(wanted) <= 2);
    let load = |item, next| Command::Load { item, position: Duration::ZERO, playing: true, next };

    engine.send(load(first, Some(second)));
    step("starts a song", wait(news, 20, |event| *event == Event::Started(first)));
    let length = song_length(news);
    std::thread::sleep(Duration::from_secs(5));

    engine.send(Command::Pause);
    step("pauses", wait(news, 5, |event| matches!(event, Event::Position { playing: false, .. })));
    engine.send(Command::Play);
    step("goes on", wait(news, 5, moves));
    engine.send(Command::Seek(Duration::from_secs(30)));
    step("jumps to 0:30", wait(news, 5, near(30)));
    std::thread::sleep(Duration::from_secs(3));

    println!("\n  Listen: the second song should follow without a gap.");
    let Some(length) = length else {
        step("knows how long the song is", None);
        return all;
    };
    engine.send(Command::Seek(length.saturating_sub(Duration::from_secs(12))));
    step("second song follows", wait(news, 25, |event| *event == Event::Started(second)));
    let length = song_length(news);
    std::thread::sleep(Duration::from_secs(4));

    println!("\n  Listen: the music should stop at the end and stay silent.");
    let Some(length) = length else {
        step("knows how long the song is", None);
        return all;
    };
    // The way it will be used: a next song is known, but the DJ speaks first.
    engine.send(Command::SetNext(Some(first)));
    engine.send(Command::HoldAfterCurrent(true));
    engine.send(Command::Seek(length.saturating_sub(Duration::from_secs(8))));
    step("stops for the DJ", wait(news, 15, |event| *event == Event::Finished(second)));
    let noise = wait(news, 5, |event| matches!(event, Event::Started(_) | Event::Position { playing: true, .. }));
    step("stays silent", noise.is_none().then_some(Duration::from_secs(5)));
    engine.send(Command::Play);
    step("goes on after the DJ", wait(news, 15, |event| *event == Event::Started(first)));
    std::thread::sleep(Duration::from_secs(3));
    engine.send(Command::Pause);
    step("pauses at the end", wait(news, 5, |event| matches!(event, Event::Position { playing: false, .. })));
    all
}

fn song_length(news: &Receiver<News>) -> Option<Duration> {
    let end = Instant::now() + Duration::from_secs(5);
    while let Ok(what) = news.recv_timeout(end.saturating_duration_since(Instant::now())) {
        if let News::Event(Event::Length(length)) = what {
            return Some(length);
        }
    }
    None
}

/// How long it took until a matching event arrived.
fn wait(news: &Receiver<News>, seconds: u64, matching: impl Fn(&Event) -> bool) -> Option<Duration> {
    let start = Instant::now();
    let end = start + Duration::from_secs(seconds);
    while let Ok(what) = news.recv_timeout(end.saturating_duration_since(Instant::now())) {
        match what {
            News::Event(event) if matching(&event) => return Some(start.elapsed()),
            News::Event(Event::Problem(problem)) => println!("       problem: {problem:?}"),
            News::Event(Event::Quality(quality)) => println!("       quality: {quality}"),
            _ => {}
        }
    }
    None
}
