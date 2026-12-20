use super::*;
use super::selectable::{catalog_kind_of_flags, selection_window_chain_blocks_world_input};
use crate::ClientInstant as Instant;
use crate::display::view::{Point3, with_tactical_view, with_tactical_view_ref};
use crate::gui::game_window::{GameWindow, WindowStatus};
use crate::input::KeyModifiers;
use crate::message_stream::game_message::{Coord3D, GameMessage, GameMessageType, ICoord2D, IRegion2D, ObjectID};
use crate::message_stream::message_stream::{GameMessageDisposition, GameMessageTranslator};
use crate::test_support::with_receiving_ui;
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;
use std::sync::{Mutex, MutexGuard, OnceLock};

#[test]
fn receiving_clients_observe_their_own_groups_after_move_and_drop() {
    crate::test_support::ensure_ambient_host();
    let mut first = crate::core::game_client::GameClient::new().unwrap();
    let mut second = crate::core::game_client::GameClient::new().unwrap();
    let mut first_selection = SelectionTranslator::new();
    let mut second_selection = SelectionTranslator::new();
    first_selection.current_selection.insert(7);
    second_selection.current_selection.insert(7);
    with_receiving_ui(|ui| {
        first_selection.handle_create_control_group(2, ui);
        second_selection.handle_create_control_group(5, ui);
    });
    first.message_stream_mut().attach_translator(
        std::sync::Arc::new(std::sync::RwLock::new(first_selection)), 50,
    );
    second.message_stream_mut().attach_translator(
        std::sync::Arc::new(std::sync::RwLock::new(second_selection)), 50,
    );
    let first = Box::new(first);
    assert_eq!(first.message_stream().control_group_for_object(7), Some(Some(2)));
    assert_eq!(second.message_stream().control_group_for_object(7), Some(Some(5)));
    drop(second);
    assert_eq!(first.message_stream().control_group_for_object(7), Some(Some(2)));
}

