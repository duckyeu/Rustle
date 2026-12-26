//! The figures: animals, music, and a few places to dream of. All drawn for Rustle.

use crate::Figure;
use crate::canvas::{Canvas, Tone};
use crate::shape::{Point, Shape};

use Tone::{Accent, Deep, Ground, Light, Middle};

/// In the order in which they are offered.
pub const FIGURES: [Figure; 24] = [
    Figure { name: "Fox", palette: 5, paint: fox },
    Figure { name: "Cat", palette: 2, paint: cat },
    Figure { name: "Owl", palette: 3, paint: owl },
    Figure { name: "Bear", palette: 7, paint: bear },
    Figure { name: "Panda", palette: 1, paint: panda },
    Figure { name: "Rabbit", palette: 4, paint: rabbit },
    Figure { name: "Frog", palette: 6, paint: frog },
    Figure { name: "Penguin", palette: 4, paint: penguin },
    Figure { name: "Headphones", palette: 0, paint: headphones },
    Figure { name: "Record", palette: 1, paint: record },
    Figure { name: "Cassette", palette: 5, paint: cassette },
    Figure { name: "Microphone", palette: 2, paint: microphone },
    Figure { name: "Ghost", palette: 8, paint: ghost },
    Figure { name: "Robot", palette: 0, paint: robot },
    Figure { name: "Moon", palette: 3, paint: moon },
    Figure { name: "Planet", palette: 9, paint: planet },
    Figure { name: "Rocket", palette: 4, paint: rocket },
    Figure { name: "Mountains", palette: 1, paint: mountains },
    Figure { name: "Waves", palette: 0, paint: waves },
    Figure { name: "Leaves", palette: 9, paint: leaves },
    Figure { name: "Mushroom", palette: 6, paint: mushroom },
    Figure { name: "Cactus", palette: 7, paint: cactus },
    Figure { name: "Flower", palette: 2, paint: flower },
    Figure { name: "Flame", palette: 8, paint: flame },
];

/// Two dark eyes, each with a light in it.
fn eyes(c: &mut Canvas, x: f32, y: f32, size: f32) {
    c.fill(Deep, &Shape::circle(x, y, size).both());
    let light = |x: f32| Shape::circle(x - 0.28 * size, y - 0.34 * size, 0.34 * size);
    c.fill(Light, &light(x).and(light(-x)));
}

fn cheeks(c: &mut Canvas, x: f32, y: f32, size: f32) {
    c.tint(Accent, 0.62, &Shape::oval(x, y, size, 0.72 * size).both());
}

/// The mouth of an animal: a line down from the nose, and a smile to both sides.
fn mouth(c: &mut Canvas, y: f32, size: f32) {
    let half = [(0.0, y), (0.03 * size, y + 0.7 * size), (0.55 * size, y + 0.95 * size), (size, y + 0.55 * size)];
    c.fill(Deep, &Shape::curve(&half, 0.034).both());
}

/// The right side lies in a soft shadow.
fn shadow(c: &mut Canvas, body: &Shape, strength: f32) {
    c.inside(body, Deep, strength, &Shape::block([0.0, -1.0, 1.0, 1.0], 0.0));
}

fn sparkle(x: f32, y: f32, size: f32) -> Shape {
    let near = 0.24 * size;
    let points = [
        (x, y - size),
        (x + near, y - near),
        (x + size, y),
        (x + near, y + near),
        (x, y + size),
        (x - near, y + near),
        (x - size, y),
        (x - near, y - near),
    ];
    Shape::polygon(&points, 0.05 * size)
}

fn fox(c: &mut Canvas) {
    c.fill(Accent, &Shape::polygon(&[(0.62, -0.72), (0.08, -0.34), (0.62, 0.06)], 0.09).both());
    c.fill(Deep, &Shape::polygon(&[(0.54, -0.54), (0.27, -0.33), (0.54, -0.10)], 0.06).both());
    let head = Shape::blob(&[
        (0.0, -0.42),
        (0.40, -0.34),
        (0.68, -0.06),
        (0.42, 0.32),
        (0.10, 0.63),
        (-0.10, 0.63),
        (-0.42, 0.32),
        (-0.68, -0.06),
        (-0.40, -0.34),
    ]);
    c.fill(Accent, &head);
    c.inside(&head, Light, 1.0, &Shape::circle(0.57, 0.43, 0.50).both());
    shadow(c, &head, 0.07);
    c.fill(Deep, &Shape::oval(0.0, 0.57, 0.11, 0.085));
    eyes(c, 0.27, 0.05, 0.075);
}

