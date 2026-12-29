//! Production queue authorization, special-power construction, CanMake, enqueue, and science unlock.
#![allow(unused_imports, non_snake_case)]
use super::*;

fn host_object_has_production_update(logic: &GameLogic, producer: &Object) -> bool {
    logic
        .definitions.templates
        .get(&producer.identity.template_name)
        .and_then(|template| template.modules.receiving_object_definition.as_ref())
        .map_or(producer.work.building_data.is_some(), |definition| {
            definition
                .behavior_modules
                .iter()
                .any(|module| module.class_name.eq_ignore_ascii_case("ProductionUpdate"))
        })
}

impl GameLogic {
    /// Authored `ProductionUpdateModuleData::m_maxQueueEntries` for this
    /// producer. Missing receiving content keeps the C++ constructor default;
    /// an authored module without the field also defaults to 9.
    pub(crate) fn production_max_queue_entries_for_object(&self, producer: &Object) -> u32 {
        let definition = self
            .definitions.templates
            .get(&producer.identity.template_name)
            .and_then(|template| template.modules.receiving_object_definition.as_deref());
        crate::game_logic::host_production_buildable_command_residual::authored_production_max_queue_entries(
            definition,
        )
    }

    /// `ProductionUpdate::queueCreateUnit` quantity resolution: iterate the
    /// producer module's authored rows in order, resolve each row as a
    /// ThingTemplate, and use template equivalence rather than substring or
    /// producer-family matching. Rows absent from the receiving template set
    /// do not match, exactly as a missing ThingFactory template cannot match
    /// in C++.
    pub(crate) fn production_quantity_modifier_for_object(
        &self,
        producer: &Object,
        unit_template: &ThingTemplate,
    ) -> u32 {
        let definition = self
            .definitions.templates
            .get(&producer.identity.template_name)
            .and_then(|template| template.modules.receiving_object_definition.as_deref());
        if definition.is_none() {
            // Legacy fixture compatibility: before receiving Object INI existed,
            // the host encoded the retail ChinaBarracks/Redguard sample by name.
            // Once authored module data is present it is authoritative and a
            // non-matching or absent row means the C++ default of one.
            return crate::game_logic::host_production_buildable_command_residual::production_quantity_modifier(
                &producer.identity.template_name,
                &unit_template.name,
            );
        }
        for (template_name, quantity) in
            crate::game_logic::host_production_buildable_command_residual::authored_production_quantity_modifiers(
                definition,
            )
        {
            if self
                .definitions.templates
                .get(&template_name)
                .is_some_and(|modifier_template| modifier_template.is_equivalent_to(unit_template))
            {
                return quantity.max(1);
            }
        }
        1
    }

    /// C++ ControlBarCommandProcessing arms the exact CommandButton on its
    /// producer's ProductionUpdate after the initial CanMake check.
    pub fn arm_special_power_construction(
        &mut self,
        producer_id: ObjectId,
        command_button_name: &str,
        requested_special_power_name: &str,
        requested_options_bits: u32,
        template_name: &str,
    ) -> bool {
        let (button, has_production_update) = {
            let Some(producer) = self.objects.get(&producer_id) else {
                return false;
            };
            if !producer.is_alive() {
                return false;
            }
            let Some(button) = self.receiving_special_power_construction_button(
                producer,
                command_button_name,
                template_name,
            ) else {
                return false;
            };
            if !button
                .special_power_name
                .eq_ignore_ascii_case(requested_special_power_name)
                || button.options_bits != requested_options_bits
            {
                return false;
            }
            (button, host_object_has_production_update(self, producer))
        };
        // C++ stores the button only when the selected producer exposes a
        // ProductionUpdateInterface. A valid construct button on a producer
        // without one still enters placement, but confirmation uses the
        // ordinary construction path.
        if has_production_update {
            self.objects
                .replace_special_power_construction_button(producer_id, Some(button));
        }
        true
    }

    /// C++ InGameUI::placeBuildAvailable(NULL, NULL) clears this producer's
    /// pending ProductionUpdate button.
    pub fn clear_special_power_construction(&mut self, producer_id: ObjectId) {
        self.objects
            .replace_special_power_construction_button(producer_id, None);
    }

    pub fn pending_special_power_construction(
        &self,
        producer_id: ObjectId,
    ) -> Option<generals_sim::production::PendingSpecialPowerConstructionButton> {
        self.objects
            .special_power_construction_button(producer_id)
            .cloned()
    }

