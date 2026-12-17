//! CPU-side parity port for C++ `W3DDevice/GameClient/W3DTerrainTracks.cpp`.

use game_engine::map_object::MAP_XY_FACTOR;
use glam::Vec3;
use generals_presentation::draw::NativeTerrainTrackBinding;

/// C++ `MAX_TRACK_EDGE_COUNT`.
pub const MAX_TRACK_EDGE_COUNT: usize = 100;
/// C++ `MAX_TRACK_OPAQUE_EDGE`.
pub const MAX_TRACK_OPAQUE_EDGE: usize = 25;
/// C++ `FADE_TIME_FRAMES`.
pub const FADE_TIME_FRAMES: i32 = 300_000;
/// Amount C++ raises bridge-layer tracks above bridge geometry.
pub const BRIDGE_OFFSET_FACTOR: f32 = 0.25;
/// C++ default spacing fallback from `computeTrackSpacing`.
pub const DEFAULT_TRACK_SPACING: f32 = MAP_XY_FACTOR * 1.4;
/// C++ `DEFAULT_TRACK_WIDTH`.
pub const DEFAULT_TRACK_WIDTH: f32 = 4.0;

/// C++ `computeTrackSpacing`.
pub fn compute_track_spacing(left_tread_bone: Option<Vec3>, right_tread_bone: Option<Vec3>) -> f32 {
    match (left_tread_bone, right_tread_bone) {
        (Some(left), Some(right)) => (right - left).length() + DEFAULT_TRACK_WIDTH,
        _ => DEFAULT_TRACK_SPACING,
    }
}

/// Height/normal provider used by the terrain track port.
pub trait TerrainTrackHeightProvider {
    /// Ground height and terrain normal.
    fn ground_height_and_normal(&self, x: f32, y: f32) -> (f32, Vec3);

    /// Non-ground layer height and normal.
    fn layer_height_and_normal(&self, x: f32, y: f32) -> (f32, Vec3) {
        self.ground_height_and_normal(x, y)
    }
}

/// Layer used by the track owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerrainTrackLayer {
    /// Ground layer.
    Ground,
    /// Non-ground layer such as bridge.
    Other,
}

/// C++ `VertexFormatXYZDUV1` subset emitted for track rendering.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct TerrainTrackVertex {
    /// World X.
    pub x: f32,
    /// World Y.
    pub y: f32,
    /// World Z.
    pub z: f32,
    /// Packed diffuse, including alpha fade.
    pub diffuse: u32,
    /// U coordinate.
    pub u1: f32,
    /// V coordinate.
    pub v1: f32,
}

/// Draw range for one track object inside a flush buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TerrainTrackDrawRange {
    /// Track handle.
    pub handle: usize,
    /// First vertex in the combined buffer.
    pub first_vertex: usize,
    /// Vertex count.
    pub vertex_count: usize,
    /// First index in the combined index buffer.
    pub first_index: usize,
    /// Index count.
    pub index_count: usize,
    /// Texture name bound to this track object.
    pub texture_name: String,
}

/// CPU flush output for all visible track marks.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TerrainTracksFlush {
    /// Vertices for all flushed tracks.
    pub vertices: Vec<TerrainTrackVertex>,
    /// Indices for all flushed tracks.
    pub indices: Vec<u16>,
    /// Per-track draw ranges.
    pub ranges: Vec<TerrainTrackDrawRange>,
}

/// C++ `edgeInfo`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TerrainTrackEdge {
    /// Left/right endpoints.
    pub endpoint_pos: [Vec3; 2],
    /// Left/right endpoint UVs.
    pub endpoint_uv: [[f32; 2]; 2],
    /// Sync time when edge was added.
    pub time_added: i32,
    /// Remember the receiver even after the vehicle leaves a bridge.
    pub layer: TerrainTrackLayer,
    /// Current alpha.
    pub alpha: f32,
    /// Enhanced load of the vehicle that pressed this edge (1 = authored).
    pub weight: f32,
}

impl Default for TerrainTrackEdge {
    fn default() -> Self {
        Self {
            endpoint_pos: [Vec3::ZERO; 2],
            endpoint_uv: [[0.0; 2]; 2],
            time_added: 0,
            layer: TerrainTrackLayer::Ground,
            alpha: 0.0,
            weight: 1.0,
        }
    }
}

/// Track mark render object.
#[derive(Debug, Clone)]
pub struct TerrainTracksRenderObjClass {
    edges: Vec<TerrainTrackEdge>,
    last_anchor: Vec3,
    top_index: usize,
    bottom_index: usize,
    active_edge_count: usize,
    total_edges_added: usize,
    have_anchor: bool,
    have_cap: bool,
    bound: bool,
    airborne: bool,
    width: f32,
    length: f32,
    texture_name: String,
    lowercase_texture_name: Option<String>,
    owner_layer: TerrainTrackLayer,
    receiving_binding: Option<NativeTerrainTrackBinding>,
    really_visible: bool,
    weight: f32,
}

