use super::*;

fn admit_test_sticky_bomb_charge(game: &mut GameLogic) {
    game.admit_receiving_module_content(
        crate::assets::ReceivingObjectContent::from_sources([(
            "booby-trap-charge.ini".into(),
            "Object BoobyTrap\nKindOf = IMMOBILE BOOBY_TRAP\nBody = ActiveBody BodyTag\nMaxHealth = 1\nInitialHealth = 1\nEnd\nBehavior = StickyBombUpdate Sticky\nEnd\nEnd\nObject GLAInfantryRebel\nKindOf = INFANTRY\nBody = ActiveBody Body\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\nObject AmericaWarFactory\nKindOf = STRUCTURE IMMOBILE\nBody = ActiveBody Body\nMaxHealth = 1000\nInitialHealth = 1000\nEnd\nEnd\nObject TrapPlanter\nKindOf = INFANTRY\nBody = ActiveBody Body\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\nObject TrapTarget\nKindOf = STRUCTURE\nBody = ActiveBody Body\nMaxHealth = 1000\nInitialHealth = 1000\nEnd\nEnd\nObject ReusedChargeIdDecoy\nKindOf = VEHICLE\nBody = ActiveBody Body\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\n".into(),
        )])
        .expect("typed StickyBombUpdate charge content"),
    )
    .expect("admit typed StickyBombUpdate charge content");
}

fn admit_test_sticky_bomb_charge_with(game: &mut GameLogic, offset_z: f32, created_sound: &str) {
    let source = format!(
        "Object BoobyTrap\nKindOf = IMMOBILE BOOBY_TRAP\nBody = ActiveBody BodyTag\nMaxHealth = 1\nInitialHealth = 1\nEnd\nBehavior = StickyBombUpdate Sticky\n OffsetZ = {offset_z}\nEnd\nUnitSpecificSounds\n StickyBombCreated = {created_sound}\nEnd\nEnd\nObject StickyInitPlanter\nKindOf = INFANTRY\nBody = ActiveBody Body\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\nObject StickyInitImmobile\nKindOf = STRUCTURE IMMOBILE\nBody = ActiveBody Body\nMaxHealth = 1000\nInitialHealth = 1000\nEnd\nEnd\nObject StickyInitMobile\nKindOf = VEHICLE\nBody = ActiveBody Body\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\n"
    );
    game.admit_receiving_module_content(
        crate::assets::ReceivingObjectContent::from_sources([(
            "booby-trap-charge.ini".into(),
            source,
        )])
        .expect("typed StickyBombUpdate charge content"),
    )
    .expect("admit typed StickyBombUpdate charge content");
}