#[test]
fn receiving_click_uses_own_viewport_and_drawables() {
    use game_engine::common::message_stream::{TranslatorPickCamera, TranslatorPickObjectFact, TranslatorPickObjectView};
    use crate::core::game_client::GameClient;
    use crate::drawable::{BasicDrawable, Drawable, DrawableId};
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    let camera = TranslatorPickCamera {
        view_matrix: glam::Mat4::IDENTITY.to_cols_array(),
        projection_matrix: glam::Mat4::IDENTITY.to_cols_array(),
        camera_position: [0.0, 0.0, -2.0],
        viewport_origin: [100, 40],
        viewport_size: [400, 200],
    };
    let fact = TranslatorPickObjectFact {
        object_id: 7, position: [0.0, 0.0, 0.0], locally_controlled: true,
        selectable: true, force_attackable: false, mine: false, shrubbery: false,
        destroyed: false, effectively_dead: false, unselectable: false, masked: false,
        hidden_for_local_player: false, structure: false, garrisonable: false,
        crate_object: false, always_selectable: false, infantry: true, vehicle: false, aircraft: false,
        template_name: "SelectionTest".to_owned(), contained: false, off_map: false, car_bomb: false,
    };
    let mut owner_client = GameClient::new().unwrap();
    let mut peer_client = GameClient::new().unwrap();
    for (client, hidden) in [(&mut owner_client, false), (&mut peer_client, true)] {
        let mut draw = BasicDrawable::new(DrawableId::INVALID);
        draw.set_object_id(Some(7));
        draw.set_drawable_hidden(hidden);
        client.register_drawable_with_template(Box::new(draw), Some("SelectionTest".into())).unwrap();
    }
    let owner = TranslatorPickObjectView {
        local_player_index: 1, objects: vec![fact],
        native_drawables: owner_client.borrow_native_drawable_owner().translator_pick_drawables(),
        camera: Some(camera),
    };
    let peer = TranslatorPickObjectView {
        native_drawables: peer_client.borrow_native_drawable_owner().translator_pick_drawables(), ..owner.clone()
    };
    let mut owner_state = crate::core::subsystems::InGameUISubsystem::default();
    let mut peer_state = crate::core::subsystems::InGameUISubsystem::default();
    let mut owner_emitted = Vec::new();
    let mut peer_emitted = Vec::new();
    let click = GameMessage::new(GameMessageType::MouseLeftClick(IRegion2D { x: 300, y: 140, width: 0, height: 0 }, 0));
    let mut owner_ui = crate::message_stream::ReceivingUi::new_with_owner(&mut owner_state, None, Some(&owner), 0, 0).with_emitter(&mut owner_emitted);
    let mut peer_ui = crate::message_stream::ReceivingUi::new_with_owner(&mut peer_state, None, Some(&peer), 0, 0).with_emitter(&mut peer_emitted);
    let mut owner_translator = SelectionTranslator::new();
    let mut peer_translator = SelectionTranslator::new();
    owner_translator.translate_with_window_query(&click, &mut |_, _, _| false, &mut owner_ui);
    peer_translator.translate_with_window_query(&click, &mut |_, _, _| false, &mut peer_ui);
    assert!(owner_emitted.iter().any(|message| matches!(message.get_type(), GameMessageType::CreateSelectedGroup(_, ids) if ids == &vec![7])));
    assert!(peer_emitted.is_empty());
    struct Viewport;
    impl crate::gui::callbacks::control_bar_callbacks::ControlBarViewport for Viewport {
        fn display_size(&self) -> (u32, u32) { (800, 600) }
        fn set_height_px(&mut self, _: i32) {}
    }
    fn interact(view: &TranslatorPickObjectView, drag: bool) -> Vec<GameMessage> {
        use crate::gui::window_manager::{ControlBarInputContext, WindowManagerOwner, dispatch_translated_window_input_for_owner};
        use crate::message_stream::window_xlat::WindowTranslator;
        use crate::message_stream::translators::CommandTranslator;
        use game_engine::common::message_stream::TranslatorClientObservation;
        let owner = WindowManagerOwner::new();
        owner.with_manager(|manager| {
            manager.test_create_window(None, 10, 10, 30, 30).unwrap();
        });
        let mut bar = crate::gui::control_bar::ControlBar::new();
        let mut viewport = Viewport;
        let mut state = crate::core::subsystems::InGameUISubsystem::default();
        state.set_input_enabled(true);
        let mut window = WindowTranslator::new();
        let mut selection = SelectionTranslator::new();
        let mut command = CommandTranslator::new();
        let mut emitted = Vec::new();
        let mut dispatch = |request, messages: &mut Vec<GameMessage>, ui: &mut dyn std::any::Any| {
            let mut context = ControlBarInputContext {
                control_bar_observation: None, diplomacy_world: None, menu_audio: None,
                input_provenance: crate::gui::control_bar::HostControlBarInputProvenance::InjectedOrUnknown,
                menus: None, ime: None, in_game_movies: None, script_display: None, window_videos: None,
                upgrade_tooltip: crate::gui::gui_callbacks::control_bar_popup_description::UpgradeTooltipSource::Standalone,
                replay_menu: None, replay_version: None, observer_roster: None, camera_options: None,
                control_bar: &mut bar, viewport: &mut viewport, replay: false, game_ending: false,
                tooltips_disabled: false, cursor_mouse: None, emitted_messages: Some(messages),
                campaign_manager: None, window_manager_owner: Some(&owner), client_frame: None,
                logic_frame: None, ui: Some(ui.downcast_mut().unwrap()), menu_world: None,
                menu_host: None, main_menu: None,
            };
            dispatch_translated_window_input_for_owner(&owner, request, &mut context)
        };
        // These translator inputs are logical coordinates; this test does not
        // exercise winit's physical-coordinate normalization.
        let events = if drag {
            vec![
                GameMessageType::RawMousePosition(ICoord2D::new(280, 120)),
                GameMessageType::RawMouseLeftButtonDown(ICoord2D::new(280, 120), 0, 1),
                GameMessageType::RawMousePosition(ICoord2D::new(320, 160)),
                GameMessageType::RawMouseLeftButtonUp(ICoord2D::new(320, 160), 0, 2),
            ]
        } else {
            vec![GameMessageType::MouseLeftClick(IRegion2D { x: 300, y: 140, width: 0, height: 0 }, 0)]
        };
        for event in events {
            let message = GameMessage::new(event);
            let observation = TranslatorClientObservation::default();
            let disposition = window.translate_game_message_with_context(&message, observation, &mut dispatch, &mut emitted, Some(view), &mut state, None);
            if disposition == GameMessageDisposition::KeepMessage {
                selection.translate_game_message_with_context(&message, observation, &mut dispatch, &mut emitted, Some(view), &mut state, None);
                command.translate_game_message_with_context(&message, observation, &mut dispatch, &mut emitted, Some(view), &mut state, None);
            }
        }
        emitted
    }
    for drag in [false, true] {
        let selected = |messages: &[GameMessage]| messages.iter().any(|message|
            matches!(message.get_type(), GameMessageType::CreateSelectedGroup(_, ids) if ids == &vec![7]));
        assert!(selected(&interact(&owner, drag)));
        assert!(!selected(&interact(&peer, drag)));
        let absent = TranslatorPickObjectView { native_drawables: Vec::new(), ..owner.clone() };
        assert!(!selected(&interact(&absent, drag)));
        let mut contained = owner.clone();
        contained.objects[0].selectable = false;
        assert!(!selected(&interact(&contained, drag)));
        let mut shrouded = owner.clone();
        shrouded.objects[0].hidden_for_local_player = true;
        assert!(!selected(&interact(&shrouded, drag)));
    }
    let mut draw = BasicDrawable::new(DrawableId::INVALID);
    draw.set_object_id(Some(3));
    owner_client.register_drawable_with_template(Box::new(draw), Some("SelectionTest".into())).unwrap();
    let mut ordered = owner.clone();
    ordered.objects.push(TranslatorPickObjectFact { object_id: 3, position: [0.08, 0.0, 0.0], ..ordered.objects[0].clone() });
    ordered.native_drawables = owner_client.borrow_native_drawable_owner().translator_pick_drawables();
    assert!(interact(&ordered, true).iter().any(|message|
        matches!(message.get_type(), GameMessageType::CreateSelectedGroup(_, ids) if ids == &vec![3, 7])));
}

