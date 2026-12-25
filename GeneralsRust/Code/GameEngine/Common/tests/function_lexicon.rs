//! Function lexicon / FunctionPtr tests.
//!
//! `game_engine` disables lib tests (`[lib] test = false`), so these live here.

use game_engine::common::common_services::{CommonServices, with_common_services};
use std::sync::Arc;
use game_engine::common::name_key_generator::NameKeyGenerator;
use game_engine::common::system::function_lexicon::{
    FunctionLexicon, FunctionPtr, TableEntry, TableIndex,
};
use game_engine::common::system::subsystem_interface::SubsystemInterface;

fn test_function_1() {}
fn test_function_2() {}

fn entry(name: &str, f: fn()) -> TableEntry {
    TableEntry::new(name, Some(FunctionPtr::from_fn(f)))
}

