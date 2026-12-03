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

pub(super) fn validate_typed_lifecycle_input(snapshot: &WorldSnapshot) -> SaveLoadResult<()> {
    if !snapshot.lifecycle_tail.is_empty() {
        return Err(SaveLoadError::Serialization(
            "detached positional lifecycle records are unsupported".into(),
        ));
    }
    snapshot.lifecycle_footers.validate()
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

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(snapshot: &WorldSnapshot) -> WorldSnapshot {
        let bytes = bincode_legacy::serialize(snapshot).unwrap();
        let decoded = decode_bincode_world_snapshot(&bytes).unwrap();
        assert!(decoded.lifecycle_tail.is_empty());
        decoded
    }

    #[test]
    fn typed_prefix_round_trips() {
        let snapshot = WorldSnapshot::default();
        let typed = snapshot.lifecycle_records.clone();
        let snapshot = round_trip(&snapshot);

        assert_eq!(snapshot.lifecycle_records, typed);
    }

    #[test]
    fn restore_rejects_positional_records_before_mutation() {
        let builder = SnapshotBuilder::new();
        let mut receiving = crate::game_logic::GameLogic::new();
        let mut snapshot = builder.create_world_snapshot(&receiving).unwrap();
        let detached = b"CPRJ".to_vec();
        snapshot.lifecycle_tail = detached.clone();

        let error = builder
            .restore_from_snapshot(&snapshot, &mut receiving)
            .unwrap_err();

        assert!(
            error
                .to_string()
                .contains("detached positional lifecycle records are unsupported"),
            "{error}"
        );
        assert_eq!(snapshot.lifecycle_tail, detached);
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
            crate::game_logic::host_supply_gather::WarehouseCripplingState {
                last_health: 200.0,
                healing_suppressed_until_frame: 100,
                next_healing_frame: 130,
            },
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
        let object = source.host_object_mut(plant).unwrap();
        object.power_plant_rods_extended = true;
        object.power_plant_rods_done_frame = 120;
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
        object.production_door_phases = [1, 0, 0, 0];
        object.production_door_phase_end_frames = [140, 0, 0, 0];
        object.production_door_hold_open = true;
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
        object.next_detection_scan_frame = 42;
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
    fn typed_turret_aim_record_round_trips() {
        let snapshot = typed_turret_aim_snapshot();
        let typed = snapshot
            .lifecycle_records
            .turret_aim
            .clone()
            .expect("typed TRAI record");
        let snapshot = round_trip(&snapshot);
        assert_eq!(
            snapshot.lifecycle_records.turret_aim.as_ref(),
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
    fn schema85_typed_pgnm_round_trips() {
        let mut source = crate::game_logic::GameLogic::new();
        source.add_player(crate::game_logic::Player::new(
            0,
            crate::game_logic::Team::USA,
            "USA",
            true,
        ));
        source.get_player_mut(0).unwrap().general_name = "将軍".into();
        let snapshot = crate::save_load::snapshot::SnapshotBuilder::new()
            .create_world_snapshot(&source)
            .unwrap();
        let typed_before = snapshot
            .lifecycle_records
            .player_general_names
            .clone()
            .unwrap();
        let snapshot = round_trip(&snapshot);
        assert_eq!(
            snapshot
                .lifecycle_records
                .player_general_names
                .as_ref()
                .unwrap(),
            &typed_before
        );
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
    fn schema89_typed_bppl_round_trips() {
        let sample = schema89_bppl_sample();
        let records = round_trip_records(|records| {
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
    fn schema90_typed_dckq_round_trips() {
        let sample = schema90_dckq_sample();
        let records = round_trip_records(|records| {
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
    fn schema91_typed_gfpt_round_trips() {
        let sample = schema91_gfpt_sample();
        let records = round_trip_records(|records| {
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
    fn schema95_typed_jtai_round_trips() {
        let sample = schema95_jtai_sample();
        let records = round_trip_records(|records| {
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
    fn schema96_typed_chnk_round_trips() {
        let sample = schema96_chnk_sample();
        let records = round_trip_records(|records| {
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
    fn schema97_typed_hkin_round_trips() {
        let sample = schema97_hkin_sample();
        let records = round_trip_records(|records| {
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
    fn schema98_typed_cprj_round_trips() {
        let sample = schema98_cprj_sample();
        let records = round_trip_records(|records| {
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
    fn schema99_typed_pcoi_round_trips() {
        let sample = schema99_pcoi_sample();
        let records = round_trip_records(|records| {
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
    fn schema100_typed_nlfc_round_trips() {
        let sample = schema100_nlfc_sample();
        let records = round_trip_records(|records| {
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
    fn schema101_typed_ndie_round_trips() {
        let sample = schema101_ndie_sample();
        let records = round_trip_records(|records| {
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
    fn schema102_typed_spcd_round_trips() {
        let sample = schema102_spcd_sample();
        let records = round_trip_records(|records| {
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
    fn schema103_typed_hsqd_round_trips() {
        let sample = schema103_hsqd_sample();
        let records = round_trip_records(|records| {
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
    fn schema104_106_typed_btry_wsfl_sabl_round_trips() {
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
        let records = round_trip_records(|records| {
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
    fn schema107_typed_dpls_round_trips() {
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
        let records = round_trip_records(|records| {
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
    fn schema108_109_typed_msrt_sckp_round_trips() {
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
        let records = round_trip_records(|records| {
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
    fn schema110_typed_brbh_round_trips() {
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
        let records = round_trip_records(|records| {
            records.bridge_behavior = Some(LifecycleRecordSnapshot::bridge_behavior(2, brbh.clone()));
        });
        let typed = records.bridge_behavior.as_ref().unwrap();
        let LifecycleRecordPayload::BridgeBehavior(payload) = &typed.payload else {
            panic!("BRBH must lift to typed state")
        };
        assert_eq!(payload, &brbh);
    }

    #[test]
    fn schema111_typed_tmai_round_trips_preserving_record_version() {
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
        let records = round_trip_records(|records| {
            records.ai_teams = Some(LifecycleRecordSnapshot::ai_teams(11, tmai.clone()));
        });
        let typed = records.ai_teams.as_ref().unwrap();
        assert_eq!(typed.version, 11);
        let LifecycleRecordPayload::AiTeams(payload) = &typed.payload else {
            panic!("TMAI must lift to typed state")
        };
        assert_eq!(payload, &tmai);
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
    fn schema112_typed_oxfr_round_trips_preserving_record_versions() {
        use crate::save_load::snapshot::{LifecycleRecordPayload, LifecycleRecordSnapshot};

        for version in [4, 5, 6, 7, 8, 9, 13] {
            let sample = schema112_oxfr_sample(version);
            let expected =
                crate::save_load::snapshot::object_module_xfer_persist::encode_typed_payload(
                    version, &sample,
                )
                .unwrap();
            let records = round_trip_records(|records| {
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
    fn schema113_typed_oxob_round_trips_preserving_record_versions() {
        use crate::save_load::snapshot::{LifecycleRecordPayload, LifecycleRecordSnapshot};

        for version in [27, 28] {
            let sample = schema113_oxob_sample(version);
            let expected =
                crate::save_load::snapshot::object_xfer_persist::encode_typed_payload(
                    version, &sample,
                )
                .unwrap();
            let records = round_trip_records(|records| {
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
}
