//! C++ wander and panic waypoint continuations.
use crate::pathfinding::PATHFIND_CELL_SIZE_F;
use glam::{Vec2, Vec3};
use serde::{Deserialize, Serialize};
use std::convert::Infallible;

/// C++ `AIPanicState` plus its `AIFollowWaypointPathState` continuation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PanicRuntime {
    /// C++ `m_currentWaypoint` identity, restored against the active terrain.
    pub current_waypoint_id: u32,
    /// C++ `m_priorWaypoint` identity (`INVALID_WAYPOINT_ID` is None).
    pub prior_waypoint_id: Option<u32>,
    /// C++ `m_groupOffset` (2D, in terrain XY coordinates).
    pub group_offset: Vec2,
    /// C++ `m_angle`; retained even though `ROTATE_OFFSETS` is disabled.
    pub angle: f32,
    /// C++ `m_framesSleeping`.
    pub frames_sleeping: i32,
    /// C++ `m_appendGoalPosition`.
    pub append_goal_position: bool,
    /// C++ `AIPanicState::m_waitFrames`.
    pub wait_frames: i32,
    /// C++ `AIPanicState::m_timer`.
    pub timer: i32,
    /// C++ `AIInternalMoveToState::m_goalLayer` for the current waypoint.
    /// This is a pathfinding layer ordinal (GROUND=1, WALL=15), not an
    /// Object movement field.
    pub goal_layer: u8,
    /// C++ `AIInternalMoveToState::m_blockedRepathTimestamp`.
    pub blocked_repath_timestamp: u32,
}

impl PanicRuntime {
    pub fn new(current_waypoint_id: u32, group_offset: Vec2, object_id: u32) -> Self {
        Self {
            current_waypoint_id,
            prior_waypoint_id: None,
            group_offset,
            angle: 0.0,
            frames_sleeping: 0,
            append_goal_position: false,
            wait_frames: repulsor_scan_interval(object_id),
            timer: 0,
            goal_layer: 1,
            blocked_repath_timestamp: 0,
        }
    }
}

/// C++ staggers repulsor checks by the Object ID.
pub fn repulsor_scan_interval(object_id: u32) -> i32 {
    10 + (object_id & 0x7) as i32
}

/// Move states scan immediately when the timer starts at zero.
pub fn step_repulsor_timer(can_be_repulsed: bool, timer: i32, wait_frames: i32) -> (i32, bool) {
    if !can_be_repulsed {
        return (timer, false);
    }
    let timer = timer - 1;
    if timer < 0 {
        (wait_frames, true)
    } else {
        (timer, false)
    }
}

/// C++ chooses each offset independently using the driving object's RNG.
pub fn sample_wander_group_offset(width: f32, mut random: impl FnMut(i32, i32) -> i32) -> Vec2 {
    if width <= 0.0 {
        return Vec2::ZERO;
    }
    let delta = ((width + 0.5).floor() as i32).max(1);
    let x = random(-delta, delta) as f32 * PATHFIND_CELL_SIZE_F;
    let y = random(-delta, delta) as f32 * PATHFIND_CELL_SIZE_F;
    Vec2::new(x, y)
}

impl super::WanderInPlace {
    pub fn new(origin: Vec3, hop: Vec3, object_id: u32) -> Self {
        Self {
            origin,
            hop,
            timer: 0,
            wait_frames: repulsor_scan_interval(object_id),
        }
    }

    pub fn tick_repulsor_timer(&mut self, can_be_repulsed: bool) -> bool {
        let (timer, scan) = step_repulsor_timer(can_be_repulsed, self.timer, self.wait_frames);
        self.timer = timer;
        scan
    }
}

/// C++ `AIWanderInPlaceState` draws two offsets around its fixed origin.
pub fn sample_wander_in_place_offset(
    radius: Option<f32>,
    mut draw: impl FnMut(i32, i32) -> i32,
) -> Vec2 {
    match try_sample_wander_in_place_offset(radius, |min, max| Ok::<_, Infallible>(draw(min, max)))
    {
        Ok(offset) => offset,
        Err(never) => match never {},
    }
}

/// Use the selected locomotor's radius, with three cells for no locomotor.
pub fn try_sample_wander_in_place_offset<E>(
    radius: Option<f32>,
    mut draw: impl FnMut(i32, i32) -> Result<i32, E>,
) -> Result<Vec2, E> {
    let delta = radius.map_or(3, |radius| {
        ((radius / PATHFIND_CELL_SIZE_F) + 0.5).floor() as i32
    });
    let x = draw(-delta, delta)? as f32 * PATHFIND_CELL_SIZE_F;
    let y = draw(-delta, delta)? as f32 * PATHFIND_CELL_SIZE_F;
    Ok(Vec2::new(x, y))
}

impl super::UnitAiState {
    pub fn panic(&self) -> Option<&PanicRuntime> {
        self.panic.as_deref()
    }

    pub fn panic_mut(&mut self) -> Option<&mut PanicRuntime> {
        self.panic.as_deref_mut()
    }

    pub fn set_panic(&mut self, panic: Option<PanicRuntime>) {
        super::set_continuation(&mut self.panic, panic);
    }

    pub fn take_panic(&mut self) -> Option<PanicRuntime> {
        self.panic.take().map(|state| *state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panic_updates_reuse_storage_and_keep_the_saved_shape() {
        let mut unit = super::super::UnitAiState::default();
        let mut panic = PanicRuntime::new(4, Vec2::X, 5);
        unit.set_panic(Some(panic));
        let location = std::ptr::from_ref(unit.panic().unwrap());
        panic.current_waypoint_id = 9;
        unit.set_panic(Some(panic));
        assert_eq!(std::ptr::from_ref(unit.panic().unwrap()), location);
        let encoded = serde_json::to_value(&unit).unwrap();
        assert_eq!(encoded["panic"], serde_json::to_value(panic).unwrap());
        assert_eq!(unit.take_panic(), Some(panic));
        assert!(unit.panic_mut().is_none());
    }

    #[test]
    fn wander_in_place_distinguishes_zero_radius_from_missing_locomotor() {
        let mut default_calls = Vec::new();
        let offset = sample_wander_in_place_offset(None, |min, max| {
            default_calls.push((min, max));
            if default_calls.len() == 1 { min } else { max }
        });
        assert_eq!(default_calls, [(-3, 3), (-3, 3)]);
        assert_eq!(offset, Vec2::new(-30.0, 30.0));

        let mut zero_calls = Vec::new();
        assert_eq!(
            sample_wander_in_place_offset(Some(0.0), |min, max| {
                zero_calls.push((min, max));
                0
            }),
            Vec2::ZERO,
        );
        assert_eq!(zero_calls, [(0, 0), (0, 0)]);
    }

    #[test]
    fn wander_in_place_stops_on_the_first_rejected_draw() {
        let mut calls = Vec::new();
        let offset = try_sample_wander_in_place_offset(Some(15.0), |min, max| {
            calls.push((min, max));
            Err("owner unavailable")
        });
        assert_eq!(offset, Err("owner unavailable"));
        assert_eq!(calls, [(-2, 2)]);
    }
}
