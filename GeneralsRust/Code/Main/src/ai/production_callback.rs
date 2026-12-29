//! Synchronous factory delivery to the AI owned by the producing match.
//! C++ AIPlayer.cpp:1024-1120; ProductionUpdate.cpp:815 precedes Create callbacks.
use super::*;

use crate::{lock_factory, read_or_recover, write_or_recover};

/// Owned continuation for the one matching work order. No world/store borrow
/// survives into unit commands, and the AI remains discoverable during callbacks.
struct Delivery {
    queue: usize,
    order: usize,
    team_id: Option<u32>,
    team_name: String,
    home: Option<Vec3>,
    resource_gatherer: bool,
}

impl AIPlayer {
    fn prepare_delivery(
        &self,
        factory: ObjectId,
        unit: &Object,
        matches_template: impl Fn(&str, &str) -> bool,
    ) -> Option<Delivery> {
        for (queue, team) in self.team_queue.iter().enumerate() {
            for (order, work) in team.work_orders.iter().enumerate() {
                // C++ AIPlayer.cpp:1024-1075 matches ThingTemplate::isEquivalentTo,
                // so a produced BuildVariation of the ordered template counts.
                if work.factory_id != Some(factory)
                    || work.num_completed >= work.num_required
                    || !matches_template(&work.template_name, &unit.identity.template_name)
                {
                    continue;
                }
                let (team_name, home) = {
                    let factory = lock_factory(&self.team_factory);
                    let destination = team.team_id.and_then(|id| factory.instances().find_by_id(id));
                    let name = destination
                        .as_ref()
                        .map(|team| read_or_recover(team).get_name().to_string())
                        .unwrap_or_else(|| team.name.clone());
                    let home = destination
                        .and_then(|_| factory.find_team_prototype(&name))
                        .filter(|prototype| prototype.has_home_location())
                        .map(|prototype| {
                            let home = prototype.home_location();
                            Vec3::new(home.x, home.z, home.y)
                        });
                    (name, home)
                };
                return Some(Delivery {
                    queue,
                    order,
                    team_id: team.team_id,
                    team_name,
                    home,
                    resource_gatherer: work.is_resource_gatherer,
                });
            }
        }
        None
    }
}

impl GameLogic {
    /// C++ AIPlayer::onStructureProduced resets both scheduling delays before
    /// looking for the exact bound BuildList entry. This is a synchronous owner
    /// operation, not a later economic poll or a Core registry notification.
    #[cfg(test)]
    pub(crate) fn notify_owned_ai_structure_produced(&mut self, structure: ObjectId) {
        self.notify_owned_ai_structure_produced_with_engine(structure, None);
    }

    #[cfg(test)]
    pub(crate) fn notify_owned_ai_structure_produced_with_engine(
        &mut self,
        structure: ObjectId,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
    ) {
        self.notify_owned_ai_structure_produced_with_effects(
            structure,
            interpreter,
            &mut Default::default(),
        );
    }

    pub(crate) fn notify_owned_ai_structure_produced_with_effects(
        &mut self,
        structure: ObjectId,
        interpreter: Option<crate::game_logic::ScriptExecution<'_>>,
        ui: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) {
        let Some(object) = self.host_object(structure) else {
            return;
        };
        let Some(owner) = self.player_owner_for_host_object(object) else {
            return;
        };
        // CPP AIPlayer.cpp128-157: an unmatched completion may be the exact
        // successor of a pad-bound rebuild hole. Resolve identity before the
        // mutable AI borrow; never guess from position or template alone.
        let rebuilt_pad = self.behavior.ai_manager.ai_players.get(&owner).and_then(|ai| {
            ai.building_queue.iter().position(|pad| {
                self.definitions.templates
                    .get(&pad.template_name)
                    .is_some_and(|plan| plan.is_equivalent_to(&object.thing().template))
                    && pad
                        .object_id
                        .and_then(|hole| self.host_object(hole))
                        .is_some_and(|hole| {
                            hole.life.rebuild_hole.present
                                && hole.life.rebuild_hole.reconstructing_id == Some(structure)
                        })
            })
        });
        let completion = {
            let Some(ai) = self.behavior.ai_manager.ai_players.get_mut(&owner) else {
                return;
            };
            ai.wake_team_queue();
            if let Some(timing) = ai.ordinary_timing.as_mut() {
                timing.build_delay = 0;
            } else {
                ai.next_building_time = 0.0;
            }
            let Some(building) = ai
                .building_queue
                .iter_mut()
                .find(|building| building.object_id == Some(structure))
            else {
                if let Some(index) = rebuilt_pad {
                    ai.building_queue[index].object_id = Some(structure);
                    if let Some(ordinary) = &mut ai.building_queue[index].ordinary {
                        ordinary.under_construction = false;
                    }
                }
                // Original rebound branch does not replay map properties,
                // attached scripts, upgrades, or supply bookkeeping.
                return;
            };
            building.is_built = true;
            if let Some(ordinary) = &mut building.ordinary {
                ordinary.under_construction = false;
            }
            building.completion.clone()
        };
        if let Some(completion) = completion {
            if let Some(object) = self.host_object_mut(structure) {
                object.identity.name = completion.name;
                object.set_initial_health_percent(completion.health_percent);
                object.set_script_unsellable(completion.unsellable);
            }
            self.set_object_under_construction_with_effects(structure, false, ui);
            if let Some(object) = self.host_object_mut(structure) {
                object.status.reconstructing = false;
            }
            self.apply_researched_player_upgrades_to_object_with_effects(structure, ui);
            // CPP AIPlayer.cpp117/465: cache admission follows upgrade recheck
            // and precedes the attached immediate object script.
            self.add_receiving_named_script_object(structure);
            if let Some(engine) = interpreter {
                self.run_object_script_with_effects(engine, &completion.script, structure, ui);
            } else {
                self.run_owned_object_script_with_effects(&completion.script, structure, ui);
            }
        }
        self.check_owned_ai_completed_supply_structure(owner, structure);
    }

