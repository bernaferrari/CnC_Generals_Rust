use super::*;

#[test]
fn pending_worker_orders_respect_owner_stop_and_duplicate_ids() {
    use crate::command_system::{CommandType, GameCommand};
    let mut world = GameLogic::new();
    let [a, b] = [ObjectId(1), ObjectId(2)];
    let order = |player_id, command_type, selected_units| GameCommand {
        command_type,
        player_id,
        selected_units,
        command_id: 0,
        timestamp: std::time::UNIX_EPOCH,
        modifier_keys: Default::default(),
    };
    world
        .command_queue
        .push_back(order(0, CommandType::Repair { target_id: b }, vec![a, a]));
    world
        .command_queue
        .push_back(order(1, CommandType::Stop, vec![a]));
    world.command_queue.push_back(order(
        0,
        CommandType::ResumeConstruction { target_id: b },
        vec![a],
    ));
    world.command_queue.push_back(order(
        1,
        CommandType::Move {
            destination: Vec3::X,
        },
        vec![b],
    ));
    let plans = Default::default();
    let jobs = pending_worker_jobs(Some(&world), &plans, 0);
    assert_eq!(jobs.get(&a), Some(&2));
    assert!(!jobs.contains_key(&b));
    world
        .command_queue
        .push_back(order(0, CommandType::Stop, vec![a]));
    assert!(pending_worker_jobs(Some(&world), &plans, 0).is_empty());
    assert_eq!(
        pending_worker_jobs(Some(&world), &plans, 1).get(&b),
        Some(&1)
    );
}

#[test]
fn selection_edits_and_idle_cycle_recheck_live_ownership_after_capture() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
    use crate::presentation_frame::PresentationFrame;
    let mut world = GameLogic::new();
    world.add_player(Player::new(0, Team::USA, "Local", true));
    world.add_player(Player::new(1, Team::USA, "Other", false));
    let mut unit = ThingTemplate::new("Scout");
    unit.set_health(100.)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Dozer);
    world.definitions.templates.insert(unit.name.clone(), unit);
    let [a, b] = [0, 1].map(|owner| {
        world
            .create_object_for_player("Scout", owner, Vec3::ZERO)
            .unwrap()
    });
    let frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    let shown = frame.objects.by_id(a).unwrap();
    assert_eq!(editable_selection(&world, Some(&frame), 0, vec![a, b]), [a]);
    assert!(available_builder(&world, shown));
    assert!(!can_edit_actor(&world, Some(&frame), 1, b));
    let mut recycled = frame.clone();
    let index = recycled.objects.iter().position(|o| o.id == a).unwrap();
    recycled.objects[index].visual.draw_playback_identity = frame
        .objects
        .by_id(b)
        .unwrap()
        .visual.draw_playback_identity
        .clone();
    assert!(!can_edit_actor(&world, Some(&recycled), 0, a));
    world.host_object_mut(a).unwrap().owner_player_id = Some(1);
    world.host_object_mut(b).unwrap().owner_player_id = Some(0);
    assert!(editable_selection(&world, Some(&frame), 0, vec![a, b]).is_empty());
    assert!(!available_builder(&world, shown));
}

