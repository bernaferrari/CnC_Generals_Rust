use super::*;

#[test]
fn dual_ring_secondary_damage() {
    let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

    let mut health_events = crate::game_logic::HostHealthEvents::default();

    let _combat_serial = combat_test_guard();
    let mut objects = crate::game_logic::HostObjectStore::new();
    let atk = ObjectId(40);
    let near = ObjectId(41);
    let far = ObjectId(42);
    objects.insert(
        near,
        Object::new_simple(
            near,
            crate::game_logic::ObjectType::Infantry,
            "GLARebel".into(),
        ),
    );
    objects.insert(
        far,
        Object::new_simple(
            far,
            crate::game_logic::ObjectType::Infantry,
            "GLARebel".into(),
        ),
    );
    objects
        .get_mut(&near)
        .unwrap()
        .set_position(Vec3::new(5.0, 0.0, 0.0));
    objects
        .get_mut(&far)
        .unwrap()
        .set_position(Vec3::new(18.0, 0.0, 0.0));
    // Pin pick-radius so this case tests ring amounts, not hull slack.
    objects.get_mut(&near).unwrap().display.selection_radius = 0.0;
    objects.get_mut(&far).unwrap().display.selection_radius = 0.0;
    let near0 = objects.get(&near).unwrap().active_body_ledger.health.current;
    let far0 = objects.get(&far).unwrap().active_body_ledger.health.current;

    let mut combat = CombatSystem::new();
    let w = Weapon {
        damage: 100.0,
        splash_radius: 10.0,
        projectile_speed: 0.0,
        ..Weapon::default()
    };
    let pid = combat.fire_projectile_ex(
        Vec3::ZERO,
        Vec3::new(5.0, 0.0, 0.0),
        &w,
        atk,
        Some(near),
        0.0,
        false,
    );
    if let Some(p) = combat.projectile_mut(pid) {
        p.secondary_damage = 25.0;
        p.secondary_damage_radius = 25.0;
        // Primary ring uses explosion_radius from splash_radius.
        p.explosion_radius = 10.0;
    }
    let _ = combat.update_projectiles(
        1.0 / 30.0,
        &mut objects,
        &mut health_events,
        &mut _ownership_output,
    );
    let near1 = objects.get(&near).unwrap().active_body_ledger.health.current;
    let far1 = objects.get(&far).unwrap().active_body_ledger.health.current;
    assert!(
        near1 <= near0 - 99.0,
            "inner ring must take primary damage ({near0}->{near1})"
    );
    assert!(
        far1 <= far0 - 24.0 && far1 > far0 - 99.0,
            "outer ring must take secondary only ({far0}->{far1})"
    );
}

#[test]
fn projectile_with_only_secondary_radius_hits_outer_ring() {
    let _combat_serial = combat_test_guard();
    let mut objects = crate::game_logic::HostObjectStore::new();
    let shooter = ObjectId(140);
    let target = ObjectId(141);
    let outer = ObjectId(142);
    let outside = ObjectId(143);
    for (id, x) in [(target, 5.0), (outer, 20.0), (outside, 27.0)] {
        let mut victim = make_obj(
            "SecondaryOnlyVictim",
            id,
            Team::GLA,
            Vec3::new(x, 0.0, 0.0),
            &[KindOf::Infantry, KindOf::Attackable],
            0.0,
        );
        victim.motion.physics.physics_mass = 1.0;
        victim.motion.shock.resistance = 0.0;
        objects.insert(id, victim);
    }
    let mut combat = CombatSystem::new();
    let projectile = combat.fire_projectile_ex(
        Vec3::ZERO,
        Vec3::new(5.0, 0.0, 0.0),
        &Weapon { damage: 25.0, splash_radius: 0.0, projectile_speed: 0.0, ..Weapon::default() },
        shooter,
        Some(target),
        0.0,
        false,
    );
    let projectile = combat.projectile_mut(projectile).unwrap();
    projectile.secondary_damage = 5.0;
    projectile.secondary_damage_radius = 20.0;
    projectile.shock_wave_amount = 40.0;
    projectile.shock_wave_radius = 100.0;
    projectile.shock_wave_taper_off = 1.0;
    let mut health_events = crate::game_logic::HostHealthEvents::default();
    let mut ownership_events = crate::game_logic::host_owner_log::OwnershipEvents::default();
    combat.update_projectiles(
        1.0 / 30.0,
        &mut objects,
        &mut health_events,
        &mut ownership_events,
    );
    assert_eq!(objects[&target].active_body_ledger.health.current, 175.0);
    assert_eq!(objects[&outer].active_body_ledger.health.current, 195.0);
    let impulse = Vec3::new(40., 40., 0.) * generals_sim::time::LOGIC_FRAMES_PER_SECOND;
    assert!((objects[&outer].motion.physics.pending_velocity_change - impulse).length() < 0.001);
    assert_eq!(objects[&outside].active_body_ledger.health.current, 200.0);
    assert_eq!(objects[&outside].motion.physics.pending_velocity_change, Vec3::ZERO);
}

