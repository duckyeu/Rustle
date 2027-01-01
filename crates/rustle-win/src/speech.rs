//! Lets the DJ talk: from a recording, or with the voice that is built into Windows, for
//! which nothing leaves the computer.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use windows::Foundation::TypedEventHandler;
use windows::Media::Audio::{AudioGraph, AudioGraphSettings, MediaSourceAudioInputNode};
use windows::Media::Core::MediaSource;
use windows::Media::Render::AudioRenderCategory;
use windows::Media::SpeechSynthesis::SpeechSynthesizer;
use windows::Storage::Streams::{
    DataReader, DataWriter, IRandomAccessStream, InMemoryRandomAccessStream,
};
use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize};
use windows::core::{HSTRING, Interface, Result};

/// Longer than any line. A player that never reports its end must not stop the music.
const LONGEST: Duration = Duration::from_secs(90);
/// How often the volume is looked at, and how far the voice has come.
const STEP: Duration = Duration::from_millis(40);
/// The end of a line is still on its way to the speakers when it is reported.
const TAIL: Duration = Duration::from_millis(80);

/// Something to say.
pub enum Line {
    Text(String),
    /// An MP3 file, with its average and its highest level in decibels.
    Recording {
        file: Arc<[u8]>,
        loudness: f32,
        peak: f32,
    },
}

/// Numbers are kept as the bits of a float.
struct Shared {
    stop: AtomicBool,
    held: AtomicBool,
    volume: AtomicU32,
    part: AtomicU32,
}

/// A line that is being spoken. Dropping it stops the voice.
pub struct Speech(Arc<Shared>);

impl Speech {
    /// From 0 to 1, by how much the sound itself gets smaller.
    pub fn set_volume(&self, volume: f32) {
        self.0.volume.store(volume.to_bits(), Ordering::Relaxed);
    }

    /// Stops in the middle of a word, or goes on from there.
    pub fn hold(&self, held: bool) {
        self.0.held.store(held, Ordering::Relaxed);
    }

    /// How much of the line has been said, from 0 to 1.
    pub fn part(&self) -> f32 {
        f32::from_bits(self.0.part.load(Ordering::Relaxed))
    }
}

impl Drop for Speech {
    fn drop(&mut self) {
        self.0.stop.store(true, Ordering::Relaxed);
    }
}

/// Calls `done` on a background thread when the line is over, even if it could not be
/// spoken, but not after the speech was dropped. `loudness` is how loud the voice should be
/// at full volume, in decibels.
pub fn speak(
    line: Line,
    loudness: f32,
    volume: f32,
    done: impl FnOnce() + Send + 'static,
) -> Speech {
    let shared = Arc::new(Shared {
        stop: AtomicBool::new(false),
        held: AtomicBool::new(false),
        volume: AtomicU32::new(volume.to_bits()),
        part: AtomicU32::new(0),
    });
    let speech = Speech(shared.clone());
    std::thread::spawn(move || {
        // SAFETY: balanced below, on the same thread, after everything from `say` is gone.
        let entered = unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok();
        let _ = say(line, loudness, &shared);
        if entered {
            // SAFETY: only after a successful RoInitialize.
            unsafe { RoUninitialize() };
        }
        if !shared.stop.load(Ordering::Relaxed) {
            done();
        }
    });
    speech
}

fn say(line: Line, wanted: f32, shared: &Shared) -> Result<()> {
    let (source, loudness, peak) = match line {
        Line::Text(text) => read_aloud(&text)?,
        Line::Recording {
            file,
            loudness,
            peak,
        } => (
            MediaSource::CreateFromStream(&stream(&file)?, &HSTRING::from("audio/mpeg"))?,
            loudness,
            peak,
        ),
    };
    let boost = boost(wanted, loudness, peak);
    let settings = AudioGraphSettings::Create(AudioRenderCategory::Media)?;
    let graph = AudioGraph::CreateAsync(&settings)?.join()?.Graph()?;
    let result = play(&graph, &source, boost, shared);
    graph.Close()?;
    result
}

