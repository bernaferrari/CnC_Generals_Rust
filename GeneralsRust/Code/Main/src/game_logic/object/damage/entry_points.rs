use super::*;

impl Object {
    pub fn take_damage_from(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        frame: u32,
        health_events: &mut crate::game_logic::HostHealthEvents,
    ) -> bool {
        let context = DamageHitContext::default();
        let application = self.begin_damage_with_context(
            damage,
            source,
            crate::game_logic::combat::DamageType::Unresistable,
            crate::game_logic::host_usa_pilot::HostDeathType::from_host_damage_type(
                crate::game_logic::combat::DamageType::Unresistable,
            ),
            None,
            frame,
            &context,
            health_events,
            None,
        );
        application.finish_standalone(self, context.source(), &false)
    }

    /// Superweapon / strike residual: always mutate host HP (and still log for shadow).
    /// Combat fire under DAMAGE_AUTHORITY defers HP to GameWorld writeback; strikes
    /// call this path so host-only update_special_power_strikes still applies damage.
    pub fn take_damage_from_immediate(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        frame: u32,
        health_events: &mut crate::game_logic::HostHealthEvents,
    ) -> bool {
        let context = DamageHitContext::default();
        let application = self.begin_damage_from_typed_death_with_effects_with_operation(
            damage,
            source,
            crate::game_logic::combat::DamageType::Unresistable,
            crate::game_logic::host_usa_pilot::HostDeathType::from_host_damage_type(
                crate::game_logic::combat::DamageType::Unresistable,
            ),
            true, // force host HP apply
            None,
            frame,
            &context,
            health_events,
            &mut |_| {},
            &mut Object::standalone_body_fx,
            frame,
            &mut Default::default(),
            None,
        );
        application.finish_standalone(self, context.source(), &false)
    }

    /// Host-only field / strike tick with Armor.ini type (force host HP).
    pub fn take_damage_from_immediate_typed(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
        frame: u32,
        health_events: &mut crate::game_logic::HostHealthEvents,
    ) -> bool {
        let context = DamageHitContext::default();
        let application = self.begin_damage_from_typed_death_with_effects_with_operation(
            damage,
            source,
            damage_type,
            crate::game_logic::host_usa_pilot::HostDeathType::from_host_damage_type(damage_type),
            true,
            None,
            frame,
            &context,
            health_events,
            &mut |_| {},
            &mut Object::standalone_body_fx,
            frame,
            &mut Default::default(),
            None,
        );
        application.finish_standalone(self, context.source(), &false)
    }

    /// C++ Nuke/Medium/SmallRadiationFieldWeapon tick: DAMAGE_RADIATION + NOT_AIRBORNE.
    /// Weapon.cpp:1351 skips `isSignificantlyAboveTerrain`; Armor.ini then applies
    /// (structures 0%, tanks 50%, aircraft 25%). DeathType is NORMAL, not Detonated.
    pub fn take_radiation_field_tick(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        frame: u32,
        health_events: &mut crate::game_logic::HostHealthEvents,
    ) -> bool {
        if self.is_significantly_above_terrain() {
            return false;
        }
        let context = DamageHitContext::default();
        let application = self.begin_damage_from_typed_death_with_effects_with_operation(
            damage,
            source,
            crate::game_logic::combat::DamageType::Radiation,
            crate::game_logic::host_usa_pilot::HostDeathType::Normal,
            true,
            None,
            frame,
            &context,
            health_events,
            &mut |_| {},
            &mut Object::standalone_body_fx,
            frame,
            &mut Default::default(),
            None,
        );
        application.finish_standalone(self, context.source(), &false)
    }

