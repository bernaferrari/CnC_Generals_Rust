//! Prop-shroud, CRC, and sight-terrain ray tests extracted from `shroud.rs`.

use super::*;

#[cfg(test)]
mod receiving_prop_shroud_tests {
    use super::super::*;
    #[test]
    fn prop_samples_four_actual_offset_cells_and_keeps_peer_isolated() {
        use crate::object::ObjectShroudStatus;
        let mut first = ShroudManager::new();
        let mut peer = ShroudManager::new();
        for owner in [&mut first, &mut peer] {
            owner
                .init_shroud_grid_at_origin_with_cell_size([100.0, -100.0], 40.0, 40.0, 10.0)
                .unwrap();
        }
        let position = Coord3D {
            x: 115.0,
            y: -85.0,
            z: 0.0,
        };
        assert_eq!(
            first.prop_shroud_status(0, &position),
            Some(ObjectShroudStatus::Shrouded)
        );
        let cells = [(1, 1), (2, 1), (2, 2), (1, 2)];
        first
            .shroud_grid
            .as_mut()
            .unwrap()
            .get_cell_mut(1, 1)
            .unwrap()
            .add_looker(0);
        assert_eq!(
            first.prop_shroud_status(0, &position),
            Some(ObjectShroudStatus::PartialClear)
        );
        for &(x, y) in &cells[1..] {
            first
                .shroud_grid
                .as_mut()
                .unwrap()
                .get_cell_mut(x, y)
                .unwrap()
                .add_looker(0);
        }
        assert_eq!(
            first.prop_shroud_status(0, &position),
            Some(ObjectShroudStatus::Clear)
        );
        assert_eq!(
            peer.prop_shroud_status(0, &position),
            Some(ObjectShroudStatus::Shrouded)
        );
        for &(x, y) in &cells {
            first
                .shroud_grid
                .as_mut()
                .unwrap()
                .get_cell_mut(x, y)
                .unwrap()
                .remove_looker(0);
        }
        assert_eq!(
            first.prop_shroud_status(0, &position),
            Some(ObjectShroudStatus::Fogged)
        );
        drop(peer);
        assert_eq!(
            first.prop_shroud_status(0, &position),
            Some(ObjectShroudStatus::Fogged)
        );
        assert_eq!(ShroudManager::new().prop_shroud_status(0, &position), None);
    }

    #[test]
    fn shroud_write_crc_matches_the_native_transfer_for_every_player() {
        use game_engine::common::crc::WordCrc;
        let mut mgr = ShroudManager::new();
        mgr.init_shroud_grid(90., 60.);
        let grid = mgr.shroud_grid.as_mut().unwrap();
        let mut expected = WordCrc::new();
        for (index, cell) in grid.cells.iter_mut().enumerate() {
            for (player, level) in cell.shroud_levels.iter_mut().enumerate() {
                level.current_shroud = -(index as i32) - player as i32;
                level.active_shroud_level = player as i32 * 101;
                let mut pair = [0; 4];
                pair[..2].copy_from_slice(&(level.current_shroud as i16).to_ne_bytes());
                pair[2..].copy_from_slice(&(level.active_shroud_level as i16).to_ne_bytes());
                expected.update(&pair);
            }
            expected.update(&((index % grid.width) as i16).to_ne_bytes());
            expected.update(&((index / grid.width) as i16).to_ne_bytes());
        }
        let mut actual = WordCrc::new();
        mgr.write_crc(&mut actual);
        assert_eq!(actual.digest(), expected.digest());
    }

    #[test]
    fn shroud_write_crc_detects_cell_looker_and_shrouder_changes() {
        use game_engine::common::crc::WordCrc;

        let mut a = ShroudManager::new();
        let mut b = ShroudManager::new();
        a.init_shroud_grid(120.0, 120.0);
        b.init_shroud_grid(120.0, 120.0);

        let digest = |mgr: &ShroudManager| {
            let mut crc = WordCrc::new();
            mgr.write_crc(&mut crc);
            crc.digest()
        };

        let base = digest(&a);
        assert_eq!(base, digest(&b));
        assert_ne!(base, 0);

        b.shroud_grid
            .as_mut()
            .unwrap()
            .get_cell_mut(1, 1)
            .unwrap()
            .add_looker(0);
        let after_looker = digest(&b);
        assert_ne!(after_looker, base);

        b.shroud_grid
            .as_mut()
            .unwrap()
            .get_cell_mut(1, 1)
            .unwrap()
            .add_shrouder(0);
        assert_ne!(digest(&b), after_looker);
    }
}

