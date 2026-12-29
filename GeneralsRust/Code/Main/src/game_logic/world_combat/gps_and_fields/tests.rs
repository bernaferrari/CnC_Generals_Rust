use super::*;
use crate::game_logic::{Player, ThingTemplate};

fn gps_module() -> crate::game_logic::object::StealthUpdateData {
    crate::game_logic::object::StealthUpdateData {
        stealth_delay_frames: 60,
        innate_stealth: false,
        granted_by_special_power: true,
        ..Default::default()
    }
}

fn insert_speaker_and_infantry(logic: &mut GameLogic) {
    let mut tower_tpl = ThingTemplate::new("ChinaSpeakerTower");
    tower_tpl
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(300.0)
        .set_cost(500, 0);
    logic
        .definitions.templates
        .insert("ChinaSpeakerTower".to_string(), tower_tpl);

    // PropagandaTowerBehavior.cpp:280 grants ENTHUSIASTIC only when
    // hasAnyDamageWeapon(), so the buffed infantry carries a real weapon.
    let mut inf = ThingTemplate::new("TestInfantry");
    inf.set_primary_weapon_name(crate::game_logic::weapon_bootstrap::RANGER_PRIMARY_WEAPON);
    inf.add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .add_kind_of(KindOf::Score)
        .set_health(80.0)
        .set_cost(0, 0);
    logic.definitions.templates.insert("TestInfantry".to_string(), inf);
}

fn propaganda_clock_world() -> (GameLogic, [ObjectId; 2], Vec<ObjectId>) {
    let mut game = GameLogic::new();
    // No numerical ROF bonus: each genuine bit transition must still draw.
    game.admit_weapon_bonus_entries(&[]);
    let mut rule = generals_sim::weapon::WeaponDefinition::new("PropagandaClockGun".into());
    rule.primary_damage = 1.0;
    rule.attack_range = 1000.0;
    rule.min_delay_between_shots = 600;
    rule.max_delay_between_shots = 900;
    rule.clip_size = 0;
    rule.projectile_name = "NONE".into();
    game.admit_receiving_weapon_snapshot(vec![(rule.name.clone(), rule)])
        .unwrap();
    // Receiving admission is authoritative for every spawned object; a
    // synthetic host template cannot supply a missing tower definition.
    // Author the behavior as well as the body so production discovers the
    // source by module, not the legacy ChinaSpeakerTower name fallback.
    game.admit_receiving_module_content(
        crate::assets::ReceivingObjectContent::from_sources([(
            "propaganda-clock.ini".into(),
            "Object PropagandaClockActor\nKindOf = INFANTRY CAN_ATTACK SCORE\n\
             WeaponSet\nConditions = None\nWeapon = PRIMARY PropagandaClockGun\nEnd\n\
             Body = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\n\
             Behavior = AIUpdateInterface AI\nEnd\nEnd\n\
             Object ChinaSpeakerTower\nKindOf = STRUCTURE SELECTABLE\n\
             Body = ActiveBody BodyTag\nMaxHealth = 300\nInitialHealth = 300\nEnd\n\
             Behavior = PropagandaTowerBehavior Tower\nRadius = 150\n\
             DelayBetweenUpdates = 2000\nHealPercentEachSecond = 2%\n\
             UpgradedHealPercentEachSecond = 4%\n\
             UpgradeRequired = Upgrade_ChinaSubliminalMessaging\nEnd\nEnd\n"
                .into(),
        )])
        .unwrap(),
    )
    .unwrap();
    for id in [1, 2] {
        let mut player = Player::new(id, Team::China, "TowerOwner", id == 1);
        player.alliance_team = 1;
        player.add_completed_upgrade(
            crate::game_logic::host_propaganda::UPGRADE_CHINA_SUBLIMINAL_MESSAGING,
        );
        game.add_player(player);
    }
    let mut enemy = Player::new(3, Team::USA, "Enemy", false);
    enemy.alliance_team = 3;
    game.add_player(enemy);
    for owner in [1, 2] {
        game.create_object_for_player("ChinaSpeakerTower", owner, Vec3::ZERO)
            .unwrap();
    }
    let towers: Vec<_> = game
        .objects
        .registered()
        .filter(|(_, object)| object.identity.template_name == "ChinaSpeakerTower")
        .map(|(id, _)| *id)
        .collect();
    let mut recipients = Vec::new();
    for x in [10.0, 20.0] {
        recipients.push(
            game.create_object_for_player("PropagandaClockActor", 1, Vec3::new(x, 0.0, 0.0))
                .unwrap(),
        );
    }
    let enemy = game
        .create_object_for_player("PropagandaClockActor", 3, Vec3::new(400.0, 0.0, 0.0))
        .unwrap();
    game.timing.frame = 60;
    for &recipient in &recipients {
        assert!(game.fire_owned_passive_weapon(recipient, enemy, 0, Vec3::ZERO));
        game.host_object_mut(recipient).unwrap().active_body_ledger.health.current = 40.0;
    }
    game.update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    // Lock the source contract: doScan prepends its partition iterator.
    let mut inside: Vec<_> = game
        .partition_manager
        .ids_in_radius_iterator_order(0.0, 0.0, 150.0, |id| recipients.contains(&ObjectId(id)))
        .into_iter()
        .map(ObjectId)
        .collect();
    inside.reverse();
    assert_eq!(inside.len(), 2);
    game.timing.logic_random.seed_random(0x51A7);
    (game, [towers[0], towers[1]], inside)
}

fn assert_propaganda_clock_events(
    game: &GameLogic,
    random: &game_engine::common::random_value::SessionRandom,
    inside: &[ObjectId],
    callbacks_per_target: usize,
) {
    for &id in inside {
        let mut deadline = 0;
        for _ in 0..callbacks_per_target {
            deadline = game.timing.frame + random.next_int(600, 900) as u32;
        }
        let weapon = game.host_object(id).unwrap().armament.slot(0).unwrap();
        assert_eq!(weapon.next_fire_frame, deadline);
        assert_eq!(weapon.reload_started_frame, game.timing.frame);
        assert_eq!(weapon.last_bonus_rof, 1.0);
    }
    assert_eq!(game.timing.logic_random.seed_words(), random.seed_words());
}

#[test]
fn propaganda_clock_enthusiastic_callback_precedes_subliminal_callback() {
    let (mut game, _, inside) = propaganda_clock_world();
    game.admit_weapon_bonus_entries(&[
        game_engine::common::ini::ini_game_data::WeaponBonusEntry {
            condition: "ENTHUSIASTIC".into(),
            field: "RATE_OF_FIRE".into(),
            value: 10000.0,
        },
    ]);
    let expected = game_engine::common::random_value::SessionRandom::from_state(
        game.timing.logic_random.snapshot(),
    );
    game.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    for &id in &inside {
        // ENTHUSIASTIC's first restart floors the delay to zero. The
        // subsequent SUBLIMINAL callback now sees READY and must not draw.
        // Reversing the conditions would consume two draws per recipient.
        expected.next_int(600, 900);
        let target = game.host_object(id).unwrap();
        assert!(target.armament.bonuses.enthusiastic && target.armament.bonuses.subliminal);
        let weapon = target.armament.slot(0).unwrap();
        assert_eq!(weapon.next_fire_frame, game.timing.frame);
        assert_eq!(weapon.reload_started_frame, game.timing.frame);
    }
    assert_eq!(game.timing.logic_random.seed_words(), expected.seed_words());
}