fn cat(c: &mut Canvas) {
    c.fill(Deep, &Shape::polygon(&[(0.58, -0.76), (0.06, -0.36), (0.60, 0.04)], 0.08).both());
    c.tint(Accent, 0.75, &Shape::polygon(&[(0.51, -0.57), (0.27, -0.37), (0.52, -0.16)], 0.05).both());
    let head = Shape::oval(0.0, 0.08, 0.64, 0.53);
    c.fill(Deep, &head);
    c.inside(&head, Light, 0.07, &Shape::block([-1.0, -1.0, 0.0, 1.0], 0.0));
    c.fill(Accent, &Shape::oval(0.26, 0.03, 0.145, 0.165).both());
    c.fill(Deep, &Shape::oval(0.26, 0.03, 0.045, 0.135).both());
    c.fill(Light, &Shape::circle(0.21, -0.04, 0.035).and(Shape::circle(-0.31, -0.04, 0.035)));
    c.fill(Accent, &Shape::polygon(&[(-0.06, 0.24), (0.06, 0.24), (0.0, 0.31)], 0.02));
    let half = [(0.0, 0.29), (0.02, 0.37), (0.09, 0.40), (0.16, 0.36)];
    c.fill(Middle, &Shape::curve(&half, 0.028).both());
    for (from, to) in [((0.42, 0.24), (0.80, 0.16)), ((0.42, 0.31), (0.82, 0.32))] {
        c.fill(Light, &Shape::line(&[from, to], 0.022).both());
    }
}

fn owl(c: &mut Canvas) {
    let body = Shape::blob(&[
        (0.0, -0.46),
        (0.46, -0.44),
        (0.58, 0.06),
        (0.44, 0.56),
        (0.0, 0.70),
        (-0.44, 0.56),
        (-0.58, 0.06),
        (-0.46, -0.44),
    ]);
    c.fill(Middle, &Shape::polygon(&[(0.53, -0.70), (0.02, -0.42), (0.50, -0.06)], 0.07).both());
    c.fill(Middle, &body);
    c.inside(&body, Light, 0.92, &Shape::oval(0.0, 0.50, 0.33, 0.36));
    c.inside(&body, Deep, 0.26, &Shape::oval(0.62, 0.30, 0.22, 0.42).both());
    for (x, y) in [(0.0, 0.36), (-0.13, 0.48), (0.13, 0.48), (0.0, 0.60)] {
        let feather = [(x - 0.06, y - 0.03), (x, y + 0.03), (x + 0.06, y - 0.03)];
        c.fill(Middle, &Shape::curve(&feather, 0.032));
    }
    c.fill(Light, &Shape::circle(0.25, -0.12, 0.27).both());
    c.fill(Accent, &Shape::circle(0.25, -0.12, 0.185).both());
    eyes(c, 0.25, -0.12, 0.125);
    c.fill(Accent, &Shape::polygon(&[(-0.09, 0.0), (0.09, 0.0), (0.0, 0.20)], 0.04));
}

fn bear(c: &mut Canvas) {
    c.fill(Middle, &Shape::circle(0.45, -0.44, 0.23).both());
    c.tint(Deep, 0.42, &Shape::circle(0.45, -0.44, 0.12).both());
    let head = Shape::oval(0.0, 0.06, 0.66, 0.60);
    c.fill(Middle, &head);
    shadow(c, &head, 0.06);
    c.fill(Light, &Shape::oval(0.0, 0.30, 0.28, 0.22));
    c.fill(Deep, &Shape::oval(0.0, 0.20, 0.105, 0.075));
    mouth(c, 0.24, 0.15);
    eyes(c, 0.27, 0.0, 0.075);
    cheeks(c, 0.46, 0.22, 0.10);
}

