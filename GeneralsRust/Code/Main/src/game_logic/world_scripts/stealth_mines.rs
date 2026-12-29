//! Host scripts `impl GameLogic` — `stealth_mines`.
//! Child of `world_scripts` (itself a child of `game_logic.rs`).
//! stealth and detection / mines / demo traps
use super::super::*;
use crate::game_logic::ActorHandle;

mod demo_trap_scan;
mod mine_detonation;
mod mine_placement;
mod stealth_detection;
mod stealth_update;
#[cfg(test)]
#[path = "stealth_mines/stealth_update_tests.rs"]
mod stealth_update_tests;

mod cluster_placement;
mod construction_clearance;
#[cfg(test)]
#[path = "stealth_mines/construction_status_owner_tests.rs"]
mod construction_status_owner_tests;
mod mine_body_callbacks;
mod reveal_response;

impl GameLogic {
    /// Manually detonate a demo trap / charge.
    pub fn manual_detonate_mine(
        &mut self,
        mine_id: ObjectId,
    ) -> generals_sim::GameLogicResult<bool> {
        self.manual_detonate_mine_with_effects(mine_id, &mut Default::default())
    }

    pub(crate) fn manual_detonate_mine_with_effects(
        &mut self,
        mine_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<bool> {
        use crate::game_logic::host_mines::HostMineDetonateReason;
        self.detonate_mine_internal_with_effects(
            mine_id,
            HostMineDetonateReason::Manual,
            None,
            effects,
        )
    }

    /// C++ StickyBombUpdate.cpp:145-175 attachment pose: an exact
    /// KINDOF_IMMOBILE target keeps the planted charge XY and re-snaps terrain
    /// height; anything else is followed at the charge's authored OffsetZ.
    pub(super) fn sticky_attachment_position(&self, charge: &Object, target: &Object) -> Vec3 {
        use crate::game_logic::host_mines::{
            STICKY_OFFSET_Z, sticky_immobile_follow_pos, sticky_vehicle_follow_pos,
        };
        if target.is_kind_of(KindOf::Immobile) {
            let charge_pos = charge.get_position();
            let ground_y = self.terrain_ground_height_at(charge_pos).unwrap_or(0.0);
            sticky_immobile_follow_pos(charge_pos, ground_y)
        } else {
            let offset = charge
                .get_template()
                .sticky_bomb_offset_z()
                .unwrap_or(STICKY_OFFSET_Z);
            sticky_vehicle_follow_pos(target.get_position(), offset)
        }
    }

    /// StickyBombUpdate moves all attachments before pings and removals.
    pub(in crate::game_logic) fn update_sticky_bomb_attachments_with_effects(
        &mut self,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use mines::{UNIT_BOMB_PING_AUDIO, UNIT_BOMB_PING_FRAMES};
        let frame = self.timing.frame;
        let mut retire = Vec::new();
        let mut moves = Vec::new();
        let mut pings = Vec::new();

        for (&id, charge) in self.objects.registered() {
            let Some(data) = charge.effects.mine_data.as_ref() else {
                continue;
            };
            if !matches!(
                data.kind,
                HostMineKind::TimedDemoCharge | HostMineKind::RemoteDemoCharge
            ) || !data.is_active()
                || !charge.is_alive()
            {
                continue;
            }
            if let Some(target) = data.attached_to {
                let Some(target) = self
                    .objects
                    .get(&target)
                    .filter(|obj| obj.is_alive() && !obj.status.effectively_dead)
                else {
                    retire.extend(self.objects.handle(id));
                    continue;
                };
                moves.push((id, self.sticky_attachment_position(charge, target)));
            }
            if data.next_ping_frame.is_some_and(|at| frame >= at) {
                pings.push(id);
            }
        }

        for (id, pos) in moves {
            self.set_owned_object_position_with_effects(id, pos, frame, effects);
            #[cfg(test)]
            {
                let ticks = &mut self.observations.combat.sticky_bomb_follow_ticks;
                *ticks = ticks.saturating_add(1);
            }
        }
        for id in pings {
            let Some(data) = self.mine_data_mut(id) else {
                continue;
            };
            data.next_ping_frame = Some(frame.saturating_add(UNIT_BOMB_PING_FRAMES));
            self.queue_resolved_per_unit_sound(id, UNIT_BOMB_PING_AUDIO, true, false, None, 140);
        }
        for charge in retire {
            if self.objects.resolve(&charge).is_none() {
                continue;
            }
            #[cfg(test)]
            {
                let deaths = &mut self.observations.combat.sticky_bomb_target_deaths;
                *deaths = deaths.saturating_add(1);
            }
            self.destroy_object_with_effects(charge.id(), effects)?;
        }
        Ok(())
    }

    fn capture_booby_plant_xy(&mut self) {
        let snaps: Vec<(ObjectId, ObjectId)> = self
            .weapons
            .bombs
            .booby_trap
            .plants()
            .filter_map(|p| Some((p.structure_id, p.charge_object_id?)))
            .collect();
        for (sid, cid) in snaps {
            if let Some(pos) = self.objects.get(&cid).map(|o| o.get_position()) {
                self.weapons
                    .bombs
                    .booby_trap
                    .capture_plant_xy_if_unset(sid, pos.x, pos.z);
            }
        }
    }

    fn restore_booby_plant_xy_and_ping_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let tree_move_frame = self.timing.frame;
        use crate::game_logic::host_mines::{UNIT_BOMB_PING_AUDIO, UNIT_BOMB_PING_FRAMES};
        let frame = self.timing.frame;
        let jobs: Vec<(ObjectId, ObjectId)> = self
            .weapons
            .bombs
            .booby_trap
            .plants()
            .filter_map(|p| Some((p.structure_id, p.charge_object_id?)))
            .collect();
        for (sid, cid) in jobs {
            let ground_y = self
                .objects
                .get(&cid)
                .map(|o| {
                    self.terrain_ground_height_at(o.get_position())
                        .unwrap_or(0.0)
                })
                .unwrap_or(0.0);
            if let Some(pos) = self
                .weapons
                .bombs
                .booby_trap
                .immobile_follow_pos(sid, ground_y)
            {
                self.set_owned_object_position_with_effects(cid, pos, tree_move_frame, effects);
            }
        }
        let ping_ids: Vec<(ObjectId, ObjectId, u32)> = self
            .weapons
            .bombs
            .booby_trap
            .plants()
            .filter_map(|p| Some((p.structure_id, p.charge_object_id?, p.next_ping_frame?)))
            .collect();
        let mut due = Vec::new();
        for (sid, cid, at) in ping_ids {
            if frame < at {
                continue;
            }
            if let Some(pos) = self.objects.get(&cid).map(|o| o.get_position()) {
                due.push((sid, cid, pos));
            }
        }
        for (sid, cid, _pos) in due {
            if let Some(p) = self.weapons.bombs.booby_trap.plant_mut(sid) {
                p.next_ping_frame = Some(frame.saturating_add(UNIT_BOMB_PING_FRAMES));
            }
            self.queue_resolved_per_unit_sound(cid, UNIT_BOMB_PING_AUDIO, true, false, None, 140);
        }
    }

