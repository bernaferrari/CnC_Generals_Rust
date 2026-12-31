//! Authored upgrade modules applied through the UpgradeMux trigger rules.
//!
//! Mirrors C++ `UpgradeMux::attemptUpgrade` / `testUpgradeConditions`
//! (GeneralsMD/Code/GameEngine/Source/GameLogic/Object/Upgrade/UpgradeModule.cpp)
//! and `MaxHealthUpgrade::upgradeImplementation` (MaxHealthUpgrade.cpp): an
//! Object raises its body's maximum health only because its template authors
//! a `MaxHealthUpgrade` whose `TriggeredBy` names the completed upgrade. No
//! unit or template name selects a recipient.
use super::super::*;
use game_engine::common::system::upgrade::{MaxHealthChangeType, MaxHealthUpgradeModuleData};

enum PlantPowerBonus {
    ControlRods(String),
    Overcharge,
}

const CONTROL_RODS_UPGRADE_KEY_PREFIX: &str = "PowerPlantUpgrade#";

pub(super) fn control_rods_upgrade_key(index: usize, tag: Option<&str>) -> String {
    // Number both tagged and anonymous slots so their keys cannot collide.
    format!("{CONTROL_RODS_UPGRADE_KEY_PREFIX}{index}:{}", tag.unwrap_or_default())
}

/// Parse the C++ `UpgradeMuxData` trigger fields of one authored module.
pub(crate) fn upgrade_mux_data(
    module: &crate::assets::ini_parser::BehaviorModuleDefinition,
) -> crate::game_logic::UpgradeMuxTriggers {
    let tokens = |key: &str| -> Vec<String> {
        module
            .attribute(key)
            .map(|v| v.split_whitespace().map(str::to_owned).collect())
            .unwrap_or_default()
    };
    crate::game_logic::UpgradeMuxTriggers {
        triggered_by: tokens("TriggeredBy"),
        conflicts_with: tokens("ConflictsWith"),
        requires_all: module
            .attribute("RequiresAllTriggers")
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("yes") || v.trim() == "1"),
    }
}

fn upgrade_mux_triggers(
    module: &crate::assets::ini_parser::BehaviorModuleDefinition,
    has: &impl Fn(&str) -> bool,
) -> bool {
    upgrade_mux_data(module).satisfied_by(has)
}

/// Armor and command overrides for raw templates without admitted behavior modules.
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct RawTemplateFlagUpgrades {
    /// ArmorUpgrade -> `setArmorSetFlag(ARMORSET_PLAYER_UPGRADE)`.
    pub armor_set: bool,
    chemical_suit: bool,
    /// CommandSetUpgrade -> `setCommandSetStringOverride(CommandSet)`.
    pub command_set: Option<String>,
}

impl RawTemplateFlagUpgrades {
    /// Evaluate `template`'s authored modules against `has(upgrade)`.
    fn triggered(
        template: &ThingTemplate,
        has: impl Fn(&str) -> bool,
    ) -> Self {
        let mut out = Self::default();
        let Some(definition) = template.modules.receiving_object_definition.as_deref() else {
            return out;
        };
        for module in &definition.behavior_modules {
            let class = module.class_name.as_str();
            let is = |name: &str| class.eq_ignore_ascii_case(name);
            if !(is("ArmorUpgrade") || is("CommandSetUpgrade"))
                || !upgrade_mux_triggers(module, &has)
            {
                continue;
            }
            if is("ArmorUpgrade") {
                use crate::game_logic::host_upgrades::UPGRADE_AMERICA_CHEMICAL_SUITS;
                out.armor_set = true;
                out.chemical_suit |= module.attribute("TriggeredBy").is_some_and(|names| {
                    names.split_whitespace().any(|name| {
                        name.eq_ignore_ascii_case(UPGRADE_AMERICA_CHEMICAL_SUITS)
                    })
                });
            } else {
                // CommandSetUpgrade.cpp: TriggerAlt selects CommandSetAlt.
                let alt = module
                    .attribute("TriggerAlt")
                    .map(str::trim)
                    .filter(|name| !name.is_empty() && has(name))
                    .and_then(|_| module.attribute("CommandSetAlt"));
                if let Some(set) = alt.or_else(|| module.attribute("CommandSet")) {
                    out.command_set = Some(set.trim().to_owned());
                }
            }
        }
        out
    }
}

/// Whether the template authors a `StealthUpgrade` triggered by `has`
/// (StealthUpgrade.cpp: `upgradeImplementation` sets OBJECT_STATUS_CAN_STEALTH
/// for the module's owner). Camouflage and Camo Netting both arrive through
/// this module; no unit or structure name selects the recipient.
pub(crate) fn authors_triggered_stealth_upgrade(
    template: &ThingTemplate,
    has: impl Fn(&str) -> bool,
) -> bool {
    template.stealth.stealth_upgrades.iter().any(|rules| rules.satisfied_by(&has))
}

impl Object {
    /// Apply raw-template flags for objects without admitted behavior modules.
    pub(crate) fn apply_raw_template_flag_upgrades(
        &mut self,
        extra: impl Fn(&str) -> bool,
    ) -> RawTemplateFlagUpgrades {
        let applied = RawTemplateFlagUpgrades::triggered(&self.thing().template, |name| {
            extra(name) || self.has_upgrade_tag(name)
        });
        if applied.armor_set && !self.is_inactive_body() {
            self.set_armor_set_player_upgrade(true);
        }
        if applied.chemical_suit {
            self.apply_chemical_suit_decal();
        }
        if let Some(set) = applied.command_set.clone() {
            self.set_command_set_override(Some(set));
        }
        applied
    }

    /// C++ `StealthUpgrade::upgradeImplementation` (StealthUpgrade.cpp:27-42)
    /// for this Object's authored StealthUpgrade modules triggered by its
    /// upgrade mask plus `extra`: `setStatus(OBJECT_STATUS_CAN_STEALTH)`; the
    /// StealthUpdate then cloaks once its StealthDelay has passed. Returns
    /// whether a module executed.
    pub(crate) fn run_raw_template_stealth_upgrades(&mut self, extra: impl Fn(&str) -> bool) -> bool {
        if !authors_triggered_stealth_upgrade(&self.thing().template, |name| {
            extra(name) || self.has_upgrade_tag(name)
        }) {
            return false;
        }
        self.sensors.concealment.innate_stealth = true;
        true
    }

    /// C++ `Object::updateUpgradeModules` for `LocomotorSetUpgrade`
    /// (LocomotorSetUpgrade.cpp): run the template's authored module when its
    /// UpgradeMux triggers are satisfied by `has` (the owning player's
    /// completed upgrades for a new object). Returns whether a module
    /// executed. No unit or upgrade name selects the recipient.
    pub(crate) fn apply_authored_locomotor_set_upgrade_for_mask(
        &mut self,
        has: impl Fn(&str) -> bool,
        locomotors: Option<&game_engine::common::ini::ini_locomotor::LocomotorStore>,
    ) -> bool {
        let triggered = self
            .thing()
            .template
            .modules.receiving_object_definition
            .as_deref()
            .is_some_and(|definition| {
                definition.behavior_modules.iter().any(|module| {
                    module.class_name.eq_ignore_ascii_case("LocomotorSetUpgrade")
                        && upgrade_mux_triggers(module, &has)
                })
            });
        if triggered {
            self.set_locomotor_upgrade_in(true, locomotors);
        }
        triggered
    }

    /// C++ MaxHealthUpgrade.cpp:56-68. The ordered world callback owns mux
    /// admission, FX/removals and the execution latch; this is only the body
    /// operation, shared by object grants, player research and object birth.
    pub(crate) fn apply_authored_max_health_upgrade(
        &mut self,
        data: &MaxHealthUpgradeModuleData,
    ) {
        use crate::game_logic::object::MaxHealthChange;
        let change = match data.change_type() {
            MaxHealthChangeType::SameCurrentHealth => MaxHealthChange::KeepCurrent,
            MaxHealthChangeType::PreserveRatio => MaxHealthChange::PreserveRatio,
            MaxHealthChangeType::AddCurrentHealthToo => MaxHealthChange::AddToCurrent,
            MaxHealthChangeType::FullyHeal => MaxHealthChange::FullyHeal,
        };
        self.set_body_max_health_with_mode(self.active_body_ledger.health.maximum + data.add_max_health(), change);
    }