#[test]
fn propaganda_clock_dispatches_each_bit_in_inside_order_without_numeric_rof_change() {
    let (mut game, _, inside) = propaganda_clock_world();
    let expected = game_engine::common::random_value::SessionRandom::from_state(
        game.timing.logic_random.snapshot(),
    );
    game.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    assert_propaganda_clock_events(&game, &expected, &inside, 2);
    for &id in &inside {
        let target = game.host_object(id).unwrap();
        assert!(target.armament.bonuses.enthusiastic && target.armament.bonuses.subliminal);
        // Two towers still deliver only the first benefactor's one tick.
        assert!((target.active_body_ledger.health.current - (40.0 + 4.0 / 30.0)).abs() < 0.0001);
    }
    let deadlines: Vec<_> = inside
        .iter()
        .map(|id| {
            game.host_object(*id)
                .unwrap()
                .armament.slot(0)
                .unwrap()
                .next_fire_frame
        })
        .collect();
    game.timing.frame += 1;
    game.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    assert_eq!(game.timing.logic_random.seed_words(), expected.seed_words());
    for (&id, deadline) in inside.iter().zip(deadlines) {
        assert_eq!(
            game.host_object(id)
                .unwrap()
                .armament.slot(0)
                .unwrap()
                .next_fire_frame,
            deadline
        );
    }
}

#[test]
fn propaganda_clock_preserves_overlapping_tower_remove_then_regrant_order() {
    for leaving_index in [0, 1] {
        for disabled in [false, true] {
            let (mut game, towers, inside) = propaganda_clock_world();
            game.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
            game.timing.frame += 60;
            if disabled {
                game.host_object_mut(towers[leaving_index])
                    .unwrap()
                    .status
                    .disabled_emp = true;
            } else {
                game.set_fixture_object_position(
                    towers[leaving_index],
                    Vec3::new(1000.0, 0.0, 0.0),
                );
            }
            let expected = game_engine::common::random_value::SessionRandom::from_state(
                game.timing.logic_random.snapshot(),
            );
            // C++ removes the entire first list before the next tower
            // grants. Consume removal draws in target order first.
            if leaving_index == 0 {
                for _ in &inside {
                    expected.next_int(600, 900);
                    expected.next_int(600, 900);
                }
            }
            game.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
            assert_propaganda_clock_events(&game, &expected, &inside, 2);
            for &id in &inside {
                let target = game.host_object(id).unwrap();
                assert_eq!(target.armament.bonuses.enthusiastic, leaving_index == 0);
                assert_eq!(target.armament.bonuses.subliminal, leaving_index == 0);
            }
            // A later surviving tower will regrant next tick, not via a
            // coverage union at the end of this tick.
            if leaving_index == 1 {
                game.timing.frame += 1;
                game.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
                assert_propaganda_clock_events(&game, &expected, &inside, 2);
            }
        }
    }
}

#[test]
fn propaganda_clock_delete_clears_immediately_even_with_another_tower_covering() {
    let (mut game, towers, inside) = propaganda_clock_world();
    game.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    game.timing.frame += 1;
    let expected = game_engine::common::random_value::SessionRandom::from_state(
        game.timing.logic_random.snapshot(),
    );
    game.destroy_object(towers[0]).unwrap();
    assert_propaganda_clock_events(&game, &expected, &inside, 2);
    for &id in &inside {
        let target = game.host_object(id).unwrap();
        assert!(!target.armament.bonuses.enthusiastic && !target.armament.bonuses.subliminal);
    }
    assert!(game.logistics.healing.propaganda_scan.inside(towers[0]).is_empty());
    game.destroy_object(towers[0]).unwrap();
    assert_eq!(game.timing.logic_random.seed_words(), expected.seed_words());
    game.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    assert_propaganda_clock_events(&game, &expected, &inside, 2);
}

#[test]
fn propaganda_clock_base_tower_does_not_clear_an_existing_subliminal_bit() {
    let (mut game, towers, inside) = propaganda_clock_world();
    game.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    for tower in towers {
        let owner = game.host_object(tower).unwrap().owner_player_id.unwrap();
        game.get_player_mut(owner)
            .unwrap()
            .completed_upgrades
            .clear();
        game.get_player_mut(owner)
            .unwrap()
            .unlocked_sciences
            .clear();
    }
    let before = game.timing.logic_random.seed_words();
    game.timing.frame += 1;
    game.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    for &id in &inside {
        assert!(game.host_object(id).unwrap().armament.bonuses.subliminal);
    }
    assert_eq!(game.timing.logic_random.seed_words(), before);
}

/// C++ PropagandaTowerBehavior.cpp:177-188 — EMP/underpowered (not HELD)
/// stops the pulse and removeAllInfluence clears ENTHUSIASTIC.
#[test]
fn propaganda_pulse_skips_disabled_except_held_and_removes_influence() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();
    let mut logic = GameLogic::new();
    insert_speaker_and_infantry(&mut logic);

    let tower_id = logic
        .create_object("ChinaSpeakerTower", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("tower");
    let unit_id = logic
        .create_object("TestInfantry", Team::China, Vec3::new(20.0, 0.0, 0.0))
        .expect("unit");
    {
        let unit = logic.host_object_mut(unit_id).expect("unit");
        let _ = unit.take_damage(40.0, 0, &mut health_events);
    }

    logic.timing.frame = 60;
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    {
        let unit = logic.host_object(unit_id).expect("unit");
        assert!(
            unit.armament.bonuses.enthusiastic,
            "enabled tower must grant ENTHUSIASTIC"
        );
    }
    let hp_after_pulse = logic.host_object(unit_id).expect("unit").active_body_ledger.health.current;

    {
        let tower = logic.host_object_mut(tower_id).expect("tower");
        tower.set_status_disabled_emp(true);
        assert!(tower.is_disabled());
    }
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    {
        let unit = logic.host_object(unit_id).expect("unit");
        assert!(
            !unit.armament.bonuses.enthusiastic,
            "disabled tower must removeAllInfluence (clear ENTHUSIASTIC)"
        );
        assert!(!unit.armament.bonuses.subliminal);
        assert!(
            (unit.active_body_ledger.health.current - hp_after_pulse).abs() < 0.01,
            "disabled tower must not keep healing"
        );
    }

    // HELD-only (contained) is not is_disabled — pulse continues.
    {
        let tower = logic.host_object_mut(tower_id).expect("tower");
        tower.set_status_disabled_emp(false);
        tower.transit.contained_by = Some(ObjectId(99));
        assert!(!tower.is_disabled());
    }
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    {
        let unit = logic.host_object(unit_id).expect("unit");
        assert!(
            unit.armament.bonuses.enthusiastic,
            "HELD-only tower must keep pulsing (C++ DISABLED_HELD exception)"
        );
    }
}

