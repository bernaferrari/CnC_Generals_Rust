use super::*;
use crate::game_logic::game_logic::world_objects::SpawnTeam;

#[test]
fn live_host_injects_completed_waypoint_labels_and_shroud_discovered_by() {
    use generals_sim::object::ObjectShroudStatus;
    use gamelogic::object::registry::OBJECT_REGISTRY;

    use gamelogic::system::shroud_manager::get_shroud_manager;

    OBJECT_REGISTRY.clear();

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "PlyrAmerica", true));
    logic.add_player(Player::new(2, Team::China, "PlyrChina", false));
    let mut t = ThingTemplate::new("NamedScout");
    t.set_health(100.0);
    logic.definitions.templates.insert("NamedScout".into(), t);
    let id = logic
        .create_object_for_player("NamedScout", 2, Vec3::new(10.0, 0.0, 20.0))
        .expect("unit");
    if let Some(o) = logic.host_object_mut(id) {
        o.identity.name = "MapNamedScout".into();
        o.motion.navigation.completed_waypoint_labels = vec!["HeroPath".into()];
    }
    {
        let shroud_manager = get_shroud_manager();
        let mut shroud = shroud_manager.lock().expect("shroud");
        shroud.set_host_object_shroud_status(1, id.0, ObjectShroudStatus::Shrouded);
        shroud.set_host_object_shroud_status(2, id.0, ObjectShroudStatus::Clear);
    }
    logic.inject_host_script_query_snapshot();
    let obj = gamelogic::scripting::HostScriptQuery::of(&logic.services.world_services).host_script_query_object("MapNamedScout").expect("snapshot");
    assert_eq!(obj.waypoint_labels, vec!["HeroPath".to_string()]);
    assert!(
        obj.discovered_by
            .iter()
            .any(|n| n.eq_ignore_ascii_case("PlyrChina")),
        "owner is CLEAR"
    );
    assert!(
        !obj.discovered_by
            .iter()
            .any(|n| n.eq_ignore_ascii_case("PlyrAmerica")),
        "shrouded player must not discover"
    );
    assert_eq!(
        gamelogic::scripting::HostScriptQuery::of(&logic.services.world_services).host_script_query_object_by_id(id.0).map(|o| o.id),
        Some(id.0)
    );
    assert!(OBJECT_REGISTRY.is_empty());
}