    /// Raw-template adapter for `ModelConditionUpgrade` / `SubObjectsUpgrade::upgradeImplementation`
    /// (ModelConditionUpgrade.cpp:60-67, SubObjectsUpgrade.cpp:75-117) for
    /// every authored module whose UpgradeMux `has` satisfies, each once
    /// (`UpgradeMux::m_upgradeExecuted`). Returns the shown sub-object names.
    pub(crate) fn run_raw_template_visual_upgrades(
        &mut self,
        has: impl Fn(&str) -> bool,
    ) -> Vec<String> {
        let model_condition = self.thing().template.upgrades.model_condition_upgrades.clone();
        let sub_objects = self.thing().template.upgrades.sub_objects_upgrades.clone();
        for module in &model_condition {
            if module.mux.satisfied_by(&has)
                && self
                    .armament.upgrades.applied_upgrades
                    .insert(format!("ModelConditionUpgrade#{}", module.tag))
                && let Some(bit) = module.condition_bit
            {
                self.model_condition_bits |= 1u128 << bit;
            }
        }
        let mut shown = Vec::new();
        for module in &sub_objects {
            if !module.mux.satisfied_by(&has)
                || !self
                    .armament.upgrades.applied_upgrades
                    .insert(format!("SubObjectsUpgrade#{}", module.tag))
            {
                continue;
            }
            let show: Vec<&str> = module.show.iter().map(String::as_str).collect();
            let hide: Vec<&str> = module.hide.iter().map(String::as_str).collect();
            self.display.appearance.sub_object_visibility.apply_show_hide(&show, &hide);
            shown.extend(module.show.iter().cloned());
        }
        shown
    }
}

/// Whether the template authors a `SpecialAbilityUpdate` for the named
/// special power and an `UnpauseSpecialPowerUpgrade` for it that `has`
/// triggers (the StartsPaused ability is usable only after the upgrade).
pub(crate) fn authors_unpaused_ability(
    template: &ThingTemplate,
    power_template: &str,
    has: impl Fn(&str) -> bool,
) -> bool {
    let Some(definition) = template.modules.receiving_object_definition.as_deref() else {
        return false;
    };
    let names_power = |module: &crate::assets::ini_parser::BehaviorModuleDefinition| {
        module
            .attribute("SpecialPowerTemplate")
            .is_some_and(|name| name.trim().eq_ignore_ascii_case(power_template))
    };
    definition.behavior_modules.iter().any(|module| {
        module.class_name.eq_ignore_ascii_case("SpecialAbilityUpdate") && names_power(module)
    }) && definition.behavior_modules.iter().any(|module| {
        module
            .class_name
            .eq_ignore_ascii_case("UnpauseSpecialPowerUpgrade")
            && names_power(module)
            && upgrade_mux_triggers(module, &has)
    })
}

impl GameLogic {
    /// Booby Trap planting (SpecialAbilityBoobyTrap): the Object's authored
    /// modules plus the upgrades it or its controlling Player completed.
    pub(crate) fn object_may_plant_booby_trap(&self, id: ObjectId) -> bool {
        let Some(object) = self.objects.get(&id) else {
            return false;
        };
        let owner = object.owner_player_id.and_then(|pid| self.roster.players.get(&pid));
        authors_unpaused_ability(&object.thing().template, "SpecialAbilityBoobyTrap", |name| {
            object.has_upgrade_tag(name) || owner.is_some_and(|p| p.has_unlocked_upgrade(name))
        })
    }
}

impl Object {
    /// Run this Object's authored `PowerPlantUpgrade` modules whose UpgradeMux
    /// triggers `has` satisfies (PowerPlantUpgrade.cpp `upgradeImplementation`),
    /// each at most once. Returns the template's bonus and the number of
    /// modules that earned it.
    pub(crate) fn run_authored_power_plant_upgrades(
        &mut self,
        has: impl Fn(&str) -> bool,
    ) -> Option<(i32, usize)> {
        let definition = self.thing().template.modules.receiving_object_definition.clone()?;
        let mut executed = 0;
        for (index, module) in definition
            .behavior_modules
            .iter()
            .filter(|module| module.class_name.eq_ignore_ascii_case("PowerPlantUpgrade"))
            .enumerate()
        {
            let key = control_rods_upgrade_key(index, module.module_tag.as_deref());
            if upgrade_mux_triggers(module, &has) && self.armament.upgrades.applied_upgrades.insert(key) {
                executed += 1;
            }
        }
        (executed != 0).then(|| (self.get_template().power_plant.energy_bonus.unwrap_or(0), executed))
    }

    /// A completed rod module and an enabled overcharge each own a bonus.
    /// Replay these callbacks in authored order during load, capture and removal.
    fn active_plant_power_bonuses(&self) -> impl Iterator<Item = (usize, PlantPowerBonus)> + '_ {
        let has_control_rods = self
            .armament.upgrades.applied_upgrades
            .iter()
            .any(|key| key.starts_with(CONTROL_RODS_UPGRADE_KEY_PREFIX));
        let template = self.get_template();
        let mut overcharge = self.work.production.overcharge_enabled && template.supports_overcharge();
        let mut rod_index = 0;
        template
            .modules.receiving_object_definition
            .iter()
            .filter(move |_| has_control_rods || overcharge)
            .flat_map(|definition| &definition.behavior_modules)
            .enumerate()
            .filter_map(move |(source_index, module)| {
                if has_control_rods && module.class_name.eq_ignore_ascii_case("PowerPlantUpgrade") {
                    let key = control_rods_upgrade_key(rod_index, module.module_tag.as_deref());
                    rod_index += 1;
                    self.armament.upgrades.applied_upgrades
                        .contains(&key)
                        .then_some((source_index, PlantPowerBonus::ControlRods(key)))
                } else if overcharge && module.class_name.eq_ignore_ascii_case("OverchargeBehavior")
                {
                    overcharge = false;
                    Some((source_index, PlantPowerBonus::Overcharge))
                } else {
                    None
                }
            })
    }

    pub(super) fn active_plant_power_bonus_count(&self) -> usize {
        self.active_plant_power_bonuses().count()
    }

    pub(super) fn active_plant_power_bonus_output(&self) -> i32 {
        let amount = self.get_template().power_plant.energy_bonus.unwrap_or(0);
        if amount == 0 {
            return 0;
        }
        amount.wrapping_mul(self.active_plant_power_bonus_count() as i32)
    }
}

impl GameLogic {
    /// `PowerPlantUpgrade::upgradeImplementation` for one Object: run its
    /// authored modules, then add the EnergyBonus and `extendRods(TRUE)`.
    pub(in crate::game_logic) fn apply_authored_power_plant_upgrades(
        &mut self,
        id: ObjectId,
        has: impl Fn(&str) -> bool,
    ) -> bool {
        let Some((bonus, executed)) = self
            .objects
            .get_mut(&id)
            .and_then(|object| object.run_authored_power_plant_upgrades(has))
        else {
            return false;
        };
        self.complete_power_plant_upgrade(id, bonus, executed);
        true
    }

    /// Player::addPowerBonus + PowerPlantUpdate::extendRods(TRUE).
    pub(in crate::game_logic) fn complete_power_plant_upgrade(
        &mut self,
        id: ObjectId,
        bonus: i32,
        executed: usize,
    ) {
        for _ in 0..executed {
            self.change_object_power_bonus(id, bonus);
            let _ = self.begin_power_plant_rods_extend(id);
        }
    }

    /// Transfer one active PowerPlantUpgrade or OverchargeBehavior contribution.
    pub(in crate::game_logic) fn capture_plant_power_bonus_slot(
        &mut self,
        id: ObjectId,
        source_index: usize,
        old_owner: Option<u32>,
        new_owner: Option<u32>,
    ) {
        let Some(object) = self.objects.get(&id).filter(|object| {
            !object.has_disabled_type()
                && object.active_plant_power_bonuses().any(|(index, _)| index == source_index)
        }) else {
            return;
        };
        let bonus = object.get_template().power_plant.energy_bonus.unwrap_or(0);
        self.signal_power_bonus(old_owner, bonus.wrapping_neg());
        self.signal_power_bonus(new_owner, bonus);
    }

