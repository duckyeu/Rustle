//! Puts the app's mark into `rustle.exe`, so that Windows can show it while Rustle is not running.

use std::error::Error;
use std::path::Path;

/// What Windows asks for: 16 in lists, 24 in the taskbar, 32 and 48 in folders and 256 in large
/// views, and the same at 125, 150 and 200 percent. A size that is missing would be blurred.
const SIZES: [u32; 12] = [16, 20, 24, 30, 32, 36, 40, 48, 64, 96, 128, 256];

fn main() -> Result<(), Box<dyn Error>> {
    // Without this, every change to the app would draw the icon again.
    println!("cargo::rerun-if-changed=build.rs");
    let file = Path::new(&std::env::var("OUT_DIR")?).join("rustle.res");
    std::fs::write(&file, rustle_mark::resource(&SIZES))?;
    println!("cargo::rustc-link-arg-bins={}", file.display());
    Ok(())
}
