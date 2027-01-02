//! Newer versions of Rustle, from its releases on GitHub.
//!
//! The new program is put in the place of the old one while that still runs, and the next
//! start uses it. Nothing about the listener is sent: GitHub sees a download like any other.

use std::fmt;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Deserialize;

use crate::app::{Msg, Post};

const LATEST: &str = "https://api.github.com/repos/duckyeu/Rustle/releases/latest";
/// Programs from anywhere else are not accepted, whatever the answer says.
const DOWNLOADS: &str = "https://github.com/duckyeu/Rustle/releases/download/";
const PROGRAM: &str = "Rustle.exe";
/// A new version is started with this and its number, and has to show that it works.
pub const CHECK: &str = "--check";
/// Long enough for a slow disk and a virus scanner that reads all of it first.
const CHECK_LIMIT: Duration = Duration::from_secs(60);
/// Several times what Rustle needs.
const MOST_BYTES: u64 = 200 * 1024 * 1024;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Not at once: the start belongs to the library and the music.
pub const FIRST_LOOK: Duration = Duration::from_secs(20);
/// GitHub allows 60 questions an hour, and a new version is not urgent.
pub const LOOK_AGAIN: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version([u32; 3]);

impl Version {
    /// The one that is running.
    pub fn own() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION")).unwrap_or(Self([0; 3]))
    }

    /// Reads `1.2.3`, also with a `v` before it, as releases are called.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.strip_prefix('v').unwrap_or(text).split('.');
        let mut number = || {
            let part = parts.next()?;
            part.bytes().all(|byte| byte.is_ascii_digit()).then(|| part.parse().ok())?
        };
        let version = [number()?, number()?, number()?];
        parts.next().is_none().then_some(Self(version))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0[0], self.0[1], self.0[2])
    }
}

/// How far looking for a new version has come.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Progress {
    #[default]
    Unknown,
    Looking,
    Loading(Version),
    /// It is in place, and the next start uses it.
    Ready(Version),
    Newest,
    Failed(Arc<str>),
}

/// What a release offers.
#[derive(Debug, PartialEq)]
struct Offer {
    version: Version,
    address: String,
    size: u64,
    /// SHA-256, which GitHub worked out when the file was uploaded.
    digest: String,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    browser_download_url: String,
    digest: Option<String>,
}

const NOT_REACHED: &str = "GitHub could not be reached. Rustle tries again later.";
const PUZZLED: &str = "The new version is not complete on GitHub yet. Rustle tries again later.";
const DAMAGED: &str = "The download was damaged, so it was removed. Rustle tries again later.";
const BROKEN: &str = "The new version does not start on this computer, so Rustle keeps this one.";
const NOT_SAVED: &str = "The new version could not be saved in the folder of Rustle.";

/// Looks for a version that is newer than `have` and puts it in place. Each step is reported.
pub fn look(program: PathBuf, have: Version, post: Post) {
    std::thread::spawn(move || {
        let tell = |progress| post.send(Msg::Update(progress));
        let done = find(have).and_then(|offer| match offer {
            None => Ok(Progress::Newest),
            Some(offer) => {
                tell(Progress::Loading(offer.version));
                let fresh = beside(&program, "new");
                let result = fetch(&offer, &fresh)
                    .and_then(|()| starts(&fresh, offer.version, CHECK_LIMIT))
                    .and_then(|()| replace(&program, &fresh));
                let _ = fs::remove_file(&fresh);
                result.map(|()| Progress::Ready(offer.version))
            }
        });
        tell(done.unwrap_or_else(|reason| Progress::Failed(reason.into())));
    });
}

/// Removes what the last update left behind: the program that was running then.
pub fn clean_up(program: PathBuf) {
    std::thread::spawn(move || {
        let _ = fs::remove_file(beside(&program, "new"));
        let old = beside(&program, "old");
        // After a restart, the old program may need a moment to end.
        for _ in 0..10 {
            if !old.exists() || fs::remove_file(&old).is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_secs(1));
        }
    });
}

/// In the same folder, because a file can only be exchanged at once on the same drive.
fn beside(program: &Path, name: &str) -> PathBuf {
    program.with_extension(format!("{name}.exe"))
}

fn find(have: Version) -> Result<Option<Offer>, &'static str> {
    let mut ask = curl("20");
    ask.args(["--max-filesize", "4000000", "--header", "Accept: application/vnd.github+json", LATEST]);
    let answer = ask.output().map_err(|_| NOT_REACHED)?;
    if !answer.status.success() {
        return Err(NOT_REACHED);
    }
    offer(&answer.stdout, have)
}

