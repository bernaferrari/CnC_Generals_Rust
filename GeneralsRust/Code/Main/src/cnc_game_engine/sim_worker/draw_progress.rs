//! Host submission order for one match. The simulation can advance between
//! draws, and an offscreen draw says nothing about visible delivery.
use super::Instant;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default)]
pub(in crate::cnc_game_engine) struct TickProgress {
    pub(in crate::cnc_game_engine) highest: Option<(u64, u32)>,
    pub(in crate::cnc_game_engine) fresh: u64,
    pub(in crate::cnc_game_engine) skipped: u64,
}

impl TickProgress {
    fn advance(&mut self, epoch: u64, tick: u32) -> bool {
        if let Some((world, highest)) = self.highest
            && world == epoch
        {
            if tick <= highest {
                return false;
            }
            self.skipped += u64::from(tick - highest - 1);
        }
        self.highest = Some((epoch, tick));
        self.fresh += 1;
        true
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub(in crate::cnc_game_engine) struct SurfaceReversals {
    pub(in crate::cnc_game_engine) ticks: u64,
    pub(in crate::cnc_game_engine) blends: u64,
}

#[derive(Clone, Copy, Debug, Default)]
pub(in crate::cnc_game_engine) struct DrawProgress {
    pub(in crate::cnc_game_engine) rendered: TickProgress,
    pub(in crate::cnc_game_engine) surface: TickProgress,
    pub(in crate::cnc_game_engine) elapsed: Duration,
    pub(in crate::cnc_game_engine) reversals: SurfaceReversals,
    pub(in crate::cnc_game_engine) first_draw_reversals: SurfaceReversals,
    origin: Option<Instant>,
    previous: Option<(u32, f32)>,
}

impl DrawProgress {
    /// A real surface draw carries the resolved pose fraction. Offscreen draws
    /// have no surface sample and leave the previous visible pose intact.
    pub(in crate::cnc_game_engine) fn record(
        &mut self,
        epoch: u64,
        tick: u32,
        surface_blend: Option<f32>,
    ) {
        self.rendered.advance(epoch, tick);
        let Some(blend) = surface_blend else { return };

        // Compare adjacent submissions even while recovering below the
        // highest tick. Keep tick and fraction separate for long matches.
        let previous = self.previous.replace((tick, blend));
        if self.surface.highest.is_none_or(|(world, _)| world != epoch) {
            self.reversals = SurfaceReversals::default();
        } else if let Some((prev_tick, prev_blend)) = previous {
            self.reversals.ticks += u64::from(tick < prev_tick);
            self.reversals.blends += u64::from(tick == prev_tick && blend < prev_blend);
        }

        if self.surface.advance(epoch, tick) {
            let now = Instant::now();
            self.elapsed = now - *self.origin.get_or_insert(now);
            // A late status poll can already see another draw of this tick.
            self.first_draw_reversals = self.reversals;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surface_pose_compares_adjacent_visible_draws_and_freezes_first_draw_counts() {
        let mut draws = DrawProgress::default();
        let tick = 1 << 25;
        draws.record(1, tick, Some(0.25));
        draws.record(1, tick, Some(0.8));
        draws.record(1, tick + 1, None);
        draws.record(1, tick, Some(0.4));
        draws.record(1, tick, Some(0.4));
        assert_eq!(draws.reversals.blends, 1);
        assert_eq!(draws.first_draw_reversals.blends, 0);
        assert_eq!(draws.surface.fresh, 1);
        assert_eq!(draws.rendered.fresh, 2);

        draws.record(1, tick, Some(1.0));
        draws.record(1, tick + 1, Some(0.0));
        assert_eq!(draws.first_draw_reversals.blends, 1);
        assert_eq!(draws.reversals.ticks, 0);
        draws.record(1, tick, Some(1.0));
        draws.record(1, tick, Some(0.9));
        draws.record(1, tick + 1, Some(0.5));
        assert_eq!(draws.reversals.ticks, 1);
        assert_eq!(draws.reversals.blends, 2);
        assert_eq!(draws.first_draw_reversals.ticks, 0);
        draws.record(1, tick + 3, Some(0.1));
        assert_eq!(draws.surface.skipped, 1);
        assert_eq!(draws.first_draw_reversals.ticks, 1);
        assert_eq!(draws.first_draw_reversals.blends, 2);

        draws.record(2, 1, None);
        assert_eq!(draws.reversals.blends, 2);
        draws.record(2, 1, Some(0.0));
        assert_eq!(draws.first_draw_reversals.ticks, 0);
        assert_eq!(draws.first_draw_reversals.blends, 0);
        assert_eq!(draws.surface.fresh, 4);
    }
}
