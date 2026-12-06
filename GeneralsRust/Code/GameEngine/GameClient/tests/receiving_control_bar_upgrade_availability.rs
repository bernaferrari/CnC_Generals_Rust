//! Upgrade/command availability resolved from each receiving ControlBar's own
//! upgrade catalog.
//!
//! The former `leftover_evaluate_named_command` helper was removed when
//! command availability moved to the completed-selection-frame evaluation
//! (ffdd05e84). This drives the same evaluation through the public receiving
//! path: admit the frame's selection, populate the command set from this bar's
//! own definitions, run `update_owned`, and read the resulting button state.

use std::sync::{Arc, RwLock};
use std::time::Duration;

use game_client_rust::gui::control_bar::{CommandAvailability, ControlBar, SelectedContextFacts};
use game_client_rust::gui::game_window::WindowEventEffects;
use game_engine::common::ini::{INI, INILoadType};
use game_engine::common::rts::science::{ScienceNameFacts, ScienceStore};
use game_engine::common::system::upgrade::UpgradeCenter;
use game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions;
use gamelogic::common::DefaultThingTemplate;
use gamelogic::object::registry::OBJECT_REGISTRY;
use gamelogic::object::Object;
use gamelogic::player::{Player, PlayerArcExt};
use gamelogic::system::engine_stores::{new_world_services, with_world_services, WorldServices};
use gamelogic::team::Team;
use gamelogic::thing_template::ThingTemplate;
use gamelogic::upgrade::UpgradeStatus;
use generals_sim::object::ObjectStatusMaskType;

const OBJECT_ID: u32 = 719_201;
const PLAYER_ID: i32 = 7;
const NAME: &str = "Upgrade_ReceivingAvailability";
const BUTTON: &str = "Command_ReceivingAvailability";
const OBJECT_NAME: &str = "Upgrade_ReceivingObjectOnly";
const OBJECT_BUTTON: &str = "Command_ObjectRequirement";
const QUEUED_UPGRADE: &str = "Upgrade_ReceivingCost";
const QUEUE_BUTTON: &str = "Command_ReceivingCost";
const SET: &str = "ReceivingAvailabilitySet";

#[test]
fn required_upgrade_is_resolved_from_the_receiving_bar() {
    // The world owns the selected object and the controlling player; each bar
    // owns the upgrade catalog it was admitted with.
    let world = new_world_services();
    with_world_services(&world, || check_receiving_upgrade_availability(&world));
}

fn receiving_actions() -> Arc<ReceivingActionDefinitions> {
    let source = format!(
        "CommandButton {BUTTON}\n Command = STOP\n Upgrade = {NAME}\n Options = NEED_UPGRADE\nEnd\n\
         CommandButton {OBJECT_BUTTON}\n Command = STOP\n Upgrade = {OBJECT_NAME}\n Options = NEED_UPGRADE\nEnd\n\
         CommandButton {QUEUE_BUTTON}\n Command = PLAYER_UPGRADE\n Upgrade = {QUEUED_UPGRADE}\nEnd\n\
         CommandSet {SET}\n 1 = {BUTTON}\n 2 = {OBJECT_BUTTON}\n 3 = {QUEUE_BUTTON}\nEnd\n"
    );
    let facts = ScienceNameFacts::from_store(&ScienceStore::new_owned());
    let mut actions = ReceivingActionDefinitions::default();
    actions
        .apply_source_with_load_type(&source, &facts, INILoadType::Overwrite)
        .expect("parse receiving upgrade commands");
    Arc::new(actions)
}

fn admit_world(world: &Arc<WorldServices>) -> Arc<RwLock<Player>> {
    let player = Arc::new(RwLock::new(Player::new_for_world(PLAYER_ID, world)));
    {
        let mut players = world.players().write().unwrap();
        players.add_player(Arc::clone(&player));
        players.set_local_player_index(PLAYER_ID);
    }

    let template: Arc<dyn ThingTemplate> = Arc::new(DefaultThingTemplate::new(
        "ReceivingAvailability".into(),
    ));
    let mut raw = Object::new_raw(template, OBJECT_ID, ObjectStatusMaskType::none(), None);
    let team = Arc::new(RwLock::new(Team::new(
        format!("ReceivingAvailabilityTeam{OBJECT_ID}").into(),
        OBJECT_ID + 1,
    )));
    team.write()
        .unwrap()
        .set_controlling_player_id(Some(PLAYER_ID as u32));
    raw.set_team(Some(team)).unwrap();
    let object = Arc::new(RwLock::new(raw));
    OBJECT_REGISTRY.register_object(OBJECT_ID, &object);
    player
}

