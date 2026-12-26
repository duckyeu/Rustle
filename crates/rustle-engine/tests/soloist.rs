//! The whole engine against a stand-in for Soloist in its own process.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use rustle_core::Uri;
use rustle_core::engine::{Command, Engine, Event, Problem};
use rustle_core::tuning::Tuning;
use rustle_engine::soloist::{Config, SoloistEngine, Stage};

#[derive(Debug, PartialEq)]
enum News {
    Event(Event),
    Stage(Stage),
}

struct Session {
    engine: Option<SoloistEngine>,
    news: Receiver<News>,
    data: PathBuf,
}

impl Session {
    fn start(behaviour: &str) -> Self {
        let data = std::env::temp_dir().join(format!("rustle-{behaviour}-{}", std::process::id()));
        std::fs::create_dir_all(&data).unwrap();
        let program = std::env::current_exe().unwrap().parent().unwrap().join("../examples/fake_soloist.exe");
        let (sender, news) = mpsc::channel();
        let stages = sender.clone();
        let config = Config {
            program,
            cache: data.clone(),
            data: data.clone(),
            device_name: behaviour.into(),
            tuning: None,
            volume: Some(0.7),
        };
        let engine = SoloistEngine::start(
            config,
            Arc::new(move |event| drop(sender.send(News::Event(event)))),
            Arc::new(move |stage| drop(stages.send(News::Stage(stage)))),
        );
        Self { engine: Some(engine), news, data }
    }

    fn wait_for(&self, wanted: News) {
        let end = Instant::now() + Duration::from_secs(10);
        let mut seen = Vec::new();
        while let Ok(news) = self.news.recv_timeout(end.saturating_duration_since(Instant::now())) {
            if news == wanted {
                return;
            }
            seen.push(news);
        }
        panic!("waited for {wanted:?}, got {seen:?}");
    }

    fn plays(&self) {
        let item: Uri = "spotify:track:0123456789abcdefABCDEF".parse().unwrap();
        let command = Command::Load { item, position: Duration::ZERO, playing: true, next: None };
        self.engine.as_ref().unwrap().send(command);
        self.wait_for(News::Event(Event::Started(item)));
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.engine.take();
        let _ = std::fs::remove_dir_all(&self.data);
    }
}

#[test]
fn starts_connects_and_plays_and_leaves_nothing_behind() {
    let mut session = Session::start("normal");
    session.wait_for(News::Stage(Stage::Ready));
    session.plays();
    let port = std::fs::read_to_string(session.data.join("ws.port")).unwrap();
    session.engine.take();
    std::thread::sleep(Duration::from_millis(300));
    assert!(std::net::TcpStream::connect(format!("127.0.0.1:{port}")).is_err(), "still running");
}

#[test]
fn restarts_after_a_crash() {
    let session = Session::start("crash-once");
    session.wait_for(News::Event(Event::Problem(Problem::Crashed { attempts: 1 })));
    session.wait_for(News::Stage(Stage::Ready));
    session.plays();
}

#[test]
fn connects_again_if_only_the_connection_breaks() {
    let session = Session::start("drop-once");
    session.wait_for(News::Stage(Stage::Ready));
    std::thread::sleep(Duration::from_millis(600));
    session.plays();
}

#[test]
fn new_settings_restart_the_player_and_the_song_goes_on() {
    let session = Session::start("normal-tuned");
    session.wait_for(News::Stage(Stage::Ready));
    session.plays();
    let tuning = Tuning { equalizer: true, bands: [4.0; 6], ..Tuning::default() };
    session.engine.as_ref().unwrap().send(Command::Tune(tuning));
    session.wait_for(News::Stage(Stage::Starting));
    let item: Uri = "spotify:track:0123456789abcdefABCDEF".parse().unwrap();
    session.wait_for(News::Event(Event::Started(item)));
    let settings = std::fs::read_to_string(session.data.join("settings/prefs")).unwrap();
    assert!(settings.contains("audio.equalizer_v2=true"));
}

#[test]
fn keeps_the_volume_of_the_listener() {
    let session = Session::start("loud");
    session.wait_for(News::Stage(Stage::Ready));
    let volume = || std::fs::read_to_string(session.data.join("volume")).unwrap_or_default();
    session.plays();
    session.engine.as_ref().unwrap().send(Command::SetVolume(0.25));
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(volume(), "25");
    std::fs::remove_file(session.data.join("volume")).unwrap();
    session.engine.as_ref().unwrap().send(Command::Tune(Tuning::default()));
    session.wait_for(News::Stage(Stage::Starting));
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(volume(), "25");
    let told_40 = |news: News| news == News::Event(Event::Volume(0.4));
    assert!(!session.news.try_iter().any(told_40), "the interface must not jump to Soloist's volume");
}

#[test]
fn an_expired_build_asks_for_an_update() {
    Session::start("expired").wait_for(News::Event(Event::Problem(Problem::NeedsUpdate)));
}

#[test]
fn says_that_the_key_is_wrong() {
    Session::start("bad-key").wait_for(News::Stage(Stage::KeyRejected));
}
