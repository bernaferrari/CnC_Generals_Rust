//! Delivery of live GameClient Control Bar actions into Main's host world.
//!
//! GameClient keeps the original C++ message-stream route for standalone use.
//! The executable deliberately has a different, Rust-owned simulation world,
//! so an enabled bridge must translate the typed UI request here instead of
//! allowing a click to mutate an unused legacy GameLogic singleton.

#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]

use super::*;
use game_client::gui::control_bar::{
    HostControlBarPublishedRequest, HostControlBarRequest, HostControlBarTarget, QueueProductionType,
    take_host_control_bar_published_requests,
};
use game_engine::common::message_stream::CommandType as LegacyCommandType;

const COMMAND_OPTION_ONE: u32 = 0x0000_2000;
const COMMAND_OPTION_TWO: u32 = 0x0000_4000;
const COMMAND_OPTION_THREE: u32 = 0x0000_8000;

#[cfg(test)]
use super::popup_pause::{PopupPauseTransition, resolve_popup_pause_transition};

#[inline]
fn host_control_bar_request_allowed_in_state(
    in_game: bool,
    paused_popup_ack_only: bool,
    request: &HostControlBarRequest,
) -> bool {
    in_game
        || (paused_popup_ack_only
            && matches!(
                request,
                HostControlBarRequest::DismissInGamePopupMessage { .. }
            ))
}

#[inline]
fn host_control_bar_bridge_is_offline_product_mode(
    mode: Option<crate::game_logic::GameMode>,
) -> bool {
    matches!(
        mode,
        Some(crate::game_logic::GameMode::SinglePlayer | crate::game_logic::GameMode::Skirmish)
    )
}

/// A host popup acknowledgement is meaningful only for the one live retained
/// popup.  Zero and missing identities fail closed; in particular, a queued
/// ButtonOk/Esc for old popup A must never consume replacement popup B.
#[inline]
fn popup_acknowledgement_matches_active_generation(
    active_popup_generation: Option<usize>,
    popup_generation: usize,
) -> bool {
    popup_generation != 0 && active_popup_generation == Some(popup_generation)
}

/// Keep click-time modifiers with each callback, even when multiple input
/// events arrive before a single simulation tick.
pub(super) struct CapturedBarInput {
    published: HostControlBarPublishedRequest,
    quantity: u32,
}

impl CapturedBarInput {
    fn new(published: HostControlBarPublishedRequest, keys: &HashSet<Key>) -> Self {
        let quantity = if keys.contains(&Key::Named(NamedKey::Control)) {
            9 // C++ DEFAULT_PRODUCTION_QUEUE_LIMIT.
        } else if keys.contains(&Key::Named(NamedKey::Shift)) {
            5
        } else {
            1
        };
        Self { published, quantity }
    }
}

impl CnCGameEngine {
    /// Defer validation and execution to the ordinary authority boundary.
    pub(super) fn capture_control_bar_inputs(&mut self) {
        let Some(ui) = self.control.game_client.in_game_ui_subsystem_mut() else {
            return;
        };
        for request in take_host_control_bar_published_requests(ui) {
            self.orders.pending_bar_inputs
                .push(CapturedBarInput::new(request, &self.keyboard.keys_pressed));
        }
    }

    /// Drain Control Bar work at the single-authority boundary.
    ///
    /// Requests are validated against the immutable presentation snapshot
    /// before they are allowed to alter Main's host world.  That prevents a
    /// stale UI context, an enemy id, or a legacy object id from being treated
    /// as an authority command merely because it reached this queue.
    pub(crate) fn host_tick_control_bar_bridge(&mut self) {
        // Include requests published outside a native input callback.
        self.capture_control_bar_inputs();
        let requests = std::mem::take(&mut self.orders.pending_bar_inputs);
        if requests.is_empty() {
            return;
        }

        let in_game = matches!(self.transition.current_state, GameState::InGame);
        let paused_popup_ack_only = matches!(self.transition.current_state, GameState::Paused);
        if !in_game && !paused_popup_ack_only {
            debug!(
                "discarded {} Control Bar requests outside an in-game offline world",
                requests.len()
            );
            return;
        }

        // C++ ControlBar callbacks emit normal game messages, which
        // CommandXlat destroys while InGameUI input is disabled.  The script
        // popup acknowledgement is modal system input and remains allowed.
        let world_input_enabled = self.lookat_input_enabled();

        // C++ `ControlBar::processCommand` appends the same `MSG_*` for every
        // game mode (ControlBarCommandProcessing.cpp:161-884), so the host
        // executor drains published requests mode-agnostically. Nothing here
        // may disable the bridge or swallow a queued request: the first click
        // of a LAN/Internet session is a command like any other.
        for CapturedBarInput { published, quantity } in requests {
            if !world_input_enabled
                && !matches!(
                    &published.request,
                    HostControlBarRequest::DismissInGamePopupMessage { .. }
                )
            {
                debug!("discarded Control Bar gameplay request while input is disabled");
                continue;
            }
            // A popup can own a pause while the runtime is in Paused.  Its
            // acknowledgement must reach Main, but every world-mutating
            // ControlBar action remains InGame-only.
            if !host_control_bar_request_allowed_in_state(
                in_game,
                paused_popup_ack_only,
                &published.request,
            ) {
                debug!("discarded non-popup Control Bar request while paused");
                continue;
            }
            self.host_apply_control_bar_request(
                published.request,
                published.input_provenance.is_physical_window_mouse_input(),
                quantity,
            );
        }
    }

    fn host_apply_control_bar_request(
        &mut self,
        request: HostControlBarRequest,
        physical_os_input: bool,
        quantity: u32,
    ) {
        match request {
            HostControlBarRequest::SelectNextIdleWorker => {
                self.host_select_next_idle_worker_from_control_bar();
            }
            HostControlBarRequest::CancelStructurePlacement => {
                self.cancel_structure_placement_from_ui();
            }
            HostControlBarRequest::DismissInGamePopupMessage { popup_generation } => {
                self.host_dismiss_in_game_popup_message(popup_generation);
            }
            HostControlBarRequest::Production {
                template_name,
                producer_ids,
                player_id,
                ..
            } => {
                let mut producers = self.host_control_bar_local_selection(player_id, &producer_ids);
                producers.retain(|id| self.ui_object_can_produce(*id));
                if template_name.trim().is_empty() || producers.is_empty() {
                    self.host_reject_control_bar_request(
                        "production requires a local live producer",
                    );
                    return;
                }
                self.host_set_selection(player_id, producers);
                self.queue_unit_production_from_ui(&template_name, quantity);
                self.host.interactive_playability.note_control_bar_production(
                    self.host_control_bar_evidence_eligible(physical_os_input),
                );
            }
            HostControlBarRequest::Upgrade {
                upgrade_name,
                selected_object_ids,
                player_id,
                ..
            } => {
                let selected =
                    self.host_control_bar_local_selection(player_id, &selected_object_ids);
                if upgrade_name.trim().is_empty() || selected.is_empty() {
                    self.host_reject_control_bar_request(
                        "upgrade requires local selected object(s)",
                    );
                    return;
                }
                self.host_set_selection(player_id, selected.clone());
                self.host_control_bar_queue_command(
                    player_id,
                    selected,
                    crate::command_system::CommandType::QueueUpgrade { upgrade_name },
                );
            }
            HostControlBarRequest::DirectCommand {
                command_name,
                command_type,
                options,
                weapon_slot,
                max_shots_to_fire,
                object_name,
                upgrade_name: _,
                selected_object_ids,
                player_id,
                source: _,
                science_names,
                special_power_name,
                special_power_id: _,
                exit_object_id,
            } => self.host_apply_control_bar_direct(
                &command_name,
                command_type,
                options,
                weapon_slot,
                max_shots_to_fire,
                object_name.as_deref(),
                &selected_object_ids,
                player_id,
                &science_names,
                special_power_name.as_deref(),
                exit_object_id,
            ),
            HostControlBarRequest::ArmTarget {
                command_name,
                command_type,
                options,
                weapon_slot,
                max_shots_to_fire,
                object_name: _,
                upgrade_name: _,
                selected_object_ids,
                player_id,
                source: _,
                source_object_id: _,
                target,
            } => self.host_apply_control_bar_target(
                &command_name,
                command_type,
                options,
                weapon_slot,
                max_shots_to_fire,
                &selected_object_ids,
                player_id,
                target,
                physical_os_input,
            ),
            HostControlBarRequest::QueueCancel {
                player_id,
                selected_object_ids,
                producer_id,
                production_id,
                production_type,
                upgrade_name,
                queue_index,
            } => self.host_apply_control_bar_cancel(
                player_id,
                &selected_object_ids,
                crate::game_logic::ObjectId(producer_id),
                production_id,
                production_type,
                &upgrade_name,
                queue_index,
            ),
            HostControlBarRequest::ProductionPause {
                player_id,
                selected_object_ids,
                producer_id,
                paused,
            } => {
                let producer = crate::game_logic::ObjectId(producer_id);
                let selected =
                    self.host_control_bar_local_selection(player_id, &selected_object_ids);
                if !selected.contains(&producer) || !self.ui_object_can_produce(producer) {
                    self.host_reject_control_bar_request(
                        "production pause requires its local producer selection",
                    );
                    return;
                }
                self.host_set_selection(player_id, selected);
                self.host_control_bar_queue_command(
                    player_id,
                    vec![producer],
                    crate::command_system::CommandType::SetProductionPaused { paused },
                );
            }
        }
    }

