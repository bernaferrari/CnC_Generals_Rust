//! World-owned BoobyTrap registry and the state needed to resume it.

use generals_game_domain::{ObjectId, Team};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Retail SpecialPower ReloadTime 7500ms → 225 frames @ 30 FPS.
pub const BOOBY_RELOAD_FRAMES: u32 = 225;
/// Retail MaxSpecialObjects residual.
pub const BOOBY_MAX_SPECIAL_OBJECTS: u32 = 100;

/// Whether plant reload residual is ready.
pub fn booby_trap_ready(current_frame: u32, last_plant_frame: Option<u32>) -> bool {
    match last_plant_frame {
        Some(last) => current_frame.saturating_sub(last) >= BOOBY_RELOAD_FRAMES,
        None => true,
    }
}

/// Active residual plant on a structure.
#[derive(Debug, Clone)]
pub struct BoobyTrapPlant {
    pub structure_id: ObjectId,
    pub planter_id: ObjectId,
    pub planter_team: Team,
    pub plant_frame: u32,
    /// Residual geometry radius used at detonation (selection_radius residual).
    pub geometry_radius: f32,
    /// C++ SpecialObject BoobyTrap Thing id residual.
    pub charge_object_id: Option<ObjectId>,
    /// C++ StickyBombUpdate immobile plant XY freeze.
    pub plant_x: f32,
    pub plant_z: f32,
    /// C++ StickyBombUpdate m_nextPingFrame.
    pub next_ping_frame: Option<u32>,
}

/// Host residual honesty registry for BoobyTrap plant / detonate.
#[derive(Debug, Clone, Default)]
pub struct BoobyTrapRegistry {
    /// structure_id → plant residual.
    plants: HashMap<u32, BoobyTrapPlant>,
    /// Last plant frame per rebel (reload residual).
    last_plant_frame: HashMap<u32, u32>,
    pub plants_total: u32,
    pub detonations_total: u32,
    pub units_hit_total: u32,
    pub capture_triggers: u32,
    pub death_triggers: u32,
    pub upgrades_applied: u32,
    objects_spawned: u32,
}

impl BoobyTrapRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_spawned_count(mut self, objects_spawned: u32) -> Self {
        self.objects_spawned = objects_spawned;
        self
    }

    pub fn spawned_count(&self) -> u32 {
        self.objects_spawned
    }

    pub fn record_spawned_object(&mut self) {
        self.objects_spawned = self.objects_spawned.saturating_add(1);
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn active_count(&self) -> usize {
        self.plants.len()
    }

    pub fn plant(&self, structure_id: ObjectId) -> Option<&BoobyTrapPlant> {
        self.plants.get(&structure_id.0)
    }

    pub fn is_booby_trapped(&self, structure_id: ObjectId) -> bool {
        self.plants.contains_key(&structure_id.0)
    }

    pub fn record_upgrade_applied(&mut self, count: u32) {
        self.upgrades_applied = self.upgrades_applied.saturating_add(count);
    }

    /// Whether rebel may plant (reload residual).
    pub fn plant_ready(&self, planter_id: ObjectId, current_frame: u32) -> bool {
        booby_trap_ready(
            current_frame,
            self.last_plant_frame.get(&planter_id.0).copied(),
        )
    }

    /// Install residual plant. Returns previous plant if structure was already trapped.
    pub fn install(
        &mut self,
        structure_id: ObjectId,
        planter_id: ObjectId,
        planter_team: Team,
        plant_frame: u32,
        geometry_radius: f32,
        charge_object_id: Option<ObjectId>,
    ) -> Option<BoobyTrapPlant> {
        let prev = self.plants.remove(&structure_id.0);
        self.plants.insert(
            structure_id.0,
            BoobyTrapPlant {
                structure_id,
                planter_id,
                planter_team,
                plant_frame,
                geometry_radius: geometry_radius.max(1.0),
                charge_object_id,
                plant_x: 0.0,
                plant_z: 0.0,
                next_ping_frame: Some(plant_frame.saturating_add(30)),
            },
        );
        self.last_plant_frame.insert(planter_id.0, plant_frame);
        self.plants_total = self.plants_total.saturating_add(1);
        prev
    }

    /// Active SpecialObject count for MaxSpecialObjects residual.
    pub fn active_special_objects_for_planter(&self, planter_id: ObjectId) -> u32 {
        self.plants
            .values()
            .filter(|p| p.planter_id == planter_id && p.charge_object_id.is_some())
            .count() as u32
    }

    /// Whether planter may place another BoobyTrap (MaxSpecialObjects residual).
    pub fn can_place_special_object(&self, planter_id: ObjectId) -> bool {
        self.active_special_objects_for_planter(planter_id) < BOOBY_MAX_SPECIAL_OBJECTS
    }

    /// Bind charge object id after spawn residual.
    pub fn set_charge_object(&mut self, structure_id: ObjectId, charge_id: ObjectId) {
        if let Some(p) = self.plants.get_mut(&structure_id.0) {
            p.charge_object_id = Some(charge_id);
        }
    }

    /// Remember bomber plant XY the first time we see the charge.
    pub fn capture_plant_xy_if_unset(&mut self, structure_id: ObjectId, x: f32, z: f32) {
        if let Some(p) = self.plants.get_mut(&structure_id.0) {
            if p.plant_x == 0.0 && p.plant_z == 0.0 {
                p.plant_x = x;
                p.plant_z = z;
            }
        }
    }

    pub fn plants(&self) -> impl Iterator<Item = &BoobyTrapPlant> {
        self.plants.values()
    }

    pub fn plant_mut(&mut self, structure_id: ObjectId) -> Option<&mut BoobyTrapPlant> {
        self.plants.get_mut(&structure_id.0)
    }

    /// C++ immobile follow: keep plant XY, ground Y.
    pub fn immobile_follow_pos(&self, structure_id: ObjectId, ground_y: f32) -> Option<glam::Vec3> {
        let p = self.plants.get(&structure_id.0)?;
        if p.plant_x == 0.0 && p.plant_z == 0.0 {
            return None;
        }
        Some(glam::Vec3::new(p.plant_x, ground_y, p.plant_z))
    }

    /// Take plant for detonation (clears residual).
    pub fn take_plant(&mut self, structure_id: ObjectId) -> Option<BoobyTrapPlant> {
        self.plants.remove(&structure_id.0)
    }

    pub fn forget_structure(&mut self, structure_id: ObjectId) {
        self.plants.remove(&structure_id.0);
    }

    pub fn record_detonation(&mut self, units_hit: u32, via_capture: bool, via_death: bool) {
        self.detonations_total = self.detonations_total.saturating_add(1);
        self.units_hit_total = self.units_hit_total.saturating_add(units_hit);
        if via_capture {
            self.capture_triggers = self.capture_triggers.saturating_add(1);
        }
        if via_death {
            self.death_triggers = self.death_triggers.saturating_add(1);
        }
    }
}

