//! Polygon membership and the one-frame notification window (Object.cpp:2467-2657).

use super::{ICoord3D, PolygonTrigger, UnsignedInt};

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
