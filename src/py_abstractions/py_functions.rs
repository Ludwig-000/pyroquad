// python abstractions for both macroquad functions and custom functions.
// All functions are either 
// 1) executed directly, if no engine context is needed
// 2) will be pushed into COMMAND_QUEUE to be executed by macroquad
//
// also, any conversion between my abstracted pyclasses and the structs used in macroquad is being done here.
// ( example:  Color -> mq::Color )

use crate::engine::FrameInfo;
use crate::py_abstractions::Loading::Loading::PC_ASSET_FOLDER;
use crate::py_abstractions::Text::Font;
use crate::py_abstractions::Text::TextDimensions;
use crate::py_abstractions::Textures_and_Images::*;
use crate::py_abstractions::structs::GLAM::Quat::Quat;
use crate::py_abstractions::structs::TwoDObjects::collision::Shape;
use crate::py_assert;
use macroquad::prelude as mq;

use pyo3::prelude::*;

use pyo3::pyclass;
use pyo3::types::PyRange;
use pyo3::types::PyRangeMethods;
use crate::engine::PChannel;

use std::collections::HashSet;

use crate::engine::CoreLoop::COMMAND_QUEUE;
use crate::engine::CoreLoop::Command;
use crate::py_abstractions::structs::GLAM::Vec3::Vec3;
use crate::py_abstractions::structs::GLAM::Vec2::Vec2;
use crate::py_abstractions::Color::*;
use crate::py_abstractions::KeyCode::*;
use crate::py_abstractions::Config::Config;
use std::process;
use std::sync::atomic::{AtomicBool, Ordering};
use std::panic::{self, AssertUnwindSafe};



pub static ENGINE_CURRENTLY_ACTIVE: AtomicBool = AtomicBool::new(false);


/// [!] This should generally be the first function call.
///
/// Turns on the pyroquad engine, creates an open-gl window and allows for engine-calls to be processed.
///
/// Note that calling functions of the engine before this call is undefined behavious.
/// Some things, like Vector-maths will run fine, some functions like 'get_keys_pressed' will return a default value, 
/// but other functions may result in a deadlock.
/// 
/// The engine is built, assuming none of it's library calls are ever executed without the engine being active.
#[pyfunction]
#[pyo3(signature = (conf = None))] // overloads activate_engine with config
pub fn activate_engine(py: Python<'_>, conf: Option<Config>) -> PyResult<()>{


    let conf = conf.unwrap_or_default();
    let macroConf =  Config::to_window_config(conf.clone());

    // In the browser there is no second thread to give the engine, and blocking
    // the one we have would stop the page dead. The window is created on this
    // very stack instead - miniquad's `run()` returns as soon as the canvas and
    // the event listeners are up - and from then on frames are pulled by
    // `next_frame()` rather than pushed by requestAnimationFrame.
    // See `src/web/mod.rs` and docs/WASM.md.
    #[cfg(target_os = "emscripten")]
    {
        if !crate::web::page_is_ready() {
            return Err(pyo3::exceptions::PyRuntimeError::new_err(
                "pyroquad: the page has no <canvas id=\"glcanvas\"> (or WebGL is unavailable). \
                 Add the canvas before calling activate_engine().",
            ));
        }

        let _guard = crate::PDropGuard!("'activate_engine' cannot be called multiple times in once process.");

        crate::web::platform_init();
        let _ = crate::web::register_execution_cleanup(py);
        crate::web::set_frame_driver_manual(true);

        crate::web::set_vsync(conf.swap_interval != Some(0));

        // The offscreen frame is multisampled, which needs WebGL2. See `crate::web`.
        let mut macroConf = macroConf;
        macroConf.miniquad_conf.platform.webgl_version = macroquad::miniquad::conf::WebGLVersion::WebGL2;

        ENGINE_CURRENTLY_ACTIVE.store(true, Ordering::SeqCst);

        macroquad::Window::from_config(macroConf, async move {
            let _guard = _guard;

            crate::engine::EngineSetup::setup_engine();
            crate::engine::FrameInfo::update_frame_info();

            crate::engine::CoreLoop::proccess_commands_loop().await;
        });

        if conf.fullscreen {
            macroquad::miniquad::window::set_fullscreen(true);
        }

        // initializes stuff
        crate::web::frame_now();
        crate::web::offscreen_begin(conf.sample_count);

        return Ok(());
    }

    #[allow(unreachable_code)]
    {

    #[allow(clippy::disallowed_methods)]
    let (tx, rx) = std::sync::mpsc::sync_channel(1);

    ENGINE_CURRENTLY_ACTIVE.store(true, Ordering::SeqCst);
    FrameInfo::IS_FULLSCREEN.store(conf.fullscreen, Ordering::Relaxed);

    let _guard = crate::PDropGuard!("'activate_engine' cannot be called multiple times in once process.\nIf your intention is to have multiple windows, I'd suggest using python's 'multiprocessing' library.");

    let engine = move || {

        let panic_catcher = panic::catch_unwind(AssertUnwindSafe(|| {

            macroquad::Window::from_config(macroConf, async move  {
            
                let _guard = _guard;

                crate::engine::EngineSetup::setup_engine();
                crate::engine::FrameInfo::update_frame_info();
                // we make sure frame info is updated, so that statics are initialized.
                let _ = tx.send(());
                
                crate::engine::CoreLoop::proccess_commands_loop().await;

            });
    
            ENGINE_CURRENTLY_ACTIVE.store(false, Ordering::SeqCst);
    
            if conf.stop_python_when_closing_window{
                println!("Pyroquad window closed. Exiting process.");
                process::exit(0);
            }
            
        }));


    };

    #[cfg(not(target_os = "macos"))]
    std::thread::spawn(engine);

    #[cfg(target_os = "macos")]
    if let Err(e) = crate::engine::EngineFiber::start(engine) {
        ENGINE_CURRENTLY_ACTIVE.store(false, Ordering::SeqCst);
        return Err(e);
    }

    
    rx.recv().map_err(|_| {
        ENGINE_CURRENTLY_ACTIVE.store(false, Ordering::SeqCst);
        pyo3::exceptions::PyRuntimeError::new_err("Engine failed to initialize")
    })

    }
}





