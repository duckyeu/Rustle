//! The window for choosing a picture of oneself: one of Rustle's own, or a photo from this
//! PC. Nothing changes before the listener says so.

use std::f32::consts::{FRAC_PI_2, TAU};
use std::path::PathBuf;
use std::time::Instant;

use eframe::egui::epaint::RectShape;
use eframe::egui::{
    self, Align2, Color32, ColorImage, CornerRadius, CursorIcon, EventFilter, Id, Key, Mesh, Pos2, Rect, Role, Sense,
    Shape, Stroke, Ui, Vec2, WidgetInfo, pos2, vec2,
};
use rustle_avatars::{FIGURES, PALETTES};
use rustle_spotify::Cover;

use crate::anim;
use crate::app::{Action, App, Msg, Portrait, Post};
use crate::art::Art;
use crate::dialog::{idle_button, window};
use crate::figures::{self, Colors, Sheet};
use crate::profile;
use crate::theme::{self as t, Icon, bold, line, regular};
use crate::ui::{Actions, icon_button, portrait, press, slider, text_button};

const WIDE: f32 = 706.0;
const TALL: f32 = 494.0;
const PAD: f32 = 28.0;
/// The picture as it will be.
const FACE: f32 = 208.0;
const ICON: f32 = 58.0;
const STEP: f32 = 70.0;
const COLUMNS: usize = 6;
/// Where the icons begin.
const RIGHT: f32 = WIDE - PAD - STEP * (COLUMNS - 1) as f32 - ICON;
const TOP: f32 = 92.0;
/// A photo can be magnified this much, as long as so many pixels are left on each side.
const CLOSEST: f32 = 5.0;
const FEWEST: f32 = 160.0;

/// What stands in the large circle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// The picture that the listener has already.
    Now,
    Figure(usize),
    Photo,
    /// No picture, only the first letter of the name.
    Letter,
}

pub struct Chooser {
    pub look: Look,
    /// One palette for all figures. `None` leaves each its own.
    palette: Option<usize>,
    pub photo: Option<Photo>,
    small: Option<(Sheet, Instant)>,
    /// The chosen figure once more, for the large circle.
    large: Option<(usize, Sheet)>,
    asked: Option<usize>,
    /// Since when a file is being opened, or turned.
    pub reading: Option<Instant>,
    /// The picture is being made.
    pub busy: bool,
    trouble: Option<&'static str>,
    /// Where the large circle was on the last frame.
    pub place: Option<Rect>,
}

/// A picture from this PC, and the square part of it that was chosen.
#[derive(Clone)]
pub struct Photo {
    picture: Cover,
    art: Art,
    /// The middle of the part, in pixels.
    middle: Vec2,
    /// How much smaller the part is than it could be.
    zoom: f32,
    turned_at: Option<Instant>,
}

impl Photo {
    /// Takes a moment, so not for the thread that draws.
    pub fn new(ctx: &egui::Context, picture: Cover) -> Self {
        let size = [picture.width as usize, picture.height as usize];
        let pixels = ColorImage::from_rgba_unmultiplied(size, &picture.rgba);
        let art = Art::with_all_sizes(ctx, "photo", pixels);
        Self { picture, middle: art.size() / 2.0, art, zoom: 1.0, turned_at: None }
    }

    /// The same part of the photo, turned to the right by a quarter. Takes a moment as well.
    pub fn turned(&self, ctx: &egui::Context) -> Self {
        let middle = vec2(self.size().y - self.middle.y, self.middle.x);
        Self { middle, zoom: self.zoom, turned_at: Some(Instant::now()), ..Self::new(ctx, self.picture.turned()) }
    }

    /// How far it still has to turn on screen.
    fn angle(&self, ui: &Ui, reduced: bool) -> f32 {
        let part = self.turned_at.map_or(1.0, |at| at.elapsed().as_secs_f32() / 0.32);
        if part >= 1.0 || reduced {
            return 0.0;
        }
        ui.ctx().request_repaint();
        (anim::ease_out(part) - 1.0) * FRAC_PI_2
    }

    fn size(&self) -> Vec2 {
        vec2(self.picture.width as f32, self.picture.height as f32)
    }

