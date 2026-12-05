use super::*;
use crate::display::image::{ensure_client_mapped_image, get_mapped_image_collection};
use crate::display::view::{Point3, with_tactical_view_ref};
use crate::drawable::ClientShroudVisibility;
use crate::drawable_info::DrawableInfo;
use crate::gui::display_string::get_display_string_manager;
use crate::gui::font::{FontDesc, get_font_library};
use crate::language_filter::get_language_filter;
use crate::system::TimeOfDay;
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::audio::audio_event_rts::{
    AudioEventInfo, AudioEventRts, AudioPriority, ST_GLOBAL,
};
use game_engine::common::audio::dynamic_audio_event_info::DynamicAudioEventInfo;
use game_engine::common::audio::game_audio::get_global_audio_manager;
use game_engine::common::bit_flags::{
    ModelConditionBitFlags, ModelConditionFlags,
};
use game_engine::common::ini::{TimeOfDay as IniTimeOfDay, get_anim2d_collection, get_global_data};
use game_engine::common::system::game_common::WhichTurretType;
use game_engine::common::system::{Snapshotable, Xfer, XferMode, XferVersion};
use generals_game_domain::primitives::{FormationID, INVALID_ID, ObjectID};
use generals_sim::weapon::WeaponSlotType;
use generals_sim::object::ObjectShroudStatus;
use generals_presentation::draw::BoneOverrideState;
use gamelogic::helpers::TheGameClient;
use generals_presentation::draw::ModelDrawState;
use gamelogic::object::registry::OBJECT_REGISTRY;
use gamelogic::player::{NO_HOTKEY_SQUAD, NUM_HOTKEY_SQUADS, Player};
use parking_lot::Mutex;
use std::error::Error;
use std::sync::Arc;

/// C++ `Drawable::startAmbientSound` compares its Z-up world position with
/// `TheAudio`'s listener before asking the mixer to start a local sound.
pub(super) fn ambient_sound_is_in_range(
    info: &AudioEventInfo,
    drawable_position: Vector3,
    listener: &game_engine::common::audio::Coord3D,
) -> bool {
    if (info.type_field & ST_GLOBAL) != 0 || info.priority == AudioPriority::Critical {
        return true;
    }
    // Presentation drawables are Y-up; C++ audio Coord3D uses Z for height.
    let dx = drawable_position.x - listener.x;
    let dy = drawable_position.z - listener.y;
    let dz = drawable_position.y - listener.z;
    dx * dx + dy * dy + dz * dz < info.max_distance * info.max_distance
}

impl BasicDrawable {
    /// Get mutable reference to icon info, creating if necessary
    pub fn get_icon_info_mut(&mut self) -> &mut IconInfo {
        if self.icon_info.is_none() {
            self.icon_info = Some(IconInfo::new());
        }
        self.icon_info.as_mut().unwrap()
    }

    /// Get reference to icon info if it exists
    pub fn get_icon_info(&self) -> Option<&IconInfo> {
        self.icon_info.as_ref()
    }

    /// Get mutable reference to locomotor info, creating if necessary
    pub fn get_loco_info_mut(&mut self) -> &mut LocoInfo {
        if self.loco_info.is_none() {
            self.loco_info = Some(LocoInfo::default());
        }
        self.publish_wheel_info_to_logic();
        self.loco_info.as_mut().unwrap()
    }

    /// Get reference to locomotor info if it exists
    pub fn get_loco_info(&self) -> Option<&LocoInfo> {
        self.loco_info.as_ref()
    }

    /// C++ `Drawable::getWheelInfo` — `TWheelInfo` when loco info exists.
    pub fn get_wheel_info(&self) -> Option<&WheelInfo> {
        self.loco_info.as_ref().map(|loco| &loco.wheel_info)
    }

    pub fn publish_wheel_info_to_logic(&self) {
        let Some(object_id) = self.object_id else {
            return;
        };
        let Some(wheel) = self.get_wheel_info() else {
            return;
        };
        if let Some(client) = gamelogic::helpers::TheGameClient::get() {
            client.set_object_wheel_info(
                object_id,
                generals_presentation::draw::DrawWheelInfo {
                    front_left_height_offset: wheel.front_left_height_offset,
                    front_right_height_offset: wheel.front_right_height_offset,
                    rear_left_height_offset: wheel.rear_left_height_offset,
                    rear_right_height_offset: wheel.rear_right_height_offset,
                    wheel_angle: wheel.wheel_angle,
                    frames_airborne: wheel.frames_airborne,
                },
            );
        }
    }

    /// C++ `Drawable::stopAmbientSound`.
    pub fn stop_ambient_sound(&mut self) {
        if let Some(event) = self.ambient_sound_event.take() {
            if let Some(audio) = get_global_audio_manager() {
                if let Ok(mut manager) = audio.lock() {
                    manager.remove_audio_event(event.get_playing_handle());
                }
            }
        }
    }

    /// C++ `Drawable::startAmbientSound(onlyIfPermanent)` (`Drawable.cpp:4528-4542`).
    pub fn start_ambient_sound(&mut self, only_if_permanent: bool) {
        if !self.ambient_sound_enabled || !self.ambient_sound_enabled_from_script {
            return;
        }
        self.stop_ambient_sound();
        let dt = self.current_body_damage_type();
        let tod = self.current_time_of_day();
        self.start_ambient_sound_for_state(dt, tod, only_if_permanent);
    }

    /// Transitional mixer adapter with the receiving session TOD explicit.
    /// Preserves the existing service/playing-handle behavior; discovers no TOD.
    pub(crate) fn start_ambient_sound_at(&mut self, only_if_permanent: bool, tod: TimeOfDay) {
        if !self.ambient_sound_enabled || !self.ambient_sound_enabled_from_script {
            return;
        }
        self.stop_ambient_sound();
        let state = self.current_body_damage_type();
        self.start_ambient_sound_for_state(state, tod, only_if_permanent);
    }

    /// Receiving-owner counterpart to `start_ambient_sound_at`. Preserve its
    /// enable checks, stop-before-state-selection order, and current damage state.
    pub(crate) fn start_ambient_sound_current_state_with_audio(
        &mut self,
        only_if_permanent: bool,
        tod: TimeOfDay,
        audio: &mut game_engine::common::audio::AudioManager,
        instance: &game_engine::common::audio::AudioInstance,
        locality: &game_engine::common::audio::AudioSubmissionLocality,
    ) -> Result<(), String> {
        if !self.ambient_sound_enabled || !self.ambient_sound_enabled_from_script {
            return Ok(());
        }
        self.stop_ambient_sound_with_audio(audio);
        let state = self.current_body_damage_type();
        self.start_ambient_sound_for_state_with_audio(
            state,
            tod,
            only_if_permanent,
            audio,
            instance,
            locality,
        )
    }

