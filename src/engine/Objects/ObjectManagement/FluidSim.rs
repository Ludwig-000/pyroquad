



use macroquad::prelude as mq;
use rapier3d::geometry::{ColliderHandle, Cuboid};

use crate::engine::Objects::PhysicsWorld::Rapier::RapierWorld;

pub mod sal {
    pub use salva3d::integrations::rapier::{ColliderSampling, FluidsPipeline};
    pub use salva3d::object::{Boundary, Fluid, FluidHandle, interaction_groups::InteractionGroups};
    pub use salva3d::sampling::shape_volume_ray_sample;
    pub use salva3d::solver::{Akinci2013SurfaceTension, ArtificialViscosity, XSPHViscosity};
    pub type SalvaVec = salva3d::math::Vector<salva3d::math::Real>;
}

#[inline(always)]
fn to_salva(v: mq::Vec3) -> sal::SalvaVec {
    sal::SalvaVec::new(v.x, v.y, v.z)
}

pub struct FluidSimulation {
    pub pipeline: sal::FluidsPipeline,
}

impl FluidSimulation {
    pub fn new(particle_radius: f32, smoothing_factor: f32) -> Self {
        Self {
            pipeline: sal::FluidsPipeline::new(particle_radius, smoothing_factor),
        }
    }

    pub fn particle_radius(&self) -> f32 {
        self.pipeline.liquid_world.particle_radius()
    }

    pub fn add_fluid(
        &mut self,
        positions: &[mq::Vec3],
        density: f32,
        viscosity: f32,
    ) -> sal::FluidHandle {
        let positions: Vec<sal::SalvaVec> = positions.iter().copied().map(to_salva).collect();
        self.insert_fluid_raw(positions, density, viscosity)
    }

    pub fn add_fluid_box(
        &mut self,
        center: mq::Vec3,
        size: mq::Vec3,
        density: f32,
        viscosity: f32,
    ) -> sal::FluidHandle {
        let shape = Cuboid::new(rapier3d::math::Vec3::new(
            size.x * 0.5,
            size.y * 0.5,
            size.z * 0.5,
        ));
        let offset = to_salva(center);
        let mut positions = sal::shape_volume_ray_sample(&shape, self.particle_radius())
            .unwrap_or_default();
        for p in &mut positions {
            *p += offset;
        }
        self.insert_fluid_raw(positions, density, viscosity)
    }

    fn insert_fluid_raw(
        &mut self,
        positions: Vec<sal::SalvaVec>,
        density: f32,
        viscosity: f32,
    ) -> sal::FluidHandle {
        let mut fluid = sal::Fluid::new(
            positions,
            self.particle_radius(),
            density,
            sal::InteractionGroups::all(),
        );
        if viscosity > 0.0 {
            fluid
                .nonpressure_forces
                .push(Box::new(sal::ArtificialViscosity::new(viscosity, 0.0)));
        }
        self.pipeline.liquid_world.add_fluid(fluid)
    }

    pub fn remove_fluid(&mut self, handle: sal::FluidHandle) {
        self.pipeline.liquid_world.remove_fluid(handle);
    }

    pub fn add_particles(
        &mut self,
        handle: sal::FluidHandle,
        positions: &[mq::Vec3],
        velocities: Option<&[mq::Vec3]>,
    ) {
        let Some(fluid) = self.pipeline.liquid_world.fluids_mut().get_mut(handle) else {
            return;
        };
        let pos: Vec<sal::SalvaVec> = positions.iter().copied().map(to_salva).collect();
        let vel: Option<Vec<sal::SalvaVec>> =
            velocities.map(|vs| vs.iter().copied().map(to_salva).collect());
        fluid.add_particles(&pos, vel.as_deref());
    }

    pub fn particle_positions(&self, handle: sal::FluidHandle) -> Option<&[sal::SalvaVec]> {
        self.pipeline
            .liquid_world
            .fluids()
            .get(handle)
            .map(|f| f.positions.as_slice())
    }

    pub fn couple_collider(&mut self, collider_handle: ColliderHandle) {
        let boundary = self
            .pipeline
            .liquid_world
            .add_boundary(sal::Boundary::new(Vec::new(), sal::InteractionGroups::all()));
        if let Some(old_boundary) = self.pipeline.coupling.register_coupling(
            boundary,
            collider_handle,
            sal::ColliderSampling::DynamicContactSampling,
        ) {
            self.pipeline.liquid_world.remove_boundary(old_boundary);
        }
    }

    pub fn decouple_collider(&mut self, collider_handle: ColliderHandle) {
        if let Some(boundary) = self.pipeline.coupling.unregister_coupling(collider_handle) {
            self.pipeline.liquid_world.remove_boundary(boundary);
        }
    }

    pub fn step(&mut self, world: &mut RapierWorld, dt: f32) {
        if dt <= 0.0 {
            return;
        }
        // Matches the world gravity in RapierWorld::step (0.0, -9.81, 0.0).
        let gravity = rapier3d::math::Vec3::new(0.0, -9.81, 0.0);
        self.pipeline
            .step(&gravity, dt, &world.coll, &mut world.rigidBS);
    }
}