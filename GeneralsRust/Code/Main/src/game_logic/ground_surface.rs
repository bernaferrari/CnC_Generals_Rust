//! Map materials and their weather response under ground traffic. WorldHeightMap base tiles use
//! authored XY (host XZ). The two low bits select a quarter of a texture.
//! Decode once on admission, including painted roads, never from the camera.
//!
//! [`GroundSurface`] holds the terrain material and rain moisture. The
//! simulation's landscape supplies the local film of water, ice and mud.
//! [`ContactSurface`] combines them for rolling, sliding and landing on
//! one support. Bridge traffic never samples the film beneath its deck.
//!
//! The presentation field in `WorldEnvironment` supplies shader inputs and
//! transient effects. It cannot affect traction, damage or the logic clock.
use generals_game_domain::math::PortableMath as _;
use super::script_loader::BlendTileData;
use crate::save_load::snapshot::GroundSnapshot;
use crate::presentation_frame::PresentationRoadSegment;
use game_engine::common::crc::Crc;
use generals_sim::{material::Material, terrain::MAP_XY_FACTOR};
use glam::Vec2;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub(crate) struct GroundSurface {
    width: usize,
    border: i32,
    cells: Arc<[u8]>,
    edges: Arc<[(u32, [u8; 16])]>,
    edge_mask: Arc<[u64]>,
    pub(crate) checksum: u32,
    /// 0 humid, 1 desert: what kind of weather this map gets.
    pub(crate) aridity: f32,
    pub(crate) moisture: generals_sim::environment::SurfaceMoisture,
}

impl GroundSurface {
    pub(crate) fn from_map(
        (width, height, border): (i32, i32, i32),
        tiles: &BlendTileData,
        roads: &[PresentationRoadSegment],
    ) -> Option<Self> {
        if width <= 0 || height <= 0 || tiles.tile_ndxes.len() != width as usize * height as usize {
            return None;
        }
        let mut edges = std::collections::BTreeMap::new();
        let mut cells: Vec<_> = tiles
            .base_tile_values(|name| Material::from_tile(name) as u8)
            .collect();
        for road in roads {
            // Road coordinates remain in authored XY. Rasterize the travelled
            // strip, excluding transparent texture shoulders.
            let a = Vec2::new(road.from[0], road.from[1]);
            let b = Vec2::new(road.to[0], road.to[1]);
            let radius = road.width * 0.5;
            let axis = b - a;
            let len_sq = axis.length_squared();
            if !len_sq.is_finite() || len_sq <= 0. || !radius.is_finite() || radius <= 0. {
                continue;
            }
            // Sample the travelled strip on a quarter-tile lattice. Retain
            // at least one sample along roads narrower than that spacing.
            let step = MAP_XY_FACTOR / 4.;
            let radius = radius.max(step * 0.5);
            let limit = Vec2::new(width as f32, height as f32);
            let tile = |p: Vec2| (p / MAP_XY_FACTOR + border as f32).clamp(Vec2::ZERO, limit);
            let lo = tile(a.min(b) - radius).floor().as_ivec2();
            let hi = tile(a.max(b) + radius).ceil().as_ivec2();
            let surface = Material::from_tile(&road.template_name);
            for row in lo.y..hi.y {
                for col in lo.x..hi.x {
                    let p =
                        (Vec2::new(col as f32, row as f32) + 0.5 - border as f32) * MAP_XY_FACTOR;
                    let distance_sq = |point: Vec2| {
                        let t = ((point - a).dot(axis) / len_sq).clamp(0., 1.);
                        point.distance_squared(a + axis * t)
                    };
                    let i = row as usize * width as usize + col as usize;
                    let distance = distance_sq(p).sqrt();
                    let reach = step * 1.5 * std::f32::consts::SQRT_2;
                    if distance > radius + reach {
                        continue;
                    }
                    if distance + reach <= radius {
                        edges.remove(&(i as u32));
                        cells[i] = surface as u8;
                        continue;
                    }
                    let patch = edges.entry(i as u32).or_insert([cells[i]; 16]);
                    for (n, value) in patch.iter_mut().enumerate() {
                        let offset = Vec2::new((n % 4) as f32, (n / 4) as f32) - 1.5;
                        if distance_sq(p + offset * step) <= radius * radius {
                            *value = surface as u8;
                        }
                    }
                    if distance <= radius {
                        cells[i] = surface as u8;
                    }
                    if patch.iter().all(|&value| value == cells[i]) {
                        edges.remove(&(i as u32));
                    }
                }
            }
        }
        let edges = edges.into_iter().collect::<Vec<_>>();
        Some(Self::with_edges(width, border, cells.into(), edges.into()))
    }

