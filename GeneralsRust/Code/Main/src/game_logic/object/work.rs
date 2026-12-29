//! Work performed by an actor or at a site. These components are local to a
//! single Object. Save archives use explicit ObjectSnapshot records. The serde
//! names keep the separate, flat Object JSON representation stable.
use super::{ObjectId, SupplyTruckState};
use generals_sim::docking::RepairDockCache;
use serde::{Deserialize, Serialize};

/// One construction site's progress and exclusive builder. The builder's own
/// task and work positions live on its DozerAIUpdate.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Construction {
    /// Simulation progress. Selling can take it below zero before retirement.
    #[serde(rename = "construction_percent")]
    pub percent: f32,
    #[serde(default)]
    pub builder_id: Option<ObjectId>,
    /// ProductionUpdate clears the completion model bit at this logic frame.
    #[serde(rename = "construction_complete_clear_frame")]
    pub complete_clear_frame: u32,
    /// Instant construction can admit power while the status bit is still set.
    #[serde(skip)]
    pub(crate) power_admitted: bool,
}

impl Default for Construction {
    fn default() -> Self {
        // Object.cpp:260–268 creates a complete object with no builder.
        Self {
            percent: 1.0,
            builder_id: None,
            complete_clear_frame: 0,
            power_admitted: false,
        }
    }
}

impl Construction {
    pub(crate) fn accepts_builder(&self, builder: ObjectId) -> bool {
        self.builder_id.is_none_or(|owner| owner == builder)
    }

    pub(super) fn take_completion_deadline(&mut self, now: u32) -> bool {
        if self.complete_clear_frame == 0 || now < self.complete_clear_frame {
            return false;
        }
        self.complete_clear_frame = 0;
        true
    }
}

/// SupplyTruckAIUpdate, WorkerAIUpdate and supply stock. A warehouse's stock
/// and a carrier's physical cargo are distinct even when both are zero.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Supply {
    pub preferred_dock_id: Option<ObjectId>,
    /// OneShot stays consumed after the last starter collector dies.
    #[serde(rename = "supply_center_spawn_behavior_fired")]
    pub starter_spawned: bool,
    #[serde(rename = "supply_truck_state")]
    pub truck_state: SupplyTruckState,
    #[serde(rename = "supply_truck_force_pending")]
    pub force_pending: bool,
    #[serde(rename = "supply_truck_next_dock_action_frame")]
    pub next_dock_action_frame: u32,
    pub(super) warehouse_boxes: i32,
    #[serde(rename = "carried_supply_boxes")]
    pub(super) carried_boxes: i32,
    #[serde(rename = "drawable_supply_boxes")]
    pub drawable_boxes: i32,
    #[serde(rename = "drawable_supply_max_boxes")]
    pub drawable_max_boxes: i32,
}

impl Supply {
    pub(super) fn new(starting_boxes: i32) -> Self {
        Self {
            warehouse_boxes: starting_boxes,
            drawable_boxes: starting_boxes,
            drawable_max_boxes: starting_boxes,
            ..Self::default()
        }
    }

    pub(super) fn set_stock(&mut self, boxes: i32, starting: i32) {
        self.warehouse_boxes = boxes;
        self.drawable_boxes = boxes;
        self.drawable_max_boxes = starting;
    }

    pub(super) fn set_cargo(&mut self, boxes: i32, capacity: i32) {
        self.carried_boxes = boxes;
        self.drawable_boxes = boxes;
        self.drawable_max_boxes = capacity;
    }

    /// A player-issued dock order pins the dock even across gather/return cycles.
    pub(crate) fn choose_dock(&mut self, dock: ObjectId) {
        self.preferred_dock_id = Some(dock);
        self.truck_state = SupplyTruckState::Wanting;
        self.force_pending = true;
    }

    /// A newly released starter collector wants work immediately.
    pub(crate) fn start_collecting(&mut self) {
        self.force_pending = true;
        self.truck_state = SupplyTruckState::Wanting;
        self.next_dock_action_frame = 0;
    }

    /// WorkerAIUpdate resets the supply submachine on leaving supply mode.
    /// Only a new dozer task forgets the chosen dock.
    pub(crate) fn park(&mut self) {
        self.truck_state = SupplyTruckState::Idle;
        self.force_pending = false;
        self.next_dock_action_frame = 0;
    }

    pub(crate) fn is_active(&self) -> bool {
        self.truck_state != SupplyTruckState::Idle || self.force_pending
    }

    pub(crate) fn ready_to_load(&mut self, frame: u32, delay: u32) -> bool {
        self.dock_action_due(SupplyTruckState::DockingWarehouse, frame, delay)
    }

    pub(crate) fn ready_to_unload(&mut self, frame: u32, delay: u32) -> bool {
        self.dock_action_due(SupplyTruckState::DockingCenter, frame, delay)
    }

    /// AIDock only schedules an action on entry, even with zero delay.
    /// Waiting ticks must keep the deadline restored from a save.
    fn dock_action_due(&mut self, phase: SupplyTruckState, frame: u32, delay: u32) -> bool {
        if self.truck_state == phase {
            return frame >= self.next_dock_action_frame;
        }
        if phase == SupplyTruckState::DockingWarehouse {
            self.force_pending = false;
        }
        self.truck_state = phase;
        self.next_dock_action_frame = frame.saturating_add(delay);
        false
    }
}

/// A dock grants exclusive access to one docker. A retiring reservation can
/// only clear the repair cache if it still belongs to that same docker.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Docking {
    #[serde(rename = "dock_active_docker")]
    pub active_docker: Option<ObjectId>,
    #[serde(rename = "repair_dock_cache")]
    pub(crate) repair: RepairDockCache,
    /// Reconciled synchronously with the owning world's approach queue.
    #[serde(skip)]
    pub(crate) cancel_epoch: u64,
}

impl Docking {
    pub(crate) fn release(&mut self, docker: ObjectId) -> bool {
        let held = self.active_docker == Some(docker);
        if held {
            self.active_docker = None;
        }
        if self.repair.last_repair == Some(docker) {
            self.repair.last_repair = None;
        }
        held
    }
}