    fn side(&self) -> f32 {
        self.size().min_elem() / self.zoom
    }

    fn closest(&self) -> f32 {
        (self.size().min_elem() / FEWEST).clamp(1.0, CLOSEST)
    }

    /// The part never leaves the picture.
    fn settle(&mut self) {
        let half = Vec2::splat(self.side() / 2.0);
        self.middle = self.middle.min(self.size() - half).max(half);
    }

    /// Moves the part, counted in its own sides.
    fn shift(&mut self, by: Vec2) {
        self.middle += by * self.side();
        self.settle();
    }

    /// Changes the size of the part. A place in it stays where it is, counted in sides from
    /// the middle.
    fn zoom_to(&mut self, zoom: f32, around: Vec2) {
        let before = self.side();
        self.zoom = zoom.clamp(1.0, self.closest());
        self.middle += around * (before - self.side());
        self.settle();
    }

    /// The part in the texture, from 0 to 1.
    pub fn part(&self) -> Rect {
        let (half, size) = (Vec2::splat(self.side() / 2.0), self.size());
        Rect::from_min_max(((self.middle - half) / size).to_pos2(), ((self.middle + half) / size).to_pos2())
    }

    /// The chosen part, with round corners.
    fn shape(&self, ui: &Ui, rect: Rect, radius: u8, opacity: f32) -> RectShape {
        let texture = self.art.at(rect.width() / self.side() * ui.ctx().pixels_per_point());
        RectShape::filled(rect, CornerRadius::same(radius), Color32::WHITE.gamma_multiply(opacity))
            .with_texture(texture.id(), self.part())
    }

    fn paint(&self, app: &App, ui: &Ui, rect: Rect) {
        let shape = self.shape(ui, rect, (rect.width() / 2.0) as u8, 1.0);
        ui.painter().add(shape.with_angle(self.angle(ui, app.reduced)));
    }

    fn portrait(&self) -> Portrait {
        let corner = self.middle - Vec2::splat(self.side() / 2.0);
        Portrait::Photo { photo: self.picture.clone(), left: corner.x, top: corner.y, side: self.side() }
    }
}

/// Draws figures on a thread of its own: all of them small, or one of them large.
fn draw_sheet(post: &Post, figure: Option<usize>) {
    let post = post.clone();
    std::thread::spawn(move || {
        let ctx = post.context();
        let (figures, side) = figure.map_or((0..FIGURES.len(), ICON + 5.0), |i| (i..i + 1, FACE));
        let sheet = Sheet::new(ctx, figures, (side * ctx.pixels_per_point()).ceil() as usize);
        post.send(Msg::Sheet(figure, sheet));
    });
}

/// A file that was dropped on the window just now.
pub fn dropped(ui: &Ui) -> Option<PathBuf> {
    ui.input(|input| input.raw.dropped_files.first().map(|file| file.path().to_owned()))
}

/// Says that a file may be dropped, while one is above the window.
pub fn invite_file(ui: &Ui, circle: Rect) {
    if ui.input(|input| input.raw.hovered_files.is_empty()) {
        return;
    }
    let (p, radius) = (ui.painter(), circle.width() / 2.0);
    p.circle_filled(circle.center(), radius, Color32::from_black_alpha(170));
    anim::orbit(ui, circle.center(), radius + 5.0, t::COPPER);
    t::icon(p, Icon::Picture, circle.center() - vec2(0.0, 12.0), 34.0, t::APRICOT);
    let below = circle.center() + vec2(0.0, 22.0);
    line(p, below, Align2::CENTER_CENTER, "Drop it here", bold(14.0), t::TEXT, circle.width());
}

/// What the row of dots offers: every figure in its own colors, and then the palettes.
fn dots() -> impl Iterator<Item = (Option<usize>, &'static str)> {
    let palettes = PALETTES.iter().enumerate().map(|(i, palette)| (Some(i), palette.name));
    std::iter::once((None, "Mixed colors")).chain(palettes)
}

pub fn draw(app: &mut App, ui: &Ui, out: &mut Actions) {
    let Some(mut chooser) = app.chooser.take() else { return };
    let shown = window(app, ui, "chooser", |ui| chooser.show(app, ui, out));
    if shown.inner && !shown.should_close() {
        app.chooser = Some(chooser);
    }
}

