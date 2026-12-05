//! Object lifecycle records carried by the Rust world snapshot.
//!
//! C++ Object::xfer restores each authored module after the Object header.
//! The Rust world schema stores the same continuations as typed fields.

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
    pub(crate) body_kind: Option<crate::game_logic::thing::BodyKind>,
    pub(crate) geometry_shape: Option<generals_sim::object::GeometryShape>,
    /// A missing layer uses the Object constructor's ground layer.
    pub current_layer: Option<u8>,
    /// C++ TransportContain::m_frameExitNotBusy, zero until an exit is busy.
    pub(crate) frame_exit_not_busy: u32,
    pub(crate) repair_dock: Option<RepairDockSnapshot>,
    pub(crate) behaviors: Box<ObjectBehaviorRecords>,
    pub(crate) components: ObjectLifecycleComponents,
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
