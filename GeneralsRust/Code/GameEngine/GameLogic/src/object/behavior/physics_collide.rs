//! C++ PhysicsBehavior::onCollide (PhysicsUpdate.cpp:1141-1400).
//! Projectile early-out, ground/containment, unmanned steal, crush skip,
//! vehicle-into-building crash weapons, overlap bounce-apart.

use super::physics_crush::check_for_overlap_collision;
use super::{
    FLAG_ALLOW_COLLIDE_FORCE, INVALID_VEL_MAG, PhysicsBehaviorHandle, PhysicsBehaviorModuleData,
    find_object,
};
use crate::common::{
    Coord3D, DisabledType, KindOf, LOGICFRAMES_PER_SECOND, ObjectID, ObjectStatusTypes, Real,
};
use crate::helpers::{TheGameLogic, TheWeaponStore};
use crate::modules::PhysicsBehaviorExt;
use crate::object::Object as GameObject;
use crate::object::behavior::dumb_projectile_behavior::dispatch_dumb_projectile_handle_collision;
use game_engine::common::global_data;

const MIN_STIFF: Real = 0.01;
const MAX_STIFF: Real = 0.99;

struct ContactOverlap {
    delta: Coord3D,
    radius: Real,
    distance: Real,
    overlap: Real,
}

fn contact_overlap(
    owner: &GameObject,
    other: &GameObject,
    airborne: bool,
) -> Option<ContactOverlap> {
    let us = owner.get_geometry_info();
    let them = other.get_geometry_info();
    let mut delta = them.get_center_position(other.get_position())
        - us.get_center_position(owner.get_position());
    let (radius, other_radius, distance_squared) = if airborne {
        (
            us.get_bounding_sphere_radius(),
            them.get_bounding_sphere_radius(),
            delta.x * delta.x + delta.y * delta.y + delta.z * delta.z,
        )
    } else {
        delta.z = 0.0;
        (
            us.get_bounding_circle_radius(),
            them.get_bounding_circle_radius(),
            delta.x * delta.x + delta.y * delta.y,
        )
    };
    let radius_sum = radius + other_radius;
    if distance_squared > radius_sum * radius_sum {
        return None;
    }
    let distance = distance_squared.sqrt();
    Some(ContactOverlap {
        delta,
        radius,
        distance: if distance < 1.0 { 1.0 } else { distance },
        overlap: radius_sum - distance,
    })
}

fn immobile_contact_factor(
    handle: &mut PhysicsBehaviorHandle,
    owner: &GameObject,
    stiffness: Real,
) -> Real {
    let stiffness = stiffness.clamp(MIN_STIFF, MAX_STIFF);
    let mut magnitude = handle.velocity_magnitude();
    let minimum = 1.0 / (LOGICFRAMES_PER_SECOND as Real * 5.0);
    if magnitude < minimum {
        magnitude = minimum;
    }
    -magnitude * handle.mass_with_cargo(Some(owner)) * stiffness
}

/// PhysicsUpdate.cpp:1244–1400 for a grounded, non-crushing actor
/// contacting an immobile actor that has neither Physics nor AI. The caller
/// applies the returned wake after releasing this mounted module.
pub(super) fn ground_obstacle_contact(
    handle: &mut PhysicsBehaviorHandle,
    owner: &GameObject,
    other: &GameObject,
    frame: u32,
    stiffness: Real,
) -> bool {
    // PhysicsUpdate.cpp:1249–1260 lets dead actors bounce off immobile
    // objects. A living AI declines this contact before updating lastCollidee
    // when the obstacle supplies no AI (AIUpdate.cpp:1416–1431).
    if !owner.is_effectively_dead() && owner.get_ai().is_some() {
        return false;
    }
    let Some(ContactOverlap {
        delta, distance, ..
    }) = contact_overlap(owner, other, false)
    else {
        return false;
    };
    handle.state.last_collidee = other.get_id();
    if !handle.state.has_flag(FLAG_ALLOW_COLLIDE_FORCE) {
        return false;
    }
    let factor = immobile_contact_factor(handle, owner, stiffness);
    handle.state.vel = Coord3D::ZERO;
    handle.state.vel_mag = INVALID_VEL_MAG;
    let force = Coord3D::new(
        factor * delta.x / distance,
        factor * delta.y / distance,
        factor * delta.z / distance,
    );
    if !force.is_finite() {
        return false;
    }
    handle.apply_force_with_obj_at(&force, Some(owner), frame, false);
    !handle.state.has_flag(super::FLAG_IS_IN_UPDATE)
}

