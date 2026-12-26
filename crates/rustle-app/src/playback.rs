//! Gets Spotify's player ready in the background.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use rustle_core::engine::{Event, Problem};
use rustle_core::tuning::Tuning;
use rustle_engine::soloist::{Config, Home, SoloistEngine};

use crate::app::{Msg, Post};

/// The name in Spotify's list of devices. The pairing belongs to it.
const DEVICE: &str = "Rustle";

/// The sound settings and the volume, as far as the listener has chosen them.
pub type Sound = (Option<Tuning>, Option<f32>);

pub fn start(folder: PathBuf, sound: Sound, post: Post) {
    std::thread::spawn(move || run(&Home::new(folder), sound, &post, false));
}

/// Fetches a new build even if there is one.
pub fn update(folder: PathBuf, sound: Sound, post: Post) {
    std::thread::spawn(move || run(&Home::new(folder), sound, &post, true));
}

/// By which Spotify knows the player on this computer.
pub fn device(folder: PathBuf) -> Option<String> {
    Home::new(folder).device_id()
}

fn run(home: &Home, (tuning, volume): Sound, post: &Post, fresh: bool) {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs());
    let usable = home.installed().filter(|build| !fresh && build.expires() > now);
    let build = match usable {
        Some(build) => build,
        None => {
            post.send(Msg::Playback("Downloading Spotify's player ...".into()));
            match home.download() {
                Ok(build) => build,
                Err(error) => return post.send(Msg::Playback(error.to_string().into())),
            }
        }
    };
    if !home.has_key() {
        return post.send(Msg::Event(Event::Problem(Problem::NeedsSetup)));
    }
    let config = Config {
        program: build.program,
        data: home.data(),
        cache: home.cache(),
        device_name: DEVICE.into(),
        tuning,
        volume,
    };
    let (events, stages) = (post.clone(), post.clone());
    let engine = SoloistEngine::start(
        config,
        Arc::new(move |event| events.send(Msg::Event(event))),
        Arc::new(move |stage| stages.send(Msg::Stage(stage))),
    );
    post.send(Msg::Engine(Box::new(engine)));
}
