//! Typed continuations for the authored modules on one Object.

use super::entity_lifecycle_inventory::FiringTrackerPersist;
use super::entity_lifecycle_projectiles::ProjectileFlightResiduals;
use super::entity_lifecycle_residuals::{
    CreateObjectDieTransferResidual, EmoticonSurrenderResidual, FireWeaponWhenDeadResidual,
    SpecialPowerCooldownResidual, WeaponLockResidual,
};
use super::entity_lifecycle_weapon_slots::WeaponSlotsResidual;
use super::{
    CaptureChannelState, HackerDisableChannelState, Object, alt_turret_persist, parachute_contain,
    turret_runtime_persist,
};
use crate::save_load::snapshot::object_lifecycle::ObjectLifecycleError;
use generals_sim::object::animation_steering::AnimationSteering;
use serde::{Deserialize, Serialize};

/// Absent records leave receiving template defaults in place.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct ObjectBehaviorRecords {
    pub(crate) weapon_slots: Option<WeaponSlotsResidual>,
    pub(crate) turret_runtime: Option<turret_runtime_persist::Persist>,
    pub(crate) alt_turret: Option<alt_turret_persist::Persist>,
    pub(crate) upgrade_die: Option<crate::game_logic::host_upgrade_die::HostUpgradeDieData>,
    pub(crate) special_power_completion: Option<crate::game_logic::host_special_power_completion_die::HostSpecialPowerCompletionDieData>,
    pub(crate) battle_bus_body: Option<crate::game_logic::host_battle_bus::HostBattleBusBodyData>,
    pub(crate) capture_channel: Option<CaptureChannelState>,
    pub(crate) hacker_disable_channel: Option<HackerDisableChannelState>,
    pub(crate) topple_data: Option<crate::game_logic::host_topple::HostToppleData>,
    pub(crate) structure_topple_data: Option<crate::game_logic::host_structure_topple::HostStructureToppleData>,
    pub(crate) structure_collapse_data: Option<crate::game_logic::host_structure_collapse::HostStructureCollapseData>,
    pub(crate) keep_object_die: Option<crate::game_logic::host_keep_object_die::HostKeepObjectDieData>,
    pub(crate) wave_guide_data: Option<crate::game_logic::host_wave_guide::HostWaveGuideData>,
    pub(crate) bone_fx_damage: Option<Box<crate::game_logic::host_bone_fx_damage::HostBoneFxDamageData>>,
    pub(crate) poisoned_behavior: Option<crate::game_logic::host_poisoned_behavior::HostPoisonedBehaviorData>,
    pub(crate) defection_helper: Option<crate::game_logic::host_defection_helper::HostDefectionHelperData>,
    pub(crate) fire_weapon_power: Option<crate::game_logic::host_fire_weapon_power::HostFireWeaponPowerRequest>,
    pub(crate) transition_damage_fx: Option<crate::game_logic::host_transition_damage_fx::HostTransitionDamageFxData>,
    pub(crate) fx_list_die: Option<crate::game_logic::host_fx_list_die::HostFxListDieData>,
    pub(crate) create_object_die: Option<crate::game_logic::host_create_object_die::HostCreateObjectDieData>,
    pub(crate) lifetime_update: Option<generals_sim::object::lifetime::LifetimeTimer>,
    pub(crate) slow_death: Option<crate::game_logic::host_slow_death::HostSlowDeathData>,
    pub(crate) height_die: Option<crate::game_logic::host_height_die::HostHeightDieData>,
    pub(crate) fuel_air_gas_slow_death: Option<crate::game_logic::host_fuel_air_gas_slow_death::HostFuelAirGasSlowDeathData>,
    pub(crate) missile_launcher_building: Option<crate::game_logic::host_missile_launcher_building_update::HostMissileLauncherBuildingUpdateData>,
    pub(crate) scud_storm_missile_flight: Option<crate::game_logic::host_scud_storm_missile_flight::HostScudStormMissileFlightData>,
    pub(crate) carpet_bomb_transport: Option<crate::game_logic::host_carpet_bomb_flight::HostCarpetBombFlightData>,
    pub(crate) artillery_barrage_transport: Option<crate::game_logic::host_artillery_barrage_flight::HostArtilleryBarrageFlightData>,
    pub(crate) a10_strike_transport: Option<crate::game_logic::host_a10_strike_flight::HostA10StrikeFlightData>,
    pub(crate) daisy_cutter_transport: Option<crate::game_logic::host_daisy_cutter_flight::HostDaisyCutterFlightData>,
    pub(crate) anthrax_bomb_transport: Option<crate::game_logic::host_anthrax_bomb_flight::HostAnthraxBombFlightData>,
    pub(crate) cluster_mines_transport: Option<crate::game_logic::host_cluster_mines_flight::HostClusterMinesFlightData>,
    pub(crate) emp_pulse_transport: Option<crate::game_logic::host_emp_pulse_flight::HostEmpPulseFlightData>,
    pub(crate) tensile_formation: Option<crate::game_logic::host_tensile_formation::HostTensileFormationData>,
    pub(crate) fire_spread: Option<crate::game_logic::host_fire_spread::HostFireSpreadData>,
    pub(crate) base_regenerate: Option<crate::game_logic::host_base_regenerate::HostBaseRegenerateData>,
    pub(crate) default_auto_heal: Option<crate::game_logic::host_heal::HostDefaultAutoHealData>,
    pub(crate) enemy_near: Option<crate::game_logic::host_enemy_near::HostEnemyNearData>,
    pub(crate) animation_steering: Option<AnimationSteering>,
    pub(crate) float_update: Option<crate::game_logic::host_float_update::HostFloatUpdateData>,
    pub(crate) prone_update: Option<crate::game_logic::host_prone_update::HostProneUpdateData>,
    pub(crate) radius_decal_update: Option<crate::game_logic::host_radius_decal_update::HostRadiusDecalUpdateData>,
    pub(crate) checkpoint_update: Option<crate::game_logic::host_checkpoint_update::HostCheckpointUpdateData>,
    pub(crate) spectre_gunship_deployment: Option<crate::game_logic::host_spectre_gunship_deployment::HostSpectreGunshipDeploymentData>,
    pub(crate) spectre_gunship_update: Option<crate::game_logic::host_spectre_gunship_update::HostSpectreGunshipUpdateData>,
    pub(crate) smart_bomb_target_homing: Option<crate::game_logic::host_smart_bomb_target_homing::HostSmartBombTargetHomingData>,
    pub(crate) helicopter_slow_death: Option<crate::game_logic::host_helicopter_slow_death::HostHelicopterSlowDeathData>,
    pub(crate) jet_slow_death: Option<crate::game_logic::host_jet_slow_death::HostJetSlowDeathData>,
    pub(crate) mine_data: Option<crate::game_logic::host_mines::HostMineData>,
    pub(crate) firing_tracker: Option<FiringTrackerPersist>,
    pub(crate) assault_transport: Option<crate::game_logic::host_troop_crawler::HostAssaultTransportState>,
    pub(crate) deploy_style: Option<crate::game_logic::host_deploy_style::HostDeployStyleData>,
    pub(crate) slaved_update: Option<crate::game_logic::host_slave_drones::SlavedUpdateState>,
    pub(crate) command_button_hunt: Option<crate::game_logic::host_command_button_hunt::HostCommandButtonHuntData>,
    pub(crate) fire_weapon_when_dead: Option<FireWeaponWhenDeadResidual>,
    pub(crate) create_object_die_transfer: Option<CreateObjectDieTransferResidual>,
    pub(crate) special_power_cooldowns: Option<SpecialPowerCooldownResidual>,
    pub(crate) authored_special_power_timers: Option<std::collections::BTreeMap<u32, (f32, u32)>>,
    pub(crate) weapon_lock: Option<WeaponLockResidual>,
    pub(crate) emoticon_surrender: Option<EmoticonSurrenderResidual>,
    pub(crate) projectile_flight: Option<ProjectileFlightResiduals>,
    pub(crate) parachute_attachments: Option<parachute_contain::ParachuteAttachments>,
}