    pub(crate) fn on_level_start_at(&mut self, tod: TimeOfDay) {
        if self.receiving_template.is_some() {
            self.admit_receiving_time_of_day(Some(tod));
        }
        if self.ambient_sound_enabled
            && self.ambient_sound_enabled_from_script
            && (self.ambient_sound_event.is_none()
                || self.ambient_sound_event.as_ref().is_some_and(|event| {
                    !event.get_event_name().is_empty() && !event.is_currently_playing()
                }))
        {
            self.start_ambient_sound_at(false, tod);
        }
    }

    /// Start this drawable using its receiving application's audio service.
    pub(crate) fn on_level_start_with_audio_at(
        &mut self,
        tod: TimeOfDay,
        audio: Option<(
            &mut game_engine::common::audio::AudioManager,
            &game_engine::common::audio::AudioInstance,
        )>,
        locality: &game_engine::common::audio::AudioSubmissionLocality,
    ) -> Result<(), String> {
        if self.receiving_template.is_none() {
            return Ok(());
        }
        self.admit_receiving_time_of_day(Some(tod));
        let needs_start = self.ambient_sound_event.as_ref().is_none_or(|event| {
            !event.get_event_name().is_empty()
                && !audio
                    .as_ref()
                    .is_some_and(|(device, _)| device.is_currently_playing(event.get_playing_handle()))
        });
        if self.ambient_sound_enabled && self.ambient_sound_enabled_from_script && needs_start {
            if let Some((audio, instance)) = audio {
                self.start_ambient_sound_current_state_with_audio(
                    false, tod, audio, instance, locality,
                )?;
            }
        }
        Ok(())
    }

    pub(crate) fn finish_native_constructor_ambient_at(
        &mut self,
        loading_map: bool,
        in_load_game: bool,
        tod: TimeOfDay,
    ) {
        if !loading_map && !in_load_game {
            self.start_ambient_sound_at(false, tod);
        }
    }

    /// C++ `Drawable::onLevelStart` (`Drawable.cpp:1320-1331`).
    pub fn on_level_start(&mut self) {
        if self.ambient_sound_enabled
            && self.ambient_sound_enabled_from_script
            && (self.ambient_sound_event.is_none()
                || self.ambient_sound_event.as_ref().is_some_and(|event| {
                    !event.get_event_name().is_empty() && !event.is_currently_playing()
                }))
        {
            self.start_ambient_sound(false);
        }
    }

    /// C++ `Drawable::getAmbientSoundByDamage` (`Drawable.cpp:2488-2501`).
    pub fn get_ambient_sound_by_damage(
        &self,
        dt: generals_sim::object::BodyDamageType,
    ) -> Option<AudioEventRts> {
        if let Some(template) = &self.receiving_template {
            use game_engine::common::thing::thing_template::ThingTemplateAudioType;
            use generals_sim::object::BodyDamageType;
            let kind = match dt {
                BodyDamageType::Damaged => ThingTemplateAudioType::SoundAmbientDamaged,
                BodyDamageType::ReallyDamaged => ThingTemplateAudioType::SoundAmbientReallyDamaged,
                BodyDamageType::Rubble => ThingTemplateAudioType::SoundAmbientRubble,
                _ => ThingTemplateAudioType::SoundAmbient,
            };
            return template
                .audio_event(kind)
                .filter(|event| !event.get_event_name().is_empty())
                .cloned();
        }
        if let Some(event) = self.ambient_from_object_template(dt) {
            return Some(event);
        }
        self.ambient_from_common_template(dt)
    }

    pub(super) fn current_body_damage_type(&self) -> generals_sim::object::BodyDamageType {
        use generals_sim::object::BodyDamageType;
        // Authored native Drawables already carry the receiving object's condition
        // state. A compatibility Core registry may belong to a different world.
        if self.receiving_template.is_some() || dual_world_registry_unavailable() {
            if self.model_condition_flags.test(ModelConditionFlags::RUBBLE) {
                return BodyDamageType::Rubble;
            }
            if self
                .model_condition_flags
                .test(ModelConditionFlags::REALLYDAMAGED)
            {
                return BodyDamageType::ReallyDamaged;
            }
            if self
                .model_condition_flags
                .test(ModelConditionFlags::DAMAGED)
            {
                return BodyDamageType::Damaged;
            }
            return BodyDamageType::Pristine;
        }
        let Some(obj_id) = self.object_id else {
            return BodyDamageType::Pristine;
        };
        let Some(arc) = OBJECT_REGISTRY.get_object(obj_id) else {
            return BodyDamageType::Pristine;
        };
        let Ok(obj) = arc.read() else {
            return BodyDamageType::Pristine;
        };
        obj.get_body_module()
            .and_then(|body| body.lock().ok().map(|guard| guard.get_damage_state()))
            .unwrap_or(BodyDamageType::Pristine)
    }

    pub(crate) fn admit_receiving_time_of_day(&mut self, tod: Option<TimeOfDay>) {
        // Repeated receiving projections are inert. A change between two
        // admitted values is a live world TOD transition, not initial admission.
        if self.receiving_time_of_day != tod {
            self.ambient_tod_changed = true;
            if let (Some(_), Some(target)) = (self.receiving_time_of_day, tod) {
                match self.pending_ambient_tod {
                    Some(mut pending)
                        if pending.kind == AmbientTodRestartKind::ReceivingWorldTransition =>
                    {
                        pending.target = target;
                        self.pending_ambient_tod = Some(pending);
                    }
                    Some(_) => {
                        // A previously queued explicit Drawable command keeps
                        // precedence over a later receiving policy restamp.
                    }
                    None => {
                        self.pending_ambient_tod = Some(PendingAmbientTod {
                            kind: AmbientTodRestartKind::ReceivingWorldTransition,
                            body_state: self.current_body_damage_type(),
                            target,
                        });
                    }
                }
            }
        }
        self.receiving_time_of_day = tod;
    }

    fn current_time_of_day(&self) -> TimeOfDay {
        if let Some(tod) = self.receiving_time_of_day {
            return tod;
        }
        get_global_data()
            .map(|data| data.read().time_of_day)
            .map(|tod| match tod {
                IniTimeOfDay::Night => TimeOfDay::Night,
                IniTimeOfDay::Morning => TimeOfDay::Morning,
                IniTimeOfDay::Evening => TimeOfDay::Evening,
                _ => TimeOfDay::Afternoon,
            })
            .unwrap_or(TimeOfDay::Afternoon)
    }

    fn ambient_from_object_template(
        &self,
        dt: generals_sim::object::BodyDamageType,
    ) -> Option<AudioEventRts> {
        use generals_sim::object::BodyDamageType;
        let obj_id = self.object_id?;
        let obj_arc = OBJECT_REGISTRY.get_object(obj_id)?;
        let obj = obj_arc.read().ok()?;
        let tmpl = obj.get_template();
        let logic = match dt {
            BodyDamageType::Damaged => tmpl.get_sound_ambient_damaged(),
            BodyDamageType::ReallyDamaged => tmpl.get_sound_ambient_really_damaged(),
            BodyDamageType::Rubble => tmpl.get_sound_ambient_rubble(),
            _ => tmpl.get_sound_ambient(),
        }?;
        if logic.get_event_name().is_empty() {
            return None;
        }
        let mut event = AudioEventRts::new();
        event.set_event_name(logic.get_event_name().to_string());
        Some(event)
    }

