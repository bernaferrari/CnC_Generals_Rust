use super::*;

impl Player {

    // Debug/cheat functions.
    // Getters must exist in all build profiles: can_build / cost / build-time call sites
    // use them unconditionally. In release without internal features they always return
    // false (production-safe). Toggles remain debug/internal-only.
}
