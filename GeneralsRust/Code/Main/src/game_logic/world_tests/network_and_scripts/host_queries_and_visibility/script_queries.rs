use super::*;

// Historical name: correctness must not require a process registry to be empty.
// Both worlds use real Main objects and the production roster projection.
#[test]
fn host_named_unit_found_with_empty_object_registry() {
    use game_engine::common::ascii_string::AsciiString;
    use glam::IVec3 as ICoord3D;
    use game_engine::polygon_trigger::PolygonTrigger;
    let mut logic = GameLogic::new();
    let mut template = ThingTemplate::new("NamedScout");
    template.set_health(100.0);
    logic
        .definitions.templates
        .insert("NamedScout".into(), template.clone());
    let id = logic
        .create_object("NamedScout", Team::USA, Vec3::new(10.0, 0.0, 20.0))
        .expect("unit");
    logic.host_object_mut(id).unwrap().identity.name = "MapNamedScout".into();
    logic.initialize_receiving_named_cache_for_fixture();
    assert_eq!(logic.host_named_unit_id("MapNamedScout"), Some(id));
    assert!(logic.host_team_unit_ids(Team::USA).contains(&id));
    assert!(
        !logic
            .host_area_unit_ids(Vec3::ZERO, Vec3::new(15.0, 0.0, 25.0))
            .is_empty()
    );
    logic.set_fixture_object_position(id, Vec3::new(10.0, 42.0, 20.0));
    let snapshot = logic.build_host_script_query_snapshot();
    assert_eq!(snapshot.named_unit_id("MapNamedScout"), Some(id.0));
    let object = snapshot.object_by_id(id.0).expect("projected actual owner");
    assert_eq!(object.x, 10.0);
    assert_eq!(object.y, 42.0);
    assert_eq!(object.z, 20.0);
    assert_eq!(snapshot.named_unit_alive("MapNamedScout"), Some(true));
    assert!(snapshot.has_any());
    assert!(!snapshot.team_unit_ids(Team::USA as u32).is_empty());
    let pad = |id, name: &str, min, max| {
        PolygonTrigger::new(
            id,
            AsciiString::from(name),
            vec![
                ICoord3D::new(min, min, 0),
                ICoord3D::new(max, min, 0),
                ICoord3D::new(max, max, 0),
                ICoord3D::new(min, max, 0),
            ],
        )
    };
    {
        let mut triggers = logic.host_trigger_world.lock().unwrap();
        assert_eq!(
            snapshot.named_unit_in_named_area("MapNamedScout", "NoSuchTriggerArea", &triggers),
            None
        );
        triggers.set_trigger_areas(&[
            PolygonTrigger::new(
                7100,
                AsciiString::from("ScoutPad"),
                vec![
                    ICoord3D::new(0, 0, 0),
                    ICoord3D::new(15, 0, 0),
                    ICoord3D::new(15, 25, 0),
                    ICoord3D::new(0, 25, 0),
                ],
            ),
            pad(7101, "FarPad", 100, 110),
        ]);
        assert_eq!(
            snapshot.named_unit_in_named_area("MapNamedScout", "ScoutPad", &triggers),
            Some(true)
        );
        assert_eq!(
            snapshot.named_unit_in_named_area("MapNamedScout", "FarPad", &triggers),
            Some(false)
        );
        assert_eq!(
            snapshot.named_unit_in_named_area("MapNamedScout", "NoSuchTriggerArea", &triggers),
            None
        );
    }
    // The existing AABB compatibility query keeps its alive filter; polygon
    // membership observes an existing body's position even when it is dead.
    let mut pads = snapshot.clone();
    pads.areas
        .insert("SnapshotPad".into(), (0.0, 0.0, 15.0, 25.0));
    let mut dead = pads.clone();
    dead.objects
        .iter_mut()
        .find(|object| object.id == id.0)
        .unwrap()
        .alive = false;
    {
        let triggers = logic.host_trigger_world.lock().unwrap();
        assert_eq!(
            pads.named_unit_in_named_area("MapNamedScout", "SnapshotPad", &triggers),
            Some(true)
        );
        assert_eq!(
            dead.named_unit_in_named_area("MapNamedScout", "SnapshotPad", &triggers),
            Some(false)
        );
        assert_eq!(
            dead.named_unit_in_named_area("MapNamedScout", "ScoutPad", &triggers),
            Some(true)
        );
        assert_eq!(
            pads.named_unit_in_named_area("MissingUnit", "ScoutPad", &triggers),
            Some(false)
        );
        assert_eq!(
            pads.named_unit_in_named_area("MapNamedScout", "", &triggers),
            None
        );
    }
    let mut foreign = GameLogic::new();
    foreign.definitions.templates.insert("NamedScout".into(), template);
    let foreign_id = foreign
        .create_object("NamedScout", Team::GLA, Vec3::new(105.0, 7.0, 105.0))
        .expect("foreign unit");
    assert_eq!(foreign_id, id, "identity is local to each world");
    let decoy = foreign.host_object_mut(foreign_id).unwrap();
    decoy.identity.name = "MapNamedScout".into();
    decoy.active_body_ledger.health.current = 0.0;
    foreign.initialize_receiving_named_cache_for_fixture();
    foreign
        .host_trigger_world
        .lock()
        .unwrap()
        .set_trigger_areas(&[pad(7100, "ScoutPad", 100, 110)]);
    let decoy_snapshot = foreign.build_host_script_query_snapshot();
    assert_eq!(decoy_snapshot.named_unit_id("MapNamedScout"), Some(id.0));
    assert_eq!(
        decoy_snapshot.named_unit_alive("MapNamedScout"),
        Some(false)
    );
    assert_eq!(decoy_snapshot.object_by_id(id.0).unwrap().y, 7.0);
    assert!(decoy_snapshot.team_unit_ids(Team::GLA as u32).is_empty());
    {
        let triggers = foreign.host_trigger_world.lock().unwrap();
        assert_eq!(
            decoy_snapshot.named_unit_in_named_area("MapNamedScout", "ScoutPad", &triggers),
            Some(true)
        );
    }
    foreign.host_trigger_world.lock().unwrap().clear();
    drop(foreign);
    let after = logic.build_host_script_query_snapshot();
    assert_eq!(after.named_unit_id("MapNamedScout"), Some(id.0));
    assert_eq!(after.named_unit_alive("MapNamedScout"), Some(true));
    assert_eq!(after.object_by_id(id.0).unwrap().y, 42.0);
    assert_eq!(after.team_unit_ids(Team::USA as u32), &[id.0]);
    let triggers = logic.host_trigger_world.lock().unwrap();
    assert_eq!(
        after.named_unit_in_named_area("MapNamedScout", "ScoutPad", &triggers),
        Some(true)
    );
    assert_eq!(
        after.named_unit_in_named_area("MapNamedScout", "FarPad", &triggers),
        Some(false)
    );
}

