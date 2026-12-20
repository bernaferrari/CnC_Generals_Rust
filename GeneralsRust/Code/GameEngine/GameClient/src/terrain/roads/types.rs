use super::*;

/// Unique identifier for roads
pub type RoadId = u32;

/// Unique identifier for road segments
pub type RoadSegmentId = u32;

/// Road network containing connected road segments
#[derive(Debug, Clone)]
pub struct Road {
    /// Unique identifier
    pub id: RoadId,

    /// Display name
    pub name: String,

    /// Road type determining appearance and properties
    pub road_type: RoadType,

    /// Connected road segments forming the road
    pub segments: Vec<RoadSegmentId>,

    /// Whether road affects unit movement
    pub affects_movement: bool,

    /// Movement speed modifier for units on this road
    pub speed_modifier: f32,

    /// Road priority for intersection rendering
    pub priority: u8,

    /// Whether road is visible
    pub visible: bool,
}

/// Individual road segment between control points
#[derive(Debug, Clone)]
pub struct RoadSegment {
    /// Unique identifier
    pub id: RoadSegmentId,

    /// Parent road ID
    pub road_id: RoadId,

    /// Start point in world coordinates
    pub start: Vec3,

    /// End point in world coordinates
    pub end: Vec3,

    /// Control points for curve generation (Bezier curve)
    pub control_points: Vec<Vec3>,

    /// Road width in world units
    pub width: f32,

    /// Segment properties
    pub properties: RoadSegmentProperties,

    /// Generated geometry for rendering
    pub geometry: Option<RoadGeometry>,

    /// Whether geometry needs regeneration
    pub dirty: bool,
}

/// Properties for road segments
#[derive(Debug, Clone)]
pub struct RoadSegmentProperties {
    /// Surface elevation above terrain
    pub elevation: f32,

    /// Banking angle for curves (radians)
    pub banking: f32,

    /// Surface roughness (affects movement)
    pub roughness: f32,

    /// Whether segment has guardrails
    pub has_guardrails: bool,

    /// Whether segment has road markings
    pub has_markings: bool,

    /// Custom texture override
    pub texture_override: Option<String>,

    /// Synthetic intersection origin used for runtime tee/four-way reconstruction.
    pub synthetic_intersection: Option<RoadSyntheticIntersectionKind>,

    /// C++ straight-section overrides for the start and end edge.
    pub(crate) w3d_miters: [Option<RoadMiter>; 2],

    /// C++ parity metadata: number of same-type segments sharing start endpoint.
    pub endpoint_start_count: u8,
    /// C++ parity metadata: number of same-type segments sharing end endpoint.
    pub endpoint_end_count: u8,
    /// C++ parity metadata: whether this start endpoint is the latest endpoint in the chain.
    pub endpoint_start_last: bool,
    /// C++ parity metadata: whether this end endpoint is the latest endpoint in the chain.
    pub endpoint_end_last: bool,
    /// C++ parity metadata: whether start endpoint is shared by more than one segment.
    pub endpoint_start_multi: bool,
    /// C++ parity metadata: whether end endpoint is shared by more than one segment.
    pub endpoint_end_multi: bool,
}

/// Synthetic runtime intersections inserted for parity passes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RoadSyntheticIntersectionKind {
    Tee,
    FourWay,
    ThreeWayY,
    ThreeWayH,
    ThreeWayHFlip,
}

/// Types of roads with different appearances
#[derive(Debug, Clone, PartialEq)]
pub enum RoadType {
    /// Dirt path or trail
    DirtPath { wear_factor: f32 },

    /// Gravel road
    GravelRoad { stone_size: f32, compaction: f32 },

    /// Paved asphalt road
    AsphaltRoad {
        condition: RoadCondition,
        lane_markings: bool,
    },

    /// Concrete highway
    ConcreteHighway {
        condition: RoadCondition,
        barriers: bool,
        lanes: u8,
    },

    /// Wooden bridge
    WoodenBridge {
        plank_width: f32,
        support_spacing: f32,
    },

    /// Stone bridge
    StoneBridge {
        arch_count: u8,
        stone_type: StoneType,
    },

    /// Railroad tracks
    Railroad {
        rail_gauge: f32,
        tie_spacing: f32,
        electrified: bool,
    },
}

/// Road condition affecting appearance
#[derive(Debug, Clone, PartialEq)]
pub enum RoadCondition {
    /// Well maintained
    Excellent,
    /// Some wear but functional
    Good,
    /// Visible damage, some potholes
    Fair,
    /// Significant damage
    Poor,
    /// Heavily damaged, barely passable
    Destroyed,
}

/// Stone types for bridges and structures
#[derive(Debug, Clone, PartialEq)]
pub enum StoneType {
    Granite,
    Limestone,
    Sandstone,
    Brick,
}

/// Generated geometry for road rendering
#[derive(Debug, Clone)]
pub struct RoadGeometry {
    /// Vertices forming road surface
    pub vertices: Vec<RoadVertex>,

    /// Indices for triangle rendering
    pub indices: Vec<u32>,

    /// UV coordinates for texturing
    pub uvs: Vec<Vec2>,

    /// Vertex colors for detail
    pub colors: Vec<[f32; 4]>,

    /// C++ road-strip lateral sample positions for each collapsed two-vertex row.
    pub row_height_samples: Vec<Vec<Vec3>>,

    /// Geometry for road edges/shoulders
    pub edge_geometry: Option<EdgeGeometry>,

    /// Geometry for road markings
    pub marking_geometry: Option<MarkingGeometry>,
}

/// Vertex data for road surfaces
#[derive(Debug, Clone)]
pub struct RoadVertex {
    /// World position
    pub position: [f32; 3],

    /// Surface normal
    pub normal: [f32; 3],

