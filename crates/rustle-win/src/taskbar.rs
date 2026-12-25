//! Playback buttons and progress on the taskbar button's thumbnail.

use std::cell::Cell;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Shell::{
    DefSubclassProc, ITaskbarList3, RemoveWindowSubclass, SetWindowSubclass, TBPF_NOPROGRESS,
    TBPF_NORMAL, TBPF_PAUSED, THB_FLAGS, THB_ICON, THB_TOOLTIP, THBF_ENABLED, THBN_CLICKED,
    THUMBBUTTON, TaskbarList,
};
use windows::Win32::UI::WindowsAndMessaging::{RegisterWindowMessageW, WM_COMMAND};
use windows::core::{Error, Result, w};

use crate::host::{Icon, IconImage, copy_wide};
use crate::identity::Com;
use crate::{EventSink, SystemEvent};

const SUBCLASS_ID: usize = 0x5253;
const PREVIOUS: u32 = 1;
const PLAY_PAUSE: u32 = 2;
const NEXT: u32 = 3;

/// Lives on the thread that owns the window, and must be dropped there.
pub struct Taskbar {
    window: HWND,
    // Before `_com`, so the taskbar object is released while COM is still running.
    state: Box<State>,
    _com: Com,
}

struct State {
    list: ITaskbarList3,
    sink: EventSink,
    /// Sent when the taskbar button appears, and again after Explorer restarts.
    button_created: u32,
    playing: Cell<bool>,
    previous: Icon,
    play: Icon,
    pause: Icon,
    next: Icon,
}

impl Taskbar {
    /// `window` is the raw `HWND` of a top-level window owned by this thread.
    pub fn attach(window: isize, icon_size: u32, color: [u8; 3], sink: EventSink) -> Result<Self> {
        let com = Com::enter();
        let window = HWND(window as _);
        let icon = |glyph| Icon::new(&draw(glyph, icon_size, color));
        // SAFETY: COM is running on this thread, and the message name is static.
        let (list, button_created) = unsafe {
            let list: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)?;
            list.HrInit()?;
            (list, RegisterWindowMessageW(w!("TaskbarButtonCreated")))
        };
        let state = Box::new(State {
            list,
            sink,
            button_created,
            playing: Cell::new(false),
            previous: icon(Glyph::Previous)?,
            play: icon(Glyph::Play)?,
            pause: icon(Glyph::Pause)?,
            next: icon(Glyph::Next)?,
        });
        // SAFETY: the box keeps `state` at a fixed address until `drop` has removed
        // the subclass again.
        let hooked = unsafe {
            SetWindowSubclass(
                window,
                Some(on_message),
                SUBCLASS_ID,
                &raw const *state as usize,
            )
        };
        if !hooked.as_bool() {
            return Err(Error::from_thread());
        }
        // The taskbar button may already exist, in which case no message will come.
        state.add_buttons(window);
        Ok(Self {
            window,
            state,
            _com: com,
        })
    }

    pub fn set_playing(&self, playing: bool) {
        if self.state.playing.replace(playing) != playing {
            // SAFETY: called on the owning thread. Fails harmlessly while there is no
            // taskbar button; the buttons are then added with the current state.
            let _ = unsafe {
                self.state
                    .list
                    .ThumbBarUpdateButtons(self.window, &self.state.buttons())
            };
        }
    }

    /// `None` hides the progress bar.
    pub fn set_progress(&self, fraction: Option<f32>) {
        let list = &self.state.list;
        // SAFETY: called on the owning thread, and failure only means no progress bar.
        unsafe {
            let Some(fraction) = fraction else {
                let _ = list.SetProgressState(self.window, TBPF_NOPROGRESS);
                return;
            };
            let state = if self.state.playing.get() {
                TBPF_NORMAL
            } else {
                TBPF_PAUSED
            };
            let done = (fraction.clamp(0.0, 1.0) * 1000.0) as u64;
            let _ = list.SetProgressState(self.window, state);
            let _ = list.SetProgressValue(self.window, done, 1000);
        }
    }
}

impl Drop for Taskbar {
    fn drop(&mut self) {
        // SAFETY: same thread, function and id as in `attach`.
        let _ = unsafe { RemoveWindowSubclass(self.window, Some(on_message), SUBCLASS_ID) };
    }
}

impl State {
    fn add_buttons(&self, window: HWND) {
        // SAFETY: runs on the thread that owns the window. Fails harmlessly if there is
        // no taskbar button yet.
        let _ = unsafe { self.list.ThumbBarAddButtons(window, &self.buttons()) };
    }

    fn buttons(&self) -> [THUMBBUTTON; 3] {
        let (icon, label) = if self.playing.get() {
            (&self.pause, "Pause")
        } else {
            (&self.play, "Play")
        };
        [
            button(PREVIOUS, &self.previous, "Previous"),
            button(PLAY_PAUSE, icon, label),
            button(NEXT, &self.next, "Next"),
        ]
    }
}

