//! CPP StructureToppleUpdate.cpp194–296. Each returned effect phase is
//! executed immediately by the driving GameLogic after releasing its Object.
use generals_game_domain::math::PortableMath as _;
use super::*;

impl StructureToppleRuntime {
    pub(super) fn prepare_owned_update(
        &mut self,
        frame: u32,
        client_random: &mut RandomState,
    ) -> (bool, Vec<StructureToppleFxEvent>) {
        let due = self.prepare_owned_waiting_fx(frame);
        self.finish_owned_waiting(frame, due, client_random);
        self.prepare_owned_angle_fx()
    }
    pub fn prepare_owned_waiting_fx(&mut self, frame: u32) -> bool {
        if self.state != StructureToppleState::WaitingForStart {
            return false;
        }
        self.queue_owned_burst_fx(frame)
    }
    pub fn finish_owned_waiting(
        &mut self,
        frame: u32,
        burst_due: bool,
        client_random: &mut RandomState,
    ) {
        if self.state != StructureToppleState::WaitingForStart {
            return;
        }
        if burst_due {
            self.finish_owned_burst(frame, client_random);
        }
        if frame >= self.topple_start_frame {
            self.state = StructureToppleState::Toppling;
        }
    }
    pub fn prepare_owned_angle_fx(&mut self) -> (bool, Vec<StructureToppleFxEvent>) {
        let toppling = self.state == StructureToppleState::Toppling;
        if toppling {
            // Original 0.001 constructor angle supplies the initial nudge;
            // there is no velocity kick or minimum acceleration.
            self.topple_velocity += STRUCTURE_TOPPLE_ACCEL_FACTOR
                * self.accumulated_angle.p_sin()
                * (1.0 - self.structural_integrity);
            if self.structural_integrity > 0.0 {
                self.structural_integrity *= self.structural_decay;
                if self.structural_integrity < 0.0 {
                    self.structural_integrity = 0.0;
                }
            }
            self.queue_angle_crossings(
                self.accumulated_angle,
                self.accumulated_angle + self.topple_velocity,
            );
            self.last_polled_angle = self.accumulated_angle + self.topple_velocity;
        }
        (toppling, self.take_pending_fx())
    }
    pub fn advance_owned_angle(&mut self) {
        self.accumulated_angle += self.topple_velocity;
    }
    /// Runs only after the first crushing callback. Final crushing and Done FX
    /// occur before this update's local transform rotation.
    pub fn finish_owned_angle(&mut self, frame: u32) -> bool {
        if self.accumulated_angle < std::f32::consts::FRAC_PI_2 {
            return false;
        }
        self.topple_velocity -= self.accumulated_angle - std::f32::consts::FRAC_PI_2;
        self.accumulated_angle = std::f32::consts::FRAC_PI_2;
        self.state = StructureToppleState::WaitingForDone;
        self.done_frame = frame;
        if !self.done_fx_played {
            self.queue_obj_fx(&self.topple_done_fx.clone());
            self.done_fx_played = true;
        }
        true
    }
    pub fn queue_owned_burst_fx(&mut self, frame: u32) -> bool {
        if frame < self.next_burst_frame {
            return false;
        }
        self.queue_pos_fx(
            &self.topple_delay_fx.clone(),
            self.delay_burst_x,
            self.delay_burst_y,
            self.delay_burst_z,
        );
        true
    }
    pub fn finish_owned_burst(&mut self, frame: u32, client_random: &mut RandomState) {
        self.next_burst_frame = frame.wrapping_add(self.burst_delay_frames(client_random));
    }
    pub(crate) fn queue_owned_toppling_burst(
        &mut self,
        frame: u32,
        client_random: &mut RandomState,
    ) {
        if self.queue_owned_burst_fx(frame) {
            self.finish_owned_burst(frame, client_random);
        }
    }
    pub fn owned_completion_is_due(&self, frame: u32) -> bool {
        self.state == StructureToppleState::WaitingForDone && self.done_frame <= frame
    }
    pub fn complete_owned_update(&mut self, frame: u32) -> bool {
        if self.state == StructureToppleState::WaitingForDone && self.done_frame <= frame {
            self.state = StructureToppleState::Done;
            return true;
        }
        false
    }
}