    /// RemoteC4Charge expires with its planter. Timed charges persist.
    pub(in crate::game_logic) fn cleanup_remote_charges_when_owner_dies_with_effects(
        &mut self,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let due: Vec<_> = self
            .objects
            .registered()
            .filter_map(|(&id, obj)| {
                let planter = obj.remote_charge_planter()?;
                if self.objects.get(&planter).is_some_and(|owner| {
                    owner.is_alive() && !owner.status.destroyed && !owner.status.effectively_dead
                }) {
                    return None;
                }
                self.objects.handle(id)
            })
            .collect();
        for charge in due {
            let Some(obj) = self.objects.resolve_mut(&charge) else {
                continue;
            };
            obj.internal_change_health(-obj.active_body_ledger.health.current);
            obj.status.destroyed = true;
            obj.status.effectively_dead = true;
            if let Some(data) = obj.effects.mine_data.as_mut() {
                data.detonated = true;
            }
            self.mark_object_for_destruction_with_effects(charge.id(), None, effects)?;
        }
        Ok(())
    }

    /// C++ MinefieldBehavior::update producer-death drain + AutoHeal + onDamage virtual sync.
    fn update_land_mine_regen_and_virtual_with_effects(
        &mut self,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::host_mines::{HostMineKind, MINE_CREATOR_DEATH_CHECK_FRAMES};
        let frame = self.timing.frame;
        let pads: Vec<_> = self
            .objects
            .registered()
            .filter_map(|(id, obj)| {
                let data = obj.effects.mine_data.as_ref()?;
                if data.detonated
                    || !matches!(data.kind, HostMineKind::LandMine)
                    || (!obj.is_alive() && !data.defers_lethal_body_destroy())
                {
                    return None;
                }
                self.objects.handle(*id)
            })
            .collect();
        for pad in pads {
            let id = pad.id();
            let Some(obj) = self.objects.resolve(&pad) else {
                continue;
            };
            let Some(data) = obj.effects.mine_data.as_ref() else {
                continue;
            };
            let check_creator = data.regenerates
                && data.stops_regen_after_creator_dies
                && frame >= data.next_death_check_frame;
            let producer_dead = check_creator
                && data
                    .producer_id
                    .or(obj.work.producer_id)
                    .is_some_and(|producer| {
                        self.objects
                            .get(&producer)
                            .is_none_or(|object| object.status.effectively_dead)
                    });
            let (amount, draining, needs_sync) = {
                let Some(obj) = self.objects.resolve_mut(&pad) else {
                    continue;
                };
                let health = obj.active_body_ledger.health.current;
                let max_health = obj
                    .active_body_ledger
                    .health
                    .maximum
                    .max(obj.active_body_ledger.max_health)
                    .max(1.0);
                let Some(data) = obj.effects.mine_data.as_mut() else {
                    continue;
                };
                if check_creator {
                    data.next_death_check_frame =
                        frame.saturating_add(MINE_CREATOR_DEATH_CHECK_FRAMES);
                    if producer_dead {
                        data.note_producer_dead(frame);
                        if let Some(auto_heal) = obj.condition.healing.default_auto_heal.as_mut() {
                            auto_heal.stopped = true;
                            auto_heal.pending_damage = false;
                        }
                    }
                }
                let amount = if data.draining {
                    data.drain_health_amount(max_health)
                } else {
                    data.tick_regen_auto_heal(frame, health, max_health) - health
                };
                let needs_sync = data
                    .last_synced_health
                    .is_none_or(|last| (last - health).abs() >= 1e-4);
                (amount, data.draining, needs_sync)
            };
            if amount > 0.0 {
                if !draining {
                    // CPP AutoHealBehavior284: direct healing, self benefactor.
                    self.apply_owned_healing_with_effects(id, amount, Some(id), effects)?;
                } else {
                    self.apply_settled_damage_owned_with_effects(
                        id,
                        amount,
                        Some(id),
                        crate::game_logic::combat::DamageType::Unresistable,
                        crate::game_logic::host_usa_pilot::HostDeathType::Normal,
                        None,
                        effects,
                    )?;
                }
            }
            // Finish this pad's real onHealing/onDamage callback before the
            // next actor. No batch of synthetic HP or delayed virtual blasts.
            if (amount > 0.0 || needs_sync) && self.objects.resolve(&pad).is_some() {
                self.synchronize_mine_body_owned_with_effects(
                    id,
                    amount > 0.0 && !draining,
                    amount > 0.0 && draining,
                    effects,
                )?;
            }
        }
        self.drain_masked_object_selection();
        Ok(())
    }

