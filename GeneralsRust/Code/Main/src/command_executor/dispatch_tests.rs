use crate::command_executor::validate::*;
use crate::command_executor::{CommandExecutor, leftover::*};
use crate::command_system::ModifierKeys;
use crate::command_system::{
    CommandResult, CommandType, DropTarget, GameCommand, GuardTarget, PowerTarget,
    SpecialPowerType, WeaponSlot, WeaponTarget,
};
use crate::game_logic::Player;
use crate::game_logic::game_logic::AudioEventRequest;
use crate::game_logic::{
    AIState, GameLogic, KindOf, ObjectId, ObjectType, PendingSpecialAbility, Resources, Team,
    radar_notifications::RadarKind,
};
use crate::localization;
use crate::ui::audio::translate_audio_event;
use game_engine::common::ascii_string::AsciiString;
use glam::Vec3 as LogicCoord3D;
use glam::Vec3;
use log::{debug, warn};
use std::collections::{HashMap, HashSet};
use std::time::SystemTime;

fn command(player_id: u32, command_type: CommandType, selected: Vec<ObjectId>) -> GameCommand {
    GameCommand {
        command_type,
        player_id,
        command_id: 1,
        timestamp: SystemTime::now(),
        selected_units: selected,
        modifier_keys: ModifierKeys::default(),
    }
}

fn damage_for_fixture(logic: &mut GameLogic, id: ObjectId, amount: f32) {
    let (object, health_events) = logic.host_object_and_health_events_mut(id).unwrap();
    let _ = object.take_damage(amount, 0, health_events);
}

#[test]
fn switch_weapons_locks_button_slot() {
    let mut logic = GameLogic::new();
    logic
        .get_players_mut()
        .insert(0, Player::new(0, Team::USA, "P0", true));
    let mut tpl = crate::game_logic::ThingTemplate::new("HumveeSW");
    tpl.set_health(200.0);
    logic.definitions.templates.insert("HumveeSW".into(), tpl);
    let id = logic
        .create_object_for_player("HumveeSW", 0, Vec3::ZERO)
        .expect("unit");
    {
        let unit = logic.host_object_mut(id).expect("obj");
        unit.armament.weapon = Some(crate::game_logic::Weapon {
            damage: 1.0,
            range: 10.0,
            ..crate::game_logic::Weapon::default()
        });
        unit.armament.secondary_weapon = Some(Box::new(crate::game_logic::Weapon {
            damage: 5.0,
            range: 20.0,
            ..crate::game_logic::Weapon::default()
        }));
        unit.armament.firing.active_weapon_slot = 0;
    }
    let result = CommandExecutor::new(&mut logic, 0)
        .execute_command(command(0, CommandType::SwitchWeapons { slot: 1 }, vec![id]))
        .expect("exec");
    assert!(result == CommandResult::Success);
    let unit = logic.host_object(id).expect("obj");
    assert_eq!(unit.armament.firing.weapon_lock_slot, 1);
    assert_eq!(unit.armament.firing.active_weapon_slot, 1);
}

#[test]
fn enable_retaliation_reaches_host_player() {
    let mut logic = GameLogic::new();
    logic
        .get_players_mut()
        .insert(0, Player::new(0, Team::USA, "P0", true));
    assert!(
        !logic
            .get_player(0)
            .unwrap()
            .logical_retaliation_mode_enabled
    );
    let result = CommandExecutor::new(&mut logic, 0)
        .execute_command(command(
            0,
            CommandType::EnableRetaliationMode {
                player_index: 0,
                enabled: true,
            },
            vec![],
        ))
        .expect("exec");
    assert!(result == CommandResult::Success);
    assert!(
        logic
            .get_player(0)
            .unwrap()
            .logical_retaliation_mode_enabled
    );
}

#[test]
fn dispatch_tick_posts_enable_retaliation() {
    let mut logic = GameLogic::new();
    logic
        .get_players_mut()
        .insert(0, Player::new(0, Team::USA, "P0", true));
    assert!(logic.select_local_player(Some(0)));
    logic.timing.frame = 30;
    let peer = GameLogic::new();
    peer.services.world_services
        .common()
        .system
        .runtime_global_data
        .write()
        .controls.client_retaliation_mode_enabled = false;
    logic.services.world_services
        .common()
        .system
        .runtime_global_data
        .write()
        .controls.client_retaliation_mode_enabled = true;
    peer.with_own_services(|| logic.dispatch_tick());
    assert!(logic.has_pending_commands());
    logic.process_commands();
    assert!(
        logic
            .get_player(0)
            .unwrap()
            .logical_retaliation_mode_enabled
    );
}

#[test]
fn self_destruct_transfers_to_living_ally() {
    let mut logic = GameLogic::new();
    let mut p0 = Player::new(0, Team::USA, "P0", true);
    let mut p1 = Player::new(1, Team::USA, "P1", false);
    p0.alliance_team = 1;
    p1.alliance_team = 1;
    p0.resources.supplies = 4_000;
    p1.resources.supplies = 1_000;
    logic.add_player(p0);
    logic.add_player(p1);
    let mut tpl = crate::game_logic::ThingTemplate::new("RangerSD");
    tpl.set_health(100.0);
    logic.definitions.templates.insert("RangerSD".into(), tpl);
    let id = logic
        .create_object_for_player("RangerSD", 0, Vec3::ZERO)
        .expect("unit");
    // C++ GameLogicDispatch.cpp:1773-1777: an ally for whom
    // hasSinglePlayerBeenDefeated() is true is skipped, so the receiving
    // ally must own at least one object to be a living transfer target.
    let ally_unit = logic
        .create_object_for_player("RangerSD", 1, Vec3::ZERO)
        .expect("ally unit");
    if let Some(obj) = logic.host_object_mut(ally_unit) {
        obj.owner_player_id = Some(1);
    }
    let result = CommandExecutor::new(&mut logic, 0)
        .execute_command(command(
            0,
            CommandType::SelfDestruct {
                transfer_to_ally: true,
            },
            vec![],
        ))
        .expect("exec");
    assert!(result == CommandResult::Success);
    assert!(!logic.get_player(0).unwrap().is_alive);
    assert_eq!(logic.host_object(id).unwrap().owner_player_id, Some(1));
    assert_eq!(logic.get_player(0).unwrap().effective_supplies(), 0);
    assert_eq!(logic.get_player(1).unwrap().effective_supplies(), 5_000);
}

#[test]
fn self_destruct_without_ally_wipes_cash() {
    let mut logic = GameLogic::new();
    let mut p0 = Player::new(0, Team::USA, "P0", true);
    p0.resources.supplies = 2_500;
    logic.get_players_mut().insert(0, p0);
    let result = CommandExecutor::new(&mut logic, 0)
        .execute_command(command(
            0,
            CommandType::SelfDestruct {
                transfer_to_ally: false,
            },
            vec![],
        ))
        .expect("exec");
    assert!(result == CommandResult::Success);
    assert!(!logic.get_player(0).unwrap().is_alive);
    assert_eq!(logic.get_player(0).unwrap().effective_supplies(), 0);
}