#[test]
fn worker_shortcuts_use_actual_tasks_instead_of_paths_and_template_names() {
    use crate::game_logic::{KindOf, Player, Team, ThingTemplate};
    use crate::presentation_frame::PresentationFrame;
    let mut world = GameLogic::new();
    world.add_player(Player::new(0, Team::USA, "Local", true));
    for (name, kind) in [
        ("Courier", KindOf::Worker),
        ("SupplyCenter", KindOf::Structure),
    ] {
        let mut unit = ThingTemplate::new(name);
        unit.set_health(100.)
            .add_kind_of(KindOf::Selectable)
            .add_kind_of(kind);
        world.definitions.templates.insert(unit.name.clone(), unit);
    }
    let id = world
        .create_object_for_player("Courier", 0, Vec3::ZERO)
        .unwrap();
    world
        .create_object_for_player("SupplyCenter", 0, Vec3::X)
        .unwrap();
    let mut frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    let index = frame.objects.iter().position(|o| o.id == id).unwrap();
    frame.objects[index].motion.path_len = 4;
    assert!(
        frame
            .alive_selectable_friendly_moving_ids(Team::USA)
            .is_empty()
    );
    assert_eq!(
        frame.alive_selectable_friendly_harvester_ids(Team::USA),
        [id]
    );
    assert_eq!(
        frame.alive_selectable_friendly_idle_harvester_ids(Team::USA),
        [id]
    );
    frame.objects[index].orders.move_destination = Some(Vec3::Z);
    assert_eq!(frame.alive_selectable_friendly_moving_ids(Team::USA), [id]);
    assert!(
        frame
            .alive_selectable_friendly_idle_harvester_ids(Team::USA)
            .is_empty()
    );
    assert!(
        frame
            .alive_selectable_friendly_constructing_worker_ids(Team::USA)
            .is_empty()
    );
    frame.objects[index].orders.ai_state_ordinal = AIState::Constructing.to_ordinal();
    assert_eq!(
        frame.alive_selectable_friendly_constructing_worker_ids(Team::USA),
        [id]
    );
    frame.objects[index].orders.ai_state_ordinal = AIState::ReturningResources.to_ordinal();
    assert_eq!(
        frame.alive_selectable_friendly_gathering_ids(Team::USA),
        [id]
    );
}

#[test]
fn control_group_cycle_skips_unselectable_slots_and_sees_pending_assignments() {
    use crate::command_system::{CommandType, GameCommand};
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    use crate::presentation_frame::PresentationFrame;

    let mut world = GameLogic::new();
    world.add_player(Player::new(0, Team::USA, "Local", true));
    world.add_player(Player::new(1, Team::USA, "Other", false));
    let mut unit = ThingTemplate::new("Scout");
    unit.set_health(100.).add_kind_of(KindOf::Selectable);
    world.definitions.templates.insert(unit.name.clone(), unit);
    let [first, masked, enemy, last] = [0, 0, 1, 0].map(|owner| {
        world
            .create_object_for_player("Scout", owner, Vec3::ZERO)
            .unwrap()
    });
    world.host_object_mut(masked).unwrap().status.masked = true;
    let frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    let cycle = |world: &GameLogic, current, backwards| {
        next_control_group(world, &frame, 0, current, backwards, true)
    };
    world.process_player_create_team(0, 1, &[masked]);
    world.process_player_create_team(0, 2, &[enemy]);
    assert_eq!(cycle(&world, None, false), None);
    world.process_player_create_team(0, 0, &[first]);
    world.process_player_create_team(0, 9, &[last]);
    assert_eq!(cycle(&world, None, false), Some((0, vec![first])));
    assert_eq!(cycle(&world, None, true), Some((9, vec![last])));
    assert_eq!(cycle(&world, Some(0), false), Some((9, vec![last])));
    assert_eq!(cycle(&world, Some(9), true), Some((0, vec![first])));
    assert_eq!(cycle(&world, Some(9), false), Some((0, vec![first])));

    world.command_queue.push_back(GameCommand {
        command_type: CommandType::CreateTeamSlot {
            slot: 4,
            units: vec![last],
        },
        player_id: 0,
        command_id: 0,
        timestamp: std::time::UNIX_EPOCH,
        selected_units: Vec::new(),
        modifier_keys: Default::default(),
    });
    assert_eq!(cycle(&world, Some(0), true), Some((4, vec![last])));
    assert_eq!(world.player_hotkey_squad_ids(0, 9), vec![last]);
}

fn target(worker: u32, selected: u32, x: f32) -> SelectionCycleTarget {
    SelectionCycleTarget {
        cycle_id: ObjectId(worker),
        selection_id: ObjectId(selected),
        focus_position: glam::Vec3::new(x, 0.0, x + 10.0),
    }
}

