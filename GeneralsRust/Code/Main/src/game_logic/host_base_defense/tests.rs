use super::*;

#[test]
fn gattling_building_demotion_resets_consecutive() {
    // FAST with consecutive < Two (5) demotes straight to base and
    // restarts the count (C++ coolDown, FiringTracker.cpp:319-321).
    let (lvl, c, _) =
        gattling_building_on_shot_fired(GattlingFireLevel::Fast, 0, Some(1), Some(1), 10, 100);
    assert_eq!(lvl, GattlingFireLevel::Base);
    assert_eq!(c, 0);
}

#[test]
fn gattling_building_coast_deadline_uses_fired_level_delay() {
    // FiringTracker.cpp:106-110 + Weapon.cpp:2645-2647: the deadline keeps
    // the FIRED shot's (pre-promotion) next-shot delay.
    // Spin-up shot fired at BASE (8f) while promoting to MEAN:
    assert_eq!(
        gattling_building_coast_until_after_shot(100, GattlingFireLevel::Base),
        100 + 8 + GATTLING_BUILDING_COAST_FRAMES
    );
}

#[test]
fn patriot_scatter_vs_infantry_peels() {
    let aim = Vec3::new(100.0, 0.0, 18.0);
    let (no_sc, applied) = patriot_scatter_aim(aim, false, 31);
    assert!(!applied);
    assert_eq!(no_sc, aim);
    let (sc, applied) = patriot_scatter_aim(aim, true, 31);
    assert!(applied);
    let d = ((sc.x - aim.x).powi(2) + (sc.z - aim.z).powi(2)).sqrt();
    assert!(d > 0.01 && d <= PATRIOT_SCATTER_RADIUS_VS_INFANTRY + 0.01);
    // The miss predicate is exactly "the scattered aim leaves the hit radius"
    // for the seed's draw, whichever draw that is.
    for seed in 0..64u32 {
        let offset = crate::game_logic::weapon_bootstrap::scatter_aim_offset(
            seed,
            PATRIOT_SCATTER_RADIUS_VS_INFANTRY,
        );
        let distance = (offset.x * offset.x + offset.z * offset.z).sqrt();
        assert_eq!(
            patriot_scatter_misses_infantry(true, seed, 0.5),
            distance > 1.0,
            "seed {seed}: scatter distance {distance}"
        );
    }
    for seed in 0..64 {
        assert!(!patriot_scatter_misses_infantry(true, seed, 100.0));
        assert!(!patriot_scatter_misses_infantry(false, seed, 0.5));
    }
}
use std::collections::HashSet;

#[test]
fn stinger_scatter_vs_infantry_peels() {
    let aim = Vec3::new(80.0, 0.0, 12.0);
    let (no_sc, applied) = stinger_scatter_aim(aim, false, 17);
    assert!(!applied);
    assert_eq!(no_sc, aim);
    let (sc, applied) = stinger_scatter_aim(aim, true, 17);
    assert!(applied);
    let d = ((sc.x - aim.x).powi(2) + (sc.z - aim.z).powi(2)).sqrt();
    assert!(d > 0.01 && d <= STINGER_SCATTER_RADIUS_VS_INFANTRY + 0.01);
    let offset = crate::game_logic::weapon_bootstrap::scatter_aim_offset(
        17,
        STINGER_SCATTER_RADIUS_VS_INFANTRY,
    );
    let distance = (offset.x * offset.x + offset.z * offset.z).sqrt();
    assert_eq!(
        stinger_scatter_misses_infantry(true, 17, 0.5),
        distance > 1.0
    );
    assert!(!stinger_scatter_misses_infantry(true, 17, 100.0));
    assert!(!stinger_scatter_misses_infantry(false, 17, 0.5));
}