/// Drive selection translation with a receiving UI. The GameMessageTranslator
/// no-context entry point intentionally keeps messages (must use with_context).
fn translate_for_test(
    translator: &mut SelectionTranslator,
    msg: &GameMessage,
    ui: &mut crate::message_stream::ReceivingUi<'_>,
) -> GameMessageDisposition {
    translator.translate_with_window_query(msg, &mut |_x, _y, _ui| false, ui)
}

fn test_state_lock() -> MutexGuard<'static, ()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

fn selectable_unit_drawable(id: ObjectID, position: Coord3D) -> SelectableDrawable {
    SelectableDrawable {
        id,
        object_id: id,
        position,
        is_structure: false,
        is_garrisonable_building: false,
        is_crate: false,
        is_selectable: true,
        is_dead: false,
        is_hidden: false,
        is_local_controlled: true,
        kind_of_flags: KINDOF_SELECTABLE | KINDOF_INFANTRY,
        status_bits: 0,
        template_name: String::new(),
        is_contained: false,
        is_off_map: false,
        is_car_bomb: false,
    }
}

/// Build the exact receiving-world ownership C++ has before SelectionXlat
/// runs: PlayerList owns local player 0, and every squad member resolves
/// through the same world's object registry (`Player.cpp:3629-3648`,
/// `Squad.cpp:83-102`). Directly seeding `translator.control_groups` is a
/// stale harness shortcut because production squad recall reads the player.
fn with_exact_control_group_world<R>(
    object_ids: &[ObjectID],
    f: impl FnOnce(&mut crate::message_stream::ReceivingUi<'_>) -> R,
) -> R {
    let world = gamelogic::system::engine_stores::new_world_services();
    gamelogic::system::engine_stores::with_world_services(&world, || {
        let player = gamelogic::player::Player::new_for_world(0, &world);
        world.players().write().unwrap().add_player(std::sync::Arc::new(
            std::sync::RwLock::new(player),
        ));
        for &id in object_ids {
            let mut object = gamelogic::object::Object::new_test(id, 100.0);
            object.set_selectable(true);
            gamelogic::object::registry::OBJECT_REGISTRY.register_object(
                id,
                &std::sync::Arc::new(std::sync::RwLock::new(object)),
            );
        }
        let mut state = crate::core::subsystems::InGameUISubsystem::default();
        state.bind_logic_world(&world);
        let mut ui = crate::message_stream::ReceivingUi::new(&mut state, 0, 0);
        f(&mut ui)
    })
}

fn seed_exact_control_group(
    ui: &crate::message_stream::ReceivingUi<'_>,
    group: u8,
    object_ids: &[ObjectID],
) {
    SelectionTranslator::exact_selection_port(ui)
        .expect("exact control-group fixture must bind a logic world")
        .create_player_hotkey_squad(ui.local_player_id(), group as i32, object_ids)
        .expect("exact control-group fixture must have local player 0");
}

fn register_selectable_units(translator: &mut SelectionTranslator, object_ids: &[ObjectID]) {
    for &id in object_ids {
        translator.register_drawable(selectable_unit_drawable(id, Coord3D::default()));
    }
}

#[test]
fn test_can_select_drawable() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    let drawable = SelectableDrawable {
        id: 1,
        object_id: 100,
        position: Coord3D::default(),
        is_structure: false,
        is_garrisonable_building: false,
        is_crate: false,
        is_selectable: true,
        is_dead: false,
        is_hidden: false,
        is_local_controlled: true,
        kind_of_flags: KINDOF_SELECTABLE | KINDOF_INFANTRY,
        status_bits: 0,
        template_name: String::new(),
        is_contained: false,
        is_off_map: false,
        is_car_bomb: false,
    };

    // Can select normally
    assert!(with_receiving_ui(|ui| drawable.can_select(false, &mut |_, _, _| false, ui)));
    assert!(with_receiving_ui(|ui| drawable.can_select(true, &mut |_, _, _| false, ui)));

    // Can't select dead units
    let mut dead = drawable.clone();
    dead.is_dead = true;
    assert!(!with_receiving_ui(|ui| dead.can_select(false, &mut |_, _, _| false, ui)));

    // Can't drag-select structures
    let mut structure = drawable.clone();
    structure.is_structure = true;
    assert!(with_receiving_ui(|ui| structure.can_select(false, &mut |_, _, _| false, ui))); // Can click-select
    assert!(!with_receiving_ui(|ui| structure.can_select(true, &mut |_, _, _| false, ui))); // Can't drag-select

    // Can't select hidden units
    let mut hidden = drawable.clone();
    hidden.is_hidden = true;
    assert!(!with_receiving_ui(|ui| hidden.can_select(false, &mut |_, _, _| false, ui)));

    // C++ SelectionXlat.cpp:181-189 — point click may select enemy/civilian/allied.
    let mut enemy = drawable.clone();
    enemy.is_local_controlled = false;
    assert!(with_receiving_ui(|ui| enemy.can_select(false, &mut |_, _, _| false, ui)));
    assert!(!with_receiving_ui(|ui| enemy.can_select(true, &mut |_, _, _| false, ui)));
    }