impl ObjectBehaviorRecords {
    pub(crate) fn capture(object: &Object) -> Result<Self, ObjectLifecycleError> {
        let records = Self {
            weapon_slots: WeaponSlotsResidual::present(object)
                .then(|| WeaponSlotsResidual::from_object(object)),
            turret_runtime: (object.turret_ai.turret_enabled || object.turret_runtime.seeded)
                .then(|| turret_runtime_persist::capture(object))
                .transpose()?,
            alt_turret: alt_turret_persist::present(object)
                .then(|| alt_turret_persist::capture(object))
                .transpose()?,
            upgrade_die: object.upgrade_die.clone(),
            special_power_completion: object.special_power_completion.clone(),
            battle_bus_body: object.battle_bus_body.clone(),
            capture_channel: object.capture_channel.clone(),
            hacker_disable_channel: object.hacker_disable_channel.clone(),
            topple_data: object.topple_data.clone(),
            structure_topple_data: object.structure_topple_data.clone(),
            structure_collapse_data: object.structure_collapse_data.clone(),
            keep_object_die: object.keep_object_die.clone(),
            wave_guide_data: object.wave_guide_data.clone(),
            bone_fx_damage: object
                .bone_fx_damage
                .as_deref()
                .map(|state| Box::new(state.snapshot())),
            poisoned_behavior: object.poisoned_behavior.clone(),
            defection_helper: object.defection_helper.clone(),
            fire_weapon_power: object.fire_weapon_power.clone(),
            transition_damage_fx: object.transition_damage_fx.clone(),
            fx_list_die: object.fx_list_die.clone(),
            create_object_die: object.create_object_die.clone(),
            lifetime_update: object.lifetime_update.clone(),
            slow_death: object.slow_death.clone(),
            height_die: object.height_die.clone(),
            fuel_air_gas_slow_death: object.fuel_air_gas_slow_death.clone(),
            missile_launcher_building: object.missile_launcher_building.clone(),
            scud_storm_missile_flight: object.scud_storm_missile_flight.clone(),
            carpet_bomb_transport: object.carpet_bomb_transport.clone(),
            artillery_barrage_transport: object.artillery_barrage_transport.clone(),
            a10_strike_transport: object.a10_strike_transport.clone(),
            daisy_cutter_transport: object.daisy_cutter_transport.clone(),
            anthrax_bomb_transport: object.anthrax_bomb_transport.clone(),
            cluster_mines_transport: object.cluster_mines_transport.clone(),
            emp_pulse_transport: object.emp_pulse_transport.clone(),
            tensile_formation: object.tensile_formation.clone(),
            fire_spread: object.fire_spread.clone(),
            base_regenerate: object.base_regenerate.clone(),
            default_auto_heal: object.default_auto_heal.clone(),
            enemy_near: object.enemy_near.clone(),
            animation_steering: object.animation_steering,
            float_update: object.float_update.clone(),
            prone_update: object.prone_update.clone(),
            radius_decal_update: object.radius_decal_update.clone(),
            checkpoint_update: object.checkpoint_update.clone(),
            spectre_gunship_deployment: object.spectre_gunship_deployment.clone(),
            spectre_gunship_update: object.spectre_gunship_update.clone(),
            smart_bomb_target_homing: object.smart_bomb_target_homing.clone(),
            helicopter_slow_death: object.helicopter_slow_death.clone(),
            jet_slow_death: object.jet_slow_death.clone(),
            mine_data: object.mine_data.clone(),
            firing_tracker: FiringTrackerPersist::present(object)
                .then(|| FiringTrackerPersist::capture(object))
                .transpose()?,
            assault_transport: object.assault_transport.clone(),
            deploy_style: object.deploy_style.clone(),
            slaved_update: object.slaved_update.clone(),
            command_button_hunt: object.command_button_hunt.clone(),
            fire_weapon_when_dead: FireWeaponWhenDeadResidual::present(object)
                .then(|| FireWeaponWhenDeadResidual::from_object(object)),
            create_object_die_transfer: CreateObjectDieTransferResidual::present(object)
                .then(|| CreateObjectDieTransferResidual::from_object(object)),
            special_power_cooldowns: SpecialPowerCooldownResidual::present(object)
                .then(|| SpecialPowerCooldownResidual::from_object(object)),
            authored_special_power_timers: (!object.authored_special_power_timers.is_empty())
                .then(|| {
                    object
                        .authored_special_power_timers
                        .iter()
                        .map(|(&index, &timer)| (index, timer))
                        .collect()
                }),
            weapon_lock: WeaponLockResidual::present(object)
                .then(|| WeaponLockResidual::from_object(object)),
            emoticon_surrender: EmoticonSurrenderResidual::present(object)
                .then(|| EmoticonSurrenderResidual::from_object(object)),
            projectile_flight: ProjectileFlightResiduals::present(object)
                .then(|| ProjectileFlightResiduals::from_object(object)),
            parachute_attachments: object.parachute_attachments.clone(),
        };
        records.validate_special_power_timers()?;
        Ok(records)
    }