/// C++ PropagandaTowerBehavior.cpp:168-171 — OBJECT_STATUS_SOLD strips
/// influence immediately, even while the sell animation is still playing.
#[test]
fn propaganda_pulse_skips_sold_tower_and_removes_influence() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();
    let mut logic = GameLogic::new();
    insert_speaker_and_infantry(&mut logic);

    let tower_id = logic
        .create_object("ChinaSpeakerTower", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("tower");
    let unit_id = logic
        .create_object("TestInfantry", Team::China, Vec3::new(20.0, 0.0, 0.0))
        .expect("unit");
    {
        let unit = logic.host_object_mut(unit_id).expect("unit");
        let _ = unit.take_damage(40.0, 0, &mut health_events);
    }

    logic.timing.frame = 60;
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    {
        let unit = logic.host_object(unit_id).expect("unit");
        assert!(
            unit.armament.bonuses.enthusiastic,
            "enabled tower must grant ENTHUSIASTIC"
        );
    }
    let hp_after_pulse = logic.host_object(unit_id).expect("unit").active_body_ledger.health.current;

    {
        let tower = logic.host_object_mut(tower_id).expect("tower");
        tower.set_status_sold(true);
        assert!(tower.is_alive(), "sold tower is still alive during sell");
    }
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    {
        let unit = logic.host_object(unit_id).expect("unit");
        assert!(
            !unit.armament.bonuses.enthusiastic,
            "sold tower must removeAllInfluence (clear ENTHUSIASTIC)"
        );
        assert!(!unit.armament.bonuses.subliminal);
        assert!(
            (unit.active_body_ledger.health.current - hp_after_pulse).abs() < 0.01,
            "sold tower must not keep healing"
        );
    }
}

#[test]
fn listening_outpost_is_not_a_propaganda_heal_aura() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();
    let mut logic = GameLogic::new();
    insert_speaker_and_infantry(&mut logic);
    let mut outpost = ThingTemplate::new("ChinaVehicleListeningOutpost");
    outpost
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(200.0);
    logic
        .definitions.templates
        .insert("ChinaVehicleListeningOutpost".into(), outpost);
    let _out = logic
        .create_object(
            "ChinaVehicleListeningOutpost",
            Team::China,
            Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("outpost");
    let unit_id = logic
        .create_object("TestInfantry", Team::China, Vec3::new(20.0, 0.0, 0.0))
        .expect("unit");
    {
        let unit = logic.host_object_mut(unit_id).expect("unit");
        let _ = unit.take_damage(40.0, 0, &mut health_events);
    }
    let before = logic.host_object(unit_id).expect("unit").active_body_ledger.health.current;
    logic.timing.frame = 60;
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    let unit = logic.host_object(unit_id).expect("unit");
    assert!(!unit.armament.bonuses.enthusiastic);
    assert!((unit.active_body_ledger.health.current - before).abs() < 0.01);
}

#[test]
fn propaganda_scan_delay_lags_enter_and_leave() {
    let mut logic = GameLogic::new();
    insert_speaker_and_infantry(&mut logic);
    let _tower = logic
        .create_object("ChinaSpeakerTower", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("tower");
    let unit_id = logic
        .create_object("TestInfantry", Team::China, Vec3::new(250.0, 0.0, 0.0))
        .expect("unit");
    logic.timing.frame = 60;
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    assert!(
        !logic
            .host_object(unit_id)
            .unwrap()
            .armament.bonuses.enthusiastic
    );

    logic.set_fixture_object_position(unit_id, Vec3::new(20.0, 0.0, 0.0));
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    assert!(
        !logic
            .host_object(unit_id)
            .unwrap()
            .armament.bonuses.enthusiastic,
        "enter waits for next 2s scan"
    );

    logic.timing.frame +=
        crate::game_logic::host_propaganda::HOST_PROPAGANDA_DELAY_BETWEEN_UPDATES_FRAMES;
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    assert!(
        logic
            .host_object(unit_id)
            .unwrap()
            .armament.bonuses.enthusiastic
    );

    logic.set_fixture_object_position(unit_id, Vec3::new(300.0, 0.0, 0.0));
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    assert!(
        logic
            .host_object(unit_id)
            .unwrap()
            .armament.bonuses.enthusiastic,
        "leave keeps buff until next scan"
    );
    logic.timing.frame +=
        crate::game_logic::host_propaganda::HOST_PROPAGANDA_DELAY_BETWEEN_UPDATES_FRAMES;
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    assert!(
        !logic
            .host_object(unit_id)
            .unwrap()
            .armament.bonuses.enthusiastic
    );
}

#[test]
fn emperor_in_helix_does_not_pulse() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();
    let mut logic = GameLogic::new();
    insert_speaker_and_infantry(&mut logic);
    let mut emp = ThingTemplate::new("Tank_ChinaTankEmperor");
    emp.add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Attackable)
        .set_health(1100.0);
    logic.definitions.templates.insert("Tank_ChinaTankEmperor".into(), emp);
    let mut helix = ThingTemplate::new("ChinaVehicleHelix");
    helix.add_kind_of(KindOf::Vehicle).set_health(300.0);
    logic.definitions.templates.insert("ChinaVehicleHelix".into(), helix);

    let helix_id = logic
        .create_object("ChinaVehicleHelix", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("helix");
    let emp_id = logic
        .create_object(
            "Tank_ChinaTankEmperor",
            Team::China,
            Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("emperor");
    logic.host_object_mut(emp_id).unwrap().transit.contained_by = Some(helix_id);
    let unit_id = logic
        .create_object("TestInfantry", Team::China, Vec3::new(15.0, 0.0, 0.0))
        .expect("unit");
    {
        let unit = logic.host_object_mut(unit_id).unwrap();
        let _ = unit.take_damage(30.0, 0, &mut health_events);
    }
    let before = logic.host_object(unit_id).unwrap().active_body_ledger.health.current;
    logic.timing.frame = 60;
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    let unit = logic.host_object(unit_id).unwrap();
    assert!(!unit.armament.bonuses.enthusiastic);
    assert!((unit.active_body_ledger.health.current - before).abs() < 0.01);
}

/// PropagandaTowerBehavior.cpp:413-437 returns from doScan for a carried
/// vehicle source before FX/membership. Unlike the double-contain branch
/// at lines 190-198 it does not remove influence already acquired.
#[test]
fn emperor_single_containment_suppresses_scan_but_preserves_influence() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();
    let mut logic = GameLogic::new();
    insert_speaker_and_infantry(&mut logic);
    let mut emp = ThingTemplate::new("Tank_ChinaTankEmperor");
    emp.add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Attackable)
        .set_health(1100.0);
    logic.definitions.templates.insert("Tank_ChinaTankEmperor".into(), emp);
    let mut helix = ThingTemplate::new("ChinaVehicleHelix");
    helix.add_kind_of(KindOf::Vehicle).set_health(300.0);
    logic.definitions.templates.insert("ChinaVehicleHelix".into(), helix);

    let helix_id = logic
        .create_object("ChinaVehicleHelix", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("helix");
    let emp_id = logic
        .create_object(
            "Tank_ChinaTankEmperor",
            Team::China,
            Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("emperor");
    let unit_id = logic
        .create_object("TestInfantry", Team::China, Vec3::new(15.0, 0.0, 0.0))
        .expect("unit");
    {
        let unit = logic.host_object_mut(unit_id).unwrap();
        let _ = unit.take_damage(30.0, 0, &mut health_events);
    }

    logic.timing.frame = 60;
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    assert!(
        logic
            .host_object(unit_id)
            .unwrap()
            .armament.bonuses.enthusiastic,
        "uncontained Emperor scan must acquire the beneficiary"
    );
    let hp_before_contain = logic.host_object(unit_id).unwrap().active_body_ledger.health.current;

    logic.host_object_mut(emp_id).unwrap().transit.contained_by = Some(helix_id);
    logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    let unit = logic.host_object(unit_id).unwrap();
    assert!(
        unit.armament.bonuses.enthusiastic,
        "single containment suppresses scanning but must not remove influence"
    );
    assert!(
        unit.active_body_ledger.health.current > hp_before_contain,
        "existing inside-list effectLogic continues while doScan is suppressed"
    );
}

#[test]
fn propaganda_allows_allied_players() {
    let mut logic = GameLogic::new();
    insert_speaker_and_infantry(&mut logic);
    let mut china = Player::new(1, Team::China, "China", true);
    china.alliance_team = 7;
    let mut usa = Player::new(2, Team::USA, "USA", false);
    usa.alliance_team = 7;
    logic.add_player(china);
    logic.add_player(usa);

    let _tower = logic
        .create_object_for_player("ChinaSpeakerTower", 1, Vec3::new(0.0, 0.0, 0.0))
        .expect("tower");
    let unit_id = logic
        .create_object_for_player("TestInfantry", 2, Vec3::new(20.0, 0.0, 0.0))
        .expect("ally");
    logic.timing.frame = 60;
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    assert!(
        logic
            .host_object(unit_id)
            .unwrap()
            .armament.bonuses.enthusiastic,
        "ALLOW_ALLIES must buff a co-op teammate"
    );
}

#[test]
fn propaganda_skips_drone_and_unarmed_dozer_rof() {
    let mut health_events = crate::game_logic::HostHealthEvents::default();
    let mut logic = GameLogic::new();
    insert_speaker_and_infantry(&mut logic);
    let mut drone = ThingTemplate::new("AmericaScoutDrone");
    drone
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Drone)
        .add_kind_of(KindOf::Attackable)
        .set_health(50.0);
    logic.definitions.templates.insert("AmericaScoutDrone".into(), drone);
    let mut dozer = ThingTemplate::new("TestDozer");
    dozer
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Dozer)
        .add_kind_of(KindOf::Worker)
        .add_kind_of(KindOf::Score)
        .set_health(300.0);
    logic.definitions.templates.insert("TestDozer".into(), dozer);

    let _tower = logic
        .create_object("ChinaSpeakerTower", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("tower");
    let drone_id = logic
        .create_object("AmericaScoutDrone", Team::China, Vec3::new(10.0, 0.0, 0.0))
        .expect("drone");
    let dozer_id = logic
        .create_object("TestDozer", Team::China, Vec3::new(15.0, 0.0, 0.0))
        .expect("dozer");
    {
        let d = logic.host_object_mut(dozer_id).unwrap();
        let _ = d.take_damage(80.0, 0, &mut health_events);
    }
    let dozer_before = logic.host_object(dozer_id).unwrap().active_body_ledger.health.current;
    logic.timing.frame = 60;
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    assert!(
        !logic
            .host_object(drone_id)
            .unwrap()
            .armament.bonuses.enthusiastic,
        "drone without SCORE is not in the apply set"
    );
    let dozer = logic.host_object(dozer_id).unwrap();
    assert!(
        !dozer.armament.bonuses.enthusiastic,
        "unarmed dozer heals but gets no ROF flags"
    );
    assert!(dozer.active_body_ledger.health.current > dozer_before);
}