    /// PowerPlantUpgrade and OverchargeBehavior each own their power contribution.
    pub(super) fn delete_plant_power_bonus_slot(&mut self, id: ObjectId, source_index: usize) {
        let Some(bonus) = self.objects.get(&id).and_then(|object| {
            object
                .active_plant_power_bonuses()
                .find(|(index, _)| *index == source_index)
                .map(|(_, bonus)| bonus)
        }) else {
            return;
        };
        self.remove_plant_power_bonus(id, bonus);
    }

    pub(super) fn remove_plant_power_bonuses_on_delete(&mut self, id: ObjectId) {
        let Some(object) = self.objects.get(&id) else {
            return;
        };
        let bonuses: Vec<_> = object.active_plant_power_bonuses().collect();
        for (_, bonus) in bonuses {
            self.remove_plant_power_bonus(id, bonus);
        }
    }

    fn remove_plant_power_bonus(&mut self, id: ObjectId, bonus: PlantPowerBonus) {
        let Some(object) = self.objects.get(&id) else {
            return;
        };
        let delta = object
            .get_template()
            .power_plant.energy_bonus
            .unwrap_or(0)
            .wrapping_neg();
        let Some(object) = self.change_object_power_bonus(id, delta) else {
            return;
        };
        match bonus {
            PlantPowerBonus::ControlRods(key) => {
                object.armament.upgrades.applied_upgrades.remove(&key);
            }
            PlantPowerBonus::Overcharge => object.set_overcharge_enabled(false),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::game_logic::{GameLogic, Player, Team};
    use game_engine::common::system::upgrade::UpgradeType;

    fn admit(world: &mut GameLogic, name: &str, modules: &str) {
        world.add_player(Player::new(0, Team::USA, "Owner", true));
        world.add_player(Player::new(1, Team::USA, "Other owner", false));
        for (upgrade, kind) in [
            ("Upgrade_TestPlating", "PLAYER"),
            ("Upgrade_TestObjectPlating", "OBJECT"),
            ("Upgrade_TestBlockPlating", "OBJECT"),
            ("Upgrade_Other", "OBJECT"),
            ("Upgrade_AmericaCompositeArmor", "PLAYER"),
        ] {
            crate::game_logic::host_upgrade_rules::register_test_upgrade(
                world, upgrade, kind, 0, 1,
            );
        }
        world
            .admit_receiving_module_content(
                crate::assets::ReceivingObjectContent::from_sources([(
                    "receiving-max-health.ini".into(),
                    format!(
                        "Object {name}\nKindOf = VEHICLE SELECTABLE\nBody = ActiveBody BodyTag\nMaxHealth = 200\nInitialHealth = 200\nEnd\n{modules}End\n"
                    ),
                )])
                .unwrap(),
            )
            .unwrap();
    }

    const ARMOR: &str = "Behavior = MaxHealthUpgrade ArmorTag\nTriggeredBy = Upgrade_TestPlating\nAddMaxHealth = 100.0\nChangeType = ADD_CURRENT_HEALTH_TOO\nEnd\n";

    #[test]
    fn control_rod_modules_credit_only_the_slots_that_ran() {
        let mut world = GameLogic::new();
        admit(
            &mut world,
            "TwinRods",
            "EnergyProduction = 20\nEnergyBonus = 5\n\
             Behavior = PowerPlantUpgrade PrimaryRods\nTriggeredBy = Upgrade_TestPlating\nEnd\n\
             Behavior = PowerPlantUpgrade ExtraRods\nTriggeredBy = Upgrade_Other\nEnd\n",
        );
        let id = world.create_object_for_player("TwinRods", 0, glam::Vec3::ZERO).unwrap();
        assert!(world.apply_authored_power_plant_upgrades(id, |name| name == "Upgrade_Other"));
        assert_eq!(world.objects[&id].active_plant_power_bonus_count(), 1);
        assert_eq!(world.objects[&id].work.production.power_provided, 25);
        assert!(world.apply_authored_power_plant_upgrades(id, |_| true));
        assert_eq!(world.objects[&id].active_plant_power_bonus_count(), 2);
        assert_eq!(world.objects[&id].work.production.power_provided, 30);
        assert!(!world.apply_authored_power_plant_upgrades(id, |_| true));
    }

    #[test]
    fn authored_max_health_upgrade_applies_once_to_any_template_name() {
        let mut world = GameLogic::new();
        admit(&mut world, "PlainHauler", ARMOR);
        let id = world.create_object_for_player("PlainHauler", 0, glam::Vec3::ZERO).unwrap();
        // Object::giveUpgrade accepts even a Type=PLAYER template.
        world.apply_upgrade_to_object(id, "Upgrade_TestPlating");
        let object = world.host_object(id).unwrap();
        assert_eq!((object.active_body_ledger.health.maximum, object.active_body_ledger.health.current), (300.0, 300.0));
        assert!(object.armament.upgrades.completed_object_upgrades.contains("Upgrade_TestPlating"));
        assert!(!world.roster.players[&0].has_unlocked_upgrade("Upgrade_TestPlating"));
        world.apply_upgrade_to_object(id, "Upgrade_TestPlating");
        assert_eq!(world.host_object(id).unwrap().active_body_ledger.health.maximum, 300.0);
    }

    #[test]
    fn composite_armor_named_template_without_module_is_unchanged() {
        let mut world = GameLogic::new();
        admit(&mut world, "AmericaTankCrusader", "");
        let id = world
            .create_object_for_player("AmericaTankCrusader", 0, glam::Vec3::ZERO)
            .unwrap();
        world.apply_upgrade_to_object(id, "Upgrade_AmericaCompositeArmor");
        assert_eq!(world.host_object(id).unwrap().active_body_ledger.health.maximum, 200.0);
    }

    #[test]
    fn untriggered_module_and_default_change_type_keep_current_health() {
        let mut world = GameLogic::new();
        admit(
            &mut world,
            "PlainHauler",
            "Behavior = MaxHealthUpgrade ArmorTag\nTriggeredBy = Upgrade_TestPlating\nAddMaxHealth = 50.0\nEnd\n",
        );
        let id = world.create_object_for_player("PlainHauler", 0, glam::Vec3::ZERO).unwrap();
        world.apply_upgrade_to_object(id, "Upgrade_Other");
        assert_eq!(world.host_object(id).unwrap().active_body_ledger.health.maximum, 200.0);
        world.apply_upgrade_to_object(id, "Upgrade_TestPlating");
        let object = world.host_object(id).unwrap();
        // SAME_CURRENTHEALTH: maximum grows, current stays.
        assert_eq!((object.active_body_ledger.health.maximum, object.active_body_ledger.health.current), (250.0, 200.0));
    }

    #[test]
    fn max_health_live_research_and_birth_use_only_the_controlling_player() {
        let mut world = GameLogic::new();
        admit(&mut world, "PlainHauler", ARMOR);
        let owned = world.create_object_for_player("PlainHauler", 0, glam::Vec3::ZERO).unwrap();
        let other = world.create_object_for_player("PlainHauler", 1, glam::Vec3::ZERO).unwrap();
        world.roster.players.get_mut(&0).unwrap().complete_researched_upgrade(
            "Upgrade_TestPlating", UpgradeType::Player,
        );
        world.apply_host_upgrade_complete(Team::USA, 0, "Upgrade_TestPlating");
        assert_eq!(world.host_object(owned).unwrap().active_body_ledger.health.maximum, 300.0);
        assert_eq!(world.host_object(other).unwrap().active_body_ledger.health.maximum, 200.0);
        assert!(world.host_object(owned).unwrap().armament.upgrades.completed_object_upgrades.is_empty());
        let born = world.create_object_for_player("PlainHauler", 0, glam::Vec3::ZERO).unwrap();
        assert_eq!(world.host_object(born).unwrap().active_body_ledger.health.maximum, 300.0);
        assert!(world.host_object(born).unwrap().armament.upgrades.completed_object_upgrades.is_empty());
        for id in [owned, born, other] {
            world.objects.get_mut(&id).unwrap().take_damage_from_immediate(
                250.0, None, world.timing.frame, &mut world.feedback.health_events,
            );
        }
        for id in [owned, born] {
            let object = world.host_object(id).unwrap();
            assert!(object.is_alive());
            assert_eq!(object.active_body_ledger.health.current, 50.0,
                "combat must consume the upgraded live body, not just a display maximum");
        }
        assert!(!world.host_object(other).unwrap().is_alive());
    }

    #[test]
    fn max_health_object_completion_combines_masks_and_honors_conflicts() {
        let mut world = GameLogic::new();
        admit(&mut world, "PlainHauler",
            "Behavior = MaxHealthUpgrade ArmorTag\nTriggeredBy = Upgrade_TestPlating Upgrade_TestObjectPlating\nRequiresAllTriggers = Yes\nConflictsWith = Upgrade_TestBlockPlating\nAddMaxHealth = 100\nChangeType = ADD_CURRENT_HEALTH_TOO\nEnd\n");
        let owned = world.create_object_for_player("PlainHauler", 0, glam::Vec3::ZERO).unwrap();
        let peer = world.create_object_for_player("PlainHauler", 0, glam::Vec3::ZERO).unwrap();
        world.roster.players.get_mut(&0).unwrap().complete_researched_upgrade(
            "Upgrade_TestPlating", UpgradeType::Player,
        );
        world.apply_host_upgrade_complete(Team::USA, 0, "Upgrade_TestPlating");
        assert_eq!(world.host_object(owned).unwrap().active_body_ledger.health.maximum, 200.0);
        world.apply_upgrade_to_object(owned, "Upgrade_TestBlockPlating");
        world.record_host_upgrade_queued(0, Team::USA, "Upgrade_TestObjectPlating", Some(owned));
        world.apply_host_upgrade_complete(Team::USA, 0, "Upgrade_TestObjectPlating");
        assert_eq!(world.host_object(owned).unwrap().active_body_ledger.health.maximum, 200.0);
        assert!(world.remove_object_upgrade_with_receiving_rules(owned, "Upgrade_TestBlockPlating"));
        world.apply_upgrade_to_object(owned, "Upgrade_TestObjectPlating");
        assert_eq!(world.host_object(owned).unwrap().active_body_ledger.health.maximum, 300.0);
        assert_eq!(world.host_object(peer).unwrap().active_body_ledger.health.maximum, 200.0);
        assert!(!world.roster.players[&0].has_unlocked_upgrade("Upgrade_TestObjectPlating"));
        assert!(world.remove_object_upgrade_with_receiving_rules(owned, "Upgrade_TestObjectPlating"));
        assert_eq!(world.host_object(owned).unwrap().active_body_ledger.health.maximum, 300.0,
            "resetUpgrade must not undo the health addition");
        world.apply_upgrade_to_object(owned, "Upgrade_TestObjectPlating");
        assert_eq!(world.host_object(owned).unwrap().active_body_ledger.health.maximum, 400.0);
    }

    #[test]
    fn max_health_waits_for_construction_and_ignores_destroyed_objects() {
        let mut world = GameLogic::new();
        admit(&mut world, "PlainHauler", ARMOR);
        let id = world.create_object_for_player("PlainHauler", 0, glam::Vec3::ZERO).unwrap();
        world.host_object_mut(id).unwrap().status.under_construction = true;
        world.apply_upgrade_to_object(id, "Upgrade_TestPlating");
        assert_eq!(world.host_object(id).unwrap().active_body_ledger.health.maximum, 200.0);
        world.host_object_mut(id).unwrap().status.under_construction = false;
        world
            .apply_researched_player_upgrades_to_object_with_interpreter(
                id,
                None,
                &mut Default::default(),
            )
            .unwrap();
        assert_eq!(
            world
                .host_object(id)
                .unwrap()
                .active_body_ledger
                .health
                .maximum,
            300.0
        );
        world.remove_object_upgrade_with_receiving_rules(id, "Upgrade_TestPlating");
        world.host_object_mut(id).unwrap().status.destroyed = true;
        world.apply_upgrade_to_object(id, "Upgrade_TestPlating");
        assert_eq!(world.host_object(id).unwrap().active_body_ledger.health.maximum, 300.0);
    }

    #[test]
    fn max_health_removal_uses_source_order_and_the_captured_mask() {
        // Object.cpp:2421-2437 snapshots once; UpgradeModule.cpp:140-146
        // removes before implementation, then latches. Re-execution changes
        // the real body, so this catches family batching without a mock log.
        for health_first in [true, false] {
            let mut world = GameLogic::new();
            let reset = "Behavior = StatusBitsUpgrade ResetHealth\nTriggeredBy = Upgrade_TestPlating\nRemovesUpgrades = Upgrade_TestPlating\nStatusToSet = BOOBY_TRAPPED\nEnd\n";
            let modules = if health_first {
                format!("{ARMOR}{reset}")
            } else {
                format!("{reset}{ARMOR}")
            };
            admit(&mut world, "PlainHauler", &modules);
            let id = world.create_object_for_player("PlainHauler", 0, glam::Vec3::ZERO).unwrap();
            world.apply_upgrade_to_object(id, "Upgrade_TestPlating");
            assert_eq!(world.host_object(id).unwrap().active_body_ledger.health.maximum, 300.0);
            assert!(!world.host_object(id).unwrap().armament.upgrades.completed_object_upgrades.contains("Upgrade_TestPlating"));
            world.apply_upgrade_to_object(id, "Upgrade_TestPlating");
            assert_eq!(world.host_object(id).unwrap().active_body_ledger.health.maximum,
                if health_first { 400.0 } else { 300.0 });
        }
    }

    #[test]
    fn max_health_birth_traverses_mux_once_even_when_a_later_module_resets_it() {
        let mut world = GameLogic::new();
        let reset = "Behavior = StatusBitsUpgrade ResetHealth\nTriggeredBy = Upgrade_TestPlating\nRemovesUpgrades = Upgrade_TestPlating\nStatusToSet = BOOBY_TRAPPED\nEnd\n";
        admit(&mut world, "PlainHauler", &format!("{ARMOR}{reset}"));
        world.roster.players.get_mut(&0).unwrap().complete_researched_upgrade(
            "Upgrade_TestPlating", UpgradeType::Player,
        );
        let id = world.create_object_for_player("PlainHauler", 0, glam::Vec3::ZERO).unwrap();
        let object = world.host_object(id).unwrap();
        assert_eq!((object.active_body_ledger.health.maximum, object.active_body_ledger.health.current), (300.0, 300.0));
        assert!(object.has_object_status_bit("BOOBY_TRAPPED"));
        assert!(object.armament.upgrades.completed_object_upgrades.is_empty());
        assert!(world.roster.players[&0].has_unlocked_upgrade("Upgrade_TestPlating"),
            "Object::removeUpgrade never clears the player's mask");
    }

    #[test]
    fn max_health_uses_each_receiving_world_definition_and_object_latch() {
        let mut first = GameLogic::new();
        let mut second = GameLogic::new();
        admit(&mut first, "PlainHauler", ARMOR);
        admit(&mut second, "PlainHauler", &ARMOR.replace("100.0", "700.0"));
        let a = first.create_object_for_player("PlainHauler", 0, glam::Vec3::ZERO).unwrap();
        let b = second.create_object_for_player("PlainHauler", 0, glam::Vec3::ZERO).unwrap();
        assert_eq!(a, b);
        first.apply_upgrade_to_object(a, "Upgrade_TestPlating");
        assert_eq!(first.host_object(a).unwrap().active_body_ledger.health.current, 300.0);
        assert_eq!(second.host_object(b).unwrap().active_body_ledger.health.current, 200.0);
        second.apply_upgrade_to_object(b, "Upgrade_TestPlating");
        assert_eq!(second.host_object(b).unwrap().active_body_ledger.health.current, 900.0);
        assert_eq!(first.host_object(a).unwrap().active_body_ledger.health.current, 300.0);
    }

    #[test]
    fn max_health_preserve_ratio_and_fully_heal_reach_the_live_body() {
        for (change, expected) in [("PRESERVE_RATIO", 150.0), ("FULLY_HEAL", 300.0)] {
            let mut world = GameLogic::new();
            admit(&mut world, "PlainHauler", &ARMOR.replace("ADD_CURRENT_HEALTH_TOO", change));
            let id = world.create_object_for_player("PlainHauler", 0, glam::Vec3::ZERO).unwrap();
            world.objects.get_mut(&id).unwrap().take_damage_from_immediate(
                100.0, None, world.timing.frame, &mut world.feedback.health_events,
            );
            world.apply_upgrade_to_object(id, "Upgrade_TestPlating");
            let object = world.host_object(id).unwrap();
            assert_eq!((object.active_body_ledger.health.maximum, object.active_body_ledger.health.current), (300.0, expected));
        }
    }
}

#[cfg(test)]
mod unpause_tests {
    use crate::game_logic::{GameLogic, Team};

    #[test]
    fn unpause_module_trigger_selects_its_power_for_any_template_name() {
        let mut world = GameLogic::new();
        world
            .admit_receiving_module_content(
                crate::assets::ReceivingObjectContent::from_sources([(
                    "receiving-unpause.ini".into(),
                    "Object PlainScanner\nKindOf = VEHICLE SELECTABLE\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\n\
                     Behavior = UnpauseSpecialPowerUpgrade UnpauseTag\nSpecialPowerTemplate = SpecialPowerRadarVanScan\nTriggeredBy = Upgrade_GLARadarVanScan\nEnd\nEnd\n\
                     Object GLAVehicleRadarVan\nKindOf = VEHICLE SELECTABLE\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\n"
                        .into(),
                )])
                .unwrap(),
            )
            .unwrap();
        let plain = world.create_object("PlainScanner", Team::GLA, glam::Vec3::ZERO).unwrap();
        let named = world.create_object("GLAVehicleRadarVan", Team::GLA, glam::Vec3::ZERO).unwrap();
        let would_upgrade = |id, upgrade| {
            world.authored_object_would_upgrade(world.host_object(id).unwrap(), upgrade)
        };
        assert!(would_upgrade(plain, "Upgrade_GLARadarVanScan"));
        assert!(!would_upgrade(plain, "Upgrade_Unrelated"));
        // The retail name alone authors nothing.
        assert!(!would_upgrade(named, "Upgrade_GLARadarVanScan"));
    }
}

#[cfg(test)]
mod flag_tests {
    use crate::game_logic::{GameLogic, Player, Team};
    use game_engine::common::system::upgrade::UpgradeType;

    #[test]
    fn mounted_flashbang_follows_the_authored_secondary_slot_and_upgrade_trigger() {
        use crate::assets::ini_template_loader::{
            WeaponDefinitionLoadType, parse_weapon_definitions_ini_into,
        };
        use crate::game_logic::game_logic::accepted_projectile_owner_tests::patriot_retail_battery_tests::{
            base_ini, definition,
        };

        const RANGER: &str = "AmericaInfantryRanger";
        const RENAMED: &str = "MountedInfantryWithGrenade";
        const NO_TRIGGER: &str = "AmericaInfantryRangerNoTrigger";
        const UPGRADE: &str = "Upgrade_AmericaRangerFlashBangGrenade";
        const RIFLE: &str = "RangerAdvancedCombatRifle";
        const GRENADE: &str = "RangerFlashBangGrenadeWeapon";

        let retail = definition(&base_ini("Object/AmericaInfantry.ini"), "Object AmericaInfantryRanger");
        let renamed = retail.replacen(RANGER, RENAMED, 1);
        let no_trigger = format!(
            "Object {NO_TRIGGER}\nKindOf = INFANTRY\nBody = ActiveBody BodyTag\nMaxHealth = 100\nEnd\n\
             WeaponSet\nConditions = None\nWeapon = PRIMARY {RIFLE}\nEnd\n\
             WeaponSet\nConditions = PLAYER_UPGRADE\nWeapon = PRIMARY {RIFLE}\nWeapon = SECONDARY {GRENADE}\nEnd\nEnd\n"
        );
        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::USA, "Owner", true));
        world.add_player(Player::new(1, Team::USA, "Peer", false));
        crate::game_logic::host_upgrade_rules::register_test_upgrade(&mut world, UPGRADE, "PLAYER", 0, 1);
        world.admit_object_ini_sources([(
            "mounted-ranger-upgrade.ini".into(),
            format!("Object AmericaBarracks\nEnd\n{retail}{renamed}{no_trigger}"),
        )]).unwrap();

        let weapon_source = base_ini("Weapon.ini");
        let mut weapons = std::collections::HashMap::new();
        for name in [RIFLE, GRENADE] {
            let source = definition(&weapon_source, &format!("Weapon {name}"));
            assert_eq!(parse_weapon_definitions_ini_into(
                &mut weapons, &source, WeaponDefinitionLoadType::Normal,
            ), 1);
        }
        world.admit_weapon_content_snapshot(
            weapons.into_values().map(|rule| (rule.name.clone(), rule)).collect(),
            &[],
        ).unwrap();

        let create = |world: &mut GameLogic, name, player| {
            world.create_object_for_player(name, player, glam::Vec3::ZERO).unwrap()
        };
        let ranger = create(&mut world, RANGER, 0);
        let renamed = create(&mut world, RENAMED, 0);
        let no_trigger = create(&mut world, NO_TRIGGER, 0);
        let other = create(&mut world, RANGER, 1);
        for id in [ranger, renamed, no_trigger, other] {
            assert!(world.host_object(id).unwrap().armament.slot(1).is_none());
        }
        world.add_completed_player_upgrade(0, UPGRADE);
        let later = create(&mut world, RANGER, 0);
        let later_peer = create(&mut world, RANGER, 1);
        let later_no_trigger = create(&mut world, NO_TRIGGER, 0);
        for id in [ranger, renamed, later] {
            let object = world.host_object(id).unwrap();
            assert_eq!(object.selected_weapon_name(1), Some(GRENADE));
            assert_eq!(object.armament.slot(1).unwrap().damage, 35.0);
        }
        for id in [no_trigger, other, later_peer, later_no_trigger] {
            assert!(world.host_object(id).unwrap().armament.slot(1).is_none());
        }
    }