    pub(crate) fn validate_special_power_timers(&self) -> Result<(), ObjectLifecycleError> {
        if self
            .authored_special_power_timers
            .as_ref()
            .is_some_and(|timers| timers.values().any(|(remaining, _)| !remaining.is_finite()))
            || self.special_power_cooldowns.as_ref().is_some_and(|power| {
                power.per_power.values().any(|remaining| !remaining.is_finite())
            })
        {
            return Err(ObjectLifecycleError::InvalidOwnerComponent {
                component: "special-power timer",
            });
        }
        Ok(())
    }

    pub(crate) fn validate_for(&self, object: &Object) -> Result<(), ObjectLifecycleError> {
        self.validate_special_power_timers()?;
        if let Some(slots) = &self.weapon_slots {
            slots.validate()?;
        }
        if let Some(turret) = &self.turret_runtime {
            turret.validate_for_owner(object)?;
        }
        if let Some(turret) = &self.alt_turret {
            turret.validate_for_owner(object)?;
        }
        if let Some(tracker) = &self.firing_tracker {
            tracker.validate()?;
        }
        if self
            .slaved_update
            .as_ref()
            .is_some_and(|state| !state.validate())
        {
            return Err(ObjectLifecycleError::InvalidOwnerComponent {
                component: "slaved update",
            });
        }
        if self
            .parachute_attachments
            .as_ref()
            .is_some_and(|state| !state.validate())
        {
            return Err(ObjectLifecycleError::InvalidOwnerComponent {
                component: "parachute attachments",
            });
        }
        Ok(())
    }

