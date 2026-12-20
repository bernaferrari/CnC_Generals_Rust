//! Authored module data for GenerateMinefieldBehavior.

use game_engine::common::ini::ini_game_data::get_global_data;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::system::upgrade::UpgradeMuxData;
use game_engine::common::thing::module::{ModuleData, NameKeyType};

/// Configuration data for generate minefield behavior.
#[derive(Debug, Clone)]
pub struct GenerateMinefieldBehaviorModuleData {
    pub upgrade_mux_data: UpgradeMuxData,
    pub module_tag_name_key: NameKeyType,
    /// Name of the mine template to create
    pub mine_name: String,
    /// Name of upgraded mine template
    pub mine_name_upgraded: Option<String>,
    /// Upgrade that triggers mine upgrade
    pub mine_upgrade_trigger: Option<String>,
    /// FX to play when generating mines
    pub generation_fx: Option<String>,
    /// Distance around object to place mines
    pub distance_around_object: f32,
    /// Density of mines per square foot
    pub mines_per_square_foot: f32,
    /// Random jitter for mine placement
    pub random_jitter: f32,
    /// Skip mine placement if this much area is under structure
    pub skip_if_this_much_under_structure: f32,
    /// Generate mines only on death
    pub on_death: bool,
    /// Place mines only on border
    pub border_only: bool,
    /// Always use circular pattern
    pub always_circular: bool,
    /// Whether minefield can be upgraded
    pub upgradable: bool,
    /// Use smart border algorithm
    pub smart_border: bool,
    /// Skip interior when using smart border
    pub smart_border_skip_interior: bool,
}

impl Default for GenerateMinefieldBehaviorModuleData {
    fn default() -> Self {
        let (distance_around_object, mines_per_square_foot) = get_global_data()
            .map(|global| {
                let data = global.read();
                (
                    data.standard_minefield_distance,
                    data.standard_minefield_density,
                )
            })
            .unwrap_or((40.0, 0.01));

        Self {
            module_tag_name_key: 0,
            upgrade_mux_data: UpgradeMuxData::default(),
            mine_name: String::new(),
            mine_name_upgraded: None,
            mine_upgrade_trigger: None,
            generation_fx: None,
            distance_around_object,
            mines_per_square_foot,
            random_jitter: 0.0,
            skip_if_this_much_under_structure: 0.33,
            on_death: false,
            border_only: true,
            always_circular: false,
            upgradable: false,
            smart_border: false,
            smart_border_skip_interior: true,
        }
    }
}

