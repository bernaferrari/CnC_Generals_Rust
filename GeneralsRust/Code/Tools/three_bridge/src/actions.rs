//! Contextual commands are resolved twice, first for display and again when
//! issuing the order. Never accept weapon slots, upgrade IDs or cooldowns
//! supplied by a client.
pub use crate::wire::Action;
use crate::wire::CommandAim as Aim;
use anyhow::Result;
use generals_main::game_logic::ObjectId;
use generals_main::parallel_harness::HeadlessSkirmish;
use generals_main::presentation_frame::CommandFrame;
use generals_presentation::command::{CasterCommands, CommandKind, CommandPanel};
use generals_sim::command::CommandType;
#[cfg(test)]
use generals_sim::command::PowerTarget;
use glam::Vec3;

fn strip(row: &CasterCommands) -> impl Iterator<Item = Action> {
    row.offers.iter().map(move |offer| Action {
        source_id: row.id.0,
        name: offer.name.clone(),
        label: offer.label.clone(),
        kind: match offer.kind {
            CommandKind::Order => "order",
            CommandKind::Power => "power",
            CommandKind::Superweapon => "superweapon",
            CommandKind::Train => "train",
            CommandKind::Build => "build",
            CommandKind::Upgrade => "upgrade",
            CommandKind::Weapon => "weapon",
            CommandKind::Cancel { .. } => "cancel",
        },
        target: offer.aim(),
        enabled: offer.enabled,
        status: offer.status.label(),
        progress: offer.progress,
        cost: offer.cost,
    })
}

fn panel_actions(panel: CommandPanel<'_>) -> Vec<Action> {
    let promotions = panel.promotions.iter().map(|button| Action {
        source_id: 0, // Player command. No actor is selected or issued an order.
        name: button.command_name.clone(),
        kind: "promotion",
        label: button.science.clone(),
        target: Aim::None,
        enabled: button.enabled,
        status: if button.purchased {
            "Acquired"
        } else if button.enabled {
            "Unlock"
        } else {
            "Locked"
        },
        progress: None,
        cost: None,
    });
    panel
        .selection
        .into_iter()
        .flat_map(strip)
        .chain(promotions)
        .chain(panel.shortcuts.iter().flat_map(strip))
        .collect()
}

pub fn actions(frame: &CommandFrame) -> Vec<Action> {
    panel_actions(frame.panel())
}

pub fn resolve(
    frame: &CommandFrame,
    game: &HeadlessSkirmish,
    source: u32,
    name: &str,
    location: Option<[f32; 3]>,
    target_id: Option<u32>,
) -> Result<CommandType> {
    frame.resolve(
        game.logic(),
        ObjectId(source),
        name,
        location.map(Vec3::from_array),
        target_id.map(ObjectId),
    )
}

#[cfg(test)]
mod tests;
