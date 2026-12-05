//! Cross-domain admission uses the same saved Body kind as object reconstruction.
use super::*;

fn inactive() -> (GameLogic, ObjectId, ThingTemplate) {
    let (mut source, id) = owner("InactiveLocalFx");
    let mut template = source.templates["NativeReceiptOwner"].clone();
    template.body_kind = Some(crate::game_logic::thing::BodyKind::Inactive);
    template.set_health(0.);
    template.native_die_declarations = Some(
        crate::game_logic::native_die_definition::bind(&[BehaviorModuleDefinition {
            class_name: "FXListDie".into(),
            module_tag: Some("LocalFx".into()),
            attributes: HashMap::new(),
        }])
        .into_boxed_slice(),
    );
    source
        .templates
        .insert(template.name.clone(), template.clone());
    recreate_receipt_owner(&mut source, template.clone(), id);
    assert!(source.host_object(id).unwrap().is_inactive_body());
    assert!(source.host_object(id).unwrap().status.effectively_dead);
    assert!(!source.host_object(id).unwrap().status.on_die_started);
    template.body_kind = None; // Supported receiving legacy/fresh catalog admission.
    (source, id, template)
}
#[test]
fn native_die_saved_inactive_unset_receiving_body_restores_receipts() {
    let (source, id, template) = inactive();
    let builder = SnapshotBuilder::new();
    let snapshot = builder.create_world_snapshot(&source).unwrap();
    let mut receiving = GameLogic::new();
    receiving.templates.insert(template.name.clone(), template);
    builder
        .restore_from_snapshot(&snapshot, &mut receiving)
        .unwrap();
    let restored = receiving.host_object(id).unwrap();
    assert!(restored.is_inactive_body());
    assert!(restored.status.effectively_dead);
    assert!(!restored.status.on_die_started);
    assert!(restored.native_die_runtime.completed.is_empty());
}
#[test]
fn native_die_saved_inactive_unset_receiving_body_rejects_forged_fx_before_mutation() {
    let (source, id, template) = inactive();
    let builder = SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&source).unwrap();
    let receipt = &mut snapshot.lifecycle_records.native_die.records[0];
    assert_eq!(receipt.object_id, id.0);
    receipt.completed.insert(0);
    let mut receiving = GameLogic::new();
    receiving.templates.insert(template.name.clone(), template);
    receiving.set_current_frame(779);
    let error = builder
        .restore_from_snapshot(&snapshot, &mut receiving)
        .unwrap_err();
    assert!(error.to_string().contains("live unstarted Body"));
    assert_eq!(receiving.get_current_frame(), 779);
    assert!(receiving.host_objects().registered_is_empty());
    // Explicitly incompatible receiving Body metadata must reject the Object record.
    receiving
        .templates
        .get_mut("NativeReceiptOwner")
        .unwrap()
        .body_kind = Some(crate::game_logic::thing::BodyKind::Active);
    let valid = builder.create_world_snapshot(&source).unwrap();
    assert!(
        builder
            .restore_from_snapshot(&valid, &mut receiving)
            .unwrap_err()
            .to_string()
            .contains("Body class differs from saved module")
    );
    assert_eq!(receiving.get_current_frame(), 779);
    assert!(receiving.host_objects().registered_is_empty());
}
