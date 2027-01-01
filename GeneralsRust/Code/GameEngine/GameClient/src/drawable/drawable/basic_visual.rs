use super::*;
use crate::display::image::{ensure_client_mapped_image, get_mapped_image_collection};
use crate::display::view::{Point3, with_tactical_view_ref};
use crate::drawable_info::DrawableInfo;
use crate::gui::display_string::get_display_string_manager;
use crate::gui::font::{FontDesc, get_font_library};
use crate::language_filter::get_language_filter;
use crate::system::TimeOfDay;
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::audio::audio_event_rts::AudioEventRts;
use game_engine::common::audio::dynamic_audio_event_info::DynamicAudioEventInfo;
use game_engine::common::audio::game_audio::get_global_audio_manager;
use game_engine::common::bit_flags::{
    ModelConditionBitFlags, ModelConditionFlags, create_model_condition_flags,
};
use game_engine::common::ini::{TimeOfDay as IniTimeOfDay, get_anim2d_collection, get_global_data};
use game_engine::common::system::game_common::WhichTurretType;
use generals_game_domain::primitives::{FormationID, INVALID_ID, ObjectID};
use generals_sim::weapon::WeaponSlotType;
use generals_presentation::draw::BoneOverrideState;
use gamelogic::helpers::TheGameClient;
use generals_presentation::draw::ModelDrawState;
use parking_lot::Mutex;
use std::error::Error;
use std::sync::Arc;

use game_engine::common::system::critical_section::{lock_or_recover, write_or_recover};

impl BasicDrawable {

    /// Set caption text displayed above this drawable.
    /// C++ Drawable::setCaptionText (Drawable.cpp:4293-4322):
    /// Creates a DisplayString, applies font, sets sanitized text.
    /// For Rust, we store the text directly; font/rendering is handled by overlay_data.
    pub fn set_caption_text(&mut self, text: &str) {
        if text.is_empty() {
            self.clear_caption_text();
            return;
        }
        let mut sanitized = text.to_string();
        write_or_recover(&get_language_filter()).filter_line(&mut sanitized);
        if self.caption_text.as_deref() != Some(sanitized.as_str()) {
            self.caption_text = Some(sanitized);
        }
    }

    /// Clear caption text.
    /// C++ Drawable::clearCaptionText (Drawable.cpp:4325-4330):
    /// Frees the DisplayString and sets pointer to NULL.
    pub fn clear_caption_text(&mut self) {
        self.caption_text = None;
    }

    pub fn is_effectively_hidden(&self) -> bool {
        self.visibility.hidden || !self.visibility.visible || self.visibility.hidden_by_stealth
    }

    /// Exact C++ `Drawable::isDrawableEffectivelyHidden` predicate used by
    /// `RTS3DScene::renderOneObject`.
    ///
    /// Keep this distinct from [`Self::is_effectively_hidden`].  Rust's
    /// presentation `visible` flag is a broader local/UI concern, whereas
    /// the source scene branch checks only `m_hidden || m_hiddenByStealth`
    /// before deciding whether it may refresh `m_shroudClearFrame`.
    pub(crate) fn is_scene_effectively_hidden(&self) -> bool {
        self.visibility.hidden || self.visibility.hidden_by_stealth
    }

    pub fn set_drawable_hidden(&mut self, hidden: bool) {
        if self.visibility.hidden == hidden {
            return;
        }
        self.visibility.hidden = hidden;
        self.update_hidden_status();
    }

    pub fn set_selectable(&mut self, selectable: bool) {
        self.visibility.selectable = selectable;
        if !selectable {
            self.visibility.selected = false;
        }
    }

    pub fn is_selectable(&self) -> bool {
        self.visibility.selectable
    }

    pub fn tint_color_effect(&self) -> Option<Vector3> {
        self.tint.envelope
            .as_ref()
            .filter(|env| env.is_effective)
            .map(|env| env.color())
    }

    pub fn selection_color_effect(&self) -> Option<Vector3> {
        self.tint.selection_flash_envelope
            .as_ref()
            .filter(|env| env.is_effective)
            .map(|env| env.color())
    }

