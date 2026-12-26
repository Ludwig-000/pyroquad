use macroquad::prelude as mq;
use rapier3d::dynamics::{RigidBody, RigidBodyHandle};
use rapier3d::geometry::{Aabb, Ball, ColliderSet, Cylinder};
use rapier3d::glamx::Quat;
use rapier3d::math::{self as rap, Pose};
use rapier3d::parry::query::DefaultQueryDispatcher;
use rapier3d::pipeline::QueryFilter;
use slotmap::{SlotMap, new_key_type};

use crate::engine::Objects::{
    PhysicsWorld::Rapier::RapierWorld,
};
use crate::py_abstractions::structs::GLAM::Vec3::Vec3 as PyVec3;
use crate::py_abstractions::structs::ThreeDObjects::ForceField::{Falloff, FieldBounds, FFieldType};

new_key_type! { pub struct ForceKey; }


/// for all force-related shenanigans
pub struct ForceEngine {
    keymap: SlotMap<ForceKey, usize>,
    storage: Vec<ForceSlot>,
    /// Reusable buffer for BVH query results so `apply_forces` does zero allocations per frame.
    scratch_handles: Vec<RigidBodyHandle>,
}


#[derive(Clone, Copy)]
struct ForceSlot {
    pub force: FFieldType,
    pub reverse_lookup: ForceKey,
}


#[inline(always)]
fn to_rap(v: PyVec3) -> rap::Vec3 {
    rap::Vec3::new(v.x, v.y, v.z)
}

#[inline(always)]
fn quat_from_y_to(axis: rap::Vec3) -> Quat {
    let dot = axis.y;
    if dot > 0.9999 {
        Quat::IDENTITY
    } else if dot < -0.9999 {
        Quat::from_axis_angle(rap::Vec3::X, std::f32::consts::PI)
    } else {
        Quat::from_rotation_arc(rap::Vec3::Y, axis)
    }
}

/// Checks whether a world-space point lies horizontally (and above bottom) inside `bounds`.
/// Used by buoyancy octant sampling so parts overhanging a pool edge don't get lift.
#[inline(always)]
fn point_in_water_bounds(p: rap::Vec3, bounds: &FieldBounds) -> bool {
    match *bounds {
        FieldBounds::Global() => true,
        FieldBounds::Box { center, size } => {
            let hx = size.x * 0.5;
            let hy = size.y * 0.5;
            let hz = size.z * 0.5;
            (p.x - center.x).abs() <= hx
                && (p.z - center.z).abs() <= hz
                && p.y >= center.y - hy
        }
        FieldBounds::Sphere { center, radius } => {
            let d = p - to_rap(center);
            d.length_squared() <= radius * radius
        }
        FieldBounds::Cylinder { center, radius, height } => {
            let dx = p.x - center.x;
            let dz = p.z - center.z;
            dx * dx + dz * dz <= radius * radius && p.y >= center.y - height * 0.5
        }
    }
}