#[test]
fn shock_wave_pushes_mobile_units_outward() {
    let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

    let mut health_events = crate::game_logic::HostHealthEvents::default();

    let _combat_serial = combat_test_guard();
    let mut objects = crate::game_logic::HostObjectStore::new();
    let atk = ObjectId(50);
    let tgt = ObjectId(51);
    let mut unit = make_obj(
        "GLARebel",
        tgt,
        Team::GLA,
        Vec3::new(5.0, 0.0, 0.0),
        &[KindOf::Infantry, KindOf::Attackable],
        5.0,
    );
    objects.insert(tgt, unit);

    let mut combat = CombatSystem::new();
    let w = Weapon {
        damage: 5.0,
        splash_radius: 20.0,
        projectile_speed: 0.0,
        ..Weapon::default()
    };
    let pid = combat.fire_projectile_ex(
        Vec3::ZERO,
        Vec3::new(5.0, 0.0, 0.0),
        &w,
        atk,
        Some(tgt),
        0.0,
        false,
    );
    if let Some(p) = combat.projectile_mut(pid) {
        p.explosion_radius = 20.0;
        p.shock_wave_amount = 50.0;
        p.shock_wave_radius = 30.0;
        p.shock_wave_taper_off = 0.5;
    }
    let pos0 = objects.get(&tgt).unwrap().get_position();
    let _ = combat.update_projectiles(
        1.0 / 30.0,
        &mut objects,
        &mut health_events,
        &mut _ownership_output,
    );
    let victim = objects.get(&tgt).unwrap();
    assert!(
        victim.is_shock_stunned(),
            "C++ attemptDamage must stun / STUNNED_FLAILING"
    );
    assert!(
        victim.motion.physics.pending_velocity_change.length() > 0.0,
            "shockwave must enter applyForce's acceleration accumulator"
    );
    assert_eq!(
        victim.movement.velocity,
        Vec3::ZERO,
            "shock admission itself must not mutate velocity"
    );
    assert!(
        (victim.get_position() - pos0).length() < 0.01,
        "detonation frame must not nudge position ({pos0:?} -> {:?})",
        victim.get_position()
    );
}