#[test]
fn base_defense_name_matrix() {
    assert!(is_base_defense_structure("USA_Patriot", true, false));
    assert!(is_base_defense_structure(
        "AmericaPatriotBattery",
        true,
        false
    ));
    assert!(is_base_defense_structure(
        "Lazr_PatriotMissileSystem",
        true,
        false
    ));
    assert!(is_base_defense_structure(
        "China_GattlingCannon",
        true,
        false
    ));
    assert!(is_base_defense_structure(
        "ChinaGattlingCannon",
        true,
        false
    ));
    assert!(is_base_defense_structure("GLA_StingerSite", true, false));
    assert!(is_base_defense_structure("AnyTower", true, true));
    assert!(!is_base_defense_structure("USA_Barracks", true, false));
    assert!(!is_base_defense_structure("USA_Ranger", false, false));
    assert!(!is_base_defense_structure(
        "ChinaTankOverlordGattlingCannon",
        false,
        false
    ));
    assert!(!is_base_defense_structure(
        "ChinaHelixGattlingCannon",
        false,
        false
    ));
    assert!(!is_base_defense_structure("USA_SupplyCenter", true, false));
    assert!(is_base_defense_structure("GLATunnelNetwork", true, false));
    assert!(is_base_defense_structure("TestTunnelNetwork", true, false));
    assert!(!is_base_defense_structure(
        "GLASneakAttackTunnelNetworkStart",
        true,
        false
    ));
}

#[test]
fn gattling_cannon_structure_name_matrix() {
    assert!(is_gattling_cannon_structure("China_GattlingCannon"));
    assert!(is_gattling_cannon_structure("ChinaGattlingCannon"));
    assert!(is_gattling_cannon_structure("Nuke_ChinaGattlingCannon"));
    assert!(is_gattling_cannon_structure("Tank_ChinaGattlingCannon"));
    assert!(is_gattling_cannon_structure("Infa_ChinaGattlingCannon"));
    assert!(is_gattling_cannon_structure("TestGattlingCannon"));
    // Tank residual — not structure.
    assert!(!is_gattling_cannon_structure("ChinaTankGattling"));
    assert!(!is_gattling_cannon_structure("ChinaVehicleGattlingTank"));
    // Overlord / Helix payload — not structure residual.
    assert!(!is_gattling_cannon_structure(
        "ChinaTankOverlordGattlingCannon"
    ));
    assert!(!is_gattling_cannon_structure("ChinaHelixGattlingCannon"));
    // Weapons / upgrades.
    assert!(!is_gattling_cannon_structure("GattlingBuildingGun"));
    assert!(!is_gattling_cannon_structure("GattlingBuildingGunAir"));
    assert!(!is_gattling_cannon_structure("Upgrade_ChinaChainGuns"));
    assert!(!is_gattling_cannon_structure("USA_Patriot"));
}

#[test]
fn defense_weapon_name_lookup() {
    assert_eq!(
        primary_weapon_name_for_defense("USA_Patriot"),
        Some(PATRIOT_PRIMARY_WEAPON)
    );
    assert_eq!(
        secondary_weapon_name_for_defense("USA_Patriot"),
        Some(PATRIOT_SECONDARY_WEAPON)
    );
    // Gattling Cannon names no longer map a weapon here;
    // the authored WeaponSet is the only source.
    assert_eq!(
        primary_weapon_name_for_defense("China_GattlingCannon"),
        None
    );
    assert_eq!(
        secondary_weapon_name_for_defense("China_GattlingCannon"),
        None
    );
    assert_eq!(
        primary_weapon_name_for_defense("GLA_StingerSite"),
        Some(STINGER_PRIMARY_WEAPON)
    );
    assert_eq!(
        secondary_weapon_name_for_defense("GLA_StingerSite"),
        Some(STINGER_SECONDARY_WEAPON)
    );
    assert_eq!(
        // Lazr_ name no longer selects the family; authored WeaponSet does.
        primary_weapon_name_for_defense("Lazr_AmericaPatriotBattery"),
        Some(PATRIOT_PRIMARY_WEAPON)
    );
    assert_eq!(
        secondary_weapon_name_for_defense("Lazr_AmericaPatriotBattery"),
        Some(PATRIOT_SECONDARY_WEAPON)
    );
    assert_eq!(
        primary_weapon_name_for_defense("SupW_AmericaPatriotBattery"),
        Some(SUPW_PATRIOT_PRIMARY_WEAPON)
    );
    assert_eq!(
        secondary_weapon_name_for_defense("SupW_AmericaPatriotBattery"),
        Some(SUPW_PATRIOT_SECONDARY_WEAPON)
    );
    assert_eq!(
        primary_weapon_name_for_defense("GLATunnelNetwork"),
        Some(crate::game_logic::host_tunnel_network::TUNNEL_NETWORK_GUN)
    );
    assert_eq!(
        primary_weapon_name_for_defense("GLASneakAttackTunnelNetwork"),
        Some(crate::game_logic::host_tunnel_network::TUNNEL_NETWORK_GUN_DUMMY)
    );

    assert_eq!(primary_weapon_name_for_defense("USA_Ranger"), None);
    assert!(is_dual_slot_base_defense("USA_Patriot"));
    assert!(is_dual_slot_base_defense("Lazr_AmericaPatriotBattery"));
    assert!(is_dual_slot_base_defense("SupW_AmericaPatriotBattery"));
    assert!(is_dual_slot_base_defense("GLA_StingerSite"));
    assert!(!is_dual_slot_base_defense("China_GattlingCannon"));
    assert!(!is_dual_slot_base_defense("USA_Barracks"));
    assert!(!is_dual_slot_base_defense("GLATunnelNetwork"));
}

