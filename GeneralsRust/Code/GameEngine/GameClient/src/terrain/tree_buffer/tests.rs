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
        buffer.observe_native_view(Mat4::IDENTITY, Mat4::IDENTITY, false);
        buffer.cull_pending_native_view();
        assert!(!buffer.stand.trees[0].visible);
        buffer.observe_native_view(Mat4::IDENTITY, Mat4::IDENTITY, true);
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
    fn hard_diagonal_impact_cannot_spring_the_tree_upright() {
        crate::test_support::ensure_ambient_host();
        let root = Vec3::new(1400., 850., 33.);
        let mut buffer = W3DTreeBuffer::new();
        buffer.set_bounds(TreeRegion2D::new(Vec2::ZERO, Vec2::splat(2000.)));
        let data = TreeModuleData {
            model_name: "Oak".into(),
            texture_name: "OakT".into(),
            do_topple: true,
            bounce_velocity_percent: 0.85,
            ..Default::default()
        };
        buffer.add_tree(7, root, 1., 0., 0., data,
            TreeSphere { center: Vec3::ZERO, radius: 2. }).unwrap();
        let tree = buffer.tree_mut(0).unwrap();
        tree.topple_state = W3DToppleState::Falling;
        tree.topple_direction = Vec3::ONE.normalize();
        tree.angular_velocity = 0.08;
        tree.angular_acceleration = 0.;
        tree.matrix = Mat4::from_translation(root);
        let mut landed = false;
        for frame in 1..=60 {
            let mut cursor = buffer.begin_timed_cpu_draw(frame, false);
            while buffer.advance_cpu_draw(&mut cursor, |_| TreeShroudStatus::Clear).is_some() {}
            buffer.finish_cpu_draw(cursor).unwrap();
            let tree = &buffer.stand.trees[0];
            assert_eq!(tree.matrix.transform_point3(Vec3::ZERO), root);
            landed |= tree.matrix.z_axis.z.abs() < 0.06;
            assert!(!landed || tree.matrix.z_axis.z.abs() < 0.2);
        }
        assert_eq!(buffer.stand.trees[0].topple_state, W3DToppleState::Down);
        assert!(buffer.update_tree_position(7, root + Vec3::Z * 5., 1.));
        assert_eq!(buffer.stand.trees[0].location, root);
    }

    #[test]
    fn tree_fall_keeps_the_root_fixed_and_uses_elapsed_ticks() {
        crate::test_support::ensure_ambient_host();
        let root = Vec3::new(1400., 850., 33.);
        let run = |frames: &[u32]| {
            let mut buffer = W3DTreeBuffer::new();
            buffer.set_bounds(TreeRegion2D::new(Vec2::ZERO, Vec2::splat(2000.)));
            let data = TreeModuleData {
                model_name: "Oak".into(),
                texture_name: "OakT".into(),
                do_topple: true,
                ..Default::default()
            };
            buffer.add_tree(7, root, 1., 0., 0., data,
                TreeSphere { center: Vec3::ZERO, radius: 2. }).unwrap();
            let tree = buffer.tree_mut(0).unwrap();
            tree.topple_state = W3DToppleState::Falling;
            tree.topple_direction = Vec3::X;
            tree.angular_velocity = 0.1;
            tree.angular_acceleration = 0.;
            tree.matrix = Mat4::from_translation(root);
            for &frame in frames {
                let mut cursor = buffer.begin_timed_cpu_draw(frame, false);
                while buffer.advance_cpu_draw(&mut cursor, |_| TreeShroudStatus::Clear).is_some() {}
                buffer.finish_cpu_draw(cursor).unwrap();
                assert_eq!(buffer.stand.trees[0].matrix.transform_point3(Vec3::ZERO), root);
            }
            let tree = &buffer.stand.trees[0];
            assert!((0.3..1.).contains(&tree.angular_accumulation), "{}", tree.angular_accumulation);
            let tip = tree.matrix.transform_point3(Vec3::Z * 16.);
            assert!(tip.x > root.x && tip.z < root.z + 16.);
            assert!((tip.distance(root) - 16.).abs() < 0.001);
            tip
        };
        assert_eq!(run(&[1, 2, 3, 4]), run(&[1, 1, 1, 2, 4, 4]));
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
    fn simulation_fall_sweeps_once_even_when_hidden_or_drawn_repeatedly() {
        crate::test_support::ensure_ambient_host();
        let mut buffer = W3DTreeBuffer::new();
        buffer.set_bounds(TreeRegion2D::new(Vec2::ZERO, Vec2::splat(100.)));
        let data = TreeModuleData {
            model_name: "Oak".into(),
            texture_name: "OakT".into(),
            do_topple: true,
            bounce_velocity_percent: 0.,
            ..Default::default()
        };
        let root = Vec3::splat(10.);
        buffer.add_tree(7, root, 1., 0., 0., data,
            TreeSphere { center: Vec3::ZERO, radius: 2. }).unwrap();
        let tree = buffer.tree_mut(0).unwrap();
        tree.topple_state = W3DToppleState::Falling;
        tree.topple_direction = Vec3::Y;
        tree.angular_velocity = ANGULAR_LIMIT * 0.6;
        tree.matrix = Mat4::from_translation(root);
        buffer.stand.active_falls.push(0);
        let mut contacts = 0;
        buffer.stand.step_motion(1, |_| { contacts += 1; None });
        let pose = buffer.stand.trees[0].matrix;
        for _ in 0..3 {
            let mut cursor = buffer.begin_timed_cpu_draw(1, false);
            while buffer.advance_cpu_draw(&mut cursor, |_| TreeShroudStatus::Fogged).is_some() {}
            buffer.finish_cpu_draw(cursor).unwrap();
            buffer.stand.step_motion(1, |_| { contacts += 1; None });
        }
        assert_eq!(buffer.stand.trees[0].matrix, pose);
        buffer.stand.step_motion(2, |_| { contacts += 1; None });
        // It bounces and settles without striking anything again.
        let mut frame = 3;
        while buffer.stand.trees[0].angular_velocity > 0. {
            buffer.stand.step_motion(frame, |_| { contacts += 1; None });
            frame += 1;
        }
        let struck = contacts;
        assert!(struck < 6);
        for frame in frame..=60 {
            buffer.stand.step_motion(frame, |_| { contacts += 1; None });
        }
        assert_eq!(contacts, struck);
        assert_eq!(buffer.stand.trees[0].topple_state, W3DToppleState::Down);
        assert_eq!(buffer.stand.pending_poses, [0]);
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
    fn tree_rests_after_contact_before_sinking_and_survives_repeated_draws() {
        crate::test_support::ensure_ambient_host();
        let mut buffer = W3DTreeBuffer::new();
        let root = Vec3::new(32., 44., 8.);
        buffer.set_bounds(TreeRegion2D::new(Vec2::ZERO, Vec2::splat(100.)));
        let data = TreeModuleData {
            model_name: "Oak".into(),
            texture_name: "OakT".into(),
            do_shadow: true,
            do_topple: true,
            kill_when_toppled: true,
            bounce_velocity_percent: 0.,
            sink_frames: 10,
            sink_distance: 5.,
            ..Default::default()
        };
        buffer.add_tree(7, root, 1., 0., 0., data,
            TreeSphere { center: Vec3::ZERO, radius: 2. }).unwrap();
        let tree = buffer.tree_mut(0).unwrap();
        tree.topple_state = W3DToppleState::Falling;
        tree.topple_direction = Vec3::Y;
        tree.visible = true;
        // The last hair of a fall: too slow to bounce or shake the boughs.
        tree.angular_accumulation = ANGULAR_LIMIT;
        tree.angular_velocity = 0.0002;
        tree.matrix = Mat4::from_translation(root) * Mat4::from_rotation_x(-ANGULAR_LIMIT);
        let landed = 2 + FALLEN_REST_TICKS;
        assert!(FALLEN_REST_TICKS >= 900);
        for frame in 1..=landed + 11 {
            for _ in 0..4 {
                let mut cursor = buffer.begin_timed_cpu_draw(frame, false);
                while buffer.advance_cpu_draw(&mut cursor, |_| TreeShroudStatus::Clear).is_some() {}
                buffer.finish_cpu_draw(cursor).unwrap();
            }
            if frame == landed {
                assert!(buffer.visible_decal_casters().next().is_none());
                let (caster, axis) = buffer.posed_decal_casters(true).next().unwrap();
                assert_eq!(caster.position, root);
                assert!(axis.y > 0.99 && axis.z.abs() < 0.06);
            }
            let updated = buffer.take_any_push_changed();
            if frame > 2 && frame <= landed {
                assert!(!updated, "resting trunk uploaded at frame {frame}");
            }
            let tree = &buffer.stand.trees[0];
            assert_eq!(tree.topple_state, W3DToppleState::Down);
            assert_eq!(tree.location.z, root.z - (frame.saturating_sub(landed).min(10) as f32 * 0.5));
            assert_eq!(tree.tree_type == DELETED_TREE_TYPE, frame == landed + 11);
        }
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
    fn tree_sway_uniform_advances_once_and_retains_phase_while_paused() {
        let mut buffer = W3DTreeBuffer::new();
        buffer.sway_offsets[0] = Vec3::new(0.0, 0.0, 0.0);
        buffer.sway_offsets[1] = Vec3::new(4.0, -2.0, 1.0);
        buffer.cur_sway_offset[0] = 0.0;
        buffer.cur_sway_step[0] = 0.25;
        buffer.cur_sway_factor[0] = 1.0;
        let sample = buffer.advance_classic_sway();
        assert_eq!(sample.factors[0], [1.0, -0.5, 0.25, 0.0]);
        assert_eq!(buffer.cur_sway_offset[0], 0.25);
        let paused = buffer.sway_uniform();
        assert_eq!(buffer.cur_sway_offset[0], 0.25);
        assert_eq!(paused.factors[0], sample.factors[0]);
    }

    #[test]
    fn moving_tree_updates_only_cached_xyz_and_ny_through_final_step() {
        crate::test_support::ensure_ambient_host();
        let mut buffer = W3DTreeBuffer::new();
        buffer.set_bounds(TreeRegion2D::new(Vec2::ZERO, Vec2::new(100.0, 100.0)));
        let data = TreeModuleData {
            model_name: "MovingOak".into(),
            texture_name: "MovingOakT".into(),
            darkening: 0.8,
            max_outward_movement: 1.0,
            ..TreeModuleData::default()
        };
        let type_idx = buffer
            .add_tree_type(data.clone(), TreeSphere { center: Vec3::ZERO, radius: 2.0 })
            .unwrap();
        buffer.tree_type_mut(type_idx).unwrap().tile_width = 1;
        buffer.set_tree_type_mesh(type_idx, TreeTypeMesh {
            positions: vec![[0.0, 0.0, 0.0], [0.0, 0.0, 2.0]],
            normals: None,
            uvs: vec![[0.25, 0.5], [0.75, 0.5]],
            colors: None,
            polygons: vec![[0, 1, 1]],
            emissive: [0.0; 3],
        });
        buffer.add_tree(
            7,
            Vec3::new(10.0, 20.0, 3.0),
            1.0,
            0.0,
            0.0,
            data,
            TreeSphere { center: Vec3::ZERO, radius: 2.0 },
        ).unwrap();
        buffer.draw_trees_fill_vertex_buffer(&[], Vec3::Z, |_| true);
        let original = buffer.cpu_vertices().to_vec();
        let indices = buffer.cpu_indices().to_vec();
        {
            let tree = buffer.tree_mut(0).unwrap();
            tree.push_aside = 0.5;
            tree.push_aside_delta = 0.1;
            tree.push_aside_sin = 1.0;
            tree.push_aside_cos = 0.0;
        }

        let mut cursor = buffer.begin_cpu_draw(false);
        assert!(buffer.advance_cpu_draw(&mut cursor, |_| TreeShroudStatus::Clear).is_none());
        assert!(!buffer.anything_changed(), "motion must not request a full mesh rebuild");
        assert!(buffer.take_any_push_changed());
        let [range] = buffer.update_moving_tree_vertex_ranges().try_into().unwrap();
        assert_eq!(range.first_vertex, 0);
        assert_eq!(range.dynamic_vertices.len(), 2);
        assert_eq!(range.dynamic_vertices[0].position, [10.0, 3.0, 20.0]);
        assert_eq!(range.dynamic_vertices[1].position, [10.0, 5.0, 21.2]);
        assert!((range.dynamic_vertices[0].darkening - 0.52).abs() < 1e-6);
        assert_eq!(buffer.cpu_indices(), indices);
        for (before, after) in original.iter().zip(buffer.cpu_vertices()) {
            assert_eq!((before.u1, before.v1, before.diffuse, before.nx, before.nz),
                (after.u1, after.v1, after.diffuse, after.nx, after.nz));
        }

        buffer.stand.trees[0].push_aside = 0.2;
        buffer.tree_mut(0).unwrap().push_aside_delta = -0.3;
        let mut enhanced = buffer.clone();
        let mut timed = enhanced.begin_timed_cpu_draw(1, false);
        assert!(enhanced.advance_cpu_draw(&mut timed, |_| TreeShroudStatus::Clear).is_none());
        enhanced.finish_cpu_draw(timed).unwrap();
        let [rest] = enhanced.update_moving_tree_vertex_ranges().try_into().unwrap();
        assert_eq!(rest.dynamic_vertices[1].position, [10., 5., 20.]);
        assert_eq!(rest.dynamic_vertices[1].darkening, 1.);

        let mut cursor = buffer.begin_cpu_draw(false);
        assert!(buffer.advance_cpu_draw(&mut cursor, |_| TreeShroudStatus::Clear).is_none());
        assert!(buffer.take_any_push_changed());
        assert_eq!(buffer.stand.trees[0].push_aside, 0.0);
        assert_eq!(buffer.stand.trees[0].push_aside_delta, 0.0);
        assert!(buffer.update_moving_tree_vertex_ranges().is_empty(),
            "the C++ updater skips a now-upright tree after its final push step");
        assert_eq!(buffer.cpu_vertices()[1].y, 21.2);
        assert_eq!(buffer.cpu_vertices()[1].ny, 0.52);
        let mut cursor = buffer.begin_cpu_draw(false);
        assert!(buffer.advance_cpu_draw(&mut cursor, |_| TreeShroudStatus::Clear).is_none());
        assert!(!buffer.take_any_push_changed());
        assert!(buffer.update_moving_tree_vertex_ranges().is_empty());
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
    fn load_trees_vb_calls_do_lighting_every_vertex() {
        crate::test_support::ensure_ambient_host();
        let mut buffer = W3DTreeBuffer::new();
        buffer.set_bounds(TreeRegion2D::new(Vec2::ZERO, Vec2::new(100.0, 100.0)));
        let type_idx = buffer
            .add_tree_type(
                TreeModuleData {
                    model_name: "Oak".into(),
                    texture_name: "OakT".into(),
                    ..TreeModuleData::default()
                },
                TreeSphere {
                    center: Vec3::ZERO,
                    radius: 2.0,
                },
            )
            .unwrap();
        {
            let info = buffer.tree_type_mut(type_idx).unwrap();
            info.tile_width = 1;
            info.offset = Vec3::ZERO;
        }
        buffer.set_tree_type_mesh(
            type_idx,
            TreeTypeMesh {
                positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
                normals: Some(vec![[0.0, 0.0, 1.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]]),
                uvs: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
                colors: Some(vec![0xFFFF_FFFF, 0xFF80_0000, 0xFFFF_FFFF]),
                polygons: vec![[0, 1, 2]],
                emissive: [0.0, 0.0, 0.0],
            },
        );
        buffer
            .add_tree(
                1,
                Vec3::new(10.0, 20.0, 3.0),
                2.0,
                0.0,
                0.0,
                TreeModuleData {
                    model_name: "Oak".into(),
                    texture_name: "OakT".into(),
                    ..TreeModuleData::default()
                },
                TreeSphere {
                    center: Vec3::ZERO,
                    radius: 2.0,
                },
            )
            .unwrap();

        let lights = [TreeObjectLight {
            ambient: [0.2, 0.1, 0.0],
            diffuse: [0.8, 0.4, 0.0],
            light_pos: [0.0, 0.0, -1.0],
        }];
        buffer.draw_trees_fill_vertex_buffer(&lights, Vec3::Z, |_| true);

        assert_eq!(buffer.cpu_vertices().len(), 3);
        assert_eq!(buffer.cpu_indices(), &[0, 1, 2]);

        let up = do_lighting([0.0, 0.0, 1.0], &lights, [0.0, 0.0, 0.0], 0xFFFF_FFFF, 1.0);
        let tinted = do_lighting([0.0, 0.0, 1.0], &lights, [0.0, 0.0, 0.0], 0xFF80_0000, 1.0);
        let side = do_lighting([1.0, 0.0, 0.0], &lights, [0.0, 0.0, 0.0], 0xFFFF_FFFF, 1.0);
        assert_eq!(buffer.cpu_vertices()[0].diffuse, up);
        assert_eq!(buffer.cpu_vertices()[1].diffuse, tinted);
        assert_eq!(buffer.cpu_vertices()[2].diffuse, side);
        assert_eq!(buffer.cpu_vertices()[0].x, 10.0);
        assert_eq!(buffer.cpu_vertices()[0].y, 20.0);
        assert_eq!(buffer.cpu_vertices()[0].z, 3.0);
        assert_eq!(buffer.cpu_vertices()[1].x, 12.0);
        assert_eq!(buffer.cpu_vertices()[1].y, 20.0);

        let gpu = fill_tree_gpu_upload_vertices(buffer.cpu_vertices());
        assert_eq!(gpu.len(), 3);
        assert_eq!(gpu[0].diffuse, up);
        assert_eq!(gpu[1].diffuse, tinted);
        assert_eq!(gpu[2].diffuse, side);
        assert_eq!(gpu[0].position, [10.0, 3.0, 20.0]);
        assert!((gpu[0].color[0] - (((up >> 16) & 0xFF) as f32 / 255.0)).abs() < 1e-5);
    }

    #[test]
    fn count_tree_tiles_matches_cpp_world_height_map() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(
            count_tree_tiles(TreeTgaHeader::truecolor(64, 64)),
            (1, false)
        );
        assert_eq!(
            count_tree_tiles(TreeTgaHeader::truecolor(128, 128)),
            (4, false)
        );
        assert_eq!(
            count_tree_tiles(TreeTgaHeader::truecolor(192, 192)),
            (9, false)
        );
        assert_eq!(
            count_tree_tiles(TreeTgaHeader::truecolor(640, 640)),
            (100, false)
        );
        assert_eq!(
            count_tree_tiles(TreeTgaHeader::truecolor(704, 704)),
            (0, false)
        );
        assert_eq!(
            count_tree_tiles(TreeTgaHeader::truecolor(32, 32)),
            (1, true)
        );
        let mut indexed = TreeTgaHeader::truecolor(64, 64);
        indexed.color_map_type = 1;
        assert_eq!(count_tree_tiles(indexed), (0, false));
        let mut bad_type = TreeTgaHeader::truecolor(64, 64);
        bad_type.image_type = 1;
        assert_eq!(count_tree_tiles(bad_type), (0, false));
        assert_eq!(square_width_from_tile_count(9), 3);
        assert_eq!(square_width_from_tile_count(5), 2);
        assert_eq!(square_width_from_tile_count(4), 2);
        assert_eq!(square_width_from_tile_count(1), 1);
        assert_eq!(tree_atlas_pixel_size(2), (512, 512, false));
        assert_eq!(tree_atlas_pixel_size(64), (512, 512, false));
        assert_eq!(tree_atlas_pixel_size(65), (1024, 1024, false));
        assert_eq!(tree_atlas_pixel_size(1025), (64, 64, true));
        assert_eq!(MAX_TEX_WIDTH, 2048);
        assert_eq!(MAX_TILES, 512);
    }

    #[test]
    fn update_texture_packs_atlas_like_cpp_w3d_tree_buffer() {
        crate::test_support::ensure_ambient_host();
        let mut buffer = W3DTreeBuffer::new();
        buffer
            .add_tree_type(
                TreeModuleData {
                    model_name: "Oak".into(),
                    texture_name: "Oak.tga".into(),
                    ..TreeModuleData::default()
                },
                TreeSphere::default(),
            )
            .unwrap();
        buffer
            .add_tree_type(
                TreeModuleData {
                    model_name: "Pine".into(),
                    texture_name: "Pine.tga".into(),
                    ..TreeModuleData::default()
                },
                TreeSphere::default(),
            )
            .unwrap();
        // Duplicate texture name copies origin and does not consume tiles.
        buffer
            .add_tree_type(
                TreeModuleData {
                    model_name: "OakB".into(),
                    texture_name: "oak.tga".into(),
                    ..TreeModuleData::default()
                },
                TreeSphere::default(),
            )
            .unwrap();

        buffer.update_texture(&[
            TreeTileImageSpec {
                texture_name: "Oak.tga".into(),
                header: TreeTgaHeader::truecolor(64, 64),
            },
            TreeTileImageSpec {
                texture_name: "Pine.tga".into(),
                header: TreeTgaHeader::truecolor(64, 64),
            },
        ]);

        assert_eq!(buffer.num_tiles(), 2);
        assert_eq!(buffer.texture_size(), (512, 512));
        assert!(!buffer.need_to_update_texture());
        let oak = &buffer.tree_types()[0];
        let pine = &buffer.tree_types()[1];
        let oak_b = &buffer.tree_types()[2];
        assert_eq!(oak.tile_width, 1);
        assert_eq!(oak.num_tiles, 1);
        assert_eq!(oak.texture_origin, (0, 0));
        assert_eq!(pine.tile_width, 1);
        assert_eq!(pine.num_tiles, 1);
        assert_eq!(pine.texture_origin, (64, 0));
        assert_eq!(oak_b.tile_width, 1);
        assert_eq!(oak_b.num_tiles, 0);
        assert_eq!(oak_b.texture_origin, oak.texture_origin);
        assert_eq!(buffer.tile_location_in_texture(0), Some((0, 0)));
        assert_eq!(buffer.tile_location_in_texture(1), Some((64, 0)));

        // 2x2 tile class: origin (0,0), tiles flipped in V like C++ ((width-j)-1).
        let mut two_by_two = W3DTreeBuffer::new();
        two_by_two
            .add_tree_type(
                TreeModuleData {
                    model_name: "Bush".into(),
                    texture_name: "Bush.tga".into(),
                    ..TreeModuleData::default()
                },
                TreeSphere::default(),
            )
            .unwrap();
        two_by_two.update_texture(&[TreeTileImageSpec {
            texture_name: "Bush.tga".into(),
            header: TreeTgaHeader::truecolor(128, 128),
        }]);
        assert_eq!(two_by_two.num_tiles(), 4);
        assert_eq!(two_by_two.tree_types()[0].tile_width, 2);
        assert_eq!(two_by_two.tree_types()[0].texture_origin, (0, 0));
        // i=0,j=0 → y = ((2-0)-1)*64 = 64; i=0,j=1 → y = 0
        assert_eq!(two_by_two.tile_location_in_texture(0), Some((0, 64)));
        assert_eq!(two_by_two.tile_location_in_texture(2), Some((0, 0)));
        assert_eq!(two_by_two.tile_location_in_texture(1), Some((64, 64)));
        assert_eq!(two_by_two.tile_location_in_texture(3), Some((64, 0)));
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

    #[test]
    fn update_tree_texture_class_uploads_lod_skipped_mips() {
        crate::test_support::ensure_ambient_host();
        let mut buffer = W3DTreeBuffer::new();
        buffer
            .add_tree_type(
                TreeModuleData {
                    model_name: "Oak".into(),
                    texture_name: "Oak.tga".into(),
                    ..TreeModuleData::default()
                },
                TreeSphere::default(),
            )
            .unwrap();
        buffer.update_texture(&[TreeTileImageSpec {
            texture_name: "Oak.tga".into(),
            header: TreeTgaHeader::truecolor(64, 64),
        }]);
        let mut tile = vec![0u8; TREE_TILE_DATA_LEN];
        tile[0..4].copy_from_slice(&[10, 20, 30, 40]);
        assert!(buffer.set_source_tile_bgra(0, &tile));
        let height = buffer.update_tree_texture_class(1);
        assert_eq!(height, 512);
        assert_eq!(buffer.atlas_lod(), 1);
        assert_eq!(buffer.atlas_upload_mip_index(), 1);
        let full = buffer.atlas_mips();
        let upload = buffer.atlas_upload_levels();
        assert_eq!(full.len(), 10); // 512..1
        assert_eq!(upload.len(), full.len() - 1);
        assert_eq!(upload[0].len(), full[1].len());
        // Blit invert: src (0,0) lands at dest (0,63) of the 64x64 tile at origin (0,0)
        let mip0 = &full[0];
        let dest = (63 * 512 + 0) * 4;
        assert_eq!(&mip0[dest..dest + 4], &[10, 20, 30, 40]);
    }

    #[test]
    fn update_tree_texture_live_draw_tree_atlas_matches_cpp_blit_mip_lod() {
        crate::test_support::ensure_ambient_host();
        let mut buffer = W3DTreeBuffer::new();
        buffer
            .add_tree_type(
                TreeModuleData {
                    model_name: "Oak".into(),
                    texture_name: "Oak.tga".into(),
                    ..TreeModuleData::default()
                },
                TreeSphere::default(),
            )
            .unwrap();
        let mut tile = vec![0u8; TREE_TILE_DATA_LEN];
        tile[0..4].copy_from_slice(&[11, 22, 33, 44]);
        assert!(buffer.set_source_tile_bgra(0, &tile));
        buffer.update_texture(&[TreeTileImageSpec {
            texture_name: "Oak.tga".into(),
            header: TreeTgaHeader::truecolor(64, 64),
        }]);
        assert_eq!(
            &buffer.source_tile_bgra(0).unwrap()[0..4],
            &[11, 22, 33, 44]
        );
        assert!(buffer.atlas_mips().is_empty());

        let height = buffer.sync_tree_atlas_for_draw(1);
        assert_eq!(height, 512);
        assert_eq!(buffer.atlas_lod(), 1);
        assert_eq!(buffer.atlas_upload_mip_index(), 1);

        let (width, height_px) = buffer.texture_size();
        let mut level0 = vec![0u8; (width as usize) * (height_px as usize) * TILE_BYTES_PER_PIXEL];
        let loc = buffer.tile_location_in_texture(0).unwrap();
        blit_tree_tile_into_atlas(&mut level0, width, &tile, loc.0, loc.1);
        let expected = generate_box_mip_chain(&level0, width, height_px);
        let upload = buffer.atlas_upload_levels();
        assert_eq!(upload[0].len(), expected[1].len());
        assert_eq!(upload[0], expected[1]);
        assert_eq!(do_tree_atlas_mip(&expected[0], width), expected[1]);
        // Invert-row blit: src (0,0) lands at dest (0,63) of the 64x64 tile at origin (0,0)
        let dest = (63 * 512 + 0) * 4;
        assert_eq!(&expected[0][dest..dest + 4], &[11, 22, 33, 44]);
        assert_eq!(&buffer.atlas_mips()[0][dest..dest + 4], &[11, 22, 33, 44]);

        // Live SetLOD after mips exist (no rebuild) — C++ D3D SetLOD each draw.
        let height_again = buffer.sync_tree_atlas_for_draw(2);
        assert_eq!(height_again, 512);
        assert_eq!(buffer.atlas_lod(), 2);
        assert_eq!(buffer.atlas_upload_mip_index(), 2);
        assert_eq!(buffer.atlas_upload_levels()[0], expected[2]);
    }
}
