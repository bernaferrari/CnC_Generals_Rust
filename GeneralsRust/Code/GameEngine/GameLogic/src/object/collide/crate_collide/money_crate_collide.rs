//! Money Crate Collision Module
//!
//! This crate provides money to the player who collects it. The amount can be
//! enhanced by certain upgrades that the player has researched.

use super::super::{CollideModule, CollisionError, Coord3D, GameObject};
use super::crate_collide::{CrateCollide, CrateCollideBehavior, CrateCollideModuleData};
use crate::common::*;
use crate::helpers::{TheAudio, TheGameLogic};
use crate::object::collide::crate_collide::*;
use crate::player::{PlayerIndex, player_list};
use crate::upgrade::center::get_upgrade_center;
#[cfg(test)]
use game_engine::common::ini::INI;
use crate::contain_module_overrides::collide_crates::CrateCollideDataAdapter;
use game_engine::common::thing::module::{ModuleDataHandle, ModuleDataView};

pub use generals_sim::crate_pickup::{MoneyCrateCollideModuleData, UpgradePair};

/// Money collection statistics
#[derive(Debug, Clone)]
pub struct MoneyCollectionStats {
    /// Base money amount collected
    pub base_amount: u32,
    /// Bonus money from upgrades
    pub bonus_amount: i32,
    /// Total money collected
    pub total_amount: u32,
    /// Upgrades that contributed to the bonus
    pub contributing_upgrades: Vec<String>,
    /// Time when money was collected
    pub collection_time: u64,
}

impl MoneyCollectionStats {
    pub fn new(base_amount: u32, bonus_amount: i32, contributing_upgrades: Vec<String>) -> Self {
        let total_amount = if bonus_amount < 0 {
            base_amount.saturating_sub((-bonus_amount) as u32)
        } else {
            base_amount.saturating_add(bonus_amount as u32)
        };

        Self {
            base_amount,
            bonus_amount,
            total_amount,
            contributing_upgrades,
            collection_time: 0,
        }
    }
}

/// Money collection state
#[derive(Debug)]
struct MoneyCollectionState {
    /// Whether money collection is in progress
    is_collecting: bool,
    /// ID of the collecting player
    collecting_player_id: Option<PlayerId>,
    /// Collection start time
    collection_start_time: u64,
    /// Statistics from the last collection
    last_collection_stats: Option<MoneyCollectionStats>,
}

/// Money Crate Collide implementation
pub struct MoneyCrateCollide {
    /// Base crate collision functionality
    base_crate: CrateCollide,
    /// Module-specific configuration
    module_data: ModuleDataView<MoneyCrateCollideModuleData>,
    /// Collection state owned by this module instance.
    state: MoneyCollectionState,
}

impl MoneyCrateCollide {
    pub fn new(object_id: ObjectId, handle: ModuleDataHandle) -> Self {
        let base = ModuleDataView::new(handle.clone(), |data| {
            &data.as_any().downcast_ref::<CrateCollideDataAdapter<MoneyCrateCollideModuleData>>().expect("MoneyCrateCollide data").data.base
        });
        let module_data = ModuleDataView::new(handle, |data| {
            &data.as_any().downcast_ref::<CrateCollideDataAdapter<MoneyCrateCollideModuleData>>().expect("MoneyCrateCollide data").data
        });
        Self {
            base_crate: CrateCollide::new(object_id, base),
            module_data,
            state: MoneyCollectionState {
                is_collecting: false,
                collecting_player_id: None,
                collection_start_time: 0,
                last_collection_stats: None,
            },
        }
    }