impl Chooser {
    pub fn open(post: &Post) -> Self {
        draw_sheet(post, None);
        Self {
            look: Look::Now,
            palette: None,
            photo: None,
            small: None,
            large: None,
            asked: None,
            reading: None,
            busy: false,
            trouble: None,
            place: None,
        }
    }

    /// Whether the ready-made pictures are there to choose from.
    #[cfg(test)]
    pub fn is_drawn(&self) -> bool {
        self.small.is_some()
    }

    pub fn take_sheet(&mut self, figure: Option<usize>, sheet: Sheet) {
        match figure {
            None => self.small = Some((sheet, Instant::now())),
            // Another one may have been chosen since.
            Some(figure) if self.asked == Some(figure) => self.large = Some((figure, sheet)),
            Some(_) => {}
        }
    }

    pub fn take_photo(&mut self, photo: Option<Photo>) {
        self.reading = None;
        match photo {
            Some(photo) => (self.look, self.photo, self.trouble) = (Look::Photo, Some(photo), None),
            None => self.fail("Rustle cannot read this file. JPEG and PNG always work."),
        }
    }

    pub fn fail(&mut self, trouble: &'static str) {
        (self.busy, self.trouble) = (false, Some(trouble));
    }

    fn colors(&self, ui: &Ui, reduced: bool) -> Vec<Colors> {
        let palette = |i: usize| self.palette.unwrap_or(FIGURES[i].palette);
        let delay = |i: usize| 0.018 * (i % COLUMNS + i / COLUMNS) as f32;
        (0..FIGURES.len()).map(|i| figures::glide(ui, i, palette(i), delay(i), reduced)).collect()
    }

    /// Whether the window stays open.
    fn show(&mut self, app: &App, ui: &mut Ui, out: &mut Actions) -> bool {
        let (_, rect) = ui.allocate_space(vec2(WIDE, TALL));
        if let Some(file) = dropped(ui) {
            out.push(Action::Photo(file));
        }
        let at = rect.min + vec2(PAD, 36.0);
        line(ui.painter(), at, Align2::LEFT_CENTER, "Your picture", bold(21.0), t::TEXT, 400.0);
        let (about, color) = match self.trouble {
            Some(trouble) => (trouble, t::DANGER),
            None if self.look == Look::Photo => {
                ("Everyone on Spotify can see it, so choose a photo that is yours to show.", t::SECOND)
            }
            None => ("Everyone on Spotify can see it. It changes when you press the button below.", t::SECOND),
        };
        line(ui.painter(), at + vec2(0.0, 26.0), Align2::LEFT_CENTER, about, regular(13.0), color, 580.0);
        if icon_button(ui, rect.right_top() + vec2(-34.0, 36.0), 13.0, Icon::Close, "Close", false) {
            return false;
        }

        let colors = self.colors(ui, app.reduced);
        let face = Rect::from_min_size(rect.min + vec2(PAD, TOP), Vec2::splat(FACE));
        self.large_face(app, ui, face, &colors, out);
        self.about(app, ui, Rect::from_min_size(face.left_bottom() + vec2(0.0, 16.0), vec2(FACE, 36.0)), &colors, out);
        let below = Rect::from_min_size(face.left_bottom() + vec2(0.0, 66.0), vec2(FACE, 38.0));
        self.file(app, ui, below, out);
        self.icons(app, ui, rect.min + vec2(RIGHT, TOP), &colors);
        self.dots(app, ui, pos2(rect.left() + RIGHT, below.center().y));
        self.place = Some(face);

        let button = |right: f32, wide: f32| {
            Rect::from_min_max(rect.max - vec2(right + wide, 24.0 + 38.0), rect.max - vec2(right, 24.0))
        };
        let has_picture = app.profile.as_ref().is_some_and(|profile| !profile.images.is_empty());
        if has_picture && self.look != Look::Letter && without(app, ui, rect.left_bottom() + vec2(PAD, -43.0), out) {
            (self.look, self.trouble) = (Look::Letter, None);
        }
        if text_button(ui, button(PAD + 168.0, 104.0), "Cancel", false, 1.0) {
            return false;
        }
        let chosen = match self.look {
            Look::Now => None,
            Look::Figure(figure) => {
                let palette = self.palette.unwrap_or(FIGURES[figure].palette);
                Some(Some(Portrait::Figure { figure, palette }))
            }
            Look::Photo => self.photo.as_ref().map(|photo| Some(photo.portrait())),
            Look::Letter => Some(None),
        };
        let label = match self.look {
            _ if self.busy => "One moment ...",
            Look::Letter => "Remove my picture",
            _ => "Use this picture",
        };
        match chosen.filter(|_| !self.busy && self.reading.is_none()) {
            None => idle_button(ui, button(PAD, 156.0), label),
            Some(portrait) => {
                if text_button(ui, button(PAD, 156.0), label, true, 1.0) {
                    out.push(Action::Face(portrait));
                }
            }
        }
        true
    }

