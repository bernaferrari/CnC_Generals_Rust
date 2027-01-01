//! Windowed single-player render interpolation and legacy `-interpolate` mode.
//!
//! Logic advances in fixed 30 Hz steps while windowed presents may run much
//! faster. When enabled, object/projectile root
//! transforms from the previous and current presentation logic frames are
//! blended by the fractional progress toward the next logic tick and the
//! resulting root correction is applied to every render item owned by that
//! root, plus the object-anchored overlays (health bars, blob shadows,
//! order lines, radius decals). When disabled the collector is
//! untouched.
//!
//! Out of scope by design: already-emitted world-space particles and
//! particle emitters attached to units — emitted particles live in world
//! space and moving them with the unit would be wrong.
//!
//! Note: gameplay and render space coincide here
//! (`gameplay_to_render_transform` is the identity), so the same correction
//! applies to presentation object positions consumed by overlays.

use game_engine::common::fast_hash::FxHashMap;
use glam::{Mat4, Quat, Vec3};

use crate::game_logic::ObjectId;
use crate::graphics::render_item::{RenderItem, RenderItemOwner};

use crate::presentation_frame::{PresentationFrame, ScenePublication};
use std::sync::Arc;
#[cfg(feature = "game_client")]
use crate::presentation_frame::PresentationCameraFade;
use crate::presentation_frame::render_worker::InterpKey;

/// Root translation jumps beyond this distance are teleports/spawns/load-ins
/// and must snap instead of smearing across the gap.
const TELEPORT_DISTANCE: f32 = 120.0;

/// Determinants below this are degenerate roots (e.g. zero scale) that must
/// not produce a blend.
const MIN_ROOT_DETERMINANT: f32 = 1.0e-6;

/// Classify once per logic segment. Translating a fixed basis through
/// scale/rotation decomposition can deform sheared parts even at alpha zero.
struct MovingRoot {
    key: InterpKey,
    motion: RootMotion,
}

enum RootMotion {
    Translation { from_end: Vec3, end_offset: Vec3 },
    Transform {
        previous: (Vec3, Quat, Vec3),
        current: (Vec3, Quat, Vec3),
        anchor_inverse: Mat4,
    },
}

/// The CPU and indirect draws consume the same admitted displacement and lag.
/// Retained poses are relative to an older collection and stay CPU-resolved.
#[derive(Clone, Copy)]
enum Correction {
    Translation { delta: Vec3, lag: f32 },
    Matrix(Mat4),
}

impl Correction {
    fn matrix(self) -> Mat4 {
        match self {
            Self::Translation { delta, lag } => Mat4::from_translation(delta * lag),
            Self::Matrix(matrix) => matrix,
        }
    }

    fn apply(self, item: &mut RenderItem, original: Mat4) {
        let matrix = self.matrix() * original;
        if item.world_matrix != matrix {
            item.set_world_matrix(matrix);
        }
        item.rigid_motion = match self {
            Self::Translation { delta, lag } => {
                let end = (original * item.mesh_local_transform.w_axis).truncate();
                Some((end, delta, lag))
            }
            Self::Matrix(_) => None,
        };
    }
}

impl MovingRoot {
    fn between(key: InterpKey, prev: Mat4, curr: Mat4, anchor: Mat4) -> Option<Self> {
        if prev == curr || !roots_blendable(&prev, &curr) {
            return None;
        }
        let same_basis = |m: Mat4| {
            m.x_axis == curr.x_axis && m.y_axis == curr.y_axis && m.z_axis == curr.z_axis
        };
        let motion = if same_basis(prev) && same_basis(anchor) {
            RootMotion::Translation {
                from_end: (prev.w_axis - curr.w_axis).truncate(),
                end_offset: (curr.w_axis - anchor.w_axis).truncate(),
            }
        } else {
            RootMotion::Transform {
                previous: prev.to_scale_rotation_translation(),
                current: curr.to_scale_rotation_translation(),
                anchor_inverse: anchor.inverse(),
            }
        };
        Some(Self { key, motion })
    }

    fn correction(&self, lag: f32, retained: bool) -> Correction {
        match self.motion {
            RootMotion::Translation { from_end, end_offset } => {
                if retained {
                    Correction::Matrix(Mat4::from_translation(end_offset + from_end * lag))
                } else {
                    Correction::Translation { delta: from_end, lag }
                }
            }
            RootMotion::Transform { previous, current, anchor_inverse } => {
                let alpha = 1. - lag;
                Correction::Matrix(Mat4::from_scale_rotation_translation(
                    previous.0.lerp(current.0, alpha),
                    previous.1.slerp(current.1, alpha),
                    previous.2.lerp(current.2, alpha),
                ) * anchor_inverse)
            }
        }
    }
}

#[derive(Default)]
pub(super) struct RenderInterpolation {
    enabled: bool,
    /// Alpha for the current render. `None` or >= 1.0 presents the current
    /// logic frame with no blend.
    alpha: Option<f32>,
    /// A cadence restart may supply a younger phase before the next tick.
    /// Keep the phase shared by meshes, camera and effects across that restart.
    displayed_phase: Option<((u64, u32), f32)>,
    /// Full collection that owns the roots. Retained steps advance the tick
    /// without replacing this anchor or keeping the entire scene alive.
    anchor: Option<Arc<ScenePublication>>,
    /// Last accepted tick, including retained steps.
    curr_frame: Option<u32>,
    world_epoch: u64,
    #[cfg(feature = "game_client")]
    fade: FadeSegment,
    span_ticks: u32,
    prev_roots: FxHashMap<InterpKey, Mat4>,
    curr_roots: FxHashMap<InterpKey, Mat4>,
    /// Keys present in both snapshots whose roots differ and pass the blend
    /// guards (finite, non-degenerate, not a teleport). Rebuilt once per
    /// presentation logic frame.
    moving: Vec<MovingRoot>,
    // Reused indexed slots keep parallel math independent of commit order.
    blended: Vec<Correction>,
    /// Per-render corrections for `moving`, keyed non-identity only.
    /// Recomputed each prepare since alpha changes per render.
    corrections: FxHashMap<InterpKey, Correction>,
    // During a retained draw curr_roots stays at the collection pose.
    // Rotate only deviations from it, including returns to the anchor.
    held: Option<(u32, crate::platform::MonotonicInstant)>,
    #[cfg(feature = "game_client")]
    effects: Option<std::sync::Arc<crate::presentation_frame::StepEffects>>,
    moved_items: usize,
    previous_displacements: FxHashMap<InterpKey, Mat4>,
    displacements: FxHashMap<InterpKey, Mat4>,
    // Only moving items need an extra matrix. Sorting can permute or drop items.
    sources: Vec<(InterpKey, Mat4, f32)>,
}

// ScriptEngine advances fades in logic ticks, including the 33-tick map
// and save intro. Only the color of the displayed quad is interpolated.
#[cfg(feature = "game_client")]
#[derive(Default)]
struct FadeSegment {
    last: Option<(u64, u32, PresentationCameraFade)>,
    from: Option<f32>,
}

#[cfg(feature = "game_client")]
impl FadeSegment {
    fn sample(
        &mut self,
        epoch: u64,
        tick: u32,
        fade: PresentationCameraFade,
        alpha: Option<f32>,
    ) -> PresentationCameraFade {
        if fade.fade == 0 || alpha.is_none() {
            *self = Self::default();
            return fade;
        }
        let next = (epoch, tick, fade);
        if self.last != Some(next) {
            self.from = self.last.and_then(|(world, frame, previous)| {
                (world == epoch && tick.checked_sub(frame) == Some(1) && previous.fade == fade.fade)
                    .then_some(previous.intensity)
            });
            self.last = Some(next);
        }
        let (Some(from), Some(t)) = (self.from, alpha) else { return fade };
        if !(0.0..1.0).contains(&t) {
            return fade;
        }
        let intensity = from + (fade.intensity - from) * t;
        // W3DStatusCircle packs the intensity into all three color channels.
        let channel = (255. * intensity.clamp(0., 1.)) as u32;
        PresentationCameraFade { diffuse: 0xff00_0000 | channel * 0x010101, intensity, ..fade }
    }
}

impl RenderInterpolation {
    fn anchored_to(&self, publication: &Arc<ScenePublication>) -> bool {
        self.anchor.as_ref().is_some_and(|anchor| Arc::ptr_eq(anchor, publication))
    }

    #[cfg(feature = "game_client")]
    pub(super) fn camera_fade(&mut self, frame: &PresentationFrame) -> PresentationCameraFade {
        // A retained motion step can run ahead of the last full observation.
        // Its alpha belongs to a different tick. Don't replay an old fade.
        let alpha = self.alpha.filter(|_| self.enabled && self.curr_frame == Some(frame.frame.0));
        self.fade.sample(frame.poses.host_physics_visuals.world_epoch, frame.frame.0, frame.camera.fade, alpha)
    }