#[pyfunction]
pub fn draw_all_objects() {
    COMMAND_QUEUE.push( Command::DrawAll3DObjects() );
}



/// draws a rectangle with a given color.
/// viewing the rectangle required a 2D Camera ( default )
///
#[pyfunction]
#[pyo3(signature = (x = 50.0, y = 50.0, w = 100.0, h = 100.0, color = Color::WHITE()))]
pub fn draw_rectangle(x: f32, y: f32, w: f32, h: f32, color: Color) {
    COMMAND_QUEUE.push(Command::DrawRect { x, y, w, h,color: color.into()});
}

#[pyfunction]
#[pyo3(signature = (x = 50.0, y = 50.0, w = 100.0, h = 100.0, thickness = 1.0, color = Color::WHITE()))]
pub fn draw_rectangle_lines(x: f32, y: f32, w: f32, h: f32,thickness: f32,  color: Color) {
    COMMAND_QUEUE.push(Command::DrawRectLines { x, y, w, h,thickness,color: color.into()});
}


#[pyfunction]
#[pyo3(signature = (v1 = Vec2::new(100.0, 50.0), v2 = Vec2::new(50.0, 150.0), v3 = Vec2::new(150.0, 150.0), color = Color::WHITE()))]
pub fn draw_triangle(v1: Vec2, v2: Vec2, v3: Vec2, color: Color) {
    COMMAND_QUEUE.push(Command::DrawTriangle { v1: v1.into(), v2: v2.into(), v3: v3.into(), color: color.into() });
}

#[pyfunction]
#[pyo3(signature = (v1 = Vec2::new(100.0, 50.0), v2 = Vec2::new(50.0, 150.0), v3 = Vec2::new(150.0, 150.0), thickness = 1.0, color = Color::WHITE()))]
pub fn draw_triangle_lines(v1: Vec2, v2: Vec2, v3: Vec2, thickness: f32, color: Color) {
    COMMAND_QUEUE.push(Command::DrawTriangleLines { v1: v1.into(), v2: v2.into(), v3: v3.into(), thickness, color: color.into() });
}

