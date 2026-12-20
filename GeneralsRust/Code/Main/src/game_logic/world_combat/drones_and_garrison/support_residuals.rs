use super::super::super::*;

impl GameLogic {
    // -----------------------------------------------------------------------
    // Mine / demo-trap / timed demo-charge residual
    // Fail-closed: not full MinefieldBehavior / DemoTrapUpdate / StickyBombUpdate.
    // -----------------------------------------------------------------------

    #[cfg(test)]
    /// Residual honesty: at least one mine/trap/charge was placed.
    pub fn mine_residual_places(&self) -> u32 {
        self.mine_residual_places
    }

    #[cfg(test)]
    /// Residual honesty: proximity-triggered detonations.
    pub fn mine_residual_proximity_detonations(&self) -> u32 {
        self.mine_residual_proximity_detonations
    }

    #[cfg(test)]
    /// Residual honesty: timed-charge detonations.
    pub fn mine_residual_timed_detonations(&self) -> u32 {
        self.mine_residual_timed_detonations
    }

    /// Residual honesty: manual detonations (demo trap command residual).
    pub fn mine_residual_manual_detonations(&self) -> u32 {
        self.mine_residual_manual_detonations
    }

    #[cfg(test)]
    /// Residual honesty: dozer/worker safe mine clears (disarm without detonation).
    pub fn mine_residual_clears(&self) -> u32 {
        self.mine_residual_clears
    }

    #[cfg(test)]
    /// Residual dozer structure-repair command accepts.
    pub fn repair_residual_structure_commands(&self) -> u32 {
        self.repair_residual_structure_commands
    }

    #[cfg(test)]
    /// Residual structure HP heal ticks applied by dozer Repairing state.
    pub fn repair_residual_structure_heals(&self) -> u32 {
        self.repair_residual_structure_heals
    }

    #[cfg(test)]
    /// Residual vehicle/aircraft SeekingRepair heal ticks at pad/war-factory/airfield.
    pub fn repair_residual_vehicle_heals(&self) -> u32 {
        self.repair_residual_vehicle_heals
    }

    /// Record a successful dozer structure Repair command acceptance.
    pub fn record_structure_repair_residual_command(&mut self) {
        #[cfg(test)] {
        self.repair_residual_structure_commands =
            self.repair_residual_structure_commands.saturating_add(1);
        }
    }

    /// Record a structure HP heal tick from dozer Repairing residual.
    pub fn record_structure_repair_residual_heal(&mut self) {
        #[cfg(test)] {
        self.repair_residual_structure_heals =
            self.repair_residual_structure_heals.saturating_add(1);
        }
    }

    /// Record a vehicle/aircraft pad heal tick from SeekingRepair residual.
    pub fn record_vehicle_repair_residual_heal(&mut self) {
        #[cfg(test)] { self.repair_residual_vehicle_heals = self.repair_residual_vehicle_heals.saturating_add(1); }
    }

    #[cfg(test)]
    /// Residual ambulance AutoHeal infantry HP ticks applied.
    pub fn heal_residual_ambulance_heals(&self) -> u32 {
        self.heal_residual_ambulance_heals
    }

    #[cfg(test)]
    /// Residual HealContain occupant HP ticks applied.
    pub fn heal_residual_heal_pad_heals(&self) -> u32 {
        self.heal_residual_heal_pad_heals
    }

    /// Record an ambulance radius AutoHeal infantry HP tick.
    pub fn record_ambulance_residual_heal(&mut self) {
        #[cfg(test)] { self.heal_residual_ambulance_heals = self.heal_residual_ambulance_heals.saturating_add(1); }
    }

    /// Record a HealContain occupant HP tick.
    pub fn record_heal_pad_residual_heal(&mut self) {
        #[cfg(test)] { self.heal_residual_heal_pad_heals = self.heal_residual_heal_pad_heals.saturating_add(1); }
    }

    #[cfg(test)]
    /// Host propaganda tower residual heal honesty ticks.
    pub fn propaganda_residual_heals(&self) -> u32 {
        self.propaganda_residual_heals
    }

    #[cfg(test)]
    /// Host propaganda tower residual buff honesty ticks.
    pub fn propaganda_residual_buffs(&self) -> u32 {
        self.propaganda_residual_buffs
    }

    pub(in crate::game_logic) fn record_propaganda_residual_heal(&mut self) {
        #[cfg(test)] { self.propaganda_residual_heals = self.propaganda_residual_heals.saturating_add(1); }
    }

    pub(in crate::game_logic) fn record_propaganda_residual_buff(&mut self) {
        #[cfg(test)] { self.propaganda_residual_buffs = self.propaganda_residual_buffs.saturating_add(1); }
    }

    #[cfg(test)]
    /// Host Microwave Tank residual registry.
    pub fn microwave_residual(&self) -> &crate::game_logic::host_microwave::HostMicrowaveRegistry {
        &self.microwaves
    }

    #[cfg(test)]
    /// Host EMP Pulse residual registry (activate + honesty).
    pub fn emp_pulses(&self) -> &crate::game_logic::host_emp_pulse::HostEmpPulseRegistry {
        &self.emp_pulses
    }
}
