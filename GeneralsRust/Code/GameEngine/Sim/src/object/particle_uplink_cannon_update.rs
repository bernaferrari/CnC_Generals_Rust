//! Authored module data for `ParticleUplinkCannonUpdate`.

use crate::damage::{DamageType, DeathType};
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use generals_game_domain::primitives::{Real, UnsignedInt};

/// Authored INI parameters for `ParticleUplinkCannonUpdate`.
#[derive(Clone, Debug)]
pub struct ParticleUplinkCannonUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub special_power_template: Option<String>,
    pub begin_charge_frames: UnsignedInt,
    pub raise_antenna_frames: UnsignedInt,
    pub ready_delay_frames: UnsignedInt,
    pub width_grow_frames: UnsignedInt,
    pub beam_travel_frames: UnsignedInt,
    pub total_firing_frames: UnsignedInt,
    pub frames_between_launch_fx_refresh: UnsignedInt,

    pub outer_effect_base_bone_name: AsciiString,
    pub outer_effect_num_bones: UnsignedInt,
    pub outer_nodes_light_flare_particle_system_name: AsciiString,
    pub outer_nodes_medium_flare_particle_system_name: AsciiString,
    pub outer_nodes_intense_flare_particle_system_name: AsciiString,

    pub connector_bone_name: AsciiString,
    pub connector_medium_laser_name: AsciiString,
    pub connector_intense_laser_name: AsciiString,
    pub connector_medium_flare_particle_system_name: AsciiString,
    pub connector_intense_flare_particle_system_name: AsciiString,

    pub laser_base_light_flare_particle_system_name: AsciiString,
    pub laser_base_medium_flare_particle_system_name: AsciiString,
    pub laser_base_intense_flare_particle_system_name: AsciiString,

    pub fire_bone_name: AsciiString,
    pub particle_beam_laser_name: AsciiString,

    // FX list names resolved at runtime against TheFXListStore.
    // Unresolved names are skipped without synthetic placeholder creation.
    pub ground_hit_fx_name: AsciiString,
    pub beam_launch_fx_name: AsciiString,

    pub swath_of_death_distance: Real,
    pub swath_of_death_amplitude: Real,
    pub total_scorch_marks: UnsignedInt,
    pub scorch_mark_scalar: Real,

    pub total_damage_pulses: UnsignedInt,
    pub damage_per_second: Real,
    pub damage_type: DamageType,
    pub death_type: DeathType,
    pub damage_radius_scalar: Real,
    pub reveal_range: Real,

    pub powerup_sound_name: AsciiString,
    pub unpack_to_ready_sound_name: AsciiString,
    pub firing_to_idle_sound_name: AsciiString,
    pub annihilation_sound_name: AsciiString,
    pub damage_pulse_remnant_object_name: AsciiString,

    pub manual_driving_speed: Real,
    pub manual_fast_driving_speed: Real,
    pub double_click_to_fast_drive_delay: UnsignedInt,
}

impl Default for ParticleUplinkCannonUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            special_power_template: None,
            begin_charge_frames: 0,
            raise_antenna_frames: 0,
            ready_delay_frames: 0,
            width_grow_frames: 0,
            beam_travel_frames: 0,
            total_firing_frames: 0,
            frames_between_launch_fx_refresh: 30,
            outer_effect_base_bone_name: AsciiString::new(),
            outer_effect_num_bones: 0,
            outer_nodes_light_flare_particle_system_name: AsciiString::new(),
            outer_nodes_medium_flare_particle_system_name: AsciiString::new(),
            outer_nodes_intense_flare_particle_system_name: AsciiString::new(),
            connector_bone_name: AsciiString::new(),
            connector_medium_laser_name: AsciiString::new(),
            connector_intense_laser_name: AsciiString::new(),
            connector_medium_flare_particle_system_name: AsciiString::new(),
            connector_intense_flare_particle_system_name: AsciiString::new(),
            laser_base_light_flare_particle_system_name: AsciiString::new(),
            laser_base_medium_flare_particle_system_name: AsciiString::new(),
            laser_base_intense_flare_particle_system_name: AsciiString::new(),
            fire_bone_name: AsciiString::new(),
            particle_beam_laser_name: AsciiString::new(),
            ground_hit_fx_name: AsciiString::new(),
            beam_launch_fx_name: AsciiString::new(),
            swath_of_death_distance: 0.0,
            swath_of_death_amplitude: 0.0,
            total_scorch_marks: 0,
            scorch_mark_scalar: 1.0,
            total_damage_pulses: 0,
            damage_per_second: 0.0,
            damage_type: DamageType::Laser,
            death_type: DeathType::Lasered,
            damage_radius_scalar: 1.0,
            reveal_range: 0.0,
            powerup_sound_name: AsciiString::new(),
            unpack_to_ready_sound_name: AsciiString::new(),
            firing_to_idle_sound_name: AsciiString::new(),
            annihilation_sound_name: AsciiString::new(),
            damage_pulse_remnant_object_name: AsciiString::new(),
            manual_driving_speed: 0.0,
            manual_fast_driving_speed: 0.0,
            double_click_to_fast_drive_delay: 500,
        }
    }
}

