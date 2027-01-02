use super::*;

fn button(command: &str) -> CommandButton {
    CommandButton { command: command.into(), ..Default::default() }
}

#[test]
fn each_press_keeps_the_quantity_of_its_modifier_keys() {
    let press = ButtonPress {
        button: button("UNIT_BUILD"),
        player_id: 0,
        casters: vec![1],
        passenger: None,
    };
    let quantity = |keys: &[NamedKey]| {
        let keys = keys.iter().map(|key| Key::Named(*key)).collect();
        ButtonOrder::new(press.clone(), &keys).quantity
    };
    assert_eq!(quantity(&[]), 1);
    assert_eq!(quantity(&[NamedKey::Shift]), 5);
    assert_eq!(quantity(&[NamedKey::Shift, NamedKey::Control]), 9);
}

#[test]
fn the_authored_command_decides_and_the_name_does_not() {
    let named = |name: &str, command: &str| {
        Action::of(&CommandButton { name: name.into(), ..button(command) })
    };
    for (command, ability) in [
        ("HIJACK_VEHICLE", PendingUnitAbility::Hijack),
        ("SABOTAGE_BUILDING", PendingUnitAbility::Sabotage),
        ("CONVERT_TO_CARBOMB", PendingUnitAbility::ConvertToCarbomb),
    ] {
        let expected = Some(Action::Aim(Aim::UnitAbility(ability)));
        assert_eq!(named("Slth_Command_Anything", command), expected);
    }
    for (command, mode) in [
        ("GUARD", GuardMode::Normal),
        ("guard_without_pursuit", GuardMode::WithoutPursuit),
        ("GUARD_FLYING_UNITS_ONLY", GuardMode::FlyingUnitsOnly),
    ] {
        assert_eq!(named("Command_Guard", command), Some(Action::Aim(Aim::Guard(mode))));
    }
    assert_eq!(named("Command_Stop", "NONE"), None);
}

#[test]
fn a_weapon_button_keeps_its_slot_shots_and_options() {
    let mut fire = CommandButton {
        weapon_slot: WeaponSlotType::Secondary,
        max_shots_to_fire: 1,
        ..button("FIRE_WEAPON")
    };
    // ControlBarCommandProcessing.cpp:799-808: without a target it fires at once.
    assert_eq!(
        Action::of(&fire),
        Some(Action::Order(CommandType::DoWeapon {
            weapon_slot: WeaponSlot::Secondary,
            max_shots_to_fire: 1,
            target: WeaponTarget::None,
        }))
    );
    fire.options_bits = (Options::NEED_TARGET_POS | Options::USES_MINE_CLEARING_WEAPONSET).bits();
    let Some(Action::Aim(Aim::Weapon(weapon))) = Action::of(&fire) else {
        panic!("it waits for a target");
    };
    assert!(weapon.uses_mine_clearing_weapon_set());
    assert_eq!((weapon.weapon_slot, weapon.max_shots_to_fire), (WeaponSlot::Secondary, 1));

    let switch = CommandButton { weapon_slot: WeaponSlotType::Tertiary, ..button("SWITCH_WEAPON") };
    assert_eq!(Action::of(&switch), Some(Action::Order(CommandType::SwitchWeapons { slot: 2 })));
}

#[test]
fn an_upgrade_requirement_does_not_make_a_button_research_it() {
    let fire = CommandButton { upgrade: "Upgrade_Needed".into(), ..button("FIRE_WEAPON") };
    assert!(matches!(Action::of(&fire), Some(Action::Order(CommandType::DoWeapon { .. }))));
    assert_eq!(Action::of(&button("OBJECT_UPGRADE")), Some(Action::Research));
}

#[test]
fn bar_selection_uses_any_visible_duplicate_and_keeps_first_click_order() {
    use crate::game_logic::{GameLogic, KindOf, Team, ThingTemplate};
    use crate::presentation_frame::PresentationFrame;
    let mut logic = GameLogic::new();
    let mut template = ThingTemplate::new("BarVehicle");
    template.add_kind_of(KindOf::Vehicle);
    template.set_health(100.0);
    logic
        .definitions
        .templates
        .insert(template.name.clone(), template);
    let first = logic
        .create_object("BarVehicle", Team::USA, glam::Vec3::ZERO)
        .unwrap();
    let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
    let mut visible = frame.objects.by_id(first).unwrap().clone();
    visible.team = frame.local_team();
    visible.selection.selectable = true;
    visible.selection.unselectable = false;
    visible.drawable_hidden = false;
    let mut hidden = visible.clone();
    hidden.drawable_hidden = true;
    let mut second = visible.clone();
    second.id = ObjectId(first.0 + 1);
    let id = second.id;
    let mut hidden_only = hidden.clone();
    hidden_only.id = ObjectId(first.0 + 2);
    frame.objects.clear();
    frame.objects.extend([hidden, visible, second, hidden_only]);
    let clicks = [id.0, first.0 + 2, first.0, id.0, first.0 + 3];
    assert_eq!(selectable_units(&frame, &clicks), [id, first]);
    assert_eq!(selectable_units(&frame, &[first.0]), [first]);
}