fn panda(c: &mut Canvas) {
    c.fill(Deep, &Shape::circle(0.46, -0.46, 0.22).both());
    let head = Shape::oval(0.0, 0.06, 0.68, 0.60);
    c.fill(Light, &head);
    shadow(c, &head, 0.05);
    c.fill(Deep, &Shape::oval(0.26, 0.05, 0.145, 0.195).turned((0.26, 0.05), -28.0).both());
    c.fill(Light, &Shape::circle(0.23, 0.02, 0.065).both());
    c.fill(Deep, &Shape::circle(0.22, 0.03, 0.036).both());
    c.fill(Deep, &Shape::oval(0.0, 0.27, 0.09, 0.062));
    mouth(c, 0.30, 0.13);
    cheeks(c, 0.45, 0.28, 0.09);
}

fn rabbit(c: &mut Canvas) {
    let ear = |wide: f32, tall: f32| Shape::oval(0.22, -0.38, wide, tall).turned((0.22, 0.0), 9.0).both();
    c.fill(Light, &ear(0.155, 0.38));
    c.tint(Accent, 0.75, &ear(0.072, 0.26));
    let head = Shape::blob(&[
        (0.0, -0.20),
        (0.36, -0.10),
        (0.54, 0.22),
        (0.40, 0.54),
        (0.0, 0.64),
        (-0.40, 0.54),
        (-0.54, 0.22),
        (-0.36, -0.10),
    ]);
    c.fill(Light, &head);
    shadow(c, &head, 0.05);
    eyes(c, 0.23, 0.18, 0.078);
    c.fill(Accent, &Shape::polygon(&[(-0.065, 0.29), (0.065, 0.29), (0.0, 0.37)], 0.03));
    mouth(c, 0.34, 0.12);
    cheeks(c, 0.38, 0.34, 0.09);
}

fn frog(c: &mut Canvas) {
    let head = Shape::oval(0.0, 0.16, 0.70, 0.46).and(Shape::circle(0.37, -0.26, 0.25).both());
    c.fill(Middle, &head);
    shadow(c, &head, 0.06);
    c.fill(Light, &Shape::circle(0.37, -0.26, 0.175).both());
    eyes(c, 0.36, -0.25, 0.11);
    c.fill(Deep, &Shape::circle(0.065, 0.05, 0.022).both());
    let smile = [(-0.42, 0.18), (-0.24, 0.31), (0.0, 0.36), (0.24, 0.31), (0.42, 0.18)];
    c.fill(Deep, &Shape::curve(&smile, 0.045));
    cheeks(c, 0.54, 0.24, 0.10);
}

fn penguin(c: &mut Canvas) {
    c.fill(Accent, &Shape::oval(0.21, 0.70, 0.17, 0.075).both());
    c.fill(Deep, &Shape::oval(0.52, 0.20, 0.13, 0.34).turned((0.52, 0.0), -16.0).both());
    let body = Shape::blob(&[
        (0.0, -0.66),
        (0.40, -0.46),
        (0.50, 0.0),
        (0.48, 0.46),
        (0.0, 0.70),
        (-0.48, 0.46),
        (-0.50, 0.0),
        (-0.40, -0.46),
    ]);
    c.fill(Deep, &body);
    let face = Shape::circle(0.17, -0.20, 0.225).both().and(Shape::oval(0.0, 0.30, 0.36, 0.42));
    c.inside(&body, Light, 1.0, &face);
    eyes(c, 0.18, -0.17, 0.075);
    c.fill(Accent, &Shape::polygon(&[(-0.12, -0.07), (0.12, -0.07), (0.0, 0.09)], 0.04));
    cheeks(c, 0.29, 0.0, 0.08);
}

fn headphones(c: &mut Canvas) {
    c.fill(Light, &Shape::arc((0.0, 0.02), 0.55, [180.0, 360.0], 0.13));
    c.tint(Middle, 0.9, &Shape::arc((0.0, 0.02), 0.485, [186.0, 354.0], 0.05));
    c.fill(Light, &Shape::block([0.485, 0.0, 0.615, 0.24], 0.0).both());
    c.fill(Deep, &Shape::block([0.30, 0.06, 0.50, 0.54], 0.08).both());
    let cup = Shape::block([0.42, 0.0, 0.76, 0.60], 0.14).both();
    c.fill(Accent, &cup);
    c.inside(&cup, Deep, 0.10, &Shape::block([0.60, -1.0, 1.0, 1.0], 0.0).both());
    for (x, half) in [(-0.16, 0.13), (0.0, 0.24), (0.16, 0.16)] {
        c.fill(Light, &Shape::line(&[(x, 0.30 - half), (x, 0.30 + half)], 0.075));
    }
}