#[test]
fn shift_selection_keeps_the_lead_and_never_mixes_inspection_with_orders() {
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    use crate::presentation_frame::PresentationFrame;
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "Local", true));
    logic.add_player(Player::new(1, Team::USA, "Other", false));
    for (name, kind) in [("Tank", KindOf::Vehicle), ("Factory", KindOf::Structure)] {
        let mut template = ThingTemplate::new(name);
        template
            .set_health(100.)
            .add_kind_of(kind)
            .add_kind_of(KindOf::Selectable);
        logic.definitions.templates.insert(name.into(), template);
    }
    let mut spawn = |name, owner| {
        logic
            .create_object_for_player(name, owner, glam::Vec3::ZERO)
            .unwrap()
    };
    let (a, b, enemy) = (spawn("Tank", 0), spawn("Tank", 0), spawn("Tank", 1));
    let (factory, other) = (spawn("Factory", 0), spawn("Factory", 0));
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let add = |current, hits| extend_local_selection(&frame, current, hits);
    assert_eq!(add(vec![a], vec![enemy]), None);
    assert_eq!(add(vec![enemy], vec![a]), Some(vec![a]));
    assert_eq!(add(vec![a], vec![a, enemy]), None);
    assert_eq!(add(vec![b], vec![a, b, a]), Some(vec![b, a]));
    assert_eq!(add(vec![a], vec![factory]), None);
    assert_eq!(add(vec![factory], vec![a, b]), Some(vec![a, b]));
    assert_eq!(add(vec![factory], vec![other]), Some(vec![factory, other]));
}

#[test]
fn modern_selection_prefers_nearest_visible_local_unit_only_on_a_structure_hit() {
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use crate::presentation_frame::PresentationFrame;
    let mut logic = GameLogic::new();
    let mut template = ThingTemplate::new("Dozer");
    template.add_kind_of(KindOf::Selectable);
    template.add_kind_of(KindOf::Vehicle);
    template.set_health(80.);
    logic.definitions.templates.insert("Dozer".into(), template);
    let id = logic
        .create_object("Dozer", Team::USA, glam::Vec3::ZERO)
        .unwrap();
    let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let mut unit = frame.objects.iter().find(|o| o.id == id).unwrap().clone();
    unit.is_mobile = true;
    unit.selection.selectable = true;
    unit.owner_player_id = Some(0);
    frame.objects = (1..=6)
        .map(|n| {
            let mut o = unit.clone();
            o.id = ObjectId(n);
            o
        })
        .collect();
    frame.objects[0].is_structure = true;
    frame.objects[1].owner_player_id = Some(1);
    frame.objects[2].drawable_hidden = true;
    frame.objects.reverse();
    let ray = |o: &crate::presentation_frame::RenderableObject| Some(o.id.0 as f32);
    let pick = |base, blocked| {
        prefer_mobile_over_structure(&frame, ObjectId(base), ray, |id| id == ObjectId(blocked))
    };
    assert_eq!(pick(1, 0), ObjectId(4));
    assert_eq!(pick(1, 4), ObjectId(5));
    assert_eq!(pick(6, 0), ObjectId(6));
    assert_eq!(
        prefer_mobile_over_structure(&frame, ObjectId(1), |_| None, |_| false),
        ObjectId(1)
    );
}

