//! The window of Windows for choosing a file.

use std::path::PathBuf;

use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
    CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH,
};
use windows::core::{HSTRING, Result, w};

/// Asks for a picture, and calls `done` on a background thread. `None` if nothing was chosen.
pub fn pick_picture(title: String, done: impl FnOnce(Option<PathBuf>) + Send + 'static) {
    std::thread::spawn(move || {
        // SAFETY: balanced below, on the same thread, after everything from `ask` is gone.
        let entered =
            unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }
                .is_ok();
        let chosen = ask(&title).ok();
        if entered {
            // SAFETY: only after a successful CoInitializeEx.
            unsafe { CoUninitialize() };
        }
        done(chosen);
    });
}

/// An error also stands for a window that was closed.
fn ask(title: &str) -> Result<PathBuf> {
    let kinds = [COMDLG_FILTERSPEC {
        pszName: w!("Pictures"),
        pszSpec: w!(
            "*.jpg;*.jpeg;*.jfif;*.png;*.webp;*.bmp;*.gif;*.tif;*.tiff;*.heic;*.heif;*.avif"
        ),
    }];
    // SAFETY: plain COM calls on a thread that has entered COM. The path is copied before
    // its memory is given back.
    unsafe {
        let window: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        window.SetTitle(&HSTRING::from(title))?;
        window.SetFileTypes(&kinds)?;
        window.SetOptions(window.GetOptions()? | FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM)?;
        window.Show(None)?;
        let path = window.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let text = String::from_utf16_lossy(path.as_wide());
        CoTaskMemFree(Some(path.0.cast()));
        Ok(text.into())
    }
}
