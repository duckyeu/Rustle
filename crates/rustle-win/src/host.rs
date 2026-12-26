//! A hidden window on its own thread. It owns the tray icon and the global hotkeys
//! and receives the arguments of a second launch, so none of that depends on the
//! main window being open.

use std::cell::{Cell, RefCell};
use std::sync::mpsc;
use std::thread::JoinHandle;

use windows::Win32::Foundation::{E_FAIL, E_INVALIDARG, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::{
    GetModuleHandleW, GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey,
    UnregisterHotKey,
};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION,
    NIN_SELECT, NOTIFYICON_VERSION_4, NOTIFYICONDATAW, NOTIFYICONDATAW_0, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CREATESTRUCTW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW,
    DefWindowProcW, DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW, GWLP_USERDATA,
    GetMessageW, GetWindowLongPtrW, HICON, ICONINFO, MF_SEPARATOR, MF_STRING, MSG, PostMessageW,
    PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SetForegroundWindow,
    SetWindowLongPtrW, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu,
    TranslateMessage, UnregisterClassW, WM_APP, WM_CLOSE, WM_CONTEXTMENU, WM_COPYDATA, WM_DESTROY,
    WM_HOTKEY, WM_NCCREATE, WM_NULL, WNDCLASSEXW, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{Error, HSTRING, PCSTR, PCWSTR, Result, w};

use crate::hotkey::Hotkey;
use crate::instance::{self, LAUNCH_TAG};
use crate::{EventSink, SystemEvent};

const WM_COMMANDS: u32 = WM_APP + 1;
const WM_TRAY: u32 = WM_APP + 2;
const TRAY_ID: u32 = 1;
/// The tray icon was chosen with the keyboard. NIN_SELECT is the mouse version.
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;

/// A square image with 8-bit RGBA pixels and straight (not premultiplied) alpha.
#[derive(Clone)]
pub struct IconImage {
    pub size: u32,
    pub rgba: Vec<u8>,
}

pub struct HostConfig {
    /// The same name that was given to [`instance::claim`].
    pub instance: String,
    /// No tray icon is shown without an image.
    pub tray_icon: Option<IconImage>,
    pub tooltip: String,
}

enum Command {
    Hotkeys(Vec<(Hotkey, SystemEvent)>, mpsc::Sender<Vec<Hotkey>>),
    Tooltip(String),
    Playing(bool),
}

/// Handle to the hidden window. Dropping it removes the tray icon and the hotkeys.
pub struct Host {
    window: isize,
    commands: mpsc::Sender<Command>,
    thread: Option<JoinHandle<()>>,
}

impl Host {
    pub fn start(config: HostConfig, sink: EventSink) -> Result<Self> {
        let (commands, inbox) = mpsc::channel();
        let (ready, started) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("rustle-host".into())
            .spawn(move || run(config, sink, inbox, &ready))
            .map_err(|_| Error::from(E_FAIL))?;
        let window = started.recv().map_err(|_| Error::from(E_FAIL))??;
        Ok(Self {
            window,
            commands,
            thread: Some(thread),
        })
    }

    /// The raw `HWND` of the hidden window.
    pub fn window(&self) -> isize {
        self.window
    }

    /// Replaces all global hotkeys. Returns the ones Windows refused, which means
    /// another program already uses them.
    pub fn set_hotkeys(&self, hotkeys: Vec<(Hotkey, SystemEvent)>) -> Vec<Hotkey> {
        let all: Vec<Hotkey> = hotkeys.iter().map(|&(hotkey, _)| hotkey).collect();
        let (reply, refused) = mpsc::channel();
        self.send(Command::Hotkeys(hotkeys, reply));
        refused.recv().unwrap_or(all)
    }

    pub fn set_tooltip(&self, text: impl Into<String>) {
        self.send(Command::Tooltip(text.into()));
    }

    /// Decides whether the tray menu offers "Play" or "Pause".
    pub fn set_playing(&self, playing: bool) {
        self.send(Command::Playing(playing));
    }

    fn send(&self, command: Command) {
        if self.commands.send(command).is_ok() {
            self.post(WM_COMMANDS);
        }
    }

    fn post(&self, message: u32) {
        // SAFETY: posting is allowed from any thread, and a stale handle only fails.
        let _ =
            unsafe { PostMessageW(Some(HWND(self.window as _)), message, WPARAM(0), LPARAM(0)) };
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        self.post(WM_CLOSE);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Lives on the host thread. The tray menu runs its own message loop, so the window
/// procedure can be entered again while it is open: borrows must stay short.
struct State {
    sink: EventSink,
    inbox: mpsc::Receiver<Command>,
    hotkeys: RefCell<Vec<(Hotkey, SystemEvent)>>,
    icon: Option<Icon>,
    tooltip: RefCell<String>,
    playing: Cell<bool>,
    /// Broadcast by Explorer after it restarts and has forgotten every tray icon.
    taskbar_created: u32,
}

fn run(
    config: HostConfig,
    sink: EventSink,
    inbox: mpsc::Receiver<Command>,
    ready: &mpsc::Sender<Result<isize>>,
) {
    let icon = match config.tray_icon.as_ref().map(Icon::new).transpose() {
        Ok(icon) => icon,
        Err(error) => return drop(ready.send(Err(error))),
    };
    darken_menus();
    let state = State {
        sink,
        inbox,
        hotkeys: RefCell::default(),
        icon,
        tooltip: RefCell::new(config.tooltip),
        playing: Cell::new(false),
        // SAFETY: a plain call with a static string.
        taskbar_created: unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) },
    };
    let class = instance::window_class(&config.instance);
    let window = match create_window(&class, &state) {
        Ok(window) => window,
        Err(error) => return drop(ready.send(Err(error))),
    };
    state.show_tray_icon(window);
    let _ = ready.send(Ok(window.0 as isize));

    let mut message = MSG::default();
    // SAFETY: an ordinary message loop on the thread that owns the window. `state`
    // outlives the loop, and the loop ends only after the window is destroyed.
    unsafe {
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
        let _ = UnregisterClassW(&class, None);
    }
}

fn create_window(class: &HSTRING, state: &State) -> Result<HWND> {
    // SAFETY: the class and `state` outlive the window (see `run`). A real top-level
    // window is needed: message-only windows never hear "TaskbarCreated".
    unsafe {
        let module = GetModuleHandleW(PCWSTR::null())?;
        let definition = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(window_procedure),
            hInstance: module.into(),
            lpszClassName: PCWSTR(class.as_ptr()),
            ..Default::default()
        };
        if RegisterClassExW(&definition) == 0 {
            return Err(Error::from_thread());
        }
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class,
            PCWSTR::null(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(module.into()),
            Some((&raw const *state).cast()),
        )
    }
}

