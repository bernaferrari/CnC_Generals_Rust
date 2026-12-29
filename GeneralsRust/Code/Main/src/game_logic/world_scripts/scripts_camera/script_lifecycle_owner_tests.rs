//! Original script lifecycle effects use the supplied world/interpreter.
use super::named_command_test_support::world;
use super::script_execution_driver::HostScriptExecutionDriver;
use super::*;
use generals_sim::scripting::program::{Parameter, ParameterType, ScriptAction, ScriptActionType};

fn action(kind: ScriptActionType, name: &str) -> ScriptAction {
    let mut action = ScriptAction::new(kind);
    action
        .add_parameter(Parameter::with_string(
            if matches!(
                kind,
                ScriptActionType::TeamDelete
                    | ScriptActionType::TeamDeleteLiving
                    | ScriptActionType::TeamKill
            ) {
                ParameterType::Team
            } else if kind == ScriptActionType::PlayerKill {
                ParameterType::Side
            } else {
                ParameterType::Unit
            },
            name.into(),
        ))
        .unwrap();
    action
}
fn execute(
    world: &mut GameLogic,
    engine: &gamelogic::scripting::engine::ScriptEngine,
    kind: ScriptActionType,
    name: &str,
) {
    let context = generals_sim::scripting::context::ScriptContext::at_frame(11);
    let mut driver = HostScriptExecutionDriver::with_interpreter(world, engine);
    engine.friend_execute_action_with_driver(&action(kind, name), None, context, &mut driver);
}
fn roster(world: &mut GameLogic, name: &str, members: &[ObjectId]) {
    let team = {
        let mut factory = world.team_factory.lock().unwrap();
        factory
            .init_team_owned(name.into(), "NamedOwner".into(), false, None, Some(1))
            .unwrap();
        factory.create_team(name).unwrap()
    };
    let team_id = team.read().unwrap().get_id();
    for id in members {
        let object = world.host_object_mut(*id).unwrap();
        object.identity.team_instance_name = name.into();
        object.identity.team_instance_id = Some(team_id);
        team.write().unwrap().add_member(id.0);
    }
    team.write().unwrap().set_active();
}

#[test]
fn topple_action_updates_the_interpreter_that_runs_it() {
    use gamelogic::scripting::engine::ScriptEngine;
    use generals_sim::scripting::context::ScriptContext;

    let (mut receiving, _, _) = world();
    receiving
        .with_owned_script_engine(|engine, _| {
            engine.set_topple_direction("FutureStructure", Some(Vec3::X));
        })
        .unwrap();
    let supplied = ScriptEngine::new_in_published_world().unwrap();
    let mut topple = action(ScriptActionType::NamedSetToppleDirection, "FutureStructure");
    topple
        .add_parameter(Parameter::with_coord(ParameterType::Coord3D, Vec3::Y))
        .unwrap();
    supplied
        .friend_execute_action_with_driver_checked(
            &topple,
            None,
            ScriptContext::at_frame(11),
            &mut HostScriptExecutionDriver::new(&mut receiving),
        )
        .unwrap();
    assert_eq!(
        supplied.topple_direction_for_name("FutureStructure"),
        Some(Vec3::Y),
        "the executing interpreter owns the authored direction"
    );
    assert_eq!(
        receiving
            .with_owned_script_engine(
                |engine, _| engine.topple_direction_for_name("FutureStructure")
            )
            .flatten(),
        Some(Vec3::X)
    );
}