    pub fn get_module_data(&self) -> impl std::ops::Deref<Target = MoneyCrateCollideModuleData> + '_ {
        self.module_data.read()
    }

    /// Execute the money collection process
    pub fn execute_money_collection(
        &mut self,
        other: &dyn GameObject,
    ) -> Result<bool, CollisionError> {
        let Some(handle) = other.as_object_handle() else {
            return Ok(false);
        };
        let Some(player_id) = handle.read().ok().and_then(|obj| obj.get_player_id()) else {
            return Ok(false);
        };

        let base_money = self.module_data.read().money_provided;
        let (upgrade_bonus, contributing_upgrades) =
            self.get_upgraded_supply_boost_for_player(player_id)?;
        let total_money = Self::apply_money_boost(base_money, upgrade_bonus);

        self.deposit_money_to_player(player_id, total_money)?;
        self.add_money_earned_to_score(player_id, total_money)?;
        self.play_money_audio(other)?;

        self.state.is_collecting = false;
        self.state.collecting_player_id = Some(player_id);
        self.state.last_collection_stats = Some(MoneyCollectionStats::new(
            base_money,
            upgrade_bonus,
            contributing_upgrades,
        ));

        Ok(true)
    }

    /// Calculate upgrade-based money boost
    fn get_upgraded_supply_boost(
        &self,
        other: &dyn GameObject,
    ) -> Result<(i32, Vec<String>), CollisionError> {
        let player_id = other.get_controlling_player();
        self.get_upgraded_supply_boost_for_player(player_id)
    }

    fn get_upgraded_supply_boost_for_player(
        &self,
        player_id: PlayerId,
    ) -> Result<(i32, Vec<String>), CollisionError> {
        // C++ MoneyCrateCollide.cpp:60-63 declares a function-static
        // `UpgradeTemplate *upgradeTemplate` initialized from the first
        // UpgradeBoost entry, so subsequent iterations re-test the first
        // entry's upgrade and never match a different upgrade.
        if let Some(first_pair) = self.module_data.read().upgrade_boosts.first() {
            if self.player_has_upgrade(player_id, &first_pair.upgrade_type)? {
                return Ok((first_pair.amount, vec![first_pair.upgrade_type.clone()]));
            }
        }

        Ok((0, Vec::new()))
    }

    fn apply_money_boost(base_money: u32, boost: i32) -> u32 {
        if boost < 0 {
            base_money.saturating_sub((-boost) as u32)
        } else {
            base_money.saturating_add(boost as u32)
        }
    }

    /// Get the last collection statistics
    pub fn get_last_collection_stats(
        &self,
    ) -> Result<Option<MoneyCollectionStats>, CollisionError> {
        Ok(self.state.last_collection_stats.clone())
    }

    /// Check if currently collecting money
    pub fn is_collecting(&self) -> Result<bool, CollisionError> {
        Ok(self.state.is_collecting)
    }

    /// Get the player currently collecting (if any)
    pub fn get_collecting_player(&self) -> Result<Option<PlayerId>, CollisionError> {
        Ok(self.state.collecting_player_id)
    }

    /// Calculate the total money this crate would provide to a specific player
    pub fn calculate_total_money_for_player(
        &self,
        player_id: PlayerId,
    ) -> Result<u32, CollisionError> {
        let base_money = self.module_data.read().money_provided;
        let (boost, _) = self.get_upgraded_supply_boost_for_player(player_id)?;
        Ok(Self::apply_money_boost(base_money, boost))
    }

    // Helper methods that would interface with the game engine
    fn get_current_time(&self) -> Result<u64, CollisionError> {
        Ok(TheGameLogic::get_frame() as u64)
    }

    fn player_has_upgrade(
        &self,
        _player_id: PlayerId,
        _upgrade_type: &str,
    ) -> Result<bool, CollisionError> {
        let upgrade = get_upgrade_center()
            .read()
            .map_err(|_| CollisionError::InvalidObject("UpgradeCenter lock poisoned".to_string()))?
            .find_upgrade(_upgrade_type);

        let Some(upgrade) = upgrade else {
            return Ok(false);
        };

        let player_index = _player_id.value() as PlayerIndex;
        let __player_list_arc = player_list();
            let player = __player_list_arc.read()
            .map_err(|_| CollisionError::InvalidObject("PlayerList lock poisoned".to_string()))?
            .get_player(player_index)
            .cloned();

        let Some(player) = player else {
            return Ok(false);
        };

        let guard = player
            .read()
            .map_err(|_| CollisionError::InvalidObject("Player lock poisoned".to_string()))?;
        Ok(guard.has_upgrade_complete(&upgrade))
    }

    fn deposit_money_to_player(
        &self,
        _player_id: PlayerId,
        _amount: u32,
    ) -> Result<(), CollisionError> {
        let player_index = _player_id.value() as PlayerIndex;
        let __player_list_arc = player_list();
            let player = __player_list_arc.read()
            .map_err(|_| CollisionError::InvalidObject("PlayerList lock poisoned".to_string()))?
            .get_player(player_index)
            .cloned()
            .ok_or_else(|| CollisionError::InvalidObject("Player not found".to_string()))?;

        let mut guard = player
            .write()
            .map_err(|_| CollisionError::InvalidObject("Player lock poisoned".to_string()))?;

        guard
            .get_money_mut()
            .deposit(_amount)
            .map_err(|err| CollisionError::InvalidObject(format!("Deposit failed: {err}")))
    }

    fn add_money_earned_to_score(
        &self,
        _player_id: PlayerId,
        _amount: u32,
    ) -> Result<(), CollisionError> {
        let player_index = _player_id.value() as PlayerIndex;
        let __player_list_arc = player_list();
            let player = __player_list_arc.read()
            .map_err(|_| CollisionError::InvalidObject("PlayerList lock poisoned".to_string()))?
            .get_player(player_index)
            .cloned()
            .ok_or_else(|| CollisionError::InvalidObject("Player not found".to_string()))?;

        let mut guard = player
            .write()
            .map_err(|_| CollisionError::InvalidObject("Player lock poisoned".to_string()))?;
        guard.get_score_keeper_mut().add_money_earned(_amount);
        Ok(())
    }

    fn play_money_audio(&self, other: &dyn GameObject) -> Result<(), CollisionError> {
        let Some(audio) = other.owning_audio() else {
            return Ok(());
        };

        let audio_event = Self::money_audio_event_for(&audio, other);
        audio.add_audio_event(&audio_event);
        Ok(())
    }

    fn money_audio_event_for(
        audio: &TheAudio,
        other: &dyn GameObject,
    ) -> crate::common::audio::AudioEventRts {
        let mut audio_event = audio.misc_audio().crate_money.clone();
        audio_event.set_object_id(other.get_id());
        audio_event
    }
}

