//! Terrain archive capture and effect-free admission against the receiving map.
use super::terrain_water::WaterGridState;
use generals_game_domain::terrain::{MAX_TREES, ScorchMark, TerrainVisualArchive, TreeSaveRecord};
use glam::Mat4;

/// Validated against the receiving map before applying any terrain effects.
#[derive(Debug, Clone)]
pub struct PreparedTerrainVisual {
    grid: WaterGridState,
    tree_records: Vec<TreeSaveRecord>,
    scorches: Option<Vec<ScorchMark>>,
}
impl PreparedTerrainVisual {
    pub fn grid(&self) -> &WaterGridState {
        &self.grid
    }
    /// Saved tree rows in admission order, including deleted entries.
    pub fn tree_records(&self) -> &[TreeSaveRecord] {
        &self.tree_records
    }
    pub fn scorches(&self) -> Option<&[ScorchMark]> {
        self.scorches.as_deref()
    }
}

/// Capture the terrain continuation from the driving logical and visual owners.
pub fn capture_terrain_visual_archive(
    grid: &WaterGridState,
    scorches: Option<&[ScorchMark]>,
    mut tree_records: Vec<TreeSaveRecord>,
) -> TerrainVisualArchive {
    for tree in &mut tree_records {
        // W3DTreeBuffer::xfer writes only the first three affine rows.
        tree.matrix.x_axis.w = 0.0;
        tree.matrix.y_axis.w = 0.0;
        tree.matrix.z_axis.w = 0.0;
        tree.matrix.w_axis.w = 1.0;
    }
    TerrainVisualArchive {
        water_enabled: grid.enabled,
        water_cells: grid.capture_cells(),
        tree_records,
        scorches: scorches.map(|marks| marks.to_vec()),
    }
}

fn affine_bottom_row(matrix: Mat4) -> [f32; 4] {
    [
        matrix.x_axis.w,
        matrix.y_axis.w,
        matrix.z_axis.w,
        matrix.w_axis.w,
    ]
}

/// Prepare typed archive data against the receiving map without touching live
/// logical or native terrain state.
pub fn prepare_terrain_visual_archive(
    grid: &WaterGridState,
    archive: &TerrainVisualArchive,
) -> Result<PreparedTerrainVisual, String> {
    let grid = grid.with_saved_cells(archive.water_enabled, &archive.water_cells)?;

    if archive.tree_records.len() > MAX_TREES {
        return Err(format!(
            "TREE count {} exceeds 0..={MAX_TREES}",
            archive.tree_records.len()
        ));
    }
    if archive.tree_records.iter().any(|tree| {
        let f = tree.foliage;
        !(0. ..=2.).contains(&f.heat)
            || !(0. ..=1.).contains(&f.charred)
            || !(0. ..=1.).contains(&f.ash)
            || [f.scorch_from, f.stripped]
                .iter()
                .any(|v| !v.is_finite() || v.length_squared() > 1.00001)
    }) {
        return Err("invalid tree heat or fuel fraction".into());
    }
    if archive
        .tree_records
        .iter()
        .any(|record| affine_bottom_row(record.matrix) != [0.0, 0.0, 0.0, 1.0])
    {
        return Err("tree matrix contains a non-affine bottom row".into());
    }
    Ok(PreparedTerrainVisual {
        grid,
        tree_records: archive.tree_records.clone(),
        scorches: archive.scorches.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::WaterGridMeshMotion;
    use generals_game_domain::terrain::W3DToppleState;
    use glam::Vec3;

    #[test]
    fn typed_terrain_round_trip_uses_only_receiving_map_and_saved_records() {
        let receiving = WaterGridState {
            enabled: true,
            resolution: (5.0, 3.0, 10.0),
            ..WaterGridState::default()
        };
        let mut source = receiving.clone();
        let key = (3, 1);
        let motion = WaterGridMeshMotion {
            velocity: -0.125,
            status: 0x82,
            preferred_height: 17,
        };
        source.height_deltas_mut().insert(key, 1.75);
        source.mesh_motion.insert(key, motion);
        let mut matrix = Mat4::from_translation(Vec3::new(4.0, 5.0, 6.0));
        matrix.x_axis.w = 2.0;
        let tree = TreeSaveRecord {
            model_name: "Oak".into(),
            model_texture: "Oak.tga".into(),
            location: Vec3::new(4.0, 5.0, 6.0),
            scale: 2.5,
            sin: 0.0,
            cos: 1.0,
            drawable_id: 42,
            angular_velocity: 0.125,
            angular_acceleration: 0.25,
            topple_direction: Vec3::X,
            topple_state: W3DToppleState::Fogged,
            angular_accumulation: 0.5,
            options: 3,
            matrix,
            sink_frames_left: 31,
            foliage: generals_game_domain::terrain::FoliageHeat {
                heat: 0.9,
                charred: 0.38,
                scorch_from: glam::Vec2::X,
                stripped: -glam::Vec2::Y * 0.65,
                burning: true,
                ash: 0.4,
            },
        };
        let marks = [ScorchMark {
            location: [10.0, 20.0, 3.0],
            radius: 5.0,
            scorch_type: 2,
        }];

        let archive = capture_terrain_visual_archive(&source, Some(&marks), vec![tree.clone()]);
        let encoded = generals_save::codec::encode(&archive).expect("encode terrain companion");
        let decoded =
            generals_save::codec::decode_exact(&encoded).expect("decode terrain companion");
        let prepared =
            prepare_terrain_visual_archive(&receiving, &decoded).expect("prepare terrain");

        assert_eq!(prepared.grid().height_deltas[&key], 1.75);
        assert_eq!(prepared.grid().mesh_motion[&key], motion);
        assert_eq!(
            prepared.tree_records(),
            [TreeSaveRecord {
                matrix: Mat4::from_translation(Vec3::new(4.0, 5.0, 6.0)),
                ..tree
            }]
        );
        assert_eq!(prepared.scorches(), Some(marks.as_slice()));
        assert!(receiving.mesh_motion.is_empty());

        let mut malformed = decoded;
        malformed.tree_records[0].matrix.z_axis.w = 1.0;
        assert!(prepare_terrain_visual_archive(&receiving, &malformed).is_err());
        assert!(receiving.height_deltas.is_empty());
    }
}
