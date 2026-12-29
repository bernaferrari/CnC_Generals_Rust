//! Air drops: every few minutes a cargo plane crosses the map and leaves one
//! crate about as far from one side as from the other. Everybody is told where
//! and when a minute ahead, and the crate goes to whoever
//! holds the ground around it for a few seconds, so it is worth a fight.
use super::{AudioEventRequest, GameLogic, Health, KindOf, Object, ObjectId, ScriptPresentationEffects, Team};
use crate::game_logic::combat_particles::{CombatParticleKind, CombatParticleRegistryMainExt as _};
use crate::game_logic::host_deliver_payload::{
    CARGO_PLANE_PREFERRED_HEIGHT, CRATE_PARACHUTE_LAND_AUDIO, CRATE_PARACHUTE_OPEN_AUDIO, SUPPLY_DROP_CARGO_APPROACH_AUDIO,
    SUPPLY_DROP_CARGO_TRANSPORT, SUPPLY_DROP_PAYLOAD_RESIDUAL_TEMPLATE, SUPPLY_DROP_PAYLOAD_TEMPLATE, SUPPLY_DROP_PUT_IN_CONTAINER,
};
use game_engine::common::game_common::Relationship;
use game_engine::common::system::radar::RadarEventType;
use generals_game_domain::math::PortableMath as _;
use generals_sim::pathfinding::SURFACE_GROUND;
use glam::{Vec2, Vec3, Vec3Swizzles};
use std::collections::BTreeMap;

const SECOND: u32 = 30;
/// The first one comes when both sides have an army worth the name.
const FIRST: (i32, i32) = (210, 270);
const PAUSE: (i32, i32) = (150, 210);
/// Announced this long before it touches the ground.
pub(crate) const NOTICE: u32 = 60 * SECOND;
/// Whoever stands this close takes part.
pub(crate) const CIRCLE: f32 = 75.;
/// The ground has to be held this long, and is looked at this often.
pub(crate) const HOLD: u32 = 6 * SECOND;
const LOOK: u32 = 10;
/// Nobody wanted it.
const SPOILS: u32 = 180 * SECOND;
const DROP_SMOKE: &str = "BeaconSmokeFFA019";
const PLANE_STEP: f32 = 6.;
const FALL_STEP: f32 = 0.8;
/// No crate lands on somebody's roof or beside his guns.
const FROM_BUILDINGS: f32 = 420.;
const EVERYBODY_SEES: f32 = 150.;
/// Large enough to be read from the usual height of the camera.
const CRATE_SCALE: f32 = 2.6;
const BOXES_SCALE: f32 = 3.8;
const CHUTE_SCALE: f32 = 2.4;
/// Nobody stands this close to the middle of what landed.
pub(crate) const PRIZE_ROOM: f32 = 11.;
/// A stack of ammunition boxes, for the prize that brings its own guns.
const SQUAD_CRATE: &str = "2FreeCrusadersCrate";

const SQUADS: &[(&str, u32)] = &[
    ("AmericaInfantryRanger", 5), ("AmericaInfantryMissileDefender", 4),
    ("ChinaInfantryRedguard", 6), ("ChinaInfantryTankHunter", 4),
    ("GLAInfantryRebel", 6), ("GLAInfantryTunnelDefender", 4),
];
const VEHICLES: &[&str] = &["AmericaTankPaladin", "AmericaVehicleTomahawk", "ChinaTankOverlord", "GLATankMarauder"];

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) enum Prize {
    Money(u32),
    /// Seasoned soldiers who sign on with whoever finds them.
    Squad { template: String, count: u32 },
    Vehicle { template: String },
}

impl Prize {
    /// A single pickup can enlist at most one selectable group. The count is
    /// just four bytes on disk but each recruit needs placement and a new actor.
    fn valid(&self) -> bool {
        let valid_name = |name: &str| name.len() <= 4096 && !name.trim().is_empty();
        match self {
            Self::Money(_) => true,
            Self::Vehicle { template } => valid_name(template),
            Self::Squad { template, count } => {
                (1..=gamelogic::commands::MAX_SELECTION_SIZE as u32).contains(count) && valid_name(template)
            }
        }
    }