#[pyfunction]
#[pyo3(signature = (offset, e1, e2, e3, texture = None, color = Color::WHITE()))]
pub fn draw_affine_parallelepiped(offset: Vec3, e1: Vec3,e2: Vec3,e3: Vec3,texture: Option<Texture2D>,color: Color) {
    
    COMMAND_QUEUE.push(Command::DrawAfflineParallelpiped { offset: offset.into(), e1: e1.into(), e2: e2.into(), e3: e3.into(), texture: texture.map(Into::into), color: color.into() });
}

#[pyfunction]
#[pyo3(signature = (offset, e1, e2, texture = None, color = Color::WHITE()))]
pub fn draw_affine_parallelogram(offset: Vec3, e1: Vec3,e2: Vec3,texture: Option<Texture2D>,color: Color) {
    
    COMMAND_QUEUE.push(Command::DrawAfflineParallogram { offset: offset.into(), e1: e1.into(), 
        e2: e2.into(), texture: texture.map(Into::into), color: color.into() });
}

#[pyfunction]
pub fn step_physics(distance: f32) {
    
    COMMAND_QUEUE.push(Command::ManuallyStepPhysics(distance));
}

#[pyfunction]
#[pyo3(signature = (x = 100.0, y = 100.0, sides = 20, radius = 50.0, rotation = 0.0, thickness = 1.0, arc = 360.0, color = Color::WHITE()))]
pub fn draw_arc( x: f32,
    y: f32,
    sides: u8,
    radius: f32,
    rotation: f32,
    thickness: f32,
    arc: f32,
    color: Color) {
    
    COMMAND_QUEUE.push(Command::DrawArc { x, y, sides, radius, rotation, thickness, arc, color: color.into() });
}



#[pyfunction]
#[pyo3(signature=  (position = Vec3::ZERO(), size= Vec3::ONE(), rotation= Vec3::ZERO(), color= Color::WHITE()))]
pub fn draw_cube_wires( position: Vec3, size: Vec3, rotation: Vec3, color: Color) {
    
    COMMAND_QUEUE.push(Command::DrawCubeWires {position: position.into(),size: size.into(), rotation: rotation.into(), color: color.into()});
}

#[pyfunction]
#[pyo3(signature = (position = Vec3::new(0.0, -0.5, 0.0), radius_top = 0.5, radius_bottom = 0.5, height = 1.0, texture = None, color = Color::WHITE()))]
pub fn draw_cylinder( position: Vec3,
    radius_top: f32,
    radius_bottom: f32,
    height: f32,
    texture: Option<Texture2D>,
    color: Color ) {
    
    COMMAND_QUEUE.push(Command::DrawCylinder {position: position.into(), radius_top, radius_bottom, 
        height, texture: texture.map(Into::into),color: color.into()});
}


#[pyfunction]
#[pyo3(signature = (position = Vec3::new(0.0, -0.5, 0.0), radius_top = 0.5, radius_bottom = 0.5, height = 1.0, texture = None, color = Color::WHITE()))]
pub fn draw_cylinder_wires( position: Vec3,
    radius_top: f32,
    radius_bottom: f32,
    height: f32,
    texture: Option<Texture2D>,
    color: Color) {
    
    COMMAND_QUEUE.push(Command::DrawCylinderWires {position: position.into(), radius_top, radius_bottom, 
        height, texture: texture.map(Into::into),color: color.into()});
}

#[pyfunction]
#[pyo3(signature = (x = 100.0, y = 100.0, w = 50.0, h = 50.0, rotation = 0.0, color = Color::WHITE()))]
pub fn draw_ellipse( x: f32, y: f32, w: f32, h: f32, rotation: f32, color: Color){
    COMMAND_QUEUE.push(Command::DrawEllipse { x, y, w, h, rotation, color: color.into()});
}

#[pyfunction]
#[pyo3(signature = (x = 100.0, y = 100.0, w = 50.0, h = 50.0, rotation = 0.0, thickness = 1.0, color = Color::WHITE()))]
pub fn draw_ellipse_lines( x: f32,
    y: f32,
    w: f32,
    h: f32,
    rotation: f32,
    thickness: f32,
    color: Color){
    COMMAND_QUEUE.push(Command::DrawEllipseLines { x, y, w, h, rotation, thickness, color: color.into()});
}

