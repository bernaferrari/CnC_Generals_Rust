//! Immutable PhysicsBehavior content shared by projectile admission and native modules.

use crate::time::LOGIC_FRAME_TIMESTEP;
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::global_data;
use game_engine::common::ini::{INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};

/// Reads the active global gravity value used as the default for PhysicsBehavior INI parsing.
pub fn physics_ini_gravity() -> f32 {
    global_data::read_safe()
        .map(|data| data.physics.gravity)
        .unwrap_or(-1.0)
}

/// Authored module data wrapper for `PhysicsBehaviorDefinition`.
#[derive(Clone, Debug)]
pub struct PhysicsBehaviorModuleData {
    pub module_tag_name_key: NameKeyType,
    pub definition: PhysicsBehaviorDefinition,
}

impl Default for PhysicsBehaviorModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            definition: PhysicsBehaviorDefinition::with_gravity(physics_ini_gravity()),
        }
    }
}

impl ModuleData for PhysicsBehaviorModuleData {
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

impl PhysicsBehaviorModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields_intercept(
            &mut self.definition,
            &[],
            |_, definition, field, tokens| {
                definition.parse_ini_tokens(field, tokens, physics_ini_gravity)
            },
        )
    }
}

const DEFAULT_MASS: f32 = 1.0;
const DEFAULT_SHOCK_YAW: f32 = 0.05;
const DEFAULT_SHOCK_PITCH: f32 = 0.025;
const DEFAULT_SHOCK_ROLL: f32 = 0.025;
const DEFAULT_FORWARD_FRICTION: f32 = 0.15;
pub const DEFAULT_LATERAL_FRICTION: f32 = 0.15;
const DEFAULT_Z_FRICTION: f32 = 0.8;
const DEFAULT_AERO_FRICTION: f32 = 0.0;

#[derive(Clone, Debug)]
pub struct PhysicsBehaviorDefinition {
    pub mass: f32,
    pub shock_resistance: f32,
    pub shock_max_yaw: f32,
    pub shock_max_pitch: f32,
    pub shock_max_roll: f32,
    pub forward_friction: f32,
    pub lateral_friction: f32,
    pub z_friction: f32,
    pub aerodynamic_friction: f32,
    pub center_of_mass_offset: f32,
    pub kill_when_resting_on_ground: bool,
    pub allow_bouncing: bool,
    pub allow_collide_force: bool,
    pub min_fall_speed_for_damage: f32,
    pub fall_height_damage_factor: f32,
    pub pitch_roll_yaw_factor: f32,
    pub vehicle_crashes_into_building_weapon_template: AsciiString,
    pub vehicle_crashes_into_non_building_weapon_template: AsciiString,
}

impl PhysicsBehaviorDefinition {
    /// C++ PhysicsBehaviorModuleData defaults with the owning content's gravity.
    /// Constructing definitions through this path never observes ambient state.
    pub fn with_gravity(gravity: f32) -> Self {
        Self {
            mass: DEFAULT_MASS,
            shock_resistance: 0.0,
            shock_max_yaw: DEFAULT_SHOCK_YAW,
            shock_max_pitch: DEFAULT_SHOCK_PITCH,
            shock_max_roll: DEFAULT_SHOCK_ROLL,
            forward_friction: DEFAULT_FORWARD_FRICTION,
            lateral_friction: DEFAULT_LATERAL_FRICTION,
            z_friction: DEFAULT_Z_FRICTION,
            aerodynamic_friction: DEFAULT_AERO_FRICTION,
            center_of_mass_offset: 0.0,
            kill_when_resting_on_ground: false,
            allow_bouncing: false,
            allow_collide_force: true,
            min_fall_speed_for_damage: fall_height_to_speed(40.0, gravity),
            fall_height_damage_factor: 1.0,
            pitch_roll_yaw_factor: 2.0,
            vehicle_crashes_into_building_weapon_template: AsciiString::from(
                "VehicleCrashesIntoBuildingWeapon",
            ),
            vehicle_crashes_into_non_building_weapon_template: AsciiString::from(
                "VehicleCrashesIntoNonBuildingWeapon",
            ),
        }
    }

