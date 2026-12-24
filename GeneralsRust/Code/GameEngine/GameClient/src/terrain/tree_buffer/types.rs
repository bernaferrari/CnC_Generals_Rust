pub const MAX_TREE_VERTEX: usize = 30_000;
pub const MAX_TREE_INDEX: usize = 60_000;
pub const MAX_TYPES: usize = 64;
pub const MAX_TILES: usize = 512;
pub const NUM_SWAY_ENTRIES: usize = 100;
pub const MAX_SWAY_TYPES: usize = 10;
pub const MAX_BUFFERS: usize = 1;
/// C++ `TILE_PIXEL_EXTENT` from `TileData.h`.
pub const TILE_PIXEL_EXTENT: i32 = 64;
/// C++ `TILE_BYTES_PER_PIXEL`.
pub const TILE_BYTES_PER_PIXEL: usize = 4;
/// C++ `DATA_LEN_BYTES`.
pub const TREE_TILE_DATA_LEN: usize =
    TILE_PIXEL_EXTENT as usize * TILE_PIXEL_EXTENT as usize * TILE_BYTES_PER_PIXEL;
/// C++ `W3DTreeBuffer::updateTexture` `MAX_TEX_WIDTH`.
pub const MAX_TEX_WIDTH: i32 = 2048;
pub const SORT_ITERATIONS_PER_FRAME: usize = 10;
pub const PARTITION_WIDTH_HEIGHT: usize = 100;
pub const END_OF_PARTITION: i16 = -1;
pub const DELETED_TREE_TYPE: i32 = -2;
pub const TREE_RADIUS_APPROX: f32 = 7.0;
pub const CONSTRUCTION_TREE_COLLISION_RADIUS: f32 = 2.0 * TREE_RADIUS_APPROX;
pub const W3D_TOPPLE_OPTIONS_NONE: u32 = 0x0000_0000;
pub const W3D_TOPPLE_OPTIONS_NO_BOUNCE: u32 = 0x0000_0001;
pub const W3D_TOPPLE_OPTIONS_NO_FX: u32 = 0x0000_0002;
const FALLEN_REST_TICKS: u32 = 30 * generals_sim::time::LOGIC_HZ;
const TREE_BRACED: u32 = 1 << 30;
pub const ANGULAR_LIMIT: f32 = std::f32::consts::FRAC_PI_2 - std::f32::consts::PI / 64.0;

/// Minimal C++ `Region2D` equivalent used by the tree partition grid.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TreeRegion2D {
    pub lo: Vec2,
    pub hi: Vec2,
}

impl Default for TreeRegion2D {
    fn default() -> Self {
        Self {
            lo: Vec2::ZERO,
            hi: Vec2::ONE,
        }
    }
}

impl TreeRegion2D {
    pub fn new(lo: Vec2, hi: Vec2) -> Self {
        Self { lo, hi }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TreeSphere {
    pub center: Vec3,
    pub radius: f32,
}

impl Default for TreeSphere {
    fn default() -> Self {
        Self {
            center: Vec3::ZERO,
            radius: 1.0,
        }
    }
}

pub use generals_presentation::draw::TreeModuleData;

/// C++ W3D mesh snapshot consumed by `loadTreesInVertexAndIndexBuffers`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct TreeTypeMesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Option<Vec<[f32; 3]>>,
    pub uvs: Vec<[f32; 2]>,
    pub colors: Option<Vec<u32>>,
    pub polygons: Vec<[u16; 3]>,
    pub emissive: [f32; 3],
}

/// C++ `VertexFormatXYZNDUV1` tree vertex written into the DX/wgpu VB.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TreeVertexXyznduv1 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub nx: f32,
    pub ny: f32,
    pub nz: f32,
    pub diffuse: u32,
    pub u1: f32,
    pub v1: f32,
    /// Ground contact weight and longitudinal coordinate along the original trunk.
    pub fall: [f32; 2],
    pub scorch: f32,
}

/// wgpu upload vertex: Y-up position + unpacked doLighting RGB + packed BGRA.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct TreeGpuVertex {
    pub position: [f32; 3],
    pub color: [f32; 3],
    pub tex_coords: [f32; 2],
    pub diffuse: u32,
    /// `(sway index, push-aside diffuse multiplier, source-Z base height)`.
    /// The shader maps source X/Y/Z to render X/Z/Y before applying sway.
    pub tree_effects: [f32; 3],
    /// Ground contact weight and longitudinal coordinate along the original trunk.
    pub fall: [f32; 2],
    pub scorch: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct TreeGpuVertexStatic {
    pub color: [f32; 3],
    pub tex_coords: [f32; 2],
    pub sway_index: f32,
    pub base_z: f32,
}

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct TreeGpuVertexDynamic {
    pub position: [f32; 3],
    pub darkening: f32,
    /// Ground contact weight and longitudinal coordinate along the original trunk.
    pub fall: [f32; 2],
    pub scorch: f32,
}

