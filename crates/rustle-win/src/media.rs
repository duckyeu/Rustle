//! The Windows media controls: volume flyout, lock screen, media keys and headsets.

use std::time::Duration;

use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Media::{
    MediaPlaybackStatus, MediaPlaybackType, PlaybackPositionChangeRequestedEventArgs,
    SystemMediaTransportControls, SystemMediaTransportControlsButton as Button,
    SystemMediaTransportControlsButtonPressedEventArgs,
    SystemMediaTransportControlsTimelineProperties,
};
use windows::Storage::Streams::{
    DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference,
};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;
use windows::core::{HSTRING, Ref, Result, factory};

use crate::{EventSink, SystemEvent};

#[derive(Debug, Clone, Copy, Default)]
pub struct NowPlaying<'a> {
    pub title: &'a str,
    pub artist: &'a str,
    pub album: &'a str,
    /// An encoded picture, such as the bytes of a JPEG or PNG file.
    pub cover: Option<&'a [u8]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackState {
    Stopped,
    Paused,
    Playing,
}

pub struct MediaControls {
    controls: SystemMediaTransportControls,
    button_token: i64,
    seek_token: i64,
}

impl MediaControls {
    /// `window` is the raw `HWND` of a window that belongs to this process.
    pub fn attach(window: isize, sink: EventSink) -> Result<Self> {
        let interop =
            factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?;
        // SAFETY: an invalid window handle makes this fail and nothing worse.
        let controls: SystemMediaTransportControls =
            unsafe { interop.GetForWindow(HWND(window as _)) }?;
        controls.SetIsEnabled(true)?;
        controls.SetIsPlayEnabled(true)?;
        controls.SetIsPauseEnabled(true)?;
        controls.SetIsStopEnabled(true)?;
        controls.SetIsNextEnabled(true)?;
        controls.SetIsPreviousEnabled(true)?;

        let on_button = sink.clone();
        let button_token = controls.ButtonPressed(&TypedEventHandler::new(
            move |_, args: Ref<SystemMediaTransportControlsButtonPressedEventArgs>| {
                let event = match args.ok()?.Button()? {
                    Button::Play => SystemEvent::Play,
                    Button::Pause => SystemEvent::Pause,
                    Button::Stop => SystemEvent::Stop,
                    Button::Next => SystemEvent::Next,
                    Button::Previous => SystemEvent::Previous,
                    _ => return Ok(()),
                };
                on_button(event);
                Ok(())
            },
        ))?;
        let seek_token = controls.PlaybackPositionChangeRequested(&TypedEventHandler::new(
            move |_, args: Ref<PlaybackPositionChangeRequestedEventArgs>| {
                if let Ok(position) = Duration::try_from(args.ok()?.RequestedPlaybackPosition()?) {
                    sink(SystemEvent::SeekTo(position));
                }
                Ok(())
            },
        ))?;
        Ok(Self {
            controls,
            button_token,
            seek_token,
        })
    }

    pub fn set_track(&self, track: &NowPlaying<'_>) -> Result<()> {
        let display = self.controls.DisplayUpdater()?;
        display.ClearAll()?;
        display.SetType(MediaPlaybackType::Music)?;
        let music = display.MusicProperties()?;
        music.SetTitle(&HSTRING::from(track.title))?;
        music.SetArtist(&HSTRING::from(track.artist))?;
        music.SetAlbumTitle(&HSTRING::from(track.album))?;
        if let Some(cover) = track.cover {
            display.SetThumbnail(&picture(cover)?)?;
        }
        display.Update()
    }

    pub fn set_state(&self, state: PlaybackState) -> Result<()> {
        self.controls.SetPlaybackStatus(match state {
            PlaybackState::Stopped => MediaPlaybackStatus::Stopped,
            PlaybackState::Paused => MediaPlaybackStatus::Paused,
            PlaybackState::Playing => MediaPlaybackStatus::Playing,
        })
    }