#[test]
fn modern_combat_shortcuts_agree_on_roles_and_leave_busy_units_out_of_idle_selection() {
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    use crate::presentation_frame::PresentationFrame;

    let mut world = GameLogic::new();
    world.add_player(Player::new(0, Team::USA, "Local", true));
    let mut template = ThingTemplate::new("SupplyEscort");
    template
        .set_health(100.)
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable);
    world.definitions.templates.insert(template.name.clone(), template);
    let id = world
        .create_object_for_player("SupplyEscort", 0, Vec3::ZERO)
        .unwrap();
    let mut frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    let mut soldier = frame.objects.by_id(id).unwrap().clone();
    soldier.is_mobile = true;
    soldier.weapon.present = true;
    soldier.id = ObjectId(10);
    let mut rows: Vec<_> = (0..10)
        .map(|i| {
            let mut unit = soldier.clone();
            unit.id = ObjectId(10 + i);
            unit
        })
        .collect();
    rows[1].orders.guard_position = Some(Vec3::Z);
    rows[2].orders.move_destination = Some(Vec3::X);
    rows[3].disables.disabled = true;
    rows[4].weapon.present = false;
    rows[5].weapon.present = false;
    rows[5].weapon.armed = true;
    std::sync::Arc::make_mut(&mut rows[6].kind_of).push(KindOf::Worker);
    std::sync::Arc::make_mut(&mut rows[7].kind_of).push(KindOf::Harvester);
    rows[8].owner_player_id = Some(1);
    rows[9].occupants.contained_by = Some(ObjectId(14));
    rows.push(soldier);
    rows.reverse();
    frame.objects = rows.into();

    let combat =
        frame.alive_selectable_friendly_filtered_ids(frame.local_team(), modern_combat_unit);
    assert_eq!(combat, [10, 11, 12, 13, 15].map(ObjectId));
    let idle =
        frame.alive_selectable_friendly_filtered_ids(frame.local_team(), modern_idle_combat_unit);
    assert_eq!(idle, [ObjectId(10), ObjectId(15)]);
    let cycle = modern_cycle_candidates(&frame, modern_idle_combat_unit);
    assert_eq!(
        cycle.iter().map(|t| t.selection_id).collect::<Vec<_>>(),
        idle
    );
    assert_eq!(
        modern_cycle_target(&cycle, &[ObjectId(10)], Vec3::ZERO, false)
            .unwrap()
            .selection_id,
        ObjectId(15)
    );
}

#[test]
fn idle_worker_badge_and_cycle_agree_during_a_planning_pause() {
    use crate::command_system::{CommandType, GameCommand};
    use crate::game_logic::{Player, Team, ThingTemplate};
    use crate::presentation_frame::PresentationFrame;
    let mut world = GameLogic::new();
    world.add_player(Player::new(0, Team::USA, "Local", true));
    let mut worker = ThingTemplate::new("Dozer");
    worker
        .add_kind_of(KindOf::Dozer)
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.);
    world.definitions.templates.insert(worker.name.clone(), worker);
    let [a, b] = [0., 50.].map(|x| {
        world
            .create_object_for_player("Dozer", 0, Vec3::X * x)
            .unwrap()
    });
    let frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    let plans = Default::default();
    let available = |world: &GameLogic| {
        let pick = idle_worker_query(&frame, true, Some(world), &plans);
        frame
            .objects
            .iter()
            .filter_map(pick)
            .map(|target| target.cycle_id)
            .collect::<Vec<_>>()
    };
    assert_eq!(available(&world).len(), 2);
    let order = |command_type| GameCommand {
        command_type,
        player_id: 0,
        command_id: 0,
        selected_units: vec![a],
        timestamp: std::time::UNIX_EPOCH,
        modifier_keys: Default::default(),
    };
    world.command_queue.push_back(order(CommandType::Move {
        destination: Vec3::Z,
    }));
    assert_eq!(available(&world), [b]);
    world.command_queue.push_back(order(CommandType::Stop));
    assert_eq!(available(&world).len(), 2);
    world.host_object_mut(b).unwrap().owner_player_id = Some(1);
    assert_eq!(available(&world), [a]);
}

