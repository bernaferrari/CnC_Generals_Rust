//! Authored module data for `SpectreGunshipDeploymentUpdate`.

use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::rts::get_science_store;
use game_engine::common::rts::science::{SCIENCE_INVALID, ScienceType};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use game_engine::common::thing::radius_decal_data::RadiusDecalTemplate;
use generals_game_domain::primitives::{Real, UnsignedInt};
use std::any::Any;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GunshipCreateLocType {
    CreateAtEdgeNearSource,
    CreateAtEdgeFarthestFromSource,
    CreateAtEdgeNearTarget,
    CreateAtEdgeFarthestFromTarget,
}

#[derive(Clone, Debug)]
pub struct SpectreGunshipDeploymentUpdateModuleData {
    pub module_tag_name_key: NameKeyType,
    pub special_power_template: Option<AsciiString>,
    pub extra_required_science: ScienceType,
    pub howitzer_weapon_template: Option<String>,
    pub gunship_template_name: AsciiString,
    pub gattling_template_name: AsciiString,
    pub attack_area_decal_template: RadiusDecalTemplate,
    pub targeting_reticle_decal_template: RadiusDecalTemplate,
    pub orbit_frames: UnsignedInt,
    pub attack_area_radius: Real,
    pub targeting_reticle_radius: Real,
    pub gunship_orbit_radius: Real,
    pub create_loc: GunshipCreateLocType,
    pub gattling_strafe_fx_particle_system: AsciiString,
}

impl Default for SpectreGunshipDeploymentUpdateModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            special_power_template: None,
            extra_required_science: SCIENCE_INVALID,
            howitzer_weapon_template: None,
            gunship_template_name: AsciiString::new(),
            gattling_template_name: AsciiString::new(),
            attack_area_decal_template: RadiusDecalTemplate::default(),
            targeting_reticle_decal_template: RadiusDecalTemplate::default(),
            orbit_frames: 0,
            attack_area_radius: 200.0,
            targeting_reticle_radius: 0.0,
            gunship_orbit_radius: 0.0,
            create_loc: GunshipCreateLocType::CreateAtEdgeFarthestFromTarget,
            gattling_strafe_fx_particle_system: AsciiString::new(),
        }
    }
}

impl ModuleData for SpectreGunshipDeploymentUpdateModuleData {
    fn as_any(&self) -> &dyn Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.module_tag_name_key = key;
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.module_tag_name_key
    }
}

impl SpectreGunshipDeploymentUpdateModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, SPECTRE_GUNSHIP_DEPLOYMENT_FIELDS)
    }
}

#[inline]
fn required_value<'a>(tokens: &'a [&'a str]) -> Result<&'a str, INIError> {
    tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)
}

fn parse_ascii_string_field(
    _ini: &mut INI,
    target: &mut AsciiString,
    tokens: &[&str],
) -> Result<(), INIError> {
    *target = AsciiString::from(required_value(tokens)?);
    Ok(())
}

fn parse_special_power_template(
    ini: &mut INI,
    data: &mut SpectreGunshipDeploymentUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let value = required_value(tokens)?;
    if let Some(definitions) = ini.receiving_special_power_definitions() {
        data.special_power_template = definitions
            .find_template(value)
            .map(|definition| AsciiString::from(definition.name.as_str()));
        return Ok(());
    }
    data.special_power_template = Some(AsciiString::from(value));
    Ok(())
}

fn parse_attack_area_radius(
    _ini: &mut INI,
    data: &mut SpectreGunshipDeploymentUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.attack_area_radius = INI::parse_real(required_value(tokens)?)?;
    Ok(())
}

fn parse_required_science(
    _ini: &mut INI,
    data: &mut SpectreGunshipDeploymentUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    let science = get_science_store()
        .map(|store| store.get_science_from_internal_name(token))
        .unwrap_or(SCIENCE_INVALID);
    data.extra_required_science = science;
    Ok(())
}

fn parse_create_location(
    _ini: &mut INI,
    data: &mut SpectreGunshipDeploymentUpdateModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let idx = INI::parse_index_list(required_value(tokens)?.trim(), GUNSHIP_CREATE_LOC_NAMES)?;
    data.create_loc = *GUNSHIP_CREATE_LOC_TYPES
        .get(idx)
        .ok_or(INIError::InvalidData)?;
    Ok(())
}

pub const GUNSHIP_CREATE_LOC_NAMES: &[&str] = &[
    "CREATE_AT_EDGE_NEAR_SOURCE",
    "CREATE_AT_EDGE_FARTHEST_FROM_SOURCE",
    "CREATE_AT_EDGE_NEAR_TARGET",
    "CREATE_AT_EDGE_FARTHEST_FROM_TARGET",
];

pub const GUNSHIP_CREATE_LOC_TYPES: &[GunshipCreateLocType] = &[
    GunshipCreateLocType::CreateAtEdgeNearSource,
    GunshipCreateLocType::CreateAtEdgeFarthestFromSource,
    GunshipCreateLocType::CreateAtEdgeNearTarget,
    GunshipCreateLocType::CreateAtEdgeFarthestFromTarget,
];

const SPECTRE_GUNSHIP_DEPLOYMENT_FIELDS: &[FieldParse<SpectreGunshipDeploymentUpdateModuleData>] =
    &[
        FieldParse {
            token: "GunshipTemplateName",
            parse: |ini, data, tokens| {
                parse_ascii_string_field(ini, &mut data.gunship_template_name, tokens)
            },
        },
        FieldParse {
            token: "RequiredScience",
            parse: parse_required_science,
        },
        FieldParse {
            token: "SpecialPowerTemplate",
            parse: parse_special_power_template,
        },
        FieldParse {
            token: "AttackAreaRadius",
            parse: parse_attack_area_radius,
        },
        FieldParse {
            token: "CreateLocation",
            parse: parse_create_location,
        },
    ];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spectre_deployment_fields_use_cpp_ini_token_handling() {
        let mut data = SpectreGunshipDeploymentUpdateModuleData::default();
        let mut ini = INI::new();

        parse_ascii_string_field(
            &mut ini,
            &mut data.gunship_template_name,
            &["=", "AmericaJetSpectreGunship"],
        )
        .expect("gunship template");
        parse_attack_area_radius(&mut ini, &mut data, &["=", "333.5f"]).expect("attack radius");
        parse_create_location(&mut ini, &mut data, &["=", "CREATE_AT_EDGE_NEAR_SOURCE"])
            .expect("create location");

        assert_eq!(
            data.gunship_template_name.as_str(),
            "AmericaJetSpectreGunship"
        );
        assert!((data.attack_area_radius - 333.5).abs() < f32::EPSILON);
        assert_eq!(
            data.create_loc,
            GunshipCreateLocType::CreateAtEdgeNearSource
        );
    }

    #[test]
    fn spectre_deployment_rejects_missing_values_and_invalid_create_location_like_cpp() {
        let mut data = SpectreGunshipDeploymentUpdateModuleData::default();
        let mut ini = INI::new();

        let err =
            parse_create_location(&mut ini, &mut data, &["NOT_A_LOCATION"]).expect_err("bad loc");
        assert!(matches!(err, INIError::InvalidData));
        assert_eq!(
            data.create_loc,
            GunshipCreateLocType::CreateAtEdgeFarthestFromTarget
        );

        let err = parse_attack_area_radius(&mut ini, &mut data, &["="]).expect_err("missing real");
        assert!(matches!(err, INIError::InvalidData));
    }
}
