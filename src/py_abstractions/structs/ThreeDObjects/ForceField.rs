use pyo3::pyclass;
use pyo3::prelude::*;
use crate::_pyroquad::Vec3;
use crate::engine::CoreLoop::COMMAND_QUEUE;
use crate::engine::Objects::ObjectManagement::ForceEngine::ForceKey;
use crate::engine::PChannel::PChannel;



#[pyclass(dict)]
pub struct ForceField {
    key: ForceKey
}

#[pymethods]
impl ForceField {

    #[new]
    pub fn new(kind: FFieldType) -> PyResult<ForceField> {
        
        let (sender, receiver) = PChannel::channel();
        COMMAND_QUEUE.push( 
            crate::engine::CoreLoop::Command::CreateForceField { typ: kind, sender }
        );
        let key = receiver.recv()?;
        Ok(
            ForceField { key }
        )
    }
}


impl Drop for ForceField {
    fn drop(&mut self) {
        COMMAND_QUEUE.push( 
            crate::engine::CoreLoop::Command::DeleteForceField { key: self.key }
        );
    }
}








#[pyclass(from_py_object)]
#[derive(Clone, Copy, Debug)]
pub enum FieldBounds {
    Global(),
    Sphere { center: Vec3, radius: f32 },
    Box { center: Vec3, size: Vec3 }, // full width/height/depth (matches Cube.scale)
    Cylinder { center: Vec3, radius: f32, height: f32 },
}

#[pyclass(from_py_object)]
#[derive(Clone, Copy, Debug)]
pub enum Falloff {
    Constant,      // full strength everywhere inside bounds
    Linear,        // 1.0 at center -> 0.0 at max_distance
    Inverse,       // 1 / r
    InverseSquare, // 1 / r^2 (gravity / explosions)
}





#[pyclass(from_py_object)]
#[derive(Clone, Copy, Debug)]
pub enum FFieldType {
    Directional {
        direction: Vec3,   // normalized when applied
        strength: f32,         // Newtons (or m/s^2 if ignore_mass is true)
        ignore_mass: bool,     // false = wind/push, true = local gravity
        bounds: FieldBounds,
    },
    Radial {
        position: Vec3,
        strength: f32,         // > 0 pushes outward, < 0 pulls inward
        falloff: Falloff,
        min_distance: f32,     // clamps r so bodies near center don't explode to NaN
        max_distance: Option<f32>, // None = infinite, Some(r) = cutoff + BVH fast-path
        ignore_mass: bool,     // true for gravity wells, false for explosions/magnets
    },
    Vortex {
        position: Vec3,
        axis: Vec3,        // spin axis (e.g. Vec3::Y for a vertical tornado)
        strength: f32,         // tangential spin force (sign = spin direction)
        inward_pull: f32,      // 0.0 = none, > 0 pulls toward axis, < 0 flings outward
        upward_lift: f32,      // force along `axis` (0.0 for flat whirlpool, > 0 for tornado)
        min_distance: f32,     // avoids divide-by-zero right on the axis
        radius: f32,           // horizontal reach
        height: Option<f32>,   // None = infinite column, Some(h) = cylinder height
        ignore_mass: bool,
    },
    Drag {
        linear_drag: f32,      // e.g. 0.5 = air, 3.0 = mud (applied as v /= 1 + drag * dt)
        angular_drag: f32,     // slows spinning
        flow_velocity: Vec3, // usually ZERO; non-zero drags bodies toward a target flow speed
        bounds: FieldBounds,
    },
    Buoyancy {
        bounds: FieldBounds,   // Box for a pool/river, Global for an infinite ocean
        surface_y: f32,        // world Y of the waterline (for a Box, usually center.y + size.y / 2.0)
        fluid_density: f32,    // compares against Collider.DYNAMIC(density=1.0): lighter floats, heavier sinks
        linear_drag: f32,      // water resistance (scaled by submersion fraction)
        angular_drag: f32,     // stops floating objects from rocking/spinning forever
        flow_velocity: Vec3, // optional river/ocean current
    },
}