#[test]
fn view_command_center_uses_own_player_not_same_faction() {
    // C++ viewCommandCenter iterates localPlayer objects only.
    let mut logic = GameLogic::new();
    logic
        .get_players_mut()
        .insert(0, Player::new(0, Team::USA, "P0", true));
    logic
        .get_players_mut()
        .insert(1, Player::new(1, Team::USA, "P1", false));
    let mut cc = crate::game_logic::ThingTemplate::new("AmericaCommandCenter");
    cc.add_kind_of(KindOf::CommandCenter)
        .add_kind_of(KindOf::Structure)
        .set_health(1000.0);
    logic.definitions.templates.insert("AmericaCommandCenter".into(), cc);
    let mine = logic
        .create_object_for_player("AmericaCommandCenter", 0, Vec3::new(10.0, 0.0, 10.0))
        .expect("own CC");
    let theirs = logic
        .create_object_for_player("AmericaCommandCenter", 1, Vec3::new(500.0, 0.0, 500.0))
        .expect("enemy CC");
    let _ = (mine, theirs);
    let mine_pos = logic
        .player_command_center_position(0)
        .expect("own CC pose");
    assert!((mine_pos.x - 10.0).abs() < 0.1);
    assert!((mine_pos.z - 10.0).abs() < 0.1);
    let theirs_pos = logic.player_command_center_position(1).expect("p1 CC pose");
    assert!((theirs_pos.x - 500.0).abs() < 0.1);
}

#[test]
fn place_beacon_spawns_world_object_and_respects_cap() {
    let mut logic = GameLogic::new();
    logic
        .get_players_mut()
        .insert(0, Player::new(0, Team::USA, "P0", true));
    let loc = Vec3::new(10.0, 0.0, 12.0);
    let result = CommandExecutor::new(&mut logic, 0)
        .execute_command(command(
            0,
            CommandType::PlaceBeacon {
                location: loc,
                text: "here".into(),
            },
            vec![],
        ))
        .expect("exec");
    assert!(result == CommandResult::Success);
    let beacons: Vec<_> = logic
        .host_objects()
        .registered()
        .filter(|(_, o)| o.identity.template_name.to_ascii_lowercase().contains("beacon"))
        .map(|(id, _)| *id)
        .collect();
    assert_eq!(beacons.len(), 1);
    assert_eq!(
        host_beacon_caption(&logic, beacons[0]).as_deref(),
        Some("here")
    );

    let max = host_max_beacons_per_player(&logic).max(1);
    for i in 1..max {
        let r = CommandExecutor::new(&mut logic, 0)
            .execute_command(command(
                0,
                CommandType::PlaceBeacon {
                    location: Vec3::new(20.0 + i as f32, 0.0, 0.0),
                    text: String::new(),
                },
                vec![],
            ))
            .expect("exec");
        assert!(r == CommandResult::Success);
    }
    let overflow = CommandExecutor::new(&mut logic, 0)
        .execute_command(command(
            0,
            CommandType::PlaceBeacon {
                location: Vec3::new(99.0, 0.0, 99.0),
                text: String::new(),
            },
            vec![],
        ))
        .expect("exec");
    assert_eq!(overflow, CommandResult::InvalidCommand);
}

#[test]
fn set_beacon_text_updates_selected_caption() {
    let mut logic = GameLogic::new();
    logic
        .get_players_mut()
        .insert(0, Player::new(0, Team::USA, "P0", true));
    CommandExecutor::new(&mut logic, 0)
        .execute_command(command(
            0,
            CommandType::PlaceBeacon {
                location: Vec3::new(4.0, 0.0, 5.0),
                text: String::new(),
            },
            vec![],
        ))
        .unwrap();
    let id = logic
        .host_objects()
        .registered()
        .find(|(_, o)| o.identity.template_name.to_ascii_lowercase().contains("beacon"))
        .map(|(id, _)| *id)
        .expect("beacon");
    let result = CommandExecutor::new(&mut logic, 0)
        .execute_command(command(
            0,
            CommandType::SetBeaconText { text: "go".into() },
            vec![id],
        ))
        .expect("exec");
    assert!(result == CommandResult::Success);
    assert_eq!(host_beacon_caption(&logic, id).as_deref(), Some("go"));
}

#[test]
fn enemy_place_hides_drawable_and_skips_placement_highlight() {
    let mut logic = GameLogic::new();
    logic
        .get_players_mut()
        .insert(0, Player::new(0, Team::USA, "Local", true));
    let mut enemy = Player::new(1, Team::GLA, "Enemy", false);
    enemy.alliance_team = 2;
    logic.get_players_mut().insert(1, enemy);
    logic.get_players_mut().get_mut(&0).unwrap().alliance_team = 1;
    assert!(logic.select_local_player(Some(0)));
    let result = CommandExecutor::new(&mut logic, 1)
        .execute_command(command(
            1,
            CommandType::PlaceBeacon {
                location: Vec3::new(30.0, 0.0, 40.0),
                text: String::new(),
            },
            vec![],
        ))
        .expect("exec");
    assert!(result == CommandResult::Success);
    let id = logic
        .host_objects()
        .registered()
        .find(|(_, o)| o.identity.template_name.to_ascii_lowercase().contains("beacon"))
        .map(|(id, _)| *id)
        .expect("beacon");
    assert!(host_beacon_is_hidden(&logic, id));
    assert!(logic.host_object(id).unwrap().display.appearance.drawable_hidden);
    assert!(
        logic.recent_beacons().is_empty(),
        "hidden enemy beacons must not request placement highlighting"
    );
}

#[test]
fn remove_beacon_empty_selection_is_noop_and_silent() {
    let mut logic = GameLogic::new();
    logic
        .get_players_mut()
        .insert(0, Player::new(0, Team::USA, "P0", true));
    CommandExecutor::new(&mut logic, 0)
        .execute_command(command(
            0,
            CommandType::PlaceBeacon {
                location: Vec3::new(8.0, 0.0, 9.0),
                text: String::new(),
            },
            vec![],
        ))
        .unwrap();
    let before = logic
        .host_objects()
        .registered_values()
        .filter(|o| o.identity.template_name.to_ascii_lowercase().contains("beacon"))
        .count();
    let audio_before = logic.queued_audio_events.len();
    let result = CommandExecutor::new(&mut logic, 0)
        .execute_command(command(0, CommandType::RemoveBeacon, vec![]))
        .expect("exec");
    assert!(result == CommandResult::InvalidCommand);
    let after = logic
        .host_objects()
        .registered_values()
        .filter(|o| o.identity.template_name.to_ascii_lowercase().contains("beacon"))
        .count();
    assert_eq!(before, after);
    assert_eq!(logic.queued_audio_events.len(), audio_before);
}