    pub(super) fn update_tint_status(&mut self) {
        if self.tint.previous_status == self.tint.status {
            return;
        }

        if self.test_tint_status(TintStatus::DISABLED) {
            if self.tint.envelope.is_none() {
                self.tint.envelope = Some(TintEnvelope::new());
            }
            if let Some(ref mut envelope) = self.tint.envelope {
                envelope.play(DARK_GRAY_DISABLED_COLOR, 30, 30, SUSTAIN_INDEFINITELY);
            }
        } else if self.test_tint_status(TintStatus::GAINING_SUBDUAL_DAMAGE) {
            if self.tint.envelope.is_none() {
                self.tint.envelope = Some(TintEnvelope::new());
            }
            if let Some(ref mut envelope) = self.tint.envelope {
                envelope.play(SUBDUAL_DAMAGE_COLOR, 150, 150, SUSTAIN_INDEFINITELY);
            }
        } else if self.test_tint_status(TintStatus::FRENZY) {
            if self.tint.envelope.is_none() {
                self.tint.envelope = Some(TintEnvelope::new());
            }
            let frenzy = if self.is_object_kind_of(generals_sim::kind_of::classic::KindOf::Infantry) {
                FRENZY_COLOR_INFANTRY
            } else {
                FRENZY_COLOR
            };
            if let Some(ref mut envelope) = self.tint.envelope {
                envelope.play(frenzy, 30, 30, SUSTAIN_INDEFINITELY);
            }
        } else {
            if self.tint.envelope.is_none() {
                self.tint.envelope = Some(TintEnvelope::new());
            }
            if let Some(ref mut envelope) = self.tint.envelope {
                envelope.release();
            }
        }

        self.tint.previous_status = self.tint.status;
    }

    /// Compute render condition flags from drawable state.
    /// Maps drawable visual state to RenderBridge condition flags.
    pub(super) fn compute_render_condition_flags(
        &self,
    ) -> crate::render_bridge::RenderConditionFlags {
        use crate::render_bridge::RenderConditionFlags;
        let mut flags = RenderConditionFlags::empty();

        if self
            .model.model_condition_flags
            .test(ModelConditionFlags::DAMAGED)
        {
            flags |= RenderConditionFlags::DAMAGED;
        }
        if self
            .model.model_condition_flags
            .test(ModelConditionFlags::REALLYDAMAGED)
        {
            flags |= RenderConditionFlags::REALLY_DAMAGED;
        }
        if self.model.model_condition_flags.test(ModelConditionFlags::RUBBLE) {
            flags |= RenderConditionFlags::RUBBLE;
        }
        if self.model.model_condition_flags.test(ModelConditionFlags::NIGHT) {
            flags |= RenderConditionFlags::NIGHT;
        }
        if self.model.model_condition_flags.test(ModelConditionFlags::SNOW) {
            flags |= RenderConditionFlags::SNOW;
        }
        if self
            .model.model_condition_flags
            .test(ModelConditionFlags::AWAITING_CONSTRUCTION)
        {
            flags |= RenderConditionFlags::AWAITING_CONSTRUCTION;
        }
        if self
            .model.model_condition_flags
            .test(ModelConditionFlags::PARTIALLY_CONSTRUCTED)
        {
            flags |= RenderConditionFlags::PARTIALLY_CONSTRUCTED;
        }
        if self
            .model.model_condition_flags
            .test(ModelConditionFlags::ACTIVELY_BEING_CONSTRUCTED)
        {
            flags |= RenderConditionFlags::ACTIVELY_CONSTRUCTED;
        }
        if self.model.model_condition_flags.test(ModelConditionFlags::AFLAME) {
            flags |= RenderConditionFlags::AFLAME;
        }
        if self
            .model.model_condition_flags
            .test(ModelConditionFlags::SMOLDERING)
        {
            flags |= RenderConditionFlags::SMOLDERING;
        }
        if self
            .model.model_condition_flags
            .test(ModelConditionFlags::TOPPLED)
        {
            flags |= RenderConditionFlags::TOPPLED;
        }
        if self
            .model.model_condition_flags
            .test(ModelConditionFlags::FLOODED)
        {
            flags |= RenderConditionFlags::FLOODED;
        }
        if self
            .model.model_condition_flags
            .test(ModelConditionFlags::DISGUISED)
        {
            flags |= RenderConditionFlags::DISGUISED;
        }

        if self.visibility.selected {
            flags |= RenderConditionFlags::SELECTED;
        }

        if matches!(self.opacity.stealth_look, StealthLook::DisguisedEnemy) {
            flags |= RenderConditionFlags::DISGUISED;
        }

        flags
    }

