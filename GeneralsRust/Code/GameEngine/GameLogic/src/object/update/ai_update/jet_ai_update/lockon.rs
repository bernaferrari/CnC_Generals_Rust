//! JetAIUpdate sneaky targeting offset, dead targeter pruning, and lockon reticle handling.

use super::*;

impl JetAIUpdate {
    pub fn get_sneaky_targeting_offset(&self, offset: &mut Coord3D) -> bool {
        if self.attackers_miss_expire_frame == 0 {
            return false;
        }
        if TheGameLogic::get_frame() >= self.attackers_miss_expire_frame {
            return false;
        }
        let Some((dir_x, dir_y)) = self.with_object(|guard| guard.get_unit_direction_vector_2d())
        else {
            return false;
        };
        offset.x = dir_x * self.data().sneaky_offset_when_attacking;
        offset.y = dir_y * self.data().sneaky_offset_when_attacking;
        offset.z = 0.0;
        true
    }

    pub fn prune_dead_targeters(&mut self) {
        // Wave 309: empty dual-world → no-op.
        if dual_world_registry_unavailable() {
            return;
        }

        // C++ JetAIUpdate.cpp:2079-2095: only erases dead targeter IDs; never
        // clears m_untargetableExpireFrame (cleared only on expiry or explicit
        // remove-targeter).
        if self.targeted_by.is_empty() {
            return;
        }
        self.targeted_by
            .retain(|id| OBJECT_REGISTRY.with_object(*id, |_| ()).is_some());
    }

    pub(super) fn position_lockon(&mut self) {
        let Some(drawable_id) = self.lockon_drawable else {
            return;
        };
        if self.untargetable_expire_frame == 0 {
            if let Some(client) = TheGameClient::get() {
                client.destroy_drawable(drawable_id);
            }
            self.lockon_drawable = None;
            return;
        }

        let now = TheGameLogic::get_frame();
        let remaining = self.untargetable_expire_frame.saturating_sub(now);
        let lockon_time = self.data().lockon_time.max(1);
        let elapsed = lockon_time.saturating_sub(remaining);

        let Some((owner_pos, final_dist)) = self.with_object(|guard| {
            (
                *guard.get_position(),
                guard.get_geometry_info().get_bounding_circle_radius(),
            )
        }) else {
            return;
        };
        let frac = remaining as Real / lockon_time as Real;
        let dist = final_dist + (self.data().lockon_initial_dist - final_dist) * frac;
        let angle = self.data().lockon_angle_spin * frac;

        let mut pos = owner_pos;
        pos.x += angle.cos() * dist;
        pos.y += angle.sin() * dist;

        if let Some(client) = TheGameClient::get() {
            client.set_drawable_position(drawable_id, &pos);
            let dx = owner_pos.x - pos.x;
            let dy = owner_pos.y - pos.y;
            if dx != 0.0 || dy != 0.0 {
                client.set_drawable_orientation(drawable_id, dy.atan2(dx));
            }
        }

        let elapsed_prev = elapsed.saturating_sub(1);
        let elapsed_time_sum_prev = 0.5 * (elapsed_prev as Real) * (elapsed as Real);
        let elapsed_time_sum_curr = elapsed_time_sum_prev + elapsed as Real;
        let factor = self.data().lockon_freq / lockon_time as Real;
        let last_phase = ((factor * elapsed_time_sum_prev) as i32 & 1) != 0;
        let this_phase = ((factor * elapsed_time_sum_curr) as i32 & 1) != 0;

        if last_phase && !this_phase {
            if let Some(audio) = self.audio.clone() {
                let mut lockon_sound = AudioEventRts::with_event_name(
                    audio.misc_audio_ini().lockon_tick_sound.playable_event_name(),
                );
                lockon_sound.set_object_id(self.object_id);
                audio.add_audio_event(&lockon_sound);
            }
            if self.data().lockon_blinky {
                if let Some(client) = TheGameClient::get() {
                    client.set_drawable_hidden(drawable_id, false);
                }
            }
        } else if self.data().lockon_blinky {
            if let Some(client) = TheGameClient::get() {
                client.set_drawable_hidden(drawable_id, true);
            }
        }
    }

    fn build_lockon_drawable_if_necessary(&mut self) {
        if self.untargetable_expire_frame == 0 {
            return;
        }
        let cursor = self.data().lockon_cursor.clone();
        if cursor.is_empty() || self.lockon_drawable.is_some() {
            self.position_lockon();
            return;
        }
        let Some(template) = TheThingFactory::find_template(cursor.as_str())
        else {
            return;
        };
        if let Some(client) = TheGameClient::get() {
            self.lockon_drawable = Some(client.create_drawable(template.as_ref()));
        }
        self.position_lockon();
    }

    pub fn add_targeter(&mut self, id: ObjectID, add: bool) {
        let lockon_time = self.data().lockon_time;
        if lockon_time == 0 {
            return;
        }
        if add {
            if !self.targeted_by.contains(&id) {
                self.targeted_by.push(id);
                if self.untargetable_expire_frame == 0 && self.targeted_by.len() == 1 {
                    self.untargetable_expire_frame =
                        TheGameLogic::get_frame().saturating_add(lockon_time);
                    self.build_lockon_drawable_if_necessary();
                }
            }
        } else if let Some(pos) = self.targeted_by.iter().position(|entry| *entry == id) {
            self.targeted_by.remove(pos);
            if self.targeted_by.is_empty() {
                self.untargetable_expire_frame = 0;
            }
        }
    }

    pub fn is_temporarily_preventing_aim_success(&self) -> bool {
        self.untargetable_expire_frame != 0
            && TheGameLogic::get_frame() < self.untargetable_expire_frame
    }
}