#[test]
fn live_named_and_skirmish_conditions_use_receiving_driver() {
    use generals_sim::scripting::program::{
        Condition, ConditionType, OrCondition, Parameter, ParameterType, Script,
    };
    use gamelogic::scripting::engine::ScriptEngine;

    fn world(completed: bool) -> (GameLogic, ObjectId) {
        let mut logic = GameLogic::new();
        logic.add_player(
            Player::new(1, Team::USA, "PlyrAmerica", true).with_script_identity("PlyrAmerica"),
        );
        logic.add_player(
            Player::new(2, Team::China, "PlyrChina", false).with_script_identity("PlyrChina"),
        );
        // The original named/team completion conditions require an actual AI
        // interface. Author that fixture capability rather than relying on a
        // global query snapshot which omitted the interface check.
        let mut template = ThingTemplate::new("NamedCannon");
        template.set_health(1000.0);
        template.set_authored_ai_update_interface(Some(true));
        logic.definitions.templates.insert("NamedCannon".into(), template);
        let team_id = {
            let mut factory = logic.team_factory.lock().unwrap();
            factory
                .init_team_owned(
                    "USA_Superweapons".into(),
                    "PlyrAmerica".into(),
                    true,
                    None,
                    Some(1),
                )
                .unwrap();
            let team = factory.find_team("USA_Superweapons").unwrap();
            let id = team.read().unwrap().get_id();
            id
        };
        let id = logic
            .create_object_on_exact_script_team_with_effects_checked(
                "NamedCannon",
                1,
                SpawnTeam::active("USA_Superweapons", team_id),
                Vec3::new(5., 0., 5.),
                None,
                &mut crate::game_logic::ScriptPresentationEffects::default(),
            )
            .unwrap()
            .unwrap();
        assert!(logic.set_host_object_name(id, "ParticleCannon"));
        if completed {
            logic.host_object_mut(id).unwrap().motion.navigation.completed_waypoint_labels =
                vec!["HeroPath".into(), String::new(), "OtherPath".into()];
        }
        logic.install_owned_script_engine(ScriptEngine::new_in_published_world().unwrap());
        logic.initialize_receiving_named_cache_for_fixture();
        (logic, id)
    }
    fn condition(kind: ConditionType, parameters: &[(ParameterType, &str)]) -> Condition {
        let mut value = Condition::new(kind);
        for &(kind, name) in parameters {
            value
                .add_parameter(Parameter::with_string(kind, name.into()))
                .unwrap();
        }
        value
    }
    fn evaluate(logic: &mut GameLogic, condition: Condition) -> bool {
        let mut branch = OrCondition::new();
        branch.set_first_and_condition(Some(Box::new(condition)));
        let mut script = Script::new();
        script.condition = Some(Box::new(branch));
        logic
            .with_owned_script_engine(|engine, world| {
                world.evaluate_owned_script_conditions(world.script_execution_for(engine), &mut script, None)
            })
            .unwrap()
    }
    fn named(path: &str) -> Condition {
        condition(
            ConditionType::NamedReachedWaypointsEnd,
            &[
                (ParameterType::Unit, "ParticleCannon"),
                (ParameterType::WaypointPath, path),
            ],
        )
    }
    fn team(path: &str) -> Condition {
        condition(
            ConditionType::TeamReachedWaypointsEnd,
            &[
                (ParameterType::Team, "USA_Superweapons"),
                (ParameterType::WaypointPath, path),
            ],
        )
    }
    fn triggered() -> Condition {
        condition(
            ConditionType::PlayerTriggeredSpecialPowerFromNamed,
            &[
                (ParameterType::Side, "PlyrAmerica"),
                (
                    ParameterType::SpecialPower,
                    "SuperweaponParticleUplinkCannon",
                ),
                (ParameterType::Unit, "ParticleCannon"),
            ],
        )
    }
    let (mut logic, id) = world(true);
    let (mut peer, peer_id) = world(false);
    assert_eq!(id, peer_id);
    assert_eq!(
        logic.host_object(id).unwrap().identity.team_instance_name,
        "USA_Superweapons"
    );
    logic
        .with_owned_script_engine(|engine, _| {
            engine.notify_of_triggered_special_power(1, "SuperweaponParticleUplinkCannon", id.0)
        })
        .unwrap();
    // Original three positive gameplay assertions, now the real condition walk.
    assert!(evaluate(&mut logic, triggered()));
    assert!(evaluate(&mut logic, named("HeroPath")));
    assert!(evaluate(&mut logic, team("HeroPath")));
    assert!(
        evaluate(&mut logic, named("")),
        "empty label equality is not rejected"
    );
    assert!(
        !evaluate(&mut peer, named("")),
        "no completed waypoint is false"
    );
    assert!(
        !evaluate(&mut logic, triggered()),
        "original remove=true consumes this owner's event"
    );
    assert!(!evaluate(&mut peer, triggered()));
    assert!(!evaluate(&mut peer, named("HeroPath")));
    assert!(!evaluate(&mut peer, team("HeroPath")));
    assert!(
        !evaluate(&mut logic, named("heropath")),
        "C++ exact path label spelling"
    );
    assert!(!evaluate(
        &mut logic,
        condition(
            ConditionType::NamedReachedWaypointsEnd,
            &[
                (ParameterType::Unit, "MissingCannon"),
                (ParameterType::WaypointPath, "HeroPath")
            ]
        )
    ));
    logic
        .host_object_mut(id)
        .unwrap()
        .template_mut()
        .set_authored_ai_update_interface(Some(false));
    assert!(
        !evaluate(&mut logic, named("HeroPath")),
        "completed label without AI is false"
    );
    logic
        .host_object_mut(id)
        .unwrap()
        .template_mut()
        .set_authored_ai_update_interface(Some(true));
    assert!(evaluate(&mut logic, named("HeroPath")));
    assert!(
        !evaluate(&mut peer, named("HeroPath")),
        "same-ID peer remains incomplete"
    );
}

