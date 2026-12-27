use super::*;

#[test]
fn land_mine_defaults_proximity() {
    let d = HostMineData::land_mine();
    assert!(d.proximity_enabled);
    assert!(d.trigger_range > 0.0);
    assert!(d.detonation_damage > 0.0);
    assert!(d.detonate_at_frame.is_none());
}

#[test]
fn demo_trap_weapon_slot_mode() {
    // DefaultProximityMode Yes.
    let mut d = HostMineData::demo_trap();
    assert_eq!(d.demo_trap_mode, DemoTrapMode::Proximity);
    assert!(d.proximity_enabled);
    assert!(DemoTrapMode::Proximity.proximity_enabled());
    assert!(!DemoTrapMode::Manual.proximity_enabled());
    assert!(DemoTrapMode::Detonate.is_detonate_command());

    // ManualModeWeaponSlot residual.
    assert!(d.set_demo_trap_mode(DemoTrapMode::Manual));
    assert_eq!(d.demo_trap_mode, DemoTrapMode::Manual);
    assert!(!d.proximity_enabled);

    // Back to ProximityModeWeaponSlot.
    assert!(d.set_demo_trap_mode(DemoTrapMode::Proximity));
    assert_eq!(d.demo_trap_mode, DemoTrapMode::Proximity);
    assert!(d.proximity_enabled);

    // DetonationWeaponSlot residual: signals detonate + proximity off.
    assert!(d.set_demo_trap_mode(DemoTrapMode::Detonate));
    assert!(!d.proximity_enabled);
    assert_eq!(d.demo_trap_mode, DemoTrapMode::Manual);

    // Land mines reject demo-trap mode.
    let mut land = HostMineData::land_mine();
    assert!(!land.set_demo_trap_mode(DemoTrapMode::Manual));
    assert!(land.proximity_enabled);
}

#[test]
fn timed_charge_schedules_frame() {
    let d = HostMineData::timed_demo_charge(10);
    assert!(!d.proximity_enabled);
    assert_eq!(d.detonate_at_frame, Some(310));
}

#[test]
fn remote_charge_has_no_auto_timer() {
    let d = HostMineData::remote_demo_charge();
    assert!(!d.proximity_enabled);
    assert!(d.detonate_at_frame.is_none());
    assert_eq!(d.kind, HostMineKind::RemoteDemoCharge);
    assert!(d.detonation_damage > 0.0);
}

#[test]
fn cluster_ring_count() {
    let pts = cluster_mine_positions(Vec3::ZERO, CLUSTER_MINE_COUNT, CLUSTER_MINE_RING_RADIUS);
    assert_eq!(pts.len(), CLUSTER_MINE_COUNT);
    for p in &pts {
        let dist = (p.x * p.x + p.z * p.z).sqrt();
        assert!((dist - CLUSTER_MINE_RING_RADIUS).abs() < 0.01);
    }
}

#[test]
fn demo_trap_profile_matrix() {
    assert_eq!(
        demo_trap_profile("GLADemoTrap", false, false),
        DemoTrapProfile::Standard
    );
    assert_eq!(
        demo_trap_profile("TestDemoTrap", false, false),
        DemoTrapProfile::Standard
    );
    assert_eq!(
        demo_trap_profile("Chem_GLADemoTrap", false, false),
        DemoTrapProfile::ChemBeta
    );
    assert_eq!(
        demo_trap_profile("Chem_GLADemoTrap", true, false),
        DemoTrapProfile::ChemGamma
    );
    assert_eq!(
        demo_trap_profile("Demo_GLADemoTrap", false, false),
        DemoTrapProfile::Demo
    );
    let chem = HostMineData::demo_trap_with_profile(DemoTrapProfile::ChemGamma);
    assert!((chem.detonation_damage - 250.0).abs() < 0.01);
    assert!((chem.secondary_damage - 100.0).abs() < 0.01);
    assert!(chem.demo_trap_profile.spawns_poison());
    let demo = HostMineData::demo_trap_with_profile(DemoTrapProfile::Demo);
    assert!((demo.detonation_damage - 700.0).abs() < 0.01);
    assert!((demo_trap_damage_at(DemoTrapProfile::Demo, 0.0) - 700.0).abs() < 0.01);
    assert!((demo_trap_damage_at(DemoTrapProfile::Demo, 30.0) - 500.0).abs() < 0.01);
}