impl CrateCollideBehavior for MoneyCrateCollide {
    fn execute_crate_behavior(&mut self, other: &dyn GameObject) -> Result<bool, CollisionError> {
        self.execute_money_collection(other)
    }

    fn is_valid_to_execute(&self, other: &dyn GameObject) -> bool {
        // Use base validation - money collection doesn't require additional restrictions
        self.base_crate.is_valid_to_execute(other)
    }
}

impl CollideModule for MoneyCrateCollide {
    fn on_collide(
        &mut self,
        other: Option<&dyn GameObject>,
        _loc: &Coord3D,
        _normal: &Coord3D,
    ) -> Result<(), CollisionError> {
        let Some(other_obj) = other else {
            return Ok(());
        };

        if !self.base_crate.is_valid_to_execute(other_obj) {
            return Ok(());
        }

        let success = self.execute_crate_behavior(other_obj)?;
        self.base_crate
            .finish_execution_attempt(other_obj, success)?;

        Ok(())
    }

    fn would_like_to_collide_with(&self, other: &dyn GameObject) -> bool {
        CrateCollideBehavior::is_valid_to_execute(self, other)
    }
}

/// Factory for creating MoneyCrateCollide modules
pub struct MoneyCrateCollideFactory;

impl MoneyCrateCollideFactory {
    pub fn create(object_id: ObjectId, money_amount: u32) -> MoneyCrateCollide {
        let data = MoneyCrateCollideModuleData::new().with_money_amount(money_amount);
        MoneyCrateCollide::new(object_id, ModuleDataHandle::new(CrateCollideDataAdapter::new(data)))
    }

    pub fn create_with_config(
        object_id: ObjectId,
        config: MoneyCrateCollideModuleData,
    ) -> MoneyCrateCollide {
        MoneyCrateCollide::new(object_id, ModuleDataHandle::new(CrateCollideDataAdapter::new(config)))
    }

    pub fn create_with_upgrades(
        object_id: ObjectId,
        base_amount: u32,
        upgrades: Vec<UpgradePair>,
    ) -> MoneyCrateCollide {
        let data = MoneyCrateCollideModuleData::new()
            .with_money_amount(base_amount)
            .with_upgrade_boosts(upgrades);
        MoneyCrateCollide::new(object_id, ModuleDataHandle::new(CrateCollideDataAdapter::new(data)))
    }

    pub fn create_small_money_crate(object_id: ObjectId) -> MoneyCrateCollide {
        Self::create(object_id, 100)
    }

    pub fn create_medium_money_crate(object_id: ObjectId) -> MoneyCrateCollide {
        Self::create(object_id, 500)
    }

    pub fn create_large_money_crate(object_id: ObjectId) -> MoneyCrateCollide {
        Self::create(object_id, 1000)
    }

    pub fn create_salvage_money_crate(object_id: ObjectId) -> MoneyCrateCollide {
        let upgrades = vec![
            UpgradePair::new("Salvage".to_string(), 25),
            UpgradePair::new("CashBounty".to_string(), 50),
        ];
        Self::create_with_upgrades(object_id, 200, upgrades)
    }
}

// Mock-based tests removed to avoid mocks in fidelity-critical code.

#[cfg(test)]
mod tests {
    use super::*;
    use crate::object::Object;
    use crate::player::{Player, PlayerArcExt, player_list};
    use crate::upgrade::{UpgradeStatus, center::with_upgrade_center_mut};
    use std::sync::RwLock;