    /// C++ AIPlayer::checkForSupplyCenter runs after the attached script.
    pub(crate) fn check_owned_ai_completed_supply_structure(
        &mut self,
        owner: u32,
        structure: ObjectId,
    ) {
        if !self.host_object(structure).is_some_and(|object| {
            object.thing().template.docking.dock_kind == crate::game_logic::DockKind::SupplyCenter
        }) {
            return;
        }
        // C++ AIPlayer.cpp:176-191 compares SideInfo::m_side == m_player->getSide().
        let live_side = self
            .player_template_identity(owner)
            .and_then(|identity| {
                crate::game_logic::host_faction_skirmish::find_player_template_info(
                    &identity.template_name,
                )
                .map(|residual| residual.side.to_string())
            })
            .or_else(|| {
                self.resolved_player_template(owner)
                    .map(|template| template.get_side().to_string())
                    .filter(|side| !side.is_empty())
            });
        let Some(ai) = self.behavior.ai_manager.ai_players.get_mut(&owner) else {
            return;
        };
        let side = live_side.or_else(|| ai.side_info_name().map(str::to_string));
        let desired = self.definitions.map_definitions.ai_definitions.data()
            .side_info
            .iter()
            .filter(|info| side.as_deref().is_some_and(|side| info.side.eq_ignore_ascii_case(side)))
            .last()
            .map_or(0, |info| match ai.difficulty {
                AIDifficulty::Easy => info.easy,
                AIDifficulty::Medium => info.normal,
                AIDifficulty::Hard => info.hard,
            })
            .wrapping_add(1);
        if let Some(building) = ai.building_queue.iter_mut()
            .find(|building| building.object_id == Some(structure))
        {
            building.supply_building = true;
            building.current_gatherers = -1;
            building.desired_gatherers = desired;
        }
    }

    /// Deliver exactly one factory exit at the original synchronous callback
    /// point. A missing factory is C++'s null-factory startup case.
    #[cfg(test)]
    pub(crate) fn notify_owned_ai_unit_produced(
        &mut self,
        factory_id: ObjectId,
        unit_id: ObjectId,
    ) -> generals_sim::GameLogicResult<()> {
        self.notify_owned_ai_unit_produced_with_effects(
            factory_id,
            unit_id,
            &mut Default::default(),
        )
    }

    pub(crate) fn notify_owned_ai_unit_produced_with_effects(
        &mut self,
        factory_id: ObjectId,
        unit_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        let assets = effects.pristine_bones;
        self.deliver_owned_ai_unit_with_dock(factory_id, unit_id, effects, |world, unit, center| {
            world.unit_command_ai_dock_supply_center(unit, center, assets);
        })
    }