#[pyfunction]
#[pyo3(signature = (x = 100.0, y = 100.0, size = 50.0, border = 0.0, vertical = false, border_color = Color::WHITE(), fill_color = Color::WHITE()))]
pub fn draw_hexagon( x: f32,
    y: f32,
    size: f32,
    border: f32,
    vertical: bool,
    border_color: Color,
    fill_color: Color){
    COMMAND_QUEUE.push(Command::DrawHexagon { x, y, size, border, vertical, border_color: border_color.into(), fill_color: fill_color.into()});
}

#[pyfunction]
#[pyo3(signature = (start, end, color = Color::WHITE()))]
pub fn draw_line_3d( start: Vec3, end: Vec3, color: Color){
    COMMAND_QUEUE.push(Command::DrawLine3D { start: start.into(), end: end.into(), color: color.into()});
}

#[pyfunction]
#[pyo3(signature = (x1 = 50.0, y1 = 50.0, x2 = 150.0, y2 = 150.0, thickness = 1.0, color = Color::WHITE()))]
pub fn draw_line(x1: f32, y1: f32, x2: f32, y2: f32, thickness: f32, color: Color){
    COMMAND_QUEUE.push(Command::DrawLine { x1, y1, x2, y2, thickness, color: color.into() });
}


/// draws a basic grid in 3d space.
/// requires a 3d camera to be seen.
///
#[pyfunction]
#[pyo3(signature = (slices, spacing, axes_color, other_color, center= Vec3::ZERO(), rotation=Quat::IDENTITY()))] 
pub fn draw_grid(slices: u32, spacing: f32, axes_color: Color, other_color: Color, center: Vec3, rotation: Quat) {
    let c =Command::DrawGrid { slices, spacing, axes_color: axes_color.into(), other_color: other_color.into(), center: center.into(), rotation: rotation.into() };
    COMMAND_QUEUE.push(c);
}

/// draws a flat plane in 3d space.
/// requires a 3d camera to be seen.
///
#[pyfunction]
#[pyo3(signature = (center=Vec3::ZERO(), size=Vec2::new(100.0,100.0), color = Color::WHITE(), texture = None))]
pub fn draw_plane(center: Vec3, size: Vec2, color: Color, texture: Option<Texture2D>)  {
    let cen = mq::vec3( center.x,center.y,center.z);
    let siz = mq::vec2(size.x,size.y);
    let tex = texture.map(|t| t.into());

    let c = Command::DrawPlane { center:cen,size:siz,color: color.into(),texture: tex};

    COMMAND_QUEUE.push(c);
}

/// draws a basic 3d cube.
/// requires a 3d camera to be seen.
///
#[pyfunction]
#[pyo3(signature = (position = Vec3::ZERO(), size = Vec3::ONE(), color = Color::WHITE(), texture = None))]
pub fn draw_cube(position: Vec3, size: Vec3, color: Color, texture: Option<Texture2D>) {
    let texture = texture.map( Into::into );
    COMMAND_QUEUE.push(  Command::DrawCube{pos: position.into(), size: size.into(), texture, color: color.into()} );
}

/// fills the entire screen with a single color.
/// this is usually used at the start of a frame.
///
#[pyfunction]
#[pyo3(signature = (color = Color::BLACK()))]
pub fn clear_background(color: Color) {
    COMMAND_QUEUE.push(Command::ClearBackground { color: color.into()});
}


#[pyfunction]
pub fn screen_dpi_scale() -> PyResult<f32>{
    let (sender, receiver) = PChannel::PChannel::channel();
    COMMAND_QUEUE.push(Command::ScreenDpiScale(sender));
    Ok(receiver.recv()?)
}