    fn world(name: &str, modules: &str) -> (GameLogic, crate::game_logic::ObjectId) {
        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::USA, "Owner", true));
        for upgrade in ["Upgrade_TestGun", "Upgrade_TestPlate", "Upgrade_TestBlock",
            "Upgrade_TestA", "Upgrade_TestB", "Upgrade_Unrelated", "Upgrade_AmericaTOWMissile"] {
            crate::game_logic::host_upgrade_rules::register_test_upgrade(
                &mut world, upgrade, "OBJECT", 0, 1,
            );
        }
        world
            .admit_receiving_module_content(
                crate::assets::ReceivingObjectContent::from_sources([(
                    "receiving-flag-upgrades.ini".into(),
                    format!(
                        "Object {name}\nKindOf = VEHICLE SELECTABLE\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\n{modules}End\n"
                    ),
                )])
                .unwrap(),
            )
            .unwrap();
        let id = world.create_object_for_player(name, 0, glam::Vec3::ZERO).unwrap();
        (world, id)
    }

    const MODULES: &str = "Behavior = WeaponSetUpgrade WsTag\nTriggeredBy = Upgrade_TestGun\nEnd\n\
        Behavior = ArmorUpgrade ArTag\nTriggeredBy = Upgrade_TestPlate\nConflictsWith = Upgrade_TestBlock\nEnd\n\
        Behavior = WeaponBonusUpgrade WbTag\nTriggeredBy = Upgrade_TestA Upgrade_TestB\nRequiresAllTriggers = Yes\nEnd\n\
        Behavior = CommandSetUpgrade CsTag\nTriggeredBy = Upgrade_TestGun\nCommandSet = TestUpgradedSet\nEnd\n";

    #[test]
    fn authored_modules_set_flags_only_when_their_mux_triggers() {
        let (mut world, id) = world("PlainBuggy", MODULES);
        world.apply_upgrade_to_object(id, "Upgrade_Unrelated");
        assert!(!world.host_object(id).unwrap().test_weapon_condition(3));
        assert!(!world.host_object(id).unwrap().armament.upgrades.weapon_bonus_player_upgrade);
        world.apply_upgrade_to_object(id, "Upgrade_TestGun");
        assert!(world.host_object(id).unwrap().test_weapon_condition(3));
        let object = world.host_object_mut(id).unwrap();
        assert_eq!(object.orders.command_set_override.as_deref(), Some("TestUpgradedSet"));
        world.apply_upgrade_to_object(id, "Upgrade_TestBlock");
        world.apply_upgrade_to_object(id, "Upgrade_TestPlate");
        assert!(!world.host_object(id).unwrap().armament.upgrades.armor_set_player_upgrade);
        world.apply_upgrade_to_object(id, "Upgrade_TestA");
        assert!(!world.host_object(id).unwrap().armament.upgrades.weapon_bonus_player_upgrade);
        world.apply_upgrade_to_object(id, "Upgrade_TestB");
        assert!(world.host_object(id).unwrap().armament.upgrades.weapon_bonus_player_upgrade);
    }

    #[test]
    fn weapon_upgrade_rebinds_selected_row_and_preserves_shared_lock() {
        use crate::game_logic::object::WeaponLockType;

        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::USA, "Owner", true));
        crate::game_logic::host_upgrade_rules::register_test_upgrade(
            &mut world, "Upgrade_TestGun", "OBJECT", 0, 1,
        );
        world.admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "upgrade-row.ini".into(),
                "Object UpgradeRow\nKindOf = VEHICLE\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\nWeaponSet\nConditions = None\nWeapon = PRIMARY UpgradeBase\nWeapon = SECONDARY UpgradeBase\nEnd\nWeaponSet\nConditions = PLAYER_UPGRADE\nWeapon = PRIMARY UpgradeNew\nWeapon = SECONDARY UpgradeNew\nWeaponLockSharedAcrossSets = Yes\nEnd\nBehavior = WeaponSetUpgrade UpgradeTag\nTriggeredBy = Upgrade_TestGun\nEnd\nEnd\n".into(),
            )]).unwrap(),
        ).unwrap();
        let mut definitions = std::collections::HashMap::new();
        crate::assets::ini_template_loader::parse_weapon_definitions_ini_into(
            &mut definitions,
            "Weapon UpgradeBase\nPrimaryDamage = 10\nClipSize = 3\nEnd\nWeapon UpgradeNew\nPrimaryDamage = 20\nClipSize = 4\nSuspendFXDelay = 1000\nEnd\n",
            crate::assets::ini_template_loader::WeaponDefinitionLoadType::Normal,
        );
        world.admit_weapon_content_snapshot(
            definitions.into_values().map(|rule| (rule.name.clone(), rule)).collect(),
            &[],
        ).unwrap();
        let id = world.create_object_for_player("UpgradeRow", 0, glam::Vec3::ZERO).unwrap();
        assert!(world.host_object_mut(id).unwrap().set_weapon_lock(1, WeaponLockType::LockedPermanently));
        world.timing.frame = 80;
        world.apply_upgrade_to_object(id, "Upgrade_TestGun");
        let object = world.host_object_mut(id).unwrap();
        assert!(object.is_weapon_locked());
        assert_eq!(object.armament.firing.active_weapon_slot, 1);
        assert_eq!(object.armament.slot(0).unwrap().damage, 20.0);
        assert_eq!(object.armament.slot(0).unwrap().ammo, Some(4));
        assert_eq!(object.armament.slot(0).unwrap().suspend_fx_frame, 110);
        object.armament.weapon.as_mut().unwrap().ammo = Some(1);
        world.timing.frame = 81;
        world.apply_upgrade_to_object(id, "Upgrade_TestGun");
        let object = world.host_object(id).unwrap();
        assert_eq!(object.armament.slot(0).unwrap().ammo, Some(1));
        assert!(object.is_weapon_locked());
    }

    #[test]
    fn unit_named_template_without_modules_gets_no_flags() {
        let (mut world, id) = world("AmericaVehicleHumvee", "");
        world.apply_upgrade_to_object(id, "Upgrade_AmericaTOWMissile");
        let object = world.host_object(id).unwrap();
        assert!(!object.armament.upgrades.armor_set_player_upgrade);
        assert!(object.orders.command_set_override.is_none());
        assert!(!object.test_weapon_condition(3));
    }

    fn weapon_clock_world(modules: &str) -> (GameLogic, crate::game_logic::ObjectId, crate::game_logic::ObjectId) {
        use generals_sim::weapon::WeaponDefinition as WeaponTemplate;
        use generals_sim::weapon::{WeaponBonus, WeaponBonusConditionType, WeaponBonusField, WeaponBonusSet};
        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::USA, "Owner", true));
        world.add_player(Player::new(1, Team::China, "Target", false));
        crate::game_logic::host_upgrade_rules::register_test_upgrade(
            &mut world, "Upgrade_OrderedWeapon", "PLAYER", 0, 1,
        );
        let mut base = WeaponTemplate::new("OrderedBase".into());
        base.primary_damage = 1.0;
        base.attack_range = 100.0;
        base.min_delay_between_shots = 30;
        base.max_delay_between_shots = 90;
        base.projectile_name = "NONE".into();
        let mut bonus = WeaponBonus::new();
        bonus.set_field(WeaponBonusField::RateOfFire, 2.0);
        let mut bonuses = WeaponBonusSet::new();
        bonuses.set_bonus(WeaponBonusConditionType::PlayerUpgrade, bonus);
        base.extra_bonus = Some(bonuses);
        let mut upgraded = base.clone();
        upgraded.name = "OrderedNew".into();
        upgraded.primary_damage = 7.0;
        world.admit_receiving_weapon_snapshot(vec![
            ("OrderedBase".into(), base), ("OrderedNew".into(), upgraded),
        ]).unwrap();
        world.admit_object_ini_sources([(
            "ordered-weapon-upgrades.ini".into(),
            format!("Object OrderedActor\nKindOf = INFANTRY CAN_ATTACK\nBody = ActiveBody Body\nMaxHealth = 1000\nInitialHealth = 1000\nEnd\nWeaponSet\nConditions = None\nWeapon = PRIMARY OrderedBase\nEnd\nWeaponSet\nConditions = PLAYER_UPGRADE\nWeapon = PRIMARY OrderedNew\nEnd\nBehavior = AIUpdateInterface AI\nEnd\n{modules}End\n"),
        )]).unwrap();
        let source = world.create_object_for_player("OrderedActor", 0, glam::Vec3::ZERO).unwrap();
        let target = world.create_object_for_player("OrderedActor", 1, glam::Vec3::new(20.0, 0.0, 0.0)).unwrap();
        world.timing.logic_random.seed_random(412);
        (world, source, target)
    }

    const BONUS: &str = "Behavior = WeaponBonusUpgrade Bonus\nTriggeredBy = Upgrade_OrderedWeapon\nEnd\n";
    const SET: &str = "Behavior = WeaponSetUpgrade Set\nTriggeredBy = Upgrade_OrderedWeapon\nEnd\n";

    #[test]
    fn weapon_bonus_upgrade_restarts_real_waiting_weapon_once_with_receiving_rates() {
        let (mut world, source, target) = weapon_clock_world(BONUS);
        world.timing.frame = 15;
        assert!(world.fire_owned_passive_weapon(source, target, 0, glam::Vec3::ZERO));
        let expected = game_engine::common::random_value::SessionRandom::from_state(world.timing.logic_random.snapshot());
        let deadline = 20 + (expected.next_int(30, 90) as f32 / 2.0).floor() as u32;
        world.timing.frame = 20;
        world.apply_upgrade_to_object(source, "Upgrade_OrderedWeapon");
        assert_eq!(world.host_object(source).unwrap().armament.weapon.as_ref().unwrap().next_fire_frame, deadline);
        assert_eq!(world.timing.logic_random.seed_words(), expected.seed_words());
        // Removing resets the module, not the already-set condition. A fresh
        // module execution must not restart the timer without a changed bit.
        world.remove_object_upgrade_with_receiving_rules(source, "Upgrade_OrderedWeapon");
        world.apply_upgrade_to_object(source, "Upgrade_OrderedWeapon");
        assert_eq!(world.host_object(source).unwrap().armament.weapon.as_ref().unwrap().next_fire_frame, deadline);
        assert_eq!(world.timing.logic_random.seed_words(), expected.seed_words());
        world.timing.frame = deadline - 1;
        assert!(!world.fire_owned_passive_weapon(source, target, 0, glam::Vec3::ZERO));
        world.timing.frame = deadline;
        assert!(world.fire_owned_passive_weapon(source, target, 0, glam::Vec3::ZERO));
    }

    #[test]
    fn weapon_bonus_and_set_callbacks_preserve_source_order_and_rng() {
        for bonus_first in [true, false] {
            let modules = if bonus_first { format!("{BONUS}{SET}") } else { format!("{SET}{BONUS}") };
            let (mut world, source, target) = weapon_clock_world(&modules);
            world.timing.frame = 15;
            assert!(world.fire_owned_passive_weapon(source, target, 0, glam::Vec3::ZERO));
            let expected = game_engine::common::random_value::SessionRandom::from_state(world.timing.logic_random.snapshot());
            if bonus_first {
                expected.next_int(30, 90);
            }
            world.timing.frame = 20;
            world.apply_upgrade_to_object(source, "Upgrade_OrderedWeapon");
            assert_eq!(world.timing.logic_random.seed_words(), expected.seed_words(),
                "bonus-before-set restarts the old Weapon; set-before-bonus sees the new READY Weapon");
            assert_eq!(world.host_object(source).unwrap().armament.weapon.as_ref().unwrap().damage, 7.0);
            let before = world.host_object(target).unwrap().active_body_ledger.health.current;
            assert!(world.fire_owned_passive_weapon(source, target, 0, glam::Vec3::ZERO));
            assert_eq!(world.host_object(target).unwrap().active_body_ledger.health.current, before - 7.0);
            world.roster.players.get_mut(&0).unwrap().complete_researched_upgrade(
                "Upgrade_OrderedWeapon", UpgradeType::Player,
            );
            let born = world.create_object_for_player("OrderedActor", 0, glam::Vec3::ZERO).unwrap();
            assert_eq!(world.host_object(born).unwrap().armament.weapon.as_ref().unwrap().damage, 7.0);
            assert!(world.host_object(born).unwrap().armament.upgrades.weapon_bonus_player_upgrade);
            assert!(world.host_object(born).unwrap().armament.upgrades.completed_object_upgrades.is_empty());
        }
    }
}