impl ModuleData for ParticleUplinkCannonUpdateModuleData {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl ParticleUplinkCannonUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, PARTICLE_UPLINK_CANNON_UPDATE_FIELDS)
    }
}

fn required_value<'a>(tokens: &'a [&str]) -> Result<&'a str, INIError> {
    tokens.first().copied().ok_or(INIError::InvalidData)
}

fn parse_ascii_string(tokens: &[&str]) -> Result<AsciiString, INIError> {
    Ok(AsciiString::from(required_value(tokens)?))
}

fn parse_duration_frames(tokens: &[&str]) -> Result<UnsignedInt, INIError> {
    let value = tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)?;
    INI::parse_duration_unsigned_int(value)
}

fn parse_real_value(tokens: &[&str]) -> Result<Real, INIError> {
    INI::parse_real(required_value(tokens)?)
}

fn parse_unsigned_value(tokens: &[&str]) -> Result<UnsignedInt, INIError> {
    INI::parse_unsigned_int(required_value(tokens)?)
}

fn parse_special_power_template_field(
    ini: &mut INI,
    data: &mut ParticleUplinkCannonUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = required_value(tokens)?;
    if let Some(definitions) = ini.receiving_special_power_definitions() {
        data.special_power_template = definitions
            .find_template(value)
            .map(|definition| definition.name.clone());
        return Ok(());
    }
    if value.eq_ignore_ascii_case("none") {
        data.special_power_template = None;
    } else {
        data.special_power_template = Some(value.to_string());
    }
    Ok(())
}

fn parse_damage_type_field(
    _ini: &mut INI,
    data: &mut ParticleUplinkCannonUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.damage_type = parse_damage_type_token(required_value(tokens)?)?;
    Ok(())
}

fn parse_damage_type_token(token: &str) -> Result<DamageType, INIError> {
    match token.to_ascii_uppercase().as_str() {
        "EXPLOSION" => Ok(DamageType::Explosion),
        "CRUSH" => Ok(DamageType::Crush),
        "ARMOR_PIERCING" => Ok(DamageType::ArmorPiercing),
        "SMALL_ARMS" => Ok(DamageType::SmallArms),
        "GATTLING" => Ok(DamageType::Gattling),
        "RADIATION" => Ok(DamageType::Radiation),
        "FLAME" => Ok(DamageType::Flame),
        "LASER" => Ok(DamageType::Laser),
        "SNIPER" => Ok(DamageType::Sniper),
        "POISON" => Ok(DamageType::Poison),
        "HEALING" => Ok(DamageType::Healing),
        "UNRESISTABLE" => Ok(DamageType::Unresistable),
        "WATER" => Ok(DamageType::Water),
        "DEPLOY" => Ok(DamageType::Deploy),
        "SURRENDER" => Ok(DamageType::Surrender),
        "HACK" => Ok(DamageType::Hack),
        "KILL_PILOT" => Ok(DamageType::KillPilot),
        "PENALTY" => Ok(DamageType::Penalty),
        "FALLING" => Ok(DamageType::Falling),
        "MELEE" => Ok(DamageType::Melee),
        "DISARM" => Ok(DamageType::Disarm),
        "HAZARD_CLEANUP" => Ok(DamageType::HazardCleanup),
        "PARTICLE_BEAM" => Ok(DamageType::ParticleBeam),
        "TOPPLING" => Ok(DamageType::Toppling),
        "INFANTRY_MISSILE" => Ok(DamageType::InfantryMissile),
        "AURORA_BOMB" => Ok(DamageType::AuroraBomb),
        "LAND_MINE" => Ok(DamageType::LandMine),
        "JET_MISSILES" => Ok(DamageType::JetMissiles),
        "STEALTHJET_MISSILES" => Ok(DamageType::StealthJetMissiles),
        "MOLOTOV_COCKTAIL" => Ok(DamageType::MolotovCocktail),
        "COMANCHE_VULCAN" => Ok(DamageType::ComancheVulcan),
        "SUBDUAL_MISSILE" => Ok(DamageType::SubdualMissile),
        "SUBDUAL_VEHICLE" => Ok(DamageType::SubdualVehicle),
        "SUBDUAL_BUILDING" => Ok(DamageType::SubdualBuilding),
        "SUBDUAL_UNRESISTABLE" => Ok(DamageType::SubdualUnresistable),
        "MICROWAVE" => Ok(DamageType::Microwave),
        "KILL_GARRISONED" => Ok(DamageType::KillGarrisoned),
        "STATUS" => Ok(DamageType::Status),
        _ => Err(INIError::InvalidData),
    }
}

