//! CaveSystem, bridge lifecycle, and internal scaffold helper tests.

use super::*;
use generals_sim::bridge_behavior::BRIDGE_SCAFFOLD_TEMPLATE;
use crate::game_logic::host_usa_pilot::HostDeathType;
use crate::game_logic::{ContainModuleKind, KindOf, Team, ThingTemplate};

fn ensure_cave_template(logic: &mut GameLogic, name: &str) {
    if logic.definitions.templates.contains_key(name) {
        return;
    }
    let mut t = ThingTemplate::new(name);
    t.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(500.0);
    t.transport.contain_module.kind = ContainModuleKind::Cave;
    logic.definitions.templates.insert(name.to_string(), t);
}

fn create_cave(logic: &mut GameLogic, name: &str, pos: Vec3, index: i32) -> ObjectId {
    ensure_cave_template(logic, name);
    logic.definitions.templates.get_mut(name).unwrap().transport.contain_module.cave_index = index;
    let cave = logic.create_object(name, Team::Neutral, pos).expect("cave");
    if logic.get_player(3).is_some() {
        // The generic production factory rejects neutral players. Map-owned
        // caves nevertheless have the neutral player's actual Team.
        let neutral_team = logic.host_default_team_id(3).expect("neutral team");
        assert!(logic.set_host_object_team(cave, neutral_team).unwrap());
    }
    cave
}

fn ensure_infantry(logic: &mut GameLogic) {
    if logic.definitions.templates.contains_key("AmericaInfantryRanger") {
        return;
    }
    let mut t = ThingTemplate::new("AmericaInfantryRanger");
    t.add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    logic
        .definitions.templates
        .insert("AmericaInfantryRanger".to_string(), t);
}

#[test]
fn cave_index_shares_inventory_and_set_cave_index() {
    // C++ CaveContain.cpp:43-47 + ScriptActions.cpp:5063 SET_CAVE_INDEX.
    let mut logic = GameLogic::new();
    ensure_infantry(&mut logic);
    let a = create_cave(&mut logic, "CaveA", Vec3::new(0.0, 0.0, 0.0), 0);
    let b = create_cave(&mut logic, "CaveB", Vec3::new(80.0, 0.0, 0.0), 0);
    let unit = logic
        .create_object("AmericaInfantryRanger", Team::USA, Vec3::new(5.0, 0.0, 0.0))
        .expect("ranger");
    assert!(logic.economy.infrastructure.cave_system.record_enter(0, unit, a, Team::USA).0);
    assert!(logic.economy.infrastructure.cave_system.is_in_network(0, unit));
    assert!(!logic.try_set_cave_index(b, 2));
    let _ = logic.exit_cave_unit(unit, b);
    assert!(logic.try_set_cave_index(b, 2));
    assert_eq!(logic.host_object(b).unwrap().transit.passengers.cave_index, 2);
}

#[test]
fn first_occupant_captures_network_ranger_capture_does_not_kick() {
    // C++ CaveContain.cpp:254-336 / CaveContain.h:83 isKickOutOnCapture=false.
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::Neutral);
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_infantry(&mut logic);
    let a = create_cave(&mut logic, "CaveCapA", Vec3::ZERO, 4);
    let b = create_cave(&mut logic, "CaveCapB", Vec3::new(40.0, 0.0, 0.0), 4);
    let unit = logic
        .create_object("AmericaInfantryRanger", Team::USA, Vec3::new(1.0, 0.0, 0.0))
        .expect("ranger");
    let (ok, ev) = logic.economy.infrastructure.cave_system.record_enter(4, unit, a, Team::USA);
    assert!(ok);
    logic
        .apply_cave_capture_event_with_effects(4, ev, a, &mut Default::default())
        .unwrap();
    assert_eq!(logic.host_object(a).unwrap().team, Team::USA);
    assert_eq!(logic.host_object(b).unwrap().team, Team::USA);
    logic.on_capture_kick_passengers(a, Team::USA, Team::China);
    assert!(logic.economy.infrastructure.cave_system.is_in_network(4, unit));
}

