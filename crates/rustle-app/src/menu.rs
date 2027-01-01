//! The look of every menu: an icon and a name per entry, and a highlight that glides
//! from one entry to the next.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, Rect, Response, Role, Sense, Ui, WidgetInfo, pos2, vec2,
};

use crate::anim;
use crate::theme::{self as t, Icon, bold, line, regular};
use crate::ui::{arrived, into_view};

const ROW: f32 = 36.0;
/// An entry with a line below its name.
const TALL: f32 = 52.0;
const RADIUS: f32 = 9.0;

/// The entry under the pointer: whether there is one, where it begins, its height and color.
type Lit = (bool, f32, f32, Color32);

pub struct Menu {
    /// Where the entry under the pointer is remembered.
    id: egui::Id,
    width: f32,
    /// Seconds since the menu was opened.
    age: f32,
}

impl Menu {
    /// Comes before the entries, so that the highlight is behind them.
    pub fn begin(ui: &mut Ui, width: f32) -> Self {
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = 1.0;
        let id = ui.scope_id().with("lit");
        let menu = Self { id, width, age: anim::appeared(ui, id.with("open")) };
        let (lit, y, tall, color) = ui
            .data_mut(|data| {
                let place = data.get_temp::<Lit>(menu.id)?;
                // Each entry has to say again that the pointer is there.
                data.insert_temp::<Lit>(menu.id, (false, place.1, place.2, place.3));
                Some(place)
            })
            .unwrap_or((false, 0.0, ROW, t::COPPER));
        let top = ui.max_rect().top();
        let shown = ui.ctx().animate_bool_responsive(menu.id.with("shown"), lit);
        let time = if shown < 0.1 { 0.0 } else { ui.style().animation_time.min(0.09) };
        let y = ui.ctx().animate_value_with_time(menu.id.with("y"), y, time);
        if shown > 0.01 {
            let rect = Rect::from_min_size(pos2(ui.max_rect().left(), top + y), vec2(width, tall));
            ui.painter().rect_filled(rect, RADIUS, color.gamma_multiply(0.15 * shown));
        }
        menu
    }

    /// How much an entry is there. They come in one after the other.
    fn come(&self, ui: &Ui, rect: Rect) -> f32 {
        let place = (rect.top() - ui.max_rect().top()) / ROW;
        let part = (self.age - 0.016 * place.clamp(0.0, 10.0)) / 0.16;
        if part >= 1.0 || anim::is_still(ui) {
            return 1.0;
        }
        ui.ctx().request_repaint();
        anim::ease_out(part)
    }

    /// An empty entry. `tall` is its height, and the last number how much it is lit.
    fn place(&self, ui: &mut Ui, tall: f32, color: Color32) -> (Rect, Response, f32) {
        let top = ui.max_rect().top();
        let (rect, response) = ui.allocate_exact_size(vec2(self.width, tall), Sense::click());
        if arrived(ui, &response) {
            into_view(ui, rect);
        }
        let over = response.hovered() || response.has_focus();
        if over {
            ui.data_mut(|data| data.insert_temp::<Lit>(self.id, (true, rect.top() - top, tall, color)));
        }
        let lit = ui.ctx().animate_bool_responsive(response.id.with("lit"), over);
        (rect, response.on_hover_cursor(CursorIcon::PointingHand), lit)
    }

    fn row(&self, ui: &mut Ui, label: &str, color: Color32) -> (Rect, Response, f32) {
        let (rect, response, lit) = self.place(ui, ROW, color);
        let come = self.come(ui, rect);
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
        let at = pos2(rect.left() + 42.0 + 2.0 * lit - 14.0 * (1.0 - come), rect.center().y);
        let text = t::mix(t::TEXT, color, if color == t::DANGER { lit } else { 0.0 }).gamma_multiply(come);
        line(ui.painter(), at, Align2::LEFT_CENTER, label, regular(14.0), text, rect.right() - at.x - 26.0);
        (rect, response, lit)
    }

    /// Whether an entry was chosen. Then the menu closes, also if it was with the keyboard:
    /// pressing once more would choose what has come to lie there since then.
    fn chosen(ui: &Ui, response: &Response) -> bool {
        if response.clicked() {
            ui.close();
        }
        response.clicked()
    }

    fn entry(&self, ui: &mut Ui, icon: Icon, label: &str, color: Color32) -> Response {
        let (rect, response, lit) = self.row(ui, label, color);
        let center = pos2(rect.left() + 21.0, rect.center().y);
        let come = self.come(ui, rect);
        let color = t::mix(t::SECOND, color, lit).gamma_multiply(come);
        t::icon(ui.painter(), icon, center, (15.0 + lit) * (0.5 + 0.5 * come), color);
        response
    }

