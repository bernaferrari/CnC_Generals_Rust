// BehaviorModule and related control interfaces
//
// Split from `modules.rs` for module-size parity.
// Observable behavior is unchanged.

// Module interface traits matching C++ interfaces

impl fmt::Debug for dyn BodyModuleInterface + Send + Sync {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("BodyModuleInterface")
    }
}

