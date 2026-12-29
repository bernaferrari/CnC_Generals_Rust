//! Mine clearing, detonation and splash.

use super::*;
use crate::game_logic::{
    ActorHandle, ScriptPresentationEffects,
    combat::DamageType,
    host_hero_abilities::horizontal_distance,
    host_mines::{self, HostMineData, HostMineDetonateReason, HostMineKind, MINE_MIN_HEALTH},
    host_usa_pilot::HostDeathType,
};
use generals_sim::GameLogicResult;

/// An authored module owns the blast even when its weapon is explicitly None.
struct Detonator {
    weapon: Option<String>,
}

impl Detonator {
    fn find(mine: &Object, class: &str) -> Option<Self> {
        let definition = mine
            .get_template()
            .modules
            .receiving_object_definition
            .as_deref()?;
        let module = definition
            .behavior_modules
            .iter()
            .find(|module| module.class_name.eq_ignore_ascii_case(class))?;
        let weapon = module
            .attribute("DetonationWeapon")
            .and_then(|value| value.split_whitespace().next())
            .filter(|name| !name.eq_ignore_ascii_case("None"))
            .map(str::to_owned);
        Some(Self { weapon })
    }

    fn fire(
        self,
        world: &mut GameLogic,
        mine: ObjectId,
        position: Vec3,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        if let Some(weapon) = self.weapon {
            world.fire_owned_temporary_weapon_at(mine, &weapon, position, effects)?;
        }
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BlastMode {
    VirtualCharge,
    Final,
}

enum Detonation {
    Remote,
    Demo(Detonator),
    Blast(MineBlast),
}

/// Values fixed at ignition. Damage callbacks may consume the source pad.
struct MineBlast {
    source: ActorHandle,
    trigger: BlastMode,
    position: Vec3,
    team: Team,
    producer: Option<ObjectId>,
    kind: HostMineKind,
    profile: host_mines::DemoTrapProfile,
    damage: f32,
    radius: f32,
    neutron: bool,
    detonator: Option<Detonator>,
}

impl MineBlast {
    fn new(
        source: ActorHandle,
        mine: &Object,
        data: &HostMineData,
        trigger: BlastMode,
        position: Vec3,
    ) -> Self {
        Self {
            source,
            trigger,
            position,
            team: mine.team,
            producer: data.producer_id,
            kind: data.kind,
            profile: data.demo_trap_profile,
            damage: data.detonation_damage,
            radius: data.detonation_radius,
            neutron: data.neutron_blast,
            detonator: Detonator::find(mine, "MinefieldBehavior"),
        }
    }

    // Roster bounds include the authored sphere. Pads without geometry
    // still reach a weapon through their minimum minefield footprint.
    fn search_radius(&self) -> f32 {
        let reach = if self.kind == HostMineKind::DemoTrap {
            self.profile
                .primary_radius()
                .max(self.profile.secondary_radius())
        } else {
            self.radius
        };
        reach + host_mines::LAND_MINE_GEOMETRY_RADIUS
    }

    fn hit(&self, victim: &Object) -> Option<(f32, bool)> {
        if !victim.is_alive()
            || victim.id == self.source.id()
            || (self.trigger == BlastMode::VirtualCharge && Some(victim.id) == self.producer)
            || (self.kind == HostMineKind::LandMine && victim.team == self.team)
        {
            return None;
        }
        let (distance, chain) = match &victim.effects.mine_data {
            Some(pad)
                if pad.kind == HostMineKind::LandMine
                    && !pad.detonated
                    && pad.has_virtual_charge() =>
            {
                // Weapon.cpp:70,1283 measures neighboring pads from the 3D sphere.
                let radius = crate::game_logic::combat::victim_splash_sphere_radius(victim)
                    .max(host_mines::LAND_MINE_GEOMETRY_RADIUS);
                (
                    crate::game_logic::combat::splash_from_bounding_sphere_3d(
                        self.position,
                        victim.get_position(),
                        radius,
                    ),
                    true,
                )
            }
            Some(_) => return None,
            None => (
                horizontal_distance(victim.get_position(), self.position),
                false,
            ),
        };
        let damage = if self.kind == HostMineKind::DemoTrap {
            host_mines::demo_trap_damage_at(self.profile, distance)
        } else {
            host_mines::damage_at_distance(self.damage, self.radius, distance)
        };
        (damage > 0.).then_some((damage, chain))
    }
}

impl GameLogic {
    #[cfg(test)]
    /// Safely disarm/clear a residual mine without detonation or area damage.
    /// C++ Weapon DAMAGE_DISARM → LandMineInterface::disarm / destroyObject residual.
    /// Demo traps (KINDOF_DEMOTRAP) are disarmed the same way — no explosion.
    pub fn clear_mine_internal(
        &mut self,
        mine_id: ObjectId,
        clearer_id: ObjectId,
    ) -> GameLogicResult<bool> {
        self.clear_mine_internal_with_effects(mine_id, clearer_id, &mut Default::default())
    }

    pub(crate) fn clear_mine_internal_with_effects(
        &mut self,
        mine_id: ObjectId,
        clearer_id: ObjectId,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<bool> {
        use crate::game_logic::host_mines::{MINE_CLEARED_AUDIO, can_clear_mine_kind};

        let Some(mine) = self.objects.get(&mine_id) else {
            return Ok(false);
        };
        if !mine.is_alive() {
            return Ok(false);
        }
        let Some(data) = mine.effects.mine_data.as_ref() else {
            return Ok(false);
        };
        if data.detonated || !can_clear_mine_kind(data.kind) {
            return Ok(false);
        }
        let clearer = self.objects.handle(clearer_id);
        if clearer
            .as_ref()
            .and_then(|actor| self.objects.resolve(actor))
            .is_some_and(|actor| actor.team == mine.team)
        {
            return Ok(false);
        }
        let mine_pos = mine.get_position();
        let keep_regen_pad = data.regenerates && data.kind == HostMineKind::LandMine;
        if keep_regen_pad {
            let amount = mine.active_body_ledger.health.current - MINE_MIN_HEALTH;
            let Some(pad) = self.objects.handle(mine_id) else {
                return Ok(false);
            };
            self.apply_guarded_mine_body_drain_with_effects(&pad, amount, effects)?;
            // Disarm resets the count after the guarded damage callback.
            if let Some(data) = self
                .objects
                .resolve_mut(&pad)
                .and_then(|obj| obj.effects.mine_data.as_mut())
            {
                data.disarm_regenerating_pad();
            }
            self.publish_mine_pad(&pad);
        } else if let Some(data) = self.mine_data_mut(mine_id) {
            data.detonated = true;
            data.proximity_enabled = false;
            data.detonate_at_frame = None;
            self.admit_object_drawable_deselection(mine_id);
        }
        #[cfg(test)]
        {
            self.observations.support.mine_clears =
                self.observations.support.mine_clears.saturating_add(1);
        }

        self.queue_audio_event(
            AudioEventRequest::new(MINE_CLEARED_AUDIO)
                .with_object(mine_id)
                .with_position(mine_pos)
                .with_priority(160),
        );

        if !keep_regen_pad {
            self.mark_object_for_destruction_with_effects(mine_id, None, effects)?;
        }

        if let Some(clearer) = clearer
            .as_ref()
            .and_then(|actor| self.objects.resolve_mut(actor))
        {
            if clearer.targeting.target == Some(mine_id) {
                clearer.targeting.target = None;
            }
            if matches!(clearer.ai_state(), AIState::Attacking | AIState::Moving) {
                clearer.set_ai_state(
                    AIState::Idle,
                    self.timing.frame,
                    &mut crate::game_logic::ObjectAudio::queue(&mut self.queued_audio_events),
                );
                clearer.movement.target_position = None;
                clearer.set_status_moving(false);
                clearer.set_status_attacking(false);
            }
        }

        Ok(true)
    }

    pub(in super::super::super) fn detonate_mine_internal_with_effects(
        &mut self,
        mine_id: ObjectId,
        reason: HostMineDetonateReason,
        blast_at: Option<Vec3>,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<bool> {
        let Some(source) = self.objects.handle(mine_id) else {
            return Ok(false);
        };
        let Some(mine) = self.objects.resolve(&source) else {
            return Ok(false);
        };
        let Some(data) = mine.effects.mine_data.as_ref() else {
            return Ok(false);
        };
        // The final charge may still fire on a zero-health pad.
        if mine.status.sold
            || mine.status.under_construction
            || data.detonated
            || (!mine.is_alive()
                && reason != HostMineDetonateReason::Killed
                && data.kind != HostMineKind::LandMine)
        {
            return Ok(false);
        }

        let position = mine.get_position();
        let demo = (data.kind == HostMineKind::DemoTrap)
            .then(|| Detonator::find(mine, "DemoTrapUpdate"))
            .flatten();
        let plan = match (data.kind, demo) {
            (HostMineKind::RemoteDemoCharge, _) => Detonation::Remote,
            (_, Some(module)) => Detonation::Demo(module),
            (HostMineKind::DemoTrap, None)
                if reason != HostMineDetonateReason::Manual
                    && !data.demo_trap_warning_ready(self.timing.frame) =>
            {
                let frame = self.timing.frame;
                if let Some(data) = self.mine_data_mut(mine_id) {
                    data.arm_demo_trap_warning(frame);
                }
                self.mine_impact(mine_id, position, host_mines::DEMO_TRAP_WARNING_AUDIO, 180);
                return Ok(true);
            }
            _ => Detonation::Blast(MineBlast::new(
                source.clone(),
                mine,
                data,
                BlastMode::Final,
                blast_at.unwrap_or(position),
            )),
        };
        // Latch before any callbacks can detonate the same object again.
        let Some(data) = self.mine_data_mut(mine_id) else {
            return Ok(false);
        };
        data.detonated = true;
        match plan {
            Detonation::Remote => {
                // StickyBombUpdate delegates the explosion and delay to SlowDeath.
                if !self.kill_detonated_charge(mine_id, effects)? {
                    return Ok(false);
                }
                self.count_mine_detonation(reason);
            }
            Detonation::Demo(module) => {
                // DemoTrapUpdate.cpp:240-251 fires at the trap and kills it in the same frame.
                self.count_mine_detonation(reason);
                module.fire(self, mine_id, position, effects)?;
                if self.objects.resolve(&source).is_some() {
                    self.kill_detonated_charge(mine_id, effects)?;
                }
            }
            Detonation::Blast(blast) => {
                self.count_mine_detonation(reason);
                self.resolve_mine_blast(blast, effects)?;
            }
        }
        Ok(true)
    }

    fn kill_detonated_charge(
        &mut self,
        id: ObjectId,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<bool> {
        Ok(self
            .apply_owned_kill_with_effects(
                id,
                DamageType::Unresistable,
                HostDeathType::Normal,
                effects,
            )?
            .is_some())
    }

    fn count_mine_detonation(&mut self, reason: HostMineDetonateReason) {
        let count = match reason {
            #[cfg(test)]
            HostMineDetonateReason::Proximity => {
                &mut self.observations.support.mine_proximity_detonations
            }
            #[cfg(test)]
            HostMineDetonateReason::Timed => &mut self.observations.support.mine_timed_detonations,
            #[cfg(not(test))]
            HostMineDetonateReason::Proximity | HostMineDetonateReason::Timed => return,
            HostMineDetonateReason::Killed | HostMineDetonateReason::Manual => {
                &mut self.weapons.warheads.mine_manual_detonations
            }
        };
        *count = count.saturating_add(1);
    }

    fn mine_impact(&mut self, id: ObjectId, position: Vec3, sound: &'static str, priority: u8) {
        self.queue_audio_event(
            AudioEventRequest::new(sound)
                .with_object(id)
                .with_position(position)
                .with_priority(priority),
        );
        self.weapons.combat_particles.spawn(
            CombatParticleKind::WeaponImpact,
            position,
            self.timing.frame,
            Some(id),
            None,
        );
    }

    /// MinefieldBehavior.cpp:251-292 fires synchronously before spending a
    /// charge, so a neighboring onDamage can re-enter the original pad.
    pub(super) fn trip_virtual_land_mine_with_effects(
        &mut self,
        mine_id: ObjectId,
        victim_pos: Vec3,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<bool> {
        let Some(source) = self.objects.handle(mine_id) else {
            return Ok(false);
        };
        let Some(mine) = self.objects.resolve(&source) else {
            return Ok(false);
        };
        let Some(data) = mine.effects.mine_data.as_ref() else {
            return Ok(false);
        };
        if data.kind != HostMineKind::LandMine
            || !data.is_active()
            || (!mine.is_alive() && !data.defers_lethal_body_destroy())
        {
            return Ok(false);
        }
        let position = host_mines::clip_point_to_mine_footprint(
            mine.get_position(),
            victim_pos,
            host_mines::LAND_MINE_GEOMETRY_RADIUS,
        );
        let blast = MineBlast::new(
            source.clone(),
            mine,
            data,
            BlastMode::VirtualCharge,
            position,
        );
        self.count_mine_detonation(HostMineDetonateReason::Proximity);
        self.resolve_mine_blast(blast, effects)?;

        let Some(pad) = self.objects.resolve_mut(&source) else {
            return Ok(true);
        };
        let Some(data) = pad.effects.mine_data.as_mut() else {
            return Ok(false);
        };
        if data.consume_virtual_mine() {
            // Direct retirement must not inflict a second lethal body hit.
            self.destroy_object_with_effects(mine_id, effects)?;
        } else {
            let health = &pad.active_body_ledger.health;
            let desired = (data.virtual_health_fraction() * health.maximum).max(MINE_MIN_HEALTH);
            let drain = health.current - desired;
            self.apply_guarded_mine_body_drain_with_effects(&source, drain, effects)?;
        }
        self.publish_mine_pad(&source);
        Ok(true)
    }

    fn resolve_mine_blast(
        &mut self,
        mut blast: MineBlast,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        let id = blast.source.id();
        let authored = blast.detonator.is_some();
        let killed = if let Some(module) = blast.detonator.take() {
            module.fire(self, id, blast.position, effects)?;
            Vec::new()
        } else if blast.neutron {
            let killed = self.apply_neutron_mine_blast(&blast);
            if blast.trigger == BlastMode::VirtualCharge {
                self.dispatch_fx_list_at_host_position_with_effects(
                    "Neutron_WeaponFX_Mine",
                    blast.position,
                    effects,
                );
            }
            killed
        } else {
            self.damage_mine_victims(&blast, effects)?
        };
        if blast.kind == HostMineKind::DemoTrap && blast.profile.spawns_poison() {
            self.weapons.contamination.toxin_tractor.spawn_medium_field(
                id,
                blast.team,
                blast.position,
                self.timing.frame,
                blast.profile.poison_anthrax_tier(),
            );
        }
        if !authored {
            self.mine_impact(id, blast.position, blast.kind.detonate_audio(), 190);
        }
        if blast.trigger == BlastMode::Final && self.objects.resolve(&blast.source).is_some() {
            self.mark_object_for_destruction_with_effects(
                id,
                blast.producer.map(|_| blast.team),
                effects,
            )?;
        }
        for actor in killed {
            if self.objects.resolve(&actor).is_none() {
                continue;
            }
            if self.objects.resolve(&blast.source).is_some() {
                self.award_score_the_kill_experience_with_effects_and_interpreter(
                    id,
                    actor.id(),
                    None,
                    effects,
                )?;
            }
            if self.objects.resolve(&actor).is_some() {
                self.mark_object_for_destruction_with_effects(
                    actor.id(),
                    Some(blast.team),
                    effects,
                )?;
            }
        }
        Ok(())
    }

    fn damage_mine_victims(
        &mut self,
        blast: &MineBlast,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<Vec<ActorHandle>> {
        let mut killed = Vec::new();
        let mut deferred = Vec::new();
        let damage_type = if blast.kind == HostMineKind::LandMine {
            DamageType::LandMine
        } else {
            DamageType::Explosive
        };
        let death = HostDeathType::from_host_damage_type(damage_type);
        let victims: Vec<_> = self
            .objects
            .splash_candidates(blast.position, blast.search_radius(), None)
            .into_iter()
            .filter_map(|id| self.objects.handle(id))
            .collect();
        for actor in victims {
            let Some((amount, chain)) = self
                .objects
                .resolve(&actor)
                .and_then(|victim| blast.hit(victim))
            else {
                continue;
            };
            let source = self.objects.resolve(&blast.source).map(|obj| obj.id);
            let lethal = self.apply_settled_damage_owned_with_effects(
                actor.id(),
                amount,
                source,
                damage_type,
                death,
                None,
                effects,
            )?;
            if chain {
                // Virtual charges complete each neighboring onDamage inline.
                // A final explosion settles all direct hits before chaining.
                if blast.trigger == BlastMode::Final {
                    deferred.push(actor);
                } else if self.objects.resolve(&actor).is_some() {
                    self.synchronize_mine_body_owned_with_effects(
                        actor.id(),
                        false,
                        false,
                        effects,
                    )?;
                }
            } else if lethal {
                killed.push(actor);
            }
        }
        for pad in deferred {
            if self.objects.resolve(&pad).is_some() {
                self.synchronize_mine_body_owned_with_effects(pad.id(), false, false, effects)?;
            }
        }
        Ok(killed)
    }

    fn apply_neutron_mine_blast(&mut self, blast: &MineBlast) -> Vec<ActorHandle> {
        use host_mines::{
            NEUTRON_MINE_BLAST_RADIUS, NeutronMineVictimEffect, neutron_mine_victim_effect,
        };
        let mut killed = Vec::new();
        let mut passengers = Vec::new();
        for id in self
            .objects
            .splash_candidates(blast.position, NEUTRON_MINE_BLAST_RADIUS, None)
        {
            let Some(victim) = self.objects.get(&id) else {
                continue;
            };
            if !victim.is_alive() || victim.effects.mine_data.is_some() {
                continue;
            }
            let pos = victim.get_position();
            let distance = horizontal_distance(pos, blast.position);
            if distance > NEUTRON_MINE_BLAST_RADIUS {
                continue;
            }
            let airborne = victim.status.airborne_target
                || host_mines::is_above_terrain(pos.y, self.terrain_height_at(pos).unwrap_or(0.0));
            let effect = neutron_mine_victim_effect(
                distance,
                victim.team == blast.team,
                airborne,
                victim.is_kind_of(KindOf::Infantry),
                victim.is_kind_of(KindOf::Vehicle),
                victim.is_kind_of(KindOf::Drone),
                crate::game_logic::host_types::host_contains_ascii_ci(
                    &victim.identity.template_name,
                    "bike",
                ),
            );
            if matches!(effect, NeutronMineVictimEffect::None) {
                continue;
            }
            passengers.extend_from_slice(victim.contained_unit_ids());
            if matches!(effect, NeutronMineVictimEffect::UnmanVehicle) {
                if let Some(victim) = self.objects.get_mut(&id) {
                    victim.set_status_disabled_unmanned(true);
                    victim.team = Team::Neutral;
                }
                self.admit_host_radar_disabled_edges(id);
            } else {
                killed.extend(self.objects.handle(id));
            }
        }
        killed.extend(
            passengers
                .into_iter()
                .filter(|id| self.objects.get(id).is_some_and(Object::is_alive))
                .filter_map(|id| self.objects.handle(id)),
        );
        killed
    }

    /// C++ `Object::getRelationship`. DemoTrap: ENEMIES only.
    /// Land mines: DetonatedBy ENEMIES | NEUTRAL (ctor default).
    pub(super) fn mine_proximity_skips_friendly(
        &self,
        mine_id: ObjectId,
        victim_id: ObjectId,
    ) -> bool {
        use crate::game_logic::host_mines::{
            HostMineKind, demo_trap_proximity_requires_enemies, land_mine_proximity_trips,
        };
        use game_engine::common::game_common::Relationship;

        let Some(mine) = self.objects.get(&mine_id) else {
            return true;
        };
        let Some(victim) = self.objects.get(&victim_id) else {
            return true;
        };
        let rel = match (
            self.player_owner_for_host_object(mine),
            self.player_owner_for_host_object(victim),
        ) {
            (Some(mine_owner), Some(victim_owner)) => {
                self.player_relationship(mine_owner, victim_owner)
            }
            _ => {
                if victim.team == mine.team {
                    Relationship::Allies
                } else if victim.team == Team::Neutral || mine.team == Team::Neutral {
                    Relationship::Neutral
                } else {
                    Relationship::Enemies
                }
            }
        };
        let is_land = mine
            .effects
            .mine_data
            .as_ref()
            .is_some_and(|md| matches!(md.kind, HostMineKind::LandMine));
        if is_land {
            !land_mine_proximity_trips(rel == Relationship::Enemies, rel == Relationship::Neutral)
        } else {
            !demo_trap_proximity_requires_enemies(rel == Relationship::Enemies)
        }
    }
}
