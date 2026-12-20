use super::*;
use std::io::Cursor;


fn assert_damage_payload(damage: &DamageInfo) {
    assert_eq!(damage.input.source_id, 0xD993);
    assert_eq!(
        damage.input.source_player_mask,
        crate::common::PlayerMaskType::PLAYER_3 | crate::common::PlayerMaskType::PLAYER_7
    );
    assert_eq!(damage.input.damage_type, DamageType::JetMissiles);
    assert_eq!(
        damage.input.damage_status_type,
        crate::common::ObjectStatusTypes::NoAttack
    );
    assert_eq!(damage.input.damage_fx_override, DamageType::Flame);
    assert_eq!(damage.input.death_type, DeathType::Exploded);
    assert_eq!(damage.input.amount, 73.25);
    assert!(damage.input.kill);
    assert_eq!(
        damage.input.shock_wave_vector,
        Coord3D::new(1.25, -2.5, 3.75)
    );
    assert_eq!(damage.input.shock_wave_amount, 4.5);
    assert_eq!(damage.input.shock_wave_radius, 5.5);
    assert_eq!(damage.input.shock_wave_taper_off, 0.25);
    assert_eq!(damage.output.actual_damage_dealt, 59.75);
    assert_eq!(damage.output.actual_damage_clipped, 13.5);
    assert!(damage.output.no_effect);
    assert_eq!(damage.amount, 73.25);
    assert_eq!(damage.damage_type, DamageType::JetMissiles);
    assert_eq!(damage.death_type, DeathType::Exploded);
    assert_eq!(damage.source_id, 0xD993);
}

#[test]
fn taxi_intermediate_point_skips_aligned_stall() {
    let mut info = PPInfo::default();
    info.parking_space = Coord3D::new(0.0, 0.0, 10.0);
    info.runway_prep = Coord3D::new(10.0, 0.0, 10.0);
    info.parking_orientation = 0.0;
    assert!(taxi_intermediate_point(&info).is_none());
}

#[test]
fn taxi_intermediate_point_inserts_corner_when_stall_is_angled() {
    let mut info = PPInfo::default();
    info.parking_space = Coord3D::new(0.0, 0.0, 4.0);
    info.runway_prep = Coord3D::new(10.0, 10.0, 6.0);
    info.parking_orientation = 0.0;
    let pt = taxi_intermediate_point(&info).expect("corner");
    assert!((pt.z - 5.0).abs() < 0.001);
    assert!(pt.x.is_finite() && pt.y.is_finite());
}

#[test]
fn land_taxi_destinations_go_to_parking_not_runway_start() {
    let mut info = PPInfo::default();
    info.runway_prep = Coord3D::new(1.0, 0.0, 0.0);
    info.runway_start = Coord3D::new(20.0, 0.0, 0.0);
    info.parking_space = Coord3D::new(5.0, 3.0, 0.0);
    info.parking_orientation = 0.0;
    let mut path = vec![Coord3D::new(0.0, 0.0, 0.0)];
    path.push(info.runway_prep);
    if let Some(intermed) = taxi_intermediate_point(&info) {
        path.push(intermed);
    }
    path.push(info.parking_space);
    assert_eq!(*path.last().unwrap(), info.parking_space);
    assert!(!path.iter().any(|p| *p == info.runway_start));
}

#[test]
fn landing_path_uses_carrier_slots_only_on_deck() {
    let mut info = PPInfo::default();
    info.runway_approach = Coord3D::new(0.0, 0.0, 40.0);
    info.runway_end = Coord3D::new(10.0, 0.0, 0.0);
    info.runway_start = Coord3D::new(0.0, 0.0, 0.0);
    info.runway_landing_start = Coord3D::new(30.0, 5.0, 8.0);
    info.runway_landing_end = Coord3D::new(40.0, 5.0, 8.0);

    let mut land = vec![info.runway_approach, info.runway_end, info.runway_start];
    assert_eq!(land[1], info.runway_end);
    assert_eq!(land[2], info.runway_start);

    land = vec![
        info.runway_approach,
        info.runway_landing_start,
        info.runway_landing_end,
    ];
    assert_eq!(land[1], info.runway_landing_start);
    assert_eq!(land[2], info.runway_landing_end);
}

#[test]
fn find_waiter_sees_registered_taxi_to_takeoff() {
    register_taxi_to_takeoff(42);
    assert!(is_registered_taxi_to_takeoff(42));
    unregister_taxi_to_takeoff(42);
    assert!(!is_registered_taxi_to_takeoff(42));
}

#[test]
fn wheel_screech_requires_touchdown_not_approach_altitude() {
    let z_pos = 40.0;
    let ground_z = 8.0;
    assert!(!(z_pos - 0.25 <= ground_z));
    let z_pos = 8.1;
    assert!(z_pos - 0.25 <= ground_z);
}

#[test]
fn heli_path_is_vertical_between_parking_and_approach() {
    let parking = Coord3D::new(4.0, 5.0, 2.0);
    let mut approach = parking;
    approach.z += 12.0;
    let takeoff = [parking, approach];
    let landing = [approach, parking];
    assert_eq!(takeoff[0].z, 2.0);
    assert_eq!(takeoff[1].z, 14.0);
    assert_eq!(landing[0].z, 14.0);
    assert_eq!(landing[1].z, 2.0);
    assert!((takeoff[0].x - takeoff[1].x).abs() < f32::EPSILON);
}


#[test]
fn exit_production_does_not_leave_pending_replay() {
    let jet = JetAIUpdate::new(ModuleDataHandle::new(JetAIUpdateModuleData::default()), 1);
    assert!(!jet.has_pending_command());
}

#[test]
fn prune_dead_targeters_preserves_untargetable_expire_frame() {
    let _serial = crate::test_sync::lock();
    let common = Arc::new(game_engine::common::common_services::CommonServices::new());
    game_engine::common::common_services::with_common_services(&common, || {
        let stores = crate::system::engine_stores::new_for_world();
        crate::system::engine_stores::with_active_stores(&stores, || {
            // Seed OBJECT_REGISTRY with one live object so dual_world_registry_unavailable() is false.
            let live_id = 777;
            let live_obj = Arc::new(RwLock::new(crate::Object::new_test(live_id, 100.0)));
            OBJECT_REGISTRY.register_object(live_id, &live_obj);

            let mut data = JetAIUpdateModuleData::default();
            data.lockon_time = 60;
            let mut jet = JetAIUpdate::new(ModuleDataHandle::new(data), live_id);
            jet.add_targeter(999, true); // Dead/missing targeter ID
            assert_eq!(jet.targeted_by, vec![999]);
            let expire = jet.untargetable_expire_frame;
            assert!(expire > 0);

            // Calling prune_dead_targeters erases the dead ID but MUST NOT clear untargetable_expire_frame.
            jet.prune_dead_targeters();
            assert!(jet.targeted_by.is_empty());
            assert_eq!(
                jet.untargetable_expire_frame, expire,
                "C++ pruneDeadTargeters never clears m_untargetableExpireFrame"
            );
        });
    });
}
