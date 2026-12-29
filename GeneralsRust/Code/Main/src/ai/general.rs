//! The computer player's general: where the free army goes, and when it comes back.
//!
//! He plays with what a person in his seat would know. Enemies count once they
//! have been seen, and stay on his map until the place is looked at again. A
//! scout goes out while the map is blank. The army leaves when it is a match
//! for what guards the target, stays together on the way, falls back from a
//! fight it is losing, and turns to whoever attacks the base.
//!
//! The map scripts choose which teams to raise. A completed team can still
//! have an active mission. Its units become available once that order ends.
use super::*;
use glam::Vec2;
use std::collections::{BTreeMap, BTreeSet};

const REVIEW: u32 = 30;
/// Newest units that hold the base when the army leaves.
const HOME_GUARD: usize = 4;
/// So many are waiting that they leave whatever the odds.
const RESTLESS: usize = 36;
/// A moving enemy is somewhere else by then.
const STALE: u32 = 40 * 30;
/// Who takes part in a fight around a point.
pub(super) const FIGHT: f32 = 300.;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
struct Sighting { at: Vec3, seen: u32, power: f32, value: f32, stands: bool, #[serde(default)] arm: usize }

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
enum Plan {
    #[default]
    Gather,
    /// Towards an enemy building, or to where one ought to be.
    March { to: Vec3, target: Option<ObjectId>, since: u32 },
    FallBack { since: u32 },
}

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct General {
    sightings: BTreeMap<ObjectId, Sighting>,
    force: BTreeSet<ObjectId>,
    /// Ahead of the others, waiting for them.
    halted: BTreeSet<ObjectId>,
    /// Already sent to the assembly area.
    posted: BTreeSet<ObjectId>,
    plan: Plan,
    marches: u32,
    scout: Option<(ObjectId, Vec3)>,
    /// When he set out for this place. Some places cannot be reached.
    #[serde(default)]
    scout_since: u32,
    next_scout: u32,
    spot: u32,
    next_strike: u32,
    /// The supplies near the base are running out: a new center comes first.
    pub(super) wants_supplies: bool,
    /// The most he has seen of the enemy's army at one time, slowly forgotten.
    #[serde(default)]
    feared: f32,
    /// The other army is clearly the stronger one, as far as he has seen it.
    #[serde(default)]
    outgunned: bool,
    /// Piles that are no use to him until that frame: the enemy stands there,
    /// or there is no place for a center beside them.
    #[serde(default)]
    pub(super) left_alone: BTreeMap<ObjectId, u32>,
    /// New teams wait until that center is paid for.
    #[serde(default)]
    pub(super) saves: bool,
    /// What kind of war he wants to fight.
    #[serde(default)]
    pub(super) strategy: super::strategy::Strategy,
    /// Out for a crate, and not to be counted on until then.
    #[serde(default)]
    pub(super) party: super::drop_party::DropParty,
    /// Where those who comb the map for the last buildings go next.
    #[serde(default)]
    combed: u32,
}

/// How well he plays. None of it is money or sight he should not have.
pub(super) struct Skill { first_wave: usize, last_wave: usize, pub(super) nerve: f32, pub(super) odds: f32, wing: usize, pub(super) scouts: bool }

fn skill(difficulty: AIDifficulty) -> Skill {
    match difficulty {
        AIDifficulty::Hard => Skill { first_wave: 8, last_wave: 20, nerve: 1.7, odds: 1.2, wing: 3, scouts: true },
        AIDifficulty::Medium => Skill { first_wave: 10, last_wave: 16, nerve: 2.6, odds: 0.8, wing: 3, scouts: true },
        AIDifficulty::Easy => Skill { first_wave: 12, last_wave: 12, nerve: f32::INFINITY, odds: 0., wing: 4, scouts: false },
    }
}

/// Somebody who can fight, as the general counts him.
#[derive(Clone, Copy)]
pub(super) struct Fighter {
    pub(super) id: ObjectId, pub(super) at: Vec3, pub(super) power: f32, pub(super) speed: f32, cost: u32,
    pub(super) idle: bool, pub(super) fighting: bool, pub(super) free: bool, pub(super) flies: bool, armed: bool,
}

/// Muster orders the army by ID. Filtering out detachments preserves that order.
pub(super) fn fighter(army: &[Fighter], id: ObjectId) -> Option<&Fighter> {
    army.binary_search_by_key(&id, |f| f.id).ok().map(|i| &army[i])
}

impl Fighter {
    pub(super) fn can_depart(&self) -> bool { self.free && !self.flies }
}

/// A work order can reserve just one unit. A forming squad and its pending
/// creation script reserve the current members of that team instance.
struct ArmyCommitments {
    units: HashSet<ObjectId>,
    teams: HashSet<u32>,
}

impl ArmyCommitments {
    fn includes(&self, unit: &Object) -> bool {
        self.units.contains(&unit.id)
            || unit
                .identity.team_instance_id
                .is_some_and(|id| self.teams.contains(&id))
    }
}

/// Attack-move and Hunt keep reporting their travel order while a child
/// fights. An idle child still belongs to that order, so readiness uses ai_state.
fn is_fighting(o: &Object) -> bool {
    matches!(o.unit_ai_runtime.current_leaf_state(), AIState::Attacking | AIState::AttackingGround)
}

/// Check the retained order, since a Hunt or Guard can have an idle child.
/// Attack-move temporarily gives control to the AI while it fires. Both
/// command sources survive a save, unlike the temporary script group.
fn has_script_order(o: &Object) -> bool {
    use crate::game_logic::{HUNT_CMD_FROM_AI, HUNT_CMD_FROM_SCRIPT};
    let root = o.retained_ai_root_state();
    root != AIState::Idle
        && (o.orders.last_command_source == HUNT_CMD_FROM_SCRIPT
            || (root == AIState::AttackMoving
                && o.orders.last_command_source == HUNT_CMD_FROM_AI
                && o.orders.attack_move_command_src == Some(HUNT_CMD_FROM_SCRIPT)))
}

/// Recruitment and orders to the existing army use the same availability check.
fn can_take_orders(o: &Object) -> bool {
    !o.orders.forbid_player_commands && !has_script_order(o) && o.can_move() && !o.is_contained()
        && (o.is_kind_of(KindOf::Aircraft)
            || ((o.is_kind_of(KindOf::Infantry) || o.is_kind_of(KindOf::Vehicle))
                && !o.is_parachuting() && !o.is_rappelling() && !o.is_significantly_above_terrain()))
}

/// What he is worth in a fight: his price, by how much of him is left.
fn power(o: &Object) -> f32 {
    if !(o.can_attack() || o.armament.weapon.is_some()) || !o.is_alive() { return 0.; }
    let price = o.thing().template.construction.build_cost.supplies.clamp(150, 3_000) as f32;
    price * (0.25 + 0.75 * (o.active_body_ledger.health.current / o.active_body_ledger.health.maximum.max(1.)).clamp(0., 1.))
}

/// What supplies are worth as a target.
const SUPPLIES: f32 = 1.7;

/// What it hurts to lose a building.
fn value(o: &Object) -> f32 {
    let is = |kinds: &[KindOf]| kinds.iter().any(|&k| o.is_kind_of(k));
    if is(&[KindOf::FSSuperweapon]) { 2.2 }
    else if is(&[KindOf::SupplyCenter, KindOf::FSSupplyCenter, KindOf::FSBlackMarket, KindOf::FSInternetCenter, KindOf::FSSupplyDropzone]) { SUPPLIES }
    else if is(&[KindOf::CommandCenter, KindOf::FSBarracks, KindOf::FSWarFactory, KindOf::FSAirfield]) { 1.4 }
    else if is(&[KindOf::PowerPlant, KindOf::FSPower]) { 1.2 }
    else if is(&[KindOf::FSBaseDefense]) { 0.5 }
    else { 0.9 }
}

pub(super) fn flat(a: Vec3, b: Vec3) -> f32 { Vec2::new(a.x - b.x, a.z - b.z).length() }

impl General {
    /// Remembered sightings may outlive the object. Check the data used by
    /// targeting and the strategy table without consulting hidden enemies.
    pub(crate) fn valid_continuation(&self) -> bool {
        let strength = |v: f32| v.is_finite() && v >= 0.;
        strength(self.feared) && self.strategy.seen.iter().copied().all(strength)
            && self.sightings.values().all(|s| s.arm < super::strategy::ARMS
                && s.at.is_finite() && strength(s.power) && strength(s.value))
            && self.scout.is_none_or(|(id, to)| to.is_finite() && !self.party.has(id))
            && !matches!(self.plan, Plan::March { to, .. } if !to.is_finite())
            && self.party.valid(&self.force)
    }

