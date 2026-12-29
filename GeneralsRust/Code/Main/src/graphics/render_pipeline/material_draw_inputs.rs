//! Completed Drawable second-material values, frozen once per render handoff.
//! The renderer never advances this residual or infers it from stealth flags.

use super::*;
use crate::presentation_frame::{PresentationFrame, UnitRenderInput};
use game_client::core::game_client::PresentationDirectDrawableBindingKey;
use std::sync::Weak;

struct CompletedMaterialDraw {
    opacity: f32,
    scene_effectively_hidden: bool,
    fully_obscured: bool,
}

pub(super) struct FrozenMaterialDrawFrame {
    frame: Weak<PresentationFrame>,
    values: game_engine::common::fast_hash::FxHashMap<
        PresentationDirectDrawableBindingKey,
        CompletedMaterialDraw,
    >,
}

impl FrozenMaterialDrawFrame {
    pub(super) fn capture(
        frame: &Arc<PresentationFrame>,
        client: &game_client::core::GameClient,
        host_epoch: u64,
    ) -> (Self, Vec<FrozenDirectDrawableShroudState>) {
        let mut shroud = Vec::with_capacity(frame.poses.direct_host_drawables.len());
        let mut values = game_engine::common::fast_hash::FxHashMap::default();
        for direct in &frame.poses.direct_host_drawables {
            // A Drawable can outlive gameplay death. Only its binding and
            // residency can establish which generation owns these values.
            if !direct.resident
                || direct
                    .object
                    .vision.drawable_shroud
                    .direct_game_client_status()
                    .is_none()
            {
                continue;
            }
            let Some((state, opacity)) =
                client.presentation_direct_draw_sample(host_epoch, direct.object.id.0)
            else {
                continue;
            };
            let key = state.binding_key;
            shroud.push(FrozenDirectDrawableShroudState {
                host_epoch: key.host_epoch,
                object_id: direct.object.id,
                drawable_id: key.drawable_id.0,
                binding_generation: key.binding_generation,
                scene_effectively_hidden: state.scene_effectively_hidden,
                fully_obscured: state.fully_obscured,
            });
            // The ordinary material is already the default on every fresh input.
            if let Some(opacity) = opacity.filter(|value| *value != 0.) {
                values.insert(
                    key,
                    CompletedMaterialDraw {
                        opacity,
                        scene_effectively_hidden: state.scene_effectively_hidden,
                        fully_obscured: state.fully_obscured,
                    },
                );
            }
        }
        (
            Self {
                frame: Arc::downgrade(frame),
                values,
            },
            shroud,
        )
    }

    pub(super) fn apply_to_inputs(
        &self,
        frame: &Arc<PresentationFrame>,
        shroud: &HashMap<ObjectID, FrozenDirectDrawableShroudState>,
        inputs: &mut [UnitRenderInput],
    ) {
        let matching_frame = !self.values.is_empty() && self.frame.ptr_eq(&Arc::downgrade(frame));
        for input in inputs {
            // Missing/replaced bindings never inherit another owner's value.
            input.second_material_pass_opacity = 0.0;
            if !matching_frame || !input.drawable_shroud.lifetime.is_direct_host_object() {
                continue;
            }
            let Some(state) = shroud.get(&input.id) else {
                continue;
            };
            let key = PresentationDirectDrawableBindingKey {
                host_epoch: state.host_epoch,
                object_id: state.object_id.0,
                drawable_id: game_client::core::DrawableId(state.drawable_id),
                binding_generation: state.binding_generation,
            };
            if let Some(completed) = self.values.get(&key) {
                if completed.scene_effectively_hidden == state.scene_effectively_hidden
                    && completed.fully_obscured == state.fully_obscured
                {
                    input.second_material_pass_opacity = completed.opacity;
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "material_draw_inputs_tests.rs"]
mod tests;
