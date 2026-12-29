use crate::command_executor::CommandExecutor;
use crate::command_executor::transport::*;
use crate::command_executor::validate::*;
use crate::command_system::{
    CommandResult, CommandType, DropTarget, GameCommand, GuardTarget, PowerTarget,
    SpecialPowerType, WeaponSlot, WeaponTarget,
};
use crate::game_logic::game_logic::AudioEventRequest;
use crate::game_logic::{
    AIState, GameLogic, KindOf, ObjectId, ObjectType, PendingSpecialAbility, Resources, Team,
    radar_notifications::RadarKind,
};
use crate::game_logic::{
    ContainAdmission, ContainModuleKind, ContainModuleMetadata, HostGeometryInfo, HostGeometryType,
    ThingTemplate,
};
use crate::localization;
use crate::ui::audio::translate_audio_event;
use game_engine::common::ascii_string::AsciiString;
use glam::Vec3 as LogicCoord3D;
use log::{debug, warn};
use std::collections::{HashMap, HashSet};

fn contain_pair(logic: &mut GameLogic, transport: ObjectId, pax: ObjectId) {
    {
        let t = logic.host_object_mut(transport).unwrap();
        assert!(t.add_occupant(pax));
    }
    let frame = logic.timing.frame;
    {
        let (p, partition) = logic.host_object_and_partition_mut(pax).unwrap();
        p.set_contained_by_with_partition_owner(Some(transport), true, partition);
        p.set_ai_state(
            AIState::Docked,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
}

/// Retail AutoFerry modules (RailedTransportContain, RailedTransportAIUpdate,
/// RailedTransportDockUpdate) and an infantry rider, admitted before NewGame.
fn admit_railed_ferry(logic: &mut GameLogic, ferry: &str, rider: &str) {
    use crate::fixture_content::{FixtureObject, admit_fixture_objects};
    admit_fixture_objects(
        logic,
        &[
            FixtureObject::new(ferry)
                .kind_of("VEHICLE")
                .health(400.0)
                .module("Behavior = RailedTransportContain FixtureContain\n Slots = 10\n AllowInsideKindOf = INFANTRY VEHICLE\nEnd")
                .module("Behavior = RailedTransportAIUpdate FixtureRailAI\n PathPrefixName = Ferry\nEnd")
                .module("Behavior = RailedTransportDockUpdate FixtureRailDock\n NumberApproachPositions = 9\n PullInsideDuration = 4500\n PushOutsideDuration = 4500\n ToleranceDistance = 400.0\nEnd"),
            FixtureObject::new(rider).kind_of("INFANTRY").health(100.0),
        ],
    );
}

#[test]
fn execute_exit_unloads_only_the_selected_occupant() {
    // C++ GameLogicDispatch.cpp:978-1004 MSG_EXIT exits argument 0 occupant,
    // not every rider on the selected container (that is MSG_EVACUATE).
    let mut logic = GameLogic::new();
    logic.admit_default_locomotors_if_unadmitted();
    for (name, kind, transport) in [
        ("EXIT_T", KindOf::Vehicle, true),
        ("EXIT_A", KindOf::Infantry, false),
        ("EXIT_B", KindOf::Infantry, false),
    ] {
        let mut tpl = ThingTemplate::new(name);
        tpl.add_kind_of(kind);
        tpl.add_kind_of(KindOf::Selectable);
        tpl.set_health(200.0);
        if !transport {
            tpl.set_locomotor_name(crate::game_logic::locomotor_bootstrap::BASIC_HUMAN_LOCOMOTOR);
        }
        if transport {
            tpl.transport.contain_module = ContainModuleMetadata {
                kind: ContainModuleKind::Transport,
                slots: Some(5),
                ..Default::default()
            };
        }
        logic.definitions.templates.insert(name.to_string(), tpl);
    }
    let transport = logic
        .create_object("EXIT_T", Team::USA, Vec3::ZERO)
        .unwrap();
    let a = logic
        .create_object("EXIT_A", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    let b = logic
        .create_object("EXIT_B", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .unwrap();
    contain_pair(&mut logic, transport, a);
    contain_pair(&mut logic, transport, b);

    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_exit(&[a]).unwrap() == CommandResult::Success);
    }
    assert_eq!(logic.host_object(a).unwrap().transit.contained_by, Some(transport));
    assert_eq!(logic.host_object(a).unwrap().ai_state(), AIState::Exiting);
    logic.update_ai(&[a], 1.0 / 30.0).unwrap();
    let remaining = logic.host_object(transport).unwrap().contained_units();
    assert_eq!(remaining, vec![b], "EXIT must leave the unclicked occupant");
    assert!(logic.host_object(a).unwrap().transit.contained_by.is_none());
    assert_eq!(logic.host_object(b).unwrap().transit.contained_by, Some(transport));
}

#[test]
fn execute_combat_drop_uses_hover_not_land_evac() {
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("CD_T");
    t.add_kind_of(KindOf::Aircraft);
    t.add_kind_of(KindOf::Selectable);
    t.set_health(200.0);
    logic.definitions.templates.insert("CD_T".to_string(), t);
    let mut p = ThingTemplate::new("CD_P");
    p.add_kind_of(KindOf::Infantry);
    p.add_kind_of(KindOf::Selectable);
    p.set_health(100.0);
    logic.definitions.templates.insert("CD_P".to_string(), p);
    let transport = logic
        .create_object("CD_T", Team::USA, Vec3::new(0.0, 100.0, 0.0))
        .unwrap();
    let pax = logic
        .create_object("CD_P", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    {
        let frame = logic.get_current_frame() as u32;
        let t = logic.host_object_mut(transport).unwrap();
        t.install_combat_chinook_transport(frame);
        let _ = t.add_occupant(pax);
    }
    let frame = logic.timing.frame;
    {
        let (p, fixture_partition_p) = logic.host_object_and_partition_mut(pax).unwrap();
        p.set_contained_by_with_partition_owner(Some(transport), true, fixture_partition_p);
        p.set_ai_state(
            AIState::Docked,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(matches!(exec.execute_combat_drop(
                &[transport],
                &DropTarget::Location(Vec3::new(80.0, 0.0, 80.0))
            ), Ok(CommandResult::Success)));
    }
    let t = logic.host_object(transport).unwrap();
    assert!(t.transport_movement().pending_evacuate);
    let ai = t.aircraft.chinook_ai.as_ref().expect("chinook_ai");
    assert_eq!(
        ai.state,
        generals_sim::chinook::ChinookAiState::MoveToCombatDrop
    );
    assert_ne!(
        ai.flight_status,
        generals_sim::chinook::ChinookFlightStatus::Landing
    );
    assert!(
        logic.host_object(pax).unwrap().transit.contained_by.is_some(),
        "passengers stay aboard until hover rappel"
    );
}

#[test]
fn execute_combat_drop_plays_voice_combat_drop() {
    // C++ CommandXlat.cpp:348-352 MSG_COMBATDROP_AT_* → first Chinook VoiceCombatDrop.
    use crate::game_logic::audio_dispatch_impl::{
        UnitVoiceSlot, clear_test_template_voices, set_test_template_voice,
    };
    clear_test_template_voices();
    set_test_template_voice("CD_VOICE", UnitVoiceSlot::CombatDrop, "TestVoiceCombatDrop");
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("CD_VOICE");
    t.add_kind_of(KindOf::Aircraft);
    t.add_kind_of(KindOf::Selectable);
    t.set_health(200.0);
    logic.definitions.templates.insert("CD_VOICE".to_string(), t);
    let mut p = ThingTemplate::new("CD_VOICE_P");
    p.add_kind_of(KindOf::Infantry);
    p.add_kind_of(KindOf::Selectable);
    p.set_health(100.0);
    logic.definitions.templates.insert("CD_VOICE_P".to_string(), p);
    let transport = logic
        .create_object("CD_VOICE", Team::USA, Vec3::new(0.0, 100.0, 0.0))
        .unwrap();
    let pax = logic
        .create_object("CD_VOICE_P", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    {
        let frame = logic.get_current_frame() as u32;
        let t = logic.host_object_mut(transport).unwrap();
        t.install_combat_chinook_transport(frame);
        let _ = t.add_occupant(pax);
    }
    let frame = logic.timing.frame;
    {
        let (p, fixture_partition_p) = logic.host_object_and_partition_mut(pax).unwrap();
        p.set_contained_by_with_partition_owner(Some(transport), true, fixture_partition_p);
        p.set_ai_state(
            AIState::Docked,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    logic.queued_audio_events.clear();
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(
            exec.execute_combat_drop(
                &[transport],
                &DropTarget::Location(Vec3::new(80.0, 0.0, 80.0))
            ).unwrap() == CommandResult::Success);
    }
    assert!(
        logic
            .queued_audio_events
            .iter()
            .any(|e| e.event_type == "TestVoiceCombatDrop"),
        "execute_combat_drop must play VoiceCombatDrop: {:?}",
        logic.queued_audio_events
    );
    clear_test_template_voices();
}

#[test]
fn combat_drop_arrival_rappels_not_teleport() {
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("CD_T2");
    t.add_kind_of(KindOf::Aircraft);
    t.set_health(200.0);
    logic.definitions.templates.insert("CD_T2".to_string(), t);
    let mut p = ThingTemplate::new("CD_P2");
    p.add_kind_of(KindOf::Infantry);
    p.set_health(100.0);
    logic.definitions.templates.insert("CD_P2".to_string(), p);
    let transport = logic
        .create_object("CD_T2", Team::USA, Vec3::new(10.0, 100.0, 10.0))
        .unwrap();
    let pax = logic
        .create_object("CD_P2", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    {
        let frame = logic.get_current_frame() as u32;
        let t = logic.host_object_mut(transport).unwrap();
        t.install_combat_chinook_transport(frame);
        let _ = t.add_occupant(pax);
        if let Some(ai) = t.aircraft.chinook_ai.as_mut() {
            ai.command_combat_drop([10.0, 10.0, 0.0], None);
            ai.arrive_for_combat_drop();
        }
    }
    {
        let (p, fixture_partition_p) = logic.host_object_and_partition_mut(pax).unwrap();
        p.set_contained_by_with_partition_owner(Some(transport), true, fixture_partition_p);
    }
    assert!(logic.evacuate_container_now(transport, false).unwrap());
    let pax_obj = logic.host_object(pax).unwrap();
    assert!(pax_obj.transit.contained_by.is_none());
    assert!(
        pax_obj.get_position().y > 50.0,
        "rappeller starts at hover, not teleported to ground"
    );
    assert!((pax_obj.movement.max_speed - 30.0).abs() < 0.01);
    assert_eq!(logic
            .host_object(transport)
            .unwrap()
            .aircraft.chinook_ai
            .as_ref()
            .unwrap()
            .ai_free_to_exit(true),
        generals_sim::chinook::ChinookFreeToExit::FreeToExit
    );
}

fn bunker_template(name: &str, height: f32, slots: usize) -> ThingTemplate {
    let mut b = ThingTemplate::new(name);
    b.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(1000.0);
    b.geometry.geometry_info = HostGeometryInfo {
        geom_type: HostGeometryType::Box,
        is_small: false,
        height,
        major_radius: 15.0,
        minor_radius: 15.0,
        authored: true,
    };
    b.transport.contain_module = ContainModuleMetadata {
        kind: ContainModuleKind::Garrison,
        slots: Some(slots),
        admission: ContainAdmission::InfantryOnly,
        allow_allies_inside: true,
        allow_enemies_inside: true,
        allow_neutral_inside: true,
        ..ContainModuleMetadata::default()
    };
    b
}

#[test]
fn combat_drop_rappel_uses_roof_dest_not_y0() {
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("CD_T3");
    t.add_kind_of(KindOf::Aircraft);
    t.set_health(200.0);
    logic.definitions.templates.insert("CD_T3".to_string(), t);
    let mut p = ThingTemplate::new("CD_P3");
    p.add_kind_of(KindOf::Infantry);
    p.set_health(100.0);
    logic.definitions.templates.insert("CD_P3".to_string(), p);
    logic
        .definitions.templates
        .insert("CD_B3".to_string(), bunker_template("CD_B3", 24.0, 5));
    let transport = logic
        .create_object("CD_T3", Team::USA, Vec3::new(10.0, 100.0, 10.0))
        .unwrap();
    let bunker = logic
        .create_object("CD_B3", Team::USA, Vec3::new(10.0, 0.0, 10.0))
        .unwrap();
    let pax = logic
        .create_object("CD_P3", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    {
        let frame = logic.get_current_frame() as u32;
        let (t, attack_events) = logic.host_object_and_attack_events_mut(transport).unwrap();
        t.install_combat_chinook_transport(frame);
        let _ = t.add_occupant(pax);
        t.set_order_target(
            Some(bunker),
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        if let Some(ai) = t.aircraft.chinook_ai.as_mut() {
            ai.command_combat_drop([10.0, 10.0, 0.0], Some(24.0));
            ai.arrive_for_combat_drop();
        }
    }
    {
        let (p, fixture_partition_p) = logic.host_object_and_partition_mut(pax).unwrap();
        p.set_contained_by_with_partition_owner(Some(transport), true, fixture_partition_p);
    }
    assert!(logic.evacuate_container_now(transport, false).unwrap());
    let pax_obj = logic.host_object(pax).unwrap();
    assert!(pax_obj.is_rappelling());
    assert!(
        (pax_obj.status.rappel.as_ref().unwrap().dest_y - 24.0).abs() < 0.01,
        "dest Y must be roof height, got {}",
        pax_obj.status.rappel.as_ref().unwrap().dest_y
    );
    assert!(pax_obj.get_position().y > 50.0);
    assert!((pax_obj.movement.max_speed - 30.0).abs() < 0.01);
    assert_ne!(
        pax_obj.movement.target_position.map(|p| p.y),
        Some(0.0),
        "must not path to Y=0"
    );
}

#[test]
fn combat_drop_rappel_add_to_contain_on_roof() {
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("CD_T4");
    t.add_kind_of(KindOf::Aircraft);
    t.set_health(200.0);
    logic.definitions.templates.insert("CD_T4".to_string(), t);
    let mut p = ThingTemplate::new("CD_P4");
    p.add_kind_of(KindOf::Infantry);
    p.set_health(100.0);
    logic.definitions.templates.insert("CD_P4".to_string(), p);
    logic
        .definitions.templates
        .insert("CD_B4".to_string(), bunker_template("CD_B4", 20.0, 5));
    let transport = logic
        .create_object("CD_T4", Team::USA, Vec3::new(10.0, 80.0, 10.0))
        .unwrap();
    let bunker = logic
        .create_object("CD_B4", Team::USA, Vec3::new(10.0, 0.0, 10.0))
        .unwrap();
    let pax = logic
        .create_object("CD_P4", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    {
        let frame = logic.get_current_frame() as u32;
        let (t, attack_events) = logic.host_object_and_attack_events_mut(transport).unwrap();
        t.install_combat_chinook_transport(frame);
        let _ = t.add_occupant(pax);
        t.set_order_target(
            Some(bunker),
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        if let Some(ai) = t.aircraft.chinook_ai.as_mut() {
            ai.command_combat_drop([10.0, 10.0, 0.0], Some(20.0));
            ai.arrive_for_combat_drop();
        }
    }
    {
        let (p, fixture_partition_p) = logic.host_object_and_partition_mut(pax).unwrap();
        p.set_contained_by_with_partition_owner(Some(transport), true, fixture_partition_p);
    }
    assert!(logic.evacuate_container_now(transport, false).unwrap());
    for _ in 0..120 {
        logic.tick_rappel_into(pax).unwrap();
        if logic.host_object(pax).is_some_and(|o| !o.is_rappelling()) {
            break;
        }
    }
    let pax_obj = logic.host_object(pax).unwrap();
    assert!(!pax_obj.is_rappelling());
    assert_eq!(pax_obj.transit.contained_by, Some(bunker));
    assert_eq!(pax_obj.ai_state(), AIState::Garrisoned);
    assert!(
        logic
            .host_object(bunker)
            .unwrap()
            .contained_units()
            .contains(&pax)
    );
}

#[test]
fn combat_drop_rappel_kills_two_and_dies() {
    let mut logic = GameLogic::new();
    // C++ findEnemyInContainer asks the rappeller's directional player
    // relationship, not whether two faction enum labels happen to differ.
    let mut usa = crate::game_logic::Player::new(1, Team::USA, "Rappeller", true);
    usa.alliance_team = 1;
    let mut china = crate::game_logic::Player::new(2, Team::China, "Garrison", false);
    china.alliance_team = 2;
    logic.add_player(usa);
    logic.add_player(china);
    // Paired content is admitted before any live Object. Preserve the old
    // programmatic carrier/bunker values as explicit authored fixture data;
    // the passenger/enemy Body and SlowDeath use the same receiving source.
    let mut source = String::from(
        r#"Object CD_T5
  KindOf = AIRCRAFT
  Body = ActiveBody BodyTag
    MaxHealth = 200
    InitialHealth = 200
  End
End
Object CD_B5
  KindOf = STRUCTURE SELECTABLE
  Geometry = BOX
  GeometryHeight = 16
  GeometryMajorRadius = 15
  GeometryMinorRadius = 15
  GeometryIsSmall = No
  Body = ActiveBody BodyTag
    MaxHealth = 1000
    InitialHealth = 1000
  End
  Behavior = GarrisonContain ContainTag
    ContainMax = 5
    AllowInsideKindOf = INFANTRY
    AllowAlliesInside = Yes
    AllowEnemiesInside = Yes
    AllowNeutralInside = Yes
  End
End
"#,
    );
    for name in ["CD_P5", "CD_E5"] {
        source.push_str(&format!(
            "Object {name}\nKindOf = INFANTRY\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\nBehavior = SlowDeathBehavior DeathTag\nDestructionDelay = 5000\nEnd\nEnd\n"
        ));
    }
    logic
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "combat-drop-owned-body.ini".to_owned(),
                source,
            )])
            .unwrap(),
        )
        .unwrap();
    let transport = logic
        .create_object_for_player("CD_T5", 1, Vec3::new(10.0, 60.0, 10.0))
        .unwrap();
    let bunker = logic
        .create_object_for_player("CD_B5", 2, Vec3::new(10.0, 0.0, 10.0))
        .unwrap();
    let pax = logic
        .create_object_for_player("CD_P5", 1, Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    let e1 = logic
        .create_object_for_player("CD_E5", 2, Vec3::new(2.0, 0.0, 0.0))
        .unwrap();
    let e2 = logic
        .create_object_for_player("CD_E5", 2, Vec3::new(3.0, 0.0, 0.0))
        .unwrap();
    {
        let b = logic.host_object_mut(bunker).unwrap();
        assert!(b.add_occupant(e1));
        assert!(b.add_occupant(e2));
    }
    {
        let (o, fixture_partition_o) = logic.host_object_and_partition_mut(e1).unwrap();
        o.set_contained_by_with_partition_owner(Some(bunker), true, fixture_partition_o);
    }
    {
        let (o, fixture_partition_o) = logic.host_object_and_partition_mut(e2).unwrap();
        o.set_contained_by_with_partition_owner(Some(bunker), true, fixture_partition_o);
    }
    {
        let frame = logic.get_current_frame() as u32;
        let (t, attack_events) = logic.host_object_and_attack_events_mut(transport).unwrap();
        t.install_combat_chinook_transport(frame);
        let _ = t.add_occupant(pax);
        t.set_order_target(
            Some(bunker),
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        if let Some(ai) = t.aircraft.chinook_ai.as_mut() {
            ai.command_combat_drop([10.0, 10.0, 0.0], Some(16.0));
            ai.arrive_for_combat_drop();
        }
    }
    {
        let (p, fixture_partition_p) = logic.host_object_and_partition_mut(pax).unwrap();
        p.set_contained_by_with_partition_owner(Some(transport), true, fixture_partition_p);
    }
    assert!(logic.evacuate_container_now(transport, false).unwrap());
    for _ in 0..120 {
        logic.tick_rappel_into(pax).unwrap();
        if logic
            .host_object(pax)
            .is_some_and(|o| !o.is_alive() || !o.is_rappelling())
        {
            break;
        }
    }
    assert!(
        !logic.host_object(e1).unwrap().is_alive(),
        "first occupant must die"
    );
    assert!(
        !logic.host_object(e2).unwrap().is_alive(),
        "second occupant must die"
    );
    assert!(
        !logic.host_object(pax).unwrap().is_alive(),
        "rappeller dies after killing two"
    );
    assert!(
        !logic
            .host_object(bunker)
            .unwrap()
            .contained_units()
            .contains(&pax)
    );
}

#[test]
fn execute_exit_staggers_humvee_occupants_and_goes_aggressive() {
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("EXIT_HV");
    t.add_kind_of(KindOf::Vehicle);
    t.add_kind_of(KindOf::Selectable);
    t.set_health(200.0);
    t.transport.contain_module = ContainModuleMetadata {
        kind: ContainModuleKind::Transport,
        slots: Some(5),
        ..Default::default()
    };
    logic.definitions.templates.insert("EXIT_HV".to_string(), t);
    logic.admit_default_locomotors_if_unadmitted();
    for name in ["EXIT_HA", "EXIT_HB"] {
        let mut p = ThingTemplate::new(name);
        p.add_kind_of(KindOf::Infantry);
        p.add_kind_of(KindOf::Selectable);
        p.set_health(100.0);
        p.set_locomotor_name(crate::game_logic::locomotor_bootstrap::BASIC_HUMAN_LOCOMOTOR);
        logic.definitions.templates.insert(name.to_string(), p);
    }
    let transport = logic
        .create_object("EXIT_HV", Team::USA, Vec3::ZERO)
        .unwrap();
    {
        let h = logic.host_object_mut(transport).unwrap();
        h.install_humvee_transport();
    }
    let a = logic
        .create_object("EXIT_HA", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    let b = logic
        .create_object("EXIT_HB", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .unwrap();
    contain_pair(&mut logic, transport, a);
    contain_pair(&mut logic, transport, b);
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_exit(&[transport]).unwrap() == CommandResult::Success);
    }
    assert_eq!(logic.host_object(transport).unwrap().contained_units().len(), 2);
    logic.update_ai(&[a, b], 1.0 / 30.0).unwrap();
    let remaining = logic.host_object(transport).unwrap().contained_units();
    assert_eq!(remaining.len(), 1, "AI_EXIT door delay must release one occupant per update");
    assert!(logic.host_object(transport).unwrap().transit.passengers.frame_exit_not_busy > 0);
    let out = if remaining[0] == a { b } else { a };
    assert!(logic.host_object(out).unwrap().transit.contained_by.is_none());
    assert_eq!(
        logic.host_object(out).unwrap().ai_attitude(),
        crate::game_logic::host_strategy_center::HostAiAttitude::Aggressive
    );
}

#[test]
fn execute_exit_holds_battle_bus_in_air() {
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("EXIT_BB");
    t.add_kind_of(KindOf::Vehicle);
    t.set_health(200.0);
    t.transport.contain_module = ContainModuleMetadata {
        kind: ContainModuleKind::Transport,
        slots: Some(8),
        ..Default::default()
    };
    logic.definitions.templates.insert("EXIT_BB".to_string(), t);
    let mut p = ThingTemplate::new("EXIT_BP");
    p.add_kind_of(KindOf::Infantry);
    p.set_health(100.0);
    logic.definitions.templates.insert("EXIT_BP".to_string(), p);
    let transport = logic
        .create_object("EXIT_BB", Team::USA, Vec3::new(0.0, 12.0, 0.0))
        .unwrap();
    {
        let h = logic.host_object_mut(transport).unwrap();
        h.install_battle_bus_transport();
        h.status.airborne_target = true;
    }
    let pax = logic
        .create_object("EXIT_BP", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    contain_pair(&mut logic, transport, pax);
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_exit(&[transport]).unwrap() == CommandResult::Success);
    }
    assert_eq!(logic.host_object(pax).unwrap().transit.contained_by,
        Some(transport),
        "DelayExitInAir must hold the door until the bus lands"
    );
    assert_eq!(logic.host_object(pax).unwrap().ai_state(), AIState::Exiting);
    logic.update_ai(&[pax], 1.0 / 30.0).unwrap();
    assert_eq!(
        logic.host_object(pax).unwrap().transit.contained_by,
        Some(transport),
        "DelayExitInAir isExitBusy must continue to hold the rider"
    );
}

#[test]
fn execute_exit_keeps_dumping_while_humvee_moves() {
    // C++ AIExitState::update has no stop/motion requirement.
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("EXIT_HV_MOVE");
    t.add_kind_of(KindOf::Vehicle);
    t.add_kind_of(KindOf::Selectable);
    t.set_health(200.0);
    t.transport.contain_module = ContainModuleMetadata {
        kind: ContainModuleKind::Transport,
        slots: Some(5),
        ..Default::default()
    };
    logic.definitions.templates.insert("EXIT_HV_MOVE".to_string(), t);
    logic.admit_default_locomotors_if_unadmitted();
    for name in ["EXIT_HMA", "EXIT_HMB"] {
        let mut p = ThingTemplate::new(name);
        p.add_kind_of(KindOf::Infantry);
        p.add_kind_of(KindOf::Selectable);
        p.set_health(100.0);
        p.set_locomotor_name(crate::game_logic::locomotor_bootstrap::BASIC_HUMAN_LOCOMOTOR);
        logic.definitions.templates.insert(name.to_string(), p);
    }
    let transport = logic
        .create_object("EXIT_HV_MOVE", Team::USA, Vec3::ZERO)
        .unwrap();
    {
        let h = logic.host_object_mut(transport).unwrap();
        h.install_humvee_transport();
    }
    let a = logic
        .create_object("EXIT_HMA", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    let b = logic
        .create_object("EXIT_HMB", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .unwrap();
    contain_pair(&mut logic, transport, a);
    contain_pair(&mut logic, transport, b);
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_exit(&[transport]).unwrap() == CommandResult::Success);
    }
    logic.update_ai(&[a, b], 1.0 / 30.0).unwrap();
    let remaining = logic.host_object(transport).unwrap().contained_units();
    assert_eq!(
        remaining.len(),
        1,
        "AI_EXIT door delay must release one occupant per update"
    );
    let remaining_rider = remaining[0];

    {
        let t = logic.host_object_mut(transport).unwrap();
        t.status.moving = true;
        t.movement.set_path_coords(vec![Vec3::new(400.0, 0.0, 0.0)]);
        t.movement.path_cursor = t.movement.path.cursor_at_ordinal(0);
        t.movement.target_position = Some(Vec3::new(400.0, 0.0, 0.0));
    }
    let delay = crate::game_logic::host_humvee::HUMVEE_EXIT_DELAY_FRAMES;
    logic.set_current_frame(u64::from(logic.timing.frame.saturating_add(delay)));
    logic.update_movement_for_test(&[transport], 1.0 / 30.0);
    logic.update_ai(&[remaining_rider], 1.0 / 30.0).unwrap();
    let hull = logic.host_object(transport).unwrap();
    assert!(
        hull.contained_units().is_empty(),
        "remaining riders must stream out while the hull is still driving"
    );
    assert!(
        hull.status.moving || !hull.movement.path.is_empty(),
        "hull must still be mid-move after the stagger dump"
    );
}

#[test]
fn execute_exit_and_evacuate_ignored_while_subdued() {
    // C++ privateExit / privateEvacuate return when DISABLED_SUBDUED.
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("EXIT_HV_SUB");
    t.add_kind_of(KindOf::Vehicle);
    t.add_kind_of(KindOf::Selectable);
    t.set_health(200.0);
    t.transport.contain_module = ContainModuleMetadata {
        kind: ContainModuleKind::Transport,
        slots: Some(5),
        ..Default::default()
    };
    logic.definitions.templates.insert("EXIT_HV_SUB".to_string(), t);
    let mut p = ThingTemplate::new("EXIT_HSP");
    p.add_kind_of(KindOf::Infantry);
    p.add_kind_of(KindOf::Selectable);
    p.set_health(100.0);
    logic.definitions.templates.insert("EXIT_HSP".to_string(), p);
    let transport = logic
        .create_object("EXIT_HV_SUB", Team::USA, Vec3::ZERO)
        .unwrap();
    {
        let h = logic.host_object_mut(transport).unwrap();
        h.install_humvee_transport();
    }
    let pax = logic
        .create_object("EXIT_HSP", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    contain_pair(&mut logic, transport, pax);
    {
        let (h, health_events) = logic.host_object_and_health_events_mut(transport).unwrap();
        h.set_disabled_subdued(
            true,
            health_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(
            exec.execute_exit(&[transport]).unwrap() == CommandResult::InvalidCommand);
        assert!(exec.execute_evacuate(&[transport])
                .expect("evacuate command") == CommandResult::InvalidCommand);
    }
    assert_eq!(logic.host_object(pax).unwrap().transit.contained_by,
        Some(transport),
        "Microwave-subdued transport must keep its doors shut"
    );
    assert!(!logic.evacuate_container_now(transport, false).unwrap());
    assert_eq!(
        logic.host_object(pax).unwrap().transit.contained_by,
        Some(transport)
    );
}

#[test]
fn execute_exit_walks_exit_path_not_idle_ring() {
    // C++ OpenContain::exitObjectViaDoor places at ExitStart and
    // aiFollowPath to ExitEnd. Live must not Idle-teleport a 6-unit ring.
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("WALK_T");
    t.add_kind_of(KindOf::Vehicle);
    t.add_kind_of(KindOf::Selectable);
    t.set_health(200.0);
    t.transport.contain_module = ContainModuleMetadata {
        kind: ContainModuleKind::Transport,
        slots: Some(5),
        ..Default::default()
    };
    logic.definitions.templates.insert("WALK_T".to_string(), t);
    let mut p = ThingTemplate::new("WALK_P");
    p.add_kind_of(KindOf::Infantry);
    p.add_kind_of(KindOf::Selectable);
    p.set_health(100.0);
    logic.admit_default_locomotors_if_unadmitted();
    p.set_locomotor_name(crate::game_logic::locomotor_bootstrap::BASIC_HUMAN_LOCOMOTOR);
    logic.definitions.templates.insert("WALK_P".to_string(), p);
    let transport = logic
        .create_object("WALK_T", Team::USA, Vec3::new(10.0, 0.0, 4.0))
        .unwrap();
    let pax = logic
        .create_object("WALK_P", Team::USA, Vec3::new(11.0, 0.0, 4.0))
        .unwrap();
    contain_pair(&mut logic, transport, pax);
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_exit(&[transport]).unwrap() == CommandResult::Success);
    }
    assert_eq!(logic.host_object(pax).unwrap().transit.contained_by, Some(transport));
    assert_eq!(logic.host_object(pax).unwrap().ai_state(), AIState::Exiting);
    logic.update_ai(&[pax], 1.0 / 30.0).unwrap();
    let hull = logic.host_object(transport).unwrap().get_position();
    let rider = logic.host_object(pax).unwrap();
    assert!(rider.transit.contained_by.is_none());
    assert_eq!(rider.ai_state(), AIState::Moving, "must walk ExitStart/End");
    assert!(rider.status.moving);
    let pos = rider.get_position();
    assert!(
        (pos - hull).length() < 1.0,
        "start at ExitStart/hull, not a 6-unit ring: pos={pos:?} hull={hull:?}"
    );
    let dest = rider.movement.target_position.expect("exit dest");
    assert!(
        (dest - hull).length() > 8.0,
        "dest must be ExitEnd/forward, not a 6-unit ring: dest={dest:?}"
    );
}

#[test]
fn evacuate_container_now_walks_transport_not_idle_ring() {
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("WALK_EV_T");
    t.add_kind_of(KindOf::Vehicle);
    t.set_health(200.0);
    t.transport.contain_module = ContainModuleMetadata {
        kind: ContainModuleKind::Transport,
        slots: Some(5),
        ..Default::default()
    };
    logic.definitions.templates.insert("WALK_EV_T".to_string(), t);
    let mut p = ThingTemplate::new("WALK_EV_P");
    p.add_kind_of(KindOf::Infantry);
    p.set_health(100.0);
    logic.admit_default_locomotors_if_unadmitted();
    p.set_locomotor_name(crate::game_logic::locomotor_bootstrap::BASIC_HUMAN_LOCOMOTOR);
    logic.definitions.templates.insert("WALK_EV_P".to_string(), p);
    let transport = logic
        .create_object("WALK_EV_T", Team::USA, Vec3::new(3.0, 0.0, 8.0))
        .unwrap();
    let pax = logic
        .create_object("WALK_EV_P", Team::USA, Vec3::new(4.0, 0.0, 8.0))
        .unwrap();
    contain_pair(&mut logic, transport, pax);
    assert!(logic.evacuate_container_now(transport, false).unwrap());
    // privateEvacuate enters AI_EXIT first; the physical door walk happens
    // on the passenger's following AI update.
    assert_eq!(logic.host_object(pax).unwrap().transit.contained_by, Some(transport));
    assert_eq!(logic.host_object(pax).unwrap().ai_state(), AIState::Exiting);
    logic.update_ai(&[pax], 1.0 / 30.0).unwrap();
    let hull = logic.host_object(transport).unwrap().get_position();
    let rider = logic.host_object(pax).unwrap();
    assert!(rider.transit.contained_by.is_none());
    assert_eq!(rider.ai_state(), AIState::Moving);
    assert!(rider.status.moving);
    assert!((rider.get_position() - hull).length() < 1.0);
    let dest = rider.movement.target_position.expect("exit dest");
    assert!((dest - hull).length() > 8.0);
}

#[test]
fn execute_exit_airborne_allows_fall_without_hull_velocity_kick() {
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("WALK_AIR_T");
    t.add_kind_of(KindOf::Aircraft);
    t.set_health(200.0);
    t.transport.contain_module = ContainModuleMetadata {
        kind: ContainModuleKind::Transport,
        slots: Some(8),
        ..Default::default()
    };
    logic.definitions.templates.insert("WALK_AIR_T".to_string(), t);
    let mut p = ThingTemplate::new("WALK_AIR_P");
    p.add_kind_of(KindOf::Infantry);
    p.set_health(100.0);
    logic.definitions.templates.insert("WALK_AIR_P".to_string(), p);
    let transport = logic
        .create_object("WALK_AIR_T", Team::USA, Vec3::new(0.0, 20.0, 0.0))
        .unwrap();
    {
        let h = logic.host_object_mut(transport).unwrap();
        h.status.airborne_target = true;
        h.movement.velocity = Vec3::new(12.0, 0.0, 0.0);
    }
    let pax = logic
        .create_object("WALK_AIR_P", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    contain_pair(&mut logic, transport, pax);
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_exit(&[transport]).unwrap() == CommandResult::Success);
    }
    logic.update_ai(&[pax], 1.0 / 30.0).unwrap();
    let rider = logic.host_object(pax).unwrap();
    assert!(rider.transit.contained_by.is_none());
    assert_eq!(rider.ai_state(), AIState::Moving);
    assert!(
        rider.motion.physics_motion.allow_to_fall,
        "C++ onRemoving setAllowToFall when hull is above terrain"
    );
    assert_eq!(
        rider.motion.physics.motive_force_expires, 0,
        "hq-qhzox: default KeepContainerVelocityOnExit is false; airborne must not invent a hull kick"
    );
    assert_eq!(
        rider.motion.physics.pending_velocity_change,
        Vec3::ZERO,
        "hq-qhzox: rider must not inherit Chinook/Helix cruise velocity"
    );
}

#[test]
fn execute_exit_walks_after_occupant_list_cleared() {
    // execute_exit remove_occupant then walks by container id.
    // Must not require contained_by to still be set, and must not Idle-ring.
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("WALK_CLR_T");
    t.add_kind_of(KindOf::Vehicle);
    t.set_health(200.0);
    t.transport.contain_module = ContainModuleMetadata {
        kind: ContainModuleKind::Transport,
        slots: Some(5),
        ..Default::default()
    };
    logic.definitions.templates.insert("WALK_CLR_T".to_string(), t);
    let mut p = ThingTemplate::new("WALK_CLR_P");
    p.add_kind_of(KindOf::Infantry);
    p.set_health(100.0);
    logic.definitions.templates.insert("WALK_CLR_P".to_string(), p);
    let transport = logic
        .create_object("WALK_CLR_T", Team::USA, Vec3::new(6.0, 0.0, 2.0))
        .unwrap();
    let pax = logic
        .create_object("WALK_CLR_P", Team::USA, Vec3::new(7.0, 0.0, 2.0))
        .unwrap();
    contain_pair(&mut logic, transport, pax);
    let _ = logic.unit_command_remove_occupant(transport, pax);
    {
        let (rider, fixture_partition_rider) = logic.host_object_and_partition_mut(pax).unwrap();
        rider.set_contained_by_with_partition_owner(None, true, fixture_partition_rider);
    }
    assert!(logic.unit_command_exit_via_open_contain(pax, transport));
    let hull = logic.host_object(transport).unwrap().get_position();
    let rider = logic.host_object(pax).unwrap();
    assert_eq!(rider.ai_state(), AIState::Moving);
    assert!(rider.status.moving);
    assert!((rider.get_position() - hull).length() < 1.0);
    let dest = rider.movement.target_position.expect("exit dest");
    assert!((dest - hull).length() > 8.0);
}

#[test]
fn execute_exit_tunnel_walks_exit_start_not_idle_drop() {
    // C++ TunnelContain does not override exitObjectViaDoor.
    let mut logic = GameLogic::new();
    let mut tn = ThingTemplate::new("GLATunnelNetwork");
    tn.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(1000.0);
    tn.transport.contain_module = ContainModuleMetadata {
        kind: ContainModuleKind::Tunnel,
        slots: Some(10),
        ..Default::default()
    };
    logic.definitions.templates.insert("GLATunnelNetwork".into(), tn);
    let mut rebel = ThingTemplate::new("GLARebel");
    rebel.add_kind_of(KindOf::Infantry).set_health(100.0);
    logic.definitions.templates.insert("GLARebel".into(), rebel);

    let tunnel = logic
        .create_object("GLATunnelNetwork", Team::GLA, Vec3::new(12.0, 0.0, 4.0))
        .unwrap();
    let pax = logic
        .create_object("GLARebel", Team::GLA, Vec3::new(13.0, 0.0, 4.0))
        .unwrap();
    if let Some(t) = logic.host_object_mut(tunnel) {
        t.set_status_under_construction(false);
        t.work.construction.percent = 1.0;
        let _ = t.add_occupant(pax);
    }
    let frame = logic.timing.frame;
    if let Some((p, partition)) = logic.host_object_and_partition_mut(pax) {
        p.set_contained_by_with_partition_owner(Some(tunnel), true, partition);
        p.set_ai_state(
            AIState::Garrisoned,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    let key = logic.host_object(tunnel).unwrap().tunnel_system_key();
    assert!(logic.economy.infrastructure.tunnel_network.record_enter(key, pax, tunnel));

    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_exit(&[pax]).unwrap() == CommandResult::Success);
    }
    logic.update_ai(&[pax], 1.0 / 30.0).unwrap();
    let hull = logic.host_object(tunnel).unwrap().get_position();
    let rider = logic.host_object(pax).unwrap();
    assert!(rider.transit.contained_by.is_none());
    assert_eq!(rider.ai_state(),
        AIState::Moving,
        "tunnel inventory exit must walk ExitStart/End"
    );
    assert!(rider.status.moving);
    assert!((rider.get_position() - hull).length() < 1.0);
    let dest = rider.movement.target_position.expect("exit dest");
    assert!(
        (dest - hull).length() > 8.0,
        "must path toward ExitEnd, not Idle at the door"
    );
}

#[test]
fn combat_drop_into_rejects_faction_structure() {
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("CD_T6");
    t.add_kind_of(KindOf::Aircraft);
    t.set_health(200.0);
    logic.definitions.templates.insert("CD_T6".into(), t);
    let mut p = ThingTemplate::new("CD_P6");
    p.add_kind_of(KindOf::Infantry);
    p.set_health(100.0);
    logic.definitions.templates.insert("CD_P6".into(), p);
    let mut cc = ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::CommandCenter)
        .add_kind_of(KindOf::Selectable)
        .set_health(2000.0);
    cc.transport.contain_module = ContainModuleMetadata {
        kind: ContainModuleKind::Garrison,
        slots: Some(5),
        admission: ContainAdmission::InfantryOnly,
        ..Default::default()
    };
    logic.definitions.templates.insert("AmericaCommandCenter".into(), cc);
    let transport = logic
        .create_object("CD_T6", Team::USA, Vec3::new(0.0, 100.0, 0.0))
        .unwrap();
    let pax = logic
        .create_object("CD_P6", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    let bldg = logic
        .create_object(
            "AmericaCommandCenter",
            Team::China,
            Vec3::new(40.0, 0.0, 0.0),
        )
        .unwrap();
    {
        let frame = logic.get_current_frame() as u32;
        let t = logic.host_object_mut(transport).unwrap();
        t.install_combat_chinook_transport(frame);
        let _ = t.add_occupant(pax);
    }
    {
        let (p, fixture_partition_p) = logic.host_object_and_partition_mut(pax).unwrap();
        p.set_contained_by_with_partition_owner(Some(transport), true, fixture_partition_p);
    }
    let mut exec = CommandExecutor::new(&mut logic, 0);
    assert!(
        exec.execute_combat_drop(&[transport], &DropTarget::Object(bldg)).unwrap() == CommandResult::InvalidCommand);
}

#[test]
fn combat_drop_hover_uses_geometry_height_plus_min_drop() {
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("CD_T7");
    t.add_kind_of(KindOf::Aircraft);
    t.set_health(200.0);
    logic.definitions.templates.insert("CD_T7".into(), t);
    let mut p = ThingTemplate::new("CD_P7");
    p.add_kind_of(KindOf::Infantry);
    p.set_health(100.0);
    logic.definitions.templates.insert("CD_P7".into(), p);
    logic
        .definitions.templates
        .insert("CD_B7".into(), bunker_template("CD_B7", 80.0, 5));
    let transport = logic
        .create_object("CD_T7", Team::USA, Vec3::new(0.0, 100.0, 0.0))
        .unwrap();
    let pax = logic
        .create_object("CD_P7", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    let bunker = logic
        .create_object("CD_B7", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .unwrap();
    {
        let frame = logic.get_current_frame() as u32;
        let t = logic.host_object_mut(transport).unwrap();
        t.install_combat_chinook_transport(frame);
        let _ = t.add_occupant(pax);
    }
    {
        let (p, fixture_partition_p) = logic.host_object_and_partition_mut(pax).unwrap();
        p.set_contained_by_with_partition_owner(Some(transport), true, fixture_partition_p);
    }
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_combat_drop(&[transport], &DropTarget::Object(bunker)).unwrap() == CommandResult::Success);
    }
    let ai = logic
        .host_object(transport)
        .unwrap()
        .aircraft.chinook_ai
        .as_ref()
        .unwrap();
    assert!(
        (ai.combat_drop_dest_z - 120.0).abs() < 0.01,
        "hover must be geom 80 + MinDropHeight 40, got {}",
        ai.combat_drop_dest_z
    );
}

#[test]
fn regular_chinook_create_installs_transport() {
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("AmericaVehicleChinook");
    t.add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Aircraft)
        .set_health(200.0);
    logic.definitions.templates.insert("AmericaVehicleChinook".into(), t);
    let id = logic
        .create_object(
            "AmericaVehicleChinook",
            Team::USA,
            Vec3::new(0.0, 100.0, 0.0),
        )
        .unwrap();
    let obj = logic.host_object(id).unwrap();
    assert_eq!(obj.transit.passengers.max_transport, 8);
    assert!(obj.can_contain());
    assert!(obj.aircraft.chinook_ai.is_some());
    assert!(!obj.is_combat_chinook_style_container());
    assert!(!obj.aircraft.chinook_ai.as_ref().unwrap().can_issue_attack());
    assert!(!obj.transit.passengers.passengers_allowed_to_fire);
}

#[test]
fn last_rappeller_finish_leaves_do_combat_drop() {
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("CD_T8");
    t.add_kind_of(KindOf::Aircraft);
    t.set_health(200.0);
    logic.definitions.templates.insert("CD_T8".into(), t);
    let mut p = ThingTemplate::new("CD_P8");
    p.add_kind_of(KindOf::Infantry);
    p.set_health(100.0);
    logic.definitions.templates.insert("CD_P8".into(), p);
    let transport = logic
        .create_object("CD_T8", Team::USA, Vec3::new(10.0, 100.0, 10.0))
        .unwrap();
    let pax = logic
        .create_object("CD_P8", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .unwrap();
    {
        let frame = logic.get_current_frame() as u32;
        let t = logic.host_object_mut(transport).unwrap();
        t.install_combat_chinook_transport(frame);
        let _ = t.add_occupant(pax);
        if let Some(ai) = t.aircraft.chinook_ai.as_mut() {
            ai.command_combat_drop([10.0, 10.0, 0.0], None);
            ai.arrive_for_combat_drop();
        }
    }
    {
        let (p, fixture_partition_p) = logic.host_object_and_partition_mut(pax).unwrap();
        p.set_contained_by_with_partition_owner(Some(transport), true, fixture_partition_p);
    }
    assert!(logic.evacuate_container_now(transport, false).unwrap());
    assert_eq!(
        logic
            .host_object(transport)
            .unwrap()
            .aircraft.chinook_ai
            .as_ref()
            .unwrap()
            .flight_status,
        generals_sim::chinook::ChinookFlightStatus::DoingCombatDrop
    );
    assert!(!logic.evacuate_container_now(transport, false).unwrap());
    assert_eq!(
        logic
            .host_object(transport)
            .unwrap()
            .aircraft.chinook_ai
            .as_ref()
            .unwrap()
            .flight_status,
        generals_sim::chinook::ChinookFlightStatus::Flying
    );
}

fn garrison_bunker(
    logic: &mut GameLogic,
    bunker_name: &str,
    ranger_name: &str,
    origin: Vec3,
    evac: Option<u8>,
) -> (ObjectId, ObjectId) {
    let mut bunker_t = ThingTemplate::new(bunker_name);
    bunker_t
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(1000.0);
    bunker_t.transport.contain_module = ContainModuleMetadata {
        kind: ContainModuleKind::Garrison,
        slots: Some(5),
        admission: ContainAdmission::InfantryOnly,
        is_enclosing_container: true,
        ..Default::default()
    };
    bunker_t.geometry.geometry_info.authored = true;
    bunker_t.geometry.geometry_info.major_radius = 20.0;
    bunker_t.geometry.geometry_info.minor_radius = 10.0;
    logic.definitions.templates.insert(bunker_name.to_string(), bunker_t);
    let mut ranger_t = ThingTemplate::new(ranger_name);
    ranger_t
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(120.0);
    ranger_t.transport.transport_slot_count = Some(1);
    logic.definitions.templates.insert(ranger_name.to_string(), ranger_t);
    let bunker = logic.create_object(bunker_name, Team::USA, origin).unwrap();
    if let Some(disp) = evac {
        logic
            .host_object_mut(bunker)
            .unwrap()
            .set_garrison_evac_disposition(disp);
    }
    let ranger = logic
        .create_object(ranger_name, Team::USA, origin + Vec3::new(2.0, 0.0, 0.0))
        .unwrap();
    {
        let t = logic.host_object_mut(bunker).unwrap();
        assert!(t.add_occupant(ranger));
    }
    let frame = logic.timing.frame;
    {
        let (p, fixture_partition_p) = logic.host_object_and_partition_mut(ranger).unwrap();
        p.set_contained_by_with_partition_owner(Some(bunker), true, fixture_partition_p);
        p.set_ai_state(
            AIState::Garrisoned,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    (bunker, ranger)
}

#[test]
fn execute_exit_garrison_walks_burst_not_six_unit_ring() {
    let mut logic = GameLogic::new();
    let origin = Vec3::new(10.0, 0.0, 20.0);
    let (bunker, ranger) = garrison_bunker(&mut logic, "EXIT_GB", "EXIT_GR", origin, None);
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_exit(&[bunker]).unwrap() == CommandResult::Success);
    }
    logic.update_ai(&[ranger], 1.0 / 30.0).unwrap();
    let r = logic.host_object(ranger).unwrap();
    assert!(r.transit.contained_by.is_none());
    assert!(
        matches!(r.ai_state(), AIState::Moving),
        "Evacuate/Exit on a garrison must walk, not Idle on a 6-unit ring"
    );
    assert!(r.status.moving);
    let dest = r.movement.target_position.expect("burst dest");
    assert!(
        (dest - origin).length() > 8.0,
        "burst dest must leave the building, not a 6-unit ring: dest={dest:?}"
    );
    let drop_ring = (r.get_position() - origin).length();
    assert!(
        drop_ring < 2.0,
        "enclosing burst snaps to building origin, not a 6-unit teleport: pos={:?}",
        r.get_position()
    );
}

#[test]
fn execute_evacuate_garrison_walks_burst_not_six_unit_ring() {
    let mut logic = GameLogic::new();
    let origin = Vec3::new(4.0, 0.0, 8.0);
    let (bunker, ranger) = garrison_bunker(&mut logic, "EVAC_GB", "EVAC_GR", origin, None);
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_evacuate(&[bunker]).expect("evacuate command") == CommandResult::Success);
    }
    logic.update_ai(&[ranger], 1.0 / 30.0).unwrap();
    let r = logic.host_object(ranger).unwrap();
    assert!(r.transit.contained_by.is_none());
    assert_eq!(r.ai_state(), AIState::Moving);
    let dest = r.movement.target_position.expect("evac dest");
    assert!(
        (dest - origin).length() > 8.0,
        "Evacuate button must burst-walk, not a 6-unit ring: dest={dest:?}"
    );
    let delta = r.get_position() - origin;
    let horizontal_from_origin = (delta.x * delta.x + delta.z * delta.z).sqrt();
    assert!(
        horizontal_from_origin < 2.0 || (horizontal_from_origin - 20.0).abs() < 2.0,
        "enclosing burst must start at the center or a C++ cliff-bunker front/back candidate, never a six-unit ring: pos={:?}",
        r.get_position()
    );
}

#[test]
fn execute_evacuate_marks_stealth_garrison_detected() {
    let mut logic = GameLogic::new();
    let origin = Vec3::new(6.0, 0.0, 4.0);
    let mut bunker_t = ThingTemplate::new("EVAC_SG_B");
    bunker_t
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(1000.0);
    bunker_t.transport.contain_module = ContainModuleMetadata {
        kind: ContainModuleKind::Garrison,
        slots: Some(5),
        admission: ContainAdmission::InfantryOnly,
        is_enclosing_container: true,
        ..Default::default()
    };
    logic.definitions.templates.insert("EVAC_SG_B".into(), bunker_t);
    let mut ninja_t = ThingTemplate::new("EVAC_SG_N");
    ninja_t
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::StealthGarrison)
        .set_health(120.0);
    ninja_t.stealth.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        stealth_delay_frames: 30,
        ..Default::default()
    });
    ninja_t.transport.transport_slot_count = Some(1);
    logic.definitions.templates.insert("EVAC_SG_N".into(), ninja_t);
    let bunker = logic.create_object("EVAC_SG_B", Team::USA, origin).unwrap();
    let ninja = logic
        .create_object("EVAC_SG_N", Team::USA, origin + Vec3::new(2.0, 0.0, 0.0))
        .unwrap();
    {
        let t = logic.host_object_mut(bunker).unwrap();
        assert!(t.add_occupant(ninja));
    }
    let frame = logic.timing.frame;
    {
        let (n, fixture_partition_n) = logic.host_object_and_partition_mut(ninja).unwrap();
        n.set_contained_by_with_partition_owner(Some(bunker), true, fixture_partition_n);
        n.set_ai_state(
            AIState::Garrisoned,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        n.set_status_stealthed(true);
        n.sensors.stealth_update.allowed_frame = 0;
        n.set_status_detected(false);
    }
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(
            exec.execute_evacuate(&[bunker]).expect("evacuate command") == CommandResult::Success);
    }
    logic.update_ai(&[ninja], 1.0 / 30.0).unwrap();
    assert_eq!(logic.host_object(ninja).unwrap().sensors.stealth_update.detection_expires_frame, 30);
    logic.timing.frame = 1;
    logic.update_stealth_and_detection().unwrap();
    let n = logic.host_object(ninja).unwrap();
    assert!(n.transit.contained_by.is_none());
    assert!(
        n.status.detected,
        "C++ markAllPassengersDetected must destalth STEALTH_GARRISON on Evac"
    );
}

#[test]
fn execute_exit_garrison_occupant_inventory_walks_burst() {
    // C++ MSG_EXIT / Command_StructureExit: occupant argument, not the bunker.
    let mut logic = GameLogic::new();
    let origin = Vec3::new(30.0, 0.0, 12.0);
    let (_bunker, ranger) = garrison_bunker(&mut logic, "EXIT_GO", "EXIT_GOR", origin, None);
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_exit(&[ranger]).unwrap() == CommandResult::Success);
    }
    logic.update_ai(&[ranger], 1.0 / 30.0).unwrap();
    let r = logic.host_object(ranger).unwrap();
    assert!(r.transit.contained_by.is_none());
    assert_eq!(r.ai_state(), AIState::Moving);
    let dest = r.movement.target_position.expect("inventory dest");
    assert!(
        (dest - origin).length() > 8.0,
        "inventory Exit must burst-walk: dest={dest:?}"
    );
}

