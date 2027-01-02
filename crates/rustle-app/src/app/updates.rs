//! When to look for a new version of Rustle, and what the listener hears about it.

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::Instant;

use eframe::egui::ViewportCommand;

use super::App;
use crate::update::{self, Progress, Version};

/// The program file that updates replace. There is none in the demo and while developing.
pub(super) fn program(is_demo: bool) -> Option<PathBuf> {
    let program = std::env::current_exe().ok().filter(|_| !is_demo && !cfg!(debug_assertions))?;
    let is_build = program.components().any(|part| part.as_os_str() == "target");
    (!is_build).then_some(program)
}

impl App {
    /// Looks from time to time, if the listener has not switched that off.
    pub(super) fn keep_updated(&mut self) {
        if self.settings.updates && self.program.is_some() && self.is_due(self.look_at) {
            self.look_for_update();
        }
    }

    pub(super) fn look_for_update(&mut self) {
        if matches!(self.update, Progress::Looking | Progress::Loading(_)) {
            return;
        }
        self.look_at = Some(Instant::now() + update::LOOK_AGAIN);
        match &self.program {
            Some(program) => {
                self.update = Progress::Looking;
                // What waits for the next start already is not fetched once more.
                update::look(program.clone(), self.waiting_version.unwrap_or(Version::own()), self.post());
            }
            None => self.update = Progress::Newest,
        }
    }

    pub(super) fn updating(&mut self, progress: Progress) {
        self.update = match (progress, self.waiting_version) {
            (Progress::Ready(version), _) => {
                self.waiting_version = Some(version);
                self.say(format!("Rustle {version} is ready for the next start"));
                Progress::Ready(version)
            }
            // Whatever became of looking again, that one still waits.
            (Progress::Newest | Progress::Failed(_), Some(version)) => Progress::Ready(version),
            (progress, _) => progress,
        };
    }

    /// Closes the window like the listener would. `main` starts the program again afterwards.
    pub(super) fn restart(&mut self) {
        self.restarts.store(true, Ordering::Relaxed);
        self.post.ctx.send_viewport_cmd(ViewportCommand::Close);
    }
}
