//! Encrypts small secrets, such as sign-in tokens, for the current Windows user.
//!
//! Uses the Data Protection API: the result can only be read back by the same
//! Windows account on the same computer, and Rustle never handles a key itself.

use windows::Win32::Foundation::{E_INVALIDARG, HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};
use windows::core::{Error, PCWSTR, Result};

/// Mixed into the encryption so that a blob made for another purpose is rejected.
const PURPOSE: &[u8] = b"rustle.secret.v1";

fn borrow(bytes: &[u8]) -> Result<CRYPT_INTEGER_BLOB> {
    let len = u32::try_from(bytes.len()).map_err(|_| Error::from(E_INVALIDARG))?;
    Ok(CRYPT_INTEGER_BLOB {
        cbData: len,
        pbData: bytes.as_ptr().cast_mut(),
    })
}

/// Copies a result out of memory that Windows allocated, wipes it and frees it.
///
/// # Safety
/// `blob` must have been filled in by a successful DPAPI call and not freed yet.
unsafe fn take(blob: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    if blob.pbData.is_null() {
        return Vec::new();
    }
    // SAFETY: Windows returned `cbData` valid bytes at `pbData`, owned by us.
    let bytes = unsafe { std::slice::from_raw_parts_mut(blob.pbData, blob.cbData as usize) };
    let copy = bytes.to_vec();
    for byte in bytes {
        // SAFETY: a valid, exclusive reference. Volatile so the wipe is not optimised out.
        unsafe { std::ptr::write_volatile(byte, 0) };
    }
    // SAFETY: allocated by Windows with LocalAlloc and not used after this point.
    unsafe { LocalFree(Some(HLOCAL(blob.pbData.cast()))) };
    copy
}

pub fn protect(plain: &[u8]) -> Result<Vec<u8>> {
    let (input, purpose) = (borrow(plain)?, borrow(PURPOSE)?);
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: both inputs outlive the call and Windows only reads them.
    unsafe {
        CryptProtectData(
            &input,
            PCWSTR::null(),
            Some(&purpose),
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )?;
        Ok(take(output))
    }
}

pub fn unprotect(sealed: &[u8]) -> Result<Vec<u8>> {
    let (input, purpose) = (borrow(sealed)?, borrow(PURPOSE)?);
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: both inputs outlive the call and Windows only reads them.
    unsafe {
        CryptUnprotectData(
            &input,
            None,
            Some(&purpose),
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )?;
        Ok(take(output))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_hides_the_secret() {
        let secret = b"an invented token for this test";
        let sealed = protect(secret).unwrap();
        assert!(!sealed.windows(secret.len()).any(|window| window == secret));
        assert_eq!(unprotect(&sealed).unwrap(), secret);
    }

    #[test]
    fn rejects_damaged_or_foreign_data() {
        let mut sealed = protect(b"secret").unwrap();
        let last = sealed.len() - 1;
        sealed[last] ^= 0xFF;
        assert!(unprotect(&sealed).is_err());
        assert!(unprotect(b"not sealed by Windows").is_err());
        assert!(unprotect(b"").is_err());
    }

    #[test]
    fn handles_large_secrets() {
        let secret = vec![0xA5; 256 * 1024];
        assert_eq!(unprotect(&protect(&secret).unwrap()).unwrap(), secret);
    }
}
