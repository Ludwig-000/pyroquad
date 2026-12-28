//! Emscripten / Pyodide runtime glue.
//!
//! This module only exists on `wasm32-unknown-emscripten`. It is the Rust half
//! of [`shim.c`](shim.c) plus the single-threaded replacement for pyroquad's
//! engine thread.
//!
//! # Why the threading model has to change here
//!
//! Natively, [`activate_engine`](crate::py_abstractions::py_functions::activate_engine)
//! spawns an OS thread that owns the macroquad window and drains
//! [`COMMAND_QUEUE`](crate::engine::CoreLoop::COMMAND_QUEUE), while the Python
//! thread blocks on a [`PChannel`](crate::engine::PChannel) whenever it needs an
//! answer. Pyodide has no threads: CPython, the engine and the browser's event
//! loop all share one.
//!
//! The replacement has two halves:
//!
//! * **Frames are pulled, not pushed.** `pq_set_frame_driver(1)` stops
//!   miniquad's `requestAnimationFrame` pump, and Python's `next_frame()` calls
//!   [`frame_now`] to run exactly one miniquad frame on its own stack. So the
//!   engine can never advance while Python is halfway through a frame.
//! * **Blocking becomes stack switching.** [`frame_yield`] hands control back to
//!   the browser from the middle of synchronous Python via JSPI
//!   (`pyodide.ffi.run_sync`), so the page paints and delivers input, and then
//!   resumes exactly where it left off.
//!
//! # Why the screen is a render target
//!
//! A command that owes Python an answer cannot wait for the next frame - Python
//! is blocked on it right now, so the frame would never come. So every command
//! except `NextFrame` is executed by [`run_now`] at push time, in order, off the
//! Python stack.
//!
//! But macroquad brackets every frame with `begin_frame()` / `end_frame()`, and
//! `begin_frame()` clears the canvas and resets the draw list, so anything drawn
//! to the canvas between frames would be lost. Nothing is: during Python's turn
//! "the screen" is a pyroquad-owned render target (see [`OffscreenFrame`]):
//!
//! * [`CameraManager`](crate::engine::CameraManager) points the default camera,
//!   and every user camera without a render target of its own, at it.
//! * `next_frame()` flushes the pending draws into it *before* the frame
//!   ([`offscreen_flush`]), copies it to the canvas inside the frame
//!   ([`offscreen_present`]), and clears it again afterwards
//!   ([`offscreen_after_frame`]).
//!
//! The target is multisampled to match the canvas' `antialias: true`, which
//! needs WebGL2, so `activate_engine()` always asks for a WebGL2 context.

use std::cell::RefCell;
use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll, RawWaker, RawWakerVTable, Waker};

use macroquad::color::BLACK;
use macroquad::miniquad;
use macroquad::prelude as mq;
use pyo3::prelude::*;

use crate::engine::CoreLoop::{dispatch_async, dispatch_sync, COMMAND_QUEUE, Command, EngineState};
use crate::engine::SHADERS::shader_manager::Premade_Shader_Type;

// ---------------------------------------------------------------------------
// shim.c
// ---------------------------------------------------------------------------

unsafe extern "C" {
    /// Publishes miniquad's entry points to JS and builds `globalThis.__PQ`.
    fn pq_platform_init();
    /// `1` = stop the rAF pump; frames only happen when [`frame_now`] asks.
    fn pq_set_frame_driver(manual: i32);
    /// `0` = let the Python loop run flat out instead of at the display refresh.
    fn pq_set_vsync(on: i32);
    /// Runs one miniquad frame synchronously on the caller's stack.
    fn pq_frame_now();
    /// `1` when the page looks usable (has `#glcanvas`, has Emscripten's `GL`).
    fn pq_probe() -> i32;

    fn pq_is_touch_enabled() -> i32;

    fn pq_is_mobile() -> i32;

    fn pq_is_fullscreen() -> i32;

    fn pq_is_mouse_inside() -> i32;

    fn pq_screen_orientation() -> i32;

    fn pq_lock_screen_orientation(mode: i32);

    fn pq_unlock_screen_orientation();

    fn pq_safe_area_insets(out: *mut f32);

    fn pq_vibrate(duration_ms: u32);
    /// Stops all active WebAudio playbacks and suspends the AudioContext.
    fn pq_audio_stop_all();
}

