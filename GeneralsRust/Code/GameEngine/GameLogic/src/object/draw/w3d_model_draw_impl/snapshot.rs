use crate::object::draw::drawable_archive::DrawableContinuation;
use generals_presentation::drawable_state::{
    BarrelRecoilState, DrawableModuleState, ModelDrawContinuation, SubObjectVisibility,
};

impl W3DModelDraw {
    pub(crate) fn capture_model_draw_state(&self) -> Result<ModelDrawContinuation, String> {
        if let Some(error) = &self.native_state_particle_failure {
            return Err(format!(
                "cannot save failed native state-particle admission: {error}"
            ));
        }

        let recoil = std::array::from_fn(|slot| {
            self.weapon_recoil_info
                .get(slot)
                .into_iter()
                .flatten()
                .take(usize::from(u8::MAX))
                .map(|entry| BarrelRecoilState {
                    phase: entry.phase as u8,
                    shift: entry.shift,
                    recoil_rate: entry.recoil_rate,
                })
                .collect()
        });
        let sub_objects = self
            .sub_object_vec
            .iter()
            .take(usize::from(u8::MAX))
            .map(|entry| SubObjectVisibility {
                name: entry.sub_obj_name.as_str().to_owned(),
                hide: entry.hide,
            })
            .collect();
        let animation_percent =
            (self.which_anim_in_cur_state >= 0 && !self.is_current_transition_state()).then(|| {
                if self.current_anim_num_frames > 1 {
                    self.current_anim_frame as Real / (self.current_anim_num_frames - 1) as Real
                } else {
                    0.0
                }
            });

        Ok(ModelDrawContinuation {
            recoil,
            sub_objects,
            animation_percent,
        })
    }

    pub(crate) fn restore_model_draw_state(&mut self, state: &ModelDrawContinuation) {
        for (entries, saved) in self.weapon_recoil_info.iter_mut().zip(&state.recoil) {
            entries.clear();
            entries.extend(saved.iter().map(|entry| WeaponRecoilInfo {
                phase: RecoilState::from_wire(i32::from(entry.phase)).unwrap_or_default(),
                shift: entry.shift,
                recoil_rate: entry.recoil_rate,
            }));
        }
        self.sub_object_vec.clear();
        self.sub_object_vec
            .extend(state.sub_objects.iter().map(|entry| HideShowSubObjInfo {
                sub_obj_name: AsciiString::from(entry.name.as_str()),
                hide: entry.hide,
            }));

        if let Some(percent) = state.animation_percent {
            self.apply_saved_animation_percent(percent);
        }
        if !self.sub_object_vec.is_empty() {
            self.update_sub_objects();
        }
    }

    fn apply_saved_animation_percent(&mut self, percent: f32) {
        self.current_anim_frame = if self.current_anim_num_frames > 1 {
            let last = self.current_anim_num_frames - 1;
            let frame = (percent * last as Real).round() as i32;
            frame.clamp(0, last)
        } else {
            0
        };
        self.current_anim_complete = false;
    }
}

impl DrawableContinuation for W3DModelDraw {
    fn capture(&self) -> Result<DrawableModuleState, String> {
        self.capture_model_draw_state()
            .map(DrawableModuleState::Model)
    }

    fn restore(&mut self, state: &DrawableModuleState) -> Result<(), String> {
        let DrawableModuleState::Model(state) = state else {
            return Err("expected model draw continuation".to_owned());
        };
        self.restore_model_draw_state(state);
        Ok(())
    }
}