    fn from_wish(wish: &str) -> Option<Self> {
        let prize = if let Ok(amount) = wish.parse() {
            Self::Money(amount)
        } else if let Some((name, count)) = wish.split_once('*') {
            Self::Squad { template: name.into(), count: count.parse().ok()? }
        } else {
            Self::Vehicle { template: wish.into() }
        };
        prize.valid().then_some(prize)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) enum Stage {
    /// Announced. The plane shows up in time.
    Called { plane: Option<ObjectId> },
    Falling { plane: Option<ObjectId>, crate_id: ObjectId },
    Landed { plane: Option<ObjectId>, crate_id: ObjectId, since: u32 },
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Drop {
    pub(crate) site: Vec3,
    pub(crate) prize: Prize,
    pub(crate) stage: Stage,
    /// The frame the crate touches the ground.
    pub(crate) lands: u32,
    /// Where the plane comes from, and where it leaves the map.
    from: Vec3,
    to: Vec3,
    /// Who holds the ground, and for how long.
    pub(crate) holder: Option<u32>,
    pub(crate) held: u32,
    pub(crate) contested: bool,
    /// Cached handle. The combat particle registry saves the marker itself.
    #[serde(skip)]
    smoke: Option<u32>,
}

/// How the last one ended, for the notice on screen.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Taken { pub(crate) at: Vec3, pub(crate) by: Option<u32>, pub(crate) prize: Prize, pub(crate) frame: u32 }

#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct AirDrops {
    /// The frame of the next announcement; nothing is planned at zero.
    next: u32,
    pub(crate) live: Option<Drop>,
    pub(crate) last: Option<Taken>,
}

impl Drop {
    #[cfg(test)]
    pub(crate) fn at(site: Vec3, prize: Prize, lands: u32) -> Self {
        Self { site, prize, stage: Stage::Called { plane: None }, lands, from: site + Vec3::new(-500., 100., 0.), to: site + Vec3::new(500., 100., 0.),
            holder: None, held: 0, contested: false, smoke: None }
    }

    fn valid_at(&self, frame: u32) -> bool {
        let (Stage::Called { plane } | Stage::Falling { plane, .. } | Stage::Landed { plane, .. }) = self.stage;
        // A destroyed plane or crate can disappear before the next drop tick.
        // Its ID must still be distinct and nonzero while the drop refers to it.
        self.prize.valid()
            && [self.site, self.from, self.to].iter().all(|p| p.length_squared().is_finite())
            && plane != Some(ObjectId(0))
            && self.crate_id().is_none_or(|id| id.0 != 0 && Some(id) != plane)
            && self.lands.checked_add(20 * SECOND).is_some()
            && match self.stage {
                Stage::Called { .. } | Stage::Falling { .. } => {
                    self.holder.is_none() && self.held == 0 && !self.contested
                }
                Stage::Landed { since, .. } => {
                    since <= frame && since.checked_add(SPOILS).is_some()
                        && self.held < HOLD && (self.held == 0 || self.holder.is_some())
                }
            }
    }

    pub(crate) fn crate_id(&self) -> Option<ObjectId> {
        match self.stage {
            Stage::Called { .. } => None,
            Stage::Falling { crate_id, .. } | Stage::Landed { crate_id, .. } => Some(crate_id),
        }
    }

    fn plane(&mut self) -> &mut Option<ObjectId> {
        match &mut self.stage {
            Stage::Called { plane } | Stage::Falling { plane, .. } | Stage::Landed { plane, .. } => plane,
        }
    }

    /// Where the plane is at that frame, and whether it has left the map.
    fn flight(&self, frame: u32) -> (Vec3, bool) {
        let way = self.to - self.from;
        let over_site = (self.site - self.from).xz().length();
        let gone = over_site + (frame as f32 - self.released() as f32) * PLANE_STEP;
        (self.from + way.normalize_or_zero() * gone.max(0.), gone >= way.length())
    }

    /// The frame the crate leaves the plane.
    fn released(&self) -> u32 { self.lands.saturating_sub(((self.from.y - self.site.y) / FALL_STEP) as u32) }

    /// The frame the plane enters the map.
    fn enters(&self) -> u32 { self.released().saturating_sub(((self.site - self.from).xz().length() / PLANE_STEP) as u32) }
}

impl AirDrops {
    pub(crate) fn valid_at(&self, frame: u32) -> bool {
        self.live.as_ref().is_none_or(|drop| drop.valid_at(frame))
            && self.last.as_ref().is_none_or(|taken| {
                taken.frame <= frame && taken.at.length_squared().is_finite() && taken.prize.valid()
            })
    }

