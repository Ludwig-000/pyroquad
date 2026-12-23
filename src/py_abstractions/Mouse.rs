use pyo3::prelude::*;

use crate::engine::CoreLoop::COMMAND_QUEUE;
use crate::engine::CoreLoop::Command;
use crate::engine::FrameInfo;
use crate::engine::PChannel::PChannel;
use crate::py_abstractions::structs::GLAM::Vec2::Vec2;
use std::collections::HashSet;
use crate::py_abstractions::MouseButton::MouseButton;


/// This feature is experimental.
#[pyfunction]
pub fn mouse_inside_window() -> PyResult<bool>  {
    let (sender, receiver) = PChannel::channel();
    COMMAND_QUEUE.push(  Command::GetCustomMouseState { sender });
    Ok(receiver.recv()?.2)
}

#[pyfunction]
pub fn set_cursor_grab(option: bool)  {
    COMMAND_QUEUE.push(Command::SetCursorGrab(option));
}

#[pyfunction]
pub fn show_mouse(option: bool) {
    COMMAND_QUEUE.push(Command::ShowMouse(option));
}



#[pyfunction]
pub fn get_mouse_buttons_down() -> HashSet<MouseButton> {

    use crate::engine::FrameInfo as fi;
    fi::MOUSE_BUTTON_DOWN.lock().unwrap()
        .iter()
        .map(|key| (*key).into())
        .collect()
}


#[pyfunction]
pub fn get_mouse_buttons_pressed() -> HashSet<MouseButton> {

    use crate::engine::FrameInfo as fi;
    fi::MOUSE_BUTTON_PRESSED.lock().unwrap()
        .iter()
        .map(|key| (*key).into())
        .collect()
}

#[pyfunction]
pub fn get_mouse_buttons_released() -> HashSet<MouseButton> {

    use crate::engine::FrameInfo as fi;
    fi::MOUSE_BUTTON_RELEASED.lock().unwrap()
        .iter()
        .map(|key| (*key).into())
        .collect()
}





#[pyfunction]
pub fn get_mouse_wheel() -> Vec2 {
    use crate::engine::FrameInfo as fi;
    let wheel = fi::MOUSE_WHEEL.load(std::sync::atomic::Ordering::Relaxed);
    wheel.into()
}

#[pyfunction]
pub fn get_mouse_position() -> Vec2 {
    use crate::engine::FrameInfo as fi;
    let mouse = fi::MOUSE_POSITION.load(std::sync::atomic::Ordering::Relaxed);
    mouse.into()
}

/// Return mouse position in range [-1, 1].
#[pyfunction]
pub fn get_mouse_position_local() -> Vec2 {
    use crate::engine::FrameInfo as fi;
    let mouse = fi::MOUSE_POSITION_LOCAL.load(std::sync::atomic::Ordering::Relaxed);
    mouse.into()
}


#[pyfunction]
pub fn get_mouse_delta_position() -> Vec2 {
    use crate::engine::FrameInfo as fi;
    let mouse = fi::MOUSE_DELTA_POSITION.load(std::sync::atomic::Ordering::Relaxed);
    mouse.into()
}

/// Clears input queue
#[pyfunction]
pub fn clear_input_queue() -> PyResult<()> {
    if !crate::py_abstractions::py_functions::ENGINE_CURRENTLY_ACTIVE
        .load(std::sync::atomic::Ordering::Relaxed)
    {
        FrameInfo::clear_input_queue();
        return Ok(());
    }
    let (sender, receiver) = PChannel::channel();
    COMMAND_QUEUE.push(Command::ClearInputQueue(sender));
    receiver.recv()?;
    Ok(())
}


/// This is set to True by default, meaning touches will raise mouse events in addition to raising touch events.
/// If set to False, touches won't affect mouse events.
#[pyfunction]
pub fn is_simulating_mouse_with_touch()-> PyResult<bool> {
    let (sender, receiver) = PChannel::channel();
    COMMAND_QUEUE.push(  Command::IsSimulatingMouseWithTouch(sender));
    Ok(receiver.recv()?)
}