/// Schema-104 typed BTRY continuation. Hash-map iteration order in the legacy
/// serde representation was never semantic; typed rows are canonicalized by
/// object id. Finite f32 values retain exact IEEE bits, including -0.0 and
/// subnormals.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BoobyTrapRecordSnapshot {
    pub plants: Vec<BoobyTrapPlantSnapshot>,
    pub last_plant_frames: Vec<BoobyTrapPlanterFrameSnapshot>,
    pub plants_total: u32,
    pub detonations_total: u32,
    pub units_hit_total: u32,
    pub capture_triggers: u32,
    pub death_triggers: u32,
    pub upgrades_applied: u32,
    pub objects_spawned: u32,
    pub trapped_ids: Vec<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoobyTrapPlantSnapshot {
    pub structure_id: ObjectId,
    pub planter_id: ObjectId,
    pub planter_team: Team,
    pub plant_frame: u32,
    pub geometry_radius_bits: u32,
    pub charge_object_id: Option<ObjectId>,
    pub plant_x_bits: u32,
    pub plant_z_bits: u32,
    pub next_ping_frame: Option<u32>,
}

impl BoobyTrapPlantSnapshot {
    pub fn geometry_radius(&self) -> f32 {
        f32::from_bits(self.geometry_radius_bits)
    }
    pub fn plant_x(&self) -> f32 {
        f32::from_bits(self.plant_x_bits)
    }
    pub fn plant_z(&self) -> f32 {
        f32::from_bits(self.plant_z_bits)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoobyTrapPlanterFrameSnapshot {
    pub planter_id: ObjectId,
    pub plant_frame: u32,
}

impl BoobyTrapRegistry {
    pub fn capture_snapshot(&self, trapped_ids: Vec<u32>) -> BoobyTrapRecordSnapshot {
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
            objects_spawned: self.objects_spawned,
            trapped_ids,
        }
    }

    pub fn from_snapshot(record: &BoobyTrapRecordSnapshot) -> Self {
        Self {
            plants: record
                .plants
                .iter()
                .map(|row| {
                    (
                        row.structure_id.0,
                        BoobyTrapPlant {
                            structure_id: row.structure_id,
                            planter_id: row.planter_id,
                            planter_team: row.planter_team,
                            plant_frame: row.plant_frame,
                            geometry_radius: row.geometry_radius(),
                            charge_object_id: row.charge_object_id,
                            plant_x: row.plant_x(),
                            plant_z: row.plant_z(),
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
            objects_spawned: record.objects_spawned,
        }
    }
}