    /// Advance mines and demo traps: disarm, proximity scans, and timed detonation.
    pub fn update_mines_and_demo_traps(&mut self) -> generals_sim::GameLogicResult<()> {
        self.update_mines_and_demo_traps_with_effects(&mut Default::default())
    }

    pub(crate) fn update_mines_and_demo_traps_with_effects(
        &mut self,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.update_land_mine_scoot_with_effects(effects);
        self.update_land_mine_regen_and_virtual_with_effects(effects)?;
        self.update_sticky_bomb_attachments_with_effects(effects)?;
        self.capture_booby_plant_xy();
        self.update_booby_trap_special_attachments_with_effects(effects);
        self.restore_booby_plant_xy_and_ping_with_effects(effects);
        self.cleanup_remote_charges_when_owner_dies_with_effects(effects)?;

        let mut actions = MineActions::default();
        let sites = self.collect_mine_sites(&mut actions);
        let actors = self.collect_mine_actors(&sites);
        let clearing = self.resolve_mine_clearance(&sites, actors.orders, &mut actions);
        self.scan_mine_contacts(&sites, &actors.victims, &clearing, &mut actions);
        self.apply_mine_actions(actions, effects)
    }
}

use crate::game_logic::host_mines as mines;
use crate::game_logic::host_types::{host_distance_2d_xz, host_in_radius_2d};
use crate::game_logic::weapon_bootstrap::host_weapon_is_disarm_damage;

