//! Object command-button special-power / dozer / hijack C++ parity hooks.
//!
//! Child of `object` so private `Object` fields remain visible.

#![allow(unused_imports)]

use super::object_impl_imports::*;
use super::*;

impl Object {
    pub(super) fn command_source_is_forced(source: CommandSource) -> bool {
        source == CommandSourceType::FromScript
    }

    /// No-target `GUI_COMMAND_SPECIAL_POWER` → `doSpecialPower(..., cmdSource == CMD_FROM_SCRIPT)`.
    pub(super) fn command_button_special_power_no_target(
        &self,
        template_name: &str,
        options: crate::object::special_power_module::SpecialPowerCommandOptions,
        source: CommandSource,
    ) {
        self.do_special_power(
            template_name,
            options,
            Self::command_source_is_forced(source),
        );
    }

    /// No-target `GUI_COMMAND_DOZER_CONSTRUCT` / `UNIT_BUILD` → `queueCreateUnit`.
    pub(super) fn command_button_dozer_construct_no_target(
        &self,
        template: &Arc<dyn crate::common::ThingTemplate>,
    ) -> bool {
        self.queue_unit_via_production(template)
    }

}