#[test]
fn execute_exit_garrison_respects_evac_left() {
    let mut logic = GameLogic::new();
    let (bunker, ranger) = garrison_bunker(&mut logic, "EXIT_GL", "EXIT_GLR", Vec3::ZERO, Some(1));
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_exit(&[bunker]).unwrap() == CommandResult::Success);
    }
    logic.update_ai(&[ranger], 1.0 / 30.0).unwrap();
    let r = logic.host_object(ranger).unwrap();
    assert!(matches!(r.ai_state(), AIState::Moving));
    let dest = r.movement.target_position.expect("left dest");
    assert!(
        dest.z.abs() >= 50.0,
        "EVAC_TO_LEFT must spread along the side (minor*10), not a 6-unit ring: dest={dest:?}"
    );
    assert!(
        dest.z > 0.0,
        "EVAC_TO_LEFT walk-to is +minor*10 in local Y: dest={dest:?}"
    );
}

#[test]
fn execute_exit_garrison_respects_evac_right() {
    let mut logic = GameLogic::new();
    let (bunker, ranger) =
        garrison_bunker(&mut logic, "EXIT_GRT", "EXIT_GRTR", Vec3::ZERO, Some(2));
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_exit(&[bunker]).unwrap() == CommandResult::Success);
    }
    logic.update_ai(&[ranger], 1.0 / 30.0).unwrap();
    let r = logic.host_object(ranger).unwrap();
    assert!(matches!(r.ai_state(), AIState::Moving));
    let dest = r.movement.target_position.expect("right dest");
    assert!(
        dest.z.abs() >= 50.0,
        "EVAC_TO_RIGHT must spread along the side (minor*10): dest={dest:?}"
    );
    assert!(
        dest.z < 0.0,
        "EVAC_TO_RIGHT walk-to is -minor*10 in local Y: dest={dest:?}"
    );
}