    /// Main owns the only offline world, so consume the single active popup
    /// residual before clearing the GameClient WND.  The mission-script queue
    /// was already consumed at its normal evaluator boundary; this is only
    /// the C++-equivalent presentation mirror.
    pub(super) fn host_dismiss_in_game_popup_message(&mut self, popup_generation: usize) {
        if !popup_acknowledgement_matches_active_generation(
            self.game_logic.active_popup_message_generation(),
            popup_generation,
        ) {
            debug!(
                "ignored stale InGamePopupMessage acknowledgement generation {}",
                popup_generation
            );
            return;
        }

        self.game_logic.take_popup_message_requests();
        self.host_clear_active_popup_presentation();
        // The host record is retired first. Destroy callbacks still observe
        // the paused outgoing world, as in clearPopupMessageData in C++.
        self.control.game_client.clear_owned_popup_message();
        // Preserve independent pause owners when releasing this popup's pause.
        self.host_reconcile_active_popup_pause(None);
    }

    /// A full offline-world boundary invalidates both C++'s visible popup WND
    /// and Main's mirror before a new map/reset world can accept UI input.
    /// Keep this narrower than a full Control Bar clear: only popup ACKs are
    /// invalidated, while unrelated controls retain their own boundary rules.
    pub(super) fn host_invalidate_active_popup_for_world_boundary(&mut self) {
        self.game_logic.take_popup_message_requests();
        self.host_clear_active_popup_presentation();
        // Destroy callbacks observe the outgoing paused world before release.
        self.control.game_client.clear_owned_popup_message();
        self.host_reconcile_active_popup_pause(None);
    }

    fn host_clear_active_popup_presentation(&mut self) {
        if let Some(pres) = self.render.render_pipeline.presentation_frame_mut() {
            pres.messages.pending_popup_messages.clear();
        }
        if let Some(pres) = self
            .last_presentation_frame
            .as_mut()
            .map(std::sync::Arc::make_mut)
        {
            pres.messages.pending_popup_messages.clear();
        }
        if let Some(ui) = self.control.last_ui_state.as_mut() {
            ui.pending_popup_messages.clear();
        }
    }

    /// C++ ControlBarCommandProcessing.cpp:167-178 — first SINGLE_USE click greys the strip.
    fn host_mark_single_use_command_if_needed(
        &mut self,
        options: u32,
        selected: impl IntoIterator<Item = crate::game_logic::ObjectId>,
    ) {
        if options
            & crate::game_logic::host_production_buildable_command_residual::COMMAND_OPTION_SINGLE_USE_COMMAND
            == 0
        {
            return;
        }
        for id in selected {
            if let Some(obj) = self.game_logic.host_object_mut(id) {
                obj.mark_single_use_command_used();
            }
        }
    }

    fn host_apply_control_bar_direct(
        &mut self,
        command_name: &str,
        command_type: LegacyCommandType,
        options: u32,
        weapon_slot: Option<u32>,
        max_shots_to_fire: Option<i32>,
        object_name: Option<&str>,
        selected_object_ids: &[u32],
        player_id: u32,
        science_names: &[String],
        special_power_name: Option<&str>,
        exit_object_id: Option<u32>,
    ) {
        if !self.host_control_bar_is_local_player(player_id) {
            return;
        }
        if self.orders.pending_structure_placement.is_some() {
            self.cancel_structure_placement_from_ui();
        }

        if command_type == LegacyCommandType::PurchaseScience {
            let Some(science_name) = science_names.iter().find(|name| {
                !name.trim().is_empty()
                    && self
                        .host_game_logic()
                        .player_can_purchase_science(player_id, name)
            }) else {
                self.host_reject_control_bar_request(
                    "science button has no purchasable exact science",
                );
                return;
            };
            self.host_control_bar_queue_command(
                player_id,
                Vec::new(),
                crate::command_system::CommandType::PurchaseScience {
                    science_name: science_name.clone(),
                },
            );
            return;
        }

        if command_type == LegacyCommandType::MetaSelectMatchingUnits {
            let Some(template_name) = object_name.filter(|name| !name.trim().is_empty()) else {
                self.host_reject_control_bar_request(
                    "select-matching-units lacks an exact template name",
                );
                return;
            };
            let Some(frame) = self.last_presentation_frame.as_ref() else {
                self.host_reject_control_bar_request(
                    "select-matching-units requires an in-game presentation frame",
                );
                return;
            };
            let selected: Vec<_> = frame
                .objects
                .iter()
                .filter(|object| {
                    object.team == frame.local_team()
                        && object.template_name.eq_ignore_ascii_case(template_name)
                        && crate::unit_control::UnitControlSystem::presentation_is_selectable(
                            object,
                        )
                })
                .map(|object| object.id)
                .collect();
            if selected.is_empty() {
                self.host_reject_control_bar_request(
                    "select-matching-units found no local selectable matches",
                );
                return;
            }
            self.host_set_selection(player_id, selected);
            return;
        }

        let shortcut_source = if let Some(power_name) = special_power_name {
            match self
                .game_logic
                .shortcut_command_source(player_id, command_name, power_name)
            {
                Ok(source) => source,
                Err(reason) => {
                    self.host_reject_control_bar_request(reason);
                    return;
                }
            }
        } else {
            None
        };
        let selected = shortcut_source.map_or_else(
            || self.host_control_bar_local_selection(player_id, selected_object_ids),
            |source| vec![source],
        );
        if selected.is_empty()
            && !self.host_control_bar_command_allows_empty_selection(command_type)
        {
            self.host_reject_control_bar_request(
                "direct command has no local selectable selection",
            );
            return;
        }
        if shortcut_source.is_none() {
            self.host_mark_single_use_command_if_needed(options, selected.iter().copied());
        }
        if shortcut_source.is_none() && !selected.is_empty() {
            self.host_set_selection(player_id, selected.clone());
        }

        // C++ GameLogicDispatch.cpp:978-1004 MSG_EXIT: argument 0 is the
        // occupant (`m_containData.objectID`). Fail-closed without it — do
        // not dump the container (that is MSG_EVACUATE).
        if command_type == LegacyCommandType::Exit {
            let Some(occupant) = exit_object_id.filter(|id| *id != 0) else {
                self.host_reject_control_bar_request("EXIT requires occupant object id");
                return;
            };
            let occupant_id = crate::game_logic::ObjectId(occupant);
            let occupant_ok = self.last_presentation_frame.as_ref().is_some_and(|frame| {
                frame.objects.iter().any(|object| {
                    object.id == occupant_id
                        && !object.destroyed
                        && object.team == frame.local_team()
                })
            });
            if !occupant_ok {
                self.host_reject_control_bar_request("EXIT occupant is not a live local unit");
                return;
            }
            self.host_control_bar_queue_command(
                player_id,
                vec![occupant_id],
                crate::command_system::CommandType::Exit,
            );
            return;
        }

        if let Some(special_power_name) = special_power_name {
            let special_key = host_control_bar_key(special_power_name);
            if special_key.contains("remotecharge")
                && host_control_bar_key(command_name).contains("detonate")
            {
                self.host_control_bar_queue_command(
                    player_id,
                    selected,
                    crate::command_system::CommandType::DetonateRemoteDemoCharges,
                );
                return;
            }
            if special_key == "specialabilitychangebattleplans" {
                let Some(power_type) = host_control_bar_battle_plan_from_options(options) else {
                    self.host_reject_control_bar_request(
                        "battle-plan button has no single retail option bit",
                    );
                    return;
                };
                self.host_control_bar_queue_command(
                    player_id,
                    selected,
                    crate::command_system::CommandType::DoSpecialPower {
                        power_type,
                        target: crate::command_system::PowerTarget::None,
                    },
                );
                return;
            }
            if let Some(power_type) =
                crate::command_system::special_power_type_from_template_name(special_power_name)
            {
                if power_type == crate::command_system::SpecialPowerType::HackerDisableBuilding
                    && !self.host_control_bar_selection_has_ready_hacker_disable(&selected)
                {
                    self.host_reject_control_bar_request(
                        "Hacker Disable Building requires a ready paired module",
                    );
                    return;
                }
                self.host_control_bar_queue_command(
                    player_id,
                    selected,
                    crate::command_system::CommandType::DoSpecialPower {
                        power_type,
                        target: crate::command_system::PowerTarget::None,
                    },
                );
                return;
            }
            self.host_reject_control_bar_request("unmapped exact SpecialPower name");
            return;
        }

        // C++ ControlBarCommandProcessing.cpp:799-808: targetless FIRE_WEAPON
        // emits MSG_DO_WEAPON(weaponSlot, maxShotsToFire), which locks the slot
        // temporarily and invokes groupAttackPosition(NULL, maxShotsToFire).
        // Keep the Demo_Command_TertiarySuicide command variant for existing
        // Demo suicide dispatch, and route all other targetless FIRE_WEAPON
        // buttons (Command_BombTruckDetonateNow, Command_DetonateFakeBuilding,
        // Command_DetonateConvoyTruckNuke, Slth_Command_BattleBusBuildSlthTrap,
        // etc.) through CommandType::DoWeapon with WeaponTarget::None.
        if command_type == LegacyCommandType::DoAttackObject {
            if host_control_bar_is_exact_retail_button(command_name, "Demo_Command_TertiarySuicide")
            {
                self.host_control_bar_queue_command(
                    player_id,
                    selected,
                    crate::command_system::CommandType::DemoTertiarySuicide,
                );
            } else {
                match host_control_bar_targetless_weapon_command(weapon_slot, max_shots_to_fire) {
                    Ok(command) => self.host_control_bar_queue_command(player_id, selected, command),
                    Err(reason) => self.host_reject_control_bar_request(reason),
                }
            }
            return;
        }

        match host_control_bar_direct_action(command_type, command_name, weapon_slot) {
            Ok(action) => self.host_apply_control_bar_direct_action(player_id, selected, action),
            Err(reason) => self.host_reject_control_bar_request(reason),
        }
    }

