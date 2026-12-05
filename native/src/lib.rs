//! patui's native library: egui in a winit window drawn with wgpu, behind
//! a C interface the pat package calls (src/patui.pat's externs).
//!
//! The pat program owns the loop. `patui_frame` ends the previous frame
//! (egui's pass tessellated and drawn), pumps the window's events
//! (winit's `pump_app_events`, a few milliseconds at most) and begins the
//! next pass with the root `Ui` on the stack. A widget call draws into the
//! `Ui` at the top of the stack and returns what egui's does (a click, a
//! changed value). A container (`patui_window_begin`, `patui_row_begin`)
//! pushes a `Ui`; its `patui_end` pops it (the pat side's guard drop).
//!
//! A headless app has no window: its frames run egui's passes on an input
//! the program queues (`patui_test_click`, `patui_test_type`), which is
//! how the package's tests drive it.
//!
//! Every handle is an index into this library's table; 0 is no handle.
//! The last error is kept for `patui_last_error`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{c_char, CStr, CString};
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui_wgpu::wgpu;
use egui::{Align, Id, Layout, Pos2, Rect, Ui, UiBuilder, Vec2};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::platform::pump_events::{EventLoopExtPumpEvents, PumpStatus};
use winit::window::{Window, WindowId};

thread_local! {
    static APPS: RefCell<Vec<Option<App>>> = const { RefCell::new(Vec::new()) };
    static LAST_ERROR: RefCell<CString> = RefCell::new(CString::default());
}

fn set_error(msg: impl Into<String>) {
    let s = msg.into().replace('\0', " ");
    LAST_ERROR.with(|e| *e.borrow_mut() = CString::new(s).unwrap_or_default());
}

fn text(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

/// A `Ui` on the stack and how its scope ends.
enum Scope {
    /// the frame's root: the whole window's area
    Root(Ui),
    /// a window: its layer's `Ui`, the frame inside it, and its id (the
    /// title bar drags it)
    Window { outer: Ui, frame: egui::containers::frame::Prepared, id: Id, title_h: f32 },
    /// a child `Ui` laid out inside its parent (a row, a column, an
    /// indented group): the parent advances past it at its end
    Child(Ui),
}

impl Scope {
    fn ui(&mut self) -> &mut Ui {
        match self {
            Scope::Root(u) | Scope::Child(u) => u,
            Scope::Window { frame, .. } => &mut frame.content_ui,
        }
    }
}

/// The window, its surface and egui's winit and wgpu halves.
struct Gfx {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    renderer: egui_wgpu::Renderer,
    state: egui_winit::State,
}

/// The winit side: the window is made when the loop resumes (winit's
/// rule), its events go to egui.
struct Handler {
    ctx: egui::Context,
    title: String,
    size: (u32, u32),
    gfx: Option<Gfx>,
    closed: bool,
    error: Option<String>,
    events: usize,
}

impl ApplicationHandler for Handler {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.gfx.is_some() || self.error.is_some() {
            return;
        }
        match make_gfx(el, &self.ctx, &self.title, self.size) {
            Ok(g) => self.gfx = Some(g),
            Err(e) => self.error = Some(e),
        }
    }

    fn window_event(&mut self, _el: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(g) = self.gfx.as_mut() else { return };
        self.events += 1;
        let _ = g.state.on_window_event(&g.window, &event);
        match event {
            WindowEvent::CloseRequested => self.closed = true,
            WindowEvent::Resized(s) if s.width > 0 && s.height > 0 => {
                g.config.width = s.width;
                g.config.height = s.height;
                g.surface.configure(&g.device, &g.config);
            }
            _ => {}
        }
    }
}

