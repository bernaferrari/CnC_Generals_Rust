//! ID-keyed unit handles for AI resolve.

#![allow(unused_imports)]

use super::identity::Unit;
use super::imports::*;

/// ID-keyed unit handles for AI resolve (borrow for the duration of an op).
/// Transitional: factory/tests register Arcs; not a second gameplay authority.
#[derive(Debug)]
pub struct UnitRegistry {}

pub fn new_unit_registry() -> Arc<StdRwLock<UnitRegistry>> {
    Arc::new(StdRwLock::new(UnitRegistry {}))
}