#[cfg(test)]
mod stealth_upgrade_tests {
    use crate::game_logic::host_upgrades::{UPGRADE_GLA_CAMOUFLAGE, UPGRADE_GLA_CAMO_NETTING};
    use crate::game_logic::{GameLogic, Player, Team};

    #[test]
    fn stealth_upgrade_module_selects_camo_recipients_not_the_name() {
        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::GLA, "Owner", true));
        world
            .admit_receiving_module_content(
                crate::assets::ReceivingObjectContent::from_sources([(
                    "receiving-stealth-upgrade.ini".into(),
                    "Object PlainSneaker\nKindOf = INFANTRY SELECTABLE\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\n\
                     Behavior = StealthUpgrade CamoTag\nTriggeredBy = Upgrade_GLACamouflage\nEnd\nEnd\n\
                     Object PlainBunker\nKindOf = STRUCTURE SELECTABLE\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\n\
                     Behavior = StealthUpgrade NetTag\nTriggeredBy = Upgrade_GLACamoNetting\nEnd\nEnd\n\
                     Object GLAInfantryRebel\nKindOf = INFANTRY SELECTABLE\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\n"
                        .into(),
                )])
                .unwrap(),
            )
            .unwrap();
        let sneaker = world.create_object_for_player("PlainSneaker", 0, glam::Vec3::ZERO).unwrap();
        let bunker = world.create_object_for_player("PlainBunker", 0, glam::Vec3::ZERO).unwrap();
        let rebel = world.create_object_for_player("GLAInfantryRebel", 0, glam::Vec3::ZERO).unwrap();

        for upgrade in [UPGRADE_GLA_CAMOUFLAGE, UPGRADE_GLA_CAMO_NETTING] {
            crate::game_logic::host_upgrade_rules::register_test_upgrade(
                &mut world, upgrade, "OBJECT", 0, 1,
            );
        }
        for id in [sneaker, bunker, rebel] {
            world.apply_upgrade_to_object(id, UPGRADE_GLA_CAMOUFLAGE);
        }
        assert!(world.host_object(sneaker).unwrap().sensors.concealment.innate_stealth);
        assert!(!world.host_object(bunker).unwrap().sensors.concealment.innate_stealth);
        assert!(!world.host_object(rebel).unwrap().sensors.concealment.innate_stealth, "the name authors no StealthUpgrade");

        world.apply_upgrade_to_object(bunker, UPGRADE_GLA_CAMO_NETTING);
        assert!(world.host_object(bunker).unwrap().sensors.concealment.innate_stealth);
    }
}

