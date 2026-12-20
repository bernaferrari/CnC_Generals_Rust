//! Actual authored containment/InstantDeath visitation and ordered cleanup.
use super::*;
use crate::damage::{DamageInfo, DamageType, DeathType};
use crate::modules::ai_world::AiWorld;
use crate::object::behavior::instant_death_behavior::InstantDeathBehaviorModuleData;
use crate::object::body::active_body::{ActiveBodyModuleData, BodyDefinitionCatalog};
use std::collections::HashMap;

pub(super) fn lifecycle_world(percent: f32, instant_before_contain: bool) -> NativeMatch {
    lifecycle_world_with_tunnel(percent, instant_before_contain, false)
}
fn lifecycle_world_with_tunnel(
    percent: f32,
    instant_before_contain: bool,
    tunnel: bool,
) -> NativeMatch {
    lifecycle_world_with_tunnel_count(percent, instant_before_contain, tunnel, false, None)
}
pub(super) fn lifecycle_world_with_locomotor(
    ground: crate::locomotor::LocomotorTemplate,
) -> NativeMatch {
    lifecycle_world_with_tunnel_count(0.0, false, false, false, Some(ground))
}
fn lifecycle_world_with_tunnel_count(
    percent: f32,
    instant_before_contain: bool,
    tunnel: bool,
    two_entrances: bool,
    ground_definition: Option<crate::locomotor::LocomotorTemplate>,
) -> NativeMatch {
    let mut game = NativeMatch::new(50.0);
    let mut source_base = DefaultThingTemplate::new("OwnedContainRider".into());
    source_base.add_kind_of(KindOf::Infantry);
    let body = ActiveBodyModuleData {
        max_health: 100.0,
        initial_health: 100.0,
        ..Default::default()
    };
    let body_info = TemplateModuleInfo {
        name: "ActiveBody".into(),
        module_tag: "ContainHealth".into(),
        data: game_engine::common::thing::module::ModuleDataHandle::new(body),
        interface_mask: ModuleInterfaceType::BODY,
    };
    let mut ai = crate::object::update::AIUpdateModuleData::default();
    ai.set_locomotor_set_entries(
        crate::common::LocomotorSetType::Normal,
        vec!["OwnedContainGround".into()],
    );
    let ai_info = TemplateModuleInfo {
        name: "AIUpdateInterface".into(),
        module_tag: "ContainMovement".into(),
        data: game_engine::common::thing::module::ModuleDataHandle::new(ai),
        interface_mask: ModuleInterfaceType::UPDATE,
    };
    let instant = TemplateModuleInfo {
        name: "InstantDeathBehavior".into(),
        module_tag: "ContainInstantDeath".into(),
        data: game_engine::common::thing::module::ModuleDataHandle::new(InstantDeathBehaviorModuleData::default()),
        interface_mask: ModuleInterfaceType::DIE,
    };
    let physics_info = TemplateModuleInfo {
        name: "PhysicsBehavior".into(),
        module_tag: "ActualRiderPhysics".into(),
        data: game_engine::common::thing::module::ModuleDataHandle::new(
            crate::object::behavior::physics_update::PhysicsBehaviorModuleData::default(),
        ),
        interface_mask: ModuleInterfaceType::UPDATE | ModuleInterfaceType::COLLIDE,
    };
    let source: Arc<dyn ThingTemplate> = Arc::new(EntryTemplate {
        base: source_base,
        modules: vec![body_info.clone(), ai_info, physics_info, instant.clone()],
    });
    let mut owner_base = DefaultThingTemplate::new("OwnedContainVehicle".into());
    owner_base.add_kind_of(KindOf::Vehicle);
    let contain = TemplateModuleInfo {
        name: "TransportContain".into(),
        module_tag: "LiteralOwnedCargo".into(),
        data: game_engine::common::thing::module::ModuleDataHandle::new(
            crate::contain_module_overrides::ContainModuleDataAdapter::new(
                crate::object::contain::transport_contain::TransportContainModuleData {
                    slot_capacity: 3,
                    base: crate::object::contain::open_contain::OpenContainModuleData {
                        contain_max: 3,
                        allow_inside_kind_of: KindOf::Infantry.cpp_mask(),
                        damage_percentage_to_units: percent,
                        ..Default::default()
                    },
                    ..Default::default()
                },
            ),
        ),
        interface_mask: ModuleInterfaceType::CONTAIN,
    };
    let contain = if tunnel {
        TemplateModuleInfo {
            name: "TunnelContain".into(),
            module_tag: "ActualTunnelNetwork".into(),
            data: game_engine::common::thing::module::ModuleDataHandle::new(
                crate::contain_module_overrides::ContainModuleDataAdapter::new(
                    crate::object::contain::tunnel_contain::TunnelContainModuleData::default(),
                ),
            ),
            interface_mask: ModuleInterfaceType::CONTAIN,
        }
    } else {
        contain
    };
    let owner: Arc<dyn ThingTemplate> = Arc::new(EntryTemplate {
        base: owner_base,
        modules: if instant_before_contain {
            vec![body_info, instant, contain]
        } else {
            vec![body_info, contain, instant]
        },
    });
    let mut catalog = game_engine::common::thing::module_factory::ModuleFactory::new();
    crate::contain_module_overrides::register_native_module_overrides(&mut catalog)
        .expect("register native contain module overrides");
    for template in [&source, &owner] {
        for entry in template.get_behavior_module_info() {
            catalog.add_module_internal(
                None,
                None,
                game_engine::common::thing::module::ModuleType::Behavior,
                &entry.name,
                entry.interface_flags(),
            );
        }
    }
    let bodies = Arc::new(
        BodyDefinitionCatalog::new(
            Some(&game_engine::common::global_data::GlobalData::default()),
            HashMap::new(),
            HashMap::new(),
        )
        .expect("create body definition catalog"),
    );
    let mut ground = crate::locomotor::LocomotorTemplate::new("OwnedContainGround".into());
    ground.surfaces = crate::locomotor::SURFACE_GROUND;
    ground.max_speed = 3.0;
    ground.acceleration = 0.1;
    let ground = Arc::new(ground_definition.unwrap_or(ground));
    let mut lookup = |name: &str| Ok((name == "OwnedContainGround").then(|| Arc::clone(&ground)));
    let team = game
        .source
        .read()
        .expect("read source object")
        .get_team()
        .expect("source team");
    let mut factory = ObjectFactory::new();
    let mut scheduler = crate::system::game_logic::GameLogic::new();
    let mut objects = vec![
        (source, ObjectCreationFlags::empty()),
        (Arc::clone(&owner), ObjectCreationFlags::NO_AI),
    ];
    if two_entrances {
        objects.push((owner, ObjectCreationFlags::NO_AI));
    }
    for (template, flags) in objects {
        let id = factory
            .prepare_object_owned(
                &mut scheduler,
                template,
                Coord3D::new(50.0, 50.0, 0.0),
                Some(Arc::clone(&team)),
                flags,
                &mut lookup,
                Arc::clone(&bodies),
                &catalog,
                Some(false),
            )
            .expect("prepare containment object");
        let object = factory
            .get_object(id)
            .expect("created containment object")
            .get_base_object()
            .expect("base object handle");
        Object::admit_update_schedule_from_handle(&object, &mut scheduler)
            .expect("admit update schedule");
    }
    game.source = factory
        .get_object(1)
        .expect("source object 1")
        .get_base_object()
        .expect("source base object");
    game.target = factory
        .get_object(2)
        .expect("target object 2")
        .get_base_object()
        .expect("target base object");
    game.factory = factory;
    game.scheduler = scheduler;
    let ai = game
        .source
        .read()
        .expect("read source object")
        .get_ai_update_interface()
        .expect("source AI update interface");
    let ai_proxy = game
        .source
        .read()
        .expect("read source object")
        .named_update_registrations("AIUpdateInterface")
        .pop()
        .expect("admitted AI update proxy");
    game.operate_with_current(10, Some(ai_proxy), |world| {
        ai.lock()
            .expect("lock AI update")
            .execute_command_with_world(
                &crate::ai::AiCommandParams::new(
                    crate::ai::AiCommandType::Idle,
                    crate::ai::CommandSourceType::FromAi,
                ),
                world,
            )
            .expect("execute Idle command");
        ai.lock()
            .expect("lock AI update")
            .update_scheduled_tick_with_world(world)
            .expect("run initial AI tick");
        if !tunnel {
            crate::modules::ai_world::complete_enter(world, 1, 2)
                .expect("complete rider enter");
        } else {
            assert!(world.register_tunnel_owned(2).expect("register tunnel 2"));
            if two_entrances {
                assert!(world.register_tunnel_owned(3).expect("register tunnel 3"));
            }
        }
    });
    game
}

