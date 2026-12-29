use super::*;

#[test]
fn special_power_required_science_gates_shared_superweapons() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut cc = ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::CommandCenter)
        .set_health(5000.0);
    // Retail CC modules: DaisyCutter (RequiredScience), SpySatellite
    // (no RequiredScience), ParticleCannon (structure-bound, no science).
    // C++ dispatch is per-module (SpecialAbilityUpdate.cpp:284-288).
    cc.powers.special_power_modules.push(sw_module_fixture(
        "ModuleTag_DaisyCutterSpecialPower",
        "SpecialDaisyCutter",
        SpecialPowerType::DaisyCutter,
        60_000,
        Some("SCIENCE_DaisyCutter"),
        true,
    ));
    cc.powers.special_power_modules.push(sw_module_fixture(
        "ModuleTag_SpySatelliteSpecialPower",
        "SpecialSpySatellite",
        SpecialPowerType::SpySatellite,
        45_000,
        None,
        true,
    ));
    cc.powers.special_power_modules.push(sw_module_fixture(
        "ModuleTag_ParticleUplinkCannonSpecialPower",
        "SpecialPowerParticleUplinkCannon",
        SpecialPowerType::ParticleCannon,
        1_800,
        None,
        false,
    ));
    logic.definitions.templates.insert("AmericaCommandCenter".into(), cc);
    let cc1 = logic
        .create_object(
            "AmericaCommandCenter",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("cc1");
    // DaisyCutter requires SCIENCE_DaisyCutter.
    assert!(
        crate::game_logic::host_special_power_enum::special_power_required_science(
            &SpecialPowerType::DaisyCutter
        ) == Some("SCIENCE_DaisyCutter")
    );
    assert!(!logic.is_special_power_ready_for(cc1, &SpecialPowerType::DaisyCutter));
    // SpySatellite has no RequiredScience residual — ready without unlock.
    assert!(
        crate::game_logic::host_special_power_enum::special_power_required_science(
            &SpecialPowerType::SpySatellite
        )
        .is_none()
    );
    assert!(logic.is_special_power_ready_for(cc1, &SpecialPowerType::SpySatellite));
    // ParticleCannon structure SW: no science residual. The authored module
    // starts authored ReloadTime at creation (C++ SpecialPowerModule ctor
    // SpecialPowerModule.cpp:88-94), so the gate reads not-ready-recharging
    // rather than science-blocked.
    assert!(
        crate::game_logic::host_special_power_enum::special_power_required_science(
            &SpecialPowerType::ParticleCannon
        )
        .is_none()
    );
    assert!(
        !logic.is_special_power_ready_for(cc1, &SpecialPowerType::ParticleCannon),
        "authored module recharging after ctor arming"
    );
    if let Some(p) = logic.get_player_mut_by_team(Team::USA) {
        p.unlock_science("SCIENCE_DaisyCutter");
    }
    assert!(logic.is_special_power_ready_for(cc1, &SpecialPowerType::DaisyCutter));
    // Unit ability: no science gate.
    assert!(
        crate::game_logic::host_special_power_enum::special_power_required_science(
            &SpecialPowerType::TankHunterTnt
        )
        .is_none()
    );
}

