
/// Advance a discrete AnimMode clip by `speed` frames (HLOD frame-rate multiplier).
/// `direction` is +1 forward / -1 reverse; only `LoopPingPong` flips it.
fn advance_anim_mode(
    mode: AnimMode,
    frame: i32,
    num_frames: i32,
    steps: i32,
    mut direction: i32,
) -> (i32, bool, i32) {
    if direction == 0 {
        direction = 1;
    }
    if num_frames <= 0 || steps <= 0 {
        let complete = matches!(mode, AnimMode::Once | AnimMode::OnceBackwards)
            && match mode {
                AnimMode::Once => frame >= num_frames.saturating_sub(1),
                AnimMode::OnceBackwards => frame <= 0,
                _ => false,
            };
        return (frame, complete, direction);
    }

    let last = num_frames.saturating_sub(1);
    let mut current = frame;
    let mut complete = false;
    for _ in 0..steps {
        match mode {
            AnimMode::Loop => {
                // C++ animobj.cpp ANIM_MODE_LOOP wraps by subtracting N-1,
                // so the last frame is transient and the period is N-1.
                current += 1;
                if current >= last {
                    current -= last;
                }
                if current >= last {
                    current = 0;
                }
                complete = false;
            }
            AnimMode::LoopPingPong => {
                // C++ ANIM_MODE_LOOP_PINGPONG: reflect overflow and flip direction.
                if direction >= 0 {
                    current += 1;
                    if current >= last {
                        current = last * 2 - current;
                        if current >= last {
                            current = last;
                        }
                        direction = -1;
                    }
                } else {
                    current -= 1;
                    if current < 0 {
                        current = -current;
                        if current >= last {
                            current = 0;
                        }
                        direction = 1;
                    }
                }
                current = current.clamp(0, last);
                complete = false;
            }
            AnimMode::LoopBackwards => {
                // C++ animobj.cpp ANIM_MODE_LOOP_BACKWARDS wraps by adding
                // N-1: from frame 0 the clip jumps to N-2, not N-1.
                current -= 1;
                if current < 0 {
                    current += last;
                }
                if current < 0 {
                    current = last;
                }
                complete = false;
            }
            AnimMode::Manual => {
                complete = false;
            }
            AnimMode::Once => {
                if current < last {
                    current += 1;
                    complete = false;
                } else {
                    complete = true;
                }
            }
            AnimMode::OnceBackwards => {
                if current > 0 {
                    current -= 1;
                    complete = false;
                } else {
                    complete = true;
                }
            }
        }
    }
    (current, complete, direction)
}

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

    fn tick_animation_with_speed(&mut self) {
        // Pause and scrubbing both surface as ANIM_MODE_MANUAL on the HLOD
        // (C++ setPauseAnimation / setAnimationFrame); MANUAL never advances
        // and accumulates nothing, so resuming picks up where the clip froze.
        if self.current_anim_mode == AnimMode::Manual {
            return;
        }
        let animation = self.current_state().and_then(|state| {
            if self.which_anim_in_cur_state < 0 || state.animations.is_empty() {
                None
            } else {
                Some((self.animation_total_frames(&state).max(1), self.current_anim_mode))
            }
        });
        let Some((num_frames, anim_mode)) = animation else {
            self.current_anim_complete = true;
            return;
        };
        self.current_anim_num_frames = num_frames;
        let speed = if self.current_anim_speed_factor.is_finite() {
            self.current_anim_speed_factor.max(0.0)
        } else {
            1.0
        };
        self.anim_frame_accumulator += speed;
        let steps = self.anim_frame_accumulator.floor() as i32;
        self.anim_frame_accumulator -= steps as Real;
        let (frame, complete, direction) = advance_anim_mode(
            anim_mode,
            self.current_anim_frame,
            self.current_anim_num_frames,
            steps,
            self.anim_direction,
        );
        self.current_anim_frame = frame;
        self.current_anim_complete = complete;
        self.anim_direction = direction;
    }
}
