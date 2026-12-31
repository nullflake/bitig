//! The connection to the desktop: window, keyboard, pointer and clipboard.

use crate::app::{App, Effect};
use crate::commands;
use crate::config::Places;
use crate::draw::{Canvas, Fonts, SHADOW};
use crate::input::{self, Clip, Mouse};
use crate::instance::Instance;
use crate::obsidian::Vault;
use crate::shm::Shared;
use crate::theme::Theme;
use crate::view::{self, HEIGHT, Id, View, WIDTH};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;
use wayland_client::backend::ObjectId;
use wayland_client::protocol::{
    wl_buffer, wl_callback, wl_compositor, wl_data_device, wl_data_device_manager, wl_data_offer,
    wl_data_source, wl_keyboard, wl_pointer, wl_registry, wl_seat, wl_shm, wl_shm_pool, wl_surface,
};
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum, delegate_noop, event_created_child,
};
use wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_device_v1::{
    self as cursor, Shape,
};
use wayland_protocols::wp::cursor_shape::v1::client::wp_cursor_shape_manager_v1 as cursor_manager;
use wayland_protocols::wp::fractional_scale::v1::client::{
    wp_fractional_scale_manager_v1 as fractional_manager, wp_fractional_scale_v1 as fractional,
};
use wayland_protocols::wp::viewporter::client::{wp_viewport, wp_viewporter};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::{
    self as layer_shell, Layer,
};
use wayland_protocols_wlr::layer_shell::v1::client::zwlr_layer_surface_v1::{
    self as layer_surface, Anchor, KeyboardInteractivity,
};
use xkbcommon::xkb;

const TICK: Duration = Duration::from_secs(1);
const TIP_DELAY: Duration = Duration::from_millis(500);
const LEFT_BUTTON: u32 = 0x110;
/// Kept free below the box on a low screen.
const EDGE: f32 = 12.0;
const PASTE_LIMIT: u64 = 64 << 20;
const TEXT_TYPES: [&str; 5] = [
    "text/plain;charset=utf-8",
    "UTF8_STRING",
    "text/plain",
    "TEXT",
    "STRING",
];
const PICTURE_TYPES: [(&str, &str); 3] = [
    ("image/png", "png"),
    ("image/jpeg", "jpg"),
    ("image/webp", "webp"),
];

static TERMINATED: AtomicBool = AtomicBool::new(false);
static WAKE: AtomicI32 = AtomicI32::new(-1);

extern "C" fn on_signal(_: i32) {
    TERMINATED.store(true, Ordering::Relaxed);
    wake();
}

fn wake() {
    // SAFETY: writing to a descriptor that stays open; safe in signal handlers.
    unsafe {
        libc::write(WAKE.load(Ordering::Relaxed), [1u8].as_ptr().cast(), 1);
    }
}

