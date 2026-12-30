//! Typed serde continuation for the BasicDrawable-owned portion of
//! `CHUNK_GameClient`.
//!
//! The positional Drawable stream interleaves value state, template lookups,
//! module callbacks, and audio side effects. This archive keeps the value
//! domain explicit while preserving the original application order. Receiving
//! modules restore their own typed continuation by bucket and template tag.

use super::*;
use crate::system::TimeOfDay;
use game_engine::common::audio::dynamic_audio_event_info::DynamicAudioEventInfo;
use game_engine::common::audio::game_audio::get_global_audio_manager;
use game_engine::common::bit_flags::create_model_condition_flags;
#[cfg(test)]
use generals_presentation::drawable_state::DrawableModuleState;
pub use generals_presentation::drawable_archive::{
    BasicDrawableArchive, CustomAmbientArchive, DrawableModuleArchive, DynamicAudioOverrideArchive,
    Matrix3x4Archive,
};

fn vector3_to_color_bits(color: Vector3) -> i32 {
    // C++ xferColor encodes as ARGB i32. Convert from Vector3 (r,g,b 0-1) to ARGB.
    let r = (color.x.clamp(0.0, 1.0) * 255.0) as u32;
    let g = (color.y.clamp(0.0, 1.0) * 255.0) as u32;
    let b = (color.z.clamp(0.0, 1.0) * 255.0) as u32;
    (0xFF << 24 | r << 16 | g << 8 | b) as i32
}

fn color_bits_to_vector3(bits: i32) -> Vector3 {
    let bits = bits as u32;
    Vector3::new(
        ((bits >> 16) & 0xFF) as f32 / 255.0,
        ((bits >> 8) & 0xFF) as f32 / 255.0,
        (bits & 0xFF) as f32 / 255.0,
    )
}

fn matrix_to_archive(matrix: &Matrix4) -> Matrix3x4Archive {
    [
        matrix.elements[0],
        matrix.elements[1],
        matrix.elements[2],
    ]
}

fn matrix_from_archive(archive: Matrix3x4Archive) -> Matrix4 {
    Matrix4 {
        elements: [
            archive[0],
            archive[1],
            archive[2],
            [0.0, 0.0, 0.0, 1.0],
        ],
    }
}

fn capture_dynamic_audio_overrides(info: &DynamicAudioEventInfo) -> DynamicAudioOverrideArchive {
    DynamicAudioOverrideArchive {
        loop_flag: info
            .was_loop_flag_overridden()
            .then(|| (info.audio_event_info.control & game_engine::common::audio::audio_event_rts::AC_LOOP) != 0),
        loop_count: info
            .was_loop_count_overridden()
            .then_some(info.audio_event_info.loop_count),
        volume: info
            .was_volume_overridden()
            .then_some(info.audio_event_info.volume),
        min_volume: info
            .was_min_volume_overridden()
            .then_some(info.audio_event_info.min_volume),
        min_range: info
            .was_min_range_overridden()
            .then_some(info.audio_event_info.min_distance),
        max_range: info
            .was_max_range_overridden()
            .then_some(info.audio_event_info.max_distance),
        priority: info
            .was_priority_overridden()
            .then_some(info.audio_event_info.priority),
    }
}

fn apply_dynamic_audio_overrides(overrides: &DynamicAudioOverrideArchive, info: &mut DynamicAudioEventInfo) {
    if let Some(value) = overrides.loop_flag {
        info.override_loop_flag(value);
    }
    if let Some(value) = overrides.loop_count {
        info.override_loop_count(value);
    }
    if let Some(value) = overrides.volume {
        info.override_volume(value);
    }
    if let Some(value) = overrides.min_volume {
        info.override_min_volume(value);
    }
    if let Some(value) = overrides.min_range {
        info.override_min_range(value);
    }
    if let Some(value) = overrides.max_range {
        info.override_max_range(value);
    }
    if let Some(value) = overrides.priority {
        info.override_priority(value);
    }
}

