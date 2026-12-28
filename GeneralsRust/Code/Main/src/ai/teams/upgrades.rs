//! `do_upgrades_and_skills`, SkillSet science selection/purchasing, and upgrade producer lookup.

use super::*;
use game_engine::common::system::upgrade::UpgradeType;

impl AIPlayer {
    /// C++ `AIPlayer::doUpgradesAndSkills` (AIPlayer.cpp:2908) spends science
    /// points from an `AISideInfo` SkillSet.
    #[cfg(test)]
    pub(in super::super) fn do_upgrades_and_skills(&mut self, game_logic: &mut GameLogic) {
        game_logic.with_own_services_mut(|game_logic| {

            let ai_data = AiDataView::from_world(game_logic);
            self.do_upgrades_and_skills_with_ai_data(game_logic, &ai_data);
    
        })
    }

    #[cfg(test)]
    pub(in super::super) fn do_upgrades_and_skills_with_ai_data(
        &mut self,
        game_logic: &mut GameLogic,
        ai_data: &AiDataView,
    ) {
        // C++ AIPlayer.cpp:2910-2912 — can't do updates on the first few frames.
        if game_logic.get_frame() < 2 {
            return;
        }
        self.try_purchase_skillset_science_with_ai_data(game_logic, ai_data);
    }