#[test]
fn live_named_set_attitude_updates_the_receiving_ai() {
    use generals_sim::scripting::program::{Parameter, ParameterType, ScriptAction, ScriptActionType};

    let mut logic = GameLogic::new();
    let mut template = ThingTemplate::new("Hero");
    template.set_health(100.0);
    template.set_authored_ai_update_interface(Some(true));
    logic.definitions.templates.insert("Hero".into(), template);
    let id = logic
        .create_object("Hero", Team::USA, Vec3::new(8.0, 0.0, 4.0))
        .expect("hero");
    assert!(logic.set_host_object_name(id, "ScriptHero"));
    assert!(logic.add_receiving_named_script_object(id));

    for mood in [2, 3] {
        let mut action = ScriptAction::new(ScriptActionType::NamedSetAttitude);
        action
            .add_parameter(Parameter::with_string(ParameterType::Unit, "ScriptHero".into()))
            .unwrap();
        action
            .add_parameter(Parameter::with_int(ParameterType::AiMood, mood))
            .unwrap();
        logic.execute_owned_script_action_for_test(&action);
        assert_eq!(i32::from(logic.host_object(id).unwrap().orders.ai_attitude), mood);
    }
}

fn execute_script_stopping_distance(logic: &mut GameLogic, unit: &str, distance: f32) {
    use generals_sim::scripting::program::{Parameter, ParameterType, ScriptAction, ScriptActionType};

    let mut action = ScriptAction::new(ScriptActionType::NamedSetStoppingDistance);
    action
        .add_parameter(Parameter::with_string(ParameterType::Unit, unit.into()))
        .unwrap();
    action
        .add_parameter(Parameter::with_real(ParameterType::Real, distance))
        .unwrap();
    logic.execute_owned_script_action_for_test(&action);
}

#[test]
fn live_set_stopping_distance_arrives_at_scripted_band() {
    let mut logic = GameLogic::new();
    logic.admit_default_locomotors_if_unadmitted();
    let mut t = ThingTemplate::new("Scout");
    t.add_kind_of(KindOf::Infantry);
    t.set_health(100.0);
    t.set_locomotor_name(crate::game_logic::locomotor_bootstrap::BASIC_HUMAN_LOCOMOTOR);
    logic.definitions.templates.insert("Scout".into(), t);
    let id = logic
        .create_object("Scout", Team::USA, Vec3::ZERO)
        .expect("scout");
    assert!(logic.set_host_object_name(id, "Scout"));
    assert!(logic.add_receiving_named_script_object(id));
    let object = logic.host_object_mut(id).unwrap();
    assert!(object.motion.locomotor.selected_locomotor_definition.is_some());
    object.request_path(Vec3::new(10.0, 0.0, 0.0), None);

    execute_script_stopping_distance(&mut logic, "Scout", 25.0);
    assert_eq!(logic.host_object(id).unwrap().motion.navigation.close_enough_dist, Some(25.0));
    let _ = logic.update_movement(&[id], 1.0 / 30.0);
    assert!(
        logic.host_object(id).unwrap().movement.target_position.is_none(),
        "scripted closeEnoughDist 25 must stop a 10wu goal"
    );

    for distance in [0.25, f32::NAN] {
        execute_script_stopping_distance(&mut logic, "Scout", distance);
        assert_eq!(
            logic.host_object(id).unwrap().motion.navigation.close_enough_dist,
            Some(25.0),
            "C++ only writes stoppingDistance >= 0.5"
        );
    }
}

#[test]
fn live_set_stopping_distance_requires_a_current_locomotor() {
    let mut logic = GameLogic::new();
    let mut scout = ThingTemplate::new("StopDistRanger");
    scout.add_kind_of(KindOf::Infantry);
    scout.set_health(100.0);
    logic.definitions.templates.insert("StopDistRanger".into(), scout);
    let id = logic
        .create_object("StopDistRanger", Team::USA, Vec3::ZERO)
        .expect("ranger");
    assert!(logic.set_host_object_name(id, "ScoutWithoutLocomotor"));
    assert!(logic.add_receiving_named_script_object(id));
    let object = logic.host_object_mut(id).unwrap();
    assert!(object.has_ai_update_interface());
    assert!(object.motion.locomotor.selected_locomotor_definition.is_none());
    object.motion.navigation.close_enough_dist = Some(6.0);

    execute_script_stopping_distance(&mut logic, "ScoutWithoutLocomotor", 25.0);

    assert_eq!(logic.host_object(id).unwrap().motion.navigation.close_enough_dist, Some(6.0));
}