#[test]
fn land_mine_trips_on_geometry_contact_not_center_only() {
    let mine = Vec3::new(0.0, 0.0, 0.0);
    let mine_r = LAND_MINE_GEOMETRY_RADIUS;
    assert!((mine_r - 30.0).abs() < f32::EPSILON);
    // Center 20 wu away, victim r=8: overlap (30+8=38).
    assert!(land_mine_geometry_contacts(
        mine,
        mine_r,
        Vec3::new(20.0, 0.0, 0.0),
        8.0
    ));
    // Center 40 wu away, victim r=8: no overlap (38).
    assert!(!land_mine_geometry_contacts(
        mine,
        mine_r,
        Vec3::new(40.0, 0.0, 0.0),
        8.0
    ));
    // Zero-radius victim still needs center inside the mine disk.
    assert!(land_mine_geometry_contacts(
        mine,
        mine_r,
        Vec3::new(30.0, 0.0, 0.0),
        0.0
    ));
    assert!(!land_mine_geometry_contacts(
        mine,
        mine_r,
        Vec3::new(30.01, 0.0, 0.0),
        0.0
    ));
    assert!((victim_mine_collide_radius(true, 12.0, 8.0) - 12.0).abs() < f32::EPSILON);
    assert!((victim_mine_collide_radius(false, 1.0, 8.0) - 8.0).abs() < f32::EPSILON);
}

#[test]
fn can_clear_includes_remote_charge() {
    assert!(can_clear_mine_kind(HostMineKind::RemoteDemoCharge));
    assert!(can_clear_mine_kind(HostMineKind::TimedDemoCharge));
}

#[test]
fn damage_falloff_full_then_zero() {
    assert!((damage_at_distance(100.0, 10.0, 0.0) - 100.0).abs() < 0.01);
    assert!((damage_at_distance(100.0, 10.0, 4.0) - 100.0).abs() < 0.01);
    assert_eq!(damage_at_distance(100.0, 10.0, 11.0), 0.0);
}

#[test]
fn mine_clearer_helpers() {
    assert!(is_mine_clearer(true, "TestInfantry"));
    assert!(is_mine_clearer(false, "USA_Dozer"));
    assert!(is_mine_clearer(false, "GLA_Worker"));
    assert!(!is_mine_clearer(false, "USA_Ranger"));
    assert!(can_clear_mine_kind(HostMineKind::LandMine));
    assert!(can_clear_mine_kind(HostMineKind::DemoTrap));
    assert!(DOZER_MINE_CLEAR_RANGE > 0.0);
    assert!(DOZER_MINE_CLEAR_SCAN_RANGE > DOZER_MINE_CLEAR_RANGE);
    // C++ DemoTrapUpdate.cpp:181-191 — idle dozer is not skipped.
    assert!(!demo_trap_skips_dozer_disarm_while_attacking(
        true, true, false
    ));
    assert!(!demo_trap_skips_dozer_disarm_while_attacking(
        true, false, true
    ));
    assert!(demo_trap_skips_dozer_disarm_while_attacking(
        true, true, true
    ));
    assert!(!demo_trap_skips_dozer_disarm_while_attacking(
        false, true, true
    ));
    // C++ DemoTrapUpdate.cpp:196 — ENEMIES only.
    assert!(demo_trap_proximity_requires_enemies(true));
    assert!(!demo_trap_proximity_requires_enemies(false));
    // C++ GameLogicDispatch.cpp:594 — no idle auto-clear.
    assert!(!mine_clear_allowed_for_order(false));
    assert!(mine_clear_allowed_for_order(true));
}