#[test]
fn laser_patriot_weapon_stats() {
    assert!(is_laser_patriot_primary(Some(LAZR_PATRIOT_PRIMARY_WEAPON)));
    assert!(!is_laser_patriot_primary(Some(PATRIOT_PRIMARY_WEAPON)));
    assert!(!is_laser_patriot_primary(None));
    let lazr = Some(LAZR_PATRIOT_PRIMARY_WEAPON);
    // Authored weapon, not the Lazr_ name, selects the family.
    let g = patriot_ground_weapon_for_template("AmericaPatriotBattery", lazr);
    assert!((g.damage - LAZR_PATRIOT_GROUND_DAMAGE).abs() < 0.01);
    let stock_named_lazr = patriot_ground_weapon_for_template(
        "Lazr_AmericaPatriotBattery",
        Some(PATRIOT_PRIMARY_WEAPON),
    );
    assert!((stock_named_lazr.damage - PATRIOT_GROUND_DAMAGE).abs() < 0.01);
    let a = patriot_air_weapon_for_template("AmericaPatriotBattery", lazr);
    assert!((a.damage - LAZR_PATRIOT_AIR_DAMAGE).abs() < 0.01);
    assert!(a.can_target_air);
    let stock = patriot_ground_weapon();
    assert!((stock.damage - PATRIOT_GROUND_DAMAGE).abs() < 0.01);
}

#[test]
fn supw_patriot_emp_weapon_stats() {
    assert!(is_supw_patriot_template("SupW_AmericaPatriotBattery"));
    assert!(is_supw_patriot_template("TestSupWPatriot"));
    assert!(is_supw_patriot_template("TestEmpPatriot"));
    assert!(!is_supw_patriot_template("AmericaPatriotBattery"));
    assert!(!is_supw_patriot_template("Lazr_AmericaPatriotBattery"));
    let g = patriot_ground_weapon_for_template("SupW_AmericaPatriotBattery", None);
    assert!((g.damage - SUPW_PATRIOT_GROUND_DAMAGE).abs() < 0.01);
    assert!((g.range - SUPW_PATRIOT_GROUND_RANGE).abs() < 0.01);
    let a = patriot_air_weapon_for_template("SupW_AmericaPatriotBattery", None);
    assert!((a.damage - SUPW_PATRIOT_AIR_DAMAGE).abs() < 0.01);
    assert!((a.range - SUPW_PATRIOT_AIR_RANGE).abs() < 0.01);
    assert!(a.can_target_air);
    assert_eq!(supw_patriot_emp_until_frame(10), 310);
    assert_eq!(SUPW_PATRIOT_EMP_RADIUS, 10.0);
    assert!(is_legal_supw_patriot_emp_target(
        true, false, false, false, true, false, false
    ));
    assert!(!is_legal_supw_patriot_emp_target(
        false, false, true, true, true, false, false
    )); // own building
}

#[test]
fn stinger_and_patriot_structure_name_matrix() {
    assert!(is_stinger_site_structure("GLA_StingerSite"));
    assert!(is_stinger_site_structure("GLAStingerSite"));
    assert!(is_stinger_site_structure("Chem_GLAStingerSite"));
    assert!(is_stinger_site_structure("Demo_GLAStingerSite"));
    assert!(is_stinger_site_structure("Slth_GLAStingerSite"));
    assert!(is_stinger_site_structure("TestStingerSite"));
    assert!(!is_stinger_site_structure("GLAInfantryStingerSoldier"));
    assert!(!is_stinger_site_structure("StingerMissileWeapon"));
    assert!(!is_stinger_site_structure("GLAHoleStingerSite"));

    assert!(is_patriot_battery_structure("USA_Patriot"));
    assert!(is_patriot_battery_structure("AmericaPatriotBattery"));
    assert!(is_patriot_battery_structure("Lazr_PatriotMissileSystem"));
    assert!(is_patriot_battery_structure("TestPatriot"));
    assert!(!is_patriot_battery_structure("PatriotMissileWeapon"));
    assert!(!is_patriot_battery_structure("PatriotMissileProjectile"));
}

