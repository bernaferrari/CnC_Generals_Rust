//! The simulation and visual bindings should preserve the original suspension
//! coefficients exactly, including signed zero. Rendering is exercised separately.
#[path = "../../GameEngine/Common/tests/support/locomotor_suspension.rs"]
mod fixture;

use fixture::suspension_bits;
use generals_main::game_logic::locomotor_bootstrap::resolve_host_locomotor_binding_from_store;

#[test]
fn simulation_and_visual_bindings_preserve_original_suspension_bits() {
    fixture::for_each_loaded(|loader, store, template, expected| {
        let name = template.name.as_str();
        let binding = resolve_host_locomotor_binding_from_store(store, name).unwrap();
        assert_eq!(
            suspension_bits!(binding.visual_physics),
            expected,
            "{loader} visuals {name}"
        );
    });
}