impl Snapshotable for W3DModelDraw {
    fn crc(&self, xfer: &mut dyn Xfer) -> Result<(), String> {
        let _ = xfer;
        // C++ W3DModelDraw::crc only extends DrawModule::crc; it does not hash
        // the versioned W3DModelDraw::xfer payload.
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn Xfer) -> Result<(), String> {
        // C++ factory failure is fatal. A recoverably failed Rust admission
        // cannot claim a usable native continuation or write a partial block.
        if xfer.is_writing() {
            if let Some(error) = &self.native_state_particle_failure {
                return Err(format!(
                    "cannot save failed native state-particle admission: {error}"
                ));
            }
        }
        // C++ parity: W3DModelDraw::xfer (version 2) serializes recoil vectors,
        // sub-object visibility list, and optional animation frame payload.
        const CURRENT_VERSION: XferVersion = 2;
        let mut version = CURRENT_VERSION;
        xfer.xfer_version(&mut version, CURRENT_VERSION)
            .map_err(|e| e.to_string())?;
        // DrawModule::xfer -> DrawableModule::xfer -> Module::xfer. Each is
        // version 1 and writes nothing else (DrawModule.cpp:27, Module.cpp:188).
        let mut draw_version: XferVersion = 1;
        xfer.xfer_version(&mut draw_version, 1)
            .map_err(|e| e.to_string())?;
        let mut drawable_module_version: XferVersion = 1;
        xfer.xfer_version(&mut drawable_module_version, 1)
            .map_err(|e| e.to_string())?;
        let mut module_version: XferVersion = 1;
        xfer.xfer_version(&mut module_version, 1)
            .map_err(|e| e.to_string())?;
        for slot in 0..WEAPONSLOT_COUNT {
            let mut recoil_info_count = self
                .weapon_recoil_info
                .get(slot)
                .map(|entries| entries.len())
                .unwrap_or_default()
                .min(u8::MAX as usize) as u8;
            xfer.xfer_unsigned_byte(&mut recoil_info_count)
                .map_err(|e| e.to_string())?;

            if xfer.is_writing() {
                if let Some(entries) = self.weapon_recoil_info.get(slot) {
                    for entry in entries.iter().take(recoil_info_count as usize) {
                        let mut state_value = entry.phase as i32;
                        let mut shift = entry.shift;
                        let mut recoil_rate = entry.recoil_rate;
                        xfer.xfer_int(&mut state_value).map_err(|e| e.to_string())?;
                        xfer.xfer_real(&mut shift).map_err(|e| e.to_string())?;
                        xfer.xfer_real(&mut recoil_rate)
                            .map_err(|e| e.to_string())?;
                    }
                }
            } else {
                if let Some(entries) = self.weapon_recoil_info.get_mut(slot) {
                    entries.clear();
                    for _ in 0..recoil_info_count {
                        let mut state_value = 0i32;
                        let mut shift = 0.0f32;
                        let mut recoil_rate = 0.0f32;
                        xfer.xfer_int(&mut state_value).map_err(|e| e.to_string())?;
                        xfer.xfer_real(&mut shift).map_err(|e| e.to_string())?;
                        xfer.xfer_real(&mut recoil_rate)
                            .map_err(|e| e.to_string())?;
                        entries.push(WeaponRecoilInfo {
                            phase: RecoilState::from_wire(state_value).unwrap_or_default(),
                            shift,
                            recoil_rate,
                        });
                    }
                }
            }
        }

        let mut sub_object_count = self.sub_object_vec.len().min(u8::MAX as usize) as u8;
        xfer.xfer_unsigned_byte(&mut sub_object_count)
            .map_err(|e| e.to_string())?;
        if xfer.is_writing() {
            for sub_obj in self.sub_object_vec.iter().take(sub_object_count as usize) {
                let mut sub_obj_name = sub_obj.sub_obj_name.as_str().to_string();
                let mut hide = sub_obj.hide;
                xfer.xfer_ascii_string(&mut sub_obj_name)
                    .map_err(|e| e.to_string())?;
                xfer.xfer_bool(&mut hide).map_err(|e| e.to_string())?;
            }
        } else {
            self.sub_object_vec.clear();
            for _ in 0..sub_object_count {
                let mut sub_obj_name = String::new();
                let mut hide = false;
                xfer.xfer_ascii_string(&mut sub_obj_name)
                    .map_err(|e| e.to_string())?;
                xfer.xfer_bool(&mut hide).map_err(|e| e.to_string())?;
                self.sub_object_vec.push(HideShowSubObjInfo {
                    sub_obj_name: AsciiString::from(sub_obj_name.as_str()),
                    hide,
                });
            }
        }

        if version >= 2 {
            if xfer.is_writing() {
                let mut animation_payload_present =
                    self.which_anim_in_cur_state >= 0 && !self.is_current_transition_state();
                xfer.xfer_bool(&mut animation_payload_present)
                    .map_err(|e| e.to_string())?;
                if animation_payload_present {
                    let mut mode = self
                        .current_state()
                        .map(|state| anim_mode_to_i32(state.anim_mode))
                        .unwrap_or(0);
                    xfer.xfer_int(&mut mode).map_err(|e| e.to_string())?;

                    let mut percent = if self.current_anim_num_frames > 1 {
                        self.current_anim_frame as Real / (self.current_anim_num_frames - 1) as Real
                    } else {
                        0.0
                    };
                    xfer.xfer_real(&mut percent).map_err(|e| e.to_string())?;
                }
            } else {
                let mut animation_payload_present = false;
                xfer.xfer_bool(&mut animation_payload_present)
                    .map_err(|e| e.to_string())?;
                if animation_payload_present {
                    let mut ignored_mode = 0i32;
                    xfer.xfer_int(&mut ignored_mode)
                        .map_err(|e| e.to_string())?;
                    let mut percent = 0.0f32;
                    xfer.xfer_real(&mut percent).map_err(|e| e.to_string())?;
                    self.apply_saved_animation_percent(percent);
                }
            }
        }

        if xfer.is_reading() && !self.sub_object_vec.is_empty() {
            self.update_sub_objects();
        }

        Ok(())
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        if !self.sub_object_vec.is_empty() {
            self.update_sub_objects();
        }
        Ok(())
    }
}

