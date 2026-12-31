//! Enhanced rotor downwash lays turf flat under a hovering helicopter,
//! through the shipped terrain pipeline. Classic and firm ground are unchanged.
use super::*;

/// Top-down over x, z in [20, 60] at 256 px (same view as the relief tests).
fn top_down() -> Mat4 {
    Mat4::from_cols_array_2d(&[
        [0.05, 0.0, 0.0, 0.0], [0.0, 0.0, -0.02, 0.0],
        [0.0, 0.05, 0.0, 0.0], [-2.0, -2.0, 0.5, 1.0],
    ])
}

fn mean(pixels: &[u8], x0: usize, y0: usize, x1: usize, y1: usize) -> f32 {
    let mut sum = 0.;
    for row in y0..y1 {
        for column in x0..x1 {
            let i = row * 256 * 4 + column * 4;
            sum += (f32::from(pixels[i]) + f32::from(pixels[i + 1]) + f32::from(pixels[i + 2])) / 3.;
        }
    }
    sum / ((x1 - x0) * (y1 - y0)) as f32
}

#[test]
#[ignore = "requires a native GPU adapter"]
fn meadow_follows_map_wind_and_respects_reduced_motion() {
    let (device, queue) = terrain_pixel_device();
    let classes = [(TerrainSourceTileClass {
        first_tile: 0, num_tiles: 1, width: 1, name: "Grass".into(),
    }, [70, 140, 55])];
    let mut visual = live_terrain_visual(&device, &queue, &classes, HeightMap::new(8, 8, 0.0, 10.0), 1.0);
    let mut render = |axis, reduced| {
        let motion = TerrainVisualMotion {
            sky: Default::default(),
            bolt: [0.; 4],
            frame: 0, gravity: -1., paused: false,
            breeze: crate::terrain::BreezeInfo {
                direction_vec: axis, intensity: 0.1, ..Default::default()
            },
        };
        visual.hold_still(reduced);
        render_terrain_in_wind(&device, &queue, &mut visual, top_down(), 256, 256, motion.foliage_wind())
    };
    let east = render(glam::Vec2::X, false);
    assert!(east != render(glam::Vec2::Y, false));
    assert!(east == render(glam::Vec2::X, false));
    assert!(render(glam::Vec2::X, true) == render(glam::Vec2::Y, true));
}

#[test]
#[ignore = "requires a native GPU adapter"]
fn grass_toggle_skips_growth_and_draw_and_restores_the_same_stand() {
    let (device, queue) = terrain_pixel_device();
    let classes = [(TerrainSourceTileClass {
        first_tile: 0, num_tiles: 1, width: 1, name: "Grass".into(),
    }, [70, 140, 55])];
    let mut visual = live_terrain_visual(&device, &queue, &classes, HeightMap::new(8, 8, 0., 10.), 1.);
    visual.create_shroud_overlay_pipelines(&device).unwrap();
    visual.hold_still(true);
    let draw = |v: &mut TerrainVisualImpl| render_terrain_in_wind(&device, &queue, v, top_down(), 256, 256, [0.; 4]);
    let capacity = |v: &TerrainVisualImpl| v.vegetation.meadow.as_ref().unwrap().blades.get()
        .map(|buffer| buffer.instances.size() / BLADE_BYTES);
    assert_eq!(capacity(&visual), None);
    let on = draw(&mut visual);
    assert_eq!(capacity(&visual), Some(300_000));
    let count = blades(&device, &queue, &visual);
    assert!(count > 0);
    visual.set_grass_enabled(false);
    let off = draw(&mut visual);
    assert!(visual.visible_ground().meadow.is_empty());
    assert_eq!(capacity(&visual), None);
    assert!(visual.chunk_meshes.values().filter_map(|m| m.meadow.as_ref()).all(|p| p.group.get().is_none()));
    assert!(mean(&off, 0, 0, 256, 256) > 20.);
    assert!(off != on, "a previous indirect draw must not leak through");
    visual.set_grass_enabled(true);
    assert!(draw(&mut visual) != off);
    assert_eq!(blades(&device, &queue, &visual), count);

    // Keep vertical scale fixed but shorten one projected edge. The same
    // triangles should spend fewer blades when viewed nearly edge-on.
    let mut narrow = top_down();
    narrow.x_axis.x = 0.00015;
    narrow.w_axis.x = -40. * narrow.x_axis.x;
    render_terrain_in_wind(&device, &queue, &mut visual, narrow, 256, 256, [0.; 4]);
    let thin = blades(&device, &queue, &visual);
    assert!(thin > 0 && thin < count, "thin={thin} full={count}");

    for (quality, limit) in [(1, 150_000), (0, 70_000)] {
        visual.set_scene_quality(quality);
        visual.set_grass_enabled(true);
        assert_eq!(capacity(&visual), None);
        draw(&mut visual);
        assert_eq!(capacity(&visual), Some(limit));
        assert!(blades(&device, &queue, &visual) > 0);
    }
}

