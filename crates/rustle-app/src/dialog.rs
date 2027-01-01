//! Questions that need an answer before something changes in the library.

use eframe::egui::{self, Align2, Id, Key, Rect, Role, Sense, Stroke, StrokeKind, TextEdit, Ui, WidgetInfo, vec2};
use rustle_core::Uri;
use rustle_spotify::Change;

use crate::anim;
use crate::app::{Action, App};
use crate::settings::choice;
use crate::theme::{self as t, bold, line, regular};
use crate::ui::{Actions, text_button};

/// Spotify cuts longer names off.
const LONGEST_NAME: usize = 100;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dialog {
    Create { name: String, songs: Vec<Uri>, private: bool },
    Rename { playlist: Uri, name: String },
    Delete { playlist: Uri, name: String },
    Twice { playlist: Uri, name: String, songs: Vec<Uri> },
}

/// A name in a sentence that still has to fit into the window.
fn short(name: &str) -> String {
    const MOST: usize = 60;
    if name.chars().count() <= MOST {
        return name.into();
    }
    name.chars().take(MOST - 1).chain(['\u{2026}']).collect()
}

impl Dialog {
    pub fn create(songs: Vec<Uri>) -> Self {
        Self::Create { name: String::new(), songs, private: false }
    }

    fn words(&self) -> (&str, String, &str) {
        match self {
            Self::Create { songs, .. } if songs.is_empty() => ("New playlist", String::new(), "Create"),
            Self::Create { .. } => ("New playlist with this song", String::new(), "Create"),
            Self::Rename { .. } => ("Rename playlist", String::new(), "Rename"),
            Self::Delete { name, .. } => {
                let about = format!("\"{}\" disappears from all your devices.", short(name));
                ("Delete this playlist?", about, "Delete")
            }
            Self::Twice { name, .. } => {
                ("Already in this playlist", format!("\"{}\" has this song already.", short(name)), "Add again")
            }
        }
    }

    fn name(&mut self) -> Option<&mut String> {
        match self {
            Self::Create { name, .. } | Self::Rename { name, .. } => Some(name),
            Self::Delete { .. } | Self::Twice { .. } => None,
        }
    }

    fn change(self) -> Change {
        match self {
            Self::Create { name, songs, private } => Change::Create { name: name.trim().into(), songs, private },
            Self::Rename { playlist, name } => Change::Rename { playlist, name: name.trim().into() },
            Self::Delete { playlist, .. } => Change::Keep { playlist, keep: false },
            Self::Twice { playlist, songs, .. } => Change::Add { playlist, songs, twice: true },
        }
    }
}

/// A window above everything else, which jumps up from below when it opens.
pub fn window<T>(app: &App, ui: &Ui, name: &str, content: impl FnOnce(&mut Ui) -> T) -> egui::ModalResponse<T> {
    let frame = egui::Frame::NONE
        .fill(t::MENU)
        .stroke(Stroke::new(1.0, t::HOVER))
        .corner_radius(18)
        .shadow(ui.style().visuals.popup_shadow);
    let id = Id::unique(name);
    let since = anim::appeared(ui, id.with("open"));
    let bounce = if app.reduced { 1.0 } else { anim::spring(since * 1.4) };
    if !app.reduced && since < 0.9 {
        ui.ctx().request_repaint();
    }
    let area = egui::Modal::default_area(id).anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 120.0 * (1.0 - bounce)));
    egui::Modal::new(id).area(area).frame(frame).show(ui.ctx(), content)
}

/// A button that does nothing yet.
pub fn idle_button(ui: &Ui, place: Rect, label: &str) {
    ui.painter().rect_filled(place, 10.0, t::ACTIVE);
    line(ui.painter(), place.center(), Align2::CENTER_CENTER, label, bold(14.0), t::MUTED, place.width() - 16.0);
    ui.interact(place, ui.scope_id().with("not yet"), Sense::hover())
        .widget_info(|| WidgetInfo::labeled(Role::Button, false, label));
}

pub fn draw(app: &mut App, ui: &Ui, out: &mut Actions) {
    let Some(mut dialog) = app.dialog.take() else { return };
    let modal = window(app, ui, "dialog", |ui| ask(app, ui, &mut dialog));
    let closed = modal.should_close();
    match modal.inner {
        Some(true) => out.push(Action::Change(dialog.change())),
        Some(false) => {}
        None if closed => {}
        None => app.dialog = Some(dialog),
    }
}

/// `true` to go ahead, `false` to leave it.
fn ask(app: &App, ui: &mut Ui, dialog: &mut Dialog) -> Option<bool> {
    // Who can see a playlist is decided before it exists.
    let more = if matches!(dialog, Dialog::Create { .. }) { 80.0 } else { 0.0 };
    let (_, rect) = ui.allocate_space(vec2(400.0, 176.0 + more));
    let (title, about, yes) = dialog.words();
    let (title, yes) = (title.to_owned(), yes.to_owned());
    let at = rect.min + vec2(24.0, 34.0);
    line(ui.painter(), at, Align2::LEFT_CENTER, &title, bold(19.0), t::TEXT, 352.0);
    // On more lines if it has to be. What is about to happen must never be cut off.
    let about = ui.painter().layout(about, regular(14.0), t::SECOND, 352.0);
    ui.painter().galley(at + vec2(0.0, 25.0), about, t::SECOND);
    let mut ready = true;
    let mut entered = false;
    if let Some(name) = dialog.name() {
        let place = Rect::from_min_size(rect.min + vec2(24.0, 58.0), vec2(352.0, 42.0));
        ui.painter().rect_filled(place, 10.0, t::WINDOW);
        ui.painter().rect_stroke(place, 10.0, Stroke::new(1.5, t::COPPER), StrokeKind::Inside);
        let edit = TextEdit::singleline(name)
            .id(Id::unique("dialog name"))
            .frame(egui::Frame::NONE)
            .font(regular(15.0))
            .char_limit(LONGEST_NAME)
            .align(Align2::LEFT_CENTER)
            .hint_text(egui::RichText::new("Name").color(t::MUTED));
        let response = ui.put(place.shrink2(vec2(14.0, 0.0)), edit);
        entered = response.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
        // The keyboard starts here, and comes back after a click on something else.
        let is_new = anim::appeared(ui, Id::unique("dialog name first")) <= 0.0;
        if !response.has_focus() && !entered && (is_new || ui.memory(|memory| memory.focused().is_none())) {
            response.request_focus();
        }
        ready = !name.trim().is_empty();
    }
    if let Dialog::Create { private, .. } = dialog {
        let bar = Rect::from_min_size(rect.min + vec2(24.0, 114.0), vec2(352.0, 38.0));
        if let Some(chosen) = choice(app, ui, bar, "playlist", &["Public", "Private"], usize::from(*private)) {
            *private = chosen == 1;
        }
        let about =
            if *private { "Only you, and people you invited in Spotify." } else { "Everyone who has the link." };
        let at = bar.left_bottom() + vec2(2.0, 18.0);
        line(ui.painter(), at, Align2::LEFT_CENTER, about, regular(13.0), t::SECOND, 350.0);
    }
    let button = |x: f32| Rect::from_min_size(rect.min + vec2(x, 118.0 + more), vec2(112.0, 38.0));
    if text_button(ui, button(140.0), "Cancel", false, 1.0) {
        return Some(false);
    }
    if !ready {
        // Shown, but nothing happens without a name.
        idle_button(ui, button(264.0), &yes);
        return None;
    }
    (text_button(ui, button(264.0), &yes, true, 1.0) || entered).then_some(true)
}
