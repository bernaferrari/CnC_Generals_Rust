//! CPU-side parity port for C++ `W3DDevice/GameClient/W3DTreeBuffer.cpp`.

use std::collections::HashMap;

use glam::{Mat4, Vec2, Vec3, Vec4};
pub use generals_game_domain::terrain::{MAX_TREES, TreeSaveRecord, W3DToppleState};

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
    pub mesh: Option<TreeTypeMesh>,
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
            mesh: None,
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
    pub angular_velocity: f32,
    pub angular_acceleration: f32,
    pub topple_direction: Vec3,
    pub topple_state: W3DToppleState,
    pub angular_accumulation: f32,
    pub options: u32,
    pub matrix: Mat4,
    pub sink_frames_left: u32,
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
            angular_velocity: 0.0,
            angular_acceleration: 0.0,
            topple_direction: Vec3::ZERO,
            topple_state: W3DToppleState::Upright,
            angular_accumulation: 0.0,
            options: W3D_TOPPLE_OPTIONS_NONE,
            matrix: Mat4::IDENTITY,
            sink_frames_left: 0,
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
#[derive(Debug)]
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

#[derive(Debug, Clone)]
pub struct W3DTreeBuffer {
    area_partition: Vec<i16>,
    bounds: TreeRegion2D,
    trees: Vec<TreeEntry>,
    tree_types: Vec<TreeTypeInfo>,
    anything_changed: bool,
    any_push_changed: bool,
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
    last_motion_frame: Option<u32>,
    simulation_frame: Option<u32>,
    active_falls: Vec<usize>,
    pending_landings: Vec<usize>,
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
    pending_fx_events: Vec<TreeFxEvent>,
    cpu_draw_generation: u64,
    birth: TreeBufferBirth,
}

impl Default for W3DTreeBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl W3DTreeBuffer {
    pub fn new() -> Self {
        let mut buffer = Self {
            area_partition: vec![END_OF_PARTITION; PARTITION_WIDTH_HEIGHT * PARTITION_WIDTH_HEIGHT],
            bounds: TreeRegion2D::default(),
            trees: Vec::new(),
            tree_types: Vec::new(),
            anything_changed: false,
            any_push_changed: false,
            pending_vertex_update_trees: Vec::new(),
            update_all_keys: false,
            initialized: false,
            is_terrain_pass: false,
            need_to_update_texture: false,
            num_tiles: 0,
            camera_look_at_vector: Vec3::ZERO,
            native_view: None,
            sway_offsets: [Vec3::ZERO; NUM_SWAY_ENTRIES],
            cur_sway_version: -1,
            last_sway_frame: None,
            last_motion_frame: None,
            simulation_frame: None,
            active_falls: Vec::new(),
            pending_landings: Vec::new(),
            cur_sway_offset: [0.0; MAX_SWAY_TYPES],
            cur_sway_step: [0.0; MAX_SWAY_TYPES],
            cur_sway_factor: [0.0; MAX_SWAY_TYPES],
            cur_num_tree_vertices: [0; MAX_BUFFERS],
            cur_num_tree_indices: [0; MAX_BUFFERS],
            texture_width: TILE_PIXEL_EXTENT,
            texture_height: TILE_PIXEL_EXTENT,
            cpu_vertices: Vec::new(),
            cpu_indices: Vec::new(),
            tile_locations: Vec::new(),
            source_tiles: Vec::new(),
            atlas_mips: Vec::new(),
            atlas_lod: 0,
            pending_fx_events: Vec::new(),
            cpu_draw_generation: 0,
            birth: TreeBufferBirth::default(),
        };
        buffer.clear_all_trees();
        buffer.initialized = true;
        buffer.cur_sway_version = -1;
        buffer
    }

    pub fn cur_sway_version(&self) -> i32 {
        self.cur_sway_version
    }

    pub fn trees(&self) -> &[TreeEntry] {
        &self.trees
    }

    pub fn tree_mut(&mut self, index: usize) -> Option<&mut TreeEntry> {
        self.trees.get_mut(index)
    }

    pub fn tree_types(&self) -> &[TreeTypeInfo] {
        &self.tree_types
    }