impl BasicDrawable {
    /// Capture the state owned by C++ Drawable::xfer v7. Runtime-only native
    /// resources, receiving-template ownership, presentation residuals, and
    /// live audio objects are deliberately outside this continuation.
    pub fn capture_archive(&self) -> Result<BasicDrawableArchive, String> {
        let mut modules = Vec::new();
        for module_type in 0..2u16 {
            for module in &self.model.draw_modules {
                if module.drawable_module_type_index() != module_type as usize {
                    continue;
                }
                let Some(identifier) = module.snapshot_module_identifier() else {
                    continue;
                };
                let Some(state) = module.capture_module_state()? else {
                    continue;
                };
                if state.module_type_index() != module_type || !state.is_valid() {
                    return Err(format!("invalid drawable module continuation for {identifier}"));
                }
                modules.push(DrawableModuleArchive {
                    identifier: identifier.to_owned(),
                    state,
                });
            }
        }

        let custom_ambient = if self.ambient.custom_off {
            CustomAmbientArchive::Silence
        } else if let Some(info) = self.ambient.dynamic_info.as_ref() {
            CustomAmbientArchive::Custom {
                base_name: self
                    .ambient.base_name
                    .clone()
                    .unwrap_or_else(|| info.get_original_name().to_string()),
                overrides: capture_dynamic_audio_overrides(info),
            }
        } else {
            CustomAmbientArchive::None
        };

        Ok(BasicDrawableArchive {
            drawable_id: self.id.0,
            model_condition_bits: (0..self.model.model_condition_flags.size())
                .map(|index| self.model.model_condition_flags.test(index))
                .collect(),
            transform: matrix_to_archive(&Matrix4::translation(self.pose.position).mul(&self.pose.base_transform)),
            selection_flash_envelope: self.tint.selection_flash_envelope.clone(),
            tint_envelope: self.tint.envelope.clone(),
            terrain_decal_type: self.decal.kind,
            explicit_opacity: self.opacity.explicit_opacity,
            stealth_opacity: self.opacity.stealth_opacity,
            effective_stealth_opacity: self.opacity.effective_stealth_opacity,
            decal_opacity_fade_target: self.decal.opacity_fade_target,
            decal_opacity_fade_rate: self.decal.opacity_fade_rate,
            decal_opacity: self.decal.opacity,
            object_id: self.object_id.unwrap_or(0),
            status_bits: self.status.bits,
            tint_status_bits: self.tint.status.bits,
            prev_tint_status_bits: self.tint.previous_status.bits,
            fade_mode: self.fade.mode(),
            time_elapsed_fade: self.fade.elapsed(),
            time_to_fade: self.fade.duration(),
            loco_info: self.loco_info.clone().map(|mut info| {
                // DrawableLocoInfo::xfer does not persist the modulator pair.
                // Canonicalize them away so typed restore cannot resurrect
                // state the native continuation would have dropped.
                info.yaw_modulator = 0.0;
                info.pitch_modulator = 0.0;
                info
            }),
            modules,
            flash_count: self.tint.flash_count,
            flash_color_argb: vector3_to_color_bits(self.tint.flash_color),
            hidden: self.visibility.hidden,
            hidden_by_stealth: self.visibility.hidden_by_stealth,
            second_material_pass_opacity: self.opacity.second_material_pass_opacity,
            instance_transform: matrix_to_archive(&self.pose.instance_transform),
            instance_scale: self.pose.instance_scale,
            shroud_status_object_id: self.drawable_info.shroud_status_object_id,
            expiration_frame: self.expiration_frame,
            icons: self
                .icon_info
                .as_deref()
                .map(IconInfo::capture_archive)
                .transpose()?
                .unwrap_or_default(),
            ambient_sound_enabled: self.ambient.enabled,
            ambient_sound_enabled_from_script: self.ambient.enabled_from_script,
            custom_ambient,
        })
    }

