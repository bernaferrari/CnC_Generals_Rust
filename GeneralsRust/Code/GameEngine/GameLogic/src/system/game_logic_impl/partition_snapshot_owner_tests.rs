use crate::common::Coord3D;
use crate::system::shroud_manager::ShroudManager;

fn manager() -> ShroudManager {
    let mut owner = ShroudManager::new();
    owner
        .init_shroud_grid_at_origin_with_cell_size([110., -230.], 80., 40., 20.)
        .unwrap();
    owner
}

#[test]
fn partition_snapshot_restores_signed_cell_levels_and_delayed_reveals_on_receiving_grid() {
    let mut source = manager();
    let position = Coord3D::new(120., -220., 0.);
    source.do_shroud_reveal(&position, 20., 2);
    source.queue_undo_shroud_reveal(&position, 20., 2, 30, 0);

    // PartitionCell::xfer (PartitionManager.cpp:1488) persists signed shorts.
    let mut saved = source.snapshot_state();
    let cell = &mut saved.grid.as_mut().unwrap().cells[0];
    cell.current_shroud[0] = -2;
    cell.active_shroud_level[0] = 3;
    source.replace_state_owned(&saved, 7).unwrap();

    let mut receiving = manager();
    let mut peer = ShroudManager::new();
    peer.init_shroud_grid_at_origin_with_cell_size([-90., 50.], 80., 40., 10.)
        .unwrap();
    let peer_before = peer.snapshot_state();

    assert_ne!(receiving.snapshot_state(), saved);
    receiving.replace_state_owned(&saved, 23).unwrap();
    assert_eq!(receiving.snapshot_state(), saved);
    assert_eq!(receiving.grid_world_origin(), Some([110., -230.]));
    assert_eq!(receiving.grid_dimensions(), Some((5, 3, 20.)));
    for frame in [30, 31] {
        source.process_pending_undo_shroud_reveals(frame);
        receiving.process_pending_undo_shroud_reveals(frame);
        let restored = receiving.snapshot_state();
        assert_eq!(restored, source.snapshot_state());
        assert_eq!(
            restored.pending_undo_shroud_reveals.len(),
            usize::from(frame == 30)
        );
    }
    assert_eq!(peer.snapshot_state(), peer_before);
    assert_eq!(peer.grid_world_origin(), Some([-90., 50.]));
}

#[test]
fn malformed_partition_snapshots_preserve_receiving_geometry_and_reveal_queue() {
    let mut receiving = manager();
    receiving.queue_undo_shroud_reveal(&Coord3D::new(120., -220., 0.), 20., 2, 30, 0);
    let before = receiving.snapshot_state();

    let mut cases = Vec::new();
    for cell_size in [f32::NAN, f32::INFINITY, 0., 21.] {
        let mut bad = before.clone();
        bad.grid.as_mut().unwrap().cell_size = cell_size;
        cases.push(bad);
    }
    let mut short_grid = before.clone();
    short_grid.grid.as_mut().unwrap().cells.pop();
    cases.push(short_grid);
    let mut wrong_dimensions = before.clone();
    wrong_dimensions.grid.as_mut().unwrap().width += 1;
    cases.push(wrong_dimensions);
    let mut bad_sighting = before.clone();
    bad_sighting.pending_undo_shroud_reveals[0].where_pos[0] = f32::NAN;
    cases.push(bad_sighting);
    for bad in cases {
        assert!(receiving.replace_state_owned(&bad, 23).is_err());
        assert_eq!(receiving.snapshot_state(), before);
        assert_eq!(receiving.grid_world_origin(), Some([110., -230.]));
        assert_eq!(receiving.grid_dimensions(), Some((5, 3, 20.)));
    }
}

#[test]
fn empty_partition_snapshot_keeps_mapless_recipient_without_geometry() {
    let saved = ShroudManager::new().snapshot_state();
    let mut receiving = ShroudManager::new();
    receiving.replace_state_owned(&saved, 23).unwrap();
    assert_eq!(receiving.snapshot_state(), saved);
    assert!(!receiving.has_shroud_grid());
    assert_eq!(receiving.grid_world_origin(), None);
}
