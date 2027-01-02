//! What a click may hit: the object predicates and the picking ray over them.

use super::*;
use crate::game_logic::{GameLogic, KindOf, ObjectId, Player, Team, ThingTemplate};
use crate::pick_ray::pick_object_id_along_camera_ray;
use glam::Vec3;

fn add_template(logic: &mut GameLogic, name: &str, kinds: &[KindOf]) {
    let mut template = ThingTemplate::new(name);
    template.set_health(100.0);
    for kind in kinds {
        template.add_kind_of(*kind);
    }
    logic.definitions.templates.insert(name.into(), template);
}

const SOLDIER: &[KindOf] = &[KindOf::Infantry, KindOf::Selectable, KindOf::Attackable];

fn one_soldier() -> (PresentationFrame, ObjectId) {
    let mut logic = GameLogic::new();
    add_template(&mut logic, "Ranger", SOLDIER);
    let id = logic.create_object("Ranger", Team::USA, Vec3::ZERO).unwrap();
    (PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap(), id)
}

/// Click at `target` from a camera above and behind it.
fn pick(frame: &PresentationFrame, target: Vec3) -> Option<ObjectId> {
    let camera = target + Vec3::new(0.0, 40.0, 40.0);
    pick_object_id_along_camera_ray(frame, camera, target, Some(Team::USA), false)
}

fn row(frame: &mut PresentationFrame, id: ObjectId) -> &mut RenderableObject {
    frame.objects.iter_mut().find(|object| object.id == id).unwrap()
}

/// C++ Object.cpp:3001-3020 has no check for disabled units.
#[test]
fn a_disabled_unit_stays_selectable() {
    let (mut frame, id) = one_soldier();
    let unit = row(&mut frame, id);
    unit.disables.disabled = true;
    unit.disables.emp = true;
    assert!(unit.is_selectable());
    assert_eq!(pick(&frame, Vec3::ZERO), Some(id));
}

#[test]
fn an_unattackable_unit_is_no_weapon_target() {
    let (mut frame, id) = one_soldier();
    let unit = row(&mut frame, id);
    assert!(unit.is_attackable());
    unit.selection.unattackable = true;
    assert!(!unit.is_attackable());
}

/// C++ SelectionXlat.cpp:113-116 and Object.cpp:3011.
#[test]
fn only_an_always_selectable_object_is_picked_when_dead() {
    let (mut frame, id) = one_soldier();
    let unit = row(&mut frame, id);
    unit.destroyed = true;
    assert!(!unit.is_selectable() && unit.is_dead_to_picks());
    assert_eq!(pick(&frame, Vec3::ZERO), None);

    let mut logic = GameLogic::new();
    add_template(&mut logic, "UIBeacon", &[KindOf::AlwaysSelectable]);
    let id = logic.create_object("UIBeacon", Team::USA, Vec3::ZERO).unwrap();
    let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let beacon = row(&mut frame, id);
    beacon.destroyed = true;
    assert!(beacon.is_selectable() && !beacon.is_dead_to_picks());
    assert_eq!(pick(&frame, Vec3::ZERO), Some(id));
}

/// C++ SelectionXlat.cpp:181-189 and 679-693. Dragging a box takes local units only.
#[test]
fn a_click_selects_units_of_every_player() {
    let mut logic = GameLogic::new();
    for (id, team, name) in [(0, Team::USA, "USA"), (1, Team::China, "China"), (2, Team::GLA, "GLA")] {
        let mut player = Player::new(id, team, name, id == 0);
        if id < 2 {
            player.alliance_team = 7;
        }
        logic.add_player(player);
    }
    add_template(&mut logic, "Soldier", SOLDIER);
    let at = |index: u32| Vec3::X * 40.0 * index as f32;
    let mut expected: Vec<_> = (0..3)
        .map(|player| logic.create_object_for_player("Soldier", player, at(player)).unwrap())
        .collect();
    expected.push(logic.create_object("Soldier", Team::Neutral, at(3)).unwrap());
    let frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    for (index, id) in expected.into_iter().enumerate() {
        assert_eq!(pick(&frame, at(index as u32)), Some(id));
    }
}

/// C++ SelectionInfo.cpp:352-371.
#[test]
fn a_hidden_enemy_is_picked_once_it_is_detected() {
    let mut logic = GameLogic::new();
    logic.add_player(Player::new(0, Team::USA, "USA", true));
    logic.add_player(Player::new(1, Team::GLA, "GLA", false));
    add_template(&mut logic, "Soldier", SOLDIER);
    let far = Vec3::X * 80.0;
    let own = logic.create_object_for_player("Soldier", 0, Vec3::ZERO).unwrap();
    let enemy = logic.create_object_for_player("Soldier", 1, far).unwrap();
    for id in [own, enemy] {
        let unit = logic.host_object_mut(id).unwrap();
        unit.status.stealthed = true;
        unit.status.detected = false;
    }
    let hidden = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!((pick(&hidden, Vec3::ZERO), pick(&hidden, far)), (Some(own), None));

    logic.host_object_mut(enemy).unwrap().status.detected = true;
    let detected = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    assert_eq!(pick(&detected, far), Some(enemy));
}
