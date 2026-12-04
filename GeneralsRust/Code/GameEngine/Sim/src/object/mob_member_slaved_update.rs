//! Per-world state for authored MobMemberSlavedUpdate instances.

use generals_game_domain::ObjectId;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// C++ `MobStates` (`MobMemberSlavedUpdate.h:58-65`). The current source
/// update never writes most of these states, but the module serializes the
/// slot and `doCatchUpLogic` writes `CatchingUp` when used.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum MobMemberMobState {
    #[default]
    None,
    Idle,
    CatchupNow,
    CatchingUp,
    Attack,
}

/// Simulation continuation written by the original update module.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MobMemberSlavedUpdateState {
    pub frames_to_wait: i32,
    pub mob_state: MobMemberMobState,
    pub personal_color_bits: [u32; 3],
    pub primary_victim: Option<ObjectId>,
    squirrelliness_ratio_bits: u32,
    pub catch_up_crisis_timer: u32,
}

impl MobMemberSlavedUpdateState {
    pub fn squirrelliness_ratio(&self) -> f32 {
        f32::from_bits(self.squirrelliness_ratio_bits)
    }
}

/// Runtime fields of one receiving MobMemberSlavedUpdate module.
///
/// This state is intentionally owned by the GameLogic instance rather than by
/// process-global module registries. `generation` and `epoch` make a stale
/// same-numeric-ID entry inert after replacement or world reset.
#[derive(Debug, Clone)]
pub struct MobMemberSlavedUpdateRuntime {
    generation: u64,
    epoch: u64,
    pub state: MobMemberSlavedUpdateState,
}

impl MobMemberSlavedUpdateRuntime {
    pub fn new(
        generation: u64,
        epoch: u64,
        frames_to_wait: i32,
        personal_color: [f32; 3],
        squirrelliness_ratio: f32,
    ) -> Self {
        Self::bind(
            generation,
            epoch,
            MobMemberSlavedUpdateState {
                frames_to_wait,
                mob_state: MobMemberMobState::None,
                personal_color_bits: personal_color.map(f32::to_bits),
                primary_victim: None,
                squirrelliness_ratio_bits: squirrelliness_ratio.to_bits(),
                catch_up_crisis_timer: 0,
            },
        )
    }

    /// Attach saved state to the current Object lifetime.
    pub fn bind(generation: u64, epoch: u64, state: MobMemberSlavedUpdateState) -> Self {
        Self {
            generation,
            epoch,
            state,
        }
    }

    fn belongs_to(&self, generation: u64, epoch: u64) -> bool {
        self.generation == generation && self.epoch == epoch
    }
}

/// Per-world MobMemberSlavedUpdate module instances keyed by receiving object.
#[derive(Debug, Default)]
pub struct MobMemberSlavedUpdateRegistry {
    states: HashMap<ObjectId, MobMemberSlavedUpdateRuntime>,
}

impl MobMemberSlavedUpdateRegistry {
    pub fn clear(&mut self) {
        self.states.clear();
    }

    pub fn insert(&mut self, id: ObjectId, state: MobMemberSlavedUpdateRuntime) {
        self.states.insert(id, state);
    }

    pub fn remove(&mut self, id: ObjectId) {
        self.states.remove(&id);
    }

    pub fn get_valid(
        &self,
        id: ObjectId,
        generation: u64,
        epoch: u64,
    ) -> Option<&MobMemberSlavedUpdateRuntime> {
        self.states
            .get(&id)
            .filter(|state| state.belongs_to(generation, epoch))
    }

    pub fn get_valid_mut(
        &mut self,
        id: ObjectId,
        generation: u64,
        epoch: u64,
    ) -> Option<&mut MobMemberSlavedUpdateRuntime> {
        self.states
            .get_mut(&id)
            .filter(|state| state.belongs_to(generation, epoch))
    }
}
