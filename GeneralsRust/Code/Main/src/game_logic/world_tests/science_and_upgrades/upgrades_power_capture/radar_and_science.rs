use super::*;

#[test]
fn radar_extend_sets_extending_then_upgraded_bits() {
    use crate::game_logic::host_enum_table_residual::{
        host_model_condition_has, radar_extending_model_bit, radar_upgraded_model_bit,
    };
    // C++ RadarUpdate::extendRadar (RadarUpdate.cpp:67-80) with a 120-frame extend.
    const EXTEND_FRAMES: u32 = 120;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "Local", true));
    crate::game_logic::host_upgrade_rules::register_test_upgrade(
        &mut logic, "Upgrade_TestRadar", "OBJECT", 0, 1,
    );
    let mut st = ThingTemplate::new("AmericaCommandCenter");
    st.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::CommandCenter)
        .set_health(5000.0);
    st.vision.radar_extend_frames = Some(EXTEND_FRAMES);
    st.vision.radar_upgrade_rules = Some(vec![crate::game_logic::host_radar::RadarUpgradeRules {
        triggered_by: vec!["Upgrade_TestRadar".into()],
        conflicts_with: vec![],
        removes_upgrades: vec![],
        fx_list: None,
        requires_all: false,
        disable_proof: false,
        valid: true,
    }]);
    st.upgrades.grant_upgrade_creates = vec![crate::game_logic::GrantUpgradeCreateMetadata {
        upgrade_name: "Upgrade_TestRadar".into(),
        exempt_under_construction: true,
    }];
    logic.definitions.templates.insert("AmericaCommandCenter".into(), st);
    let id = logic
        .create_object_for_player(
            "AmericaCommandCenter",
            0,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("cc");
    let obj = logic.host_object(id).expect("o");
    assert!(host_model_condition_has(
        obj.model_condition_bits,
        radar_extending_model_bit()
    ));
    assert!(!obj.sensors.vision.radar_extension.is_complete());
    assert!(obj.sensors.vision.radar_extension.is_active());
    // Advance past extend window.
    logic.timing.frame = EXTEND_FRAMES.saturating_add(1);
    let frame = logic.timing.frame;
    if let Some(o) = logic.host_object_mut(id) {
        assert!(o.tick_radar_extend(frame));
    }
    let obj = logic.host_object(id).expect("o2");
    assert!(obj.sensors.vision.radar_extension.is_complete());
    assert!(host_model_condition_has(
        obj.model_condition_bits,
        radar_upgraded_model_bit()
    ));
    assert!(!host_model_condition_has(
        obj.model_condition_bits,
        radar_extending_model_bit()
    ));

    // C++ extendRadar sets the extending condition again and stores a new
    // deadline, but the completion latch prevents a second completion.
    let obj = logic.host_object_mut(id).unwrap();
    obj.extend_radar(2 * EXTEND_FRAMES);
    assert!(obj.sensors.vision.radar_extension.is_complete());
    assert!(host_model_condition_has(
        obj.model_condition_bits,
        radar_extending_model_bit()
    ));
    assert!(host_model_condition_has(
        obj.model_condition_bits,
        radar_upgraded_model_bit()
    ));
    assert!(!obj.tick_radar_extend(2 * EXTEND_FRAMES + 1));
    assert_eq!(obj.sensors.vision.radar_extension.deadline(), 2 * EXTEND_FRAMES);
}

#[test]
fn structure_and_unit_complete_notify_local_feedback() {
    use crate::game_logic::host_enum_table_residual::{
        construction_complete_model_bit, host_model_condition_has,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "Local", true));
    let mut st = ThingTemplate::new("AmericaPowerPlant");
    st.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSPower)
        .set_health(500.0);
    logic.definitions.templates.insert("AmericaPowerPlant".into(), st);
    let sid = logic
        .create_object(
            "AmericaPowerPlant",
            Team::USA,
            glam::Vec3::new(1.0, 0.0, 2.0),
        )
        .expect("pp");
    logic.notify_structure_construction_complete(sid).unwrap();
    assert!(logic.observations.announcements.structure_complete_events > 0);
    let bit = construction_complete_model_bit();
    let obj = logic.host_object(sid).expect("o");
    assert!(host_model_condition_has(obj.model_condition_bits, bit));

    let mut unit = ThingTemplate::new("AmericaInfantryRanger");
    unit.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic.definitions.templates.insert("AmericaInfantryRanger".into(), unit);
    let uid = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            glam::Vec3::new(3.0, 0.0, 4.0),
        )
        .expect("r");
    logic
        .notify_unit_production_complete(uid, sid, "AmericaInfantryRanger")
        .expect("production callback");
    assert!(logic.observations.announcements.unit_ready_events > 0);
}