/// Results of work done on other threads.
enum Job {
    Text(Vec<u8>),
    Picture(Vec<u8>, &'static str),
    Captured(Result<Option<Vec<u8>>, String>),
    Thumbnail(PathBuf, Option<Pixmap>),
    /// The tags of a vault.
    Tags(PathBuf, Vec<String>),
}

#[derive(Default)]
struct Globals {
    compositor: Option<wl_compositor::WlCompositor>,
    shm: Option<wl_shm::WlShm>,
    seat: Option<wl_seat::WlSeat>,
    layer_shell: Option<layer_shell::ZwlrLayerShellV1>,
    wm_base: Option<xdg_wm_base::XdgWmBase>,
    data: Option<wl_data_device_manager::WlDataDeviceManager>,
    fractional: Option<fractional_manager::WpFractionalScaleManagerV1>,
    viewporter: Option<wp_viewporter::WpViewporter>,
    cursors: Option<cursor_manager::WpCursorShapeManagerV1>,
}

enum Role {
    Layer(layer_surface::ZwlrLayerSurfaceV1),
    Window(xdg_surface::XdgSurface, xdg_toplevel::XdgToplevel),
}

struct Buffer {
    shared: Shared,
    buffer: wl_buffer::WlBuffer,
    busy: bool,
}

struct Window {
    surface: wl_surface::WlSurface,
    role: Role,
    viewport: Option<wp_viewport::WpViewport>,
    fractional: Option<fractional::WpFractionalScaleV1>,
    scale: f32,
    size: (u32, u32),
    configured: bool,
    waiting: bool,
    buffers: Vec<Buffer>,
    /// Top left corner of the box.
    place: Option<(f32, f32)>,
}

impl Drop for Window {
    fn drop(&mut self) {
        for b in &self.buffers {
            b.buffer.destroy();
        }
        if let Some(f) = &self.fractional {
            f.destroy();
        }
        if let Some(v) = &self.viewport {
            v.destroy();
        }
        match &self.role {
            Role::Layer(layer) => layer.destroy(),
            Role::Window(surface, window) => {
                window.destroy();
                surface.destroy();
            }
        }
        self.surface.destroy();
    }
}

struct Keyboard {
    context: xkb::Context,
    state: Option<xkb::State>,
    compose: Option<xkb::compose::State>,
    delay: Duration,
    /// None when keys do not repeat.
    interval: Option<Duration>,
    held: Option<(u32, Instant)>,
}

#[derive(Default)]
struct Clipboard {
    device: Option<wl_data_device::WlDataDevice>,
    types: HashMap<ObjectId, Vec<String>>,
    offer: Option<wl_data_offer::WlDataOffer>,
    /// What this program copied, for as long as it is the clipboard's content.
    own: Option<(wl_data_source::WlDataSource, String)>,
}

struct Desktop {
    globals: Globals,
    handle: QueueHandle<Desktop>,
    window: Option<Window>,
    app: App,
    view: View,
    keys: Option<wl_keyboard::WlKeyboard>,
    keyboard: Keyboard,
    pointer: Option<wl_pointer::WlPointer>,
    mouse: Mouse,
    wheel: bool,
    pointer_serial: u32,
    cursor: Option<cursor::WpCursorShapeDeviceV1>,
    clipboard: Clipboard,
    serial: u32,
    hovered_since: Instant,
    redraw: bool,
    capturing: bool,
    closed: bool,
    jobs: Sender<Job>,
}

pub fn run() -> Result<(), String> {
    let connection = Connection::connect_to_env().map_err(|_| "no Wayland desktop found")?;
    let runtime =
        std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, PathBuf::from);
    let display = std::env::var("WAYLAND_DISPLAY")
        .unwrap_or_default()
        .replace('/', "-");
    let Some(instance) =
        Instance::claim(&runtime, &format!("bitig-{display}")).map_err(|e| e.to_string())?
    else {
        return Ok(());
    };
    let app = App::new(Places::find());
    let family = app.config.font.clone();
    let fonts = std::thread::spawn(move || Fonts::new(&family));

    let (wake_end, write_end) = rustix::pipe::pipe_with(
        rustix::pipe::PipeFlags::CLOEXEC | rustix::pipe::PipeFlags::NONBLOCK,
    )
    .map_err(|e| e.to_string())?;
    WAKE.store(write_end.as_raw_fd(), Ordering::Relaxed);
    for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        // SAFETY: the handler only does what is allowed inside one.
        unsafe { libc::signal(signal, on_signal as *const () as libc::sighandler_t) };
    }

    let mut queue = connection.new_event_queue();
    let handle = queue.handle();
    connection.display().get_registry(&handle, ());
    let fonts = fonts.join().map_err(|_| "could not load the fonts")??;
    let (jobs, results) = channel();
    let mut desktop = Desktop {
        globals: Globals::default(),
        handle: handle.clone(),
        window: None,
        app,
        view: View::new(Theme::load(), fonts),
        keys: None,
        keyboard: Keyboard::new(),
        pointer: None,
        mouse: Mouse::default(),
        wheel: false,
        pointer_serial: 0,
        cursor: None,
        clipboard: Clipboard::default(),
        serial: 0,
        hovered_since: Instant::now(),
        redraw: true,
        capturing: false,
        closed: false,
        jobs,
    };
    queue.roundtrip(&mut desktop).map_err(|e| e.to_string())?;
    if let (Some(data), Some(seat)) = (&desktop.globals.data, &desktop.globals.seat) {
        desktop.clipboard.device = Some(data.get_data_device(seat, &handle, ()));
    }
    desktop.open_window()?;
    let result = desktop.events(&connection, &mut queue, &results, instance, &wake_end);
    if result.is_err() && !desktop.closed {
        desktop.app.close(); // the desktop is gone, the text must not be
    }
    result
}

/// Waits for any of the descriptors; true for each that can be read.
fn wait<const N: usize>(fds: [BorrowedFd; N], timeout: Option<Duration>) -> [bool; N] {
    let mut fds = fds.map(|fd| PollFd::from_borrowed_fd(fd, PollFlags::IN));
    let time = timeout.map(|t| Timespec {
        tv_sec: t.as_secs() as i64,
        tv_nsec: i64::from(t.subsec_nanos()),
    });
    let ready = poll(&mut fds, time.as_ref()).unwrap_or(0) > 0;
    fds.map(|fd| ready && !fd.revents().is_empty())
}