    fn ambient_from_common_template(
        &self,
        dt: generals_sim::object::BodyDamageType,
    ) -> Option<AudioEventRts> {
        use generals_sim::object::BodyDamageType;
        let name = self.template_name.as_deref()?;
        let factory_guard = game_engine::common::thing::get_thing_factory().ok()?;
        let factory = factory_guard.as_ref()?;
        let tmpl = factory.find_template(name, false)?;
        let audio = match dt {
            BodyDamageType::Damaged => tmpl.get_sound_ambient_damaged(),
            BodyDamageType::ReallyDamaged => tmpl.get_sound_ambient_really_damaged(),
            BodyDamageType::Rubble => tmpl.get_sound_ambient_rubble(),
            _ => tmpl.get_sound_ambient(),
        }?;
        if audio.get_event_name().is_empty() {
            return None;
        }
        Some(audio.clone())
    }

    /// C++ `Drawable::startAmbientSound(BodyDamageType, TimeOfDay, Bool)` (`:4437-4522`).
    pub fn start_ambient_sound_for_state(
        &mut self,
        dt: generals_sim::object::BodyDamageType,
        tod: TimeOfDay,
        only_if_permanent: bool,
    ) {
        use generals_sim::object::BodyDamageType;
        self.stop_ambient_sound();

        let mut event = None;
        if dt != BodyDamageType::Rubble {
            if self.custom_sound_ambient_off {
                // C++ no-sound marker: skip custom, do not fall through to template
                // unless rubble (handled above).
            } else if let Some(info) = self.custom_sound_ambient_dynamic_info.as_ref() {
                let mut custom = AudioEventRts::new();
                custom.set_event_name(info.get_audio_event_info().audio_name.clone());
                custom
                    .set_audio_event_info(std::sync::Arc::new(info.get_audio_event_info().clone()));
                event = Some(custom);
            }
        }

        if event.is_none() && (dt == BodyDamageType::Rubble || !self.custom_sound_ambient_off) {
            event = self.get_ambient_sound_by_damage(dt);
            if event.is_none() && dt != BodyDamageType::Pristine && dt != BodyDamageType::Rubble {
                event = self.get_ambient_sound_by_damage(BodyDamageType::Pristine);
            }
        }

        let Some(mut event) = event else {
            return;
        };
        if event.get_event_name().is_empty() {
            return;
        }

        event.set_drawable_id_override(self.id.0);
        event.set_time_of_day(match tod {
            TimeOfDay::Morning => game_engine::common::audio::audio_event_rts::TimeOfDay::Morning,
            TimeOfDay::Afternoon => {
                game_engine::common::audio::audio_event_rts::TimeOfDay::Afternoon
            }
            TimeOfDay::Evening => game_engine::common::audio::audio_event_rts::TimeOfDay::Evening,
            TimeOfDay::Night => game_engine::common::audio::audio_event_rts::TimeOfDay::Night,
        });
        if let Some(audio) = get_global_audio_manager() {
            if let Ok(mut manager) = audio.lock() {
                // The object-template route supplies a name but not its info.
                // C++ resolves that info before its permanent/range checks.
                let info = event
                    .get_audio_event_info()
                    .or_else(|| manager.find_audio_event_info(event.get_event_name()));
                let Some(info) = info else {
                    // C++ discards an ambient event whose name has no info.
                    return;
                };
                event.set_audio_event_info(info.clone());
                if only_if_permanent && !info.is_permanent_sound() {
                    return;
                }
                if ambient_sound_is_in_range(&info, self.position, manager.get_listener_position())
                {
                    let handle = manager.add_audio_event(&event);
                    event.set_playing_handle(handle);
                }
            }
        } else if only_if_permanent
            && event
                .get_audio_event_info()
                .is_some_and(|info| !info.is_permanent_sound())
        {
            return;
        }
        self.ambient_sound_event = Some(event);
    }

    pub(super) fn restart_ambient_if_dropped(&mut self) {
        // C++ `updateDrawable` (`Drawable.cpp:1299-1314`).
        if !self.ambient_sound_enabled || !self.ambient_sound_enabled_from_script {
            return;
        }
        let Some(event) = self.ambient_sound_event.as_ref() else {
            return;
        };
        if event.get_event_name().is_empty() || event.is_currently_playing() {
            return;
        }
        let restart = event
            .get_audio_event_info()
            .map(|info| info.is_permanent_sound())
            .unwrap_or(true);
        if restart {
            self.start_ambient_sound(false);
        }
    }

    pub(super) fn apply_pending_time_of_day(&mut self) {
        if self.receiving_time_of_day.is_some() {
            // Compatibility Core messages cannot override receiving session TOD
            // or restart its audio. Snapshot policy is the receiving projection.
            self.pending_time_of_day
                .store(0, std::sync::atomic::Ordering::Relaxed);
            return;
        }
        let tod = match self
            .pending_time_of_day
            .swap(0, std::sync::atomic::Ordering::Relaxed)
        {
            1 => TimeOfDay::Morning,
            2 => TimeOfDay::Afternoon,
            3 => TimeOfDay::Evening,
            4 => TimeOfDay::Night,
            _ => return,
        };
        let mut flags = self.model_condition_flags.clone();
        flags.set(ModelConditionFlags::NIGHT, matches!(tod, TimeOfDay::Night));
        self.replace_model_condition_flags(flags, false);
        if self.ambient_sound_enabled && self.ambient_sound_enabled_from_script {
            let dt = self.current_body_damage_type();
            self.start_ambient_sound_for_state(dt, tod, false);
        }
    }

    /// Whether an ambient event is currently attached (started).
    #[must_use]
    pub fn ambient_sound_is_active(&self) -> bool {
        self.ambient_sound_event.is_some()
    }

    /// Get the current model-condition flags.
    pub fn get_model_condition_flags(&self) -> &ModelConditionBitFlags {
        &self.model_condition_flags
    }