#[test]
fn radar_upgrade_complete_queues_local_event() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "Local", true));
    let mut st = ThingTemplate::new("AmericaWarFactory");
    st.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSWarFactory)
        .set_health(1000.0);
    logic.definitions.templates.insert("AmericaWarFactory".into(), st);
    let id = logic
        .create_object(
            "AmericaWarFactory",
            Team::USA,
            glam::Vec3::new(12.0, 0.0, 34.0),
        )
        .expect("wf");
    logic.try_radar_upgrade_complete(0, Team::USA, "Upgrade_AmericaCompositeArmor", Some(id));
    assert!(logic.observations.announcements.radar_upgrade_events > 0);
    let text = logic
        .last_radar_message_text()
        .unwrap_or("")
        .to_ascii_lowercase();
    assert!(
        text.contains("upgrade") || text.contains("complete"),
        "radar text: {text}"
    );
    // Non-local player must not fire.
    logic.add_player(crate::game_logic::Player::new(1, Team::China, "AI", false));
    let before = logic.observations.announcements.radar_upgrade_events;
    logic.try_radar_upgrade_complete(1, Team::China, "Upgrade_ChinaNationalism", None);
    assert_eq!(logic.observations.announcements.radar_upgrade_events, before);
}

#[test]
fn eva_gps_and_sneak_launched_own_enemy() {
    use crate::game_logic::Team;
    use generals_sim::eva::EvaEvent;
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "Local", true));
    // C++ passes the controlling Player, never a bare side.
    logic.try_eva_special_launched_misc_owned(Some(0), Team::USA, "gps");
    assert!(logic.observations.announcements.eva_special_launched_misc > 0);
    let events = logic.take_eva_requests();
    assert!(
        events
            .iter()
            .any(|e| *e == EvaEvent::SuperweaponLaunchedOwnGpsScrambler),
        "{events:?}"
    );
    let _ = logic.take_eva_requests();
    logic.try_eva_special_launched_misc(Team::GLA, "sneak");
    let events2 = logic.take_eva_requests();
    assert!(
        events2
            .iter()
            .any(|e| *e == EvaEvent::SuperweaponLaunchedEnemySneakAttack),
        "{events2:?}"
    );
}

#[test]
fn eva_beacon_detected_for_ally_placer_only() {
    use crate::game_logic::Team;
    use generals_sim::eva::EvaEvent;
    let mut logic = GameLogic::new();
    // Local USA alliance 1
    let mut local = crate::game_logic::Player::new(0, Team::USA, "Local", true);
    local.alliance_team = 1;
    logic.add_player(local);
    // Ally China alliance 1
    let mut ally = crate::game_logic::Player::new(1, Team::China, "Ally", false);
    ally.alliance_team = 1;
    logic.add_player(ally);
    // Enemy GLA alliance 2
    let mut enemy = crate::game_logic::Player::new(2, Team::GLA, "Enemy", false);
    enemy.alliance_team = 2;
    logic.add_player(enemy);

    // Ally place → EVA
    logic.try_eva_beacon_detected(1);
    assert!(logic.mission.alerts.eva_beacon_detected > 0);
    let events = logic.take_eva_requests();
    assert!(
        events.iter().any(|e| *e == EvaEvent::BeaconDetected),
        "{events:?}"
    );
    // Self place → EVA (C++ PlayerList self-relationship is ALLIES)
    let before = logic.mission.alerts.eva_beacon_detected;
    logic.try_eva_beacon_detected(0);
    assert!(logic.mission.alerts.eva_beacon_detected > before);
    // Enemy place → no EVA (re-capture: the self place already incremented)
    let after_self = logic.mission.alerts.eva_beacon_detected;
    logic.try_eva_beacon_detected(2);
    assert_eq!(logic.mission.alerts.eva_beacon_detected, after_self);
}

