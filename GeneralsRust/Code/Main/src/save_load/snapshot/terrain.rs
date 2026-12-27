//! Terrain and weather snapshot types.

use crate::save_load::{SaveLoadError, SaveLoadResult};
use generals_sim::terrain::TerrainHeightMapSnapshot;
use serde::{Deserialize, Serialize};

/// Pathfinding mask and the one height source for the saved world.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TerrainSnapshot {
    pub width: u32,
    pub height: u32,
    /// One PathfindCellType discriminant per base cell.
    pub passability_map: Vec<u8>,
    pub heights: TerrainHeightSnapshot,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub enum TerrainHeightSnapshot {
    #[default]
    Empty,
    Raw(TerrainHeightMapSnapshot),
    /// Playable path-grid samples for worlds without a raw height map.
    Coarse(Vec<f32>),
    RawWithSurface(TerrainHeightMapSnapshot, GroundSnapshot),
}

/// A single v1 surface representation, including dry worlds. Only cells
/// crossed by an edge carry finer samples, in ascending row-major order.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GroundSnapshot {
    pub(crate) cells: Vec<u8>,
    pub(crate) edges: Vec<(u32, [u8; 16])>,
    pub(crate) moisture: [f32; generals_sim::material::Material::ALL.len()],
}

impl GroundSnapshot {
    fn validate(&self, count: usize) -> SaveLoadResult<()> {
        let valid = |cell: &u8| (*cell as usize) < generals_sim::material::Material::ALL.len();
        if self.cells.len() != count
            || !self.cells.iter().all(valid)
            || self.edges.windows(2).any(|pair| pair[0].0 >= pair[1].0)
            || self
                .edges
                .iter()
                .any(|(index, patch)| *index as usize >= count || !patch.iter().all(valid))
        {
            return Err(SaveLoadError::Corrupted(
                "invalid terrain material grid".into(),
            ));
        }
        if generals_sim::environment::SurfaceMoisture::restore(self.moisture).is_none() {
            return Err(SaveLoadError::Corrupted("invalid terrain moisture".into()));
        }
        Ok(())
    }
}

// A saved path grid covers the active map boundaries. It may differ from
// the bordered heightmap, but neither can exceed the map admission limit.
fn checked_area(width: u32, height: u32) -> SaveLoadResult<usize> {
    width
        .checked_mul(height)
        .filter(|&n| n != 0 && n <= generals_map::MAX_HEIGHT_SAMPLES as u32)
        .map(|n| n as usize)
        .ok_or_else(|| SaveLoadError::Corrupted("invalid saved terrain dimensions".into()))
}

fn validate_raw(raw: &TerrainHeightMapSnapshot) -> SaveLoadResult<()> {
    raw.validate().map_err(SaveLoadError::Corrupted)?;
    checked_area(raw.width as u32, raw.height as u32)?;
    if raw.border > raw.width.min(raw.height) / 2 {
        return Err(SaveLoadError::Corrupted(
            "invalid saved terrain border".into(),
        ));
    }
    Ok(())
}

impl TerrainSnapshot {
    pub(super) fn validate(&self) -> SaveLoadResult<()> {
        let grid_len = match (self.width, self.height) {
            (0, 0) => None,
            (width, height) => Some(checked_area(width, height)?),
        };
        if !self.passability_map.is_empty()
            && (grid_len != Some(self.passability_map.len())
                || self.passability_map.iter().any(|&tag| {
                    tag > generals_sim::pathfinding::PathfindCellType::Impassable as u8
                }))
        {
            return Err(SaveLoadError::Corrupted(
                "invalid terrain passability grid".into(),
            ));
        }
        match &self.heights {
            TerrainHeightSnapshot::Empty => Ok(()),
            TerrainHeightSnapshot::RawWithSurface(raw, surface) => {
                validate_raw(raw)?;
                surface.validate(raw.samples.len())
            }
            TerrainHeightSnapshot::Raw(raw) => validate_raw(raw),
            TerrainHeightSnapshot::Coarse(samples)
                if grid_len == Some(samples.len()) && samples.iter().all(|h| h.is_finite()) =>
            {
                Ok(())
            }
            TerrainHeightSnapshot::Coarse(_) => Err(SaveLoadError::Corrupted(
                "invalid coarse terrain height grid".into(),
            )),
        }
    }
}

