//! Makes sure that a program really comes from Spotify before it is started.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::Security::Cryptography::{CERT_NAME_ATTR_TYPE, CertGetNameStringW, szOID_ORGANIZATION_NAME};
use windows::Win32::Security::WinTrust::{
    WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_DATA_0, WINTRUST_FILE_INFO, WTD_CHOICE_FILE,
    WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE, WTHelperGetProvCertFromChain,
    WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData, WinVerifyTrust,
};
use windows::core::PCWSTR;

/// The organisation that signed the file, if the signature is valid.
pub fn signer(file: &Path) -> Option<String> {
    let path: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
    let mut info = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: PCWSTR(path.as_ptr()),
        ..Default::default()
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &raw mut info },
        dwStateAction: WTD_STATEACTION_VERIFY,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY: `data` points to `info` and `path`, which live until the state is closed.
    unsafe {
        let valid = WinVerifyTrust(HWND::default(), &raw mut action, (&raw mut data).cast()) == 0;
        let name = if valid { organisation(data.hWVTStateData) } else { None };
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(HWND::default(), &raw mut action, (&raw mut data).cast());
        name
    }
}

/// # Safety
/// `state` must come from a successful verification that has not been closed yet.
unsafe fn organisation(state: HANDLE) -> Option<String> {
    // SAFETY: Windows owns everything reached from `state` until it is closed, and every
    // pointer is checked before it is followed.
    unsafe {
        let provider = WTHelperProvDataFromStateData(state);
        if provider.is_null() {
            return None;
        }
        let signer = WTHelperGetProvSignerFromChain(provider, 0, false, 0);
        if signer.is_null() {
            return None;
        }
        let certificate = WTHelperGetProvCertFromChain(signer, 0);
        if certificate.is_null() || (*certificate).pCert.is_null() {
            return None;
        }
        let mut name = [0u16; 256];
        let kind = Some(szOID_ORGANIZATION_NAME.0.cast());
        let length = CertGetNameStringW((*certificate).pCert, CERT_NAME_ATTR_TYPE, 0, kind, Some(&mut name));
        String::from_utf16(name.get(..(length as usize).checked_sub(1)?)?).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_signed_from_unsigned() {
        let windows = std::env::var("SystemRoot").unwrap();
        // Signed inside the file, unlike most of Windows, which is signed by catalogue.
        assert_eq!(signer(&Path::new(&windows).join("explorer.exe")).as_deref(), Some("Microsoft Corporation"));
        assert_eq!(signer(&std::env::current_exe().unwrap()), None);
        assert_eq!(signer(Path::new("C:/does/not/exist.exe")), None);
    }
}
