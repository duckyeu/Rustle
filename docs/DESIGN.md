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
5. **Motion explains, never decorates.** Short transitions, and a reduced-motion
   setting that turns them off.