#[test]
fn booby_trap_plant_spawns_special_object() {
    use crate::game_logic::host_booby_trap::{
        BOOBY_MAX_SPECIAL_OBJECTS, BOOBY_TRAP_OBJECT, UPGRADE_GLA_REBEL_BOOBY_TRAP,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    admit_test_sticky_bomb_charge(&mut logic);
    // Every Object is born controlled by a Player (the planter GLA, the target USA).
    logic.add_player(Player::new(0, Team::GLA, "GLA", true));
    logic.add_player(Player::new(1, Team::USA, "USA", true));

    let planter = logic
        .create_object_for_player("GLAInfantryRebel", 0, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    {
        let o = logic.host_object_mut(planter).unwrap();
        o.armament.upgrades.applied_upgrades
            .insert(UPGRADE_GLA_REBEL_BOOBY_TRAP.to_string());
    }
    let structure = logic
        .create_object_for_player("AmericaWarFactory", 1, Vec3::new(5.0, 0.0, 0.0))
        .unwrap();

    // Direct plant (special ability completion path).
    let geom = 10.0;
    assert!(logic.weapons.bombs.booby_trap.can_place_special_object(planter));
    logic
        .weapons.bombs.booby_trap
        .install(structure, planter, Team::GLA, logic.timing.frame, geom, None);
    let cid = logic
        .spawn_booby_trap_special_object(planter, Team::GLA, structure)
        .expect("BoobyTrap object");
    logic.weapons.bombs.booby_trap.set_charge_object(structure, cid);

    assert_eq!(logic.booby_trap_objects_spawned(), 1);
    let charge = logic.host_object(cid).unwrap();
    assert_eq!(charge.identity.template_name, BOOBY_TRAP_OBJECT);
    assert!(charge.effects.payload.booby_trap_special);
    assert_eq!(charge.effects.payload.booby_trap_attached_to, Some(structure));
    assert_eq!(charge.work.producer_id, Some(structure));
    assert!(logic.host_object(structure).unwrap().status.booby_trapped);
    let bomber_position = logic.host_object(planter).unwrap().get_position();
    let expected_ground = logic
        .terrain_ground_height_at(Vec3::new(bomber_position.x, 0.0, bomber_position.z))
        .unwrap_or(0.0);
    let initial_charge_position = logic.host_object(cid).unwrap().get_position();
    assert_eq!(initial_charge_position.x, bomber_position.x);
    assert_eq!(initial_charge_position.z, bomber_position.z);
    assert_eq!(initial_charge_position.y, expected_ground);

    // C++ StickyBombUpdate.cpp:145-175: an exact KINDOF_IMMOBILE target keeps
    // the planted charge XY (only re-snapping terrain height) instead of the
    // charge following the moved target.
    let moved = Vec3::new(12.0, 0.0, 6.0);
    if let Some((s, fixture_partition_s)) = logic.host_object_and_partition_mut(structure) {
        s.set_position_with_partition_owner(
            moved,
            0,
            &mut Default::default(),
            fixture_partition_s,
        );
    }
    logic.update_booby_trap_special_attachments();
    assert_eq!(
        logic.host_object(cid).unwrap().get_position(),
        initial_charge_position,
        "an IMMOBILE target keeps the planted charge position"
    );

    // Detonate destroys special object. The charge scan is a PartitionManager
    // query (Object::checkAndDetonateBoobyTrap), so the moved Objects enter it
    // at the partition update first.
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    let hits = logic
        .detonate_booby_trap_at(structure, moved, None, false, true)
        .expect("booby trap detonation");
    let _ = hits;
    assert!(
        logic
            .host_object(cid)
            .map(|o| !o.is_alive() || o.status.destroyed)
            .unwrap_or(true)
    );
    assert!(!logic.weapons.bombs.booby_trap.is_booby_trapped(structure));
    let _ = BOOBY_MAX_SPECIAL_OBJECTS;
}

#[test]
fn sticky_bomb_init_uses_receiving_offset_sound_and_world_owned_participants() {
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};

    fn session(offset_z: f32, sound: &str) -> (GameLogic, ObjectId, ObjectId, ObjectId) {
        let mut logic = GameLogic::new();
        admit_test_sticky_bomb_charge_with(&mut logic, offset_z, sound);
        logic.add_player(Player::new(1, Team::GLA, "planter", true));
        logic.add_player(Player::new(2, Team::USA, "victim", true));

        let planter_id = logic
            .create_object_for_player_with_effects_checked(
                "StickyInitPlanter",
                1,
                Vec3::new(3.0, 21.0, 7.0),
                None,
                &mut Default::default(),
            )
            .unwrap()
            .unwrap();
        let (planter, partition) = logic.host_object_and_partition_mut(planter_id).unwrap();
        planter.set_orientation_with_partition_owner(0.75, partition);
        let immobile_id = logic
            .create_object_for_player_with_effects_checked(
                "StickyInitImmobile",
                2,
                Vec3::new(100.0, 12.0, 200.0),
                None,
                &mut Default::default(),
            )
            .unwrap()
            .unwrap();
        let mobile_id = logic
            .create_object_for_player_with_effects_checked(
                "StickyInitMobile",
                2,
                Vec3::new(300.0, 15.0, 400.0),
                None,
                &mut Default::default(),
            )
            .unwrap()
            .unwrap();
        (logic, planter_id, immobile_id, mobile_id)
    }

    let (mut first, planter_a, immobile_a, mobile_a) = session(17.0, "StickyCreatedA");
    let (mut second, planter_b, immobile_b, mobile_b) = session(29.0, "StickyCreatedB");
    assert_eq!(
        (planter_a, immobile_a, mobile_a),
        (planter_b, immobile_b, mobile_b)
    );

    let mut effects_a = Default::default();
    let charge_immobile_a = first
        .spawn_booby_trap_special_object_with_effects(
            planter_a,
            Team::GLA,
            immobile_a,
            StickyBombInitPosition::Target,
            &mut effects_a,
        )
        .expect("first immobile charge");
    let mut effects_b = Default::default();
    let charge_immobile_b = second
        .spawn_booby_trap_special_object_with_effects(
            planter_b,
            Team::GLA,
            immobile_b,
            StickyBombInitPosition::Target,
            &mut effects_b,
        )
        .expect("second immobile charge");
    assert_eq!(charge_immobile_a, charge_immobile_b);

    for (world, planter, target, charge) in [
        (&first, planter_a, immobile_a, charge_immobile_a),
        (&second, planter_b, immobile_b, charge_immobile_b),
    ] {
        let bomber = world.host_object(planter).unwrap();
        let pos = bomber.get_position();
        let ground = world
            .terrain_ground_height_at(Vec3::new(pos.x, 0.0, pos.z))
            .unwrap_or(0.0);
        let charged = world.host_object(charge).unwrap();
        assert_eq!(charged.get_position(), Vec3::new(pos.x, ground, pos.z));
        assert_eq!(charged.get_orientation(), bomber.get_orientation());
        assert_eq!(charged.owner_player_id, Some(1));
        assert_eq!(charged.team, Team::GLA);
        assert!(world.host_object(target).unwrap().status.booby_trapped);
    }
    assert!(first.queued_audio_events.iter().any(|event| {
        event.event_type == "StickyCreatedA"
            && event.position == Some(first.host_object(charge_immobile_a).unwrap().get_position())
    }));
    assert!(second.queued_audio_events.iter().any(|event| {
        event.event_type == "StickyCreatedB"
            && event.position
                == Some(
                    second
                        .host_object(charge_immobile_b)
                        .unwrap()
                        .get_position(),
                )
    }));

    let charge_mobile_a = first
        .spawn_booby_trap_special_object_with_effects(
            planter_a,
            Team::GLA,
            mobile_a,
            StickyBombInitPosition::Target,
            &mut effects_a,
        )
        .expect("first mobile charge");
    let charge_mobile_b = second
        .spawn_booby_trap_special_object_with_effects(
            planter_b,
            Team::GLA,
            mobile_b,
            StickyBombInitPosition::Target,
            &mut effects_b,
        )
        .expect("second mobile charge");
    assert_eq!(charge_mobile_a, charge_mobile_b);
    assert_eq!(
        first.host_object(charge_mobile_a).unwrap().get_position(),
        Vec3::new(300.0, 15.0 + 17.0, 400.0)
    );
    assert_eq!(
        second.host_object(charge_mobile_b).unwrap().get_position(),
        Vec3::new(300.0, 15.0 + 29.0, 400.0)
    );

    // C++ StickyBombUpdate.cpp:145-175 repositions on each callback: an exact
    // KINDOF_IMMOBILE target keeps the planted charge XY (only terrain height
    // re-snaps); anything else is followed at the charge's authored OffsetZ.
    let planted_immobile_a = first
        .host_object(charge_immobile_a)
        .unwrap()
        .get_position();
    let planted_immobile_b = second
        .host_object(charge_immobile_b)
        .unwrap()
        .get_position();
    let immobile_moved = Vec3::new(50.0, 0.0, 60.0);
    let mobile_moved = Vec3::new(70.0, 0.0, 80.0);
    for (world, immobile, mobile, charge_immobile, charge_mobile, planted, offset) in [
        (
            &mut first,
            immobile_a,
            mobile_a,
            charge_immobile_a,
            charge_mobile_a,
            planted_immobile_a,
            17.0,
        ),
        (
            &mut second,
            immobile_b,
            mobile_b,
            charge_immobile_b,
            charge_mobile_b,
            planted_immobile_b,
            29.0,
        ),
    ] {
        for (target, moved) in [(immobile, immobile_moved), (mobile, mobile_moved)] {
            let (object, partition) = world.host_object_and_partition_mut(target).unwrap();
            object.set_position_with_partition_owner(
                moved,
                0,
                &mut Default::default(),
                partition,
            );
        }
        world.update_booby_trap_special_attachments();
        assert_eq!(
            world.host_object(charge_immobile).unwrap().get_position(),
            planted,
            "an IMMOBILE target keeps the planted charge XY"
        );
        assert_eq!(
            world.host_object(charge_mobile).unwrap().get_position(),
            Vec3::new(mobile_moved.x, mobile_moved.y + offset, mobile_moved.z),
            "a mobile target is followed at the authored OffsetZ"
        );
    }
}

#[test]
fn booby_trap_registry_does_not_override_cpp_status_gate() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    admit_test_sticky_bomb_charge(&mut logic);
    // Every Object is born controlled by a Player (the planter GLA, the target USA).
    logic.add_player(Player::new(0, Team::GLA, "GLA", true));
    logic.add_player(Player::new(1, Team::USA, "USA", true));

    let planter = logic
        .create_object_for_player("TrapPlanter", 0, Vec3::ZERO)
        .expect("planter");
    let target = logic
        .create_object_for_player("TrapTarget", 1, Vec3::new(2.0, 0.0, 0.0))
        .expect("target");
    logic
        .weapons.bombs.booby_trap
        .install(target, planter, Team::GLA, logic.timing.frame, 8.0, None);
    let charge = logic
        .spawn_booby_trap_special_object(planter, Team::GLA, target)
        .expect("actual booby-trap producer");
    logic.weapons.bombs.booby_trap.set_charge_object(target, charge);

    // Deliberately create inconsistent state: metadata and real producer exist,
    // but the canonical C++ Object status gate is clear.
    let object = logic.host_object_mut(target).expect("target object");
    object.set_status_booby_trapped(false);
    let health_before = object.active_body_ledger.health.current;
    let hits = logic
        .detonate_booby_trap_at(target, Vec3::ZERO, None, false, true)
        .expect("booby trap detonation");

    assert_eq!(hits, 0, "registry metadata alone cannot trigger the plant");
    assert_eq!(
        logic.host_object(target).unwrap().active_body_ledger.health.current,
        health_before,
        "a rejected trigger must not apply trap damage"
    );
    assert!(logic.weapons.bombs.booby_trap.is_booby_trapped(target));
    assert!(logic.host_object(charge).unwrap().is_alive());

    // Once the actual object status is set, the retained registry metadata
    // supplies planter/charge data and the same authored producer detonates.
    logic
        .host_object_mut(target)
        .unwrap()
        .set_status_booby_trapped(true);
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    logic
        .detonate_booby_trap_at(target, Vec3::ZERO, None, false, true)
        .expect("booby trap detonation");
    assert!(!logic.weapons.bombs.booby_trap.is_booby_trapped(target));
    assert!(
        logic
            .host_object(charge)
            .is_none_or(|object| !object.is_alive() || object.status.destroyed)
    );
}

