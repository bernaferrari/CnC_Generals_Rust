use super::*;
use crate::game_logic::special_power_strikes::HostSuperweaponKind;
use crate::game_logic::{
    GameLogic, KindOf, ObjectId, Player, SpecialPowerModuleKind, SpecialPowerModuleMetadata,
    Team, ThingTemplate,
};
use generals_sim::eva::EvaEvent;

#[test]
fn campaign_ally_superweapon_is_ally_not_enemy() {
    let mut logic = GameLogic::new();
    let mut local = Player::new(0, Team::USA, "Local", true);
    let china = Player::new(1, Team::China, "China", false);
    local.set_map_relationship(1, game_engine::common::game_common::Relationship::Allies);
    logic.add_player(local);
    logic.add_player(china);

    logic.try_eva_superweapon_detected_kind(Some(1), Team::China, "nuke");

    let events = logic.take_eva_requests();
    assert!(
        events
            .iter()
            .any(|e| *e == EvaEvent::SuperweaponDetectedAllyNuke),
        "{events:?}"
    );

    let _ = logic.take_eva_requests();
    logic.try_eva_superweapon_launched_owned(
        Some(1),
        Team::China,
        HostSuperweaponKind::NuclearMissile,
    );
    let events = logic.take_eva_requests();
    assert!(
        events
            .iter()
            .any(|e| *e == EvaEvent::SuperweaponLaunchedAllyNuke),
        "{events:?}"
    );

    let _ = logic.take_eva_requests();
    logic.try_eva_superweapon_ready_for_player(1, "ChinaNuclearMissileLauncher");
    let events = logic.take_eva_requests();
    assert!(
        events
            .iter()
            .any(|e| *e == EvaEvent::SuperweaponReadyAllyNuke),
        "{events:?}"
    );
}

#[test]
fn same_faction_other_player_superweapon_is_ally_not_own() {
    let mut logic = GameLogic::new();
    let mut local = Player::new(0, Team::USA, "Local", true);
    let mut ally = Player::new(1, Team::USA, "Ally", false);
    local.alliance_team = 1;
    ally.alliance_team = 1;
    logic.add_player(local);
    logic.add_player(ally);

    logic.try_eva_superweapon_detected_kind(Some(1), Team::USA, "particle");

    let events = logic.take_eva_requests();
    assert!(
        events
            .iter()
            .any(|e| *e == EvaEvent::SuperweaponDetectedAllyParticleCannon),
        "{events:?}"
    );
    assert!(
        !events
            .iter()
            .any(|e| *e == EvaEvent::SuperweaponDetectedOwnParticleCannon),
        "{events:?}"
    );
}

#[test]
fn same_faction_ally_beacon_detected() {
    let mut logic = GameLogic::new();
    let mut local = Player::new(0, Team::USA, "Local", true);
    let mut ally = Player::new(1, Team::USA, "Ally", false);
    local.alliance_team = 1;
    ally.alliance_team = 1;
    logic.add_player(local);
    logic.add_player(ally);
    logic.try_eva_beacon_detected(1);
    assert!(logic.mission.alerts.eva_beacon_detected > 0);
    let events = logic.take_eva_requests();
    assert!(
        events.iter().any(|e| *e == EvaEvent::BeaconDetected),
        "{events:?}"
    );
}

#[test]
fn campaign_ally_hero_detection_skipped() {
    let mut logic = GameLogic::new();
    let mut local = Player::new(0, Team::USA, "Local", true);
    let china = Player::new(1, Team::China, "China", false);
    local.set_map_relationship(1, game_engine::common::game_common::Relationship::Allies);
    logic.add_player(local);
    logic.add_player(china);
    let mut lotus = ThingTemplate::new("ChinaInfantryBlackLotus");
    lotus.capture.power = crate::game_logic::CapturePowerKind::BlackLotus;
    lotus
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Hero)
        .set_health(100.0);
    logic
        .definitions.templates
        .insert("ChinaInfantryBlackLotus".into(), lotus);
    let id = logic
        .create_object_for_player("ChinaInfantryBlackLotus", 1, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("ally lotus");
    logic.try_eva_hero_detected(id);
    assert!(logic.observations.announcements.eva_hero_detected == 0);
}

