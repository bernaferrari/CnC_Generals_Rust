

impl W3DModelDraw {
    fn current_natural_duration_ms(&self) -> Real {
        let Some(state) = self.current_state() else {
            return 0.0;
        };
        if self.which_anim_in_cur_state < 0 {
            return 0.0;
        }
        let idx = self.which_anim_in_cur_state as usize;
        state
            .animations
            .get(idx)
            .map(|anim| {
                if anim.natural_duration_ms > 0.0 {
                    anim.natural_duration_ms
                } else {
                    self.current_anim_num_frames.max(1) as Real * MSEC_PER_LOGICFRAME_REAL
                }
            })
            .unwrap_or(0.0)
    }

    fn apply_animation_frame_once(&mut self, frame: i32) {
        // C++ setAnimationFrame returns without writing when whichAnim < 0.
        if self.which_anim_in_cur_state < 0 {
            return;
        }
        // C++ W3DModelDraw.cpp:3797-3806 calls Set_Animation(animHandle, frame)
        // with no mode, and rendobj.h defaults anim_mode to ANIM_MODE_MANUAL:
        // scrubbing pins the clip at that frame until the next state-driven
        // Set_Animation, and MANUAL never reports complete.
        self.current_anim_mode = AnimMode::Manual;
        // One-shot Set_Animation(handle, frame). Do not latch manual_frame.
        self.animation_override.manual_frame = None;
        if self.current_anim_num_frames > 0 {
            self.current_anim_frame = frame.clamp(0, self.current_anim_num_frames - 1);
        } else {
            self.current_anim_frame = frame.max(0);
        }
        self.anim_frame_accumulator = 0.0;
        self.current_anim_complete = false;
    }

    fn apply_cur_anim_duration_multiplier(&mut self, desired_ms: Real) {
        let natural = self.current_natural_duration_ms();
        // C++ returns false and leaves the multiplier alone when either
        // duration is not positive. It does not clear animation-complete.
        if natural > 0.0 && desired_ms > 0.0 {
            self.current_anim_speed_factor = natural / desired_ms;
        }
    }
}
