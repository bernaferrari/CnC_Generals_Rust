//! Delivery of live GameClient Control Bar actions into Main's host world.
//!
//! GameClient keeps the original C++ message-stream route for standalone use.
//! The executable deliberately has a different, Rust-owned simulation world,
//! so an enabled bridge must translate the typed UI request here instead of
//! allowing a click to mutate an unused legacy GameLogic singleton.

use super::*;
use game_client::gui::control_bar::{
    HostControlBarPublishedRequest, HostControlBarRequest, HostControlBarTarget,
    QueueProductionType, take_host_control_bar_published_requests,
};
use game_engine::common::message_stream::CommandType as LegacyCommandType;

use crate::command_system::CommandType as HostCommand;
use crate::game_logic::ObjectId;
use crate::unit_control::UnitControlSystem;

mod buttons;
#[cfg(test)]
mod tests;
mod translation;

use buttons::Button;
use translation::*;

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
        Self {
            published,
            quantity,
        }
    }
}

enum ProductionEdit {
    Train {
        template_name: String,
        quantity: u32,
        physical: bool,
    },
    Upgrade(String),
    Cancel {
        producer: ObjectId,
        production_id: u32,
        production_type: QueueProductionType,
        upgrade_name: String,
        queue_index: usize,
    },
    Pause {
        producer: ObjectId,
        paused: bool,
    },
}

impl CnCGameEngine {
    /// Defer validation and execution to the ordinary authority boundary.
    pub(super) fn capture_control_bar_inputs(&mut self) {
        let Some(ui) = self.control.game_client.in_game_ui_subsystem_mut() else {
            return;
        };
        for request in take_host_control_bar_published_requests(ui) {
            self.orders
                .pending_bar_inputs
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
        for CapturedBarInput {
            published,
            quantity,
        } in requests
        {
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

            let physical = published.input_provenance.is_physical_window_mouse_input();
            if let Err(reason) = self.apply_bar_request(published.request, physical, quantity) {
                self.host_reject_control_bar_request(reason);
            }
        }
    }

    fn apply_bar_request(
        &mut self,
        request: HostControlBarRequest,
        physical: bool,
        quantity: u32,
    ) -> Result<(), &'static str> {
        use HostControlBarRequest::*;
        match request {
            SelectNextIdleWorker => self.host_select_next_idle_worker_from_control_bar(),
            CancelStructurePlacement => self.cancel_structure_placement_from_ui(),
            DismissInGamePopupMessage { popup_generation } => {
                self.host_dismiss_in_game_popup_message(popup_generation)
            }
            DirectCommand {
                command_name,
                command_type,
                options,
                weapon_slot,
                max_shots_to_fire,
                selected_object_ids,
                player_id,
                object_name,
                science_names,
                special_power_name,
                exit_object_id,
                ..
            } => Button {
                name: command_name,
                kind: command_type,
                options,
                slot: weapon_slot,
                shots: max_shots_to_fire,
                selection: selected_object_ids,
                player: player_id,
            }
            .direct(
                self,
                object_name,
                science_names,
                special_power_name,
                exit_object_id,
            )?,
            ArmTarget {
                command_name,
                command_type,
                options,
                weapon_slot,
                max_shots_to_fire,
                selected_object_ids,
                player_id,
                target,
                ..
            } => Button {
                name: command_name,
                kind: command_type,
                options,
                slot: weapon_slot,
                shots: max_shots_to_fire,
                selection: selected_object_ids,
                player: player_id,
            }
            .target(self, target, physical)?,
            Production {
                template_name,
                producer_ids,
                player_id,
                ..
            } => self.apply_production(
                player_id,
                &producer_ids,
                ProductionEdit::Train {
                    template_name,
                    quantity,
                    physical,
                },
            )?,
            Upgrade {
                upgrade_name,
                selected_object_ids,
                player_id,
                ..
            } => self.apply_production(
                player_id,
                &selected_object_ids,
                ProductionEdit::Upgrade(upgrade_name),
            )?,
            QueueCancel {
                player_id,
                selected_object_ids,
                producer_id,
                production_id,
                production_type,
                upgrade_name,
                queue_index,
            } => self.apply_production(
                player_id,
                &selected_object_ids,
                ProductionEdit::Cancel {
                    producer: ObjectId(producer_id),
                    production_id,
                    production_type,
                    upgrade_name,
                    queue_index,
                },
            )?,
            ProductionPause {
                player_id,
                selected_object_ids,
                producer_id,
                paused,
            } => self.apply_production(
                player_id,
                &selected_object_ids,
                ProductionEdit::Pause {
                    producer: ObjectId(producer_id),
                    paused,
                },
            )?,
        }
        Ok(())
    }