    /// Paints what was chosen, at any size.
    fn paint(&self, app: &App, ui: &Ui, rect: Rect, colors: &[Colors], out: &mut Actions) {
        let p = ui.painter();
        match (self.look, &self.photo) {
            (Look::Figure(i), _) => match (&self.large, &self.small) {
                (Some((drawn, sheet)), _) if *drawn == i && rect.width() > 2.0 * ICON => {
                    sheet.paint(p, rect, 0, colors[i]);
                }
                (_, Some((sheet, _))) => sheet.paint(p, rect, i, colors[i]),
                _ => {}
            },
            (Look::Photo, Some(photo)) => photo.paint(app, ui, rect),
            (Look::Letter, _) => letter(app, ui, rect, out),
            (Look::Now | Look::Photo, _) => profile::face(app, ui, rect, out),
        }
    }

    fn large_face(&mut self, app: &App, ui: &Ui, face: Rect, colors: &[Colors], out: &mut Actions) {
        // Something new jumps in, with a ripple in its color.
        let id = Id::unique("large face");
        let state = match self.look {
            Look::Now => 0,
            Look::Letter => 1,
            Look::Photo => 2,
            Look::Figure(i) => 3 + i as u32,
        };
        let part = anim::reaction(ui, id, false, state);
        let size = FACE * (1.0 - 0.10 * (1.0 - part) * (part * 9.0).cos());
        let round = Rect::from_center_size(face.center(), Vec2::splat(size));
        let light = match self.look {
            Look::Figure(i) => colors[i].ground(),
            _ => profile::color(app, ui, FACE),
        };
        anim::glow(ui.painter(), face.center(), FACE * 0.70, light.gamma_multiply(0.42));
        anim::ripple(ui, round, size / 2.0, 20.0, light, part);
        let photo = self.photo.as_mut().filter(|_| self.look == Look::Photo);
        if let Some(photo) = photo {
            move_photo(photo, app, ui, face);
        }
        self.paint(app, ui, round, colors, out);
        if let Some(since) = self.reading {
            // Most of the time it is over before anybody could read a sign.
            if since.elapsed().as_secs_f32() > 0.2 {
                ui.painter().circle_filled(face.center(), size / 2.0, Color32::from_black_alpha(150));
                anim::orbit(ui, face.center(), 26.0, t::COPPER);
            }
            ui.ctx().request_repaint();
        }
        invite_file(ui, round);
    }

