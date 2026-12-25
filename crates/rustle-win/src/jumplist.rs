//! Tasks in the menu that opens on a right click on the taskbar button.

use std::path::Path;

use windows::Win32::Storage::EnhancedStorage::PKEY_Title;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Shell::Common::{IObjectArray, IObjectCollection};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{
    DestinationList, EnumerableObjectCollection, ICustomDestinationList, IShellLinkW, ShellLink,
};
use windows::core::{HSTRING, Interface, Result};

use crate::identity::Com;

#[derive(Debug, Clone, Copy)]
pub struct Task<'a> {
    pub title: &'a str,
    pub description: &'a str,
    /// Rustle is started with these. A running copy receives them as
    /// [`crate::SystemEvent::Launched`].
    pub arguments: &'a str,
}

pub fn set(app_id: &str, exe: &Path, tasks: &[Task<'_>]) -> Result<()> {
    let _com = Com::enter();
    // SAFETY: COM is running on this thread, and all pointers outlive their calls.
    unsafe {
        let list: ICustomDestinationList =
            CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)?;
        list.SetAppID(&HSTRING::from(app_id))?;
        let mut slots = 0;
        let _removed: IObjectArray = list.BeginList(&mut slots)?;
        let items: IObjectCollection =
            CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)?;
        for task in tasks {
            items.AddObject(&link(exe, task)?)?;
        }
        list.AddUserTasks(&items)?;
        list.CommitList()
    }
}

pub fn clear(app_id: &str) -> Result<()> {
    let _com = Com::enter();
    // SAFETY: COM is running on this thread.
    unsafe {
        let list: ICustomDestinationList =
            CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)?;
        list.DeleteList(&HSTRING::from(app_id))
    }
}

fn link(exe: &Path, task: &Task<'_>) -> Result<IShellLinkW> {
    let exe = HSTRING::from(exe);
    // SAFETY: only called by `set`, while COM is running on this thread.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&exe)?;
        link.SetArguments(&HSTRING::from(task.arguments))?;
        link.SetDescription(&HSTRING::from(task.description))?;
        link.SetIconLocation(&exe, 0)?;
        // The visible name of a task is a property, not part of the link itself.
        let properties: IPropertyStore = link.cast()?;
        properties.SetValue(&PKEY_Title, &PROPVARIANT::from(task.title))?;
        properties.Commit()?;
        Ok(link)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_can_be_written_and_removed() {
        let app_id = format!("RustleTest.JumpList.{}", std::process::id());
        let exe = std::env::current_exe().unwrap();
        let tasks = [
            Task {
                title: "Play or pause",
                description: "Toggle playback",
                arguments: "--toggle",
            },
            Task {
                title: "Start DJ",
                description: "Let the DJ choose",
                arguments: "--dj",
            },
        ];
        set(&app_id, &exe, &tasks).unwrap();
        clear(&app_id).unwrap();
    }
}
