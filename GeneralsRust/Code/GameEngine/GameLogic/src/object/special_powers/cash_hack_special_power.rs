//! CashHackSpecialPower
//!
//! Port of CashHackSpecialPower.h and CashHackSpecialPower.cpp
//! Author: Amit Kumar, July 2002 (C++), Rust Port
//!
//! Hacker (Black Lotus) steals money from an enemy player's building.
//! The amount stolen depends on upgrade science the hacker's player has.
//! Shows floating text indicating cash gained/lost.
//!
//! Key behaviors:
//! - doSpecialPowerAtLocation: returns immediately (only allowed at objects)
//! - doSpecialPowerAtObject: steals min(desiredAmount, targetMoney) from victim
//! - Upgrade pairs: science -> amount to steal (checked in order)

use std::sync::Arc;

use game_engine::common::ini::{FieldParse, INI, INIError};
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::system::Snapshotable;
use game_engine::common::thing::module::{Module, ModuleData, NameKeyType};
use log::warn;

use crate::common::science::ScienceType;
use crate::common::{Coord3D, Int, ObjectID, Real};
use crate::helpers::{TheGameLogic, TheGameText, TheInGameUI};
use crate::modules::BehaviorModuleInterface;
use crate::object::special_power_module::SpecialPowerModuleData;

fn format_gui_cash(
    world: Option<&std::sync::Arc<crate::system::engine_stores::WorldServices>>,
    key: &str,
    amount: u32,
    fallback_prefix: &str,
) -> String {
    let template = TheGameText::fetch_from(world, key);
    if template.contains("%d") || template.contains("%i") || template.contains("%u") {
        template
            .replace("%d", &amount.to_string())
            .replace("%i", &amount.to_string())
            .replace("%u", &amount.to_string())
    } else {
        format!("{fallback_prefix}${amount}")
    }
}

/// Cash hack upgrade pair: a science prerequisite maps to a different steal amount.
/// Matches C++ CashHackSpecialPowerModuleData::Upgrades.
#[derive(Debug, Clone)]
pub struct CashHackUpgrade {
    /// Science that unlocks this steal amount
    pub science: ScienceType,
    /// Amount to steal when this science is active
    pub amount_to_steal: Int,
}

impl Default for CashHackUpgrade {
    fn default() -> Self {
        Self {
            science: crate::common::science::SCIENCE_INVALID,
            amount_to_steal: 0,
        }
    }
}

/// Module data for CashHackSpecialPower.
/// Matches C++ CashHackSpecialPowerModuleData.
#[derive(Debug, Clone)]
pub struct CashHackSpecialPowerModuleData {
    pub base: SpecialPowerModuleData,
    /// Upgrade pairs: science -> amount to steal.
    /// Matches C++ m_upgrades.
    pub upgrades: Vec<CashHackUpgrade>,
    /// Default amount to steal. Matches C++ m_defaultAmountToSteal.
    pub default_amount_to_steal: Int,
}

impl Default for CashHackSpecialPowerModuleData {
    fn default() -> Self {
        Self {
            base: SpecialPowerModuleData::default(),
            upgrades: Vec::new(),
            default_amount_to_steal: 0,
        }
    }
}

impl CashHackSpecialPowerModuleData {
    pub fn parse_from_ini(&mut self, ini: &mut INI) -> Result<(), INIError> {
        // The C++ subclass adds its leaf table after SpecialPowerModuleData.
        ini.init_from_ini_with_inherited_fields(
            self,
            |data| &mut data.base,
            crate::object::special_power_module::SPECIAL_POWER_MODULE_FIELDS,
            CASH_HACK_SPECIAL_POWER_FIELDS,
        )
    }
}

impl ModuleData for CashHackSpecialPowerModuleData {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn set_module_tag_name_key(&mut self, key: NameKeyType) {
        self.base.base.set_module_tag_name_key(key);
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.base.base.get_module_tag_name_key()
    }
}

impl Snapshotable for CashHackSpecialPowerModuleData {
    fn crc(&self, xfer: &mut dyn game_engine::common::system::Xfer) -> Result<(), String> {
        self.base.crc(xfer)
    }

    fn xfer(&mut self, xfer: &mut dyn game_engine::common::system::Xfer) -> Result<(), String> {
        self.base.xfer(xfer)
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        self.base.load_post_process()
    }
}

/// CashHackSpecialPower module.
///
/// Matches C++ CashHackSpecialPower which extends SpecialPowerModule.
/// Steals money from an enemy building when activated on it.
pub struct CashHackSpecialPower {
    module_name_key: NameKeyType,
    data: game_engine::common::thing::module::ModuleDataHandle,
    owner_object_id: ObjectID,
    base_module: crate::object::special_power_module::SpecialPowerModule,
}