#[test]
fn fire_stealth_discover_skips_hero_eva_when_detector_not_local() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "Local", true));
    logic.add_player(Player::new(1, Team::China, "China", false));
    logic.add_player(Player::new(2, Team::GLA, "GLA", false));
    let mut lotus = ThingTemplate::new("ChinaInfantryBlackLotus");
    lotus.capture.power = crate::game_logic::CapturePowerKind::BlackLotus;
    lotus
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Hero)
        .set_health(100.0);
    logic
        .definitions.templates
        .insert("ChinaInfantryBlackLotus".into(), lotus);
    let mut det_t = ThingTemplate::new("GLAVehicleRadarVan");
    det_t.add_kind_of(KindOf::Vehicle).set_health(200.0);
    logic.definitions.templates.insert("GLAVehicleRadarVan".into(), det_t);
    let hero = logic
        .create_object_for_player("ChinaInfantryBlackLotus", 1, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("lotus");
    let det = logic
        .create_object_for_player("GLAVehicleRadarVan", 2, glam::Vec3::new(5.0, 0.0, 0.0))
        .expect("ai detector");
    logic.fire_stealth_discover_feedback(hero, &[det]);
    assert!(
        logic.observations.announcements.eva_hero_detected == 0,
        "AI detector revealing an enemy hero must not announce to local"
    );
}

#[test]
fn fire_stealth_discover_enemy_hero_eva_throttled_by_try_event() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "Local", true));
    logic.add_player(Player::new(1, Team::China, "China", false));
    let mut lotus = ThingTemplate::new("ChinaInfantryBlackLotus");
    lotus.capture.power = crate::game_logic::CapturePowerKind::BlackLotus;
    // StealthUpdate EnemyDetectionEvaEvent: the EVA name comes from the
    // admitted module (StealthUpdate.cpp), never the template name.
    lotus.stealth.stealth_enemy_detection_eva = Some("EnemyBlackLotusDetected".into());
    lotus
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Hero)
        .set_health(100.0);
    logic
        .definitions.templates
        .insert("ChinaInfantryBlackLotus".into(), lotus);
    let mut det_t = ThingTemplate::new("AmericaVehicleHumvee");
    det_t.add_kind_of(KindOf::Vehicle).set_health(200.0);
    logic.definitions.templates.insert("AmericaVehicleHumvee".into(), det_t);
    let hero_a = logic
        .create_object_for_player("ChinaInfantryBlackLotus", 1, glam::Vec3::new(0.0, 0.0, 0.0))
        .expect("lotus a");
    let hero_b = logic
        .create_object_for_player(
            "ChinaInfantryBlackLotus",
            1,
            glam::Vec3::new(40.0, 0.0, 0.0),
        )
        .expect("lotus b");
    let det = logic
        .create_object_for_player("AmericaVehicleHumvee", 0, glam::Vec3::new(5.0, 0.0, 0.0))
        .expect("local detector");
    logic.fire_stealth_discover_feedback(hero_a, &[det]);
    assert!(logic.observations.announcements.eva_hero_detected > 0);
    // The admitted StealthUpdate EnemyDetectionEvaEvent is an authored name,
    // so it is delivered as a named operation, not a typed EvaEvent request.
    let events = logic.feedback.eva_announcements.take_delivery().operations;
    assert!(
        events.iter().any(|e| *e
            == crate::game_logic::host_eva_log::EvaOperation::RequestNamed(
                "EnemyBlackLotusDetected".into()
            )),
        "{events:?}"
    );
    let before = logic.observations.announcements.eva_hero_detected;
    logic.fire_stealth_discover_feedback(hero_b, &[det]);
    assert_eq!(
        logic.observations.announcements.eva_hero_detected, before,
        "second hero in one scan must be throttled by Radar tryEvent"
    );
}