#[test]
fn booby_trap_detonation_rejects_missing_wrong_and_reused_charge_ids() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    for case in ["missing", "wrong-producer", "reused-id"] {
        let mut logic = GameLogic::new();
        admit_test_sticky_bomb_charge(&mut logic);
    // Every Object is born controlled by a Player (the planter GLA, the target USA).
    logic.add_player(Player::new(0, Team::GLA, "GLA", true));
    logic.add_player(Player::new(1, Team::USA, "USA", true));

        let planter = logic
            .create_object_for_player("TrapPlanter", 0, Vec3::ZERO)
            .expect("planter");
        let target = logic
            .create_object_for_player("TrapTarget", 1, Vec3::new(2.0, 0.0, 0.0))
            .expect("target");
        let charge = logic
            .spawn_booby_trap_special_object(planter, Team::GLA, target)
            .expect("actual StickyBombUpdate charge");
        logic
            .weapons.bombs.booby_trap
            .install(target, planter, Team::GLA, logic.timing.frame, 8.0, Some(charge));
        logic
            .host_object_mut(target)
            .unwrap()
            .set_status_booby_trapped(true);

        match case {
            "missing" => {
                logic.weapons.bombs.booby_trap.plant_mut(target).unwrap().charge_object_id =
                    Some(ObjectId(u32::MAX));
            }
            "wrong-producer" => {
                logic.host_object_mut(charge).unwrap().work.producer_id = Some(planter);
            }
            "reused-id" => {
                assert!(logic.objects.remove(&charge).is_some());
                let replacement = crate::game_logic::Object::new(
                    logic.definitions.templates["ReusedChargeIdDecoy"].clone(),
                    charge,
                    Team::USA,
                );
                assert!(logic.objects.insert(charge, replacement).is_none());
            }
            _ => unreachable!(),
        }

        let hits = logic
            .detonate_booby_trap_at(target, Vec3::ZERO, None, false, true)
            .expect("booby trap detonation");
        assert_eq!(hits, 0, "{case} charge metadata cannot trigger damage");
        assert!(logic.weapons.bombs.booby_trap.is_booby_trapped(target), "{case}");
        assert!(
            logic
                .host_object(target)
                .unwrap()
                .has_object_status_bit("BOOBY_TRAPPED"),
            "failed C++ charge lookup leaves status set ({case})"
        );
    }
}

#[test]
fn sticky_bomb_follows_moving_vehicle() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut tank = ThingTemplate::new("TestTank");
    tank.set_health(500.0);
    tank.add_kind_of(KindOf::Vehicle);
    logic.definitions.templates.insert("TestTank".into(), tank);
    let tid = logic
        .create_object("TestTank", Team::GLA, glam::Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let charge = logic
        .place_timed_demo_charge(Team::USA, glam::Vec3::ZERO, None, Some(tid), Some(300))
        .expect("charge");
    // Move target.
    if let Some((t, fixture_partition_t)) = logic.host_object_and_partition_mut(tid) {
        t.set_position_with_partition_owner(
            glam::Vec3::new(50.0, 0.0, 20.0),
            0,
            &mut Default::default(),
            fixture_partition_t,
        );
    }
    logic
        .update_sticky_bomb_attachments_with_effects(&mut Default::default())
        .unwrap();
    let cpos = logic.objects.get(&charge).unwrap().get_position();
    assert!(
        (cpos.x - 50.0).abs() < 0.1 && (cpos.z - 20.0).abs() < 0.1,
        "charge must follow vehicle xy, got {cpos:?}"
    );
    assert!(
        cpos.y >= 8.0 - 0.1,
        "charge rides roof offset Z, y={}",
        cpos.y
    );
    assert!(logic.observations.combat.sticky_bomb_follow_ticks >= 1);
}