#[test]
fn live_executor_named_team_conditions_use_host_snapshot() {
    use gamelogic::object::registry::OBJECT_REGISTRY;
    use generals_sim::scripting::program::{Condition, ConditionType, Parameter, ParameterType};
    use gamelogic::scripting::engine::get_named_object_tracker;

    assert!(OBJECT_REGISTRY.is_empty());
    get_named_object_tracker().clear().unwrap();

    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("NamedScout");
    t.set_health(100.0);
    logic.definitions.templates.insert("NamedScout".into(), t);
    let id = logic
        .create_object("NamedScout", Team::USA, Vec3::new(10.0, 0.0, 20.0))
        .expect("unit");
    if let Some(o) = logic.host_object_mut(id) {
        o.identity.name = "MapNamedScout".into();
        o.identity.team_instance_name = "USA_RangerSquad".into();
        o.owner_player_id = Some(1);
    }
    if let Some(p) = logic.roster.players.get_mut(&1) {
        p.name = "PlyrAmerica".into();
    } else {
        // Host player 1 may already exist; keep whatever name inject reads.
    }
    // The team's roster is the world's own TeamFactory instance (C++
    // Team::addMember); the owned driver reads membership from it.
    {
        let mut factory = logic.team_factory.lock().unwrap();
        factory
            .init_team("USA_RangerSquad".into(), "NamedOwner".into(), false, None)
            .unwrap();
        let team = factory.create_inactive_team("USA_RangerSquad").unwrap();
        let mut team = team.write().unwrap();
        team.set_active();
        team.add_member(id.0);
    }
    logic.initialize_receiving_named_cache_for_fixture();
    logic.inject_host_script_query_snapshot();

    let condition = |kind, parameter_type, name: &str| {
        let mut condition = Condition::new(kind);
        condition
            .add_parameter(Parameter::with_string(parameter_type, name.into()))
            .unwrap();
        condition
    };
    // Each condition runs through this world's own script engine and host
    // driver (the production evaluation path), not a driverless evaluator
    // bound to whatever world happens to be published.
    assert!(logic.owned_script_condition_for_test(condition(
        ConditionType::NamedCreated,
        ParameterType::Unit,
        "MapNamedScout"
    )));
    assert!(!logic.owned_script_condition_for_test(condition(
        ConditionType::NamedTotallyDead,
        ParameterType::Unit,
        "MapNamedScout"
    )));
    assert!(!logic.owned_script_condition_for_test(condition(
        ConditionType::TeamDestroyed,
        ParameterType::Team,
        "USA_RangerSquad"
    )));
    assert!(logic.owned_script_condition_for_test(condition(
        ConditionType::TeamHasUnits,
        ParameterType::Team,
        "USA_RangerSquad"
    )));

    get_named_object_tracker().clear().unwrap();
}

