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

### Every size of window

- The page is worth more than anything beside it. In windows narrower than 1164 px the right
  panel is closed at first and lies on the page when it is called. Escape, the same button or
  opening another page puts it away again. In wider windows it has a place of its own and stays.
- Nothing that Rustle says ever ends in dots or gets cut off, down to the smallest window of
  860 x 560. Explanations take a second line instead. Only names may be shortened, because
  nobody knows how long they are, and at least the beginning of them can be read.
- Lists of songs drop what matters least when it gets narrow. A playlist then shows titles and
  lengths only. On the pages of artists and albums the plays and the year of the release stay.
- A test opens every page in four widths and fails if words are cut off, lie on each other or
  lie below something else.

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
3. **Everything is reachable from the keyboard**, with a visible focus ring. Whatever gets
   the focus scrolls into view, also in lists of thousands. Escape closes what is on top, and
   only that.
   While somebody types, the first Escape only leaves the line. Arrows move sliders. What lies behind
   the DJ's stage cannot be reached at all, and Back closes the stage before it turns a page.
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
- **Idle means idle.** The window redraws only while something moves. The full rate of the
  screen is for short movements. What goes on for longer gets 60 pictures a second, or 30.
- **Artwork keeps its shape.** Covers appear and move with their surroundings, but are
  never spun, stretched, blurred or cropped.
- **Things go somewhere.** A cover flies from its card to its place on the page that it
  opens, and from a song to the queue. Songs that are sorted, moved or removed glide to
  their new places. A new song pushes the old cover away, from the side it comes from.
- **Music is visible, silence is calm.** The line of the song waves while it plays. It
  lies flat in a pause, and while another window is in front.
- **Surfaces notice the pointer.** A soft light follows it over cards and rows, and every
  kind of button answers a press in its own way.
- **The window comes and goes in a whirl.** Ribbons of wind wind around the middle on both
  sides at once, from no side in particular, and the interface is there between them. It
  is filled from the first moment: Rustle remembers the library of last time, so there is
  no loading screen. Coming takes 0.9 seconds and going 0.45. A second press on the close
  button, or a minimized window, closes at once.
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

## The DJ

- It is Spotify's own DJ: his songs, his words and his voice, delivered by Spotify for this
  listener. The stage says so. Rustle's own DJ, who picks from the library on this PC and
  speaks with a voice of Windows, can be chosen in the settings. He also takes over, and
  says why, when Spotify's DJ does not come.
- He speaks between songs and never over them, even when a crossfade is set.
- His words are on the stage at once, and light up as he says them.
- The player treats him like a song. Pause stops him in the middle of a word and Play goes
  on from there. Next skips to the music. Previous returns to the song before him.
- The music never waits long. What he may say next is fetched while a song plays. After 20
  seconds without songs somebody else takes over, and a recording that is not here after 10
  is left out.
- His voice is as loud as the music. Spotify says how loud a recording is, but nobody says
  how the player's sound follows its slider. So Rustle reads the level that Windows shows
  for the player, and learns it.
- He comes from Spotify's private services, like the app itself uses them. If they change,
  Rustle's own DJ remains.

## Songs and lists

- A list plays as soon as its first songs are here. The rest joins the queue while it comes in,
  and with shuffle it is mixed into what has not played yet.
- If Spotify stops in the middle, the songs that came are shown, with the reason below the last
  one and a button to try again. A list that cannot be played says so. It never starts by
  itself later, when nobody expects it any more.
- A double click on a card plays it. The second click never presses something on the new page
  that happens to be in the same place.
- Whoever signs out takes everything from Spotify along: library, pages, picture and answers
  that are still on their way. Nothing of it is there for the next one who signs in. Only the
  music goes on, because it comes from the player, which has a key of its own.

- A song that Spotify does not play is skipped. A message names it for a moment, and everything else in the
  queue stays in its place. What is shown is always what plays. After five such songs in a row Rustle stops
  and says so, because then the songs are hardly the reason.

## New versions