    pub(crate) fn snapshot(&self) -> GroundSnapshot {
        GroundSnapshot {
            cells: self.cells.to_vec(),
            edges: self.edges.to_vec(),
            moisture: self.moisture.values(),
        }
    }

    pub(crate) fn restore(width: i32, border: i32, saved: &GroundSnapshot) -> Option<Self> {
        let moisture = generals_sim::environment::SurfaceMoisture::restore(saved.moisture)?;
        let mut map = Self::with_edges(width, border, saved.cells.as_slice().into(), saved.edges.as_slice().into());
        map.moisture = moisture;
        Some(map)
    }

    #[cfg(test)]
    pub(crate) fn new(width: i32, border: i32, cells: Arc<[u8]>) -> Self {
        Self::with_edges(width, border, cells, Arc::default())
    }

    fn with_edges(width: i32, border: i32, cells: Arc<[u8]>, edges: Arc<[(u32, [u8; 16])]>) -> Self {
        let mut crc = Crc::new();
        crc.compute_single(&(width as u32));
        crc.compute_single(&(border as u32));
        crc.compute_crc(&cells);
        let mut edge_mask = vec![0u64; cells.len().div_ceil(64)];
        for (index, patch) in edges.iter() {
            edge_mask[*index as usize / 64] |= 1u64 << (*index % 64);
            crc.compute_single(index);
            crc.compute_crc(patch);
        }
        // One pass over the map. Preserve the rounded-up climate sample
        // for every material, including a single wet tile on a desert map.
        let mut counts = [0u64; Material::ALL.len()];
        for &cell in cells.iter() {
            if let Some(count) = counts.get_mut(cell as usize) {
                *count += 1;
            }
        }
        // Rounding adds at most one extra entry per material.
        const SAMPLES: usize = 256;
        let mut kinds = [Material::Soil; SAMPLES + Material::ALL.len()];
        let mut used = 0;
        let area = cells.len().max(1) as u64;
        for (material, count) in Material::ALL.into_iter().zip(counts) {
            let end = used + (count * SAMPLES as u64).div_ceil(area) as usize;
            kinds[used..end].fill(material);
            used = end;
        }
        Self {
            aridity: generals_sim::environment::Climate::from_materials(&kinds[..used]).aridity,
            width: width as usize,
            border,
            cells,
            edges,
            edge_mask: edge_mask.into(),
            checksum: crc.get(),
            moisture: Default::default(),
        }
    }

    #[cfg(test)]
    pub(crate) fn cells(&self) -> &[u8] {
        &self.cells
    }