    /// Wave 965: stamp host presentation residual (no OBJECT_REGISTRY dual-world).
    pub fn set_presentation_host_residual(
        &mut self,
        kind_names: std::sync::Arc<Vec<String>>,
        indicator_color: Option<(u8, u8, u8)>,
        effectively_stealthed: bool,
        scene_hidden_by_stealth: bool,
        health_pct: f32,
        selected: bool,
        veterancy_level: u8,
        under_construction: bool,
        construction_percent: f32,
        ammo_pip_total: u8,
        ammo_pip_full: u8,
        occupant_count: u8,
        max_garrison: u8,
        disabled: bool,
        is_carbomb: bool,
        bomb_type: u8,
        bomb_timer_seconds: u32,
        weapon_bonus_enthusiastic: bool,
        orientation: f32,
        show_healing: bool,
        healing_icon_type: u8,
        garrisoned_ids: Vec<u32>,
        emoticon_name: String,
        emoticon_frames_left: i32,
        formation_id: u32,
        caption: String,
    ) {
        self.presentation_kind_names = kind_names;
        self.presentation_indicator_color = indicator_color;
        self.presentation_effectively_stealthed = effectively_stealthed;
        // Wave 1055 default unless stamped via catalog apply.
        // (hotkey_group applied separately by apply_presentation_unit_catalog)
        self.presentation_health_pct = health_pct.clamp(0.0, 1.0);
        self.presentation_selected = selected;
        self.presentation_orientation = orientation;
        self.selected = selected;
        self.presentation_veterancy_level = veterancy_level;
        self.presentation_under_construction = under_construction;
        self.presentation_construction_percent = construction_percent.clamp(0.0, 1.0);
        self.presentation_ammo_pip_total = ammo_pip_total;
        self.presentation_ammo_pip_full = ammo_pip_full;
        self.presentation_occupant_count = occupant_count;
        self.presentation_max_garrison = max_garrison;
        self.presentation_disabled = disabled;
        self.presentation_is_carbomb = is_carbomb;
        self.presentation_bomb_type = bomb_type;
        self.presentation_bomb_timer_seconds = bomb_timer_seconds;
        self.presentation_weapon_bonus_enthusiastic = weapon_bonus_enthusiastic;
        self.presentation_show_healing = show_healing;
        self.presentation_healing_icon_type = healing_icon_type;
        self.presentation_garrisoned_ids = garrisoned_ids;
        // Wave 1057: emoticon residual for dual icon UI.
        if !emoticon_name.is_empty() && emoticon_frames_left > 0 {
            let _ = self.set_emoticon(&emoticon_name, emoticon_frames_left as u32);
        } else {
            self.clear_emoticon();
        }
        self.presentation_formation_id = formation_id;
        // Wave 1059: caption residual for dual draw_ui_text.
        if caption.is_empty() {
            self.clear_caption_text();
        } else {
            self.set_caption_text(&caption);
        }
        // C++ `m_hiddenByStealth` is viewer-relative. Do not derive it from
        // generic `isEffectivelyStealthed`: friendly stealthed units use a
        // translucent visible look and must still reach the scene path.
        self.hidden_by_stealth = scene_hidden_by_stealth;
        self.update_hidden_status();

        if let Some(color) = indicator_color {
            self.set_indicator_color(Some(color));
        }
        // Wave 970/972: keep overlay residual coherent for host draw path.
        self.overlay_data.health_ratio = self.presentation_health_pct;
        self.overlay_data.veterancy_level = self.presentation_veterancy_level;
        self.overlay_data.is_under_construction = self.presentation_under_construction;
        self.overlay_data.construction_percent = self.presentation_construction_percent;
        if selected {
            self.overlay_data.visible = true;
        }
    }

    /// C++ Object::getHealthBoxDimensions / getHealthBoxPosition residual.
    pub fn set_presentation_health_box(&mut self, width: f32, z_offset: f32) {
        self.presentation_health_box = Some((width, z_offset));
    }

    /// C++ parity: `Drawable::reactToBodyDamageStateChange` (Drawable.cpp:1077-1101).
    ///
    /// Clears DAMAGED / REALLYDAMAGED / RUBBLE and sets the bit for `new_state`.
    /// Dirty-applies to draw modules via `clear_and_set_model_condition_flags`.
    pub fn react_to_body_damage_state_change(
        &mut self,
        new_state: generals_sim::object::BodyDamageType,
    ) {
        use generals_sim::object::BodyDamageType;

        let bit = |index: usize| 1u128 << index;
        let clear = bit(ModelConditionFlags::DAMAGED)
            | bit(ModelConditionFlags::REALLYDAMAGED)
            | bit(ModelConditionFlags::RUBBLE);
        let set = match new_state {
            BodyDamageType::Pristine => 0,
            BodyDamageType::Damaged => bit(ModelConditionFlags::DAMAGED),
            BodyDamageType::ReallyDamaged => bit(ModelConditionFlags::REALLYDAMAGED),
            BodyDamageType::Rubble => bit(ModelConditionFlags::RUBBLE),
        };
        self.assign_model_condition_bits(clear, set);
    }

    /// C++ parity: `Drawable::getShadowsEnabled()`.
    pub fn get_shadows_enabled(&self) -> bool {
        self.status.has(DrawableStatus::SHADOWS)
    }

    /// C++ parity: `Drawable::setShadowsEnabled(Bool)` (Drawable.cpp:857-869).
    ///
    /// Sets DRAWABLE_STATUS_SHADOWS and dispatches to draw modules. Fail-closed:
    /// modules do not allocate GPU shadow meshes here.
    pub fn set_shadows_enabled(&mut self, enable: bool) {
        if enable {
            self.status.set(DrawableStatus::SHADOWS);
        } else {
            self.status.clear(DrawableStatus::SHADOWS);
        }
        for dm in &mut self.draw_modules {
            dm.set_shadows_enabled(enable);
        }
    }

    /// C++ parity: `Drawable::allocateShadows()` — Options screen resource create.
    ///
    /// Fail-closed residual: notifies draw modules only; does **not** set status bits
    /// (use `set_shadows_enabled`) and does **not** allocate full shadow mesh GPU resources.
    pub fn allocate_shadows(&mut self) {
        for dm in &mut self.draw_modules {
            dm.allocate_shadows();
        }
    }

    /// C++ parity: `Drawable::releaseShadows()` — Options screen resource free.
    ///
    /// Fail-closed residual: notifies draw modules only; does not clear status bits
    /// and does not free GPU meshes that were never allocated.
    pub fn release_shadows(&mut self) {
        for dm in &mut self.draw_modules {
            dm.release_shadows();
        }
    }

    pub fn set_fully_obscured_by_shroud(&mut self, fully_obscured: bool) {
        if self.drawable_fully_obscured_by_shroud != fully_obscured {
            for draw_module in &mut self.draw_modules {
                draw_module.set_fully_obscured_by_shroud(fully_obscured);
            }
            self.drawable_fully_obscured_by_shroud = fully_obscured;
        }
    }

    /// C++ `Drawable::getFullyObscuredByShroud`.
    #[must_use]
    pub fn fully_obscured_by_shroud(&self) -> bool {
        self.drawable_fully_obscured_by_shroud
    }

    pub(crate) fn icon_ui_hidden_by_shroud(&self) -> bool {
        // W3DView.cpp:968-980 uses raw Object shroud for post-draw icons,
        // independently of the grace period used to submit 3D geometry.
        self.presentation_icon_shroud_status.map_or(
            self.drawable_fully_obscured_by_shroud,
            |status| (status as u8) > (ObjectShroudStatus::PartialClear as u8),
        )
    }

    pub(crate) fn set_presentation_icon_geometry(
        &mut self,
        health_box_position: [f32; 3],
        center_height: f32,
    ) {
        self.presentation_health_box_position = Some(health_box_position);
        self.presentation_construction_center_height = center_height;
    }

    /// Current volatile C++ `Drawable::m_shroudClearFrame` value.
    ///
    /// This is read-only here: the W3D direct-scene path will become the sole
    /// writer when its candidate-dispatch parity is wired.
    #[must_use]
    pub fn shroud_clear_frame(&self) -> u32 {
        self.shroud_clear_state.clear_frame()
    }