#[test]
#[ignore = "requires a native GPU adapter"]
fn repeated_meadow_draws_preserve_the_entire_blade_stream_across_chunk_seams() {
    let (device, queue) = terrain_pixel_device();
    let classes = [(TerrainSourceTileClass {
        first_tile: 0, num_tiles: 1, width: 1, name: "Grass".into(),
    }, [70, 140, 55])];
    let mut visual = live_terrain_visual(&device, &queue, &classes, HeightMap::new(65, 65, 0., 1.5), 1.);
    visual.create_shroud_overlay_pipelines(&device).unwrap();
    visual.hold_still(true);
    let draw = |visual: &mut TerrainVisualImpl| {
        let pixels = render_terrain_in_wind(&device, &queue, visual, top_down(), 256, 256, [0.; 4]);
        assert!(visual.visible_ground().meadow.len() > 1);
        let count = blades(&device, &queue, visual);
        assert!(count > 64);
        let buffer = visual.vegetation.meadow.as_ref().unwrap().blades.get().unwrap();
        let size = u64::from(count) * BLADE_BYTES;
        let read = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Meadow order"), size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(&buffer.instances, 0, &read, 0, size);
        queue.submit([encoder.finish()]);
        read.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let data = read.slice(..).get_mapped_range().unwrap().to_vec();
        (pixels, data)
    };
    let (pixels, data) = draw(&mut visual);
    for _ in 0..3 {
        let (next, rows) = draw(&mut visual);
        assert_eq!(rows.len(), data.len());
        assert!(rows == data, "the same turf produced a different instance order");
        assert!(pixels == next, "the same blades changed the final color");
    }

    // Repeat pages to exhaust the stand without changing blade density,
    // which is itself a function of the output capacity.
    for mesh in visual.chunk_meshes.values_mut() {
        if let Some(pages) = mesh.meadow.as_mut().and_then(|p| p.group.get_mut()) {
            let original = pages.clone();
            for _ in 1..8 { pages.extend_from_slice(&original); }
        }
    }
    let (_, full) = draw(&mut visual);
    assert_eq!(full.len() as u64, visual.viewport.scene_quality.blade_limit() * BLADE_BYTES);
    assert!(draw(&mut visual).1 == full, "the blade budget changed the surviving prefix");
}