    /// The small picture, as it stands in lists, with what there is to say or do.
    fn about(&mut self, app: &App, ui: &Ui, row: Rect, colors: &[Colors], out: &mut Actions) {
        let small = Rect::from_center_size(row.left_center() + vec2(17.0, 0.0), Vec2::splat(34.0));
        self.paint(app, ui, small, colors, out);
        let at = small.right_center() + vec2(12.0, 0.0);
        let width = row.right() - at.x;
        let words = |title: &str, about: &str| {
            line(ui.painter(), at - vec2(0.0, 9.0), Align2::LEFT_CENTER, title, bold(14.0), t::TEXT, width);
            line(ui.painter(), at + vec2(0.0, 9.0), Align2::LEFT_CENTER, about, regular(12.5), t::MUTED, width);
        };
        let has_picture = app.profile.as_ref().is_some_and(|profile| !profile.images.is_empty());
        let photo = match (self.look, &mut self.photo) {
            (Look::Photo, Some(photo)) => photo,
            (Look::Figure(i), _) => {
                return words(FIGURES[i].name, PALETTES[self.palette.unwrap_or(FIGURES[i].palette)].name);
            }
            (Look::Letter, _) => return words("Only your letter", "Like without a picture"),
            _ if has_picture => return words("Your picture now", "Pick an icon or a photo"),
            _ => return words("No picture yet", "Pick an icon or a photo"),
        };
        line(
            ui.painter(),
            at - vec2(0.0, 9.0),
            Align2::LEFT_CENTER,
            "Drag and zoom",
            bold(14.0),
            t::TEXT,
            width - 30.0,
        );
        let most = photo.closest().ln();
        let bar = Rect::from_min_size(at + vec2(2.0, 7.0), vec2(width - 42.0, 4.0));
        if most > 0.01
            && let Some((part, _)) = slider(ui, bar, "Zoom", photo.zoom.ln() / most)
        {
            photo.zoom_to((part * most).exp(), Vec2::ZERO);
        }
        if icon_button(ui, pos2(row.right() - 13.0, at.y), 15.0, Icon::Turn, "Turn the photo", false) {
            out.push(Action::TurnPhoto);
        }
    }

    /// The way to a photo, and back to it after a look at the icons.
    fn file(&mut self, app: &App, ui: &Ui, place: Rect, out: &mut Actions) {
        let aside = self.photo.as_ref().filter(|_| self.look != Look::Photo);
        let shown = ui.ctx().animate_bool_responsive(Id::unique("photo aside"), aside.is_some());
        if let Some(photo) = aside {
            let small = Rect::from_min_size(place.min, Vec2::splat(place.height()));
            let response = press(ui, small, "photo", "Back to your photo", small.width() / 2.0);
            let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), response.hovered());
            photo.paint(app, ui, small.scale_from_center(0.6 + 0.34 * shown + 0.06 * lit));
            if response.on_hover_text("Back to your photo").clicked() {
                (self.look, self.trouble) = (Look::Photo, None);
            }
        }
        let label = if self.photo.is_some() { "Another photo ..." } else { "Photo from this PC ..." };
        if text_button(ui, place.with_min_x(place.left() + 48.0 * shown), label, false, 1.0) {
            out.push(Action::PickPhoto);
        }
    }

    fn icons(&mut self, app: &App, ui: &mut Ui, corner: Pos2, colors: &[Colors]) {
        let ready = self.small.as_ref().map(|(_, at)| at.elapsed().as_secs_f32());
        let center =
            |i: usize| corner + Vec2::splat(ICON / 2.0) + STEP * vec2((i % COLUMNS) as f32, (i / COLUMNS) as f32);
        for (i, figure) in FIGURES.iter().enumerate() {
            let place = Rect::from_center_size(center(i), Vec2::splat(ICON));
            let response = press(ui, place, ("figure", i), figure.name, ICON / 2.0);
            let Some((sheet, _)) = &self.small else {
                anim::waiting(ui.painter(), place, ICON / 2.0, ui.input(|input| input.time));
                ui.ctx().request_repaint();
                continue;
            };
            // They jump up one after the other, from the upper left corner.
            let since = ready.unwrap_or(0.0) - 0.022 * (i % COLUMNS + i / COLUMNS) as f32;
            let come = if app.reduced { 1.0 } else { anim::spring(since * 1.7).max(0.0) };
            if since < 1.0 && !app.reduced {
                ui.ctx().request_repaint();
            }
            let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), response.hovered());
            let down = if response.is_pointer_button_down_on() { 5.0 } else { 0.0 };
            let size = ICON * come + 5.0 * lit - down;
            if size > 2.0 {
                sheet.paint(ui.painter(), Rect::from_center_size(place.center(), Vec2::splat(size)), i, colors[i]);
            }
            if response.clicked() {
                (self.look, self.trouble) = (Look::Figure(i), None);
                if self.asked.replace(i) != Some(i) {
                    draw_sheet(&app.post(), Some(i));
                }
            }
        }
        if let Look::Figure(i) = self.look {
            ring(app, ui, "chosen figure", corner, center(i), ICON / 2.0 + 4.0);
        }
    }

    fn dots(&mut self, app: &App, ui: &Ui, left: Pos2) {
        const RADIUS: f32 = 12.0;
        let step = (WIDE - PAD - RIGHT - 2.0 * RADIUS) / PALETTES.len() as f32;
        let center = |i: usize| left + vec2(RADIUS + step * i as f32, 0.0);
        for (i, (palette, name)) in dots().enumerate() {
            let place = Rect::from_center_size(center(i), Vec2::splat(2.0 * RADIUS + 6.0));
            let response = press(ui, place, ("palette", i), name, RADIUS + 3.0);
            let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), response.hovered());
            let radius = RADIUS - 1.0 + 2.0 * lit;
            match palette {
                Some(palette) => {
                    ui.painter().circle_filled(center(i), radius, Colors::of(palette).ground());
                }
                None => mixed(ui, center(i), radius),
            }
            if response.on_hover_text(name).clicked() {
                self.palette = palette;
            }
        }
        let chosen = dots().position(|(palette, _)| palette == self.palette).unwrap_or(0);
        ring(app, ui, "chosen palette", left, center(chosen), RADIUS + 4.0);
    }
}

