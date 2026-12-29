//! Typed continuations for the authored modules on one Object.

use super::entity_lifecycle_inventory::FiringTrackerPersist;
use super::entity_lifecycle_projectiles::ProjectileFlightResiduals;
use super::entity_lifecycle::{
    CreateObjectDieTransfer, EmoticonSurrender, FireWeaponWhenDeadResidual,
    SpecialPowerCooldown, WeaponLockResidual,
};
use super::entity_lifecycle_weapon_slots::WeaponSlots;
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
    pub(crate) weapon_slots: Option<WeaponSlots>,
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
    pub(crate) slow_death: Option<generals_sim::object::slow_death::HostSlowDeathData>,
    pub(crate) height_die: Option<crate::game_logic::host_height_die::HostHeightDieData>,
    pub(crate) fuel_air_gas_slow_death: Option<crate::game_logic::host_fuel_air_gas_slow_death::HostFuelAirGasSlowDeathData>,
    pub(crate) missile_launcher_building: Option<crate::game_logic::host_missile_launcher_building_update::HostMissileLauncherBuildingUpdateData>,
    pub(crate) scud_storm_missile_flight: Option<crate::game_logic::host_scud_storm_missile_flight::HostScudStormMissileFlightData>,
    pub(crate) cargo_delivery: Option<crate::game_logic::host_deliver_payload::CargoDelivery>,
    pub(crate) artillery_barrage_transport: Option<crate::game_logic::host_artillery_barrage_flight::HostArtilleryBarrageFlightData>,
    pub(crate) a10_strike_transport: Option<generals_sim::a10_flight::A10Flight>,
    pub(crate) tensile_formation: Option<crate::game_logic::host_tensile_formation::HostTensileFormationData>,
    pub(crate) fire_spread: Option<crate::game_logic::host_fire_spread::HostFireSpreadData>,
    pub(crate) base_regenerate: Option<crate::game_logic::host_base_regenerate::HostBaseRegenerateData>,
    pub(crate) default_auto_heal: Option<crate::game_logic::host_heal::HostDefaultAutoHealData>,
    pub(crate) ambulance_auto_heal: Option<crate::game_logic::host_heal::HostAmbulanceAutoHealData>,
    pub(crate) animation_steering: Option<AnimationSteering>,
    pub(crate) float_update: Option<generals_sim::object::float_update::FloatUpdateState>,
    pub(crate) prone_update: Option<generals_sim::object::prone_update::ProneUpdateState>,
    pub(crate) radius_decal_update: Option<crate::game_logic::host_radius_decal_update::HostRadiusDecalUpdateData>,
    pub(crate) spectre_gunship_deployment: Option<crate::game_logic::host_spectre_gunship_deployment::HostSpectreGunshipDeploymentData>,
    pub(crate) spectre_gunship_update: Option<crate::game_logic::host_spectre_gunship_update::HostSpectreGunshipUpdateData>,
    pub(crate) smart_bomb_target_homing: Option<crate::game_logic::host_smart_bomb_target_homing::HostSmartBombTargetHomingData>,
    pub(crate) helicopter_slow_death: Option<crate::game_logic::host_helicopter_slow_death::HostHelicopterSlowDeathData>,
    pub(crate) jet_slow_death: Option<crate::game_logic::host_jet_slow_death::HostJetSlowDeathData>,
    /// A landed aircraft can retain its skid after coming to rest.
    pub(crate) crash_skid: Option<crate::game_logic::crash_skid::CrashSkid>,
    pub(crate) mine_data: Option<crate::game_logic::host_mines::HostMineData>,
    pub(crate) firing_tracker: Option<FiringTrackerPersist>,
    pub(crate) assault_transport: Option<crate::game_logic::host_troop_crawler::HostAssaultTransportState>,
    pub(crate) deploy_style: Option<crate::game_logic::host_deploy_style::HostDeployStyleData>,
    pub(crate) slaved_update: Option<crate::game_logic::host_slave_drones::SlavedUpdateState>,
    pub(crate) command_button_hunt: Option<crate::game_logic::host_command_button_hunt::HostCommandButtonHuntData>,
    pub(crate) fire_weapon_when_dead: Option<FireWeaponWhenDeadResidual>,
    pub(crate) create_object_die_transfer: Option<CreateObjectDieTransfer>,
    pub(crate) special_power_cooldowns: Option<SpecialPowerCooldown>,
    pub(crate) authored_special_power_timers: Option<std::collections::BTreeMap<u32, (f32, u32)>>,
    pub(crate) weapon_lock: Option<WeaponLockResidual>,
    pub(crate) emoticon_surrender: Option<EmoticonSurrender>,
    pub(crate) projectile_flight: Option<ProjectileFlightResiduals>,
    pub(crate) parachute_attachments: Option<parachute_contain::ParachuteAttachments>,
}

