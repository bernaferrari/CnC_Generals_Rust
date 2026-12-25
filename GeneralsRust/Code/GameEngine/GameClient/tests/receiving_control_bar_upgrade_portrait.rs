use std::sync::{Arc, RwLock};

use game_client_rust::gui::control_bar::ControlBar;
use game_engine::common::ini::INILoadType;
use game_engine::common::name_key_generator::NameKeyNamespace;
use game_engine::common::system::upgrade::UpgradeCenter;
use game_engine::common::thing::{
    module_factory::ModuleFactory, receiving_module_content::ReceivingModuleContent,
};
use gamelogic::object::registry::OBJECT_REGISTRY;
use gamelogic::system::engine_stores::{new_for_world, with_active_stores};

#[test]
fn presentation_keeps_sparse_upgrade_cameos_in_their_authored_slots() {
    let mut catalog = UpgradeCenter::new();
    catalog.new_upgrade("Upgrade_SlotSecond".into());
    catalog.new_upgrade("Upgrade_SlotFifth".into());
    let mut bar = ControlBar::new();
    bar.set_receiving_upgrade_definitions(&catalog, None);
    let slots = [
        "",
        "Upgrade_SlotSecond",
        "",
        "Upgrade_Missing",
        "Upgrade_SlotFifth",
    ]
    .map(str::to_owned);
    bar.sync_upgrade_cameos_from_presentation(
        &slots,
        &["Upgrade_SlotFifth".to_owned()],
        None,
        false,
        0.0,
        0.0,
    );
    let cameos = &bar.get_portrait_state().upgrade_cameos;
    assert_eq!(cameos.len(), 5);
    assert!(!cameos[0].is_visible);
    assert_eq!(cameos[1].upgrade_name, "Upgrade_SlotSecond");
    assert!(cameos[1].is_visible);
    assert!(!cameos[2].is_visible);
    assert_eq!(cameos[3].upgrade_name, "Upgrade_Missing");
    assert!(!cameos[3].is_visible);
    assert_eq!(cameos[4].upgrade_name, "Upgrade_SlotFifth");
    assert!(cameos[4].is_visible && cameos[4].is_completed);
}