    /// Texture coordinates
    pub tex_coords: [f32; 2],

    /// Vertex color
    pub color: [f32; 4],

    /// Distance along road (for animated textures)
    pub road_distance: f32,
}

/// Minimap-ready road sample point.
#[derive(Debug, Clone, Copy)]
pub struct RoadMinimapSample {
    pub position: Vec3,
    pub width: f32,
    pub tint_rgb: [u8; 3],
}

/// High level road management system

/// Geometry for road edges and shoulders
#[derive(Debug, Clone)]
pub struct EdgeGeometry {
    pub vertices: Vec<RoadVertex>,
    pub indices: Vec<u32>,
    pub width: f32,
}

/// Geometry for road markings and signs
#[derive(Debug, Clone)]
pub struct MarkingGeometry {
    pub vertices: Vec<RoadVertex>,
    pub indices: Vec<u32>,
    pub marking_type: MarkingType,
}

/// Types of road markings
#[derive(Debug, Clone, PartialEq)]
pub enum MarkingType {
    /// Center line dividing traffic
    CenterLine,
    /// Lane separator
    LaneLine,
    /// Edge line marking road boundary
    EdgeLine,
    /// Crosswalk markings
    Crosswalk,
    /// Stop line at intersections
    StopLine,
    /// Directional arrows
    Arrow(ArrowType),
}

/// Types of directional arrows
#[derive(Debug, Clone, PartialEq)]
pub enum ArrowType {
    Straight,
    Left,
    Right,
    LeftStraight,
    RightStraight,
    UTurn,
}

/// Road intersection handling multiple road connections
#[derive(Debug, Clone)]
pub struct RoadIntersection {
    /// Unique identifier
    pub id: u32,

    /// World position of intersection center
    pub position: Vec3,

    /// Connected road segments
    pub connected_segments: Vec<RoadSegmentId>,

    /// Intersection type
    pub intersection_type: IntersectionType,

    /// Traffic control (if any)
    pub traffic_control: Option<TrafficControl>,

    /// Custom geometry for intersection
    pub geometry: Option<RoadGeometry>,
}

/// Types of road intersections
#[derive(Debug, Clone, PartialEq)]
pub enum IntersectionType {
    /// Simple T-junction
    TJunction,
    /// Four-way intersection
    Crossroads,
    /// Roundabout
    Roundabout { radius: f32 },
    /// Highway on/off ramp
    Ramp,
}

/// Traffic control systems at intersections
#[derive(Debug, Clone, PartialEq)]
pub enum TrafficControl {
    /// No traffic control
    None,
    /// Stop signs
    StopSign,
    /// Traffic lights
    TrafficLight {
        cycle_time: f32,
        current_phase: TrafficPhase,
    },
    /// Yield signs
    YieldSign,
}

/// Traffic light phases
#[derive(Debug, Clone, PartialEq)]
pub enum TrafficPhase {
    NorthSouthGreen,
    NorthSouthYellow,
    EastWestGreen,
    EastWestYellow,
    AllRed,
}

/// Configuration for road generation
#[derive(Debug, Clone)]
pub struct RoadGenerationConfig {
    /// Default road width
    pub default_width: f32,

    /// Curve tessellation resolution
    pub curve_resolution: u32,

    /// Maximum curve deviation
    pub max_curve_deviation: f32,

    /// Minimum segment length
    pub min_segment_length: f32,

    /// Intersection merge distance
    pub intersection_merge_distance: f32,

    /// Whether to generate edge geometry
    pub generate_edges: bool,

    /// Whether to generate road markings
    pub generate_markings: bool,
}

/// Performance statistics for road system
#[derive(Debug, Default)]
pub struct RoadStats {
    pub total_roads: u32,
    pub total_segments: u32,
    pub total_intersections: u32,
    pub total_vertices: u32,
    pub total_triangles: u32,
    pub geometry_memory: u64,
    pub generation_time: std::time::Duration,
    pub render_calls: u64,
}

impl Default for RoadSegmentProperties {
    fn default() -> Self {
        Self {
            elevation: 0.0,
            banking: 0.0,
            roughness: 0.1,
            has_guardrails: false,
            has_markings: false,
            texture_override: None,
            synthetic_intersection: None,
            w3d_miters: [None; 2],
            endpoint_start_count: 0,
            endpoint_end_count: 0,
            endpoint_start_last: true,
            endpoint_end_last: true,
            endpoint_start_multi: false,
            endpoint_end_multi: false,
        }
    }
}

impl Default for RoadGenerationConfig {
    fn default() -> Self {
        Self {
            default_width: 8.0,
            curve_resolution: 16,
            max_curve_deviation: 2.0,
            min_segment_length: 5.0,
            intersection_merge_distance: 15.0,
            generate_edges: true,
            generate_markings: true,
        }
    }
}

impl Road {
    /// Create new road
    pub fn new(id: RoadId, name: String, road_type: RoadType) -> Self {
        Self {
            id,
            name,
            road_type,
            segments: Vec::new(),
            affects_movement: true,
            speed_modifier: 1.2, // Roads typically increase movement speed
            priority: 0,
            visible: true,
        }
    }

    /// Add segment to road
    pub fn add_segment(&mut self, segment_id: RoadSegmentId) {
        if !self.segments.contains(&segment_id) {
            self.segments.push(segment_id);
        }
    }

    /// Remove segment from road
    pub fn remove_segment(&mut self, segment_id: RoadSegmentId) {
        self.segments.retain(|&id| id != segment_id);
    }

    /// Get total road length
    pub fn get_length(&self, segments: &HashMap<RoadSegmentId, RoadSegment>) -> f32 {
        self.segments
            .iter()
            .filter_map(|&id| segments.get(&id))
            .map(|segment| segment.get_length())
            .sum()
    }
}
