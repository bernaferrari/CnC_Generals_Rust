use super::*;

use crate::game_logic::{Player, Team, ThingTemplate};
use crate::save_load::SnapshotBuilder;
use glam::Vec3;

fn world() -> GameLogic {
    let mut world = GameLogic::new();
    world.add_player(Player::new(0, Team::USA, "OrderOwner", true));
    let mut template = ThingTemplate::new("SavedListUnit");
    template.set_health(100.0);
    world.definitions.templates.insert(template.name.clone(), template);
    for id in [700, 9, 300] {
        world.set_next_object_id_for_restore(ObjectId(id));
        world
            .create_object_for_player("SavedListUnit", 0, Vec3::ZERO)
            .unwrap();
    }
    world
}

#[test]
fn sparse_module_rows_follow_id_order_without_reordering_the_world() {
    use crate::game_logic::buildings::{BuildingData, BuildingType};

    let mut source = world();
    for id in [300, 9] {
        let object = source.host_object_mut(ObjectId(id)).unwrap();
        object.set_status_booby_trapped(true);
        object.armament.bonuses.battle_plan_bombardment = true;
        object.aircraft.jet_ai.return_to_base_frame = id;
        object.install_chinook_transport();
        let mut building = BuildingData::new(BuildingType::Bunker);
        building.garrison_points_initialized = true;
        object.work.building_data = Some(Box::new(building));
    }
    let snapshot = SnapshotBuilder::new()
        .create_world_snapshot(&source)
        .unwrap();
    let rows = snapshot.lifecycle_records;
    assert_eq!(
        rows.object_order,
        [ObjectId(300), ObjectId(9), ObjectId(700)]
    );
    assert_eq!(rows.booby_traps.unwrap().trapped_ids, [9, 300]);
    let bonuses = rows.battle_plans.unwrap().object_bonuses;
    assert!(bonuses.iter().map(|r| r.object_id.0).eq([9, 300]));
    let firepoints = rows.garrison_firepoint.unwrap();
    assert!(firepoints.iter().map(|r| r.object_id.0).eq([9, 300]));
    let chinooks = rows.chinook_ai.unwrap().objects;
    assert!(chinooks.iter().map(|r| r.object_id).eq([9, 300]));
    let jets = rows.jet_ai.unwrap().objects;
    assert!(
        jets.iter()
            .map(|r| (r.object_id, r.jet_ai.return_to_base_frame))
            .eq([(9, 9), (300, 300)])
    );
}

#[test]
fn a_loaded_game_visits_its_objects_in_the_saved_order() {
    let source = world();
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    assert_eq!(
        source.objects.ordered_ids(),
        &[ObjectId(300), ObjectId(9), ObjectId(700)]
    );
    let mut restored = GameLogic::new();
    restored.add_player(Player::new(0, Team::USA, "OrderOwner", true));
    restored.definitions.templates = source.definitions.templates.clone();
    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .unwrap();
    assert_eq!(restored.objects.ordered_ids(), source.objects.ordered_ids());
    restored.set_next_object_id_for_restore(ObjectId(80));
    restored
        .create_object_for_player("SavedListUnit", 0, Vec3::ZERO)
        .unwrap();
    assert_eq!(restored.objects.ordered_ids()[0], ObjectId(80));
    assert_eq!(source.objects.ordered_ids()[0], ObjectId(300));
}

#[test]
fn snapshot_rewinds_object_cursor_to_max_live_id_after_load() {
    let mut source = world();
    source.set_next_object_id_for_restore(ObjectId(1000));
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    assert_eq!(snapshot.next_object_id, 1000);
    let bytes = snapshot.to_bytes().unwrap();
    let decoded = super::super::WorldSnapshot::from_bytes(&bytes).unwrap();
    let mut restored = GameLogic::new();
    restored.add_player(Player::new(0, Team::USA, "OrderOwner", true));
    restored.definitions.templates = source.definitions.templates.clone();
    builder.restore_from_snapshot(&decoded, &mut restored).unwrap();
    assert_eq!(restored.next_object_id_for_snapshot(), ObjectId(701));
    let id = restored.create_object_for_player("SavedListUnit", 0, Vec3::ZERO).unwrap();
    assert_eq!(id, ObjectId(701));
}

