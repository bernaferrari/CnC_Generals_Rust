use super::*;

impl generals_sim::object::body_damage::ActiveBodySpecialDamageHostFacts for Object {
    fn kill_pilot_victim_is_vehicle(&mut self) -> bool {
        self.is_kind_of(crate::game_logic::KindOf::Vehicle)
    }

    fn kill_pilot_rider_change_contain(&mut self) -> bool {
        self.transit.passengers.is_combat_cycle_transport
            || self.thing.template.transport.contain_module.kind
                == crate::game_logic::ContainModuleKind::RiderChange
    }

    fn kill_pilot_rider_change_moving(&mut self) -> bool {
        self.status.moving
    }

    fn kill_garrisoned_contain_count(&mut self) -> usize {
        self.work.building_data
            .as_ref()
            .map(|building| building.garrisoned_units.len())
            .unwrap_or(0)
    }

    fn kill_garrisoned_is_garrisonable(&mut self) -> bool {
        self.is_garrison_contain()
    }

    fn kill_garrisoned_immune_to_clear_building_attacks(&mut self) -> bool {
        self.is_immune_to_clear_building_attacks()
    }

    fn subdual_body_facts(&mut self) -> generals_sim::object::body_damage::SubdualBodyFacts {
        generals_sim::object::body_damage::SubdualBodyFacts {
            subdual_damage_cap: self.active_body_ledger.subdual_damage_cap,
            current_subdual_damage: self.active_body_ledger.subdual_damage,
            maximum_health: self.active_body_ledger.health.maximum,
        }
    }
}

impl Object {
    pub(super) fn is_host_bridge_member(&self) -> bool {
        self.is_kind_of(KindOf::Bridge)
            || self.is_kind_of(KindOf::BridgeTower)
            || generals_sim::bridge_behavior::is_bridge_or_tower_template(&self.identity.template_name)
    }

    /// C++ KeepObjectDie-style husk so rubble spans/towers stay repairable.
    pub fn convert_bridge_to_rubble_husk(&mut self, frame: u32) {
        self.convert_bridge_to_rubble_husk_with_removal(frame, false);
    }

    pub(in crate::game_logic) fn convert_bridge_to_rubble_husk_with_removal(
        &mut self,
        frame: u32,
        deletion_queued: bool,
    ) {
        if !deletion_queued {
            self.status.destroyed = false;
        }
        self.status.death.keep_as_rubble = true;
        self.status.effectively_dead = true;
        self.active_body_ledger.health.current = 0.0;
        self.refresh_model_condition_bits_with_source(None, frame);
    }

    /// C++ rubble heal: leaving BODY_RUBBLE clears effectively-dead.
    pub fn revive_from_bridge_rubble(&mut self) {
        if self.status.death.keep_as_rubble || self.status.effectively_dead {
            self.status.death.keep_as_rubble = false;
            self.status.effectively_dead = false;
            self.status.destroyed = false;
        }
    }

    /// C++ AttitudeType (Sleep/Passive/Normal/Alert/Aggressive).
    pub fn ai_attitude(&self) -> crate::game_logic::host_strategy_center::HostAiAttitude {
        crate::game_logic::host_strategy_center::HostAiAttitude::from_i8(self.orders.ai_attitude)
    }

    /// Set C++ AttitudeType residual for TurretAI mood matrix.
    pub fn set_ai_attitude(
        &mut self,
        attitude: crate::game_logic::host_strategy_center::HostAiAttitude,
    ) {
        self.orders.ai_attitude = attitude.as_i8();
    }

    /// C++ ImmortalBody templates: SupplyWarehouse/Pile/Dock, FireWallSegment,
    /// ParticleUplink TrailRemnant, GPSScrambler invisible marker.
    /// ImmortalBody.cpp:31-37 never lets HP drop below 1 (unlike Highlander).
    pub fn uses_immortal_body(&self) -> bool {
        // Authored Body subclass owns the floor; admitted INI templates never
        // fall back to template-name substring matching.
        if let Some(kind) = self.thing.template.body.body_kind {
            return kind == crate::game_logic::thing::BodyKind::Immortal;
        }
        if self.effects.area_effect.firewall_segment {
            return true;
        }
        if self.thing.template.modules.receiving_object_definition.is_some() {
            return false;
        }
        let n = self.identity.template_name.to_ascii_lowercase();
        n.contains("supplywarehouse")
            || n.contains("supply_warehouse")
            || n.contains("supplypile")
            || n.contains("supply_pile")
            || n.contains("supplydock")
            || n.contains("supply_dock")
            || n.contains("firewallsegment")
            || n.contains("fire_wall_segment")
            || n.contains("trailremnant")
            || (n.contains("gpsscrambler") && n.contains("marker"))
    }

    /// C++ InactiveBody templates: FireField / PoisonField / RadiationField.
    pub fn is_inactive_body(&self) -> bool {
        if let Some(kind) = self.thing.template.body.body_kind {
            return kind == crate::game_logic::thing::BodyKind::Inactive;
        }
        if self.condition.damage.uses_inactive_body
            || self.effects.area_effect.inferno_fire_field
            || self.effects.area_effect.nuke_radiation_field
            || self.effects.area_effect.anthrax_toxin_field
        {
            return true;
        }
        if self.thing.template.modules.receiving_object_definition.is_some() {
            return false;
        }
        let n = self.identity.template_name.to_ascii_lowercase();
        n.contains("firefield") || n.contains("poisonfield") || n.contains("radiationfield")
    }

    /// C++ InactiveBody::attemptDamage — no HP; UNRESISTABLE calls onDie once.
    pub(super) fn apply_inactive_body_damage(
        &mut self,
        damage_type: crate::game_logic::combat::DamageType,
        death_type: crate::game_logic::host_usa_pilot::HostDeathType,
    ) -> bool {
        if matches!(damage_type, crate::game_logic::combat::DamageType::Healing) {
            return false;
        }
        if matches!(
            damage_type,
            crate::game_logic::combat::DamageType::Unresistable
        ) && !self.condition.damage.inactive_body_die_called
        {
            self.condition.damage.inactive_body_die_called = true;
            self.status.death.kind = death_type;
            self.status.destroyed = true;
            self.status.effectively_dead = true;
            return true;
        }
        false
    }
}