#[test]
fn unit_health_injects_initial_health_not_current_max() {
    // C++ evaluateUnitHealth divides by BodyModule::getInitialHealth,
    // not current max. Live inject used to send max, so INI InitialHealth 80 /
    // MaxHealth 100 at authored start fired at ~80% instead of 100%.
    use generals_sim::scripting::program::{Condition, ConditionType, Parameter, ParameterType};
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("HurtHero");
    t.set_health(100.0);
    logic.definitions.templates.insert("HurtHero".into(), t);
    let id = logic
        .create_object("HurtHero", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("unit");
    if let Some(o) = logic.host_object_mut(id) {
        o.identity.name = "MapHurtHero".into();
        o.active_body_ledger.initial_health = 80.0;
        o.active_body_ledger.health.current = 80.0;
        o.active_body_ledger.health.maximum = 100.0;
        o.active_body_ledger.max_health = 100.0;
    }
    let host = logic.host_object(id).expect("owned body");
    assert!((host.active_body_ledger.initial_health - 80.0).abs() < 1e-4);
    assert!((host.active_body_ledger.health.current - 80.0).abs() < 1e-4);
    let mut ge = Condition::new(ConditionType::UnitHealth);
    ge.add_parameter(Parameter::with_string(
        ParameterType::Unit,
        "MapHurtHero".into(),
    ))
    .unwrap();
    ge.add_parameter(Parameter::with_int(ParameterType::Comparison, 3))
        .unwrap();
    ge.add_parameter(Parameter::with_int(ParameterType::Int, 100))
        .unwrap();
    assert!(
        logic.owned_script_condition_for_test(ge),
        "authored start at InitialHealth is 100% vs leftover InitialHealth"
    );

    // Current-max denominator would report 80 and fail GREATER_EQUAL 100.
    if let Some(o) = logic.host_object_mut(id) {
        assert_eq!(o.unit_health_script_percent(), 100);
    }
}

#[test]
fn host_player_census_injected_for_script_player_conditions() {
    use gamelogic::object::registry::OBJECT_REGISTRY;

    assert!(OBJECT_REGISTRY.is_empty());

    let mut logic = GameLogic::new();
    let mut player =
        Player::new(1, Team::USA, "America display", true).with_script_identity("PlyrAmerica");
    player.resources.supplies = 4_000;
    player.power_produced = 10;
    player.power_consumed = 5;
    logic.add_player(player);

    let mut cc = ThingTemplate::new("AmericaCommandCenter");
    cc.set_health(2000.0);
    cc.add_kind_of(KindOf::Structure);
    cc.add_kind_of(KindOf::CommandCenter);
    cc.add_kind_of(KindOf::MpCountForVictory);
    logic.definitions.templates.insert("AmericaCommandCenter".into(), cc);

    let id = logic
        .create_object_for_player("AmericaCommandCenter", 1, Vec3::new(10.0, 0.0, 20.0))
        .expect("command center");
    assert!(logic.host_object(id).is_some());

    logic.inject_host_script_query_snapshot();
    let census = gamelogic::scripting::HostScriptQuery::of(&logic.services.world_services).host_query_player_census("PlyrAmerica").expect("host census");
    assert_eq!(census.money, 4_000);
    assert!(census.has_sufficient_power());
    assert!(census.has_any_objects);
    assert!(census.has_any_build_facility);
    assert_eq!(census.building_count, 1);
    assert_eq!(census.faction_building_count, 1);
    assert_eq!(
        census
            .template_counts
            .get("americacommandcenter")
            .copied()
            .unwrap_or(0),
        1
    );
    assert_eq!(
        census
            .template_counts_ignore_dead
            .get("americacommandcenter")
            .copied()
            .unwrap_or(0),
        1
    );

    player = Player::new(2, Team::China, "China display", false).with_script_identity("PlyrChina");
    player.resources.supplies = 0;
    player.power_produced = 0;
    player.power_consumed = 8;
    logic.add_player(player);
    logic.inject_host_script_query_snapshot();
    let china = gamelogic::scripting::HostScriptQuery::of(&logic.services.world_services).host_query_player_census("PlyrChina").expect("china census");
    assert_eq!(china.money, 0);
    assert!(!china.has_sufficient_power());
    assert!(!china.has_any_objects);
    assert!(!china.has_any_build_facility);
    assert_eq!(china.building_count, 0);

}

#[test]
fn host_player_census_keeps_same_faction_players_distinct() {

    let mut logic = GameLogic::new();
    logic.add_player(
        Player::new(1, Team::China, "China A display", true).with_script_identity("PlyrChinaA"),
    );
    logic.add_player(
        Player::new(2, Team::China, "China B display", false).with_script_identity("PlyrChinaB"),
    );
    let mut barracks = ThingTemplate::new("ChinaBarracks");
    barracks.set_health(1000.0);
    barracks.add_kind_of(KindOf::Structure);
    logic.definitions.templates.insert("ChinaBarracks".into(), barracks);
    // C++ isBuildFacility: the barracks is required by the infantry.
    let mut needs_barracks = game_engine::common::rts::ProductionPrerequisite::new();
    needs_barracks.add_unit_prereq("ChinaBarracks".into(), false);
    let mut infantry = ThingTemplate::new("ChinaInfantryRedguard");
    infantry.set_health(100.0);
    infantry.add_kind_of(KindOf::Infantry);
    infantry.construction.production_prerequisites.push(needs_barracks);
    logic
        .definitions.templates
        .insert("ChinaInfantryRedguard".into(), infantry);

    logic
        .create_object_for_player("ChinaBarracks", 1, Vec3::new(10.0, 0.0, 20.0))
        .expect("barracks");
    // A faction-only object is ambiguous between two China players.
    logic
        .create_object("ChinaInfantryRedguard", Team::China, Vec3::ZERO)
        .expect("unowned infantry");
    for object in logic.objects.registered_values_mut() {
        if object.identity.template_name == "ChinaInfantryRedguard" {
            object.owner_player_id = None;
        }
    }

    logic.inject_host_script_query_snapshot();
    let a = gamelogic::scripting::HostScriptQuery::of(&logic.services.world_services).host_query_player_census("PlyrChinaA").expect("census A");
    let b = gamelogic::scripting::HostScriptQuery::of(&logic.services.world_services).host_query_player_census("PlyrChinaB").expect("census B");
    assert!(a.has_any_objects);
    assert!(
        a.has_any_build_facility,
        "prerequisite target is a build facility"
    );
    assert_eq!(a.building_count, 1);
    assert!(
        !b.has_any_objects,
        "B must not see A's or ambiguous objects"
    );
    assert!(!b.has_any_build_facility);
    assert_eq!(b.building_count, 0);
}

#[test]
fn host_player_census_excludes_kindof_inert_from_has_any_objects() {
    use generals_sim::scripting::program::{Condition, ConditionType, Parameter, ParameterType};
    let destroyed = || {
        let mut condition = Condition::new(ConditionType::PlayerAllDestroyed);
        condition
            .add_parameter(Parameter::with_string(
                ParameterType::Side,
                "PlyrAmerica".into(),
            ))
            .unwrap();
        condition
    };
    let mut logic = GameLogic::new();
    logic.add_player(
        Player::new(1, Team::USA, "PlyrAmerica", true).with_script_identity("PlyrAmerica"),
    );

    let mut field = ThingTemplate::new("TestInertRadiationField");
    field.set_health(100.0);
    field.add_kind_of(KindOf::Inert);
    logic
        .definitions.templates
        .insert("TestInertRadiationField".into(), field);

    logic
        .create_object_for_player("TestInertRadiationField", 1, Vec3::new(10.0, 0.0, 20.0))
        .expect("radiation field");
    assert!(
        logic.owned_script_condition_for_test(destroyed()),
        "KINDOF_INERT keepalives must not stall PLAYER_ALL_DESTROYED"
    );

    let mut ranger = ThingTemplate::new("AmericaInfantryRanger");
    ranger.set_health(100.0);
    ranger.add_kind_of(KindOf::Infantry);
    logic
        .definitions.templates
        .insert("AmericaInfantryRanger".into(), ranger);
    let ranger_id = logic
        .create_object_for_player("AmericaInfantryRanger", 1, Vec3::new(12.0, 0.0, 22.0))
        .expect("ranger");

    assert_eq!(
        logic.host_object(ranger_id).unwrap().owner_player_id,
        Some(1)
    );
    let has_any_objects = !logic.owned_script_condition_for_test(destroyed());
    assert!(has_any_objects, "a living non-inert unit still counts");
}

#[test]
fn live_host_script_unmanned_radar_stealth_apply() {
    use gamelogic::object::registry::OBJECT_REGISTRY;

    let status_action = |kind, name: &str, enabled| {
        let mut action = ScriptAction::new(kind);
        if !name.is_empty() {
            action
                .add_parameter(Parameter::with_string(ParameterType::Unit, name.into()))
                .unwrap();
        }
        if let Some(enabled) = enabled {
            action
                .add_parameter(Parameter::with_int(ParameterType::Int, i32::from(enabled)))
                .unwrap();
        }
        action
    };
    OBJECT_REGISTRY.clear();

    let mut logic = GameLogic::new();
    let mut tank = ThingTemplate::new("AmericaTankCrusader");
    tank.set_health(400.0);
    logic.definitions.templates.insert("AmericaTankCrusader".into(), tank);
    let mut burton = ThingTemplate::new("AmericaInfantryColonelBurton");
    burton.set_health(200.0);
    burton.stealth.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        stealth_delay_frames: 0,
        ..Default::default()
    });
    logic
        .definitions.templates
        .insert("AmericaInfantryColonelBurton".into(), burton);

    let tank_id = logic
        .create_object("AmericaTankCrusader", Team::USA, Vec3::new(30.0, 0.0, 40.0))
        .expect("tank");
    if let Some(o) = logic.host_object_mut(tank_id) {
        o.identity.name = "SnipedHumvee".into();
        o.identity.team_instance_name = "teamAmerica".into();
        o.select();
    }
    logic.selection.selected_objects.push(tank_id);

    let hero_id = logic
        .create_object(
            "AmericaInfantryColonelBurton",
            Team::USA,
            Vec3::new(90.0, 0.0, 120.0),
        )
        .expect("burton");
    if let Some(o) = logic.host_object_mut(hero_id) {
        o.identity.name = "ColonelBurton".into();
        o.identity.team_instance_name = "teamAmerica".into();
        o.set_status_stealthed(true);
    }

    logic.initialize_receiving_named_cache_for_fixture();
    logic.execute_owned_script_action_for_test(&status_action(
        ScriptActionType::NamedSetUnmannedStatus,
        "SnipedHumvee",
        None,
    ));
    {
        let tank = logic.host_object(tank_id).expect("unmanned tank");
        assert!(
            tank.status.disabled_unmanned,
            "SET_UNMANNED must stamp DISABLED_UNMANNED"
        );
        assert_eq!(tank.team, Team::Neutral, "unmanned husk moves to Neutral");
        assert!(!tank.status.selected, "deselectObject PLAYERMASK_ALL");
    }
    assert!(!logic.selection.selected_objects.contains(&tank_id));

    let radar = script_radar_event(
        ScriptActionType::ObjectCreateRadarEvent,
        Parameter::with_string(ParameterType::Unit, "ColonelBurton".into()),
        4,
    );
    logic.execute_owned_script_action_for_test(&radar);
    let last = logic
        .last_the_radar_event_host_position()
        .expect("radar ping");
    assert!((last.x - 90.0).abs() < 0.1);
    assert!((last.z - 120.0).abs() < 0.1);

    logic.execute_owned_script_action_for_test(&status_action(
        ScriptActionType::NamedSetStealthEnabled,
        "ColonelBurton",
        Some(false),
    ));
    {
        let hero = logic.host_object(hero_id).expect("hero");
        assert!(
            hero.core.script_unstealthed,
            "SET_STEALTH false stamps SCRIPT_UNSTEALTHED"
        );
    }
    logic.update_stealth_and_detection().unwrap();
    {
        let hero = logic.host_object(hero_id).expect("hero after tick");
        assert!(
            !hero.status.stealthed,
            "SCRIPT_UNSTEALTHED destalths on the next StealthUpdate (allowedToStealth)"
        );
    }

    logic.execute_owned_script_action_for_test(&status_action(
        ScriptActionType::NamedSetStealthEnabled,
        "ColonelBurton",
        Some(true),
    ));
    assert!(
        !logic
            .host_object(hero_id)
            .expect("hero re-enable")
            .core
            .script_unstealthed
    );

    logic.execute_owned_script_action_for_test(&status_action(
        ScriptActionType::DeleteAllUnmanned,
        "",
        None,
    ));
    let tank_gone = logic
        .host_object(tank_id)
        .map(|o| o.status.destroyed || !o.is_alive())
        .unwrap_or(true);
    assert!(tank_gone, "DELETE_ALL_UNMANNED must destroy husks");
    assert!(OBJECT_REGISTRY.is_empty());
}

