use super::*;

fn owned(ids: &[u32]) -> ControlGroupSave {
    ControlGroupSave {
        players: BTreeMap::from([(0, BTreeMap::from([(3, ids.to_vec())]))]),
    }
}

fn records(owned: &ControlGroupSave) -> LifecycleRecordSnapshots {
    LifecycleRecordSnapshots {
        hotkey_squads: Some(typed_control_groups_record(owned).unwrap()),
        ..Default::default()
    }
}

#[test]
fn owned_control_groups_interleaved_candidates_never_share_values() {
    let a = records(&owned(&[42, 43]));
    let b = records(&owned(&[42, 99]));
    assert_eq!(
        read_typed_control_groups(&a).unwrap().unwrap()[&0][&3],
        [42, 43]
    );
    assert_eq!(
        read_typed_control_groups(&b).unwrap().unwrap()[&0][&3],
        [42, 99]
    );
    assert!(
        read_typed_control_groups(&LifecycleRecordSnapshots::default())
            .unwrap()
            .is_none()
    );
}

#[test]
fn typed_squads_round_trip_every_player_and_explicit_empty_owner() {
    let owned = ControlGroupSave {
        players: BTreeMap::from([
            (0, BTreeMap::from([(3, vec![42, 43])])),
            (1, BTreeMap::new()),
        ]),
    };
    let bytes = generals_save::codec::encode(&records(&owned)).unwrap();
    let decoded = generals_save::codec::decode_exact(&bytes).unwrap();
    let parsed = read_typed_control_groups(&decoded).unwrap().unwrap();
    assert_eq!(parsed[&0][&3], [42, 43]);
    assert!(parsed[&1].is_empty());
}

#[test]
fn failed_typed_squad_candidate_leaves_valid_owner_intact() {
    let valid = records(&owned(&[42]));
    let mut failed = valid.clone();
    failed.hotkey_squads.as_mut().unwrap().players[0].squads.pop();
    assert!(read_typed_control_groups(&failed).is_err());
    assert_eq!(
        read_typed_control_groups(&valid).unwrap().unwrap()[&0][&3],
        [42]
    );

    let mut invalid_owner = owned(&[7]);
    invalid_owner
        .players
        .get_mut(&0)
        .unwrap()
        .insert(10, vec![8]);
    assert!(typed_control_groups_record(&invalid_owner).is_err());
}

#[test]
fn typed_control_groups_preserve_named_history() {
    let mut source = GameLogic::new();
    source.seed_named_tombstone_fixture("ValidHSQDUnitName");
    let mut snapshot = super::super::SnapshotBuilder::new()
        .create_world_snapshot(&source)
        .unwrap();
    assert!(
        read_typed_control_groups(&snapshot.lifecycle_records)
            .unwrap()
            .is_none()
    );
    snapshot.lifecycle_records.hotkey_squads =
        Some(typed_control_groups_record(&owned(&[42, 9001, 42])).unwrap());
    assert_eq!(
        read_typed_control_groups(&snapshot.lifecycle_records)
            .unwrap()
            .unwrap()[&0][&3],
        [42, 9001, 42]
    );
    snapshot.lifecycle_records.hotkey_squads =
        Some(typed_control_groups_record(&owned(&[99])).unwrap());
    let encoded = generals_save::codec::encode(&snapshot).unwrap();
    let decoded = super::super::decode_bincode_world_snapshot(&encoded).unwrap();
    let mut restored = GameLogic::new();
    super::super::SnapshotBuilder::new()
        .restore_from_snapshot(&decoded, &mut restored)
        .unwrap();
    assert_eq!(restored.scenario.scripting.named_script_cache, source.scenario.scripting.named_script_cache);
    assert_eq!(
        read_typed_control_groups(&decoded.lifecycle_records)
            .unwrap()
            .unwrap()[&0][&3],
        [99]
    );
}