impl TerrainTracksRenderObjClass {
    /// Construct empty track object.
    pub fn new(max_edges: usize) -> Self {
        Self {
            edges: vec![TerrainTrackEdge::default(); max_edges],
            last_anchor: Vec3::new(0.0, 1.0, 2.25),
            top_index: 0,
            bottom_index: 0,
            active_edge_count: 0,
            total_edges_added: 0,
            have_anchor: false,
            have_cap: true,
            bound: false,
            airborne: false,
            width: DEFAULT_TRACK_WIDTH,
            length: DEFAULT_TRACK_SPACING,
            texture_name: String::new(),
            lowercase_texture_name: None,
            owner_layer: TerrainTrackLayer::Ground,
            receiving_binding: None,
            really_visible: true,
            weight: 1.0,
        }
    }

    /// C++ `freeTerrainTracksResources`.
    pub fn free_terrain_tracks_resources(&mut self) {
        self.have_anchor = false;
        self.have_cap = true;
        self.top_index = 0;
        self.bottom_index = 0;
        self.active_edge_count = 0;
        self.total_edges_added = 0;
        self.bound = false;
        self.airborne = false;
        self.owner_layer = TerrainTrackLayer::Ground;
        self.receiving_binding = None;
        self.weight = 1.0;
        self.texture_name.clear();
        self.lowercase_texture_name = None;
    }

    /// C++ `init`.
    pub fn init(&mut self, width: f32, length: f32, texture_name: impl Into<String>) {
        self.free_terrain_tracks_resources();
        self.width = width;
        self.length = length;
        self.texture_name = texture_name.into();
        self.lowercase_texture_name = self
            .texture_name
            .bytes()
            .any(|byte| byte.is_ascii_uppercase())
            .then(|| self.texture_name.to_ascii_lowercase());
        self.really_visible = true;
        self.bound = true;
    }

    /// C++ `setAirborne`.
    pub fn set_airborne(&mut self) {
        self.airborne = true;
    }

    /// Enhanced vehicle load stamped on the following edges. Classic never
    /// calls this, so every edge keeps the authored weight of 1.
    pub fn set_weight(&mut self, weight: f32) {
        self.weight = if weight.is_finite() { weight } else { 1.0 };
    }

    /// Set owner layer used for bridge height selection.
    pub fn set_owner_layer(&mut self, layer: TerrainTrackLayer) {
        self.owner_layer = layer;
    }

    /// Set visibility used by flush.
    pub fn set_really_visible(&mut self, visible: bool) {
        self.really_visible = visible;
    }

    /// C++ `addEdgeToTrack`.
    pub fn add_edge_to_track<M: TerrainTrackHeightProvider>(
        &mut self,
        terrain: &M,
        x: f32,
        y: f32,
        sync_time: i32,
        max_edges: usize,
    ) {
        if !self.have_anchor {
            let (height, _) = self.sample_height_normal(terrain, x, y);
            self.last_anchor = Vec3::new(x, y, height);
            self.have_anchor = true;
            self.airborne = true;
            self.have_cap = true;
            return;
        }

        self.have_cap = false;
        let (height, normal) = self.sample_height_normal(terrain, x, y);
        let pos = Vec3::new(x, y, height);
        let mut dir = pos - self.last_anchor;
        if dir.length_squared() < self.length * self.length {
            return;
        }

        self.reserve_edge_slot(max_edges);
        dir.z = 0.0;
        let dir = dir.normalize_or_zero();
        // W3DTerrainTracks keeps the cross-product length on slopes.
        let side = dir.cross(normal);
        let alpha = if self.airborne || self.active_edge_count <= 1 {
            0.0
        } else {
            1.0
        };
        self.write_top_edge(pos, side, sync_time, alpha);
        self.airborne = false;
        self.last_anchor = pos;
        self.active_edge_count += 1;
        self.total_edges_added += 1;
        self.top_index += 1;
    }

    /// C++ `addCapEdgeToTrack`.
    pub fn add_cap_edge_to_track<M: TerrainTrackHeightProvider>(
        &mut self,
        terrain: &M,
        x: f32,
        y: f32,
        sync_time: i32,
        max_edges: usize,
    ) {
        if self.have_cap {
            return;
        }
        if self.active_edge_count == 1 {
            self.have_cap = true;
            self.have_anchor = false;
            return;
        }

        let (height, normal) = self.sample_height_normal(terrain, x, y);
        let pos = Vec3::new(x, y, height);
        let mut dir = pos - self.last_anchor;
        if dir.length_squared() < self.length * self.length {
            let mut last_added = self.top_index as isize - 1;
            if last_added < 0 {
                last_added = max_edges as isize - 1;
            }
            self.edges[last_added as usize].alpha = 0.0;
            self.have_cap = true;
            self.have_anchor = false;
            return;
        }

        self.reserve_edge_slot(max_edges);
        dir.z = 0.0;
        let dir = dir.normalize_or_zero();
        let side = dir.cross(normal);
        self.write_top_edge(pos, side, sync_time, 0.0);
        self.last_anchor = pos;
        self.active_edge_count += 1;
        self.total_edges_added += 1;
        self.top_index += 1;
        self.have_cap = true;
        self.have_anchor = false;
    }

    /// Active edge count.
    pub fn active_edge_count(&self) -> usize {
        self.active_edge_count
    }

    /// C++ `m_haveAnchor`.
    pub fn have_anchor(&self) -> bool {
        self.have_anchor
    }