    fn deliver_owned_ai_unit_with_dock(
        &mut self,
        factory_id: ObjectId,
        unit_id: ObjectId,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
        mut dock: impl FnMut(&mut GameLogic, ObjectId, ObjectId),
    ) -> generals_sim::GameLogicResult<()> {
        let Some(factory) = self.host_object(factory_id) else {
            return Ok(());
        };
        let Some(owner) = self.player_owner_for_host_object(factory) else {
            return Ok(());
        };
        let Some(unit) = self.host_object(unit_id) else {
            return Ok(());
        };
        if self.player_owner_for_host_object(unit) != Some(owner) {
            return Ok(());
        }
        let Some(ai) = self.behavior.ai_manager.ai_players.get(&owner) else {
            return Ok(());
        };
        let templates = &self.definitions.templates;
        let delivery = ai.prepare_delivery(factory_id, unit, |work_name, unit_name| {
            unit_name.eq_ignore_ascii_case(work_name)
                || match (templates.get(work_name), templates.get(unit_name)) {
                    (Some(ordered), Some(produced)) => ordered.is_equivalent_to(produced),
                    _ => false,
                }
        });
        let dozer = unit.is_kind_of(KindOf::Dozer);
        let collector = unit.is_resource_collector();
        let unit_position = unit.get_position();
        let exit_goal = unit.movement.target_position.unwrap_or(unit_position);
        let now = self.get_frame() as f32 / LOGIC_FRAMES_PER_SECOND;

        // Mutate only this player's owned queue, then release the borrow before
        // issuing synchronous host effects. No polling or object removal.
        let ai = self
            .behavior.ai_manager
            .ai_players
            .get_mut(&owner)
            .expect("resolved owned AI");
        if let Some(delivery) = &delivery {
            let team = &mut ai.team_queue[delivery.queue];
            let order = &mut team.work_orders[delivery.order];
            order.num_completed += 1;
            order.queued_count = order.queued_count.saturating_sub(1);
            order.observed_unit_ids.push(unit_id);
            order.factory_id = None;
            if team.reinforcement {
                team.reinforcement_id = Some(unit_id);
            }
        }
        let resource_gatherer = collector && delivery.as_ref().is_some_and(|d| d.resource_gatherer);
        if !resource_gatherer && dozer {
            if ai.dozer_queued_for_repair {
                ai.repair_dozer = Some(unit_id);
                ai.repair_dozer_origin = unit_position;
                ai.dozer_queued_for_repair = false;
            } else if let Some(timing) = ai.ordinary_timing.as_mut() {
                timing.build_delay = 0;
                timing.structure_timer = 1;
            } else {
                // Skirmish's deadline makes the next logic frame eligible.
                ai.next_building_time = now + 1.0 / LOGIC_FRAMES_PER_SECOND;
            }
        }
        ai.wake_team_queue();

        if let Some(delivery) = delivery {
            if let Some(team_id) = delivery.team_id {
                {
                    let team_factory = &self
                        .behavior.ai_manager
                        .ai_players
                        .get(&owner)
                        .expect("owned AI remains installed during production callback")
                        .team_factory;
                    let factory = lock_factory(team_factory);
                    for team in factory.instances().snapshot() {
                        let mut team = write_or_recover(&team);
                        if team.get_id() == team_id {
                            team.add_member(unit_id.0);
                        } else {
                            team.remove_member(unit_id.0);
                        }
                    }
                }
                // C++ Object::setTeam also retargets m_team, which the Object
                // destructor later unlinks from (Object.cpp:806).
                if let Some(unit) = self.host_object_mut(unit_id) {
                    unit.identity.team_instance_name = delivery.team_name;
                    unit.identity.team_instance_id = Some(team_id);
                }
            }
            if let Some(home) = delivery.home {
                self.follow_ai_production_home_path(unit_id, &[exit_goal, home]);
            }
            if collector {
                if let Some(unit) = self.host_object_mut(unit_id) {
                    unit.work.supply.force_pending = delivery.resource_gatherer;
                }
                if delivery.resource_gatherer {
                    // BuildList is the player's ordered ledger. Increment and
                    // issue each player-origin dock before visiting the next
                    // row; a missing object never consumes a slot.
                    let mut index = 0;
                    loop {
                        let candidate = self.behavior.ai_manager.ai_players[&owner]
                            .building_queue.get(index)
                            .map(|row| (row.supply_building, row.desired_gatherers,
                                        row.current_gatherers, row.object_id));
                        let Some((supply, desired, current, object_id)) = candidate else {
                            break;
                        };
                        index += 1;
                        let Some(center) = object_id else { continue };
                        if !supply || desired <= 0 || desired <= current
                            || self.host_object(center).is_none()
                        {
                            continue;
                        }
                        let Some(row) = self
                            .behavior.ai_manager
                            .ai_players
                            .get_mut(&owner)
                            .and_then(|ai| ai.building_queue.get_mut(index - 1))
                        else {
                            break;
                        };
                        row.current_gatherers += 1;
                        dock(self, unit_id, center);
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
