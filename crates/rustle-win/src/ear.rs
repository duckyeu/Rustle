//! Hears how loud another program plays, by its meter in the volume mixer of Windows.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, ISimpleAudioVolume,
    MMDeviceEnumerator, eMultimedia, eRender,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize,
};
use windows::core::{Interface, Result};

/// Each look costs a few microseconds, and a song is long.
const STEP: Duration = Duration::from_millis(150);
/// Programs begin and end to play at any time.
const SEARCH: Duration = Duration::from_secs(4);
/// Quieter than this is a pause.
const SILENCE: f32 = 1e-5;
/// About six seconds of music.
const ENOUGH: u32 = 40;

struct Shared {
    stop: AtomicBool,
    /// The power of all levels together, and how many they are.
    heard: Mutex<(f64, u32)>,
}

/// Listens until it is dropped.
pub struct Ear(Arc<Shared>);

impl Ear {
    /// Listens to a program, like `\player.exe`.
    pub fn new(program: &'static str) -> Self {
        let shared = Arc::new(Shared {
            stop: AtomicBool::new(false),
            heard: Mutex::new((0.0, 0)),
        });
        let ear = Self(shared.clone());
        std::thread::spawn(move || {
            // SAFETY: balanced below, on this thread, after everything from `listen` is gone.
            let entered = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
            listen(program, &shared);
            if entered {
                // SAFETY: only after a successful CoInitializeEx.
                unsafe { CoUninitialize() };
            }
        });
        ear
    }

    /// The average level since the last call of [`Self::forget`], from 0 to 1. `None` if there
    /// was too little to hear.
    pub fn level(&self) -> Option<f32> {
        let (power, count) = *self.0.heard.lock().unwrap_or_else(PoisonError::into_inner);
        (count >= ENOUGH).then(|| (power / f64::from(count)).sqrt() as f32)
    }

    pub fn forget(&self) {
        *self.0.heard.lock().unwrap_or_else(PoisonError::into_inner) = (0.0, 0);
    }
}

impl Drop for Ear {
    fn drop(&mut self) {
        self.0.stop.store(true, Ordering::Relaxed);
    }
}

fn listen(program: &str, shared: &Shared) {
    let (mut sounds, mut search_at) = (Vec::new(), Instant::now());
    while !shared.stop.load(Ordering::Relaxed) {
        if search_at <= Instant::now() {
            search_at = Instant::now() + SEARCH;
            sounds = find(program).unwrap_or_default();
        }
        let level = sounds.iter().filter_map(Sound::level).fold(0.0, f32::max);
        if level > SILENCE {
            let mut heard = shared.heard.lock().unwrap_or_else(PoisonError::into_inner);
            // Loud parts count more, as they do for our ears.
            *heard = (
                heard.0 + f64::from(level).powi(2),
                heard.1.saturating_add(1),
            );
        }
        std::thread::sleep(STEP);
    }
}

/// What a program plays.
struct Sound {
    meter: IAudioMeterInformation,
    mixer: ISimpleAudioVolume,
}

impl Sound {
    /// The meter does not know that the mixer makes the sound smaller afterwards.
    fn level(&self) -> Option<f32> {
        // SAFETY: both take no input and only return a value.
        unsafe { Some(self.meter.GetPeakValue().ok()? * self.mixer.GetMasterVolume().ok()?) }
    }
}

/// What a program plays on the speakers that Windows uses now.
fn find(program: &str) -> Result<Vec<Sound>> {
    let mut sounds = Vec::new();
    // SAFETY: every object comes from Windows and is alive. The text belongs to the caller,
    // who frees it after the last use.
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let speakers = devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
        let mixer: IAudioSessionManager2 = speakers.Activate(CLSCTX_ALL, None)?;
        let sessions = mixer.GetSessionEnumerator()?;
        for index in 0..sessions.GetCount()? {
            let session: IAudioSessionControl2 = sessions.GetSession(index)?.cast()?;
            // Contains the path of the program.
            let name = session.GetSessionIdentifier()?;
            let is_it = name
                .to_string()
                .is_ok_and(|name| name.to_lowercase().contains(program));
            CoTaskMemFree(Some(name.0.cast()));
            if is_it {
                sounds.push(Sound {
                    meter: session.cast()?,
                    mixer: session.cast()?,
                });
            }
        }
    }
    Ok(sounds)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::speech::{Line, speak};

    /// These tests are the program that plays. Nobody hears it: it is 80 decibels too quiet.
    #[test]
    fn hears_a_program() {
        let words = "One, two, three, four, five, six, seven, eight, nine, ten.";
        let _speech = speak(Line::Text(words.into()), -14.0, 0.0005, || {});
        let ear = Ear::new("rustle_win");
        let heard = || *ear.0.heard.lock().unwrap();
        let end = Instant::now() + Duration::from_secs(20);
        while heard().1 < 4 && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
        let (power, count) = heard();
        let level = (power / f64::from(count)).sqrt();
        assert!((1e-5..2e-3).contains(&level), "{level} from {count}");
        assert!(ear.level().is_none(), "that was too short to be sure");
        let stranger = Ear::new("nobody.exe");
        std::thread::sleep(STEP * 3);
        assert_eq!(stranger.0.heard.lock().unwrap().1, 0);
    }

    #[test]
    fn loud_parts_count_more() {
        let ear = Ear::new("nobody.exe");
        *ear.0.heard.lock().unwrap() = (0.25 * 60.0, 60);
        assert_eq!(ear.level(), Some(0.5));
        ear.forget();
        assert_eq!(ear.level(), None);
    }
}