fn make_gfx(el: &ActiveEventLoop, ctx: &egui::Context, title: &str, size: (u32, u32)) -> Result<Gfx, String> {
    let attrs = Window::default_attributes()
        .with_title(title)
        .with_inner_size(winit::dpi::LogicalSize::new(size.0 as f64, size.1 as f64));
    let window = Arc::new(el.create_window(attrs).map_err(|e| format!("cannot open a window: {}", e))?);
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let surface = instance.create_surface(window.clone()).map_err(|e| format!("no surface for the window: {}", e))?;
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::LowPower,
        compatible_surface: Some(&surface),
        ..Default::default()
    }))
    .map_err(|e| format!("no GPU adapter: {}", e))?;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
        .map_err(|e| format!("no GPU device: {}", e))?;
    let px = window.inner_size();
    let caps = surface.get_capabilities(&adapter);
    let format = caps.formats.iter().copied().find(|f| !f.is_srgb()).unwrap_or(caps.formats[0]);
    let config = wgpu::SurfaceConfiguration {
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        format,
        color_space: wgpu::SurfaceColorSpace::Auto,
        width: px.width.max(1),
        height: px.height.max(1),
        present_mode: wgpu::PresentMode::AutoVsync,
        desired_maximum_frame_latency: 2,
        alpha_mode: caps.alpha_modes[0],
        view_formats: vec![],
    };
    surface.configure(&device, &config);
    let renderer = egui_wgpu::Renderer::new(&device, format, egui_wgpu::RendererOptions::default());
    let state = egui_winit::State::new(ctx.clone(), egui::ViewportId::ROOT, &window, Some(window.scale_factor() as f32), None, None);
    Ok(Gfx { window, surface, device, queue, config, renderer, state })
}

/// One app: egui's context, the window (none when headless), the `Ui`
/// stack of the frame being built, what the program keeps between frames
/// (window positions, textures).
struct App {
    ctx: egui::Context,
    event_loop: Option<EventLoop<()>>,
    handler: Option<Handler>,
    /// headless: the screen's size and the queued input
    headless: Option<(Vec2, Vec<egui::Event>)>,
    stack: Vec<Scope>,
    in_pass: bool,
    frames: u64,
    start: Instant,
    window_pos: HashMap<Id, Pos2>,
    textures: Vec<egui::TextureHandle>,
    plot: Option<PlotRec>,
    /// headless: the last frame's widgets by label (their rects), so a
    /// test can click one
    labels: HashMap<String, Rect>,
    /// headless: input for the frame after the next (typed text waits
    /// for the click that focuses its field)
    later: Vec<egui::Event>,
    /// a screenshot asked for: the PNG file the next drawn frame goes to
    shot: Option<String>,
}

/// A plot being built: its lines, drawn at its end.
struct PlotRec {
    id: String,
    height: f32,
    lines: Vec<(String, Vec<[f64; 2]>)>,
    points: Vec<(String, Vec<[f64; 2]>)>,
}

fn with_app<R>(h: i64, default: R, f: impl FnOnce(&mut App) -> R) -> R {
    APPS.with(|a| {
        let mut a = a.borrow_mut();
        match a.get_mut((h - 1).max(0) as usize).and_then(|x| x.as_mut()) {
            Some(app) if h > 0 => f(app),
            _ => {
                set_error(format!("no app with handle {}", h));
                default
            }
        }
    })
}

/// The `Ui` at the top of the stack, outside a frame: none.
fn with_ui<R>(h: i64, default: R, f: impl FnOnce(&mut Ui, &mut App) -> R) -> R {
    let mut default = Some(default);
    let r = with_app(h, None, |app| {
        let Some(mut top) = app.stack.pop() else {
            set_error("a widget outside a frame (call frame() first)");
            return None;
        };
        let r = f(top.ui(), app);
        app.stack.push(top);
        Some(r)
    });
    match r {
        Some(r) => r,
        None => default.take().unwrap(),
    }
}

fn new_app(app: App) -> i64 {
    APPS.with(|a| {
        let mut a = a.borrow_mut();
        a.push(Some(app));
        a.len() as i64
    })
}

