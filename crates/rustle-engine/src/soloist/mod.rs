//! Plays through Soloist, Spotify's official background player.
//!
//! Rustle never ships Soloist. It downloads it from Spotify for the listener, starts it
//! without a window, and controls it through a socket that only this computer can reach.

mod brain;
mod install;
mod process;
mod signature;
mod tuning;

use std::io::{BufRead, BufReader, Read};
use std::net::{Ipv4Addr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::ExitStatus;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rustle_core::engine::{Command, Engine, Event, EventSink, Problem};
use rustle_core::sound::Cancel;
use rustle_core::tuning::Tuning;
use serde_json::Value;
use tungstenite::protocol::Role;
use tungstenite::{Message, WebSocket};

use brain::{Brain, Input, Output};
pub use install::{Build, Home, InstallError, PROGRAM};

/// What the setup screen has to know.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Starting,
    /// The listener has to choose Rustle once in a Spotify app.
    WaitingForPairing,
    Ready,
    /// Spotify does not accept the saved key.
    KeyRejected,
    Stopped,
}

pub type StageSink = Arc<dyn Fn(Stage) + Send + Sync>;

pub struct Config {
    pub program: PathBuf,
    pub data: PathBuf,
    pub cache: PathBuf,
    /// The name in Spotify's list of devices.
    pub device_name: String,
    /// `None` leaves everything as it is in Soloist.
    pub tuning: Option<Tuning>,
    /// From 0 to 1. Without it, Soloist starts with a volume of its own.
    pub volume: Option<f32>,
}

/// Spotify's own exit code for a build that is older than 90 days.
const EXPIRED: i32 = 10;
const RESTART_AFTER: [Duration; 3] = [Duration::from_secs(2), Duration::from_secs(10), Duration::from_secs(30)];
/// After running this long, an earlier crash no longer counts.
const GOOD_RUN: Duration = Duration::from_secs(300);
/// After a start or its first song, Soloist may report and use a volume of its own. For
/// this long, the listener's volume is put back.
const SETTLE: Duration = Duration::from_secs(4);
const CACHE_MB: &str = "1024";

pub struct SoloistEngine {
    inbox: Sender<News>,
    worker: Option<thread::JoinHandle<()>>,
}

impl SoloistEngine {
    pub fn start(config: Config, events: EventSink, stages: StageSink) -> Self {
        let (inbox, news) = mpsc::channel();
        let sender = inbox.clone();
        let worker = thread::spawn(move || Worker::new(config, sender, events, stages).run(&news));
        Self { inbox, worker: Some(worker) }
    }
}

impl Engine for SoloistEngine {
    fn send(&self, command: Command) {
        // Fails only after the worker has ended, when nobody can act on it any more.
        let _ = self.inbox.send(News::Do(command));
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.gone.cancel();
    }
}