#[test]
fn demo_trap_mode_behavior() {
    assert_eq!(
        DEMO_TRAP_DESTRUCTION_DELAY_FRAMES,
        mine_ms_to_frames(DEMO_TRAP_DESTRUCTION_DELAY_MS)
    );
    let mut d = HostMineData::demo_trap();
    assert_eq!(d.demo_trap_mode, DemoTrapMode::Proximity);
    assert!(d.set_demo_trap_mode(DemoTrapMode::Manual));
    assert!(!d.proximity_enabled);
    assert!(d.set_demo_trap_mode(DemoTrapMode::Proximity));
    assert!(d.proximity_enabled);
}

#[test]
fn mine_clear_disarm_distance_time_behavior() {
    assert_eq!(DOZER_MINE_CLEAR_PRE_ATTACK_FRAMES, 36);
    assert_eq!(DOZER_MINE_CLEAR_CLIP_RELOAD_FRAMES, 120);
    assert_eq!(WORKER_MINE_CLEAR_PRE_ATTACK_FRAMES, 30);
    assert_eq!(WORKER_MINE_CLEAR_DELAY_FRAMES, 30);
    assert!((DOZER_MINE_CLEAR_RANGE - 5.0).abs() < 0.01);
    assert!((DOZER_MINE_CLEAR_SCAN_RANGE - 100.0).abs() < 0.01);
}

#[test]
fn demo_trap_weapon_secondary_rings_behavior() {
    // Chem / Demo dual-ring.
    assert!((demo_trap_damage_at(DemoTrapProfile::ChemGamma, 10.0) - 250.0).abs() < 0.01);
    assert!((demo_trap_damage_at(DemoTrapProfile::ChemGamma, 40.0) - 100.0).abs() < 0.01);
    assert_eq!(demo_trap_damage_at(DemoTrapProfile::ChemGamma, 60.0), 0.0);
    // Standard secondary damage constant (soft falloff host path).
    assert!((DemoTrapProfile::Standard.secondary_damage() - 400.0).abs() < 0.01);
}

#[test]
fn standard_demo_trap_uses_dual_ring_600_25_and_400_50() {
    // Given: Weapon.ini DemoTrapDetonationWeapon Primary 600 r25 + Secondary 400 r50
    // When: damage is sampled at inner / mid / outer / beyond
    // Then: full 600 inside 25, 400 from 25–50, 0 beyond 50 (no soft falloff)
    assert!(DemoTrapProfile::Standard.uses_dual_ring());
    assert!((demo_trap_damage_at(DemoTrapProfile::Standard, 0.0) - 600.0).abs() < 0.01);
    assert!((demo_trap_damage_at(DemoTrapProfile::Standard, 25.0) - 600.0).abs() < 0.01);
    assert!((demo_trap_damage_at(DemoTrapProfile::Standard, 25.01) - 400.0).abs() < 0.01);
    assert!((demo_trap_damage_at(DemoTrapProfile::Standard, 50.0) - 400.0).abs() < 0.01);
    assert_eq!(demo_trap_damage_at(DemoTrapProfile::Standard, 50.01), 0.0);
    let data = HostMineData::demo_trap_with_profile(DemoTrapProfile::Standard);
    assert!((data.detonation_radius - 50.0).abs() < 0.01);
    assert!((data.secondary_damage - 400.0).abs() < 0.01);
}

#[test]
fn burton_sticky_max_count_behavior() {
    assert!(!can_place_remote_charge(BURTON_MAX_REMOTE_CHARGES));
    assert!(!can_place_timed_charge(BURTON_MAX_TIMED_CHARGES));
    assert_eq!(BURTON_CHARGE_UNPACK_TIME_FRAMES, 165);
}

