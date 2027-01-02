//! Looks at the finished program file, as Windows does.

/// A pinned Rustle had no icon, because only its window had one.
#[test]
fn the_program_carries_its_icon() {
    let program = std::fs::read(env!("CARGO_BIN_EXE_rustle")).unwrap();
    let number = |at: usize| u32::from_le_bytes(program[at..at + 4].try_into().unwrap()) as usize;
    let header = number(0x3C);
    let sections = usize::from(u16::from_le_bytes([program[header + 6], program[header + 7]]));
    let table = header + 24 + usize::from(u16::from_le_bytes([program[header + 20], program[header + 21]]));
    let resources = (0..sections)
        .map(|index| table + index * 40)
        .find(|&at| program[at..].starts_with(b".rsrc\0"))
        .map(|at| &program[number(at + 20)..][..number(at + 16)])
        .expect("the program has no resources");
    for size in [16, 24, 32, 48, 256] {
        // Rows are stored from the bottom up, in the order blue, green, red. The one in the middle is on the tile.
        let row = (size * size / 2 * 4) as usize;
        let middle: Vec<u8> = rustle_mark::render(size)[row..row + size as usize * 4]
            .chunks(4)
            .flat_map(|pixel| [pixel[2], pixel[1], pixel[0], pixel[3]])
            .collect();
        assert!(resources.windows(middle.len()).any(|part| part == middle), "no icon with {size} pixels");
    }
}

/// What an older Rustle asks a new one before it gives up its place.
#[test]
fn the_program_says_that_it_works() {
    let check = |version: &str| {
        let program = env!("CARGO_BIN_EXE_rustle");
        std::process::Command::new(program).args(["--check", version]).status().unwrap().success()
    };
    assert!(check(env!("CARGO_PKG_VERSION")));
    assert!(!check("99.0.0"), "the release would have the wrong program");
}