impl Desktop {
    fn events(
        &mut self,
        connection: &Connection,
        queue: &mut EventQueue<Self>,
        results: &Receiver<Job>,
        instance: Instance,
        wake_end: &OwnedFd,
    ) -> Result<(), String> {
        let mut instance = Some(instance);
        let mut tick = Instant::now() + TICK;
        loop {
            queue.dispatch_pending(self).map_err(|e| e.to_string())?;
            for job in results.try_iter() {
                self.finish(job)?;
            }
            if TERMINATED.load(Ordering::Relaxed) {
                if !self.closed {
                    self.app.close();
                }
                return Ok(());
            }
            self.effects();
            if self.closed {
                instance = None; // the next start opens a new box
                if self.clipboard.own.is_none() {
                    let _ = queue.roundtrip(self);
                    return Ok(());
                }
            } else {
                if self.redraw {
                    self.draw()?;
                }
                self.load_pictures();
                self.load_tags();
            }
            connection.flush().map_err(|e| e.to_string())?;

            let timeout = self
                .next_timer(tick)
                .map(|t| t.saturating_duration_since(Instant::now()));
            let Some(guard) = queue.prepare_read() else {
                continue;
            };
            let socket = guard.connection_fd();
            let listener = instance
                .as_ref()
                .map_or(wake_end.as_fd(), |i| i.listener.as_fd());
            let [events, woken, _] = wait([socket, wake_end.as_fd(), listener], timeout);
            if events {
                match guard.read() {
                    Ok(_) => {}
                    Err(wayland_client::backend::WaylandError::Io(e))
                        if e.kind() == std::io::ErrorKind::WouldBlock => {}
                    Err(e) => return Err(e.to_string()),
                }
            } else {
                drop(guard);
            }
            if woken {
                let mut bytes = [0u8; 64];
                let _ = rustix::io::read(wake_end, &mut bytes);
            }
            if instance.as_ref().is_some_and(Instance::called) && !self.capturing {
                self.app.close();
                self.redraw = true;
            }
            if self.window.is_some() {
                self.timers(&mut tick);
            }
        }
    }

    fn next_timer(&self, tick: Instant) -> Option<Instant> {
        self.window.as_ref()?;
        let tip =
            (!self.view.show_tip && self.view.has_tip()).then(|| self.hovered_since + TIP_DELAY);
        let held = self.keyboard.held.map(|(_, at)| at);
        [Some(tick), tip, held].into_iter().flatten().min()
    }

    fn timers(&mut self, tick: &mut Instant) {
        let now = Instant::now();
        if now >= *tick {
            *tick = now + TICK;
            self.app.tick();
            self.redraw = true;
        }
        if !self.view.show_tip && self.view.has_tip() && now >= self.hovered_since + TIP_DELAY {
            self.view.show_tip = true;
            self.redraw = true;
        }
        if let Some((code, at)) = self.keyboard.held
            && now >= at
        {
            self.keyboard.held = self.keyboard.interval.map(|i| (code, now.max(at + i)));
            self.press(code, true);
        }
    }

    fn effects(&mut self) {
        for effect in std::mem::take(&mut self.app.effects) {
            match effect {
                Effect::Close => {
                    self.closed = true;
                    self.window = None;
                    self.keyboard.held = None;
                }
                Effect::Open(path) => commands::open_in_obsidian(&path),
                Effect::Notify { title, body, path } => commands::notify(&title, &body, &path),
                Effect::Capture => {
                    self.window = None;
                    self.keyboard.held = None;
                    self.mouse.left(&mut self.view);
                    self.capturing = true;
                    self.work(|| Job::Captured(commands::screenshot()));
                }
            }
        }
    }

    fn work(&self, task: impl FnOnce() -> Job + Send + 'static) {
        let jobs = self.jobs.clone();
        std::thread::spawn(move || {
            if jobs.send(task()).is_ok() {
                wake();
            }
        });
    }

    fn finish(&mut self, job: Job) -> Result<(), String> {
        self.redraw = true;
        match job {
            Job::Text(bytes) => {
                let text = String::from_utf8_lossy(&bytes);
                self.app.insert(&text);
            }
            Job::Picture(bytes, _) if bytes.is_empty() => {
                self.app.message = Some("Could not read the picture".into());
            }
            Job::Picture(bytes, extension) => self.app.add_picture(&bytes, extension),
            Job::Thumbnail(path, picture) => {
                self.view.pictures.insert(path, picture);
            }
            Job::Tags(vault, tags) => self.app.found_tags(&vault, tags),
            Job::Captured(result) => {
                self.capturing = false;
                self.app.captured(result);
                self.open_window()?;
            }
        }
        Ok(())
    }

    fn load_pictures(&mut self) {
        let scale = self.window.as_ref().map_or(1.0, |w| w.scale);
        for path in std::mem::take(&mut self.view.wanted) {
            // Marks it as being loaded.
            self.view.pictures.insert(path.clone(), None);
            self.work(move || {
                let picture = view::load_picture(&path, scale);
                Job::Thumbnail(path, picture)
            });
        }
    }

