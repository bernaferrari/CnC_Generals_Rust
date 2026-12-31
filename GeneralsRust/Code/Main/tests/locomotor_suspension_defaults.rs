//! The simulation and visual bindings should preserve the original suspension
//! coefficients exactly, including signed zero. Rendering is exercised separately.
#[path = "../../GameEngine/Common/tests/support/locomotor_suspension.rs"]
mod fixture;

use fixture::suspension_bits;
use gamelogic::locomotor::ini_bridge::{convert_named, from_common_ini_template};
use generals_main::game_logic::locomotor_bootstrap::resolve_host_locomotor_binding_from_store;

#[test]
fn simulation_and_visual_bindings_preserve_original_suspension_bits() {
    fixture::for_each_loaded(|loader, store, template, expected| {
        let name = template.name.as_str();
        let direct = from_common_ini_template(template);
        let named = convert_named(store, name).unwrap();
        let binding = resolve_host_locomotor_binding_from_store(store, name).unwrap();
        assert_eq!(suspension_bits!(direct), expected, "{loader} direct {name}");
        assert_eq!(suspension_bits!(named), expected, "{loader} named {name}");
        assert_eq!(
            suspension_bits!(binding.visual_physics),
            expected,
            "{loader} visuals {name}"
        );
    });
}