    /// Approximate the supported patch by a square no wider than one tile.
    /// Weight by area, so crossing an edge or corner never switches the entire
    /// load at once. Outside the admitted map, extend the centre material.
    fn contact_grip(&self, x: f32, z: f32, radius: f32) -> f32 {
        let Some(center) = self.tile_index(x, z) else { return 1. };
        let grip = |m: Material| m.drive_grip(self.moisture.get(m));
        let r = radius.min(MAP_XY_FACTOR * 0.5);
        if r <= f32::EPSILON {
            return self.at(x, z).map_or(1., grip);
        }
        let overlap = |p: f32| {
            let offset = p - (p / MAP_XY_FACTOR).floor() * MAP_XY_FACTOR;
            let (step, distance) = if offset < MAP_XY_FACTOR * 0.5 {
                (-MAP_XY_FACTOR, offset)
            } else {
                (MAP_XY_FACTOR, MAP_XY_FACTOR - offset)
            };
            (p + step, ((r - distance) / (2. * r)).clamp(0., 0.5))
        };
        let (nx, wx) = overlap(x);
        let (nz, wz) = overlap(z);
        let sample = |i: usize| {
            if let Some(edge) = self.edge(i) {
                // Clip the footprint to each quarter tile. Only cells on a
                // road edge pay for the finer integration.
                let origin = |cell: usize| (cell as f32 - self.border as f32) * MAP_XY_FACTOR;
                let spans = |offset: f32| {
                    let step = MAP_XY_FACTOR / 4.;
                    std::array::from_fn::<_, 4, _>(|j| {
                        let start = j as f32 * step;
                        ((offset + r).min(start + step) - (offset - r).max(start)).max(0.)
                    })
                };
                let xs = spans(x - origin(i % self.width));
                let zs = spans(z - origin(i / self.width));
                let mut total = 0.;
                let mut area = 0.;
                for (row, dz) in zs.into_iter().enumerate() {
                    if dz == 0. { continue; }
                    for (col, dx) in xs.into_iter().enumerate() {
                        if dx == 0. { continue; }
                        let m = Material::ALL[edge[4 * row + col] as usize];
                        total += grip(m) * (dx * dz);
                        area += dx * dz;
                    }
                }
                if area > 0. { return total / area; }
            }
            Material::ALL.get(self.cells[i] as usize).copied().map_or(1., grip)
        };
        let base = sample(center);
        let neighbor = |u, v| self.tile_index(u, v).map_or(base, sample);
        let row = |first, v| {
            if wx == 0. { first } else { first + (neighbor(nx, v) - first) * wx }
        };
        let here = row(base, z);
        if wz == 0. { here } else { here + (row(neighbor(x, nz), nz) - here) * wz }
    }

    fn edge(&self, i: usize) -> Option<&[u8; 16]> {
        if self.edge_mask[i / 64] & (1u64 << (i % 64)) == 0 { return None; }
        let index = self.edges.binary_search_by_key(&(i as u32), |e| e.0).ok()?;
        Some(&self.edges[index].1)
    }

    /// The simulation's single ground read: material under a point and how
    /// wet the current weather has made it.
    pub(crate) fn ground_at(&self, x: f32, z: f32) -> Option<(Material, f32)> {
        self.at(x, z).map(|m| (m, self.moisture.get(m)))
    }

    fn tile_index(&self, x: f32, z: f32) -> Option<usize> {
        let tile = |v: f32| (v / MAP_XY_FACTOR).floor() + self.border as f32;
        let (col, row) = (tile(x), tile(z));
        if !(col >= 0.
            && col < self.width as f32
            && row >= 0.
            && row < (self.cells.len() / self.width) as f32)
        {
            return None;
        }
        Some(row as usize * self.width + col as usize)
    }

    pub(crate) fn at(&self, x: f32, z: f32) -> Option<Material> {
        let i = self.tile_index(x, z)?;
        let value = if let Some(edge) = self.edge(i) {
            let sub = |p: f32| ((p / MAP_XY_FACTOR * 4.).floor() as i64).rem_euclid(4) as usize;
            edge[sub(z) * 4 + sub(x)]
        } else {
            self.cells[i]
        };
        Material::ALL.get(value as usize).copied()
    }
}

/// Side slip (dist/sec) a fully gripping contact holds before it breaks
/// loose. Scaled by grip, so loose or wet ground lets go sooner.
const SLIP_ONSET: f32 = 3.0;

/// Enhanced lateral bite once a contact slides. Below the onset the contact
/// holds with its full grip; past it, kinetic friction is lower than static,
/// so a hull that starts to drift on sand, snow, mud or rain keeps drifting.
/// Tracks dig in and lose less than tyres. Firm paving and Classic pass
/// `grip == 1`, which returns it unchanged.
pub(super) fn sliding_bite(grip: f32, slip: f32, tracked: bool) -> f32 {
    if !(grip < 1.) || slip.abs() <= SLIP_ONSET * grip {
        return grip;
    }
    if tracked { grip * grip.sqrt() } else { grip * grip }
}