    fn host_apply_control_bar_direct_action(
        &mut self,
        player_id: u32,
        selected: Vec<crate::game_logic::ObjectId>,
        action: HostControlBarDirectAction,
    ) {
        match action {
            HostControlBarDirectAction::Queue(command_type) => {
                self.host_control_bar_queue_command(player_id, selected, command_type);
            }
            HostControlBarDirectAction::FirstSelectedObject(action) => {
                let Some(object_id) = selected.first().copied() else {
                    self.host_reject_control_bar_request(
                        "selected-object Control Bar command has no local selection",
                    );
                    return;
                };
                let command_type = match action {
                    HostControlBarFirstSelectedObjectAction::CancelConstruction => {
                        crate::command_system::CommandType::DozerCancelConstruct { object_id }
                    }
                };
                self.host_control_bar_queue_command(player_id, selected, command_type);
            }
            HostControlBarDirectAction::LockWeapon(slot) => {
                // C++ MSG_SWITCH_WEAPONS locks the button's explicit slot.
                self.host_control_bar_queue_command(
                    player_id,
                    selected,
                    crate::command_system::CommandType::SwitchWeapons { slot },
                );
            }
            HostControlBarDirectAction::ArmUnitAbility(ability) => {
                self.arm_pending_unit_ability(ability);
            }
        }
    }

