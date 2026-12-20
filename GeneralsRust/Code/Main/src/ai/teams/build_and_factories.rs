//! `build_specific_ai_team`, strategy compositions, work-order planning, and factory lookup/readiness.

use super::*;
use generals_sim::team_production::{plan_team_build_work_orders, TeamBuildUnitSpec};

impl AIPlayer {
    /// C++ `AIPlayer::buildSpecificAITeam`.
    pub fn build_specific_ai_team(
        &mut self,
        game_logic: &mut GameLogic,
        team_name: &str,
        priority_build: bool,
    ) -> bool {
        game_logic.with_own_services_mut(|game_logic| {

            let can_build = game_logic
                .get_player(self.player_id)
                .map(|p| p.can_build_units)
                .unwrap_or(true);
            if !can_build {
                return false;
            }

            let proto = {
                let Ok(mut factory) = self.team_factory.lock() else {
                    return false;
                };
                let Some(proto) = factory.find_team_prototype(team_name) else {
                    return false;
                };
                if priority_build && proto.is_singleton() {
                    if let Some(existing) = factory.find_team(team_name) {
                        if existing.read().ok().is_some_and(|eg| eg.has_any_objects()) {
                            return false;
                        }
                    }
                }
                proto
            };

            let execute_actions = proto.get_execute_actions_on_create();
            let production_condition = proto.get_production_condition().to_string();
            drop(proto);

            let orders = self.build_team_work_orders(game_logic, team_name);
            if orders.is_empty() {
                return false;
            }
            // C++ `isPossibleToBuildTeam(proto, false)`: factories must exist;
            // missing money still queues.
            if !self.team_factories_exist(game_logic, &orders) {
                return false;
            }

            let team_id = self
                .team_factory
                .lock()
                .ok()
                .and_then(|mut factory| factory.create_inactive_team(team_name))
                .and_then(|arc| arc.read().ok().map(|t| t.get_id()));

            let mut team = AITeamQueue::new(
                team_name.to_string(),
                orders,
                priority_build,
                game_logic.frame as u32,
            );
            team.team_id = team_id;
            team.execute_actions = execute_actions;
            if priority_build {
                self.team_queue.push_front(team);
            } else {
                self.team_queue.push_back(team);
            }
            // C++ `m_teamDelay = 0` so `queueUnits` retries immediately.
            self.wake_team_queue();
            self.activity_count = self.activity_count.saturating_add(1);

            if execute_actions && !production_condition.is_empty() {
                game_logic.with_script_execution(|engine, world| {
                    if let Some(action) = engine
                        .interpreter()
                        .find_script_clone_by_name(&production_condition)
                        .and_then(|script| script.get_action().cloned())
                    {
                        world.execute_script_team_actions(engine, &action, team_id);
                    }
                });
            }
            true
    
        })
    }

    /// Select early game team composition
    pub(in super::super) fn select_early_game_team(&self) -> Option<String> {
        match self.team {
            Team::USA => match self.personality {
                AIPersonality::Rush => Some("USA_RangerSquad".to_string()),
                _ => Some("USA_BasicForce".to_string()),
            },
            Team::China => match self.personality {
                AIPersonality::Rush => Some("China_RedGuardSquad".to_string()),
                _ => Some("China_BasicForce".to_string()),
            },
            Team::GLA => Some("GLA_TechnicalSquad".to_string()),
            _ => None,
        }
    }

    /// Select mid game team composition
    pub(in super::super) fn select_mid_game_team(&self) -> Option<String> {
        match self.team {
            Team::USA => Some("USA_CombinedArms".to_string()),
            Team::China => Some("China_TankSquad".to_string()),
            Team::GLA => Some("GLA_HitAndRun".to_string()),
            _ => None,
        }
    }

    /// Select late game team composition
    pub(in super::super) fn select_late_game_team(&self) -> Option<String> {
        match self.team {
            Team::USA => Some("USA_AdvancedStrike".to_string()),
            Team::China => Some("China_HeavyAssault".to_string()),
            Team::GLA => Some("GLA_MassAssault".to_string()),
            _ => None,
        }
    }

    /// Select desperate situation team (cheap, fast units)
    pub(in super::super) fn select_desperate_team(&self) -> Option<String> {
        match self.team {
            Team::USA => Some("USA_RangerSquad".to_string()),
            Team::China => Some("China_RedGuardSquad".to_string()),
            Team::GLA => Some("GLA_RebelSwarm".to_string()),
            _ => None,
        }
    }