#[test]
fn team_create_radar_event_uses_first_member_not_centroid() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(1, Team::USA, "Radar Player", true));
    let mut unit = ThingTemplate::new("RadarUnit");
    unit.set_health(100.0).add_kind_of(KindOf::Vehicle);
    let mut structure = ThingTemplate::new("RadarStructure");
    structure.set_health(100.0).add_kind_of(KindOf::Structure);
    logic.definitions.templates.insert("RadarUnit".into(), unit);
    logic.definitions.templates.insert("RadarStructure".into(), structure);

    let unit = logic
        .create_object_for_player("RadarUnit", 1, Vec3::new(10.0, 2.0, 20.0))
        .unwrap();
    let structure_position = Vec3::new(110.0, 3.0, 220.0);
    let structure = logic
        .create_object_for_player("RadarStructure", 1, structure_position)
        .unwrap();
    let team = logic.host_object(structure).unwrap().identity.team_instance_name.clone();
    let radar = script_radar_event(
        ScriptActionType::TeamCreateRadarEvent,
        Parameter::with_string(ParameterType::Team, team),
        4,
    );

    logic.host_object_mut(unit).unwrap().status.effectively_dead = true;
    logic.execute_owned_script_action_for_test(&radar);
    assert!(logic.radar().get_active_events().is_empty());

    logic.host_object_mut(unit).unwrap().status.effectively_dead = false;
    logic.execute_owned_script_action_for_test(&radar);
    let first = logic.host_object(structure).unwrap().get_position();
    assert_eq!(logic.last_the_radar_event_host_position(), Some(first));
    assert_eq!(logic.radar().get_active_events().len(), 1);
}