/// processes all drawing commands that have accumulated.
/// blocks until the frame has been drawn.
///
/// also, this function cleans up dropped memory such as Texture2D
#[pyfunction]
#[pyo3(signature = (physics_step = Some(0.0)))] 
pub fn next_frame(py: Python<'_>, physics_step: Option<f32>) -> PyResult<()>{
    crate::py_abstractions::structs::ThreeDObjects::ObjectFunStorage::execute_all_functions(py)?;

    let (sender, receiver) = PChannel::PChannel::channel();
    COMMAND_QUEUE.push(Command::NextFrame { physics_step, sender });

    // In the browser nobody else is going to run a frame for us: this call *is*
    // the engine's heartbeat. `frame_now()` executes everything queued since the
    // last call inside one macroquad frame (which is what flushes it to WebGL),
    // and `frame_yield()` then hands the page back to the browser long enough
    // for it to paint and to deliver input - suspending this Python stack
    // through JSPI rather than blocking it. See `src/web/mod.rs`.
    #[cfg(target_os = "emscripten")]
    {
        crate::web::offscreen_flush();
        crate::web::frame_now();
        receiver.recv()?;
        crate::web::offscreen_after_frame();
        crate::web::frame_yield(py)?;
        crate::web::offscreen_sync_size();
        crate::engine::FrameInfo::update_frame_info();
        return Ok(());
    }

    #[allow(unreachable_code)]
    {
        receiver.recv()?;
        Ok(())
    }
}

/// draws a text in 2d space.
/// requires a 2d camera to be seen.
///
#[pyfunction]
#[pyo3(signature = (text, x, y, color = Color::WHITE(), font_size  = 20,
    font = None,  font_scale = 1.0, font_scale_aspect =  1.0, rotation = 0.0))] 
pub fn draw_text(text: String, x: f32, y: f32, color: Color, font_size: u16,
    font: Option<Font>, font_scale: f32, font_scale_aspect: f32, rotation: f32) -> PyResult<TextDimensions>{

    let (sender, receiver) = PChannel::PChannel::channel();
    COMMAND_QUEUE.push(Command::DrawText {
        text,
        x,
        y,
        color: color.into(),
        font: font.map(Into::into), font_size, font_scale, font_scale_aspect, rotation, sender });
    Ok(receiver.recv()?.into())
}

#[pyfunction]
#[pyo3(signature = (text, font = None, font_size = 20, font_scale = 1.0, rotation = 0.0))]
pub fn get_text_center(text: String, font: Option<Font>, font_size: u16, font_scale: f32, rotation: f32) -> PyResult<Vec2>{
    let (sender, receiver) = PChannel::PChannel::channel();
    COMMAND_QUEUE.push(Command::GetTextCenter { text, font: font.map(Into::into), font_size, font_scale, rotation, sender });

    Ok(receiver.recv()?.into())
}


#[pyfunction]
#[pyo3(signature = (text, x,y,font_size = 20, color = Color::WHITE(), font = None, rotation=0.0, line_distance_factor=None, font_scale=1.0, font_scale_aspect=1.0))]
pub fn draw_multiline_text(text: String, x: f32, y: f32, font_size: u16, color: Color, font: Option<Font>, rotation: f32, line_distance_factor: Option<f32>, 
    font_scale: f32, font_scale_aspect: f32) {

    COMMAND_QUEUE.push(Command::DrawMultilineText { text, x, y, 
        font_size, line_distance_factor, color: color.into(), font_scale, 
        font_scale_aspect, rotation, font: font.map(Into::into) });
}

/// draws very basic circle in 2d space.
/// requires a 2d camera to be seen.
///
/// note that this function simply draws a 20-sided polygon.
/// for a more "round" circle, simply call `draw_poly()` with a greater ammount of sides.
///
#[pyfunction]
#[pyo3(signature = (x = 100.0, y = 100.0, r = 50.0, color = Color::WHITE()))]
pub fn draw_circle(x: f32, y: f32, r: f32, color: Color) {
    COMMAND_QUEUE.push(Command::DrawPoly{ x, y, sides:20, radius:r, rotation:0.0, color: color.into()});
}

#[pyfunction]
#[pyo3(signature = (x = 100.0, y = 100.0, r = 50.0, thickness = 1.0, color = Color::WHITE()))]
pub fn draw_circle_lines(x: f32, y: f32, r: f32, thickness: f32, color: Color) {
    COMMAND_QUEUE.push(Command::DrawPolyLines{ x, y, sides:20, radius:r, rotation:0.0,thickness, color: color.into()});
}