#[test]
fn stealthed_propaganda_pulse_fx_hidden_from_enemies() {
    use crate::game_logic::host_propaganda::should_play_propaganda_pulse_fx;
    assert!(!should_play_propaganda_pulse_fx(
        false, true, false, false, false, false
    ));
    assert!(!should_play_propaganda_pulse_fx(
        false, false, false, true, true, false
    ));
    assert!(should_play_propaganda_pulse_fx(
        true, true, false, true, true, false
    ));
}

/// C++ PropagandaTowerBehavior.cpp:450-456 doFXObj on the tower object.

/// C++ PropagandaTowerBehavior.cpp:275 getControllingPlayer()->hasUpgradeComplete.
/// Same-faction teammate upgrade must not key SUBLIMINAL for another owner.
#[test]
fn propaganda_subliminal_uses_controlling_player_not_first_same_team() {
    let mut logic = GameLogic::new();
    insert_speaker_and_infantry(&mut logic);

    let mut teammate = Player::new(3, Team::China, "ChinaA", true);
    teammate.add_completed_upgrade(
        crate::game_logic::host_propaganda::UPGRADE_CHINA_SUBLIMINAL_MESSAGING,
    );
    logic.add_player(teammate);
    logic.add_player(Player::new(7, Team::China, "ChinaB", false));

    let tower_id = logic
        .create_object_for_player("ChinaSpeakerTower", 7, Vec3::new(0.0, 0.0, 0.0))
        .expect("tower");
    let unit_id = logic
        .create_object_for_player("TestInfantry", 7, Vec3::new(20.0, 0.0, 0.0))
        .expect("unit");
    assert_eq!(
        logic.objects.get(&tower_id).and_then(|o| o.owner_player_id),
        Some(7)
    );

    logic.timing.frame = 60;
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    {
        let unit = logic.host_object(unit_id).expect("unit");
        assert!(
            unit.armament.bonuses.enthusiastic,
            "owner without upgrade still grants base ENTHUSIASTIC"
        );
        assert!(
            !unit.armament.bonuses.subliminal,
            "teammate SubliminalMessaging must not upgrade another player's tower"
        );
    }

    // Controlling player completes the upgrade → SUBLIMINAL applies.
    if let Some(owner) = logic.get_player_mut(7) {
        owner.add_completed_upgrade(
            crate::game_logic::host_propaganda::UPGRADE_CHINA_SUBLIMINAL_MESSAGING,
        );
    }
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    {
        let unit = logic.host_object(unit_id).expect("unit");
        assert!(
            unit.armament.bonuses.subliminal,
            "controlling player's hasUpgradeComplete must grant SUBLIMINAL"
        );
    }
}