    /// Apply the GameClient half of C++ direct-object shroud handling.
    ///
    /// This consumes a frozen raw object status, preserving the source's
    /// clear-frame grace calculation, and changes only
    /// `m_drawableFullyObscuredByShroud`.  It deliberately does not write the
    /// clear timestamp; that happens only in the later W3D scene dispatch.
    #[must_use]
    pub fn apply_frozen_direct_shroud_status(
        &mut self,
        logic_frame: u32,
        raw_status: ObjectShroudStatus,
        effectively_dead: bool,
    ) -> ClientShroudVisibility {
        self.presentation_icon_shroud_status = Some(raw_status);
        let visibility = self.shroud_clear_state.evaluate_client_visibility(
            logic_frame,
            raw_status,
            effectively_dead,
        );
        self.set_fully_obscured_by_shroud(visibility.fully_obscured);
        visibility
    }

    /// Evaluate C++ `RTS3DScene::renderOneObject` shroud state once this
    /// Drawable has reached Main's frozen frustum/model candidate boundary.
    ///
    /// Unlike the GameClient visibility half above, this is the only path
    /// that refreshes `m_shroudClearFrame`. BasicDrawable owns the source
    /// exact scene-hidden predicate, so an otherwise eligible Main record
    /// still cannot refresh history when the source Drawable is hidden or
    /// hidden by stealth.  The broader Rust presentation `visible` flag does
    /// not participate in this C++ scene decision.
    #[must_use]
    pub fn evaluate_frozen_direct_scene_candidate(
        &mut self,
        logic_frame: u32,
        raw_status: ObjectShroudStatus,
        effectively_dead: bool,
    ) -> crate::drawable::SceneShroudDecision {
        self.shroud_clear_state.evaluate_scene_direct(
            logic_frame,
            raw_status,
            effectively_dead,
            self.is_scene_effectively_hidden(),
        )
    }

    /// Reset non-serialized state after a fresh drawable reconstruction/load.
    ///
    /// Keep this out of ordinary `friend_bind_to_object` rebinds: C++ retains
    /// both fields for the live Drawable in that case.
    pub(super) fn reset_volatile_shroud_state(&mut self) {
        self.shroud_clear_state.reset();
        self.presentation_icon_shroud_status = None;
        self.presentation_health_box_position = None;
        self.presentation_construction_center_height = 0.0;
        self.set_fully_obscured_by_shroud(false);
    }

    /// Emoticon helpers (C++ parity: one active emoticon at a time).
    pub fn clear_emoticon(&mut self) {
        if let Some(icon_info) = self.icon_info.as_mut() {
            icon_info.clear_icon(IconType::Emoticon);
        }
    }

    pub fn set_emoticon(
        &mut self,
        template_name: &str,
        duration_frames: u32,
    ) -> Result<(), String> {
        let icon = Anim2DIcon::from_template_name(
            template_name,
            &mut game_engine::common::random_value::RandomState::default(),
        )?;
        let current_frame = self.current_frame;
        self.get_icon_info_mut().set_icon(
            IconType::Emoticon,
            Arc::new(icon),
            duration_frames,
            current_frame,
        );
        Ok(())
    }

    /// Update cached frame for time-based drawable state
    pub fn set_current_frame(&mut self, frame: u32) {
        self.current_frame = frame;
    }

    /// Get template name if known.
    pub fn template_name(&self) -> Option<&str> {
        self.template_name.as_deref()
    }

    /// Set template name. C++ ctor then `startAmbientSound()` once the template is known.
    pub fn set_template_name(&mut self, name: Option<String>) {
        self.set_template_name_with_receiving(name, None);
    }

    pub(crate) fn receiving_template_matches(
        &self,
        expected: Option<
            &std::sync::Arc<game_engine::common::thing::thing_template::AdmittedReceivingTemplate>,
        >,
    ) -> bool {
        match (self.receiving_template.as_ref(), expected) {
            (None, None) => true,
            (Some(actual), Some(expected)) => std::sync::Arc::ptr_eq(actual, expected),
            _ => false,
        }
    }

    pub(crate) fn receiving_template_matches_identity(
        &self,
        expected: &game_engine::common::thing::receiving_module_content::ReceivingTemplateIdentity,
    ) -> bool {
        self.receiving_template
            .as_deref()
            .is_some_and(|actual| expected.matches_admission(actual))
    }

    /// Bind the driving immutable definition before the original synchronous
    /// ambient start. A same-name replacement is a different definition, while
    /// repeated observations of the same Arc do not restart its event.
    pub(crate) fn set_template_name_with_receiving(
        &mut self,
        name: Option<String>,
        template: Option<
            std::sync::Arc<game_engine::common::thing::thing_template::AdmittedReceivingTemplate>,
        >,
    ) {
        let changed = self.initialize_native_constructor_template(name, template);
        if changed && self.template_name.is_some() {
            self.start_ambient_sound(false);
        }
    }

    /// Inert definition admission for the actual native constructor. Retained
    /// template updates use set_template_name_with_receiving and keep their
    /// original restart semantics; a constructor cannot emit before modules.
    pub(crate) fn initialize_native_constructor_template(
        &mut self,
        name: Option<String>,
        template: Option<
            std::sync::Arc<game_engine::common::thing::thing_template::AdmittedReceivingTemplate>,
        >,
    ) -> bool {
        let same_definition = match (&self.receiving_template, &template) {
            (None, None) => true,
            (Some(old), Some(new)) => std::sync::Arc::ptr_eq(old, new),
            _ => false,
        };
        let changed = self.template_name != name || !same_definition;
        self.receiving_template = template;
        self.template_name = name;
        changed
    }

    /// Drawable.cpp483-502: after module callbacks, before Object binding.
    /// These are observations of the driving owners, never ambient lookups.
    pub(crate) fn finish_native_constructor_ambient(
        &mut self,
        loading_map: bool,
        in_load_game: bool,
    ) {
        if !loading_map && !in_load_game {
            self.start_ambient_sound(false);
        }
    }

    /// Get owning object ID if bound.
    pub fn object_id(&self) -> Option<u32> {
        self.object_id
    }

    /// Set owning object ID.
    pub fn set_object_id(&mut self, object_id: Option<u32>) {
        match object_id {
            Some(object_id) if self.object_id != Some(object_id) => {
                self.friend_bind_to_object(object_id);
            }
            Some(_) => {}
            None => {
                self.object_id = None;
            }
        }
    }

    /// Get the object used for shroud status when this drawable has no direct object.
    pub fn shroud_status_object_id(&self) -> ObjectID {
        self.drawable_info.shroud_status_object_id
    }

    /// Set the object used for shroud status when this drawable has no direct object.
    pub fn set_shroud_status_object_id(&mut self, object_id: ObjectID) {
        self.drawable_info.shroud_status_object_id = object_id;
    }

    /// C++ `Drawable::getDrawableInfo()`.
    pub fn drawable_info(&self) -> &DrawableInfo {
        &self.drawable_info
    }