    // If rendering missed one or two ticks, interpolate only the last
    // tick of that interval. Replaying the entire interval would rewind
    // the pose at the next draw. Never bridge a world change or a seek.
    fn begin_snapshot(&mut self, id: u32, epoch: u64) {
        let gap = self.curr_frame.and_then(|last| id.checked_sub(last));
        if let Some(span @ 1..=3) = gap && epoch == self.world_epoch {
            std::mem::swap(&mut self.prev_roots, &mut self.curr_roots);
            self.span_ticks = span;
        } else {
            self.prev_roots.clear();
            self.span_ticks = 1;
        }
        self.curr_roots.clear();
        self.curr_frame = Some(id);
        self.world_epoch = epoch;
    }

    /// A worker burst can include a turn, a spawn or a teleport. Use the
    /// actual last segment instead of extrapolating it from a longer chord.
    fn install_predecessor(&mut self, previous: &PresentationFrame, next: &PresentationFrame) {
        let id = next.frame.0;
        if !self.enabled
            || !Arc::ptr_eq(&previous.publication.radar_owner, &next.publication.radar_owner)
            || id.checked_sub(previous.frame.0) != Some(1)
            || !matches!(
                self.curr_frame.and_then(|last| id.checked_sub(last)),
                Some(2..=3)
            )
        {
            return;
        }
        #[cfg(feature = "game_client")]
        if previous.poses.host_physics_visuals.world_epoch != self.world_epoch
            || next.poses.host_physics_visuals.world_epoch != self.world_epoch
        {
            return;
        }
        // prepare() will rotate this directly into prev_roots. No intermediate
        // correction map, draw index or retained scene is needed.
        self.held = None;
        self.previous_displacements.clear();
        self.displacements.clear();
        self.anchor = Some(previous.publication.clone());
        previous.project_interpolation_roots(&mut self.curr_roots);
        self.curr_frame = Some(previous.frame.0);
    }

    #[cfg(feature = "game_client")]
    fn advance_retained(&mut self, step: &crate::presentation_frame::render_worker::WorldStep) {
        let Some(last) = self.curr_frame else { return };
        if !self.anchored_to(&step.anchor)
            || self.world_epoch != step.epoch
            || last >= step.frame
            || self.held.map(|(base, _)| base).or(self.curr_frame) != Some(step.base)
        {
            return;
        }
        let gap = step.frame - last;
        self.held = Some((step.base, step.completed));
        self.effects = Some(step.effects.clone());
        self.curr_frame = Some(step.frame);
        // Zero means that there is no usable predecessor across this gap.
        self.span_ticks = if gap <= 3 { gap } else { 0 };
        std::mem::swap(&mut self.previous_displacements, &mut self.displacements);
        self.displacements.clear();
        self.moving.clear();
        // Hidden objects have no published transform. A tracking camera
        // can still reference the last selection until the full frame arrives.
        // Hold the pose actually shown, never an unseen endpoint or a return
        // to the collection anchor. Visible omissions still mean zero delta.
        for &key in &step.effects.hidden {
            if let Some(&shown) = self.corrections.get(&key) {
                self.displacements.insert(key, shown.matrix());
            }
        }
        for &(key, delta) in &step.changes {
            let Some(&anchor) = self.curr_roots.get(&key) else { continue };
            self.displacements.insert(key, delta);
            if self.span_ticks != 0 {
                let prev = self.previous_displacements.get(&key).map_or(anchor, |d| *d * anchor);
                self.moving.extend(MovingRoot::between(key, prev, delta * anchor, anchor));
            }
        }
        if self.span_ticks != 0 {
            for (&key, &delta) in &self.previous_displacements {
                if !self.displacements.contains_key(&key) && !step.effects.hidden.contains(&key) {
                    let anchor = self.curr_roots[&key];
                    self.moving.extend(MovingRoot::between(key, delta * anchor, anchor, anchor));
                }
            }
        }
    }

    /// Only the predecessor of the next full collection needs absolute roots.
    /// When the full frame matches the last step, preserve its in-flight blend.
    fn finish_retained(&mut self, same_tick: bool) {
        let deltas = if same_tick { &self.previous_displacements } else { &self.displacements };
        for (key, delta) in deltas {
            if let Some(root) = self.curr_roots.get_mut(key) {
                *root = *delta * *root;
            }
        }
        if same_tick {
            if self.span_ticks == 0 {
                self.prev_roots.clear();
            } else {
                std::mem::swap(&mut self.prev_roots, &mut self.curr_roots);
            }
        }
        self.previous_displacements.clear();
        self.displacements.clear();
    }

    // Draw timing is chosen before prepare() rotates the roots. A restored
    // world can reuse the old collection's tick without owning its step.
    fn retained_step_for(
        &self,
        frame: &PresentationFrame,
    ) -> Option<(u32, crate::platform::MonotonicInstant)> {
        let (base, time) = self.held?;
        #[cfg(feature = "game_client")]
        if self.world_epoch != frame.poses.host_physics_visuals.world_epoch {
            return None;
        }
        (base == frame.frame.0 && self.anchored_to(&frame.publication))
            .then_some((self.curr_frame?, time))
    }

    /// Refresh corrections for this render against the installed presentation
    /// frame. Runs once per render, before collect and overlays read the
    /// correction map. Root snapshots rotate when the presentation logic
    /// frame advances (short gaps retain the last pose; a long gap or
    /// decrease clears both so nothing blends across a load/reset/seek) and
    /// are refreshed on a new publication, even at the same tick. Repeated
    /// draws of that publication reuse both snapshots.
    fn prepare(&mut self, frame: Option<&crate::presentation_frame::PresentationFrame>) {
        let Some(frame) = frame else {
            self.displayed_phase = None;
            self.corrections.clear();
            return;
        };
        let id = frame.frame.0;
        #[cfg(feature = "game_client")]
        let epoch = frame.poses.host_physics_visuals.world_epoch;
        #[cfg(not(feature = "game_client"))]
        let epoch = 0;
        if self.anchor.as_ref().is_some_and(|anchor| {
            !Arc::ptr_eq(&anchor.radar_owner, &frame.publication.radar_owner)
        }) {
            // A new map can reuse the epoch, tick and object IDs. Never blend
            // its first observation against the previous map.
            self.curr_frame = None;
            self.displayed_phase = None;
        }
        // A retained step moves objects beyond the full scene's anchor.
        // Disabling blending must keep that displacement and visibility.
        let retained = self.retained_step_for(frame);
        let key = (epoch, retained.map_or(id, |(tick, _)| tick));
        let floor = self.displayed_phase
            .filter(|&(previous, _)| previous == key)
            .map_or(0., |(_, phase)| phase);
        self.alpha = self.alpha.filter(|phase| self.enabled && phase.is_finite())
            .map(|phase| phase.clamp(floor, 1.));
        // An unpaced draw shows the endpoint, even if pacing resumes mid-tick.
        self.displayed_phase = Some((key, self.alpha.unwrap_or(1.)));
        if retained.is_some() {
            self.refresh_corrections();
            return;
        }
        if !self.enabled && self.held.is_none() {
            // An unpaced full draw needs no root projection. Discard the
            // previous pair so a later draw cannot blend from a stale tick.
            self.curr_frame = None;
            self.anchor = Some(frame.publication.clone());
            self.corrections.clear();
            return;
        }
        // The full scene catches up to a pose that may already have been
        // displayed. Re-anchor it without moving the display clock backward.
        let replaced = self.held.take().is_some();
        #[cfg(feature = "game_client")]
        { self.effects = None; }
        let same_tick = self.curr_frame == Some(id) && self.world_epoch == epoch;
        if replaced {
            self.finish_retained(same_tick);
        }
        if !same_tick || replaced || !self.anchored_to(&frame.publication) {
            self.anchor = Some(frame.publication.clone());
            if !same_tick {
                self.begin_snapshot(id, epoch);
            }
            // Projection and root capture share one snapshot. The collector
            // takes the remaining indices after applying display interpolation.
            let rows = frame.unit_render_inputs_shared();
            self.curr_roots = frame.take_render_roots(&rows);
            self.rebuild_moving();
        }
        self.refresh_corrections();
    }

    /// Recompute `corrections` from `moving` at the current alpha. No-op for
    /// `None` or >= 1.0 alpha (current-frame rendering needs no correction).
    fn refresh_corrections(&mut self) {
        self.corrections.clear();
        self.corrections
            .extend(self.displacements.iter().map(|(&k, &m)| (k, Correction::Matrix(m))));
        let Some(alpha) = self.alpha else {
            return;
        };
        if !(alpha < 1.0) {
            return;
        }
        let lag = (1. - alpha) / self.span_ticks.max(1) as f32;
        let retained = self.held.is_some();
        let parallel = self.moving.len() >= 1024 && rayon::current_num_threads() > 1;
        if parallel {
            use rayon::prelude::*;
            self.moving.par_iter().with_min_len(384)
                .map(|root| root.correction(lag, retained)).collect_into_vec(&mut self.blended);
        }
        for (i, root) in self.moving.iter().enumerate() {
            let correction = if parallel { self.blended[i] } else { root.correction(lag, retained) };
            if correction.matrix() != Mat4::IDENTITY {
                self.corrections.insert(root.key, correction);
            } else {
                self.corrections.remove(&root.key);
            }
        }
    }

