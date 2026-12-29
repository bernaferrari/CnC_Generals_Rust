use super::*;

mod behavior_hooks;
mod from_template;
mod queries;

impl Object {
    /// Fixtures can override the display category independently of KindOf.
    /// All simulation state must still come from the normal template path.
    #[cfg(test)]
    pub(crate) fn new_simple(id: ObjectId, object_type: ObjectType, template_name: String) -> Self {
        let mut object = Self::new(ThingTemplate::new(&template_name), id, Team::Neutral);
        object.identity.object_type = object_type;
        object
    }

    pub fn new_under_construction(template: ThingTemplate, id: ObjectId, team: Team) -> Self {
        let mut obj = Self::new(template, id, team);
        obj.work.construction.percent = 0.0;
        obj.set_status_under_construction(true);
        // C++ DozerAIUpdate::construct (DozerAIUpdate.cpp:1706-1708):
        // newly constructed objects start at one hit point.
        obj.internal_change_health(1.0 - obj.active_body_ledger.health.current);

        obj
    }
}

/// C++ `ThingTemplate::getOcclusionDelay()`. Leftover factory when loaded,
/// else GameData DefaultOcclusionDelay 3000ms → 90f.
fn template_occlusion_delay_frames(template: &ThingTemplate) -> u32 {
    template
        .draw.receiving_client_template
        .as_ref()
        .map(|definition| definition.occlusion_delay_frames())
        .unwrap_or(
            crate::game_logic::host_gamedata_lobby::DEFAULT_OCCLUSION_DELAY_FRAMES
                as u32,
        )
}

/// Raw module and template fallbacks accept mixed separators and ignore unknown
/// tokens. Use the same ordered flag names as the typed AIUpdate INI parser.
pub(crate) fn parse_auto_acquire_idle_bits(text: &str) -> u32 {
    use game_engine::common::thing::ai_update_data::AUTO_ACQUIRE_ENEMIES_NAMES;

    let mut bits = 0;
    for token in text.split(|c: char| c.is_whitespace() || matches!(c, '+' | '|' | ',')) {
        if let Some(index) = AUTO_ACQUIRE_ENEMIES_NAMES
            .iter()
            .position(|name| token.eq_ignore_ascii_case(name))
        {
            bits |= 1 << index;
        }
    }
    bits
}

fn parse_ini_yes(text: &str) -> bool {
    matches!(
        text.trim().to_ascii_lowercase().as_str(),
        "yes" | "true" | "1"
    )
}

/// Read only the installed immutable module data; never consult an active factory.
pub(crate) fn receiving_ai_policy_data(
    data: &dyn game_engine::common::thing::module::ModuleData,
) -> (u32, bool) {
    let base = data.ai_update_data();
    let bits = base
        .map(|ai| ai.auto_acquire_enemies_when_idle())
        .unwrap_or_else(|| {
            data.get_ini_field("AutoAcquireEnemiesWhenIdle")
                .map(parse_auto_acquire_idle_bits)
                .unwrap_or(0)
        });
    let forbid = base.is_some_and(|ai| ai.forbid_player_commands())
        || data
            .get_ini_field("ForbidPlayerCommands")
            .is_some_and(parse_ini_yes);
    (bits, forbid)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "body_initialization_owner_tests.rs"]
mod body_initialization_owner_tests;

#[cfg(test)]
#[path = "inactive_body_owner_tests.rs"]
mod inactive_body_owner_tests;
#[cfg(test)]
#[path = "authored_detector_tests.rs"]
mod authored_detector_tests;