#[test]
fn execute_exit_garrison_walks_without_garrisoned_ai_state() {
    // Contain-module classification, not only AIState::Garrisoned.
    let mut logic = GameLogic::new();
    let origin = Vec3::new(1.0, 0.0, 1.0);
    let (bunker, ranger) = garrison_bunker(&mut logic, "EXIT_GI", "EXIT_GIR", origin, None);
    let frame = logic.timing.frame;
    logic.host_object_mut(ranger).unwrap().set_ai_state(
        AIState::Idle,
        frame,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_exit(&[bunker]).unwrap() == CommandResult::Success);
    }
    logic.update_ai(&[ranger], 1.0 / 30.0).unwrap();
    let r = logic.host_object(ranger).unwrap();
    assert_eq!(r.ai_state(), AIState::Moving);
    let dest = r.movement.target_position.expect("idle-ai dest");
    assert!(
        (dest - origin).length() > 8.0,
        "is_garrison_contain must still burst-walk: dest={dest:?}"
    );
}

#[test]
fn open_contain_exit_ignores_collisions_for_one_second() {
    let mut logic = GameLogic::new();
    logic.timing.frame = 12;
    let mut t = ThingTemplate::new("IGN_T");
    t.add_kind_of(KindOf::Vehicle);
    t.set_health(200.0);
    t.transport.contain_module = ContainModuleMetadata {
        kind: ContainModuleKind::Transport,
        slots: Some(5),
        ..Default::default()
    };
    logic.definitions.templates.insert("IGN_T".to_string(), t);
    let mut p = ThingTemplate::new("IGN_P");
    p.add_kind_of(KindOf::Infantry);
    p.set_health(100.0);
    logic.admit_default_locomotors_if_unadmitted();
    p.set_locomotor_name(crate::game_logic::locomotor_bootstrap::BASIC_HUMAN_LOCOMOTOR);
    logic.definitions.templates.insert("IGN_P".to_string(), p);
    let transport = logic
        .create_object("IGN_T", Team::USA, Vec3::new(6.0, 0.0, 2.0))
        .unwrap();
    let pax = logic
        .create_object("IGN_P", Team::USA, Vec3::new(7.0, 0.0, 2.0))
        .unwrap();
    contain_pair(&mut logic, transport, pax);
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(exec.execute_exit(&[pax]).unwrap() == CommandResult::Success);
    }
    assert_eq!(logic.host_object(pax).unwrap().transit.contained_by, Some(transport));
    assert_eq!(logic.host_object(pax).unwrap().ai_state(), AIState::Exiting);
    logic.update_ai(&[pax], 1.0 / 30.0).unwrap();
    let rider = logic.host_object(pax).unwrap();
    assert_eq!(rider.motion.collision.collision_interaction.ignore_collisions_with, None);
    assert_eq!(rider.motion.collision.ignore_collisions_until_frame, 42);
}