fn record(c: &mut Canvas) {
    let disc = Shape::circle(-0.05, 0.04, 0.68);
    c.fill(Deep, &disc);
    for radius in [0.60, 0.52, 0.44, 0.36] {
        c.tint(Middle, 0.22, &Shape::arc((-0.05, 0.04), radius, [0.0, 360.0], 0.014));
    }
    let shine = |angle: f32| {
        let wedge = [(-0.05, 0.04), (0.10, -0.75), (0.30, -0.70)];
        Shape::polygon(&wedge, 0.0).turned((-0.05, 0.04), angle)
    };
    c.inside(&disc, Light, 0.16, &shine(-62.0).and(shine(118.0)));
    c.fill(Accent, &Shape::circle(-0.05, 0.04, 0.27));
    c.tint(Deep, 0.16, &Shape::arc((-0.05, 0.04), 0.19, [0.0, 360.0], 0.02));
    c.fill(Deep, &Shape::circle(-0.05, 0.04, 0.045));
    c.fill(Light, &Shape::line(&[(0.66, -0.58), (0.60, 0.12), (0.36, 0.38)], 0.065));
    c.fill(Light, &Shape::line(&[(0.40, 0.34), (0.27, 0.48)], 0.13));
    c.fill(Light, &Shape::circle(0.66, -0.56, 0.12));
    c.fill(Middle, &Shape::circle(0.66, -0.56, 0.055));
}

fn cassette(c: &mut Canvas) {
    let tilt = |shape: Shape| shape.turned((0.0, 0.0), -9.0);
    let body = tilt(Shape::block([-0.74, -0.48, 0.74, 0.48], 0.10));
    c.fill(Light, &body);
    c.fill(Accent, &tilt(Shape::block([-0.61, -0.36, 0.61, 0.17], 0.06)));
    c.fill(Light, &tilt(Shape::line(&[(-0.48, -0.24), (0.48, -0.24)], 0.06)));
    c.fill(Deep, &tilt(Shape::block([-0.42, -0.14, 0.42, 0.10], 0.12)));
    let teeth = |x: f32| {
        let tooth = |angle: f32| Shape::line(&[(x, -0.02), (x + 0.075, -0.02)], 0.03).turned((x, -0.02), angle);
        (0..6_u8).map(|i| tooth(60.0 * f32::from(i))).fold(Shape::default(), Shape::and)
    };
    for x in [-0.27, 0.27] {
        c.fill(Light, &tilt(Shape::circle(x, -0.02, 0.095)));
        c.fill(Deep, &tilt(teeth(x)));
    }
    c.fill(Middle, &tilt(Shape::block([-0.10, -0.08, 0.10, 0.04], 0.03)));
    let base = [(-0.44, 0.48), (-0.36, 0.26), (0.36, 0.26), (0.44, 0.48)];
    c.fill(Middle, &tilt(Shape::polygon(&base, 0.03)));
    for x in [-0.22, 0.0, 0.22] {
        c.fill(Deep, &tilt(Shape::circle(x, 0.385, 0.036)));
    }
}

fn microphone(c: &mut Canvas) {
    let tilt = |shape: Shape| shape.turned((0.0, 0.0), 36.0).moved(-0.06, 0.02);
    let handle = tilt(Shape::polygon(&[(-0.19, -0.10), (0.19, -0.10), (0.115, 0.74), (-0.115, 0.74)], 0.08));
    c.fill(Deep, &handle);
    c.fill(Light, &tilt(Shape::line(&[(0.0, 0.12), (0.0, 0.24)], 0.07)));
    let head = tilt(Shape::circle(0.0, -0.40, 0.31));
    c.fill(Light, &head);
    for i in -3..=3_i8 {
        let at = 0.105 * f32::from(i);
        let one = Shape::line(&[(at - 0.36, -0.76), (at + 0.36, -0.04)], 0.022);
        let other = Shape::line(&[(at + 0.36, -0.76), (at - 0.36, -0.04)], 0.022);
        c.inside(&head, Middle, 0.8, &tilt(one.and(other)));
    }
    c.fill(Accent, &tilt(Shape::block([-0.29, -0.19, 0.29, -0.05], 0.05)));
    c.fill(Accent, &sparkle(-0.44, -0.40, 0.17).and(sparkle(-0.62, -0.10, 0.09)));
    c.fill(Accent, &sparkle(0.42, 0.40, 0.12));
}