#[cfg(test)]
mod replay_tests {
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::{GameLogic, Player, Team};

    #[test]
    fn completed_rocket_pod_upgrade_selects_authored_row_at_factory() {
        let mut world = GameLogic::new();
        let mut owner = Player::new(0, Team::USA, "Owner", true);
        owner.add_completed_upgrade("Upgrade_AmericaComancheRocketPods");
        world.roster.players.insert(0, owner);
        world.roster.players.insert(1, Player::new(1, Team::USA, "Other", false));
        // The completed name only contributes a mask through its template.
        crate::game_logic::host_upgrade_rules::register_test_upgrade(
            &mut world, "Upgrade_AmericaComancheRocketPods", "PLAYER", 0, 1,
        );
        world.admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "upgrade-factory-row.ini".into(),
                "Object FactoryAircraft\nKindOf = VEHICLE\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\nWeaponSet\nConditions = None\nWeapon = PRIMARY Comanche20mmCannonWeapon\nEnd\nWeaponSet\nConditions = PLAYER_UPGRADE\nWeapon = PRIMARY FactoryUpgradedGun\nWeapon = TERTIARY FactoryPod\nEnd\nBehavior = WeaponSetUpgrade UpgradeTag\nTriggeredBy = Upgrade_AmericaComancheRocketPods\nEnd\nEnd\n".into(),
            )]).unwrap(),
        ).unwrap();
        let mut definitions = std::collections::HashMap::new();
        crate::assets::ini_template_loader::parse_weapon_definitions_ini_into(
            &mut definitions,
            "Weapon Comanche20mmCannonWeapon\nPrimaryDamage = 11\nEnd\nWeapon FactoryUpgradedGun\nPrimaryDamage = 22\nEnd\nWeapon FactoryPod\nPrimaryDamage = 33\nEnd\n",
            crate::assets::ini_template_loader::WeaponDefinitionLoadType::Normal,
        );
        world.admit_weapon_content_snapshot(
            definitions.into_values().map(|rule| (rule.name.clone(), rule)).collect(),
            &[],
        ).unwrap();
        let upgraded = world.create_object_for_player("FactoryAircraft", 0, glam::Vec3::ZERO).unwrap();
        let plain = world.create_object_for_player("FactoryAircraft", 1, glam::Vec3::X).unwrap();
        assert_eq!(world.host_object(upgraded).unwrap().armament.slot(0).unwrap().damage, 22.0);
        assert_eq!(world.host_object(upgraded).unwrap().armament.slot(2).unwrap().damage, 33.0);
        assert_eq!(world.host_object(plain).unwrap().armament.slot(0).unwrap().damage, 11.0);
        assert!(world.host_object(plain).unwrap().armament.slot(2).is_none());
    }

    fn bomber_world(triggers: &str) -> GameLogic {
        let mut world = GameLogic::new();
        let mut owner = Player::new(0, Team::China, "Owner", true);
        owner.add_completed_upgrade("Upgrade_TestUnpause");
        world.roster.players.insert(0, owner);
        world.roster.players.insert(1, Player::new(1, Team::China, "Other", false));
        use game_engine::common::{
            rts::science::{ScienceNameFacts, ScienceStore},
            thing::receiving_module_content::ReceivingActionDefinitions,
        };
        let sciences = std::sync::Arc::new(ScienceNameFacts::from_store(&ScienceStore::new()));
        let mut actions = ReceivingActionDefinitions::default();
        actions
            .apply_source(
                "SpecialPower SpecialAbilityHelixNapalmBomb\nReloadTime = 6000\nEnd\n",
                &sciences,
            )
            .unwrap();
        world
            .admit_receiving_module_content(
                crate::assets::ReceivingObjectContent::from_sources_with_catalogs(
                    [(
                        "receiving-unpause-replay.ini".into(),
                        format!("Object PlainBomber\nKindOf = VEHICLE SELECTABLE\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\n\
                         Behavior = SpecialAbility AbilityTag\nSpecialPowerTemplate = SpecialAbilityHelixNapalmBomb\nStartsPaused = Yes\nEnd\n\
                         Behavior = UnpauseSpecialPowerUpgrade UnpauseTag\nSpecialPowerTemplate = SpecialAbilityHelixNapalmBomb\n{triggers}\nEnd\nEnd\n"),
                    )],
                    sciences,
                    std::sync::Arc::new(actions),
                )
                .unwrap(),
            )
            .unwrap();
        world
    }

    #[test]
    fn unpause_at_birth_respects_conflicting_player_research() {
        let mut world = bomber_world("TriggeredBy = Upgrade_TestUnpause\nConflictsWith = Upgrade_Block");
        world.roster.players.get_mut(&0).unwrap().add_completed_upgrade("Upgrade_Block");
        let id = world.create_object_for_player("PlainBomber", 0, glam::Vec3::ZERO).unwrap();
        assert!(world.host_object(id).unwrap()
            .is_special_power_countdown_paused(&SpecialPowerType::HelixNapalmBomb));
    }

    #[test]
    fn unpause_combines_grants_and_never_consumes_a_later_script_pause() {
        let mut world = bomber_world(
            "TriggeredBy = Upgrade_TestUnpause Upgrade_Key\nRequiresAllTriggers = Yes",
        );
        crate::game_logic::host_upgrade_rules::register_test_upgrade(
            &mut world, "Upgrade_Key", "OBJECT", 0, 1,
        );
        let id = world.create_object_for_player("PlainBomber", 0, glam::Vec3::ZERO).unwrap();
        let bomb = SpecialPowerType::HelixNapalmBomb;
        assert!(world.host_object(id).unwrap().is_special_power_countdown_paused(&bomb));
        world.apply_upgrade_to_object(id, "Upgrade_Key");
        assert!(!world.host_object(id).unwrap().is_special_power_countdown_paused(&bomb));
        world.objects.get_mut(&id).unwrap().pause_special_power_countdown(&bomb, true);
        world.apply_upgrade_to_object(id, "Upgrade_Key");
        assert!(world.host_object(id).unwrap().is_special_power_countdown_paused(&bomb));
        assert!(world.remove_object_upgrade_with_receiving_rules(id, "Upgrade_Key"));
        world.apply_upgrade_to_object(id, "Upgrade_Key");
        assert!(!world.host_object(id).unwrap().is_special_power_countdown_paused(&bomb));
    }

    /// Object::initObject -> updateUpgradeModules: a unit created after its
    /// Player completed the triggering upgrade has StartsPaused lifted.
    #[test]
    fn unit_created_after_upgrade_has_authored_power_unpaused() {
        let mut world = bomber_world("TriggeredBy = Upgrade_TestUnpause");
        let upgraded = world.create_object_for_player("PlainBomber", 0, glam::Vec3::ZERO).unwrap();
        let plain = world.create_object_for_player("PlainBomber", 1, glam::Vec3::X).unwrap();
        assert_eq!(
            world.host_object(plain).unwrap().thing().template.powers.special_power_modules.len(),
            1,
            "authored SpecialAbility module admitted"
        );
        let paused = |id| {
            world
                .host_object(id)
                .unwrap()
                .is_special_power_countdown_paused(&SpecialPowerType::HelixNapalmBomb)
        };
        assert!(paused(plain), "the constructor pause stays without the upgrade");
        assert!(!paused(upgraded), "the completed upgrade lifts the pause on a new unit");
    }

    /// SpecialAbilityBoobyTrap is usable only by an Object whose authored
    /// modules carry the ability and an UnpauseSpecialPowerUpgrade the
    /// controlling Player's completed upgrade triggers; the name selects nothing.
    #[test]
    fn booby_trap_planting_follows_authored_modules_not_the_name() {
        let mut world = GameLogic::new();
        let mut owner = Player::new(0, Team::GLA, "Owner", true);
        owner.add_completed_upgrade("Upgrade_TestBoobyTrap");
        world.roster.players.insert(0, owner);
        world.roster.players.insert(1, Player::new(1, Team::GLA, "Other", false));
        world
            .admit_receiving_module_content(
                crate::assets::ReceivingObjectContent::from_sources([(
                    "receiving-booby-trap.ini".into(),
                    "Object PlainPlanter\nKindOf = INFANTRY SELECTABLE\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\n\
                     Behavior = SpecialAbilityUpdate AbilityTag\nSpecialPowerTemplate = SpecialAbilityBoobyTrap\nEnd\n\
                     Behavior = UnpauseSpecialPowerUpgrade UnpauseTag\nSpecialPowerTemplate = SpecialAbilityBoobyTrap\nTriggeredBy = Upgrade_TestBoobyTrap\nEnd\nEnd\n\
                     Object GLAInfantryRebel\nKindOf = INFANTRY SELECTABLE\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\n"
                        .into(),
                )])
                .unwrap(),
            )
            .unwrap();
        let upgraded = world.create_object_for_player("PlainPlanter", 0, glam::Vec3::ZERO).unwrap();
        let plain = world.create_object_for_player("PlainPlanter", 1, glam::Vec3::X).unwrap();
        let named = world.create_object_for_player("GLAInfantryRebel", 0, glam::Vec3::Y).unwrap();
        assert!(world.object_may_plant_booby_trap(upgraded));
        assert!(!world.object_may_plant_booby_trap(plain));
        assert!(!world.object_may_plant_booby_trap(named), "the retail name authors nothing");
    }
}