unsafe extern "system" fn window_procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: Windows calls this with valid arguments for each message, and the user
    // data is either null or the `State` that `run` keeps alive.
    unsafe {
        if message == WM_NCCREATE {
            let create = &*(lparam.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(window, GWLP_USERDATA, create.lpCreateParams as isize);
        }
        let state = (GetWindowLongPtrW(window, GWLP_USERDATA) as *const State).as_ref();
        if let Some(state) = state
            && let Some(result) = state.handle(window, message, wparam, lparam)
        {
            return result;
        }
        DefWindowProcW(window, message, wparam, lparam)
    }
}

impl State {
    /// Returns `None` for messages that Windows should handle itself.
    fn handle(
        &self,
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> Option<LRESULT> {
        match message {
            WM_COMMANDS => self.run_commands(window),
            WM_HOTKEY => {
                let event = self
                    .hotkeys
                    .borrow()
                    .get(wparam.0)
                    .map(|(_, event)| event.clone());
                if let Some(event) = event {
                    (self.sink)(event);
                }
            }
            WM_TRAY => match (lparam.0 & 0xFFFF) as u32 {
                NIN_SELECT | NIN_KEYSELECT => (self.sink)(SystemEvent::ShowWindow),
                WM_CONTEXTMENU => {
                    let position = POINT {
                        x: i32::from(wparam.0 as u16 as i16),
                        y: i32::from((wparam.0 >> 16) as u16 as i16),
                    };
                    if let Some(event) = self.ask_menu(window, position) {
                        (self.sink)(event);
                    }
                }
                _ => {}
            },
            WM_COPYDATA => {
                // SAFETY: for this message Windows passes a valid COPYDATASTRUCT whose
                // buffer was copied into this process for the length of the call.
                let args = unsafe {
                    let data = &*(lparam.0 as *const COPYDATASTRUCT);
                    let bytes = if data.lpData.is_null() {
                        &[]
                    } else {
                        std::slice::from_raw_parts(data.lpData.cast::<u8>(), data.cbData as usize)
                    };
                    (data.dwData == LAUNCH_TAG)
                        .then(|| instance::decode(bytes))
                        .flatten()
                };
                let understood = args.is_some();
                if let Some(args) = args {
                    (self.sink)(SystemEvent::Launched(args));
                }
                return Some(LRESULT(isize::from(understood)));
            }
            WM_CLOSE => {
                // SAFETY: called on the thread that owns the window.
                let _ = unsafe { DestroyWindow(window) };
            }
            WM_DESTROY => {
                self.release_hotkeys(window);
                self.notify_tray(window, NIM_DELETE);
                // SAFETY: ends this thread's message loop.
                unsafe { PostQuitMessage(0) };
            }
            _ if message == self.taskbar_created => self.show_tray_icon(window),
            _ => return None,
        }
        Some(LRESULT(0))
    }

    fn run_commands(&self, window: HWND) {
        while let Ok(command) = self.inbox.try_recv() {
            match command {
                Command::Hotkeys(hotkeys, reply) => {
                    let _ = reply.send(self.replace_hotkeys(window, hotkeys));
                }
                Command::Tooltip(text) => {
                    self.tooltip.replace(text);
                    self.notify_tray(window, NIM_MODIFY);
                }
                Command::Playing(playing) => self.playing.set(playing),
            }
        }
    }

    fn release_hotkeys(&self, window: HWND) {
        for id in 0..self.hotkeys.take().len() {
            // SAFETY: same thread and window that registered them. Ids that Windows
            // refused earlier simply fail again.
            let _ = unsafe { UnregisterHotKey(Some(window), id as i32) };
        }
    }

    fn replace_hotkeys(&self, window: HWND, new: Vec<(Hotkey, SystemEvent)>) -> Vec<Hotkey> {
        self.release_hotkeys(window);
        let mut refused = Vec::new();
        for (id, &(hotkey, _)) in new.iter().enumerate() {
            let modifiers = [
                (hotkey.ctrl, MOD_CONTROL),
                (hotkey.alt, MOD_ALT),
                (hotkey.shift, MOD_SHIFT),
                (hotkey.win, MOD_WIN),
            ]
            .into_iter()
            .filter(|&(on, _)| on)
            .fold(MOD_NOREPEAT, |all: HOT_KEY_MODIFIERS, (_, modifier)| {
                all | modifier
            });
            // SAFETY: registers for our own window on its own thread.
            let result = unsafe {
                RegisterHotKey(Some(window), id as i32, modifiers, u32::from(hotkey.key))
            };
            if result.is_err() {
                refused.push(hotkey);
            }
        }
        self.hotkeys.replace(new);
        refused
    }

    fn show_tray_icon(&self, window: HWND) {
        self.notify_tray(window, NIM_ADD);
        self.notify_tray(window, NIM_SETVERSION);
    }

    fn notify_tray(&self, window: HWND, action: windows::Win32::UI::Shell::NOTIFY_ICON_MESSAGE) {
        let Some(icon) = &self.icon else { return };
        let mut data = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: window,
            uID: TRAY_ID,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP,
            uCallbackMessage: WM_TRAY,
            hIcon: icon.0,
            Anonymous: NOTIFYICONDATAW_0 {
                uVersion: NOTIFYICON_VERSION_4,
            },
            ..Default::default()
        };
        copy_wide(&mut data.szTip, &self.tooltip.borrow());
        // SAFETY: `data` is fully initialised and only read during the call. This can
        // fail while Explorer restarts; "TaskbarCreated" then adds the icon again.
        let _ = unsafe { Shell_NotifyIconW(action, &data) };
    }

