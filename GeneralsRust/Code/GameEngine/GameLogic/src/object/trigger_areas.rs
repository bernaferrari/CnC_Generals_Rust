//! Polygon membership and the one-frame notification window (Object.cpp:2467-2657).

use super::{ICoord3D, MAX_TRIGGER_AREA_INFOS, PolygonTrigger, UnsignedInt};

#[derive(Default)]
pub(super) struct TriggerAreas {
    position: ICoord3D,
    last_change: Option<UnsignedInt>,
    tracked: Vec<Membership>,
}

struct Membership {
    trigger: PolygonTrigger,
    entered: bool,
    exited: bool,
}

impl TriggerAreas {
    pub(super) fn at(&self, position: ICoord3D) -> bool {
        self.position.x == position.x && self.position.y == position.y
    }

    /// Exits use the previous integer position. The capacity limit only
    /// applies to entries, so a full set of overlapping zones can still exit.
    pub(super) fn move_to(&mut self, position: ICoord3D, now: UnsignedInt) -> usize {
        if self.last_change.is_some_and(|frame| frame != now) {
            self.tracked.retain_mut(|area| {
                area.entered = false;
                !area.exited
            });
            self.last_change = None;
        }

        let mut exits = 0;
        for area in &mut self.tracked {
            if !area.exited && !area.trigger.point_in_trigger_int(&self.position) {
                area.exited = true;
                exits += 1;
            }
        }
        if exits != 0 {
            self.last_change = Some(now);
        }
        self.position = position;
        exits
    }

    pub(super) fn enter_all(&mut self, triggers: &[PolygonTrigger], now: UnsignedInt) -> usize {
        let before = self.tracked.len();
        for trigger in triggers {
            if self.tracked.len() == MAX_TRIGGER_AREA_INFOS {
                break;
            }
            if self
                .tracked
                .iter()
                .any(|area| area.trigger.same_list_node(trigger))
                || !trigger.point_in_trigger_int(&self.position)
            {
                continue;
            }
            self.tracked.push(Membership {
                trigger: trigger.clone(),
                entered: true,
                exited: false,
            });
            self.last_change = Some(now);
        }
        self.tracked.len() - before
    }

    /// Scripts run before object updates and can observe the previous frame.
    pub(super) fn changed_recently(&self, now: UnsignedInt) -> bool {
        self.last_change
            .is_some_and(|frame| now.wrapping_sub(frame) <= 1)
    }

    pub(super) fn entered(&self, trigger: &PolygonTrigger) -> bool {
        self.tracked
            .iter()
            .any(|area| area.entered && area.trigger.same_list_node(trigger))
    }

    pub(super) fn exited(&self, trigger: &PolygonTrigger) -> bool {
        self.tracked
            .iter()
            .any(|area| area.exited && area.trigger.same_list_node(trigger))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(id: i32) -> PolygonTrigger {
        PolygonTrigger::new(
            id,
            format!("zone-{id}").into(),
            vec![
                ICoord3D::new(0, 0, 0),
                ICoord3D::new(10, 0, 0),
                ICoord3D::new(10, 10, 0),
                ICoord3D::new(0, 10, 0),
            ],
        )
    }

    #[test]
    fn full_overlap_exits_once_and_releases_all_slots() {
        let mut areas = TriggerAreas::default();
        let inside = ICoord3D::new(5, 5, 0);
        areas.move_to(inside, 7);
        for id in 1..=MAX_TRIGGER_AREA_INFOS {
            assert_eq!(areas.enter_all(&[square(id as i32)], 7), 1);
        }
        let next = square(99);
        assert_eq!(areas.enter_all(std::slice::from_ref(&next), 7), 0);
        assert_eq!(areas.move_to(ICoord3D::new(20, 5, 0), 8), 0);
        assert_eq!(
            areas.move_to(ICoord3D::new(21, 5, 0), 9),
            MAX_TRIGGER_AREA_INFOS
        );
        assert_eq!(areas.move_to(ICoord3D::new(22, 5, 0), 9), 0);
        assert!(areas.exited(&square(1)));
        assert_eq!(areas.move_to(inside, 10), 0);
        assert!(!areas.exited(&square(1)));
        assert_eq!(areas.enter_all(&[next], 10), 1);
    }

    #[test]
    fn frame_zero_is_a_real_event_and_unassigned_ids_use_names() {
        let mut areas = TriggerAreas::default();
        assert!(!areas.changed_recently(0));
        areas.move_to(ICoord3D::new(5, 5, 0), 0);
        assert_eq!(areas.enter_all(&[square(0)], 0), 1);
        assert_eq!(areas.enter_all(&[square(0)], 0), 0);
        assert_eq!(areas.enter_all(&[square(1)], 0), 1);
        assert!(areas.entered(&square(0)));
        assert!(areas.changed_recently(0));
        assert!(areas.changed_recently(1));
        assert!(!areas.changed_recently(2));
        areas.move_to(ICoord3D::new(6, 5, 0), 2);
        assert!(!areas.entered(&square(0)));
    }
}
