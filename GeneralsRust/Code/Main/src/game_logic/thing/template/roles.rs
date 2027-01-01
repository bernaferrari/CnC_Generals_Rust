//! What a unit is, read from what its definition says it can do.
//!
//! Gameplay asks `object.plays(Role::Saboteur)`, and the answer comes from the
//! modules, KindOf flags, weapons and special powers authored in the unit's INI.
//! A mod's new unit therefore gets the right behaviour whatever it is called,
//! and a wreck or a laser beam that merely shares a unit's name does not.
//! Only bare templates built in code, with no definition, are judged by name.

use super::ThingTemplate;
use crate::assets::ObjectDefinition;
use crate::game_logic::{self as gl, KindOf};

fn holds(text: &str, part: &str) -> bool {
    text.as_bytes().windows(part.len()).any(|w| w.eq_ignore_ascii_case(part.as_bytes()))
}

/// The definition a role is read from.
struct Authored<'a> {
    template: &'a ThingTemplate,
    definition: &'a ObjectDefinition,
}

impl Authored<'_> {
    fn has(&self, class: &str) -> bool {
        self.definition.behavior_modules.iter().any(|m| m.class_name.eq_ignore_ascii_case(class))
    }

    fn kind(&self, kind: KindOf) -> bool {
        self.template.kind_of.contains(&kind)
    }

    /// A KindOf flag the simulation itself does not carry.
    fn authored_kind(&self, kind: &str) -> bool {
        self.definition.attributes.iter().any(|(k, v)| {
            k.eq_ignore_ascii_case("KindOf")
                && v.split_ascii_whitespace().any(|flag| flag.eq_ignore_ascii_case(kind))
        })
    }

    /// Some module has `field` set to something naming `token`.
    fn names(&self, field: &str, token: &str) -> bool {
        self.definition.behavior_modules.iter().any(|m| {
            m.attribute(field)
                .is_some_and(|v| holds(v, token))
        })
    }

    fn power(&self, prefix: &str) -> bool {
        self.definition.behavior_modules.iter().any(|m| {
            m.attribute("SpecialPowerTemplate")
                .and_then(|v| v.trim().get(..prefix.len()))
                .is_some_and(|v| v.eq_ignore_ascii_case(prefix))
        })
    }

    /// Carries a weapon of this family (upgraded and general-specific variants included).
    fn weapon(&self, family: &str) -> bool {
        self.definition.weapon_sets.iter().any(|set| {
            [&set.primary_weapon, &set.secondary_weapon, &set.tertiary_weapon]
                .into_iter()
                .flatten()
                .any(|w| holds(w, family))
        })
    }

    fn side(&self, side: &str) -> bool {
        self.definition
            .attributes
            .iter()
            .any(|(k, v)| k.eq_ignore_ascii_case("Side") && v.trim().eq_ignore_ascii_case(side))
    }

    fn transport_heals(&self) -> bool {
        self.definition.behavior_modules.iter().any(|m| {
            m.class_name.eq_ignore_ascii_case("TransportContain")
                && m.attribute("HealthRegen%PerSec")
                    .and_then(|v| v.trim().parse::<f32>().ok())
                    .is_some_and(|v| v > 0.)
        })
    }

    fn humvee_transport(&self) -> bool {
        self.definition.behavior_modules.iter().any(|m| {
            m.class_name.eq_ignore_ascii_case("TransportContain")
                && m.attribute("Slots")
                    .and_then(|v| v.trim().parse::<usize>().ok())
                    == Some(gl::host_humvee::HUMVEE_TRANSPORT_SLOTS)
                && m.attribute("PassengersAllowedToFire")
                    .is_some_and(|v| v.trim().eq_ignore_ascii_case("Yes"))
        }) && !self.has("AssaultTransportAIUpdate")
            && !self.has("BattleBusSlowDeathBehavior")
            && !self.has("ChinookAIUpdate")
    }
}

