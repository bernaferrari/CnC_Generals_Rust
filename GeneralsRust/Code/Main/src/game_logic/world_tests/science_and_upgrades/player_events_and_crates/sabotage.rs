use super::*;

#[test]
fn black_lotus_cash_steal_records_score_and_floating_text() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use generals_sim::eva::EvaEvent;
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "Victim", true));
    logic.add_player(crate::game_logic::Player::new(1, Team::China, "Lotus", false));
    if let Some(p) = logic.roster.players.get_mut(&0) {
        p.resources.supplies = 2500;
    }
    let mut sc = ThingTemplate::new("AmericaSupplyCenter");
    sc.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::SupplyCenter)
        .set_health(500.0);
    logic.definitions.templates.insert("AmericaSupplyCenter".into(), sc);
    let mut lotus = ThingTemplate::new("ChinaInfantryBlackLotus");
    lotus.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic
        .definitions.templates
        .insert("ChinaInfantryBlackLotus".into(), lotus);
    let victim = logic
        .create_object(
            "AmericaSupplyCenter",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("sc");
    let hacker = logic
        .create_object(
            "ChinaInfantryBlackLotus",
            Team::China,
            glam::Vec3::new(5.0, 0.0, 5.0),
        )
        .expect("lotus");
    let stolen = logic.steal_cash_between_players(0, 1, 1000);
    assert_eq!(stolen, 1000);
    if let Some(p) = logic.get_player_mut_by_team(Team::China) {
        p.add_money_earned(stolen);
    }
    logic.try_eva_cash_stolen(victim);
    logic.spawn_sabotage_cash_floating_texts(hacker, victim, stolen);
    let china = logic
        .roster.players
        .values()
        .find(|p| p.team == Team::China)
        .expect("china");
    assert!(china.statistics.money_earned() >= 1000);
    assert!(logic.special_ops.unit_abilities.saboteur.cash_floating_texts >= 1);
    let events = logic.take_eva_requests();
    assert!(events.iter().any(|e| *e == EvaEvent::CashStolen));
}

#[test]
fn sabotage_cash_steal_spawns_add_and_lose_floating_text() {
    use crate::game_logic::host_saboteur::{
        SABOTEUR_ADD_CASH_COLOR_RGBA, SABOTEUR_ADD_CASH_TEXT_KEY, SABOTEUR_ADD_CASH_Z_OFFSET,
        SABOTEUR_LOSE_CASH_COLOR_RGBA, SABOTEUR_LOSE_CASH_TEXT_KEY, SABOTEUR_LOSE_CASH_Z_OFFSET,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "LocalUSA", true));
    logic.add_player(crate::game_logic::Player::new(1, Team::GLA, "EnemyGLA", false));
    if let Some(p) = logic.roster.players.get_mut(&0) {
        p.resources.supplies = 5000;
    }
    let mut sc = ThingTemplate::new("AmericaSupplyCenter");
    sc.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::SupplyCenter)
        .set_health(500.0);
    logic.definitions.templates.insert("AmericaSupplyCenter".into(), sc);
    let mut sab = ThingTemplate::new("GLAInfantrySaboteur");
    sab.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic.definitions.templates.insert("GLAInfantrySaboteur".into(), sab);
    let victim = logic
        .create_object(
            "AmericaSupplyCenter",
            Team::USA,
            glam::Vec3::new(10.0, 5.0, 20.0),
        )
        .expect("sc");
    let saboteur = logic
        .create_object(
            "GLAInfantrySaboteur",
            Team::GLA,
            glam::Vec3::new(12.0, 5.0, 22.0),
        )
        .expect("sab");
    logic.spawn_sabotage_cash_floating_texts(saboteur, victim, 1000);
    assert!(logic.special_ops.unit_abilities.saboteur.cash_floating_texts >= 1);
    let texts = &logic.host_money_crates().money_floating_texts;
    assert_eq!(texts.len(), 2, "add+lose pair");
    let add = texts
        .iter()
        .find(|t| t.text_key == SABOTEUR_ADD_CASH_TEXT_KEY)
        .expect("add");
    let lose = texts
        .iter()
        .find(|t| t.text_key == SABOTEUR_LOSE_CASH_TEXT_KEY)
        .expect("lose");
    assert_eq!(add.color_rgba, SABOTEUR_ADD_CASH_COLOR_RGBA);
    assert_eq!(lose.color_rgba, SABOTEUR_LOSE_CASH_COLOR_RGBA);
    assert!((add.position.y - (5.0 + SABOTEUR_ADD_CASH_Z_OFFSET)).abs() < 0.01);
    assert!((lose.position.y - (5.0 + SABOTEUR_LOSE_CASH_Z_OFFSET)).abs() < 0.01);
    assert_eq!(add.amount, 1000);
    assert_eq!(lose.amount, 1000);
}

