use crate::game_logic::{GameLogic, HostGeometryInfo, HostGeometryType, Team, ThingTemplate};
use crate::save_load::SnapshotBuilder;

#[test]
fn actual_bincode_world_keeps_copied_mutable_shape_and_same_id_peer_reset_is_inert() {
    crate::game_logic::game_logic::pose_owner_tests::isolated_at(
        module_path!(),
        "actual_bincode_world_keeps_copied_mutable_shape_and_same_id_peer_reset_is_inert",
        || {
            let mut owner = GameLogic::new();
            let mut peer = GameLogic::new();
            for world in [&mut owner, &mut peer] {
                world
                    .definitions.templates
                    .insert("MutableShape".into(), ThingTemplate::new("MutableShape"));
            }
            let id = owner
                .create_object("MutableShape", Team::USA, glam::Vec3::new(10., 2., 15.))
                .unwrap();
            let other = peer
                .create_object("MutableShape", Team::USA, glam::Vec3::ZERO)
                .unwrap();
            assert_eq!(id, other);
            owner.host_object_mut(id).unwrap().motion.pathfind_layer = 3;
            let shape = HostGeometryInfo {
                geom_type: HostGeometryType::Box,
                is_small: false,
                height: -0.0,
                major_radius: 30.,
                minor_radius: 9.,
                authored: true,
            };
            owner.set_fixture_object_geometry(id, shape.to_host_geometry());
            let copied = owner.host_object(id).unwrap().thing().geometry.clone();
            // Actual rebuild-hole producer uses this exact whole-geometry copy.
            peer.set_fixture_object_geometry(other, copied);
            assert_eq!(*peer.host_object(other).unwrap().geometry_info(), shape);
            let builder = SnapshotBuilder::new();
            let snapshot = builder.create_world_snapshot(&owner).unwrap();
            let bytes = generals_save::codec::encode(&snapshot).unwrap();
            let decoded =
                crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
            let mut restored = GameLogic::new();
            restored
                .definitions.templates
                .insert("MutableShape".into(), ThingTemplate::new("MutableShape"));
            builder
                .restore_from_snapshot(&decoded, &mut restored)
                .unwrap();
            let restored_shape = restored.host_object(id).unwrap().geometry_info();
            assert_eq!(*restored_shape, shape);
            assert_eq!(restored.host_object(id).unwrap().motion.pathfind_layer, 3);
            assert_eq!(peer.host_object(other).unwrap().motion.pathfind_layer, 1);
            assert_eq!(restored_shape.height.to_bits(), (-0.0f32).to_bits());
            assert_eq!(
                restored.host_object(id).unwrap().get_position(),
                glam::Vec3::new(10., 2., 15.)
            );
            peer.reset();
            drop(peer);
            assert_eq!(*owner.host_object(id).unwrap().geometry_info(), shape);
            assert_eq!(*restored.host_object(id).unwrap().geometry_info(), shape);
        },
    );
}

#[test]
fn malformed_typed_geometry_rejects_before_receiver_mutation() {
    let mut source = GameLogic::new();
    source.definitions.templates.insert(
        "GeometryRecord".into(),
        ThingTemplate::new("GeometryRecord"),
    );
    let id = source
        .create_object("GeometryRecord", Team::USA, glam::Vec3::ZERO)
        .unwrap();
    let builder = SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&source).unwrap();
    snapshot
        .objects
        .get_mut(&id)
        .unwrap()
        .lifecycle
        .geometry_shape
        .as_mut()
        .unwrap()
        .minor_radius = f32::NAN;
    let bytes = generals_save::codec::encode(&snapshot).unwrap();
    let decode_error = super::decode_bincode_world_snapshot(&bytes).unwrap_err();
    assert!(decode_error.to_string().contains("invalid shape extent"));

    let mut receiving = GameLogic::new();
    receiving.timing.frame = 913;
    let error = builder
        .restore_from_snapshot(&snapshot, &mut receiving)
        .unwrap_err();
    assert!(
        error.to_string().contains("invalid shape extent"),
        "{error}"
    );
    assert_eq!(receiving.timing.frame, 913);
    assert!(receiving.objects.registered_is_empty());
}

#[test]
fn invalid_current_layer_rejects_before_receiver_mutation() {
    let mut source = GameLogic::new();
    source
        .definitions.templates
        .insert("LayerOwner".into(), ThingTemplate::new("LayerOwner"));
    let id = source
        .create_object("LayerOwner", Team::USA, glam::Vec3::ZERO)
        .unwrap();
    source.host_object_mut(id).unwrap().motion.pathfind_layer = 3;
    let builder = SnapshotBuilder::new();
    let mut snapshot = builder.create_world_snapshot(&source).unwrap();
    snapshot
        .objects
        .get_mut(&id)
        .unwrap()
        .lifecycle
        .current_layer = Some(u8::MAX);
    let bytes = generals_save::codec::encode(&snapshot).unwrap();
    let decode_error = super::decode_bincode_world_snapshot(&bytes).unwrap_err();
    assert!(decode_error.to_string().contains("Object current layer"));

    let mut receiving = GameLogic::new();
    receiving.timing.frame = 913;
    let error = builder
        .restore_from_snapshot(&snapshot, &mut receiving)
        .unwrap_err();
    assert!(
        error.to_string().contains("Object current layer"),
        "{error}"
    );
    assert_eq!(receiving.timing.frame, 913);
    assert!(receiving.objects.registered_is_empty());
}

#[test]
fn saved_transport_exit_deadline_replaces_the_receiving_clock() {
    let template = "AmericaVehicleHumvee";
    let mut source = GameLogic::new();
    let mut receiving = GameLogic::new();
    for world in [&mut source, &mut receiving] {
        world
            .definitions.templates
            .insert(template.into(), ThingTemplate::new(template));
    }
    let id = source
        .create_object(template, Team::USA, glam::Vec3::ZERO)
        .unwrap();
    let peer = receiving
        .create_object(template, Team::USA, glam::Vec3::ZERO)
        .unwrap();
    assert_eq!(id, peer);
    let builder = SnapshotBuilder::new();
    for deadline in [88, 0] {
        receiving.host_object_mut(id).unwrap().transit.passengers.frame_exit_not_busy = 117;
        source.host_object_mut(id).unwrap().transit.passengers.frame_exit_not_busy = deadline;
        let snapshot = builder.create_world_snapshot(&source).unwrap();
        let bytes = snapshot.to_bytes().unwrap();
        let decoded = super::WorldSnapshot::from_bytes(&bytes).unwrap();
        builder
            .restore_from_snapshot(&decoded, &mut receiving)
            .unwrap();
        let object = receiving.host_object(id).unwrap();
        assert_eq!(object.transit.passengers.frame_exit_not_busy, deadline);
        assert_eq!(object.is_transport_exit_busy(87), deadline == 88);
        assert!(!object.is_transport_exit_busy(88));
    }
}
