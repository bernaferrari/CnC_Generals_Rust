// Split from `terrain/terrain_visual.rs` dump. Included by `terrain_visual/mod.rs`.

/// Water handle for terrain water systems
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WaterHandle(pub u32);

/// CPU mirror of C++ vertex water-grid state.
#[derive(Debug, Clone, PartialEq)]
pub struct WaterGridCpuState {
    pub height_clamps: (f32, f32),
    pub attenuation: (f32, f32, f32, f32),
    pub transform: Mat4,
    lookup_basis: Option<WaterGridLookupBasis>,
    pub resolution: (f32, f32, f32),
    pub height_deltas: BTreeMap<(i32, i32), f32>,
    pub point_motions: BTreeMap<(i32, i32), WaterGridPointMotion>,
    pub velocity_events: Vec<WaterGridVelocityEvent>,
}

impl Default for WaterGridCpuState {
    fn default() -> Self {
        Self {
            height_clamps: (0.0, 0.0),
            attenuation: (0.0, 0.0, 0.0, 0.0),
            transform: Mat4::IDENTITY,
            lookup_basis: None,
            resolution: (0.0, 0.0, 1.0),
            height_deltas: BTreeMap::new(),
            point_motions: BTreeMap::new(),
            velocity_events: Vec::new(),
        }
    }
}

/// W3DWater's angle setter stores these separately from the rendering transform.
#[derive(Debug, Clone, Copy, PartialEq)]
struct WaterGridLookupBasis {
    origin: Vec2,
    direction_x: Vec2,
    direction_y: Vec2,
}

impl WaterGridLookupBasis {
    fn from_configured_transform(transform: Mat4) -> Self {
        Self {
            origin: Vec2::new(transform.w_axis.x, transform.w_axis.y),
            direction_x: Vec2::new(transform.x_axis.x, transform.x_axis.y),
            direction_y: Vec2::new(transform.y_axis.x, transform.y_axis.y),
        }
    }

    fn grid_coordinates(self, x: f32, y: f32, cell_size: f32) -> (f32, f32) {
        let offset = Vec2::new(x, y) - self.origin;
        let inverse_cell_size = 1.0 / cell_size;
        (
            inverse_cell_size * offset.dot(self.direction_x),
            inverse_cell_size * offset.dot(self.direction_y),
        )
    }
}

/// CPU mirror of C++ `WaterMeshData` motion fields for a touched grid vertex.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WaterGridPointMotion {
    pub velocity: f32,
    pub preferred_height: f32,
    pub status: u8,
}

/// CPU record for C++ `addWaterVelocity`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WaterGridVelocityEvent {
    pub world_x: f32,
    pub world_y: f32,
    pub velocity: f32,
    pub preferred_height: f32,
}

/// Owner namespace for C++ terrain bib records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TerrainBibOwnerKind {
    Object,
    Drawable,
}

/// CPU record for C++ `addTerrainBib`/`addTerrainBibDrawable`.
#[derive(Debug, Clone, PartialEq)]
pub struct TerrainBibRecord {
    pub owner_id: u32,
    pub owner_kind: TerrainBibOwnerKind,
    pub corners: [[f32; 3]; 4],
    pub highlight: bool,
}

/// CPU record for C++ `W3DTerrainRenderObject::addProp`.
#[derive(Debug, Clone, PartialEq)]
pub struct TerrainPropRecord {
    /// Source drawable identity, scoped to this terrain visual.
    pub drawable_id: u32,
    pub position: [f32; 3],
    pub angle: f32,
    pub scale: f32,
    pub model_name: String,
}

impl TerrainPropRecord {
    /// W3DPropBuffer's Z-up translate * rotate-Z * uniform-scale, conjugated
    /// into the Y-up basis used by the WGPU mesh renderer.
    pub fn render_world_transform(&self) -> Mat4 {
        Mat4::from_translation(Vec3::new(
            self.position[0],
            self.position[2],
            self.position[1],
        )) * Mat4::from_rotation_y(-self.angle)
            * Mat4::from_scale(Vec3::splat(self.scale))
    }
}

