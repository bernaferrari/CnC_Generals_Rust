use super::*;
use crate::display::image::{ensure_client_mapped_image, get_mapped_image_collection};
use crate::display::view::Point3;
use crate::drawable_info::DrawableInfo;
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
use generals_presentation::draw::ModelDrawState;
use gamelogic::object::registry::OBJECT_REGISTRY;
use parking_lot::Mutex;
use std::error::Error;
use std::sync::Arc;

/// Drawable.cpp:3113–3129 uses bar width for both percentage offsets.
fn group_label_origin(region: IRegion2D, info: &crate::draw_group_info::DrawGroupInfo) -> ICoord2D {
    let width = region.width() as f32;
    let dx = if info.using_pixel_offset_x { info.pixel_offset_x } else { (width * info.percent_offset_x) as i32 };
    let dy = if info.using_pixel_offset_y { info.pixel_offset_y } else { (width * info.percent_offset_y) as i32 };
    ICoord2D::new(region.lo.x + dx, region.lo.y + dy)
}

#[test]
fn group_label_origin_tracks_the_same_health_bar_across_zoom() {
    let mut info = crate::draw_group_info::DrawGroupInfo::default();
    info.percent_offset_x = -0.25;
    info.pixel_offset_y = -9;
    let region = |width| IRegion2D::new(ICoord2D::new(110, 50), ICoord2D::new(110 + width, 53));
    assert_eq!(group_label_origin(region(40), &info), ICoord2D::new(100, 41));
    assert_eq!(group_label_origin(region(80), &info), ICoord2D::new(90, 41));
    info.using_pixel_offset_y = false;
    info.percent_offset_y = 0.125;
    assert_eq!(group_label_origin(region(80), &info), ICoord2D::new(90, 60));
}

impl Drawable for BasicDrawable {
    fn get_id(&self) -> DrawableId {
        self.id
    }

    fn set_id(&mut self, id: DrawableId) {
        self.id = id;
        self.drawable_info.set_drawable_id(id.0);
    }

    fn get_object_id(&self) -> Option<u32> {
        self.object_id
    }

    fn set_object_id(&mut self, object_id: Option<u32>) {
        BasicDrawable::set_object_id(self, object_id);
    }

    fn get_template_name(&self) -> Option<&str> {
        self.template_name.as_deref()
    }

    fn set_template_name(&mut self, name: Option<String>) {
        self.template_name = name;
    }

    fn get_position(&self) -> Vector3 {
        self.pose.position
    }

    fn set_position(&mut self, position: Vector3) {
        self.pose.position = position;
    }

    fn get_transform(&self) -> Matrix4 {
        // Combine position, scale, and instance transform
        let translation = Matrix4::translation(self.pose.position);
        let scale = Matrix4::scale(self.pose.instance_scale);
        translation
            .mul(&self.pose.base_transform)
            .mul(&self.pose.instance_transform)
            .mul(&self.pose.recoil_visual)
            .mul(&scale)
    }

    fn set_base_transform(&mut self, transform: Matrix4) {
        self.pose.base_transform = transform;
    }
    fn get_instance_transform(&self) -> Matrix4 {
        self.pose.instance_transform
    }

    fn set_instance_transform(&mut self, transform: Matrix4) {
        self.pose.instance_transform = transform;
    }

    fn is_instance_identity(&self) -> bool {
        self.pose.instance_transform == Matrix4::identity()
    }

    fn get_instance_scale(&self) -> f32 {
        self.pose.instance_scale
    }

    fn set_instance_scale(&mut self, scale: f32) {
        self.pose.instance_scale = scale;
    }

    fn get_status(&self) -> DrawableStatus {
        self.status
    }

    fn set_status(&mut self, status: DrawableStatus) {
        self.status = status;
    }

    fn is_visible(&self) -> bool {
        self.visibility.visible
            && !self.visibility.hidden
            && !self.visibility.hidden_by_stealth
            && !matches!(self.opacity.stealth_look, StealthLook::Invisible)
    }

    fn set_visible(&mut self, visible: bool) {
        self.visibility.visible = visible;
    }

    fn set_fully_obscured_by_shroud(&mut self, fully_obscured: bool) {
        BasicDrawable::set_fully_obscured_by_shroud(self, fully_obscured);
    }

    fn fully_obscured_by_shroud(&self) -> Option<bool> {
        Some(BasicDrawable::fully_obscured_by_shroud(self))
    }