fn particle_cannon_module(required_science: Option<&str>) -> SpecialPowerModuleMetadata {
    SpecialPowerModuleMetadata {
        source_index: 0,
        module_tag: Some("ModuleTag_ParticleCannon".into()),
        module_kind: SpecialPowerModuleKind::OclSpecialPower,
        special_power_template: "SuperweaponParticleCannon".into(),
        special_power_template_id: 1,
        command_power: Some(crate::command_system::SpecialPowerType::ParticleCannon),
        reload_time_frames: 300,
        required_science: required_science.map(str::to_string),
        public_timer: true,
        shared_n_sync: false,
        shortcut_power: false,
        update_module_starts_attack: false,
        starts_paused: false,
        scripted_special_power_only: false,
        cash_bounty: None,
        reference_object: None,
    }
}

fn spawn_local_particle_cannon(
    logic: &mut GameLogic,
    required_science: Option<&str>,
) -> ObjectId {
    if !logic.roster.players.contains_key(&0) {
        logic.add_player(Player::new(0, Team::USA, "Local", true));
    }
    let mut template = ThingTemplate::new("AmericaParticleUplinkCannon");
    template
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSSuperweapon)
        .set_health(4000.0);
    template
        .powers.special_power_modules
        .push(particle_cannon_module(required_science));
    logic
        .definitions.templates
        .insert("AmericaParticleUplinkCannon".into(), template);
    let id = logic
        .create_object_for_player("AmericaParticleUplinkCannon", 0, glam::Vec3::ZERO)
        .expect("puc");
    if let Some(obj) = logic.host_object_mut(id) {
        obj.template_mut().powers.special_power_modules.clear();
        obj.template_mut()
            .powers.special_power_modules
            .push(particle_cannon_module(required_science));
    }
    logic.clear_eva_science_hidden_latch(id);
    id
}

#[test]
fn superweapon_ready_skips_hidden_by_script_timer() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "Local", true));
    logic.hide_script_superweapon_object_for_test(ObjectId(1));
    logic.try_eva_superweapon_ready(ObjectId(1), Team::USA, "AmericaParticleUplinkCannon");
    assert!(
        logic.observations.announcements.eva_superweapon_ready == 0,
        "hideObjectSuperweaponDisplayByScript must skip SuperweaponReady EVA"
    );
}

#[test]
fn superweapon_ready_ignores_global_display_hide() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "Local", true));
    let source_id = spawn_local_particle_cannon(&mut logic, None);
    assert!(logic.is_object_locally_controlled(source_id));
    logic.set_script_superweapon_display_enabled_for_test(false);
    logic.try_eva_superweapon_ready(source_id, Team::USA, "AmericaParticleUplinkCannon");
    assert!(
        logic.observations.announcements.eva_superweapon_ready > 0,
        "global m_superweaponHiddenByScript is draw-only"
    );
    let events = logic.take_eva_requests();
    assert!(
        events
            .iter()
            .any(|e| *e == EvaEvent::SuperweaponReadyOwnParticleCannon),
        "{events:?}"
    );
}

#[test]
fn superweapon_ready_skips_hidden_by_science_and_never_clears() {
    let mut logic = GameLogic::new();
    let id = spawn_local_particle_cannon(&mut logic, Some("SCIENCE_ParticleCannonTest"));
    logic.on_structure_superweapon_creation(id);
    assert!(
        logic.eva_science_hidden_latched(id),
        "creation without RequiredScience must latch hiddenByScience"
    );
    assert!(logic
        .roster.players
        .get_mut(&0)
        .unwrap()
        .unlock_science("SCIENCE_ParticleCannonTest"));
    let _ = logic.take_eva_requests();
    logic.try_eva_superweapon_ready_for_source(id);
    assert!(
        logic.observations.announcements.eva_superweapon_ready == 0,
        "m_hiddenByScience never clears after later science grant"
    );
}