/// Enhanced braking on loose or wet ground: tyres lock and slide, tracks
/// keep their linear bite. `grip == 1` returns the authored braking.
pub(super) fn braking_bite(grip: f32, tracked: bool) -> f32 {
    if !(grip < 1.) || tracked { grip } else { grip * grip }
}

/// Heading bias (radians) a full split between the two sides of the hull
/// (perfect grip against none) pulls toward the weaker side at full speed.
const SIDE_PULL: f32 = 0.6;

/// Hard limit on that bias, well inside any path follower's correction, so
/// the hull crabs and drifts but the pursuit still converges on its goal.
const MAX_SIDE_PULL: f32 = 0.3;

/// Enhanced grip under the left and right running gear. Mud, sand or snow
/// under one side drags it, yawing the hull toward that side; the stronger
/// side cannot put all its drive down either. Even ground (and Classic)
/// returns [`SideGrip::EVEN`], which changes nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct SideGrip {
    pub(super) left: f32,
    pub(super) right: f32,
}

impl SideGrip {
    pub(super) const EVEN: Self = Self { left: 1., right: 1. };

    /// Signed heading bias at full forward speed. Positive raises the
    /// orientation angle, which turns toward the left contact.
    pub(super) fn pull(self) -> f32 {
        let split = self.right - self.left;
        if !split.is_finite() {
            return 0.;
        }
        (SIDE_PULL * split).clamp(-MAX_SIDE_PULL, MAX_SIDE_PULL)
    }

    /// Straight-line drive lost to the split: the gripping side fights the
    /// dragging one instead of pushing the hull forward.
    pub(super) fn traction(self) -> f32 {
        let split = (self.right - self.left).abs();
        if split.is_finite() { 1. - 0.5 * split.min(1.) } else { 1. }
    }
}

/// One supported patch for sliding, rolling and tumbling bodies. The film
/// belongs to the terrain below a bridge, never to its driving surface.
#[derive(Clone, Copy)]
pub(super) struct ContactSurface {
    material: Material,
    wetness: f32,
    traction: f32,
}

impl ContactSurface {
    pub(super) fn at(
        map: Option<&GroundSurface>,
        ground: &generals_sim::environment::landscape::Ground,
        at: glam::Vec3,
        on_deck: bool,
    ) -> Self {
        if on_deck {
            return Self { material: Material::Concrete, wetness: 0., traction: 1. };
        }
        let (material, wetness) = map.and_then(|s| s.ground_at(at.x, at.z)).unwrap_or_default();
        if ground.is_empty() {
            return Self { material, wetness, traction: 1. };
        }
        let film = ground.sample(Vec2::new(at.x, at.z));
        Self {
            material,
            wetness: wetness.max(film.saturation()),
            traction: film.traction().0,
        }
    }

    pub(super) fn drag(self, body: Material) -> f32 {
        self.material.slide_drag(self.wetness, body) * self.traction
    }

    pub(super) fn rebound(self) -> f32 {
        self.material.ground_rebound(self.wetness)
    }

    pub(super) fn spring(self, body: Material) -> f32 {
        // Rigid boxes lose energy to rotation and deformation at each corner.
        let dry = 0.7 * self.material.props().restitution.min(0.45);
        let damp = self.rebound() / self.material.ground_rebound(0.);
        dry * body.body_rebound() * damp
    }
}

