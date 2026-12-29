use super::*;

#[test]
fn projectile_collides_mask_gates_structure_intercept() {
    let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

    let mut health_events = crate::game_logic::HostHealthEvents::default();

    let _combat_serial = combat_test_guard();

    let mut objects = crate::game_logic::HostObjectStore::new();
    let atk = ObjectId(70);
    let wall = ObjectId(71);
    let tgt = ObjectId(72);
    objects.insert(
        atk,
        make_obj(
            "Atk",
            atk,
            Team::USA,
            Vec3::new(0.0, 5.0, 0.0),
            &[KindOf::Infantry, KindOf::Attackable],
            5.0,
        ),
    );
    objects.insert(
        wall,
        make_obj(
            "Wall",
            wall,
            Team::Neutral,
            Vec3::new(40.0, 0.0, 0.0),
            &[KindOf::Structure],
            20.0,
        ),
    );
    objects.insert(
        tgt,
        make_obj(
            "Tgt",
            tgt,
            Team::GLA,
            Vec3::new(80.0, 5.0, 0.0),
            &[KindOf::Infantry, KindOf::Attackable],
            5.0,
        ),
    );
    let wall0 = objects.get(&wall).unwrap().active_body_ledger.health.current;
    let tgt0 = objects.get(&tgt).unwrap().active_body_ledger.health.current;

    let mut combat = CombatSystem::new();
    let w = Weapon {
        damage: 50.0,
        projectile_speed: 500.0,
        ..Weapon::default()
    };
    // No structure collide (laser-like).
    let pid = combat.fire_projectile_ex(
        Vec3::new(0.0, 5.0, 0.0),
        Vec3::new(80.0, 5.0, 0.0),
        &w,
        atk,
        Some(tgt),
        500.0,
        false,
    );
    if let Some(p) = combat.projectile_mut(pid) {
        p.projectile_collides = 0;
    }
    for _ in 0..60 {
        let _ = combat.update_projectiles(
            1.0 / 30.0,
            &mut objects,
            &mut health_events,
            &mut _ownership_output,
        );
        if combat.projectile_count() == 0 {
            break;
        }
    }
    let wall1 = objects.get(&wall).unwrap().active_body_ledger.health.current;
    let tgt1 = objects.get(&tgt).unwrap().active_body_ledger.health.current;
    assert_eq!(wall1, wall0, "mask=0 must not intercept structure");
    assert!(
        tgt1 < tgt0 - 1.0,
            "projectile must reach target when collides mask empty"
    );
}

#[test]
fn scatter_radius_offsets_aim_and_clears_target() {
    let mut combat = CombatSystem::new();
    let _combat_serial = combat_test_guard();
    let mut objects = crate::game_logic::HostObjectStore::new();
    let atk = ObjectId(80);
    let tgt = ObjectId(81);
    objects.insert(
        tgt,
        make_obj(
            "GLARebel",
            tgt,
            Team::GLA,
            Vec3::new(50.0, 0.0, 0.0),
            &[KindOf::Infantry, KindOf::Attackable],
            5.0,
        ),
    );
    queue_projectile(&mut combat, PendingProjectile {
        shooter_id: atk,
        shooter_pos: Vec3::ZERO,
        self_damage_position: None,
        selected_weapon_is_laser: false,
        stream_binding: None,
        source_context: None,
        target_id: Some(tgt),
        target_pos: Some(Vec3::new(50.0, 0.0, 0.0)),
        damage: 10.0,
        speed: 200.0,
        speed_unit: ProjectileSpeedUnit::DistancePerSecond,
        splash_radius: 0.0,
        is_homing: false,
        damage_type: DamageType::Bullet,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType::Normal,
        projectile_object_name: "GenericTankShell".into(),

        projectile_lifecycle: None,
        fire_fx_name: String::new(),
        fire_ocl_name: String::new(),
        detonation_fx_name: String::new(),
        detonation_ocl_name: String::new(),
        exhaust_name: String::new(),
        secondary_damage: 0.0,
        secondary_damage_radius: 0.0,
        shock_wave_amount: 0.0,
        shock_wave_radius: 0.0,
        shock_wave_taper_off: 0.0,
        radius_damage_angle: std::f32::consts::PI,
        radius_damage_affects:
            generals_sim::weapon::WeaponAffectsMask::ENEMIES
                | generals_sim::weapon::WeaponAffectsMask::NEUTRALS,
        projectile_collides: crate::game_logic::weapon_bootstrap::PROJECTILE_COLLIDE_DEFAULT,
        scatter_radius: 10.0,
        scatter_table_offset: None,
        min_weapon_speed: 0.0,
        scale_weapon_speed: false,
        attack_range: 0.0,
        min_attack_range: 0.0,
        historic_weapon_key: String::new(),
        damage_status_type: None,
        historic_bonus_time_frames: 0,
        historic_bonus_count: 0,
        historic_bonus_radius: 0.0,
        historic_bonus_weapon: String::new(),
        die_on_detonate: false,
    });
    drain_pending_projectiles(
        &mut combat,
        objects.read(),
        0,
        &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
    );
    let snaps: Vec<_> = combat.projectiles_snapshot();
    assert_eq!(snaps.len(), 1);
    // Target cleared when scatter applied.
    assert!(snaps[0].target_id.is_none());
    // Aim point moved off exact target.
    let aim = snaps[0].target_position;
    let d = (aim - Vec3::new(50.0, 0.0, 0.0)).length();
    assert!(d > 0.01 && d <= 10.0 + 1e-2, "scatter offset length {d}");
}