#[test]
fn stinger_and_patriot_weapon_stats() {
    let ground = stinger_ground_weapon(false);
    assert!((ground.damage - STINGER_GROUND_DAMAGE).abs() < 0.01);
    assert!((ground.range - STINGER_GROUND_RANGE).abs() < 0.01);
    assert!(!ground.can_target_air);
    assert!(ground.can_target_ground);

    let air = stinger_air_weapon(false);
    assert!((air.damage - STINGER_AIR_DAMAGE).abs() < 0.01);
    assert!((air.range - STINGER_AIR_RANGE).abs() < 0.01);
    assert!(air.can_target_air);
    assert!(!air.can_target_ground);

    let ap = stinger_ground_weapon(true);
    assert!((ap.damage - STINGER_GROUND_DAMAGE * STINGER_AP_ROCKETS_DAMAGE_MULT).abs() < 0.01);

    let mut tags = HashSet::new();
    assert!(!stinger_has_ap_rockets(&tags));
    tags.insert(UPGRADE_GLA_AP_ROCKETS.to_string());
    assert!(stinger_has_ap_rockets(&tags));

    let pg = patriot_ground_weapon();
    assert!((pg.damage - PATRIOT_GROUND_DAMAGE).abs() < 0.01);
    assert!((pg.range - PATRIOT_GROUND_RANGE).abs() < 0.01);
    assert!(!pg.can_target_air);

    let pa = patriot_air_weapon();
    assert!((pa.damage - PATRIOT_AIR_DAMAGE).abs() < 0.01);
    assert!((pa.range - PATRIOT_AIR_RANGE).abs() < 0.01);
    assert!(pa.can_target_air);
    assert!(!pa.can_target_ground);

    assert_eq!(preferred_dual_defense_slot(false), 0);
    assert_eq!(preferred_dual_defense_slot(true), 1);
    assert_eq!(STINGER_SPAWN_NUMBER, 3);
}

#[test]
fn legal_target_matrix() {
    assert!(is_legal_base_defense_target(
        true, false, false, false, true
    ));
    assert!(!is_legal_base_defense_target(
        false, false, false, false, true
    ));
    assert!(!is_legal_base_defense_target(
        true, true, false, false, true
    ));
    assert!(!is_legal_base_defense_target(
        true, false, true, false, true
    ));
    assert!(!is_legal_base_defense_target(
        true, false, false, true, true
    ));
    assert!(!is_legal_base_defense_target(
        true, false, false, false, false
    ));
}

#[test]
fn continuous_fire_ramp_thresholds_building() {
    // Shot 1 → consecutive 1, stay Base (need > 1).
    let (l1, c1, f1) =
        gattling_building_on_shot_fired(GattlingFireLevel::Base, 0, None, Some(10), 0, 0);
    assert_eq!(l1, GattlingFireLevel::Base);
    assert_eq!(c1, 1);
    assert!(!f1);

    // Shot 2 → consecutive 2 > 1 → Mean.
    let (l2, c2, f2) = gattling_building_on_shot_fired(l1, c1, Some(10), Some(10), 8, 100);
    assert_eq!(l2, GattlingFireLevel::Mean);
    assert_eq!(c2, 2);
    assert!(!f2);

    // Continue to shot 6 → Fast (consecutive 6 > 5).
    let mut level = l2;
    let mut consec = c2;
    for shot in 3..=6 {
        let (nl, nc, entered) =
            gattling_building_on_shot_fired(level, consec, Some(10), Some(10), shot * 4, 1000);
        level = nl;
        consec = nc;
        if shot == 6 {
            assert_eq!(level, GattlingFireLevel::Fast);
            assert!(entered || level == GattlingFireLevel::Fast);
        }
    }
    assert_eq!(level, GattlingFireLevel::Fast);
    assert_eq!(consec, 6);
}

