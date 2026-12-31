//! Read-only flight layer queries. C++ TerrainLogic.cpp:1701-1735,
//! W3DTerrainLogic.cpp:281-328 and WWMath/tri.h:70-174.
use super::*;
use game_engine::common::ascii_string::AsciiString;
use generals_sim::terrain::TerrainGeometry;

#[cfg(feature = "game_client")]
use game_client::effects::particle_manager::{DeckHit, ParticleSurface};
#[cfg(feature = "game_client")]
use game_client::terrain::scorch_mesh::ImpactSurface;

/// Retain the selected support so a deck never inherits the soil below it.
#[cfg(feature = "game_client")]
pub(crate) struct ParticleContact {
    pub(crate) plane: ParticleSurface,
    layer: u8,
}

#[cfg(feature = "game_client")]
impl ParticleContact {
    pub(crate) fn receiver(&self) -> generals_sim::environment::Receiver {
        generals_sim::environment::Receiver::from_layer(self.layer)
    }

    pub(crate) fn material(&self, ground: impl FnOnce() -> ImpactSurface) -> ImpactSurface {
        if self.layer == PathfindLayerEnum::Ground as u8 {
            ground()
        } else {
            ImpactSurface::Stone
        }
    }

    pub(crate) fn pickup(
        &self, ground: impl FnOnce() -> ImpactSurface,
    ) -> (f32, game_client::effects::particle_renderer::PickupSurface) {
        use game_client::effects::particle_renderer::PickupSurface;
        match self.plane.exposed_water() {
            Some(level) => (level, PickupSurface::Water),
            None => (self.plane.height, PickupSurface::Ground(self.material(ground))),
        }
    }

    pub(crate) fn rotor_pickup(
        &self, ground: impl FnOnce() -> ImpactSurface,
    ) -> Option<(f32, game_client::effects::particle_renderer::RotorSurface)> {
        if self.plane.exposed_water().is_none() {
            self.dust_height()?;
        }
        Some(self.pickup(ground))
    }

    pub(crate) fn dust_height(&self) -> Option<f32> {
        (self.layer == PathfindLayerEnum::Ground as u8
            && self.plane.normal.z > 0.72
            && self.plane.exposed_water().is_none())
            .then_some(self.plane.height)
    }
}

/// Y-up support selected in one traversal. A live span need not have a
/// corresponding pathfinding stamp, particularly during map restoration.
pub(crate) struct Support {
    pub(crate) layer: u8,
    pub(crate) height: f32,
    normal: Vec3,
    pub(crate) ceiling: Option<f32>,
}

impl Support {
    /// Fold solid faces in visitation order. Equal heights retain the first
    /// face, as in the original layer query. An overhead face bounds the
    /// current space even when it cannot support this body.
    fn consider(&mut self, y: f32, layer: u8, height: f32, normal: Vec3) {
        if !height.is_finite() {
            return;
        }
        if height > y {
            self.ceiling = Some(self.ceiling.map_or(height, |old| old.min(height)));
        } else if y - height < (y - self.height).abs() {
            self.layer = layer;
            self.height = height;
            self.normal = normal;
        }
    }

    pub(crate) fn exposed_water(&self, water: Option<f32>) -> Option<f32> {
        water.filter(|&h| h.is_finite() && h > self.height && self.ceiling.is_none_or(|top| h < top))
    }
}

/// Flight queries only need classified walls and fallback spans. Live queries
/// borrow those rows. Published frames never retain the search or occupancy grid.
pub(crate) struct FlightLayers<'a> {
    origin: Vec3,
    grid_size: f32,
    pub(crate) wall_height: f32,
    has_walls: bool,
    classified_as_bridge: bool,
    walls: std::borrow::Cow<'a, WallCells>,
    bridge_layers: std::borrow::Cow<'a, [HostBridgeLayer]>,
    flight_bridge_order: std::borrow::Cow<'a, [u8]>,
}

impl PathfindingGrid {
    #[inline]
    pub(crate) fn flight_layers(&self) -> FlightLayers<'_> {
        FlightLayers {
            origin: self.origin,
            grid_size: self.grid_size,
            wall_height: self.wall_height,
            has_walls: !self.wall_pieces.is_empty(),
            classified_as_bridge: self.wall_classified_as_bridge,
            walls: std::borrow::Cow::Borrowed(&self.wall_cells),
            bridge_layers: std::borrow::Cow::Borrowed(&self.bridge_layers),
            flight_bridge_order: std::borrow::Cow::Borrowed(&self.flight_bridge_order),
        }
    }
}

