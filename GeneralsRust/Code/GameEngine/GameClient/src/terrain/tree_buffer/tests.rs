#[cfg(test)]
mod tests {
    use super::*;

    fn layered_tree() -> W3DTreeBuffer {
        crate::test_support::ensure_ambient_host();
        let mut buffer = W3DTreeBuffer::new();
        buffer.set_bounds(TreeRegion2D::new(Vec2::ZERO, Vec2::splat(100.)));
        let data = TreeModuleData {
            do_topple: true,
            ..Default::default()
        };
        // Four bark faces and three detached sheets, matching a conifer's UV islands.
        let positions = vec![
            [-0.5, -0.5, 0.],
            [0.5, -0.5, 0.],
            [0.5, 0.5, 0.],
            [-0.5, 0.5, 0.],
            [0., 0., 20.],
            [-6., -6., 10.],
            [6., -6., 10.],
            [6., 6., 10.],
            [-6., 6., 10.],
            [-3., -3., 15.],
            [3., -3., 15.],
            [3., 3., 15.],
            [-3., 3., 15.],
            [-1., -1., 19.],
            [1., -1., 19.],
            [1., 1., 19.],
            [-1., 1., 19.],
        ];
        let mesh = TreeTypeMesh {
            uvs: vec![[0.5, 0.5]; positions.len()],
            normals: Some(vec![[0., 0., 1.]; positions.len()]),
            positions,
            polygons: vec![
                [0, 1, 4],
                [1, 2, 4],
                [2, 3, 4],
                [3, 0, 4],
                [5, 6, 7],
                [9, 10, 11],
                [7, 8, 5],
                [11, 12, 9],
                [13, 14, 15],
                [15, 16, 13],
            ],
            ..Default::default()
        };
        buffer
            .add_tree_from_model(
                7,
                Vec3::splat(20.),
                1.,
                0.,
                data,
                |_| Some((mesh, Vec3::ZERO, None)),
                &mut DeterministicTreeRandom,
            )
            .unwrap();
        buffer.cull_trees(Vec3::Z, |_| true);
        buffer
    }

    #[test]
    fn subcritical_blast_strips_only_the_exposed_branches_once() {
        let mut b = layered_tree();
        let root = b.stand.trees[0].location;
        let hit = |b: &mut W3DTreeBuffer| {
            b.stand.apply_crown_load(root, 12., |_, _, _| CrownLoad::from_pressure(Vec3::X, 0.84))
        };
        let debris = hit(&mut b);
        assert_eq!(debris.len(), 1);
        assert!(debris[0].0.x < root.x && debris[0].1.x > 0.);
        assert!(hit(&mut b).is_empty());
        let stand = &mut *b.stand;
        let tree = &mut stand.trees[0];
        assert_eq!(tree.topple_state, W3DToppleState::Upright);
        assert!(tree.foliage.stripped.x < -0.4);
        tree.foliage.scorch_from = -Vec2::X;
        tree.foliage.charred = 0.4;
        let pose = |x| posed_branch(tree, &stand.tree_types[0], [x, 0., 10.], 1., Vec2::ZERO, true);
        let (hot, _, burnt) = pose(-6.);
        let (cool, _, green) = pose(6.);
        assert!(burnt > 0.35 && green < 0.05);
        assert!(root.x - hot.x < 4. && cool.x - root.x > 5.9);
    }