#[test]
fn radius_damage_affects_skips_allies_by_default() {
    let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

    let mut health_events = crate::game_logic::HostHealthEvents::default();

    let _combat_serial = combat_test_guard();
    let mut objects = crate::game_logic::HostObjectStore::new();
    let atk = ObjectId(60);
    let ally = ObjectId(61);
    let enemy = ObjectId(62);
    objects.insert(
        atk,
        make_obj(
            "USA_Ranger",
            atk,
            Team::USA,
            Vec3::ZERO,
            &[KindOf::Infantry, KindOf::Attackable],
            5.0,
        ),
    );
    objects.insert(
        ally,
        make_obj(
            "USA_Ranger",
            ally,
            Team::USA,
            Vec3::new(3.0, 0.0, 0.0),
            &[KindOf::Infantry, KindOf::Attackable],
            5.0,
        ),
    );
    objects.insert(
        enemy,
        make_obj(
            "GLARebel",
            enemy,
            Team::GLA,
            Vec3::new(4.0, 0.0, 0.0),
            &[KindOf::Infantry, KindOf::Attackable],
            5.0,
        ),
    );
    let ally0 = objects.get(&ally).unwrap().active_body_ledger.health.current;
    let enemy0 = objects.get(&enemy).unwrap().active_body_ledger.health.current;

    let mut combat = CombatSystem::new();
    let w = Weapon {
        damage: 40.0,
        splash_radius: 20.0,
        projectile_speed: 0.0,
        ..Weapon::default()
    };
    let pid = combat.fire_projectile_ex(
        Vec3::ZERO,
        Vec3::new(4.0, 0.0, 0.0),
        &w,
        atk,
        Some(enemy),
        0.0,
        false,
    );
    if let Some(p) = combat.projectile_mut(pid) {
        // Weapon.cpp:1080 creates the projectile on the firing player's
        // default team; the splash relationship reads that team.
        p.source_team = Team::USA;
        p.explosion_radius = 20.0;
        p.radius_damage_affects =
            generals_sim::weapon::WeaponAffectsMask::ENEMIES
                | generals_sim::weapon::WeaponAffectsMask::NEUTRALS;
    }
    let _ = combat.update_projectiles(
        1.0 / 30.0,
        &mut objects,
        &mut health_events,
        &mut _ownership_output,
    );
    let ally1 = objects.get(&ally).unwrap().active_body_ledger.health.current;
    let enemy1 = objects.get(&enemy).unwrap().active_body_ledger.health.current;
    assert_eq!(ally1, ally0, "ENEMIES|NEUTRALS INI must skip allies");
    assert!(enemy1 < enemy0 - 1.0, "enemies must take splash");
}

#[test]
fn radius_damage_affects_cpp_default_hits_allies() {
    let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

    let mut health_events = crate::game_logic::HostHealthEvents::default();

    let _combat_serial = combat_test_guard();
    let mut objects = crate::game_logic::HostObjectStore::new();
    let atk = ObjectId(70);
    let ally = ObjectId(71);
    objects.insert(
        atk,
        make_obj(
            "USA_Ranger",
            atk,
            Team::USA,
            Vec3::ZERO,
            &[KindOf::Infantry, KindOf::Attackable],
            5.0,
        ),
    );
    objects.insert(
        ally,
        make_obj(
            "USA_Ranger",
            ally,
            Team::USA,
            Vec3::new(3.0, 0.0, 0.0),
            &[KindOf::Infantry, KindOf::Attackable],
            5.0,
        ),
    );
    let ally0 = objects.get(&ally).unwrap().active_body_ledger.health.current;
    let mut combat = CombatSystem::new();
    let w = Weapon {
        damage: 40.0,
        splash_radius: 20.0,
        projectile_speed: 0.0,
        ..Weapon::default()
    };
    let pid = combat.fire_projectile_ex(
        Vec3::ZERO,
        Vec3::new(3.0, 0.0, 0.0),
        &w,
        atk,
        Some(ally),
        0.0,
        false,
    );
    if let Some(p) = combat.projectile_mut(pid) {
        p.explosion_radius = 20.0;
        p.radius_damage_affects = crate::game_logic::weapon_bootstrap::WEAPON_AFFECTS_DEFAULT;
        p.target_id = None; // splash neighbor, not primary victim
    }
    let _ = combat.update_projectiles(
        1.0 / 30.0,
        &mut objects,
        &mut health_events,
        &mut _ownership_output,
    );
    let ally1 = objects.get(&ally).unwrap().active_body_ledger.health.current;
    assert!(
        ally1 < ally0 - 1.0,
            "C++ default ALLIES|ENEMIES|NEUTRALS must friendly-fire"
    );
}