    pub fn pending_special_power_construction_for_template(
        &self,
        producer_id: ObjectId,
        template_name: &str,
    ) -> Option<generals_sim::production::PendingSpecialPowerConstructionButton> {
        let pending = self.pending_special_power_construction(producer_id)?;
        let requested = self.definitions.templates.get(template_name)?;
        self.definitions.templates
            .get(&pending.template_name)
            .filter(|target| std::ptr::eq(*target, requested))?;
        Some(pending)
    }

    /// C++ `BuildAssistant::canMakeUnit` for the receiving hosted world.
    /// The special-power exception is backed by the exact admitted button
    /// retained on this producer, never by ambient UI selection state.
    pub fn can_make_unit_for_place(
        &self,
        builder_id: ObjectId,
        template_name: &str,
    ) -> game_engine::common::system::build_assistant::CanMakeType {
        use game_engine::common::system::build_assistant::CanMakeType;

        let Some(template) = self.definitions.templates.get(template_name) else {
            return CanMakeType::NoPrereq;
        };
        let Some(builder) = self.objects.get(&builder_id) else {
            return CanMakeType::NoPrereq;
        };
        if builder.is_script_disabled() || builder.is_script_underpowered() {
            return CanMakeType::FactoryIsDisabled;
        }
        if self
            .objects
            .special_power_construction_button(builder_id)
            .is_some_and(|button| {
                self.definitions.templates
                    .get(&button.template_name)
                    .is_some_and(|target| std::ptr::eq(target, template))
            })
        {
            // BuildAssistant.cpp:1291-1295 returns before cap, CommandSet,
            // queue, and cost checks when this producer's exact button target
            // matches the requested ThingTemplate.
            return CanMakeType::Ok;
        }
        let Some(owner_id) = builder.owner_player_id else {
            return CanMakeType::NoPrereq;
        };
        let Some(owner) = self.roster.players.get(&owner_id) else {
            return CanMakeType::NoPrereq;
        };
        if !self.can_build_more_of_type(Some(owner_id), builder.team, template_name) {
            // C++ performs this cap check before isPossibleToMakeUnit.
            return CanMakeType::MaxedOutForPlayer;
        }

        // C++ isPossibleToMakeUnit scans the producer CommandSet for a
        // UNIT_BUILD or DOZER_CONSTRUCT button targeting an equivalent
        // ThingTemplate, then checks Player::canBuild on that button's target.
        let command_template = if let Some(targets) = self.build_command_targets(builder) {
            targets
                .into_iter()
                .filter(|(operation, _)| {
                    operation == "UNIT_BUILD" || operation == "DOZER_CONSTRUCT"
                })
                .filter_map(|(_, name)| {
                    self.definitions.templates
                        .get(&name)
                        .filter(|candidate| candidate.is_equivalent_to(template))
                        .map(|_| name)
                })
                .last()
        } else {
            None
        };
        let Some(command_template) = command_template else {
            return CanMakeType::NoPrereq;
        };
        if !self.script_player_can_build_template(owner, &command_template) {
            return CanMakeType::NoPrereq;
        }

        if let Some(building) = builder.work.building_data.as_ref() {
            // C++ ProductionUpdate::canQueueCreateUnit checks parking first,
            // then `m_maxQueueEntries`.
            let parking_full = !Self::template_is_produced_at_helipad(template)
                && builder.is_kind_of(KindOf::FSAirfield)
                && self.airfield_parking_capacity(builder_id).is_some_and(|_| {
                    !self
                        .logistics.airfields.parking
                        .stalls(builder_id)
                        .is_some_and(|spaces| {
                            spaces
                                .iter()
                                .any(|space| space.is_available())
                        })
                });
            if parking_full {
                return CanMakeType::ParkingPlacesFull;
            }
            if (building.production_queue.len() as u32)
                >= self.production_max_queue_entries_for_object(builder)
            {
                return CanMakeType::QueueFull;
            }
        }

        let cost = self.modified_build_cost_supplies(
            owner_id,
            template_name,
            template.construction.build_cost.supplies,
        );
        if cost > 0 && owner.resources.supplies < cost {
            return CanMakeType::NoMoney;
        }
        CanMakeType::Ok
    }

