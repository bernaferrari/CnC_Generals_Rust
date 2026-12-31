//! A bounded handoff of immutable snapshots. No borrowed world, UI, renderer,
//! or mutable GPU state crosses threads. The worker and inline fallback use
//! the same projection, including resident-only draws and disguise selection.
use super::{ObjectId, PresentationFrame, ProjectileRenderInput, UnitRenderInput};
use game_engine::common::fast_hash::FxHashMap;
use glam::Mat4;
use parking_lot::Mutex;
use std::sync::{
    Arc, Weak,
    mpsc::{SyncSender, sync_channel},
};
use std::thread::{self, JoinHandle};

type Rows = Vec<UnitRenderInput>;

/// Root identities tracked between consecutive presentation logic frames.
/// Object and projectile IDs share the gameplay ObjectId space but come from
/// different render sources, so they stay distinct keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum InterpKey {
    Object(ObjectId),
    Projectile(ObjectId),
    LegacyProjectile(ObjectId),
}

impl super::ProjectileDriver {
    fn key(self, id: ObjectId) -> InterpKey {
        match self {
            Self::Host => InterpKey::Projectile(id),
            Self::Legacy => InterpKey::LegacyProjectile(id),
        }
    }
}

pub(crate) type Roots = FxHashMap<InterpKey, Mat4>;

fn object_roots(rows: &[UnitRenderInput], flight_count: usize) -> Roots {
    let mut roots = Roots::with_capacity_and_hasher(rows.len() + flight_count, Default::default());
    for row in rows {
        roots.insert(InterpKey::Object(row.id), row.world_matrix());
    }
    roots
}

fn render_roots(rows: &[UnitRenderInput], flights: &[ProjectileRenderInput]) -> Roots {
    let mut roots = object_roots(rows, flights.len());
    for p in flights {
        roots.insert(p.driver.key(p.id), p.world_matrix());
    }
    roots
}

/// One immutable step of the world relative to a collected scene. Entries
/// are absolute offsets from that scene, never accumulated velocities. A
/// renderer can discard an older step without replaying it or losing motion.
#[cfg(feature = "game_client")]
pub(crate) struct WorldStep {
    /// Offset matrices only apply to the exact scene that supplied their roots.
    pub(crate) anchor: std::sync::Arc<super::ScenePublication>,
    pub effects: std::sync::Arc<super::StepEffects>,
    pub base: u32,
    pub epoch: u64,
    pub frame: u32,
    pub completed: crate::platform::MonotonicInstant,
    pub changes: Vec<(InterpKey, Mat4)>,
}

#[cfg(feature = "game_client")]
impl WorldStep {
    pub(crate) fn capture(
        logic: &crate::game_logic::GameLogic,
        base: &PresentationFrame,
        mut changes: Vec<(InterpKey, Mat4)>,
    ) -> Self {
        use crate::fow_rendering::ObjectShroudFrame;
        use generals_sim::object::ObjectShroudStatus;
        changes.clear();
        let mut effects = super::StepEffects::capture(logic, base);
        let team = super::live_draw_source::receiving_local_team(logic, base.local.player_id);
        let shell = logic.isInShellGame();
        let shroud = logic.services.world_services.shroud().lock().ok();
        let visibility = ObjectShroudFrame::new(shroud.as_deref(), base.local.player_id).keeping_fallen(logic.rules.motion_rules.enhanced());
        // An intermediate frame is relative to the original collection.
        // Keep the last stopped pose even if its first delivery was skipped.
        // Woken rows already appear in awake(), exactly once.
        let stopped = logic.work.snapshot_cache.worker_pose_changes.iter().flat_map(|c| &c.settled)
            .filter(|id| logic.host_objects().is_resting(id))
            .filter_map(|id| logic.host_object(*id).map(|obj| (id, obj)));
        for (&id, obj) in logic.host_objects().awake().chain(stopped) {
            let Some(row) = base.objects.by_id(id) else { continue };
            if row.drawable_hidden || row.occupants.contained_by.is_some() { continue; }
            // A tank at a sight boundary may be PartialClear for many ticks.
            // An intermediate pose must use the same test as the full scene.
            let (view, status) = super::build::object_visibility(
                logic, obj, &visibility, base.local.player_id, team, shell,
            );
            let obscured = view.fully_obscures_drawable()
                || matches!(status, ObjectShroudStatus::Fogged | ObjectShroudStatus::Shrouded)
                || (obj.owner_player_id != Some(base.local.player_id)
                    && obj.status.stealthed && !obj.status.detected);
            if obj.display.appearance.drawable_hidden || obj.retired_blast_shell() || obj.transit.contained_by.is_some() || obscured {
                effects.hidden.insert(InterpKey::Object(id));
                continue;
            }
            if let Some(identity) = &row.visual.draw_playback_identity {
                if !logic.matches_live_draw_playback_identity(obj, identity) {
                    effects.hidden.insert(InterpKey::Object(id));
                    continue;
                }
            } else {
                continue;
            }
            if obj.identity.template_name.eq_ignore_ascii_case("DockPieceStraightShort") { continue; }
            let delta = super::unit_render::MeshPose::step_delta(
                logic, obj, row, base.poses.object_poses.get(&id).copied(),
            );
            if delta != Mat4::IDENTITY && delta.is_finite() {
                changes.push((InterpKey::Object(id), delta));
            }
        }
        drop(shroud);
        // A retired object is absent from awake(), so its old drawable
        // otherwise pops back at its collection position during a burst.
        if let Some(changes) = &logic.work.snapshot_cache.worker_pose_changes {
            effects.hidden.extend(changes.retired.iter().copied().map(InterpKey::Object));
        }
        let flights = logic.combat_system().get_projectiles();
        let mut legacy = None;
        for old in &base.effects.projectiles {
            if old.model_hidden { continue; }
            let key = old.driver.key(old.id);
            let pose = match old.driver {
                super::ProjectileDriver::Host => flights.get(&old.id).filter(|shot| {
                    !shot.missile_drawable_hidden() && shot.shooter_id == old.shooter_id
                        && shot.projectile_object_name == old.projectile_object_name
                }).map(|shot| (shot.position, shot.velocity, shot.target_position)),
                super::ProjectileDriver::Legacy => legacy.get_or_insert_with(|| {
                    gamelogic::weapon::WeaponStore::projectile_visuals(&logic.services.world_services)
                        .flights.into_iter().map(|shot| (shot.id, shot)).collect::<FxHashMap<_, _>>()
                }).get(&old.id.0).filter(|shot| {
                    shot.shooter == old.shooter_id.0 && shot.object_name == old.projectile_object_name
                }).map(|shot| (shot.position, shot.velocity, shot.goal)),
            };
            let Some((position, velocity, goal)) = pose else {
                effects.hidden.insert(key);
                continue;
            };
            let anchor = ProjectileRenderInput::flight_matrix(
                old.position, old.velocity, old.target_position, 1.,
            );
            let now = ProjectileRenderInput::flight_matrix(position, velocity, goal, 1.);
            if now != anchor && now.is_finite() && anchor.is_finite() {
                changes.push((key, now * anchor.inverse()));
            }
        }
        Self {
            effects: std::sync::Arc::new(effects),
            anchor: base.publication.clone(),
            base: base.frame.0,
            epoch: logic.host_visual_world_epoch(),
            frame: logic.timing.frame,
            completed: crate::platform::MonotonicInstant::now(),
            changes,
        }
    }
}