    /// C++ `m_haveCap`.
    pub fn have_cap(&self) -> bool {
        self.have_cap
    }

    /// Ordered active edges, oldest first.
    pub fn active_edges(&self, max_edges: usize) -> Vec<TerrainTrackEdge> {
        (0..self.active_edge_count)
            .map(|i| self.edges[(self.bottom_index + i) % max_edges])
            .collect()
    }

    pub(crate) fn texture_key(&self) -> &str {
        self.lowercase_texture_name.as_deref().unwrap_or(&self.texture_name)
    }

    pub(crate) fn append_draw_vertices(
        &self,
        config: TerrainTracksConfig,
        diffuse_light: u32,
        vertices: &mut Vec<TerrainTrackVertex>,
    ) {
        self.append_imprints(config, diffuse_light, vertices, |_, alpha| (alpha, 1.0));
    }

    pub(crate) fn append_imprints(
        &self,
        config: TerrainTracksConfig,
        diffuse_light: u32,
        vertices: &mut Vec<TerrainTrackVertex>,
        // Returns the edge alpha and an RGB shade (1 keeps the lighting).
        response: impl Fn(&TerrainTrackEdge, f32) -> (f32, f32),
    ) {
        let count = self.active_edge_count;
        let max_edges = config.max_tank_track_edges;
        let opaque = config.max_tank_track_opaque_edges;
        let num_faded_edges = (max_edges - opaque).max(1) as f32;
        // The active ring spans at most two contiguous slices, oldest first.
        let first_count = count.min(max_edges - self.bottom_index);
        let edges = self.edges[self.bottom_index..self.bottom_index + first_count]
            .iter()
            .chain(&self.edges[..count - first_count]);
        let rgb = diffuse_light & 0x00ff_ffff;
        vertices.reserve(count * 2);
        for (i, edge) in edges.enumerate() {
            let mut distance_fade = 1.0;
            if count - 1 - i >= opaque {
                distance_fade = 1.0 - (count - i - opaque) as f32 / num_faded_edges;
            }
            let (opacity, shade) = response(edge, edge.alpha);
            let alpha = ((distance_fade * opacity * 255.0) as u32).min(255);
            let rgb = if shade == 1.0 { rgb } else { shade_rgb(rgb, shade) };
            let diffuse = rgb | (alpha << 24);
            for (pos, uv) in edge.endpoint_pos.into_iter().zip(edge.endpoint_uv) {
                vertices.push(TerrainTrackVertex {
                    x: pos.x,
                    y: pos.y,
                    z: pos.z,
                    diffuse,
                    u1: uv[0],
                    v1: uv[1],
                });
            }
        }
    }

    /// Bound flag.
    pub fn bound(&self) -> bool {
        self.bound
    }

    fn sample_height_normal<M: TerrainTrackHeightProvider>(
        &self,
        terrain: &M,
        x: f32,
        y: f32,
    ) -> (f32, Vec3) {
        match self.owner_layer {
            TerrainTrackLayer::Ground => terrain.ground_height_and_normal(x, y),
            TerrainTrackLayer::Other => {
                let (height, normal) = terrain.layer_height_and_normal(x, y);
                (height + BRIDGE_OFFSET_FACTOR, normal)
            }
        }
    }

    fn reserve_edge_slot(&mut self, max_edges: usize) {
        if self.active_edge_count >= max_edges {
            self.bottom_index = (self.bottom_index + 1) % max_edges;
            self.active_edge_count -= 1;
        }
        if self.top_index >= max_edges {
            self.top_index = 0;
        }
    }

    fn write_top_edge(&mut self, pos: Vec3, side: Vec3, sync_time: i32, alpha: f32) {
        let z_lift = 0.2 * MAP_XY_FACTOR;
        let left = pos - side * (self.width * 0.5) + Vec3::new(0.0, 0.0, z_lift);
        let right = pos + side * (self.width * 0.5) + Vec3::new(0.0, 0.0, z_lift);
        let odd = (self.total_edges_added & 1) != 0;
        self.edges[self.top_index] = TerrainTrackEdge {
            endpoint_pos: [left, right],
            endpoint_uv: if odd {
                [[0.0, 0.0], [1.0, 0.0]]
            } else {
                [[0.0, 1.0], [1.0, 1.0]]
            },
            time_added: sync_time,
            layer: self.owner_layer,
            alpha,
            weight: self.weight,
        };
    }

    fn clear_track_edges(&mut self, max_edges: usize) {
        self.edges.resize(max_edges, TerrainTrackEdge::default());
        self.have_anchor = false;
        self.have_cap = true;
        self.top_index = 0;
        self.bottom_index = 0;
        self.active_edge_count = 0;
        self.total_edges_added = 0;
    }
}

fn shade_rgb(rgb: u32, shade: f32) -> u32 {
    let shade = shade.clamp(0.0, 1.0);
    [0, 8, 16].into_iter().fold(0, |out, shift| {
        let channel = ((rgb >> shift) & 0xff) as f32 * shade;
        out | ((channel as u32).min(255) << shift)
    })
}