#[test]
fn cluster_mines_drop_variance_uses_shared_logic_stream_in_cpp_axis_order() {
    let center = Vec3::new(100.0, 0.0, 200.0);
    let random = game_engine::common::random_value::SessionRandom::default();

    // Evidence: C++ DeliverPayloadAIUpdate.cpp:721-726 draws X first,
    // then Y; Z variance is zero for SUPERWEAPON_ClusterMines and draws
    // nothing. Reproduce those two shared-stream steps independently.
    let mut expected = random.snapshot();
    let expected_x = expected.next_real(-20.0, 20.0);
    let expected_cpp_y = expected.next_real(-20.0, 20.0);

    let varied = apply_cluster_mines_drop_variance(center, &random);
    assert!((varied.x - (center.x + expected_x)).abs() < 0.001);
    // C++ horizontal Y is the host Y-up vector's horizontal Z component.
    assert!((varied.z - (center.z + expected_cpp_y)).abs() < 0.001);
    assert!((varied.y - center.y).abs() < f32::EPSILON);
    assert_eq!(
        random.snapshot(),
        expected,
        "cluster DropVariance must consume exactly the live X/Y logic draws"
    );
}

#[test]
fn demo_trap_detonate_when_killed_policy() {
    // C++ DemoTrapUpdate.cpp:124-130 isEffectivelyDead + DetonateWhenKilled.
    assert!(should_detonate_when_killed(
        HostMineKind::DemoTrap,
        DEMO_TRAP_DETONATE_WHEN_KILLED,
        true,
        false,
        false,
    ));
    assert!(!should_detonate_when_killed(
        HostMineKind::DemoTrap,
        DEMO_TRAP_DETONATE_WHEN_KILLED,
        false,
        false,
        false,
    ));
    assert!(!should_detonate_when_killed(
        HostMineKind::LandMine,
        DEMO_TRAP_DETONATE_WHEN_KILLED,
        true,
        false,
        false,
    ));
    assert!(!should_detonate_when_killed(
        HostMineKind::DemoTrap,
        DEMO_TRAP_DETONATE_WHEN_KILLED,
        true,
        true,
        false,
    ));
    assert!(!should_detonate_when_killed(
        HostMineKind::DemoTrap,
        DEMO_TRAP_DETONATE_WHEN_KILLED,
        true,
        false,
        true,
    ));
    let d = HostMineData::demo_trap();
    assert!(d.detonate_when_killed());
}

#[test]
fn virtual_mines_persist_until_empty() {
    let mut d = HostMineData::land_mine_for_template("ChinaClusterMine");
    assert_eq!(d.virtual_mines_remaining, CLUSTER_MINE_NUM_VIRTUAL);
    assert!(!d.consume_virtual_mine());
    assert_eq!(d.virtual_mines_remaining, CLUSTER_MINE_NUM_VIRTUAL - 1);
    assert!(d.is_active());
    for _ in 1..CLUSTER_MINE_NUM_VIRTUAL {
        let last = d.consume_virtual_mine();
        if d.virtual_mines_remaining == 0 {
            assert!(last);
        } else {
            assert!(!last);
        }
    }
    assert_eq!(d.virtual_mines_remaining, 0);
    assert!(!d.is_active());
}

#[test]
fn workers_do_not_detonate_china_mines() {
    assert!(minefield_skips_worker(false, true, true));
    assert!(!minefield_skips_worker(true, true, true));
    assert!(!minefield_skips_worker(false, true, false));
    assert!(!minefield_skips_worker(false, false, true));
}

#[test]
fn clearing_dozer_with_goal_is_immune() {
    assert!(is_clearing_mines_with_goal(true, true));
    assert!(!is_clearing_mines_with_goal(true, false));
    assert!(!is_clearing_mines_with_goal(false, true));
}

#[test]
fn repeat_detonate_requires_move() {
    let mut d = HostMineData::land_mine();
    let id = ObjectId(7);
    assert!(d.allow_repeat_detonate(id, Vec3::ZERO));
    assert!(!d.allow_repeat_detonate(id, Vec3::new(0.5, 0.0, 0.0)));
    assert!(d.allow_repeat_detonate(id, Vec3::new(2.0, 0.0, 0.0)));
}

