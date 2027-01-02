use super::*;

use crate::gui::font::{FontDesc, get_font_library};
use crate::language_filter::get_language_filter;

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

}