    fn scene_effectively_hidden(&self) -> Option<bool> {
        Some(BasicDrawable::is_scene_effectively_hidden(self))
    }

    fn apply_frozen_direct_shroud_status(
        &mut self,
        logic_frame: u32,
        raw_status: generals_sim::object::ObjectShroudStatus,
        effectively_dead: bool,
    ) -> Option<crate::drawable::ClientShroudVisibility> {
        Some(BasicDrawable::apply_frozen_direct_shroud_status(
            self,
            logic_frame,
            raw_status,
            effectively_dead,
        ))
    }

    fn evaluate_frozen_direct_scene_candidate(
        &mut self,
        logic_frame: u32,
        raw_status: generals_sim::object::ObjectShroudStatus,
        effectively_dead: bool,
    ) -> Option<crate::drawable::SceneShroudDecision> {
        Some(BasicDrawable::evaluate_frozen_direct_scene_candidate(
            self,
            logic_frame,
            raw_status,
            effectively_dead,
        ))
    }

    fn reset_volatile_shroud_state(&mut self) {
        BasicDrawable::reset_volatile_shroud_state(self);
    }

    fn is_selected(&self) -> bool {
        self.visibility.selected
    }

    fn set_selected(&mut self, selected: bool) {
        // C++ `friend_setSelected` / `friend_clearSelected`: flash only on
        // the rising edge. `onUnselected` is empty so the envelope decays.
        if !self.visibility.selectable {
            if self.visibility.selected {
                self.visibility.selected = false;
            }
            return;
        }
        if selected {
            if !self.visibility.selected {
                self.visibility.selected = true;
                self.flash_as_selected(None);
                if let Some(object_id) = self.object_id {
                    self.flash_contained_objects(object_id);
                }
            }
        } else if self.visibility.selected {
            self.visibility.selected = false;
        }
    }

    fn get_opacity(&self) -> f32 {
        // C++ `getEffectiveOpacity` = explicit * stealth. Detected stealth
        // does not invent a 0.3 first-pass scale; heat-vision is the second
        // material pass. Invisible is handled by `hidden_by_stealth`.
        self.get_effective_opacity()
    }

    fn set_opacity(&mut self, opacity: f32) {
        self.opacity.base = opacity.clamp(0.0, 1.0);
        self.opacity.explicit_opacity = self.opacity.base;
    }

    fn get_stealth_look(&self) -> StealthLook {
        self.opacity.stealth_look
    }

    fn set_stealth_look(&mut self, stealth_look: StealthLook) {
        self.apply_stealth_look(stealth_look);
    }

    fn draw_icon_ui(&mut self) {
        BasicDrawable::draw_icon_ui(self);
    }

    fn get_tint_color(&self) -> Vector3 {
        // C++ `getTintColor` returns only the status/EMP envelope.
        // Selection flash is a separate light add (`getSelectionColor`).
        self.tint_color_effect().unwrap_or(self.tint.color)
    }

    fn set_tint_color(&mut self, color: Vector3) {
        self.tint.color = color;
    }

    fn flash_color(&mut self, color: Vector3, duration_frames: u32) {
        self.color_flash_envelope(Some(color), duration_frames, 0, 0);
    }

    fn set_time_of_day(&self, time_of_day: TimeOfDay) -> Result<(), Box<dyn Error>> {
        // C++ Drawable::setTimeOfDay (`Drawable.cpp:4344-4354`).
        let code = match time_of_day {
            TimeOfDay::Morning => 1,
            TimeOfDay::Afternoon => 2,
            TimeOfDay::Evening => 3,
            TimeOfDay::Night => 4,
        };
        self.pending_time_of_day
            .store(code, std::sync::atomic::Ordering::Relaxed);
        Ok(())
    }

    fn update(&mut self, _delta_time: f32, logic_frame: u32) {
        // C++ Drawable::updateDrawable runs client updates before fade, decal,
        // flash, and tint so modules observe the pre-fade drawable.
        if let Some(object_id) = self.object_id {
            if let Some(obj_arc) = OBJECT_REGISTRY.get_object(object_id) {
                if let Ok(obj_guard) = obj_arc.read() {
                    for module_handle in obj_guard.client_update_modules() {
                        module_handle.with_module(|module| {
                            if let Some(client_update) = module.get_client_update_interface() {
                                let _ = client_update.client_update();
                            }
                        });
                    }
                }
            }
        }

        self.update_after_client_modules(logic_frame);
    }