    /// Recompute `moving` for the current prev/curr pair: roots must exist
    /// in both snapshots, differ, and pass the blend guards.
    fn rebuild_moving(&mut self) {
        self.moving.clear();
        for (&key, &curr) in self.curr_roots.iter() {
            let Some(&prev) = self.prev_roots.get(&key) else {
                continue;
            };
            self.moving.extend(MovingRoot::between(key, prev, curr, curr));
        }
    }

    /// The correction this render applies to an object root, `None` when the
    /// object is stationary, unknown, blended-out, or interpolation is off.
    pub(super) fn object_correction(&self, object_id: ObjectId) -> Option<Mat4> {
        self.corrections.get(&InterpKey::Object(object_id)).copied().map(Correction::matrix)
    }

    /// Simulation ticks shown on screen: motion solved for drawing follows
    /// this clock, so pause, slow motion and dropped frames stay coherent.
    pub(super) fn shown_tick(&self, logic_frame: u32) -> f64 {
        // refresh_corrections interpolates just the last tick, even after
        // a skipped publication. The collection tick can also lag a held step.
        let tick = self.held.and(self.curr_frame).unwrap_or(logic_frame);
        let lag = self.alpha.filter(|_| self.enabled)
            .map_or(0., |alpha| 1. - alpha.clamp(0., 1.));
        f64::from(tick) - f64::from(lag)
    }

    /// A decal follows the draw module's render object, including any local
    /// offset. Its installed pose is the unblended logic pose, whereas mesh
    /// items have already been corrected in `apply_to_items`.
    pub(super) fn projected_shadow_world(&self, object_id: ObjectId, world: Mat4) -> Mat4 {
        self.object_correction(object_id)
            .map_or(world, |correction| correction * world)
    }

    /// Project the same point of a submitted mesh on each draw. Using the
    /// expected interpolation correction here would hide a stale mesh matrix.
    /// Undo the collected part offset so sorting or a different visible part
    /// cannot move the probe. Only called by the opt-in presentation trace.
    pub(super) fn trace_mesh_ndc(
        &self,
        item: &RenderItem,
        anchor: Vec3,
        view_projection: Mat4,
        (min, max): (glam::Vec2, glam::Vec2),
    ) -> Option<glam::Vec2> {
        if item.presentation_opacity <= 0. {
            return None;
        }
        let original = match item.interpolation_source {
            Some(index) => self.sources.get(index.get() as usize - 1)?.1,
            None => item.world_matrix,
        };
        if original.determinant().abs() <= MIN_ROOT_DETERMINANT {
            return None;
        }
        let local = original.inverse().transform_point3(anchor);
        let mut shown = item.world_matrix.transform_point3(local);
        if let Some((end, delta, lag)) = item.rigid_motion {
            // The GPU replaces the mesh translation with this rigid sample.
            let cpu = (item.world_matrix * item.mesh_local_transform.w_axis).truncate();
            shown += end + delta * lag - cpu;
        }
        let clip = view_projection * shown.extend(1.);
        if !clip.is_finite() || clip.w <= 1e-7 {
            return None;
        }
        // Viewport bounds use a top-left origin. Report full-surface NDC.
        let local = clip.truncate().truncate() / clip.w;
        let center = (min + max - glam::Vec2::ONE) * glam::Vec2::new(1., -1.);
        let point = center + local * (max - min);
        point.is_finite().then_some(point)
    }

    fn has_hidden(&self) -> bool {
        #[cfg(feature = "game_client")]
        if self.held.is_some() && self.effects.as_ref().is_some_and(|fx| !fx.hidden.is_empty()) {
            return true;
        }
        false
    }

    pub(super) fn hidden(&self, _key: InterpKey) -> bool {
        #[cfg(feature = "game_client")]
        if self.held.is_some() && self.effects.as_ref().is_some_and(|fx| fx.hidden.contains(&_key)) {
            return true;
        }
        false
    }

    /// Rebuild from the unblended tick pose on every display frame. Applying
    /// a second correction to the last render would accumulate translation.
    pub(super) fn refresh_retained(&mut self, items: &mut [RenderItem]) {
        self.moved_items = 0;
        if self.sources.is_empty() && self.corrections.is_empty() && !self.has_hidden() {
            return;
        }
        for item in items {
            // A stationary mesh can begin moving while the worker owns it.
            let before = item.world_matrix;
            if let Some(index) = item.interpolation_source {
                let (key, original, opacity) = self.sources[index.get() as usize - 1];
                item.presentation_opacity = if self.hidden(key) { 0. } else { opacity };
                self.corrections.get(&key).copied()
                    .unwrap_or(Correction::Matrix(Mat4::IDENTITY))
                    .apply(item, original);
            } else {
                self.apply_to_items(std::slice::from_mut(item));
            }
            self.moved_items += usize::from(before != item.world_matrix);
        }
    }

    /// Rewrites `items`' world matrices to the alpha-blended root pose.
    /// `C = blend(prev, curr, alpha) * curr.inverse()` maps the current root
    /// pose onto the blended pose while preserving each mesh's local offset.
    fn apply_to_items(&mut self, items: &mut [RenderItem]) {
        if (!self.enabled && self.held.is_none())
            || (self.corrections.is_empty() && !self.has_hidden())
        {
            return;
        }
        for item in items {
            // The remains solver has taken ownership of the final pose.
            if item.is_relic() || item.ruin.is_some() || item.shadow_only { continue; }
            let key = match item.owner {
                RenderItemOwner::Object(id) => InterpKey::Object(id),
                RenderItemOwner::PresentationProjectile(id) => InterpKey::Projectile(id),
                RenderItemOwner::LegacyProjectile(id) => InterpKey::LegacyProjectile(id),
                _ => continue,
            };
            let hidden = self.hidden(key);
            let correction = self.corrections.get(&key);
            if !hidden && correction.is_none() { continue; }
            self.sources.push((key, item.world_matrix, item.presentation_opacity));
            if hidden { item.presentation_opacity = 0.; }
            item.interpolation_source = std::num::NonZeroU32::new(self.sources.len() as u32);
            if let Some(&c) = correction {
                c.apply(item, item.world_matrix);
            }
        }
    }
}

/// Guard for whether a prev/curr root pair can blend at all: both finite,
/// non-degenerate, and not a teleport/spawn/load-in distance apart.
fn roots_blendable(prev: &Mat4, curr: &Mat4) -> bool {
    prev.is_finite()
        && curr.is_finite()
        && prev.determinant().abs() > MIN_ROOT_DETERMINANT
        && curr.determinant().abs() > MIN_ROOT_DETERMINANT
        && prev.w_axis.truncate().distance(curr.w_axis.truncate()) <= TELEPORT_DISTANCE
}

impl super::RenderPipeline {
    /// Enable between-tick rendering or the legacy accumulator path.
    pub(crate) fn set_render_interpolation_enabled(&mut self, enabled: bool) {
        self.interpolation.enabled = enabled;
    }

    /// Per-render alpha from the window scheduler or logic accumulator. `None`
    /// (or >= 1.0) presents the current logic frame with no blend.
    pub(crate) fn set_interpolation_alpha(&mut self, alpha: Option<f32>) {
        self.interpolation.alpha = alpha;
    }

    pub(crate) fn install_interpolation_predecessor(
        &mut self,
        previous: &PresentationFrame,
        next: &PresentationFrame,
    ) {
        self.interpolation.install_predecessor(previous, next);
    }

    #[cfg(feature = "game_client")]
    pub(crate) fn advance_world_step(
        &mut self,
        step: &crate::presentation_frame::render_worker::WorldStep,
    ) {
        self.interpolation.advance_retained(step);
    }

    #[cfg(feature = "game_client")]
    pub(crate) fn retained_effects(&self, base: u32, tick: u32)
        -> Option<std::sync::Arc<crate::presentation_frame::StepEffects>>
    {
        let (current, _) = self.retained_step(base)?;
        (tick == current).then(|| self.interpolation.effects.clone()).flatten()
    }

    pub(crate) fn moved_retained_items(&self) -> usize {
        self.interpolation.moved_items
    }

    pub(crate) fn retained_step(&self, base: u32) -> Option<(u32, crate::platform::MonotonicInstant)> {
        let frame = self.presentation_frame.as_deref().filter(|f| f.frame.0 == base)?;
        self.interpolation.retained_step_for(frame)
    }

    /// Refresh interpolation corrections for this render. Runs immediately
    /// after `set_interpolation_alpha`, before collect and overlay packing,
    /// so every consumer sees the same correction map.
    /// Return the resolved phase for the camera, effects and draw trace.
    pub(crate) fn prepare_interpolation(&mut self) -> Option<f32> {
        let frame = self.presentation_frame.as_deref();
        self.interpolation.prepare(frame);
        self.interpolation.alpha
    }

    /// The root correction this render applies to an object's mesh, for
    /// overlay consumers that anchor to that object.
    pub(crate) fn interpolated_object_correction(&self, object_id: ObjectId) -> Option<Mat4> {
        self.interpolation.object_correction(object_id)
    }

