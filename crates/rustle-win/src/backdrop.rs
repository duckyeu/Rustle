//! Window styling that Windows draws itself: dark frame, Mica, corners and border.

use std::ffi::c_void;

use windows::Win32::Foundation::{COLORREF, HWND};
use windows::Win32::Graphics::Dwm::{
    DWM_SYSTEMBACKDROP_TYPE, DWM_WINDOW_CORNER_PREFERENCE, DWMSBT_MAINWINDOW, DWMSBT_NONE,
    DWMSBT_TRANSIENTWINDOW, DWMWA_BORDER_COLOR, DWMWA_SYSTEMBACKDROP_TYPE,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    DWMWINDOWATTRIBUTE, DwmSetWindowAttribute,
};
use windows::core::BOOL;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Material {
    /// Opaque window.
    Solid,
    /// Tinted by the desktop wallpaper. For the main window.
    Mica,
    /// Blurs what is behind it. For small floating windows such as the mini player.
    Acrylic,
}

#[derive(Debug, Clone, Copy)]
pub struct WindowStyle {
    pub dark: bool,
    pub material: Material,
    pub border: [u8; 3],
}

/// Which parts this version of Windows accepted. Windows 10 knows only some of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Applied {
    pub dark: bool,
    pub material: bool,
    pub corners: bool,
    pub border: bool,
}

/// `window` is the raw `HWND`. Call it from the thread that owns the window.
pub fn apply(window: isize, style: WindowStyle) -> Applied {
    let window = HWND(window as *mut c_void);
    let material: DWM_SYSTEMBACKDROP_TYPE = match style.material {
        Material::Solid => DWMSBT_NONE,
        Material::Mica => DWMSBT_MAINWINDOW,
        Material::Acrylic => DWMSBT_TRANSIENTWINDOW,
    };
    let corners: DWM_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND;
    let [r, g, b] = style.border.map(u32::from);
    Applied {
        dark: set(
            window,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &BOOL::from(style.dark),
        ),
        material: set(window, DWMWA_SYSTEMBACKDROP_TYPE, &material),
        corners: set(window, DWMWA_WINDOW_CORNER_PREFERENCE, &corners),
        border: set(window, DWMWA_BORDER_COLOR, &COLORREF(b << 16 | g << 8 | r)),
    }
}

fn set<T>(window: HWND, attribute: DWMWINDOWATTRIBUTE, value: &T) -> bool {
    // SAFETY: `value` is a live reference, and the size passed is its own size. Every
    // attribute used above takes a 4-byte value of the type given.
    unsafe {
        DwmSetWindowAttribute(
            window,
            attribute,
            (&raw const *value).cast(),
            size_of::<T>() as u32,
        )
    }
    .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_invalid_window_is_reported_not_fatal() {
        let style = WindowStyle {
            dark: true,
            material: Material::Mica,
            border: [0x3A, 0x31, 0x2C],
        };
        let applied = apply(0, style);
        assert!(!applied.dark && !applied.material && !applied.corners && !applied.border);
    }
}