/// draws n-sided polygon in 2d space. 
/// increasing the polygon count will simply make it a circle.
/// requires a 2d camera to be seen.
///
#[pyfunction]
#[pyo3(signature = (x = 100.0, y = 100.0, sides = 20, radius = 50.0, rotation = 0.0, color = Color::WHITE()))]
pub fn draw_poly(x: f32, y: f32, sides: u8, radius: f32, rotation: f32, color: Color) {
    COMMAND_QUEUE.push(Command::DrawPoly{ x, y, sides, radius, rotation, color: color.into()});
}

#[pyfunction]
#[pyo3(signature = (x = 100.0, y = 100.0, sides = 20, radius = 50.0, rotation = 0.0, thickness = 1.0, color = Color::WHITE()))]
pub fn draw_poly_lines(x: f32, y: f32, sides: u8, radius: f32, rotation: f32,thickness: f32, color: Color) {
    COMMAND_QUEUE.push(Command::DrawPolyLines { x, y, sides, radius, rotation, thickness, color: color.into() });
}

/// draws a texture in 2d space.
/// requires a 2d-camera to be seen.
/// 
/// a texture gets created by calling `Texture2D.from_image( image )`
///
#[pyfunction]
#[pyo3(signature = (texture, x=0.0, y=0.0, color=Color::WHITE()))]
pub fn draw_texture(texture: Texture2D,x: f32, y: f32, color: Color ) {
    let innerTexture: mq::Texture2D  = texture.into();
    COMMAND_QUEUE.push( Command::DrawTexture{ texture: innerTexture, x, y, color: color.into()   }  );
}

/// returns the current frames per second
#[pyfunction]
pub fn get_fps() -> i32 {
    use crate::engine::FrameInfo::*;
    FPS.load(Ordering::Relaxed)
}

/// Returns duration in seconds of the last frame drawn.
/// This is useful for F.E. animations, that have to keep the same pace,
/// independent of the frame rate.
/// 
///Example:
///```
///>>>rect_x  = 0
///>>>while True:
///...  delta_time = get_delta_time()
///...  rect_x += (2.0*delta_time)
///...
///...  draw_rectangle(x=rect_x, y=50, w=50, h=50, color=Color.WHITE())
///...
///...  next_frame()
/// ```
#[pyfunction]
pub fn get_delta_time() -> f32 {
    use crate::engine::FrameInfo as fi;
    fi::DELTA_TIME.load(Ordering::Relaxed)
}




#[pyfunction]
pub fn get_screen_data() -> PyResult<Image> {
    let (tx, rx) = PChannel::PChannel::channel();
    COMMAND_QUEUE.push( Command::GetScreenData { sender: tx } );

    let res = rx.recv()?;
    Ok(
        Image { bytes: res.bytes, width: res.width, height: res.height }
    )
}


/// returns an list of all keys that have been pressed since the last check.
/// pressed = key down + key up
#[pyfunction]
pub fn get_keys_pressed() -> HashSet<KeyCode> {
    
    use crate::engine::FrameInfo as fi;
    let keyset = fi::KEYS_PRESSED.lock().unwrap().clone();


    let converted_keys: HashSet<KeyCode> = keyset
        .into_iter()
        .map(KeyCode::from)
        .collect();

    converted_keys

}


/// returns an list of all keys that have been released since the last check.
#[pyfunction]
pub fn get_keys_released() -> HashSet<KeyCode> {
    
    use crate::engine::FrameInfo as fi;
    let keyset = fi::KEYS_RELEASED.lock().unwrap().clone();


    let converted_keys: HashSet<KeyCode> = keyset
        .into_iter()
        .map(KeyCode::from)
        .collect();

    converted_keys

}



/// returns an list of all keys that are currently in the process of being pressed.
#[pyfunction]
pub fn get_keys_down() -> HashSet<KeyCode> {

    use crate::engine::FrameInfo as fi;
    let keyset = fi::KEYS_DOWN.lock().unwrap().clone();


    let converted_keys: HashSet<KeyCode> = keyset
        .into_iter()
        .map(KeyCode::from)
        .collect();

    converted_keys
}