    /// The crate belongs to whoever holds the ground, not to whoever bumps into it.
    pub(in crate::game_logic) fn guards(&self, id: ObjectId) -> bool {
        self.live.as_ref().is_some_and(|d| d.crate_id() == Some(id))
    }

    /// The prize itself, once it is down.
    pub(in crate::game_logic) fn lies_there(&self, id: ObjectId) -> bool {
        self.live.as_ref().is_some_and(|d| matches!(d.stage, Stage::Landed { crate_id, .. } if crate_id == id))
    }

    /// How far around this object everybody sees.
    pub(in crate::game_logic) fn reveals(&self, id: ObjectId) -> f32 {
        let Some(drop) = &self.live else { return 0. };
        if drop.crate_id() == Some(id) { return EVERYBODY_SEES; }
        let (Stage::Called { plane } | Stage::Falling { plane, .. } | Stage::Landed { plane, .. }) = drop.stage;
        if plane == Some(id) { 60. } else { 0. }
    }
}

/// Takes part in the fight for a crate: on the ground, and in the open.
fn holds_ground(o: &Object) -> bool {
    o.is_alive() && !o.is_contained() && o.is_mobile() && !o.is_kind_of(KindOf::Aircraft) && !o.is_kind_of(KindOf::Projectile)
        && (o.is_kind_of(KindOf::Infantry) || o.is_kind_of(KindOf::Vehicle))
}

/// One budget per site selection or army review, shared by all origins.
/// Direct walks still qualify once the budget for winding paths runs out.
pub(crate) struct DropRoutes {
    cells_left: usize,
}

impl DropRoutes {
    pub(crate) fn new() -> Self {
        Self { cells_left: 8192 }
    }

    pub(crate) fn distance(&mut self, world: &GameLogic, from: Vec3, site: Vec3) -> Option<f32> {
        let grid = &world.pathfinding_system.grid;
        let terrain = crate::read_or_recover(world.services.world_services.terrain());
        let ground = super::pathfinding::PathfindingGround::receiving(terrain.geometry());
        grid.ground_route_distance(from, site, &ground, &mut self.cells_left)
    }

    // A closer unit can be stranded on an island. Try origins in order
    // until even an unobstructed walk couldn't improve the best route.
    fn nearest(&mut self, world: &GameLogic, origins: &mut [(ObjectId, Vec3)], site: Vec3) -> Option<f32> {
        let straight = |p: Vec3| site.xz().distance_squared(p.xz());
        if origins.is_empty() { return None; }
        let compare = |(a, p): &(ObjectId, Vec3), (b, q): &(ObjectId, Vec3)| {
            straight(*p).total_cmp(&straight(*q)).then(a.cmp(b))
        };
        // The nearest unit usually has a clear walk. Only sort the rest if
        // a detour gives another origin a chance to arrive first.
        let (_, nearest, others) = origins.select_nth_unstable_by(0, compare);
        let first = nearest.1;
        let mut best = self.distance(world, first, site).unwrap_or(f32::INFINITY);
        if best <= straight(first).sqrt() { return Some(best); }
        others.sort_unstable_by(compare);
        for &(_, from) in others.iter() {
            if straight(from) >= best * best { break; }
            if let Some(length) = self.distance(world, from, site) {
                best = best.min(length);
            }
        }
        best.is_finite().then_some(best)
    }
}

impl GameLogic {
    pub(in crate::game_logic) fn update_air_drops(&mut self, effects: &mut ScriptPresentationEffects<'_>) -> generals_sim::GameLogicResult<()> {
        if !self.skirmish_rules().extras.air_drops {
            if self.logistics.field_operations.air_drops != AirDrops::default() { self.logistics.field_operations.air_drops = AirDrops::default(); }
            return Ok(());
        }
        let Some(mut drop) = self.logistics.field_operations.air_drops.live.take() else {
            if self.logistics.field_operations.air_drops.next == 0 {
                self.logistics.field_operations.air_drops.next = self.timing.frame + self.timing.logic_random.next_int(FIRST.0, FIRST.1) as u32 * SECOND;
            }
            if self.timing.frame >= self.logistics.field_operations.air_drops.next {
                self.logistics.field_operations.air_drops.live = self.call_drop();
                // No good place right now: ask again shortly.
                self.logistics.field_operations.air_drops.next = self.timing.frame + 20 * SECOND;
            }
            return Ok(());
        };
        let done = self.advance_drop(&mut drop, effects);
        match done {
            Ok(None) => self.logistics.field_operations.air_drops.live = Some(drop),
            Ok(Some(taken)) => {
                self.clear_drop(&mut drop, effects)?;
                self.logistics.field_operations.air_drops.last = Some(taken);
                self.logistics.field_operations.air_drops.next = self.timing.frame + self.timing.logic_random.next_int(PAUSE.0, PAUSE.1) as u32 * SECOND;
            }
            Err(error) => { self.logistics.field_operations.air_drops.live = Some(drop); return Err(error); }
        }
        Ok(())
    }

