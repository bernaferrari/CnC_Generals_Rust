use super::*;

#[test]
fn anthrax_bomb_impact_spawns_toxin_and_ticks_damage() {
    let mut reg = HostSpecialPowerStrikeRegistry::new();
    let id = reg.queue(
        HostSuperweaponKind::AnthraxBomb,
        ObjectId(1),
        Team::GLA,
        Vec3::new(100.0, 0.0, 100.0),
        0,
    );
    assert!(
        !reg.pending_of_kind(HostSuperweaponKind::AnthraxBomb)
            .is_empty()
    );
    assert_eq!(reg.get(id).unwrap().impact_frame, 90);

    let objects = vec![
        (ObjectId(1), Vec3::ZERO, Team::GLA, true),
        (ObjectId(2), Vec3::new(100.0, 0.0, 100.0), Team::USA, true),
        (ObjectId(3), Vec3::new(100.0, 0.0, 100.0), Team::GLA, true), // friendly at epicenter
        (ObjectId(4), Vec3::new(900.0, 0.0, 900.0), Team::USA, true),
    ];

    // Before impact: no plan, no toxin.
    assert!(reg.plan_due_impacts(89, &objects).is_empty());
    assert!(reg.toxin_fields().is_empty());

    let plans = reg.plan_due_impacts(90, &objects);
    assert_eq!(plans.len(), 1);
    // Blast residual hits ALLIES ENEMIES NEUTRALS (retail RadiusDamageAffects).
    assert_eq!(plans[0].hits.len(), 2);
    assert!(
        plans[0]
            .hits
            .iter()
            .any(|h| h.target_id == ObjectId(2) && (h.damage - 200.0).abs() < 0.1)
    );
    assert!(
        plans[0]
            .hits
            .iter()
            .any(|h| h.target_id == ObjectId(3) && (h.damage - 200.0).abs() < 0.1)
    );

    reg.record_impact_complete(id, 400.0, 2, 0);
    assert!(
        !reg.completed_of_kind(HostSuperweaponKind::AnthraxBomb)
            .is_empty()
    );
    assert!(!reg.toxin_fields().is_empty());
    assert_eq!(reg.toxin_fields().len(), 1);
    assert_eq!(reg.toxin_fields()[0].parent_strike_id, id);
    assert!(reg.radiation_fields().is_empty());

    // Toxin tick hits all teams in radius (retail ALLIES ENEMIES NEUTRALS).
    let tox_objects: Vec<_> = objects
        .iter()
        .copied()
        .map(|(id, pos, team, alive)| (id, pos, team, alive, false))
        .chain(std::iter::once((
            ObjectId(99),
            Vec3::new(100.0, 0.0, 100.0),
            Team::USA,
            true,
            true,
        )))
        .collect();
    let tox_plans = reg.plan_due_toxin_ticks(90, &tox_objects);
    assert_eq!(tox_plans.len(), 1);
    // source (1) excluded; epicenter USA (2) + GLA friendly (3) hit; far (4) not.
    // Airborne (99) skipped — C++ NOT_AIRBORNE / WEAPON_DOESNT_AFFECT_AIRBORNE.
    assert_eq!(tox_plans[0].hits.len(), 2);
    assert!(
        tox_plans[0].hits.iter().any(|h| h.target_id == ObjectId(2)
            && (h.damage - ANTHRAX_TOXIN_DAMAGE_PER_TICK).abs() < 0.01)
    );
    assert!(tox_plans[0].hits.iter().any(|h| h.target_id == ObjectId(3)));
    assert!(
        !tox_plans[0]
            .hits
            .iter()
            .any(|h| h.target_id == ObjectId(99))
    );
    assert_eq!(
        tox_plans[0].death_type,
        crate::game_logic::host_usa_pilot::HostDeathType::PoisonedBeta
    );

    reg.record_toxin_tick_complete(tox_plans[0].field_id, 80.0, 2, 0, 90);
    assert!(reg.toxin_damage_applications_total() > 0);
    assert_eq!(reg.toxin_fields()[0].next_tick_frame, 90 + 15);
}