#[test]
fn enter_from_container_does_not_yank_occupant() {
    let mut logic = GameLogic::new();
    let origin_a = Vec3::new(0.0, 0.0, 0.0);
    let origin_b = Vec3::new(80.0, 0.0, 0.0);
    let (bunker_a, ranger) = garrison_bunker(&mut logic, "YANK_A", "YANK_R", origin_a, None);
    let (bunker_b, _) = garrison_bunker(&mut logic, "YANK_B", "YANK_R2", origin_b, None);
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        let _ = exec.execute_enter(&[ranger], bunker_b);
    }
    let rider = logic.host_object(ranger).unwrap();
    assert_eq!(rider.transit.contained_by, Some(bunker_a));
    assert!(
        logic
            .host_object(bunker_a)
            .unwrap()
            .contained_units()
            .contains(&ranger)
    );
    assert!(
        !logic
            .host_object(bunker_b)
            .unwrap()
            .contained_units()
            .contains(&ranger)
    );
    assert_ne!(rider.ai_state(), AIState::Entering);
}

#[test]
fn railed_evacuate_uses_dock_unload_not_open_contain_walk() {
    let mut logic = GameLogic::new();
    admit_railed_ferry(&mut logic, "RAIL_F", "RAIL_P");
    let ferry = logic
        .create_object("RAIL_F", Team::USA, Vec3::new(4.0, 0.0, 0.0))
        .unwrap();
    let pax = logic
        .create_object("RAIL_P", Team::USA, Vec3::new(5.0, 0.0, 0.0))
        .unwrap();
    contain_pair(&mut logic, ferry, pax);
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(
            exec.execute_evacuate(&[ferry]).expect("evacuate command") == CommandResult::Success);
    }
    let rider = logic.host_object(pax).unwrap();
    let hull = logic.host_object(ferry).unwrap().get_position();
    assert!(rider.transit.contained_by.is_none());
    assert!(rider.is_held_disabled());
    assert!((rider.get_position() - hull).length() < 0.01);
    assert_eq!(rider.motion.collision.ignore_collisions_until_frame, 0);
    // RailedTransportDockUpdate::unloadAll/unloadNext (RailedTransportDockUpdate.cpp:193-202,
    // 428-494) track the rider in m_unloadingObjectID with m_unloadCount = UNLOAD_ALL;
    // the base DockUpdate active-docker slot is not involved.
    let dock = &logic.host_object(ferry).unwrap().transit.railed_dock;
    assert_eq!(dock.unloading.as_ref().map(|rider| rider.id), Some(pax));
    assert_eq!(dock.unload_count, -1);
    assert_eq!(logic.host_object(ferry).unwrap().work.docking.active_docker, None);
}

#[test]
fn railed_evacuate_refuses_while_in_transit() {
    let mut logic = GameLogic::new();
    admit_railed_ferry(&mut logic, "RAIL_FT", "RAIL_PT");
    let ferry = logic
        .create_object("RAIL_FT", Team::USA, Vec3::new(4.0, 0.0, 0.0))
        .unwrap();
    let pax = logic
        .create_object("RAIL_PT", Team::USA, Vec3::new(5.0, 0.0, 0.0))
        .unwrap();
    contain_pair(&mut logic, ferry, pax);
    logic.host_object_mut(ferry).unwrap().transit.railed_transit.in_transit = true;
    {
        let mut exec = CommandExecutor::new(&mut logic, 0);
        assert!(
            exec.execute_evacuate(&[ferry]).expect("evacuate command") == CommandResult::InvalidCommand);
    }
    assert_eq!(logic.host_object(pax).unwrap().transit.contained_by, Some(ferry));
}