#[test]
fn radius_damage_affects_not_airborne_skips_significantly_above() {
    let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

    let mut health_events = crate::game_logic::HostHealthEvents::default();

    let _combat_serial = combat_test_guard();
    let mut objects = crate::game_logic::HostObjectStore::new();
    let atk = ObjectId(72);
    let ground = ObjectId(73);
    let high = ObjectId(74);
    objects.insert(
        atk,
        make_obj(
            "USA_Ranger",
            atk,
            Team::USA,
            Vec3::ZERO,
            &[KindOf::Infantry, KindOf::Attackable],
            5.0,
        ),
    );
    objects.insert(
        ground,
        make_obj(
            "GLARebel",
            ground,
            Team::GLA,
            Vec3::new(5.0, 0.0, 0.0),
            &[KindOf::Vehicle, KindOf::Attackable],
            5.0,
        ),
    );
    let mut flyer = make_obj(
        "GLAQuad",
        high,
        Team::GLA,
        Vec3::new(5.0, 12.0, 0.0),
        &[KindOf::Vehicle, KindOf::Attackable],
        5.0,
    );
    flyer.motion.surface.ground_height = 0.0;
    flyer.display.selection_radius = 0.0;
    flyer.template_mut().geometry.geometry_info.authored = true;
    flyer.template_mut().geometry.geometry_info.major_radius = 0.0;
    flyer.template_mut().geometry.geometry_info.geom_type = crate::game_logic::HostGeometryType::Sphere;
    flyer.template_mut().geometry.geometry_info.height = 0.0;
    objects.insert(high, flyer);
    let ground0 = objects.get(&ground).unwrap().active_body_ledger.health.current;
    let high0 = objects.get(&high).unwrap().active_body_ledger.health.current;

    let mut combat = CombatSystem::new();
    let w = Weapon {
        damage: 40.0,
        splash_radius: 20.0,
        projectile_speed: 0.0,
        ..Weapon::default()
    };
    let pid = combat.fire_projectile_ex(
        Vec3::ZERO,
        Vec3::new(5.0, 0.0, 0.0),
        &w,
        atk,
        Some(ground),
        0.0,
        false,
    );
    if let Some(p) = combat.projectile_mut(pid) {
        p.explosion_radius = 20.0;
        p.radius_damage_affects =
            generals_sim::weapon::WeaponAffectsMask::ENEMIES
                | generals_sim::weapon::WeaponAffectsMask::NEUTRALS
                | generals_sim::weapon::WeaponAffectsMask::DOESNT_AFFECT_AIRBORNE;
        p.target_id = None;
    }
    let _ = combat.update_projectiles(
        1.0 / 30.0,
        &mut objects,
        &mut health_events,
        &mut _ownership_output,
    );
    let ground1 = objects.get(&ground).unwrap().active_body_ledger.health.current;
    let high1 = objects.get(&high).unwrap().active_body_ledger.health.current;
    assert!(
        ground1 < ground0 - 1.0,
            "grounded enemy must take splash ({ground0}->{ground1})"
    );
    assert_eq!(
        high1, high0,
            "NOT_AIRBORNE must use isSignificantlyAboveTerrain, not KindOf::Aircraft"
    );
}

#[test]
fn splash_uses_from_bounding_sphere_3d() {
    let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

    let mut health_events = crate::game_logic::HostHealthEvents::default();

    let _combat_serial = combat_test_guard();
    let mut objects = crate::game_logic::HostObjectStore::new();
    let atk = ObjectId(80);
    let building = ObjectId(81);
    let mut bldg = make_obj(
        "ChinaWarFactory",
        building,
        Team::GLA,
        Vec3::new(15.0, 0.0, 0.0),
        &[KindOf::Structure, KindOf::Attackable],
        1.0,
    );
    bldg.template_mut().geometry.geometry_info.authored = true;
    bldg.template_mut().geometry.geometry_info.geom_type = crate::game_logic::HostGeometryType::Sphere;
    bldg.template_mut().geometry.geometry_info.major_radius = 8.0;
    objects.insert(building, bldg);

    let mut combat = CombatSystem::new();
    let w = Weapon {
        damage: 50.0,
        splash_radius: 10.0,
        projectile_speed: 0.0,
        ..Weapon::default()
    };
    let pid = combat.fire_projectile_ex(
        Vec3::ZERO,
        Vec3::new(15.0, 0.0, 0.0),
        &w,
        atk,
        Some(building),
        0.0,
        false,
    );
    if let Some(p) = combat.projectile_mut(pid) {
        p.explosion_radius = 10.0;
    }
    let hp0 = objects.get(&building).unwrap().active_body_ledger.health.current;
    let _ = combat.update_projectiles(
        1.0 / 30.0,
        &mut objects,
        &mut health_events,
        &mut _ownership_output,
    );
    let hp1 = objects.get(&building).unwrap().active_body_ledger.health.current;
    assert!(
        hp1 <= hp0 - 49.0,
            "hull inside ring must take splash ({hp0}->{hp1})"
    );
}