/// Blades standing in view, read back from the indirect draw.
fn blades(device: &wgpu::Device, queue: &wgpu::Queue, visual: &TerrainVisualImpl) -> u32 {
    let Some(buffers) = visual.vegetation.meadow.as_ref().unwrap().blades.get() else {
        assert!(visual.visible_ground().meadow.is_empty());
        return 0;
    };
    let read = device.create_buffer(&wgpu::BufferDescriptor {
        label: None, size: 16, usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST, mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_buffer_to_buffer(&buffers.stand, 0, &read, 0, 16);
    queue.submit([encoder.finish()]);
    read.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    let words: Vec<u32> = bytemuck::cast_slice(&read.slice(..).get_mapped_range().unwrap()).to_vec();
    words[1]
}

#[test]
#[ignore = "requires a native GPU adapter"]
fn grass_stands_on_turf_and_leaves_room_for_fire_craters_and_roads() {
    use generals_sim::environment::EnvironmentField;
    let (device, queue) = terrain_pixel_device();
    let grow = |name: &str, color, field: Option<&EnvironmentField>, road: bool| {
        let classes = [(TerrainSourceTileClass { first_tile: 0, num_tiles: 1, width: 1, name: name.into() }, color)];
        let mut visual = live_terrain_visual(&device, &queue, &classes, HeightMap::new(8, 8, 0., 10.), 1.);
        if road {
            visual.set_runtime_map_road_segments(&[RuntimeRoadVisualSegment {
                start: [0., 0., 40.], end: [80., 0., 40.], width: 30., template_name: String::new(), width_in_texture: 1.,
                road_type_id: 1, start_is_angled: false, start_is_join: false, end_is_angled: false, end_is_join: false,
                curve_radius: 0.,
            }], &[]).unwrap();
        }
        visual.sync_ground_memory(field);
        let mut camera = top_down();
        camera.y_axis.y = 0.045;
        render_terrain_in_wind(&device, &queue, &mut visual, camera, 256, 256, [1., 0., 0.4, 0.18]);
        blades(&device, &queue, &visual)
    };
    let green = [70, 140, 55];
    let open = grow("Grass", green, None, false);
    assert!((1_000..20_000).contains(&open), "{open} blades");
    assert_eq!(grow("BeachSand", [200, 180, 120], None, false), 0);
    assert!(grow("Grass", green, None, true) < open * 3 / 4);
    let mut burnt = EnvironmentField::new(Vec2::ZERO, 80., 80.);
    burnt.blast(Vec2::splat(40.), 60., 1.5);
    assert!(grow("Grass", green, Some(&burnt), false) < open / 2);
}

#[test]
#[ignore = "requires a native GPU adapter"]
fn surface_motion_uses_the_contact_material_and_respects_wetness_and_reduced_motion() {
    use generals_sim::{environment::EnvironmentField, material::Material};
    let (device, queue) = terrain_pixel_device();
    // Deliberately identical gray art. Only the tile classification differs.
    for name in ["DeepSnow", "BeachSand", "Concrete", "Granite", "Dirt"] {
        let classes = [(TerrainSourceTileClass {
            first_tile: 0, num_tiles: 1, width: 1, name: name.into(),
        }, [157; 3])];
        let mut visual = live_terrain_visual(&device, &queue, &classes, HeightMap::new(8, 8, 0., 10.), 1.);
        let material = Material::from_tile(name);
        let mut field = EnvironmentField::new(Vec2::ZERO, 80., 80.);
        field.set_materials(|_| material);
        let mut render = |field: &EnvironmentField, time, reduced, axis: f32| {
            visual.clock.time = time;
            visual.hold_still(reduced);
            visual.sync_ground_memory(Some(field));
            render_terrain_in_wind(&device, &queue, &mut visual, top_down(), 256, 256,
                [axis, 0., 0.4 * axis, 0.4 * axis])
        };
        let dry = render(&field, 0., false, 1.);
        let moving = dry != render(&field, 0.75, false, 1.);
        assert_eq!(moving, matches!(material, Material::Snow | Material::Sand), "{name}");
        assert!(dry == render(&field, 0., false, 1.), "paused {name}");
        assert!(render(&field, 0., true, 1.) == render(&field, 1., true, 1.), "{name}");
        let still = render(&field, 0., false, 0.);
        let mut tracks = field.clone();
        tracks.disturb(Vec2::splat(40.), 60., 4.);
        let packed = render(&tracks, 0., false, 0.);
        let darkening = mean(&still, 96, 96, 160, 160) - mean(&packed, 96, 96, 160, 160);
        if moving {
            assert!(darkening > 10., "{name} compression {darkening}");
            field.wet(Vec2::splat(40.), 120., 8.);
            assert!(render(&field, 0., false, 1.) == render(&field, 1., false, 1.), "wet {name}");
        } else if matches!(material, Material::Concrete | Material::Stone) {
            assert!((0.0..10.).contains(&darkening), "{name} scuff {darkening}");
        }
    }
}

#[test]
#[ignore = "requires a native GPU adapter"]
fn foundation_contact_is_local_and_survives_reduced_motion() {
    let (device, queue) = terrain_pixel_device();
    let classes = [(TerrainSourceTileClass {
        first_tile: 0, num_tiles: 1, width: 1, name: "Grass".into(),
    }, [70, 140, 55])];
    let mut visual = live_terrain_visual(&device, &queue, &classes, HeightMap::new(8, 8, 0.0, 10.0), 1.0);
    visual.hold_still(true);
    let wall = generals_sim::airflow::AirObstacle {
        center: glam::Vec3::new(40., 5., 40.), half: glam::Vec3::new(7., 5., 3.),
        axis: glam::Vec2::Y, round: false,
    };
    let mut draw = |tick, building: Option<generals_sim::airflow::AirObstacle>| {
        visual.set_foundations(tick, building.into_iter());
        render_live_terrain_visual_with_transform_and_size(&device, &queue, &mut visual, top_down(), 256, 256)
    };
    let bare = draw(0, None);
    let built = draw(6, Some(wall));
    // The long axis runs along Z. Same distance from center, opposite sides of the edge.
    assert!(mean(&built, 124, 89, 132, 95) < mean(&built, 89, 124, 95, 132));
    assert!(mean(&built, 119, 100, 137, 156) < mean(&bare, 119, 100, 137, 156));
    assert_eq!(mean(&built, 12, 12, 50, 50), mean(&bare, 12, 12, 50, 50));
    assert!(bare == draw(12, Some(generals_sim::airflow::AirObstacle {
        center: wall.center + glam::Vec3::Y * 20., ..wall
    })));
    assert!(bare == draw(18, None));
}
