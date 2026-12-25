//! "Start with Windows", through the current user's Run key. Needs no admin rights
//! and shows up under Startup apps in Task Manager, where it can also be turned off.

use std::path::Path;

use windows::core::Result;

use crate::registry;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE_NAME: &str = "Rustle";

/// Starts `exe` minimised when the user signs in.
pub fn enable(exe: &Path) -> Result<()> {
    registry::write_text(RUN_KEY, VALUE_NAME, &command_line(exe))
}

pub fn disable() -> Result<()> {
    registry::remove(RUN_KEY, VALUE_NAME)
}

/// True only if Windows would start this exact program. An entry left behind by a
/// copy in another folder counts as off, so switching it on repairs it.
pub fn is_enabled(exe: &Path) -> Result<bool> {
    let current = registry::read_text(RUN_KEY, VALUE_NAME)?;
    Ok(current.is_some_and(|command| command.eq_ignore_ascii_case(&command_line(exe))))
}

/// Quoted, because Windows would otherwise split a path at its first space.
fn command_line(exe: &Path) -> String {
    format!("\"{}\" --minimized", exe.display())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_paths_with_spaces() {
        assert_eq!(
            command_line(Path::new(r"C:\A B\r.exe")),
            r#""C:\A B\r.exe" --minimized"#
        );
    }
}