macro_rules! roles {
    ($($(#[$doc:meta])* $role:ident : $rule:expr, $name:path;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(crate) enum Role { $($(#[$doc])* $role),* }

        fn read(unit: &Authored<'_>) -> u128 {
            let mut set = 0;
            $(if ($rule as fn(&Authored<'_>) -> bool)(unit) { set |= 1 << Role::$role as u32; })*
            set
        }

        fn guess(name: &str) -> u128 {
            let mut set = 0;
            $(if $name(name) { set |= 1 << Role::$role as u32; })*
            set
        }
    };
}

roles! {
    JetSlowDeath: |u| u.has("JetSlowDeathBehavior"), gl::host_jet_slow_death::is_jet_slow_death_template;
    HelicopterSlowDeath: |u| u.has("HelicopterSlowDeathBehavior"), gl::host_helicopter_slow_death::is_helicopter_slow_death_template;
    /// Lifts supplies and passengers, by rope if need be.
    Chinook: |u| u.has("ChinookAIUpdate"), gl::host_combat_chinook::is_chinook_hull_template;
    ChinookCollector: |u| u.has("ChinookAIUpdate"), gl::host_supply_gather::is_chinook_supply_collector;
    CleanupCaster: |u| u.has("CleanupAreaPower"), gl::host_cleanup_area::is_cleanup_area_caster;
    Terrorist: |u| u.has("ConvertToCarBombCrateCollide"), gl::host_terrorist::is_terrorist_template;
    TunnelDefender: |u| u.weapon("TunnelDefenderRocketWeapon"), gl::host_rpg_trooper::is_rpg_trooper_template;
    PropagandaTower: |u| u.has("PropagandaTowerBehavior"), gl::host_propaganda::is_propaganda_tower;
    /// Falls over when pushed: trees, poles, signs.
    Topples: |u| u.has("ToppleUpdate") || u.kind(KindOf::Shrubbery), gl::host_topple::is_topple_capable_template;
    Saboteur: |u| u.has("SabotageSupplyCenterCrateCollide") || u.has("SabotageCommandCenterCrateCollide")
        || u.has("SabotageMilitaryFactoryCrateCollide") || u.has("SabotagePowerPlantCrateCollide")
        || u.has("SabotageSuperweaponCrateCollide"), gl::host_saboteur::is_saboteur_template;
    AircraftCarrier: |u| u.authored_kind("AIRCRAFT_CARRIER"), gl::host_saboteur::is_aircraft_carrier_template;
    BattleBus: |u| u.has("BattleBusSlowDeathBehavior"), gl::host_battle_bus::is_battle_bus_template;
    Technical: |u| u.names("ScienceRequired", "SCIENCE_TechnicalTraining"), gl::host_technical::is_technical_template;
    ListeningOutpost: |u| u.kind(KindOf::RevealsEnemyPaths), gl::host_listening_outpost::is_listening_outpost_template;
    TroopCrawler: |u| u.has("AssaultTransportAIUpdate") && !u.kind(KindOf::RevealsEnemyPaths)
        || u.weapon("Infa_ChinaVehicleTroopCrawlerDummyWeapon"), gl::host_troop_crawler::is_troop_crawler_template;
    Humvee: |u| u.humvee_transport(), gl::host_humvee::is_humvee_template;
    MicrowaveTank: |u| u.weapon("MicrowaveTankBuildingClearer"), gl::host_microwave::is_microwave_tank;
    PointDefense: |u| u.has("PointDefenseLaserUpdate"), gl::host_point_defense::is_point_defense_carrier;
    Pilot: |u| u.has("PilotFindVehicleUpdate"), gl::host_usa_pilot::is_pilot_template;
    SeeksHealing: |u| u.has("AutoFindHealingUpdate"), gl::host_usa_pilot::is_auto_find_healing_template;
    /// Heals the passengers it carries.
    Ambulance: |u| u.has("CleanupAreaPower") && u.transport_heals(), gl::host_heal::is_ambulance_healer;
    NuclearTank: |u| u.names("DeathWeapon", "NuclearTankDeathWeapon"), gl::host_nuclear_tanks::is_nuclear_tanks_eligible;
    NukeGeneral: |u| u.side("ChinaNukeGeneral"), gl::host_nuclear_tanks::is_nuke_general_nuclear_tanks;
    ToxinGeneral: |u| u.side("GLAToxinGeneral"), gl::host_toxin_tractor::is_chem_general_template;
    SentryDrone: |u| u.weapon("SentryDroneGun"), gl::host_sentry_drone::is_sentry_drone_template;
    EmpHardened: |u| u.kind(KindOf::EmpHardened), gl::host_emp_pulse::is_emp_hardened_name;
    /// C++ `ContainModuleInterface::isBustable`.
    Bunker: |u| u.has("GarrisonContain") || u.has("TunnelContain") || u.has("CaveContain"), gl::host_bunker_buster::is_bunker_structure_name;
    TankHunter: |u| u.power("SpecialAbilityTankHunterTNTAttack"), gl::host_tank_hunter::is_tank_hunter_template;
    MissileDefender: |u| u.power("SpecialAbilityMissileDefenderLaserGuided"), gl::host_missile_defender::is_missile_defender_template;
    BlackLotus: |u| u.power("SpecialAbilityBlackLotus"), gl::host_hero_abilities::is_black_lotus_template;
    CashHackTarget: |u| u.authored_kind("CASH_GENERATOR") || u.kind(KindOf::FSSupplyCenter), gl::host_hero_abilities::is_cash_hack_target_template;
    BlackMarket: |u| u.has("AutoDepositUpdate") && !u.kind(KindOf::TechBuilding), gl::host_black_market::is_black_market_template;
    FakeBlackMarket: |u| u.has("AutoDepositUpdate") && u.kind(KindOf::FSFake), gl::host_black_market::is_fake_black_market_template;
    OilDerrick: |u| u.has("AutoDepositUpdate") && u.kind(KindOf::TechBuilding), gl::host_oil_derrick::is_oil_derrick_template;
    SupplyDropZone: |u| u.kind(KindOf::FSSupplyDropzone), gl::host_supply_drop_zone::is_supply_drop_zone_template;
    Worker: |u| u.has("WorkerAIUpdate"), gl::host_gla_worker::is_gla_worker_template;
    WaveGuide: |u| u.has("WaveGuideUpdate"), gl::host_wave_guide::is_wave_guide_template;
    SpyVision: |u| u.has("SpyVisionUpdate"), gl::host_satellite_hack::object_authors_spy_vision_update;
    StrategyCenter: |u| u.has("BattlePlanUpdate"), gl::host_strategy_center::is_strategy_center_template;
    /// Has the "hunt for something to do with this button" script order.
    ButtonHunter: |u| u.has("CommandButtonHuntUpdate"), gl::host_command_button_hunt::is_command_button_hunt_template;
    AngryMob: |u| u.kind(KindOf::MobNexus), gl::host_angry_mob::is_angry_mob_nexus_template;
    DroneMaster: |u| u.names("UpgradeObject", "Drone"), gl::host_slave_drones::is_slave_drone_master_template;
    ScudLauncher: |u| u.weapon("SCUDLauncherGun"), gl::host_scud_launcher::is_scud_launcher_template;
    FireBase: |u| u.weapon("FireBaseHowitzerGun"), gl::host_fire_base::is_fire_base_template;
}

/// The roles of one template, valid while its definition stays the same.
#[derive(Clone, Debug, Default)]
pub(crate) struct Roles(std::sync::OnceLock<(usize, u128)>);

impl ThingTemplate {
    pub(crate) fn plays(&self, role: Role) -> bool {
        let definition = self.modules.receiving_object_definition.as_deref();
        let source = definition.map_or(0, |d| std::ptr::from_ref(d).addr());
        let judge = || match definition {
            Some(definition) => read(&Authored { template: self, definition }),
            None => guess(&self.name),
        };
        let (known, set) = *self.classification.roles.0.get_or_init(|| (source, judge()));
        let set = if known == source { set } else { judge() };
        set & (1 << role as u32) != 0
    }
}

impl gl::Object {
    pub(crate) fn plays(&self, role: Role) -> bool {
        self.get_template().plays(role)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::ini_parser::BehaviorModuleDefinition;
    use std::sync::Arc;

    fn admitted_template(name: &str, modules: Vec<BehaviorModuleDefinition>) -> ThingTemplate {
        let mut def = ObjectDefinition::new(name.to_string());
        def.behavior_modules = modules;
        let mut template = ThingTemplate::new(name);
        template.modules.receiving_object_definition = Some(Arc::new(def));
        template
    }

    fn module(class_name: &str, attrs: &[(&str, &str)]) -> BehaviorModuleDefinition {
        let attributes = attrs
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect();
        BehaviorModuleDefinition {
            class_name: class_name.to_string(),
            module_tag: Some("ModuleTag_Test".to_string()),
            attributes,
        }
    }

    #[test]
    fn renamed_admitted_humvee_transport_matches_role_humvee() {
        let transport = module(
            "TransportContain",
            &[("Slots", "5"), ("PassengersAllowedToFire", "Yes")],
        );
        let custom = admitted_template("CustomScoutCar", vec![transport.clone()]);
        assert!(custom.plays(Role::Humvee));

        // Other transports sharing Slots=5 / PassengersAllowedToFire must not match.
        for excluded in [
            "AssaultTransportAIUpdate",
            "BattleBusSlowDeathBehavior",
            "ChinookAIUpdate",
        ] {
            let other = admitted_template(
                "CustomOtherTransport",
                vec![transport.clone(), module(excluded, &[])],
            );
            assert!(!other.plays(Role::Humvee), "{excluded} must not match Role::Humvee");
        }
    }

    #[test]
    fn renamed_admitted_modded_humvee_without_transport_does_not_match_role_humvee() {
        let modded = admitted_template("ModdedHumvee", vec![]);
        assert!(!modded.plays(Role::Humvee));
    }
}