    /// The authored casters in admission order, after view cull and before
    /// toppling/sinking. The caller owns decal readiness and display policy.
    pub fn visible_decal_casters(&self) -> impl Iterator<Item = TreeDecalCaster> + '_ {
        self.posed_decal_casters(false).map(|(caster, _)| caster)
    }

    /// The crown follows the same root-relative basis as the drawn vertices.
    /// Return the local up axis in source (Z-up) coordinates.
    pub(super) fn posed_decal_casters(
        &self,
        enhanced: bool,
    ) -> impl Iterator<Item = (TreeDecalCaster, Vec3)> + '_ {
        self.trees.iter().filter_map(move |tree| {
            if !tree.visible {
                return None;
            }
            let tree_type = self.tree_types.get(usize::try_from(tree.tree_type).ok()?)?;
            // Many map trees opt out of the old circular blob. Enhanced
            // projects the actual stem, including the resting pose.
            if !tree_type.do_shadow && !(enhanced && tree_type.data.do_topple) {
                return None;
            }
            let tilted = matches!(tree.topple_state, W3DToppleState::Falling | W3DToppleState::Down)
                || (enhanced && tree.topple_state == W3DToppleState::Fogged);
            if tilted && !enhanced {
                return None;
            }
            let mut height = (tree.bounds.center.z - tree.location.z + tree.bounds.radius).max(0.);
            let axis = if tilted {
                let data = &tree_type.data;
                if tree.topple_state == W3DToppleState::Down && data.kill_when_toppled {
                    let remaining = tree.sink_frames_left.min(data.sink_frames) as f32
                        / data.sink_frames.max(1) as f32;
                    height = (height - (1. - remaining) * data.sink_distance) * remaining;
                    if height < 1. {
                        return None;
                    }
                }
                tree.matrix.z_axis.truncate()
            } else {
                Vec3::Z
            };
            Some((TreeDecalCaster {
                drawable_id: tree.drawable_id,
                position: tree.location,
                height,
                signed_size: Vec2::new(tree_type.shadow_size, -tree_type.shadow_size),
            }, axis))
        })
    }

    pub fn area_partition(&self) -> &[i16] {
        &self.area_partition
    }

    pub fn bounds(&self) -> TreeRegion2D {
        self.bounds
    }

    pub fn anything_changed(&self) -> bool {
        self.anything_changed
    }

    /// Force `loadTreesInVertexAndIndexBuffers` to run. Used when the GPU
    /// mesh cache is empty after a prior empty fill consumed `anything_changed`.
    pub fn force_vertex_rebuild(&mut self) {
        self.anything_changed = true;
    }

    pub fn any_push_changed(&self) -> bool {
        self.any_push_changed
    }

    pub fn take_any_push_changed(&mut self) -> bool {
        let changed = self.any_push_changed;
        self.any_push_changed = false;
        changed
    }

    /// Enhanced: rest each tree on the terrain's relief sink at its root
    /// (`sink` maps the C++ ground plane to the drop; `None` in Classic).
    /// Rebuilds the vertices only when some tree visibly moved.
    pub fn settle_on_relief(&mut self, sink: Option<&dyn Fn(Vec2) -> f32>) {
        let mut moved = false;
        for tree in self.trees.iter_mut().filter(|t| t.tree_type >= 0) {
            let next = sink.map_or(0., |sink| sink(tree.location.truncate()));
            let next = if next.is_finite() { next.min(0.) } else { 0. };
            if (next - tree.relief_sink).abs() > 0.02 || (next == 0.) != (tree.relief_sink == 0.) {
                tree.relief_sink = next;
                moved = true;
            }
        }
        if moved {
            self.force_vertex_rebuild();
        }
    }

    pub(super) fn fit_crowns(&mut self, walls: &[generals_sim::airflow::AirObstacle]) {
        use glam::Vec3Swizzles;
        let mut changed = false;
        for tree in &mut self.trees {
            if tree.tree_type < 0 || tree.topple_state != W3DToppleState::Upright { continue; }
            let mut limits = [Vec4::ZERO; 2];
            let reach = tree.bounds.radius + 1.;
            let root = tree.location;
            for wall in walls {
                let top = wall.center.y + wall.half.y - root.z;
                let delta = wall.center.xz() - root.xy();
                if top <= 0. || delta.abs().max_element() > reach + wall.half.x + wall.half.z
                    || wall.center.y - wall.half.y > tree.bounds.center.z + tree.bounds.radius {
                    continue;
                }
                let nearest = if wall.round {
                    delta - delta.normalize_or_zero() * wall.half.x
                } else {
                    let x = wall.axis;
                    let y = x.perp();
                    delta - x * delta.dot(x).clamp(-wall.half.x, wall.half.x)
                        - y * delta.dot(y).clamp(-wall.half.z, wall.half.z)
                };
                let distance = nearest.length();
                if distance <= 0.01 || distance >= reach { continue; }
                let normal = nearest / distance;
                let plane = Vec4::new(normal.x, normal.y, distance, top);
                if limits[0].z == 0. || distance < limits[0].z {
                    limits[1] = limits[0];
                    limits[0] = plane;
                } else if limits[1].z == 0. || distance < limits[1].z {
                    limits[1] = plane;
                }
            }
            if limits != tree.crown_limits {
                tree.crown_limits = limits;
                changed = true;
            }
        }
        if changed { self.force_vertex_rebuild(); }
    }

    fn queue_tree_vertex_update(&mut self, tree_index: usize) {
        self.pending_vertex_update_trees.push(tree_index);
    }

    pub(super) fn discard_pending_vertex_updates(&mut self) {
        self.pending_vertex_update_trees.clear();
    }

    pub fn update_all_keys(&self) -> bool {
        self.update_all_keys
    }

    pub fn camera_look_at_vector(&self) -> Vec3 {
        self.camera_look_at_vector
    }

    pub fn need_to_update_texture(&self) -> bool {
        self.need_to_update_texture
    }

    pub fn pending_fx_events(&self) -> &[TreeFxEvent] {
        &self.pending_fx_events
    }

    pub fn take_pending_fx_events(&mut self) -> Vec<TreeFxEvent> {
        std::mem::take(&mut self.pending_fx_events)
    }

    /// Only events appended by the current bounded terrain operation cross
    /// its callback boundary. Older Draw/Bounce work is never stolen here.
    pub fn take_pending_fx_events_since(&mut self, start: usize) -> Vec<TreeFxEvent> {
        assert!(
            start <= self.pending_fx_events.len(),
            "tree FX receipt belongs to current buffer operation"
        );
        self.pending_fx_events.split_off(start)
    }

    pub fn set_texture_atlas_size(&mut self, width: i32, height: i32) {
        self.texture_width = width.max(1);
        self.texture_height = height.max(1);
        self.anything_changed = true;
    }

    pub fn texture_size(&self) -> (i32, i32) {
        (self.texture_width, self.texture_height)
    }

    pub fn num_tiles(&self) -> i32 {
        self.num_tiles
    }

    pub fn tile_location_in_texture(&self, ndx: usize) -> Option<(i32, i32)> {
        self.tile_locations.get(ndx).copied()
    }

    /// C++ `W3DTreeBuffer::updateTexture` (countTiles + availableGrid pack).
    ///
    /// `images` stand in for TGA open+header; missing names match C++ "file not found".
    pub fn update_texture(&mut self, images: &[TreeTileImageSpec]) {
        let previous_tiles = std::mem::take(&mut self.source_tiles);
        self.tile_locations.clear();
        self.atlas_mips.clear();
        self.num_tiles = 0;

        for i in 0..self.tree_types.len() {
            self.tree_types[i].num_tiles = 0;
            let texture_name = self.tree_types[i].data.texture_name.clone();
            let Some(spec) = images
                .iter()
                .find(|image| image.texture_name.eq_ignore_ascii_case(&texture_name))
            else {
                self.tree_types[i].first_tile = 0;
                self.tree_types[i].tile_width = 0;
                self.tree_types[i].num_tiles = 0;
                self.tree_types[i].half_tile = false;
                continue;
            };

            let (mut num_tiles, half_tile) = count_tree_tiles(spec.header);
            let width = square_width_from_tile_count(num_tiles);
            if width > 0 {
                num_tiles = width * width;
            }

            let mut tex_found = false;
            for j in 0..i {
                if self.tree_types[j]
                    .data
                    .texture_name
                    .eq_ignore_ascii_case(&texture_name)
                {
                    self.tree_types[i].first_tile = 0;
                    self.tree_types[i].tile_width = width;
                    self.tree_types[i].num_tiles = 0;
                    self.tree_types[i].half_tile = half_tile;
                    tex_found = true;
                    break;
                }
            }
            if tex_found {
                continue;
            }

            if self.num_tiles + num_tiles <= MAX_TILES as i32 {
                self.tree_types[i].first_tile = self.num_tiles;
                self.tree_types[i].tile_width = width;
                self.tree_types[i].num_tiles = num_tiles;
                self.tree_types[i].half_tile = half_tile;
                self.num_tiles += num_tiles;
            } else {
                self.tree_types[i].first_tile = 0;
                self.tree_types[i].tile_width = 0;
                self.tree_types[i].num_tiles = 0;
            }
        }

        let (tex_w, tex_h, overflow) = tree_atlas_pixel_size(self.num_tiles);
        self.texture_width = tex_w;
        self.texture_height = tex_h;
        if overflow {
            self.source_tiles = previous_tiles;
            self.need_to_update_texture = false;
            self.anything_changed = true;
            return;
        }

        self.tile_locations = vec![(-1, -1); self.num_tiles.max(0) as usize];
        self.source_tiles = vec![Vec::new(); self.num_tiles.max(0) as usize];
        for (ndx, tile) in previous_tiles.into_iter().enumerate() {
            if ndx < self.source_tiles.len() && tile.len() == TREE_TILE_DATA_LEN {
                self.source_tiles[ndx] = tile;
            }
        }
        pack_tree_atlas(
            &mut self.tree_types,
            &mut self.tile_locations,
            self.num_tiles,
        );
        self.need_to_update_texture = false;
        self.anything_changed = true;
    }

    pub fn set_source_tile_bgra(&mut self, ndx: usize, bgra: &[u8]) -> bool {
        if bgra.len() != TREE_TILE_DATA_LEN {
            return false;
        }
        if ndx >= self.source_tiles.len() {
            self.source_tiles.resize(ndx + 1, Vec::new());
        }
        self.source_tiles[ndx] = bgra.to_vec();
        true
    }

    pub fn source_tile_bgra(&self, ndx: usize) -> Option<&[u8]> {
        self.source_tiles.get(ndx).map(Vec::as_slice)
    }

    /// C++ `W3DTreeTextureClass::update` + `SetLOD(textureReductionFactor)`.
    /// Returns atlas height (C++ `surface_desc.Height`).
    pub fn update_tree_texture_class(&mut self, lod: i32) -> i32 {
        let width = self.texture_width.max(1);
        let height = self.texture_height.max(1);
        let mut level0 = vec![0u8; (width as usize) * (height as usize) * TILE_BYTES_PER_PIXEL];
        for (ndx, loc) in self.tile_locations.iter().enumerate() {
            if loc.0 < 0 {
                continue;
            }
            let Some(tile) = self.source_tiles.get(ndx) else {
                continue;
            };
            if tile.len() != TREE_TILE_DATA_LEN {
                continue;
            }
            blit_tree_tile_into_atlas(&mut level0, width, tile, loc.0, loc.1);
        }
        self.atlas_mips = generate_box_mip_chain(&level0, width, height);
        self.atlas_lod = lod.clamp(0, 4);
        height
    }

    /// C++ `W3DTreeBuffer::setTextureLOD`.
    pub fn set_texture_lod(&mut self, lod: i32) {
        self.atlas_lod = lod.clamp(0, 4);
    }

    /// C++ `drawTrees` texture refresh: dirty `updateTexture` + blit/mip/SetLOD.
    ///
    /// Called from `TerrainVisual::update_tree_meshes`. Rebuilds the atlas when
    /// the pack is dirty or tiles exist with no CPU mips yet.
    pub fn sync_tree_atlas_for_draw(&mut self, lod: i32) -> i32 {
        if self.need_to_update_texture {
            self.refresh_tree_texture_sources(&mut crate::asset_file_system::read_game_fs_bytes);
        }
        let tiles_exist = self.num_tiles > 0 && !self.tile_locations.is_empty();
        if tiles_exist && self.atlas_mips.is_empty() {
            self.update_tree_texture_class(lod)
        } else {
            // C++ `drawTrees` still `SetLOD(textureReductionFactor)` every frame.
            self.set_texture_lod(lod);
            self.texture_height
        }
    }

    /// Resolve this tree buffer's dirty atlas sources with the receiving
    /// application's mounted filesystem.
    pub fn hydrate_tree_texture_sources(
        &mut self,
        mut read_virtual_file: impl FnMut(&str) -> Option<Vec<u8>>,
    ) {
        if self.need_to_update_texture {
            self.refresh_tree_texture_sources(&mut read_virtual_file);
        }
    }

    pub fn atlas_mips(&self) -> &[Vec<u8>] {
        &self.atlas_mips
    }

    pub fn atlas_lod(&self) -> i32 {
        self.atlas_lod
    }

    /// C++ `IDirect3DTexture8::SetLOD` — first mip used on GPU upload.
    pub fn atlas_upload_mip_index(&self) -> usize {
        let lod = self.atlas_lod.max(0) as usize;
        lod.min(self.atlas_mips.len().saturating_sub(1))
    }

    pub fn atlas_upload_levels(&self) -> &[Vec<u8>] {
        let start = self.atlas_upload_mip_index();
        &self.atlas_mips[start..]
    }

    pub fn set_tree_type_mesh(&mut self, type_index: usize, mesh: TreeTypeMesh) -> bool {
        let Some(tree_type) = self.tree_types.get_mut(type_index) else {
            return false;
        };
        tree_type.mesh = Some(mesh);
        self.anything_changed = true;
        true
    }

    pub fn tree_type_mut(&mut self, type_index: usize) -> Option<&mut TreeTypeInfo> {
        self.tree_types.get_mut(type_index)
    }

    pub fn cpu_vertices(&self) -> &[TreeVertexXyznduv1] {
        &self.cpu_vertices
    }

    pub fn cpu_indices(&self) -> &[u16] {
        &self.cpu_indices
    }

    pub fn cur_num_tree_vertices(&self) -> i32 {
        self.cur_num_tree_vertices[0]
    }

    pub fn cur_num_tree_indices(&self) -> i32 {
        self.cur_num_tree_indices[0]
    }

    pub fn set_bounds(&mut self, bounds: TreeRegion2D) {
        self.bounds = bounds;
    }

    pub fn set_is_terrain(&mut self) {
        self.is_terrain_pass = true;
    }

    pub fn need_to_draw(&self) -> bool {
        self.is_terrain_pass
    }

    pub fn do_full_update(&mut self) {
        self.update_all_keys = true;
    }

    pub(super) fn observe_native_view(&mut self, view: Mat4, projection: Mat4, enhanced: bool) {
        if self.native_view.is_none_or(|old| {
            old.enhanced != enhanced || (enhanced && (old.view != view || old.projection != projection))
        })
            || (enhanced && self.anything_changed)
        {
            self.do_full_update();
        }
        // Classic keeps the original updateCenter refresh schedule.
        self.native_view = Some(NativeTreeView { view, projection, enhanced });
    }

    pub(super) fn has_native_view(&self) -> bool {
        self.native_view.is_some()
    }

    pub(super) fn cull_pending_native_view(&mut self) {
        let Some(camera) = self.native_view else {
            return;
        };
        // C++ drawTrees culls only for a pending full view update. A late
        // registration starts invisible and waits for the next refresh.
        if !self.update_all_keys {
            return;
        }

        let inward_planes = camera.inward_planes();
        let look = -camera.view.inverse().z_axis.truncate();
        // Tree spheres and sort keys stay in source Z-up coordinates.
        self.cull_trees(Vec3::new(look.x, look.z, look.y), |sphere| {
            let center = Vec4::new(sphere.center.x, sphere.center.z, sphere.center.y, 1.0);
            // A fallen crown can be a full trunk length from its root,
            // and low sun projects an upright tree up to 1.6 heights away.
            // Keep the caster while either can still reach the viewport.
            let radius = if camera.enhanced { 3.6 * sphere.radius } else { sphere.radius };
            !inward_planes.iter().any(|plane| plane.dot(center) < -radius)
        });
    }

    pub fn cull_trees(
        &mut self,
        camera_look_at_vector: Vec3,
        mut is_visible: impl FnMut(&TreeSphere) -> bool,
    ) {
        self.camera_look_at_vector = camera_look_at_vector;
        for tree in &mut self.trees {
            let mut update_key = false;
            let visible = is_visible(&tree.bounds);
            if visible != tree.visible {
                tree.visible = visible;
                self.anything_changed = true;
                if visible {
                    update_key = true;
                }
            }
            if update_key || (visible && self.update_all_keys) {
                tree.sort_key = tree.location.dot(self.camera_look_at_vector);
            }
        }
        self.update_all_keys = false;
    }

    pub fn cull_trees_from_camera_transform(
        &mut self,
        camera_transform: Mat4,
        is_visible: impl FnMut(&TreeSphere) -> bool,
    ) {
        self.cull_trees(-camera_transform.z_axis.truncate(), is_visible);
    }

    pub fn clear_all_trees(&mut self) {
        self.native_view = None;
        self.cpu_draw_generation = self.cpu_draw_generation.wrapping_add(1);
        self.last_motion_frame = None;
        self.simulation_frame = None;
        self.active_falls.clear();
        self.pending_landings.clear();
        self.trees.clear();
        self.bounds = TreeRegion2D::default();
        self.cur_num_tree_indices[0] = 0;
        self.cpu_vertices.clear();
        self.cpu_indices.clear();
        self.anything_changed = true;
        self.area_partition.fill(END_OF_PARTITION);
        self.tree_types.clear();
        self.pending_vertex_update_trees.clear();
        self.any_push_changed = false;
        self.num_tiles = 0;
        self.tile_locations.clear();
        self.source_tiles.clear();
        self.atlas_mips.clear();
        self.atlas_lod = 0;
        self.need_to_update_texture = false;
        self.pending_fx_events.clear();
    }

    pub fn add_tree_type(&mut self, data: TreeModuleData, bounds: TreeSphere) -> Option<usize> {
        if self.tree_types.len() >= MAX_TYPES {
            return Some(0);
        }
        self.need_to_update_texture = true;
        self.tree_types
            .push(TreeTypeInfo::from_module(data, bounds));
        Some(self.tree_types.len() - 1)
    }

    pub fn add_tree(
        &mut self,
        drawable_id: u32,
        location: Vec3,
        scale: f32,
        angle: f32,
        random_scale_amount: f32,
        data: TreeModuleData,
        base_bounds: TreeSphere,
    ) -> Option<usize> {
        let mut rng = DeterministicTreeRandom;
        self.add_tree_randomized(
            drawable_id,
            location,
            scale,
            angle,
            random_scale_amount,
            data,
            base_bounds,
            &mut rng,
        )
    }

    pub fn add_tree_randomized(
        &mut self,
        drawable_id: u32,
        location: Vec3,
        scale: f32,
        angle: f32,
        random_scale_amount: f32,
        data: TreeModuleData,
        base_bounds: TreeSphere,
        rng: &mut impl TreeRandom,
    ) -> Option<usize> {
        if self.trees.len() >= MAX_TREES || !self.initialized {
            return None;
        }

        let tree_type = self.tree_type_for(&data)
            .or_else(|| self.add_tree_type(data.clone(), base_bounds))?;
        self.add_tree_instance(
            drawable_id, location, scale, angle, random_scale_amount, tree_type, &data, rng,
        )
    }

    /// C++ addTreeType resolves the exact model before publishing a type.
    /// A model failure can use the first existing type. An empty buffer has
    /// no source mesh to draw.
    pub fn add_tree_from_model(
        &mut self,
        drawable_id: u32,
        location: Vec3,
        scale: f32,
        angle: f32,
        data: TreeModuleData,
        load_model: impl FnOnce(&str) -> Option<(TreeTypeMesh, Vec3, Option<f32>)>,
        rng: &mut impl TreeRandom,
    ) -> Option<usize> {
        if self.trees.len() >= MAX_TREES || !self.initialized {
            return None;
        }
        let tree_type = if let Some(index) = self.tree_type_for(&data) {
            index
        } else if self.tree_types.len() >= MAX_TYPES {
            0
        } else if let Some((mesh, offset, shadow_size)) = load_model(&data.model_name) {
            let sphere = ww3d_core::BoundingSphere::from_ordered_points(
                mesh.positions.iter().copied().map(Vec3::from_array),
            );
            let bounds = TreeSphere {
                center: offset + sphere.center,
                radius: sphere.radius,
            };
            let index = self.add_tree_type(data.clone(), bounds)?;
            let tree_type = &mut self.tree_types[index];
            tree_type.mesh = Some(mesh);
            tree_type.offset = offset;
            if let Some(shadow_size) = shadow_size {
                tree_type.shadow_size = shadow_size;
            }
            index
        } else {
            log::warn!("Unable to resolve tree model '{}'", data.model_name);
            let first = self.tree_types.first()?;
            first.mesh.as_ref()?;
            0
        };
        self.add_tree_instance(drawable_id, location, scale, angle, 0.0, tree_type, &data, rng)
    }

    fn tree_type_for(&self, data: &TreeModuleData) -> Option<usize> {
        self
            .tree_types
            .iter()
            .position(|existing| {
                existing
                    .data
                    .model_name
                    .eq_ignore_ascii_case(&data.model_name)
                    && existing
                        .data
                        .texture_name
                        .eq_ignore_ascii_case(&data.texture_name)
            })
    }

    fn add_tree_instance(
        &mut self,
        drawable_id: u32,
        location: Vec3,
        scale: f32,
        angle: f32,
        random_scale_amount: f32,
        tree_type: usize,
        data: &TreeModuleData,
        rng: &mut impl TreeRandom,
    ) -> Option<usize> {
        let random_scale = rng.real_range(1.0 - random_scale_amount, 1.0 + random_scale_amount);
        let final_scale = if random_scale_amount > 0.0 {
            scale * random_scale
        } else {
            scale
        };
        let mut entry = TreeEntry {
            location,
            scale: final_scale,
            sin: angle.sin(),
            cos: angle.cos(),
            tree_type: tree_type as i32,
            visible: false,
            drawable_id,
            first_index: 0,
            buffer_ndx: -1,
            sway_type: rng.int_range(0, MAX_SWAY_TYPES as i32 - 1),
            push_aside: 0.0,
            last_frame_updated: 0,
            push_aside_source: u32::MAX,
            push_aside_delta: 0.0,
            push_aside_cos: 1.0,
            push_aside_sin: 1.0,
            topple_state: W3DToppleState::Upright,
            ..TreeEntry::default()
        };
        entry.bounds = self.scaled_bounds(tree_type, location, entry.scale);

        if data.frames_to_move_outward > 2 || data.do_topple {
            let bucket = self.get_partition_bucket(location) as usize;
            entry.next_in_partition = self.area_partition[bucket];
            self.area_partition[bucket] = self.trees.len() as i16;
        }

        self.trees.push(entry);
        self.anything_changed = true;
        Some(self.trees.len() - 1)
    }

    pub fn update_tree_position(&mut self, drawable_id: u32, location: Vec3, angle: f32) -> bool {
        for i in 0..self.trees.len() {
            if self.trees[i].drawable_id == drawable_id {
                if self.trees[i].tree_type < 0 {
                    // A retired entry must never index the tree type array.
                    continue;
                }
                // Registration may repeat after a camera or scene refresh.
                // Once a fall starts the physics pose owns the root, including
                // its saved sink depth. Never replant it at the map height.
                if self.last_motion_frame.is_some()
                    && self.trees[i].topple_state != W3DToppleState::Upright
                {
                    return true;
                }
                self.trees[i].location = location;
                self.trees[i].sin = angle.sin();
                self.trees[i].cos = angle.cos();
                let tree_type = self.trees[i].tree_type as usize;
                self.trees[i].bounds = self.scaled_bounds(tree_type, location, self.trees[i].scale);
                self.anything_changed = true;
                return true;
            }
        }
        false
    }

    pub fn remove_tree(&mut self, drawable_id: u32) {
        for tree in &mut self.trees {
            if tree.drawable_id == drawable_id {
                tree.location = Vec3::ZERO;
                tree.tree_type = DELETED_TREE_TYPE;
                tree.bounds = TreeSphere::default();
                self.anything_changed = true;
            }
        }
    }

    pub fn remove_trees_for_construction(&mut self, geom: TreeConstructionGeometry) {
        for tree in &mut self.trees {
            if tree.tree_type < 0 {
                continue;
            }
            if geom.collides_with_tree_cylinder(tree.location) {
                tree.tree_type = DELETED_TREE_TYPE;
                self.anything_changed = true;
            }
        }
    }

    pub fn get_partition_bucket(&self, pos: Vec3) -> i32 {
        let mut x = pos.x;
        let mut y = pos.y;
        if x < self.bounds.lo.x {
            x = self.bounds.lo.x;
        }
        if y < self.bounds.lo.y {
            y = self.bounds.lo.y;
        }
        if x > self.bounds.hi.x {
            x = self.bounds.hi.x;
        }
        if y > self.bounds.hi.y {
            y = self.bounds.hi.y;
        }
        let x_index = ((x / (self.bounds.hi.x - self.bounds.lo.x))
            * (PARTITION_WIDTH_HEIGHT as f32 - 0.1))
            .floor() as i32;
        let y_index = ((y / (self.bounds.hi.y - self.bounds.lo.y))
            * (PARTITION_WIDTH_HEIGHT as f32 - 0.1))
            .floor() as i32;
        y_index * PARTITION_WIDTH_HEIGHT as i32 + x_index
    }

    pub fn push_aside_tree(
        &mut self,
        drawable_id: u32,
        pusher_pos: Vec3,
        pusher_direction: Vec2,
        pusher_id: u32,
        frame: u32,
    ) {
        for tree in &mut self.trees {
            if tree.drawable_id != drawable_id {
                continue;
            }
            let last_frame = tree.last_frame_updated;
            tree.last_frame_updated = frame;
            if tree.push_aside_source == pusher_id && tree.last_frame_updated - last_frame < 3 {
                return;
            }
            if tree.push_aside != 0.0 {
                return;
            }
            tree.push_aside_source = pusher_id;
            let delta = tree.location - pusher_pos;
            if pusher_direction.x * delta.y - pusher_direction.y * delta.x > 0.0 {
                tree.push_aside_cos = -pusher_direction.y;
                tree.push_aside_sin = pusher_direction.x;
            } else {
                tree.push_aside_cos = pusher_direction.y;
                tree.push_aside_sin = -pusher_direction.x;
            }
            self.any_push_changed = true;
            let tree_type = tree.tree_type as usize;
            let outward = self.tree_types[tree_type]
                .data
                .frames_to_move_outward
                .max(1);
            tree.push_aside_delta = 1.0 / outward as f32;
        }
    }

    pub fn begin_unit_move(&self, unit: TreeCollisionUnit, frame: u32) -> Option<TreeMoveCursor> {
        self.begin_unit_travel(unit, unit.position, frame)
    }

    /// A continuous move visits each tree bucket once, even when the
    /// entire trunk lies between two logic ticks. Pose placement remains
    /// a point query. Coordinates here are C++ XY with Z as height.
    pub fn begin_unit_travel(
        &self,
        unit: TreeCollisionUnit,
        start: Vec3,
        frame: u32,
    ) -> Option<TreeMoveCursor> {
        if unit.immobile {
            return None;
        }
        let mut radius = unit.major_radius;
        if unit.geometry_type == TreeGeometryType::Box && radius > unit.minor_radius {
            radius = unit.minor_radius;
        }
        radius += TREE_RADIUS_APPROX;
        let travel = unit.position - start;
        if !travel.is_finite() {
            return None;
        }
        let (x, y) = self.partition_min_indices(start.min(unit.position), radius);
        let (x_max, y_max) = self.partition_max_indices(start.max(unit.position), radius);
        if x >= x_max || y >= y_max {
            return None;
        }
        Some(TreeMoveCursor {
            start,
            travel,
            inverse_length_sq: travel.length_squared().max(f32::EPSILON).recip(),
            radius,
            x,
            y,
            y_min: y,
            x_max,
            y_max,
            next: END_OF_PARTITION,
            bucket_started: false,
            tail: None,
            frame,
        })
    }

    /// Resume only the post-FX source tail; also used when the driving actor
    /// was retired during FX and no further candidate may read that actor.
    pub fn finish_unit_move_fx(&mut self, cursor: &mut TreeMoveCursor) {
        if let Some((index, drawable)) = cursor.tail.take() {
            if let Some(tree) = self
                .trees
                .get_mut(index)
                .filter(|tree| tree.drawable_id == drawable)
            {
                self.any_push_changed = true;
                tree.matrix = Mat4::from_translation(tree.location);
                cursor.next = tree.next_in_partition;
            } else {
                cursor.next = END_OF_PARTITION;
            }
        }
    }

    /// Stops precisely at FXList::doFXPos, before the matrix/change tail and
    /// before reading the next tree. Caller must execute FX then reborrow.
    pub fn advance_unit_move(
        &mut self,
        cursor: &mut TreeMoveCursor,
        unit: TreeCollisionUnit,
    ) -> Option<TreeFxEvent> {
        self.finish_unit_move_fx(cursor);
        loop {
            if cursor.x >= cursor.x_max {
                return None;
            }
            if !cursor.bucket_started {
                let bucket = cursor.x + PARTITION_WIDTH_HEIGHT as i32 * cursor.y;
                cursor.next = usize::try_from(bucket)
                    .ok()
                    .and_then(|i| self.area_partition.get(i))
                    .copied()
                    .unwrap_or(END_OF_PARTITION);
                cursor.bucket_started = true;
            }
            if cursor.next == END_OF_PARTITION {
                cursor.y += 1;
                if cursor.y >= cursor.y_max {
                    cursor.y = cursor.y_min;
                    cursor.x += 1;
                }
                cursor.bucket_started = false;
                continue;
            }
            let index = cursor.next as usize;
            let Some(tree) = self.trees.get(index) else {
                cursor.next = END_OF_PARTITION;
                continue;
            };
            cursor.next = tree.next_in_partition;
            if tree.tree_type < 0 || tree.topple_state != W3DToppleState::Upright {
                continue;
            }
            let offset = tree.location - cursor.start;
            let t = (offset.dot(cursor.travel) * cursor.inverse_length_sq).clamp(0.0, 1.0);
            let closest = cursor.start + cursor.travel * t;
            let side = tree.location - closest;
            let radius_sq = cursor.radius * cursor.radius;
            if side.length_squared() >= radius_sq {
                continue;
            }
            let tree_type = tree.tree_type as usize;
            if unit.crusher_level > 1 && self.tree_types[tree_type].data.do_topple {
                // Use the approach side of the trunk. The final vehicle
                // position can be well beyond it and reverse the fall.
                let direction = if cursor.travel == Vec3::ZERO {
                    (tree.location - unit.position).with_z(0.0)
                } else {
                    let lead = ((radius_sq - side.length_squared()) * cursor.inverse_length_sq).sqrt();
                    (side + cursor.travel * lead).with_z(0.0)
                };
                if let Some(event) = self.prepare_toppling_force_by_index(
                    index,
                    direction,
                    0.0,
                    W3D_TOPPLE_OPTIONS_NONE,
                ) {
                    cursor.tail = Some((index, self.trees[index].drawable_id));
                    return Some(event);
                }
            } else if self.tree_types[tree_type].data.frames_to_move_outward > 1 {
                self.push_aside_tree(
                    tree.drawable_id,
                    closest,
                    unit.direction_2d,
                    unit.object_id,
                    cursor.frame,
                );
            }
        }
    }

    pub fn unit_moved(&mut self, unit: TreeCollisionUnit, frame: u32) {
        let Some(mut cursor) = self.begin_unit_move(unit, frame) else {
            return;
        };
        while let Some(event) = self.advance_unit_move(&mut cursor, unit) {
            self.pending_fx_events.push(event);
        }
    }

    /// Optimized trees have no gameplay Object. Visit only occupied tree links
    /// in the blast rectangle. The caller owns the force and cover policy.
    pub fn apply_radial_load(
        &mut self,
        origin: Vec3,
        radius: f32,
        mut speed_at: impl FnMut(Vec3, f32) -> Option<f32>,
    ) {
        if self.trees.is_empty() || !origin.is_finite() || !radius.is_finite() || radius <= 0. {
            return;
        }
        let (x0, y0) = self.partition_min_indices(origin, radius);
        let (x1, y1) = self.partition_max_indices(origin, radius);
        for y in y0..y1 {
            for x in x0..x1 {
                let bucket = x + y * PARTITION_WIDTH_HEIGHT as i32;
                let Some(&head) = self.area_partition.get(bucket as usize) else { continue };
                let mut link = head;
                while link != END_OF_PARTITION {
                    let index = link as usize;
                    let Some(tree) = self.trees.get(index) else { break };
                    link = tree.next_in_partition;
                    let away = (tree.location - origin).with_z(0.);
                    if tree.tree_type < 0 || tree.topple_state != W3DToppleState::Upright
                        || !self.tree_types[tree.tree_type as usize].data.do_topple
                        || away.length_squared() >= radius * radius
                    {
                        continue;
                    }
                    if let Some(speed) = speed_at(tree.location, tree.bounds.radius) {
                        let direction = if away.length_squared() > 1e-6 { away } else { Vec3::X };
                        self.apply_toppling_force_by_index(index, direction, speed, W3D_TOPPLE_OPTIONS_NONE);
                    }
                }
            }
        }
    }

    pub fn apply_toppling_force(
        &mut self,
        drawable_id: u32,
        topple_direction: Vec3,
        topple_speed: f32,
        options: u32,
    ) -> bool {
        let Some(index) = self
            .trees
            .iter()
            .position(|tree| tree.drawable_id == drawable_id)
        else {
            return false;
        };
        self.apply_toppling_force_by_index(index, topple_direction, topple_speed, options)
    }

    /// Enhanced gameplay owns the fall clock, even off camera. Only emit
    /// the first downward sweep. The saved options word keeps bounces inert.
    pub fn step_falling_trees(
        &mut self,
        frame: u32,
        mut sweep: impl FnMut(&TreeEntry) -> Option<f32>,
    ) {
        const LANDED: u32 = 1 << 31;
        let first = self.simulation_frame.is_none();
        if self.simulation_frame.replace(frame) == Some(frame) {
            return;
        }
        let mut active = std::mem::take(&mut self.active_falls);
        active.retain(|&index| {
            let tree = &mut self.trees[index];
            if tree.tree_type < 0 || tree.topple_state == W3DToppleState::Down {
                return false;
            }
            // Enhanced saves carry the hinge pose but no accumulated angle.
            if first && tree.angular_accumulation == 0. {
                tree.angular_accumulation = tree.matrix.z_axis.z.clamp(-1., 1.).acos();
            }
            if tree.topple_state == W3DToppleState::Fogged {
                tree.topple_state = W3DToppleState::Falling;
            }
            let braced = tree.options & TREE_BRACED != 0;
            if braced {
                if (frame ^ index as u32) & 7 != 0 { return true; }
                tree.angular_velocity = tree.angular_acceleration.max(0.002);
            }
            if tree.options & LANDED == 0 && tree.angular_velocity > 0. {
                if let Some(angle) = sweep(tree) {
                    let delta = angle - tree.angular_accumulation;
                    if !braced || delta.abs() > 1e-5 {
                        pre_rotate_topple_matrix(tree, delta, true);
                        tree.angular_accumulation = angle;
                        self.any_push_changed = true;
                        self.pending_landings.push(index);
                    }
                    tree.options |= TREE_BRACED;
                    tree.angular_velocity = 0.;
                    return true;
                }
                tree.options &= !TREE_BRACED;
                if tree.angular_accumulation + tree.angular_velocity >= ANGULAR_LIMIT {
                    tree.options |= LANDED;
                }
            }
            self.any_push_changed = true;
            self.update_toppling_tree(index, TreeShroudStatus::Clear);
            if self.trees[index].topple_state == W3DToppleState::Down {
                self.pending_landings.push(index);
            }
            self.trees[index].topple_state == W3DToppleState::Falling
        });
        self.active_falls = active;
    }

    pub fn update_toppling_tree(&mut self, index: usize, shroud: TreeShroudStatus) {
        if let Some(event) = self.prepare_toppling_tree(index, shroud) {
            self.pending_fx_events.push(event);
        }
    }
    fn prepare_toppling_tree(
        &mut self,
        index: usize,
        shroud: TreeShroudStatus,
    ) -> Option<TreeFxEvent> {
        if index >= self.trees.len()
            || self.trees[index].topple_state == W3DToppleState::Upright
            || self.trees[index].topple_state == W3DToppleState::Down
        {
            return None;
        }

        let data = self.tree_types[self.trees[index].tree_type as usize]
            .data
            .clone();
        if shroud == TreeShroudStatus::Fogged {
            self.trees[index].topple_state = W3DToppleState::Fogged;
            return None;
        }
        // A fall already observed by the player keeps its last visible pose
        // under fog. Resume it on reveal without a snap or premature deletion.
        if self.last_motion_frame.is_some()
            && self.trees[index].topple_state == W3DToppleState::Fogged
            && self.trees[index].angular_accumulation > 0.0
        {
            self.trees[index].topple_state = W3DToppleState::Falling;
        }
        if self.trees[index].topple_state == W3DToppleState::Fogged {
            self.trees[index].angular_velocity = 0.0;
            self.trees[index].topple_state = W3DToppleState::Down;
            let remaining = ANGULAR_LIMIT - self.trees[index].angular_accumulation;
            pre_rotate_topple_matrix(&mut self.trees[index], remaining, self.last_motion_frame.is_some());
            self.trees[index].angular_accumulation = ANGULAR_LIMIT;
            if data.kill_when_toppled {
                self.trees[index].sink_frames_left = 0;
            }
            return None;
        }

        const VELOCITY_BOUNCE_LIMIT: f32 = 0.01;
        const VELOCITY_BOUNCE_SOUND_LIMIT: f32 = 0.03;
        let mut cur_vel_to_use = self.trees[index].angular_velocity;
        if self.trees[index].angular_accumulation + cur_vel_to_use > ANGULAR_LIMIT {
            cur_vel_to_use = ANGULAR_LIMIT - self.trees[index].angular_accumulation;
        }
        let enhanced = self.simulation_frame.is_some() || self.last_motion_frame.is_some();
        if enhanced {
            cur_vel_to_use = cur_vel_to_use.max(-self.trees[index].angular_accumulation);
        }
        pre_rotate_topple_matrix(&mut self.trees[index], cur_vel_to_use, enhanced);
        self.trees[index].angular_accumulation += cur_vel_to_use;
        if self.trees[index].angular_accumulation >= ANGULAR_LIMIT
            && self.trees[index].angular_velocity > 0.0
        {
            self.trees[index].angular_velocity *= -data.bounce_velocity_percent;
            if enhanced {
                // Limit spring-back to roughly six degrees, including the
                // first discrete tick. Without acceleration there is no return.
                let tree = &mut self.trees[index];
                let a = tree.angular_acceleration.max(0.);
                let rebound = ((2. * a * 0.10).sqrt() - 0.5 * a).clamp(0., 0.045);
                // Discrete integration can gain up to two velocity
                // increments crossing the contact plane on a round trip.
                tree.angular_velocity = (tree.angular_velocity + 2. * a).clamp(-rebound, 0.);
            }
            if self.trees[index].options & W3D_TOPPLE_OPTIONS_NO_BOUNCE != 0
                || self.trees[index].angular_velocity.abs() < VELOCITY_BOUNCE_LIMIT
            {
                self.trees[index].angular_velocity = 0.0;
                self.trees[index].topple_state = W3DToppleState::Down;
                if data.kill_when_toppled {
                    // Count the rest in the saved countdown so a reload cannot
                    // restart it. Enhanced keeps offscreen falls in sync.
                    let rest = if enhanced { FALLEN_REST_TICKS } else { 0 };
                    self.trees[index].sink_frames_left = data.sink_frames.saturating_add(rest);
                }
            } else if self.trees[index].angular_velocity.abs() >= VELOCITY_BOUNCE_SOUND_LIMIT
                && self.trees[index].options & W3D_TOPPLE_OPTIONS_NO_FX == 0
            {
                if let Some(fx_name) = data.bounce_fx {
                    let position = self.trees[index].matrix.transform_point3(Vec3::new(
                        0.0,
                        0.0,
                        3.0 * TREE_RADIUS_APPROX,
                    ));
                    return Some(TreeFxEvent {
                        kind: TreeFxKind::Bounce,
                        fx_name,
                        position,
                    });
                }
            }
        } else {
            self.trees[index].angular_velocity += self.trees[index].angular_acceleration;
        }
        None
    }

    /// Match the logic clock in enhanced views. Bound catch-up after discontinuities.
    /// A repeat still needs a valid draw receipt, but must not advance a fall twice.
    pub(super) fn begin_timed_cpu_draw(&mut self, frame: u32, pause: bool) -> TreeCpuDrawCursor {
        let elapsed = self.last_motion_frame.replace(frame)
            .and_then(|old| frame.checked_sub(old)).unwrap_or(1).min(generals_sim::time::LOGIC_HZ);
        self.begin_motion_passes(if pause { 0 } else { elapsed })
    }

    pub fn begin_cpu_draw(&mut self, pause: bool) -> TreeCpuDrawCursor {
        self.last_motion_frame = None;
        self.simulation_frame = None;
        self.begin_motion_passes(u32::from(!pause))
    }

    fn begin_motion_passes(&mut self, passes: u32) -> TreeCpuDrawCursor {
        let pause = passes == 0;
        self.is_terrain_pass = false;
        self.cpu_draw_generation = self.cpu_draw_generation.wrapping_add(1);
        // A fresh cursor supersedes any abandoned callback walk; keep the
        // allocation while dropping its stale pending ranges.
        self.pending_vertex_update_trees.clear();
        if pause && self.any_push_changed {
            self.pending_vertex_update_trees.extend(
                self.trees
                    .iter()
                    .enumerate()
                    .filter(|(_, tree)| tree.visible && tree.buffer_ndx >= 0)
                    .map(|(index, _)| index),
            );
            self.pending_landings.clear();
        } else {
            // Resting trees skip motion uploads. Publish their final pose once.
            self.pending_vertex_update_trees.append(&mut self.pending_landings);
        }
        TreeCpuDrawCursor {
            next: 0,
            remaining_passes: passes.saturating_sub(1),
            first_pass: true,
            paused: pause,
            owner_address: self as *const Self as usize,
            generation: self.cpu_draw_generation,
            complete: pause,
            birth: std::sync::Arc::downgrade(&self.birth.0),
        }
    }
    pub fn finish_cpu_draw(
        &self,
        cursor: TreeCpuDrawCursor,
    ) -> Result<TreeCpuDrawReceipt, &'static str> {
        if !cursor
            .birth
            .ptr_eq(&std::sync::Arc::downgrade(&self.birth.0))
            || cursor.owner_address != self as *const Self as usize
            || cursor.generation != self.cpu_draw_generation
            || !cursor.complete
        {
            return Err("CPU tree draw completion is absent, stale or belongs to another buffer");
        }
        Ok(TreeCpuDrawReceipt {
            owner_address: cursor.owner_address,
            generation: cursor.generation,
            birth: cursor.birth,
        })
    }
    pub fn validate_cpu_draw_receipt(
        &self,
        receipt: &TreeCpuDrawReceipt,
    ) -> Result<(), &'static str> {
        if !receipt
            .birth
            .ptr_eq(&std::sync::Arc::downgrade(&self.birth.0))
            || receipt.owner_address != self as *const Self as usize
            || receipt.generation != self.cpu_draw_generation
        {
            return Err("CPU tree draw receipt belongs to another buffer or draw");
        }
        Ok(())
    }
    pub fn advance_cpu_draw(
        &mut self,
        cursor: &mut TreeCpuDrawCursor,
        shroud: impl Fn(&TreeEntry) -> TreeShroudStatus,
    ) -> Option<TreeFxEvent> {
        match self.try_advance_cpu_draw(cursor, |tree| {
            Ok::<_, std::convert::Infallible>(shroud(tree))
        }) {
            Ok(value) => value,
            Err(never) => match never {},
        }
    }
    pub fn try_advance_cpu_draw<E>(
        &mut self,
        cursor: &mut TreeCpuDrawCursor,
        shroud: impl Fn(&TreeEntry) -> Result<TreeShroudStatus, E>,
    ) -> Result<Option<TreeFxEvent>, E> {
        assert!(
            cursor
                .birth
                .ptr_eq(&std::sync::Arc::downgrade(&self.birth.0)),
            "tree draw requires the same receiving buffer birth"
        );
        assert_eq!(
            cursor.owner_address, self as *const Self as usize,
            "tree draw requires its receiving buffer"
        );
        assert_eq!(
            cursor.generation, self.cpu_draw_generation,
            "tree draw was reset or superseded during callback"
        );
        if cursor.paused {
            return Ok(None);
        }
        loop {
            if cursor.next >= self.trees.len() {
                if cursor.remaining_passes == 0 {
                    break;
                }
                cursor.remaining_passes -= 1;
                cursor.first_pass = false;
                cursor.next = 0;
                continue;
            }
            let index = cursor.next;
            cursor.next += 1;
            let tree_type = self.trees[index].tree_type;
            if tree_type < 0 {
                continue;
            }
            // A fallen trunk at rest has no new vertices to upload. On a
            // catch-up draw include it if sinking starts within this batch.
            if self.trees[index].topple_state == W3DToppleState::Down {
                let data = &self.tree_types[tree_type as usize].data;
                if !data.kill_when_toppled {
                    continue;
                }
                if self.trees[index].sink_frames_left > data.sink_frames.saturating_add(cursor.remaining_passes) {
                    self.trees[index].sink_frames_left -= 1;
                    continue;
                }
            }
            if self.simulation_frame.is_some()
                && self.trees[index].topple_state == W3DToppleState::Falling
                && self.trees[index].options & TREE_BRACED != 0
            {
                continue;
            }
            let tree_is_vertex_moving = self.trees[index].topple_state != W3DToppleState::Upright
                || self.trees[index].push_aside_delta != 0.0;
            if tree_is_vertex_moving {
                self.any_push_changed = true;
                if cursor.first_pass && self.trees[index].visible && self.trees[index].buffer_ndx >= 0 {
                    self.queue_tree_vertex_update(index);
                }
            }
            match self.trees[index].topple_state {
                W3DToppleState::Falling | W3DToppleState::Fogged => {
                    if self.simulation_frame.is_some() {
                        continue;
                    }
                    let status = shroud(&self.trees[index])?;
                    if let Some(event) = self.prepare_toppling_tree(index, status) {
                        return Ok(Some(event));
                    }
                }
                W3DToppleState::Down => {
                    let data = &self.tree_types[tree_type as usize].data;
                    if data.kill_when_toppled {
                        if self.trees[index].sink_frames_left == 0 {
                            self.trees[index].tree_type = DELETED_TREE_TYPE;
                            self.anything_changed = true;
                            continue;
                        }
                        if self.trees[index].sink_frames_left > data.sink_frames {
                            self.trees[index].sink_frames_left -= 1;
                            continue;
                        }
                        self.trees[index].sink_frames_left -= 1;
                        self.trees[index].location.z -=
                            data.sink_distance / data.sink_frames.max(1) as f32;
                        set_matrix_translation(&mut self.trees[index]);
                    }
                }
                _ if self.trees[index].push_aside_delta != 0.0 => {
                    self.trees[index].push_aside += self.trees[index].push_aside_delta;
                    let data = &self.tree_types[tree_type as usize].data;
                    if self.trees[index].push_aside >= 1.0 {
                        self.trees[index].push_aside_delta =
                            -1.0 / data.frames_to_move_inward.max(1) as f32;
                    } else if self.trees[index].push_aside <= 0.0 {
                        self.trees[index].push_aside_delta = 0.0;
                        self.trees[index].push_aside = 0.0;
                    }
                }
                _ => {}
            }
        }
        cursor.complete = true;
        Ok(None)
    }
    pub fn tick_cpu(&mut self, pause: bool, shroud: impl Fn(&TreeEntry) -> TreeShroudStatus) {
        let mut cursor = self.begin_cpu_draw(pause);
        while let Some(event) = self.advance_cpu_draw(&mut cursor, &shroud) {
            self.pending_fx_events.push(event);
        }
    }

    pub fn update_sway(&mut self, info: BreezeInfo, rng: &mut impl TreeRandom) {
        for i in 0..NUM_SWAY_ENTRIES {
            let factor =
                (i as f32 * 2.0 * std::f32::consts::PI / (NUM_SWAY_ENTRIES as f32 + 1.0)).cos();
            let angle = info.lean + info.intensity * factor;
            let s = angle.sin();
            let c = angle.cos();
            self.sway_offsets[i] =
                Vec3::new(info.direction_vec.x * s, info.direction_vec.y * s, c - 1.0);
        }

        let delta = info.randomness * 0.5;
        for tree in &mut self.trees {
            tree.sway_type = 1 + rng.int_range(0, MAX_SWAY_TYPES as i32 - 1);
        }
        for i in 0..MAX_SWAY_TYPES {
            self.cur_sway_step[i] = NUM_SWAY_ENTRIES as f32 / info.breeze_period.max(1) as f32;
            self.cur_sway_step[i] *= rng.real_range(1.0 - delta, 1.0 + delta);
            if self.cur_sway_step[i] < 0.0 {
                self.cur_sway_step[i] = 0.0;
            }
            self.cur_sway_offset[i] = 0.0;
            self.cur_sway_factor[i] = rng.real_range(1.0 - delta, 1.0 + delta);
        }
        self.cur_sway_version = info.breeze_version;
        self.last_sway_frame = None;
    }

    /// Enhanced views share one logic clock across repeated draws. An
    /// observation after a rewind starts a new interval, never a huge jump.
    pub(super) fn sway_at_frame(&mut self, frame: u32, paused: bool) -> Option<TreeSwayGpuUniform> {
        let previous = self.last_sway_frame.replace(frame);
        if paused || previous == Some(frame) {
            return None;
        }
        let elapsed = previous.and_then(|last| frame.checked_sub(last)).unwrap_or(1);
        let period = (NUM_SWAY_ENTRIES - 1) as f32;
        for (offset, step) in self.cur_sway_offset.iter_mut().zip(self.cur_sway_step) {
            *offset = (*offset + elapsed as f32 * step).rem_euclid(period);
        }
        Some(self.sway_uniform())
    }

    /// Advance the C++ `drawTrees` phase once and return its ten interpolated
    /// sway vectors for the receiving tree shader's compact uniform.
    pub(super) fn advance_classic_sway(&mut self) -> TreeSwayGpuUniform {
        self.last_sway_frame = None;
        let period = (NUM_SWAY_ENTRIES - 1) as f32;
        for (offset, step) in self.cur_sway_offset.iter_mut().zip(self.cur_sway_step) {
            *offset += step;
            if *offset > period {
                *offset -= period;
            }
        }
        self.sway_uniform()
    }

    pub(super) fn sway_uniform(&self) -> TreeSwayGpuUniform {
        let mut factors = [[0.0; 4]; MAX_SWAY_TYPES];
        for (index, factor) in factors.iter_mut().enumerate() {
            let base = self.cur_sway_offset[index].floor();
            if !(0.0..(NUM_SWAY_ENTRIES - 1) as f32).contains(&base) {
                continue;
            }
            let fraction = self.cur_sway_offset[index] - base;
            let base = base as usize;
            let wave = (self.sway_offsets[base] * (1.0 - fraction)
                + self.sway_offsets[base + 1] * fraction)
                * self.cur_sway_factor[index];
            *factor = [wave.x, wave.y, wave.z, 0.0];
        }
        TreeSwayGpuUniform { factors }
    }

    pub fn save_records(&self) -> Vec<TreeSaveRecord> {
        self.trees
            .iter()
            .map(|tree| {
                let (model_name, model_texture) = if tree.tree_type != DELETED_TREE_TYPE {
                    let tree_type = &self.tree_types[tree.tree_type as usize];
                    (
                        tree_type.data.model_name.clone(),
                        tree_type.data.texture_name.clone(),
                    )
                } else {
                    (String::new(), String::new())
                };
                TreeSaveRecord {
                    model_name,
                    model_texture,
                    location: tree.location,
                    scale: tree.scale,
                    sin: tree.sin,
                    cos: tree.cos,
                    drawable_id: tree.drawable_id,
                    angular_velocity: tree.angular_velocity,
                    angular_acceleration: tree.angular_acceleration,
                    topple_direction: tree.topple_direction,
                    topple_state: tree.topple_state,
                    angular_accumulation: tree.angular_accumulation,
                    options: tree.options,
                    matrix: tree.matrix,
                    sink_frames_left: tree.sink_frames_left,
                }
            })
            .collect()
    }

    pub fn load_records(&mut self, records: &[TreeSaveRecord]) {
        self.load_records_with_rng(records, &mut DeterministicTreeRandom);
    }

    /// Restore the source records over the receiving map's authored tree types.
    pub fn load_records_with_rng(&mut self, records: &[TreeSaveRecord], rng: &mut impl TreeRandom) {
        self.do_full_update();
        self.cpu_draw_generation = self.cpu_draw_generation.wrapping_add(1);
        self.last_motion_frame = None;
        self.simulation_frame = None;
        self.active_falls.clear();
        self.pending_landings.clear();
        self.trees.clear();
        self.area_partition.fill(END_OF_PARTITION);
        self.cur_num_tree_vertices = [0; MAX_BUFFERS];
        self.cur_num_tree_indices = [0; MAX_BUFFERS];

        for record in records {
            if !self.initialized || self.trees.len() >= MAX_TREES {
                break;
            }
            let Some(tree_type) = self.tree_types.iter().position(|existing| {
                existing
                    .data
                    .model_name
                    .eq_ignore_ascii_case(&record.model_name)
                    && existing
                        .data
                        .texture_name
                        .eq_ignore_ascii_case(&record.model_texture)
            }) else {
                continue;
            };
            let data = self.tree_types[tree_type].data.clone();
            // C++ xfer reads the saved sine/cosine but calls addTree with
            // yaw and random scale fixed at zero. Both client RNG calls remain.
            let Some(index) = self.add_tree_instance(
                record.drawable_id,
                record.location,
                record.scale,
                0.0,
                0.0,
                tree_type,
                &data,
                rng,
            ) else {
                continue;
            };
            let tree = &mut self.trees[index];
            tree.angular_acceleration = record.angular_acceleration;
            tree.angular_velocity = record.angular_velocity;
            tree.topple_direction = record.topple_direction;
            tree.topple_state = record.topple_state;
            tree.options = record.options;
            tree.matrix = record.matrix;
            if matches!(tree.topple_state, W3DToppleState::Falling | W3DToppleState::Fogged) {
                self.active_falls.push(index);
            }
            tree.sink_frames_left = record.sink_frames_left;
        }
        self.anything_changed = true;
    }

    /// C++ `W3DTreeBuffer::loadTreesInVertexAndIndexBuffers`.
    ///
    /// Fills the CPU VB/IB with `doLighting` on every vertex when `doVertexLighting`
    /// is true (live C++ path; POINT dynamic lights stay `#if 0`).
    pub fn load_trees_in_vertex_and_index_buffers(&mut self, object_lighting: &[TreeObjectLight]) {
        if !self.initialized {
            return;
        }
        if !self.anything_changed {
            return;
        }
        self.anything_changed = false;

        self.cpu_vertices.clear();
        self.cpu_indices.clear();
        self.cur_num_tree_vertices = [0; MAX_BUFFERS];
        self.cur_num_tree_indices = [0; MAX_BUFFERS];

        let tex_w = self.texture_width.max(1) as f32;
        let tex_h = self.texture_height.max(1) as f32;
        let mut cur_tree = 0usize;
        let num_trees = self.trees.len();

        for b_ndx in 0..MAX_BUFFERS {
            self.cur_num_tree_vertices[b_ndx] = 0;
            self.cur_num_tree_indices[b_ndx] = 0;
            if cur_tree >= num_trees {
                break;
            }

            while cur_tree < num_trees {
                let type_idx = self.trees[cur_tree].tree_type;
                if type_idx < 0 {
                    cur_tree += 1;
                    continue;
                }
                if !self.trees[cur_tree].visible {
                    cur_tree += 1;
                    continue;
                }
                let type_idx = type_idx as usize;
                let Some(tree_type) = self.tree_types.get(type_idx) else {
                    cur_tree += 1;
                    continue;
                };
                let Some(mesh) = tree_type.mesh.as_ref() else {
                    cur_tree += 1;
                    continue;
                };

                let the_sin = self.trees[cur_tree].sin;
                let the_cos = self.trees[cur_tree].cos;
                let tile_width = tree_type.tile_width;
                let half_tile = tree_type.half_tile;
                let texture_origin = tree_type.texture_origin;
                let darkening = tree_type.data.darkening;
                let emissive = mesh.emissive;
                let num_vertex = mesh.positions.len();
                let num_index = mesh.polygons.len();

                if self.cur_num_tree_vertices[b_ndx] as usize + num_vertex + 2 >= MAX_TREE_VERTEX {
                    break;
                }
                if self.cur_num_tree_indices[b_ndx] as usize + 3 * num_index + 6 >= MAX_TREE_INDEX {
                    break;
                }

                let mut do_vertex_lighting = true;
                let mut shared_diffuse = 0u32;
                let enhanced = self.last_motion_frame.is_some();
                let root = self.trees[cur_tree].location;
                let tint = if enhanced {
                    // Stable per stand and per tree. Never consume simulation RNG.
                    (root.x * 0.071 + root.y * 0.053).sin() * 0.045
                        + (root.x * 1.731 - root.y * 2.173).sin() * 0.032
                } else { 0. };
                if mesh.normals.is_none() && !enhanced {
                    do_vertex_lighting = false;
                    shared_diffuse =
                        do_lighting([0.0, 0.0, 1.0], object_lighting, emissive, 0xFFFF_FFFF, 1.0);
                }

                let start_vertex = self.cur_num_tree_vertices[b_ndx];
                self.trees[cur_tree].first_index = start_vertex;
                self.trees[cur_tree].buffer_ndx = b_ndx as i32;

                let mut u_scale = tile_width as f32 * TILE_PIXEL_EXTENT as f32 / tex_w;
                let mut v_scale = tile_width as f32 * TILE_PIXEL_EXTENT as f32 / tex_h;
                let u_offset = texture_origin.0 as f32 / tex_w;
                let mut v_offset = texture_origin.1 as f32 / tex_h;
                if half_tile {
                    u_scale *= 0.5;
                    v_scale *= 0.5;
                    v_offset += (TILE_PIXEL_EXTENT as f32 / 2.0) / tex_h;
                }

                let push_aside = self.trees[cur_tree].push_aside;
                let sway_type = self.trees[cur_tree].sway_type as f32;

                for i in 0..num_vertex {
                    if self.cur_num_tree_vertices[b_ndx] as usize >= MAX_TREE_VERTEX {
                        break;
                    }
                    let uv = mesh.uvs.get(i).copied().unwrap_or([0.0, 0.0]);
                    let mut u = uv[0];
                    let mut v = uv[1];
                    if u > 1.0 {
                        u = 1.0;
                    }
                    if u < 0.0 {
                        u = 0.0;
                    }
                    if v > 1.0 {
                        v = 1.0;
                    }
                    if v < 0.0 {
                        v = 0.0;
                    }

                    let p = mesh.positions[i];
                    let (v_loc, fall) = tree_vertex_pose(
                        &self.trees[cur_tree], tree_type, p, self.last_motion_frame.is_some(),
                    );

                    let diffuse = if do_vertex_lighting {
                        let mut normal = [0.0, 0.0, 1.0];
                        if let Some(normals) = mesh.normals.as_ref() {
                            if let Some(n) = normals.get(i) {
                                normal = [
                                    n[0] * the_cos - n[1] * the_sin,
                                    n[1] * the_cos + n[0] * the_sin,
                                    n[2],
                                ];
                            }
                        }
                        if enhanced {
                            // Light the crown as a volume. Flat crossed leaf cards
                            // otherwise alternate between dark and bright planes.
                            let extent = tree_type.bounds.radius.max(0.01);
                            let offset = (Vec3::from_array(p) - tree_type.bounds.center) / extent;
                            let outward = Vec3::new(
                                offset.x * the_cos - offset.y * the_sin,
                                offset.y * the_cos + offset.x * the_sin,
                                0.45 + offset.z * 0.75,
                            ).normalize_or_zero();
                            let weight = ((fall[1] - 0.12) * 3.0).clamp(0., 1.) * 0.81;
                            normal = Vec3::from_array(normal).lerp(outward, weight)
                                .normalize_or_zero().to_array();
                        }
                        let vertex_diffuse = mesh
                            .colors
                            .as_ref()
                            .and_then(|colors| colors.get(i).copied())
                            .unwrap_or(0xFFFF_FFFF);
                        let color = do_lighting(normal, object_lighting, emissive, vertex_diffuse, 1.0);
                        if enhanced {
                            let [b, g, r, a] = color.to_le_bytes();
                            let warmth = tint * fall[1];
                            u32::from_le_bytes([
                                (b as f32 * (1. - warmth)) as u8, g,
                                (r as f32 * (1. + warmth)) as u8, a,
                            ])
                        } else { color }
                    } else {
                        shared_diffuse
                    };

                    self.cpu_vertices.push(TreeVertexXyznduv1 {
                        fall,
                        x: v_loc.x,
                        y: v_loc.y,
                        z: v_loc.z,
                        nx: sway_type,
                        ny: 1.0 - darkening * push_aside,
                        nz: self.trees[cur_tree].location.z,
                        diffuse,
                        u1: u * u_scale + u_offset,
                        v1: v * v_scale + v_offset,
                    });
                    self.cur_num_tree_vertices[b_ndx] += 1;
                }

                for poly in &mesh.polygons {
                    if self.cur_num_tree_indices[b_ndx] + 4 > MAX_TREE_INDEX as i32 {
                        break;
                    }
                    self.cpu_indices.push(start_vertex as u16 + poly[0]);
                    self.cpu_indices.push(start_vertex as u16 + poly[1]);
                    self.cpu_indices.push(start_vertex as u16 + poly[2]);
                    self.cur_num_tree_indices[b_ndx] += 3;
                }

                cur_tree += 1;
            }
        }
    }

    fn refresh_tree_texture_sources(
        &mut self,
        read_virtual_file: &mut impl FnMut(&str) -> Option<Vec<u8>>,
    ) {
        let mut textures = HashMap::new();
        let mut images = Vec::new();
        for tree in &self.tree_types {
            let name = tree.data.texture_name.as_str();
            if name.is_empty() {
                continue;
            }
            // An absent texture is shared by all tree types using its name
            // just like a successfully decoded texture.
            if let std::collections::hash_map::Entry::Vacant(entry) =
                textures.entry(name.to_ascii_lowercase())
            {
                let source = load_tree_texture_source(name, read_virtual_file);
                if let Some((header, _)) = &source {
                    images.push(TreeTileImageSpec {
                        texture_name: name.to_owned(),
                        header: *header,
                    });
                } else {
                    log::warn!("Tree texture '{name}' is missing or invalid");
                }
                entry.insert(source);
            }
        }
        self.update_texture(&images);
        for tree in &self.tree_types {
            if tree.num_tiles == 0 {
                continue;
            }
            let Some(Some((_, tiles))) = textures.remove(&tree.data.texture_name.to_ascii_lowercase())
            else {
                continue;
            };
            let start = tree.first_tile as usize;
            let end = start + tree.num_tiles as usize;
            for (destination, tile) in self.source_tiles[start..end].iter_mut().zip(tiles) {
                *destination = tile;
            }
        }
    }

    /// Update the admitted mover ranges using C++ `updateVertexBuffer`.
    pub(super) fn update_moving_tree_vertex_ranges(&mut self) -> Vec<TreeVertexRangeUpdate> {
        let mut updates = Vec::with_capacity(self.pending_vertex_update_trees.len());
        for pending_index in 0..self.pending_vertex_update_trees.len() {
            let tree_index = self.pending_vertex_update_trees[pending_index];
            let Some(tree) = self.trees.get(tree_index) else {
                continue;
            };
            if tree.tree_type < 0 || !tree.visible || tree.buffer_ndx < 0 {
                continue;
            }
            let Some(tree_type) = self.tree_types.get(tree.tree_type as usize) else {
                continue;
            };
            let Some(mesh) = tree_type.mesh.as_ref() else {
                continue;
            };
            let first_vertex = tree.first_index as usize;
            let Some(end_vertex) = first_vertex.checked_add(mesh.positions.len()) else {
                continue;
            };
            if end_vertex > self.cpu_vertices.len() {
                continue;
            }
            // A queued branch can reach rest during the last pass. Enhanced
            // must upload that last pose or it snaps back on the next recull.
            if self.last_motion_frame.is_none()
                && tree.topple_state == W3DToppleState::Upright && tree.push_aside_delta == 0.0
            {
                continue;
            }
            self.any_push_changed = true;
            let darkening = 1.0 - tree_type.data.darkening * tree.push_aside;
            let dynamic_vertices = self.cpu_vertices[first_vertex..end_vertex]
                .iter_mut()
                .zip(&mesh.positions)
                .map(|(vertex, &position)| {
                    let (position, fall) = tree_vertex_pose(
                        tree, tree_type, position, self.last_motion_frame.is_some(),
                    );
                    vertex.fall = fall;
                    vertex.x = position.x;
                    vertex.y = position.y;
                    vertex.z = position.z;
                    vertex.ny = darkening;
                    TreeGpuVertexDynamic {
                        fall,
                        position: [position.x, position.z, position.y],
                        darkening,
                    }
                })
                .collect();
            updates.push(TreeVertexRangeUpdate { first_vertex, dynamic_vertices });
        }
        self.pending_vertex_update_trees.clear();
        updates
    }

    /// C++ `drawTrees` VB fill: cull then `loadTreesInVertexAndIndexBuffers`.
    /// Called on every TerrainVisual draw/update so the wgpu upload sees lit verts.
    pub fn draw_trees_fill_vertex_buffer(
        &mut self,
        object_lighting: &[TreeObjectLight],
        camera_look_at: Vec3,
        is_visible: impl FnMut(&TreeSphere) -> bool,
    ) -> (&[TreeVertexXyznduv1], &[u16]) {
        self.cull_trees(camera_look_at, is_visible);
        if self.cpu_vertices.is_empty() && self.trees.iter().any(|tree| tree.tree_type >= 0) {
            self.anything_changed = true;
        }
        self.load_trees_in_vertex_and_index_buffers(object_lighting);
        (&self.cpu_vertices, &self.cpu_indices)
    }

    fn scaled_bounds(&self, tree_type: usize, location: Vec3, scale: f32) -> TreeSphere {
        let base = self.tree_types[tree_type].bounds;
        TreeSphere {
            center: base.center * scale + location,
            radius: base.radius * scale,
        }
    }

    fn apply_toppling_force_by_index(
        &mut self,
        index: usize,
        direction: Vec3,
        speed: f32,
        options: u32,
    ) -> bool {
        if self.trees[index].topple_state != W3DToppleState::Upright {
            return false;
        }
        if let Some(event) = self.prepare_toppling_force_by_index(index, direction, speed, options)
        {
            self.pending_fx_events.push(event);
            self.any_push_changed = true;
            self.trees[index].matrix = Mat4::from_translation(self.trees[index].location);
        }
        true
    }
    fn prepare_toppling_force_by_index(
        &mut self,
        index: usize,
        topple_direction: Vec3,
        mut topple_speed: f32,
        options: u32,
    ) -> Option<TreeFxEvent> {
        if self.trees[index].topple_state != W3DToppleState::Upright {
            return None;
        }
        let tree_type = self.trees[index].tree_type as usize;
        let data = &self.tree_types[tree_type].data;
        if topple_speed < data.minimum_topple_speed {
            topple_speed = data.minimum_topple_speed;
        }
        let direction = topple_direction.normalize_or_zero();
        self.trees[index].topple_direction = direction;
        self.trees[index].angular_accumulation = 0.0;
        self.trees[index].angular_velocity = topple_speed * data.initial_velocity_percent;
        self.trees[index].angular_acceleration = topple_speed * data.initial_accel_percent;
        self.trees[index].topple_state = W3DToppleState::Falling;
        self.active_falls.push(index);
        self.trees[index].options = options;
        if let Some(fx_name) = data.topple_fx.clone() {
            return Some(TreeFxEvent {
                kind: TreeFxKind::Topple,
                fx_name,
                position: self.trees[index].location,
            });
        }
        self.any_push_changed = true;
        self.trees[index].matrix = Mat4::from_translation(self.trees[index].location);
        None
    }

    fn partition_min_indices(&self, pos: Vec3, radius: f32) -> (i32, i32) {
        let mut x = (pos.x - radius).clamp(self.bounds.lo.x, self.bounds.hi.x);
        let mut y = (pos.y - radius).clamp(self.bounds.lo.y, self.bounds.hi.y);
        if x.is_nan() {
            x = self.bounds.lo.x;
        }
        if y.is_nan() {
            y = self.bounds.lo.y;
        }
        (
            ((x / (self.bounds.hi.x - self.bounds.lo.x)) * (PARTITION_WIDTH_HEIGHT as f32 - 0.1))
                .floor() as i32,
            ((y / (self.bounds.hi.y - self.bounds.lo.y)) * (PARTITION_WIDTH_HEIGHT as f32 - 0.1))
                .floor() as i32,
        )
    }

    fn partition_max_indices(&self, pos: Vec3, radius: f32) -> (i32, i32) {
        let mut x = (pos.x + radius).clamp(self.bounds.lo.x, self.bounds.hi.x);
        let mut y = (pos.y + radius).clamp(self.bounds.lo.y, self.bounds.hi.y);
        if x.is_nan() {
            x = self.bounds.hi.x;
        }
        if y.is_nan() {
            y = self.bounds.hi.y;
        }
        (
            ((x / (self.bounds.hi.x - self.bounds.lo.x)) * (PARTITION_WIDTH_HEIGHT as f32 - 0.1))
                .ceil() as i32,
            ((y / (self.bounds.hi.y - self.bounds.lo.y)) * (PARTITION_WIDTH_HEIGHT as f32 - 0.1))
                .ceil() as i32,
        )
    }
}