impl FlightLayers<'_> {
    #[cfg(feature = "game_client")]
    pub(crate) fn freeze(&self, has_map: bool) -> FlightLayers<'static> {
        use std::borrow::Cow;
        // A map supplies its own ordered decks. Layer 15 can still supply
        // classified wall cells, even when there is no allocated wall grid.
        let need_wall = self.has_walls && (self.walls.bounds().is_none() || self.classified_as_bridge);
        let mut layers = Vec::new();
        for b in self.bridge_layers.iter() {
            let wall = need_wall && b.id == LAYER_WALL_ID;
            if wall || (!has_map && self.flight_bridge_order.contains(&b.id)) {
                layers.push(HostBridgeLayer {
                    id: b.id, object_id: b.object_id, destroyed: b.destroyed,
                    from_left: b.from_left, from_right: b.from_right,
                    to_left: b.to_left, to_right: b.to_right,
                    cells: if wall { b.cells.clone() } else { HashMap::new() },
                    ground_connect_cells: Vec::new(),
                });
            }
        }
        FlightLayers {
            origin: self.origin,
            grid_size: self.grid_size,
            wall_height: self.wall_height,
            has_walls: self.has_walls,
            classified_as_bridge: self.classified_as_bridge,
            walls: Cow::Owned(self.walls.as_ref().clone()),
            bridge_layers: Cow::Owned(layers),
            flight_bridge_order: if has_map { Cow::Borrowed(&[]) } else { Cow::Owned(self.flight_bridge_order.to_vec()) },
        }
    }

    // AIPathfind.cpp:3929-3942 checks the classified cell, not piece bounds.
    pub(crate) fn is_point_on_wall(&self, pos: Vec3) -> bool {
        if !self.has_walls {
            return false;
        }
        let cell = PathfindingGrid::cell_at(self.origin, self.grid_size, pos);
        let kind = if self.walls.bounds().is_some() && !self.classified_as_bridge {
            self.walls.get(cell)
        } else {
            self.bridge_layers.iter().find(|b| b.id == LAYER_WALL_ID)
                .and_then(|b| b.cells.get(&(cell.x, cell.y)).map(|entry| entry.0))
        };
        kind == Some(PathfindCellType::Clear)
    }

    // Retired spans retain their storage slot but no longer have a surface.
    fn linked_flight_bridges(&self) -> impl Iterator<Item = &HostBridgeLayer> {
        self.flight_bridge_order
            .iter()
            .filter_map(|id| self.bridge_layers.iter().find(|bridge| bridge.id == *id))
    }

    pub(super) fn for_each_flight_bridge(
        &self,
        terrain: Option<&TerrainGeometry<AsciiString>>,
        pos: Vec3,
        mut visit: impl FnMut(u8, f32, Vec3, bool),
    ) {
        if let Some(terrain) = terrain {
            let point = glam::Vec3::new(pos.x, pos.z, pos.y);
            terrain.for_each_bridge_plane(point, |layer, height, normal, destroyed| {
                visit(layer as u8, height, Vec3::new(normal.x, normal.z, normal.y), destroyed);
            });
        } else {
            for bridge in self.linked_flight_bridges() {
                let corners = [bridge.from_left, bridge.from_right, bridge.to_right, bridge.to_left];
                if flight_point_on_bridge(pos, &corners) {
                    let (height, normal) = bridge_deck_plane(&corners, pos.x, pos.z);
                    visit(bridge.id, height, normal, bridge.destroyed);
                }
            }
        }
    }

    pub(crate) fn support_below(
        &self,
        terrain: Option<&TerrainGeometry<AsciiString>>,
        pos: Vec3,
        raw_ground: f32,
        only_healthy: bool,
    ) -> Support {
        let mut best = Support {
            layer: PathfindLayerEnum::Ground as u8,
            height: raw_ground,
            normal: Vec3::Y,
            ceiling: None,
        };
        // A wall is a solid column, so it has no open space underneath.
        if pos.y - raw_ground > self.wall_height * 0.5 && pos.y >= self.wall_height
            && self.is_point_on_wall(pos)
        {
            best.consider(pos.y, PathfindLayerEnum::Wall as u8, self.wall_height, Vec3::Y);
        }
        self.for_each_flight_bridge(terrain, pos, |layer, height, normal, destroyed| {
            if !only_healthy || !destroyed {
                best.consider(pos.y, layer, height, normal);
            }
        });
        best
    }

    /// Z-up wind displacement. Ground and walls are solid columns, but a
    /// bridge only obstructs a path where it actually cuts the finite deck.
    #[cfg(feature = "game_client")]
    pub(crate) fn particle_drift_clear(
        &self,
        geometry: &TerrainGeometry<AsciiString>,
        from: Vec3,
        to: Vec3,
    ) -> bool {
        let swap = |v: Vec3| Vec3::new(v.x, v.z, v.y);
        if to.z < geometry.height_map.get_ground_height(to.x, to.y, None)
            || (to.z < self.wall_height && self.is_point_on_wall(swap(to)))
        {
            return false;
        }

        self.particle_deck_crossing(geometry, from, to).is_none()
    }

    /// Sweep the finite spans in the same world used for floor selection.
    /// A segment starting on a deck may leave it. List order breaks ties.
    #[cfg(feature = "game_client")]
    pub(crate) fn particle_deck_crossing(
        &self,
        geometry: &TerrainGeometry<AsciiString>,
        from: Vec3,
        to: Vec3,
    ) -> Option<DeckHit> {
        self.first_span_crossing(geometry, from, to)
            .map(|(point, normal)| DeckHit { point, normal })
    }

    /// Y-up simulation adapter over the same finite faces as particle flight.
    pub(crate) fn crosses_solid_span(
        &self, geometry: &TerrainGeometry<AsciiString>, from: Vec3, to: Vec3,
    ) -> bool {
        let z_up = |p: Vec3| Vec3::new(p.x, p.z, p.y);
        self.first_span_crossing(geometry, z_up(from), z_up(to)).is_some()
    }

    // Terrain geometry is Z-up. Keep client types out of the segment test.
    fn first_span_crossing(
        &self, geometry: &TerrainGeometry<AsciiString>, from: Vec3, to: Vec3,
    ) -> Option<(Vec3, Vec3)> {
        let mut first = None;
        let mut limit = f32::INFINITY;
        let mut visit = |a: Vec3, b: Vec3, c: Vec3, contains: &dyn Fn(Vec3) -> bool| {
            let normal = (b - a).cross(c - a);
            let start = normal.dot(from - a);
            let end = normal.dot(to - a);
            if start == 0. || (start > 0. && end > 0.) || (start < 0. && end < 0.) {
                return;
            }
            let t = start / (start - end);
            if !(0. ..=1.).contains(&t) || t >= limit {
                return;
            }
            let point = from.lerp(to, t);
            if contains(point) {
                limit = t;
                first = Some((point, normal.normalize() * start.signum()));
            }
        };
        if geometry.height_map.has_height_map() {
            // Reject remote spans before constructing a plane. Expand by a
            // rounding margin so grazing lerps still get the exact quad test.
            let lo = from.min(to) - Vec3::splat(0.01);
            let hi = from.max(to) + Vec3::splat(0.01);
            for bridge in geometry.bridges.iter() {
                let bounds = bridge.get_bounds();
                if hi.x < bounds.lo.x || hi.y < bounds.lo.y
                    || lo.x > bounds.hi.x || lo.y > bounds.hi.y
                {
                    continue;
                }
                let info = bridge.get_bridge_info();
                if info.cur_damage_state != generals_sim::object::BodyDamageType::Rubble {
                    visit(info.from_left, info.from_right, info.to_left, &|p| bridge.is_point_on_bridge(&p));
                }
            }
        } else {
            let swap = |v: Vec3| Vec3::new(v.x, v.z, v.y);
            for b in self.linked_flight_bridges().filter(|b| !b.destroyed) {
                visit(swap(b.from_left), swap(b.from_right), swap(b.to_left), &|p| {
                    flight_point_on_bridge(swap(p), &[b.from_left, b.from_right, b.to_right, b.to_left])
                });
            }
        }
        first
    }

    #[cfg(feature = "game_client")]
    pub(crate) fn particle_contact_at(
        &self,
        geometry: &TerrainGeometry<AsciiString>,
        source: Vec3,
        water: Option<f32>,
    ) -> ParticleContact {
        let mut n = Default::default();
        let ground = geometry.height_map.get_ground_height(source.x, source.y, Some(&mut n));
        let probe = Vec3::new(source.x, source.z + 0.05, source.y);
        let support = self.support_below(
            geometry.height_map.has_height_map().then_some(geometry), probe, ground, true,
        );
        let height = support.height.max(ground);
        let normal = if height > ground {
            // Particle space is Z-up. Corner winding varies across maps.
            let face = support.normal;
            let up = Vec3::new(face.x, face.z, face.y).normalize_or(Vec3::Z);
            if up.z < 0. { -up } else { up }
        } else {
            Vec3::new(n.x, n.y, n.z)
        };
        ParticleContact {
            layer: support.layer,
            plane: ParticleSurface {
                height,
                normal,
                water: support.exposed_water(water),
            },
        }
    }

}