#[test]
fn modern_production_idle_cycle_skips_other_owners_busy_dozer_and_supply_vehicle() {
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use crate::presentation_frame::PresentationFrame;
    let mut logic = GameLogic::new();
    let mut template = ThingTemplate::new("Dozer");
    template.add_kind_of(KindOf::Selectable);
    template.add_kind_of(KindOf::Vehicle);
    template.set_health(80.);
    logic.definitions.templates.insert("Dozer".into(), template);
    let id = logic
        .create_object("Dozer", Team::USA, glam::Vec3::ZERO)
        .unwrap();
    let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let worker = frame.objects.iter_mut().find(|o| o.id == id).unwrap();
    worker.owner_player_id = Some(0);
    worker.is_mobile = true;
    worker.orders.ai_state_ordinal = 0;
    worker.selection.selectable = true;
    let mut keeper = worker.clone();
    let mut other = keeper.clone();
    other.owner_player_id = Some(1);
    other.id = ObjectId(22);
    let mut busy = keeper.clone();
    busy.construction.is_dozer_task_pending = true;
    busy.id = ObjectId(23);
    let mut supply = keeper.clone();
    supply.template_name = "SupplyTruck".into();
    supply.id = ObjectId(24);
    keeper.selected = false;
    let mut passenger = keeper.clone();
    passenger.occupants.contained_by = Some(ObjectId(25));
    passenger.id = ObjectId(26);
    let mut hidden = keeper.clone();
    hidden.drawable_hidden = true;
    hidden.id = ObjectId(27);
    let mut effect = keeper.clone();
    effect.selection.selectable = false;
    effect.id = ObjectId(28);
    frame.objects = vec![keeper, other, busy, supply, passenger, hidden, effect].into();
    // A busy builder still belongs in the explicit builder cycle. A
    // hidden one, a passenger and a same-faction rival never do.
    frame.objects.reverse();
    let builders = modern_cycle_candidates(&frame, |o| {
        o.is_mobile && super::super::ui_commands::object_is_construct_builder(o)
    });
    assert_eq!(
        builders.iter().map(|o| o.cycle_id).collect::<Vec<_>>(),
        [id, ObjectId(23)]
    );
    let plans = Default::default();
    let cycle: Vec<_> = frame
        .objects
        .iter()
        .filter_map(idle_worker_query(&frame, true, None, &plans))
        .collect();
    assert_eq!(cycle.len(), 1);
    assert_eq!(cycle[0].cycle_id, id);
}

#[test]
fn modern_cycle_starts_near_camera_and_cycles_both_ways_without_skipping() {
    let targets = [target(3, 3, 0.), target(4, 4, 50.), target(7, 7, 50.)];
    let center = glam::Vec3::new(51., 900., 60.);
    let choose = |selected, back| modern_cycle_target(&targets, selected, center, back);
    assert_eq!(choose(&[], false), Some(targets[1]));
    assert_eq!(choose(&[ObjectId(3), ObjectId(7)], false), Some(targets[1]));
    assert_eq!(choose(&[ObjectId(99)], true), Some(targets[1]));
    assert_eq!(choose(&[ObjectId(4)], false), Some(targets[2]));
    assert_eq!(choose(&[ObjectId(7)], false), Some(targets[0]));
    assert_eq!(choose(&[ObjectId(3)], true), Some(targets[2]));
    assert_eq!(choose(&[ObjectId(7)], true), Some(targets[1]));
    assert_eq!(modern_cycle_target(&[], &[], center, true), None);
}

#[test]
fn control_bar_idle_worker_choice_matches_cpp_first_next_wrap_and_container_target() {
    // The second target models an idle worker inside selectable container 90.
    let targets = [target(10, 10, 10.0), target(20, 90, 20.0)];

    // C++ starts at the first idle worker for zero, multiple, or unrelated selection.
    for selected in [vec![], vec![ObjectId(77)], vec![ObjectId(10), ObjectId(20)]] {
        assert_eq!(
            select_next_idle_worker_target(&targets, &selected),
            Some(targets[0])
        );
    }
    // One selected idle worker advances and wraps through the idle-list order.
    assert_eq!(
        select_next_idle_worker_target(&targets, &[ObjectId(10)]),
        Some(targets[1])
    );
    assert_eq!(
        select_next_idle_worker_target(&targets, &[ObjectId(20)]),
        Some(targets[0])
    );
    // A contained worker's cycle identity remains the worker, while the
    // host selection/camera payload targets its containing object like C++.
    assert_eq!(targets[1].cycle_id, ObjectId(20));
    assert_eq!(targets[1].selection_id, ObjectId(90));
    assert_eq!(targets[1].focus_position, glam::Vec3::new(20.0, 0.0, 30.0));
    assert!(select_next_idle_worker_target(&[], &[]).is_none());
}