/// Weather system snapshot.
///
/// Ownership: the canonical type is `generals_sim::weather::RuntimeWeatherState`;
/// the runtime state and its save shape are one type. The serde wire layout is
/// unchanged from the legacy Main-owned struct: positional bincode order
/// `current_weather`, `weather_intensity`, `weather_duration`,
/// `next_weather_change`, `visible` (the three middle names are serde renames
/// of the runtime fields), with a missing `visible` key decoding as `true`.
pub use generals_sim::weather::RuntimeWeatherState as WeatherSnapshot;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_grid_and_bordered_heightmap_have_independent_limits() {
        let mut terrain = TerrainSnapshot {
            width: 2,
            height: 3,
            passability_map: vec![0; 6],
            heights: TerrainHeightSnapshot::Raw(TerrainHeightMapSnapshot {
                width: 4,
                height: 5,
                border: 1,
                samples: vec![0; 20],
            }),
        };
        terrain.validate().unwrap();
        let TerrainHeightSnapshot::Raw(raw) = &mut terrain.heights else {
            unreachable!()
        };
        raw.border = 3;
        assert!(terrain.validate().is_err());

        // An absent passability mask must not bypass dimension validation.
        terrain = TerrainSnapshot::default();
        terrain.validate().unwrap();
        terrain.width = 8192;
        terrain.height = 2048;
        terrain.validate().unwrap();
        terrain.height += 1;
        assert!(terrain.validate().is_err());
        terrain.width = u32::MAX;
        assert!(terrain.validate().is_err());
    }

    #[test]
    fn nonfinite_coarse_heights_are_rejected_before_replacing_the_world() {
        use crate::game_logic::GameLogic;
        use crate::save_load::snapshot::SnapshotBuilder;
        let builder = SnapshotBuilder::new();
        let mut saved = builder.create_world_snapshot(&GameLogic::new()).unwrap();
        let mut receiving = GameLogic::new();
        receiving.set_pathfinding_static_block(1, 1, true);
        for invalid in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let mut samples = vec![-5.; saved.terrain.passability_map.len()];
            samples[0] = invalid;
            saved.terrain.heights = TerrainHeightSnapshot::Coarse(samples);
            assert!(
                builder
                    .restore_from_snapshot(&saved, &mut receiving)
                    .is_err()
            );
            assert!(receiving.is_pathfinding_static_blocked(1, 1));
        }
    }

    #[test]
    fn wet_road_shoulders_survive_the_terrain_wire_format() {
        use crate::game_logic::ground_surface::GroundSurface;
        use generals_sim::material::Material;

        let mut patch = [Material::Snow as u8; 16];
        patch[0] = Material::Concrete as u8;
        let mut moisture = [0.; Material::ALL.len()];
        moisture[Material::Concrete as usize] = 0.75;
        let saved = TerrainSnapshot {
            heights: TerrainHeightSnapshot::RawWithSurface(
                TerrainHeightMapSnapshot {
                    width: 4,
                    height: 4,
                    border: 1,
                    samples: vec![0; 16],
                },
                GroundSnapshot {
                    cells: vec![Material::Snow as u8; 16],
                    edges: vec![(5, patch)],
                    moisture,
                },
            ),
            ..Default::default()
        };
        let bytes = generals_save::codec::encode(&saved).unwrap();
        let decoded: TerrainSnapshot = generals_save::codec::decode_exact(&bytes).unwrap();
        decoded.validate().unwrap();
        let TerrainHeightSnapshot::RawWithSurface(raw, mut surface) = decoded.heights else {
            panic!("missing road surface")
        };
        let restored = GroundSurface::restore(raw.width, raw.border, &surface).unwrap();
        assert_eq!(restored.ground_at(1., 1.), Some((Material::Concrete, 0.75)));
        assert_eq!(restored.ground_at(3., 1.), Some((Material::Snow, 0.)));
        surface.edges.push((5, patch));
        assert!(surface.validate(raw.samples.len()).is_err());
        surface.edges.pop();
        surface.edges[0].1[15] = u8::MAX;
        assert!(surface.validate(raw.samples.len()).is_err());
    }
}