    /// Reconnect after loading. A native client can retire the saved marker
    /// when it cannot restore the corresponding particle system.
    fn drop_smoke(&mut self, drop: &Drop, effects: &mut ScriptPresentationEffects<'_>) -> Option<u32> {
        let matches = |entry: &super::combat_particles::CombatParticleSystemEntry| {
            entry.kind == CombatParticleKind::BodySmoke
                && entry.template_name == DROP_SMOKE
                && entry.position == drop.site
                && entry.source_object.is_none()
                && entry.target_object.is_none()
        };
        if let Some(id) = drop.smoke
            && self.weapons.combat_particles.get_active(id).is_some_and(matches)
        {
            return Some(id);
        }
        // Older saves could contain a second marker after every reload.
        // Keep the first one and retire only exact duplicates at this site.
        let mut markers = self.weapons.combat_particles.active_systems()
            .filter(|entry| matches(entry))
            .map(|entry| entry.id);
        let first = markers.next()?;
        let duplicates: Vec<_> = markers.collect();
        for id in duplicates {
            self.weapons.combat_particles.deactivate(id, effects);
        }
        Some(first)
    }

    fn clear_drop(&mut self, drop: &mut Drop, effects: &mut ScriptPresentationEffects<'_>) -> generals_sim::GameLogicResult<()> {
        if let Some(smoke) = self.drop_smoke(drop, effects) { self.weapons.combat_particles.deactivate(smoke, effects); }
        if let Some(id) = drop.crate_id() { self.fold_chute(id, effects)?; }
        for id in [drop.crate_id(), drop.plane().take()].into_iter().flatten() {
            if self.objects.contains_key(&id) { self.destroy_object_with_effects(id, effects)?; }
        }
        Ok(())
    }

    /// One frame of a drop. Returns how it ended.
    fn advance_drop(&mut self, drop: &mut Drop, effects: &mut ScriptPresentationEffects<'_>) -> generals_sim::GameLogicResult<Option<Taken>> {
        let now = self.timing.frame;
        drop.smoke = Some(self.drop_smoke(drop, effects).unwrap_or_else(|| {
            self.weapons.combat_particles.spawn_named(CombatParticleKind::BodySmoke, DROP_SMOKE, drop.site, now, None, None, effects)
        }));
        if now % (4 * SECOND) == 0 { self.host_create_radar_event_for(drop.site, RadarEventType::BeaconPulse, 3.); }
        self.fly_plane(drop, effects)?;
        match drop.stage {
            Stage::Called { plane } if now >= drop.released() => {
                let Some(crate_id) = self.release_crate(drop, effects) else { return Ok(Some(self.ended(drop, None))) };
                drop.stage = Stage::Falling { plane, crate_id };
            }
            Stage::Called { .. } => {}
            Stage::Falling { plane, crate_id } => {
                if !self.crate_is_there(crate_id) { return Ok(Some(self.ended(drop, None))); }
                let height = drop.lands.saturating_sub(now) as f32 * FALL_STEP;
                let Some(o) = self.objects.get(&crate_id) else { return Ok(None) };
                let (hangs, opened) = (o.transit.contained_by.is_some(), o.work.producer_id.is_some());
                // From the moment it opens, the parachute alone brings it down.
                // One that got stuck somewhere is not waited for.
                if if opened { !hangs || now > drop.lands + 20 * SECOND } else { height <= 0. } {
                    self.fold_chute(crate_id, effects)?;
                    self.set_owned_object_position_with_effects(crate_id, drop.site, now, effects);
                    let Some(o) = self.objects.get_mut(&crate_id) else { return Ok(None) };
                    o.clear_eject_parachuting();
                    o.status.airborne_target = false;
                    drop.stage = Stage::Landed { plane, crate_id, since: now };
                    self.queue_audio_event(AudioEventRequest::new(CRATE_PARACHUTE_LAND_AUDIO).with_position(drop.site).with_priority(140));
                } else if !opened {
                    self.set_owned_object_position_with_effects(crate_id, drop.site + Vec3::Y * height, now, effects);
                    if drop.from.y - drop.site.y - height > 25. { self.open_chute(crate_id, drop.site, effects)?; }
                }
            }
            Stage::Landed { crate_id, since, .. } => {
                if !self.crate_is_there(crate_id) { return Ok(Some(self.ended(drop, None))); }
                if now % LOOK == 0 {
                    self.hold_ground(drop);
                    self.stand_clear(crate_id, drop.site);
                }
                if let Some(winner) = drop.holder.filter(|_| drop.held >= HOLD) {
                    self.hand_over(winner, drop, effects)?;
                    return Ok(Some(self.ended(drop, Some(winner))));
                }
                // Give an uncontested capture one last hold period to finish.
                // Frozen or repeatedly interrupted progress cannot block later drops.
                let age = now.saturating_sub(since);
                if age >= SPOILS && (drop.held == 0 || drop.contested || age >= SPOILS + HOLD) {
                    return Ok(Some(self.ended(drop, None)));
                }
            }
        }
        Ok(None)
    }