    #[cfg(test)]
    pub(super) fn force(&self) -> &BTreeSet<ObjectId> { &self.force }

    #[cfg(test)]
    pub(super) fn falls_back(&self) -> bool { matches!(self.plan, Plan::FallBack { .. }) }

    pub(super) fn marches_on(&self, id: ObjectId) -> bool { self.force.contains(&id) }

    pub(super) fn scouts(&self, id: ObjectId) -> bool { self.scout.is_some_and(|s| s.0 == id) }

    /// Release stale claims before defense or an early return for lack of
    /// enemies. Scripted teams may recruit a scout between reviews.
    fn refresh_assignments(&mut self, army: &[Fighter], now: u32) {
        let available = |id: &ObjectId| fighter(army, *id).is_some_and(Fighter::can_depart);
        self.force.retain(available);
        self.halted.retain(|id| self.force.contains(id));
        if self.scout.is_some_and(|(id, _)| !available(&id)) {
            self.scout = None;
            self.next_scout = now + 75 * 30;
        }
        self.posted.retain(|id| {
            available(id) && !self.force.contains(id) && self.scout.is_none_or(|s| s.0 != *id)
        });
    }

    /// Somebody else commands him now.
    pub(super) fn release(&mut self, id: ObjectId) {
        self.force.remove(&id);
        self.halted.remove(&id);
        self.posted.remove(&id);
    }