#[test]
fn sticky_immobile_keeps_plant_xy() {
    let planted = Vec3::new(12.0, 3.0, 44.0);
    let follow = sticky_immobile_follow_pos(planted, 0.0);
    assert!((follow.x - 12.0).abs() < 0.01);
    assert!((follow.z - 44.0).abs() < 0.01);
    assert!(follow.y.abs() < 0.01);
    let veh = sticky_vehicle_follow_pos(Vec3::new(1.0, 2.0, 3.0), STICKY_OFFSET_Z);
    assert!((veh.y - 10.0).abs() < 0.01);
}

#[test]
fn unit_bomb_ping_interval_is_one_second() {
    assert_eq!(UNIT_BOMB_PING_FRAMES, 30);
    assert_eq!(sticky_next_ping_frame(10, None), 40);
    assert_eq!(sticky_next_ping_frame(10, Some(310)), 10);
    assert_eq!(UNIT_BOMB_PING_AUDIO, "UnitBombPing");
    assert_eq!(STICKY_BOMB_CREATED_AUDIO, "StickyBombCreated");
}

#[test]
fn smart_border_is_denser_than_fixed_ring() {
    // Retail ClusterMinesBomb SmartBorderSkipInterior=No + AlwaysCircular=Yes
    // (WeaponObjects.ini:540351-540354): geom resets to the mine template
    // geometry (radius 30), interior mine placed, ring at 30+30=60 with
    // ceil(2*pi*60/60)=7 spots + 1 interior = 8
    // (GenerateMinefieldBehavior.cpp:366-393 placeMines).
    let pts = cluster_smart_border_positions(Vec3::ZERO);
    assert_eq!(pts.len(), 8, "interior mine + 7-spot ring at radius 60");
    assert!(
        pts.iter().any(|p| p.x.abs() < 0.01 && p.z.abs() < 0.01),
        "SmartBorderSkipInterior=No must place the interior mine"
    );
    let max_r = pts
        .iter()
        .map(|p| (p.x * p.x + p.z * p.z).sqrt())
        .fold(0.0_f32, f32::max);
    assert!(
        max_r + 0.01 >= CLUSTER_MINES_DISTANCE_AROUND_OBJECT - LAND_MINE_GEOMETRY_RADIUS * 2.0
    );
    assert!(
        max_r < CLUSTER_MINES_DISTANCE_AROUND_OBJECT,
        "SmartBorder must not place a ring at expanded radius beyond DistanceAroundObject, max_r={max_r}"
    );
    assert!(
        (max_r - 60.0).abs() < 0.01,
        "Cluster Mines outer SmartBorder ring must be 60 (mine geom 30 + mineRadius 30), got {max_r}"
    );
}

#[test]
fn structure_border_uses_footprint_not_fixed_count() {
    let small = structure_minefield_positions_for_geom(Vec3::ZERO, 8.0, 8.0, false);
    let large = structure_minefield_positions_for_geom(Vec3::ZERO, 40.0, 25.0, true);
    // C++ SmartBorder do/while (GenerateMinefieldBehavior.cpp:366-419):
    // one ring at bounding+30, count ceil(2*pi*r/60); the diameter expand
    // stops (r+60 >= DistanceAroundObject 40). Circle r=8 -> ring 38 ->
    // 4 mines; box (40,25) bounding 47.2 -> ring 77.2 -> 9 mines. The
    // count is footprint-derived, never the invented fixed 8@40 ring.
    assert_eq!(small.len(), 4);
    assert_eq!(large.len(), 9);
    assert!(large.len() > small.len());
}