- Rustle fetches new versions by itself and never asks. Music goes on, and nothing closes or restarts by
  itself: the next start uses the new version.
- One message says so once, and a small copper dot stays on the settings button. The settings show the version,
  how far it is, "Restart now", and a switch for all of it.

## Profile and picture

- The picture at the top right is always there once somebody has signed in, and leads to
  the listener's own page. Pressing it again leads back. It is also where the connection
  shows: a ring runs around it while Rustle connects, and a red dot stays while it cannot.
- Every shelf of the page says who can see it. What Spotify counted is only for the
  listener. What stands on the profile is what everybody can see.
- A picture comes from the 24 icons or from a photo of this PC. `rustle-avatars` draws the
  icons from shapes, in four tones and two colors for the ground, so that every one of them
  works in every palette. Animals, things and weather only: no logos, no real people, no
  characters that belong to somebody.
- Nothing changes before the listener presses the button that says so. Then the new picture
  is worn everywhere at once, and flies to its place while it is still being sent.
- Pictures of the listener and of playlists live on Spotify, not in Rustle, so that they are
  there on every device. After sending one, Rustle looks whether Spotify shows it, and only
  then says that it is saved. If Spotify refuses, the old one comes back. If nobody knows,
  Rustle says that too.
- Closing the window does not cut off a picture that is on its way. The window goes at once,
  and the program ends when Spotify has answered.
- Spotify hands out the old picture for a while after a change. Rustle shows the new one
  until that is over, and exchanges the two only when the other one has loaded.

## People and playlists

- Artists and people are followed with the same button everywhere, and everything that opens
  a page has a menu with a right click that offers it too.
- A press counts at once. If Spotify refuses, the button goes back and Rustle says why.
  If it was pressed several times, only the answer to the last press counts.
- Whoever was just left stays in the list until the page is opened again, so that a slip can
  be undone in the same place.
- Spotify never sends more than the first thousand of a list. Then Rustle says how many there
  are in all, or "at least", and never passes the thousand off as everybody.
- Lists can have thousands of entries. Only those on screen are drawn, and long lists get a
  field to search them.
- Who can see a playlist is one choice of three: private, public, and public on the profile.
  Here a press does not count at once. A small ring runs until Spotify has confirmed it,
  because nobody should believe that something is private before it is.
- A new private playlist is made private before the first song goes in. If that fails, no
  song goes in.
- A small lock in the library marks private playlists. Rustle looks them up one after the
  other, slowly, and remembers them. A lock from an earlier start is checked once more, and if
  the library of today says that a playlist is on the profile, that counts.
- A playlist that was deleted by mistake can be brought back at the same place, and is still
  the listener's own.
- Copying the link of a private playlist says that nobody else can open it.

## Lyrics

- Everything about the words is at the top right of their page: letters, language, sharing
  and the full screen.
- Each line is a small block, always in this order: the words, below them how they sound, and
  below that what they mean. A translation never replaces the words. It is smaller and in a
  warmer tone, because it is read and not sung, so no light runs through it.
- No two texts ever touch, not even while they open, close or glide: each one grows together
  with its own room. Lines fade out before they reach the buttons at the top or a message at
  the bottom. Tests look at every single picture for this.
- Translations come from Spotify, like the words. Rustle sends lyrics to nobody else. If
  Spotify has none in the chosen language, the page says so for a moment and shows the words
  as they are.
- The language stays chosen for the next songs. Songs that are in it already are left alone.
- Languages that are written from right to left, or whose letters change with their
  neighbours, are not offered, because Rustle could not draw them correctly.

## Statistics

- What was heard in Rustle is counted on this PC and sent nowhere. Spotify's own ranking
  and the library are shown apart from it, and each part says where its numbers are from.
- One number leads, charts follow. Every chart counts one thing, so it has one color,
  one axis, and no legend that somebody would have to learn.
- The values that matter are written out. The pointer adds details, but nothing can only
  be read with it, and a screen reader hears the same.
- Whole percent add up to 100. What is only estimated is called "about".
- Everything that has a name leads to its page.