    #[test]
    fn module_reads_live_admitted_money_data() {
        let handle = ModuleDataHandle::new(CrateCollideDataAdapter::new(
            MoneyCrateCollideModuleData::new().with_money_amount(100),
        ));
        let module = MoneyCrateCollide::new(1, handle.clone());
        {
            let mut data = handle.write();
            let any: &mut dyn std::any::Any = &mut *data;
            any.downcast_mut::<CrateCollideDataAdapter<MoneyCrateCollideModuleData>>()
                .unwrap()
                .data
                .money_provided = 250;
        }
        assert_eq!(module.get_module_data().money_provided, 250);
    }

    #[test]
    fn money_audio_binds_to_collector_object_like_cpp() {
        let collector = Arc::new(RwLock::new(Object::new_test(12_345, 100.0)));

        let world = crate::system::engine_stores::new_world_services();
        let event = MoneyCrateCollide::money_audio_event_for(&TheAudio::of(&world), &collector);

        assert_eq!(event.object_id, 12_345);
        assert!(event.position.is_none());
    }

    #[test]
    fn completed_boost_selection_stops_at_first_match_like_cpp() {
        let first_upgrade = "MoneyCrateFirstMatchBoost";
        let second_upgrade = "MoneyCrateSecondMatchBoost";
        let (first_template, second_template) = with_upgrade_center_mut(|center| {
            (
                center.new_upgrade(first_upgrade.into()),
                center.new_upgrade(second_upgrade.into()),
            )
        });

        let crate_module = MoneyCrateCollideFactory::create_with_upgrades(
            1,
            200,
            vec![
                UpgradePair::new(first_upgrade.to_string(), 25),
                UpgradePair::new(second_upgrade.to_string(), 50),
            ],
        );

        {
            let player = Arc::new(RwLock::new(Player::new(0)));
            player.add_upgrade(&first_template, UpgradeStatus::Complete, None);
            player.add_upgrade(&second_template, UpgradeStatus::Complete, None);

            let __player_list_arc = player_list();
        let mut players = __player_list_arc.write().expect("player list write");
            players.clear();
            players.add_player(player);
        }

        assert_eq!(
            crate_module
                .calculate_total_money_for_player(PlayerId(0))
                .expect("money calculates"),
            225
        );

        {
            let player = Arc::new(RwLock::new(Player::new(0)));
            player.add_upgrade(&second_template, UpgradeStatus::Complete, None);

            let __player_list_arc = player_list();
        let mut players = __player_list_arc.write().expect("player list write");
            players.clear();
            players.add_player(player);
        }

        assert_eq!(
            crate_module
                .calculate_total_money_for_player(PlayerId(0))
                .expect("money calculates"),
            200,
            "C++ MoneyCrateCollide.cpp:60-63 static UpgradeTemplate lookup only tests the first UpgradeBoost row"
        );
    }

    #[test]
    fn money_crate_parse_from_ini_preserves_cpp_fields() {
        let mut data = MoneyCrateCollideModuleData::default();
        let mut ini = INI::new();
        ini.with_inline_source(
            "MoneyProvided = 750\n\
             UpgradedBoost = UpgradeType:UpgradeSupplyLines Boost:125\n\
             ExecuteAnimationTime = 2.25\n\
             RequiredKindOf = VEHICLE|INFANTRY\n\
             End\n",
            |ini| data.parse_from_ini(ini),
        )
        .expect("money crate ini parses");

        assert_eq!(data.money_provided, 750);
        assert_eq!(data.upgrade_boosts.len(), 1);
        assert_eq!(data.upgrade_boosts[0].upgrade_type, "UpgradeSupplyLines");
        assert_eq!(data.upgrade_boosts[0].amount, 125);
        assert!((data.base.execute_animation_display_time_seconds - 2.25).abs() < f32::EPSILON);
        assert_ne!(data.base.required_kind_of & (KindOf::Vehicle.cpp_mask()), 0);
        assert_ne!(
            data.base.required_kind_of & (KindOf::Infantry.cpp_mask()),
            0
        );
    }
}

impl game_engine::common::system::Snapshotable for MoneyCrateCollide {
    fn crc(&self, xfer: &mut dyn game_engine::common::system::Xfer) -> Result<(), String> {
        self.base_crate.crc(xfer)
    }

    fn xfer(&mut self, xfer: &mut dyn game_engine::common::system::Xfer) -> Result<(), String> {
        // C++ parity: versioned xfer entry point (current version 1).
        let mut version: u8 = 1;
        xfer.xfer_version(&mut version, 1)
            .map_err(|err| err.to_string())?;
        self.base_crate.xfer(xfer)
    }

    fn load_post_process(&mut self) -> Result<(), String> {
        self.base_crate.load_post_process()
    }
}
