//! Typed Rust world codec; validate the outer version before decoding the body.
use super::*;
use crate::save_load::{SaveLoadError, SaveLoadResult};
// Decode through the actual bincode 2 adapter wire configuration. The local
// bincode_legacy Options setters do not enforce trailing-byte rejection.
pub(super) fn decode_exact<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> SaveLoadResult<T> {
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

pub(super) fn validate_power_owner_records(snapshot: &WorldSnapshot) -> SaveLoadResult<()> {
    super::player::validate_player_records(&snapshot.players)?;
    for object in snapshot.objects.values() {
        object
            .lifecycle
            .behaviors
            .validate_special_power_timers()
            .map_err(|error| SaveLoadError::Corrupted(error.to_string()))?;
    }
    Ok(())
}

pub(crate) fn validate_decoded_world_snapshot(snapshot: &WorldSnapshot) -> SaveLoadResult<()> {
    validate_power_owner_records(snapshot)?;
    snapshot.lifecycle_records.validate()?;
    super::mob_member_persist::validate(snapshot)?;
    if let Some(native_lifecycle) = &snapshot.lifecycle_records.native_lifecycle {
        super::native_lifecycle_persist::validate_typed_payload(native_lifecycle)?;
    }
    snapshot.lifecycle_footers.validate()?;
    snapshot
        .object_sightings
        .validate(snapshot.shroud.grid.is_some())
        .map_err(|error| SaveLoadError::Corrupted(error.into()))?;
    snapshot
        .pending_combat
        .validate()
        .map_err(SaveLoadError::Serialization)?;
    validate_world_path_links(snapshot)?;
    snapshot.airfield_parking.validate()?;
    Ok(())
}

pub(crate) fn decode_bincode_world_snapshot(payload: &[u8]) -> SaveLoadResult<WorldSnapshot> {
    // Decode only the fixed-integer little-endian u32 envelope first. Reject
    // unsupported versions before interpreting the positional world body.
    let (version, _): (u32, usize) =
        bincode::serde::decode_from_slice(payload, bincode::config::legacy())
            .map_err(|error| SaveLoadError::Serialization(error.to_string()))?;
    validate_world_snapshot_version(version)?;
    let snapshot: WorldSnapshot = decode_exact(payload)?;
    validate_decoded_world_snapshot(&snapshot)?;
    Ok(snapshot)
}

impl WorldSnapshot {
    /// Encode a single typed world record for a standalone transfer.
    pub fn to_bytes(&self) -> SaveLoadResult<Vec<u8>> {
        validate_world_snapshot_version(self.version)?;
        validate_standalone_world(self)?;
        validate_decoded_world_snapshot(self)?;
        let bytes = bincode_legacy::serialize(self)
            .map_err(|error| SaveLoadError::Serialization(error.to_string()))?;
        validate_size(bytes.len())?;
        Ok(bytes)
    }

    /// Decode a single typed world record before admitting it to a world.
    pub fn from_bytes(bytes: &[u8]) -> SaveLoadResult<Self> {
        validate_size(bytes.len())?;
        let snapshot = decode_bincode_world_snapshot(bytes)?;
        validate_standalone_world(&snapshot)?;
        Ok(snapshot)
    }
}

fn validate_standalone_world(snapshot: &WorldSnapshot) -> SaveLoadResult<()> {
    if snapshot.lifecycle_footers.garrison_team_identity.is_none() {
        return Err(SaveLoadError::Corrupted(
            "world record is missing its original Garrison Team identity continuation".into(),
        ));
    }
    snapshot.audio_policy.validate()
}

fn validate_size(length: usize) -> SaveLoadResult<()> {
    if length > generals_save::MAX_SAVE_BYTES {
        return Err(SaveLoadError::Corrupted(
            "typed world record exceeds maximum save size".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(snapshot: &WorldSnapshot) -> WorldSnapshot {
        let bytes = bincode_legacy::serialize(snapshot).unwrap();
        let decoded = decode_bincode_world_snapshot(&bytes).unwrap();
        decoded
    }

    #[test]
    fn typed_world_rejects_schema_before_decoding_the_body() {
        for version in [
            1,
            WORLD_SNAPSHOT_BINCODE_VERSION - 1,
            WORLD_SNAPSHOT_BINCODE_VERSION + 1,
        ] {
            let snapshot = WorldSnapshot {
                version,
                ..WorldSnapshot::default()
            };
            for error in [
                snapshot.to_bytes().unwrap_err(),
                WorldSnapshot::from_bytes(&version.to_le_bytes()).unwrap_err(),
            ] {
                assert!(matches!(
                    error,
                    SaveLoadError::VersionMismatch { actual, .. } if actual == version
                ));
            }
        }
    }

    #[test]
    fn typed_world_payload_size_is_bounded() {
        assert!(validate_size(generals_save::MAX_SAVE_BYTES).is_ok());
        assert!(validate_size(generals_save::MAX_SAVE_BYTES + 1).is_err());
    }

    #[test]
    fn standalone_transfer_is_exactly_one_typed_world_record() {
        let snapshot = WorldSnapshot::default();
        let bytes = snapshot.to_bytes().unwrap();
        assert_eq!(bytes, bincode_legacy::serialize(&snapshot).unwrap());
        let decoded = WorldSnapshot::from_bytes(&bytes).unwrap();
        assert_eq!(decoded.lifecycle_records, snapshot.lifecycle_records);
        let mut trailing = bytes;
        trailing.extend_from_slice(&[0x71, 0xaf, 0x91, 0xc0]);
        assert!(matches!(
            WorldSnapshot::from_bytes(&trailing),
            Err(SaveLoadError::Serialization(_))
        ));
    }

    #[test]
    fn obsolete_positional_bytes_appended_to_world_are_rejected() {
        let mut bytes = bincode_legacy::serialize(&WorldSnapshot::default()).unwrap();
        bytes.extend_from_slice(b"CPRJ");
        let error = decode_bincode_world_snapshot(&bytes).unwrap_err();
        assert!(error.to_string().contains("Trailing bytes"), "{error}");
    }

    #[test]
    fn typed_body_kind_record_round_trips() {
        let snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&crate::game_logic::GameLogic::new())
            .unwrap();
        let typed = snapshot
            .lifecycle_records
            .body_kinds
            .clone()
            .expect("default typed BDKD record");
        let snapshot = round_trip(&snapshot);

        assert_eq!(
            snapshot.lifecycle_records.body_kinds.as_ref(),
            Some(&typed),
            "typed save must preserve rows"
        );
    }

    #[test]
    fn typed_object_order_record_round_trips() {
        let snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&crate::game_logic::GameLogic::new())
            .unwrap();
        let typed = snapshot
            .lifecycle_records
            .object_order
            .clone()
            .expect("typed OLST record");
        let snapshot = round_trip(&snapshot);

        assert_eq!(
            snapshot.lifecycle_records.object_order.as_ref(),
            Some(&typed),
            "typed save must preserve object IDs"
        );
    }

    #[test]
    fn typed_object_layer_record_round_trips() {
        let snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&crate::game_logic::GameLogic::new())
            .unwrap();
        let typed = snapshot
            .lifecycle_records
            .object_layers
            .clone()
            .expect("typed OLYR record");
        let snapshot = round_trip(&snapshot);

        assert_eq!(
            snapshot.lifecycle_records.object_layers.as_ref(),
            Some(&typed),
            "typed save must preserve rows"
        );
    }

    #[test]
    fn typed_geometry_shape_record_round_trips() {
        let snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&crate::game_logic::GameLogic::new())
            .unwrap();
        let typed = snapshot
            .lifecycle_records
            .geometry_shapes
            .clone()
            .expect("typed GMSH record");
        let snapshot = round_trip(&snapshot);
        assert_eq!(
            snapshot.lifecycle_records.geometry_shapes.as_ref(),
            Some(&typed),
            "typed save must preserve rows"
        );
    }

    #[test]
    fn typed_repair_dock_record_round_trips() {
        let snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&crate::game_logic::GameLogic::new())
            .unwrap();
        let typed = snapshot
            .lifecycle_records
            .repair_dock
            .clone()
            .expect("typed RDCK record");
        let snapshot = round_trip(&snapshot);
        assert_eq!(
            snapshot.lifecycle_records.repair_dock.as_ref(),
            Some(&typed),
            "typed save must preserve rows"
        );
    }

    #[test]
    fn typed_transport_exit_record_round_trips() {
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
        let snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap();
        let typed = snapshot
            .lifecycle_records
            .transport_exit
            .clone()
            .expect("typed TXEB record");
        let snapshot = round_trip(&snapshot);
        assert_eq!(
            snapshot.lifecycle_records.transport_exit.as_ref(),
            Some(&typed),
            "typed save must preserve rows"
        );
    }

    #[test]
    fn typed_weapon_leech_record_round_trips() {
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
        let snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap();
        let typed = snapshot
            .lifecycle_records
            .weapon_leech
            .clone()
            .expect("typed WLCH record");
        let snapshot = round_trip(&snapshot);
        assert_eq!(
            snapshot.lifecycle_records.weapon_leech.as_ref(),
            Some(&typed),
            "typed save must preserve rows"
        );
    }

    #[test]
    fn typed_warehouse_crippling_record_round_trips() {
        let warehouse = crate::game_logic::ObjectId(7);
        let mut source = crate::game_logic::GameLogic::new();
        source.restore_warehouse_crippling_states(vec![(
            warehouse,
            generals_sim::resource_gathering::WarehouseCripplingState::new(200.0, 100, 130),
        )]);
        let snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap();
        let typed = snapshot
            .lifecycle_records
            .warehouse_crippling
            .clone()
            .expect("typed WHCR record");
        let snapshot = round_trip(&snapshot);
        assert_eq!(
            snapshot.lifecycle_records.warehouse_crippling.as_ref(),
            Some(&typed),
            "typed save must preserve rows"
        );
    }

    #[test]
    fn typed_cleanup_hazard_record_round_trips() {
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
        let snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap();
        let typed = snapshot.lifecycle_records.cleanup_hazard.clone().unwrap();
        let snapshot = round_trip(&snapshot);
        assert_eq!(
            snapshot.lifecycle_records.cleanup_hazard.as_ref(),
            Some(&typed)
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
        source.host_objects_mut().replace_power_plant_rods(
            plant,
            Some(generals_sim::object::PowerPlantRods {
                extended: true,
                done_frame: 120,
            }),
        );
        crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap()
    }

    #[test]
    fn typed_power_plant_rods_record_round_trips() {
        let snapshot = typed_power_plant_rods_snapshot();
        let typed = snapshot
            .lifecycle_records
            .power_plant_rods
            .clone()
            .expect("typed PPRD record");
        let snapshot = round_trip(&snapshot);
        assert_eq!(
            snapshot.lifecycle_records.power_plant_rods.as_ref(),
            Some(&typed),
            "typed save must preserve rows"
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
    fn typed_rebuild_hole_record_round_trips() {
        let snapshot = typed_rebuild_hole_snapshot();
        let typed = snapshot
            .lifecycle_records
            .rebuild_holes
            .clone()
            .expect("typed RHBH record");
        let snapshot = round_trip(&snapshot);
        assert_eq!(
            snapshot.lifecycle_records.rebuild_holes.as_ref(),
            Some(&typed),
            "typed save must preserve rows"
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
        object.production_doors.phases = [1, 0, 0, 0];
        object.production_doors.phase_end_frames = [140, 0, 0, 0];
        object.production_doors.hold_opens[0] = true;
        object.construction_complete_clear_frame = 90;
        crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap()
    }

    #[test]
    fn typed_production_door_record_round_trips() {
        let snapshot = typed_production_door_snapshot();
        let typed = snapshot
            .lifecycle_records
            .production_doors
            .clone()
            .expect("typed PDRP record");
        let snapshot = round_trip(&snapshot);
        assert_eq!(
            snapshot.lifecycle_records.production_doors.as_ref(),
            Some(&typed),
            "typed save must preserve rows"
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
        object.detector.next_scan_frame = 42;
        crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap()
    }

    #[test]
    fn typed_stealth_detector_record_round_trips() {
        let snapshot = typed_stealth_detector_snapshot();
        let typed = snapshot
            .lifecycle_records
            .stealth_detector
            .clone()
            .expect("typed SDEN record");
        let snapshot = round_trip(&snapshot);
        assert_eq!(
            snapshot.lifecycle_records.stealth_detector.as_ref(),
            Some(&typed),
            "typed save must preserve rows"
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
    fn typed_stealth_grant_record_round_trips() {
        let snapshot = typed_stealth_grant_snapshot();
        let typed = snapshot
            .lifecycle_records
            .stealth_grant
            .clone()
            .expect("typed STLG record");
        let snapshot = round_trip(&snapshot);
        assert_eq!(
            snapshot.lifecycle_records.stealth_grant.as_ref(),
            Some(&typed),
            "typed save must preserve rows"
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
    fn typed_helix_napalm_record_round_trips() {
        let snapshot = typed_helix_napalm_snapshot();
        let typed = snapshot
            .lifecycle_records
            .helix_napalm
            .clone()
            .expect("typed FSGM record");
        let snapshot = round_trip(&snapshot);
        assert_eq!(
            snapshot.lifecycle_records.helix_napalm.as_ref(),
            Some(&typed),
            "typed save must preserve rows"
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
    fn typed_firewall_record_round_trips() {
        let snapshot = typed_firewall_snapshot();
        let typed = snapshot
            .lifecycle_records
            .firewall
            .clone()
            .expect("typed FWAL record");
        let snapshot = round_trip(&snapshot);
        assert_eq!(
            snapshot.lifecycle_records.firewall.as_ref(),
            Some(&typed),
            "typed save must preserve rows"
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
    fn typed_angry_mob_record_round_trips() {
        let snapshot = typed_angry_mob_snapshot();
        let typed = snapshot
            .lifecycle_records
            .angry_mob
            .clone()
            .expect("typed AMOB record");
        let snapshot = round_trip(&snapshot);
        assert_eq!(
            snapshot.lifecycle_records.angry_mob.as_ref(),
            Some(&typed),
            "typed save must preserve rows"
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
    fn typed_inferno_fire_record_round_trips() {
        let snapshot = typed_inferno_fire_snapshot();
        let typed = snapshot
            .lifecycle_records
            .inferno_fire
            .clone()
            .expect("typed INFR record");
        let snapshot = round_trip(&snapshot);
        assert_eq!(
            snapshot.lifecycle_records.inferno_fire.as_ref(),
            Some(&typed),
            "typed save must preserve rows"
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
    fn typed_gps_scrambler_record_round_trips() {
        let snapshot = typed_gps_scrambler_snapshot();
        let typed = snapshot
            .lifecycle_records
            .gps_scrambler
            .clone()
            .expect("typed GPSG record");
        let snapshot = round_trip(&snapshot);
        assert_eq!(
            snapshot.lifecycle_records.gps_scrambler.as_ref(),
            Some(&typed),
            "typed save must preserve rows"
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
    fn schema81_typed_cbpd_round_trips() {
        let snapshot = carpet_bomb_snapshot();
        let typed_before = snapshot.lifecycle_records.carpet_bomb.clone().unwrap();
        let snapshot = round_trip(&snapshot);
        assert_eq!(
            snapshot.lifecycle_records.carpet_bomb.as_ref().unwrap(),
            &typed_before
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
    fn schema82_typed_nmsd_round_trips() {
        let snapshot = neutron_slow_death_snapshot();
        let typed_before = snapshot
            .lifecycle_records
            .neutron_slow_death
            .clone()
            .unwrap();
        let snapshot = round_trip(&snapshot);
        assert_eq!(
            snapshot
                .lifecycle_records
                .neutron_slow_death
                .as_ref()
                .unwrap(),
            &typed_before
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
    fn schema83_typed_subd_round_trips() {
        let snapshot = subdual_snapshot();
        let typed_before = snapshot.lifecycle_records.subdual.clone().unwrap();
        let snapshot = round_trip(&snapshot);
        assert_eq!(
            snapshot.lifecycle_records.subdual.as_ref().unwrap(),
            &typed_before
        );
    }

    #[test]
    fn schema84_typed_oclt_round_trips() {
        let mut source = crate::game_logic::GameLogic::new();
        source
            .supply_drop_zones
            .set_next_drop(crate::game_logic::ObjectId(7), 3630);
        let snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap();
        let typed_before = snapshot.lifecycle_records.supply_drops.clone().unwrap();
        let snapshot = round_trip(&snapshot);
        assert_eq!(
            snapshot.lifecycle_records.supply_drops.as_ref().unwrap(),
            &typed_before
        );
    }

    #[test]
    fn general_name_round_trips_on_its_player() {
        let mut source = crate::game_logic::GameLogic::new();
        source.add_player(crate::game_logic::Player::new(
            0,
            crate::game_logic::Team::USA,
            "USA",
            true,
        ));
        source.get_player_mut(0).unwrap().general_name = "将軍".into();
        let builder = crate::save_load::snapshot::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).unwrap();
        assert_eq!(snapshot.players[0].general_name, "将軍");
        let saved = round_trip(&snapshot);
        source.get_player_mut(0).unwrap().general_name.clear();
        builder.restore_from_snapshot(&saved, &mut source).unwrap();
        assert_eq!(source.get_player(0).unwrap().general_name, "将軍");
    }

    #[test]
    fn invalid_player_special_power_state_is_rejected_before_restore() {
        use crate::game_logic::{GameLogic, Player, Team};

        let mut source = GameLogic::new();
        source.add_player(Player::new(1, Team::USA, "USA", true));
        source.get_player_mut(1).unwrap().general_name = "current".into();
        let builder = crate::save_load::snapshot::SnapshotBuilder::new();
        let mut duplicate = builder.create_world_snapshot(&source).unwrap();
        duplicate.players.push(duplicate.players[0].clone());
        let mut nonfinite = builder.create_world_snapshot(&source).unwrap();
        nonfinite.players[0].general_name = "corrupt".into();
        nonfinite.players[0].authored_special_power_timers.insert("power".into(), f32::INFINITY);
        for (snapshot, expected_error) in [
            (duplicate, "duplicate saved player"),
            (nonfinite, "non-finite special-power timer"),
        ] {
            let encoded = bincode_legacy::serialize(&snapshot).unwrap();
            let error = decode_bincode_world_snapshot(&encoded).unwrap_err();
            assert!(error.to_string().contains(expected_error), "{error}");
            let error = builder.restore_from_snapshot(&snapshot, &mut source).unwrap_err();
            assert!(error.to_string().contains(expected_error), "{error}");
            assert_eq!(source.get_player(1).unwrap().general_name, "current");
        }
    }

    #[test]
    fn schema86_typed_pdls_round_trips() {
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
        let snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap();
        let typed_before = snapshot.lifecycle_records.point_defense.clone().unwrap();
        let snapshot = round_trip(&snapshot);
        assert_eq!(
            snapshot.lifecycle_records.point_defense.as_ref().unwrap(),
            &typed_before
        );
    }

    #[test]
    fn schema87_typed_mcrt_round_trips() {
        let mut source = crate::game_logic::GameLogic::new();
        source
            .host_money_crates
            .register_supply_drop_crate(crate::game_logic::ObjectId(42));
        source
            .host_money_crates
            .register_salvage_crate(crate::game_logic::ObjectId(43), 50);
        source.host_money_crates.pickups = 2;
        let snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap();
        let typed_before = snapshot.lifecycle_records.money_crates.clone().unwrap();
        let snapshot = round_trip(&snapshot);
        assert_eq!(
            snapshot.lifecycle_records.money_crates.as_ref().unwrap(),
            &typed_before
        );
    }

    #[test]
    fn schema88_typed_dscr_round_trips() {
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
        let snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap();
        let typed_before = snapshot.lifecycle_records.dynamic_shroud.clone().unwrap();
        let snapshot = round_trip(&snapshot);
        assert_eq!(
            snapshot.lifecycle_records.dynamic_shroud.as_ref().unwrap(),
            &typed_before
        );
    }

    fn round_trip_records(
        seed: impl FnOnce(&mut crate::save_load::snapshot::LifecycleRecordSnapshots),
    ) -> crate::save_load::snapshot::LifecycleRecordSnapshots {
        let source = crate::game_logic::GameLogic::new();
        let mut snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap();
        seed(&mut snapshot.lifecycle_records);
        round_trip(&snapshot).lifecycle_records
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
    fn direct_battle_plans_round_trips() {
        let sample = schema89_bppl_sample();
        let records = round_trip_records(|records| {
            records.battle_plans = Some(sample.clone());
        });
        assert_eq!(records.battle_plans, Some(sample));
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
    fn direct_dock_queues_round_trips() {
        let sample = schema90_dckq_sample();
        let records = round_trip_records(|records| {
            records.dock_queues = Some(sample.clone());
        });
        assert_eq!(records.dock_queues, Some(sample));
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
    fn direct_garrison_firepoint_round_trips() {
        let sample = schema91_gfpt_sample();
        let records = round_trip_records(|records| {
            records.garrison_firepoint = Some(sample.clone());
        });
        assert_eq!(records.garrison_firepoint, Some(sample));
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
    fn direct_jet_ai_round_trips() {
        let sample = schema95_jtai_sample();
        let records = round_trip_records(|records| {
            records.jet_ai = Some(sample.clone());
        });
        assert_eq!(records.jet_ai, Some(sample));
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
    fn direct_chinook_ai_round_trips() {
        let sample = schema96_chnk_sample();
        let records = round_trip_records(|records| {
            records.chinook_ai = Some(sample.clone());
        });
        assert_eq!(records.chinook_ai, Some(sample));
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
    fn direct_hacker_income_round_trips() {
        let sample = schema97_hkin_sample();
        let records = round_trip_records(|records| {
            records.hacker_income = Some(sample.clone());
        });
        assert_eq!(records.hacker_income, Some(sample));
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
            geometries: Vec::new(),
            motions: Vec::new(),
            actor_templates: Vec::new(),
        }
    }

    #[test]
    fn projectile_record_round_trips() {
        use crate::save_load::snapshot::combat_projectile_persist::CombatContinuationSnapshot;

        let sample = CombatContinuationSnapshot {
            flights: schema98_cprj_sample(),
            effects: None,
        };
        let records = round_trip_records(|records| {
            records.combat_projectile = Some(sample.clone());
        });
        assert_eq!(records.combat_projectile, Some(sample));
    }

    fn schema99_pcoi_sample()
    -> crate::save_load::snapshot::partition_continuation_persist::PartitionContinuationRecordSnapshot {
        crate::save_load::snapshot::partition_continuation_persist::PartitionContinuationRecordSnapshot {
            modules: Vec::new(),
            cells: Vec::new(),
            dirty: Vec::new(),
            observations: Vec::new(),
            scalar_stamps: Vec::new(),
            scalar_cells: None,
        }
    }

    #[test]
    fn partition_record_round_trips() {
        let sample = schema99_pcoi_sample();
        let records = round_trip_records(|records| {
            records.partition_continuation = Some(sample.clone());
        });
        assert_eq!(records.partition_continuation, Some(sample));
    }

    fn native_lifecycle_sample()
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
                    initial_transport_payload_created: false,
                },
            ],
        }
    }

    #[test]
    fn native_lifecycle_round_trips_as_a_direct_record() {
        let sample = native_lifecycle_sample();
        let records = round_trip_records(|records| {
            records.native_lifecycle = Some(sample.clone());
        });
        assert_eq!(records.native_lifecycle, Some(sample));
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
    fn control_group_record_round_trips() {
        let sample = schema103_hsqd_sample();
        let records = round_trip_records(|records| {
            records.hotkey_squads = Some(sample.clone());
        });
        assert_eq!(records.hotkey_squads, Some(sample));
    }

    #[test]
    fn schema104_106_typed_btry_wsfl_sabl_round_trips() {
        use crate::save_load::snapshot::{
            ability_hijack_persist::AbilityHijackRecordSnapshot,
            weapon_set_persist::{WeaponSetObjectSnapshot, WeaponSetRecordSnapshot},
        };
        use crate::game_logic::{ObjectId, Team};
        use generals_sim::combat::booby_trap::{
            BoobyTrapPlanterFrameSnapshot, BoobyTrapPlantSnapshot, BoobyTrapRecordSnapshot,
        };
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
        let records = round_trip_records(|records| {
            records.booby_traps = Some(btry.clone());
            records.weapon_sets = Some(wsfl.clone());
            records.ability_hijack = Some(sabl.clone());
        });
        assert_eq!(records.booby_traps, Some(btry));
        assert_eq!(records.ability_hijack, Some(sabl));
        assert_eq!(records.weapon_sets, Some(wsfl));
    }

    #[test]
    fn schema107_typed_dpls_round_trips() {
        use crate::game_logic::host_paradrop::{HostParadropKind, HostParadropPhase};
        use crate::game_logic::{ObjectId, Team};
        use crate::save_load::snapshot::deliver_payload_persist::{
            DeliverPayloadRecordSnapshot, ParadropMissionSnapshot,
        };
        let sample = DeliverPayloadRecordSnapshot {
            paradrop_next_id: 1,
            paradrop_missions: vec![ParadropMissionSnapshot {
                id: 0,
                kind: HostParadropKind::AmericaParadrop,
                source_object: ObjectId(7),
                transport_object_id: Some(crate::game_logic::ObjectId(19)),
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
        let records = round_trip_records(|records| {
            records.deliver_payloads = Some(sample.clone());
        });
        assert_eq!(records.deliver_payloads, Some(sample));
    }

    #[test]
    fn schema108_109_typed_msrt_sckp_round_trips() {
        use crate::game_logic::host_checkpoint_update::CheckpointDoorAnim;
        use crate::game_logic::{ObjectId, Player, Team};
        use crate::save_load::snapshot::module_runtime_persist::{
            CheckpointSnapshot, ModuleRuntimeRecordSnapshot,
        };
        use crate::save_load::snapshot::score_keeper_persist::{
            ScoreKeeperPlayerSnapshot, ScoreKeeperRecordSnapshot,
        };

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
                history: player.statistics.score_keeper().snapshot(),
            }],
        };
        let records = round_trip_records(|records| {
            records.module_runtimes = Some(msrt.clone());
            records.score_keeper = Some(sckp.clone());
        });
        assert_eq!(records.module_runtimes, Some(msrt));
        assert_eq!(records.score_keeper, Some(sckp));
    }

    #[test]
    fn schema110_typed_brbh_round_trips() {
        use crate::game_logic::ObjectId;
        use crate::save_load::snapshot::bridge_behavior_persist::BridgeBehaviorRecordSnapshot;
        use generals_sim::bridge_behavior::{
            BridgeRegistrySnapshot, BridgeSpanEntrySnapshot, BridgeSpanSnapshot,
        };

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
        let records = round_trip_records(|records| {
            records.bridge_behavior = Some(brbh.clone());
        });
        assert_eq!(records.bridge_behavior, Some(brbh));
    }
}