impl PathfindingGrid {
    /// Heat, splash and rotor pickup contact the same exposed layer. A
    /// ground-targeted shot may have its aim point below the waterline.
    pub(crate) fn air_contact(
        &self, terrain: &gamelogic::terrain::TerrainLogic, point: Vec3, water: Option<f32>,
    ) -> (Support, f32, Option<f32>) {
        let ground = terrain.get_ground_height(point.x, point.z, None);
        let geometry = terrain.geometry();
        let support = self.support_below(
            geometry.height_map.has_height_map().then_some(geometry),
            point + Vec3::Y * 0.05, ground, true,
        );
        let exposed = support.exposed_water(water);
        (support, ground, exposed)
    }

    /// Main owns wall cells and height. TerrainLogic's unqualified Wall
    /// queries refer to Core AI, which is absent from a Main match.
    pub(crate) fn receiving_surface_height(
        &self,
        terrain: &gamelogic::terrain::TerrainLogic,
        point: Vec3,
        layer: PathfindLayerEnum,
    ) -> f32 {
        if layer == PathfindLayerEnum::Wall {
            return if self.is_point_on_wall(point) {
                self.wall_height()
            } else {
                terrain.get_ground_height(point.x, point.z, None)
            };
        }
        terrain.get_layer_height(point.x, point.z, layer, None, true)
    }