#[test]
fn emp_upgrade_selects_emp_template() {
    assert!(is_china_mines_upgrade("Upgrade_ChinaMines"));
    assert!(is_china_mines_upgrade("Upgrade_ChinaEMPMines"));
    assert!(is_china_standard_mines_upgrade("Upgrade_ChinaMines"));
    assert!(!is_china_standard_mines_upgrade("Upgrade_ChinaEMPMines"));
    assert!(is_china_emp_mines_upgrade("Upgrade_ChinaEMPMines"));
    assert!(!is_china_emp_mines_upgrade("Upgrade_ChinaMines"));
    assert_eq!(
        china_mine_template_for_upgrade("Upgrade_ChinaMines"),
        CHINA_STANDARD_MINE_TEMPLATE
    );
    assert_eq!(
        china_mine_template_for_upgrade("Upgrade_ChinaEMPMines"),
        CHINA_EMP_MINE_TEMPLATE
    );
}

#[test]
fn regenerating_disarm_keeps_pad_and_refills_virtual() {
    let mut d = HostMineData::land_mine_for_template("ChinaStandardMine");
    assert!(d.regenerates);
    assert_eq!(d.virtual_mines_remaining, STANDARD_MINE_NUM_VIRTUAL);
    d.on_damage_at(0, 99.9);
    assert!(d.disarm_regenerating_pad());
    assert_eq!(d.virtual_mines_remaining, 0);
    assert!(d.regenerates);
    assert!(!d.consume_virtual_mine());
    // Healing 50% of max → floor(8 * 0.5) = 4 virtual.
    assert_eq!(
        d.apply_on_damage_step(50.0, 100.0, true, false),
        MineOnDamageStep::Done
    );
    assert_eq!(d.virtual_mines_remaining, 4);
    let healed = d.tick_regen_auto_heal(0, 0.1, 100.0);
    assert!(
        (healed - 0.1).abs() < 1e-4,
        "actual disarm damage delays first healing"
    );
    let healed = d.tick_regen_auto_heal(MINE_AUTO_HEAL_START_DELAY_FRAMES, 0.1, 100.0);
    assert!((healed - (0.1 + MINE_AUTO_HEAL_AMOUNT)).abs() < 1e-4);
}

#[test]
fn weapon_damage_trips_virtual_band() {
    let mut d = HostMineData::land_mine_for_template("ChinaStandardMine");
    // 8 virtual, 100 HP → 87.5 health expects ceil(7.0)=7 → one detonate.
    assert_eq!(
        d.apply_on_damage_step(87.5, 100.0, false, false),
        MineOnDamageStep::Detonate
    );
    assert_eq!(d.virtual_mines_remaining, 8);
    assert!(!d.consume_virtual_mine());
    assert_eq!(d.virtual_mines_remaining, 7);
    assert_eq!(
        d.apply_on_damage_step(87.5, 100.0, false, false),
        MineOnDamageStep::Done
    );
}

#[test]
fn lethal_health_expects_zero_virtuals_and_defers_destroy() {
    let mut d = HostMineData::land_mine_for_template("ChinaStandardMine");
    assert!(d.defers_lethal_body_destroy());
    assert_eq!(d.virtual_mines_expected_from_health(0.0, 100.0, false), 0);
    assert_eq!(
        d.apply_on_damage_step(0.0, 100.0, false, false),
        MineOnDamageStep::Detonate
    );
    assert_eq!(d.virtual_mines_remaining, STANDARD_MINE_NUM_VIRTUAL);
}

#[test]
fn producer_death_stops_regen_and_drains() {
    let mut d = HostMineData::land_mine_for_template("ChinaEMPMine");
    d.note_producer_dead(10);
    assert!(!d.regenerates);
    assert!(d.draining);
    assert!(d.auto_heal_stopped);
    assert!(d.drain_health_amount(100.0) > 0.0);
    assert_eq!(
        d.apply_on_damage_step(50.0, 100.0, false, true),
        MineOnDamageStep::Continue
    );
    assert_eq!(d.virtual_mines_remaining, STANDARD_MINE_NUM_VIRTUAL - 1);
}

#[test]
fn land_mines_trip_neutral_demo_traps_do_not() {
    assert!(land_mine_proximity_trips(true, false));
    assert!(land_mine_proximity_trips(false, true));
    assert!(!land_mine_proximity_trips(false, false));
    assert!(!demo_trap_proximity_requires_enemies(false));
    assert!(demo_trap_proximity_requires_enemies(true));
}