/// C++ PhysicsBehavior::onCollide.
pub(super) fn on_collide(
    handle: &mut PhysicsBehaviorHandle,
    object_id: ObjectID,
    other_id: ObjectID,
    module_data: &PhysicsBehaviorModuleData,
) {
    // Projectiles always get a chance to handle their own collisions first.
    let other_opt = if other_id == crate::common::INVALID_ID {
        None
    } else {
        Some(other_id)
    };
    if dispatch_dumb_projectile_handle_collision(object_id, other_opt) {
        return;
    }

    let Some(obj_arc) = find_object(object_id) else {
        return;
    };
    let Ok(obj) = obj_arc.try_read() else {
        return;
    };

    let obj_contained_by = obj.get_contained_by();

    // other == null means collide with ground.
    if other_id == crate::common::INVALID_ID {
        if let Some(container_id) = obj_contained_by {
            let pos = *obj.get_position();
            let normal = Coord3D::new(0.0, 0.0, -1.0);
            drop(obj);
            if let Some(container) = find_object(container_id) {
                if let Ok(mut container) = container.try_write() {
                    container.on_collide(None, &pos, &normal);
                }
            }
        }
        return;
    }

    let Some(other_arc) = find_object(other_id) else {
        return;
    };
    let Ok(other) = other_arc.try_read() else {
        return;
    };

    let other_contained_by = other.get_contained_by();
    if other_contained_by == Some(object_id) || obj_contained_by == Some(other_id) {
        return;
    }

    if obj.test_status(ObjectStatusTypes::Parachuting)
        && other.test_status(ObjectStatusTypes::Parachuting)
    {
        return;
    }

    if handle.is_ignoring_collisions_with(other_id) {
        return;
    }

    if let Some(ai) = obj.get_ai() {
        if let Ok(ai) = ai.try_lock() {
            if ai.get_ignored_obstacle_id() == other_id {
                // Infantry walking into an unmanned vehicle: recrew it.
                if obj.is_kind_of(KindOf::Infantry)
                    && other.is_disabled_by_type(DisabledType::DisabledUnmanned)
                {
                    let infantry_name = obj.get_name().clone();
                    let infantry_team = obj.get_team();
                    drop(ai);
                    drop(obj);
                    drop(other);
                    if let Ok(mut other) = other_arc.try_write() {
                        other.clear_disabled(DisabledType::DisabledUnmanned);
                        other.set_captured(true);
                        other.defect(infantry_team, 0);
                    }
                    let _ =
                        crate::scripting::engine::transfer_object_name(&infantry_name, other_id);
                    let _ = TheGameLogic::destroy_object_by_id(object_id);
                }
                return;
            }
        }
    }

    if let Some(ai_other) = other.get_ai() {
        if let Ok(ai_other) = ai_other.try_lock() {
            if ai_other.get_ignored_obstacle_id() == object_id {
                return;
            }
        }
    }
    if let Some(other_physics) = other.get_physics() {
        if let Ok(phys) = other_physics.try_access() {
            if phys.get_ignore_collisions_with() == object_id {
                return;
            }
        }
    } else if !other.is_kind_of(KindOf::Immobile) {
        return;
    }

    // Crush / overlap skip bounce. Need write on crushee for damage.
    drop(other);
    {
        let Ok(mut other) = other_arc.try_write() else {
            return;
        };
        if check_for_overlap_collision(handle, &obj, &mut other) {
            return;
        }
    }
    let Ok(other) = other_arc.try_read() else {
        return;
    };

    let other_immobile = other.is_kind_of(KindOf::Immobile);

    // C++ PhysicsUpdate.cpp:1255-1267 — AI objects move under their own
    // initiative, not by getting bounced. The AI processCollision veto decides
    // blocked/stuck state and may shoo infantry aside; dead/parachuting units
    // colliding with something immobile still bounce.
    if let Some(ai) = obj.get_ai() {
        if !((obj.is_effectively_dead() || obj.test_status(ObjectStatusTypes::Parachuting))
            && other_immobile)
        {
            // C++ grants the force only when processCollision returns true,
            // which is rare. Lock contention denies it, matching that majority.
            let do_force = match ai.try_lock() {
                Ok(mut ai) => ai.process_collision(&obj, &other),
                Err(_) => false,
            };
            if !do_force {
                return;
            }
        }
    }

    let Some(ContactOverlap {
        delta,
        radius: us_radius,
        distance: dist,
        mut overlap,
    }) = contact_overlap(&obj, &other, obj.is_above_terrain())
    else {
        return;
    };

    handle.state.last_collidee = other_id;

    if !handle.state.has_flag(FLAG_ALLOW_COLLIDE_FORCE) {
        return;
    }

    let mut factor;
    if other_immobile && !obj.is_destroyed() {
        if obj.test_status(ObjectStatusTypes::Parachuting) {
            let mut bounce_id = object_id;
            let mut walk = obj.get_contained_by();
            while let Some(container_id) = walk {
                bounce_id = container_id;
                walk = find_object(container_id)
                    .and_then(|c| c.try_read().ok().and_then(|g| g.get_contained_by()));
            }
            let bounce_out = us_radius * 0.1;
            drop(obj);
            drop(other);
            if let Some(bounce_arc) = find_object(bounce_id) {
                if let Ok(mut bounce) = bounce_arc.try_write() {
                    let mut tmp = *bounce.get_position();
                    tmp.x -= bounce_out * delta.x / dist;
                    tmp.y -= bounce_out * delta.y / dist;
                    let _ = bounce.set_position(&tmp);
                    if bounce_id == object_id {
                        // `handle` already is this object's physics mutex.
                        // PhysicsBehaviorExt would lock that same Arc again.
                        crate::modules::PhysicsBehavior::scrub_velocity_2d(handle, 0.0);
                    } else if let Some(phys) = bounce.get_physics() {
                        phys.scrub_velocity_2d(0.0);
                    }
                }
            }
            return;
        }

        let stiffness = global_data::read_safe()
            .map(|data| data.structure_stiffness)
            .unwrap_or(0.5);
        factor = immobile_contact_factor(handle, &obj, stiffness);

        let rubble_h = global_data::read_safe()
            .map(|data| data.default_structure_rubble_height)
            .unwrap_or(1.0);
        if delta.z < 0.0 && obj.get_position().z >= rubble_h {
            if other.is_kind_of(KindOf::Structure) {
                if obj.is_kind_of(KindOf::Vehicle) {
                    fire_crash_weapon(
                        module_data.definition
                            .vehicle_crashes_into_building_weapon_template
                            .as_str(),
                        &obj,
                    );
                }
                drop(obj);
                drop(other);
                let _ = TheGameLogic::destroy_object_by_id(object_id);
                return;
            } else if obj.is_kind_of(KindOf::Vehicle) {
                fire_crash_weapon(
                    module_data.definition
                        .vehicle_crashes_into_non_building_weapon_template
                        .as_str(),
                    &obj,
                );
            }
        }

        handle.state.vel = Coord3D::ZERO;
        handle.state.vel_mag = INVALID_VEL_MAG;
    } else {
        if overlap > 5.0 {
            overlap = 5.0;
        }
        factor = -overlap;
    }

    let force = Coord3D::new(
        factor * delta.x / dist,
        factor * delta.y / dist,
        factor * delta.z / dist,
    );
    if force.x.is_finite() && force.y.is_finite() && force.z.is_finite() {
        handle.apply_force_with_obj(&force, Some(&obj));
    }
}

fn fire_crash_weapon(template_name: &str, source: &GameObject) {
    if template_name.is_empty() {
        return;
    }
    let pos = *source.get_position();
    let _ = TheWeaponStore::create_and_fire_temp_weapon(template_name, source, &pos);
}
