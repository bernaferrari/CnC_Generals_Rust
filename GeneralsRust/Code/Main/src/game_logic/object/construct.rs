use super::*;

mod behavior_hooks;
mod from_template;
mod queries;
mod simple;

/// C++ `ThingTemplate::getOcclusionDelay()`. Leftover factory when loaded,
/// else GameData DefaultOcclusionDelay 3000ms → 90f.
fn template_occlusion_delay_frames(template: &ThingTemplate) -> u32 {
    template
        .receiving_client_template
        .as_ref()
        .map(|definition| definition.occlusion_delay_frames())
        .unwrap_or(
            crate::game_logic::host_gamedata_lobby_residual::DEFAULT_OCCLUSION_DELAY_FRAMES_RESIDUAL
                as u32,
        )
}

/// True only when the template's AI behavior is `WorkerAIUpdate`, not `DozerAIUpdate`.

fn parse_auto_acquire_idle_bits(text: &str) -> u32 {
    use game_engine::common::thing::ai_update_data::{
        AUTO_ACQUIRE_IDLE, AUTO_ACQUIRE_IDLE_ATTACK_BUILDINGS, AUTO_ACQUIRE_IDLE_NO,
        AUTO_ACQUIRE_IDLE_NOT_WHILE_ATTACKING, AUTO_ACQUIRE_IDLE_STEALTHED,
    };
    let mut bits = 0u32;
    for tok in text.split(|c: char| c.is_whitespace() || matches!(c, '+' | '|' | ',')) {
        let t = tok.trim();
        if t.is_empty() || t == "=" {
            continue;
        }
        match t.to_ascii_uppercase().as_str() {
            "YES" => bits |= AUTO_ACQUIRE_IDLE,
            "STEALTHED" => bits |= AUTO_ACQUIRE_IDLE_STEALTHED,
            "NO" => bits |= AUTO_ACQUIRE_IDLE_NO,
            "NOTWHILEATTACKING" => bits |= AUTO_ACQUIRE_IDLE_NOT_WHILE_ATTACKING,
            "ATTACK_BUILDINGS" => bits |= AUTO_ACQUIRE_IDLE_ATTACK_BUILDINGS,
            _ => {}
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