    #[test]
    fn layered_crown_keeps_wood_and_matches_full_upload_during_a_burning_fall() {
        let mut b = layered_tree();
        b.load_trees_in_vertex_and_index_buffers(&[]);
        assert_eq!((b.cpu_vertices.len(), b.cpu_indices.len()), (17, 30));
        b.begin_timed_cpu_draw(1, false);
        b.load_trees_in_vertex_and_index_buffers(&[]);
        let count = b.cpu_vertices.len();
        assert_eq!(count, 33);
        assert_eq!(b.cpu_indices.len(), 93);
        // The high side of a tilted whorl can reach above its hub.
        let rim = b.cpu_vertices[5..9].iter().map(|v| v.z).sum::<f32>() / 4.;
        assert!(b.cpu_vertices[17].z > rim + 1.);
        let live = b.cpu_vertices.clone();
        let indices = b.cpu_indices.clone();
        for (angle, charred) in [
            (0., generals_sim::environment::landscape::MAX_SINGE),
            (0., 1.),
            (0.86, 1.),
            (std::f32::consts::FRAC_PI_2, 1.),
        ] {
            let tree = &mut b.stand.trees[0];
            tree.foliage.charred = charred;
            if angle > 0. {
                tree.topple_state = W3DToppleState::Down;
                tree.topple_direction = Vec3::X;
                tree.matrix = Mat4::from_translation(tree.location) * Mat4::from_rotation_y(angle);
            }
            b.pending_vertex_update_trees.push(0);
            let changed = b.update_moving_tree_vertex_ranges();
            assert_eq!(changed[0].dynamic_vertices.len(), count);
            let updated = b.cpu_vertices.clone();
            b.force_vertex_rebuild();
            b.load_trees_in_vertex_and_index_buffers(&[]);
            assert_eq!(updated, b.cpu_vertices);
            assert_eq!(indices, b.cpu_indices);
            if angle == 0. {
                assert_eq!(updated[23].x, live[23].x, "wooden spur survives");
                assert_eq!(updated[23].scorch, charred);
                if charred == 1. {
                    let reach = |v: &TreeVertexXyznduv1| Vec2::new(v.x - 20., v.y - 20.).length();
                    assert!(reach(&updated[5]) < reach(&live[5]) * 0.65);
                    assert!(updated[5].scorch > 1.);
                } else {
                    assert_eq!(updated[5].x, live[5].x, "a singe retains the silhouette");
                }
            }
            if angle > 0.8 {
                let stump = &updated[24..];
                assert!(stump.iter().all(|v| (v.x - 20.).abs() < 1.5));
                assert!(stump.iter().any(|v| v.z > 21.));
            }
            assert!(updated.iter().all(|v| v.z >= 19.999));
        }
        b.begin_cpu_draw(false);
        b.load_trees_in_vertex_and_index_buffers(&[]);
        assert_eq!((b.cpu_vertices.len(), b.cpu_indices.len()), (17, 30));
    }

    #[test]
    fn extinguishing_a_branch_removes_glow_without_erasing_damage() {
        let mut b = layered_tree();
        b.begin_timed_cpu_draw(1, false);
        b.load_trees_in_vertex_and_index_buffers(&[]);
        for burning in [true, false] {
            b.stand.exchange_foliage_heat(std::iter::once((Vec2::splat(20.), 5.)), |_, _, _, _, f| {
                f.heat = if burning { 1. } else { 0. };
                f.charred = 0.75;
                f.burning = burning;
            });
            assert_eq!(b.stand.pending_poses, [0]);
            b.begin_timed_cpu_draw(1, false);
            let updates = b.update_moving_tree_vertex_ranges();
            let bark = updates[0].dynamic_vertices[0].scorch;
            assert_eq!(bark.abs(), 0.75);
            assert_eq!(bark.is_sign_negative(), burning);
        }
    }

    #[test]
    fn dense_crowns_preserve_every_admitted_tree_and_its_update_range() {
        let mut b = layered_tree();
        let count = (MAX_TREE_VERTEX - 3) / 17 - 3;
        let prototype = b.stand.trees[0].clone();
        b.stand.trees.resize(count, prototype);
        b.cull_trees(Vec3::Z, |_| true);
        b.begin_timed_cpu_draw(1, false);
        b.load_trees_in_vertex_and_index_buffers(&[]);
        assert!(b.stand.trees[0].detailed && !b.stand.trees[count - 1].detailed);
        assert!(b.stand.trees.iter().all(|t| t.buffer_ndx == 0));
        assert!(b.cpu_vertices.len() < MAX_TREE_VERTEX);
        assert!(b.cpu_indices.len() < MAX_TREE_INDEX);
        b.pending_vertex_update_trees.extend([0, count - 1]);
        let updates = b.update_moving_tree_vertex_ranges();
        assert_eq!(updates[0].dynamic_vertices.len(), 33);
        assert_eq!(updates[1].dynamic_vertices.len(), 17);
        assert_eq!(updates[1].first_vertex + 17, b.cpu_vertices.len());
    }