/// Enhanced imprint of one edge: heavier vehicles and softer ground press
/// deeper, darker ruts; light ones leave fainter marks. `softness` is 0 on
/// rock or paving, 1 in snow. A weight of 1 returns `opacity` unchanged. Returns the opacity and RGB shade for `append_imprints`.
#[must_use]
pub fn weighted_imprint(opacity: f32, weight: f32, softness: f32) -> (f32, f32) {
    if opacity <= 0.0 {
        return (0.0, 1.0);
    }
    let load = weight.clamp(0.5, 1.6);
    let soft = softness.clamp(0.0, 1.0);
    let opacity = (opacity * (1.0 + (load - 1.0) * (0.5 + soft))).clamp(0.0, 1.0);
    // Only extra load darkens; a load of exactly 1 is the existing imprint.
    let shade = 1.0 - 0.45 * soft * (load - 1.0).max(0.0);
    (opacity, shade)
}

/// Track system configuration matching GlobalData inputs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TerrainTracksConfig {
    /// Maximum terrain track modules.
    pub max_terrain_tracks: usize,
    /// Maximum edges per track.
    pub max_tank_track_edges: usize,
    /// Number of newest edges that stay opaque before forced distance fade.
    pub max_tank_track_opaque_edges: usize,
    /// Fade delay in sync-time units.
    pub max_tank_track_fade_delay: i32,
    /// Global make-track-marks flag.
    pub make_track_marks: bool,
}

impl Default for TerrainTracksConfig {
    fn default() -> Self {
        Self {
            max_terrain_tracks: 64,
            max_tank_track_edges: MAX_TRACK_EDGE_COUNT,
            max_tank_track_opaque_edges: MAX_TRACK_OPAQUE_EDGE,
            max_tank_track_fade_delay: FADE_TIME_FRAMES,
            make_track_marks: true,
        }
    }
}

impl TerrainTracksConfig {
    /// Convert the receiving world's GameData values using the existing
    /// fallback for non-positive limits.
    pub fn from_rules(rules: &game_engine::common::ini::ini_game_data::TerrainTrackRules) -> Self {
        let defaults = Self::default();
        let positive = |value: i32, fallback: usize| {
            usize::try_from(value)
                .ok()
                .filter(|value| *value > 0)
                .unwrap_or(fallback)
        };
        Self {
            max_terrain_tracks: positive(rules.max_terrain_tracks, defaults.max_terrain_tracks),
            max_tank_track_edges: positive(
                rules.max_tank_track_edges,
                defaults.max_tank_track_edges,
            ),
            max_tank_track_opaque_edges: positive(
                rules.max_tank_track_opaque_edges,
                defaults.max_tank_track_opaque_edges,
            ),
            max_tank_track_fade_delay: if rules.max_tank_track_fade_delay > 0 {
                rules.max_tank_track_fade_delay
            } else {
                defaults.max_tank_track_fade_delay
            },
            make_track_marks: rules.make_track_marks,
        }
    }
}

/// CPU pool equivalent of C++ `TerrainTracksRenderObjClassSystem`.
#[derive(Debug, Clone)]
pub struct TerrainTracksRenderObjClassSystem {
    tracks: Vec<TerrainTracksRenderObjClass>,
    free_modules: Vec<usize>,
    used_modules: Vec<usize>,
    edges_to_flush: usize,
    config: TerrainTracksConfig,
}

impl TerrainTracksRenderObjClassSystem {
    pub fn config(&self) -> TerrainTracksConfig {
        self.config
    }
    /// Construct and preallocate track objects.
    pub fn new(config: TerrainTracksConfig) -> Self {
        let max_edges = config.max_tank_track_edges;
        let tracks = (0..config.max_terrain_tracks)
            .map(|_| TerrainTracksRenderObjClass::new(max_edges))
            .collect::<Vec<_>>();
        let free_modules = (0..config.max_terrain_tracks).rev().collect();
        Self {
            tracks,
            free_modules,
            used_modules: Vec::new(),
            edges_to_flush: 0,
            config,
        }
    }

    /// C++ `bindTrack`.
    pub fn bind_track(
        &mut self,
        width: f32,
        length: f32,
        texture_name: impl Into<String>,
    ) -> Option<usize> {
        let handle = self.free_modules.pop()?;
        self.tracks[handle].init(width, length, texture_name);
        self.used_modules.insert(0, handle);
        Some(handle)
    }

    pub(crate) fn bind_receiving_track(
        &mut self,
        width: f32,
        length: f32,
        texture_name: &str,
    ) -> Option<NativeTerrainTrackBinding> {
        if !self.config.make_track_marks {
            return None;
        }
        let slot = self.bind_track(width, length, texture_name)?;
        let binding = NativeTerrainTrackBinding::new(slot);
        self.tracks[slot].receiving_binding = Some(binding.clone());
        Some(binding)
    }

    pub(crate) fn receives_track(&self, binding: &NativeTerrainTrackBinding) -> bool {
        self.tracks
            .get(binding.slot())
            .and_then(|track| track.receiving_binding.as_ref())
            .is_some_and(|current| current.matches(binding))
    }

    pub(crate) fn has_receiving_tracks(&self) -> bool {
        self.used_modules.iter().any(|&slot| self.tracks[slot].receiving_binding.is_some())
    }