fn tree_vertex_pose(
    tree: &TreeEntry,
    tree_type: &TreeTypeInfo,
    position: [f32; 3],
    enhanced: bool,
) -> (Vec3, [f32; 2]) {
    let x = position[0] + tree_type.offset.x;
    let y = position[1] + tree_type.offset.y;
    let mut location = Vec3::new(
        x * tree.scale * tree.cos - y * tree.scale * tree.sin,
        y * tree.scale * tree.cos + x * tree.scale * tree.sin,
        position[2] * tree.scale + tree_type.offset.z,
    );
    let along = if enhanced {
        let height = ((tree_type.bounds.center.z + tree_type.bounds.radius)
            * tree.scale).max(0.01);
        (location.z / height).clamp(0., 1.)
    } else { 0. };
    let mut fall = [0., along];
    if tree.topple_state != W3DToppleState::Upright {
        location = tree.matrix.transform_point3(location);
        if enhanced {
            // Follow the actual tilt through bounce. Compress the flexible
            // crown against the root plane without flattening the rigid log.
            let t = (1. - tree.matrix.z_axis.z.max(0.) / 0.48).clamp(0., 1.);
            let contact = t * t * (3. - 2. * t);
            let crown = ((along - 0.16) / 0.36).clamp(0., 1.);
            let dz = location.z - tree.location.z;
            // A fallen spruce rests on its lower boughs. Fold their tips
            // back along the trunk instead of clipping a row of flat cards
            // into the snow. The root stays pinned, including during rebound.
            let flex = contact * crown;
            let cushion = (tree.bounds.radius * 0.072).clamp(0.18, 1.6);
            let settled = cushion + dz.max(0.) * 0.70;
            let fold = (-dz).max(0.) * 0.48 + dz.max(0.) * 0.14;
            location -= tree.topple_direction * (fold * flex);
            location.z += (settled - dz) * flex;
            fall = [contact, along];
        }
    } else {
        if tree.push_aside > 0.0 {
            location.x += position[2]
                * tree.push_aside
                * tree.push_aside_cos
                * tree_type.data.max_outward_movement;
            location.y += position[2]
                * tree.push_aside
                * tree.push_aside_sin
                * tree_type.data.max_outward_movement;
        }
        if enhanced {
            for plane in tree.crown_limits {
                if plane.z == 0. || location.z > plane.w + 1. { continue; }
                let normal = Vec3::new(plane.x, plane.y, 0.);
                let margin = (plane.z * 0.25).min(1.);
                let overlap = location.dot(normal) - (plane.z - margin);
                location -= normal * overlap.max(0.);
            }
        }
        location += tree.location;
    }
    location.z += tree.relief_sink;
    (location, fall)
}

