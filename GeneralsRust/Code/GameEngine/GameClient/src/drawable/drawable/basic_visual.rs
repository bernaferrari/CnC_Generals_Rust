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