#[test]
fn eva_hero_detected_own_and_enemy_lotus() {
    use crate::game_logic::Team;
    use crate::game_logic::host_eva_log::EvaOperation;
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "Local", true));
    logic.add_player(crate::game_logic::Player::new(1, Team::China, "China", false));
    let mut lotus = ThingTemplate::new("ChinaInfantryBlackLotus");
    lotus
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Hero)
        .set_health(100.0);
    lotus.stealth.stealth_update = Some(crate::game_logic::object::StealthUpdateData::default());
    lotus.stealth.stealth_enemy_detection_eva = Some("EnemyBlackLotusDetected".into());
    logic
        .definitions.templates
        .insert("ChinaInfantryBlackLotus".into(), lotus);
    let enemy = logic
        .create_object(
            "ChinaInfantryBlackLotus",
            Team::China,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("enemy lotus");
    logic.try_eva_hero_detected(enemy);
    assert!(logic.observations.announcements.eva_hero_detected > 0);
    let events = logic.feedback.eva_announcements.take_delivery().operations;
    assert_eq!(events, vec![EvaOperation::RequestNamed("EnemyBlackLotusDetected".into())]);
    // Own lotus
    let mut own_t = ThingTemplate::new("AmericaInfantryColonelBurton");
    own_t
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Hero)
        .set_health(100.0);
    own_t.stealth.stealth_update = Some(crate::game_logic::object::StealthUpdateData::default());
    own_t.stealth.stealth_own_detection_eva = Some("OwnColonelBurtonDetected".into());
    logic
        .definitions.templates
        .insert("AmericaInfantryColonelBurton".into(), own_t);
    let own = logic
        .create_object(
            "AmericaInfantryColonelBurton",
            Team::USA,
            glam::Vec3::new(5.0, 0.0, 5.0),
        )
        .expect("own burton");
    let _ = logic.feedback.eva_announcements.take_delivery();
    logic.try_eva_hero_detected(own);
    let events = logic.feedback.eva_announcements.take_delivery().operations;
    assert_eq!(events, vec![EvaOperation::RequestNamed("OwnColonelBurtonDetected".into())]);
    let mut custom = ThingTemplate::new("UnrelatedAgent");
    custom.set_health(100.0);
    custom.stealth.stealth_update = Some(crate::game_logic::object::StealthUpdateData::default());
    custom.stealth.stealth_enemy_detection_eva = Some("SuperweaponReady_Ally_Nuke".into());
    logic.definitions.templates.insert("UnrelatedAgent".into(), custom);
    let custom_id = logic.create_object(
        "UnrelatedAgent", Team::China, glam::Vec3::ZERO
    ).unwrap();
    logic.try_eva_hero_detected(custom_id);
    assert_eq!(logic.feedback.eva_announcements.take_delivery().operations,
        vec![EvaOperation::RequestNamed("SuperweaponReady_Ally_Nuke".into())]);
}

#[test]
fn eva_superweapon_launched_own_particle_and_enemy_scud() {
    use crate::game_logic::Team;
    use crate::game_logic::special_power_strikes::HostSuperweaponKind;
    use generals_sim::eva::EvaEvent;
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "Local", true));
    // C++ passes the controlling Player, never a bare side.
    logic.try_eva_superweapon_launched_owned(Some(0), Team::USA, HostSuperweaponKind::ParticleCannon);
    assert!(logic.observations.announcements.eva_superweapon_launched > 0);
    let events = logic.take_eva_requests();
    assert!(
        events
            .iter()
            .any(|e| *e == EvaEvent::SuperweaponLaunchedOwnParticleCannon),
        "{events:?}"
    );
    let _ = logic.take_eva_requests();
    logic.try_eva_superweapon_launched(Team::GLA, HostSuperweaponKind::ScudStorm);
    let events2 = logic.take_eva_requests();
    assert!(
        events2
            .iter()
            .any(|e| *e == EvaEvent::SuperweaponLaunchedEnemyScudStorm),
        "{events2:?}"
    );
    // DaisyCutter has no SuperweaponLaunched EVA residual.
    let before = logic.observations.announcements.eva_superweapon_launched;
    logic.try_eva_superweapon_launched(Team::USA, HostSuperweaponKind::DaisyCutter);
    assert_eq!(logic.observations.announcements.eva_superweapon_launched, before);
    assert_eq!(
        GameLogic::classify_superweapon_launched_kind(HostSuperweaponKind::NuclearMissile),
        Some("nuke")
    );
}

