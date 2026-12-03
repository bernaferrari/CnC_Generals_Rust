//! Source-identified continuation of the actual receiving base AI machine.
//! The wire value is detached save data; mutable continuation stays on Object.
use crate::game_logic::object::BaseAiContinuation;
use crate::game_logic::{Object, ThingTemplate};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BaseAiObjectSnapshot {
    source: Option<(u32, String, String)>,
    continuation: Option<BaseAiContinuation>,
}

fn bad(message: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("ReceivingBaseAI: {message}"))
}

impl BaseAiObjectSnapshot {
    pub(super) fn continuation(&self) -> Option<&BaseAiContinuation> {
        self.continuation.as_ref()
    }

    pub(crate) fn capture(object: &Object) -> SaveLoadResult<Self> {
        let admitted = object.thing().template.receiving_client_template.as_ref();
        let source = admitted.and_then(|template| template.receiving_ai_identity());
        // Active control requires a real receiving AI module; the status
        // scalar alone cannot restore the native machine.
        if source.is_none() && !object.base_ai_control_is_inert() {
            return Err(bad(format_args!(
                "active control has no admitted AI source: object {:?} template {:?}, control {:?}",
                object.id,
                object.template_name,
                object.capture_base_ai_continuation()
            )));
        }
        let continuation = source
            .as_ref()
            .map(|_| object.capture_base_ai_continuation());
        let snapshot = Self {
            source,
            continuation,
        };
        snapshot.validate_for_template(&object.thing().template)?;
        Ok(snapshot)
    }

    /// Detached validation; callers run this before changing frame or objects.
    pub(crate) fn validate_for_template(&self, template: &ThingTemplate) -> SaveLoadResult<()> {
        let expected = template
            .receiving_client_template
            .as_ref()
            .and_then(|template| template.receiving_ai_identity());
        if self.source != expected || self.source.is_some() != self.continuation.is_some() {
            return Err(bad("source identity or continuation presence mismatch"));
        }
        if let Some(value) = &self.continuation {
            value.validate().map_err(bad)?;
        }
        Ok(())
    }

    /// The historical status scalar is a checked wire projection, never a
    /// restore producer. Shared detached preflight supplies that saved scalar.
    pub(crate) fn validate_ai_state_projection(
        &self,
        state: &crate::game_logic::AIState,
    ) -> SaveLoadResult<()> {
        match &self.continuation {
            Some(value) if &value.projected_state() == state => Ok(()),
            // Without a native machine only the inert state is representable.
            None if self.source.is_none() && *state == crate::game_logic::AIState::Idle => Ok(()),
            _ => Err(bad("status AI state disagrees with native14 owner/source")),
        }
    }

    /// Apply after receiving admission; never dispatch a command or replay entry.
    pub(crate) fn apply_after_admission(&self, object: &mut Object) -> SaveLoadResult<()> {
        self.validate_for_template(&object.thing().template)?;
        if let Some(value) = &self.continuation {
            object
                .restore_base_ai_continuation(value.clone())
                .map_err(bad)?;
        } else if !object.base_ai_control_is_inert() {
            return Err(bad("source-less receiving object has active AI control"));
        }
        Ok(())
    }
}

#[cfg(test)]
pub(crate) fn round_trip_typed_record(snapshot: &BaseAiObjectSnapshot) -> BaseAiObjectSnapshot {
    let bytes = bincode::serde::encode_to_vec(snapshot, bincode::config::legacy()).unwrap();
    super::world_codec::decode_exact(&bytes).unwrap()
}

#[cfg(test)]
mod owner_tests;