#[test]
fn nuclear_missile_impact_spawns_radiation_and_ticks_damage() {
    let mut reg = HostSpecialPowerStrikeRegistry::new();
    let id = reg.queue(
        HostSuperweaponKind::NuclearMissile,
        ObjectId(1),
        Team::China,
        Vec3::new(100.0, 0.0, 100.0),
        0,
    );
    assert!(
        !reg.pending_of_kind(HostSuperweaponKind::NuclearMissile)
            .is_empty()
    );
    assert_eq!(reg.get(id).unwrap().impact_frame, 180);

    let objects = vec![
        (ObjectId(1), Vec3::ZERO, Team::China, true),
        (ObjectId(2), Vec3::new(100.0, 0.0, 100.0), Team::USA, true),
        (ObjectId(3), Vec3::new(100.0, 0.0, 100.0), Team::China, true), // friendly at epicenter
        (ObjectId(4), Vec3::new(900.0, 0.0, 900.0), Team::USA, true),
    ];

    // Before impact: no plan, no radiation.
    assert!(reg.plan_due_impacts(179, &objects).is_empty());
    assert!(reg.radiation_fields().is_empty());

    let plans = reg.plan_due_impacts(180, &objects);
    assert_eq!(plans.len(), 1);
    // Instant blast suppressed — NeutronMissileSlowDeath multi-blast residual
    // applies Blast6MaxDamage on schedule (max_damage honesty stays 3500).
    assert!(
        plans[0].hits.iter().all(|h| h.damage == 0.0),
        "nuclear instant impact damage deferred to multi-blast residual"
    );
    assert!((HostSuperweaponKind::NuclearMissile.max_damage() - 3500.0).abs() < 0.1);

    reg.record_impact_complete(id, 0.0, 0, 0);
    assert!(
        !reg.completed_of_kind(HostSuperweaponKind::NuclearMissile)
            .is_empty()
    );
    assert!(!reg.radiation_fields().is_empty());
    assert_eq!(reg.radiation_fields().len(), 1);
    assert_eq!(reg.radiation_fields()[0].parent_strike_id, id);

    // Radiation tick hits all teams in radius (retail ALLIES ENEMIES NEUTRALS).
    let rad_plans = reg.plan_due_radiation_ticks(180, &objects);
    assert_eq!(rad_plans.len(), 1);
    // source (1) excluded; epicenter USA (2) + China friendly (3) hit; far (4) not.
    assert_eq!(rad_plans[0].hits.len(), 2);
    assert!(
        rad_plans[0].hits.iter().any(|h| h.target_id == ObjectId(2)
            && (h.damage - NUKE_RADIATION_DAMAGE_PER_TICK).abs() < 0.01)
    );
    assert!(rad_plans[0].hits.iter().any(|h| h.target_id == ObjectId(3)));

    reg.record_radiation_tick_complete(rad_plans[0].field_id, 50.0, 2, 0, 180);
    assert!(reg.radiation_damage_applications_total() > 0);
    assert_eq!(reg.radiation_fields()[0].next_tick_frame, 180 + 23);
}