#[derive(Clone, Copy)]
enum MineTrigger {
    Inert,
    Detonate(HostMineDetonateReason),
    Scan,
}

impl MineTrigger {
    fn for_frame(data: &HostMineData, building: bool, frame: u32) -> Self {
        // Admitted traps have their own ScanRate countdown and partition query.
        if building
            || data.is_scooting()
            || (data.kind == HostMineKind::DemoTrap && data.authored_demo_trap.is_some())
        {
            Self::Inert
        } else if data.detonate_at_frame.is_some_and(|at| frame >= at) {
            Self::Detonate(HostMineDetonateReason::Timed)
        } else if data.demo_trap_warning_ready(frame) {
            Self::Detonate(HostMineDetonateReason::Proximity)
        } else if data.demo_trap_warning_armed()
            || !data.proximity_enabled
            || data.trigger_range <= 0.0
        {
            Self::Inert
        } else {
            Self::Scan
        }
    }
}

struct MineSite {
    id: ObjectId,
    team: Team,
    position: Vec3,
    radius: f32,
    land: bool,
    clearable: bool,
    trigger: MineTrigger,
}

impl MineSite {
    fn in_range(&self, point: Vec3, radius: f32) -> bool {
        host_in_radius_2d(
            (self.position.x, self.position.z),
            (point.x, point.z),
            radius,
        )
    }

    fn touches(&self, victim: &MineVictim) -> bool {
        if self.land {
            mines::land_mine_geometry_contacts(
                self.position,
                self.radius,
                victim.position,
                victim.radius,
            )
        } else {
            self.in_range(victim.position, self.radius)
        }
    }
}

struct MineVictim {
    id: ObjectId,
    position: Vec3,
    radius: f32,
    infantry: bool,
    dozer: bool,
}

struct MineClearOrder {
    mine: ObjectId,
    clearer: ObjectId,
    step: MineClearStep,
}

enum MineClearStep {
    Approach(Vec3),
    Disarm { delay: u32 },
}

#[derive(Default)]
struct MineActors {
    orders: Vec<MineClearOrder>,
    victims: Vec<MineVictim>,
}