#[test]
fn clear_pre_attack_waits_then_ready() {
    let mut d = HostMineData::land_mine();
    let cid = ObjectId(3);
    assert!(!d.begin_or_ready_clear_pre_attack(cid, 10, 36));
    assert!(!d.begin_or_ready_clear_pre_attack(cid, 45, 36));
    assert!(d.begin_or_ready_clear_pre_attack(cid, 46, 36));
    assert_eq!(
        mine_clear_pre_attack_frames(false, "AmericaVehicleDozer"),
        36
    );
    assert_eq!(mine_clear_pre_attack_frames(true, "GLAInfantryWorker"), 30);
    assert_eq!(mine_clear_pre_attack_frames(true, "TestDozer"), 36);
}

#[test]
fn china_pad_geometry_radius_is_retail_30() {
    assert!((LAND_MINE_GEOMETRY_RADIUS - 30.0).abs() < f32::EPSILON);
    assert!((HostMineKind::LandMine.default_trigger_range() - 30.0).abs() < f32::EPSILON);
    assert!(land_mine_geometry_contacts(
        Vec3::ZERO,
        LAND_MINE_GEOMETRY_RADIUS,
        Vec3::new(20.0, 0.0, 0.0),
        8.0
    ));
}

#[test]
fn demo_trap_disarm_is_allowed() {
    assert!(can_clear_mine_kind(HostMineKind::DemoTrap));
}

#[test]
fn demo_trap_proximity_skips_above_terrain_not_aircraft_kind() {
    assert!(is_above_terrain(1.0, 0.0));
    assert!(!is_above_terrain(0.0, 0.0));
    assert!(!is_above_terrain(0.0, 5.0));
}

#[test]
fn demo_trap_warning_fuse_is_one_second() {
    let mut d = HostMineData::demo_trap();
    assert!(d.arm_demo_trap_warning(10));
    assert!(d.demo_trap_warning_armed());
    assert!(!d.demo_trap_warning_ready(10));
    assert!(!d.demo_trap_warning_ready(39));
    assert!(d.demo_trap_warning_ready(40));
    assert!(!d.proximity_enabled);
    assert!(!d.arm_demo_trap_warning(10));
    assert_eq!(DEMO_TRAP_WARNING_AUDIO, "GLADemoTrapWarning");
}

#[test]
fn emp_mine_is_neutron_blast_not_he() {
    let emp = HostMineData::land_mine_for_template("ChinaEMPMine");
    assert!(emp.neutron_blast);
    assert!((emp.detonation_damage - 1.0).abs() < 0.01);
    assert!((emp.detonation_radius - 20.0).abs() < 0.01);
    let std = HostMineData::land_mine_for_template("ChinaStandardMine");
    assert!(!std.neutron_blast);
    assert!((std.detonation_damage - 100.0).abs() < 0.01);
    assert_eq!(
        neutron_mine_victim_effect(10.0, false, false, true, false, false, false),
        NeutronMineVictimEffect::KillInfantry
    );
    assert_eq!(
        neutron_mine_victim_effect(10.0, false, false, false, true, false, false),
        NeutronMineVictimEffect::UnmanVehicle
    );
    assert_eq!(
        neutron_mine_victim_effect(10.0, true, false, false, true, false, false),
        NeutronMineVictimEffect::None
    );
    assert_eq!(
        neutron_mine_victim_effect(10.0, false, true, true, false, false, false),
        NeutronMineVictimEffect::None
    );
    assert_eq!(
        neutron_mine_victim_effect(21.0, false, false, true, false, false, false),
        NeutronMineVictimEffect::None
    );
    assert_eq!(
        neutron_mine_victim_effect(10.0, false, false, false, true, false, true),
        NeutronMineVictimEffect::KillCliffJumper
    );
    assert_eq!(
        neutron_mine_victim_effect(10.0, false, false, false, true, true, false),
        NeutronMineVictimEffect::None
    );
}