    /// Windows moves the seek bar on by itself while playing, so this is only needed
    /// after a change and every few seconds to correct drift.
    pub fn set_position(&self, position: Duration, length: Duration) -> Result<()> {
        let end = span(length);
        let timeline = SystemMediaTransportControlsTimelineProperties::new()?;
        timeline.SetStartTime(TimeSpan::default())?;
        timeline.SetMinSeekTime(TimeSpan::default())?;
        timeline.SetEndTime(end)?;
        timeline.SetMaxSeekTime(end)?;
        timeline.SetPosition(span(position.min(length)))?;
        self.controls.UpdateTimelineProperties(&timeline)
    }
}

impl Drop for MediaControls {
    fn drop(&mut self) {
        let _ = self.controls.RemoveButtonPressed(self.button_token);
        let _ = self
            .controls
            .RemovePlaybackPositionChangeRequested(self.seek_token);
        let _ = self.controls.SetIsEnabled(false);
    }
}

fn span(duration: Duration) -> TimeSpan {
    TimeSpan::try_from(duration).unwrap_or_default()
}

fn picture(bytes: &[u8]) -> Result<RandomAccessStreamReference> {
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream)?;
    writer.WriteBytes(bytes)?;
    writer.StoreAsync()?.join()?;
    // Otherwise the writer would close the stream when it goes away.
    writer.DetachStream()?;
    stream.Seek(0)?;
    RandomAccessStreamReference::CreateFromStream(&stream)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::{Host, HostConfig};
    use std::sync::{Arc, mpsc};
    use std::time::Instant;
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as SessionManager,
    };

    const WAIT: Duration = Duration::from_secs(10);

    /// Finds our own session among everything that is playing on this computer.
    fn session_titled(title: &str) -> Option<Session> {
        let manager = SessionManager::RequestAsync().ok()?.join().ok()?;
        let ours = |session: &Session| {
            let properties = session.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
            Some(properties.Title().ok()? == title)
        };
        let deadline = Instant::now() + WAIT;
        while Instant::now() < deadline {
            let sessions = manager.GetSessions().ok()?;
            if let Some(found) = sessions.into_iter().find(|s| ours(s) == Some(true)) {
                return Some(found);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        None
    }

    #[test]
    fn windows_shows_the_track_and_sends_buttons_back() {
        let id = std::process::id();
        let config = HostConfig {
            instance: format!("RustleTest.media.{id}"),
            tray_icon: None,
            tooltip: String::new(),
        };
        let host = Host::start(config, Arc::new(|_| {})).unwrap();
        let (sender, events) = mpsc::channel();
        let sink: EventSink = Arc::new(move |event| drop(sender.send(event)));
        let media = MediaControls::attach(host.window(), sink).unwrap();

        let title = format!("Rustle test {id}");
        let track = NowPlaying {
            title: &title,
            artist: "Nobody",
            album: "Silence",
            cover: None,
        };
        media.set_track(&track).unwrap();
        media.set_state(PlaybackState::Playing).unwrap();
        media
            .set_position(Duration::from_secs(30), Duration::from_secs(200))
            .unwrap();

        let session = session_titled(&title).expect("Windows never listed the session");
        let properties = session
            .TryGetMediaPropertiesAsync()
            .unwrap()
            .join()
            .unwrap();
        assert_eq!(properties.Artist().unwrap(), "Nobody");
        assert_eq!(properties.AlbumTitle().unwrap(), "Silence");
        let end = session.GetTimelineProperties().unwrap().EndTime().unwrap();
        assert_eq!(Duration::try_from(end).unwrap(), Duration::from_secs(200));

        assert!(session.TryPauseAsync().unwrap().join().unwrap());
        assert_eq!(events.recv_timeout(WAIT).unwrap(), SystemEvent::Pause);
        assert!(session.TrySkipNextAsync().unwrap().join().unwrap());
        assert_eq!(events.recv_timeout(WAIT).unwrap(), SystemEvent::Next);
        let target = Duration::from_secs(90);
        let ticks = span(target).ticks();
        assert!(
            session
                .TryChangePlaybackPositionAsync(ticks)
                .unwrap()
                .join()
                .unwrap()
        );
        assert_eq!(
            events.recv_timeout(WAIT).unwrap(),
            SystemEvent::SeekTo(target)
        );
    }

    #[test]
    fn a_missing_window_is_an_error() {
        assert!(MediaControls::attach(0, Arc::new(|_| {})).is_err());
    }
}