#[test]
fn superweapon_ready_announces_when_science_owned_at_creation() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "Local", true));
    assert!(logic
        .roster.players
        .get_mut(&0)
        .unwrap()
        .unlock_science("SCIENCE_ParticleCannonTest"));
    let id = spawn_local_particle_cannon(&mut logic, Some("SCIENCE_ParticleCannonTest"));
    logic.on_structure_superweapon_creation(id);
    let _ = logic.take_eva_requests();
    logic.try_eva_superweapon_ready_for_source(id);
    assert!(logic.observations.announcements.eva_superweapon_ready > 0);
    let events = logic.take_eva_requests();
    assert!(
        events
            .iter()
            .any(|e| *e == EvaEvent::SuperweaponReadyOwnParticleCannon),
        "{events:?}"
    );
}

#[test]
fn superweapon_ready_resumes_after_script_show() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "Local", true));
    logic.hide_script_superweapon_object_for_test(ObjectId(1));
    logic.try_eva_superweapon_ready(ObjectId(1), Team::USA, "AmericaParticleUplinkCannon");
    assert!(logic.observations.announcements.eva_superweapon_ready == 0);
    logic.restore_script_superweapon_hidden_objects([]);
    logic.try_eva_superweapon_ready(ObjectId(1), Team::USA, "AmericaParticleUplinkCannon");
    assert!(logic.observations.announcements.eva_superweapon_ready > 0);
}

#[test]
fn superweapon_ready_for_player_skips_when_all_sources_hidden() {
    let mut logic = GameLogic::new();
    let id = spawn_local_particle_cannon(&mut logic, None);
    logic.hide_script_superweapon_object_for_test(id);
    logic.try_eva_superweapon_ready_for_player(0, "AmericaParticleUplinkCannon");
    assert!(
        logic.observations.announcements.eva_superweapon_ready == 0,
        "shared-timer ready must skip when every matching object is hidden"
    );
}

#[test]
fn superweapon_ready_suppressed_while_under_construction_then_announces_on_completion() {
    let mut logic = GameLogic::new();
    let id = spawn_local_particle_cannon(&mut logic, None);
    {
        let obj = logic.objects.get_mut(&id).unwrap();
        obj.status.under_construction = true;
        obj.abilities.special_powers.authored_special_power_timers.clear();
        obj.abilities.special_powers.authored_special_power_timers.insert(0, (0.05, 0));
        obj.abilities.special_powers.cooldowns.clear();
        obj.refresh_special_power_aggregate_cooldown();
        assert!(!obj.abilities.powers.special_power_ready);
    }
    let _ = logic.take_eva_requests();
    // Cooldown expires while still under construction: must NOT announce.
    logic.update_construction(&[id], 0.1).unwrap();
    assert_eq!(
        logic.observations.announcements.eva_superweapon_ready, 0,
        "C++ InGameUI.cpp:3535 suppresses ready EVA while UNDER_CONSTRUCTION"
    );
    assert!(logic.objects.get(&id).unwrap().abilities.powers.special_power_ready);
    // Construction completes: next tick must announce once, not lose the edge.
    logic.objects.get_mut(&id).unwrap().status.under_construction = false;
    logic.update_construction(&[id], 0.1).unwrap();
    assert_eq!(
        logic.observations.announcements.eva_superweapon_ready, 1,
        "ready EVA must fire once after construction finishes"
    );
    let events = logic.take_eva_requests();
    assert!(
        events
            .iter()
            .any(|e| *e == EvaEvent::SuperweaponReadyOwnParticleCannon),
        "{events:?}"
    );
    // Subsequent ticks must not re-announce while still ready.
    logic.update_construction(&[id], 0.1).unwrap();
    assert_eq!(logic.observations.announcements.eva_superweapon_ready, 1);
}