fn blank(ctx: egui::Context) -> App {
    App {
        ctx,
        event_loop: None,
        handler: None,
        headless: None,
        stack: Vec::new(),
        in_pass: false,
        frames: 0,
        start: Instant::now(),
        window_pos: HashMap::new(),
        textures: Vec::new(),
        plot: None,
        labels: HashMap::new(),
        later: Vec::new(),
        shot: None,
    }
}

/// A window of `w` by `h` points titled `title`: its handle, 0 when no
/// window can open (`patui_last_error` says why).
#[no_mangle]
pub extern "C" fn patui_open(title: *const c_char, w: i64, h: i64) -> i64 {
    let ctx = egui::Context::default();
    let mut el = match EventLoop::new() {
        Ok(el) => el,
        Err(e) => {
            set_error(format!("no event loop (a window needs the main thread and a display): {}", e));
            return 0;
        }
    };
    let mut handler = Handler { ctx: ctx.clone(), title: text(title), size: (w.max(1) as u32, h.max(1) as u32), gfx: None, closed: false, error: None, events: 0 };
    // the window appears on the loop's first turns
    for _ in 0..50 {
        let _ = el.pump_app_events(Some(Duration::from_millis(10)), &mut handler);
        if handler.gfx.is_some() || handler.error.is_some() {
            break;
        }
    }
    if let Some(e) = handler.error.take() {
        set_error(e);
        return 0;
    }
    if handler.gfx.is_none() {
        set_error("the window did not open");
        return 0;
    }
    let mut app = blank(ctx);
    app.event_loop = Some(el);
    app.handler = Some(handler);
    new_app(app)
}

/// A headless app of `w` by `h` points: frames run on queued input, no
/// window (tests).
#[no_mangle]
pub extern "C" fn patui_headless(w: i64, h: i64) -> i64 {
    let mut app = blank(egui::Context::default());
    app.headless = Some((Vec2::new(w as f32, h as f32), Vec::new()));
    new_app(app)
}

/// Close an app (its window too).
#[no_mangle]
pub extern "C" fn patui_close(h: i64) {
    APPS.with(|a| {
        if let Some(slot) = a.borrow_mut().get_mut((h - 1).max(0) as usize) {
            *slot = None;
        }
    });
}

/// The last error's message.
#[no_mangle]
pub extern "C" fn patui_last_error() -> *const c_char {
    LAST_ERROR.with(|e| e.borrow().as_ptr())
}

/// End the frame being built (drawn), then begin the next one: 1, or 0
/// once the window was closed (no frame begun).
#[no_mangle]
pub extern "C" fn patui_frame(h: i64) -> i64 {
    with_app(h, 0, |app| {
        end_pass(app);
        // the window's events: wait a little when nothing asks for a
        // repaint (a still window costs no CPU), not at all otherwise
        let mut input = if let (Some(el), Some(hd)) = (app.event_loop.as_mut(), app.handler.as_mut()) {
            let wait = if app.ctx.has_requested_repaint() || app.frames < 2 { Duration::ZERO } else { Duration::from_millis(50) };
            let deadline = Instant::now() + wait;
            hd.events = 0;
            loop {
                let left = deadline.saturating_duration_since(Instant::now());
                if let PumpStatus::Exit(_) = el.pump_app_events(Some(left), hd) {
                    hd.closed = true;
                }
                if hd.closed || hd.events > 0 || Instant::now() >= deadline {
                    break;
                }
            }
            if hd.closed {
                return 0;
            }
            let g = hd.gfx.as_mut().unwrap();
            g.state.take_egui_input(&g.window)
        } else if let Some((size, queued)) = app.headless.as_mut() {
            let events = std::mem::replace(queued, std::mem::take(&mut app.later));
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, *size)),
                time: Some(app.start.elapsed().as_secs_f64()),
                events,
                ..Default::default()
            }
        } else {
            return 0;
        };
        input.time = Some(app.start.elapsed().as_secs_f64());
        app.ctx.begin_pass(input);
        app.in_pass = true;
        app.frames += 1;
        app.labels.clear();
        // the root: the whole screen, the panel's colour behind it
        let screen = app.ctx.content_rect();
        let root = Ui::new(
            app.ctx.clone(),
            Id::unique("patui_root"),
            UiBuilder::new().layer_id(egui::LayerId::background()).max_rect(screen.shrink(8.0)),
        );
        root.painter().rect_filled(screen, 0.0, app.ctx.global_style().visuals.panel_fill);
        app.stack.push(Scope::Root(root));
        1
    })
}

