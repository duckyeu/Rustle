//! Keeps Rustle to one running copy. A second launch hands its arguments to the
//! first one and exits, so opening a link never starts a second player.

use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, WPARAM,
};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, FindWindowW, GetWindowThreadProcessId, SMTO_ABORTIFHUNG,
    SendMessageTimeoutW, WM_COPYDATA,
};
use windows::core::{HSTRING, PCWSTR, Result};

/// Marks a message as ours, since any program can send WM_COPYDATA to any window.
pub(crate) const LAUNCH_TAG: usize = 0x5253_544C;
const MAX_BYTES: usize = 32 * 1024;
const MAX_ARGS: usize = 64;

/// Proof that this is the only running copy. Keep it alive for as long as the app.
pub struct InstanceGuard(HANDLE);

impl Drop for InstanceGuard {
    fn drop(&mut self) {
        // SAFETY: this guard owns the handle and closes it exactly once.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Claims `name` for this process, or returns `None` if another copy holds it.
pub fn claim(name: &str) -> Result<Option<InstanceGuard>> {
    // SAFETY: the name is valid for the call, and GetLastError directly follows it.
    let (handle, already_running) = unsafe {
        let handle = CreateMutexW(None, false, &HSTRING::from(format!(r"Local\{name}")))?;
        (handle, GetLastError() == ERROR_ALREADY_EXISTS)
    };
    let guard = InstanceGuard(handle);
    Ok((!already_running).then_some(guard))
}

pub(crate) fn window_class(name: &str) -> HSTRING {
    HSTRING::from(format!("{name}.Host"))
}

/// Sends `args` to the copy that is already running. Waits up to `patience` for it
/// to be ready, because it may itself still be starting. Returns whether it answered.
pub fn forward(name: &str, args: &[String], patience: Duration) -> bool {
    let class = window_class(name);
    let deadline = Instant::now() + patience;
    loop {
        // SAFETY: the class name is valid for the call.
        if let Ok(window) = unsafe { FindWindowW(&class, PCWSTR::null()) } {
            return send(window, args);
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn send(window: HWND, args: &[String]) -> bool {
    let bytes = encode(args);
    let data = COPYDATASTRUCT {
        dwData: LAUNCH_TAG,
        cbData: bytes.len() as u32,
        lpData: bytes.as_ptr().cast_mut().cast(),
    };
    let mut answer = 0usize;
    // SAFETY: `data` and `bytes` outlive this synchronous call; the receiver only reads.
    unsafe {
        let mut process = 0u32;
        GetWindowThreadProcessId(window, Some(&mut process));
        // Windows only lets the running copy come to the front if we allow it.
        let _ = AllowSetForegroundWindow(process);
        SendMessageTimeoutW(
            window,
            WM_COPYDATA,
            WPARAM(0),
            LPARAM(&raw const data as isize),
            SMTO_ABORTIFHUNG,
            2_000,
            Some(&mut answer),
        );
    }
    answer == 1
}

/// NUL-separated UTF-8. An argument can never contain a NUL itself.
fn encode(args: &[String]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for arg in args.iter().take(MAX_ARGS) {
        if bytes.len() + arg.len() + 1 > MAX_BYTES {
            break;
        }
        bytes.extend_from_slice(arg.as_bytes());
        bytes.push(0);
    }
    bytes
}

/// Reads arguments sent by another process. Anything malformed is refused.
pub(crate) fn decode(bytes: &[u8]) -> Option<Vec<String>> {
    if bytes.is_empty() {
        return Some(Vec::new());
    }
    if bytes.len() > MAX_BYTES {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?.strip_suffix('\0')?;
    let args: Vec<String> = text.split('\0').map(str::to_owned).collect();
    (args.len() <= MAX_ARGS).then_some(args)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique(name: &str) -> String {
        format!("RustleTest.{name}.{}", std::process::id())
    }

    #[test]
    fn only_the_first_claim_wins_and_dropping_releases_it() {
        let name = unique("claim");
        let first = claim(&name).unwrap();
        assert!(first.is_some());
        assert!(claim(&name).unwrap().is_none());
        drop(first);
        assert!(claim(&name).unwrap().is_some());
    }

    #[test]
    fn forwarding_to_nobody_gives_up() {
        assert!(!forward(&unique("nobody"), &[], Duration::from_millis(60)));
    }

    #[test]
    fn arguments_survive_the_trip() {
        for args in [
            vec![],
            vec!["--dj".to_owned()],
            vec!["ä 音楽".to_owned(), String::new()],
        ] {
            assert_eq!(decode(&encode(&args)).unwrap(), args);
        }
    }

    #[test]
    fn hostile_input_is_refused() {
        assert_eq!(decode(b"no terminator"), None);
        assert_eq!(decode(&[0xFF, 0xFE, 0]), None);
        assert_eq!(decode(&vec![0; MAX_BYTES + 1]), None);
        assert_eq!(decode(&[0; MAX_ARGS + 1]), None);
    }

    #[test]
    fn oversized_argument_lists_are_cut_to_the_limit() {
        let many = vec!["x".to_owned(); MAX_ARGS * 2];
        assert_eq!(decode(&encode(&many)).unwrap().len(), MAX_ARGS);
        assert_eq!(encode(&["y".repeat(MAX_BYTES)]), Vec::<u8>::new());
    }
}
