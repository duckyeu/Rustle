//! The library as it was last time, so that the window is full before Spotify has answered.

use std::collections::HashMap;
use std::path::Path;

use rustle_core::{Playlist, Uri};
use rustle_spotify::Profile;
use serde::{Deserialize, Serialize};

use super::face::Swap;

const FILE: &str = "library.json";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shelf {
    pub playlists: Vec<Playlist>,
    pub profile: Option<Profile>,
    /// The listener's picture was changed in Rustle, lately.
    pub swap: Option<Swap>,
    /// Whether their own playlists are private, as far as Rustle knew.
    pub private: HashMap<Uri, bool>,
}

impl Shelf {
    pub fn load(folder: &Path) -> Self {
        std::fs::read(folder.join(FILE)).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default()
    }

    pub fn save(&self, folder: &Path) {
        // Written beside it first, so a crash never leaves half a library.
        let draft = folder.join("library.part");
        if let Ok(text) = serde_json::to_vec(self)
            && std::fs::write(&draft, text).is_ok()
        {
            let _ = std::fs::rename(&draft, folder.join(FILE));
        }
    }

    pub fn forget(folder: &Path) {
        let _ = std::fs::remove_file(folder.join(FILE));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo;
    use rustle_spotify::News;

    #[test]
    fn keeps_the_library_until_it_is_forgotten() {
        let folder = std::env::temp_dir().join(format!("rustle-shelf-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        assert_eq!(Shelf::load(&folder), Shelf::default(), "nothing was kept yet");
        let (News::Playlists(playlists), News::Profile(Ok(profile))) = (demo::library(), demo::profile()) else {
            panic!("the demo has a library")
        };
        let swap = Some(Swap::new(None, &profile.images, 7));
        let private = [(playlists[0].uri, true), (playlists[1].uri, false)].into();
        let shelf = Shelf { playlists, profile: Some(profile), swap, private };
        shelf.save(&folder);
        assert_eq!(Shelf::load(&folder), shelf);
        std::fs::write(folder.join(FILE), "{\"playlists\": [half").unwrap();
        assert_eq!(Shelf::load(&folder), Shelf::default(), "a broken file is as good as none");
        // A later version may know more about a listener than this file does.
        std::fs::write(folder.join(FILE), r#"{"profile":{"name":"Someone"},"more":1}"#).unwrap();
        assert_eq!(Shelf::load(&folder).profile.unwrap().name, "Someone");
        Shelf::forget(&folder);
        assert_eq!(Shelf::load(&folder), Shelf::default());
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