    /// `point` moved to the blended pose for `object_id`; unchanged when the
    /// object has no correction this render (idle, unknown, or disabled).
    pub(crate) fn interpolate_object_point(&self, object_id: ObjectId, point: Vec3) -> Vec3 {
        self.interpolated_object_correction(object_id)
            .map_or(point, |correction| correction.transform_point3(point))
    }

    pub(super) fn begin_item_collection(&mut self) {
        self.interpolation.sources.clear();
    }

    /// Apply corrections to items pushed since `items_start` of this collect.
    pub(super) fn interpolation_apply(&mut self, items_start: usize) {
        if items_start >= self.render_items.len() {
            return;
        }
        self.interpolation
            .apply_to_items(&mut self.render_items[items_start..]);
    }
}

#[cfg(test)]
mod tests {
    use super::super::RenderPass;
    use super::*;
    use crate::assets::W3DMaterial;
    use glam::Vec3;

    #[cfg(feature = "game_client")]
    #[test]
    fn load_fade_uses_render_phase_without_replaying_a_different_world() {
        let mut segment = FadeSegment::default();
        let start = PresentationCameraFade { fade: 4, intensity: 0., diffuse: 0xff000000 };
        let next = PresentationCameraFade { intensity: 1. / 34., diffuse: 0xff070707, ..start };
        assert_eq!(segment.sample(3, 1, start, Some(0.5)), start);
        assert_eq!(segment.sample(3, 2, next, Some(0.)), start);
        let mid = segment.sample(3, 2, next, Some(0.5));
        assert_eq!(mid.intensity, 0.5 / 34.);
        assert_eq!(mid.diffuse, 0xff030303);
        assert_eq!(segment.sample(3, 2, next, Some(1.)), next);
        assert_eq!(segment.sample(4, 3, start, Some(0.5)), start);
        assert_eq!(segment.sample(4, 5, next, Some(0.5)), next);
        let flash = PresentationCameraFade { fade: 2, ..start };
        assert_eq!(segment.sample(4, 6, flash, Some(0.5)), flash);
        assert_eq!(segment.sample(4, 7, next, None), next);
        assert_eq!(segment.sample(4, 8, start, Some(0.5)), start);
    }

    fn object_item(id: u32, matrix: Mat4) -> RenderItem {
        RenderItem::new(
            ObjectId(id),
            "interp-test".to_string(),
            0,
            matrix.w_axis.truncate(),
            matrix,
            &W3DMaterial::default(),
            RenderPass::ForwardOpaque,
        )
    }

    fn interp_with_roots(
        prev: &[(u32, Mat4)],
        curr: &[(u32, Mat4)],
        alpha: Option<f32>,
    ) -> RenderInterpolation {
        let mut interp = RenderInterpolation {
            enabled: true,
            ..Default::default()
        };
        for (id, root) in prev {
            interp
                .prev_roots
                .insert(InterpKey::Object(ObjectId(*id)), *root);
        }
        for (id, root) in curr {
            interp
                .curr_roots
                .insert(InterpKey::Object(ObjectId(*id)), *root);
        }
        interp.anchor = Some(Default::default());
        interp.curr_frame = Some(2);
        interp.rebuild_moving();
        interp.alpha = alpha;
        interp.refresh_corrections();
        interp
    }

    #[cfg(feature = "game_client")]
    #[test]
    fn retained_visibility_restores_original_opacity_and_rejects_stale_steps() {
        use crate::presentation_frame::render_worker::WorldStep;
        let root = Mat4::IDENTITY;
        let mut items = [object_item(1, root)];
        items[0].presentation_opacity = 0.6;
        let mut interp = interp_with_roots(&[(1, root)], &[(1, root)], Some(1.));
        let mut step = WorldStep {
            anchor: interp.anchor.clone().unwrap(),
            effects: Default::default(), base: 2, epoch: 0, frame: 3,
            completed: crate::platform::MonotonicInstant::now(), changes: Vec::new(),
        };
        std::sync::Arc::get_mut(&mut step.effects).unwrap().hidden.insert(InterpKey::Object(ObjectId(1)));
        interp.advance_retained(&step);
        interp.refresh_retained(&mut items);
        assert_eq!(items[0].presentation_opacity, 0.);
        step.effects = Default::default();
        interp.advance_retained(&step);
        interp.refresh_retained(&mut items);
        assert_eq!(items[0].presentation_opacity, 0.);
        step.frame += 1;
        interp.advance_retained(&step);
        interp.refresh_retained(&mut items);
        assert_eq!(items[0].presentation_opacity, 0.6);
    }

    #[cfg(feature = "game_client")]
    #[test]
    fn hidden_tracking_target_keeps_its_last_visible_pose_between_collections() {
        use crate::presentation_frame::render_worker::WorldStep;
        let root = Mat4::IDENTITY;
        let key = InterpKey::Object(ObjectId(1));
        let mut items = [object_item(1, root)];
        let mut interp = interp_with_roots(&[(1, root)], &[(1, root)], Some(0.75));
        let mut step = WorldStep {
            anchor: interp.anchor.clone().unwrap(),
            effects: Default::default(), base: 2, epoch: 0, frame: 3,
            completed: crate::platform::MonotonicInstant::now(),
            changes: vec![(key, Mat4::from_translation(Vec3::X * 4.))],
        };
        interp.advance_retained(&step);
        interp.refresh_corrections();
        interp.refresh_retained(&mut items);
        assert_eq!(items[0].world_matrix.w_axis.x, 3.);
        step.changes.clear();
        step.effects = Default::default();
        std::sync::Arc::get_mut(&mut step.effects).unwrap().hidden.insert(key);
        for alpha in [0.5, 1.] {
            step.frame += 1;
            interp.alpha = Some(alpha);
            interp.advance_retained(&step);
            interp.refresh_corrections();
            interp.refresh_retained(&mut items);
            assert_eq!(items[0].presentation_opacity, 0.);
            assert_eq!(interp.object_correction(ObjectId(1)).unwrap().w_axis.x, 3.);
        }
        step.frame += 1;
        step.effects = Default::default();
        interp.advance_retained(&step);
        interp.refresh_corrections();
        interp.refresh_retained(&mut items);
        assert_eq!(items[0].world_matrix, root);
        assert_eq!(items[0].presentation_opacity, 1.);
    }

    #[cfg(feature = "game_client")]
    #[test]
    fn reused_collection_tick_rejects_old_step_before_draw_timing() {
        use crate::presentation_frame::render_worker::WorldStep;

        let mut logic = crate::game_logic::GameLogic::new();
        logic.timing.frame = 12;
        let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        let mut interp = RenderInterpolation { enabled: true, ..Default::default() };
        interp.prepare(Some(&frame));
        let mut step = WorldStep {
            anchor: interp.anchor.clone().unwrap(),
            effects: Default::default(),
            base: 12,
            epoch: frame.poses.host_physics_visuals.world_epoch,
            frame: 13,
            completed: crate::platform::MonotonicInstant::now(),
            changes: Vec::new(),
        };
        interp.advance_retained(&step);
        assert_eq!(interp.retained_step_for(&frame), Some((13, step.completed)));

        // Main asks for the draw tick before preparing the replacement frame.
        frame.poses.host_physics_visuals.world_epoch += 1;
        assert_eq!(interp.retained_step_for(&frame), None);
        interp.prepare(Some(&frame));
        assert_eq!(interp.curr_frame, Some(12));
        assert!(interp.effects.is_none());
        step.epoch = frame.poses.host_physics_visuals.world_epoch;
        interp.advance_retained(&step);
        assert_eq!(interp.retained_step_for(&frame), Some((13, step.completed)));
    }

    #[cfg(feature = "game_client")]
    #[test]
    fn fresh_steps_move_previously_stationary_items_from_one_anchor() {
        use crate::presentation_frame::render_worker::WorldStep;
        let root = Mat4::from_translation(Vec3::X * 10.);
        let child = Mat4::from_translation(Vec3::X * 12.);
        let mut items = [object_item(1, child), object_item(2, root)];
        let mut interp = interp_with_roots(&[(1, root)], &[(1, root)], Some(1.));
        interp.apply_to_items(&mut items);
        assert!(items[0].interpolation_source.is_none());
        let mut step = WorldStep {
            anchor: interp.anchor.clone().unwrap(),
            effects: Default::default(),
            base: 2,
            epoch: 0,
            frame: 3,
            completed: crate::platform::MonotonicInstant::now(),
            changes: vec![(
                InterpKey::Object(ObjectId(1)),
                Mat4::from_translation(Vec3::X),
            )],
        };
        for (frame, offset, alpha, expected) in [
            (3, 1., 0.5, 12.5),
            (3, 1., 1., 13.),
            (4, 3., 0.5, 14.),
            (4, 3., 1., 15.),
            (6, 7., 1., 19.),
            (5, 4., 1., 19.),
        ] {
            step.frame = frame;
            step.changes[0].1 = Mat4::from_translation(Vec3::X * offset);
            interp.advance_retained(&step);
            interp.alpha = Some(alpha);
            interp.refresh_corrections();
            interp.refresh_retained(&mut items);
            assert_eq!(items[0].world_matrix.w_axis.x, expected);
            assert_eq!(items[1].world_matrix, root);
        }
        step.epoch = 1;
        step.frame = 7;
        interp.advance_retained(&step);
        assert_eq!(interp.curr_frame, Some(6));
        step.epoch = 0;
        step.changes.clear();
        interp.advance_retained(&step);
        interp.refresh_corrections();
        interp.refresh_retained(&mut items);
        assert_eq!(items[0].world_matrix, child);
    }