fn parse_death_type_token(token: &str) -> Result<DeathType, INIError> {
    match token.to_ascii_uppercase().as_str() {
        "NORMAL" => Ok(DeathType::Normal),
        "NONE" => Ok(DeathType::None),
        "CRUSHED" => Ok(DeathType::Crushed),
        "BURNED" => Ok(DeathType::Burned),
        "EXPLODED" => Ok(DeathType::Exploded),
        "POISONED" => Ok(DeathType::Poisoned),
        "TOPPLED" => Ok(DeathType::Toppled),
        "FLOODED" => Ok(DeathType::Flooded),
        "SUICIDED" => Ok(DeathType::Suicided),
        "LASERED" => Ok(DeathType::Lasered),
        "DETONATED" => Ok(DeathType::Detonated),
        "SPLATTED" => Ok(DeathType::Splatted),
        "POISONED_BETA" => Ok(DeathType::PoisonedBeta),
        "EXTRA_2" | "EXTRA2" => Ok(DeathType::Extra2),
        "EXTRA_3" | "EXTRA3" => Ok(DeathType::Extra3),
        "EXTRA_4" | "EXTRA4" => Ok(DeathType::Extra4),
        "EXTRA_5" | "EXTRA5" => Ok(DeathType::Extra5),
        "EXTRA_6" | "EXTRA6" => Ok(DeathType::Extra6),
        "EXTRA_7" | "EXTRA7" => Ok(DeathType::Extra7),
        "EXTRA_8" | "EXTRA8" => Ok(DeathType::Extra8),
        "POISONED_GAMMA" => Ok(DeathType::PoisonedGamma),
        _ => Err(INIError::InvalidData),
    }
}

fn parse_death_type_field(
    _ini: &mut INI,
    data: &mut ParticleUplinkCannonUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.death_type = parse_death_type_token(required_value(tokens)?)?;
    Ok(())
}

