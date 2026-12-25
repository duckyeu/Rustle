//! How Windows names and groups the app, and which colors Windows itself uses.

use std::path::Path;

use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
use windows::core::{HSTRING, Result};

use crate::registry;

pub const APP_ID: &str = "Rustle.Player";

/// Gives notifications, the media flyout and the taskbar one shared name and icon.
/// Call it first thing, before any window exists.
pub fn register(app_id: &str, name: &str, icon: Option<&Path>) -> Result<()> {
    // SAFETY: a plain call with a string that is valid for its duration.
    unsafe { SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(app_id)) }?;
    let key = format!(r"Software\Classes\AppUserModelId\{app_id}");
    registry::write_text(&key, "DisplayName", name)?;
    match icon {
        Some(icon) => registry::write_text(&key, "IconUri", &icon.display().to_string()),
        None => registry::remove(&key, "IconUri"),
    }
}

const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

/// Whether the user prefers light windows. Dark if Windows does not say.
pub fn prefers_light_apps() -> bool {
    matches!(
        registry::read_number(PERSONALIZE, "AppsUseLightTheme"),
        Ok(Some(1..))
    )
}

/// Whether the taskbar is light. Can differ from the setting for apps.
pub fn has_light_taskbar() -> bool {
    matches!(
        registry::read_number(PERSONALIZE, "SystemUsesLightTheme"),
        Ok(Some(1..))
    )
}

/// Keeps COM running on this thread for as long as it lives.
pub(crate) struct Com {
    owned: bool,
    /// COM is per thread, so this must not move to another one.
    _thread: std::marker::PhantomData<*const ()>,
}

impl Com {
    pub(crate) fn enter() -> Self {
        // SAFETY: balanced by `drop`. If the thread already uses the other threading
        // model this fails, COM is usable anyway, and nothing must be undone.
        let owned = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
        Self {
            owned,
            _thread: std::marker::PhantomData,
        }
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.owned {
            // SAFETY: pairs with the successful CoInitializeEx on this same thread.
            unsafe { CoUninitialize() };
        }
    }
}