fn pre_rotate_topple_matrix(tree: &mut TreeEntry, angle: f32, enhanced: bool) {
    if enhanced {
        // A fixed horizontal hinge prevents diagonal impacts twisting the trunk.
        let axis = Vec3::Z.cross(tree.topple_direction).try_normalize().unwrap_or(Vec3::Y);
        tree.matrix = Mat4::from_axis_angle(axis, angle) * tree.matrix;
    } else {
        tree.matrix = Mat4::from_rotation_x(-angle * tree.topple_direction.y) * tree.matrix;
        tree.matrix = Mat4::from_rotation_y(angle * tree.topple_direction.x) * tree.matrix;
    }
    // WWMath In_Place_Pre_Rotate_X/Y rotates only the three basis columns.
    // Full matrix multiplication also orbits the root around the map origin.
    set_matrix_translation(tree);
}

fn set_matrix_translation(tree: &mut TreeEntry) {
    tree.matrix.w_axis = tree.location.extend(1.0);
}

pub trait TreeRandom {
    fn int_range(&mut self, min: i32, max: i32) -> i32;
    fn real_range(&mut self, min: f32, max: f32) -> f32;
}

/// TGA header fields consumed by C++ `WorldHeightMap::countTiles`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TreeTgaHeader {
    pub color_map_type: u8,
    pub image_type: u8,
    pub pixel_depth: u8,
    pub image_width: i32,
    pub image_height: i32,
}

