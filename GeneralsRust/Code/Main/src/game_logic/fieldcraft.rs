//! What a man under fire does by himself. Whoever sees an enemy calls him out;
//! everyone near enough finds a spot of his own to shoot from: a free gap in
//! the line, a wall, a wreck, a tree, the ruins of a house, the lip of a
//! crater. Rounds that pass close frighten him, first onto his belly and then
//! into holding his fire. When it is over he picks up the order he had.
//!
//! The same rule serves five men and five hundred. Each one thinks twice a
//! second, a few of them per tick, and looks up his neighbours in a coarse
//! count of who stands where instead of asking every other man.
//!
//! Enhanced rules only.
use generals_game_domain::math::PortableMath as _;
use super::{AIState, GameLogic, KindOf, Object, ObjectId, ScriptPresentationEffects};
use super::gunnery::noise;
use game_engine::common::fast_hash::FxHashMap;
use glam::{Vec2, Vec3, Vec3Swizzles};
use std::collections::{BTreeMap, BTreeSet};

/// Room one man keeps around him in a fight.
const ROOM: f32 = 13.;
const THINKS: u32 = 16;
/// New routes per tick, so a hundred men rising together cost no hitch.
const ROUTES: u32 = 7;
/// Ticks without an enemy before he returns to what he was doing.
const CALM: u32 = 130;
const COOLS: f32 = 80.;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
enum Order {
    /// He was standing here.
    Hold(Vec3),
    /// He was fighting his way there.
    March(Vec3),
    /// He was sent to destroy this.
    Attack(ObjectId),
}