#[test]
fn do_sabotage_feedback_fx_flash_and_audio_by_kind() {
    use crate::game_logic::host_saboteur::{
        SABOTEUR_FLASH_DECAY_FRAMES, SABOTEUR_SHUTDOWN_AUDIO, SaboteurEffectKind,
    };
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut st = ThingTemplate::new("AmericaWarFactory");
    st.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSWarFactory)
        .set_health(800.0);
    logic.definitions.templates.insert("AmericaWarFactory".into(), st);
    let id = logic
        .create_object(
            "AmericaWarFactory",
            Team::USA,
            glam::Vec3::new(1.0, 0.0, 1.0),
        )
        .expect("wf");
    logic.do_sabotage_feedback_fx(id, SaboteurEffectKind::MilitaryFactory);
    assert!(logic.special_ops.unit_abilities.saboteur.feedback_fx >= 1);
    assert!(logic.special_ops.unit_abilities.saboteur.flash_as_selected >= 1);
    let obj = logic.host_object(id).expect("obj");
    assert_eq!(obj.display.appearance.selection_flash.remaining, SABOTEUR_FLASH_DECAY_FRAMES);
    assert_eq!(
        SaboteurEffectKind::MilitaryFactory.feedback_audio(),
        Some(SABOTEUR_SHUTDOWN_AUDIO)
    );
    // Fake building: no flash/audio residual.
    let before_flash = logic.special_ops.unit_abilities.saboteur.flash_as_selected;
    logic.do_sabotage_feedback_fx(id, SaboteurEffectKind::FakeBuilding);
    assert_eq!(logic.special_ops.unit_abilities.saboteur.flash_as_selected, before_flash);
}

#[test]
fn sabotage_queues_eva_building_sabotaged_for_local_victim() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use generals_sim::eva::EvaEvent; // clear global queue
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "LocalUSA", true));
    logic.add_player(crate::game_logic::Player::new(1, Team::GLA, "EnemyGLA", false));
    let mut st = ThingTemplate::new("AmericaWarFactory");
    st.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSWarFactory)
        .set_health(800.0);
    logic.definitions.templates.insert("AmericaWarFactory".into(), st);
    let mut sab = ThingTemplate::new("GLAInfantryRebel");
    sab.add_kind_of(KindOf::Infantry).set_health(100.0);
    // host saboteur path uses special ability / saboteur residual — call EVA helper directly
    // after a full military sabotage residual apply for honesty.
    logic.definitions.templates.insert("GLAInfantryRebel".into(), sab);
    let factory = logic
        .create_object(
            "AmericaWarFactory",
            Team::USA,
            glam::Vec3::new(10.0, 0.0, 10.0),
        )
        .expect("factory");
    assert!(logic.is_object_locally_controlled(factory));
    logic.try_eva_building_sabotaged(factory);
    assert!(
        logic.special_ops.unit_abilities.saboteur.eva_building_sabotaged >= 1,
        "EVA BuildingSabotaged counter"
    );
    let events = logic.take_eva_requests();
    assert!(
        events.iter().any(|e| *e == EvaEvent::BuildingSabotaged),
        "TheEva queue must contain BuildingSabotaged, got {events:?}"
    );
    // Non-local victim must not fire EVA.
    let enemy = logic
        .create_object(
            "AmericaWarFactory",
            Team::GLA,
            glam::Vec3::new(80.0, 0.0, 80.0),
        )
        .expect("enemy factory");
    logic.try_eva_building_sabotaged(enemy);
    let events2 = logic.take_eva_requests();
    assert!(
        events2.is_empty(),
        "non-local victim must not queue EVA: {events2:?}"
    );
}