    /// Create work orders for a specific team type.
    ///
    /// Late-game names (`USA_AdvancedStrike`, `China_HeavyAssault`,
    /// `GLA_MassAssault`) keep their C++-style team identity and emit the
    /// matching retail ThingTemplate units. Unknown names stay empty so they
    /// cannot silently become default infantry (C++ `selectTeamToBuild` only
    /// queues `TeamPrototype` unit lists).
    pub(in super::super) fn create_work_orders_for_team(&self, team_name: &str) -> Vec<AIWorkOrder> {
        let mut orders = Vec::new();

        match team_name {
            "USA_RangerSquad" => {
                orders.push(AIWorkOrder::new(
                    "AmericaInfantryRanger".to_string(),
                    4,
                    100,
                ));
            }
            "USA_BasicForce" => {
                orders.push(AIWorkOrder::new("AmericaInfantryRanger".to_string(), 2, 90));
                orders.push(AIWorkOrder::new("AmericaVehicleHumvee".to_string(), 1, 100));
            }
            "USA_CombinedArms" => {
                orders.push(AIWorkOrder::new("AmericaInfantryRanger".to_string(), 3, 80));
                orders.push(AIWorkOrder::new("AmericaVehicleHumvee".to_string(), 2, 90));
                orders.push(AIWorkOrder::new("USA_CrusaderTank".to_string(), 1, 100));
            }
            "USA_AdvancedStrike" => {
                orders.push(AIWorkOrder::new(
                    "AmericaInfantryMissileDefender".to_string(),
                    2,
                    80,
                ));
                orders.push(AIWorkOrder::new("AmericaTankCrusader".to_string(), 2, 90));
                orders.push(AIWorkOrder::new("AmericaJetRaptor".to_string(), 2, 100));
            }
            "China_RedGuardSquad" => {
                orders.push(AIWorkOrder::new(
                    "ChinaInfantryRedguard".to_string(),
                    4,
                    100,
                ));
            }
            "China_BasicForce" => {
                orders.push(AIWorkOrder::new("ChinaInfantryRedguard".to_string(), 2, 90));
                orders.push(AIWorkOrder::new(
                    "ChinaTankBattleMaster".to_string(),
                    1,
                    100,
                ));
            }
            "China_TankSquad" => {
                orders.push(AIWorkOrder::new(
                    "China_BattlemasterTank".to_string(),
                    2,
                    100,
                ));
                orders.push(AIWorkOrder::new("ChinaInfantryRedguard".to_string(), 2, 80));
            }
            "China_HeavyAssault" => {
                orders.push(AIWorkOrder::new("ChinaTankBattleMaster".to_string(), 2, 80));
                orders.push(AIWorkOrder::new("ChinaTankOverlord".to_string(), 1, 90));
                orders.push(AIWorkOrder::new("ChinaJetMIG".to_string(), 2, 100));
            }
            "GLA_TechnicalSquad" => {
                // Barracks first: infantry produces even if ArmsDealer is still building.
                orders.push(AIWorkOrder::new("GLAInfantryRebel".to_string(), 2, 90));
                orders.push(AIWorkOrder::new("GLA_Technical".to_string(), 2, 100));
            }
            "GLA_RebelSwarm" => {
                orders.push(AIWorkOrder::new("GLAInfantryRebel".to_string(), 4, 100));
            }
            "GLA_HitAndRun" => {
                orders.push(AIWorkOrder::new("GLAInfantryRebel".to_string(), 2, 80));
                orders.push(AIWorkOrder::new("GLA_Technical".to_string(), 2, 100));
            }
            "GLA_MassAssault" => {
                orders.push(AIWorkOrder::new("GLAInfantryRebel".to_string(), 2, 80));
                orders.push(AIWorkOrder::new("GLAVehicleTechnical".to_string(), 2, 90));
                orders.push(AIWorkOrder::new(
                    "GLAVehicleScudLauncher".to_string(),
                    1,
                    100,
                ));
            }
            _ => {}
        }

        if orders.is_empty() {
            for (name, _min_u, max_u) in self.prototype_unit_infos(team_name) {
                if max_u > 0 {
                    orders.push(AIWorkOrder::new(name, max_u as u32, 100));
                }
            }
        }

        orders
    }