/// These indices describe the canonical rows *before* the client material,
/// pose and visibility callbacks run. They never hold a live Drawable.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct DrawIndex {
    pub(crate) volume: std::collections::HashMap<ObjectId, f32>,
    pub(crate) projectiles: Vec<ProjectileRenderInput>,
    #[cfg(feature = "game_client")]
    pub(crate) actors: FxHashMap<u32, usize>,
    #[cfg(feature = "game_client")]
    pub(crate) repeated_id: bool,
}

impl DrawIndex {
    fn new(rows: &[UnitRenderInput], projectiles: Vec<ProjectileRenderInput>) -> Self {
        #[cfg(feature = "game_client")]
        let (actors, repeated_id) = {
            let mut actors = FxHashMap::with_capacity_and_hasher(rows.len(), Default::default());
            let mut repeated = false;
            for (index, row) in rows.iter().enumerate() {
                if !row.engine_bridged {
                    repeated |= actors.insert(row.id.0, index).is_some();
                }
            }
            (actors, repeated)
        };
        Self {
            volume: super::shadow::volume_shadow_caster_ids(rows),
            projectiles,
            #[cfg(feature = "game_client")]
            actors,
            #[cfg(feature = "game_client")]
            repeated_id,
        }
    }
}

/// The early interpolation pass and late scene collection consume different
/// parts of the same packet, in either order. Neither can take a view twice.
#[derive(Debug, Default)]
pub(super) struct PreparedViews {
    roots: Option<Roots>,
    index: Option<DrawIndex>,
}

#[derive(Debug)]
struct Prepared {
    rows: Rows,
    roots: Roots,
    index: DrawIndex,
}

#[derive(Debug)]
pub(super) struct Pending {
    owner: Weak<PresentationFrame>,
    result: Arc<Mutex<Option<Prepared>>>,
}

struct Job {
    frame: Weak<PresentationFrame>,
    reply: Weak<Mutex<Option<Prepared>>>,
}

enum Work {
    Project(Job),
    Recycle(Rows),
    Retire(SnapshotStorage),
}

/// Only these two buffers travel back to the next publisher. No event,
/// lookup index, frame identity or handle to a live world is recycled.
#[derive(Default)]
pub(crate) struct SnapshotStorage {
    pub(super) objects: Vec<super::RenderableObject>,
    pub(super) drawables: Vec<super::PresentationDirectHostDrawable>,
}

impl SnapshotStorage {
    fn from_retired(previous: Arc<PresentationFrame>) -> Option<Self> {
        let previous = Arc::into_inner(previous)?;
        Some(Self {
            objects: previous.objects.into_unique_rows().unwrap_or_default(),
            drawables: previous.poses.direct_host_drawables,
        })
    }

