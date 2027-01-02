//! Rustle: a fast music player for Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod anim;
mod app;
mod art;
mod browse;
mod charts;
mod chooser;
mod circle;
mod demo;
mod dialog;
mod discover;
mod dj;
mod figures;
mod flight;
mod friends;
mod languages;
mod lyrics;
mod menu;
mod moods;
mod playback;
mod profile;
mod qr;
mod queue;
mod settings;
#[cfg(test)]
mod shots;
mod sky;
mod statistics;
mod stats;
mod theme;
mod ui;
mod update;
mod whirl;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use eframe::egui::{self, UserAttentionType, ViewportCommand};
use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup, WgpuSetupCreateNew, wgpu};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use rustle_core::Uri;
use rustle_win::backdrop::{self, Material, WindowStyle};
use rustle_win::host::{Host, HostConfig, IconImage};
use rustle_win::media::{MediaControls, NowPlaying, PlaybackState};
use rustle_win::taskbar::Taskbar;
use rustle_win::{SystemEvent, identity, instance};

use app::{App, Msg};

/// For so long Rustle outlives its window if something is still on its way to Spotify. A
/// picture on a slow line takes a while.
const STAYS: Duration = Duration::from_secs(150);

/// The parts of Windows around the window. Each one may be missing without harm.
struct Shell {
    host: Option<Host>,
    media: Option<MediaControls>,
    taskbar: Option<Taskbar>,
    shown: (Option<Uri>, bool, u64),
}

impl Shell {
    const NOTHING: (Option<Uri>, bool, u64) = (None, false, u64::MAX);

    fn attach(window: isize, app: &App, instance: &str) -> Self {
        let post = app.post();
        let sink: rustle_win::EventSink = Arc::new(move |event| post.send(Msg::System(event)));
        let style = WindowStyle { dark: true, material: Material::Solid, border: [0x3A, 0x31, 0x2C] };
        backdrop::apply(window, style);
        let tray = HostConfig {
            instance: instance.into(),
            tray_icon: Some(IconImage { size: 32, rgba: rustle_mark::render(32) }),
            tooltip: "Rustle".into(),
        };
        Self {
            host: Host::start(tray, sink.clone()).ok(),
            media: MediaControls::attach(window, sink.clone()).ok(),
            taskbar: Taskbar::attach(window, 32, [0xF6, 0xEF, 0xEA], sink).ok(),
            shown: Self::NOTHING,
        }
    }

    /// Tells Windows what is playing, but only what has changed.
    fn update(&mut self, app: &App) {
        let track = app.queue.current();
        let state = (track.map(|track| track.uri), app.is_busy(), app.position().as_secs());
        if state == self.shown {
            return;
        }
        let before = std::mem::replace(&mut self.shown, state);
        if let Some(track) = track.filter(|_| before.0 != state.0) {
            let artist = track.artist_line();
            let playing = NowPlaying { title: &track.name, artist: &artist, album: &track.album.name, cover: None };
            let _ = self.media.as_ref().map(|media| media.set_track(&playing));
            if let Some(host) = &self.host {
                host.set_tooltip(format!("{} - {artist}", track.name));
            }
        }
        if before.1 != state.1 || before.0 != state.0 {
            let playback = match (state.1, track) {
                (true, _) => PlaybackState::Playing,
                (false, Some(_)) => PlaybackState::Paused,
                (false, None) => PlaybackState::Stopped,
            };
            let _ = self.media.as_ref().map(|media| media.set_state(playback));
            self.host.iter().for_each(|host| host.set_playing(state.1));
            self.taskbar.iter().for_each(|taskbar| taskbar.set_playing(state.1));
        }
        let length = app.length();
        if !length.is_zero() {
            let _ = self.media.as_ref().map(|media| media.set_position(app.position(), length));
            let part = app.position().as_secs_f32() / length.as_secs_f32();
            self.taskbar.iter().for_each(|taskbar| taskbar.set_progress(Some(part)));
        }
    }
}

struct Rustle {
    app: App,
    /// Started together with Windows.
    minimized: bool,
    shell: Option<Shell>,
    /// Tells copies of Rustle apart that may run at the same time.
    instance: &'static str,
    /// The window is gone, but Rustle still finishes something, until then at the latest.
    stays_until: Option<Instant>,
}