impl Drop for SoloistEngine {
    fn drop(&mut self) {
        let _ = self.inbox.send(News::Quit);
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

type Socket = WebSocket<TcpStream>;

enum News {
    Do(Command),
    Quit,
    /// Everything about a process carries its number, so that late news from an earlier
    /// one is not mistaken for news from the current one.
    From(u32, FromProcess),
}

enum FromProcess {
    Connected(Box<Socket>),
    Heard(Value),
    Disconnected,
    KeyRejected,
    Exited(Option<i32>),
}

struct Worker {
    config: Config,
    inbox: Sender<News>,
    events: EventSink,
    stages: StageSink,
    stage: Option<Stage>,
    brain: Brain,
    number: u32,
    process: Option<process::Running>,
    socket: Option<Box<Socket>>,
    /// Stops the listener of a process that is gone. Without it, that listener would
    /// connect to the next process as well.
    gone: Cancel,
    started: Instant,
    crashes: usize,
    restart_at: Option<Instant>,
    /// Ended on purpose, to start again with other settings.
    retuning: bool,
    /// Until when a changed volume is not the listener's doing. `None` while starting.
    settled_at: Option<Instant>,
    first_song: bool,
}

impl Worker {
    fn new(config: Config, inbox: Sender<News>, events: EventSink, stages: StageSink) -> Self {
        Self {
            config,
            inbox,
            events,
            stages,
            stage: None,
            brain: Brain::default(),
            number: 0,
            process: None,
            socket: None,
            gone: Cancel::default(),
            started: Instant::now(),
            crashes: 0,
            restart_at: None,
            retuning: false,
            settled_at: None,
            first_song: true,
        }
    }

    fn run(mut self, news: &Receiver<News>) {
        self.launch();
        loop {
            let next = match self.patience() {
                Some(patience) => news.recv_timeout(patience),
                None => news.recv().map_err(|_| RecvTimeoutError::Disconnected),
            };
            match next {
                Ok(News::Quit) | Err(RecvTimeoutError::Disconnected) => return,
                Ok(News::Do(command)) => self.obey(command),
                Ok(News::From(number, what)) if number == self.number => self.hear(what),
                Ok(News::From(..)) => {}
                Err(RecvTimeoutError::Timeout) => self.feed(Input::Tick),
            }
            if self.restart_at.is_some_and(|at| at <= Instant::now()) {
                self.launch();
            }
        }
    }

    /// How long nothing has to be done unless there is news. `None` while idle, so that
    /// an idle player costs no processor time.
    fn patience(&self) -> Option<Duration> {
        let restart = self.restart_at.map(|at| at.saturating_duration_since(Instant::now()));
        let brain = self.brain.deadline().map(|at| Duration::from_millis(at.saturating_sub(now())));
        restart.into_iter().chain(brain).min()
    }

    fn obey(&mut self, command: Command) {
        if let Command::Tune(tuning) = command {
            self.config.tuning = Some(tuning);
            // Soloist reads its settings only when it starts. The brain resumes the song.
            if let Some(process) = &self.process {
                self.retuning = true;
                process.end();
            }
            return;
        }
        if let Command::SetVolume(volume) = command {
            self.config.volume = Some(volume.clamp(0.0, 1.0));
        }
        let wants_sound = matches!(command, Command::Play | Command::Load { .. });
        self.feed(Input::Do(command));
        if wants_sound && self.process.is_none() && self.restart_at.is_none() {
            self.crashes = 0;
            self.launch();
        }
    }

    fn launch(&mut self) {
        self.restart_at = None;
        self.number += 1;
        self.started = Instant::now();
        self.gone = Cancel::default();
        (self.settled_at, self.first_song) = (None, true);
        self.show(Stage::Starting);
        if let Some(tuning) = &self.config.tuning {
            self.brain.set_overlap(tuning.overlap());
            // Music with the old settings is better than none.
            let _ = tuning::write(&self.config.data, tuning);
        }
        let port_file = self.config.data.join("ws.port");
        // A crash leaves the old one behind, which would lead to a dead port.
        let _ = std::fs::remove_file(&port_file);
        let started = process::Running::start(&self.config.program, &arguments(&self.config));
        let (running, mut child) = match started {
            Ok(started) => started,
            Err(_) => {
                self.show(Stage::Stopped);
                return (self.events)(Event::Problem(Problem::NeedsSetup));
            }
        };
        self.process = Some(running);
        for output in [child.stdout.take().map(boxed), child.stderr.take().map(boxed)].into_iter().flatten() {
            let report = self.reporter();
            thread::spawn(move || watch_output(output, &report));
        }
        let (report, gone) = (self.reporter(), self.gone.clone());
        thread::spawn(move || listen(&port_file, &gone, &report));
        let report = self.reporter();
        thread::spawn(move || report(FromProcess::Exited(child.wait().ok().as_ref().and_then(ExitStatus::code))));
    }

    fn reporter(&self) -> impl Fn(FromProcess) -> bool + Send + 'static {
        let (inbox, number) = (self.inbox.clone(), self.number);
        move |what| inbox.send(News::From(number, what)).is_ok()
    }

    fn hear(&mut self, what: FromProcess) {
        match what {
            FromProcess::Connected(socket) => self.socket = Some(socket),
            FromProcess::Heard(message) => {
                self.feed(Input::Heard(message));
                if let Some(logged_in) = self.brain.logged_in() {
                    if logged_in && self.settled_at.is_none() {
                        self.settled_at = Some(Instant::now() + SETTLE);
                        self.restore_volume();
                    }
                    self.show(if logged_in { Stage::Ready } else { Stage::WaitingForPairing });
                }
            }
            FromProcess::Disconnected => {
                self.socket = None;
                self.feed(Input::Lost { process: false });
            }
            FromProcess::KeyRejected => self.show(Stage::KeyRejected),
            FromProcess::Exited(code) => self.ended(code),
        }
    }

    fn ended(&mut self, code: Option<i32>) {
        self.gone.cancel();
        self.process = None;
        self.socket = None;
        self.feed(Input::Lost { process: true });
        if std::mem::take(&mut self.retuning) {
            return self.launch();
        }
        self.show(Stage::Stopped);
        if code == Some(EXPIRED) {
            return (self.events)(Event::Problem(Problem::NeedsUpdate));
        }
        if self.started.elapsed() >= GOOD_RUN {
            self.crashes = 0;
        }
        let pause = RESTART_AFTER.get(self.crashes);
        self.crashes += 1;
        self.restart_at = pause.map(|pause| Instant::now() + *pause);
        (self.events)(Event::Problem(Problem::Crashed { attempts: self.crashes as u32 }));
    }

    fn feed(&mut self, input: Input) {
        for output in self.brain.handle(input, now()) {
            match output {
                Output::Tell(Event::Volume(volume)) if self.is_foreign(volume) => self.restore_volume(),
                Output::Tell(event) => self.tell(event),
                Output::Send(message) => {
                    if let Some(socket) = &mut self.socket {
                        // A broken socket is reported by the thread that reads from it.
                        let _ = socket.send(Message::text(message.to_string()));
                    }
                }
            }
        }
    }

    fn tell(&mut self, event: Event) {
        match event {
            Event::Volume(volume) => self.config.volume = Some(volume),
            Event::Started(_) if std::mem::take(&mut self.first_song) => {
                self.settled_at = Some(Instant::now() + SETTLE);
                self.restore_volume();
            }
            _ => {}
        }
        (self.events)(event);
    }

    /// Whether Soloist chose this volume by itself.
    fn is_foreign(&self, volume: f32) -> bool {
        let settling = self.settled_at.is_none_or(|at| Instant::now() < at);
        settling && self.config.volume.is_some_and(|wanted| (wanted - volume).abs() > 0.015)
    }

    fn restore_volume(&mut self) {
        if let Some(volume) = self.config.volume {
            self.feed(Input::Do(Command::SetVolume(volume)));
        }
    }

    fn show(&mut self, stage: Stage) {
        // The rejection explains why nobody can pair, so it stays until that changes.
        let hidden = self.stage == Some(Stage::KeyRejected) && stage == Stage::WaitingForPairing;
        if self.stage != Some(stage) && !hidden {
            self.stage = Some(stage);
            (self.stages)(stage);
        }
    }
}

fn arguments(config: &Config) -> Vec<std::ffi::OsString> {
    let mut arguments: Vec<std::ffi::OsString> = Vec::new();
    arguments.extend(["--device-name".into(), config.device_name.clone().into()]);
    arguments.extend(["--data-dir".into(), config.data.clone().into()]);
    arguments.extend(["--cache-dir".into(), config.cache.clone().into()]);
    arguments.extend(["--cache-size", CACHE_MB, "--ws", "127.0.0.1:0", "--integrator-name", "rustle"].map(Into::into));
    if let Some(volume) = config.volume {
        arguments.extend(["--initial-volume".into(), format!("{:.0}", volume.clamp(0.0, 1.0) * 100.0).into()]);
    }
    arguments
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_millis() as u64)
}

