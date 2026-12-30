//! Player upgrades after the registered object's Drawable is bound.
use super::*;

impl GameLogic {
    pub(super) fn apply_factory_init_bootstrap_upgrades(
        &mut self,
        id: ObjectId,
        template_name: &str,
    ) {
        let has_admitted_upgrade_roster = self.has_admitted_upgrade_roster(id);
        let Some(object) = self.objects.get_mut(&id) else {
            return;
        };
        // Object.cpp:2410-2426 uses the current controlling player. Creation
        // callbacks can have changed teams since the actor was prepared.
        let eligible = !object.under_construction_status() && !object.status.destroyed;
        let controller = object
            .owner_player_id
            .filter(|_| eligible)
            .and_then(|owner| self.roster.players.get(&owner));
        // WeaponSet.cpp:275-320. A missing slot in a selected row is empty.
        // Preserve the row selected by onCreate, including its clip and clock.
        if !object.thing().template.has_receiving_weapon_sets() {
            object.initialize_legacy_weapons(
                template_name,
                controller,
                eligible,
                self.timing.frame,
            );
        }

        let mut power_plant_bonus = None;
        if let Some(player) = controller {
            if !has_admitted_upgrade_roster {
                power_plant_bonus = object
                    .run_authored_power_plant_upgrades(|name| player.has_unlocked_upgrade(name));
                object.apply_raw_template_flag_upgrades(|name| player.has_unlocked_upgrade(name));
                object.run_raw_template_stealth_upgrades(|name| player.has_unlocked_upgrade(name));
            }
            // UnpauseSpecialPowerUpgrade: the constructor's StartsPaused pause
            // (init_special_power_ctor_arms) is lifted for a completed upgrade.
            for power in super::super::authored_upgrade_modules::authored_unpause_powers(
                &object.thing().template,
                |name| player.has_unlocked_upgrade(name),
            ) {
                object.pause_special_power_countdown(&power, false);
            }
            // LocomotorSetUpgrade (Worker Shoes, Nuclear Tanks, ...).
            object.apply_authored_locomotor_set_upgrade_for_mask(
                |name| player.has_unlocked_upgrade(name),
                self.rules.combat_rules.locomotor_definitions.receiving(),
            );
        }
        if let Some((bonus, executed)) = power_plant_bonus {
            self.complete_power_plant_upgrade(id, bonus, executed);
        }
    }
}

impl Object {
    /// Older templates without a match catalog cannot select conditional rows.
    fn initialize_legacy_weapons(
        &mut self,
        template_name: &str,
        controller: Option<&Player>,
        eligible: bool,
        frame: u32,
    ) {
        reset_continuous_fire_state(self);
        self.initialize_legacy_vehicle_weapons(template_name, eligible);
        self.initialize_legacy_pods(controller, eligible, frame);
        // Pods can change both the selected row and the upgrade mask.
        self.initialize_legacy_infantry_weapons(controller, eligible);
    }

    fn initialize_legacy_vehicle_weapons(&mut self, template_name: &str, eligible: bool) {
        let empty = std::collections::HashSet::new();
        let upgrades = if eligible {
            &self.armament.upgrades.applied_upgrades
        } else {
            &empty
        };
        if crate::game_logic::host_gattling_tank::is_gattling_tank_template(template_name)
            && self.weapon_name_for_slot(0).is_none_or(|name| {
                name.eq_ignore_ascii_case(crate::game_logic::host_gattling_tank::GATTLING_TANK_GUN)
            })
        {
            use crate::game_logic::host_gattling_tank::{
                GattlingFireLevel, gattling_air_weapon, gattling_ground_weapon,
                has_chain_guns_upgrade,
            };
            let chain = has_chain_guns_upgrade(upgrades);
            self.armament.weapon = Some(gattling_ground_weapon(GattlingFireLevel::Base, chain));
            self.armament.secondary_weapon = Some(Box::new(gattling_air_weapon(
                GattlingFireLevel::Base,
                chain,
            )));
        }

        if crate::game_logic::host_base_defense::is_authored_gattling_building(
            self.weapon_name_for_slot(0),
        ) {
            use crate::game_logic::host_base_defense::{
                gattling_building_air_weapon, gattling_building_ground_weapon,
                gattling_building_has_chain_guns,
            };
            use crate::game_logic::host_gattling_tank::GattlingFireLevel;
            let chain = gattling_building_has_chain_guns(upgrades);
            self.armament.weapon = Some(gattling_building_ground_weapon(
                GattlingFireLevel::Base,
                chain,
            ));
            self.armament.secondary_weapon = Some(Box::new(gattling_building_air_weapon(
                GattlingFireLevel::Base,
                chain,
            )));
        }

        if super::super::super::world_combat::ocl_and_scud::authored_scorpion_gun(self) {
            use crate::game_logic::host_scorpion::{
                has_ap_rockets_upgrade, has_scorpion_rocket_upgrade,
                salvage_tier_from_weapon_crate, scorpion_missile_weapon,
            };
            let tier = salvage_tier_from_weapon_crate(self.weapon_crate_upgrade());
            if has_scorpion_rocket_upgrade(upgrades) {
                let ap = has_ap_rockets_upgrade(upgrades);
                self.armament.secondary_weapon = Some(Box::new(scorpion_missile_weapon(
                    ap,
                    tier.dual_missile_clip(),
                )));
            }
        }
    }

