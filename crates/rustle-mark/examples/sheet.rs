//! Writes the mark at the given size as raw RGBA: `sheet <size> <file>`.
fn main() -> std::io::Result<()> {
    let mut args = std::env::args().skip(1);
    let size = args
        .next()
        .and_then(|a| a.parse().ok())
        .expect("size in pixels");
    std::fs::write(args.next().expect("output file"), rustle_mark::render(size))
}