    /// Apply a PhysicsBehavior property if recognized. The module readers use
    /// the boolean to continue through derived INI fields in the same block.
    pub fn parse_ini_tokens(
        &mut self,
        field: &str,
        tokens: &[&str],
        gravity: impl FnOnce() -> f32,
    ) -> Result<bool, INIError> {
        if field.eq_ignore_ascii_case("MinFallHeightForDamage") {
            let height = INI::parse_real(required_value(tokens)?)?;
            self.min_fall_speed_for_damage = fall_height_to_speed(height, gravity());
            return Ok(true);
        }
        let Some(entry) = PHYSICS_BEHAVIOR_FIELDS
            .iter()
            .find(|entry| entry.token.eq_ignore_ascii_case(field))
        else {
            return Ok(false);
        };
        (entry.parse)(self, tokens)?;
        Ok(true)
    }

    /// Parse one authored field using the owning content's gravity.
    /// Reject unrecognized or non-finite values without changing the definition.
    pub fn apply_ini_field_with_gravity(
        &mut self,
        field: &str,
        value: &str,
        gravity: f32,
    ) -> Result<(), INIError> {
        if !gravity.is_finite() {
            return Err(INIError::InvalidData);
        }
        let tokens: Vec<_> = value.split_whitespace().collect();
        let mut candidate = self.clone();
        if !candidate.parse_ini_tokens(field, &tokens, || gravity)? {
            return Err(INIError::InvalidData);
        }
        let scalars = [
            candidate.mass,
            candidate.shock_resistance,
            candidate.shock_max_yaw,
            candidate.shock_max_pitch,
            candidate.shock_max_roll,
            candidate.forward_friction,
            candidate.lateral_friction,
            candidate.z_friction,
            candidate.aerodynamic_friction,
            candidate.center_of_mass_offset,
            candidate.min_fall_speed_for_damage,
            candidate.fall_height_damage_factor,
            candidate.pitch_roll_yaw_factor,
        ];
        if scalars.iter().any(|value| !value.is_finite()) {
            return Err(INIError::InvalidData);
        }
        *self = candidate;
        Ok(())
    }
}

fn fall_height_to_speed(height: f32, gravity: f32) -> f32 {
    (2.0 * gravity * height).abs().sqrt()
}

struct PhysicsField {
    token: &'static str,
    parse: fn(&mut PhysicsBehaviorDefinition, &[&str]) -> Result<(), INIError>,
}

fn parse_friction_per_sec(target: &mut f32, tokens: &[&str]) -> Result<(), INIError> {
    let fric_per_sec = INI::parse_real(required_value(tokens)?)?;
    *target = fric_per_sec * LOGIC_FRAME_TIMESTEP;
    Ok(())
}

fn parse_real_field(target: &mut f32, tokens: &[&str]) -> Result<(), INIError> {
    *target = INI::parse_real(required_value(tokens)?)?;
    Ok(())
}

fn parse_positive_non_zero_real(target: &mut f32, tokens: &[&str]) -> Result<(), INIError> {
    let value = INI::parse_real(required_value(tokens)?)?;
    if value <= 0.0 {
        return Err(INIError::InvalidData);
    }
    *target = value;
    Ok(())
}

fn parse_bool_field(target: &mut bool, tokens: &[&str]) -> Result<(), INIError> {
    *target = INI::parse_bool(required_value(tokens)?)?;
    Ok(())
}

fn parse_weapon_template_name(target: &mut AsciiString, tokens: &[&str]) -> Result<(), INIError> {
    *target = AsciiString::from(required_value(tokens)?);
    Ok(())
}

fn required_value<'a>(tokens: &'a [&'a str]) -> Result<&'a str, INIError> {
    tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)
}