    fn ask_menu(&self, window: HWND, at: POINT) -> Option<SystemEvent> {
        let play = if self.playing.get() { "Pause" } else { "Play" };
        let entries = [
            Some(("Open Rustle", SystemEvent::ShowWindow)),
            None,
            Some((play, SystemEvent::PlayPause)),
            Some(("Next", SystemEvent::Next)),
            Some(("Previous", SystemEvent::Previous)),
            Some(("Start DJ", SystemEvent::StartDj)),
            None,
            Some(("Quit Rustle", SystemEvent::Quit)),
        ];
        // SAFETY: the menu is created, shown and destroyed here, on the window's thread.
        let chosen = unsafe {
            let menu = CreatePopupMenu().ok()?;
            for (index, entry) in entries.iter().enumerate() {
                let _ = match entry {
                    // Ids start at 1, because 0 means that nothing was chosen.
                    Some((label, _)) => {
                        AppendMenuW(menu, MF_STRING, index + 1, &HSTRING::from(*label))
                    }
                    None => AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()),
                };
            }
            // Without these two calls the menu would stay open when clicking elsewhere.
            let _ = SetForegroundWindow(window);
            let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
            let chosen = TrackPopupMenu(menu, flags, at.x, at.y, None, window, None).0;
            let _ = PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(menu);
            chosen
        };
        let index = usize::try_from(chosen).ok()?.checked_sub(1)?;
        entries
            .into_iter()
            .nth(index)
            .flatten()
            .map(|(_, event)| event)
    }
}