/// The pass being built, ended: its shapes drawn to the window (none
/// when headless), its platform output (cursor, clipboard) applied.
fn end_pass(app: &mut App) {
    if !app.in_pass {
        return;
    }
    while app.stack.len() > 0 {
        pop_scope(app);
    }
    app.in_pass = false;
    let out = app.ctx.end_pass();
    let Some(hd) = app.handler.as_mut() else { return };
    let Some(g) = hd.gfx.as_mut() else { return };
    g.state.handle_platform_output(&g.window, out.platform_output);
    let ppp = out.pixels_per_point;
    let jobs = app.ctx.tessellate(out.shapes, ppp);
    for (id, deltas) in &out.textures_delta.set {
        for delta in deltas {
            g.renderer.update_texture(&g.device, &g.queue, *id, delta);
        }
    }
    let frame = match g.surface.get_current_texture() {
        wgpu::CurrentSurfaceTexture::Success(f) | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
        _ => {
            g.surface.configure(&g.device, &g.config);
            return;
        }
    };
    let view = frame.texture.create_view(&wgpu::TextureViewDescriptor::default());
    let screen = egui_wgpu::ScreenDescriptor { size_in_pixels: [g.config.width, g.config.height], pixels_per_point: ppp };
    let mut enc = g.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("patui") });
    let cmds = g.renderer.update_buffers(&g.device, &g.queue, &mut enc, &jobs, &screen);
    {
        let pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("patui"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        let mut pass = pass.forget_lifetime();
        g.renderer.render(&mut pass, &jobs, &screen);
    }
    g.queue.submit(cmds.into_iter().chain(std::iter::once(enc.finish())));
    g.window.pre_present_notify();
    g.queue.present(frame);
    if let Some(path) = app.shot.take() {
        if let Err(e) = screenshot(g, &jobs, &screen, &path) {
            set_error(e);
        }
    }
    for id in &out.textures_delta.free {
        g.renderer.free_texture(id);
    }
}

/// The frame's shapes drawn again into a texture read back to a PNG file
/// (the window's own surface cannot be read).
fn screenshot(g: &mut Gfx, jobs: &[egui::ClippedPrimitive], screen: &egui_wgpu::ScreenDescriptor, path: &str) -> Result<(), String> {
    let (w, h) = (g.config.width, g.config.height);
    let tex = g.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("patui shot"),
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: g.config.format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
    let row = (w * 4).div_ceil(256) * 256;
    let buf = g.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("patui shot"),
        size: (row * h) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = g.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("patui shot") });
    let cmds = g.renderer.update_buffers(&g.device, &g.queue, &mut enc, jobs, screen);
    {
        let pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("patui shot"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        let mut pass = pass.forget_lifetime();
        g.renderer.render(&mut pass, jobs, screen);
    }
    enc.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo { texture: &tex, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        wgpu::TexelCopyBufferInfo { buffer: &buf, layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) } },
        wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
    );
    g.queue.submit(cmds.into_iter().chain(std::iter::once(enc.finish())));
    let slice = buf.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    let _ = g.device.poll(wgpu::PollType::wait_indefinitely());
    let data = slice.get_mapped_range().map_err(|e| format!("cannot read the screenshot back: {:?}", e))?;
    let bgra = matches!(g.config.format, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb);
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let line = &data[(y * row) as usize..(y * row + w * 4) as usize];
        for p in line.chunks(4) {
            if bgra {
                px.extend_from_slice(&[p[2], p[1], p[0], 255]);
            } else {
                px.extend_from_slice(&[p[0], p[1], p[2], 255]);
            }
        }
    }
    drop(data);
    buf.unmap();
    let file = std::fs::File::create(path).map_err(|e| format!("cannot write {}: {}", path, e))?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().and_then(|mut wr| wr.write_image_data(&px)).map_err(|e| format!("cannot write {}: {}", path, e))?;
    Ok(())
}

