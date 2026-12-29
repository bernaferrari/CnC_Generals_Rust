//! Receiving catalog, actor damage, and terrain callbacks for projectile flight.

use crate::game_logic::ObjectId;
use crate::game_logic::object::Object;
use glam::Vec3;

pub use generals_sim::combat::projectile_flight::{
    DumbProjectileFlight as HostDumbProjectileFlight, MissileFlight as HostMissileFlight,
    MissilePhase as HostMissilePhase, ProjectileFlight as HostProjectileFlight,
    ProjectileFlightState as HostProjectileRuntime, adjust_flight_path_end, build_dumb_bezier_path,
    missile_inside_lock_distance, missile_lock_distance,
};
pub(crate) use generals_sim::combat::projectile_flight::{parse_dumb_flight, parse_missile_flight};

const BRIDGE_DECK_FUDGE: f32 = 2.0;
const LAYER_GROUND: u8 = 1;

/// Resolve authored flight/warhead fields from the same Object INI store as
/// `HostProjectileLifecycle`.
#[cfg(test)]
pub(in crate::game_logic) fn host_projectile_flight_for_object_name(
    definitions: &crate::game_logic::projectile_definitions::ProjectileDefinitions,
    name: &str,
) -> Option<HostProjectileFlight> {
    definitions
        .get(name.trim())
        .map(|profile| profile.flight.clone())
}

/// C++ DumbProjectileBehavior.cpp:458-494 / MissileAIUpdate.cpp:316-350 victim
/// selection snapshot. The owned impact path defers execution so each victim
/// enters the real Object::kill pipeline with launcher scoreTheKill in front.
pub(crate) struct GarrisonHitKillPlan {
    pub container_id: ObjectId,
    pub launcher_id: ObjectId,
    /// ContainedItemsList order at contact; eligibility is re-checked per
    /// victim at execution time exactly like the retail loop.
    pub occupants: Vec<ObjectId>,
    pub kill_count: usize,
    pub required: Vec<crate::game_logic::KindOf>,
    pub forbidden: Vec<crate::game_logic::KindOf>,
    pub fx_name: String,
    /// DumbProjectileBehavior.cpp:488 records the academy stat;
    /// MissileAIUpdate.cpp:341-349 deliberately does not.
    pub dumb_flavor: bool,
}

impl GarrisonHitKillPlan {
    /// C++ `!thingToKill->isEffectivelyDead() && thingToKill->isKindOfMulti(...)`.
    /// BitFlags.h:223-237 testSetAndClear is ALL-required + NO-forbidden.
    pub(crate) fn admits(&self, occupant: &Object) -> bool {
        !occupant.status.effectively_dead
            && self.required.iter().copied().all(|kind| occupant.is_kind_of(kind))
            && self
                .forbidden
                .iter()
                .copied()
                .all(|kind| !occupant.is_kind_of(kind))
    }
}

/// C++ projectileHandleCollision admission (DumbProjectileBehavior.cpp:458-467,
/// MissileAIUpdate.cpp:316-325): authored count > 0, a garrisonable contain with
/// occupants, not immune to clear-building attacks. Retail does not test the
/// container's own health here. Returns None when no occupant can die, because
/// numKilled == 0 falls through to the normal detonation.
pub(crate) fn plan_garrison_hit_kill(
    objects: &crate::game_logic::HostObjectStore,
    container_id: ObjectId,
    launcher_id: ObjectId,
    flight: &HostProjectileFlight,
) -> Option<GarrisonHitKillPlan> {
    let count = flight.garrison_hit_kill_count();
    if count <= 0 {
        return None;
    }
    let container = objects.get(&container_id)?;
    if !container.is_garrison_contain() || container.is_immune_to_clear_building_attacks() {
        return None;
    }
    let occupants = container.contained_units();
    if occupants.is_empty() {
        return None;
    }
    let plan = GarrisonHitKillPlan {
        container_id,
        launcher_id,
        occupants,
        kill_count: count as usize,
        required: flight.garrison_required().to_vec(),
        forbidden: flight.garrison_forbidden().to_vec(),
        fx_name: flight.garrison_hit_kill_fx().to_string(),
        dumb_flavor: matches!(flight, HostProjectileFlight::Dumb(_)),
    };
    let any_victim = plan
        .occupants
        .iter()
        .filter_map(|id| objects.get(id))
        .any(|occupant| plan.admits(occupant));
    any_victim.then_some(plan)
}

/// Standalone fixture path for the same collision admission. The owned
/// production path defers into the real kill pipeline instead; this immediate
/// form only serves low-level combat fixtures without a GameLogic owner.
pub fn apply_garrison_hit_kill(
    objects: &mut crate::game_logic::HostObjectStore,
    container_id: ObjectId,
    launcher_id: ObjectId,
    flight: &HostProjectileFlight,
    ownership_events: &mut crate::game_logic::host_owner_log::OwnershipEvents,
) -> Option<Vec3> {
    let plan = plan_garrison_hit_kill(objects, container_id, launcher_id, flight)?;
    let mut killed = Vec::new();
    for occupant_id in plan.occupants.iter().copied() {
        if killed.len() >= plan.kill_count {
            break;
        }
        let Some(occupant) = objects.get_mut(&occupant_id) else {
            continue;
        };
        if !plan.admits(occupant) {
            continue;
        }
        occupant.internal_change_health(-occupant.active_body_ledger.health.current);
        occupant.status.destroyed = true;
        occupant.status.effectively_dead = true;
        killed.push(occupant_id);
    }
    if killed.is_empty() {
        return None;
    }
    if let Some(container) = objects.get_mut(&container_id) {
        for occupant_id in killed {
            let _ = container.remove_occupant(occupant_id, ownership_events);
        }
        return Some(container.get_position());
    }
    None
}

