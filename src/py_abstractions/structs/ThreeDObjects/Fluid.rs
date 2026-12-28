use macroquad::prelude as mq;
use pyo3::prelude::*;

use crate::engine::CoreLoop::{COMMAND_QUEUE, Command};
use crate::engine::Objects::ObjectManagement::FluidEngine::FluidKey;
use crate::engine::Objects::ObjectManagement::FluidSim::sal;
use crate::engine::Objects::ObjectManagement::ObjectStorage::ObjectKey;
use crate::engine::PChannel::{PChannel, PSender};
use crate::py_abstractions::structs::GLAM::Vec3::Vec3;
use crate::py_abstractions::structs::ThreeDObjects::ObjectMacros::Objct;
use crate::py_assert;

/// Handle to a fluid body registered inside a `FluidSimulation`.
#[cfg_attr(all(feature = "abi_314", not(any(feature = "abi_310", feature = "abi_39"))), pyclass(frozen, immutable_type, from_py_object, eq))]
#[cfg_attr(not(all(feature = "abi_314", not(any(feature = "abi_310", feature = "abi_39")))), pyclass(frozen, from_py_object, eq))]
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct FluidHandle {
    pub inner: sal::FluidHandle,
}

/// A persistent 3D particle-based fluid simulation (SPH) that automatically steps
/// during every physics step (`next_frame(dt)` / `step_physics(dt)`).
///
/// The simulation stays active for as long as this object is alive in Python — keep a reference
/// to it (e.g. in a variable or list). When all references are dropped/garbage-collected, the
/// simulation is automatically removed from the physics engine.
///
/// Example:
/// ```python
/// sim = FluidSimulation(particle_radius=0.05, smoothing_factor=2.0)
/// water = sim.add_fluid_box(center=Vec3(0, 2, 0), size=Vec3(1, 1, 1))
/// sim.couple_object(floor)
/// ```
#[pyclass(dict)]
pub struct FluidSimulation {
    key: FluidKey,
}

#[pymethods]
impl FluidSimulation {
    /// Creates and registers a new fluid simulation.
    /// - `particle_radius`: radius of every fluid particle (must be > 0).
    /// - `smoothing_factor`: SPH smoothing factor; kernel radius is `particle_radius * smoothing_factor * 2.0` (must be > 0).
    #[new]
    #[pyo3(signature = (particle_radius = 0.05, smoothing_factor = 2.0))]
    pub fn new(particle_radius: f32, smoothing_factor: f32) -> PyResult<FluidSimulation> {

        py_assert!(particle_radius > 0.0 && particle_radius.is_finite(), "particle_radius must be finite and > 0");
        py_assert!(smoothing_factor > 0.0 && smoothing_factor.is_finite(), "smoothing_factor must be finite and > 0");

        let (sender, receiver) = PChannel::channel();
        COMMAND_QUEUE.push(Command::CreateFluidSimulation {
            particle_radius,
            smoothing_factor,
            sender,
        });
        let key = receiver.recv()?;
        Ok(FluidSimulation { key })
    }

    /// The particle radius used by this simulation.
    #[getter]
    pub fn particle_radius(&self) -> PyResult<f32> {
        let (sender, receiver) = PChannel::channel();
        COMMAND_QUEUE.push(Command::FluidCommand(
            self.key,
            FluidCommand::GetParticleRadius { sender },
        ));
        Ok(receiver.recv()?)
    }

    /// Adds a fluid body initialized with explicit world-space particle `positions`.
    /// - `density`: rest density (e.g. `1000.0` for water, must be > 0).
    /// - `viscosity`: artificial viscosity coefficient (`0.0` disables viscosity).
    #[pyo3(signature = (positions, density = 1000.0, viscosity = 0.01))]
    pub fn add_fluid(
        &self,
        positions: Vec<Vec3>,
        density: f32,
        viscosity: f32,
    ) -> PyResult<FluidHandle> {

        py_assert!(density > 0.0 && density.is_finite(), "density must be finite and > 0");

        let positions: Vec<mq::Vec3> = positions.into_iter().map(Into::into).collect();
        let (sender, receiver) = PChannel::channel();
        COMMAND_QUEUE.push(Command::FluidCommand(
            self.key,
            FluidCommand::AddFluid {
                positions,
                density,
                viscosity,
                sender,
            },
        ));
        let inner = receiver.recv()?;
        Ok(FluidHandle { inner })
    }