    fn apply_production(
        &mut self,
        player: u32,
        ids: &[u32],
        edit: ProductionEdit,
    ) -> Result<(), &'static str> {
        if !self.host_control_bar_is_local_player(player) {
            return Ok(());
        }
        let mut selected = self.local_bar_units(ids);
        if let ProductionEdit::Pause { producer, .. } | ProductionEdit::Cancel { producer, .. } =
            &edit
            && (!selected.contains(producer) || !self.ui_object_can_produce(*producer))
        {
            return Err("production control requires its local producer selection");
        }
        match edit {
            ProductionEdit::Train {
                template_name,
                quantity,
                physical,
            } => {
                selected.retain(|id| self.ui_object_can_produce(*id));
                if template_name.trim().is_empty() || selected.is_empty() {
                    return Err("production requires a local live producer");
                }
                self.host_set_selection(player, selected);
                self.queue_unit_production_from_ui(&template_name, quantity);
                self.host
                    .interactive_playability
                    .note_control_bar_production(self.host_control_bar_evidence_eligible(physical));
            }
            ProductionEdit::Upgrade(upgrade_name) => {
                if upgrade_name.trim().is_empty() || selected.is_empty() {
                    return Err("upgrade requires local selected object(s)");
                }
                self.host_set_selection(player, selected.clone());
                self.queue_bar_command(
                    player,
                    selected,
                    HostCommand::QueueUpgrade { upgrade_name },
                );
            }
            ProductionEdit::Cancel {
                producer,
                production_id,
                production_type,
                upgrade_name,
                queue_index,
            } => {
                let index = self.cancel_index(
                    producer,
                    production_id,
                    production_type,
                    &upgrade_name,
                    queue_index,
                )?;
                self.host_set_selection(player, selected);
                if !self.host_queue_cancel_production_at_index(player, producer, index) {
                    return Err("production cancellation queue entry is stale");
                }
            }
            ProductionEdit::Pause { producer, paused } => {
                self.host_set_selection(player, selected);
                self.queue_bar_command(
                    player,
                    vec![producer],
                    HostCommand::SetProductionPaused { paused },
                );
            }
        }
        Ok(())
    }

    fn cancel_index(
        &self,
        producer: ObjectId,
        production_id: u32,
        production_type: QueueProductionType,
        upgrade_name: &str,
        queue_index: usize,
    ) -> Result<usize, &'static str> {
        const STALE: &str = "production cancellation queue entry is stale";
        let queue = &self
            .presentation_ro(producer)
            .ok_or(STALE)?
            .production
            .queue;
        let index = resolve_host_queue_cancel_index(production_id, queue_index, queue.len())
            .ok_or(STALE)?;
        let item = &queue[index];
        let type_matches = match production_type {
            QueueProductionType::Unit => !item.is_upgrade,
            QueueProductionType::Upgrade => {
                item.is_upgrade
                    && (upgrade_name.trim().is_empty()
                        || item.template_name.eq_ignore_ascii_case(upgrade_name))
            }
            QueueProductionType::Invalid => false,
        };

        type_matches
            .then_some(index)
            .ok_or("production cancellation does not match the displayed queue entry")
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

        self.retire_active_popup();
    }

    /// A full offline-world boundary invalidates both C++'s visible popup WND
    /// and Main's mirror before a new map/reset world can accept UI input.
    /// Keep this narrower than a full Control Bar clear: only popup ACKs are
    /// invalidated, while unrelated controls retain their own boundary rules.
    pub(super) fn host_invalidate_active_popup_for_world_boundary(&mut self) {
        self.retire_active_popup();
    }

    fn retire_active_popup(&mut self) {
        self.game_logic.take_popup_message_requests();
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
        // The host record is retired first. Destroy callbacks still observe
        // the paused outgoing world, as in clearPopupMessageData in C++.
        self.control.game_client.clear_owned_popup_message();
        // Preserve independent pause owners when releasing this popup's pause.
        self.host_reconcile_active_popup_pause(None);
    }

    /// C++ ControlBarCommandProcessing.cpp:167-178 — first SINGLE_USE click greys the strip.
    fn host_mark_single_use_command_if_needed(
        &mut self,
        options: u32,
        selected: impl IntoIterator<Item = ObjectId>,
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

    fn local_bar_units(&self, ids: &[u32]) -> Vec<ObjectId> {
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return Vec::new();
        };
        selectable_units(frame, ids)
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

    #[cfg(gpui_menu_native)]
    pub(super) fn cancel_builder_site(&mut self, builder: ObjectId, site: ObjectId) {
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
        self.queue_bar_command(
            player,
            vec![site],
            HostCommand::DozerCancelConstruct { object_id: site },
        );
    }

    /// Admit a Control Bar user command without executing it at input time.
    /// Validation, selection mirroring, target arming, and single-use greying
    /// remain synchronous in the caller; the logic-frame command phase executes.
    fn queue_bar_command(
        &mut self,
        player_id: u32,
        selected_units: Vec<ObjectId>,
        command_type: HostCommand,
    ) {
        self.host_admit_user_command(crate::command_system::GameCommand {
            command_type,
            player_id,
            command_id: 0,
            timestamp: game_engine::common::clock::wall_time(),
            selected_units,
            modifier_keys: crate::command_system::ModifierKeys {
                shift: self
                    .keyboard
                    .keys_pressed
                    .contains(&Key::Named(NamedKey::Shift)),
                ctrl: self
                    .keyboard
                    .keys_pressed
                    .contains(&Key::Named(NamedKey::Control)),
                alt: self
                    .keyboard
                    .keys_pressed
                    .contains(&Key::Named(NamedKey::Alt)),
            },
        });
    }
}

/// Preserve click order. Imported frames can repeat an ID, so any eligible
/// row can admit it, even if the first row is hidden or belongs to a peer.
fn selectable_units(
    frame: &crate::presentation_frame::PresentationFrame,
    ids: &[u32],
) -> Vec<ObjectId> {
    let team = frame.local_team();
    let mut seen = game_engine::common::fast_hash::FxHashSet::default();
    ids.iter()
        .copied()
        .map(ObjectId)
        .filter(|&id| ids.len() == 1 || seen.insert(id))
        .filter(|&id| {
            frame
                .objects
                .matching(id, |row| {
                    row.team == team && UnitControlSystem::presentation_is_selectable(row)
                })
                .is_some()
        })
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