    /// C++ `Player::canBuild` allowedToBuild + BuildableStatus (not prereqs).
    /// Returns `(player_may_build, ignore_prerequisites)`.
    fn host_player_can_build(
        &self,
        owner_player_id: Option<u32>,
        team: crate::game_logic::Team,
        template_name: &str,
        is_structure: bool,
        ini_buildable: u32,
    ) -> (bool, bool) {
        use crate::game_logic::host_production_buildable_command_residual::{
            BSTATUS_IGNORE_PREREQUISITES, BSTATUS_NO, BSTATUS_ONLY_BY_AI,
        };
        let status = self.effective_buildable_status(template_name, ini_buildable);
        let ignore_prereq = status == BSTATUS_IGNORE_PREREQUISITES;
        let owner = match owner_player_id {
            Some(player_id) => self.get_player(player_id),
            None => self.get_player_by_team(team),
        };
        let Some(player) = owner else {
            return (status != BSTATUS_NO, ignore_prereq);
        };
        if !player.allowed_to_build(is_structure) {
            return (false, ignore_prereq);
        }
        if status == BSTATUS_NO {
            return (false, ignore_prereq);
        }
        if status == BSTATUS_ONLY_BY_AI && !player.is_computer() {
            return (false, ignore_prereq);
        }
        (true, ignore_prereq)
    }

    /// Parking uses the parsed `ParkingPlaceBehavior` reservation contract.
    /// MaxSimultaneous uses the authored Object INI cap (or SW restriction),
    /// counted by equivalent template / shared link key.
    pub fn can_make_unit(&self, producer_id: ObjectId, template_name: &str) -> u32 {
        self.quote_unit(producer_id, template_name, None)
    }

    pub(crate) fn quote_unit(
        &self,
        producer_id: ObjectId,
        template_name: &str,
        batch: Option<&crate::game_logic::thing::ProductionCounts<'_>>,
    ) -> u32 {
        use crate::game_logic::host_production_buildable_command_residual::{
            CANMAKE_OK, can_make_type_from_checks,
        };

        let Some(template) = self.definitions.templates.get(template_name) else {
            return crate::game_logic::host_production_buildable_command_residual::CANMAKE_NO_PREREQ;
        };
        let Some(producer) = self.objects.get(&producer_id) else {
            // C++ BuildAssistant::canMakeUnit: NULL builder → CANMAKE_NO_PREREQ.
            return crate::game_logic::host_production_buildable_command_residual::CANMAKE_NO_PREREQ;
        };
        if !producer.is_alive() {
            // Stale/dead producer is the live equivalent of a NULL builder.
            return crate::game_logic::host_production_buildable_command_residual::CANMAKE_NO_PREREQ;
        }
        let team = producer.team;
        let owner_player_id = producer.owner_player_id;
        let factory_disabled = producer.is_disabled();
        let Some(building) = producer.work.building_data.as_ref() else {
            // C++ dozer/worker GUI_COMMAND_DOZER_CONSTRUCT still runs
            // Player::canBuild + BuildAssistant::canMakeUnit (prereq / money /
            // maxed). There is no ProductionUpdate queue or parking place.
            if producer.is_kind_of(KindOf::Dozer) || producer.is_kind_of(KindOf::Worker) {
                return self.can_make_dozer_construct(producer_id, template_name, batch);
            }
            return crate::game_logic::host_production_buildable_command_residual::CANMAKE_FACTORY_IS_DISABLED;
        };
        // C++ BuildAssistant::isPossibleToMakeUnit: CommandSet UNIT_BUILD scan.
        // Prefer the exact live catalog that also drives GameClient's
        // ControlBar: Object CommandSet -> typed UNIT_BUILD -> Object target.
        // The small residual table remains only while that catalog has not
        // supplied a producer identity (for example test-only factories).
        let producer_template = producer.identity.template_name.as_str();
        let command_set_ok = match self.receiving_build_authorized(producer, template_name, "UNIT_BUILD") {
            Some(false) => false,
            Some(true) => true,
            None => {
                match crate::game_logic::host_production_buildable_command_residual::command_set_allows_unit(
                    producer_template,
                    template_name,
                ) {
                    Some(false) => false,
                    Some(true) => true,
                    None => building.can_produce(template),
                }
            }
        };
        let queue_full = (building.production_queue.len() as u32)
            >= self.production_max_queue_entries_for_object(producer);
        // C++ ParkingPlaceBehavior `hasAvailableSpaceFor` gate for a real
        // FSAirfield.  No building-type or template-name approximation is
        // allowed: absent authored ParkingPlace data fails closed.
        let parking_full = {
            let is_aircraft = template.is_kind_of(KindOf::Aircraft);
            if producer.is_kind_of(KindOf::FSAirfield)
                && is_aircraft
                && !Self::template_is_produced_at_helipad(template)
            {
                self.airfield_parking_capacity(producer_id)
                    .map_or(true, |capacity| {
                        let capacity = u32::try_from(capacity).unwrap_or(u32::MAX);
                        self.airfield_parking_occupied_or_queued(producer_id) >= capacity
                    })
            } else {
                false
            }
        };
        let has_prereq = match owner_player_id {
            Some(player_id) => {
                self.prereqs_satisfied(template_name, Some(player_id), None, batch)
                    && self.can_start_superweapon_building_for_player(player_id, template_name)
            }
            None => {
                self.team_satisfies_build_prerequisites(team, template_name)
                    && self.can_start_superweapon_building(team, template_name)
            }
        };
        // Science residual (stealth fighter etc.) as prereq gate.
        let science_ok = {
            use crate::game_logic::host_stealth_fighter::{
                is_stealth_fighter_science, player_may_produce_stealth_aircraft,
                requires_stealth_fighter_science,
            };
            if requires_stealth_fighter_science(template_name) {
                let owner = match owner_player_id {
                    Some(player_id) => self.get_player(player_id),
                    None => self.get_player_by_team(team),
                };
                match owner {
                    Some(p) => {
                        let has = p
                            .unlocked_sciences
                            .iter()
                            .any(|s| is_stealth_fighter_science(s));
                        player_may_produce_stealth_aircraft(has, template_name)
                    }
                    None => false,
                }
            } else {
                true
            }
        };
        let has_prereq = has_prereq && science_ok;
        let (player_can_build, ignore_prereq) = self.host_player_can_build(
            owner_player_id,
            team,
            template_name,
            template.is_kind_of(KindOf::Structure),
            template.construction.buildable_status,
        );
        let has_prereq = player_can_build && command_set_ok && (ignore_prereq || has_prereq);
        let owner = match owner_player_id {
            Some(player_id) => self.get_player(player_id),
            None => self.get_player_by_team(team),
        };
        let has_money = match owner {
            Some(p) => {
                let cost = self.modified_build_cost_supplies(
                    p.id,
                    template_name,
                    template.construction.build_cost.supplies,
                );
                p.resources.supplies >= cost
            }
            None => false,
        };
        let _ = CANMAKE_OK;
        // C++ Player::canBuildMoreOfType — INI MaxSimultaneousOfType, not a
        // hero-name residual table.
        let maxed_out = !self.can_build_more_of_type(owner_player_id, team, template_name);
        // C++ `ProductionUpdate::canQueueCreateUnit` asks the parking-place
        // interface before it checks `m_productionCount`.  Preserve that
        // player-visible failure reason when a full authored airfield also
        // has a full generic queue.
        let queue_full_after_parking_gate = queue_full && !parking_full;
        can_make_type_from_checks(
            has_prereq,
            has_money,
            factory_disabled,
            queue_full_after_parking_gate,
            parking_full,
            maxed_out,
        )
    }