/// What the answer offers, if it is newer. A release whose name is no version is none of ours.
fn offer(answer: &[u8], have: Version) -> Result<Option<Offer>, &'static str> {
    let release: Release = serde_json::from_slice(answer).map_err(|_| PUZZLED)?;
    let newer = Version::parse(&release.tag_name).filter(|version| *version > have);
    let Some(version) = newer.filter(|_| !release.draft && !release.prerelease) else { return Ok(None) };
    let asset = release.assets.into_iter().find(|asset| asset.name == PROGRAM).ok_or(PUZZLED)?;
    let digest = asset.digest.as_deref().and_then(|digest| digest.strip_prefix("sha256:")).unwrap_or_default();
    let is_digest = digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit());
    let is_ours = asset.browser_download_url.starts_with(DOWNLOADS) && !asset.browser_download_url.contains("..");
    if !is_digest || !is_ours || !(1..=MOST_BYTES).contains(&asset.size) {
        return Err(PUZZLED);
    }
    let digest = digest.to_ascii_lowercase();
    Ok(Some(Offer { version, address: asset.browser_download_url, size: asset.size, digest }))
}

fn fetch(offer: &Offer, place: &Path) -> Result<(), &'static str> {
    let _ = fs::remove_file(place);
    let mut get = curl("900");
    get.args(["--location", "--max-filesize", &MOST_BYTES.to_string(), "--output"]).arg(place).arg(&offer.address);
    if !get.status().map_err(|_| NOT_REACHED)?.success() {
        // curl says the same about a folder that cannot be written to.
        return Err(if fs::write(place, "").is_ok() { NOT_REACHED } else { NOT_SAVED });
    }
    let program = fs::read(place).map_err(|_| NOT_SAVED)?;
    is_intact(offer, &program).then_some(()).ok_or(DAMAGED)
}

fn is_intact(offer: &Offer, program: &[u8]) -> bool {
    let is_program = program.starts_with(b"MZ") && program.len() as u64 == offer.size;
    is_program && rustle_win::sha256(program).is_some_and(|digest| digest == offer.digest)
}

/// A version that does not start could not fetch its own repair either, so it is tried first.
fn starts(fresh: &Path, version: Version, limit: Duration) -> Result<(), &'static str> {
    let mut trial = Command::new(fresh);
    trial.args([CHECK, &version.to_string()]).creation_flags(CREATE_NO_WINDOW);
    trial.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let mut running = trial.spawn().map_err(|_| BROKEN)?;
    let until = Instant::now() + limit;
    loop {
        match running.try_wait() {
            Ok(Some(code)) => return code.success().then_some(()).ok_or(BROKEN),
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = running.kill();
                let _ = running.wait();
                return Err(BROKEN);
            }
        }
    }
}

/// Puts the new program in the place of the old one. Windows lets nobody overwrite a program
/// that runs, but it may be renamed.
fn replace(program: &Path, fresh: &Path) -> Result<(), &'static str> {
    // Enough if the one there is not running, as after a second update without a restart.
    if fs::rename(fresh, program).is_ok() {
        return Ok(());
    }
    let old = beside(program, "old");
    let _ = fs::remove_file(&old);
    fs::rename(program, &old).map_err(|_| NOT_SAVED)?;
    if fs::rename(fresh, program).is_err() {
        // Without this, there would be no Rustle any more.
        let _ = fs::rename(&old, program);
        return Err(NOT_SAVED);
    }
    Ok(())
}