#[test]
fn named_special_power_uses_receiving_targets_and_stored_waypoint_height() {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::{SpecialPowerModuleKind, SpecialPowerModuleMetadata};
    use game_engine::map_data::{MapData, MapWaypoint};

    const POWER: &str = "SuperweaponParticleUplinkCannon";
    let fixture = |target_height| {
        let mut world = GameLogic::new();
        let mut map = MapData::new();
        map.width = 32;
        map.height = 32;
        map.heightmap = vec![10; 32 * 32];
        map.waypoints.push(MapWaypoint {
            id: 7,
            name: "PowerWaypoint".into(),
            location: Vec3::new(100.0, 110.0, 0.0),
            path_label1: String::new(),
            path_label2: String::new(),
            path_label3: String::new(),
            bi_directional: false,
        });
        let terrain = world.services.world_services.terrain();
        {
            let mut terrain = terrain.write().unwrap();
            terrain.load_map_data(map);
            // TerrainLogic::newMap samples waypoint height before gameplay.
            // Lower the ground after admission, as a crater would.
            for x in 9..=11 {
                for y in 10..=12 {
                    terrain.set_raw_map_height_with_effects(x, y, 0, &mut |_| {});
                }
            }
        }
        assert_eq!(
            world.terrain_height_at(Vec3::new(100.0, 0.0, 110.0)),
            Some(0.0)
        );
        assert_eq!(
            terrain
                .read()
                .unwrap()
                .waypoints()
                .by_name("PowerWaypoint")
                .unwrap()
                .get_location()
                .z,
            6.25,
        );
        world.add_player(Player::new(1, Team::USA, "Caster", true));
        let mut cannon = ThingTemplate::new("NamedPowerCannon");
        cannon
            .add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::FSSuperweapon)
            .set_health(4000.0);
        cannon
            .powers.special_power_modules
            .push(SpecialPowerModuleMetadata {
                source_index: 0,
                module_tag: Some("ScriptPower".into()),
                module_kind: SpecialPowerModuleKind::OclSpecialPower,
                special_power_template: POWER.into(),
                special_power_template_id: 1,
                command_power: Some(SpecialPowerType::ParticleCannon),
                reload_time_frames: 30,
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
        world.definitions.templates.insert(cannon.name.clone(), cannon);
        let source = world
            .create_object_for_player("NamedPowerCannon", 1, Vec3::new(20.0, 6.25, 30.0))
            .unwrap();
        let target = world
            .create_object_for_player(
                "NamedPowerCannon",
                1,
                Vec3::new(130.0, target_height, 140.0),
            )
            .unwrap();
        assert!(world.set_host_object_name(source, "PowerSource"));
        assert!(world.set_host_object_name(target, "PowerTarget"));
        world.initialize_receiving_named_cache_for_fixture();
        (world, source, target)
    };
    let (mut owner, source, target) = fixture(45.0);
    let (mut peer, peer_source, peer_target) = fixture(95.0);
    assert_eq!((source, target), (peer_source, peer_target));

    let fire = |world: &mut GameLogic, kind, target_type, name: &str| {
        let mut action = action(kind, "PowerSource");
        action
            .add_parameter(Parameter::with_string(
                ParameterType::SpecialPower,
                POWER.into(),
            ))
            .unwrap();
        action
            .add_parameter(Parameter::with_string(target_type, name.into()))
            .unwrap();
        world.execute_owned_script_action_for_test(&action);
    };
    fire(
        &mut owner,
        ScriptActionType::NamedFireSpecialPowerAtWaypoint,
        ParameterType::Waypoint,
        "PowerWaypoint",
    );
    assert!(peer.special_ops.special_power_strikes.strikes_snapshot().is_empty());
    let strikes = owner.special_ops.special_power_strikes.strikes_snapshot();
    assert_eq!(strikes.len(), 1, "the authored action applies immediately");
    assert_eq!(strikes[0].source_object, source);
    assert_eq!(
        strikes[0].target_position,
        Vec3::new(100.0, 6.25, 110.0),
        "the script uses the stored waypoint height after terrain changes"
    );
    fire(
        &mut peer,
        ScriptActionType::NamedFireSpecialPowerAtNamed,
        ParameterType::Unit,
        "PowerTarget",
    );
    let strikes = peer.special_ops.special_power_strikes.strikes_snapshot();
    assert_eq!(strikes.len(), 1);
    assert_eq!(strikes[0].source_object, peer_source);
    assert_eq!(
        strikes[0].target_position,
        peer.host_object(peer_target).unwrap().get_position()
    );
    assert_eq!(owner.special_ops.special_power_strikes.strikes_snapshot().len(), 1);
}

#[test]
fn named_delete_and_missing_kill_leave_same_id_peer_unchanged() {
    let (mut owner, id, target) = world();
    let (peer, peer_id, _) = world();
    assert_eq!(id, peer_id);
    let engine = gamelogic::scripting::engine::ScriptEngine::new_in_published_world().unwrap();
    execute(&mut owner, &engine, ScriptActionType::NamedKill, "Missing");
    assert!(owner.host_object(id).unwrap().is_alive());
    execute(
        &mut owner,
        &engine,
        ScriptActionType::NamedDelete,
        "NamedUnit",
    );
    assert!(owner.host_object(id).unwrap().status.destroyed);
    assert!(
        !owner.host_object(id).unwrap().status.on_die_started,
        "direct deletion does not run onDie"
    );
    assert!(owner.host_object(target).unwrap().is_alive());
    assert!(peer.host_object(peer_id).unwrap().is_alive());
}

#[test]
fn team_delete_living_uses_effectively_dead_state_instead_of_health() {
    let (mut owner, id, target) = world();
    roster(&mut owner, "OwnedLifecycle", &[id, target]);
    owner.host_object_mut(id).unwrap().active_body_ledger.health.current = 0.0;
    owner
        .host_object_mut(target)
        .unwrap()
        .status
        .effectively_dead = true;
    let engine = gamelogic::scripting::engine::ScriptEngine::new_in_published_world().unwrap();
    execute(
        &mut owner,
        &engine,
        ScriptActionType::TeamDeleteLiving,
        "OwnedLifecycle",
    );
    assert!(
        owner.host_object(id).unwrap().status.destroyed,
        "zero HP alone is not effectively dead"
    );
    assert!(!owner.host_object(target).unwrap().status.destroyed);
}

#[test]
fn team_kill_uses_the_receiving_roster_and_isolates_same_id_peer() {
    let (mut owner, id, target) = world();
    let (mut peer, peer_id, peer_target) = world();
    assert_eq!((id, target), (peer_id, peer_target));
    roster(&mut owner, "OwnedKillLifecycle", &[id, target]);
    roster(&mut peer, "OwnedKillLifecycle", &[peer_id, peer_target]);
    let engine = gamelogic::scripting::engine::ScriptEngine::new_in_published_world().unwrap();
    execute(
        &mut owner,
        &engine,
        ScriptActionType::TeamKill,
        "OwnedKillLifecycle",
    );
    assert!(owner.host_object(id).unwrap().status.effectively_dead);
    assert!(owner.host_object(target).unwrap().status.effectively_dead);
    assert!(peer.host_object(peer_id).unwrap().is_alive());
    assert!(peer.host_object(peer_target).unwrap().is_alive());
}

#[test]
fn team_kill_requires_the_exact_team_instance_not_only_the_prototype_name() {
    let (mut owner, id, _) = world();
    let (first, second) = {
        let mut factory = owner.team_factory.lock().unwrap();
        factory
            .init_team_owned(
                "SameNameLifecycle".into(),
                "NamedOwner".into(),
                false,
                None,
                Some(1),
            )
            .unwrap();
        (
            factory.create_team("SameNameLifecycle").unwrap(),
            factory.create_team("SameNameLifecycle").unwrap(),
        )
    };
    let first_id = first.read().unwrap().get_id();
    let second_id = second.read().unwrap().get_id();
    assert_ne!(first_id, second_id);
    // New instances are prepended, so script resolution scans the second one.
    second.write().unwrap().add_member(id.0);
    {
        let object = owner.host_object_mut(id).unwrap();
        object.identity.team_instance_name = "SameNameLifecycle".into();
        // The roster scan starts at the newest instance, but the object backpointer
        // is exact instance identity. Matching prototype names must not alias it.
        object.identity.team_instance_id = Some(first_id);
    }
    let engine = gamelogic::scripting::engine::ScriptEngine::new_in_published_world().unwrap();
    execute(
        &mut owner,
        &engine,
        ScriptActionType::TeamKill,
        "SameNameLifecycle",
    );
    assert!(
        owner.host_object(id).unwrap().is_alive(),
        "C++ obj->getTeam() == this is pointer identity, not team-name equality"
    );

    owner.host_object_mut(id).unwrap().identity.team_instance_id = Some(second_id);
    execute(
        &mut owner,
        &engine,
        ScriptActionType::TeamKill,
        "SameNameLifecycle",
    );
    assert!(
        owner.host_object(id).unwrap().status.effectively_dead,
        "the exact resident instance remains a positive kill control"
    );
}

#[test]
fn team_kill_beacon_exception_uses_template_equivalence_not_exact_name() {
    use crate::game_logic::PlayerTemplateIdentity;
    use game_engine::common::ini::INILoadType;
    use game_engine::common::rts::player_template::PlayerTemplateStore;

    // Team.cpp:2420-2427 keeps an effectively-dead object in Team::killTeam
    // only when its template isEquivalentTo the controller's beacon template.
    // ThingTemplate.cpp:1454-1492 equivalence includes reskin parentage, not
    // just exact names. Object::kill (Object.cpp:1930-1940) then sends
    // UNRESISTABLE damage. ActiveBody.cpp:337-339 rejects that damage for an
    // already effectively-dead active body, so health loss cannot be the
    // oracle; beacons are the InactiveBody case whose constructor marks them
    // effectively dead (InactiveBody.cpp:19) and whose UNRESISTABLE damage
    // invokes onDie (InactiveBody.cpp:71-84). Retail
    // Data/INI/Object/FactionProp.ini authors MultiplayerBeacon with that
    // InactiveBody form.
    let mut owner = GameLogic::new();
    owner.add_player(
        Player::new(1, Team::USA, "NamedOwner", true).with_script_identity("NamedOwner"),
    );
    owner
        .admit_object_ini_sources([(
            "fixture-beacon-reskin.ini".into(),
            concat!(
                "Object MultiplayerBeacon\n",
                " Body = InactiveBody ModuleTag_03\n",
                " End\n",
                "End\n",
                "ObjectReskin LifecycleBeaconReskin MultiplayerBeacon\n",
                "End\n",
            )
            .into(),
        )])
        .unwrap();
    let mut definitions = PlayerTemplateStore::new_owned();
    definitions
        .apply_source(
            "PlayerTemplate LifecycleBeaconOwner
 Side = America
 BeaconName = MultiplayerBeacon
End
",
            INILoadType::Overwrite,
        )
        .unwrap();
    owner
        .admit_player_template_definitions(definitions)
        .unwrap();
    assert!(owner.bind_player_template_identity(
        1,
        PlayerTemplateIdentity {
            template_name: "LifecycleBeaconOwner".into(),
            template_index: None,
        },
    ));

    let beacon = owner
        .create_object_for_player("LifecycleBeaconReskin", 1, Vec3::ZERO)
        .unwrap();
    assert!(owner.host_object(beacon).unwrap().is_inactive_body());
    assert!(
        owner.host_object(beacon).unwrap().status.effectively_dead,
        "InactiveBody construction, not a test-only status override, owns this bit"
    );
    assert_eq!(
        owner
            .host_object(beacon)
            .unwrap()
            .get_template()
            .reskinned_from
            .as_deref(),
        Some("MultiplayerBeacon")
    );
    roster(&mut owner, "OwnedBeaconLifecycle", &[beacon]);

    let engine = gamelogic::scripting::engine::ScriptEngine::new_in_published_world().unwrap();
    execute(
        &mut owner,
        &engine,
        ScriptActionType::TeamKill,
        "OwnedBeaconLifecycle",
    );

    assert!(
        owner.host_object(beacon).unwrap().status.on_die_started,
        "C++ keeps equivalent effectively-dead beacon candidates in the kill list; exact-name matching would filter this reskin out"
    );
}

#[test]
fn refresh_radar_script_action_targets_only_the_receiving_world() {
    let (mut owner, _, _) = world();
    let (mut peer, _, _) = world();
    assert!(
        owner.admit_radar_terrain_colors(vec![Some([0.1, 0.2, 0.8]); 128 * 128], [0.2, 0.3, 0.9],)
    );
    assert!(
        peer.admit_radar_terrain_colors(vec![Some([0.8, 0.2, 0.1]); 128 * 128], [0.9, 0.3, 0.2],)
    );
    let owner_generation = owner.radar().terrain_generation();
    let peer_generation = peer.radar().terrain_generation();
    let peer_texture = peer.radar().get_terrain_texture().to_vec();
    let engine = gamelogic::scripting::engine::ScriptEngine::new_in_published_world().unwrap();
    let context = generals_sim::scripting::context::ScriptContext::at_frame(11);
    let mut driver = HostScriptExecutionDriver::with_interpreter(&mut owner, &engine);
    engine.friend_execute_action_with_driver(
        &ScriptAction::new(ScriptActionType::RefreshRadar),
        None,
        context,
        &mut driver,
    );

    assert!(owner.radar().terrain_generation() > owner_generation);
    assert_eq!(peer.radar().terrain_generation(), peer_generation);
    assert_eq!(peer.radar().get_terrain_texture(), peer_texture);
}

#[test]
fn detached_mission_outcome_requires_a_victory_action_and_active_end_timer() {
    use crate::golden_campaign::scripted_campaign_win;
    use gamelogic::scripting::engine::ScriptEngine;
    use generals_sim::scripting::context::ScriptContext;

    for (action, expected) in [
        (ScriptActionType::Victory, true),
        (ScriptActionType::Quickvictory, true),
        (ScriptActionType::Defeat, false),
    ] {
        let mut owner = GameLogic::new();
        let engine = ScriptEngine::new_with_services(&owner.services.world_services).unwrap();
        engine.set_campaign_victorious(true);
        assert!(!scripted_campaign_win(engine.interpreter()));
        engine.set_campaign_victorious(!expected);
        engine
            .friend_execute_action_with_driver_checked(
                &ScriptAction::new(action),
                None,
                ScriptContext::at_frame(0),
                &mut HostScriptExecutionDriver::with_interpreter(&mut owner, &engine),
            )
            .unwrap();
        assert!(engine.is_game_ending());
        assert_eq!(scripted_campaign_win(engine.interpreter()), expected);
    }
}

#[test]
fn mission_end_timer_enqueues_one_clear_for_the_receiving_world() {
    use game_engine::common::common_services::ApplicationChannels;
    use game_engine::common::message_stream::GameMessageType;
    use gamelogic::scripting::engine::ScriptEngine;
    use generals_sim::scripting::context::ScriptContext;

    let application = std::sync::Arc::new(ApplicationChannels::new());
    let mut owner = GameLogic::in_application(&application);
    let mut peer = GameLogic::in_application(&application);
    let engine = ScriptEngine::new_with_services(&peer.services.world_services).unwrap();
    engine
        .friend_execute_action_with_driver_checked(
            &ScriptAction::new(ScriptActionType::Quickvictory),
            None,
            ScriptContext::at_frame(0),
            &mut HostScriptExecutionDriver::with_test_effects(&mut owner, &engine, Default::default()),
        )
        .unwrap();
    let saved = engine.interpreter().capture_continuation(Vec::new());
    assert_eq!(saved.end_game_timer, 1);
    assert!(owner.timing.replay_pending.take_lifecycle_messages_owned().is_empty());
    assert!(peer.timing.replay_pending.take_lifecycle_messages_owned().is_empty());

    let restored = ScriptEngine::new_with_services(&peer.services.world_services).unwrap();
    restored.interpreter().restore_archive_continuation(&saved);
    owner.timing.frame = 1;
    HostScriptExecutionDriver::with_test_effects(&mut owner, &restored, Default::default())
        .advance_frame()
        .unwrap();
    let lifecycle = owner.timing.replay_pending.take_lifecycle_messages_owned();
    assert!(matches!(
        lifecycle.as_slice(),
        [message] if matches!(message.get_type(), GameMessageType::ClearGameData)
    ));
    assert!(peer.timing.replay_pending.take_lifecycle_messages_owned().is_empty());
    assert_eq!(restored.interpreter().frame().mission_timers.end_game, 0);
    owner.timing.frame = 2;
    HostScriptExecutionDriver::with_test_effects(&mut owner, &restored, Default::default())
        .advance_frame()
        .unwrap();
    assert!(owner.timing.replay_pending.take_lifecycle_messages_owned().is_empty());
    assert!(peer.timing.replay_pending.take_lifecycle_messages_owned().is_empty());
}

#[test]
fn mission_ui_orders_timer_popup_and_victory_on_the_receiving_client() {
    use crate::game_logic::{
        ScriptPopupMessageRequest, ScriptPresentationEffects, ScriptUiEffects,
    };
    use gamelogic::scripting::engine::ScriptEngine;
    use generals_sim::{GameLogicResult, scripting::context::ScriptContext};

    #[derive(Default)]
    struct Ui(Vec<String>);
    impl ScriptUiEffects for Ui {
        fn game_text(&mut self, key: &str) -> GameLogicResult<String> {
            Ok(match key {
                "GUI:Rescued" => "Rescued soldiers".into(),
                "SCRIPT:Text" => "Localized text".into(),
                "SCRIPT:Cinematic" => "Localized cinematic".into(),
                _ => key.into(),
            })
        }
        fn weather_visible(&mut self, _: bool) {}
        fn letterbox(
            &mut self,
            _: &mut crate::presentation_frame::camera::SessionCamera,
            _: bool,
            _: bool,
            _: game_engine::common::thing::receiving_module_content::UpgradeTooltipSource<'_>,
            _: bool,
        ) {
            unreachable!("this script never changes letterbox mode");
        }
        fn add_named_timer(&mut self, name: &str, text: &str, countdown: bool) {
            self.0.push(format!("{name} {text} {countdown}"));
        }
        fn remove_named_timer(&mut self, name: &str) {
            self.0.push(format!("remove {name}"));
        }
        fn popup_message(&mut self, popup: &ScriptPopupMessageRequest) -> GameLogicResult<()> {
            assert_eq!(
                (popup.x_percent, popup.y_percent, popup.width),
                (50, 50, 400)
            );
            assert!(!popup.pause && !popup.pause_music);
            self.0.push(popup.message.clone());
            Ok(())
        }
        fn destroy_win_lose_window(&mut self) -> GameLogicResult<()> {
            self.0.push("destroy".into());
            Ok(())
        }
        fn close_game_windows(&mut self) -> GameLogicResult<()> {
            self.0.push("close".into());
            Ok(())
        }
        fn has_cinematic_input(&self) -> bool {
            true
        }
        fn cinematic_input(
            &mut self,
            enabled: bool,
            _: bool,
            _: &mut dyn FnMut(u32),
        ) -> GameLogicResult<()> {
            assert!(!enabled);
            self.0.push("input".into());
            Ok(())
        }
        fn create_win_lose_window(&mut self, layout: &str) -> GameLogicResult<()> {
            self.0.push(layout.into());
            Ok(())
        }
        fn set_campaign_victorious(&mut self, victorious: bool) -> GameLogicResult<()> {
            assert!(victorious);
            self.0.push("victorious".into());
            Ok(())
        }
    }

    let mut owner = GameLogic::new();
    let peer = GameLogic::new();
    let mut interpreter = ScriptEngine::new_with_services(&peer.services.world_services).unwrap();
    interpreter.set_action_handler(Some(std::sync::Arc::new(MissionScriptActionHandler::new(
        peer.scenario.scripting.mission_scripts.clone(),
    ))));
    use ScriptActionType::*;
    let mut text = action(DisplayText, "SCRIPT:Text");
    let mut cinematic = action(DisplayCinematicText, "SCRIPT:Cinematic");
    let mut display = action(DisplayCounter, "Rescued");
    display
        .add_parameter(Parameter::with_string(
            ParameterType::TextString,
            "GUI:Rescued".into(),
        ))
        .unwrap();
    let mut popup = action(IngamePopupMessage, "Briefing");
    let mut hide = action(HideCounter, "Rescued");
    hide.next_action = Some(Box::new(ScriptAction::new(Victory)));
    popup.next_action = Some(Box::new(hide));
    display.next_action = Some(Box::new(popup));
    cinematic.next_action = Some(Box::new(display));
    text.next_action = Some(Box::new(cinematic));
    let mut ui = Ui::default();
    let effects = ScriptPresentationEffects {
        ui: Some(&mut ui),
        ..Default::default()
    };
    interpreter
        .friend_execute_action_with_driver_checked(
            &text,
            None,
            ScriptContext::at_frame(0),
            &mut HostScriptExecutionDriver::with_test_effects(&mut owner, &interpreter, effects),
        )
        .unwrap();
    assert_eq!(
        ui.0,
        [
            "Rescued Rescued soldiers false",
            "Briefing",
            "remove Rescued",
            "destroy",
            "close",
            "input",
            "Menus/Victorious.wnd",
            "victorious",
        ]
    );
    assert_eq!(owner.scenario.scripting.new_script_messages, ["Localized text", "Briefing"]);
    assert_eq!(
        owner.mission.cinematics.cinematic_text.as_ref().map(|(text, _)| text.as_str()),
        Some("Localized cinematic")
    );
    assert_eq!(
        interpreter.current_win_lose_window().as_deref(),
        Some("Menus/Victorious.wnd")
    );
    assert_eq!(
        interpreter.interpreter().frame().mission_timers.end_game,
        120
    );
    assert!(!owner.script_input_enabled());
    assert!(peer.script_input_enabled());
    assert!(
        peer.scenario.scripting.mission_scripts
            .drain_named_timer_mutations()
            .is_empty()
    );
    assert!(
        peer.scenario.scripting.mission_scripts
            .drain_popup_message_requests()
            .is_empty()
    );
}

#[test]
fn named_kill_topple_callback_reads_only_the_supplied_interpreter() {
    let source = "Object AuthoredToppleTarget\n KindOf = STRUCTURE\n Body = ActiveBody ModuleTag_Body\n MaxHealth = 100\n InitialHealth = 100\n End\n Behavior = StructureToppleUpdate ModuleTag_Fall\n End\nEnd\n";
    let mut owner = GameLogic::new();
    owner
        .admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "owned-lifecycle.ini".to_owned(),
                source.to_owned(),
            )])
            .unwrap(),
        )
        .unwrap();
    let id = owner
        .create_object("AuthoredToppleTarget", Team::Neutral, Vec3::ZERO)
        .unwrap();
    owner.host_object_mut(id).unwrap().identity.name = "ToppleTarget".into();
    owner.initialize_receiving_named_cache_for_fixture();
    let supplied = gamelogic::scripting::engine::ScriptEngine::new_in_published_world().unwrap();
    let foreign = gamelogic::scripting::engine::ScriptEngine::new_in_published_world().unwrap();
    supplied.set_topple_direction("ToppleTarget", Some(glam::Vec3::new(0.0, 1.0, 0.0)));
    foreign.set_topple_direction("ToppleTarget", Some(glam::Vec3::new(1.0, 0.0, 0.0)));
    struct NestedKill<'a> {
        owner: &'a mut GameLogic,
        supplied: &'a gamelogic::scripting::engine::ScriptEngine,
    }
    impl generals_sim::scripting::driver::ScriptExecutionDriver for NestedKill<'_> {
        fn after_action(&mut self) -> generals_sim::GameLogicResult<()> {
            Ok(())
        }

        fn object_lifecycle(
            &mut self,
            _: &generals_sim::scripting::lifecycle_actions::LifecycleAction,
            _: Option<generals_game_domain::primitives::ObjectID>,
            _: Option<generals_sim::team::TeamID>,
            _: Option<generals_sim::team::TeamID>,
        ) -> Option<generals_sim::GameLogicResult<()>> {
            // Public execution ingress installs the foreign interpreter while
            // the actual nested kill still receives the driving interpreter.
            execute(
                self.owner,
                self.supplied,
                ScriptActionType::NamedKill,
                "ToppleTarget",
            );
            Some(Ok(()))
        }
    }
    let mut nested = NestedKill {
        owner: &mut owner,
        supplied: &supplied,
    };
    foreign.friend_execute_action_with_driver(
        &action(ScriptActionType::NamedKill, "ToppleTarget"),
        None,
        generals_sim::scripting::context::ScriptContext::at_frame(11),
        &mut nested,
    );
    let topple = owner
        .host_object(id)
        .unwrap()
        .display.collapse.structure_topple_data
        .as_ref()
        .unwrap();
    assert_eq!(topple.dir_x, 0.0);
    assert_eq!(topple.dir_y, 1.0);
}

