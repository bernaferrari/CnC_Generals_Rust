//! Enhanced rotor downwash lays turf flat under a hovering helicopter,
//! through the shipped terrain pipeline. Classic and bare ground are unchanged.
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
fn a_hovering_rotor_lays_turf_flat_in_moving_rings_and_classic_is_unchanged() {
    let (device, queue) = terrain_pixel_device();
    let render = |rgb: [u8; 3], enhanced: bool, rotor: bool, time: f32| {
        let classes = [(TerrainSourceTileClass {
            first_tile: 0, num_tiles: 1, width: 1, name: "Grass".into(),
        }, rgb)];
        let mut visual = live_terrain_visual(&device, &queue, &classes, HeightMap::new(8, 8, 0.0, 10.0), 1.0);
        visual.set_surface_detail(enhanced, false);
        // A rotor 25 units over the middle of the view, disc radius 24.
        let wake = [40., 25., 40., 24.];
        if rotor {
            visual.admit_surface_wakes([[wake, wake]], 6);
        }
        visual.time = time;
        render_live_terrain_visual_with_transform_and_size(&device, &queue, &mut visual, top_down(), 256, 256)
    };
    let grass = [70, 140, 55];
    let still = render(grass, true, false, 1.);
    let washed = render(grass, true, true, 1.);
    // Inside the disc the laid turf reads paler; outside it is untouched.
    let core = mean(&washed, 100, 100, 156, 156) - mean(&still, 100, 100, 156, 156);
    assert!(core > 2., "flattened turf under the rotor: {core}");
    assert!((mean(&washed, 0, 0, 12, 12) - mean(&still, 0, 0, 12, 12)).abs() < 0.5);
    // The gust rings travel: a later instant lays a different pattern.
    assert_ne!(render(grass, true, true, 1.3), washed, "rings move with time");
    // Classic and bare ground never read the downwash.
    assert_eq!(render(grass, false, true, 1.), render(grass, false, false, 1.));
    let dirt = [120, 100, 80];
    assert_eq!(render(dirt, true, true, 1.), render(dirt, true, false, 1.), "bare soil keeps its dust to the particles");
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
            frame: 0, gravity: -1., paused: false,
            breeze: crate::terrain::BreezeInfo {
                direction_vec: axis, intensity: 0.1, ..Default::default()
            },
        };
        visual.set_surface_detail(true, reduced);
        render_terrain_in_wind(&device, &queue, &mut visual, top_down(), 256, 256, motion.foliage_wind())
    };
    let east = render(glam::Vec2::X, false);
    assert!(east != render(glam::Vec2::Y, false));
    assert!(east == render(glam::Vec2::X, false));
    assert!(render(glam::Vec2::X, true) == render(glam::Vec2::Y, true));
}

#[test]
#[ignore = "requires a native GPU adapter"]
fn meadow_softens_unblended_steps_between_two_grass_textures() {
    let (device, queue) = terrain_pixel_device();
    let classes = [("GrassDry", [104, 81, 44]), ("GrassFresh", [89, 142, 52])]
        .map(|(name, rgb)| (TerrainSourceTileClass {
            first_tile: i32::from(name == "GrassFresh"), num_tiles: 1, width: 1, name: name.into(),
        }, rgb));
    let mut map = HeightMap::new(8, 8, 0.0, 10.0);
    for row in map.tile_ndxes.chunks_exact_mut(8) { row[4..].fill(4); }
    let mut visual = live_terrain_visual(&device, &queue, &classes, map, 1.);
    let mut contrast = |enhanced| {
        visual.set_surface_detail(enhanced, false);
        let frame = render_live_terrain_visual_with_transform_and_size(
            &device, &queue, &mut visual, top_down(), 256, 256,
        );
        let green = |x: usize| (0..256).map(|y| frame[4 * (y * 256 + x) + 1] as f32).sum::<f32>() / 256.;
        ((green(128) - green(127)).abs(), (green(224) - green(32)).abs())
    };
    let (step, _) = contrast(false);
    let (seam, span) = contrast(true);
    assert!(step > 30. && seam < step * 0.4 && span > step * 0.6, "{step} {seam} {span}");
}

#[test]
#[ignore = "requires a native GPU adapter"]
fn meadow_geometry_has_depth_and_follows_wind_without_animating_reduced_motion() {
    let (device, queue) = terrain_pixel_device();
    let classes = [(TerrainSourceTileClass {
        first_tile: 0, num_tiles: 1, width: 1, name: "Grass".into(),
    }, [70, 140, 55])];
    let mut visual = live_terrain_visual(&device, &queue, &classes, HeightMap::new(8, 8, 0.0, 10.0), 1.0);
    let mut oblique = top_down();
    oblique.y_axis.y = 0.045;
    let mut blades = |transform, time, reduced| {
        visual.set_surface_detail(true, reduced);
        visual.time = time;
        let render = |v: &mut TerrainVisualImpl| {
            render_terrain_in_wind(&device, &queue, v, transform, 256, 256, [1., 0., 0.4, 0.18])
        };
        let canopy = render(&mut visual);
        let pipeline = visual.meadow_pipeline.take();
        let ground = render(&mut visual);
        visual.meadow_pipeline = pipeline;
        canopy.chunks_exact(4).zip(ground.chunks_exact(4))
            .map(|(a, b)| a != b).collect::<Vec<_>>()
    };
    let first = blades(oblique, 0., false);
    assert!(first.iter().filter(|&&visible| visible).count() > 500);
    assert_ne!(first, blades(oblique, 1., false));
    assert_eq!(blades(oblique, 0., true), blades(oblique, 1., true));
    assert!(!blades(top_down(), 0., false).contains(&true));
}
