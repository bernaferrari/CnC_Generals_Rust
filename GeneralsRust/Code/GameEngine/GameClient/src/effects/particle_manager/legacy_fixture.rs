//! Adapter for tests that exercise the legacy GameLogic particle interface.
use super::*;
use game_engine::common::name_key_generator::NameKeyGenerator;
use glam::{Mat3, Mat4 as GlamMat4};

std::thread_local! {
    static TEST_PARTICLE_SLOT: std::cell::RefCell<Option<ParticleSystemManager>> =
        std::cell::RefCell::new(None);
}

pub fn with_particle_system_slot_mut<R>(
    f: impl FnOnce(&mut Option<ParticleSystemManager>) -> R,
) -> Result<R, ParticleSystemError> {
    Ok(TEST_PARTICLE_SLOT.with(|slot| f(&mut slot.borrow_mut())))
}

/// Take-guard over the legacy fixture slot.
/// Prefer `with_particle_system_slot_mut` when the borrow can stay scoped.
pub struct ParticleSlotGuard {
    slot: Option<ParticleSystemManager>,
}

impl std::ops::Deref for ParticleSlotGuard {
    type Target = Option<ParticleSystemManager>;
    fn deref(&self) -> &Self::Target {
        &self.slot
    }
}

impl std::ops::DerefMut for ParticleSlotGuard {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.slot
    }
}

impl Drop for ParticleSlotGuard {
    fn drop(&mut self) {
        let taken = self.slot.take();
        let _ = with_particle_system_slot_mut(|slot| {
            // Only restore when the fixture still owns the slot (nested takes
            // leave None here and the outer guard's Drop writes last).
            if slot.is_none() {
                *slot = taken;
            } else if taken.is_some() {
                // Nested get_* while an outer guard is live — prefer the
                // outer owner's value and drop this inner snapshot.
                drop(taken);
            }
        });
    }
}

/// Get a take-guard over the fixture slot.
pub fn get_particle_system_manager() -> Result<ParticleSlotGuard, ParticleSystemError> {
    get_particle_system_manager_mut()
}

/// Get mutable reference to the particle slot (take-guard).
pub fn get_particle_system_manager_mut() -> Result<ParticleSlotGuard, ParticleSystemError> {
    with_particle_system_slot_mut(|slot| ParticleSlotGuard {
        slot: slot.take(),
    })
}
