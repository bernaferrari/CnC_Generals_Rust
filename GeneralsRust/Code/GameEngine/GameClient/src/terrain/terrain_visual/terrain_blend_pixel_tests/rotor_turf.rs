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