#[test]
fn shared_synced_special_power_timer_is_player_wide() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut cc = ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::CommandCenter)
        .set_health(5000.0);
    // Retail A10 Thunderbolt module: SharedNSync, RequiredScience, 240s timer.
    cc.powers.special_power_modules.push(sw_module_fixture(
        "ModuleTag_A10ThunderboltMissileStrike",
        "SpecialAbilityA10ThunderboltMissileStrike",
        SpecialPowerType::Airstrike,
        7_200,
        Some("SCIENCE_A10ThunderboltMissileStrike1"),
        true,
    ));
    logic.definitions.templates.insert("AmericaCommandCenter".into(), cc);
    let cc1 = logic
        .create_object(
            "AmericaCommandCenter",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("cc1");
    let cc2 = logic
        .create_object(
            "AmericaCommandCenter",
            Team::USA,
            glam::Vec3::new(100.0, 0.0, 0.0),
        )
        .expect("cc2");
    // RequiredScience residual: A10 needs SCIENCE_A10ThunderboltMissileStrike1.
    assert!(
        !logic.is_special_power_ready_for(cc1, &SpecialPowerType::Airstrike),
        "A10 blocked without science residual"
    );
    if let Some(p) = logic.get_player_mut_by_team(Team::USA) {
        assert!(p.unlock_science("SCIENCE_A10ThunderboltMissileStrike1"));
    }
    assert!(logic.is_special_power_ready_for(cc1, &SpecialPowerType::Airstrike));
    assert!(logic.is_special_power_ready_for(cc2, &SpecialPowerType::Airstrike));
    assert!(logic.consume_special_power_charge_for(cc1, &SpecialPowerType::Airstrike));
    // Second command center must share the A10 timer residual.
    assert!(
        !logic.is_special_power_ready_for(cc2, &SpecialPowerType::Airstrike),
        "shared synced A10 must block sibling CC"
    );
    assert!(
        !crate::game_logic::host_special_power_enum::special_power_uses_shared_synced_timer(
            &SpecialPowerType::TankHunterTnt
        )
    );
    assert!(
        crate::game_logic::host_special_power_enum::special_power_uses_shared_synced_timer(
            &SpecialPowerType::Airstrike
        )
    );
    // Tick 240s clears shared residual.
    logic.tick_shared_special_power_timers(240.0);
    if let Some(o) = logic.host_object_mut(cc1) {
        let _ = o.tick_timers(
            240.0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    if let Some(o) = logic.host_object_mut(cc2) {
        let _ = o.tick_timers(
            240.0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    assert!(logic.is_special_power_ready_for(cc2, &SpecialPowerType::Airstrike));
}

#[test]
fn special_power_ready_uses_controlling_owner_not_first_faction() {
    // C++ SpecialPowerModule.cpp:278/386 getControllingPlayer — two USA
    // players must not share science or SharedSyncedTimer.
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA0", true));
    logic.add_player(Player::new(1, Team::USA, "USA1", true));
    let mut cc = ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::CommandCenter)
        .set_health(5000.0);
    cc.powers.special_power_cooldown = 10.0;
    // Retail A10 Thunderbolt module (SharedNSync + RequiredScience) so the two
    // owners gate independently — C++ SpecialPowerModule.cpp:278/386
    // getControllingPlayer, not first same-faction slot.
    cc.powers.special_power_modules.push(sw_module_fixture(
        "ModuleTag_A10ThunderboltMissileStrike",
        "SpecialAbilityA10ThunderboltMissileStrike",
        SpecialPowerType::Airstrike,
        7_200,
        Some("SCIENCE_A10ThunderboltMissileStrike1"),
        true,
    ));
    logic.definitions.templates.insert("AmericaCommandCenter".into(), cc);
    let cc0 = logic
        .create_object_for_player("AmericaCommandCenter", 0, glam::Vec3::ZERO)
        .expect("cc0");
    let cc1 = logic
        .create_object_for_player("AmericaCommandCenter", 1, glam::Vec3::new(100.0, 0.0, 0.0))
        .expect("cc1");
    if let Some(p) = logic.get_player_mut(0) {
        assert!(p.unlock_science("SCIENCE_A10ThunderboltMissileStrike1"));
    }
    assert!(
        logic.is_special_power_ready_for(cc0, &SpecialPowerType::Airstrike),
        "owner 0 unlocked A10 science"
    );
    assert!(
        !logic.is_special_power_ready_for(cc1, &SpecialPowerType::Airstrike),
        "owner 1 must not inherit owner 0 science"
    );
    if let Some(p) = logic.get_player_mut(1) {
        assert!(p.unlock_science("SCIENCE_A10ThunderboltMissileStrike1"));
    }
    assert!(logic.is_special_power_ready_for(cc1, &SpecialPowerType::Airstrike));
    assert!(logic.consume_special_power_charge_for(cc0, &SpecialPowerType::Airstrike));
    assert!(
        !logic.is_special_power_ready_for(cc0, &SpecialPowerType::Airstrike),
        "owner 0 A10 consumed"
    );
    assert!(
        logic.is_special_power_ready_for(cc1, &SpecialPowerType::Airstrike),
        "owner 1 SharedSyncedTimer must stay independent"
    );
}

#[test]
fn named_special_power_countdown_reaches_host_pause_and_set_ready() {
    // C++ ScriptActions.cpp:4066-4113 pauseCountdown / setReadyFrame.
    // Use a non-SharedNSync power so setReady/pause affect isReady (C++ isReady
    // for SharedNSync reads the player timer, not the module frame).
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::{KindOf, NamedSpecialPowerCountdownOp, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut unit = ThingTemplate::new("AmericaInfantryTankHunter");
    unit.add_kind_of(KindOf::Infantry).set_health(100.0);
    unit.powers.special_power_modules
        .push(crate::game_logic::SpecialPowerModuleMetadata {
            source_index: 0,
            module_tag: Some("ModuleTag_TNT".into()),
            module_kind: crate::game_logic::SpecialPowerModuleKind::SpecialAbility,
            special_power_template: "SpecialAbilityTankHunterTNTAttack".into(),
            special_power_template_id: 1,
            command_power: Some(SpecialPowerType::TankHunterTnt),
            reload_time_frames: 0,
            required_science: None,
            public_timer: false,
            shared_n_sync: false,
            shortcut_power: false,
            update_module_starts_attack: false,
            starts_paused: false,
            scripted_special_power_only: false,
            cash_bounty: None,
            reference_object: None,
});
    logic
        .definitions.templates
        .insert("AmericaInfantryTankHunter".into(), unit);
    let id = logic
        .create_object("AmericaInfantryTankHunter", Team::USA, glam::Vec3::ZERO)
        .expect("hunter");
    if let Some(obj) = logic.host_object_mut(id) {
        obj.identity.name = "HeroCC".into();
    }
    logic.initialize_receiving_named_cache_for_fixture();
    let power = SpecialPowerType::TankHunterTnt;
    assert!(logic.is_special_power_ready_for(id, &power));
    assert!(logic.script_named_special_power_countdown(
        "HeroCC",
        "SpecialAbilityTankHunterTNTAttack",
        NamedSpecialPowerCountdownOp::Set,
        12,
    ));
    assert!(
        (logic
            .host_object(id)
            .unwrap()
            .special_power_countdown_seconds(&power)
            - 12.0)
            .abs()
            < 0.01
    );
    assert!(!logic.is_special_power_ready_for(id, &power));
    assert!(logic.script_named_special_power_countdown(
        "HeroCC",
        "SpecialAbilityTankHunterTNTAttack",
        NamedSpecialPowerCountdownOp::Add,
        3,
    ));
    assert!(
        (logic
            .host_object(id)
            .unwrap()
            .special_power_countdown_seconds(&power)
            - 15.0)
            .abs()
            < 0.01
    );
    assert!(logic.script_named_special_power_countdown(
        "HeroCC",
        "SpecialAbilityTankHunterTNTAttack",
        NamedSpecialPowerCountdownOp::Stop,
        0,
    ));
    assert!(
        logic
            .host_object(id)
            .unwrap()
            .is_special_power_countdown_paused(&power)
    );
    assert!(
        !logic.is_special_power_ready_for(id, &power),
        "paused countdown is not ready"
    );
}

#[test]
fn special_power_fire_notifies_script_engine_triggered() {
    // C++ SpecialPowerModule.cpp:513 notifyOfTriggeredSpecialPower.
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut tpl = ThingTemplate::new("CC");
    tpl.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::CommandCenter)
        .set_health(5000.0);
    logic.definitions.templates.insert("CC".into(), tpl);
    let caster = logic
        .create_object("CC", Team::USA, glam::Vec3::ZERO)
        .expect("caster");
    assert!(
        logic
            .queue_special_power_strike(
                &SpecialPowerType::Airstrike,
                caster,
                glam::Vec3::new(80.0, 0.0, 80.0),
            )
            .is_some()
    );
    let hit = logic.script_interpreter().is_some_and(|engine| {
        engine.events().has_player_event(
            PlayerEventKind::PowerTriggered,
            0,
            "SuperweaponA10ThunderboltMissileStrike",
            Some(caster.0),
            false,
        )
    });
    assert!(hit, "TRIGGERED condition must see host superweapon fire");
    logic.notify_script_engine_special_power_event(
        caster,
        &SpecialPowerType::SpySatellite,
        true,
        true,
    );
    let sat = logic.script_interpreter().is_some_and(|engine| {
        engine.events().has_player_event(
            PlayerEventKind::PowerTriggered,
            0,
            "SpecialPowerSpySatellite",
            Some(caster.0),
            false,
        ) && engine.events().has_player_event(
            PlayerEventKind::PowerCompleted,
            0,
            "SpecialPowerSpySatellite",
            Some(caster.0),
            false,
        )
    });
    assert!(sat, "instant powers notify TRIGGERED and COMPLETED");
}

#[test]
fn superweapon_fire_creates_view_object_reveal() {
    // C++ SpecialPowerModule.cpp:462-497 createViewObject range 250 / 30-40s.
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let mut cc = ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::CommandCenter)
        .set_health(5000.0);
    logic.definitions.templates.insert("AmericaCommandCenter".into(), cc);
    let source = logic
        .create_object("AmericaCommandCenter", Team::USA, glam::Vec3::ZERO)
        .expect("source");
    let target = glam::Vec3::new(200.0, 0.0, 200.0);
    assert!(
        logic
            .queue_special_power_strike(&SpecialPowerType::Airstrike, source, target)
            .is_some()
    );
    assert!(
        logic.special_power_strikes().view_object_count() >= 1,
        "createViewObject must record a reveal"
    );
    let vo = &logic.special_power_strikes().view_objects()[0];
    assert!(
        (vo.range - 250.0).abs() < 0.1,
        "ViewObjectRange residual 250"
    );
    let dur = vo.duration_frames();
    assert!(
        dur == 900 || dur == 1_200,
        "ViewObjectDuration 30-40s, got {dur}"
    );
    assert_eq!(vo.source_object, source);
}

#[test]
fn special_power_cooldowns_are_independent_per_power() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut cc = ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::CommandCenter)
        .set_health(5000.0);
    cc.powers.special_power_cooldown = 10.0;
    logic.definitions.templates.insert("AmericaCommandCenter".into(), cc);
    let id = logic
        .create_object(
            "AmericaCommandCenter",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("cc");
    let o = logic.host_object_mut(id).unwrap();
    assert!(o.is_special_power_ready(&SpecialPowerType::Airstrike));
    assert!(o.is_special_power_ready(&SpecialPowerType::SpySatellite));
    o.consume_special_power_charge(
        &SpecialPowerType::Airstrike,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    // A10 reloading must not block SpySatellite residual.
    assert!(!o.is_special_power_ready(&SpecialPowerType::Airstrike));
    assert!(o.is_special_power_ready(&SpecialPowerType::SpySatellite));
    o.consume_special_power_charge(
        &SpecialPowerType::SpySatellite,
        0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    assert!(!o.is_special_power_ready(&SpecialPowerType::SpySatellite));
    // Tick 60s: spy sat (60s) clears, A10 (240s) remains.
    let _ = o.tick_timers(
        60.0,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    assert!(
        o.is_special_power_ready(&SpecialPowerType::SpySatellite),
        "spy remaining should clear at 60s"
    );
    assert!(
        !o.is_special_power_ready(&SpecialPowerType::Airstrike),
        "a10 should still be on 240s residual"
    );
    let a10_rem = o
        .abilities.special_powers.cooldowns
        .get(&SpecialPowerType::Airstrike)
        .copied()
        .unwrap_or(0.0);
    assert!((a10_rem - 180.0).abs() < 0.5, "a10_rem={a10_rem}");
}

#[test]
fn exact_power_module_readiness_uses_own_timer_pause_and_inverse_progress() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut cc = ThingTemplate::new("AmericaCommandCenterExactPower");
    cc.add_kind_of(KindOf::Structure).set_health(5000.0);
    let mut a10 = sw_module_fixture(
        "ModuleTag_A10",
        "SpecialPowerA10",
        SpecialPowerType::Airstrike,
        180,
        None,
        false,
    );
    a10.source_index = 3;
    let mut spy = sw_module_fixture(
        "ModuleTag_Spy",
        "SpecialPowerSpy",
        SpecialPowerType::SpySatellite,
        300,
        None,
        false,
    );
    spy.source_index = 7;
    cc.powers.special_power_modules.push(a10.clone());
    cc.powers.special_power_modules.push(spy.clone());
    logic.definitions.templates.insert("AmericaCommandCenterExactPower".into(), cc);
    let id = logic
        .create_object("AmericaCommandCenterExactPower", Team::USA, glam::Vec3::ZERO)
        .expect("cc");

    logic.host_object_mut(id).unwrap().abilities.special_powers.authored_special_power_timers.insert(3, (3.0, 0));
    assert_eq!(logic.exact_special_power_module_readiness(id, &a10), Some((false, 0.5)));
    assert_eq!(logic.exact_special_power_module_readiness(id, &spy), Some((true, 1.0)));

    logic.host_object_mut(id).unwrap().abilities.special_powers.authored_special_power_timers.insert(3, (3.0, 1));
    assert_eq!(logic.exact_special_power_module_readiness(id, &a10), Some((false, 0.5)));
    logic.host_object_mut(id).unwrap().abilities.special_powers.authored_special_power_timers.insert(3, (0.0, 1));
    assert_eq!(
        logic.exact_special_power_module_readiness(id, &a10),
        Some((false, 0.99999)),
        "a fully recharged but refcount-paused module is not ready"
    );
    assert_eq!(logic.exact_special_power_module_readiness(id, &spy), Some((true, 1.0)));
}

#[test]
fn special_power_reload_seconds_uses_retail_table() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::host_special_power_enum::special_power_reload_seconds;
    use crate::game_logic::host_tank_hunter::TNT_RELOAD_MS;
    use crate::game_logic::special_power_strikes::A10_STRIKE_RELOAD_MS;
    assert_eq!(
        special_power_reload_seconds(&SpecialPowerType::Airstrike),
        Some(A10_STRIKE_RELOAD_MS as f32 / 1000.0)
    );
    assert_eq!(
        special_power_reload_seconds(&SpecialPowerType::TankHunterTnt),
        Some(TNT_RELOAD_MS as f32 / 1000.0)
    );
    assert_eq!(
        special_power_reload_seconds(&SpecialPowerType::MissileDefenderLaserGuided),
        Some(0.0)
    );
    assert_eq!(
        special_power_reload_seconds(&SpecialPowerType::DetonateDirtyNuke),
        Some(30.0)
    );
    // Consume applies residual reload onto object cooldown remaining.
    let mut logic = GameLogic::new();
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut cc = ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::CommandCenter)
        .set_health(5000.0);
    // Template default cooldown is often 10s — residual must override for A10.
    cc.powers.special_power_cooldown = 10.0;
    logic.definitions.templates.insert("AmericaCommandCenter".into(), cc);
    let id = logic
        .create_object(
            "AmericaCommandCenter",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("cc");
    if let Some(o) = logic.host_object_mut(id) {
        assert!(o.is_special_power_ready(&SpecialPowerType::Airstrike));
        o.consume_special_power_charge(
            &SpecialPowerType::Airstrike,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        assert!(!o.abilities.powers.special_power_ready);
        assert!(
            (o.abilities.powers.special_power_cooldown_remaining - 240.0).abs() < 0.01,
            "remaining={}",
            o.abilities.powers.special_power_cooldown_remaining
        );
    }
}

#[test]
fn infantry_capture_and_disguise_special_power_enum() {
    use crate::command_system::SpecialPowerType;
    use generals_sim::command::cpp_special_power_name;
    assert_eq!(
        cpp_special_power_name(&SpecialPowerType::RangerCaptureBuilding),
        Some("SPECIAL_INFANTRY_CAPTURE_BUILDING")
    );
    assert_eq!(
        cpp_special_power_name(&SpecialPowerType::RedGuardCaptureBuilding),
        Some("SPECIAL_INFANTRY_CAPTURE_BUILDING")
    );
    assert_eq!(
        cpp_special_power_name(&SpecialPowerType::RebelCaptureBuilding),
        Some("SPECIAL_INFANTRY_CAPTURE_BUILDING")
    );
    assert_eq!(
        cpp_special_power_name(&SpecialPowerType::DisguiseAsVehiclePower),
        Some("SPECIAL_DISGUISE_AS_VEHICLE")
    );
}

#[test]
fn hacker_lotus_microwave_special_power_enum() {
    use crate::command_system::SpecialPowerType;
    use generals_sim::command::cpp_special_power_name;
    assert_eq!(
        cpp_special_power_name(&SpecialPowerType::HackerDisableBuilding),
        Some("SPECIAL_HACKER_DISABLE_BUILDING")
    );
    assert_eq!(
        cpp_special_power_name(&SpecialPowerType::MicrowaveDisableBuilding),
        Some("SPECIAL_HACKER_DISABLE_BUILDING")
    );
    assert_eq!(
        cpp_special_power_name(&SpecialPowerType::BlackLotusDisableVehicle),
        Some("SPECIAL_BLACKLOTUS_DISABLE_VEHICLE_HACK")
    );
    assert_eq!(
        cpp_special_power_name(&SpecialPowerType::BlackLotusStealCash),
        Some("SPECIAL_BLACKLOTUS_STEAL_CASH_HACK")
    );
    assert_eq!(
        cpp_special_power_name(&SpecialPowerType::BlackLotusCaptureBuilding),
        Some("SPECIAL_BLACKLOTUS_CAPTURE_BUILDING")
    );
}

#[test]
fn demo_and_burton_charge_special_power_enum() {
    use crate::command_system::SpecialPowerType;
    use generals_sim::command::cpp_special_power_name;
    assert_eq!(
        cpp_special_power_name(&SpecialPowerType::DemoRebelTimedCharges),
        Some("SPECIAL_TIMED_CHARGES")
    );
    assert_eq!(
        cpp_special_power_name(&SpecialPowerType::BattleBusDemoTrapRollout),
        Some("SPECIAL_TIMED_CHARGES")
    );
    assert_eq!(
        cpp_special_power_name(&SpecialPowerType::DemoKellRemoteCharges),
        Some("SPECIAL_REMOTE_CHARGES")
    );
    assert_eq!(
        cpp_special_power_name(&SpecialPowerType::BurtonRemoteCharges),
        Some("SPECIAL_REMOTE_CHARGES")
    );
    assert_eq!(
        cpp_special_power_name(&SpecialPowerType::BurtonTimedCharges),
        Some("SPECIAL_TIMED_CHARGES")
    );
    // Plant residual APIs remain available for special-power completion.
    let mut logic = GameLogic::new();
    crate::fixture_content::admit_retail_remote_c4(&mut logic);
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    use crate::game_logic::{KindOf, ThingTemplate};
    let mut unit = logic.definitions.templates["AmericaInfantryColonelBurton"].clone();
    unit.add_kind_of(KindOf::Infantry).set_health(200.0);
    logic
        .definitions.templates
        .insert("AmericaInfantryColonelBurton".into(), unit);
    let mut structure = logic.definitions.templates["GLATunnelNetwork"].clone();
    // Retail GLATunnelNetwork authors Body/Contain = TunnelContain.
    structure.transport.contain_module.kind = crate::game_logic::ContainModuleKind::Tunnel;
    structure.add_kind_of(KindOf::Structure).set_health(1000.0);
    logic.definitions.templates.insert("GLATunnelNetwork".into(), structure);
    let src = logic
        .create_object(
            "AmericaInfantryColonelBurton",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("burton");
    let tgt = logic
        .create_object(
            "GLATunnelNetwork",
            Team::GLA,
            glam::Vec3::new(5.0, 0.0, 0.0),
        )
        .expect("struct");
    assert!(
        logic
            .place_timed_demo_charge(
                Team::USA,
                glam::Vec3::new(5.0, 0.0, 0.0),
                Some(src),
                Some(tgt),
                None,
            )
            .is_some()
    );
    // C++ UniqueSpecialObjectTargets (SpecialAbilityUpdate.cpp:146-147):
    // one C4 special object per target. Remote charge needs a second attach.
    let tgt2 = logic
        .create_object(
            "GLATunnelNetwork",
            Team::GLA,
            glam::Vec3::new(15.0, 0.0, 0.0),
        )
        .expect("struct2");
    assert!(
        logic
            .place_remote_demo_charge(
                Team::USA,
                glam::Vec3::new(15.0, 0.0, 0.0),
                Some(src),
                Some(tgt2),
            )
            .is_some()
    );
}
