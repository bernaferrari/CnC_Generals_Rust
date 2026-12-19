//! Split from `ai/ai_player.rs` for module-size parity.
//! Observable AIPlayer behavior is unchanged.

#![allow(unused_imports)]

use super::*;

impl AIPlayer {
    /// Analyze current economic situation
    /// Matches C++ AIPlayer economic analysis
    /// Updates resource tracking, income rates, and economic pressure
    pub(super) fn analyze_economic_situation(&mut self) -> Result<(), AiError> {
        let __player_list_arc = player_list();
        let current_resources = if let Ok(list) = __player_list_arc.read() {
            if let Some(player_arc) = list.get_player(self.player_id as i32) {
                if let Ok(player_guard) = player_arc.read() {
                    let money = player_guard.get_money().get_money();
                    let power = player_guard.get_energy().get_power() as i32;
                    self.economic_state
                        .current_resources
                        .insert("money".to_string(), money);
                    self.economic_state
                        .current_resources
                        .insert("power".to_string(), power);
                    self.economic_state.resource_income_rate.insert(
                        "money".to_string(),
                        player_guard.get_money().get_income_rate(),
                    );
                    self.economic_state.power_shortage = power < 0;
                    self.economic_state.supply_shortage = money < RESOURCES_POOR;
                    self.economic_state.economic_pressure = if money < RESOURCES_POOR {
                        0.8
                    } else if money > RESOURCES_WEALTHY {
                        0.2
                    } else {
                        0.5
                    };
                    money
                } else {
                    self.economic_state
                        .current_resources
                        .get("money")
                        .copied()
                        .unwrap_or(0)
                }
            } else {
                self.economic_state
                    .current_resources
                    .get("money")
                    .copied()
                    .unwrap_or(0)
            }
        } else {
            self.economic_state
                .current_resources
                .get("money")
                .copied()
                .unwrap_or(0)
        };

        // C++ AIPlayer uses TheAI->getAiData() thresholds (retail Wealthy=7000, Poor=2000).
        let ai_store = the_ai();
        let (poor_threshold, wealthy_threshold) = ai_store
            .read()
            .ok()
            .and_then(|ai| {
                Some(&*ai.get_ai_data()).map(|data| {
                    let poor = if data.resources_poor > 0 {
                        data.resources_poor
                    } else {
                        RESOURCES_POOR
                    };
                    let wealthy = if data.resources_wealthy > 0 {
                        data.resources_wealthy
                    } else {
                        RESOURCES_WEALTHY
                    };
                    (poor, wealthy)
                })
            })
            .unwrap_or((RESOURCES_POOR, RESOURCES_WEALTHY));

        // Update strategic decision maker's resource management
        self.strategic_decision_maker.resources.update(
            current_resources,
            wealthy_threshold,
            poor_threshold,
        );

        // Calculate economic pressure based on resources and income
        // High pressure = need more income, low resources
        self.economic_state.economic_pressure = if current_resources < poor_threshold {
            0.9 // Very high pressure - need supply centers urgently
        } else if current_resources < wealthy_threshold {
            0.5 // Moderate pressure - could use more income
        } else {
            0.2 // Low pressure - economy is good
        };

        // Check for supply shortage (count active supply trucks)
        // This would scan player units for KINDOF_HARVESTER
        let active_harvesters = self.count_active_harvesters();
        let desired_harvesters = 3 * self.count_supply_centers(); // 3 per center
        self.economic_state.supply_shortage = active_harvesters < desired_harvesters;

        // Check for power shortage (scan for power plants vs power usage)
        self.economic_state.power_shortage = player_list()
            .read()
            .ok()
            .and_then(|list| list.get_player(self.player_id as i32).cloned())
            .and_then(|player| {
                player
                    .read()
                    .ok()
                    .map(|guard| guard.get_energy().is_low_power())
            })
            .unwrap_or(false);

        Ok(())
    }

    /// Count number of active supply centers
    pub(super) fn count_supply_centers(&self) -> usize {
        // Wave 255: empty dual-world → zero.
        if dual_world_registry_unavailable() {
            return 0;
        }

        let Some(player_arc) = player_list()
            .read()
            .ok()
            .and_then(|list| list.get_player(self.player_id as i32).cloned())
        else {
            return 0;
        };
        let Ok(player_guard) = player_arc.read() else {
            return 0;
        };
        let mut count = 0;
        for obj_id in player_guard.get_all_objects() {
            let is_supply = OBJECT_REGISTRY
                .with_object(obj_id, |obj_guard| {
                    obj_guard.is_kind_of(KindOf::SupplySource)
                        || obj_guard.is_kind_of(KindOf::ResourceNode)
                        || obj_guard.is_kind_of(KindOf::FSSupplyCenter)
                        || obj_guard.is_kind_of(KindOf::FSSupplyDropzone)
                        || obj_guard.is_kind_of(KindOf::Refinery)
                })
                .unwrap_or(false);
            if is_supply {
                count += 1;
            }
        }
        count
    }

    /// Queue structure for construction
    pub(super) fn queue_structure_construction(
        &mut self,
        structure_name: &str,
        location: Coord3D,
        angle: Real,
    ) -> Result<(), AiError> {
        // Add to construction queue
        let priority = ConstructionPriority {
            building_type: structure_name.to_string(),
            priority: 10,
            prerequisites_met: true,
            max_count: None,
            current_count: 0,
            desired_location: Some(location),
            desired_angle: Some(angle),
        };

        self.construction_priorities.push(priority);
        Ok(())
    }

    /// Update construction priorities based on current needs
    pub(super) fn update_construction_priorities(&mut self) -> Result<(), AiError> {
        // Remove completed priorities
        self.construction_priorities.retain(|p| {
            if let Some(max) = p.max_count {
                p.current_count < max
            } else {
                true
            }
        });

        // Sort by priority
        self.construction_priorities.sort_by_key(|p| p.priority);

        Ok(())
    }
}
