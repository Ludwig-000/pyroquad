use rapier3d::geometry::ColliderHandle;
use slotmap::{SlotMap, new_key_type};

use crate::engine::Objects::ObjectManagement::FluidSim::FluidSimulation;
use crate::engine::Objects::ObjectManagement::ObjectStorage::ObjectStorage;
use crate::engine::Objects::PhysicsWorld::Rapier::RapierWorld;
use crate::py_abstractions::structs::GLAM::Vec3::Vec3 as PyVec3;
use crate::py_abstractions::structs::ThreeDObjects::Fluid::FluidCommand;

new_key_type! { pub struct FluidKey; }


pub struct FluidEngine {
    keymap: SlotMap<FluidKey, usize>,
    storage: Vec<FluidSlot>,
}


struct FluidSlot {
    pub sim: FluidSimulation,
    pub reverse_lookup: FluidKey,
}


impl FluidEngine {

    pub fn new() -> FluidEngine {
        FluidEngine {
            keymap: SlotMap::with_key(),
            storage: Vec::new(),
        }
    }

    pub fn push(&mut self, fluid: FluidSimulation) -> FluidKey {
        let key = self.keymap.insert(self.storage.len());
        self.storage.push(FluidSlot { sim: fluid, reverse_lookup: key });
        key
    }

    pub fn pop(&mut self, key: FluidKey) {
        let slot_1 = self.keymap.remove(key).expect("Fluid Key not found in map");
        let last_idx = self
            .storage
            .len()
            .checked_sub(1)
            .expect("storage is empty despite key existing in map (keymap/storage mismatch)");
        assert!(
            slot_1 <= last_idx,
            "key pointing to invalid index (keymap/storage mismatch)"
        );

        let removed = self.storage.swap_remove(slot_1);
        assert_eq!(
            removed.reverse_lookup, key,
            "removed slot reverse_lookup mismatch (keymap/storage mismatch)"
        );

        if slot_1 != last_idx {
            let moved = &self.storage[slot_1];
            let reverse_lookup_of_swap = self
                .keymap
                .get_mut(moved.reverse_lookup)
                .expect("swapped slot no longer has a key in the map?? wat");
            *reverse_lookup_of_swap = slot_1;
        }
    }

    pub fn get_mut(&mut self, key: FluidKey) -> &mut FluidSimulation {
        let idx = self.keymap.get(key).expect("Fluid Key not found in map");
        let slot = self.storage.get_mut(*idx).expect("key is not valid?? ");
        &mut slot.sim
    }

    pub fn get(&self, key: FluidKey) -> &FluidSimulation {
        let idx = self.keymap.get(key).expect("Fluid Key not found in map");
        let slot = self.storage.get(*idx).expect("key is not valid?? ");
        &slot.sim
    }

    pub fn step_simulations(&mut self, world: &mut RapierWorld, dt: f32) {
        if dt <= 0.0 || self.storage.is_empty() {
            return;
        }
        for slot in &mut self.storage {
            slot.sim.step(world, dt);
        }
    }

    pub fn decouple_collider(&mut self, collider_handle: ColliderHandle) {
        for slot in &mut self.storage {
            slot.sim.decouple_collider(collider_handle);
        }
    }

    pub fn apply_command(
        &mut self,
        key: FluidKey,
        cmd: FluidCommand,
        object_storage: &ObjectStorage,
    ) {
        match cmd {
            FluidCommand::GetParticleRadius { sender } => {
                let _ = sender.send(self.get(key).particle_radius());
            }
            FluidCommand::AddFluid {
                positions,
                density,
                viscosity,
                sender,
            } => {
                let handle = self.get_mut(key).add_fluid(&positions, density, viscosity);
                let _ = sender.send(handle);
            }
            FluidCommand::AddFluidBox {
                center,
                size,
                density,
                viscosity,
                sender,
            } => {
                let handle = self.get_mut(key).add_fluid_box(center, size, density, viscosity);
                let _ = sender.send(handle);
            }
            FluidCommand::RemoveFluid { handle } => {
                self.get_mut(key).remove_fluid(handle);
            }
            FluidCommand::AddParticles {
                handle,
                positions,
                velocities,
            } => {
                self.get_mut(key)
                    .add_particles(handle, &positions, velocities.as_deref());
            }
            FluidCommand::GetParticlePositions { handle, sender } => {
                let positions = self.get(key).particle_positions(handle).map(|ps| {
                    ps.iter()
                        .map(|p| PyVec3::const_new(p.x, p.y, p.z))
                        .collect()
                });
                let _ = sender.send(positions);
            }
            FluidCommand::CoupleObject { obj_key } => {
                if let Some(handle) = object_storage.get_handle(obj_key) {
                    self.get_mut(key).couple_collider(handle.collider_handle);
                }
            }
            FluidCommand::DecoupleObject { obj_key } => {
                if let Some(handle) = object_storage.get_handle(obj_key) {
                    self.get_mut(key).decouple_collider(handle.collider_handle);
                }
            }
        }
    }
}