impl CashHackSpecialPower {
    pub fn new(
        module_name_key: NameKeyType,
        owner_object_id: ObjectID,
        data: game_engine::common::thing::module::ModuleDataHandle,
    ) -> Self {
        let base_module = super::interface::make_shared_base_module!(owner_object_id, data, CashHackSpecialPowerModuleData);
        Self {
            module_name_key,
            owner_object_id,
            base_module,
            data,
        }
    }

    /// Find the amount to steal based on player's science.
    /// Matches C++ CashHackSpecialPower::findAmountToSteal().
    fn find_amount_to_steal(&self) -> Int {
        let (upgrades, default_amount) = {
            let guard = self.data.read();
            let data = guard.as_any().downcast_ref::<CashHackSpecialPowerModuleData>()
                .expect("CashHackSpecialPower data type");
            (data.upgrades.clone(), data.default_amount_to_steal)
        };
        let stolen = crate::object::registry::OBJECT_REGISTRY
            .with_object(self.owner_object_id, |owner_guard| {
                owner_guard
                    .with_controlling_player(|player_guard| {
                        upgrades
                            .iter()
                            .find(|upgrade| player_guard.has_science(upgrade.science))
                            .map(|upgrade| upgrade.amount_to_steal)
                    })
                    .flatten()
            })
            .flatten();
        if let Some(amount) = stolen {
            return amount;
        }
        default_amount
    }

    /// Execute cash hack at a location - returns immediately.
    /// Matches C++ CashHackSpecialPower::doSpecialPowerAtLocation() which only allows at objects.
    pub fn do_special_power_at_location(&self, _loc: &Coord3D) -> Result<(), String> {
        // C++: "only allowed at objects" - returns immediately
        Ok(())
    }

    /// Execute cash hack on a victim object.
    /// Matches C++ CashHackSpecialPower::doSpecialPowerAtObject().
    pub fn do_special_power_at_object(&self, victim_id: ObjectID) -> Result<(), String> {
        // Check disabled
        let Some(owner) = TheGameLogic::find_object_by_id(self.owner_object_id) else {
            return Ok(());
        };
        {
            let Ok(owner_guard) = owner.read() else {
                return Ok(());
            };
            if owner_guard.is_disabled() {
                return Ok(());
            }
        }

        // Sanity check
        let Some(victim) = TheGameLogic::find_object_by_id(victim_id) else {
            return Ok(());
        };

        let desired_amount = self.find_amount_to_steal();
        if desired_amount <= 0 {
            return Ok(());
        }

        // Get owner and victim players and positions
        let self_pos = {
            let Ok(owner_guard) = owner.read() else {
                return Ok(());
            };
            *owner_guard.get_position()
        };
        let victim_pos = {
            let Ok(victim_guard) = victim.read() else {
                return Ok(());
            };
            *victim_guard.get_position()
        };

        let self_player = {
            let Ok(owner_guard) = owner.read() else {
                return Ok(());
            };
            owner_guard.get_controlling_player()
        };
        let victim_player = {
            let Ok(victim_guard) = victim.read() else {
                return Ok(());
            };
            victim_guard.get_controlling_player()
        };

        let Some((self_player, victim_player)) = self_player.zip(victim_player) else {
            return Ok(());
        };

        // Steal cash (C++: targetMoney->withdraw, selfMoney->deposit)
        let cash = {
            let Ok(victim_player_guard) = victim_player.read() else {
                return Ok(());
            };
            let available = victim_player_guard.get_money().get_money() as u32;
            drop(victim_player_guard);
            std::cmp::min(desired_amount as u32, available)
        };

        if cash == 0 {
            return Ok(());
        }

        // Withdraw from victim
        if let Ok(mut victim_player_guard) = victim_player.write() {
            let _ = victim_player_guard
                .get_money_mut()
                .subtract_money(cash as i32);
        }

        // Deposit to self
        if let Ok(mut self_player_guard) = self_player.write() {
            let _ = self_player_guard.get_money_mut().add_money(cash as i32);
            self_player_guard
                .get_score_keeper_mut()
                .add_money_earned(cash);
        }

        // C++ TheGameText / TheInGameUI of the engine that owns the hacker.
        let world = owner.read().ok().and_then(|guard| guard.owning_world_services());
        // Display floating text: cash gained (green) over the hacker
        // C++: moneyString.format(TheGameText->fetch("GUI:AddCash"), cash)
        {
            let mut gain_pos = self_pos;
            gain_pos.z += 20.0; // C++: pos.z += 20.0f
            TheInGameUI::add_floating_text_from(
                world.as_ref(),
                &format_gui_cash(world.as_ref(), "GUI:AddCash", cash, "+"),
                &gain_pos,
                crate::common::Color {
                    r: 0,
                    g: 255,
                    b: 0,
                    a: 255,
                }, // green
            );
        }

        // Display floating text: cash lost (red) over the target
        // C++: moneyString.format(TheGameText->fetch("GUI:LoseCash"), cash)
        {
            let mut loss_pos = victim_pos;
            loss_pos.z += 30.0; // C++: pos.z += 30.0f
            TheInGameUI::add_floating_text_from(
                world.as_ref(),
                &format_gui_cash(world.as_ref(), "GUI:LoseCash", cash, "-"),
                &loss_pos,
                crate::common::Color {
                    r: 255,
                    g: 0,
                    b: 0,
                    a: 255,
                }, // red
            );
        }

        Ok(())
    }

