//! One completed world shared by the worker and its host. All transitions
//! happen under the existing handoff lock. Notifications can outlive a result.
/// A command or save needs the very next completed world. Reserve it before
/// waiting so a late worker can't reclaim it for another catch-up tick.
#[derive(Clone, Copy, PartialEq, Eq)]
enum HostReservation {
    None,
    /// A poll lost the race with catch-up. Hold the next result for the
    /// renderer, which can still draw earlier poses within the drain budget.
    Presentation,
    /// Input, save or teardown needs the next result immediately.
    Exclusive,
}

pub(super) struct Handoff<T> {
    completed: Option<T>,
    reservation: HostReservation,
}

impl<T> Handoff<T> {
    pub(super) fn new() -> Self {
        Self {
            completed: None,
            reservation: HostReservation::None,
        }
    }

    #[cfg(test)]
    pub(super) fn completed(&self) -> Option<&T> {
        self.completed.as_ref()
    }

    pub(super) fn publish(&mut self, value: T) {
        debug_assert!(self.completed.is_none());
        self.completed = Some(value);
    }

    pub(super) fn reserve_for_host(&mut self) -> bool {
        self.reservation = HostReservation::Exclusive;
        self.completed.is_some()
    }

    pub(super) fn reserved(&self) -> bool {
        self.reservation != HostReservation::None
    }

    pub(super) fn can_draw_pending(&self) -> bool {
        self.completed.is_some() && self.reservation != HostReservation::Exclusive
    }

    pub(super) fn take_for_host(&mut self) -> Option<T> {
        // A notification can arrive after the worker reclaimed the result.
        // In that race reserve the next result, so an overdue simulation
        // cannot continuously win every deadline against an active renderer.
        if let Some(value) = self.completed.take() {
            self.reservation = HostReservation::None;
            return Some(value);
        }
        if !self.reserved() {
            self.reservation = HostReservation::Presentation;
        }
        None
    }

    pub(super) fn take_for_next_tick(&mut self) -> Option<T> {
        if self.reserved() {
            None
        } else {
            self.completed.take()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn command_reservation_wins_over_catch_up_then_releases_the_next_tick() {
        let mut handoff = Handoff::new();
        assert!(!handoff.reserve_for_host());
        // A stale notification must not clear the reservation.
        assert_eq!(handoff.take_for_host(), None);
        handoff.publish(10);
        assert!(!handoff.can_draw_pending());
        assert_eq!(handoff.take_for_next_tick(), None);
        assert_eq!(handoff.take_for_host(), Some(10));
        assert!(handoff.completed().is_none());
        handoff.publish(11);
        assert_eq!(handoff.take_for_next_tick(), Some(11));
        handoff.publish(12);
        assert!(handoff.reserve_for_host());
        assert_eq!(handoff.take_for_next_tick(), None);
        assert_eq!(handoff.take_for_host(), Some(12));
    }

    #[test]
    fn overdue_worker_cannot_starve_a_poll_that_missed_its_notification() {
        let mut handoff = Handoff::new();
        handoff.publish(1);
        // Tick 1 was already taken for catch-up before its wake was polled.
        assert_eq!(handoff.take_for_next_tick(), Some(1));
        assert_eq!(handoff.take_for_host(), None);
        handoff.publish(2);
        assert_eq!(handoff.take_for_next_tick(), None);
        assert_eq!(handoff.take_for_host(), Some(2));
        handoff.publish(3);
        assert_eq!(handoff.take_for_next_tick(), Some(3));
    }

    #[test]
    fn delayed_wake_preserves_the_queued_pose_until_input_takes_priority() {
        let mut handoff = Handoff::new();
        handoff.publish(46);
        assert_eq!(handoff.take_for_next_tick(), Some(46));
        // A poll consumes the old notification while 47 is in flight.
        assert_eq!(handoff.take_for_host(), None);
        assert!(!handoff.can_draw_pending());
        handoff.publish(47);
        assert_eq!(handoff.take_for_next_tick(), None);
        assert!(
            handoff.can_draw_pending(),
            "pose 46 must still be drawable before 47"
        );
        assert!(handoff.reserve_for_host());
        assert!(!handoff.can_draw_pending());
        assert_eq!(handoff.take_for_host(), Some(47));
        handoff.publish(48);
        assert_eq!(handoff.take_for_next_tick(), Some(48));
    }
}