fn ghost(c: &mut Canvas) {
    let folds = [-0.32, 0.0, 0.32].map(|x| Shape::circle(x, 0.48, 0.16));
    let body = Shape::circle(0.0, -0.14, 0.48).and(Shape::block([-0.48, -0.14, 0.48, 0.48], 0.0));
    let body = folds.into_iter().fold(body, Shape::and);
    c.fill(Light, &body);
    c.inside(&body, Middle, 0.55, &Shape::block([-1.0, -1.0, 1.0, 1.0], 0.0));
    c.inside(&body, Light, 1.0, &body.clone().moved(-0.10, -0.03));
    c.fill(Deep, &Shape::oval(0.17, -0.12, 0.072, 0.105).both());
    c.fill(Light, &Shape::circle(0.15, -0.16, 0.026).and(Shape::circle(-0.19, -0.16, 0.026)));
    c.fill(Deep, &Shape::oval(0.0, 0.11, 0.065, 0.085));
    cheeks(c, 0.31, 0.06, 0.085);
}

fn robot(c: &mut Canvas) {
    c.fill(Middle, &Shape::line(&[(0.0, -0.66), (0.0, -0.40)], 0.055));
    c.fill(Accent, &Shape::circle(0.0, -0.68, 0.095));
    c.fill(Middle, &Shape::block([0.52, -0.16, 0.76, 0.20], 0.08).both());
    c.fill(Middle, &Shape::block([-0.24, 0.40, 0.24, 0.64], 0.06));
    let head = Shape::block([-0.60, -0.46, 0.60, 0.50], 0.22);
    c.fill(Light, &head);
    shadow(c, &head, 0.05);
    c.fill(Deep, &Shape::block([-0.46, -0.28, 0.46, 0.16], 0.18));
    c.fill(Accent, &Shape::circle(0.21, -0.06, 0.10).both());
    c.fill(Light, &Shape::circle(0.18, -0.10, 0.032).and(Shape::circle(-0.24, -0.10, 0.032)));
    for x in [-0.16, 0.0, 0.16] {
        c.fill(Middle, &Shape::line(&[(x, 0.29), (x, 0.36)], 0.055));
    }
}

fn moon(c: &mut Canvas) {
    let disc = Shape::circle(-0.04, -0.02, 0.60);
    c.fill(Light, &disc);
    for (x, y, radius) in [(-0.40, -0.16, 0.10), (-0.34, 0.22, 0.13), (-0.10, 0.42, 0.07), (-0.24, -0.42, 0.055)] {
        c.tint(Middle, 0.55, &Shape::circle(x, y, radius));
    }
    c.fill(Ground, &Shape::circle(0.24, -0.16, 0.50));
    c.fill(Accent, &sparkle(0.26, -0.26, 0.20).and(sparkle(0.60, 0.06, 0.11)).and(sparkle(0.06, 0.02, 0.09)));
    let cloud = Shape::circle(0.10, 0.44, 0.16)
        .and(Shape::circle(0.34, 0.36, 0.21))
        .and(Shape::circle(0.58, 0.46, 0.14))
        .and(Shape::line(&[(0.06, 0.52), (0.60, 0.52)], 0.17));
    c.fill(Middle, &cloud);
    c.inside(&cloud, Light, 0.5, &cloud.clone().moved(-0.05, -0.07));
}

