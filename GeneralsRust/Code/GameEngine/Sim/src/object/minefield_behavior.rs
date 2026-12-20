//! Authored module data for `MinefieldBehavior`.

use game_engine::common::game_common::{LOGICFRAMES_PER_SECOND, Relationship};
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::thing::module::{ModuleData, NameKeyType};
use generals_game_domain::primitives::{Bool, Int, Real, UnsignedInt};
use std::any::Any;

#[derive(Clone, Debug)]
pub struct MinefieldBehaviorModuleData {
    pub module_tag_name_key: NameKeyType,
    pub detonation_weapon: Option<String>,
    pub detonated_by: Int,
    pub stops_regen_after_creator_dies: Bool,
    pub regenerates: Bool,
    pub workers_detonate: Bool,
    pub creator_death_check_rate: UnsignedInt,
    pub scoot_from_starting_point_time: UnsignedInt,
    pub num_virtual_mines: UnsignedInt,
    pub repeat_detonate_move_thresh: Real,
    pub health_percent_to_drain_per_second: Real,
    pub ocl: Option<String>,
}

impl Default for MinefieldBehaviorModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            detonation_weapon: None,
            detonated_by: relationship_mask(Relationship::Enemies)
                | relationship_mask(Relationship::Neutral),
            stops_regen_after_creator_dies: true,
            regenerates: false,
            workers_detonate: false,
            creator_death_check_rate: LOGICFRAMES_PER_SECOND as UnsignedInt,
            scoot_from_starting_point_time: 0,
            num_virtual_mines: 1,
            repeat_detonate_move_thresh: 1.0,
            health_percent_to_drain_per_second: 0.0,
            ocl: None,
        }
    }
}

impl ModuleData for MinefieldBehaviorModuleData {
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

impl MinefieldBehaviorModuleData {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, MINEFIELD_BEHAVIOR_FIELDS)
    }
}

fn token<'a>(tokens: &'a [&str]) -> Result<&'a str, INIError> {
    tokens
        .iter()
        .copied()
        .find(|token| *token != "=")
        .ok_or(INIError::InvalidData)
}

fn relationship_mask(relationship: Relationship) -> Int {
    1 << (relationship as u8)
}

fn parse_detonation_weapon(
    _ini: &mut INI,
    data: &mut MinefieldBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let name = INI::parse_ascii_string(token(tokens)?)?;
    data.detonation_weapon = (!name.eq_ignore_ascii_case("NONE")).then_some(name);
    Ok(())
}

fn parse_detonated_by(
    _ini: &mut INI,
    data: &mut MinefieldBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let mut mask = 0;
    for raw in tokens.iter().copied().filter(|token| *token != "=") {
        for part in raw
            .split(['|', ',', '+'])
            .map(str::trim)
            .filter(|part| !part.is_empty())
        {
            match part.to_ascii_uppercase().as_str() {
                "ALLIES" | "ALLY" => mask |= relationship_mask(Relationship::Allies),
                "ENEMIES" | "ENEMY" => mask |= relationship_mask(Relationship::Enemies),
                "NEUTRAL" | "NEUTRALS" => mask |= relationship_mask(Relationship::Neutral),
                _ => return Err(INIError::InvalidData),
            }
        }
    }
    data.detonated_by = mask;
    Ok(())
}

fn parse_bool_field(out: &mut Bool, tokens: &[&str]) -> Result<(), INIError> {
    *out = INI::parse_bool(token(tokens)?)?;
    Ok(())
}

fn parse_stops_regen_after_creator_dies(
    _ini: &mut INI,
    data: &mut MinefieldBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_bool_field(&mut data.stops_regen_after_creator_dies, tokens)
}

fn parse_regenerates(
    _ini: &mut INI,
    data: &mut MinefieldBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_bool_field(&mut data.regenerates, tokens)
}

fn parse_workers_detonate(
    _ini: &mut INI,
    data: &mut MinefieldBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    parse_bool_field(&mut data.workers_detonate, tokens)
}

fn parse_creator_death_check_rate(
    _ini: &mut INI,
    data: &mut MinefieldBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.creator_death_check_rate = INI::parse_duration_unsigned_int(token(tokens)?)?;
    Ok(())
}

fn parse_scoot_time(
    _ini: &mut INI,
    data: &mut MinefieldBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.scoot_from_starting_point_time = INI::parse_duration_unsigned_int(token(tokens)?)?;
    Ok(())
}

fn parse_num_virtual_mines(
    _ini: &mut INI,
    data: &mut MinefieldBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.num_virtual_mines = INI::parse_unsigned_int(token(tokens)?)?.max(1);
    Ok(())
}

fn parse_repeat_detonate_move_thresh(
    _ini: &mut INI,
    data: &mut MinefieldBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.repeat_detonate_move_thresh = INI::parse_real(token(tokens)?)?;
    Ok(())
}

fn parse_degen_percent(
    _ini: &mut INI,
    data: &mut MinefieldBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.health_percent_to_drain_per_second = INI::parse_percent_to_real(token(tokens)?)?;
    Ok(())
}

fn parse_creation_list(
    _ini: &mut INI,
    data: &mut MinefieldBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let name = token(tokens)?;
    data.ocl = (!name.eq_ignore_ascii_case("NONE")).then(|| name.to_string());
    Ok(())
}

const MINEFIELD_BEHAVIOR_FIELDS: &[FieldParse<MinefieldBehaviorModuleData>] = &[
    FieldParse {
        token: "DetonationWeapon",
        parse: parse_detonation_weapon,
    },
    FieldParse {
        token: "DetonatedBy",
        parse: parse_detonated_by,
    },
    FieldParse {
        token: "StopsRegenAfterCreatorDies",
        parse: parse_stops_regen_after_creator_dies,
    },
    FieldParse {
        token: "Regenerates",
        parse: parse_regenerates,
    },
    FieldParse {
        token: "WorkersDetonate",
        parse: parse_workers_detonate,
    },
    FieldParse {
        token: "CreatorDeathCheckRate",
        parse: parse_creator_death_check_rate,
    },
    FieldParse {
        token: "ScootFromStartingPointTime",
        parse: parse_scoot_time,
    },
    FieldParse {
        token: "NumVirtualMines",
        parse: parse_num_virtual_mines,
    },
    FieldParse {
        token: "RepeatDetonateMoveThresh",
        parse: parse_repeat_detonate_move_thresh,
    },
    FieldParse {
        token: "DegenPercentPerSecondAfterCreatorDies",
        parse: parse_degen_percent,
    },
    FieldParse {
        token: "CreationList",
        parse: parse_creation_list,
    },
];