fn bar_for(
    world: &Arc<WorldServices>,
    catalog: &UpgradeCenter,
    actions: &Arc<ReceivingActionDefinitions>,
) -> ControlBar {
    let mut bar = ControlBar::new();
    bar.set_receiving_upgrade_definitions(catalog, Some(Arc::clone(actions)));
    bar.bind_logic_world(Some(world));
    bar.apply_presentation_selected_context(SelectedContextFacts {
        controllable: true,
        ..Default::default()
    });
    bar.sync_command_set_from_presentation(Some(SET));
    bar.admit_presentation_selection(PLAYER_ID as u32, vec![OBJECT_ID]);
    bar
}

/// Run one owned update and read back the evaluated availability of `command`.
fn availability(bar: &mut ControlBar, command: &str) -> Option<CommandAvailability> {
    WindowEventEffects::with_standalone(|effects| {
        effects.with_manager(|manager, effects| {
            bar.update_owned(Duration::from_millis(33), manager, effects)
                .expect("update owned control bar");
        });
    });
    bar.command_availability(command)
}

fn check_receiving_upgrade_availability(world: &Arc<WorldServices>) {
    let actions = receiving_actions();
    let player = admit_world(world);

    // The receiving instance's own upgrade catalog.
    let mut catalog = UpgradeCenter::new();
    catalog.new_upgrade(NAME.into());
    let empty = UpgradeCenter::new();
    let mut owner = bar_for(world, &catalog, &actions);
    let mut peer = bar_for(world, &empty, &actions);
    assert_eq!(
        availability(&mut owner, BUTTON),
        Some(CommandAvailability::Restricted)
    );
    // The peer must not acquire an upgrade merely because another bar
    // admitted it: its own catalog has no definition for the button upgrade.
    assert_eq!(
        availability(&mut peer, BUTTON),
        Some(CommandAvailability::Available)
    );
    assert_eq!(
        availability(&mut owner, BUTTON),
        Some(CommandAvailability::Restricted)
    );

    // The same mask can be present on the player without satisfying an
    // object-type upgrade, as in C++ ControlBarCommand.cpp.
    player.add_upgrade(
        &catalog.find_upgrade(NAME).unwrap(),
        UpgradeStatus::Complete,
        None,
    );
    owner.mark_ui_dirty();
    assert_eq!(
        availability(&mut owner, BUTTON),
        Some(CommandAvailability::Available)
    );

    // Object-type upgrade vs player-type upgrade sharing one mask bit: the
    // object-type catalog defines OBJECT_NAME as an OBJECT upgrade, the
    // player-type catalog as a PLAYER upgrade. The player already completed an
    // upgrade with that mask bit, which satisfies only the player check.
    let mut object_catalog = UpgradeCenter::new();
    INI::new()
        .with_inline_source(
            &format!("Upgrade {OBJECT_NAME}\nType = OBJECT\nEnd\n"),
            |ini| {
                ini.read_line()?;
                object_catalog.parse_upgrade_definition(ini)
            },
        )
        .unwrap();
    let mut object_bar = bar_for(world, &object_catalog, &actions);
    let mut player_catalog = UpgradeCenter::new();
    player_catalog.new_upgrade(OBJECT_NAME.into());
    let mut player_bar = bar_for(world, &player_catalog, &actions);
    assert_eq!(
        availability(&mut object_bar, OBJECT_BUTTON),
        Some(CommandAvailability::Restricted)
    );
    assert_eq!(
        availability(&mut player_bar, OBJECT_BUTTON),
        Some(CommandAvailability::Available)
    );

    // Queueing an upgrade is priced from each bar's catalog: the same button
    // and player money are Available at cost 100 and Restricted at cost 101.
    let priced_catalog = |cost: i32| {
        let mut priced = catalog.clone();
        let source = format!("Upgrade {QUEUED_UPGRADE}\nBuildCost = {cost}\nEnd\n");
        INI::new()
            .with_inline_source(&source, |ini| {
                ini.read_line()?;
                priced.parse_upgrade_definition(ini)
            })
            .unwrap();
        priced
    };
    owner.set_receiving_upgrade_definitions(&priced_catalog(100), Some(Arc::clone(&actions)));
    peer.set_receiving_upgrade_definitions(&priced_catalog(101), Some(Arc::clone(&actions)));
    player.write().unwrap().get_money_mut().set_money(100);
    owner.mark_ui_dirty();
    peer.mark_ui_dirty();
    assert_eq!(
        availability(&mut owner, QUEUE_BUTTON),
        Some(CommandAvailability::Available)
    );
    assert_eq!(
        availability(&mut peer, QUEUE_BUTTON),
        Some(CommandAvailability::Restricted)
    );
    OBJECT_REGISTRY.unregister_object(OBJECT_ID);
}