    /// C++ TerrainLogic::getLayerForDestination chooses the nearest surface
    /// (including decks above the point), not the highest surface below it.
    pub(crate) fn destination_surface(
        &self,
        terrain: &gamelogic::terrain::TerrainLogic,
        point: Vec3,
    ) -> (PathfindLayerEnum, f32) {
        let ground = PathfindingGround::receiving(terrain.geometry());
        let layer = self.layer_for_destination(point, &ground);
        (layer, self.receiving_surface_height(terrain, point, layer))
    }

    /// Presentation-only identity within a world epoch. Follow the same live
    /// surfaces as support_below. A pathfinding slot can outlive its owner.
    #[cfg(feature = "game_client")]
    pub(crate) fn floor_stamp(
        &self, terrain: Option<&TerrainGeometry<AsciiString>>, layer: u8,
    ) -> Option<u64> {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hash = DefaultHasher::new();
        if layer == PathfindLayerEnum::Wall as u8 {
            // Walls share one navigation surface. Invalidate it conservatively
            // if pieces change, even when their count is unchanged.
            if self.wall_pieces.is_empty() {
                return None;
            }
            self.wall_height.to_bits().hash(&mut hash);
            for piece in &self.wall_pieces {
                piece.id.hash(&mut hash);
                [piece.pos_x, piece.pos_z, piece.orientation, piece.major, piece.minor]
                    .map(f32::to_bits).hash(&mut hash);
            }
        } else {
            let (owner, corners) = if let Some(map) = terrain {
                let span = map.bridges.iter().find(|b| b.get_layer() as u8 == layer)?;
                let info = span.get_bridge_info();
                if info.cur_damage_state == generals_sim::object::BodyDamageType::Rubble {
                    return None;
                }
                info.source_map_object_index.hash(&mut hash);
                (info.bridge_object_id, [info.from_left, info.from_right, info.to_left, info.to_right])
            } else {
                let view = self.flight_layers();
                let b = view.linked_flight_bridges().find(|b| b.id == layer && !b.destroyed)?;
                (b.object_id, [b.from_left, b.from_right, b.to_left, b.to_right])
            };
            owner.hash(&mut hash);
            for corner in corners {
                corner.to_array().map(f32::to_bits).hash(&mut hash);
            }
        }
        Some(hash.finish())
    }