    /// Retail `AIData.ini` `SideInfo` SkillSet1–5 sciences for the live team.
    pub(in super::super) fn side_skillsets(&self) -> [&'static [&'static str]; 5] {
        match self.team {
            Team::USA => [
                &[
                    "SCIENCE_PaladinTank",
                    "SCIENCE_StealthFighter",
                    "SCIENCE_A10ThunderboltMissileStrike1",
                    "SCIENCE_A10ThunderboltMissileStrike2",
                    "SCIENCE_A10ThunderboltMissileStrike3",
                    "SCIENCE_SpectreGunshipSolo",
                    "SCIENCE_DaisyCutter",
                ],
                &[
                    "SCIENCE_PaladinTank",
                    "SCIENCE_StealthFighter",
                    "SCIENCE_Paradrop1",
                    "SCIENCE_Paradrop2",
                    "SCIENCE_Paradrop3",
                    "SCIENCE_SpyDrone",
                    "SCIENCE_DaisyCutter",
                ],
                &[
                    "SCIENCE_Pathfinder",
                    "SCIENCE_StealthFighter",
                    "SCIENCE_A10ThunderboltMissileStrike1",
                    "SCIENCE_A10ThunderboltMissileStrike2",
                    "SCIENCE_A10ThunderboltMissileStrike3",
                    "SCIENCE_LeafletDrop",
                    "SCIENCE_DaisyCutter",
                ],
                &[
                    "SCIENCE_PaladinTank",
                    "SCIENCE_Pathfinder",
                    "SCIENCE_Paradrop1",
                    "SCIENCE_Paradrop2",
                    "SCIENCE_Paradrop3",
                    "SCIENCE_SpyDrone",
                    "SCIENCE_DaisyCutter",
                ],
                &[
                    "SCIENCE_PaladinTank",
                    "SCIENCE_StealthFighter",
                    "SCIENCE_A10ThunderboltMissileStrike1",
                    "SCIENCE_A10ThunderboltMissileStrike2",
                    "SCIENCE_A10ThunderboltMissileStrike3",
                    "SCIENCE_SpectreGunshipSolo",
                    "SCIENCE_DaisyCutter",
                ],
            ],
            Team::China => [
                &[
                    "SCIENCE_NukeLauncher",
                    "SCIENCE_ArtilleryTraining",
                    "SCIENCE_ClusterMines",
                    "SCIENCE_ArtilleryBarrage1",
                    "SCIENCE_ArtilleryBarrage2",
                    "SCIENCE_ArtilleryBarrage3",
                    "SCIENCE_EMPPulse",
                ],
                &[
                    "SCIENCE_RedGuardTraining",
                    "SCIENCE_BattlemasterTraining",
                    "SCIENCE_ClusterMines",
                    "SCIENCE_ArtilleryBarrage1",
                    "SCIENCE_ArtilleryBarrage2",
                    "SCIENCE_ArtilleryBarrage3",
                    "SCIENCE_EMPPulse",
                ],
                &[
                    "SCIENCE_NukeLauncher",
                    "SCIENCE_RedGuardTraining",
                    "SCIENCE_ClusterMines",
                    "SCIENCE_ArtilleryBarrage1",
                    "SCIENCE_ArtilleryBarrage2",
                    "SCIENCE_ArtilleryBarrage3",
                    "SCIENCE_CarpetBomb",
                ],
                &[
                    "SCIENCE_BattlemasterTraining",
                    "SCIENCE_ArtilleryTraining",
                    "SCIENCE_ClusterMines",
                    "SCIENCE_ArtilleryBarrage1",
                    "SCIENCE_ArtilleryBarrage2",
                    "SCIENCE_ArtilleryBarrage3",
                    "SCIENCE_EMPPulse",
                ],
                &[
                    "SCIENCE_NukeLauncher",
                    "SCIENCE_ArtilleryTraining",
                    "SCIENCE_ClusterMines",
                    "SCIENCE_ArtilleryBarrage1",
                    "SCIENCE_ArtilleryBarrage2",
                    "SCIENCE_ArtilleryBarrage3",
                    "SCIENCE_EMPPulse",
                ],
            ],
            Team::GLA => [
                &[
                    "SCIENCE_ScudLauncher",
                    "SCIENCE_CashBounty1",
                    "SCIENCE_CashBounty2",
                    "SCIENCE_CashBounty3",
                    "SCIENCE_SneakAttack",
                    "SCIENCE_GPSScrambler",
                    "SCIENCE_AnthraxBomb",
                ],
                &[
                    "SCIENCE_ScudLauncher",
                    "SCIENCE_RebelAmbush1",
                    "SCIENCE_RebelAmbush2",
                    "SCIENCE_RebelAmbush3",
                    "SCIENCE_SneakAttack",
                    "SCIENCE_GPSScrambler",
                    "SCIENCE_AnthraxBomb",
                ],
                &[
                    "SCIENCE_TechnicalTraining",
                    "SCIENCE_CashBounty1",
                    "SCIENCE_CashBounty2",
                    "SCIENCE_CashBounty3",
                    "SCIENCE_SneakAttack",
                    "SCIENCE_GPSScrambler",
                    "SCIENCE_AnthraxBomb",
                ],
                &[
                    "SCIENCE_ScudLauncher",
                    "SCIENCE_CashBounty1",
                    "SCIENCE_RebelAmbush1",
                    "SCIENCE_RebelAmbush2",
                    "SCIENCE_SneakAttack",
                    "SCIENCE_GPSScrambler",
                    "SCIENCE_AnthraxBomb",
                ],
                &[
                    "SCIENCE_ScudLauncher",
                    "SCIENCE_RebelAmbush1",
                    "SCIENCE_RebelAmbush2",
                    "SCIENCE_RebelAmbush3",
                    "SCIENCE_SneakAttack",
                    "SCIENCE_GPSScrambler",
                    "SCIENCE_AnthraxBomb",
                ],
            ],
            _ => [&[][..], &[], &[], &[], &[]],
        }
    }

    /// C++ `AIPlayer::selectSkillset`.
    pub fn select_skillset(&mut self, skillset: i32) {
        self.skillset_selector = skillset;
    }

    /// C++ `AIPlayer::m_skillsetSelector` after `selectSkillset`.
    pub fn selected_skillset(&self) -> i32 {
        self.skillset_selector
    }

    #[cfg(test)]
    pub(in super::super) fn try_purchase_skillset_science(&mut self, game_logic: &mut GameLogic) {
        let ai_data = AiDataView::from_world(game_logic);
        self.try_purchase_skillset_science_with_ai_data(game_logic, &ai_data);
    }

    #[cfg(test)]
    pub(in super::super) fn try_purchase_skillset_science_with_ai_data(
        &mut self,
        game_logic: &mut GameLogic,
        ai_data: &AiDataView,
    ) {
        let candidates = self.prepare_skillset_sciences(game_logic, ai_data);
        for name in candidates {
            Self::purchase_skillset_science(game_logic, self.player_id, &name);
        }
    }

    pub(in super::super) fn prepare_skillset_sciences(
        &mut self,
        game_logic: &GameLogic,
        ai_data: &AiDataView,
    ) -> Vec<String> {
        let points = game_logic
            .get_player(self.player_id)
            .map(|p| p.science_purchase_points)
            .unwrap_or(0);
        if points <= 0 {
            return Vec::new();
        }
        let sets = self.live_side_skillsets_with_ai_data(game_logic, ai_data);
        if self.skillset_selector == INVALID_SKILLSET_SELECTION {
            let mut limit = 0i32;
            if !sets[1].is_empty() {
                limit = 1;
                if !sets[2].is_empty() {
                    limit = 2;
                    if !sets[3].is_empty() {
                        limit = 3;
                        if !sets[4].is_empty() {
                            limit = 4;
                        }
                    }
                }
            }
            // C++ AIPlayer.cpp:2944-2948 — only AISkirmishPlayer randomizes,
            // drawing once from GameLogicRandomValue(0, limit).
            // Campaign/script AIPlayer always buys SkillSet1 (selector 0).
            if self.receiving_is_skirmish_ai(game_logic) {
                self.skillset_selector = AiWorldView::new(game_logic).logic_random_next_int(0, limit);
            } else {
                self.skillset_selector = 0;
            }
        }
        let idx = self.skillset_selector.clamp(0, 4) as usize;
        sets[idx].clone()
    }

    pub(in super::super) fn purchase_skillset_science(world: &mut GameLogic, player: u32, name: &str) {
        world.apply_receiving_science_action(player, name, false, None, &mut |_| {});
    }

    pub(in super::super) fn preferred_upgrade_producer_names(upgrade_name: &str) -> &'static [&'static str] {
        let n = upgrade_name.to_ascii_lowercase();
        if n.contains("supplylines") {
            &["AmericaSupplyCenter", "ChinaSupplyCenter", "GLASupplyStash"]
        } else if n.contains("capture") {
            &["AmericaBarracks", "ChinaBarracks", "GLABarracks"]
        } else if n.contains("advancedtraining") {
            &["AmericaStrategyCenter"]
        } else if n.contains("nationalism") {
            &["ChinaPropagandaCenter"]
        } else if n.contains("apbullets") {
            &["GLAPalace"]
        } else {
            &[]
        }
    }

    pub(in super::super) fn building_can_queue_upgrade(
        definitions: Option<
            &game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions,
        >,
        overrides: &generals_sim::command::ControlBarOverrides,
        object: &crate::game_logic::Object,
        upgrade_name: &str,
        upgrade_type: UpgradeType,
    ) -> bool {
        if !object.is_alive() || !object.is_constructed() || object.status.sold {
            return false;
        }
        let Some(building) = object.building_data.as_ref() else {
            return false;
        };
        if building.production_queue.len() >= crate::game_logic::DEFAULT_PRODUCTION_QUEUE_LIMIT {
            return false;
        }
        if upgrade_type == UpgradeType::Object
            && object.refuses_object_upgrade(upgrade_name)
        {
            return false;
        }
        if !crate::game_logic::host_upgrades::object_can_produce_upgrade_receiving(
            definitions,
            overrides,
            object,
            upgrade_name,
        ) {
            return false;
        }

        !building
            .production_queue
            .iter()
            .any(|item| item.is_upgrade() && item.template_name.eq_ignore_ascii_case(upgrade_name))
    }

    /// C++ AIPlayer.cpp:1774–1803 walks the player's live BuildList in order.
    pub(in super::super) fn find_upgrade_producer(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        upgrade_name: &str,
        upgrade_type: UpgradeType,
    ) -> Option<ObjectId> {
        let world = AiWorldView::new(game_logic);
        let definitions = world.upgrade_action_definitions();
        let overrides = world.control_bar_overrides();
        let eligible = |object: &crate::game_logic::Object| {
            world.object_owned_by_player(object, self.player_id)
                && Self::building_can_queue_upgrade(
                    definitions,
                    overrides,
                    object,
                    upgrade_name,
                    upgrade_type,
                )
        };
        if definitions.is_some() {
            return self
                .building_queue
                .iter()
                .filter_map(|pad| pad.object_id)
                .find(|id| {
                    world.host_object(*id).is_some_and(|object| {
                        object.get_template().authors_behavior_module("ProductionUpdate")
                            && eligible(object)
                    })
                });
        }

        // Standalone fixture worlds with no command catalog use the retail
        // producer names as their compatibility definition.
        let preferred = Self::preferred_upgrade_producer_names(upgrade_name);
        world.host_objects().registered().find_map(|(&id, object)| {
            (preferred.iter().any(|name| {
                object.template_name.eq_ignore_ascii_case(name)
                    || object.get_template().name.eq_ignore_ascii_case(name)
            }) && eligible(object))
            .then_some(id)
        })
    }
}
