//! Small QR codes, so that a phone can open an invitation right from the screen.
//! Follows ISO/IEC 18004, but only as far as a short link needs it.

/// Bytes for the text and for corrections in each block, and how many blocks there are, for
/// codes from 21 to 41 modules wide. Up to 15 % of such a code may be unreadable.
const SIZES: [(usize, usize, usize); 6] =
    [(16, 10, 1), (28, 16, 1), (44, 26, 1), (32, 18, 2), (43, 24, 2), (27, 16, 4)];

/// The dark and light squares of a code.
pub struct Code {
    pub size: usize,
    dark: Vec<bool>,
    /// Part of the frame that every code has, so no text goes there.
    fixed: Vec<bool>,
}

impl Code {
    /// `None` if the text is longer than 106 bytes.
    pub fn new(text: &str) -> Option<Self> {
        let text = text.as_bytes();
        let version = SIZES.iter().position(|(data, _, blocks)| text.len() + 2 <= data * blocks)?;
        let mut code = Self::frame(version + 1);
        code.fill(&codewords(text, SIZES[version]));
        let masked = |mask| {
            let mut code = Self { size: code.size, dark: code.dark.clone(), fixed: code.fixed.clone() };
            code.mask(mask);
            code
        };
        (0..8).map(masked).min_by_key(Self::penalty)
    }

    pub fn is_dark(&self, x: usize, y: usize) -> bool {
        self.dark[y * self.size + x]
    }

    fn set(&mut self, x: usize, y: usize, dark: bool) {
        let at = y * self.size + x;
        (self.dark[at], self.fixed[at]) = (dark, true);
    }

    /// What helps a camera to find the code and its grid.
    fn frame(version: usize) -> Self {
        let size = 17 + 4 * version;
        let mut code = Self { size, dark: vec![false; size * size], fixed: vec![false; size * size] };
        for i in 0..size {
            code.set(6, i, i % 2 == 0);
            code.set(i, 6, i % 2 == 0);
        }
        for (x, y) in [(3, 3), (size - 4, 3), (3, size - 4)] {
            code.rings(x, y, 4, [2, 4]);
        }
        if version > 1 {
            code.rings(size - 7, size - 7, 2, [1, 1]);
        }
        code.name_mask(0); // Keeps the place free.
        code
    }

    /// Squares around each other, of which those at the distances in `light` are light.
    fn rings(&mut self, x: usize, y: usize, reach: usize, light: [usize; 2]) {
        for (i, k) in (0..=2 * reach).flat_map(|i| (0..=2 * reach).map(move |k| (i, k))) {
            let far = i.abs_diff(reach).max(k.abs_diff(reach));
            if let (Some(x), Some(y)) = ((x + i).checked_sub(reach), (y + k).checked_sub(reach))
                && x < self.size
                && y < self.size
            {
                self.set(x, y, !light.contains(&far));
            }
        }
    }

    /// Writes down which mask is used, twice and with corrections of its own.
    fn name_mask(&mut self, mask: u32) {
        let rest = (0..10).fold(mask, |rest, _| (rest << 1) ^ ((rest >> 9) * 0x537));
        let bits = (mask << 10 | rest) ^ 0x5412;
        let bit = |i: usize| bits >> i & 1 == 1;
        let end = self.size - 1;
        for i in 0..15 {
            let (x, y) = match i {
                0..=5 => (8, i),
                6 | 7 => (8, i + 1),
                8 => (7, 8),
                _ => (14 - i, 8),
            };
            self.set(x, y, bit(i));
            let (x, y) = if i < 8 { (end - i, 8) } else { (8, end - 14 + i) };
            self.set(x, y, bit(i));
        }
        self.set(8, end - 7, true);
    }

    /// Two columns at a time from the right, up and down in turns.
    fn fill(&mut self, codewords: &[u8]) {
        let mut bits = codewords.iter().flat_map(|byte| (0..8).rev().map(move |i| byte >> i & 1 == 1));
        let columns = (7..self.size).rev().step_by(2).chain([5, 3, 1]);
        for (turn, right) in columns.enumerate() {
            for i in 0..self.size {
                let y = if turn % 2 == 0 { self.size - 1 - i } else { i };
                for x in [right, right - 1] {
                    let at = y * self.size + x;
                    if !self.fixed[at] {
                        self.dark[at] = bits.next().unwrap_or(false);
                    }
                }
            }
        }
    }

    /// Turns part of the squares around, so that no large areas look the same.
    fn mask(&mut self, mask: u32) {
        for (y, x) in (0..self.size).flat_map(|y| (0..self.size).map(move |x| (y, x))) {
            let turns = match mask {
                0 => (x + y) % 2 == 0,
                1 => y % 2 == 0,
                2 => x % 3 == 0,
                3 => (x + y) % 3 == 0,
                4 => (x / 3 + y / 2) % 2 == 0,
                5 => x * y % 2 + x * y % 3 == 0,
                6 => (x * y % 2 + x * y % 3) % 2 == 0,
                _ => ((x + y) % 2 + x * y % 3) % 2 == 0,
            };
            let at = y * self.size + x;
            self.dark[at] ^= turns && !self.fixed[at];
        }
        self.name_mask(mask);
    }