    /// Straps the crate to a parachute, which it remembers as its producer.
    fn open_chute(&mut self, crate_id: ObjectId, site: Vec3, effects: &mut ScriptPresentationEffects<'_>) -> generals_sim::GameLogicResult<()> {
        if !self.ensure_host_spawn_template(SUPPLY_DROP_PUT_IN_CONTAINER) { return Ok(()); }
        let Some(at) = self.objects.get(&crate_id).map(Object::get_position) else { return Ok(()) };
        let Some(id) = self.create_object_with_script_effects(SUPPLY_DROP_PUT_IN_CONTAINER, Team::Neutral, at, None, effects) else { return Ok(()) };
        if let Some(chute) = self.objects.get_mut(&id) {
            chute.display.appearance.drawable_instance_scale *= CHUTE_SCALE;
            chute.active_body_ledger.health = Health { current: 1e6, maximum: 1e6 };
            chute.set_parachute_override_destination(site);
        }
        if let Some(o) = self.objects.get_mut(&crate_id) { o.clear_eject_parachuting(); }
        if !self.ocl_add_to_container_with_effects(id, crate_id, effects)? { return self.destroy_object_with_effects(id, effects); }
        if let Some(o) = self.objects.get_mut(&crate_id) { o.work.producer_id = Some(id); }
        self.queue_audio_event(AudioEventRequest::new(CRATE_PARACHUTE_OPEN_AUDIO).with_object(crate_id).with_priority(145));
        Ok(())
    }

    /// An empty parachute folds up by itself. One that still holds the crate is taken away.
    fn fold_chute(&mut self, crate_id: ObjectId, effects: &mut ScriptPresentationEffects<'_>) -> generals_sim::GameLogicResult<()> {
        let Some(o) = self.objects.get_mut(&crate_id) else { return Ok(()) };
        let chute = o.work.producer_id.take();
        match o.transit.contained_by.filter(|c| Some(*c) == chute && self.objects.contains_key(c)) {
            Some(id) => self.destroy_object_with_effects(id, effects),
            None => Ok(()),
        }
    }

    /// A crate has no body to speak of, so it is there until it is taken away.
    fn crate_is_there(&self, id: ObjectId) -> bool {
        self.objects.get(&id).is_some_and(|o| !o.status.destroyed)
    }

    fn ended(&self, drop: &Drop, by: Option<u32>) -> Taken {
        Taken { at: drop.site, by, prize: drop.prize.clone(), frame: self.timing.frame }
    }

    /// Progress for whoever is alone there, none while two sides are, and
    /// back to nothing when nobody is.
    fn hold_ground(&self, drop: &mut Drop) {
        let contenders = self.contenders();
        let mut near: Vec<(f32, u32)> = self.objects.registered_values()
            .filter(|o| holds_ground(o))
            .filter_map(|o| {
                let far = o.get_position().xz().distance(drop.site.xz());
                (far <= CIRCLE).then_some(())?;
                Some((far, o.owner_player_id.filter(|id| contenders.contains(id))?))
            }).collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let hostile = |a: u32, b: u32| a != b && self.player_relationship(a, b) != Relationship::Allies;
        drop.contested = near.iter().any(|a| near.iter().any(|b| hostile(a.1, b.1)));
        if drop.contested { return; }
        let ours = |id: u32| drop.holder.is_some_and(|holder| !hostile(holder, id));
        if near.iter().any(|n| ours(n.1)) {
            drop.held += LOOK;
        } else {
            drop.held = drop.held.saturating_sub(2 * LOOK);
            if drop.held == 0 { drop.holder = near.first().map(|n| n.1); }
        }
    }

