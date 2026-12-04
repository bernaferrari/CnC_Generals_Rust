//! Produce ordered module-state payloads from a live Main `Object`.

use super::Object;
use super::entity_lifecycle_projectiles::ProjectileFlightResiduals;
use super::entity_lifecycle_residuals::{
    ActiveBodyCrushResidual, CreateObjectDieTransferResidual, EmoticonSurrenderResidual,
    FireWeaponWhenDeadResidual, PhysicsBehaviorResidual,
    SpecialPowerCooldownResidual, WeaponLockResidual,
};
use super::entity_lifecycle_tags::*;
use crate::save_load::snapshot::lifecycle_envelope::{EntityLifecycleCodecError, EntityModuleState};
use serde::{Deserialize, Serialize};

/// C++ OverlordContain::xfer portable object and active redirection phase.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct OverlordAddonResidual {
    pub helix_transport: bool,
    pub redirection_active: bool,
    pub portable_occupant: Option<crate::game_logic::ObjectId>,
}
impl OverlordAddonResidual {
    fn from_object(object: &Object) -> Self {
        Self {
            helix_transport: object.is_helix_transport,
            redirection_active: object.overlord_redirection_active,
            portable_occupant: object.overlord_portable_occupant,
        }
    }
    pub(crate) fn apply(self, object: &mut Object) {
        object.is_helix_transport = self.helix_transport;
        object.overlord_redirection_active = self.redirection_active;
        object.overlord_portable_occupant = self.portable_occupant;
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct PathFollowResidual {
    pub(crate) path_extra_distance: f32,
    pub(crate) is_exact_path: bool,
    pub(crate) is_attack_path: bool,
}

/// Object components restored after the ordered behavior-module states.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct ObjectLifecycleComponents {
    pub active_body: Option<ActiveBodyCrushResidual>,
    pub physics: Option<PhysicsBehaviorResidual>,
    pub railed_dock: Option<crate::game_logic::host_railed_transport::RailedDockState>,
    pub path_follow: Option<PathFollowResidual>,
    pub overlord_addon: Option<OverlordAddonResidual>,
}

impl ObjectLifecycleComponents {
    pub(crate) fn capture(object: &Object) -> Result<Self, EntityLifecycleCodecError> {
        let physics = PhysicsBehaviorResidual::from_object(object);
        if !physics.valid_for_owner(object.id) {
            return Err(EntityLifecycleCodecError::InvalidOwnerComponent {
                component: "physics behavior",
            });
        }
        Ok(Self {
            active_body: ActiveBodyCrushResidual::present(object)
                .then(|| ActiveBodyCrushResidual::from_object(object)),
            physics: Some(physics),
            railed_dock: has_railed_dock(object).then(|| object.railed_dock.snapshot()),
            path_follow: (object.path_extra_distance != 0.0
                || object.is_exact_path
                || object.is_attack_path)
                .then_some(PathFollowResidual {
                    path_extra_distance: object.path_extra_distance,
                    is_exact_path: object.is_exact_path,
                    is_attack_path: object.is_attack_path,
                }),
            overlord_addon: (object.is_helix_transport
                || object.overlord_portable_occupant.is_some()
                || object.overlord_redirection_active)
                .then(|| OverlordAddonResidual::from_object(object)),
        })
    }

    pub(crate) fn validate_for(&self, object: &Object) -> Result<(), EntityLifecycleCodecError> {
        if self.physics.as_ref().is_some_and(|state| !state.valid_for_owner(object.id)) {
            return Err(EntityLifecycleCodecError::InvalidOwnerComponent {
                component: "physics behavior",
            });
        }
        if self.railed_dock.is_some() && !has_railed_dock(object) {
            return Err(EntityLifecycleCodecError::InvalidOwnerComponent {
                component: "railed transport dock",
            });
        }
        Ok(())
    }

