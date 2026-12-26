//! Speaks a line with the voice that is built into Windows. Nothing leaves the computer.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use windows::Foundation::TypedEventHandler;
use windows::Media::Core::MediaSource;
use windows::Media::Playback::MediaPlayer;
use windows::Media::SpeechSynthesis::SpeechSynthesizer;
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
use windows::core::{HSTRING, Result};

/// Longer than any line. A player that never reports its end must not stop the music.
const LONGEST: Duration = Duration::from_secs(30);

/// A line that is being spoken. Dropping it stops the voice.
pub struct Speech(Arc<AtomicBool>);

impl Drop for Speech {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Calls `done` on a background thread when the line is over, even if it could not be
/// spoken, but not after the speech was dropped. `volume` is from 0 to 1.
pub fn speak(line: String, volume: f64, done: impl FnOnce() + Send + 'static) -> Speech {
    let stop = Arc::new(AtomicBool::new(false));
    let stopped = stop.clone();
    std::thread::spawn(move || {
        // SAFETY: balanced below, on the same thread, after everything from `say` is gone.
        let entered = unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok();
        let _ = say(&line, volume, &stopped);
        if entered {
            // SAFETY: only after a successful RoInitialize.
            unsafe { RoUninitialize() };
        }
        if !stopped.load(Ordering::Relaxed) {
            done();
        }
    });
    Speech(stop)
}

fn say(line: &str, volume: f64, stop: &AtomicBool) -> Result<()> {
    let stream = SpeechSynthesizer::new()?
        .SynthesizeTextToStreamAsync(&HSTRING::from(line))?
        .join()?;
    let player = MediaPlayer::new()?;
    // Otherwise the voice would show up in the volume flyout in place of the song.
    player.CommandManager()?.SetIsEnabled(false)?;
    player.SetVolume(volume.clamp(0.0, 1.0))?;
    let (sender, over) = mpsc::channel();
    let failed = sender.clone();
    player.MediaEnded(&TypedEventHandler::new(move |_, _| {
        let _ = sender.send(());
        Ok(())
    }))?;
    player.MediaFailed(&TypedEventHandler::new(move |_, _| {
        let _ = failed.send(());
        Ok(())
    }))?;
    player.SetSource(&MediaSource::CreateFromStream(
        &stream,
        &stream.ContentType()?,
    )?)?;
    player.Play()?;
    let end = Instant::now() + LONGEST;
    while !stop.load(Ordering::Relaxed)
        && Instant::now() < end
        && over.recv_timeout(Duration::from_millis(40)) == Err(RecvTimeoutError::Timeout)
    {}
    player.Close()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_when_it_is_done_and_can_be_stopped() {
        let (sender, done) = mpsc::channel();
        let quiet = sender.clone();
        // Volume 0: tests make no noise.
        let _speech = speak("Hello.".into(), 0.0, move || quiet.send("done").unwrap());
        let stopped = speak("This one is stopped right away.".into(), 0.0, move || {
            let _ = sender.send("stopped");
        });
        drop(stopped);
        assert_eq!(done.recv_timeout(Duration::from_secs(20)), Ok("done"));
        assert!(done.recv_timeout(Duration::from_millis(300)).is_err());
    }
}
