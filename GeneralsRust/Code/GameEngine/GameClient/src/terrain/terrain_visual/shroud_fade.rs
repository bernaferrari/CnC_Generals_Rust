//! Enhanced presentation of the projected shroud: the ground eases toward each
//! new visibility level instead of switching in one frame.
//!
//! Only the terrain-owned ST_SHROUD passes (ground, roads, water, wakes and
//! trees) sample this copy. The exact R8 mask stays in its own texture, which
//! particles and object draws borrow through
//! `matching_shroud_sampling_resources`, and gameplay never reads either.
//! Classic never creates this state, so its binding stays the exact mask.
//!
//! Both directions fade. A moving unit reveals cells at its front and fogs
//! them at its back on the same frames; with an instant re-fog the trailing
//! edge would still pop while the leading edge eased in. Fog settles a little
//! slower than sight arrives, so returning darkness reads as dusk and newly
//! seen ground arrives promptly. Neither fade affects what is targetable.

/// Exponential time constant for cells becoming more visible. About 95% of
/// the change has landed after three constants (~0.33 s).
pub(super) const REVEAL_SECONDS: f32 = 0.11;
/// Exponential time constant for cells returning to fog or shroud (~0.48 s).
pub(super) const FOG_SECONDS: f32 = 0.16;
/// Below half a level the rounded texel already equals its target.
const SETTLE_LEVELS: f32 = 0.5;

/// Inclusive-exclusive cell rectangle `[x0, y0, x1, y1]`.
pub(super) type FadeRect = [u32; 4];

/// Classic (no surface detail) and maps without a shroud bind the exact mask.
pub(super) fn wanted(shroud_enabled: bool, surface_detail_flags: u8) -> bool {
    shroud_enabled && surface_detail_flags != 0
}

// Two rates per frame, shared by every changing cell.
struct FadeStep {
    reveal: f32,
    fog: f32,
}

impl FadeStep {
    fn new(dt: f32) -> Self {
        let dt = if dt.is_finite() { dt.max(0.) } else { 0. };
        Self {
            reveal: 1. - (-dt / REVEAL_SECONDS).exp(),
            fog: 1. - (-dt / FOG_SECONDS).exp(),
        }
    }

    fn approach(&self, shown: f32, target: u8) -> f32 {
        let goal = f32::from(target);
        let rate = if goal > shown { self.reveal } else { self.fog };
        let next = shown + (goal - shown) * rate;
        if (goal - next).abs() < SETTLE_LEVELS { goal } else { next }
    }
}

#[derive(Default)]
pub(super) struct ShroudFade {
    width: u32,
    height: u32,
    shown: Vec<f32>,
    texels: Vec<u8>,
    // Distant scouts can change opposite corners of the map. Discover
    // changes once per mask revision, then visit only unsettled cells.
    pending: Option<FadeRect>,
    moving: Vec<usize>,
    queued: Vec<bool>,
    clock: Option<crate::ClientInstant>,
}

impl ShroudFade {
    /// Start exactly at the target: a new map or resized grid never fades in.
    pub(super) fn snap(&mut self, width: u32, height: u32, target: &[u8]) {
        let count = width as usize * height as usize;
        self.width = width;
        self.height = height;
        self.texels.clear();
        self.texels.extend((0..count).map(|i| target.get(i).copied().unwrap_or(255)));
        self.shown.clear();
        self.shown.extend(self.texels.iter().map(|&v| f32::from(v)));
        self.pending = None;
        self.moving.clear();
        self.queued.clear();
        self.queued.resize(count, false);
    }

    pub(super) fn matches(&self, width: u32, height: u32) -> bool {
        self.width == width && self.height == height && !self.texels.is_empty()
    }

    /// Cells whose target changed. They start moving on the next advance.
    pub(super) fn retarget(&mut self, [x0, y0, x1, y1]: FadeRect) {
        let rect = [x0, y0, x1.min(self.width), y1.min(self.height)];
        if rect[0] >= rect[2] || rect[1] >= rect[3] {
            return;
        }
        self.pending = Some(self.pending.map_or(rect, |a| {
            [a[0].min(rect[0]), a[1].min(rect[1]), a[2].max(rect[2]), a[3].max(rect[3])]
        }));
    }

    pub(super) fn settled(&self) -> bool {
        self.pending.is_none() && self.moving.is_empty()
    }

    pub(super) fn texels(&self) -> &[u8] {
        &self.texels
    }

    pub(super) fn width(&self) -> u32 {
        self.width
    }

    /// Real seconds since the previous presented frame. The first call yields 0.
    pub(super) fn frame_seconds(&mut self) -> f32 {
        let now = crate::ClientInstant::now();
        let dt = self.clock.map_or(0., |previous| now.duration_since(previous).as_secs_f32());
        self.clock = Some(now);
        dt
    }