#[test]
fn opaque_window_chain_blocks_selection_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    let opaque = Rc::new(RefCell::new(GameWindow::new()));
    opaque
        .borrow_mut()
        .set_status_exact(WindowStatus::ENABLED | WindowStatus::ACTIVE);

    assert!(selection_window_chain_blocks_world_input(Some(opaque)));
    }

#[test]
fn see_thru_window_chain_allows_selection_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    let see_thru = Rc::new(RefCell::new(GameWindow::new()));
    see_thru.borrow_mut().set_status_exact(
        WindowStatus::ENABLED | WindowStatus::ACTIVE | WindowStatus::SEE_THRU,
    );

    assert!(!selection_window_chain_blocks_world_input(Some(see_thru)));
    }

#[test]
fn see_thru_child_with_opaque_parent_blocks_selection_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    let parent = Rc::new(RefCell::new(GameWindow::new()));
    parent
        .borrow_mut()
        .set_status_exact(WindowStatus::ENABLED | WindowStatus::ACTIVE);
    let child = Rc::new(RefCell::new(GameWindow::new()));
    child.borrow_mut().set_status_exact(
        WindowStatus::ENABLED | WindowStatus::ACTIVE | WindowStatus::SEE_THRU,
    );
    child.borrow_mut().set_parent(Some(&parent));

    assert!(selection_window_chain_blocks_world_input(Some(child)));
    }

#[test]
fn test_context_short_circuit_prefers_command_over_enemy_selection() {
    crate::test_support::ensure_ambient_host();
    with_receiving_ui(|ui| {

        let _guard = test_state_lock();
        let mut translator = SelectionTranslator::new();

        translator.register_drawable(SelectableDrawable {
            id: 1,
            object_id: 101,
            position: Coord3D::default(),
            is_structure: false,
            is_garrisonable_building: false,
            is_crate: false,
            is_selectable: true,
            is_dead: false,
            is_hidden: false,
            is_local_controlled: true,
            kind_of_flags: KINDOF_SELECTABLE | KINDOF_INFANTRY,
            status_bits: 0,
            template_name: String::new(),
            is_contained: false,
            is_off_map: false,
            is_car_bomb: false,
        });
        translator.register_drawable(SelectableDrawable {
            id: 2,
            object_id: 202,
            position: Coord3D::default(),
            is_structure: false,
            is_garrisonable_building: false,
            is_crate: false,
            is_selectable: true,
            is_dead: false,
            is_hidden: false,
            is_local_controlled: false,
            kind_of_flags: KINDOF_SELECTABLE | KINDOF_INFANTRY,
            status_bits: 0,
            template_name: String::new(),
            is_contained: false,
            is_off_map: false,
            is_car_bomb: false,
        });
        translator.current_selection.insert(101);

        let clicked = translator
            .drawable_registry
            .get(&2)
            .cloned()
            .expect("test drawable must exist");

        assert!(
            translator.should_short_circuit_selection_for_context_command(&clicked, true, ui),
            "point clicks on non-local targets should stay in the command pipeline"
        );
        });
}

#[test]
fn test_context_short_circuit_respects_prefer_selection_and_empty_selection() {
    crate::test_support::ensure_ambient_host();
    with_receiving_ui(|ui| {

        let _guard = test_state_lock();
        let mut translator = SelectionTranslator::new();

        let clicked = SelectableDrawable {
            id: 1,
            object_id: 303,
            position: Coord3D::default(),
            is_structure: false,
            is_garrisonable_building: false,
            is_crate: false,
            is_selectable: true,
            is_dead: false,
            is_hidden: false,
            is_local_controlled: true,
            kind_of_flags: KINDOF_SELECTABLE | KINDOF_INFANTRY,
            status_bits: 0,
            template_name: String::new(),
            is_contained: false,
            is_off_map: false,
            is_car_bomb: false,
        };
        translator.register_drawable(clicked.clone());

        assert!(
            !translator.should_short_circuit_selection_for_context_command(&clicked, true, ui),
            "empty selection should never short-circuit"
        );

        translator.current_selection.insert(303);
        ui.set_prefer_selection_mode(true);
        assert!(
            !translator.should_short_circuit_selection_for_context_command(&clicked, true, ui),
            "prefer-selection mode should keep the click in selection flow"
        );
        ui.set_prefer_selection_mode(false);
        });
}