    pub(super) fn threat(&self, at: Vec3, reach: f32, now: u32) -> f32 {
        self.sightings.values().filter(|s| (s.stands || now < s.seen + STALE) && flat(s.at, at) < reach).map(|s| s.power).sum()
    }

    /// With the enemy at the gates and little money, whatever neither fights nor
    /// earns nor feeds those that do has to wait.
    pub(super) fn can_wait(&self, template: &crate::game_logic::ThingTemplate, cash: u32) -> bool {
        self.outgunned && cash < template.construction.build_cost.supplies + 2_500
            && ![KindOf::CommandCenter, KindOf::SupplyCenter, KindOf::FSSupplyCenter, KindOf::PowerPlant, KindOf::FSPower,
                KindOf::FSBarracks, KindOf::FSWarFactory, KindOf::FSBaseDefense].iter().any(|&kind| template.is_kind_of(kind))
    }

    /// Where armed enemies stand, as far as he knows.
    pub(super) fn threats(&self, now: u32) -> impl Iterator<Item = Vec3> + '_ {
        self.sightings.values().filter(move |s| s.power > 0. && (s.stands || now < s.seen + STALE)).map(|s| s.at)
    }

    /// Armed enemies are at our supplies right now.
    pub(super) fn under_attack(&self, now: u32, centers: &[(Vec3, String)]) -> bool {
        self.sightings.values().any(|s| s.power > 0. && !s.stands && now < s.seen + 10 * 30
            && centers.iter().any(|c| flat(c.0, s.at) < 500.))
    }

    /// One line for the match lab.
    pub(super) fn summary(&self, now: u32) -> String {
        let plan = match self.plan {
            Plan::Gather => "gathers".to_owned(),
            Plan::March { to, target, since } => format!("marches to {:.0},{:.0} ({}) since {}s", to.x, to.z, target.map_or("unseen".into(), |id| id.0.to_string()), (now - since) / 30),
            Plan::FallBack { since } => format!("falls back since {}s", (now - since) / 30),
        };
        format!("general: {:?} against {:.0?}, {plan}, march {}, force {}, halted {}, knows {} buildings and {} units, scout {:?}, spot {}",
            self.strategy.style, self.strategy.seen, self.marches, self.force.len(), self.halted.len(), self.sightings.values().filter(|s| s.stands).count(),
            self.sightings.values().filter(|s| !s.stands).count(), self.scout.map(|s| s.0.0), self.spot)
    }

    /// Fresh enemies around a point, and where the strongest of them is.
    pub(super) fn in_sight(&self, at: Vec3, reach: f32, now: u32) -> (f32, Option<Vec3>) {
        let mut total = 0_f64;
        let mut strongest: Option<&Sighting> = None;
        for sighting in self.sightings.values() {
            if sighting.seen != now || sighting.power <= 0. || flat(sighting.at, at) >= reach { continue; }
            total += f64::from(sighting.power);
            // Sightings are in ID order, so the first wins ties.
            if strongest.is_none_or(|best| sighting.power > best.power) {
                strongest = Some(sighting);
            }
        }
        (total as f32, strongest.map(|s| s.at))
    }
}

impl AIPlayer {
    /// AIPlayer::checkReadyTeams releases the queue entry before Team::updateState
    /// issues the first scripted order. Take one roster snapshot for both
    /// reassignment and field orders, including reviews in that interval.
    fn army_commitments(&self) -> ArmyCommitments {
        let mut teams: HashSet<_> = self
            .team_queue
            .iter()
            .chain(&self.team_ready_queue)
            .filter_map(|team| team.team_id)
            .collect();
        crate::read_factory_without_flushing(&self.team_factory, |factory| {
            for team in factory.instances().values() {
                let team = crate::read_or_recover(team);
                if team.get_controlling_player_id() == Some(self.player_id)
                    && team.has_pending_create_script()
                {
                    teams.insert(team.get_id());
                }
            }
        });
        ArmyCommitments {
            units: self.queued_unit_ids(),
            teams,
        }
    }