impl TreeGpuVertex {
    pub(super) fn static_attributes(self) -> TreeGpuVertexStatic {
        TreeGpuVertexStatic {
            color: self.color,
            tex_coords: self.tex_coords,
            sway_index: self.tree_effects[0],
            base_z: self.tree_effects[2],
        }
    }

    pub(super) fn dynamic_attributes(self) -> TreeGpuVertexDynamic {
        TreeGpuVertexDynamic {
            position: self.position,
            fall: self.fall,
            scorch: self.scorch,
            darkening: self.tree_effects[1],
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct TreeVertexRangeUpdate {
    pub first_vertex: usize,
    pub dynamic_vertices: Vec<TreeGpuVertexDynamic>,
}

/// Ten interpolated native `c9..c18` tree-shader vectors, tightly matching
/// WGSL's uniform array stride of one vec4 per sway category.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct TreeSwayGpuUniform {
    pub factors: [[f32; 4]; MAX_SWAY_TYPES],
}

#[derive(Debug, Clone, PartialEq)]
pub struct TreeTypeInfo {
    pub data: TreeModuleData,
    pub bounds: TreeSphere,
    pub texture_origin: (i32, i32),
    pub num_tiles: i32,
    pub first_tile: i32,
    pub tile_width: i32,
    pub half_tile: bool,
    pub offset: Vec3,
    pub shadow_size: f32,
    pub do_shadow: bool,
}

/// Detailed and authored meshes stay resident with the renderer.
#[derive(Debug, Clone, Default)]
struct TreeGeometry {
    mesh: Option<TreeTypeMesh>,
    crown: Option<crown::Crown>,
    species: Option<super::grove::Species>,
    /// Authored height and crown radius, before the tree's own scale.
    extent: Vec2,
}

impl TreeGeometry {
    fn install_mesh(&mut self, mesh: TreeTypeMesh) {
        self.crown = crown::Crown::build(&mesh);
        self.extent = mesh.positions.iter().fold(Vec2::ZERO, |e, p| {
            e.max(Vec2::new(p[2], Vec2::new(p[0], p[1]).length()))
        });
        self.mesh = Some(mesh);
    }

    fn draw_mesh(&self, detailed: bool) -> Option<(&TreeTypeMesh, &[f32])> {
        if detailed && let Some(crown) = &self.crown {
            return Some((&crown.mesh, &crown.tips));
        }
        Some((self.mesh.as_ref()?, &[]))
    }
}

impl TreeTypeInfo {
    fn from_module(data: TreeModuleData, bounds: TreeSphere) -> Self {
        Self {
            shadow_size: bounds.radius * 2.0,
            do_shadow: data.do_shadow,
            data,
            bounds,
            texture_origin: (0, 0),
            num_tiles: 0,
            first_tile: 0,
            tile_width: 0,
            half_tile: false,
            offset: Vec3::ZERO,
        }
    }
}

/// A source-space caster for the shared `W3DTreeBuffer` terrain decal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TreeDecalCaster {
    pub drawable_id: u32,
    /// Drawable placement in the original Z-up world.
    pub position: Vec3,
    /// `Shadow::setSize` arguments. The negative Y defines the V orientation.
    pub signed_size: Vec2,
    /// Scaled crown extent above the root in world units.
    pub height: f32,
}

/// C++ `TTree`.
#[derive(Debug, Clone, PartialEq)]
pub struct TreeEntry {
    pub location: Vec3,
    pub scale: f32,
    pub sin: f32,
    pub cos: f32,
    pub tree_type: i32,
    pub visible: bool,
    pub bounds: TreeSphere,
    pub sort_key: f32,
    pub drawable_id: u32,
    pub push_aside: f32,
    pub push_aside_delta: f32,
    pub push_aside_sin: f32,
    pub push_aside_cos: f32,
    pub push_aside_source: u32,
    pub last_frame_updated: u32,
    pub next_in_partition: i16,
    pub sway_type: i32,
    pub first_index: i32,
    pub buffer_ndx: i32,
    detailed: bool,
    pose_pending: bool,
    pub angular_velocity: f32,
    pub angular_acceleration: f32,
    pub topple_direction: Vec3,
    pub topple_state: W3DToppleState,
    pub angular_accumulation: f32,
    /// Tip travel of the living wood as a fraction of height, and its speed
    /// per tick. Brief, so it is never saved.
    pub bend: Vec2,
    pub bend_rate: Vec2,
    pub options: u32,
    pub matrix: Mat4,
    pub sink_frames_left: u32,
    pub foliage: generals_game_domain::terrain::FoliageHeat,
    /// Enhanced render-only drop into the terrain's crater relief (<= 0).
    /// Never saved; the logic root stays at `location`.
    pub relief_sink: f32,
    // Two nearest supporting wall planes in tree space (XY, Z up).
    // Derived on admission and after construction, never serialized.
    crown_limits: [Vec4; 2],
}

impl Default for TreeEntry {
    fn default() -> Self {
        Self {
            location: Vec3::ZERO,
            scale: 1.0,
            sin: 0.0,
            cos: 1.0,
            tree_type: DELETED_TREE_TYPE,
            visible: false,
            bounds: TreeSphere::default(),
            sort_key: 0.0,
            drawable_id: 0,
            push_aside: 0.0,
            push_aside_delta: 0.0,
            push_aside_sin: 1.0,
            push_aside_cos: 1.0,
            push_aside_source: u32::MAX,
            last_frame_updated: 0,
            next_in_partition: END_OF_PARTITION,
            sway_type: 0,
            first_index: 0,
            buffer_ndx: -1,
            detailed: false,
            pose_pending: false,
            angular_velocity: 0.0,
            angular_acceleration: 0.0,
            topple_direction: Vec3::ZERO,
            topple_state: W3DToppleState::Upright,
            angular_accumulation: 0.0,
            bend: Vec2::ZERO,
            bend_rate: Vec2::ZERO,
            options: W3D_TOPPLE_OPTIONS_NONE,
            matrix: Mat4::IDENTITY,
            sink_frames_left: 0,
            foliage: Default::default(),
            relief_sink: 0.,
            crown_limits: [Vec4::ZERO; 2],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeShroudStatus {
    Clear,
    Fogged,
    Shrouded,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BreezeInfo {
    pub breeze_version: i32,
    pub lean: f32,
    pub intensity: f32,
    pub direction_vec: Vec2,
    pub randomness: f32,
    pub breeze_period: i32,
}

impl Default for BreezeInfo {
    fn default() -> Self {
        Self {
            breeze_version: 0,
            lean: 0.0,
            intensity: 0.0,
            direction_vec: Vec2::X,
            randomness: 0.0,
            breeze_period: NUM_SWAY_ENTRIES as i32,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TreeGeometryType {
    Cylinder,
    Box,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TreeCollisionUnit {
    pub object_id: u32,
    pub position: Vec3,
    pub direction_2d: Vec2,
    pub major_radius: f32,
    pub minor_radius: f32,
    pub geometry_type: TreeGeometryType,
    pub crusher_level: i32,
    pub immobile: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TreeConstructionGeometry {
    pub position: Vec3,
    pub major_radius: f32,
    pub minor_radius: f32,
    pub geometry_type: TreeGeometryType,
    pub angle: f32,
}

impl TreeConstructionGeometry {
    fn collides_with_tree_cylinder(&self, tree_position: Vec3) -> bool {
        let dx = tree_position.x - self.position.x;
        let dy = tree_position.y - self.position.y;
        if self.geometry_type == TreeGeometryType::Box {
            let (sin, cos) = self.angle.sin_cos();
            let local_x = dx * cos + dy * sin;
            let local_y = -dx * sin + dy * cos;
            let half_y = self.minor_radius;
            let closest_x = local_x.clamp(-self.major_radius, self.major_radius);
            let closest_y = local_y.clamp(-half_y, half_y);
            let delta_x = local_x - closest_x;
            let delta_y = local_y - closest_y;
            delta_x * delta_x + delta_y * delta_y
                <= CONSTRUCTION_TREE_COLLISION_RADIUS * CONSTRUCTION_TREE_COLLISION_RADIUS
        } else {
            let radius = self.major_radius + CONSTRUCTION_TREE_COLLISION_RADIUS;
            dx * dx + dy * dy <= radius * radius
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeFxKind {
    Topple,
    Bounce,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TreeFxEvent {
    pub kind: TreeFxKind,
    pub fx_name: String,
    pub position: Vec3,
}

/// Immutable lifetime identity only. Arc is required by the existing legacy
/// THE_TERRAIN_VISUAL Mutex and its Send boundary; no tree state is shared.
#[derive(Debug)]
struct TreeBufferBirth(std::sync::Arc<()>);
impl Default for TreeBufferBirth {
    fn default() -> Self {
        Self(std::sync::Arc::new(()))
    }
}
impl Clone for TreeBufferBirth {
    fn clone(&self) -> Self {
        Self::default()
    }
}

/// One drawTrees CPU iteration. The receiving driver executes every yielded
/// Bounce before advancing the next tree; this is not a frame/event queue.
#[derive(Debug)]
pub struct TreeCpuDrawCursor {
    next: usize,
    remaining_passes: u32,
    first_pass: bool,
    paused: bool,
    owner_address: usize,
    generation: u64,
    birth: std::sync::Weak<()>,
    complete: bool,
}
#[derive(Debug, Clone)]
pub struct TreeCpuDrawReceipt {
    owner_address: usize,
    generation: u64,
    birth: std::sync::Weak<()>,
}

/// Owned source-loop continuation. No borrow of the buffer or driving unit
/// survives authored FX. Collision bounds/position are C++ entry locals;
/// crusher level, direction and topple position are reread for each candidate.
#[derive(Debug)]
pub struct TreeMoveCursor {
    start: Vec3,
    travel: Vec3,
    inverse_length_sq: f32,
    radius: f32,
    x: i32,
    y: i32,
    y_min: i32,
    x_max: i32,
    y_max: i32,
    next: i16,
    bucket_started: bool,
    tail: Option<(usize, u32)>,
    frame: u32,
}

#[derive(Debug, Clone, Copy)]
struct NativeTreeView {
    enhanced: bool,
    view: Mat4,
    projection: Mat4,
}

impl NativeTreeView {
    fn inward_planes(self) -> [Vec4; 6] {
        let rows = (self.projection * self.view).transpose();
        let [x, y, z, w] = [rows.x_axis, rows.y_axis, rows.z_axis, rows.w_axis];
        // Native W3D uses D3D depth: 0 <= clip z <= clip w.
        [w + x, w - x, w + y, w - y, z, w - z].map(|plane| {
            let length = plane.truncate().length();
            if length > 0.0 {
                plane / length
            } else {
                plane
            }
        })
    }
}

#[derive(Debug, Clone, Default)]
struct CasterRevision(u64);

impl CasterRevision {
    fn changed(&mut self) {
        self.0 = self.0.wrapping_add(1);
    }

    fn pose_changed(&mut self, visible: bool) {
        if visible {
            self.changed();
        }
    }
}

/// Per-world tree contacts, spatial partition and motion. Only this state
/// enters a simulation job. Stable admission indices identify the render
/// geometry and dirty poses across the handoff.
#[derive(Debug, Clone)]
pub struct TreeStand {
    area_partition: Vec<i16>,
    bounds: TreeRegion2D,
    trees: Vec<TreeEntry>,
    tree_types: Vec<TreeTypeInfo>,
    anything_changed: bool,
    any_push_changed: bool,
    last_motion_frame: Option<u32>,
    simulation_frame: Option<u32>,
    casters: CasterRevision,
    motion_trees: std::collections::BTreeSet<usize>,
    active_falls: Vec<usize>,
    heated_trees: std::collections::BTreeSet<usize>,
    /// Ash trees that came apart since the world last looked: middle of the
    /// crown, way it blows and crown radius.
    pub scattered: Vec<(Vec3, Vec2, f32)>,
    max_crown: f32,
    pending_poses: Vec<usize>,
    pending_fx_events: Vec<TreeFxEvent>,
}

#[derive(Debug, Clone)]
pub struct W3DTreeBuffer {
    pub stand: crate::core::scene_access::SceneOwner<TreeStand>,
    geometry: Vec<TreeGeometry>,
    pending_vertex_update_trees: Vec<usize>,
    update_all_keys: bool,
    initialized: bool,
    is_terrain_pass: bool,
    need_to_update_texture: bool,
    num_tiles: i32,
    camera_look_at_vector: Vec3,
    native_view: Option<NativeTreeView>,
    sway_offsets: [Vec3; NUM_SWAY_ENTRIES],
    cur_sway_version: i32,
    last_sway_frame: Option<u32>,
    visible_trees: Option<Vec<usize>>,
    // Outer None means the visible roots have changed since sampling.
    sampled_relief: Option<(Option<std::sync::Arc<()>>, u64)>,
    cur_sway_offset: [f32; MAX_SWAY_TYPES],
    cur_sway_step: [f32; MAX_SWAY_TYPES],
    cur_sway_factor: [f32; MAX_SWAY_TYPES],
    cur_num_tree_vertices: [i32; MAX_BUFFERS],
    cur_num_tree_indices: [i32; MAX_BUFFERS],
    texture_width: i32,
    texture_height: i32,
    cpu_vertices: Vec<TreeVertexXyznduv1>,
    cpu_indices: Vec<u16>,
    tile_locations: Vec<(i32, i32)>,
    source_tiles: Vec<Vec<u8>>,
    atlas_mips: Vec<Vec<u8>>,
    atlas_lod: i32,
    cpu_draw_generation: u64,
    /// Known species are drawn by the grove.
    grown: bool,
    birth: TreeBufferBirth,
}
