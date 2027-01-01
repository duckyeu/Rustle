//! Windows integration for Rustle.
//!
//! Everything here talks to Windows directly and knows nothing about the user
//! interface or the player: requests from the system come out as [`SystemEvent`]s.

pub mod autostart;
pub mod backdrop;
pub mod ear;
mod event;
pub mod host;
pub mod hotkey;
pub mod identity;
pub mod instance;
pub mod jumplist;
mod latin;
pub mod media;
pub mod notify;
pub mod pick;
mod picture;
mod registry;
pub mod secret;
pub mod speech;
pub mod taskbar;

pub use event::{EventSink, SystemEvent};
pub use latin::latin;
pub use picture::read_picture;

/// When the current day began on the clock in the taskbar, in seconds since 1970, and which
/// day of the week it is, with Sunday as 0.
pub fn today(now: i64) -> (i64, usize) {
    // SAFETY: takes no input and only returns a value.
    let clock = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let gone =
        i64::from(clock.wHour) * 3600 + i64::from(clock.wMinute) * 60 + i64::from(clock.wSecond);
    (now - gone, usize::from(clock.wDayOfWeek) % 7)
}

/// The language of the region that Windows is set to, such as `de-DE`. Empty if there is none.
pub fn language() -> String {
    // Windows has no longer names than this.
    let mut name = [0_u16; 85];
    // SAFETY: Windows gets a buffer together with its length, and only writes into it.
    let length = unsafe { windows::Win32::Globalization::GetUserDefaultLocaleName(&mut name) };
    let length = usize::try_from(length).unwrap_or(0).saturating_sub(1);
    String::from_utf16_lossy(name.get(..length).unwrap_or_default())
}

/// The hour on the clock in the taskbar, from 0 to 23.
pub fn local_hour() -> u8 {
    // SAFETY: takes no input and only returns a value.
    unsafe { windows::Win32::System::SystemInformation::GetLocalTime() }
        .wHour
        .min(23) as u8
}

/// What the clock in the taskbar showed at a moment, in seconds since 1970 as if there were
/// no time zones. Knows about the summer time that applied then.
pub fn clock_at(moment: i64) -> i64 {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{
        FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime,
    };
    /// Seconds between 1601, where Windows begins to count, and 1970.
    const BEFORE: i64 = 11_644_473_600;
    /// Far enough, and still a date that Windows understands.
    const LAST: i64 = 900_000_000_000;
    let ticks = moment.saturating_add(BEFORE).clamp(0, LAST) as u64 * 10_000_000;
    let ticks = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    let mut shown = FILETIME::default();
    // SAFETY: all of these are on the stack of this function and outlive the calls.
    let done = unsafe {
        FileTimeToSystemTime(&ticks, &mut utc)
            .and_then(|()| SystemTimeToTzSpecificLocalTime(None, &utc, &mut local))
            .and_then(|()| SystemTimeToFileTime(&local, &mut shown))
    };
    match done {
        Ok(()) => {
            let ticks = u64::from(shown.dwHighDateTime) << 32 | u64::from(shown.dwLowDateTime);
            (ticks / 10_000_000) as i64 - BEFORE
        }
        Err(_) => moment,
    }
}

/// Whether the listener left animations on in the accessibility settings of Windows.
pub fn animations_enabled() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    };
    let mut enabled = windows::core::BOOL(1);
    let no_flags = SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0);
    // SAFETY: this question is answered with one BOOL, which outlives the call.
    let asked = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut enabled).cast()),
            no_flags,
        )
    };
    asked.is_err() || enabled.as_bool()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_agrees_with_the_taskbar() {
        const DAY: i64 = 86_400;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs() as i64;
        let (midnight, weekday) = today(now);
        let shown = clock_at(now);
        let apart = (shown.rem_euclid(DAY) - (now - midnight)).rem_euclid(DAY);
        assert!(apart <= 2 || apart >= DAY - 2, "{apart}");
        // The first day of 1970 was a Thursday.
        assert_eq!((shown.div_euclid(DAY) + 4).rem_euclid(7) as usize, weekday);
        // No place on earth is further away than this.
        for moment in [0, now - 190 * DAY, now] {
            assert!((clock_at(moment) - moment).abs() <= 14 * 3600);
        }
        clock_at(i64::MAX);
        clock_at(i64::MIN);
    }
}
