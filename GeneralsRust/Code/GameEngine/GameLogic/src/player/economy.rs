use super::*;

impl Player {

    pub(crate) fn get_handicap(&self) -> &PlayerHandicap {
        &self.handicap
    }

    pub fn apply_handicap_from_dict(&mut self, dict: &crate::common::Dict) {
        self.handicap.read_from_dict(dict);
    }

    pub fn get_money_mut(&mut self) -> PlayerMoneyMut<'_> {
        PlayerMoneyMut::new(self)
    }

    pub fn get_energy(&self) -> &PlayerEnergy {
        &self.energy
    }

    /// Called when power brown-out state changes for this player
    /// Brown-out occurs when power consumption exceeds production
    /// Matches C++ Player::onPowerBrownOutChange
    pub(crate) fn on_power_brown_out_change(&mut self, is_brown_out: bool) -> Result<(), GameError> {
        self.set_brownout_radar(is_brown_out);
        Self::apply_power_brownout_to_owned_objects(self.player_index, is_brown_out);
        Ok(())
    }

    pub(super) fn set_brownout_radar(&mut self, is_brown_out: bool) {
        self.radar_disabled = is_brown_out;
    }

    /// Execute the object phase of C++ Player::onPowerBrownOutChange.
    /// The driving callback must release its player borrow first: disabling an
    /// object may look up its player and notify radar or power modules.
    pub(super) fn apply_power_brownout_to_owned_objects(
        player_index: PlayerIndex,
        is_brown_out: bool,
    ) {
        Self::apply_power_brownout_in_object_manager(
            &get_object_manager(), player_index, is_brown_out,
        );
    }

    pub(super) fn apply_power_brownout_in_object_manager(
        manager: &std::sync::RwLock<crate::object_manager::ObjectManager>,
        player_index: PlayerIndex,
        is_brown_out: bool,
    ) {
        let object_ids = manager
            .read()
            .ok()
            .map(|manager| manager.get_objects_owned_by_player(player_index as UnsignedInt))
            .unwrap_or_default();
        for object_id in object_ids {
            // Resolve each live object in order, rather than retaining future
            // objects that a preceding module callback might destroy.
            let object = manager.read().ok().and_then(|manager| {
                manager
                    .get_object(object_id)
                    .and_then(|slot| slot.read().ok().and_then(|instance| instance.base_object()))
            });
            let Some(object) = object else {
                continue;
            };
            let Ok(mut object) = object.write() else {
                continue;
            };
            Self::apply_brownout_to_powered_object(&mut object, is_brown_out);
        }
    }

    pub(crate) fn apply_brownout_to_powered_object(object: &mut Object, is_brown_out: bool) {
        if !object.is_kind_of(KindOf::Powered) {
            return;
        }
        if is_brown_out {
            object.set_disabled(DisabledType::DisabledUnderpowered);
        } else {
            object.clear_disabled(DisabledType::DisabledUnderpowered);
        }
    }

    pub fn get_player_color(&self) -> Color {
        self.color
    }

    pub(crate) fn get_player_night_color(&self) -> Color {
        self.night_color
    }

    pub(crate) fn get_player_type(&self) -> PlayerType {
        self.player_type
    }

    pub fn set_player_type(&mut self, player_type: PlayerType, skirmish: Bool) {
        self.player_type = player_type;
        self.is_skirmish_ai = match player_type {
            PlayerType::Computer => skirmish,
            _ => false,
        };
    }

    pub fn get_player_index(&self) -> PlayerIndex {
        self.player_index
    }

    /// Return a bitmask that is unique to this player
    pub(crate) fn get_player_mask(&self) -> PlayerMaskType {
        PlayerMaskType::from_bits_truncate(1 << self.player_index)
    }

    pub(crate) fn get_player_difficulty(&self) -> GameDifficulty {
        self.difficulty
    }

    pub fn set_difficulty(&mut self, difficulty: GameDifficulty) {
        self.difficulty = difficulty;
    }

    /// Check if player has the given science
    pub(crate) fn has_science(&self, science: ScienceType) -> Bool {
        science != SCIENCE_INVALID && self.sciences.contains(&science)
    }

    /// Check if science is disabled
    pub fn is_science_disabled(&self, science: ScienceType) -> Bool {
        science != SCIENCE_INVALID && self.sciences_disabled.contains(&science)
    }

    /// Check if science is hidden
    pub fn is_science_hidden(&self, science: ScienceType) -> Bool {
        science != SCIENCE_INVALID && self.sciences_hidden.contains(&science)
    }

    pub(super) fn lookup_production_change(
        map: &HashMap<String, Real>,
        template_name: &str,
    ) -> Real {
        map.get(template_name).copied().unwrap_or(0.0)
    }

    /// Production cost change percent for this template name (matches C++ Player::getProductionCostChangePercent).
    pub(crate) fn get_production_cost_change_percent(&self, template_name: &str) -> Real {
        let Some(template) = self.player_template.as_ref() else {
            return 0.0;
        };

        Self::lookup_production_change(&template.production_cost_changes, template_name)
    }

    /// Get production cost change based on KindOf mask (matches C++ Player::getProductionCostChangeBasedOnKindOf)
    pub(crate) fn get_production_cost_change_based_on_kind_of(&self, kind_of: KindOfMaskType) -> Real {
        let mut result: Real = 1.0;
        for entry in &self.kind_of_percent_production_change_list {
            // C++ TEST_KINDOFMASK_MULTI requires every authored bit.
            if kind_of & entry.kind_of == entry.kind_of {
                result *= 1.0 + entry.percent;
            }
        }
        result
    }

    /// Adjust power production/consumption (matches C++ Energy::adjustPower).
    pub(crate) fn adjust_power(&mut self, power_delta: Int, adding: Bool) {
        self.energy.adjust_power(power_delta, adding);
        let _ = self.on_power_brown_out_change(!self.energy.has_sufficient_power());
    }

    /// Radar management
    pub(crate) fn add_radar(&mut self, disable_proof: Bool) {
        self.radar_count += 1;
        if disable_proof {
            self.disable_proof_radar_count += 1;
        }
    }

    pub(crate) fn remove_radar(&mut self, disable_proof: Bool) {
        // C++ Player.cpp:3159-3163: assert total, then decrement signed counts.
        debug_assert!(
            self.radar_count > 0,
            "removeRadar: player radar count must be positive"
        );
        self.radar_count -= 1;
        if disable_proof {
            self.disable_proof_radar_count -= 1;
        }
    }

    pub(crate) fn has_radar(&self) -> Bool {
        // C++ Player.cpp:3207-3213: disable-proof radar bypasses the restriction.
        if self.radar_disabled && self.disable_proof_radar_count == 0 {
            return false;
        }
        self.radar_count > 0
    }

    /// Player state checks
    pub(crate) fn is_local_player(&self) -> Bool {
        let __player_list_arc = player_list();
        let Ok(list) = __player_list_arc.read() else {
            return false;
        };
        list.get_local_player_index() == self.player_index
    }

    pub(crate) fn is_player_observer(&self) -> Bool {
        self.is_observer
    }

    pub(crate) fn is_player_dead(&self) -> Bool {
        self.is_player_dead
    }

    /// Check if player is defeated
    /// Matches C++ Player::isDefeated
    pub(crate) fn is_defeated(&self) -> Bool {
        self.is_player_dead
    }

    pub(crate) fn is_player_active(&self) -> Bool {
        !self.is_player_dead && !self.is_observer
    }

    pub(crate) fn get_score_keeper_mut(&mut self) -> &mut ScoreKeeper {
        &mut self.score_keeper
    }
}
