//! Microwave Tank building subdual beam and emitter field.
use super::*;
use crate::game_logic::{
    ActorHandle, Object, Role, ScriptPresentationEffects, combat::DamageType, host_microwave::*,
    host_usa_pilot::HostDeathType, host_weapon_laser::WeaponLaserBeam,
};
use generals_sim::GameLogicResult;

struct MicrowaveLink {
    source: ActorHandle,
    target: ActorHandle,
}

fn is_building(target: &Object) -> bool {
    target.is_kind_of(KindOf::Structure) || target.identity.object_type == ObjectType::Building
}

impl GameLogic {
    fn microwave_tanks(&self) -> impl Iterator<Item = &Object> {
        self.objects.registered_values().filter(|obj| {
            let disabled = &obj.status.disabled;
            obj.plays(Role::MicrowaveTank)
                && obj.is_alive()
                && !obj.unfinished_for_targeting()
                && !disabled.unmanned
                && !disabled.hacked
                && !disabled.emp
                && !disabled.subdued
        })
    }

    fn microwave_disable_link(&self, source: &Object) -> Option<MicrowaveLink> {
        if !source.status.attacking {
            return None;
        }
        let target = self.objects.get(&source.targeting.target?)?;
        let from = source.get_position();
        let to = target.get_position();
        if !in_microwave_range_2d((from.x, from.z), (to.x, to.z), HOST_MICROWAVE_DISABLE_RANGE) {
            return None;
        }
        let relation = Affiliation::team_of(target).towards(self, Affiliation::team_of(source));
        let hostile = is_microwave_hostile_team(
            source.team == Team::Neutral,
            relation == Relationship::Allies,
            relation == Relationship::Neutral,
        );
        if !is_legal_microwave_disable_target(
            is_building(target),
            target.is_alive(),
            hostile,
            target.status.under_construction,
        ) {
            return None;
        }
        Some(MicrowaveLink {
            source: self.objects.handle(source.id)?,
            target: self.objects.handle(target.id)?,
        })
    }

    #[cfg(test)]
    pub fn update_microwave_disable(&mut self) -> GameLogicResult<()> {
        self.update_microwave_disable_with_effects(&mut Default::default())
    }

    pub(crate) fn update_microwave_disable_with_effects(
        &mut self,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        let links: Vec<_> = self
            .microwave_tanks()
            .filter_map(|source| self.microwave_disable_link(source))
            .collect();
        let mut sound = None;
        if self
            .timing
            .frame
            .is_multiple_of(HOST_MICROWAVE_DELAY_FRAMES)
        {
            // One subdual pulse per building in first-source order, one beam
            // per legal source. Never use hash iteration for damage callbacks.
            let mut seen = std::collections::HashSet::new();
            for link in &links {
                if seen.insert(link.target.id())
                    && let Some(pos) = self.microwave_pulse(&link.target, effects)?
                {
                    sound.get_or_insert(pos);
                }
            }
        }
        // SubdualDamageHelper keeps healing after the beam stops.
        let disabled = self
            .objects
            .registered_values()
            .filter(|o| o.status.disabled.subdued && o.is_alive())
            .count();
        self.weapons
            .warheads
            .microwaves
            .set_currently_disabled(disabled as u32);
        for link in links {
            self.emit_microwave_beam(link, effects);
        }
        if let Some(pos) = sound {
            self.queue_audio_event(
                AudioEventRequest::new(MICROWAVE_DISABLE_AUDIO)
                    .with_position(pos)
                    .with_priority(140),
            );
        }
        Ok(())
    }

