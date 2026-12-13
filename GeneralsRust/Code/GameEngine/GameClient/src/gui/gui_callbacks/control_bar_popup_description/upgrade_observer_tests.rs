use super::super::*;
use super::*;
use game_engine::common::system::upgrade::UpgradeTemplate;

use crate::gui::game_window::WindowEventEffects;

#[test]
fn receiving_promotion_tooltip_shows_rank_description_and_point_cost() {
    crate::test_support::ensure_ambient_host();
    let mut manager = WindowManager::new();
    let parent = manager.test_create_window(None, 0, 0, 500, 150).unwrap();
    let mut field = |suffix: &str| {
        let window = manager.test_create_window(Some(&parent), 0, 0, 480, 20).unwrap();
        let name = format!("ControlBarPopupDescription.wnd:StaticText{suffix}");
        window.borrow_mut().set_id(NameKeyGenerator::name_to_key(&name) as i32);
        window
    };
    let name = field("Name");
    let description = field("Description");
    let cost = field("Cost");
    let layout = Rc::new(RefCell::new(WindowLayout::new("PromotionTooltip".into())));
    layout.borrow_mut().add_window(parent);
    let command = IniCommandButton {
        command: "PURCHASE_SCIENCE".into(),
        text_label: "Training".into(),
        descriptive_text: "New units start as veterans.".into(),
        purchase_cost: 2,
        sciences_ids: vec![99],
        ..Default::default()
    };
    let source = UpgradeTooltipSource::Receiving(&|_, _| panic!("already observed"));
    WindowEventEffects::with_standalone(|effects| {
        populate_layout_for_command(&layout, &command, None, None, &mut manager, source, effects);
    });
    assert_eq!(name.borrow().get_text(), command.text_label);
    assert_eq!(description.borrow().get_text(), command.descriptive_text);
    assert!(!cost.borrow().is_hidden());
    assert_eq!(cost.borrow().get_text(), format_template(&GameText::fetch("TOOLTIP:ScienceCost"), &["2".into()]));
}

#[test]
fn receiving_upgrade_tooltip_uses_own_purchased_conflicting_and_cost_observations() {
    crate::test_support::ensure_ambient_host();
    if let crate::test_process::TestProcess::ParentVerified = crate::test_process::run_bounded(
        module_path!(),
        "receiving_upgrade_tooltip_uses_own_purchased_conflicting_and_cost_observations",
    ) {
        return;
    }
    let mut manager = WindowManager::new();
    let parent = manager
        .test_create_window(None, 0, 0, 500, 150)
        .unwrap();
    parent
        .borrow_mut()
        .set_id(NameKeyGenerator::name_to_key("ReceivingUpgradeTooltip:Parent") as i32);
    let description = manager
        .test_create_window(Some(&parent), 0, 0, 480, 120)
        .unwrap();
    description
        .borrow_mut()
        .set_id(NameKeyGenerator::name_to_key(
            "ControlBarPopupDescription.wnd:StaticTextDescription",
        ) as i32);
    let cost = manager
        .test_create_window(Some(&parent), 0, 0, 80, 20)
        .unwrap();
    cost.borrow_mut().set_id(NameKeyGenerator::name_to_key(
        "ControlBarPopupDescription.wnd:StaticTextCost",
    ) as i32);
    let layout = Rc::new(RefCell::new(WindowLayout::new(
        "ReceivingUpgradeTooltip".into(),
    )));
    layout.borrow_mut().add_window(parent);
    let mut authored = IniCommandButton::default();
    authored.name = "ReceivingUpgradeCommand".into();
    authored.upgrade = "Upgrade_ReceivingTooltip".into();
    authored.command = "PLAYER_UPGRADE".into();
    authored.purchased_label = "ReceivingPurchased".into();
    authored.conflicting_label = "ReceivingConflict".into();
    authored.descriptive_text = "ReceivingBase".into();
    let mut template = UpgradeTemplate::new("Upgrade_ReceivingTooltip".into());
    template.set_cost(321);
    let template = Arc::new(template);
    let mut window = GameWindow::new();
    window.set_user_data(LiveCommandButton {
        command_name: authored.name.clone(),
        upgrade: authored.upgrade.clone(),
        ..Default::default()
    });
    for (completed, object_completed, affected, object_button, expected) in [
        (true, false, None, false, "ReceivingPurchased"),
        (false, true, Some(false), true, "ReceivingPurchased"),
        (false, false, Some(false), true, "ReceivingConflict"),
        (false, false, Some(true), true, "ReceivingBase"),
        (false, false, Some(false), false, "ReceivingBase"),
    ] {
        let mut command = authored.clone();
        if object_button {
            command.command = "OBJECT_UPGRADE".into();
        }
        let observe = |name: &str, upgrade: &str| {
            assert_eq!(name, command.name);
            assert_eq!(upgrade, command.upgrade);
            UpgradeTooltipObservation {
                command: Some(command.clone()),
                template: Some(Arc::clone(&template)),
                completed,
                object_completed,
                object_affected: affected,
            }
        };
        let source = UpgradeTooltipSource::Receiving(&observe);
        let (command, status) = resolve_command_button_from_source(&window, source, None).unwrap();
        WindowEventEffects::with_standalone(|effects| populate_layout_for_command(
            &layout,
            &command,
            status,
            None,
            &mut manager,
            source,
        effects));
        assert_eq!(description.borrow().get_text(), GameText::fetch(expected));
        if expected == "ReceivingBase" {
            assert_eq!(
                cost.borrow().get_text(),
                format_template(&GameText::fetch("TOOLTIP:Cost"), &["321".into()])
            );
        }
    }
    let missing = |_: &str, _: &str| UpgradeTooltipObservation {
        command: None,
        template: None,
        completed: true,
        object_completed: true,
        object_affected: Some(false),
    };
    assert!(
        resolve_command_button_from_source(&window, UpgradeTooltipSource::Receiving(&missing), None)
            .is_none()
    );
    let missing_upgrade = |_: &str, _: &str| UpgradeTooltipObservation {
        command: Some(authored.clone()),
        template: None,
        completed: true,
        object_completed: true,
        object_affected: Some(false),
    };
    let source = UpgradeTooltipSource::Receiving(&missing_upgrade);
    let (command, status) = resolve_command_button_from_source(&window, source, None).unwrap();
    WindowEventEffects::with_standalone(|effects| populate_layout_for_command(
        &layout,
        &command,
        status,
        None,
        &mut manager,
        source,
    effects));
    assert_eq!(
        description.borrow().get_text(),
        GameText::fetch("ReceivingBase")
    );
}