    pub(super) fn for_each_flight_bridge(
        &self,
        terrain: Option<&TerrainGeometry<AsciiString>>,
        pos: Vec3,
        visit: impl FnMut(u8, f32, Vec3, bool),
    ) {
        self.flight_layers().for_each_flight_bridge(terrain, pos, visit);
    }

    #[cfg(test)]
    pub(crate) fn highest_layer_at_or_below(
        &self,
        pos: Vec3,
        raw_ground: f32,
        only_healthy: bool,
    ) -> u8 {
        self.highest_layer_at_or_below_in(None, pos, raw_ground, only_healthy)
    }

    #[cfg(test)]
    pub(crate) fn highest_layer_at_or_below_in(
        &self,
        terrain: Option<&TerrainGeometry<AsciiString>>,
        pos: Vec3,
        raw_ground: f32,
        only_healthy: bool,
    ) -> u8 {
        self.support_below(terrain, pos, raw_ground, only_healthy).layer
    }

    pub(crate) fn support_below(
        &self,
        terrain: Option<&TerrainGeometry<AsciiString>>,
        pos: Vec3,
        raw_ground: f32,
        only_healthy: bool,
    ) -> Support {
        self.flight_layers().support_below(terrain, pos, raw_ground, only_healthy)
    }

    pub(crate) fn crosses_solid_span(
        &self, geometry: &TerrainGeometry<AsciiString>, from: Vec3, to: Vec3,
    ) -> bool {
        self.flight_layers().crosses_solid_span(geometry, from, to)
    }

    /// Particle coordinates are Z-up. Use the same healthy support selection as
    /// falling bodies and return the plane in the particle owner's coordinates.
    #[cfg(feature = "game_client")]
    pub(crate) fn particle_surface(
        &self,
        terrain: &gamelogic::terrain::TerrainLogic,
        source: Vec3,
    ) -> ParticleSurface {
        self.particle_contact(terrain, source).plane
    }

    #[cfg(feature = "game_client")]
    pub(crate) fn particle_contact(
        &self,
        terrain: &gamelogic::terrain::TerrainLogic,
        source: Vec3,
    ) -> ParticleContact {
        self.flight_layers().particle_contact_at(
            terrain.geometry(), source, terrain.regions().water_height_at_location(source.x, source.y),
        )
    }

    /// Initial map admission receives TerrainLogic's already ordered bridge
    /// list. Dynamic admission prepends in alloc_or_find_bridge_layer instead.
    #[cfg(test)]
    pub(crate) fn admit_flight_bridge_order(&mut self, spans: &[[Vec3; 4]]) {
        let mut order = Vec::with_capacity(self.bridge_layers.len());
        for c in spans {
            let id = self
                .bridge_layers
                .iter()
                .find(|b| {
                    span_xz_eq(b.from_left, c[0])
                        && span_xz_eq(b.from_right, c[1])
                        && span_xz_eq(b.to_right, c[2])
                        && span_xz_eq(b.to_left, c[3])
                })
                .expect("source bridge was stamped before order admission")
                .id;
            if !order.contains(&id) {
                order.push(id);
            }
        }
        // Retain spans absent from the source adapter after its admitted order,
        // preserving their relative order. Full bridge admission is separate.
        for id in &self.flight_bridge_order {
            if !order.contains(id) {
                order.push(*id);
            }
        }
        self.flight_bridge_order = order;
    }

    /// W3DTerrainLogic::getLayerHeight defaults to clip=true for path goals.
    /// Only still-linked spans participate; buried decks fall back to raw ground.
    pub(crate) fn layer_height_clipped(&self, pos: Vec3, layer: u8, raw_ground: f32) -> f32 {
        if layer == 15 && self.is_point_on_wall(pos) {
            return self.wall_height;
        }
        if layer != 1
            && layer != 15
            && self.flight_bridge_order.contains(&layer)
            && let Some(bridge) = self.bridge_layers.iter().find(|b| b.id == layer)
        {
            let corners = [
                bridge.from_left,
                bridge.from_right,
                bridge.to_right,
                bridge.to_left,
            ];
            if flight_point_on_bridge(pos, &corners) {
                let deck = bridge_deck_height(&corners, pos.x, pos.z);
                if deck > raw_ground {
                    return deck;
                }
            }
        }
        raw_ground
    }

