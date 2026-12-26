# Rustle: design contract

Rustle is an original desktop music client, written in Rust, that connects to the
listener's own Spotify Premium account. It is not affiliated with Spotify and does
not imitate its look. Everything on screen is either Rustle's own design or the
listener's own library data.

## Originality rules

- The name is **Rustle**. Never use "Spotify", or a name that sounds or is spelled
  like it, as part of the product name. "Works with Spotify" is fine as a plain
  description.
- No Spotify logo, green, typeface, icon, illustration, layout copy or marketing
  text inside Rustle's own interface. Attribution is shown separately, where
  Spotify's branding rules ask for it.
- Every icon and the app mark are drawn for Rustle, or come from an openly licensed
  icon set with its licence included.
- Album artwork is shown whole: not cropped, not covered with text or badges, not
  distorted. Colors may be sampled from it to tint the surroundings.
- Demo mode and tests use invented artists, albums, tracks, cover art and lyrics.
  Never put real song lyrics in the repository.

## Color

Warm ink surfaces with an oxidised-copper accent. No green.
Every text and accent color below measures at least 4.5:1 (WCAG AA) on every
surface of its theme.

| Role          | Ember (dark) | Paper (light) | Midnight (OLED) |
|---------------|--------------|---------------|-----------------|
| window        | `#120F0E`    | `#F4EEE8`     | `#000000`       |
| panel         | `#1A1614`    | `#FFFBF7`     | `#0B0909`       |
| raised        | `#241E1B`    | `#FFFFFF`     | `#171312`       |
| hover         | `#2E2723`    | `#EFE6DE`     | `#221C1A`       |
| active        | `#3A312C`    | `#E4D8CD`     | `#2E2623`       |
| text          | `#F6EFEA`    | `#231A15`     | `#F6EFEA`       |
| text, second  | `#BDB0A7`    | `#5F5148`     | `#BDB0A7`       |
| text, muted   | `#AA9D93`    | `#67594F`     | `#A0938A`       |
| copper        | `#F08A5D`    | `#9C3D16`     | `#F08A5D`       |
| apricot       | `#FFB98A`    | `#8F4A16`     | `#FFB98A`       |
| patina (info) | `#7CC0CF`    | `#1F6675`     | `#7CC0CF`       |
| danger        | `#FF8078`    | `#B3261E`     | `#FF8078`       |
| like          | `#FF7A8A`    | `#B4233C`     | `#FF7A8A`       |
| on copper     | `#1B0E07`    | `#FFFFFF`     | `#1B0E07`       |

## Layout

The arrangement is the one listeners already know from desktop music players, so
nobody has to relearn where things are. The drawing of it is Rustle's own.

- **Title bar:** custom, with back and forward, search and command palette, account.
  Keeps native Windows snap layouts.
- **Left:** library. Playlists, folders, albums, artists and shows, with filter,
  sort and resize, and a compact icon-only width.
- **Center:** the current page. Its header is tinted by a color sampled from the
  artwork, never by covering or cropping the artwork itself.
- **Right:** one panel that switches between now playing, queue, lyrics and
  devices. Can be hidden.
- **Bottom:** player bar with track, transport, seek, volume and output device.
- **Mini player:** a separate always-on-top window.

### Familiar to use, original to look at

Someone who has used Spotify for years should find everything on the first try, and
should also see at a glance that this is a different app.

Familiar, because it is how people already work with a music library:

- dark by default, with the library always in reach on the left
- filter chips, a text filter and sorting above the library list
- Home as shelves of covers; at most 20 items per shelf, with a way to see the rest
- album, artist and playlist pages with a large header and one main play button
- song lists with number, title, artist, album, date added and length, which can be
  sorted, resized, multi-selected and dragged
- now playing and queue in one side panel, and the player across the bottom
- the usual keys: Space, Ctrl+K, Ctrl+L, Ctrl+F, Ctrl+S, Ctrl+R, Ctrl+N, M