#[test]
fn splash_primary_victim_skips_radius_damage_affects() {
    let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

    let mut health_events = crate::game_logic::HostHealthEvents::default();

    let _combat_serial = combat_test_guard();
    let mut objects = crate::game_logic::HostObjectStore::new();
    let atk = ObjectId(90);
    let ally = ObjectId(91);
    let bystander = ObjectId(92);
    objects.insert(
        atk,
        make_obj(
            "USA_Ranger",
            atk,
            Team::USA,
            Vec3::ZERO,
            &[KindOf::Infantry, KindOf::Attackable],
            5.0,
        ),
    );
    objects.insert(
        ally,
        make_obj(
            "USA_Ranger",
            ally,
            Team::USA,
            Vec3::new(3.0, 0.0, 0.0),
            &[KindOf::Infantry, KindOf::Attackable],
            5.0,
        ),
    );
    objects.insert(
        bystander,
        make_obj(
            "USA_MissileDefender",
            bystander,
            Team::USA,
            Vec3::new(4.0, 0.0, 0.0),
            &[KindOf::Infantry, KindOf::Attackable],
            5.0,
        ),
    );
    let ally0 = objects.get(&ally).unwrap().active_body_ledger.health.current;
    let by0 = objects.get(&bystander).unwrap().active_body_ledger.health.current;

    let mut combat = CombatSystem::new();
    let w = Weapon {
        damage: 40.0,
        splash_radius: 20.0,
        projectile_speed: 0.0,
        ..Weapon::default()
    };
    let pid = combat.fire_projectile_ex(
        Vec3::ZERO,
        Vec3::new(3.0, 0.0, 0.0),
        &w,
        atk,
        Some(ally),
        0.0,
        false,
    );
    if let Some(p) = combat.projectile_mut(pid) {
        // Weapon.cpp:1080 creates the projectile on the firing player's
        // default team; the splash relationship reads that team.
        p.source_team = Team::USA;
        p.explosion_radius = 20.0;
        p.radius_damage_affects =
            generals_sim::weapon::WeaponAffectsMask::ENEMIES
                | generals_sim::weapon::WeaponAffectsMask::NEUTRALS;
    }
    let _ = combat.update_projectiles(
        1.0 / 30.0,
        &mut objects,
        &mut health_events,
        &mut _ownership_output,
    );
    let ally1 = objects.get(&ally).unwrap().active_body_ledger.health.current;
    let by1 = objects.get(&bystander).unwrap().active_body_ledger.health.current;
    assert!(
        ally1 < ally0 - 1.0,
            "intended ally must take splash ({ally0}->{ally1})"
    );
    assert_eq!(by1, by0, "bystander ally must still be skipped");
}

#[test]
fn moving_self_damage_uses_projectile_pose_and_clears_primary_victim() {
    let objects = crate::game_logic::HostObjectStore::new();
    let mut projectile = Projectile::new(
        ObjectId(190),
        Vec3::new(3.0, 0.0, 0.0),
        Vec3::new(80.0, 0.0, 0.0),
        40.0,
        DamageType::Explosive,
        ObjectId(191),
        Some(ObjectId(192)),
    );
    let impact = Vec3::new(80.0, 0.0, 0.0);
    projectile.damage_at_self = true;
    let event = CombatSystem::splash_area_event(&projectile, objects.read(), impact, true);
    let area = AreaDamage::new(&event, objects.read()).unwrap();
    assert_eq!(area.position, projectile.position);
    assert_eq!(area.primary_victim, None);

    projectile.damage_at_self = false;
    let event = CombatSystem::splash_area_event(&projectile, objects.read(), impact, true);
    let ordinary = AreaDamage::new(&event, objects.read()).unwrap();
    assert_eq!(ordinary.position, impact);
    assert_eq!(ordinary.primary_victim, Some(ObjectId(192)));
}

