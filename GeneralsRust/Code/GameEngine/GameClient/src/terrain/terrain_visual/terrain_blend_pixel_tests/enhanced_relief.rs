//! Enhanced crater relief and height-aware tile transitions through the
//! shipped terrain pipeline. Classic must stay pixel-identical.
use super::*;
use generals_sim::environment::EnvironmentField;
use generals_sim::material::Material;

/// Top-down over x, z in [20, 60] at 256 px (same view as the scorch tests).
fn top_down() -> Mat4 {
    Mat4::from_cols_array_2d(&[
        [0.05, 0.0, 0.0, 0.0], [0.0, 0.0, -0.02, 0.0],
        [0.0, 0.05, 0.0, 0.0], [-2.0, -2.0, 0.5, 1.0],
    ])
}

fn luma(pixels: &[u8], column: usize, row: usize) -> f32 {
    let i = row * 256 * 4 + column * 4;
    (f32::from(pixels[i]) + f32::from(pixels[i + 1]) + f32::from(pixels[i + 2])) / 3.
}

fn mean(pixels: &[u8], x0: usize, y0: usize, x1: usize, y1: usize) -> f32 {
    let mut sum = 0.;
    for row in y0..y1 {
        for column in x0..x1 {
            sum += luma(pixels, column, row);
        }
    }
    sum / ((x1 - x0) * (y1 - y0)) as f32
}

#[test]
#[ignore = "requires a native GPU adapter"]
fn a_crater_relights_its_flanks_in_enhanced_and_classic_is_unchanged() {
    let (device, queue) = terrain_pixel_device();
    let classes = [(TerrainSourceTileClass {
        first_tile: 0, num_tiles: 1, width: 1, name: "Dirt".into(),
    }, [128, 128, 128])];
    let mut field = EnvironmentField::new(Vec2::ZERO, 80., 80.);
    field.set_materials(|_| Material::Soil);
    let mut cratered = field.clone();
    cratered.crater(Vec2::splat(40.), 16., 1.5);
    assert!(cratered.relief().height_at(Vec2::splat(40.)) < -1.);
    let render = |enhanced: bool, ground: &EnvironmentField| {
        let mut visual = live_terrain_visual(&device, &queue, &classes, HeightMap::new(8, 8, 0.0, 10.0), 1.0);
        // Low sun from -x: east-facing flanks (toward -x) catch it.
        visual.sun_direction = Vec3::new(1., -1., 0.).normalize();
        visual.set_surface_detail(enhanced, false);
        visual.sync_ground_memory(Some(ground));
        render_live_terrain_visual_with_transform_and_size(&device, &queue, &mut visual, top_down(), 256, 256)
    };
    let classic_flat = render(false, &field);
    assert_eq!(render(false, &cratered), classic_flat, "Classic never reads the relief");
    let flat = render(true, &field);
    let dented = render(true, &cratered);
    assert_ne!(flat, dented);
    // World x = 40 +- 7 sits at columns 128 +- 45; row 128 is z = 40.
    let lit = mean(&dented, 168, 120, 178, 136) - mean(&flat, 168, 120, 178, 136);
    let shaded = mean(&dented, 78, 120, 88, 136) - mean(&flat, 78, 120, 88, 136);
    assert!(lit > 4., "the far flank faces the sun: {lit}");
    assert!(shaded < -4., "the near flank turns away: {shaded}");
    // Well outside the rim the ground is untouched.
    assert!((mean(&dented, 2, 2, 12, 12) - mean(&flat, 2, 2, 12, 12)).abs() < 0.5);
}

#[test]
#[ignore = "requires a native GPU adapter"]
fn enhanced_transitions_favour_the_brighter_art_and_classic_stays_linear() {
    use crate::terrain::textures::BlendTileInfo;
    let (device, queue) = terrain_pixel_device();
    let classes: Vec<_> = [("LiveBlue", [0, 0, 255]), ("LiveGreen", [0, 255, 0]), ("LiveRed", [255, 0, 0])]
        .into_iter().enumerate().map(|(i, (name, color))| (TerrainSourceTileClass {
            first_tile: i as i32, num_tiles: 1, width: 1, name: name.to_string(),
        }, color)).collect();
    let map = || {
        let mut map = HeightMap::new(35, 4, 0.0, 1.0);
        let mut blend = BlendTileInfo::new();
        blend.blend_ndx = 8;
        blend.horiz = 1;
        map.blended_tiles = vec![BlendTileInfo::new(), blend];
        for x in [31, 32] {
            map.blend_tile_ndxes[35 + x] = 1;
        }
        map.tile_ndxes[35 + 33] = 4;
        map
    };
    let render = |enhanced: bool| {
        let mut visual = live_terrain_visual(&device, &queue, &classes, map(), 1.0);
        visual.set_surface_detail(enhanced, false);
        render_live_terrain_visual(&device, &queue, &mut visual)
    };
    let pixel = |p: &[u8], x: usize| -> [u8; 4] { p[4 * 256 + x * 4..4 * 256 + x * 4 + 4].try_into().unwrap() };
    let classic = render(false);
    assert_eq!(render(false), classic);
    let enhanced = render(true);
    // BGRA: index 2 is red, index 0 is blue.
    let red_share = |p: [u8; 4]| f32::from(p[2]) / (f32::from(p[2]) + f32::from(p[0])).max(1.);
    for x in [12, 20] {
        let (c, e) = (pixel(&classic, x), pixel(&enhanced, x));
        assert!(red_share(e) > red_share(c) + 0.05, "brighter red rises through: {c:?} -> {e:?}");
    }
    // Both sides of the chunk seam sit at the same point of the authored ramp.
    let (l, r) = (red_share(pixel(&enhanced, 12)), red_share(pixel(&enhanced, 20)));
    assert!((l - r).abs() < 0.08, "chunk seam: {l} vs {r}");
}