#[test]
fn hillside_scout_ramp_aircraft_and_delayed_unlook_are_independent() {
    let mut m = ShroudManager::new();
    m.init_shroud_grid_at_origin_with_cell_size([0., 0.], 100., 60., 10.)
        .unwrap();
    m.sample_sight_terrain(|x, y| {
        if y < 20. {
            (if x < 40. { 0. } else { 24. }, (40.0..50.).contains(&x))
        } else {
            (((x - 15.) * 0.4).clamp(0., 24.), false)
        }
    });
    let low = Coord3D::new(15., 5., 0.);
    let high = Coord3D::new(65., 5., 24.);
    m.object_look(&low, 70., 1);
    assert!(m.is_position_visible(0, &low));
    assert!(!m.is_position_visible(0, &high));
    m.object_look(&high, 70., 2);
    assert!(m.is_position_visible(1, &low));
    m.object_look(&Coord3D::new(15., 45., 0.), 70., 4);
    assert!(m.is_position_visible(2, &Coord3D::new(65., 45., 20.)));
    m.object_look(&Coord3D::new(15., 5., 50.), 70., 8);
    assert!(m.is_position_visible(3, &high));
    m.do_shroud_reveal(&high, 10., 1);
    m.queue_object_unlook(&low, 70., 1, 3, 0);
    let snap = m.snapshot_state();
    m.replace_state_owned(&snap, 0).unwrap();
    m.process_pending_undo_shroud_reveals(4);
    assert!(!m.is_position_visible(0, &low));
    assert!(m.is_position_visible(0, &high));
    m.undo_shroud_reveal(&high, 10., 1);
    assert!(!m.is_position_visible(0, &high));
}

#[test]
fn sight_tiles_match_individual_rays_at_cliffs_edges_and_altitude() {
    fn map() -> ShroudManager {
        let mut m = ShroudManager::new();
        m.init_shroud_grid_at_origin_with_cell_size([0., 0.], 330., 210., 10.).unwrap();
        m.sample_sight_terrain(|x, y| {
            let ridge = x >= 160. && y >= 80.;
            (if ridge { 18. } else { 0. }, ridge)
        });
        m
    }
    let mut fast = map();
    let mut reference = map();
    let terrain = reference.shroud_grid.as_mut().unwrap().sight_terrain.as_mut().unwrap();
    Arc::get_mut(terrain).unwrap().blocking_heights.fill(f32::INFINITY);
    for (x, y, z) in [(5., 5., 0.), (155., 75., 0.), (155., 75., 30.), (325., 205., 0.)] {
        let pos = Coord3D::new(x, y, z);
        for m in [&mut fast, &mut reference] {
            m.object_look(&pos, 90., 5);
            m.queue_object_unlook(&pos, 90., 5, 1, 0);
        }
        for frame in [0, 2] {
            for m in [&mut fast, &mut reference] {
                m.process_pending_undo_shroud_reveals(frame);
            }
            for row in 0..21 {
                for col in 0..33 {
                    let p = Coord3D::new(col as f32 * 10. + 5., row as f32 * 10. + 5., 0.);
                    for player in [0, 2] {
                        assert_eq!(fast.is_position_visible(player, &p), reference.is_position_visible(player, &p));
                    }
                }
            }
        }
    }
}

#[test]
fn climbing_a_smooth_crest_opens_the_valley_but_not_the_next_ridge() {
    let mut m = ShroudManager::new();
    m.init_shroud_grid_at_origin_with_cell_size([0., 0.], 240., 70., 10.).unwrap();
    // All slopes rise less than the cliff threshold. No authored cliff flags.
    m.sample_sight_terrain(|x, _| {
        let rise = (20. - (x - 65.).abs() * 0.4).max(32. - (x - 175.).abs() * 0.5);
        (rise.max(0.), false)
    });
    let at = |x| Coord3D::new(x, 35., 0.);
    let (foot, crest, valley, beyond) = (at(15.), at(65.), at(115.), at(225.));
    m.object_look(&foot, 180., 1);
    assert!(m.is_position_visible(0, &crest));
    assert!(!m.is_position_visible(0, &valley));
    m.object_look(&crest, 180., 3);
    assert!(m.is_position_visible(0, &valley));
    assert!(!m.is_position_visible(0, &beyond));
    assert!(m.is_position_visible(1, &valley));
    m.queue_object_unlook(&crest, 180., 3, 1, 0);
    m.process_pending_undo_shroud_reveals(2);
    assert!(!m.is_position_visible(0, &valley));
    assert!(m.is_position_visible(0, &crest));
    m.object_look(&Coord3D::new(65., 35., 48.), 180., 4);
    assert!(m.is_position_visible(2, &beyond));
    m.do_shroud_reveal(&valley, 10., 2);
    assert!(m.is_position_visible(1, &valley));
}