impl Rustle {
    /// The window closes once the wind has taken everything along. Whoever asks for it a
    /// second time is in a hurry.
    fn close(&mut self, ctx: &egui::Context, hidden: bool) {
        let asked = ctx.input(|input| input.viewport().close_requested());
        let show = &mut self.app.show;
        if asked && !show.is_leaving() && !hidden && !self.app.reduced {
            show.leave();
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            ctx.request_repaint();
        } else if asked || self.stays_until.is_some() || show.is_gone() || hidden && show.is_leaving() {
            if self.stays(ctx, asked) {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                ctx.request_repaint_after(Duration::from_secs(1));
            } else if !asked {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
    }

    /// What the listener has changed must not get lost because the window is closed. Then only
    /// the icon in the tray stays, until Spotify has answered.
    fn stays(&mut self, ctx: &egui::Context, asked: bool) -> bool {
        if !self.app.is_sending() {
            return false;
        }
        if let Some(until) = self.stays_until {
            return !asked && Instant::now() < until;
        }
        self.stays_until = Some(Instant::now() + STAYS);
        self.app.vanish();
        ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        if let Some(shell) = &mut self.shell {
            shell.update(&self.app);
            shell.host.iter().for_each(|host| host.set_tooltip("Rustle is still saving to Spotify"));
        }
        true
    }

    /// Somebody wants to see the window.
    fn show(&mut self, ctx: &egui::Context) {
        if self.stays_until.take().is_some() {
            self.app.come_back();
            ctx.send_viewport_cmd(ViewportCommand::Visible(true));
            self.shell.iter_mut().for_each(|shell| shell.shown = Shell::NOTHING);
        }
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(UserAttentionType::Informational));
    }
}

impl eframe::App for Rustle {
    /// Everything that goes on without being seen. While the window is minimized, only this
    /// part still runs.
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if self.shell.is_none()
            && let Ok(handle) = frame.window_handle()
            && let RawWindowHandle::Win32(handle) = handle.as_raw()
        {
            self.shell = Some(Shell::attach(handle.hwnd.get(), &self.app, self.instance));
        }
        let (time, hidden) = ctx.input(|input| (input.time, input.viewport().minimized == Some(true)));
        // The window only appears after the first frame, and forgets what it was told before.
        self.minimized &= !hidden;
        if self.minimized {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
            ctx.request_repaint();
        }
        for event in self.app.receive() {
            match event {
                SystemEvent::Quit => {
                    // Also if a restart was asked for and still waits for Spotify.
                    self.app.restarts.store(false, Ordering::Relaxed);
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                SystemEvent::ShowWindow | SystemEvent::Launched(_) => self.show(ctx),
                event => self.app.system(&event, time),
            }
        }
        self.close(ctx, hidden);
        if let Some(shell) = &mut self.shell {
            shell.update(&self.app);
        }
        if hidden && self.app.playing {
            // The taskbar still shows how far the song is.
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        ui::draw(&mut self.app, ui);
    }

    /// Seen for a moment at the edges when the window grows.
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        theme::WINDOW.to_normalized_gamma_f32()
    }

    fn on_exit(&mut self) {
        self.app.leave();
    }
}

/// DirectX 12 only: starting Vulkan as well, just to compare them, costs a lot of memory.
/// The small buffers are plenty for an interface that is mostly text and covers.
fn graphics() -> WgpuConfiguration {
    let mut setup = WgpuSetupCreateNew::without_display_handle();
    setup.instance_descriptor.backends = wgpu::Backends::DX12;
    setup.power_preference = wgpu::PowerPreference::LowPower;
    let describe = setup.device_descriptor.clone();
    setup.device_descriptor = Arc::new(move |adapter| wgpu::DeviceDescriptor {
        memory_hints: wgpu::MemoryHints::MemoryUsage,
        ..describe(adapter)
    });
    WgpuConfiguration { wgpu_setup: WgpuSetup::CreateNew(setup), ..Default::default() }
}

/// Draws one picture of the demo without a window, a player or the network. A new version has to
/// manage that before it takes the place of the old one.
fn can_draw() -> bool {
    let ctx = egui::Context::default();
    let mut app = App::new(&ctx, std::env::temp_dir().join("rustle-check-without-files"), true);
    let room = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 820.0));
    let input = egui::RawInput { screen_rect: Some(room), ..Default::default() };
    let mut drawn = ctx.run_ui(input, |ui| ui::draw(&mut app, ui));
    drawn.textures_delta.clear(); // There is no graphics card that wants them.
    !drawn.shapes.is_empty()
}

fn main() -> eframe::Result {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    // Before anything else: the old version asks this while it is running itself.
    if let [check, version] = &arguments[..]
        && check == update::CHECK
    {
        let is_it = update::Version::parse(version) == Some(update::Version::own());
        std::process::exit(if is_it && can_draw() { 0 } else { 1 });
    }
    let is_demo = arguments.iter().any(|argument| argument == "--demo");
    let minimized = arguments.iter().any(|argument| argument == "--minimized");
    // The demo may run beside the real one.
    let instance = if is_demo { "Rustle demo" } else { "Rustle" };
    let only = match instance::claim(instance) {
        Ok(None) => {
            instance::forward(instance, &arguments, Duration::from_secs(3));
            return Ok(());
        }
        claimed => claimed.ok().flatten(),
    };
    let _ = identity::register(identity::APP_ID, "Rustle", None);
    let folder = std::env::var_os("LOCALAPPDATA").map_or_else(std::env::temp_dir, PathBuf::from).join("Rustle");
    let _ = std::fs::create_dir_all(&folder);
    let icon = egui::IconData { rgba: rustle_mark::render(64), width: 64, height: 64 };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Rustle")
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([860.0, 560.0])
            .with_icon(icon),
        wgpu_options: graphics(),
        ..Default::default()
    };
    let restarts = Arc::new(AtomicBool::new(false));
    let again = restarts.clone();
    let result = eframe::run_native(
        "Rustle",
        options,
        Box::new(move |cc| {
            let mut app = App::new(&cc.egui_ctx, folder, is_demo);
            app.restarts = restarts;
            Ok(Box::new(Rustle { app, minimized, shell: None, instance, stays_until: None }))
        }),
    );
    // The next one would only hand over to this one and leave.
    drop(only);
    if again.load(Ordering::Relaxed)
        && let Ok(program) = std::env::current_exe()
    {
        // Somebody asked for that and wants to see it, even if this one had started minimized.
        let arguments = arguments.iter().filter(|argument| *argument != "--minimized");
        let _ = std::process::Command::new(program).args(arguments).spawn();
    }
    result
}