/// This function is useful in combination with 'prevent_quit()', 
///     to run some cleanup logic before closing the window and terminating the process.
#[pyfunction]
pub fn is_quit_requested() -> PyResult<bool> {
    let (sender, receiver) = PChannel::PChannel::channel();
    COMMAND_QUEUE.push( Command::IsQuitRequested(sender));
    Ok(receiver.recv()?)
}

/// Prevents clowsing the window via 'Alt + F4', clicking 'X' on the window or similar.
/// Instead, the 'is_quit_requested()' flag will be toggled, and python is expected to close the window.
/// This is useful, if some cleanup HAS to be done, before the window can be safely closed, and the process terminated.
/// 
/// Once called, this flag will last the entire program.
/// 
#[pyfunction]
pub fn prevent_quit() {
    COMMAND_QUEUE.push( Command::PreventQuit);
}

#[pyfunction]
pub fn set_fullscreen(fullscreen: bool) {
    #[cfg(not(target_os = "emscripten"))]
    FrameInfo::IS_FULLSCREEN.store(fullscreen, Ordering::Relaxed);
    COMMAND_QUEUE.push( Command::SetFullscreen(fullscreen));
}

/// Returns whether the window/canvas is currently in fullscreen mode.
#[pyfunction]
pub fn is_fullscreen() -> bool {
    #[cfg(target_os = "emscripten")]
    {
        if ENGINE_CURRENTLY_ACTIVE.load(Ordering::Relaxed) {
            return crate::web::is_fullscreen();
        }
        return false;
    }

    #[cfg(not(target_os = "emscripten"))]
    {
        FrameInfo::IS_FULLSCREEN.load(Ordering::Relaxed)
    }
}



/// Return the last pressed key.
#[pyfunction]
pub fn get_last_key_pressed() -> Option<KeyCode> {
    use crate::engine::FrameInfo as fi;
    let keyset = *fi::LAST_KEY_PRESSED.lock().unwrap();
    keyset.map(|key| key.into() )
}


/// Return the next pressed char from the input queue, or None if empty.
/// Each "get_char_pressed" call will consume a character from the input queue.
#[pyfunction]
pub fn get_char_pressed() -> Option<char> {
    use crate::engine::FrameInfo as fi;
    fi::CHAR_PRESSED_QUEUE.lock().unwrap().pop_front()
}

/// TODO: appears to not update when resizing the window?
/// need to investigate
#[pyfunction]
pub fn screen_width() -> f32 {

    use crate::engine::FrameInfo as fi;
    fi::SCREEN_WIDTH.load(Ordering::Relaxed)
}

/// Request the window size to be the given value. 
/// This takes DPI into account.
/// Note that the OS might decide to give a different size. 
/// Additionally, the size won't be updated until the next next_frame()
#[pyfunction]
pub fn request_new_screen_size(width: f32, height: f32) {
    COMMAND_QUEUE.push( Command::RequestNewScreenSize { width, height });
}

/// TODO: appears to not update when resizing the window?
/// need to investigate
#[pyfunction]
pub fn screen_height() -> f32 {
    use crate::engine::FrameInfo as fi;
    fi::SCREEN_HEIGHT.load(Ordering::Relaxed)
}

/**
 * !Requires an active 3D camera.
 * 
 * 'draw_skybox' is being drawn with depth-test disabled.
 * This means, just like 'clear_background()', it is intended to be the first draw-call right after a 3D camera has been set.
 * 
 * 
 * SKYBOX TEXTURE REQUIREMENTS:
 * ----------------------------
 * Type:       Equirectangular Environment Map (Lat-Long)
 * Format:     LDR / Tonemapped (sRGB)
 * Projection: 360° Horizontal x 180° Vertical
 * Aspect:     2:1 (e.g., 2048x1024)
 * Note: If using an HDR/EXR file (like from Poly Haven), it MUST be 
 * tonemapped to a standard 8-bit image (JPG/PNG) before use.
 * Reference Examples: https://polyhaven.com/hdris
 * 
 * Also, you might need to mirror the Image vertically before converting it to a Texture2D.
 */