Rustle's own, without exception: name, mark, icons, colors, shapes, type, spacing,
motion and every word on screen. Never trace, sample or rebuild Spotify's artwork,
icons or screens, and do not work from screenshots of them.

Shape: panels float on the window background with 14 px corners and an 8 px gap.
Controls use 10 px corners. Transport buttons are rounded squares rather than
circles. One accent color at a time; everything else stays quiet.

## Windows only

Rustle targets Windows 11 (and 10 where the feature exists) and uses the system
directly instead of a cross-platform layer:

- media keys, the volume flyout and lock-screen controls
- taskbar thumbnail buttons and progress, jump list, tray icon
- Mica backdrop, dark title bar, rounded corners, snap layouts
- native notifications, global hotkeys, start with Windows
- one running instance; a second launch hands its request to the first
- sign-in tokens encrypted for the current Windows user

## Principles

1. **Fast is a feature.** Nothing blocks the interface: no network, disk or decoding
   work on the UI thread, and close to zero CPU when idle.
2. **Never lose the listener's place.** Back and forward restore scroll position,
   filters and selection.
3. **Everything is reachable from the keyboard**, with a visible focus ring.
4. **Say what happened.** Every failure has a plain sentence and a next step.
5. **Movement feels alive and never makes anyone wait.** See below.

## Motion

Sleek and physical: things glide, lean and settle instead of blinking in and out.
The DJ's entrance comes from `rustle-motion`, everything else from `anim.rs` and
`flight.rs` in the app, so the whole window moves in one style.

- **Springs, not fixed durations.** Anything can be interrupted at any moment and
  carries its speed into the new direction. Nothing ever jumps or has to finish first.
- **Three speeds.** `quick` for hover, press and focus. `smooth` for pages, panels and
  lists. `lively` only for moments that deserve attention, such as a new like.
- **Input is never blocked.** A page can be used while it is still arriving.
- **Idle means idle.** The window redraws only while something moves.
- **Artwork keeps its shape.** Covers appear and move with their surroundings, but are
  never spun, stretched, blurred or cropped.
- **Things go somewhere.** A cover flies from its card to its place on the page that it
  opens, and from a song to the queue. Songs that are sorted, moved or removed glide to
  their new places. A new song pushes the old cover away, from the side it comes from.
- **Music is visible, silence is calm.** The line of the song waves while it plays. It
  lies flat in a pause, and while another window is in front.
- **Surfaces notice the pointer.** A soft light follows it over cards and rows, and every
  kind of button answers a press in its own way.
- **A start without waiting.** The three leaves unfold in the empty window and fly to
  their corner while everything slides to its place. It takes a second, happens once, and
  nothing waits for it.
- **Reduced motion.** When animations are turned off in Windows, or in Rustle's own
  settings, movement becomes a short fade.

### The DJ swoosh

Rustle's signature moment, and the biggest animation in the app. Pressing the DJ
button in the player bar releases a gust of wind:

1. The button dips under the press and glows.
2. A wave rises out of it and sweeps across the window, steeper in front than behind,
   led by three ribbons in apricot, copper and rust, with loose leaves flying ahead.
3. The page behind shrinks a little and darkens. Title and player bar stay in place.
4. The three leaves of the Rustle mark are carried in and settle on the DJ stage,
   where they become the DJ's voice meter.
5. The DJ's text and controls follow one after another.

It takes a little over half a second. Closing is quicker, and the wave falls back into
the button. Pressing again halfway turns the whole scene around.

`cargo run --release -p rustle-motion --example preview` renders it without the app.

## Statistics

- What was heard in Rustle is counted on this PC and sent nowhere. Spotify's own ranking
  and the library are shown apart from it, and each part says where its numbers are from.
- One number leads, charts follow. Every chart counts one thing, so it has one color,
  one axis, and no legend that somebody would have to learn.
- The values that matter are written out. The pointer adds details, but nothing can only
  be read with it, and a screen reader hears the same.
- Whole percent add up to 100. What is only estimated is called "about".
- Everything that has a name leads to its page.