#[test]
fn authored_contain_before_instant_death_evacuates_live_rider_then_retires_group() {
    let mut game = lifecycle_world(0.0, false);
    let peer = lifecycle_world(0.0, false);
    let owner = Arc::clone(&game.target);
    let mut group = crate::ai::AiGroup::new(8);
    group.add(2);
    owner
        .write()
        .expect("write owner object")
        .enter_runtime_group(&group)
        .expect("enter runtime group");
    game.groups.push(Arc::new(RwLock::new(group)));
    let mut damage = DamageInfo::with_simple(
        150.0,
        crate::common::INVALID_ID,
        DamageType::Unresistable,
        DeathType::Normal,
    );
    let rider = Arc::clone(&game.source);
    let mut exit_facts = String::new();
    game.operate(30, |world| {
        let (position, layer) = {
            let object = owner.read().expect("read owner object");
            (*object.get_position(), object.get_layer())
        };
        let ai = rider
            .read()
            .expect("read rider object")
            .get_ai_update_interface()
            .expect("rider AI update interface");
        let mut surfaces = None;
        let mut valid = false;
        ai.lock().expect("lock rider AI update").with_cur_locomotor(&mut |loco| {
            surfaces = Some(loco.get_legal_surfaces());
            valid = world
                .pathfinder()
                .expect("world pathfinder")
                .valid_movement_terrain_for_locomotor(
                    generals_sim::pathfinding::PathfindLayerEnum::from_u32(layer as u32),
                    loco,
                    &position,
                );
        });
        let cell = generals_sim::pathfinding::GridCoord::from_world(&position);
        exit_facts = format!(
            "position {position:?}, layer {layer:?}, surfaces {surfaces:?}, valid {valid}, cell {:?}",
            world
                .pathfinder()
                .expect("world pathfinder")
                .get_cell_type_at_cell(
                    generals_sim::pathfinding::PathfindLayerEnum::from_u32(layer as u32),
                    cell.x,
                    cell.y,
                )
        );
        world
            .attempt_damage_owned(&owner, &mut damage)
            .expect("apply lethal damage to container");
    });
    assert!(owner.read().expect("read owner object").is_destroyed());
    assert_eq!(game.source.read().expect("read source rider").get_contained_by(), None);
    assert_eq!(
        game.source.read().expect("read source rider").get_health(),
        100.0,
        "{exit_facts}"
    );
    assert!(!game.source.read().expect("read source rider").is_destroyed());
    assert!(
        game.factory.get_object(2).is_some(),
        "onDie queues destruction; original lookup remains until physical cleanup"
    );
    assert_eq!(
        game.groups.len(),
        1,
        "group survives until the original destructor phase"
    );
    assert_eq!(game.dispose_destroyed(31).expect("dispose destroyed container"), 1);
    assert!(game.groups.is_empty());
    assert!(game.factory.get_object(2).is_none());
    assert_eq!(peer.source.read().expect("read peer rider").get_contained_by(), Some(2));
    assert_eq!(peer.target.read().expect("read peer container").get_health(), 100.0);
}

