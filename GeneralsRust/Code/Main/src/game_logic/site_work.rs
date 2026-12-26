//! How a builder works on a site. A dozer pushes along the edge with its blade
//! down, backs off, shifts over by a blade's width and pushes again. A worker
//! walks round the site and hammers here and there. Both stay outside the
//! walls, and how fast the building goes up does not depend on any of it.
//!
//! Enhanced rules only.
use super::{AIState, GameLogic, HostGeometryType, KindOf, Object, ObjectId, ScriptPresentationEffects};
use super::gunnery::noise;
use generals_game_domain::math::PortableMath as _;
use generals_sim::dozer::{ActionState, DozerBuildSubTask, DozerTask};
use generals_sim::pathfinding::SURFACE_GROUND;
use glam::{Vec2, Vec3, Vec3Swizzles};

/// Room between the blade and the wall at the end of a push.
const GAP: f32 = 2.;
/// Between a worker and the wall he hammers at.
const REACH: f32 = 5.;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
enum Step {
    /// Forward to the wall, blade down.
    Push,
    /// Away from it again and over to the next strip.
    Back,
    /// A worker on his way along the wall.
    Walk,
    /// Hammering until then.
    Hammer(u32),
}

/// One builder at one site.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct Shift {
    site: ObjectId,
    /// Out of the side he works on, for a vehicle.
    out: Vec2,
    step: Step,
    /// Where along that side, or along the way round for a worker.
    at: f32,
    /// Which way he goes along it.
    way: f32,
    since: u32,
    turns: u32,
}

/// The ground plan of a site, seen from its middle.
struct Plan { middle: Vec2, along: Vec2, half: Vec2, boxed: bool }

impl Plan {
    fn of(site: &Object) -> Self {
        let shape = site.geometry_info();
        let (sin, cos) = site.get_orientation().p_sin_cos();
        let boxed = shape.geom_type == HostGeometryType::Box;
        let half = Vec2::new(shape.major_radius, if boxed { shape.minor_radius } else { shape.major_radius });
        Self { middle: site.get_position().xz(), along: Vec2::new(cos, -sin), half, boxed }
    }

    /// The side nearest to `p`, as the direction out of it.
    fn side(&self, p: Vec2) -> Vec2 {
        let from = p - self.middle;
        if !self.boxed { return from.normalize_or(self.along); }
        let (x, y) = (from.dot(self.along), from.dot(self.along.perp()));
        if x.abs() - self.half.x > y.abs() - self.half.y { self.along * x.signum() } else { self.along.perp() * y.signum() }
    }

    /// From the middle to the wall on that side, and to either end of it.
    fn side_size(&self, out: Vec2) -> (f32, f32) {
        if out.dot(self.along).abs() > 0.7 || !self.boxed { (self.half.x, self.half.y) } else { (self.half.y, self.half.x) }
    }

    /// How far the wall is out at `t` along the side. Round sites recede.
    fn wall(&self, out: Vec2, t: f32) -> f32 {
        let (deep, wide) = self.side_size(out);
        if self.boxed { deep } else { (deep * deep - t.abs().min(0.9 * wide).powi(2)).max(0.).sqrt() }
    }

    /// A point on the way round the site and the direction out of it.
    fn round(&self, at: f32) -> (Vec2, Vec2) {
        if !self.boxed {
            let (sin, cos) = (at / (self.half.x + REACH)).p_sin_cos();
            let out = self.along * cos + self.along.perp() * sin;
            return (self.middle + out * (self.half.x + REACH), out);
        }
        let mut left = at.rem_euclid(self.girth());
        let mut out = self.along;
        loop {
            let (deep, wide) = self.side_size(out);
            if left < 2. * wide { return (self.middle + out * (deep + REACH) + out.perp() * (left - wide), out); }
            left -= 2. * wide;
            out = out.perp();
        }
    }

    fn girth(&self) -> f32 {
        if self.boxed { 4. * (self.half.x + self.half.y) } else { std::f32::consts::TAU * (self.half.x + REACH) }
    }

    /// Where on the way round somebody at `p` stands.
    fn nearest(&self, p: Vec2) -> f32 {
        let steps = (self.girth() / 4.).ceil().clamp(8., 200.) as i32;
        (0..steps).map(|i| i as f32 * self.girth() / steps as f32)
            .min_by(|&a, &b| self.round(a).0.distance_squared(p).total_cmp(&self.round(b).0.distance_squared(p)))
            .unwrap_or(0.)
    }
}