#[cfg(test)]
#[test]
fn typed_model_snapshot_matches_native_recoil_visibility_and_animation_restore() {
    use game_engine::common::system::xfer_load::XferLoad;
    use game_engine::common::system::xfer_save::XferSave;
    use std::io::Cursor;

    let mut source = W3DModelDraw::new(W3DModelDrawModuleData::new());
    source.weapon_recoil_info[1].push(WeaponRecoilInfo {
        phase: RecoilState::from_wire(2).unwrap(),
        shift: 2.5,
        recoil_rate: 0.25,
    });
    source.sub_object_vec.push(HideShowSubObjInfo {
        sub_obj_name: AsciiString::from("BARREL"),
        hide: true,
    });
    source.which_anim_in_cur_state = 0;
    source.current_anim_num_frames = 9;
    source.current_anim_frame = 3;
    let archive = source.capture_model_draw_state().unwrap();
    assert_eq!(archive.animation_percent, Some(0.375));

    let mut bytes = Vec::new();
    source
        .xfer(&mut XferSave::new(Cursor::new(&mut bytes), 1))
        .unwrap();

    let mut typed = W3DModelDraw::new(W3DModelDrawModuleData::new());
    let mut native = W3DModelDraw::new(W3DModelDrawModuleData::new());
    for receiving in [&mut typed, &mut native] {
        receiving.which_anim_in_cur_state = 0;
        receiving.current_anim_num_frames = 13;
        receiving.current_anim_complete = true;
    }
    typed.restore_model_draw_state(&archive);
    native
        .xfer(&mut XferLoad::new(Cursor::new(bytes), 1))
        .unwrap();

    assert_eq!(typed.current_anim_frame, 5);
    assert_eq!(typed.current_anim_frame, native.current_anim_frame);
    assert!(!typed.current_anim_complete);
    assert_eq!(
        typed.capture_model_draw_state().unwrap(),
        native.capture_model_draw_state().unwrap()
    );
}