    pub(crate) fn retire_receiving_track(&mut self, binding: &NativeTerrainTrackBinding) -> bool {
        if !self.receives_track(binding) {
            return false;
        }
        self.unbind_track(binding.slot());
        true
    }

    pub(crate) fn retire_receiving_tracks_after_drawable_reset(&mut self) {
        for &slot in &self.used_modules {
            let track = &mut self.tracks[slot];
            if track.receiving_binding.take().is_some() {
                track.bound = false;
                track.owner_layer = TerrainTrackLayer::Ground;
            }
        }
    }

    /// C++ `unbindTrack`.
    pub fn unbind_track(&mut self, handle: usize) {
        if let Some(track) = self.tracks.get_mut(handle) {
            track.bound = false;
            track.owner_layer = TerrainTrackLayer::Ground;
            track.receiving_binding = None;
        }
    }

    /// Access a track.
    pub fn track(&self, handle: usize) -> Option<&TerrainTracksRenderObjClass> {
        self.tracks.get(handle)
    }

    /// Mutable track access.
    pub fn track_mut(&mut self, handle: usize) -> Option<&mut TerrainTracksRenderObjClass> {
        self.tracks.get_mut(handle)
    }

    /// Add edge through system config.
    pub fn add_edge_to_track<M: TerrainTrackHeightProvider>(
        &mut self,
        handle: usize,
        terrain: &M,
        x: f32,
        y: f32,
        sync_time: i32,
    ) {
        if let Some(track) = self.tracks.get_mut(handle) {
            track.add_edge_to_track(terrain, x, y, sync_time, self.config.max_tank_track_edges);
        }
    }

    /// Add cap edge through system config.
    pub fn add_cap_edge_to_track<M: TerrainTrackHeightProvider>(
        &mut self,
        handle: usize,
        terrain: &M,
        x: f32,
        y: f32,
        sync_time: i32,
    ) {
        if let Some(track) = self.tracks.get_mut(handle) {
            track.add_cap_edge_to_track(terrain, x, y, sync_time, self.config.max_tank_track_edges);
        }
    }

    /// C++ `Render` counter behavior.
    pub fn submit_render(&mut self, handle: usize) {
        let Some(track) = self.tracks.get(handle) else {
            return;
        };
        if self.config.make_track_marks && track.active_edge_count >= 2 {
            self.edges_to_flush += track.active_edge_count;
        }
    }

    /// C++ `update`.
    pub fn update(&mut self, sync_time: i32) {
        let max_edges = self.config.max_tank_track_edges;
        let mut release = Vec::new();
        for &handle in &self.used_modules {
            let track = &mut self.tracks[handle];
            if !self.config.make_track_marks {
                track.have_anchor = false;
            }

            let mut i = 0;
            let mut index = track.bottom_index;
            while i < track.active_edge_count {
                if index >= max_edges {
                    index = 0;
                }
                let mut diff = 1.0
                    - sync_time.wrapping_sub(track.edges[index].time_added) as f32
                        / self.config.max_tank_track_fade_delay as f32;
                if diff < 0.0 {
                    diff = 0.0;
                }
                if track.edges[index].alpha > 0.0 {
                    track.edges[index].alpha = diff;
                }
                if diff == 0.0 {
                    track.bottom_index = (track.bottom_index + 1) % max_edges;
                    track.active_edge_count -= 1;
                }
                i += 1;
                index += 1;
            }
            if track.active_edge_count == 0 && !track.bound {
                release.push(handle);
            }
        }

        for handle in release {
            self.release_track(handle);
        }
    }

    /// C++ `flush`, CPU vertex/index construction.
    pub fn flush(&mut self, diffuse_light: u32) -> TerrainTracksFlush {
        let mut flush = TerrainTracksFlush::default();
        self.flush_into(diffuse_light, &mut flush);
        flush
    }

    /// Native terrain draws the visible bands directly in WW3D used-list order.
    pub(crate) fn native_draw_bands(
        &mut self,
    ) -> impl Iterator<Item = &TerrainTracksRenderObjClass> {
        self.edges_to_flush = 0;
        let enabled = self.config.make_track_marks;
        self.visible_bands().filter_map(move |(_, track)| enabled.then_some(track))
    }

    fn visible_bands(&self) -> impl Iterator<Item = (usize, &TerrainTracksRenderObjClass)> {
        self.used_modules.iter().filter_map(|&handle| {
            let track = &self.tracks[handle];
            (track.really_visible && track.active_edge_count >= 2).then_some((handle, track))
        })
    }

    fn flush_into(&mut self, diffuse_light: u32, flush: &mut TerrainTracksFlush) {
        flush.vertices.clear();
        flush.indices.clear();
        flush.ranges.clear();
        if std::mem::take(&mut self.edges_to_flush) < 2 {
            return;
        }

        for (handle, track) in self.visible_bands() {
            let first_vertex = flush.vertices.len();
            let first_index = flush.indices.len();
            track.append_draw_vertices(self.config, diffuse_light, &mut flush.vertices);
            for i in 0..(track.active_edge_count - 1) {
                let base = (first_vertex + i * 2) as u32;
                flush.indices.extend(track_quad_indices(base).map(|index| index as u16));
            }
            flush.ranges.push(TerrainTrackDrawRange {
                handle,
                first_vertex,
                vertex_count: track.active_edge_count * 2,
                first_index,
                index_count: (track.active_edge_count - 1) * 6,
                texture_name: track.texture_name.clone(),
            });
        }
    }

