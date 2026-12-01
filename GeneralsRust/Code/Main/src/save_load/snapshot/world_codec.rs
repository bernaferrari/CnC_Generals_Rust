//! Typed Rust world codec; validate the outer version before decoding the body.
use super::*;
use crate::save_load::{SaveLoadError, SaveLoadResult, Xfer, XferMode};
use serde::{Deserialize, Serialize};
// Decode through the actual bincode 2 adapter wire configuration. The local
// bincode_legacy Options setters do not enforce trailing-byte rejection.
fn decode_exact<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> SaveLoadResult<T> {
    let (value, consumed) =
        bincode::serde::decode_from_slice::<T, _>(bytes, bincode::config::legacy())
            .map_err(|error| SaveLoadError::Serialization(error.to_string()))?;
    if consumed != bytes.len() {
        return Err(SaveLoadError::Serialization(
            "Trailing bytes in current Rust snapshot payload".to_string(),
        ));
    }
    Ok(value)
}

pub(super) fn migrate_detached_world_snapshot(snapshot: &mut WorldSnapshot) -> SaveLoadResult<()> {
    // Detached capture tools can supply positional records. CPRJ marks the
    // full ordered record prefix. Other tags belong to individual sidecars.
    if snapshot.lifecycle_tail.starts_with(b"CPRJ") {
        if snapshot.lifecycle_records != Default::default() {
            return Err(SaveLoadError::Serialization(
                "duplicate legacy and typed lifecycle records".to_string(),
            ));
        }
        let (records, prefix_len) =
            super::lifecycle_records::LifecycleRecordSnapshots::from_legacy_bytes_at_frame(
                &snapshot.lifecycle_tail,
                snapshot.frame_number as u32,
            )?;
        snapshot.lifecycle_tail.drain(..prefix_len);
        snapshot.lifecycle_records = records;
    }
    super::lifecycle_footers::LifecycleFooterSnapshots::migrate_typed_from_legacy_tail(
        &mut snapshot.lifecycle_tail,
        &mut snapshot.lifecycle_footers,
    )?;
    validate_decoded_world_snapshot(snapshot)
}

pub(crate) fn validate_decoded_world_snapshot(snapshot: &WorldSnapshot) -> SaveLoadResult<()> {
    super::lifecycle_records::LifecycleRecords::from_typed(&snapshot.lifecycle_records)?;
    snapshot.lifecycle_footers.validate()?;
    snapshot
        .pending_combat
        .validate_launch_transforms()
        .map_err(SaveLoadError::Serialization)?;
    validate_world_path_links(snapshot)?;
    Ok(())
}

pub(crate) fn decode_bincode_world_snapshot(payload: &[u8]) -> SaveLoadResult<WorldSnapshot> {
    // Decode only the fixed-integer little-endian u32 envelope first. Reject
    // unsupported versions before interpreting the positional world body.
    let (version, _): (u32, usize) =
        bincode::serde::decode_from_slice(payload, bincode::config::legacy())
            .map_err(|error| SaveLoadError::Serialization(error.to_string()))?;
    validate_direct_world_snapshot_version(version)?;
    let snapshot: WorldSnapshot = decode_exact(payload)?;
    validate_decoded_world_snapshot(&snapshot)?;
    Ok(snapshot)
}

