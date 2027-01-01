//! Fetches Soloist from Spotify and keeps it up to date.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::process::hidden;
use super::signature;

/// The address in Spotify's documentation.
const ADDRESS: &str = "https://soloist-builds.spotifycdn.com/soloist_release_windows_x86_64.zip";
pub const PROGRAM: &str = "soloist.exe";
const PUBLISHER: &str = "Spotify AB";
const LIFETIME: u64 = 90 * 24 * 60 * 60;

/// Where Rustle keeps everything that belongs to Soloist.
#[derive(Debug, Clone)]
pub struct Home(PathBuf);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Build {
    pub program: PathBuf,
    pub version: String,
    /// Seconds since 1970.
    pub built: u64,
}

impl Build {
    /// Soloist refuses to start after this moment.
    pub fn expires(&self) -> u64 {
        self.built.saturating_add(LIFETIME)
    }
}

#[derive(Debug)]
pub enum InstallError {
    Download,
    /// The download is damaged, or not from Spotify.
    NotGenuine,
    Disk(io::Error),
}

impl fmt::Display for InstallError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Download => f.write_str("Spotify's player could not be downloaded. Please check your connection."),
            Self::NotGenuine => f.write_str("The download is not a genuine program from Spotify, so it was removed."),
            Self::Disk(error) => write!(f, "Spotify's player could not be saved: {error}"),
        }
    }
}

impl std::error::Error for InstallError {}

impl From<io::Error> for InstallError {
    fn from(error: io::Error) -> Self {
        Self::Disk(error)
    }
}

impl Home {
    pub fn new(folder: impl Into<PathBuf>) -> Self {
        Self(folder.into())
    }

    /// Holds the key and the pairing.
    pub fn data(&self) -> PathBuf {
        self.0.join("data")
    }

    pub fn cache(&self) -> PathBuf {
        self.0.join("cache")
    }

    /// The newest build that is still genuine.
    pub fn installed(&self) -> Option<Build> {
        let folders = fs::read_dir(self.0.join("builds")).ok()?;
        let mut builds: Vec<Build> = folders.flatten().filter_map(|folder| recognise(&folder.path())).collect();
        builds.sort_by_key(|build| build.built);
        builds.into_iter().rev().find(|build| is_genuine(&build.program))
    }

    /// Downloads the current build. The previous one stays, in case the new one fails.
    pub fn download(&self) -> Result<Build, InstallError> {
        let work = self.0.join("download");
        let _ = fs::remove_dir_all(&work);
        fs::create_dir_all(&work)?;
        let result = self.download_into(&work);
        let _ = fs::remove_dir_all(&work);
        result
    }

    fn download_into(&self, work: &Path) -> Result<Build, InstallError> {
        let archive = work.join("soloist.zip");
        let mut fetch = windows_tool("curl.exe");
        fetch.args(["--silent", "--fail", "--location", "--proto", "=https", "--max-time", "300", "--output"]);
        if !fetch.arg(&archive).arg(ADDRESS).status()?.success() {
            return Err(InstallError::Download);
        }
        // Only the files that are needed, by name, so the archive cannot write elsewhere.
        let mut unpack = windows_tool("tar.exe");
        unpack.arg("-xf").arg(&archive).arg("-C").arg(work).args([PROGRAM, "THIRD_PARTY_LICENSES.txt"]);
        if !unpack.status()?.success() || !is_genuine(&work.join(PROGRAM)) {
            return Err(InstallError::NotGenuine);
        }
        let output = hidden(&work.join(PROGRAM)).arg("--version").output()?;
        let (version, built) =
            parse_version(&String::from_utf8_lossy(&output.stdout)).ok_or(InstallError::NotGenuine)?;
        let folder = self.0.join("builds").join(format!("{version}_{built}"));
        if recognise(&folder).is_none_or(|build| !is_genuine(&build.program)) {
            let _ = fs::remove_dir_all(&folder);
            fs::create_dir_all(&folder)?;
            for file in [PROGRAM, "THIRD_PARTY_LICENSES.txt"] {
                fs::rename(work.join(file), folder.join(file))?;
            }
        }
        recognise(&folder).ok_or(InstallError::NotGenuine)
    }

    /// By which Spotify knows this player. It exists after the first start.
    pub fn device_id(&self) -> Option<String> {
        let id = fs::read_to_string(self.data().join(".device_id")).ok()?.trim().to_owned();
        (!id.is_empty()).then_some(id)
    }

    pub fn has_key(&self) -> bool {
        self.0.join("key-saved").exists()
    }

    /// Lets Soloist itself ask for the key in the current console, so that Rustle never
    /// gets to see it. Returns whether one was saved.
    pub fn ask_for_key(&self, build: &Build) -> io::Result<bool> {
        fs::create_dir_all(self.data())?;
        let _ = fs::remove_file(self.0.join("key-saved"));
        let saved =
            Command::new(&build.program).arg("setup-api-key").arg("--data-dir").arg(self.data()).status()?.success();
        if saved {
            fs::write(self.0.join("key-saved"), "")?;
        }
        Ok(saved)
    }
}

/// curl and tar are part of Windows. The full path keeps other programs with the same
/// name from being used.
fn windows_tool(name: &str) -> Command {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    hidden(&Path::new(&windows).join("System32").join(name))
}

fn is_genuine(program: &Path) -> bool {
    signature::signer(program).as_deref() == Some(PUBLISHER)
}

fn recognise(folder: &Path) -> Option<Build> {
    let (version, built) = folder.file_name()?.to_str()?.split_once('_')?;
    let program = folder.join(PROGRAM);
    program.is_file().then_some(())?;
    Some(Build { program, version: version.into(), built: built.parse().ok()? })
}

/// Reads `soloist 1.2.3.4 build 1700000000 (20231114) ...`.
fn parse_version(text: &str) -> Option<(String, u64)> {
    let mut words = text.split_whitespace();
    let version = words.by_ref().nth(1)?;
    let is_number = version.chars().all(|c| c.is_ascii_digit() || c == '.');
    let built = words.by_ref().nth(1)?.parse().ok()?;
    (is_number && text.starts_with("soloist ")).then(|| (version.into(), built))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_version() {
        let text = "soloist 1.2.3.4 build 1700000000 (20231114) (gabc) (windows/x86_64)\n";
        assert_eq!(parse_version(text), Some(("1.2.3.4".into(), 1_700_000_000)));
        for wrong in ["", "soloist", "soloist ../up build 1", "soloist 1.2 build soon", "other 1.2 build 3"] {
            assert_eq!(parse_version(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn ignores_programs_that_are_not_from_spotify() {
        let home = std::env::temp_dir().join(format!("rustle-install-{}", std::process::id()));
        let build = home.join("builds").join("9.9_1700000000");
        fs::create_dir_all(&build).unwrap();
        fs::write(build.join(PROGRAM), "not a program").unwrap();
        assert!(recognise(&build).is_some());
        assert_eq!(Home::new(&home).installed(), None);
        fs::remove_dir_all(home).unwrap();
    }
}
