//! Function lexicon for callback management
//!
//! This module provides a function pointer registry system for managing callbacks
//! and function lookups by name, similar to the C++ FunctionLexicon system.

use std::any::Any;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::common::{
    name_key_generator::NameKeyGenerator,
    rts::NameKeyType,
    system::subsystem_interface::{SubsystemInterface, SubsystemResult, SubsystemState},
};

/// Invalid name key constant
const INVALID_NAME_KEY: NameKeyType = 0;

/// Function pointer type for various callback functions.
///
/// Stores a real `fn()` (or none). Callers construct via [`FunctionPtr::from_fn`]
/// so the value cannot be forged from an arbitrary integer and later `transmute`d.
/// `fn()` is already `Send + Sync`.
///
/// `Eq`/`Hash` use the code address (same as the previous `usize` wrapper) so
/// lexicon `validate()` can detect duplicate registrations.
#[derive(Debug, Clone, Copy)]
pub struct FunctionPtr(Option<fn()>);

impl PartialEq for FunctionPtr {
    fn eq(&self, other: &Self) -> bool {
        self.as_ptr() == other.as_ptr()
    }
}

impl Eq for FunctionPtr {}

impl Hash for FunctionPtr {
    fn hash<H: Hasher>(&self, state: &mut H) {
        (self.as_ptr() as usize).hash(state);
    }
}

impl FunctionPtr {
    /// Wrap a typed unit function pointer.
    pub fn from_fn(f: fn()) -> Self {
        Self(Some(f))
    }

    /// Convert back to a raw function pointer address (null if unset).
    pub fn as_ptr(self) -> *const () {
        self.0.map(|f| f as *const ()).unwrap_or(std::ptr::null())
    }

    /// Create a null function pointer.
    pub fn null() -> Self {
        Self(None)
    }

    /// Check if the function pointer is null.
    pub fn is_null(self) -> bool {
        self.0.is_none()
    }

}

/// Table entry for function lookups
#[derive(Debug, Clone)]
pub struct TableEntry {
    pub key: NameKeyType,
    pub name: String,
    pub func: Option<FunctionPtr>,
}

impl TableEntry {
    /// Create a new table entry
    pub fn new(name: &str, func: Option<FunctionPtr>) -> Self {
        Self {
            key: INVALID_NAME_KEY, // Will be set when loaded into lexicon
            name: name.to_string(),
            func,
        }
    }
}

/// Table indices for different function types
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TableIndex {
    Any = -1,
    GameWinSystem = 0,
    GameWinInput,
    GameWinTooltip,
    GameWinDeviceDraw,
    GameWinDraw,
    WinLayoutInit,
    WinLayoutDeviceInit,
    WinLayoutUpdate,
    WinLayoutShutdown,
    MaxFunctionTables,
}

impl From<i32> for TableIndex {
    fn from(value: i32) -> Self {
        match value {
            -1 => TableIndex::Any,
            0 => TableIndex::GameWinSystem,
            1 => TableIndex::GameWinInput,
            2 => TableIndex::GameWinTooltip,
            3 => TableIndex::GameWinDeviceDraw,
            4 => TableIndex::GameWinDraw,
            5 => TableIndex::WinLayoutInit,
            6 => TableIndex::WinLayoutDeviceInit,
            7 => TableIndex::WinLayoutUpdate,
            8 => TableIndex::WinLayoutShutdown,
            _ => TableIndex::MaxFunctionTables,
        }
    }
}

/// Function lexicon for managing function pointer lookups
///
/// This system allows registration and lookup of function pointers by name,
/// organized into different tables for different types of callbacks.
pub struct FunctionLexicon {
    /// Function tables indexed by TableIndex
    tables: HashMap<TableIndex, Vec<TableEntry>>,
    /// Current subsystem state
    state: SubsystemState,
}

impl FunctionLexicon {
    /// Create a new function lexicon
    pub fn new() -> Self {
        Self {
            tables: HashMap::new(),
            state: SubsystemState::Uninitialized,
        }
    }