#[test]
fn live_named_enter_and_exit_all_drain_ai_enter_evacuate() {
    use crate::game_logic::AIState;
    use generals_sim::scripting::program::{
        Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
        ScriptActionType, ScriptList,
    };
    use gamelogic::scripting::engine::ScriptEngine;
    fn world(offset: f32) -> (GameLogic, ObjectId, ObjectId) {
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(1, Team::USA, "PlyrAmerica", true));
        let mut ranger = ThingTemplate::new("GarrEnterRanger");
        ranger.add_kind_of(KindOf::Infantry).set_health(100.0);
        ranger.set_authored_ai_update_interface(Some(true));
        ranger.transport.transport_slot_count = Some(1);
        logic.definitions.templates.insert("GarrEnterRanger".into(), ranger);
        let mut humvee = ThingTemplate::new("GarrEnterHumvee");
        humvee
            .add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Transport)
            .set_health(400.0);
        humvee.set_authored_ai_update_interface(Some(true));
        humvee.transport.contain_module = crate::game_logic::ContainModuleMetadata {
            kind: crate::game_logic::ContainModuleKind::Transport,
            slots: Some(8),
            admission: crate::game_logic::ContainAdmission::InfantryOnly,
            is_enclosing_container: true,
            allow_allies_inside: true,
            ..Default::default()
        };
        logic.definitions.templates.insert("GarrEnterHumvee".into(), humvee);
        let infantry = logic
            .create_object_for_player("GarrEnterRanger", 1, Vec3::new(50.0 + offset, 0.0, 50.0))
            .unwrap();
        let transport = logic
            .create_object_for_player("GarrEnterHumvee", 1, Vec3::new(80.0 + offset, 0.0, 50.0))
            .unwrap();
        logic.host_object_mut(infantry).unwrap().identity.name = "NamedRanger".into();
        let unit = logic.host_object_mut(transport).unwrap();
        unit.identity.name = "NamedHumvee".into();
        unit.transit.passengers.max_transport = 8;
        (logic, infantry, transport)
    }
    fn execute(logic: &mut GameLogic, kind: ScriptActionType, names: &[&str]) {
        let mut action = ScriptAction::new(kind);
        for name in names {
            action
                .add_parameter(Parameter::with_string(ParameterType::Unit, (*name).into()))
                .unwrap();
        }
        let mut branch = OrCondition::new();
        branch
            .set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
        let mut script = Script::new();
        script.script_name = "OwnedNamedContainmentAction".into();
        script.is_one_shot = true;
        script.condition = Some(Box::new(branch));
        script.action = Some(Box::new(action));
        let mut list = ScriptList::new();
        list.append_script(Box::new(script));
        let engine = ScriptEngine::new_in_published_world().unwrap();
        engine
            .set_script_list_for_player(0, Some(Box::new(list)))
            .unwrap();
        logic
            .update_local_script_engine_with_owner(&engine)
            .unwrap();
    }
    fn contain(logic: &mut GameLogic, infantry: ObjectId, transport: ObjectId) {
        logic
            .host_object_mut(transport)
            .unwrap()
            .transit.occupants
            .push(infantry);
        let ai_entry_frame = logic.timing.frame;
        let (infantry, fixture_partition_infantry) =
            logic.host_object_and_partition_mut(infantry).unwrap();
        infantry.set_contained_by_with_partition_owner(
            Some(transport),
            true,
            fixture_partition_infantry,
        );
        infantry.set_ai_state(
            AIState::Idle,
            ai_entry_frame,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        infantry.targeting.target = None;
    }
    let (mut logic, infantry, transport) = world(0.0);
    let (mut foreign, foreign_infantry, foreign_transport) = world(100.0);
    assert_eq!((infantry, transport), (foreign_infantry, foreign_transport));
    contain(&mut foreign, foreign_infantry, foreign_transport);
    let foreign_position = foreign
        .host_object(foreign_infantry)
        .unwrap()
        .get_position();
    logic
        .host_object_mut(infantry)
        .unwrap()
        .set_formation(37, glam::Vec2::new(3.0, 7.0));
    execute(
        &mut logic,
        ScriptActionType::NamedEnterNamed,
        &["NamedRanger", "NamedHumvee"],
    );
    let infantry_after = logic.host_object(infantry).expect("infantry after enter");
    assert_eq!(
        infantry_after.targeting.target,
        Some(transport),
        "NAMED_ENTER_NAMED must issue the owning aiEnter"
    );
    assert_eq!(infantry_after.ai_state(), AIState::Entering);
    assert_eq!(infantry_after.motion.navigation.formation_id, 37);
    assert_eq!(infantry_after.motion.navigation.formation_offset, glam::Vec2::new(3.0, 7.0));
    assert_eq!(
        infantry_after.orders.last_command_source,
        crate::game_logic::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT
    );
    assert_eq!(foreign.host_object(foreign_infantry).unwrap().targeting.target, None);
    assert_eq!(
        foreign.host_object(foreign_infantry).unwrap().ai_state(),
        AIState::Idle
    );
    assert_eq!(
        foreign.host_object(foreign_infantry).unwrap().transit.contained_by,
        Some(foreign_transport)
    );
    // Explicit stage setup retains the existing enter-order/evacuation contract;
    // this does not claim that the path arrival admitted the passenger.
    contain(&mut logic, infantry, transport);
    execute(&mut logic, ScriptActionType::NamedExitAll, &["NamedHumvee"]);
    // CPP privateEvacuate orders Exit; the following AI update performs
    // physical removal after observing the receiving container's readiness.
    assert_eq!(
        logic.host_object(infantry).unwrap().ai_state(),
        AIState::Exiting
    );
    assert_eq!(
        logic.host_object(infantry).unwrap().transit.contained_by,
        Some(transport)
    );
    logic.update_owned_passenger_exit(infantry).unwrap();
    let infantry_after_exit = logic.host_object(infantry).expect("infantry after exit");
    assert!(
        infantry_after_exit.transit.contained_by.is_none(),
        "NAMED_EXIT_ALL must issue the owning aiEvacuate"
    );
    assert!(logic.host_object(transport).unwrap().transit.occupants.is_empty());
    assert_eq!(
        foreign.host_object(foreign_transport).unwrap().transit.occupants,
        vec![foreign_infantry]
    );
    assert_eq!(
        foreign.host_object(foreign_infantry).unwrap().transit.contained_by,
        Some(foreign_transport)
    );
    assert_eq!(
        foreign
            .host_object(foreign_infantry)
            .unwrap()
            .get_position(),
        foreign_position
    );
    execute(
        &mut logic,
        ScriptActionType::NamedEnterNamed,
        &["Absent", "NamedHumvee"],
    );
    execute(&mut logic, ScriptActionType::NamedExitAll, &["Absent"]);
    assert!(logic.host_object(transport).unwrap().transit.occupants.is_empty());
    logic.reset();
    drop(logic);
    assert_eq!(
        foreign.host_object(foreign_transport).unwrap().transit.occupants,
        vec![foreign_infantry]
    );
    assert_eq!(
        foreign.host_object(foreign_infantry).unwrap().transit.contained_by,
        Some(foreign_transport)
    );
}