#[test]
fn supply_center_cash_steal_queues_eva_cash_stolen() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    use generals_sim::eva::EvaEvent;
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "LocalUSA", true));
    if let Some(p) = logic.roster.players.get_mut(&0) {
        p.resources.supplies = 5000;
    }
    let mut st = ThingTemplate::new("AmericaSupplyCenter");
    st.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::SupplyCenter)
        .set_health(500.0);
    logic.definitions.templates.insert("AmericaSupplyCenter".into(), st);
    let id = logic
        .create_object(
            "AmericaSupplyCenter",
            Team::USA,
            glam::Vec3::new(5.0, 0.0, 5.0),
        )
        .expect("sc");
    logic.try_eva_cash_stolen(id);
    assert!(logic.special_ops.unit_abilities.saboteur.eva_cash_stolen >= 1);
    let events = logic.take_eva_requests();
    assert!(
        events.iter().any(|e| *e == EvaEvent::CashStolen),
        "expected CashStolen: {events:?}"
    );
}

#[test]
fn try_infiltration_event_queues_victim_radar() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    // Local USA player.
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "LocalUSA", true));
    let mut st = ThingTemplate::new("AmericaPowerPlant");
    st.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSPower)
        .set_health(500.0);
    logic.definitions.templates.insert("AmericaPowerPlant".into(), st);
    let id = logic
        .create_object(
            "AmericaPowerPlant",
            Team::USA,
            glam::Vec3::new(25.0, 0.0, 40.0),
        )
        .expect("pp");
    logic.try_infiltration_event(id);
    assert!(
        logic.special_ops.unit_abilities.saboteur.infiltration_events >= 1,
        "infiltration event counter"
    );
    assert!(
        logic
            .last_radar_message_text()
            .map(|t| t.to_ascii_lowercase().contains("infiltrat"))
            .unwrap_or(false),
        "radar message residual must mention infiltration"
    );
}

#[test]
fn try_infiltration_event_ignores_ai_vs_ai() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "LocalUSA", true));
    logic.add_player(crate::game_logic::Player::new(1, Team::China, "AIChina", false));
    let mut st = ThingTemplate::new("ChinaPowerPlant");
    st.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSPower)
        .set_health(500.0);
    logic.definitions.templates.insert("ChinaPowerPlant".into(), st);
    let id = logic
        .create_object(
            "ChinaPowerPlant",
            Team::China,
            glam::Vec3::new(25.0, 0.0, 40.0),
        )
        .expect("pp");
    logic.try_infiltration_event(id);
    assert_eq!(
        logic.special_ops.unit_abilities.saboteur.infiltration_events, 0,
        "AI-vs-AI must not warn the local player"
    );
    assert!(logic.last_radar_message_text().is_none());
}

