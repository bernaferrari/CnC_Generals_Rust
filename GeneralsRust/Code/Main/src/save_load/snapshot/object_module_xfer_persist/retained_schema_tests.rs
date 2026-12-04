//! Current OXFR schema controls, separate from the real kept-object save flow.
use super::*;
use crate::game_logic::{Team, ThingTemplate};
use glam::Vec3;

#[test]
fn keepobject_applies_explicit_false_rows_without_using_latch_or_dead_hp() {
    let mut source = GameLogic::new();
    source
        .templates
        .insert("RetainedFalse".into(), ThingTemplate::new("RetainedFalse"));
    let id = source
        .create_object("RetainedFalse", Team::USA, Vec3::ZERO)
        .unwrap();
    source.host_object_mut(id).unwrap().health.current = 0.0;
    let payload = capture(&source);
    assert_eq!(payload.retained_death.len(), 1);
    assert!(
        !payload.retained_death[0].effectively_dead && !payload.retained_death[0].keep_as_rubble
    );
    assert!(payload.retained_death[0].keep_object_die.is_none());
    let record = capture_record(&source).unwrap();
    let object = source.host_object_mut(id).unwrap();
    object.status.effectively_dead = true;
    object.status.keep_as_rubble = true;
    object.status.on_die_started = true;
    let module = object.keep_object_die.get_or_insert_with(Default::default);
    module.is_rubble = true;
    module.rubble_frame = 88;
    apply(&mut source, record).unwrap();
    let object = source.host_object(id).unwrap();
    assert!(!object.status.effectively_dead && !object.status.keep_as_rubble);
    assert!(!object.status.on_die_started);
    assert!(object.keep_object_die.is_none());
    assert_eq!(object.health.current, 0.0);
}

#[test]
fn radar_executed_payload_rejects_missing_contributor_rows() {
    let mut source = GameLogic::new();
    let mut template = ThingTemplate::new("MalformedRadarState");
    template.radar_upgrade_rules = Some(vec![crate::game_logic::host_radar::RadarUpgradeRules {
        triggered_by: vec!["Upgrade_Example".into()],
        conflicts_with: Vec::new(),
        removes_upgrades: Vec::new(),
        fx_list: None,
        requires_all: false,
        disable_proof: false,
        valid: true,
    }]);
    source.templates.insert(template.name.clone(), template);
    let id = source
        .create_object("MalformedRadarState", Team::Neutral, Vec3::ZERO)
        .unwrap();
    let mut payload = capture(&source);
    payload.radar.push(RadarPersist {
        object_id: id.0,
        executed: vec![true],
        contributors: Vec::new(),
        radar_extend_done_frame: 0,
        radar_extend_complete: false,
        radar_active: false,
    });
    assert!(matches!(
        apply(&mut source, payload),
        Err(SaveLoadError::Corrupted(_))
    ));
}


#[test]
fn incomplete_off_map_table_rejects_before_replacing_receiving_objects() {
    let mut world = GameLogic::new();
    let template = ThingTemplate::new("MapStateOwner");
    world.templates.insert(template.name.clone(), template);
    let id = world.create_object("MapStateOwner", Team::USA, Vec3::ZERO).unwrap();
    world.host_object_mut(id).unwrap().status.off_map = true;
    let builder = super::super::super::SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&world).unwrap();
    snapshot.lifecycle_records.object_module_xfer.off_map.clear();

    let error = builder.restore_from_snapshot(&snapshot, &mut world).unwrap_err();
    assert!(error.to_string().contains("OFF_MAP object roster"), "{error}");
    assert!(world.host_object(id).unwrap().status.off_map);
}
