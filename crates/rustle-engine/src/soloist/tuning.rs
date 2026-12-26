//! Writes the listener's choices into the settings file that Soloist reads when it starts.

use std::path::Path;
use std::{fs, io};

use rustle_core::tuning::{Loudness, Quality, Tuning};

const GAINS: [&str; 6] = [
    "audio.equalizer.low_shelf_gain_v2",
    "audio.equalizer.low_peak_gain_v2",
    "audio.equalizer.low_mid_peak_gain_v2",
    "audio.equalizer.high_mid_peak_gain_v2",
    "audio.equalizer.high_peak_gain_v2",
    "audio.equalizer.high_shelf_gain_v2",
];

/// Call only while Soloist is not running, because it writes the same files.
pub fn write(data: &Path, tuning: &Tuning) -> io::Result<()> {
    let settings = data.join("settings");
    fs::create_dir_all(&settings)?;
    let accounts = fs::read_dir(settings.join("Users")).into_iter().flatten().flatten();
    let accounts = accounts.map(|account| account.path().join("prefs")).filter(|file| file.is_file());
    for file in std::iter::once(settings.join("prefs")).chain(accounts) {
        let old = match fs::read_to_string(&file) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            text => text.unwrap_or_default(),
        };
        // Written beside it first, so a crash never leaves half a file.
        let draft = file.with_extension("rustle");
        fs::write(&draft, merged(&old, tuning))?;
        fs::rename(&draft, &file)?;
    }
    Ok(())
}

/// The old text with our lines replaced. Everything else belongs to Soloist and stays.
fn merged(old: &str, tuning: &Tuning) -> String {
    let level = match tuning.quality {
        Quality::Auto => None,
        Quality::Normal => Some("2"),
        Quality::High => Some("3"),
        Quality::VeryHigh => Some("4"),
        Quality::Lossless => Some("5"),
    };
    let loudness = match tuning.loudness {
        Loudness::Quiet => "0",
        Loudness::Normal => "1",
        Loudness::Loud => "2",
    };
    let mut ours: Vec<(&str, Option<String>)> = vec![
        ("audio.play_bitrate_enumeration", level.map(Into::into)),
        ("audio.play_bitrate_non_metered_enumeration", level.map(Into::into)),
        ("audio.normalize_v2", Some(tuning.same_loudness.to_string())),
        ("audio.loudness.environment", Some(loudness.into())),
        ("audio.crossfade_v2", Some((tuning.overlap() > 0).to_string())),
        ("audio.crossfade.time_v2", (tuning.overlap() > 0).then(|| tuning.overlap().to_string())),
        ("audio.equalizer_v2", Some(tuning.equalizer.to_string())),
    ];
    ours.extend(GAINS.into_iter().zip(tuning.gains()).map(|(key, gain)| (key, Some(format!("{gain:.1}")))));
    let is_ours = |line: &&str| ours.iter().any(|(key, _)| line.split('=').next() == Some(*key));
    let kept = old.lines().filter(|line| !is_ours(line)).map(str::to_owned);
    let new = ours.iter().filter_map(|(key, value)| Some(format!("{key}={}", value.as_ref()?)));
    kept.chain(new).map(|line| line + "\n").collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_only_its_own_lines() {
        let old =
            "storage.size=5\naudio.play_bitrate_enumeration=2\naudio.equalizer_v2_other=1\naudio.normalize_v2=true\n";
        let tuning = Tuning {
            quality: Quality::Lossless,
            same_loudness: false,
            equalizer: true,
            bands: [3.0; 6],
            crossfade: 5,
            ..Tuning::default()
        };
        let text = merged(old, &tuning);
        for line in ["storage.size=5", "audio.equalizer_v2_other=1", "audio.play_bitrate_enumeration=5"] {
            assert!(text.lines().any(|found| found == line), "{line}");
        }
        assert!(text.contains("audio.normalize_v2=false\n") && text.contains("low_shelf_gain_v2=3.0\n"));
        assert!(text.contains("audio.crossfade_v2=true\naudio.crossfade.time_v2=5000\n"));
        assert!(text.contains("audio.loudness.environment=2\n"), "loud unless the listener wants less");
        assert_eq!(merged(&text, &tuning), text);
        assert!(!merged(&text, &Tuning::default()).contains("bitrate"));
    }

    #[test]
    fn nonsense_gains_do_no_harm() {
        let tuning = Tuning { bands: [f32::NAN, 90.0, -90.0, 0.0, 0.0, 0.0], ..Tuning::default() };
        assert_eq!(tuning.gains()[..3], [0.0, 12.0, -12.0]);
    }
}
