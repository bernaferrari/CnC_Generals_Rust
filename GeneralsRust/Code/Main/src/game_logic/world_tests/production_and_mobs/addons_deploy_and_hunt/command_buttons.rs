use super::*;

#[test]
fn command_button_hunt_hijack_issues_nearest_enemy_vehicle() {
    use crate::game_logic::host_command_button_hunt::HostCommandButtonHuntMode;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    ensure_test_infantry_template(&mut logic);
    ensure_test_tank_template(&mut logic);

    let hijacker = logic
        .create_object("TestInfantry", Team::GLA, Vec3::new(0.0, 0.0, 0.0))
        .expect("hijacker");
    {
        let ai_entry_frame = logic.timing.frame;
        let h = logic.host_object_mut(hijacker).unwrap();
        h.identity.template_name = "GLAInfantryHijacker".into();
        crate::fixture_content::attach_fixture_behavior_module(
            h.template_mut(),
            "ConvertToHijackedVehicleCrateCollide",
        );
        h.set_ai_state(
            AIState::Idle,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    let near = logic
        .create_object("TestTank", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .expect("near");
    let far = logic
        .create_object("TestTank", Team::USA, Vec3::new(400.0, 0.0, 0.0))
        .expect("far");
    let _ = far;

    assert!(
        logic
            .start_command_button_hunt(hijacker, HostCommandButtonHuntMode::HijackVehicle)
            .unwrap()
    );
    logic.timing.frame = 0;
    logic.tick_command_button_hunt_updates();

    assert_eq!(logic.behavior.behavior_modules.command_button_hunt_reg.hunts_started, 1);
    assert_eq!(logic.behavior.behavior_modules.command_button_hunt_reg.targets_issued, 1);
    assert!(
        logic.special_ops.tactical_powers.pending_special_abilities.get(&hijacker).is_some(),
        "should queue Hijack on nearest tank"
    );
    match logic.special_ops.tactical_powers.pending_special_abilities.get(&hijacker) {
        Some(PendingSpecialAbility::Hijack { target_id }) => {
            assert_eq!(*target_id, near);
        }
        other => panic!("expected Hijack, got {other:?}"),
    }
}

#[test]
fn command_button_hunt_named_arms_capture_and_flashbang() {
    use crate::game_logic::host_command_button_hunt::HostCommandButtonHuntMode;
    use crate::game_logic::{KindOf, Team, ThingTemplate, Weapon, WeaponLockType};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    ensure_test_infantry_template(&mut logic);
    let ranger = logic
        .create_object("TestInfantry", Team::USA, Vec3::ZERO)
        .expect("ranger");
    {
        let ai_entry_frame = logic.timing.frame;
        let r = logic.host_object_mut(ranger).unwrap();
        r.identity.template_name = "AmericaInfantryRanger".into();
        r.armament.secondary_weapon = Some(Box::new(Weapon {
            range: 100.0,
            damage: 5.0,
            ..Weapon::default()
        }));
        r.set_ai_state(
            AIState::Idle,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    assert!(
        logic
            .start_command_button_hunt_named(ranger, Some("Command_AmericaRangerFlashBangGrenade"))
            .unwrap()
    );
    {
        let r = logic.host_object(ranger).unwrap();
        assert_eq!(
            r.orders.command_button_hunt.as_ref().map(|h| h.mode),
            Some(HostCommandButtonHuntMode::FireWeapon)
        );
        assert_eq!(
            r.orders.command_button_hunt.as_ref().map(|h| h.weapon_slot),
            Some(1)
        );
    }
    logic.timing.frame = 0;
    logic.tick_command_button_hunt_updates();
    let r = logic.host_object(ranger).unwrap();
    assert_eq!(r.ai_state(), AIState::Patrolling);
    assert_eq!(r.armament.firing.weapon_lock_type, WeaponLockType::LockedTemporarily);
    assert_eq!(r.armament.firing.weapon_lock_slot, 1);

    let lotus = logic
        .create_object("TestInfantry", Team::USA, Vec3::new(5.0, 0.0, 0.0))
        .expect("lotus");
    {
        let ai_entry_frame = logic.timing.frame;
        let l = logic.host_object_mut(lotus).unwrap();
        l.identity.template_name = "AmericaInfantryColonelBurton".into();
        l.set_ai_state(
            AIState::Idle,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    assert!(
        logic
            .start_command_button_hunt_named(lotus, Some("Command_CaptureBuilding"))
            .unwrap(),
        "capture hunt must arm"
    );
}

#[test]
fn fire_weapon_command_button_hunt_rearms_lock_every_frame() {
    use crate::game_logic::host_command_button_hunt::HostCommandButtonHuntMode;
    use crate::game_logic::{Team, Weapon, WeaponLockType};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    ensure_test_infantry_template(&mut logic);
    let ranger = logic
        .create_object("TestInfantry", Team::USA, Vec3::ZERO)
        .expect("ranger");
    {
        let ai_entry_frame = logic.timing.frame;
        let r = logic.host_object_mut(ranger).unwrap();
        r.identity.template_name = "AmericaInfantryRanger".into();
        r.armament.secondary_weapon = Some(Box::new(Weapon {
            range: 100.0,
            damage: 5.0,
            ..Weapon::default()
        }));
        r.set_ai_state(
            AIState::Idle,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    assert!(
        logic
            .start_command_button_hunt_named(ranger, Some("Command_AmericaRangerFlashBangGrenade"))
            .unwrap()
    );
    logic.timing.frame = 0;
    logic.tick_command_button_hunt_updates();
    {
        let r = logic.host_object(ranger).unwrap();
        assert_eq!(r.ai_state(), AIState::Patrolling);
        assert_eq!(r.armament.firing.weapon_lock_type, WeaponLockType::LockedTemporarily);
        assert_eq!(r.armament.firing.weapon_lock_slot, 1);
    }
    // C++ Object::fireCurrentWeapon releases temp lock when the clip auto-reloads.
    logic
        .host_object_mut(ranger)
        .unwrap()
        .release_weapon_lock(WeaponLockType::LockedTemporarily);
    assert_eq!(
        logic.host_object(ranger).unwrap().armament.firing.weapon_lock_type,
        WeaponLockType::NotLocked
    );
    // Old live scheduled +30 for FireWeapon, so frame 1 would not re-arm.
    logic.timing.frame = 1;
    logic.tick_command_button_hunt_updates();
    let r = logic.host_object(ranger).unwrap();
    assert_eq!(
        r.orders.command_button_hunt.as_ref().map(|h| h.mode),
        Some(HostCommandButtonHuntMode::FireWeapon)
    );
    assert_eq!(
        r.armament.firing.weapon_lock_type,
        WeaponLockType::LockedTemporarily,
        "FireWeapon hunt must re-arm LOCKED_TEMPORARILY the next frame"
    );
    assert_eq!(r.armament.firing.weapon_lock_slot, 1);
}

#[test]
fn command_button_hunt_quits_after_player_move() {
    use crate::game_logic::Team;
    use crate::game_logic::host_command_button_hunt::{
        HUNT_CMD_FROM_PLAYER, HostCommandButtonHuntMode,
    };
    use glam::Vec3;

    let mut logic = GameLogic::new();
    ensure_test_infantry_template(&mut logic);
    ensure_test_tank_template(&mut logic);
    let hijacker = logic
        .create_object("TestInfantry", Team::GLA, Vec3::ZERO)
        .expect("hijacker");
    {
        let ai_entry_frame = logic.timing.frame;
        let h = logic.host_object_mut(hijacker).unwrap();
        h.identity.template_name = "GLAInfantryHijacker".into();
        crate::fixture_content::attach_fixture_behavior_module(
            h.template_mut(),
            "ConvertToHijackedVehicleCrateCollide",
        );
        h.set_ai_state(
            AIState::Idle,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    let _tank = logic
        .create_object("TestTank", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .expect("tank");
    assert!(
        logic
            .start_command_button_hunt(hijacker, HostCommandButtonHuntMode::HijackVehicle)
            .unwrap()
    );
    assert!(logic.unit_command_move_to(hijacker, Vec3::new(10.0, 0.0, 0.0)));
    assert_eq!(
        logic.host_object(hijacker).unwrap().orders.last_command_source,
        HUNT_CMD_FROM_PLAYER
    );
    logic.timing.frame = 0;
    logic.tick_command_button_hunt_updates();
    let h = logic.host_object(hijacker).unwrap();
    assert!(
        h.orders.command_button_hunt.is_none(),
        "player move must permanently end CommandButtonHunt"
    );
    assert!(logic.special_ops.tactical_powers.pending_special_abilities.get(&hijacker).is_none());
}

#[test]
fn command_button_hunt_enter_skips_stealth_ally_and_drone() {
    use crate::game_logic::host_command_button_hunt::HostCommandButtonHuntMode;
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut usa = Player::new(0, Team::USA, "USA", true);
    let mut china = Player::new(1, Team::China, "China", false);
    let mut gla = Player::new(2, Team::GLA, "GLA", false);
    usa.alliance_team = 7;
    china.alliance_team = 7;
    gla.alliance_team = 9;
    logic.add_player(usa);
    logic.add_player(china);
    logic.add_player(gla);
    ensure_test_infantry_template(&mut logic);
    ensure_test_tank_template(&mut logic);
    let mut drone = ThingTemplate::new("TestDrone");
    drone
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Drone)
        .set_health(50.0);
    logic.definitions.templates.insert("TestDrone".into(), drone);

    let hijacker = logic
        .create_object("TestInfantry", Team::GLA, Vec3::ZERO)
        .expect("hijacker");
    {
        let ai_entry_frame = logic.timing.frame;
        let h = logic.host_object_mut(hijacker).unwrap();
        h.identity.template_name = "GLAInfantryHijacker".into();
        crate::fixture_content::attach_fixture_behavior_module(
            h.template_mut(),
            "ConvertToHijackedVehicleCrateCollide",
        );
        h.owner_player_id = Some(2);
        h.set_ai_state(
            AIState::Idle,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    let stealth = logic
        .create_object("TestTank", Team::USA, Vec3::new(20.0, 0.0, 0.0))
        .expect("stealth");
    {
        let t = logic.host_object_mut(stealth).unwrap();
        t.owner_player_id = Some(0);
        t.status.stealthed = true;
        t.status.detected = false;
    }
    let ally = logic
        .create_object("TestTank", Team::China, Vec3::new(25.0, 0.0, 0.0))
        .expect("ally");
    logic.host_object_mut(ally).unwrap().owner_player_id = Some(1);
    // China is allied with USA, not GLA — this is a GLA hijacker vs China tank
    // so China is an enemy. Use a same-alliance tank by making the hunter USA.
    let usa_hunter = logic
        .create_object("TestInfantry", Team::USA, Vec3::new(5.0, 0.0, 0.0))
        .expect("usa hunter");
    {
        let ai_entry_frame = logic.timing.frame;
        let h = logic.host_object_mut(usa_hunter).unwrap();
        h.identity.template_name = "GLAInfantryHijacker".into();
        crate::fixture_content::attach_fixture_behavior_module(
            h.template_mut(),
            "ConvertToHijackedVehicleCrateCollide",
        );
        h.owner_player_id = Some(0);
        h.set_ai_state(
            AIState::Idle,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    let drone_id = logic
        .create_object("TestDrone", Team::GLA, Vec3::new(15.0, 0.0, 0.0))
        .expect("drone");
    logic.host_object_mut(drone_id).unwrap().owner_player_id = Some(2);
    let legal = logic
        .create_object("TestTank", Team::GLA, Vec3::new(80.0, 0.0, 0.0))
        .expect("legal");
    logic.host_object_mut(legal).unwrap().owner_player_id = Some(2);

    assert!(
        logic
            .start_command_button_hunt(usa_hunter, HostCommandButtonHuntMode::HijackVehicle)
            .unwrap()
    );
    logic.timing.frame = 0;
    logic.tick_command_button_hunt_updates();
    match logic.special_ops.tactical_powers.pending_special_abilities.get(&usa_hunter) {
        Some(PendingSpecialAbility::Hijack { target_id }) => {
            assert_eq!(*target_id, legal, "must skip stealth, 2v2 ally, and drone");
        }
        other => panic!("expected Hijack of legal enemy, got {other:?}"),
    }
}

#[test]
fn command_button_hunt_special_skips_ally_mine_and_uses_priority() {
    use crate::game_logic::host_command_button_hunt::HostCommandButtonHuntMode;
    use crate::game_logic::{AttackPriorityInfo, KindOf, Player, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    let mut usa = Player::new(0, Team::USA, "USA", true);
    let mut china = Player::new(1, Team::China, "China", false);
    let mut gla = Player::new(2, Team::GLA, "GLA", false);
    usa.alliance_team = 7;
    china.alliance_team = 7;
    gla.alliance_team = 9;
    logic.add_player(usa);
    logic.add_player(china);
    logic.add_player(gla);
    ensure_test_infantry_template(&mut logic);
    ensure_test_tank_template(&mut logic);
    let mut bldg = ThingTemplate::new("TestBuilding");
    bldg.add_kind_of(KindOf::Structure).set_health(500.0);
    logic.definitions.templates.insert("TestBuilding".into(), bldg);
    let mut mine_t = ThingTemplate::new("TestMine");
    mine_t.add_kind_of(KindOf::Mine).set_health(10.0);
    logic.definitions.templates.insert("TestMine".into(), mine_t);

    // Capture: ally building closer than enemy — must pick enemy.
    let lotus = logic
        .create_object("TestInfantry", Team::USA, Vec3::ZERO)
        .expect("lotus");
    {
        let ai_entry_frame = logic.timing.frame;
        let l = logic.host_object_mut(lotus).unwrap();
        l.identity.template_name = "AmericaInfantryColonelBurton".into();
        l.owner_player_id = Some(0);
        l.set_ai_state(
            AIState::Idle,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    let ally_b = logic
        .create_object("TestBuilding", Team::China, Vec3::new(30.0, 0.0, 0.0))
        .expect("ally bldg");
    logic.host_object_mut(ally_b).unwrap().owner_player_id = Some(1);
    let enemy_b = logic
        .create_object("TestBuilding", Team::GLA, Vec3::new(90.0, 0.0, 0.0))
        .expect("enemy bldg");
    logic.host_object_mut(enemy_b).unwrap().owner_player_id = Some(2);
    assert!(
        logic
            .start_command_button_hunt_named(lotus, Some("Command_CaptureBuilding"))
            .unwrap()
    );
    logic.timing.frame = 0;
    logic.tick_command_button_hunt_updates();
    let lotus_obj = logic.host_object(lotus).unwrap();
    assert_eq!(
        lotus_obj.targeting.target,
        Some(enemy_b),
        "capture must skip 2v2 ally"
    );

    // TNT: owned mine next to nearer tank → skip it, pick farther unmined tank.
    // Stay inside default GameLogic extent (-256..256) so same-map passes.
    let hunter = logic
        .create_object("TestInfantry", Team::USA, Vec3::new(-180.0, 0.0, 0.0))
        .expect("th");
    {
        let ai_entry_frame = logic.timing.frame;
        let h = logic.host_object_mut(hunter).unwrap();
        h.identity.template_name = "ChinaInfantryTankHunter".into();
        h.owner_player_id = Some(0);
        h.set_ai_state(
            AIState::Idle,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    let mined = logic
        .create_object("TestTank", Team::GLA, Vec3::new(-150.0, 0.0, 0.0))
        .expect("mined");
    logic.host_object_mut(mined).unwrap().owner_player_id = Some(2);
    let mine = logic
        .create_object("TestMine", Team::USA, Vec3::new(-150.0, 0.0, 0.0))
        .expect("mine");
    logic.host_object_mut(mine).unwrap().owner_player_id = Some(0);
    let clean = logic
        .create_object("TestTank", Team::GLA, Vec3::new(-80.0, 0.0, 0.0))
        .expect("clean");
    logic.host_object_mut(clean).unwrap().owner_player_id = Some(2);
    assert!(
        logic
            .start_command_button_hunt_named(hunter, Some("Command_ChinaTankHunterTNT"))
            .unwrap()
    );
    logic.timing.frame = 0;
    logic.tick_command_button_hunt_updates();
    match logic.special_ops.tactical_powers.pending_special_abilities.get(&hunter) {
        Some(PendingSpecialAbility::PlantTimedDemoCharge { target_id }) => {
            assert_eq!(*target_id, clean, "TNT hunt must skip already-mined target");
        }
        other => panic!("expected TNT on clean tank, got {other:?}"),
    }

    // Priority: farther Dozer outranks nearer Tank (on-map).
    let mut info = AttackPriorityInfo::named("HuntPrio");
    info.default_priority = 1;
    info.set_priority("TestTank", 5);
    info.set_priority("TestDozer", 80);
    logic.register_attack_priority_set(info);
    ensure_test_dozer_template(&mut logic);
    let prio_hunter = logic
        .create_object("TestInfantry", Team::USA, Vec3::new(120.0, 0.0, 0.0))
        .expect("prio");
    {
        let ai_entry_frame = logic.timing.frame;
        let h = logic.host_object_mut(prio_hunter).unwrap();
        h.identity.template_name = "ChinaInfantryTankHunter".into();
        h.owner_player_id = Some(0);
        h.orders.attack_priority_set = Some("HuntPrio".into());
        h.set_ai_state(
            AIState::Idle,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    let near_tank = logic
        .create_object("TestTank", Team::GLA, Vec3::new(140.0, 0.0, 0.0))
        .expect("near tank");
    logic.host_object_mut(near_tank).unwrap().owner_player_id = Some(2);
    let far_dozer = logic
        .create_object("TestDozer", Team::GLA, Vec3::new(220.0, 0.0, 0.0))
        .expect("far dozer");
    logic.host_object_mut(far_dozer).unwrap().owner_player_id = Some(2);
    assert!(
        logic
            .start_command_button_hunt_named(prio_hunter, Some("Command_ChinaTankHunterTNT"))
            .unwrap()
    );
    logic.timing.frame = 0;
    logic.tick_command_button_hunt_updates();
    match logic.special_ops.tactical_powers.pending_special_abilities.get(&prio_hunter) {
        Some(PendingSpecialAbility::PlantTimedDemoCharge { target_id }) => {
            assert_eq!(*target_id, far_dozer, "priority must beat raw nearest");
        }
        other => panic!("expected TNT on high-priority dozer, got {other:?}"),
    }
    let _ = HostCommandButtonHuntMode::SpecialPower;
}

#[test]
fn command_button_hunt_script_drain_requires_module_not_mobile() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    ensure_test_infantry_template(&mut logic);
    ensure_test_tank_template(&mut logic);

    let hijacker = logic
        .create_object("TestInfantry", Team::USA, Vec3::ZERO)
        .expect("hijacker");
    {
        let u = logic.host_object_mut(hijacker).unwrap();
        u.identity.template_name = "GLAInfantryHijacker".into();
        crate::fixture_content::attach_fixture_behavior_module(
            u.template_mut(),
            "ConvertToHijackedVehicleCrateCollide",
        );
        crate::fixture_content::attach_fixture_behavior_module(u.template_mut(), "CommandButtonHuntUpdate");
        u.status.disabled.held = true;
        assert!(!u.can_move(), "HELD hijacker cannot walk");
    }
    assert!(
        logic.unit_can_team_hunt_with_command_button(hijacker, Some("Command_HijackVehicle")),
        "C++ doTeamHuntWithCommandButton has no is_mobile gate"
    );

    let crusader = logic
        .create_object("TestTank", Team::USA, Vec3::new(20.0, 0.0, 0.0))
        .expect("crusader");
    {
        let u = logic.host_object_mut(crusader).unwrap();
        u.identity.template_name = "AmericaTankCrusader".into();
    }
    assert!(
        !logic.unit_can_team_hunt_with_command_button(crusader, Some("Command_ChinaTankHunterTNT")),
        "units without CommandButtonHuntUpdate must not arm"
    );

    let mut mine_t = ThingTemplate::new("TestHuntMine");
    mine_t.add_kind_of(KindOf::Mine).set_health(10.0);
    logic.definitions.templates.insert("TestHuntMine".into(), mine_t);
    let mine = logic
        .create_object("TestHuntMine", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .expect("mine");
    assert!(
        !logic.unit_can_team_hunt_with_command_button(mine, Some("Command_HijackVehicle")),
        "no-AI members must skip"
    );
}

#[test]
fn command_button_hunt_tnt_and_booby_reject_neutral() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    // C++ players are always live controlling players at scan time; the host
    // ownership resolution filters dead players out (get_player().filter
    // is_alive), which would turn every relationship Neutral and reject both
    // scan candidates.
    // Distinct alliance teams model skirmish diplomacy: no shared
    // alliance_team between live controlling players resolves Enemies
    // (player_relationship_from_map, object_queries.rs:445-451).
    let mut china = Player::new(0, Team::China, "China", true);
    china.alliance_team = 0;
    let mut gla = Player::new(1, Team::GLA, "GLA", true);
    gla.alliance_team = 1;
    logic.add_player(china);
    logic.add_player(gla);
    ensure_test_infantry_template(&mut logic);
    let mut bldg = ThingTemplate::new("TestBuilding");
    bldg.add_kind_of(KindOf::Structure).set_health(500.0);
    logic.definitions.templates.insert("TestBuilding".into(), bldg);

    let hunter = logic
        .create_object("TestInfantry", Team::China, Vec3::ZERO)
        .expect("th");
    {
        let ai_entry_frame = logic.timing.frame;
        let h = logic.host_object_mut(hunter).unwrap();
        h.identity.template_name = "ChinaInfantryTankHunter".into();
        h.owner_player_id = Some(0);
        h.set_ai_state(
            AIState::Idle,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    let civilian = logic
        .create_object("TestBuilding", Team::Neutral, Vec3::new(30.0, 0.0, 0.0))
        .expect("civ");
    logic.host_object_mut(civilian).unwrap().owner_player_id = None;
    let enemy = logic
        .create_object("TestBuilding", Team::GLA, Vec3::new(90.0, 0.0, 0.0))
        .expect("enemy");
    logic.host_object_mut(enemy).unwrap().owner_player_id = Some(1);

    assert!(
        logic
            .start_command_button_hunt_named(hunter, Some("Command_ChinaTankHunterTNT"))
            .unwrap()
    );
    logic.timing.frame = 0;
    logic.tick_command_button_hunt_updates();
    match logic.special_ops.tactical_powers.pending_special_abilities.get(&hunter) {
        Some(PendingSpecialAbility::PlantTimedDemoCharge { target_id }) => {
            assert_eq!(
                *target_id, enemy,
                "TNT hunt must ignore Neutral civilian buildings"
            );
        }
        other => panic!("expected TNT on enemy, got {other:?}"),
    }

    logic.special_ops.tactical_powers.pending_special_abilities.remove(&hunter);
    let ai_entry_frame = logic.timing.frame;
    if let Some(h) = logic.host_object_mut(hunter) {
        h.clear_command_button_hunt();
        h.set_ai_state(
            AIState::Idle,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        h.targeting.target = None;
    }
    assert!(
        logic
            .start_command_button_hunt_named(hunter, Some("Command_BoobyTrapBuilding"))
            .unwrap()
    );
    logic.timing.frame = 0;
    logic.tick_command_button_hunt_updates();
    match logic.special_ops.tactical_powers.pending_special_abilities.get(&hunter) {
        Some(PendingSpecialAbility::PlantBoobyTrap { target_id }) => {
            assert_eq!(*target_id, enemy, "booby hunt must ignore Neutral");
        }
        other => panic!("expected booby on enemy, got {other:?}"),
    }
}
