//! Object lifecycle records carried by the Rust world snapshot.
//!
//! C++ Object::xfer restores each authored module after the Object header.
//! The Rust world schema stores the same continuations as typed fields.

use crate::game_logic::host_checkpoint_update::HostCheckpointUpdateData;
use crate::game_logic::host_enemy_near::{ENEMY_NEAR_MODEL_CONDITION, HostEnemyNearData};
use crate::game_logic::object::{ObjectBehaviorRecords, ObjectLifecycleComponents};
use crate::game_logic::{GameLogic, ObjectId};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fmt;

/// Required per-Object state. Identity and destruction status belong to
/// the enclosing Object record.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ObjectLifecycleSnapshot {
    pub object_status_bits: u64,
    pub runtime: Box<super::ObjectRuntimeSnapshot>,
    pub(crate) private_status: ObjectPrivateStatusSnapshot,
    pub(crate) armor_set_second_life: bool,
    pub(crate) upgrades: super::object_upgrades::ObjectUpgradeSnapshot,
    pub(crate) body_kind: Option<crate::game_logic::thing::BodyKind>,
    pub(crate) geometry_shape: Option<generals_sim::object::GeometryShape>,
    /// A missing layer uses the Object constructor's ground layer.
    pub current_layer: Option<u8>,
    /// C++ TransportContain::m_frameExitNotBusy, zero until an exit is busy.
    pub(crate) frame_exit_not_busy: u32,
    pub(crate) repair_dock: Option<RepairDockSnapshot>,
    pub(crate) checkpoint_update: Option<HostCheckpointUpdateData>,
    pub(crate) enemy_near: Option<HostEnemyNearData>,
    pub(crate) behaviors: Box<ObjectBehaviorRecords>,
    pub(crate) components: ObjectLifecycleComponents,
}

/// Object::xfer private flags and the Rust onDie reentry latch.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub(crate) struct ObjectPrivateStatusSnapshot {
    pub(crate) off_map: bool,
    pub(crate) on_die_started: bool,
    pub(crate) effectively_dead: bool,
    pub(crate) keep_as_rubble: bool,
}

/// RepairDockUpdate::xfer v1 stores a historical ObjectId and a raw rate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct RepairDockSnapshot {
    pub(crate) frames_bits: u32,
    pub(crate) last_repair: Option<ObjectId>,
    pub(crate) health_per_frame_bits: u32,
}

impl RepairDockSnapshot {
    pub(super) fn validate(self) -> SaveLoadResult<()> {
        if !f32::from_bits(self.frames_bits).is_finite() {
            return Err(repair_dock_error("nonfinite authored duration"));
        }
        Ok(())
    }

    pub(super) fn apply(self, id: ObjectId, world: &mut GameLogic) {
        if let Some(object) = world.objects.get_mut(&id) {
            let frames = f32::from_bits(self.frames_bits);
            object.restore_repair_dock_state(
                frames,
                self.last_repair,
                f32::from_bits(self.health_per_frame_bits),
            );
            if let Some(template) = world.templates.get_mut(&object.template_name) {
                template.repair_dock_frames_for_full_heal = Some(frames);
            }
        }
    }
}

pub(super) fn validate_repair_docks(
    objects: &BTreeMap<ObjectId, super::ObjectSnapshot>,
    world: &GameLogic,
) -> SaveLoadResult<()> {
    let mut template_frames = HashMap::new();
    for object in objects.values() {
        let template = world.templates.get(&object.template_name);
        let receiving_frames =
            template.and_then(|template| template.repair_dock_frames_for_full_heal);
        let Some(record) = object.lifecycle.repair_dock else {
            if receiving_frames.is_some() {
                return Err(repair_dock_error("missing receiving RepairDock owner"));
            }
            continue;
        };
        record.validate()?;
        if template_frames
            .insert(object.template_name.as_str(), record.frames_bits)
            .is_some_and(|previous| previous != record.frames_bits)
        {
            return Err(repair_dock_error(
                "inconsistent duration for one saved template",
            ));
        }
        match receiving_frames {
            Some(frames) if frames.to_bits() != record.frames_bits => {
                return Err(repair_dock_error(
                    "receiving duration differs from saved module",
                ));
            }
            None if template
                .is_some_and(|template| template.native_lifecycle_definitions.is_some()) =>
            {
                return Err(repair_dock_error(
                    "receiving object lacks saved RepairDock module",
                ));
            }
            _ => {}
        }
    }
    Ok(())
}

fn repair_dock_error(message: &str) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("repair dock continuation: {message}"))
}

#[cfg(test)]
#[path = "repair_dock_snapshot_tests.rs"]
mod repair_dock_tests;

/// A lifecycle continuation failed owner or state validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ObjectLifecycleError {
    InvalidOwnerComponent { component: &'static str },
}

impl fmt::Display for ObjectLifecycleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidOwnerComponent { component } => {
                write!(f, "invalid or missing owner context for {component}")
            }
        }
    }
}

impl std::error::Error for ObjectLifecycleError {}

impl ObjectLifecycleSnapshot {
    /// Whether the saved Object was outside the active map boundary.
    pub fn is_off_map(&self) -> bool {
        self.private_status.off_map
    }

    pub(crate) fn validate_battle_bus(&self) -> Result<(), ObjectLifecycleError> {
        if self
            .behaviors
            .battle_bus_body
            .as_ref()
            .is_some_and(|body| !body.throw_vz.is_finite())
        {
            return Err(ObjectLifecycleError::InvalidOwnerComponent {
                component: "BattleBus body",
            });
        }
        Ok(())
    }