    /// Recompute name keys for all loaded tables.
    ///
    /// C++ `FunctionLexicon::init()` always re-runs `loadTable(...)` over static
    /// entries, which regenerates keys. Preserve that behavior for already-loaded
    /// Rust tables during init/reset.
    fn rekey_loaded_tables(&mut self) {
        for table in self.tables.values_mut() {
            for entry in table {
                if !entry.name.is_empty() {
                    entry.key = NameKeyGenerator::name_to_key(&entry.name);
                }
            }
        }
    }

    /// Get a table by index
    pub fn get_table(&self, table_index: TableIndex) -> Option<&Vec<TableEntry>> {
        self.tables.get(&table_index)
    }

    /// Validate all tables for duplicate function addresses
    ///
    /// This helps catch cases where multiple function names resolve to the
    /// same address (common in optimized builds with empty functions).
    pub fn validate(&self) -> bool {
        let mut all_functions = HashMap::new();
        let mut valid = true;

        for (table_idx, table) in &self.tables {
            for entry in table {
                if let Some(func_ptr) = entry.func {
                    if func_ptr.is_null() {
                        continue;
                    }
                    if let Some((existing_table, existing_name)) = all_functions.get(&func_ptr) {
                        eprintln!(
                            "WARNING! Function lexicon entries match same address! '{:?}:{}' and '{:?}:{}'",
                            existing_table, existing_name, table_idx, entry.name
                        );
                        valid = false;
                    } else {
                        all_functions.insert(func_ptr, (table_idx, &entry.name));
                    }
                }
            }
        }

        valid
    }

    /// Get the number of tables
    pub fn table_count(&self) -> usize {
        self.tables.len()
    }

}

impl SubsystemInterface for FunctionLexicon {
    fn name(&self) -> &str {
        "FunctionLexicon"
    }

    fn init(&mut self) -> SubsystemResult<()> {
        self.state = SubsystemState::Initializing;

        // C++ init reloads all static tables and recomputes NameKey values.
        // Rust keeps callback tables externally loaded, so rekey whatever is present.
        self.rekey_loaded_tables();

        // Validate the loaded tables
        if !self.validate() {
            // C++ only logs duplicate-address warnings and continues startup.
            eprintln!(
                "Function lexicon validation detected duplicate function addresses; continuing for C++ parity"
            );
        }

        self.state = SubsystemState::Running;
        Ok(())
    }

    fn update(&mut self, _delta_time: Duration) -> SubsystemResult<()> {
        // No ongoing updates needed for function lexicon
        Ok(())
    }

    fn shutdown(&mut self) -> SubsystemResult<()> {
        self.state = SubsystemState::ShuttingDown;
        self.tables.clear();
        self.state = SubsystemState::Shutdown;
        Ok(())
    }

    fn state(&self) -> SubsystemState {
        self.state
    }

    fn reset(&mut self) -> SubsystemResult<()> {
        // C++ reset() calls init() and keeps static callback tables alive.
        self.state = SubsystemState::Uninitialized;
        self.init()
    }

    fn as_any(&self) -> &(dyn Any + Send + Sync) {
        self
    }

    fn as_any_mut(&mut self) -> &mut (dyn Any + Send + Sync) {
        self
    }
}

impl Default for FunctionLexicon {
    fn default() -> Self {
        Self::new()
    }
}

/// Macro for creating function table entries
///
/// This helps create table entries with proper typing for function pointers.
#[macro_export]
macro_rules! function_table_entry {
    ($name:expr, $func:expr) => {
        TableEntry::new($name, Some(FunctionPtr::from_fn($func as fn())))
    };
    ($name:expr) => {
        TableEntry::new($name, None)
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    // Mock functions for testing
    fn test_function_1() {}
    fn test_function_2() {}

    #[test]
    fn test_table_entry_creation() {
        NameKeyGenerator::reset();
        let entry = function_table_entry!("TestFunction", test_function_1);
        assert_eq!(entry.name, "TestFunction");
        assert!(entry.func.is_some());

        let empty_entry = function_table_entry!("EmptyFunction");
        assert_eq!(empty_entry.name, "EmptyFunction");
        assert!(empty_entry.func.is_none());
    }

}