fn play(graph: &AudioGraph, source: &MediaSource, boost: f32, shared: &Shared) -> Result<()> {
    let speakers = graph
        .CreateDeviceOutputNodeAsync()?
        .join()?
        .DeviceOutputNode()?;
    let voice = graph
        .CreateMediaSourceAudioInputNodeAsync(source)?
        .join()?
        .Node()?;
    voice.AddOutgoingConnection(&speakers)?;
    let (sender, over) = mpsc::channel();
    let failed = sender.clone();
    voice.MediaSourceCompleted(&TypedEventHandler::new(move |_, _| {
        let _ = sender.send(TAIL);
        Ok(())
    }))?;
    graph.UnrecoverableErrorOccurred(&TypedEventHandler::new(move |_, _| {
        let _ = failed.send(Duration::ZERO);
        Ok(())
    }))?;
    let follow = || {
        let volume = f32::from_bits(shared.volume.load(Ordering::Relaxed)).clamp(0.0, 1.0);
        voice.SetOutgoingGain(f64::from(volume * boost))
    };
    follow()?;
    graph.Start()?;
    let mut end = Instant::now() + LONGEST;
    while Instant::now() < end {
        if shared.stop.load(Ordering::Relaxed) {
            return fade(&voice);
        }
        if shared.held.load(Ordering::Relaxed) {
            fade(&voice)?;
            graph.Stop()?;
            while shared.held.load(Ordering::Relaxed) && !shared.stop.load(Ordering::Relaxed) {
                std::thread::sleep(STEP);
            }
            if shared.stop.load(Ordering::Relaxed) {
                return Ok(());
            }
            end = Instant::now() + LONGEST;
            follow()?;
            graph.Start()?;
            continue;
        }
        match over.recv_timeout(STEP) {
            Ok(tail) => {
                std::thread::sleep(tail);
                break;
            }
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => follow()?,
        }
        let (position, length) = (voice.Position()?.duration, voice.Duration()?.duration);
        if length > 0 {
            let part = (position as f32 / length as f32).clamp(0.0, 1.0);
            shared.part.store(part.to_bits(), Ordering::Relaxed);
        }
    }
    graph.Stop()
}

/// A voice that is cut off in the middle of a sound clicks.
fn fade(voice: &MediaSourceAudioInputNode) -> Result<()> {
    let gain = voice.OutgoingGain()?;
    for left in [0.6, 0.3, 0.1, 0.0] {
        voice.SetOutgoingGain(gain * left)?;
        std::thread::sleep(Duration::from_millis(12));
    }
    Ok(())
}

/// By how much a sound has to grow. It must not get so loud that it is distorted.
fn boost(wanted: f32, loudness: f32, peak: f32) -> f32 {
    10_f32.powf((wanted - loudness).min(-peak) / 20.0)
}

/// What Windows makes of a text, and how loud that is.
fn read_aloud(text: &str) -> Result<(MediaSource, f32, f32)> {
    let voice = SpeechSynthesizer::new()?
        .SynthesizeTextToStreamAsync(&HSTRING::from(text))?
        .join()?;
    let size = voice.Size()? as u32;
    let reader = DataReader::CreateDataReader(&voice)?;
    reader.LoadAsync(size)?.join()?;
    let mut file = vec![0; reader.UnconsumedBufferLength()? as usize];
    reader.ReadBytes(&mut file)?;
    let (loudness, peak) = levels(&file).unwrap_or((-20.0, 0.0));
    let source = MediaSource::CreateFromStream(&stream(&file)?, &voice.ContentType()?)?;
    Ok((source, loudness, peak))
}

fn stream(file: &[u8]) -> Result<IRandomAccessStream> {
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream)?;
    writer.WriteBytes(file)?;
    writer.StoreAsync()?.join()?;
    writer.DetachStream()?;
    stream.Seek(0)?;
    stream.cast()
}

/// How loud a WAV file with 16 bits is on average, without the pauses, and at most.
fn levels(file: &[u8]) -> Option<(f32, f32)> {
    let mut chunks = file.get(12..)?;
    let samples = loop {
        let (name, size) = (chunks.get(..4)?, chunks.get(4..8)?);
        let size = u32::from_le_bytes(size.try_into().ok()?) as usize;
        let rest = &chunks[8..];
        if name == b"data" {
            break &rest[..size.min(rest.len())];
        }
        chunks = rest.get(size + (size & 1)..)?;
    };
    let samples = samples
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| f32::from(i16::from_le_bytes([pair[0], pair[1]])) / 32_768.0);
    let samples: Vec<f32> = samples.collect();
    let peak = samples
        .iter()
        .fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
    // About a tenth of a second.
    let powers = samples
        .chunks(2048)
        .map(|part| part.iter().map(|sample| sample * sample).sum::<f32>() / part.len() as f32);
    let loud: Vec<f32> = powers.filter(|power| *power > 1e-5).collect();
    let average = loud.iter().sum::<f32>() / loud.len() as f32;
    (!loud.is_empty()).then(|| (10.0 * average.log10(), 20.0 * peak.log10()))
}

