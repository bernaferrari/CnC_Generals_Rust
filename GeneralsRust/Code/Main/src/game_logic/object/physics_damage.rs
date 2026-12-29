//! Immediate Physics Body effects with services borrowed from the receiving owner.
use super::*;

/// Read-only source observations captured while both objects remain in the receiving map.
#[derive(Default)]
#[cfg(test)]
pub(in crate::game_logic) struct PhysicsDamageSources {
    pub players: [Option<(ObjectId, u32)>; 2],
    pub observations: [Option<(ObjectId, LastDamageSourceObservation)>; 2],
    /// Bounded values captured from this receiving store before its body loan.
    pub effects: [Option<crate::game_logic::host_transition_damage_fx::HostDamageFxVictim>; 2],
}
#[cfg(test)]
impl PhysicsDamageSources {
    fn observe(&self, id: Option<ObjectId>) -> LastDamageSourceObservation {
        id.and_then(|id| {
            self.observations
                .iter()
                .flatten()
                .find(|entry| entry.0 == id)
        })
        .map(|entry| entry.1)
        .unwrap_or_default()
    }
}

#[cfg(test)]
pub(in crate::game_logic) struct PhysicsDamageServices<'a> {
    pub frame: u32,
    pub sources: &'a PhysicsDamageSources,
    pub health_events: &'a mut crate::game_logic::HostHealthEvents,
    pub repulsors: &'a bool,
    pub player_effects: &'a mut dyn FnMut(BodyPlayerEffect),
    pub body_fx: &'a mut BodyStateFxReceiver<'a>,
}
#[cfg(test)]
impl PhysicsDamageServices<'_> {
    pub(super) fn apply(
        &mut self,
        victim: &mut Object,
        amount: f32,
        source: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
    ) -> bool {
        self.apply_with_kill(victim, amount, source, damage_type, death_type, false)
    }
    pub(super) fn apply_contact(
        &mut self,
        victim: &mut Object,
        request: &super::ContactDamage,
    ) -> bool {
        let amount = if request.kill {
            if victim.thing().template.body.body_kind.is_some() || victim.active_body_ledger.health.maximum > 0.0 {
                victim.active_body_ledger.health.maximum
            } else {
                victim.active_body_ledger.max_health.max(1.0)
            }
        } else {
            request.amount
        };
        self.apply_with_kill(
            victim,
            amount,
            request.source,
            request.kind,
            request.death,
            request.kill,
        )
    }
    fn apply_with_kill(
        &mut self,
        victim: &mut Object,
        amount: f32,
        source: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        kill: bool,
    ) -> bool {
        let context = (if kill {
            DamageHitContext::for_kill()
        } else {
            DamageHitContext::default()
        })
        .with_last_damage_observations(
            self.sources.observe(source),
            self.sources.observe(victim.condition.damage.last_damage_source),
        );
        let supplied = source.and_then(|id| {
            self.sources
                .effects
                .iter()
                .flatten()
                .find(|value| value.id == id.0)
        });
        let receiving = &mut *self.body_fx;
        let mut body_fx = |object: &mut Object,
                           effect: BodyStateFx,
                           _: Option<
            &crate::game_logic::host_transition_damage_fx::HostDamageFxVictim,
        >| {
            // PhysicsUpdate supplies the actual request's source: self for
            // falling, crusher for overlap, NULL for resting/stunned kill.
            // Retained lastDamageSource serves different Player bookkeeping.
            if source == Some(object.id) {
                let current =
                    crate::game_logic::host_transition_damage_fx::snapshot_damage_fx_source(object);
                receiving(object, effect, Some(&current));
            } else {
                receiving(object, effect, supplied);
            }
        };
        let application = victim.begin_detached_hit_with_fx(
            crate::game_logic::object::BodyHit::new(
                amount,
                source,
                damage_type,
                death_type,
                None,
                self.frame,
            ),
            &context,
            self.health_events,
            None, // Physics supplies only Crush/Falling/Unresistable; no ownership transfer.
            &mut *self.player_effects,
            &mut body_fx,
        );
        // The receiving callback now also executes ArmorDamage. The adapter
        // supplies this request's current/self source, never retained history.
        application.finish_standalone_with_body_fx(victim, None, self.repulsors, &mut body_fx)
    }
}