#[test]
fn test_context_short_circuit_allows_point_click_on_already_selected_local_unit() {
    crate::test_support::ensure_ambient_host();
    with_receiving_ui(|ui| {

        let _guard = test_state_lock();
        let mut translator = SelectionTranslator::new();

        let clicked = SelectableDrawable {
            id: 1,
            object_id: 404,
            position: Coord3D::default(),
            is_structure: false,
            is_garrisonable_building: false,
            is_crate: false,
            is_selectable: true,
            is_dead: false,
            is_hidden: false,
            is_local_controlled: true,
            kind_of_flags: KINDOF_SELECTABLE | KINDOF_INFANTRY,
            status_bits: 0,
            template_name: String::new(),
            is_contained: false,
            is_off_map: false,
            is_car_bomb: false,
        };
        translator.register_drawable(clicked.clone());
        translator.current_selection.insert(404);

        assert!(
            translator.should_short_circuit_selection_for_context_command(&clicked, true, ui),
            "C++ contextCommandForNewSelection still short-circuits when clicking an already selected local unit"
        );
        });
}

#[test]
fn test_context_short_circuit_allows_garrisonable_drag_when_infantry_selected() {
    crate::test_support::ensure_ambient_host();
    with_receiving_ui(|ui| {

        let _guard = test_state_lock();
        let mut translator = SelectionTranslator::new();

        translator.register_drawable(SelectableDrawable {
            id: 10,
            object_id: 500,
            position: Coord3D::default(),
            is_structure: false,
            is_garrisonable_building: false,
            is_crate: false,
            is_selectable: true,
            is_dead: false,
            is_hidden: false,
            is_local_controlled: true,
            kind_of_flags: KINDOF_SELECTABLE | KINDOF_INFANTRY,
            status_bits: 0,
            template_name: String::new(),
            is_contained: false,
            is_off_map: false,
            is_car_bomb: false,
        });
        let clicked = SelectableDrawable {
            id: 11,
            object_id: 501,
            position: Coord3D::default(),
            is_structure: true,
            is_garrisonable_building: true,
            is_crate: false,
            is_selectable: true,
            is_dead: false,
            is_hidden: false,
            is_local_controlled: false,
            kind_of_flags: KINDOF_SELECTABLE | KINDOF_STRUCTURE,
            status_bits: 0,
            template_name: String::new(),
            is_contained: false,
            is_off_map: false,
            is_car_bomb: false,
        };
        translator.register_drawable(clicked.clone());
        translator.current_selection.insert(500);

        assert!(
            translator.should_short_circuit_selection_for_context_command(&clicked, false, ui),
            "infantry selecting a garrisonable building should short-circuit even for non-point selection"
        );
        });
}

#[test]
fn test_selection_translator_creation() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    let translator = SelectionTranslator::new();
    assert!(!translator.left_mouse_button_is_down);
    assert!(!translator.drag_selecting);
    assert_eq!(translator.current_selection.len(), 0);
    }

#[test]
fn test_drag_selection_start() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    let mut translator = SelectionTranslator::new();

    // Simulate mouse down
    let down_pos = ICoord2D { x: 100, y: 100 };
    translator.handle_left_button_down(down_pos);

    assert!(translator.left_mouse_button_is_down);
    assert!(!translator.drag_selecting); // Not dragging yet

    // Move mouse beyond drag tolerance
    let drag_pos = ICoord2D { x: 120, y: 120 };
    with_receiving_ui(|ui| translator.handle_mouse_position(drag_pos, ui));

    assert!(translator.drag_selecting); // Now dragging
    }

#[test]
fn test_raw_left_button_up_forwards_click_when_not_dragging() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    let mut translator = SelectionTranslator::new();

    let messages =
        with_receiving_ui(|ui| translator.handle_left_button_up(ICoord2D { x: 12, y: 34 }, KeyModifiers::empty(), ui));

    assert_eq!(messages.len(), 1);
    match &messages[0] {
        GameMessageType::MouseLeftClick(region, modifiers) => {
            assert_eq!(region.x, 12);
            assert_eq!(region.y, 34);
            assert_eq!(region.width, 0);
            assert_eq!(region.height, 0);
            assert_eq!(*modifiers, 0);
        }
        other => panic!("expected MouseLeftClick, got {other:?}"),
    }
    }

#[test]
fn test_raw_left_button_up_honors_one_click_deselect_prevention_in_alternate_mouse_mode() {
    crate::test_support::ensure_ambient_host();
    with_receiving_ui(|ui| {

        let _guard = test_state_lock();
        game_engine::common::ini::ini_game_data::init_global_data();
        let previous_alt_mouse = game_engine::common::ini::ini_game_data::get_global_data()
            .map(|data| data.read().use_alternate_mouse)
            .unwrap_or(false);
        if let Some(data) = game_engine::common::ini::ini_game_data::get_global_data() {
            data.write().use_alternate_mouse = true;
        }

        ui.set_prevent_left_click_deselection_in_alternate_mouse_mode_for_one_click(true);
        let mut translator = SelectionTranslator::new();
        translator.current_selection.insert(777);

        let messages = translator.handle_left_button_up(
            ICoord2D { x: 16, y: 24 },
            KeyModifiers::empty(),
            ui,
        );

        assert!(messages.is_empty());
        assert_eq!(translator.current_selection.len(), 1);
        assert!(
            !ui.get_prevent_left_click_deselection_in_alternate_mouse_mode_for_one_click(
            )
        );

        if let Some(data) = game_engine::common::ini::ini_game_data::get_global_data() {
            data.write().use_alternate_mouse = previous_alt_mouse;
        }
        ui.set_prevent_left_click_deselection_in_alternate_mouse_mode_for_one_click(
            false,
        );
        });
}