pub fn platform_init() {
    unsafe { pq_platform_init() }
}

pub fn set_frame_driver_manual(manual: bool) {
    unsafe { pq_set_frame_driver(manual as i32) }
}

/// Paces [`frame_yield`]: `true` waits for an animation frame, `false` only for
/// the task queue.
///
/// This is where `Config.swap_interval == Some(0)` lands in the browser. The
/// native backends hand the swap interval to the driver; WebGL has no such knob,
/// so on the web the loop's own yield is the only place a frame cap exists.
pub fn set_vsync(on: bool) {
    unsafe { pq_set_vsync(on as i32) }
}

/// One miniquad frame: `begin_frame` -> poll [`engine_loop`] -> `end_frame`.
pub fn frame_now() {
    unsafe { pq_frame_now() }
}

/// Whether the page can host the engine at all.
pub fn page_is_ready() -> bool {
    unsafe { pq_probe() != 0 }
}

/// Whether the device supports touch input. A touchscreen laptop counts too, so
/// this says touch is available, not that it is the primary input.
pub fn is_touch_enabled() -> bool {
    unsafe { pq_is_touch_enabled() != 0 }
}

/// Whether we are on a mobile device.
pub fn is_mobile() -> bool {
    unsafe { pq_is_mobile() != 0 }
}

/// Whether the canvas is currently in browser fullscreen.
pub fn is_fullscreen() -> bool {
    unsafe { pq_is_fullscreen() != 0 }
}

/// Whether a mouse pointer is currently inside the canvas.
pub fn is_mouse_inside_canvas() -> bool {
    unsafe { pq_is_mouse_inside() != 0 }
}

/// Current browser screen orientation: `0` = Portrait, `1` = Landscape.
pub fn screen_orientation() -> i32 {
    unsafe { pq_screen_orientation() }
}

/// Requests locking browser screen orientation (`0` = Portrait, `1` = Landscape).
pub fn lock_screen_orientation(mode: i32) {
    unsafe { pq_lock_screen_orientation(mode) }
}

/// Unlocks browser screen orientation.
pub fn unlock_screen_orientation() {
    unsafe { pq_unlock_screen_orientation() }
}

/// CSS safe-area insets `[top, right, bottom, left]` in logical pixels.
pub fn safe_area_insets() -> [f32; 4] {
    let mut out = [0.0f32; 4];
    unsafe { pq_safe_area_insets(out.as_mut_ptr()) };
    out
}

/// Triggers Web Vibration API feedback (`duration_ms = 0` cancels).
pub fn vibrate(duration_ms: u32) {
    unsafe { pq_vibrate(duration_ms) }
}

/// Stops all active WebAudio playbacks and suspends the browser AudioContext.
pub fn stop_all_audio() {
    unsafe { pq_audio_stop_all() }
}

// ---------------------------------------------------------------------------
// Yielding to the browser from synchronous Python (JSPI)
// ---------------------------------------------------------------------------

const YIELD_HELPERS: &std::ffi::CStr = cr#"
import asyncio
import atexit
import weakref
import js
from pyodide.ffi import run_sync

_PQ = getattr(js, "__PQ")

def frame_yield():
    run_sync(_PQ.frame_yield())

def task_yield():
    run_sync(_PQ.task_yield())

_atexit_registered = False
_engine_task_ref = None

def _stop_audio(_fut=None):
    _PQ.audio_stop_all()

