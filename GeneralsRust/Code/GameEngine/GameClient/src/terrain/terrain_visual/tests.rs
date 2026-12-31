// Split from `terrain/terrain_visual.rs` dump. Included by `terrain_visual/mod.rs`.

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retained_terrain_uses_elapsed_ticks_and_freezes_on_pause() {
        crate::test_support::ensure_ambient_host();
        let mut visual = TerrainVisualImpl::new();
        let snow = crate::snow::SnowRenderState {
            manager: Default::default(),
            definition: Default::default(),
        };
        for (frame, subframe, paused, elapsed) in [
            (30, None, false, 0.), (33, None, false, 3.), (33, None, false, 3.),
            (34, Some(33.25), false, 3.25), (34, Some(33.5), false, 3.5),
            (34, None, true, 3.5), (35, None, true, 3.5), (36, None, false, 4.5),
        ] {
            if let Some(tick) = subframe {
                visual.set_display_tick(tick);
            }
            let motion = TerrainVisualMotion {
                sky: Default::default(), bolt: [0.; 4], frame, paused,
                gravity: -1., breeze: Default::default(),
            };
            visual.render_retained_native_view(
                &Mat4::IDENTITY, &Mat4::IDENTITY, 0., &snow, motion,
            ).unwrap();
            assert!((visual.clock.time * 30. - elapsed).abs() < 1e-5, "frame {frame}: {}", visual.clock.time);
        }
    }

    #[test]
    fn resident_geometry_transfers_only_changed_blocks_and_repopulates_after_clear() {
        let original = vec![4u8; 16384];
        let mut gpu = original.clone();
        let mut previous = original.clone();
        for (len, edit) in [(16384, None), (16384, Some(6100)), (4036, None),
            (4420, Some(4364)), (0, None), (16384, Some(24)), (16384, Some(16383))]
        {
            let mut bytes = original[..len].to_vec();
            if let Some(i) = edit { bytes[i] = 11; }
            let dirty = changed_geometry(&previous, &bytes);
            assert_eq!(dirty.start % 4, 0);
            assert_eq!(dirty.end % 4, 0);
            if previous == bytes { assert!(dirty.is_empty()); }
            if edit == Some(6100) { assert!(dirty.len() <= 1024); }
            gpu[dirty.clone()].copy_from_slice(&bytes[dirty]);
            assert_eq!(gpu[..len], bytes);
            previous = bytes;
        }
    }

    #[test]
    fn wheel_support_uses_the_same_diagonal_as_the_drawn_ridge() {
        use crate::terrain::textures::BlendTileInfo;
        let mut visual = TerrainVisualImpl::new();
        let mut map = HeightMap::new(3, 3, 20., 10.);
        map.set_raw_height(1, 0, 255);
        let peak = map.world_height_at_index(1, 0);
        assert!(peak > 0.);
        visual.sources.height_map = Some(map);
        assert_eq!(visual.rendered_ground_height(5., 5., None), Some(0.));
        let map = visual.sources.height_map.as_mut().unwrap();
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
        visual.sources.height_map = Some(HeightMap::new(8, 8, 255., 10.));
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
        let map = visual.sources.height_map.as_mut().unwrap();
        map.tile_ndxes = vec![0; 64];
        map.tile_ndxes[1] = 7;
        map.tile_ndxes[2] = i16::MAX;
        assert_eq!(visual.sources.source_surfaces.len(), 8192);
        assert_eq!(visual.impact_surface_at(0., 0.), ImpactSurface::Soil);
        assert_eq!(visual.impact_surface_at(10., 0.), ImpactSurface::Snow);
        assert_eq!(visual.impact_surface_at(20., 0.), ImpactSurface::Concrete);

        let hull = [2., 1., 3., -16.];
        let rotor = [5., 22., 15., 40.];
        visual.hold_still(false);
        visual.admit_surface_wakes([hull, hull, hull, hull, rotor].map(|s| [s,s]), 6);
        assert_eq!(visual.water_fx.surface_wakes[..5], [rotor, hull, hull, hull, hull]);
        visual.clear_surface_motion();
        assert_eq!(visual.water_fx.surface_wakes, flow_grid::Sources::default());
    }

    #[test]
    fn runtime_roads_supply_spatial_concrete_impact_surface() {
        crate::test_support::ensure_ambient_host();
        use crate::terrain::scorch_mesh::ImpactSurface;
        let mut visual = TerrainVisualImpl::new();
        visual.sources.height_map = Some(HeightMap::new(8, 8, 0., 10.));
        let mut road = runtime_road_segment([0., 0., 40.], [80., 0., 40.], 12., 1., 0, false);
        road.template_name = "PavedRoad".into();
        visual.set_runtime_map_road_segments(&[road], &[]).unwrap();
        assert_eq!(visual.impact_surface_at(40., 40.), ImpactSurface::Concrete);
        assert_eq!(visual.impact_surface_at(40., 55.), ImpactSurface::Soil);

        let ground = TerrainScorchHeight {
            ground: TerrainReceiverHeight {
                map: visual.sources.height_map.as_ref().unwrap(),
                classes: &visual.sources.source_tile_classes,
                surfaces: &visual.sources.source_surfaces,
            },
            road_surfaces: &visual.roads.road_impact_surfaces,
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
        vertices[8].normal = [0.2, 0.98, 0.];
        let quad = |i| [i, i + 1, i + 2, i, i + 2, i + 3];
        let mut indices = [quad(0), quad(4), quad(8), quad(12), quad(16)].concat();
        let original = indices.clone();
        let end = partition_top_cells(&vertices, &mut indices) as usize;
        assert_eq!(&indices[..end], [quad(0), quad(4), quad(12), quad(16)].concat());
        let mut cells: Vec<_> = indices.chunks_exact(6).collect();
        cells.sort_unstable();
        assert_eq!(cells.concat(), original);
        vertices.fill(flat);
        assert_eq!(partition_top_cells(&vertices, &mut indices), 30);
        vertices[1].normal = [0.2, 0.98, 0.];
        assert_eq!(partition_top_cells(&vertices, &mut indices), 24);
        vertices.fill(flat);
        for vertex in &mut vertices {
            vertex.normal = [0., 0.97, -0.2];
        }
        assert_eq!(partition_top_cells(&vertices, &mut indices), 0);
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
            let texture = visual.sources.texture_system.get_texture(id).unwrap();
            assert!(texture.loaded);
            assert_eq!(texture.dimensions, Some((64, 64)));
            assert!(visual.sources.texture_rules.iter().any(|rule| rule.texture_id == id));
        }
        assert_eq!(&first.sources.source_tiles[0].as_ref().unwrap().data[..4], &[20, 10, 200, 255]);
        assert_eq!(&second.sources.source_tiles[0].as_ref().unwrap().data[..4], &[200, 20, 10, 255]);
        let key = "Art/Terrain/OwnerOnlyTerrainArt.tga";
        assert_eq!(first.sources.texture_system.peek_decoded_image(key).unwrap().to_rgba8().get_pixel(0, 0).0, [200, 10, 20, 255]);
        assert_eq!(second.sources.texture_system.peek_decoded_image(key).unwrap().to_rgba8().get_pixel(0, 0).0, [10, 20, 200, 255]);
        let original_id = first.texture_id_for_class_name(&class.name).unwrap();
        first.load_source_tiles_from_texture_classes_with_reader(
            std::slice::from_ref(&class),
            |path| (path == key).then(|| second_art.clone()),
        ).unwrap();
        assert_eq!(first.texture_id_for_class_name(&class.name), Some(original_id));
        assert_eq!(first.sources.texture_system.peek_decoded_image(key).unwrap().to_rgba8().get_pixel(0, 0).0, [10, 20, 200, 255]);
        assert_eq!(&first.sources.source_tiles[0].as_ref().unwrap().data[..4], &[200, 20, 10, 255]);
    }

    fn texture_ranking_fixture(size: u32) -> TerrainVisualImpl {
        let mut visual = TerrainVisualImpl::new();
        let mut heightmap = HeightMap::new(size, size, 255.0, 10.0);
        heightmap.tile_ndxes = (0..size * size).map(|i| ((i % 8) * 16) as i16).collect();
        visual.sources.height_map = Some(heightmap);
        for i in 0..8 {
            let name = format!("TerrainRankFixture{i}");
            visual.sources.source_tile_classes.push(TerrainSourceTileClass {
                first_tile: i * 4,
                num_tiles: 4,
                width: 2,
                name: name.clone(),
            });
            visual.sources.texture_system.register_texture(TerrainTexture::new(
                0,
                name.clone(),
                format!("Art/Terrain/{name}.tga"),
            ));
        }
        visual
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
    fn retained_camera_rebinds_skybox_before_the_next_tree_draw() {
        crate::test_support::ensure_ambient_host();
        let device = Arc::new(terrain_test_gpu_device());
        let mut visual = TerrainVisualImpl::new();
        visual.gpu.device = Some(Arc::clone(&device));
        visual.create_skybox_background_pipeline(&device).unwrap();
        for (index, name) in [(1, "east.tga"), (3, "west.tga")] {
            visual.skybox.current_skybox_texture_names[index] = Some(name.into());
            visual.skybox.skybox_textures[index] = Some(device.create_texture(&wgpu::TextureDescriptor {
                label: Some(name),
                size: wgpu::Extent3d::default(),
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            }));
        }
        let snow = crate::snow::SnowRenderState {
            manager: Default::default(),
            definition: Default::default(),
        };
        let motion = TerrainVisualMotion {
            sky: Default::default(), bolt: [0.; 4], frame: 1, paused: true,
            gravity: -1., breeze: Default::default(),
        };
        let east = Mat4::look_at_rh(Vec3::ZERO, Vec3::X, Vec3::Y);
        let west = Mat4::look_at_rh(Vec3::ZERO, Vec3::NEG_X, Vec3::Y);
        let binding = |visual: &TerrainVisualImpl| {
            Arc::clone(visual.skybox.skybox_background_bind_group.as_ref().unwrap())
        };
        visual.render_native_y_up(&east, &Mat4::IDENTITY, 0., &snow, None).unwrap();
        assert_eq!(visual.last_skybox_face_bind(), Some("east.tga"));
        let first = binding(&visual);
        visual.render_retained_native_view(&west, &Mat4::IDENTITY, 0., &snow, motion).unwrap();
        assert_eq!(visual.last_skybox_face_bind(), Some("west.tga"));
        let turned = binding(&visual);
        assert!(!Arc::ptr_eq(&first, &turned));
        visual.render_native_y_up(&west, &Mat4::IDENTITY, 0., &snow, None).unwrap();
        assert!(Arc::ptr_eq(&turned, &binding(&visual)));
        visual.render_retained_native_view(&east, &Mat4::IDENTITY, 0., &snow, motion).unwrap();
        assert!(Arc::ptr_eq(&first, &binding(&visual)));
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
        visual.water.water_grid_enabled = false;
        visual.overlays.overlay.water_grid_dirty = true;
        visual.upload_water_grid_mesh(&device);
        assert!(visual.water.water_grid_mesh.is_none());
        assert!(!visual.overlays.overlay.water_grid_dirty);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn type_two_sea_plane_reuses_gpu_buffers_until_geometry_changes() {
        let device = Arc::new(terrain_test_gpu_device());
        let mut visual = TerrainVisualImpl::new();
        visual.gpu.device = Some(Arc::clone(&device));
        visual.config.water_enabled = true;
        visual.water.water_rules.water_type = 2;
        visual.water.water_rules.extent = [100.0, 120.0];
        visual.ensure_water_plane(&device).unwrap();
        let mesh = visual.water.water_plane.as_ref().unwrap();
        let vertex = mesh.vertex_buffer.clone();
        let index = mesh.index_buffer.clone();

        visual.water.water_presentation.standing_water_texture = "new-water".into();
        visual.water.water_presentation.additive_blending = true;
        visual.ensure_water_plane(&device).unwrap();
        let mesh = visual.water.water_plane.as_ref().unwrap();
        assert_eq!(mesh.vertex_buffer, vertex);
        assert_eq!(mesh.index_buffer, index);
        assert_eq!(mesh.texture_name, "new-water");
        assert!(visual.water_gpu.water_additive_blend);

        visual.water.water_rules.position[2] += 17.0;
        visual.ensure_water_plane(&device).unwrap();
        let mesh = visual.water.water_plane.as_ref().unwrap();
        assert_ne!(mesh.vertex_buffer, vertex);
        assert_ne!(mesh.index_buffer, index);

        let other_device = terrain_test_gpu_device();
        visual.ensure_water_plane(&other_device).unwrap();
        assert!(visual.water.water_plane_inputs.is_none());
        visual.ensure_water_plane(&device).unwrap();
        assert!(visual.water.water_plane_inputs.is_some());

        visual.water.water_rules.water_type = 0;
        visual.ensure_water_plane(&device).unwrap();
        assert!(visual.water.water_plane.is_none());
    }

    #[test]
    fn draw_area_ground_tracks_window_and_native_height_edits() {
        crate::test_support::ensure_ambient_host();
        let mut visual = TerrainVisualImpl::new();
        let mut heightmap = HeightMap::new(6, 4, 255.0, 10.0);
        heightmap.heights.fill(1.0);
        heightmap.set_raw_height(4, 2, 96);
        visual.load_heightmap_from_data(heightmap, None, None).unwrap();
        visual.viewport.draw_width = 3;
        visual.viewport.draw_height = 4;
        assert_eq!(visual.draw_area_ground_height(), Some(255.0));
        assert_eq!(visual.draw_area_ground_height(), Some(255.0));

        visual.viewport.draw_origin_x = 3;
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
        visual.sources.height_map = Some(HeightMap::new(350, 350, 255.0, 10.0));
        visual.reset_draw_area_state();
        visual.recenter_draw_area_for_view(view, projection, view.inverse().transform_point3(Vec3::ZERO));
        let eye_centered_origin = (eye.z / 10.0 - visual.viewport.draw_height as f32 / 2.0) as i32;
        assert!(
            visual.viewport.draw_origin_y > eye_centered_origin + 20,
            "draw window must move toward the visible far terrain"
        );

        let horizon_view = Mat4::look_at_rh(eye, eye + Vec3::Z, Vec3::Y);
        visual.recenter_draw_area_for_view(horizon_view, projection, horizon_view.inverse().transform_point3(Vec3::ZERO));
        assert_eq!(visual.viewport.draw_origin_y, eye_centered_origin);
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
        visual.sources.height_map = Some(heightmap);
        visual.reset_draw_area_state();

        visual.recenter_draw_area_on_world_position(1_000.0, 1_000.0);
        assert_eq!(visual.viewport.draw_origin_x, 55);
        assert_eq!(visual.viewport.draw_origin_y, 55);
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
        visual.sources.height_map = Some(heightmap);
        visual.reset_draw_area_state();

        // C++: Int((-9.9 / 10) + 70 - (129 / 2.0)) == 4.
        visual.recenter_draw_area_on_world_position(-9.9, -9.9);
        assert_eq!((visual.viewport.draw_origin_x, visual.viewport.draw_origin_y), (4, 4));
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
        visual.roads.road_system.for_each_visible_overlay_source(|_, segment| {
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
                    sky: Default::default(),
                    bolt: [0.; 4],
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
            .roads.road_system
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
        let height = visual.sources.height_map.as_ref().unwrap().clone();
        let first_diffuse = crate::terrain::scorch_mesh::scorch_diffuse_bgra(
            visual.sources.chunk_manager.static_lighting().ambient,
            visual.sources.chunk_manager.static_lighting().scorch_diffuse,
        );
        let first_mesh = visual.scorch.scorches.update_scorches(&height, first_diffuse);
        assert_eq!(first_mesh.vertices[0].diffuse, 0xFF33_6699);
        assert_eq!(visual.scorch.scorches.scorches_in_buffer, 1);

        let changed = crate::terrain::chunk::TerrainStaticLighting {
            lights: Vec::new(),
            ambient: [0.2, 0.1, 0.0],
            scorch_diffuse: [0.4, 0.8, 0.6],
        };
        assert!(visual.admit_static_lighting(changed));
        assert_eq!(visual.scorch.scorches.scorches_in_buffer, 0);
        let changed_diffuse = crate::terrain::scorch_mesh::scorch_diffuse_bgra(
            visual.sources.chunk_manager.static_lighting().ambient,
            visual.sources.chunk_manager.static_lighting().scorch_diffuse,
        );
        let changed_mesh = visual.scorch.scorches.update_scorches(&height, changed_diffuse);
        assert_eq!(changed_mesh.vertices[0].diffuse, 0xFF66_7F4C);
        assert_eq!(visual.scorch.scorches.scorches_in_buffer, 1);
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
        a.scorch.scorches.scorches_in_buffer = 4;
        b.scorch.scorches.scorches_in_buffer = 8;
        // The original Int lower-write can narrow -1 to 255. Native delivery
        // must copy that accepted byte, never clamp or compare it a second time.
        a.apply_accepted_height(2, 2, 255);
        assert_eq!(a.sources.height_map.as_ref().unwrap().get_raw_height(2, 2), 255);
        assert_eq!(b.sources.height_map.as_ref().unwrap().get_raw_height(2, 2), 0);
        assert_eq!(a.scorch_marks(), marks);
        assert_eq!(b.scorch_marks(), peer_marks);
        assert_eq!(a.scorch.scorches.scorches_in_buffer, 0);
        assert_eq!(b.scorch.scorches.scorches_in_buffer, 8);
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
        assert!((0.2..0.6).contains(&art_alpha));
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
        assert!(!visual.sources.stand_in_source_tiles[0]);
        assert_eq!(
            &visual.sources.source_tiles[0].as_ref().unwrap().data[..4],
            &[9, 8, 7, 255],
        );
    }

    #[test]
    fn presentation_regression_requires_a_complete_square_of_terrain_tiles() {
        crate::test_support::ensure_ambient_host();
        let class = TerrainSourceTileClass {
            first_tile: 0,
            num_tiles: 4,
            width: 2,
            name: "SquareSheet".into(),
        };
        for (width, height, expected) in [(256, 64, 0), (64, 256, 0), (192, 128, 4)] {
            let image = image::RgbaImage::from_fn(width, height, |x, y| {
                image::Rgba([(x / 64) as u8, (y / 64) as u8, 7, 255])
            });
            let mut bytes = std::io::Cursor::new(Vec::new());
            image.write_to(&mut bytes, image::ImageFormat::Tga).unwrap();
            let mut visual = TerrainVisualImpl::new();
            let loaded = visual
                .load_source_tiles_from_texture_classes_with_reader(
                    std::slice::from_ref(&class),
                    |_| Some(bytes.get_ref().clone()),
                )
                .unwrap();
            assert_eq!(loaded, expected);
            if expected == 0 {
                assert!(visual.sources.source_tiles[..4].iter().all(Option::is_none));
            } else {
                for (i, tile) in visual.sources.source_tiles[..4].iter().enumerate() {
                    assert_eq!(
                        &tile.as_ref().unwrap().data[..4],
                        &[7, (i / 2) as u8, (i % 2) as u8, 255]
                    );
                }
            }
        }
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
            &visual.sources.source_tiles[0].as_ref().unwrap().data[..4],
            &[20, 10, 200, 255],
        );
        assert_eq!(
            &visual.sources.source_tiles[1].as_ref().unwrap().data[..4],
            &[200, 20, 10, 255],
        );
        assert!(!visual.sources.stand_in_source_tiles[0]);
        assert!(!visual.sources.stand_in_source_tiles[1]);
        assert!(visual.sources.stand_in_source_tiles[2]);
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
            &visual.sources.source_tiles[0].as_ref().unwrap().data[..4],
            &[20, 10, 200, 255],
        );
        assert_eq!(
            &visual.sources.source_tiles[1].as_ref().unwrap().data[..4],
            &[200, 20, 10, 255],
        );
        assert!(
            !visual.sources.stand_in_source_tiles[0] && !visual.sources.stand_in_source_tiles[1],
            "on-disk classes must resolve to real art"
        );
        assert!(
            visual.sources.stand_in_source_tiles[2],
            "the unresolvable class must fall back to the flagged stand-in tile"
        );
    }
}