impl ObjectBehaviorRecords {
    pub(crate) fn capture(object: &Object) -> Result<Self, ObjectLifecycleError> {
        let records = Self {
            weapon_slots: WeaponSlots::present(object)
                .then(|| WeaponSlots::from_object(object)),
            turret_runtime: (object.turrets.turret_ai.turret_enabled || object.turrets.turret_runtime.seeded)
                .then(|| turret_runtime_persist::capture(object))
                .transpose()?,
            alt_turret: alt_turret_persist::present(object)
                .then(|| alt_turret_persist::capture(object))
                .transpose()?,
            upgrade_die: object.life.death_effects.upgrade_die.clone(),
            special_power_completion: object.life.death_effects.special_power_completion.clone(),
            battle_bus_body: object.condition.damage.battle_bus_body.clone(),
            capture_channel: object.abilities.interactions.capture_channel.clone(),
            hacker_disable_channel: object.abilities.interactions.hacker_disable_channel.clone(),
            topple_data: object.display.collapse.topple_data.clone().map(|state| *state),
            structure_topple_data: object.display.collapse.structure_topple_data.clone().map(|state| *state),
            structure_collapse_data: object.display.collapse.structure_collapse_data.clone().map(|state| *state),
            crash_skid: object.motion.physics.crash_skid.clone().map(|state| *state),
            keep_object_die: object.life.death_effects.keep_object_die.clone(),
            wave_guide_data: object.display.collapse.wave_guide_data.clone().map(|state| *state),
            bone_fx_damage: object
                .condition.damage.bone_fx_damage
                .as_deref()
                .map(|state| Box::new(state.snapshot())),
            poisoned_behavior: object.condition.damage.poisoned_behavior.clone(),
            defection_helper: object.abilities.interactions.defection_helper.clone(),
            fire_weapon_power: object.abilities.powers.fire_weapon_power.clone(),
            transition_damage_fx: object.condition.damage.transition_damage_fx.clone().map(|state| *state),
            fx_list_die: object.life.demise.fx_list_die.clone().map(|state| *state),
            create_object_die: object.life.demise.create_object_die.clone().map(|state| *state),
            lifetime_update: object.life.demise.lifetime_update.clone(),
            slow_death: object.life.slow_death.clone().map(|state| *state),
            height_die: object.life.demise.height_die.clone(),
            fuel_air_gas_slow_death: object.life.demise.fuel_air_gas_slow_death.clone(),
            missile_launcher_building: object.abilities.powers.missile_launcher_building.clone().map(|state| *state),
            scud_storm_missile_flight: object.aircraft.flights.scud_storm_missile_flight.clone().map(|state| *state),
            cargo_delivery: object.aircraft.flights.cargo_delivery.clone().map(|state| *state),
            artillery_barrage_transport: object.aircraft.flights.artillery_barrage_transport.clone().map(|state| *state),
            a10_strike_transport: object.aircraft.flights.a10_strike_transport.clone().map(|state| *state),
            tensile_formation: object.squad.tensile_formation.clone().map(|state| *state),
            fire_spread: object.condition.damage.fire_spread.clone().map(|state| *state),
            base_regenerate: object.condition.healing.base_regenerate.clone(),
            default_auto_heal: object.condition.healing.default_auto_heal.clone(),
            ambulance_auto_heal: object.condition.healing.ambulance_auto_heal.clone(),
            animation_steering: object.display.collapse.animation_steering,
            float_update: object.display.collapse.float_update.clone(),
            prone_update: object.display.collapse.prone_update.clone(),
            radius_decal_update: object.display.appearance.radius_decal_update.clone().map(|state| *state),
            spectre_gunship_deployment: object.abilities.powers.spectre_gunship_deployment.clone().map(|state| *state),
            spectre_gunship_update: object.abilities.powers.spectre_gunship_update.clone().map(|state| *state),
            smart_bomb_target_homing: object.aircraft.flights.smart_bomb_target_homing.clone(),
            helicopter_slow_death: object.life.demise.helicopter_slow_death.clone().map(|state| *state),
            jet_slow_death: object.life.demise.jet_slow_death.clone().map(|state| *state),
            mine_data: object.effects.mine_data.clone().map(|state| *state),
            firing_tracker: FiringTrackerPersist::present(object)
                .then(|| FiringTrackerPersist::capture(object))
                .transpose()?,
            assault_transport: object.transit.passengers.assault_transport.clone().map(|state| *state),
            deploy_style: object.squad.deploy_style.clone(),
            slaved_update: object.squad.slaved_update.clone(),
            command_button_hunt: object.orders.command_button_hunt.clone(),
            fire_weapon_when_dead: FireWeaponWhenDeadResidual::present(object)
                .then(|| FireWeaponWhenDeadResidual::from_object(object)),
            create_object_die_transfer: CreateObjectDieTransfer::present(object)
                .then(|| CreateObjectDieTransfer::from_object(object)),
            special_power_cooldowns: SpecialPowerCooldown::present(object)
                .then(|| SpecialPowerCooldown::from_object(object)),
            authored_special_power_timers: (!object.abilities.special_powers.authored_special_power_timers.is_empty())
                .then(|| {
                    object
                        .abilities.special_powers.authored_special_power_timers
                        .iter()
                        .map(|(&index, &timer)| (index, timer))
                        .collect()
                }),
            weapon_lock: WeaponLockResidual::present(object)
                .then(|| WeaponLockResidual::from_object(object)),
            emoticon_surrender: EmoticonSurrender::present(object)
                .then(|| EmoticonSurrender::from_object(object)),
            projectile_flight: ProjectileFlightResiduals::present(object)
                .then(|| ProjectileFlightResiduals::from_object(object)),
            parachute_attachments: object.aircraft.flights.parachute_attachments.clone().map(|state| *state),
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
            object.life.death_effects.upgrade_die = Some(saved);
        }
        if let Some(saved) = self.special_power_completion {
            object.life.death_effects.special_power_completion = Some(saved);
        }
        if let Some(saved) = self.battle_bus_body {
            object.condition.damage.battle_bus_body = Some(saved);
        }
        if let Some(saved) = self.capture_channel {
            object.abilities.interactions.capture_channel = Some(saved);
        }
        if let Some(saved) = self.hacker_disable_channel {
            object.abilities.interactions.hacker_disable_channel = Some(saved);
        }
        if let Some(saved) = self.topple_data {
            object.display.collapse.topple_data = Some(Box::new(saved));
        }
        if let Some(saved) = self.structure_topple_data {
            object.display.collapse.structure_topple_data = Some(Box::new(saved));
        }
        if let Some(saved) = self.structure_collapse_data {
            object.display.collapse.structure_collapse_data = Some(Box::new(saved));
        }
        object.motion.physics.crash_skid = self.crash_skid.map(Box::new);
        if let Some(saved) = self.keep_object_die {
            object.life.death_effects.keep_object_die = Some(saved);
        }
        if let Some(saved) = self.wave_guide_data {
            object.display.collapse.wave_guide_data = Some(Box::new(saved));
        }
        if let Some(saved) = self.bone_fx_damage {
            object.condition.damage.bone_fx_damage = Some(saved);
        }
        if let Some(saved) = self.poisoned_behavior {
            object.condition.damage.poisoned_behavior = Some(saved);
        }
        if let Some(saved) = self.defection_helper {
            object.abilities.interactions.defection_helper = Some(saved);
        }
        if let Some(saved) = self.fire_weapon_power {
            object.abilities.powers.fire_weapon_power = Some(saved);
        }
        if let Some(saved) = self.transition_damage_fx {
            object.condition.damage.transition_damage_fx = Some(Box::new(saved));
        }
        if let Some(saved) = self.fx_list_die {
            object.life.demise.fx_list_die = Some(Box::new(saved));
        }
        if let Some(saved) = self.create_object_die {
            object.life.demise.create_object_die = Some(Box::new(saved));
        }
        if let Some(saved) = self.lifetime_update {
            object.life.demise.lifetime_update = Some(saved);
        }
        if let Some(saved) = self.slow_death {
            object.life.slow_death = Some(Box::new(saved));
        }
        if let Some(saved) = self.height_die {
            object.life.demise.height_die = Some(saved);
        }
        if let Some(saved) = self.fuel_air_gas_slow_death {
            object.life.demise.fuel_air_gas_slow_death = Some(saved);
        }
        if let Some(saved) = self.missile_launcher_building {
            object.abilities.powers.missile_launcher_building = Some(Box::new(saved));
        }
        if let Some(saved) = self.scud_storm_missile_flight {
            object.aircraft.flights.scud_storm_missile_flight = Some(Box::new(saved));
        }
        object.aircraft.flights.cargo_delivery = self.cargo_delivery.map(Box::new);
        if let Some(saved) = self.artillery_barrage_transport {
            object.aircraft.flights.artillery_barrage_transport = Some(Box::new(saved));
        }
        if let Some(saved) = self.a10_strike_transport {
            object.aircraft.flights.a10_strike_transport = Some(Box::new(saved));
        }
        if let Some(saved) = self.tensile_formation {
            object.squad.tensile_formation = Some(Box::new(saved));
        }
        if let Some(saved) = self.fire_spread {
            object.condition.damage.fire_spread = Some(Box::new(saved));
        }
        if let Some(saved) = self.base_regenerate {
            object.condition.healing.base_regenerate = Some(saved);
        }
        if let Some(saved) = self.default_auto_heal {
            object.condition.healing.default_auto_heal = Some(saved);
        }
        if let Some(saved) = self.ambulance_auto_heal {
            object.condition.healing.ambulance_auto_heal = Some(saved);
        }
        if let Some(saved) = self.animation_steering {
            object.display.collapse.animation_steering = Some(saved);
        }
        if let Some(saved) = self.float_update {
            object.display.collapse.float_update = Some(saved);
        }
        if let Some(saved) = self.prone_update {
            object.display.collapse.prone_update = Some(saved);
        }
        if let Some(saved) = self.radius_decal_update {
            object.display.appearance.radius_decal_update = Some(Box::new(saved));
        }
        if let Some(saved) = self.spectre_gunship_deployment {
            object.abilities.powers.spectre_gunship_deployment = Some(Box::new(saved));
        }
        if let Some(saved) = self.spectre_gunship_update {
            object.abilities.powers.spectre_gunship_update = Some(Box::new(saved));
        }
        if let Some(saved) = self.smart_bomb_target_homing {
            object.aircraft.flights.smart_bomb_target_homing = Some(saved);
        }
        if let Some(saved) = self.helicopter_slow_death {
            object.life.demise.helicopter_slow_death = Some(Box::new(saved));
        }
        if let Some(saved) = self.jet_slow_death {
            object.life.demise.jet_slow_death = Some(Box::new(saved));
        }
        if let Some(saved) = self.mine_data {
            object.effects.mine_data = Some(Box::new(saved));
        }
        if let Some(saved) = self.firing_tracker {
            saved.apply(object);
        }
        if let Some(saved) = self.assault_transport {
            object.transit.passengers.assault_transport = Some(Box::new(saved));
        }
        if let Some(saved) = self.deploy_style {
            object.squad.deploy_style = Some(saved);
        }
        if let Some(saved) = self.slaved_update {
            object.squad.slaved_update = Some(saved);
        }
        if let Some(saved) = self.command_button_hunt {
            object.orders.command_button_hunt = Some(saved);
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
            object.abilities.powers.special_power_cooldown = 0.0;
            object.abilities.powers.special_power_cooldown_remaining = 0.0;
            if let Some(timers) = object.abilities.special_powers.present_mut() {
                timers.cooldowns.clear();
                timers.paused.clear();
                timers.authored_public_timer_registered.clear();
                timers.authored_public_timer_hidden_by_science.clear();
            }
        }
        if let Some(timers) = object.abilities.special_powers.present_mut() {
            timers.authored_special_power_timers.clear();
        }
        for (module, timer) in self.authored_special_power_timers.into_iter().flatten() {
            object
                .abilities.special_powers
                .authored_special_power_timers
                .insert(module, timer);
        }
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
            object.aircraft.flights.parachute_attachments = Some(Box::new(saved));
        }
        Ok(())
    }
}