/// Positive to the left, as orientations count.
fn turn_to(o: &Object, to: Vec2) -> f32 {
    let here = o.unit_direction_vector_2d();
    (-here.perp_dot(to)).p_atan2(here.dot(to))
}

impl Object {
    /// Still has an order to finish before the next one in line. A builder
    /// rolling back from finished work has not.
    pub(crate) fn busy(&self, append_movement: bool) -> bool {
        self.dozer_task_build_target().is_some()
            || self.dozer_task_repair_target().is_some()
            || (!append_movement && self.waiting_for_path)
            || match self.ai_state() {
                AIState::Moving => !append_movement && !self.leaves_work(),
                AIState::Attacking
                | AIState::AttackMoving
                | AIState::Constructing
                | AIState::Repairing
                | AIState::SeekingRepair
                | AIState::SeekingHealing
                | AIState::Entering
                | AIState::Capturing
                | AIState::Exiting => true,
                _ => false,
            }
    }

    /// Rolling back from a building that is finished.
    pub(super) fn leaves_work(&self) -> bool {
        self.is_kind_of(KindOf::Dozer) && self.ai_state() == AIState::Moving
            && self.last_command_source == super::host_command_button_hunt::HUNT_CMD_FROM_AI
    }

    /// The building he is at work on right now, having arrived.
    pub(super) fn works_on(&self) -> Option<ObjectId> {
        let tasks = &self.dozer_tasks;
        if self.ai_state() != AIState::Idle || self.movement.target_position.is_some() || self.is_kind_of(KindOf::Aircraft) { return None; }
        let slot = match tasks.current {
            DozerTask::Build if tasks.build_sub_task == DozerBuildSubTask::DoBuildAtDock => 0,
            DozerTask::Repair => 1,
            _ => return None,
        };
        let action = &tasks.primary.actions[slot];
        (matches!(action.state, ActionState::DoAction { .. }) && action.control.goal_object != 0)
            .then(|| ObjectId(action.control.goal_object))
    }
}

impl GameLogic {
    /// Room for him at `p`, next to the site.
    fn workable(&self, o: &Object, site: ObjectId, p: Vec2) -> bool {
        let grid = &self.pathfinding_system.grid;
        let cell = grid.world_to_grid(Vec3::new(p.x, 0., p.y));
        if !grid.is_valid_pos(cell) { return false; }
        let at = o.get_position();
        if self.terrain_height_at(Vec3::new(p.x, at.y, p.y)).is_some_and(|h| (h - at.y).abs() > 6.) { return false; }
        // The cells right at the wall count as part of the site.
        let near = self.objects.get(&site).is_some_and(|s| {
            let plan = Plan::of(s);
            let from = p - plan.middle;
            let over = Vec2::new(from.dot(plan.along).abs(), from.dot(plan.along.perp()).abs()) - plan.half;
            over.max_element() < 12.
        });
        if !near && !grid.cell_passable_for(cell, SURFACE_GROUND, false) { return false; }
        let shape = o.geometry_info();
        !self.partition_manager.ids_in_radius(p.x, p.y, 110.).into_iter().map(ObjectId)
            .filter(|&id| id != site && id != o.id).filter_map(|id| self.objects.get(&id))
            .any(|wall| wall.is_kind_of(KindOf::Structure) && wall.is_alive() && wall.contained_by.is_none()
                && !wall.status.no_collisions && !wall.is_kind_of(KindOf::NoCollide) && wall.geometry_info().authored
                && super::world_scripts::rebuild_dozer::dozer_tasks::vehicle_overlaps_wall(Vec3::new(p.x, at.y, p.y), shape, wall.get_position(), wall.get_orientation(), wall.geometry_info()))
    }

    /// Under way to his place at the site and in no need of another route.
    pub(super) fn bound_for_work(&self, id: ObjectId, to: Vec3) -> bool {
        self.motion_rules.enhanced() && self.objects.get(&id).is_some_and(|o| {
            let bound = o.movement.path.last().or(o.requested_destination.as_ref());
            o.ai_state() == AIState::Moving && bound.is_some_and(|p| p.xz().distance(to.xz()) < 5.)
        })
    }