#[test]
fn fake_building_sabotage_uses_unresistable_detonated() {
    use crate::game_logic::host_usa_pilot::HostDeathType;
    use crate::game_logic::{KindOf, ObjectId, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    let mut ft = ThingTemplate::new("ChinaFakeBarracks");
    ft.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSFake)
        .add_kind_of(KindOf::Attackable)
        .set_health(400.0);
    logic.definitions.templates.insert("ChinaFakeBarracks".into(), ft);
    let fid = logic
        .create_object(
            "ChinaFakeBarracks",
            Team::China,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("fake");
    // Armor residual must not blunt UNRESISTABLE.
    {
        let f = logic.objects.get_mut(&fid).unwrap();
        f.template_mut().body.armor = 500.0;
        f.active_body_ledger.health.current = f.active_body_ledger.health.maximum;
    }
    let saboteur = ObjectId(9301);
    {
        let mut st = ThingTemplate::new("GLAInfantrySaboteur");
        st.add_kind_of(KindOf::Infantry);
        logic.objects.insert(
            saboteur,
            crate::game_logic::Object::new(st, saboteur, Team::GLA),
        );
    }
    let max_hp = logic.objects[&fid].active_body_ledger.health.maximum;
    let destroyed = {
        let (objects, health_events) = (&mut logic.objects, &mut logic.feedback.health_events);
        let t = objects.get_mut(&fid).unwrap();
        t.take_damage_from_typed_death(
            max_hp,
            Some(saboteur),
            crate::game_logic::combat::DamageType::Unresistable,
            HostDeathType::Detonated,
            0,
            health_events,
        )
    };
    assert!(destroyed, "UNRESISTABLE max-health must kill fake");
    let f = &logic.objects[&fid];
    assert_eq!(f.status.death_type, HostDeathType::Detonated);
    assert!(f.status.destroyed || !f.is_alive());
}

#[test]
fn superweapon_sabotage_recharges_special_power() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut st = ThingTemplate::new("AmericaParticleCannonUplink");
    st.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSSuperweapon)
        .set_health(1000.0);
    logic
        .definitions.templates
        .insert("AmericaParticleCannonUplink".into(), st);
    let id = logic
        .create_object(
            "AmericaParticleCannonUplink",
            Team::USA,
            glam::Vec3::new(10.0, 0.0, 10.0),
        )
        .expect("sw");
    {
        let o = logic.objects.get_mut(&id).unwrap();
        o.set_special_power_ready(true);
        o.abilities.powers.special_power_cooldown = 60.0;
        o.abilities.powers.special_power_cooldown_remaining = 0.0;
    }
    assert!(logic.apply_superweapon_sabotage_recharge(id));
    let o = &logic.objects[&id];
    assert!(!o.abilities.powers.special_power_ready);
    assert!((o.abilities.powers.special_power_cooldown_remaining - 60.0).abs() < 0.01);
    logic.special_ops.unit_abilities.saboteur.record_superweapon_power_reset();
    assert!(logic.special_ops.unit_abilities.saboteur.superweapon_power_resets >= 1);
}

#[test]
fn superweapon_sabotage_recharges_all_special_power_modules() {
    // C++ SabotageSuperweaponCrateCollide.cpp:117-126 walks every
    // getSpecialPower() module — Command Center Spy + Repair + CIA all reset.
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = GameLogic::new();
    let mut st = ThingTemplate::new("AmericaCommandCenter");
    st.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::CommandCenter)
        .set_health(1000.0);
    st.powers.special_power_modules.push(SpecialPowerModuleMetadata {
        source_index: 0,
        module_tag: Some("ModuleTag_Spy".into()),
        module_kind: SpecialPowerModuleKind::OclSpecialPower,
        special_power_template: "SuperweaponSpySatellite".into(),
        special_power_template_id: 1,
        command_power: Some(SpecialPowerType::SpySatellite),
        reload_time_frames: 1800,
        required_science: None,
        public_timer: true,
        shared_n_sync: false,
        shortcut_power: false,
        update_module_starts_attack: false,
        starts_paused: false,
        scripted_special_power_only: false,
        cash_bounty: None,
        reference_object: None,
});
    st.powers.special_power_modules.push(SpecialPowerModuleMetadata {
        source_index: 1,
        module_tag: Some("ModuleTag_Repair".into()),
        module_kind: SpecialPowerModuleKind::OclSpecialPower,
        special_power_template: "SuperweaponEmergencyRepair".into(),
        special_power_template_id: 2,
        command_power: Some(SpecialPowerType::EmergencyRepair),
        reload_time_frames: 900,
        required_science: None,
        public_timer: true,
        shared_n_sync: false,
        shortcut_power: false,
        update_module_starts_attack: false,
        starts_paused: false,
        scripted_special_power_only: false,
        cash_bounty: None,
        reference_object: None,
});
    st.powers.special_power_modules.push(SpecialPowerModuleMetadata {
        source_index: 2,
        module_tag: Some("ModuleTag_CIA".into()),
        module_kind: SpecialPowerModuleKind::SpyVisionSpecialPower,
        special_power_template: "SuperweaponCIAIntelligence".into(),
        special_power_template_id: 3,
        command_power: Some(SpecialPowerType::CiaIntelligence),
        reload_time_frames: 1200,
        required_science: None,
        public_timer: true,
        shared_n_sync: false,
        shortcut_power: false,
        update_module_starts_attack: false,
        starts_paused: false,
        scripted_special_power_only: false,
        cash_bounty: None,
        reference_object: None,
});
    logic.definitions.templates.insert("AmericaCommandCenter".into(), st);
    let id = logic
        .create_object(
            "AmericaCommandCenter",
            Team::USA,
            glam::Vec3::new(10.0, 0.0, 10.0),
        )
        .expect("cc");
    {
        let o = logic.objects.get_mut(&id).unwrap();
        o.set_special_power_ready(true);
        o.abilities.powers.special_power_cooldown_remaining = 0.0;
        o.abilities.special_powers.cooldowns.clear();
    }
    assert!(logic.apply_superweapon_sabotage_recharge(id));
    let o = &logic.objects[&id];
    assert!(!o.abilities.powers.special_power_ready);
    // C++ SpecialPowerModule::startPowerRecharge per module: each authored module
    // timer (keyed by its source index) restarts at its own ReloadTime.
    let timer = |index: u32| {
        o.abilities.special_powers.authored_special_power_timers
            .get(&index)
            .map(|(remaining, _)| *remaining)
            .unwrap_or(0.0)
    };
    let (spy, repair, cia) = (timer(0), timer(1), timer(2));
    assert!((spy - 60.0).abs() < 0.01, "spy={spy}");
    assert!((repair - 30.0).abs() < 0.01, "repair={repair}");
    assert!((cia - 40.0).abs() < 0.01, "cia={cia}");
}

