use pyo3::pyclass;
use pyo3::prelude::*;
use crate::_pyroquad::Vec3;
use crate::engine::CoreLoop::COMMAND_QUEUE;
use crate::engine::Objects::ObjectManagement::ForceEngine::ForceKey;
use crate::engine::PChannel::PChannel;



/// A persistent 3D physics force field that automatically acts on `Collider.DYNAMIC` objects
/// during every physics step (`next_frame(dt)` / `step_physics(dt)`).
///
/// The field stays active for as long as this object is alive in Python — keep a reference to it
/// (e.g. in a variable or list). When all references are dropped/garbage-collected, the field is
/// automatically removed from the physics engine.
///
/// Example:
/// ```python
/// gravity = ForceField(FFieldType.Radial(
///     position=Vec3.ZERO,
///     strength=-200.0,
///     falloff=Falloff.InverseSquare,
///     min_distance=2.0,
///     max_distance=None,
///     ignore_mass=True,
/// ))
/// ```
#[pyclass(dict)]
pub struct ForceField {
    key: ForceKey
}

#[pymethods]
impl ForceField {

    /// Creates and registers a new active force field described by `kind` (`FFieldType`).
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








/// Spatial volume in which a `ForceField` applies.
#[pyclass(from_py_object)]
#[derive(Clone, Copy, Debug)]
pub enum FieldBounds {
    /// Affects all dynamic bodies everywhere in the world.
    Global(),
    /// Affects dynamic bodies overlapping a sphere at `center` with `radius`.
    Sphere { center: Vec3, radius: f32 },
    /// Affects dynamic bodies overlapping an axis-aligned box with full width/height/depth (matches `Cube.scale`).
    Box { center: Vec3, size: Vec3 },
    /// Affects dynamic bodies overlapping a vertical cylinder at `center` with `radius` and full `height`.
    Cylinder { center: Vec3, radius: f32, height: f32 },
}


/// Types of Force Falloffs.
#[pyclass(from_py_object)]
#[derive(Clone, Copy, Debug)]
pub enum Falloff {
    /// full strength everywhere inside bounds
    Constant,
    /// 1.0 at center -> 0.0 at max_distance
    Linear,
    /// 1 / r
    Inverse,
    /// 1 / r^2 (gravity / explosions)
    InverseSquare,
}





/// Types of Force Fields.
#[pyclass(from_py_object)]
#[derive(Clone, Copy, Debug)]
pub enum FFieldType {
    /// Uniform directional force (e.g. wind, thrusters, or local gravity).
    /// - `direction`: normalized when applied
    /// - `strength`: Newtons (or m/s^2 if `ignore_mass` is true)
    /// - `ignore_mass`: false = wind/push, true = local gravity
    /// - `bounds`: region where the force is active
    Directional {
        direction: Vec3,
        strength: f32,
        ignore_mass: bool,
        bounds: FieldBounds,
    },
    /// Point attractor or repulsor (e.g. gravity wells, explosions, magnets).
    /// - `position`: world-space center of the field
    /// - `strength`: > 0 pushes outward, < 0 pulls inward
    /// - `falloff`: how strength scales with distance (`Falloff`)
    /// - `min_distance`: clamps r so bodies near center don't explode to NaN
    /// - `max_distance`: None = infinite, Some(r) = cutoff + BVH fast-path
    /// - `ignore_mass`: true for gravity wells, false for explosions/magnets
    Radial {
        position: Vec3,
        strength: f32,
        falloff: Falloff,
        min_distance: f32,
        max_distance: Option<f32>,
        ignore_mass: bool,
    },
    /// Swirling cylindrical/columnar vortex (e.g. whirlpools, tornadoes, accretion disks).
    /// - `position`: world-space center of the vortex
    /// - `axis`: spin axis (e.g. `Vec3.Y` for a vertical tornado)
    /// - `strength`: tangential spin force (sign = spin direction)
    /// - `inward_pull`: 0.0 = none, > 0 pulls toward axis, < 0 flings outward
    /// - `upward_lift`: force along `axis` (0.0 for flat whirlpool, > 0 for tornado)
    /// - `min_distance`: avoids divide-by-zero right on the axis
    /// - `radius`: horizontal reach
    /// - `height`: None = infinite column, Some(h) = cylinder height
    /// - `ignore_mass`: if true, applies as acceleration regardless of mass
    Vortex {
        position: Vec3,
        axis: Vec3,
        strength: f32,
        inward_pull: f32,
        upward_lift: f32,
        min_distance: f32,
        radius: f32,
        height: Option<f32>,
        ignore_mass: bool,
    },
    /// Linear and angular velocity damping (e.g. air resistance, mud, gas clouds).
    /// - `linear_drag`: e.g. 0.5 = air, 3.0 = mud (applied as `v /= 1 + drag * dt`)
    /// - `angular_drag`: slows spinning
    /// - `flow_velocity`: usually `Vec3.ZERO`; non-zero drags bodies toward a target flow speed
    /// - `bounds`: region where drag is applied
    Drag {
        linear_drag: f32,
        angular_drag: f32,
        flow_velocity: Vec3,
        bounds: FieldBounds,
    },
    /// Fluid buoyancy with waterline submersion sampling and current drag.
    /// - `bounds`: `FieldBounds.Box` for a pool/river, `FieldBounds.Global` for an infinite ocean
    /// - `surface_y`: world Y of the waterline (for a Box, usually `center.y + size.y / 2.0`)
    /// - `fluid_density`: compares against `Collider.DYNAMIC(density=1.0)`: lighter floats, heavier sinks
    /// - `linear_drag`: water resistance (scaled by submersion fraction)
    /// - `angular_drag`: stops floating objects from rocking/spinning forever
    /// - `flow_velocity`: optional river/ocean current
    Buoyancy {
        bounds: FieldBounds,
        surface_y: f32,
        fluid_density: f32,
        linear_drag: f32,
        angular_drag: f32,
        flow_velocity: Vec3,
    },
}