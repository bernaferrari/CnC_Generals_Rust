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

    fn apply_cur_anim_duration_multiplier(&mut self, desired_ms: Real) {
        let natural = self.current_natural_duration_ms();
        // C++ returns false and leaves the multiplier alone when either
        // duration is not positive. It does not clear animation-complete.
        if natural > 0.0 && desired_ms > 0.0 {
            self.current_anim_speed_factor = natural / desired_ms;
        }
    }
}