    /// Whoever idles where the prize came down makes room for it.
    fn stand_clear(&mut self, prize: ObjectId, site: Vec3) {
        let inside: Vec<_> = self.objects.registered_values()
            .filter(|o| holds_ground(o) && o.ai_state() == super::AIState::Idle && !o.motion.movement_yield.is_moving_away())
            .map(|o| (o.id, o.get_position().xz() - site.xz(), PRIZE_ROOM + o.geometry_info().bounding_circle_radius()))
            .filter(|(_, off, room)| off.length() < *room).collect();
        for (id, off, room) in inside {
            let angle = id.0 as f32 * 2.4;
            let way = off.try_normalize().unwrap_or(Vec2::new(angle.p_cos(), angle.p_sin()));
            self.stroll(id, prize, site.xz() + way * (room + 4.));
        }
    }

    /// Whatever fell out of the sky joins the winner.
    fn hand_over(&mut self, winner: u32, drop: &Drop, effects: &mut ScriptPresentationEffects<'_>) -> generals_sim::GameLogicResult<()> {
        let sound = match &drop.prize {
            Prize::Money(amount) => {
                if let Some((player, events)) = self.player_and_economy_events_mut(winner) { player.credit_supplies(*amount, events); }
                "CrateMoney"
            }
            Prize::Squad { template, count } => { self.enlist(winner, template, *count, drop.site, effects)?; "CrateFreeUnit" }
            // It has stood there all along: he only gets in.
            Prize::Vehicle { template } => {
                let facing = drop.crate_id().and_then(|id| self.objects.get(&id)).map(Object::get_orientation);
                if let Some(id) = self.create_object_for_player_with_effects(template, winner, drop.site, None, effects)
                    && let (Some(facing), Some(o)) = (facing, self.objects.get_mut(&id)) {
                    o.set_orientation_with_partition_owner(facing, &mut self.partition_manager);
                }
                "CrateFreeUnit"
            }
        };
        self.queue_audio_event(AudioEventRequest::new(sound).with_position(drop.site).with_priority(120));
        Ok(())
    }

    fn enlist(&mut self, winner: u32, template: &str, count: u32, site: Vec3, effects: &mut ScriptPresentationEffects<'_>) -> generals_sim::GameLogicResult<()> {
        let mut taken: Vec<_> = self.objects.registered_values().filter(|o| o.is_alive())
            .filter(|o| o.get_position().xz().distance(site.xz()) < 200.)
            .map(|o| (o.get_position(), o.thing().geometry.radius.max(1.))).collect();
        for i in 0..count {
            let at = super::host_supply_gather::find_position_around_xz(site, &taken, i, winner);
            taken.push((at, 6.));
            let at = at.with_y(self.terrain_ground_height_at(at).unwrap_or(site.y));
            let Some(id) = self.create_object_for_player_with_effects(template, winner, at, None, effects) else { continue };
            let health = self.rules.combat_rules.veterancy_health_bonus;
            self.with_object_veterancy_feedback_and_locomotors(id, |o, audio, feedback, locomotors| {
                if o.is_trainable() { o.gain_exp_for_level_in(1, true, audio, feedback, Some(&health), locomotors); }
            });
        }
        Ok(())
    }

    fn fly_plane(&mut self, drop: &mut Drop, effects: &mut ScriptPresentationEffects<'_>) -> generals_sim::GameLogicResult<()> {
        let now = self.timing.frame;
        if now < drop.enters() { return Ok(()); }
        let (at, gone) = drop.flight(now);
        let way = (drop.to - drop.from).xz();
        if now == drop.enters() {
            self.ensure_cargo_plane_template();
            let plane = self.create_object_with_script_effects(SUPPLY_DROP_CARGO_TRANSPORT, Team::Neutral, at, None, effects);
            *drop.plane() = plane;
            if let Some(id) = plane {
                self.queue_audio_event(AudioEventRequest::new(SUPPLY_DROP_CARGO_APPROACH_AUDIO).with_object(id).with_position(at).with_priority(120));
            }
        }
        let Some(id) = *drop.plane() else { return Ok(()) };
        if !self.objects.get(&id).is_some_and(Object::is_alive) { *drop.plane() = None; return Ok(()); }
        if gone {
            *drop.plane() = None;
            return self.destroy_object_with_effects(id, effects);
        }
        if self.set_owned_object_position_with_effects(id, at, now, effects) && let Some(o) = self.objects.get_mut(&id) {
            o.status.airborne_target = true;
            o.set_orientation_with_partition_owner(way.y.p_atan2(way.x), &mut self.partition_manager);
        }
        Ok(())
    }