    /// Close enough to begin, he goes from driving over to work without
    /// stopping in between.
    pub(super) fn roll_up_to_work(&mut self, id: ObjectId, place: Option<Vec3>) -> generals_sim::GameLogicResult<()> {
        let Some(place) = place.filter(|_| self.motion_rules.enhanced()) else { return Ok(()) };
        let Some(o) = self.objects.get(&id) else { return Ok(()) };
        let near = if o.worker_ai_update { 6. } else { 0.9 * o.geometry_info().major_radius };
        if o.ai_state() != AIState::Moving || o.waiting_for_path || o.is_kind_of(KindOf::Aircraft)
            || o.dozer_tasks.build_sub_task != DozerBuildSubTask::MovingToBuildDockLocation
            || o.get_position().xz().distance(place.xz()) > near || !self.vehicle_dock_clear(id, o.get_position())
        {
            return Ok(());
        }
        let rolling = o.movement.velocity;
        self.dozer_inherited_ai_idle_owned(id)?;
        if let Some(o) = self.objects.get_mut(&id) {
            o.movement.velocity = rolling;
            o.invalidate_velocity_magnitude();
        }
        Ok(())
    }

    /// Those who are done, or were called away, forget the place they had.
    pub(super) fn end_shifts(&mut self) {
        if self.fieldcraft.room.shifts.is_empty() { return; }
        let mut shifts = std::mem::take(&mut self.fieldcraft.room.shifts);
        shifts.retain(|&id, shift| {
            let Some(o) = self.objects.get_mut(&id) else { return false };
            let on = o.works_on() == Some(shift.site);
            if !on && o.ai_state() == AIState::Idle && o.movement.target_position.is_none() {
                o.set_status_moving(false);
                o.set_actively_constructing(false);
            }
            on
        });
        self.fieldcraft.room.shifts = shifts;
    }

    fn start_shift(&self, o: &Object, site: &Object) -> Shift {
        let plan = Plan::of(site);
        let here = o.get_position().xz();
        let now = self.frame;
        let way = if noise(o.id.0, site.id.0) < 0.5 { -1. } else { 1. };
        if o.worker_ai_update {
            return Shift { site: site.id, out: Vec2::ZERO, step: Step::Walk, at: plan.nearest(here), way, since: now, turns: 0 };
        }
        let out = plan.side(here);
        let at = if plan.boxed { (here - plan.middle).dot(out.perp()) } else { 0. };
        Shift { site: site.id, out, step: Step::Push, at, way, since: now, turns: 0 }
    }