#[test]
fn key_e_adds_equivalent_squads_once_in_selection_order() {
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    use crate::presentation_frame::PresentationFrame;

    let mut world = GameLogic::new();
    world.add_player(Player::new(0, Team::USA, "Local", true));
    world.add_player(Player::new(1, Team::USA, "Other", false));
    for name in ["Scout", "Ranger", "Van"] {
        let mut unit = ThingTemplate::new(name);
        unit.set_health(100.)
            .add_kind_of(KindOf::Selectable)
            .add_kind_of(KindOf::Infantry);
        world.definitions.templates.insert(unit.name.clone(), unit);
    }
    let mut spawn = |name, owner| {
        world
            .create_object_for_player(name, owner, Vec3::X * 40.)
            .unwrap()
    };
    let scout = spawn("Scout", 0);
    let other_scout = spawn("Scout", 0);
    let enemy = spawn("Ranger", 1);
    let van = spawn("Van", 0);
    let [hidden, first, second, bomb, other] = std::array::from_fn(|_| spawn("Ranger", 0));
    let mut frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    for o in &mut frame.objects {
        o.stealth.masked = o.id == hidden;
        o.explosives.is_carbomb = o.id == bomb || o.id == van;
    }
    let current = [hidden, first, second, bomb, scout, first];
    let matches = |frame: &PresentationFrame| {
        matching_units_for_frame(
            frame,
            &current,
            Mat4::IDENTITY,
            Mat4::IDENTITY,
            Vec2::splat(100.),
        )
    };
    let plan = matches(&frame);
    assert_eq!(plan.added, vec![other, van, other_scout]);
    assert!(!plan.added.contains(&enemy));
    assert_eq!(plan.message, Some("GUI:SelectedAcrossMap"));

    frame
        .objects
        .iter_mut()
        .find(|o| o.id == van)
        .unwrap()
        .position = Vec3::ZERO;
    let visible = matches(&frame);
    assert_eq!(visible.added, vec![van]);
    assert_eq!(visible.message, Some("GUI:SelectedAcrossScreen"));
}

#[test]
fn key_e_matching_plan_is_screen_then_map_add() {
    // C++ InGameUI.cpp:4900-4916 selectUnitsMatchingCurrentSelection.
    let screen = [ObjectId(2)];
    let map = [ObjectId(2), ObjectId(3)];
    let plan = matching_units_hotkey_plan(true, &screen, &map, false);
    assert_eq!(plan.added, vec![ObjectId(2)]);
    assert_eq!(plan.message, Some("GUI:SelectedAcrossScreen"));
    let plan = matching_units_hotkey_plan(true, &[], &map, false);
    assert_eq!(plan.added, vec![ObjectId(2), ObjectId(3)]);
    assert_eq!(plan.message, Some("GUI:SelectedAcrossMap"));
    let plan = matching_units_hotkey_plan(false, &[], &[], false);
    assert!(plan.added.is_empty());
    assert_eq!(plan.message, Some("GUI:NothingSelected"));
}

#[test]
fn context_pick_profile_matches_cpp_selection_info() {
    // C++ SelectionInfo.cpp:227-295.
    assert_eq!(
        host_context_pick_profile(true, None, false),
        HostContextPickProfile {
            include_mines: false,
            include_shrubbery: false,
            include_force_attackable: true,
        }
    );
    assert_eq!(
        host_context_pick_profile(true, None, true),
        HostContextPickProfile {
            include_mines: false,
            include_shrubbery: true,
            include_force_attackable: true,
        }
    );
    assert_eq!(
        host_context_pick_profile(false, None, true),
        HostContextPickProfile::default()
    );
    assert_eq!(
        host_context_pick_profile(true, Some(CMD_ALLOW_MINE_TARGET), true),
        HostContextPickProfile {
            include_mines: true,
            include_shrubbery: false,
            include_force_attackable: true,
        }
    );
    assert_eq!(
        host_context_pick_profile(true, Some(CMD_ALLOW_SHRUBBERY_TARGET), false),
        HostContextPickProfile {
            include_mines: false,
            include_shrubbery: true,
            include_force_attackable: true,
        }
    );
    // Armed GUI command with no extra bits must not fall through to flame.
    assert_eq!(
        host_context_pick_profile(true, Some(0), true),
        HostContextPickProfile {
            include_mines: false,
            include_shrubbery: false,
            include_force_attackable: true,
        }
    );
}