#[test]
fn eva_superweapon_detected_enemy_nuke() {
    use crate::game_logic::Team;
    use generals_sim::eva::EvaEvent;
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "Local", true));
    logic.try_eva_superweapon_detected(Team::China, "ChinaNuclearMissileLauncher");
    assert!(logic.observations.announcements.eva_superweapon_detected > 0);
    let events = logic.take_eva_requests();
    assert!(
        events
            .iter()
            .any(|e| *e == EvaEvent::SuperweaponDetectedEnemyNuke),
        "{events:?}"
    );
    // Own particle
    let _ = logic.take_eva_requests();
    logic.try_eva_superweapon_detected_for_player(0, "AmericaParticleUplinkCannon");
    let events2 = logic.take_eva_requests();
    assert!(
        events2
            .iter()
            .any(|e| *e == EvaEvent::SuperweaponDetectedOwnParticleCannon),
        "{events2:?}"
    );
}

#[test]
fn eva_superweapon_ready_own_particle_cannon() {
    use crate::game_logic::Team;
    use generals_sim::eva::EvaEvent;
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "Local", true));
    logic.try_eva_superweapon_ready_for_player(0, "AmericaParticleUplinkCannon");
    assert!(logic.observations.announcements.eva_superweapon_ready > 0);
    let events = logic.take_eva_requests();
    assert!(
        events
            .iter()
            .any(|e| *e == EvaEvent::SuperweaponReadyOwnParticleCannon),
        "{events:?}"
    );
    // Enemy scud.
    let _ = logic.take_eva_requests();
    logic.try_eva_superweapon_ready(ObjectId(2), Team::GLA, "GLAScudStorm");
    let events2 = logic.take_eva_requests();
    assert!(
        events2
            .iter()
            .any(|e| *e == EvaEvent::SuperweaponReadyEnemyScudStorm),
        "{events2:?}"
    );
    assert_eq!(
        GameLogic::classify_superweapon_eva_kind("ChinaNuclearMissileLauncher"),
        Some("nuke")
    );
    assert_eq!(
        GameLogic::classify_superweapon_eva_kind("AmericaBarracks"),
        None
    );
}

#[test]
fn eva_upgrade_complete_and_general_level_up() {
    use crate::game_logic::Team;
    use crate::game_logic::host_science_rank::RANK2_SKILL_POINTS_NEEDED;
    use generals_sim::eva::EvaEvent;
    let mut logic = GameLogic::new();
    super::super::super::helpers::admit_retail_science_catalog(&mut logic);
    logic.admit_retail_rank_catalog_for_test();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "Local", true));
    logic.try_eva_upgrade_complete(0);
    assert!(logic.observations.announcements.eva_upgrade_complete > 0);
    // Rank 1 → 2 at 800 skill points.
    assert!(logic.add_player_skill_points(0, RANK2_SKILL_POINTS_NEEDED));
    assert!(logic.observations.announcements.eva_general_level_up > 0);
    let p = logic.roster.players.get(&0).expect("p");
    assert_eq!(p.rank_level, 2);
    assert!(p.skill_points >= RANK2_SKILL_POINTS_NEEDED);
    assert!(p.unlocked_sciences.contains("SCIENCE_Rank2"));
    let events = logic.take_eva_requests();
    assert!(
        events.iter().any(|e| *e == EvaEvent::UpgradeComplete),
        "{events:?}"
    );
    assert!(
        events.iter().any(|e| *e == EvaEvent::GeneralLevelUp),
        "{events:?}"
    );
    // No re-level with 0 points.
    assert!(!logic.add_player_skill_points(0, 0));
}