#[test]
fn live_host_team_hooks_add_member_and_notify_death_once() {
    use game_engine::common::well_known_keys::{
        key_team_name, key_team_on_create_script, key_team_on_unit_destroyed_script, key_team_owner,
    };
    use game_engine::common::dict::Dict;
    use gamelogic::object::registry::OBJECT_REGISTRY;

    OBJECT_REGISTRY.clear();
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("HostHookRanger");
    t.set_health(100.0);
    logic.definitions.templates.insert("HostHookRanger".into(), t);
    let id = logic
        .create_object("HostHookRanger", Team::USA, Vec3::new(4.0, 0.0, 4.0))
        .expect("unit");
    if let Some(o) = logic.host_object_mut(id) {
        o.identity.team_instance_name = "HostHookSquad".into();
    }

    {
        let mut factory = logic.team_factory.lock().expect("world team factory");
        let mut dict = Dict::new();
        dict.set_ascii_string(key_team_name(), "HostHookSquad");
        dict.set_ascii_string(key_team_owner(), "PlyrCivilian");
        dict.set_ascii_string(key_team_on_create_script(), "OnCreateHostHook");
        dict.set_ascii_string(
            key_team_on_unit_destroyed_script(),
            "OnUnitDestroyedHostHook",
        );
        let _ = factory.init_team(
            game_engine::common::ascii_string::AsciiString::from("HostHookSquad"),
            game_engine::common::ascii_string::AsciiString::from("PlyrCivilian"),
            false,
            Some(&dict),
        );
    }

    logic.activate_team_for_host_object(id);
    logic.inject_host_script_query_snapshot();
    {
        let mut factory = logic.team_factory.lock().expect("world team factory");
        let team = factory.find_team("HostHookSquad").expect("leftover team");
        {
            let mut guard = team.write().expect("write");
            guard.update_state(&gamelogic::scripting::HostScriptQuery::from_world(gamelogic::system::engine_stores::try_active_services()));
        }
        let guard = team.read().expect("read");
        assert!(guard.has_member(id.0), "live host must DLINK the member");
        assert!(guard.is_active());
        assert!(
            !guard.is_created(),
            "OnCreate must be consumed once from leftover updateState"
        );
    }

    let team_id = logic.host_object(id).unwrap().identity.team_instance_id;
    let interpreter = gamelogic::scripting::engine::ScriptEngine::new_in_published_world().unwrap();
    logic
        .notify_owned_team_of_object_death_with_effects(
            id,
            Some(logic.script_execution_for(&interpreter)),
            &mut Default::default(),
            None,
        )
        .unwrap();
    {
        let mut factory = logic.team_factory.lock().expect("world team factory");
        let team = factory.find_team("HostHookSquad").expect("leftover team");
        assert!(
            team.read().unwrap().has_member(id.0),
            "onDie retains the resident member"
        );
    }
    logic.unlink_retiring_team_host_member(id, team_id);
    {
        let mut factory = logic.team_factory.lock().expect("world team factory");
        let team = factory.find_team("HostHookSquad").expect("leftover team");
        let guard = team.read().expect("read");
        assert!(
            !guard.has_member(id.0),
            "physical retirement unlinks the member"
        );
    }
}