#[test]
fn radiation_tick_uses_bound_field_object_as_damage_source() {
    // FireWeaponUpdate.cpp:83 — forceFireWeapon(getObject(), getObject()->getPosition()).
    // Damage attribution, radius, and tick identity belong to the residual
    // NukeRadiationFieldWeapon Object once ThingFactory has bound it.
    let mut reg = HostSpecialPowerStrikeRegistry::new();
    let strike = reg.queue(
        HostSuperweaponKind::NuclearMissile,
        ObjectId(1),
        Team::China,
        Vec3::new(100.0, 0.0, 100.0),
        0,
    );
    let objects = vec![
        (ObjectId(1), Vec3::ZERO, Team::China, true),
        (ObjectId(2), Vec3::new(100.0, 0.0, 100.0), Team::USA, true),
    ];
    let _ = reg.plan_due_impacts(180, &objects);
    reg.record_impact_complete(strike, 0.0, 0, 0);
    let field_id = reg.radiation_fields()[0].id;
    let field_obj = ObjectId(99);
    assert!(reg.bind_radiation_object(field_id, field_obj));
    // Advance to the next due tick after the spawn-frame plan was deferred.
    reg.record_radiation_tick_complete(field_id, 0.0, 0, 0, 180);
    let next = reg.radiation_fields()[0].next_tick_frame;
    let objects = vec![
        (ObjectId(1), Vec3::ZERO, Team::China, true),
        (field_obj, Vec3::new(100.0, 0.0, 100.0), Team::China, true),
        (ObjectId(2), Vec3::new(100.0, 0.0, 100.0), Team::USA, true),
    ];
    let plans = reg.plan_due_radiation_ticks(next, &objects);
    assert_eq!(plans.len(), 1);
    assert_eq!(
        plans[0].source_object, field_obj,
        "bound field Object is the ForceFireWeapon source"
    );
    assert!(
        plans[0]
            .hits
            .iter()
            .all(|h| h.target_id != field_obj && h.target_id != ObjectId(1)),
        "field object and original launcher are not self-splash victims"
    );
    assert!(
        plans[0]
            .hits
            .iter()
            .any(|h| h.target_id == ObjectId(2)
                && (h.damage - NUKE_RADIATION_DAMAGE_PER_TICK).abs() < 0.01),
        "radius tick still damages living victims from the field pose"
    );
}

#[test]
fn queue_and_complete_daisy_cutter_damage_plan() {
    let mut reg = HostSpecialPowerStrikeRegistry::new();
    let id = reg.queue(
        HostSuperweaponKind::DaisyCutter,
        ObjectId(1),
        Team::USA,
        Vec3::new(100.0, 0.0, 100.0),
        0,
    );
    assert!(
        !reg.pending_of_kind(HostSuperweaponKind::DaisyCutter)
            .is_empty()
    );
    assert!(
        reg.completed_of_kind(HostSuperweaponKind::DaisyCutter)
            .is_empty()
    );

    let strike = reg.get(id).expect("strike");
    assert_eq!(strike.impact_frame, 90);
    assert_eq!(strike.phase, HostStrikePhase::Queued);

    // Before impact frame: no plans.
    let objects = vec![
        (ObjectId(1), Vec3::new(0.0, 0.0, 0.0), Team::USA, true),
        (ObjectId(2), Vec3::new(100.0, 0.0, 100.0), Team::GLA, true),
        (ObjectId(3), Vec3::new(500.0, 0.0, 500.0), Team::GLA, true),
    ];
    assert!(reg.plan_due_impacts(89, &objects).is_empty());

    let plans = reg.plan_due_impacts(90, &objects);
    assert_eq!(plans.len(), 1);
    assert_eq!(plans[0].hits.len(), 1);
    assert_eq!(plans[0].hits[0].target_id, ObjectId(2));
    // Primary Daisy/MOAB blast + MOABFlameWeapon secondary.
    assert!((plans[0].hits[0].damage - (2000.0 + MOAB_FLAME_DAMAGE)).abs() < 0.01);

    reg.record_impact_complete(id, 2000.0 + MOAB_FLAME_DAMAGE, 1, 1);
    assert!(
        !reg.completed_of_kind(HostSuperweaponKind::DaisyCutter)
            .is_empty()
    );
    assert_eq!(reg.get(id).unwrap().phase, HostStrikePhase::Completed);
}

