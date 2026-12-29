use super::super::super::*;

impl GameLogic {
    // -----------------------------------------------------------------------
    // Mine / demo-trap / timed demo-charge
    // Fail-closed: not full MinefieldBehavior / DemoTrapUpdate / StickyBombUpdate.
    // -----------------------------------------------------------------------

    #[cfg(test)]
    /// Residual honesty: at least one mine/trap/charge was placed.
    pub fn mine_places(&self) -> u32 {
        self.observations.support.mine_places
    }

    #[cfg(test)]
    /// Residual honesty: proximity-triggered detonations.
    pub fn mine_proximity_detonations(&self) -> u32 {
        self.observations.support.mine_proximity_detonations
    }

    #[cfg(test)]
    /// Residual honesty: timed-charge detonations.
    pub fn mine_timed_detonations(&self) -> u32 {
        self.observations.support.mine_timed_detonations
    }

    /// Residual honesty: manual detonations (demo trap command residual).
    pub fn mine_manual_detonations(&self) -> u32 {
        self.weapons.warheads.mine_manual_detonations
    }

    #[cfg(test)]
    /// Residual honesty: dozer/worker safe mine clears (disarm without detonation).
    pub fn mine_clears(&self) -> u32 {
        self.observations.support.mine_clears
    }

    #[cfg(test)]
    /// Residual dozer structure-repair command accepts.
    pub fn repair_structure_commands(&self) -> u32 {
        self.observations.support.repair_structure_commands
    }

    #[cfg(test)]
    /// Residual structure HP heal ticks applied by dozer Repairing state.
    pub fn repair_structure_heals(&self) -> u32 {
        self.observations.support.repair_structure_heals
    }

    #[cfg(test)]
    /// Residual vehicle/aircraft SeekingRepair heal ticks at pad/war-factory/airfield.
    pub fn repair_vehicle_heals(&self) -> u32 {
        self.observations.support.repair_vehicle_heals
    }

    /// Record a successful dozer structure Repair command acceptance.
    pub fn record_structure_repair_command(&mut self) {
        #[cfg(test)] {
        self.observations.support.repair_structure_commands =
            self.observations.support.repair_structure_commands.saturating_add(1);
        }
    }

    /// Record a structure HP heal tick from dozer Repairing.
    pub fn record_structure_repair_heal(&mut self) {
        #[cfg(test)] {
        self.observations.support.repair_structure_heals =
            self.observations.support.repair_structure_heals.saturating_add(1);
        }
    }

    /// Record a vehicle/aircraft pad heal tick from SeekingRepair.
    pub fn record_vehicle_repair_heal(&mut self) {
        #[cfg(test)] { self.observations.support.repair_vehicle_heals = self.observations.support.repair_vehicle_heals.saturating_add(1); }
    }

    #[cfg(test)]
    /// Residual ambulance AutoHeal infantry HP ticks applied.
    pub fn heal_ambulance_heals(&self) -> u32 {
        self.observations.support.heal_ambulance_heals
    }

    #[cfg(test)]
    /// Residual HealContain occupant HP ticks applied.
    pub fn heal_heal_pad_heals(&self) -> u32 {
        self.observations.support.heal_heal_pad_heals
    }

    /// Record an ambulance radius AutoHeal infantry HP tick.
    pub fn record_ambulance_heal(&mut self) {
        #[cfg(test)] { self.observations.support.heal_ambulance_heals = self.observations.support.heal_ambulance_heals.saturating_add(1); }
    }

    /// Record a HealContain occupant HP tick.
    pub fn record_heal_pad_heal(&mut self) {
        #[cfg(test)] { self.observations.support.heal_heal_pad_heals = self.observations.support.heal_heal_pad_heals.saturating_add(1); }
    }

    #[cfg(test)]
    /// Host propaganda tower residual heal honesty ticks.
    pub fn propaganda_heals(&self) -> u32 {
        self.observations.support.propaganda_heals
    }

    #[cfg(test)]
    /// Host propaganda tower residual buff honesty ticks.
    pub fn propaganda_buffs(&self) -> u32 {
        self.observations.support.propaganda_buffs
    }

    pub(in crate::game_logic) fn record_propaganda_heal(&mut self) {
        #[cfg(test)] { self.observations.support.propaganda_heals = self.observations.support.propaganda_heals.saturating_add(1); }
    }

    pub(in crate::game_logic) fn record_propaganda_buff(&mut self) {
        #[cfg(test)] { self.observations.support.propaganda_buffs = self.observations.support.propaganda_buffs.saturating_add(1); }
    }

    #[cfg(test)]
    /// Host Microwave Tank residual registry.
    pub fn microwave_registry(&self) -> &crate::game_logic::host_microwave::HostMicrowaveRegistry {
        &self.weapons.warheads.microwaves
    }

    #[cfg(test)]
    /// Host EMP Pulse residual registry (activate + honesty).
    pub fn emp_pulses(&self) -> &crate::game_logic::host_emp_pulse::HostEmpPulseRegistry {
        &self.special_ops.tactical_powers.emp_pulses
    }
}