impl Order {
    /// A child attack or approach can replace the current path and target.
    /// The parent machine still owns the destination to resume after a detour.
    fn interrupted(march: Option<Vec3>, target: Option<ObjectId>, at: Vec3) -> Self {
        match (march, target) {
            (Some(goal), _) => Self::March(goal),
            (_, Some(victim)) => Self::Attack(victim),
            _ => Self::Hold(at),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
struct Man {
    fear: f32,
    felt: u32,
    /// On his way to this spot.
    post: Option<Vec3>,
    prey: Option<ObjectId>,
    order: Option<Order>,
    /// How well the spot shields him, and from where.
    cover: f32,
    front: Vec2,
    /// Content where he is until then.
    next: u32,
    contact: u32,
    /// When he set out for his post.
    set: u32,
    /// Something he runs from as soon as he dares to stand up.
    dread: Option<(Vec2, u32)>,
}

impl Man {
    fn fear(&self, now: u32) -> f32 {
        self.fear * (-(now.saturating_sub(self.felt) as f32) / COOLS).p_exp()
    }

    fn scare(&mut self, now: u32, by: f32) {
        self.fear = (self.fear(now) + by).min(1.2);
        self.felt = now;
    }
}

/// A balanced 2D tree per side in a single flat roster. Rebuild only
/// with the survey, then prune the far half of each split by distance.
/// Reindex when reading an archive, including old ID-ordered rosters.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(from = "Vec<(u32, ObjectId, Vec3)>")]
pub(crate) struct PositionIndex(Vec<(u32, ObjectId, Vec3)>);

impl From<Vec<(u32, ObjectId, Vec3)>> for PositionIndex {
    fn from(mut rows: Vec<(u32, ObjectId, Vec3)>) -> Self {
        fn split(rows: &mut [(u32, ObjectId, Vec3)], axis: usize) {
            if rows.len() < 2 { return; }
            let (left, _, right) = rows.select_nth_unstable_by(rows.len() / 2, |a, b| {
                a.2[axis].total_cmp(&b.2[axis]).then(a.1.cmp(&b.1))
            });
            split(left, 2 - axis);
            split(right, 2 - axis);
        }
        rows.sort_unstable_by_key(|row| row.0);
        let mut rest = &mut rows[..];
        while !rest.is_empty() {
            let n = rest.partition_point(|r| r.0 == rest[0].0);
            let (group, next) = rest.split_at_mut(n);
            split(group, 0);
            rest = next;
        }
        Self(rows)
    }
}

impl PositionIndex {
    pub(crate) fn nearest(&self, owner: u32, at: Vec2, range: f32) -> Option<(ObjectId, Vec3, f32)> {
        fn visit(rows: &[(u32, ObjectId, Vec3)], axis: usize, at: Vec2, range: f32,
            best: &mut Option<(ObjectId, Vec3, f32)>) {
            if rows.is_empty() { return; }
            let (left, rest) = rows.split_at(rows.len() / 2);
            let (_, id, p) = rest[0];
            let d = at.distance(p.xz());
            if d < range && best.is_none_or(|(old, _, r)| d < r || (d == r && id < old)) {
                *best = Some((id, p, d));
            }
            let delta = at[axis] - p.xz()[axis];
            let (near, far) = if delta < 0. { (left, &rest[1..]) } else { (&rest[1..], left) };
            visit(near, 1 - axis, at, range, best);
            if delta.abs() <= best.map_or(range, |b| b.2) {
                visit(far, 1 - axis, at, range, best);
            }
        }
        let start = self.0.partition_point(|r| r.0 < owner);
        let end = self.0.partition_point(|r| r.0 <= owner);
        let mut best = None;
        visit(&self.0[start..end], 0, at, range, &mut best);
        best
    }
}

/// Optional tuning for a traffic lab world. Ordinary matches, recordings
/// and restored worlds always start with the normal routing policy.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct TrafficExperiment {
    pub(crate) lane_strength: f32,
    pub(crate) congestion_price: f32,
    pub(crate) rank_by_destination: bool,
}

impl Default for TrafficExperiment {
    fn default() -> Self {
        Self {
            lane_strength: 0.125,
            congestion_price: 2.0,
            rank_by_destination: false,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Fieldcraft {
    #[serde(skip)]
    pub(crate) experiment: TrafficExperiment,
    men: BTreeMap<ObjectId, Man>,
    pub(crate) room: super::elbow_room::ElbowRoom,
    /// New units on their way into a shelter.
    #[serde(default)]
    pub(super) inbound: Vec<super::shelter::Bound>,
    /// Units to stop where they are.
    pub(super) halt: Vec<ObjectId>,
    /// Every foot soldier, as of the last survey.
    roster: Vec<ObjectId>,
    /// Enemies somebody on each side is shooting at.
    contacts: PositionIndex,
    /// Men of each side per patch of ground, standing there or bound for it.
    crowd: BTreeMap<(u32, i32, i32), u16>,
}

fn patch(owner: u32, at: Vec2) -> (u32, i32, i32) {
    let c = (at / ROOM).round();
    (owner, c.x as i32, c.y as i32)
}

impl Fieldcraft {
    pub(super) fn clear(&mut self) { *self = Self::default(); }

    fn at(&self, owner: u32, at: Vec2) -> f32 {
        f32::from(self.crowd.get(&patch(owner, at)).copied().unwrap_or(0))
    }

    /// 0 in the open, towards 1 behind something solid.
    pub(super) fn cover_from(&self, id: ObjectId, from: Vec2) -> f32 {
        self.men.get(&id).filter(|m| m.post.is_none() && m.front.dot(from) > 0.35).map_or(0., |m| m.cover)
    }

    /// How well he is shielded where he stands, from the side he faces.
    pub(super) fn shelter(&self, id: ObjectId) -> f32 {
        self.men.get(&id).filter(|m| m.post.is_none()).map_or(0., |m| m.cover)
    }

    /// Running for a spot of his own choosing.
    pub(super) fn dashing(&self, id: ObjectId) -> bool {
        self.men.get(&id).is_some_and(|m| m.post.is_some())
    }

    pub(super) fn fear(&self, id: ObjectId, now: u32) -> f32 {
        self.men.get(&id).map_or(0., |m| m.fear(now))
    }
}

struct Shield { at: Vec2, radius: f32, worth: f32 }

impl GameLogic {
    /// A foot soldier who decides for himself.
    fn fends(o: &Object) -> bool {
        o.is_kind_of(KindOf::Infantry) && o.is_alive() && !o.status.destroyed && o.transit.contained_by.is_none()
            && o.owner_player_id.is_some() && !o.is_kind_of(KindOf::IgnoredInGui) && !o.is_parachuting()
    }

    /// Something violent happened at `at`. Men of other sides within reach feel it.
    pub(super) fn frighten(&mut self, side: Option<u32>, at: Vec3, reach: f32, by: f32) {
        if !self.rules.motion_rules.enhanced() { return; }
        let now = self.timing.frame;
        for id in self.partition_manager.ids_in_radius(at.x, at.z, reach).into_iter().map(ObjectId) {
            let Some(o) = self.objects.get(&id).filter(|o| Self::fends(o) && o.owner_player_id != side) else { continue };
            let near = 1. - o.get_position().distance(at) / reach.max(1.);
            if near <= 0. || o.is_kind_of(KindOf::Hero) { continue; }
            let steady = 1. - 0.2 * o.veterancy.experience.level as u32 as f32;
            self.logistics.field_operations.fieldcraft.men.entry(id).or_default().scare(now, by * (0.4 + 0.6 * near) * steady * (0.7 + 0.6 * noise(id.0, 61)));
        }
    }

    /// A sun lights up. Everyone in sight of it throws himself down at once,
    /// waits for the wave to pass over him, then runs from what is coming.
    pub(super) fn dread(&mut self, at: Vec3, reach: f32) {
        if !self.rules.motion_rules.enhanced() { return; }
        let now = self.timing.frame;
        for id in self.partition_manager.ids_in_radius(at.x, at.z, reach).into_iter().map(ObjectId) {
            let Some(o) = self.objects.get_mut(&id).filter(|o| Self::fends(o)) else { continue };
            let far = o.get_position().xz().distance(at.xz());
            // Long enough for the wave to get here, and then some courage.
            let wait = 34. + far / generals_sim::special_power_strikes::NEUTRON_COAST + 50. * noise(id.0, 67);
            o.display.appearance.prone_timer = o.display.appearance.prone_timer.max(wait / 30.);
            let man = self.logistics.field_operations.fieldcraft.men.entry(id).or_default();
            man.scare(now, 1.2);
            if far < reach * 0.75 { man.dread = Some((at.xz(), now + wait as u32)); }
        }
    }

    /// Straight away from it, wherever a man can go.
    fn flight(&mut self, id: ObjectId) -> Option<Vec3> {
        let (from, when) = self.logistics.field_operations.fieldcraft.men.get(&id)?.dread?;
        if self.timing.frame < when { return None; }
        self.logistics.field_operations.fieldcraft.men.get_mut(&id)?.dread = None;
        let o = self.objects.get(&id).filter(|o| o.targeting.target.is_none())?;
        let at = o.get_position();
        let away = (at.xz() - from).normalize_or(Vec2::X);
        let run = 70. + 70. * noise(id.0, 68);
        let grid = &self.pathfinding_system.grid;
        let surfaces = if o.motion.locomotor.locomotor_surfaces == 0 { generals_sim::pathfinding::SURFACE_GROUND } else { o.motion.locomotor.locomotor_surfaces };
        [0., 0.6, -0.6, 1.2, -1.2].into_iter().find_map(|turn| {
            let to = at.xz() + Vec2::from_angle(turn + 0.5 * (noise(id.0, 69) - 0.5)).rotate(away) * run;
            let to = Vec3::new(to.x, at.y, to.y);
            let cell = grid.world_to_grid(to);
            (grid.is_valid_pos(cell) && grid.cell_passable_for(cell, surfaces, false) && self.peril(to.xz()) < 0.04).then_some(to)
        })
    }

    pub(super) fn tick_fieldcraft(&mut self, effects: &mut ScriptPresentationEffects<'_>) -> generals_sim::GameLogicResult<()> {
        if !self.rules.motion_rules.enhanced() { return Ok(()); }
        let now = self.timing.frame;
        self.pathfinding_system.grid.courtesy = true;
        if now.is_multiple_of(8) { self.survey(); }
        if now % 16 == 5 { self.make_room(); }
        if now % 16 == 13 { self.think_again(); }
        if now % 16 == 9 { self.dodge(); }
        if now % 8 == 2 { self.go_back(); }
        if now % 8 == 6 { self.trade_places(); }
        let foul = !self.battle.environment.landscape.ground.is_empty();
        if !foul && self.logistics.field_operations.fieldcraft.halt.is_empty() && self.logistics.field_operations.fieldcraft.contacts.0.is_empty() && self.logistics.field_operations.fieldcraft.men.is_empty() { return Ok(()); }
        self.keep_posts();
        for id in std::mem::take(&mut self.logistics.field_operations.fieldcraft.halt) {
            let done = self.enter_base_ai_idle_owned(id, effects);
            self.carry_on("halt", done)?;
        }
        let roster = std::mem::take(&mut self.logistics.field_operations.fieldcraft.roster);
        let ids = &roster[..];
        let mut routes = ROUTES;
        for &id in ids {
            if routes == 0 { break; }
            if !(id.0.wrapping_mul(7).wrapping_add(now)).is_multiple_of(THINKS) { continue; }
            if foul && self.step_out(id) || self.decide(id, effects)? { routes -= 1; }
        }
        self.logistics.field_operations.fieldcraft.roster = roster;
        Ok(())
    }

    fn survey(&mut self) {
        let mut ids: Vec<_> = self.objects.registered().filter(|(_, o)| Self::fends(o)).map(|(_, o)| o.id).collect();
        ids.sort_unstable_by_key(|id| id.0);
        let mut seen = BTreeSet::new();
        let mut crowd = std::mem::take(&mut self.logistics.field_operations.fieldcraft.crowd);
        crowd.clear();
        for &id in &ids {
            let Some(o) = self.objects.get(&id) else { continue };
            let Some(owner) = o.owner_player_id else { continue };
            // What a worker digs at or an engineer mends is no enemy contact.
            if let Some(target) = o.targeting.target && self.objects.get(&target)
                .is_some_and(|t| self.object_relationship(t, o) == game_engine::common::game_common::Relationship::Enemies)
            {
                seen.insert((owner, target));
            }
            let at = self.logistics.field_operations.fieldcraft.men.get(&id).and_then(|m| m.post).unwrap_or_else(|| o.get_position());
            *crowd.entry(patch(owner, at.xz())).or_default() += 1;
        }
        for &id in &ids {
            let runs = self.logistics.field_operations.fieldcraft.dashing(id);
            if self.objects.get(&id).is_some_and(|o| o.motion.physics.slipping != runs) && let Some(o) = self.objects.get_mut(&id) { o.motion.physics.slipping = runs; }
        }
        self.logistics.field_operations.fieldcraft.crowd = crowd;
        self.logistics.field_operations.fieldcraft.roster = ids;
        self.logistics.field_operations.fieldcraft.contacts = seen.into_iter().filter_map(|(owner, id)| {
            let o = self.objects.get(&id).filter(|o| o.is_alive() && !o.is_kind_of(KindOf::Aircraft))?;
            Some((owner, id, o.get_position()))
        }).collect::<Vec<_>>().into();
    }

    fn engage_nearby_contact(
        &mut self,
        id: ObjectId,
        owner: u32,
        at: Vec2,
        range: f32,
        stuck: bool,
    ) -> bool {
        let Some((foe, to, _)) = self.logistics.field_operations.fieldcraft.contacts.nearest(owner, at, range * 0.9) else {
            return false;
        };
        let ahead = (to.xz() - at).normalize_or_zero() * ROOM;
        let clear = self.logistics.field_operations.fieldcraft.at(owner, at) < 2. && self.logistics.field_operations.fieldcraft.at(owner, at + ahead) < 2.;
        (stuck || clear) && self.unit_command_attack_soft(id, foe)
    }

    /// Arrivals settle down, the frightened hug the ground, the dead are forgotten.
    fn keep_posts(&mut self) {
        let now = self.timing.frame;
        let mut men = std::mem::take(&mut self.logistics.field_operations.fieldcraft.men);
        men.retain(|&id, man| {
            let Some(o) = self.objects.get(&id).filter(|o| Self::fends(o)) else { return false };
            let ours = o.orders.last_command_source == super::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT;
            if (man.post.is_some() || man.order.is_some()) && !ours {
                // A new order from above replaces everything he had in mind.
                (man.post, man.order, man.prey, man.cover) = (None, None, None, 0.);
            }
            let moving = o.ai_state() == AIState::Moving;
            if let Some(post) = man.post {
                let reached = o.get_position().xz().distance(post.xz()) < 4.;
                // A clear shot on the way beats a perfect place. Only a man
                // who already left one behind finishes his run.
                let stuck = now > man.set + 40 && o.movement.velocity.xz().length() < 2.;
                if moving && (id.0 + now).is_multiple_of(5) && (man.prey.is_none() || stuck) && now > man.set + 8 {
                    let at = o.get_position().xz();
                    let owner = o.owner_player_id.unwrap_or_default();
                    let range = o.armament.selected_slot().and_then(|s| o.armament.slot(s)).map_or(0., |w| w.range);
                    // Repositioning clears the active target. A lone unit then
                    // disappears from its own side's next contact survey. Try
                    // its saved target before looking for a replacement.
                    let saved = man.prey.filter(|target| {
                        self.objects.get(target).is_some_and(|enemy| {
                            enemy.is_alive() && at.distance_squared(enemy.get_position().xz()) <= range * range
                        })
                    });
                    if saved.is_some_and(|target| self.unit_command_attack_soft(id, target))
                        || self.engage_nearby_contact(id, owner, at, range, stuck)
                    {
                        (man.post, man.prey, man.cover) = (None, None, 0.);
                        man.next = now + 60 + (120. * noise(id.0 ^ now, 62)) as u32;
                        return true;
                    }
                    if stuck {
                        // Shut in by his own side: think again.
                        man.post = None;
                        self.objects.schedule_mood_scan(id, now + 1);
                        self.logistics.field_operations.fieldcraft.halt.push(id);
                        return true;
                    }
                }
                if !moving || man.prey.is_some() && reached {
                    man.post = None;
                    man.next = now + 110 + (130. * noise(id.0 ^ now, 62)) as u32;
                    let prey = man.prey.take().filter(|p| self.objects.get(p).is_some_and(Object::is_alive));
                    if !prey.is_some_and(|prey| self.unit_command_attack_soft(id, prey)) {
                        self.objects.schedule_mood_scan(id, now + 1);
                    }
                }
                return true;
            }
            let fear = man.fear(now);
            if moving { man.cover = 0.; }
            else if fear > 0.5 && (id.0 + now).is_multiple_of(6) {
                let slot = self.objects.get(&id).and_then(|object| object.armament.selected_slot());
                if let Some(o) = self.objects.get_mut(&id) {
                    o.display.appearance.prone_timer = o.display.appearance.prone_timer.max(0.5 + 1.2 * fear);
                    // Even a man who dares not look up lets fly now and then.
                    let quiet = |slot: u8| o.armament.slot(slot).map_or(0, |w| now.saturating_sub(w.last_fire_frame)) > 120;
                    if let Some(slot) = slot.filter(|slot| fear > 0.85 && !quiet(*slot)) {
                        o.hold_fire(slot, now + 14 + (20. * noise(id.0 ^ now, 63)) as u32);
                    }
                }
            }
            man.dread.is_some() || man.order.is_some() || man.cover > 0. || fear > 0.03 || now < man.next
        });
        self.logistics.field_operations.fieldcraft.men = men;
    }

    /// Out of the fire first, whatever else he was doing. True when he runs.
    fn step_out(&mut self, id: ObjectId) -> bool {
        let Some(o) = self.objects.get(&id).filter(|o| Self::fends(o) && Self::minds_peril(o)) else { return false };
        let Some(to) = self.way_out(o).or_else(|| self.flight(id)) else { return false };
        let Some(o) = self.objects.get(&id) else { return false };
        let target = o.targeting.target;
        let order = Order::interrupted(o.unit_ai_runtime.attack_move_goal(), target, o.get_position());
        if !self.unit_command_script_move_to(id, to) { return false; }
        let now = self.timing.frame;
        let owner = self.objects.get(&id).and_then(|o| o.owner_player_id).unwrap_or_default();
        let man = self.logistics.field_operations.fieldcraft.men.entry(id).or_default();
        man.order.get_or_insert(order);
        // A child victim may have moved away while we ran. Let the ordinary
        // contact scan pick up nearby enemies instead of chasing it across the fire.
        let prey = if matches!(man.order, Some(Order::March(_))) { None } else { target };
        (man.post, man.prey, man.set, man.contact, man.cover) = (Some(to), prey, now, now, 0.);
        *self.logistics.field_operations.fieldcraft.crowd.entry(patch(owner, to.xz())).or_default() += 1;
        true
    }

    /// True when it cost a route.
    fn decide(&mut self, id: ObjectId, effects: &mut ScriptPresentationEffects<'_>) -> generals_sim::GameLogicResult<bool> {
        let now = self.timing.frame;
        let Some(o) = self.objects.get(&id).filter(|o| Self::fends(o) && o.can_move() && o.can_attack()) else { return Ok(false) };
        let owner = o.owner_player_id.unwrap_or_default();
        let man = self.logistics.field_operations.fieldcraft.men.get(&id).copied().unwrap_or_default();
        if man.post.is_some() { return Ok(false); }
        let at = o.get_position();
        let Some(range) = o.armament.selected_slot().and_then(|s| o.armament.slot(s)).map(|w| w.range).filter(|r| *r > 40.) else { return Ok(false) };
        let state = o.ai_state();
        let goal = o.unit_ai_runtime.attack_move_goal();
        let marching = goal.is_some();
        // A placed rank already has a defended post. It can engage
        // nearby targets without abandoning that post to flank them.
        if !marching && self.logistics.field_operations.fieldcraft.room.in_rank(o) { return Ok(false); }
        let busy = o.targeting.target.is_some();
        // An attack whose victim is gone counts as standing about.
        if !(marching || busy || matches!(state, AIState::Idle | AIState::Attacking)) || o.status.using_ability { return Ok(false); }
        let near = self.logistics.field_operations.fieldcraft.contacts.nearest(owner, at.xz(), range * 2.4 + 30.);
        let Some((_, foe, far)) = near else {
            // Quiet again: back to the order he had.
            if busy || man.order.is_none() || now < man.contact + CALM + id.0 % 40 { return Ok(false); }
            // Not while the place he left still burns.
            if let Some(Order::Hold(to)) = man.order && self.peril(to.xz()) > 0.04 { return Ok(false); }
            self.logistics.field_operations.fieldcraft.men.remove(&id);
            return match man.order {
                Some(Order::March(to)) => self.unit_command_script_attack_move_to_with_effects(id, to, effects),
                Some(Order::Attack(target)) if self.objects.get(&target).is_some_and(Object::is_alive) => Ok(self.unit_command_attack_soft(id, target)),
                Some(Order::Hold(to)) if to.xz().distance(at.xz()) > 9. => Ok(self.unit_command_script_move_to(id, to)),
                _ => Ok(false),
            };
        };
        let told = o.targeting.target.filter(|t| self.objects.get(t).is_some_and(|t| t.is_kind_of(KindOf::Structure)
            || o.orders.last_command_source == super::host_command_button_hunt::HUNT_CMD_FROM_PLAYER));
        let fear = man.fear(now);
        let engaged = busy && far <= range;
        let crowded = self.logistics.field_operations.fieldcraft.at(owner, at.xz()) > 1.;
        // Two in one place: one of them looks for his own.
        let yields = crowded && noise(id.0 ^ (now / THINKS), 65) < 0.4;
        if let Some(m) = self.logistics.field_operations.fieldcraft.men.get_mut(&id) { m.contact = now; }
        // Shooting from a decent spot is reason enough to stay.
        if engaged && !yields && now < man.next && !(fear > 0.45 && man.cover < 0.2 && now + 60 > man.next) { return Ok(false); }
        if engaged && !crowded && man.cover > 0.25 && !marching { return Ok(false); }
        // An open flank is worth a run. Otherwise half of them keep the enemy busy.
        if engaged && !crowded && noise(id.0 ^ (now / THINKS), 64) < 0.5 { return Ok(false); }
        let attacking = marching || matches!(man.order, Some(Order::March(_)));
        let found = self.find_post(id, owner, at, foe, far, range, fear, attacking, engaged);
        let prey = self.objects.get(&id).and_then(|o| o.targeting.target);
        let man = self.logistics.field_operations.fieldcraft.men.entry(id).or_default();
        man.contact = now;
        let Some((post, cover)) = found else {
            man.next = now + 45;
            return Ok(false);
        };
        man.cover = cover;
        man.front = (foe - post).xz().normalize_or_zero();
        man.next = now + 110 + (130. * noise(id.0 ^ now, 62)) as u32;
        if post.xz().distance(at.xz()) < 6. { return Ok(false); }
        let order = Some(man.order.unwrap_or_else(|| Order::interrupted(goal, told, at)));
        if !self.unit_command_script_move_to(id, post) { return Ok(false); }
        let man = self.logistics.field_operations.fieldcraft.men.entry(id).or_default();
        (man.post, man.order, man.prey, man.set) = (Some(post), order, prey.filter(|_| engaged), now);
        *self.logistics.field_operations.fieldcraft.crowd.entry(patch(owner, post.xz())).or_default() += 1;
        Ok(true)
    }

    #[allow(clippy::too_many_arguments)]
    fn find_post(&self, id: ObjectId, owner: u32, at: Vec3, foe: Vec3, far: f32, range: f32, fear: f32, attacking: bool, engaged: bool) -> Option<(Vec3, f32)> {
        let me = at.xz();
        let e = foe.xz();
        let out = (me - e).try_normalize().unwrap_or(Vec2::X);
        let ground = |p: Vec2| self.terrain_ground_height_at(Vec3::new(p.x, at.y, p.y)).unwrap_or(at.y);
        let shields: Vec<Shield> = self.partition_manager.ids_in_radius(me.x, me.y, 75.).into_iter().filter_map(|raw| {
            let o = self.objects.get(&ObjectId(raw))?;
            let radius = o.geometry_info().bounding_circle_radius();
            let worth = if o.is_kind_of(KindOf::Structure) { 0.85 }
                else if o.is_kind_of(KindOf::Vehicle) && o.movement.velocity.length_squared() < 1. { 0.7 }
                else if o.is_kind_of(KindOf::Shrubbery) { 0.4 } else { return None };
            (o.transit.contained_by.is_none() && radius < 60.).then(|| Shield { at: o.get_position().xz(), radius: radius.max(2.), worth })
        }).collect();
        let shielded = |p: Vec2| {
            let to = (e - p).normalize_or_zero();
            let mut best = 0f32;
            for s in &shields {
                let d = s.at - p;
                let hit = d.dot(to) > 0. && d.length() < s.radius + 9. && d.perp_dot(to).abs() < s.radius + 1.5;
                if hit { best = best.max(s.worth); }
            }
            best.max(((ground(p + to * 9.) - ground(p)) * 0.2).clamp(0., 0.6)).max(0.4 * self.grass_at(p))
        };
        // Attackers close in with every bound. Defenders use the reach they have.
        let mut spots: Vec<(Vec2, f32)> = Vec::with_capacity(96);
        let rings: [f32; 3] = if engaged && attacking { let r = (far / range).min(0.95); [r - 0.08, r - 0.18, r - 0.3].map(|r| r.max(0.4)) }
            else if engaged { let r = (far / range).clamp(0.5, 0.95); [r, r + 0.06, r - 0.1].map(|r| r.min(0.95)) }
            else if attacking { [0.88, 0.76, 0.64] } else { [0.92, 0.82, 0.72] };
        for (rank, r) in rings.into_iter().enumerate() {
            let r = r * range;
            let step = ROOM / r;
            let wide = (1.5 / step) as i32;
            for k in -wide..=wide {
                spots.push((e + Vec2::from_angle((k as f32 + 0.5 * (rank % 2) as f32) * step).rotate(out) * r, 5. * rank as f32));
            }
        }
        if fear > 0.8 {
            for k in -3..=3 { spots.push((me + Vec2::from_angle(k as f32 * 0.35).rotate(out) * 32., 0.)); }
        }
        for s in &shields {
            let away = (s.at - e).normalize_or_zero();
            for side in [-1., 0., 1.] {
                let p = s.at + away * (s.radius + 5.) + away.perp() * side * (s.radius * 0.8).min(16.);
                let d = p.distance(e);
                if d < range * 0.95 && d > range * 0.3 { spots.push((p, 0.)); }
            }
        }
        let most = if engaged { 55. } else { range * 2. + 60. };
        let mut ranked: Vec<(f32, Vec2, f32)> = spots.into_iter().filter_map(|(p, cost)| {
            let walk = p.distance(me);
            if walk > most { return None; }
            let mut crowd = self.logistics.field_operations.fieldcraft.at(owner, p);
            if patch(owner, p) == patch(owner, me) { crowd -= 1.; }
            // Nobody shoots through the back of a friend.
            let to = (e - p).normalize_or_zero();
            let blocked = self.logistics.field_operations.fieldcraft.at(owner, p + to * ROOM) + 0.6 * self.logistics.field_operations.fieldcraft.at(owner, p + to * ROOM * 2.);
            let cover = shielded(p);
            let high = ((ground(p) - foe.y) * 0.05).clamp(-0.4, 0.8);
            Some((cost + walk * 0.8 + 60. * crowd.max(0.) + 13. * blocked.min(3.) - cover * (38. + 60. * fear) - 14. * high + 200. * self.peril(p).min(2.)
                + 9. * noise(id.0 ^ (p.x as i32 as u32), p.y as i32 as u32), p, cover))
        }).collect();
        ranked.sort_by(|a, b| a.0.total_cmp(&b.0));
        let grid = &self.pathfinding_system.grid;
        let surfaces = self.objects.get(&id).map(|o| o.motion.locomotor.locomotor_surfaces).filter(|s| *s != 0).unwrap_or(generals_sim::pathfinding::SURFACE_GROUND);
        ranked.into_iter().take(10).find_map(|(_, p, cover)| {
            let to = Vec3::new(p.x, ground(p), p.y);
            let cell = grid.world_to_grid(to);
            (grid.is_valid_pos(cell) && grid.cell_passable_for(cell, surfaces, false)).then_some((to, cover))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{Team, ThingTemplate};
    use generals_sim::world_rules::MotionRules;

    // The 640-unit map is centered at the origin. Keep the complete route
    // inside its player-command margin, including both detour destinations.
    const START: Vec3 = Vec3::new(-120., 0., 0.);
    const GOAL: Vec3 = Vec3::new(220., 0., 0.);

    fn rifle_world() -> GameLogic {
        use crate::game_logic::Player;
        use game_engine::common::game_common::Relationship;

        let mut world = GameLogic::new();
        world.rules.motion_rules = MotionRules::Enhanced;
        world.override_world_size(640., 640.);
        for (id, side, name) in [(0, Team::USA, "owner"), (1, Team::GLA, "enemy")] {
            let mut player = Player::new(id, side, name, id == 0);
            player.set_map_relationship(1 - id, Relationship::Enemies);
            world.add_player(player);
        }
        let mut rifle = generals_sim::weapon::WeaponDefinition::new("FieldRifle".into());
        rifle.primary_damage = 10.;
        rifle.attack_range = 120.;
        rifle.projectile_name = "NONE".into();
        world.admit_receiving_weapon_snapshot(vec![(rifle.name.clone(), rifle)]).unwrap();
        world.admit_object_ini_sources([("Rifle.ini".into(), r#"
Object FieldRifleman
 KindOf = INFANTRY SELECTABLE CAN_ATTACK
 WeaponSet
  Conditions = None
  Weapon = PRIMARY FieldRifle
 End
 Body = ActiveBody Body
  MaxHealth = 100
  InitialHealth = 100
 End
 Behavior = AIUpdateInterface AI
 End
End
"#.into())]).unwrap();
        world
    }

    #[test]
    fn escaping_fire_or_gas_resumes_parent_attack_move_after_reload() {
        use crate::save_load::{SnapshotBuilder, snapshot::decode_bincode_world_snapshot};
        use generals_sim::environment::landscape::Deposit;

        for (danger, engaged) in [(Deposit::Gas, false), (Deposit::Heat, true)] {
            let mut world = rifle_world();
            let id = world.create_object_for_player("FieldRifleman", 0, START).unwrap();
            world.timing.frame = 30;
            assert!(world.unit_command_attack_move_to(id, GOAL).unwrap());
            let victim_position = START + Vec3::X * 80.;
            if engaged {
                let victim = world.create_object_for_player("FieldRifleman", 1, victim_position).unwrap();
                assert_eq!(world.attack_state_enter(id, victim), crate::game_logic::AttackMachineResult::Continue);
                assert_eq!(world.objects[&id].targeting.target, Some(victim));
            }
            // An idle child can have no current route. A firing child can have
            // an approach route of its own. Neither owns the strategic goal.
            world.objects.get_mut(&id).unwrap().motion.navigation.requested_destination = engaged.then_some(victim_position);
            world.battle.environment.landscape.ground.deposit(START.xz(), danger, 1.);
            assert_eq!(world.objects[&id].unit_ai_runtime.attack_move_goal(), Some(GOAL));
            assert!(world.step_out(id));
            assert_eq!(world.logistics.field_operations.fieldcraft.men[&id].order, Some(Order::March(GOAL)));
            let post = world.logistics.field_operations.fieldcraft.men[&id].post.unwrap();
            assert!(world.peril(post.xz()) < 0.08);
            assert_eq!(world.objects[&id].ai_state(), AIState::Moving);

            let builder = SnapshotBuilder::new();
            let snapshot = builder.create_world_snapshot(&world).unwrap();
            let bytes = generals_save::codec::encode(&snapshot).unwrap();
            let decoded = decode_bincode_world_snapshot(&bytes).unwrap();
            let mut restored = rifle_world();
            builder.restore_from_snapshot(&decoded, &mut restored).unwrap();
            assert_eq!(restored.logistics.field_operations.fieldcraft.men[&id].order, Some(Order::March(GOAL)));

            // Complete the temporary move. Even a surviving child victim must
            // not force a chase when there is no longer a nearby contact.
            restored.set_fixture_object_position(id, post);
            assert!(restored.enter_base_ai_idle_owned(id, &mut Default::default()).unwrap());
            restored.keep_posts();
            assert_eq!(restored.objects[&id].targeting.target, None);
            restored.timing.frame += CALM + 40;
            assert!(restored.decide(id, &mut Default::default()).unwrap());
            assert_eq!(restored.objects[&id].unit_ai_runtime.attack_move_goal(), Some(GOAL));
            assert!(!restored.logistics.field_operations.fieldcraft.men.contains_key(&id));
        }
    }

    #[test]
    fn taking_cover_remembers_the_attack_move_goal_instead_of_the_current_path() {
        let mut world = rifle_world();
        let id = world.create_object_for_player("FieldRifleman", 0, START).unwrap();
        let contact = START + Vec3::X * 200.;
        let enemy = world.create_object_for_player("FieldRifleman", 1, contact).unwrap();
        assert!(world.unit_command_attack_move_to(id, GOAL).unwrap());
        world.objects.get_mut(&id).unwrap().motion.navigation.requested_destination = Some(contact);
        assert_eq!(world.objects[&id].unit_ai_runtime.attack_move_goal(), Some(GOAL));
        world.logistics.field_operations.fieldcraft.contacts = vec![(0, enemy, contact)].into();
        assert!(world.decide(id, &mut Default::default()).unwrap());
        assert_eq!(world.logistics.field_operations.fieldcraft.men[&id].order, Some(Order::March(GOAL)));
        assert!(world.logistics.field_operations.fieldcraft.dashing(id));
    }

    /// Men arriving in a clump each find a place of their own within reach.
    fn spread(count: u32) -> Vec<Vec2> {
        let mut world = GameLogic::new();
        world.rules.motion_rules = MotionRules::Enhanced;
        world.pathfinding_system.grid = crate::game_logic::PathfindingGrid::new(640., 640., 10.);
        let (start, foe) = (Vec3::new(200., 0., 400.), Vec3::new(420., 0., 400.));
        (1..=count).map(|i| {
            let id = ObjectId(i);
            let mut template = ThingTemplate::new("Rifleman");
            template.add_kind_of(KindOf::Infantry);
            let mut man = Object::new(template, id, Team::USA);
            man.set_position(start);
            world.objects.insert(id, man);
            let (post, _) = world.find_post(id, 1, start, foe, 220., 100., 0., true, false).expect("a post");
            *world.logistics.field_operations.fieldcraft.crowd.entry(patch(1, post.xz())).or_default() += 1;
            assert!(post.distance(foe) < 100., "{post}");
            post.xz()
        }).collect()
    }

    #[test]
    fn nearest_contact_keeps_owner_range_and_id_priority_on_ties() {
        let roster: PositionIndex = vec![
            (1, ObjectId(3), Vec3::X),
            (2, ObjectId(1), Vec3::ZERO),
            (1, ObjectId(2), -Vec3::X),
        ].into();
        assert_eq!(roster.nearest(1, Vec2::ZERO, 2.).unwrap().0, ObjectId(2));
        assert!(roster.nearest(1, Vec2::ZERO, 1.).is_none());
        assert!(roster.nearest(3, Vec2::ZERO, 100.).is_none());
        assert_eq!(roster.nearest(2, Vec2::ZERO, 1.).unwrap().0, ObjectId(1));
    }

    #[test]
    fn five_or_sixty_men_each_take_their_own_ground() {
        for count in [5, 60] {
            let posts = spread(count);
            let mut patches: Vec<_> = posts.iter().map(|p| patch(1, *p)).collect();
            patches.sort_unstable();
            patches.dedup();
            assert!(patches.len() * 10 >= posts.len() * 6, "{count}: {} patches", patches.len());
        }
    }
}