/// Makes the menus of this process dark, whatever Windows itself is set to, because Rustle
/// is always dark. Windows has no documented way to do that. These two functions without a
/// name are what other programs use, and without them the menu simply stays light.
fn darken_menus() {
    const FORCE_DARK: i32 = 2;
    // SAFETY: the library is part of Windows and stays loaded. The functions have had these
    // numbers and signatures since Windows 10 1903, and older versions have none there.
    unsafe {
        let Ok(theme) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)
        else {
            return;
        };
        let numbered = |number: usize| GetProcAddress(theme, PCSTR(number as *const u8));
        let (Some(set_mode), Some(flush)) = (numbered(135), numbered(136)) else {
            return;
        };
        let set_mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(set_mode);
        let flush: unsafe extern "system" fn() = std::mem::transmute(flush);
        set_mode(FORCE_DARK);
        flush();
    }
}

/// An icon handle that frees itself.
pub(crate) struct Icon(pub(crate) HICON);

impl Icon {
    pub(crate) fn new(image: &IconImage) -> Result<Self> {
        let pixels = image.size as usize * image.size as usize;
        if image.size == 0 || image.size > 1024 || image.rgba.len() != pixels * 4 {
            return Err(Error::from(E_INVALIDARG));
        }
        let bgra: Vec<u8> = image
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|p| [p[2], p[1], p[0], p[3]])
            .collect();
        // One bit per pixel, rows padded to 16 bits. All zero: the alpha channel decides.
        let mask = vec![0u8; (image.size as usize).div_ceil(16) * 2 * image.size as usize];
        let size = image.size as i32;
        // SAFETY: both buffers match the sizes given. CreateIconIndirect copies the
        // bitmaps, so they are freed here whether or not it succeeds.
        unsafe {
            let color = CreateBitmap(size, size, 1, 32, Some(bgra.as_ptr().cast()));
            let mask = CreateBitmap(size, size, 1, 1, Some(mask.as_ptr().cast()));
            let icon = CreateIconIndirect(&ICONINFO {
                fIcon: true.into(),
                hbmMask: mask,
                hbmColor: color,
                ..Default::default()
            });
            let _ = DeleteObject(color.into());
            let _ = DeleteObject(mask.into());
            icon.map(Self)
        }
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        // SAFETY: owned by this value and destroyed once.
        let _ = unsafe { DestroyIcon(self.0) };
    }
}