/// CPU mirror of `height_blend` in terrain.wgsl.
fn height_blend(lum: [f32; 4], w: [f32; 4], slope: f32, footprint: f32) -> [f32; 4] {
    let total: f32 = w.iter().sum();
    let h: Vec<f32> = (0..4).map(|i| if w[i] > 0. { w[i] + 0.55 * lum[i] } else { -1.0e3 }).collect();
    let top = h.iter().copied().fold(f32::MIN, f32::max);
    let band = 0.2 + (0.1 - 0.2) * slope;
    let mut hw: Vec<f32> = h.iter().map(|v| (v - (top - band)).max(0.)).collect();
    let sum: f32 = hw.iter().sum();
    hw.iter_mut().for_each(|v| *v *= total / sum.max(1.0e-5));
    let t = ((footprint - 0.6) / 1.8).clamp(0., 1.);
    let sharp = 0.85 * (1. - t * t * (3. - 2. * t));
    std::array::from_fn(|i| w[i] + (hw[i] - w[i]) * sharp)
}

#[test]
fn height_blend_keeps_coverage_and_absent_layers() {
    for (w, lum) in [
        ([0.5, 0.5, 0., 0.], [0.1, 0.3, 0.9, 0.9]),
        ([0.2, 0.3, 0.1, 0.], [0.6, 0.2, 0.4, 0.]),
        ([0.9, 0.05, 0.05, 0.], [0.0, 1.0, 1.0, 0.]),
    ] {
        let b = height_blend(lum, w, 0.3, 0.2);
        assert!((b.iter().sum::<f32>() - w.iter().sum::<f32>()).abs() < 1e-5, "{b:?}");
        for i in 0..4 {
            if w[i] == 0. {
                assert_eq!(b[i], 0., "an absent material never appears");
            }
        }
    }
    // A lone material and fully unresolved features keep the retail weights.
    assert_eq!(height_blend([0.4, 0.9, 0., 0.], [1., 0., 0., 0.], 0., 0.2), [1., 0., 0., 0.]);
    assert_eq!(height_blend([0.1, 0.9, 0., 0.], [0.5, 0.5, 0., 0.], 0., 5.), [0.5, 0.5, 0., 0.]);
}

#[test]
fn height_blend_sharpens_toward_brighter_art_and_more_on_slopes() {
    let flat = height_blend([0.1, 0.3, 0., 0.], [0.5, 0.5, 0., 0.], 0., 0.2);
    let steep = height_blend([0.1, 0.3, 0., 0.], [0.5, 0.5, 0., 0.], 1., 0.2);
    assert!(flat[1] > 0.6, "{flat:?}");
    assert!(steep[1] > flat[1], "{steep:?} vs {flat:?}");
    // Where one material clearly dominates the ramp, it still wins.
    let edge = height_blend([0.9, 0.1, 0., 0.], [0.1, 0.9, 0., 0.], 0., 0.2);
    assert!(edge[1] > 0.85, "{edge:?}");
}

/// The blend and the macro tone run only inside the Enhanced surface branch.
#[test]
fn classic_terrain_never_runs_the_enhanced_blend_or_macro_tone() {
    let terrain = include_str!("../../../shaders/terrain.wgsl");
    for needle in ["= height_blend(", "let swell = "] {
        let i = terrain.find(needle).unwrap_or_else(|| panic!("{needle}"));
        let head = &terrain[..i];
        let guard = head.rfind("if ((mode & 4) != 0) {").expect("Enhanced guard");
        let opened = head[guard..].matches('{').count();
        let closed = head[guard..].matches('}').count();
        assert!(opened > closed, "{needle} outside the Enhanced guard");
    }
}