#[test]
fn falloff_two_stage_matches_fab_shape() {
    let kind = HostSuperweaponKind::DaisyCutter;
    assert!((HostSpecialPowerStrikeRegistry::damage_at_distance(kind, 0.0) - 2000.0).abs() < 0.1);
    assert!((HostSpecialPowerStrikeRegistry::damage_at_distance(kind, 100.0) - 2000.0).abs() < 0.1);
    let mid = HostSpecialPowerStrikeRegistry::damage_at_distance(kind, 135.0);
    assert!(
        (mid - 1000.0).abs() < 1.0,
        "mid falloff expected ~1000, got {mid}"
    );
    assert_eq!(
        HostSpecialPowerStrikeRegistry::damage_at_distance(kind, 170.0),
        0.0
    );
}

#[test]
fn friendly_fire_allies_and_source_excluded() {
    // A10 no longer applies a delayed circle blast — OCL jets do the damage.
    let mut owner = crate::game_logic::GameLogic::new();
    let content = format!(
        "Object LiveA10Source\nKindOf = STRUCTURE\nBody = ActiveBody Body\nMaxHealth = 5000\nInitialHealth = 5000\nEnd\nEnd\nObject {A10_TRANSPORT}\nKindOf = VEHICLE AIRCRAFT\nBody = ActiveBody Body\nMaxHealth = 600\nInitialHealth = 600\nEnd\nEnd\nObject {A10_PAYLOAD_TEMPLATE}\nKindOf = PROJECTILE\nBody = ActiveBody Body\nMaxHealth = 40\nInitialHealth = 40\nEnd\nEnd\n"
    );
    owner
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "a10_strike_test.ini".into(),
                content,
            )])
            .unwrap(),
        )
        .unwrap();
    let mut player = crate::game_logic::Player::new(1, Team::USA, "A10 Owner", true);
    player.alliance_team = 1;
    owner.add_player(player);
    let source = owner
        .create_object_for_player("LiveA10Source", 1, Vec3::ZERO)
        .unwrap();
    let strike = owner
        .queue_special_power_strike(&SpecialPowerType::Airstrike, source, Vec3::ZERO)
        .unwrap();
    assert!(
        owner
            .special_ops.special_power_strikes
            .get(strike)
            .unwrap()
            .delivery.is_a10()
    );
    assert!(
        owner
            .objects
            .registered_values()
            .any(|object| object.aircraft.flights.a10_strike_transport.is_some()
                && object.work.producer_id == Some(source))
    );
    let objects = vec![
        (ObjectId(1), Vec3::ZERO, Team::USA, true),
        (ObjectId(2), Vec3::new(5.0, 0.0, 0.0), Team::USA, true),
        (ObjectId(3), Vec3::new(5.0, 0.0, 0.0), Team::China, true),
    ];
    let a10_plans = owner.special_ops.special_power_strikes.plan_due_impacts(60, &objects);
    assert!(
        a10_plans.is_empty(),
        "Live A10 delivery must not admit a duplicate registry circle blast"
    );

    // DaisyCutter retail RadiusDamageAffects includes ALLIES — friendly is hit.
    let mut reg = HostSpecialPowerStrikeRegistry::new();
    reg.queue(
        HostSuperweaponKind::DaisyCutter,
        ObjectId(1),
        Team::USA,
        Vec3::ZERO,
        0,
    );
    let plans = reg.plan_due_impacts(90, &objects);
    assert_eq!(plans[0].hits.len(), 2);
    assert!(plans[0].hits.iter().any(|h| h.target_id == ObjectId(2)));
    assert!(plans[0].hits.iter().any(|h| h.target_id == ObjectId(3)));
    // Source launcher still excluded.
    assert!(!plans[0].hits.iter().any(|h| h.target_id == ObjectId(1)));
}

