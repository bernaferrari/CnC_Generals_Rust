//! Die receipts and authored SlowDeath on the Object, with ordered world removals.
use super::WorldSnapshot;
use crate::game_logic::kill_credit::KillScorePhase;
use crate::game_logic::native_die_definition::{
    NativeDieDeclaration, NativeDieKind, NativeDieRuntime, NativeSlowDeath, NativeSlowFamily,
    SlowDeathFlight,
};
use crate::game_logic::{GameLogic, Object};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct NativeDieObjectSnapshot {
    declarations: Option<Vec<String>>,
    pub(crate) runtime: NativeDieRuntime,
    score_completed: bool,
}

impl NativeDieObjectSnapshot {
    pub(super) fn capture(object: &Object) -> SaveLoadResult<Self> {
        if object.life.native_die_runtime.pending_create.is_some() {
            return Err(corrupted(format!(
                "object {} has incomplete CreateObjectDie dispatch; finish its synchronous creation before saving",
                object.id.0
            )));
        }
        let declarations = object
            .thing()
            .template
            .modules.native_die_declarations
            .as_deref()
            .unwrap_or(&[]);
        if !object
            .life.native_die_runtime
            .validate(declarations, object.has_ai_update_interface())
        {
            return Err(corrupted(format!(
                "invalid runtime for object {}",
                object.id.0
            )));
        }
        validate_temporal(
            &object.life.native_die_runtime,
            declarations,
            object.status.on_die_started,
            object.status.destroyed
                || (object.status.effectively_dead && !object.is_inactive_body()),
        )?;
        if let Some(receipt) = object.life.native_die_runtime.slow_death {
            validate_slow_death_continuation(
                Some(receipt),
                object
                    .life.slow_death
                    .as_ref()
                    .map(|timer| (timer.begin_frame, timer.destroy_at_frame)),
                object.life.demise.jet_slow_death.is_some(),
                declarations,
                Some(object),
            )?;
        }
        if object.life.demise.kill_score_phase == KillScorePhase::Complete
            && !object.active_body_ledger.kill_experience_awarded
        {
            return Err(corrupted(
                "full score completion lacks independent XP admission receipt",
            ));
        }
        Ok(Self {
            declarations: identity(&object.thing().template),
            runtime: object.life.native_die_runtime.clone(),
            score_completed: object.life.demise.kill_score_phase == KillScorePhase::Complete,
        })
    }

    pub(super) fn validate_shape(&self) -> SaveLoadResult<()> {
        if self
            .runtime
            .slow_death
            .and_then(|slow| slow.helicopter)
            .is_some_and(|flight| {
                !flight.forward_angle.is_finite()
                    || !flight.forward_speed.is_finite()
                    || !flight.self_spin.is_finite()
            })
        {
            return Err(corrupted("non-finite helicopter slow-death state"));
        }
        Ok(())
    }

    fn apply(&self, object: &mut Object) {
        if let Some(slow_death) = self.runtime.slow_death {
            slow_death.flight.apply_model(object);
        }
        object.life.native_die_runtime = self.runtime.clone();
        object.life.demise.kill_score_phase = if self.score_completed {
            KillScorePhase::Complete
        } else {
            KillScorePhase::Ready
        };
    }
}

fn identity(template: &crate::game_logic::ThingTemplate) -> Option<Vec<String>> {
    template
        .modules.native_die_declarations
        .as_ref()
        .map(|declarations| {
            declarations
                .iter()
                .map(|declaration| declaration.persistence_identity())
                .collect()
        })
}
/// World onDie admits every authored slot. The bounded Object-only adapter
/// admits local FX/Create slots; Physics acknowledges its source-aware Crush
/// callback too. Both deliberately leave the world latch unset.
fn validate_temporal(
    runtime: &NativeDieRuntime,
    declarations: &[NativeDieDeclaration],
    started: bool,
    dead: bool,
) -> SaveLoadResult<()> {
    if runtime.ai_dead && !started {
        return Err(corrupted("AI-dead receipt requires world onDie admission"));
    }
    if runtime.slow_death.is_some() && !started {
        return Err(corrupted(
            "SlowDeath receipt requires world onDie admission",
        ));
    }
    if runtime.completed.is_empty() || started {
        return Ok(());
    }
    if !dead {
        return Err(corrupted(
            "completed Die receipt belongs to a live unstarted Body",
        ));
    }
    if runtime.completed.iter().any(|index| {
        !declarations.iter().any(|declaration| {
            declaration.source_index == *index
                && matches!(
                    declaration.kind,
                    NativeDieKind::Fx(_) | NativeDieKind::Create { .. } | NativeDieKind::Crush
                )
        })
    }) {
        return Err(corrupted(
            "standalone death receipt contains a world-only Die slot",
        ));
    }
    Ok(())
}