    /// A superseded interpolation source is already on its last reader.
    /// If a capture still holds it, leave that reader's storage alone.
    pub(crate) fn reclaim(previous: Arc<PresentationFrame>) -> Self {
        let mut storage = Self::from_retired(previous).unwrap_or_default();
        storage.clear();
        storage
    }

    fn clear(&mut self) {
        self.drawables.clear();
        self.objects.clear();
    }
}

#[derive(Default)]
pub(crate) struct UnitPreparation {
    // Only unconsumed, immutable projections survive a render-only wake.
    // A weak owner rejects both replacements and Arc::make_mut edits, even
    // when the same logic frame number or object IDs are reused.
    read_only: Option<(Weak<PresentationFrame>, Arc<Rows>)>,
    sender: Option<SyncSender<Work>>,
    thread: Option<JoinHandle<()>>,
    vacant: Arc<Mutex<Option<SnapshotStorage>>>,
}

fn run(receiver: std::sync::mpsc::Receiver<Work>, vacant: Arc<Mutex<Option<SnapshotStorage>>>) {
    let mut spare = Vec::new();
    while let Ok(work) = receiver.recv() {
        match work {
            Work::Retire(mut storage) => {
                storage.clear();
                let old = vacant.lock().replace(storage);
                drop(old);
            }
            Work::Recycle(mut rows) => {
                // Destructors for the collector's transient model/animation
                // handles overlap the forward pass. Keep only one empty arena.
                rows.clear();
                spare = rows;
            }
            Work::Project(job) => {
                let expired = || job.reply.strong_count() == 0;
                if expired() {
                    continue;
                }
                let Some(frame) = job.frame.upgrade() else {
                    continue;
                };
                let Some(rows) = frame.project_unit_rows_into(std::mem::take(&mut spare), expired)
                else {
                    continue;
                };
                if expired() {
                    continue;
                }
                let flights = frame.projectile_render_inputs();
                let roots = render_roots(&rows, &flights);
                if expired() {
                    continue;
                }
                let flights = frame.objects.filter_standalone_projectiles(flights);
                let index = DrawIndex::new(&rows, flights);
                drop(frame);
                if let Some(reply) = job.reply.upgrade() {
                    *reply.lock() = Some(Prepared { rows, roots, index });
                }
            }
        }
    }
}

impl UnitPreparation {
    pub(crate) fn begin_draw(&mut self, frame: &Arc<PresentationFrame>) {
        frame.arm_render_memo();
        if let Some((owner, rows)) = self.read_only.take()
            && Weak::ptr_eq(&owner, &Arc::downgrade(frame))
        {
            *frame.scene.render_memo.unit_inputs.lock() = Some(rows);
            return;
        }
        self.schedule(frame);
    }

    pub(crate) fn end_draw(&mut self, frame: &Arc<PresentationFrame>) {
        self.read_only = frame
            .scene.render_memo
            .unit_inputs
            .lock()
            .take()
            .map(|rows| (Arc::downgrade(frame), rows));
        frame.disarm_render_memo();
    }

    pub(crate) fn schedule(&mut self, frame: &Arc<PresentationFrame>) {
        if frame.objects.len() < 128 || frame.scene.render_memo.pending.lock().is_some() {
            return;
        }
        if self.sender.is_none() {
            // At most one returned arena and one new projection waiting.
            let (sender, receiver) = sync_channel(2);
            let vacant = Arc::clone(&self.vacant);
            let Ok(worker) = thread::Builder::new()
                .name("Scene preparation".into())
                .spawn(move || run(receiver, vacant))
            else {
                return;
            };
            self.thread = Some(worker);
            self.sender = Some(sender);
        }
        let result = Arc::new(Mutex::new(None));
        let owner = Arc::downgrade(frame);
        let job = Job {
            frame: owner.clone(),
            reply: Arc::downgrade(&result),
        };
        if self
            .sender
            .as_ref()
            .is_some_and(|sender| sender.try_send(Work::Project(job)).is_ok())
        {
            *frame.scene.render_memo.pending.lock() = Some(Pending { owner, result });
        }
    }

    pub(crate) fn vacant_storage(&self) -> SnapshotStorage {
        self.vacant
            .try_lock()
            .and_then(|mut slot| slot.take())
            .unwrap_or_default()
    }

    /// The host releases the last frame handle here. Readers can keep their
    /// immutable snapshots for as long as needed, without copies or a fence.
    pub(crate) fn retire(&self, previous: Arc<PresentationFrame>) {
        let Some(sender) = &self.sender else { return };
        if previous.objects.len() < 128 {
            return;
        }
        let Some(storage) = SnapshotStorage::from_retired(previous) else {
            return;
        };
        let _ = sender.try_send(Work::Retire(storage));
    }

    pub(crate) fn recycle(&self, rows: Rows) {
        if rows.capacity() >= 128
            && let Some(sender) = &self.sender
        {
            let _ = sender.try_send(Work::Recycle(rows));
        }
    }
}