/// Write the next drawn frame to a PNG file (a window's app).
#[no_mangle]
pub extern "C" fn patui_screenshot(h: i64, path: *const c_char) -> i64 {
    let path = text(path);
    with_app(h, 0, |app| {
        if app.handler.is_none() {
            set_error("a headless app draws nothing to capture");
            return 0;
        }
        app.shot = Some(path);
        app.ctx.request_repaint();
        1
    })
}

/// Pop the top scope: a window's frame ends inside its layer, a child
/// advances its parent past it.
fn pop_scope(app: &mut App) {
    match app.stack.pop() {
        Some(Scope::Window { mut outer, frame, id, title_h }) => {
            let resp = frame.end(&mut outer);
            // the title bar moves the window; a click brings it up
            let bar = Rect::from_min_size(resp.rect.min, Vec2::new(resp.rect.width(), title_h));
            let drag = outer.interact(bar, id.with("bar"), egui::Sense::click_and_drag());
            if drag.dragged() {
                let p = app.window_pos.entry(id).or_insert(resp.rect.min);
                *p += drag.drag_delta();
            }
            if resp.clicked() || drag.is_pointer_button_down_on() {
                app.ctx.move_to_top(outer.layer_id());
            }
        }
        Some(Scope::Child(child)) => {
            if let Some(parent) = app.stack.last_mut() {
                parent.ui().advance_cursor_after_rect(child.min_rect());
            }
        }
        Some(Scope::Root(_)) | None => {}
    }
}

/// End the scope at the top of the stack (a guard's drop).
#[no_mangle]
pub extern "C" fn patui_end(h: i64) {
    with_app(h, (), |app| {
        if app.stack.len() > 1 {
            pop_scope(app);
        }
    })
}

/// Begin a window titled `title`, first placed at (x, y): its widgets
/// follow until its `patui_end`.
#[no_mangle]
pub extern "C" fn patui_window_begin(h: i64, title: *const c_char, x: f64, y: f64) -> i64 {
    let title = text(title);
    with_app(h, 0, |app| {
        if !app.in_pass {
            set_error("a window outside a frame");
            return 0;
        }
        let id = Id::unique(("patui_window", &title));
        let pos = *app.window_pos.entry(id).or_insert(Pos2::new(x as f32, y as f32));
        let layer = egui::LayerId::new(egui::Order::Middle, id);
        let screen = app.ctx.content_rect();
        let mut outer = Ui::new(app.ctx.clone(), id, UiBuilder::new().layer_id(layer).max_rect(Rect::from_min_max(pos, screen.max)));
        let style = app.ctx.global_style();
        let mut frame = egui::Frame::window(&style).begin(&mut outer);
        let ui = &mut frame.content_ui;
        let before = ui.cursor().min.y;
        ui.label(egui::RichText::new(&title).strong());
        ui.separator();
        let title_h = ui.cursor().min.y - before + 6.0;
        app.stack.push(Scope::Window { outer, frame, id, title_h });
        1
    })
}

/// Begin a child laid out in a row (`dir` 0), a column (1), or an
/// indented column (2): its widgets follow until its `patui_end`.
#[no_mangle]
pub extern "C" fn patui_group_begin(h: i64, dir: i64) -> i64 {
    with_app(h, 0, |app| {
        let Some(top) = app.stack.last_mut() else {
            set_error("a row outside a frame");
            return 0;
        };
        let parent = top.ui();
        let layout = match dir {
            0 => Layout::left_to_right(Align::Min),
            _ => Layout::top_down(Align::Min),
        };
        let mut rect = parent.available_rect_before_wrap();
        if dir == 2 {
            rect.min.x += parent.spacing().indent;
        }
        let child = parent.new_child(UiBuilder::new().max_rect(rect).layout(layout));
        app.stack.push(Scope::Child(child));
        1
    })
}