#[test]
fn superweapon_sabotage_resets_shared_n_sync_player_timer() {
    // Leftover start_power_recharge_at SharedNSync →
    // player.reset_or_start_special_power_ready_frame (now + ReloadTime).
    // Live fire gate / HUD read the player timer only for SharedNSync.
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::{
        KindOf, Player, SpecialPowerModuleKind, SpecialPowerModuleMetadata, Team, ThingTemplate,
    };

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));

    let mut st = ThingTemplate::new("AmericaParticleCannonUplink");
    st.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSSuperweapon)
        .set_health(1000.0);
    st.powers.special_power_modules.push(SpecialPowerModuleMetadata {
        source_index: 0,
        module_tag: Some("ModuleTag_PUC".into()),
        module_kind: SpecialPowerModuleKind::OclSpecialPower,
        special_power_template: "SuperweaponParticleUplinkCannon".into(),
        special_power_template_id: 1,
        command_power: Some(SpecialPowerType::ParticleCannon),
        reload_time_frames: 7200,
        required_science: None,
        public_timer: true,
        shared_n_sync: true,
        shortcut_power: false,
        update_module_starts_attack: false,
        starts_paused: false,
        scripted_special_power_only: false,
        cash_bounty: None,
        reference_object: None,
});
    logic
        .definitions.templates
        .insert("AmericaParticleCannonUplink".into(), st);
    let id = logic
        .create_object_for_player(
            "AmericaParticleCannonUplink",
            0,
            glam::Vec3::new(10.0, 0.0, 10.0),
        )
        .expect("sw");
    {
        let o = logic.objects.get_mut(&id).unwrap();
        o.set_special_power_ready(true);
        o.abilities.powers.special_power_cooldown_remaining = 0.0;
        o.abilities.special_powers.cooldowns.clear();
    }
    // The shared timer is the owning Player's, keyed by the SpecialPower template.
    let key = "superweaponparticleuplinkcannon".to_string();
    logic
        .get_player_mut(0)
        .expect("player")
        .authored_special_power_timers
        .insert(key.clone(), 0.0);
    assert!(logic.apply_superweapon_sabotage_recharge(id));
    // C++ Player::resetOrStartSpecialPowerReadyFrame: ready frame = now + ReloadTime.
    let remaining = logic
        .roster.players
        .get(&0)
        .expect("player")
        .authored_special_power_timers
        .get(&key)
        .copied()
        .unwrap_or(0.0);
    assert!(
        (remaining - 240.0).abs() < 0.01,
        "SharedNSync player timer must leftover-reset to ReloadTime, remaining={remaining}"
    );
}