#[test]
fn live_team_garrison_specific_building_drains_ai_enter() {
    use crate::game_logic::AIState;
    use crate::game_logic::{BuildingData, BuildingType};
    use gamelogic::object::registry::OBJECT_REGISTRY;
    use generals_sim::scripting::program::{
        Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
        ScriptActionType, ScriptList,
    };
    use gamelogic::scripting::engine::ScriptEngine;

    OBJECT_REGISTRY.clear();
    fn world() -> (GameLogic, ObjectId, ObjectId) {
        let mut logic = GameLogic::new();
        logic.add_player(Player::new(1, Team::USA, "PlyrAmerica", true));
        let mut ranger = ThingTemplate::new("GarrBunkRanger");
        ranger.add_kind_of(KindOf::Infantry);
        ranger.set_health(100.0);
        logic.definitions.templates.insert("GarrBunkRanger".into(), ranger);
        let mut bunker_t = ThingTemplate::new("GarrBunk");
        bunker_t.add_kind_of(KindOf::Structure);
        bunker_t.set_health(800.0);
        logic.definitions.templates.insert("GarrBunk".into(), bunker_t);

        let team_id = {
            let mut factory = logic.team_factory.lock().unwrap();
            let (_, effects) = factory
                .init_team_owned_with_effects(
                    "USA_Infantry".into(),
                    "PlyrAmerica".into(),
                    true,
                    None,
                    Some(1),
                )
                .unwrap();
            assert!(effects.is_empty());
            factory
                .instances()
                .first_for_prototype("USA_Infantry")
                .unwrap()
                .read()
                .unwrap()
                .get_id()
        };
        let infantry = logic
            .create_object_on_exact_script_team_with_effects_checked(
                "GarrBunkRanger",
                1,
                SpawnTeam::active("USA_Infantry", team_id),
                Vec3::new(20.0, 0.0, 20.0),
                None,
                &mut Default::default(),
            )
            .unwrap()
            .expect("infantry on actual receiving Team");
        assert_eq!(
            logic.host_object(infantry).unwrap().identity.team_instance_id,
            Some(team_id)
        );
        assert!(logic
            .team_factory
            .lock()
            .unwrap()
            .instances()
            .find_by_id(team_id)
            .unwrap()
            .read()
            .unwrap()
            .has_member(infantry.0));
        let bunker = logic
            .create_object("GarrBunk", Team::USA, Vec3::new(60.0, 0.0, 20.0))
            .expect("bunker");
        let obj = logic.host_object_mut(bunker).unwrap();
        obj.identity.name = "NamedBunker".into();
        obj.owner_player_id = Some(1);
        let mut bd = BuildingData::new(BuildingType::Bunker);
        bd.max_garrison = 5;
        obj.work.building_data = Some(Box::new(bd));
        logic.initialize_receiving_named_cache_for_fixture();
        (logic, infantry, bunker)
    }
    fn execute_team_garrison(logic: &mut GameLogic) {
        let mut action = ScriptAction::new(ScriptActionType::TeamGarrisonSpecificBuilding);
        action
            .add_parameter(Parameter::with_string(
                ParameterType::Team,
                "USA_Infantry".into(),
            ))
            .unwrap();
        action
            .add_parameter(Parameter::with_string(
                ParameterType::Unit,
                "NamedBunker".into(),
            ))
            .unwrap();
        let mut condition = OrCondition::new();
        condition
            .set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
        let mut script = Script::new();
        script.script_name = "OwnedTeamGarrisonAction".into();
        script.is_one_shot = true;
        script.condition = Some(Box::new(condition));
        script.action = Some(Box::new(action));
        let mut list = ScriptList::new();
        list.append_script(Box::new(script));
        let engine = ScriptEngine::new_in_published_world().unwrap();
        engine
            .set_script_list_for_player(0, Some(Box::new(list)))
            .unwrap();
        logic
            .update_local_script_engine_with_owner(&engine)
            .unwrap();
    }

    let (mut first, first_infantry, first_bunker) = world();
    let (mut second, second_infantry, second_bunker) = world();
    assert_eq!(first_infantry, second_infantry, "same-ID control");
    assert_eq!(first_bunker, second_bunker, "same-ID control");
    execute_team_garrison(&mut first);
    assert_eq!(
        first.host_object(first_infantry).unwrap().targeting.target,
        Some(first_bunker)
    );
    assert_eq!(
        first.host_object(first_infantry).unwrap().ai_state(),
        AIState::Entering
    );
    assert!(second
        .host_object(second_infantry)
        .unwrap()
        .targeting.target
        .is_none());
    assert!(second
        .host_object(second_infantry)
        .unwrap()
        .transit.occupants
        .is_empty());
    execute_team_garrison(&mut second);
    assert_eq!(
        second.host_object(second_infantry).unwrap().targeting.target,
        Some(second_bunker)
    );
    assert_eq!(
        second.host_object(second_infantry).unwrap().ai_state(),
        AIState::Entering
    );
    assert_eq!(
        first.host_object(first_infantry).unwrap().targeting.target,
        Some(first_bunker)
    );
    assert!(OBJECT_REGISTRY.is_empty());
}

