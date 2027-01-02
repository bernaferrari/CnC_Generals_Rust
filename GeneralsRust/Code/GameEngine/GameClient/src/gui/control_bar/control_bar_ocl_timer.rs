//! Control-bar OCL timer helpers.
//!
//! Ported from `ControlBarOCLTimer.cpp` (Author: Colin Day, March 2002).
//!
//! Provides UI display and update logic for the OCL (Object Creation List) timer context.
//! When a selected object has an active OCL countdown, the control bar shows remaining time
//! and a progress bar.

use super::ControlBarContext;
pub use generals_presentation::hud::{
    OclTimerButtonKind, format_ocl_timer_display, ocl_timer_button_kind,
};
use game_engine::common::game_common::LOGICFRAMES_PER_SECOND;







pub fn ocl_timer_kind_for_object(obj_id: u32) -> OclTimerButtonKind {
    if let Some(obj_arc) = gamelogic::object::registry::OBJECT_REGISTRY.get_object(obj_id) {
        if let Ok(obj) = obj_arc.read() {
            return ocl_timer_button_kind(
                obj.is_kind_of(generals_sim::kind_of::classic::KindOf::TechBuilding),
                obj.is_kind_of(generals_sim::kind_of::classic::KindOf::AutoRallypoint),
            );
        }
    }
    if let Some(entry) = crate::presentation_translator_residual::translator_catalog_entry(obj_id) {
        let is_tech = crate::presentation_translator_residual::translator_entry_has_kind(
            &entry,
            "TECH_BUILDING",
        );
        let is_rally = crate::presentation_translator_residual::translator_entry_has_kind(
            &entry,
            "AUTO_RALLYPOINT",
        );
        return ocl_timer_button_kind(is_tech, is_rally);
    }
    // Fail-closed: unknown creator is not assumed Sell.
    OclTimerButtonKind::Hidden
}

fn ocl_timer_command_button(kind: OclTimerButtonKind) -> Option<super::CommandButton> {
    match kind {
        OclTimerButtonKind::Sell => Some(super::CommandButton {
            command_name: "Command_Sell".to_string(),
            command_type: game_engine::common::message_stream::CommandType::Sell,
            ..Default::default()
        }),
        OclTimerButtonKind::RallyPoint => Some(super::CommandButton {
            command_name: "Command_SetRallyPoint".to_string(),
            command_type: game_engine::common::message_stream::CommandType::SetRallyPoint,
            ..Default::default()
        }),
        OclTimerButtonKind::Hidden => None,
    }
}

/// Populate OCL timer command buttons into the control bar context.
///
/// C++ ControlBarOCLTimer.cpp:55 `populateOCLTimer`: adds a sell button
/// (`Command_Sell`) for non-tech buildings, a rally-point button
/// (`Command_SetRallyPoint`) for tech buildings with `AUTO_RALLYPOINT`,
/// or hides the button. The timer display is updated via `update_context_ocl_timer`.
pub fn populate_ocl_timer_commands(
    context: &mut ControlBarContext,
) -> Result<(), Box<dyn std::error::Error>> {
    let Some(&obj_id) = context.selected_objects.first() else {
        return Ok(());
    };

    context.available_commands.retain(|command| {
        command.command_name != "Command_Sell" && command.command_name != "Command_SetRallyPoint"
    });

    if let Some(button) = ocl_timer_command_button(ocl_timer_kind_for_object(obj_id)) {
        context.available_commands.push(button);
    }

    Ok(())
}



#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_ocl_timer_display() {
        crate::test_support::ensure_ambient_host();
        let (text, progress) = format_ocl_timer_display(65, 0.5);
        assert_eq!(text, "1:05");
        assert!((progress - 50.0).abs() < 0.01);

        let (text, progress) = format_ocl_timer_display(120, 1.0);
        assert_eq!(text, "2:00");
        assert!((progress - 100.0).abs() < 0.01);

        let (text, progress) = format_ocl_timer_display(5, 0.0);
        assert_eq!(text, "0:05");
        assert!((progress - 0.0).abs() < 0.01);
    }







    #[test]
    fn test_ocl_timer_button_kind_matches_cpp() {
        crate::test_support::ensure_ambient_host();
        assert_eq!(
            ocl_timer_button_kind(false, false),
            OclTimerButtonKind::Sell
        );
        assert_eq!(ocl_timer_button_kind(false, true), OclTimerButtonKind::Sell);
        assert_eq!(
            ocl_timer_button_kind(true, true),
            OclTimerButtonKind::RallyPoint
        );
        assert_eq!(
            ocl_timer_button_kind(true, false),
            OclTimerButtonKind::Hidden
        );
    }
}