    pub(super) fn lead_free_army(&mut self, world: &mut GameLogic) {
        // Players take turns, so their reviews never land on the same frame.
        if world.timing.frame % REVIEW != self.player_id * 7 % REVIEW { return; }
        let committed = self.army_commitments();
        self.take_command(world, &committed);
        let mut army = self.muster(world, &committed);
        let homes = self.look_around(world);
        let mut skill = skill(self.difficulty);
        if world.rules.motion_rules.enhanced() {
            let mut arms = [0.; super::strategy::ARMS];
            for s in self.general.sightings.values().filter(|s| !s.stands) { arms[s.arm] += s.power; }
            self.general.strategy.remember(arms);
            let can_fly = self.can_fly(world);
            self.general.strategy.think(world, can_fly);
            let style = self.general.strategy.style;
            let sized = |men: usize| (men as f32 * style.wave()).round() as usize;
            (skill.first_wave, skill.last_wave) = (sized(skill.first_wave), sized(skill.last_wave));
            skill.odds *= style.caution();
        }
        let seen: f32 = self.general.sightings.values().filter(|s| !s.stands).map(|s| s.power).sum();
        self.general.feared = (self.general.feared * 0.996).max(seen);
        let ours: f32 = army.iter().map(|f| f.power).sum();
        self.general.outgunned = world.rules.motion_rules.enhanced() && self.general.feared > 1.2 * ours + 1_000.;
        self.general.refresh_assignments(&army, world.timing.frame);
        // Enemy selection is a live query, not a saved pointer. A restored
        // army must be able to resume even on maps without supply scripts.
        if !self.enemy_player_id.is_some_and(|enemy| self.may_keep_enemy(world, enemy)) {
            self.update_enemy_assessment(world, 0.);
        }
        self.recall_finished_party(world, &mut army);
        if self.enemy_player_id.is_none() { return; }
        // Reserve defenders before assigning fresh scouts, crate escorts or waves.
        // The muster still describes the start of this review after an order.
        self.defend(world, &mut army, &homes);
        self.contest_drop(world, &mut army, &skill);
        if skill.scouts { self.send_scout(world, &army); }
        self.advance(world, &army, &skill);
        self.comb_the_map(world, &army);
        self.fly(world, &army, &skill);
    }

    /// Men of finished scripted teams join the free army.
    fn take_command(&mut self, world: &mut GameLogic, committed: &ArmyCommitments) {
        let mut recruits: Vec<_> = world.host_objects().registered()
            .filter(|(_, o)| world.object_owned_by_player(o, self.player_id) && can_take_orders(o)
                && !o.is_kind_of(KindOf::Projectile) && (o.can_attack() || o.armament.weapon.is_some())
                && !Self::has_other_duties(|kind| o.is_kind_of(kind)) && !Self::source_is_default_team(world, o)
                && !committed.includes(o))
            .map(|(&id, o)| (id, is_fighting(o))).collect();
        if recruits.is_empty() { return; }
        recruits.sort_unstable();
        let team = world.host_default_team_id(self.player_id);
        let name = world.default_host_team_instance_name(Some(self.player_id), self.team);
        for (id, fighting) in recruits {
            self.assign_host_unit_to_team(world, id, team, &name);
            if !fighting { let _ = world.unit_command_stop(id); }
        }
    }

    /// Everybody of ours who fights, oldest first.
    fn muster(&self, world: &GameLogic, committed: &ArmyCommitments) -> Vec<Fighter> {
        let mut army: Vec<_> = world.host_objects().registered()
            .filter(|(_, o)| world.object_owned_by_player(o, self.player_id) && o.is_alive() && o.is_mobile()
                && !o.is_contained() && !o.is_kind_of(KindOf::Projectile) && (o.can_attack() || o.armament.weapon.is_some())
                && !Self::has_other_duties(|kind| o.is_kind_of(kind)))
            .map(|(&id, o)| Fighter {
                id, at: o.get_position(), power: power(o), speed: o.effective_max_speed(),
                cost: o.thing().template.construction.build_cost.supplies,
                idle: o.ai_state() == AIState::Idle,
                fighting: is_fighting(o),
                free: !committed.includes(o) && Self::source_is_default_team(world, o) && can_take_orders(o),
                flies: o.is_kind_of(KindOf::Aircraft),
                armed: !o.is_out_of_ammo(),
            }).collect();
        army.sort_unstable_by_key(|f| f.id);
        army
    }