    pub(crate) fn apply(self, object: &mut Object) -> Result<(), ObjectLifecycleError> {
        if let Some(saved) = self.weapon_slots {
            saved.apply(object);
        }
        if let Some(saved) = self.turret_runtime {
            saved.apply(object)?;
        }
        if let Some(saved) = self.alt_turret {
            saved.apply(object)?;
        }
        if let Some(saved) = self.upgrade_die {
            object.upgrade_die = Some(saved);
        }
        if let Some(saved) = self.special_power_completion {
            object.special_power_completion = Some(saved);
        }
        if let Some(saved) = self.battle_bus_body {
            object.battle_bus_body = Some(saved);
        }
        if let Some(saved) = self.capture_channel {
            object.capture_channel = Some(saved);
        }
        if let Some(saved) = self.hacker_disable_channel {
            object.hacker_disable_channel = Some(saved);
        }
        if let Some(saved) = self.topple_data {
            object.topple_data = Some(saved);
        }
        if let Some(saved) = self.structure_topple_data {
            object.structure_topple_data = Some(saved);
        }
        if let Some(saved) = self.structure_collapse_data {
            object.structure_collapse_data = Some(saved);
        }
        if let Some(saved) = self.keep_object_die {
            object.keep_object_die = Some(saved);
        }
        if let Some(saved) = self.wave_guide_data {
            object.wave_guide_data = Some(saved);
        }
        if let Some(saved) = self.bone_fx_damage {
            object.bone_fx_damage = Some(saved);
        }
        if let Some(saved) = self.poisoned_behavior {
            object.poisoned_behavior = Some(saved);
        }
        if let Some(saved) = self.defection_helper {
            object.defection_helper = Some(saved);
        }
        if let Some(saved) = self.fire_weapon_power {
            object.fire_weapon_power = Some(saved);
        }
        if let Some(saved) = self.transition_damage_fx {
            object.transition_damage_fx = Some(saved);
        }
        if let Some(saved) = self.fx_list_die {
            object.fx_list_die = Some(saved);
        }
        if let Some(saved) = self.create_object_die {
            object.create_object_die = Some(saved);
        }
        if let Some(saved) = self.lifetime_update {
            object.lifetime_update = Some(saved);
        }
        if let Some(saved) = self.slow_death {
            object.slow_death = Some(saved);
        }
        if let Some(saved) = self.height_die {
            object.height_die = Some(saved);
        }
        if let Some(saved) = self.fuel_air_gas_slow_death {
            object.fuel_air_gas_slow_death = Some(saved);
        }
        if let Some(saved) = self.missile_launcher_building {
            object.missile_launcher_building = Some(saved);
        }
        if let Some(saved) = self.scud_storm_missile_flight {
            object.scud_storm_missile_flight = Some(saved);
        }
        if let Some(saved) = self.carpet_bomb_transport {
            object.carpet_bomb_transport = Some(saved);
        }
        if let Some(saved) = self.artillery_barrage_transport {
            object.artillery_barrage_transport = Some(saved);
        }
        if let Some(saved) = self.a10_strike_transport {
            object.a10_strike_transport = Some(saved);
        }
        if let Some(saved) = self.daisy_cutter_transport {
            object.daisy_cutter_transport = Some(saved);
        }
        if let Some(saved) = self.anthrax_bomb_transport {
            object.anthrax_bomb_transport = Some(saved);
        }
        if let Some(saved) = self.cluster_mines_transport {
            object.cluster_mines_transport = Some(saved);
        }
        if let Some(saved) = self.emp_pulse_transport {
            object.emp_pulse_transport = Some(saved);
        }
        if let Some(saved) = self.tensile_formation {
            object.tensile_formation = Some(saved);
        }
        if let Some(saved) = self.fire_spread {
            object.fire_spread = Some(saved);
        }
        if let Some(saved) = self.base_regenerate {
            object.base_regenerate = Some(saved);
        }
        if let Some(saved) = self.default_auto_heal {
            object.default_auto_heal = Some(saved);
        }
        if let Some(saved) = self.enemy_near {
            object.enemy_near = Some(saved);
        }
        if let Some(saved) = self.animation_steering {
            object.animation_steering = Some(saved);
        }
        if let Some(saved) = self.float_update {
            object.float_update = Some(saved);
        }
        if let Some(saved) = self.prone_update {
            object.prone_update = Some(saved);
        }
        if let Some(saved) = self.radius_decal_update {
            object.radius_decal_update = Some(saved);
        }
        if let Some(saved) = self.checkpoint_update {
            object.checkpoint_update = Some(saved);
        }
        if let Some(saved) = self.spectre_gunship_deployment {
            object.spectre_gunship_deployment = Some(saved);
        }
        if let Some(saved) = self.spectre_gunship_update {
            object.spectre_gunship_update = Some(saved);
        }
        if let Some(saved) = self.smart_bomb_target_homing {
            object.smart_bomb_target_homing = Some(saved);
        }
        if let Some(saved) = self.helicopter_slow_death {
            object.helicopter_slow_death = Some(saved);
        }
        if let Some(saved) = self.jet_slow_death {
            object.jet_slow_death = Some(saved);
        }
        if let Some(saved) = self.mine_data {
            object.mine_data = Some(saved);
        }
        if let Some(saved) = self.firing_tracker {
            saved.apply(object);
        }
        if let Some(saved) = self.assault_transport {
            object.assault_transport = Some(saved);
        }
        if let Some(saved) = self.deploy_style {
            object.deploy_style = Some(saved);
        }
        if let Some(saved) = self.slaved_update {
            object.slaved_update = Some(saved);
        }
        if let Some(saved) = self.command_button_hunt {
            object.command_button_hunt = Some(saved);
        }
        if let Some(saved) = self.fire_weapon_when_dead {
            saved.apply(object);
        }
        if let Some(saved) = self.create_object_die_transfer {
            saved.apply(object);
        }
        if let Some(saved) = self.special_power_cooldowns {
            saved.apply(object);
        } else {
            object.special_power_cooldown = 0.0;
            object.special_power_cooldown_remaining = 0.0;
            object.special_power_cooldowns.clear();
            object.special_power_paused.clear();
            object.authored_public_timer_registered.clear();
            object.authored_public_timer_hidden_by_science.clear();
        }
        object.authored_special_power_timers = self
            .authored_special_power_timers
            .into_iter()
            .flatten()
            .collect();
        object.refresh_special_power_aggregate_cooldown();
        if let Some(saved) = self.weapon_lock {
            saved.apply(object);
        }
        if let Some(saved) = self.emoticon_surrender {
            saved.apply(object);
        }
        if let Some(saved) = self.projectile_flight {
            saved.apply(object);
        }
        if let Some(saved) = self.parachute_attachments {
            object.parachute_attachments = Some(saved);
        }
        Ok(())
    }
}