fn note(app: &mut App, key: &str, r: &egui::Response) {
    if app.headless.is_some() {
        app.labels.insert(key.to_string(), r.rect);
    }
}

#[no_mangle]
pub extern "C" fn patui_label(h: i64, s: *const c_char) {
    let s = text(s);
    with_ui(h, (), |ui, _| {
        ui.label(s);
    })
}

#[no_mangle]
pub extern "C" fn patui_heading(h: i64, s: *const c_char) {
    let s = text(s);
    with_ui(h, (), |ui, _| {
        ui.heading(s);
    })
}

#[no_mangle]
pub extern "C" fn patui_monospace(h: i64, s: *const c_char) {
    let s = text(s);
    with_ui(h, (), |ui, _| {
        ui.monospace(s);
    })
}

#[no_mangle]
pub extern "C" fn patui_separator(h: i64) {
    with_ui(h, (), |ui, _| {
        ui.separator();
    })
}

#[no_mangle]
pub extern "C" fn patui_space(h: i64, px: f64) {
    with_ui(h, (), |ui, _| ui.add_space(px as f32))
}

/// 1 when the button was clicked this frame.
#[no_mangle]
pub extern "C" fn patui_button(h: i64, s: *const c_char) -> i64 {
    let s = text(s);
    with_ui(h, 0, |ui, app| {
        let r = ui.button(&s);
        note(app, &s, &r);
        r.clicked() as i64
    })
}

/// The checkbox's state after this frame (`v` before).
#[no_mangle]
pub extern "C" fn patui_checkbox(h: i64, s: *const c_char, v: i64) -> i64 {
    let s = text(s);
    with_ui(h, v, |ui, app| {
        let mut b = v != 0;
        let r = ui.checkbox(&mut b, &s);
        note(app, &s, &r);
        b as i64
    })
}

/// A slider's value after this frame.
#[no_mangle]
pub extern "C" fn patui_slider_int(h: i64, s: *const c_char, v: i64, lo: i64, hi: i64) -> i64 {
    let s = text(s);
    with_ui(h, v, |ui, app| {
        let mut x = v;
        let r = ui.add(egui::Slider::new(&mut x, lo..=hi).text(&s));
        note(app, &s, &r);
        x
    })
}

#[no_mangle]
pub extern "C" fn patui_slider_float(h: i64, s: *const c_char, v: f64, lo: f64, hi: f64) -> f64 {
    let s = text(s);
    with_ui(h, v, |ui, app| {
        let mut x = v;
        let r = ui.add(egui::Slider::new(&mut x, lo..=hi).text(&s));
        note(app, &s, &r);
        x
    })
}

/// A number field dragged with the mouse or typed in.
#[no_mangle]
pub extern "C" fn patui_drag_float(h: i64, s: *const c_char, v: f64, speed: f64) -> f64 {
    let s = text(s);
    with_ui(h, v, |ui, app| {
        let mut x = v;
        let r = ui.horizontal(|ui| {
            ui.label(&s);
            ui.add(egui::DragValue::new(&mut x).speed(speed))
        });
        note(app, &s, &r.inner);
        x
    })
}

thread_local! {
    static TEXT_OUT: RefCell<CString> = RefCell::new(CString::default());
}

fn out_text(s: String) -> *const c_char {
    TEXT_OUT.with(|t| {
        *t.borrow_mut() = CString::new(s.replace('\0', " ")).unwrap_or_default();
        t.borrow().as_ptr()
    })
}

