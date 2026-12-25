////////////////////////////////////////////////////////////////////////////////
//                                                                            //
//  (c) 2001-2003 Electronic Arts Inc.                                       //
//                                                                            //
////////////////////////////////////////////////////////////////////////////////

//! Frozen presentation model and Draw-module selection helpers.

use super::AssetManager;
use crate::assets::ini_parser::{AuthoredConditionModelSelection, AuthoredDrawModel};
use std::collections::HashMap;
use std::sync::Mutex;

/// Resolve all source-authored W3D Draw modules for a frozen presentation
/// object. The returned vector is intentionally not deduplicated: two C++
/// Draw modules may use the same basename but own separate animation state.
///
/// A fallback list is permitted only when no active catalogue can find a
/// selectable Draw-state table for the exact Object identity. If the catalogue
/// reports source state but no safely selected model, this returns an empty
/// vector rather than borrowing a pristine or suffix-derived mesh.
pub fn resolve_presentation_draw_models_for_conditions(
    asset_manager: Option<&Mutex<AssetManager>>,
    object_name: &str,
    fallback_draw_models: &[AuthoredDrawModel],
    condition_bits: u128,
) -> Vec<AuthoredDrawModel> {
    let fallback = || {
        fallback_draw_models
            .iter()
            .filter(|model| !model.model_key.trim().is_empty())
            .cloned()
            .collect()
    };

    select_presentation_draw_models_for_conditions(asset_manager, object_name, condition_bits)
        .unwrap_or_else(fallback)
}

/// A missing selection permits fallback. A poisoned catalogue suppresses Draw
/// modules because a fallback could substitute pristine art for a damaged state.
pub(crate) fn select_presentation_draw_models_for_conditions(
    asset_manager: Option<&Mutex<AssetManager>>,
    object_name: &str,
    condition_bits: u128,
) -> Option<Vec<AuthoredDrawModel>> {
    match asset_manager?.lock() {
        Ok(asset_manager) => {
            asset_manager.select_draw_models_for_object_conditions(object_name, condition_bits)
        }
        Err(_) => Some(Vec::new()),
    }
}

/// Apply C++ `setModelState` TransitionState playback to already-selected dest
/// models for one live object. Missing catalogue identity leaves dest as-is.
pub(crate) fn apply_live_draw_transition_playback_for_object(
    asset_manager: Option<&Mutex<AssetManager>>,
    playback_by_module: &mut HashMap<
        crate::assets::LiveDrawPlaybackKey,
        crate::assets::LiveDrawPlayback,
    >,
    identity: &crate::assets::LiveDrawPlaybackIdentity,
    object_name: &str,
    dest_models: Vec<AuthoredDrawModel>,
) -> Vec<AuthoredDrawModel> {
    let Some(asset_manager) = asset_manager else {
        return dest_models;
    };
    let Ok(asset_manager) = asset_manager.lock() else {
        return dest_models;
    };
    let Some(definition) = asset_manager.resolve_object_definition(object_name, None) else {
        return dest_models;
    };
    definition.apply_live_draw_transition_playback(playback_by_module, identity, dest_models)
}
