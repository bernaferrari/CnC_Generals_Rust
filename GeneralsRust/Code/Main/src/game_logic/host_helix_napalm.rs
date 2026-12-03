//! Host integration for Helix firestorm particle and FX updates.

use glam::Vec3;
pub use generals_sim::helix_napalm::*;

/// C++ `isWithinStartAbilityRange` for Helix NapalmBomb (StartAbilityRange 3).
/// Location target has no object radius; uses leftover bounding-sphere 2D.
pub fn helix_napalm_in_start_range(helix_pos: Vec3, helix_radius: f32, target_pos: Vec3) -> bool {
    let edge = crate::game_logic::host_hero_abilities::leftover_bounding_sphere_2d(
        helix_pos,
        helix_radius,
        target_pos,
        0.0,
    );
    crate::game_logic::host_hero_abilities::leftover_within_start_ability_range(
        edge,
        HELIX_NAPALM_START_ABILITY_RANGE,
    )
}

/// Leftover FirestormDynamicGeometryInfoUpdate ParticleSystem/FXList/emission follow.
pub(crate) fn leftover_tick_helix_firestorm_fx(zone: &mut HostHelixFirestormZone, current_frame: u32) {
    use gamelogic::object::behavior::FirestormDynamicGeometryInfoUpdate;
    let data_handle = leftover_firestorm_module_data(zone.black_napalm);
    let data_guard = data_handle.read();
    let data = data_guard.downcast_ref::<gamelogic::object::behavior::FirestormDynamicGeometryInfoUpdateModuleData>()
        .expect("FirestormDynamicGeometryInfoUpdate module data");
    let leftover_pos = leftover_helix_firestorm_coord(zone.position);
    let radius = zone.current_radius(current_frame);
    FirestormDynamicGeometryInfoUpdate::leftover_tick_particle_fx(
        data,
        &leftover_pos,
        &mut zone.leftover_particle_system_ids,
        &mut zone.leftover_effects_fired,
        radius,
    );
}

/// Host Y-up `(x, height, z_ground)` → leftover/C++ Z-up `(x, y_ground, z_height)`.
fn leftover_helix_firestorm_coord(pos: Vec3) -> glam::Vec3 {
    glam::Vec3::new(pos.x, pos.z, pos.y)
}

/// Leftover FirestormSmall / BlackNapalmFirestormSmall module data (RIGHT).
fn leftover_firestorm_module_data(
    black_napalm: bool,
) -> game_engine::common::thing::module::ModuleDataHandle {
    let name = if black_napalm {
        "BlackNapalmFirestormSmall"
    } else {
        "FirestormSmall"
    };
    peel_leftover_firestorm_module_data(name).unwrap_or_else(|| game_engine::common::thing::module::ModuleDataHandle::new(
        gamelogic::object::behavior::FirestormDynamicGeometryInfoUpdateModuleData::default()
    ))
}