    #[cfg(feature = "game_client")]
    #[test]
    fn sparse_steps_preserve_idle_roots_and_interpolate_back_to_rest() {
        use crate::presentation_frame::render_worker::WorldStep;
        let roots: Vec<_> = (1..=10_000).map(|id| (id, Mat4::IDENTITY)).collect();
        let mut interp = interp_with_roots(&roots, &roots, Some(0.5));
        let key = InterpKey::Object(ObjectId(42));
        let delta = Mat4::from_translation(Vec3::X * 4.);
        let mut step = WorldStep {
            anchor: interp.anchor.clone().unwrap(),
            effects: Default::default(),
            base: 2, epoch: 0, frame: 3, completed: crate::platform::MonotonicInstant::now(), changes: Vec::new(),
        };
        interp.advance_retained(&step);
        assert_eq!(interp.displacements.capacity(), 0);
        assert_eq!(interp.previous_displacements.capacity(), 0);
        step.frame += 1;
        step.changes.push((key, delta));
        interp.advance_retained(&step);
        assert_eq!(interp.curr_roots[&key], Mat4::IDENTITY);
        assert_eq!(interp.displacements.len(), 1);
        step.frame += 1;
        step.changes.clear();
        interp.advance_retained(&step);
        interp.refresh_corrections();
        assert_eq!(interp.corrections[&key].matrix().w_axis.x, 2.);
        interp.finish_retained(true);
        assert_eq!(interp.prev_roots[&key], delta);
        assert_eq!(interp.prev_roots.len(), roots.len());
    }

    #[test]
    fn crowd_pose_is_independent_of_display_rate_after_warmup() {
        let start: Vec<_> = (1..=1024)
            .map(|id| (id, Mat4::from_translation(Vec3::Y * id as f32)))
            .collect();
        let end: Vec<_> = start
            .iter()
            .map(|&(id, root)| (id, Mat4::from_translation(8.0 * Vec3::X) * root))
            .collect();
        let mut interp = interp_with_roots(&start, &end, Some(0.0));
        let capacity = interp.corrections.capacity();
        for hz in [30, 60, 120, 144, 240] {
            for n in 0..hz {
                let alpha = ((n * 30) % hz) as f32 / hz as f32;
                interp.alpha = Some(alpha);
                interp.refresh_corrections();
                for id in [1, 512, 1024] {
                    let correction = interp.object_correction(ObjectId(id)).unwrap();
                    let displayed = correction.transform_point3(Vec3::X * 8.0);
                    assert!((displayed.x - 8.0 * alpha).abs() < 1e-5);
                }
                assert_eq!(interp.corrections.capacity(), capacity);
            }
        }
    }

    #[test]
    fn retained_items_follow_the_display_clock_after_sort_without_drift() {
        let end = Mat4::from_translation(Vec3::X * 12.);
        let mut interp = interp_with_roots(&[(1, Mat4::IDENTITY)], &[(1, end)], Some(0.25));
        let mut items = [object_item(1, end), object_item(2, Mat4::IDENTITY)];
        interp.apply_to_items(&mut items);
        items.reverse();
        for alpha in [0.5, 0.5, 0.75, 1.] {
            interp.alpha = Some(alpha);
            interp.refresh_corrections();
            interp.refresh_retained(&mut items);
            assert_eq!(items[1].world_position.x, 12. * alpha);
            if alpha < 1. {
                let (end, delta, lag) = items[1].rigid_motion.unwrap();
                assert_eq!(items[1].world_position, end + delta * lag);
            } else {
                assert!(items[1].rigid_motion.is_none());
            }
            assert_eq!(items[0].world_matrix, Mat4::IDENTITY);
        }
    }

    #[test]
    fn animation_and_roots_share_one_clock_across_worker_bursts() {
        let origin = Mat4::IDENTITY;
        let end = Mat4::from_translation(Vec3::X * 3.);
        let mut interp = interp_with_roots(&[(1, origin)], &[(1, end)], Some(0.25));
        interp.curr_frame = Some(5);
        interp.span_ticks = 3;
        interp.refresh_corrections();
        let mut items = [object_item(1, end)];
        interp.apply_to_items(&mut items);
        assert_eq!(interp.shown_tick(5), 4.25);
        assert!((items[0].world_position.x - 2.25).abs() < 1e-5);
        interp.held = Some((2, crate::platform::MonotonicInstant::now()));
        assert_eq!(interp.shown_tick(2), 4.25);
        let mut relic = object_item(1, end);
        relic.pose_source = crate::graphics::render_item::PoseSource::Remains { body: 0, mesh: 0 };
        interp.apply_to_items(std::slice::from_mut(&mut relic));
        assert_eq!(relic.world_matrix, end);
    }

    #[test]
    fn projected_shadow_tracks_the_displayed_module_between_ticks() {
        let prev = Mat4::from_translation(Vec3::new(5., 0., 10.));
        let curr = Mat4::from_translation(Vec3::new(15., 0., 20.))
            * Mat4::from_rotation_y(std::f32::consts::FRAC_PI_2);
        let module = curr * Mat4::from_translation(Vec3::new(2., 0., 3.));
        for alpha in [None, Some(0.), Some(0.5), Some(1.)] {
            let mut interp = interp_with_roots(&[(1, prev)], &[(1, curr)], alpha);
            let mut items = [object_item(1, module)];
            interp.apply_to_items(&mut items);
            let shadow = interp.projected_shadow_world(ObjectId(1), module);
            assert!(shadow.abs_diff_eq(items[0].world_matrix, 1e-4));
            if alpha == Some(0.5) {
                assert!(!shadow.abs_diff_eq(module, 1e-4));
            }
            assert_eq!(interp.projected_shadow_world(ObjectId(2), module), module);
        }
    }

    #[test]
    fn translated_object_blends_halfway_and_keeps_child_offset() {
        let prev = Mat4::from_translation(Vec3::new(0.0, 0.0, 0.0));
        let curr = Mat4::from_translation(Vec3::new(10.0, 0.0, 0.0));
        let mut interp = interp_with_roots(&[(1, prev)], &[(1, curr)], Some(0.5));

        // Root mesh plus a child mesh with a +2 Z local offset.
        let local_offset = Mat4::from_translation(Vec3::new(0.0, 0.0, 2.0));
        let mut items = vec![object_item(1, curr), object_item(1, curr * local_offset)];
        interp.apply_to_items(&mut items);

        assert!(
            items[0]
                .world_position
                .abs_diff_eq(Vec3::new(5.0, 0.0, 0.0), 1e-4)
        );
        // Child keeps its local offset relative to the blended root.
        assert!(
            items[1]
                .world_position
                .abs_diff_eq(Vec3::new(5.0, 0.0, 2.0), 1e-4)
        );
        assert!(
            items[1]
                .world_matrix
                .abs_diff_eq(Mat4::from_translation(Vec3::new(5.0, 0.0, 2.0)), 1e-4)
        );
    }

    #[test]
    fn translation_keeps_sheared_parts_aligned_with_indirect_draws_and_shadows() {
        let mut prev = Mat4::from_scale(Vec3::new(2., 1., 3.));
        prev.y_axis.x = 0.5;
        let end = Mat4::from_translation(Vec3::X * 12.) * prev;
        let local = Mat4::from_translation(Vec3::new(2., 4., 1.));
        let mut interp = interp_with_roots(&[(1, prev)], &[(1, end)], Some(0.25));
        interp.span_ticks = 3;
        interp.refresh_corrections();
        let mut item = object_item(1, end);
        item.set_mesh_local_transform(local);
        interp.apply_to_items(std::slice::from_mut(&mut item));
        let displayed = item.world_matrix * local;
        let (at, delta, lag) = item.rigid_motion.unwrap();
        assert_eq!(lag, 0.25);
        assert_eq!(displayed, Mat4::from_translation(Vec3::X * 9.) * prev * local);
        assert_eq!(displayed.w_axis.truncate(), at + delta * lag);
        assert_eq!(displayed, interp.projected_shadow_world(ObjectId(1), end * local));
    }

    #[test]
    fn yaw_350_to_10_blends_through_zero_not_180() {
        let prev = Mat4::from_rotation_y(350.0f32.to_radians());
        let curr = Mat4::from_rotation_y(10.0f32.to_radians());
        let mut interp = interp_with_roots(&[(1, prev)], &[(1, curr)], Some(0.5));

        let mut items = vec![object_item(1, curr)];
        interp.apply_to_items(&mut items);

        // rotation_y maps +X toward -Z; yaw ~0 means the blend passed through
        // 0 degrees, not through 180.
        let (_, rot, _) = items[0].world_matrix.to_scale_rotation_translation();
        let dir = rot * Vec3::X;
        let yaw = (-dir.z).atan2(dir.x).to_degrees();
        assert!(yaw.abs() < 5.0, "expected yaw near 0, got {yaw}");
    }