#[test]
fn burton_charges_use_retail_c4_special_objects() {
    use crate::game_logic::host_mines::{
        BURTON_MAX_REMOTE_CHARGES, BURTON_MAX_TIMED_CHARGES, BURTON_REMOTE_CHARGE_OBJECT,
        BURTON_TIMED_CHARGE_OBJECT, TANK_HUNTER_TNT_OBJECT, TIMED_C4_LIFETIME_FRAMES,
        TNT_STICKY_LIFETIME_FRAMES,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    admit_retail_remote_c4(&mut logic);
    let mut burton = logic.definitions.templates["AmericaInfantryColonelBurton"].clone();
    burton.add_kind_of(KindOf::Infantry).set_health(200.0);
    logic
        .definitions.templates
        .insert("AmericaInfantryColonelBurton".into(), burton);
    let mut th = logic.definitions.templates["ChinaInfantryTankHunter"].clone();
    th.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic.definitions.templates.insert("ChinaInfantryTankHunter".into(), th);
    let mut bld = logic.definitions.templates["GLATunnelNetwork"].clone();
    // Retail GLATunnelNetwork authors Body/Contain = TunnelContain.
    bld.transport.contain_module.kind = crate::game_logic::ContainModuleKind::Tunnel;
    bld.add_kind_of(KindOf::Structure).set_health(1000.0);
    logic.definitions.templates.insert("GLATunnelNetwork".into(), bld);

    let hero = logic
        .create_object(
            "AmericaInfantryColonelBurton",
            Team::USA,
            Vec3::new(0.0, 0.0, 0.0),
        )
        .unwrap();
    let hunter = logic
        .create_object(
            "ChinaInfantryTankHunter",
            Team::China,
            Vec3::new(10.0, 0.0, 0.0),
        )
        .unwrap();
    let targets: Vec<_> = (0..3)
        .map(|i| {
            logic
                .create_object(
                    "GLATunnelNetwork",
                    Team::GLA,
                    Vec3::new(50.0 + i as f32 * 20.0, 0.0, 0.0),
                )
                .unwrap()
        })
        .collect();

    let timed = logic
        .place_timed_demo_charge(
            Team::USA,
            Vec3::new(50.0, 0.0, 0.0),
            Some(hero),
            Some(targets[0]),
            None,
        )
        .expect("TimedC4");
    {
        let c = logic.host_object(timed).unwrap();
        assert_eq!(c.identity.template_name, BURTON_TIMED_CHARGE_OBJECT);
        let md = c.effects.mine_data.as_ref().unwrap();
        assert_eq!(md.attached_to, Some(targets[0]));
        // LifetimeUpdate.cpp:69-74 owns the timed die frame; the mine
        // scheduler keeps no duplicate residual timer.
        assert_eq!(md.detonate_at_frame, None);
        let deadline = c
            .life.native_lifecycle
            .as_ref()
            .and_then(|lifecycle| lifecycle.first_lifetime_deadline());
        assert_eq!(deadline, Some(logic.timing.frame + TIMED_C4_LIFETIME_FRAMES));
    }

    let remote = logic
        .place_remote_demo_charge(
            Team::USA,
            Vec3::new(70.0, 0.0, 0.0),
            Some(hero),
            Some(targets[1]),
        )
        .expect("RemoteC4");
    assert_eq!(
        logic.host_object(remote).unwrap().identity.template_name,
        BURTON_REMOTE_CHARGE_OBJECT
    );

    // UniqueSpecialObjectTargets: second charge on same target fails.
    assert!(
        logic
            .place_remote_demo_charge(
                Team::USA,
                Vec3::new(70.0, 0.0, 0.0),
                Some(hero),
                Some(targets[1]),
            )
            .is_none()
    );

    let tnt = logic
        .place_timed_demo_charge(
            Team::China,
            Vec3::new(90.0, 0.0, 0.0),
            Some(hunter),
            Some(targets[2]),
            None,
        )
        .expect("TNT");
    {
        let c = logic.host_object(tnt).unwrap();
        assert_eq!(c.identity.template_name, TANK_HUNTER_TNT_OBJECT);
        let md = c.effects.mine_data.as_ref().unwrap();
        assert_eq!(md.detonate_at_frame, None);
        let deadline = c
            .life.native_lifecycle
            .as_ref()
            .and_then(|lifecycle| lifecycle.first_lifetime_deadline());
        assert_eq!(
            deadline,
            Some(logic.timing.frame + TNT_STICKY_LIFETIME_FRAMES)
        );
    }

    // MaxSpecialObjects remote = 8.
    let mut planted = 1u32; // already one remote
    for i in 0..20 {
        let tid = logic
            .create_object(
                "GLATunnelNetwork",
                Team::GLA,
                Vec3::new(200.0 + i as f32, 0.0, 0.0),
            )
            .unwrap();
        if logic
            .place_remote_demo_charge(
                Team::USA,
                Vec3::new(200.0 + i as f32, 0.0, 0.0),
                Some(hero),
                Some(tid),
            )
            .is_some()
        {
            planted += 1;
        }
    }
    assert_eq!(planted, BURTON_MAX_REMOTE_CHARGES);

    // Owner dies → remote charges cleaned; timed persists.
    if let Some(o) = logic.objects.get_mut(&hero) {
        // Under damage authority, do not zero host HP mid-frame
        // (dual with GW HP writeback). Project lethal via damage log + flags.
        {
            o.active_body_ledger.health.current = 0.0;
        }
        o.status.destroyed = true;
        o.status.effectively_dead = true;
    }
    logic
        .cleanup_remote_charges_when_owner_dies_with_effects(&mut Default::default())
        .unwrap();
    assert!(
        logic
            .host_object(remote)
            .map(|o| !o.is_alive() || o.status.destroyed)
            .unwrap_or(true)
    );
    assert!(logic.host_object(timed).unwrap().is_alive());
    let _ = BURTON_MAX_TIMED_CHARGES;
}

/// C++ SpecialAbilityUpdate.cpp:1610-1647 + StickyBombUpdate.cpp:76-135:
/// newObject on the planter's team, bomber pose + XP sink, then
/// initStickyBomb — an exact KINDOF_IMMOBILE target puts the charge at the
/// bomber's feet (XZ snapped to terrain); generic ProducerID holds the
/// TARGET while the mine bond holds the planter.
#[test]
fn authored_remote_charge_anchors_at_planter_for_immobile_target() {
    use crate::game_logic::{GameLogic, KindOf, Player, Team};

    let mut world = GameLogic::new();
    admit_retail_remote_c4(&mut world);
    world.add_player(Player::new(0, Team::USA, "usa", true));
    world.add_player(Player::new(1, Team::GLA, "gla", true));
    // The retail roster fixture authors GLATunnelNetwork as STRUCTURE only;
    // the remote-charge branch keys on exact KINDOF_IMMOBILE.
    world
        .definitions.templates
        .get_mut("GLATunnelNetwork")
        .expect("fixture tunnel template")
        .add_kind_of(KindOf::Immobile);

    let planter = world
        .create_object(
            "AmericaInfantryColonelBurton",
            Team::USA,
            Vec3::new(5.0, 15.0, 7.0),
        )
        .expect("burton");
    {
        let (burton, partition) = world.host_object_and_partition_mut(planter).unwrap();
        burton.set_orientation_with_partition_owner(0.75, partition);
    }
    let target = world
        .create_object(
            "GLATunnelNetwork",
            Team::GLA,
            Vec3::new(50.0, 0.0, 55.0),
        )
        .expect("tunnel");

    let charge = world
        .place_remote_demo_charge(
            Team::USA,
            Vec3::new(50.0, 0.0, 55.0),
            Some(planter),
            Some(target),
        )
        .expect("authored RemoteC4Charge");
    {
        let placed = world.host_object(charge).unwrap();
        // Immobile target: bomber XZ snapped to the fixture's flat terrain.
        assert_eq!(placed.get_position(), Vec3::new(5.0, 0.0, 7.0));
        assert_eq!(placed.get_orientation(), 0.75, "same yaw as the bomber");
        // StickyBombUpdate.cpp:76-135 stores the TARGET in generic
        // ProducerID; the planter bond lives in mine_data.
        assert_eq!(placed.work.producer_id, Some(target));
        assert_eq!(placed.remote_charge_planter(), Some(planter));
        // Authored charges are not synthetic mine pads: no weapon strip,
        // no invented stealth grant, no NO_ATTACK_FROM_AI flag.
        assert!(
            !placed.has_object_status_bit("NO_ATTACK_FROM_AI"),
            "authored placement must not add the synthetic mine flag"
        );
    }
    // initStickyBomb queues the authored StickyBombCreated at the final pose.
    let final_pos = world.host_object(charge).unwrap().get_position();
    assert!(
        world.queued_audio_events.iter().any(|event| {
            event.event_type == "ColonelBurtonSetDemoCharge"
                && event.position == Some(final_pos)
        }),
        "authored StickyBombCreated at the final pose: {:?}",
        world.queued_audio_events
    );
}

#[test]
fn sticky_bomb_destroyed_when_target_dies() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    admit_retail_remote_c4(&mut logic);
    let mut tank = logic.definitions.templates["TestTank"].clone();
    tank.set_health(100.0);
    tank.add_kind_of(KindOf::Vehicle);
    logic.definitions.templates.insert("TestTank".into(), tank);
    let tid = logic
        .create_object("TestTank", Team::GLA, glam::Vec3::ZERO)
        .unwrap();
    let charge = logic
        .place_remote_demo_charge(Team::USA, glam::Vec3::ZERO, None, Some(tid))
        .expect("charge");
    logic.destroy_object(tid).unwrap();
    // Ensure target is gone/dead for sticky check.
    if let Some(t) = logic.objects.get_mut(&tid) {
        t.status.effectively_dead = true;
        t.active_body_ledger.health.current = 0.0;
    }
    logic
        .update_sticky_bomb_attachments_with_effects(&mut Default::default())
        .unwrap();
    let charge_alive = logic
        .objects
        .get(&charge)
        .map(|o| o.is_alive())
        .unwrap_or(false);
    assert!(
        !charge_alive || logic.observations.combat.sticky_bomb_target_deaths >= 1,
        "charge must die with target"
    );
}