    pub(crate) fn apply(&self, object: &mut Object) {
        if let Some(body) = &self.active_body {
            body.clone().apply(object);
        }
        if let Some(physics) = &self.physics {
            physics.clone().apply(object);
        }
        if let Some(dock) = &self.railed_dock {
            object.railed_dock = dock.snapshot();
        }
        if let Some(path) = &self.path_follow {
            object.path_extra_distance = path.path_extra_distance;
            object.is_exact_path = path.is_exact_path;
            object.is_attack_path = path.is_attack_path;
        }
        if let Some(addon) = &self.overlord_addon {
            addon.clone().apply(object);
        }
    }
}

pub(crate) fn encode_payload<T: Serialize>(
    value: &T,
) -> Result<Vec<u8>, EntityLifecycleCodecError> {
    bincode_legacy::serialize(value).map_err(|_| EntityLifecycleCodecError::UnexpectedEof {
        context: "payload_encode",
    })
}

pub(crate) fn decode_payload<T: for<'de> Deserialize<'de>>(
    bytes: &[u8],
) -> Result<T, EntityLifecycleCodecError> {
    bincode_legacy::deserialize(bytes).map_err(|_| EntityLifecycleCodecError::UnexpectedEof {
        context: "payload_decode",
    })
}

pub(crate) fn has_railed_dock(object: &Object) -> bool {
    object.get_template().receiving_client_template.as_ref().is_some_and(|template| {
        template.behavior_modules().iter().any(|module|
            module.name.as_str().eq_ignore_ascii_case("RailedTransportDockUpdate"))
    })
}

fn push_opt<T: Serialize>(
    out: &mut Vec<EntityModuleState>,
    tag: &'static str,
    value: &Option<T>,
) -> Result<(), EntityLifecycleCodecError> {
    if let Some(inner) = value {
        out.push(EntityModuleState {
            tag: tag.to_string(),
            payload: encode_payload(inner)?,
        });
    }
    Ok(())
}
#[path = "firing_tracker_persist.rs"]
mod firing_tracker_persist;
pub(crate) use firing_tracker_persist::{FiringTrackerPersist, decode as decode_firing_tracker};

pub(crate) fn collect_module_states(
    object: &Object,
) -> Result<Vec<EntityModuleState>, EntityLifecycleCodecError> {
    let mut out = Vec::new();
    super::entity_lifecycle_weapon_slots::collect(object, &mut out)?;
    if object.turret_ai.turret_enabled || object.turret_runtime.seeded {
        out.push(EntityModuleState {
            tag: TAG_TURRET_RUNTIME.to_owned(),
            payload: super::turret_runtime_persist::encode(object)?,
        });
    }
    if super::alt_turret_persist::present(object) {
        out.push(EntityModuleState {
            tag: TAG_ALT_TURRET.to_owned(),
            payload: super::alt_turret_persist::encode(object)?,
        });
    }
    push_opt(&mut out, TAG_UPGRADE_DIE, &object.upgrade_die)?;
    push_opt(
        &mut out,
        TAG_SPECIAL_POWER_COMPLETION,
        &object.special_power_completion,
    )?;
    push_opt(&mut out, TAG_BATTLE_BUS_BODY, &object.battle_bus_body)?;
    push_opt(&mut out, TAG_CAPTURE_CHANNEL, &object.capture_channel)?;
    push_opt(
        &mut out,
        TAG_HACKER_DISABLE_CHANNEL,
        &object.hacker_disable_channel,
    )?;
    push_opt(&mut out, TAG_TOPPLE, &object.topple_data)?;
    push_opt(
        &mut out,
        TAG_STRUCTURE_TOPPLE,
        &object.structure_topple_data,
    )?;
    push_opt(
        &mut out,
        TAG_STRUCTURE_COLLAPSE,
        &object.structure_collapse_data,
    )?;
    push_opt(&mut out, TAG_KEEP_OBJECT_DIE, &object.keep_object_die)?;
    push_opt(&mut out, TAG_WAVE_GUIDE, &object.wave_guide_data)?;
    push_opt(&mut out, TAG_BONE_FX_DAMAGE, &object.bone_fx_damage)?;
    push_opt(&mut out, TAG_POISONED, &object.poisoned_behavior)?;
    push_opt(&mut out, TAG_DEFECTION, &object.defection_helper)?;
    push_opt(&mut out, TAG_FIRE_WEAPON_POWER, &object.fire_weapon_power)?;
    push_opt(
        &mut out,
        TAG_TRANSITION_DAMAGE_FX,
        &object.transition_damage_fx,
    )?;
    push_opt(&mut out, TAG_FX_LIST_DIE, &object.fx_list_die)?;
    push_opt(&mut out, TAG_CREATE_OBJECT_DIE, &object.create_object_die)?;
    push_opt(&mut out, TAG_LIFETIME, &object.lifetime_update)?;
    push_opt(&mut out, TAG_SLOW_DEATH, &object.slow_death)?;
    push_opt(&mut out, TAG_HEIGHT_DIE, &object.height_die)?;
    push_opt(
        &mut out,
        TAG_FUEL_AIR_GAS_SLOW_DEATH,
        &object.fuel_air_gas_slow_death,
    )?;
    push_opt(
        &mut out,
        TAG_NEUTRON_MISSILE,
        &object.neutron_missile_update,
    )?;
    push_opt(
        &mut out,
        TAG_MISSILE_LAUNCHER_BUILDING,
        &object.missile_launcher_building,
    )?;
    push_opt(
        &mut out,
        TAG_SCUD_STORM_FLIGHT,
        &object.scud_storm_missile_flight,
    )?;
    push_opt(
        &mut out,
        TAG_CARPET_BOMB_TRANSPORT,
        &object.carpet_bomb_transport,
    )?;
    push_opt(
        &mut out,
        TAG_ARTILLERY_BARRAGE_TRANSPORT,
        &object.artillery_barrage_transport,
    )?;
    push_opt(
        &mut out,
        TAG_A10_STRIKE_TRANSPORT,
        &object.a10_strike_transport,
    )?;
    push_opt(
        &mut out,
        TAG_DAISY_CUTTER_TRANSPORT,
        &object.daisy_cutter_transport,
    )?;
    push_opt(
        &mut out,
        TAG_ANTHRAX_BOMB_TRANSPORT,
        &object.anthrax_bomb_transport,
    )?;
    push_opt(
        &mut out,
        TAG_CLUSTER_MINES_TRANSPORT,
        &object.cluster_mines_transport,
    )?;
    push_opt(
        &mut out,
        TAG_EMP_PULSE_TRANSPORT,
        &object.emp_pulse_transport,
    )?;
    push_opt(&mut out, TAG_TENSILE_FORMATION, &object.tensile_formation)?;
    push_opt(&mut out, TAG_FIRE_SPREAD, &object.fire_spread)?;
    push_opt(&mut out, TAG_BASE_REGENERATE, &object.base_regenerate)?;
    push_opt(&mut out, TAG_DEFAULT_AUTO_HEAL, &object.default_auto_heal)?;
    push_opt(&mut out, TAG_ENEMY_NEAR, &object.enemy_near)?;

    push_opt(&mut out, TAG_ANIMATION_STEERING, &object.animation_steering)?;
    push_opt(&mut out, TAG_FLOAT_UPDATE, &object.float_update)?;
    push_opt(&mut out, TAG_PRONE_UPDATE, &object.prone_update)?;
    push_opt(&mut out, TAG_RADIUS_DECAL, &object.radius_decal_update)?;
    push_opt(&mut out, TAG_CHECKPOINT, &object.checkpoint_update)?;
    push_opt(
        &mut out,
        TAG_SPECTRE_GUNSHIP_DEPLOYMENT,
        &object.spectre_gunship_deployment,
    )?;
    push_opt(
        &mut out,
        TAG_SPECTRE_GUNSHIP_UPDATE,
        &object.spectre_gunship_update,
    )?;
    push_opt(
        &mut out,
        TAG_SMART_BOMB_HOMING,
        &object.smart_bomb_target_homing,
    )?;
    push_opt(
        &mut out,
        TAG_HELICOPTER_SLOW_DEATH,
        &object.helicopter_slow_death,
    )?;
    push_opt(&mut out, TAG_JET_SLOW_DEATH, &object.jet_slow_death)?;
    push_opt(&mut out, TAG_MINE, &object.mine_data)?;
    if FiringTrackerPersist::present(object) {
        out.push(EntityModuleState {
            tag: TAG_FIRING_TRACKER.to_owned(),
            payload: firing_tracker_persist::encode(object)?,
        });
    }
    push_opt(&mut out, TAG_ASSAULT_TRANSPORT, &object.assault_transport)?;
    push_opt(&mut out, TAG_DEPLOY_STYLE, &object.deploy_style)?;
    push_opt(&mut out, TAG_SLAVED_UPDATE, &object.slaved_update)?;
    push_opt(
        &mut out,
        TAG_COMMAND_BUTTON_HUNT,
        &object.command_button_hunt,
    )?;
    push_present(
        &mut out,
        TAG_FIRE_WEAPON_WHEN_DEAD,
        FireWeaponWhenDeadResidual::present(object),
        &FireWeaponWhenDeadResidual::from_object(object),
    )?;
    push_present(
        &mut out,
        TAG_CREATE_OBJECT_DIE_TRANSFER,
        CreateObjectDieTransferResidual::present(object),
        &CreateObjectDieTransferResidual::from_object(object),
    )?;
    push_present(
        &mut out,
        TAG_SPECIAL_POWER_COOLDOWNS,
        SpecialPowerCooldownResidual::present(object),
        &SpecialPowerCooldownResidual::from_object(object),
    )?;
    push_present(
        &mut out,
        TAG_AUTHORED_SPECIAL_POWER_TIMERS,
        !object.authored_special_power_timers.is_empty(),
        &object.authored_special_power_timers,
    )?;
    push_present(
        &mut out,
        TAG_WEAPON_LOCK,
        WeaponLockResidual::present(object),
        &WeaponLockResidual::from_object(object),
    )?;
    push_present(
        &mut out,
        TAG_EMOTICON_SURRENDER,
        EmoticonSurrenderResidual::present(object),
        &EmoticonSurrenderResidual::from_object(object),
    )?;
    push_present(
        &mut out,
        TAG_PROJECTILE_FLIGHT_V2,
        ProjectileFlightResiduals::present(object),
        &ProjectileFlightResiduals::from_object(object),
    )?;
    push_opt(
        &mut out,
        TAG_PARACHUTE_ATTACHMENTS,
        &object.parachute_attachments,
    )?;
    Ok(out)
}

fn push_present<T: Serialize>(
    out: &mut Vec<EntityModuleState>,
    tag: &'static str,
    present: bool,
    value: &T,
) -> Result<(), EntityLifecycleCodecError> {
    if present {
        out.push(EntityModuleState {
            tag: tag.to_string(),
            payload: encode_payload(value)?,
        });
    }
    Ok(())
}