    /// Host-only field tick: armor-typed HP + Weapon.ini DeathType.
    /// C++ FireWeaponUpdate poison puddles use DAMAGE_POISON, not UNRESISTABLE.
    pub fn take_damage_from_immediate_typed_death(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        frame: u32,
        health_events: &mut crate::game_logic::HostHealthEvents,
    ) -> bool {
        let context = DamageHitContext::default();
        let application = self.begin_damage_from_typed_death_with_effects_with_operation(
            damage,
            source,
            damage_type,
            death_type,
            true,
            None,
            frame,
            &context,
            health_events,
            &mut |_| {},
            &mut Object::standalone_body_fx,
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
        damage_type: crate::game_logic::combat::DamageType,
        frame: u32,
        health_events: &mut crate::game_logic::HostHealthEvents,
    ) -> bool {
        let context = DamageHitContext::default();
        let application = self.begin_damage_with_context(
            damage,
            source,
            damage_type,
            crate::game_logic::host_usa_pilot::HostDeathType::from_host_damage_type(damage_type),
            None,
            frame,
            &context,
            health_events,
            None,
        );
        application.finish_standalone(self, context.source(), &false)
    }

    /// Apply damage with Armor.ini type residual and Weapon.ini DeathType on kill.
    pub fn take_damage_from_typed_death(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        frame: u32,
        health_events: &mut crate::game_logic::HostHealthEvents,
    ) -> bool {
        let context = DamageHitContext::default();
        let application = self.begin_damage_with_context(
            damage,
            source,
            damage_type,
            death_type,
            None,
            frame,
            &context,
            health_events,
            None,
        );
        application.finish_standalone(self, context.source(), &false)
    }

    /// Typed death with C++ `DamageInfo.m_damageFXOverride` residual.
    /// PoisonedBehavior DoT retakes UNRESISTABLE but plays DAMAGE_POISON FX.
    pub fn take_damage_from_typed_death_fx(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        fx_override: Option<crate::game_logic::combat::DamageType>,
        frame: u32,
        health_events: &mut crate::game_logic::HostHealthEvents,
    ) -> bool {
        let context = DamageHitContext::default();
        let application = self.begin_damage_with_context(
            damage,
            source,
            damage_type,
            death_type,
            fx_override,
            frame,
            &context,
            health_events,
            None,
        );
        application.finish_standalone(self, context.source(), &false)
    }

    /// Apply this impact at the driving world's logic frame, without publishing a clock.
    #[cfg(test)]
    pub(in crate::game_logic) fn take_damage_from_typed_death_at_frame(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        frame: u32,
        health_events: &mut crate::game_logic::HostHealthEvents,
    ) -> bool {
        let context = DamageHitContext::default();
        let application = self.begin_damage_with_context(
            damage,
            source,
            damage_type,
            death_type,
            None,
            frame,
            &context,
            health_events,
            None,
        );
        application.finish_standalone(self, context.source(), &false)
    }

    /// Standalone Object calls have no world kill-credit owner; finish immediately.
    /// World combat uses begin_damage_with_context through apply_owned_damage.
    #[cfg(test)]
    pub(in crate::game_logic) fn take_damage_with_context(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        fx_override: Option<crate::game_logic::combat::DamageType>,
        frame: u32,
        context: &DamageHitContext,
        health_events: &mut crate::game_logic::HostHealthEvents,
        ownership_events: Option<&mut crate::game_logic::host_owner_log::OwnershipEvents>,
    ) -> bool {
        let application = self.begin_damage_with_context(
            damage,
            source,
            damage_type,
            death_type,
            fx_override,
            frame,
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
        damage_type: crate::game_logic::combat::DamageType,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        fx_override: Option<crate::game_logic::combat::DamageType>,
        frame: u32,
        context: &DamageHitContext,
        health_events: &mut crate::game_logic::HostHealthEvents,
        ownership_events: Option<&mut crate::game_logic::host_owner_log::OwnershipEvents>,
    ) -> (bool, f32) {
        let application = self.begin_damage_with_context(
            damage,
            source,
            damage_type,
            death_type,
            fx_override,
            frame,
            context,
            health_events,
            ownership_events,
        );
        let actual_damage = application.actual_damage_dealt().unwrap_or(0.0);
        let killed = application.finish_standalone(self, context.source(), &false);
        (killed, actual_damage)
    }

    /// Mutate one impact and return its owned synchronous completion.
    pub(in crate::game_logic) fn begin_damage_with_context(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        fx_override: Option<crate::game_logic::combat::DamageType>,
        frame: u32,
        context: &DamageHitContext,
        health_events: &mut crate::game_logic::HostHealthEvents,
        ownership_events: Option<&mut crate::game_logic::host_owner_log::OwnershipEvents>,
    ) -> DamageApplication {
        self.begin_damage_with_context_and_player_effects(
            damage,
            source,
            damage_type,
            death_type,
            fx_override,
            frame,
            context,
            health_events,
            ownership_events,
            |_| {},
        )
    }

    pub(in crate::game_logic) fn begin_damage_with_context_and_player_effects(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        fx_override: Option<crate::game_logic::combat::DamageType>,
        frame: u32,
        context: &DamageHitContext,
        health_events: &mut crate::game_logic::HostHealthEvents,
        ownership_events: Option<&mut crate::game_logic::host_owner_log::OwnershipEvents>,
        mut player_effects: impl FnMut(BodyPlayerEffect),
    ) -> DamageApplication {
        self.begin_damage_with_context_and_effects(
            damage,
            source,
            damage_type,
            death_type,
            fx_override,
            frame,
            context,
            health_events,
            ownership_events,
            player_effects,
            &mut Object::standalone_body_fx,
        )
    }

    pub(in crate::game_logic) fn begin_damage_with_context_and_effects(
        &mut self,
        damage: f32,
        source: Option<ObjectId>,
        damage_type: crate::game_logic::combat::DamageType,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
        fx_override: Option<crate::game_logic::combat::DamageType>,
        frame: u32,
        context: &DamageHitContext,
        health_events: &mut crate::game_logic::HostHealthEvents,
        ownership_events: Option<&mut crate::game_logic::host_owner_log::OwnershipEvents>,
        mut player_effects: impl FnMut(BodyPlayerEffect),
        body_fx: &mut BodyStateFxReceiver<'_>,
    ) -> DamageApplication {
        self.begin_damage_with_context_and_effects_with_operation(
            damage,
            source,
            damage_type,
            death_type,
            fx_override,
            frame,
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