    fn dispatch_do_special_power(
        &mut self,
        command_options: crate::object::special_power_module::SpecialPowerCommandOptions,
    ) {
        self.base_module.do_special_power(command_options);
    }

    fn dispatch_do_special_power_at_object(
        &mut self,
        object_id: crate::object::special_power_module::ObjectId,
        command_options: crate::object::special_power_module::SpecialPowerCommandOptions,
    ) {
        self.base_module
            .do_special_power_at_object(object_id, command_options);
        let _ = CashHackSpecialPower::do_special_power_at_object(self, object_id);
    }

    fn dispatch_do_special_power_at_location(
        &mut self,
        location: &Coord3D,
        angle: f32,
        command_options: crate::object::special_power_module::SpecialPowerCommandOptions,
    ) {
        let _ = (location, angle, command_options);
        let _ = CashHackSpecialPower::do_special_power_at_location(self, location);
    }

    fn dispatch_reference_thing_template(&self) -> Option<String> {
        None
    }

    fn dispatch_on_special_power_creation(&mut self) {}
}

impl Module for CashHackSpecialPower {
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }

    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }

    fn get_module_name_key(&self) -> NameKeyType {
        self.module_name_key
    }

    fn get_module_tag_name_key(&self) -> NameKeyType {
        self.data.read().get_module_tag_name_key()
    }

    fn get_module_data(&self) -> game_engine::common::thing::module::ModuleDataRead<'_> {
        game_engine::common::thing::module::ModuleDataRead::shared(&self.data)
    }

    fn on_object_created(&mut self) {
        self.base_module.initialize_from_owner();
    }
}

impl Snapshotable for CashHackSpecialPower {
    fn crc(&self, xfer: &mut dyn game_engine::common::system::Xfer) -> Result<(), String> {
        let mut version: u8 = 0;
        xfer.xfer_version(&mut version, 1)
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    fn xfer(&mut self, xfer: &mut dyn game_engine::common::system::Xfer) -> Result<(), String> {
        super::interface::xfer_special_power_subclass(
            &mut self.base_module,
            xfer,
            "CashHackSpecialPower",
        )
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        super::interface::load_post_process_special_power_subclass(&mut self.base_module)
    }
}

impl BehaviorModuleInterface for CashHackSpecialPower {
    fn get_module_name(&self) -> &'static str {
        "CashHackSpecialPower"
    }

    fn get_special_power_module_interface(
        &mut self,
    ) -> Option<&mut dyn crate::modules::SpecialPowerModuleInterface> {
        Some(self)
    }

    fn get_special_power_module_interface_const(
        &self,
    ) -> Option<&dyn crate::modules::SpecialPowerModuleInterface> {
        Some(self)
    }
}

super::interface::impl_special_power_subclass!(CashHackSpecialPower);

// INI field parsers

fn parse_money_amount(
    _ini: &mut INI,
    data: &mut CashHackSpecialPowerModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    let token = tokens
        .iter()
        .find(|t| **t != "=")
        .ok_or(INIError::InvalidData)?;
    data.default_amount_to_steal = INI::parse_int(token)?;
    Ok(())
}

