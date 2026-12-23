// Split from `terrain/terrain_visual.rs` dump. Included by `terrain_visual/mod.rs`.

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wheel_support_uses_the_same_diagonal_as_the_drawn_ridge() {
        use crate::terrain::textures::BlendTileInfo;
        let mut visual = TerrainVisualImpl::new();
        let mut map = HeightMap::new(3, 3, 20., 10.);
        map.set_raw_height(1, 0, 255);
        let peak = map.world_height_at_index(1, 0);
        assert!(peak > 0.);
        visual.height_map = Some(map);
        assert_eq!(visual.rendered_ground_height(5., 5., None), Some(0.));
        let map = visual.height_map.as_mut().unwrap();
        map.blended_tiles = vec![BlendTileInfo::default(),
            BlendTileInfo { right_diagonal: 1, ..Default::default() }];
        map.blend_tile_ndxes[0] = 1;
        for (x,z,fraction) in [(5.,5.,0.5), (2.5,2.5,0.25), (7.5,7.5,0.25)] {
            assert_eq!(visual.rendered_ground_height(x,z,None), Some(peak*fraction));
        }
    }

    #[test]
    fn surface_response_refreshes_with_the_map_and_visible_sources() {
        use crate::terrain::scorch_mesh::ImpactSurface;
        let mut visual = TerrainVisualImpl::new();
        visual.height_map = Some(HeightMap::new(8, 8, 255., 10.));
        let class = |name: &str| TerrainSourceTileClass {
            name: name.into(), first_tile: 0, num_tiles: 1, width: 1,
        };
        visual.admit_source_tile_classes(&[class("BeachSand")]);
        assert_eq!(visual.impact_surface_at(20., 20.), ImpactSurface::Sand);
        visual.admit_source_tile_classes(&[class("Snow")]);
        assert_eq!(visual.impact_surface_at(20., 20.), ImpactSurface::Snow);
        visual.admit_source_tile_classes(&[]);
        assert_eq!(visual.impact_surface_at(20., 20.), ImpactSurface::Soil);

        visual.admit_source_tile_classes(&[
            TerrainSourceTileClass { first_tile: -1, num_tiles: 99, ..class("Grass") },
            TerrainSourceTileClass { first_tile: 1, ..class("Snow") },
            TerrainSourceTileClass { first_tile: 1, num_tiles: i32::MAX, ..class("Asphalt") },
        ]);
        let map = visual.height_map.as_mut().unwrap();
        map.tile_ndxes = vec![0; 64];
        map.tile_ndxes[1] = 7;
        map.tile_ndxes[2] = i16::MAX;
        assert_eq!(visual.source_surfaces.len(), 8192);
        assert_eq!(visual.impact_surface_at(0., 0.), ImpactSurface::Soil);
        assert_eq!(visual.impact_surface_at(10., 0.), ImpactSurface::Snow);
        assert_eq!(visual.impact_surface_at(20., 0.), ImpactSurface::Concrete);

        let hull = [2., 1., 3., -16.];
        let rotor = [5., 22., 15., 40.];
        visual.set_surface_detail(true, false);
        visual.admit_surface_wakes([hull, hull, hull, hull, rotor].map(|s| [s,s]), 6);
        assert_eq!(visual.surface_wakes[..5], [rotor, hull, hull, hull, hull]);
        visual.clear_surface_motion();
        assert_eq!(visual.surface_wakes, flow_grid::Sources::default());
    }

    #[test]
    fn runtime_roads_supply_spatial_concrete_impact_surface() {
        crate::test_support::ensure_ambient_host();
        use crate::terrain::scorch_mesh::ImpactSurface;
        let mut visual = TerrainVisualImpl::new();
        visual.height_map = Some(HeightMap::new(8, 8, 0., 10.));
        let mut road = runtime_road_segment([0., 0., 40.], [80., 0., 40.], 12., 1., 0, false);
        road.template_name = "PavedRoad".into();
        visual.set_runtime_map_road_segments(&[road], &[]).unwrap();
        assert_eq!(visual.impact_surface_at(40., 40.), ImpactSurface::Concrete);
        assert_eq!(visual.impact_surface_at(40., 55.), ImpactSurface::Soil);

        let ground = TerrainScorchHeight {
            ground: TerrainReceiverHeight {
                map: visual.height_map.as_ref().unwrap(),
                classes: &visual.source_tile_classes,
                surfaces: &visual.source_surfaces,
            },
            road_surfaces: &visual.road_impact_surfaces,
        };
        let mut scorches = crate::terrain::scorch_mesh::TerrainScorchBuffer::new();
        assert!(scorches.add_scorch([40., 40., 0.], 8., 0));
        let mesh = scorches.update_scorches(&ground, 0xffff_ffff);
        assert_eq!(mesh.vertices[0].variation >> 29, ImpactSurface::Concrete as u32);

        visual
            .load_heightmap_from_data(HeightMap::new(8, 8, 0., 10.), None, None)
            .unwrap();
        assert_eq!(visual.impact_surface_at(40., 40.), ImpactSurface::Concrete);
    }

    #[test]
    fn shoreline_window_preserves_rounded_cells_at_map_and_polygon_edges() {
        use game_engine::base_type::real_to_int_floor;
        let mut map = HeightMap::new(19, 17, 10.0, 2.25);
        map.border_size = 3;
        for (min, max) in [
            ([-5, -3], [15, 20]),
            ([-20, -20], [100, 100]),
            ([50, 50], [51, 51]),
            ([0, 0], [0, 0]),
        ] {
            let sample = |x, y| {
                let x = real_to_int_floor(x + 0.5);
                let y = real_to_int_floor(y + 0.5);
                if (min[0]..=max[0]).contains(&x) && (min[1]..=max[1]).contains(&y) {
                    5.0
                } else {
                    0.0
                }
            };
            let [columns, rows] = shoreline_cell_window(&map, min, max);
            assert_eq!(
                map.rebuild_shoreline_cells(sample, 8.0, true, columns, rows),
                map.rebuild_shoreline_tiles(sample, 8.0, true),
            );
        }
    }

    #[test]
    fn road_pulse_relight_matches_vertex_math_and_restores_static_diffuse() {
        use crate::fx_list::{DisplayLightPulse, DisplayLightScene};
        use crate::terrain::w3d_overlay_mesh::{do_road_dynamic_light, unpack_bgra_rgb};

        let vertices: Vec<_> = (0..=255)
            .map(|value| {
                let packed = 0xff00_0000 | (value << 16) | ((255 - value) << 8) | value;
                assert_eq!(do_road_dynamic_light([0.0; 3], packed, &[]), packed);
                OverlayGpuVertex::from_cpp_xyzduv(value as f32, -1.0, 0.25, packed, 0.0, 1.0)
            })
            .collect();
        let mut cached = RoadVertexLighting::new(vertices.clone());
        let mut scene = DisplayLightScene::default();
        assert!(scene.create_pulse(DisplayLightPulse {
            pos: [9.0, -3.0, 0.5],
            color: [0.3, 0.11, 0.27],
            inner_radius: 12.0,
            outer_radius: 31.0,
            increase_frames: 0,
            decay_frames: 0,
        }));
        let mut lights = scene.lights().to_vec();
        let compare = |cached: &RoadVertexLighting, lights: &[DisplayDynamicLight]| {
            for (actual, base) in cached.vertices.iter().zip(&vertices) {
                let [x, z, y] = base.position;
                let diffuse = do_road_dynamic_light([x, y, z], base.diffuse, lights);
                assert_eq!(actual.diffuse, diffuse);
                assert_eq!(actual.color, unpack_bgra_rgb(diffuse));
            }
        };

        assert!(cached.relight(&lights));
        compare(&cached, &lights);
        assert!(!cached.relight(&lights));
        // Move the pulse across several CPU spans of the same GPU batch.
        lights[0].pos[0] = 145.0;
        assert!(cached.relight(&lights));
        compare(&cached, &lights);
        lights[0].pos[0] = 10_000.0;
        assert!(cached.relight(&lights));
        compare(&cached, &lights);
        assert_eq!(cached.vertices, vertices);
        assert!(!cached.relight(&lights));
    }

    #[test]
    fn single_top_partition_preserves_whole_cells_and_rechecks_edits() {
        let flat = TerrainVertex::from_components(
            Vec3::ZERO, Vec3::Y, (0., 0.), [3, 0, 0, 0],
            [1., 0., 0., 0.], [1.; 4],
        );
        let mut vertices = [flat; 20];
        vertices[3].blend_weights = [0.999, 0.001, 0., 0.];
        vertices[8].normal = [0.2, 0.98, 0.];
        vertices[17].blend_texture_slot = 0;
        let quad = |i| [i, i + 1, i + 2, i, i + 2, i + 3];
        let mut indices = [quad(0), quad(4), quad(8), quad(12), quad(16)].concat();
        let original = indices.clone();
        let end = partition_top_cells(&vertices, &mut indices) as usize;
        assert_eq!(&indices[..end], [quad(4), quad(12)].concat());
        let mut cells: Vec<_> = indices.chunks_exact(6).collect();
        cells.sort_unstable();
        assert_eq!(cells.concat(), original);
        vertices.fill(flat);
        assert_eq!(partition_top_cells(&vertices, &mut indices), 30);
        vertices[1].blend_indices[0] = 4;
        assert_eq!(partition_top_cells(&vertices, &mut indices), 24);
        for vertex in &mut vertices {
            vertex.blend_indices[0] = MAX_TEXTURES_PER_CHUNK as u16;
        }
        assert_eq!(partition_top_cells(&vertices, &mut indices), 0);
        vertices.fill(flat);
        for vertex in &mut vertices {
            vertex.normal = [0., 0.97, -0.2];
        }
        assert_eq!(partition_top_cells(&vertices, &mut indices), 0);
    }

    #[test]
    fn pack_blend_weights_keeps_shared_slots_and_tie_order() {
        let slot_map = HashMap::from([(10, 1), (20, 2), (30, 3), (40, 4), (50, 5)]);
        let source = [
            TextureWeights {
                indices: [500, 501, 10, 20],
                weights: [0.125, 0.125, 0.25, 0.5],
            },
            TextureWeights {
                indices: [30, 40, 50, 60],
                weights: [0.5, 0.25, 0.25, 0.0],
            },
            TextureWeights {
                indices: [0; 4],
                weights: [0.0; 4],
            },
        ];
        let vertex = TerrainVertex::from_components(
            Vec3::ZERO,
            Vec3::Y,
            (0.0, 0.0),
            [0; 4],
            [0.0; 4],
            [1.0; 4],
        );
        let mut vertices = [vertex; 3];
        pack_terrain_blend_weights(&source, &slot_map, &mut vertices);
        assert_eq!(vertices.map(|vertex| vertex.blend_indices), [[0, 1, 2, 3]; 3]);
        assert_eq!(
            vertices.map(|vertex| vertex.blend_weights),
            [
                [0.25, 0.25, 0.5, 0.0],
                [0.0, 0.0, 0.0, 1.0],
                [1.0, 0.0, 0.0, 0.0],
            ],
        );

        let source = [TextureWeights::single(20), TextureWeights::single(20)];
        pack_terrain_blend_weights(&source, &slot_map, &mut vertices[..2]);
        assert_eq!(vertices[0].blend_indices, [2, 0, 0, 0]);
        assert_eq!(vertices[0].blend_weights, [1.0, 0.0, 0.0, 0.0]);
        assert_eq!(vertices[1].blend_indices, vertices[0].blend_indices);
        assert_eq!(vertices[1].blend_weights, vertices[0].blend_weights);
    }

    #[test]
    fn native_tree_view_cull_matches_cpp() {
        use crate::terrain::tree_buffer::{
            TREE_TILE_DATA_LEN, TreeModuleData, TreeRandom, TreeSphere, TreeTgaHeader,
            TreeTileImageSpec, TreeTypeMesh,
        };

        struct FixedTreeRandom;
        impl TreeRandom for FixedTreeRandom {
            fn int_range(&mut self, min: i32, _: i32) -> i32 {
                min
            }

            fn real_range(&mut self, min: f32, max: f32) -> f32 {
                (min + max) * 0.5
            }
        }

        crate::test_support::ensure_ambient_host();
        let mut visual = TerrainVisualImpl::new();
        let data = TreeModuleData {
            model_name: "CullWitness".into(),
            texture_name: "CullWitness.tga".into(),
            ..TreeModuleData::default()
        };
        let bounds = TreeSphere {
            center: Vec3::ZERO,
            radius: 0.25,
        };
        let tree_type = visual
            .tree_buffer
            .add_tree_type(data.clone(), bounds)
            .unwrap();
        assert!(visual.tree_buffer.set_tree_type_mesh(
            tree_type,
            TreeTypeMesh {
                positions: vec![[0., 0., 0.], [0.125, 0., 0.], [0., 0., 0.125]],
                normals: None,
                uvs: vec![[0., 0.]; 3],
                colors: None,
                polygons: vec![[0, 1, 2]],
                emissive: [0.; 3],
            },
        ));
        visual.tree_buffer.update_texture(&[TreeTileImageSpec {
            texture_name: data.texture_name.clone(),
            header: TreeTgaHeader::truecolor(64, 64),
        }]);
        assert!(
            visual
                .tree_buffer
                .set_source_tile_bgra(0, &vec![255; TREE_TILE_DATA_LEN])
        );
        let add = |visual: &mut TerrainVisualImpl, id, position| {
            visual
                .tree_buffer
                .add_tree(id, position, 1., 0., 0., data.clone(), bounds)
                .unwrap();
        };
        for (id, depth) in [(11, 9.), (12, 5.), (13, -7.), (14, 0.5), (15, 0.75)] {
            add(&mut visual, id, Vec3::new(0., -depth, 0.));
        }

        let projection =
            glam::camera::rh::proj::directx::perspective(std::f32::consts::FRAC_PI_2, 1., 1., 40.);
        let motion = TerrainVisualMotion {
            paused: true,
            frame: 0,
            breeze: Default::default(),
            gravity: 0.,
        };
        let snow = crate::snow::SnowRenderState {
            manager: Default::default(),
            definition: Default::default(),
        };
        let draw = |visual: &mut TerrainVisualImpl, view| {
            visual.observe_native_tree_view(&view, &projection);
            let cursor = visual
                .begin_owned_tree_cpu_draw(motion, &mut FixedTreeRandom)
                .unwrap();
            let receipt = visual.tree_buffer.finish_cpu_draw(cursor).unwrap();
            visual
                .render_native_y_up_after_tree_cpu(
                    &view,
                    &projection,
                    0.,
                    &snow,
                    motion,
                    Some(&receipt),
                )
                .unwrap();
        };
        let entries = |visual: &TerrainVisualImpl| {
            visual
                .tree_buffer
                .trees()
                .iter()
                .map(|tree| (tree.visible, tree.sort_key))
                .collect::<Vec<_>>()
        };
        let triangle_depths = |visual: &TerrainVisualImpl| {
            visual
                .last_tree_gpu_vertices()
                .chunks_exact(3)
                .map(|triangle| triangle[0].position[2])
                .collect::<Vec<_>>()
        };

        // W3DTreeBuffer::cull and WWMath::Overlap_Test. A near tangent survives
        // and the disabled C++ sort leaves trees in their original order.
        draw(&mut visual, Mat4::IDENTITY);
        assert_eq!(
            entries(&visual),
            [
                (true, 9.),
                (true, 5.),
                (false, 0.),
                (false, 0.),
                (true, 0.75)
            ]
        );
        assert_eq!(triangle_depths(&visual), [-9., -5., -0.75]);
        let resident = visual.last_tree_gpu_vertices().as_ptr();
        draw(&mut visual, Mat4::IDENTITY);
        assert_eq!(visual.last_tree_gpu_vertices().as_ptr(), resident);

        let reverse = Mat4::from_cols(-glam::Vec4::X, glam::Vec4::Y, -glam::Vec4::Z, glam::Vec4::W);
        visual.tree_buffer.do_full_update();
        draw(&mut visual, reverse);
        assert_eq!(
            entries(&visual),
            [
                (false, 9.),
                (false, 5.),
                (true, 7.),
                (false, 0.),
                (false, 0.75)
            ]
        );
        assert_eq!(triangle_depths(&visual), [7.]);

        let raised = Mat4::from_translation(-100. * Vec3::Y);
        visual.tree_buffer.do_full_update();
        draw(&mut visual, raised);
        assert!(triangle_depths(&visual).is_empty());
        draw(&mut visual, raised);
        assert!(triangle_depths(&visual).is_empty());

        // In C++ both a moved tree and a new tree wait for the next terrain
        // view refresh before changing visibility.
        assert!(
            visual
                .tree_buffer
                .update_tree_position(11, Vec3::new(0., -9., 100.), 0.)
        );
        add(&mut visual, 16, Vec3::new(0., -6., 100.));
        draw(&mut visual, raised);
        assert!(!entries(&visual)[0].0);
        assert!(triangle_depths(&visual).is_empty());

        visual.reset_draw_area_state();
        draw(&mut visual, raised);
        assert_eq!(triangle_depths(&visual), [-9., -6.]);
        let records = visual.tree_buffer.save_records();
        visual.tree_buffer.load_records(&records);
        assert!(entries(&visual).iter().all(|(visible, _)| !visible));
        draw(&mut visual, raised);
        assert_eq!(triangle_depths(&visual), [-9., -6.]);
    }

    #[test]
    fn receiver_terrain_art_is_registered_for_gpu_without_ambient_filesystem() {
        crate::test_support::ensure_ambient_host();
        let class = TerrainSourceTileClass {
            first_tile: 0,
            num_tiles: 1,
            width: 1,
            name: "OwnerOnlyTerrainArt".into(),
        };
        let make_tga = |color: [u8; 4]| {
            let image = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
                64, 64, image::Rgba(color),
            ));
            let mut bytes = std::io::Cursor::new(Vec::new());
            image.write_to(&mut bytes, image::ImageFormat::Tga).unwrap();
            bytes.into_inner()
        };
        let mut first = TerrainVisualImpl::new();
        let mut second = TerrainVisualImpl::new();
        let first_art = make_tga([200, 10, 20, 255]);
        let second_art = make_tga([10, 20, 200, 255]);
        for (visual, art) in [(&mut first, &first_art), (&mut second, &second_art)] {
            visual.load_source_tiles_from_texture_classes_with_reader(
                std::slice::from_ref(&class),
                |path| (path == "Art/Terrain/OwnerOnlyTerrainArt.tga").then(|| art.clone()),
            ).unwrap();
            let id = visual.texture_id_for_class_name(&class.name).expect("receiver art registered");
            let texture = visual.texture_system.get_texture(id).unwrap();
            assert!(texture.loaded);
            assert_eq!(texture.dimensions, Some((64, 64)));
            assert!(visual.texture_rules.iter().any(|rule| rule.texture_id == id));
        }
        assert_eq!(&first.source_tiles[0].as_ref().unwrap().data[..4], &[20, 10, 200, 255]);
        assert_eq!(&second.source_tiles[0].as_ref().unwrap().data[..4], &[200, 20, 10, 255]);
        let key = "Art/Terrain/OwnerOnlyTerrainArt.tga";
        assert_eq!(first.texture_system.peek_decoded_image(key).unwrap().to_rgba8().get_pixel(0, 0).0, [200, 10, 20, 255]);
        assert_eq!(second.texture_system.peek_decoded_image(key).unwrap().to_rgba8().get_pixel(0, 0).0, [10, 20, 200, 255]);
        let original_id = first.texture_id_for_class_name(&class.name).unwrap();
        first.load_source_tiles_from_texture_classes_with_reader(
            std::slice::from_ref(&class),
            |path| (path == key).then(|| second_art.clone()),
        ).unwrap();
        assert_eq!(first.texture_id_for_class_name(&class.name), Some(original_id));
        assert_eq!(first.texture_system.peek_decoded_image(key).unwrap().to_rgba8().get_pixel(0, 0).0, [10, 20, 200, 255]);
        assert_eq!(&first.source_tiles[0].as_ref().unwrap().data[..4], &[200, 20, 10, 255]);
    }

    fn texture_ranking_fixture(size: u32) -> TerrainVisualImpl {
        let mut visual = TerrainVisualImpl::new();
        let mut heightmap = HeightMap::new(size, size, 255.0, 10.0);
        heightmap.tile_ndxes = (0..size * size).map(|i| ((i % 8) * 16) as i16).collect();
        visual.height_map = Some(heightmap);
        for i in 0..8 {
            let name = format!("TerrainRankFixture{i}");
            visual.source_tile_classes.push(TerrainSourceTileClass {
                first_tile: i * 4,
                num_tiles: 4,
                width: 2,
                name: name.clone(),
            });
            visual.texture_system.register_texture(TerrainTexture::new(
                0,
                name.clone(),
                format!("Art/Terrain/{name}.tga"),
            ));
        }
        visual
    }

    #[test]
    fn chunk_texture_ranking_reuses_unchanged_map_work() {
        crate::test_support::ensure_ambient_host();
        let mut visual = texture_ranking_fixture(512);
        let expected = visual.select_stable_chunk_texture_ids(&[]);
        let started = std::time::Instant::now();
        for _ in 0..60 {
            assert_eq!(visual.select_stable_chunk_texture_ids(&[]), expected);
        }
        eprintln!(
            "terrain ranking: 60 unchanged selections {:?}, map scans {}",
            started.elapsed(),
            visual.texture_class_rank_builds
        );
        assert_eq!(
            visual.texture_class_rank_builds, 1,
            "unchanged frames must not rescan all map tiles"
        );
    }

    #[test]
    fn chunk_texture_ranking_rebuilds_for_map_and_class_replacement() {
        crate::test_support::ensure_ambient_host();
        let mut visual = texture_ranking_fixture(8);
        let first = visual.select_stable_chunk_texture_ids(&[]);
        let mut classes = visual.source_tile_classes.clone();
        classes.reverse();
        visual
            .load_source_tiles_from_texture_classes(&classes)
            .unwrap();
        assert_eq!(
            visual.select_stable_chunk_texture_ids(&[]),
            first,
            "class-vector reordering must preserve authored class selection"
        );
        assert_eq!(visual.texture_class_rank_builds, 2);

        let mut replacement = HeightMap::new(8, 8, 255.0, 10.0);
        replacement.tile_ndxes = vec![16; 64];
        visual
            .load_heightmap_from_data(replacement, None, None)
            .unwrap();
        assert_eq!(
            visual.select_stable_chunk_texture_ids(&[])[0],
            first[1],
            "the replacement map's most-used class must win"
        );
        assert_eq!(visual.texture_class_rank_builds, 3);
    }

    #[test]
    fn chunk_texture_ranking_keeps_late_texture_lookup_live() {
        crate::test_support::ensure_ambient_host();
        let mut visual = texture_ranking_fixture(8);
        visual.texture_system = TerrainTextures::new();
        assert_eq!(
            visual.select_stable_chunk_texture_ids(&[]),
            [0; MAX_TEXTURES_PER_CHUNK]
        );
        let id = visual.texture_system.register_texture(TerrainTexture::new(
            0,
            "TerrainRankFixture0".into(),
            "Art/Terrain/TerrainRankFixture0.tga".into(),
        ));
        assert_eq!(
            visual.select_stable_chunk_texture_ids(&[]),
            [id; MAX_TEXTURES_PER_CHUNK]
        );
        let second = visual.texture_system.register_texture(TerrainTexture::new(
            0,
            "TerrainRankFixture1".into(),
            "Art/Terrain/TerrainRankFixture1.tga".into(),
        ));
        assert_eq!(visual.select_stable_chunk_texture_ids(&[])[0], id);
        let renamed = visual.texture_system.get_texture_mut(id).unwrap();
        renamed.name = "DifferentTile".into();
        renamed.diffuse_path = "Art/Terrain/DifferentTile.tga".into();
        assert_eq!(visual.select_stable_chunk_texture_ids(&[])[0], second);
        assert_eq!(
            visual.texture_class_rank_builds, 1,
            "late art changes lookup, not immutable map ranking"
        );
    }

    #[test]
    fn chunk_texture_ranking_is_instance_owned_and_reset_invalidates() {
        crate::test_support::ensure_ambient_host();
        let mut first = texture_ranking_fixture(8);
        let mut second = texture_ranking_fixture(8);
        first.select_stable_chunk_texture_ids(&[]);
        second.select_stable_chunk_texture_ids(&[]);
        first.reset().unwrap();
        assert_eq!(
            first.select_stable_chunk_texture_ids(&[]),
            [0; MAX_TEXTURES_PER_CHUNK]
        );
        assert_eq!(first.texture_class_rank_builds, 2);
        second.select_stable_chunk_texture_ids(&[]);
        assert_eq!(second.texture_class_rank_builds, 1);
    }

    #[test]
    fn chunk_texture_ranking_survives_height_only_changes() {
        crate::test_support::ensure_ambient_host();
        let mut visual = texture_ranking_fixture(8);
        visual.height_map.as_mut().unwrap().heights[0] = 0.5;
        let expected = visual.select_stable_chunk_texture_ids(&[]);
        visual.set_raw_map_height(0, 0, 64);
        let mut canonical = generals_sim::terrain::TerrainHeightMap::default();
        canonical.admit(8, 8, 0, vec![96; 64]).unwrap();
        visual.admit_canonical_height_grid(&canonical).unwrap();
        assert_eq!(visual.select_stable_chunk_texture_ids(&[]), expected);
        assert_eq!(visual.texture_class_rank_builds, 1);
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn terrain_test_gpu_device_and_queue() -> (wgpu::Device, wgpu::Queue) {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::LowPower,
            compatible_surface: None,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .expect("terrain shroud GPU regression requires an adapter");
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("terrain shroud test"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default(),
            ..Default::default()
        }))
        .expect("terrain shroud GPU regression requires a device")
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn terrain_test_gpu_device() -> wgpu::Device {
        terrain_test_gpu_device_and_queue().0
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn shroud_delta_preserves_static_chunk_gpu_mesh() {
        crate::test_support::ensure_ambient_host();
        // C++ W3DShroud changes its destination texture and replays a material
        // pass; it does not rebuild HeightMapRenderObjClass vertex buffers.
        let device = terrain_test_gpu_device();
        let buffer = || {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("static chunk marker"),
                size: 16,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::INDEX,
                mapped_at_creation: false,
            })
        };
        let mut visual = TerrainVisualImpl::new();
        visual.chunk_meshes.insert(
            42,
            GpuChunkMesh {
                meadow: None,
                vertex_buffer: buffer(),
                index_buffer: buffer(),
                index_count: 6,
                batches: Vec::new(),
                revision: 7,
                uploaded_with_dynamic_lights: false,
                dynamic_light_revision: 0,
                light_bounds: None,
                light_runs: Vec::new(),
                light_mode: ChunkLightMode::Static,
                vertices: Vec::new(),
                static_colors: Vec::new(),
            },
        );

        visual.set_shroud_overlay_r8(2, 2, 40.0, [0.0, 0.0], &[255, 0, 255, 0]);
        assert_eq!(
            visual.chunk_meshes.get(&42).map(|mesh| mesh.revision),
            Some(7)
        );
        visual.set_shroud_overlay_r8(2, 2, 40.0, [0.0, 0.0], &[0, 0, 255, 0]);
        assert_eq!(
            visual.chunk_meshes.get(&42).map(|mesh| mesh.revision),
            Some(7)
        );
    }

    #[test]
    fn loading_new_heightmap_discards_previous_world_shroud() {
        crate::test_support::ensure_ambient_host();
        let mut visual = TerrainVisualImpl::new();
        visual.set_shroud_overlay_r8(2, 2, 40.0, [0.0, 0.0], &[0, 0, 0, 0]);
        assert_eq!(visual.shroud_alpha_at_world(0.0, 0.0), 0.0);
        let rotor = [5., 22., 15., 40.];
        visual.set_surface_detail(true, false);
        visual.admit_surface_wakes([[rotor, rotor]], 6);
        visual.set_map_water_areas(vec![TerrainWaterArea {
            points: vec![[0., 2., 0.], [40., 2., 0.], [40., 2., 40.], [0., 2., 40.]],
            is_river: false, river_start: 0,
        }]);
        visual.admit_coastal_rocks([[1., 0., 1., 12.]]);
        let mut invalid = HeightMap::new(2, 2, 0., 1.);
        invalid.heights.clear();
        assert!(visual.load_receiving_map_heightmap(invalid, None, None).is_err());
        assert!(visual.has_rotor_wash());
        assert_eq!(visual.coastal_rocks[0][3], 12.);
        visual.load_heightmap_from_data(HeightMap::new(2, 2, 255.0, 1.0), None, None).unwrap();
        assert!(!visual.has_rotor_wash());
        assert_eq!(visual.coastal_rocks, [[0.; 4]; 8]);
        assert_eq!(visual.shroud_alpha_at_world(0.0, 0.0), 1.0);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn expired_pulse_restores_cached_gpu_mesh_after_chunk_returns_to_draw_window() {
        crate::test_support::ensure_ambient_host();
        use crate::fx_list::{DisplayLightPulse, DisplayLightScene};
        let mut scene = DisplayLightScene::default();
        let (device, queue) = terrain_test_gpu_device_and_queue();
        let mut visual = TerrainVisualImpl::new();
        // Chunk uploads bind materials through the terrain layout.
        visual.create_terrain_pipeline(&device).unwrap();
        visual.device = Some(Arc::new(device));
        visual.queue = Some(Arc::new(queue));
        visual.config.world_size = (11_000.0, 11_000.0);
        visual
            .chunk_manager
            .create_chunks_for_region(
                Vec3::new(10_000.0, 0.0, 10_000.0),
                Vec3::new(10_064.0, 0.0, 10_064.0),
                64.0,
            )
            .unwrap();
        let center = Vec3::new(10_032.0, 0.0, 10_032.0);
        let chunk = visual
            .chunk_manager
            .get_chunk_at_position_mut(&center)
            .unwrap();
        chunk.heights = vec![vec![0.0; 2]; 2];
        chunk.generate_geometry(3).unwrap();
        chunk.visible = true;
        let chunk_id = chunk.id;

        assert!(scene.create_pulse(DisplayLightPulse {
            pos: [10_032.0, 10_032.0, 0.0],
            color: [1.0, 0.0, 0.0],
            inner_radius: 10.0,
            outer_radius: 80.0,
            increase_frames: 0,
            decay_frames: 0,
        }));
        visual.admit_dynamic_lights(scene.lights());
        visual.update_chunk_meshes().unwrap();
        let lit_buffer = visual
            .chunk_meshes
            .get(&chunk_id)
            .unwrap()
            .vertex_buffer
            .clone();
        assert!(visual.had_dynamic_lights);
        let lit = visual.chunk_meshes.get(&chunk_id).unwrap();
        assert!(lit
            .vertices
            .iter()
            .zip(&lit.static_colors)
            .any(|(vertex, color)| vertex.color != *color));

        let lit_revision = lit.dynamic_light_revision;
        let lit_colors: Vec<_> = lit.vertices.iter().map(|vertex| vertex.color).collect();
        let mut advancing_lights = scene.lights().to_vec();
        advancing_lights[0].cur_decay_frames += 1;
        visual.admit_dynamic_lights(&advancing_lights);
        assert_eq!(visual.dynamic_light_revision, lit_revision);
        visual.update_chunk_meshes().unwrap();
        let lit = &visual.chunk_meshes[&chunk_id];
        assert_eq!(lit.dynamic_light_revision, lit_revision);
        assert_eq!(
            lit.vertices.iter().map(|vertex| vertex.color).collect::<Vec<_>>(),
            lit_colors,
        );

        // Moving the pulse out of range leaves packed BGRA as the base;
        // a second distant pulse has identical colors and keeps the buffer.
        let mut distant_lights = scene.lights().to_vec();
        distant_lights[0].pos[1] += 1_000.0;
        for step in [10.0, 20.0] {
            distant_lights[0].pos[2] = step;
            visual.admit_dynamic_lights(&distant_lights);
            visual.update_chunk_meshes().unwrap();
            let distant = &visual.chunk_meshes[&chunk_id];
            assert_eq!(distant.light_mode, ChunkLightMode::Quantized);
            assert_eq!(distant.dynamic_light_revision, visual.dynamic_light_revision);
            assert_eq!(distant.vertex_buffer, lit_buffer);
            for (vertex, &base) in distant.vertices.iter().zip(&distant.static_colors) {
                let expected = TerrainVisualImpl::bake_terrain_vertex_dynamic_light(
                    vertex.position,
                    vertex.normal,
                    base,
                    &distant_lights,
                );
                assert_eq!(vertex.color.map(f32::to_bits), expected.map(f32::to_bits));
            }
        }
        visual.admit_dynamic_lights(scene.lights());
        visual.update_chunk_meshes().unwrap();
        let lit = &visual.chunk_meshes[&chunk_id];
        assert_eq!(lit.light_mode, ChunkLightMode::PossiblyLit);
        assert_eq!(
            lit.vertices.iter().map(|vertex| vertex.color).collect::<Vec<_>>(),
            lit_colors,
        );
        let lit_revision = lit.dynamic_light_revision;

        visual
            .chunk_manager
            .get_chunk_at_position_mut(&center)
            .unwrap()
            .visible = false;
        visual.config.world_size = (1.0, 1.0);
        assert!(visual.chunk_ids_for_gpu_draw().is_empty());
        scene.clear_lights();
        visual.admit_dynamic_lights(scene.lights());
        visual.update_chunk_meshes().unwrap();
        assert!(!visual.had_dynamic_lights);
        assert_ne!(visual.dynamic_light_revision, lit_revision);
        assert_eq!(visual.chunk_meshes[&chunk_id].dynamic_light_revision, lit_revision);
        assert_eq!(
            visual.chunk_meshes.get(&chunk_id).unwrap().vertex_buffer,
            lit_buffer
        );

        visual
            .chunk_manager
            .get_chunk_at_position_mut(&center)
            .unwrap()
            .visible = true;
        visual.config.world_size = (11_000.0, 11_000.0);
        visual.update_chunk_meshes().unwrap();
        let mesh = visual.chunk_meshes.get(&chunk_id).unwrap();
        // The returned lit mesh gets one static refill of its own buffer
        // (renderer plan R6: no new buffer for a light-only change).
        assert_eq!(mesh.vertex_buffer, lit_buffer);
        assert!(!mesh.uploaded_with_dynamic_lights);
        assert_eq!(mesh.dynamic_light_revision, visual.dynamic_light_revision);
        assert!(!mesh.vertices.is_empty());
        assert!(mesh
            .vertices
            .iter()
            .zip(&mesh.static_colors)
            .all(|(vertex, color)| vertex.color == *color));

        visual.update_chunk_meshes().unwrap();
        assert_eq!(
            visual.chunk_meshes.get(&chunk_id).unwrap().vertex_buffer,
            lit_buffer
        );
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn disabled_water_grid_consumes_dirty_flag_without_rebuilding_all_overlays() {
        crate::test_support::ensure_ambient_host();
        // No W3DWater grid is allocated when the map has no active water
        // table. An empty result is still a completed bake, not a request to
        // rebuild every overlay on every presentation frame.
        let device = terrain_test_gpu_device();
        let mut visual = TerrainVisualImpl::new();
        visual.water_grid_enabled = false;
        visual.overlay.water_grid_dirty = true;
        visual.upload_water_grid_mesh(&device);
        assert!(visual.water_grid_mesh.is_none());
        assert!(!visual.overlay.water_grid_dirty);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn type_two_sea_plane_reuses_gpu_buffers_until_geometry_changes() {
        let device = Arc::new(terrain_test_gpu_device());
        let mut visual = TerrainVisualImpl::new();
        visual.device = Some(Arc::clone(&device));
        visual.config.water_enabled = true;
        visual.water_rules.water_type = 2;
        visual.water_rules.extent = [100.0, 120.0];
        visual.ensure_water_plane(&device).unwrap();
        let mesh = visual.water_plane.as_ref().unwrap();
        let vertex = mesh.vertex_buffer.clone();
        let index = mesh.index_buffer.clone();

        visual.water_presentation.standing_water_texture = "new-water".into();
        visual.water_presentation.additive_blending = true;
        visual.ensure_water_plane(&device).unwrap();
        let mesh = visual.water_plane.as_ref().unwrap();
        assert_eq!(mesh.vertex_buffer, vertex);
        assert_eq!(mesh.index_buffer, index);
        assert_eq!(mesh.texture_name, "new-water");
        assert!(visual.water_additive_blend);

        visual.water_rules.position[2] += 17.0;
        visual.ensure_water_plane(&device).unwrap();
        let mesh = visual.water_plane.as_ref().unwrap();
        assert_ne!(mesh.vertex_buffer, vertex);
        assert_ne!(mesh.index_buffer, index);

        let other_device = terrain_test_gpu_device();
        visual.ensure_water_plane(&other_device).unwrap();
        assert!(visual.water_plane_inputs.is_none());
        visual.ensure_water_plane(&device).unwrap();
        assert!(visual.water_plane_inputs.is_some());

        visual.water_rules.water_type = 0;
        visual.ensure_water_plane(&device).unwrap();
        assert!(visual.water_plane.is_none());
    }

    #[test]
    fn draw_area_ground_tracks_window_and_native_height_edits() {
        crate::test_support::ensure_ambient_host();
        let mut visual = TerrainVisualImpl::new();
        let mut heightmap = HeightMap::new(6, 4, 255.0, 10.0);
        heightmap.heights.fill(1.0);
        heightmap.set_raw_height(4, 2, 96);
        visual.load_heightmap_from_data(heightmap, None, None).unwrap();
        visual.draw_width = 3;
        visual.draw_height = 4;
        assert_eq!(visual.draw_area_ground_height(), Some(255.0));
        assert_eq!(visual.draw_area_ground_height(), Some(255.0));

        visual.draw_origin_x = 3;
        assert_eq!(visual.draw_area_ground_height(), Some(96.0));
        visual.apply_accepted_height(5, 2, 17);
        assert_eq!(visual.draw_area_ground_height(), Some(17.0));
        let mut canonical = generals_sim::terrain::TerrainHeightMap::default();
        canonical.admit(6, 4, 1, vec![83; 24]).unwrap();
        assert!(visual.admit_canonical_height_grid(&canonical).is_err());
        assert_eq!(visual.draw_area_ground_height(), Some(17.0));

        canonical.admit(6, 4, 0, vec![83; 24]).unwrap();
        visual.admit_canonical_height_grid(&canonical).unwrap();
        assert_eq!(visual.draw_area_ground_height(), Some(83.0));
    }

    #[test]
    fn bounded_seismic_dome_matches_the_full_grid() {
        let data = HeightMap::new(61, 47, 10.0, 3.4);
        for (x, z, radius) in [(-0.2, 4.0, 18.0), (81.3, 46.7, 31.5), (204.0, 156.4, 11.0)] {
            let mut node = SeismicSimulationNode::new(Vec3::new(x, 0.0, z), radius + 1.0, 0.6);
            node.life = 2;
            let mut expected = data.clone();
            for y in 0..data.height {
                for x in 0..data.width {
                    let dx = x as f32 * data.scale - node.center.x;
                    let dz = y as f32 * data.scale - node.center.z;
                    let distance = (dx * dx + dz * dz).sqrt();
                    if distance < node.radius {
                        let factor = (1.0 - distance / node.radius).max(0.0);
                        let offset = (node.magnitude / node.life as f32) * factor
                            * (PI * distance / node.radius / 2.0).cos();
                        expected.heights[(y * data.width + x) as usize] =
                            offset.clamp(0.0, data.max_height);
                    }
                }
            }
            let mut map = data.clone();
            TerrainVisualImpl::apply_seismic_effect(&mut ChunkManager::new(), &node, &mut map);
            assert!(map.heights.iter().zip(&expected.heights)
                .all(|(actual, expected)| actual.to_bits() == expected.to_bits()));
        }
    }

    #[test]
    fn terrain_draw_window_tracks_visible_ground_instead_of_camera_eye() {
        crate::test_support::ensure_ambient_host();
        // At C++'s default pitch, the view eye sits hundreds of world units
        // behind the visible terrain. Centering 129 cells on the eye clips the
        // far rows even while they pass frustum culling.
        let eye = Vec3::new(1_750.0, 310.0, 1_310.0);
        let look = Vec3::new(1_750.0, 0.0, 1_714.0);
        let view = Mat4::look_at_rh(eye, look, Vec3::Y);
        let projection = Mat4::perspective_rh(38.5_f32.to_radians(), 4.0 / 3.0, 10.0, 12_000.0);
        let center = frustum_ground_footprint_center(view, projection, 0.0)
            .expect("pitched tactical view must meet the terrain plane");
        assert!((center.x - look.x).abs() < 0.1);
        assert!(
            center.y > look.z,
            "footprint should extend ahead of look-at"
        );

        let mut visual = TerrainVisualImpl::new();
        visual.config.world_size = (3_500.0, 3_500.0);
        visual.height_map = Some(HeightMap::new(350, 350, 255.0, 10.0));
        visual.reset_draw_area_state();
        visual.recenter_draw_area_for_view(view, projection, view.inverse().transform_point3(Vec3::ZERO));
        let eye_centered_origin = (eye.z / 10.0 - visual.draw_height as f32 / 2.0) as i32;
        assert!(
            visual.draw_origin_y > eye_centered_origin + 20,
            "draw window must move toward the visible far terrain"
        );

        let horizon_view = Mat4::look_at_rh(eye, eye + Vec3::Z, Vec3::Y);
        visual.recenter_draw_area_for_view(horizon_view, projection, horizon_view.inverse().transform_point3(Vec3::ZERO));
        assert_eq!(visual.draw_origin_y, eye_centered_origin);
    }

    #[test]
    fn cinematic_horizon_keeps_ground_under_distant_buildings() {
        crate::test_support::ensure_ambient_host();
        let mut visual = TerrainVisualImpl::new();
        // MD_GLA01, INTRO_Cam Pos 15. The city is in the map border.
        let mut map = HeightMap::new(675, 640, 255.0, 10.0);
        map.border_size = 200;
        visual.height_map = Some(map);
        visual.reset_draw_area_state();
        let eye = Vec3::new(4_001.0, 50.0, 1_209.0);
        let view = Mat4::look_at_rh(eye, Vec3::new(3_997.0, 10.0, 522.0), Vec3::Y);
        let projection = Mat4::perspective_rh(38.5_f32.to_radians(), 1.6, 10.0, 12_000.0);
        visual.recenter_draw_area_for_view(view, projection, eye);
        let frustum = ViewFrustum {
            planes: [Vec3::ZERO; 6],
            view_matrix: view,
            projection_matrix: projection,
        };
        visual.chunk_manager.create_chunks_for_region(
            Vec3::new(2_480.0, 0.0, -80.0),
            Vec3::new(4_080.0, 0.0, 240.0),
            320.0,
        ).unwrap();
        let bounds = visual.draw_area_bounds_world();
        let mut sample = |x| {
            let chunk = visual.chunk_manager
                .get_chunk_at_position_mut(&Vec3::new(x, 0.0, 76.0)).unwrap();
            assert!(!TerrainVisualImpl::chunk_intersects_xz(chunk, bounds));
            chunk.visible = chunk.is_visible(&frustum);
            (chunk.id, chunk.visible)
        };
        let (ahead, visible) = sample(3_978.0);
        assert!(visible);
        let (outside, visible) = sample(2_600.0);
        assert!(!visible);
        let draw = visual.chunk_ids_for_gpu_draw();
        assert!(draw.contains(&ahead));
        assert!(!draw.contains(&outside));

        // Scene Setup requests 4. HeightMap.cpp:1195 accepts 1 through 4,
        // adding 32 samples per step. Intro Done restores the normal grid.
        for (amount, size) in [(4, 257), (2, 193), (0, 129), (5, 129)] {
            visual.oversize_terrain(amount);
            assert_eq!((visual.draw_width, visual.draw_height), (size, size));
            let ground = visual.chunk_manager.get_chunk(ahead).unwrap();
            assert_eq!(TerrainVisualImpl::chunk_intersects_xz(ground, visual.draw_area_bounds_world()), amount == 4);
        }
    }

    #[test]
    fn bordered_draw_window_uses_authored_heightmap_sample_coordinates() {
        crate::test_support::ensure_ambient_host();
        // C++ HeightMap.cpp ADJUST_FROM_INDEX_TO_REAL and updateCenter use
        // MAP_XY_FACTOR plus the stored border, even though camera bounds use
        // only the playable interior. A 200-sample map with 20 border samples
        // has 1600 playable world units but 10 world units per sample.
        let mut heightmap = HeightMap::new(200, 200, 255.0, 10.0);
        heightmap.border_size = 20;
        let mut visual = TerrainVisualImpl::new();
        visual.config.world_size = (1_600.0, 1_600.0);
        visual.height_map = Some(heightmap);
        visual.reset_draw_area_state();

        visual.recenter_draw_area_on_world_position(1_000.0, 1_000.0);
        assert_eq!(visual.draw_origin_x, 55);
        assert_eq!(visual.draw_origin_y, 55);
        assert_eq!(
            visual.draw_area_bounds_world(),
            (350.0, 350.0, 1_630.0, 1_630.0)
        );
    }

    #[test]
    fn draw_window_casts_after_border_offset_for_negative_fractional_world_position() {
        crate::test_support::ensure_ambient_host();
        let mut heightmap = HeightMap::new(200, 200, 255.0, 10.0);
        heightmap.border_size = 70;
        let mut visual = TerrainVisualImpl::new();
        visual.config.world_size = (600.0, 600.0);
        visual.height_map = Some(heightmap);
        visual.reset_draw_area_state();

        // C++: Int((-9.9 / 10) + 70 - (129 / 2.0)) == 4.
        visual.recenter_draw_area_on_world_position(-9.9, -9.9);
        assert_eq!((visual.draw_origin_x, visual.draw_origin_y), (4, 4));
        assert_eq!(
            visual.draw_area_bounds_world(),
            (-660.0, -660.0, 620.0, 620.0)
        );
    }

    fn runtime_road_segment(
        start: [f32; 3],
        end: [f32; 3],
        width: f32,
        width_in_texture: f32,
        road_type_id: u32,
        start_is_join: bool,
    ) -> RuntimeRoadVisualSegment {
        RuntimeRoadVisualSegment {
            start,
            end,
            width,
            template_name: String::new(),
            width_in_texture,
            road_type_id,
            start_is_angled: false,
            start_is_join,
            end_is_angled: false,
            end_is_join: false,
            curve_radius: 0.0,
        }
    }

    #[test]
    fn rail_switch_trims_both_main_ends_and_selects_the_authored_branch() {
        for (x, y, expected, left, right) in [
            (100.0, 100.0, "__SYNTH_H__", 4.6, 20.5),
            (-100.0, 100.0, "__SYNTH_H_FLIP__", 20.5, 4.6),
            (100.0, -100.0, "__SYNTH_H_FLIP__", 4.6, 20.5),
            (0.0, 100.0, "__SYNTH_TEE__", 10.0, 10.0),
        ] {
            let center = [0.0, 3.0, 0.0];
            let rail = |a, b| runtime_road_segment(a, b, 20.0, 0.95, 1, false);
            let mut rails = [
                rail([-100.0, 3.0, 0.0], center),
                rail(center, [100.0, 3.0, 0.0]),
                rail(center, [x, 3.0, y]),
            ];
            let topology = TerrainVisualImpl::compute_runtime_road_topology(&rails);
            let mut miters = [[None; 2]; 3];
            let joins = TerrainVisualImpl::synthesize_runtime_intersection_segments(
                &mut rails, &mut miters, &topology,
            );
            assert_eq!(joins.len(), 1);
            assert_eq!(joins[0].template_name, expected);
            assert_eq!(joins[0].start, center);
            assert_eq!(joins[0].end, [0.0, 3.0, y.signum() * 10.0]);
            assert!((rails[0].end[0] + left).abs() < 0.001);
            assert!((rails[1].start[0] - right).abs() < 0.001);
            let reach = if x == 0.0 { 10.0 } else { 21.0 };
            assert!((rails[2].start[0].hypot(rails[2].start[2]) - reach).abs() < 0.001);
            assert_eq!(miters[0][1].unwrap().top[1], 9.5);
            assert_eq!(miters[1][0].unwrap().top[1], 9.5);
            assert!(miters[2][1].is_none());
        }
    }

    #[test]
    fn road_topology_counts_only_matching_endpoints_on_other_segments() {
        let junction = [4.003, 0.0, 12.0];
        let same_cell = [4.004, 0.0, 12.0];
        let higher = [4.003, 1.0, 12.0];
        let remote = [40.0, 0.0, 12.0];
        let road = |start, end, kind| runtime_road_segment(start, end, 60.0, 0.95, kind, false);
        let topology = TerrainVisualImpl::compute_runtime_road_topology(&[
            road(junction, remote, 1),
            road(same_cell, junction, 1),
            road(junction, remote, 2),
            road(higher, remote, 1),
            road(remote, junction, 1),
        ]);
        let flags: Vec<_> = topology
            .iter()
            .map(|endpoints| {
                (
                    endpoints.start_count,
                    endpoints.end_count,
                    endpoints.start_last,
                    endpoints.end_last,
                )
            })
            .collect();
        assert_eq!(
            flags,
            [
                (3, 2, false, false),
                (2, 2, false, false),
                (0, 0, true, true),
                (0, 2, true, false),
                (2, 3, true, true),
            ]
        );
    }

    #[test]
    fn road_admission_preserves_link_orientation_and_rejects_reversed_duplicates() {
        let a = [10.0, 0.0, 0.0];
        let b = [20.0, 0.0, 0.0];
        let c = [30.0, 0.0, 0.0];
        let d = [10.0, 0.0, 20.0];
        let e = [20.0, 0.0, 20.0];
        let roads = [
            runtime_road_segment(a, b, 8.0, 1.0, 1, false),
            runtime_road_segment(d, e, 8.0, 1.0, 1, false),
            runtime_road_segment(c, b, 8.0, 1.0, 1, true),
            runtime_road_segment(b, a, 8.0, 1.0, 1, true),
            runtime_road_segment(b, a, 8.0, 1.0, 2, true),
        ];

        let ordered = TerrainVisualImpl::order_runtime_road_segments(&roads);
        let spans: Vec<_> = ordered
            .iter()
            .map(|road| (road.start, road.end, road.road_type_id))
            .collect();
        assert_eq!(spans, [(b, c, 1), (a, b, 1), (d, e, 1), (b, a, 2)]);
        assert!(!ordered[0].start_is_join);
        assert!(ordered[0].end_is_join);
    }

    pub(super) fn lone_eagle_road_corner_segments() -> [RuntimeRoadVisualSegment; 2] {
        let corner = [3088.018_1, 0.0, 2180.012_7];
        let mut first = runtime_road_segment(
            corner,
            [3156.723, 0.0, 2903.125],
            60.0,
            0.95,
            1,
            false,
        );
        let mut second = runtime_road_segment(
            corner,
            [3179.144_5, 0.0, 1925.486_1],
            60.0,
            0.95,
            1,
            false,
        );
        first.curve_radius = 0.5;
        second.curve_radius = 0.5;
        [first, second]
    }

    #[test]
    fn disconnected_order_and_reversed_roads_still_share_both_shoulders() {
        let [mut a, mut b] = lone_eagle_road_curve_segments();
        a.curve_radius = 0.;
        b.curve_radius = 0.;
        TerrainVisualImpl::reverse_road(&mut b);
        let mut roads = vec![a, runtime_road_segment([0.; 3], [120., 0., 0.], 60., 0.95, 1, false), b];
        let topology = TerrainVisualImpl::compute_runtime_road_topology(&roads);
        let joins = TerrainVisualImpl::insert_runtime_curve_segments(&mut roads, &topology);
        let left = joins[0][0].unwrap();
        let right = joins[2][0].unwrap();
        assert_eq!(left.top, right.bottom);
        assert_eq!(left.bottom, right.top);
        assert_eq!(joins[1], [None; 2]);
    }

    #[test]
    fn lone_eagle_road_corner_shares_cpp_miter_edges() {
        crate::test_support::ensure_ambient_host();
        let roads = lone_eagle_road_corner_segments();
        let corner = roads[0].start;
        let mut visual = TerrainVisualImpl::new();
        visual.set_runtime_map_road_segments(&roads, &[]).unwrap();
        let (mut start, mut end, mut count) = (None, None, 0);
        visual.road_system.for_each_visible_overlay_source(|_, segment| {
            count += 1;
            if segment.start.to_array() == corner {
                start = segment.properties.w3d_miters[0];
            }
            if segment.end.to_array() == corner {
                end = segment.properties.w3d_miters[1];
            }
        });
        assert_eq!(count, 2, "the source's 25.126° corner uses a miter");
        let start = start.expect("miter on the outgoing road");
        assert_eq!(Some(start), end, "both strips must share their two edge points");
        assert!((Vec2::from_array(start.top) - Vec2::new(3059.045_2, 2176.385_7)).length() < 0.002);
        assert!((Vec2::from_array(start.bottom) - Vec2::new(3116.991, 2183.639_6)).length() < 0.002);
    }

    pub(super) fn lone_eagle_road_curve_segments() -> [RuntimeRoadVisualSegment; 2] {
        // From Lone Eagle's DirtRoadSnow chain after C++ endpoint ordering.
        let corner = [3179.144_5, 0.0, 1925.486_1];
        let mut outgoing =
            runtime_road_segment(corner, [3088.018_1, 0.0, 2180.012_7], 60.0, 0.95, 1, false);
        let mut incoming =
            runtime_road_segment([3038.509, 0.0, 1749.812_5], corner, 60.0, 0.95, 1, false);
        outgoing.curve_radius = 0.5;
        incoming.curve_radius = 0.5;
        [outgoing, incoming]
    }

    #[test]
    fn lone_eagle_tight_road_curve_keeps_cpp_footprint() {
        crate::test_support::ensure_ambient_host();
        let mut visual = TerrainVisualImpl::new();
        visual
            .set_runtime_map_road_segments(&lone_eagle_road_curve_segments(), &[])
            .unwrap();
        visual
            .update_native(
                TerrainVisualMotion {
                    frame: 0,
                    paused: false,
                    gravity: 0.0,
                    breeze: Default::default(),
                },
                None,
            )
            .unwrap();
        let mut bottom_left = Vec::new();
        visual
            .road_system
            .for_each_visible_overlay_source(|_, segment| {
                if segment
                    .properties
                    .texture_override
                    .as_ref()
                    .is_some_and(|metadata| metadata.contains("Kind=CURVE"))
                {
                    let vertex = &segment.geometry.as_ref().unwrap().vertices[0];
                    bottom_left.push(Vec2::new(vertex.position[0], vertex.position[2]));
                }
            });
        // W3DRoadBuffer::insertCurveSegmentAt then loadCurve, using width 60,
        // width-in-texture 0.95, and the two authored tight endpoint flags.
        let cpp_bottom_left = [
            Vec2::new(3205.397_7, 1919.000_2),
            Vec2::new(3192.394_8, 1891.874),
        ];
        assert_eq!(bottom_left.len(), cpp_bottom_left.len());
        for (actual, expected) in bottom_left.into_iter().zip(cpp_bottom_left) {
            assert!(
                (actual - expected).length() < 0.005,
                "{actual:?} vs {expected:?}"
            );
        }
    }

    #[test]
    fn alpha_join_synthesis_scales_texture_width_not_road_width_like_cpp() {
        crate::test_support::ensure_ambient_host();
        let source_width = 10.0;
        let segments = vec![
            runtime_road_segment(
                [0.0, 0.0, 0.0],
                [20.0, 0.0, 0.0],
                source_width,
                2.0,
                1,
                true,
            ),
            runtime_road_segment([-5.0, 0.0, -5.0], [5.0, 0.0, 5.0], 10.0, 1.0, 2, false),
        ];
        let topology = vec![
            RuntimeRoadEndpointTopology {
                start_count: 0,
                end_count: 1,
                start_last: true,
                end_last: true,
            },
            RuntimeRoadEndpointTopology::default(),
        ];

        let (joins, _) =
            TerrainVisualImpl::synthesize_runtime_cross_type_join_segments(&segments, &topology);

        assert_eq!(joins.len(), 1);
        assert!((joins[0].width - source_width).abs() < 0.001);
        assert!(joins[0].width_in_texture > source_width);
    }

    #[test]
    fn terrain_static_diffuse_uses_negative_light_position_and_clamps() {
        crate::test_support::ensure_ambient_host();
        let diffuse = TerrainVisualImpl::terrain_static_diffuse_from_normal(
            Vec3::Y,
            &[(Vec3::new(0.0, -1.0, 0.0), [0.6, 0.5, 0.4])],
            [0.2, 0.2, 0.2],
        );
        assert_eq!(diffuse, [0.8, 0.7, 0.6, 1.0]);

        let clamped = TerrainVisualImpl::terrain_static_diffuse_from_normal(
            Vec3::Y,
            &[(Vec3::new(0.0, -1.0, 0.0), [0.8, 0.8, 0.8])],
            [0.5, 0.4, 0.3],
        );
        assert_eq!(clamped, [1.0, 1.0, 1.0, 1.0]);
    }

    #[test]
    fn terrain_static_diffuse_sums_all_global_lights_like_do_the_light() {
        crate::test_support::ensure_ambient_host();
        // C++ doTheLight (BaseHeightMap.cpp:556-566) adds clamp(N·L,0,1)*diffuse
        // for every global light on top of light-0 ambient.
        let multi = TerrainVisualImpl::terrain_static_diffuse_from_normal(
            Vec3::Y,
            &[
                (Vec3::new(0.0, -1.0, 0.0), [0.3, 0.3, 0.3]),
                (Vec3::new(0.0, -1.0, 0.0), [0.3, 0.3, 0.3]),
            ],
            [0.2, 0.2, 0.2],
        );
        assert_eq!(multi, [0.8, 0.8, 0.8, 1.0]);
    }

    #[test]
    fn terrain_shader_fogs_only_when_fog_range_is_set() {
        crate::test_support::ensure_ambient_host();
        let shader = include_str!("../../shaders/terrain.wgsl");
        assert!(
            shader.contains("fog_span > 0.0"),
            "terrain FS must skip fog when fog_end <= fog_start"
        );
        assert!(
            !shader.contains("final_color = mix(final_color, uniforms.fog_color, fog_factor);")
                || shader.contains("if (fog_span > 0.0)"),
            "terrain FS must not unconditionally mix fog_color"
        );

        let mut visual = TerrainVisualImpl::new();
        let (start, end) = visual.fog_range_span();
        assert!(
            end <= start,
            "default fog disabled like C++ FogEnabled(false), got {start}..{end}"
        );

        visual.set_lighting(None, None, None, Some([0.9, 0.71, 0.6]), None);
        let (start, end) = visual.fog_range_span();
        assert!(
            end <= start,
            "fog_color without fog_range must not enable peach distance fog"
        );

        visual.set_lighting(None, None, None, None, Some((100.0, 500.0)));
        assert_eq!(visual.fog_range_span(), (100.0, 500.0));
    }

    #[test]
    fn extra_blend_gpu_upload_is_called_with_non_empty_positions() {
        crate::test_support::ensure_ambient_host();
        let mut heightmap = HeightMap::new(3, 3, 255.0, 1.0);
        let mut extra = vec![0i16; 9];
        extra[0] = 2; // cell (0,0)
        extra[4] = 3; // cell (1,1)
        heightmap.assign_extra_blend_tile_ndxes(extra);

        let mut visual = TerrainVisualImpl::new();
        visual
            .load_heightmap_from_data(heightmap, None, None)
            .expect("runtime heightmap should load");

        assert_eq!(visual.extra_blend_tile_count(), 2);
        assert_eq!(
            visual.extra_blend_tile_positions(),
            &[0 | (0 << 16), 1 | (1 << 16)]
        );

        visual.upload_extra_blend_overlay();
        let upload = visual.last_extra_blend_gpu_upload();
        assert!(
            !upload.is_empty(),
            "GPU extra-blend upload must be non-empty"
        );
        assert_eq!(upload.tile_count, 2);
        assert_eq!(upload.positions, vec![0 | (0 << 16), 1 | (1 << 16)]);
        assert!(
            upload.vertex_count >= 12,
            "two extra-blend tiles must upload at least 12 verts"
        );
        assert!(
            upload.index_count >= 12,
            "two extra-blend tiles must upload 6 indices each"
        );
    }

    #[test]
    fn extra_blend_ndxes_produce_non_empty_draw_mesh() {
        crate::test_support::ensure_ambient_host();
        let mut heightmap = HeightMap::new(3, 3, 255.0, 1.0);
        let mut extra = vec![0i16; 9];
        extra[0] = 2;
        heightmap.assign_extra_blend_tile_ndxes(extra);

        let mut visual = TerrainVisualImpl::new();
        visual
            .load_heightmap_from_data(heightmap, None, None)
            .expect("runtime heightmap should load");

        let mesh = visual.build_extra_blend_draw_mesh();
        assert!(
            mesh.vertex_count() >= 6,
            "one extra-blend tile must emit two triangles (vert count >= 6)"
        );
        assert_eq!(mesh.index_count(), 6);
        assert_eq!(mesh.tile_count, 1);
    }

    #[test]
    fn extra_blend_window_uses_only_its_rows_and_reindexes_on_map_load() {
        crate::test_support::ensure_ambient_host();
        let mut map = HeightMap::new(5, 6, 255.0, 1.0);
        let mut indices = vec![0; 30];
        indices[1] = 2;
        indices[11] = 2;
        indices[21] = 2;
        map.assign_extra_blend_tile_ndxes(indices);

        let mut visual = TerrainVisualImpl::new();
        visual.load_heightmap_from_data(map, None, None).unwrap();
        visual.draw_origin_x = 0;
        visual.draw_origin_y = 2;
        visual.draw_width = 5;
        visual.draw_height = 3;
        let mesh = visual.build_extra_blend_draw_mesh();
        assert_eq!(mesh.tile_count, 1);
        assert!(mesh.vertices.iter().all(|v| (2.0..=3.0).contains(&v.position[2])));

        visual.draw_origin_y = 1;
        visual.draw_height = 2;
        assert!(visual.build_extra_blend_draw_mesh().is_empty());

        let replacement = HeightMap::new(5, 6, 255.0, 1.0);
        visual.load_heightmap_from_data(replacement, None, None).unwrap();
        assert!(visual.extra_blend_tile_positions().is_empty());
        assert!(visual.build_extra_blend_draw_mesh().is_empty());
    }

    #[test]
    fn extra_blend_draw_increments_when_tiles_exist_and_stays_zero_when_none() {
        crate::test_support::ensure_ambient_host();
        let mut with_tiles = HeightMap::new(3, 3, 255.0, 1.0);
        let mut extra = vec![0i16; 9];
        extra[0] = 2;
        with_tiles.assign_extra_blend_tile_ndxes(extra);

        let mut visual = TerrainVisualImpl::new();
        visual
            .load_heightmap_from_data(with_tiles, None, None)
            .expect("runtime heightmap should load");
        visual.upload_extra_blend_overlay();
        assert_eq!(visual.extra_blend_draw_count(), 0);
        assert!(visual.extra_blend_draw());
        assert_eq!(visual.extra_blend_draw_count(), 1);
        assert!(visual.extra_blend_draw());
        assert_eq!(visual.extra_blend_draw_count(), 2);

        let empty_map = HeightMap::new(3, 3, 255.0, 1.0);
        let mut empty_visual = TerrainVisualImpl::new();
        empty_visual
            .load_heightmap_from_data(empty_map, None, None)
            .expect("empty heightmap should load");
        empty_visual.upload_extra_blend_overlay();
        assert_eq!(empty_visual.extra_blend_draw_count(), 0);
        assert!(!empty_visual.extra_blend_draw());
        assert_eq!(empty_visual.extra_blend_draw_count(), 0);
    }

    #[test]
    fn receiving_world_blend_setting_filters_authored_three_material_cell() {
        use crate::terrain::textures::{BlendTileInfo, FLIPPED_MASK, INVERTED_MASK};
        crate::test_support::ensure_ambient_host();
        let mut map = HeightMap::new(3, 3, 255.0, 1.0);
        map.tile_ndxes[0] = 1;
        map.blend_tile_ndxes[0] = 1;
        map.extra_blend_tile_ndxes[0] = 2;
        let mut base = BlendTileInfo::new();
        base.blend_ndx = 2;
        base.horiz = 1;
        base.inverted = INVERTED_MASK | FLIPPED_MASK;
        let mut third = BlendTileInfo::new();
        third.blend_ndx = 3;
        third.vert = 1;
        map.blended_tiles = vec![BlendTileInfo::new(), base, third];

        let mut disabled = TerrainVisualImpl::new();
        disabled.set_use_3way_terrain_blends(0);
        disabled.load_heightmap_from_data(map.clone(), None, None).unwrap();
        let mut enabled = TerrainVisualImpl::new();
        enabled.set_use_3way_terrain_blends(1);
        enabled.load_heightmap_from_data(map.clone(), None, None).unwrap();
        let mut debug = TerrainVisualImpl::new();
        debug.set_use_3way_terrain_blends(2);
        debug.load_heightmap_from_data(map, None, None).unwrap();

        let off_map = disabled.height_map.as_ref().unwrap();
        let on_map = enabled.height_map.as_ref().unwrap();
        assert_eq!(off_map.extra_blend_tile_ndxes[0], 0);
        assert_eq!(off_map.blended_tiles[1].inverted, INVERTED_MASK);
        assert_eq!(on_map.blended_tiles[1].inverted, INVERTED_MASK | FLIPPED_MASK);
        assert_eq!(on_map.get_extra_alpha_uv_data(0, 0).unwrap().alpha, [0, 0, 255, 255]);
        assert!(disabled.build_extra_blend_draw_mesh().is_empty());
        assert_eq!(enabled.build_extra_blend_draw_mesh().index_count(), 6);
        assert!(!authored_cell_flip(off_map, &[], 0, 0, 1, Some(&off_map.blended_tiles[1])));
        assert!(authored_cell_flip(on_map, &[], 0, 0, 1, Some(&on_map.blended_tiles[1])));
        assert_eq!(debug.build_extra_blend_draw_mesh().index_count(), 6);
        assert!(!disabled.extra_blend_draw());
        assert!(enabled.extra_blend_draw());
        enabled.set_use_3way_terrain_blends(0);
        assert!(!enabled.extra_blend_draw());
        assert!(debug.extra_blend_draw());
    }

    #[test]
    fn admitted_cliff_uv_flip_does_not_change_extra_blend_diagonal() {
        use crate::terrain::textures::{BlendTileInfo, INVERTED_MASK};
        crate::test_support::ensure_ambient_host();
        let mut map = HeightMap::new(3, 3, 0.0, 1.0);
        map.adjust_cliff_textures = true;
        map.cliff_info = vec![
            crate::terrain::TCliffInfo::default(),
            crate::terrain::TCliffInfo { flip: true, tile_index: 4, ..Default::default() },
        ];
        map.cliff_info_ndxes[0] = 1;
        let mut extra = BlendTileInfo::new();
        extra.blend_ndx = 4;
        extra.right_diagonal = 1;
        extra.inverted = INVERTED_MASK;
        map.blended_tiles = vec![BlendTileInfo::new(), extra];
        map.extra_blend_tile_ndxes[0] = 1;
        let mut visual = TerrainVisualImpl::new();
        visual.set_use_3way_terrain_blends(1);
        visual.load_heightmap_from_data(map, None, None).unwrap();

        let mesh = visual.build_extra_blend_draw_mesh();
        assert_eq!(mesh.vertices.len(), 6);
        // Retail starts at corner 0 for an inverted right diagonal. A cliff
        // UV's own flip flag is not an alpha triangle flip.
        assert_eq!(mesh.vertices[0].position, [0.0, 0.0, 0.0]);
        assert_eq!(mesh.vertices[1].position, [1.0, 0.0, 1.0]);
        assert_eq!(mesh.vertices[2].position, [0.0, 0.0, 1.0]);
        assert_eq!(mesh.vertices[0].color[3], 0.0);
        assert_eq!(mesh.vertices[1].color[3], 0.0);
        assert_eq!(mesh.vertices[2].color[3], 0.0);
    }

    #[test]
    fn water_tracks_flush_is_called_from_live_water_record() {
        crate::test_support::ensure_ambient_host();
        // C++ WaterTracksRenderSystem::flush (W3DWaterTracks.cpp) is invoked
        // from the live water record (W3DWater.cpp / TerrainVisual update).
        let mut visual = TerrainVisualImpl::new();
        let handle = visual
            .water_tracks_mut()
            .bind_track(crate::terrain::WaterTrackType::Pond)
            .expect("bind pond wake");
        visual.water_tracks_mut().track_mut(handle).unwrap().init(
            18.0,
            28.0,
            Vec2::new(10.0, 20.0),
            Vec2::new(10.0, 21.0),
            "wave256.tga",
            0,
        );
        visual.flush_water_tracks();
        let flush = visual.last_water_tracks_flush();
        assert!(
            !flush.vertices.is_empty(),
            "live water record must flush wakes"
        );
        assert!(!flush.indices.is_empty());
        assert_eq!(flush.ranges[0].texture_name, "wave256.tga");

        let regions_at = |height| {
            let mut regions = generals_sim::terrain::TerrainRegions::default();
            let mut pool = game_engine::polygon_trigger::PolygonTrigger::new(
                7, "WakePool".into(), Vec::new(),
            );
            pool.set_water_area(true);
            for (x, y) in [(-100, -100), (100, -100), (100, 100), (-100, 100)] {
                pool.add_point(glam::IVec3::new(x, y, height));
            }
            regions.add_trigger(pool);
            regions
        };
        let first = regions_at(16);
        let peer = regions_at(32);
        for (regions, expected) in [(&first, 17.5), (&peer, 33.5), (&first, 17.5)] {
            visual.flush_water_tracks_with_regions(regions);
            let vertices = &visual.last_water_tracks_flush().vertices;
            assert!(!vertices.is_empty());
            assert!(vertices.iter().all(|vertex| vertex.z == expected));
        }
    }

    #[test]
    fn runtime_bridges_use_authored_model_scale_towers_not_granite() {
        crate::test_support::ensure_ambient_host();
        // C++ W3DBridge::load (W3DBridgeBuffer.cpp:182-191) uses findBridge
        // BridgeModelName + BridgeScale + TowerObjectName*, not granite ribbons.
        use crate::terrain::roads::{RoadType, StoneType};
        use game_engine::common::ascii_string::AsciiString;

        const TEMPLATE: &str = "hq_mlu40_AuthoredBridge";
        let mut roads = game_engine::common::ini::ini_road::TerrainRoadCollection::new();
        let bridge = roads.new_bridge(AsciiString::from(TEMPLATE));
        bridge.bridge_model_name = AsciiString::from("CBBridgeSt");
        bridge.bridge_scale = 0.7;
        bridge.tower_object_name[0] = AsciiString::from("TowerFromLeft");
        bridge.tower_object_name[1] = AsciiString::from("TowerFromRight");
        bridge.tower_object_name[2] = AsciiString::from("TowerToLeft");
        bridge.tower_object_name[3] = AsciiString::from("TowerToRight");

        let mut visual = TerrainVisualImpl::new();
        visual.admit_road_presentation(roads.presentation());
        visual
            .set_runtime_bridge_segments(&[(
                [0.0, 0.0, 0.0],
                [120.0, 0.0, 0.0],
                12.0,
                TEMPLATE.to_string(),
            )])
            .expect("authored bridge should bake");

        let mut found = 0usize;
        visual
            .road_system
            .for_each_visible_overlay_source(|road, segment| {
                found += 1;
                assert_eq!(road.name, TEMPLATE);
                assert!(
                    !matches!(
                        road.road_type,
                        RoadType::StoneBridge {
                            stone_type: StoneType::Granite,
                            ..
                        }
                    ),
                    "must not invent granite StoneBridge ribbons"
                );
                let override_text = segment
                    .properties
                    .texture_override
                    .as_deref()
                    .expect("authored override");
                assert!(override_text.contains("BridgeModelName=CBBridgeSt"));
                assert!(override_text.contains("BridgeScale=0.700000"));
                assert!(override_text.contains("TowerObjectNameFromLeft=TowerFromLeft"));
                assert!(override_text.contains("TowerObjectNameToRight=TowerToRight"));
                let geometry = segment.geometry.as_ref().expect("authored span mesh");
                assert!(!geometry.vertices.is_empty());
                assert!(!geometry.indices.is_empty());
            });
        assert_eq!(found, 1);

        let mut visual_unknown = TerrainVisualImpl::new();
        visual_unknown
            .set_runtime_bridge_segments(&[(
                [0.0, 0.0, 0.0],
                [80.0, 0.0, 0.0],
                10.0,
                "hq_mlu40_MissingBridge".to_string(),
            )])
            .expect("unknown template is fail-closed skip");
        let mut unknown = 0usize;
        visual_unknown
            .road_system
            .for_each_visible_overlay_source(|_, _| unknown += 1);
        assert_eq!(unknown, 0, "unknown template must not bake granite");
    }

    #[test]
    fn terrain_light_runs_match_full_bake_and_limit_uploads() {
        use bytemuck::Zeroable;
        use crate::fx_list::{DisplayLightPulse, DisplayLightScene, create_display_light_pulse, scene_dynamic_lights};
        let mut scene = DisplayLightScene::default();
        for x in [180., 185., 2000.] {
            assert!(create_display_light_pulse(&mut scene, DisplayLightPulse {
                pos: [x, 0., 3.], color: [0.17, 0.22, 0.05],
                inner_radius: 10., outer_radius: 20., increase_frames: 1, decay_frames: 1,
            }));
        }
        let lights = scene_dynamic_lights(&scene);
        let mut vertices = vec![TerrainVertex::zeroed(); 3 * LightRun::LEN + 1];
        let bases = vec![[0.2, 0.2, 0.2, 1.]; vertices.len()];
        for (i, vertex) in vertices.iter_mut().enumerate() {
            vertex.position = [i as f32, 0., 0.];
            vertex.normal = [0., 1., 0.];
            vertex.color = bases[i];
        }
        let mut runs = LightRun::build(&vertices);
        let dirty = LightRun::update(&mut runs, &mut vertices, &bases, &lights);
        assert!(!dirty.is_empty() && dirty.start >= 128 && dirty.end <= 256, "{dirty:?}");
        for (i, vertex) in vertices.iter().enumerate() {
            assert_eq!(vertex.color, ChunkLightMode::PossiblyLit.bake(vertex, bases[i], &lights));
        }
        assert!(LightRun::update(&mut runs, &mut vertices, &bases, &lights).is_empty());
        assert_eq!(LightRun::update(&mut runs, &mut vertices, &bases, &[]), dirty);
        assert!(vertices.iter().zip(bases).all(|(v, base)| v.color == base));
    }

    #[test]
    fn live_chunk_upload_bakes_do_the_dynamic_light() {
        crate::test_support::ensure_ambient_host();
        use crate::fx_list::{
            DisplayLightPulse, DisplayLightScene, clear_scene_dynamic_lights, create_display_light_pulse,
            do_the_dynamic_light, drain_display_light_pulses, scene_dynamic_lights,
        };

        let mut scene = DisplayLightScene::default();
        let _ = drain_display_light_pulses(&mut scene);
        clear_scene_dynamic_lights(&mut scene);
        assert!(create_display_light_pulse(&mut scene, DisplayLightPulse {
            pos: [0.0, 0.0, 3.0],
            color: [1.0, 0.0, 0.0],
            inner_radius: 10.0,
            outer_radius: 20.0,
            increase_frames: 1,
            decay_frames: 1,
        }));
        let lights = scene_dynamic_lights(&scene);
        let static_rgba = [0.2, 0.2, 0.2, 1.0];
        let baked = TerrainVisualImpl::bake_terrain_vertex_dynamic_light(
            [0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            static_rgba,
            &lights,
        );
        let expected = {
            let packed = ((0.2 * 255.0) as u32)
                | (((0.2 * 255.0) as u32) << 8)
                | (((0.2 * 255.0) as u32) << 16)
                | (255 << 24);
            let lit = do_the_dynamic_light([0.0, 0.0, 0.0], [0.0, 0.0, 1.0], packed, &lights);
            [
                ((lit >> 16) & 0xFF) as f32 / 255.0,
                ((lit >> 8) & 0xFF) as f32 / 255.0,
                (lit & 0xFF) as f32 / 255.0,
                ((lit >> 24) & 0xFF) as f32 / 255.0,
            ]
        };
        assert_eq!(baked, expected);
        assert_ne!(
            baked, static_rgba,
            "pulse must change sun-lit terrain color"
        );

        clear_scene_dynamic_lights(&mut scene);
    }

    #[test]
    fn add_terrain_scorch_forces_visual_rebuild_and_exscorch01() {
        crate::test_support::ensure_ambient_host();
        let mut visual = TerrainVisualImpl::new();
        assert!(
            !visual.scorches_need_gpu_rebuild(),
            "empty buffer should not rebuild"
        );
        assert!(visual.add_scorch([12.0, 8.0, 0.0], 18.0, 2));
        assert_eq!(visual.scorches.scorches_in_buffer, 0);
        assert!(visual.scorches.len() > 0);
        assert!(
            visual.scorches_need_gpu_rebuild(),
            "addScorch zeros m_scorchesInBuffer so drawScorches rebuilds"
        );

        let height = HeightMap::new(8, 8, 0.0, 10.0);
        let mesh = visual.scorches.update_scorches(&height, 0xffff_ffff);
        assert!(!mesh.vertices.is_empty());
        assert!(visual.scorches.scorches_in_buffer > 0);

        assert_eq!(
            TerrainVisualImpl::scorch_overlay_texture_name(),
            "EXScorch01.tga"
        );
        visual.clear_scorches();
    }

    #[test]
    fn scorch_vertex_color_rebakes_from_receiving_lighting_changes() {
        crate::test_support::ensure_ambient_host();
        let mut visual = TerrainVisualImpl::new();
        visual
            .load_heightmap_from_data(HeightMap::new(8, 8, 0.0, 10.0), None, None)
            .unwrap();
        assert!(visual.add_scorch([12.0, 8.0, 0.0], 18.0, 2));

        let first = crate::terrain::chunk::TerrainStaticLighting {
            lights: Vec::new(),
            ambient: [0.1, 0.2, 0.3],
            scorch_diffuse: [0.2, 0.4, 0.6],
        };
        assert!(visual.admit_static_lighting(first));
        let height = visual.height_map.as_ref().unwrap().clone();
        let first_diffuse = crate::terrain::scorch_mesh::scorch_diffuse_bgra(
            visual.chunk_manager.static_lighting().ambient,
            visual.chunk_manager.static_lighting().scorch_diffuse,
        );
        let first_mesh = visual.scorches.update_scorches(&height, first_diffuse);
        assert_eq!(first_mesh.vertices[0].diffuse, 0xFF33_6699);
        assert_eq!(visual.scorches.scorches_in_buffer, 1);

        let changed = crate::terrain::chunk::TerrainStaticLighting {
            lights: Vec::new(),
            ambient: [0.2, 0.1, 0.0],
            scorch_diffuse: [0.4, 0.8, 0.6],
        };
        assert!(visual.admit_static_lighting(changed));
        assert_eq!(visual.scorches.scorches_in_buffer, 0);
        let changed_diffuse = crate::terrain::scorch_mesh::scorch_diffuse_bgra(
            visual.chunk_manager.static_lighting().ambient,
            visual.chunk_manager.static_lighting().scorch_diffuse,
        );
        let changed_mesh = visual.scorches.update_scorches(&height, changed_diffuse);
        assert_eq!(changed_mesh.vertices[0].diffuse, 0xFF66_7F4C);
        assert_eq!(visual.scorches.scorches_in_buffer, 1);
        assert_ne!(
            changed_mesh.vertices[0].diffuse,
            first_mesh.vertices[0].diffuse
        );
    }

    #[test]
    fn receiving_height_effect_keeps_logical_scorches_and_invalidates_only_its_gpu_cache() {
        crate::test_support::ensure_ambient_host();
        let mut a = TerrainVisualImpl::new();
        let mut b = TerrainVisualImpl::new();
        a.load_heightmap_from_data(HeightMap::new(8, 8, 0.0, 10.0), None, None)
            .unwrap();
        b.load_heightmap_from_data(HeightMap::new(8, 8, 0.0, 10.0), None, None)
            .unwrap();
        assert!(a.add_scorch([12.0, 8.0, 0.0], 18.0, 2));
        assert!(b.add_scorch([20.0, 10.0, 0.0], 12.0, 1));
        let marks = a.scorch_marks().to_vec();
        let peer_marks = b.scorch_marks().to_vec();
        a.scorches.scorches_in_buffer = 4;
        b.scorches.scorches_in_buffer = 8;
        // The original Int lower-write can narrow -1 to 255. Native delivery
        // must copy that accepted byte, never clamp or compare it a second time.
        a.apply_accepted_height(2, 2, 255);
        assert_eq!(a.height_map.as_ref().unwrap().get_raw_height(2, 2), 255);
        assert_eq!(b.height_map.as_ref().unwrap().get_raw_height(2, 2), 0);
        assert_eq!(a.scorch_marks(), marks);
        assert_eq!(b.scorch_marks(), peer_marks);
        assert_eq!(a.scorches.scorches_in_buffer, 0);
        assert_eq!(b.scorches.scorches_in_buffer, 8);
        a.clear_scorches();
        assert!(a.scorch_marks().is_empty());
        assert_eq!(b.scorch_marks(), peer_marks);
    }

    fn bib_test_visual() -> TerrainVisualImpl {
        let mut visual = TerrainVisualImpl::new();
        let heightmap = HeightMap::new(32, 32, 255.0, 1.0);
        visual
            .load_heightmap_from_data(heightmap, None, None)
            .expect("bib test heightmap should load");
        visual
    }

    /// C++ InGameUI placement lifecycle: preview adds highlight bibs for the
    /// current blockers (W3DBibBuffer::addBib dedupes per owner, so re-adding
    /// per drag frame must not grow the set), the sync prunes owners that no
    /// longer block, and the placement end clears the Object-kind session
    /// bibs and un-highlights what remains (destroyPlacementIcons /
    /// removeHighlighting).
    #[test]
    fn placement_highlight_bib_session_adds_prunes_and_clears() {
        crate::test_support::ensure_ambient_host();
        let mut visual = bib_test_visual();
        let object = TerrainBibOwnerKind::Object;
        let drawable = TerrainBibOwnerKind::Drawable;
        let transform = Mat4::IDENTITY;

        assert!(
            visual.add_faction_bib(1, object, transform, 20.0, 20.0, false, 0.0, 0.0, true, 0.0)
        );
        assert!(
            visual.add_faction_bib(2, object, transform, 20.0, 20.0, false, 0.0, 0.0, true, 0.0)
        );
        // Same owner re-add (drag frame): update, not growth.
        assert!(
            visual.add_faction_bib(2, object, transform, 21.0, 21.0, false, 0.0, 0.0, true, 0.0)
        );
        assert_eq!(visual.terrain_bibs().len(), 2);

        // Cursor moved: only blocker 1 still blocks — owner 2 is pruned.
        visual.retain_placement_highlight_bibs(&[1]);
        assert_eq!(visual.terrain_bibs().len(), 1);
        assert_eq!(visual.terrain_bibs()[0].owner_id, 1);

        // The client place icon carries its own Drawable-kind bib; the
        // placement-end clear must keep it (minus highlight) and drop the
        // host preview bibs.
        assert!(visual.add_faction_bib(
            7, drawable, transform, 20.0, 20.0, false, 0.0, 0.0, true, 0.0
        ));
        visual.clear_placement_highlight_bibs();
        assert_eq!(visual.terrain_bibs().len(), 1);
        assert_eq!(visual.terrain_bibs()[0].owner_kind, drawable);
        assert!(!visual.terrain_bibs()[0].highlight);
    }

    /// Bib art: with TBBib.tga/TBRedBib.tga the texture drives the draw
    /// (white tint, opaque); without the art (this install ships neither
    /// TGA) the stand-in is the C++ red highlight read at partial alpha.
    #[test]
    fn bib_stand_in_is_translucent_red_when_tga_missing() {
        crate::test_support::ensure_ambient_host();
        let (highlight_color, highlight_alpha) = bib_stand_in_appearance(true, false);
        let (normal_color, normal_alpha) = bib_stand_in_appearance(false, false);
        let (art_color, art_alpha) = bib_stand_in_appearance(true, true);
        assert!(highlight_color[0] > 0.8 && highlight_color[1] < 0.4);
        assert!((0.0..1.0).contains(&highlight_alpha));
        assert!(normal_color[0] > 0.8);
        assert!((0.0..1.0).contains(&normal_alpha));
        assert_eq!(art_color, [1.0, 1.0, 1.0]);
        assert!((art_alpha - 1.0).abs() < 1.0e-6);
    }

    /// C++ W3DWater.cpp:2242-2343: the wave grid exists only over actual
    /// water — a cell fully above the water plane gets no geometry.
    #[test]
    fn water_grid_cell_is_wet_tracks_water_plane_vs_terrain() {
        crate::test_support::ensure_ambient_host();
        let mut heightmap = HeightMap::new(8, 8, 255.0, 10.0);
        // Left half flat at height 10 (wet under a plane at 15), right half
        // at height 200 (dry).
        for y in 0..8 {
            for x in 0..8 {
                heightmap.set_raw_height(x, y, if x < 4 { 10 } else { 200 });
            }
        }
        let mut visual = TerrainVisualImpl::new();
        visual
            .load_heightmap_from_data(heightmap, None, None)
            .expect("water grid test heightmap should load");

        let wet_corners = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        let dry_corners = [[50.0, 0.0], [60.0, 0.0], [60.0, 10.0], [50.0, 10.0]];
        assert!(visual.water_grid_cell_is_wet(&wet_corners, 15.0));
        assert!(!visual.water_grid_cell_is_wet(&dry_corners, 15.0));
        // Rising the plane above the terrain floods the "dry" cell.
        assert!(visual.water_grid_cell_is_wet(&dry_corners, 500.0));
    }

    /// The 4-slot chunk texture selection must rank the map's texture classes
    /// by placed-tile usage (C++ keeps every class addressable via the
    /// combiner atlas), not by map order — a rarely used class listed first
    /// must not consume a slot a heavily used class needs.
    #[test]
    fn chunk_texture_selection_ranks_classes_by_tile_usage() {
        crate::test_support::ensure_ambient_host();
        let mut visual = TerrainVisualImpl::new();
        let mut heightmap = HeightMap::new(8, 8, 255.0, 1.0);
        // 62 samples of class "Common" (firstTile 4), 2 of "Rare"
        // (firstTile 0). Map order lists Rare first.
        // C++ WorldHeightMap.cpp:2312 strips the two quadrant bits before
        // matching firstTile=4. Raw 17 encodes tile 4 / quadrant 1; raw 5
        // would select tile 1 in Rare instead.
        let mut tiles = vec![17_i16; 64];
        tiles[0] = 0;
        tiles[1] = 1;
        heightmap.tile_ndxes = tiles;
        visual
            .load_heightmap_from_data(heightmap, None, None)
            .expect("selection test heightmap should load");

        let mut textures = TerrainTextures::new();
        let rare = textures.register_texture(TerrainTexture::new(
            0,
            "Rare".to_string(),
            "Art/Terrain/Rare.tga".to_string(),
        ));
        let common = textures.register_texture(TerrainTexture::new(
            0,
            "Common".to_string(),
            "Art/Terrain/Common.tga".to_string(),
        ));
        visual.texture_system = textures;
        visual.source_tile_classes = vec![
            TerrainSourceTileClass {
                first_tile: 0,
                num_tiles: 4,
                width: 2,
                name: "Rare".to_string(),
            },
            TerrainSourceTileClass {
                first_tile: 4,
                num_tiles: 4,
                width: 2,
                name: "Common".to_string(),
            },
        ];

        let selected = visual.select_stable_chunk_texture_ids(&[]);
        assert_eq!(selected[0], common, "most-used class must take slot 0");
        assert_eq!(selected[1], rare);
    }

    #[test]
    fn source_tile_reader_preserves_per_class_candidate_fallback_order() {
        let image = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
            64, 64, image::Rgba([7, 8, 9, 255]),
        ));
        let mut encoded = std::io::Cursor::new(Vec::new());
        image.write_to(&mut encoded, image::ImageFormat::Tga).unwrap();
        let valid = encoded.into_inner();
        let reads = std::sync::Mutex::new(Vec::new());
        let classes = [TerrainSourceTileClass {
            first_tile: 0,
            num_tiles: 1,
            width: 1,
            name: "FallbackOrderProbe".into(),
        }];
        let reader = |path: &str| {
            reads.lock().unwrap().push(path.to_owned());
            match path {
                "Art/Terrain/FallbackOrderProbe.tga" => Some(b"corrupt".to_vec()),
                "FallbackOrderProbe.tga" => Some(valid.clone()),
                _ => None,
            }
        };

        let mut visual = TerrainVisualImpl::new();
        let loaded = visual
            .load_source_tiles_from_texture_classes_with_reader(&classes, reader)
            .expect("corrupt first candidate falls back in order");
        assert_eq!(loaded, 1);
        assert_eq!(
            reads.lock().unwrap().as_slice(),
            [
                "Art/Terrain/FallbackOrderProbe.tga",
                "FallbackOrderProbe.tga",
            ]
        );
        assert!(!visual.stand_in_source_tiles[0]);
        assert_eq!(
            &visual.source_tiles[0].as_ref().unwrap().data[..4],
            &[9, 8, 7, 255],
        );
    }

    #[test]
    fn source_tile_reader_maps_independent_class_results_by_index() {
        let encode_tga = |color: [u8; 4]| {
            let image = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
                64, 64, image::Rgba(color),
            ));
            let mut bytes = std::io::Cursor::new(Vec::new());
            image.write_to(&mut bytes, image::ImageFormat::Tga).unwrap();
            bytes.into_inner()
        };
        let alpha = encode_tga([200, 10, 20, 255]);
        let beta = encode_tga([10, 20, 200, 255]);
        let classes = [
            TerrainSourceTileClass {
                first_tile: 0,
                num_tiles: 1,
                width: 1,
                name: "CustomParallelAlpha".into(),
            },
            TerrainSourceTileClass {
                first_tile: 1,
                num_tiles: 1,
                width: 1,
                name: "CustomParallelBeta".into(),
            },
            TerrainSourceTileClass {
                first_tile: 2,
                num_tiles: 1,
                width: 1,
                name: "CustomParallelMissing".into(),
            },
        ];
        let reader = |path: &str| match path {
            "Art/Terrain/CustomParallelAlpha.tga" => Some(alpha.clone()),
            "Art/Terrain/CustomParallelBeta.tga" => Some(beta.clone()),
            _ => None,
        };

        let mut visual = TerrainVisualImpl::new();
        let loaded = visual
            .load_source_tiles_from_texture_classes_with_reader(&classes, reader)
            .expect("independent class lanes decode into ordered results");
        assert_eq!(loaded, 3);
        assert_eq!(
            &visual.source_tiles[0].as_ref().unwrap().data[..4],
            &[20, 10, 200, 255],
        );
        assert_eq!(
            &visual.source_tiles[1].as_ref().unwrap().data[..4],
            &[200, 20, 10, 255],
        );
        assert!(!visual.stand_in_source_tiles[0]);
        assert!(!visual.stand_in_source_tiles[1]);
        assert!(visual.stand_in_source_tiles[2]);
    }

    /// Filesystem hydration fans the per-class reads out across worker
    /// threads; the decoded tiles must be identical to what the serial
    /// fallback order produced: every resolvable class loads its authored
    /// pixels, and a missing class contributes nothing instead of aborting
    /// the pass.
    #[test]
    fn filesystem_source_tile_hydration_matches_serial_fallback_results() {
        crate::test_support::ensure_ambient_host();
        let tempdir = tempfile::tempdir().expect("temp terrain root");
        let tga_dir = tempdir.path().join("Art").join("Terrain");
        std::fs::create_dir_all(&tga_dir).expect("terrain tga dir");
        let write_tga = |name: &str, color: [u8; 4]| {
            let image = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
                64, 64, image::Rgba(color),
            ));
            let mut bytes = std::io::Cursor::new(Vec::new());
            image.write_to(&mut bytes, image::ImageFormat::Tga).unwrap();
            std::fs::write(tga_dir.join(name), bytes.into_inner()).expect("write tga");
        };
        write_tga("ParallelHydraAlpha.tga", [200, 10, 20, 255]);
        write_tga("ParallelHydraBeta.tga", [10, 20, 200, 255]);
        crate::asset_file_system::add_game_fs_search_roots(&[tempdir.path().to_path_buf()], true);

        let classes = vec![
            TerrainSourceTileClass {
                first_tile: 0, num_tiles: 1, width: 1,
                name: "ParallelHydraAlpha".into(),
            },
            TerrainSourceTileClass {
                first_tile: 1, num_tiles: 1, width: 1,
                name: "ParallelHydraBeta".into(),
            },
            TerrainSourceTileClass {
                first_tile: 2, num_tiles: 1, width: 1,
                name: "ParallelHydraMissing".into(),
            },
        ];

        let mut visual = TerrainVisualImpl::new();
        let loaded = visual
            .load_source_tiles_from_texture_classes(&classes)
            .expect("filesystem hydration must not error on a missing class");
        assert_eq!(
            loaded, 3,
            "each class contributes exactly one tile; missing art degrades to the C++ stand-in"
        );
        // BGRA swizzle: the decoded tile data must match the authored TGA
        // pixels exactly, whichever worker thread read the bytes.
        assert_eq!(
            &visual.source_tiles[0].as_ref().unwrap().data[..4],
            &[20, 10, 200, 255],
        );
        assert_eq!(
            &visual.source_tiles[1].as_ref().unwrap().data[..4],
            &[200, 20, 10, 255],
        );
        assert!(
            !visual.stand_in_source_tiles[0] && !visual.stand_in_source_tiles[1],
            "on-disk classes must resolve to real art"
        );
        assert!(
            visual.stand_in_source_tiles[2],
            "the unresolvable class must fall back to the flagged stand-in tile"
        );
    }
}
