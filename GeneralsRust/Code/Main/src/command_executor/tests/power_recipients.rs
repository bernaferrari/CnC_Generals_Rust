use super::{CommandExecutor, dispatch_test_command};
use crate::command_executor::TaskEffect;
use crate::command_system::{CommandResult, CommandType, PowerTarget, SpecialPowerType};
use crate::game_logic::{
    AIState, CapturePowerKind, GameLogic, HackInternetAIUpdateMetadata, KindOf, ObjectId,
    PendingSpecialAbility, Player, Team, ThingTemplate,
};
use game_engine::common::game_common::Relationship;
use glam::Vec3;

fn world() -> GameLogic {
    let mut world = GameLogic::new();
    // No map or local shroud in this command fixture.
    let mut player = Player::new(0, Team::China, "Caster", false);
    player.set_map_relationship(1, Relationship::Enemies);
    world.add_player(player);
    world.add_player(Player::new(1, Team::GLA, "Opponent", false));
    world.admit_default_locomotors_if_unadmitted();
    for (name, kind) in [
        ("ChinaInfantryBlackLotus", KindOf::Infantry),
        ("Escort", KindOf::Vehicle),
        ("Building", KindOf::Structure),
    ] {
        let mut template = ThingTemplate::new(name);
        template
            .add_kind_of(kind)
            .add_kind_of(KindOf::Selectable)
            .set_health(100.);
        if kind == KindOf::Infantry {
            template
                .set_locomotor_name(crate::game_logic::locomotor_bootstrap::BASIC_HUMAN_LOCOMOTOR);
            template.capture.power = CapturePowerKind::BlackLotus;
        }
        world.definitions.templates.insert(name.into(), template);
    }
    world
}

fn caster(world: &mut GameLogic, x: f32, power: SpecialPowerType) -> ObjectId {
    let id = world
        .create_object_for_player("ChinaInfantryBlackLotus", 0, Vec3::X * x)
        .unwrap();
    world
        .host_object_mut(id)
        .unwrap()
        .abilities.special_powers
        .cooldowns
        .insert(power, 0.);
    id
}

fn dispatch(
    world: &mut GameLogic,
    order: CommandType,
    actors: &[ObjectId],
    recipients: &[ObjectId],
) -> CommandResult {
    assert_eq!(
        TaskEffect::of(&order).recipients(world, actors).as_ref(),
        recipients
    );
    CommandExecutor::new(world, 0)
        .execute_command(dispatch_test_command(order, 0, actors.to_vec()))
        .unwrap()
}

#[test]
fn unit_power_recipients_exclude_escorts_unready_casters_and_illegal_targets() {
    use SpecialPowerType::BlackLotusDisableVehicle;
    let mut world = world();
    let escort = world
        .create_object_for_player("Escort", 0, Vec3::Z * 20.)
        .unwrap();
    let enemy = world
        .create_object_for_player("Escort", 1, Vec3::Z * 250.)
        .unwrap();
    let ready = caster(&mut world, 30., BlackLotusDisableVehicle);
    let reloading = caster(&mut world, 60., BlackLotusDisableVehicle);
    world
        .host_object_mut(reloading)
        .unwrap()
        .abilities.special_powers
        .cooldowns
        .insert(BlackLotusDisableVehicle, 5.);
    let group = [escort, reloading, ready];
    let order = |id| CommandType::DoSpecialPower {
        power_type: BlackLotusDisableVehicle,
        target: PowerTarget::Object(id),
    };
    assert_eq!(
        dispatch(&mut world, order(escort), &group, &[]),
        CommandResult::InvalidCommand
    );
    assert_eq!(world.host_object(ready).unwrap().ai_state(), AIState::Idle);
    assert_eq!(
        dispatch(&mut world, order(enemy), &group, &[ready]),
        CommandResult::Success
    );
    assert_eq!(
        world.pending_special_ability(ready),
        Some(PendingSpecialAbility::DisableVehicleHack { target_id: enemy })
    );
    for id in [escort, reloading] {
        assert!(world.pending_special_ability(id).is_none());
        assert_eq!(world.host_object(id).unwrap().ai_state(), AIState::Idle);
    }
}

#[test]
fn unit_power_recipients_capture_uses_first_eligible_caster_in_selection_order() {
    use SpecialPowerType::BlackLotusCaptureBuilding;
    let mut world = world();
    let building = world
        .create_object_for_player("Building", 1, Vec3::Z * 250.)
        .unwrap();
    let other = caster(&mut world, 30., BlackLotusCaptureBuilding);
    let first = caster(&mut world, 60., BlackLotusCaptureBuilding);
    let order = CommandType::DoSpecialPowerWithMetadata {
        power_type: BlackLotusCaptureBuilding,
        special_power_name: "SpecialAbilityBlackLotusCaptureBuilding".into(),
        command_button_name: "Command_BlackLotusCaptureBuilding".into(),
        options_bits: 0,
        source_object_id: 0,
        target: PowerTarget::Object(building),
    };
    assert_eq!(
        dispatch(&mut world, order, &[first, other], &[first]),
        CommandResult::Success
    );
    assert_eq!(
        world.host_object(first).unwrap().ai_state(),
        AIState::Capturing
    );
    assert_eq!(world.host_object(other).unwrap().ai_state(), AIState::Idle);
}

#[test]
fn unit_power_recipients_repeat_hack_skips_active_hacker_and_keeps_unpack_timer() {
    let mut world = world();
    let mut template = ThingTemplate::new("Hacker");
    template.add_kind_of(KindOf::Infantry).set_health(100.);
    template.powers.hack_internet_ai_update = Some(HackInternetAIUpdateMetadata {
        unpack_time_frames: 30,
        pack_time_frames: 30,
        cash_update_delay_frames: 60,
        cash_update_delay_fast_frames: 30,
        regular_cash_amount: 5,
        veteran_cash_amount: 6,
        elite_cash_amount: 8,
        heroic_cash_amount: 10,
        xp_per_cash_update: 1.,
        pack_unpack_variation_factor: 0.,
    });
    world.definitions.templates.insert("Hacker".into(), template);
    let active = world
        .create_object_for_player("Hacker", 0, Vec3::ZERO)
        .unwrap();
    let idle = world
        .create_object_for_player("Hacker", 0, Vec3::X * 30.)
        .unwrap();
    assert!(world.start_hacker_internet_hack(active).unwrap());
    let unpack = world.hacker_income().peek_pack_until(active).unwrap();
    assert_eq!(
        dispatch(
            &mut world,
            CommandType::HackInternet,
            &[active, idle],
            &[idle]
        ),
        CommandResult::Success
    );
    assert!(world.hacker_income().is_hacking(idle));
    assert_eq!(
        dispatch(&mut world, CommandType::HackInternet, &[active], &[]),
        CommandResult::InvalidCommand
    );
    assert_eq!(world.hacker_income().peek_pack_until(active), Some(unpack));
}
