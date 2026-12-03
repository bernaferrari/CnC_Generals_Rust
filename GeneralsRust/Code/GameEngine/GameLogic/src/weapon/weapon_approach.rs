//! C++ `Weapon::computeApproachTarget` host adapter (Weapon.cpp:1977-2102).
//!
//! generals-sim owns the deterministic branch/vector arithmetic. This file
//! owns legacy object lookup, terrain clipping, and aircraft destination
//! adjustment at the same branch boundaries as the C++ implementation.

use crate::ai::the_ai;
use crate::common::{Coord3D, KindOf};
use crate::helpers::TheTerrainLogic;
use crate::path::{PATHFIND_CELL_SIZE_F, SURFACE_AIR, SURFACE_GROUND};

use generals_sim::weapon::{
    WeaponApproachBranch, WeaponApproachFacts, WeaponApproachPoint, WeaponApproachTarget,
    evaluate_weapon_approach,
};

use super::helpers::{ObjectId, dual_world_registry_unavailable};
use super::weapon_instance::Weapon;

impl Weapon {
    /// Compute a stand-off / backup goal for attacking `target` or `pos`.
    ///
    /// Returns `true` when the source is already close enough (C++ "we're close enough").
    /// Otherwise writes `approach_target_pos` and returns `false`.
    pub fn compute_approach_target(
        &self,
        source: ObjectId,
        target: Option<ObjectId>,
        pos: Option<&Coord3D>,
        angle_offset: f32,
        approach_target_pos: &mut Coord3D,
    ) -> bool {
        if dual_world_registry_unavailable() {
            *approach_target_pos = Coord3D::new(0.0, 0.0, 0.0);
            return false;
        }

        let Some(source_snap) = object_approach_snap(source) else {
            *approach_target_pos = Coord3D::new(0.0, 0.0, 0.0);
            return false;
        };

        let target_form = if let Some(target_id) = target {
            let Some(target_snap) = object_approach_snap(target_id) else {
                *approach_target_pos = Coord3D::new(0.0, 0.0, 0.0);
                return false;
            };
            WeaponApproachTarget::Object {
                position: legacy_approach_point(&target_snap.pos),
                bounding_radius: target_snap.radius,
            }
        } else if let Some(pos) = pos {
            WeaponApproachTarget::Position(legacy_approach_point(pos))
        } else {
            *approach_target_pos = Coord3D::new(0.0, 0.0, 0.0);
            return false;
        };

        let evaluation = evaluate_weapon_approach(WeaponApproachFacts {
            source_position: legacy_approach_point(&source_snap.pos),
            source_bounding_radius: source_snap.radius,
            source_orientation: source_snap.orientation,
            source_above_terrain: source_snap.above_terrain,
            target: target_form,
            attack_range: self.get_attack_range(source),
            minimum_attack_range: self.template.get_minimum_attack_range(),
            contact_weapon: self.is_contact_weapon(),
            angle_offset,
        });
        *approach_target_pos = legacy_coord_from_approach(evaluation.position);

        match evaluation.branch {
            WeaponApproachBranch::MinimumRangeBackup => {
                clip_to_terrain_extent(approach_target_pos);
                false
            }
            WeaponApproachBranch::CloseEnough => true,
            WeaponApproachBranch::ContactTarget => false,
            WeaponApproachBranch::NormalStandoff => {
                if source_snap.adjusts_destination {
                    let ai_store = the_ai();
                    if let Ok(ai) = ai_store.read() {
                        if let Some(pathfinder) = ai.pathfinder() {
                            if let Ok(pf) = pathfinder.read() {
                                let surfaces = if source_snap.airborne {
                                    SURFACE_AIR
                                } else {
                                    SURFACE_GROUND
                                };
                                let _ = pf.adjust_target_destination_for(
                                    surfaces,
                                    source_snap.is_crusher,
                                    source_snap.radius,
                                    Some(source),
                                    approach_target_pos,
                                    |goal| {
                                        self.is_goal_pos_within_attack_range(
                                            source, goal, target, pos,
                                        )
                                    },
                                );
                            }
                        }
                    }
                }
                false
            }
        }
    }
}

fn legacy_approach_point(pos: &Coord3D) -> WeaponApproachPoint {
    // Legacy GameLogic preserves the C++ coordinate order: x/y are horizontal
    // and z is vertical.
    WeaponApproachPoint::new(pos.x, pos.y, pos.z)
}

fn legacy_coord_from_approach(point: WeaponApproachPoint) -> Coord3D {
    Coord3D::new(point.ground.x, point.ground.y, point.height)
}

struct ApproachSnap {
    pos: Coord3D,
    radius: f32,
    orientation: f32,
    above_terrain: bool,
    airborne: bool,
    adjusts_destination: bool,
    is_crusher: bool,
}

fn object_approach_snap(id: ObjectId) -> Option<ApproachSnap> {
    let arc = crate::helpers::TheGameLogic::find_object_by_id(id)?;
    let guard = arc.read().ok()?;
    let adjusts = guard
        .get_ai()
        .and_then(|ai| {
            ai.lock()
                .ok()
                .map(|ai_guard| ai_guard.is_aircraft_that_adjusts_destination())
        })
        .unwrap_or(false);
    Some(ApproachSnap {
        pos: *guard.get_position(),
        radius: guard.get_geometry_info().get_bounding_circle_radius(),
        orientation: guard.get_orientation(),
        above_terrain: guard.is_above_terrain(),
        airborne: guard.is_airborne_target() || guard.is_kind_of(KindOf::Aircraft),
        adjusts_destination: adjusts,
        is_crusher: guard.get_crusher_level() > 0,
    })
}

fn clip_to_terrain_extent(pos: &mut Coord3D) {
    let Some(terrain) = TheTerrainLogic::get() else {
        return;
    };
    let bounds = terrain.get_extent();
    let pad = PATHFIND_CELL_SIZE_F;
    if pos.x < bounds.lo.x + pad {
        pos.x = bounds.lo.x + pad;
    }
    if pos.y < bounds.lo.y + pad {
        pos.y = bounds.lo.y + pad;
    }
    if pos.x > bounds.hi.x - pad {
        pos.x = bounds.hi.x - pad;
    }
    if pos.y > bounds.hi.y - pad {
        pos.y = bounds.hi.y - pad;
    }
}
