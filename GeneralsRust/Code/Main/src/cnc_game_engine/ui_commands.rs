#![allow(unused_imports, unused_variables, dead_code, non_snake_case)]
use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ProductionCancel {
    Head,
    All,
}

include!("ui_commands/helpers.rs");
include!("ui_commands/pending_commands.rs");
include!("ui_commands/placement_and_selection.rs");
include!("ui_commands/map_loading.rs");
include!("ui_commands/command_pipeline_and_queries.rs");
include!("ui_commands/production_and_named_commands.rs");

#[cfg(test)]
#[path = "ui_commands/guard_owner_tests.rs"]
mod guard_owner_tests;

include!("ui_commands/tests.rs");
