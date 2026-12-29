//! Sources for ControlBarMultiSelect.cpp. The HUD and native control bar
//! resolve the actual slots together in generals_sim::command::CommandStrip.

use super::control_bar::ControlBar;
use gamelogic::object::registry::OBJECT_REGISTRY;
use generals_sim::kind_of::classic::KindOf;
use generals_sim::object::ObjectStatusTypes;

/// Only standalone clients without a receiving snapshot need to walk objects.
/// An installed roster is authoritative, even when every member is sold.
pub(super) fn selected_sets(bar: &ControlBar, ids: &[u32]) -> Vec<String> {
    if let Some(port) = bar.control_bar_roster_port() {
        return port
            .control_bar_command_set_scans(ids)
            .into_iter()
            .filter(|scan| !scan.ignored_in_gui && !scan.sold)
            .map(|scan| scan.command_set_name)
            .collect();
    }
    ids.iter()
        .filter_map(|&id| {
            let object = OBJECT_REGISTRY.get_object(id)?;
            let object = object.read().ok()?;
            if object.is_kind_of(KindOf::IgnoredInGui)
                || object.test_status(ObjectStatusTypes::Sold)
            {
                return None;
            }
            Some(object.get_command_set_string().to_string())
        })
        .collect()
}

/// The remaining science and observer panels need the full INI set.
pub(super) fn find_catalog_command_set(
    bar: &ControlBar,
    name: &str,
) -> Option<game_engine::common::ini::ini_command_set::CommandSet> {
    bar.command_definitions()?.find_command_set_nocase(name)
}