#[test]
fn a_loaded_team_keeps_its_member_order_even_after_a_member_rejoined() {
    let source = world();
    let team_id = source.host_default_team_id(0).expect("source Team");
    let source_team = source
        .team_factory
        .lock()
        .unwrap()
        .instances()
        .find_by_id(team_id)
        .unwrap();
    {
        let mut team = source_team.write().unwrap();
        // Leaving and rejoining changes the team's order independently of
        // the world's object list.
        team.remove_member(9);
        team.add_member(9);
        assert_eq!(team.get_members(), &[9, 300, 700]);
    }
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let bytes = generals_save::codec::encode(&snapshot).unwrap();
    let decoded = super::super::decode_bincode_world_snapshot(&bytes).unwrap();
    let mut restored = GameLogic::new();
    restored.add_player(Player::new(0, Team::USA, "OrderOwner", true));
    restored.definitions.templates = source.definitions.templates.clone();
    builder.restore_from_snapshot(&decoded, &mut restored).unwrap();

    let restored_team = restored
        .team_factory
        .lock()
        .unwrap()
        .instances()
        .find_by_id(team_id)
        .unwrap();
    assert_eq!(restored_team.read().unwrap().get_members(), &[9, 300, 700]);
    assert_eq!(source_team.read().unwrap().get_members(), &[9, 300, 700]);
}

#[test]
fn invalid_typed_team_members_leave_receiving_roster_unchanged() {
    let builder = SnapshotBuilder::new();
    let source = world();
    let mut receiving = world();
    receiving.set_current_frame(713);
    let team_id = receiving.host_default_team_id(0).unwrap();
    let team = receiving
        .team_factory
        .lock()
        .unwrap()
        .instances()
        .find_by_id(team_id)
        .unwrap();
    let before = team.read().unwrap().get_members().to_vec();

    for invalid_member in [444, before[1]] {
        let mut invalid = builder.create_world_snapshot(&source).unwrap();
        let roster = invalid
            .player_team
            .teams
            .as_mut()
            .unwrap()
            .teams
            .iter_mut()
            .find(|team| team.team_id == team_id)
            .unwrap();
        roster.members[0] = invalid_member;

        let error = builder
            .restore_from_snapshot(&invalid, &mut receiving)
            .unwrap_err();
        assert!(error.to_string().contains("Invalid or duplicate saved member"));
        assert_eq!(receiving.timing.frame, 713);
        assert_eq!(team.read().unwrap().get_members(), before);
    }
}

#[test]
fn typed_order_requires_exact_roster_coverage() {
    let world = world();
    let snapshot = SnapshotBuilder::new().create_world_snapshot(&world).unwrap();
    for ids in [
        vec![700, 9],
        vec![700, 9, 9],
        vec![700, 9, 0],
        vec![700, 9, 444],
    ] {
        let ids: Vec<_> = ids.into_iter().map(ObjectId).collect();
        assert!(validate(&ids, &snapshot.objects).is_err());
    }
    let ids = [ObjectId(300), ObjectId(9), ObjectId(700)];
    validate(&ids, &snapshot.objects).unwrap();
}

#[test]
fn invalid_order_is_rejected_before_mutating_receiving_world() {
    let source = world();
    let builder = SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&source).unwrap();
    snapshot.lifecycle_records.object_order.clear();
    assert!(snapshot.to_bytes().is_err());
    let bytes = generals_save::codec::encode(&snapshot).unwrap();
    let decode_error = super::super::decode_bincode_world_snapshot(&bytes).unwrap_err();
    assert!(decode_error.to_string().contains("Object list order"));
    let mut receiving = world();
    receiving.set_current_frame(713);
    let before = receiving.objects.ordered_ids().to_vec();
    assert!(
        builder
            .restore_from_snapshot(&snapshot, &mut receiving)
            .is_err()
    );
    assert_eq!(receiving.timing.frame, 713);
    assert_eq!(receiving.objects.ordered_ids(), before);
}