    /// C++ `Reset`.
    pub fn reset(&mut self) {
        for handle in std::mem::take(&mut self.used_modules) {
            self.tracks[handle].free_terrain_tracks_resources();
            self.free_modules.push(handle);
        }
        self.edges_to_flush = 0;
    }

    /// C++ `clearTracks`.
    pub fn clear_tracks(&mut self) {
        for &handle in &self.used_modules {
            self.tracks[handle].clear_track_edges(self.config.max_tank_track_edges);
        }
        self.edges_to_flush = 0;
    }

    /// C++ `setDetail`.
    pub fn set_detail(&mut self, config: TerrainTracksConfig) {
        self.clear_tracks();
        let old_modules = self.config.max_terrain_tracks;
        self.config = TerrainTracksConfig {
            max_terrain_tracks: old_modules,
            ..config
        };
        for track in &mut self.tracks {
            track.clear_track_edges(self.config.max_tank_track_edges);
        }
        self.edges_to_flush = 0;
    }

    fn release_track(&mut self, handle: usize) {
        if let Some(pos) = self.used_modules.iter().position(|&id| id == handle) {
            self.used_modules.remove(pos);
            self.tracks[handle].free_terrain_tracks_resources();
            self.free_modules.push(handle);
        }
    }
}

pub(crate) fn track_quad_indices(base: u32) -> [u32; 6] {
    [base, base + 1, base + 3, base, base + 3, base + 2]
}