fn planet(c: &mut Canvas) {
    let ring = |from: f32, to: f32, wide: f32, width: f32| {
        let point = |i: u8| {
            let angle = (from + (to - from) * f32::from(i) / 60.0).to_radians();
            (wide * angle.cos(), 0.29 * wide * angle.sin())
        };
        Shape::line(&(0..=60).map(point).collect::<Vec<Point>>(), width).turned((0.0, 0.0), -22.0)
    };
    c.fill(Light, &Shape::circle(-0.52, -0.46, 0.035).and(Shape::circle(0.46, 0.60, 0.03)));
    c.fill(Light, &sparkle(0.50, -0.58, 0.11).and(sparkle(-0.56, 0.48, 0.09)));
    c.fill(Accent, &ring(180.0, 360.0, 0.80, 0.075));
    let ball = Shape::circle(0.0, 0.0, 0.46);
    c.fill(Middle, &ball);
    for (y, wide, width) in [(-0.24, 0.5, 0.10), (0.02, 0.6, 0.13), (0.27, 0.5, 0.07)] {
        let band = [(-wide, y - 0.02), (-0.2, y + 0.05), (0.2, y - 0.03), (wide, y + 0.04)];
        c.inside(&ball, Light, 0.75, &Shape::curve(&band, width).turned((0.0, 0.0), -22.0));
    }
    // The night side.
    let night = [(0.36, -0.46), (0.22, 0.02), (-0.28, 0.40), (0.0, 0.60), (0.6, 0.4), (0.6, -0.3)];
    c.inside(&ball, Deep, 0.24, &Shape::blob(&night));
    c.fill(Accent, &ring(0.0, 180.0, 0.80, 0.075));
}

fn rocket(c: &mut Canvas) {
    let tilt = |shape: Shape| shape.turned((0.0, 0.0), 38.0).moved(0.04, -0.04);
    c.fill(Light, &sparkle(-0.50, -0.42, 0.12).and(Shape::circle(0.62, 0.30, 0.035)));
    c.fill(Light, &Shape::circle(-0.26, -0.62, 0.03).and(Shape::circle(0.36, 0.60, 0.03)));
    let fire = [(0.0, 0.40), (0.17, 0.52), (0.10, 0.74), (0.0, 0.94), (-0.10, 0.74), (-0.17, 0.52)];
    c.fill(Accent, &tilt(Shape::blob(&fire)));
    let core = [(0.0, 0.42), (0.08, 0.54), (0.0, 0.76), (-0.08, 0.54)];
    c.fill(Light, &tilt(Shape::blob(&core)));
    let fin = [(0.14, 0.10), (0.46, 0.38), (0.44, 0.62), (0.12, 0.46)];
    c.fill(Middle, &tilt(Shape::polygon(&fin, 0.07).both()));
    c.fill(Deep, &tilt(Shape::block([-0.15, 0.40, 0.15, 0.54], 0.04)));
    let body = tilt(Shape::blob(&[
        (0.0, -0.76),
        (0.17, -0.48),
        (0.27, -0.08),
        (0.18, 0.44),
        (0.0, 0.48),
        (-0.18, 0.44),
        (-0.27, -0.08),
        (-0.17, -0.48),
    ]));
    c.fill(Light, &body);
    c.inside(&body, Accent, 1.0, &tilt(Shape::block([-1.0, -1.0, 1.0, -0.42], 0.0)));
    c.inside(&body, Deep, 0.08, &tilt(Shape::block([0.0, -1.0, 1.0, 1.0], 0.0)));
    c.fill(Middle, &tilt(Shape::circle(0.0, -0.13, 0.155)));
    c.fill(Deep, &tilt(Shape::circle(0.0, -0.13, 0.105)));
    c.fill(Light, &tilt(Shape::circle(-0.03, -0.17, 0.032)));
}