    pub(super) fn apply_armor_and_upgrades(&self, object: &mut crate::game_logic::Object) {
        if self.armor_set_second_life || self.behaviors.battle_bus_body.is_some() {
            object.armor_set_second_life = self.armor_set_second_life;
            object.battle_bus_body = self.behaviors.battle_bus_body.clone();
            super::object_upgrades::apply_second_life_bits(object);
        }
        self.upgrades.apply(object);
    }

    pub(crate) fn validate_slow_death(&self) -> Result<(), ObjectLifecycleError> {
        let behavior = &self.behaviors;
        let finite = behavior.slow_death.as_ref().is_none_or(|death| {
            death.sink_rate_per_frame.is_finite()
                && death.sink_offset.is_finite()
                && death.destruction_altitude.is_finite()
                && death.fling_vx.is_finite()
                && death.fling_vz.is_finite()
                && death.fling_vy.is_finite()
        }) && behavior.jet_slow_death.as_ref().is_none_or(|death| {
            death.roll_rate.is_finite()
                && death.roll_rate_delta.is_finite()
                && death.fall_how_fast.is_finite()
                && death.vertical_velocity.is_finite()
                && death.roll_accum.is_finite()
        }) && behavior.helicopter_slow_death.as_ref().is_none_or(|death| {
            death.orbit_angle.is_finite()
                && death.self_spin.is_finite()
                && death.self_spin_dir.is_finite()
                && death.forward_speed.is_finite()
                && death.vertical_velocity.is_finite()
                && death.orientation_delta.is_finite()
                && death
                    .attach_particle_loc
                    .iter()
                    .all(|value| value.is_finite())
                && death.fx.delay_from_ground_frames.is_finite()
        });
        if !finite {
            return Err(ObjectLifecycleError::InvalidOwnerComponent {
                component: "SlowDeath runtime scalar",
            });
        }
        Ok(())
    }

    pub(super) fn apply_death_and_private_status(&self, object: &mut crate::game_logic::Object) {
        let status = self.private_status;
        object.status.off_map = status.off_map;
        object.status.on_die_started = status.on_die_started;
        object.status.effectively_dead = status.effectively_dead;
        object.status.keep_as_rubble = status.keep_as_rubble;
        let behavior = &self.behaviors;
        object.keep_object_die = behavior.keep_object_die.clone();
        if behavior.slow_death.is_some()
            || behavior.jet_slow_death.is_some()
            || behavior.helicopter_slow_death.is_some()
        {
            object.slow_death = behavior.slow_death.clone();
            object.jet_slow_death = behavior.jet_slow_death.clone();
            object.helicopter_slow_death = behavior.helicopter_slow_death.clone();
        }
    }

    pub(crate) fn validate_proximity_updates(&self) -> Result<(), ObjectLifecycleError> {
        if self.checkpoint_update.as_ref().is_some_and(|data| {
            !data.max_minor_radius.is_finite()
                || !data.path_radius.is_finite()
                || !data.vision_range.is_finite()
        }) {
            return Err(ObjectLifecycleError::InvalidOwnerComponent {
                component: "CheckpointUpdate",
            });
        }
        if self
            .enemy_near
            .as_ref()
            .is_some_and(|data| !data.vision_range.is_finite())
        {
            return Err(ObjectLifecycleError::InvalidOwnerComponent {
                component: "EnemyNearUpdate",
            });
        }
        Ok(())
    }

    pub(super) fn apply_proximity_updates(&self, id: ObjectId, world: &mut GameLogic) {
        if self.checkpoint_update.is_none() && self.enemy_near.is_none() {
            return;
        }
        if let Some(object) = world.host_object_mut(id) {
            if let Some(data) = &self.checkpoint_update {
                apply_checkpoint_door_bits(object, data);
                object.checkpoint_update = Some(data.clone());
            }
            if let Some(data) = &self.enemy_near {
                apply_enemy_near_bits(object, data);
                object.enemy_near = Some(data.clone());
            }
        }
    }
}

fn apply_checkpoint_door_bits(
    object: &mut crate::game_logic::Object,
    data: &HostCheckpointUpdateData,
) {
    use crate::game_logic::host_enum_table_residual::model_condition_bit_name_index;
    if let Some(bit) = model_condition_bit_name_index("DOOR_1_OPENING") {
        object.model_condition_bits &= !(1u128 << bit);
    }
    if let Some(bit) = model_condition_bit_name_index("DOOR_1_CLOSING") {
        object.model_condition_bits &= !(1u128 << bit);
    }
    if let Some(name) = data.door_anim.model_condition() {
        if let Some(bit) = model_condition_bit_name_index(name) {
            object.model_condition_bits |= 1u128 << bit;
        }
    }
}

fn apply_enemy_near_bits(object: &mut crate::game_logic::Object, data: &HostEnemyNearData) {
    use crate::game_logic::host_enum_table_residual::model_condition_bit_name_index;
    let Some(bit) = model_condition_bit_name_index(ENEMY_NEAR_MODEL_CONDITION) else {
        return;
    };
    if data.model_enemy_near || data.enemy_near {
        object.model_condition_bits |= 1u128 << bit;
    } else {
        object.model_condition_bits &= !(1u128 << bit);
    }
}

#[cfg(test)]
#[path = "proximity_update_snapshot_tests.rs"]
mod proximity_update_tests;