#[test]
fn delay_and_chain_guns_math() {
    assert_eq!(
        gattling_building_delay_frames_for_level(GattlingFireLevel::Base),
        8
    );
    assert_eq!(
        gattling_building_delay_frames_for_level(GattlingFireLevel::Mean),
        4
    );
    assert_eq!(
        gattling_building_delay_frames_for_level(GattlingFireLevel::Fast),
        2
    );

    let ground = gattling_building_ground_weapon(GattlingFireLevel::Base, false);
    assert!((ground.damage - 10.0).abs() < 0.01);
    assert!((ground.range - 225.0).abs() < 0.01);
    assert!(!ground.can_target_air);
    assert!(ground.can_target_ground);

    let air = gattling_building_air_weapon(GattlingFireLevel::Base, false);
    assert!((air.damage - 5.0).abs() < 0.01);
    assert!((air.range - 400.0).abs() < 0.01);
    assert!(air.can_target_air);
    assert!(!air.can_target_ground);

    let chained = gattling_building_ground_weapon(GattlingFireLevel::Base, true);
    assert!((chained.damage - 12.5).abs() < 0.01);

    let mut tags = HashSet::new();
    assert!(!gattling_building_has_chain_guns(&tags));
    tags.insert("Upgrade_ChinaChainGuns".to_string());
    assert!(gattling_building_has_chain_guns(&tags));

    assert_eq!(preferred_gattling_building_slot(false), 0);
    assert_eq!(preferred_gattling_building_slot(true), 1);
}

#[test]
fn patriot_assist_matrix_report() {
    assert!((PATRIOT_REQUEST_ASSIST_RANGE - 200.0).abs() < 0.01);
    assert_eq!(PATRIOT_ASSISTING_CLIP_SIZE, 4);
    assert!((PATRIOT_ASSIST_RANGE - 450.0).abs() < 0.01);
    assert!((PATRIOT_ASSIST_DAMAGE - 25.0).abs() < 0.01);
    assert!((LAZR_PATRIOT_ASSIST_DAMAGE - 35.0).abs() < 0.01);
    assert_eq!(PATRIOT_ASSIST_DELAY_FRAMES, 8);
    assert_eq!(PATRIOT_ASSIST_CLIP_RELOAD_FRAMES, 30);

    assert!(
        (patriot_assist_damage_for_template("AmericaPatriotBattery", None) - 25.0).abs() < 0.01
    );
    assert!(
        (patriot_assist_damage_for_template(
            "Lazr_AmericaPatriotBattery",
            Some(LAZR_PATRIOT_PRIMARY_WEAPON)
        ) - 35.0)
            .abs()
            < 0.01
    );
    assert!(
        (patriot_assist_damage_for_template("SupW_AmericaPatriotBattery", None) - 25.0).abs()
            < 0.01
    );
    assert_eq!(
        patriot_assist_weapon_name_for_template("AmericaPatriotBattery", None),
        PATRIOT_ASSIST_WEAPON
    );
    assert_eq!(
        patriot_assist_weapon_name_for_template(
            "Lazr_AmericaPatriotBattery",
            Some(LAZR_PATRIOT_PRIMARY_WEAPON)
        ),
        LAZR_PATRIOT_ASSIST_WEAPON
    );
    assert_eq!(
        patriot_assist_weapon_name_for_template("SupW_AmericaPatriotBattery", None),
        SUPW_PATRIOT_ASSIST_WEAPON
    );

    let lz = Some(LAZR_PATRIOT_PRIMARY_WEAPON);
    let st = Some(PATRIOT_PRIMARY_WEAPON);
    assert!(patriots_are_assist_equivalent(
        "AmericaPatriotBattery",
        st,
        "USA_Patriot",
        st
    ));
    assert!(patriots_are_assist_equivalent(
        "Lazr_AmericaPatriotBattery",
        lz,
        "TestLazrPatriot",
        lz
    ));
    assert!(!patriots_are_assist_equivalent(
        "AmericaPatriotBattery",
        st,
        "Lazr_AmericaPatriotBattery",
        lz
    ));
    assert!(!patriots_are_assist_equivalent(
        "AmericaPatriotBattery",
        st,
        "SupW_AmericaPatriotBattery",
        None
    ));
    assert!(!patriots_are_assist_equivalent(
        "AmericaPatriotBattery",
        st,
        "ChinaGattlingCannon",
        None
    ));

    assert!(is_patriot_free_to_assist(
        true, true, true, false, false, true
    ));
    assert!(!is_patriot_free_to_assist(
        true, true, true, false, true, true
    )); // mid-assist
    assert!(!is_patriot_free_to_assist(
        true, true, true, false, false, false
    )); // weapon not ready
    assert!(!is_patriot_free_to_assist(
        true, false, true, false, false, true
    )); // not constructed

    assert!(generals_sim::weapon::within_request_assist_range(
        Vec3::ZERO,
        Vec3::new(PATRIOT_REQUEST_ASSIST_RANGE, 0.0, 0.0),
        PATRIOT_REQUEST_ASSIST_RANGE
    ));
    assert!(!generals_sim::weapon::within_request_assist_range(
        Vec3::ZERO,
        Vec3::new(PATRIOT_REQUEST_ASSIST_RANGE + 1.0, 0.0, 0.0),
        PATRIOT_REQUEST_ASSIST_RANGE
    ));
    assert!(!generals_sim::weapon::requests_assistance(0.0, true));
    assert!(is_within_patriot_assist_weapon_range(450.0));
    assert!(!is_within_patriot_assist_weapon_range(451.0));

    let pending = PendingPatriotAssist::new(
        ObjectId(1),
        ObjectId(2),
        ObjectId(3),
        10,
        "AmericaPatriotBattery",
        RETAIL_PATRIOT_ASSIST,
        false,
    );
    assert_eq!(pending.shots_remaining, 4);
    assert_eq!(pending.next_shot_frame, 10);
    assert!((pending.damage() - 25.0).abs() < 0.01);
    assert!(!pending.is_supw());
}