    /// True when CanMake residual is CANMAKE_OK.
    pub fn can_make_unit_ok(&self, producer_id: ObjectId, template_name: &str) -> bool {
        use crate::game_logic::host_production_buildable_command_residual::CANMAKE_OK;
        self.can_make_unit(producer_id, template_name) == CANMAKE_OK
    }
    /// C++ ControlBarCommand.cpp:1112-1150 GUI_COMMAND_DOZER_CONSTRUCT.
    /// Prereq / money / maxed plus `isTaskPending(DOZER_TASK_BUILD)` busy gate.
    /// No factory queue or parking place.
    fn can_make_dozer_construct(
        &self,
        producer_id: ObjectId,
        template_name: &str,
        batch: Option<&crate::game_logic::thing::ProductionCounts<'_>>,
    ) -> u32 {
        use crate::game_logic::host_production_buildable_command_residual::{
            CANMAKE_FACTORY_IS_DISABLED, CANMAKE_NO_PREREQ, can_make_type_from_checks,
            command_set_allows_unit,
        };

        let Some(template) = self.definitions.templates.get(template_name) else {
            return CANMAKE_NO_PREREQ;
        };
        let Some(producer) = self.objects.get(&producer_id) else {
            return CANMAKE_NO_PREREQ;
        };
        if !producer.is_alive() {
            return CANMAKE_NO_PREREQ;
        }
        let command_set_ok = self
            .receiving_build_authorized(producer, template_name, "DOZER_CONSTRUCT")
            .unwrap_or_else(|| {
                !matches!(
                    command_set_allows_unit(&producer.identity.template_name, template_name),
                    Some(false)
                )
            });
        let team = producer.team;
        let owner_player_id = producer.owner_player_id;
        // C++ ControlBarCommand.cpp:1139-1141 greys every construct cameo while
        // a build is pending. A modern builder takes the next site as well and
        // starts on it when the present one is done.
        let factory_disabled = producer.is_disabled()
            || (producer.work.dozer_tasks.requests[0].target.is_some() && !self.rules.motion_rules.enhanced());
        let has_prereq = match owner_player_id {
            Some(player_id) => {
                self.prereqs_satisfied(template_name, Some(player_id), None, batch)
                    && self.can_start_superweapon_building_for_player(player_id, template_name)
            }
            None => {
                self.team_satisfies_build_prerequisites(team, template_name)
                    && self.can_start_superweapon_building(team, template_name)
            }
        };
        let (player_can_build, ignore_prereq) = self.host_player_can_build(
            owner_player_id,
            team,
            template_name,
            template.is_kind_of(KindOf::Structure),
            template.construction.buildable_status,
        );
        let has_prereq = player_can_build && command_set_ok && (ignore_prereq || has_prereq);
        let owner = match owner_player_id {
            Some(player_id) => self.get_player(player_id),
            None => self.get_player_by_team(team),
        };
        let has_money = match owner {
            Some(p) => {
                let cost = self.modified_build_cost_supplies(
                    p.id,
                    template_name,
                    template.construction.build_cost.supplies,
                );
                p.resources.supplies >= cost
            }
            None => false,
        };
        let maxed_out = !self.can_build_more_of_type(owner_player_id, team, template_name);
        can_make_type_from_checks(
            has_prereq,
            has_money,
            factory_disabled,
            false,
            false,
            maxed_out,
        )
    }