impl Default for TerrainTracksRenderObjClassSystem {
    fn default() -> Self {
        Self::new(TerrainTracksConfig::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FlatTerrain;

    impl TerrainTrackHeightProvider for FlatTerrain {
        fn ground_height_and_normal(&self, _x: f32, _y: f32) -> (f32, Vec3) {
            (10.0, Vec3::Z)
        }

        fn layer_height_and_normal(&self, _x: f32, _y: f32) -> (f32, Vec3) {
            (20.0, Vec3::Z)
        }
    }

    fn config() -> TerrainTracksConfig {
        TerrainTracksConfig {
            max_terrain_tracks: 2,
            max_tank_track_edges: 4,
            max_tank_track_opaque_edges: 2,
            max_tank_track_fade_delay: 100,
            make_track_marks: true,
        }
    }

    #[test]
    fn heavier_loads_press_deeper_darker_ruts_on_soft_ground_only() {
        // A load of 1 is the existing imprint on every surface.
        for soft in [0.0, 0.35, 0.7, 1.0] {
            assert_eq!(weighted_imprint(0.6, 1.0, soft), (0.6, 1.0));
        }
        let (light, light_shade) = weighted_imprint(0.6, 0.7, 0.9);
        let (heavy, heavy_shade) = weighted_imprint(0.6, 1.4, 0.9);
        assert!(light < 0.6 && heavy > 0.6);
        assert_eq!(light_shade, 1.0);
        assert!(heavy_shade < 1.0);
        // Paving does not darken; softer ground darkens more.
        assert_eq!(weighted_imprint(0.6, 1.4, 0.0).1, 1.0);
        assert!(weighted_imprint(0.6, 1.4, 1.0).1 < weighted_imprint(0.6, 1.4, 0.35).1);
        assert_eq!(weighted_imprint(0.0, 1.4, 1.0), (0.0, 1.0));
    }

    #[test]
    fn edges_remember_the_load_that_pressed_them() {
        crate::test_support::ensure_ambient_host();
        let terrain = FlatTerrain;
        let mut system = TerrainTracksRenderObjClassSystem::new(config());
        let handle = system.bind_track(4.0, 10.0, "tracks.tga").unwrap();
        system.add_edge_to_track(handle, &terrain, 0.0, 0.0, 0);
        system.add_edge_to_track(handle, &terrain, 20.0, 0.0, 1);
        system.track_mut(handle).unwrap().set_weight(1.3);
        system.add_edge_to_track(handle, &terrain, 40.0, 0.0, 2);
        let edges = system.track(handle).unwrap().active_edges(4);
        assert_eq!(edges[0].weight, 1.0, "Classic edges keep the authored load");
        assert_eq!(edges.last().unwrap().weight, 1.3);
        let mut plain = Vec::new();
        system.track(handle).unwrap().append_draw_vertices(config(), 0x0012_3456, &mut plain);
        assert!(plain.iter().all(|v| v.diffuse & 0x00ff_ffff == 0x0012_3456));
        let mut shaded = Vec::new();
        system.track(handle).unwrap().append_imprints(config(), 0x0064_6464, &mut shaded, |edge, alpha| {
            // Judge the shade alone; a far restart edge is transparent.
            let _ = alpha;
            weighted_imprint(1.0, edge.weight, 1.0)
        });
        assert!(shaded.last().unwrap().diffuse & 0xff < 0x64);
        // Rebinding the slot restores the authored load.
        system.unbind_track(handle);
        system.update(1000);
        let handle = system.bind_track(4.0, 10.0, "tracks.tga").unwrap();
        assert_eq!(system.track(handle).unwrap().weight, 1.0);
    }

    #[test]
    fn first_edge_only_sets_anchor() {
        crate::test_support::ensure_ambient_host();
        let terrain = FlatTerrain;
        let mut system = TerrainTracksRenderObjClassSystem::new(config());
        let handle = system.bind_track(4.0, 10.0, "tracks.tga").unwrap();

        system.add_edge_to_track(handle, &terrain, 0.0, 0.0, 0);

        assert_eq!(system.track(handle).unwrap().active_edge_count(), 0);
    }

    #[test]
    fn second_far_edge_adds_transparent_restart_edge() {
        crate::test_support::ensure_ambient_host();
        let terrain = FlatTerrain;
        let mut system = TerrainTracksRenderObjClassSystem::new(config());
        let handle = system.bind_track(4.0, 10.0, "tracks.tga").unwrap();
        system.add_edge_to_track(handle, &terrain, 0.0, 0.0, 0);
        system.add_edge_to_track(handle, &terrain, 20.0, 0.0, 1);

        let edge = system.track(handle).unwrap().active_edges(4)[0];
        assert_eq!(edge.alpha, 0.0);
        assert_eq!(edge.endpoint_uv, [[0.0, 1.0], [1.0, 1.0]]);
    }

    #[test]
    fn cap_near_last_anchor_forces_last_edge_transparent() {
        crate::test_support::ensure_ambient_host();
        let terrain = FlatTerrain;
        let mut system = TerrainTracksRenderObjClassSystem::new(config());
        let handle = system.bind_track(4.0, 10.0, "tracks.tga").unwrap();
        system.add_edge_to_track(handle, &terrain, 0.0, 0.0, 0);
        system.add_edge_to_track(handle, &terrain, 20.0, 0.0, 1);
        system.add_edge_to_track(handle, &terrain, 40.0, 0.0, 2);

        system.add_cap_edge_to_track(handle, &terrain, 41.0, 0.0, 3);

        let edges = system.track(handle).unwrap().active_edges(4);
        assert_eq!(edges.last().unwrap().alpha, 0.0);
    }

    #[test]
    fn update_fades_and_releases_unbound_tracks() {
        crate::test_support::ensure_ambient_host();
        let terrain = FlatTerrain;
        let mut system = TerrainTracksRenderObjClassSystem::new(config());
        let handle = system.bind_track(4.0, 10.0, "tracks.tga").unwrap();
        system.add_edge_to_track(handle, &terrain, 0.0, 0.0, 0);
        system.add_edge_to_track(handle, &terrain, 20.0, 0.0, 1);
        system.add_edge_to_track(handle, &terrain, 40.0, 0.0, 2);
        system.unbind_track(handle);

        system.update(200);

        assert!(!system.track(handle).unwrap().bound());
        assert_eq!(system.track(handle).unwrap().active_edge_count(), 1);

        system.update(201);
        assert_eq!(system.track(handle).unwrap().active_edge_count(), 0);
    }

    #[test]
    fn flush_builds_vertices_indices_and_resets_counter() {
        crate::test_support::ensure_ambient_host();
        let terrain = FlatTerrain;
        let mut system = TerrainTracksRenderObjClassSystem::new(config());
        let handle = system.bind_track(4.0, 10.0, "tracks.tga").unwrap();
        system.add_edge_to_track(handle, &terrain, 0.0, 0.0, 0);
        system.add_edge_to_track(handle, &terrain, 20.0, 0.0, 1);
        system.add_edge_to_track(handle, &terrain, 40.0, 0.0, 2);
        system.submit_render(handle);

        let flush = system.flush(0x0012_3456);

        assert_eq!(flush.vertices.len(), 4);
        assert_eq!(flush.indices, vec![0, 1, 3, 0, 3, 2]);
        assert_eq!(flush.ranges[0].texture_name, "tracks.tga");
        assert_eq!(flush.vertices[0].diffuse & 0x00ff_ffff, 0x0012_3456);
        assert!(system.flush(0x0012_3456).vertices.is_empty());
    }

    #[test]
    fn native_track_draw_bands_use_used_order_and_wrap_edges_and_sync_time() {
        let ground = FlatTerrain;
        let mut tracks = TerrainTracksRenderObjClassSystem::new(config());
        let a = tracks.bind_track(4.0, 10.0, "first.tga").unwrap();
        let b = tracks.bind_track(4.0, 10.0, "second.tga").unwrap();
        let stamp = i32::MAX - 20;
        for handle in [a, b] {
            for x in [0.0, 20.0, 40.0, 60.0, 80.0, 100.0] {
                tracks.add_edge_to_track(handle, &ground, x, 0.0, stamp);
            }
        }
        let first_bands = tracks
            .native_draw_bands()
            .map(|band| band.texture_key().to_owned())
            .collect::<Vec<_>>();
        assert_eq!(first_bands, ["second.tga", "first.tga"]);

        let config = tracks.config();
        let mut vertices = Vec::new();
        tracks
            .native_draw_bands()
            .last()
            .unwrap()
            .append_draw_vertices(config, 0x0012_3456, &mut vertices);
        assert_eq!(vertices.last().unwrap().diffuse, 0xff12_3456);
        let edges = tracks.track(a).unwrap().active_edges(config.max_tank_track_edges);
        assert_eq!(edges.len(), 4);
        assert_eq!(vertices.len(), 8);
        for (pair, edge) in vertices.chunks_exact(2).zip(edges) {
            assert_eq!([pair[0].x, pair[1].x], edge.endpoint_pos.map(|pos| pos.x));
            assert_eq!([pair[0].u1, pair[1].u1], edge.endpoint_uv.map(|uv| uv[0]));
        }

        tracks.track_mut(b).unwrap().set_really_visible(false);
        tracks.update(stamp.wrapping_add(50));
        let mut bands = tracks.native_draw_bands();
        let band = bands.next().unwrap();
        assert!(bands.next().is_none());
        assert_eq!(band.texture_key(), "first.tga");
        vertices.clear();
        band.append_draw_vertices(config, 0x0012_3456, &mut vertices);
        assert_eq!(vertices.last().unwrap().diffuse, 0x7f12_3456);

        drop(bands);
        tracks.config.make_track_marks = false;
        assert!(tracks.native_draw_bands().next().is_none());
    }

    #[test]
    fn bridge_layer_adds_cpp_bridge_offset() {
        crate::test_support::ensure_ambient_host();
        let terrain = FlatTerrain;
        let mut system = TerrainTracksRenderObjClassSystem::new(config());
        let handle = system.bind_track(4.0, 10.0, "tracks.tga").unwrap();
        system
            .track_mut(handle)
            .unwrap()
            .set_owner_layer(TerrainTrackLayer::Other);

        system.add_edge_to_track(handle, &terrain, 0.0, 0.0, 0);
        system.add_edge_to_track(handle, &terrain, 20.0, 0.0, 1);

        system.track_mut(handle).unwrap().set_owner_layer(TerrainTrackLayer::Ground);
        system.add_edge_to_track(handle, &terrain, 40.0, 0.0, 2);
        let edges = system.track(handle).unwrap().active_edges(4);
        assert_eq!(edges[0].layer, TerrainTrackLayer::Other);
        assert_eq!(edges[1].layer, TerrainTrackLayer::Ground);
        let edge = system.track(handle).unwrap().active_edges(4)[0];
        assert_eq!(
            edge.endpoint_pos[0].z,
            20.0 + BRIDGE_OFFSET_FACTOR + 0.2 * MAP_XY_FACTOR
        );
    }

    #[test]
    fn rebinding_a_faded_track_does_not_inherit_its_retired_drawable_layer() {
        let mut tracks = TerrainTracksRenderObjClassSystem::new(TerrainTracksConfig {
            max_terrain_tracks: 1,
            ..config()
        });
        let ground = FlatTerrain;
        let bridge = tracks.bind_track(4.0, 10.0, "bridge.tga").unwrap();
        let old = tracks.track_mut(bridge).unwrap();
        old.set_owner_layer(TerrainTrackLayer::Other);
        old.set_really_visible(false);
        for (x, time) in [(0.0, 0), (20.0, 1), (40.0, 2)] {
            tracks.add_edge_to_track(bridge, &ground, x, 0.0, time);
        }
        tracks.unbind_track(bridge);
        assert_eq!(tracks.track(bridge).unwrap().active_edge_count(), 2);
        assert!(tracks.bind_track(4.0, 10.0, "ground.tga").is_none());

        tracks.update(200);
        tracks.update(201);
        let replacement = tracks.bind_track(4.0, 10.0, "ground.tga").unwrap();
        assert_eq!(replacement, bridge);
        for (x, time) in [(0.0, 201), (20.0, 202), (40.0, 203)] {
            tracks.add_edge_to_track(replacement, &ground, x, 0.0, time);
        }

        let config = tracks.config();
        let band = tracks.native_draw_bands().next().unwrap();
        assert_eq!(band.texture_key(), "ground.tga");
        let mut vertices = Vec::new();
        band.append_draw_vertices(config, 0, &mut vertices);
        assert_eq!(vertices[0].z, 10.0 + 0.2 * MAP_XY_FACTOR);
    }

    #[test]
    fn receiving_track_retirement_rejects_a_peer_and_a_reused_slot() {
        let rules = TerrainTracksConfig { max_terrain_tracks: 1, ..config() };
        let mut local = TerrainTracksRenderObjClassSystem::new(rules);
        let mut peer = TerrainTracksRenderObjClassSystem::new(rules);
        let first = local.bind_receiving_track(4.0, 10.0, "first.tga").unwrap();
        let foreign = peer.bind_receiving_track(4.0, 10.0, "peer.tga").unwrap();
        assert_eq!(first.slot(), foreign.slot());
        assert!(!local.retire_receiving_track(&foreign));
        assert!(peer.receives_track(&foreign));

        assert!(local.retire_receiving_track(&first));
        local.update(100);
        let next = local.bind_receiving_track(4.0, 10.0, "second.tga").unwrap();
        assert_eq!(next.slot(), first.slot());
        assert!(!local.retire_receiving_track(&first));
        assert!(local.receives_track(&next));
        assert!(peer.receives_track(&foreign));
    }
}