#[test]
fn toxin_tick_uses_bound_field_object_as_damage_source() {
    // FireWeaponUpdate.cpp:83 fires from the poison-field object. Retail OCL
    // creation makes the original launcher that object's producer
    // (ObjectCreationList.cpp:917), so both identities are excluded from splash
    // (Weapon.cpp:1333) while damage attribution belongs to the field object.
    let mut reg = HostSpecialPowerStrikeRegistry::new();
    let field_id = reg.spawn_toxin_field(
        ObjectId(1),
        Team::GLA,
        Vec3::new(100.0, 0.0, 100.0),
        90,
        0,
    );
    let field_obj = ObjectId(99);
    assert!(reg.bind_toxin_object(field_id, field_obj));
    let objects = vec![
        (ObjectId(1), Vec3::ZERO, Team::GLA, true, false),
        (field_obj, Vec3::new(100.0, 0.0, 100.0), Team::GLA, true, false),
        (ObjectId(2), Vec3::new(100.0, 0.0, 100.0), Team::USA, true, false),
    ];
    let plans = reg.plan_due_toxin_ticks(90, &objects);
    assert_eq!(plans.len(), 1);
    assert_eq!(plans[0].source_object, field_obj);
    assert_eq!(plans[0].hits.len(), 1);
    assert_eq!(plans[0].hits[0].target_id, ObjectId(2));
}

#[test]
fn radiation_tick_admission_uses_bounding_sphere_3d() {
    // Weapon.cpp:71 selects FROM_BOUNDINGSPHERE_3D. PartitionManager.cpp:871-908
    // raises the victim center, subtracts its bounding sphere, and admits only
    // a strictly smaller squared distance.
    let mut reg = HostSpecialPowerStrikeRegistry::new();
    reg.spawn_radiation_field(ObjectId(1), Team::China, Vec3::ZERO, 0, 0);
    let objects = vec![
        // Planar center distance 210 is outside radius 200, but the sphere edge
        // reaches into the field: sqrt(210^2+10^2)-15 < 200.
        (ObjectId(2), Vec3::new(210.0, 0.0, 0.0), Team::USA, true, 10.0, 15.0),
        // Exact edge contact (center distance 220 - sphere 20 == radius 200)
        // is not admitted because the retail comparison is strict `<`.
        (ObjectId(3), Vec3::new(220.0, 0.0, 0.0), Team::USA, true, 0.0, 20.0),
        // Planar distance 195 would be inside in 2D, but the elevated victim's
        // 3D sphere edge remains outside the ground field.
        (ObjectId(4), Vec3::new(195.0, 100.0, 0.0), Team::USA, true, 5.0, 5.0),
    ];
    let plans = reg.plan_due_radiation_ticks_with_geometry(0, &objects);
    assert_eq!(plans.len(), 1);
    assert!(plans[0].hits.iter().any(|h| h.target_id == ObjectId(2)));
    assert!(!plans[0].hits.iter().any(|h| h.target_id == ObjectId(3)));
    assert!(!plans[0].hits.iter().any(|h| h.target_id == ObjectId(4)));
}

#[test]
fn toxin_tick_admission_uses_bounding_sphere_3d_and_airborne_filter() {
    let mut reg = HostSpecialPowerStrikeRegistry::new();
    reg.spawn_toxin_field(ObjectId(1), Team::GLA, Vec3::ZERO, 0, 0);
    let objects = vec![
        // Center distance 310 is outside radius 300, but the sphere edge is inside.
        (ObjectId(2), Vec3::new(310.0, 0.0, 0.0), Team::USA, true, false, 10.0, 15.0),
        // Exact edge contact (320 - 20 == 300) is strict-excluded.
        (ObjectId(3), Vec3::new(320.0, 0.0, 0.0), Team::USA, true, false, 0.0, 20.0),
        // Airborne victims remain excluded before geometry admission.
        (ObjectId(4), Vec3::ZERO, Team::USA, true, true, 10.0, 15.0),
    ];
    let plans = reg.plan_due_toxin_ticks_with_geometry(0, &objects);
    assert_eq!(plans.len(), 1);
    assert!(plans[0].hits.iter().any(|h| h.target_id == ObjectId(2)));
    assert!(!plans[0].hits.iter().any(|h| h.target_id == ObjectId(3)));
    assert!(!plans[0].hits.iter().any(|h| h.target_id == ObjectId(4)));
}