    /// C++ `Drawable::getDrawableInfo()` mutable.
    pub fn drawable_info_mut(&mut self) -> &mut DrawableInfo {
        &mut self.drawable_info
    }

    /// Flash contained objects when this drawable is selected.
    /// Matches C++ Drawable::onSelected() -> contain->clientVisibleContainedFlashAsSelected()
    pub(super) fn flash_contained_objects(&self, object_id: u32) {
        // Host presentation selection is handled by its owning GameClient.
        // The registry walk below is only for standalone dual-world objects.
        if dual_world_registry_unavailable() {
            return;
        }

        // Get the object and check if it has a contain module
        use gamelogic::object::registry::OBJECT_REGISTRY;
        let Some(obj_arc) = OBJECT_REGISTRY.get_object(object_id) else {
            return;
        };
        let Ok(obj_guard) = obj_arc.read() else {
            return;
        };

        // Check if object has a contain module with visible contained units
        let Some(contain) = obj_guard.get_contain() else {
            return;
        };

        // Flash all visible contained drawables
        // This matches C++ ContainModuleInterface::clientVisibleContainedFlashAsSelected()
        let Ok(contain_guard) = contain.lock() else {
            return;
        };
        let contained_count = contain_guard.get_contain_count();
        drop(contain_guard);

        // Wave 984: prefer contain module flash-as-selected (C++ parity).
        drop(obj_guard);
        let Some(obj_arc) = OBJECT_REGISTRY.get_object(object_id) else {
            return;
        };
        let Ok(obj_guard) = obj_arc.read() else {
            return;
        };
        if let Some(contain) = obj_guard.get_contain() {
            if let Ok(mut contain_guard) = contain.lock() {
                let _ = contain_guard.client_visible_contained_flash_as_selected();
            }
        }
        let _ = contained_count;
    }

    /// Set expiration frame for automatic cleanup
    pub fn set_expiration_frame(&mut self, frame: u32) {
        self.expiration_frame = Some(frame);
    }

    /// Check its nonzero deadline against the receiving Logic frame.
    pub fn is_expired(&self, logic_frame: u32) -> bool {
        self.expiration_frame
            .is_some_and(|frame| frame != 0 && logic_frame >= frame)
    }

    /// C++ `Drawable::getShouldAnimate(considerPower)`.
    pub fn get_should_animate(&self, consider_power: bool) -> bool {
        crate::drawable::ensure_logic_draw_hooks();
        let Some(object_id) = self.object_id else {
            return !self.presentation_disabled;
        };
        if let Some(object) = gamelogic::helpers::TheGameLogic::find_object_by_id(object_id) {
            if let Ok(obj) = object.read() {
                return gamelogic::object::draw::object_should_animate(&obj, consider_power);
            }
        }
        !self.presentation_disabled
    }

    pub fn set_tint_status(&mut self, status: TintStatus) {
        self.tint_status.set(status);
    }

    pub fn clear_tint_status(&mut self, status: TintStatus) {
        self.tint_status.clear(status);
    }

    pub fn test_tint_status(&self, status: TintStatus) -> bool {
        self.tint_status.has(status)
    }

    // Native storage combines the original Draw and ClientUpdate arrays.
    pub(super) fn first_terrain_decal_draw_index(&self) -> Option<usize> {
        self.draw_modules
            .iter()
            .position(|module| module.drawable_module_type_index() == 0)
    }

    pub fn set_terrain_decal_size(&mut self, x: f32, y: f32) {
        self.terrain_decal_size = Vector3::new(x, y, 0.0);
        self.flush_dirty_model_condition();
        if let Some(index) = self.first_terrain_decal_draw_index() {
            self.draw_modules[index].set_terrain_decal_size(x, y);
        }
    }

    /// C++ `Drawable::setTerrainDecal` — first draw module only.
    pub fn set_terrain_decal(&mut self, decal_type: TerrainDecalType) {
        crate::drawable::ensure_logic_draw_hooks();
        if self.terrain_decal_type == decal_type {
            return;
        }
        self.terrain_decal_type = decal_type;
        self.flush_dirty_model_condition();
        if let Some(index) = self.first_terrain_decal_draw_index() {
            self.draw_modules[index].set_terrain_decal(decal_type);
        }
    }

    pub fn set_terrain_decal_fade_target(&mut self, target: f32, rate: f32) {
        if self.decal_opacity_fade_target != target {
            self.decal_opacity_fade_target = target;
            self.decal_opacity_fade_rate = rate;
        }
    }

    /// C++ `Drawable::fadeOut` — start at full opacity and ramp to 0 over `frames`.
    pub fn fade_out(&mut self, frames: u32) {
        self.set_opacity(1.0);
        self.fade_mode = FadingMode::FadingOut;
        self.time_elapsed_fade = 0;
        self.time_to_fade = frames.max(1);
    }

    /// C++ `Drawable::fadeIn` (Drawable.cpp:1059-1065).
    /// Sets explicit opacity to 0, remaining fade frames, and FADING_IN ramp.
    pub fn fade_in(&mut self, frames: u32) {
        self.set_opacity(0.0);
        self.fade_mode = FadingMode::FadingIn;
        self.time_elapsed_fade = 0;
        self.time_to_fade = frames.max(1);
    }

    /// C++ `Drawable::friend_getExplicitOpacity`.
    pub fn get_explicit_opacity(&self) -> f32 {
        self.explicit_opacity
    }

    /// C++ `Drawable::getEffectiveOpacity` = explicit * stealth.
    pub fn get_effective_opacity(&self) -> f32 {
        (self.explicit_opacity * self.effective_stealth_opacity).clamp(0.0, 1.0)
    }