#[test]
fn remove_selected_beacon_is_silent() {
    let mut logic = GameLogic::new();
    logic
        .get_players_mut()
        .insert(0, Player::new(0, Team::USA, "P0", true));
    CommandExecutor::new(&mut logic, 0)
        .execute_command(command(
            0,
            CommandType::PlaceBeacon {
                location: Vec3::new(8.0, 0.0, 9.0),
                text: String::new(),
            },
            vec![],
        ))
        .unwrap();
    let id = logic
        .host_objects()
        .registered()
        .find(|(_, o)| o.identity.template_name.to_ascii_lowercase().contains("beacon"))
        .map(|(id, _)| *id)
        .expect("beacon");
    let audio_before = logic.queued_audio_events.len();
    let result = CommandExecutor::new(&mut logic, 0)
        .execute_command(command(0, CommandType::RemoveBeacon, vec![id]))
        .expect("exec");
    assert!(result == CommandResult::Success);
    assert_eq!(logic.queued_audio_events.len(), audio_before);
    assert!(logic.host_object(id).is_none() || !logic.host_object(id).unwrap().is_alive());
}

#[test]
fn beacon_client_update_pulses_after_frequency() {
    let mut logic = GameLogic::new();
    logic
        .get_players_mut()
        .insert(0, Player::new(0, Team::USA, "P0", true));
    CommandExecutor::new(&mut logic, 0)
        .execute_command(command(
            0,
            CommandType::PlaceBeacon {
                location: Vec3::new(11.0, 0.0, 12.0),
                text: String::new(),
            },
            vec![],
        ))
        .unwrap();
    tick_live_beacon_client_updates(&mut logic);
    logic.timing.frame = logic.timing.frame.saturating_add(31);
    tick_live_beacon_client_updates(&mut logic);
    let radar = logic.radar();
    assert!(
        radar.get_active_events().iter().any(|e| e.event_type
            == game_engine::common::system::radar::RadarEventType::BeaconPulse
            || e.event_type == game_engine::common::system::radar::RadarEventType::Information),
        "visible beacon must pulse or have place INFORMATION"
    );
}

#[test]
fn place_beacon_button_greys_at_max() {
    let mut logic = GameLogic::new();
    logic
        .get_players_mut()
        .insert(0, Player::new(0, Team::USA, "P0", true));
    assert!(host_local_player_can_place_beacon(&logic, 0));
    let max = host_max_beacons_per_player(&logic).max(1);
    for i in 0..max {
        CommandExecutor::new(&mut logic, 0)
            .execute_command(command(
                0,
                CommandType::PlaceBeacon {
                    location: Vec3::new(i as f32 * 5.0, 0.0, 0.0),
                    text: String::new(),
                },
                vec![],
            ))
            .unwrap();
    }
    assert!(!host_local_player_can_place_beacon(&logic, 0));
}