    fn host_apply_control_bar_target(
        &mut self,
        command_name: &str,
        command_type: LegacyCommandType,
        options: u32,
        weapon_slot: Option<u32>,
        max_shots_to_fire: Option<i32>,
        selected_object_ids: &[u32],
        player_id: u32,
        target: HostControlBarTarget,
        physical_os_input: bool,
    ) {
        if !self.host_control_bar_is_local_player(player_id) {
            return;
        }
        if !matches!(
            &target,
            HostControlBarTarget::DozerConstruct { .. }
                | HostControlBarTarget::SpecialPowerConstruct { .. }
        ) && self.orders.pending_structure_placement.is_some()
        {
            self.cancel_structure_placement_from_ui();
        }
        let generic_action = match &target {
            HostControlBarTarget::Generic => {
                match host_control_bar_generic_target_action(
                    command_type,
                    command_name,
                    weapon_slot,
                    options,
                    max_shots_to_fire,
                ) {
                    Ok(action) => Some(action),
                    Err(reason) => {
                        self.host_reject_control_bar_request(reason);
                        return;
                    }
                }
            }
            HostControlBarTarget::DozerConstruct { .. }
            | HostControlBarTarget::SpecialPower { .. }
            | HostControlBarTarget::SpecialPowerConstruct { .. } => None,
        };
        let shortcut_power_name = match &target {
            HostControlBarTarget::SpecialPower {
                special_power_name, ..
            } => Some(special_power_name.as_str()),
            HostControlBarTarget::SpecialPowerConstruct {
                special_power_name,
                from_shortcut: true,
                ..
            } => Some(special_power_name.as_str()),
            _ => None,
        };
        let shortcut_source = if let Some(special_power_name) = shortcut_power_name {
            match self.game_logic.shortcut_command_source(
                player_id,
                command_name,
                special_power_name,
            ) {
                Ok(source) => source,
                Err(reason) => {
                    self.host_reject_control_bar_request(reason);
                    return;
                }
            }
        } else {
            None
        };
        let selected = shortcut_source.map_or_else(
            || self.host_control_bar_local_selection(player_id, selected_object_ids),
            |source| vec![source],
        );
        let generic_allows_empty_selection = matches!(
            generic_action.as_ref(),
            Some(HostControlBarGenericTargetAction::PlaceBeacon)
        );
        if selected.is_empty() && !generic_allows_empty_selection {
            self.host_reject_control_bar_request(
                "target command has no local selectable selection",
            );
            return;
        }
        if shortcut_source.is_none() {
            self.host_mark_single_use_command_if_needed(options, selected.iter().copied());
        }
        let selected_has_dozer = selected.iter().any(|id| self.ui_object_is_dozer(*id));
        if shortcut_source.is_none() && !selected.is_empty() {
            // The frozen HDB readiness gate below must inspect the exact same
            // vetted selection after this UI-side selection update.  Preserve
            // the small object-id vector rather than recomputing it from live
            // input (which could admit a changed selection).
            self.host_set_selection(player_id, selected.clone());
        }

        match target {
            HostControlBarTarget::DozerConstruct { template_name } => {
                if template_name.trim().is_empty() {
                    self.host_reject_control_bar_request("dozer construction has no template name");
                    return;
                }
                if !selected_has_dozer {
                    self.host_reject_control_bar_request(
                        "dozer construction requires a local live dozer or worker",
                    );
                    return;
                }
                // C++ ControlBarCommandProcessing.cpp:222-247: gate placement
                // entry on TheBuildAssistant->canMakeUnit(obj, whatToBuild)
                // and abort with the exact message / EVA on NO_MONEY,
                // QUEUE_FULL, PARKING_PLACES_FULL, or MAXED_OUT_FOR_PLAYER.
                if let Some(dozer_id) = selected
                    .iter()
                    .copied()
                    .find(|id| self.ui_object_is_dozer(*id))
                {
                    let cmt = self
                        .game_logic
                        .can_make_unit_for_place(dozer_id, &template_name);
                    if self.report_placement_can_make_failure(cmt) {
                        return;
                    }
                }
                self.begin_structure_placement_from_ui(&template_name);
                self.host.interactive_playability.note_control_bar_construct_arm(
                    self.host_control_bar_evidence_eligible(physical_os_input),
                );
            }
            HostControlBarTarget::SpecialPower {
                special_power_name,
                special_power_id: _,
            } => {
                let special_key = host_control_bar_key(&special_power_name);
                if special_key == "specialabilityboobytrap" {
                    self.arm_pending_unit_ability(PendingUnitAbility::PlantBoobyTrap);
                    return;
                }
                let Some(power_type) = crate::command_system::special_power_type_from_template_name(
                    &special_power_name,
                ) else {
                    self.host_reject_control_bar_request(
                        "target special has no exact host mapping",
                    );
                    return;
                };
                if power_type == crate::command_system::SpecialPowerType::HackerDisableBuilding
                    && !self.host_control_bar_selection_has_ready_hacker_disable(&selected)
                {
                    self.host_reject_control_bar_request(
                        "Hacker Disable Building requires a ready paired module",
                    );
                    return;
                }
                let cursor = Self::radius_cursor_type_for_special_power(&power_type);
                self.orders.pending_map_command = Some(if shortcut_source.is_some() {
                    PendingMapCommand::ShortcutSpecialPower {
                        power_type,
                        command_name: command_name.to_owned(),
                        power_name: special_power_name,
                        options,
                    }
                } else {
                    PendingMapCommand::SpecialPower(power_type)
                });
                self.arm_radius_cursor_for_pending(cursor);
            }
            HostControlBarTarget::SpecialPowerConstruct {
                special_power_name,
                special_power_id: _,
                template_name,
                from_shortcut: _,
            } => {
                if template_name.trim().is_empty() {
                    self.host_reject_control_bar_request(
                        "special-power construction has no target template",
                    );
                    return;
                }
                if crate::command_system::special_power_type_from_template_name(&special_power_name)
                    .is_none()
                {
                    self.host_reject_control_bar_request(
                        "special-power construction has no exact host power mapping",
                    );
                    return;
                }
                let Some(producer_id) = selected.first().copied() else {
                    self.host_reject_control_bar_request(
                        "special-power construction has no receiving producer",
                    );
                    return;
                };
                // C++ ControlBarCommandProcessing checks CanMake before it
                // stores the button on ProductionUpdate. The receiving
                // command set and producer decide whether this exact button
                // may arm; UI metadata alone cannot grant the bypass.
                let cmt = self
                    .game_logic
                    .can_make_unit_for_place(producer_id, &template_name);
                if self.report_placement_can_make_failure(cmt) {
                    return;
                }
                self.begin_structure_placement_from_ui_for_source(&template_name, producer_id);
                if !self.game_logic.arm_special_power_construction(
                    producer_id,
                    command_name,
                    &special_power_name,
                    options,
                    &template_name,
                ) {
                    self.cancel_structure_placement_from_ui();
                    self.host_reject_control_bar_request(
                        "special-power construction button is not admitted for this producer",
                    );
                    return;
                }
                self.host.interactive_playability.note_control_bar_construct_arm(
                    self.host_control_bar_evidence_eligible(physical_os_input),
                );
            }
            HostControlBarTarget::Generic => match generic_action {
                Some(HostControlBarGenericTargetAction::Weapon(weapon)) => {
                    // C++ ControlBarCommandProcessing sends
                    // MSG_SET_MINE_CLEARING_DETAIL while the *retail option*
                    // is armed, before its normal MSG_DO_WEAPON_AT_LOCATION.
                    // Queue the detail order on the exact vetted selection;
                    // neither a command-button name nor a unit template is
                    // authority for this behavior.
                    let uses_mine_clearing_weapon_set = weapon.uses_mine_clearing_weapon_set();
                    if uses_mine_clearing_weapon_set {
                        self.host_control_bar_queue_command(
                            player_id,
                            selected.clone(),
                            crate::command_system::CommandType::SetMineClearingDetail {
                                enabled: true,
                            },
                        );
                    }
                    self.orders.pending_map_command = Some(PendingMapCommand::Weapon(weapon));
                    self.arm_radius_cursor_for_pending(if uses_mine_clearing_weapon_set {
                        "CLEARMINES"
                    } else {
                        "ATTACK_DAMAGE_AREA"
                    });
                }
                Some(HostControlBarGenericTargetAction::UnitAbility(ability)) => {
                    self.arm_pending_unit_ability(ability);
                }
                Some(HostControlBarGenericTargetAction::AttackMove) => {
                    self.toggle_attack_move_from_ui();
                }
                Some(HostControlBarGenericTargetAction::Guard(mode)) => {
                    self.orders.pending_map_command = Some(PendingMapCommand::Guard(mode));
                    self.arm_radius_cursor_for_pending("GUARD_AREA");
                }
                Some(HostControlBarGenericTargetAction::SetRallyPoint) => {
                    self.orders.pending_map_command = Some(PendingMapCommand::SetRallyPoint);
                    self.arm_radius_cursor_for_pending("FRIENDLY_SPECIALPOWER");
                }
                Some(HostControlBarGenericTargetAction::CombatDrop(combat_drop)) => {
                    self.orders.pending_map_command = Some(PendingMapCommand::CombatDrop(combat_drop));
                    self.arm_radius_cursor_for_pending("COMBATDROP");
                }
                Some(HostControlBarGenericTargetAction::PlaceBeacon) => {
                    if !crate::command_executor::host_local_player_can_place_beacon(
                        &self.game_logic,
                        player_id,
                    ) {
                        self.host_reject_control_bar_request(
                            "place beacon is disabled at MaxBeaconsPerPlayer",
                        );
                        return;
                    }
                    self.orders.pending_map_command = Some(PendingMapCommand::PlaceBeacon);
                    self.arm_radius_cursor_for_pending("RADAR");
                }
                None => self.host_reject_control_bar_request(
                    "target command reached the host without a typed translation",
                ),
            },
        }
    }
    fn host_apply_control_bar_cancel(
        &mut self,
        player_id: u32,
        selected_object_ids: &[u32],
        producer: crate::game_logic::ObjectId,
        production_id: u32,
        production_type: QueueProductionType,
        upgrade_name: &str,
        queue_index: usize,
    ) {
        let selected = self.host_control_bar_local_selection(player_id, selected_object_ids);
        if !selected.contains(&producer) || !self.ui_object_can_produce(producer) {
            self.host_reject_control_bar_request(
                "production cancellation requires its local producer selection",
            );
            return;
        }
        let queue_len = self
            .presentation_ro(producer)
            .map(|object| object.production.queue.len())
            .unwrap_or(0);
        // C++ ControlBarCommandProcessing.cpp:466-479 uses
        // `m_queueData[i].productionID`. Host ProductionItem has no stored
        // production ID; GameClient often aliases production_id = queue_index.
        let Some(cancel_index) =
            resolve_host_queue_cancel_index(production_id, queue_index, queue_len)
        else {
            self.host_reject_control_bar_request("production cancellation queue entry is stale");
            return;
        };
        let Some(item) = self
            .presentation_ro(producer)
            .and_then(|object| object.production.queue.get(cancel_index).cloned())
        else {
            self.host_reject_control_bar_request("production cancellation queue entry is stale");
            return;
        };
        let type_matches = match production_type {
            QueueProductionType::Unit => !item.is_upgrade,
            QueueProductionType::Upgrade => {
                item.is_upgrade
                    && (upgrade_name.trim().is_empty()
                        || item.template_name.eq_ignore_ascii_case(upgrade_name))
            }
            QueueProductionType::Invalid => false,
        };
        if !type_matches {
            self.host_reject_control_bar_request(
                "production cancellation does not match the displayed queue entry",
            );
            return;
        }
        self.host_set_selection(player_id, selected);
        if self.host_queue_cancel_production_at_index(player_id, producer, cancel_index) {
            self.play_sound_effect(SoundType::Command);
        } else {
            self.host_reject_control_bar_request(
                "production cancellation queue entry is stale",
            );
        }
    }