/// C++ ThingTemplate.cpp:384-409 — VEHICLE/INFANTRY inherit default
/// StealthUpdate; ImmuneToGPS (AIRCRAFT) does not. GrantStealthBehavior.cpp:170
/// receiveGrant() then flashAsSelected.
#[test]
fn gps_grants_default_stealth_to_vehicle_infantry() {
    let mut logic = GameLogic::new();
    logic
        .roster.players
        .insert(2, Player::new(2, Team::GLA, "GLA", true));

    let mut paladin = ThingTemplate::new("AmericaTankPaladin");
    paladin.add_kind_of(KindOf::Vehicle).set_health(400.0);
    paladin.stealth.stealth_update = Some(gps_module());
    logic.definitions.templates.insert("AmericaTankPaladin".into(), paladin);
    let mut ranger = ThingTemplate::new("AmericaInfantryRanger");
    ranger.add_kind_of(KindOf::Infantry).set_health(100.0);
    ranger.stealth.stealth_update = Some(gps_module());
    logic
        .definitions.templates
        .insert("AmericaInfantryRanger".into(), ranger);
    let mut pathfinder = ThingTemplate::new("AmericaInfantryPathfinder");
    pathfinder.add_kind_of(KindOf::Infantry).set_health(100.0);
    pathfinder.stealth.stealth_update = Some(gps_module());
    logic
        .definitions.templates
        .insert("AmericaInfantryPathfinder".into(), pathfinder);
    let mut raptor = ThingTemplate::new("AmericaJetRaptor");
    raptor
        .add_kind_of(KindOf::Aircraft)
        .add_kind_of(KindOf::Vehicle)
        .set_health(160.0);
    logic.definitions.templates.insert("AmericaJetRaptor".into(), raptor);

    let pal = logic
        .create_object("AmericaTankPaladin", Team::GLA, Vec3::new(5.0, 0.0, 0.0))
        .expect("paladin");
    let rng = logic
        .create_object("AmericaInfantryRanger", Team::GLA, Vec3::new(8.0, 0.0, 0.0))
        .expect("ranger");
    let pf = logic
        .create_object(
            "AmericaInfantryPathfinder",
            Team::GLA,
            Vec3::new(10.0, 0.0, 0.0),
        )
        .expect("pathfinder");
    let jet = logic
        .create_object("AmericaJetRaptor", Team::GLA, Vec3::new(6.0, 0.0, 0.0))
        .expect("raptor");
    if let Some(o) = logic.host_object_mut(pf) {
        o.sensors.concealment.innate_stealth = true;
    }

    assert!(
        logic.host_object(pal).unwrap().has_gps_stealth_module(),
        "plain Paladin inherits default StealthUpdate"
    );
    assert!(
        !logic.host_object(pal).unwrap().sensors.concealment.innate_stealth,
        "default module is not InnateStealth"
    );
    assert!(
        !logic.host_object(jet).unwrap().has_gps_stealth_module(),
        "AIRCRAFT is ImmuneToGPS even when also VEHICLE"
    );

    assert!(logic.activate_gps_scrambler(2, Vec3::ZERO, Some(pal)));
    assert!(
        logic.host_object(pal).unwrap().is_effectively_stealthed(),
        "Paladin default StealthUpdate receives receiveGrant"
    );
    assert!(
        logic.host_object(rng).unwrap().is_effectively_stealthed(),
        "Ranger default StealthUpdate receives receiveGrant"
    );
    assert!(
        logic.host_object(pf).unwrap().is_effectively_stealthed(),
        "Pathfinder innate stealth module receives receiveGrant"
    );
    assert!(
        !logic.host_object(jet).unwrap().is_effectively_stealthed(),
        "Raptor ImmuneToGPS stays visible"
    );
    assert_eq!(
        logic.host_object(pf).unwrap().display.appearance.selection_flash.remaining,
        crate::game_logic::host_saboteur::SABOTEUR_FLASH_DECAY_FRAMES,
        "granted Pathfinder must flashAsSelected"
    );
    assert_eq!(
        logic.host_object(pal).unwrap().display.appearance.selection_flash.remaining,
        crate::game_logic::host_saboteur::SABOTEUR_FLASH_DECAY_FRAMES,
        "granted Paladin must flashAsSelected"
    );
    assert_eq!(
        logic.host_object(jet).unwrap().display.appearance.selection_flash.remaining,
        0,
        "ungranted Raptor must not flash"
    );
    assert!(
        logic.host_object(pal).unwrap().sensors.concealment.innate_stealth,
        "receiveGrant sets CAN_STEALTH / innate_stealth"
    );
    assert!(logic.host_object(rng).unwrap().sensors.concealment.innate_stealth);
}

/// C++ ThingTemplate.cpp:391 KINDOF_MOB_NEXUS is ImmuneToGPS — no default
/// StealthUpdate, so GrantStealthBehavior.cpp:170-173 skips receiveGrant.
#[test]
fn gps_does_not_cloak_angry_mob_nexus() {
    let mut logic = GameLogic::new();
    logic
        .roster.players
        .insert(2, Player::new(2, Team::GLA, "GLA", true));

    let mut nexus = ThingTemplate::new("GLAInfantryAngryMobNexus");
    nexus
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(99999.0);
    logic
        .definitions.templates
        .insert("GLAInfantryAngryMobNexus".into(), nexus);
    let mut rebel = ThingTemplate::new("GLAInfantryRebel");
    rebel.add_kind_of(KindOf::Infantry).set_health(120.0);
    rebel.stealth.stealth_update = Some(gps_module());
    logic.definitions.templates.insert("GLAInfantryRebel".into(), rebel);

    let nid = logic
        .create_object(
            "GLAInfantryAngryMobNexus",
            Team::GLA,
            Vec3::new(5.0, 0.0, 0.0),
        )
        .expect("nexus");
    let rid = logic
        .create_object("GLAInfantryRebel", Team::GLA, Vec3::new(8.0, 0.0, 0.0))
        .expect("rebel");

    assert!(
        logic.host_object(nid).unwrap().is_kind_of(KindOf::MobNexus),
        "nexus spawn must stamp KINDOF_MOB_NEXUS"
    );
    assert!(
        !logic.host_object(nid).unwrap().has_gps_stealth_module(),
        "MOB_NEXUS ImmuneToGPS strips default StealthUpdate"
    );
    assert!(
        logic.host_object(rid).unwrap().has_gps_stealth_module(),
        "plain Rebel still inherits default StealthUpdate"
    );

    assert!(logic.activate_gps_scrambler(2, Vec3::ZERO, Some(nid)));
    assert!(
        !logic.host_object(nid).unwrap().is_effectively_stealthed(),
        "Angry Mob nexus must stay visible under GPS Scrambler"
    );
    assert!(
        logic.host_object(rid).unwrap().is_effectively_stealthed(),
        "nearby Rebel still receives GPS grant"
    );
    assert_eq!(
        logic.host_object(nid).unwrap().display.appearance.selection_flash.remaining,
        0,
        "ungranted nexus must not flashAsSelected"
    );
}

/// C++ StealthUpdate.cpp:184-185 receiveGrant skips only canDisguise()
/// (Bomb Truck). Hijacker InnateStealth must receive GPS grant immediately.
#[test]
fn gps_recloaks_destalthed_hijacker() {
    let mut logic = GameLogic::new();
    logic
        .roster.players
        .insert(2, Player::new(2, Team::GLA, "GLA", true));

    let mut hijacker = ThingTemplate::new("GLAInfantryHijacker");
    hijacker.add_kind_of(KindOf::Infantry).set_health(120.0);
    hijacker.stealth.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        stealth_delay_frames: 75,
        ..Default::default()
    });
    logic
        .definitions.templates
        .insert("GLAInfantryHijacker".into(), hijacker);

    let hid = logic
        .create_object("GLAInfantryHijacker", Team::GLA, Vec3::new(5.0, 0.0, 0.0))
        .expect("hijacker");
    {
        let h = logic.host_object_mut(hid).expect("hijacker mut");
        assert!(h.sensors.concealment.innate_stealth, "authored InnateStealth sets CAN_STEALTH");
        h.set_status_stealthed(false);
        h.sensors.stealth_update.allowed_frame = 75;
    }

    assert!(
        logic.host_object(hid).unwrap().has_gps_stealth_module(),
        "Hijacker authored StealthUpdate qualifies for receiveGrant"
    );

    assert!(logic.activate_gps_scrambler(2, Vec3::ZERO, Some(hid)));
    assert!(
        logic.host_object(hid).unwrap().is_effectively_stealthed(),
        "GPS must recloak a destalthed Hijacker"
    );
    assert_eq!(
        logic.host_object(hid).unwrap().display.appearance.selection_flash.remaining,
        crate::game_logic::host_saboteur::SABOTEUR_FLASH_DECAY_FRAMES,
        "granted Hijacker must flashAsSelected"
    );
}