/// Copies text into a fixed, NUL-terminated buffer without splitting a character.
pub(crate) fn copy_wide(buffer: &mut [u16], text: &str) {
    let mut used = 0;
    for character in text.chars() {
        let mut units = [0u16; 2];
        let units = character.encode_utf16(&mut units);
        if used + units.len() >= buffer.len() {
            break;
        }
        buffer[used..used + units.len()].copy_from_slice(units);
        used += units.len();
    }
    buffer[used..].fill(0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::time::Duration;

    const WAIT: Duration = Duration::from_secs(5);

    /// Shows the menu for a moment, so it only runs when asked for.
    #[test]
    #[ignore = "opens a menu on the desktop"]
    fn the_menu_is_dark() {
        use windows::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};
        use windows::Win32::UI::WindowsAndMessaging::{
            FindWindowExW, GetWindowRect, GetWindowThreadProcessId, WM_CANCELMODE,
        };
        let (host, _, _events) = host("dark");
        let window = HWND(host.window as *mut _);
        // SAFETY: only messages to our own window, and reading what is on the screen.
        let colors = unsafe {
            let at = WPARAM(200 | 200 << 16);
            PostMessageW(Some(window), WM_TRAY, at, LPARAM(WM_CONTEXTMENU as isize)).unwrap();
            std::thread::sleep(Duration::from_millis(700));
            let mut menu = HWND::default();
            loop {
                menu = FindWindowExW(None, Some(menu), w!("#32768"), None).expect("a menu");
                let mut owner = 0;
                GetWindowThreadProcessId(menu, Some(&mut owner));
                if owner == std::process::id() {
                    break;
                }
            }
            let mut place = Default::default();
            GetWindowRect(menu, &mut place).unwrap();
            let screen = GetDC(None);
            let x = place.right - 14;
            let colors: Vec<u32> = (1..8)
                .map(|i| GetPixel(screen, x, place.top + (place.bottom - place.top) * i / 8).0)
                .collect();
            ReleaseDC(None, screen);
            PostMessageW(Some(window), WM_CANCELMODE, WPARAM(0), LPARAM(0)).unwrap();
            colors
        };
        let dark = |color: &u32| color.to_le_bytes()[..3].iter().all(|part| *part < 90);
        assert!(colors.iter().all(dark), "{colors:x?}");
    }

    /// A host without a tray icon, so tests show nothing on the desktop.
    fn host(name: &str) -> (Host, String, mpsc::Receiver<SystemEvent>) {
        let instance = format!("RustleTest.{name}.{}", std::process::id());
        let (sender, events) = mpsc::channel();
        let config = HostConfig {
            instance: instance.clone(),
            tray_icon: None,
            tooltip: String::new(),
        };
        let sink: EventSink = Arc::new(move |event| drop(sender.send(event)));
        (Host::start(config, sink).unwrap(), instance, events)
    }

    #[test]
    fn second_launch_reaches_the_first() {
        let (_host, instance, events) = host("launch");
        let args = vec!["--dj".to_owned(), "音楽".to_owned()];
        assert!(instance::forward(&instance, &args, WAIT));
        assert_eq!(
            events.recv_timeout(WAIT).unwrap(),
            SystemEvent::Launched(args)
        );
    }

    #[test]
    fn hotkeys_fire_and_conflicts_are_reported() {
        let hotkey: Hotkey = "Ctrl+Alt+Shift+F23".parse().unwrap();
        let (first, _, events) = host("hotkey-a");
        let (second, _, _) = host("hotkey-b");
        assert_eq!(first.set_hotkeys(vec![(hotkey, SystemEvent::Next)]), []);
        assert_eq!(
            second.set_hotkeys(vec![(hotkey, SystemEvent::Next)]),
            [hotkey]
        );

        first.post(WM_HOTKEY);
        assert_eq!(events.recv_timeout(WAIT).unwrap(), SystemEvent::Next);

        // Clearing the first one frees the key for the second.
        assert_eq!(first.set_hotkeys(Vec::new()), []);
        assert_eq!(second.set_hotkeys(vec![(hotkey, SystemEvent::Next)]), []);
    }

    #[test]
    fn dropping_the_host_frees_its_name() {
        let (first, instance, _) = host("drop");
        drop(first);
        assert!(!instance::forward(&instance, &[], Duration::ZERO));
        let (_again, _, _) = host("drop");
    }

    #[test]
    fn builds_icons_and_refuses_bad_images() {
        let image = IconImage {
            size: 32,
            rgba: vec![0x80; 32 * 32 * 4],
        };
        assert!(Icon::new(&image).is_ok());
        assert!(
            Icon::new(&IconImage {
                size: 32,
                rgba: vec![0; 7]
            })
            .is_err()
        );
        assert!(
            Icon::new(&IconImage {
                size: 0,
                rgba: Vec::new()
            })
            .is_err()
        );
    }

    #[test]
    fn long_tooltips_are_cut_between_characters() {
        let mut buffer = [0xFFFFu16; 6];
        copy_wide(&mut buffer, "abcd🎵");
        assert_eq!(buffer, [97, 98, 99, 100, 0, 0]);
        copy_wide(&mut buffer, "abc🎵");
        assert_eq!(String::from_utf16(&buffer[..5]).unwrap(), "abc🎵");
        assert_eq!(buffer[5], 0);
    }
}