    fn host_control_bar_local_selection(
        &self,
        player_id: u32,
        ids: &[u32],
    ) -> Vec<crate::game_logic::ObjectId> {
        if !self.host_control_bar_is_local_player(player_id) {
            return Vec::new();
        }
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return Vec::new();
        };
        let mut selected = Vec::new();
        for raw_id in ids {
            let id = crate::game_logic::ObjectId(*raw_id);
            if selected.contains(&id) {
                continue;
            }
            let valid = frame.objects.iter().any(|object| {
                object.id == id
                    && object.team == frame.local_team()
                    && crate::unit_control::UnitControlSystem::presentation_is_selectable(object)
            });
            if valid {
                selected.push(id);
            }
        }
        selected
    }

    fn host_control_bar_is_local_player(&self, player_id: u32) -> bool {
        if player_id == self.local_player_id_for_ui() {
            true
        } else {
            debug!(
                "discarded Control Bar request for player {player_id}; local authoritative player is {}",
                self.local_player_id_for_ui()
            );
            false
        }
    }

    /// Physical Control Bar evidence is meaningful only in the same offline,
    /// visible session this bridge is allowed to mutate.  A host control file,
    /// direct helper call, headless process, or multiplayer/replay request
    /// cannot promote the acceptance latch.
    fn host_control_bar_evidence_eligible(&self, physical_os_input: bool) -> bool {
        physical_os_input
            && !self.host.headless
            && self.runtime_host_window_visible()
            && matches!(self.transition.current_state, GameState::InGame)
            && host_control_bar_bridge_is_offline_product_mode(self.match_view.game_mode)
    }

    fn host_control_bar_command_allows_empty_selection(
        &self,
        command_type: LegacyCommandType,
    ) -> bool {
        matches!(
            command_type,
            LegacyCommandType::DoStop
                | LegacyCommandType::DoScatter
                | LegacyCommandType::MetaScatter
                | LegacyCommandType::MetaViewCommandCenter
                | LegacyCommandType::MetaViewLastRadarEvent
                | LegacyCommandType::RemoveBeacon
                | LegacyCommandType::MetaRemoveBeacon
        )
    }

    #[cfg(feature = "gpui-menu")]
    pub(super) fn cancel_builder_site(
        &mut self,
        builder: crate::game_logic::ObjectId,
        site: crate::game_logic::ObjectId,
    ) {
        let player = self.local_player_id_for_ui();
        if !self.host_effective_input_enabled()
            || self.presentation_or_boot_in_replay_game()
            || self.ui_selected_ids(player).as_slice() != [builder]
            || !self.game_logic.host_object(builder).is_some_and(|worker| {
                worker.owner_player_id == Some(player)
                    && worker.dozer_task_build_target() == Some(site)
            })
            || !self.game_logic.host_object(site).is_some_and(|building| {
                building.owner_player_id == Some(player)
                    && building.status.under_construction
                    && !building.status.sold
            })
        {
            return;
        }
        // The command carries the site ID explicitly. Leave the builder selected.
        self.host_control_bar_queue_command(
            player,
            vec![site],
            crate::command_system::CommandType::DozerCancelConstruct { object_id: site },
        );
    }

    /// Admit a Control Bar user command without executing it at input time.
    /// Validation, selection mirroring, target arming, and single-use greying
    /// remain synchronous in the caller; the logic-frame command phase executes.
    fn host_control_bar_queue_command(
        &mut self,
        player_id: u32,
        selected_units: Vec<crate::game_logic::ObjectId>,
        command_type: crate::command_system::CommandType,
    ) {
        self.host_admit_user_command(crate::command_system::GameCommand {
            command_type,
            player_id,
            command_id: 0,
            timestamp: crate::platform::wall_time_now(),
            selected_units,
            modifier_keys: crate::command_system::ModifierKeys {
                shift: self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Shift)),
                ctrl: self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Control)),
                alt: self.keyboard.keys_pressed.contains(&Key::Named(NamedKey::Alt)),
            },
        });
    }
}

/// A fully typed immediate Control Bar operation.  Keeping this separate from
/// button names means a newly parsed legacy command cannot accidentally take a
/// nearby legacy name-parser path with different semantics.
#[derive(Debug, Clone, PartialEq)]
enum HostControlBarDirectAction {
    Queue(crate::command_system::CommandType),
    FirstSelectedObject(HostControlBarFirstSelectedObjectAction),
    /// C++ `MSG_SWITCH_WEAPONS`: a permanent lock for one explicit slot.
    LockWeapon(u8),
    /// A legacy target command whose button was published direct despite its
    /// exact retail identity proving that it must arm a target interaction.
    ArmUnitAbility(PendingUnitAbility),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HostControlBarFirstSelectedObjectAction {
    CancelConstruction,
}

/// A non-special target mode awaiting the next map/object click.
#[derive(Debug, Clone, PartialEq, Eq)]
enum HostControlBarGenericTargetAction {
    Weapon(PendingWeaponCommand),
    UnitAbility(PendingUnitAbility),
    AttackMove,
    Guard(crate::game_logic::GuardMode),
    SetRallyPoint,
    CombatDrop(PendingCombatDropCommand),
    PlaceBeacon,
}

/// Translate only legacy command types that have a corresponding Main command.
///
/// This intentionally does not call the name-based UI compatibility method:
/// command names are presentation identifiers, while the parsed C++ command
/// type is the authority for immediate behavior.  Unknown or incomplete
/// legacy payloads reject at the bridge rather than being guessed into a
/// different host action.
fn host_control_bar_targetless_weapon_command(
    weapon_slot: Option<u32>,
    max_shots_to_fire: Option<i32>,
) -> Result<crate::command_system::CommandType, &'static str> {
    let Some(slot) = host_control_bar_weapon_slot(weapon_slot) else {
        return Err("targetless FIRE_WEAPON button has no valid explicit slot");
    };
    let Some(max_shots_to_fire) = max_shots_to_fire else {
        return Err("targetless FIRE_WEAPON button has no parsed MaxShotsToFire value");
    };
    Ok(crate::command_system::CommandType::DoWeapon {
        weapon_slot: slot,
        max_shots_to_fire,
        target: crate::command_system::WeaponTarget::None,
    })
}

fn host_control_bar_direct_action(
    command_type: LegacyCommandType,
    command_name: &str,
    weapon_slot: Option<u32>,
) -> Result<HostControlBarDirectAction, &'static str> {
    if let Some(ability) = host_control_bar_target_unit_ability(command_type, command_name) {
        return Ok(HostControlBarDirectAction::ArmUnitAbility(ability));
    }

    use crate::command_system::CommandType as HostCommandType;
    let action = match command_type {
        LegacyCommandType::Exit => HostControlBarDirectAction::Queue(HostCommandType::Exit),
        LegacyCommandType::Evacuate => HostControlBarDirectAction::Queue(HostCommandType::Evacuate),
        LegacyCommandType::ExecuteRailedTransport => {
            HostControlBarDirectAction::Queue(HostCommandType::ExecuteRailedTransport)
        }
        LegacyCommandType::InternetHack => {
            HostControlBarDirectAction::Queue(HostCommandType::HackInternet)
        }
        LegacyCommandType::ToggleOvercharge => {
            HostControlBarDirectAction::Queue(HostCommandType::ToggleOvercharge)
        }
        LegacyCommandType::DoStop => HostControlBarDirectAction::Queue(HostCommandType::Stop),
        LegacyCommandType::DoScatter | LegacyCommandType::MetaScatter => {
            HostControlBarDirectAction::Queue(HostCommandType::Scatter)
        }
        LegacyCommandType::MetaDeploy => HostControlBarDirectAction::Queue(HostCommandType::Deploy),
        LegacyCommandType::DoCheer => HostControlBarDirectAction::Queue(HostCommandType::Cheer),
        LegacyCommandType::MetaCreateFormation => {
            HostControlBarDirectAction::Queue(HostCommandType::CreateFormation)
        }
        LegacyCommandType::MetaViewCommandCenter => {
            HostControlBarDirectAction::Queue(HostCommandType::ViewCommandCenter)
        }
        LegacyCommandType::MetaViewLastRadarEvent => {
            HostControlBarDirectAction::Queue(HostCommandType::ViewLastRadarEvent)
        }
        LegacyCommandType::RemoveBeacon | LegacyCommandType::MetaRemoveBeacon => {
            HostControlBarDirectAction::Queue(HostCommandType::RemoveBeacon)
        }
        // C++ `MSG_SELL` has no object argument; GameLogicDispatch groupSells
        // the current selection. Queue the full leftover WND selection.
        LegacyCommandType::Sell => HostControlBarDirectAction::Queue(HostCommandType::Sell {
            object_id: crate::game_logic::ObjectId(0),
        }),
        LegacyCommandType::DozerCancelConstruct => HostControlBarDirectAction::FirstSelectedObject(
            HostControlBarFirstSelectedObjectAction::CancelConstruction,
        ),
        LegacyCommandType::SwitchWeapons => {
            let Some(slot) = host_control_bar_weapon_slot_index(weapon_slot) else {
                return Err("SWITCH_WEAPON button has no valid explicit slot");
            };
            HostControlBarDirectAction::LockWeapon(slot)
        }
        // `HIJACK_VEHICLE` and `SABOTAGE_BUILDING` are both represented by
        // legacy Enter.  Only the exact retail button identities above can
        // disambiguate them.  A generic Enter must never become either action.
        LegacyCommandType::Enter => {
            return Err("legacy ENTER button is not an exact supported retail target ability");
        }
        LegacyCommandType::ConvertToCarBomb => {
            return Err("legacy CONVERT_TO_CARBOMB button is not the exact retail car-bomb action");
        }
        LegacyCommandType::CancelUnitCreate | LegacyCommandType::CancelUpgrade => {
            return Err("queue cancellation requires the displayed queue entry identity");
        }
        _ => return Err("legacy Control Bar command has no typed offline host translation"),
    };
    Ok(action)
}