#[test]
fn scale_weapon_speed_slows_close_shots() {
    let mut combat = CombatSystem::new();
    let _combat_serial = combat_test_guard();
    let mut objects = crate::game_logic::HostObjectStore::new();
    let atk = ObjectId(90);
    let tgt = ObjectId(91);
    // Place target at firebase min range (50).
    objects.insert(
        tgt,
        make_obj(
            "GLATunnelNetwork",
            tgt,
            Team::GLA,
            Vec3::new(50.0, 0.0, 0.0),
            &[KindOf::Structure, KindOf::Attackable],
            20.0,
        ),
    );
    queue_projectile(&mut combat, PendingProjectile {
        shooter_id: atk,
        shooter_pos: Vec3::ZERO,
        self_damage_position: None,
        selected_weapon_is_laser: false,
        stream_binding: None,
        source_context: None,
        target_id: Some(tgt),
        target_pos: Some(Vec3::new(50.0, 0.0, 0.0)),
        damage: 50.0,
        speed: 300.0,
        speed_unit: ProjectileSpeedUnit::DistancePerSecond,
        splash_radius: 10.0,
        is_homing: false,
        damage_type: DamageType::Explosive,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType::Normal,
        projectile_object_name: "GenericTankShell".into(),

        projectile_lifecycle: None,
        fire_fx_name: String::new(),
        fire_ocl_name: String::new(),
        detonation_fx_name: String::new(),
        detonation_ocl_name: String::new(),
        exhaust_name: String::new(),
        secondary_damage: 0.0,
        secondary_damage_radius: 0.0,
        shock_wave_amount: 0.0,
        shock_wave_radius: 0.0,
        shock_wave_taper_off: 0.0,
        radius_damage_angle: std::f32::consts::PI,
        radius_damage_affects:
            generals_sim::weapon::WeaponAffectsMask::ENEMIES
                | generals_sim::weapon::WeaponAffectsMask::NEUTRALS,
        projectile_collides: crate::game_logic::weapon_bootstrap::PROJECTILE_COLLIDE_DEFAULT,
        scatter_radius: 0.0,
        scatter_table_offset: None,
        min_weapon_speed: 75.0,
        scale_weapon_speed: true,
        attack_range: 375.0,
        min_attack_range: 50.0,
        historic_weapon_key: String::new(),
        damage_status_type: None,
        historic_bonus_time_frames: 0,
        historic_bonus_count: 0,
        historic_bonus_radius: 0.0,
        historic_bonus_weapon: String::new(),
        die_on_detonate: false,
    });
    drain_pending_projectiles(
        &mut combat,
        objects.read(),
        0,
        &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
    );
    let snaps: Vec<_> = combat.projectiles_snapshot();
    assert_eq!(snaps.len(), 1);
    assert!(
        (snaps[0].speed - 76.71756).abs() < 1e-3,
        "close lob speed {}, want rationalized-min ~76.71756",
        snaps[0].speed
    );

    // Far shot at max range → full speed.
    let mut combat2 = CombatSystem::new();
    queue_projectile(&mut combat2, PendingProjectile {
        shooter_id: atk,
        shooter_pos: Vec3::ZERO,
        self_damage_position: None,
        selected_weapon_is_laser: false,
        stream_binding: None,
        source_context: None,
        target_id: None,
        target_pos: Some(Vec3::new(375.0, 0.0, 0.0)),
        damage: 50.0,
        speed: 300.0,
        speed_unit: ProjectileSpeedUnit::DistancePerSecond,
        splash_radius: 10.0,
        is_homing: false,
        damage_type: DamageType::Explosive,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType::Normal,
        projectile_object_name: "GenericTankShell".into(),

        projectile_lifecycle: None,
        fire_fx_name: String::new(),
        fire_ocl_name: String::new(),
        detonation_fx_name: String::new(),
        detonation_ocl_name: String::new(),
        exhaust_name: String::new(),
        secondary_damage: 0.0,
        secondary_damage_radius: 0.0,
        shock_wave_amount: 0.0,
        shock_wave_radius: 0.0,
        shock_wave_taper_off: 0.0,
        radius_damage_angle: std::f32::consts::PI,
        radius_damage_affects:
            generals_sim::weapon::WeaponAffectsMask::ENEMIES
                | generals_sim::weapon::WeaponAffectsMask::NEUTRALS,
        projectile_collides: crate::game_logic::weapon_bootstrap::PROJECTILE_COLLIDE_DEFAULT,
        scatter_radius: 0.0,
        scatter_table_offset: None,
        min_weapon_speed: 75.0,
        scale_weapon_speed: true,
        attack_range: 375.0,
        min_attack_range: 50.0,
        historic_weapon_key: String::new(),
        damage_status_type: None,
        historic_bonus_time_frames: 0,
        historic_bonus_count: 0,
        historic_bonus_radius: 0.0,
        historic_bonus_weapon: String::new(),
        die_on_detonate: false,
    });
    drain_pending_projectiles(
        &mut combat2,
        objects.read(),
        0,
        &crate::game_logic::projectile_definitions::fixture_projectile_definitions(),
    );
    let snaps2: Vec<_> = combat2.projectiles_snapshot();
    assert_eq!(snaps2.len(), 1);
    assert!(
        (snaps2[0].speed - 300.0).abs() < 1e-2,
        "far lob speed {}, want ~300",
        snaps2[0].speed
    );
}