#[test]
fn patriot_laser_arc_segment_report() {
    // Cos arc: mid = ArcHeight, ends = 0.
    assert!((patriot_laser_arc_peak_boost(PATRIOT_LASER_ARC_HEIGHT) - 30.0).abs() < 0.001);
    assert!((patriot_laser_arc_z_boost(0.0, 30.0)).abs() < 0.001);
    assert!((patriot_laser_arc_z_boost(1.0, 30.0)).abs() < 0.001);
    assert!((patriot_laser_arc_z_boost(0.5, 30.0) - 30.0).abs() < 0.001);
    // Quarter points still raised but less than peak.
    let q = patriot_laser_arc_z_boost(0.25, 30.0);
    assert!(q > 0.0 && q < 30.0);

    let from = (0.0_f32, 0.0, 10.0);
    let to = (100.0_f32, 0.0, 10.0);
    let mid = sample_patriot_laser_arc_point(from, to, 0.5, PATRIOT_LASER_ARC_HEIGHT);
    assert!((mid.0 - 50.0).abs() < 0.01);
    assert!(
        (mid.2 - (10.0 + 30.0)).abs() < 0.01,
        "mid Z = base + ArcHeight"
    );

    let (s0, e0) = sample_patriot_laser_arc_segment(
        from,
        to,
        0,
        PATRIOT_LASER_SEGMENTS,
        PATRIOT_LASER_ARC_HEIGHT,
    );
    assert!((s0.0 - 0.0).abs() < 0.01);
    assert!(e0.0 > s0.0);
    // Last segment ends near target.
    let (_s_last, e_last) = sample_patriot_laser_arc_segment(
        from,
        to,
        PATRIOT_LASER_SEGMENTS - 1,
        PATRIOT_LASER_SEGMENTS,
        PATRIOT_LASER_ARC_HEIGHT,
    );
    assert!((e_last.0 - 100.0).abs() < 0.5);
    assert!((e_last.2 - 10.0).abs() < 0.5); // end arc boost ~0

    assert_eq!(PATRIOT_LASER_TEXTURE, "EXBinaryStream32.tga");
    assert!(PATRIOT_LASER_TILE);
    assert!((PATRIOT_LASER_TILING_SCALAR - 0.25).abs() < 0.001);
    assert!((PATRIOT_LASER_INNER_COLOR.1 - 1.0).abs() < 0.001); // green
    assert!((PATRIOT_LASER_INNER_COLOR.3 - 180.0 / 255.0).abs() < 0.001);
    // tileFactor = length/width * aspect * tilingScalar
    // length 100, width 4, aspect 1, scalar 0.25 → 100/4 * 1 * 0.25 = 6.25
    let tf = patriot_laser_texture_tile_factor(100.0, 4.0, 1.0, 0.25);
    assert!((tf - 6.25).abs() < 0.001);
    assert!((patriot_laser_tile_factor_for_length(100.0) - 6.25).abs() < 0.001);
    assert_eq!(patriot_laser_texture_tile_factor(0.0, 4.0, 1.0, 0.25), 0.0);
    assert_eq!(patriot_laser_texture_tile_factor(10.0, 0.0, 1.0, 0.25), 0.0);
    // Ground skim: low arc endpoint raised to ground+2.
    assert!((patriot_laser_ground_skim_z(0.0, 0.0) - 2.0).abs() < 0.001);
    assert!((patriot_laser_ground_skim_z(10.0, 0.0) - 10.0).abs() < 0.001);
    assert!((patriot_laser_ground_skim_z(1.0, 5.0) - 7.0).abs() < 0.001);
    // Full Line3D residual segment list (Segments=20).
    let lines =
        build_patriot_laser_line3d_segments(from, to, PATRIOT_LASER_ARC_HEIGHT, -0.25, 0.0);
    assert_eq!(lines.len(), PATRIOT_LASER_SEGMENTS as usize);
    assert!((lines[0].width - PATRIOT_LASER_INNER_BEAM_WIDTH).abs() < 0.001);
    assert!((lines[0].scroll_offset - (-0.25)).abs() < 0.001);
    assert!(lines[0].tile_factor > 0.0);
    // Endpoints skimmed: start Z at least ground+2.
    assert!(lines[0].start.2 >= PATRIOT_LASER_GROUND_SKIM_PAD - 0.001);
    // Mid segment has elevated arc residual.
    let mid_i = (PATRIOT_LASER_SEGMENTS / 2) as usize;
    assert!(
        lines[mid_i].start.2 > lines[0].start.2,
        "mid segment residual Z must exceed start (arc)"
    );

    // SegLineRenderer residual (CPU UV / polyline feed, not WGPU).
    let seg = build_patriot_seglinerenderer_state(&lines);
    assert_eq!(seg.texture, PATRIOT_LASER_TEXTURE);
    assert!(seg.tile);
    assert!((seg.uv_offset - (-0.25)).abs() < 0.001);
    assert!((seg.width - PATRIOT_LASER_INNER_BEAM_WIDTH).abs() < 0.001);
    assert!((seg.color.1 - 1.0).abs() < 0.001);
    assert!(seg.texture_tile_factor > 0.0);
    // Polyline = first start + each segment end → Segments+1 points.
    assert_eq!(seg.points.len(), PATRIOT_LASER_SEGMENTS as usize + 1);
    assert!((seg.points[0].0 - 0.0).abs() < 0.5);
    assert!((seg.points.last().unwrap().0 - 100.0).abs() < 0.5);
    let direct =
        build_patriot_seglinerenderer_from_beam(from, to, PATRIOT_LASER_ARC_HEIGHT, -0.25, 0.0);
    assert_eq!(direct.points.len(), seg.points.len());
}

#[test]
fn supw_emp_scatter_vs_infantry_peels() {
    assert!((SUPW_EMP_SCATTER_VS_INFANTRY - 10.0).abs() < 0.01);
    let aim = glam::Vec3::new(10.0, 0.0, 20.0);
    let (sc, applied) = supw_emp_scatter_aim(aim, true, 31);
    assert!(applied);
    let d = ((sc.x - aim.x).powi(2) + (sc.z - aim.z).powi(2)).sqrt();
    assert!(d > 0.01 && d <= SUPW_EMP_SCATTER_VS_INFANTRY + 0.01);
    let (nosc, applied2) = supw_emp_scatter_aim(aim, false, 31);
    assert!(!applied2);
    assert_eq!(nosc, aim);
    crate::game_logic::weapon_bootstrap::assert_scatter_miss_is_monotone_in_hit_radius(|r| {
        supw_emp_scatter_misses_infantry(true, 67, r)
    });
    assert!(!supw_emp_scatter_misses_infantry(true, 67, 100.0));
    assert!(!supw_emp_scatter_misses_infantry(false, 67, 0.5));
}