/// C++ GrantStealthBehavior ALLOW_ALLIES — mixed-faction coop teammate.
#[test]
fn gps_grants_allied_other_faction_not_same_faction_enemy() {
    let mut logic = GameLogic::new();
    let mut gla = Player::new(2, Team::GLA, "GLA", true);
    gla.alliance_team = 7;
    logic.roster.players.insert(2, gla);
    let mut usa = Player::new(0, Team::USA, "USA", false);
    usa.alliance_team = 7;
    logic.roster.players.insert(0, usa);
    let mut china = Player::new(1, Team::China, "China", false);
    china.alliance_team = 9;
    logic.roster.players.insert(1, china);

    let mut scorp = ThingTemplate::new("GLATankScorpion");
    scorp.add_kind_of(KindOf::Vehicle).set_health(400.0);
    scorp.stealth.stealth_update = Some(gps_module());
    logic.definitions.templates.insert("GLATankScorpion".into(), scorp);
    let mut crusader = ThingTemplate::new("AmericaTankCrusader");
    crusader.add_kind_of(KindOf::Vehicle).set_health(400.0);
    crusader.stealth.stealth_update = Some(gps_module());
    logic
        .definitions.templates
        .insert("AmericaTankCrusader".into(), crusader);
    let mut battlemaster = ThingTemplate::new("ChinaTankBattleMaster");
    battlemaster.add_kind_of(KindOf::Vehicle).set_health(400.0);
    battlemaster.stealth.stealth_update = Some(gps_module());
    logic
        .definitions.templates
        .insert("ChinaTankBattleMaster".into(), battlemaster);

    let caster = logic
        .create_object("GLATankScorpion", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("caster");
    let ally = logic
        .create_object("AmericaTankCrusader", Team::USA, Vec3::new(8.0, 0.0, 0.0))
        .expect("ally");
    let enemy = logic
        .create_object(
            "ChinaTankBattleMaster",
            Team::China,
            Vec3::new(10.0, 0.0, 0.0),
        )
        .expect("enemy");
    for id in [caster, ally, enemy] {
        if let Some(o) = logic.host_object_mut(id) {
            o.sensors.concealment.innate_stealth = true;
        }
    }
    if let Some(o) = logic.host_object_mut(caster) {
        o.owner_player_id = Some(2);
    }
    if let Some(o) = logic.host_object_mut(ally) {
        o.owner_player_id = Some(0);
    }
    if let Some(o) = logic.host_object_mut(enemy) {
        o.owner_player_id = Some(1);
    }

    assert!(logic.activate_gps_scrambler(2, Vec3::ZERO, Some(caster)));
    assert!(
        logic.host_object(ally).unwrap().is_effectively_stealthed(),
        "allied USA tank must receive GPS grant"
    );
    assert!(
        !logic.host_object(enemy).unwrap().is_effectively_stealthed(),
        "enemy China tank must not receive GPS grant"
    );
    assert_eq!(
        logic.host_object(ally).unwrap().display.appearance.selection_flash.remaining,
        crate::game_logic::host_saboteur::SABOTEUR_FLASH_DECAY_FRAMES,
        "C++ grantStealthToObject flashes granted units"
    );
    assert_eq!(
        logic.host_object(enemy).unwrap().display.appearance.selection_flash.remaining,
        0,
        "ungranted enemy must not flashAsSelected"
    );
}

/// C++ MicrowaveTankBuildingDisabler: 1000 HP building needs many 50 pulses.
#[test]
fn microwave_building_subdual_accumulates_not_instant() {
    use crate::game_logic::host_microwave::HOST_MICROWAVE_DELAY_FRAMES;

    let mut logic = GameLogic::new();
    let mut mw_tpl = ThingTemplate::new("AmericaTankMicrowave");
    mw_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(300.0);
    logic
        .definitions.templates
        .insert("AmericaTankMicrowave".to_string(), mw_tpl);
    let mut b_tpl = ThingTemplate::new("ChinaWarFactory");
    b_tpl
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(1000.0);
    logic.definitions.templates.insert("ChinaWarFactory".to_string(), b_tpl);

    let mw = logic
        .create_object("AmericaTankMicrowave", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let bldg = logic
        .create_object("ChinaWarFactory", Team::China, Vec3::new(50.0, 0.0, 0.0))
        .unwrap();
    {
        let o = logic.host_object_mut(mw).unwrap();
        o.status.attacking = true;
        o.targeting.target = Some(bldg);
    }
    {
        let b = logic.host_object_mut(bldg).unwrap();
        b.identity.object_type = ObjectType::Building;
    }
    logic.timing.frame = 0;
    logic.update_microwave_disable().unwrap();
    let after_one = logic.host_object(bldg).unwrap();
    assert!(
        !after_one.is_subdued_disabled(),
        "one 50 pulse must not disable a 1000 HP factory"
    );
    assert!(after_one.active_body_ledger.subdual_damage > 0.0);
    assert!((after_one.active_body_ledger.health.current - 1000.0).abs() < 1e-3);

    for i in 1..24 {
        logic.timing.frame = i * HOST_MICROWAVE_DELAY_FRAMES;
        logic.update_microwave_disable().unwrap();
    }
    assert!(
        logic.host_object(bldg).unwrap().is_subdued_disabled(),
        "factory disables after subdual >= maxHealth"
    );
}

/// C++ Damage.h:63 MICROWAVE through TankArmor 0% — tanks do not cook.
#[test]
fn microwave_emitter_does_not_cook_tanks() {
    use crate::game_logic::host_microwave::{
        HOST_MICROWAVE_EMITTER_DAMAGE, HOST_MICROWAVE_EMITTER_DELAY_FRAMES,
    };

    let mut logic = GameLogic::new();
    // C++ relationships come from controlling players; the emitter and its
    // victims must bind owners for the ENEMIES relationship gate.
    logic.roster.players.insert(
        0,
        crate::game_logic::Player::new(0, crate::game_logic::Team::USA, "USA", true),
    );
    logic.roster.players.insert(
        1,
        crate::game_logic::Player::new(1, crate::game_logic::Team::China, "China", false),
    );
    // C++ game setup stamps player-vs-player relations at game start
    // (Player::setPlayerRelationship for each enemy pair); the residual
    // default without an override is NEUTRAL (Player.cpp:542-572
    // getRelationship).  Without the stamp the emitter gate reads the
    // victim as a neutral.
    logic
        .roster.players
        .get_mut(&0)
        .unwrap()
        .set_map_relationship(1, Relationship::Enemies);
    logic
        .roster.players
        .get_mut(&1)
        .unwrap()
        .set_map_relationship(0, Relationship::Enemies);
    let mut mw_tpl = ThingTemplate::new("AmericaTankMicrowave");
    mw_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(300.0);
    logic
        .definitions.templates
        .insert("AmericaTankMicrowave".to_string(), mw_tpl);
    let mut tank_tpl = ThingTemplate::new("AmericaTankCrusader");
    tank_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(400.0);
    logic
        .definitions.templates
        .insert("AmericaTankCrusader".to_string(), tank_tpl);
    let mut inf_tpl = ThingTemplate::new("ChinaInfantryRedguard");
    inf_tpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic
        .definitions.templates
        .insert("ChinaInfantryRedguard".to_string(), inf_tpl);

    let _mw = logic
        .create_object_for_player("AmericaTankMicrowave", 0, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let tank = logic
        .create_object_for_player("AmericaTankCrusader", 1, Vec3::new(40.0, 0.0, 0.0))
        .unwrap();
    let inf = logic
        .create_object_for_player("ChinaInfantryRedguard", 1, Vec3::new(30.0, 0.0, 0.0))
        .unwrap();
    logic.timing.frame = HOST_MICROWAVE_EMITTER_DELAY_FRAMES;
    let tank_hp = logic.host_object(tank).unwrap().active_body_ledger.health.current;
    let inf_hp = logic.host_object(inf).unwrap().active_body_ledger.health.current;
    logic.update_microwave_emitter_field().unwrap();
    assert!(
        (logic.host_object(tank).unwrap().active_body_ledger.health.current - tank_hp).abs() < 1e-3,
        "TankArmor MICROWAVE 0% — crusader must not take Unresistable cook"
    );
    let inf_after = logic.host_object(inf).unwrap().active_body_ledger.health.current;
    assert!(
        (inf_hp - inf_after - HOST_MICROWAVE_EMITTER_DAMAGE).abs() < 0.1,
        "HumanArmor MICROWAVE 100% — infantry take 8"
    );
}

/// C++ MicrowaveTankEmitterWeapon RadiusDamageAffects ENEMIES NOT_AIRBORNE.
#[test]
fn microwave_emitter_does_not_cook_neutrals() {
    use crate::game_logic::host_microwave::{
        HOST_MICROWAVE_EMITTER_DAMAGE, HOST_MICROWAVE_EMITTER_DELAY_FRAMES,
    };

    let mut logic = GameLogic::new();
    // C++ relationships come from controlling players; the emitter and the
    // enemy bind owners for the ENEMIES gate, the civilian stays neutral.
    logic.roster.players.insert(
        0,
        crate::game_logic::Player::new(0, crate::game_logic::Team::USA, "USA", true),
    );
    logic.roster.players.insert(
        1,
        crate::game_logic::Player::new(1, crate::game_logic::Team::China, "China", false),
    );
    // C++ game setup stamps player-vs-player relations at game start
    // (Player::setPlayerRelationship per enemy pair); the residual
    // default without an override is NEUTRAL (Player.cpp:542-572).
    logic
        .roster.players
        .get_mut(&0)
        .unwrap()
        .set_map_relationship(1, Relationship::Enemies);
    logic
        .roster.players
        .get_mut(&1)
        .unwrap()
        .set_map_relationship(0, Relationship::Enemies);
    let mut mw_tpl = ThingTemplate::new("AmericaTankMicrowave");
    mw_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(300.0);
    logic
        .definitions.templates
        .insert("AmericaTankMicrowave".to_string(), mw_tpl);
    let mut civ_tpl = ThingTemplate::new("CivilianInfantry");
    civ_tpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(50.0);
    logic
        .definitions.templates
        .insert("CivilianInfantry".to_string(), civ_tpl);
    let mut enemy_tpl = ThingTemplate::new("ChinaInfantryRedguard");
    enemy_tpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic
        .definitions.templates
        .insert("ChinaInfantryRedguard".to_string(), enemy_tpl);

    let _mw = logic
        .create_object_for_player("AmericaTankMicrowave", 0, Vec3::new(0.0, 0.0, 0.0))
        .unwrap();
    let civ = logic
        .create_object(
            "CivilianInfantry",
            crate::game_logic::Team::Neutral,
            Vec3::new(20.0, 0.0, 0.0),
        )
        .unwrap();
    let enemy = logic
        .create_object_for_player("ChinaInfantryRedguard", 1, Vec3::new(25.0, 0.0, 0.0))
        .unwrap();
    logic.timing.frame = HOST_MICROWAVE_EMITTER_DELAY_FRAMES;
    let civ_hp = logic.host_object(civ).unwrap().active_body_ledger.health.current;
    let enemy_hp = logic.host_object(enemy).unwrap().active_body_ledger.health.current;
    logic.update_microwave_emitter_field().unwrap();
    assert!(
        (logic.host_object(civ).unwrap().active_body_ledger.health.current - civ_hp).abs() < 1e-3,
        "emitter RadiusDamageAffects ENEMIES only — neutrals must not cook"
    );
    let enemy_after = logic.host_object(enemy).unwrap().active_body_ledger.health.current;
    assert!(
        (enemy_hp - enemy_after - HOST_MICROWAVE_EMITTER_DAMAGE).abs() < 0.1,
        "enemy infantry still take MICROWAVE 8"
    );
}

fn admit_propaganda_fixture(logic: &mut GameLogic, object_ini: &str) {
    logic
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "propaganda-parity.ini".into(),
                object_ini.into(),
            )])
            .unwrap(),
        )
        .unwrap();
}

