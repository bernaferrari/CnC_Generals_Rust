//! The action boundary may reenter hooks while native UI is being delivered.
use super::*;
use crate::game_logic::{ScriptPopupMessageRequest, ScriptUiEffects};
use std::sync::Arc;

struct Recipient {
    hooks: Arc<MissionScriptHooks>,
    labels: Vec<String>,
    popups: Vec<usize>,
}

impl Recipient {
    fn new(world: &GameLogic) -> Self {
        Self {
            hooks: world.scenario.scripting.mission_scripts.clone(),
            labels: Vec::new(),
            popups: Vec::new(),
        }
    }

    fn flush(&mut self, world: &mut GameLogic) -> GameLogicResult<()> {
        world.apply_script_action_requests_with_effects(
            None,
            ScriptPresentationEffects {
                ui: Some(self),
                ..Default::default()
            },
        )
    }
}

impl ScriptUiEffects for Recipient {
    fn game_text(&mut self, label: &str) -> GameLogicResult<String> {
        self.labels.push(label.to_owned());
        if label == "retry" && self.labels.len() == 2 {
            self.hooks.push_message("new".into());
            return Err(generals_sim::GameLogicError::Configuration(
                "text unavailable".into(),
            ));
        }
        if label == "new" {
            self.hooks.push_movie_request("later phase".into());
        }
        Ok(label.to_owned())
    }

    fn popup_message(&mut self, popup: &ScriptPopupMessageRequest) -> GameLogicResult<()> {
        self.popups.push(popup.popup_generation);
        if self.popups.len() == 1 {
            return Err(generals_sim::GameLogicError::Configuration(
                "window unavailable".into(),
            ));
        }
        Ok(())
    }

    fn weather_visible(&mut self, _: bool) {}
    fn letterbox(
        &mut self,
        _: &mut crate::presentation_frame::camera::SessionCamera,
        _: bool,
        _: bool,
        _: game_engine::common::thing::receiving_module_content::UpgradeTooltipSource<'_>,
        _: bool,
    ) {
    }
}

#[test]
fn retry_preserves_fifo_across_reentrant_callbacks_and_captures_later_phases() {
    let mut world = GameLogic::new();
    let mut ui = Recipient::new(&world);
    for label in ["first", "retry", "tail"] {
        ui.hooks.push_message(label.into());
    }
    assert!(ui.flush(&mut world).is_err());
    assert_eq!(world.scenario.scripting.new_script_messages, ["first"]);
    ui.flush(&mut world).unwrap();
    assert_eq!(ui.labels, ["first", "retry", "retry", "tail", "new"]);
    assert_eq!(
        world.scenario.scripting.new_script_messages,
        ["first", "retry", "tail", "new"]
    );
    assert_eq!(
        world.mission.cinematics.pending_movie.as_deref(),
        Some("later phase")
    );
}

#[test]
fn failed_popup_keeps_its_identity_and_broadcasts_only_on_acceptance() {
    let mut world = GameLogic::new();
    let mut ui = Recipient::new(&world);
    for message in ["first", "last"] {
        ui.hooks.push_popup_message(ScriptPopupMessageRequest {
            message: message.into(),
            x_percent: 0,
            y_percent: 0,
            width: 12,
            pause: false,
            pause_music: false,
            popup_generation: 0,
        });
    }
    assert!(ui.flush(&mut world).is_err());
    assert!(world.scenario.scripting.new_script_messages.is_empty());
    ui.flush(&mut world).unwrap();
    assert_eq!(ui.popups.len(), 2);
    assert_ne!(ui.popups[0], 0);
    assert_eq!(ui.popups[0], ui.popups[1]);
    assert_eq!(
        world.scenario.scripting.new_script_messages,
        ["first", "last"]
    );
    let active = &world.mission.script_view.pending_popup_messages;
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].message, "last");
    assert_eq!(active[0].popup_generation, ui.popups[1]);
}

#[test]
fn rejected_position_does_not_discard_later_focus_or_unvisited_phases() {
    let mut world = GameLogic::new();
    let mut ui = Recipient::new(&world);
    ui.hooks.push_camera_move(Vec3::NAN);
    ui.hooks.push_camera_move(Vec3::X);
    ui.hooks.push_movie_request("queued".into());
    assert!(ui.flush(&mut world).is_err());
    assert_eq!(ui.hooks.drain_camera_moves(), [Vec3::X]);
    ui.flush(&mut world).unwrap();
    assert_eq!(
        world.mission.cinematics.pending_movie.as_deref(),
        Some("queued")
    );
}