#[derive(Default)]
struct MineActions {
    authored_traps: Vec<ActorHandle>,
    clears: Vec<(ActorHandle, ActorHandle)>,
    approaches: Vec<(ActorHandle, Vec3)>,
    trips: Vec<(ActorHandle, Vec3)>,
    detonations: Vec<(ActorHandle, HostMineDetonateReason)>,
}

impl MineActions {
    fn clearing(&self, mine: ObjectId) -> bool {
        self.clears.iter().any(|(actor, _)| actor.id() == mine)
    }
}

fn mine_clear_order(
    sites: &[MineSite],
    clearer: ObjectId,
    obj: &Object,
    worker: bool,
) -> Option<MineClearOrder> {
    if matches!(
        obj.ai_state(),
        AIState::Constructing
            | AIState::Repairing
            | AIState::Gathering
            | AIState::ReturningResources
            | AIState::Entering
            | AIState::Docking
            | AIState::Capturing
            | AIState::SpecialAbility
    ) {
        return None;
    }
    let pos = obj.get_position();
    // Match the XZ selector's rounded distance and first registered tie break.
    let mut best: Option<(&MineSite, f32)> = None;
    for site in sites
        .iter()
        .filter(|site| site.clearable && site.team != obj.team)
    {
        let distance = host_distance_2d_xz(pos.x, pos.z, site.position.x, site.position.z);
        if distance > DOZER_MINE_CLEAR_SCAN_RANGE {
            continue;
        }
        if best.is_none_or(|(_, d)| distance < d) {
            best = Some((site, distance));
        }
    }
    let (site, distance) = best?;
    let step = if distance * distance <= DOZER_MINE_CLEAR_RANGE * DOZER_MINE_CLEAR_RANGE {
        MineClearStep::Disarm {
            delay: mines::mine_clear_pre_attack_frames(worker, &obj.identity.template_name),
        }
    } else {
        MineClearStep::Approach(site.position)
    };
    Some(MineClearOrder {
        mine: site.id,
        clearer,
        step,
    })
}

impl GameLogic {
    fn collect_mine_sites(&self, actions: &mut MineActions) -> Vec<MineSite> {
        let mut sites = Vec::new();
        for (&id, obj) in self.objects.registered() {
            let Some(data) = &obj.effects.mine_data else {
                continue;
            };
            if data.authored_demo_trap.is_some() {
                actions.authored_traps.extend(self.objects.handle(id));
            }
            let building = obj.status.under_construction;
            if !obj.is_alive() {
                // Killed traps precede every timed or proximity detonation.
                if data.authored_demo_trap.is_none()
                    && mines::should_detonate_when_killed(
                        data.kind,
                        mines::demo_trap_detonates_when_killed(obj),
                        true,
                        data.detonated,
                        building || obj.status.sold,
                    )
                    && let Some(actor) = self.objects.handle(id)
                {
                    actions
                        .detonations
                        .push((actor, HostMineDetonateReason::Killed));
                }
                continue;
            }
            if !data.is_active() || obj.status.sold {
                continue;
            }
            sites.push(MineSite {
                id,
                team: obj.team,
                position: obj.get_position(),
                radius: data.trigger_range,
                land: data.kind == HostMineKind::LandMine,
                clearable: !building && can_clear_mine_kind(data.kind),
                trigger: MineTrigger::for_frame(data, building, self.timing.frame),
            });
        }
        sites
    }