/// Visits every dynamic rigid body overlapping `bounds`.
/// Uses a direct `rigidBS` loop for `Global`, and Rapier's `BroadPhaseBvh` for bounded regions.
#[inline(always)]
fn for_each_dynamic_in_bounds<F>(
    world: &mut RapierWorld,
    bounds: &FieldBounds,
    scratch: &mut Vec<RigidBodyHandle>,
    mut f: F,
) where
    F: FnMut(&mut RigidBody, &ColliderSet),
{
    match *bounds {
        FieldBounds::Global() => {
            let coll = &world.coll;
            for (_, rb) in world.rigidBS.iter_mut() {
                if rb.is_dynamic() {
                    f(rb, coll);
                }
            }
        }
        FieldBounds::Box { center, size } => {
            scratch.clear();
            let aabb = Aabb::from_half_extents(
                to_rap(center),
                rap::Vec3::new(size.x * 0.5, size.y * 0.5, size.z * 0.5),
            );
            let qp = world.bvh.as_query_pipeline(
                &DefaultQueryDispatcher,
                &world.rigidBS,
                &world.coll,
                QueryFilter::only_dynamic(),
            );
            scratch.extend(
                qp.intersect_aabb_conservative(aabb)
                    .filter_map(|(_, collider)| collider.parent()),
            );

            let coll = &world.coll;
            for &handle in scratch.iter() {
                if let Some(rb) = world.rigidBS.get_mut(handle) {
                    f(rb, coll);
                }
            }
        }
        FieldBounds::Sphere { center, radius } => {
            if radius <= 0.0 {
                return;
            }
            scratch.clear();
            let shape = Ball::new(radius);
            let pose = Pose::from_translation(to_rap(center));
            let qp = world.bvh.as_query_pipeline(
                &DefaultQueryDispatcher,
                &world.rigidBS,
                &world.coll,
                QueryFilter::only_dynamic(),
            );
            scratch.extend(
                qp.intersect_shape(pose, &shape)
                    .filter_map(|(_, collider)| collider.parent()),
            );

            let coll = &world.coll;
            for &handle in scratch.iter() {
                if let Some(rb) = world.rigidBS.get_mut(handle) {
                    f(rb, coll);
                }
            }
        }
        FieldBounds::Cylinder { center, radius, height } => {
            if radius <= 0.0 || height <= 0.0 {
                return;
            }
            scratch.clear();
            let shape = Cylinder::new(height * 0.5, radius);
            let pose = Pose::from_translation(to_rap(center));
            let qp = world.bvh.as_query_pipeline(
                &DefaultQueryDispatcher,
                &world.rigidBS,
                &world.coll,
                QueryFilter::only_dynamic(),
            );
            scratch.extend(
                qp.intersect_shape(pose, &shape)
                    .filter_map(|(_, collider)| collider.parent()),
            );

            let coll = &world.coll;
            for &handle in scratch.iter() {
                if let Some(rb) = world.rigidBS.get_mut(handle) {
                    f(rb, coll);
                }
            }
        }
    }
}


impl ForceEngine {

    pub fn new() -> ForceEngine {
        ForceEngine {
            keymap: SlotMap::with_key(),
            storage: Vec::new(),
            scratch_handles: Vec::new(),
        }
    }

    pub fn push(&mut self, force: FFieldType) -> ForceKey {
        let key = self.keymap.insert(self.storage.len());
        self.storage.push(ForceSlot { force, reverse_lookup: key });
        key
    }