    /// Bring the map up to date. Returns where our own buildings stand.
    fn look_around(&mut self, world: &GameLogic) -> Vec<Vec3> {
        let now = world.timing.frame;
        let view = AiWorldView::new(world);
        let mut homes = Vec::new();
        for (&id, o) in world.host_objects().registered() {
            if !o.is_alive() || o.is_kind_of(KindOf::Projectile) || o.is_contained() { continue; }
            if world.object_owned_by_player(o, self.player_id) {
                if o.is_kind_of(KindOf::Structure) { homes.push(o.get_position()); }
                continue;
            }
            let stands = o.is_kind_of(KindOf::Structure);
            if !(stands || o.is_mobile()) || !self.host_object_is_enemy(&view, o) { continue; }
            if !view.can_see_enemy(self.player_id, o) { continue; }
            let at = o.get_position();
            self.general.sightings.insert(id, Sighting { at, seen: now, power: power(o), value: if stands { value(o) } else { 0. }, stands,
                arm: super::strategy::arm(|kind| o.is_kind_of(kind)) });
        }
        let me = self.player_id;
        self.general.sightings.retain(|_, s| s.seen == now
            || ((s.stands || now < s.seen + STALE) && !world.is_build_location_shroud_clear(me, s.at)));
        homes
    }

    /// Where the army assembles: on the enemy's side of the base.
    pub(super) fn assembly_area(&self, world: &GameLogic) -> Vec3 {
        let enemy = self.enemy_player_id.map_or(Vec3::ZERO, |id| self.find_enemy_base_center(world, id));
        let way = Vec2::new(enemy.x - self.base_center.x, enemy.z - self.base_center.z).normalize_or_zero();
        let out = self.base_radius.clamp(120., 300.) + 60.;
        let at = self.base_center + Vec3::new(way.x, 0., way.y) * out;
        at.with_y(world.terrain_ground_height_at(at).unwrap_or(at.y))
    }

    /// The best thing to hit: worth much, guarded little, not too far.
    fn choose_target(&self, world: &GameLogic, from: Vec3, strength: f32) -> (Vec3, Option<ObjectId>) {
        let mut best: Option<(f32, ObjectId, Vec3)> = None;
        for (&id, s) in self.general.sightings.iter().filter(|(_, s)| s.stands) {
            let odds = (strength / (self.general.threat(s.at, FIGHT, world.timing.frame) + 800.)).clamp(0.05, 2.);
            // Not the same way twice.
            let whim = world.timing.logic_random.next_int(70, 140) as f32 / 100.
                * if s.value == SUPPLIES { self.general.strategy.style.hunts_supplies() } else { 1. };
            let score = s.value * odds * whim / (1. + flat(s.at, from) / 1_200.);
            if best.is_none_or(|b| score > b.0) { best = Some((score, id, s.at)); }
        }
        match best {
            Some((_, id, at)) => (at, Some(id)),
            // Everybody knows where the other side started.
            None => (self.enemy_player_id.map_or(Vec3::ZERO, |id| self.find_enemy_base_center(world, id)), None),
        }
    }

    pub(super) fn order_attack_move(&mut self, world: &mut GameLogic, units: &[ObjectId], to: Vec3) {
        if units.is_empty() { return; }
        let player = self.player_id;
        if let Err(error) = crate::command_executor::CommandExecutor::new(world, player).execute_attack_move(units, to, -1) {
            log::warn!("computer player {player} could not send its army: {error}");
        }
        self.activity_count = self.activity_count.saturating_add(1);
    }

    pub(super) fn rally_reserves(&mut self, world: &mut GameLogic, units: &[ObjectId], area: Vec3) {
        self.general.posted.extend(units.iter().copied());
        self.order_attack_move(world, units, area);
    }

    pub(super) fn order_move(&mut self, world: &mut GameLogic, units: &[ObjectId], to: Vec3) {
        if units.is_empty() { return; }
        let player = self.player_id;
        if let Err(error) = crate::command_executor::CommandExecutor::new(world, player).execute_move(units, to) {
            log::warn!("computer player {player} could not move its army: {error}");
        }
    }