    fn release_crate(&mut self, drop: &Drop, effects: &mut ScriptPresentationEffects<'_>) -> Option<ObjectId> {
        let name = if self.ensure_host_spawn_template(SUPPLY_DROP_PAYLOAD_TEMPLATE) { SUPPLY_DROP_PAYLOAD_TEMPLATE } else {
            self.ensure_supply_drop_crate_template();
            SUPPLY_DROP_PAYLOAD_RESIDUAL_TEMPLATE
        };
        let id = self.create_object_with_script_effects(name, Team::Neutral, drop.site.with_y(drop.from.y), None, effects)?;
        // A vehicle hangs there as itself, true to size.
        let looks = match &drop.prize {
            Prize::Money(_) => None,
            Prize::Squad { .. } => Some(SQUAD_CRATE).filter(|name| self.ensure_host_spawn_template(name)),
            Prize::Vehicle { template } => Some(template.as_str()),
        };
        let own_size = looks.and_then(|name| self.definitions.templates.get(name)).map(|t| t.asset_scale);
        let o = self.objects.get_mut(&id)?;
        if let Some(size) = own_size { o.display.appearance.drawable_instance_scale = size; }
        o.display.appearance.drawable_instance_scale *= match drop.prize {
            Prize::Money(_) => CRATE_SCALE,
            Prize::Squad { .. } => BOXES_SCALE,
            Prize::Vehicle { .. } => 1.,
        };
        o.dress_as(looks);
        o.apply_crate_parachuting();
        // It outlives the shells meant for others.
        o.active_body_ledger.health = Health { current: 1e6, maximum: 1e6 };
        Some(id)
    }

    /// Calls a drop on this very spot, for a staged picture of one. The wish
    /// is an amount, a vehicle, or soldiers and how many.
    pub(crate) fn stage_air_drop(&mut self, at: Vec3, wish: &str) {
        if !at.length_squared().is_finite() { return; }
        let requested = if wish.is_empty() { None } else {
            let Some(prize) = Prize::from_wish(wish) else { return };
            Some(prize)
        };
        let site = at.with_y(self.terrain_ground_height_at(at).unwrap_or(at.y));
        let mut drop = self.call_drop_on(site);
        if let Some(prize) = requested { drop.prize = prize; }
        self.logistics.field_operations.air_drops.live = Some(drop);
    }

    fn call_drop(&mut self) -> Option<Drop> { self.drop_site().map(|site| self.call_drop_on(site)) }

    fn call_drop_on(&mut self, site: Vec3) -> Drop {
        let prize = self.draw_prize();
        let (lo, hi) = self.world_bounds();
        let angle = self.timing.logic_random.next_int(0, 359) as f32 * std::f32::consts::PI / 180.;
        let way = Vec2::new(angle.p_cos(), angle.p_sin());
        // From the edge of the map to the opposite one, over the site.
        let reach = |way: Vec2| {
            let side = |at: f32, step: f32, lo: f32, hi: f32| if step.abs() < 1e-4 { f32::INFINITY } else { ((if step > 0. { hi } else { lo }) - at) / step };
            way * side(site.x, way.x, lo.x, hi.x).min(side(site.z, way.y, lo.z, hi.z)).max(0.)
        };
        let edge = |way: Vec2| { let out = reach(way) * 0.995; Vec3::new(site.x + out.x, 0., site.z + out.y) };
        let (from, to) = (edge(-way), edge(way));
        let height = (0..=8).map(|i| self.raw_terrain_ground_height_at(from.lerp(to, i as f32 / 8.))).fold(site.y, f32::max)
            + 1.3 * CARGO_PLANE_PREFERRED_HEIGHT;
        let mut drop = Drop { site, prize, stage: Stage::Called { plane: None }, lands: self.timing.frame + NOTICE,
            from: from.with_y(height), to: to.with_y(height), holder: None, held: 0, contested: false, smoke: None };
        // A long way across a large map takes the plane more time than that.
        let needed = ((site - from).xz().length() / PLANE_STEP + (height - site.y) / FALL_STEP) as u32 + 2 * SECOND;
        drop.lands = drop.lands.max(self.timing.frame + needed);
        self.host_create_radar_event_for(site, RadarEventType::Information, 4.);
        drop
    }