def register_execution_cleanup():
    global _atexit_registered, _engine_task_ref
    if not _atexit_registered:
        _atexit_registered = True
        atexit.register(_stop_audio)

    existing = _engine_task_ref() if _engine_task_ref is not None else None
    if existing is not None and not existing.done():
        return

    try:
        task = asyncio.current_task()
    except RuntimeError:
        task = None

    if task is not None:
        _engine_task_ref = weakref.ref(task)
        task.add_done_callback(_stop_audio)
"#;

thread_local! {
    static YIELD_MODULE: RefCell<Option<Py<PyAny>>> = const { RefCell::new(None) };
}

fn yield_helper(py: Python<'_>, name: &str) -> PyResult<Py<PyAny>> {
    YIELD_MODULE.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_none() {
            let module = PyModule::from_code(
                py,
                YIELD_HELPERS,
                c"_pyroquad_yield.py",
                c"_pyroquad_yield",
            )?;
            *slot = Some(module.into_any().unbind());
        }
        slot.as_ref().unwrap().getattr(py, name)
    })
}

/// Hands the browser one animation frame, then resumes.
///
/// Needs JSPI (`WebAssembly.Suspending`), which is what `pyodide.ffi.run_sync`
/// is built on. Without it the browser can never paint while Python is running
/// and there is no way to fix that from inside the module, so the error is
/// reported as-is rather than papered over.
pub fn frame_yield(py: Python<'_>) -> PyResult<()> {
    yield_helper(py, "frame_yield")?.call0(py)?;
    Ok(())
}

/// Hands the browser the rest of the current task, then resumes.
pub fn task_yield(py: Python<'_>) -> PyResult<()> {
    yield_helper(py, "task_yield")?.call0(py)?;
    Ok(())
}