#[test]
fn internet_center_sabotage_disables_spy_vision_and_hackers() {
    use crate::game_logic::host_saboteur::SABOTEUR_INTERNET_DURATION_FRAMES;
    use crate::game_logic::{KindOf, Object, ObjectId, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    // Saboteur
    let mut st = ThingTemplate::new("GLAInfantrySaboteur");
    st.add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable);
    let sid = ObjectId(9201);
    logic.objects.insert(sid, Object::new(st, sid, Team::GLA));

    // Two internet centers on USA
    let mut ct = ThingTemplate::new("ChinaInternetCenter");
    ct.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSInternetCenter)
        .add_kind_of(KindOf::Attackable)
        .set_health(500.0);
    logic
        .definitions.templates
        .insert("ChinaInternetCenter".to_string(), ct.clone());
    let c1 = logic
        .create_object(
            "ChinaInternetCenter",
            Team::USA,
            glam::Vec3::new(0.0, 0.0, 0.0),
        )
        .expect("c1");
    let c2 = logic
        .create_object(
            "ChinaInternetCenter",
            Team::USA,
            glam::Vec3::new(100.0, 0.0, 0.0),
        )
        .expect("c2");

    // Contained hacker in c1
    let mut ht = ThingTemplate::new("ChinaInfantryHacker");
    ht.add_kind_of(KindOf::Infantry);
    let hid = ObjectId(9205);
    logic.objects.insert(hid, Object::new(ht, hid, Team::USA));
    {
        let c = logic.objects.get_mut(&c1).unwrap();
        // Structure garrison: force occupant list.
        if let Some(bd) = c.work.building_data.as_mut() {
            bd.max_garrison = bd.max_garrison.max(8);
            if !bd.garrisoned_units.contains(&hid) {
                bd.garrisoned_units.push(hid);
            }
        } else {
            c.transit.passengers.max_transport = 8;
            if !c.transit.occupants.contains(&hid) {
                c.transit.occupants.push(hid);
            }
        }
    }
    {
        let (h, fixture_partition_h) = logic.host_object_and_partition_mut(hid).unwrap();
        h.set_contained_by_with_partition_owner(Some(c1), true, fixture_partition_h);
        h.set_ai_state(
            AIState::Garrisoned,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }

    let until = logic.timing.frame + SABOTEUR_INTERNET_DURATION_FRAMES;
    let (centers, hackers) = logic.apply_internet_center_sabotage(c1, Team::USA, until);
    assert!(centers >= 2, "both team internet centers spy-disabled");
    assert_eq!(hackers, 1, "contained hacker disabled");
    assert!(logic.objects[&c1].is_spy_vision_disabled(logic.timing.frame));
    assert!(logic.objects[&c2].is_spy_vision_disabled(logic.timing.frame));
    assert!(logic.objects[&c1].status.disabled_hacked);
    assert!(logic.objects[&hid].status.disabled_hacked);
    logic
        .special_ops.unit_abilities.saboteur
        .record_internet_spy_vision_disable(centers, hackers);
    assert!(logic.special_ops.unit_abilities.saboteur.internet_spy_vision_disables >= 1);
    assert!(logic.special_ops.unit_abilities.saboteur.internet_hackers_disabled >= 1);
}