/// A one-line text field: its text after this frame.
#[no_mangle]
pub extern "C" fn patui_text_edit(h: i64, s: *const c_char, v: *const c_char, multiline: i64) -> *const c_char {
    let (s, v) = (text(s), text(v));
    let r = with_ui(h, v.clone(), |ui, app| {
        let mut x = v.clone();
        let r = ui.horizontal(|ui| {
            if !s.is_empty() {
                ui.label(&s);
            }
            if multiline != 0 {
                ui.text_edit_multiline(&mut x)
            } else {
                ui.text_edit_singleline(&mut x)
            }
        });
        note(app, &s, &r.inner);
        x
    });
    out_text(r)
}

/// A drop-down list of `options` (separated by newlines): the chosen
/// index after this frame.
#[no_mangle]
pub extern "C" fn patui_combo(h: i64, s: *const c_char, options: *const c_char, v: i64) -> i64 {
    let s = text(s);
    let opts: Vec<String> = text(options).split('\n').map(str::to_string).collect();
    with_ui(h, v, |ui, app| {
        let mut x = v.clamp(0, opts.len().max(1) as i64 - 1) as usize;
        let shown = opts.get(x).cloned().unwrap_or_default();
        let r = egui::ComboBox::from_label(&s).selected_text(shown).show_ui(ui, |ui| {
            for (i, o) in opts.iter().enumerate() {
                ui.selectable_value(&mut x, i, o);
            }
        });
        note(app, &s, &r.response);
        x as i64
    })
}

/// A progress bar of `frac` (0 to 1) with an optional text.
#[no_mangle]
pub extern "C" fn patui_progress(h: i64, frac: f64, s: *const c_char) {
    let s = text(s);
    with_ui(h, (), |ui, _| {
        let mut b = egui::ProgressBar::new(frac as f32);
        if !s.is_empty() {
            b = b.text(s);
        }
        ui.add(b);
    })
}

/// A table: `header` and each row's cells separated by tabs, rows by
/// newlines; striped, scrolling past `max_h` points.
#[no_mangle]
pub extern "C" fn patui_table(h: i64, id: *const c_char, header: *const c_char, rows: *const c_char, max_h: f64) {
    let id = text(id);
    let header: Vec<String> = text(header).split('\t').map(str::to_string).collect();
    let rows_text = text(rows);
    let rows: Vec<Vec<String>> = if rows_text.is_empty() { vec![] } else { rows_text.split('\n').map(|r| r.split('\t').map(str::to_string).collect()).collect() };
    with_ui(h, (), |ui, _| {
        egui::ScrollArea::vertical().id_salt(&id).max_height(max_h as f32).show(ui, |ui| {
            egui::Grid::new(&id).striped(true).show(ui, |ui| {
                for c in &header {
                    ui.strong(c);
                }
                ui.end_row();
                for r in &rows {
                    for c in r {
                        ui.label(c);
                    }
                    ui.end_row();
                }
            });
        });
    })
}

/// Begin a plot `id` of `height` points: its series follow, it is drawn
/// at `patui_plot_end`.
#[no_mangle]
pub extern "C" fn patui_plot_begin(h: i64, id: *const c_char, height: f64) {
    let id = text(id);
    with_app(h, (), |app| app.plot = Some(PlotRec { id, height: height as f32, lines: vec![], points: vec![] }))
}

/// A series of `n` points (x[i], y[i]): a line (`kind` 0) or points (1).
#[no_mangle]
pub extern "C" fn patui_plot_series(h: i64, name: *const c_char, xs: *const f64, ys: *const f64, n: i64, kind: i64) {
    let name = text(name);
    let pts: Vec<[f64; 2]> = if n <= 0 || xs.is_null() || ys.is_null() {
        vec![]
    } else {
        let (xs, ys) = unsafe { (std::slice::from_raw_parts(xs, n as usize), std::slice::from_raw_parts(ys, n as usize)) };
        xs.iter().zip(ys).map(|(x, y)| [*x, *y]).collect()
    };
    with_app(h, (), |app| {
        if let Some(p) = app.plot.as_mut() {
            if kind == 0 {
                p.lines.push((name, pts));
            } else {
                p.points.push((name, pts));
            }
        }
    })
}