    pub(in super::super) fn prototype_unit_infos(&self, team_name: &str) -> Vec<(String, i32, i32)> {
        let Ok(factory) = self.team_factory.lock() else {
            return Vec::new();
        };
        let Some(proto) = factory.find_team_prototype(team_name) else {
            return Vec::new();
        };
        proto
            .units_info()
            .iter()
            .filter(|unit| !unit.unit_thing_name.is_empty())
            .map(|unit| {
                (
                    unit.unit_thing_name.to_string(),
                    unit.min_units,
                    unit.max_units,
                )
            })
            .collect()
    }

    pub(in super::super) fn unit_template_known(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        name: &str,
    ) -> bool {
        let game_logic = &AiWorldView::new(game_logic);
        if game_logic.contains_template(name) {
            return true;
        }
        // Live host template catalogs can still be incomplete; keep the existing
        // factory-mapped admission residual, but resolve real template identity
        // from the receiving world rather than the legacy process catalog.
        Self::factory_template_for_unit(name, self.team).is_some()
    }

    /// C++ `buildSpecificAITeam` work-order construction: optional (max-min)
    /// prepended, then required (min) prepended.
    pub(in super::super) fn build_team_work_orders(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        team_name: &str,
    ) -> Vec<AIWorkOrder> {
        let game_logic = &AiWorldView::new(game_logic);
        let units = self.prototype_unit_infos(team_name);
        if units.is_empty() {
            return self.create_work_orders_for_team(team_name);
        }
        let specs = units.iter().map(|(name, min_u, max_u)| TeamBuildUnitSpec {
            template_name: name.clone(),
            min_units: *min_u,
            max_units: *max_u,
            template_known: self.unit_template_known(game_logic, name),
        });
        plan_team_build_work_orders(specs)
            .into_iter()
            .map(|plan| {
                let mut order =
                    AIWorkOrder::new(plan.template_name, plan.num_required, 100);
                order.is_required = plan.required;
                order
            })
            .collect()
    }

    /// C++ `isPossibleToBuildTeam(..., requireIdleFactory=false)` factory residual.
    pub(in super::super) fn team_factories_exist(
        &mut self,
        game_logic: &(impl AiReadSource + ?Sized),
        orders: &[AIWorkOrder],
    ) -> bool {
        let game_logic = &AiWorldView::new(game_logic);
        if orders.is_empty() {
            return false;
        }
        orders.iter().all(|order| {
            self.find_factory_and_clear_captures(game_logic, &order.template_name, true).is_some()
        })
    }

    /// Find factory that can produce a specific unit
    pub(in super::super) fn find_factory_for_unit(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        unit_template_name: &str,
    ) -> Option<ObjectId> {
        self.find_factory_for_unit_ex(game_logic, unit_template_name, true)
    }

