//! Object::initObject player-upgrade-sensitive host bootstrap.
//! Called only after the registered Object's semantic Drawable has been born
//! and bound. Constructor module identity, team and production veterancy remain
//! in the factory constructor phase; these are ordinary borrows, not mirrors.
use super::*;

impl GameLogic {
    pub(super) fn apply_factory_init_bootstrap_upgrades(
        &mut self,
        id: ObjectId,
        template_name: &str,
        team: Team,
        owner_player_id: Option<u32>,
    ) {
        let has_admitted_upgrade_roster = self.has_admitted_upgrade_roster(id);
        let frame = self.timing.frame;
        let no_players = game_engine::common::fast_hash::FxHashMap::default();
        let no_upgrade_mask = std::collections::HashSet::new();
        let Some(object) = self.objects.get_mut(&id) else {
            return;
        };
        let allow_upgrades = !object.status.under_construction && !object.status.destroyed;
        let players = if allow_upgrades {
            &self.roster.players
        } else {
            &no_players
        };
        // The Sentry Drone gun is the authored WeaponSet row `Conditions = None
        // / PRIMARY None` plus `WeaponSetUpgrade` (WEAPONSET_PLAYER_UPGRADE),
        // replayed by the ordered world mux after bootstrap; no template name
        // strips or equips a weapon here.

        // China Dragon Tank PRIMARY binds from the authored WeaponSet (C++
        // WeaponSet::updateWeaponSet from ThingTemplate), not a template-name
        // host table. Black Napalm refresh stays upgrade-time.

        // Host residual: China Gattling Tank dual ground/AA + continuous-fire ramp state.
        // Fail-closed: not Overlord/Helix/building gattling payloads.
        // Keyed on the authored PRIMARY weapon (GattlingTankGun), not the
        // template name — C++ WeaponSet::updateWeaponSet binds whatever the
        // authored WeaponSet names.
        if crate::game_logic::host_gattling_tank::is_gattling_tank_template(template_name)
            && object
                .weapon_name_for_slot(0)
                .is_none_or(|name| {
                    name.eq_ignore_ascii_case(
                        crate::game_logic::host_gattling_tank::GATTLING_TANK_GUN,
                    )
                })
        {
            use crate::game_logic::host_gattling_tank::{
                GattlingFireLevel, gattling_air_weapon, gattling_ground_weapon,
                has_chain_guns_upgrade,
            };
            let chain = has_chain_guns_upgrade(if allow_upgrades {
                &object.armament.upgrades.applied_upgrades
            } else {
                &no_upgrade_mask
            });
            object.armament.weapon = Some(gattling_ground_weapon(GattlingFireLevel::Base, chain));
            object.armament.secondary_weapon = Some(Box::new(gattling_air_weapon(GattlingFireLevel::Base, chain)));
            reset_continuous_fire_state(object);
        }

        // Host residual: China Gattling Cannon structure dual ground/AA + continuous-fire ramp.
        // Fail-closed: not full CONTINUOUS_FIRE_* model-condition animation matrix.
        // Keyed on the authored weapon, not the template name.
        if crate::game_logic::host_base_defense::is_authored_gattling_building(
            object.weapon_name_for_slot(0),
        ) {
            use crate::game_logic::host_base_defense::{
                gattling_building_air_weapon, gattling_building_ground_weapon,
                gattling_building_has_chain_guns,
            };
            use crate::game_logic::host_gattling_tank::GattlingFireLevel;
            let chain = gattling_building_has_chain_guns(if allow_upgrades {
                &object.armament.upgrades.applied_upgrades
            } else {
                &no_upgrade_mask
            });
            object.armament.weapon = Some(gattling_building_ground_weapon(
                GattlingFireLevel::Base,
                chain,
            ));
            object.armament.secondary_weapon =
                Some(Box::new(gattling_building_air_weapon(GattlingFireLevel::Base, chain)));
            reset_continuous_fire_state(object);
        }
        // C++ Object::initObject builds a fresh FiringTracker per object, so
        // continuous-fire ramp state starts cold for every chassis; Gattling
        // Tank/Cannon weapons bind from the authored WeaponSet,
        // not a template-name gate. Chain-guns refresh
        // stays upgrade-time.
        reset_continuous_fire_state(object);

        // Stinger Site PRIMARY/SECONDARY bind from the authored WeaponSet
        // (C++ WeaponSet::updateWeaponSet), not a template-name peel.
        // AP rockets refresh stays on the upgrade path.

        // GLA Scorpion PRIMARY binds from the authored WeaponSet (C++
        // WeaponSet::updateWeaponSet from ThingTemplate), not a name peel.
        // Residual: PLAYER_UPGRADE rocket SECONDARY only.
        // Gate keys on authored PRIMARY (ScorpionTankGun family), not a
        // template-name sniff (C++ WeaponSetUpgrade).
        // Fail-closed: not full SalvageCrate missile-rack W3D subobject matrix.
        if super::super::super::world_combat::ocl_and_scud::authored_scorpion_gun(object) {
            use crate::game_logic::host_scorpion::{
                has_ap_rockets_upgrade, has_scorpion_rocket_upgrade, salvage_tier_from_weapon_crate,
                scorpion_missile_weapon,
            };
            let tier = salvage_tier_from_weapon_crate(object.weapon_crate_upgrade());
            if has_scorpion_rocket_upgrade(if allow_upgrades {
                &object.armament.upgrades.applied_upgrades
            } else {
                &no_upgrade_mask
            }) {
                let ap = has_ap_rockets_upgrade(if allow_upgrades {
                    &object.armament.upgrades.applied_upgrades
                } else {
                    &no_upgrade_mask
                });
                object.armament.secondary_weapon =
                    Some(Box::new(scorpion_missile_weapon(ap, tier.dual_missile_clip())));
            }
        }

        // USA Raptor / King Raptor PRIMARY binds from the authored WeaponSet
        // (C++ WeaponSet::updateWeaponSet), not a template-name peel.
        // Laser Missiles refresh stays on the upgrade path.

        // China MiG PRIMARY binds from the authored WeaponSet (C++
        // WeaponSet::updateWeaponSet from ThingTemplate), not a name peel.
        // Black Napalm / Tactical Nuke upgrade refresh is unchanged.

        // USA Comanche PRIMARY/SECONDARY bind from the authored WeaponSet
        // (C++ WeaponSet::updateWeaponSet), not this name peel.
        // Retail rocket pods are a PLAYER_UPGRADE TERTIARY weapon; only expose
        // pods after the team owns the real upgrade.
        if !object.thing().template.has_receiving_weapon_sets()
            && crate::game_logic::host_comanche_rocket_pods::carries_comanche_weapon_set(
                object.authored_weapon_name_for_slot(0),
            )
        {
            use crate::game_logic::host_comanche_rocket_pods::{
                UPGRADE_COMANCHE_ROCKET_PODS, comanche_rocket_pod_weapon,
            };
            let has_pods = (allow_upgrades && object.has_upgrade_tag(UPGRADE_COMANCHE_ROCKET_PODS))
                || (allow_upgrades && object.has_upgrade_tag("Upgrade_ComancheRocketPods"))
                || players.values().any(|player| {
                    player.team == team && player.has_unlocked_upgrade(UPGRADE_COMANCHE_ROCKET_PODS)
                });
            if has_pods {
                object.armament.tertiary_weapon = Some(Box::new(comanche_rocket_pod_weapon()));
                object.apply_upgrade_tag(UPGRADE_COMANCHE_ROCKET_PODS);
                object.set_weapon_condition_at_frame(3, true, frame);
            } else {
                // The simple ObjectDefinition parser preserves the source
                // name but does not evaluate full WeaponSet Conditions.
                // Do not grant a condition-gated pod declaration early.
                object.armament.tertiary_weapon = None;
            }
        }

        // China Overlord / Emperor PRIMARY binds from the authored WeaponSet
        // (C++ WeaponSet::updateWeaponSet), not a template-name peel.
        // Uranium refresh stays on the upgrade path.

        // GLA Jarmen Kell PRIMARY binds from the authored WeaponSet
        // (C++ WeaponSet::updateWeaponSet), not a template-name peel.
        // AP refresh stays on the upgrade path.
        // Pilot-snipe is AutoChooseSources SECONDARY NONE (button/special only),
        // read from the authored WeaponSet (WeaponSet.cpp:816-822), not the name.

        // Host residual: GLA Rebel PRIMARY machine gun residual.
        // Fail-closed: not full ClipSize volley / CaptureBuilding / BoobyTrap matrix.
        // Keys on the authored GLARebelMachineGun primary, not chassis name.
        if object.authored_weapon_name_for_slot(0).is_some_and(|w| {
            w.eq_ignore_ascii_case(crate::game_logic::host_gla_rebel::REBEL_MACHINE_GUN)
        }) {
            use crate::game_logic::host_gla_rebel::{has_ap_bullets_upgrade, rebel_weapon};
            let ap = has_ap_bullets_upgrade(if allow_upgrades {
                &object.armament.upgrades.applied_upgrades
            } else {
                &no_upgrade_mask
            });
            object.armament.weapon = Some(rebel_weapon(ap));
        }

        // Host residual: USA Ranger FlashBang SECONDARY residual.
        // FlashBang secondary is PLAYER_UPGRADE only (Upgrade_AmericaRangerFlashBangGrenade)
        // — parity with neutron shells / rocket pods: residual map may name the weapon,
        // but create strips it unless research is unlocked or template explicitly seeds it.
        // Fail-closed: not full SURRENDER surrender-AI / garrison clear matrix.
        // Keys on the authored RangerAdvancedCombatRifle / FlashBang slots, not chassis name.
        if object.authored_weapon_name_for_slot(0).is_some_and(|w| {
            w.eq_ignore_ascii_case(crate::game_logic::host_ranger::RANGER_RIFLE_WEAPON)
        }) || object.authored_weapon_name_for_slot(1).is_some_and(|w| {
            w.eq_ignore_ascii_case(crate::game_logic::host_ranger::RANGER_FLASHBANG_WEAPON)
        }) {
            use crate::game_logic::host_ranger::{
                UPGRADE_AMERICA_FLASHBANG, has_flashbang_equipped, ranger_flashbang_weapon,
            };
            // PRIMARY binds from the authored WeaponSet above (C++
            // WeaponSet::updateWeaponSet), not a name peel.
            let has_flashbang = has_flashbang_equipped(
                false,
                if allow_upgrades {
                    &object.armament.upgrades.applied_upgrades
                } else {
                    &no_upgrade_mask
                },
            ) || players
                .values()
                .any(|p| p.team == team && p.has_unlocked_upgrade(UPGRADE_AMERICA_FLASHBANG));
            if has_flashbang {
                object.armament.secondary_weapon = Some(Box::new(ranger_flashbang_weapon()));
                object.apply_upgrade_tag(UPGRADE_AMERICA_FLASHBANG);
            } else if object.thing().template.weapons.secondary_weapon_name.is_none()
                && object.thing().template.weapons.secondary_weapon.is_none()
            {
                // Strip residual map auto-equip; keep explicit test/seed secondaries.
                object.armament.secondary_weapon = None;
            } else if object.armament.secondary_weapon.is_some() {
                // Explicit seed/test secondary — normalize to residual flashbang stats.
                object.armament.secondary_weapon = Some(Box::new(ranger_flashbang_weapon()));
            }
        }

        // China MiniGunner PRIMARY/SECONDARY bind from the authored WeaponSet
        // (C++ WeaponSet::updateWeaponSet), not a template-name peel.
        // Chain-guns refresh stays in refresh_minigunner_weapon.
        if object.authors_minigunner_gun() {
            reset_continuous_fire_state(object);
        }

        // Host residual: GLA RPG Trooper / Tunnel Defender PRIMARY rocket residual.
        // Fail-closed: not full ScatterRadiusVsInfantry / projectile exhaust FX matrix.
        // RPG Trooper PRIMARY binds from the authored WeaponSet (C++
        // WeaponSet::updateWeaponSet), not a template-name peel.
        // AP Rockets stay on refresh_rpg_trooper_weapon.

        // GLA Terrorist PRIMARY binds from the authored WeaponSet above (C++
        // WeaponSet::updateWeaponSet), not a name peel.
        // Death-profile / demo charge residuals live in host_terrorist.

        // Bootstrap the remaining residual families. MaxHealthUpgrade runs
        // only in the ordered world mux after this object's birth admission.
        let mut power_plant_bonus = None;
        if let Some(player) = owner_player_id.and_then(|pid| players.get(&pid)) {
            if !has_admitted_upgrade_roster {
                power_plant_bonus =
                    object.run_authored_power_plant_upgrades(|name| player.has_unlocked_upgrade(name));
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
