//! Fills shapes with smooth edges.

use crate::Drawing;
use crate::shape::{Point, Shape};

/// The tones that figures are made of. Their colors are chosen later.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Light,
    Middle,
    Deep,
    Accent,
    /// Takes the figure away again, down to the ground.
    Ground,
}

use Tone::Ground;

/// Lines per row of pixels that are looked at. Along a line, edges are exact.
const LINES: usize = 7;

struct Edge {
    top: f32,
    bottom: f32,
    /// Where it is at `top`, and how it goes on from there.
    x: f32,
    slope: f32,
    way: i32,
}

pub struct Canvas(pub(crate) Drawing);

impl Canvas {
    pub fn new(size: usize) -> Self {
        Self(Drawing { size, tones: vec![[0.0; 4]; size * size] })
    }

    pub fn fill(&mut self, tone: Tone, shape: &Shape) {
        self.paint(tone, 1.0, shape, None);
    }

    /// Lets some of what is there shine through.
    pub fn tint(&mut self, tone: Tone, strength: f32, shape: &Shape) {
        self.paint(tone, strength, shape, None);
    }

    /// Only the part of a shape that is inside of another one.
    pub fn inside(&mut self, within: &Shape, tone: Tone, strength: f32, shape: &Shape) {
        self.paint(tone, strength, shape, Some(within));
    }

    fn paint(&mut self, tone: Tone, strength: f32, shape: &Shape, within: Option<&Shape>) {
        let covered = self.coverage(shape);
        let within = within.map(|within| self.coverage(within));
        for (i, (pixel, covered)) in self.0.tones.iter_mut().zip(covered).enumerate() {
            let amount = covered * strength * within.as_ref().map_or(1.0, |within| within[i]);
            if amount <= 0.0 {
                continue;
            }
            for (k, part) in pixel.iter_mut().enumerate() {
                let wanted = if tone != Ground && k == tone as usize { 1.0 } else { 0.0 };
                *part += (wanted - *part) * amount;
            }
        }
    }

    /// How much of each pixel is covered by a shape.
    fn coverage(&self, shape: &Shape) -> Vec<f32> {
        let size = self.0.size;
        let place = |(x, y): Point| ((x + 1.0) / 2.0 * size as f32, (y + 1.0) / 2.0 * size as f32);
        let mut edges = Vec::new();
        for outline in &shape.0 {
            for (i, &from) in outline.iter().enumerate() {
                let (a, b) = (place(from), place(outline[(i + 1) % outline.len()]));
                let (upper, lower, way) = if a.1 < b.1 { (a, b, 1) } else { (b, a, -1) };
                if upper.1 < lower.1 {
                    let slope = (lower.0 - upper.0) / (lower.1 - upper.1);
                    edges.push(Edge { top: upper.1, bottom: lower.1, x: upper.0, slope, way });
                }
            }
        }
        let mut covered = vec![0.0; size * size];
        let mut crossings: Vec<(f32, i32)> = Vec::new();
        for (row, pixels) in covered.chunks_mut(size).enumerate() {
            let is_near = |edge: &&Edge| edge.top < row as f32 + 1.0 && edge.bottom > row as f32;
            let near: Vec<&Edge> = edges.iter().filter(is_near).collect();
            if near.is_empty() {
                continue;
            }
            for line in 0..LINES {
                let y = row as f32 + (line as f32 + 0.5) / LINES as f32;
                crossings.clear();
                let crossed = near.iter().filter(|edge| edge.top <= y && y < edge.bottom);
                crossings.extend(crossed.map(|edge| (edge.x + (y - edge.top) * edge.slope, edge.way)));
                crossings.sort_by(|a, b| a.0.total_cmp(&b.0));
                let mut depth = 0;
                for pair in crossings.windows(2) {
                    depth += pair[0].1;
                    if depth != 0 {
                        cover(pixels, pair[0].0, pair[1].0);
                    }
                }
            }
        }
        covered
    }
}

/// Adds one line from `from` to `to` to a row of pixels.
fn cover(pixels: &mut [f32], from: f32, to: f32) {
    let (from, to) = (from.max(0.0), to.min(pixels.len() as f32));
    if from >= to {
        return;
    }
    let (first, last) = (from as usize, (to.ceil() as usize).min(pixels.len()));
    for (i, pixel) in pixels.iter_mut().enumerate().take(last).skip(first) {
        let part = to.min(i as f32 + 1.0) - from.max(i as f32);
        *pixel = (*pixel + part / LINES as f32).min(1.0);
    }
}