    #[test]
    fn teleport_distance_leaves_item_unchanged() {
        let prev = Mat4::from_translation(Vec3::ZERO);
        let curr = Mat4::from_translation(Vec3::new(200.0, 0.0, 0.0));
        let mut interp = interp_with_roots(&[(1, prev)], &[(1, curr)], Some(0.5));

        let mut items = vec![object_item(1, curr)];
        interp.apply_to_items(&mut items);
        assert_eq!(items[0].world_matrix, curr);
    }

    #[test]
    fn new_spawn_without_prev_leaves_item_unchanged() {
        let curr = Mat4::from_translation(Vec3::new(10.0, 0.0, 0.0));
        let mut interp = interp_with_roots(&[], &[(1, curr)], Some(0.5));

        let mut items = vec![object_item(1, curr)];
        interp.apply_to_items(&mut items);
        assert_eq!(items[0].world_matrix, curr);
    }

    /// Drive a logic-frame change in tests the way `prepare` does without a
    /// `PresentationFrame`: rotate snapshots, install new roots, rebuild.
    fn prepare_frame(interp: &mut RenderInterpolation, id: u32, roots: &[(u32, Mat4)]) {
        interp.begin_snapshot(id, 0);
        for (object, root) in roots {
            interp
                .curr_roots
                .insert(InterpKey::Object(ObjectId(*object)), *root);
        }
        interp.rebuild_moving();
        interp.refresh_corrections();
    }

    #[test]
    fn short_gap_preserves_phase_but_seeks_clear_history() {
        let mut interp = RenderInterpolation {
            enabled: true,
            alpha: Some(0.5),
            ..Default::default()
        };
        prepare_frame(&mut interp, 4, &[(1, Mat4::IDENTITY)]);

        // Frame 5 was missed. Halfway from 5 to 6 is 75% of the interval.
        prepare_frame(
            &mut interp,
            6,
            &[(1, Mat4::from_translation(Vec3::new(10.0, 0.0, 0.0)))],
        );
        let mut items = vec![object_item(
            1,
            Mat4::from_translation(Vec3::new(10.0, 0.0, 0.0)),
        )];
        interp.apply_to_items(&mut items);
        assert_eq!(items[0].world_position, Vec3::new(7.5, 0.0, 0.0));
        assert_eq!(interp.projected_shadow_world(ObjectId(1), Mat4::from_translation(Vec3::X * 10.)).w_axis.x, 7.5);

        // Consecutive 6 -> 7: prev = frame-6 roots, blend applies.
        prepare_frame(
            &mut interp,
            7,
            &[(1, Mat4::from_translation(Vec3::new(20.0, 0.0, 0.0)))],
        );
        let mut items = vec![object_item(
            1,
            Mat4::from_translation(Vec3::new(20.0, 0.0, 0.0)),
        )];
        interp.apply_to_items(&mut items);
        assert!(
            items[0]
                .world_position
                .abs_diff_eq(Vec3::new(15.0, 0.0, 0.0), 1e-4)
        );

        // Decrease 7 -> 5 (load/replay seek): prev cleared, no blend.
        prepare_frame(&mut interp, 5, &[(1, Mat4::IDENTITY)]);
        let mut items = vec![object_item(1, Mat4::IDENTITY)];
        interp.apply_to_items(&mut items);
        assert_eq!(items[0].world_matrix, Mat4::IDENTITY);
    }

    #[test]
    fn disabled_or_full_alpha_leaves_items_unchanged() {
        let prev = Mat4::from_translation(Vec3::ZERO);
        let curr = Mat4::from_translation(Vec3::new(10.0, 0.0, 0.0));

        for alpha in [None, Some(1.0)] {
            let mut interp = interp_with_roots(&[(1, prev)], &[(1, curr)], alpha);
            let mut items = vec![object_item(1, curr)];
            interp.apply_to_items(&mut items);
            assert_eq!(items[0].world_matrix, curr);
        }

        let mut interp = interp_with_roots(&[(1, prev)], &[(1, curr)], Some(0.5));
        interp.enabled = false;
        let mut items = vec![object_item(1, curr)];
        interp.apply_to_items(&mut items);
        assert_eq!(items[0].world_matrix, curr);
    }

    #[test]
    fn recollecting_same_frame_keeps_prev_and_curr() {
        let mut interp = RenderInterpolation {
            enabled: true,
            alpha: Some(0.5),
            ..Default::default()
        };
        prepare_frame(&mut interp, 4, &[(1, Mat4::IDENTITY)]);
        prepare_frame(
            &mut interp,
            5,
            &[(1, Mat4::from_translation(Vec3::new(10.0, 0.0, 0.0)))],
        );

        // Re-preparing the same frame must not rotate the snapshots; a fresh
        // `refresh_corrections` on the same roots is a no-op source-wise.
        let before_curr = interp.curr_roots.clone();
        let before_prev = interp.prev_roots.clone();
        interp.refresh_corrections();
        assert_eq!(interp.curr_roots, before_curr);
        assert_eq!(interp.prev_roots, before_prev);
        assert_eq!(
            interp.prev_roots.get(&InterpKey::Object(ObjectId(1))),
            Some(&Mat4::IDENTITY)
        );

        let mut items = vec![object_item(
            1,
            Mat4::from_translation(Vec3::new(10.0, 0.0, 0.0)),
        )];
        interp.apply_to_items(&mut items);
        assert!(
            items[0]
                .world_position
                .abs_diff_eq(Vec3::new(5.0, 0.0, 0.0), 1e-4)
        );
    }

    #[test]
    fn moving_set_excludes_idle_teleport_and_spawn() {
        let mut interp = interp_with_roots(
            &[
                (1, Mat4::IDENTITY),
                (2, Mat4::IDENTITY),
                (3, Mat4::IDENTITY),
            ],
            &[
                (1, Mat4::from_translation(Vec3::new(5.0, 0.0, 0.0))),
                (2, Mat4::IDENTITY),
                (3, Mat4::from_translation(Vec3::new(500.0, 0.0, 0.0))),
                (4, Mat4::IDENTITY),
            ],
            Some(0.5),
        );
        // 1 moves -> moving; 2 identical -> excluded; 3 teleport -> excluded;
        // 4 spawn (no prev) -> excluded.
        assert_eq!(interp.moving.len(), 1);
        assert_eq!(interp.moving[0].key, InterpKey::Object(ObjectId(1)));
        assert!(
            interp
                .corrections
                .contains_key(&InterpKey::Object(ObjectId(1)))
        );
        assert_eq!(interp.corrections.len(), 1);
        interp.alpha = None;
        interp.refresh_corrections();
        assert!(interp.corrections.is_empty());
    }

    #[test]
    fn interpolate_object_point_tracks_the_blended_pose() {
        let prev = Mat4::from_translation(Vec3::ZERO);
        let curr = Mat4::from_translation(Vec3::new(10.0, 0.0, 0.0));
        let mut interp = interp_with_roots(&[(1, prev)], &[(1, curr)], Some(0.5));
        let p = interp
            .object_correction(ObjectId(1))
            .unwrap()
            .transform_point3(Vec3::new(10.0, 0.0, 0.0));
        assert!(p.abs_diff_eq(Vec3::new(5.0, 0.0, 0.0), 1e-4));
        // Unknown object -> no correction.
        assert!(interp.object_correction(ObjectId(99)).is_none());
        // Disabled / full alpha -> no correction for consumers.
        interp.enabled = false;
        interp.corrections.clear();
        assert!(interp.object_correction(ObjectId(1)).is_none());
    }

    #[test]
    fn projected_motion_uses_the_drawn_part_and_tactical_viewport() {
        use glam::Vec2;
        let root = Mat4::IDENTITY;
        let end = Mat4::from_translation(Vec3::X);
        let mut interp = interp_with_roots(&[(1, root)], &[(1, end)], Some(0.5));
        let mut item = object_item(1, Mat4::from_translation(Vec3::X * 4.));
        interp.apply_to_items(std::slice::from_mut(&mut item));
        let view = Mat4::from_translation(-Vec3::X * 0.5);
        let viewport = (Vec2::new(0.25, 0.), Vec2::new(1., 0.75));
        let project = |item: &RenderItem| interp.trace_mesh_ndc(item, Vec3::X, view, viewport);
        assert_eq!(project(&item), Some(Vec2::splat(0.25)));
        let (at, delta, _) = item.rigid_motion.unwrap();
        item.rigid_motion = Some((at, delta, 0.75));
        assert_eq!(project(&item), Some(Vec2::new(0.0625, 0.25)));
        item.rigid_motion = None;
        item.set_world_matrix(Mat4::from_translation(Vec3::X * 3.25));
        assert_eq!(project(&item), Some(Vec2::new(0.0625, 0.25)));
        item.presentation_opacity = 0.;
        assert_eq!(project(&item), None);
        item.presentation_opacity = 1.;
        assert_eq!(interp.trace_mesh_ndc(&item, Vec3::X, Mat4::ZERO, viewport), None);
    }

