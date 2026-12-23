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

// Reach 95% in 0.34 s for vision and 0.49 s for returning fog.
const REVEAL_SECONDS: f32 = 0.39;
const FOG_SECONDS: f32 = 0.56;
// A stall or resume must not spend the entire transition on one frame.
const MAX_FRAME_SECONDS: f32 = 1. / 30.;

/// Inclusive-exclusive cell rectangle `[x0, y0, x1, y1]`.
pub(super) type FadeRect = [u32; 4];

/// Classic (no surface detail) and maps without a shroud bind the exact mask.
pub(super) fn wanted(shroud_enabled: bool, surface_detail_flags: u8) -> bool {
    shroud_enabled && surface_detail_flags != 0
}

// Only moving cells need fractional time. Keep both endpoints so switching
// direction mid-fade starts from the exact byte currently on screen.
struct Transition {
    index: usize,
    elapsed: f32,
    from: u8,
    to: u8,
}

impl Transition {
    fn advance(&mut self, dt: f32) -> u8 {
        self.elapsed += dt.min(MAX_FRAME_SECONDS);
        let duration = if self.to > self.from { REVEAL_SECONDS } else { FOG_SECONDS };
        let t = (self.elapsed / duration).clamp(0., 1.);
        // Reveal starts just above the ground shader's ambient floor on
        // a 30 Hz frame. Returning darkness starts at zero velocity.
        let ease = t * t * (3. - 2. * t);
        let weight = if self.to > self.from {
            ease + 0.5 * t * (1. - t) * (1. - t)
        } else {
            ease
        };
        let start = f32::from(self.from);
        (start + (f32::from(self.to) - start) * weight).round() as u8
    }
}

#[derive(Default)]
pub(super) struct ShroudFade {
    width: u32,
    height: u32,
    texels: Vec<u8>,
    // Distant scouts can change opposite corners of the map. Discover
    // changes once per mask revision, then visit only unsettled cells.
    pending: Option<FadeRect>,
    moving: Vec<Transition>,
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
        self.clock = None;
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

    // When a scout leaves or a scan expires, darkness rolls in from the
    // existing edge. Probe only newly darkening cells, before updating any
    // texels. Six rings bound both the work and the extra latency (120 ms).
    fn fog_delay(&self, i: usize, goal: u8) -> f32 {
        if goal >= self.texels[i] {
            return 0.;
        }
        let width = self.width as usize;
        let x = i % width;
        for d in 1..=6 {
            let dy = d * width;
            if (x >= d && self.texels[i - d] <= goal)
                || (x + d < width && self.texels[i + d] <= goal)
                || (i >= dy && self.texels[i - dy] <= goal)
                || (i + dy < self.texels.len() && self.texels[i + dy] <= goal)
            {
                return (d - 1) as f32 * 0.020;
            }
        }
        0.120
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
                    let goal = target.get(i).copied().unwrap_or(255);
                    if !self.queued[i] && self.texels[i] != goal {
                        self.queued[i] = true;
                        self.moving.push(Transition {
                            index: i,
                            from: self.texels[i],
                            to: goal,
                            elapsed: -self.fog_delay(i, goal),
                        });
                    }
                }
            }
        }
        let mut dirty = [self.width, self.height, 0, 0];
        self.moving.retain_mut(|cell| {
            let i = cell.index;
            let goal = target.get(i).copied().unwrap_or(255);
            if goal != cell.to {
                cell.from = self.texels[i];
                cell.to = goal;
                cell.elapsed = 0.;
            }
            let byte = cell.advance(dt);
            if byte != self.texels[i] {
                self.texels[i] = byte;
                let x = (i % width) as u32;
                let y = (i / width) as u32;
                dirty[0] = dirty[0].min(x);
                dirty[1] = dirty[1].min(y);
                dirty[2] = dirty[2].max(x + 1);
                dirty[3] = dirty[3].max(y + 1);
            }
            self.queued[i] = byte != goal;
            self.queued[i]
        });
        (dirty[2] != 0).then_some(dirty)
    }
}