    fn load_tags(&mut self) {
        if std::mem::take(&mut self.app.tags_wanted) {
            let vault = self.app.vault().to_path_buf();
            self.work(move || {
                let tags = Vault::read(&vault).tags(&vault);
                Job::Tags(vault, tags)
            });
        }
    }

    // Window ----------------------------------------------------------------

    fn open_window(&mut self) -> Result<(), String> {
        let (g, qh) = (&self.globals, &self.handle);
        let compositor = g
            .compositor
            .as_ref()
            .ok_or("the desktop has no compositor")?;
        let surface = compositor.create_surface(qh, ());
        let role = if let Some(shell) = &g.layer_shell {
            let layer =
                shell.get_layer_surface(&surface, None, Layer::Overlay, "bitig".into(), qh, ());
            // It covers the screen, so that a click outside the box closes it.
            layer.set_anchor(Anchor::all());
            layer.set_exclusive_zone(-1);
            layer.set_keyboard_interactivity(KeyboardInteractivity::Exclusive);
            Role::Layer(layer)
        } else {
            let base = g
                .wm_base
                .as_ref()
                .ok_or("the desktop cannot show windows")?;
            let xdg = base.get_xdg_surface(&surface, qh, ());
            let window = xdg.get_toplevel(qh, ());
            window.set_title("Bitig".into());
            window.set_app_id("bitig".into());
            window.set_min_size(WIDTH as i32, HEIGHT as i32);
            window.set_max_size(WIDTH as i32, HEIGHT as i32);
            Role::Window(xdg, window)
        };
        let viewport = g
            .viewporter
            .as_ref()
            .map(|v| v.get_viewport(&surface, qh, ()));
        let fractional = match (&g.fractional, &viewport) {
            (Some(f), Some(_)) => Some(f.get_fractional_scale(&surface, qh, ())),
            _ => None,
        };
        surface.commit();
        self.window = Some(Window {
            surface,
            role,
            viewport,
            fractional,
            scale: 1.0,
            size: (0, 0),
            configured: false,
            waiting: false,
            buffers: vec![],
            place: None,
        });
        self.redraw = true;
        Ok(())
    }

    fn draw(&mut self) -> Result<(), String> {
        let Some(shm) = &self.globals.shm else {
            return Err("the desktop has no shared memory".into());
        };
        let Some(w) = &mut self.window else {
            return Ok(());
        };
        if !w.configured || w.waiting {
            return Ok(());
        }
        let size = [w.size.0, w.size.1].map(|v| (v as f32 * w.scale).round() as usize);
        w.buffers.retain(|b| {
            let fits = [b.shared.width, b.shared.height] == size;
            if !fits {
                b.buffer.destroy();
            }
            fits
        });
        let free = match w.buffers.iter().position(|b| !b.busy) {
            Some(i) => i,
            None if w.buffers.len() >= 3 => return Ok(()), // drawn once one is released
            None => {
                let shared = Shared::new(size[0], size[1]).map_err(|e| e.to_string())?;
                let (fd, len) = (shared.fd.as_fd(), shared.len() as i32);
                let pool = shm.create_pool(fd, len, &self.handle, ());
                let (width, height) = (size[0] as i32, size[1] as i32);
                let format = wl_shm::Format::Argb8888;
                let buffer =
                    pool.create_buffer(0, width, height, width * 4, format, &self.handle, ());
                pool.destroy();
                w.buffers.push(Buffer {
                    shared,
                    buffer,
                    busy: false,
                });
                w.buffers.len() - 1
            }
        };

        let (width, height) = (w.size.0 as f32, w.size.1 as f32);
        let top = if matches!(w.role, Role::Window(..)) {
            0.0
        } else {
            View::top(height)
        };
        self.view.fit(&self.app, height, top, w.scale);
        let tall = self.view.box_height(&self.app);
        let y = top.min(height - tall - EDGE).max(0.0);
        let x = ((width - WIDTH) / 2.0).max(0.0);
        let at = [x, y].map(|v| (v * w.scale).round() as usize);
        w.place = Some((at[0] as f32 / w.scale, at[1] as f32 / w.scale));

        // Without room for the shadow there is none.
        let room = at[0].min(at[1]) as f32 >= (SHADOW * w.scale).round();
        let margin = if room { SHADOW } else { 0.0 };
        let mut canvas = Canvas::new(WIDTH, HEIGHT, w.scale, margin).ok_or("could not draw")?;
        self.view.draw(&mut canvas, &self.app);
        let [left, top] = at.map(|v| v - canvas.origin as usize);
        let buffer = &mut w.buffers[free];
        let [dx, dy, dw, dh] = buffer.shared.put(&canvas.pixels, left, top);
        buffer.busy = true;
        w.surface.attach(Some(&buffer.buffer), 0, 0);
        if w.surface.version() >= 4 {
            w.surface
                .damage_buffer(dx as i32, dy as i32, dw as i32, dh as i32);
        } else {
            w.surface.damage(0, 0, i32::MAX, i32::MAX);
        }
        if let Some(v) = &w.viewport {
            v.set_destination(w.size.0 as i32, w.size.1 as i32);
        } else {
            w.surface.set_buffer_scale(w.scale as i32);
        }
        w.surface.frame(&self.handle, ());
        w.waiting = true;
        w.surface.commit();
        self.redraw = false;
        // The box may have moved or changed under a resting pointer.
        let (x, y) = (self.mouse.x, self.mouse.y);
        if self.view.hovered.is_some() && self.view.hit(x, y) != self.view.hovered.as_ref() {
            self.moved(x, y);
        }
        Ok(())
    }

