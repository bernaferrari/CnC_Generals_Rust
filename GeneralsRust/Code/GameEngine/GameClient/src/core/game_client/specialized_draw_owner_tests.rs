mod specialized_draw_owner {
    use super::*;

    fn tank_entry(id: u32, position: [f32; 3]) -> PresentationDrawableSync {
        let mut entry = presentation_drawable_sync_for_test(
            id,
            1,
            "AmericaTankCrusader",
            true,
            false,
            position,
            0.0,
        );
        entry.draw_module_names = Arc::new(vec!["W3DTankDraw".to_string()]);
        entry
    }

}

mod specialized_draw_projection {
    use super::*;

    #[test]
    fn non_ascii_mesh_leaf_is_rejected_without_utf8_slicing() {
        crate::test_support::ensure_ambient_host();
        let snapshot = PresentationSpecializedDrawSnapshot {
            kind: PresentationSpecializedDrawKind::Tank,
            module_name: "W3DTankDraw".into(),
            object_id: 0,
            tread_uv: 0.25,
            tread_uv_right: 0.75,
            wheel_angle: 0.0,
            laser_width: 0.5,
            debris_state: 0,
            debris_anim_time: 0.0,
            model_name: String::new(),
            science_hidden: false,
        };
        for name in ["A.TREADéS", "A.ééé", "A.道路TREADSL", "A.TREA💥"] {
            assert_eq!(snapshot.tread_uv_for_mesh(name), None);
        }
        assert_eq!(snapshot.tread_uv_for_mesh("A.treadsl"), Some([0.25, 0.0]));
        assert_eq!(snapshot.tread_uv_for_mesh("A.TREADSR"), Some([0.75, 0.0]));
    }

    #[test]
    fn persistent_fx_receives_preceding_pose_not_new_snapshot_pose() {
        crate::test_support::ensure_ambient_host();
        let mut entry = presentation_drawable_sync_for_test(
            910_041,
            1,
            "AmericaTruck",
            true,
            false,
            [10.0, 0.0, 1.0],
            0.5,
        );
        let context = live_host_tick_from_sync(&entry, Some(([0.0; 3], 0.0)), false);
        assert_eq!(context.vel_mag_sq, 100.0);
        assert_eq!(context.physics.speed, 10.0);
        assert_eq!(context.physics.turning, 0.5);
        assert!(context.physics.is_motive);
        assert!(context.physics.airborne);
        entry.position = [10.0, 0.0, 0.0];
        let initial = live_host_tick_from_sync(&entry, None, false);
        assert_eq!(initial.physics.speed, 0.0);
        assert_eq!(initial.physics.turning, 0.0);
        assert!(!initial.physics.is_motive);
    }

}

#[test]
fn specialized_draw_owner_snapshot_iterator_rejects_foreign_epoch() {
    crate::test_support::ensure_ambient_host();
    let mut client = GameClient::new().unwrap();
    let mut entry = presentation_drawable_sync_for_test(
        910_050,
        2,
        "AmericaTankCrusader",
        true,
        false,
        [0.0; 3],
        0.0,
    );
    entry.draw_module_names = Arc::new(vec!["W3DTankDraw".into()]);
    client.sync_presentation_drawables([entry]).unwrap();
    assert_eq!(client.presentation_specialized_draw_snapshots(1).count(), 0);
    let mut owned = client.presentation_specialized_draw_snapshots(2);
    let (id, snapshot) = owned.next().unwrap();
    assert_eq!(id, 910_050);
    assert_eq!(snapshot.object_id, id);
    assert!(owned.next().is_none());
    assert_eq!(client.presentation_specialized_draw_snapshots(0).count(), 0);
}