impl TreeTgaHeader {
    /// Uncompressed truecolor TGA (type 2) 32bpp.
    #[must_use]
    pub fn truecolor(image_width: i32, image_height: i32) -> Self {
        Self {
            color_map_type: 0,
            image_type: 0x2,
            pixel_depth: 32,
            image_width,
            image_height,
        }
    }
}

/// Named TGA stand-in for `W3DTreeBuffer::updateTexture` file open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeTileImageSpec {
    pub texture_name: String,
    pub header: TreeTgaHeader,
}

fn load_tree_texture_source(
    name: &str,
    read_virtual_file: &mut impl FnMut(&str) -> Option<Vec<u8>>,
) -> Option<(TreeTgaHeader, Vec<Vec<u8>>)> {
    // CPP W3DTreeBuffer.cpp:438–442. Only failure to open the terrain
    // path tries Art/Textures. An opened but invalid file owns this lookup.
    let mut bytes = read_virtual_file(&format!("Art/Terrain/{name}"))
        .or_else(|| read_virtual_file(&format!("Art/Textures/{name}")))?;
    let bytes_header = bytes.get_mut(..18)?;
    let header = TreeTgaHeader {
        color_map_type: bytes_header[1],
        image_type: bytes_header[2],
        pixel_depth: bytes_header[16],
        image_width: i16::from_le_bytes([bytes_header[12], bytes_header[13]]) as i32,
        image_height: i16::from_le_bytes([bytes_header[14], bytes_header[15]]) as i32,
    };
    let width = square_width_from_tile_count(count_tree_tiles(header).0);
    if width == 0 {
        return None;
    }

    // CPP WorldHeightMap::readTiles reads file-order rows. The atlas pack
    // reverses tile rows and the blit reverses each tile's rows. Bypass the
    // image decoder's orientation normalization so those flips happen once.
    bytes_header[17] = (bytes_header[17] & !0x30) | 0x20;
    let image = image::load_from_memory_with_format(&bytes, image::ImageFormat::Tga)
        .ok()?
        .into_rgba8();
    Some((header, split_image_into_tree_tiles(&image, width as usize)))
}