    /// clip=false keeps the selected non-ground layer beyond its footprint.
    /// Bridge health filters selection only, not this selected-layer read.
    pub(crate) fn layer_height_unclipped(&self, pos: Vec3, layer: u8, raw_ground: f32) -> f32 {
        if layer == 15 {
            return self.wall_height;
        }
        if layer != 1
            && let Some(bridge) = self.bridge_layers.iter().find(|b| b.id == layer)
        {
            let corners = [
                bridge.from_left,
                bridge.from_right,
                bridge.to_right,
                bridge.to_left,
            ];
            let height = bridge_deck_height(&corners, pos.x, pos.z);
            if height > raw_ground {
                return height;
            }
        }
        raw_ground
    }
}

pub(super) fn flight_point_on_bridge(pos: Vec3, c: &[Vec3; 4]) -> bool {
    let lo_x = c.iter().map(|p| p.x).fold(f32::INFINITY, f32::min);
    let hi_x = c.iter().map(|p| p.x).fold(f32::NEG_INFINITY, f32::max);
    let lo_z = c.iter().map(|p| p.z).fold(f32::INFINITY, f32::min);
    let hi_z = c.iter().map(|p| p.z).fold(f32::NEG_INFINITY, f32::max);
    if pos.x < lo_x || pos.x > hi_x || pos.z < lo_z || pos.z > hi_z {
        return false;
    }
    flight_point_in_triangle(c[0], c[1], c[3], pos)
        || flight_point_in_triangle(c[1], c[3], c[2], pos)
}