#[cfg(test)]
mod visual_upgrade_tests {
    use crate::game_logic::{GameLogic, Player, Team};

    const MODULES: &str = "Behavior = ModelConditionUpgrade McTag\nTriggeredBy = Upgrade_TestRadar\nConditionFlag = RADAR_UPGRADED\nEnd\n\
        Behavior = SubObjectsUpgrade SoTag\nTriggeredBy = Upgrade_TestBio\nShowSubObjects = Bombload02\nHideSubObjects = Bombload01\nEnd\n";

    /// ModelConditionUpgrade.cpp / SubObjectsUpgrade.cpp: the authored
    /// ConditionFlag and Show/HideSubObjects run once when the module's
    /// UpgradeMux triggers; a retail-named template without modules is inert.
    #[test]
    fn authored_visual_upgrades_follow_their_modules_not_names() {
        let mut world = GameLogic::new();
        world.add_player(Player::new(1, Team::GLA, "Owner", true));
        for name in ["Upgrade_Other", "Upgrade_TestBio", "Upgrade_TestRadar"] {
            crate::game_logic::host_upgrade_rules::register_test_upgrade(
                &mut world, name, "OBJECT", 0, 1,
            );
        }
        world
            .admit_receiving_module_content(
                crate::assets::ReceivingObjectContent::from_sources([(
                    "receiving-visual-upgrades.ini".into(),
                    format!(
                        "Object PlainTruck\nKindOf = VEHICLE SELECTABLE\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\n{MODULES}End\n\
                         Object GLAVehicleBombTruck\nKindOf = VEHICLE SELECTABLE\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\n"
                    ),
                )])
                .unwrap(),
            )
            .unwrap();
        let radar_bit = 1u128
            << crate::game_logic::host_enum_table_residual::model_condition_bit_name_index(
                "RADAR_UPGRADED",
            )
            .unwrap();
        let plain = world.create_object_for_player("PlainTruck", 1, glam::Vec3::ZERO).unwrap();
        let named = world
            .create_object_for_player("GLAVehicleBombTruck", 1, glam::Vec3::X)
            .unwrap();

        world.apply_upgrade_to_object(plain, "Upgrade_Other");
        assert_eq!(world.host_object(plain).unwrap().model_condition_bits & radar_bit, 0);
        world.apply_upgrade_to_object(plain, "Upgrade_TestRadar");
        assert_ne!(world.host_object(plain).unwrap().model_condition_bits & radar_bit, 0);
        world.apply_upgrade_to_object(plain, "Upgrade_TestBio");
        let object = world.host_object(plain).unwrap();
        assert!(object.display.appearance.sub_object_visibility.is_shown("Bombload02"));
        assert!(object.display.appearance.sub_object_visibility.is_hidden("Bombload01"));
        let count = world.behavior.upgrade_effects.sub_objects_upgrades.applications;
        world.apply_upgrade_to_object(plain, "Upgrade_TestBio");
        assert_eq!(world.behavior.upgrade_effects.sub_objects_upgrades.applications, count);

        world.apply_upgrade_to_object(named, "Upgrade_TestBio");
        world.apply_upgrade_to_object(named, "Upgrade_TestRadar");
        let object = world.host_object(named).unwrap();
        assert!(object.display.appearance.sub_object_visibility.is_empty());
        assert_eq!(object.model_condition_bits & radar_bit, 0);
    }
}