    /// Apply a typed continuation in the same order as `Drawable::xfer` v7.
    pub fn apply_archive(
        &mut self,
        archive: &BasicDrawableArchive,
        receiving_audio_device: Option<
            &std::sync::Arc<std::sync::Mutex<game_engine::common::audio::AudioManager>>,
        >,
        native_receiving_context: bool,
        icon_content: DrawableIconContent<'_>,
    ) -> Result<(), String> {
        self.id = DrawableId(archive.drawable_id);
        self.drawable_info.set_drawable_id(archive.drawable_id);

        let mut flags = create_model_condition_flags();
        for (index, value) in archive.model_condition_bits.iter().copied().enumerate() {
            if index < flags.size() {
                flags.set(index, value);
            }
        }
        self.replace_model_condition_flags(flags, true);

        let mut transform = matrix_from_archive(archive.transform);
        self.pose.position = Vector3::new(
            transform.elements[0][3],
            transform.elements[1][3],
            transform.elements[2][3],
        );
        transform.elements[0][3] = 0.0;
        transform.elements[1][3] = 0.0;
        transform.elements[2][3] = 0.0;
        self.pose.base_transform = transform;

        self.tint.selection_flash_envelope = archive.selection_flash_envelope.clone();
        self.tint.envelope = archive.tint_envelope.clone();

        self.set_terrain_decal(archive.terrain_decal_type);
        self.opacity.explicit_opacity = archive.explicit_opacity;
        self.opacity.stealth_opacity = archive.stealth_opacity;
        self.opacity.effective_stealth_opacity = archive.effective_stealth_opacity;
        self.decal.opacity_fade_target = archive.decal_opacity_fade_target;
        self.decal.opacity_fade_rate = archive.decal_opacity_fade_rate;
        self.decal.opacity = archive.decal_opacity;
        self.object_id = (archive.object_id != 0).then_some(archive.object_id);

        self.status.bits = archive.status_bits;
        self.tint.status.bits = archive.tint_status_bits;
        self.tint.previous_status.bits = archive.prev_tint_status_bits;
        self.fade = generals_presentation::fade::DrawableFade::restore(archive.fade_mode, archive.time_elapsed_fade, archive.time_to_fade);
        self.loco_info = archive.loco_info.clone();

        // Drawable::xferDrawableModules walks bucket 0 then bucket 1. Unknown
        // saved modules are ignored, matching the positional block skip.
        for module_type in 0..2u16 {
            for module_archive in archive
                .modules
                .iter()
                .filter(|module| module.state.module_type_index() == module_type)
            {
                let Some(module) = self.model.draw_modules.iter_mut().find(|module| {
                    module.drawable_module_type_index() == module_type as usize
                        && module.snapshot_module_identifier() == Some(module_archive.identifier.as_str())
                }) else {
                    continue;
                };
                module.restore_module_state(&module_archive.state)?;
            }
        }

        // The positional stream carries stealth look here, then resets it to
        // None before returning. Omit the dead value and preserve the result.
        self.opacity.stealth_look = StealthLook::None;
        self.tint.flash_count = archive.flash_count;
        self.tint.flash_color = color_bits_to_vector3(archive.flash_color_argb);
        self.visibility.hidden = archive.hidden;
        self.visibility.hidden_by_stealth = archive.hidden_by_stealth;
        self.opacity.second_material_pass_opacity = archive.second_material_pass_opacity;
        self.pose.instance_transform = matrix_from_archive(archive.instance_transform);
        self.pose.instance_scale = archive.instance_scale;
        self.drawable_info.shroud_status_object_id = archive.shroud_status_object_id;
        self.expiration_frame = archive.expiration_frame;

        self.icon_info = IconInfo::from_archive(&archive.icons, icon_content)?.map(Box::new);

        if self.visibility.hidden || self.visibility.hidden_by_stealth {
            self.update_hidden_status();
        }
        if let Some(device) = receiving_audio_device {
            let mut audio = device
                .lock()
                .map_err(|_| "receiving drawable audio manager poisoned".to_string())?;
            self.stop_ambient_sound_with_audio(&mut audio);
        } else if !native_receiving_context {
            self.stop_ambient_sound();
        }

        self.ambient.enabled = archive.ambient_sound_enabled;
        self.ambient.enabled_from_script = archive.ambient_sound_enabled_from_script;

        match &archive.custom_ambient {
            CustomAmbientArchive::None => {
                self.ambient.custom_off = false;
                self.ambient.base_name = None;
                self.ambient.dynamic_info = None;
                self.ambient.base_resolved = false;
            }
            CustomAmbientArchive::Silence => {
                self.ambient.custom_off = true;
                self.ambient.base_name = None;
                self.ambient.dynamic_info = None;
                self.ambient.base_resolved = false;
            }
            CustomAmbientArchive::Custom { base_name, overrides } => {
                self.ambient.custom_off = false;
                let compatibility_manager =
                    if receiving_audio_device.is_none() && !native_receiving_context {
                        get_global_audio_manager()
                    } else {
                        None
                    };
                let base = if let Some(device) = receiving_audio_device {
                    device
                        .lock()
                        .map_err(|_| "receiving drawable audio manager poisoned".to_string())?
                        .find_audio_event_info(base_name)
                } else if !native_receiving_context {
                    match compatibility_manager.as_ref() {
                        Some(manager) => manager
                            .lock()
                            .map_err(|_| "ambient audio catalog lock poisoned".to_string())?
                            .find_audio_event_info(base_name),
                        None => None,
                    }
                } else {
                    None
                };

                let mut custom_info = base
                    .as_deref()
                    .map(DynamicAudioEventInfo::from_base_info)
                    .unwrap_or_default();
                let customized_name = format!(" CUSTOM {} {}", self.id.0 as i32, base_name);
                custom_info.override_audio_name(&customized_name);
                apply_dynamic_audio_overrides(overrides, &mut custom_info);

                if base.is_some() || native_receiving_context {
                    if !native_receiving_context {
                        if let Some(manager) = compatibility_manager.as_ref() {
                            manager
                                .lock()
                                .map_err(|_| "ambient audio catalog lock poisoned".to_string())?
                                .register_audio_event_info(
                                    custom_info.get_audio_event_info().clone(),
                                );
                        }
                    }
                    self.ambient.base_name = Some(base_name.clone());
                    self.ambient.dynamic_info = Some(custom_info);
                    self.ambient.base_resolved = base.is_some();
                } else {
                    self.ambient.base_name = None;
                    self.ambient.dynamic_info = None;
                    self.ambient.base_resolved = false;
                }
            }
        }

        self.reset_volatile_shroud_state();
        Ok(())
    }

