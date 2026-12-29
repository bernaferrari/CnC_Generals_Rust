//! Object and RadarUpgrade restore controls.
use super::*;
use crate::game_logic::{Team, ThingTemplate};
use glam::Vec3;

#[test]
fn keepobject_restores_explicit_false_flags_without_inferring_from_dead_hp() {
    let mut source = GameLogic::new();
    source
        .definitions.templates
        .insert("RetainedFalse".into(), ThingTemplate::new("RetainedFalse"));
    let id = source
        .create_object("RetainedFalse", Team::USA, Vec3::ZERO)
        .unwrap();
    source.host_object_mut(id).unwrap().active_body_ledger.health.current = 0.0;
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let object = source.host_object_mut(id).unwrap();
    object.status.effectively_dead = true;
    object.status.death.keep_as_rubble = true;
    object.status.death.started = true;
    let module = object.life.death_effects.keep_object_die.get_or_insert_with(Default::default);
    module.is_rubble = true;
    module.rubble_frame = 88;
    // Verify the saved flags before the full world's Body post-process
    // recomputes effective death from HP.
    snapshot.objects[&id]
        .lifecycle
        .apply_death_and_private_status(object);
    let object = source.host_object(id).unwrap();
    assert!(!object.status.effectively_dead && !object.status.death.keep_as_rubble);
    assert!(!object.status.death.started);
    assert!(object.life.death_effects.keep_object_die.is_none());
    assert_eq!(object.active_body_ledger.health.current, 0.0);
}

#[test]
fn radar_executed_payload_rejects_missing_contributor_rows() {
    let mut source = GameLogic::new();
    let mut template = ThingTemplate::new("MalformedRadarState");
    template.vision.radar_upgrade_rules = Some(vec![crate::game_logic::host_radar::RadarUpgradeRules {
        triggered_by: vec!["Upgrade_Example".into()],
        conflicts_with: Vec::new(),
        removes_upgrades: Vec::new(),
        fx_list: None,
        requires_all: false,
        disable_proof: false,
        valid: true,
    }]);
    source.definitions.templates.insert(template.name.clone(), template);
    let id = source
        .create_object("MalformedRadarState", Team::Neutral, Vec3::ZERO)
        .unwrap();
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let mut payload = builder.create_world_snapshot(&source).unwrap();
    payload
        .objects
        .get_mut(&id)
        .unwrap()
        .lifecycle
        .upgrades
        .radar = Some(RadarUpgradeSnapshot {
        executed: vec![true],
        contributors: Vec::new(),
        extension: Default::default(),
    });
    assert!(matches!(
        builder.restore_from_snapshot(&payload, &mut source),
        Err(SaveLoadError::Corrupted(_))
    ));
}

#[test]
fn off_map_status_preserves_the_source_flag_at_identical_coordinates() {
    fn world() -> (GameLogic, ObjectId, ObjectId) {
        let mut world = GameLogic::new();
        let template = ThingTemplate::new("MapStateOwner");
        world.definitions.templates.insert(template.name.clone(), template);
        let first = world
            .create_object("MapStateOwner", Team::USA, Vec3::ZERO)
            .unwrap();
        let second = world
            .create_object("MapStateOwner", Team::USA, Vec3::ZERO)
            .unwrap();
        (world, first, second)
    }

    let (mut source, off, on) = world();
    let (mut receiver, receiver_off, receiver_on) = world();
    assert_eq!((off, on), (receiver_off, receiver_on));
    source.host_object_mut(off).unwrap().status.off_map = true;
    source.host_object_mut(on).unwrap().status.off_map = false;
    receiver.host_object_mut(off).unwrap().status.off_map = false;
    receiver.host_object_mut(on).unwrap().status.off_map = true;
    let builder = crate::save_load::snapshot::SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let bytes = generals_save::codec::encode(&snapshot).unwrap();
    let snapshot = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
    builder
        .restore_from_snapshot(&snapshot, &mut receiver)
        .unwrap();
    assert!(receiver.host_object(off).unwrap().status.off_map);
    assert!(!receiver.host_object(on).unwrap().status.off_map);
}