impl ModuleData for GenerateMinefieldBehaviorModuleData {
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

impl GenerateMinefieldBehaviorModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        ini.init_from_ini_with_fields(self, GENERATE_MINEFIELD_BEHAVIOR_FIELDS)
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

fn parse_mux_triggered_by(
    _ini: &mut INI,
    data: &mut GenerateMinefieldBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.upgrade_mux_data
        .definition
        .parse_triggered_by_tokens(tokens)
}

fn parse_mux_conflicts_with(
    _ini: &mut INI,
    data: &mut GenerateMinefieldBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.upgrade_mux_data
        .definition
        .parse_conflicts_with_tokens(tokens)
}

fn parse_mux_removes_upgrades(
    _ini: &mut INI,
    data: &mut GenerateMinefieldBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.upgrade_mux_data
        .definition
        .parse_removes_upgrades_tokens(tokens)
}

fn parse_mux_requires_all_triggers(
    _ini: &mut INI,
    data: &mut GenerateMinefieldBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.upgrade_mux_data
        .definition
        .parse_requires_all_triggers_tokens(tokens)
}

fn parse_mux_fx_list_upgrade(
    _ini: &mut INI,
    data: &mut GenerateMinefieldBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    data.upgrade_mux_data
        .definition
        .parse_fx_list_upgrade_tokens(tokens)
}

fn parse_mine_name(
    _ini: &mut INI,
    data: &mut GenerateMinefieldBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.mine_name = INI::parse_ascii_string(token)?;
    Ok(())
}

fn parse_upgraded_mine_name(
    _ini: &mut INI,
    data: &mut GenerateMinefieldBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    let value = INI::parse_ascii_string(token)?;
    data.mine_name_upgraded = if value.is_empty() { None } else { Some(value) };
    Ok(())
}

fn parse_upgrade_trigger(
    _ini: &mut INI,
    data: &mut GenerateMinefieldBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    let value = INI::parse_ascii_string(token)?;
    data.mine_upgrade_trigger = if value.is_empty() { None } else { Some(value) };
    Ok(())
}

fn parse_generation_fx(
    _ini: &mut INI,
    data: &mut GenerateMinefieldBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    let value = INI::parse_ascii_string(token)?;
    data.generation_fx = if value.is_empty() { None } else { Some(value) };
    Ok(())
}

fn parse_distance_around_object(
    _ini: &mut INI,
    data: &mut GenerateMinefieldBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.distance_around_object = INI::parse_real(token)?;
    Ok(())
}

fn parse_mines_per_square_foot(
    _ini: &mut INI,
    data: &mut GenerateMinefieldBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.mines_per_square_foot = INI::parse_real(token)?;
    Ok(())
}

fn parse_generate_only_on_death(
    _ini: &mut INI,
    data: &mut GenerateMinefieldBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.on_death = INI::parse_bool(token)?;
    Ok(())
}

fn parse_border_only(
    _ini: &mut INI,
    data: &mut GenerateMinefieldBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.border_only = INI::parse_bool(token)?;
    Ok(())
}

fn parse_smart_border(
    _ini: &mut INI,
    data: &mut GenerateMinefieldBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.smart_border = INI::parse_bool(token)?;
    Ok(())
}

fn parse_smart_border_skip_interior(
    _ini: &mut INI,
    data: &mut GenerateMinefieldBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.smart_border_skip_interior = INI::parse_bool(token)?;
    Ok(())
}

fn parse_always_circular(
    _ini: &mut INI,
    data: &mut GenerateMinefieldBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.always_circular = INI::parse_bool(token)?;
    Ok(())
}

fn parse_upgradable(
    _ini: &mut INI,
    data: &mut GenerateMinefieldBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.upgradable = INI::parse_bool(token)?;
    Ok(())
}

fn parse_random_jitter(
    _ini: &mut INI,
    data: &mut GenerateMinefieldBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.random_jitter = INI::parse_percent_to_real(token)?;
    Ok(())
}

fn parse_skip_if_this_much_under_structure(
    _ini: &mut INI,
    data: &mut GenerateMinefieldBehaviorModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = required_value(tokens)?;
    data.skip_if_this_much_under_structure = INI::parse_percent_to_real(token)?;
    Ok(())
}

pub const GENERATE_MINEFIELD_BEHAVIOR_FIELDS: &[FieldParse<GenerateMinefieldBehaviorModuleData>] =
    &[
        FieldParse {
            token: "TriggeredBy",
            parse: parse_mux_triggered_by,
        },
        FieldParse {
            token: "ConflictsWith",
            parse: parse_mux_conflicts_with,
        },
        FieldParse {
            token: "RemovesUpgrades",
            parse: parse_mux_removes_upgrades,
        },
        FieldParse {
            token: "RequiresAllTriggers",
            parse: parse_mux_requires_all_triggers,
        },
        FieldParse {
            token: "FXListUpgrade",
            parse: parse_mux_fx_list_upgrade,
        },
        FieldParse {
            token: "MineName",
            parse: parse_mine_name,
        },
        FieldParse {
            token: "UpgradedMineName",
            parse: parse_upgraded_mine_name,
        },
        FieldParse {
            token: "UpgradedTriggeredBy",
            parse: parse_upgrade_trigger,
        },
        FieldParse {
            token: "GenerationFX",
            parse: parse_generation_fx,
        },
        FieldParse {
            token: "DistanceAroundObject",
            parse: parse_distance_around_object,
        },
        FieldParse {
            token: "MinesPerSquareFoot",
            parse: parse_mines_per_square_foot,
        },
        FieldParse {
            token: "GenerateOnlyOnDeath",
            parse: parse_generate_only_on_death,
        },
        FieldParse {
            token: "BorderOnly",
            parse: parse_border_only,
        },
        FieldParse {
            token: "SmartBorder",
            parse: parse_smart_border,
        },
        FieldParse {
            token: "SmartBorderSkipInterior",
            parse: parse_smart_border_skip_interior,
        },
        FieldParse {
            token: "AlwaysCircular",
            parse: parse_always_circular,
        },
        FieldParse {
            token: "Upgradable",
            parse: parse_upgradable,
        },
        FieldParse {
            token: "RandomJitter",
            parse: parse_random_jitter,
        },
        FieldParse {
            token: "SkipIfThisMuchUnderStructure",
            parse: parse_skip_if_this_much_under_structure,
        },
    ];