fn split_image_into_tree_tiles(image: &image::RgbaImage, rows: usize) -> Vec<Vec<u8>> {
    let mut tiles = vec![vec![0u8; TREE_TILE_DATA_LEN]; rows.saturating_mul(rows)];
    let extent = TILE_PIXEL_EXTENT as usize;
    for tile_row in 0..rows {
        for tile_col in 0..rows {
            let ndx = tile_row * rows + tile_col;
            let tile = &mut tiles[ndx];
            for y in 0..extent {
                for x in 0..extent {
                    let src_x = tile_col * extent + x;
                    let src_y = tile_row * extent + y;
                    let dst = (y * extent + x) * TILE_BYTES_PER_PIXEL;
                    if src_x < image.width() as usize && src_y < image.height() as usize {
                        let rgba = image.get_pixel(src_x as u32, src_y as u32).0;
                        tile[dst] = rgba[2];
                        tile[dst + 1] = rgba[1];
                        tile[dst + 2] = rgba[0];
                        tile[dst + 3] = rgba[3];
                    }
                }
            }
        }
    }
    tiles
}

/// C++ `WorldHeightMap::countTiles` (width/height in pixels, no stream).
#[must_use]
pub fn count_tree_tiles(header: TreeTgaHeader) -> (i32, bool) {
    if header.color_map_type != 0 {
        return (0, false);
    }
    if header.image_type != 0x2 && header.image_type != 0xA {
        return (0, false);
    }
    if header.pixel_depth < 24 || header.pixel_depth > 32 {
        return (0, false);
    }
    let tile_width = header.image_width / TILE_PIXEL_EXTENT;
    let tile_height = header.image_height / TILE_PIXEL_EXTENT;
    if tile_width > 10 || tile_height > 10 {
        return (0, false);
    }
    for size in (1..=10).rev() {
        if tile_width >= size && tile_height >= size {
            return (size * size, false);
        }
    }
    if header.image_height == TILE_PIXEL_EXTENT / 2 && header.image_width == TILE_PIXEL_EXTENT / 2 {
        return (1, true);
    }
    (0, false)
}