/// Ensures browser WebAudio is stopped when the current Python execution ends
/// (normal completion, `sys.exit()`, unhandled exception, or interpreter exit).
pub fn register_execution_cleanup(py: Python<'_>) -> PyResult<()> {
    yield_helper(py, "register_execution_cleanup")?.call0(py)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// A minimal executor
// ---------------------------------------------------------------------------

fn noop_waker() -> Waker {
    unsafe fn clone(data: *const ()) -> RawWaker {
        RawWaker::new(data, &VTABLE)
    }
    unsafe fn noop(_: *const ()) {}
    static VTABLE: RawWakerVTable = RawWakerVTable::new(clone, noop, noop, noop);
    unsafe { Waker::from_raw(RawWaker::new(std::ptr::null(), &VTABLE)) }
}

/// Polls `future` once. `None` means it is not finished yet.
fn poll_once<F: Future + ?Sized>(future: &mut Pin<Box<F>>) -> Option<F::Output> {
    let waker = noop_waker();
    let mut cx = Context::from_waker(&waker);
    match future.as_mut().poll(&mut cx) {
        Poll::Ready(value) => Some(value),
        Poll::Pending => None,
    }
}

/// Drives `future` to completion, giving the browser a turn between polls.
///
/// The only commands that need this are the asset loads (`load_file`,
/// `load_sound`, `load_ttf_font`, `load_image`), which are waiting on a `fetch`
/// that can only make progress once we return to the event loop. Everything
/// else finishes on the first poll.
fn block_on<F: Future + ?Sized>(mut future: Pin<Box<F>>) -> F::Output {
    loop {
        if let Some(value) = poll_once(&mut future) {
            return value;
        }
        let _ = Python::attach(task_yield);
    }
}

// ---------------------------------------------------------------------------
// Engine state
// ---------------------------------------------------------------------------

thread_local! {
    /// Natively this lives on [`crate::engine::CoreLoop::proccess_commands_loop`]'s
    /// stack. Here two different call paths dispatch commands - [`engine_loop`]
    /// inside a frame, and [`run_now`] off the Python stack - so it has to be
    /// shared.
    ///
    /// The borrow is held for one command at a time. An asset load does hold it
    /// across browser turns (see [`block_on`]), which is safe because Python is
    /// blocked inside that very call and only DOM/fetch callbacks - which never
    /// touch this - can run meanwhile. If that ever stops being true the
    /// `borrow_mut` below panics, which is the intended failure mode.
    static ENGINE_STATE: RefCell<EngineState> = RefCell::new(EngineState::new());
}

fn with_state<R>(f: impl FnOnce(&mut EngineState) -> R) -> R {
    ENGINE_STATE.with(|cell| f(&mut cell.borrow_mut()))
}

// ---------------------------------------------------------------------------
// The two dispatch paths
// ---------------------------------------------------------------------------

/// The engine's main future. Replaces the native
/// [`proccess_commands_loop`](crate::engine::CoreLoop::proccess_commands_loop)
/// body when running in the browser.
///
/// It is polled by macroquad once per [`frame_now`], between `begin_frame()` and
/// `end_frame()`. Each poll executes the queued `Command::NextFrame` (plus
/// anything sent before `activate_engine()`) and suspends on it again, which is
/// what makes macroquad flush and present.
pub async fn engine_loop() {
    struct AudioCleanupGuard;
    impl Drop for AudioCleanupGuard {
        fn drop(&mut self) {
            stop_all_audio();
        }
    }
    let _audio_guard = AudioCleanupGuard;

    loop {
        let mut drew_in_loop = false;
        while let Some(command) = COMMAND_QUEUE.pop() {
            match command {
                Command::NextFrame { physics_step, sender } => {
                    // End-of-frame bookkeeping happens *before* the yield,
                    // because the yield is what ends the macroquad frame and
                    // returns control to Python - which must find its reply
                    // already waiting. (Natively the order is reversed, since
                    // there the engine thread keeps running afterwards.)
                    with_state(|state| state.shader_manager.new_frame_shader_update());
                    crate::engine::FrameInfo::update_frame_info();

                    if let Some(step) = physics_step {
                        
                        with_state(|state| state.force_engine.apply_forces(&mut state.object_storage.physics_world, step));
                        with_state(|state| state.fluid_engine.step_simulations(&mut state.object_storage.physics_world, step));
                        with_state(|state| state.object_storage.step_physics(step));
                    }

                    let _ = sender.send(());

                    offscreen_present(drew_in_loop);
                    drew_in_loop = false;

                    // No `clear_background` after the yield, unlike natively:
                    // `offscreen_after_frame` clears the screen instead.
                    mq::next_frame().await;
                    // Only now is the frame rendered, so only now may the
                    // materials used in it be dropped.
                    with_state(|state| state.shader_manager.garbage_collect());
                }

                other => {
                    // Only commands sent before activate_engine() end up here.
                    // Inside a frame there is no way to hand the browser a turn,
                    // so an asset load that has to wait for its fetch fails.
                    with_state(|state| {
                        assert!(
                            dispatch_sync(other, state).is_none(),
                            "pyroquad: an asset load was requested before activate_engine()",
                        );
                    });
                    drew_in_loop = true;
                }
            }
        }

        // Nothing queued. Never spin here - this is the browser's only thread.
        mq::next_frame().await;
    }
}

/// Executes a command immediately, off the Python stack rather than inside a
/// frame. See the module docs for why.
///
/// Synchronous commands (all draw calls, queries, and object updates) execute
/// straight on the stack via [`dispatch_sync`] with zero heap allocation; only
/// the async asset-load commands allocate a boxed future.
pub fn run_now(command: Command) {
    with_state(|state| {
        if let Some(async_cmd) = dispatch_sync(command, state) {
            block_on(Box::pin(dispatch_async(async_cmd, state)));
        }
    });
}

/// Runs a 2D draw closure directly against the engine state on Emscripten,
/// setting the default shader once without cloning shapes or constructing
/// `Command` enums.
#[inline]
pub fn draw_2d_direct<R>(f: impl FnOnce() -> R) -> R {
    with_state(|state| {
        state
            .shader_manager
            .set_desired_builtin_shader(Premade_Shader_Type::None, &None);
        f()
    })
}

// ---------------------------------------------------------------------------
// The offscreen frame
// ---------------------------------------------------------------------------

/// The render target that stands in for the canvas while Python is running.
///
/// Built from raw miniquad objects rather than `mq::render_target_ex`, for two
/// reasons. macroquad gives *every* render target a resolve attachment, and
/// miniquad resolves in `end_render_pass` - which `QuadGl::draw` calls once per
/// draw call, so that would be a full-size blit per draw call. And presenting
/// via a direct `glBlitFramebuffer` into the default canvas framebuffer (0)
/// avoids both an intermediate resolve texture and a fullscreen blit shader,
/// while touching no camera, material, viewport or depth state.
struct OffscreenFrame {
    width: u32,
    height: u32,
    sample_count: i32,
    targets: Targets,
    /// The pass that was active when [`offscreen_present`] took it away so that
    /// `end_frame()`'s UI pass lands on the canvas.
    saved_pass: Option<miniquad::RenderPass>,
}

/// Optional single-sampled resolve target allocated lazily only when
/// `get_screen_data()` is called on a multisampled `OffscreenFrame`.
struct ResolveTarget {
    texture: miniquad::TextureId,
    pass: miniquad::RenderPass,
    draw_fb: u32,
}

/// The size-dependent half of [`OffscreenFrame`], rebuilt when the canvas resizes.
struct Targets {
    /// What draws are redirected into. Single-sampled when `sample_count == 1`,
    /// multisampled when `sample_count > 1`.
    pass: miniquad::RenderPass,
    /// Color attachment of `pass` (a real `GL_TEXTURE_2D` when `sample_count == 1`,
    /// or a multisampled renderbuffer when `sample_count > 1`).
    color: miniquad::TextureId,
    /// The GL framebuffer of `pass`. Presented directly to default framebuffer `0`.
    read_fb: u32,
    /// A raw GL depth-stencil renderbuffer attached to `pass`, because miniquad
    /// 0.4.8 can do neither of the two things needed here: its `Depth` format is
    /// 16 bit (the canvas has 24 bit + stencil, and pyroquad's default
    /// `z_near`/`z_far` of 0.01/10000 z-fights badly at 16), and
    /// `new_render_pass_mrt` unwraps a multisampled depth attachment as a
    /// texture and panics.
    depth_stencil: u32,
    /// Lazily allocated only if `offscreen_screen_data()` is called with MSAA on.
    resolve: Option<ResolveTarget>,
}

const GL_DEPTH24_STENCIL8: u32 = 0x88F0;
const GL_DEPTH_STENCIL_ATTACHMENT: u32 = 0x821A;
const GL_MAX_SAMPLES: u32 = 0x8D57;

fn choose_sample_count(requested: i32) -> i32 {
    if requested <= 1 {
        return 1;
    }
    let mut max_samples: i32 = 0;
    unsafe { macroquad::miniquad::gl::glGetIntegerv(GL_MAX_SAMPLES, &mut max_samples) };
    if max_samples <= 1 {
        return 1;
    }
    // Cap at 4x (matching the browser canvas' own `antialias: true` ceiling)
    // so requesting high counts like `sample_count=10` doesn't blow up 4K HiDPI
    // VRAM/fillrate with 8x/16x MSAA.
    let capped = requested.min(max_samples).min(4) as u32;
    (1u32 << (31 - capped.leading_zeros())) as i32
}

impl OffscreenFrame {
    fn new(ctx: &mut dyn miniquad::RenderingBackend, requested_samples: i32) -> Self {
        let sample_count = choose_sample_count(requested_samples);
        let (width, height) = physical_screen_size();
        let targets = Targets::new(ctx, width, height, sample_count);

        Self {
            width,
            height,
            sample_count,
            targets,
            saved_pass: None,
        }
    }

    /// Follows the canvas. Returns the old pass if it was replaced.
    fn fit_to_screen(&mut self, ctx: &mut dyn miniquad::RenderingBackend) -> Option<miniquad::RenderPass> {
        let (width, height) = physical_screen_size();
        if (width, height) == (self.width, self.height) {
            return None;
        }
        let old = self.targets.pass;
        self.targets.delete(ctx);
        self.targets = Targets::new(ctx, width, height, self.sample_count);
        self.width = width;
        self.height = height;
        Some(old)
    }

    /// Blits `targets.read_fb` straight into `draw_fb` (where `0` is the
    /// single-sampled `RGBA8` canvas backbuffer).
    fn blit_to(&self, draw_fb: u32) {
        use macroquad::miniquad::gl::*;

        let (w, h) = (self.width as i32, self.height as i32);
        unsafe {
            glDisable(GL_SCISSOR_TEST);
            glBindFramebuffer(GL_READ_FRAMEBUFFER, self.targets.read_fb);
            glBindFramebuffer(GL_DRAW_FRAMEBUFFER, draw_fb);
            glBlitFramebuffer(0, 0, w, h, 0, 0, w, h, GL_COLOR_BUFFER_BIT, GL_NEAREST);
            // miniquad leaves the default framebuffer bound between passes
            // and binds explicitly in begin_pass, so this is all it expects.
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
        }
    }

    /// Returns a single-sampled `TextureId` containing the current offscreen
    /// image (resolving lazily only when MSAA is enabled).
    fn readable_texture(&mut self, ctx: &mut dyn miniquad::RenderingBackend) -> miniquad::TextureId {
        if self.sample_count <= 1 {
            return self.targets.color;
        }
        let draw_fb = self.targets.ensure_resolve(ctx, self.width, self.height);
        self.blit_to(draw_fb);
        self.targets.resolve.as_ref().unwrap().texture
    }

    fn clear(&self, ctx: &mut dyn miniquad::RenderingBackend) {
        let c = BLACK;
        ctx.begin_pass(Some(self.targets.pass), miniquad::PassAction::clear_color(c.r, c.g, c.b, c.a));
        ctx.end_render_pass();
    }
}

impl Targets {
    fn new(ctx: &mut dyn miniquad::RenderingBackend, width: u32, height: u32, sample_count: i32) -> Self {
        use macroquad::miniquad::gl::*;
        use miniquad::*;

        let color_params = TextureParams {
            width,
            height,
            min_filter: FilterMode::Nearest,
            mag_filter: FilterMode::Nearest,
            sample_count,
            ..Default::default()
        };
        let color = ctx.new_render_texture(color_params);
        let pass = ctx.new_render_pass(color, None);
        let read_fb = framebuffer_of(ctx, pass);

        let mut depth_stencil: u32 = 0;
        unsafe {
            glGenRenderbuffers(1, &mut depth_stencil);
            glBindRenderbuffer(GL_RENDERBUFFER, depth_stencil);
            if sample_count > 1 {
                glRenderbufferStorageMultisample(
                    GL_RENDERBUFFER, sample_count, GL_DEPTH24_STENCIL8, width as i32, height as i32,
                );
            } else {
                glRenderbufferStorage(
                    GL_RENDERBUFFER, GL_DEPTH24_STENCIL8, width as i32, height as i32,
                );
            }
            glBindFramebuffer(GL_FRAMEBUFFER, read_fb);
            glFramebufferRenderbuffer(GL_FRAMEBUFFER, GL_DEPTH_STENCIL_ATTACHMENT, GL_RENDERBUFFER, depth_stencil);
            glBindFramebuffer(GL_FRAMEBUFFER, 0);
        }

        Self { pass, color, read_fb, depth_stencil, resolve: None }
    }

    fn ensure_resolve(&mut self, ctx: &mut dyn miniquad::RenderingBackend, width: u32, height: u32) -> u32 {
        if let Some(ref r) = self.resolve {
            return r.draw_fb;
        }
        let texture = ctx.new_render_texture(miniquad::TextureParams {
            width,
            height,
            min_filter: miniquad::FilterMode::Nearest,
            mag_filter: miniquad::FilterMode::Nearest,
            ..Default::default()
        });
        let pass = ctx.new_render_pass(texture, None);
        let draw_fb = framebuffer_of(ctx, pass);
        self.resolve = Some(ResolveTarget { texture, pass, draw_fb });
        draw_fb
    }

    fn delete(&mut self, ctx: &mut dyn miniquad::RenderingBackend) {
        // Deleting a pass deletes the attachments miniquad knows about.
        ctx.delete_render_pass(self.pass);
        if let Some(r) = self.resolve.take() {
            ctx.delete_render_pass(r.pass);
        }
        unsafe { macroquad::miniquad::gl::glDeleteRenderbuffers(1, &self.depth_stencil) };
    }
}

/// miniquad does not expose a pass' GL framebuffer, but binds it in
/// `begin_pass`.
fn framebuffer_of(ctx: &mut dyn miniquad::RenderingBackend, pass: miniquad::RenderPass) -> u32 {
    use macroquad::miniquad::gl::*;

    let mut fb: i32 = 0;
    ctx.begin_pass(Some(pass), miniquad::PassAction::Nothing);
    unsafe { glGetIntegerv(GL_FRAMEBUFFER_BINDING, &mut fb) };
    ctx.end_render_pass();
    fb as u32
}

/// The canvas' backing store in physical pixels - i.e. `high_dpi` already
/// applied, see `pq_js_setup_canvas_size` in `shim.c`.
fn physical_screen_size() -> (u32, u32) {
    let (w, h) = miniquad::window::screen_size();
    ((w as u32).max(1), (h as u32).max(1))
}

thread_local! {
    static OFFSCREEN: RefCell<Option<OffscreenFrame>> = RefCell::new(None);
}

/// `None` only until [`offscreen_begin`] has run.
fn with_offscreen<R>(f: impl FnOnce(&mut OffscreenFrame) -> R) -> Option<R> {
    OFFSCREEN.with(|cell| cell.borrow_mut().as_mut().map(f))
}

/// Called once by `activate_engine()`, after the first frame.
pub fn offscreen_begin(sample_count: i32) {
    let frame = {
        let ctx = unsafe { mq::get_internal_gl() }.quad_context;
        let frame = OffscreenFrame::new(ctx, sample_count);
        frame.clear(ctx);
        frame
    };
    // Nothing has set a camera yet, so the active pass is the canvas.
    unsafe { mq::get_internal_gl() }.quad_gl.render_pass(Some(frame.targets.pass));
    OFFSCREEN.with(|cell| *cell.borrow_mut() = Some(frame));
}

/// Where the screen is while Python is running. `CameraManager` calls this
/// after every camera change that targets the screen.
pub fn redirect_screen_pass() {
    if let Some(pass) = with_offscreen(|frame| frame.targets.pass) {
        unsafe { mq::get_internal_gl() }.quad_gl.render_pass(Some(pass));
    }
}

/// Before the frame: puts everything drawn this turn into the offscreen target.
/// `begin_frame()` would otherwise drop it, since `QuadGl::reset` forgets
/// unflushed draw calls.
pub fn offscreen_flush() {
    // push + pop is the public way to `perform_render_passes()` with the current
    // camera and no state change.
    crate::engine::CameraManager::push_camera_state();
    crate::engine::CameraManager::pop_camera_state();
}

/// Inside the frame, from `NextFrame`: copies the offscreen target straight onto
/// the canvas with a single `glBlitFramebuffer`.
fn offscreen_present(needs_flush: bool) {
    if needs_flush {
        offscreen_flush();
    }

    let gl = unsafe { mq::get_internal_gl() };
    let saved = gl.quad_gl.get_active_render_pass();
    // `end_frame()` draws macroquad's UI with the active pass; it belongs on the
    // canvas, as it would be natively with the default camera.
    gl.quad_gl.render_pass(None);

    with_offscreen(|frame| {
        frame.saved_pass = saved;
        frame.blit_to(0);
    });
}

/// After the frame, before Python's next turn: puts the camera back on the
/// offscreen target (resized to the canvas if that changed) and clears it.
pub fn offscreen_after_frame() {
    let gl = unsafe { mq::get_internal_gl() };
    let ctx = gl.quad_context;

    let Some((saved, old_pass, pass)) = with_offscreen(|frame| {
        let old_pass = frame.fit_to_screen(&mut *ctx);
        (frame.saved_pass.take(), old_pass, frame.targets.pass)
    }) else {
        return;
    };

    // A camera state pushed before a resize still names the old pass; that one
    // cannot be fixed from here.
    let restored = match saved {
        Some(p) if Some(p) == old_pass => Some(pass),
        other => other,
    };
    gl.quad_gl.render_pass(restored);

    // Natively `begin_frame()` clears the canvas and the engine then clears the
    // active pass. Here the offscreen target plays the canvas.
    if restored != Some(pass) {
        with_offscreen(|frame| frame.clear(&mut *ctx));
    }
    mq::clear_background(BLACK);
}

/// Called right after `frame_yield()` so that a canvas resize or phone rotation
/// delivered while yielded takes effect before Python draws the next frame.
pub fn offscreen_sync_size() {
    let gl = unsafe { mq::get_internal_gl() };
    let ctx = gl.quad_context;
    let active = gl.quad_gl.get_active_render_pass();

    let Some((old_pass, new_pass)) = with_offscreen(|frame| {
        let old = frame.fit_to_screen(&mut *ctx)?;
        frame.clear(&mut *ctx);
        Some((old, frame.targets.pass))
    })
    .flatten() else {
        return;
    };

    if active == Some(old_pass) {
        gl.quad_gl.render_pass(Some(new_pass));
    }
}

/// `get_screen_data()` for the offscreen path: the canvas itself only holds a
/// finished frame inside `frame_now()`, so read the target instead. Rows come
/// out bottom-up, exactly like `mq::get_screen_data()`.
pub fn offscreen_screen_data() -> Option<mq::Image> {
    offscreen_flush();
    with_offscreen(|frame| {
        let ctx = unsafe { mq::get_internal_gl() }.quad_context;
        let tex = frame.readable_texture(ctx);
        let mut bytes = vec![0u8; frame.width as usize * frame.height as usize * 4];
        ctx.texture_read_pixels(tex, &mut bytes);
        mq::Image { bytes, width: frame.width as u16, height: frame.height as u16 }
    })
}

// ---------------------------------------------------------------------------
// HTTP
// ---------------------------------------------------------------------------

/// Starts a download and returns immediately; `on_done` runs later, from the
/// browser's event loop.
///
/// This is miniquad's own wasm file loader, which `src/web/shim.c` implements
/// with `fetch`. Going through it rather than `ehttp`/`reqwest` means downloads
/// are genuinely concurrent - a hundred of them can be in flight at once, which
/// is what the example game's asset loader expects - and that completion
/// arrives as a plain callback on this thread, with nothing to synchronise.
pub fn fetch<F: Fn(Result<Vec<u8>, String>) + 'static>(url: &str, on_done: F) {
    let url_for_error = url.to_string();
    macroquad::miniquad::fs::load_file(url, move |response| {
        on_done(response.map_err(|e| format!("failed to download {url_for_error}: {e}")));
    });
}

/// [`fetch`], but waits for the answer - by suspending this Python stack through
/// JSPI, not by blocking the thread, so the `fetch` can actually progress.
pub fn fetch_blocking(url: &str) -> Result<Vec<u8>, String> {
    use std::rc::Rc;

    let slot: Rc<RefCell<Option<Result<Vec<u8>, String>>>> = Rc::new(RefCell::new(None));
    let sink = Rc::clone(&slot);
    fetch(url, move |result| {
        *sink.borrow_mut() = Some(result);
    });

    loop {
        if let Some(result) = slot.borrow_mut().take() {
            return result;
        }
        Python::attach(task_yield)
            .map_err(|e| format!("could not yield to the browser while downloading: {e}"))?;
    }
}
