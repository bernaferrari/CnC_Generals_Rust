// Thing / Snapshot / ThingTemplate traits
//
// Split from `types.rs` for module-size parity.
// Observable behavior is unchanged.

// Coordinate helper functions

// Trait definitions for object system interfaces

/// Thing template interface trait
pub(crate) trait ThingTemplate: Any + AsAny + Send + Sync + std::fmt::Debug {
    fn get_name(&self) -> &AsciiString;
}