pub type TerrainPropQueue =
    TerrainRegistrationQueue<generals_presentation::draw::TerrainPropAddRequest>;
pub type TerrainTreeQueue =
    TerrainRegistrationQueue<generals_presentation::draw::TerrainTreeAddRequest>;

/// Terrain registrations awaiting the receiving draw world. Requests from
/// another host epoch cannot be replayed into a replacement terrain.
pub struct TerrainRegistrationQueue<Request> {
    epoch: Option<u64>,
    pending: Vec<Request>,
}

impl<Request> Default for TerrainRegistrationQueue<Request> {
    fn default() -> Self {
        Self { epoch: None, pending: Vec::new() }
    }
}

impl<Request> TerrainRegistrationQueue<Request> {
    /// Bind to the driving world's epoch before admitting its callbacks.
    pub fn bind_epoch(&mut self, epoch: u64) {
        if self.epoch != Some(epoch) {
            self.pending.clear();
            self.epoch = Some(epoch);
        }
    }

    pub fn push(
        &mut self,
        epoch: u64,
        request: Request,
    ) -> bool {
        if self.epoch.is_some_and(|bound| bound != epoch) {
            return false;
        }
        self.epoch = Some(epoch);
        self.pending.push(request);
        true
    }

    pub fn clear(&mut self) {
        self.pending.clear();
        self.epoch = None;
    }

    pub fn drain(&mut self) -> impl Iterator<Item = Request> + '_ {
        self.pending.drain(..)
    }
}

impl TerrainPropQueue {
    pub fn drain_into(&mut self, terrain: &mut TerrainVisualImpl) {
        for request in self.drain() {
            terrain.add_prop(
                request.drawable_id,
                [request.location.x, request.location.y, request.location.z],
                request.orientation,
                request.scale,
                request.model_name.as_str(),
            );
        }
    }
}

/// CPU record for C++ `removeTreesAndPropsForConstruction`.
#[derive(Debug, Clone, PartialEq)]
pub struct TerrainConstructionRemoval {
    pub position: [f32; 3],
    pub major_radius: f32,
    pub minor_radius: f32,
    pub geometry_is_box: bool,
    pub angle: f32,
}

/// Runtime road segment descriptor passed from game-logic map parsing.
#[derive(Debug, Clone)]
pub struct RuntimeRoadVisualSegment {
    pub start: [f32; 3],
    pub end: [f32; 3],
    pub width: f32,
    pub template_name: String,
    pub width_in_texture: f32,
    pub road_type_id: u32,
    pub start_is_angled: bool,
    pub start_is_join: bool,
    pub end_is_angled: bool,
    pub end_is_join: bool,
    pub curve_radius: f32,
}

#[derive(Debug, Clone, Copy)]
struct RuntimeRoadEndpointTopology {
    start_count: u32,
    end_count: u32,
    start_last: bool,
    end_last: bool,
}

