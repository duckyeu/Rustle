# Rustle: project and design handbook for coding agents

Rustle is a native Spotify client for Windows 11, written in Rust. It is an independent app with a
design of its own, made for one person who uses it every day with a Premium account ("the owner"
below). The window is drawn with egui on DirectX 12. There is no web view and no JavaScript.

- **The library** (playlists, likes, search, lyrics, people, the DJ) comes from Spotify's private
  services through `librespot-core`, after a sign-in in the browser.
- **The sound** comes from **Soloist**, Spotify's official background player. Rustle downloads it
  from Spotify, starts it without a window, and controls it through a local WebSocket.

[docs/DESIGN.md](docs/DESIGN.md) is the full design contract. It is not loaded by itself:
**open it before you change anything that can be seen or heard.** The code decides if this file and
the code disagree. Then correct this file, and keep it below 30 KB, because Codex cuts off what is
longer than 32 KiB.

## Rules without exception

1. **The owner's Rustle is usually running while you work.** Never stop, start, restart or control
   `Rustle.exe` or `soloist.exe`. Use tests or the demo, and stop only processes that you started
   yourself, by their id.
2. **Never open, copy or print `%LOCALAPPDATA%\Rustle` or `%LOCALAPPDATA%\soloist`.** The sign-in,
   the player's key and the listening history are there. Never ask for a key or password in a chat.
3. **Tests and experiments never contact Spotify and never sign in.** They use the demo's invented
   music, invented JSON and local servers. Only the owner tries things with the real account.
4. **Nothing real in the repository:** no real artists, songs, covers, lyrics, accounts or tokens.
5. **Never copy Spotify's look:** no logo, green, typeface, icons, screens or texts of theirs, also
   not from screenshots. Familiar places are welcome, familiar drawings are not.
6. **Nothing about the listener goes to anybody but Spotify.** No telemetry, no AI services, no other
   lyrics or translation services. GitHub is only asked which version is the newest.
7. **Commit, push or release only when the owner asks for it.** Much of the work may be uncommitted: never
   discard, stash or reset changes that you did not make.
8. **No new crates and no updates without need.** Always build with `--offline`. In `Cargo.lock`,
   `gpu-allocator` has to stay on `windows 0.62`. `cargo update` may move it to the 0.61 that
   `sysinfo` needs, and then `wgpu` does not build.

## What the owner has decided

Settled. Do not ask again, and do not change it on the way to something else.

- The name is Rustle. Windows only. The interface is in English.
- Laid out like the original, so that nobody has to search, but more modern, and clearly not a copy.
- **Animations in basically everything**, without becoming a nuisance. "Bland" and "blank" were
  complaints about early versions. New things need an entrance, a hover and an answer to a press.
- **Settings never interrupt a song, never pause it and never change the volume.** Sound settings
  that need a restart of the player wait for silence, or for the button that says so.
- Pressing a button that opened a page closes it again (settings, lyrics, profile).
- A right click offers more on everything that has a name, and songs can be dragged.
- Letters, language and sharing are at the top right of the lyrics page. The settings only turn lyrics on and off.
- Lyrics and crossfade are off by default. Until the sound settings
  are touched, Spotify's own choices apply.
- The DJ is Spotify's own, with his voice. Rustle's local DJ is an option and the stand-in. He
  speaks between songs, never over them.
- Pictures of the profile and of playlists are saved on Spotify, not only in Rustle.
- No loading screen: the window opens full, from what was remembered last time.
- Spotify refused to unlock songs for an own decoder, so Soloist makes the sound. The owner knows
  that the private services are not meant for other apps, and has accepted that.
- No offline downloads.

**Offered, not chosen, so do not build them unasked:** keeping queue and window over a restart, play
next and reordering the queue, a mini player, a sleep timer, song notifications, global hotkeys, light
and black themes, searching inside playlists, finding duplicates, podcasts.

## Commands

From the root of the repository, in PowerShell or Git Bash. Toolchain: stable MSVC (written with 1.99,
at least 1.90). Each kind of build has a folder of its own, so that they never wait for each other.

```
cargo fmt --all --check
cargo clippy --offline --all-targets --workspace --target-dir target/clippy -- -D warnings
cargo test --offline --workspace --target-dir target/app
```

All three have to pass before you call something done. They can run side by side. The first build
takes minutes, later ones about a minute. Some window tests wait for real animations.