/// An MP3 file in which nothing is heard, for the demo and for tests.
pub fn silence(length: Duration) -> Arc<[u8]> {
    /// 1152 samples of one channel at 44,100 per second, in 128 kbit/s.
    const FRAME: usize = 417;
    let frames = (length.as_secs_f32() * 44_100.0 / 1152.0).ceil() as usize;
    let mut file = vec![0; frames * FRAME];
    for frame in file.as_chunks_mut::<FRAME>().0 {
        frame[..4].copy_from_slice(&[0xFF, 0xFB, 0x90, 0xC0]);
    }
    file.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    // Tests make no noise, so the volume is 0 or there is nothing to hear.

    #[test]
    fn says_when_it_is_done_and_can_be_stopped() {
        let (sender, done) = mpsc::channel();
        let quiet = sender.clone();
        let speech = speak(Line::Text("Hello.".into()), -14.0, 0.0, move || {
            quiet.send("done").unwrap();
        });
        let stopped = Line::Text("This one is stopped right away.".into());
        drop(speak(stopped, -14.0, 0.0, move || {
            let _ = sender.send("stopped");
        }));
        assert_eq!(done.recv_timeout(Duration::from_secs(20)), Ok("done"));
        assert!(speech.part() > 0.3, "{}", speech.part());
        assert!(done.recv_timeout(Duration::from_millis(300)).is_err());
    }

    #[test]
    fn waits_in_the_middle_of_a_line() {
        let (sender, done) = mpsc::channel();
        let line = Line::Recording {
            file: silence(Duration::from_millis(1200)),
            loudness: -16.0,
            peak: -3.0,
        };
        let speech = speak(line, -14.0, 1.0, move || sender.send(()).unwrap());
        let end = Instant::now() + Duration::from_secs(20);
        while speech.part() < 0.2 && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
        speech.hold(true);
        assert!(done.recv_timeout(Duration::from_millis(1800)).is_err());
        assert!((0.2..0.9).contains(&speech.part()), "{}", speech.part());
        speech.hold(false);
        assert!(done.recv_timeout(Duration::from_secs(10)).is_ok());
    }

    #[test]
    fn plays_a_recording_to_its_end() {
        let (sender, done) = mpsc::channel();
        let recording = |file: Arc<[u8]>, name: &'static str| {
            let sender = sender.clone();
            let line = Line::Recording {
                file,
                loudness: -16.0,
                peak: -3.0,
            };
            speak(line, -11.0, 1.0, move || sender.send(name).unwrap())
        };
        let began = Instant::now();
        let _speeches = [
            recording(silence(Duration::from_millis(1500)), "played"),
            recording((*b"This is not music.").into(), "broken"),
        ];
        assert_eq!(done.recv_timeout(Duration::from_secs(20)), Ok("broken"));
        assert_eq!(done.recv_timeout(Duration::from_secs(20)), Ok("played"));
        let took = began.elapsed().as_secs_f32();
        assert!((1.4..6.0).contains(&took), "{took}");
    }

    #[test]
    fn knows_how_loud_a_voice_is() {
        let file = |samples: &[i16]| {
            let data: Vec<u8> = samples
                .iter()
                .flat_map(|sample| sample.to_le_bytes())
                .collect();
            let size = (data.len() as u32).to_le_bytes();
            [
                &b"RIFF\0\0\0\0WAVEfmt \x02\0\0\0\x01\0data"[..],
                &size,
                &data,
            ]
            .concat()
        };
        let half = [16_384, -16_384].repeat(2048);
        let (loudness, peak) = levels(&file(&half)).unwrap();
        assert!((loudness + 6.02).abs() < 0.01 && (peak + 6.02).abs() < 0.01);
        let with_a_pause = [half, vec![0; 40_000]].concat();
        assert!((levels(&file(&with_a_pause)).unwrap().0 + 6.02).abs() < 0.3);
        assert!(levels(&file(&[0; 4096])).is_none() && levels(b"RIFF").is_none());
        // Louder by 3 decibels, because 5 would be too much for it.
        assert!((boost(-11.0, -16.0, -3.0) - 1.4125).abs() < 0.001);
        assert!((boost(-19.0, -16.0, -3.0) - 0.7079).abs() < 0.001);
    }
}