fn mountains(c: &mut Canvas) {
    c.tint(Accent, 0.22, &Shape::circle(0.30, -0.30, 0.34));
    c.fill(Accent, &Shape::circle(0.30, -0.30, 0.23));
    c.fill(Middle, &Shape::polygon(&[(-0.34, 0.60), (0.44, -0.16), (1.24, 0.60)], 0.06));
    let front = Shape::polygon(&[(-1.24, 0.60), (-0.28, -0.46), (0.62, 0.60)], 0.05);
    c.fill(Deep, &front);
    let snow = [
        (-0.28, -0.60),
        (0.08, 0.02),
        (-0.06, -0.04),
        (-0.18, 0.10),
        (-0.30, -0.02),
        (-0.42, 0.08),
        (-0.52, -0.04),
        (-0.70, 0.04),
    ];
    c.inside(&front, Light, 1.0, &Shape::polygon(&snow, 0.02));
    c.fill(Middle, &Shape::block([-1.2, 0.54, 1.2, 1.2], 0.0));
    for (x, y, half) in [(0.16, 0.66, 0.30), (-0.34, 0.72, 0.16), (0.06, 0.80, 0.18)] {
        c.tint(Light, 0.85, &Shape::line(&[(x - half, y), (x + half, y)], 0.035));
    }
}

fn waves(c: &mut Canvas) {
    c.tint(Accent, 0.20, &Shape::circle(0.0, -0.12, 0.52));
    c.fill(Accent, &Shape::circle(0.0, -0.12, 0.38));
    for (tone, y, tall, phase, count) in
        [(Middle, 0.10, 0.075, 0.4, 5.0), (Light, 0.34, 0.085, 2.3, 4.2), (Deep, 0.60, 0.08, 4.4, 4.8)]
    {
        let point = |i: u8| {
            let x = -1.1 + 2.2 * f32::from(i) / 80.0;
            (x, y + tall * (count * x * std::f32::consts::PI / 1.6 + phase).sin())
        };
        let ends = [(1.1, 1.1), (-1.1, 1.1)];
        c.fill(tone, &Shape::polygon(&(0..=80).map(point).chain(ends).collect::<Vec<Point>>(), 0.0));
    }
}

/// One of the leaves of Rustle's own mark, bent by the wind.
fn leaf(x: f32, y: f32, length: f32, degrees: f32) -> (Shape, Shape) {
    let middle = |along: f32| (-0.10 * along * (1.0 - along) * length, (0.5 - along) * length);
    let edge = |i: u8, side: f32| {
        let along = f32::from(i) / 40.0;
        let half = 0.175 * (std::f32::consts::PI * along.powf(0.78)).sin().max(0.0);
        (middle(along).0 + side * half * length, middle(along).1)
    };
    let outline: Vec<Point> = (0..=40).map(|i| edge(i, 1.0)).chain((0..=40).rev().map(|i| edge(i, -1.0))).collect();
    let vein: Vec<Point> = (0..=16_u8).map(|i| middle(0.78 * f32::from(i) / 16.0)).collect();
    let place = |shape: Shape| shape.turned((0.0, 0.0), degrees).moved(x, y);
    (place(Shape::polygon(&outline, 0.0)), place(Shape::line(&vein, 0.02)))
}

fn leaves(c: &mut Canvas) {
    let all = [
        (Middle, leaf(-0.38, 0.15, 0.86, -13.0)),
        (Accent, leaf(-0.01, -0.06, 1.40, 5.0)),
        (Light, leaf(0.42, 0.10, 1.04, 23.0)),
    ];
    for (tone, (leaf, vein)) in all {
        c.fill(tone, &leaf);
        c.fill(Ground, &vein);
    }
}

fn mushroom(c: &mut Canvas) {
    let stem = Shape::blob(&[
        (0.0, 0.0),
        (0.20, 0.06),
        (0.25, 0.40),
        (0.20, 0.64),
        (0.0, 0.68),
        (-0.20, 0.64),
        (-0.25, 0.40),
        (-0.20, 0.06),
    ]);
    c.fill(Light, &stem);
    shadow(c, &stem, 0.06);
    c.inside(&stem, Deep, 0.16, &Shape::oval(0.0, 0.06, 0.40, 0.13));
    c.fill(Middle, &Shape::oval(0.0, 0.07, 0.62, 0.12));
    let cap = Shape::blob(&[
        (0.0, -0.62),
        (0.40, -0.48),
        (0.68, -0.08),
        (0.62, 0.10),
        (0.30, 0.09),
        (0.0, 0.11),
        (-0.30, 0.09),
        (-0.62, 0.10),
        (-0.68, -0.08),
        (-0.40, -0.48),
    ]);
    c.fill(Accent, &cap);
    c.inside(&cap, Deep, 0.09, &Shape::block([0.0, -1.0, 1.0, 1.0], 0.0));
    for (x, y, wide, tall) in
        [(-0.05, -0.32, 0.17, 0.14), (0.38, -0.14, 0.12, 0.13), (-0.42, -0.08, 0.115, 0.115), (0.12, 0.0, 0.07, 0.05)]
    {
        c.inside(&cap, Light, 1.0, &Shape::oval(x, y, wide, tall));
    }
    eyes(c, 0.095, 0.36, 0.05);
    cheeks(c, 0.17, 0.44, 0.05);
}

