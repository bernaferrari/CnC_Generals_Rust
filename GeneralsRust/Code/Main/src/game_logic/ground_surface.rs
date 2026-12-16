//! Immutable support under ground traffic. WorldHeightMap base tiles use
//! authored XY (host XZ). The two low bits select a quarter of a texture.
//! Decode once on admission, including painted roads, never from the camera.
use super::script_loader::BlendTileData;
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
    pub(crate) checksum: u32,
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
            let limit = Vec2::new(width as f32, height as f32);
            let tile = |p: Vec2| (p / MAP_XY_FACTOR + border as f32).clamp(Vec2::ZERO, limit);
            let lo = tile(a.min(b) - radius).floor().as_ivec2();
            let hi = tile(a.max(b) + radius).ceil().as_ivec2();
            let surface = Material::from_tile(&road.template_name);
            for row in lo.y..hi.y {
                for col in lo.x..hi.x {
                    let p =
                        (Vec2::new(col as f32, row as f32) + 0.5 - border as f32) * MAP_XY_FACTOR;
                    let t = ((p - a).dot(axis) / len_sq).clamp(0., 1.);
                    if p.distance_squared(a + axis * t) <= radius * radius {
                        cells[row as usize * width as usize + col as usize] = surface as u8;
                    }
                }
            }
        }
        Some(Self::new(width, border, cells.into()))
    }

    pub(crate) fn new(width: i32, border: i32, cells: Arc<[u8]>) -> Self {
        let mut crc = Crc::new();
        crc.compute_single(&(width as u32));
        crc.compute_single(&(border as u32));
        crc.compute_crc(&cells);
        Self {
            width: width as usize,
            border,
            cells,
            checksum: crc.get(),
        }
    }

    pub(crate) fn cells(&self) -> &[u8] {
        &self.cells
    }

    pub(crate) fn at(&self, x: f32, z: f32) -> Option<Material> {
        let tile = |v: f32| (v / MAP_XY_FACTOR).floor() + self.border as f32;
        let (col, row) = (tile(x), tile(z));
        if !(col >= 0.
            && col < self.width as f32
            && row >= 0.
            && row < (self.cells.len() / self.width) as f32)
        {
            return None;
        }
        Material::ALL
            .get(self.cells[row as usize * self.width + col as usize] as usize)
            .copied()
    }
}

impl super::Object {
    /// Sample at the supported pose for this phase. Keep authored rates
    /// on decks, in the air, and when no map materials were admitted.
    pub(super) fn ground_grip(
        &self,
        rules: generals_sim::world_rules::MotionRules,
        surface: Option<&GroundSurface>,
        ground_y: f32,
    ) -> f32 {
        use super::LocomotorAppearance::{Motorcycle, Treads, WheelsFour};
        use generals_sim::pathfinding::PathfindLayerEnum;
        if rules.enhanced()
            && let Some(map) = surface
            && self.pathfind_layer == PathfindLayerEnum::Ground as u8
            && matches!(self.loco_appearance, Motorcycle | WheelsFour | Treads)
        {
            let p = self.get_position();
            if (p.y - ground_y).abs() < 0.05 && let Some(material) = map.at(p.x, p.z) {
                return material.drive_grip();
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
            from: [0., 15., 90.],
            to: [40., 15., 90.],
            width: 10.,
            ..Default::default()
        };
        GroundSurface::from_map((6, 6, 1), &tiles, &[road]).unwrap()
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
            let map = world.ground_surface.as_ref().expect("authored cells");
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
            assert_eq!(cells.len(), raw.samples.len());
            assert_eq!(cells, map.cells());
        });
    }

    #[test]
    fn ground_surface_survives_fresh_restore_and_rejects_malformed_cells() {
        let mut source = GameLogic::new();
        source.motion_rules = MotionRules::Enhanced;
        source
            .world_services
            .terrain()
            .write()
            .unwrap()
            .height_map_mut()
            .admit(6, 6, 1, vec![0; 36])
            .unwrap();
        let baseline = source.logic_crc();
        source.ground_surface = Some(fixture());
        assert_ne!(baseline, source.logic_crc());
        let builder = SnapshotBuilder::new();
        let mut snapshot = builder.create_world_snapshot(&source).unwrap();
        let mut receiver = GameLogic::new();
        builder
            .restore_from_snapshot(&snapshot, &mut receiver)
            .unwrap();
        let map = receiver.ground_surface.as_ref().unwrap();
        assert_eq!(map.at(25., 15.), Some(Material::Concrete));
        assert_eq!(map.at(5., 5.), Some(Material::Snow));
        assert_eq!(
            map.checksum,
            source.ground_surface.as_ref().unwrap().checksum
        );
        let TerrainHeightSnapshot::RawWithSurface(_, cells) = &mut snapshot.terrain.heights else {
            panic!()
        };
        cells[0] = 255;
        assert!(
            builder
                .restore_from_snapshot(&snapshot, &mut receiver)
                .is_err()
        );
        source.motion_rules = MotionRules::Classic;
        let classic = builder.create_world_snapshot(&source).unwrap();
        assert!(matches!(
            classic.terrain.heights,
            TerrainHeightSnapshot::Raw(_)
        ));
        builder
            .restore_from_snapshot(&classic, &mut receiver)
            .unwrap();
        assert!(receiver.ground_surface.is_none());
    }
}