    fn moving_vehicle() -> (crate::game_logic::GameLogic, ObjectId) {
        use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};

        let mut logic = GameLogic::new();
        let mut template = ThingTemplate::new("MovingDozer");
        template.add_kind_of(KindOf::Vehicle);
        template.set_health(200.);
        template.set_authored_draw_models(Some("test_model"), &[]);
        logic.definitions.templates.insert(template.name.clone(), template);
        let id = logic.create_object("MovingDozer", Team::USA, Vec3::ZERO).unwrap();
        (logic, id)
    }

    #[test]
    fn matching_epochs_and_adjacent_ticks_cannot_blend_independent_matches() {
        let (mut first, id) = moving_vehicle();
        let (mut peer, peer_id) = moving_vehicle();
        assert_eq!(id, peer_id);
        let old = PresentationFrame::try_build_from_logic(&mut first, 0).unwrap();
        peer.timing.frame = old.frame.0 + 1;
        peer.set_fixture_object_position(id, Vec3::X * 12.);
        let new = PresentationFrame::try_build_from_logic(&mut peer, 0).unwrap();
        let mut interp = RenderInterpolation {
            enabled: true,
            alpha: Some(0.25),
            ..Default::default()
        };
        interp.prepare(Some(&old));
        interp.prepare(Some(&new));
        assert_eq!(interp.object_correction(id), None);
        assert!(interp.prev_roots.is_empty());
    }

    #[test]
    fn same_tick_replacement_moves_forward_into_the_next_collection() {
        let (mut logic, id) = moving_vehicle();
        let mut freeze = |tick, x| {
            logic.timing.frame = tick;
            logic.set_fixture_object_position(id, Vec3::X * x);
            PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap()
        };
        let start = freeze(10, 0.);
        let original = freeze(11, 4.);
        let replacement = freeze(11, 20.);
        let next = freeze(12, 24.);
        let mut interp = RenderInterpolation { enabled: true, ..Default::default() };
        let mut draw = |frame: &PresentationFrame, phase| {
            interp.alpha = Some(phase);
            interp.prepare(Some(frame));
            let position = frame.objects.by_id(id).unwrap().position;
            let mut hull = object_item(id.0, Mat4::from_translation(position));
            interp.sources.clear();
            interp.apply_to_items(std::slice::from_mut(&mut hull));
            hull.world_position.x
        };
        assert_eq!(draw(&start, 1.), 0.);
        assert_eq!(draw(&original, 0.5), 2.);
        let corrected = draw(&replacement, 0.5);
        let resumed = draw(&next, 0.125);
        assert!(resumed >= corrected, "rewound from {corrected} to {resumed}");
        assert_eq!(resumed, 20.5);
    }

    #[cfg(feature = "game_client")]
    #[test]
    fn retained_motion_belongs_to_the_exact_collection_even_at_the_same_tick() {
        use crate::presentation_frame::render_worker::WorldStep;
        let (mut logic, id) = moving_vehicle();
        let original = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        let replacement = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        logic.timing.frame += 1;
        logic.set_fixture_object_position(id, Vec3::X * 4.);
        let step = WorldStep::capture(&logic, &original, Vec::new());
        let mut interp = RenderInterpolation { enabled: true, ..Default::default() };
        interp.prepare(Some(&original));
        interp.advance_retained(&step);
        assert!(interp.retained_step_for(&original.clone()).is_some());
        assert!(interp.retained_step_for(&replacement).is_none());
        interp.prepare(Some(&replacement));
        assert!(interp.effects.is_none());
        interp.advance_retained(&step);
        assert!(interp.retained_step_for(&replacement).is_none());
        assert!(interp.effects.is_none());
        interp.advance_retained(&WorldStep::capture(&logic, &replacement, Vec::new()));
        assert!(interp.retained_step_for(&replacement).is_some());
    }

    #[test]
    fn unpaced_full_draw_does_not_replay_the_segment_when_pacing_resumes() {
        let (mut logic, id) = moving_vehicle();
        let mut sample = |tick, x| {
            logic.timing.frame = tick;
            logic.set_fixture_object_position(id, Vec3::X * x);
            PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap()
        };
        let start = sample(10, 0.);
        let end = sample(11, 8.);
        let next = sample(12, 16.);
        for resume in [0., 0.75] {
            let mut interp = RenderInterpolation::default();
            let mut draw = |frame: &PresentationFrame, phase: Option<f32>| {
                interp.enabled = phase.is_some();
                interp.alpha = phase;
                interp.prepare(Some(frame));
                interp.sources.clear();
                let position = frame.objects.by_id(id).unwrap().position;
                let mut hull = object_item(id.0, Mat4::from_translation(position));
                interp.apply_to_items(std::slice::from_mut(&mut hull));
                hull.world_position.x
            };
            assert_eq!(draw(&start, Some(1.)), 0.);
            // A fast-time draw shows the endpoint before the next fixed tick.
            assert_eq!(draw(&end, None), 8.);
            assert_eq!(draw(&end, Some(resume)), 8.);
            assert_eq!(draw(&next, Some(0.25)), 10.);
        }
    }

    #[cfg(feature = "game_client")]
    #[test]
    fn unpaced_retained_draw_keeps_the_worker_pose_until_the_full_handoff() {
        use crate::presentation_frame::render_worker::WorldStep;

        let (mut logic, id) = moving_vehicle();
        logic.timing.frame = 10;
        let base = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        logic.timing.frame = 11;
        logic.set_fixture_object_position(id, Vec3::X * 8.);
        let step = WorldStep::capture(&logic, &base, Vec::new());
        let full = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        for phase in [0.25, 0.875] {
            let mut interp = RenderInterpolation {
                enabled: true,
                alpha: Some(phase),
                ..Default::default()
            };
            interp.prepare(Some(&base));
            interp.advance_retained(&step);
            let mut hull = object_item(id.0, Mat4::IDENTITY);
            for (alpha, expected) in [(Some(phase), 8. * phase), (None, 8.), (Some(0.), 8.)] {
                interp.enabled = alpha.is_some();
                interp.alpha = alpha;
                interp.prepare(Some(&base));
                interp.refresh_retained(std::slice::from_mut(&mut hull));
                assert_eq!(hull.world_position.x, expected);
                assert_eq!(interp.shown_tick(10), 10. + f64::from(expected / 8.));
            }
            interp.prepare(Some(&full));
            interp.sources.clear();
            let mut hull = object_item(id.0, Mat4::from_translation(Vec3::X * 8.));
            interp.apply_to_items(std::slice::from_mut(&mut hull));
            assert_eq!(hull.world_position.x, 8.);

            // A new world can reuse the anchor tick without inheriting motion.
            let mut restored = base.clone();
            restored.poses.host_physics_visuals.world_epoch += 1;
            interp.prepare(Some(&restored));
            let mut restored_hull = object_item(id.0, Mat4::IDENTITY);
            interp.apply_to_items(std::slice::from_mut(&mut restored_hull));
            assert_eq!(restored_hull.world_position.x, 0.);
        }
    }

    #[cfg(feature = "game_client")]
    #[test]
    fn moving_vehicle_never_rewinds_when_a_full_draw_replaces_a_worker_step() {
        use crate::presentation_frame::render_worker::WorldStep;

        let (mut logic, id) = moving_vehicle();
        let mut interp = RenderInterpolation { enabled: true, ..Default::default() };
        let mut base = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        interp.prepare(Some(&base));
        let mut hull = object_item(id.0, Mat4::IDENTITY);
        let mut previous = 0.;
        let viewport = (glam::Vec2::ZERO, glam::Vec2::ONE);
        for tick in 1..=24 {
            let end = Vec3::X * tick as f32;
            logic.timing.frame = tick;
            logic.set_fixture_object_position(id, end);
            interp.advance_retained(&WorldStep::capture(&logic, &base, Vec::new()));
            for (requested, alpha) in [(0.1, 0.1), (0.45, 0.45), (0., 0.45), (0.75, 0.75)] {
                interp.alpha = Some(requested);
                interp.prepare(Some(&base));
                interp.refresh_retained(std::slice::from_mut(&mut hull));
                assert!(hull.world_position.x >= previous);
                assert!((hull.world_position.x - (tick as f32 - 1. + alpha)).abs() < 1e-4);
                let view = Mat4::from_translation(Vec3::NEG_X * (tick as f32 - 1. + alpha));
                let anchor = base.objects.by_id(id).unwrap().position;
                let ndc = interp.trace_mesh_ndc(&hull, anchor, view, viewport).unwrap();
                assert!(ndc.length() < 1e-4);
                previous = hull.world_position.x;
            }
            if tick % 3 != 1 {
                base = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
                interp.alpha = Some(0.25);
                interp.prepare(Some(&base));
                interp.sources.clear();
                hull = object_item(id.0, Mat4::from_translation(end));
                interp.apply_to_items(std::slice::from_mut(&mut hull));
                assert!((hull.world_position.x - previous).abs() < 1e-4);
                let view = Mat4::from_translation(Vec3::NEG_X * previous);
                assert!(interp.trace_mesh_ndc(&hull, end, view, viewport).unwrap().length() < 1e-4);
                if let Some((at, delta, lag)) = hull.rigid_motion {
                    assert!((at + delta * lag).distance(hull.world_position) < 1e-4);
                }
            }
        }
    }

    #[cfg(feature = "game_client")]
    #[test]
    fn full_collection_preserves_the_displayed_segment_or_advances_one_step() {
        use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
        use crate::presentation_frame::render_worker::WorldStep;

        let mut logic = GameLogic::new();
        let mut template = ThingTemplate::new("Moving");
        template.set_health(50.);
        template.add_kind_of(KindOf::Infantry);
        logic.definitions.templates.insert("Moving".into(), template);
        let id = logic.create_object("Moving", Team::USA, Vec3::ZERO).unwrap();
        let key = InterpKey::Object(id);
        for (frame, expected) in [(4, 6.), (5, 10.)] {
            let mut interp = RenderInterpolation {
                enabled: true,
                alpha: Some(0.5),
                ..Default::default()
            };
            logic.timing.frame = 2;
            logic.set_fixture_object_position(id, Vec3::ZERO);
            let base = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
            interp.prepare(Some(&base));
            for tick in [3, 4] {
                interp.advance_retained(&WorldStep {
                    anchor: base.publication.clone(),
                    effects: Default::default(),
                    base: 2,
                    epoch: interp.world_epoch,
                    frame: tick,
                    completed: crate::platform::MonotonicInstant::now(),
                    changes: vec![(key, Mat4::from_translation(Vec3::X * (tick - 2) as f32 * 4.))],
                });
            }
            logic.timing.frame = frame;
            let pos = Vec3::X * (frame - 2) as f32 * 4.;
            logic.set_fixture_object_position(id, pos);
            let next = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
            interp.prepare(Some(&next));
            let shown = interp.object_correction(id).unwrap().transform_point3(pos);
            assert!((shown.x - expected).abs() < 0.01, "{shown:?}");
        }
    }

    #[cfg(feature = "game_client")]
    #[test]
    fn undrawn_worker_corner_becomes_the_full_scenes_starting_pose() {
        use crate::presentation_frame::render_worker::WorldStep;
        let (mut logic, id) = moving_vehicle();
        let start = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        let mut interp = RenderInterpolation {
            enabled: true,
            alpha: Some(0.5),
            ..Default::default()
        };
        interp.prepare(Some(&start));
        logic.timing.frame += 1;
        let corner = Vec3::X * 10.;
        logic.set_fixture_object_position(id, corner);
        let step = WorldStep::capture(&logic, &start, Vec::new());
        logic.timing.frame += 1;
        let end = corner + Vec3::Z * 10.;
        logic.set_fixture_object_position(id, end);
        let next = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();

        // A forced handoff consumes this step without drawing it first.
        interp.advance_retained(&step);
        interp.prepare(Some(&next));
        let shown = interp.object_correction(id).unwrap().transform_point3(end);
        assert!(shown.abs_diff_eq(corner + Vec3::Z * 5., 1e-4), "{shown:?}");
        assert!(interp.effects.is_none());
    }

    #[test]
    fn missed_turn_blends_only_the_final_leg() {
        use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
        let mut logic = GameLogic::new();
        let mut template = ThingTemplate::new("Turning");
        template.set_health(50.0);
        template.add_kind_of(KindOf::Infantry);
        logic.definitions.templates.insert("Turning".into(), template);
        let id = logic
            .create_object("Turning", Team::USA, Vec3::ZERO)
            .unwrap();
        let mut sample = |tick, x, y| {
            logic.timing.frame = tick;
            logic.set_fixture_object_position(id, Vec3::new(x, y, 0.0));
            PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap()
        };
        let start = sample(2, 1.0, 1.0);
        let corner = sample(3, 11.0, 1.0);
        let end = sample(4, 11.0, 9.0);
        let mut interp = RenderInterpolation {
            enabled: true,
            alpha: Some(0.5),
            ..Default::default()
        };
        interp.prepare(Some(&start));
        interp.install_predecessor(&start, &end);
        assert_eq!(interp.curr_frame, Some(2));
        #[cfg(feature = "game_client")]
        {
            let mut stale = corner.clone();
            stale.poses.host_physics_visuals.world_epoch += 1;
            interp.install_predecessor(&stale, &end);
            assert_eq!(interp.curr_frame, Some(2));
        }
        interp.install_predecessor(&corner, &end);
        interp.prepare(Some(&end));
        let point = interp
            .object_correction(id)
            .unwrap()
            .transform_point3(Vec3::new(11.0, 9.0, 0.0));
        assert!(
            point.distance(Vec3::new(11.0, 5.0, 0.0)) < 0.01,
            "{point:?}"
        );
        assert_eq!(interp.span_ticks, 1);
    }

    #[test]
    fn prepare_captures_the_same_roots_collect_computes() {
        use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
        use crate::presentation_frame::PresentationFrame;

        // The overlay/collect contract: gameplay and render space coincide,
        // so collect's `gameplay_to_render_transform(root)` equals the root.
        #[cfg(feature = "game_client")]
        assert_eq!(
            super::super::gameplay_to_render_transform(Mat4::from_translation(Vec3::new(
                1.0, 2.0, 3.0
            ))),
            Mat4::from_translation(Vec3::new(1.0, 2.0, 3.0))
        );

        let mut logic = GameLogic::new();
        let mut t = ThingTemplate::new("InterpU");
        t.set_health(50.0);
        t.add_kind_of(KindOf::Infantry);
        logic.definitions.templates.insert("InterpU".into(), t);
        let id = logic
            .create_object("InterpU", Team::USA, Vec3::new(4.0, 0.0, 8.0))
            .unwrap();
        logic.timing.frame = 5;
        let frame5 = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        let expected_root = frame5
            .unit_render_inputs()
            .into_iter()
            .find(|u| u.id == id)
            .unwrap()
            .world_matrix();

        let mut interp = RenderInterpolation {
            enabled: true,
            alpha: Some(0.5),
            ..Default::default()
        };
        interp.prepare(Some(&frame5));
        assert_eq!(interp.curr_frame, Some(frame5.frame.0));
        assert_eq!(
            interp.curr_roots.get(&InterpKey::Object(id)),
            Some(&expected_root),
            "prepare must capture the same base matrix collect records"
        );

        // Next consecutive frame with the unit moved: curr->prev rotates and
        // the object joins `moving`.
        logic.set_fixture_object_position(id, Vec3::new(14.0, 0.0, 8.0));
        logic.timing.frame = 6;
        let frame6 = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        interp.prepare(Some(&frame6));
        assert_eq!(
            interp.prev_roots.get(&InterpKey::Object(id)),
            Some(&expected_root)
        );
        assert!(
            interp
                .moving
                .iter()
                .any(|root| root.key == InterpKey::Object(id))
        );
        let c = interp.object_correction(id).unwrap();
        let moved = c.transform_point3(Vec3::new(14.0, 0.0, 8.0));
        assert!(
            (moved.x - 9.0).abs() < 0.1,
            "alpha 0.5 blends 4->14 to ~9, got {}",
            moved.x
        );

        // A cadence restart can request a younger phase for the same tick.
        // Hold until it catches up, then advance, including at the endpoint.
        let prev_roots = interp.prev_roots.clone();
        for (requested, shown) in [(0.25, 0.5), (0.75, 0.75), (1., 1.), (0., 1.)] {
            interp.alpha = Some(requested);
            interp.prepare(Some(&frame6));
            assert_eq!(interp.prev_roots, prev_roots);
            assert_eq!(interp.alpha, Some(shown));
            assert_eq!(interp.shown_tick(6), 5. + f64::from(shown));
            let end = Mat4::from_translation(Vec3::new(14., 0., 8.));
            let mut hull = object_item(id.0, end);
            interp.apply_to_items(std::slice::from_mut(&mut hull));
            assert!((hull.world_position.x - (4. + 10. * shown)).abs() < 0.1);
            assert_eq!(interp.projected_shadow_world(id, end), hull.world_matrix);
        }
    }

    #[test]
    fn projectile_items_blend_on_projectile_roots() {
        let prev = Mat4::from_translation(Vec3::ZERO);
        let curr = Mat4::from_translation(Vec3::new(0.0, 10.0, 0.0));
        let mut interp = interp_with_roots(&[], &[], Some(0.5));
        interp
            .prev_roots
            .insert(InterpKey::Projectile(ObjectId(9)), prev);
        interp
            .curr_roots
            .insert(InterpKey::Projectile(ObjectId(9)), curr);
        interp.rebuild_moving();
        interp.refresh_corrections();

        let mut items = vec![RenderItem::new_presentation_projectile(
            ObjectId(9),
            "shell".to_string(),
            0,
            curr.w_axis.truncate(),
            curr,
            &W3DMaterial::default(),
            RenderPass::ForwardOpaque,
        )];
        interp.apply_to_items(&mut items);
        assert!(
            items[0]
                .world_position
                .abs_diff_eq(Vec3::new(0.0, 5.0, 0.0), 1e-4)
        );
    }
}