/// C++ `updateTexture` width loop: largest square `width` with `width*width <= numTiles`.
#[must_use]
pub fn square_width_from_tile_count(num_tiles: i32) -> i32 {
    for width in (1..=10).rev() {
        if num_tiles >= width * width {
            return width;
        }
    }
    0
}

/// C++ `tmpWidth` / `m_textureWidth` from total unique tiles.
#[must_use]
pub fn tree_atlas_pixel_size(num_tiles: i32) -> (i32, i32, bool) {
    let mut tmp_width = 8;
    while tmp_width * tmp_width < num_tiles {
        tmp_width *= 2;
    }
    let texture_width = tmp_width * TILE_PIXEL_EXTENT;
    if texture_width > MAX_TEX_WIDTH {
        return (64, 64, true);
    }
    (texture_width, texture_width, false)
}

fn pack_tree_atlas(
    tree_types: &mut [TreeTypeInfo],
    tile_locations: &mut [(i32, i32)],
    num_tiles: i32,
) {
    let mut tmp_width = 8;
    while tmp_width * tmp_width < num_tiles {
        tmp_width *= 2;
    }
    let tiles_per_row = tmp_width;
    let grid = MAX_TEX_WIDTH / TILE_PIXEL_EXTENT;
    let mut available = vec![vec![true; grid as usize]; grid as usize];

    for tile_width in (1..=tiles_per_row).rev() {
        for tex_class in 0..tree_types.len() {
            let width = tree_types[tex_class].tile_width;
            if width != tile_width {
                continue;
            }
            let texture_name = tree_types[tex_class].data.texture_name.clone();
            let mut tex_found = false;
            for i in 0..tex_class {
                if tree_types[i]
                    .data
                    .texture_name
                    .eq_ignore_ascii_case(&texture_name)
                {
                    tree_types[tex_class].texture_origin = tree_types[i].texture_origin;
                    tex_found = true;
                    break;
                }
            }
            if tex_found {
                continue;
            }

            let mut found = false;
            let mut found_row = 0i32;
            let mut found_column = 0i32;
            let limit = (tiles_per_row - width) + 1;
            let mut row = 0i32;
            while row < limit && !found {
                let mut column = 0i32;
                while column < limit && !found {
                    if available[row as usize][column as usize] {
                        let mut open = true;
                        let mut i = 0;
                        while i < width && open {
                            let mut j = 0;
                            while j < width && open {
                                if !available[(row + j) as usize][(column + i) as usize] {
                                    open = false;
                                }
                                j += 1;
                            }
                            i += 1;
                        }
                        if open {
                            found = true;
                            found_row = row;
                            found_column = column;
                        }
                        break;
                    }
                    column += 1;
                }
                if found {
                    break;
                }
                row += 1;
            }
            if !found {
                tree_types[tex_class].texture_origin = (0, 0);
                continue;
            }

            let x_origin = found_column * TILE_PIXEL_EXTENT;
            let y_origin = found_row * TILE_PIXEL_EXTENT;
            tree_types[tex_class].texture_origin = (x_origin, y_origin);
            let first_tile = tree_types[tex_class].first_tile;
            for i in 0..width {
                for j in 0..width {
                    available[(found_row + j) as usize][(found_column + i) as usize] = false;
                    let base_ndx = (first_tile + i + j * width) as usize;
                    let x = x_origin + i * TILE_PIXEL_EXTENT;
                    let y = y_origin + ((width - j) - 1) * TILE_PIXEL_EXTENT;
                    if let Some(loc) = tile_locations.get_mut(base_ndx) {
                        *loc = (x, y);
                    }
                }
            }
        }
    }
}

/// C++ `W3DTreeTextureClass::update` row invert blit into A8R8G8B8 atlas.
pub fn blit_tree_tile_into_atlas(
    atlas: &mut [u8],
    atlas_width: i32,
    tile_bgra: &[u8],
    dest_x: i32,
    dest_y: i32,
) {
    if tile_bgra.len() < TREE_TILE_DATA_LEN || atlas_width <= 0 {
        return;
    }
    let atlas_height = (atlas.len() / (atlas_width as usize * TILE_BYTES_PER_PIXEL)) as i32;
    let stride = atlas_width as usize * TILE_BYTES_PER_PIXEL;
    for j in 0..TILE_PIXEL_EXTENT {
        let src_row = TILE_PIXEL_EXTENT - (1 + j);
        let dest_row = dest_y + j;
        if dest_row < 0 || dest_row >= atlas_height {
            continue;
        }
        let src_off = (src_row as usize) * TILE_PIXEL_EXTENT as usize * TILE_BYTES_PER_PIXEL;
        let dest_off =
            (dest_row as usize) * stride + (dest_x.max(0) as usize) * TILE_BYTES_PER_PIXEL;
        for i in 0..TILE_PIXEL_EXTENT {
            let column = dest_x + i;
            if column < 0 || column >= atlas_width {
                continue;
            }
            let s = src_off + (i as usize) * TILE_BYTES_PER_PIXEL;
            let d = dest_off + (i as usize) * TILE_BYTES_PER_PIXEL;
            if s + 4 <= tile_bgra.len() && d + 4 <= atlas.len() {
                atlas[d..d + 4].copy_from_slice(&tile_bgra[s..s + 4]);
            }
        }
    }
}

/// C++ `TileData::doMip` / D3DX_FILTER_BOX 2×2 average with `+2 / 4`.
pub fn do_tree_atlas_mip(hi: &[u8], hi_row: i32) -> Vec<u8> {
    if hi_row < 2 {
        return hi.to_vec();
    }
    let lo_row = hi_row / 2;
    let mut lo = vec![0u8; (lo_row as usize) * (lo_row as usize) * TILE_BYTES_PER_PIXEL];
    for i in (0..hi_row).step_by(2) {
        for j in (0..hi_row).step_by(2) {
            let ndx = ((j * hi_row + i) as usize) * TILE_BYTES_PER_PIXEL;
            let mut lo_ndx = ((j / 2) * lo_row + (i / 2)) as usize;
            lo_ndx *= TILE_BYTES_PER_PIXEL;
            for p in 0..TILE_BYTES_PER_PIXEL {
                let src = ndx + p;
                let pxl = hi[src] as i32
                    + hi[src + TILE_BYTES_PER_PIXEL] as i32
                    + hi[src + TILE_BYTES_PER_PIXEL * hi_row as usize] as i32
                    + hi[src + TILE_BYTES_PER_PIXEL * hi_row as usize + TILE_BYTES_PER_PIXEL]
                        as i32
                    + 2;
                lo[lo_ndx + p] = (pxl / 4) as u8;
            }
        }
    }
    lo
}

/// Full mip chain starting at level 0 (atlas width×height BGRA).
#[must_use]
pub fn generate_box_mip_chain(level0: &[u8], width: i32, height: i32) -> Vec<Vec<u8>> {
    let mut mips = vec![level0.to_vec()];
    let mut w = width.min(height);
    let mut current = level0.to_vec();
    while w > 1 {
        current = do_tree_atlas_mip(&current, w);
        mips.push(current.clone());
        w /= 2;
    }
    mips
}

/// C++ `MAX_GLOBAL_LIGHTS` used by `W3DTreeBuffer::doLighting`.
pub const TREE_MAX_GLOBAL_LIGHTS: usize = 3;

/// One `GlobalData::TerrainLighting` slot for object/tree lighting.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TreeObjectLight {
    pub ambient: [f32; 3],
    pub diffuse: [f32; 3],
    pub light_pos: [f32; 3],
}

impl Default for TreeObjectLight {
    fn default() -> Self {
        Self {
            ambient: [0.0; 3],
            diffuse: [0.0; 3],
            light_pos: [0.0, 0.0, -1.0],
        }
    }
}