impl Default for RuntimeRoadEndpointTopology {
    fn default() -> Self {
        Self {
            start_count: 0,
            end_count: 0,
            start_last: true,
            end_last: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RuntimeRoadIntersectionKind {
    Tee,
    FourWay,
}

impl RuntimeRoadIntersectionKind {
    fn from_endpoint_count(count: u32) -> Option<Self> {
        match count {
            2 => Some(Self::Tee),
            3 => Some(Self::FourWay),
            _ => None,
        }
    }

    fn max(self, other: Self) -> Self {
        match (self, other) {
            (Self::FourWay, _) | (_, Self::FourWay) => Self::FourWay,
            _ => Self::Tee,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Tee => "Tee",
            Self::FourWay => "FourWay",
        }
    }
}

#[derive(Debug, Clone)]
struct RuntimeRoadIntersectionCandidate {
    road_type_id: u32,
    kind: RuntimeRoadIntersectionKind,
    anchor_sum: Vec3,
    contribution_count: usize,
    road_width: f32,
    width_in_texture: f32,
    direction_sum: Vec3,
    fallback_direction: Option<Vec3>,
}

impl RuntimeRoadIntersectionCandidate {
    fn new(
        road_type_id: u32,
        kind: RuntimeRoadIntersectionKind,
        anchor: Vec3,
        road_width: f32,
        width_in_texture: f32,
        direction: Vec3,
    ) -> Self {
        Self {
            road_type_id,
            kind,
            anchor_sum: anchor,
            contribution_count: 1,
            road_width,
            width_in_texture,
            direction_sum: direction,
            fallback_direction: Some(direction),
        }
    }

    fn add_contribution(
        &mut self,
        anchor: Vec3,
        road_width: f32,
        width_in_texture: f32,
        direction: Vec3,
        kind: RuntimeRoadIntersectionKind,
    ) {
        self.kind = self.kind.max(kind);
        self.anchor_sum += anchor;
        self.contribution_count += 1;
        self.road_width = self.road_width.max(road_width);
        self.width_in_texture = self.width_in_texture.max(width_in_texture);
        self.direction_sum += direction;
        if self.fallback_direction.is_none() {
            self.fallback_direction = Some(direction);
        }
    }

    fn into_runtime_segment(self) -> Option<RuntimeRoadVisualSegment> {
        if self.contribution_count == 0 {
            return None;
        }

        let anchor = self.anchor_sum / self.contribution_count as f32;
        let mut direction = if self.direction_sum.length_squared() > 1.0e-6 {
            self.direction_sum.normalize()
        } else {
            self.fallback_direction.unwrap_or(Vec3::ZERO)
        };
        direction.y = 0.0;
        direction = direction.normalize_or_zero();
        if direction.length_squared() <= 1.0e-6 {
            return None;
        }

        let total_length = (self.road_width.max(1.0)
            * match self.kind {
                RuntimeRoadIntersectionKind::Tee => 0.35,
                RuntimeRoadIntersectionKind::FourWay => 0.5,
            })
        .max(1.0);
        let offset = direction * (total_length * 0.5);
        let start = anchor - offset;
        let end = anchor + offset;
        if (end - start).length_squared() <= 1.0e-4 {
            return None;
        }

        Some(RuntimeRoadVisualSegment {
            start: start.to_array(),
            end: end.to_array(),
            width: self.road_width.max(0.1),
            template_name: format!(
                "SyntheticIntersection_{}_{}",
                self.road_type_id,
                self.kind.label()
            ),
            width_in_texture: self.width_in_texture.max(0.0),
            road_type_id: self.road_type_id,
            start_is_angled: false,
            start_is_join: true,
            end_is_angled: false,
            end_is_join: true,
            curve_radius: 0.0,
        })
    }
}

/// CPU/GPU payload for C++ extra-blend (3-way) terrain tiles.
/// Positions match `m_extraBlendTilePositions`: `i | (j << 16)`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ExtraBlendGpuUpload {
    pub tile_count: usize,
    pub positions: Vec<u32>,
    pub vertex_count: usize,
    pub index_count: usize,
}

impl ExtraBlendGpuUpload {
    pub fn is_empty(&self) -> bool {
        self.tile_count == 0 || self.positions.is_empty()
    }
}

/// Map water polygon/river area consumed by the live water pass.
#[derive(Debug, Clone, PartialEq)]
pub struct TerrainWaterArea {
    pub points: Vec<[f32; 3]>,
    pub is_river: bool,
    pub river_start: i32,
}

/// C++ `W3DSmudge` 5-vertex heat-haze request.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TerrainSmudge {
    pub position: [f32; 3],
    pub offset: [f32; 2],
    pub size: f32,
    pub opacity: f32,
}

/// GPU overlay state owned by `TerrainVisualImpl` (shore, bibs, tracks, snow…).
#[derive(Debug, Default)]
pub struct OverlayGpuState {
    pub shoreline_tiles: Vec<crate::terrain::ShoreLineTile>,
    water_areas: Vec<TerrainWaterArea>,
    shoreline_water_areas: Vec<game_engine::polygon_trigger::PolygonTrigger>,
    pub smudges: Vec<TerrainSmudge>,
    pub shroud_cells: Arc<[u8]>,
    pub shroud_width: i32,
    pub shroud_height: i32,
    pub shroud_cell_size: f32,
    pub shroud_origin: [f32; 2],
    shroud_tint: Option<[u8; 3]>,
    chart_unexplored_ground: bool,
    pub river_v_origin: f32,
    pub bump_frame: i32,
    pub water_grid_dirty: bool,
    pub overlays_dirty: bool,
    pub cloud_map: crate::terrain::textures::CloudMapTexture,
    pub last_sway_version: i32,
    polygon_water_mesh_stamp: Option<PolygonWaterMeshStamp>,
    polygon_water_indices: HashMap<PolygonWaterTopology, wgpu::Buffer>,
    /// Static depths in polygon order, independent of animated texture phase.
    polygon_water_depths: Vec<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PolygonWaterMeshStamp {
    river_phase: u32,
    transparent_depth: u32,
    diffuse: u32,
    feather: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum PolygonWaterTopology {
    Trapezoid { columns: u32, rows: u32 },
    River { rectangles: u32 },
}

impl PolygonWaterTopology {
    fn index_count(self) -> u32 {
        match self {
            Self::Trapezoid { columns, rows } => (columns - 1) * (rows - 1) * 6,
            Self::River { rectangles } => rectangles * 6,
        }
    }

    fn indices(self) -> Vec<u32> {
        let mut indices = Vec::with_capacity(self.index_count() as usize);
        match self {
            Self::Trapezoid { columns, rows } => {
                for row in 0..rows - 1 {
                    for column in 0..columns - 1 {
                        let top_left = row * columns + column;
                        let bottom_left = top_left + columns;
                        let bottom_right = bottom_left + 1;
                        let top_right = top_left + 1;
                        indices.extend_from_slice(&[
                            top_left,
                            bottom_right,
                            bottom_left,
                            top_left,
                            top_right,
                            bottom_right,
                        ]);
                    }
                }
            }
            Self::River { rectangles } => {
                for row in 0..rectangles {
                    let base = row * 2;
                    indices.extend_from_slice(&[base, base + 1, base + 3, base, base + 3, base + 2]);
                }
            }
        }
        indices
    }
}

#[derive(Default)]
struct ShroudGpuState {
    dest_texture: Option<wgpu::Texture>,
    dest_view: Option<Arc<wgpu::TextureView>>,
    sampler: Option<Arc<Sampler>>,
    params: Option<Buffer>,
    bind_layout: Option<Arc<BindGroupLayout>>,
    bind_group: Option<BindGroup>,
    neutral_bind_group: Option<BindGroup>,
    terrain_pipeline: Option<wgpu::RenderPipeline>,
    water_pipeline: Option<wgpu::RenderPipeline>,
    wake_pipeline: Option<wgpu::RenderPipeline>,
    road_pipeline: Option<wgpu::RenderPipeline>,
    dirty: bool,
    changed_cells: Option<ShroudRect>,
    uploaded_params: Option<[u32; 12]>,
    /// Enhanced only: the ground's temporally faded copy of the exact mask.
    fade_texture: Option<wgpu::Texture>,
    fade_view: Option<TextureView>,
    fade: shroud_fade::ShroudFade,
    /// Whether `bind_group` samples the faded copy instead of `dest_view`.
    bound_faded: bool,
}

#[derive(Clone, Copy)]
struct ShroudRect {
    min: [u32; 2],
    end: [u32; 2],
}

impl ShroudGpuState {
    fn mark_cells(&mut self, rect: ShroudRect) {
        self.dirty = true;
        self.changed_cells = Some(self.changed_cells.map_or(rect, |previous| ShroudRect {
            min: [previous.min[0].min(rect.min[0]), previous.min[1].min(rect.min[1])],
            end: [previous.end[0].max(rect.end[0]), previous.end[1].max(rect.end[1])],
        }));
    }
}

#[derive(Default)]
struct RiverGpuState {
    /// C++ drawRiverWater pixel-shader path (alpha blend, `is_trapezoid = 0`).
    pipeline: Option<wgpu::RenderPipeline>,
    /// C++ drawRiverWater additive override (W3DWater.cpp:2882-2883): SRCALPHA, ONE.
    river_additive_pipeline: Option<wgpu::RenderPipeline>,
    /// C++ drawTrapezoidWater via setupFlatWaterShader (alpha blend, `is_trapezoid = 1`).
    trapezoid_pipeline: Option<wgpu::RenderPipeline>,
    /// C++ setupFlatWaterShader additive (PresetAdditiveShader): ONE, ONE.
    trapezoid_additive_pipeline: Option<wgpu::RenderPipeline>,
    /// C++ drawSea 32-frame animated bump + reflection stage (W3DWater.cpp:1799-1844).
    sea_pipeline: Option<wgpu::RenderPipeline>,
    sea_additive_pipeline: Option<wgpu::RenderPipeline>,
    sea_bind_layout: Option<Arc<BindGroupLayout>>,
    sea_bind_group: Option<BindGroup>,
    sea_params: Option<Buffer>,
    uploaded_bump_frame: Option<i32>,
    sea_details: Option<SeaDetailViews>,
    bind_layout: Option<Arc<BindGroupLayout>>,
    bind_group: Option<BindGroup>,
    /// Same textures as `bind_group` but `is_trapezoid = 1` (no river alpha-edge).
    trapezoid_bind_group: Option<BindGroup>,
    params: Option<Buffer>,
    trapezoid_params: Option<Buffer>,
    uploaded_params: Option<[f32; 12]>,
    seabed: Option<wgpu::TextureView>,
    river_tex: Option<Texture>,
    detail_views: Option<RiverDetailViews>,
}

struct SeaDetailViews {
    bump_array: wgpu::TextureView,
    sky: wgpu::TextureView,
    mirror: wgpu::TextureView,
    mirror_depth: wgpu::TextureView,
    reflection_sampler: wgpu::Sampler,
}

struct RiverDetailViews {
    sparkle: wgpu::TextureView,
    noise: wgpu::TextureView,
    edge: wgpu::TextureView,
}

struct NamedWaterBind {
    _texture: Texture,
    bind_group: BindGroup,
}

struct NamedRoadBind {
    _texture: Texture,
    bind_group: BindGroup,
}

/// Terrain LOD levels matching C++ implementation
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TerrainVisualLOD {
    Invalid = 0,
    Min = 1,
    StretchNoClouds = 2,
    HalfClouds = 3,
    NoClouds = 4,
    StretchClouds = 5,
    NoWater = 6,
    Max = 7,
    #[default]
    Automatic = 8,
    Disable = 9,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerrainSourceTileClass {
    pub first_tile: i32,
    pub num_tiles: i32,
    pub width: i32,
    pub name: String,
}

/// Seismic simulation for dynamic terrain effects
#[derive(Debug, Clone)]
pub struct SeismicSimulationNode {
    pub center: Vec3,
    pub radius: f32,
    pub region: (Vec3, Vec3), // min, max
    pub clean: bool,
    pub magnitude: f32,
    pub life: u32,
}

impl SeismicSimulationNode {
    pub fn new(center: Vec3, radius: f32, magnitude: f32) -> Self {
        let region_size = radius;
        Self {
            center,
            radius: (radius - 1.0),
            region: (
                Vec3::new(center.x - region_size, center.y, center.z - region_size),
                Vec3::new(center.x + region_size, center.y, center.z + region_size),
            ),
            clean: false,
            magnitude,
            life: 0,
        }
    }
}