impl Drop for UnitPreparation {
    fn drop(&mut self) {
        self.sender.take();
        if let Some(worker) = self.thread.take() {
            let _ = worker.join();
        }
    }
}

impl PresentationFrame {
    pub(super) fn take_prepared(&self) -> Option<Rows> {
        if !self.scene.render_memo.is_armed() {
            return None;
        }
        let pending = self.scene.render_memo.pending.lock().take()?;
        if !std::ptr::eq(pending.owner.as_ptr(), self) {
            return None;
        }
        // The producer publishes all products in one operation. A draw that
        // wins this race computes inline and retires the entire ticket.
        let ready = pending.result.try_lock()?.take()?;
        *self.scene.render_memo.prepared.lock() = PreparedViews {
            roots: Some(ready.roots),
            index: Some(ready.index),
        };
        Some(ready.rows)
    }

    /// A skipped tick never reaches the collector. Project only its roots
    /// and keep the caller's table allocation across catch-up frames.
    pub(crate) fn project_interpolation_roots(&self, roots: &mut Roots) {
        roots.clear();
        roots.reserve(self.objects.len() + self.effects.projectiles.len());
        self.visit_unit_sources(|| false, |object, direct| {
            let pose = self.poses.object_poses.get(&object.id).copied();
            let root = super::unit_render::MeshPose::root(object, pose, direct);
            roots.insert(InterpKey::Object(object.id), root);
        })
        .expect("inline root projection cannot be cancelled");
        self.add_flight_roots(roots);
    }

    /// Only the final transform per ID survives. Iterating the snapshot directly
    /// keeps equal-ID order without sorting or allocating owned mesh inputs.
    fn add_flight_roots(&self, roots: &mut Roots) {
        for flight in &self.effects.projectiles {
            if let Some(root) = flight.visible_root() {
                roots.insert(flight.driver.key(flight.id), root);
            }
        }
    }

    pub(crate) fn take_render_roots(&self, rows: &[UnitRenderInput]) -> Roots {
        let roots = self.scene.render_memo.prepared.lock().roots.take();
        roots.unwrap_or_else(|| {
            let mut roots = object_roots(rows, self.effects.projectiles.len());
            self.add_flight_roots(&mut roots);
            roots
        })
    }