#[test]
fn live_team_garrison_nearest_preserves_roster_order_for_membership() {
    use generals_sim::scripting::program::{
        Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
        ScriptActionType, ScriptList,
    };
    use gamelogic::scripting::engine::ScriptEngine;
    let mut logic = GameLogic::new();
    logic.add_player(
        Player::new(1, Team::USA, "RosterOwner", true).with_script_identity("RosterOwner"),
    );
    let mut infantry_template = ThingTemplate::new("RosterOrderInfantry");
    infantry_template
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0)
        .set_authored_ai_update_interface(Some(true));
    logic
        .definitions.templates
        .insert(infantry_template.name.clone(), infantry_template);
    let mut bunker_template = ThingTemplate::new("RosterOrderBunker");
    bunker_template
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(800.0);
    logic
        .definitions.templates
        .insert(bunker_template.name.clone(), bunker_template);

    // The lower-ID infantry is deliberately second in the admitted Team roster.
    let first_by_id = logic
        .create_object_for_player("RosterOrderInfantry", 1, Vec3::new(90.0, 0.0, 20.0))
        .unwrap();
    let first_by_roster = logic
        .create_object_for_player("RosterOrderInfantry", 1, Vec3::new(10.0, 0.0, 20.0))
        .unwrap();
    let bunker = logic
        .create_object_for_player("RosterOrderBunker", 1, Vec3::new(12.0, 0.0, 20.0))
        .unwrap();
    logic.host_object_mut(bunker).unwrap().work.building_data = Some({
        let mut data = BuildingData::new(BuildingType::Bunker);
        data.max_garrison = 1;
        Box::new(data)
    });

    let roster = {
        let mut factory = logic.team_factory.lock().unwrap();
        factory
            .init_team_owned("RosterOrderTeam".into(), "RosterOwner".into(), false, None, Some(1))
            .unwrap();
        factory.create_team("RosterOrderTeam").unwrap()
    };
    for id in [first_by_roster, first_by_id] {
        logic.host_object_mut(id).unwrap().identity.team_instance_name = "RosterOrderTeam".into();
    }
    // C++ Object::setTeam prepends each member (Object.cpp:849), so the
    // head-of-list roster order is the reverse of admission order. The C++
    // action iterates the list from the head; pin the roster directly so
    // `first_by_roster` (the higher ID) really is the head member.
    roster
        .write()
        .unwrap()
        .restore_owned_members(&[first_by_roster.0, first_by_id.0]);
    roster.write().unwrap().set_active();

    let mut action = ScriptAction::new(ScriptActionType::TeamGarrisonNearestBuilding);
    action
        .add_parameter(Parameter::with_string(
            ParameterType::Team,
            "RosterOrderTeam".into(),
        ))
        .unwrap();
    let mut condition = OrCondition::new();
    condition.set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
    let mut script = Script::new();
    script.script_name = "RosterOrderedNearestGarrison".into();
    script.is_one_shot = true;
    script.condition = Some(Box::new(condition));
    script.action = Some(Box::new(action));
    let mut scripts = ScriptList::new();
    scripts.append_script(Box::new(script));
    let engine = ScriptEngine::new_with_services(&logic.services.world_services).unwrap();
    engine
        .set_script_list_for_player(0, Some(Box::new(scripts)))
        .unwrap();
    logic.update_local_script_engine_with_owner(&engine).unwrap();

    assert_eq!(
        logic.host_object(first_by_roster).unwrap().targeting.target,
        Some(bunker),
        "Team roster order chooses the first unit for the only garrison slot"
    );
    assert!(logic.host_object(first_by_id).unwrap().targeting.target.is_none());
}