    fn initialize_legacy_pods(&mut self, controller: Option<&Player>, eligible: bool, frame: u32) {
        if crate::game_logic::host_comanche_rocket_pods::carries_comanche_weapon_set(
            self.authored_weapon_name_for_slot(0),
        ) {
            use crate::game_logic::host_comanche_rocket_pods::{
                UPGRADE_COMANCHE_ROCKET_PODS, comanche_rocket_pod_weapon,
            };
            let has_pods = (eligible && self.has_upgrade_tag(UPGRADE_COMANCHE_ROCKET_PODS))
                || controller.is_some_and(|player| {
                    player.has_unlocked_upgrade(UPGRADE_COMANCHE_ROCKET_PODS)
                });
            if has_pods {
                self.armament.tertiary_weapon = Some(Box::new(comanche_rocket_pod_weapon()));
                self.apply_upgrade_tag(UPGRADE_COMANCHE_ROCKET_PODS);
                self.set_weapon_condition_at_frame(
                    generals_sim::weapon::WeaponSetType::PlayerUpgrade as u8,
                    true,
                    frame,
                );
            } else {
                // The simple ObjectDefinition parser preserves the source
                // name but does not evaluate full WeaponSet Conditions.
                // Do not grant a condition-gated pod declaration early.
                self.armament.tertiary_weapon = None;
            }
        }
    }

    fn initialize_legacy_infantry_weapons(&mut self, controller: Option<&Player>, eligible: bool) {
        let empty = std::collections::HashSet::new();
        let upgrades = if eligible {
            &self.armament.upgrades.applied_upgrades
        } else {
            &empty
        };
        let researched = |name: &str| controller.is_some_and(|p| p.has_unlocked_upgrade(name));
        if self.authored_weapon_name_for_slot(0).is_some_and(|w| {
            w.eq_ignore_ascii_case(crate::game_logic::host_gla_rebel::REBEL_MACHINE_GUN)
        }) {
            use crate::game_logic::host_gla_rebel::{has_ap_bullets_upgrade, rebel_weapon};
            let ap = has_ap_bullets_upgrade(upgrades);
            self.armament.weapon = Some(rebel_weapon(ap));
        }

        if self.authored_weapon_name_for_slot(0).is_some_and(|w| {
            w.eq_ignore_ascii_case(crate::game_logic::host_ranger::RANGER_RIFLE_WEAPON)
        }) || self.authored_weapon_name_for_slot(1).is_some_and(|w| {
            w.eq_ignore_ascii_case(crate::game_logic::host_ranger::RANGER_FLASHBANG_WEAPON)
        }) {
            use crate::game_logic::host_ranger::{
                UPGRADE_AMERICA_FLASHBANG, has_flashbang_equipped, ranger_flashbang_weapon,
            };
            let has_flashbang =
                has_flashbang_equipped(false, upgrades) || researched(UPGRADE_AMERICA_FLASHBANG);
            if has_flashbang {
                self.armament.secondary_weapon = Some(Box::new(ranger_flashbang_weapon()));
                self.apply_upgrade_tag(UPGRADE_AMERICA_FLASHBANG);
            } else if self
                .thing()
                .template
                .weapons
                .secondary_weapon_name
                .is_none()
                && self.thing().template.weapons.secondary_weapon.is_none()
            {
                // Strip residual map auto-equip; keep explicit test/seed secondaries.
                self.armament.secondary_weapon = None;
            } else if self.armament.secondary_weapon.is_some() {
                // Explicit seed/test secondary — normalize to residual flashbang stats.
                self.armament.secondary_weapon = Some(Box::new(ranger_flashbang_weapon()));
            }
        }
    }
}
