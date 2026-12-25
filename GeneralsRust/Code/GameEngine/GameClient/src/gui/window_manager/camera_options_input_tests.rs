//! Real layout-owned slider + selected WND callbacks; no fake Options event producer.
use super::*;
use crate::core::game_client::ClientInputAuthority;
use crate::gui::callbacks::OptionsCameraInputObservation;
use crate::gui::gadgets::HorizontalSlider;
use crate::gui::options_host_bridge::{HostOptionsRequest, TerrainLodEffect};
use game_engine::common::{
    ini::ini_game_data::CameraInputRules, user_preferences::UserPreferences,
};
fn click_options(
    manager: &mut WindowManager,
    button: &Rc<RefCell<GameWindow>>,
    prefs: &mut UserPreferences,
    rules: CameraInputRules,
) {
    let _ = click_options_with_terrain_lod(
        manager,
        button,
        prefs,
        rules,
        ClientInputAuthority::NativeHosted,
        None,
        None,
    );
}

fn click_options_with_terrain_lod(
    manager: &mut WindowManager,
    button: &Rc<RefCell<GameWindow>>,
    prefs: &mut UserPreferences,
    rules: CameraInputRules,
    authority: ClientInputAuthority,
    receive: Option<&mut dyn FnMut(TerrainLodEffect)>,
    projected_name: Option<&str>,
) -> Vec<HostOptionsRequest> {
    let (x, y) = button.borrow().get_screen_position();
    let (x, y) = (x + 5, y + 5);
    let data = (((y as u32) << 16) | ((x as u32) & 0xffff)) as WindowMsgData;
    let mut bar = ControlBar::new();
    let mut viewport = Viewport {
        width: 801,
        height: 603,
        view_height: 482,
        writes: Vec::new(),
    };
    let mut emitted_messages = Vec::new();
    // Accept/Defaults/Back complete through OptionsMenu + queued WND ops; park the
    // layout manager in a receiving owner and loan menus+ui for that boundary.
    let owner = crate::gui::window_manager::WindowManagerOwner::new();
    owner.with_manager(|owned| std::mem::swap(owned, manager));
    let mut menus = crate::gui::callbacks::menu_callbacks::MenuManager::new();
    let mut ui = crate::core::subsystems::InGameUISubsystem::default();
    let mut ime = crate::gui::ime_manager::ImeManager::new();
    let mut menu_host = crate::gui::campaign_launch_host_bridge::MenuHostMailbox::default();
    let mut script_display =
        crate::core::script_action_handler::ScriptDisplayReceiver::default();
    let mut main_menu = crate::gui::shell::main_menu::MainMenu::new();
    let mut camera_options = CameraOptionsInputContext::new(prefs, rules);
    if let Some(receive) = receive {
        camera_options = camera_options.with_terrain_lod(receive);
    }
    let mut context = ControlBarInputContext {
        control_bar_observation: None,
        diplomacy_world: None,
        menu_audio: None,
        input_provenance: crate::gui::control_bar::HostControlBarInputProvenance::InjectedOrUnknown,
        menus: Some(menus.receiving_menus(authority)),
        ime: Some(&mut ime),
        in_game_movies: None,
        script_display: Some(&mut script_display),
        window_videos: None,
        upgrade_tooltip:
            crate::gui::gui_callbacks::control_bar_popup_description::UpgradeTooltipSource::Standalone,
        replay_version: None,
        replay_menu: None,
        observer_roster: None,
        camera_options: Some(camera_options),
        control_bar: &mut bar,
        viewport: &mut viewport,
        replay: false,
        game_ending: false,
        tooltips_disabled: false,
        cursor_mouse: None,
        emitted_messages: Some(&mut emitted_messages),
        campaign_manager: None,
        window_manager_owner: Some(&owner),
        client_frame: None,
        logic_frame: None,
        ui: Some(&mut ui),
        menu_world: Some(crate::gui::campaign_launch_host_bridge::MenuWorldFacts::default()),
        menu_host: (authority == ClientInputAuthority::NativeHosted).then_some(&mut menu_host),
        main_menu: Some(&mut main_menu),
    };
    // Fresh MenuManager still needs Options IDs + ignore_selected cleared so
    // Accept/Defaults apply against the live WND tree (init ran on a prior loan).
    {
        let mut messages = Vec::new();
        let mut bind = crate::gui::game_window::WindowEventEffects::new(&mut messages);
        bind.menus = context.menus.as_mut().map(|menus| menus.reborrow());
        crate::gui::callbacks::menu_callbacks::simulate_options_menu_bind_controls(&mut bind);
    }
    if let Some(name) = projected_name {
        assert!(owner.activate_projected_menu_button(name, &mut context));
        assert!(owner.with_manager_ref(|wm| wm.get_grab_window().is_none()));
    } else {
        // Mouse entry highlights the checkbox before the button press grabs it.
        // C++ GadgetCheckBoxInput requires that highlight on LeftUp.
        owner.with_manager(|manager| {
            manager.process_mouse_event_with_control_bar(
                WindowMessage::MousePos, x, y, data, &mut context,
            );
        });
        for message in [WindowMessage::LeftDown, WindowMessage::LeftUp] {
            owner.with_manager(|manager| {
                assert_eq!(
                    manager.process_mouse_event_with_control_bar(message, x, y, data, &mut context),
                    WindowInputReturnCode::Used,
                    "{message:?} for control {} at ({x}, {y}), hidden={}, enabled={}",
                    button.borrow().get_id(),
                    button.borrow().is_hidden(),
                    button.borrow().is_enabled()
                );
                // Same completion boundary as the actual OS dispatch, after manager/widget loans end.
                context.complete_options_accept(manager);
            });
        }
    }
    {
        let mut messages = Vec::new();
        let mut drain = crate::gui::game_window::WindowEventEffects::new(&mut messages);
        drain.window_manager_owner = Some(&owner);
        owner.complete_event_callbacks(&mut drain);
    }
    drop(context);
    owner.with_manager(|owned| std::mem::swap(owned, manager));
    menu_host.options.take_requests()
}
fn value(slider: &Rc<RefCell<GameWindow>>) -> i32 {
    match slider.borrow().widget() {
        Some(WindowWidget::HorizontalSlider(slider)) => slider.value(),
        _ => panic!("real authored slider missing"),
    }
}

fn run_options_init(
    manager: &mut WindowManager,
    layout: &WindowLayout,
    observation: &OptionsCameraInputObservation,
) {
    // OptionsMenuInit only binds init_callback_with_effects; bare run_init is a
    // no-op. Init queues focus through the receiving owner, so temporarily park
    // the layout's WindowManager inside a WindowManagerOwner for the call.
    let owner = crate::gui::window_manager::WindowManagerOwner::new();
    owner.with_manager(|owned| std::mem::swap(owned, manager));
    let mut menus = crate::gui::callbacks::menu_callbacks::MenuManager::new();
    let mut messages = Vec::new();
    let mut ui = crate::core::subsystems::InGameUISubsystem::default();
    let mut effects = crate::gui::game_window::WindowEventEffects::new(&mut messages);
    effects.window_manager_owner = Some(&owner);
    effects.menus = Some(
        menus.receiving_menus(crate::core::game_client::ClientInputAuthority::NativeHosted),
    );
    effects.ui = Some(&mut ui);
    layout.run_init_with_effects(Some(observation as &dyn std::any::Any), &mut effects);
    owner.complete_event_callbacks(&mut effects);
    owner.with_manager(|owned| std::mem::swap(owned, manager));
}
