use super::*;
use crate::game_logic::{HostHealthEvents, combat::DamageType, host_usa_pilot::HostDeathType};

impl Object {
    pub fn take_damage_from(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        frame: u32,
        health_events: &mut HostHealthEvents,
    ) -> bool {
        self.take_damage_from_typed(
            damage,
            source,
            DamageType::Unresistable,
            frame,
            health_events,
        )
    }

    /// Superweapons and field strikes apply damage directly to the receiving body.
    pub fn take_damage_from_immediate(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        frame: u32,
        health_events: &mut HostHealthEvents,
    ) -> bool {
        self.take_damage_from_immediate_typed(
            damage,
            source,
            DamageType::Unresistable,
            frame,
            health_events,
        )
    }

    /// Host-only field / strike tick with Armor.ini type (force host HP).
    pub fn take_damage_from_immediate_typed(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        damage_type: DamageType,
        frame: u32,
        health_events: &mut HostHealthEvents,
    ) -> bool {
        self.take_damage_from_immediate_typed_death(
            damage,
            source,
            damage_type,
            HostDeathType::from_host_damage_type(damage_type),
            frame,
            health_events,
        )
    }

    /// C++ Nuke/Medium/SmallRadiationFieldWeapon tick: DAMAGE_RADIATION + NOT_AIRBORNE.
    /// Weapon.cpp:1351 skips `isSignificantlyAboveTerrain`; Armor.ini then applies
    /// (structures 0%, tanks 50%, aircraft 25%). DeathType is NORMAL, not Detonated.
    pub fn take_radiation_field_tick(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        frame: u32,
        health_events: &mut HostHealthEvents,
    ) -> bool {
        !self.is_significantly_above_terrain()
            && self.take_damage_from_immediate_typed_death(
                damage,
                source,
                DamageType::Radiation,
                HostDeathType::Normal,
                frame,
                health_events,
            )
    }

    /// Host-only field tick: armor-typed HP + Weapon.ini DeathType.
    /// C++ FireWeaponUpdate poison puddles use DAMAGE_POISON, not UNRESISTABLE.
    pub fn take_damage_from_immediate_typed_death(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        damage_type: DamageType,
        death_type: HostDeathType,
        frame: u32,
        health_events: &mut HostHealthEvents,
    ) -> bool {
        let context = DamageHitContext::default();
        let application = self.begin_hp_damage(
            BodyHit::new(damage, source, damage_type, death_type, None, frame),
            None,
            &context,
            dispatch::BodyFeedback {
                health_events,
                player_effects: &mut |_| {},
                body_fx: &mut Object::standalone_body_fx,
            },
            frame,
            &mut Default::default(),
            None,
        );
        application.finish_standalone(self, context.source(), &false)
    }

    /// Apply damage with host combat DamageType for Armor.ini residual coefficients.
    pub fn take_damage_from_typed(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        damage_type: DamageType,
        frame: u32,
        health_events: &mut HostHealthEvents,
    ) -> bool {
        self.take_damage_from_typed_death(
            damage,
            source,
            damage_type,
            HostDeathType::from_host_damage_type(damage_type),
            frame,
            health_events,
        )
    }

    /// Apply damage with Armor.ini type residual and Weapon.ini DeathType on kill.
    pub fn take_damage_from_typed_death(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        damage_type: DamageType,
        death_type: HostDeathType,
        frame: u32,
        health_events: &mut HostHealthEvents,
    ) -> bool {
        self.take_damage_from_typed_death_fx(
            damage,
            source,
            damage_type,
            death_type,
            None,
            frame,
            health_events,
        )
    }

    /// Typed death with C++ `DamageInfo.m_damageFXOverride`.
    /// PoisonedBehavior DoT retakes UNRESISTABLE but plays DAMAGE_POISON FX.
    pub fn take_damage_from_typed_death_fx(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        damage_type: DamageType,
        death_type: HostDeathType,
        fx_override: Option<DamageType>,
        frame: u32,
        health_events: &mut HostHealthEvents,
    ) -> bool {
        let context = DamageHitContext::default();
        let application = self.begin_detached_hit(
            BodyHit::new(damage, source, damage_type, death_type, fx_override, frame),
            &context,
            health_events,
            None,
        );
        application.finish_standalone(self, context.source(), &false)
    }

    /// Standalone Object calls have no world kill-credit owner; finish immediately.
    /// The world dispatches the hit with the receiving player and FX callbacks.
    #[cfg(test)]
    pub(in crate::game_logic) fn take_damage_with_context(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        damage_type: DamageType,
        death_type: HostDeathType,
        fx_override: Option<DamageType>,
        frame: u32,
        context: &DamageHitContext,
        health_events: &mut HostHealthEvents,
        ownership_events: Option<&mut crate::game_logic::host_owner_log::OwnershipEvents>,
    ) -> bool {
        let application = self.begin_detached_hit(
            BodyHit::new(damage, source, damage_type, death_type, fx_override, frame),
            context,
            health_events,
            ownership_events,
        );
        application.finish_standalone(self, context.source(), &false)
    }

    #[cfg(test)]
    pub(in crate::game_logic) fn take_damage_with_context_and_actual_damage(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        damage_type: DamageType,
        death_type: HostDeathType,
        fx_override: Option<DamageType>,
        frame: u32,
        context: &DamageHitContext,
        health_events: &mut HostHealthEvents,
        ownership_events: Option<&mut crate::game_logic::host_owner_log::OwnershipEvents>,
    ) -> (bool, f32) {
        let application = self.begin_detached_hit(
            BodyHit::new(damage, source, damage_type, death_type, fx_override, frame),
            context,
            health_events,
            ownership_events,
        );
        let actual_damage = application.actual_damage_dealt().unwrap_or(0.0);
        let killed = application.finish_standalone(self, context.source(), &false);
        (killed, actual_damage)
    }

    /// Mutate one impact and return its owned synchronous completion.
    pub(in crate::game_logic) fn begin_detached_hit(
        &mut self,
        hit: BodyHit,
        context: &DamageHitContext,
        health_events: &mut HostHealthEvents,
        ownership_events: Option<&mut crate::game_logic::host_owner_log::OwnershipEvents>,
    ) -> DamageApplication {
        self.begin_detached_hit_with_fx(
            hit,
            context,
            health_events,
            ownership_events,
            |_| {},
            &mut Object::standalone_body_fx,
        )
    }

    pub(in crate::game_logic) fn begin_detached_hit_with_fx(
        &mut self,
        hit: BodyHit,
        context: &DamageHitContext,
        health_events: &mut HostHealthEvents,
        ownership_events: Option<&mut crate::game_logic::host_owner_log::OwnershipEvents>,
        player_effects: impl FnMut(BodyPlayerEffect),
        body_fx: &mut BodyStateFxReceiver<'_>,
    ) -> DamageApplication {
        self.dispatch_body_hit(
            hit,
            context,
            health_events,
            ownership_events,
            player_effects,
            body_fx,
            0,
            &mut Default::default(),
            false,
            None,
        )
    }
}
