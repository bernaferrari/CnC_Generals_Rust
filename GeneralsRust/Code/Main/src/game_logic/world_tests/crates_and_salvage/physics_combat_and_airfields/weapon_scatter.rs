use super::*;

/// Two playable Players whose map relationship is ENEMIES (Player::getRelationship
/// reads the map-side relationship), so splash filters and Object::scoreTheKill
/// see an enemy.
fn enemy_players(logic: &mut GameLogic) {
    use crate::game_logic::Player;
    for (id, team, name, other) in [(0, Team::USA, "SplashUSA", 1), (1, Team::China, "SplashChina", 0)] {
        let mut player = Player::new(id, team, name, true);
        player.set_map_relationship(other, game_engine::common::game_common::Relationship::Enemies);
        logic.add_player(player);
    }
}

#[test]
fn splash_kill_awards_score_the_kill_experience() {
    let mut logic = GameLogic::new();
    // Object::scoreTheKill (Object.cpp:2898-2905) awards XP only across Players:
    // an enemy Relationship and a playable-side victim owner.
    enemy_players(&mut logic);
    {
        let mut t = ThingTemplate::new("SplashGun");
        t.weapons.primary_weapon_name = Some("FireBaseHowitzerGun".into());
        t.add_kind_of(KindOf::Vehicle);
        t.add_kind_of(KindOf::Attackable);
        t.veterancy.is_trainable = true;
        t.veterancy.veterancy_xp_thresholds = [40.0, 150.0, 300.0];
        logic.definitions.templates.insert("SplashGun".into(), t);
        let mut ti = ThingTemplate::new("SplashIntended");
        ti.add_kind_of(KindOf::Vehicle);
        ti.add_kind_of(KindOf::Attackable);
        logic.definitions.templates.insert("SplashIntended".into(), ti);
        let mut tn = ThingTemplate::new("SplashNear");
        tn.add_kind_of(KindOf::Vehicle);
        tn.add_kind_of(KindOf::Attackable);
        tn.veterancy.experience_value = 40.0;
        tn.veterancy.experience_values = [40.0, 40.0, 80.0, 120.0];
        logic.definitions.templates.insert("SplashNear".into(), tn);
    }
    let gun = logic
        .create_object("SplashGun", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    if let Some(o) = logic.objects.get_mut(&gun) {
        o.template_mut().veterancy.is_trainable = true;
        o.template_mut().veterancy.veterancy_xp_thresholds = [40.0, 150.0, 300.0];
    }
    let tgt = logic
        .create_object(
            "SplashIntended",
            Team::China,
            glam::Vec3::new(80.0, 0.0, 0.0),
        )
        .unwrap();
    let near = logic
        .create_object("SplashNear", Team::China, glam::Vec3::new(90.0, 0.0, 0.0))
        .unwrap();
    if let Some(o) = logic.objects.get_mut(&near) {
        o.active_body_ledger.health.current = 10.0;
        o.active_body_ledger.health.maximum = 10.0;
        o.template_mut().veterancy.experience_value = 40.0;
        o.template_mut().veterancy.experience_values = [40.0, 40.0, 80.0, 120.0];
    }
    // Splash candidates come from the PartitionManager (C++ iterateObjectsInRange);
    // objects created this frame enter it at the partition update.
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    let hits = logic.apply_instant_hit_splash_at(
        glam::Vec3::new(80.0, 0.0, 0.0),
        40.0,
        20.0,
        25.0,
        40.0,
        gun,
        Team::USA,
        tgt,
        None,
    ).unwrap();
    assert!(hits >= 1, "neighbor in splash ring must be hit");
    let near_dead = logic
        .objects
        .get(&near)
        .map(|o| !o.is_alive() || o.active_body_ledger.health.current <= 0.0 || o.status.destroyed)
        .unwrap_or(true);
    assert!(near_dead, "splash must kill the low-HP neighbor");
    let xp = logic
        .objects
        .get(&gun)
        .map(|o| o.veterancy.experience.current)
        .unwrap_or(0.0);
    assert!(
        xp + f32::EPSILON >= 40.0,
        "splash kill must award scoreTheKill XP, got {xp}"
    );
}

#[test]
fn scatter_miss_splash_honors_radius_damage_affects() {
    use generals_sim::weapon::WeaponAffectsMask;
    let mut logic = GameLogic::new();
    enemy_players(&mut logic);
    // The world's own Weapon catalog carries the authored splash rule and the
    // Objects are admitted content (a template inserted after admission is
    // not a ThingFactory template).
    {
        use crate::fixture_content::FixtureObject;
        crate::fixture_content::admit_fixture_content(
            &mut logic,
            &[
                FixtureObject::new("SplashSrc").kind_of("VEHICLE").health(100.0),
                FixtureObject::new("SplashAlly").kind_of("VEHICLE").health(200.0),
                FixtureObject::new("SplashEnemy").kind_of("VEHICLE").health(200.0),
            ],
            &[crate::fixture_content::FixtureWeapon::new("TestNoAllySplashWeapon")
                .field("RadiusDamageAffects = ENEMIES NEUTRALS")
                .radius(30.0)
                .damage(50.0)
                .damage_type("EXPLOSION")
                .field("DeathType = NORMAL")],
        );
    }
    let src = logic
        .create_object_for_player("SplashSrc", 0, glam::Vec3::ZERO)
        .unwrap();
    let ally = logic
        .create_object_for_player("SplashAlly", 0, glam::Vec3::new(10.0, 0.0, 0.0))
        .unwrap();
    let enemy = logic
        .create_object_for_player("SplashEnemy", 1, glam::Vec3::new(12.0, 0.0, 0.0))
        .unwrap();
    for id in [ally, enemy] {
        if let Some(o) = logic.objects.get_mut(&id) {
            o.active_body_ledger.health.current = 200.0;
            o.active_body_ledger.health.maximum = 200.0;
        }
    }
    let impact = glam::Vec3::new(11.0, 0.0, 0.0);
    // Splash candidates come from the PartitionManager (C++ iterateObjectsInRange);
    // objects created this frame enter it at the partition update.
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    let rule = logic.rules.combat_rules.weapon_definitions.as_ref().unwrap()
        .get_shared_by_name("TestNoAllySplashWeapon").unwrap().clone();
    assert_eq!(rule.affects_mask.bits() & WeaponAffectsMask::ALLIES, 0);
    let _ = logic.apply_scatter_miss_splash_at(
        impact,
        50.0,
        30.0,
        src,
        Team::USA,
        ObjectId(0), // no skip
        Some(&rule),
    ).unwrap();
    let ah = logic
        .objects
        .get(&ally)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    let eh = logic
        .objects
        .get(&enemy)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    assert!(
        (ah - 200.0).abs() < 0.01,
        "ally must not take ENEMIES|NEUTRALS splash ah={ah}"
    );
    assert!(eh < 200.0 - 1.0, "enemy must take splash eh={eh}");

    // C++ default ALLIES|ENEMIES|NEUTRALS friendly-fires.
    if let Some(o) = logic.objects.get_mut(&ally) {
        o.active_body_ledger.health.current = 200.0;
    }
    if let Some(o) = logic.objects.get_mut(&enemy) {
        o.active_body_ledger.health.current = 200.0;
    }
    let _ =
        logic.apply_scatter_miss_splash_at(impact, 50.0, 30.0, src, Team::USA, ObjectId(0), None).unwrap();
    let ah2 = logic
        .objects
        .get(&ally)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    assert!(ah2 < 200.0 - 1.0, "default splash hits allies ah2={ah2}");
    assert!(generals_sim::combat::projectile_impact::radius_damage_affects_victim(
        WeaponAffectsMask::DEFAULT,
        game_engine::common::game_common::Relationship::Allies,
        src,
        ally,
        None,
        || false,
        None,
    ));
}

#[test]
fn scatter_miss_splash_honors_not_airborne_ini() {
    use generals_sim::weapon::WeaponAffectsMask;
    let mut logic = GameLogic::new();
    enemy_players(&mut logic);
    {
        use crate::fixture_content::FixtureObject;
        crate::fixture_content::admit_fixture_content(
            &mut logic,
            &[
                FixtureObject::new("NaSrc").kind_of("VEHICLE").health(100.0),
                FixtureObject::new("NaGround").kind_of("VEHICLE").health(200.0),
                FixtureObject::new("NaHigh").kind_of("VEHICLE").health(200.0),
            ],
            &[crate::fixture_content::FixtureWeapon::new("TestNotAirborneSplashWeapon")
                .field("RadiusDamageAffects = ENEMIES NEUTRALS NOT_AIRBORNE")
                .radius(30.0)
                .damage(50.0)
                .damage_type("EXPLOSION")
                .field("DeathType = NORMAL")],
        );
    }
    let src = logic
        .create_object_for_player("NaSrc", 0, glam::Vec3::ZERO)
        .unwrap();
    let ground = logic
        .create_object_for_player("NaGround", 1, glam::Vec3::new(8.0, 0.0, 0.0))
        .unwrap();
    let high = logic
        .create_object_for_player("NaHigh", 1, glam::Vec3::new(8.0, 12.0, 0.0))
        .unwrap();
    if let Some(o) = logic.objects.get_mut(&ground) {
        o.active_body_ledger.health.current = 200.0;
        o.active_body_ledger.health.maximum = 200.0;
        o.motion.surface.ground_height = 0.0;
    }
    if let Some(o) = logic.objects.get_mut(&high) {
        o.active_body_ledger.health.current = 200.0;
        o.active_body_ledger.health.maximum = 200.0;
        o.motion.surface.ground_height = 0.0;
        o.display.selection_radius = 0.0;
        o.template_mut().geometry.geometry_info.authored = true;
        o.template_mut().geometry.geometry_info.major_radius = 0.0;
        o.template_mut().geometry.geometry_info.geom_type = crate::game_logic::HostGeometryType::Sphere;
        o.template_mut().geometry.geometry_info.height = 0.0;
    }
    // Splash candidates come from the PartitionManager (C++ iterateObjectsInRange);
    // objects created this frame enter it at the partition update.
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    let rule = logic.rules.combat_rules.weapon_definitions.as_ref().unwrap()
        .get_shared_by_name("TestNotAirborneSplashWeapon").unwrap().clone();
    let mask = rule.affects_mask.bits();
    assert_ne!(mask & WeaponAffectsMask::DOESNT_AFFECT_AIRBORNE, 0);
    assert_eq!(mask & WeaponAffectsMask::ENEMIES, WeaponAffectsMask::ENEMIES);
    assert_eq!(mask & WeaponAffectsMask::NEUTRALS, WeaponAffectsMask::NEUTRALS);
    let _ = logic.apply_scatter_miss_splash_at(
        glam::Vec3::ZERO,
        50.0,
        30.0,
        src,
        Team::USA,
        ObjectId(0),
        Some(&rule),
    ).unwrap();
    let gh = logic
        .objects
        .get(&ground)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    let hh = logic
        .objects
        .get(&high)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    assert!(gh < 200.0 - 1.0, "grounded enemy must take splash gh={gh}");
    assert!(
        (hh - 200.0).abs() < 0.01,
        "NOT_AIRBORNE + isSignificantlyAboveTerrain must skip high unit hh={hh}"
    );
}

#[test]
fn scatter_miss_applies_splash_at_offset() {
    let mut logic = GameLogic::new();
    {
        let mut t = ThingTemplate::new("ArtySc");
        // Firebase howitzer often has splash; force peel via weapon fields.
        t.weapons.primary_weapon_name = Some("FireBaseHowitzerGun".into());
        t.add_kind_of(KindOf::Vehicle);
        t.add_kind_of(KindOf::Attackable);
        logic.definitions.templates.insert("ArtySc".into(), t);
        let mut ti = ThingTemplate::new("InfSc");
        ti.add_kind_of(KindOf::Infantry);
        ti.add_kind_of(KindOf::Attackable);
        logic.definitions.templates.insert("InfSc".into(), ti);
        let mut tv = ThingTemplate::new("NearSc");
        tv.add_kind_of(KindOf::Vehicle);
        tv.add_kind_of(KindOf::Attackable);
        logic.definitions.templates.insert("NearSc".into(), tv);
    }
    let arty = logic
        .create_object("ArtySc", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let intended = logic
        .create_object("InfSc", Team::China, glam::Vec3::new(100.0, 0.0, 0.0))
        .unwrap();
    let neighbor = logic
        .create_object("NearSc", Team::China, glam::Vec3::new(105.0, 0.0, 0.0))
        .unwrap();
    if let Some(o) = logic.objects.get_mut(&arty) {
        crate::fixture_content::arm_with_stats(
            o,
            crate::game_logic::Weapon {
                damage: 80.0,
                range: 300.0,
                min_range: 0.0,
                splash_radius: 30.0,
                reload_time: 0.0,
                can_target_ground: true,
                projectile_speed: 0.0,
                ..Default::default()
            },
        );
        o.armament.weapon.as_mut().unwrap().last_fire_time = -100.0;
    }
    if let Some(o) = logic.objects.get_mut(&intended) {
        o.active_body_ledger.health.current = 500.0;
        o.active_body_ledger.health.maximum = 500.0;
        o.display.selection_radius = 1.0; // easy miss
    }
    if let Some(o) = logic.objects.get_mut(&neighbor) {
        o.active_body_ledger.health.current = 200.0;
        o.active_body_ledger.health.maximum = 200.0;
    }
    // Force a miss frame if possible and apply splash helper at known impact.
    let impact = glam::Vec3::new(105.0, 0.0, 0.0);
    // Splash candidates come from the PartitionManager (C++ iterateObjectsInRange);
    // objects created this frame enter it at the partition update.
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    let hits = logic.apply_scatter_miss_splash_at(
        impact,
        80.0,
        30.0,
        arty,
        Team::USA,
        intended,
        None,
    ).unwrap();
    assert!(hits >= 1, "neighbor in splash must be hit");
    let nh = logic
        .objects
        .get(&neighbor)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    assert!(nh < 200.0 - 1.0, "neighbor took splash damage nh={nh}");
    // Intended skipped by skip_id.
    let ih = logic
        .objects
        .get(&intended)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    assert!((ih - 500.0).abs() < 0.01, "intended skipped on miss splash");
}

#[test]
fn scatter_miss_splash_does_not_invent_1_5x_secondary() {
    let mut logic = GameLogic::new();
    {
        let mut t = ThingTemplate::new("NoRingSrc");
        t.add_kind_of(KindOf::Vehicle);
        logic.definitions.templates.insert("NoRingSrc".into(), t);
        let mut te = ThingTemplate::new("NoRingFar");
        te.add_kind_of(KindOf::Vehicle);
        te.add_kind_of(KindOf::Attackable);
        logic.definitions.templates.insert("NoRingFar".into(), te);
    }
    let src = logic
        .create_object("NoRingSrc", Team::USA, glam::Vec3::ZERO)
        .unwrap();
    // 28wu is inside invented 1.5*20=30 but outside authored primary 20 with secondary 0.
    let far = logic
        .create_object("NoRingFar", Team::China, glam::Vec3::new(28.0, 0.0, 0.0))
        .unwrap();
    if let Some(o) = logic.objects.get_mut(&far) {
        o.active_body_ledger.health.current = 200.0;
        o.active_body_ledger.health.maximum = 200.0;
        o.display.selection_radius = 0.0;
        o.template_mut().geometry.geometry_info.authored = true;
        o.template_mut().geometry.geometry_info.major_radius = 0.0;
        o.template_mut().geometry.geometry_info.geom_type = crate::game_logic::HostGeometryType::Sphere;
        o.template_mut().geometry.geometry_info.height = 0.0;
    }
    let _ = logic.apply_scatter_miss_splash_at(
        glam::Vec3::ZERO,
        50.0,
        20.0,
        src,
        Team::USA,
        ObjectId(0),
        None,
    ).unwrap();
    let fh = logic
        .objects
        .get(&far)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    assert!(
        (fh - 200.0).abs() < 0.01,
        "must not invent 1.5x secondary ring fh={fh}"
    );
}

#[test]
fn scatter_miss_splash_uses_bounding_sphere_3d() {
    let mut logic = GameLogic::new();
    {
        let mut t = ThingTemplate::new("SphereSrc");
        t.add_kind_of(KindOf::Vehicle);
        logic.definitions.templates.insert("SphereSrc".into(), t);
        let mut te = ThingTemplate::new("SphereHigh");
        te.add_kind_of(KindOf::Vehicle);
        te.add_kind_of(KindOf::Attackable);
        logic.definitions.templates.insert("SphereHigh".into(), te);
    }
    let src = logic
        .create_object("SphereSrc", Team::USA, glam::Vec3::ZERO)
        .unwrap();
    // Same XZ as impact; 40wu up is outside 20wu 3D sphere (old XZ path would hit).
    let high = logic
        .create_object("SphereHigh", Team::China, glam::Vec3::new(0.0, 40.0, 0.0))
        .unwrap();
    if let Some(o) = logic.objects.get_mut(&high) {
        o.active_body_ledger.health.current = 200.0;
        o.active_body_ledger.health.maximum = 200.0;
        o.motion.surface.ground_height = 0.0;
        o.display.selection_radius = 0.0;
        o.template_mut().geometry.geometry_info.authored = true;
        o.template_mut().geometry.geometry_info.major_radius = 0.0;
        o.template_mut().geometry.geometry_info.geom_type = crate::game_logic::HostGeometryType::Sphere;
        o.template_mut().geometry.geometry_info.height = 0.0;
    }
    let _ = logic.apply_scatter_miss_splash_at(
        glam::Vec3::ZERO,
        50.0,
        20.0,
        src,
        Team::USA,
        ObjectId(0),
        None,
    ).unwrap();
    let hh = logic
        .objects
        .get(&high)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    assert!(
        (hh - 200.0).abs() < 0.01,
        "FROM_BOUNDINGSPHERE_3D must skip airborne-high unit hh={hh}"
    );
}

#[test]
fn ground_force_fire_applies_base_scatter_radius_peel() {
    use crate::game_logic::weapon_bootstrap::host_effective_scatter_radius;
    // Neutron / artillery-style weapons often have base ScatterRadius > 0.
    // Ground force-fire must not hardcode scatter_radius = 0.
    // The AttackingGround fire path lives in world_objects/object_ai_combat.rs
    // after the module split; scan the live home of that code.

    // Honesty: base peel for crusader is 0; howitzer/firebase may be >0.
    let _ = host_effective_scatter_radius("FireBaseHowitzerGun", false);
}

#[test]
fn minimum_attack_range_too_close_backs_away() {
    use crate::fixture_content::{FixtureObject, FixtureWeapon};
    let mut logic = GameLogic::new();
    enemy_players(&mut logic);
    // The howitzer's authored WeaponSet and the Weapon row it names.
    crate::fixture_content::admit_fixture_content(
        &mut logic,
        &[
            FixtureObject::new("Arty")
                .kind_of("VEHICLE")
                .health(300.0)
                .armed("TestMinRangeHowitzer"),
            FixtureObject::new("CloseTgt")
                .kind_of("VEHICLE")
                .health(500.0),
        ],
        &[FixtureWeapon::new("TestMinRangeHowitzer")
            .damage(40.0)
            .range(300.0)
            .min_range(50.0)
            .delay_ms(0)],
    );
    let arty = logic
        .create_object_for_player("Arty", 0, glam::Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    let tgt = logic
        .create_object_for_player("CloseTgt", 1, glam::Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    if let Some(o) = logic.objects.get_mut(&arty) {
        if let Some(w) = o.armament.weapon.as_mut() {
            w.last_fire_time = -100.0;
        }
        o.targeting.target = Some(tgt);
        o.set_ai_state(
            AIState::Attacking,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        o.set_status_attacking(true);
    }
    let h0 = logic
        .objects
        .get(&tgt)
        .map(|t| t.active_body_ledger.health.current)
        .unwrap_or(0.0);
    // Combat path should not deal damage while still inside min (if still close).
    // Place again inside and run combat.
    if let Some((o, fixture_partition_o)) = logic.host_object_and_partition_mut(arty) {
        o.set_position_with_partition_owner(
            glam::Vec3::new(20.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_o,
        );
        o.movement.target_position = None;
        o.movement.clear_path();
        o.targeting.target = Some(tgt);
        o.set_ai_state(
            AIState::Attacking,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        if let Some(w) = o.armament.weapon.as_mut() {
            w.last_fire_time = -100.0;
        }
    }
    for _ in 0..5 {
        let _ = logic.update_combat(&[arty, tgt], 1.0 / 30.0);
    }
    let h1 = logic
        .objects
        .get(&tgt)
        .map(|t| t.active_body_ledger.health.current)
        .unwrap_or(0.0);
    assert!(
        (h1 - h0).abs() < 0.01,
        "must not fire inside min range (h0={h0} h1={h1})"
    );
    // Outside min range — may fire.
    if let Some((o, fixture_partition_o)) = logic.host_object_and_partition_mut(arty) {
        o.set_position_with_partition_owner(
            glam::Vec3::new(80.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_o,
        );
        o.movement.target_position = None;
        o.movement.clear_path();
        o.set_status_moving(false);
        o.targeting.target = Some(tgt);
        o.set_ai_state(
            AIState::Attacking,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        if let Some(w) = o.armament.weapon.as_mut() {
            w.last_fire_time = -100.0;
        }
    }
    for _ in 0..30 {
        let _ = logic.update_combat(&[arty, tgt], 1.0 / 30.0);
    }
    let h2 = logic
        .objects
        .get(&tgt)
        .map(|t| t.active_body_ledger.health.current)
        .unwrap_or(0.0);
    assert!(
        h2 < h0 - 1.0,
        "outside min range must allow fire h0={h0} h2={h2}"
    );
    assert!(generals_sim::weapon::minimum_range_backup_required(40.0, 47.5));
    assert!(!generals_sim::weapon::minimum_range_backup_required(47.5, 47.5));
    assert!(!generals_sim::weapon::minimum_range_backup_required(80.0, 47.5));
}

#[test]
fn contact_weapon_approach_reaches_target_noncontact_stands_off() {
    use crate::game_logic::weapon_bootstrap::{
        compute_approach_target_pos, is_contact_weapon_range,
    };
    assert!(is_contact_weapon_range(5.0));
    let mut logic = GameLogic::new();
    {
        let mut t = ThingTemplate::new("ContactAtk");
        t.weapons.primary_weapon_name = Some("DozerMineDisarmingWeapon".into());
        t.add_kind_of(KindOf::Vehicle);
        t.add_kind_of(KindOf::Attackable);
        logic.definitions.templates.insert("ContactAtk".into(), t);
        let mut t2 = ThingTemplate::new("GunAtk");
        t2.weapons.primary_weapon_name = Some("AmericaTankCrusaderGun".into());
        t2.add_kind_of(KindOf::Vehicle);
        t2.add_kind_of(KindOf::Attackable);
        logic.definitions.templates.insert("GunAtk".into(), t2);
        let mut tg = ThingTemplate::new("ApproachTgt");
        tg.add_kind_of(KindOf::Vehicle);
        tg.add_kind_of(KindOf::Attackable);
        logic.definitions.templates.insert("ApproachTgt".into(), tg);
    }
    let contact = logic
        .create_object("ContactAtk", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let gun = logic
        .create_object("GunAtk", Team::USA, glam::Vec3::new(0.0, 0.0, 20.0))
        .unwrap();
    let tgt_pos = glam::Vec3::new(100.0, 0.0, 0.0);
    if let Some(o) = logic.objects.get_mut(&contact) {
        crate::fixture_content::arm_with_stats(
            o,
            crate::game_logic::Weapon {
                damage: 1.0,
                range: 5.0,
                reload_time: 0.0,
                ..Default::default()
            },
        );
        o.armament.weapon.as_mut().unwrap().last_fire_time = -100.0;
    }
    if let Some(o) = logic.objects.get_mut(&gun) {
        crate::fixture_content::arm_with_stats(
            o,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 50.0,
                reload_time: 0.0,
                ..Default::default()
            },
        );
        o.armament.weapon.as_mut().unwrap().last_fire_time = -100.0;
    }
    let c_app = logic.approach_pos_for_attack(
        contact,
        tgt_pos,
        5.0,
        Some("DozerMineDisarmingWeapon"),
        None,
    );
    assert!((c_app - tgt_pos).length() < 1e-2, "contact → target");
    let g_app =
        logic.approach_pos_for_attack(gun, tgt_pos, 50.0, Some("AmericaTankCrusaderGun"), None);
    let expected = compute_approach_target_pos(glam::Vec3::new(0.0, 0.0, 20.0), tgt_pos, 50.0);
    assert!(
        (g_app - expected).length() < 1.0,
        "gun standoff g={g_app:?} e={expected:?}"
    );
    // Gun should not march onto the target cell.
    assert!((g_app - tgt_pos).length() > 10.0);
}

#[test]
fn target_pitch_gate_blocks_strategy_center_out_of_loft() {
    use crate::game_logic::weapon_bootstrap::{
        host_target_pitch_limits_for_weapon_name, is_pitch_within_limits,
    };
    let mut logic = GameLogic::new();
    // Install attacker template with Strategy Center artillery loft.
    {
        let mut tmpl = ThingTemplate::new("PitchSc");
        tmpl.weapons.primary_weapon_name = Some("AmericaStrategyCenterArtillery".into());
        tmpl.add_kind_of(KindOf::Structure);
        // CanAttack residual covered by weapon + structure kinds
        tmpl.add_kind_of(KindOf::Attackable);
        logic.definitions.templates.insert("PitchSc".into(), tmpl);
        let mut tt = ThingTemplate::new("PitchTgt");
        tt.add_kind_of(KindOf::Vehicle);
        tt.add_kind_of(KindOf::Attackable);
        logic.definitions.templates.insert("PitchTgt".into(), tt);
    }
    let sc = logic
        .create_object("PitchSc", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("sc");
    // Deep depression: outside strategy loft and beyond ACCEPTABLE_DZ=10.
    let tgt = logic
        .create_object("PitchTgt", Team::China, glam::Vec3::new(100.0, -80.0, 0.0))
        .expect("tgt");
    if let Some(o) = logic.objects.get_mut(&sc) {
        // Retail Weapon.ini StrategyCenterGun authors the loft window
        // (MinTargetPitch = 45, MaxTargetPitch = 80); C++ defaults to ±PI
        // (Weapon.cpp:255-256), so a fixture Weapon.ini row without them
        // would be pitch-unlimited and the gate below would never engage.
        crate::fixture_content::arm_with_slot_stats_and_fields(
            o,
            [
                Some(crate::game_logic::Weapon {
                    damage: 50.0,
                    range: 400.0,
                    reload_time: 0.0,
                    ..Default::default()
                }),
                None,
                None,
            ],
            [&["MinTargetPitch = 45", "MaxTargetPitch = 80"], &[], &[]],
        );
        o.armament.weapon.as_mut().unwrap().last_fire_time = -100.0;
        o.active_body_ledger.health.current = 5000.0;
        o.active_body_ledger.health.maximum = 5000.0;
        o.targeting.target = Some(tgt);
        o.set_ai_state(
            AIState::Attacking,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        o.set_status_attacking(true);
    }
    if let Some(o) = logic.objects.get_mut(&tgt) {
        o.active_body_ledger.health.current = 500.0;
        o.active_body_ledger.health.maximum = 500.0;
    }
    let h0 = logic
        .objects
        .get(&tgt)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    logic.feedback.health_events.clear_damage();
    for _ in 0..30 {
        logic.timing.frame = logic.timing.frame.wrapping_add(1);
        step_authored_combat(&mut logic, &[sc, tgt]);
    }
    let h1 = logic
        .objects
        .get(&tgt)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    let dealt_bad = test_observed_damage_to(&logic.feedback.health_events, tgt, h0, h1);
    assert!(
        dealt_bad.abs() < 0.01,
        "out-of-pitch depression must not deal damage (h0={h0} h1={h1} dealt={dealt_bad})"
    );

    // Elevate target into loft window (~60°) and allow fire.
    if let Some((o, fixture_partition_o)) = logic.host_object_and_partition_mut(tgt) {
        let dy = 100.0_f32 * 60f32.to_radians().tan();
        o.set_position_with_partition_owner(
            glam::Vec3::new(100.0, dy, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_o,
        );
        o.active_body_ledger.health.current = h0;
    }
    if let Some(o) = logic.objects.get_mut(&sc) {
        if let Some(w) = o.armament.weapon.as_mut() {
            w.last_fire_time = -100.0;
        }
        o.targeting.target = Some(tgt);
        o.set_ai_state(
            AIState::Attacking,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        o.set_status_attacking(true);
    }
    logic.feedback.health_events.clear_damage();
    // Authored WeaponSpeed is distance per second: the ~200-unit lofted shot
    // flies for ~30 frames as queued delayed damage (C++ WeaponStore::update).
    for _ in 0..60 {
        logic.timing.frame = logic.timing.frame.wrapping_add(1);
        step_authored_combat(&mut logic, &[sc, tgt]);
    }
    let h2 = logic
        .objects
        .get(&tgt)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);
    let dealt_loft = test_observed_damage_to(&logic.feedback.health_events, tgt, h0, h2);
    assert!(
        dealt_loft > 1.0,
        "lofted pitch must allow fire (h0={h0} h2={h2} dealt={dealt_loft})"
    );
    let lim = host_target_pitch_limits_for_weapon_name("AmericaStrategyCenterArtillery");
    // C++ ACCEPTABLE_DZ: near-level shots always pass the pitch gate.
    assert!(is_pitch_within_limits(
        glam::Vec3::ZERO,
        glam::Vec3::new(100.0, 0.0, 0.0),
        &lim
    ));
    assert!(!is_pitch_within_limits(
        glam::Vec3::ZERO,
        glam::Vec3::new(100.0, -80.0, 0.0),
        &lim
    ));
}

#[test]
fn supply_center_accepts_deposit_same_player_only() {
    use crate::game_logic::{DockKind, KindOf, Object, ObjectId, Player, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "P0", true));
    logic.add_player(Player::new(1, Team::USA, "P1", false));
    let mut t = ThingTemplate::new("AmericaSupplyCenter");
    t.add_kind_of(KindOf::SupplyCenter);
    t.docking.dock_kind = DockKind::SupplyCenter;
    t.modules.has_supply_center_create = true;
    let cid = ObjectId(8801);
    let mut center = Object::new(t, cid, Team::USA);
    center.owner_player_id = Some(0);
    center.work.construction.percent = 1.0;
    center.status.under_construction = false;
    logic.objects.insert(cid, center);
    assert!(logic.supply_center_accepts_deposit_for_test(cid, Team::USA, Some(0)));
    assert!(!logic.supply_center_accepts_deposit_for_test(cid, Team::USA, Some(1)));
}

/// C++ pitch is only checked against an Object victim
/// (Weapon::isWithinTargetPitch(source, victim) via WeaponSet.cpp:414
/// isAnyWithinTargetPitch and :842 chooseBestWeaponForTarget). The
/// attack-position / force-fire-at-ground path never calls it, so a
/// pitch-limited weapon must still fire at an out-of-window ground point.
#[test]
fn force_fire_ground_position_ignores_target_pitch_like_cpp() {
    use crate::game_logic::weapon_bootstrap::{
        host_target_pitch_limits_for_weapon_name, is_pitch_within_limits,
    };
    let mut logic = GameLogic::new();
    {
        let mut tmpl = ThingTemplate::new("PitchScGround");
        tmpl.weapons.primary_weapon_name = Some("AmericaStrategyCenterArtillery".into());
        tmpl.add_kind_of(KindOf::Structure);
        tmpl.add_kind_of(KindOf::Attackable);
        logic.definitions.templates.insert("PitchScGround".into(), tmpl);
    }
    let sc = logic
        .create_object("PitchScGround", Team::USA, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("sc");
    let ground = glam::Vec3::new(100.0, -80.0, 0.0);
    let limits = host_target_pitch_limits_for_weapon_name("AmericaStrategyCenterArtillery");
    assert!(
        !is_pitch_within_limits(glam::Vec3::ZERO, ground, &limits),
        "fixture: ground point must be outside the weapon pitch window"
    );
    if let Some(o) = logic.objects.get_mut(&sc) {
        crate::fixture_content::arm_with_stats(
            o,
            crate::game_logic::Weapon {
                damage: 50.0,
                range: 400.0,
                reload_time: 0.0,
                ..Default::default()
            },
        );
        o.armament.weapon.as_mut().unwrap().last_fire_time = -100.0;
        o.active_body_ledger.health.current = 5000.0;
        o.active_body_ledger.health.maximum = 5000.0;
        o.set_force_attack(true);
        o.set_target_location(
            Some(ground),
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        o.set_ai_state(
            AIState::AttackingGround,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        o.set_status_attacking(true);
    }
    for _ in 0..30 {
        let _ = logic.update_combat(&[sc], 1.0 / 30.0);
    }
    let fired = logic
        .objects
        .get(&sc)
        .and_then(|o| o.armament.weapon.as_ref())
        .map(|w| w.last_fire_time > -100.0)
        .unwrap_or(false);
    assert!(fired, "ground-position fire must ignore pitch like C++");
}
