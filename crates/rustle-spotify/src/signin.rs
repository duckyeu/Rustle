//! Signing in through the browser, and remembering it for the current Windows user.

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;
use std::{fs, thread};

use librespot_core::SessionConfig;
use librespot_core::authentication::Credentials;
use librespot_oauth::OAuthClientBuilder;

const PATIENCE: Duration = Duration::from_secs(300);

/// The saved sign-in, encrypted by Windows so that only this user can read it.
pub struct Vault(PathBuf);

impl Vault {
    pub fn new(folder: &Path) -> Self {
        Self(folder.join("sign-in"))
    }

    pub fn load(&self) -> Option<Credentials> {
        let sealed = fs::read(&self.0).ok()?;
        serde_json::from_slice(&rustle_win::secret::unprotect(&sealed).ok()?).ok()
    }

    /// Failing to save only means signing in again next time.
    pub fn save(&self, credentials: &Credentials) -> bool {
        let Ok(plain) = serde_json::to_vec(credentials) else {
            return false;
        };
        let Ok(sealed) = rustle_win::secret::protect(&plain) else {
            return false;
        };
        let folder = self.0.parent().map(fs::create_dir_all);
        matches!(folder, Some(Ok(()))) && fs::write(&self.0, sealed).is_ok()
    }

    pub fn forget(&self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// Blocks until the listener is done in the browser, for five minutes at most.
pub fn in_browser() -> Option<Credentials> {
    let port = TcpListener::bind("127.0.0.1:0").ok()?.local_addr().ok()?.port();
    let (sender, receiver) = mpsc::channel();
    // The library waits for the browser without a time limit, so it gets its own thread.
    thread::spawn(move || {
        let address = format!("http://127.0.0.1:{port}/login");
        let id = SessionConfig::default().client_id;
        let client = OAuthClientBuilder::new(&id, &address, vec!["streaming"])
            .open_in_browser()
            .with_custom_message("You are signed in. You can close this tab and go back to Rustle.")
            .build();
        let token = client.ok().and_then(|client| client.get_access_token().ok());
        let _ = sender.send(token.map(|token| token.access_token));
    });
    receiver.recv_timeout(PATIENCE).ok().flatten().map(Credentials::with_access_token)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_and_forgets_without_plain_text_on_disk() {
        let folder = std::env::temp_dir().join(format!("rustle-vault-{}", std::process::id()));
        let vault = Vault::new(&folder);
        assert!(vault.load().is_none());
        assert!(vault.save(&Credentials::with_access_token("made-up-token")));
        assert_eq!(vault.load().unwrap().auth_data, b"made-up-token");
        let raw = fs::read(folder.join("sign-in")).unwrap();
        assert!(!raw.windows(7).any(|part| part == b"made-up"));
        fs::write(folder.join("sign-in"), b"damaged").unwrap();
        assert!(vault.load().is_none());
        vault.forget();
        assert!(!folder.join("sign-in").exists());
        let _ = fs::remove_dir(&folder);
    }
}
