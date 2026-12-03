use super::{HostBoobyTrapPlant, HostBoobyTrapRegistry, ObjectId};
use crate::save_load::snapshot::{
    BoobyTrapPlantSnapshot, BoobyTrapPlanterFrameSnapshot, BoobyTrapRecordSnapshot,
};

impl HostBoobyTrapRegistry {
    pub(crate) fn capture_snapshot(
        &self,
        objects_spawned: u32,
        trapped_ids: Vec<u32>,
    ) -> BoobyTrapRecordSnapshot {
        let mut plants: Vec<_> = self
            .plants
            .values()
            .map(|plant| BoobyTrapPlantSnapshot {
                structure_id: plant.structure_id,
                planter_id: plant.planter_id,
                planter_team: plant.planter_team,
                plant_frame: plant.plant_frame,
                geometry_radius_bits: plant.geometry_radius.to_bits(),
                charge_object_id: plant.charge_object_id,
                plant_x_bits: plant.plant_x.to_bits(),
                plant_z_bits: plant.plant_z.to_bits(),
                next_ping_frame: plant.next_ping_frame,
            })
            .collect();
        plants.sort_by_key(|plant| plant.structure_id);
        let mut last_plant_frames: Vec<_> = self
            .last_plant_frame
            .iter()
            .map(|(&planter, &plant_frame)| BoobyTrapPlanterFrameSnapshot {
                planter_id: ObjectId(planter),
                plant_frame,
            })
            .collect();
        last_plant_frames.sort_by_key(|row| row.planter_id);
        BoobyTrapRecordSnapshot {
            plants,
            last_plant_frames,
            plants_total: self.plants_total,
            detonations_total: self.detonations_total,
            units_hit_total: self.units_hit_total,
            capture_triggers: self.capture_triggers,
            death_triggers: self.death_triggers,
            upgrades_applied: self.upgrades_applied,
            objects_spawned,
            trapped_ids,
        }
    }

    pub(crate) fn from_snapshot(record: &BoobyTrapRecordSnapshot) -> Self {
        Self {
            plants: record
                .plants
                .iter()
                .map(|row| {
                    (
                        row.structure_id.0,
                        HostBoobyTrapPlant {
                            structure_id: row.structure_id,
                            planter_id: row.planter_id,
                            planter_team: row.planter_team,
                            plant_frame: row.plant_frame,
                            geometry_radius: f32::from_bits(row.geometry_radius_bits),
                            charge_object_id: row.charge_object_id,
                            plant_x: f32::from_bits(row.plant_x_bits),
                            plant_z: f32::from_bits(row.plant_z_bits),
                            next_ping_frame: row.next_ping_frame,
                        },
                    )
                })
                .collect(),
            last_plant_frame: record
                .last_plant_frames
                .iter()
                .map(|row| (row.planter_id.0, row.plant_frame))
                .collect(),
            plants_total: record.plants_total,
            detonations_total: record.detonations_total,
            units_hit_total: record.units_hit_total,
            capture_triggers: record.capture_triggers,
            death_triggers: record.death_triggers,
            upgrades_applied: record.upgrades_applied,
        }
    }
}
