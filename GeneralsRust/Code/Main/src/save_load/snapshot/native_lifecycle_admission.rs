//! Validate saved Object update modules against the receiving content.

use super::ObjectSnapshot;
use crate::game_logic::GameLogic;
use crate::game_logic::native_lifecycle_definition::NativeLifecycleKind;
use crate::save_load::{SaveLoadError, SaveLoadResult};

pub(super) fn validate_receiving(object: &ObjectSnapshot, world: &GameLogic) -> SaveLoadResult<()> {
    let template = super::receiving_template::resolve(world, &object.template_name)?;
    if let Some(error) = template
        .as_deref()
        .and_then(|template| template.modules.native_lifecycle_error.as_ref())
    {
        return Err(corrupted(format!(
            "receiving lifecycle definitions invalid: {error}"
        )));
    }
    let definitions = template
        .as_deref()
        .and_then(|template| template.modules.native_lifecycle_definitions.as_deref());
    let behaviors = &object.lifecycle.behaviors;
    let lifetime = behaviors.lifetime_update.is_some();
    let height_die = behaviors.height_die.is_some();

    if let Some(runtime) = &object.lifecycle.native_lifecycle {
        if !runtime.validate() {
            return Err(corrupted("invalid module definition or runtime state"));
        }
        if definitions.is_some_and(|loaded| loaded != runtime.definitions.as_ref()) {
            return Err(corrupted(format!(
                "receiving definitions differ for {}",
                object.template_name
            )));
        }
        if lifetime || height_die {
            return Err(corrupted("native and singleton runtime conflict"));
        }
    } else if let Some(definitions) = definitions {
        // The live unbound Object path can still own a singleton update.
        let matching_singleton = matches!(
            (definitions, lifetime, height_die),
            ([definition], true, false) if matches!(&definition.kind, NativeLifecycleKind::Lifetime(_))
        ) || matches!(
            (definitions, lifetime, height_die),
            ([definition], false, true) if matches!(&definition.kind, NativeLifecycleKind::HeightDie(_))
        );
        if !matching_singleton {
            return Err(corrupted("object is missing its receiving lifecycle state"));
        }
    }

    Ok(())
}

fn corrupted(error: impl std::fmt::Display) -> SaveLoadError {
    SaveLoadError::Corrupted(format!("native lifecycle continuation: {error}"))
}

#[cfg(test)]
#[path = "native_lifecycle_admission_tests.rs"]
mod tests;