#[test]
fn player_kill_targets_exact_same_faction_owner_and_missing_is_inert() {
    let base = crate::fixture_content::FixtureObject::new("OwnedBase")
        .kind_of("STRUCTURE MP_COUNT_FOR_VICTORY")
        .health(1000.0);
    let (mut owner, id, _) = super::named_command_test_support::world_with(&[base], &[], "");
    let center = owner
        .create_object_for_player("OwnedBase", 1, Vec3::new(100.0, 100.0, 0.0))
        .unwrap();
    owner.add_player(Player::new(3, Team::USA, "SameFactionPeer", true));
    let other = owner
        .create_object_for_player("OwnedNamedInfantry", 3, Vec3::ZERO)
        .unwrap();
    let engine = gamelogic::scripting::engine::ScriptEngine::new_in_published_world().unwrap();
    execute(&mut owner, &engine, ScriptActionType::PlayerKill, "Missing");
    assert!(owner.player_elimination(1).is_none());
    assert!(owner.host_object(id).unwrap().is_alive());
    execute(
        &mut owner,
        &engine,
        ScriptActionType::PlayerKill,
        "NamedOwner",
    );
    assert!(!owner.host_object(id).unwrap().is_alive());
    assert!(owner.host_object(other).unwrap().is_alive());
    assert!(owner.roster.players[&3].is_alive);
    assert!(!owner.host_object(center).unwrap().is_alive());
    // The victory pass follows the script and observes the now-empty base.
    // Preserve the original trigger and its pre-cleanup building count.
    owner.kill_player_for_victory(1).unwrap();
    let event = owner.player_elimination(1).unwrap();
    assert_eq!((event.live_structures, event.victory_buildings), (1, 1));
    assert!(matches!(
        &event.cause,
        crate::game_logic::EliminationSource::PlayerKill { target, .. } if target == "NamedOwner"
    ));
    assert!(owner.player_elimination(3).is_none());
}