fn button(id: u32, icon: &Icon, label: &str) -> THUMBBUTTON {
    let mut button = THUMBBUTTON {
        dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
        iId: id,
        hIcon: icon.0,
        dwFlags: THBF_ENABLED,
        ..Default::default()
    };
    copy_wide(&mut button.szTip, label);
    button
}

fn clicked(wparam: WPARAM) -> Option<SystemEvent> {
    if (wparam.0 >> 16) as u32 & 0xFFFF != THBN_CLICKED {
        return None;
    }
    match wparam.0 as u32 & 0xFFFF {
        PREVIOUS => Some(SystemEvent::Previous),
        PLAY_PAUSE => Some(SystemEvent::PlayPause),
        NEXT => Some(SystemEvent::Next),
        _ => None,
    }
}

unsafe extern "system" fn on_message(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    state: usize,
) -> LRESULT {
    // SAFETY: `state` is the pointer given to SetWindowSubclass, valid until `drop`.
    let state = unsafe { &*(state as *const State) };
    if message == state.button_created {
        state.add_buttons(window);
    } else if message == WM_COMMAND
        && let Some(event) = clicked(wparam)
    {
        (state.sink)(event);
        return LRESULT(0);
    }
    // SAFETY: passes the untouched message on, as a subclass has to.
    unsafe { DefSubclassProc(window, message, wparam, lparam) }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Glyph {
    Previous,
    Play,
    Pause,
    Next,
}

impl Glyph {
    /// Whether a point of the unit square, with y pointing down, is part of the shape.
    fn covers(self, x: f32, y: f32) -> bool {
        // A triangle that points right, `half` as tall as it is above its centre line.
        let wedge = |left: f32, tip: f32, half: f32| {
            (left..=tip).contains(&x) && (y - 0.5).abs() <= half * (tip - x) / (tip - left)
        };
        let bar = |left: f32, right: f32| (left..=right).contains(&x) && (0.2..=0.8).contains(&y);
        match self {
            Self::Play => wedge(0.28, 0.82, 0.33),
            Self::Pause => bar(0.25, 0.42) || bar(0.58, 0.75),
            Self::Next => wedge(0.2, 0.68, 0.3) || bar(0.69, 0.8),
            Self::Previous => Self::Next.covers(1.0 - x, y),
        }
    }
}

fn draw(glyph: Glyph, size: u32, [r, g, b]: [u8; 3]) -> IconImage {
    /// Samples per pixel along each side, for smooth edges.
    const SAMPLES: u32 = 4;
    let step = 1.0 / (size * SAMPLES) as f32;
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let hits = (0..SAMPLES * SAMPLES)
                .filter(|i| {
                    let sub_x = (x * SAMPLES + i % SAMPLES) as f32 + 0.5;
                    let sub_y = (y * SAMPLES + i / SAMPLES) as f32 + 0.5;
                    glyph.covers(sub_x * step, sub_y * step)
                })
                .count() as u32;
            rgba.extend([r, g, b, (hits * 255 / (SAMPLES * SAMPLES)) as u8]);
        }
    }
    IconImage { size, rgba }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alpha(image: &IconImage, x: u32, y: u32) -> u8 {
        image.rgba[((y * image.size + x) * 4 + 3) as usize]
    }

    #[test]
    fn glyphs_are_visible_and_leave_a_margin() {
        for glyph in [Glyph::Previous, Glyph::Play, Glyph::Pause, Glyph::Next] {
            let image = draw(glyph, 20, [255; 3]);
            let covered = image
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[3] > 127)
                .count();
            assert!(
                (60..240).contains(&covered),
                "{glyph:?} covers {covered} of 400 pixels"
            );
            for i in 0..20 {
                let edge = [(i, 0), (i, 19), (0, i), (19, i)];
                assert!(
                    edge.iter().all(|&(x, y)| alpha(&image, x, y) == 0),
                    "{glyph:?}"
                );
            }
            assert!(Icon::new(&image).is_ok());
        }
    }

    #[test]
    fn previous_mirrors_next() {
        let (next, previous) = (
            draw(Glyph::Next, 20, [0; 3]),
            draw(Glyph::Previous, 20, [0; 3]),
        );
        for y in 0..20 {
            for x in 0..20 {
                assert_eq!(alpha(&next, x, y), alpha(&previous, 19 - x, y));
            }
        }
    }

    #[test]
    fn only_our_own_buttons_are_handled() {
        let click = |id: u32| WPARAM((THBN_CLICKED << 16 | id) as usize);
        assert_eq!(clicked(click(PREVIOUS)), Some(SystemEvent::Previous));
        assert_eq!(clicked(click(PLAY_PAUSE)), Some(SystemEvent::PlayPause));
        assert_eq!(clicked(click(NEXT)), Some(SystemEvent::Next));
        assert_eq!(clicked(click(99)), None);
        assert_eq!(clicked(WPARAM(PLAY_PAUSE as usize)), None);
    }
}