#[test]
fn plant_timed_demo_charge_command_plants_after_reach() {
    let mut game_logic = GameLogic::new();
    admit_retail_remote_c4(&mut game_logic);
    ensure_ability_opponents(&mut game_logic, Team::USA, Team::GLA);
    ensure_test_structure_template(&mut game_logic);
    // SpecialAbilityUpdate needs both its authored timing and the matching
    // SpecialAbility power module. A bare TestTank is not Colonel Burton.
    let mut burton = game_logic.definitions.templates["AmericaInfantryColonelBurton"].clone();
    burton.add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .add_kind_of(KindOf::Hero)
        .set_health(200.0);
    burton.powers.charge_plant_abilities.push(crate::game_logic::ChargePlantAbilityMetadata {
        special_power_template: "SpecialAbilityColonelBurtonTimedCharges".into(),
        unpack_time_ms: 5_500,
        pack_time_ms: 0,
        pack_unpack_variation_factor: 0.0,
        flee_range_after_completion: 100.0,
        flip_object_after_unpacking: true,
        flip_object_after_packing: false,
        ..Default::default()
    });
    burton.powers.special_power_modules.push(crate::game_logic::SpecialPowerModuleMetadata {
        source_index: 0,
        module_tag: Some("TimedCharges".into()),
        module_kind: crate::game_logic::SpecialPowerModuleKind::SpecialAbility,
        special_power_template: "SpecialAbilityColonelBurtonTimedCharges".into(),
        special_power_template_id: 1,
        command_power: Some(crate::command_system::SpecialPowerType::BurtonTimedCharges),
        reload_time_frames: 0,
        required_science: None,
        public_timer: false,
        shared_n_sync: false,
        shortcut_power: false,
        update_module_starts_attack: true,
        starts_paused: false,
        scripted_special_power_only: false,
        cash_bounty: None,
        reference_object: None,
});
    game_logic.definitions.templates.insert("AmericaInfantryColonelBurton".into(), burton);

    let burton_id = game_logic
        .create_object("AmericaInfantryColonelBurton", Team::USA, Vec3::new(180.0, 0.0, 0.0))
        .expect("burton should be created");
    let target_id = game_logic
        .create_object("TestBuilding", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("building should be created");
    // NeedToFace schedules a locomotor goal; AI updates alone cannot rotate
    // an object. Supply a real ground locomotor and tick the movement owner.
    crate::fixture_content::locomote(
        game_logic.host_object_mut(burton_id).unwrap(),
        &["Surfaces = GROUND", "Speed = 30", "Acceleration = 100", "TurnRate = 180"],
    );

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::PlantTimedDemoCharge { target_id },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![burton_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    // Not planted while out of range.
    assert_eq!(game_logic.mine_places(), 0);
    assert_eq!(game_logic.hero_abilities().timed_charges_planted, 0);

    {
        let ai_entry_frame = game_logic.timing.frame;
        let (burton, fixture_partition_burton) = game_logic
            .host_object_and_partition_mut(burton_id)
            .expect("burton should exist");
        burton.set_position_with_partition_owner(
            Vec3::new(2.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_burton,
        );
        burton.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        burton.targeting.target = Some(target_id);
    }
    // C++ NeedToFace precedes Unpack; facing consumes a variable number of
    // ticks at the unit's turn rate — drive to the plant with bounded ticks.
    for _ in 0..1200 {
        game_logic.timing.frame = game_logic.timing.frame.saturating_add(1);
        game_logic
            .update_ai(&[burton_id, target_id], LOGIC_FRAME_TIMESTEP)
            .expect("receiving AI operation succeeds");
        game_logic.update_movement_for_test(&[burton_id, target_id], LOGIC_FRAME_TIMESTEP);
        if game_logic.mine_places() >= 1 {
            break;
        }
    }

    assert!(
        game_logic.mine_places() >= 1,
        "timed charge must be placed on contact"
    );
    assert!(
        game_logic.hero_abilities().timed_charges_planted >= 1,
        "timed charge plant counter must increment"
    );

    let charge_count = game_logic
        .host_objects()
        .registered_values()
        .filter(|o| {
            o.effects.mine_data
                .as_ref()
                .map(|d| {
                    d.kind == crate::game_logic::host_mines::HostMineKind::TimedDemoCharge
                        && d.is_active()
                        && d.attached_to == Some(target_id)
                })
                .unwrap_or(false)
        })
        .count();
    assert!(
        charge_count >= 1,
        "sticky timed charge must attach to target"
    );
}

#[test]
fn remote_charge_requires_receiving_sticky_object() {
    let mut world = GameLogic::new();
    assert!(world.place_remote_demo_charge(Team::USA, Vec3::ZERO, None, None).is_none());
    assert_eq!(world.mine_places(), 0);
    assert!(!world.definitions.templates.contains_key("RemoteC4Charge"));
}

#[cfg(feature = "game_client")]
#[test]
fn slow_death_final_fx_precedes_final_weapon_fx_and_damage() {
    use game_engine::common::ini::INI;
    let mut world = GameLogic::new();
    let catalog = world.with_own_services(|| {
        INI::new().with_inline_source(
            "FXList FX_SlowFinalOrder\n Sound\n Name = SlowFinalCue\n End\nEnd\nFXList FX_SlowWeaponOrder\n Sound\n Name = SlowWeaponCue\n End\nEnd\n",
            |ini| ini.parse_current_file(),
        ).expect("authored FXList content");
        let mut catalog = game_client::fx_list::FXListStore::new();
        for name in ["FX_SlowFinalOrder", "FX_SlowWeaponOrder"] {
            let definition = game_engine::common::ini::ini_fx_list::get_fx_list_store()
                .find_fx_list(name).expect("authored FXList").clone();
            catalog.add_fx_list(name.into(), game_client::fx_list::FXList::from_definition(&definition));
        }
        catalog
    });
    world.admit_fx_catalog(catalog);
    let mut weapons = std::collections::HashMap::new();
    crate::assets::ini_template_loader::parse_weapon_definitions_ini_into(
        &mut weapons,
        "Weapon SlowFinalWeapon\n PrimaryDamage = 200\n PrimaryDamageRadius = 25\n DamageType = EXPLOSION\n DeathType = EXPLODED\n WeaponSpeed = 99999\n ProjectileObject = NONE\n RadiusDamageAffects = SELF ALLIES ENEMIES NEUTRALS\n FireFX = FX_SlowWeaponOrder\nEnd\n",
        crate::assets::ini_template_loader::WeaponDefinitionLoadType::Normal,
    );
    let content = crate::assets::ReceivingObjectContent::from_sources([(
        "slow-final-order.ini".into(),
        "Object SlowFinalSource\n KindOf = VEHICLE\n Body = ActiveBody Body\n MaxHealth = 1\n InitialHealth = 1\n End\n Behavior = SlowDeathBehavior Slow\n DestructionDelay = 1\n FX = FINAL FX_SlowFinalOrder\n Weapon = FINAL SlowFinalWeapon\n End\nEnd\nObject SlowFinalVictim\n KindOf = VEHICLE\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\nEnd\n".into(),
    )]).unwrap();
    world.admit_receiving_module_content_with_weapons(content, Some(generals_sim::weapon::WeaponCatalog::from_named_definitions(weapons).unwrap())).unwrap();
    world.add_player(Player::new(0, Team::USA, "SlowDeathOwner", true));
    let source = world.create_object_for_player("SlowFinalSource", 0, Vec3::new(80.0, 0.0, 80.0)).unwrap();
    let victim = world.create_object_for_player("SlowFinalVictim", 0, Vec3::new(85.0, 0.0, 80.0)).unwrap();
    {
        let shroud = world.services.world_services.shroud();
        let mut shroud = shroud.lock().unwrap();
        shroud.init_shroud_grid(400.0, 400.0);
        // FINAL uses doFXObj while Weapon::privateFireWeapon uses doFXPos;
        // the latter needs the terrain cell visible, not just an object override.
        let center = glam::Vec3::new(80.0, 80.0, 0.0);
        shroud.do_shroud_reveal(&center, 100.0, 1);
        assert_eq!(shroud.get_shroud_state(0, &center), generals_sim::shroud::ShroudState::Visible);
        shroud.set_host_object_shroud_status(0, source.0, generals_sim::object::ObjectShroudStatus::Clear);
    }
    world.apply_owned_kill(source, crate::game_logic::combat::DamageType::Unresistable,
        crate::game_logic::host_usa_pilot::HostDeathType::Normal).unwrap();
    assert_eq!(world.host_object(victim).unwrap().active_body_ledger.health.current, 100.0);
    let mut audio = crate::game_logic::containment_audio_test_support::manager(&["SlowFinalCue", "SlowWeaponCue"]);
    world.timing.frame += 1;
    world.update_ai_with_effects(&[source], LOGIC_FRAME_TIMESTEP,
        &mut crate::game_logic::ScriptPresentationEffects {
            audio: Some(&mut audio),
            ..Default::default()
        }).expect("authored slow-death final phase");
    let events: Vec<_> = audio.pending_play_events().map(|event| event.get_event_name()).collect();
    assert_eq!(events, ["SlowFinalCue", "SlowWeaponCue"]);
    assert!(world.host_object(victim).is_none_or(|object| !object.is_alive()),
        "the final weapon must apply its real lethal damage");
}

#[test]
fn plant_and_detonate_remote_demo_charge() {
    let mut game_logic = GameLogic::new();
    admit_retail_remote_c4(&mut game_logic);
    ensure_ability_opponents(&mut game_logic, Team::USA, Team::GLA);
    ensure_test_structure_template(&mut game_logic);
    ensure_test_infantry_template(&mut game_logic);
    // SpecialAbilityUpdate needs both its authored timing and the matching
    // SpecialAbility power module. A bare TestTank is not Colonel Burton.
    let mut burton = game_logic.definitions.templates["AmericaInfantryColonelBurton"].clone();
    burton.add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .add_kind_of(KindOf::Hero)
        .set_health(200.0);
    burton.powers.charge_plant_abilities.push(crate::game_logic::ChargePlantAbilityMetadata {
        special_power_template: "SpecialAbilityColonelBurtonRemoteCharges".into(),
        unpack_time_ms: 5_500,
        pack_time_ms: 0,
        pack_unpack_variation_factor: 0.0,
        flee_range_after_completion: 100.0,
        flip_object_after_unpacking: true,
        flip_object_after_packing: false,
        ..Default::default()
    });
    burton.powers.special_power_modules.push(crate::game_logic::SpecialPowerModuleMetadata {
        source_index: 0,
        module_tag: Some("RemoteCharges".into()),
        module_kind: crate::game_logic::SpecialPowerModuleKind::SpecialAbility,
        special_power_template: "SpecialAbilityColonelBurtonRemoteCharges".into(),
        special_power_template_id: 1,
        command_power: Some(crate::command_system::SpecialPowerType::BurtonRemoteCharges),
        reload_time_frames: 0,
        required_science: None,
        public_timer: false,
        shared_n_sync: false,
        shortcut_power: false,
        update_module_starts_attack: true,
        starts_paused: false,
        scripted_special_power_only: false,
        cash_bounty: None,
        reference_object: None,
});
    game_logic.definitions.templates.insert("AmericaInfantryColonelBurton".into(), burton);

    let burton_id = game_logic
        .create_object("AmericaInfantryColonelBurton", Team::USA, Vec3::new(180.0, 0.0, 0.0))
        .expect("burton should be created");
    let target_id = game_logic
        .create_object("TestBuilding", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("building should be created");
    let enemy_id = game_logic
        .create_object("TestInfantry", Team::GLA, Vec3::new(5.0, 0.0, 0.0))
        .expect("enemy near charge");
    // NeedToFace schedules a locomotor goal; AI updates alone cannot rotate
    // an object. Supply a real ground locomotor and tick the movement owner.
    crate::fixture_content::locomote(
        game_logic.host_object_mut(burton_id).unwrap(),
        &["Surfaces = GROUND", "Speed = 30", "Acceleration = 100", "TurnRate = 180"],
    );

    let enemy_hp_before = game_logic
        .host_object(enemy_id)
        .map(|o| o.active_body_ledger.health.current)
        .unwrap_or(0.0);

    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::PlantRemoteDemoCharge { target_id },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![burton_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    assert_eq!(game_logic.mine_places(), 0);
    assert_eq!(game_logic.hero_abilities().remote_charges_planted, 0);

    {
        let ai_entry_frame = game_logic.timing.frame;
        let (burton, fixture_partition_burton) = game_logic
            .host_object_and_partition_mut(burton_id)
            .expect("burton should exist");
        burton.set_position_with_partition_owner(
            Vec3::new(2.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            fixture_partition_burton,
        );
        burton.set_ai_state(
            AIState::SpecialAbility,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        burton.targeting.target = Some(target_id);
    }
    // C++ NeedToFace precedes Unpack; facing consumes a variable number of
    // ticks at the unit's turn rate — drive to the plant with bounded ticks.
    for _ in 0..1200 {
        game_logic.timing.frame = game_logic.timing.frame.saturating_add(1);
        game_logic
            .update_ai(&[burton_id, target_id, enemy_id], LOGIC_FRAME_TIMESTEP)
            .expect("receiving AI operation succeeds");
        game_logic.update_movement_for_test(&[burton_id, target_id, enemy_id], LOGIC_FRAME_TIMESTEP);
        if game_logic.mine_places() >= 1 {
            break;
        }
    }

    assert!(
        game_logic.mine_places() >= 1,
        "remote charge must be placed on contact"
    );
    assert!(
        game_logic.hero_abilities().remote_charges_planted >= 1,
        "remote charge plant counter must increment"
    );

    let charge_id = game_logic
        .host_objects()
        .registered()
        .find_map(|(id, o)| {
            o.effects.mine_data.as_ref().and_then(|d| {
                if d.kind == crate::game_logic::host_mines::HostMineKind::RemoteDemoCharge
                    && d.is_active()
                    && d.attached_to == Some(target_id)
                    && d.producer_id == Some(burton_id)
                    && d.detonate_at_frame.is_none()
                {
                    Some(*id)
                } else {
                    None
                }
            })
        })
        .expect("sticky remote charge must attach without auto-timer");

    // Reuse all object IDs in another world. A remote trigger must only see
    // the receiving world's objects, including its producer and sticky list.
    let mut other = GameLogic::new();
    admit_retail_remote_c4(&mut other);
    ensure_ability_opponents(&mut other, Team::USA, Team::GLA);
    let source = &game_logic.definitions.templates["AmericaInfantryColonelBurton"];
    let receiver = other.definitions.templates.get_mut("AmericaInfantryColonelBurton").unwrap();
    receiver.powers.charge_plant_abilities = source.powers.charge_plant_abilities.clone();
    receiver.powers.special_power_modules = source.powers.special_power_modules.clone();
    ensure_test_structure_template(&mut other);
    ensure_test_infantry_template(&mut other);
    let other_burton = other.create_object("AmericaInfantryColonelBurton", Team::USA, Vec3::new(180.0, 0.0, 0.0)).unwrap();
    let other_target = other.create_object("TestBuilding", Team::GLA, Vec3::ZERO).unwrap();
    let other_enemy = other.create_object("TestInfantry", Team::GLA, Vec3::new(5.0, 0.0, 0.0)).unwrap();
    crate::fixture_content::locomote(
        other.host_object_mut(other_burton).unwrap(),
        &["Surfaces = GROUND", "Speed = 30", "Acceleration = 100", "TurnRate = 180"],
    );
    other.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::PlantRemoteDemoCharge { target_id: other_target },
        player_id: 0,
        command_id: 1,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![other_burton],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    other.process_commands();
    {
        let frame = other.timing.frame;
        let (unit, partition) = other.host_object_and_partition_mut(other_burton).unwrap();
        unit.set_position_with_partition_owner(Vec3::new(2.0, 0.0, 0.0), 0, &mut Default::default(), partition);
        unit.set_ai_state(AIState::SpecialAbility, frame, &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
        unit.targeting.target = Some(other_target);
    }
    for _ in 0..1200 {
        other.timing.frame = other.timing.frame.saturating_add(1);
        other.update_ai(&[other_burton, other_target, other_enemy], LOGIC_FRAME_TIMESTEP).expect("receiving AI operation succeeds");
        other.update_movement_for_test(&[other_burton, other_target, other_enemy], LOGIC_FRAME_TIMESTEP);
        if other.mine_places() != 0 {
            break;
        }
    }
    let other_charge = other.host_objects().registered().find_map(|(id, object)| {
        object.effects.mine_data.as_ref().filter(|mine| {
            mine.kind == crate::game_logic::host_mines::HostMineKind::RemoteDemoCharge
                && mine.is_active()
                && mine.producer_id == Some(other_burton)
                && mine.attached_to == Some(other_target)
        }).map(|_| *id)
    }).expect("second world plants its own remote charge");
    assert_eq!((other_burton, other_target, other_enemy, other_charge), (burton_id, target_id, enemy_id, charge_id));
    let other_enemy_hp = other.host_object(other_enemy).unwrap().active_body_ledger.health.current;

    // Advance many frames — remote charge must NOT auto-detonate.
    for _ in 0..400 {
        game_logic.update_mines_and_demo_traps().unwrap();
        game_logic.timing.frame = game_logic.timing.frame.saturating_add(1);
    }
    assert!(
        game_logic
            .host_object(charge_id)
            .and_then(|o| o.effects.mine_data.as_ref())
            .map(|d| d.is_active())
            .unwrap_or(false),
        "remote charge must remain live without DetonateRemoteDemoCharges"
    );
    assert_eq!(
        game_logic.mine_timed_detonations(),
        0,
        "remote charge must not use timed detonation path"
    );

    // Detonate via command.
    game_logic.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::DetonateRemoteDemoCharges,
        player_id: 0,
        command_id: 2,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![burton_id],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    game_logic.process_commands();

    assert!(
        game_logic.hero_abilities().remote_charges_planted >= 1
            && game_logic.hero_abilities().remote_charges_detonated >= 1,
        "remote charge plant/detonate counters must increment"
    );
    assert!(
        game_logic.mine_manual_detonations() >= 1,
        "remote detonate uses manual detonation residual counter"
    );

    assert_eq!(game_logic.host_object(enemy_id).unwrap().active_body_ledger.health.current, enemy_hp_before,
        "the authored one-frame SlowDeath must not fire on the detonation command");
    game_logic.timing.frame += 1;
    game_logic.update_ai(&[charge_id], LOGIC_FRAME_TIMESTEP).expect("charge death update");
    assert!(game_logic.host_object(enemy_id).is_none_or(|enemy| !enemy.is_alive()),
        "BurtonC4ChargeWeapon primary blast must kill the 80-health infantry");
    assert!(game_logic.host_object(target_id).is_none_or(|target| !target.is_alive()),
        "the 2000-damage primary blast must kill the 1200-health target");
    assert!(other.host_object(other_charge).unwrap().effects.mine_data.as_ref().unwrap().is_active());
    assert_eq!(other.host_object(other_enemy).unwrap().active_body_ledger.health.current, other_enemy_hp);
    assert_eq!(other.mine_manual_detonations(), 0);
    other.queue_command(crate::command_system::GameCommand {
        command_type: crate::command_system::CommandType::DetonateRemoteDemoCharges,
        player_id: 0,
        command_id: 3,
        timestamp: std::time::SystemTime::now(),
        selected_units: vec![other_burton],
        modifier_keys: crate::command_system::ModifierKeys::default(),
    });
    other.process_commands();
    assert_eq!(other.mine_manual_detonations(), 1);
    other.timing.frame += 1;
    other.update_ai(&[other_charge], LOGIC_FRAME_TIMESTEP).expect("other charge death update");
    assert!(other.host_object(other_enemy).is_none_or(|enemy| !enemy.is_alive()));
    assert!(other.host_object(other_target).is_none_or(|target| !target.is_alive()));
}

/// Authored `SpecialAbilityUpdate` planters with an explicit
/// `SpecialObject`/`MaxSpecialObjects`/`SpecialObjectsPersistent` policy
/// (C++ `SpecialAbilityUpdate.cpp:1599-1647`). `PlainPlanterNoObject`
/// authors the update without a SpecialObject; `UniqueSpecialObjectTargets`
/// is authored only to prove the unread field never gates placement.
fn admit_authored_charge_planters(game: &mut GameLogic) {
    game.admit_receiving_module_content(
        crate::assets::ReceivingObjectContent::from_sources([(
            "authored-charge-planters.ini".into(),
            "Object PlainPlanter\n KindOf = INFANTRY SELECTABLE\n Body = ActiveBody Body\n MaxHealth = 200\n InitialHealth = 200\n End\n Behavior = SpecialAbilityUpdate TimedTag\n  SpecialPowerTemplate = SpecialAbilityColonelBurtonTimedCharges\n  SpecialObject = ModdedCharge\n  MaxSpecialObjects = 1\n  SpecialObjectsPersistent = Yes\n  UniqueSpecialObjectTargets = Yes\n End\nEnd\n\
             Object PlainPlanterTwo\n KindOf = INFANTRY SELECTABLE\n Body = ActiveBody Body\n MaxHealth = 200\n InitialHealth = 200\n End\n Behavior = SpecialAbilityUpdate TimedTag\n  SpecialPowerTemplate = SpecialAbilityColonelBurtonTimedCharges\n  SpecialObject = ModdedCharge\n  MaxSpecialObjects = 2\n  SpecialObjectsPersistent = Yes\n End\nEnd\n\
             Object PlainPlanterReplace\n KindOf = INFANTRY SELECTABLE\n Body = ActiveBody Body\n MaxHealth = 200\n InitialHealth = 200\n End\n Behavior = SpecialAbilityUpdate TimedTag\n  SpecialPowerTemplate = SpecialAbilityColonelBurtonTimedCharges\n  SpecialObject = ModdedCharge\n  MaxSpecialObjects = 1\n  SpecialObjectsPersistent = No\n End\nEnd\n\
             Object PlainPlanterNoObject\n KindOf = INFANTRY SELECTABLE\n Body = ActiveBody Body\n MaxHealth = 200\n InitialHealth = 200\n End\n Behavior = SpecialAbilityUpdate TimedTag\n  SpecialPowerTemplate = SpecialAbilityColonelBurtonTimedCharges\n End\nEnd\n\
             Object ModdedCharge\n KindOf = PROJECTILE MINE NO_COLLIDE\n Body = HighlanderBody Body\n MaxHealth = 1\n InitialHealth = 1\n End\n Behavior = StickyBombUpdate Sticky\n End\n Behavior = LifetimeUpdate Lifetime\n  MinLifetime = 15000\n  MaxLifetime = 15000\n End\nEnd\n\
             Object ChargeTarget\n KindOf = STRUCTURE IMMOBILE\n Body = ActiveBody Body\n MaxHealth = 1000\n InitialHealth = 1000\n End\nEnd\n"
                .into(),
        )])
        .expect("authored charge planter content"),
    )
    .expect("admit authored charge planter content");
}

fn modded_charges(world: &GameLogic) -> Vec<(ObjectId, String)> {
    world
        .host_objects()
        .registered()
        .filter(|(_, object)| object.identity.template_name == "ModdedCharge")
        .map(|(id, object)| (*id, object.identity.template_name.clone()))
        .collect()
}

#[test]
fn authored_charge_uses_its_special_object_and_per_planter_limit() {
    let mut world = GameLogic::new();
    admit_authored_charge_planters(&mut world);
    world.add_player(Player::new(0, Team::USA, "USA", true));
    let planter_a = world
        .create_object("PlainPlanter", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let planter_b = world
        .create_object("PlainPlanter", Team::USA, Vec3::new(50.0, 0.0, 0.0))
        .unwrap();
    let target = world
        .create_object("ChargeTarget", Team::GLA, Vec3::new(500.0, 0.0, 500.0))
        .unwrap();

    world.set_current_frame(10);
    let first = world
        .place_timed_demo_charge(
            Team::USA,
            target_position(&world, target),
            Some(planter_a),
            Some(target),
            None,
        )
        .expect("authored SpecialObject placement succeeds");
    let charge = world.host_object(first).unwrap();
    assert_eq!(
        charge.identity.template_name, "ModdedCharge",
        "the authored SpecialObject is selected, not a stock charge name",
    );
    assert_eq!(
        charge
            .life.native_lifecycle
            .as_ref()
            .and_then(|lifecycle| lifecycle.first_lifetime_deadline()),
        Some(10 + 450),
        "ModdedCharge keeps its own authored 15000 ms lifetime",
    );
    assert_eq!(
        charge.effects.mine_data.as_ref().unwrap().producer_id,
        Some(planter_a),
        "charge roster is keyed by the planter",
    );

    // Persistent at the cap: the same planter cannot place a second.
    assert_eq!(
        world.place_timed_demo_charge(
            Team::USA,
            Vec3::new(600.0, 0.0, 600.0),
            Some(planter_a),
            None,
            None,
        ),
        None,
        "persistent MaxSpecialObjects = 1 blocks the second charge",
    );
    assert_eq!(modded_charges(&world).len(), 1);

    // `UniqueSpecialObjectTargets` is parsed but never read in GeneralsMD:
    // a different planter may still place on the very same target.
    assert!(
        world
            .place_timed_demo_charge(
                Team::USA,
                target_position(&world, target),
                Some(planter_b),
                Some(target),
                None,
            )
            .is_some(),
        "per-planter policy is not a global target exclusion",
    );
    assert_eq!(modded_charges(&world).len(), 2);

    // MaxSpecialObjects = 2 also allows one planter to stick the same
    // target twice.
    let planter_two = world
        .create_object("PlainPlanterTwo", Team::USA, Vec3::new(100.0, 0.0, 0.0))
        .unwrap();
    let pos = target_position(&world, target);
    assert!(
        world
            .place_timed_demo_charge(Team::USA, pos, Some(planter_two), Some(target), None)
            .is_some()
            && world
                .place_timed_demo_charge(Team::USA, pos, Some(planter_two), Some(target), None)
                .is_some(),
        "no unique-target enforcement blocks the second stick",
    );
    assert_eq!(
        world.place_timed_demo_charge(Team::USA, pos, Some(planter_two), Some(target), None),
        None,
        "the authored cap still applies",
    );
    assert_eq!(modded_charges(&world).len(), 4);
}

#[test]
fn authored_charge_replaces_previous_when_not_persistent() {
    let mut world = GameLogic::new();
    admit_authored_charge_planters(&mut world);
    world.add_player(Player::new(0, Team::USA, "USA", true));
    let planter = world
        .create_object("PlainPlanterReplace", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let target = world
        .create_object("ChargeTarget", Team::GLA, Vec3::new(500.0, 0.0, 500.0))
        .unwrap();

    world.set_current_frame(10);
    let first = world
        .place_timed_demo_charge(
            Team::USA,
            target_position(&world, target),
            Some(planter),
            Some(target),
            None,
        )
        .expect("first authored charge placed");
    let second = world
        .place_timed_demo_charge(
            Team::USA,
            target_position(&world, target),
            Some(planter),
            Some(target),
            None,
        )
        .expect("non-persistent cap replaces, it does not fail");
    assert_ne!(first, second);
    let replaced = world
        .host_object(first)
        .expect("C++ destroyObject queues physical removal for end-of-frame processing");
    assert!(
        replaced.status.destroyed,
        "the previous charge is destroy-latched outright, not left dead or ticking",
    );
    assert_eq!(
        modded_charges(&world).len(),
        2,
        "C++ keeps the object list stable until processDestroyList",
    );
    world.process_destroy_list();
    assert!(world.host_object(first).is_none());
    assert_eq!(modded_charges(&world), vec![(second, "ModdedCharge".to_string())]);
}

#[test]
fn authored_charge_without_special_object_is_a_noop() {
    let mut world = GameLogic::new();
    admit_authored_charge_planters(&mut world);
    world.add_player(Player::new(0, Team::USA, "USA", true));
    let planter = world
        .create_object("PlainPlanterNoObject", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let target = world
        .create_object("ChargeTarget", Team::GLA, Vec3::new(500.0, 0.0, 500.0))
        .unwrap();

    world.set_current_frame(10);
    assert_eq!(
        world.place_timed_demo_charge(
            Team::USA,
            target_position(&world, target),
            Some(planter),
            Some(target),
            None,
        ),
        None,
        "an authored ability with no SpecialObject places nothing",
    );
    assert_eq!(
        world.host_objects().registered().count(),
        2,
        "the unbound stock charge names are not used as a fallback",
    );
}