#[no_mangle]
pub extern "C" fn patui_plot_end(h: i64) {
    let rec = with_app(h, None, |app| app.plot.take());
    let Some(rec) = rec else { return };
    with_ui(h, (), |ui, _| {
        egui_plot::Plot::new(&rec.id).height(rec.height).legend(egui_plot::Legend::default()).show(ui, |p| {
            for (name, pts) in rec.lines {
                p.line(egui_plot::Line::new(name, egui_plot::PlotPoints::from(pts)));
            }
            for (name, pts) in rec.points {
                p.points(egui_plot::Points::new(name, egui_plot::PlotPoints::from(pts)).radius(2.5));
            }
        });
    })
}

/// An image of `w` by `h` RGBA pixels (bytes): a texture, its index + 1.
#[no_mangle]
pub extern "C" fn patui_texture(h: i64, name: *const c_char, rgba: *const u8, w: i64, hh: i64) -> i64 {
    let name = text(name);
    if rgba.is_null() || w <= 0 || hh <= 0 {
        set_error("an empty image");
        return 0;
    }
    let bytes = unsafe { std::slice::from_raw_parts(rgba, (w * hh * 4) as usize) };
    let img = egui::ColorImage::from_rgba_unmultiplied([w as usize, hh as usize], bytes);
    with_app(h, 0, |app| {
        let t = app.ctx.load_texture(name, img, egui::TextureOptions::NEAREST);
        app.textures.push(t);
        app.textures.len() as i64
    })
}

/// Show a texture at `scale` times its size.
#[no_mangle]
pub extern "C" fn patui_image(h: i64, tex: i64, scale: f64) {
    with_ui(h, (), |ui, app| {
        if let Some(t) = app.textures.get((tex - 1).max(0) as usize).filter(|_| tex > 0) {
            let size = t.size_vec2() * scale as f32;
            ui.image((t.id(), size));
        }
    })
}

/// Whether the window is still open.
#[no_mangle]
pub extern "C" fn patui_is_open(h: i64) -> i64 {
    with_app(h, 0, |app| match app.handler.as_ref() {
        Some(hd) => (!hd.closed) as i64,
        None => 1,
    })
}

/// Ask for frames without waiting for input (an animation, a running
/// job's progress).
#[no_mangle]
pub extern "C" fn patui_request_repaint(h: i64) {
    with_app(h, (), |app| app.ctx.request_repaint())
}

/// Headless: queue a click at the center of the widget labelled `label`
/// in the last frame (a button, a checkbox): 1, or 0 when no widget has
/// that label. The click lands on the next frame.
#[no_mangle]
pub extern "C" fn patui_test_click(h: i64, label: *const c_char) -> i64 {
    let label = text(label);
    with_app(h, 0, |app| {
        let Some(r) = app.labels.get(&label).copied() else { return 0 };
        let Some((_, q)) = app.headless.as_mut() else { return 0 };
        let p = r.center();
        q.push(egui::Event::PointerMoved(p));
        q.push(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() });
        q.push(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: false, modifiers: Default::default() });
        1
    })
}

/// Headless: queue a click on the widget labelled `label` (focusing it)
/// on the next frame, and text typed into it on the frame after.
#[no_mangle]
pub extern "C" fn patui_test_type(h: i64, label: *const c_char, s: *const c_char) -> i64 {
    let s = text(s);
    if patui_test_click(h, label) == 0 {
        return 0;
    }
    with_app(h, 0, |app| {
        app.later.push(egui::Event::Text(s));
        1
    })
}

/// The number of frames run.
#[no_mangle]
pub extern "C" fn patui_frames(h: i64) -> i64 {
    with_app(h, 0, |app| app.frames as i64)
}
