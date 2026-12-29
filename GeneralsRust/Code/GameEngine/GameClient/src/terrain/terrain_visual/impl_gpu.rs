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
    roads: &[RuntimeRoadVisualSegment],
) -> Option<MeadowPatches> {
    use wgpu::util::DeviceExt;
    // The shader finds the turf itself. This only decides which chunks have
    // any, and where a slope or a road leaves no room for it.
    let smooth = |t: f32| {
        let t = t.clamp(0., 1.);
        t * t * (3. - 2. * t)
    };
    let green = |v: &TerrainVertex| {
        let [r, g, b, _] = v.meadow_edge.map(i32::from);
        g - b > 5 && 10 * (g - r) > -g
    };
    if !vertices.iter().any(green) { return None; }
    let (mut lo, mut hi) = (Vec2::INFINITY, Vec2::NEG_INFINITY);
    for v in vertices {
        let p = Vec2::new(v.position[0], v.position[2]);
        (lo, hi) = (lo.min(p), hi.max(p));
    }
    let roads: Vec<_> = roads.iter().filter_map(|road| {
        let share = if road.width_in_texture > 0. { road.width_in_texture.min(1.) } else { 1. };
        let half = 0.5 * road.width * share;
        let (a, b) = (Vec2::new(road.start[0], road.start[2]), Vec2::new(road.end[0], road.end[2]));
        let reach = Vec2::splat(half + 8.);
        (a.min(b) - reach).cmplt(hi).all().then_some(())?;
        (a.max(b) + reach).cmpgt(lo).all().then_some((a, b - a, half))
    }).collect();
    let corners: Vec<_> = vertices.iter().enumerate().map(|(i, v)| {
        let p = Vec2::new(v.position[0], v.position[2]);
        let verge = roads.iter().map(|&(a, along, half)| {
            let t = ((p - a).dot(along) / along.length_squared().max(1e-6)).clamp(0., 1.);
            p.distance(a + along * t) - half
        }).fold(f32::INFINITY, f32::min);
        let room = ((v.normal[1].abs() - 0.72) / 0.22).clamp(0., 1.) * smooth((verge + 1.) / 6.);
        let [red, green, blue, _] = light[i];
        let tint = [red, green, blue, room].map(|v| (255. * v).round() as u8);
        MeadowCorner { position: v.position, tint }
    }).collect();
    let patches: Vec<_> = indices.chunks_exact(3)
        .map(|face| [face[0], face[1], face[2]].map(|index| corners[index as usize]))
        .filter(|patch| patch.iter().any(|p| p.tint[3] != 0))
        .collect();
    if patches.is_empty() { return None; }
    let corners = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("Meadow triangles"),
        contents: bytemuck::cast_slice(&patches),
        usage: wgpu::BufferUsages::STORAGE,
    });
    Some(MeadowPatches { corners, count: patches.len() as u32, group: Default::default() })
}

impl TerrainVisualImpl {
    /// Contact on the actual triangle submitted to GPU, including authored
    /// diagonal flips and the vertex displacement used for ruts and craters.
    pub fn rendered_ground_height(
        &self, x: f32, z: f32,
        relief: Option<&generals_sim::environment::relief::GroundRelief>,
    ) -> Option<f32> {
        let map = self.sources.height_map.as_ref()?;
        if map.scale <= 0. || !x.is_finite() || !z.is_finite() { return None; }
        let (i, j) = height_map_cell_at_world(map, x, z);
        let ground = TerrainReceiverHeight {
            map, classes: &self.sources.source_tile_classes, surfaces: &self.sources.source_surfaces,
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