    /// C++ `Drawable::xfer` visual subset for the live-host persist tail.
    pub fn capture_xfer_visuals(&self) -> DrawableXferVisualSnapshot {
        let loco = self.loco_info.as_ref();
        DrawableXferVisualSnapshot {
            explicit_opacity: self.explicit_opacity,
            stealth_opacity: self.stealth_opacity,
            effective_stealth_opacity: self.effective_stealth_opacity,
            instance_scale: self.instance_scale,
            heat_vision_opacity: self.second_material_pass_opacity,
            tint_status: self.tint_status.bits,
            prev_tint_status: self.prev_tint_status.bits,
            hidden: self.hidden,
            hidden_by_stealth: self.hidden_by_stealth,
            expiration_date: self.expiration_frame.unwrap_or(0),
            has_loco: loco.is_some(),
            loco_pitch: loco.map(|l| l.pitch).unwrap_or(0.0),
            loco_pitch_rate: loco.map(|l| l.pitch_rate).unwrap_or(0.0),
            loco_roll: loco.map(|l| l.roll).unwrap_or(0.0),
            loco_roll_rate: loco.map(|l| l.roll_rate).unwrap_or(0.0),
            loco_yaw: loco.map(|l| l.yaw).unwrap_or(0.0),
            loco_accel_pitch: loco.map(|l| l.acceleration_pitch).unwrap_or(0.0),
            loco_accel_pitch_rate: loco.map(|l| l.acceleration_pitch_rate).unwrap_or(0.0),
            loco_accel_roll: loco.map(|l| l.acceleration_roll).unwrap_or(0.0),
            loco_accel_roll_rate: loco.map(|l| l.acceleration_roll_rate).unwrap_or(0.0),
            overlay_icons: self
                .icon_info
                .as_ref()
                .map(|info| {
                    info.keep_till_frame
                        .iter()
                        .map(|(kind, keep)| {
                            (kind.name().to_string(), *keep, kind.name().to_string(), 0)
                        })
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    /// Restore C++ `Drawable::xfer` visual subset after live load.
    pub fn apply_xfer_visuals(&mut self, visuals: &DrawableXferVisualSnapshot) {
        self.explicit_opacity = visuals.explicit_opacity;
        self.opacity = visuals.explicit_opacity;
        self.stealth_opacity = visuals.stealth_opacity;
        self.effective_stealth_opacity = visuals.effective_stealth_opacity;
        self.instance_scale = visuals.instance_scale;
        self.second_material_pass_opacity = visuals.heat_vision_opacity;
        self.tint_status.bits = visuals.tint_status;
        self.prev_tint_status.bits = visuals.prev_tint_status;
        self.hidden = visuals.hidden;
        self.hidden_by_stealth = visuals.hidden_by_stealth;
        self.expiration_frame = if visuals.expiration_date > 0 {
            Some(visuals.expiration_date)
        } else {
            None
        };
        if visuals.has_loco {
            let loco = self.loco_info.get_or_insert_with(LocoInfo::default);
            loco.pitch = visuals.loco_pitch;
            loco.pitch_rate = visuals.loco_pitch_rate;
            loco.roll = visuals.loco_roll;
            loco.roll_rate = visuals.loco_roll_rate;
            loco.yaw = visuals.loco_yaw;
            loco.acceleration_pitch = visuals.loco_accel_pitch;
            loco.acceleration_pitch_rate = visuals.loco_accel_pitch_rate;
            loco.acceleration_roll = visuals.loco_accel_roll;
            loco.acceleration_roll_rate = visuals.loco_accel_roll_rate;
        }
        if !visuals.overlay_icons.is_empty() {
            let info = self.icon_info.get_or_insert_with(IconInfo::new);
            for (name, keep, _, _) in &visuals.overlay_icons {
                if let Some(kind) = IconType::from_name(name) {
                    info.keep_till_frame.insert(kind, *keep);
                }
            }
        }
        if self.hidden || self.hidden_by_stealth {
            self.update_hidden_status();
        }
    }

    pub fn fading_mode(&self) -> FadingMode {
        self.fade_mode
    }

    pub fn time_to_fade(&self) -> u32 {
        self.time_to_fade
    }

    pub fn time_elapsed_fade(&self) -> u32 {
        self.time_elapsed_fade
    }

    pub fn is_fading(&self) -> bool {
        self.fade_mode != FadingMode::None
    }

    /// One C++ `Drawable::updateDrawable` fade tick. Public so tests and
    /// callers can advance the opacity ramp without a full render pass.
    pub fn update_fade(&mut self) {
        if self.fade_mode == FadingMode::None {
            return;
        }
        let numerator = if self.fade_mode == FadingMode::FadingIn {
            self.time_elapsed_fade as f32
        } else {
            (self.time_to_fade.saturating_sub(self.time_elapsed_fade)) as f32
        };
        let denom = self.time_to_fade.max(1) as f32;
        self.set_opacity((numerator / denom).clamp(0.0, 1.0));
        self.time_elapsed_fade = self.time_elapsed_fade.saturating_add(1);
        if self.time_elapsed_fade > self.time_to_fade {
            self.fade_mode = FadingMode::None;
        }
    }

    pub fn set_second_material_pass_opacity(&mut self, opacity: f32) {
        self.second_material_pass_opacity = opacity.clamp(0.0, 1.0);
        self.overlay_data.second_material_pass_opacity = self.second_material_pass_opacity;
    }

    pub fn set_effective_opacity(&mut self, pulse_factor: f32, explicit_opacity: Option<f32>) {
        // C++ `Drawable::setEffectiveOpacity`: the optional value writes
        // *only* `m_stealthOpacity`. `m_explicitOpacity` is a separate
        // fade/script channel; multiplying both by the same floor doubles
        // friendly stealth transparency.
        if let Some(explicit) = explicit_opacity {
            self.stealth_opacity = explicit.clamp(0.0, 1.0);
        }
        let pf = pulse_factor.clamp(0.0, 1.0);
        let pulse_margin = 1.0 - self.stealth_opacity;
        let pulse_amount = pulse_margin * pf;
        self.effective_stealth_opacity = self.stealth_opacity + pulse_amount;
    }

    pub fn imitate_stealth_look(&mut self, other: &BasicDrawable) {
        self.stealth_opacity = other.stealth_opacity;
        self.explicit_opacity = other.explicit_opacity;
        self.effective_stealth_opacity = other.effective_stealth_opacity;
        self.visible = other.visible;
        self.hidden_by_stealth = other.hidden_by_stealth;
        self.stealth_look = other.stealth_look;
        self.second_material_pass_opacity = other.second_material_pass_opacity;
    }

    pub fn color_flash(&mut self, color: Vector3, flashes: u32) {
        self.flash_color = color;
        self.flash_count = flashes;
    }

    pub fn color_flash_envelope(
        &mut self,
        color: Option<Vector3>,
        decay_frames: u32,
        attack_frames: u32,
        sustain_frames: u32,
    ) {
        if self.tint_envelope.is_none() {
            self.tint_envelope = Some(TintEnvelope::new());
        }
        let color = color.unwrap_or(Vector3::new(1.0, 1.0, 1.0));
        if let Some(ref mut envelope) = self.tint_envelope {
            envelope.play(color, attack_frames, decay_frames, sustain_frames);
        }
        self.status.clear(DrawableStatus::TINT_COLOR_LOCKED);
    }

    pub fn color_tint(&mut self, color: Option<Vector3>) {
        if let Some(color) = color {
            self.color_flash_envelope(Some(color), 0, 0, 1);
            self.status.set(DrawableStatus::TINT_COLOR_LOCKED);
        } else {
            if self.tint_envelope.is_none() {
                self.tint_envelope = Some(TintEnvelope::new());
            }
            if let Some(ref mut envelope) = self.tint_envelope {
                envelope.rest();
            }
            self.status.clear(DrawableStatus::TINT_COLOR_LOCKED);
        }
    }

    pub fn set_hidden_by_stealth(&mut self, hidden: bool) {
        if self.hidden_by_stealth == hidden {
            return;
        }
        self.hidden_by_stealth = hidden;
        self.update_hidden_status();
    }

    /// Wave 1055: stamp host control-group residual for dual group numerals.
    pub fn set_presentation_hotkey_group(&mut self, group: i8) {
        self.presentation_hotkey_group = group;
    }

    /// Wave 1115: stamp C++ OBJECT_STATUS_SOLD residual for construct-percent.
    pub fn set_presentation_sold(&mut self, sold: bool) {
        self.presentation_sold = sold;
        if sold {
            self.overlay_data.is_under_construction = false;
            self.overlay_data.construction_percent = 0.0;
        }
    }

    pub(super) fn is_object_kind_of(&self, kind: generals_sim::kind_of::classic::KindOf) -> bool {
        // Wave 270/965: host empty dual-world → presentation kind residual.
        // Fail-closed when presentation kinds were never stamped.
        if dual_world_registry_unavailable() || self.object_id.is_none() {
            if self.presentation_kind_names.is_empty() {
                return false;
            }
            let name = format!("{kind:?}");
            return self
                .presentation_kind_names
                .iter()
                .any(|k| k == &name || k.eq_ignore_ascii_case(&name));
        }

        self.object_id.is_some_and(|obj_id| {
            OBJECT_REGISTRY
                .get_object(obj_id)
                .is_some_and(|obj_arc| obj_arc.read().is_ok_and(|obj| obj.is_kind_of(kind)))
        })
    }

    fn object_stealth_visuals(&self) -> Option<(bool, f32)> {
        // Wave 965: host empty dual-world → presentation stealth residual.
        if dual_world_registry_unavailable() {
            if self.presentation_effectively_stealthed {
                return Some((true, 0.5));
            }
            return None;
        }

        let object_id = self.object_id?;
        let obj_arc = OBJECT_REGISTRY.get_object(object_id)?;
        let stealth = obj_arc.read().ok()?.get_stealth()?;
        let stealth = stealth.lock().ok()?;
        Some((stealth.is_disguised(), stealth.get_friendly_opacity()))
    }

    /// Full stealth look logic ported from C++ Drawable::setStealthLook (Drawable.cpp:2527-2606).
    /// Sets stealth opacity, hidden-by-stealth flag, and second material pass opacity
    /// based on the stealth look type. The trait's set_stealth_look delegates here.
    pub fn apply_stealth_look(&mut self, look: StealthLook) {
        if look == self.stealth_look {
            return;
        }
        let (is_disguised, friendly_opacity) = if matches!(
            look,
            StealthLook::VisibleFriendly | StealthLook::VisibleFriendlyDetected
        ) {
            let default_opacity = get_global_data()
                .map(|data| data.read().stealth_friendly_opacity)
                .unwrap_or(DEFAULT_STEALTH_FRIENDLY_OPACITY);
            self.object_stealth_visuals()
                .unwrap_or((false, default_opacity))
        } else {
            (false, DEFAULT_STEALTH_FRIENDLY_OPACITY)
        };
        let is_mine = matches!(
            look,
            StealthLook::VisibleDetected | StealthLook::VisibleFriendlyDetected
        ) && self.is_object_kind_of(generals_sim::kind_of::classic::KindOf::Mine);
        self.apply_stealth_look_observed(look, is_disguised, is_mine, friendly_opacity);
    }

    /// Propagate indicator color to all draw modules.
    /// C++ Drawable::setIndicatorColor (Drawable.cpp:4081-4089) iterates draw modules
    /// and calls replaceIndicatorColor on each ObjectDrawInterface.
    pub fn set_indicator_color(&mut self, color: Option<(u8, u8, u8)>) {
        self.indicator_color = color;
        for dm in &mut self.draw_modules {
            dm.replace_indicator_color(color);
        }
    }

    /// Get the current indicator color.
    pub fn get_indicator_color(&self) -> Option<(u8, u8, u8)> {
        self.indicator_color
    }

    /// Bind this drawable to a game object.
    /// C++ Drawable::friend_bindToObject (Drawable.cpp:4138-4162):
    /// Sets m_object, applies indicator color (day/night aware), creates terrain
    /// decal for FS_FAKE kindof, and notifies draw modules of the binding.
    pub fn friend_bind_to_object(&mut self, object_id: u32) {
        self.object_id = Some(object_id);
        if let Some(color) = self.bound_object_indicator_color() {
            self.set_indicator_color(Some(color));
        }
        for dm in &mut self.draw_modules {
            dm.on_drawable_bound_to_object();
        }
        // C++ friend_bindToObject does not start/restart ambient audio.
    }

    /// Bind during native Xfer restore using color facts from the receiving
    /// GameLogic. This preserves the synchronous draw-module callback while
    /// avoiding the legacy process-global ObjectRegistry lookup.
    pub(crate) fn friend_bind_to_object_with_receiving_color(
        &mut self,
        object_id: u32,
        color: (u8, u8, u8),
    ) {
        self.object_id = Some(object_id);
        self.set_indicator_color(Some(color));
        for dm in &mut self.draw_modules {
            dm.on_drawable_bound_to_object();
        }
    }

    pub fn changed_team(&mut self) {
        if let Some(color) = self.bound_object_indicator_color() {
            self.set_indicator_color(Some(color));
        }
    }

    fn bound_object_indicator_color(&self) -> Option<(u8, u8, u8)> {
        // Wave 965: host empty dual-world → presentation team color residual.
        if dual_world_registry_unavailable() {
            return self.presentation_indicator_color;
        }

        let object_id = self.object_id?;
        let object_arc = OBJECT_REGISTRY.get_object(object_id)?;
        let object = object_arc.read().ok()?;
        let use_night_color = get_global_data()
            .map(|data| data.read().time_of_day)
            .is_some_and(|time_of_day| matches!(time_of_day, IniTimeOfDay::Night));
        let color = if use_night_color {
            object.get_night_indicator_color()
        } else {
            object.get_indicator_color()
        };
        Some((color.r, color.g, color.b))
    }
}

#[cfg(test)]
mod receiving_tod_tests {
    use super::*;
    #[test]
    fn receiving_tod_projection_survives_peer_and_core_pending_message_without_audio() {
        crate::test_support::ensure_ambient_host();
        let mut owner = BasicDrawable::new(DrawableId(17));
        let mut peer = BasicDrawable::new(DrawableId(17));
        owner.admit_receiving_time_of_day(Some(TimeOfDay::Night));
        peer.admit_receiving_time_of_day(Some(TimeOfDay::Morning));
        assert_eq!(owner.current_time_of_day(), TimeOfDay::Night);
        assert_eq!(peer.current_time_of_day(), TimeOfDay::Morning);
        owner
            .pending_time_of_day
            .store(2, std::sync::atomic::Ordering::Relaxed);
        owner.apply_pending_time_of_day();
        assert_eq!(owner.current_time_of_day(), TimeOfDay::Night);
        assert!(owner.ambient_sound_event.is_none());
        for _ in 0..120 {
            owner.admit_receiving_time_of_day(Some(TimeOfDay::Night));
        }
        assert!(owner.ambient_sound_event.is_none());
        peer.admit_receiving_time_of_day(Some(TimeOfDay::Evening));
        assert_eq!(owner.current_time_of_day(), TimeOfDay::Night);
        assert_eq!(peer.current_time_of_day(), TimeOfDay::Evening);
    }
}