    /// One tick of work for a builder who stands at his site. The locomotor
    /// pass calls this where others hold their place. False if he is none.
    pub(super) fn work_the_site(
        &mut self, id: ObjectId, dt: f32,
        pass: &mut super::world_tick::motion_sweep::TravelPass,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> bool {
        if !self.motion_rules.enhanced() { return false; }
        let found = self.objects.get(&id).and_then(|o| Some((o, self.objects.get(&o.works_on()?)?)));
        let Some((o, site)) = found.filter(|(o, _)| !o.is_above_terrain() && o.can_move()) else {
            self.fieldcraft.room.shifts.remove(&id);
            return false;
        };
        let mut shift = self.fieldcraft.room.shifts.get(&id).copied().filter(|s| s.site == site.id)
            .unwrap_or_else(|| self.start_shift(o, site));
        let plan = Plan::of(site);
        let (face, speed) = if o.worker_ai_update { self.walk_round(o, &plan, &mut shift) } else { self.doze(o, &plan, &mut shift) };
        let labours = match shift.step { Step::Push => true, Step::Hammer(_) => turn_to(o, face).abs() < 0.3, _ => false };
        let walks = shift.step == Step::Walk;

        // The same weight and turning as on the road.
        let left = turn_to(o, face);
        let (start, stop) = o.heft(self.motion_rules);
        let top = o.effective_max_speed();
        let goal = speed * top * (1. - left.abs() / 1.1).max(0.);
        let turn_dt = dt * o.swing(self.motion_rules, left) * if o.worker_ai_update { 1. } else { 0.8 };
        let from = o.get_position();
        let aim = from + Vec3::new(face.x, 0., face.y) * 1000.;
        if left.abs() > 0.004 && self.rotate_owned_towards_position_with_effects(id, aim, turn_dt, self.frame, effects).is_none() {
            return true;
        }
        let Some(o) = self.objects.get_mut(&id) else { return true };
        let ahead = o.unit_direction_vector_2d();
        let rolling = o.movement.velocity.xz().dot(ahead);
        let rate = dt * if goal.abs() > rolling.abs() && goal * rolling >= 0. { start } else { stop };
        let rolling = rolling + (goal - rolling).clamp(-rate, rate);
        o.movement.velocity = Vec3::new(ahead.x * rolling, o.movement.velocity.y, ahead.y * rolling);
        o.invalidate_velocity_magnitude();
        o.maintain_pos_valid = false;
        o.horizontal_stepped_frame = Some(self.frame);
        o.set_actively_constructing(labours);
        if o.worker_ai_update {
            if walks { o.set_status_moving(true) } else { o.set_status_moving(false) }
        }
        let wish = from + Vec3::new(ahead.x, 0., ahead.y) * (rolling * dt);
        let to = self.sweep_locomotor_step(id, wish, false, pass);
        // Something is in the way: leave it at that and try elsewhere.
        if rolling.abs() > 1. && (to - from).xz().length() < 0.3 * rolling.abs() * dt && shift.since + 6 < self.frame {
            shift.step = match shift.step { Step::Back => Step::Push, Step::Push => Step::Back, _ => Step::Hammer(self.frame + 60) };
            shift.way = -shift.way;
            shift.since = self.frame;
        }
        self.fieldcraft.room.shifts.insert(id, shift);
        self.publish_travel_position(id, to, self.frame, effects);
        true
    }

    /// Which way a dozer looks and what share of its speed it drives.
    fn doze(&self, o: &Object, plan: &Plan, shift: &mut Shift) -> (Vec2, f32) {
        let hull = o.geometry_info();
        let (long, half_width) = (hull.major_radius, hull.minor_radius.min(hull.major_radius));
        let here = o.get_position().xz();
        let (out, side) = (shift.out, shift.out.perp());
        let (gap, t) = ((here - plan.middle).dot(out), (here - plan.middle).dot(side));
        let front = plan.wall(out, shift.at) + long + GAP;
        let stroke = 1.6 * long;
        let spent = self.frame - shift.since;
        match shift.step {
            Step::Push if gap <= front + 0.6 || spent > 150 => {
                (shift.step, shift.since) = (Step::Back, self.frame);
                shift.turns += 1;
                // The next strip. At the end of the wall he comes back.
                let reach = (plan.side_size(out).1 - 0.6 * half_width).max(0.);
                let strip = half_width * (1.3 + 0.5 * noise(o.id.0, shift.turns));
                for way in [shift.way, -shift.way] {
                    let at = (shift.at + way * strip).clamp(-reach, reach);
                    let front = plan.wall(out, at) + long + GAP;
                    let clear = |gap: f32| self.workable(o, shift.site, plan.middle + out * gap + side * at);
                    if (at - shift.at).abs() > 0.4 * strip && clear(front) && clear(front + stroke) {
                        (shift.at, shift.way) = (at, way);
                        break;
                    }
                }
            }
            Step::Back if gap >= front + stroke || spent > 120 => (shift.step, shift.since) = (Step::Push, self.frame),
            _ => {}
        }
        // Along the strip, joining it from the side in a gentle curve.
        let off = (shift.at - t).clamp(-long, long);
        if shift.step == Step::Push {
            ((-out * 1.1 * long + side * off).normalize_or(-out), 0.34)
        } else {
            (-(out * 1.6 * long + side * off).normalize_or(out), -0.45)
        }
    }

    /// The same for a worker on foot.
    fn walk_round(&self, o: &Object, plan: &Plan, shift: &mut Shift) -> (Vec2, f32) {
        let here = o.get_position().xz();
        let now = self.frame;
        let (spot, out) = plan.round(shift.at);
        match shift.step {
            Step::Hammer(until) if now >= until => {
                shift.turns += 1;
                (shift.step, shift.since) = (Step::Walk, now);
                let far = 8. + 10. * noise(o.id.0, shift.turns);
                // Now and then he turns round.
                if noise(o.id.0, shift.turns + 1000) < 0.2 { shift.way = -shift.way; }
                for way in [shift.way, -shift.way] {
                    let at = shift.at + way * far;
                    if self.workable(o, shift.site, plan.round(at).0) {
                        (shift.at, shift.way) = (at, way);
                        break;
                    }
                }
            }
            Step::Walk if here.distance(spot) < 1.5 || now - shift.since > 90 => {
                (shift.step, shift.since) = (Step::Hammer(now + 50 + (60. * noise(o.id.0, shift.turns + 2000)) as u32), now);
            }
            _ => {}
        }
        if shift.step == Step::Walk {
            let way = spot - here;
            (way.normalize_or(-out), 0.75 * (way.length() / 4.).clamp(0.35, 1.))
        } else {
            (-out, 0.)
        }
    }
}
