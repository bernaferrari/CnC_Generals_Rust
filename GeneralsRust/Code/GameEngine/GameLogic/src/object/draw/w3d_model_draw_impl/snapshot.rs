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


