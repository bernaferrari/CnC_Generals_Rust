//! Default skirmish templates. A loaded catalog keeps its own rules and weapons.
use super::*;
use crate::game_logic::{locomotor_bootstrap, weapon_bootstrap};

const CHINA_DOZER_LOCOMOTOR: &str = "ChinaVehicleDozerLocomotor";

/// Legacy map aliases and their retail names share gameplay values. Weapon
/// and locomotor lookups still use the individual name when we build a unit.
struct Starter {
    names: &'static [&'static str],
    kinds: &'static [KindOf],
    health: f32,
    cost: u32,
    vision: f32,
    production_seconds: f32,
    shroud_clearing_range: f32,
    locomotor: Option<&'static str>,
}

const fn starter(
    names: &'static [&'static str],
    kinds: &'static [KindOf],
    health: f32,
    cost: u32,
    vision: f32,
) -> Starter {
    Starter {
        names,
        kinds,
        health,
        cost,
        vision,
        production_seconds: 0.05,
        shroud_clearing_range: -1.0, // Inherit VisionRange unless the unit clears farther.
        locomotor: None,
    }
}

impl Starter {
    const fn build_time(mut self, seconds: f32) -> Self {
        self.production_seconds = seconds;
        self
    }

    const fn builder(mut self, seconds: f32, shroud: f32, locomotor: &'static str) -> Self {
        self.production_seconds = seconds;
        self.shroud_clearing_range = shroud;
        self.locomotor = Some(locomotor);
        self
    }

    fn structure(&self) -> bool {
        self.kinds.contains(&KindOf::Structure)
    }

    fn fill_missing_vision(&self, template: &mut ThingTemplate) {
        // A blind starter cannot reveal its own base to the construction AI.
        if template.vision.sight_range <= 0.0 {
            template.vision.sight_range = self.vision;
        }
        if self.structure() && template.vision.shroud_clearing_range <= 0.0 {
            template.vision.shroud_clearing_range = self.vision;
        }
    }

    fn template(
        &self,
        name: &str,
        locomotors: &locomotor_bootstrap::ReceivingLocomotors,
    ) -> ThingTemplate {
        let mut t = ThingTemplate::new(name);
        t.set_health(self.health);
        t.set_cost(self.cost, 0);
        t.construction.build_time = self.production_seconds;
        t.vision.sight_range = self.vision;
        for kind in self.kinds {
            t.add_kind_of(*kind);
        }
        if self.structure() {
            t.vision.shroud_clearing_range = self.vision;
            t.add_kind_of(KindOf::MpCountForVictory);
            return t;
        }

        // Collectors and dozers have no combat bindings.
        t.vision.shroud_clearing_range = self.shroud_clearing_range;
        if !self.kinds.contains(&KindOf::Harvester) && !self.kinds.contains(&KindOf::Dozer) {
            if let Some(weapon) = weapon_bootstrap::primary_weapon_name_for_unit(name) {
                t.set_primary_weapon_name(weapon);
            }
            if let Some(weapon) = weapon_bootstrap::secondary_weapon_name_for_unit(name) {
                t.set_secondary_weapon_name(weapon);
            }
        } else {
            t.weapons.primary_weapon = None;
            t.weapons.secondary_weapon = None;
            t.weapons.primary_weapon_name = None;
            t.weapons.secondary_weapon_name = None;
        }
        let locomotor = match self.locomotor {
            // Without archive data the fallback store only seeds the US dozer.
            // Both dozers share speed, acceleration and turn rate.
            Some(CHINA_DOZER_LOCOMOTOR)
                if !locomotors.is_admitted()
                    && locomotors
                        .store()
                        .find_template(CHINA_DOZER_LOCOMOTOR)
                        .is_none() =>
            {
                Some(locomotor_bootstrap::AMERICA_DOZER_LOCOMOTOR)
            }
            Some(binding) => Some(binding),
            None => locomotor_bootstrap::locomotor_name_for_unit(name),
        };
        if let Some(locomotor) = locomotor {
            t.set_locomotor_name(locomotor);
        }
        let sets = locomotor_bootstrap::locomotor_set_names_for_unit(name);
        if sets.len() >= 2 {
            t.set_locomotor_set_names(&sets);
        }
        t
    }
}

