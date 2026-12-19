use crate::engine::Objects::ObjectManagement::{ ObjectStorage::ObjectStorage};
use crate::engine::Objects::ObjectManagement::ObjectStorage::*;
use macroquad::prelude as mq;

fn rotation_changed(euler: mq::Vec3, rb_rot: rapier3d::glamx::Quat) -> bool {
    let cur = rapier3d::glamx::Quat::from_euler(
        rapier3d::glamx::EulerRot::XYZ,
        euler.x,
        euler.y,
        euler.z,
    );
    let aligned = if cur.dot(rb_rot) < 0.0 { -rb_rot } else { rb_rot };
    !cur.abs_diff_eq(aligned, 1e-5)
}

/// idk make this unsafe threaded at some point.
/// this function takes a considerable ammount of time to run, when working with many objects.
pub fn sync_transforms_inner(storage : &mut ObjectStorage) {
    use crate::engine::Objects::PhysicsWorld::Rapier::*;
    let objects_ptr = storage as *mut ObjectStorage;
    use rapier3d::glamx::EulerRot;


    for (_, rb) in storage.physics_world.rigidBS.iter() {
        if !rb.is_dynamic() || rb.is_sleeping() { continue; }
        
        let key = u128_to_key(rb.user_data);

        let r_pos = rb.translation();
        let pos = mq::Vec3::new(r_pos.x, r_pos.y, r_pos.z);
        let rb_rot = *rb.rotation();
        let (rx, ry, rz) = rb_rot.to_euler(EulerRot::XYZ);
        let rot = mq::Vec3::new(rx, ry, rz);

        unsafe {
            let item  = (*objects_ptr).get_mut(key);
            match item{
                Object::Cube(cube)=> {
                    if rotation_changed(cube.rotation, rb_rot) {
                        cube.mesh.recalculate_rot(cube.position, cube.rotation, rot);
                        cube.rotation = rot;
                    }
                    if cube.position != pos {
                        cube.mesh.recalculate_pos(cube.position, pos);
                        cube.position = pos;
                    }

                }
                Object::Sphere(sphere)=>{
                    if rotation_changed(sphere.rotation, rb_rot) {
                        sphere.mesh.recalculate_rot(sphere.position, sphere.rotation, rot);
                        sphere.rotation = rot;
                    }
                    if sphere.position != pos {
                        sphere.mesh.recalculate_pos(sphere.position, pos);
                        sphere.position = pos;
                    }
                }
                Object::Mesh(mesh)=> {
                    if rotation_changed(mesh.rotation, rb_rot) {
                        mesh.recalculate_rot(mesh.position, mesh.rotation, rot);
                        mesh.rotation = rot;
                    }
                    if mesh.position != pos {
                        mesh.recalculate_pos(mesh.position, pos);
                        mesh.position = pos;
                    }
                }
                Object::Pill(pill)=> {
                    if rotation_changed(pill.rotation, rb_rot) {
                        pill.mesh.recalculate_rot(pill.position, pill.rotation, rot);
                        pill.rotation = rot;
                    }
                    if pill.position != pos {
                        pill.mesh.recalculate_pos(pill.position, pos);
                        pill.position = pos;
                    }
                }
                Object::Cylinder(cylinder)=> {
                    if rotation_changed(cylinder.rotation, rb_rot) {
                        cylinder.mesh.recalculate_rot(cylinder.position, cylinder.rotation, rot);
                        cylinder.rotation = rot;
                    }
                    if cylinder.position != pos {
                        cylinder.mesh.recalculate_pos(cylinder.position, pos);
                        cylinder.position = pos;
                    }
                }
            }
            
        }
    }
}