fn validate_slow_death_continuation(
    receipt: Option<NativeSlowDeath>,
    base_clock: Option<(u32, u32)>,
    has_jet: bool,
    declarations: &[NativeDieDeclaration],
    object: Option<&Object>,
) -> SaveLoadResult<()> {
    if let Some(receipt) = receipt {
        let (start, destruction) =
            base_clock.ok_or_else(|| corrupted("SlowDeath receipt has no timer"))?;
        let jet_selected = matches!(
            receipt.family_in(declarations),
            Some(NativeSlowFamily::Jet(_))
        );
        if jet_selected != has_jet {
            return Err(corrupted(
                "SlowDeath selected slot and Jet continuation disagree",
            ));
        }
        if receipt.helicopter.is_some_and(|flight| {
            !flight.forward_angle.is_finite()
                || !flight.forward_speed.is_finite()
                || !flight.self_spin.is_finite()
                || (flight.retired && flight.hit_ground.is_none())
        }) {
            return Err(corrupted("invalid authored helicopter crash state"));
        }
        if receipt.midpoint_frame.wrapping_sub(start) > destruction.wrapping_sub(start) {
            return Err(corrupted(
                "SlowDeath midpoint falls outside its admitted lifetime",
            ));
        }
        if receipt.flight != SlowDeathFlight::NotFlung
            && !object.is_some_and(|object| object.authors_behavior_module("PhysicsBehavior"))
        {
            return Err(corrupted(
                "SlowDeath flight requires an authored PhysicsBehavior",
            ));
        }
    }
    Ok(())
}

pub(super) fn validate(snapshot: &WorldSnapshot, world: &GameLogic) -> SaveLoadResult<()> {
    for (&id, saved) in &snapshot.objects {
        let record = &saved.native_die;
        if record.score_completed && !saved.lifecycle.runtime.body.kill_experience_awarded {
            return Err(corrupted(
                "full score completion lacks independent XP admission receipt",
            ));
        }
        let resolved = super::receiving_template::resolve(world, &saved.template_name)?;
        let template = resolved.as_deref();
        if record.declarations != template.and_then(identity) {
            return Err(corrupted(format!(
                "receiving Die declarations differ for {}",
                saved.template_name
            )));
        }
        let declarations = template
            .and_then(|template| template.modules.native_die_declarations.as_deref())
            .unwrap_or(&[]);
        // Inert construction uses the same receiving interface admission as runtime.
        // Historical unbound tool objects need no fabricated template to admit empty receipts.
        let receiving = template.map(|template| {
            let mut template = template.clone();
            // Match Object restoration: validated saved kind wins
            // when the receiving immutable catalog left that class unspecified.
            if let Some(kind) = saved.lifecycle.body_kind {
                template.body.body_kind = Some(kind);
            }
            let runtime = world.temporary_weapon_runtime_for_template(&template, 0);
            Object::new_with_initial_status_and_temporary_weapons(
                template,
                id,
                saved.team,
                0,
                Default::default(),
                runtime,
                world.body_damage_policy(),
            )
        });
        let has_ai = receiving
            .as_ref()
            .is_some_and(Object::has_ai_update_interface);
        let inactive = receiving.as_ref().is_some_and(Object::is_inactive_body);
        if record.runtime.pending_create.is_some() {
            return Err(corrupted(
                "incomplete CreateObjectDie receipt cannot be restored",
            ));
        }
        if !record.runtime.validate(declarations, has_ai) {
            return Err(corrupted("invalid completed slot or AI receipt"));
        }
        let state = saved.lifecycle.private_status;
        let behavior = &saved.lifecycle.behaviors;
        validate_slow_death_continuation(
            record.runtime.slow_death,
            behavior
                .slow_death
                .as_ref()
                .map(|timer| (timer.begin_frame, timer.destroy_at_frame)),
            behavior.jet_slow_death.is_some(),
            declarations,
            receiving.as_ref(),
        )?;
        validate_temporal(
            &record.runtime,
            declarations,
            state.on_die_started,
            saved.status.destroyed || (state.effectively_dead && !inactive),
        )?;
    }
    Ok(())
}

pub(super) fn validate_removals(snapshot: &WorldSnapshot) -> SaveLoadResult<()> {
    let mut pending = std::collections::HashSet::new();
    for removal in &snapshot.pending_object_removals {
        if removal.id.0 == 0 || !pending.insert(removal.id) {
            return Err(corrupted("invalid or duplicate pending removal owner"));
        }
        let started = snapshot
            .objects
            .get(&removal.id)
            .is_some_and(|object| object.lifecycle.private_status.on_die_started);
        if !snapshot
            .objects
            .get(&removal.id)
            .is_some_and(|object| object.status.destroyed)
            || removal.needs_death_effects() != started
            || (!removal.needs_death_effects() && removal.killer.is_some())
        {
            return Err(corrupted(
                "invalid pending physical-removal owner, duplicate, or stage",
            ));
        }
    }
    Ok(())
}

pub(super) fn apply(snapshot: &WorldSnapshot, world: &mut GameLogic) {
    for (id, saved) in &snapshot.objects {
        if let Some(object) = world.objects.get_mut(id) {
            saved.native_die.apply(object);
        }
    }
    world.restore_pending_object_removals(snapshot.pending_object_removals.clone());
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("native Die continuation: {error}"))
}

#[cfg(test)]
#[path = "native_die_persist_tests.rs"]
mod tests;
