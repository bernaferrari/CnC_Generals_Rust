//! Independent windowed simulation and presentation deadlines.
use glam::{Mat4, Quat, Vec3};
use std::path::{Path, PathBuf};
use std::time::Duration;
use crate::platform::MonotonicInstant as Instant;

pub(super) const DEFAULT_RATE: u32 = 60;
pub const RATES: &[u32] = &[0, 15, 20, 24, 30, 45, 60, 90, 120, 144, 165, 240];

#[derive(Clone, Copy)]
pub(super) struct KeyboardView {
    pub(super) eye: Vec3,
    pub(super) target: Vec3,
    pub(super) view: Mat4,
    pub(super) zoom: f32,
}

pub(super) struct RenderLimit {
    wheel: Option<WheelZoom>,
    path: PathBuf,
    rate: u32,
    pub(super) pending: u32,
    next: Option<Instant>,
    cadence: Option<(u64, Duration)>,
    next_tick: Option<Instant>,
    last_draw: Option<Instant>,
    draw_delta: Option<Duration>,
    alpha: Option<f32>,
    // A window deadline can pass while the worker is still computing. The
    // displayed pair changes only when another simulation frame is installed.
    displayed_phase: Option<(u32, f32, Instant)>,
    frozen_endpoint: Option<(u64, u32)>,
    tick_eye: Option<glam::Vec3>,
    keyboard_from: Option<(KeyboardView, Vec3)>,
    // Source and displayed views for rays between keyboard-driven draws.
    keyboard_view: Option<(Mat4, KeyboardView)>,
    // Fraction of the current client turn already shown. A retained
    // world step can advance independently of the client camera.
    keyboard_phase: f32,
    // Authoritative eye at draw time and its presentation-only counterpart.
    displayed: Option<(glam::Vec3, glam::Vec3)>,
}

// Wheel notches are logarithmic zoom distances. Spend the remainder on
// presentation frames, independent of simulation rate and OS key repeat.
struct WheelZoom {
    anchor: Option<glam::Vec3>,
    remaining: f32,
    last: Instant,
}

impl RenderLimit {
    pub(super) fn queue_wheel(&mut self, steps: f32, anchor: Option<glam::Vec3>, now: Instant) {
        let carry = self.wheel.as_ref().filter(|w| w.remaining * steps > 0.)
            .map_or(0., |w| w.remaining);
        self.wheel = Some(WheelZoom { anchor, remaining: carry + steps, last: now });
    }

    pub(super) fn take_wheel(&mut self, now: Instant) -> Option<(f32, Option<glam::Vec3>)> {
        let w = self.wheel.as_mut()?;
        let dt = now.saturating_duration_since(w.last).as_secs_f32();
        let fraction = 1. - (-dt / 0.032).exp();
        let mut step = w.remaining * fraction;
        w.remaining -= step;
        w.last = now;
        let anchor = w.anchor;
        if w.remaining.abs() < 0.008 {
            step += w.remaining;
            self.wheel = None;
        }
        Some((step, anchor))
    }

    pub(super) fn cancel_wheel(&mut self) {
        self.wheel = None;
    }

    pub(super) fn wheel_pending(&self) -> bool {
        self.wheel.is_some()
    }