#[test]
fn host_trigger_snapshot_capture_is_isolated_between_live_worlds() {

    gamelogic::scripting::HostScriptQuery::from_world(gamelogic::system::engine_stores::try_active_services()).clear_host_script_query_snapshot();
    let trigger_a = game_engine::polygon_trigger::PolygonTrigger::new(
        19021,
        game_engine::common::ascii_string::AsciiString::from("OwnerProbeAreaA"),
        vec![
            glam::IVec3::new(100, 100, 0),
            glam::IVec3::new(130, 100, 0),
            glam::IVec3::new(130, 130, 0),
            glam::IVec3::new(100, 130, 0),
        ],
    );
    let trigger_b = game_engine::polygon_trigger::PolygonTrigger::new(
        19022,
        game_engine::common::ascii_string::AsciiString::from("OwnerProbeAreaB"),
        vec![
            glam::IVec3::new(200, 200, 0),
            glam::IVec3::new(230, 200, 0),
            glam::IVec3::new(230, 230, 0),
            glam::IVec3::new(200, 230, 0),
        ],
    );

    // Both actual Main worlds allocate the same local ObjectId. The host
    // census below is the production writer used by script condition queries.
    let mut world_a = GameLogic::new();
    let mut world_b = GameLogic::new();
    world_a
        .host_trigger_world
        .lock()
        .expect("host trigger owner")
        .set_trigger_areas(&[trigger_a.clone()]);
    world_b
        .host_trigger_world
        .lock()
        .expect("host trigger owner")
        .set_trigger_areas(&[trigger_b.clone()]);
    for world in [&mut world_a, &mut world_b] {
        let mut template = ThingTemplate::new("TriggerOwnerProbeUnit");
        template.set_health(100.0);
        world
            .definitions.templates
            .insert("TriggerOwnerProbeUnit".into(), template);
    }
    let id_a = world_a
        .create_object(
            "TriggerOwnerProbeUnit",
            Team::USA,
            Vec3::new(110.0, 0.0, 110.0),
        )
        .expect("world A unit");
    let id_b = world_b
        .create_object(
            "TriggerOwnerProbeUnit",
            Team::USA,
            Vec3::new(210.0, 0.0, 210.0),
        )
        .expect("world B unit");
    assert_eq!(id_a, id_b, "world-local IDs should collide intentionally");

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    world_a.inject_host_script_query_snapshot();
    let snapshot_a = builder
        .create_world_snapshot(&world_a)
        .expect("capture world A");
    let a_before = snapshot_a.objects[&id_a]
        .triggers
        .as_ref()
        .expect("A trigger record");
    assert_eq!((a_before.i_x, a_before.i_y), (110, 110));
    assert_eq!(a_before.slots[0].trigger_id, 19021);
    assert_eq!(a_before.slots[0].trigger_name, "OwnerProbeAreaA");

    world_b.inject_host_script_query_snapshot();
    let snapshot_b = builder
        .create_world_snapshot(&world_b)
        .expect("capture world B");
    let b_record = snapshot_b.objects[&id_b]
        .triggers
        .as_ref()
        .expect("B trigger record");
    assert_eq!((b_record.i_x, b_record.i_y), (210, 210));
    assert_eq!(b_record.slots[0].trigger_id, 19022);
    assert_eq!(b_record.slots[0].trigger_name, "OwnerProbeAreaB");

    let snapshot_a_after_b = builder
        .create_world_snapshot(&world_a)
        .expect("recapture world A after B");
    let a_after = snapshot_a_after_b.objects[&id_a]
        .triggers
        .as_ref()
        .expect("A trigger record after B");
    assert_eq!(
        (a_after.i_x, a_after.i_y),
        (110, 110),
        "world B's same-ID census must not replace world A's trigger pose"
    );

    // Admission must rebind a cloned Object's weak owner without changing its
    // restored trigger pose. A later pose change belongs only to the receiving
    // world even though the clone still carried world A's handle beforehand.
    let mut world_c = GameLogic::new();
    world_c
        .host_trigger_world
        .lock()
        .expect("host trigger owner")
        .set_trigger_areas(&[trigger_b.clone()]);
    let cloned_a = world_a
        .host_object(id_a)
        .expect("world A source object")
        .clone();
    world_c.add_object(cloned_a);
    world_c.set_fixture_object_position(id_a, Vec3::new(210.0, 0.0, 210.0));

    let snapshot_c = builder
        .create_world_snapshot(&world_c)
        .expect("capture receiving world after clone move");
    let c_record = snapshot_c.objects[&id_a]
        .triggers
        .as_ref()
        .expect("receiving-world trigger record");
    assert_eq!((c_record.i_x, c_record.i_y), (210, 210));
    assert_eq!(c_record.slots[0].trigger_id, 19022);
    let snapshot_a_after_clone_move = builder
        .create_world_snapshot(&world_a)
        .expect("world A must remain isolated after clone admission");
    let a_after_clone_move = snapshot_a_after_clone_move.objects[&id_a]
        .triggers
        .as_ref()
        .expect("source-world trigger record after clone move");
    assert_eq!((a_after_clone_move.i_x, a_after_clone_move.i_y), (110, 110));
    assert_eq!(a_after_clone_move.slots[0].trigger_id, 19021);

    let saved_trigger_state = world_a
        .host_trigger_world
        .lock()
        .expect("host trigger owner")
        .capture();
    let mut restored_trigger_world = crate::game_logic::ScriptTriggerWorld::default();
    restored_trigger_world.set_trigger_areas(&[trigger_a.clone()]);
    restored_trigger_world.set_current_frame(world_a.timing.frame);
    restored_trigger_world.restore(&saved_trigger_state);
    restored_trigger_world.update_object_flags(id_a.0, 110.0, 110.0, world_a.timing.frame, false, None);
    assert!(restored_trigger_world.did_enter(id_a.0, &trigger_a, world_a.timing.frame));

    gamelogic::scripting::HostScriptQuery::from_world(gamelogic::system::engine_stores::try_active_services()).clear_host_script_query_snapshot();
}