/// A spatially filtered visibility target with a sparse, time-based transition.
/// The exact grid still decides what is visible. Both radar and terrain can
/// display a soft boundary without changing the resolution of that grid.
#[derive(Default)]
pub struct FogField {
    pub(super) fade: ShroudFade,
    target: Vec<u8>,
    horizontal: Vec<u16>,
}

impl FogField {
    pub fn reset(&mut self, w: u32, h: u32, pixels: &[u8]) {
        assert!(w > 0 && h > 0 && pixels.len() == w as usize * h as usize);
        self.target.resize(pixels.len(), 0);
        self.horizontal.resize(pixels.len(), 0);
        self.filter(w, h, pixels, [0, 0, w, h]);
        self.fade.snap(w, h, &self.target);
    }

    pub fn retarget(&mut self, pixels: &[u8], rect: [u32; 4]) {
        let (w, h) = (self.fade.width, self.fade.height);
        assert_eq!(pixels.len(), self.target.len());
        let dirty = self.filter(w, h, pixels, rect);
        self.fade.retarget(dirty);
    }

    // Separable binomial kernel. Recompute only the changed strip and its
    // two-cell halo on each axis. Keep the intermediate at full precision
    // so a diagonal edge is symmetric and a constant field stays exact.
    fn filter(&mut self, w: u32, h: u32, pixels: &[u8], rect: FadeRect) -> FadeRect {
        let [x0, y0, x1, y1] = rect;
        let left = x0.saturating_sub(2);
        let right = x1.saturating_add(2).min(w);
        let top = y0.saturating_sub(2);
        let bottom = y1.saturating_add(2).min(h);
        let width = w as usize;
        for y in y0..y1.min(h) {
            let row = y as usize * width;
            let src = &pixels[row..row + width];
            let dst = &mut self.horizontal[row..row + width];
            for x in left as usize..right as usize {
                let at = |i: usize| u16::from(src[i.min(width - 1)]);
                dst[x] = at(x.saturating_sub(2)) + at(x + 2)
                    + 4 * (at(x.saturating_sub(1)) + at(x + 1)) + 6 * at(x);
            }
        }
        for y in top as usize..bottom as usize {
            let line = |i: usize| {
                let base = i.min(h as usize - 1) * width;
                &self.horizontal[base + left as usize..base + right as usize]
            };
            let (a, b, c, d, e) = (line(y.saturating_sub(2)), line(y.saturating_sub(1)),
                                   line(y), line(y + 1), line(y + 2));
            let out = &mut self.target[y * width + left as usize..y * width + right as usize];
            for x in 0..out.len() {
                out[x] = ((a[x] + e[x] + 4 * (b[x] + d[x]) + 6 * c[x] + 128) >> 8) as u8;
            }
        }
        [left, top, right, bottom]
    }

    pub fn advance(&mut self, dt: f32) -> Option<[u32; 4]> {
        self.fade.advance(&self.target, dt)
    }

    pub fn texels(&self) -> &[u8] {
        self.fade.texels()
    }

    pub fn frame_seconds(&mut self) -> f32 {
        self.fade.frame_seconds()
    }