    fn configured(&mut self, width: u32, height: u32) {
        let Some(w) = &mut self.window else { return };
        let size = if width == 0 || height == 0 {
            (WIDTH as u32, HEIGHT as u32)
        } else {
            (width, height)
        };
        if size != w.size {
            w.size = size;
            w.place = None;
        }
        w.configured = true;
        w.waiting = false;
        self.redraw = true;
    }

    fn scaled(&mut self, scale: f32) {
        if let Some(w) = &mut self.window
            && (w.scale - scale).abs() > f32::EPSILON
        {
            w.scale = scale;
            w.waiting = false;
            self.view.pictures.clear();
            self.redraw = true;
        }
    }

    // Pointer ---------------------------------------------------------------

    fn moved(&mut self, x: f32, y: f32) {
        let before = self.view.hovered.clone();
        if self.mouse.moved(&mut self.app, &mut self.view, x, y) {
            self.redraw = true;
        }
        if self.view.hovered != before {
            self.hovered_since = Instant::now();
            self.set_cursor();
        }
    }

    fn set_cursor(&self) {
        let Some(device) = &self.cursor else { return };
        let shape = match self.view.hovered {
            Some(Id::Field | Id::Title | Id::Tags) => Shape::Text,
            None | Some(Id::Box) => Shape::Default,
            Some(_) => Shape::Pointer,
        };
        device.set_shape(self.pointer_serial, shape);
    }

    /// From the surface to the box.
    fn inside(&self, x: f64, y: f64) -> (f32, f32) {
        let (left, top) = self
            .window
            .as_ref()
            .and_then(|w| w.place)
            .unwrap_or_default();
        (x as f32 - left, y as f32 - top)
    }

    // Keyboard --------------------------------------------------------------

    fn press(&mut self, code: u32, repeated: bool) {
        let k = &mut self.keyboard;
        let Some(state) = &k.state else { return };
        let on = |name: &str| state.mod_name_is_active(name, xkb::STATE_MODS_EFFECTIVE);
        let (ctrl, shift) = (on(xkb::MOD_NAME_CTRL), on(xkb::MOD_NAME_SHIFT));
        if on(xkb::MOD_NAME_ALT) || on(xkb::MOD_NAME_LOGO) {
            return;
        }
        let code = xkb::Keycode::new(code + 8); // evdev codes start 8 lower
        let mut sym = state.key_get_one_sym(code);
        let mut text = state.key_get_utf8(code);
        if let Some(compose) = k.compose.as_mut().filter(|_| !repeated) {
            compose.feed(sym);
            match compose.status() {
                xkb::compose::Status::Composing => return,
                xkb::compose::Status::Cancelled => return compose.reset(),
                xkb::compose::Status::Composed => {
                    text = compose.utf8().unwrap_or_default();
                    sym = compose.keysym().unwrap_or(sym);
                    compose.reset();
                }
                xkb::compose::Status::Nothing => {}
            }
        }
        match input::key(&mut self.app, &mut self.view, sym, ctrl, shift, &text) {
            Some(Clip::Copy) => self.copy(),
            Some(Clip::Cut) => {
                self.copy();
                self.app.edit(|e| e.erase_selection());
            }
            Some(Clip::Paste) => self.paste(),
            None => {}
        }
        self.redraw = true;
    }

    // Clipboard -------------------------------------------------------------

    fn copy(&mut self) {
        let text = self.app.active().selected().to_string();
        let (Some(manager), Some(device)) = (&self.globals.data, &self.clipboard.device) else {
            return;
        };
        if text.is_empty() {
            return;
        }
        let source = manager.create_data_source(&self.handle, ());
        for name in TEXT_TYPES {
            source.offer(name.into());
        }
        device.set_selection(Some(&source), self.serial);
        if let Some((old, _)) = self.clipboard.own.replace((source, text)) {
            old.destroy();
        }
    }