    fn collect_mine_actors(&self, sites: &[MineSite]) -> MineActors {
        let mut actors = MineActors::default();
        let clear = sites.iter().any(|site| site.clearable);
        let scan = sites
            .iter()
            .any(|site| matches!(site.trigger, MineTrigger::Scan));
        if !clear && !scan {
            return actors;
        }

        for (&id, obj) in self.objects.registered() {
            if obj.effects.mine_data.is_some() || !obj.is_alive() {
                continue;
            }
            let detail = obj.test_weapon_condition(8); // MINE_CLEARING_DETAIL
            let ordered = clear && mines::mine_clear_allowed_for_order(detail);
            let attacking =
                scan && (obj.status.attacking || matches!(obj.ai_state(), AIState::Attacking));
            if !scan && !ordered {
                continue;
            }
            let worker = obj.is_kind_of(KindOf::Worker);
            let clearer =
                (ordered || attacking) && is_mine_clearer(worker, &obj.identity.template_name);
            if ordered
                && clearer
                && let Some(order) = mine_clear_order(sites, id, obj, worker)
            {
                actors.orders.push(order);
            }
            if !scan {
                continue;
            }
            let infantry = obj.is_kind_of(KindOf::Infantry);
            if !(infantry
                || obj.is_kind_of(KindOf::Vehicle)
                || obj.is_kind_of(KindOf::Structure)
                || obj.is_kind_of(KindOf::Attackable))
            {
                continue;
            }
            let disarming = detail
                || (clearer
                    && attacking
                    && obj
                        .weapon_name_for_slot(0)
                        .is_some_and(host_weapon_is_disarm_damage));
            if mines::demo_trap_skips_dozer_disarm_while_attacking(clearer, disarming, attacking) {
                continue;
            }
            let position = obj.get_position();
            if mines::is_above_terrain(position.y, self.terrain_height_at(position).unwrap_or(0.0))
            {
                continue;
            }
            let geom = obj.geometry_info();
            actors.victims.push(MineVictim {
                id,
                position,
                infantry,
                dozer: obj.is_kind_of(KindOf::Dozer),
                radius: mines::victim_mine_collide_radius(
                    geom.authored,
                    geom.bounding_circle_radius(),
                    obj.display.selection_radius,
                ),
            });
        }
        actors
    }

    fn mine_data_mut(&mut self, id: ObjectId) -> Option<&mut HostMineData> {
        self.objects.get_mut(&id)?.effects.mine_data.as_deref_mut()
    }

    fn resolve_mine_clearance(
        &mut self,
        sites: &[MineSite],
        orders: Vec<MineClearOrder>,
        actions: &mut MineActions,
    ) -> Vec<ObjectId> {
        let frame = self.timing.frame;
        let mut windup = Vec::new();
        for MineClearOrder {
            mine,
            clearer,
            step,
        } in orders
        {
            let Some((pad, unit)) = self.objects.handle(mine).zip(self.objects.handle(clearer))
            else {
                continue;
            };
            let Some(data) = self.mine_data_mut(mine) else {
                continue;
            };
            match step {
                MineClearStep::Approach(goal) => {
                    if data.clear_pre_attack_clearer == Some(clearer) {
                        data.reset_clear_pre_attack();
                    }
                    actions.approaches.push((unit, goal));
                }
                MineClearStep::Disarm { delay } => {
                    let ready = data.begin_or_ready_clear_pre_attack(clearer, frame, delay);
                    if actions.clearing(mine) {
                        continue;
                    }
                    if ready {
                        actions.clears.push((pad, unit));
                    } else {
                        windup.push((pad, unit));
                    }
                }
            }
        }
        // Expire before granting. The immunity list is bounded, so ready
        // clearers take priority over windups, followed by approaches.
        for site in sites.iter().filter(|site| site.land) {
            if let Some(data) = self.mine_data_mut(site.id) {
                data.expire_immunes(frame);
            }
        }
        let mut clearing =
            Vec::with_capacity(actions.clears.len() + windup.len() + actions.approaches.len());
        for (mine, unit) in actions.clears.iter().chain(&windup) {
            let clearer = unit.id();
            clearing.push(clearer);
            if let Some(data) = self.mine_data_mut(mine.id())
                && data.kind == HostMineKind::LandMine
            {
                data.grant_immunity(clearer, frame);
            }
        }
        for (unit, goal) in &actions.approaches {
            let clearer = unit.id();
            clearing.push(clearer);
            for site in sites.iter().filter(|site| site.land) {
                if site.in_range(*goal, site.radius.max(DOZER_MINE_CLEAR_SCAN_RANGE))
                    && let Some(data) = self.mine_data_mut(site.id)
                {
                    data.grant_immunity(clearer, frame);
                }
            }
        }
        clearing
    }