#[test]
fn instant_death_before_contain_deletes_literal_rider_before_later_empty_die_callback() {
    let mut game = lifecycle_world(0.0, true);
    let owner = Arc::clone(&game.target);
    let rider = Arc::clone(&game.source);
    let mut damage = DamageInfo::with_simple(
        150.0,
        crate::common::INVALID_ID,
        DamageType::Unresistable,
        DeathType::Normal,
    );
    game.operate(30, |world| {
        world
            .attempt_damage_owned(&owner, &mut damage)
            .expect("apply lethal damage to container");
    });
    assert!(rider.read().expect("read rider object").is_destroyed());
    assert_eq!(
        rider.read().expect("read rider object").get_health(),
        100.0,
        "literal onDelete destroys, it does not synthesize lethal damage"
    );
    assert_eq!(
        rider.read().expect("read rider object").get_contained_by(),
        None
    );
    assert_eq!(
        game.dispose_destroyed(31)
            .expect("dispose destroyed container and rider"),
        2
    );
}

#[test]
fn contained_damage_runs_actual_child_death_before_parent_evacuation() {
    let mut game = lifecycle_world(1.0, false);
    let owner = Arc::clone(&game.target);
    let rider = Arc::clone(&game.source);
    let mut damage = DamageInfo::with_simple(
        150.0,
        crate::common::INVALID_ID,
        DamageType::Unresistable,
        DeathType::Normal,
    );
    game.operate(30, |world| {
        world
            .attempt_damage_owned(&owner, &mut damage)
            .expect("apply lethal damage to container");
    });
    assert!(rider.read().expect("read rider object").is_effectively_dead());
    assert!(rider.read().expect("read rider object").is_destroyed());
    assert_eq!(
        rider.read().expect("read rider object").get_contained_by(),
        None
    );
    assert!(
        owner
            .read()
            .expect("read owner object")
            .get_contain()
            .expect("owner contain module")
            .lock()
            .expect("lock contain module")
            .get_contained_objects()
            .is_empty()
    );
    assert_eq!(
        game.dispose_destroyed(31)
            .expect("dispose destroyed container and rider"),
        2
    );
}