    pub(crate) fn take_draw_index(&self, rows: &[UnitRenderInput]) -> DrawIndex {
        let index = self.scene.render_memo.prepared.lock().index.take();
        index.unwrap_or_else(|| DrawIndex::new(rows, self.standalone_projectile_render_inputs()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use crate::presentation_frame::FrameObjects;
    use glam::Vec3;

    #[cfg(feature = "game_client")]
    #[test]
    fn nuclear_burst_is_observed_from_the_field_without_consuming_it() {
        let mut logic = GameLogic::new();
        let id = logic.special_ops.special_power_strikes.spawn_neutron_slow_death_field_with_dispatch(
            crate::game_logic::ObjectId(1), Team::USA, Vec3::new(20., 9., 40.),
            0, 0, &mut |_, _, _, _, _, _| false,
        );
        let first = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        let again = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        assert_eq!(first.effects.nuclear_bursts, again.effects.nuclear_bursts);
        assert_eq!(first.effects.nuclear_bursts.len(), 1);
        let burst = first.effects.nuclear_bursts[0];
        assert_eq!(burst.center, Vec3::new(20., 40., 9.));
        assert_eq!(burst.id, id);
        assert_eq!(burst.elapsed_ticks, 0);
        assert_eq!(burst.lifetime_ticks, 105);
        logic.timing.frame = 3;
        let step = WorldStep::capture(&logic, &first, Vec::new());
        assert_eq!(step.effects.bursts[0].elapsed_ticks, 3);
        assert_eq!(step.effects.motion.frame, step.frame);
        assert_eq!(first.effects.nuclear_bursts[0].elapsed_ticks, 0);
    }

    #[cfg(feature = "game_client")]
    #[test]
    fn fresh_world_step_observes_real_movement_and_rejects_reused_ids() {
        fn unit() -> GameLogic {
            let mut logic = GameLogic::new();
            let mut template = ThingTemplate::new("StepSoldier");
            template.add_kind_of(KindOf::Infantry);
            template.set_authored_draw_models(Some("test_model"), &[]);
            logic.definitions.templates.insert(template.name.clone(), template);
            logic.create_object("StepSoldier", Team::USA, Vec3::ZERO).unwrap();
            logic
        }
        let mut logic = unit();
        let base = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        let id = base.objects[0].id;
        let mut peer = unit();
        for world in [&mut logic, &mut peer] {
            world.set_fixture_object_position(id, Vec3::X * 3.);
            world.timing.frame += 1;
        }
        let captured = WorldStep::capture(&logic, &base, Vec::new());
        let (_, matrix) = captured.changes.iter().find(|(k, _)| *k == InterpKey::Object(id)).unwrap();
        assert_eq!(matrix.w_axis.x, 3.);
        assert_eq!(captured.frame, base.frame.0 + 1);
        assert!(WorldStep::capture(&peer, &base, Vec::new()).changes.is_empty());
        assert_eq!(base.objects[0].position, Vec3::ZERO);
        // Beyond the spawn ticks the AI no longer snaps units to cell centers.
        logic.timing.frame = 10;
        logic.work.snapshot_cache.worker_pose_changes = Some(Default::default());
        let actor = logic.host_object_mut(id).unwrap();
        actor.motion.pathfind_layer = generals_sim::pathfinding::PathfindLayerEnum::Ground as u8;
        crate::fixture_content::arm_with_stats(actor, crate::game_logic::Weapon {
            range: 120., can_target_ground: true, damage: 5., ..Default::default()
        });
        logic.apply_pending_idle_mood_reset(id);
        logic.settle_ground_units();
        assert!(logic.host_objects().is_resting(&id));
        assert!(!logic.can_reuse_resting_draw(&id));
        // A skipped step must never snap a stopped actor back to the base.
        for x in [3., 3., 5.] {
            if x == 5. {
                logic.set_fixture_object_position(id, Vec3::X * x);
            }
            logic.timing.frame += 1;
            let step = WorldStep::capture(&logic, &base, Vec::new());
            let mut poses = step.changes.iter().filter(|(k, _)| *k == InterpKey::Object(id));
            assert_eq!(poses.next().unwrap().1.w_axis.x, x);
            assert!(poses.next().is_none(), "a woken actor must only be drawn once");
        }
        logic.destroy_all_objects_immediate_with_effects_checked(&mut Default::default()).unwrap();
        for _ in 0..2 {
            logic.timing.frame += 1;
            let step = WorldStep::capture(&logic, &base, Vec::new());
            assert!(step.effects.hidden.contains(&InterpKey::Object(id)));
        }
    }

    fn crowd() -> Arc<PresentationFrame> {
        let mut logic = GameLogic::new();
        let mut template = ThingTemplate::new("WorkerTank");
        template.add_kind_of(KindOf::Vehicle);
        template.set_authored_draw_models(Some("test_model"), &[]);
        logic.definitions.templates.insert(template.name.clone(), template);
        logic
            .create_object("WorkerTank", Team::USA, Vec3::ZERO)
            .unwrap();
        let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        let seed = frame.objects[0].clone();
        frame.objects = (1..=140)
            .map(|i| {
                let mut row = seed.clone();
                row.position.x = i as f32;
                row.id.0 = i;
                row.drawable_hidden = i == 8;
                row.visual.engine_bridged = i == 99;
                if i == 3 {
                    row.visual.receiving_draw_models = None;
                }
                row
            })
            .collect();
        Arc::new(frame)
    }

    #[test]
    fn riders_use_first_resident_while_mesh_uses_last_named_override() {
        let mut frame = Arc::unwrap_or_clone(crowd());
        frame.objects.truncate(3);
        let carrier = ObjectId(1);
        let first = ObjectId(2);
        let second = ObjectId(3);
        frame.objects[0].occupants.garrisoned_units = vec![first, second];
        for rider in &mut frame.objects[1..] {
            rider.occupants.contained_by = Some(carrier);
        }

        let mut direct = frame.poses.direct_host_drawables.remove(0);
        direct.object = frame.objects[0].clone();
        direct.resident = true;
        direct.authored_client_template_required = false;
        direct.receiving_client_template = None;
        direct.visual_template_name = "ChinaTankOVERLORD".into();
        let mut replacement = direct.clone();
        replacement.visual_template_name = "Truck".into();
        frame.poses.direct_host_drawables = vec![direct, replacement];

        let projected = |frame: &PresentationFrame| {
            let mut ids = Vec::new();
            frame
                .visit_unit_sources(
                    || false,
                    |object, direct| {
                        if object.id == carrier {
                            assert_eq!(direct.unwrap().visual_template_name, "Truck");
                        }
                        ids.push(object.id);
                    },
                )
                .unwrap();
            ids
        };
        assert_eq!(projected(&frame), [carrier, first]);
        frame.poses.direct_host_drawables[0].resident = false;
        assert_eq!(projected(&frame), [carrier]);

        // An omitted carrier can still describe containment. Its first
        // archived row supplies that fact, even when only the second is resident.
        frame.objects.remove(0);
        frame.poses.direct_host_drawables[0]
            .object
            .transport
            .contain_module_kind = crate::game_logic::ContainModuleKind::Parachute;
        assert_eq!(projected(&frame), [first, second, carrier]);
        frame.poses.direct_host_drawables[1].resident = false;
        assert_eq!(projected(&frame), [first, second]);
        frame.poses.direct_host_drawables.clear();
        assert!(projected(&frame).is_empty());
    }

    #[test]
    fn parallel_projection_preserves_serial_rows_and_skips() {
        let mut frame = crowd();
        let seed = frame.objects[0].clone();
        Arc::make_mut(&mut frame).objects = (1..=1024).map(|i| {
            let mut row = seed.clone();
            row.id.0 = i;
            row.position.z = i as f32;
            row.visual.engine_bridged = i % 7 == 0;
            row.drawable_hidden = i % 11 == 0;
            row
        }).collect();
        let project = |threads| rayon::ThreadPoolBuilder::new().num_threads(threads)
            .build().unwrap().install(|| frame.project_unit_rows(|| false).unwrap());
        let serial = project(1);
        assert!(!serial.is_empty());
        assert_eq!(project(4), serial);
        assert!(frame.project_unit_rows(|| true).is_none());
    }

    #[test]
    fn prepared_crowd_matches_inline_including_fallback_and_skipped_rows() {
        let mut frame = crowd();
        for id in [810, 1, 811, 812] {
            Arc::make_mut(&mut frame).effects.projectiles.push(
                crate::presentation_frame::PresentationProjectile {
                    driver: Default::default(),
                    id: ObjectId(id),
                    position: Vec3::Y,
                    velocity: Vec3::X,
                    target_position: Vec3::Z,
                    shooter_id: ObjectId(19),
                    target_id: None,
                    damage: 1.,
                    lifetime: 1.,
                    max_lifetime: 2.,
                    is_homing: true,
                    projectile_object_name: if id == 812 { "NONE" } else { "Rocket" }.into(),
                    model_key: if id < 810 { "Test".into() } else { String::new() },
                    model_hidden: id == 811,
                    exhaust_name: String::new(),
                },
            );
        }
        // The independent legacy launcher can allocate the same ID. Only
        // the host shot has a matching object-owned mesh in this crowd.
        let mut legacy = frame.effects.projectiles[1].clone();
        legacy.driver = crate::presentation_frame::ProjectileDriver::Legacy;
        legacy.position = Vec3::Z;
        Arc::make_mut(&mut frame).effects.projectiles.push(legacy);
        // Cold and warmed roster lookups must exclude the same owned shot.
        let cold: FrameObjects = frame.objects.iter().cloned().collect();
        let standalone = cold.filter_standalone_projectiles(frame.projectile_render_inputs());
        assert!(cold.by_id(ObjectId(1)).is_some());
        assert_eq!(cold.filter_standalone_projectiles(frame.projectile_render_inputs()), standalone);
        let expected = frame.unit_render_inputs();
        let mut skipped = Roots::default();
        frame.project_interpolation_roots(&mut skipped);
        let full = render_roots(&expected, &frame.projectile_render_inputs());
        assert_eq!(skipped, full);
        assert_eq!(frame.take_render_roots(&expected), full);
        assert!(!full.contains_key(&InterpKey::Projectile(ObjectId(811))));
        assert!(!full.contains_key(&InterpKey::Projectile(ObjectId(812))));
        let mut worker = UnitPreparation::default();
        worker.schedule(&frame);
        assert!(frame.scene.render_memo.pending.lock().is_some());
        frame.arm_render_memo();
        drop(worker); // Drain the queue deterministically for the ready path.
        assert_eq!(frame.take_prepared().expect("worker result"), expected);
        // Empty fallback inputs prove both views were produced by the worker.
        let roots = frame.take_render_roots(&[]);
        assert_eq!(roots, full);
        assert!(roots.contains_key(&InterpKey::Object(ObjectId(1))));
        assert!(roots.contains_key(&InterpKey::Projectile(ObjectId(1))));
        let index = frame.take_draw_index(&[]);
        assert_eq!(
            index,
            DrawIndex::new(&expected, frame.standalone_projectile_render_inputs())
        );
        assert!(roots.contains_key(&InterpKey::LegacyProjectile(ObjectId(1))));
        assert_eq!(index.projectiles.len(), 2);
        assert_eq!(index.projectiles[0].id, ObjectId(1));
        assert_eq!(index.projectiles[0].driver, crate::presentation_frame::ProjectileDriver::Legacy);
        assert_eq!(index.projectiles[1].id, ObjectId(810));
        assert!(frame.scene.render_memo.pending.lock().is_none());
        frame.disarm_render_memo();
    }

    #[test]
    fn skipped_tick_projects_the_same_poses_as_full_draws() {
        use crate::presentation_frame::FrozenObjectPose;
        let mut frame = crowd();
        let frame = Arc::make_mut(&mut frame);
        frame.objects[0].motion.collapse.local_lean = [0.3, -0.2];
        frame.objects[1].motion.collapse.lean_radians = 0.4;
        frame.objects[1].motion.collapse.dir_y = 1.;
        frame.objects[2].visual.mesh_scale = 0.;
        frame.objects[3].visual.mesh_scale = f32::NAN;
        frame.poses.object_poses.insert(ObjectId(2), FrozenObjectPose::Tumble(Mat4::from_rotation_x(0.2)));
        let direct = &mut frame.poses.direct_host_drawables[0];
        direct.resident = true;
        direct.visual_mesh_scale = 1.75;
        let mut rubble = direct.clone();
        rubble.object.id = ObjectId(200);
        rubble.object.destroyed = true;
        rubble.visual_mesh_scale = 0.5;
        frame.poses.direct_host_drawables.push(rubble);
        let mut roots = Roots::default();
        roots.insert(InterpKey::Object(ObjectId(999)), Mat4::IDENTITY);
        frame.project_interpolation_roots(&mut roots);
        assert_eq!(roots, render_roots(&frame.unit_render_inputs(), &[]));
        assert!(roots.contains_key(&InterpKey::Object(ObjectId(200))));
        assert!((roots[&InterpKey::Object(ObjectId(1))].x_axis.length() - 1.75).abs() < 1e-5);
    }

    #[test]
    fn catch_up_reuses_only_released_snapshot_buffers() {
        let held = crowd();
        let busy = SnapshotStorage::reclaim(held.clone());
        assert_eq!(busy.objects.capacity(), 0);
        assert_eq!(held.objects.len(), 140);
        let rows = held.objects.as_ptr();
        let direct = held.poses.direct_host_drawables.as_ptr();
        let spare = SnapshotStorage::reclaim(held);
        assert!(spare.objects.is_empty() && spare.drawables.is_empty());
        assert_eq!(spare.objects.as_ptr(), rows);
        assert_eq!(spare.drawables.as_ptr(), direct);
        let frame = crowd();
        let reader = frame.objects.clone();
        let spare = SnapshotStorage::reclaim(frame);
        assert_eq!(spare.objects.capacity(), 0);
        assert_eq!(reader.by_id(ObjectId(7)).unwrap().position.x, 7.);
    }

    #[test]
    fn returned_arenas_are_empty_and_never_reclaim_a_readers_snapshot() {
        let frame = crowd();
        let mut worker = UnitPreparation::default();
        let (tx, rx) = sync_channel(4);
        worker.sender = Some(tx);
        let held = crowd();
        worker.retire(held.clone());
        assert!(rx.try_recv().is_err());
        let old_frame = crowd();
        let old_storage = old_frame.objects.as_ptr();
        let _ = old_frame.objects.by_id(ObjectId(7)).unwrap();
        worker.retire(old_frame);
        let mut rows = frame.unit_render_inputs();
        rows.reserve(300);
        let allocation = rows.as_ptr();
        worker.recycle(rows);
        worker.schedule(&frame);
        worker.sender.take();
        run(rx, worker.vacant.clone());
        frame.arm_render_memo();
        let projected = frame.take_prepared().unwrap();
        assert_eq!(projected.as_ptr(), allocation);
        assert_eq!(projected, frame.build_unit_render_inputs());
        let storage = worker.vacant_storage();
        assert_eq!(storage.objects.as_ptr(), old_storage);
        assert!(storage.objects.is_empty() && storage.drawables.is_empty());
        assert_eq!(worker.vacant_storage().objects.capacity(), 0);
        assert_eq!(held.objects.len(), 140);
        let shared = held.objects.clone();
        drop(held);
        assert!(shared.clone().into_unique_rows().is_none());
        assert_eq!(shared.by_id(ObjectId(7)).unwrap().position.x, 7.);
        frame.disarm_render_memo();
    }

    #[test]
    fn published_rows_share_storage_until_edited_and_encode_as_a_list() {
        let frame = crowd();
        let mut copy = frame.objects.clone();
        assert_eq!(frame.objects.as_ptr(), copy.as_ptr());
        copy[0].position.x = 808.;
        assert_ne!(frame.objects[0].position.x, 808.);
        let encoded = serde_json::to_vec(&copy).unwrap();
        assert_eq!(encoded, serde_json::to_vec(copy.as_slice()).unwrap());
        let decoded: FrameObjects = serde_json::from_slice(&encoded).unwrap();
        assert_eq!(decoded.len(), copy.len());
        assert_eq!(decoded[0].position.x, 808.);
    }

    #[test]
    fn consecutive_publications_share_stable_payloads_and_detach_changes() {
        let mut logic = GameLogic::new();
        let mut template = ThingTemplate::new("WorkerTank");
        template.add_kind_of(KindOf::Vehicle);
        template.set_authored_draw_models(Some("test_model"), &[]);
        logic.definitions.templates.insert(template.name.clone(), template);
        logic.create_object("WorkerTank", Team::USA, Vec3::ZERO).unwrap();
        let first = PresentationFrame::try_publish_into(&mut logic, 0, None, false, Default::default(), None).unwrap();
        let id = first.objects[0].id;
        assert_eq!(first.objects.model_representatives(), &[0]);
        assert!(first.objects.by_id(id).is_some());
        logic.set_current_frame(1);
        let mut next = PresentationFrame::try_publish_into(
            &mut logic, 0, None, false, Default::default(), Some(&first),
        ).unwrap();
        assert!(std::ptr::eq(&*first.objects[0], &*next.objects[0]));
        assert!(std::ptr::eq(&*first.objects[0], &*next.poses.direct_host_drawables[0].object));
        assert_eq!(first.objects.model_representatives().as_ptr(), next.objects.model_representatives().as_ptr());
        next.objects[0].position.x = 11.;
        next.objects[0].id.0 += 1;
        assert!(next.objects.by_id(id).is_none());
        assert_eq!(first.objects.by_id(id).unwrap().position, Vec3::ZERO);
    }

    #[test]
    fn frame_lookup_tracks_reorder_duplicates_and_detached_edits() {
        let mut rows = crowd().objects.clone();
        let id = rows[0].id;
        let missing = crate::game_logic::ObjectId(u32::MAX);
        assert!(rows.by_id(missing).is_none());
        let original = rows.clone();
        rows[90].id = id;
        assert_eq!(rows.by_id(id).unwrap().position.x, 1.);
        assert_eq!(rows.last_by_id(id).unwrap().position.x, 91.);
        assert_eq!(
            rows.matching(id, |o| o.position.x > 10.)
                .unwrap()
                .position
                .x,
            91.
        );
        rows.reverse();
        assert_eq!(rows.by_id(id).unwrap().position.x, 91.);
        rows.retain(|row| row.id != id);
        assert!(rows.by_id(id).is_none());
        assert_eq!(original.last_by_id(id).unwrap().position.x, 1.);
    }

    #[test]
    #[ignore = "manual timing of a full selection, including cold index construction"]
    fn measure_full_roster_selection() {
        use std::hint::black_box;
        use std::time::Instant;
        let mut frame = Arc::unwrap_or_clone(crowd());
        let seed = frame.objects[0].clone();
        frame.objects = (1..=1024)
            .map(|i| {
                let mut row = seed.clone();
                row.id.0 = i;
                row.commands.command_set_name = format!("CommandSet{}", i % 4);
                row
            })
            .collect();
        frame.selected = frame.objects.iter().rev().map(|row| row.id).collect();
        let linear =
            |frame: &PresentationFrame| {
                let mut names = Vec::new();
                for id in frame.selected.clone() {
                    if let Some(o) = frame.objects.iter().find(|o| {
                        o.id == id && o.eligible_for_selection_ui()
                    }) {
                        names.push(o.commands.command_set_name.clone());
                    }
                }
                names
            };
        assert_eq!(linear(&frame), frame.selected_command_set_names());
        let mut samples = [Vec::new(), Vec::new()];
        for round in 0..31 {
            for mode in [round % 2, 1 - round % 2] {
                // Republish exactly the same inputs with an empty index every time.
                frame.objects = frame.objects.to_vec().into();
                let start = Instant::now();
                let names = if mode == 0 {
                    linear(black_box(&frame))
                } else {
                    black_box(&frame).selected_command_set_names()
                };
                samples[mode].push(start.elapsed());
                assert_eq!(black_box(names).len(), 1024);
            }
        }
        for sample in &mut samples {
            sample.sort();
        }
        eprintln!(
            "1024 selected, median linear {:?}, indexed {:?}",
            samples[0][15], samples[1][15]
        );
    }

    #[test]
    fn stalled_worker_never_blocks_draw_or_publishes_into_the_next_draw() {
        let frame = crowd();
        let expected = frame.build_unit_render_inputs();
        let ticket = Arc::new(Mutex::new(None));
        let late = Arc::downgrade(&ticket);
        *frame.scene.render_memo.pending.lock() = Some(Pending {
            owner: Arc::downgrade(&frame),
            result: ticket,
        });
        frame.arm_render_memo();
        assert_eq!(frame.take_unit_render_inputs(), expected);
        assert!(late.upgrade().is_none());
        frame.disarm_render_memo();
        assert!(frame.project_unit_rows(|| true).is_none());
    }

    #[test]
    fn only_an_unchanged_publication_reuses_unconsumed_rows() {
        let mut frame = crowd();
        let mut worker = UnitPreparation::default();
        worker.begin_draw(&frame);
        let original = frame.unit_render_inputs_shared();
        worker.end_draw(&frame);

        worker.begin_draw(&frame);
        assert!(frame.scene.render_memo.pending.lock().is_none());
        assert!(Arc::ptr_eq(&original, &frame.unit_render_inputs_shared()));
        worker.end_draw(&frame);

        Arc::make_mut(&mut frame).objects[0].position.x += 10.0;
        worker.begin_draw(&frame);
        let changed = frame.unit_render_inputs_shared();
        assert!(!Arc::ptr_eq(&original, &changed));
        assert_eq!(*changed, frame.build_unit_render_inputs());
        drop(changed);
        let _collected = frame.take_unit_render_inputs();
        worker.end_draw(&frame);
        assert!(worker.read_only.is_none());
    }

    #[test]
    fn replaced_or_cancelled_frame_cannot_supply_old_rows() {
        let mut frame = crowd();
        let mut worker = UnitPreparation::default();
        worker.schedule(&frame);
        Arc::make_mut(&mut frame).objects[0].position.x = 1234.0;
        frame.arm_render_memo();
        assert!(frame.take_prepared().is_none());
        frame.disarm_render_memo();
        worker.schedule(&frame);
        frame.disarm_render_memo();
        assert!(frame.scene.render_memo.pending.lock().is_none());
    }
}
