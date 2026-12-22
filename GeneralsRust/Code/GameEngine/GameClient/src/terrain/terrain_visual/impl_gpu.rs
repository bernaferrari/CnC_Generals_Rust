// Split from `terrain/terrain_visual.rs` dump. Included by `terrain_visual/mod.rs`.

#[path = "road_surface.rs"]
mod road_surface;

include!("impl_gpu/meadow.rs");
include!("impl_gpu/chunks_and_draws.rs");
include!("impl_gpu/textures_trees_water.rs");
include!("impl_gpu/terrain_helpers.rs");

#[cfg(test)]
#[path = "authored_road_texture_tests.rs"]
mod authored_road_texture_tests;

#[cfg(test)]
#[path = "splat_texture_class_tests.rs"]
mod splat_texture_class_tests;

#[cfg(test)]
#[path = "cpp_blend_corner_alpha_tests.rs"]
mod cpp_blend_corner_alpha_tests;

// One instance per grassy terrain triangle. The same shared corner samples as
// the ground shader keep coverage continuous across material and chunk seams.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct MeadowCorner {
    position: [f32; 3],
    tint: [u8; 4],
}

fn meadow_buffer(
    device: &wgpu::Device,
    vertices: &[TerrainVertex],
    indices: &[u32],
    light: &[[f32; 4]],
) -> Option<MeadowPatches> {
    use wgpu::util::DeviceExt;
    // Shared corners must agree with grass_cover in terrain.wgsl. Calculate
    // these once per mesh vertex instead of once per incident triangle.
    let smooth = |t: f32| {
        let t = t.clamp(0., 1.);
        t * t * (3. - 2. * t)
    };
    let corners: Vec<_> = vertices.iter().enumerate().map(|(i, v)| {
        let [r, g, b, _] = v.meadow_edge.map(f32::from);
        let earth = 1. - v.surface_cover.iter().map(|&w| f32::from(w)).sum::<f32>().min(255.) / 255.;
        let leaf = (g - r.max(b)) / g.max(0.14 * 255.);
        let cover = earth * smooth((leaf + 0.072) / 0.322)
            * smooth(((g - b) / 255. - 0.023) / 0.097)
            * ((v.normal[1].abs() - 0.72) / 0.22).clamp(0., 1.);
        let [red, green, blue, _] = light[i];
        let tint = [red, green, blue, cover].map(|v| (255. * v).round() as u8);
        MeadowCorner { position: v.position, tint }
    }).collect();
    let mut patches = Vec::new();
    for face in indices.chunks_exact(3) {
        let patch = [face[0], face[1], face[2]].map(|index| corners[index as usize]);
        if patch.iter().any(|p| p.tint[3] != 0) {
            patches.push(patch);
        }
    }
    if patches.is_empty() { return None; }
    let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Meadow triangles"),
        contents: bytemuck::cast_slice(&patches),
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::STORAGE,
    });
    Some(MeadowPatches { buffer, count: patches.len() as u32, work: Default::default() })
}

impl TerrainVisualImpl {
    /// Contact on the actual triangle submitted to GPU, including authored
    /// diagonal flips and the vertex displacement used for ruts and craters.
    pub fn rendered_ground_height(
        &self, x: f32, z: f32,
        relief: Option<&generals_sim::environment::relief::GroundRelief>,
    ) -> Option<f32> {
        let map = self.height_map.as_ref()?;
        if map.scale <= 0. || !x.is_finite() || !z.is_finite() { return None; }
        let (i, j) = height_map_cell_at_world(map, x, z);
        let ground = TerrainReceiverHeight {
            map, classes: &self.source_tile_classes, surfaces: &self.source_surfaces,
        };
        let corner = |a: i32, b: i32| {
            let p = glam::Vec2::new((a-map.border_size) as f32, (b-map.border_size) as f32) * map.scale;
            ground.clip_height_world(a,b) + relief.map_or(0., |r| r.sink_at(p))
        };
        let a = corner(i,j);
        let b = corner(i+1,j);
        let c = corner(i,j+1);
        let d = corner(i+1,j+1);
        if a == b && b == c && c == d { return Some(a); }
        let u = (x / map.scale - (i-map.border_size) as f32).clamp(0.,1.);
        let v = (z / map.scale - (j-map.border_size) as f32).clamp(0.,1.);
        Some(if ground.flip_state(i,j) {
            if u+v <= 1. { a + u*(b-a) + v*(c-a) }
            else { d + (1.-u)*(c-d) + (1.-v)*(b-d) }
        } else if v > u {
            a + v*(c-a) + u*(d-c)
        } else {
            a + u*(b-a) + v*(d-b)
        })
    }
}