#[test]
fn flame_weapon_selection_freezes_the_receiving_definition() {
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use crate::presentation_frame::PresentationFrame;
    use generals_sim::{
        damage::DamageType,
        weapon::{WeaponCatalog, WeaponDefinition},
    };

    fn world(damage_type: DamageType) -> (GameLogic, ObjectId) {
        let mut world = GameLogic::new();
        let mut definition = WeaponDefinition::new("TestFlameSelectionRule".into());
        definition.damage_type = damage_type;
        definition.attack_range = 100.0;
        definition.primary_damage = 2.0;
        world.rules.combat_rules.weapon_definitions = Some(
            WeaponCatalog::from_named_definitions([(definition.name.clone(), definition)]).unwrap(),
        );
        let mut template = ThingTemplate::new("TestFlameSelectionUnit");
        template.add_kind_of(KindOf::Vehicle);
        template.set_secondary_weapon_name("TestFlameSelectionRule");
        world.definitions.templates.insert(template.name.clone(), template);
        let id = world
            .create_object("TestFlameSelectionUnit", Team::USA, glam::Vec3::ZERO)
            .unwrap();
        (world, id)
    }

    let (mut first, first_id) = world(DamageType::Flame);
    let (mut peer, peer_id) = world(DamageType::Laser);
    assert_eq!(first_id, peer_id);
    let first_frame = PresentationFrame::try_build_from_logic(&mut first, 0).unwrap();
    let peer_frame = PresentationFrame::try_build_from_logic(&mut peer, 0).unwrap();
    let first_actor = first_frame
        .objects
        .iter()
        .find(|actor| actor.id == first_id)
        .unwrap();
    let peer_actor = peer_frame
        .objects
        .iter()
        .find(|actor| actor.id == peer_id)
        .unwrap();
    assert!(first_actor.weapon.has_flame_weapon);
    assert!(!peer_actor.weapon.has_flame_weapon);
}

#[test]
fn force_attack_pick_hits_forceattackable_only_fence() {
    // C++ KindOf.h: FORCEATTACKABLE is pickable via force-attack even if
    // not Selectable. Civ fences / cargo planes use this bit.
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use crate::presentation_frame::PresentationFrame;
    let mut logic = GameLogic::new();
    let mut fence = ThingTemplate::new("CivWoodenFence");
    fence.set_health(50.0);
    fence.add_kind_of(KindOf::ForceAttackable);
    logic.definitions.templates.insert("CivWoodenFence".into(), fence);
    let id = logic
        .create_object("CivWoodenFence", Team::USA, glam::Vec3::ZERO)
        .expect("fence");

    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let stamped = frame.objects.iter().find(|o| o.id == id).expect("stamped");
    assert!(
        stamped.selection.is_force_attackable,
        "presentation must freeze KINDOF_FORCEATTACKABLE"
    );
    assert!(!crate::unit_control::UnitControlSystem::presentation_is_selectable(stamped));
    assert!(!crate::unit_control::UnitControlSystem::presentation_is_attackable(stamped));
    let armed = host_context_pick_profile(true, None, false);
    assert_eq!(
        pick_widened_context_target(&frame, glam::Vec3::ZERO, Some(Team::USA), 20.0, armed),
        Some(id)
    );
    assert_eq!(
        pick_widened_context_target(
            &frame,
            glam::Vec3::ZERO,
            Some(Team::USA),
            20.0,
            HostContextPickProfile::default()
        ),
        None
    );
    let camera = glam::Vec3::new(0.0, 80.0, 80.0);
    assert_eq!(
        pick_widened_context_target_along_ray(&frame, armed, |o| {
            crate::pick_ray::object_hit_along_ray(o, frame.frame.0, frame.frame.0, camera, -camera)
        },),
        Some(id)
    );
}