/// A ring around what is chosen, which glides there. Places are counted from `origin`, so
/// that it comes along with the window.
fn ring(app: &App, ui: &Ui, name: &str, origin: Pos2, to: Pos2, radius: f32) {
    let glide = |axis: &str, to: f32| anim::glide(ui, Id::unique((name, axis)), to, app.reduced);
    let at = origin + vec2(glide("x", to.x - origin.x), glide("y", to.y - origin.y));
    ui.painter().circle_stroke(at, radius, Stroke::new(2.5, t::COPPER));
}

/// A dot with the colors of all palettes.
fn mixed(ui: &Ui, center: Pos2, radius: f32) {
    let count = PALETTES.len() as u32 - 2;
    let color = |i: u32| Colors::of((i % count) as usize).ground();
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, t::mix(t::MUTED, t::TEXT, 0.3));
    for i in 0..4 * count {
        let part = i as f32 / (4 * count) as f32;
        let color = t::mix(color(i / 4), color(i / 4 + 1), (i % 4) as f32 / 4.0);
        mesh.colored_vertex(center + (radius - 0.5) * Vec2::angled(part * TAU), color);
        mesh.add_triangle(0, 1 + i, 1 + (i + 1) % (4 * count));
    }
    ui.painter().add(Shape::mesh(mesh));
    // A mesh has a hard edge, which this one covers.
    ui.painter().circle_stroke(center, radius, Stroke::new(1.5, t::MENU));
}

/// What everybody sees of a listener without a picture.
fn letter(app: &App, ui: &Ui, rect: Rect, out: &mut Actions) {
    let name = app.profile.as_ref().map(|profile| (&*profile.name, &[][..]));
    portrait(app, ui, rect, (rect.width() / 2.0) as u8, name, out);
}

/// Goes back to the first letter. Small, because it takes something away.
fn without(app: &App, ui: &Ui, left: Pos2, out: &mut Actions) -> bool {
    const LABEL: &str = "No picture";
    let place = Rect::from_min_size(left - vec2(6.0, 18.0), vec2(128.0, 36.0));
    let response = press(ui, place, LABEL, LABEL, 18.0);
    let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), response.hovered());
    ui.painter().rect_filled(place, 18.0, t::HOVER.gamma_multiply(lit));
    let small = Rect::from_center_size(left + vec2(12.0, 0.0), Vec2::splat(24.0 + 2.0 * lit));
    letter(app, ui, small, out);
    let at = small.right_center() + vec2(10.0, 0.0);
    line(ui.painter(), at, Align2::LEFT_CENTER, LABEL, regular(13.5), t::mix(t::SECOND, t::TEXT, lit), 84.0);
    response.clicked()
}

