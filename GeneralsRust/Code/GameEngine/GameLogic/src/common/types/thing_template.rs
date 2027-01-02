// Coordinate helper functions

// Trait definitions for object system interfaces

/// Thing template interface trait
pub(crate) trait ThingTemplate: Any + AsAny + Send + Sync + std::fmt::Debug {
    fn get_name(&self) -> &AsciiString;
}