#[pyfunction]
#[pyo3(signature = (texture, tint = Color::WHITE()))] 
pub fn draw_skybox(texture: Texture2D, tint: Color) {
    let texture_unpacked = texture.into();
    COMMAND_QUEUE.push(  Command::DrawSkyBox{
        texture: Some(texture_unpacked), tint: tint.into()} );

}


/// Converts 2d polar coordinates to 2d cartesian coordinates.
#[pyfunction]
pub fn polar_to_cartesian(rho: f32, theta: f32) -> Vec2{
    mq::polar_to_cartesian(rho, theta).into()
}

/// Converts 2d polar coordinates to 2d cartesian coordinates.
#[pyfunction]
pub fn cartesian_to_polar(cartesian: Vec2) -> Vec2{
    mq::cartesian_to_polar(cartesian.into()).into()
}


/// There are super common project layout like this:
/// ```
///    .
///    ├── assets
///    ├── └── nice_texture.png
///    ├── src
///    ├── └── main.py
///    └── pyproject.toml
/// ```
/// when such a project being run on desktop assets should be referenced as
/// "assets/nice_texture.png".
/// While on web it usually is just "nice_texture.png".
/// The reason: on PC assets are being referenced relative to current active directory/executable path. In most IDEs its the root of the project.
///
/// In the future there going to be some sort of meta-data file for PC as well.
/// But right now to resolve this situation and keep pathes consistent across platforms
/// `set_pc_assets_folder("assets")` call before first `load_file`/`load_texture` will allow using same pathes on PC and web.
#[pyfunction]
pub fn set_pc_assets_folder(path: String){

    *PC_ASSET_FOLDER.lock().unwrap() = path.clone();

    COMMAND_QUEUE.push(Command::SetPcAssetFolder(path));
}




/// Batches the processing of many shape draw calls into a single native execution.
/// The list will be drawn left to right.
/// This is SIGNIFICANTLY faster than running a python for-loop. ( roughly a 2.3x performance improvement at 3000 ish elements. )
/// 
/// ```
/// # example
/// def draw(objects: list[Rectangle | Circle]):
///     for o in objects:
///         o.draw() # <- DO NOT DO THIS, if the list is large.
/// ```
/// 
/// ```
/// # example
/// def draw(objects: list[Rectangle | Circle]):
///     batch_draw_shapes(objects) # <- do this instead.
/// ```
/// 
/// 
#[pyfunction]
pub fn batch_draw_shapes<'py>(input: Vec<Shape<'py>>){
    #[cfg(target_os = "emscripten")]
    if ENGINE_CURRENTLY_ACTIVE.load(Ordering::Relaxed) {
        crate::web::draw_2d_direct(|| {
            for shape in input {
                match shape {
                    Shape::Circ(c) => {
                        let c: PyRef<'_, super::structs::TwoDObjects::Circle::Circle> = c.borrow();
                        crate::engine::Objects::TwoDObjects::draw_circle(&c);
                    }
                    Shape::Rect(r) => {
                        let r: PyRef<'_, super::structs::TwoDObjects::Rectangle::Rectangle> = r.borrow();
                        crate::engine::Objects::TwoDObjects::draw_rect(&r);
                    }
                }
            }
        });
        return;
    }
    for shape in input{
        match shape{
            Shape::Circ(c)=> {
                let c: PyRef<'_, super::structs::TwoDObjects::Circle::Circle> = c.borrow();
                c.draw();
            },
            Shape::Rect(r)=>{
                let r: PyRef<'_, super::structs::TwoDObjects::Rectangle::Rectangle> = r.borrow(); 
                r.draw();
            }
        }
    }
}

/// Checks if the current device a mobile one. This check only runs for WASM target.
/// on all other platform, this always returns False.
#[pyfunction]
pub fn is_mobile() -> bool {
    FrameInfo::IS_MOBILE.load(Ordering::Relaxed)
}

/// Checks if touch imput was detected. This check only runs for WASM target.
/// on all other platform, this always returns False.
#[pyfunction]
pub fn is_browser_touch_detected() -> bool {
    FrameInfo::IS_BROWSER_TOUCH_DETECTED.load(Ordering::Relaxed)
}