    pub(crate) fn load_post_process_with_audio(
        &mut self,
        time_of_day: Option<TimeOfDay>,
        locality: &game_engine::common::audio::AudioSubmissionLocality,
        audio: Option<(
            &mut game_engine::common::audio::AudioManager,
            &game_engine::common::audio::AudioInstance,
        )>,
        receiving_object_transform: Option<glam::Mat4>,
    ) -> Result<(), String> {
        // C++ Drawable.cpp:5400-5403 restores the receiving Object matrix
        // before audio. The host supplies that matrix explicitly; this path
        // must never resolve a same-ID object through OBJECT_REGISTRY.
        if let Some(transform) = receiving_object_transform {
            let transform = Matrix4::from_glam(transform);
            self.pose.position = Vector3::new(
                transform.elements[0][3],
                transform.elements[1][3],
                transform.elements[2][3],
            );
            let mut rotation = transform;
            rotation.elements[0][3] = 0.0;
            rotation.elements[1][3] = 0.0;
            rotation.elements[2][3] = 0.0;
            self.pose.base_transform = rotation;
        }

        if let (Some(tod), Some((audio, instance))) = (time_of_day, audio) {
            if self.ambient.enabled && self.ambient.enabled_from_script {
                self.start_ambient_sound_current_state_with_audio(
                    true, tod, audio, instance, locality,
                )?;
            } else {
                self.stop_ambient_sound_with_audio(audio);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn populated_source() -> BasicDrawable {
        let mut drawable = BasicDrawable::new(DrawableId(44));
        drawable.pose.position = Vector3::new(9.0, 8.0, 7.0);
        drawable.pose.base_transform = Matrix4::rotation_z(0.25);
        drawable.pose.instance_transform = Matrix4::rotation_x(0.125);
        drawable.pose.instance_scale = 1.75;
        drawable.opacity.explicit_opacity = 0.8;
        drawable.opacity.stealth_opacity = 0.6;
        drawable.opacity.effective_stealth_opacity = 0.5;
        drawable.decal.opacity = 0.4;
        drawable.decal.opacity_fade_target = 0.3;
        drawable.decal.opacity_fade_rate = 0.2;
        drawable.status.bits = 0x1234;
        drawable.tint.status.bits = 0x2345;
        drawable.tint.previous_status.bits = 0x3456;
        drawable.fade = generals_presentation::fade::DrawableFade::restore(FadingMode::FadingOut, 11, 12);
        drawable.tint.flash_count = 13;
        drawable.tint.flash_color = Vector3::new(0.25, 0.5, 0.75);
        drawable.visibility.hidden = true;
        drawable.visibility.hidden_by_stealth = true;
        drawable.opacity.second_material_pass_opacity = 0.15;
        drawable.drawable_info.shroud_status_object_id = 77;
        drawable.expiration_frame = Some(99);
        drawable.ambient.enabled = true;
        drawable.ambient.enabled_from_script = true;
        drawable.tint.selection_flash_envelope = Some(TintEnvelope {
            attack_rate: Vector3::new(1.0, 0.0, 0.0),
            decay_rate: Vector3::new(0.0, 1.0, 0.0),
            peak_color: Vector3::new(0.0, 0.0, 1.0),
            current_color: Vector3::new(0.5, 0.5, 0.5),
            sustain_counter: 5,
            state: EnvelopeState::Sustain,
            is_effective: true,
        });
        drawable.loco_info = Some(LocoInfo {
            pitch: 1.0,
            pitch_rate: 2.0,
            roll: 3.0,
            roll_rate: 4.0,
            yaw: 5.0,
            acceleration_pitch: 6.0,
            acceleration_pitch_rate: 7.0,
            acceleration_roll: 8.0,
            acceleration_roll_rate: 9.0,
            overlap_z_velocity: 10.0,
            overlap_z: 11.0,
            wobble: 12.0,
            yaw_modulator: 13.0,
            pitch_modulator: 14.0,
            wheel_info: WheelInfo {
                front_left_height_offset: 1.0,
                front_right_height_offset: 2.0,
                rear_left_height_offset: 3.0,
                rear_right_height_offset: 4.0,
                wheel_angle: 5.0,
                frames_airborne_counter: 6,
                frames_airborne: 7,
            },
        });
        drawable.set_object_id(Some(73));
        drawable
    }

    fn attach_module_fixture(drawable: &mut BasicDrawable) {
        use game_engine::common::thing::module::{BaseModuleData, ModuleDataHandle};
        use game_engine::common::thing::draw_module_data::{
            W3DDefaultDrawModuleData, W3DRopeDrawModuleData,
        };
        use gamelogic::object::draw::{W3DDefaultDraw, W3DRopeDraw};
        use crate::drawable::update::SwayClientUpdateModule;

        drawable.add_draw_module(Box::new(LogicDrawModuleSnapshotAdapter::draw_module(
            "ModuleTag_Default",
            Box::new(W3DDefaultDraw::new(W3DDefaultDrawModuleData::new())),
        )));
        drawable.add_draw_module(Box::new(LogicDrawModuleSnapshotAdapter::draw_module(
            "ModuleTag_Rope",
            Box::new(W3DRopeDraw::new(W3DRopeDrawModuleData::new())),
        )));
        drawable.add_draw_module(Box::new(LogicDrawModuleSnapshotAdapter::client_update_module(
            "ModuleTag_Sway",
            Box::new(SwayClientUpdateModule::new_with_module_data(
                11,
                ModuleDataHandle::new(BaseModuleData::new()),
                73,
            )),
        )));
    }

    #[test]
    fn typed_module_archive_matches_native_restore_across_drawable_buckets() {
        use generals_presentation::drawable_state::{RopeDrawState, SwayUpdateState};

        let mut source = populated_source();
        attach_module_fixture(&mut source);
        let default_archive = source.capture_archive().unwrap();
        assert_eq!(default_archive.modules.len(), 2);
        assert_eq!(default_archive.modules[0].identifier, "ModuleTag_Rope");
        assert_eq!(default_archive.modules[1].identifier, "ModuleTag_Sway");

        let mut expected = default_archive;
        expected.modules[0].state = DrawableModuleState::Rope(RopeDrawState {
            cur_len: 7.5,
            max_len: 23.0,
            width: 0.75,
            cur_speed: 1.5,
            max_speed: 2.5,
            accel: 0.35,
            wobble_len: 1.25,
            wobble_amp: 0.5,
            wobble_rate: 0.25,
            cur_wobble_phase: 0.75,
            cur_z_offset: 4.25,
            color: [17, 73, 230],
        });
        expected.modules[1].state = DrawableModuleState::Sway(SwayUpdateState {
            cur_value: 1.25,
            cur_angle: -0.5,
            cur_delta: 0.125,
            cur_angle_limit: 0.75,
            lean_angle: -0.25,
            cur_version: 7,
            swaying: true,
        });
        source
            .apply_archive(&expected, None, false, DisabledIconContent::Compatibility)
            .unwrap();
        assert_eq!(source.capture_archive().unwrap(), expected);

        let mut archive = expected.clone();
        let mut unknown = archive.modules[0].clone();
        unknown.identifier = "UnknownDrawModule".to_owned();
        archive.modules.insert(0, unknown);
        let mut restored = BasicDrawable::new(DrawableId(1));
        attach_module_fixture(&mut restored);
        restored
            .apply_archive(&archive, None, true, DisabledIconContent::Compatibility)
            .unwrap();
        assert_eq!(restored.capture_archive().unwrap(), expected);
    }

    #[test]
    fn absent_custom_ambient_is_distinct_from_silenced_ambient() {
        let mut source = BasicDrawable::new(DrawableId(3));
        source.ambient.custom_off = true;
        let archive = source.capture_archive().unwrap();
        assert_eq!(archive.custom_ambient, CustomAmbientArchive::Silence);

        let mut restored = BasicDrawable::new(DrawableId(1));
        restored
            .apply_archive(&archive, None, false, DisabledIconContent::Compatibility)
            .unwrap();
        assert!(restored.ambient.custom_off);
        assert_eq!(
            restored.capture_archive().unwrap().custom_ambient,
            CustomAmbientArchive::Silence
        );
    }
}