/// This is set to True by default, meaning touches will raise mouse events in addition to raising touch events.
/// If set to False, touches won't affect mouse events.
#[pyfunction]
pub fn simulate_mouse_with_touch(option: bool) {
    COMMAND_QUEUE.push( Command::SimulateMouseWithTouch(option));
}


/// Return active touches with positions in logical screen pixels
/// (`[0..screen_width(), 0..screen_height()]`), matching `get_mouse_position()`
/// and `Camera2D.screen_to_world()`.
#[pyfunction]
pub fn touches() -> Vec<Touch> {
    FrameInfo::TOUCHES
        .lock()
        .unwrap()
        .iter()
        .cloned()
        .map(Into::into)
        .collect()
}


/// Return active touches with positions normalized to `[-1, 1]`.
#[pyfunction]
pub fn touches_local() -> Vec<Touch> {
    let sw = FrameInfo::SCREEN_WIDTH.load(std::sync::atomic::Ordering::Relaxed);
    let sh = FrameInfo::SCREEN_HEIGHT.load(std::sync::atomic::Ordering::Relaxed);
    let touches = FrameInfo::TOUCHES.lock().unwrap();
    touches
        .iter()
        .map(|t| {
            let pos = if sw > 0.0 && sh > 0.0 {
                Vec2::new((t.position.x / sw) * 2.0 - 1.0, (t.position.y / sh) * 2.0 - 1.0)
            } else {
                Vec2::ZERO()
            };
            Touch {
                id: t.id,
                phase: t.phase.into(),
                position: pos,
            }
        })
        .collect()
}



#[cfg_attr(all(feature = "abi_314", not(any(feature = "abi_310", feature = "abi_39"))), pyclass(eq, hash, frozen, immutable_type, from_py_object))]
#[cfg_attr(not(all(feature = "abi_314", not(any(feature = "abi_310", feature = "abi_39")))), pyclass(eq, hash, frozen, from_py_object))]
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum TouchPhase{
    Started,
    Stationary,
    Moved,
    Ended,
    Cancelled,
}
impl From<macroquad::prelude::TouchPhase> for TouchPhase{
    fn from(value: macroquad::prelude::TouchPhase) -> Self {
        match value{
            macroquad::input::TouchPhase::Cancelled => TouchPhase::Cancelled,
            macroquad::input::TouchPhase::Ended => TouchPhase::Ended,
            macroquad::input::TouchPhase::Moved => TouchPhase::Moved,
            macroquad::input::TouchPhase::Started => TouchPhase::Started,
            macroquad::input::TouchPhase::Stationary => TouchPhase::Stationary,
        }
    }
}
impl From<TouchPhase> for macroquad::prelude::TouchPhase{
    fn from(value: TouchPhase) -> Self {
        match value{
            TouchPhase::Cancelled => macroquad::input::TouchPhase::Cancelled,
            TouchPhase::Ended => macroquad::input::TouchPhase::Ended,
            TouchPhase::Moved => macroquad::input::TouchPhase::Moved,
            TouchPhase::Started => macroquad::input::TouchPhase::Started,
            TouchPhase::Stationary => macroquad::input::TouchPhase::Stationary,
        }
    }
}


#[pyclass(eq, from_py_object)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Touch{
    #[pyo3(get,set)]
    pub id: u64,
    #[pyo3(get,set)]
    pub phase: TouchPhase,
    #[pyo3(get,set)]
    pub position: Vec2,
}

#[pymethods]
impl Touch{
    #[new]
    pub const fn new(id: u64, phase: TouchPhase, position: Vec2) -> Touch{
        Touch{id, phase, position}
    }

    fn __repr__(&self) -> String {
        format!(
            "Touch(id={}, phase=TouchPhase.{:?}, position=Vec2({}, {}))",
            self.id, self.phase, self.position.x, self.position.y
        )
    }
}


impl From<macroquad::prelude::Touch> for Touch{
    fn from(value: macroquad::prelude::Touch) -> Self {
        Touch{
            id: value.id,
            phase: value.phase.into(),
            position: value.position.into(),
        }
    }
}
impl From<Touch> for macroquad::prelude::Touch{
    fn from(value: Touch) -> Self {
        macroquad::prelude::Touch{
            id: value.id,
            phase: value.phase.into(),
            position: value.position.into(),
        }
    }
}