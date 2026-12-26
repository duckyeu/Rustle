//! The window comes and goes in a whirl of wind.

use eframe::egui::emath::TSTransform;
use eframe::egui::{Color32, Id, LayerId, Mesh, Order, Painter, Pos2, Rect, Shape, Ui, vec2};
use rustle_motion::{RIBBONS, STRANDS, WHIRL_LEAVES, Whirl};

use crate::theme as t;

const COLORS: [Color32; RIBBONS] = [t::RUST, t::COPPER, t::APRICOT];

/// How far the window has come, or gone.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Show {
    /// For how many seconds.
    Coming(f32),
    Over,
    Leaving(f32),
}

impl Show {
    /// The next moment of it. A slow frame, like the very first one, does not skip a part.
    pub fn step(&mut self, seconds: f32) -> Option<Whirl> {
        let step = seconds.clamp(0.0, 1.0 / 30.0);
        match self {
            Self::Over => None,
            Self::Leaving(age) => {
                *age += step;
                Some(Whirl::leaving(*age))
            }
            Self::Coming(age) => {
                let whirl = Whirl::coming(*age);
                *age += step;
                if whirl.is_none() {
                    *self = Self::Over;
                }
                whirl
            }
        }
    }

    /// Turns around, however far it is.
    pub fn leave(&mut self) {
        let part = if let Self::Coming(age) = self { (*age / Whirl::COMES).min(1.0) } else { 1.0 };
        *self = Self::Leaving(Whirl::GOES * (1.0 - part));
    }

    pub fn is_leaving(self) -> bool {
        matches!(self, Self::Leaving(_))
    }

    /// Whether nothing is left to see.
    pub fn is_gone(self) -> bool {
        matches!(self, Self::Leaving(age) if age >= Whirl::GOES)
    }
}

/// Belongs at the very end of a frame, because it moves what was drawn before.
pub fn draw(ui: &Ui, full: Rect, whirl: Whirl) {
    let middle = full.center().to_vec2();
    let settle = TSTransform::from_translation(middle)
        * TSTransform::from_scaling(whirl.scale())
        * TSTransform::from_translation(-middle);
    ui.ctx().transform_layer_shapes_after_rounding(ui.layer_id(), settle);
    let p = ui.ctx().layer_painter(LayerId::new(Order::Tooltip, Id::unique("whirl")));
    fog(&p, full, whirl);
    let place = |x: f32, y: f32| full.center() + full.size() / 2.0 * vec2(x, y);
    let size = full.size().min_elem() / 2.0;
    for index in 0..STRANDS {
        ribbon(&p, whirl, index, size, place);
    }
    for index in 0..WHIRL_LEAVES {
        let leaf = whirl.leaf(index);
        let color = COLORS[index % RIBBONS];
        let colors = [color, t::mix(color, t::TEXT, 0.35)];
        t::leaf(&p, place(leaf.x, leaf.y), 0.085 * size * leaf.size, leaf.angle, colors, leaf.opacity);
    }
    ui.ctx().request_repaint();
}

/// The dark that the wind clears away.
fn fog(p: &Painter, full: Rect, whirl: Whirl) {
    const ACROSS: u32 = 44;
    const DOWN: u32 = 28;
    let mut mesh = Mesh::default();
    for row in 0..=DOWN {
        for column in 0..=ACROSS {
            let at = vec2(column as f32 / ACROSS as f32, row as f32 / DOWN as f32);
            let color = t::WINDOW.gamma_multiply(whirl.fog(2.0 * at.x - 1.0, 2.0 * at.y - 1.0));
            mesh.colored_vertex(full.lerp_inside(at), color);
            if row > 0 && column > 0 {
                let here = row * (ACROSS + 1) + column;
                let above = here - ACROSS - 1;
                mesh.add_triangle(above - 1, above, here - 1);
                mesh.add_triangle(above, here - 1, here);
            }
        }
    }
    p.add(Shape::mesh(mesh));
}

/// A ribbon with a light side and a dark one, thin at both ends.
fn ribbon(p: &Painter, whirl: Whirl, index: usize, size: f32, place: impl Fn(f32, f32) -> Pos2) {
    const STEPS: u32 = 56;
    let color = COLORS[index % RIBBONS];
    let (light, dark) = (t::mix(color, t::TEXT, 0.16), t::mix(color, Color32::BLACK, 0.14));
    let mut mesh = Mesh::default();
    for step in 0..=STEPS {
        let along = step as f32 / STEPS as f32;
        let here = whirl.strand(index, along);
        let [before, after] = [-0.01, 0.01].map(|by| {
            let point = whirl.strand(index, along + by);
            place(point.x, point.y)
        });
        let side = (after - before).normalized().rot90();
        let (at, wide) = (place(here.x, here.y), here.width * size);
        let fade = here.opacity * (wide / 1.5).min(1.0);
        // One more point on each side, see-through, keeps the edges smooth.
        let edges = [
            (wide + 1.0, Color32::TRANSPARENT),
            (wide, light.gamma_multiply(fade)),
            (-wide, dark.gamma_multiply(fade)),
            (-wide - 1.0, Color32::TRANSPARENT),
        ];
        edges.into_iter().for_each(|(far, color)| mesh.colored_vertex(at + side * far, color));
        if step > 0 {
            for k in 4 * step..4 * step + 3 {
                mesh.add_triangle(k - 4, k - 3, k);
                mesh.add_triangle(k - 3, k, k + 1);
            }
        }
    }
    p.add(Shape::mesh(mesh));
}
