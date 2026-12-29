use generals_game_domain::math::PortableMath as _;
use super::super::super::*;
use crate::assets::pristine_bones::PristineBoneAssets;
use crate::game_logic::host_enum_table_residual::{
    MC_BIT_DAMAGED, MC_BIT_REALLYDAMAGED, MC_BIT_RUBBLE, garrisoned_model_bit,
    special_damaged_model_bit,
};

pub(super) const MAX_GARRISON_FIRE_POINTS: usize = 40;
/// C++ `HelixContain::redeployOccupants` (`HelixContain.cpp:115`) `firePos.z += 8`.
/// Leftover `helix_contain.rs` already matches. Host Y-up maps C++ Z → Y.
pub(super) const HELIX_OCCUPANT_FIRE_HEIGHT: f32 = 8.0;

pub(super) fn garrison_condition_index(
    state: generals_sim::object::BodyDamageType,
) -> u8 {
    use generals_sim::object::BodyDamageType;
    match state {
        BodyDamageType::Damaged => 1,
        BodyDamageType::ReallyDamaged | BodyDamageType::Rubble => 2,
        _ => 0,
    }
}

pub(super) fn garrison_points_for_condition<'a>(
    bd: &'a crate::game_logic::BuildingData,
    idx: u8,
) -> &'a [glam::Vec3] {
    match idx {
        1 if !bd.garrison_fire_points_damaged.is_empty() => &bd.garrison_fire_points_damaged,
        2 if !bd.garrison_fire_points_really_damaged.is_empty() => {
            &bd.garrison_fire_points_really_damaged
        }
        _ => &bd.garrison_fire_points,
    }
}

fn garrison_damage_bits() -> u128 {
    (1 << MC_BIT_DAMAGED)
        | (1 << MC_BIT_REALLYDAMAGED)
        | (1 << MC_BIT_RUBBLE)
        | (1 << special_damaged_model_bit())
}

impl GameLogic {
    /// GarrisonContain.cpp:1282–1382 queries garrisoned art in each damage
    /// state, preserving the other conditions of the receiving Drawable.
    pub(super) fn load_garrison_condition_bone_sets(
        &self,
        container: &Object,
        assets: Option<&dyn PristineBoneAssets>,
    ) -> Option<[Vec<Vec3>; 3]> {
        let points = |damage: u128| self.optional_pristine_world_bone_positions(
            container,
            assets,
            "FIREPOINT",
            1,
            MAX_GARRISON_FIRE_POINTS,
            (garrison_damage_bits(), (1u128 << garrisoned_model_bit()) | damage),
        );
        Some([points(0)?, points(1 << MC_BIT_DAMAGED)?, points(1 << MC_BIT_REALLYDAMAGED)?])
    }

    /// GarrisonContain.cpp:1958–2015 shares pristine garrisoned STATION
    /// locations across all damage states of a non-enclosing container.
    pub(super) fn load_garrison_stations(
        &self,
        container: &Object,
        assets: Option<&dyn PristineBoneAssets>,
        max: usize,
    ) -> Option<Vec<Vec3>> {
        self.optional_pristine_world_bone_positions(
            container, assets, "STATION", 1, max,
            (garrison_damage_bits(), 1 << garrisoned_model_bit()),
        )
    }

    pub(super) fn transport_passenger_fire_origin(
        &self,
        container: &Object,
        passenger_index: usize,
        assets: Option<&dyn PristineBoneAssets>,
    ) -> Vec3 {
        let origin = container.get_position();
        // C++ HelixContain::redeployOccupants moves every rider to hull +8 Y.
        if container.transit.passengers.is_helix_transport {
            return origin + Vec3::Y * HELIX_OCCUPANT_FIRE_HEIGHT;
        }
        let Some(bones) = self.optional_pristine_world_bone_positions(
            container, assets, "FIREPOINT", 1, MAX_GARRISON_FIRE_POINTS, (0, 0),
        ) else {
            return origin;
        };
        if bones.is_empty() {
            origin
        } else {
            bones[passenger_index % bones.len()]
        }
    }

