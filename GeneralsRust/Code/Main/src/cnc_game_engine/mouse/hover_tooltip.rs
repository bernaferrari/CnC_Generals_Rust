//! What the cursor rests on and what its tooltip says (C++ InGameUI.cpp:2256-2459).
use super::*;

use crate::cnc_game_engine::camera_drain::presentation_sync_and_broadcast::presentation_shroud_status;
use crate::game_logic::{DockKind, KindOf, Object, ObjectId, Player};
use crate::presentation_frame::RenderableObject;
use crate::write_or_recover;
use game_client::game_text::GameText;
use game_client::gui::ingame_ui::{Hover, Tooltip};
use game_engine::common::game_common::Relationship;
use generals_sim::object::ObjectShroudStatus;
use std::sync::RwLock;

impl CnCGameEngine {
    /// C++ HintSpy.cpp:26-35: tell the client what the cursor rests on.
    pub(super) fn sync_mouse_hover(&mut self) -> Result<(), String> {
        let frame = self.game_logic.get_frame();
        // C++ InGameUI.cpp:2462: a playback keeps its cursor until the viewer moves the mouse.
        let replay_holds_cursor = self.game_logic.timing.replay_pending.recorder_owned().is_playback()
            && !self.camera.look_at_modes
                .lookat_has_mouse_moved_recently(self.game_logic.get_current_frame() as u32);
        let client = &self.control.game_client;
        if replay_holds_cursor
            || client.in_game_ui_subsystem().is_none_or(|ui| ui.tooltips_disabled_at(frame))
        {
            return Ok(());
        }
        // C++ SelectionXlat.cpp:429 hardcodes getPickTypesForContext(true).
        let picked = self.host_pick_hover_object_at_cursor();
        let text = self.control.game_client.ensure_game_text_store();
        let hover = match picked {
            Some(id) => self.hover_of(id, &text)?,
            None => None,
        };
        self.control.game_client.show_hover(hover);
        Ok(())
    }

    fn hover_of(&self, picked: ObjectId, text: &RwLock<GameText>) -> Result<Option<Hover>, String> {
        let Some(frame) = self.last_presentation_frame.as_deref() else {
            return Ok(None);
        };
        let shown = |id| frame.objects.iter().find(|object| object.id == id);
        let local = self
            .game_logic
            .local_player_id()
            .and_then(|id| self.game_logic.get_players().get(&id))
            .ok_or("hover needs a local player")?;
        let Some(mut object) = shown(picked).filter(|object| self.can_hover(object, local)) else {
            return Ok(None);
        };
        // An angry mob's member or a drone shows the one it belongs to.
        if object.kind_of.contains(&KindOf::IgnoredInGui)
            && let Some(slaver) = object.production.producer_id.and_then(shown)
        {
            if !self.can_hover(slaver, local) {
                return Ok(None);
            }
            object = slaver;
        }
        Ok(Some(Hover {
            object_id: object.id.0,
            tooltip: self.tooltip_of(object, local, text)?,
        }))
    }

    fn can_hover(&self, object: &RenderableObject, local: &Player) -> bool {
        if object.destroyed
            || object.construction.sold
            || object.selection.unselectable
            || object.stealth.masked
        {
            return false;
        }
        let in_sight = !object.stealth.effectively_stealthed
            && presentation_shroud_status(object.vision.fow_visibility) == ObjectShroudStatus::Clear;
        in_sight
            || self.game_logic.get_object(object.id)
                .is_some_and(|object| self.is_known_to(object, local))
    }

    fn is_allied_with(&self, object: &Object, local: &Player) -> bool {
        object.owner_player_id.is_some_and(|owner| {
            owner == local.id
                || self.game_logic.player_relationship(owner, local.id) == Relationship::Allies
        })
    }

    /// Allies and spectators see through stealth, fog and disguises.
    fn is_known_to(&self, object: &Object, local: &Player) -> bool {
        self.is_allied_with(object, local) || !local.is_alive || local.is_observer
    }

    fn tooltip_of(
        &self,
        shown: &RenderableObject,
        local: &Player,
        text: &RwLock<GameText>,
    ) -> Result<Option<Tooltip>, String> {
        let logic = &self.game_logic;
        let Some(object) = logic.get_object(shown.id) else {
            return Ok(None);
        };
        let disguise = (object.status.disguised && !self.is_known_to(object, local))
            .then_some(&object.sensors.disguise);
        let template = match disguise {
            Some(disguise) => disguise
                .shown_template
                .as_ref()
                .and_then(|name| logic.get_templates().get(name))
                .ok_or("a disguised object copies no template")?,
            None => object.get_template(),
        };
        let fetch = |label: &str| write_or_recover(text).fetch_owned(label);
        let mut line = crate::assets::ini_parser::display_label_text(&template.display_name, fetch);
        if line == fetch("OBJECT:Prop") {
            return Ok(None);
        }
        if line.is_empty() {
            line = fetch(&format!("ThingTemplate:{}", shown.template_name));
        }
        if shown.supply.dock_kind == DockKind::SupplyWarehouse {
            let cash = shown.supply.authored_warehouse_boxes.wrapping_mul(logic.supply_box_value());
            line.push_str(&with_number(&fetch("TOOLTIP:SupplyWarehouse"), cash));
        }

        // A garrison the enemy must not notice still shows the building's owner.
        let hidden_garrison = object
            .work
            .building_data
            .as_ref()
            .filter(|building| building.hide_garrisoned_state && !self.is_allied_with(object, local));
        let owner = match (hidden_garrison, disguise) {
            (Some(building), _) if object.owner_player_id.is_some() => {
                building.original_garrison_player_id
            }
            (_, Some(disguise)) => disguise.shown_player_id,
            _ => object.owner_player_id,
        };
        let Some(owner) = owner else {
            return Ok(Some(Tooltip { text: line, color: None }));
        };
        let player = logic.get_players().get(&owner).ok_or("a hovered object's player is absent")?;
        let side = logic
            .resolved_player_template(owner)
            .ok_or("a hovered object's player has no side")?;
        if side.is_playable_side() && self.is_multiplayer_match() {
            line = format!("{line}\n{}", player.name);
        }
        let (r, g, b) = player.color_rgb;
        Ok(Some(Tooltip { text: line, color: Some([r, g, b, 255]) }))
    }

    fn is_multiplayer_match(&self) -> bool {
        use crate::game_logic::GameMode;
        let mode = match self.game_logic.game_mode() {
            GameMode::SinglePlayer => 0,
            GameMode::Skirmish => 2,
            GameMode::Replay => 3,
            GameMode::Shell => 4,
            GameMode::Internet => 5,
            GameMode::None => 6,
            _ => 1,
        };
        self.game_logic.timing.replay_pending.recorder_owned().is_multiplayer_for_game_mode(mode)
    }
}

/// Put a number into a translated format. One without a place for it gets it at the end.
fn with_number(format: &str, number: i32) -> String {
    match ["%d", "%i", "{}"].into_iter().find(|place| format.contains(place)) {
        Some(place) => format.replacen(place, &number.to_string(), 1),
        None => format!("{format}{number}"),
    }
}

#[cfg(test)]
mod tests {
    use super::with_number;

    #[test]
    fn a_warehouse_shows_its_signed_cash_value() {
        assert_eq!(with_number(" ($%d)", -250), " ($-250)");
        assert_eq!(with_number(" ($%i)", 0), " ($0)");
        assert_eq!(with_number("Value: ", 150), "Value: 150");
    }
}
