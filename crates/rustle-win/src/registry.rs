//! Small typed helpers for the current user's part of the registry.

use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW,
    RegSetKeyValueW,
};
use windows::core::{HSTRING, Result};

pub(crate) fn write_text(key: &str, name: &str, value: &str) -> Result<()> {
    let wide: Vec<u16> = value.encode_utf16().chain([0]).collect();
    // SAFETY: `wide` is NUL-terminated, outlives the call, and its size is in bytes.
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(key),
            &HSTRING::from(name),
            REG_SZ.0,
            Some(wide.as_ptr().cast()),
            (wide.len() * size_of::<u16>()) as u32,
        )
    }
    .ok()
}

/// Succeeds if the value is already gone, since that is what the caller wanted.
pub(crate) fn remove(key: &str, name: &str) -> Result<()> {
    // SAFETY: both strings are valid for the duration of the call.
    let status =
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name)) };
    if status == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        status.ok()
    }
}

pub(crate) fn read_text(key: &str, name: &str) -> Result<Option<String>> {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    let mut bytes = 0u32;
    // SAFETY: with no buffer, Windows only reports the size it needs.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &key,
            &name,
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut bytes),
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    status.ok()?;

    let mut wide = vec![0u16; (bytes as usize).div_ceil(size_of::<u16>())];
    // SAFETY: `wide` has room for `bytes` bytes, and Windows never writes more.
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &key,
            &name,
            RRF_RT_REG_SZ,
            None,
            Some(wide.as_mut_ptr().cast()),
            Some(&mut bytes),
        )
    }
    .ok()?;
    let end = wide
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(wide.len());
    Ok(Some(String::from_utf16_lossy(&wide[..end])))
}

pub(crate) fn read_number(key: &str, name: &str) -> Result<Option<u32>> {
    let mut value = 0u32;
    let mut bytes = size_of::<u32>() as u32;
    // SAFETY: the buffer is exactly the four bytes that a DWORD needs.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &HSTRING::from(key),
            &HSTRING::from(name),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut value).cast()),
            Some(&mut bytes),
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    status.ok().map(|()| Some(value))
}

/// A private key that removes itself, so tests never touch real settings.
#[cfg(test)]
pub(crate) struct TestKey(pub(crate) String);

#[cfg(test)]
impl TestKey {
    pub(crate) fn new(name: &str) -> Self {
        Self(format!(
            r"Software\RustleTests\{name}-{}",
            std::process::id()
        ))
    }
}

#[cfg(test)]
impl Drop for TestKey {
    fn drop(&mut self) {
        use windows::Win32::System::Registry::RegDeleteTreeW;
        // SAFETY: deletes only the key this test created.
        let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(&self.0)) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_written_read_and_removed() {
        let key = TestKey::new("text");
        assert_eq!(read_text(&key.0, "Name").unwrap(), None);
        for value in ["plain", "Müsik – 音楽 🎵", ""] {
            write_text(&key.0, "Name", value).unwrap();
            assert_eq!(read_text(&key.0, "Name").unwrap().as_deref(), Some(value));
        }
        remove(&key.0, "Name").unwrap();
        remove(&key.0, "Name").unwrap();
        assert_eq!(read_text(&key.0, "Name").unwrap(), None);
    }

    #[test]
    fn a_value_of_the_wrong_type_is_an_error_not_a_number() {
        let key = TestKey::new("type");
        assert_eq!(read_number(&key.0, "Name").unwrap(), None);
        write_text(&key.0, "Name", "seven").unwrap();
        assert!(read_number(&key.0, "Name").is_err());
    }
}