    pub(super) fn render_condition_flags_from_bits(
        condition_bits: u128,
    ) -> crate::render_bridge::RenderConditionFlags {
        use crate::render_bridge::RenderConditionFlags as Render;
        use game_engine::common::model_condition::ModelConditionFlags as Model;

        // ModelDrawState transports the original ModelConditionType bitset.
        // RenderConditionFlags is a compact renderer vocabulary, not its wire layout.
        let conditions = Model::from_bits_retain(condition_bits);
        let mut flags = Render::empty();
        for (model, render) in [
            (Model::DAMAGED, Render::DAMAGED),
            (Model::REALLYDAMAGED, Render::REALLY_DAMAGED),
            (Model::RUBBLE, Render::RUBBLE),
            (Model::MOVING, Render::MOVING),
            (Model::FIRING_A, Render::FIRING_PRIMARY),
            (Model::FIRING_B, Render::FIRING_SECONDARY),
            (Model::NIGHT, Render::NIGHT),
            (Model::SNOW, Render::SNOW),
            (
                Model::ACTIVELY_BEING_CONSTRUCTED,
                Render::ACTIVELY_CONSTRUCTED,
            ),
            (Model::PARTIALLY_CONSTRUCTED, Render::PARTIALLY_CONSTRUCTED),
            (Model::AWAITING_CONSTRUCTION, Render::AWAITING_CONSTRUCTION),
            (Model::CONSTRUCTION_COMPLETE, Render::CONSTRUCTION_COMPLETE),
            (Model::DOOR_1_OPENING, Render::DOOR_1_OPENING),
            (Model::DOOR_1_CLOSING, Render::DOOR_1_CLOSING),
            (Model::DOOR_2_OPENING, Render::DOOR_2_OPENING),
            (Model::DOOR_2_CLOSING, Render::DOOR_2_CLOSING),
            (Model::DISGUISED, Render::DISGUISED),
            (Model::TOPPLED, Render::TOPPLED),
            (Model::FLOODED, Render::FLOODED),
            (Model::AFLAME, Render::AFLAME),
            (Model::SMOLDERING, Render::SMOLDERING),
        ] {
            if conditions.contains(model) {
                flags |= render;
            }
        }
        // Selection is supplied separately by the receiving presentation owner.
        flags
    }

    pub(super) fn animation_mode_from_model_draw(
        mode: i32,
    ) -> Option<ww3d_core::animation::AnimationMode> {
        match mode {
            0 => Some(ww3d_core::animation::AnimationMode::Manual),
            1 => Some(ww3d_core::animation::AnimationMode::Loop),
            2 => Some(ww3d_core::animation::AnimationMode::Once),
            3 => Some(ww3d_core::animation::AnimationMode::LoopPingPong),
            4 => Some(ww3d_core::animation::AnimationMode::LoopBackward),
            5 => Some(ww3d_core::animation::AnimationMode::OnceBackward),
            _ => None,
        }
    }

    pub(super) fn bone_override_from_model_draw(
        override_state: &BoneOverrideState,
    ) -> crate::render_bridge::BoneOverride {
        crate::render_bridge::BoneOverride {
            bone_index: override_state.bone_index,
            bone_name: None,
            transform: override_state.transform,
        }
    }

    pub(super) fn render_state_from_flags(
        flags: crate::render_bridge::RenderConditionFlags,
        opacity: f32,
        tint: Vector3,
        selected: bool,
    ) -> crate::render_bridge::RenderStateOverrides {
        let mut state = crate::render_bridge::RenderStateOverrides::from_condition_flags(flags);
        state.opacity = state.opacity.min(opacity);
        // C++ adds getTintColor()/getSelectionColor() to lights; negative
        // channels darken (disabled gray, subdual blue, frenzy red/cyan).
        state.emissive_tint = [
            state.emissive_tint[0] + tint.x,
            state.emissive_tint[1] + tint.y,
            state.emissive_tint[2] + tint.z,
        ];
        state.selected |= selected;
        state
    }

    /// Ordered W3D output belongs to the gameplay Object association, not the
    /// client DrawableID.  The two IDs are allocated by separate C++ systems
    /// and routinely differ.
    #[cfg(test)]
    pub(super) fn model_draw_states(&self) -> Vec<ModelDrawState> {
        self.model_draw_states_via(None)
    }