    pub(super) fn settled(&self) -> bool {
        self.fade.settled()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn isolated_changes_have_a_round_halo_and_match_a_full_filter_at_edges() {
        let mut field = FogField::default();
        let mut pixels = [0; 9 * 9];
        field.reset(9, 9, &pixels);
        for (x, y) in [(4, 4), (0, 1), (8, 8), (7, 8), (4, 4)] {
            let i = (y * 9 + x) as usize;
            pixels[i] ^= 255;
            field.retarget(&pixels, [x, y, x + 1, y + 1]);
            let mut full = FogField::default();
            full.reset(9, 9, &pixels);
            assert_eq!(field.target, full.texels());
            if i == 40 && pixels[i] != 0 {
                let v = full.texels();
                assert!(v[i] > v[i + 1] && v[i + 1] > v[i + 10] && v[i + 10] > v[i + 2]);
                assert_eq!(v[i - 1], v[i + 9]);
                assert_eq!(v[i + 3], 0);
                assert_eq!(field.texels()[i], 0, "the target is never an instant reveal");
            }
            for _ in 0..60 {
                field.advance(1. / 60.);
            }
            assert_eq!(field.texels(), full.texels());
            assert!(field.settled());
        }
        field.reset(1, 1, &[255]);
        assert_eq!(field.texels(), &[255]);
    }

    fn transition(from: u8, to: u8) -> Transition {
        Transition { index: 0, elapsed: 0., from, to }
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
        assert_eq!(fade.moving.iter().map(|c| c.index).collect::<Vec<_>>(), [0, target.len() - 1]);
        target[0] = 0;
        fade.retarget([0, 0, 512, 512]);
        assert_eq!(fade.advance(&target, 0.02), Some([511, 511, 512, 512]));
        assert_eq!(fade.moving.len(), 1);
        assert_eq!(fade.moving[0].index, target.len() - 1);
        assert_eq!(fade.moving[0].elapsed, 0.0001 + 0.02);
        for _ in 0..30 {
            fade.advance(&target, 1. / 60.);
        }
        assert!(fade.settled());
        assert_eq!(fade.texels(), target);
    }

    fn seconds_to_reach(target: u8, from: f32, fraction: f32) -> f32 {
        let goal = f32::from(target);
        let mut cell = transition(from as u8, target);
        let mut t = 0.;
        let mut shown = from;
        while (shown - from).abs() < (goal - from).abs() * fraction {
            shown = f32::from(cell.advance(1. / 120.));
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
    fn fog_rolls_in_from_the_edge_and_stalls_cannot_skip_a_transition() {
        let mut fade = ShroudFade::default();
        fade.snap(9, 1, &[0, 255, 255, 255, 255, 255, 255, 255, 255]);
        fade.retarget([1, 0, 9, 1]);
        assert_eq!(fade.advance(&[0; 9], f32::NAN), None);
        assert_eq!(fade.advance(&[0; 9], 10.), Some([1, 0, 2, 1]));
        assert!(fade.texels()[1] > 250 && fade.texels()[6] == 255);
        for _ in 0..6 { fade.advance(&[0; 9], 1. / 60.); }
        assert!(fade.texels()[1..7].windows(2).all(|w| w[0] < w[1]));
        let last = fade.texels()[1];
        fade.retarget([1, 0, 2, 1]);
        let mut target = [0; 9];
        target[1] = 255;
        fade.advance(&target, 1. / 60.);
        assert!((last..=last + 1).contains(&fade.texels()[1]));
        for _ in 0..50 { fade.advance(&target, 1. / 60.); }
        assert_eq!(fade.texels(), target);
        assert!(fade.settled());
    }

    #[test]
    fn the_same_wall_time_gives_the_same_level_at_any_frame_rate() {
        for (from, to) in [(10, 200), (255, 0)] {
            let run = |hz: usize| {
                let mut cell = transition(from, to);
                let mut last = from;
                let mut samples = Vec::new();
                for frame in 1..=hz {
                    let shown = cell.advance(1. / hz as f32);
                    assert!(shown.abs_diff(to) <= last.abs_diff(to));
                    if frame % (hz / 10) == 0 { samples.push(shown); }
                    last = shown;
                }
                assert_eq!(last, to);
                samples
            };
            assert_eq!(run(30), run(240));
        }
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
        assert_eq!(fade.advance(&[1, 2, 3, 0], 0.05), None);
        let mut dirty = None;
        for _ in 0..45 {
            dirty = fade.advance(&[1, 2, 3, 0], 1. / 60.).or(dirty);
        }
        assert_eq!(dirty, Some([1, 1, 2, 2]));
        assert!(fade.settled());
    }
}
