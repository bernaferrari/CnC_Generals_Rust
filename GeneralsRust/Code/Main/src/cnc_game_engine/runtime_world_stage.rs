//! Stage a native save candidate until Main validates the complete receiving world.

use gamelogic::system::engine_stores::{self, WorldServices};
use gamelogic::team::{TeamFactory, TeamFactoryDeferredEffects};
use generals_sim::team_factory_access::TeamCallbackStage;
use std::{marker::PhantomData, rc::Rc, sync::Arc};

/// Hold the receiving world's callbacks without publishing its service binding.
#[must_use = "keep the stage alive throughout candidate preparation"]
pub(crate) struct HostRuntimeWorldStage {
    team_stage: TeamCallbackStage<TeamFactory>,
    candidate: Arc<WorldServices>,
}

impl HostRuntimeWorldStage {
    pub(crate) fn begin(candidate: &Arc<WorldServices>) -> Self {
        let team_stage = candidate
            .team_factory()
            .begin_save_stage()
            .expect("TeamFactory already staging a save");
        Self {
            team_stage,
            candidate: Arc::clone(candidate),
        }
    }

    pub(crate) fn finish(self) -> StagedHostRuntimeWorld {
        StagedHostRuntimeWorld {
            candidate: self.candidate,
            team_factory_effects: self.team_stage.finish(),
            _thread_affinity: PhantomData,
        }
    }
}

/// Detached runtime after map and snapshot admission.
pub(crate) struct StagedHostRuntimeWorld {
    candidate: Arc<WorldServices>,
    team_factory_effects: Vec<TeamFactoryDeferredEffects>,
    _thread_affinity: PhantomData<Rc<()>>,
}

impl StagedHostRuntimeWorld {
    pub(crate) fn preflight_native(
        self,
        expected: &Arc<WorldServices>,
    ) -> Result<CheckedNativeRuntimeWorld, String> {
        if !Arc::ptr_eq(&self.candidate, expected) {
            return Err("native save stage belongs to a different world".into());
        }
        validate_native_team_effects(
            self.team_factory_effects
                .iter()
                .map(TeamFactoryDeferredEffects::pending_callback_counts),
        )?;
        Ok(CheckedNativeRuntimeWorld(self))
    }
}

pub(crate) struct CheckedNativeRuntimeWorld(StagedHostRuntimeWorld);

impl CheckedNativeRuntimeWorld {
    /// Publish the matching world immediately before Main installs its GameLogic.
    pub(crate) fn publish_services(self) {
        let candidate = self.0.candidate;
        if !engine_stores::is_services_active(&candidate) {
            engine_stores::install_services(candidate);
        }
    }
}

/// Native map admission runs authored actions with the receiving interpreter.
/// A deferred Core callback would execute them a second time.
fn validate_native_team_effects(
    effect_counts: impl IntoIterator<Item = (usize, usize)>,
) -> Result<(), String> {
    let (create, generic) = effect_counts.into_iter().fold(
        (0usize, 0usize),
        |(create, generic), (next_create, next_generic)| {
            (
                create.saturating_add(next_create),
                generic.saturating_add(next_generic),
            )
        },
    );
    if create != 0 || generic != 0 {
        return Err(format!(
            "native staged world has unexpected Core team callbacks: {create} create, {generic} generic"
        ));
    }
    Ok(())
}

#[cfg(test)]
pub(crate) fn world_runtime_staging_active_in(services: &WorldServices) -> bool {
    services.team_factory().save_stage_active()
}

#[cfg(test)]
pub(crate) fn world_runtime_staging_active() -> bool {
    engine_stores::try_active_services()
        .is_some_and(|services| world_runtime_staging_active_in(&services))
}

#[cfg(test)]
mod candidate_lifetime_tests;
#[cfg(test)]
mod team_preflight_tests;