impl super::Object {
    /// Lateral grip and resistance for one force integration. Wheels hold
    /// through their contact patch. A sliding fragment has its own material.
    pub(super) fn contact_friction(
        &self,
        rules: generals_sim::world_rules::MotionRules,
        map: Option<&GroundSurface>,
        ground: &generals_sim::environment::landscape::Ground,
        ground_y: f32,
    ) -> (f32, f32) {
        if !rules.enhanced() {
            return (1., 1.);
        }
        let at = self.get_position();
        let deck = self.motion.pathfind_layer != generals_sim::pathfinding::PathfindLayerEnum::Ground as u8;
        if let Some(material) = self.display.appearance.debris_draw.as_ref().and_then(|chunk| chunk.material) {
            let patch = ContactSurface::at(map, ground, at, deck);
            return (1., patch.drag(material));
        }
        let grip = self.ground_grip(rules, map, ground_y);
        if deck || ground.is_empty() || self.status.airborne_target || self.is_kind_of(super::KindOf::Boat)
            || (at.y - ground_y).abs() >= 4.
        {
            return (grip, 1.);
        }
        let (traction, resistance) = ground.sample(Vec2::new(at.x, at.z)).traction();
        (grip * traction, resistance)
    }

    /// The admitted map under a supported wheel or track contact.
    fn drive_contact<'a>(
        &self,
        rules: generals_sim::world_rules::MotionRules,
        surface: Option<&'a GroundSurface>,
        ground_y: f32,
    ) -> Option<&'a GroundSurface> {
        use super::LocomotorAppearance::{Motorcycle, Treads, WheelsFour};
        use generals_sim::pathfinding::PathfindLayerEnum;
        let map = surface.filter(|_| rules.enhanced())?;
        (self.motion.pathfind_layer == PathfindLayerEnum::Ground as u8
            && matches!(self.motion.locomotor.loco_appearance, Motorcycle | WheelsFour | Treads)
            && (self.get_position().y - ground_y).abs() < 0.05)
            .then_some(map)
    }

    /// Grip under each side of the running gear, from the saved surface
    /// only. A motorcycle has a single track and never splits.
    pub(super) fn side_grip(
        &self,
        rules: generals_sim::world_rules::MotionRules,
        surface: Option<&GroundSurface>,
        ground_y: f32,
    ) -> SideGrip {
        let Some(map) = self.drive_contact(rules, surface, ground_y) else {
            return SideGrip::EVEN;
        };
        if self.motion.locomotor.loco_appearance == super::LocomotorAppearance::Motorcycle {
            return SideGrip::EVEN;
        }
        let geometry = self.geometry_info();
        let half_width =
            if geometry.authored { geometry.minor_radius } else { self.display.selection_radius };
        if !(half_width > 0.) {
            return SideGrip::EVEN;
        }
        let p = self.get_position();
        let angle = self.get_orientation();
        // Heading is (cos, -sin) in host XZ; left is a quarter turn up.
        let left = Vec2::new(-angle.p_sin(), -angle.p_cos()) * (half_width * 0.75);
        let patch = half_width * 0.5;
        SideGrip {
            left: map.contact_grip(p.x + left.x, p.z + left.y, patch),
            right: map.contact_grip(p.x - left.x, p.z - left.y, patch),
        }
    }

    /// Presentation read: how hard this Enhanced contact is scrubbing the
    /// ground, as the slip velocity in host XZ and a 0..1 load. Sliding
    /// counts past the same onset the lateral friction uses; a hard brake
    /// skids on loose or wet ground. Never feeds the simulation.
    pub(crate) fn contact_scrub(
        &self,
        rules: generals_sim::world_rules::MotionRules,
        surface: Option<&GroundSurface>,
    ) -> Option<(Vec2, f32)> {
        let map = self.drive_contact(rules, surface, self.motion.surface.ground_height)?;
        if self.active_body_ledger.health.current <= 0. || self.status.disabled.held {
            return None;
        }
        let p = self.get_position();
        let grip = map.contact_grip(p.x, p.z, self.geometry_info().bounding_circle_radius());
        let dir = self.unit_direction_vector_2d();
        let velocity = self.physical_velocity();
        let v = Vec2::new(velocity.x, velocity.z);
        let side = Vec2::new(-dir.y, dir.x);
        let lateral = v.dot(side);
        let slide = (lateral.abs() - SLIP_ONSET * grip).max(0.);
        let forward = v.dot(dir);
        let tracked = self.motion.locomotor.loco_appearance == super::LocomotorAppearance::Treads;
        let skid = if self.motion.locomotor.is_braking && grip < 0.95 {
            forward.abs() * (1. - grip) * if tracked { 0.5 } else { 1. }
        } else {
            0.
        };
        let slip = side * (slide * lateral.signum()) + dir * (skid * forward.signum());
        let load = (slip.length() / 12.).min(1.);
        (load >= 0.02 && slip.is_finite()).then_some((slip, load))
    }

    /// Sample at the supported pose for this phase. Keep authored rates
    /// on decks, in the air, and when no map materials were admitted.
    pub(super) fn ground_grip(
        &self,
        rules: generals_sim::world_rules::MotionRules,
        surface: Option<&GroundSurface>,
        ground_y: f32,
    ) -> f32 {
        self.drive_contact(rules, surface, ground_y).map_or(1., |map| {
            let p = self.get_position();
            map.contact_grip(p.x, p.z, self.geometry_info().bounding_circle_radius())
        })
    }

    /// Enhanced walkers lose pace where feet sink: sand, snow, mud and
    /// shallows, heavier still when rain soaks loose ground. Read the saved
    /// sim surface only; the presentation churn field never steers the sim.
    pub(super) fn ground_footing(
        &self,
        rules: generals_sim::world_rules::MotionRules,
        surface: Option<&GroundSurface>,
        ground_y: f32,
    ) -> f32 {
        use generals_sim::pathfinding::PathfindLayerEnum;
        if rules.enhanced()
            && let Some(map) = surface
            && self.motion.pathfind_layer == PathfindLayerEnum::Ground as u8
            && matches!(self.motion.locomotor.loco_appearance, super::LocomotorAppearance::LegsTwo)
        {
            let p = self.get_position();
            if (p.y - ground_y).abs() < 0.05
                && let Some((m, wetness)) = map.ground_at(p.x, p.z)
            {
                return m.footing(wetness);
            }
        }
        1.
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{GameLogic, script_loader::BlendTileTextureClass};
    use crate::save_load::snapshot::{SnapshotBuilder, TerrainHeightSnapshot};
    use generals_sim::world_rules::MotionRules;

    fn fixture() -> GroundSurface {
        road_on_snow(15., 10.)
    }

    fn road_on_snow(z: f32, width: f32) -> GroundSurface {
        let tiles = BlendTileData {
            tile_ndxes: vec![7; 36],
            texture_classes: ["Snow", "Sand"]
                .into_iter()
                .map(|name| BlendTileTextureClass {
                    first_tile: 1,
                    num_tiles: 1,
                    width: 1,
                    name: name.into(),
                })
                .collect(),
            blend_tile_ndxes: vec![],
            extra_blend_tile_ndxes: vec![],
            cliff_info_ndxes: vec![],
            cliff_info: vec![],
            edge_texture_classes: vec![],
            blended_tiles: vec![],
            cell_cliff_state: None,
        };
        let road = PresentationRoadSegment {
            template_name: "PavedRoad".into(),
            from: [0., z, 90.],
            to: [40., z, 90.],
            width,
            ..Default::default()
        };
        GroundSurface::from_map((6, 6, 1), &tiles, &[road]).unwrap()
    }

    #[test]
    fn narrow_road_between_tile_centers_preserves_both_shoulders_after_save() {
        let map = road_on_snow(10., 3.);
        let restored = GroundSurface::restore(6, 1, &map.snapshot()).unwrap();
        for surface in [&map, &restored] {
            let mixed = surface.contact_grip(15., 10., 5.);
            let expected = (Material::Snow.drive_grip(0.) + Material::Concrete.drive_grip(0.)) * 0.5;
            assert!((mixed - expected).abs() < 1e-6);
            for z in [9., 10., 11.] {
                assert_eq!(surface.at(15., z), Some(Material::Concrete));
            }
            for z in [6., 14.] {
                assert_eq!(surface.at(15., z), Some(Material::Snow));
            }
        }
        assert_eq!(map.checksum, restored.checksum);
        assert_ne!(map.checksum, road_on_snow(11., 3.).checksum);
    }

    #[test]
    fn one_pass_climate_matches_rounded_material_shares() {
        for len in [0, 1, 255, 256, 257, 4097] {
            let cells: Vec<_> = (0..len).map(|i| match i {
                0 => Material::Water as u8,
                1 => u8::MAX,
                _ if i % 7 == 0 => Material::ALL[i % Material::ALL.len()] as u8,
                _ => Material::Sand as u8,
            }).collect();
            let kinds: Vec<_> = Material::ALL.into_iter().flat_map(|m| {
                let count = cells.iter().filter(|&&c| c == m as u8).count();
                std::iter::repeat_n(m, (count * 256).div_ceil(len.max(1)))
            }).collect();
            let expected = generals_sim::environment::Climate::from_materials(&kinds);
            let surface = GroundSurface::new(1, 0, cells.into());
            assert_eq!(surface.aridity.to_bits(), expected.aridity.to_bits(), "{len} cells");
        }
    }

    #[test]
    fn ground_surface_uses_first_base_tile_and_authored_road_plane() {
        let surface = fixture();
        assert_eq!(surface.at(-5., -5.), Some(Material::Snow));
        assert_eq!(surface.at(5., 5.), Some(Material::Snow));
        assert_eq!(surface.at(25., 15.), Some(Material::Concrete));
        assert_eq!(surface.at(15., 25.), Some(Material::Snow));
        assert_eq!(surface.at(-11., 15.), None);
        assert_eq!(surface.at(50., 15.), None);
    }

    #[test]
    #[ignore = "requires retail Zero Hour content"]
    fn retail_ground_surface_keeps_beach_and_paving_in_the_saved_world() {
        let content =
            crate::parallel_harness::RetailWorldDefinitions::load_for_verification().unwrap();
        let mut world = content.boot_skirmish_world().unwrap();
        world.with_own_services_mut(|world| {
            world
                .start_new_game(crate::game_logic::GameMode::Shell)
                .unwrap();
            assert!(world.load_map("Maps/ShellMapMD/ShellMapMD.map"));
            let map = world.battle.environment.ground_surface.as_ref().expect("authored cells");
            let mut counts = [0usize; Material::ALL.len()];
            for &cell in map.cells() {
                counts[cell as usize] += 1;
            }
            assert!(counts[Material::Sand as usize] > 0, "{counts:?}");
            assert!(counts[Material::Concrete as usize] > 0, "{counts:?}");
            let snapshot = SnapshotBuilder::new().create_world_snapshot(world).unwrap();
            let TerrainHeightSnapshot::RawWithSurface(raw, cells) = snapshot.terrain.heights else {
                panic!("missing material continuation");
            };
            assert_eq!(cells.cells.len(), raw.samples.len());
            assert_eq!(cells.cells, map.cells());
            assert_eq!(cells.edges, map.edges.as_ref());
        });
    }

    #[test]
    fn ground_surface_blends_by_supported_area_on_edges_and_corners() {
        let road = Material::Concrete as u8;
        let sand = Material::Sand as u8;
        let mut map = GroundSurface::new(2, 0, vec![road, sand, sand, sand].into());
        for rain in [0., 1.] {
            for _ in 0..300 {
                map.moisture.advance_tick(rain);
            }
            let paving = map.contact_grip(5., 5., 4.);
            let loose = map.contact_grip(15., 5., 4.);
            assert!(paving > loose);
            for i in 0..=32 {
                let t = i as f32 / 32.;
                let x = 6. + 8. * t;
                let expected = paving + (loose - paving) * t;
                assert!((map.contact_grip(x, 5., 4.) - expected).abs() < 1e-6);
                assert!((map.contact_grip(5., x, 4.) - expected).abs() < 1e-6);
            }
            let corner = map.contact_grip(10., 10., 4.);
            assert!((corner - (paving + loose * 3.) / 4.).abs() < 1e-6);
            assert_eq!(map.contact_grip(0., 0., 4.), paving);
        }
    }

    #[test]
    fn ground_surface_rain_uses_only_world_ticks() {
        let mut world = GameLogic::new();
        world.battle.environment.ground_surface = Some(fixture());
        world.rules.motion_rules = MotionRules::Classic;
        let classic = world.logic_crc();
        world.set_weather_state("rain", 1., 0., 0.);
        assert_eq!(classic, world.logic_crc());
        world.update_with_dt(1. / 30.);
        assert!(world.battle.environment.ground_surface.as_ref().unwrap().moisture.is_dry());
        world.rules.motion_rules = MotionRules::Enhanced;
        let rain = world.logic_crc();
        world.set_weather_visible(false);
        assert_eq!(rain, world.logic_crc());
        world.set_weather_state("normal", 0., 0., 0.);
        assert_ne!(rain, world.logic_crc());
        world.set_weather_state("rain", 1., 0., 0.);
        let mut peer = GameLogic::new();
        peer.rules.motion_rules = MotionRules::Enhanced;
        peer.battle.environment.ground_surface = Some(fixture());
        peer.set_weather_state("rain", 1., 0., 0.);
        for _ in 0..60 {
            world.update_with_dt(1. / 30.);
            peer.update_with_dt(1. / 60.);
            peer.update_with_dt(1. / 60.);
        }
        let wet = world.battle.environment.ground_surface.as_ref().unwrap().moisture;
        assert!(!wet.is_dry());
        assert_eq!(wet, peer.battle.environment.ground_surface.as_ref().unwrap().moisture);
    }

    #[test]
    fn ground_surface_survives_fresh_restore_and_rejects_malformed_cells() {
        let mut source = GameLogic::new();
        source.rules.motion_rules = MotionRules::Enhanced;
        source
            .services.world_services
            .terrain()
            .write()
            .unwrap()
            .height_map_mut()
            .admit(6, 6, 1, vec![0; 36])
            .unwrap();
        let baseline = source.logic_crc();
        source.battle.environment.ground_surface = Some(fixture());
        assert_ne!(baseline, source.logic_crc());
        let builder = SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        let mut receiver = GameLogic::new();
        builder
            .restore_from_snapshot(&snapshot, &mut receiver)
            .unwrap();
        let map = receiver.battle.environment.ground_surface.as_ref().unwrap();
        assert_eq!(map.at(25., 15.), Some(Material::Concrete));
        assert_eq!(map.at(5., 5.), Some(Material::Snow));
        assert_eq!(
            map.checksum,
            source.battle.environment.ground_surface.as_ref().unwrap().checksum
        );
        let TerrainHeightSnapshot::RawWithSurface(_, cells) = &mut snapshot.terrain.heights else {
            panic!()
        };
        let first = cells.edges[0];
        cells.edges[0].0 = 36;
        assert!(builder.restore_from_snapshot(&snapshot, &mut receiver).is_err());
        let TerrainHeightSnapshot::RawWithSurface(_, cells) = &mut snapshot.terrain.heights else {
            panic!()
        };
        cells.edges[0] = first;
        cells.cells[0] = 255;
        assert!(
            builder
                .restore_from_snapshot(&snapshot, &mut receiver)
                .is_err()
        );
        source.battle.environment.ground_surface.as_mut().unwrap().moisture.advance_tick(1.);
        let mut wet = builder.create_world_snapshot(&source).unwrap();
        let TerrainHeightSnapshot::RawWithSurface(_, values) = &mut wet.terrain.heights else {
            panic!("wet ground lost its moisture")
        };
        values.moisture[0] = f32::NAN;
        assert!(builder.restore_from_snapshot(&wet, &mut receiver).is_err());
        source.rules.motion_rules = MotionRules::Classic;
        let classic = builder.create_world_snapshot(&source).unwrap();
        assert!(matches!(
            classic.terrain.heights,
            TerrainHeightSnapshot::Raw(_)
        ));
        builder
            .restore_from_snapshot(&classic, &mut receiver)
            .unwrap();
        assert!(receiver.battle.environment.ground_surface.is_none());
    }
}