```
cargo test --offline -p rustle-app --target-dir target/app lyrics_follow_the_song
cargo run --offline -p rustle-app --target-dir target/app -- --demo
```

The first line runs one test, by a part of its name. The second opens the demo: invented music, a
silent player, nothing saved, no contact with Spotify. It may run beside the real Rustle.

**Look at what you changed.** Tests save pictures if `RUSTLE_SHOTS` names an existing folder:

```powershell
New-Item -ItemType Directory -Force target\shots | Out-Null
$env:RUSTLE_SHOTS = "$PWD\target\shots"
cargo test --offline -p rustle-app --target-dir target/app shots::people
Remove-Item Env:RUSTLE_SHOTS
```

**Build and install** (the owner starts `dist\Rustle.exe`, also with Windows, so its path has to stay):

```powershell
powershell -ExecutionPolicy Bypass -File tools\release.ps1 0.2.0 "Test" -DryRun   # the version in Cargo.toml
if ($LASTEXITCODE -ne 0) { throw 'not built, nothing installed' }
Move-Item -Force dist\Rustle.exe target\Rustle-previous.exe
Copy-Item target\release-app\upload\Rustle.exe dist\Rustle.exe
```

The script runs all checks and keeps the name of the Windows user out of the program, which a plain `cargo build` does not.

A running program can be renamed but not overwritten. If `target\Rustle-previous.exe` is in use, move
the old one to another name. The owner gets the new version after closing Rustle and starting it again: say so. If the program
is in use, do not close it for them.

**Versions and releases.** The version is in the root `Cargo.toml` and nowhere else. Every installed Rustle fetches the
newest release of `duckyeu/Rustle` on GitHub whose tag is `vX.Y.Z`. One script does everything: checks, build, installing,
commit, tag, push, upload. **It publishes to the world, so only run it when the owner says so.** `-DryRun` stops before that.

```
powershell -ExecutionPolicy Bypass -File tools\release.ps1 0.3.0 "What is new, in a sentence."
```

**Clean up now and then.** `target` once grew to 50 GB, because old builds are never removed. Everything in it can be
deleted except `Rustle-previous.exe`. The next build then takes minutes instead of one. Do not add more build folders.

## Where things are