fn propaganda_target_weapon() -> crate::game_logic::Weapon {
    crate::game_logic::Weapon {
        damage: 10.0,
        range: 100.0,
        ..Default::default()
    }
}

#[test]
fn propaganda_constructor_scan_waits_for_delay_from_frame_zero() {
    // PropagandaTowerBehavior.cpp:104 zeroes m_lastScanFrame and
    // update():194 scans only when now - m_lastScanFrame >= scanDelay.
    // Therefore a tower present from frame zero has no frame-one pulse.
    let mut logic = GameLogic::new();
    admit_propaganda_fixture(
        &mut logic,
        "Object ChinaSpeakerTower\nKindOf = STRUCTURE SELECTABLE\n\
         Body = ActiveBody BodyTag\nMaxHealth = 300\nInitialHealth = 300\nEnd\n\
         Behavior = PropagandaTowerBehavior Tower\nRadius = 150\n\
         DelayBetweenUpdates = 2000\nHealPercentEachSecond = 2%\n\
         UpgradedHealPercentEachSecond = 4%\nEnd\nEnd\n\
         Object TestInfantry\nKindOf = INFANTRY SCORE CAN_ATTACK\n\
         Body = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\n",
    );
    logic
        .create_object("ChinaSpeakerTower", Team::China, Vec3::ZERO)
        .unwrap();
    let target = logic
        .create_object("TestInfantry", Team::China, Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    crate::fixture_content::arm_with_stats(
        logic.host_object_mut(target).unwrap(),
        propaganda_target_weapon(),
    );
    logic.host_object_mut(target).unwrap().active_body_ledger.health.current = 50.0;
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();

    logic.timing.frame = 59;
    logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    assert!(!logic.host_object(target).unwrap().armament.bonuses.enthusiastic);
    assert_eq!(logic.host_object(target).unwrap().active_body_ledger.health.current, 50.0);

    logic.timing.frame = 60;
    logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    assert!(logic.host_object(target).unwrap().armament.bonuses.enthusiastic);
    assert!(logic.host_object(target).unwrap().active_body_ledger.health.current > 50.0);
}

#[test]
fn propaganda_authored_module_data_controls_radius_delay_and_heal() {
    // buildFieldParse lines 79-86 are per-module data, not speaker-tower
    // constants: this fixture intentionally differs from retail 150/60/2%.
    let mut logic = GameLogic::new();
    admit_propaganda_fixture(
        &mut logic,
        "Object CustomSpeaker\nKindOf = STRUCTURE SELECTABLE\n\
         Body = ActiveBody BodyTag\nMaxHealth = 300\nInitialHealth = 300\nEnd\n\
         Behavior = PropagandaTowerBehavior Tower\nRadius = 80\n\
         DelayBetweenUpdates = 900\nHealPercentEachSecond = 3%\n\
         UpgradedHealPercentEachSecond = 6%\nEnd\nEnd\n\
         Object TestInfantry\nKindOf = INFANTRY SCORE CAN_ATTACK\n\
         Body = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\n",
    );
    logic
        .create_object("CustomSpeaker", Team::China, Vec3::ZERO)
        .unwrap();
    let target = logic
        .create_object("TestInfantry", Team::China, Vec3::new(100.0, 0.0, 0.0))
        .unwrap();
    crate::fixture_content::arm_with_stats(
        logic.host_object_mut(target).unwrap(),
        propaganda_target_weapon(),
    );
    logic.host_object_mut(target).unwrap().active_body_ledger.health.current = 50.0;
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();

    // 900ms -> 27 logic frames. At frame 26 there has been no first scan;
    // at frame 27 the target at x=100 is outside authored radius 80 even
    // though it would be inside the legacy speaker residual radius 150.
    logic.timing.frame = 26;
    logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    assert!(!logic.host_object(target).unwrap().armament.bonuses.enthusiastic);
    logic.timing.frame = 27;
    logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    assert!(!logic.host_object(target).unwrap().armament.bonuses.enthusiastic);

    {
        let (unit, partition_unit) = logic.host_object_and_partition_mut(target).unwrap();
        unit.set_position_with_partition_owner(
            Vec3::new(70.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            partition_unit,
        );
    }
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    logic.timing.frame = 53;
    logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    assert!(
        !logic.host_object(target).unwrap().armament.bonuses.enthusiastic,
        "entry still waits for the next 27-frame scan"
    );
    logic.timing.frame = 54;
    logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    let after = logic.host_object(target).unwrap().active_body_ledger.health.current;
    assert!(logic.host_object(target).unwrap().armament.bonuses.enthusiastic);
    assert!(
        (after - 50.1).abs() < 0.002,
        "one frame at 3%/sec of 100 HP must heal 0.1, got {after}"
    );
}

#[test]
fn propaganda_scan_does_not_reject_under_construction_beneficiary() {
    // The C++ scan filter has alliance/alive/map/structure/self tests only
    // (PropagandaTowerBehavior.cpp:480-502); UNDER_CONSTRUCTION is absent.
    let mut logic = GameLogic::new();
    admit_propaganda_fixture(
        &mut logic,
        "Object ChinaSpeakerTower\nKindOf = STRUCTURE SELECTABLE\n\
         Body = ActiveBody BodyTag\nMaxHealth = 300\nInitialHealth = 300\nEnd\n\
         Behavior = PropagandaTowerBehavior Tower\nRadius = 150\n\
         DelayBetweenUpdates = 2000\nHealPercentEachSecond = 2%\nEnd\nEnd\n\
         Object TestInfantry\nKindOf = INFANTRY SCORE CAN_ATTACK\n\
         Body = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\n",
    );
    logic
        .create_object("ChinaSpeakerTower", Team::China, Vec3::ZERO)
        .unwrap();
    let target = logic
        .create_object("TestInfantry", Team::China, Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    crate::fixture_content::arm_with_stats(
        logic.host_object_mut(target).unwrap(),
        propaganda_target_weapon(),
    );
    {
        let unit = logic.host_object_mut(target).unwrap();
        unit.active_body_ledger.health.current = 50.0;
        unit.status.under_construction = true;
    }
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    logic.timing.frame = 60;
    logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    assert!(logic.host_object(target).unwrap().armament.bonuses.enthusiastic);
    assert!(logic.host_object(target).unwrap().active_body_ledger.health.current > 50.0);
}

#[test]
fn propaganda_scan_requires_same_off_map_status() {
    // PartitionFilterSameMapStatus is part of doScan's filter chain
    // (PropagandaTowerBehavior.cpp:460-468).
    let mut logic = GameLogic::new();
    admit_propaganda_fixture(
        &mut logic,
        "Object ChinaSpeakerTower
KindOf = STRUCTURE SELECTABLE
         Body = ActiveBody BodyTag
MaxHealth = 300
InitialHealth = 300
End
         Behavior = PropagandaTowerBehavior Tower
Radius = 150
         DelayBetweenUpdates = 2000
HealPercentEachSecond = 2%
End
End
         Object TestInfantry
KindOf = INFANTRY SCORE CAN_ATTACK
         Body = ActiveBody BodyTag
MaxHealth = 100
InitialHealth = 100
End
End
",
    );
    logic
        .create_object("ChinaSpeakerTower", Team::China, Vec3::ZERO)
        .unwrap();
    let target = logic
        .create_object("TestInfantry", Team::China, Vec3::new(20.0, 0.0, 0.0))
        .unwrap();
    crate::fixture_content::arm_with_stats(
        logic.host_object_mut(target).unwrap(),
        propaganda_target_weapon(),
    );
    {
        let unit = logic.host_object_mut(target).unwrap();
        unit.active_body_ledger.health.current = 50.0;
        unit.status.off_map = true;
    }
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    logic.timing.frame = 60;
    logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    assert!(!logic.host_object(target).unwrap().armament.bonuses.enthusiastic);
    assert_eq!(logic.host_object(target).unwrap().active_body_ledger.health.current, 50.0);
}

#[test]
fn propaganda_authored_affects_self_buffs_and_heals_source() {
    // Emperor's retail innate module authors AffectsSelf = Yes. C++ does
    // not derive that bit from OverlordContain or vehicle shape.
    let mut logic = GameLogic::new();
    admit_propaganda_fixture(
        &mut logic,
        "Object SelfSpeaker\nKindOf = VEHICLE SCORE CAN_ATTACK SELECTABLE\n\
         Body = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\n\
         Behavior = PropagandaTowerBehavior Tower\nRadius = 20\n\
         DelayBetweenUpdates = 1000\nHealPercentEachSecond = 1%\n\
         AffectsSelf = Yes\nEnd\nEnd\n",
    );
    let source = logic
        .create_object("SelfSpeaker", Team::China, Vec3::ZERO)
        .unwrap();
    crate::fixture_content::arm_with_stats(
        logic.host_object_mut(source).unwrap(),
        propaganda_target_weapon(),
    );
    logic.host_object_mut(source).unwrap().active_body_ledger.health.current = 50.0;
    logic
        .update_owned_partition_with_effects(&mut Default::default())
        .unwrap();
    logic.timing.frame = 30;
    logic.update_propaganda_tower_pulse(1.0 / 30.0).unwrap();
    assert!(logic.host_object(source).unwrap().armament.bonuses.enthusiastic);
    assert!(
        logic.host_object(source).unwrap().active_body_ledger.health.current > 50.0,
        "AffectsSelf source must receive its own heal"
    );
}