fn tree_real_to_int(value: f32) -> i32 {
    if value >= 0.0 {
        (value + 0.5) as i32
    } else {
        (value - 0.5) as i32
    }
}

/// C++ `W3DTreeBuffer::doLighting` (global object lights + optional vertex tint).
pub fn do_lighting(
    normal: [f32; 3],
    object_lighting: &[TreeObjectLight],
    emissive: [f32; 3],
    vert_diffuse: u32,
    scale: f32,
) -> u32 {
    let light0 = object_lighting.first().copied().unwrap_or_default();
    let mut shade_r = light0.ambient[0] + emissive[0];
    let mut shade_g = light0.ambient[1] + emissive[1];
    let mut shade_b = light0.ambient[2] + emissive[2];

    for i in 0..TREE_MAX_GLOBAL_LIGHTS {
        let light = object_lighting.get(i).copied().unwrap_or_default();
        let len = (light.light_pos[0] * light.light_pos[0]
            + light.light_pos[1] * light.light_pos[1]
            + light.light_pos[2] * light.light_pos[2])
            .sqrt();
        if len <= 1.0e-8 {
            continue;
        }
        let inv = 1.0 / len;
        let light_ray = [
            -light.light_pos[0] * inv,
            -light.light_pos[1] * inv,
            -light.light_pos[2] * inv,
        ];
        let mut shade =
            light_ray[0] * normal[0] + light_ray[1] * normal[1] + light_ray[2] * normal[2];
        shade = shade.clamp(0.0, 1.0);
        shade_r += shade * light.diffuse[0];
        shade_g += shade * light.diffuse[1];
        shade_b += shade * light.diffuse[2];
    }

    shade_r = (shade_r * scale).clamp(0.0, 1.0);
    shade_g = (shade_g * scale).clamp(0.0, 1.0);
    shade_b = (shade_b * scale).clamp(0.0, 1.0);

    if vert_diffuse != 0xFFFF_FFFF {
        shade_b *= (vert_diffuse & 0xFF) as f32 / 255.0;
        shade_g *= ((vert_diffuse >> 8) & 0xFF) as f32 / 255.0;
        shade_r *= ((vert_diffuse >> 16) & 0xFF) as f32 / 255.0;
    }

    shade_r *= 255.0;
    shade_g *= 255.0;
    shade_b *= 255.0;
    (tree_real_to_int(shade_b) as u32)
        | ((tree_real_to_int(shade_g) as u32) << 8)
        | ((tree_real_to_int(shade_r) as u32) << 16)
        | (255u32 << 24)
}

/// Crossed card used when `addTreeType` has no WW3D mesh snapshot.
/// Map C++ Z-up tree VB into the shipped wgpu Y-up upload layout.
/// `diffuse` is the exact `doLighting` packed BGRA written into the GPU VB.
pub fn fill_tree_gpu_upload_vertices(cpu: &[TreeVertexXyznduv1]) -> Vec<TreeGpuVertex> {
    cpu.iter()
        .map(|vertex| {
            let r = ((vertex.diffuse >> 16) & 0xFF) as f32 / 255.0;
            let g = ((vertex.diffuse >> 8) & 0xFF) as f32 / 255.0;
            let b = (vertex.diffuse & 0xFF) as f32 / 255.0;
            TreeGpuVertex {
                fall: vertex.fall,
                position: [vertex.x, vertex.z, vertex.y],
                color: [r, g, b],
                tex_coords: [vertex.u1, vertex.v1],
                diffuse: vertex.diffuse,
                tree_effects: [vertex.nx, vertex.ny, vertex.nz],
            }
        })
        .collect()
}

struct DeterministicTreeRandom;

impl TreeRandom for DeterministicTreeRandom {
    fn int_range(&mut self, min: i32, _max: i32) -> i32 {
        min
    }

    fn real_range(&mut self, min: f32, max: f32) -> f32 {
        (min + max) * 0.5
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            buffer.tree_types[0].bounds,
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
        assert!(!buffer.trees[0].visible);
        buffer.observe_native_view(Mat4::IDENTITY, Mat4::IDENTITY, true);
        buffer.cull_pending_native_view();
        assert!(buffer.trees[0].visible);
        assert!(!buffer.trees[1].visible);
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
        let tree = &mut buffer.trees[0];
        tree.topple_state = W3DToppleState::Falling;
        tree.topple_direction = Vec3::ONE.normalize();
        tree.angular_velocity = 2.;
        tree.angular_acceleration = 0.008;
        tree.matrix = Mat4::from_translation(root);
        for frame in 1..=60 {
            let mut cursor = buffer.begin_timed_cpu_draw(frame, false);
            while buffer.advance_cpu_draw(&mut cursor, |_| TreeShroudStatus::Clear).is_some() {}
            buffer.finish_cpu_draw(cursor).unwrap();
            let tree = &buffer.trees[0];
            assert_eq!(tree.matrix.transform_point3(Vec3::ZERO), root);
            assert!(tree.matrix.z_axis.z.abs() < 0.16);
        }
        assert_eq!(buffer.trees[0].topple_state, W3DToppleState::Down);
        assert!(buffer.update_tree_position(7, root + Vec3::Z * 5., 1.));
        assert_eq!(buffer.trees[0].location, root);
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
            let tree = &mut buffer.trees[0];
            tree.topple_state = W3DToppleState::Falling;
            tree.topple_direction = Vec3::X;
            tree.angular_velocity = 0.1;
            tree.angular_acceleration = 0.;
            tree.matrix = Mat4::from_translation(root);
            for &frame in frames {
                let mut cursor = buffer.begin_timed_cpu_draw(frame, false);
                while buffer.advance_cpu_draw(&mut cursor, |_| TreeShroudStatus::Clear).is_some() {}
                buffer.finish_cpu_draw(cursor).unwrap();
                assert_eq!(buffer.trees[0].matrix.transform_point3(Vec3::ZERO), root);
            }
            let tree = &buffer.trees[0];
            assert!((tree.angular_accumulation - 0.4).abs() < 1e-5);
            let tip = tree.matrix.transform_point3(Vec3::Z * 16.);
            assert!(tip.x > root.x && tip.z < root.z + 16.);
            assert!((tip.distance(root) - 16.).abs() < 0.001);
            tip
        };
        assert_eq!(run(&[1, 2, 3, 4]), run(&[1, 1, 1, 2, 4, 4]));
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
        let tree = &mut buffer.trees[0];
        tree.topple_state = W3DToppleState::Falling;
        tree.topple_direction = Vec3::Y;
        tree.angular_velocity = ANGULAR_LIMIT * 0.6;
        tree.matrix = Mat4::from_translation(root);
        buffer.active_falls.push(0);
        let mut contacts = 0;
        buffer.step_falling_trees(1, |_| { contacts += 1; None });
        let pose = buffer.trees[0].matrix;
        for _ in 0..3 {
            let mut cursor = buffer.begin_timed_cpu_draw(1, false);
            while buffer.advance_cpu_draw(&mut cursor, |_| TreeShroudStatus::Fogged).is_some() {}
            buffer.finish_cpu_draw(cursor).unwrap();
            buffer.step_falling_trees(1, |_| { contacts += 1; None });
        }
        assert_eq!(buffer.trees[0].matrix, pose);
        buffer.step_falling_trees(2, |_| { contacts += 1; None });
        assert_eq!(contacts, 2);
        assert_eq!(buffer.trees[0].topple_state, W3DToppleState::Down);
        assert_eq!(buffer.pending_landings, [0]);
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
        let tree = &mut buffer.trees[0];
        tree.topple_state = W3DToppleState::Falling;
        tree.topple_direction = Vec3::Y;
        tree.visible = true;
        tree.angular_velocity = ANGULAR_LIMIT;
        tree.matrix = Mat4::from_translation(root);
        let landed = 1 + FALLEN_REST_TICKS;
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
            if frame > 1 && frame <= landed {
                assert!(!updated, "resting trunk uploaded at frame {frame}");
            }
            let tree = &buffer.trees[0];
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
            let tree = &mut buffer.trees[0];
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

        buffer.trees[0].push_aside = 0.2;
        buffer.trees[0].push_aside_delta = -0.3;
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
        assert_eq!(buffer.trees[0].push_aside, 0.0);
        assert_eq!(buffer.trees[0].push_aside_delta, 0.0);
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

#[cfg(test)]
#[path = "tree_relief_tests.rs"]
mod tree_relief_tests;

#[cfg(test)]
mod game_fs_tree_tests {
    use super::*;

    fn assets_root() -> Option<std::path::PathBuf> {
        if let Some(retail) = std::env::var_os("GENERALS_RETAIL_DIR") {
            let root = std::path::PathBuf::from(retail).join("Data");
            assert!(root.join("TerrainZH.big").is_file(), "mounted retail terrain archive");
            return Some(root);
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Main/assets");
        root.join("TerrainZH.big").is_file().then_some(root)
    }

    /// Retail `PT*.tga` tree billboards exist only inside TerrainZH.big;
    /// the header probe and tile loader must go through the game FS.
    #[test]
    fn tree_billboard_textures_load_from_terrainzh_big() {
        crate::test_support::ensure_ambient_host();
        let Some(assets) = assets_root() else {
            eprintln!("skipping: no TerrainZH.big under Main/assets");
            return;
        };
        crate::asset_file_system::add_game_fs_search_roots(&[assets], true);

        // NatureProp.ini's CINETreeDogwood1/2 share PTDogwod01.tga even
        // though their model material textures differ. Blossom spans four
        // atlas tiles, so it also witnesses the reversal of packed tile rows.
        let cases = [
            ("PTBlossom01", "PTBlossom01.tga", 128),
            ("PTDogwodHI1", "PTDogwod01.tga", 64),
            ("PTDogwodHI2", "PTDogwod01.tga", 64),
            ("PTPine02", "PTPine02.tga", 64),
        ];
        let mut buffer = W3DTreeBuffer::new();
        for (model, texture, _) in cases {
            buffer.add_tree_type(TreeModuleData {
                model_name: model.into(),
                texture_name: texture.into(),
                ..Default::default()
            }, TreeSphere::default()).unwrap();
        }
        buffer.sync_tree_atlas_for_draw(0);
        let (atlas_width, _) = buffer.texture_size();
        let atlas = &buffer.atlas_upload_levels()[0];
        for (i, (_, texture, width)) in cases.iter().enumerate() {
            let bytes = crate::asset_file_system::read_game_fs_bytes(&format!("Art/Terrain/{texture}"))
                .or_else(|| crate::asset_file_system::read_game_fs_bytes(&format!("Art/Textures/{texture}")))
                .expect("authored TextureName in retail terrain assets");
            assert_eq!((bytes[0], bytes[2], bytes[16], bytes[17]), (0, 2, 32, 8));
            assert_eq!(u16::from_le_bytes([bytes[12], bytes[13]]) as usize, *width);
            assert_eq!(u16::from_le_bytes([bytes[14], bytes[15]]) as usize, *width);
            let (x, y) = buffer.tree_types()[i].texture_origin;
            let stride = width * 4;
            let rows = bytes[18..18 + stride * width].chunks_exact(stride).rev();
            for (row, expected) in rows.enumerate() {
                let offset = ((y as usize + row) * atlas_width as usize + x as usize) * 4;
                assert_eq!(&atlas[offset..offset + stride], expected, "{texture} atlas row {row}");
            }
        }
        assert_eq!(buffer.tree_types()[1].texture_origin, buffer.tree_types()[2].texture_origin);
    }

    #[test]
    fn missing_tree_texture_does_not_invent_an_atlas_tile() {
        crate::test_support::ensure_ambient_host();
        let mut buffer = W3DTreeBuffer::new();
        buffer.add_tree_type(TreeModuleData {
            model_name: "MissingTreeArtFixture".into(),
            texture_name: "MissingTreeArtFixture.tga".into(),
            ..Default::default()
        }, TreeSphere::default()).unwrap();
        buffer.sync_tree_atlas_for_draw(0);
        assert_eq!(buffer.tree_types()[0].num_tiles, 0);
        assert_eq!(buffer.tree_types()[0].tile_width, 0);
        assert!(buffer.atlas_upload_levels().is_empty());
    }

    #[test]
    fn tree_texture_uses_the_texture_directory_only_when_terrain_art_cannot_be_opened() {
        let mut tga = vec![0; 18 + TREE_TILE_DATA_LEN];
        tga[2] = 2;
        tga[12] = 64;
        tga[14] = 64;
        tga[16] = 32;
        tga[17] = 8;

        let mut opened = Vec::new();
        let result = load_tree_texture_source("Fixture.tga", &mut |path| {
            opened.push(path.to_owned());
            (path == "Art/Textures/Fixture.tga").then(|| tga.clone())
        });
        assert!(result.is_some());
        assert_eq!(opened, ["Art/Terrain/Fixture.tga", "Art/Textures/Fixture.tga"]);

        opened.clear();
        let result = load_tree_texture_source("Fixture.tga", &mut |path| {
            opened.push(path.to_owned());
            Some(Vec::new())
        });
        assert!(result.is_none());
        assert_eq!(opened, ["Art/Terrain/Fixture.tga"]);
    }
}