    #[test]
    fn fallen_boughs_have_ground_clearance_and_longitudinal_span() {
        let root = Vec3::new(70., 50., 10.);
        let info = TreeTypeInfo::from_module(
            TreeModuleData {
                do_topple: true,
                ..Default::default()
            },
            TreeSphere {
                center: Vec3::Z * 16.,
                radius: 16.,
            },
        );
        let tree = TreeEntry {
            location: root,
            scale: 1.,
            cos: 1.,
            bounds: info.bounds,
            topple_state: W3DToppleState::Down,
            topple_direction: Vec3::X,
            matrix: Mat4::from_translation(root)
                * Mat4::from_rotation_y(std::f32::consts::FRAC_PI_2),
            ..Default::default()
        };
        let pose = |v| tree_vertex_pose(&tree, &info, v, true).0;
        assert_eq!(pose([0.; 3]), root);
        let a = pose([-6., 0., 16.]);
        let b = pose([6., 0., 16.]);
        assert!(a.z >= root.z && b.z >= root.z);
        assert!((a.x - b.x).abs() > 7., "branch seen edge-on: {a} {b}");
        assert!(pose([0., 5., 16.]).y > root.y + 4.);
        assert!(pose([0., 0., 16.]).z > root.z + 1.);
        // Project an entire fan at an oblique RTS view. Flipping the fall
        // away from the camera must not turn it into an edge-on strip.
        for octant in 0..8 {
            let angle = octant as f32 * std::f32::consts::FRAC_PI_4;
            let axis = Vec3::new(angle.cos(), angle.sin(), 0.);
            let mut fallen = tree.clone();
            fallen.topple_direction = axis;
            fallen.matrix = Mat4::from_translation(root) * Mat4::from_axis_angle(
                Vec3::Z.cross(axis), std::f32::consts::FRAC_PI_2,
            );
            let project = |x, y| {
                let point = tree_vertex_pose(&fallen, &info, [x, y, 16.], true).0;
                Vec2::new(point.x, 0.5 * point.y + 0.866 * point.z)
            };
            let u = project(6., 0.) - project(-6., 0.);
            let v = project(0., 6.) - project(0., -6.);
            assert!(u.perp_dot(v).abs() > 35., "edge-on fan at octant {octant}");
        }
    }