/// The photo follows the pointer, the wheel and the arrow keys. While it moves, its corners
/// look out from behind the circle.
fn move_photo(photo: &mut Photo, app: &App, ui: &Ui, face: Rect) {
    const LABEL: &str = "Your photo. Drag it to move it, turn the wheel to come closer.";
    let response = ui.interact(face, ui.scope_id().with("photo"), Sense::click_and_drag());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, LABEL));
    if response.dragged() {
        photo.shift(-response.drag_delta() / FACE);
    }
    if let Some(at) = response.hover_pos() {
        let factor = ui.input(|input| input.zoom_delta() * (0.005 * input.smooth_scroll_delta().y).exp());
        if factor != 1.0 {
            photo.zoom_to(photo.zoom * factor, (at - face.center()) / FACE);
        }
    }
    if response.has_focus() {
        let arrows = EventFilter { horizontal_arrows: true, vertical_arrows: true, ..Default::default() };
        ui.memory_mut(|memory| memory.set_focus_lock_filter(response.id, arrows));
        let keys = [
            (Key::ArrowLeft, -Vec2::X),
            (Key::ArrowRight, Vec2::X),
            (Key::ArrowUp, -Vec2::Y),
            (Key::ArrowDown, Vec2::Y),
        ];
        for (key, way) in keys {
            if ui.input(|input| input.key_pressed(key)) {
                photo.shift(0.04 * way);
            }
        }
        ui.painter().circle_stroke(face.center(), FACE / 2.0 + 4.0, Stroke::new(2.0, t::COPPER));
    }
    let time = if app.reduced { 0.0 } else { 0.18 };
    let moving = ui.ctx().animate_bool_with_time(response.id.with("moving"), response.dragged(), time);
    if moving > 0.01 {
        ui.painter().add(photo.shape(ui, face, 10, 0.30 * moving));
    }
    response.on_hover_cursor(if moving > 0.01 { CursorIcon::Grabbing } else { CursorIcon::Grab });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn photo(width: u32, height: u32) -> Photo {
        let rgba = vec![200; (width * height * 4) as usize].into();
        Photo::new(&egui::Context::default(), Cover { width, height, rgba })
    }

    #[test]
    fn the_chosen_part_stays_inside_the_photo() {
        let mut photo = photo(800, 400);
        assert_eq!((photo.middle, photo.side()), (vec2(400.0, 200.0), 400.0));
        photo.shift(vec2(9.0, 9.0));
        assert_eq!(photo.middle, vec2(600.0, 200.0), "no further than the right edge");
        photo.zoom_to(2.0, Vec2::ZERO);
        assert_eq!((photo.middle, photo.side()), (vec2(600.0, 200.0), 200.0));
        photo.shift(vec2(-9.0, -9.0));
        assert_eq!(photo.middle, vec2(100.0, 100.0));
        photo.zoom_to(0.1, Vec2::ZERO);
        assert_eq!((photo.middle, photo.side()), (vec2(200.0, 200.0), 400.0), "never smaller than the photo");
        photo.zoom_to(99.0, Vec2::ZERO);
        assert_eq!(photo.side(), FEWEST, "a few pixels are always left");
        let part = photo.part();
        assert!(part.min.x >= 0.0 && part.max.x <= 1.0 && part.min.y >= 0.0 && part.max.y <= 1.0);
    }

    #[test]
    fn the_wheel_comes_closer_to_what_is_under_the_pointer() {
        let mut photo = photo(1000, 1000);
        let around = vec2(0.2, -0.3);
        let seen = |photo: &Photo| photo.middle + around * photo.side();
        let before = seen(&photo);
        photo.zoom_to(2.5, around);
        assert!((seen(&photo) - before).length() < 0.01);
    }

    #[test]
    fn a_tiny_photo_is_shown_whole() {
        let mut photo = photo(90, 120);
        photo.zoom_to(4.0, Vec2::ZERO);
        assert_eq!((photo.zoom, photo.closest(), photo.side()), (1.0, 1.0, 90.0));
    }

    #[test]
    fn every_color_can_be_chosen() {
        let names: Vec<&str> = dots().map(|(_, name)| name).collect();
        assert_eq!((names.len(), names[0], names[1]), (PALETTES.len() + 1, "Mixed colors", "Copper"));
    }
}