#[test]
fn test_double_click_selection_keeps_message_during_force_attack() {
    crate::test_support::ensure_ambient_host();
    with_receiving_ui(|ui| {

        let _guard = test_state_lock();
        let mut translator = SelectionTranslator::new();
        translator.current_selection.insert(44);
        ui.set_force_attack_mode(true);

        let disposition = translate_for_test(
            &mut translator,
            &GameMessage::new(GameMessageType::MouseLeftDoubleClick(
                IRegion2D {
                    x: 20,
                    y: 30,
                    width: 0,
                    height: 0,
                },
                0,
            )),
            ui,
        );

        assert_eq!(disposition, GameMessageDisposition::KeepMessage);
        assert!(translator.current_selection.contains(&44));
        ui.set_force_attack_mode(false);
        });
}

#[test]
fn test_control_group_management() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    let object_ids = [100, 101, 102];
    let mut translator = SelectionTranslator::new();
    register_selectable_units(&mut translator, &object_ids);
    for id in object_ids {
        translator.current_selection.insert(id);
    }

    with_exact_control_group_world(&object_ids, |ui| {
        translator.handle_create_control_group(1, ui);
        assert_eq!(translator.control_groups[1].len(), 3);

        translator.deselect_all();
        assert_eq!(translator.current_selection.len(), 0);

        translator.handle_select_control_group(1, ui);
        assert_eq!(translator.current_selection.len(), 3);
        assert_eq!(translator.last_group_sel_group, 1);
    });
}

#[test]
fn create_control_group_evicts_ids_from_other_squads() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    let mut translator = SelectionTranslator::new();
    translator.current_selection.insert(1);
    translator.current_selection.insert(2);
    with_receiving_ui(|ui| translator.handle_create_control_group(0, ui));
    translator.current_selection.clear();
    translator.current_selection.insert(2);
    translator.current_selection.insert(3);
    with_receiving_ui(|ui| translator.handle_create_control_group(1, ui));
    assert_eq!(translator.control_groups[0], vec![1]);
    let mut group1 = translator.control_groups[1].clone();
    group1.sort_unstable();
    assert_eq!(group1, vec![2, 3]);
    }

#[test]
fn test_add_control_group_double_tap_does_not_append_again() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    let object_ids = [10, 11, 99];
    let group_ids = [10, 11];
    let mut translator = SelectionTranslator::new();
    register_selectable_units(&mut translator, &group_ids);
    translator.current_selection.insert(99);

    with_exact_control_group_world(&object_ids, |ui| {
        seed_exact_control_group(ui, 1, &group_ids);
        ui.set_max_select_count(-1);

        let first = translator.handle_add_control_group(1, ui);
        assert_eq!(translator.current_selection.len(), 3);
        assert_eq!(
            first,
            vec![
                GameMessageType::CreateSelectedGroup(false, vec![10, 11]),
                GameMessageType::AddTeamSlot(1)
            ]
        );

        let second = translator.handle_add_control_group(1, ui);
        assert!(second.is_empty());
        assert_eq!(translator.current_selection.len(), 3);
    });
}

#[test]
fn selection_limit_disabled_allows_more_than_forty_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    let group_ids: Vec<_> = (1..=45).collect();
    let mut translator = SelectionTranslator::new();
    register_selectable_units(&mut translator, &group_ids);

    with_exact_control_group_world(&group_ids, |ui| {
        seed_exact_control_group(ui, 1, &group_ids);
        ui.set_max_select_count(0);
        let messages = translator.handle_select_control_group(1, ui);

        assert_eq!(translator.current_selection.len(), 45);
        assert!(!translator.displayed_max_warning);
        assert!(messages.iter().any(|message| matches!(
            message,
            GameMessageType::CreateSelectedGroup(true, ids) if ids.len() == 45
        )));
    });
}

#[test]
fn selection_limit_positive_caps_control_group_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    let group_ids: Vec<_> = (1..=45).collect();
    let mut translator = SelectionTranslator::new();
    register_selectable_units(&mut translator, &group_ids);

    with_exact_control_group_world(&group_ids, |ui| {
        seed_exact_control_group(ui, 1, &group_ids);
        ui.set_max_select_count(40);
        let messages = translator.handle_select_control_group(1, ui);

        assert_eq!(translator.current_selection.len(), 40);
        assert!(translator.displayed_max_warning);
        assert!(messages.iter().any(|message| matches!(
            message,
            GameMessageType::CreateSelectedGroup(true, ids) if ids.len() == 40
        )));
    });
}