    /// Map host unit template → retail factory template residual.
    pub(in super::super) fn factory_template_for_unit(
        unit_template_name: &str,
        team: Team,
    ) -> Option<&'static str> {
        let unit = unit_template_name.to_ascii_lowercase();
        if unit.contains("ranger")
            || unit.contains("redguard")
            || unit.contains("soldier")
            || unit.contains("rebel")
            || unit.contains("missiledefender")
            || unit.contains("pathfinder")
        {
            return match team {
                Team::USA => Some("AmericaBarracks"),
                Team::China => Some("ChinaBarracks"),
                Team::GLA => Some("GLABarracks"),
                _ => None,
            };
        }
        if unit.contains("raptor")
            || unit.contains("stealth")
            || unit.contains("aurora")
            || unit.contains("comanche")
            || unit.contains("chinook")
            || unit.contains("mig")
            || unit.contains("helix")
            || unit.contains("jet")
        {
            return match team {
                Team::USA => Some("AmericaAirfield"),
                Team::China => Some("ChinaAirfield"),
                Team::GLA => None,
                _ => None,
            };
        }
        if unit.contains("humvee")
            || unit.contains("technical")
            || unit.contains("tank")
            || unit.contains("tomahawk")
            || unit.contains("scud")
            || unit.contains("launcher")
        {
            return match team {
                Team::USA => Some("AmericaWarFactory"),
                Team::China => Some("ChinaWarFactory"),
                Team::GLA => Some("GLAArmsDealer"),
                _ => None,
            };
        }
        if unit.contains("dozer")
            || unit.contains("infantryworker")
            || (unit.contains("worker") && !unit.contains("supply"))
        {
            return match team {
                Team::USA => Some("AmericaCommandCenter"),
                Team::China => Some("ChinaCommandCenter"),
                Team::GLA => Some("GLACommandCenter"),
                _ => None,
            };
        }
        None
    }

    /// Retail factory name plus leftover USA_*/China_*/GLA_* aliases used by older tests.
    pub(in super::super) fn factory_name_matches(object_name: &str, retail_factory: &str) -> bool {
        if object_name.eq_ignore_ascii_case(retail_factory) {
            return true;
        }
        let alias = match retail_factory {
            "AmericaBarracks" => "USA_Barracks",
            "AmericaWarFactory" => "USA_WarFactory",
            "AmericaAirfield" => "USA_Airfield",
            "AmericaCommandCenter" => "USA_CommandCenter",
            "ChinaBarracks" => "China_Barracks",
            "ChinaWarFactory" => "China_WarFactory",
            "ChinaAirfield" => "China_Airfield",
            "ChinaCommandCenter" => "China_CommandCenter",
            "GLABarracks" => "GLA_Barracks",
            "GLAArmsDealer" => "GLA_ArmsDealer",
            "GLACommandCenter" => "GLA_CommandCenter",
            _ => return false,
        };
        object_name.eq_ignore_ascii_case(alias)
    }

    /// C++ factory idle residual: empty production_queue ⇒ idle.
    pub(in super::super) fn factory_is_idle(object: &crate::game_logic::Object) -> bool {
        object
            .building_data
            .as_ref()
            .map(|b| b.production_queue.is_empty())
            .unwrap_or(true)
    }

    /// Read-only lookup for callers that stage their own production action.
    pub(in super::super) fn find_factory_for_unit_ex(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        unit_template_name: &str,
        busy_ok: bool,
    ) -> Option<ObjectId> {
        self.find_factory_visiting_captures(game_logic, unit_template_name, busy_ok, |_| {})
    }

    pub(in super::super) fn find_factory_and_clear_captures(
        &mut self,
        game_logic: &(impl AiReadSource + ?Sized),
        unit_template_name: &str,
        busy_ok: bool,
    ) -> Option<ObjectId> {
        let mut captured = Vec::new();
        let factory = self.find_factory_visiting_captures(
            game_logic, unit_template_name, busy_ok, |index| captured.push(index),
        );
        self.clear_factory_captures(captured);
        factory
    }

    pub(in super::super) fn clear_factory_captures(&mut self, captured: Vec<usize>) {
        for index in captured {
            let row = &mut self.building_queue[index];
            // AIPlayer::findFactory clears only the ID. is_built is a
            // Rust projection of that live binding, without a rebuild timer.
            row.object_id = None;
            row.is_built = false;
        }
    }

    pub(in super::super) fn find_factory_visiting_captures(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        unit_template_name: &str,
        busy_ok: bool,
        mut captured: impl FnMut(usize),
    ) -> Option<ObjectId> {
        let game_logic = &AiWorldView::new(game_logic);
        if game_logic.has_admitted_map_build_list() {
            return self.find_factory_on_build_list(
                game_logic, unit_template_name, busy_ok, &mut captured,
            );
        }
        if game_logic.has_build_eligibility_catalog() {
            if self.building_queue.iter().any(|row| row.object_id.is_some()) {
                return self.find_factory_on_build_list(
                    game_logic, unit_template_name, busy_ok, &mut captured,
                );
            }
            // Standalone typed fixtures with no map or bound BuildList.
            return self.find_fixture_factory(game_logic, unit_template_name, busy_ok);
        }
        // Fixture worlds without a command-set catalog keep the name table.
        let factory_name = Self::factory_template_for_unit(unit_template_name, self.team)?;
        // Pure residual acquire: prefer idle factories (priority 0) over busy (1)
        // when busy_ok; nearest 3D tiebreak for stable multi-factory choice.
        let cands: Vec<_> = game_logic
            .host_objects()
            .registered()
            .filter_map(|(&id, object)| {
                if !game_logic.object_owned_by_player(object, self.player_id)
                    || !object.is_constructed()
                    || !object.is_alive()
                {
                    return None;
                }
                let name_ok = Self::factory_name_matches(&object.template_name, factory_name)
                    || Self::factory_name_matches(&object.get_template().name, factory_name);
                if !name_ok {
                    return None;
                }
                let idle = Self::factory_is_idle(object);
                if !busy_ok && !idle {
                    return None;
                }
                let priority = if idle { Some(0u8) } else { Some(1u8) };
                Some(
                    generals_sim::target_acquisition::PriorityAcquireCandidate {
                        id,
                        position: object.get_position(),
                        is_alive: true,
                        priority,
                    },
                )
            })
            .collect();
        generals_sim::target_acquisition::pick_best_priority_target(
            ObjectId(0),
            glam::Vec3::ZERO,
            (0.0, 0.0),
            f32::MAX,
            cands,
        )
        .map(|(id, _, _)| id)
    }

    /// C++ AIPlayer::findFactory (AIPlayer.cpp:1388–1421). Visiting a live
    /// captured factory clears that binding even if its production no longer
    /// qualifies. It returns at the first eligible idle row, with the last
    /// eligible busy row kept only when the walk reaches the end.
    fn find_factory_on_build_list(
        &self,
        game_logic: &AiWorldView<'_>,
        unit_template_name: &str,
        busy_ok: bool,
        mut captured: impl FnMut(usize),
    ) -> Option<ObjectId> {
        let mut busy = None;
        for (index, row) in self.building_queue.iter().enumerate() {
            let Some(id) = row.object_id else { continue };
            let Some(factory) = game_logic.host_object(id) else { continue };
            if !game_logic.object_owned_by_player(factory, self.player_id) {
                captured(index);
                continue;
            }
            if factory.status.under_construction
                || factory.status.sold
                || !Self::has_factory_production_interface(factory)
                || !game_logic.is_possible_to_make_unit(id, unit_template_name)
            {
                continue;
            }
            if Self::factory_is_idle(factory) {
                return Some(id);
            }
            if busy_ok {
                busy = Some(id);
            }
        }
        busy
    }

    pub(in super::super) fn has_factory_production_interface(factory: &Object) -> bool {
        factory.thing().template.receiving_client_template.as_ref().map_or(
            factory.building_data.is_some(),
            |template| template.has_behavior_module("ProductionUpdate"),
        )
    }

    /// Standalone compatibility for typed worlds without map admission or
    /// explicit factory rows. Native maps use the ordered BuildList above.
    fn find_fixture_factory(
        &self,
        game_logic: &AiWorldView<'_>,
        unit_template_name: &str,
        busy_ok: bool,
    ) -> Option<ObjectId> {
        let mut factories: Vec<(ObjectId, bool)> = game_logic
            .host_objects()
            .registered()
            .filter(|(_, object)| {
                game_logic.object_owned_by_player(object, self.player_id)
                    && object.is_alive()
                    && !object.status.under_construction
                    && !object.status.sold
                    && object.building_data.is_some()
            })
            .map(|(&id, object)| (id, Self::factory_is_idle(object)))
            .collect();
        factories.sort_by_key(|(id, _)| id.0);
        let mut busy = None;
        for (id, idle) in factories {
            if !game_logic.is_possible_to_make_unit(id, unit_template_name) {
                continue;
            }
            if idle {
                return Some(id);
            }
            if busy_ok && busy.is_none() {
                busy = Some(id);
            }
        }
        busy
    }

    /// C++ `isPossibleToBuildTeam` factory residual (requireIdleFactory=true):
    /// every unit type has a factory, and at least one factory is idle.
    pub(in super::super) fn team_factories_ready(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        team_name: &str,
    ) -> bool {
        let game_logic = &AiWorldView::new(game_logic);
        let names = self.team_unit_template_names(game_logic, team_name);
        if names.is_empty() {
            return false;
        }
        self.team_factories_ready_for_names(game_logic, &names, |_| {})
    }

    pub(super) fn team_factories_ready_for_names(
        &self,
        game_logic: &AiWorldView<'_>,
        names: &[String],
        mut captured: impl FnMut(usize),
    ) -> bool {
        let mut any_idle = false;
        for name in names {
            // Must have some factory that can produce this unit (busy ok for existence).
            if self.find_factory_visiting_captures(game_logic, name, true, &mut captured).is_none() {
                return false;
            }
            if self.find_factory_visiting_captures(game_logic, name, false, &mut captured).is_some() {
                any_idle = true;
            }
        }
        any_idle
    }

    /// Prototype unit templates when present; invented compositions only as
    /// a fallback for scripted alias names that have no TeamPrototype units.
    pub(in super::super) fn team_unit_template_names(
        &self,
        game_logic: &(impl AiReadSource + ?Sized),
        team_name: &str,
    ) -> Vec<String> {
        let game_logic = &AiWorldView::new(game_logic);
        let units = self.prototype_unit_infos(team_name);
        if !units.is_empty() {
            return units
                .into_iter()
                .filter(|(name, _, _)| self.unit_template_known(game_logic, name))
                .map(|(name, _, _)| name)
                .collect();
        }
        self.create_work_orders_for_team(team_name)
            .into_iter()
            .map(|order| order.template_name)
            .collect()
    }
}