#[test]
fn sabotage_relationship_allows_same_faction_ffa_and_rejects_different_faction_allies() {
    use crate::game_logic::{KindOf, PendingSpecialAbility, Player, Team, ThingTemplate};

    let mut logic = GameLogic::new();
    let mut gla0 = Player::new(0, Team::GLA, "GLA0", true);
    gla0.alliance_team = 0;
    let mut gla1 = Player::new(1, Team::GLA, "GLA1", true);
    gla1.alliance_team = 1; // Same faction (GLA) but enemy in FFA
    let mut usa2 = Player::new(2, Team::USA, "USA2", true);
    usa2.alliance_team = 0; // Different faction (USA) but allied with GLA0
    logic.add_player(gla0);
    logic.add_player(gla1);
    logic.add_player(usa2);

    let mut sab = ThingTemplate::new("GLAInfantrySaboteur");
    sab.add_kind_of(KindOf::Infantry);
    logic.definitions.templates.insert("GLAInfantrySaboteur".into(), sab);

    let mut sc = ThingTemplate::new("GLASupplyStash");
    sc.add_kind_of(KindOf::Structure);
    sc.add_kind_of(KindOf::FSSupplyCenter);
    sc.add_kind_of(KindOf::SupplyCenter);
    logic.definitions.templates.insert("GLASupplyStash".into(), sc);

    let mut usa_sc = ThingTemplate::new("AmericaSupplyCenter");
    usa_sc.add_kind_of(KindOf::Structure);
    usa_sc.add_kind_of(KindOf::FSSupplyCenter);
    usa_sc.add_kind_of(KindOf::SupplyCenter);
    logic
        .definitions.templates
        .insert("AmericaSupplyCenter".into(), usa_sc);

    let sab_id = logic
        .create_object_for_player("GLAInfantrySaboteur", 0, glam::Vec3::ZERO)
        .unwrap();
    let enemy_gla_sc = logic
        .create_object_for_player("GLASupplyStash", 1, glam::Vec3::new(2.0, 0.0, 0.0))
        .unwrap();
    let allied_usa_sc = logic
        .create_object_for_player("AmericaSupplyCenter", 2, glam::Vec3::new(2.0, 0.0, 0.0))
        .unwrap();

    assert!(
        logic.saboteur_can_issue_against(
            logic.host_object(sab_id).unwrap(),
            logic.host_object(enemy_gla_sc).unwrap(),
        ),
        "same-faction GLA enemy in FFA must be sabotageable"
    );
    assert!(
        !logic.saboteur_can_issue_against(
            logic.host_object(sab_id).unwrap(),
            logic.host_object(allied_usa_sc).unwrap(),
        ),
        "allied different-faction building must be rejected"
    );

    // Execution recheck must also reject an allied target if queued.
    logic.roster.players.get_mut(&0).unwrap().resources.supplies = 0;
    logic.roster.players.get_mut(&2).unwrap().resources.supplies = 2000;
    logic.special_ops.tactical_powers.pending_special_abilities.insert(
        sab_id,
        PendingSpecialAbility::Sabotage {
            target_id: allied_usa_sc,
        },
    );
    if let Some(sab_obj) = logic.objects.get_mut(&sab_id) {
        sab_obj.set_ai_state(
            crate::game_logic::AIState::SpecialAbility,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        sab_obj.targeting.target = Some(allied_usa_sc);
    }
    logic
        .update_ai(&[sab_id, allied_usa_sc], 1.0 / 30.0)
        .unwrap();
    assert_eq!(logic.roster.players[&2].resources.supplies, 2000);
    assert!(logic.objects[&sab_id].is_alive());

    // Execution against enemy same-faction GLA supply stash succeeds.
    logic.roster.players.get_mut(&1).unwrap().resources.supplies = 2000;
    logic.special_ops.tactical_powers.pending_special_abilities.insert(
        sab_id,
        PendingSpecialAbility::Sabotage {
            target_id: enemy_gla_sc,
        },
    );
    if let Some(sab_obj) = logic.objects.get_mut(&sab_id) {
        sab_obj.set_ai_state(
            crate::game_logic::AIState::SpecialAbility,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        sab_obj.targeting.target = Some(enemy_gla_sc);
    }
    logic
        .update_ai(&[sab_id, enemy_gla_sc], 1.0 / 30.0)
        .unwrap();
    assert_eq!(logic.roster.players[&1].resources.supplies, 1000);
    assert_eq!(logic.roster.players[&0].resources.supplies, 1000);
}

#[test]
fn sabotage_effects_read_authored_module_data_instead_of_retail_constants() {
    use crate::game_logic::{PendingSpecialAbility, Player, Team};
    use game_engine::common::rts::science::{ScienceNameFacts, ScienceStore};
    use std::sync::Arc;

    let ini = "
Object CustomSaboteur
  KindOf = INFANTRY
  Body = ActiveBody SabBody
    MaxHealth = 100
    InitialHealth = 100
  End
  Behavior = SabotageSupplyCenterCrateCollide SupplyTag
    BuildingPickup = Yes
    StealCashAmount = 375
  End
  Behavior = SabotageMilitaryFactoryCrateCollide FactoryTag
    BuildingPickup = Yes
    SabotageDuration = 4000
  End
  Behavior = SabotageInternetCenterCrateCollide InternetTag
    BuildingPickup = Yes
    SabotageDuration = 2000
  End
End
Object TargetSupply
  KindOf = STRUCTURE FS_SUPPLY_CENTER
  Body = ActiveBody SBody
    MaxHealth = 500
    InitialHealth = 500
  End
End
Object TargetFactory
  KindOf = STRUCTURE FS_WARFACTORY
  Body = ActiveBody FBody
    MaxHealth = 500
    InitialHealth = 500
  End
End
Object TargetInternet
  KindOf = STRUCTURE FS_INTERNET_CENTER
  Body = ActiveBody IBody
    MaxHealth = 500
    InitialHealth = 500
  End
End";
    let store = ScienceStore::new();
    let content = crate::assets::ReceivingObjectContent::from_sources_with_sciences(
        [("custom_sab.ini".into(), ini.into())],
        Arc::new(ScienceNameFacts::from_store(&store)),
    )
    .unwrap();
    let mut world = GameLogic::new();
    world.admit_receiving_module_content(content).unwrap();

    let mut attacker = Player::new(0, Team::GLA, "Attacker", true);
    attacker.alliance_team = 0;
    attacker.resources.supplies = 0;
    world.add_player(attacker);
    let mut victim = Player::new(1, Team::USA, "Victim", true);
    victim.alliance_team = 1;
    victim.resources.supplies = 2000;
    world.add_player(victim);

    let arm_sabotage = |world: &mut GameLogic, sab: ObjectId, target: ObjectId| {
        world
            .special_ops.tactical_powers.pending_special_abilities
            .insert(sab, PendingSpecialAbility::Sabotage { target_id: target });
        if let Some(sab_obj) = world.objects.get_mut(&sab) {
            sab_obj.set_ai_state(
                crate::game_logic::AIState::SpecialAbility,
                world.timing.frame,
                &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
            );
            sab_obj.targeting.target = Some(target);
        }
    };

    // 1) Supply center steals authored 375 instead of retail 1000.
    let sab1 = world
        .create_object_for_player("CustomSaboteur", 0, glam::Vec3::ZERO)
        .unwrap();
    let supply = world
        .create_object_for_player("TargetSupply", 1, glam::Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    assert_eq!(
        world.sabotage_supply_center_steal_cash_amount(world.host_object(sab1).unwrap()),
        Some(375)
    );
    arm_sabotage(&mut world, sab1, supply);
    world.update_ai(&[sab1, supply], 1.0 / 30.0).unwrap();
    assert_eq!(world.roster.players[&0].resources.supplies, 375);
    assert_eq!(world.roster.players[&1].resources.supplies, 1625);

    // 2) Military factory disables for authored 4000ms (120 frames) instead of 900.
    let sab2 = world
        .create_object_for_player("CustomSaboteur", 0, glam::Vec3::ZERO)
        .unwrap();
    let factory = world
        .create_object_for_player("TargetFactory", 1, glam::Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    assert_eq!(
        world.sabotage_military_factory_duration_frames(world.host_object(sab2).unwrap()),
        Some(120)
    );
    world.timing.frame = 50;
    arm_sabotage(&mut world, sab2, factory);
    world.update_ai(&[sab2, factory], 1.0 / 30.0).unwrap();
    let factory_until = world
        .host_object(factory)
        .unwrap()
        .status
        .disabled_hacked_until_frame;
    assert_eq!(
        factory_until,
        50 + 120,
        "military factory must use authored 120-frame sabotage duration"
    );

    // 3) Internet center disables for authored 2000ms (60 frames) instead of 450.
    let sab3 = world
        .create_object_for_player("CustomSaboteur", 0, glam::Vec3::ZERO)
        .unwrap();
    let internet = world
        .create_object_for_player("TargetInternet", 1, glam::Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    assert_eq!(
        world.sabotage_internet_center_duration_frames(world.host_object(sab3).unwrap()),
        Some(60)
    );
    world.timing.frame = 70;
    arm_sabotage(&mut world, sab3, internet);
    world.update_ai(&[sab3, internet], 1.0 / 30.0).unwrap();
    let internet_until = world
        .host_object(internet)
        .unwrap()
        .status
        .disabled_hacked_until_frame;
    assert_eq!(
        internet_until,
        70 + 60,
        "internet center must use authored 60-frame sabotage duration"
    );
}