/// Part of Windows. The full path keeps other programs with the same name from being used.
fn curl(seconds: &str) -> Command {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let mut command = Command::new(Path::new(&windows).join("System32").join("curl.exe"));
    command.creation_flags(CREATE_NO_WINDOW).stdin(Stdio::null()).stderr(Stdio::null());
    // A file with settings for curl could send the download somewhere else, so it comes first.
    command.args(["--disable", "--silent", "--fail", "--proto", "=https", "--proto-redir", "=https"]);
    command.args(["--max-time", seconds, "--user-agent", "Rustle"]);
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    const HAVE: Version = Version([0, 2, 9]);

    fn answer(tag: &str, address: &str, digest: &str) -> Vec<u8> {
        let asset = |name: &str| {
            serde_json::json!({ "name": name, "size": 2, "browser_download_url": address,
                "digest": format!("sha256:{digest}") })
        };
        let assets = [asset("Notes.txt"), asset(PROGRAM)];
        serde_json::json!({ "tag_name": tag, "draft": false, "prerelease": false, "assets": assets })
            .to_string()
            .into_bytes()
    }

    #[test]
    fn versions_are_compared_by_number() {
        let version = |text| Version::parse(text).unwrap();
        assert!(version("v0.2.10") > version("0.2.9") && version("1.0.0") > version("0.99.99"));
        assert_eq!(version("v1.2.3").to_string(), "1.2.3");
        for wrong in ["", "Release", "1.2", "1.2.3.4", "1.2.x", "1.2.-3", "1.+2.3", "v1..3", "99999999999.0.0"] {
            assert_eq!(Version::parse(wrong), None, "{wrong}");
        }
        assert!(Version::own() > version("0.1.0"), "the first release had no updates");
    }

    #[test]
    fn only_a_newer_and_complete_release_is_taken() {
        let (ours, digest) = (format!("{DOWNLOADS}v0.2.10/Rustle.exe"), "AB".repeat(32));
        let found = offer(&answer("v0.2.10", &ours, &digest), HAVE).unwrap().unwrap();
        assert_eq!((found.version, &found.address), (Version([0, 2, 10]), &ours));
        assert_eq!(found.digest, digest.to_lowercase());
        for tag in ["v0.2.9", "v0.2.8", "v0.1.99", "Release", ""] {
            assert_eq!(offer(&answer(tag, &ours, &digest), HAVE), Ok(None), "{tag}");
        }
        for (address, digest) in [
            ("https://github.com/somebody/Rustle/releases/download/v1/Rustle.exe", &*digest),
            ("http://github.com/duckyeu/Rustle/releases/download/v1/Rustle.exe", &digest),
            (&format!("{DOWNLOADS}../../../../somebody/x/Rustle.exe"), &digest),
            (&ours, ""),
            (&ours, &"zz".repeat(32)),
        ] {
            assert_eq!(offer(&answer("v1.0.0", address, digest), HAVE), Err(PUZZLED), "{address} {digest}");
        }
        for odd in ["", "[]", "{}", r#"{"message":"Not Found"}"#, r#"{"tag_name":"v9.0.0"}"#] {
            assert_eq!(offer(odd.as_bytes(), HAVE), Err(PUZZLED), "{odd}");
        }
        let draft = String::from_utf8(answer("v1.0.0", &ours, &digest)).unwrap();
        for what in ["draft", "prerelease"] {
            let draft = draft.replace(&format!("\"{what}\":false"), &format!("\"{what}\":true"));
            assert_eq!(offer(draft.as_bytes(), HAVE), Ok(None), "{what}");
        }
    }

    #[test]
    fn a_damaged_download_is_noticed() {
        let program = b"MZ and the rest of it";
        let digest = rustle_win::sha256(program).unwrap();
        let offer = Offer { version: HAVE, address: String::new(), size: program.len() as u64, digest };
        assert!(is_intact(&offer, program));
        assert!(!is_intact(&offer, b"MZ and the rest of iT"));
        assert!(!is_intact(&offer, &program[..9]) && !is_intact(&offer, b""));
    }

    #[test]
    fn a_program_that_does_not_start_is_not_taken() {
        let folder = std::env::temp_dir().join(format!("rustle-check-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let fresh = folder.join("Rustle.new.exe");
        fs::write(&fresh, b"MZ and nothing that could run").unwrap();
        assert_eq!(starts(&fresh, HAVE, CHECK_LIMIT), Err(BROKEN));
        let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
        // Ends with an error, because it does not know what is asked.
        fs::copy(system.join("ping.exe"), &fresh).unwrap();
        assert_eq!(starts(&fresh, HAVE, CHECK_LIMIT), Err(BROKEN));
        fs::remove_dir_all(folder).unwrap();
    }

    /// With a real program that runs, because Windows treats that differently.
    #[test]
    fn a_running_program_is_replaced_and_the_old_one_removed_later() {
        let folder = std::env::temp_dir().join(format!("rustle-update-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let windows = PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        let program = folder.join(PROGRAM);
        fs::copy(windows.join("System32").join("ping.exe"), &program).unwrap();
        let mut running = Command::new(&program)
            .args(["-n", "30", "127.0.0.1"])
            .creation_flags(CREATE_NO_WINDOW)
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        for version in ["second", "third"] {
            let fresh = beside(&program, "new");
            fs::write(&fresh, version).unwrap();
            replace(&program, &fresh).unwrap();
            assert_eq!(fs::read_to_string(&program).unwrap(), version);
            assert!(beside(&program, "old").exists() && !fresh.exists());
        }
        // The program stays if there is nothing to put in its place.
        assert_eq!(replace(&program, &folder.join("missing.exe")), Err(NOT_SAVED));
        assert_eq!(fs::read_to_string(&program).unwrap(), "third");
        running.kill().unwrap();
        running.wait().unwrap();
        fs::remove_dir_all(folder).unwrap();
    }
}
