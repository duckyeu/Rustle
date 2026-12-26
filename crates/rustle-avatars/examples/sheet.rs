//! Draws every picture into one bitmap file, to look at them side by side:
//! `cargo run --release -p rustle-avatars --example sheet -- pictures.bmp 160`

use rustle_avatars::{FIGURES, PALETTES};

const COLUMNS: usize = 6;

fn main() -> std::io::Result<()> {
    let mut arguments = std::env::args().skip(1);
    let file = arguments.next().unwrap_or_else(|| "avatars.bmp".into());
    let size: usize = arguments.next().and_then(|size| size.parse().ok()).unwrap_or(160);
    // One palette for all of them, or the one that each figure likes best.
    let palette: Option<usize> = arguments.next().and_then(|palette| palette.parse().ok());
    let (wide, tall) = (COLUMNS * size, FIGURES.len().div_ceil(COLUMNS) * size);
    let mut sheet = vec![0_u8; wide * tall * 4];
    for (i, figure) in FIGURES.iter().enumerate() {
        let palette = &PALETTES[palette.unwrap_or(figure.palette) % PALETTES.len()];
        let picture = figure.draw(size).colored(palette);
        for (y, row) in picture.chunks(size * 4).enumerate() {
            let from = ((i / COLUMNS * size + y) * wide + i % COLUMNS * size) * 4;
            sheet[from..from + row.len()].copy_from_slice(row);
        }
    }
    std::fs::write(file, bitmap(&sheet, wide, tall))
}

/// Rows from the top down, which a negative height stands for.
fn bitmap(rgba: &[u8], wide: usize, tall: usize) -> Vec<u8> {
    let mut file = b"BM".to_vec();
    let numbers = [54 + rgba.len() as i32, 0, 54, 40, wide as i32, -(tall as i32), 1 | 32 << 16, 0, 0, 0, 0, 0, 0];
    file.extend(numbers.iter().flat_map(|number| number.to_le_bytes()));
    file.extend(rgba.as_chunks::<4>().0.iter().flat_map(|&[r, g, b, a]| [b, g, r, a]));
    file
}
