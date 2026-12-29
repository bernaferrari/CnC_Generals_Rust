use super::*;

#[test]
fn incremental_publish_reuses_survivors_after_a_retirement_and_checks_reused_ids() {
    use crate::game_logic::Object;
    let mut world = GameLogic::new();
    let mut template = ThingTemplate::new("RosterInfantry");
    template.set_health(100.).add_kind_of(KindOf::Infantry);
    let unit = |id| Object::new(template.clone(), ObjectId(id), Team::USA);
    for id in [3, 7, 9] {
        world.add_object(unit(id));
    }
    let original = PresentationFrame::try_publish(&mut world, 0, None, false).unwrap();
    world.destroy_object(ObjectId(3)).unwrap();
    world.process_destroy_list();
    let survivors = PresentationFrame::try_publish_into(
        &mut world,
        0,
        None,
        false,
        Default::default(),
        Some(&original),
    )
    .unwrap();
    assert_eq!(survivors.objects.len(), 2);
    for (old, next) in original.objects[1..].iter().zip(&survivors.objects) {
        assert!(next.shares_payload_with(old));
    }

    world.add_object(unit(3));
    let renewed = PresentationFrame::try_publish_into(
        &mut world,
        0,
        None,
        false,
        Default::default(),
        Some(&original),
    )
    .unwrap();
    assert_eq!(renewed.objects[0].id, ObjectId(3));
    assert!(!renewed.objects[0].shares_payload_with(&original.objects[0]));
    let fresh = PresentationFrame::try_publish(&mut world, 0, None, false).unwrap();
    assert_eq!(renewed.objects, fresh.objects);
}

#[test]
fn incremental_publish_matches_fresh_and_reuses_idle_rows() {
    use crate::game_logic::{KindOf, Team, ThingTemplate};
    let mut logic = crate::game_logic::GameLogic::new();

    let mut building_tpl = ThingTemplate::new("IdlePowerPlant");
    building_tpl.set_health(500.0);
    building_tpl.add_kind_of(KindOf::Structure);
    building_tpl.add_kind_of(KindOf::Selectable);
    building_tpl.construction.command_set_name = "AmericaPowerPlantCommandSet".into();
    logic.definitions.templates.insert("IdlePowerPlant".into(), building_tpl);

    let mut unit_tpl = ThingTemplate::new("MovingRanger");
    unit_tpl.set_health(100.0);
    unit_tpl.add_kind_of(KindOf::Infantry);
    unit_tpl.add_kind_of(KindOf::Selectable);
    unit_tpl.construction.command_set_name = "AmericaInfantryRangerCommandSet".into();
    logic.definitions.templates.insert("MovingRanger".into(), unit_tpl);

    let idle_building = logic
        .create_object("IdlePowerPlant", Team::USA, Vec3::new(0.0, 0.0, 0.0))
        .expect("idle building");
    let mover = logic
        .create_object("MovingRanger", Team::USA, Vec3::new(10.0, 0.0, 0.0))
        .expect("mover");
    let damaged = logic
        .create_object("MovingRanger", Team::USA, Vec3::new(20.0, 0.0, 0.0))
        .expect("damaged");
    let upgraded = logic
        .create_object("MovingRanger", Team::USA, Vec3::new(30.0, 0.0, 0.0))
        .expect("upgraded");
    if let Some(o) = logic.host_object_mut(idle_building) {
        o.status.under_construction = false;
        o.work.construction.percent = 1.0;
    }

    let prev = PresentationFrame::try_publish_into(
        &mut logic,
        0,
        None,
        false,
        Default::default(),
        None,
    )
    .expect("initial frame");

    // Mutate only the three active units; leave idle_building untouched.
    assert!(logic.move_object_to(mover, Vec3::new(12.5, 0.0, 3.0)));
    if let Some(o) = logic.host_object_mut(damaged) {
        o.active_body_ledger.health.current = 42.0;
    }
    if let Some(o) = logic.host_object_mut(upgraded) {
        o.armament.upgrades.applied_upgrades.insert("Upgrade_CaptureBuilding".into());
    }

    let incremental = PresentationFrame::try_publish_into(
        &mut logic,
        0,
        None,
        false,
        Default::default(),
        Some(&prev),
    )
    .expect("incremental frame");
    let fresh = PresentationFrame::try_publish_into(
        &mut logic,
        0,
        None,
        false,
        Default::default(),
        None,
    )
    .expect("fresh frame");

    assert_eq!(incremental.objects.len(), fresh.objects.len());
    for (inc, fr) in incremental.objects.iter().zip(fresh.objects.iter()) {
        assert_eq!(inc, fr, "object {:?} differed between incremental and fresh publish", inc.id);
    }

    let prev_idle = prev.objects.by_id(idle_building).expect("prev idle");
    let inc_idle = incremental.objects.by_id(idle_building).expect("inc idle");
    assert!(inc_idle.shares_payload_with(prev_idle), "idle building row should reuse prior Arc payload");

    for id in [mover, damaged, upgraded] {
        let prev_obj = prev.objects.by_id(id).expect("prev obj");
        let inc_obj = incremental.objects.by_id(id).expect("inc obj");
        assert!(!inc_obj.shares_payload_with(prev_obj), "mutated object {id:?} must not share stale payload");
    }
}