#[test]
fn controllerless_collision_entry_remembers_original_team_in_receiving_world() {
    fn setup() -> (GameLogic, ObjectId, ObjectId) {
        let mut logic = GameLogic::new();
        ensure_test_player_for_team(&mut logic, Team::Neutral);
        ensure_test_player_for_team(&mut logic, Team::China);
        ensure_infantry(&mut logic);
        let cave = create_cave(&mut logic, "ControllerlessCave", Vec3::ZERO, 4);
        let rider = logic
            .create_object("AmericaInfantryRanger", Team::USA, Vec3::ZERO)
            .unwrap();
        let unit = logic.host_object_mut(rider).unwrap();
        unit.owner_player_id = None;
        unit.targeting.target = Some(cave);
        unit.set_ai_state(
            crate::game_logic::AIState::Entering,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        (logic, cave, rider)
    }

    let (mut owner, cave, rider) = setup();
    let (peer, peer_cave, peer_rider) = setup();
    assert_eq!((cave, rider), (peer_cave, peer_rider));
    owner.dispatch_host_collide_modules(rider, cave).unwrap();
    assert_eq!(owner.host_object(rider).unwrap().transit.contained_by, Some(cave));
    assert_eq!(peer.host_object(rider).unwrap().transit.contained_by, None);

    let china = owner.host_default_team_id(1).unwrap();
    assert!(owner.defect_host_object(cave, china, 0));
    assert_eq!(owner.host_object(cave).unwrap().team, Team::China);
    assert!(owner.exit_cave_unit(rider, cave));
    assert_eq!(owner.host_object(cave).unwrap().team, Team::Neutral);
    assert_eq!(peer.host_object(cave).unwrap().team, Team::Neutral);
    assert_eq!(peer.cave_networks().contain_count(4), 0);
}

#[test]
fn collision_capture_and_cross_exit_are_isolated_between_worlds() {
    fn setup() -> (GameLogic, ObjectId, ObjectId, ObjectId) {
        let mut logic = GameLogic::new();
        ensure_test_player_for_team(&mut logic, Team::Neutral);
        ensure_test_player_for_team(&mut logic, Team::USA);
        ensure_infantry(&mut logic);
        let first = create_cave(&mut logic, "WorldCaveA", Vec3::ZERO, 5);
        let second = create_cave(&mut logic, "WorldCaveB", Vec3::new(40.0, 0.0, 0.0), 5);
        let rider = logic
            .create_object("AmericaInfantryRanger", Team::USA, Vec3::ZERO)
            .unwrap();
        let unit = logic.host_object_mut(rider).unwrap();
        unit.targeting.target = Some(first);
        unit.set_ai_state(
            crate::game_logic::AIState::Entering,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        (logic, first, second, rider)
    }

    let (mut owner, first, second, rider) = setup();
    let (peer, peer_first, peer_second, peer_rider) = setup();
    assert_eq!((first, second, rider), (peer_first, peer_second, peer_rider));
    owner.dispatch_host_collide_modules(rider, first).unwrap();
    assert_eq!(owner.host_object(first).unwrap().team, Team::USA);
    assert_eq!(owner.host_object(second).unwrap().team, Team::USA);
    assert_eq!(owner.cave_networks().contained_for_index(5), vec![rider]);
    assert_eq!(peer.host_object(first).unwrap().team, Team::Neutral);
    assert_eq!(peer.cave_networks().contain_count(5), 0);
    assert!(owner.exit_cave_unit(rider, second));
    assert_eq!(owner.host_object(rider).unwrap().get_position(), Vec3::new(40.0, 0.0, 0.0));
    assert_eq!(owner.host_object(rider).unwrap().transit.contained_by, None);
    assert_eq!(owner.host_object(first).unwrap().team, Team::Neutral);
    assert_eq!(owner.host_object(second).unwrap().team, Team::Neutral);
    assert_eq!(peer.host_object(rider).unwrap().transit.contained_by, None);
}

#[test]
fn collision_into_new_entrance_of_occupied_network_restores_its_team() {
    fn enter(logic: &mut GameLogic, rider: ObjectId, cave: ObjectId) {
        let unit = logic.host_object_mut(rider).unwrap();
        unit.targeting.target = Some(cave);
        unit.set_ai_state(
            crate::game_logic::AIState::Entering,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        logic.dispatch_host_collide_modules(rider, cave).unwrap();
        assert_eq!(logic.host_object(rider).unwrap().transit.contained_by, Some(cave));
    }

    fn setup() -> (GameLogic, ObjectId, ObjectId, ObjectId, ObjectId) {
        let mut logic = GameLogic::new();
        ensure_test_player_for_team(&mut logic, Team::Neutral);
        ensure_test_player_for_team(&mut logic, Team::USA);
        ensure_infantry(&mut logic);
        let first = create_cave(&mut logic, "OccupiedCaveA", Vec3::ZERO, 6);
        let first_rider = logic
            .create_object("AmericaInfantryRanger", Team::USA, Vec3::ZERO)
            .unwrap();
        enter(&mut logic, first_rider, first);
        let second = create_cave(&mut logic, "OccupiedCaveB", Vec3::new(40.0, 0.0, 0.0), 6);
        let second_rider = logic
            .create_object("AmericaInfantryRanger", Team::USA, Vec3::new(40.0, 0.0, 0.0))
            .unwrap();
        (logic, first, second, first_rider, second_rider)
    }

    let (mut owner, first, second, first_rider, second_rider) = setup();
    let (peer, peer_first, peer_second, peer_first_rider, peer_second_rider) = setup();
    assert_eq!(
        (first, second, first_rider, second_rider),
        (peer_first, peer_second, peer_first_rider, peer_second_rider),
    );
    enter(&mut owner, second_rider, second);
    assert!(owner.exit_cave_unit(first_rider, first));
    assert!(owner.exit_cave_unit(second_rider, second));
    assert_eq!(owner.host_object(first).unwrap().team, Team::Neutral);
    assert_eq!(owner.host_object(second).unwrap().team, Team::Neutral);
    assert_eq!(peer.host_object(first).unwrap().team, Team::USA);
    assert_eq!(peer.host_object(second).unwrap().team, Team::Neutral);
    assert_eq!(peer.cave_networks().contained_for_index(6), vec![first_rider]);
    assert_eq!(peer.host_object(second_rider).unwrap().transit.contained_by, None);
}

#[test]
fn last_cave_destroy_caves_in_instead_of_eject() {
    // C++ CaveContain.cpp:197-211 + TunnelTracker.cpp:187-220.
    let mut logic = GameLogic::new();
    ensure_infantry(&mut logic);
    let a = create_cave(&mut logic, "CaveDieA", Vec3::ZERO, 1);
    let unit = logic
        .create_object("AmericaInfantryRanger", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .expect("ranger");
    assert!(logic.economy.infrastructure.cave_system.record_enter(1, unit, a, Team::USA).0);
    if let Some((u, fixture_partition_u)) = logic.host_object_and_partition_mut(unit) {
        u.set_contained_by_with_partition_owner(Some(a), true, fixture_partition_u);
    }
    if let Some(c) = logic.host_object_mut(a) {
        let _ = c.add_occupant(unit);
        c.active_body_ledger.health.current = 0.0;
        c.status.destroyed = true;
    }
    let _ = logic.mark_object_for_destruction(a, None);
    logic.process_destroy_list();
    assert_eq!(logic.economy.infrastructure.cave_system.cave_ins, 1);
    assert_eq!(logic.economy.infrastructure.cave_system.cave_in_kills, 1);
    let u = logic.host_object(unit);
    assert!(u.is_none() || u.is_some_and(|o| o.status.destroyed || o.active_body_ledger.health.current <= 0.0));
}

#[test]
fn occupant_death_leaves_cave_system_pool_and_reverts_team() {
    // C++ Object.cpp:720-728 onDestroy → CaveContain::removeFromContain
    // tracker remove then onRemoving LastEmpty.
    let mut logic = GameLogic::new();
    ensure_test_player_for_team(&mut logic, Team::Neutral);
    ensure_test_player_for_team(&mut logic, Team::USA);
    ensure_infantry(&mut logic);
    let a = create_cave(&mut logic, "CaveOccDieA", Vec3::ZERO, 7);
    let b = create_cave(&mut logic, "CaveOccDieB", Vec3::new(40.0, 0.0, 0.0), 7);
    let unit = logic
        .create_object("AmericaInfantryRanger", Team::USA, Vec3::new(2.0, 0.0, 0.0))
        .expect("ranger");
    let (ok, ev) = logic.economy.infrastructure.cave_system.record_enter(7, unit, a, Team::USA);
    assert!(ok);
    logic
        .apply_cave_capture_event_with_effects(7, ev, a, &mut Default::default())
        .unwrap();
    assert_eq!(logic.host_object(a).unwrap().team, Team::USA);
    assert_eq!(logic.host_object(b).unwrap().team, Team::USA);
    if let Some((u, fixture_partition_u)) = logic.host_object_and_partition_mut(unit) {
        u.set_contained_by_with_partition_owner(Some(a), true, fixture_partition_u);
        u.active_body_ledger.health.current = 0.0;
        u.status.destroyed = true;
    }
    if let Some(c) = logic.host_object_mut(a) {
        let _ = c.add_occupant(unit);
    }
    let _ = logic.mark_object_for_destruction(unit, None);
    logic.process_destroy_list();
    assert!(
        !logic.economy.infrastructure.cave_system.is_in_network(7, unit),
        "dying occupant must leave CaveSystem pool"
    );
    assert_eq!(logic.economy.infrastructure.cave_system.contain_count(7), 0);
    assert_eq!(logic.host_object(a).unwrap().team, Team::Neutral);
    assert_eq!(logic.host_object(b).unwrap().team, Team::Neutral);
}

#[test]
fn collision_entered_rider_death_restores_only_receiving_world_caves() {
    fn setup() -> (GameLogic, ObjectId, ObjectId, ObjectId) {
        let mut logic = GameLogic::new();
        ensure_test_player_for_team(&mut logic, Team::Neutral);
        ensure_test_player_for_team(&mut logic, Team::USA);
        ensure_infantry(&mut logic);
        let first = create_cave(&mut logic, "DeathWorldCaveA", Vec3::ZERO, 8);
        let second = create_cave(&mut logic, "DeathWorldCaveB", Vec3::new(40.0, 0.0, 0.0), 8);
        let rider = logic
            .create_object("AmericaInfantryRanger", Team::USA, Vec3::ZERO)
            .unwrap();
        let unit = logic.host_object_mut(rider).unwrap();
        unit.targeting.target = Some(first);
        unit.set_ai_state(
            crate::game_logic::AIState::Entering,
            0,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
        logic.dispatch_host_collide_modules(rider, first).unwrap();
        assert_eq!(logic.host_object(rider).unwrap().transit.contained_by, Some(first));
        assert_eq!(logic.host_object(first).unwrap().team, Team::USA);
        (logic, first, second, rider)
    }

    let (mut owner, first, second, rider) = setup();
    let (peer, peer_first, peer_second, peer_rider) = setup();
    assert_eq!((first, second, rider), (peer_first, peer_second, peer_rider));
    owner.host_object_mut(rider).unwrap().active_body_ledger.health.current = 0.0;
    owner.mark_object_for_destruction(rider, None).unwrap();
    owner.process_destroy_list();
    assert!(!owner.cave_networks().is_in_network(8, rider));
    assert_eq!(owner.host_object(first).unwrap().team, Team::Neutral);
    assert_eq!(owner.host_object(second).unwrap().team, Team::Neutral);
    assert!(peer.cave_networks().is_in_network(8, rider));
    assert_eq!(peer.host_object(rider).unwrap().transit.contained_by, Some(first));
    assert_eq!(peer.host_object(first).unwrap().team, Team::USA);
    assert_eq!(peer.host_object(second).unwrap().team, Team::USA);
}

#[test]
fn ini_cave_index_registers_on_create() {
    // C++ CaveContain::onCreate copies CaveIndex; onBuildComplete registers.
    let mut logic = GameLogic::new();
    let mut t = ThingTemplate::new("IniCave");
    t.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .set_health(500.0);
    t.transport.contain_module.kind = ContainModuleKind::Cave;
    t.transport.contain_module.cave_index = 5;
    logic.definitions.templates.insert("IniCave".to_string(), t);
    let id = logic
        .create_object("IniCave", Team::Neutral, Vec3::ZERO)
        .expect("ini cave");
    assert_eq!(logic.host_object(id).unwrap().transit.passengers.cave_index, 5);
    assert_eq!(logic.economy.infrastructure.cave_system.index_of(id), Some(5));
}

#[test]
fn set_cave_index_runs_on_the_receiving_host() {
    let dispatch_engine = gamelogic::scripting::engine::ScriptEngine::new_in_published_world().expect("script engine");

    // C++ ScriptActions.cpp:5063 SET_CAVE_INDEX targets the named cave immediately.
    let mut logic = GameLogic::new();
    let a = create_cave(&mut logic, "CaveScriptA", Vec3::ZERO, 0);
    let b = create_cave(&mut logic, "CaveScriptB", Vec3::new(40.0, 0.0, 0.0), 0);
    assert!(logic.set_host_object_name(b, "NamedCave"));
    assert_eq!(logic.economy.infrastructure.cave_system.index_of(a), Some(0));
    assert_eq!(logic.economy.infrastructure.cave_system.index_of(b), Some(0));

    use generals_sim::scripting::program::{
        Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
        ScriptActionType, ScriptList,
    };
    let mut action = ScriptAction::new(ScriptActionType::SetCaveIndex);
    action
        .add_parameter(Parameter::with_string(
            ParameterType::Unit,
            "NamedCave".into(),
        ))
        .expect("cave name");
    action
        .add_parameter(Parameter::with_int(ParameterType::Int, 2))
        .expect("cave index");
    let mut condition = OrCondition::new();
    condition.set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
    let mut script = Script::new();
    script.condition = Some(Box::new(condition));
    script.is_one_shot = true;
    script.action = Some(Box::new(action));
    let mut list = ScriptList::new();
    list.append_script(Box::new(script));
    dispatch_engine.set_script_list_for_player(0, Some(Box::new(list))).unwrap();
    logic.update_local_script_engine_with_owner(&dispatch_engine).unwrap();
    assert_eq!(logic.host_object(b).unwrap().transit.passengers.cave_index, 2);
    assert_eq!(logic.economy.infrastructure.cave_system.index_of(b), Some(2));
    assert_eq!(logic.economy.infrastructure.cave_system.index_of(a), Some(0));
}

#[test]
fn dozer_bridge_repair_spawns_scaffold() {
    // C++ DozerAIUpdate.cpp:665-688 createBridgeScaffolding.
    // Exercise the internal helper; ActionManager rejects ordinary bridge repair.
    let mut logic = GameLogic::new();
    let mut bridge = ThingTemplate::new("TestBridgeSpan");
    bridge.add_kind_of(KindOf::Structure).set_health(200.0);
    logic.definitions.templates.insert("TestBridgeSpan".into(), bridge);
    let mut scaf = ThingTemplate::new(BRIDGE_SCAFFOLD_TEMPLATE);
    scaf.add_kind_of(KindOf::Structure).set_health(1.0);
    logic
        .definitions.templates
        .insert(BRIDGE_SCAFFOLD_TEMPLATE.to_string(), scaf);
    let id = logic
        .create_object("TestBridgeSpan", Team::USA, Vec3::ZERO)
        .expect("bridge");
    if let Some(o) = logic.host_object_mut(id) {
        o.active_body_ledger.health.current = 1.0;
    }
    logic.economy.infrastructure.bridge_behavior.register_span(
        id,
        Vec3::new(-20.0, 0.0, -20.0),
        Vec3::new(20.0, 0.0, -20.0),
        Vec3::new(-20.0, 0.0, 20.0),
        Vec3::new(20.0, 0.0, 20.0),
    );
    assert!(logic.economy.infrastructure.bridge_behavior.create_scaffolding(id));
    assert!(logic.economy.infrastructure.bridge_behavior.is_scaffold_in_motion(id));
}

#[test]
fn bridge_rubble_restamps_and_splat_kills() {
    // C++ TerrainLogic.cpp Bridge::updateDamageState :852-909.
    let mut logic = GameLogic::new();
    ensure_infantry(&mut logic);
    let mut bridge = ThingTemplate::new("RubbleBridge");
    bridge.add_kind_of(KindOf::Structure).set_health(100.0);
    logic.definitions.templates.insert("RubbleBridge".into(), bridge);
    let bid = logic
        .create_object("RubbleBridge", Team::USA, Vec3::new(50.0, 0.0, 50.0))
        .expect("bridge");
    let uid = logic
        .create_object(
            "AmericaInfantryRanger",
            Team::USA,
            Vec3::new(50.0, 0.0, 50.0),
        )
        .expect("deck unit");
    if let Some(b) = logic.host_object_mut(bid) {
        b.active_body_ledger.health.current = 0.0;
    }
    let _ = logic.sync_host_bridge_rubble_and_scaffolds();
    let unit = logic.host_object(uid).expect("unit");
    assert!(unit.active_body_ledger.health.current <= 0.0 || unit.status.destroyed);
    assert_eq!(unit.status.death.kind, HostDeathType::Splatted);
    assert!(logic.economy.infrastructure.bridge_behavior.rubble_restamps > 0 && logic.economy.infrastructure.bridge_behavior.splat_kills > 0);
}

#[test]
fn bridge_scaffold_pose_uses_receiving_world_after_same_id_attachment_mismatch() {
    use game_engine::common::ascii_string::AsciiString;
    use glam::IVec3 as ICoord3D;
    use game_engine::polygon_trigger::PolygonTrigger;

    fn area(id: i32, name: &str, min_x: i32, max_x: i32) -> PolygonTrigger {
        PolygonTrigger::new(
            id,
            AsciiString::from(name),
            vec![
                ICoord3D::new(min_x, -10, 0),
                ICoord3D::new(max_x, -10, 0),
                ICoord3D::new(max_x, 10, 0),
                ICoord3D::new(min_x, 10, 0),
            ],
        )
    }

    let receiving_area = area(27131, "ReceivingScaffoldPath", -19, -18);
    let foreign_area = area(27132, "ForeignScaffoldPath", 100, 102);
    let mut receiving = GameLogic::new();
    let mut foreign = GameLogic::new();
    let (receiving_span, _, _) = spawn_linked_bridge(&mut receiving);
    let (foreign_span, _, _) = spawn_linked_bridge(&mut foreign);
    assert_eq!(
        receiving_span, foreign_span,
        "world-local bridge IDs collide"
    );
    for (world, trigger) in [(&receiving, &receiving_area), (&foreign, &foreign_area)] {
        let mut trigger_world = world.host_trigger_world.lock().unwrap();
        trigger_world.set_trigger_areas(&[trigger.clone()]);
        trigger_world.set_current_frame(41);
    }
    receiving.spawn_bridge_scaffolding(receiving_span);
    foreign.spawn_bridge_scaffolding(foreign_span);
    let scaffold_id = receiving
        .economy.infrastructure.bridge_behavior
        .span(receiving_span)
        .and_then(|span| {
            span.scaffold_anims
                .iter()
                .find(|anim| {
                    anim.create_pos.x == -20.0 && (-5.0..-3.0).contains(&anim.build_pos.x)
                })
                .map(|anim| anim.id)
        })
        .expect("left-end bridge scaffold");
    assert_eq!(
        receiving.host_object(scaffold_id).unwrap().get_position(),
        foreign.host_object(scaffold_id).unwrap().get_position(),
        "same-ID bridge scaffolds start at matching poses"
    );

    for _ in 0..300 {
        let _ = receiving.sync_host_bridge_rubble_and_scaffolds();
        if receiving.host_object(scaffold_id).unwrap().get_position().x > -19.0 {
            break;
        }
    }
    let moved = receiving.host_object(scaffold_id).unwrap().get_position();
    assert!(
        moved.x > -19.0 && moved.x < -18.0,
        "actual scaffold crossed test region: {moved:?}"
    );
    assert!(receiving.host_trigger_world.lock().unwrap().did_enter(
        scaffold_id.0,
        &receiving_area,
        41
    ));
    assert!(
        !foreign
            .host_trigger_world
            .lock()
            .unwrap()
            .did_enter(scaffold_id.0, &foreign_area, 41),
        "stale same-ID attachment must not redirect the bridge pose callback"
    );
}

fn ensure_bridge_span_and_tower(logic: &mut GameLogic) {
    if !logic.definitions.templates.contains_key("TestBridgeSpan") {
        let mut span = ThingTemplate::new("TestBridgeSpan");
        span.add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::Bridge)
            .set_health(200.0);
        logic.definitions.templates.insert("TestBridgeSpan".into(), span);
    }
    if !logic.definitions.templates.contains_key("TestBridgeTower") {
        let mut tower = ThingTemplate::new("TestBridgeTower");
        tower
            .add_kind_of(KindOf::Structure)
            .add_kind_of(KindOf::BridgeTower)
            .set_health(100.0);
        logic.definitions.templates.insert("TestBridgeTower".into(), tower);
    }
    if !logic.definitions.templates.contains_key(BRIDGE_SCAFFOLD_TEMPLATE) {
        let mut scaf = ThingTemplate::new(BRIDGE_SCAFFOLD_TEMPLATE);
        scaf.add_kind_of(KindOf::Structure).set_health(1.0);
        logic
            .definitions.templates
            .insert(BRIDGE_SCAFFOLD_TEMPLATE.to_string(), scaf);
    }
    if !logic.definitions.templates.contains_key("TestDozer") {
        let mut dozer = ThingTemplate::new("TestDozer");
        dozer
            .add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Selectable)
            .add_kind_of(KindOf::Dozer)
            .add_kind_of(KindOf::Worker)
            .set_health(300.0);
        logic.definitions.templates.insert("TestDozer".into(), dozer);
    }
}

fn spawn_linked_bridge(logic: &mut GameLogic) -> (ObjectId, ObjectId, ObjectId) {
    ensure_bridge_span_and_tower(logic);
    let span = logic
        .create_object("TestBridgeSpan", Team::USA, Vec3::ZERO)
        .expect("span");
    let t0 = logic
        .create_object("TestBridgeTower", Team::USA, Vec3::new(-20.0, 0.0, 0.0))
        .expect("t0");
    let t1 = logic
        .create_object("TestBridgeTower", Team::USA, Vec3::new(20.0, 0.0, 0.0))
        .expect("t1");
    logic.economy.infrastructure.bridge_behavior.register_span(
        span,
        Vec3::new(-20.0, 0.0, -8.0),
        Vec3::new(-20.0, 0.0, 8.0),
        Vec3::new(20.0, 0.0, -8.0),
        Vec3::new(20.0, 0.0, 8.0),
    );
    logic
        .economy.infrastructure.bridge_behavior
        .bind_towers(span, [t0, t1, ObjectId(0), ObjectId(0)]);
    (span, t0, t1)
}

#[test]
fn repair_complete_removes_scaffolding() {
    // C++ WorkerAIUpdate.cpp:830 removeBridgeScaffolding on a bridge tower.
    // This task is supplied explicitly; ordinary repair cannot create it.
    let mut logic = GameLogic::new();
    let (span, tower, _) = spawn_linked_bridge(&mut logic);
    logic.spawn_bridge_scaffolding(span);
    assert!(logic.economy.infrastructure.bridge_behavior.is_scaffold_present(span));
    let scaffold_ids = logic
        .economy.infrastructure.bridge_behavior
        .span(span)
        .map(|s| s.scaffold_ids.clone())
        .unwrap_or_default();
    assert!(!scaffold_ids.is_empty());

    let dozer = logic
        .create_object("TestDozer", Team::USA, Vec3::new(0.0, 0.0, 12.0))
        .expect("dozer");
    if let Some((d, attack_events)) = logic.host_object_and_attack_events_mut(dozer) {
        d.orders.worker_ai_update = false;
        d.set_dozer_task_repair_target(Some(tower));
        d.set_target(
            Some(tower),
            0,
            attack_events,
            &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
        );
    }
    logic.dozer_internal_task_complete(dozer, true);
    assert!(
        logic.economy.infrastructure.bridge_behavior.is_scaffold_present(span),
        "DozerAIUpdate's scaffold cleanup is commented out in C++"
    );
    if let Some(d) = logic.host_object_mut(dozer) {
        d.orders.worker_ai_update = true;
        d.set_dozer_task_repair_target(Some(tower));
    }
    logic.dozer_internal_task_complete(dozer, true);
    assert!(
        !logic.economy.infrastructure.bridge_behavior.is_scaffold_present(span),
        "repair-complete must clear scaffold_present"
    );
    // CPP BridgeBehavior1262 reverses each scaffold's motion. Removal is
    // requested only when BridgeScaffoldBehavior215 finishes sinking.
    for &sid in &scaffold_ids {
        let object = logic
            .host_object(sid)
            .expect("teardown keeps its live object");
        assert!(!object.status.destroyed && !object.status.death.started);
        assert!(object.active_body_ledger.health.current > 0.0);
    }
    for _ in 0..2048 {
        let _ = logic.sync_host_bridge_rubble_and_scaffolds();
        logic.process_destroy_list();
        if scaffold_ids
            .iter()
            .all(|sid| logic.host_object(*sid).is_none())
        {
            break;
        }
    }
    for sid in scaffold_ids {
        assert!(
            logic.host_object(sid).is_none(),
            "completed sink must remove {sid:?}"
        );
    }
}

#[test]
fn rubble_span_is_repairable() {
    // C++ DozerAIUpdate.cpp:649-703 heals rubble bridge/tower.
    // Exercise body revival directly, not the rejected ordinary repair command.
    let mut logic = GameLogic::new();
    let (span, _, _) = spawn_linked_bridge(&mut logic);
    let body_frame = logic.timing.frame;
    if let Some(s) = logic.host_object_mut(span) {
        s.convert_bridge_to_rubble_husk(body_frame);
    }
    assert!(!logic.host_object(span).expect("span").is_alive());

    let dozer = logic
        .create_object("TestDozer", Team::USA, Vec3::new(0.0, 0.0, 10.0))
        .expect("dozer");
    if let Some((s, health_events)) = logic.host_object_and_health_events_mut(span) {
        s.revive_from_bridge_rubble();
        assert!(
            s.attempt_healing_from_sole_benefactor(25.0, dozer, 2, 1, health_events),
            "rubble husk must accept sole-benefactor heal"
        );
    }
    let after = logic.host_object(span).expect("span after heal");
    assert!(after.active_body_ledger.health.current > 0.0);
    assert!(!after.status.death.keep_as_rubble);
    assert!(after.is_alive());

    // Heal on the clicked tower mirrors percent onto the rubble span.
    let mut logic = GameLogic::new();
    let (span, t0, _) = spawn_linked_bridge(&mut logic);
    let body_frame = logic.timing.frame;
    if let Some(s) = logic.host_object_mut(span) {
        s.convert_bridge_to_rubble_husk(body_frame);
    }
    let t0_max = logic.host_object(t0).expect("t0").active_body_ledger.health.maximum;
    // A real healing operation must change the clicked tower's health before
    // its receiving owner's synchronous bridge callbacks mirror the fraction.
    logic.host_object_mut(t0).expect("t0").active_body_ledger.health.current = t0_max * 0.75;
    logic
        .apply_owned_healing(t0, t0_max * 0.25, None)
        .expect("receiving tower heal");
    let _ = logic.sync_host_bridge_rubble_and_scaffolds();
    let span_obj = logic.host_object(span).expect("mirrored span");
    assert!(
        span_obj.active_body_ledger.health.current > 0.0,
        "clicked-tower heal must revive rubble span, hp={}",
        span_obj.active_body_ledger.health.current
    );
    assert!(span_obj.is_alive());
}

#[test]
fn tower_damage_and_heal_mirror_to_span_and_siblings() {
    // C++ BridgeTowerBehavior.cpp:68-215 percent mirror.
    let mut logic = GameLogic::new();
    let (span, t0, t1) = spawn_linked_bridge(&mut logic);
    let before_span = logic.host_object(span).expect("span").active_body_ledger.health.current;
    let before_t1 = logic.host_object(t1).expect("t1").active_body_ledger.health.current;
    let t0_max = logic.host_object(t0).expect("t0").active_body_ledger.health.maximum;
    logic
        .apply_owned_damage(
            t0,
            t0_max * 0.25,
            None,
            crate::game_logic::combat::DamageType::Unresistable,
            HostDeathType::Normal,
            None,
            &crate::game_logic::object::DamageHitContext::default(),
        )
        .expect("receiving tower damage");
    let _ = logic.sync_host_bridge_rubble_and_scaffolds();
    let span_hp = logic.host_object(span).expect("span").active_body_ledger.health.current;
    let t1_hp = logic.host_object(t1).expect("t1").active_body_ledger.health.current;
    assert!(
        span_hp < before_span - 1.0,
        "span must take mirrored % damage {before_span} -> {span_hp}"
    );
    assert!(
        t1_hp < before_t1 - 1.0,
        "sibling tower must take mirrored % damage {before_t1} -> {t1_hp}"
    );

    logic
        .apply_owned_healing(t0, t0_max * 0.25, None)
        .expect("receiving tower healing");
    let _ = logic.sync_host_bridge_rubble_and_scaffolds();
    let span_healed = logic.host_object(span).expect("span").active_body_ledger.health.current;
    let t1_healed = logic.host_object(t1).expect("t1").active_body_ledger.health.current;
    assert!(
        span_healed > span_hp + 1.0,
        "span must take mirrored % heal {span_hp} -> {span_healed}"
    );
    assert!(
        t1_healed > t1_hp + 1.0,
        "sibling tower must take mirrored % heal {t1_hp} -> {t1_healed}"
    );
}

#[test]
fn killing_tower_collapses_span_and_span_death_kills_towers() {
    // C++ tower onDie kills bridge; bridge onDie kills towers.
    let mut logic = GameLogic::new();
    let (span, t0, t1) = spawn_linked_bridge(&mut logic);
    let max = logic.host_object(t0).expect("tower").active_body_ledger.health.maximum;
    logic
        .apply_owned_damage(
            t0,
            max * 2.0,
            None,
            crate::game_logic::combat::DamageType::Unresistable,
            HostDeathType::Normal,
            None,
            &crate::game_logic::object::DamageHitContext::default(),
        )
        .expect("receiving tower lethal damage");
    let _ = logic.sync_host_bridge_rubble_and_scaffolds();
    let span_obj = logic.host_object(span).expect("span");
    let t1_obj = logic.host_object(t1).expect("t1");
    assert!(
        span_obj.status.death.keep_as_rubble || span_obj.active_body_ledger.health.current <= 0.0,
        "killing a tower must collapse the span"
    );
    assert!(
        t1_obj.status.death.keep_as_rubble || t1_obj.active_body_ledger.health.current <= 0.0,
        "span death must kill sibling towers"
    );

    let mut logic = GameLogic::new();
    let (span, t0, t1) = spawn_linked_bridge(&mut logic);
    // CPP BridgeBehavior::onDie kills the towers; direct deletion does not.
    let _ = logic.apply_owned_kill(
        span,
        crate::game_logic::combat::DamageType::Unresistable,
        crate::game_logic::host_usa_pilot::HostDeathType::Normal,
    );
    let _ = logic.sync_host_bridge_rubble_and_scaffolds();
    let t0_obj = logic.host_object(t0).expect("t0");
    let t1_obj = logic.host_object(t1).expect("t1");
    assert!(
        t0_obj.status.death.keep_as_rubble || t0_obj.active_body_ledger.health.current <= 0.0,
        "span body death must kill towers"
    );
    assert!(
        t1_obj.status.death.keep_as_rubble || t1_obj.active_body_ledger.health.current <= 0.0,
        "span body death must kill both towers"
    );
}

#[test]
fn ordinary_repair_command_rejects_bridge_and_tower() {
    use crate::command_executor::CommandExecutor;
    use crate::command_system::{CommandResult, CommandType, GameCommand, ModifierKeys};

    // ActionManager.cpp:384-386 rejects both before creating a repair task.
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    let (span, tower, _) = spawn_linked_bridge(&mut logic);
    let dozer = logic
        .create_object("TestDozer", Team::USA, Vec3::ZERO)
        .expect("dozer");
    for target in [span, tower] {
        logic.host_object_mut(target).unwrap().active_body_ledger.health.current = 1.0;
        let command = GameCommand {
            command_type: CommandType::Repair { target_id: target },
            player_id: 0,
            command_id: 0,
            timestamp: std::time::SystemTime::UNIX_EPOCH,
            selected_units: vec![dozer],
            modifier_keys: ModifierKeys::default(),
        };
        let result = CommandExecutor::new(&mut logic, 0)
            .execute_command(command)
            .expect("repair dispatch");
        assert_eq!(result, CommandResult::InvalidTarget);
        assert!(
            logic
                .host_object(dozer)
                .unwrap()
                .dozer_task_repair_target()
                .is_none()
        );
        assert!(!logic.economy.infrastructure.bridge_behavior.is_scaffold_present(span));
    }
}

#[test]
fn bridge_scaffold_sink_matches_full_and_preselected_span_updates() {
    let mut full = GameLogic::new();
    let mut selected = GameLogic::new();
    let (span, _, _) = spawn_linked_bridge(&mut full);
    let (other, _, _) = spawn_linked_bridge(&mut selected);
    assert_eq!(span, other);
    for world in [&mut full, &mut selected] {
        world.spawn_bridge_scaffolding(span);
    }
    let ids = full
        .economy
        .infrastructure
        .bridge_behavior
        .span(span)
        .unwrap()
        .scaffold_ids
        .clone();
    assert!(!ids.is_empty());
    for frame in 0..128 {
        if frame == 8 {
            full.remove_bridge_scaffolding(span);
            selected.remove_bridge_scaffolding(span);
        }
        full.sync_host_bridge_rubble_and_scaffolds().unwrap();
        selected
            .sync_host_bridge_rubble_and_scaffolds_for_spans_with_effects(
                &[other],
                &mut Default::default(),
            )
            .unwrap();
        for &id in &ids {
            let state = |world: &GameLogic| {
                world
                    .host_object(id)
                    .map(|o| (o.get_position(), o.status.destroyed))
            };
            assert_eq!(
                state(&full),
                state(&selected),
                "frame {frame}, scaffold {id:?}"
            );
        }
        full.process_destroy_list();
        selected.process_destroy_list();
        if ids
            .iter()
            .all(|&id| full.host_object(id).is_none() && selected.host_object(id).is_none())
        {
            assert!(frame >= 8);
            return;
        }
    }
    panic!("both bridge updates must finish the reversed sink");
}