    /// C++ ProductionUpdate::queueUpgrade OBJECT gate: hasUpgrade or
    /// !affectedByUpgrade (drone ConflictsWith mux) cannot be queued.
    pub fn producer_refuses_completed_object_upgrade(
        &self,
        producer_id: ObjectId,
        upgrade_name: &str,
    ) -> bool {
        self.is_object_scoped_upgrade(upgrade_name)
            && self
                .objects
                .get(&producer_id)
                .is_some_and(|obj| obj.refuses_object_upgrade(upgrade_name))
    }

    pub fn enqueue_production(&mut self, producer_id: ObjectId, template_name: String) -> bool {
        self.enqueue_production_with_effects(producer_id, template_name, &mut Default::default())
    }
    pub(crate) fn enqueue_production_with_effects(
        &mut self,
        producer_id: ObjectId,
        template_name: String,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> bool {
        use crate::game_logic::host_production_buildable_command_residual::{
            CANMAKE_NO_MONEY, CANMAKE_OK,
        };
        use crate::game_logic::host_stealth_fighter::requires_stealth_fighter_science;

        let Some(template) = self.definitions.templates.get(&template_name) else {
            return false;
        };
        let Some(producer) = self.objects.get(&producer_id).filter(|producer| {
            producer.work.building_data.is_some() && host_object_has_production_update(self, producer)
        }) else {
            return false;
        };
        let science_gated = requires_stealth_fighter_science(&template_name);
        // C++ BuildAssistant::canMakeUnit residual gate (before charging).
        let can_make = self.can_make_unit(producer_id, &template_name);
        if can_make != CANMAKE_OK {
            if can_make == CANMAKE_NO_MONEY {
                if let Some(producer) = self.objects.get(&producer_id) {
                    let owner = match producer.owner_player_id {
                        Some(player_id) => self.get_player(player_id),
                        None => self.get_player_by_team(producer.team),
                    };
                    if let Some(p) = owner {
                        let pid = p.id;
                        let is_local = self.is_local_player(pid);
                        self.try_eva_insufficient_funds(pid);
                        // C++ ControlBarCommandProcessing.cpp:388-389 — every
                        if is_local {
                            if let Some(ui) = effects.ui.as_deref_mut() { ui.hud_message("GUI:NotEnoughMoneyToBuild", self.get_frame()); }
                        }
                    }
                }
            } else if can_make
                == crate::game_logic::host_production_buildable_command_residual::CANMAKE_QUEUE_FULL
            {
                // C++ ControlBarCommandProcessing.cpp:392-395 — queue-full text.
                if let Some(ui) = effects.ui.as_deref_mut() { ui.hud_message("GUI:ProductionQueueFull", self.get_frame()); }
            } else if can_make
                == crate::game_logic::host_production_buildable_command_residual::CANMAKE_PARKING_PLACES_FULL
            {
                // C++ ControlBarCommandProcessing.cpp:397-400.
                if let Some(ui) = effects.ui.as_deref_mut() { ui.hud_message("GUI:ParkingPlacesFull", self.get_frame()); }
            } else if can_make
                == crate::game_logic::host_production_buildable_command_residual::CANMAKE_MAXED_OUT_FOR_PLAYER
            {
                // C++ ControlBarCommandProcessing.cpp:402-405.
                if let Some(ui) = effects.ui.as_deref_mut() { ui.hud_message("GUI:UnitMaxedOut", self.get_frame()); }
            }
            if science_gated
                && can_make
                    == crate::game_logic::host_production_buildable_command_residual::CANMAKE_NO_PREREQ
            {
                self.behavior.upgrade_effects.stealth_fighter_science.record_production_denied();
            }
            return false;
        }
        // C++ ThingTemplate::calcCostToBuild / calcTimeToBuild are evaluated
        // for the actual controlling Player.  Resolve that identity before a
        // mutable player borrow so the queue charge uses the same exact
        // General name-key modifiers as C++.
        let Some(player_id) = producer.owner_player_id.or_else(|| {
            self.get_player_by_team(producer.team)
                .map(|player| player.id)
        }) else {
            return false;
        };
        let mut charged_cost = template.construction.build_cost;
        charged_cost.supplies = self.modified_build_cost_supplies(
            player_id,
            &template_name,
            charged_cost.supplies,
        );
        let total_time =
            self.modified_build_time_seconds(player_id, &template_name, template.construction.build_time);
        let quantity = self.production_quantity_modifier_for_object(producer, template);

        // C++ ProductionUpdate::queueCreateUnit reserveDoorForExit before charge.
        let reserved_exit_door =
            if self.should_reserve_airfield_door_when_queued(producer_id, template) {
                match self.reserve_airfield_door_for_exit(producer_id) {
                    Some(door) => Some(door),
                    None => return false,
                }
            } else {
                None
            };

        let Some((player, economy_events)) = self.player_and_economy_events_mut(player_id) else {
            if let Some(door) = reserved_exit_door {
                self.unreserve_airfield_door_for_exit(producer_id, door);
            }
            return false;
        };
        if !player.spend_resources(&charged_cost, economy_events) {
            // Race residual: money spent between can_make and charge.
            if let Some(door) = reserved_exit_door {
                self.unreserve_airfield_door_for_exit(producer_id, door);
            }
            self.try_eva_insufficient_funds(player_id);
            return false;
        }

        // Door reservation and the money debit leave the validated queue in place.
        self
            .objects
            .get_mut(&producer_id)
            .and_then(|producer| producer.work.building_data.as_mut())
            .expect("validated production queue")
            .push_authorized_unit(template_name, quantity, total_time, charged_cost);
        if science_gated {
            self.behavior.upgrade_effects.stealth_fighter_science.record_production_enqueue();
        }
        true
    }

    #[cfg(test)]
    /// Unlock a science for a team.
    ///
    /// Fail-closed: not full PrerequisiteSciences rank tree / control-bar UI.
    pub fn unlock_team_science(&mut self, team: Team, science_name: &str) -> bool {
        use crate::game_logic::host_stealth_fighter::is_stealth_fighter_science;
        use crate::game_logic::host_unit_training::is_unit_training_science;

        let player_id = {
            let Some(player) = self.get_player_mut_by_team(team) else {
                return false;
            };
            if !player.unlock_science(science_name) {
                return false;
            }
            player.id
        };
        if is_stealth_fighter_science(science_name) {
            self.behavior.upgrade_effects.stealth_fighter_science.record_science_unlock();
        }
        if is_unit_training_science(science_name) {
            self.behavior.upgrade_effects.unit_training.record_science_unlock();
        }
        self.on_special_power_science_creation(player_id, science_name);
        true
    }

    /// Record a SCIENCE_StealthFighter unlock.
    pub fn record_stealth_fighter_science_unlock(&mut self) {
        self.behavior.upgrade_effects.stealth_fighter_science.record_science_unlock();
    }

    /// Host SCIENCE_StealthFighter registry.
    pub fn stealth_fighter_science(
        &self,
    ) -> &crate::game_logic::host_stealth_fighter::HostStealthFighterRegistry {
        &self.behavior.upgrade_effects.stealth_fighter_science
    }
}