#[test]
fn last_actual_tunnel_caves_in_its_player_roster_without_touching_peer() {
    let mut game = lifecycle_world_with_tunnel(0.0, false, true);
    let peer = lifecycle_world_with_tunnel(0.0, false, true);
    // Restore the tracker-owned saved roster, without replaying an entry callback.
    let player = game.players.get_player(0).expect("player 0").clone();
    player
        .write()
        .expect("write player 0")
        .get_tunnel_system_mut()
        .expect("player tunnel system")
        .add_to_contain_list_id(1)
        .expect("add rider to tunnel contain list");
    game.source
        .write()
        .expect("write source rider")
        .admit_contained_by_at(2, true, 10);
    let owner = Arc::clone(&game.target);
    game.operate(11, |world| {
        world.destroy_object_owned(2).expect("destroy tunnel 2");
    });
    assert!(game.source.read().expect("read source rider").is_destroyed());
    assert_eq!(
        game.source.read().expect("read source rider").get_contained_by(),
        None
    );
    assert!(
        player
            .read()
            .expect("read player 0")
            .get_tunnel_system()
            .expect("player tunnel system")
            .get_contained_item_ids()
            .is_empty()
    );
    assert!(!peer.source.read().expect("read peer rider").is_destroyed());
    assert!(!peer.target.read().expect("read peer tunnel").is_destroyed());
    assert_eq!(
        peer.players
            .get_player(0)
            .expect("peer player 0")
            .read()
            .expect("read peer player 0")
            .get_tunnel_system()
            .expect("peer tunnel system")
            .get_container_list()
            .expect("peer tunnel container list"),
        vec![2]
    );
    assert!(owner.read().expect("read owner tunnel").is_destroyed());
}

#[test]
fn retired_tunnel_retargets_actual_shared_roster_at_original_frame() {
    let mut game = lifecycle_world_with_tunnel_count(0.0, false, true, true, None);
    let peer = lifecycle_world_with_tunnel_count(0.0, false, true, true, None);
    let player = game.players.get_player(0).expect("player 0").clone();
    player
        .write()
        .expect("write player 0")
        .get_tunnel_system_mut()
        .expect("player tunnel system")
        .add_to_contain_list_id(1)
        .expect("add rider to tunnel contain list");
    game.source
        .write()
        .expect("write source rider")
        .admit_contained_by_at(2, true, 10);
    game.operate(37, |world| {
        world.destroy_object_owned(2).expect("destroy tunnel 2");
    });
    let rider = game.source.read().expect("read source rider");
    assert!(!rider.is_destroyed());
    assert_eq!(rider.get_contained_by(), Some(3));
    assert_eq!(rider.get_contained_by_frame(), 37);
    assert_eq!(
        player
            .read()
            .expect("read player 0")
            .get_tunnel_system()
            .expect("player tunnel system")
            .get_container_list()
            .expect("player tunnel container list"),
        vec![3]
    );
    assert_eq!(
        player
            .read()
            .expect("read player 0")
            .get_tunnel_system()
            .expect("player tunnel system")
            .get_contained_item_ids(),
        &[1]
    );
    assert_eq!(
        peer.players
            .get_player(0)
            .expect("peer player 0")
            .read()
            .expect("read peer player 0")
            .get_tunnel_system()
            .expect("peer tunnel system")
            .get_container_list()
            .expect("peer tunnel container list"),
        vec![2, 3]
    );
}