    pub fn item(&self, ui: &mut Ui, icon: Icon, label: &str) -> bool {
        let response = self.entry(ui, icon, label, t::COPPER);
        Self::chosen(ui, &response)
    }

    /// An entry that takes something away.
    pub fn danger(&self, ui: &mut Ui, icon: Icon, label: &str) -> bool {
        let response = self.entry(ui, icon, label, t::DANGER);
        Self::chosen(ui, &response)
    }

    /// An entry with a picture. Returns the place for it.
    pub fn pictured(&self, ui: &mut Ui, label: &str) -> (Rect, bool) {
        let (rect, response, _) = self.row(ui, label, t::COPPER);
        (
            Rect::from_center_size(pos2(rect.left() + 21.0, rect.center().y), vec2(26.0, 26.0)),
            Self::chosen(ui, &response),
        )
    }

    /// One of several entries of which one is chosen, with a line that explains it.
    pub fn option(&self, ui: &mut Ui, icon: Icon, label: &str, about: &str, chosen: bool) -> bool {
        let (rect, response, lit) = self.place(ui, TALL, t::COPPER);
        let come = self.come(ui, rect);
        response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, chosen, label));
        let sign = pos2(rect.left() + 21.0, rect.center().y);
        let color = t::mix(t::SECOND, t::COPPER, if chosen { 1.0 } else { lit }).gamma_multiply(come);
        t::icon(ui.painter(), icon, sign, (16.0 + lit) * (0.5 + 0.5 * come), color);
        let at = pos2(rect.left() + 42.0 + 2.0 * lit - 14.0 * (1.0 - come), rect.center().y);
        let room = rect.right() - at.x - 34.0;
        let (name, small) = (t::TEXT.gamma_multiply(come), t::SECOND.gamma_multiply(come));
        line(ui.painter(), at - vec2(0.0, 9.0), Align2::LEFT_CENTER, label, bold(14.0), name, room);
        line(ui.painter(), at + vec2(0.0, 9.5), Align2::LEFT_CENTER, about, regular(12.5), small, room);
        self.check(ui, rect, response.id, chosen, come);
        Self::chosen(ui, &response)
    }

    /// The same on a single line, without an icon. `about` is short and stands on the right.
    pub fn plain_option(&self, ui: &mut Ui, label: &str, about: (&str, Color32), chosen: bool) -> bool {
        let (rect, response, lit) = self.place(ui, 32.0, t::COPPER);
        let come = self.come(ui, rect);
        response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, chosen, label));
        let right = pos2(rect.right() - 34.0, rect.center().y);
        let small = about.1.gamma_multiply(come);
        let end = line(ui.painter(), right, Align2::RIGHT_CENTER, about.0, regular(12.0), small, 110.0).left();
        let at = pos2(rect.left() + 14.0 + 2.0 * lit - 14.0 * (1.0 - come), rect.center().y);
        let color = t::mix(t::TEXT, t::APRICOT, if chosen { 1.0 } else { 0.0 }).gamma_multiply(come);
        line(ui.painter(), at, Align2::LEFT_CENTER, label, regular(14.0), color, end - at.x - 10.0);
        self.check(ui, rect, response.id, chosen, come);
        Self::chosen(ui, &response)
    }

    /// Marks what is chosen.
    fn check(&self, ui: &Ui, rect: Rect, id: egui::Id, chosen: bool, come: f32) {
        let part = ui.ctx().animate_bool_responsive(id.with("chosen"), chosen);
        if part > 0.01 {
            let at = pos2(rect.right() - 18.0, rect.center().y);
            t::icon(ui.painter(), Icon::Check, at, 14.0 * (0.4 + 0.6 * part), t::COPPER.gamma_multiply(part * come));
        }
    }

    /// An entry that opens another menu beside it.
    pub fn more(&self, ui: &mut Ui, icon: Icon, label: &str, content: impl FnOnce(&mut Ui)) {
        let response = self.entry(ui, icon, label, t::COPPER);
        let center = pos2(response.rect.right() - 16.0, response.rect.center().y);
        let color = t::SECOND.gamma_multiply(self.come(ui, response.rect));
        t::icon(ui.painter(), Icon::Forward, center, 10.0, color);
        egui::containers::menu::SubMenu::new().show(ui, &response, content);
    }

    pub fn gap(&self, ui: &mut Ui) {
        let (rect, _) = ui.allocate_exact_size(vec2(self.width, 11.0), Sense::hover());
        let rule = Rect::from_center_size(rect.center(), vec2(self.width - 20.0, 1.0));
        ui.painter().rect_filled(rule, CornerRadius::ZERO, Color32::WHITE.gamma_multiply(0.07));
    }
}