    /// Send the nearest reserves. A lone raider should not pull the entire
    /// army back or draw another response every second while help is coming.
    fn defend(&mut self, world: &mut GameLogic, army: &mut [Fighter], homes: &[Vec3]) {
        let now = world.timing.frame;
        let Some(at) = self.general.sightings.values()
            .filter(|s| s.seen == now && s.power > 0. && !s.stands && homes.iter().any(|&home| flat(home, s.at) < 260.))
            .max_by(|a, b| a.power.total_cmp(&b.power))
            .map(|s| s.at) else { return };
        let threat = self.general.in_sight(at, FIGHT, now).0;
        let mut ready = 0.;
        let mut reserves = Vec::new();
        for (i, f) in army.iter_mut().enumerate() {
            if self.general.marches_on(f.id) || self.general.scouts(f.id)
                || self.general.party.has(f.id) || !f.can_depart()
            {
                continue;
            }
            let distance = flat(f.at, at);
            if f.idle || (!f.fighting && self.general.posted.contains(&f.id)) {
                reserves.push((distance, i));
            } else if (f.fighting && distance < FIGHT)
                || world.host_object(f.id).is_some_and(|o| {
                    o.ai_state() == AIState::AttackMoving
                        && o.motion.navigation.requested_destination.is_some_and(|goal| flat(goal, at) < FIGHT)
                })
            {
                ready += f.power;
                f.free = false;
            }
        }
        // Muster order breaks ties by object ID. Only the current review
        // needs these reservations; the next one observes the actual orders.
        reserves.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let mut ids = Vec::new();
        for (_, i) in reserves {
            if ready >= 1.5 * threat { break; }
            let f = &mut army[i];
            ready += f.power;
            f.free = false;
            self.general.posted.remove(&f.id);
            ids.push(f.id);
        }
        self.order_attack_move(world, &ids, at);
        // Too much for them alone, and the army is not yet in a fight: turn round.
        let away = matches!(self.general.plan, Plan::March { .. });
        let busy = army.iter().any(|f| f.fighting && self.general.force.contains(&f.id));
        if away && !busy && threat > 1.5 * ready + 500. {
            let force: Vec<_> = self.general.force.iter().copied().collect();
            for f in army.iter_mut().filter(|f| self.general.marches_on(f.id)) {
                f.free = false;
            }
            self.order_attack_move(world, &force, at);
            self.general.plan = Plan::FallBack { since: now };
        }
    }

    fn advance(&mut self, world: &mut GameLogic, army: &[Fighter], skill: &Skill) {
        let now = world.timing.frame;
        let area = self.assembly_area(world);
        let force: Vec<_> = army.iter().filter(|f| self.general.force.contains(&f.id)).copied().collect();
        let strength: f32 = force.iter().map(|f| f.power).sum();
        match self.general.plan {
            Plan::Gather => {
                // Whoever mills about at home counts, unless he is defending it.
                let at_home = |f: &Fighter| flat(f.at, area) < 350. || flat(f.at, self.base_center) < 400.;
                let waiting: Vec<_> = army.iter().filter(|f| f.can_depart()
                    && self.general.scout.is_none_or(|s| s.0 != f.id)
                    && (f.idle || (at_home(f) && !(f.fighting && self.general.in_sight(f.at, FIGHT, now).0 > 0.))))
                    .copied().collect();
                let mut wave = (skill.first_wave + 2 * self.general.marches as usize).min(skill.last_wave);
                // A beaten enemy is finished off with what is there.
                let ready: f32 = waiting.iter().map(|f| f.power).sum();
                if now > 10 * 60 * 30 && ready > 3. * self.general.feared + 1_500. { wave = wave.min(6); }
                let mut reserve = waiting.as_slice();
                if waiting.len() >= wave + HOME_GUARD {
                    // The oldest go first; the newest hold the base.
                    let (force, guard) = waiting.split_at(waiting.len() - HOME_GUARD);
                    let strength: f32 = force.iter().map(|f| f.power).sum();
                    let (to, target) = self.choose_target(world, area, strength);
                    let needed = self.general.threat(to, FIGHT, now).max(0.7 * self.general.feared);
                    if strength >= skill.odds * needed || waiting.len() >= RESTLESS {
                        self.general.force = force.iter().map(|f| f.id).collect();
                        self.general.marches += 1;
                        self.march(world, to, target);
                        reserve = guard;
                    }
                }
                // A departing wave must not first request paths back to base.
                let late: Vec<_> = reserve.iter()
                    .filter(|f| flat(f.at, area) > 200. && !self.general.posted.contains(&f.id))
                    .map(|f| f.id).take(12).collect();
                self.rally_reserves(world, &late, area);
            }
            Plan::March { to, target, since } => {
                if force.len() < 3 { return self.disband(); }
                // The place where most of them are, not somewhere in between.
                let left = |f: &Fighter| flat(f.at, to);
                let mut ways: Vec<_> = force.iter().map(left).collect();
                ways.sort_by(f32::total_cmp);
                let middle = ways[ways.len() / 2];
                // Those raised since then follow as soon as they are a full wave,
                // or a handful out there would keep a whole army at home.
                let since_raised: Vec<_> = army.iter().filter(|f| f.can_depart() && f.idle && !self.general.force.contains(&f.id)
                    && self.general.scout.is_none_or(|s| s.0 != f.id)
                    && (flat(f.at, area) < 350. || flat(f.at, self.base_center) < 400.)).map(|f| f.id).collect();
                if since_raised.len() >= skill.last_wave + HOME_GUARD {
                    let wave = &since_raised[..since_raised.len() - HOME_GUARD];
                    for id in wave { self.general.posted.remove(id); }
                    self.general.force.extend(wave.iter().copied());
                    self.general.marches += 1;
                    self.order_attack_move(world, wave, to);
                    return;
                }
                let front = force.iter().filter(|f| f.fighting).min_by(|a, b| left(a).total_cmp(&left(b))).map(|f| f.at);
                if let Some(front) = front {
                    let theirs = self.general.in_sight(front, FIGHT, now).0;
                    let ours: f32 = army.iter().filter(|f| flat(f.at, front) < FIGHT * 1.2).map(|f| f.power).sum();
                    if theirs > skill.nerve * ours.max(1.) {
                        let ids: Vec<_> = force.iter().map(|f| f.id).collect();
                        self.order_move(world, &ids, area);
                        self.general.halted.clear();
                        self.general.strategy.beaten += 1;
                        self.general.plan = Plan::FallBack { since: now };
                        return;
                    }
                }
                let gone = target.is_some_and(|id| !self.general.sightings.contains_key(&id));
                let idle = force.iter().filter(|f| f.idle && !self.general.halted.contains(&f.id)).count();
                let there = target.is_none() && middle < 150.;
                if gone || there || 3 * idle > 2 * force.len() || now > since + 150 * 30 {
                    // On to the next one from here, if enough of them are left.
                    if force.len() < skill.first_wave / 2 { return self.disband(); }
                    let (to, target) = self.choose_target(world, force[0].at, strength);
                    return self.march(world, to, target);
                }
                self.stay_together(world, &force, to, middle, front.is_some());
            }
            Plan::FallBack { since } => {
                let home = force.iter().filter(|f| flat(f.at, area) < 300.).count();
                if 3 * home >= 2 * force.len() || now > since + 40 * 30 { self.disband(); }
            }
        }
    }