#[test]
fn grant_science_refuses_non_grantable_and_unknown() {
    // C++ Player::grantScience refuses when ScienceStore::isScienceGrantable is false.
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::USA);
    let id = logic.get_player_by_team(Team::USA).unwrap().id;
    assert!(logic.grant_player_science(id, "SCIENCE_PaladinTank"));
    assert!(!logic.grant_player_science(id, "SCIENCE_NonGrantableTest"));
    assert!(!logic.grant_player_science(id, "SCIENCE_DoesNotExist"));
    let p = logic.get_player_mut(id).unwrap();
    assert!(p.has_unlocked_science("SCIENCE_PaladinTank"));
    assert!(!p.has_unlocked_science("SCIENCE_NonGrantableTest"));
    assert!(!p.has_unlocked_science("SCIENCE_DoesNotExist"));
    assert!(p.unlock_science("SCIENCE_NonGrantableTest"));

}

fn execute_science_grants_or_purchases(
    world: &mut GameLogic,
    kind: generals_sim::scripting::program::ScriptActionType,
    sciences: &[&str],
) {
    use generals_sim::scripting::program::{
        Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
        ScriptList,
    };

    let mut branch = OrCondition::new();
    branch.set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
    let mut script = Script::new();
    script.script_name = "AuthoredScience".into();
    script.is_one_shot = true;
    script.condition = Some(Box::new(branch));
    for science in sciences {
        let mut action = ScriptAction::new(kind);
        action
            .add_parameter(Parameter::with_string(ParameterType::Side, "Local".into()))
            .unwrap();
        action
            .add_parameter(Parameter::with_string(ParameterType::Science, (*science).into()))
            .unwrap();
        script.append_action(Box::new(action));
    }
    let mut list = ScriptList::new();
    list.append_script(Box::new(script));
    let engine = gamelogic::scripting::engine::ScriptEngine::new_in_published_world().unwrap();
    engine.set_script_list_for_player(0, Some(Box::new(list))).unwrap();
    world.update_local_script_engine_with_owner(&engine).unwrap();
}

#[test]
fn player_grant_science_script_honors_is_grantable() {
    use crate::game_logic::Team;
    let mut logic = GameLogic::new();
    // Original Science.ini: SCIENCE_PaladinTank IsGrantable = Yes, SCIENCE_Rank2 IsGrantable = No.
    super::super::super::helpers::admit_retail_science_catalog(&mut logic);
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "Local", true).with_script_identity("Local"));
    execute_science_grants_or_purchases(
        &mut logic,
        generals_sim::scripting::program::ScriptActionType::PlayerGrantScience,
        &["SCIENCE_PaladinTank", "SCIENCE_Rank2"],
    );
    let p = logic.roster.players.get(&0).expect("p");
    assert!(
        p.has_unlocked_science("SCIENCE_PaladinTank"),
        "grantable science must apply on live host"
    );
    assert!(
        !p.has_unlocked_science("SCIENCE_Rank2"),
        "PLAYER_GRANT_SCIENCE must honor IsGrantable"
    );
}

#[test]
fn player_purchase_science_script_readies_shared_special_power() {
    // C++ Player::addScience → onSpecialPowerCreation + setReadyFrame(now).
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::Team;

    let mut logic = GameLogic::new();
    super::super::super::helpers::admit_retail_science_catalog(&mut logic);
    let mut player =
        crate::game_logic::Player::new(0, Team::USA, "Local", true).with_script_identity("Local");
    player.apply_faction_intrinsic_sciences();
    // Retail Science.ini: SCIENCE_A10ThunderboltMissileStrike1 requires
    // SCIENCE_AMERICA + SCIENCE_Rank3 (Science.cpp:257-274 purchase gate
    // is fail-closed now that the retail INI loads).
    player.unlock_science("SCIENCE_AMERICA");
    player.unlock_science("SCIENCE_Rank3");
    player.science_purchase_points = 10;
    logic.add_player(player);
    execute_science_grants_or_purchases(
        &mut logic,
        generals_sim::scripting::program::ScriptActionType::PlayerPurchaseScience,
        &["SCIENCE_A10ThunderboltMissileStrike1"],
    );
    let p = logic.roster.players.get(&0).expect("p");
    assert!(
        p.has_unlocked_science("SCIENCE_A10ThunderboltMissileStrike1"),
        "PLAYER_PURCHASE_SCIENCE must insert on live host"
    );
    assert!(
        p.is_shared_special_power_ready(&SpecialPowerType::Airstrike),
        "script purchase must express sharedNSync ready-now"
    );
}