pub const PARTICLE_UPLINK_CANNON_UPDATE_FIELDS: &[FieldParse<ParticleUplinkCannonUpdateModuleData>] = &[
    FieldParse {
        token: "SpecialPowerTemplate",
        parse: parse_special_power_template_field,
    },
    FieldParse {
        token: "BeginChargeTime",
        parse: |_, data, tokens| {
            data.begin_charge_frames = parse_duration_frames(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "RaiseAntennaTime",
        parse: |_, data, tokens| {
            data.raise_antenna_frames = parse_duration_frames(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "ReadyDelayTime",
        parse: |_, data, tokens| {
            data.ready_delay_frames = parse_duration_frames(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "WidthGrowTime",
        parse: |_, data, tokens| {
            data.width_grow_frames = parse_duration_frames(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "BeamTravelTime",
        parse: |_, data, tokens| {
            data.beam_travel_frames = parse_duration_frames(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "TotalFiringTime",
        parse: |_, data, tokens| {
            data.total_firing_frames = parse_duration_frames(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "RevealRange",
        parse: |_, data, tokens| {
            data.reveal_range = parse_real_value(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "OuterEffectBoneName",
        parse: |_, data, tokens| {
            data.outer_effect_base_bone_name = parse_ascii_string(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "OuterEffectNumBones",
        parse: |_, data, tokens| {
            data.outer_effect_num_bones = parse_unsigned_value(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "OuterNodesLightFlareParticleSystem",
        parse: |_, data, tokens| {
            data.outer_nodes_light_flare_particle_system_name = parse_ascii_string(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "OuterNodesMediumFlareParticleSystem",
        parse: |_, data, tokens| {
            data.outer_nodes_medium_flare_particle_system_name = parse_ascii_string(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "OuterNodesIntenseFlareParticleSystem",
        parse: |_, data, tokens| {
            data.outer_nodes_intense_flare_particle_system_name = parse_ascii_string(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "ConnectorBoneName",
        parse: |_, data, tokens| {
            data.connector_bone_name = parse_ascii_string(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "ConnectorMediumLaserName",
        parse: |_, data, tokens| {
            data.connector_medium_laser_name = parse_ascii_string(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "ConnectorIntenseLaserName",
        parse: |_, data, tokens| {
            data.connector_intense_laser_name = parse_ascii_string(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "ConnectorMediumFlare",
        parse: |_, data, tokens| {
            data.connector_medium_flare_particle_system_name = parse_ascii_string(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "ConnectorIntenseFlare",
        parse: |_, data, tokens| {
            data.connector_intense_flare_particle_system_name = parse_ascii_string(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "FireBoneName",
        parse: |_, data, tokens| {
            data.fire_bone_name = parse_ascii_string(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "LaserBaseLightFlareParticleSystemName",
        parse: |_, data, tokens| {
            data.laser_base_light_flare_particle_system_name = parse_ascii_string(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "LaserBaseMediumFlareParticleSystemName",
        parse: |_, data, tokens| {
            data.laser_base_medium_flare_particle_system_name = parse_ascii_string(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "LaserBaseIntenseFlareParticleSystemName",
        parse: |_, data, tokens| {
            data.laser_base_intense_flare_particle_system_name = parse_ascii_string(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "ParticleBeamLaserName",
        parse: |_, data, tokens| {
            data.particle_beam_laser_name = parse_ascii_string(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "SwathOfDeathDistance",
        parse: |_, data, tokens| {
            data.swath_of_death_distance = parse_real_value(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "SwathOfDeathAmplitude",
        parse: |_, data, tokens| {
            data.swath_of_death_amplitude = parse_real_value(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "TotalScorchMarks",
        parse: |_, data, tokens| {
            data.total_scorch_marks = parse_unsigned_value(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "ScorchMarkScalar",
        parse: |_, data, tokens| {
            data.scorch_mark_scalar = parse_real_value(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "BeamLaunchFX",
        parse: |_, data, tokens| {
            data.beam_launch_fx_name = parse_ascii_string(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "DelayBetweenLaunchFX",
        parse: |_, data, tokens| {
            data.frames_between_launch_fx_refresh = parse_duration_frames(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "GroundHitFX",
        parse: |_, data, tokens| {
            data.ground_hit_fx_name = parse_ascii_string(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "DamagePerSecond",
        parse: |_, data, tokens| {
            data.damage_per_second = parse_real_value(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "TotalDamagePulses",
        parse: |_, data, tokens| {
            data.total_damage_pulses = parse_unsigned_value(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "DamageType",
        parse: parse_damage_type_field,
    },
    FieldParse {
        token: "DeathType",
        parse: parse_death_type_field,
    },
    FieldParse {
        token: "DamageRadiusScalar",
        parse: |_, data, tokens| {
            data.damage_radius_scalar = parse_real_value(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "PoweringUpSoundLoop",
        parse: |_, data, tokens| {
            data.powerup_sound_name = parse_ascii_string(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "UnpackToIdleSoundLoop",
        parse: |_, data, tokens| {
            data.unpack_to_ready_sound_name = parse_ascii_string(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "FiringToPackSoundLoop",
        parse: |_, data, tokens| {
            data.firing_to_idle_sound_name = parse_ascii_string(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "GroundAnnihilationSoundLoop",
        parse: |_, data, tokens| {
            data.annihilation_sound_name = parse_ascii_string(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "DamagePulseRemnantObjectName",
        parse: |_, data, tokens| {
            data.damage_pulse_remnant_object_name = parse_ascii_string(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "ManualDrivingSpeed",
        parse: |_, data, tokens| {
            data.manual_driving_speed = parse_real_value(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "ManualFastDrivingSpeed",
        parse: |_, data, tokens| {
            data.manual_fast_driving_speed = parse_real_value(tokens)?;
            Ok(())
        },
    },
    FieldParse {
        token: "DoubleClickToFastDriveDelay",
        parse: |_, data, tokens| {
            data.double_click_to_fast_drive_delay = parse_duration_frames(tokens)?;
            Ok(())
        },
    },
];