fn peel_leftover_firestorm_module_data(
    template_name: &str,
) -> Option<game_engine::common::thing::module::ModuleDataHandle> {
    use gamelogic::object::behavior::{
        FirestormDynamicGeometryInfoUpdateModuleData, MAX_FIRESTORM_SYSTEMS,
    };
    let guard = game_engine::common::thing::thing_factory::try_get_thing_factory()?;
    let factory = guard.as_ref()?;
    let tmpl = factory.find_effective_template(template_name)?;
    for entry in tmpl.get_behavior_module_info().iter() {
        if !entry
            .name
            .as_str()
            .eq_ignore_ascii_case("FirestormDynamicGeometryInfoUpdate")
        {
            continue;
        }
        let module_data = entry.data.read();
        if module_data.downcast_ref::<FirestormDynamicGeometryInfoUpdateModuleData>().is_some() {
            return Some(entry.data.clone());
        }
        let mut data = FirestormDynamicGeometryInfoUpdateModuleData::default();
        let mut any = false;
        if let Some(fx) = module_data.get_ini_field("FXList") {
            let fx = fx.trim();
            if !fx.is_empty() && !fx.eq_ignore_ascii_case("None") {
                data.fx_list = Some(fx.to_string());
                any = true;
            }
        }
        if let Some(z) = module_data.get_ini_field("ParticleOffsetZ") {
            if let Ok(v) = z.trim().parse::<f32>() {
                data.particle_offset_z = v;
                any = true;
            }
        }
        for i in 0..MAX_FIRESTORM_SYSTEMS {
            let key = format!("ParticleSystem{}", i + 1);
            if let Some(raw) = module_data.get_ini_field(&key) {
                let name = raw.trim();
                if !name.is_empty() && !name.eq_ignore_ascii_case("None") {
                    data.particle_systems[i] = Some(name.to_string());
                    any = true;
                }
            }
        }
        if any {
            return Some(game_engine::common::thing::module::ModuleDataHandle::new(data));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{ObjectId, Team};

    #[test]
    fn helix_napalm_caster_name_matrix() {
        assert!(is_helix_napalm_caster("ChinaVehicleHelix"));
        assert!(is_helix_napalm_caster("China_Helix"));
        assert!(is_helix_napalm_caster("Nuke_ChinaVehicleHelix"));
        assert!(is_helix_napalm_caster("TestHelix"));
        assert!(!is_helix_napalm_caster("NapalmBomb"));
        assert!(!is_helix_napalm_caster("BlackNapalmBomb"));
        assert!(!is_helix_napalm_caster("FirestormSmall"));
        assert!(!is_helix_napalm_caster("ChinaTankBattleMaster"));
        assert!(!is_helix_napalm_caster("ChinaHelixGattlingCannon"));
    }

    #[test]
    fn unlock_requires_upgrade_except_test_host() {
        assert!(helix_napalm_unlocked("TestHelix", false));
        assert!(!helix_napalm_unlocked("ChinaVehicleHelix", false));
        assert!(helix_napalm_unlocked("ChinaVehicleHelix", true));
        assert!(!helix_napalm_unlocked("USA_Ranger", true));
    }

    #[test]
    fn blast_damage_rings() {
        assert!((helix_napalm_blast_damage_at(0.0) - HELIX_NAPALM_PRIMARY_DAMAGE).abs() < 0.01);
        assert!((helix_napalm_blast_damage_at(4.0) - HELIX_NAPALM_PRIMARY_DAMAGE).abs() < 0.01);
        assert!((helix_napalm_blast_damage_at(10.0) - HELIX_NAPALM_SECONDARY_DAMAGE).abs() < 0.01);
        assert!(helix_napalm_blast_damage_at(HELIX_NAPALM_SECONDARY_RADIUS + 1.0) <= 0.0);
    }

    #[test]
    fn drop_spawns_firestorm_and_ticks() {
        let mut reg = HostHelixNapalmRegistry::new();
        assert_eq!(reg.drops, 0);
        let id = reg.record_drop_and_spawn_firestorm(
            ObjectId(1),
            Team::China,
            Vec3::new(50.0, 0.0, 0.0),
            0,
            false,
            1,
            75.0,
        );
        assert_eq!(reg.drops, 1);
        assert!(reg.blast_hits >= 1 && reg.blast_damage_dealt > 0.0);
        assert_eq!(reg.active_count(), 1);
        assert_eq!(reg.active_zones()[0].id, id);

        let impact = reg.active_zones()[0].position;
        let objects = vec![
            (ObjectId(1), Vec3::ZERO, Team::China, true),
            (ObjectId(2), impact, Team::GLA, true),
            (ObjectId(3), Vec3::new(0.0, 0.0, 500.0), Team::GLA, true),
        ];
        let plans = reg.plan_due_ticks(0, &objects);
        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].hits.len(), 1);
        assert_eq!(plans[0].hits[0].target_id, ObjectId(2));
        assert!((plans[0].hits[0].damage - HELIX_FIRESTORM_DAMAGE_PER_TICK).abs() < 0.01);

        reg.record_tick_complete(id, HELIX_FIRESTORM_DAMAGE_PER_TICK, 1, 0, 0);
        assert!(reg.zones_spawned >= 1);
        assert!(reg.fire_damage_applications >= 1 && reg.total_fire_damage_applied > 0.0);
    }

    #[test]
    fn black_napalm_uses_higher_firestorm_damage() {
        let mut reg = HostHelixNapalmRegistry::new();
        reg.record_drop_and_spawn_firestorm(ObjectId(1), Team::China, Vec3::ZERO, 0, true, 0, 0.0);
        assert_eq!(reg.black_napalm_drops, 1);
        assert!(
            (reg.active_zones()[0].damage_per_tick - HELIX_FIRESTORM_DAMAGE_UPGRADED).abs() < 0.01
        );
    }

    #[test]
    fn prune_expired_firestorm() {
        let mut reg = HostHelixNapalmRegistry::new();
        reg.record_drop_and_spawn_firestorm(
            ObjectId(1),
            Team::China,
            Vec3::ZERO,
            10,
            false,
            0,
            0.0,
        );
        reg.prune_expired(10 + HELIX_FIRESTORM_DURATION_FRAMES - 1);
        assert_eq!(reg.active_count(), 1);
        reg.prune_expired(10 + HELIX_FIRESTORM_DURATION_FRAMES);
        assert_eq!(reg.active_count(), 0);
        assert_eq!(reg.expirations, 1);
    }


    #[test]
    fn helix_napalm_timing_matrix() {
        assert_eq!(helix_napalm_ms_to_frames(10_000), 300);
        assert_eq!(helix_napalm_ms_to_frames(500), 15);
        assert_eq!(helix_napalm_ms_to_frames(6_000), 180);
        assert_eq!(HELIX_NAPALM_UPGRADE_BUILD_TIME_FRAMES, 600);
        assert_eq!(HELIX_NAPALM_FIRE_OCL, "OCL_FirestormSmall");
        assert_eq!(HELIX_NAPALM_DAMAGE_TYPE, "EXPLOSION");
        assert!((HELIX_NAPALM_START_ABILITY_RANGE - 3.0).abs() < 0.01);
    }

    /// C++ FirestormDynamicGeometryInfoUpdate.cpp:235-237 — objects whose
    /// height is above firestorm.z + MaxHeightForDamage (default 20) take no DoT.
    #[test]
    fn firestorm_skips_objects_above_max_height_for_damage() {
        let mut reg = HostHelixNapalmRegistry::new();
        let impact = Vec3::new(50.0, 0.0, 0.0);
        let _id =
            reg.record_drop_and_spawn_firestorm(ObjectId(1), Team::China, impact, 0, false, 0, 0.0);
        let objects = vec![
            (ObjectId(1), Vec3::ZERO, Team::China, true),
            (ObjectId(2), impact, Team::GLA, true),
            (
                ObjectId(3),
                Vec3::new(
                    impact.x,
                    HELIX_FIRESTORM_MAX_HEIGHT_FOR_DAMAGE + 1.0,
                    impact.z,
                ),
                Team::GLA,
                true,
            ),
            (
                ObjectId(4),
                Vec3::new(impact.x, HELIX_FIRESTORM_MAX_HEIGHT_FOR_DAMAGE, impact.z),
                Team::GLA,
                true,
            ),
        ];
        let plans = reg.plan_due_ticks(0, &objects);
        assert_eq!(plans.len(), 1);
        let mut hits: Vec<_> = plans[0].hits.iter().map(|h| h.target_id).collect();
        hits.sort_by_key(|id| id.0);
        assert_eq!(
            hits,
            vec![ObjectId(2), ObjectId(4)],
            "aircraft above MaxHeightForDamage must not burn; equal height still burns"
        );
    }

    /// Rim units enter the DoT only as the circle grows, then leave as it shrinks.
    /// Reverse-at-transition scorch arms once at TransitionTime.
    #[test]
    fn firestorm_expand_reverse_radius_and_scorch() {
        let mut reg = HostHelixNapalmRegistry::new();
        let impact = Vec3::ZERO;
        let id =
            reg.record_drop_and_spawn_firestorm(ObjectId(1), Team::China, impact, 0, false, 0, 0.0);
        assert!(
            (reg.active_zones()[0].radius - HELIX_FIRESTORM_INITIAL_RADIUS).abs() < 0.01,
            "spawn must start at InitialMajorRadius, not FinalMajorRadius"
        );

        let rim = Vec3::new(80.0, 0.0, 0.0);
        let objects = vec![
            (ObjectId(1), Vec3::new(500.0, 0.0, 0.0), Team::China, true),
            (ObjectId(2), rim, Team::GLA, true),
        ];

        let early = reg.plan_due_ticks(0, &objects);
        assert_eq!(early.len(), 1);
        assert!(early[0].hits.is_empty(), "r1 must miss rim at 80");
        assert!(!early[0].place_scorch);
        assert!((early[0].damage_radius - HELIX_FIRESTORM_INITIAL_RADIUS).abs() < 0.01);
        reg.record_tick_complete(id, 0.0, 0, 0, 0);

        // Grow ticks before reverse: rim at 80 still outside.
        let mut frame = HELIX_FIRESTORM_TICK_INTERVAL_FRAMES;
        while frame < HELIX_FIRESTORM_TRANSITION_FRAMES {
            let mid = reg.plan_due_ticks(frame, &objects);
            assert_eq!(mid.len(), 1);
            assert!(
                mid[0].hits.is_empty(),
                "pre-reverse radius {} must miss rim at 80",
                mid[0].damage_radius
            );
            assert!(!mid[0].place_scorch);
            reg.record_tick_complete(id, 0.0, 0, 0, frame);
            frame = frame.saturating_add(HELIX_FIRESTORM_TICK_INTERVAL_FRAMES);
        }

        let peak = reg.plan_due_ticks(HELIX_FIRESTORM_TRANSITION_FRAMES, &objects);
        assert_eq!(peak.len(), 1);
        assert_eq!(peak[0].hits.len(), 1);
        assert_eq!(peak[0].hits[0].target_id, ObjectId(2));
        assert!(peak[0].place_scorch);
        assert!((peak[0].damage_radius - HELIX_FIRESTORM_RADIUS).abs() < 0.01);
        reg.record_tick_complete(
            id,
            HELIX_FIRESTORM_DAMAGE_PER_TICK,
            1,
            0,
            HELIX_FIRESTORM_TRANSITION_FRAMES,
        );
        assert!(reg.active_zones()[0].switched_directions);
        assert!(reg.active_zones()[0].scorch_placed);

        // Shrink ticks: last due frame at 165 (90+5*15).
        let mut last_radius = HELIX_FIRESTORM_RADIUS;
        frame = HELIX_FIRESTORM_TRANSITION_FRAMES + HELIX_FIRESTORM_TICK_INTERVAL_FRAMES;
        while frame < HELIX_FIRESTORM_DURATION_FRAMES {
            let late = reg.plan_due_ticks(frame, &objects);
            assert_eq!(late.len(), 1);
            assert!(!late[0].place_scorch, "scorch only once at reverse");
            last_radius = late[0].damage_radius;
            if last_radius < 80.0 {
                assert!(
                    late[0].hits.is_empty(),
                    "shrunk radius {} must miss rim at 80",
                    last_radius
                );
            }
            reg.record_tick_complete(id, 0.0, 0, 0, frame);
            frame = frame.saturating_add(HELIX_FIRESTORM_TICK_INTERVAL_FRAMES);
        }
        assert!(
            last_radius < 20.0,
            "late shrink must be well below FinalMajorRadius, got {last_radius}"
        );
    }

    #[test]
    fn helix_firestorm_leftover_calls_particle_fx_emission() {
        let mut reg = HostHelixNapalmRegistry::new();
        reg.record_drop_and_spawn_firestorm(ObjectId(1), Team::China, Vec3::ZERO, 0, false, 0, 0.0);
        assert!(!reg.active_zones()[0].leftover_effects_fired);
        reg.advance_geometry(0, leftover_tick_helix_firestorm_fx);
        // Leftover manager may be unregistered in unit tests; first-fire still marks fired.
        assert!(reg.active_zones()[0].leftover_effects_fired);
    }
}