/// Resolve the two legacy `Enter` aliases and `ConvertToCarBomb` solely by
/// their retail CommandButton keys.  The C++ enum intentionally collapses the
/// first two commands, so a type-only conversion would turn a normal enter
/// order into hijack or sabotage.
fn host_control_bar_target_unit_ability(
    command_type: LegacyCommandType,
    command_name: &str,
) -> Option<PendingUnitAbility> {
    match command_type {
        LegacyCommandType::Enter
            if host_control_bar_is_exact_retail_button(
                command_name,
                "Command_GLAInfantryHijack",
            ) =>
        {
            Some(PendingUnitAbility::Hijack)
        }
        LegacyCommandType::Enter
            if host_control_bar_is_exact_retail_button(
                command_name,
                "Command_SabotageBuilding",
            ) =>
        {
            Some(PendingUnitAbility::Sabotage)
        }
        LegacyCommandType::ConvertToCarBomb
            if host_control_bar_is_exact_retail_button(
                command_name,
                "Command_GLAInfantryTerroristMakeCarBomb",
            ) =>
        {
            Some(PendingUnitAbility::ConvertToCarbomb)
        }
        _ => None,
    }
}

/// Translate target-bearing non-special buttons without routing through a
/// name parser.  Guard variants retain their exact retail keys because all
/// three share the same legacy `DoGuardPosition` enum value.
fn host_control_bar_generic_target_action(
    command_type: LegacyCommandType,
    command_name: &str,
    weapon_slot: Option<u32>,
    options: u32,
    max_shots_to_fire: Option<i32>,
) -> Result<HostControlBarGenericTargetAction, &'static str> {
    if let Some(ability) = host_control_bar_target_unit_ability(command_type, command_name) {
        return Ok(HostControlBarGenericTargetAction::UnitAbility(ability));
    }

    match command_type {
        LegacyCommandType::DoAttackObject => {
            let Some(slot) = host_control_bar_weapon_slot(weapon_slot) else {
                return Err("FIRE_WEAPON button has no valid explicit slot");
            };
            let Some(max_shots_to_fire) = max_shots_to_fire else {
                return Err("FIRE_WEAPON button has no parsed MaxShotsToFire value");
            };
            Ok(HostControlBarGenericTargetAction::Weapon(
                PendingWeaponCommand {
                    weapon_slot: slot,
                    max_shots_to_fire,
                    options,
                },
            ))
        }
        LegacyCommandType::DoAttackMoveTo
            if host_control_bar_is_exact_retail_button(command_name, "Command_AttackMove") =>
        {
            Ok(HostControlBarGenericTargetAction::AttackMove)
        }
        LegacyCommandType::DoGuardPosition => {
            let mode = if host_control_bar_is_exact_retail_button(command_name, "Command_Guard") {
                crate::game_logic::GuardMode::Normal
            } else if host_control_bar_is_exact_retail_button(
                command_name,
                "Command_GuardWithoutPursuit",
            ) {
                crate::game_logic::GuardMode::WithoutPursuit
            } else if host_control_bar_is_exact_retail_button(
                command_name,
                "Command_GuardFlyingUnitsOnly",
            ) {
                crate::game_logic::GuardMode::FlyingUnitsOnly
            } else {
                return Err("GUARD button is not an exact supported retail key");
            };
            Ok(HostControlBarGenericTargetAction::Guard(mode))
        }
        LegacyCommandType::SetRallyPoint
            if host_control_bar_is_exact_retail_button(command_name, "Command_SetRallyPoint") =>
        {
            Ok(HostControlBarGenericTargetAction::SetRallyPoint)
        }
        LegacyCommandType::CombatDropAtLocation | LegacyCommandType::CombatDropAtObject
            if host_control_bar_is_exact_retail_button(command_name, "Command_CombatDrop") =>
        {
            Ok(HostControlBarGenericTargetAction::CombatDrop(
                PendingCombatDropCommand { options },
            ))
        }
        LegacyCommandType::PlaceBeacon | LegacyCommandType::MetaPlaceBeacon
            if host_control_bar_is_exact_retail_button(command_name, "Command_PlaceBeacon") =>
        {
            Ok(HostControlBarGenericTargetAction::PlaceBeacon)
        }
        LegacyCommandType::Enter => {
            Err("legacy ENTER button is not an exact supported retail target ability")
        }
        LegacyCommandType::ConvertToCarBomb => {
            Err("legacy CONVERT_TO_CARBOMB button is not the exact retail car-bomb action")
        }
        _ => Err("target Control Bar command has no typed offline host translation"),
    }
}

/// Case-insensitive comparison remains faithful to INI identifiers while
/// deliberately refusing punctuation-stripped or substring aliases.
fn host_control_bar_is_exact_retail_button(value: &str, retail_name: &str) -> bool {
    value.eq_ignore_ascii_case(retail_name)
}

/// The host never receives a raw legacy enum discriminant for a weapon slot.
/// GameClient already emits the three C++ values as explicit numbers; retain
/// that contract in one checked conversion and reject unknown values.
fn host_control_bar_weapon_slot(slot: Option<u32>) -> Option<crate::command_system::WeaponSlot> {
    match host_control_bar_weapon_slot_index(slot)? {
        0 => Some(crate::command_system::WeaponSlot::Primary),
        1 => Some(crate::command_system::WeaponSlot::Secondary),
        2 => Some(crate::command_system::WeaponSlot::Tertiary),
        _ => None,
    }
}

fn host_control_bar_weapon_slot_index(slot: Option<u32>) -> Option<u8> {
    match slot? {
        0 => Some(0),
        1 => Some(1),
        2 => Some(2),
        _ => None,
    }
}

fn host_control_bar_battle_plan_from_options(
    options: u32,
) -> Option<crate::command_system::SpecialPowerType> {
    use crate::command_system::SpecialPowerType;
    match options & (COMMAND_OPTION_ONE | COMMAND_OPTION_TWO | COMMAND_OPTION_THREE) {
        COMMAND_OPTION_ONE => Some(SpecialPowerType::BattlePlanBombardment),
        COMMAND_OPTION_TWO => Some(SpecialPowerType::BattlePlanHoldTheLine),
        COMMAND_OPTION_THREE => Some(SpecialPowerType::BattlePlanSearchAndDestroy),
        _ => None,
    }
}

fn host_control_bar_key(value: &str) -> String {
    value
        .chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .map(|character| character.to_ascii_lowercase())
        .collect()
}

