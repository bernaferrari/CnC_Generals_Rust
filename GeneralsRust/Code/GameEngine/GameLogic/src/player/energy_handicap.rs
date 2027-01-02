use super::*;

/// Player energy/power management (matching C++ Energy class)
#[derive(Debug, Clone)]
pub struct PlayerEnergy {
    pub(super) production: Int,
    pub(super) consumption: Int,
    pub(super) power_sabotaged_till_frame: UnsignedInt,
}

impl PlayerEnergy {
    pub(crate) fn new() -> Self {
        Self {
            production: 0,
            consumption: 0,
            power_sabotaged_till_frame: 0,
        }
    }

    /// Reset energy bookkeeping to defaults (matches C++ Energy::init).
    pub(crate) fn reset(&mut self) {
        self.production = 0;
        self.consumption = 0;
    }

    pub(crate) fn add_power_production(&mut self, amount: Int) {
        self.production += amount;
        debug_assert!(
            self.production >= 0 && self.consumption >= 0,
            "Energy - Negative Energy numbers, Produce={} Consume={}",
            self.production,
            self.consumption
        );
    }

    pub(crate) fn add_power_consumption(&mut self, amount: Int) {
        self.consumption += amount;
        debug_assert!(
            self.production >= 0 && self.consumption >= 0,
            "Energy - Negative Energy numbers, Produce={} Consume={}",
            self.production,
            self.consumption
        );
    }

    /// Adjust power based on a delta and whether we're adding/removing (matches C++ Energy::adjustPower).
    pub(crate) fn adjust_power(&mut self, power_delta: Int, adding: Bool) {
        if power_delta == 0 {
            return;
        }

        if power_delta > 0 {
            if adding {
                self.add_power_production(power_delta);
            } else {
                self.add_power_production(-power_delta);
            }
        } else if adding {
            self.add_power_consumption(-power_delta);
        } else {
            self.add_power_consumption(power_delta);
        }
    }

    pub fn has_sufficient_power(&self) -> bool {
        self.has_sufficient_power_at(TheGameLogic::get_frame())
    }

    /// Energy.cpp:70–77. At the stored deadline, supply is available again.
    pub(crate) fn has_sufficient_power_at(&self, frame: u32) -> bool {
        frame >= self.power_sabotaged_till_frame && self.production >= self.consumption
    }
}

impl Default for PlayerEnergy {
    fn default() -> Self {
        Self::new()
    }
}

/// Player handicap system (matching C++ Handicap class)
#[derive(Debug, Clone)]
pub(crate) struct PlayerHandicap {
    pub(super) cost_multiplier: Real,
    pub(super) build_time_multiplier: Real,
    pub(super) build_cost_generic: Real,
    pub(super) build_cost_buildings: Real,
    pub(super) build_time_generic: Real,
    pub(super) build_time_buildings: Real,
}

impl PlayerHandicap {
    pub(crate) fn new() -> Self {
        Self {
            cost_multiplier: 1.0,
            build_time_multiplier: 1.0,
            build_cost_generic: 1.0,
            build_cost_buildings: 1.0,
            build_time_generic: 1.0,
            build_time_buildings: 1.0,
        }
    }

    pub(crate) fn read_from_dict(&mut self, dict: &crate::common::Dict) {
        let keys = [
            ("HANDICAP_BUILDCOST_GENERIC", true, true),
            ("HANDICAP_BUILDCOST_BUILDINGS", true, false),
            ("HANDICAP_BUILDTIME_GENERIC", false, true),
            ("HANDICAP_BUILDTIME_BUILDINGS", false, false),
        ];

        for (name, is_cost, is_generic) in keys {
            let key = NameKeyGenerator::name_to_key(name);
            if dict.get_type(key).is_some() {
                let value = dict.get_real(key);
                if is_cost {
                    if is_generic {
                        self.build_cost_generic = value;
                    } else {
                        self.build_cost_buildings = value;
                    }
                } else if is_generic {
                    self.build_time_generic = value;
                } else {
                    self.build_time_buildings = value;
                }
            }
        }

        self.cost_multiplier = self.build_cost_generic;
        self.build_time_multiplier = self.build_time_generic;
    }

    pub(crate) fn get_cost_multiplier_for_template<T: ThingTemplate + ?Sized>(
        &self,
        template: &T,
    ) -> Real {
        if template.is_kind_of(KindOf::Structure) {
            self.build_cost_buildings
        } else {
            self.build_cost_generic
        }
    }
}

impl Default for PlayerHandicap {
    fn default() -> Self {
        Self::new()
    }
}
