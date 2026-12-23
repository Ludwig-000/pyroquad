use std::sync::atomic::Ordering;
use pyo3::prelude::*;

use crate::engine::FrameInfo;

/// Screen orientation of the viewport / mobile display.
#[cfg_attr(all(feature = "abi_314", not(any(feature = "abi_310", feature = "abi_39"))), pyclass(eq, hash, frozen, immutable_type, from_py_object))]
#[cfg_attr(not(all(feature = "abi_314", not(any(feature = "abi_310", feature = "abi_39")))), pyclass(eq, hash, frozen, from_py_object))]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ScreenOrientation {
    Portrait = 0,
    Landscape = 1,
}

/// Safe-area insets in logical screen pixels (matching `screen_width()` / `screen_height()`),
/// describing the space occupied by mobile notches, camera cutouts, and home/gesture bars.
///
/// On desktop platforms all fields are `0.0`.
#[pyclass(eq, from_py_object)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SafeAreaInsets {
    #[pyo3(get, set)]
    pub top: f32,
    #[pyo3(get, set)]
    pub right: f32,
    #[pyo3(get, set)]
    pub bottom: f32,
    #[pyo3(get, set)]
    pub left: f32,
}

#[pymethods]
impl SafeAreaInsets {
    #[new]
    #[pyo3(signature = (top = 0.0, right = 0.0, bottom = 0.0, left = 0.0))]
    pub const fn new(top: f32, right: f32, bottom: f32, left: f32) -> Self {
        Self { top, right, bottom, left }
    }

    fn __repr__(&self) -> String {
        format!(
            "SafeAreaInsets(top={}, right={}, bottom={}, left={})",
            self.top, self.right, self.bottom, self.left
        )
    }
}

/// Returns the current screen orientation (`ScreenOrientation.Portrait` or `ScreenOrientation.Landscape`).
///
/// On WASM/mobile browsers this checks `screen.orientation.type` and falls back to the canvas aspect ratio.
/// On desktop platforms it compares `screen_height() > screen_width()`.
#[pyfunction]
pub fn get_screen_orientation() -> ScreenOrientation {
    #[cfg(target_os = "emscripten")]
    {
        if crate::web::screen_orientation() == 0 {
            return ScreenOrientation::Portrait;
        }
        return ScreenOrientation::Landscape;
    }

    #[cfg(not(target_os = "emscripten"))]
    {
        let w = FrameInfo::SCREEN_WIDTH.load(Ordering::Relaxed);
        let h = FrameInfo::SCREEN_HEIGHT.load(Ordering::Relaxed);
        if h > w {
            ScreenOrientation::Portrait
        } else {
            ScreenOrientation::Landscape
        }
    }
}

/// Requests locking the screen orientation on mobile browsers (`ScreenOrientation.Portrait` or `ScreenOrientation.Landscape`).
///
/// Most mobile browsers only grant an orientation lock while fullscreen; if fullscreen is not yet
/// active, pyroquad remembers the request and applies it automatically once fullscreen is entered.
/// Safe no-op on desktop and browsers that do not support the Screen Orientation Lock API.
#[pyfunction]
pub fn lock_screen_orientation(orientation: ScreenOrientation) {
    #[cfg(target_os = "emscripten")]
    {
        let mode = match orientation {
            ScreenOrientation::Portrait => 0,
            ScreenOrientation::Landscape => 1,
        };
        crate::web::lock_screen_orientation(mode);
    }

    #[cfg(not(target_os = "emscripten"))]
    {
        let _ = orientation;
    }
}

/// Releases any screen orientation lock requested via `lock_screen_orientation()`.
///
/// Safe no-op on desktop and unsupported browsers.
#[pyfunction]
pub fn unlock_screen_orientation() {
    #[cfg(target_os = "emscripten")]
    {
        crate::web::unlock_screen_orientation();
    }
}

/// Returns the mobile safe-area insets (`top`, `right`, `bottom`, `left`) in logical pixels.
///
/// Useful for keeping on-screen controls and HUD elements clear of notches, Dynamic Island,
/// and system gesture bars. Returns all zeros on desktop platforms.
#[pyfunction]
pub fn get_safe_area_insets() -> SafeAreaInsets {
    #[cfg(target_os = "emscripten")]
    {
        let [top, right, bottom, left] = crate::web::safe_area_insets();
        return SafeAreaInsets { top, right, bottom, left };
    }

    #[cfg(not(target_os = "emscripten"))]
    {
        SafeAreaInsets::new(0.0, 0.0, 0.0, 0.0)
    }
}

/// Triggers short haptic vibration for `duration_ms` milliseconds on supported mobile browsers.
///
/// Passing `0` cancels any ongoing vibration. Safe no-op on desktop and unsupported browsers (e.g. iOS Safari).
#[pyfunction]
pub fn vibrate(duration_ms: u32) {
    #[cfg(target_os = "emscripten")]
    {
        crate::web::vibrate(duration_ms);
    }

    #[cfg(not(target_os = "emscripten"))]
    {
        let _ = duration_ms;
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