    /// Text goes in as it is, a picture as a file of the vault.
    fn paste(&mut self) {
        if let Some((_, text)) = &self.clipboard.own {
            let text = text.clone();
            self.app.insert(&text);
            return;
        }
        let Some(offer) = self.clipboard.offer.clone() else {
            return;
        };
        let types = self
            .clipboard
            .types
            .get(&offer.id())
            .cloned()
            .unwrap_or_default();
        let has = |name: &str| types.iter().any(|t| t == name);
        if let Some(name) = TEXT_TYPES.into_iter().find(|t| has(t)) {
            self.receive(&offer, name, Job::Text);
        } else if let Some((name, extension)) = PICTURE_TYPES.into_iter().find(|(t, _)| has(t)) {
            self.receive(&offer, name, move |bytes| Job::Picture(bytes, extension));
        }
    }

    fn receive(
        &self,
        offer: &wl_data_offer::WlDataOffer,
        name: &str,
        then: impl FnOnce(Vec<u8>) -> Job + Send + 'static,
    ) {
        let Ok((from, to)) = rustix::pipe::pipe_with(rustix::pipe::PipeFlags::CLOEXEC) else {
            return;
        };
        offer.receive(name.into(), to.as_fd());
        drop(to);
        self.work(move || {
            let mut bytes = Vec::new();
            let mut from = File::from(from).take(PASTE_LIMIT);
            let mut part = vec![0; 1 << 16];
            // Whoever owns the clipboard may hang; do not wait forever.
            while wait([from.get_ref().as_fd()], Some(Duration::from_secs(5)))[0] {
                match from.read(&mut part) {
                    Ok(0) | Err(_) => return then(bytes),
                    Ok(n) => bytes.extend_from_slice(&part[..n]),
                }
            }
            then(Vec::new())
        });
    }
}

impl Keyboard {
    fn new() -> Self {
        let context = xkb::Context::new(xkb::CONTEXT_NO_FLAGS);
        let locale = ["LC_ALL", "LC_CTYPE", "LANG"]
            .iter()
            .filter_map(std::env::var_os)
            .find(|v| !v.is_empty())
            .unwrap_or_else(|| "C".into());
        let table =
            xkb::compose::Table::new_from_locale(&context, &locale, xkb::compose::COMPILE_NO_FLAGS);
        let compose = table
            .ok()
            .map(|t| xkb::compose::State::new(&t, xkb::compose::STATE_NO_FLAGS));
        Keyboard {
            context,
            state: None,
            compose,
            delay: Duration::from_millis(400),
            interval: Some(Duration::from_millis(40)),
            held: None,
        }
    }

    fn set_keymap(&mut self, fd: OwnedFd, size: usize) {
        let format = xkb::KEYMAP_FORMAT_TEXT_V1;
        // SAFETY: the compositor promises a readable file of this size.
        let map = unsafe {
            xkb::Keymap::new_from_fd(
                &self.context,
                fd,
                size,
                format,
                xkb::KEYMAP_COMPILE_NO_FLAGS,
            )
        };
        if let Ok(Some(map)) = map {
            self.state = Some(xkb::State::new(&map));
        }
    }
}

// Events --------------------------------------------------------------------