#[test]
fn test_view_control_group_centers_on_last_group_object_without_selecting() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    let object_ids = [10, 11, 99];
    let group_ids = [10, 11];
    let mut translator = SelectionTranslator::new();
    translator.current_selection.insert(99);
    translator.register_drawable(selectable_unit_drawable(
        10,
        Coord3D::new(100.0, 200.0, 0.0),
    ));
    translator.register_drawable(selectable_unit_drawable(
        11,
        Coord3D::new(300.0, 420.0, 0.0),
    ));

    with_tactical_view(|view| {
        view.set_width(100);
        view.set_height(80);
        view.set_position(&Point3::new(0.0, 0.0, 0.0));
    });

    let disposition = with_exact_control_group_world(&object_ids, |ui| {
        seed_exact_control_group(ui, 2, &group_ids);
        translate_for_test(
            &mut translator,
            &GameMessage::new(GameMessageType::MetaViewTeam(2)),
            ui,
        )
    });

    assert_eq!(disposition, GameMessageDisposition::DestroyMessage);
    assert_eq!(translator.current_selection, HashSet::from([99]));
    // C++ SelectionXlat.cpp:1233-1241 looks at the last live squad
    // member's drawable position (300,420), not the centroid of the group.
    with_tactical_view_ref(|view| {
        assert_eq!(view.position().x, 300.0);
        assert_eq!(view.position().y, 420.0);
    });
}

#[test]
fn view_team0_is_silent_noop_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    let mut translator = SelectionTranslator::new();
    translator.control_groups[0] = vec![10];
    translator.register_drawable(SelectableDrawable {
        id: 10,
        object_id: 10,
        position: Coord3D::new(100.0, 200.0, 0.0),
        is_structure: false,
        is_garrisonable_building: false,
        is_crate: false,
        is_selectable: true,
        is_dead: false,
        is_hidden: false,
        is_local_controlled: true,
        kind_of_flags: KINDOF_SELECTABLE | KINDOF_INFANTRY,
        status_bits: 0,
        template_name: String::new(),
        is_contained: false,
        is_off_map: false,
        is_car_bomb: false,
    });
    with_tactical_view(|view| {
        view.set_position(&Point3::new(0.0, 0.0, 0.0));
    });
    let disposition = with_receiving_ui(|ui| {
        translate_for_test(
            &mut translator,
            &GameMessage::new(GameMessageType::MetaViewTeam(0)),
            ui,
        )
    });
    assert_eq!(disposition, GameMessageDisposition::DestroyMessage);
    with_tactical_view_ref(|view| {
        assert_eq!(view.position().x, 0.0);
        assert_eq!(view.position().y, 0.0);
    });
    }

#[test]
fn test_is_click_tolerance() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    let translator = SelectionTranslator::new();

    let anchor = ICoord2D { x: 100, y: 100 };
    let start_time = Instant::now();

    // Within tolerance
    let near = ICoord2D { x: 102, y: 102 };
    assert!(translator.is_click(&anchor, &near, start_time, start_time));

    // Outside distance tolerance
    let far = ICoord2D { x: 120, y: 120 };
    assert!(!translator.is_click(&anchor, &far, start_time, start_time));

    // Would test time tolerance but can't easily mock time in test
    }

#[test]
fn test_build_region() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    let translator = SelectionTranslator::new();

    let p1 = ICoord2D { x: 100, y: 100 };
    let p2 = ICoord2D { x: 200, y: 150 };

    let region = translator.build_region(&p1, &p2);

    assert_eq!(region.x, 100);
    assert_eq!(region.y, 100);
    assert_eq!(region.width, 100);
    assert_eq!(region.height, 50);

    // Test reverse order
    let region2 = translator.build_region(&p2, &p1);
    assert_eq!(region, region2);
    }

#[test]
fn test_right_click_cancels_pending_command_without_clearing_selection() {
    crate::test_support::ensure_ambient_host();
    with_receiving_ui(|ui| {

        let _guard = test_state_lock();

        use game_engine::common::message_stream::CommandType;

        let mut translator = SelectionTranslator::new();
        translator.current_selection.insert(7);
        ui.set_pending_command(CommandType::PlaceBeacon, 0x20, 99);
        ui.set_scrolling(true);

        translator.handle_right_button_down(ICoord2D { x: 50, y: 60 }, 0, Coord3D::default());
        let messages = translator.handle_right_button_up(
            ICoord2D { x: 50, y: 60 },
            0,
            Coord3D::default(),
            ui,
        );

        assert!(messages.is_empty());
        assert_eq!(translator.current_selection.len(), 1);
        assert!(ui.get_pending_command().is_none());
        assert!(!ui.is_scrolling());
        });
}