    fn get_bounding_sphere(&self) -> (Vector3, f32) {
        (self.pose.position, 1.0) // Default 1.0 unit radius
    }

    fn receives_dynamic_lights(&self) -> bool {
        self.receives_dynamic_lights
    }

    fn set_receives_dynamic_lights(&mut self, receives: bool) {
        self.receives_dynamic_lights = receives;
    }

    fn get_terrain_decal_type(&self) -> TerrainDecalType {
        self.decal.kind
    }

    fn set_terrain_decal_type(&mut self, decal_type: TerrainDecalType) {
        self.set_terrain_decal(decal_type);
    }

    fn set_terrain_decal(&mut self, decal_type: TerrainDecalType) {
        BasicDrawable::set_terrain_decal(self, decal_type);
    }

    fn draw_ui_text(
        &self,
        draw_context: &mut crate::gui::window_draw_context::WindowDrawContext<'_>,
        info: &crate::draw_group_info::DrawGroupInfo,
        _view: &crate::display::view::View,
        group: Option<Option<u8>>,
        strings: &mut crate::gui::display_string::DisplayStringManager,
    ) -> Result<(), Box<dyn Error>> {
        let overlay = &self.overlay_data;
        if !overlay.queue_ui_text || self.visibility.fully_obscured_by_shroud {
            return Ok(());
        }
        // Reuse the health region projected by this frame's icon camera.
        // Reprojecting the object origin through the tactical view causes drift.
        let Some(region) = overlay.health_region else { return Ok(()) };
        let mut color = info.color_for_text;
        if info.use_player_color {
            if group.is_none() || dual_world_registry_unavailable() {
                if let Some((r, g, b)) = self.presentation.indicator_color {
                    color = u32::from_be_bytes([255, r as u8, g as u8, b as u8]);
                }
            } else if let Some(object) = self.object_id.and_then(|id| OBJECT_REGISTRY.get_object(id))
                && let Ok(object) = object.read()
                && let Some(player) = object.get_controlling_player()
                && let Ok(player) = player.read()
            {
                color = player.get_player_color().to_argb_u32();
            }
        }
        let mut draw = |handle: &crate::gui::display_string::DisplayStringHandle, origin: ICoord2D| {
            Self::draw_caption_string(
                handle, origin.x, origin.y, color, info.color_for_text_drop_shadow,
                &info.font_name, info.font_size, info.font_is_bold,
                info.drop_shadow_offset_x, info.drop_shadow_offset_y, draw_context,
            );
        };
        if let Some(number) = overlay.group_numeral
            && let Some(text) = strings.get_group_numeral_string(i32::from(number), info)
        {
            draw(&text, group_label_origin(region, info));
        }
        if overlay.show_formation
            && let Some(text) = strings.get_formation_letter_string(info)
        {
            // Drawable.cpp:3154 uses 1.3 times the projected half-width.
            let center_x = region.lo.x + (region.width() as f32 * 0.45).round() as i32;
            draw(&text, ICoord2D::new(
                center_x + (region.width() as f32 * 0.65) as i32 + 10,
                (region.lo.y + region.hi.y + 1) / 2,
            ));
        }
        Ok(())
    }

    fn set_current_frame(&mut self, frame: u32) {
        self.current_frame = frame;
    }

    fn is_expired(&self, logic_frame: u32) -> bool {
        self.expiration_frame
            .is_some_and(|frame| frame != 0 && logic_frame >= frame)
    }

    fn load_post_process_with_audio(
        &mut self,
        time_of_day: Option<crate::system::TimeOfDay>,
        locality: &game_engine::common::audio::AudioSubmissionLocality,
        audio: Option<(
            &mut game_engine::common::audio::AudioManager,
            &game_engine::common::audio::AudioInstance,
        )>,
        receiving_object_transform: Option<glam::Mat4>,
    ) -> Result<(), String> {
        BasicDrawable::load_post_process_with_audio(
            self,
            time_of_day,
            locality,
            audio,
            receiving_object_transform,
        )
    }
}

impl BasicDrawable {

    /// Receiving Thing/Drawable transform at reactToTransformChange, before
    /// Draw adds locomotor recoil and instance scale. Native direct admission
    /// already stores Y-up coordinates here; only storage layout changes at
    /// the renderer boundary.
    pub(crate) fn native_base_transform(&self) -> Matrix4 {
        Matrix4::translation(self.pose.position).mul(&self.pose.base_transform)
    }
}