#[test]
fn moving_splash_applies_kills_self_to_projectile_and_spares_launcher() {
    let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

    let mut health_events = crate::game_logic::HostHealthEvents::default();

    let _combat_serial = combat_test_guard();
    let mut objects = crate::game_logic::HostObjectStore::new();
    let atk = ObjectId(100);
    let enemy = ObjectId(101);
    objects.insert(
        atk,
        make_obj(
            "GLADemoTruck",
            atk,
            Team::GLA,
            Vec3::ZERO,
            &[KindOf::Vehicle, KindOf::Attackable],
            5.0,
        ),
    );
    objects.insert(
        enemy,
        make_obj(
            "USA_Ranger",
            enemy,
            Team::USA,
            Vec3::new(3.0, 0.0, 0.0),
            &[KindOf::Infantry, KindOf::Attackable],
            5.0,
        ),
    );
    let mut combat = CombatSystem::new();
    let w = Weapon {
        damage: 10.0,
        splash_radius: 20.0,
        projectile_speed: 0.0,
        ..Weapon::default()
    };
    let pid = combat.fire_projectile_ex(
        Vec3::ZERO,
        Vec3::new(3.0, 0.0, 0.0),
        &w,
        atk,
        Some(enemy),
        0.0,
        false,
    );
    // Weapon.cpp:1321 compares the victim to the detonating Object.
    // Install that source separately from its producer. The fixture's
    // normal health exceeds the weapon's authored splash damage.
    objects.insert(pid, make_obj(
        "DetonatingShell", pid, Team::GLA, Vec3::new(3.0, 0.0, 0.0),
        &[KindOf::Projectile], 5.0,
    ));
    let launcher_health = objects[&atk].active_body_ledger.health.current;
    let projectile = combat.projectile_mut(pid).unwrap();
    projectile.damage_type = DamageType::Unresistable;
    projectile.explosion_radius = 20.0;
    projectile.source_team = Team::GLA;
    projectile.radius_damage_affects =
        generals_sim::weapon::WeaponAffectsMask::ENEMIES
            | generals_sim::weapon::WeaponAffectsMask::NEUTRALS
            | generals_sim::weapon::WeaponAffectsMask::KILLS_SELF;
    let _ = combat.update_projectiles(
        1.0 / 30.0,
        &mut objects,
        &mut health_events,
        &mut _ownership_output,
    );
    assert!(!objects[&pid].is_alive());
    assert_eq!(objects[&atk].active_body_ledger.health.current, launcher_health);
}

#[test]
fn directional_splash_cone_skips_behind_source() {
    use super::super::leftover_radius_damage_cone_allows;
    let source = Vec3::new(0.0, 0.0, 0.0);
    let facing = (1.0_f32, 0.0_f32); // +X
    let ahead = Vec3::new(10.0, 0.0, 0.0);
    let behind = Vec3::new(-10.0, 0.0, 0.0);
    let narrow = 0.1_f32;
    assert!(leftover_radius_damage_cone_allows(
        narrow,
        Some(source),
        Some(facing),
        ahead,
    ));
    assert!(!leftover_radius_damage_cone_allows(
        narrow,
        Some(source),
        Some(facing),
        behind,
    ));
    assert!(leftover_radius_damage_cone_allows(
        std::f32::consts::PI,
        Some(source),
        Some(facing),
        behind,
    ));
    assert!(
        !leftover_radius_damage_cone_allows(narrow, None, Some(facing), ahead),
            "missing source must skip when directional"
    );
}

#[test]
fn splash_template_equivalence_is_case_insensitive_and_rejects_empty() {
    use crate::game_logic::weapon_bootstrap::splash_templates_equivalent;
    assert!(splash_templates_equivalent("AmericaTankCrusader", "americatankcrusader"));
    assert!(!splash_templates_equivalent("", "AmericaTankCrusader"));
    assert!(!splash_templates_equivalent("AmericaTankCrusader", ""));
    assert!(!splash_templates_equivalent(
        "AmericaTankCrusader",
            "AmericaInfantryRanger"
    ));
}