#[test]
fn scaled_shell_speed_uses_selected_launch_position() {
    let _combat_serial = combat_test_guard();
    let common = std::sync::Arc::new(game_engine::common::common_services::CommonServices::new());
    game_engine::common::common_services::with_common_services(&common, || {
        let source = crate::game_logic::game_logic::accepted_projectile_owner_tests
            ::patriot_retail_battery_tests::base_ini("Object/WeaponObjects.ini");
        let mut lines = source.lines().skip_while(|line| !line.trim().eq_ignore_ascii_case("Object GenericTankShell"));
        let mut definition = String::new();
        for line in &mut lines {
            definition.push_str(line);
            definition.push('\n');
            if line.trim_end().eq_ignore_ascii_case("End") {
                break;
            }
        }
        let mut parser = crate::assets::IniParser::new();
        parser.parse_ini_content(&definition, "retail-WeaponObjects.ini").unwrap();
        let shell = parser.get_definition("GenericTankShell").expect("retail shell");
        let mut definitions = crate::game_logic::projectile_definitions::ProjectileDefinitions::default();
        let gravity = crate::game_logic::physics_rules::default_host_physics_rules().gravity;
        assert!(definitions.admit_definition("GenericTankShell", shell, gravity).unwrap());
        assert!(matches!(
            &definitions.get("GenericTankShell").unwrap().flight,
            crate::game_logic::weapon_bootstrap::HostProjectileFlight::Dumb(_)
        ));

        let mut combat = CombatSystem::new();
        let mut objects = crate::game_logic::HostObjectStore::new();
        let target = ObjectId(91);
        let mut template = ThingTemplate::new("ShellTarget");
        template.geometry.geometry_info = crate::game_logic::HostGeometryInfo {
            geom_type: crate::game_logic::HostGeometryType::Box,
            height: 20.0,
            ..Default::default()
        };
        let mut victim = Object::new(template, target, Team::GLA);
        victim.set_position(Vec3::new(275.0, 0.0, 0.0));
        objects.insert(target, victim);
        let mut shot = lifecycle_test_pending_projectile(
            "GenericTankShell", Some(target), Vec3::new(275.0, 0.0, 0.0),
        );
        shot.speed = 300.0;
        shot.min_weapon_speed = 75.0;
        shot.scale_weapon_speed = true;
        shot.attack_range = 375.0;
        shot.min_attack_range = 50.0;
        shot.source_context.as_mut().unwrap().launch_transform =
            Some(glam::Mat4::from_translation(Vec3::new(225.0, 0.0, 0.0)));
        queue_projectile(&mut combat, shot);
        drain_pending_projectiles(&mut combat, objects.read(), 0, &definitions);
        let shots = combat.projectiles_snapshot();
        assert_eq!(shots.len(), 1);
        let shot = shots[0];
        assert_eq!(shot.position, Vec3::new(225.0, 0.0, 0.0));
        assert!((shot.speed - 76.71756).abs() < 0.001);
        assert!(matches!(&shot.flight, Some(crate::game_logic::weapon_bootstrap::HostProjectileFlight::Dumb(_))));
        assert_eq!(shot.flight_runtime.path_start, Vec3::new(225.0, 0.0, 0.0));
        assert_eq!(shot.flight_runtime.path_end, Vec3::new(275.0, 10.0, 0.0));
        assert!(!shot.flight_runtime.path.is_empty(), "retail shell binds its Bezier flight");
    });
}