#[test]
fn frame_ownership_fallback_tracks_row_edits_even_with_identical_ids() {
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};

    let mut world = GameLogic::new();
    world.add_player(Player::new(0, Team::USA, "Local", true));
    let mut unit = ThingTemplate::new("Scout");
    unit.set_health(100.).add_kind_of(KindOf::Selectable);
    world.definitions.templates.insert(unit.name.clone(), unit);
    let [first, last] = [0., 50.].map(|x| {
        world.create_object("Scout", Team::USA, glam::Vec3::X * x).unwrap()
    });
    let mut legacy = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
    for row in &mut legacy.objects {
        row.owner_player_id = None;
    }
    assert!(legacy.is_owned_by_local(legacy.objects.by_id(first).unwrap()));

    let mut mixed = legacy.clone();
    mixed.objects.iter_mut().find(|o| o.id == last).unwrap().owner_player_id = Some(1);
    mixed.objects.inherit_index(&legacy.objects);
    assert!(!mixed.is_owned_by_local(mixed.objects.by_id(first).unwrap()));
    assert!(legacy.is_owned_by_local(legacy.objects.by_id(first).unwrap()));

    // Mutating an unshared frame must also invalidate its previous answer.
    mixed.objects.iter_mut().find(|o| o.id == last).unwrap().owner_player_id = None;
    assert!(mixed.is_owned_by_local(mixed.objects.by_id(first).unwrap()));
}

#[test]
fn group_shortcuts_follow_player_ownership_even_in_a_mirror_match() {
    use crate::game_logic::{GameLogic, KindOf, Player, Team, ThingTemplate};
    use glam::Vec3;

    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "Local", true));
    logic.add_player(Player::new(1, Team::USA, "Opponent", false));
    let mut template = ThingTemplate::new("Scout");
    template
        .set_health(100.)
        .add_kind_of(KindOf::Aircraft)
        .add_kind_of(KindOf::Selectable);
    logic.definitions.templates.insert(template.name.clone(), template);
    let [mine, other, unknown, captured] = [0, 1, 0, 0].map(|player| {
        logic
            .create_object_for_player("Scout", player, Vec3::ZERO)
            .unwrap()
    });
    let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    for object in &mut frame.objects {
        object.is_mobile = true;
        object.orders.airborne_target = true;
        object.health_current = 50.;
        if object.id == unknown {
            object.owner_player_id = None;
        } else if object.id == captured {
            object.team = Team::China;
        }
    }
    let owned = vec![mine, captured];
    assert_eq!(frame.alive_selectable_friendly_ids(Team::USA), owned);
    assert_eq!(frame.alive_selectable_friendly_near(Team::USA, Vec3::ZERO, 25.), owned);
    assert_eq!(frame.alive_selectable_friendly_aircraft_ids(Team::USA), owned);
    assert_eq!(frame.alive_selectable_friendly_damaged_unit_ids(Team::USA), owned);
    assert_eq!(frame.alive_friendly_stoppable_ids(Team::USA), owned);
    assert_eq!(frame.similar_unit_ids(mine, Team::USA), owned);
    assert!(frame.similar_unit_ids(unknown, Team::USA).is_empty());
    assert!(frame.similar_unit_ids(other, Team::USA).is_empty());
    let duplicate = frame.objects.by_id(mine).unwrap().clone();
    frame.objects.push(duplicate);
    assert_eq!(frame.alive_selectable_friendly_ids(Team::USA), owned);
    assert_eq!(
        frame.filter_alive_selectable_ids(&[other, mine, captured, unknown], Team::USA),
        owned,
    );
}

#[test]
fn visible_inventory_keeps_every_seat_and_updates_beyond_the_first_page() {
    use crate::game_logic::{BuildingData, KindOf, ObjectId, Team, ThingTemplate, buildings::BuildingType};
    let mut logic = crate::game_logic::GameLogic::new();
    let mut template = ThingTemplate::new("LargeGarrison");
    template.set_health(300.).add_kind_of(KindOf::Structure);
    logic.definitions.templates.insert(template.name.clone(), template);
    let id = logic.create_object("LargeGarrison", Team::USA, glam::Vec3::ZERO).unwrap();
    let mut building = BuildingData::new(BuildingType::Bunker);
    building.max_garrison = 64;
    building.garrisoned_units = (10..50).map(ObjectId).collect();
    logic.host_object_mut(id).unwrap().work.building_data = Some(Box::new(building));
    let first = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let old = first.objects.by_id(id).unwrap();
    assert_eq!(old.occupants.occupant_count, 40);
    assert_eq!(old.occupants.garrisoned_units.len(), 40);
    logic.host_object_mut(id).unwrap().work.building_data.as_mut().unwrap().garrisoned_units[39] = ObjectId(50);
    let next = PresentationFrame::try_publish_into(&mut logic, 0, None, false, Default::default(), Some(&first)).unwrap();
    assert_eq!(old.occupants.garrisoned_units.last(), Some(&ObjectId(49)));
    assert_eq!(next.objects.by_id(id).unwrap().occupants.garrisoned_units.last(), Some(&ObjectId(50)));
}

#[test]
fn frozen_velocity_uses_world_seconds_on_every_axis() {
    use crate::game_logic::{KindOf, LocomotorAppearance, Team, ThingTemplate};
    use glam::Vec3;
    let mut logic = crate::game_logic::GameLogic::new();
    let mut template = ThingTemplate::new("VelocityProbe");
    template.add_kind_of(KindOf::Infantry).set_health(100.);
    logic.definitions.templates.insert("VelocityProbe".into(), template);
    let id = logic.create_object("VelocityProbe", Team::USA, Vec3::ZERO).unwrap();
    let obj = logic.host_object_mut(id).unwrap();
    obj.motion.locomotor.loco_appearance = LocomotorAppearance::LegsTwo;
    obj.movement.velocity = Vec3::new(3., 60., 4.);
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let row = frame.objects.iter().find(|o| o.id == id).unwrap();
    assert_eq!(row.motion.velocity, Vec3::new(3., 60., 4.));
    assert_eq!(super::super::super::build::draw_speed_squared(row.motion.velocity), 3625.);
}
