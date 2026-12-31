//! Authored module data for `UnpauseSpecialPowerUpgrade`.
//!
//! Moved from `GameLogic/src/object/upgrade/unpause_special_power_upgrade.rs`,
//! preserving `Option<Arc<SpecialPowerTemplate>>` pointer identity (`Arc::ptr_eq`).

use std::sync::Arc;

use crate::special_power_template::SpecialPowerTemplate;
use game_engine::common::ascii_string::AsciiString;
use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::system::upgrade::UpgradeMuxData;
use game_engine::common::thing::module::NameKeyType;

/// Module data describing the unpause special power upgrade.
#[derive(Debug, Clone)]
pub struct UnpauseSpecialPowerUpgradeModuleData {
    module_tag_name_key: NameKeyType,
    pub upgrade_mux_data: UpgradeMuxData,
    special_power_template: Option<Arc<SpecialPowerTemplate>>,
    unresolved_template: Option<AsciiString>,
}

impl Default for UnpauseSpecialPowerUpgradeModuleData {
    fn default() -> Self {
        Self {
            module_tag_name_key: 0,
            upgrade_mux_data: UpgradeMuxData::default(),
            special_power_template: None,
            unresolved_template: None,
        }
    }
}

impl_module_data!(UnpauseSpecialPowerUpgradeModuleData);

impl UnpauseSpecialPowerUpgradeModuleData {
    pub fn special_power_template(&self) -> Option<&Arc<SpecialPowerTemplate>> {
        self.special_power_template.as_ref()
    }

    /// A map may declare capture behavior without a SpecialPower catalog row.
    /// Keep its token on this module so admission and upgrade dispatch agree.
    pub fn special_power_template_name(&self) -> Option<&str> {
        self.special_power_template()
            .map(|template| template.get_name())
            .or_else(|| self.unresolved_template.as_ref().map(AsciiString::as_str))
    }

    /// Parses all `UpgradeMux` fields (including `FXListUpgrade`) and delegates
    /// `SpecialPowerTemplate` resolution to `load_template` so `GameLogic` can
    /// preserve canonical `Arc<SpecialPowerTemplate>` identity.
    pub fn parse_from_ini_with_loader(
        &mut self,
        ini: &mut INI,
        mut load_template: impl FnMut(&INI, &AsciiString) -> Option<Arc<SpecialPowerTemplate>>,
    ) -> Result<(), INIError> {
        ini.init_from_ini_with_fields_intercept(
            self,
            UNPAUSE_SPECIAL_POWER_UPGRADE_MUX_FIELDS,
            |ini, data, key, tokens| {
                if key.eq_ignore_ascii_case("SpecialPowerTemplate") {
                    let token = tokens.first().ok_or(INIError::InvalidData)?;
                    let name = AsciiString::from(*token);
                    data.special_power_template = load_template(ini, &name);
                    data.unresolved_template = data.special_power_template.is_none().then_some(name);
                    Ok(true)
                } else {
                    Ok(false)
                }
            },
        )
    }
}

const UNPAUSE_SPECIAL_POWER_UPGRADE_MUX_FIELDS: &[FieldParse<UnpauseSpecialPowerUpgradeModuleData>] = &[
    FieldParse {
        token: "TriggeredBy",
        parse: |_ini, data, tokens| {
            data.upgrade_mux_data
                .definition
                .parse_triggered_by_tokens(tokens)
        },
    },
    FieldParse {
        token: "ConflictsWith",
        parse: |_ini, data, tokens| {
            data.upgrade_mux_data
                .definition
                .parse_conflicts_with_tokens(tokens)
        },
    },
    FieldParse {
        token: "RemovesUpgrades",
        parse: |_ini, data, tokens| {
            data.upgrade_mux_data
                .definition
                .parse_removes_upgrades_tokens(tokens)
        },
    },
    FieldParse {
        token: "RequiresAllTriggers",
        parse: |_ini, data, tokens| {
            data.upgrade_mux_data
                .definition
                .parse_requires_all_triggers_tokens(tokens)
        },
    },
    FieldParse {
        token: "FXListUpgrade",
        parse: |_ini, data, tokens| {
            data.upgrade_mux_data
                .definition
                .parse_fx_list_upgrade_tokens(tokens)
        },
    },
];