#[test]
fn multi_superweapon_object_announces_each_module_independently_on_its_own_timer() {
    let mut logic = GameLogic::new();
    let id = spawn_local_particle_cannon(&mut logic, None);
    {
        let obj = logic.host_object_mut(id).unwrap();
        let mut nuke_module = particle_cannon_module(None);
        nuke_module.source_index = 1;
        nuke_module.special_power_template = "SuperweaponNeutronMissile".into();
        nuke_module.command_power =
            Some(crate::command_system::SpecialPowerType::NuclearMissile);
        obj.template_mut().powers.special_power_modules.push(nuke_module);
        obj.abilities.special_powers.authored_special_power_timers.clear();
        // Module 0 (ParticleCannon) ready in 0.05s; Module 1 (NuclearMissile) ready in 0.25s.
        obj.abilities.special_powers.authored_special_power_timers.insert(0, (0.05, 0));
        obj.abilities.special_powers.authored_special_power_timers.insert(1, (0.25, 0));
        obj.refresh_special_power_aggregate_cooldown();
        assert!(!obj.abilities.powers.special_power_ready);
    }
    let _ = logic.take_eva_requests();

    // Tick 1 (0.10s): ParticleCannon becomes ready while NuclearMissile still has 0.15s left.
    // C++ InGameUI.cpp:3503-3617 announces ParticleCannon immediately without waiting for module 1.
    logic.update_construction(&[id], 0.1).unwrap();
    assert!(
        !logic.objects.get(&id).unwrap().abilities.powers.special_power_ready,
        "aggregate readiness is still false while module 1 is reloading"
    );
    assert_eq!(logic.observations.announcements.eva_superweapon_ready, 1);
    assert_eq!(
        logic.take_eva_requests(),
        vec![EvaEvent::SuperweaponReadyOwnParticleCannon]
    );

    // Tick 2 (0.10s): ParticleCannon stays latched, NuclearMissile still has 0.05s left.
    logic.update_construction(&[id], 0.1).unwrap();
    assert_eq!(logic.observations.announcements.eva_superweapon_ready, 1);
    assert!(logic.take_eva_requests().is_empty());

    // Tick 3 (0.10s): NuclearMissile becomes ready and announces its own family!
    logic.update_construction(&[id], 0.1).unwrap();
    assert_eq!(logic.observations.announcements.eva_superweapon_ready, 2);
    assert_eq!(
        logic.take_eva_requests(),
        vec![EvaEvent::SuperweaponReadyOwnNuke]
    );

    // Re-arm only ParticleCannon: latch resets for module 0 only, then re-announces once ready.
    logic
        .objects
        .get_mut(&id)
        .unwrap()
        .abilities.special_powers.authored_special_power_timers
        .insert(0, (0.05, 0));
    logic.update_construction(&[id], 0.02).unwrap();
    assert!(logic.take_eva_requests().is_empty());
    logic.update_construction(&[id], 0.05).unwrap();
    assert_eq!(logic.observations.announcements.eva_superweapon_ready, 3);
    assert_eq!(
        logic.take_eva_requests(),
        vec![EvaEvent::SuperweaponReadyOwnParticleCannon]
    );
}

#[test]
fn baikonur_rocket_does_not_announce_nuke_ready_or_launched_eva() {
    let mut logic = GameLogic::new();
    let mut player = Player::new(0, Team::China, "Local", true);
    player.reset_shared_special_power_timer(
        &crate::command_system::SpecialPowerType::BaikonurRocket,
        0.05,
    );
    logic.add_player(player);
    let _ = logic.take_eva_requests();
    logic.tick_shared_special_power_timers(0.1);
    assert_eq!(
        logic.observations.announcements.eva_superweapon_ready, 0,
        "BaikonurRocket must not fire NuclearMissile ready EVA"
    );
    assert!(
        GameLogic::classify_superweapon_eva_power(
            &crate::command_system::SpecialPowerType::BaikonurRocket
        )
        .is_none(),
        "C++ SpecialPowerModule.cpp:545 excludes SPECIAL_LAUNCH_BAIKONUR_ROCKET from nuke EVA"
    );
}