    fn march(&mut self, world: &mut GameLogic, to: Vec3, target: Option<ObjectId>) {
        let ids: Vec<_> = self.general.force.iter().copied().collect();
        for id in &ids { self.general.posted.remove(id); }
        self.general.halted.clear();
        self.order_attack_move(world, &ids, to);
        self.general.plan = Plan::March { to, target, since: world.timing.frame };
    }

    fn disband(&mut self) {
        self.general.force.clear();
        self.general.halted.clear();
        self.general.plan = Plan::Gather;
    }

    /// The fast ones wait for the slow ones, unless there is shooting.
    fn stay_together(&mut self, world: &mut GameLogic, force: &[Fighter], to: Vec3, middle: f32, fight: bool) {
        let ahead: Vec<_> = force.iter().filter(|f| !fight && !f.idle && !f.fighting && !self.general.halted.contains(&f.id)
            && middle - flat(f.at, to) > 220.).map(|f| f.id).collect();
        for &id in &ahead { let _ = world.unit_command_stop(id); }
        self.general.halted.extend(ahead);
        let on: Vec<_> = force.iter().filter(|f| self.general.halted.contains(&f.id)
            && (fight || middle - flat(f.at, to) < 100.)).map(|f| f.id).collect();
        for id in &on { self.general.halted.remove(id); }
        self.order_attack_move(world, &on, to);
    }

    /// A blank map is worth one cheap, fast unit.
    fn send_scout(&mut self, world: &mut GameLogic, army: &[Fighter]) {
        let now = world.timing.frame;
        if let Some((id, to)) = self.general.scout {
            match fighter(army, id).filter(|f| f.can_depart()) {
                Some(f) if f.idle || flat(f.at, to) < 60. || now > self.general.scout_since + 100 * 30 => {
                    self.general.scout_since = now;
                    self.general.spot += 1;
                    if self.general.spot.is_multiple_of(5) {
                        self.general.scout = None;
                        self.general.next_scout = now + 90 * 30;
                        return;
                    }
                    let to = self.scouting_spot(world);
                    self.general.scout = Some((id, to));
                    self.order_move(world, &[id], to);
                }
                _ => {}
            }
            return;
        }
        let known = self.general.sightings.values().any(|s| s.stands && now < s.seen + 120 * 30);
        if known || now < self.general.next_scout.max(40 * 30) { return; }
        let pick = army.iter().filter(|f| f.idle && !self.general.force.contains(&f.id) && f.can_depart())
            .max_by(|a, b| (a.speed / a.cost.max(100) as f32).total_cmp(&(b.speed / b.cost.max(100) as f32)).then(b.id.cmp(&a.id)));
        let Some(scout) = pick else { return };
        let to = self.scouting_spot(world);
        self.general.posted.remove(&scout.id);
        self.general.scout = Some((scout.id, to));
        self.general.scout_since = now;
        self.order_move(world, &[scout.id], to);
    }