#[test]
fn repair_mid_build_keeps_pending_build_and_idle_resumes() {
    // C++ DozerAIUpdate.cpp:1948 newTask slots + 1314 isBuildMostImportant.
    use crate::game_logic::ThingTemplate;
    let mut logic = GameLogic::new();
    logic.timing.frame = 10;
    logic
        .get_players_mut()
        .insert(0, Player::new(0, Team::USA, "P0", true));
    let mut dozer_tpl = ThingTemplate::new("DozerParkBuild");
    dozer_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Dozer)
        .add_kind_of(KindOf::Worker)
        .set_health(300.0);
    logic.definitions.templates.insert("DozerParkBuild".into(), dozer_tpl);
    let mut bld = ThingTemplate::new("ScaffoldParkBuild");
    bld.add_kind_of(KindOf::Structure).set_health(500.0);
    logic
        .definitions.templates
        .insert("ScaffoldParkBuild".into(), bld.clone());
    logic.definitions.templates.insert("DamagedParkBuild".into(), bld);
    let dozer = logic
        .create_object_for_player("DozerParkBuild", 0, Vec3::ZERO)
        .expect("dozer");
    let scaffold = logic
        .create_object_for_player("ScaffoldParkBuild", 0, Vec3::new(20.0, 0.0, 0.0))
        .expect("scaffold");
    let damaged = logic
        .create_object_for_player("DamagedParkBuild", 0, Vec3::new(40.0, 0.0, 0.0))
        .expect("damaged");
    {
        let sc = logic.host_object_mut(scaffold).expect("sc");
        sc.status.under_construction = true;
        sc.work.construction.builder_id = Some(dozer);
    }
    damage_for_fixture(&mut logic, damaged, 200.0);
    assert!(logic.dozer_new_task_build(dozer, scaffold).expect("park BUILD"));
    let frame = logic.timing.frame;
    {
        let dz = logic.host_object_mut(dozer).expect("dz");
        dz.targeting.target = Some(scaffold);
        dz.set_ai_state(
            AIState::Constructing,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        // Mid-build: primary has entered BUILD even though newTask resets current.
        dz.work.dozer_tasks.enter_primary_task(
            generals_sim::dozer::DozerTask::Build,
        );
    }
    logic.timing.frame = 11; // REPAIR must outrank same-frame BUILD for getMostRecentCommand
    let result = CommandExecutor::new(&mut logic, 0)
        .execute_command(command(
            0,
            CommandType::Repair { target_id: damaged },
            vec![dozer],
        ))
        .expect("exec");
    assert!(result == CommandResult::Success);
    {
        let dz = logic.host_object(dozer).expect("dz");
        // newTask parks REPAIR and keeps BUILD; primary pick enters on Idle update.
        assert_eq!(
            dz.dozer_task_build_target(),
            Some(scaffold),
            "REPAIR must keep BUILD pending"
        );
        assert_eq!(dz.dozer_task_repair_target(), Some(damaged));
    }
    let frame = logic.timing.frame;
    if let Some((dz, _)) = logic.host_object_and_partition_mut(dozer) {
        dz.clear_target(&mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
        dz.set_ai_state(
            AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    assert!(
        logic.dozer_idle_resume_pending_build(dozer),
        "idle isRepairMostImportant must resume parked REPAIR first"
    );
    {
        let dz = logic.host_object(dozer).expect("dz");
        assert_eq!(dz.ai_state(), AIState::Repairing);
        assert_eq!(dz.targeting.target, Some(damaged));
        assert_eq!(dz.dozer_task_build_target(), Some(scaffold));
        assert_eq!(dz.dozer_task_repair_target(), Some(damaged));
    }
    logic.dozer_internal_task_complete(dozer, true);
    let frame = logic.timing.frame;
    if let Some((dz, partition)) = logic.host_object_and_partition_mut(dozer) {
        dz.clear_target(&mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
        dz.set_ai_state(
            AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    assert!(
        logic.dozer_idle_resume_pending_build(dozer),
        "idle isBuildMostImportant must resume parked BUILD"
    );
    let dz = logic.host_object(dozer).expect("dz");
    assert_eq!(dz.ai_state(), AIState::Constructing);
    assert_eq!(dz.targeting.target, Some(scaffold));
    assert_eq!(dz.dozer_task_build_target(), Some(scaffold));
}

#[test]
fn same_frame_build_repair_tie_resumes_build() {
    // C++ getMostRecentCommand uses `order_frame > mostRecentFrame`,
    // so BUILD (walked first) wins a same-frame BUILD+REPAIR tie.
    use crate::game_logic::ThingTemplate;
    let mut logic = GameLogic::new();
    logic.timing.frame = 10;
    logic
        .get_players_mut()
        .insert(0, Player::new(0, Team::USA, "P0", true));
    let mut dozer_tpl = ThingTemplate::new("DozerSameFrameTie");
    dozer_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Dozer)
        .add_kind_of(KindOf::Worker)
        .set_health(300.0);
    logic
        .definitions.templates
        .insert("DozerSameFrameTie".into(), dozer_tpl);
    let mut bld = ThingTemplate::new("ScaffoldSameFrameTie");
    bld.add_kind_of(KindOf::Structure).set_health(500.0);
    logic
        .definitions.templates
        .insert("ScaffoldSameFrameTie".into(), bld.clone());
    logic.definitions.templates.insert("DamagedSameFrameTie".into(), bld);
    let dozer = logic
        .create_object_for_player("DozerSameFrameTie", 0, Vec3::ZERO)
        .expect("dozer");
    let scaffold = logic
        .create_object_for_player("ScaffoldSameFrameTie", 0, Vec3::new(20.0, 0.0, 0.0))
        .expect("scaffold");
    let damaged = logic
        .create_object_for_player("DamagedSameFrameTie", 0, Vec3::new(40.0, 0.0, 0.0))
        .expect("damaged");
    {
        let sc = logic.host_object_mut(scaffold).expect("sc");
        sc.status.under_construction = true;
        sc.work.construction.builder_id = Some(dozer);
    }
    damage_for_fixture(&mut logic, damaged, 200.0);
    let _ = logic.dozer_new_task_build(dozer, scaffold);
    let _ = logic.dozer_new_task_repair(dozer, damaged);
    {
        let dz = logic.host_object(dozer).expect("dz");
        assert_eq!(
            dz.work.dozer_tasks.requests[0].order_frame,
            dz.work.dozer_tasks.requests[1].order_frame
        );
        assert_eq!(dz.dozer_task_build_target(), Some(scaffold));
        assert_eq!(dz.dozer_task_repair_target(), Some(damaged));
    }
    let frame = logic.timing.frame;
    if let Some((dz, partition)) = logic.host_object_and_partition_mut(dozer) {
        dz.clear_target(&mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
        dz.set_ai_state(
            AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    assert!(
        logic.dozer_idle_resume_pending_build(dozer),
        "hq-ylhfz: same-frame BUILD+REPAIR must resume BUILD"
    );
    let dz = logic.host_object(dozer).expect("dz");
    assert_eq!(dz.ai_state(), AIState::Constructing);
    assert_eq!(dz.targeting.target, Some(scaffold));
}

#[test]
fn idle_resumes_parked_repair_when_most_recent() {
    // C++ isRepairMostImportant resumes the parked REPAIR slot.
    use crate::game_logic::ThingTemplate;
    let mut logic = GameLogic::new();
    logic.timing.frame = 10;
    logic
        .get_players_mut()
        .insert(0, Player::new(0, Team::USA, "P0", true));
    let mut dozer_tpl = ThingTemplate::new("DozerIdleRepair");
    dozer_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Dozer)
        .add_kind_of(KindOf::Worker)
        .set_health(300.0);
    logic.definitions.templates.insert("DozerIdleRepair".into(), dozer_tpl);
    let mut bld = ThingTemplate::new("DamagedIdleRepair");
    bld.add_kind_of(KindOf::Structure).set_health(500.0);
    logic.definitions.templates.insert("DamagedIdleRepair".into(), bld);
    let dozer = logic
        .create_object_for_player("DozerIdleRepair", 0, Vec3::ZERO)
        .expect("dozer");
    let damaged = logic
        .create_object_for_player("DamagedIdleRepair", 0, Vec3::new(40.0, 0.0, 0.0))
        .expect("damaged");
    damage_for_fixture(&mut logic, damaged, 200.0);
    let _ = logic.dozer_new_task_repair(dozer, damaged);
    let frame = logic.timing.frame;
    if let Some((dz, partition)) = logic.host_object_and_partition_mut(dozer) {
        dz.clear_target(&mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
        dz.set_ai_state(
            AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    assert!(
        logic.dozer_idle_resume_pending_build(dozer),
        "hq-ja2nm: idle isRepairMostImportant must resume parked REPAIR"
    );
    let dz = logic.host_object(dozer).expect("dz");
    assert_eq!(dz.ai_state(), AIState::Repairing);
    assert_eq!(dz.targeting.target, Some(damaged));
    assert_eq!(dz.dozer_task_repair_target(), Some(damaged));
}

#[test]
fn idle_resumes_repair_parked_by_newer_build() {
    // BUILD parks REPAIR; after BUILD is dropped, idle resumes REPAIR.
    use crate::game_logic::ThingTemplate;
    let mut logic = GameLogic::new();
    logic.timing.frame = 8;
    logic
        .get_players_mut()
        .insert(0, Player::new(0, Team::USA, "P0", true));
    let mut dozer_tpl = ThingTemplate::new("DozerParkedRepair");
    dozer_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Dozer)
        .add_kind_of(KindOf::Worker)
        .set_health(300.0);
    logic
        .definitions.templates
        .insert("DozerParkedRepair".into(), dozer_tpl);
    let mut bld = ThingTemplate::new("ScaffoldParkedRepair");
    bld.add_kind_of(KindOf::Structure).set_health(500.0);
    logic
        .definitions.templates
        .insert("ScaffoldParkedRepair".into(), bld.clone());
    logic.definitions.templates.insert("DamagedParkedRepair".into(), bld);
    let dozer = logic
        .create_object_for_player("DozerParkedRepair", 0, Vec3::ZERO)
        .expect("dozer");
    let scaffold = logic
        .create_object_for_player("ScaffoldParkedRepair", 0, Vec3::new(20.0, 0.0, 0.0))
        .expect("scaffold");
    let damaged = logic
        .create_object_for_player("DamagedParkedRepair", 0, Vec3::new(40.0, 0.0, 0.0))
        .expect("damaged");
    {
        let sc = logic.host_object_mut(scaffold).expect("sc");
        sc.status.under_construction = true;
        sc.work.construction.builder_id = Some(dozer);
    }
    damage_for_fixture(&mut logic, damaged, 200.0);
    let _ = logic.dozer_new_task_repair(dozer, damaged);
    logic.timing.frame = 9;
    let _ = logic.dozer_new_task_build(dozer, scaffold);
    let frame = logic.timing.frame;
    if let Some((dz, partition)) = logic.host_object_and_partition_mut(dozer) {
        dz.clear_target(&mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
        dz.set_ai_state(
            AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    assert!(
        logic.dozer_idle_resume_pending_build(dozer),
        "newer BUILD still wins getMostRecentCommand"
    );
    assert_eq!(
        logic.host_object(dozer).unwrap().ai_state(),
        AIState::Constructing
    );
    logic.dozer_internal_task_complete(dozer, false);
    let frame = logic.timing.frame;
    if let Some((dz, partition)) = logic.host_object_and_partition_mut(dozer) {
        dz.clear_target(&mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
        dz.set_ai_state(
            AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    assert!(
        logic.dozer_idle_resume_pending_build(dozer),
        "hq-ja2nm: after BUILD clears, idle must resume parked REPAIR"
    );
    let dz = logic.host_object(dozer).expect("dz");
    assert_eq!(dz.ai_state(), AIState::Repairing);
    assert_eq!(dz.targeting.target, Some(damaged));
}

fn active_builder() -> (GameLogic, ObjectId, ObjectId) {
    use crate::game_logic::ThingTemplate;
    let mut logic = GameLogic::new();
    logic.timing.frame = 10;
    logic
        .get_players_mut()
        .insert(0, Player::new(0, Team::USA, "P0", true));
    let mut dozer_tpl = ThingTemplate::new("DozerCancelBuild");
    dozer_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Dozer)
        .add_kind_of(KindOf::Worker)
        .set_health(300.0);
    logic.definitions.templates.insert("DozerCancelBuild".into(), dozer_tpl);
    let mut bld = ThingTemplate::new("ScaffoldCancelBuild");
    bld.add_kind_of(KindOf::Structure).set_health(500.0);
    logic.definitions.templates.insert("ScaffoldCancelBuild".into(), bld);
    let dozer = logic
        .create_object_for_player("DozerCancelBuild", 0, Vec3::ZERO)
        .expect("dozer");
    let scaffold = logic
        .create_object_for_player("ScaffoldCancelBuild", 0, Vec3::new(20.0, 0.0, 0.0))
        .expect("scaffold");
    {
        let sc = logic.host_object_mut(scaffold).expect("sc");
        sc.status.under_construction = true;
        sc.work.construction.builder_id = Some(dozer);
    }
    let _ = logic.dozer_new_task_build(dozer, scaffold);
    let frame = logic.timing.frame;
    if let Some((dz, partition)) = logic.host_object_and_partition_mut(dozer) {
        dz.targeting.target = Some(scaffold);
        dz.set_ai_state(
            AIState::Constructing,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        dz.set_actively_constructing(true);
    }
    (logic, dozer, scaffold)
}

#[test]
fn worker_settings_preserve_active_construction() {
    let (mut logic, dozer, scaffold) = active_builder();
    for setting in [
        CommandType::AttitudeAggressive,
        CommandType::CreateFormation,
        CommandType::SetMineClearingDetail { enabled: true },
    ] {
        assert_eq!(
            CommandExecutor::new(&mut logic, 0)
                .execute_command(command(0, setting, vec![dozer])).unwrap(),
            CommandResult::Success,
        );
        let actor = logic.host_object(dozer).unwrap();
        assert_eq!(actor.dozer_task_build_target(), Some(scaffold));
        assert_eq!(actor.targeting.target, Some(scaffold));
        assert_eq!(actor.ai_state(), AIState::Constructing);
    }
}

#[test]
fn refused_ai_and_script_attacks_keep_the_player_in_charge() {
    use crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_PLAYER;
    let (mut logic, builder, scaffold) = active_builder();
    let worker = logic.host_object_mut(builder).unwrap();
    worker.orders.last_command_source = HUNT_CMD_FROM_PLAYER;
    worker.set_movement_goal_object(Some(scaffold));

    assert!(!logic.unit_command_script_attack(builder, scaffold).unwrap());
    assert!(!logic.unit_command_ai_attack_with_effects(
        builder, scaffold, &mut Default::default(),
    ).unwrap());
    let worker = logic.host_object(builder).unwrap();
    assert_eq!(worker.orders.last_command_source, HUNT_CMD_FROM_PLAYER);
    assert_eq!(worker.movement_goal_object(), Some(scaffold));
    assert_eq!(worker.dozer_task_build_target(), Some(scaffold));
}

#[test]
fn group_attack_interrupts_only_admitted_workers_and_preserves_rejected_goals() {
    use crate::game_logic::{SupplyTruckState, Weapon};
    use crate::game_logic::host_command_button_hunt::{HUNT_CMD_FROM_PLAYER, HUNT_CMD_FROM_SCRIPT};
    use game_engine::common::game_common::Relationship;

    let (mut logic, builder, scaffold) = active_builder();
    logic.add_player(Player::new(1, Team::GLA, "Enemy", false));
    logic.get_player_mut(0).unwrap().set_map_relationship(1, Relationship::Enemies);
    let target = logic.create_object_for_player("DozerCancelBuild", 1, Vec3::X * 50.).unwrap();
    let carrier = logic.create_object_for_player("DozerCancelBuild", 0, Vec3::Z * 10.).unwrap();
    let arm = |world: &mut GameLogic, id| {
        crate::fixture_content::arm_slot_with_stats(
            world.host_object_mut(id).unwrap(),
            0,
            Weapon {
                damage: 10.,
                range: 200.,
                can_target_ground: true,
                ..Default::default()
            },
        );
    };
    arm(&mut logic, builder);
    for id in [builder, carrier] {
        let worker = logic.host_object_mut(id).unwrap();
        worker.orders.last_command_source = HUNT_CMD_FROM_SCRIPT;
        worker.set_movement_goal_object(Some(scaffold));
    }
    logic.host_object_mut(carrier).unwrap().work.supply.truck_state = SupplyTruckState::Wanting;
    let issue = |world: &mut GameLogic, order| {
        CommandExecutor::new(world, 0)
            .execute_command(command(0, order, vec![builder, carrier])).unwrap()
    };
    // Loss of targetability after the click must preserve both members.
    logic.host_object_mut(target).unwrap().set_status_masked(true);
    assert_eq!(
        issue(&mut logic, CommandType::AttackObject { target_id: target }),
        CommandResult::CannotAttackTarget,
    );
    let worker = logic.host_object(builder).unwrap();
    assert_eq!(worker.dozer_task_build_target(), Some(scaffold));
    assert_eq!(worker.ai_state(), AIState::Constructing);
    assert_eq!(worker.targeting.target, Some(scaffold));
    assert_eq!(worker.orders.last_command_source, HUNT_CMD_FROM_SCRIPT);
    assert_eq!(worker.movement_goal_object(), Some(scaffold));

    // The armed worker now has a legal shot. The unarmed carrier must
    // continue the existing supply order despite the group's success.
    logic.host_object_mut(target).unwrap().set_status_masked(false);
    assert_eq!(
        issue(&mut logic, CommandType::Attack { target_id: target }),
        CommandResult::Success,
    );
    let worker = logic.host_object(builder).unwrap();
    assert_eq!(worker.dozer_task_build_target(), None);
    assert_eq!(worker.targeting.target, Some(target));
    assert_eq!(worker.orders.last_command_source, HUNT_CMD_FROM_PLAYER);
    assert_ne!(worker.movement_goal_object(), Some(scaffold));
    let worker = logic.host_object(carrier).unwrap();
    assert_eq!(worker.work.supply.truck_state, SupplyTruckState::Wanting);
    assert_eq!(worker.orders.last_command_source, HUNT_CMD_FROM_SCRIPT);
    assert_eq!(worker.movement_goal_object(), Some(scaffold));
    assert_eq!(worker.targeting.target, None);
}

#[test]
fn player_stop_cancels_current_build_so_idle_does_not_resume() {
    let (mut logic, dozer, scaffold) = active_builder();
    let result = CommandExecutor::new(&mut logic, 0)
        .execute_command(command(0, CommandType::Stop, vec![dozer]))
        .expect("exec");
    assert!(result == CommandResult::Success);
    {
        let dz = logic.host_object(dozer).expect("dz");
        assert_eq!(
            dz.dozer_task_build_target(),
            None,
            "hq-msoee: player Stop must cancel current BUILD slot"
        );
    }
    {
        let sc = logic.host_object(scaffold).expect("sc");
        assert_eq!(
            sc.work.construction.builder_id,
            Some(dozer),
            "C++ cancelTask does not clear builder_id"
        );
        assert!(sc.status.under_construction);
    }
    let frame = logic.timing.frame;
    if let Some((dz, partition)) = logic.host_object_and_partition_mut(dozer) {
        dz.set_ai_state(
            AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    assert!(
        !logic.dozer_idle_resume_pending_build(dozer),
        "hq-msoee: cancelled BUILD must not auto-resume"
    );
}

#[test]
fn execute_build_records_build_slot_and_docks_off_center() {
    // C++ construct:1717 newTask BUILD.
    // C++ findGoodBuildOrRepairPosition half majorRadius + ignoreObstacle.
    let mut logic = GameLogic::new();
    logic.timing.frame = 12;
    let mut player = Player::new(0, Team::USA, "P0", true).with_script_identity("P0");
    player.resources.supplies = 100_000;
    logic.add_player(player);
    assert!(logic.select_local_player(Some(0)));
    logic
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "dozer-build-slot.ini".into(),
                "Object AmericaVehicleDozerSlot
KindOf = VEHICLE DOZER SELECTABLE
Body = ActiveBody Body
MaxHealth = 300
InitialHealth = 300
End
Behavior = DozerAIUpdate DozerTaskSource
RepairHealthPercentPerSecond = 2
End
End
Object AmericaBarracksSlot
KindOf = STRUCTURE
BuildCost = 50
BuildTime = 10
Body = ActiveBody Body
MaxHealth = 500
InitialHealth = 500
End
End
".into(),
            )])
            .expect("authored content"),
        )
        .expect("admit");
    logic
        .admit_fixture_command_action_source(
            "CommandButton FixtureDozerBuildButtonSlot
 Command = DOZER_CONSTRUCT
 Object = AmericaBarracksSlot
End
CommandSet FixtureDozerBuildSetSlot
 1 = FixtureDozerBuildButtonSlot
End
",
        )
        .expect("admit command catalog");
    let dozer = logic
        .create_object_for_player("AmericaVehicleDozerSlot", 0, Vec3::new(200.0, 0.0, 0.0))
        .expect("dozer");
    if let Some(dz) = logic.host_object_mut(dozer) {
        dz.display.selection_radius = 8.0;
        dz.orders.command_set_override = Some("FixtureDozerBuildSetSlot".into());
    }
    let site = Vec3::new(0.0, 0.0, 0.0);
    let result = CommandExecutor::new(&mut logic, 0)
        .execute_command(command(
            0,
            CommandType::Build {
                template_name: "AmericaBarracksSlot".into(),
                location: site,
            },
            vec![dozer],
        ))
        .expect("exec");
    assert!(result == CommandResult::Success);
    let scaffold = logic
        .host_objects()
        .registered()
        .find(|(_, o)| o.identity.template_name == "AmericaBarracksSlot")
        .map(|(id, _)| *id)
        .expect("scaffold");
    {
        let dz = logic.host_object(dozer).expect("dz");
        assert_eq!(
            dz.dozer_task_build_target(),
            Some(scaffold),
            "hq-gkpuk: new construct must write BUILD slot"
        );
        assert!(dz.work.dozer_tasks.requests[0].order_frame >= 12);
    }
    // Primary Idle → enter BUILD → Pick/Move. Two AI ticks match C++ machine.
    for frame in [13u32, 14] {
        logic.timing.frame = frame;
        logic
            .update_ai(&[dozer], 1.0 / 30.0)
            .expect("dozer primary/action ticks");
    }
    {
        let dz = logic.host_object(dozer).expect("dz");
        assert_eq!(dz.targeting.target, Some(scaffold));
        // C++ DozerAIUpdate.cpp:499-507 — newTask BUILD walks to the dock
        // (AI_MOVE) and flips to Constructing only on arrival; a dozer placed
        // far from the pad must be Moving, not Constructing.
        assert_eq!(dz.ai_state(), AIState::Moving);
        let dest = dz
            .movement
            .target_position
            .or_else(|| dz.movement.path.last().copied())
            .unwrap_or(site);
        let pad = logic.host_object(scaffold).unwrap().get_position();
        let dx = dest.x - pad.x;
        let dz_ = dest.z - pad.z;
        assert!(
            dx * dx + dz_ * dz_ > 1.0,
            "hq-6gy32: dozer must dock off pad center, dest={dest:?} pad={pad:?}"
        );
    }
    {
        let sc = logic.host_object(scaffold).expect("sc");
        assert_eq!(sc.work.construction.builder_id, Some(dozer));
        assert!(sc.status.under_construction);
    }
    let frame = logic.timing.frame;
    if let Some((dz, partition)) = logic.host_object_and_partition_mut(dozer) {
        dz.clear_target(&mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
        dz.set_ai_state(
            AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        dz.set_position_with_partition_owner(
            Vec3::new(400.0, 0.0, 0.0),
            0,
            &mut Default::default(),
            partition,
        );
    }
    assert!(
        logic.dozer_idle_resume_pending_build(dozer),
        "hq-gkpuk: idle isBuildMostImportant must resume a brand-new pad"
    );
}

#[test]
fn gather_cancels_build_and_blocks_idle_resume_while_supply() {
    // Gather enters exclusive AS_SUPPLY_TRUCK.
    use crate::game_logic::{SupplyTruckState, ThingTemplate};
    let mut logic = GameLogic::new();
    logic.timing.frame = 22;
    logic
        .get_players_mut()
        .insert(0, Player::new(0, Team::GLA, "P0", true));
    let mut worker_tpl = ThingTemplate::new("GLAWorkerGatherCancel");
    worker_tpl
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Dozer)
        .add_kind_of(KindOf::Worker)
        .add_kind_of(KindOf::Harvester)
        .set_health(100.0);
    logic
        .definitions.templates
        .insert("GLAWorkerGatherCancel".into(), worker_tpl);
    let mut pile = ThingTemplate::new("SupplyWarehouseGather");
    pile.add_kind_of(KindOf::Harvestable)
        .add_kind_of(KindOf::Structure)
        .set_health(200.0);
    logic.definitions.templates.insert("SupplyWarehouseGather".into(), pile);
    let mut bld = ThingTemplate::new("ScaffoldGatherCancel");
    bld.add_kind_of(KindOf::Structure).set_health(500.0);
    logic.definitions.templates.insert("ScaffoldGatherCancel".into(), bld);
    let worker = logic
        .create_object_for_player("GLAWorkerGatherCancel", 0, Vec3::ZERO)
        .expect("worker");
    let warehouse = logic
        .create_object_for_player("SupplyWarehouseGather", 0, Vec3::new(40.0, 0.0, 0.0))
        .expect("wh");
    let scaffold = logic
        .create_object_for_player("ScaffoldGatherCancel", 0, Vec3::new(80.0, 0.0, 0.0))
        .expect("scaffold");
    {
        let sc = logic.host_object_mut(scaffold).expect("sc");
        sc.status.under_construction = true;
        sc.work.construction.builder_id = Some(worker);
    }
    let _ = logic.dozer_new_task_build(worker, scaffold);
    let frame = logic.timing.frame;
    if let Some(w) = logic.host_object_mut(worker) {
        w.targeting.target = Some(scaffold);
        w.set_ai_state(
            AIState::Constructing,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    let result = CommandExecutor::new(&mut logic, 0)
        .execute_command(command(
            0,
            CommandType::Gather {
                target_id: warehouse,
            },
            vec![worker],
        ))
        .expect("exec");
    assert!(result == CommandResult::Success);
    {
        let w = logic.host_object(worker).expect("w");
        assert!(
            w.dozer_task_build_target().is_none(),
            "hq-5nio2: gather must cancel current BUILD"
        );
        assert_eq!(w.ai_state(), AIState::Gathering);
    }
    let frame = logic.timing.frame;
    if let Some(w) = logic.host_object_mut(worker) {
        w.set_ai_state(
            AIState::Idle,
            frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        w.work.supply.truck_state = SupplyTruckState::Regrouping;
    }
    assert!(
        !logic.dozer_idle_resume_pending_build(worker),
        "hq-5nio2: AS_SUPPLY_TRUCK must not run idle dozer resume"
    );
}

#[test]
fn new_task_snaps_action_dock_off_pad_via_find_position_around() {
    // C++ findGoodBuildOrRepairPosition runs findPositionAround
    // so the stored ACTION dock is not the in-pad half-radius seed.
    use crate::game_logic::ThingTemplate;
    let mut logic = GameLogic::new();
    logic.timing.frame = 4;
    logic
        .get_players_mut()
        .insert(0, Player::new(0, Team::USA, "P0", true));
    let mut dozer_tpl = ThingTemplate::new("AmericaVehicleDozerSnap");
    dozer_tpl
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Dozer)
        .set_health(250.0);
    logic
        .definitions.templates
        .insert("AmericaVehicleDozerSnap".into(), dozer_tpl);
    let mut pad_tpl = ThingTemplate::new("AmericaWarFactorySnap");
    pad_tpl.add_kind_of(KindOf::Structure).set_health(1500.0);
    logic
        .definitions.templates
        .insert("AmericaWarFactorySnap".into(), pad_tpl);
    let dozer = logic
        .create_object_for_player(
            "AmericaVehicleDozerSnap",
            0,
            glam::Vec3::new(200.0, 0.0, 0.0),
        )
        .expect("dozer");
    let pad = logic
        .create_object_for_player("AmericaWarFactorySnap", 0, glam::Vec3::ZERO)
        .expect("pad");
    if let Some(p) = logic.host_object_mut(pad) {
        p.display.selection_radius = 80.0;
        p.status.under_construction = true;
    }
    // C++ tryPosition collides against the pad's real geometry.
    let mut shape = *logic.host_object(pad).expect("pad").geometry_info();
    shape.geom_type = crate::game_logic::HostGeometryType::Cylinder;
    shape.major_radius = 80.0;
    shape.minor_radius = 80.0;
    shape.height = 30.0;
    logic.set_fixture_object_geometry(pad, shape.to_host_geometry());
    if let Some(d) = logic.host_object_mut(dozer) {
        d.display.selection_radius = 8.0;
    }
    let _ = logic.dozer_new_task_build(dozer, pad);
    let dock = logic
        .host_object(dozer)
        .and_then(|d| d.dozer_dock_action())
        .expect("ACTION dock");
    let seed = crate::game_logic::host_repair::dozer_repair_approach_position(
        glam::Vec3::new(200.0, 0.0, 0.0),
        glam::Vec3::ZERO,
        80.0,
    );
    let dist = (dock.x * dock.x + dock.z * dock.z).sqrt();
    assert!(
        dist > 80.0,
        "findPositionAround must leave the pad, dock={dock:?} seed={seed:?}"
    );
    assert!(
        (dock - seed).length() > 1.0,
        "stored dock must not stay on the raw half-radius seed"
    );
}

#[cfg(feature = "game_client")]
#[test]
fn worker_mine_weapon_drops_cargo_only_after_its_accepted_attack() {
    use crate::fixture_content::supply_status::SupplyStatusRecorder;
    use crate::fixture_content::{FixtureObject, FixtureWeapon, admit_fixture_content};
    use crate::game_logic::ScriptPresentationEffects;
    use game_engine::common::bit_flags::ModelConditionFlags;

    // The retail Worker has one box and a separate mine-clearing PRIMARY.
    // The second authored row proves the detail flag is not the anti mask.
    let worker_template = |name, weapon| {
        FixtureObject::new(name)
            .kind_of("INFANTRY DOZER HARVESTER SELECTABLE")
            .health(100.0)
            .walker()
            .module("Behavior = WorkerAIUpdate WorkerAI\n MaxBoxes = 1\nEnd")
            .model("NONE")
            .module(format!(
                "WeaponSet\n Conditions = NONE\n Weapon = PRIMARY None\nEnd\n\
                 WeaponSet\n Conditions = MINE_CLEARING_DETAIL\n Weapon = PRIMARY {weapon}\n End"
            ))
    };

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::GLA, "GLA", true));
    admit_fixture_content(
        &mut logic,
        &[
            worker_template("StockWorkerShape", "WorkerMineDisarmingWeapon"),
            worker_template("OtherWeaponWorker", "FixtureNonMineWeapon"),
        ],
        &[
            FixtureWeapon::new("WorkerMineDisarmingWeapon")
                .damage(1.0)
                .range(5.0)
                .damage_type("DISARM")
                .field("AntiGround = No")
                .field("AntiMine = Yes"),
            FixtureWeapon::new("FixtureNonMineWeapon")
                .damage(1.0)
                .range(5.0)
                .field("AntiGround = Yes")
                .field("AntiMine = No"),
        ],
    );
    let worker = logic
        .create_object_for_player("StockWorkerShape", 0, Vec3::ZERO)
        .unwrap();
    let non_mine = logic
        .create_object_for_player("OtherWeaponWorker", 0, Vec3::Z * 2.0)
        .unwrap();
    for id in [worker, non_mine] {
        logic.host_object_mut(id).unwrap().set_carried_supply_boxes(1);
    }
    let mut view = SupplyStatusRecorder::default();
    let issue = |logic: &mut GameLogic, view: &mut SupplyStatusRecorder, order, ids| {
        CommandExecutor::new_with_effects(
            logic,
            0,
            ScriptPresentationEffects {
                view: Some(view),
                ..Default::default()
            },
        )
        .execute_command(command(0, order, ids))
        .unwrap()
    };
    let shoot = |weapon_slot| CommandType::DoWeapon {
        weapon_slot,
        max_shots_to_fire: -1,
        target: WeaponTarget::Location(Vec3::X * 2.0),
    };
    assert!(issue(
        &mut logic,
        &mut view,
        CommandType::SetMineClearingDetail { enabled: true },
        vec![worker, non_mine],
    ) == CommandResult::Success);
    assert!(view.calls.is_empty());
    assert_eq!(logic.host_object(worker).unwrap().carried_supply_boxes(), 1);
    assert!(!logic.host_object(worker).unwrap().status.attacking);
    assert!(issue(
        &mut logic,
        &mut view,
        shoot(WeaponSlot::Primary),
        vec![worker, non_mine],
    ) == CommandResult::Success);
    assert!(logic.host_object(worker).unwrap().status.attacking);
    assert!(logic.host_object(non_mine).unwrap().status.attacking);
    let callbacks: Vec<_> = view.calls.drain(..).map(|call| {
        assert_eq!(call.draw_modules, 1);
        let attacking = call.condition_bits & (1u128 << ModelConditionFlags::ATTACKING) != 0;
        (call.object_id, call.maximum, call.current, attacking)
    }).collect();
    assert_eq!(callbacks, [(worker, 1, 0, true)]);
    assert_eq!(logic.host_object(worker).unwrap().carried_supply_boxes(), 0);
    assert_eq!(logic.host_object(non_mine).unwrap().carried_supply_boxes(), 1);

    // A rejected slot and an accepted Stop must never observe the outgoing
    // mine attack as though it were the command's post-dispatch state.
    logic.host_object_mut(worker).unwrap().set_carried_supply_boxes(1);
    assert!(issue(
        &mut logic,
        &mut view,
        shoot(WeaponSlot::Secondary),
        vec![worker],
    ) == CommandResult::InvalidCommand);
    assert!(logic.host_object(worker).unwrap().status.attacking);
    assert!(issue(
        &mut logic,
        &mut view,
        CommandType::Stop,
        vec![worker, non_mine],
    ) == CommandResult::Success);
    assert!(view.calls.is_empty());
    assert!(!logic.host_object(worker).unwrap().status.attacking);
    assert_eq!(logic.host_object(worker).unwrap().carried_supply_boxes(), 1);
    assert_eq!(logic.host_object(non_mine).unwrap().carried_supply_boxes(), 1);
}

#[test]
fn replacing_build_task_retains_both_scaffold_builder_ids() {
    // CPP DozerAIUpdate.cpp:1967/1986 replaces the task and sets the new
    // builder, but cancellation2135 does not clear the old Object builderID.
    use crate::game_logic::ThingTemplate;
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "BuildRetargetOwner", true));
    let mut dozer_template = ThingTemplate::new("BuildRetargetDozer");
    dozer_template
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Dozer)
        .set_health(300.0);
    logic
        .definitions.templates
        .insert("BuildRetargetDozer".into(), dozer_template);
    let mut scaffold_template = ThingTemplate::new("BuildRetargetScaffold");
    scaffold_template
        .add_kind_of(KindOf::Structure)
        .set_health(500.0);
    logic
        .definitions.templates
        .insert("BuildRetargetScaffold".into(), scaffold_template);
    let dozer = logic
        .create_object_for_player("BuildRetargetDozer", 0, Vec3::new(10.0, 0.0, 10.0))
        .expect("actual dozer factory");
    let first = logic
        .create_object_under_construction_for_player(
            "BuildRetargetScaffold",
            0,
            Vec3::new(40.0, 0.0, 20.0),
            0.0,
        )
        .expect("first real scaffold").expect("ObjectId");
    let second = logic
        .create_object_under_construction_for_player(
            "BuildRetargetScaffold",
            0,
            Vec3::new(80.0, 0.0, 20.0),
            0.0,
        )
        .expect("second real scaffold").expect("ObjectId");
    logic.timing.frame = 5;
    let _ = logic.dozer_new_task_build(dozer, first);
    let first_dock = logic.host_object(dozer).unwrap().dozer_dock_action();
    assert!(first_dock.is_some());
    logic.timing.frame = 6;
    let _ = logic.dozer_new_task_build(dozer, second);
    assert_eq!(logic.host_object(first).unwrap().work.construction.builder_id, Some(dozer));
    assert_eq!(logic.host_object(second).unwrap().work.construction.builder_id, Some(dozer));
    let active = logic.host_object(dozer).unwrap();
    assert_eq!(active.dozer_task_build_target(), Some(second));
    assert_eq!(active.work.dozer_tasks.requests[0].order_frame, 6);
    let second_dock = active.dozer_dock_action();
    assert!(second_dock.is_some());
    assert_ne!(second_dock, first_dock);
    logic.timing.frame = 7;
    let _ = logic.dozer_new_task_build(dozer, second);
    let repeated = logic.host_object(dozer).unwrap();
    assert_eq!(repeated.dozer_task_build_target(), Some(second));
    assert_eq!(repeated.work.dozer_tasks.requests[0].order_frame, 7);
    assert_eq!(repeated.dozer_dock_action(), second_dock);
    logic.dozer_internal_task_complete(dozer, false);
    let completed = logic.host_object(dozer).unwrap();
    assert_eq!(completed.dozer_task_build_target(), None);
    assert_eq!(completed.work.dozer_tasks.requests[0].order_frame, 0);
    assert_eq!(completed.dozer_dock_action(), None);
    assert_eq!(logic.host_object(first).unwrap().work.construction.builder_id, Some(dozer));
    assert_eq!(logic.host_object(second).unwrap().work.construction.builder_id, Some(dozer));
}
