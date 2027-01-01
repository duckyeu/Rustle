//! Covers, kept on disk so that they appear at once the next time.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::Cover;

/// A broken or hostile picture must not fill the memory.
const LARGEST_SIDE: u32 = 4096;
const LARGEST_FILE: usize = 8 << 20;
/// When the folder has grown past the first number of files, the oldest go until the
/// second is reached.
const CROWDED: usize = 6000;
const KEEP: usize = 4000;

/// Only Spotify's own picture servers. Addresses come from outside.
pub fn is_allowed(url: &str) -> bool {
    let host = url.strip_prefix("https://").and_then(|rest| rest.split(['/', '?', '#']).next());
    host.is_some_and(|host| {
        [".scdn.co", ".spotifycdn.com"].iter().any(|end| host.ends_with(end)) && !host.contains(['@', ':', '\\'])
    })
}

/// Where a picture is. Spotify writes that in three ways, and sometimes the picture is
/// somewhere else, like those of old Facebook accounts. These are not opened.
pub fn address(text: &str) -> Option<String> {
    let address = if let Some(name) = text.strip_prefix("spotify:image:") {
        format!("https://i.scdn.co/image/{name}")
    } else if let Some(names) = text.strip_prefix("spotify:mosaic:") {
        format!("https://mosaic.scdn.co/300/{}", names.replace(':', ""))
    } else {
        text.to_owned()
    };
    is_allowed(&address).then_some(address)
}

pub fn file(folder: &Path, url: &str) -> PathBuf {
    // FNV-1a: stable between versions, and nothing depends on it being hard to forge.
    let hash = url
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3));
    folder.join("covers").join(format!("{hash:016x}"))
}

pub fn decode(bytes: &[u8]) -> Option<Cover> {
    if bytes.len() > LARGEST_FILE {
        return None;
    }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height) = (Some(LARGEST_SIDE), Some(LARGEST_SIDE));
    reader.limits(limits);
    let picture = reader.decode().ok()?.to_rgba8();
    let (width, height) = picture.dimensions();
    Some(Cover { width, height, rgba: picture.into_raw().into() })
}

pub fn keep(path: &Path, bytes: &[u8]) {
    if let Some(folder) = path.parent() {
        let _ = fs::create_dir_all(folder);
    }
    // Written beside it first, so a crash never leaves half a picture.
    let draft = path.with_extension("part");
    if fs::write(&draft, bytes).is_ok() {
        let _ = fs::rename(&draft, path);
    }
}

pub fn tidy(folder: &Path) {
    let Ok(files) = fs::read_dir(folder.join("covers")) else {
        return;
    };
    let mut files: Vec<(SystemTime, PathBuf)> =
        files.flatten().filter_map(|file| Some((file.metadata().ok()?.modified().ok()?, file.path()))).collect();
    if files.len() < CROWDED {
        return;
    }
    files.sort();
    for (_, path) in &files[..files.len() - KEEP] {
        let _ = fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_asks_spotifys_picture_servers() {
        for good in ["https://i.scdn.co/image/ab12", "https://mosaic.scdn.co/300/ab", "https://a.spotifycdn.com/x"] {
            assert!(is_allowed(good), "{good}");
        }
        for bad in [
            "http://i.scdn.co/image/ab",
            "https://evilscdn.co/a",
            "https://example.com/i.scdn.co",
            "https://example.com?.scdn.co",
            "https://me@i.scdn.co/a",
            "https://i.scdn.co:99/a",
            "file:///c:/x",
        ] {
            assert!(!is_allowed(bad), "{bad}");
        }
    }

    #[test]
    fn finds_a_picture_however_its_place_is_written() {
        let found = |text: &str| address(text).unwrap();
        assert_eq!(found("spotify:image:ab12"), "https://i.scdn.co/image/ab12");
        assert_eq!(found("spotify:mosaic:ab:cd:ef:01"), "https://mosaic.scdn.co/300/abcdef01");
        assert_eq!(found("https://a.spotifycdn.com/image/ab"), "https://a.spotifycdn.com/image/ab");
        for bad in ["", "spotify:user:someone", "https://example.com/me.jpg"] {
            assert_eq!(address(bad), None, "{bad}");
        }
    }

    #[test]
    fn reads_pictures_and_survives_nonsense() {
        let mut png = Vec::new();
        let picture = image::RgbaImage::from_pixel(3, 2, image::Rgba([9, 8, 7, 255]));
        picture.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let cover = decode(&png).unwrap();
        assert_eq!((cover.width, cover.height, &cover.rgba[..4]), (3, 2, &[9, 8, 7, 255][..]));
        assert!(decode(b"not a picture").is_none() && decode(&png[..20]).is_none());
    }
}