#[test]
fn test_right_click_slow_release_does_not_cancel_pending_command() {
    crate::test_support::ensure_ambient_host();
    with_receiving_ui(|ui| {

        let _guard = test_state_lock();

        use game_engine::common::message_stream::CommandType;

        let mut translator = SelectionTranslator::new();
        translator.current_selection.insert(7);
        ui.set_pending_command(CommandType::PlaceBeacon, 0x20, 99);

        translator.handle_right_button_down(ICoord2D { x: 50, y: 60 }, 10, Coord3D::default());
        let messages = translator.handle_right_button_up(
            ICoord2D { x: 50, y: 60 },
            10 + DRAG_TOLERANCE_MS as u32 + 1,
            Coord3D::default(),
            ui,
        );

        assert!(messages.is_empty());
        assert_eq!(translator.current_selection.len(), 1);
        assert!(ui.get_pending_command().is_some());
        ui.clear_pending_command();
        });
}

#[test]
fn test_mouse_left_click_quit_menu_guard() {
    crate::test_support::ensure_ambient_host();
    with_receiving_ui(|ui| {

        let _guard = test_state_lock();

        let mut translator = SelectionTranslator::new();
        ui.set_quit_menu_visible(true);

        let disposition =
            translate_for_test(&mut translator, &GameMessage::new(GameMessageType::MouseLeftClick(
                IRegion2D {
                    x: 20,
                    y: 30,
                    width: 0,
                    height: 0,
                },
                0,
            )), ui);

        assert_eq!(disposition, GameMessageDisposition::DestroyMessage);
        ui.set_quit_menu_visible(false);
        });
}

#[test]
fn test_meta_options_clears_left_selection_feedback_state() {
    crate::test_support::ensure_ambient_host();
    with_receiving_ui(|ui| {

        let _guard = test_state_lock();

        let mut translator = SelectionTranslator::new();
        translator.set_left_mouse_button(true);
        translator.set_drag_selecting(true);
        ui.set_selecting(true);

        let disposition =
            translate_for_test(&mut translator, &GameMessage::new(GameMessageType::MetaOptions), ui);

        assert_eq!(disposition, GameMessageDisposition::KeepMessage);
        assert!(!translator.left_mouse_button_is_down);
        assert!(!translator.drag_selecting);
        assert!(!ui.is_selecting());
        });
}

/// Writer (`catalog_kind_of_flags`) and reader (`has_kindof` / `can_select`)
/// share UI-local constants — not C++ KindOf.h enumerator values
/// (`KINDOF_SELECTABLE` is 1, not `1 << 1`).
/// C++: `CanSelectDrawable` in SelectionXlat.cpp:104.
#[test]
fn catalog_kind_of_flags_uses_ui_local_constants() {
    crate::test_support::ensure_ambient_host();
    let _guard = test_state_lock();
    // Live KindOf.h: KINDOF_OBSTACLE=0, KINDOF_SELECTABLE=1, …
    // A live-mask mixup would pack Selectable as bit 1 (0x2), not 0x1.
    assert_eq!(KINDOF_SELECTABLE, 0x1);
    assert_ne!(KINDOF_SELECTABLE, 1 << 1);

    let names = [
        "Selectable".to_string(),
        "ForceAttackable".to_string(),
        "AlwaysSelectable".to_string(),
        "Structure".to_string(),
        "Infantry".to_string(),
        "Vehicle".to_string(),
        "Aircraft".to_string(),
    ];
    let packed = catalog_kind_of_flags(&names);
    assert_eq!(
        packed,
        KINDOF_SELECTABLE
            | KINDOF_FORCEATTACKABLE
            | KINDOF_ALWAYS_SELECTABLE
            | KINDOF_STRUCTURE
            | KINDOF_INFANTRY
            | KINDOF_VEHICLE
            | KINDOF_AIRCRAFT
    );

    let drawable = SelectableDrawable {
        id: 1,
        object_id: 100,
        position: Coord3D::default(),
        is_structure: false,
        is_garrisonable_building: false,
        is_crate: false,
        is_selectable: true,
        is_dead: true,
        is_hidden: false,
        is_local_controlled: true,
        kind_of_flags: catalog_kind_of_flags(&["AlwaysSelectable".into()]),
        status_bits: 0,
        template_name: String::new(),
        is_contained: false,
        is_off_map: false,
        is_car_bomb: false,
    };
    assert!(
        drawable.has_kindof(KINDOF_ALWAYS_SELECTABLE),
        "catalog writer and has_kindof reader must share KINDOF_ALWAYS_SELECTABLE"
    );
    assert!(
        with_receiving_ui(|ui| drawable.can_select(false, &mut |_, _, _| false, ui)),
        "dead + AlwaysSelectable must pass can_select (SelectionXlat.cpp:113-117)"
    );

    let force_only = SelectableDrawable {
        kind_of_flags: catalog_kind_of_flags(&["ForceAttackable".into()]),
        is_dead: false,
        ..drawable
    };
    assert!(
        !with_receiving_ui(|ui| force_only.can_select(false, &mut |_, _, _| false, ui)),
        "ForceAttackable without Selectable is not selectable (SelectionXlat.cpp:119-127)"
    );
    }