const PHYSICS_BEHAVIOR_FIELDS: &[PhysicsField] = &[
    PhysicsField {
        token: "Mass",
        parse: |data, tokens| parse_positive_non_zero_real(&mut data.mass, tokens),
    },
    PhysicsField {
        token: "ShockResistance",
        parse: |data, tokens| parse_positive_non_zero_real(&mut data.shock_resistance, tokens),
    },
    PhysicsField {
        token: "ShockMaxYaw",
        parse: |data, tokens| parse_positive_non_zero_real(&mut data.shock_max_yaw, tokens),
    },
    PhysicsField {
        token: "ShockMaxPitch",
        parse: |data, tokens| parse_positive_non_zero_real(&mut data.shock_max_pitch, tokens),
    },
    PhysicsField {
        token: "ShockMaxRoll",
        parse: |data, tokens| parse_positive_non_zero_real(&mut data.shock_max_roll, tokens),
    },
    PhysicsField {
        token: "ForwardFriction",
        parse: |data, tokens| parse_friction_per_sec(&mut data.forward_friction, tokens),
    },
    PhysicsField {
        token: "LateralFriction",
        parse: |data, tokens| parse_friction_per_sec(&mut data.lateral_friction, tokens),
    },
    PhysicsField {
        token: "ZFriction",
        parse: |data, tokens| parse_friction_per_sec(&mut data.z_friction, tokens),
    },
    PhysicsField {
        token: "AerodynamicFriction",
        parse: |data, tokens| parse_friction_per_sec(&mut data.aerodynamic_friction, tokens),
    },
    PhysicsField {
        token: "CenterOfMassOffset",
        parse: |data, tokens| parse_real_field(&mut data.center_of_mass_offset, tokens),
    },
    PhysicsField {
        token: "AllowBouncing",
        parse: |data, tokens| parse_bool_field(&mut data.allow_bouncing, tokens),
    },
    PhysicsField {
        token: "AllowCollideForce",
        parse: |data, tokens| parse_bool_field(&mut data.allow_collide_force, tokens),
    },
    PhysicsField {
        token: "KillWhenRestingOnGround",
        parse: |data, tokens| parse_bool_field(&mut data.kill_when_resting_on_ground, tokens),
    },
    PhysicsField {
        token: "FallHeightDamageFactor",
        parse: |data, tokens| parse_real_field(&mut data.fall_height_damage_factor, tokens),
    },
    PhysicsField {
        token: "PitchRollYawFactor",
        parse: |data, tokens| parse_real_field(&mut data.pitch_roll_yaw_factor, tokens),
    },
    PhysicsField {
        token: "VehicleCrashesIntoBuildingWeaponTemplate",
        parse: |data, tokens| {
            parse_weapon_template_name(
                &mut data.vehicle_crashes_into_building_weapon_template,
                tokens,
            )
        },
    },
    PhysicsField {
        token: "VehicleCrashesIntoNonBuildingWeaponTemplate",
        parse: |data, tokens| {
            parse_weapon_template_name(
                &mut data.vehicle_crashes_into_non_building_weapon_template,
                tokens,
            )
        },
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supplied_gravity_defaults_preserve_cpp_values() {
        for gravity in [-1.0, -3.5, 0.0, 2.0] {
            let data = PhysicsBehaviorDefinition::with_gravity(gravity);
            assert_eq!(
                data.min_fall_speed_for_damage,
                (2.0 * gravity * 40.0).abs().sqrt()
            );
            assert_eq!(data.mass, DEFAULT_MASS);
            assert_eq!(data.pitch_roll_yaw_factor, 2.0);
            assert!(data.allow_collide_force);
            assert!(!data.allow_bouncing);
            assert!(!data.kill_when_resting_on_ground);
        }
    }

    #[test]
    fn supplied_gravity_fields_reuse_cpp_friction_and_height_parsers() {
        let mut data = PhysicsBehaviorDefinition::with_gravity(-2.0);
        for height in ["80", "-80"] {
            data.apply_ini_field_with_gravity("minfallheightfordamage", height, -3.0)
                .unwrap();
            assert_eq!(data.min_fall_speed_for_damage, (480.0_f32).sqrt());
        }
        data.apply_ini_field_with_gravity("ForwardFriction", "6", -3.0)
            .unwrap();
        assert_eq!(data.forward_friction, 6.0 * LOGIC_FRAME_TIMESTEP);
        data.apply_ini_field_with_gravity("Mass", "5", -3.0)
            .unwrap();
        assert_eq!(data.mass, 5.0);
        let gravity_reads = std::cell::Cell::new(0);
        let gravity = || {
            gravity_reads.set(gravity_reads.get() + 1);
            -3.0
        };
        assert!(
            data.parse_ini_tokens("ForwardFriction", &["6"], gravity)
                .unwrap()
        );
        assert_eq!(gravity_reads.get(), 0);
        assert!(
            data.parse_ini_tokens("MinFallHeightForDamage", &["80"], gravity)
                .unwrap()
        );
        assert_eq!(gravity_reads.get(), 1);
    }

    #[test]
    fn rejected_owned_fields_leave_definition_intact() {
        let mut data = PhysicsBehaviorDefinition::with_gravity(-2.0);
        let mass = data.mass;
        let speed = data.min_fall_speed_for_damage;
        for (field, value, gravity) in [
            ("Mass", "0", -2.0),
            ("Unknown", "1", -2.0),
            ("Mass", "NaN", -2.0),
            ("MinFallHeightForDamage", "inf", -2.0),
            ("Mass", "5", f32::NAN),
        ] {
            assert!(
                data.apply_ini_field_with_gravity(field, value, gravity)
                    .is_err()
            );
            assert_eq!(data.mass, mass);
            assert_eq!(data.min_fall_speed_for_damage, speed);
        }
    }
}
