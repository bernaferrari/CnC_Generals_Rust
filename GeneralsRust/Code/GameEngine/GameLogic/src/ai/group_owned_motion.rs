//! C++ AIGroup speed and center observations from a supplied session's members.
use super::{AiGroup, ObjectId, Real};
use crate::common::Coord3D;

pub(crate) struct GroupMotionMember {
    pub position: Coord3D,
    pub held: bool,
    pub has_ai: bool,
    pub speed: Option<Real>,
}

impl AiGroup {
    /// The callback resolves one canonical member. `needs_speed` is false when
    /// the original cached group speed is clean; callers need not borrow its AI.
    pub(crate) fn motion_with_members(
        &mut self,
        mut member: impl FnMut(ObjectId, bool) -> Result<Option<GroupMotionMember>, String>,
    ) -> Result<(Real, Option<Coord3D>), String> {
        let needs_speed = self.dirty;
        let mut minimum = Real::INFINITY;
        let mut ai_sum = Coord3D::new(0.0, 0.0, 0.0);
        let mut all_sum = Coord3D::new(0.0, 0.0, 0.0);
        let mut ai_count = 0u32;
        let mut all_count = 0u32;
        for &id in &self.member_list {
            let Some(value) = member(id, needs_speed)? else {
                continue;
            };
            if needs_speed {
                if let Some(speed) = value.speed {
                    minimum = minimum.min(speed.max(0.0));
                }
            }
            if value.held {
                continue;
            }
            all_sum.x += value.position.x;
            all_sum.y += value.position.y;
            all_sum.z += value.position.z;
            all_count += 1;
            if value.has_ai {
                ai_sum.x += value.position.x;
                ai_sum.y += value.position.y;
                ai_sum.z += value.position.z;
                ai_count += 1;
            }
        }
        // Publish a recomputed cache only after every admitted lookup succeeded.
        if needs_speed {
            self.speed = if minimum.is_finite() { minimum } else { 0.0 };
            self.dirty = false;
        }
        let (mut center, count) = if ai_count > 0 {
            (ai_sum, ai_count)
        } else {
            (all_sum, all_count)
        };
        let center = if count == 0 {
            None
        } else {
            center.x /= count as Real;
            center.y /= count as Real;
            center.z /= count as Real;
            Some(center)
        };
        Ok((self.speed, center))
    }
}