    /// Adds a fluid body filling an axis-aligned box at `center` with full dimensions `size`.
    /// - `density`: rest density (e.g. `1000.0` for water, must be > 0).
    /// - `viscosity`: artificial viscosity coefficient (`0.0` disables viscosity).
    #[pyo3(signature = (center, size, density = 1000.0, viscosity = 0.01))]
    pub fn add_fluid_box(
        &self,
        center: Vec3,
        size: Vec3,
        density: f32,
        viscosity: f32,
    ) -> PyResult<FluidHandle> {

        py_assert!(density > 0.0 && density.is_finite(), "density must be finite and > 0");
        py_assert!(size.x > 0.0 && size.y > 0.0 && size.z > 0.0, "size components must be > 0");
        
        let (sender, receiver) = PChannel::channel();
        COMMAND_QUEUE.push(Command::FluidCommand(
            self.key,
            FluidCommand::AddFluidBox {
                center: center.into(),
                size: size.into(),
                density,
                viscosity,
                sender,
            },
        ));
        let inner = receiver.recv()?;
        Ok(FluidHandle { inner })
    }

    /// Removes a fluid body from the simulation.
    pub fn remove_fluid(&self, handle: FluidHandle) {
        COMMAND_QUEUE.push(Command::FluidCommand(
            self.key,
            FluidCommand::RemoveFluid {
                handle: handle.inner,
            },
        ));
    }

    /// Appends particles to an existing fluid body.
    /// If `velocities` is provided, it must have the same length as `positions`.
    #[pyo3(signature = (handle, positions, velocities = None))]
    pub fn add_particles(
        &self,
        handle: FluidHandle,
        positions: Vec<Vec3>,
        velocities: Option<Vec<Vec3>>,
    ) -> PyResult<()> {
        if let Some(ref vels) = velocities {
            py_assert!(vels.len() == positions.len(), "positions and velocities must have the same length");
        }
        let positions: Vec<mq::Vec3> = positions.into_iter().map(Into::into).collect();
        let velocities: Option<Vec<mq::Vec3>> =
            velocities.map(|vs| vs.into_iter().map(Into::into).collect());
        COMMAND_QUEUE.push(Command::FluidCommand(
            self.key,
            FluidCommand::AddParticles {
                handle: handle.inner,
                positions,
                velocities,
            },
        ));
        Ok(())
    }

    /// Returns the current world-space particle positions for `handle`, or `None` if removed.
    pub fn particle_positions(&self, handle: FluidHandle) -> PyResult<Option<Vec<Vec3>>> {
        let (sender, receiver) = PChannel::channel();
        COMMAND_QUEUE.push(Command::FluidCommand(
            self.key,
            FluidCommand::GetParticlePositions {
                handle: handle.inner,
                sender,
            },
        ));
        Ok(receiver.recv()?)
    }

    /// Couples a 3D object's collider (`Cube`, `Sphere`, `Cylinder`, `Pill`, or `Mesh`)
    /// with this fluid simulation so fluid particles collide with and exert forces on it.
    pub fn couple_object(&self, obj: Objct<'_>) {
        COMMAND_QUEUE.push(Command::FluidCommand(
            self.key,
            FluidCommand::CoupleObject { obj_key: obj.key() },
        ));
    }

    /// Decouples a previously coupled 3D object from this fluid simulation.
    pub fn decouple_object(&self, obj: Objct<'_>) {
        COMMAND_QUEUE.push(Command::FluidCommand(
            self.key,
            FluidCommand::DecoupleObject { obj_key: obj.key() },
        ));
    }
}

impl Drop for FluidSimulation {
    fn drop(&mut self) {
        COMMAND_QUEUE.push(Command::DeleteFluidSimulation { key: self.key });
    }
}

pub enum FluidCommand {
    GetParticleRadius {
        sender: PSender<f32>,
    },
    AddFluid {
        positions: Vec<mq::Vec3>,
        density: f32,
        viscosity: f32,
        sender: PSender<sal::FluidHandle>,
    },
    AddFluidBox {
        center: mq::Vec3,
        size: mq::Vec3,
        density: f32,
        viscosity: f32,
        sender: PSender<sal::FluidHandle>,
    },
    RemoveFluid {
        handle: sal::FluidHandle,
    },
    AddParticles {
        handle: sal::FluidHandle,
        positions: Vec<mq::Vec3>,
        velocities: Option<Vec<mq::Vec3>>,
    },
    GetParticlePositions {
        handle: sal::FluidHandle,
        sender: PSender<Option<Vec<Vec3>>>,
    },
    CoupleObject {
        obj_key: ObjectKey,
    },
    DecoupleObject {
        obj_key: ObjectKey,
    },
}