    pub(super) fn load(root: &Path) -> Self {
        // Keep the extension separate from Options.ini, which the WND writer replaces.
        let path = root.join("RenderLimit.txt");
        let rate = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| text.trim().parse().ok())
            .filter(|rate| RATES.contains(rate))
            .unwrap_or(DEFAULT_RATE);
        Self {
            wheel: None,
            path,
            rate,
            pending: rate,
            next: None,
            cadence: None,
            next_tick: None,
            last_draw: None,
            draw_delta: None,
            alpha: None,
            displayed_phase: None,
            frozen_endpoint: None,
            tick_eye: None,
            keyboard_from: None,
            keyboard_view: None,
            keyboard_phase: 0.,
            displayed: None,
        }
    }

    pub(super) fn begin_camera_tick(&mut self, eye: glam::Vec3) {
        self.tick_eye = self.paced().then_some(eye);
        self.keyboard_from = None;
    }

    pub(super) fn keyboard_motion(&mut self, from: KeyboardView, target: Vec3) {
        // Rebase the next turn at the actual displayed view. Only carry
        // motion across adjoining setters, never across a camera cut.
        let start = self.keyboard_view
            .filter(|(end, _)| *end == from.view)
            .map_or(from, |(_, shown)| shown);
        self.keyboard_phase = 0.;
        self.keyboard_from = self.paced().then_some((start, target));
    }

    /// Orbit the interpolated target. A straight chord between eyes would
    /// zoom in and out as the camera turns, especially at distant zooms.
    pub(super) fn present_keyboard(
        &mut self, to: KeyboardView, alpha: f32,
    ) -> Option<(Vec3, f32)> {
        let (from, target) = self.keyboard_from?;
        // A cursor-centred zoom can move the target a long way. Apply the
        // normal camera cut guard only to movement *after* the key setters.
        if from.view == to.view || target.distance_squared(to.target) > 64. * 64. {
            return None;
        }
        // A held key changes on client handoff, not when the simulation
        // publishes a mesh pose. Sample a fresh segment in display intervals.
        // At 60/30 its first two draws cover 40% and 80%. After the first
        // handoff, carrying the final fifth gives half a turn per draw.
        // If the next update is late, ease toward the endpoint without
        // overshooting it or showing it twice on the next handoff.
        let alpha = match (self.cadence, self.draw_delta) {
            (Some((_, tick)), Some(delta)) if self.period().is_none_or(|p| p < tick) => {
                // A late CPU wake and its short catch-up interval usually
                // land on evenly spaced refreshes. Use their scheduled
                // period until an entire display interval was missed.
                let elapsed = self.period().filter(|&p| delta < p * 2).unwrap_or(delta);
                let step = (elapsed.as_secs_f32() / tick.as_secs_f32()).min(1.);
                let advance = step / (1. + 0.5 * step);
                let remaining = 1. - self.keyboard_phase;
                self.keyboard_phase += if remaining > advance {
                    advance
                } else {
                    remaining * 0.5
                };
                self.keyboard_phase
            }
            _ => alpha,
        };
        if alpha >= 1. { return None; }
        if alpha <= 0. {
            self.displayed = Some((to.eye, from.eye));
            self.keyboard_view = Some((to.view, from));
            return Some((from.eye, from.zoom));
        }
        let start = Quat::from_mat4(&from.view).normalize();
        let end = Quat::from_mat4(&to.view).normalize();
        let rotation = start.slerp(end, alpha);
        let local = (start * (from.eye - from.target)).lerp(end * (to.eye - to.target), alpha);
        let eye = from.target.lerp(to.target, alpha) + rotation.conjugate() * local;
        let view = Mat4::from_quat(rotation) * Mat4::from_translation(-eye);
        self.displayed = Some((to.eye, eye));
        let zoom = from.zoom + (to.zoom - from.zoom) * alpha;
        self.keyboard_view = Some((to.view, KeyboardView {
            eye, view, zoom, target: from.target.lerp(to.target, alpha),
        }));
        Some((eye, zoom))
    }

    pub(super) fn displayed_view(&self, eye: Vec3, view: Mat4) -> Mat4 {
        if let Some((source, shown)) = self.keyboard_view {
            return if source == view { shown.view } else { view };
        }
        let offset = eye - self.displayed_eye(eye);
        if offset == Vec3::ZERO { view } else { view * Mat4::from_translation(offset) }
    }

    /// Pointer gestures already moved the camera between logic ticks.
    /// Never replay the pre-gesture pose on the next presentation frame.
    pub(super) fn direct_camera_input(&mut self) {
        self.cancel_wheel();
        self.snap_camera();
    }

    pub(super) fn snap_camera(&mut self) {
        self.tick_eye = None;
        self.keyboard_from = None;
        self.keyboard_view = None;
        self.displayed = None;
    }

    /// Only continuous motion owned by the fixed tick shares the unit blend.
    /// A direct gesture, a cut or a paused frame must show the actual camera.
    pub(super) fn present_camera(
        &mut self, eye: glam::Vec3, alpha: Option<f32>, continuous: bool,
    ) -> glam::Vec3 {
        // A fallback draw commits a different camera owner. A later change
        // of draw rate must not replay the abandoned turn or a completed pan.
        self.keyboard_from = None;
        self.keyboard_view = None;
        let display = match (continuous, self.tick_eye, alpha) {
            (true, Some(from), Some(t)) if t < 1. && from.distance_squared(eye) <= 64. * 64. => {
                from.lerp(eye, t)
            }
            _ => {
                self.tick_eye = None;
                eye
            }
        };
        self.displayed = Some((eye, display));
        display
    }

    /// LookAt tracks horizontally. Keep the camera altitude and remember
    /// the offset for selection rays without mutating its simulation pose.
    pub(super) fn track_drawable(&mut self, eye: glam::Vec3, offset: glam::Vec3) -> glam::Vec3 {
        self.snap_camera();
        let display = eye + offset.with_y(0.);
        self.displayed = Some((eye, display));
        display
    }

    pub(super) fn last_draw_eye(&self, fallback: glam::Vec3) -> glam::Vec3 {
        self.displayed.map_or(fallback, |(_, display)| display)
    }

    pub(super) fn displayed_eye(&self, eye: glam::Vec3) -> glam::Vec3 {
        self.displayed.filter(|(source, _)| *source == eye)
            .map_or(eye, |(_, display)| display)
    }

    pub(super) fn cancel(&mut self) {
        self.pending = self.rate;
    }

    pub(super) fn accept(&mut self) -> std::io::Result<()> {
        if self.pending != self.rate {
            std::fs::write(&self.path, self.pending.to_string())?;
            self.rate = self.pending;
            self.next = None;
        }
        Ok(())
    }

    pub(super) fn period(&self) -> Option<Duration> {
        (self.rate != 0).then(|| Duration::from_secs_f64(1. / f64::from(self.rate)))
    }

    // Advance from the previous deadline so timer jitter doesn't reduce the
    // target rate. A stalled host drops backlog instead of bursting updates.
    fn advance(deadline: Instant, now: Instant, period: Duration) -> Instant {
        if now.saturating_duration_since(deadline) >= period {
            now + period
        } else {
            deadline + period
        }
    }

    /// The host and its worker may keep different deadlines, but both
    /// expire when a match changes, pauses, or switches simulation speed.
    pub(super) fn begin_window(
        &mut self,
        now: Instant,
        cadence: Option<(u64, Duration)>,
        planning_frozen: bool,
        worker_deadline: &mut Option<Instant>,
    ) -> bool {
        if self.cadence != cadence || planning_frozen {
            *worker_deadline = None;
        }
        self.begin(now, cadence)
    }

    pub(super) fn worker_matches_window(&self, epoch: u64, requested: Option<Duration>) -> bool {
        // NewGame or a scripted speed change can arrive during the update,
        // before the next call to begin_window installs the new cadence.
        let step = super::run_loop::HEADLESS_LOGIC_INTERVAL;
        requested == Some(step) && self.cadence == Some((epoch, step))
    }

    pub(super) fn begin(&mut self, now: Instant, cadence: Option<(u64, Duration)>) -> bool {
        if self.cadence != cadence {
            // Changing speed resets deadlines, but a retained scene still
            // describes the same segment. Keep its drawn fraction until a
            // new publication arrives. A new world can reuse the tick ID.
            if !matches!((self.cadence, cadence), (Some((a, _)), Some((b, _))) if a == b) {
                self.displayed_phase = None;
            }
            self.cadence = cadence;
            self.wheel = None;
            self.next = None;
            self.next_tick = None;
            self.last_draw = None;
            self.draw_delta = None;
            self.alpha = None;
            self.snap_camera();
        }
        let Some((_, period)) = cadence else {
            return true;
        };
        let deadline = self.next_tick.unwrap_or(now);
        // Coalesce rounding differences between e.g. 2 x 16,666,667 ns
        // and 33,333,333 ns, without an extra host wake.
        if now + Duration::from_micros(20) < deadline {
            return false;
        }
        // A missed draw can be dropped. A short render stall must not also
        // erase a simulation tick. Keep one overdue tick for the next host
        // wake, without looping inside an input callback. Rebase on prolonged
        // stalls (suspend, breakpoint, map load) to bound recovery work.
        self.next_tick = Some(if now.saturating_duration_since(deadline) >= period * 2 {
            now + period
        } else {
            deadline + period
        });
        true
    }

    pub(super) fn paced(&self) -> bool {
        self.cadence.is_some()
    }

    pub(super) fn wake(&self) -> Option<Instant> {
        let tick = self.next_tick?;
        Some(self.next.map_or_else(Instant::now, |draw| tick.min(draw)))
    }

    pub(super) fn alpha(&self) -> Option<f32> {
        self.alpha
    }
    /// GameClient.cpp:621–624 freezes for script/camera time or pause.
    /// Both show the endpoint without blending, so a thaw before the next
    /// publication must not replay the end of the same motion segment.
    pub(super) fn hold_frozen_draw(
        &mut self,
        epoch: u64,
        frame: Option<u32>,
        paused: bool,
        time_frozen: bool,
    ) -> bool {
        let frozen = paused || time_frozen;
        if frozen && let Some(frame) = frame {
            self.frozen_endpoint = Some((epoch, frame));
            // Keyboard orbits use display intervals independently of the
            // world phase. Retire their segment when showing the endpoint.
            self.snap_camera();
        }
        frozen
    }

    /// Resolve the draw clock against the publication we are actually
    /// painting. Starting the next tick does not rewind this one. A worker
    /// can finish early, late, or take several display intervals to publish.
    /// The sample time comes after drawable acquisition. A worker step can
    /// finish between the draw deadline and the actual pose selection.
    pub(super) fn published_alpha(
        &mut self,
        frame: u32,
        completed: Option<Instant>,
        sampled_at: Instant,
        streaming: bool,
    ) -> Option<f32> {
        let scheduled = self.alpha()?;
        let (epoch, tick) = self.cadence?;
        if self.frozen_endpoint == Some((epoch, frame)) {
            return Some(1.);
        }
        self.frozen_endpoint = None;
        // A cheap step and its full scene describe the same instant. Never
        // restart a segment when the more expensive publication arrives.
        // Advance by elapsed display time across adjacent segments, bounded
        // by the two actual poses. After a stall re-anchor to the new pair.
        let previous = self.displayed_phase;
        let phase = match completed {
            Some(done) if self.period().is_none_or(|p| p < tick) => {
                let age = |start| sampled_at.saturating_duration_since(start).as_secs_f32()
                    / tick.as_secs_f32();
                match previous {
                    // Keep the instant we first exhausted the segment. Repeated
                    // draws while waiting must not turn a long stall into a
                    // series of apparently on-time handoffs.
                    Some((last, 1., _)) if last == frame => return Some(1.),
                    Some((last, blend, at)) if last == frame => (blend + age(at)).min(1.),
                    // The previous endpoint and the next origin are identical.
                    // Spend one display interval on the new segment even when
                    // the worker finished at the exact instant of this draw.
                    Some((last, 1., at)) if last.checked_add(1) == Some(frame)
                        && age(at) < 1.5 => age(at).min(0.5),
                    Some((last, blend, at)) if last.checked_add(1) == Some(frame)
                        && age(at) <= 1.5 && blend < 1. =>
                        (blend + age(at) - 1.).clamp(0., 1.),
                    _ => age(done).min(1.),
                }
            }
            _ => previous.filter(|&(last, _, _)| last == frame)
                .map_or(scheduled, |(_, blend, _)| scheduled.max(blend)),
        };
        // While a stream is active, avoid spending the entire
        // remaining motion on a late draw. Leave a quarter of the last
        // interval for the next refresh. A new segment can always catch
        // up, and a stopped worker still settles at the exact endpoint.
        let phase = if streaming && completed.is_some() && self.period().is_none_or(|p| p < tick) {
            let start = previous.filter(|&(last, _, _)| last == frame)
                .map_or(0., |(_, blend, _)| blend);
            let remaining = 1. - start;
            if remaining > 0.001 { phase.min(1. - remaining * 0.25) } else { phase }
        } else {
            phase
        };
        self.displayed_phase = Some((frame, phase, sampled_at));
        Some(phase)
    }

    pub(super) fn draw_delta(&self) -> Option<Duration> {
        self.draw_delta
    }

    pub(super) fn due(&mut self, now: Instant) -> bool {
        let period = self.period();
        let mut sample = now;
        if let Some(period) = period {
            let deadline = self.next.unwrap_or(now);
            if now + Duration::from_micros(20) < deadline {
                return false;
            }
            // A late wake followed by an on-time wake should still sample
            // two evenly spaced poses. After a missed frame advance() rebases
            // the schedule to now. Input and elapsed clocks keep real time.
            let next_draw = Self::advance(deadline, now, period);
            sample = next_draw - period;
            self.next = Some(next_draw);
        }
        if let (Some((_, tick)), Some(next)) = (self.cadence, self.next_tick) {
            self.alpha = Some(if period.is_none_or(|draw| draw < tick) {
                (1. - next.saturating_duration_since(sample).as_secs_f32() / tick.as_secs_f32())
                    .clamp(0., 1.)
            } else {
                1.
            });
            self.draw_delta = Some(self.last_draw.replace(now).map_or_else(
                || period.unwrap_or(tick),
                |last| now.saturating_duration_since(last),
            ));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn orbit(target: Vec3, degrees: f32, zoom: f32) -> KeyboardView {
        let eye = target + Quat::from_rotation_y(degrees.to_radians()) * Vec3::new(0., 300., 400.) * zoom;
        KeyboardView { eye, target, view: glam::camera::rh::view::look_at_mat4(eye, target, Vec3::Y), zoom }
    }

    #[test]
    fn held_orbit_advances_through_early_and_late_worker_handoffs() {
        let mut limit = RenderLimit::load(Path::new("."));
        limit.rate = 60;
        let start = Instant::now();
        let tick = Duration::from_secs_f64(1. / 30.);
        limit.begin(start, Some((1, tick)));
        let mut angle = 0.;
        let mut shown = 0.;
        for draws in [2, 2, 3, 1, 2, 2, 2] {
            let from = orbit(Vec3::ZERO, angle, 1.);
            limit.begin_camera_tick(from.eye);
            angle += 6.;
            let to = orbit(Vec3::ZERO, angle, 1.);
            limit.keyboard_motion(from, to.target);
            limit.draw_delta = Some(tick / 2);
            for phase in [1., 0.16, 0.66].into_iter().take(draws) {
                let eye = limit.present_keyboard(to, phase).map_or(to.eye, |v| v.0);
                let yaw = eye.x.atan2(eye.z).to_degrees();
                assert!(yaw > shown && yaw <= angle + 0.001, "{shown} -> {yaw} ending at {angle}");
                assert!((eye.length() - 500.).abs() < 0.001);
                shown = yaw;
            }
        }
    }

    #[test]
    fn wake_jitter_does_not_change_the_speed_of_a_paced_turn() {
        let mut limit = RenderLimit::load(Path::new("."));
        limit.rate = 60;
        limit.begin(Instant::now(), Some((1, Duration::from_secs_f64(1. / 30.))));
        let from = orbit(Vec3::ZERO, 0., 1.);
        let to = orbit(Vec3::ZERO, 10., 1.);
        limit.keyboard_motion(from, to.target);
        for (ms, expected) in [(23, 4.), (10, 8.)] {
            limit.draw_delta = Some(Duration::from_millis(ms));
            let (eye, _) = limit.present_keyboard(to, 1.).unwrap();
            assert!((eye.x.atan2(eye.z).to_degrees() - expected).abs() < 0.001);
        }
    }

    #[test]
    fn keyboard_turn_and_zoom_follow_the_short_arc_and_keep_the_pick_ray_on_target() {
        let mut limit = RenderLimit::load(Path::new("."));
        limit.begin(Instant::now(), Some((1, Duration::from_nanos(33_333_333))));
        let from = orbit(Vec3::new(500., 0., 300.), 179., 1.);
        let to = orbit(Vec3::new(600., 0., 320.), -177., 1.2);
        limit.keyboard_motion(from, to.target);
        for alpha in [0., 0.25, 0.5, 0.75] {
            let (eye, zoom) = limit.present_keyboard(to, alpha).unwrap();
            let target = from.target.lerp(to.target, alpha);
            let expected = orbit(target, 179. + alpha * 4., 1. + alpha * 0.2);
            assert!(eye.abs_diff_eq(expected.eye, 0.001), "{eye:?} vs {:?}", expected.eye);
            assert!((zoom - expected.zoom).abs() < 1e-5);
            let pick = limit.displayed_view(to.eye, to.view);
            assert!(pick.transform_point3(eye).length() < 0.001);
            assert!(pick.transform_point3(target).truncate().length() < 0.001);
        }
        assert!(limit.present_keyboard(to, 1.).is_none());
        limit.present_camera(to.eye, Some(1.), false);
        assert_eq!(limit.displayed_view(to.eye, to.view), to.view);
    }

    #[test]
    fn keyboard_camera_yields_to_cuts_direct_gestures_and_new_ticks() {
        let mut limit = RenderLimit::load(Path::new("."));
        let now = Instant::now();
        let period = Duration::from_nanos(33_333_333);
        limit.begin(now, Some((1, period)));
        let from = orbit(Vec3::ZERO, 0., 1.);
        let to = orbit(Vec3::ZERO, 4., 1.);
        limit.keyboard_motion(from, to.target);
        let cut = orbit(Vec3::X * 900., 4., 1.);
        assert!(limit.present_keyboard(cut, 0.5).is_none());
        assert!(limit.present_keyboard(to, 0.5).is_some());
        limit.direct_camera_input();
        assert_eq!(limit.displayed_view(to.eye, to.view), to.view);
        assert!(limit.present_keyboard(to, 0.5).is_none());
        limit.keyboard_motion(from, to.target);
        limit.begin_camera_tick(to.eye);
        assert!(limit.present_keyboard(to, 0.5).is_none());
        limit.keyboard_motion(from, to.target);
        limit.begin(now, Some((2, period)));
        assert!(limit.present_keyboard(to, 0.5).is_none());
    }

    #[test]
    fn faster_draw_rate_cannot_replay_an_orbit_already_shown_at_its_endpoint() {
        let root = tempfile::tempdir().unwrap();
        let mut limit = RenderLimit::load(root.path());
        let now = Instant::now();
        let tick = Duration::from_nanos(33_333_333);
        let from = orbit(Vec3::ZERO, 0., 1.);
        let to = orbit(Vec3::ZERO, 6., 1.);

        limit.pending = 30;
        limit.accept().unwrap();
        assert!(limit.begin(now, Some((7, tick))));
        limit.begin_camera_tick(from.eye);
        limit.keyboard_motion(from, to.target);
        assert!(limit.due(now));
        let phase = limit.published_alpha(12, Some(now), now, true);
        assert_eq!(phase, Some(1.));
        assert!(limit.present_keyboard(to, phase.unwrap()).is_none());
        assert_eq!(limit.present_camera(to.eye, phase, false), to.eye);

        // Same client turn, now with an extra draw between logic ticks.
        limit.pending = 60;
        limit.accept().unwrap();
        let redraw = now + tick / 2;
        assert!(!limit.begin(redraw, Some((7, tick))));
        assert!(limit.due(redraw));
        let phase = limit.published_alpha(12, Some(now), redraw, true).unwrap();
        let shown = limit.present_keyboard(to, phase).map_or(to.eye, |v| v.0);
        assert_eq!(shown, to.eye);
        assert_eq!(limit.displayed_view(to.eye, to.view), to.view);

        let next = orbit(Vec3::ZERO, 12., 1.);
        limit.keyboard_motion(to, next.target);
        assert!(limit.present_keyboard(next, phase).is_some());
    }

    #[test]
    fn switching_camera_owner_retires_the_interrupted_turn_and_pan() {
        let mut limit = RenderLimit::load(Path::new("."));
        limit.begin(Instant::now(), Some((7, Duration::from_nanos(33_333_333))));
        let from = orbit(Vec3::ZERO, 0., 1.);
        let to = orbit(Vec3::ZERO, 4., 1.);
        for tracking in [false, true] {
            limit.begin_camera_tick(from.eye);
            limit.keyboard_motion(from, to.target);
            assert!(limit.present_keyboard(to, 0.25).is_some());
            if tracking {
                limit.track_drawable(to.eye, Vec3::ZERO);
            } else {
                limit.present_camera(to.eye, Some(0.5), false);
            }
            assert_eq!(limit.displayed_view(to.eye, to.view), to.view);
            assert!(limit.present_keyboard(to, 0.75).is_none());
            assert_eq!(limit.present_camera(to.eye, Some(0.75), true), to.eye);
        }
    }

    #[test]
    fn wheel_conserves_notches_at_different_rates_and_reverses_immediately() {
        let start = Instant::now();
        for rate in [30, 60, 144] {
            let mut limit = RenderLimit::load(Path::new("."));
            limit.queue_wheel(-1., None, start);
            assert!(limit.wheel_pending());
            let mut sum = 0.;
            for i in 1..=rate {
                let now = start + Duration::from_secs_f32(i as f32 / rate as f32);
                let Some((step, _)) = limit.take_wheel(now) else { break };
                assert!(step < 0. && step > -0.7);
                sum += step;
            }
            assert!((sum + 1.).abs() < 1e-5);
            limit.queue_wheel(-3., None, start);
            limit.queue_wheel(1., None, start);
            assert!(limit.take_wheel(start + Duration::from_millis(16)).unwrap().0 > 0.);
            limit.direct_camera_input();
            assert!(limit.take_wheel(start).is_none());
            assert!(!limit.wheel_pending());
        }
    }

    #[test]
    fn direct_drag_interrupts_tracking_until_the_next_tick() {
        let mut limit = RenderLimit::load(Path::new("."));
        limit.rate = 60;
        limit.begin(Instant::now(), Some((60, Duration::from_secs_f64(1. / 30.))));
        limit.begin_camera_tick(glam::Vec3::ZERO);
        let eye = glam::Vec3::X;
        assert_eq!(limit.present_camera(eye, Some(0.5), true), eye * 0.5);
        limit.direct_camera_input();
        assert_eq!(limit.displayed_eye(eye), eye);
        assert_eq!(limit.present_camera(eye, Some(0.1), true), eye);
        limit.begin_camera_tick(eye);
        assert_eq!(limit.present_camera(eye * 2., Some(0.5), true), eye * 1.5);
    }

    #[test]
    fn tracking_advances_on_every_draw_and_never_blends_camera_cuts() {
        let mut limit = RenderLimit::load(Path::new("."));
        let start = Instant::now();
        let tick = Duration::from_secs_f64(1. / 30.);
        for fps in [60, 120, 144] {
            limit.rate = fps;
            let mut eye = glam::Vec3::ZERO;
            let mut now = start;
            let mut draws = 0;
            let cadence = Some((u64::from(fps), tick));
            while draws < fps {
                if limit.begin(now, cadence) {
                    limit.begin_camera_tick(eye);
                    eye.x += 2.;
                }
                if limit.due(now) {
                    let display = limit.present_camera(eye, limit.alpha(), true);
                    let expected = draws as f32 * 60. / fps as f32;
                    assert!((display.x - expected).abs() < 0.001, "{fps} Hz draw {draws}: {display:?}");
                    assert_eq!(limit.displayed_eye(eye), display);
                    draws += 1;
                }
                now = limit.wake().unwrap();
            }
            let cut = eye + glam::Vec3::X * 500.;
            assert_eq!(limit.displayed_eye(cut), cut);
            assert_eq!(limit.present_camera(cut, Some(0.2), true), cut);
            assert_eq!(limit.present_camera(eye, Some(0.2), false), eye);
            assert_eq!(limit.present_camera(eye, None, true), eye);
        }
    }

    #[test]
    fn late_wake_does_not_shift_the_midpoint_or_rewrite_the_last_draw() {
        let mut limit = RenderLimit::load(Path::new("."));
        limit.rate = 60;
        let start = Instant::now();
        let cadence = Some((1, Duration::from_secs_f64(1. / 30.)));
        assert!(limit.begin(start, cadence));
        limit.begin_camera_tick(glam::Vec3::ZERO);
        assert!(limit.due(start));
        let late = start + Duration::from_millis(21);
        assert!(!limit.begin(late, cadence));
        assert!(limit.due(late));
        let midpoint = limit.present_camera(glam::Vec3::X, limit.alpha(), true);
        assert!((midpoint.x - 0.5).abs() < 0.001);
        assert!(limit.begin(start + Duration::from_millis(34), cadence));
        limit.begin_camera_tick(glam::Vec3::X);
        assert_eq!(limit.last_draw_eye(glam::Vec3::X * 2.), midpoint);
    }

    #[test]
    fn independent_deadlines_and_blends() {
        for hz in [15, 30, 45, 60] {
            for &fps in &RATES[1..] {
                let mut limit = RenderLimit::load(Path::new("."));
                limit.rate = fps;
                let tick = Duration::from_secs_f64(1. / hz as f64);
                let start = Instant::now();
                let mut now = start;
                let (mut ticks, mut draws) = (0, 0);
                let mut total = Duration::ZERO;
                while now < start + Duration::from_millis(999) {
                    if limit.begin(now, Some((1, tick))) {
                        ticks += 1;
                    }
                    if limit.due(now) {
                        if fps % hz == 0 && fps > hz {
                            let frames = fps / hz;
                            let expected = (draws % frames) as f32 / frames as f32;
                            assert!((limit.alpha().unwrap() - expected).abs() < 0.001);
                        }
                        total += limit.draw_delta().unwrap();
                        draws += 1;
                    }
                    let next = limit.wake().unwrap();
                    assert!(next > now);
                    now = next;
                }
                assert_eq!((ticks, draws), (hz, fps));
                assert!(total.abs_diff(Duration::from_secs(1)) < Duration::from_micros(50));
                assert!(limit.begin(now, None));
                assert!(limit.wake().is_none() && limit.alpha().is_none());
            }
        }
    }

    #[test]
    fn tracking_uses_the_same_location_on_either_side_of_a_worker_handoff() {
        let mut limit = RenderLimit::load(Path::new("."));
        let eye = glam::Vec3::new(100., 320., 600.);
        for n in 0..4 {
            let offset = glam::Vec3::X * (n as f32 / 4.);
            let shown = limit.track_drawable(eye, offset);
            let next = eye + glam::Vec3::X;
            assert_eq!(limit.track_drawable(next, offset - glam::Vec3::X), shown);
            assert_eq!(limit.displayed_eye(next), shown);
        }
    }

    #[test]
    fn tractor_advances_four_equal_distances_per_tick_despite_variable_collection_cost() {
        let mut limit = RenderLimit::load(Path::new("."));
        limit.rate = 120;
        let start = Instant::now();
        let tick = Duration::from_secs_f64(1. / 30.);
        for n in 0..120 {
            let now = start + tick * n / 4;
            limit.begin(now, Some((1, tick)));
            assert!(limit.due(now));
            // Lightweight poses arrive early. The full scene follows on
            // the second draw, with a different completion timestamp.
            let end = start + tick * (n / 4);
            let done = if n == 0 { end }
                else if n % 4 == 0 { end - tick / 6 }
                else { end + tick / 5 };
            let phase = limit.published_alpha(n / 4, Some(done), now, false).unwrap();
            let x = (n / 4) as f32 + phase;
            assert!((x - n as f32 / 4.).abs() < 0.0001, "draw {n} at {x}");
        }
    }

    #[test]
    fn full_scene_handoff_bridges_the_first_retained_draw() {
        let mut limit = RenderLimit::load(Path::new("."));
        limit.rate = 60;
        let start = Instant::now();
        let tick = Duration::from_secs_f64(1. / 30.);
        let mut last = 0.;
        for (ms, frame, completed) in [(0, 59, 0), (35, 59, 32), (52, 59, 32), (69, 60, 65)] {
            let now = start + Duration::from_millis(ms);
            limit.begin(now, Some((1, tick)));
            assert!(limit.due(now));
            let done = start + Duration::from_millis(completed);
            let phase = limit.published_alpha(frame, Some(done), now, true).unwrap();
            let pose = frame as f32 + phase;
            assert!(pose > last && phase <= 1., "{ms}ms: {last} -> {pose}");
            last = pose;
        }
    }

    #[test]
    fn in_flight_step_keeps_motion_through_missed_publications() {
        let mut limit = RenderLimit::load(Path::new("."));
        limit.rate = 60;
        let start = Instant::now();
        let tick = Duration::from_secs_f64(1. / 30.);
        let mut last = -1.;
        for n in 0..=7 {
            let now = start + tick * n / 2;
            limit.begin(now, Some((1, tick)));
            assert!(limit.due(now));
            let frame = u32::from(n >= 5);
            let done = if frame == 0 { start } else { start + tick * 5 / 2 };
            let phase = limit.published_alpha(frame, Some(done), now, n < 7).unwrap();
            let pose = frame as f32 + phase;
            assert!(pose > last && phase <= 1., "draw {n}: {last} -> {pose}");
            if n < 2 { assert!((pose - n as f32 * 0.5).abs() < 0.001); }
            last = pose;
        }
        assert_eq!(last, 2.);
    }

    #[test]
    fn resuming_a_held_frame_never_rewinds_the_paused_endpoint() {
        let mut limit = RenderLimit::load(Path::new("."));
        limit.rate = 120;
        let now = Instant::now();
        let tick = Duration::from_millis(33);
        limit.begin(now, None);
        assert!(limit.hold_frozen_draw(7, Some(17), true, false));
        let resumed = now + tick * 8;
        limit.begin(resumed, Some((7, tick)));
        assert!(limit.due(resumed));
        assert_eq!(limit.published_alpha(17, Some(now), resumed, true), Some(1.));
        assert_eq!(limit.published_alpha(17, None, resumed, false), Some(1.));
        assert_eq!(limit.published_alpha(18, Some(resumed), resumed, true), Some(0.));
        assert!(limit.hold_frozen_draw(7, Some(18), true, false));
        limit.begin(resumed, Some((8, tick)));
        assert!(limit.due(resumed));
        assert_eq!(limit.published_alpha(18, Some(resumed), resumed, true), Some(0.));
    }

    #[test]
    fn thaw_does_not_restart_a_partially_displayed_keyboard_turn() {
        let mut limit = RenderLimit::load(Path::new("."));
        limit.rate = 120;
        let tick = Duration::from_nanos(33_333_332);
        limit.begin(Instant::now(), Some((7, tick)));
        let from = orbit(Vec3::ZERO, 0., 1.);
        let to = orbit(Vec3::ZERO, 6., 1.);
        limit.begin_camera_tick(from.eye);
        limit.keyboard_motion(from, to.target);
        limit.draw_delta = Some(tick / 4);
        assert!(limit.present_keyboard(to, 0.25).is_some());
        assert!(limit.hold_frozen_draw(7, Some(17), false, true));
        assert_eq!(limit.present_camera(to.eye, None, false), to.eye);
        assert!(!limit.hold_frozen_draw(7, Some(17), false, false));
        assert!(limit.present_keyboard(to, 1.).is_none());
        assert_eq!(limit.displayed_view(to.eye, to.view), to.view);
        // A new key movement still starts its own segment on this tick.
        let next = orbit(Vec3::ZERO, 12., 1.);
        limit.keyboard_motion(to, next.target);
        assert!(limit.present_keyboard(next, 1.).is_some());
    }

    #[test]
    fn thawing_a_script_frozen_draw_never_replays_the_same_motion_segment() {
        let mut limit = RenderLimit::load(Path::new("."));
        limit.rate = 120;
        let start = Instant::now();
        let tick = Duration::from_nanos(33_333_332);
        limit.begin(start, Some((7, tick)));

        // A script freezes time without pausing the host's draw cadence.
        let frozen = start + tick / 4;
        assert!(limit.due(frozen));
        assert_eq!(limit.published_alpha(17, Some(start), frozen, true), Some(0.25));
        assert!(limit.hold_frozen_draw(7, Some(17), false, true));

        // The frozen draw already showed tick 17 at its endpoint.
        let thawed = start + tick / 2;
        assert!(limit.due(thawed));
        let phase = limit.published_alpha(17, Some(start), thawed, true);
        assert!(!limit.hold_frozen_draw(7, Some(17), false, false));
        assert_eq!(phase, Some(1.));
        assert_eq!(limit.published_alpha(18, Some(thawed), thawed, true), Some(0.));
    }

    #[test]
    fn speed_change_keeps_the_last_drawn_fraction_of_a_held_tick() {
        let mut limit = RenderLimit::load(Path::new("."));
        limit.rate = 120;
        let start = Instant::now();
        let tick = Duration::from_millis(32);
        let mut shown = 0.;
        for n in 0..4 {
            let now = start + Duration::from_millis(9 * n);
            limit.begin(now, Some((7, tick)));
            assert!(limit.due(now));
            shown = limit.published_alpha(12, None, now, false).unwrap();
        }
        assert!(shown > 0.7);
        let now = start + tick;
        assert!(limit.begin(now, Some((7, tick * 2))));
        assert!(limit.due(now));
        assert!(limit.published_alpha(12, None, now, false).unwrap() >= shown);
        assert!(limit.begin(now, Some((8, tick * 2))));
        assert!(limit.due(now));
        assert_eq!(limit.published_alpha(12, None, now, false), Some(0.));
    }

    #[test]
    fn a_late_worker_never_replays_the_previous_pose() {
        let mut limit = RenderLimit::load(Path::new("."));
        limit.rate = 120;
        let start = Instant::now();
        let tick = Duration::from_secs_f64(1. / 30.);
        let cadence = Some((7, tick));
        let mut now = start;
        let mut last = 0.;
        let mut raw_rewinds = 0;
        let mut raw = 0.;
        for n in 0..12 {
            limit.begin(now, cadence);
            assert!(limit.due(now));
            // The worker misses two deadlines before publishing frame 18.
            let id = if n < 10 { 17 } else { 18 };
            let completed = if id == 17 { start } else { start + tick * 2 + tick / 2 };
            let scheduled = limit.alpha().unwrap();
            if scheduled < raw { raw_rewinds += 1; }
            raw = scheduled;
            let blend = limit.published_alpha(id, Some(completed), now, false).unwrap();
            let pose = (id - 17) as f32 + blend;
            assert!(pose >= last, "draw {n}: {last} -> {pose}");
            if n < 10 {
                assert!((pose - (n as f32 * 0.25).min(1.)).abs() < 0.001);
            }
            last = pose;
            now += tick / 4;
        }
        assert_eq!(raw_rewinds, 2);
        assert!((last - 1.25).abs() < 0.001);
        // World changes may reuse an ID but never the previous phase.
        assert!(limit.begin(now, Some((8, tick))));
        assert!(limit.due(now));
        assert_eq!(limit.published_alpha(18, Some(now), now, false), Some(0.));
    }

    #[test]
    fn late_publication_does_not_repeat_an_already_displayed_endpoint() {
        let mut limit = RenderLimit::load(Path::new("."));
        limit.rate = 120;
        let start = Instant::now();
        let tick = Duration::from_secs_f64(1. / 30.);
        for n in 0..=5 {
            let now = start + tick * n / 4;
            limit.begin(now, Some((7, tick)));
            assert!(limit.due(now));
            let (id, done) = if n < 5 { (1, start) } else { (2, now) };
            let phase = limit.published_alpha(id, Some(done), now, false).unwrap();
            if n == 4 { assert_eq!(phase, 1.); }
            if n == 5 { assert!((phase - 0.25).abs() < 0.001, "stalled at {phase}"); }
        }
    }

    #[test]
    fn step_completed_during_drawable_wait_uses_its_actual_age() {
        let mut limit = RenderLimit::load(Path::new("."));
        limit.rate = 120;
        let start = Instant::now();
        let tick = Duration::from_secs_f64(1. / 30.);
        limit.begin(start, Some((7, tick)));
        assert!(limit.due(start));
        let done = start + tick / 4;
        let phase = limit.published_alpha(5, Some(done), done + tick / 2, false).unwrap();
        assert!((phase - 0.5).abs() < 0.001);
        assert_eq!(limit.last_draw, Some(start));
    }

    #[test]
    fn same_publication_holds_its_pose_without_worker_metadata() {
        let mut limit = RenderLimit::load(Path::new("."));
        limit.rate = 60;
        let tick = Duration::from_secs_f64(1. / 30.);
        let start = Instant::now();
        for (n, id, expected) in [(0, 9, 0.), (1, 9, 0.5), (2, 9, 0.5), (3, 9, 0.5), (4, 10, 0.)] {
            let now = start + tick * n / 2;
            limit.begin(now, Some((3, tick)));
            assert!(limit.due(now));
            let phase = limit.published_alpha(id, None, now, false).unwrap();
            assert!((phase - expected).abs() < 0.001, "draw {n}: {phase}");
        }
    }

    #[test]
    fn a_missed_draw_preserves_one_tick_without_replaying_presentation() {
        let mut limit = RenderLimit::load(Path::new("."));
        limit.rate = 120;
        let start = Instant::now();
        let tick = Duration::from_secs_f64(1. / 30.);
        let cadence = Some((1, tick));
        assert!(limit.begin(start, cadence));
        assert!(limit.due(start));

        let late = start + tick * 2 + Duration::from_millis(4);
        assert!(limit.begin(late, cadence));
        assert!(limit.due(late));
        assert_eq!(limit.alpha(), Some(1.));
        assert_eq!(limit.wake(), Some(start + tick * 2));
        assert!(limit.begin(late, cadence));
        assert!(!limit.due(late));
        assert!(!limit.begin(late, cadence));
        assert!(limit.begin(start + tick * 3, cadence));
    }

    #[test]
    fn unbounded_draws_do_not_drive_ticks_or_carry_across_worlds() {
        let mut limit = RenderLimit::load(Path::new("."));
        limit.rate = 0;
        let start = Instant::now();
        let tick = Duration::from_secs_f64(1. / 30.);
        assert!(limit.begin(start, Some((1, tick))));
        assert!(limit.due(start));
        for n in 1..8 {
            let now = start + tick * n / 8;
            assert!(!limit.begin(now, Some((1, tick))));
            assert!(limit.due(now));
            assert!((limit.alpha().unwrap() - n as f32 / 8.).abs() < 0.001);
        }
        let stalled = start + Duration::from_secs(3);
        assert!(limit.begin(stalled, Some((1, tick))));
        assert!(!limit.begin(stalled, Some((1, tick))));
        assert!(limit.begin(stalled, Some((2, tick))));
        assert!(limit.alpha().is_none());
    }

    #[test]
    fn cap_only_filters_available_draws() {
        for (updates, rate, draws) in [(30, 24, 24), (60, 30, 30), (15, 60, 15), (60, 0, 60)] {
            let mut limit = RenderLimit::load(Path::new("."));
            limit.rate = rate;
            let start = Instant::now();
            let actual = (0..updates)
                .filter(|i| limit.due(start + Duration::from_secs_f64(*i as f64 / updates as f64)))
                .count();
            assert_eq!(actual, draws);
            assert!(limit.due(start + Duration::from_secs(5)));
            assert_eq!(limit.due(start + Duration::from_secs(5)), rate == 0);
        }
    }

    #[test]
    fn settings_are_staged_and_profile_local() {
        let root = std::env::temp_dir().join(format!("generals-cap-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let mut limit = RenderLimit::load(&root);
        limit.pending = 24;
        limit.cancel();
        assert_eq!(limit.pending, DEFAULT_RATE);
        limit.pending = 45;
        limit.accept().unwrap();
        assert_eq!(RenderLimit::load(&root).pending, 45);
        std::fs::write(&limit.path, "999").unwrap();
        assert_eq!(RenderLimit::load(&root).pending, DEFAULT_RATE);
        std::fs::remove_file(limit.path).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
}