fn cactus(c: &mut Canvas) {
    let arm = |points: &[Point]| Shape::curve(points, 0.18);
    c.fill(Middle, &arm(&[(-0.10, 0.10), (-0.32, 0.08), (-0.42, -0.04), (-0.42, -0.24)]));
    c.fill(Middle, &arm(&[(0.10, -0.04), (0.32, -0.06), (0.42, -0.18), (0.42, -0.38)]));
    let body = Shape::line(&[(0.0, 0.34), (0.0, -0.42)], 0.40);
    c.fill(Middle, &body);
    shadow(c, &body, 0.08);
    for (x, y) in
        [(-0.09, -0.40), (0.09, -0.40), (-0.42, -0.22), (0.42, -0.34), (0.0, -0.22), (-0.11, 0.16), (0.11, 0.16)]
    {
        c.fill(Light, &Shape::line(&[(x, y - 0.03), (x, y + 0.03)], 0.026));
    }
    eyes(c, 0.09, -0.06, 0.05);
    let smile = [(-0.045, 0.02), (0.0, 0.045), (0.045, 0.02)];
    c.fill(Deep, &Shape::curve(&smile, 0.024));
    for i in 0..5_u8 {
        let petal = Shape::oval(0.0, -0.73, 0.062, 0.085).turned((0.0, -0.64), 72.0 * f32::from(i));
        c.fill(Light, &petal);
    }
    c.fill(Accent, &Shape::circle(0.0, -0.64, 0.055));
    c.fill(Accent, &Shape::polygon(&[(-0.29, 0.34), (0.29, 0.34), (0.21, 0.76), (-0.21, 0.76)], 0.06));
    c.tint(Deep, 0.18, &Shape::block([-0.29, 0.38, 0.29, 0.46], 0.0));
    c.fill(Accent, &Shape::block([-0.36, 0.26, 0.36, 0.41], 0.05));
}

fn flower(c: &mut Canvas) {
    for i in 0..10_u8 {
        let turn = 36.0 * f32::from(i);
        let petal = Shape::oval(0.0, -0.46, 0.155, 0.25).turned((0.0, 0.0), turn);
        c.fill(Light, &petal);
        c.inside(&petal, Middle, 0.55, &Shape::line(&[(0.0, -0.2), (0.0, -0.44)], 0.035).turned((0.0, 0.0), turn));
    }
    c.fill(Accent, &Shape::circle(0.0, 0.0, 0.31));
    eyes(c, 0.11, -0.03, 0.052);
    let smile = [(-0.10, 0.09), (0.0, 0.145), (0.10, 0.09)];
    c.fill(Deep, &Shape::curve(&smile, 0.032));
}

fn flame(c: &mut Canvas) {
    let fire = Shape::blob(&[
        (0.04, -0.78),
        (0.22, -0.40),
        (0.46, -0.04),
        (0.52, 0.32),
        (0.32, 0.62),
        (0.0, 0.70),
        (-0.32, 0.62),
        (-0.52, 0.30),
        (-0.44, -0.04),
        (-0.30, -0.22),
        (-0.20, -0.08),
        (-0.12, -0.38),
    ]);
    c.fill(Accent, &fire);
    let core = Shape::blob(&[(0.02, -0.18), (0.24, 0.12), (0.32, 0.36), (0.0, 0.62), (-0.32, 0.36), (-0.22, 0.12)]);
    c.fill(Light, &core);
    eyes(c, 0.13, 0.28, 0.06);
    let smile = [(-0.07, 0.39), (0.0, 0.43), (0.07, 0.39)];
    c.fill(Deep, &Shape::curve(&smile, 0.03));
    cheeks(c, 0.22, 0.38, 0.05);
}