    pub fn pop(&mut self, key: ForceKey) {
        let slot_1 = self.keymap.remove(key).expect("Force Key not found in map");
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

    pub fn get_mut<'a>(&'a mut self, key: ForceKey) -> &'a mut FFieldType {
        let idx = self.keymap.get(key).expect("Force Key not found in map");
        let slot = self.storage.get_mut(*idx).expect("key is not valid?? ");
        &mut slot.force
    }

    pub fn get(&self, key: ForceKey) -> &FFieldType {
        let idx = self.keymap.get(key).expect("Force Key not found in map");
        let slot = self.storage.get(*idx).expect("key is not valid?? ");
        &slot.force
    }

    pub fn apply_forces(&mut self, world: &mut RapierWorld, dt: f32) {
        if dt <= 0.0 || self.storage.is_empty() {
            return;
        }

        // Matches the world gravity in RapierWorld::step (0.0, -9.81, 0.0).
        const GRAVITY_UP: rap::Vec3 = rap::Vec3::new(0.0, 9.81, 0.0);

        for i in 0..self.storage.len() {
            let force = self.storage[i].force;

            match force {
                FFieldType::Directional { direction, strength, ignore_mass, bounds } => {
                    let dir = to_rap(direction).normalize_or_zero();
                    if dir == rap::Vec3::ZERO || strength == 0.0 {
                        continue;
                    }
                    let base_impulse = dir * (strength * dt);

                    for_each_dynamic_in_bounds(world, &bounds, &mut self.scratch_handles, |rb, _| {
                        let impulse = if ignore_mass {
                            base_impulse * rb.mass()
                        } else {
                            base_impulse
                        };
                        rb.apply_impulse(impulse, true);
                    });
                }

                FFieldType::Radial {
                    position,
                    strength,
                    falloff,
                    min_distance,
                    max_distance,
                    ignore_mass,
                } => {
                    if strength == 0.0 {
                        continue;
                    }
                    let center = to_rap(position);
                    let min_d = min_distance.max(1e-4);
                    let max_d_sq = max_distance.map(|r| r * r);
                    let bounds = match max_distance {
                        Some(radius) => FieldBounds::Sphere { center: position, radius },
                        None => FieldBounds::Global(),
                    };

                    for_each_dynamic_in_bounds(world, &bounds, &mut self.scratch_handles, |rb, _| {
                        let offset = rb.translation() - center;
                        let dist_sq = offset.length_squared();
                        if dist_sq < 1e-10 {
                            return;
                        }
                        if let Some(max_sq) = max_d_sq
                            && dist_sq > max_sq
                        {
                            return;
                        }

                        let dist = dist_sq.sqrt();
                        let clamped_d = dist.max(min_d);
                        let weight = match falloff {
                            Falloff::Constant => 1.0,
                            Falloff::Linear => match max_distance {
                                Some(max_r) if max_r > 0.0 => (1.0 - dist / max_r).max(0.0),
                                _ => 1.0,
                            },
                            Falloff::Inverse => 1.0 / clamped_d,
                            Falloff::InverseSquare => 1.0 / (clamped_d * clamped_d),
                        };

                        let dir = offset / dist;
                        let mut impulse = dir * (strength * weight * dt);
                        if ignore_mass {
                            impulse *= rb.mass();
                        }
                        rb.apply_impulse(impulse, true);
                    });
                }

                FFieldType::Vortex {
                    position,
                    axis,
                    strength,
                    inward_pull,
                    upward_lift,
                    min_distance,
                    radius,
                    height,
                    ignore_mass,
                } => {
                    if (strength == 0.0 && inward_pull == 0.0 && upward_lift == 0.0) || radius <= 0.0 {
                        continue;
                    }
                    let axis = to_rap(axis).normalize_or_zero();
                    if axis == rap::Vec3::ZERO {
                        continue;
                    }
                    let center = to_rap(position);
                    let min_d = min_distance.max(1e-4);
                    let radius_sq = radius * radius;
                    let half_h = height.map(|h| h * 0.5);

                    let apply_vortex = |rb: &mut RigidBody| {
                        let offset = rb.translation() - center;
                        let axial_dist = offset.dot(axis);
                        if let Some(hh) = half_h
                            && axial_dist.abs() > hh
                        {
                            return;
                        }

                        let radial = offset - axis * axial_dist;
                        let radial_sq = radial.length_squared();
                        if radial_sq > radius_sq {
                            return;
                        }

                        let mut total_force = axis * upward_lift;
                        if radial_sq > 1e-10 {
                            let radial_dist = radial_sq.sqrt();
                            let radial_dir = radial / radial_dist;
                            let tangent = axis.cross(radial_dir);
                            // Smoothly ramp down inside `min_distance` so bodies at the eye don't jitter.
                            let eye_scale = (radial_dist / min_d).min(1.0);
                            total_force += tangent * (strength * eye_scale);
                            total_force -= radial_dir * (inward_pull * eye_scale);
                        }

                        if total_force != rap::Vec3::ZERO {
                            let mut impulse = total_force * dt;
                            if ignore_mass {
                                impulse *= rb.mass();
                            }
                            rb.apply_impulse(impulse, true);
                        }
                    };

                    if let Some(hh) = half_h {
                        if hh <= 0.0 {
                            continue;
                        }
                        self.scratch_handles.clear();
                        let shape = Cylinder::new(hh, radius);
                        let pose = Pose::from_parts(center, quat_from_y_to(axis));
                        let qp = world.bvh.as_query_pipeline(
                            &DefaultQueryDispatcher,
                            &world.rigidBS,
                            &world.coll,
                            QueryFilter::only_dynamic(),
                        );
                        self.scratch_handles.extend(
                            qp.intersect_shape(pose, &shape)
                                .filter_map(|(_, collider)| collider.parent()),
                        );

                        for &handle in self.scratch_handles.iter() {
                            if let Some(rb) = world.rigidBS.get_mut(handle) {
                                apply_vortex(rb);
                            }
                        }
                    } else {
                        for (_, rb) in world.rigidBS.iter_mut() {
                            if rb.is_dynamic() {
                                apply_vortex(rb);
                            }
                        }
                    }
                }

                FFieldType::Drag {
                    linear_drag,
                    angular_drag,
                    flow_velocity,
                    bounds,
                } => {
                    let lin_drag = linear_drag.max(0.0);
                    let ang_drag = angular_drag.max(0.0);
                    if lin_drag == 0.0 && ang_drag == 0.0 {
                        continue;
                    }
                    let flow = to_rap(flow_velocity);
                    let lin_factor = 1.0 / (1.0 + lin_drag * dt);
                    let ang_factor = 1.0 / (1.0 + ang_drag * dt);

                    for_each_dynamic_in_bounds(world, &bounds, &mut self.scratch_handles, |rb, _| {
                        if lin_drag > 0.0 {
                            let linvel = rb.linvel();
                            let rel = linvel - flow;
                            if rel.length_squared() > 1e-10 {
                                rb.set_linvel(flow + rel * lin_factor, true);
                            }
                        }
                        if ang_drag > 0.0 {
                            let angvel = rb.angvel();
                            if angvel.length_squared() > 1e-10 {
                                rb.set_angvel(angvel * ang_factor, true);
                            }
                        }
                    });
                }

                FFieldType::Buoyancy {
                    bounds,
                    surface_y,
                    fluid_density,
                    linear_drag,
                    angular_drag,
                    flow_velocity,
                } => {
                    let lin_drag = linear_drag.max(0.0);
                    let ang_drag = angular_drag.max(0.0);
                    if fluid_density <= 0.0 && lin_drag == 0.0 && ang_drag == 0.0 {
                        continue;
                    }
                    let flow = to_rap(flow_velocity);

                    for_each_dynamic_in_bounds(world, &bounds, &mut self.scratch_handles, |rb, coll_set| {
                        let mut submersion_sum = 0.0_f32;
                        let mut sample_count = 0.0_f32;
                        let grav_scale = rb.gravity_scale();

                        let num_colls = rb.colliders().len();
                        for ci in 0..num_colls {
                            let coll_handle = rb.colliders()[ci];
                            let Some(coll) = coll_set.get(coll_handle) else {
                                continue;
                            };

                            let world_aabb = coll.compute_aabb();
                            if world_aabb.mins.y >= surface_y {
                                continue;
                            }

                            let local_aabb = coll.shape().compute_local_aabb();
                            let min = local_aabb.mins;
                            let max = local_aabb.maxs;
                            let q1 = min + (max - min) * 0.25;
                            let q3 = min + (max - min) * 0.75;
                            let xs = [q1.x, q3.x];
                            let ys = [q1.y, q3.y];
                            let zs = [q1.z, q3.z];

                            let cell_h = ((world_aabb.maxs.y - world_aabb.mins.y) * 0.5).max(1e-4);
                            let octant_vol = coll.volume() * 0.125;
                            let coll_pose = *coll.position();

                            sample_count += 8.0;

                            for &lx in &xs {
                                for &ly in &ys {
                                    for &lz in &zs {
                                        let wp = coll_pose * rap::Vec3::new(lx, ly, lz);
                                        if !point_in_water_bounds(wp, &bounds) {
                                            continue;
                                        }
                                        let s = ((surface_y - wp.y) / cell_h + 0.5).clamp(0.0, 1.0);
                                        if s > 0.0 {
                                            submersion_sum += s;
                                            if fluid_density > 0.0 {
                                                let buoy_impulse = GRAVITY_UP
                                                    * (fluid_density * octant_vol * s * grav_scale * dt);
                                                rb.apply_impulse_at_point(buoy_impulse, wp, true);
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        if submersion_sum > 0.0 {
                            let submersion = submersion_sum / sample_count;
                            if lin_drag > 0.0 {
                                let factor = 1.0 / (1.0 + lin_drag * submersion * dt);
                                let linvel = rb.linvel();
                                let rel = linvel - flow;
                                if rel.length_squared() > 1e-10 {
                                    rb.set_linvel(flow + rel * factor, true);
                                }
                            }
                            if ang_drag > 0.0 {
                                let factor = 1.0 / (1.0 + ang_drag * submersion * dt);
                                let angvel = rb.angvel();
                                if angvel.length_squared() > 1e-10 {
                                    rb.set_angvel(angvel * factor, true);
                                }
                            }
                        }
                    });
                }
            }
        }
    }
}