impl Dispatch<wl_registry::WlRegistry, ()> for Desktop {
    fn event(
        s: &mut Self,
        r: &wl_registry::WlRegistry,
        e: wl_registry::Event,
        (): &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = e
        else {
            return;
        };
        let g = &mut s.globals;
        match interface.as_str() {
            "wl_compositor" => g.compositor = Some(r.bind(name, version.min(6), qh, ())),
            "wl_shm" => g.shm = Some(r.bind(name, 1, qh, ())),
            "wl_seat" if g.seat.is_none() => g.seat = Some(r.bind(name, version.min(7), qh, ())),
            "zwlr_layer_shell_v1" => g.layer_shell = Some(r.bind(name, version.min(4), qh, ())),
            "xdg_wm_base" => g.wm_base = Some(r.bind(name, 1, qh, ())),
            "wl_data_device_manager" => g.data = Some(r.bind(name, version.min(3), qh, ())),
            "wp_fractional_scale_manager_v1" => g.fractional = Some(r.bind(name, 1, qh, ())),
            "wp_viewporter" => g.viewporter = Some(r.bind(name, 1, qh, ())),
            "wp_cursor_shape_manager_v1" => g.cursors = Some(r.bind(name, 1, qh, ())),
            _ => {}
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for Desktop {
    fn event(
        s: &mut Self,
        seat: &wl_seat::WlSeat,
        e: wl_seat::Event,
        (): &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(has),
        } = e
        else {
            return;
        };
        // Devices come and go, and this event repeats with every change.
        match (&s.keys, has.contains(wl_seat::Capability::Keyboard)) {
            (None, true) => s.keys = Some(seat.get_keyboard(qh, ())),
            (Some(old), false) => {
                if old.version() >= 3 {
                    old.release();
                }
                s.keys = None;
                s.keyboard.held = None;
            }
            _ => {}
        }
        match (&s.pointer, has.contains(wl_seat::Capability::Pointer)) {
            (None, true) => {
                let pointer = seat.get_pointer(qh, ());
                s.cursor = s
                    .globals
                    .cursors
                    .as_ref()
                    .map(|c| c.get_pointer(&pointer, qh, ()));
                s.pointer = Some(pointer);
            }
            (Some(old), false) => {
                if let Some(cursor) = s.cursor.take() {
                    cursor.destroy();
                }
                if old.version() >= 3 {
                    old.release();
                }
                s.pointer = None;
                s.mouse.left(&mut s.view);
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for Desktop {
    fn event(
        s: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        e: wl_keyboard::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match e {
            wl_keyboard::Event::Keymap {
                format: WEnum::Value(wl_keyboard::KeymapFormat::XkbV1),
                fd,
                size,
            } => {
                s.keyboard.set_keymap(fd, size as usize);
            }
            wl_keyboard::Event::Leave { .. } => s.keyboard.held = None,
            wl_keyboard::Event::Modifiers {
                mods_depressed,
                mods_latched,
                mods_locked,
                group,
                ..
            } => {
                if let Some(state) = &mut s.keyboard.state {
                    state.update_mask(mods_depressed, mods_latched, mods_locked, 0, 0, group);
                }
            }
            wl_keyboard::Event::RepeatInfo { rate, delay } => {
                s.keyboard.interval =
                    (rate > 0).then(|| Duration::from_secs_f64(1.0 / f64::from(rate)));
                s.keyboard.delay = Duration::from_millis(delay.max(0) as u64);
            }
            wl_keyboard::Event::Key {
                serial,
                key,
                state: WEnum::Value(state),
                ..
            } => {
                s.serial = serial;
                if state == wl_keyboard::KeyState::Pressed {
                    if s.window.is_none() {
                        return;
                    }
                    let repeats =
                        s.keyboard.state.as_ref().is_some_and(|x| {
                            x.get_keymap().key_repeats(xkb::Keycode::new(key + 8))
                        });
                    if repeats {
                        let at = Instant::now() + s.keyboard.delay;
                        s.keyboard.held = s.keyboard.interval.map(|_| (key, at));
                    }
                    s.press(key, false);
                } else if s.keyboard.held.is_some_and(|(held, _)| held == key) {
                    s.keyboard.held = None;
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for Desktop {
    fn event(
        s: &mut Self,
        _: &wl_pointer::WlPointer,
        e: wl_pointer::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if s.window.is_none() {
            return;
        }
        match e {
            wl_pointer::Event::Enter {
                serial,
                surface_x,
                surface_y,
                ..
            } => {
                s.pointer_serial = serial;
                let (x, y) = s.inside(surface_x, surface_y);
                s.moved(x, y);
                s.set_cursor();
            }
            wl_pointer::Event::Leave { .. } => {
                s.mouse.left(&mut s.view);
                s.redraw = true;
            }
            wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } => {
                let (x, y) = s.inside(surface_x, surface_y);
                s.moved(x, y);
            }
            wl_pointer::Event::Button {
                serial,
                button: LEFT_BUTTON,
                state: WEnum::Value(state),
                ..
            } => {
                s.serial = serial;
                if state == wl_pointer::ButtonState::Pressed {
                    let shift = s.keyboard.state.as_ref().is_some_and(|k| {
                        k.mod_name_is_active(xkb::MOD_NAME_SHIFT, xkb::STATE_MODS_EFFECTIVE)
                    });
                    s.mouse.press(&mut s.app, &mut s.view, shift);
                } else {
                    s.mouse.release(&mut s.app, &mut s.view);
                }
                s.redraw = true;
            }
            wl_pointer::Event::AxisSource {
                axis_source: WEnum::Value(source),
            } => {
                s.wheel = source == wl_pointer::AxisSource::Wheel;
            }
            wl_pointer::Event::Axis {
                axis: WEnum::Value(wl_pointer::Axis::VerticalScroll),
                value,
                ..
            } => {
                let by = value as f32 * if s.wheel { 2.4 } else { 1.0 };
                let (x, y) = (s.mouse.x, s.mouse.y);
                s.view.wheel(&s.app, x, y, by);
                s.view.show_tip = false;
                s.redraw = true;
            }
            _ => {}
        }
    }
}

impl Dispatch<layer_surface::ZwlrLayerSurfaceV1, ()> for Desktop {
    fn event(
        s: &mut Self,
        l: &layer_surface::ZwlrLayerSurfaceV1,
        e: layer_surface::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        // Events for a window that was closed meanwhile no longer count.
        let current = s
            .window
            .as_ref()
            .is_some_and(|w| matches!(&w.role, Role::Layer(now) if now == l));
        match e {
            layer_surface::Event::Configure {
                serial,
                width,
                height,
            } if current => {
                l.ack_configure(serial);
                s.configured(width, height);
            }
            layer_surface::Event::Closed if current => s.app.close(),
            _ => {}
        }
    }
}

impl Dispatch<xdg_surface::XdgSurface, ()> for Desktop {
    fn event(
        s: &mut Self,
        x: &xdg_surface::XdgSurface,
        e: xdg_surface::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_surface::Event::Configure { serial } = e {
            x.ack_configure(serial);
            s.configured(0, 0);
        }
    }
}

impl Dispatch<xdg_toplevel::XdgToplevel, ()> for Desktop {
    fn event(
        s: &mut Self,
        _: &xdg_toplevel::XdgToplevel,
        e: xdg_toplevel::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if matches!(e, xdg_toplevel::Event::Close) {
            s.app.close();
            s.redraw = true;
        }
    }
}

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for Desktop {
    fn event(
        _: &mut Self,
        base: &xdg_wm_base::XdgWmBase,
        e: xdg_wm_base::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = e {
            base.pong(serial);
        }
    }
}

impl Dispatch<wl_surface::WlSurface, ()> for Desktop {
    fn event(
        s: &mut Self,
        _: &wl_surface::WlSurface,
        e: wl_surface::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_surface::Event::PreferredBufferScale { factor } = e
            && s.window.as_ref().is_some_and(|w| w.fractional.is_none())
        {
            s.scaled(factor.max(1) as f32);
        }
    }
}

impl Dispatch<fractional::WpFractionalScaleV1, ()> for Desktop {
    fn event(
        s: &mut Self,
        _: &fractional::WpFractionalScaleV1,
        e: fractional::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let fractional::Event::PreferredScale { scale } = e {
            s.scaled(scale as f32 / 120.0);
        }
    }
}

impl Dispatch<wl_callback::WlCallback, ()> for Desktop {
    fn event(
        s: &mut Self,
        _: &wl_callback::WlCallback,
        _: wl_callback::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let Some(w) = &mut s.window {
            w.waiting = false;
        }
    }
}

impl Dispatch<wl_buffer::WlBuffer, ()> for Desktop {
    fn event(
        s: &mut Self,
        b: &wl_buffer::WlBuffer,
        _: wl_buffer::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let buffers = s.window.iter_mut().flat_map(|w| &mut w.buffers);
        for buffer in buffers.filter(|x| x.buffer == *b) {
            buffer.busy = false;
        }
    }
}

impl Dispatch<wl_data_device::WlDataDevice, ()> for Desktop {
    fn event(
        s: &mut Self,
        _: &wl_data_device::WlDataDevice,
        e: wl_data_device::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_data_device::Event::Selection { id } = e
            && let Some(old) = std::mem::replace(&mut s.clipboard.offer, id)
        {
            s.clipboard.types.remove(&old.id());
            old.destroy();
        }
    }

    event_created_child!(Desktop, wl_data_device::WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (wl_data_offer::WlDataOffer, ()),
    ]);
}

impl Dispatch<wl_data_offer::WlDataOffer, ()> for Desktop {
    fn event(
        s: &mut Self,
        o: &wl_data_offer::WlDataOffer,
        e: wl_data_offer::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_data_offer::Event::Offer { mime_type } = e {
            s.clipboard.types.entry(o.id()).or_default().push(mime_type);
        }
    }
}

impl Dispatch<wl_data_source::WlDataSource, ()> for Desktop {
    fn event(
        s: &mut Self,
        source: &wl_data_source::WlDataSource,
        e: wl_data_source::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let own = s.clipboard.own.as_ref().filter(|(mine, _)| mine == source);
        match e {
            wl_data_source::Event::Send { fd, .. } => {
                if let Some((_, text)) = own {
                    let text = text.clone();
                    // The reader may be slow.
                    std::thread::spawn(move || File::from(fd).write_all(text.as_bytes()));
                }
            }
            wl_data_source::Event::Cancelled => {
                if own.is_some() {
                    s.clipboard.own = None;
                }
                source.destroy();
            }
            _ => {}
        }
    }
}

delegate_noop!(Desktop: ignore wl_shm::WlShm);
delegate_noop!(Desktop: wl_compositor::WlCompositor);
delegate_noop!(Desktop: wl_shm_pool::WlShmPool);
delegate_noop!(Desktop: wl_data_device_manager::WlDataDeviceManager);
delegate_noop!(Desktop: layer_shell::ZwlrLayerShellV1);
delegate_noop!(Desktop: fractional_manager::WpFractionalScaleManagerV1);
delegate_noop!(Desktop: wp_viewporter::WpViewporter);
delegate_noop!(Desktop: wp_viewport::WpViewport);
delegate_noop!(Desktop: cursor_manager::WpCursorShapeManagerV1);
delegate_noop!(Desktop: cursor::WpCursorShapeDeviceV1);