    /// Mostly money, now and then soldiers, rarely something with a big gun.
    fn draw_prize(&mut self) -> Prize {
        let roll = self.timing.logic_random.next_int(0, 99);
        let pick = |len: usize| self.timing.logic_random.next_int(0, len as i32 - 1) as usize;
        let money = |i: usize| Prize::Money(3_000 + 500 * i as u32);
        if roll < 60 { return money(pick(5)); }
        if roll < 88 {
            let (template, count) = SQUADS[pick(SQUADS.len())];
            return if self.ensure_host_spawn_template(template) { Prize::Squad { template: template.into(), count } } else { money(2) };
        }
        let template = VEHICLES[pick(VEHICLES.len())];
        if self.ensure_host_spawn_template(template) { Prize::Vehicle { template: template.into() } } else { money(4) }
    }

    /// Open ground that everybody can walk to, about as far for one as for the other.
    fn drop_site(&self) -> Option<Vec3> {
        let contenders = self.contenders();
        let mut walkers: BTreeMap<u32, Vec<(ObjectId, Vec3)>> = BTreeMap::new();
        let mut roofs = Vec::new();
        let mut bases = std::collections::BTreeSet::new();
        for (&id, o) in self.objects.registered() {
            let Some(owner) = o.owner_player_id.filter(|p| contenders.contains(p)) else { continue };
            if o.is_alive() && o.is_kind_of(KindOf::Structure) {
                roofs.push(o.get_position().xz());
                bases.insert(owner);
            } else if holds_ground(o) {
                walkers.entry(owner).or_default().push((id, o.get_position()));
            }
        }
        if bases.len() < 2 || bases.iter().any(|owner| !walkers.contains_key(owner)) {
            return None;
        }
        let mut routes = DropRoutes::new();
        let (lo, hi) = self.world_bounds();
        let grid = &self.pathfinding_system.grid;
        let open = |at: Vec3| {
            let cell = grid.world_to_grid(at);
            grid.is_valid_pos(cell) && !grid.is_static_blocked(cell) && grid.cell_passable_for(cell, SURFACE_GROUND, false)
        };
        let mut best: Option<(f32, Vec3)> = None;
        for _ in 0..48 {
            let along = |lo: f32, hi: f32| lo + (hi - lo) * self.timing.logic_random.next_int(80, 920) as f32 / 1_000.;
            let at = Vec3::new(along(lo.x, hi.x), 0., along(lo.z, hi.z));
            if roofs.iter().any(|roof| roof.distance_squared(at.xz()) < FROM_BUILDINGS * FROM_BUILDINGS) { continue; }
            let ground = self.terrain_ground_height_at(at).unwrap_or(0.);
            let level = (0..8).all(|i| {
                let angle = i as f32 * std::f32::consts::FRAC_PI_4;
                [25., 55.].iter().all(|far| {
                    let near = at + Vec3::new(angle.p_cos(), 0., angle.p_sin()) * far;
                    open(near) && (self.terrain_ground_height_at(near).unwrap_or(0.) - ground).abs() < 18.
                })
            });
            if !level || !open(at) { continue; }
            let at = at.with_y(ground);
            let distances = walkers.values_mut().try_fold(
                (f32::INFINITY, 0f32),
                |(near, far), origins| {
                    let walk = routes.nearest(self, origins, at)?;
                    Some((near.min(walk), far.max(walk)))
                },
            );
            let Some((near, far)) = distances else { continue };
            let unfair = (far - near) / far.max(1.);
            if best.is_some_and(|(least, _)| least <= unfair) { continue; }
            best = Some((unfair, at));
            // Good enough, and not always the very middle.
            if unfair < 0.12 { break; }
        }
        // Better none than one that only helps the side next to it.
        best.filter(|(unfair, _)| *unfair < 0.45).map(|(_, at)| at)
    }
}

#[cfg(test)]
#[path = "air_drops_tests.rs"]
mod tests;