fn flight_point_in_triangle(a: Vec3, b: Vec3, c: Vec3, p: Vec3) -> bool {
    let xz = |v: Vec3| glam::Vec2::new(v.x, v.z);
    let ab = xz(b - a);
    let bc = xz(c - b);
    let ca = xz(a - c);
    let area = ab.perp_dot(xz(c - a));
    if area != 0.0 {
        let side = if area > 0.0 { 1.0 } else { -1.0 };
        return !(ab.perp_dot(xz(p - a)) * side < 0.0
            || bc.perp_dot(xz(p - b)) * side < 0.0
            || ca.perp_dot(xz(p - c)) * side < 0.0);
    }
    let ab2 = ab.length_squared();
    let bc2 = bc.length_squared();
    // Preserve tri.h's original repeated p1p2.Length2(), including degeneracy.
    let ca2 = bc2;
    let (segment, offset, length2) = if ab2 > bc2 && ab2 > ca2 {
        (ab, xz(p - a), ab2)
    } else if ab2 <= bc2 && bc2 > ca2 {
        (bc, xz(p - b), bc2)
    } else {
        (ca, xz(p - c), ca2)
    };
    if length2 != 0.0 {
        segment.perp_dot(offset) == 0.0
            && offset.length_squared() <= length2
            && (offset - segment).length_squared() <= length2
    } else {
        offset.length_squared() == 0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
use game_engine::common::ascii_string::AsciiString;
use generals_sim::terrain::TerrainGeometry;

    #[cfg(feature = "game_client")]
    #[test]
    fn rotor_pickup_uses_exposed_water_and_stops_at_a_dry_deck() {
        use game_client::effects::particle_renderer::RotorSurface;
        let mut hit = ParticleContact {
            layer: PathfindLayerEnum::Ground as u8,
            plane: ParticleSurface { height: 2., normal: Vec3::Z, water: Some(8.) },
        };
        assert_eq!(hit.rotor_pickup(|| panic!("buried bed")), Some((8., RotorSurface::Water)));
        hit.layer = PathfindLayerEnum::Bridge1 as u8;
        hit.plane.height = 9.;
        assert_eq!(hit.rotor_pickup(|| panic!("under deck")), None);
        assert_eq!(hit.pickup(|| panic!("under deck")), (9., RotorSurface::Ground(ImpactSurface::Stone)));
        hit.layer = PathfindLayerEnum::Ground as u8;
        assert_eq!(hit.rotor_pickup(|| ImpactSurface::Soil),
            Some((9., RotorSurface::Ground(ImpactSurface::Soil))));
    }

    fn span(height: f32, id: u8, destroyed: bool) -> HostBridgeLayer {
        HostBridgeLayer {
            id,
            from_left: Vec3::new(0.0, height, 0.0),
            from_right: Vec3::new(10.0, height, 0.0),
            to_left: Vec3::new(0.0, height, 10.0),
            to_right: Vec3::new(10.0, height, 10.0),
            cells: HashMap::new(),
            destroyed,
            object_id: id as u32,
            ground_connect_cells: Vec::new(),
        }
    }

    #[cfg(feature = "game_client")]
    #[cfg(feature = "game_client")]
    #[test]
    fn frozen_fallback_keeps_order_and_retired_span_state() {
        let mut grid = PathfindingGrid::new(100., 100., 10.);
        grid.bridge_layers = vec![span(21., 2, false), span(21., 3, false)];
        grid.flight_bridge_order = vec![3, 2];
        let both = grid.flight_layers().freeze(false);
        grid.bridge_layers[1].destroyed = true;
        let damaged = grid.flight_layers().freeze(false);
        grid.flight_bridge_order.clear();
        let retired = grid.flight_layers().freeze(false);
        drop(grid);
        for (layers, expected) in [(both, 3), (damaged, 2), (retired, 1)] {
            assert_eq!(layers.support_below(None, Vec3::new(5., 30., 5.), 0., true).layer, expected);
        }
    }

    #[test]
    fn replacement_and_retirement_invalidate_floor_memory() {
        let mut grid = PathfindingGrid::new(100., 100., 10.);
        grid.bridge_layers = vec![span(30., 2, false)];
        grid.flight_bridge_order = vec![2];
        let initial = grid.floor_stamp(None, 2).unwrap();
        grid.bridge_layers[0].object_id += 1;
        assert_ne!(grid.floor_stamp(None, 2).unwrap(), initial);
        grid.bridge_layers[0] = span(40., 2, false);
        assert_ne!(grid.floor_stamp(None, 2).unwrap(), initial);
        grid.bridge_layers[0].destroyed = true;
        assert_eq!(grid.floor_stamp(None, 2), None);
        grid.bridge_layers[0].destroyed = false;
        grid.flight_bridge_order.clear();
        assert_eq!(grid.floor_stamp(None, 2), None);
    }

    #[cfg(feature = "game_client")]
    #[test]
    fn stacked_surfaces_bound_water_in_both_directions() {
        let mut grid = PathfindingGrid::new(100., 100., 10.);
        grid.bridge_layers = vec![span(30., 2, false), span(10., 3, false), span(20., 4, true)];
        grid.flight_bridge_order = vec![2, 4, 3];
        let at = |y| grid.support_below(None, Vec3::new(5., y, 5.), 0., true);
        let below = at(4.);
        assert_eq!(below.exposed_water(Some(3.)), Some(3.));
        assert_eq!(below.exposed_water(Some(12.)), None);
        let middle = at(24.);
        assert_eq!((middle.height, middle.ceiling), (10., Some(30.)));
        assert_eq!(middle.exposed_water(Some(3.)), None);
        assert_eq!(middle.exposed_water(Some(12.)), Some(12.));
        assert_eq!(middle.exposed_water(Some(30.)), None);
        assert_eq!(at(30.).ceiling, None);
    }

    #[test]
    fn highest_layer_uses_signed_distance_strict_ties_and_healthy_filter() {
        let mut grid = PathfindingGrid::new(100.0, 100.0, 10.0);
        grid.bridge_layers = vec![span(21.0, 2, false), span(21.0, 3, true)];
        grid.flight_bridge_order = vec![3, 2];
        assert_eq!(
            grid.highest_layer_at_or_below(Vec3::new(5.0, 30.0, 5.0), 0.0, false),
            3
        );
        assert_eq!(
            grid.highest_layer_at_or_below(Vec3::new(5.0, 30.0, 5.0), 0.0, true),
            2
        );
        assert_eq!(
            grid.highest_layer_at_or_below(Vec3::new(5.0, 20.0, 5.0), 0.0, false),
            1
        );
        assert_eq!(
            grid.highest_layer_at_or_below(Vec3::new(5.0, -2.0, 5.0), 0.0, false),
            1
        );
        assert_eq!(
            grid.highest_layer_at_or_below(Vec3::new(5.0, 21.0, 5.0), 21.0, false),
            1
        );
        assert_eq!(
            grid.highest_layer_at_or_below(Vec3::new(0.0, 30.0, 0.0), 0.0, false),
            3
        );
        assert_eq!(
            grid.highest_layer_at_or_below(Vec3::new(-f32::EPSILON, 30.0, 0.0), 0.0, false),
            1
        );
    }

    #[test]
    fn main_fx_surface_resolves_only_receiving_walls_and_ground_without_core_ai() {
        let owner = crate::game_logic::GameLogic::new();
        let mut wall = PathfindingGrid::new(100., 100., 10.);
        wall.set_wall_height(21.);
        wall.add_wall_piece(1, Vec3::new(50., 0., 50.), 0., 40., 40.);
        wall.allocate_and_classify_wall_layer();
        let bare = PathfindingGrid::new(100., 100., 10.);
        owner.with_own_services(|| {
            let terrain = owner.services.world_services.terrain().read().unwrap();
            let point = Vec3::new(50., 20., 50.);
            assert_eq!(wall.destination_surface(&terrain, point), (PathfindLayerEnum::Wall, 21.));
            assert_eq!(bare.destination_surface(&terrain, point), (PathfindLayerEnum::Ground, 0.));
            assert_eq!(bare.receiving_surface_height(&terrain, point, PathfindLayerEnum::Wall), 0.);
            assert_eq!(wall.destination_surface(&terrain, Vec3::new(50., 10., 50.)).0, PathfindLayerEnum::Ground);
        });
    }

    #[test]
    fn wall_selection_preserves_half_height_gate_and_order_admission() {
        let mut grid = PathfindingGrid::new(100.0, 100.0, 10.0);
        grid.set_wall_height(21.0);
        grid.add_wall_piece(1, Vec3::new(50.0, 0.0, 50.0), 0.0, 40.0, 40.0);
        grid.allocate_and_classify_wall_layer();
        assert_eq!(
            grid.highest_layer_at_or_below(Vec3::new(50.0, 21.0, 50.0), 0.0, false),
            15
        );
        assert_eq!(
            grid.highest_layer_at_or_below(Vec3::new(50.0, 21.0, 50.0), 18.0, false),
            1
        );
        assert_eq!(
            grid.highest_layer_at_or_below(Vec3::new(50.0, 20.0, 50.0), 0.0, false),
            1
        );
        grid.bridge_layers = vec![span(21.0, 2, false), span(21.0, 3, false)];
        // Distinguish two overlapping spans by one corner while retaining the
        // same plane/covered point and independently supplied source order.
        grid.bridge_layers[1].from_left.x = 1.0;
        grid.flight_bridge_order = vec![3, 2];
        let c = |b: &HostBridgeLayer| [b.from_left, b.from_right, b.to_right, b.to_left];
        let order = [c(&grid.bridge_layers[0]), c(&grid.bridge_layers[1])];
        grid.admit_flight_bridge_order(&order);
        assert_eq!(
            grid.highest_layer_at_or_below(Vec3::new(5.0, 30.0, 5.0), 0.0, false),
            2
        );
        grid.clear_static_blocks();
        assert!(grid.flight_bridge_order.is_empty());
        assert_eq!(
            grid.highest_layer_at_or_below(Vec3::new(5.0, 30.0, 5.0), 0.0, false),
            1
        );
    }

    #[test]
    fn selected_layer_is_unclipped_and_wall_is_not_clamped_to_ground() {
        let mut grid = PathfindingGrid::new(100.0, 100.0, 10.0);
        let mut bridge = span(21.0, 2, true);
        bridge.to_left.y = 31.0;
        bridge.to_right.y = 31.0;
        grid.bridge_layers.push(bridge);
        grid.set_wall_height(55.0);
        assert_eq!(
            grid.layer_height_unclipped(Vec3::new(20.0, 100.0, 20.0), 2, 0.0),
            41.0
        );
        assert_eq!(
            grid.layer_height_unclipped(Vec3::new(20.0, 100.0, 20.0), 2, 50.0),
            50.0
        );
        assert_eq!(grid.layer_height_unclipped(Vec3::ZERO, 15, 80.0), 55.0);
    }
}
