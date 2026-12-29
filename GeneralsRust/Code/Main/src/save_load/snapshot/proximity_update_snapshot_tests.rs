use super::*;
use crate::game_logic::host_checkpoint_update::CheckpointDoorAnim;
use generals_sim::combat::countermeasures::{
    AircraftCountermeasures, PendingCountermeasureFlareSpawn,
};
use crate::game_logic::host_enemy_near::ENEMY_NEAR_MODEL_CONDITION;
use crate::game_logic::host_enum_table_residual::model_condition_bit_name_index;
use crate::game_logic::{Player, Team, ThingTemplate};
use glam::Vec3;

#[test]
fn snapshot_round_trips_flare_gate_and_wall_latch() {
    let mut source = GameLogic::new();
    source.definitions.templates.insert(
        "AmericaJetRaptor".to_string(),
        ThingTemplate::new("AmericaJetRaptor"),
    );
    source.definitions.templates.insert(
        "AmericaCheckpoint".to_string(),
        ThingTemplate::new("AmericaCheckpoint"),
    );
    source.definitions.templates.insert(
        "AmericaWallSegment".to_string(),
        ThingTemplate::new("AmericaWallSegment"),
    );
    source.add_player(Player::new(0, Team::USA, "USA", true));

    let raptor = source
        .create_object("AmericaJetRaptor", Team::USA, Vec3::new(0.0, 20.0, 0.0))
        .expect("raptor");
    let gate = source
        .create_object("AmericaCheckpoint", Team::USA, Vec3::new(40.0, 0.0, 0.0))
        .expect("gate");
    let wall = source
        .create_object("AmericaWallSegment", Team::USA, Vec3::new(80.0, 0.0, 0.0))
        .expect("wall");

    let mut cm = AircraftCountermeasures::full_load();
    cm.available = 12;
    cm.active = 4;
    cm.incoming_missiles = 3;
    cm.diverted_missiles = 2;
    cm.volleys_fired = 2;
    cm.reaction_frame = 44;
    cm.reaction_armed = true;
    cm.next_volley_frame = 74;
    cm.flare_ids = vec![ObjectId(501), ObjectId(502), ObjectId(503), ObjectId(504)];
    source.special_ops.countermeasures.restore_state(raptor, cm);
    source
        .special_ops.countermeasures
        .restore_pending_flare_spawns(vec![PendingCountermeasureFlareSpawn {
            aircraft_id: raptor,
            frame: 40,
            volley_index: 1,
        }]);

    {
        let data = source
            .host_objects_mut()
            .proximity_updates_mut(gate)
            .unwrap()
            .checkpoint
            .as_mut()
            .unwrap();
        data.ally_near = true;
        data.scan_delay = 17;
        data.open = true;
        data.door_anim = CheckpointDoorAnim::Opening;
        data.path_radius = 3.5;
        source
            .host_object_mut(gate)
            .unwrap()
            .set_checkpoint_door_anim(CheckpointDoorAnim::Opening);
    }
    {
        let data = source
            .host_objects_mut()
            .proximity_updates_mut(wall)
            .unwrap()
            .enemy_near
            .as_mut()
            .unwrap();
        data.enemy_near = true;
        data.model_enemy_near = true;
        data.scan_delay = 11;
        source
            .host_object_mut(wall)
            .unwrap()
            .set_enemy_near_model_condition(true);
    }

    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&source).expect("snapshot");
    assert!(
        snapshot.objects[&gate]
            .lifecycle
            .proximity_updates
            .as_ref()
            .unwrap()
            .checkpoint
            .is_some()
    );
    assert!(
        snapshot.objects[&wall]
            .lifecycle
            .proximity_updates
            .as_ref()
            .unwrap()
            .enemy_near
            .is_some()
    );

    let mut restored = GameLogic::new();
    restored.add_player(Player::new(0, Team::USA, "USA", true));
    restored.definitions.templates = source.definitions.templates.clone();

    let other_aircraft = ObjectId(700);
    restored.special_ops.countermeasures.ensure(other_aircraft).available = 6;
    let saved_gate = snapshot.objects.get_mut(&gate).expect("gate snapshot");
    let checkpoint = saved_gate
        .lifecycle
        .proximity_updates
        .as_mut()
        .unwrap()
        .checkpoint
        .as_mut()
        .expect("gate latch");
    checkpoint.path_radius = f32::NAN;
    assert!(
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .is_err()
    );
    assert_eq!(
        restored
            .special_ops.countermeasures
            .get(other_aircraft)
            .expect("existing flares")
            .available,
        6
    );
    snapshot
        .objects
        .get_mut(&gate)
        .expect("gate snapshot")
        .lifecycle
        .proximity_updates
        .as_mut()
        .unwrap()
        .checkpoint
        .as_mut()
        .expect("gate latch")
        .path_radius = 3.5;

    builder
        .restore_from_snapshot(&snapshot, &mut restored)
        .expect("restore");

    assert!(restored.special_ops.countermeasures.get(other_aircraft).is_none());
    let loaded_cm = restored
        .special_ops.countermeasures
        .get(raptor)
        .expect("restored flare registry");
    assert_eq!(loaded_cm.available, 12);
    assert_eq!(loaded_cm.active, 4);
    assert_eq!(loaded_cm.incoming_missiles, 3);
    assert_eq!(loaded_cm.diverted_missiles, 2);
    assert_eq!(loaded_cm.volleys_fired, 2);
    assert_eq!(loaded_cm.reaction_frame, 44);
    assert!(loaded_cm.reaction_armed);
    assert_eq!(loaded_cm.next_volley_frame, 74);
    assert_eq!(
        loaded_cm.flare_ids,
        vec![ObjectId(501), ObjectId(502), ObjectId(503), ObjectId(504)]
    );
    let pending = restored.special_ops.countermeasures.pending_flare_spawns();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].aircraft_id, raptor);
    assert_eq!(pending[0].frame, 40);
    assert_eq!(pending[0].volley_index, 1);
    // Post-load ensure must not rebuild a full 20-flare load.
    assert_eq!(restored.special_ops.countermeasures.ensure(raptor).available, 12);

    let loaded_gate = restored.host_object(gate).expect("restored gate");
    let cp = restored
        .host_objects()
        .proximity_updates(gate)
        .unwrap()
        .checkpoint
        .as_ref()
        .expect("checkpoint latch");
    assert!(!cp.enemy_near);
    assert!(cp.ally_near);
    assert_eq!(cp.scan_delay, 17);
    assert!(cp.open, "open gate must not snap shut after load");
    assert_eq!(cp.door_anim, CheckpointDoorAnim::Opening);
    assert!((cp.path_radius - 3.5).abs() < f32::EPSILON);
    if let Some(bit) = model_condition_bit_name_index("DOOR_1_OPENING") {
        assert_ne!(
            loaded_gate.model_condition_bits & (1u128 << bit),
            0,
            "open gate must keep DOOR_1_OPENING"
        );
    }

    let loaded_wall = restored.host_object(wall).expect("restored wall");
    let en = restored
        .host_objects()
        .proximity_updates(wall)
        .unwrap()
        .enemy_near
        .as_ref()
        .expect("enemy-near latch");
    assert!(en.enemy_near);
    assert!(en.model_enemy_near);
    assert_eq!(en.scan_delay, 11);
    if let Some(bit) = model_condition_bit_name_index(ENEMY_NEAR_MODEL_CONDITION) {
        assert_ne!(
            loaded_wall.model_condition_bits & (1u128 << bit),
            0,
            "wall must keep ENEMYNEAR pose after load"
        );
    }
}