fn starters(team: Team) -> &'static [Starter] {
    use KindOf::*;
    const HQ: &[KindOf] = &[Structure, CommandCenter, Selectable];
    const SUPPLY: &[KindOf] = &[
        Structure,
        SupplyCenter,
        CannotBuildNearSupplies,
        Selectable,
        Attackable,
    ];
    const POWER: &[KindOf] = &[Structure, PowerPlant, Selectable];
    const BARRACKS: &[KindOf] = &[Structure, FSBarracks, Selectable];
    const FACTORY: &[KindOf] = &[Structure, FSWarFactory, Selectable, Attackable];
    const SOLDIER: &[KindOf] = &[Infantry, Selectable, Attackable];
    const CAR: &[KindOf] = &[Vehicle, Selectable, Attackable];
    const DOZER: &[KindOf] = &[Vehicle, Worker, Dozer, Selectable];

    const USA: &[Starter] = &[
        starter(
            &["USA_CommandCenter", "AmericaCommandCenter"],
            HQ,
            2000.,
            2000,
            300.,
        ),
        starter(
            &["USA_SupplyCenter", "AmericaSupplyCenter"],
            SUPPLY,
            1000.,
            1500,
            200.,
        ),
        starter(
            &["USA_PowerPlant", "AmericaPowerPlant"],
            POWER,
            800.,
            800,
            200.,
        ),
        starter(
            &["USA_Barracks", "AmericaBarracks"],
            BARRACKS,
            1000.,
            500,
            200.,
        ),
        starter(
            &["USA_WarFactory", "AmericaWarFactory"],
            FACTORY,
            1200.,
            1500,
            200.,
        ),
        starter(
            &["USA_Ranger", "AmericaInfantryRanger"],
            SOLDIER,
            120.,
            100,
            100.,
        ),
        starter(
            &["USA_Humvee", "AmericaVehicleHumvee"],
            CAR,
            300.,
            400,
            150.,
        ),
        starter(
            &["AmericaVehicleChinook"],
            &[Vehicle, Aircraft, Harvester, Selectable],
            300.,
            1200,
            300.,
        )
        .build_time(10.),
        starter(
            &["USA_Dozer", "AmericaVehicleDozer"],
            DOZER,
            300.,
            1000,
            200.,
        ),
    ];
    const CHINA: &[Starter] = &[
        starter(
            &["China_CommandCenter", "ChinaCommandCenter"],
            HQ,
            2000.,
            2000,
            300.,
        ),
        starter(
            &["China_SupplyCenter", "ChinaSupplyCenter"],
            SUPPLY,
            1000.,
            1500,
            200.,
        ),
        starter(
            &["China_PowerPlant", "ChinaPowerPlant"],
            POWER,
            800.,
            800,
            200.,
        ),
        starter(
            &["China_Barracks", "ChinaBarracks"],
            BARRACKS,
            1000.,
            500,
            200.,
        ),
        starter(
            &["China_WarFactory", "ChinaWarFactory"],
            FACTORY,
            1200.,
            1500,
            200.,
        ),
        starter(
            &["China_RedGuard", "ChinaInfantryRedguard"],
            SOLDIER,
            100.,
            80,
            100.,
        ),
        starter(
            &["ChinaVehicleSupplyTruck"],
            &[Vehicle, Harvester, Selectable],
            300.,
            600,
            150.,
        )
        .build_time(10.),
        starter(
            &["China_Dozer", "ChinaVehicleDozer"],
            DOZER,
            250.,
            1000,
            150.,
        )
        .builder(5., 300., CHINA_DOZER_LOCOMOTOR),
    ];
    const GLA: &[Starter] = &[
        starter(
            &["GLA_CommandCenter", "GLACommandCenter"],
            &[Structure, CommandCenter, Selectable, Attackable],
            1800.,
            500,
            300.,
        ),
        starter(
            &["GLA_SupplyStash", "GLASupplyStash"],
            SUPPLY,
            900.,
            300,
            200.,
        ),
        starter(
            &["GLA_ArmsDealer", "GLAArmsDealer"],
            FACTORY,
            1100.,
            400,
            200.,
        ),
        starter(&["GLA_Barracks", "GLABarracks"], BARRACKS, 900., 200, 200.),
        starter(
            &["GLA_Soldier", "GLAInfantryRebel"],
            SOLDIER,
            100.,
            80,
            150.,
        ),
        starter(
            &["GLA_Technical", "GLAVehicleTechnical"],
            CAR,
            250.,
            300,
            150.,
        ),
        starter(
            &["GLA_Worker", "GLAInfantryWorker"],
            &[Infantry, Worker, Dozer, Harvester, Selectable],
            100.,
            200,
            100.,
        )
        .builder(3., 200., "FastHumanLocomotor"),
    ];

    match team {
        Team::USA => USA,
        Team::China => CHINA,
        Team::GLA => GLA,
        Team::Neutral => &[],
    }
}

impl GameLogic {
    pub fn ensure_ai_faction_templates(&mut self, team: Team) {
        self.with_own_services_mut(|this| this.ensure_ai_faction_templates_with_services(team))
    }

    fn ensure_ai_faction_templates_with_services(&mut self, team: Team) {
        let _ = weapon_bootstrap::ensure_host_weapon_store();
        for starter in starters(team) {
            for &name in starter.names {
                if let Some(template) = self.definitions.templates.get_mut(name) {
                    starter.fill_missing_vision(template);
                } else {
                    let template = starter.template(name, &self.rules.combat_rules.locomotor_definitions);
                    self.definitions.templates.insert(name.into(), template);
                }
            }
        }
    }
}