pub(super) fn xfer_pending_combat(
    xfer: &mut dyn Xfer,
    snapshot: &mut crate::game_logic::combat::PendingCombatSnapshot,
) -> SaveLoadResult<()> {
    #[derive(Serialize, Deserialize)]
    struct PendingCombatEnvelopeV2 {
        pending: Vec<u8>,
        team_ids: Vec<Option<u32>>,
        projectileless_weapon_details: Vec<(Option<[f32; 3]>, Option<bool>)>,
    }
    const TAG: &[u8; 4] = b"PCID";
    // V4 cuts over the positional pending payload to include exact optional
    // accepted launch transforms in both queued and delayed records.
    const VERSION: u32 = 4;
    let mut bytes = if xfer.get_mode() == XferMode::Load {
        Vec::new()
    } else {
        snapshot
            .validate_launch_transforms()
            .map_err(SaveLoadError::Serialization)?;
        let pending = bincode_legacy::serialize(snapshot)
            .map_err(|error| SaveLoadError::Serialization(error.to_string()))?;
        let envelope = PendingCombatEnvelopeV2 {
            pending,
            team_ids: snapshot.projectile_team_ids(),
            projectileless_weapon_details: snapshot.projectileless_weapon_details(),
        };
        let mut bytes = Vec::from(TAG.as_slice());
        bytes.extend_from_slice(&VERSION.to_le_bytes());
        bytes.extend_from_slice(
            &bincode_legacy::serialize(&envelope)
                .map_err(|error| SaveLoadError::Serialization(error.to_string()))?,
        );
        bytes
    };
    let mut length = u32::try_from(bytes.len()).map_err(|_| {
        SaveLoadError::Serialization("Pending combat snapshot exceeds u32 framing".to_string())
    })?;
    xfer.xfer_u32(&mut length)?;
    if xfer.get_mode() == XferMode::Load {
        // Read incrementally so a corrupt length cannot allocate gigabytes
        // before the reader detects EOF. No arbitrary save-size ceiling.
        let mut remaining = length as usize;
        while remaining != 0 {
            let mut block = vec![0; remaining.min(4096)];
            xfer.xfer_raw(&mut block)?;
            remaining -= block.len();
            bytes.extend_from_slice(&block);
        }
        let decoded = if bytes.starts_with(TAG) {
            if bytes.len() < 8 {
                return Err(SaveLoadError::Serialization(
                    "Unsupported pending projectile Team identity frame".to_string(),
                ));
            }
            let version = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
            let (encoded_pending, team_ids, weapon_details) = match version {
                VERSION => {
                    let envelope: PendingCombatEnvelopeV2 = decode_exact(&bytes[8..])?;
                    (
                        envelope.pending,
                        envelope.team_ids,
                        Some(envelope.projectileless_weapon_details),
                    )
                }
                _ => {
                    return Err(SaveLoadError::Serialization(
                        "Unsupported pending projectile Team identity frame".to_string(),
                    ));
                }
            };
            let mut pending: crate::game_logic::combat::PendingCombatSnapshot =
                decode_exact(&encoded_pending)?;
            pending
                .restore_projectile_team_ids(&team_ids)
                .map_err(SaveLoadError::Serialization)?;
            if let Some(details) = weapon_details {
                pending
                    .restore_projectileless_weapon_details(&details)
                    .map_err(SaveLoadError::Serialization)?;
            }
            pending
        } else {
            return Err(SaveLoadError::Serialization(
                "Unsupported pending projectile frame".to_string(),
            ));
        };
        decoded
            .validate_launch_transforms()
            .map_err(SaveLoadError::Serialization)?;
        *snapshot = decoded;
    } else {
        xfer.xfer_raw(&mut bytes)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::combat::PendingCombatSnapshot;
    use crate::save_load::{XferLoad, XferSave};
    use std::io::Cursor;

    #[test]
    fn detached_legacy_prefix_lifts_once_and_drains_exactly() {
        let mut snapshot = WorldSnapshot::default();
        let typed = snapshot.lifecycle_records.clone();
        let footer_tail = snapshot.lifecycle_tail.clone();
        let mut detached = typed.to_legacy_bytes().unwrap();
        detached.extend_from_slice(&footer_tail);
        snapshot.lifecycle_records = Default::default();
        snapshot.lifecycle_tail = detached;

        migrate_detached_world_snapshot(&mut snapshot).unwrap();

        assert_eq!(snapshot.lifecycle_records, typed);
        assert_eq!(snapshot.lifecycle_tail, footer_tail);
    }

    #[test]
    fn detached_restore_rejects_duplicate_lifecycle_records_after_copy() {
        let builder = SnapshotBuilder::new();
        let mut receiving = crate::game_logic::GameLogic::new();
        let mut snapshot = builder.create_world_snapshot(&receiving).unwrap();
        let detached = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
        assert!(detached.starts_with(b"CPRJ"));
        snapshot.lifecycle_tail = detached.clone();

        let error = builder
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();

        assert!(
            error
                .to_string()
                .contains("duplicate legacy and typed lifecycle records"),
            "{error}"
        );
        assert_eq!(snapshot.lifecycle_tail, detached);
    }

    #[test]
    fn detached_legacy_body_kind_record_lifts_once_and_drains_exactly() {
        let mut snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&crate::game_logic::GameLogic::new())
            .unwrap();
        let typed = snapshot
            .lifecycle_records
            .body_kinds
            .clone()
            .expect("default typed BDKD record");
        let footer_tail = snapshot.lifecycle_tail.clone();
        let mut detached = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
        detached.extend_from_slice(&footer_tail);
        snapshot.lifecycle_records = Default::default();
        snapshot.lifecycle_tail = detached;

        migrate_detached_world_snapshot(&mut snapshot).unwrap();

        assert_eq!(
            snapshot.lifecycle_records.body_kinds.as_ref(),
            Some(&typed),
            "legacy BDKD bytes must lift into schema-69 typed rows"
        );
        assert_eq!(snapshot.lifecycle_tail, footer_tail);
    }

    #[test]
    fn duplicate_legacy_and_typed_body_kind_record_is_rejected_before_migration() {
        let mut snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&crate::game_logic::GameLogic::new())
            .unwrap();
        let typed = snapshot
            .lifecycle_records
            .body_kinds
            .clone()
            .expect("default typed BDKD record");
        snapshot
            .lifecycle_tail
            .splice(..0, snapshot.lifecycle_records.to_legacy_bytes().unwrap());

        let error = migrate_detached_world_snapshot(&mut snapshot).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("duplicate legacy and typed lifecycle records"),
            "{error}"
        );
    }

    #[test]
    fn detached_legacy_object_order_record_lifts_once_and_drains_exactly() {
        let mut snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&crate::game_logic::GameLogic::new())
            .unwrap();
        let typed = snapshot
            .lifecycle_records
            .object_order
            .clone()
            .expect("typed OLST record");
        let footer_tail = snapshot.lifecycle_tail.clone();
        let mut detached = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
        detached.extend_from_slice(&footer_tail);
        snapshot.lifecycle_records = Default::default();
        snapshot.lifecycle_tail = detached;

        migrate_detached_world_snapshot(&mut snapshot).unwrap();

        assert_eq!(
            snapshot.lifecycle_records.object_order.as_ref(),
            Some(&typed),
            "legacy OLST bytes must lift into schema-69 typed object IDs"
        );
        assert_eq!(snapshot.lifecycle_tail, footer_tail);
    }

    #[test]
    fn duplicate_legacy_and_typed_object_order_record_is_rejected_before_migration() {
        let mut snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&crate::game_logic::GameLogic::new())
            .unwrap();
        let typed = snapshot
            .lifecycle_records
            .object_order
            .clone()
            .expect("typed OLST record");
        snapshot
            .lifecycle_tail
            .splice(..0, snapshot.lifecycle_records.to_legacy_bytes().unwrap());

        let error = migrate_detached_world_snapshot(&mut snapshot).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("duplicate legacy and typed lifecycle records"),
            "{error}"
        );
    }

    #[test]
    fn detached_legacy_object_layer_record_lifts_once_and_drains_exactly() {
        let mut snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&crate::game_logic::GameLogic::new())
            .unwrap();
        let typed = snapshot
            .lifecycle_records
            .object_layers
            .clone()
            .expect("typed OLYR record");
        let footer_tail = snapshot.lifecycle_tail.clone();
        let mut detached = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
        detached.extend_from_slice(&footer_tail);
        snapshot.lifecycle_records = Default::default();
        snapshot.lifecycle_tail = detached;

        migrate_detached_world_snapshot(&mut snapshot).unwrap();

        assert_eq!(
            snapshot.lifecycle_records.object_layers.as_ref(),
            Some(&typed),
            "legacy OLYR bytes must lift into schema-70 typed rows"
        );
        assert_eq!(snapshot.lifecycle_tail, footer_tail);
    }

    #[test]
    fn duplicate_legacy_and_typed_object_layer_record_is_rejected_before_migration() {
        let mut snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&crate::game_logic::GameLogic::new())
            .unwrap();
        snapshot
            .lifecycle_tail
            .splice(..0, snapshot.lifecycle_records.to_legacy_bytes().unwrap());

        let error = migrate_detached_world_snapshot(&mut snapshot).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("duplicate legacy and typed lifecycle records"),
            "{error}"
        );
    }

    #[test]
    fn detached_legacy_geometry_shape_record_lifts_once_and_drains_exactly() {
        let mut snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&crate::game_logic::GameLogic::new())
            .unwrap();
        let typed = snapshot
            .lifecycle_records
            .geometry_shapes
            .clone()
            .expect("typed GMSH record");
        let footer_tail = snapshot.lifecycle_tail.clone();
        let mut detached = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
        detached.extend_from_slice(&footer_tail);
        snapshot.lifecycle_records = Default::default();
        snapshot.lifecycle_tail = detached;
        migrate_detached_world_snapshot(&mut snapshot).unwrap();
        assert_eq!(
            snapshot.lifecycle_records.geometry_shapes.as_ref(),
            Some(&typed),
            "legacy GMSH bytes must lift into schema-70 typed rows"
        );
        assert_eq!(snapshot.lifecycle_tail, footer_tail);
    }

    #[test]
    fn duplicate_legacy_and_typed_geometry_shape_record_is_rejected_before_migration() {
        let mut snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&crate::game_logic::GameLogic::new())
            .unwrap();
        snapshot
            .lifecycle_tail
            .splice(..0, snapshot.lifecycle_records.to_legacy_bytes().unwrap());
        let error = migrate_detached_world_snapshot(&mut snapshot).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("duplicate legacy and typed lifecycle records"),
            "{error}"
        );
    }

    #[test]
    fn detached_legacy_repair_dock_record_lifts_once_and_drains_exactly() {
        let mut snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&crate::game_logic::GameLogic::new())
            .unwrap();
        let typed = snapshot
            .lifecycle_records
            .repair_dock
            .clone()
            .expect("typed RDCK record");
        let footer_tail = snapshot.lifecycle_tail.clone();
        let mut detached = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
        detached.extend_from_slice(&footer_tail);
        snapshot.lifecycle_records = Default::default();
        snapshot.lifecycle_tail = detached;
        migrate_detached_world_snapshot(&mut snapshot).unwrap();
        assert_eq!(
            snapshot.lifecycle_records.repair_dock.as_ref(),
            Some(&typed),
            "legacy RDCK bytes must lift into schema-70 typed rows"
        );
        assert_eq!(snapshot.lifecycle_tail, footer_tail);
    }

    #[test]
    fn duplicate_legacy_and_typed_repair_dock_record_is_rejected_before_migration() {
        let mut snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&crate::game_logic::GameLogic::new())
            .unwrap();
        snapshot
            .lifecycle_tail
            .splice(..0, snapshot.lifecycle_records.to_legacy_bytes().unwrap());
        let error = migrate_detached_world_snapshot(&mut snapshot).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("duplicate legacy and typed lifecycle records"),
            "{error}"
        );
    }

    #[test]
    fn detached_legacy_transport_exit_record_lifts_once_and_drains_exactly() {
        let mut source = crate::game_logic::GameLogic::new();
        source.templates.insert(
            "TransportExit".into(),
            crate::game_logic::ThingTemplate::new("TransportExit"),
        );
        let id = source
            .create_object(
                "TransportExit",
                crate::game_logic::Team::USA,
                glam::Vec3::ZERO,
            )
            .unwrap();
        source.host_object_mut(id).unwrap().frame_exit_not_busy = 88;
        let mut snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap();
        let typed = snapshot
            .lifecycle_records
            .transport_exit
            .clone()
            .expect("typed TXEB record");
        let footer_tail = snapshot.lifecycle_tail.clone();
        let mut detached = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
        detached.extend_from_slice(&footer_tail);
        snapshot.lifecycle_records = Default::default();
        snapshot.lifecycle_tail = detached;
        migrate_detached_world_snapshot(&mut snapshot).unwrap();
        assert_eq!(
            snapshot.lifecycle_records.transport_exit.as_ref(),
            Some(&typed),
            "legacy TXEB bytes must lift into schema-71 typed rows"
        );
        assert_eq!(snapshot.lifecycle_tail, footer_tail);
    }

    #[test]
    fn duplicate_legacy_and_typed_transport_exit_record_is_rejected_before_migration() {
        let mut source = crate::game_logic::GameLogic::new();
        source.templates.insert(
            "TransportExit".into(),
            crate::game_logic::ThingTemplate::new("TransportExit"),
        );
        let id = source
            .create_object(
                "TransportExit",
                crate::game_logic::Team::USA,
                glam::Vec3::ZERO,
            )
            .unwrap();
        source.host_object_mut(id).unwrap().frame_exit_not_busy = 88;
        let mut snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap();
        snapshot
            .lifecycle_tail
            .splice(..0, snapshot.lifecycle_records.to_legacy_bytes().unwrap());
        let error = migrate_detached_world_snapshot(&mut snapshot).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("duplicate legacy and typed lifecycle records"),
            "{error}"
        );
    }

    #[test]
    fn detached_legacy_weapon_leech_record_lifts_once_and_drains_exactly() {
        let mut source = crate::game_logic::GameLogic::new();
        source.templates.insert(
            "WeaponLeech".into(),
            crate::game_logic::ThingTemplate::new("WeaponLeech"),
        );
        let id = source
            .create_object(
                "WeaponLeech",
                crate::game_logic::Team::USA,
                glam::Vec3::ZERO,
            )
            .unwrap();
        source
            .host_object_mut(id)
            .unwrap()
            .leech_range_active_primary = true;
        let mut snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap();
        let typed = snapshot
            .lifecycle_records
            .weapon_leech
            .clone()
            .expect("typed WLCH record");
        let footer_tail = snapshot.lifecycle_tail.clone();
        let mut detached = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
        detached.extend_from_slice(&footer_tail);
        snapshot.lifecycle_records = Default::default();
        snapshot.lifecycle_tail = detached;
        migrate_detached_world_snapshot(&mut snapshot).unwrap();
        assert_eq!(
            snapshot.lifecycle_records.weapon_leech.as_ref(),
            Some(&typed),
            "legacy WLCH bytes must lift into schema-71 typed rows"
        );
        assert_eq!(snapshot.lifecycle_tail, footer_tail);
    }

    #[test]
    fn duplicate_legacy_and_typed_weapon_leech_record_is_rejected_before_migration() {
        let mut source = crate::game_logic::GameLogic::new();
        source.templates.insert(
            "WeaponLeech".into(),
            crate::game_logic::ThingTemplate::new("WeaponLeech"),
        );
        let id = source
            .create_object(
                "WeaponLeech",
                crate::game_logic::Team::USA,
                glam::Vec3::ZERO,
            )
            .unwrap();
        source
            .host_object_mut(id)
            .unwrap()
            .leech_range_active_primary = true;
        let mut snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap();
        snapshot
            .lifecycle_tail
            .splice(..0, snapshot.lifecycle_records.to_legacy_bytes().unwrap());
        let error = migrate_detached_world_snapshot(&mut snapshot).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("duplicate legacy and typed lifecycle records"),
            "{error}"
        );
    }

    #[test]
    fn detached_legacy_warehouse_crippling_record_lifts_once_and_drains_exactly() {
        let warehouse = crate::game_logic::ObjectId(7);
        let mut source = crate::game_logic::GameLogic::new();
        source.restore_warehouse_crippling_states(vec![(
            warehouse,
            crate::game_logic::host_supply_gather::WarehouseCripplingState {
                last_health: 200.0,
                healing_suppressed_until_frame: 100,
                next_healing_frame: 130,
            },
        )]);
        let mut snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap();
        let typed = snapshot
            .lifecycle_records
            .warehouse_crippling
            .clone()
            .expect("typed WHCR record");
        let footer_tail = snapshot.lifecycle_tail.clone();
        let mut detached = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
        detached.extend_from_slice(&footer_tail);
        snapshot.lifecycle_records = Default::default();
        snapshot.lifecycle_tail = detached;
        migrate_detached_world_snapshot(&mut snapshot).unwrap();
        assert_eq!(
            snapshot.lifecycle_records.warehouse_crippling.as_ref(),
            Some(&typed),
            "legacy WHCR bytes must lift into schema-72 typed rows"
        );
        assert_eq!(snapshot.lifecycle_tail, footer_tail);
    }

    #[test]
    fn duplicate_legacy_and_typed_warehouse_crippling_record_is_rejected_before_migration() {
        let warehouse = crate::game_logic::ObjectId(7);
        let mut source = crate::game_logic::GameLogic::new();
        source.restore_warehouse_crippling_states(vec![(
            warehouse,
            crate::game_logic::host_supply_gather::WarehouseCripplingState {
                last_health: 200.0,
                healing_suppressed_until_frame: 100,
                next_healing_frame: 130,
            },
        )]);
        let mut snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap();
        snapshot
            .lifecycle_tail
            .splice(..0, snapshot.lifecycle_records.to_legacy_bytes().unwrap());
        let error = migrate_detached_world_snapshot(&mut snapshot).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("duplicate legacy and typed lifecycle records"),
            "{error}"
        );
    }

    #[test]
    fn detached_legacy_cleanup_hazard_record_lifts_once_and_drains_exactly() {
        let mut source = crate::game_logic::GameLogic::new();
        source.cleanup_areas.set_cleanup_area_parameters(
            crate::game_logic::host_cleanup_area::HostCleanupAreaOrder {
                caster_id: crate::game_logic::ObjectId(7),
                player_id: 1,
                location: glam::Vec3::new(120.0, 0.0, 40.0),
                move_range: 300.0,
                next_shot_frame: 88,
            },
        );
        let mut snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap();
        let typed = snapshot.lifecycle_records.cleanup_hazard.clone().unwrap();
        let footer_tail = snapshot.lifecycle_tail.clone();
        let mut detached = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
        detached.extend_from_slice(&footer_tail);
        snapshot.lifecycle_records = Default::default();
        snapshot.lifecycle_tail = detached;
        migrate_detached_world_snapshot(&mut snapshot).unwrap();
        assert_eq!(
            snapshot.lifecycle_records.cleanup_hazard.as_ref(),
            Some(&typed)
        );
        assert_eq!(snapshot.lifecycle_tail, footer_tail);
    }

    #[test]
    fn duplicate_legacy_and_typed_cleanup_hazard_record_is_rejected_before_migration() {
        let mut source = crate::game_logic::GameLogic::new();
        source.cleanup_areas.set_cleanup_area_parameters(
            crate::game_logic::host_cleanup_area::HostCleanupAreaOrder {
                caster_id: crate::game_logic::ObjectId(7),
                player_id: 1,
                location: glam::Vec3::new(120.0, 0.0, 40.0),
                move_range: 300.0,
                next_shot_frame: 88,
            },
        );
        let mut snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap();
        snapshot
            .lifecycle_tail
            .splice(..0, snapshot.lifecycle_records.to_legacy_bytes().unwrap());
        let error = migrate_detached_world_snapshot(&mut snapshot).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("duplicate legacy and typed lifecycle records")
        );
    }

    fn typed_power_plant_rods_snapshot() -> WorldSnapshot {
        let mut source = crate::game_logic::GameLogic::new();
        source.templates.insert(
            "PowerPlantArchive".to_string(),
            crate::game_logic::ThingTemplate::new("PowerPlantArchive"),
        );
        let plant = source
            .create_object(
                "PowerPlantArchive",
                crate::game_logic::Team::USA,
                glam::Vec3::ZERO,
            )
            .unwrap();
        let object = source.host_object_mut(plant).unwrap();
        object.power_plant_rods_extended = true;
        object.power_plant_rods_done_frame = 120;
        crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap()
    }

    #[test]
    fn detached_legacy_power_plant_rods_record_lifts_once_and_drains_exactly() {
        let mut snapshot = typed_power_plant_rods_snapshot();
        let typed = snapshot
            .lifecycle_records
            .power_plant_rods
            .clone()
            .expect("typed PPRD record");
        let footer_tail = snapshot.lifecycle_tail.clone();
        let mut detached = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
        detached.extend_from_slice(&footer_tail);
        snapshot.lifecycle_records = Default::default();
        snapshot.lifecycle_tail = detached;
        migrate_detached_world_snapshot(&mut snapshot).unwrap();
        assert_eq!(
            snapshot.lifecycle_records.power_plant_rods.as_ref(),
            Some(&typed),
            "legacy PPRD bytes must lift into schema-73 typed rows"
        );
        assert_eq!(snapshot.lifecycle_tail, footer_tail);
    }

    #[test]
    fn duplicate_legacy_and_typed_power_plant_rods_record_is_rejected_before_migration() {
        let mut snapshot = typed_power_plant_rods_snapshot();
        snapshot
            .lifecycle_tail
            .splice(..0, snapshot.lifecycle_records.to_legacy_bytes().unwrap());
        let error = migrate_detached_world_snapshot(&mut snapshot).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("duplicate legacy and typed lifecycle records"),
            "{error}"
        );
    }

    fn typed_rebuild_hole_snapshot() -> WorldSnapshot {
        let mut source = crate::game_logic::GameLogic::new();
        source.templates.insert(
            "RebuildHoleArchive".to_string(),
            crate::game_logic::ThingTemplate::new("RebuildHoleArchive"),
        );
        let hole = source
            .create_object(
                "RebuildHoleArchive",
                crate::game_logic::Team::GLA,
                glam::Vec3::ZERO,
            )
            .unwrap();
        let object = source.host_object_mut(hole).unwrap();
        object.is_rebuild_hole = true;
        object.rebuild_template_name = Some("GLABarracks".to_string());
        object.rebuild_ready_frame = 780;
        object.rebuild_spawner_id = Some(crate::game_logic::ObjectId(11));
        crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap()
    }

    #[test]
    fn detached_legacy_rebuild_hole_record_lifts_once_and_drains_exactly() {
        let mut snapshot = typed_rebuild_hole_snapshot();
        let typed = snapshot
            .lifecycle_records
            .rebuild_holes
            .clone()
            .expect("typed RHBH record");
        let footer_tail = snapshot.lifecycle_tail.clone();
        let mut detached = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
        detached.extend_from_slice(&footer_tail);
        snapshot.lifecycle_records = Default::default();
        snapshot.lifecycle_tail = detached;
        migrate_detached_world_snapshot(&mut snapshot).unwrap();
        assert_eq!(
            snapshot.lifecycle_records.rebuild_holes.as_ref(),
            Some(&typed),
            "legacy RHBH bytes must lift into schema-73 typed rows"
        );
        assert_eq!(snapshot.lifecycle_tail, footer_tail);
    }

    #[test]
    fn duplicate_legacy_and_typed_rebuild_hole_record_is_rejected_before_migration() {
        let mut snapshot = typed_rebuild_hole_snapshot();
        snapshot
            .lifecycle_tail
            .splice(..0, snapshot.lifecycle_records.to_legacy_bytes().unwrap());
        let error = migrate_detached_world_snapshot(&mut snapshot).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("duplicate legacy and typed lifecycle records"),
            "{error}"
        );
    }

    fn typed_production_door_snapshot() -> WorldSnapshot {
        let mut source = crate::game_logic::GameLogic::new();
        source.templates.insert(
            "ProductionDoorArchive".to_string(),
            crate::game_logic::ThingTemplate::new("ProductionDoorArchive"),
        );
        let factory = source
            .create_object(
                "ProductionDoorArchive",
                crate::game_logic::Team::USA,
                glam::Vec3::ZERO,
            )
            .unwrap();
        let object = source.host_object_mut(factory).unwrap();
        object.production_door_phases = [1, 0, 0, 0];
        object.production_door_phase_end_frames = [140, 0, 0, 0];
        object.production_door_hold_open = true;
        object.construction_complete_clear_frame = 90;
        crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap()
    }

    #[test]
    fn detached_legacy_production_door_record_lifts_once_and_drains_exactly() {
        let mut snapshot = typed_production_door_snapshot();
        let typed = snapshot
            .lifecycle_records
            .production_doors
            .clone()
            .expect("typed PDRP record");
        let footer_tail = snapshot.lifecycle_tail.clone();
        let mut detached = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
        detached.extend_from_slice(&footer_tail);
        snapshot.lifecycle_records = Default::default();
        snapshot.lifecycle_tail = detached;
        migrate_detached_world_snapshot(&mut snapshot).unwrap();
        assert_eq!(
            snapshot.lifecycle_records.production_doors.as_ref(),
            Some(&typed),
            "legacy PDRP bytes must lift into schema-74 typed rows"
        );
        assert_eq!(snapshot.lifecycle_tail, footer_tail);
    }

    #[test]
    fn duplicate_legacy_and_typed_production_door_record_is_rejected_before_migration() {
        let mut snapshot = typed_production_door_snapshot();
        snapshot
            .lifecycle_tail
            .splice(..0, snapshot.lifecycle_records.to_legacy_bytes().unwrap());
        let error = migrate_detached_world_snapshot(&mut snapshot).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("duplicate legacy and typed lifecycle records"),
            "{error}"
        );
    }

    fn typed_stealth_detector_snapshot() -> WorldSnapshot {
        let mut source = crate::game_logic::GameLogic::new();
        source.templates.insert(
            "DetectorArchive".to_string(),
            crate::game_logic::ThingTemplate::new("DetectorArchive"),
        );
        let detector = source
            .create_object(
                "DetectorArchive",
                crate::game_logic::Team::USA,
                glam::Vec3::ZERO,
            )
            .unwrap();
        let object = source.host_object_mut(detector).unwrap();
        object.set_detector_state(true, 500.0, 15);
        object.next_detection_scan_frame = 42;
        crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap()
    }

    #[test]
    fn detached_legacy_stealth_detector_record_lifts_once_and_drains_exactly() {
        let mut snapshot = typed_stealth_detector_snapshot();
        let typed = snapshot
            .lifecycle_records
            .stealth_detector
            .clone()
            .expect("typed SDEN record");
        let footer_tail = snapshot.lifecycle_tail.clone();
        let mut detached = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
        detached.extend_from_slice(&footer_tail);
        snapshot.lifecycle_records = Default::default();
        snapshot.lifecycle_tail = detached;
        migrate_detached_world_snapshot(&mut snapshot).unwrap();
        assert_eq!(
            snapshot.lifecycle_records.stealth_detector.as_ref(),
            Some(&typed),
            "legacy SDEN bytes must lift into schema-74 typed rows"
        );
        assert_eq!(snapshot.lifecycle_tail, footer_tail);
    }

    #[test]
    fn duplicate_legacy_and_typed_stealth_detector_record_is_rejected_before_migration() {
        let mut snapshot = typed_stealth_detector_snapshot();
        snapshot
            .lifecycle_tail
            .splice(..0, snapshot.lifecycle_records.to_legacy_bytes().unwrap());
        let error = migrate_detached_world_snapshot(&mut snapshot).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("duplicate legacy and typed lifecycle records"),
            "{error}"
        );
    }

    fn typed_turret_aim_snapshot() -> WorldSnapshot {
        let mut source = crate::game_logic::GameLogic::new();
        source.templates.insert(
            "TurretArchive".to_string(),
            crate::game_logic::ThingTemplate::new("TurretArchive"),
        );
        let turret = source
            .create_object(
                "TurretArchive",
                crate::game_logic::Team::USA,
                glam::Vec3::ZERO,
            )
            .unwrap();
        let object = source.host_object_mut(turret).unwrap();
        object.turret_ai.turret_angle_deg = 45.0;
        object.turret_ai.turret_pitch_deg = 8.0;
        object.turret_ai.turret_substate = crate::game_logic::object::TurretSubState::Aim;
        object.turret_ai.turret_target_id = Some(crate::game_logic::ObjectId(9));
        crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap()
    }

    #[test]
    fn detached_legacy_turret_aim_record_lifts_once_and_drains_exactly() {
        let mut snapshot = typed_turret_aim_snapshot();
        let typed = snapshot
            .lifecycle_records
            .turret_aim
            .clone()
            .expect("typed TRAI record");
        let footer_tail = snapshot.lifecycle_tail.clone();
        let mut detached = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
        detached.extend_from_slice(&footer_tail);
        snapshot.lifecycle_records = Default::default();
        snapshot.lifecycle_tail = detached;
        migrate_detached_world_snapshot(&mut snapshot).unwrap();
        assert_eq!(
            snapshot.lifecycle_records.turret_aim.as_ref(),
            Some(&typed),
            "legacy TRAI bytes must lift into schema-75 typed rows"
        );
        assert_eq!(snapshot.lifecycle_tail, footer_tail);
    }

    #[test]
    fn duplicate_legacy_and_typed_turret_aim_record_is_rejected_before_migration() {
        let mut snapshot = typed_turret_aim_snapshot();
        snapshot
            .lifecycle_tail
            .splice(..0, snapshot.lifecycle_records.to_legacy_bytes().unwrap());
        let error = migrate_detached_world_snapshot(&mut snapshot).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("duplicate legacy and typed lifecycle records"),
            "{error}"
        );
    }

    fn typed_stealth_grant_snapshot() -> WorldSnapshot {
        let mut source = crate::game_logic::GameLogic::new();
        source.templates.insert(
            "GrantArchive".to_string(),
            crate::game_logic::ThingTemplate::new("GrantArchive"),
        );
        let grant = source
            .create_object(
                "GrantArchive",
                crate::game_logic::Team::GLA,
                glam::Vec3::ZERO,
            )
            .unwrap();
        source
            .host_object_mut(grant)
            .unwrap()
            .stealth_frames_granted = 42;
        crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap()
    }

    #[test]
    fn detached_legacy_stealth_grant_record_lifts_once_and_drains_exactly() {
        let mut snapshot = typed_stealth_grant_snapshot();
        let typed = snapshot
            .lifecycle_records
            .stealth_grant
            .clone()
            .expect("typed STLG record");
        let footer_tail = snapshot.lifecycle_tail.clone();
        let mut detached = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
        detached.extend_from_slice(&footer_tail);
        snapshot.lifecycle_records = Default::default();
        snapshot.lifecycle_tail = detached;
        migrate_detached_world_snapshot(&mut snapshot).unwrap();
        assert_eq!(
            snapshot.lifecycle_records.stealth_grant.as_ref(),
            Some(&typed),
            "legacy STLG bytes must lift into schema-75 typed rows"
        );
        assert_eq!(snapshot.lifecycle_tail, footer_tail);
    }

    #[test]
    fn duplicate_legacy_and_typed_stealth_grant_record_is_rejected_before_migration() {
        let mut snapshot = typed_stealth_grant_snapshot();
        snapshot
            .lifecycle_tail
            .splice(..0, snapshot.lifecycle_records.to_legacy_bytes().unwrap());
        let error = migrate_detached_world_snapshot(&mut snapshot).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("duplicate legacy and typed lifecycle records"),
            "{error}"
        );
    }

    fn typed_helix_napalm_snapshot() -> WorldSnapshot {
        let mut source = crate::game_logic::GameLogic::new();
        source.helix_napalm.record_drop_and_spawn_firestorm(
            crate::game_logic::ObjectId(7),
            crate::game_logic::Team::China,
            glam::Vec3::new(120.0, 0.0, 40.0),
            30,
            false,
            2,
            150.0,
        );
        crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap()
    }

    #[test]
    fn detached_legacy_helix_napalm_record_lifts_once_and_drains_exactly() {
        let mut snapshot = typed_helix_napalm_snapshot();
        let typed = snapshot
            .lifecycle_records
            .helix_napalm
            .clone()
            .expect("typed FSGM record");
        let footer_tail = snapshot.lifecycle_tail.clone();
        let mut detached = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
        detached.extend_from_slice(&footer_tail);
        snapshot.lifecycle_records = Default::default();
        snapshot.lifecycle_tail = detached;
        migrate_detached_world_snapshot(&mut snapshot).unwrap();
        assert_eq!(
            snapshot.lifecycle_records.helix_napalm.as_ref(),
            Some(&typed),
            "legacy FSGM bytes must lift into schema-80 typed rows"
        );
        assert_eq!(snapshot.lifecycle_tail, footer_tail);
    }

    #[test]
    fn duplicate_legacy_and_typed_helix_napalm_record_is_rejected_before_migration() {
        let mut snapshot = typed_helix_napalm_snapshot();
        snapshot
            .lifecycle_tail
            .splice(..0, snapshot.lifecycle_records.to_legacy_bytes().unwrap());
        let error = migrate_detached_world_snapshot(&mut snapshot).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("duplicate legacy and typed lifecycle records"),
            "{error}"
        );
    }

    fn typed_firewall_snapshot() -> WorldSnapshot {
        let mut source = crate::game_logic::GameLogic::new();
        source.fire_walls.activate(
            crate::game_logic::ObjectId(1),
            crate::game_logic::Team::China,
            glam::Vec3::ZERO,
            glam::Vec3::new(80.0, 0.0, 0.0),
            5,
            false,
        );
        crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap()
    }

    #[test]
    fn detached_legacy_firewall_record_lifts_once_and_drains_exactly() {
        let mut snapshot = typed_firewall_snapshot();
        let typed = snapshot
            .lifecycle_records
            .firewall
            .clone()
            .expect("typed FWAL record");
        let footer_tail = snapshot.lifecycle_tail.clone();
        let mut detached = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
        detached.extend_from_slice(&footer_tail);
        snapshot.lifecycle_records = Default::default();
        snapshot.lifecycle_tail = detached;
        migrate_detached_world_snapshot(&mut snapshot).unwrap();
        assert_eq!(
            snapshot.lifecycle_records.firewall.as_ref(),
            Some(&typed),
            "legacy FWAL bytes must lift into schema-79 typed rows"
        );
        assert_eq!(snapshot.lifecycle_tail, footer_tail);
    }

    #[test]
    fn duplicate_legacy_and_typed_firewall_record_is_rejected_before_migration() {
        let mut snapshot = typed_firewall_snapshot();
        snapshot
            .lifecycle_tail
            .splice(..0, snapshot.lifecycle_records.to_legacy_bytes().unwrap());
        let error = migrate_detached_world_snapshot(&mut snapshot).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("duplicate legacy and typed lifecycle records"),
            "{error}"
        );
    }

    fn typed_angry_mob_snapshot() -> WorldSnapshot {
        let mut source = crate::game_logic::GameLogic::new();
        source.angry_mobs.sync_mobs(
            &[(
                crate::game_logic::ObjectId(7),
                crate::game_logic::Team::GLA,
                glam::Vec3::new(40.0, 0.0, 12.0),
                1,
            )],
            30,
        );
        source.angry_mobs.active_mobs_mut()[0].next_tick_frame = 42;
        crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap()
    }

    #[test]
    fn detached_legacy_angry_mob_record_lifts_once_and_drains_exactly() {
        let mut snapshot = typed_angry_mob_snapshot();
        let typed = snapshot
            .lifecycle_records
            .angry_mob
            .clone()
            .expect("typed AMOB record");
        let footer_tail = snapshot.lifecycle_tail.clone();
        let mut detached = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
        detached.extend_from_slice(&footer_tail);
        snapshot.lifecycle_records = Default::default();
        snapshot.lifecycle_tail = detached;
        migrate_detached_world_snapshot(&mut snapshot).unwrap();
        assert_eq!(
            snapshot.lifecycle_records.angry_mob.as_ref(),
            Some(&typed),
            "legacy AMOB bytes must lift into schema-78 typed rows"
        );
        assert_eq!(snapshot.lifecycle_tail, footer_tail);
    }

    #[test]
    fn duplicate_legacy_and_typed_angry_mob_record_is_rejected_before_migration() {
        let mut snapshot = typed_angry_mob_snapshot();
        snapshot
            .lifecycle_tail
            .splice(..0, snapshot.lifecycle_records.to_legacy_bytes().unwrap());
        let error = migrate_detached_world_snapshot(&mut snapshot).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("duplicate legacy and typed lifecycle records"),
            "{error}"
        );
    }

    fn typed_inferno_fire_snapshot() -> WorldSnapshot {
        let mut source = crate::game_logic::GameLogic::new();
        source.inferno_fire_zones.spawn_zone(
            crate::game_logic::ObjectId(7),
            crate::game_logic::Team::China,
            glam::Vec3::new(40.0, 0.0, 12.0),
            10,
            true,
        );
        crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap()
    }

    #[test]
    fn detached_legacy_inferno_fire_record_lifts_once_and_drains_exactly() {
        let mut snapshot = typed_inferno_fire_snapshot();
        let typed = snapshot
            .lifecycle_records
            .inferno_fire
            .clone()
            .expect("typed INFR record");
        let footer_tail = snapshot.lifecycle_tail.clone();
        let mut detached = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
        detached.extend_from_slice(&footer_tail);
        snapshot.lifecycle_records = Default::default();
        snapshot.lifecycle_tail = detached;
        migrate_detached_world_snapshot(&mut snapshot).unwrap();
        assert_eq!(
            snapshot.lifecycle_records.inferno_fire.as_ref(),
            Some(&typed),
            "legacy INFR bytes must lift into schema-76 typed rows"
        );
        assert_eq!(snapshot.lifecycle_tail, footer_tail);
    }

    #[test]
    fn duplicate_legacy_and_typed_inferno_fire_record_is_rejected_before_migration() {
        let mut snapshot = typed_inferno_fire_snapshot();
        snapshot
            .lifecycle_tail
            .splice(..0, snapshot.lifecycle_records.to_legacy_bytes().unwrap());
        let error = migrate_detached_world_snapshot(&mut snapshot).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("duplicate legacy and typed lifecycle records"),
            "{error}"
        );
    }

    fn typed_gps_scrambler_snapshot() -> WorldSnapshot {
        let mut source = crate::game_logic::GameLogic::new();
        let id = source.gps_scramblers.alloc_id();
        source.gps_scramblers.record_activation(
            crate::game_logic::host_gps_scrambler::HostGpsScrambler {
                id,
                player_id: 1,
                location: glam::Vec3::new(80.0, 0.0, 20.0),
                radius: 50.0,
                activate_frame: 40,
                caster_id: Some(crate::game_logic::ObjectId(5)),
                grants: 3,
                grow_index: 3,
                growing: true,
                marker_id: Some(crate::game_logic::ObjectId(9)),
            },
        );
        crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap()
    }

    #[test]
    fn detached_legacy_gps_scrambler_record_lifts_once_and_drains_exactly() {
        let mut snapshot = typed_gps_scrambler_snapshot();
        let typed = snapshot
            .lifecycle_records
            .gps_scrambler
            .clone()
            .expect("typed GPSG record");
        let footer_tail = snapshot.lifecycle_tail.clone();
        let mut detached = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
        detached.extend_from_slice(&footer_tail);
        snapshot.lifecycle_records = Default::default();
        snapshot.lifecycle_tail = detached;
        migrate_detached_world_snapshot(&mut snapshot).unwrap();
        assert_eq!(
            snapshot.lifecycle_records.gps_scrambler.as_ref(),
            Some(&typed),
            "legacy GPSG bytes must lift into schema-77 typed rows"
        );
        assert_eq!(snapshot.lifecycle_tail, footer_tail);
    }

    #[test]
    fn duplicate_legacy_and_typed_gps_scrambler_record_is_rejected_before_migration() {
        let mut snapshot = typed_gps_scrambler_snapshot();
        snapshot
            .lifecycle_tail
            .splice(..0, snapshot.lifecycle_records.to_legacy_bytes().unwrap());
        let error = migrate_detached_world_snapshot(&mut snapshot).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("duplicate legacy and typed lifecycle records"),
            "{error}"
        );
    }

    #[test]
    fn duplicate_legacy_and_typed_prefix_records_are_rejected() {
        let mut snapshot = WorldSnapshot::default();
        let mut detached = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
        detached.extend_from_slice(&snapshot.lifecycle_tail.clone());
        snapshot.lifecycle_tail = detached;

        let error = migrate_detached_world_snapshot(&mut snapshot).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("duplicate legacy and typed lifecycle records"),
            "{error}"
        );
    }

    #[test]
    fn typed_pending_combat_frame_rejects_bad_lengths_and_trailing_payload() {
        let expected = bincode_legacy::serialize(&PendingCombatSnapshot::default()).unwrap();
        let valid_len = u32::try_from(expected.len()).unwrap();
        for (length, payload) in [
            (0, Vec::new()),
            (valid_len - 1, expected[..expected.len() - 1].to_vec()),
            (valid_len + 1, [expected.clone(), vec![0x71]].concat()),
            (u32::MAX, expected.clone()),
        ] {
            let mut input = length.to_le_bytes().to_vec();
            input.extend_from_slice(&payload);
            let mut reader = XferLoad::new(Cursor::new(input));
            let mut destination = PendingCombatSnapshot::default();
            assert!(xfer_pending_combat(&mut reader, &mut destination).is_err());
            assert_eq!(bincode_legacy::serialize(&destination).unwrap(), expected);
        }
    }

    #[test]
    fn pending_combat_rejects_previous_positional_frame_without_mutation() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&8u32.to_le_bytes());
        bytes.extend_from_slice(b"PCID");
        bytes.extend_from_slice(&3u32.to_le_bytes());
        let mut destination = PendingCombatSnapshot::default();
        let before = bincode_legacy::serialize(&destination).unwrap();
        let mut reader = XferLoad::new(Cursor::new(bytes));
        assert!(xfer_pending_combat(&mut reader, &mut destination).is_err());
        assert_eq!(bincode_legacy::serialize(&destination).unwrap(), before);
    }

    #[test]
    fn typed_pending_combat_frame_preserves_exact_following_record() {
        let mut input = PendingCombatSnapshot::default();
        let mut bytes = Cursor::new(Vec::new());
        {
            let mut writer = XferSave::new(&mut bytes);
            xfer_pending_combat(&mut writer, &mut input).unwrap();
            let mut following = 0xEC91_F07Du32;
            writer.xfer_u32(&mut following).unwrap();
        }
        let mut reader = XferLoad::new(Cursor::new(bytes.into_inner()));
        let mut destination = PendingCombatSnapshot::default();
        xfer_pending_combat(&mut reader, &mut destination).unwrap();
        let mut following = 0;
        reader.xfer_u32(&mut following).unwrap();
        assert_eq!(following, 0xEC91_F07D);
        assert_eq!(
            bincode_legacy::serialize(&destination).unwrap(),
            bincode_legacy::serialize(&input).unwrap()
        );
    }

    fn carpet_bomb_snapshot() -> WorldSnapshot {
        let mut source = crate::game_logic::GameLogic::new();
        source.carpet_bomb_flight_reg.pending_drops.push(
            crate::game_logic::host_carpet_bomb_flight::PendingCarpetBombDrop {
                drop_frame: 80,
                target: glam::Vec3::new(120.0, 0.0, 40.0),
                source_id: 7,
                faction: crate::game_logic::Team::USA,
                bomb_index: 4,
                transport_id: 11,
            },
        );
        crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap()
    }

    #[test]
    fn schema81_detached_cbpd_lifts_and_drains_exactly() {
        let mut snapshot = carpet_bomb_snapshot();
        let typed_before = snapshot.lifecycle_records.carpet_bomb.clone().unwrap();
        let bytes = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
        let footer_tail = snapshot.lifecycle_tail.clone();
        snapshot.lifecycle_tail.splice(..0, bytes.iter().copied());
        snapshot.lifecycle_records = Default::default();
        migrate_detached_world_snapshot(&mut snapshot).unwrap();
        assert_eq!(
            snapshot.lifecycle_records.carpet_bomb.as_ref().unwrap(),
            &typed_before
        );
        assert_eq!(snapshot.lifecycle_tail, footer_tail);
    }

    #[test]
    fn schema81_duplicate_typed_and_legacy_cbpd_is_rejected() {
        let mut snapshot = carpet_bomb_snapshot();
        let bytes = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
        snapshot.lifecycle_tail.splice(..0, bytes.iter().copied());
        let error = migrate_detached_world_snapshot(&mut snapshot).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("duplicate legacy and typed lifecycle records"),
            "{error}"
        );
    }

    fn neutron_slow_death_snapshot() -> WorldSnapshot {
        let mut source = crate::game_logic::GameLogic::new();
        source
            .special_power_strikes_mut()
            .spawn_neutron_slow_death_field(
                crate::game_logic::ObjectId(4),
                crate::game_logic::Team::USA,
                glam::Vec3::new(10.0, 0.0, 8.0),
                20,
                1,
            );
        crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap()
    }

    #[test]
    fn schema82_detached_nmsd_lifts_and_drains_exactly() {
        let mut snapshot = neutron_slow_death_snapshot();
        let typed_before = snapshot
            .lifecycle_records
            .neutron_slow_death
            .clone()
            .unwrap();
        let bytes = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
        let footer_tail = snapshot.lifecycle_tail.clone();
        snapshot.lifecycle_tail.splice(..0, bytes.iter().copied());
        snapshot.lifecycle_records = Default::default();
        migrate_detached_world_snapshot(&mut snapshot).unwrap();
        assert_eq!(
            snapshot
                .lifecycle_records
                .neutron_slow_death
                .as_ref()
                .unwrap(),
            &typed_before
        );
        assert_eq!(snapshot.lifecycle_tail, footer_tail);
    }

    #[test]
    fn schema82_duplicate_typed_and_legacy_nmsd_is_rejected() {
        let mut snapshot = neutron_slow_death_snapshot();
        let bytes = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
        snapshot.lifecycle_tail.splice(..0, bytes.iter().copied());
        let error = migrate_detached_world_snapshot(&mut snapshot).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("duplicate legacy and typed lifecycle records"),
            "{error}"
        );
    }

    fn subdual_snapshot() -> WorldSnapshot {
        let mut source = crate::game_logic::GameLogic::new();
        source.templates.insert(
            "SubdualOwner".into(),
            crate::game_logic::ThingTemplate::new("SubdualOwner"),
        );
        source.add_player(crate::game_logic::Player::new(
            0,
            crate::game_logic::Team::USA,
            "USA",
            true,
        ));
        let id = source
            .create_object(
                "SubdualOwner",
                crate::game_logic::Team::USA,
                glam::Vec3::ZERO,
            )
            .unwrap();
        source.host_object_mut(id).unwrap().subdual_damage = 20.0;
        source.host_object_mut(id).unwrap().subdual_heal_countdown = 8;
        crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap()
    }

    #[test]
    fn schema83_detached_subd_lifts_and_drains_exactly() {
        let mut snapshot = subdual_snapshot();
        let typed_before = snapshot.lifecycle_records.subdual.clone().unwrap();
        let bytes = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
        let footer_tail = snapshot.lifecycle_tail.clone();
        snapshot.lifecycle_tail.splice(..0, bytes.iter().copied());
        snapshot.lifecycle_records = Default::default();
        migrate_detached_world_snapshot(&mut snapshot).unwrap();
        assert_eq!(
            snapshot.lifecycle_records.subdual.as_ref().unwrap(),
            &typed_before
        );
        assert_eq!(snapshot.lifecycle_tail, footer_tail);
    }

    #[test]
    fn schema83_duplicate_typed_and_legacy_subd_is_rejected() {
        let mut snapshot = subdual_snapshot();
        let bytes = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
        snapshot.lifecycle_tail.splice(..0, bytes.iter().copied());
        let error = migrate_detached_world_snapshot(&mut snapshot).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("duplicate legacy and typed lifecycle records"),
            "{error}"
        );
    }

    #[test]
    fn schema84_detached_oclt_lifts_and_drains_exactly() {
        let mut source = crate::game_logic::GameLogic::new();
        source
            .supply_drop_zones
            .set_next_drop(crate::game_logic::ObjectId(7), 3630);
        let mut snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap();
        let typed_before = snapshot.lifecycle_records.supply_drops.clone().unwrap();
        let bytes = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
        let footer_tail = snapshot.lifecycle_tail.clone();
        snapshot.lifecycle_tail.splice(..0, bytes.iter().copied());
        snapshot.lifecycle_records = Default::default();
        migrate_detached_world_snapshot(&mut snapshot).unwrap();
        assert_eq!(
            snapshot.lifecycle_records.supply_drops.as_ref().unwrap(),
            &typed_before
        );
        assert_eq!(snapshot.lifecycle_tail, footer_tail);
    }

    #[test]
    fn schema85_detached_pgnm_lifts_and_drains_exactly() {
        let mut source = crate::game_logic::GameLogic::new();
        source.add_player(crate::game_logic::Player::new(
            0,
            crate::game_logic::Team::USA,
            "USA",
            true,
        ));
        source.get_player_mut(0).unwrap().general_name = "将軍".into();
        let mut snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap();
        let typed_before = snapshot
            .lifecycle_records
            .player_general_names
            .clone()
            .unwrap();
        let bytes = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
        let footer_tail = snapshot.lifecycle_tail.clone();
        snapshot.lifecycle_tail.splice(..0, bytes.iter().copied());
        snapshot.lifecycle_records = Default::default();
        migrate_detached_world_snapshot(&mut snapshot).unwrap();
        assert_eq!(
            snapshot
                .lifecycle_records
                .player_general_names
                .as_ref()
                .unwrap(),
            &typed_before
        );
        assert_eq!(snapshot.lifecycle_tail, footer_tail);
    }

    #[test]
    fn schema86_detached_pdls_lifts_and_drains_exactly() {
        let mut source = crate::game_logic::GameLogic::new();
        source.templates.insert(
            "PointDefenseOwner".into(),
            crate::game_logic::ThingTemplate::new("PointDefenseOwner"),
        );
        source.add_player(crate::game_logic::Player::new(
            0,
            crate::game_logic::Team::USA,
            "USA",
            true,
        ));
        let id = source
            .create_object(
                "PointDefenseOwner",
                crate::game_logic::Team::USA,
                glam::Vec3::ZERO,
            )
            .unwrap();
        source.host_object_mut(id).unwrap().point_defense_states =
            vec![crate::game_logic::host_point_defense::PointDefenseState {
                target: Some(crate::game_logic::ObjectId(99)),
                in_range: true,
                next_scan: 4,
                next_shot: 17,
            }];
        let mut snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap();
        let typed_before = snapshot.lifecycle_records.point_defense.clone().unwrap();
        let bytes = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
        let footer_tail = snapshot.lifecycle_tail.clone();
        snapshot.lifecycle_tail.splice(..0, bytes.iter().copied());
        snapshot.lifecycle_records = Default::default();
        migrate_detached_world_snapshot(&mut snapshot).unwrap();
        assert_eq!(
            snapshot.lifecycle_records.point_defense.as_ref().unwrap(),
            &typed_before
        );
        assert_eq!(snapshot.lifecycle_tail, footer_tail);
    }

    #[test]
    fn schema87_detached_mcrt_lifts_and_drains_exactly() {
        let mut source = crate::game_logic::GameLogic::new();
        source
            .host_money_crates
            .register_supply_drop_crate(crate::game_logic::ObjectId(42));
        source
            .host_money_crates
            .register_salvage_crate(crate::game_logic::ObjectId(43), 50);
        source.host_money_crates.pickups = 2;
        let mut snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap();
        let typed_before = snapshot.lifecycle_records.money_crates.clone().unwrap();
        let bytes = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
        let footer_tail = snapshot.lifecycle_tail.clone();
        snapshot.lifecycle_tail.splice(..0, bytes.iter().copied());
        snapshot.lifecycle_records = Default::default();
        migrate_detached_world_snapshot(&mut snapshot).unwrap();
        assert_eq!(
            snapshot.lifecycle_records.money_crates.as_ref().unwrap(),
            &typed_before
        );
        assert_eq!(snapshot.lifecycle_tail, footer_tail);
    }

    #[test]
    fn schema88_detached_dscr_lifts_and_drains_exactly() {
        let mut source = crate::game_logic::GameLogic::new();
        source
            .radar_scans
            .record_activation(crate::game_logic::host_radar_scan::HostRadarScan {
                id: 1,
                player_id: 1,
                player_mask: 2,
                location: glam::Vec3::new(10.0, 0.0, 20.0),
                radius: 150.0,
                activate_frame: 50,
                expires_frame: 350,
                caster_id: Some(crate::game_logic::ObjectId(4)),
                fow_reveal_ok: true,
                dynamic_shroud_applied: true,
                stealth_detector_applied: true,
                last_applied_radius: 150.0,
            });
        let mut snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap();
        let typed_before = snapshot.lifecycle_records.dynamic_shroud.clone().unwrap();
        let bytes = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
        let footer_tail = snapshot.lifecycle_tail.clone();
        snapshot.lifecycle_tail.splice(..0, bytes.iter().copied());
        snapshot.lifecycle_records = Default::default();
        migrate_detached_world_snapshot(&mut snapshot).unwrap();
        assert_eq!(
            snapshot.lifecycle_records.dynamic_shroud.as_ref().unwrap(),
            &typed_before
        );
        assert_eq!(snapshot.lifecycle_tail, footer_tail);
    }

    #[test]
    fn schema86_detached_pdls_v2_uses_snapshot_frame_for_absolute_migration() {
        #[derive(serde::Serialize)]
        struct LegacyEntry {
            object_id: u32,
            next_ready_frame: u32,
        }
        #[derive(serde::Serialize)]
        struct LegacyV2 {
            ready: Vec<LegacyEntry>,
            ready_1: Vec<LegacyEntry>,
        }
        let payload = bincode_legacy::serialize(&LegacyV2 {
            ready: vec![LegacyEntry {
                object_id: 7,
                next_ready_frame: 130,
            }],
            ready_1: vec![LegacyEntry {
                object_id: 7,
                next_ready_frame: 90,
            }],
        })
        .unwrap();
        let mut snapshot = crate::save_load::snapshot::WorldSnapshot::default();
        let mut bytes = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
        bytes.extend_from_slice(b"PDLS");
        bytes.extend_from_slice(&2u32.to_le_bytes());
        bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&payload);
        snapshot.frame_number = 100;
        snapshot.lifecycle_tail = bytes;
        snapshot.lifecycle_records = Default::default();
        migrate_detached_world_snapshot(&mut snapshot).unwrap();
        let typed = snapshot.lifecycle_records.point_defense.as_ref().unwrap();
        assert_eq!(typed.version, 3);
        let crate::save_load::snapshot::LifecycleRecordPayload::PointDefenseRows(rows) =
            &typed.payload
        else {
            panic!("PDLS must lift to typed rows");
        };
        assert_eq!(rows[0].states[0].next_shot, 30);
        assert_eq!(rows[0].states[1].next_shot, 0);
        assert!(snapshot.lifecycle_tail.is_empty());
    }

    fn assert_duplicate_typed_and_legacy_rejected(
        seed: impl FnOnce(&mut crate::save_load::snapshot::LifecycleRecordSnapshots),
    ) {
        let mut snapshot = crate::save_load::snapshot::WorldSnapshot::default();
        seed(&mut snapshot.lifecycle_records);
        let bytes = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
        snapshot.lifecycle_tail.splice(..0, bytes.iter().copied());
        let error = migrate_detached_world_snapshot(&mut snapshot).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("duplicate legacy and typed lifecycle records"),
            "{error}"
        );
    }

    #[test]
    fn schema86_duplicate_typed_and_legacy_pdls_is_rejected() {
        assert_duplicate_typed_and_legacy_rejected(|records| {
            records.point_defense = Some(
                crate::save_load::snapshot::LifecycleRecordSnapshot::point_defense_rows(
                    3,
                    Vec::new(),
                ),
            );
        });
    }

    #[test]
    fn schema87_duplicate_typed_and_legacy_mcrt_is_rejected() {
        assert_duplicate_typed_and_legacy_rejected(|records| {
            records.money_crates = Some(
                crate::save_load::snapshot::LifecycleRecordSnapshot::money_crates(
                    2,
                    Default::default(),
                ),
            );
        });
    }

    #[test]
    fn schema88_duplicate_typed_and_legacy_dscr_is_rejected() {
        assert_duplicate_typed_and_legacy_rejected(|records| {
            records.dynamic_shroud = Some(
                crate::save_load::snapshot::LifecycleRecordSnapshot::dynamic_shroud(
                    1,
                    Default::default(),
                ),
            );
        });
    }

    fn detached_records_after_migration(
        seed: impl FnOnce(&mut crate::save_load::snapshot::LifecycleRecordSnapshots),
    ) -> crate::save_load::snapshot::LifecycleRecordSnapshots {
        let source = crate::game_logic::GameLogic::new();
        let mut snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap();
        seed(&mut snapshot.lifecycle_records);
        let bytes = snapshot.lifecycle_records.to_legacy_bytes().unwrap();
        let footer_tail = snapshot.lifecycle_tail.clone();
        snapshot.lifecycle_tail.splice(..0, bytes.iter().copied());
        snapshot.lifecycle_records = Default::default();
        migrate_detached_world_snapshot(&mut snapshot).unwrap();
        assert_eq!(snapshot.lifecycle_tail, footer_tail);
        snapshot.lifecycle_records
    }

    fn schema89_bppl_sample()
    -> crate::save_load::snapshot::battle_plan_persist::BattlePlanRecordSnapshot {
        crate::save_load::snapshot::battle_plan_persist::BattlePlanRecordSnapshot {
            registry: crate::save_load::snapshot::battle_plan_persist::BattlePlanRegistrySnapshot {
                next_id: 1,
                ..Default::default()
            },
            object_bonuses: vec![
                crate::save_load::snapshot::battle_plan_persist::BattlePlanObjectBonusSnapshot {
                    object_id: crate::game_logic::ObjectId(7),
                    bombardment: true,
                    hold_the_line: false,
                    search_and_destroy: true,
                    sight_scalar_applied_bits: 1.25f32.to_bits(),
                },
            ],
        }
    }

    #[test]
    fn schema89_detached_bppl_lifts_and_drains_exactly() {
        let sample = schema89_bppl_sample();
        let records = detached_records_after_migration(|records| {
            records.battle_plans = Some(
                crate::save_load::snapshot::LifecycleRecordSnapshot::battle_plans(
                    1,
                    sample.clone(),
                ),
            );
        });
        let typed = records.battle_plans.as_ref().unwrap();
        let crate::save_load::snapshot::LifecycleRecordPayload::BattlePlans(payload) =
            &typed.payload
        else {
            panic!("BPPL must lift to typed state");
        };
        assert_eq!(payload, &sample);
    }

    #[test]
    fn schema89_duplicate_typed_and_legacy_bppl_is_rejected() {
        assert_duplicate_typed_and_legacy_rejected(|records| {
            records.battle_plans = Some(
                crate::save_load::snapshot::LifecycleRecordSnapshot::battle_plans(
                    1,
                    schema89_bppl_sample(),
                ),
            );
        });
    }

    fn schema90_dckq_sample()
    -> crate::save_load::snapshot::dock_queue_persist::DockQueueRecordSnapshot {
        crate::save_load::snapshot::dock_queue_persist::DockQueueRecordSnapshot {
            queues: vec![
                crate::save_load::snapshot::dock_queue_persist::DockQueueSnapshot {
                    dock_id: crate::game_logic::ObjectId(9),
                    number_approach_positions: 2,
                    number_approach_position_bones: 1,
                    waiting_bones_bits: vec![[
                        1.0f32.to_bits(),
                        2.0f32.to_bits(),
                        3.0f32.to_bits(),
                    ]],
                    owners: vec![Some(crate::game_logic::ObjectId(7)), None],
                    reached: vec![true, false],
                    wait_started: vec![(crate::game_logic::ObjectId(7), 44)],
                },
            ],
            active: vec![
                crate::save_load::snapshot::dock_queue_persist::DockActiveSnapshot {
                    dock_id: crate::game_logic::ObjectId(9),
                    active_docker: Some(crate::game_logic::ObjectId(7)),
                },
            ],
        }
    }

    #[test]
    fn schema90_detached_dckq_lifts_and_drains_exactly() {
        let sample = schema90_dckq_sample();
        let records = detached_records_after_migration(|records| {
            records.dock_queues = Some(
                crate::save_load::snapshot::LifecycleRecordSnapshot::dock_queues(1, sample.clone()),
            );
        });
        let typed = records.dock_queues.as_ref().unwrap();
        let crate::save_load::snapshot::LifecycleRecordPayload::DockQueues(payload) =
            &typed.payload
        else {
            panic!("DCKQ must lift to typed state");
        };
        assert_eq!(payload, &sample);
    }

    #[test]
    fn schema90_duplicate_typed_and_legacy_dckq_is_rejected() {
        assert_duplicate_typed_and_legacy_rejected(|records| {
            records.dock_queues = Some(
                crate::save_load::snapshot::LifecycleRecordSnapshot::dock_queues(
                    1,
                    schema90_dckq_sample(),
                ),
            );
        });
    }

    fn schema91_gfpt_sample()
    -> Vec<crate::save_load::snapshot::garrison_firepoint_persist::GarrisonFirepointRecordSnapshot>
    {
        vec![crate::save_load::snapshot::garrison_firepoint_persist::GarrisonFirepointRecordSnapshot {
            object_id: crate::game_logic::ObjectId(9),
            garrison_points_initialized: true,
            garrison_points_condition: 1,
            occupants: vec![Some(crate::game_logic::ObjectId(7))],
            fire_points_bits: vec![[1.0f32.to_bits(), 2.0f32.to_bits(), 3.0f32.to_bits()]],
            fire_points_damaged_bits: Vec::new(),
            fire_points_really_damaged_bits: Vec::new(),
            station_points_bits: vec![[4.0f32.to_bits(), 5.0f32.to_bits(), 6.0f32.to_bits()]],
            gun_last_effect_frames: vec![77],
        }]
    }

    #[test]
    fn schema91_detached_gfpt_lifts_and_drains_exactly() {
        let sample = schema91_gfpt_sample();
        let records = detached_records_after_migration(|records| {
            records.garrison_firepoint = Some(
                crate::save_load::snapshot::LifecycleRecordSnapshot::garrison_firepoints(
                    1,
                    sample.clone(),
                ),
            );
        });
        let typed = records.garrison_firepoint.as_ref().unwrap();
        let crate::save_load::snapshot::LifecycleRecordPayload::GarrisonFirepoints(payload) =
            &typed.payload
        else {
            panic!("GFPT must lift to typed rows");
        };
        assert_eq!(payload, &sample);
    }

    #[test]
    fn schema91_duplicate_typed_and_legacy_gfpt_is_rejected() {
        assert_duplicate_typed_and_legacy_rejected(|records| {
            records.garrison_firepoint = Some(
                crate::save_load::snapshot::LifecycleRecordSnapshot::garrison_firepoints(
                    1,
                    schema91_gfpt_sample(),
                ),
            );
        });
    }

    fn schema95_jtai_sample() -> crate::save_load::snapshot::jet_ai_persist::JetAiRecordSnapshot {
        crate::save_load::snapshot::jet_ai_persist::JetAiRecordSnapshot {
            objects: vec![
                crate::save_load::snapshot::jet_ai_persist::JetAiObjectSnapshot {
                    object_id: 7,
                    jet_ai: crate::save_load::snapshot::jet_ai_persist::JetAiStateSnapshot {
                        return_to_base_frame: 77,
                        takeoff_max_lift_bits: (-0.0f32).to_bits(),
                        engines_stopped: true,
                        ..Default::default()
                    },
                },
            ],
        }
    }

    #[test]
    fn schema95_detached_jtai_lifts_and_drains_exactly() {
        let sample = schema95_jtai_sample();
        let records = detached_records_after_migration(|records| {
            records.jet_ai = Some(
                crate::save_load::snapshot::LifecycleRecordSnapshot::jet_ais(4, sample.clone()),
            );
        });
        let typed = records.jet_ai.as_ref().unwrap();
        let crate::save_load::snapshot::LifecycleRecordPayload::JetAis(payload) = &typed.payload
        else {
            panic!("JTAI must lift to typed rows")
        };
        assert_eq!(payload, &sample);
        assert_eq!(typed.version, 4);
    }

    #[test]
    fn schema95_duplicate_typed_and_legacy_jtai_is_rejected() {
        assert_duplicate_typed_and_legacy_rejected(|records| {
            records.jet_ai = Some(
                crate::save_load::snapshot::LifecycleRecordSnapshot::jet_ais(
                    4,
                    schema95_jtai_sample(),
                ),
            );
        });
    }

    fn schema96_chnk_sample()
    -> crate::save_load::snapshot::chinook_ai_persist::ChinookAiRecordSnapshot {
        crate::save_load::snapshot::chinook_ai_persist::ChinookAiRecordSnapshot {
            objects: vec![
                crate::save_load::snapshot::chinook_ai_persist::ChinookAiObjectSnapshot {
                    object_id: 9,
                    combat: true,
                    ai: crate::save_load::snapshot::chinook_ai_persist::ChinookAiStateSnapshot {
                        preferred_height_bits: (-0.0f32).to_bits(),
                        combat_drop_target: Some(12),
                        ..Default::default()
                    },
                },
            ],
        }
    }

    #[test]
    fn schema96_detached_chnk_lifts_and_drains_exactly() {
        let sample = schema96_chnk_sample();
        let records = detached_records_after_migration(|records| {
            records.chinook_ai = Some(
                crate::save_load::snapshot::LifecycleRecordSnapshot::chinook_ais(3, sample.clone()),
            );
        });
        let typed = records.chinook_ai.as_ref().unwrap();
        let crate::save_load::snapshot::LifecycleRecordPayload::ChinookAis(payload) =
            &typed.payload
        else {
            panic!("CHNK must lift to typed rows")
        };
        assert_eq!(payload, &sample);
        assert_eq!(typed.version, 3);
    }

    #[test]
    fn schema96_duplicate_typed_and_legacy_chnk_is_rejected() {
        assert_duplicate_typed_and_legacy_rejected(|records| {
            records.chinook_ai = Some(
                crate::save_load::snapshot::LifecycleRecordSnapshot::chinook_ais(
                    3,
                    schema96_chnk_sample(),
                ),
            );
        });
    }

    fn schema97_hkin_sample()
    -> crate::save_load::snapshot::hacker_income_persist::HackerIncomeRecordSnapshot {
        crate::save_load::snapshot::hacker_income_persist::HackerIncomeRecordSnapshot {
            registry:
                crate::save_load::snapshot::hacker_income_persist::HackerIncomeRegistrySnapshot {
                    deposits: 2,
                    active_hackers: vec![crate::game_logic::ObjectId(7)],
                    next_deposit_frame: vec![(crate::game_logic::ObjectId(7), 90)],
                    pack_phase: vec![(
                        crate::game_logic::ObjectId(7),
                        crate::game_logic::host_hacker_income::HackerInternetPhase::Hacking,
                    )],
                    ..Default::default()
                },
        }
    }

    #[test]
    fn schema97_detached_hkin_lifts_and_drains_exactly() {
        let sample = schema97_hkin_sample();
        let records = detached_records_after_migration(|records| {
            records.hacker_income = Some(
                crate::save_load::snapshot::LifecycleRecordSnapshot::hacker_income(
                    2,
                    sample.clone(),
                ),
            );
        });
        let typed = records.hacker_income.as_ref().unwrap();
        let crate::save_load::snapshot::LifecycleRecordPayload::HackerIncome(payload) =
            &typed.payload
        else {
            panic!("HKIN must lift to typed state")
        };
        assert_eq!(payload, &sample);
        assert_eq!(typed.version, 2);
    }

    #[test]
    fn schema97_duplicate_typed_and_legacy_hkin_is_rejected() {
        assert_duplicate_typed_and_legacy_rejected(|records| {
            records.hacker_income = Some(
                crate::save_load::snapshot::LifecycleRecordSnapshot::hacker_income(
                    2,
                    schema97_hkin_sample(),
                ),
            );
        });
    }

    fn schema98_cprj_sample()
    -> crate::save_load::snapshot::combat_projectile_persist::CombatProjectileRecordSnapshot {
        crate::save_load::snapshot::combat_projectile_persist::CombatProjectileRecordSnapshot {
            arena: crate::save_load::snapshot::combat_projectile_persist::LiveProjectileArenaRecordSnapshot {
                next_projectile_id: crate::game_logic::ObjectId(100123),
                projectiles: Vec::new(),
            },
            bindings: Vec::new(),
            projectile_team_ids: Vec::new(),
            geometries: Some(Vec::new()),
            motions: Some(Vec::new()),
            actor_templates: Some(Vec::new()),
        }
    }

    #[test]
    fn schema98_detached_cprj_lifts_and_drains_exactly() {
        let sample = schema98_cprj_sample();
        let records = detached_records_after_migration(|records| {
            records.combat_projectile = Some(
                crate::save_load::snapshot::LifecycleRecordSnapshot::combat_projectiles(
                    10,
                    sample.clone(),
                ),
            );
        });
        let typed = records.combat_projectile.as_ref().unwrap();
        let crate::save_load::snapshot::LifecycleRecordPayload::CombatProjectiles(payload) =
            &typed.payload
        else {
            panic!("CPRJ must lift to typed state")
        };
        assert_eq!(payload, &sample);
        assert_eq!(typed.version, 10);
    }

    #[test]
    fn schema98_duplicate_typed_and_legacy_cprj_is_rejected() {
        assert_duplicate_typed_and_legacy_rejected(|records| {
            records.combat_projectile = Some(
                crate::save_load::snapshot::LifecycleRecordSnapshot::combat_projectiles(
                    10,
                    schema98_cprj_sample(),
                ),
            );
        });
    }

    fn schema99_pcoi_sample()
    -> crate::save_load::snapshot::partition_continuation_persist::PartitionContinuationRecordSnapshot {
        crate::save_load::snapshot::partition_continuation_persist::PartitionContinuationRecordSnapshot {
            modules: Vec::new(),
            cells: Vec::new(),
            dirty: Vec::new(),
            observations: Some(Vec::new()),
            scalar_stamps: Some(Vec::new()),
            scalar_cells: Some(None),
        }
    }

    #[test]
    fn schema99_detached_pcoi_lifts_and_drains_exactly() {
        let sample = schema99_pcoi_sample();
        let records = detached_records_after_migration(|records| {
            records.partition_continuation = Some(
                crate::save_load::snapshot::LifecycleRecordSnapshot::partition_continuation(
                    3,
                    sample.clone(),
                ),
            );
        });
        let typed = records.partition_continuation.as_ref().unwrap();
        let crate::save_load::snapshot::LifecycleRecordPayload::PartitionContinuation(payload) =
            &typed.payload
        else {
            panic!("PCOI must lift to typed state")
        };
        assert_eq!(payload, &sample);
        assert_eq!(typed.version, 3);
    }

    #[test]
    fn schema99_duplicate_typed_and_legacy_pcoi_is_rejected() {
        assert_duplicate_typed_and_legacy_rejected(|records| {
            records.partition_continuation = Some(
                crate::save_load::snapshot::LifecycleRecordSnapshot::partition_continuation(
                    3,
                    schema99_pcoi_sample(),
                ),
            );
        });
    }

    fn schema100_nlfc_sample()
    -> crate::save_load::snapshot::native_lifecycle_persist::NativeLifecycleRecordSnapshot {
        crate::save_load::snapshot::native_lifecycle_persist::NativeLifecycleRecordSnapshot {
            hulk_max_lifetime_override: -1,
            records: vec![
                crate::save_load::snapshot::native_lifecycle_persist::NativeLifecycleObjectSnapshot {
                    object_id: 7,
                    runtime: Some(
                        crate::save_load::snapshot::native_lifecycle_persist::NativeLifecycleRuntimeSnapshot {
                            definitions: vec![
                                crate::save_load::snapshot::native_lifecycle_persist::NativeLifecycleDefinitionSnapshot {
                                    module_tag: Some("Lifetime".into()),
                                    kind: crate::save_load::snapshot::native_lifecycle_persist::NativeLifecycleKindSnapshot::Lifetime(
                                        generals_sim::object::lifetime::LifetimeFrameRange {
                                            minimum: 10,
                                            maximum: 20,
                                        },
                                    ),
                                },
                            ],
                            states: vec![
                                crate::save_load::snapshot::native_lifecycle_persist::NativeLifecycleStateSnapshot::Lifetime {
                                    die_frame: 90,
                                    active: true,
                                },
                            ],
                        },
                    ),
                    initial_transport_payload_created: Some(false),
                },
            ],
        }
    }

    #[test]
    fn schema100_detached_nlfc_lifts_and_drains_exactly() {
        let sample = schema100_nlfc_sample();
        let records = detached_records_after_migration(|records| {
            records.native_lifecycle = Some(
                crate::save_load::snapshot::LifecycleRecordSnapshot::native_lifecycle(
                    3,
                    sample.clone(),
                ),
            );
        });
        let typed = records.native_lifecycle.as_ref().unwrap();
        let crate::save_load::snapshot::LifecycleRecordPayload::NativeLifecycle(payload) =
            &typed.payload
        else {
            panic!("NLFC must lift to typed state")
        };
        assert_eq!(payload, &sample);
        assert_eq!(typed.version, 3);
    }

    #[test]
    fn schema100_duplicate_typed_and_legacy_nlfc_is_rejected() {
        assert_duplicate_typed_and_legacy_rejected(|records| {
            records.native_lifecycle = Some(
                crate::save_load::snapshot::LifecycleRecordSnapshot::native_lifecycle(
                    3,
                    schema100_nlfc_sample(),
                ),
            );
        });
    }

    fn schema101_ndie_sample()
    -> crate::save_load::snapshot::native_die_persist::NativeDieRecordSnapshot {
        crate::save_load::snapshot::native_die_persist::NativeDieRecordSnapshot {
            records: Vec::new(),
            removals: Some(Vec::new()),
            slow_deaths: Some(Vec::new()),
        }
    }

    fn schema102_spcd_sample()
    -> crate::save_load::snapshot::special_power_cooldown_persist::SpecialPowerCooldownRecordSnapshot {
        crate::save_load::snapshot::special_power_cooldown_persist::SpecialPowerCooldownRecordSnapshot {
            player_timers: Vec::new(),
            object_timers: Vec::new(),
            object_pauses: Some(Vec::new()),
            authored_player_timers: Some(Vec::new()),
            authored_object_timers: Some(Vec::new()),
            authored_object_pauses: Some(Vec::new()),
            public_timer_registrations: Some(Vec::new()),
        }
    }

    fn schema103_hsqd_sample()
    -> crate::save_load::snapshot::hotkey_squad_persist::HotkeySquadRecordSnapshot {
        crate::save_load::snapshot::hotkey_squad_persist::HotkeySquadRecordSnapshot {
            players: vec![
                crate::save_load::snapshot::hotkey_squad_persist::HotkeySquadPlayerSnapshot {
                    player_index: 0,
                    squads: (0..10)
                        .map(|slot| if slot == 3 { vec![42, 9001, 42] } else { Vec::new() })
                        .collect(),
                },
            ],
        }
    }

    #[test]
    fn schema101_detached_ndie_lifts_and_drains_exactly() {
        let sample = schema101_ndie_sample();
        let records = detached_records_after_migration(|records| {
            records.native_die = Some(
                crate::save_load::snapshot::LifecycleRecordSnapshot::native_dies(
                    5,
                    sample.clone(),
                ),
            );
        });
        let typed = records.native_die.as_ref().unwrap();
        let crate::save_load::snapshot::LifecycleRecordPayload::NativeDies(payload) =
            &typed.payload
        else {
            panic!("NDIE must lift to typed state")
        };
        assert_eq!(payload, &sample);
        assert_eq!(typed.version, 5);
    }

    #[test]
    fn schema102_detached_spcd_lifts_and_drains_exactly() {
        let sample = schema102_spcd_sample();
        let records = detached_records_after_migration(|records| {
            records.special_power_cooldowns = Some(
                crate::save_load::snapshot::LifecycleRecordSnapshot::special_power_cooldowns(
                    4,
                    sample.clone(),
                ),
            );
        });
        let typed = records.special_power_cooldowns.as_ref().unwrap();
        let crate::save_load::snapshot::LifecycleRecordPayload::SpecialPowerCooldowns(payload) =
            &typed.payload
        else {
            panic!("SPCD must lift to typed state")
        };
        assert_eq!(payload, &sample);
        assert_eq!(typed.version, 4);
    }

    #[test]
    fn schema103_detached_hsqd_lifts_and_drains_exactly() {
        let sample = schema103_hsqd_sample();
        let records = detached_records_after_migration(|records| {
            records.hotkey_squads = Some(
                crate::save_load::snapshot::LifecycleRecordSnapshot::hotkey_squads(
                    1,
                    sample.clone(),
                ),
            );
        });
        let typed = records.hotkey_squads.as_ref().unwrap();
        let crate::save_load::snapshot::LifecycleRecordPayload::HotkeySquads(payload) =
            &typed.payload
        else {
            panic!("HSQD must lift to typed state")
        };
        assert_eq!(payload, &sample);
        assert_eq!(typed.version, 1);
    }

    #[test]
    fn schema101_103_duplicate_typed_and_legacy_records_are_rejected() {
        for seed in [
            (|records: &mut crate::save_load::snapshot::LifecycleRecordSnapshots| {
                records.native_die = Some(
                    crate::save_load::snapshot::LifecycleRecordSnapshot::native_dies(
                        5,
                        schema101_ndie_sample(),
                    ),
                );
            }) as fn(&mut crate::save_load::snapshot::LifecycleRecordSnapshots),
            (|records: &mut crate::save_load::snapshot::LifecycleRecordSnapshots| {
                records.special_power_cooldowns = Some(
                    crate::save_load::snapshot::LifecycleRecordSnapshot::special_power_cooldowns(
                        4,
                        schema102_spcd_sample(),
                    ),
                );
            }) as fn(&mut crate::save_load::snapshot::LifecycleRecordSnapshots),
            (|records: &mut crate::save_load::snapshot::LifecycleRecordSnapshots| {
                records.hotkey_squads = Some(
                    crate::save_load::snapshot::LifecycleRecordSnapshot::hotkey_squads(
                        1,
                        schema103_hsqd_sample(),
                    ),
                );
            }) as fn(&mut crate::save_load::snapshot::LifecycleRecordSnapshots),
        ] {
            assert_duplicate_typed_and_legacy_rejected(seed);
        }
    }

    #[test]
    fn schema101_103_wrong_semantic_payload_on_record_is_rejected() {
        let mut snapshot = crate::save_load::snapshot::WorldSnapshot::default();
        snapshot.lifecycle_records.native_die = Some(
            crate::save_load::snapshot::LifecycleRecordSnapshot::hotkey_squads(
                1,
                schema103_hsqd_sample(),
            ),
        );
        let error = validate_decoded_world_snapshot(&snapshot).unwrap_err();
        assert!(error.to_string().contains("semantic payload on the wrong record"), "{error}");
    }

    #[test]
    fn schema104_106_detached_btry_wsfl_sabl_lift_and_drain_exactly() {
        use crate::save_load::snapshot::{
            ability_hijack_persist::AbilityHijackRecordSnapshot,
            booby_trap_persist::{BoobyTrapPlanterFrameSnapshot, BoobyTrapPlantSnapshot, BoobyTrapRecordSnapshot},
            weapon_set_persist::{WeaponSetObjectSnapshot, WeaponSetRecordSnapshot},
            LifecycleRecordPayload, LifecycleRecordSnapshot,
        };
        use crate::game_logic::{ObjectId, Team};
        let btry = BoobyTrapRecordSnapshot {
            plants: vec![BoobyTrapPlantSnapshot {
                structure_id: ObjectId(7), planter_id: ObjectId(8), planter_team: Team::GLA,
                plant_frame: 30, geometry_radius_bits: 8.0f32.to_bits(), charge_object_id: None,
                plant_x_bits: (-0.0f32).to_bits(), plant_z_bits: 1.0e-42f32.to_bits(), next_ping_frame: None,
            }],
            last_plant_frames: vec![BoobyTrapPlanterFrameSnapshot { planter_id: ObjectId(8), plant_frame: 30 }],
            plants_total: 1, detonations_total: 0, units_hit_total: 0, capture_triggers: 0,
            death_triggers: 0, upgrades_applied: 1, objects_spawned: 1, trapped_ids: vec![7],
        };
        let wsfl = WeaponSetRecordSnapshot { objects: vec![WeaponSetObjectSnapshot {
            object_id: ObjectId(7), weapon_condition_flags: 7, drawable_model_conditions: 9,
            armor_crate_upgrade: 1, armor_set_player_upgrade: true, weapon_bonus_veteran: false,
            weapon_bonus_elite: true, weapon_bonus_hero: false, weapon_bonus_player_upgrade: true,
            rider_change_weapon_set: None, rider_change_active_slot: None,
            rider_change_model_condition_mask: 0, rider_change_object_status_mask: 0,
            rider_change_locomotor_set: None, rider_change_locomotor_name: None, combat_cycle_rider: 0,
        }] };
        let sabl = AbilityHijackRecordSnapshot::default();
        let records = detached_records_after_migration(|records| {
            records.booby_traps = Some(LifecycleRecordSnapshot::booby_traps(2, btry.clone()));
            records.weapon_sets = Some(LifecycleRecordSnapshot::weapon_sets(4, wsfl.clone()));
            records.ability_hijack = Some(LifecycleRecordSnapshot::ability_hijacks(2, sabl.clone()));
        });
        for (record, expect) in [
            (records.booby_traps.as_ref().unwrap(), "BTRY"),
            (records.weapon_sets.as_ref().unwrap(), "WSFL"),
            (records.ability_hijack.as_ref().unwrap(), "SABL"),
        ] {
            match (&record.payload, expect) {
                (LifecycleRecordPayload::BoobyTraps(payload), "BTRY") => assert_eq!(payload, &btry),
                (LifecycleRecordPayload::WeaponSets(payload), "WSFL") => assert_eq!(payload, &wsfl),
                (LifecycleRecordPayload::AbilityHijacks(payload), "SABL") => assert_eq!(payload, &sabl),
                other => panic!("{expect} lifted to wrong representation: {other:?}"),
            }
        }
    }

    #[test]
    fn schema104_106_duplicate_typed_and_legacy_records_are_rejected() {
        use crate::save_load::snapshot::LifecycleRecordSnapshot;
        assert_duplicate_typed_and_legacy_rejected(|records| {
            records.booby_traps = Some(LifecycleRecordSnapshot::booby_traps(2, Default::default()));
        });
        assert_duplicate_typed_and_legacy_rejected(|records| {
            records.weapon_sets = Some(LifecycleRecordSnapshot::weapon_sets(4, Default::default()));
        });
        assert_duplicate_typed_and_legacy_rejected(|records| {
            records.ability_hijack = Some(LifecycleRecordSnapshot::ability_hijacks(2, Default::default()));
        });
    }

    #[test]
    fn schema107_detached_dpls_lifts_and_drains_exactly() {
        use crate::game_logic::host_paradrop::{HostParadropKind, HostParadropPhase};
        use crate::game_logic::{ObjectId, Team};
        use crate::save_load::snapshot::deliver_payload_persist::{
            DeliverPayloadRecordSnapshot, ParadropMissionSnapshot,
        };
        use crate::save_load::snapshot::{LifecycleRecordPayload, LifecycleRecordSnapshot};
        let sample = DeliverPayloadRecordSnapshot {
            paradrop_next_id: 1,
            paradrop_missions: vec![ParadropMissionSnapshot {
                id: 0,
                kind: HostParadropKind::AmericaParadrop,
                source_object: ObjectId(7),
                source_team: Team::USA,
                source_owner_player_id: Some(0),
                target_position_bits: [
                    (-0.0f32).to_bits(),
                    f32::MIN_POSITIVE.to_bits(),
                    1.0e-42f32.to_bits(),
                ],
                activate_frame: 10,
                drop_frame: 20,
                phase: HostParadropPhase::Queued,
                unit_template: "TestInfantry".into(),
                unit_count: 5,
                spawned_unit_ids: vec![ObjectId(8)],
            }],
            paradrop_transports_spawned: 1,
            ..Default::default()
        };
        let records = detached_records_after_migration(|records| {
            records.deliver_payloads = Some(LifecycleRecordSnapshot::deliver_payloads(
                1,
                sample.clone(),
            ));
        });
        let typed = records.deliver_payloads.as_ref().unwrap();
        let LifecycleRecordPayload::DeliverPayloads(payload) = &typed.payload else {
            panic!("DPLS must lift to typed state")
        };
        assert_eq!(payload, &sample);
        assert_eq!(typed.version, 1);
    }

    #[test]
    fn schema107_duplicate_typed_and_legacy_dpls_is_rejected() {
        assert_duplicate_typed_and_legacy_rejected(|records| {
            records.deliver_payloads = Some(
                crate::save_load::snapshot::LifecycleRecordSnapshot::deliver_payloads(
                    1,
                    Default::default(),
                ),
            );
        });
    }


    #[test]
    fn schema108_109_detached_msrt_sckp_lift_and_drain_exactly() {
        use crate::game_logic::host_checkpoint_update::CheckpointDoorAnim;
        use crate::game_logic::{ObjectId, Player, Team};
        use crate::save_load::snapshot::module_runtime_persist::{
            CheckpointSnapshot, ModuleRuntimeRecordSnapshot,
        };
        use crate::save_load::snapshot::score_keeper_persist::{
            ScoreKeeperPlayerSnapshot, ScoreKeeperRecordSnapshot,
        };
        use crate::save_load::snapshot::{LifecycleRecordPayload, LifecycleRecordSnapshot};

        let msrt = ModuleRuntimeRecordSnapshot {
            checkpoints: vec![CheckpointSnapshot {
                object_id: ObjectId(7),
                enemy_near: false,
                ally_near: true,
                scan_delay: 17,
                scan_delay_time: 30,
                max_minor_radius_bits: (-0.0f32).to_bits(),
                path_radius_bits: 1.0e-42f32.to_bits(),
                door_anim: CheckpointDoorAnim::Opening,
                open: true,
                vision_range_bits: f32::MIN_POSITIVE.to_bits(),
            }],
            ..Default::default()
        };
        let player = Player::new(0, Team::USA, "USA", true);
        let sckp = ScoreKeeperRecordSnapshot {
            players: vec![ScoreKeeperPlayerSnapshot {
                player_id: 0,
                leftover_bytes: player.statistics.score_keeper().serialize(),
                money_earned: 1,
                ..Default::default()
            }],
        };
        let records = detached_records_after_migration(|records| {
            records.module_runtimes = Some(LifecycleRecordSnapshot::module_runtimes(1, msrt.clone()));
            records.score_keeper = Some(LifecycleRecordSnapshot::score_keepers(1, sckp.clone()));
        });
        let typed = records.module_runtimes.as_ref().unwrap();
        let LifecycleRecordPayload::ModuleRuntimes(payload) = &typed.payload else {
            panic!("MSRT must lift to typed state")
        };
        assert_eq!(payload, &msrt);
        let typed = records.score_keeper.as_ref().unwrap();
        let LifecycleRecordPayload::ScoreKeepers(payload) = &typed.payload else {
            panic!("SCKP must lift to typed state")
        };
        assert_eq!(payload, &sckp);
    }

    #[test]
    fn schema108_109_duplicate_typed_and_legacy_records_are_rejected() {
        assert_duplicate_typed_and_legacy_rejected(|records| {
            records.module_runtimes = Some(
                crate::save_load::snapshot::LifecycleRecordSnapshot::module_runtimes(
                    1,
                    Default::default(),
                ),
            );
        });
        assert_duplicate_typed_and_legacy_rejected(|records| {
            records.score_keeper = Some(
                crate::save_load::snapshot::LifecycleRecordSnapshot::score_keepers(
                    1,
                    Default::default(),
                ),
            );
        });
    }


    #[test]
    fn schema108_109_wrong_semantic_payload_on_record_is_rejected() {
        let mut snapshot = crate::save_load::snapshot::WorldSnapshot::default();
        snapshot.lifecycle_records.module_runtimes = Some(
            crate::save_load::snapshot::LifecycleRecordSnapshot::score_keepers(
                1,
                Default::default(),
            ),
        );
        let error = validate_decoded_world_snapshot(&snapshot).unwrap_err();
        assert!(error.to_string().contains("semantic payload on the wrong record"), "{error}");
    }


    #[test]
    fn schema110_detached_brbh_lifts_and_drains_exactly() {
        use crate::game_logic::ObjectId;
        use crate::save_load::snapshot::bridge_behavior_persist::{
            BridgeBehaviorRecordSnapshot, BridgeRegistrySnapshot, BridgeSpanEntrySnapshot,
            BridgeSpanSnapshot,
        };
        use crate::save_load::snapshot::{LifecycleRecordPayload, LifecycleRecordSnapshot};

        let brbh = BridgeBehaviorRecordSnapshot {
            registry: BridgeRegistrySnapshot {
                spans: vec![BridgeSpanEntrySnapshot {
                    key: 20,
                    span: BridgeSpanSnapshot {
                        object_id: ObjectId(20),
                        from_left_bits: [
                            (-0.0f32).to_bits(),
                            f32::MIN_POSITIVE.to_bits(),
                            1.0e-42f32.to_bits(),
                        ],
                        from_right_bits: [0; 3],
                        to_left_bits: [0; 3],
                        to_right_bits: [0; 3],
                        was_rubble: false,
                        scaffold_present: true,
                        scaffold_motion_frames: 12,
                        scaffold_ids: Vec::new(),
                        tower_ids: [ObjectId(0); 4],
                        death_frame: 90,
                        last_body_state: 1,
                        die_fx_fired_mask: 3,
                        die_ocl_fired_mask: 1,
                        scaffold_anims: Vec::new(),
                    },
                }],
                ..Default::default()
            },
            map_bridges: Vec::new(),
        };
        let records = detached_records_after_migration(|records| {
            records.bridge_behavior = Some(LifecycleRecordSnapshot::bridge_behavior(2, brbh.clone()));
        });
        let typed = records.bridge_behavior.as_ref().unwrap();
        let LifecycleRecordPayload::BridgeBehavior(payload) = &typed.payload else {
            panic!("BRBH must lift to typed state")
        };
        assert_eq!(payload, &brbh);
    }

    #[test]
    fn schema110_duplicate_typed_and_legacy_brbh_is_rejected() {
        assert_duplicate_typed_and_legacy_rejected(|records| {
            records.bridge_behavior = Some(
                crate::save_load::snapshot::LifecycleRecordSnapshot::bridge_behavior(
                    2,
                    Default::default(),
                ),
            );
        });
    }


    #[test]
    fn schema111_detached_tmai_lifts_and_drains_exactly_preserving_record_version() {
        use crate::save_load::snapshot::ai_team_persist::{
            AiTeamPayloadV11Snapshot, AiTeamRecordSnapshot, F32Bits, MovementRuntimeSnapshot,
        };
        use crate::save_load::snapshot::{LifecycleRecordPayload, LifecycleRecordSnapshot};

        let tmai = AiTeamRecordSnapshot::V11(AiTeamPayloadV11Snapshot {
            movement_runtime: vec![MovementRuntimeSnapshot {
                receiver: 7,
                goal_object: Some(9),
                path_goal_position: Some([
                    F32Bits::from_f32(-0.0),
                    F32Bits::from_f32(f32::MIN_POSITIVE),
                    F32Bits::from_f32(1.0e-42),
                ]),
                path_timestamp: 123,
                wander_width_override: Some(F32Bits::from_f32(-0.0)),
            }],
            ..Default::default()
        });
        let records = detached_records_after_migration(|records| {
            records.ai_teams = Some(LifecycleRecordSnapshot::ai_teams(11, tmai.clone()));
        });
        let typed = records.ai_teams.as_ref().unwrap();
        assert_eq!(typed.version, 11);
        let LifecycleRecordPayload::AiTeams(payload) = &typed.payload else {
            panic!("TMAI must lift to typed state")
        };
        assert_eq!(payload, &tmai);
    }

    #[test]
    fn schema111_duplicate_typed_and_legacy_tmai_is_rejected() {
        assert_duplicate_typed_and_legacy_rejected(|records| {
            records.ai_teams = Some(
                crate::save_load::snapshot::LifecycleRecordSnapshot::ai_teams(
                    11,
                    crate::save_load::snapshot::ai_team_persist::AiTeamRecordSnapshot::V11(
                        Default::default(),
                    ),
                ),
            );
        });
    }


    fn schema112_oxfr_sample(
        version: u32,
    ) -> crate::save_load::snapshot::ObjectModuleXferRecordSnapshot {
        use crate::save_load::snapshot::ObjectModuleXferRecordSnapshot as Snapshot;
        match version {
            4 => Snapshot::V4(Default::default()),
            5 => Snapshot::V5(Default::default()),
            6 => Snapshot::V6(Default::default()),
            7 => Snapshot::V7(Default::default()),
            8 | 9 => Snapshot::V9(Default::default()),
            13 => Snapshot::V13(Default::default()),
            _ => panic!("unsupported accepted OXFR test version"),
        }
    }

    #[test]
    fn schema112_detached_oxfr_lifts_and_drains_exactly_preserving_record_versions() {
        use crate::save_load::snapshot::{LifecycleRecordPayload, LifecycleRecordSnapshot};

        for version in [4, 5, 6, 7, 8, 9, 13] {
            let sample = schema112_oxfr_sample(version);
            let expected =
                crate::save_load::snapshot::object_module_xfer_persist::encode_typed_payload(
                    version, &sample,
                )
                .unwrap();
            let records = detached_records_after_migration(|records| {
                records.object_module_xfer = Some(
                    LifecycleRecordSnapshot::object_module_xfer(version, sample.clone()),
                );
            });
            let typed = records.object_module_xfer.as_ref().unwrap();
            assert_eq!(typed.version, version);
            let LifecycleRecordPayload::ObjectModuleXfer(payload) = &typed.payload else {
                panic!("OXFR must lift to typed state")
            };
            assert_eq!(
                crate::save_load::snapshot::object_module_xfer_persist::encode_typed_payload(
                    version, payload,
                )
                .unwrap(),
                expected
            );
        }
    }

    #[test]
    fn schema112_duplicate_typed_and_legacy_oxfr_is_rejected() {
        assert_duplicate_typed_and_legacy_rejected(|records| {
            records.object_module_xfer = Some(
                crate::save_load::snapshot::LifecycleRecordSnapshot::object_module_xfer(
                    9,
                    schema112_oxfr_sample(9),
                ),
            );
        });
    }


    fn schema113_oxob_sample(
        version: u32,
    ) -> crate::save_load::snapshot::ObjectXferRecordSnapshot {
        use crate::save_load::snapshot::ObjectXferRecordSnapshot as Snapshot;
        match version {
            27 => Snapshot::V27(Default::default()),
            28 => Snapshot::V28(Default::default()),
            _ => panic!("unsupported accepted OXOB test version"),
        }
    }

    #[test]
    fn schema113_detached_oxob_lifts_and_drains_exactly_preserving_record_versions() {
        use crate::save_load::snapshot::{LifecycleRecordPayload, LifecycleRecordSnapshot};

        for version in [27, 28] {
            let sample = schema113_oxob_sample(version);
            let expected =
                crate::save_load::snapshot::object_xfer_persist::encode_typed_payload(
                    version, &sample,
                )
                .unwrap();
            let records = detached_records_after_migration(|records| {
                records.object_xfer = Some(
                    LifecycleRecordSnapshot::object_xfer(version, sample.clone()),
                );
            });
            let typed = records.object_xfer.as_ref().unwrap();
            assert_eq!(typed.version, version);
            let LifecycleRecordPayload::ObjectXfer(payload) = &typed.payload else {
                panic!("OXOB must lift to typed state")
            };
            assert_eq!(
                crate::save_load::snapshot::object_xfer_persist::encode_typed_payload(
                    version, payload,
                )
                .unwrap(),
                expected
            );
        }
    }

    #[test]
    fn schema113_duplicate_typed_and_legacy_oxob_is_rejected() {
        assert_duplicate_typed_and_legacy_rejected(|records| {
            records.object_xfer = Some(
                crate::save_load::snapshot::LifecycleRecordSnapshot::object_xfer(
                    28,
                    schema113_oxob_sample(28),
                ),
            );
        });
    }


}