    /// A beaten enemy hides his last buildings somewhere. When none is known,
    /// the men who wait at home spread out in pairs and look everywhere.
    fn comb_the_map(&mut self, world: &mut GameLogic, army: &[Fighter]) {
        const EVERY: u32 = 10 * 30;
        let now = world.timing.frame;
        if now < 10 * 60 * 30 || now / EVERY == now.saturating_sub(REVIEW) / EVERY
            || self.general.sightings.values().any(|s| s.stands || s.power > 0.) { return; }
        // The muster predates this review's march and rally orders. A sweep
        // must leave those assignments (including halted front runners) alone.
        let idle: Vec<_> = army.iter().filter(|f| f.idle && f.can_depart()
            && !self.general.scouts(f.id) && !self.general.marches_on(f.id)
            && (!self.general.posted.contains(&f.id) || world.host_object(f.id).is_some_and(|o| {
                o.ai_state() == AIState::Idle && !o.motion.navigation.waiting_for_path
            }))).collect();
        if idle.len() <= HOME_GUARD { return; }
        // Places not in sight already, as an even net over the whole map.
        let view = AiWorldView::new(world);
        let (low, high) = view.world_bounds();
        const NET: usize = 7;
        let net: Vec<_> = (0..NET * NET).map(|i| {
            let part = |k: usize| (k as f32 + 0.5) / NET as f32;
            let at = Vec3::new(low.x + (high.x - low.x) * part(i % NET), 0., low.z + (high.z - low.z) * part(i / NET));
            at.with_y(world.terrain_ground_height_at(at).unwrap_or(0.))
        }).filter(|&at| !world.is_build_location_shroud_clear(self.player_id, at) && view.road_leads_to(self.base_center, at)).collect();
        if net.is_empty() { return; }
        let pairs: Vec<Vec<ObjectId>> = idle[..idle.len() - HOME_GUARD].chunks(2).take(8).map(|two| two.iter().map(|f| f.id).collect()).collect();
        for pair in pairs {
            // 61 is prime and exceeds the full 7 by 7 grid. A stride of 11
            // visited only one cell when eleven unseen destinations remained.
            self.general.combed = self.general.combed.wrapping_add(1);
            let to = net[(self.general.combed as usize % net.len()) * 61 % net.len()];
            for id in &pair { self.general.posted.remove(id); }
            self.order_attack_move(world, &pair, to);
        }
    }

    /// The enemy's corner first, then the supplies he would expand to.
    fn scouting_spot(&self, world: &GameLogic) -> Vec3 {
        let start = self.enemy_player_id.map_or(Vec3::ZERO, |id| self.find_enemy_base_center(world, id));
        let mut piles: Vec<_> = world.host_objects().registered_values()
            .filter(|o| o.is_alive() && o.is_kind_of(KindOf::Harvestable)).map(|o| o.get_position()).collect();
        piles.sort_by(|a, b| flat(*a, start).total_cmp(&flat(*b, start)).then(a.x.total_cmp(&b.x)));
        match self.general.spot as usize % 5 {
            0 => start,
            n => piles.get(n - 1).copied().unwrap_or(start),
        }
    }

    /// Armed planes go out together, to whatever is worth it and poorly guarded.
    fn fly(&mut self, world: &mut GameLogic, army: &[Fighter], skill: &Skill) {
        let now = world.timing.frame;
        if now < self.general.next_strike { return; }
        let wing: Vec<_> = army.iter().filter(|f| f.flies && f.free && f.idle && f.armed).map(|f| f.id).collect();
        if wing.len() < skill.wing { return; }
        let base = self.base_center;
        let mut targets: Vec<_> = self.general.sightings.iter()
            // A remembered building is a ground destination, not a live lock
            // for aircraft. Its destruction under fog is unknown to us.
            .filter(|(_, s)| s.seen == now)
            .map(|(&id, s)| {
                let worth = if s.stands { s.value } else { s.power / 900. };
                // Close to our own base every target is urgent.
                let near = 1. + 2. * (1. - flat(s.at, base) / 900.).max(0.);
                (worth * near / (1. + self.general.threat(s.at, 250., now) / 2_500.), id)
            })
            .collect();
        // A valuable aircraft may be out of reach of every bomb in the wing.
        // Keep the original score and ID tie-break, and let the ordinary attack
        // order check each plane's weapons and runway state.
        targets.sort_unstable_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
        let player = self.player_id;
        let mut orders = crate::command_executor::CommandExecutor::new(world, player);
        for (_, target) in targets {
            match orders.execute_attack(&wing, target) {
                Ok(crate::command_system::CommandResult::Success) => {
                    self.general.next_strike = now + 20 * 30;
                    break;
                }
                Ok(_) => continue,
                Err(error) => {
                    log::warn!("computer player {player} could not send its planes: {error}");
                    break;
                }
            }
        }
    }
}