    fn scan_mine_contacts(
        &mut self,
        sites: &[MineSite],
        victims: &[MineVictim],
        clearing: &[ObjectId],
        actions: &mut MineActions,
    ) {
        let frame = self.timing.frame;
        for site in sites {
            if actions.clearing(site.id) {
                continue;
            }
            match site.trigger {
                MineTrigger::Inert => continue,
                MineTrigger::Detonate(reason) => {
                    if let Some(pad) = self.objects.handle(site.id) {
                        actions.detonations.push((pad, reason));
                    }
                    continue;
                }
                MineTrigger::Scan => {}
            }
            // Reject distant pairs before resolving owners and player relationships.
            for victim in victims {
                if !site.touches(victim) || self.mine_proximity_skips_friendly(site.id, victim.id) {
                    continue;
                }
                if !site.land {
                    if let Some(pad) = self.objects.handle(site.id) {
                        actions
                            .detonations
                            .push((pad, HostMineDetonateReason::Proximity));
                    }
                    break;
                }
                let Some(data) = self.mine_data_mut(site.id) else {
                    continue;
                };
                if mines::minefield_skips_worker(
                    data.workers_detonate,
                    victim.infantry,
                    victim.dozer,
                ) {
                    continue;
                }
                if clearing.contains(&victim.id) {
                    data.grant_immunity(victim.id, frame);
                    continue;
                }
                if !data.refresh_immune(victim.id, frame)
                    && data.allow_repeat_detonate(victim.id, victim.position)
                {
                    if let Some(pad) = self.objects.handle(site.id) {
                        actions.trips.push((pad, victim.position));
                    }
                    break;
                }
            }
        }
    }

    fn apply_mine_actions(
        &mut self,
        actions: MineActions,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        // Safe clears win. They may change the roster before authored traps run.
        let frame = self.timing.frame;
        let refresh_traps = !actions.clears.is_empty();
        for (mine, clearer) in actions.clears {
            if self.objects.resolve(&mine).is_some() && self.objects.resolve(&clearer).is_some() {
                self.clear_mine_internal_with_effects(mine.id(), clearer.id(), effects)?;
            }
        }
        let traps = if refresh_traps {
            self.objects
                .registered()
                .filter_map(|(&id, obj)| {
                    obj.effects
                        .mine_data
                        .as_ref()?
                        .authored_demo_trap
                        .as_ref()?;
                    self.objects.handle(id)
                })
                .collect()
        } else {
            actions.authored_traps
        };
        self.update_authored_demo_traps(traps, effects)?;
        for (clearer, goal) in actions.approaches {
            let Some(obj) = self.objects.resolve_mut(&clearer) else {
                continue;
            };
            if obj.targeting.target.is_some()
                && !matches!(
                    obj.ai_state(),
                    AIState::Idle | AIState::Moving | AIState::Attacking
                )
            {
                continue;
            }
            obj.set_ai_state(
                AIState::Moving,
                frame,
                &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
            );
            obj.movement.target_position = Some(goal);
            self.feedback
                .movement_events
                .record(frame, clearer.id(), Some(goal.to_array()));
            obj.set_status_moving(true);
        }
        for (mine, position) in actions.trips {
            if self.objects.resolve(&mine).is_some() {
                self.trip_virtual_land_mine_with_effects(mine.id(), position, effects)?;
            }
        }
        for (mine, reason) in actions.detonations {
            if self.objects.resolve(&mine).is_some() {
                self.detonate_mine_internal_with_effects(mine.id(), reason, None, effects)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "virtual_mine_damage_owner_tests.rs"]
mod virtual_mine_damage_owner_tests;