/// Resolve the queue slot to cancel.
///
/// C++ `ControlBar::processCommand` `GUI_COMMAND_CANCEL_UNIT_BUILD`
/// (`ControlBarCommandProcessing.cpp:443-479`) looks up the clicked slot,
/// then cancels `m_queueData[i].productionID` — never first-match-by-template.
/// Host `ProductionItem` has no stored production ID; GameClient often aliases
/// `production_id = queue_index`. Prefer a valid production_id slot, else the
/// displayed queue_index. Fail-closed when neither addresses the queue.
pub(crate) fn resolve_host_queue_cancel_index(
    production_id: u32,
    queue_index: usize,
    queue_len: usize,
) -> Option<usize> {
    if production_id != 0 {
        let id_index = production_id as usize;
        if id_index < queue_len {
            return Some(id_index);
        }
    }
    (queue_index < queue_len).then_some(queue_index)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modern_production_quantity_stays_with_each_input_across_modifier_changes() {
        use game_client::gui::control_bar::{CommandSourceType, HostControlBarInputProvenance};
        let published = HostControlBarPublishedRequest {
            request: HostControlBarRequest::Production {
                command_name: "Train".into(),
                template_name: "Worker".into(),
                player_id: 0,
                producer_ids: vec![1],
                source: CommandSourceType::FromUser,
            },
            input_provenance: HostControlBarInputProvenance::PhysicalWindowMouseInput,
        };
        let mut keys = HashSet::from([Key::Named(NamedKey::Shift)]);
        let shifted = CapturedBarInput::new(published.clone(), &keys);
        keys.insert(Key::Named(NamedKey::Control));
        let full = CapturedBarInput::new(published.clone(), &keys);
        keys.clear();
        let single = CapturedBarInput::new(published.clone(), &keys);
        assert_eq!([shifted.quantity, full.quantity, single.quantity], [5, 9, 1]);
        assert_eq!(shifted.published, published);
    }

    #[test]
    fn popup_pause_ownership_releases_only_the_pause_it_created() {
        // pause -> nonpause: replacement releases the popup-owned pause.
        let paused_popup = resolve_popup_pause_transition(false, false, true, false);
        assert_eq!(
            paused_popup,
            PopupPauseTransition {
                popup_pause_owned: true,
                set_paused: Some(true),
            }
        );
        assert_eq!(
            resolve_popup_pause_transition(true, true, false, false),
            PopupPauseTransition {
                popup_pause_owned: false,
                set_paused: Some(false),
            }
        );

        // nonpause -> pause: only the newer pause becomes host-owned.
        assert_eq!(
            resolve_popup_pause_transition(false, false, false, false),
            PopupPauseTransition {
                popup_pause_owned: false,
                set_paused: None,
            }
        );
        assert_eq!(
            resolve_popup_pause_transition(false, false, true, false),
            paused_popup
        );

        // An acknowledgement/replacement while another owner has paused the
        // match clears Main's stale popup marker but never resumes that owner.
        assert_eq!(
            resolve_popup_pause_transition(true, true, false, true),
            PopupPauseTransition {
                popup_pause_owned: false,
                set_paused: None,
            }
        );
        assert_eq!(
            resolve_popup_pause_transition(false, true, false, true),
            PopupPauseTransition {
                popup_pause_owned: false,
                set_paused: None,
            }
        );
    }

    #[test]
    fn paused_bridge_accepts_only_popup_acknowledgement() {
        assert!(host_control_bar_request_allowed_in_state(
            false,
            true,
            &HostControlBarRequest::DismissInGamePopupMessage {
                popup_generation: 17,
            },
        ));
        assert!(
            !host_control_bar_request_allowed_in_state(
                false,
                true,
                &HostControlBarRequest::CancelStructurePlacement,
            ),
            "paused state must not admit world-mutating Control Bar work"
        );
        assert!(host_control_bar_request_allowed_in_state(
            true,
            false,
            &HostControlBarRequest::CancelStructurePlacement,
        ));
    }

    #[test]
    fn physical_evidence_latch_keeps_offline_product_scope() {
        // The acceptance latch is narrower than command delivery: only
        // physical input during an offline product match may promote it.
        use crate::game_logic::GameMode;
        assert!(host_control_bar_bridge_is_offline_product_mode(Some(
            GameMode::Skirmish
        )));
        assert!(host_control_bar_bridge_is_offline_product_mode(Some(
            GameMode::SinglePlayer
        )));
        assert!(!host_control_bar_bridge_is_offline_product_mode(Some(
            GameMode::Multiplayer
        )));
        assert!(!host_control_bar_bridge_is_offline_product_mode(Some(
            GameMode::Lan
        )));
        assert!(!host_control_bar_bridge_is_offline_product_mode(Some(
            GameMode::Internet
        )));
        assert!(!host_control_bar_bridge_is_offline_product_mode(Some(
            GameMode::Replay
        )));
        assert!(!host_control_bar_bridge_is_offline_product_mode(Some(
            GameMode::Shell
        )));
        assert!(!host_control_bar_bridge_is_offline_product_mode(None));
    }

    #[test]
    fn popup_acknowledgements_require_the_current_live_generation() {
        const POPUP_A: usize = 71;
        const POPUP_B: usize = 72;

        assert!(popup_acknowledgement_matches_active_generation(
            Some(POPUP_B),
            POPUP_B
        ));
        assert!(
            !popup_acknowledgement_matches_active_generation(Some(POPUP_B), POPUP_A),
            "a delayed acknowledgement for replacement A must not consume B"
        );
        assert!(
            !popup_acknowledgement_matches_active_generation(Some(POPUP_B), 0),
            "zero is an explicit fail-closed no-popup identity"
        );
        assert!(
            !popup_acknowledgement_matches_active_generation(None, POPUP_B),
            "a world reset/replacement has no retained popup to dismiss"
        );
    }

    #[test]
    fn fire_weapon_slots_are_explicit_and_fail_closed() {
        use crate::command_system::WeaponSlot;

        assert_eq!(
            host_control_bar_weapon_slot(Some(0)),
            Some(WeaponSlot::Primary)
        );
        assert_eq!(
            host_control_bar_weapon_slot(Some(1)),
            Some(WeaponSlot::Secondary)
        );
        assert_eq!(
            host_control_bar_weapon_slot(Some(2)),
            Some(WeaponSlot::Tertiary)
        );
        assert_eq!(host_control_bar_weapon_slot(Some(3)), None);
        assert_eq!(host_control_bar_weapon_slot(None), None);
    }

    #[test]
    fn fire_weapon_target_arm_retains_parsed_shot_limit_and_options() {
        let options = 0x0000_0001 | 0x0000_0002 | 0x0000_0100;
        assert_eq!(
            host_control_bar_generic_target_action(
                LegacyCommandType::DoAttackObject,
                "Command_ChinaJetMIGFireNapalmMissile",
                Some(0),
                options,
                Some(1),
            ),
            Ok(HostControlBarGenericTargetAction::Weapon(
                PendingWeaponCommand {
                    weapon_slot: crate::command_system::WeaponSlot::Primary,
                    max_shots_to_fire: 1,
                    options,
                },
            ))
        );
        assert!(
            host_control_bar_generic_target_action(
                LegacyCommandType::DoAttackObject,
                "Command_ChinaJetMIGFireNapalmMissile",
                Some(0),
                options,
                None,
            )
            .is_err()
        );
    }

    #[test]
    fn retail_disarm_mines_option_is_typed_without_a_button_name_authority() {
        const USES_MINE_CLEARING_WEAPONSET: u32 = 0x0020_0000;
        // Command_DisarmMinesAtPosition: NEED_TARGET_POS | OK_FOR_MULTI_SELECT
        // | USES_MINE_CLEARING_WEAPONSET.  The generic DoWeapon translation
        // deliberately keys off the parsed option, not this string.
        let retail = host_control_bar_generic_target_action(
            LegacyCommandType::DoAttackObject,
            "Command_DisarmMinesAtPosition",
            Some(0),
            0x0000_0120 | USES_MINE_CLEARING_WEAPONSET,
            Some(-1),
        )
        .expect("retail mine button translates");
        let HostControlBarGenericTargetAction::Weapon(retail_weapon) = retail else {
            panic!("retail mine button must remain an ordinary FIRE_WEAPON");
        };
        assert!(retail_weapon.uses_mine_clearing_weapon_set());

        let spoofed_name_without_option = host_control_bar_generic_target_action(
            LegacyCommandType::DoAttackObject,
            "Command_DisarmMinesAtPosition",
            Some(0),
            0x0000_0120,
            Some(-1),
        )
        .expect("ordinary FIRE_WEAPON translates");
        let HostControlBarGenericTargetAction::Weapon(ordinary_weapon) =
            spoofed_name_without_option
        else {
            panic!("ordinary FIRE_WEAPON remains a weapon command");
        };
        assert!(
            !ordinary_weapon.uses_mine_clearing_weapon_set(),
            "a button spelling cannot authorise mine-clearing detail"
        );
    }

    #[test]
    fn battle_plan_options_require_one_retail_choice() {
        use crate::command_system::SpecialPowerType;

        assert_eq!(
            host_control_bar_battle_plan_from_options(COMMAND_OPTION_ONE),
            Some(SpecialPowerType::BattlePlanBombardment)
        );
        assert_eq!(
            host_control_bar_battle_plan_from_options(COMMAND_OPTION_TWO),
            Some(SpecialPowerType::BattlePlanHoldTheLine)
        );
        assert_eq!(
            host_control_bar_battle_plan_from_options(COMMAND_OPTION_THREE),
            Some(SpecialPowerType::BattlePlanSearchAndDestroy)
        );
        assert_eq!(
            host_control_bar_battle_plan_from_options(COMMAND_OPTION_ONE | COMMAND_OPTION_TWO),
            None
        );
    }

    #[test]
    fn direct_legacy_commands_stay_typed_and_switch_weapons_keeps_its_slot() {
        use crate::command_system::CommandType as HostCommandType;

        assert!(matches!(
            host_control_bar_direct_action(LegacyCommandType::Exit, "Command_TransportExit", None),
            Ok(HostControlBarDirectAction::Queue(HostCommandType::Exit))
        ));
        assert!(matches!(
            host_control_bar_direct_action(LegacyCommandType::Evacuate, "Command_Evacuate", None),
            Ok(HostControlBarDirectAction::Queue(HostCommandType::Evacuate))
        ));
        assert!(matches!(
            host_control_bar_direct_action(
                LegacyCommandType::ExecuteRailedTransport,
                "Command_ExecuteRailedTransport",
                None,
            ),
            Ok(HostControlBarDirectAction::Queue(
                HostCommandType::ExecuteRailedTransport
            ))
        ));
        assert!(matches!(
            host_control_bar_direct_action(
                LegacyCommandType::InternetHack,
                "Command_ChinaInfantryHackerInternetHack",
                None,
            ),
            Ok(HostControlBarDirectAction::Queue(
                HostCommandType::HackInternet
            ))
        ));
        assert!(matches!(
            host_control_bar_direct_action(
                LegacyCommandType::ToggleOvercharge,
                "Command_Overcharge",
                None,
            ),
            Ok(HostControlBarDirectAction::Queue(
                HostCommandType::ToggleOvercharge
            ))
        ));
        assert!(matches!(
            host_control_bar_direct_action(LegacyCommandType::DoStop, "Command_Stop", None),
            Ok(HostControlBarDirectAction::Queue(HostCommandType::Stop))
        ));
        assert!(matches!(
            host_control_bar_direct_action(LegacyCommandType::MetaDeploy, "Command_Deploy", None),
            Ok(HostControlBarDirectAction::Queue(HostCommandType::Deploy))
        ));
        assert!(matches!(
            host_control_bar_direct_action(LegacyCommandType::DoCheer, "Command_Cheer", None),
            Ok(HostControlBarDirectAction::Queue(HostCommandType::Cheer))
        ));
        assert!(matches!(
            host_control_bar_direct_action(LegacyCommandType::Sell, "Command_Sell", None),
            Ok(HostControlBarDirectAction::Queue(
                HostCommandType::Sell { .. }
            ))
        ));
        assert!(matches!(
            host_control_bar_direct_action(
                LegacyCommandType::SwitchWeapons,
                "Command_SetDemoTrapManualDetonation",
                Some(2),
            ),
            Ok(HostControlBarDirectAction::LockWeapon(2))
        ));
        assert!(
            host_control_bar_direct_action(
                LegacyCommandType::SwitchWeapons,
                "Command_SetDemoTrapManualDetonation",
                Some(3),
            )
            .is_err()
        );
    }

    #[test]
    fn ambiguous_legacy_target_aliases_require_exact_retail_button_keys() {
        assert_eq!(
            host_control_bar_target_unit_ability(
                LegacyCommandType::Enter,
                "Command_GLAInfantryHijack",
            ),
            Some(PendingUnitAbility::Hijack)
        );
        assert_eq!(
            host_control_bar_target_unit_ability(
                LegacyCommandType::Enter,
                "Command_SabotageBuilding",
            ),
            Some(PendingUnitAbility::Sabotage)
        );
        assert_eq!(
            host_control_bar_target_unit_ability(
                LegacyCommandType::ConvertToCarBomb,
                "Command_GLAInfantryTerroristMakeCarBomb",
            ),
            Some(PendingUnitAbility::ConvertToCarbomb)
        );

        assert!(
            host_control_bar_generic_target_action(
                LegacyCommandType::Enter,
                "Command_Enter",
                None,
                0,
                None,
            )
            .is_err()
        );
        assert!(
            host_control_bar_generic_target_action(
                LegacyCommandType::Enter,
                "Command-GLAInfantryHijack",
                None,
                0,
                None,
            )
            .is_err()
        );
        assert!(
            host_control_bar_direct_action(
                LegacyCommandType::ConvertToCarBomb,
                "Command_ConvertToCarBomb",
                None,
            )
            .is_err()
        );
    }

    #[test]
    fn target_buttons_translate_without_name_based_ui_fallback() {
        assert!(matches!(
            host_control_bar_generic_target_action(
                LegacyCommandType::DoAttackMoveTo,
                "Command_AttackMove",
                None,
                0,
                None,
            ),
            Ok(HostControlBarGenericTargetAction::AttackMove)
        ));
        assert!(matches!(
            host_control_bar_generic_target_action(
                LegacyCommandType::DoGuardPosition,
                "Command_GuardFlyingUnitsOnly",
                None,
                0,
                None,
            ),
            Ok(HostControlBarGenericTargetAction::Guard(
                crate::game_logic::GuardMode::FlyingUnitsOnly
            ))
        ));
        assert!(matches!(
            host_control_bar_generic_target_action(
                LegacyCommandType::SetRallyPoint,
                "Command_SetRallyPoint",
                None,
                0,
                None,
            ),
            Ok(HostControlBarGenericTargetAction::SetRallyPoint)
        ));
        assert!(matches!(
            host_control_bar_generic_target_action(
                LegacyCommandType::CombatDropAtLocation,
                "Command_CombatDrop",
                None,
                // Exact parsed retail Command_CombatDrop options:
                // enemy | neutral | ally | position | multi-select | context.
                0x0000_0327,
                None,
            ),
            Ok(HostControlBarGenericTargetAction::CombatDrop(
                PendingCombatDropCommand {
                    options: 0x0000_0327,
                }
            ))
        ));
        assert!(matches!(
            host_control_bar_generic_target_action(
                LegacyCommandType::PlaceBeacon,
                "Command_PlaceBeacon",
                None,
                0,
                None,
            ),
            Ok(HostControlBarGenericTargetAction::PlaceBeacon)
        ));
    }

    #[test]
    fn targetless_fire_weapon_translates_to_do_weapon_none() {
        // C++ ControlBarCommandProcessing.cpp:799-808: targetless FIRE_WEAPON
        // (e.g. Command_BombTruckDetonateNow, Command_DetonateFakeBuilding,
        // Command_DetonateConvoyTruckNuke, Slth_Command_BattleBusBuildSlthTrap)
        // emits MSG_DO_WEAPON(slot, maxShotsToFire).
        assert_eq!(
            host_control_bar_targetless_weapon_command(Some(0), Some(1)),
            Ok(crate::command_system::CommandType::DoWeapon {
                weapon_slot: crate::command_system::WeaponSlot::Primary,
                max_shots_to_fire: 1,
                target: crate::command_system::WeaponTarget::None,
            })
        );
        assert_eq!(
            host_control_bar_targetless_weapon_command(Some(1), Some(-1)),
            Ok(crate::command_system::CommandType::DoWeapon {
                weapon_slot: crate::command_system::WeaponSlot::Secondary,
                max_shots_to_fire: -1,
                target: crate::command_system::WeaponTarget::None,
            })
        );
        assert!(host_control_bar_targetless_weapon_command(None, Some(1)).is_err());
        assert!(host_control_bar_targetless_weapon_command(Some(0), None).is_err());
    }

    #[test]
    fn queue_cancel_uses_production_id_or_index_not_template() {
        // C++ ControlBarCommandProcessing.cpp:466-479 cancels by productionID
        // from the clicked queue slot, not first-match-by-template.
        assert_eq!(resolve_host_queue_cancel_index(1, 0, 3), Some(1));
        assert_eq!(resolve_host_queue_cancel_index(0, 2, 3), Some(2));
        assert_eq!(resolve_host_queue_cancel_index(17, 1, 3), Some(1));
        assert_eq!(resolve_host_queue_cancel_index(0, 5, 3), None);
        assert_eq!(resolve_host_queue_cancel_index(9, 5, 3), None);
    }
}