    // ActiveBody.cpp:471-487,1292-1294. Return a sound position only for a new disable.
    fn microwave_pulse(
        &mut self,
        actor: &ActorHandle,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<Option<glam::Vec3>> {
        let Some(target) = self.objects.resolve_mut(actor).filter(|o| o.is_alive()) else {
            return Ok(None);
        };
        let ledger = &mut target.active_body_ledger;
        seed_microwave_subdual_if_unauthored(
            &mut ledger.subdual_damage_cap,
            &mut ledger.subdual_heal_rate_frames,
            &mut ledger.subdual_heal_amount,
            ledger.health.maximum.max(ledger.max_health),
        );
        let was_disabled = target.is_subdued();
        let pos = target.get_position();
        self.apply_settled_damage_owned_with_effects(
            actor.id(),
            HOST_MICROWAVE_SUBDUAL_PULSE,
            None,
            DamageType::SubdualBuilding,
            HostDeathType::from_host_damage_type(DamageType::SubdualBuilding),
            None,
            effects,
        )?;
        let registry = &mut self.weapons.warheads.microwaves;
        registry.record_disable_weapon_pulse();
        if self.objects.resolve(actor).is_none_or(|o| !o.is_subdued()) {
            return Ok(None);
        }
        if was_disabled {
            registry.record_disable_refresh();
            Ok(None)
        } else {
            registry.record_disable_grant();
            Ok(Some(pos))
        }
    }

    fn emit_microwave_beam(
        &mut self,
        link: MicrowaveLink,
        effects: &mut ScriptPresentationEffects<'_>,
    ) {
        let Some(source) = self.objects.resolve(&link.source).filter(|o| o.is_alive()) else {
            return;
        };
        let Some(target) = self.objects.resolve(&link.target).filter(|o| o.is_alive()) else {
            return;
        };
        // Weapon.cpp:2418 creates the laser for this source/victim pair.
        let from = source.get_position() + glam::Vec3::Y * 8.;
        let to = target.get_position() + glam::Vec3::Y * 5.;
        self.spawn_weapon_laser_beam_object_with_effects(
            HOST_MICROWAVE_LASER_NAME,
            link.source.id(),
            Some(link.target.id()),
            from,
            to,
            effects,
        );
        self.weapons
            .weapon_fire
            .weapon_lasers
            .push(WeaponLaserBeam::with_bone(
                HOST_MICROWAVE_LASER_NAME,
                HOST_MICROWAVE_LASER_BONE,
                link.source.id(),
                Some(link.target.id()),
                from.into(),
                to.into(),
                self.timing.frame,
            ));
        self.weapons.warheads.microwaves.record_laser_beam();
    }

    #[cfg(test)]
    pub fn update_microwave_emitter_field(&mut self) -> GameLogicResult<()> {
        self.update_microwave_emitter_field_with_effects(&mut Default::default())
    }

    /// Freeze membership and damage before callbacks, in emitter then victim order.
    fn microwave_field_hits(&mut self) -> Vec<(MicrowaveLink, f32)> {
        let sources: Vec<_> = self
            .microwave_tanks()
            .map(|o| (o.id, o.get_position()))
            .collect();
        let mut hits = Vec::new();
        for (id, pos) in sources {
            let candidates =
                self.objects
                    .splash_candidates(pos, HOST_MICROWAVE_EMITTER_RADIUS, None);
            let Some(source) = self.objects.handle(id) else {
                continue;
            };
            let Some(tank) = self.objects.resolve(&source) else {
                continue;
            };
            for victim in candidates {
                if id == victim {
                    continue;
                }
                let Some(target) = self.objects.get(&victim) else {
                    continue;
                };
                let distance = crate::game_logic::host_hero_abilities::horizontal_distance(
                    pos,
                    target.get_position(),
                );
                let damage = microwave_emitter_damage_at(distance);
                if damage <= 0. {
                    continue;
                }
                let airborne = target.is_kind_of(KindOf::Aircraft)
                    || target.identity.object_type == ObjectType::Aircraft;
                let relation =
                    Affiliation::team_of(target).towards(self, Affiliation::team_of(tank));
                if is_legal_microwave_emitter_target(
                    target.is_alive(),
                    airborne,
                    is_building(target),
                    relation == Relationship::Allies,
                    relation == Relationship::Neutral,
                ) && let Some(target) = self.objects.handle(victim)
                {
                    hits.push((
                        MicrowaveLink {
                            source: source.clone(),
                            target,
                        },
                        damage,
                    ));
                }
            }
        }
        hits
    }

    pub(crate) fn update_microwave_emitter_field_with_effects(
        &mut self,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        if !self
            .timing
            .frame
            .is_multiple_of(HOST_MICROWAVE_EMITTER_DELAY_FRAMES)
        {
            return Ok(());
        }
        let mut destroyed = Vec::new();
        let mut sound = None;
        let mut applications = 0u32;
        for (link, amount) in self.microwave_field_hits() {
            let Some(victim) = self.objects.resolve(&link.target).filter(|o| o.is_alive()) else {
                continue;
            };
            sound = Some(victim.get_position());
            let source = self.objects.resolve(&link.source).map(|o| o.id);
            // TankArmor and HumanArmor resolve MICROWAVE differently.
            let killed = self.apply_settled_damage_owned_with_effects(
                link.target.id(),
                amount,
                source,
                DamageType::Microwave,
                HostDeathType::from_host_damage_type(DamageType::Microwave),
                None,
                effects,
            )?;
            applications = applications.saturating_add(1);
            if killed && let Some(obj) = self.objects.resolve(&link.target) {
                destroyed.push((link.target, obj.team));
            }
        }
        if let Some(pos) = sound {
            self.weapons
                .warheads
                .microwaves
                .record_emitter_damage(applications);
            self.queue_audio_event(
                AudioEventRequest::new(MICROWAVE_DISABLE_AUDIO)
                    .with_position(pos)
                    .with_priority(100),
            );
        }
        for (target, team) in destroyed {
            if self.objects.resolve(&target).is_some() {
                self.mark_object_for_destruction_with_effects(target.id(), Some(team), effects)?;
            }
        }
        Ok(())
    }
}
