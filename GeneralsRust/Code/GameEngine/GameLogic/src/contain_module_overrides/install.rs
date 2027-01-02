//! Module-override installation / registration.
//! Split from `contain_module_overrides.rs`. Registered factory names stay identical.



// Registration order determines the numeric name keys that rules and saves use.
// Keep each constructor next to the parser for the same module.

/// Configure pure module-data admission for an unpublished receiving owner.
/// Allocates the original registration keys and installs all 213 strict
/// `ModuleData` parsers without storing any runtime `*_module_factory`
/// constructor or legacy `create_data_proc`.
pub fn register_native_module_data_catalog(
    factory: &mut game_engine::common::thing::module_factory::ModuleFactory,
) -> Result<(), String> {
    super::receiving_registration_keys::admit_original_registration_keys(factory);
    super::strict_module_data::register_native_data_parsers(factory);
    Ok(())
}