#[test]
fn dense_battle_splash_refreshes_movers_and_preserves_registration_order() {
    let mut world = GameLogic::new();
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Classic;
    let origin = Vec3::new(100., 0., 100.);
    let far = origin + Vec3::X * 1200.;
    for raw in 1..=512 {
        let id = ObjectId(raw);
        world.objects.insert(id, make_obj("Reserve", id, Team::USA, far, &[KindOf::Infantry], 2.));
    }
    // A large hull enters the circle even though its center is well outside.
    let hull = ObjectId(92);
    world.objects[&hull].display.selection_radius = 105.;
    world.objects[&hull].set_position(origin + Vec3::X * 100.);
    let mover = ObjectId(499);
    let mut shot = Projectile::new(ObjectId(520), origin, origin, 50., DamageType::Explosive, ObjectId(521), None);
    shot.explosion_radius = 12.;
    let event = CombatSystem::splash_area_event(&shot, world.objects.read(), origin, true);
    let area = AreaDamage::new(&event, world.objects.read()).unwrap();
    let check = |world: &mut GameLogic, expected: &[ObjectId]| {
        let contacts = area.contacts(world, None);
        assert_eq!(
            contacts
                .hits
                .iter()
                .map(|hit| hit.actor.id())
                .collect::<Vec<_>>(),
            expected
        );
        assert_eq!(world.objects.splash_candidates(origin, 12., None), expected);
    };
    check(&mut world, &[hull]);
    world.objects.get_mut(&mover).unwrap().set_position(origin);
    check(&mut world, &[mover, hull]);
    world.objects[&mover].set_position(far);
    check(&mut world, &[hull]);
    world.objects.remove(&hull);
    let replacement = ObjectId(600);
    world.objects.insert(replacement, make_obj("Scout", replacement, Team::USA, origin, &[KindOf::Infantry], 1.));
    check(&mut world, &[replacement]);
}

#[test]
fn dense_battle_swept_blast_keeps_movers_displaced_again_after_the_tick() {
    let mut world = GameLogic::new();
    world.rules.motion_rules = generals_sim::world_rules::MotionRules::Classic;
    let origin = Vec3::X * 400.;
    let mut travel = crate::game_logic::game_logic::FrameTravel::default();
    for raw in 1..=256 {
        let id = ObjectId(raw);
        let start = if raw == 1 { origin - Vec3::X * 30. } else { Vec3::Z * 900. };
        let mut body = make_obj("Runner", id, Team::USA, start, &[KindOf::Infantry], 1.);
        travel.observe(&body);
        body.set_position(start + Vec3::X * 60.);
        world.objects.insert(id, body);
    }
    travel.finish(&mut world.objects);
    let mut shot = Projectile::new(ObjectId(520), origin, origin, 50., DamageType::Explosive, ObjectId(521), None);
    shot.explosion_radius = 12.;
    let event = CombatSystem::splash_area_event(&shot, world.objects.read(), origin, true);
    let area = AreaDamage::new(&event, world.objects.read()).unwrap();
    let mover = ObjectId(1);
    assert_eq!(world.objects.splash_candidates(origin, 12., travel.splash_reach()), [mover]);
    assert!(area.contacts(&mut world, None).hits.is_empty());
    let hits = area.contacts(&mut world, Some((&travel, 0.5))).hits;
    assert_eq!(hits.len(), 1);
    assert_eq!((hits[0].actor.id(), hits[0].position), (mover, origin));
    world.objects[&mover].set_position(origin + Vec3::X * 270.);
    assert!(area.contacts(&mut world, None).hits.is_empty());
    let hits = area.contacts(&mut world, Some((&travel, 0.1))).hits;
    assert_eq!(hits.len(), 1);
    assert_eq!((hits[0].actor.id(), hits[0].position), (mover, origin));

    // A preceding hit can kill this unit and install another at the same ID.
    // The new actor must not inherit either the old hit or its post-body impulse.
    let original = world.objects.remove(&mover).unwrap();
    world.objects.insert(mover, original);
    assert!(world.objects.resolve(&hits[0].actor).is_none());
    assert!(world.objects.get(&mover).is_some());
}