fn parse_upgrade_money_amount(
    ini: &mut INI,
    data: &mut CashHackSpecialPowerModuleData,
    tokens: &[&str],
) -> Result<(), INIError> {
    // C++ parseCashHackUpgradePair (CashHackSpecialPower.cpp:28-37):
    // first token is Science via INI::parseScience (ScienceStore), second is Int amount.
    let non_eq: Vec<&&str> = tokens.iter().filter(|t| **t != "=").collect();
    if non_eq.len() < 2 {
        return Err(INIError::InvalidData);
    }

    let science_name = *non_eq[0];
    let science = if science_name.is_empty() {
        game_engine::common::rts::SCIENCE_INVALID
    } else if let Some(facts) = ini.receiving_science_names() {
        facts
            .science(science_name)
            .unwrap_or(game_engine::common::rts::SCIENCE_INVALID)
    } else {
        game_engine::common::rts::get_science_store()
            .map(|store| store.get_science_from_internal_name(science_name))
            .unwrap_or(game_engine::common::rts::SCIENCE_INVALID)
    };
    let amount = INI::parse_int(non_eq[1])?;

    data.upgrades.push(CashHackUpgrade {
        science,
        amount_to_steal: amount,
    });
    Ok(())
}

const CASH_HACK_SPECIAL_POWER_FIELDS: &[FieldParse<CashHackSpecialPowerModuleData>] = &[
    FieldParse {
        token: "MoneyAmount",
        parse: parse_money_amount,
    },
    FieldParse {
        token: "UpgradeMoneyAmount",
        parse: parse_upgrade_money_amount,
    },
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cash_hack_default() {
        let data = CashHackSpecialPowerModuleData::default();
        assert_eq!(data.default_amount_to_steal, 0);
        assert!(data.upgrades.is_empty());
    }

    #[test]
    fn test_cash_hack_module_name() {
        let data = CashHackSpecialPowerModuleData::default();
        let arc_data = game_engine::common::thing::module::ModuleDataHandle::new(data);
        let power = CashHackSpecialPower::new(0, 0, arc_data);
        assert_eq!(power.get_module_name(), "CashHackSpecialPower");
    }

    #[test]
    fn test_find_amount_to_steal_no_upgrades() {
        let mut data = CashHackSpecialPowerModuleData::default();
        data.default_amount_to_steal = 1000;
        let arc_data = game_engine::common::thing::module::ModuleDataHandle::new(data);
        let power = CashHackSpecialPower::new(0, 0, arc_data);
        assert_eq!(power.find_amount_to_steal(), 1000);
    }

    #[test]
    fn test_do_special_power_at_location_returns_ok() {
        let data = CashHackSpecialPowerModuleData::default();
        let arc_data = game_engine::common::thing::module::ModuleDataHandle::new(data);
        let power = CashHackSpecialPower::new(0, 0, arc_data);
        // Should return Ok (does nothing - only objects allowed)
        assert!(
            power
                .do_special_power_at_location(&Coord3D::new(0.0, 0.0, 0.0))
                .is_ok()
        );
    }

    #[test]
    fn test_do_special_power_at_object_no_owner() {
        let data = CashHackSpecialPowerModuleData::default();
        let arc_data = game_engine::common::thing::module::ModuleDataHandle::new(data);
        let power = CashHackSpecialPower::new(0, 0, arc_data);
        // Should return Ok without panicking when owner doesn't exist
        assert!(power.do_special_power_at_object(999).is_ok());
    }

    #[test]
    fn test_parse_upgrade_money_amount_uses_science_store_not_string_hash() {
        use game_engine::common::rts::science::{ScienceInfo, ScienceNameFacts, ScienceStore};
        use std::sync::Arc;

        let mut store = ScienceStore::new_owned();
        store.add_science(ScienceInfo::new(701, "SCIENCE_CashHack3"));
        store.add_science(ScienceInfo::new(702, "SCIENCE_CashHack2"));
        let facts = Arc::new(ScienceNameFacts::from_store(&store));

        let mut ini = INI::new();
        ini.set_receiving_science_names(facts);

        let mut data = CashHackSpecialPowerModuleData::default();
        parse_upgrade_money_amount(&mut ini, &mut data, &["=", "SCIENCE_CashHack3", "4000"])
            .unwrap();
        parse_upgrade_money_amount(&mut ini, &mut data, &["=", "SCIENCE_CashHack2", "2000"])
            .unwrap();
        parse_upgrade_money_amount(&mut ini, &mut data, &["=", "SCIENCE_Missing", "9999"]).unwrap();

        assert_eq!(data.upgrades.len(), 3);
        assert_eq!(data.upgrades[0].science, 701);
        assert_eq!(data.upgrades[0].amount_to_steal, 4000);
        assert_eq!(data.upgrades[1].science, 702);
        assert_eq!(data.upgrades[1].amount_to_steal, 2000);
        assert_eq!(
            data.upgrades[2].science,
            game_engine::common::rts::SCIENCE_INVALID
        );
        assert_eq!(data.upgrades[2].amount_to_steal, 9999);
    }
}
