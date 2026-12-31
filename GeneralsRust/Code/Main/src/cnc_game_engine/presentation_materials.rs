//! Admission of logic-origin material writes into their receiving Drawable.
//! Both the worker and synchronous host resolve the same material observations.
use super::tick_meta::SimFeedback;
use crate::game_logic::{GameLogic, ObjectId};
use crate::presentation_frame::PresentationFrame;
use game_client::core::GameClient;
use game_client::core::game_client::NativeMaterialObservation;
use game_client::drawable::drawable::StealthLook;

/// Pure simulation-side snapshot of the object fields needed to drive
/// receiving `Drawable` material state without borrowing `GameLogic`.
#[derive(Debug, Clone)]
pub(super) struct PreResolvedMaterialObservation {
    pub object_id: u32,
    pub effectively_dead: bool,
    pub frenzy: bool,
    pub look: StealthLook,
    pub is_disguised: bool,
    pub is_mine: bool,
    pub friendly_opacity: f32,
    pub pending_opacity: Option<f32>,
}

pub(super) type MaterialBatch = Result<Vec<PreResolvedMaterialObservation>, String>;

/// Capture material observations from `GameLogic` on the simulation side.
pub(super) fn capture_from_logic(
    logic: &GameLogic,
    frame: &PresentationFrame,
) -> MaterialBatch {
    frame.check_live_owner(logic)?;
    // C++ destroys an Object's Drawable the moment the Object is destroyed
    // (GameLogic::sendObjectDestroyed -> GameClient::destroyDrawable,
    // GameLogic.cpp:4134-4151 / GameClient.cpp:799-805 remove it from
    // m_drawableList), so a later client draw only ever walks drawables whose
    // owner is alive. A completed frame may predate this logic step (the shell
    // map steps logic between renders); an entry whose owner has since been
    // destroyed has no Drawable to receive materials and is skipped.
    frame
        .poses.direct_host_drawables
        .iter()
        .filter(|direct| direct.resident)
        .filter_map(|direct| {
            let object = logic.host_object(direct.object.id)?;
            Some((direct, object))
        })
        .map(|(direct, object)| {
            let frozen = &direct.object;
            let (_, effectively_dead) = frozen
                .vision.drawable_shroud
                .direct_game_client_status()
                .ok_or_else(|| {
                    format!(
                        "resident material object {} lacks direct shroud facts",
                        frozen.id.0
                    )
                })?;
            let look = match object.display.appearance.camo_stealth_look {
                1 => StealthLook::VisibleFriendly,
                2 => StealthLook::DisguisedEnemy,
                3 => StealthLook::VisibleDetected,
                4 => StealthLook::VisibleFriendlyDetected,
                5 => StealthLook::Invisible,
                _ => StealthLook::None,
            };
            Ok(PreResolvedMaterialObservation {
                object_id: frozen.id.0,
                effectively_dead,
                frenzy: object.display.appearance.drawable_tint_status & 0x10 != 0,
                look,
                is_disguised: object.status.disguised
                    || object.sensors.disguise.shown_template.is_some()
                    || object.sensors.disguise.pending_template.is_some(),
                is_mine: object.is_kind_of(crate::game_logic::KindOf::Mine),
                friendly_opacity: object.display.appearance.camo_friendly_opacity,
                pending_opacity: object.pending_second_material_pass(),
            })
        })
        .collect()
}

/// Bind pre-resolved observations to current `GameClient` Drawable keys,
/// prepare client material state, and return opacity acknowledgments to queue
/// back to the simulation owner.
pub(super) fn apply_to_client(
    pre_resolved: Vec<PreResolvedMaterialObservation>,
    client: &mut GameClient,
    host_epoch: u64,
) -> Result<(Vec<NativeMaterialObservation>, Vec<SimFeedback>), String> {
    let observations = pre_resolved
        .into_iter()
        .map(|pre| {
            let binding_key = client
                .presentation_direct_drawable_state(host_epoch, pre.object_id)
                .ok_or_else(|| {
                    format!(
                        "resident material object {} lacks its current Drawable binding",
                        pre.object_id
                    )
                })?
                .binding_key;
            Ok(NativeMaterialObservation {
                binding_key,
                effectively_dead: pre.effectively_dead,
                frenzy: pre.frenzy,
                look: pre.look,
                is_disguised: pre.is_disguised,
                is_mine: pre.is_mine,
                friendly_opacity: pre.friendly_opacity,
                pending_opacity: pre.pending_opacity,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    client
        .prepare_presentation_materials(&observations)
        .map_err(|error| error.to_string())?;
    let acks = observations
        .iter()
        .filter_map(|observation| {
            observation.pending_opacity.map(|expected| {
                SimFeedback::AckSecondMaterialPass {
                    object_id: ObjectId(observation.binding_key.object_id),
                    expected,
                }
            })
        })
        .collect();
    Ok((observations, acks))
}

#[cfg(test)]
fn prepare(
    logic: &mut GameLogic,
    frame: Option<&PresentationFrame>,
    client: &mut GameClient,
    host_epoch: u64,
) -> Result<Vec<NativeMaterialObservation>, String> {
    let Some(frame) = frame else {
        return Ok(Vec::new());
    };
    let pre_resolved = capture_from_logic(logic, frame)?;
    let (observations, acks) = apply_to_client(pre_resolved, client, host_epoch)?;
    for ack in acks {
        if let SimFeedback::AckSecondMaterialPass {
            object_id,
            expected,
        } = ack
            && let Some(object) = logic.host_object_mut(object_id)
        {
            object.acknowledge_second_material_pass(expected);
        }
    }
    Ok(observations)
}

#[cfg(test)]
#[path = "presentation_materials_tests.rs"]
mod tests;