    #[test]
    fn authored_tree_model_fits_the_ordered_sphere_then_applies_mesh_offset() {
        crate::test_support::ensure_ambient_host();
        let mut buffer = W3DTreeBuffer::new();
        let data = TreeModuleData {
            model_name: "FixtureOak".into(),
            ..TreeModuleData::default()
        };
        let offset = Vec3::new(7.0, -3.0, 4.0);
        let mesh = TreeTypeMesh {
            positions: vec![[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [2.0, 3.0, 0.0]],
            ..TreeTypeMesh::default()
        };
        let index = buffer
            .add_tree_from_model(
                1,
                Vec3::ZERO,
                1.0,
                0.0,
                data,
                |_| Some((mesh, offset, None)),
                &mut DeterministicTreeRandom,
            )
            .expect("admit authored tree mesh");
        assert_eq!(index, 0);
        assert_eq!(
            buffer.stand.tree_types[0].bounds,
            TreeSphere {
                center: Vec3::new(9.0, -2.5, 4.0),
                radius: 2.5,
            }
        );
    }

    #[test]
    fn tree_gpu_upload_preserves_native_sway_and_darken_registers() {
        let cpu = [TreeVertexXyznduv1 {
            fall: [0.; 2],
            scorch: 0.,
            x: 2.0,
            y: 4.0,
            z: 3.0,
            nx: 7.0,
            ny: 0.7,
            nz: 3.0,
            diffuse: 0xFF12_3456,
            u1: 0.25,
            v1: 0.75,
        }];
        let [gpu] = fill_tree_gpu_upload_vertices(&cpu).try_into().unwrap();
        assert_eq!(gpu.position, [2.0, 3.0, 4.0]);
        assert_eq!(gpu.tree_effects, [7.0, 0.7, 3.0]);
    }

    #[test]
    fn enhanced_culling_keeps_nearby_offscreen_casters_and_rejects_distant_ones() {
        crate::test_support::ensure_ambient_host();
        let mut buffer = W3DTreeBuffer::new();
        buffer.set_bounds(TreeRegion2D::new(Vec2::ZERO, Vec2::splat(10.)));
        for (id, x) in [(1, 1.5), (2, 5.)] {
            buffer.add_tree(id, Vec3::new(x, 0.5, 0.), 1., 0., 0.,
                TreeModuleData { model_name: "Fir".into(), texture_name: "FirT".into(),
                    ..Default::default() },
                TreeSphere { center: Vec3::ZERO, radius: 0.25 }).unwrap();
        }
        buffer.observe_native_view(Mat4::IDENTITY, Mat4::IDENTITY);
        buffer.cull_pending_native_view();
        assert!(buffer.stand.trees[0].visible);
        assert!(!buffer.stand.trees[1].visible);
    }

    #[test]
    fn a_single_push_in_a_forest_only_streams_its_visible_mover() {
        crate::test_support::ensure_ambient_host();
        let mut forest = W3DTreeBuffer::new();
        forest.set_bounds(TreeRegion2D::new(Vec2::ZERO, Vec2::splat(2048.)));
        for id in 0..1024 {
            forest.add_tree(id, Vec3::new(id as f32, 1., 0.), 1., 0., 0.,
                TreeModuleData { model_name: "Fir".into(), texture_name: "FirT".into(),
                    frames_to_move_outward: 4, frames_to_move_inward: 4, ..Default::default() },
                TreeSphere { center: Vec3::ZERO, radius: 1. }).unwrap();
        }
        forest.cull_trees(Vec3::Y, |bounds| bounds.center.x < 32.);
        assert_eq!(forest.visible_trees.as_ref().unwrap().len(), 32);
        let standing = forest.caster_stamp().1;
        forest.cull_trees(Vec3::X, |bounds| bounds.center.x < 32.);
        assert_eq!(forest.caster_stamp().1, standing, "camera rotation kept the same casters");
        for tree in &mut forest.stand.trees { tree.buffer_ndx = 0; }
        forest.tick_cpu(false, |_| panic!("stationary trees need no shroud"));
        assert!(forest.stand.motion_trees.is_empty());
        for id in [900, 7] {
            forest.stand.push_aside_tree(id, Vec3::ZERO, Vec2::X, 123, 8);
        }
        forest.tick_cpu(false, |_| unreachable!());
        assert_eq!(forest.pending_vertex_update_trees, [7]);
        assert_eq!(forest.stand.trees[900].push_aside, 0.25);
        forest.tick_cpu(true, |_| unreachable!());
        assert_eq!(forest.pending_vertex_update_trees, [7]);
        assert_eq!(forest.caster_stamp().1, standing, "push sway preserves the trunk shadow");
        forest.cull_trees(Vec3::Y, |bounds| bounds.center.x > 800.);
        assert_ne!(forest.caster_stamp().1, standing);
        forest.tick_cpu(false, |_| unreachable!());
        assert_eq!(forest.pending_vertex_update_trees, [900]);
        for _ in 0..8 { forest.tick_cpu(false, |_| unreachable!()); }
        assert!(forest.stand.motion_trees.is_empty());
        assert!(forest.pending_vertex_update_trees.is_empty());
    }

    #[test]
    fn borrowed_stand_keeps_mesh_resident_and_coalesces_skipped_bends() {
        let mut buffer = layered_tree();
        buffer.begin_timed_cpu_draw(0, false);
        buffer.load_trees_in_vertex_and_index_buffers(&[]);
        let vertices = buffer.cpu_vertices.as_ptr();
        let mesh = buffer.tree_type_mesh(0).unwrap().positions.as_ptr();
        let mut access = buffer.stand.begin_tick();
        let mut stand = access.borrow();
        assert_eq!(buffer.cpu_vertices.as_ptr(), vertices);
        assert_eq!(buffer.tree_type_mesh(0).unwrap().positions.as_ptr(), mesh);
        stand.trees[0].bend_rate = Vec2::X * 0.02;
        stand.motion_trees.insert(0);
        for frame in 1..=3 {
            stand.step_motion(frame, |_| unreachable!());
            stand.step_motion(frame, |_| unreachable!());
        }
        let bend = stand.trees[0].bend;
        assert!(bend.x > 0.01);
        assert_eq!(stand.pending_poses, [0]);
        drop(stand);
        buffer.stand.finish_tick(access);
        for draw in 0..4 {
            let mut cursor = if draw == 2 {
                buffer.begin_cpu_draw(false)
            } else {
                buffer.begin_timed_cpu_draw(3, false)
            };
            assert!(buffer.advance_cpu_draw(&mut cursor, |_| unreachable!()).is_none());
            buffer.finish_cpu_draw(cursor).unwrap();
            assert_eq!(buffer.stand.pending_poses, [0]);
            assert_eq!(buffer.stand.trees[0].bend, bend);
        }
        assert_eq!(buffer.update_moving_tree_vertex_ranges().len(), 1);
        assert!(buffer.update_moving_tree_vertex_ranges().is_empty());
        for frame in 4..=400 {
            buffer.stand.step_motion(frame, |_| unreachable!());
        }
        assert_eq!(buffer.stand.trees[0].bend, Vec2::ZERO);
        assert_eq!(buffer.stand.pending_poses, [0]);
        assert!(buffer.stand.motion_trees.is_empty());
    }

    #[test]
    fn sinking_log_uses_only_completed_ticks_with_no_draws() {
        let mut buffer = layered_tree();
        let data = &mut buffer.stand.tree_types[0].data;
        data.kill_when_toppled = true;
        data.sink_frames = 2;
        data.sink_distance = 4.;
        let tree = &mut buffer.stand.trees[0];
        let root = tree.location;
        tree.topple_state = W3DToppleState::Down;
        tree.sink_frames_left = 4;
        buffer.stand.motion_trees.insert(0);
        for (tick, drop) in [(1, 0.), (2, 0.), (3, 2.), (4, 4.)] {
            buffer.stand.step_motion(tick, |_| unreachable!());
            // Low detail and repeated Drawable registration must not replant a log.
            buffer.begin_cpu_draw(false);
            assert!(buffer.update_tree_position(7, root, 0.));
            assert_eq!(buffer.stand.trees[0].location, root - Vec3::Z * drop);
        }
        buffer.stand.step_motion(5, |_| unreachable!());
        assert_eq!(buffer.stand.trees[0].tree_type, DELETED_TREE_TYPE);
        assert!(buffer.stand.motion_trees.is_empty());
    }

    #[test]
    fn charred_log_rests_in_the_existing_slot_without_motion_work() {
        let mut b = layered_tree();
        b.stand.tree_types[0].data.kill_when_toppled = true;
        b.stand.trees[0].foliage.charred = 0.95;
        b.stand.trees[0].topple_state = W3DToppleState::Down;
        b.stand.trees[0].sink_frames_left = 0;
        b.stand.motion_trees.insert(0);
        let mut cursor = b.begin_timed_cpu_draw(4, false);
        while b
            .advance_cpu_draw(&mut cursor, |_| TreeShroudStatus::Clear)
            .is_some()
        {}
        b.finish_cpu_draw(cursor).unwrap();
        assert!(b.stand.motion_trees.is_empty());
        assert_eq!(b.stand.trees[0].tree_type, 0);
    }

    #[test]
    fn tree_sway_follows_elapsed_ticks_instead_of_draw_count() {
        let mut buffer = W3DTreeBuffer::new();
        buffer.cur_sway_step[0] = 0.5;
        buffer.sway_at_frame(10, false).unwrap();
        assert!(buffer.sway_at_frame(10, false).is_none());
        buffer.sway_at_frame(13, false).unwrap();
        assert_eq!(buffer.cur_sway_offset[0], 2.);
        assert!(buffer.sway_at_frame(25, true).is_none());
        buffer.sway_at_frame(26, false).unwrap();
        assert_eq!(buffer.cur_sway_offset[0], 2.5);
        buffer.sway_at_frame(0, false).unwrap();
        assert_eq!(buffer.cur_sway_offset[0], 3.);
        buffer.sway_at_frame(192, false).unwrap();
        assert_eq!(buffer.cur_sway_offset[0], 0.);
    }

    #[test]
    fn do_lighting_matches_cpp_w3d_tree_buffer() {
        crate::test_support::ensure_ambient_host();
        let lights = [TreeObjectLight {
            ambient: [0.2, 0.1, 0.0],
            diffuse: [0.8, 0.4, 0.0],
            light_pos: [0.0, 0.0, -1.0],
        }];
        // lightRay = (0,0,1), normal (0,0,1) → shade=1
        let lit = do_lighting([0.0, 0.0, 1.0], &lights, [0.0, 0.0, 0.0], 0xFFFF_FFFF, 1.0);
        let expect_r = ((0.2_f32 + 0.8).clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
        let expect_g = ((0.1_f32 + 0.4).clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
        assert_eq!((lit >> 16) & 0xFF, expect_r);
        assert_eq!((lit >> 8) & 0xFF, expect_g);
        assert_eq!(lit & 0xFF, 0);
        assert_eq!(lit >> 24, 0xFF);

        let back = do_lighting(
            [0.0, 0.0, -1.0],
            &lights,
            [0.05, 0.0, 0.0],
            0xFFFF_FFFF,
            1.0,
        );
        let back_r = ((0.2_f32 + 0.05).clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
        assert_eq!((back >> 16) & 0xFF, back_r);
        assert_eq!((back >> 8) & 0xFF, (0.1 * 255.0 + 0.5) as u32);

        let tinted = do_lighting([0.0, 0.0, 1.0], &lights, [0.0, 0.0, 0.0], 0xFF80_0000, 1.0);
        // red * 128/255 after clamp-to-1
        let tint_r = (((0.2 + 0.8) * (0x80 as f32 / 255.0)) * 255.0 + 0.5) as u32;
        assert_eq!((tinted >> 16) & 0xFF, tint_r);
        assert_eq!(tinted & 0xFF, 0);
    }

    #[test]
    fn tree_atlas_blit_inverts_rows_and_box_mip_matches_tiledata() {
        crate::test_support::ensure_ambient_host();
        let mut tile = vec![0u8; TREE_TILE_DATA_LEN];
        // Source row 0, col 0 = unique (1,2,3,4); row 63 col 0 = (9,8,7,6)
        tile[0..4].copy_from_slice(&[1, 2, 3, 4]);
        let last_row = 63 * 64 * 4;
        tile[last_row..last_row + 4].copy_from_slice(&[9, 8, 7, 6]);

        let mut atlas = vec![0u8; 64 * 64 * 4];
        blit_tree_tile_into_atlas(&mut atlas, 64, &tile, 0, 0);
        // j=0 dest row 0 comes from src row 63
        assert_eq!(&atlas[0..4], &[9, 8, 7, 6]);
        // j=63 dest row 63 comes from src row 0
        let dest_last = 63 * 64 * 4;
        assert_eq!(&atlas[dest_last..dest_last + 4], &[1, 2, 3, 4]);

        let mut hi = vec![0u8; 2 * 2 * 4];
        hi[0] = 10;
        hi[4] = 20;
        hi[8] = 30;
        hi[12] = 40;
        let lo = do_tree_atlas_mip(&hi, 2);
        assert_eq!(lo.len(), 4);
        assert_eq!(lo[0], ((10 + 20 + 30 + 40 + 2) / 4) as u8);

        let mips = generate_box_mip_chain(&atlas, 64, 64);
        assert_eq!(mips.len(), 7);
        assert_eq!(mips[0].len(), 64 * 64 * 4);
        assert_eq!(mips[1].len(), 32 * 32 * 4);
        assert_eq!(mips[6].len(), 1 * 1 * 4);
    }

}