#[test]
fn gattling_building_chain_guns_keys_on_authored_weapon_not_template_name() {
    use crate::game_logic::weapon_bootstrap::ensure_host_weapon_store;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    ensure_host_weapon_store();
    let mut logic = GameLogic::new();
    for (name, weapon) in [
        ("TestGattlingCannon268", "RangerFlashBangGrenadeWeapon"),
        ("A268xAuthoredCannon", "GattlingBuildingGun"),
    ] {
        let mut tpl = ThingTemplate::new(name);
        tpl.add_kind_of(KindOf::Structure)
            .set_health(1000.0)
            .set_primary_weapon_name(weapon);
        logic.definitions.templates.insert(name.to_string(), tpl);
    }
    let foreign = logic
        .create_object("TestGattlingCannon268", Team::China, glam::Vec3::ZERO)
        .expect("foreign");
    let authored = logic
        .create_object(
            "A268xAuthoredCannon",
            Team::China,
            glam::Vec3::new(80.0, 0.0, 0.0),
        )
        .expect("authored");
    assert!(!logic.apply_gattling_chain_guns_upgrade(foreign));
    assert!(logic.apply_gattling_chain_guns_upgrade(authored));
}

#[test]
fn infantry_recrew_preserves_hacked_until_its_own_deadline() {
    use crate::fixture_content::{FixtureObject, admit_fixture_objects};
    use crate::game_logic::combat::DamageType;
    use crate::game_logic::host_usa_pilot::HostDeathType;
    use crate::game_logic::object::DamageHitContext;
    use crate::game_logic::PlayerSideRole;

    for via_enter in [false, true] {
        let mut world = GameLogic::new();
        admit_fixture_objects(
            &mut world,
            &[
                FixtureObject::new("RecrewPowerHull")
                    .kind_of("VEHICLE SELECTABLE")
                    .health(100.0)
                    .energy(20),
                FixtureObject::new("RecrewCapturingInfantry")
                    .kind_of("INFANTRY SELECTABLE")
                    .health(100.0)
                    .walker(),
            ],
        );
        let mut neutral = Player::new(0, Team::Neutral, "Neutral", false);
        neutral.map_side.role = PlayerSideRole::Neutral;
        neutral.map_side.map_player_name.clear();
        world.add_player(neutral);
        world.add_player(Player::new(1, Team::USA, "Original owner", true));
        world.add_player(Player::new(2, Team::GLA, "Claimant", true));
        world.timing.frame = 10;
        let hull = world
            .create_object_for_player("RecrewPowerHull", 1, Vec3::ZERO)
            .unwrap();
        let infantry = world
            .create_object_for_player("RecrewCapturingInfantry", 2, Vec3::X)
            .unwrap();
        assert_eq!(world.get_player(1).unwrap().power_produced, 20);
        world.apply_owned_damage(
            hull, 1.0, Some(infantry), DamageType::KillPilot, HostDeathType::Normal,
            None, &DamageHitContext::default(),
        ).unwrap();
        assert!(world.apply_owned_hacked_disabled(hull, 50));
        assert!(world.can_execute_infantry_unmanned_recrew(infantry, hull));
        if via_enter {
            assert!(world.unit_command_order_enter(infantry, hull));
            world.update_support_states(&[infantry, hull], 1.0 / 30.0).unwrap();
        } else {
            assert!(world.try_infantry_unmanned_reclaim(infantry, hull));
        }

        let crewed = world.host_object(hull).unwrap();
        assert!(!crewed.is_unmanned());
        assert!(crewed.status.disabled_hacked, "recrew through Enter={via_enter}");
        assert_eq!(crewed.status.disabled_hacked_until_frame, 50);
        assert_eq!(crewed.owner_player_id, Some(2));
        assert_eq!(world.get_player(2).unwrap().power_produced, 0);
        assert!(world.host_object(infantry).is_none_or(|object| object.status.destroyed));

        world.timing.frame = 50;
        world.expire_owned_disabled_statuses();
        assert!(!world.host_object(hull).unwrap().status.disabled_hacked);
        assert_eq!(world.get_player(2).unwrap().power_produced, 20);
    }
}