/// C++ getHighestLayerForDestination + GROUND transition while still over the
/// previous layer's XY. Armed missiles and all dumb projectiles detonate.
pub(crate) fn bridge_deck_detonate_pose(
    terrain: &crate::game_logic::game_logic::FlightTerrainView<'_>,
    pos: Vec3,
    old_layer: u8,
    armed: bool,
) -> (Vec3, u8) {
    let ground = terrain.raw_ground(pos, 0.0);
    let new_layer = terrain.highest_layer(pos, ground, false);
    if !armed || old_layer == LAYER_GROUND || new_layer != LAYER_GROUND {
        return (pos, new_layer);
    }
    let mut test = pos;
    test.y = 9999.0;
    let test_layer = terrain.highest_layer(test, ground, false);
    if test_layer != old_layer {
        return (pos, new_layer);
    }
    let height = terrain
        .grid
        .layer_height_unclipped(test, test_layer, ground)
        + BRIDGE_DECK_FUDGE;
    let mut snapped = pos;
    snapped.y = height;
    (snapped, new_layer)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missile_phase_retains_discriminants_in_standard_save_codec() {
        // The save codec uses bincode 2 standard varints. These four variant
        // indices each occupy one byte regardless of Rust's enum layout.
        for (phase, encoded) in [
            (HostMissilePhase::Launch, 0_u8),
            (HostMissilePhase::Attack, 1_u8),
            (HostMissilePhase::Kill, 2_u8),
            (HostMissilePhase::Detonated, 3_u8),
        ] {
            let bytes = generals_save::codec::encode(&phase).unwrap();
            assert_eq!(bytes, [encoded]);
            assert_eq!(
                generals_save::codec::decode_exact::<HostMissilePhase>(&bytes).unwrap(),
                phase
            );
        }
    }

    #[test]
    fn bezier_clears_intervening_ridge() {
        let flight = HostDumbProjectileFlight {
            first_height: 50.0,
            second_height: 150.0,
            first_percent_indent: 0.2,
            second_percent_indent: 0.9,
            ..HostDumbProjectileFlight::default()
        };
        let start = Vec3::new(0.0, 10.0, 0.0);
        let end = Vec3::new(100.0, 10.0, 0.0);
        let (path, segs) = build_dumb_bezier_path(start, end, &flight, 250.0, 0, 0.0);
        assert!(segs > 1);
        assert!(path.len() > 1);
        let mid = path[path.len() / 2];
        assert!(
            mid.y > start.y + 40.0,
            "terrain-clearing arc must rise by FirstHeight, got {}",
            mid.y
        );
    }

    #[test]
    fn lock_distance_halves_for_ground_shots() {
        assert!((missile_lock_distance(75.0, true) - 75.0).abs() < f32::EPSILON);
        assert!((missile_lock_distance(75.0, false) - 37.5).abs() < f32::EPSILON);
        assert!(missile_inside_lock_distance(
            Vec3::ZERO,
            Vec3::new(30.0, 0.0, 0.0),
            75.0,
            false
        ));
        assert!(!missile_inside_lock_distance(
            Vec3::ZERO,
            Vec3::new(40.0, 0.0, 0.0),
            75.0,
            false
        ));
    }

    #[test]
    fn flight_path_adjust_clamps_end_point() {
        let flight = HostDumbProjectileFlight {
            flight_path_adjust_per_frame: 5.0,
            first_height: 10.0,
            second_height: 10.0,
            first_percent_indent: 0.5,
            second_percent_indent: 0.5,
            ..HostDumbProjectileFlight::default()
        };
        let mut runtime = HostProjectileRuntime {
            path_start: Vec3::ZERO,
            path_end: Vec3::new(100.0, 0.0, 0.0),
            path_speed_per_frame: 10.0,
            path_segments: 8,
            ..HostProjectileRuntime::default()
        };
        assert!(adjust_flight_path_end(
            &mut runtime,
            &flight,
            Vec3::new(130.0, 0.0, 0.0),
            |_, _| Some(0.0)
        ));
        assert!((runtime.path_end.x - 105.0).abs() < 0.01);
        assert!(!runtime.path.is_empty());
    }

    #[test]
    fn receiving_fixture_flashbang_and_patriot_flight_fields_parse() {
        match host_projectile_flight_for_object_name(
            &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
            "RangerFlashBangGrenade",
        ) {
            Some(HostProjectileFlight::Dumb(dumb)) => {
                assert!(dumb.first_height >= 0.0);
                assert!(dumb.second_height >= dumb.first_height || dumb.second_height >= 0.0);
            }
            other => panic!("expected DumbProjectile flight, got {other:?}"),
        }
        match host_projectile_flight_for_object_name(
            &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
            "PatriotMissile",
        ) {
            Some(HostProjectileFlight::Missile(missile)) => {
                assert!(missile.lock_distance > 0.0);
                // Parsed even when empty; NONE is filtered to "".
                assert!(!missile.ignition_fx.eq_ignore_ascii_case("none"));
            }
            other => panic!("expected Missile flight, got {other:?}"),
        }
        for name in ["TomahawkMissile", "PatriotMissile", "StingerMissile"] {
            if let Some(HostProjectileFlight::Missile(missile)) =
                host_projectile_flight_for_object_name(
                    &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
                    name,
                )
            {
                assert!(
                    !missile.ignition_fx.eq_ignore_ascii_case("none"),
                    "{name} IgnitionFX must not stay as NONE"
                );
            }
        }
    }
}