    /// How hard the code is to read for a camera.
    fn penalty(&self) -> usize {
        let mut sum = 0;
        let line = |i: usize, along: bool| {
            (0..self.size).map(move |k| if along { self.is_dark(k, i) } else { self.is_dark(i, k) })
        };
        for squares in (0..self.size).flat_map(|i| [line(i, true), line(i, false)]) {
            let squares: Vec<bool> = squares.collect();
            // Long runs of one color.
            sum +=
                squares.chunk_by(|a, b| a == b).map(|run| if run.len() < 5 { 0 } else { run.len() - 2 }).sum::<usize>();
            // What looks like one of the three corners, with a light side.
            let corner = [true, false, true, true, true, false, true];
            let is_light = |from: usize| squares.iter().skip(from).take(4).all(|dark| !dark);
            for (at, _) in squares.windows(7).enumerate().filter(|(_, part)| **part == corner) {
                sum += if is_light(at + 7) || is_light(at.saturating_sub(4)) && at >= 4 { 40 } else { 0 };
            }
        }
        for (y, x) in (1..self.size).flat_map(|y| (1..self.size).map(move |x| (y, x))) {
            let here = self.is_dark(x, y);
            let same = [(x - 1, y), (x, y - 1), (x - 1, y - 1)].iter().all(|&(x, y)| self.is_dark(x, y) == here);
            sum += if same { 3 } else { 0 };
        }
        // Too much of one color.
        let (dark, all) = (self.dark.iter().filter(|dark| **dark).count(), self.dark.len());
        sum + (dark * 20).abs_diff(all * 10) / all * 10
    }
}

/// The text with its length and the corrections, in the order in which it is drawn.
fn codewords(text: &[u8], (data, correction, blocks): (usize, usize, usize)) -> Vec<u8> {
    let room = data * blocks;
    // Four bits say that bytes follow, eight say how many. So everything is half a byte off.
    let mut bytes = vec![0x40 | (text.len() >> 4) as u8, (text.len() << 4) as u8];
    for byte in text {
        *bytes.last_mut().expect("never empty") |= byte >> 4;
        bytes.push(byte << 4);
    }
    let filling = [0xEC, 0x11].into_iter().cycle().take(room - bytes.len());
    bytes.extend(filling);
    let corrections: Vec<Vec<u8>> = bytes.chunks(data).map(|block| corrections(block, correction)).collect();
    let texts = (0..data).flat_map(|i| bytes.iter().skip(i).step_by(data).copied().collect::<Vec<u8>>());
    texts.chain((0..correction).flat_map(|i| corrections.iter().map(move |block| block[i]))).collect()
}

/// Multiplies two numbers of the field with 256 elements that QR codes use.
fn times(a: u8, b: u8) -> u8 {
    let step = |product: u16, bit: u32| {
        let doubled = (product << 1) ^ ((product >> 7) * 0x11D);
        doubled ^ (u16::from(b >> bit & 1) * u16::from(a))
    };
    (0..8).rev().fold(0, step) as u8
}

/// Reed-Solomon: the rest after dividing by a polynomial with `count` known roots.
fn corrections(block: &[u8], count: usize) -> Vec<u8> {
    let mut divisor = vec![0; count];
    divisor[count - 1] = 1;
    let mut root = 1;
    for _ in 0..count {
        for i in 0..count {
            divisor[i] = times(divisor[i], root) ^ divisor.get(i + 1).copied().unwrap_or(0);
        }
        root = times(root, 2);
    }
    let mut rest = vec![0; count];
    for byte in block {
        let factor = byte ^ rest[0];
        rest.rotate_left(1);
        rest[count - 1] = 0;
        rest.iter_mut().zip(&divisor).for_each(|(rest, part)| *rest ^= times(*part, factor));
    }
    rest
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw(code: &Code) -> String {
        let row =
            |y: usize| (0..code.size).map(move |x| if code.is_dark(x, y) { '#' } else { '.' }).collect::<String>();
        (0..code.size).map(row).collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn calculates_the_corrections_of_the_standard() {
        // The example in the annex of the standard: "01234567", version 1-M.
        let data = [0x10, 0x20, 0x0C, 0x56, 0x61, 0x80, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11, 0xEC, 0x11];
        assert_eq!(corrections(&data, 10), [0xA5, 0x24, 0xD4, 0xC1, 0xED, 0x36, 0xC7, 0x87, 0x2C, 0x55]);
    }

    #[test]
    fn grows_with_the_text_and_stops_before_it_gets_too_small_to_scan() {
        let size = |length: usize| Code::new(&"x".repeat(length)).map(|code| code.size);
        assert_eq!([0, 14, 15, 42, 43, 62, 84, 106].map(size), [21, 21, 25, 29, 33, 33, 37, 41].map(Some));
        assert_eq!(size(107), None);
    }

    /// Writes codes for a check with another program if `RUSTLE_CODES` names a folder.
    #[test]
    fn every_size_is_complete() {
        let mut sum = 0xCBF2_9CE4_8422_2325_u64;
        for length in [5, 20, 40, 61, 80, 105] {
            let text: String =
                "https://example.com/abcdefghijklmnopqrstuvwxyz0123456789".chars().cycle().take(length).collect();
            let code = Code::new(&text).unwrap();
            assert!(code.is_dark(8, code.size - 8), "always dark");
            draw(&code).bytes().for_each(|byte| sum = (sum ^ u64::from(byte)).wrapping_mul(0x100_0000_01B3));
            if let Some(folder) = std::env::var_os("RUSTLE_CODES") {
                std::fs::write(std::path::Path::new(&folder).join(format!("{length}.txt")), text + "\n" + &draw(&code))
                    .unwrap();
            }
        }
        // Stands for all of them as they were when the other program could read each one.
        assert_eq!(sum, 0x6ECF_0D78_4406_1D94, "{sum:#X}");
    }
}
