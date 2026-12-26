//! Outlines of shapes, in a square that runs from -1 to 1 with y pointing down.

use std::f32::consts::TAU;

pub type Point = (f32, f32);

/// One or more closed outlines. Where they overlap, they are one shape.
#[derive(Debug, Clone, Default)]
pub struct Shape(pub(crate) Vec<Vec<Point>>);

/// All outlines run the same way around, so that overlapping ones never cancel out.
fn wound(mut outline: Vec<Point>) -> Vec<Point> {
    let next = outline.iter().cycle().skip(1);
    let area: f32 = outline.iter().zip(next).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum();
    if area < 0.0 {
        outline.reverse();
    }
    outline
}

fn between(a: Point, b: Point, part: f32) -> Point {
    (a.0 + (b.0 - a.0) * part, a.1 + (b.1 - a.1) * part)
}

fn distance(a: Point, b: Point) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

/// A point of the curve that leads from `b` to `c`, coming from `a` and going on to `d`.
fn curve_at([a, b, c, d]: [Point; 4], part: f32) -> Point {
    let axis = |a: f32, b: f32, c: f32, d: f32| {
        let (one, two) = (c - a, 2.0 * a - 5.0 * b + 4.0 * c - d);
        let three = 3.0 * (b - c) + d - a;
        b + 0.5 * part * (one + part * (two + part * three))
    };
    (axis(a.0, b.0, c.0, d.0), axis(a.1, b.1, c.1, d.1))
}

impl Shape {
    fn one(outline: Vec<Point>) -> Self {
        Self(vec![wound(outline)])
    }

    pub fn circle(x: f32, y: f32, radius: f32) -> Self {
        Self::oval(x, y, radius, radius)
    }

    pub fn oval(x: f32, y: f32, wide: f32, tall: f32) -> Self {
        const STEPS: u8 = 96;
        let point = |i: u8| {
            let (sin, cos) = (TAU * f32::from(i) / f32::from(STEPS)).sin_cos();
            (x + wide * cos, y + tall * sin)
        };
        Self::one((0..STEPS).map(point).collect())
    }

    /// A closed curve through these points.
    pub fn blob(points: &[Point]) -> Self {
        const STEPS: u8 = 14;
        let count = points.len();
        let part = |i: usize, k: u8| {
            let around = [count - 1, 0, 1, 2].map(|step| points[(i + step) % count]);
            curve_at(around, f32::from(k) / f32::from(STEPS))
        };
        Self::one((0..count).flat_map(|i| (0..STEPS).map(move |k| part(i, k))).collect())
    }

    /// Straight sides with round corners.
    pub fn polygon(points: &[Point], radius: f32) -> Self {
        const STEPS: u8 = 9;
        let count = points.len();
        let corner = |i: usize| {
            let (before, at, after) = (points[(i + count - 1) % count], points[i], points[(i + 1) % count]);
            let (one, two) = (distance(before, at), distance(at, after));
            let (from, to) =
                (between(at, before, (radius / one).min(0.5)), between(at, after, (radius / two).min(0.5)));
            (0..=STEPS).map(move |k| {
                let part = f32::from(k) / f32::from(STEPS);
                between(between(from, at, part), between(at, to, part), part)
            })
        };
        Self::one((0..count).flat_map(corner).collect())
    }

    /// From the left, upper edge to the right, lower one.
    pub fn block([left, top, right, bottom]: [f32; 4], radius: f32) -> Self {
        Self::polygon(&[(left, top), (right, top), (right, bottom), (left, bottom)], radius)
    }

    /// A line with round ends.
    pub fn line(points: &[Point], width: f32) -> Self {
        const STEPS: u8 = 16;
        let half = width / 2.0;
        let piece = |pair: &[Point]| {
            let angle = (pair[1].1 - pair[0].1).atan2(pair[1].0 - pair[0].0);
            let end = |center: Point, start: f32| {
                (0..=STEPS).map(move |i| {
                    let turn = start + TAU / 2.0 * f32::from(i) / f32::from(STEPS);
                    (center.0 + half * turn.cos(), center.1 + half * turn.sin())
                })
            };
            wound(end(pair[1], angle - TAU / 4.0).chain(end(pair[0], angle + TAU / 4.0)).collect())
        };
        Self(points.windows(2).map(piece).collect())
    }

    /// A line that bends through these points.
    pub fn curve(points: &[Point], width: f32) -> Self {
        const STEPS: u8 = 14;
        let last = points.len() - 1;
        let mut all: Vec<Point> = (0..last)
            .flat_map(|i| (0..STEPS).map(move |k| (i, k)))
            .map(|(i, k)| {
                let around = [points[i.saturating_sub(1)], points[i], points[i + 1], points[(i + 2).min(last)]];
                curve_at(around, f32::from(k) / f32::from(STEPS))
            })
            .collect();
        all.push(points[last]);
        Self::line(&all, width)
    }

    /// Part of a ring. Angles are in degrees, from the right and then clockwise.
    pub fn arc((x, y): Point, radius: f32, [from, to]: [f32; 2], width: f32) -> Self {
        const STEPS: u8 = 48;
        let point = |i: u8| {
            let angle = (from + (to - from) * f32::from(i) / f32::from(STEPS)).to_radians();
            (x + radius * angle.cos(), y + radius * angle.sin())
        };
        Self::line(&(0..=STEPS).map(point).collect::<Vec<_>>(), width)
    }

    /// Both shapes together.
    pub fn and(mut self, other: Self) -> Self {
        self.0.extend(other.0);
        self
    }

    fn changed(self, change: impl Fn(Point) -> Point) -> Self {
        let outlines = self.0.into_iter();
        Self(outlines.map(|outline| wound(outline.into_iter().map(&change).collect())).collect())
    }

    pub fn moved(self, dx: f32, dy: f32) -> Self {
        self.changed(|(x, y)| (x + dx, y + dy))
    }

    /// Turns clockwise around a point, by an angle in degrees.
    pub fn turned(self, (cx, cy): Point, degrees: f32) -> Self {
        let (sin, cos) = degrees.to_radians().sin_cos();
        self.changed(|(x, y)| {
            let (x, y) = (x - cx, y - cy);
            (cx + x * cos - y * sin, cy + x * sin + y * cos)
        })
    }

    /// The same once more on the other side.
    pub fn both(self) -> Self {
        let other = self.clone().changed(|(x, y)| (-x, y));
        self.and(other)
    }
}