| Crate | What it is |
|---|---|
| `rustle-core` | Plain types without I/O: `music.rs`, `uri.rs`, `engine.rs` (`Command`, `Event`, `Engine`), `tuning.rs` (sound settings), `sound.rs` (for an own decoder, mostly unused) |
| `rustle-engine` | `soloist/`: `mod.rs` (process, socket, restarts), `brain.rs` (all decisions, without clock or threads), `brain/shared.rs` (groups), `install.rs` + `signature.rs` (download and check), `tuning.rs` (Soloist's settings file) |
| `rustle-spotify` | `lib.rs` (interface: `Library`, `News`, `Change`, `Source`), `reader.rs` (thread, requests), `edits.rs` (changes), `convert.rs`, `signin.rs`, `dj.rs`, `lyrics.rs`, `stats.rs` (play counts, rankings), `together.rs`, `covers.rs`, `pictures.rs` (uploads) |
| `rustle-win` | Windows: tray, single instance, media keys, taskbar, speech, loudness meter (`ear.rs`), romanization (`latin.rs`), DPAPI (`secret.rs`), file picker, autostart. `hotkey.rs`, `jumplist.rs`: written, not connected |
| `rustle-app` | The program `rustle.exe`: state, pages, demo, window tests |
| `rustle-motion` | The maths of the DJ's wave (`swoosh`), of opening and closing (`whirl`), and springs |
| `rustle-mark`, `rustle-avatars` | The app's mark (`rustle-app/build.rs` puts it into `rustle.exe`, where a pinned Rustle takes its icon from) and the 24 ready-made profile pictures, drawn in code |
| `rustle-store` | Empty |

`tools/account-check` is a workspace of its own that once asked whether Spotify unlocks songs.
`tools/rustle-playback-check.exe` (source: `rustle-engine/examples/soloist_check.rs`) is where the owner
enters the player's key. Do not run either of them. Their `.exe` files exist only on the owner's computer, because they contain
the name of the Windows user. The repository is public: nothing with that name or a private mail address may get into it.

Inside `rustle-app/src`:

- **Start and state:** `main.rs`, `app.rs` (`App`, `Action`, `Msg`, `View`, `Page`) and `app/`:
  `booth` (the DJ at work), `words` (lyrics), `people` (following, who can see playlists), `face` (own
  picture), `together`, `stats`, `shelf` (what the next start shows), `updates`. Also `queue`, `dj` (local DJ and
  the history), `discover` (mixes), `stats` (numbers), `settings`, `playback` (gets Soloist ready), `update` (new versions from GitHub).
- **Drawing:** `ui.rs` (frame, bars, library, player, DJ stage, shared helpers, and `page` + `header` for every playlist,
  album, search and artist; an artist's page has ten songs, all of them are in `Source::Songs`),
  `browse` (Home, Discover, Albums, cards), `lyrics`, `profile`, `circle` (lists of people, follow
  button), `statistics` + `charts`, `friends` + `qr`, `chooser` + `figures` (picture chooser), `dialog`,
  `menu`, `moods` (scenes on Discover), `sky` (landscape on Home), `flight` (flying covers), `whirl`,
  `theme` (colors, fonts, icons), `anim` (movement and light), `art` (textures), `languages`.
- **Trying it:** `demo.rs`, and `shots.rs` + `shots/` (tests that drive the real window).

Names worth knowing: a *shelf* is a row of cards, but `app/shelf.rs` is the remembered library. The
*booth* is the DJ's state, the *stage* is his page. A *circle* is a list of followers or followed. A
*wash* is the set of colors taken from a cover. `notice` stays until it is solved, `said` is a message
for a moment. *Swoosh*: the DJ's wave. *Whirl*: opening and closing the window.

## How it works

**One direction.** `ui::draw(app, ui)` reads `App` and collects a `Vec<Action>`. After the frame, `App::act`
carries out each one. Pages get `&App` and never change it. Everything else arrives as `Msg` through
`Post`, which any thread may use and which wakes the window: `News` from Spotify, `Event` and `Stage` from
the player, `SystemEvent` from Windows. `App::receive` takes them in and then does what is due.

**Two entrances.** `eframe::App::logic` runs always, `ui` only while the window can be seen. Whatever has
to go on in a minimized window belongs in `logic`, which means in `App::receive`.

**Nothing blocks.** No network, disk or decoding on the UI thread. `Engine::send` and all functions of
`Library` return at once. Something that is due later uses `App::is_due`, which also wakes the window.

**Changes show at once.** `App::act` changes what is seen, `App::change` sends it, `App::changed` keeps it,
and `App::not_changed` takes it back and says why. That is so for likes, saved albums, following, moved songs, a
playlist added to the library and the own picture. All other changes to playlists show in `App::changed`, once
Spotify has answered. While changes are unanswered, closing hides the
window, and the program stays for up to 150 seconds.

**Signing out** empties everything that belongs to the account (`App::forget`). Late answers are ignored
(`is_gone`), and `rustle-spotify` shuts its `Gate`. Every new piece of account data has to be cleared
in `App::clear` too.

**The demo** answers the same questions from `demo.rs`, mostly at once. `is_demo` guards every file and
every request. A new request needs an answer there, or tests cannot reach the feature.

**Files** in `%LOCALAPPDATA%\Rustle`: `settings.json`, `history.jsonl` (a line per song heard), `recent.json`,
`library.json` (for the next start), `sign-in` (encrypted for the Windows user), `covers\`, `soloist\`.
Settings, library and covers are written beside the old file and then renamed; the others are overwritten or
appended to. Older files must stay readable: new fields get `#[serde(default)]`, also in `Playlist`, `Track`, `AlbumRef`,
`Someone`, `Listed`, `Swap` and `Recent`, which are in these files. One missing field empties the whole file.

### Playback

- Alone, the app owns the queue. `Command::Load` starts a song and `SetNext` says what follows. Soloist can only
  append, so `brain.rs` hands the next song over 15 s before the end. If plans change after that, it
  steps in 200 ms before the end. To stop between two songs, it pauses 500 ms before the end.
- **Soloist never says that a song cannot be played.** It goes on with one of its own. `brain.rs` recognises that (another
  song instead of the wanted one, one that is left unheard, silence) and says `Problem::Unavailable`. `App::pass_over` then
  takes only that song out of the queue. A song that Spotify plays from another release is known by title and artist
  (`Command::Name`). After five misses in a row Rustle stops and says so. A pause
  holds: what is skipped after it starts no music.
- `brain.rs` is pure: messages and the time go in, commands and events come out. Test new behavior in
  `brain/tests.rs`. `tests/soloist.rs` runs the whole engine against `examples/fake_soloist.rs`.
- Quality, loudness, equalizer and crossfade are read by Soloist only when it starts. So `Tune` restarts
  it, and `App::save_and_tune` waits for 2 s of silence. After a start, the listener's volume is put back,
  because Soloist begins with one of its own.
- A build of Soloist expires after 90 days (exit code 10), and Rustle fetches the next one. It only runs
  a file that is signed by "Spotify AB".
- In a group (`Role::Host` or `Guest`) Spotify leads: nothing is timed, the host hands over one song as soon as none
  waits, and next is `Command::Skip`. The songs belong to everybody. `App::is_shared` guards what one
  person must not do then, such as calling the DJ or restarting the player.

- The DJ's voice does not come from Soloist: `speech.rs` plays it. `App::loudness` (`app/booth.rs`) says how loud, `boost`
  stops at the recording's own peak, and `ear.rs` learns the player's slider.

### Updates

`update.rs` asks GitHub with the `curl.exe` of Windows, 20 s after the start and then every six hours. It takes only a higher
version, from this repository, with the right size and SHA-256. The new program must then draw a picture (`Rustle.exe --check
X.Y.Z`, no window) before it takes the place of the old one, which is renamed to `Rustle.old.exe`. The next start uses it. Nothing
restarts by itself. Demo, debug builds and everything below `target` never update. `--check` has to work in every release. Releases are not
signed: whoever can publish in the repository can replace Rustle.

### Spotify

- `Library` has one thread of its own with a small runtime. Reading runs side by side, changes run
  one after the other. A change is sent **once**: a repeated one could add a song twice. If nobody knows
  whether it worked, the answer is `Outcome::Unclear`, and Rustle says so.
- These services have no documentation and may change on any day. Treat every answer as damaged until
  it is checked: limits for size, number and time, no `unwrap`, a plain sentence if something is
  missing. One part that fails must not take others along.
- Spotify's lists lag behind by minutes: an answer must not undo what was just changed (`Wish` in `people.rs`, `Swap` in
  `face.rs`). The list of playlists has no such guard yet.
- Most fragile: the query fingerprints `ALBUM`, `ARTIST`, `FAVOURITES` (`stats.rs`: play counts, rankings) and `PEOPLE`
  (`edits.rs`: following people). Spotify changes them at times, and only the owner can look up new ones: in the browser's
  network tools on the web player, as `sha256Hash` beside the same `operationName`. Also fragile: `dj.rs` (songs and voice)
  and `lyrics.rs` (words and translations). All of them have to fail quietly: without them only the numbers, the DJ or
  the words are missing.
- Pictures are only loaded from Spotify's own hosts, and links from outside are checked in `together.rs`.
- Be modest with requests. Look-ups in the background run slowly, one at a time, and stop after errors.

## The design in short

**Character:** warm ink and oxidised copper, wind and leaves. Dark. One accent at a time, everything else is
quiet. **No green.** Colors live in `theme.rs` (used as `t::COPPER`), never as numbers in a page:

| Name | Color | For |
|---|---|---|
| `WINDOW` / `PANEL` / `MENU` | `#120F0E` / `#1A1614` / `#171210` | ground, panels, menus and dialogs |
| `RAISED` / `HOVER` / `ACTIVE` | `#241E1B` / `#2E2723` / `#3A312C` | surfaces, under the pointer, chosen |
| `TEXT` / `SECOND` / `MUTED` | `#F6EFEA` / `#BDB0A7` / `#AA9D93` | words, by importance |
| `COPPER` / `APRICOT` / `RUST` | `#F08A5D` / `#FFB98A` / `#9C3D16` | accent, highlight on it, deep tone |
| `ON_COPPER` / `DANGER` | `#1B0E07` / `#FF8078` | words on copper, deleting |

All words reach 4.5:1 on every surface. Colors of covers tint the surroundings: `t::behind_words` keeps
them dark enough. A cover itself is always shown whole: never cropped, covered, turned or blurred.

**Type:** Segoe UI from Windows. `t::regular` for words, `t::bold` (Semibold) for names and titles, `t::heavy` for the
one main thing. Page title 34, shelf title 21, title in a card 15.5, names 14.5, explanations 13, small 12.5.

**Shape:** panels float with 14 px corners and 8 px gaps. Controls have 10 px corners. Play is a rounded
square, not a circle. Icons are drawn in code (`t::Icon`), on a grid from -1 to 1.

**Arrangement:** top bar 56 px (back, forward, search, friends, settings, own picture), library 264 px on the
left, the page, a panel of 296 px on the right (now playing and queue), player 88 px at the bottom.

**Every window size** down to 860 x 560 has to work. Below 1164 px the right panel is closed and lies on the
page when it is called. Nothing that Rustle says is cut off or ends in "…": explanations take a second
line. Only names may be shortened. `shots/layout.rs` checks every page in four widths.

**Movement:** things glide, lean and settle; they come from somewhere and go somewhere. They can be
interrupted and never block input. Covers fly from card to page and from song to queue. A new song pushes the
old cover away. The line of the song waves while it plays. The DJ comes in a wave from his button. The window
comes and goes in a whirl that has no side. With `app.reduced` everything is a short fade or stands still:
**every animation needs that case.** When nothing moves, nothing is drawn.

**Words:** short, plain sentences in the present. No exclamation marks, no jargon, no blame. An error says
what happened and what to do next. "Rustle" does things, "Spotify" answers. Never claim more than is known:
"about", "at least", "Spotify has not answered". Nothing is called saved or private before it is.

**Keyboard and screen readers:** everything can be reached with Tab and arrows, shows a copper ring, and scrolls
into view. Everything that can be pressed has a name (`press` and `icon_button` ask for one). Escape closes what
is on top, and only that. Keys: Space, M, Ctrl+arrows (songs, volume), Ctrl+K or L (search), Ctrl+S, R, D, J, N,
Ctrl+comma, Alt+arrows and the side buttons of the mouse (pages), Alt+Shift+B (like), F11 (lyrics).

**Lyrics:** each line is a block in this order: the words, how they sound (romanization), what they mean
(translation, smaller and warmer). No two texts ever touch, not even while they move: a text grows together
with its room. `shots/words.rs` checks every single picture.

**In DESIGN.md, but not built:** the Paper and Midnight themes and the colors patina and like (hearts are copper),
the mini player, a list of devices, a command palette, sorting, resizing and the narrow form of the library,
several selected songs, resizable columns, Ctrl+F, Mica, shows, jump list, hotkeys, song notifications. Those
are directions, not missing work.

## Drawing with egui

Pages are painted by hand at exact places, not with egui's layouts. Use what is there:

- `ui.rs`: `press`, `icon_button`, `text_button`, `input_line`, `slider`, `cover`, `shaped_cover`, `portrait`, `song_line`,
  `song_heart`, `names` and `link` (names that lead to their page), `right_click`, `card_menu`, `layer` (own opacity),
  `part` (own clip), `focus`, `into_view`, `grouped` (1,234). `t::line` writes one line and cuts it with
  "…" (for names only), `t::lines` takes as many as it needs (for sentences), `browse::shelf` a row of cards,
  `circle::follow_button` follows, `Menu` draws every menu, `App::say` shows a message.
- `anim.rs`: `arrive` (entrance, with a delay per element), `glide` (a number follows its goal), `light` (under the
  pointer), `reaction` + `ripple` (answer to a press), `glow`, `waiting` (placeholder), `orbit` (busy).

What has gone wrong before:

- Never call `ui.input`, `ui.ctx()` or anything like it inside `ui.data_mut(...)` or `ui.memory_mut(...)`: deadlock.
- Text of size 0 panics. Something that grows from nothing starts at a small size or is not drawn yet.
- `animate_value_with_time` only moves while it is called in every frame.
- Screens run at up to 240 Hz. Short movements ask for the next frame. Lasting ones use
  `request_repaint_after(16 ms)` or `33 ms`, and stop when nobody looks. `stable_dt` is only true if the last frame
  asked for an immediate repaint.
- `gained_focus` misses the arrow keys: use `ui::arrived`. Buttons that only appear under the pointer are `shy_button`s.
- What lies behind the DJ's stage is drawn into a disabled `Ui`. Ask `ui.is_enabled()` before you use raw input there.
- What is not drawn cannot get the focus. Long lists draw only what is on screen, plus one row on each side.
- A click does not focus a button. `Sense::click()` can be focused, `Sense::CLICK | Sense::DRAG` cannot.
- `Painter::with_clip_rect` only narrows. What is painted or sensed later lies on top.
- The second click of a double click must not hit the new page: `browse::second_click`.
- Colors with opacity: `color.gamma_multiply(part)`, `t::mix(a, b, part)`.

## Tests

- **Every fix comes with a test that fails without it.** Try that: put the mistake back, see it fail, restore.
- Decisions are tested without a window: `brain/tests.rs`, `queue.rs`, `dj.rs`, `stats.rs`, `app.rs`. Answers of Spotify
  are tested with invented JSON or protobuf, also cut off, empty and absurd ones.
- The window is tested in `shots.rs` and `shots/`: `window()` opens the demo with 1280 x 820. Press things with
  `window.get_by_label("Play all").click()` and `window.run_steps(4)`, or call `window.state_mut().app.act(...)`.
  `until` waits for something, `settled` lets everything arrive and saves a picture, `film` saves a series.
- A new page slides in for a moment. Tests that press something on it at once first set
  `window.state_mut().app.view_at -= Duration::from_secs(2)`, as `open` in `shots/layout.rs` does.
- A new page or dialog also belongs into `everything_fits_and_nothing_overlaps`.
- Tests use DirectX 12 only, as the program does. The default starts Vulkan as well, which has crashed here.
- Tests share one process. Do not change environment variables or the current folder.

## Style of the code

- Edition 2024. `rustfmt.toml` (120 columns) is in `rustle-app`, `-engine`, `-spotify` and `-avatars`; the other crates use
  the defaults. Clippy without warnings: no dead code, at most 7 arguments.
- Small functions, early returns, `let ... else`, iterators where they read well. Plain names (`is_lost`, `wanted`,
  `shown`) instead of abbreviations. No abstraction that only one place needs.
- Doc comments are full sentences and say **why**, or what somebody could get wrong. No comments that repeat code.
  `unsafe` only in `rustle-win` and `rustle-engine`, each block with a `SAFETY:` comment.
- No panic because of anything from outside: network, files, clipboard, dropped files, Windows.
- Errors for the listener are `Arc<str>` sentences that can be shown as they are.
- Constants carry their reason in a comment. Fixtures have obviously invented names.

## How to add something

**Something to press:** a variant in `Action`, what it does in `App::act`, the button in the page, its entry in the
right-click menu, a window test. A shortcut goes into `keys` in `ui.rs`.

**A page:** a variant in `View`, a function `page(app, ui, rect, ..., out)` in a file of its own, a line in `main_panel`,
an entrance with `arrive`, states for waiting, empty and failed (with "Try again"), `shots/layout.rs`.

**Something from Spotify:** a variant in `Ask` and a function of `Library`, the request in `rustle-spotify`, a variant in
`News`, `App::news`, an answer in `demo.rs`, `App::clear`, tests with invented answers.

**A change at Spotify:** a variant in `Change`, sending in `edits.rs`, showing it at once in `App::act`, then `App::changed`
and `App::not_changed`, `demo::change`. Think of: refused, unclear, offline, pressed twice, signed out meanwhile.

**A setting:** a field in `Settings` with a default, an `Action` that sets it and calls `save_soon()`, a section in `settings::page`. It must not touch the music.

Afterwards update [docs/DESIGN.md](docs/DESIGN.md) if a rule is new, and this file if the structure is.

## Where it stands (2 January 2027)

Version 0.2.0. Everything in this file is built, passes the tests and is installed in `dist\Rustle.exe`. `git status` says what is
not committed. The code was reviewed several times, and what was found is fixed. The owner has confirmed with the real account:
signing in, playing, playlists, lyrics, radios and new releases.

**Never tried for real:** skipping songs that Spotify does not play (only against a fake Soloist), and an installed Rustle that
fetches an update. `v0.2.0` is the first release that can update itself, so the one after it is the first try.

**Not tried with the real account yet**, so look here first if the owner reports a problem: Spotify's DJ (songs, voice,
loudness), pictures of profile and playlists, the profile page and those of others, following, followers, who can see
a playlist, translations, listening together, rankings, moving songs, saved albums, folders, crossfade, and
how loud "Loud" is. Japanese kanji are only romanized if Windows has its Japanese language feature.

There is no log, on purpose: ask the owner for the exact words on screen, and search the code for them.

When you report to the owner, use short, plain words: what is different now, how to use it, and what you could not try.