    pub(super) fn model_draw_states_via(
        &self,
        port: Option<&dyn generals_presentation::client_ports::ClientDrawableVisualPort>,
    ) -> Vec<ModelDrawState> {
        let Some(object_id) = self.object_id else {
            return Vec::new();
        };
        if let Some(port) = port {
            return port.object_model_draws(object_id);
        }
        TheGameClient::get()
            .map(|client| client.object_model_draws(object_id))
            .unwrap_or_default()
    }

    pub(super) fn draw_caption_string(
        text_handle: &crate::gui::display_string::DisplayStringHandle,
        x: i32,
        y: i32,
        color: u32,
        drop_color: u32,
        font_name: &str,
        font_size: i32,
        font_is_bold: bool,
        drop_shadow_offset_x: i32,
        drop_shadow_offset_y: i32,
        draw_context: &mut crate::gui::window_draw_context::WindowDrawContext<'_>,
    ) {
        let mut text = text_handle.borrow_mut();
        let font_desc = FontDesc::new(font_name, font_size, font_is_bold);
        if let Ok(font) = lock_or_recover(&get_font_library()).get_font(&font_desc) {
            text.set_font(font);
        }
        text.draw_with_drop(
            x,
            y,
            color,
            drop_color,
            drop_shadow_offset_x,
            drop_shadow_offset_y,
            draw_context,
        );
    }
}

#[cfg(test)]
mod model_draw_condition_mapping_tests {
    use super::BasicDrawable;
    use crate::render_bridge::RenderConditionFlags as Render;
    use game_engine::common::model_condition::ModelConditionFlags as Model;

    #[test]
    fn original_model_bits_map_by_meaning_not_integer_layout() {
        crate::test_support::ensure_ambient_host();
        let cases = [
            (Model::DAMAGED, Render::DAMAGED),
            (Model::REALLYDAMAGED, Render::REALLY_DAMAGED),
            (Model::RUBBLE, Render::RUBBLE),
            (Model::MOVING, Render::MOVING),
            (Model::FIRING_A, Render::FIRING_PRIMARY),
            (Model::FIRING_B, Render::FIRING_SECONDARY),
            (Model::NIGHT, Render::NIGHT),
            (Model::SNOW, Render::SNOW),
            (
                Model::ACTIVELY_BEING_CONSTRUCTED,
                Render::ACTIVELY_CONSTRUCTED,
            ),
            (Model::PARTIALLY_CONSTRUCTED, Render::PARTIALLY_CONSTRUCTED),
            (Model::AWAITING_CONSTRUCTION, Render::AWAITING_CONSTRUCTION),
            (Model::CONSTRUCTION_COMPLETE, Render::CONSTRUCTION_COMPLETE),
            (Model::DOOR_1_OPENING, Render::DOOR_1_OPENING),
            (Model::DOOR_1_CLOSING, Render::DOOR_1_CLOSING),
            (Model::DOOR_2_OPENING, Render::DOOR_2_OPENING),
            (Model::DOOR_2_CLOSING, Render::DOOR_2_CLOSING),
            (Model::DISGUISED, Render::DISGUISED),
            (Model::TOPPLED, Render::TOPPLED),
            (Model::FLOODED, Render::FLOODED),
            (Model::AFLAME, Render::AFLAME),
            (Model::SMOLDERING, Render::SMOLDERING),
        ];
        let mut input = Model::empty();
        let mut expected = Render::empty();
        for (model, render) in cases {
            assert_eq!(
                BasicDrawable::render_condition_flags_from_bits(model.bits()),
                render
            );
            input |= model;
            expected |= render;
        }
        assert_eq!(
            BasicDrawable::render_condition_flags_from_bits(input.bits()),
            expected
        );
    }

    #[test]
    fn unrelated_model_conditions_never_become_selected_or_damage() {
        crate::test_support::ensure_ambient_host();
        let input = Model::FRONTCRUSHED
            | Model::BACKCRUSHED
            | Model::WEAPONSET_VETERAN
            | Model::PREATTACK_A
            | Model::FIRING_C;
        assert_eq!(
            BasicDrawable::render_condition_flags_from_bits(input.bits()),
            Render::empty()
        );
        assert_eq!(
            BasicDrawable::render_condition_flags_from_bits(0),
            Render::empty()
        );
        assert_eq!(
            BasicDrawable::render_condition_flags_from_bits(1u128 << 127),
            Render::empty()
        );
    }
}
