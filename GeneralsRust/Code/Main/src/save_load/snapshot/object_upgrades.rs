//! Saved upgrade latches and effects owned by each Object.

use crate::game_logic::{GameLogic, Object};
use crate::save_load::{SaveLoadError, SaveLoadResult};
use game_engine::common::system::upgrade::{
    CostModifierUpgradeModuleData, StatusBitsUpgradeModuleData,
};
use generals_sim::object::radar_extension::RadarExtension;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct ObjectUpgradeSnapshot {
    pub(super) completed: Vec<String>,
    pub(super) radar: Option<RadarUpgradeSnapshot>,
    pub(super) modules: Option<UpgradeExecutionSnapshot>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct RadarUpgradeSnapshot {
    pub(super) executed: Vec<bool>,
    pub(super) contributors: Vec<Vec<u32>>,
    pub(super) extension: RadarExtension,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct UpgradeExecutionSnapshot {
    pub(super) executed: Vec<bool>,
    pub(super) status_bits_executed: Vec<bool>,
    pub(super) cost_modifier_executed: Vec<bool>,
}

impl ObjectUpgradeSnapshot {
    pub(crate) fn capture(object: &Object) -> Self {
        let mut completed: Vec<_> = object.armament.upgrades.completed_object_upgrades.iter().cloned().collect();
        completed.sort();
        let radar = (!object.armament.upgrades.applied_modules.radar_upgrade_executed.is_empty()
            || object.sensors.vision.radar_extension != RadarExtension::default())
        .then(|| RadarUpgradeSnapshot {
            executed: object.armament.upgrades.applied_modules.radar_upgrade_executed.clone(),
            contributors: object.armament.upgrades.applied_modules.radar_upgrade_contributors.clone(),
            extension: object.sensors.vision.radar_extension,
        });
        let modules = (!object.armament.upgrades.applied_modules.object_creation_upgrade_executed.is_empty()
            || !object.armament.upgrades.applied_modules.status_bits_upgrade_executed.is_empty()
            || !object.armament.upgrades.applied_modules.cost_modifier_upgrade_executed.is_empty())
        .then(|| UpgradeExecutionSnapshot {
            executed: object.armament.upgrades.applied_modules.object_creation_upgrade_executed.clone(),
            status_bits_executed: object.armament.upgrades.applied_modules.status_bits_upgrade_executed.clone(),
            cost_modifier_executed: object.armament.upgrades.applied_modules.cost_modifier_upgrade_executed.clone(),
        });
        Self {
            completed,
            radar,
            modules,
        }
    }

    pub(super) fn validate(&self, template_name: &str, world: &GameLogic) -> SaveLoadResult<()> {
        let mut names = HashSet::with_capacity(self.completed.len());
        for name in &self.completed {
            if name.trim().is_empty()
                || !names.insert(name.to_ascii_lowercase())
                || world.upgrade_template(name).is_none()
            {
                return Err(corrupted("invalid Object upgrade completion name"));
            }
        }
        if let Some(radar) = &self.radar {
            // Resetting UpgradeMux clears execution while retaining its radar contribution.
            if radar.contributors.len() != radar.executed.len() {
                return Err(corrupted(
                    "RadarUpgrade contribution slot count disagrees with authored modules",
                ));
            }
            if !radar.executed.is_empty()
                && super::receiving_template::resolve(world, template_name)?
                    .and_then(|template| template.vision.radar_upgrade_rules.as_ref().map(Vec::len))
                    != Some(radar.executed.len())
            {
                return Err(corrupted(
                    "RadarUpgrade executed-state count disagrees with authored modules",
                ));
            }
        }
        if let Some(modules) = &self.modules {
            validate_module_slots(modules, template_name, world)?;
        }
        Ok(())
    }

    pub(super) fn apply(&self, object: &mut Object) {
        object.armament.upgrades.completed_object_upgrades.clear();
        object
            .armament.upgrades.completed_object_upgrades
            .extend(self.completed.iter().cloned());
        if let Some(radar) = &self.radar {
            object.armament.upgrades.applied_modules.radar_upgrade_executed.clone_from(&radar.executed);
            object
                .armament.upgrades.applied_modules.radar_upgrade_contributors
                .clone_from(&radar.contributors);
            object.sensors.vision.radar_extension = radar.extension;
            apply_radar_bits(object);
        }
        if let Some(modules) = &self.modules {
            object
                .armament.upgrades.applied_modules.object_creation_upgrade_executed
                .clone_from(&modules.executed);
            object
                .armament.upgrades.applied_modules.status_bits_upgrade_executed
                .clone_from(&modules.status_bits_executed);
            object
                .armament.upgrades.applied_modules.cost_modifier_upgrade_executed
                .clone_from(&modules.cost_modifier_executed);
        }
    }
}

fn corrupted(message: &str) -> SaveLoadError {
    SaveLoadError::Corrupted(message.to_owned())
}

fn validate_module_slots(
    entry: &UpgradeExecutionSnapshot,
    template_name: &str,
    game_logic: &GameLogic,
) -> SaveLoadResult<()> {
    let content = game_logic
        .definitions.object_content.receiving_module_content
        .as_ref()
        .ok_or_else(|| corrupted("ObjectCreationUpgrade receiving module catalog is absent"))?;
    let template = content
        .admitted_template(template_name)
        .ok_or_else(|| corrupted("ObjectCreationUpgrade receiving template is absent"))?;
    let mut authored_count = 0usize;
    for module in template.behavior_modules().iter().filter(|module| {
        module
            .name
            .as_str()
            .eq_ignore_ascii_case("ObjectCreationUpgrade")
    }) {
        if module
            .data
            .read()
            .get_object_creation_upgrade_definition()
            .is_none()
        {
            return Err(corrupted(
                "ObjectCreationUpgrade receiving module has an incompatible data type",
            ));
        }
        authored_count += 1;
    }
    if authored_count != entry.executed.len() {
        return Err(corrupted(
            "ObjectCreationUpgrade executed-state count disagrees with authored modules",
        ));
    }
    let mut status_count = 0usize;
    for module in template.behavior_modules().iter().filter(|module| {
        module
            .name
            .as_str()
            .eq_ignore_ascii_case("StatusBitsUpgrade")
    }) {
        if !module
            .data
            .read()
            .as_any()
            .is::<StatusBitsUpgradeModuleData>()
        {
            return Err(corrupted(
                "StatusBitsUpgrade receiving module has an incompatible data type",
            ));
        }
        status_count += 1;
    }
    if status_count != entry.status_bits_executed.len() {
        return Err(corrupted(
            "StatusBitsUpgrade executed-state count disagrees with authored modules",
        ));
    }
    let mut cost_modifier_count = 0usize;
    for module in template.behavior_modules().iter().filter(|module| {
        module
            .name
            .as_str()
            .eq_ignore_ascii_case("CostModifierUpgrade")
    }) {
        if !module
            .data
            .read()
            .as_any()
            .is::<CostModifierUpgradeModuleData>()
        {
            return Err(corrupted(
                "CostModifierUpgrade receiving module has an incompatible data type",
            ));
        }
        cost_modifier_count += 1;
    }
    if cost_modifier_count != entry.cost_modifier_executed.len() {
        return Err(corrupted(
            "CostModifierUpgrade executed-state count disagrees with authored modules",
        ));
    }
    Ok(())
}

pub(super) fn apply_second_life_bits(object: &mut crate::game_logic::Object) {
    use crate::game_logic::host_enum_table_residual::second_life_model_bit;
    let bit = second_life_model_bit();
    if object.armament.upgrades.armor_set_second_life
        || object
            .condition.damage.battle_bus_body
            .as_ref()
            .is_some_and(|body| body.is_second_life)
    {
        object.model_condition_bits |= 1u128 << bit;
    } else {
        object.model_condition_bits &= !(1u128 << bit);
    }
}

fn apply_radar_bits(object: &mut crate::game_logic::Object) {
    use crate::game_logic::host_enum_table_residual::{
        radar_extending_model_bit, radar_upgraded_model_bit,
    };
    let extending = radar_extending_model_bit();
    let upgraded = radar_upgraded_model_bit();
    let complete = object.sensors.vision.radar_extension.is_complete();
    let existing_extension = object.model_condition_bits & (1u128 << extending) != 0;
    let show_extension = object.sensors.vision.radar_extension.is_active()
        && (!complete || object.sensors.vision.radar_extension.deadline() != 0 || existing_extension);
    object.model_condition_bits &= !((1u128 << extending) | (1u128 << upgraded));
    if show_extension {
        object.model_condition_bits |= 1u128 << extending;
    }
    if complete {
        object.model_condition_bits |= 1u128 << upgraded;
    }
    object.refresh_model_condition_bits();
}