fn boxed(output: impl Read + Send + 'static) -> Box<dyn Read + Send> {
    Box::new(output)
}

/// Keeps reading, because a full pipe would stop Soloist. Nothing is stored: the text can
/// contain names of songs and accounts.
fn watch_output(output: Box<dyn Read + Send>, report: &impl Fn(FromProcess) -> bool) {
    let mut lines = BufReader::new(output);
    let mut line = Vec::new();
    while matches!((&mut lines).take(64 * 1024).read_until(b'\n', &mut line), Ok(count) if count > 0) {
        if String::from_utf8_lossy(&line).contains("make sure the API key is valid") {
            report(FromProcess::KeyRejected);
        }
        line.clear();
    }
}

/// Connects and passes on what Soloist says. If only the connection breaks, it connects
/// again until the process is gone.
fn listen(port_file: &Path, gone: &Cancel, report: &impl Fn(FromProcess) -> bool) {
    while !gone.is_cancelled() {
        let Some(mut socket) = connect(port_file) else {
            thread::sleep(Duration::from_millis(100));
            continue;
        };
        // Reading blocks, so sending needs its own handle on the same connection.
        let Ok(copy) = socket.get_ref().try_clone() else { return };
        let writer = WebSocket::from_raw_socket(copy, Role::Client, None);
        if !report(FromProcess::Connected(Box::new(writer))) {
            return;
        }
        while let Ok(message) = socket.read() {
            let Message::Text(text) = message else { continue };
            if let Ok(message) = serde_json::from_str(&text)
                && !report(FromProcess::Heard(message))
            {
                return;
            }
        }
        if !report(FromProcess::Disconnected) {
            return;
        }
        thread::sleep(Duration::from_millis(250));
    }
}

fn connect(port_file: &Path) -> Option<Socket> {
    let port: u16 = std::fs::read_to_string(port_file).ok()?.trim().parse().ok()?;
    let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).ok()?;
    stream.set_nodelay(true).ok()?;
    tungstenite::client(format!("ws://127.0.0.1:{port}/"), stream).ok().map(|(socket, _)| socket)
}