    pub(in crate::game_logic) fn open_contain_exit_path(
        &self,
        container: &Object,
        cursor: generals_sim::containment_exit::ExitPathCursor,
        number_exits: i32,
        assets: Option<&dyn PristineBoneAssets>,
    ) -> (Vec3, Vec3, generals_sim::containment_exit::ExitPathCursor) {
        let origin = container.get_position();
        let Some(path) = cursor.select(number_exits) else {
            // OpenContain.cpp: a container with no paths skips the door walk.
            return (origin, origin, cursor);
        };
        let geom = *container.geometry_info();
        let major = if geom.authored {
            geom.major_radius.max(8.0)
        } else {
            20.0
        };
        let (sin, cos) = container.get_orientation().p_sin_cos();
        let fallback_end = origin + Vec3::new(major * cos, 0.0, major * sin);
        let (start_bone, end_bone) = path.bone_names();
        let start = self.optional_pristine_world_bone_position(container, assets, &start_bone)
            .unwrap_or(origin);
        let end = self.optional_pristine_world_bone_position(container, assets, &end_bone)
            .unwrap_or(fallback_end);
        (start, end, path.next)
    }
}

pub(super) fn closest_free_garrison_point(
    points: &[glam::Vec3],
    occupied: &[Option<ObjectId>],
    occupant_id: ObjectId,
    target: glam::Vec3,
    fallback: glam::Vec3,
) -> (usize, glam::Vec3) {
    if points.is_empty() {
        return (0, fallback);
    }
    let mut best_i = 0;
    let mut best_d = f32::MAX;
    let mut best = points[0];
    for (i, p) in points.iter().enumerate() {
        let taken = occupied.get(i).and_then(|id| *id);
        if taken.is_some() && taken != Some(occupant_id) {
            continue;
        }
        let d = (*p - target).length_squared();
        if d < best_d {
            best_d = d;
            best_i = i;
            best = *p;
        }
    }
    (best_i, best)
}

pub(super) fn garrison_occupant_fire_point(
    container: &Object,
    occupant_id: ObjectId,
    target_pos: glam::Vec3,
) -> (usize, glam::Vec3) {
    let fallback = container.get_position();
    let Some(bd) = container.work.building_data.as_ref() else {
        return (0, fallback);
    };
    // C++ WeaponSet.cpp:632-633 / GarrisonContain.cpp:662-663:
    // non-enclosing Fire Base does not use FIREPOINTs. Occupants fire from
    // their pre-assigned STATION bone (not the building center).
    if !container.is_enclosing_garrison_container() {
        return station_occupant_fire_point(bd, occupant_id, fallback);
    }
    let idx = garrison_condition_index(container.active_body_ledger.body_damage_state);
    closest_free_garrison_point(
        garrison_points_for_condition(bd, idx),
        &bd.garrison_point_occupant,
        occupant_id,
        target_pos,
        fallback,
    )
}

/// C++ `Weapon::getDamageType() == DAMAGE_POISON` (Toxin / Anthrax).
pub(super) fn occupant_weapon_is_poison(
    obj: &Object,
    slot: u8,
    catalog: Option<&generals_sim::weapon::WeaponCatalog>,
) -> bool {
    let Some(name) = obj.weapon_name_for_slot(slot) else {
        return false;
    };
    if let Some(rule) = obj.borrow_selected_native_weapon_rule(slot)
        .or_else(|| catalog.and_then(|catalog| catalog.get_by_name(name)))
    {
        return crate::game_logic::host_poisoned_behavior::is_poison_damage_type(
            generals_sim::damage::CombatDamage::from_store(rule.damage_type),
        );
    }
    // Detached fixtures name their weapon without a receiving definition.
    let n = name.to_ascii_lowercase();
    n.contains("toxin") || n.contains("anthrax") || n.contains("poison")
}

/// C++ `positionObjectsAtStationGarrisonPoints` / `pickAStationForMe`.
pub(super) fn station_occupant_fire_point(
    bd: &crate::game_logic::BuildingData,
    occupant_id: ObjectId,
    fallback: glam::Vec3,
) -> (usize, glam::Vec3) {
    if bd.garrison_station_points.is_empty() {
        return (0, fallback);
    }
    for (i, slot) in bd.garrison_point_occupant.iter().enumerate() {
        if *slot == Some(occupant_id) {
            if let Some(&pos) = bd.garrison_station_points.get(i) {
                return (i, pos);
            }
        }
    }
    for (i, pos) in bd.garrison_station_points.iter().enumerate() {
        let taken = bd.garrison_point_occupant.get(i).and_then(|id| *id);
        if taken.is_none() {
            return (i, *pos);
        }
    }
    (0, bd.garrison_station_points[0])
}