    /// Return only the bounds of R8 values that actually changed. Sub-byte
    /// progress still accumulates even when no GPU transfer is necessary.
    pub(super) fn advance(&mut self, target: &[u8], dt: f32) -> Option<FadeRect> {
        if dt <= 0. || !dt.is_finite() || self.settled() {
            return None;
        }
        let width = self.width as usize;
        if let Some([x0, y0, x1, y1]) = self.pending.take() {
            for y in y0..y1 {
                let row = y as usize * width;
                let cells = row + x0 as usize..row + x1 as usize;
                if target.get(cells.clone()) == Some(&self.texels[cells.clone()]) {
                    continue;
                }
                for i in cells {
                    if !self.queued[i] && self.texels[i] != target.get(i).copied().unwrap_or(255) {
                        self.queued[i] = true;
                        self.moving.push(i);
                    }
                }
            }
        }
        let step = FadeStep::new(dt);
        let mut dirty = [self.width, self.height, 0, 0];
        self.moving.retain(|&i| {
            let goal = target.get(i).copied().unwrap_or(255);
            let next = step.approach(self.shown[i], goal);
            self.shown[i] = next;
            let byte = next.round() as u8;
            if byte != self.texels[i] {
                self.texels[i] = byte;
                let x = (i % width) as u32;
                let y = (i / width) as u32;
                dirty[0] = dirty[0].min(x);
                dirty[1] = dirty[1].min(y);
                dirty[2] = dirty[2].max(x + 1);
                dirty[3] = dirty[3].max(y + 1);
            }
            self.queued[i] = next != f32::from(goal);
            self.queued[i]
        });
        (dirty[2] != 0).then_some(dirty)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approach(shown: f32, target: u8, dt: f32) -> f32 {
        FadeStep::new(dt).approach(shown, target)
    }

    #[test]
    fn opposite_scouts_only_advance_two_cells_and_reverse_without_duplicate_steps() {
        let mut fade = ShroudFade::default();
        let mut target = vec![0; 512 * 512];
        fade.snap(512, 512, &target);
        target[0] = 255;
        *target.last_mut().unwrap() = 100;
        fade.retarget([0, 0, 512, 512]);
        assert_eq!(fade.advance(&target, 0.0001), None);
        assert_eq!(fade.moving, [0, target.len() - 1]);
        target[0] = 0;
        fade.retarget([0, 0, 512, 512]);
        let prev = fade.shown[target.len() - 1];
        assert_eq!(fade.advance(&target, 0.02), Some([511, 511, 512, 512]));
        assert_eq!(fade.moving, [target.len() - 1]);
        assert_eq!(fade.shown[target.len() - 1], approach(prev, 100, 0.02));
        fade.advance(&target, 5.);
        assert!(fade.settled());
        assert_eq!(fade.texels(), target);
    }

    fn seconds_to_reach(target: u8, from: f32, fraction: f32) -> f32 {
        let goal = f32::from(target);
        let mut shown = from;
        let mut t = 0.;
        while (shown - from).abs() < (goal - from).abs() * fraction {
            shown = approach(shown, target, 1. / 120.);
            t += 1. / 120.;
            assert!(t < 5., "fade never arrives");
        }
        t
    }

    #[test]
    fn classic_and_unshrouded_maps_never_fade() {
        assert!(!wanted(true, 0), "Classic keeps the exact, instant mask");
        assert!(!wanted(false, 12));
        assert!(wanted(true, 4) && wanted(true, 12), "Enhanced fades with or without reduced motion");
    }

    #[test]
    fn reveal_lands_in_about_a_third_of_a_second_and_fog_a_little_slower() {
        let reveal = seconds_to_reach(255, 0., 0.95);
        let fog = seconds_to_reach(0, 255., 0.95);
        assert!((0.28..=0.40).contains(&reveal), "reveal {reveal}");
        assert!((0.40..=0.55).contains(&fog), "fog {fog}");
    }

    #[test]
    fn approach_is_monotone_without_overshoot_and_exact_at_rest() {
        let mut shown = 10.;
        let mut last = shown;
        for _ in 0..200 {
            shown = approach(shown, 200, 1. / 60.);
            assert!(shown >= last && shown <= 200.);
            last = shown;
        }
        assert_eq!(shown, 200.);
        // No time, no change. Hitches converge instead of overshooting.
        assert_eq!(approach(37., 200, 0.), 37.);
        assert_eq!(approach(37., 200, f32::NAN), 37.);
        assert_eq!(approach(37., 200, 30.), 200.);
    }

    #[test]
    fn the_same_wall_time_gives_the_same_level_at_any_frame_rate() {
        let run = |steps: u32| {
            let mut shown = 0.;
            for _ in 0..steps {
                shown = approach(shown, 255, 0.1 / steps as f32);
            }
            shown
        };
        let (slow, fast) = (run(3), run(24));
        assert!((slow - fast).abs() < 0.01, "{slow} vs {fast}");
    }

    #[test]
    fn only_changed_cells_move_and_the_region_settles_exactly() {
        let mut fade = ShroudFade::default();
        let mut target = vec![0u8; 16];
        fade.snap(4, 4, &target);
        assert!(fade.settled());
        assert_eq!(fade.advance(&target, 0.1), None);
        target[5] = 255;
        fade.retarget([1, 1, 2, 2]);
        assert_eq!(fade.advance(&target, 0.), None, "no time has passed");
        assert_eq!(fade.advance(&target, 1. / 60.), Some([1, 1, 2, 2]));
        let mid = fade.texels()[5];
        assert!(mid > 0 && mid < 255, "partially revealed: {mid}");
        assert!(fade.texels().iter().enumerate().all(|(i, &v)| i == 5 || v == 0));
        for _ in 0..120 {
            fade.advance(&target, 1. / 60.);
        }
        assert!(fade.settled());
        assert_eq!(fade.texels(), target.as_slice());
    }

    #[test]
    fn snap_matches_the_target_and_pads_short_masks_as_clear() {
        let mut fade = ShroudFade::default();
        fade.snap(2, 2, &[1, 2, 3]);
        assert_eq!(fade.texels(), &[1, 2, 3, 255]);
        assert!(fade.matches(2, 2) && !fade.matches(2, 3));
        // Rectangles are clipped to the grid.
        fade.retarget([1, 1, 9, 9]);
        assert_eq!(fade.advance(&[1, 2, 3, 0], 0.05), Some([1, 1, 2, 2]));
    }
}
