//! Real layout-owned slider + selected WND callbacks; no fake Options event producer.
use super::*;
use crate::core::game_client::ClientInputAuthority;
use crate::gui::callbacks::OptionsCameraInputObservation;
use crate::gui::gadgets::HorizontalSlider;
use crate::gui::options_host_bridge::{HostOptionsRequest, TerrainLodEffect};
use game_engine::common::{
    ini::ini_game_data::CameraInputRules, user_preferences::UserPreferences,
};
fn options_wnd() -> (
    WindowManager,
    WindowLayout,
    Rc<RefCell<GameWindow>>,
    Rc<RefCell<GameWindow>>,
    Rc<RefCell<GameWindow>>,
    Rc<RefCell<GameWindow>>,
) {
    let mut manager = WindowManager::new();
    let key = |name: &str| NameKeyGenerator::name_to_key(name) as i32;
    let parent = manager
        .test_create_window_with_id(
            None,
            0,
            0,
            500,
            300,
            key("OptionsMenu.wnd:OptionsMenuParent"),
        )
        .unwrap();
    manager.bind_window_callbacks(
        &mut parent.borrow_mut(),
        &WindowDefinition {
            system_callback: "OptionsMenuSystem".into(),
            ..Default::default()
        },
    );
    let mut layout = WindowLayout::new("Menus/OptionsMenu.wnd".into());
    manager.bind_layout_callbacks(
        &mut layout,
        &crate::gui::window_script::WindowLayoutDefinition {
            init_callback: "OptionsMenuInit".into(),
            ..Default::default()
        },
    );
    layout.add_window(parent.clone());
    // WindowZH.big places the footer inside this forwarding panel.
    let footer = manager
        .test_create_window_with_id(Some(&parent), 0, 0, 500, 45,
            key("OptionsMenu.wnd:OptionsMenuParentOld"))
        .unwrap();
    manager.bind_window_callbacks(
        &mut footer.borrow_mut(),
        &WindowDefinition {
            system_callback: "PassMessagesToParentSystem".into(),
            ..Default::default()
        },
    );
    layout.add_window(footer.clone());
    let mut button = |name: &str, x| {
        let id = key(name);
        let window = manager
            .test_create_window_with_id(Some(&footer), x, 10, 50, 24, id)
            .unwrap();
        window
            .borrow_mut()
            .set_widget(WindowWidget::PushButton(PushButton::new(
                id as u32, 0, 0, 50, 24,
            )));
        manager.bind_window_callbacks(
            &mut window.borrow_mut(),
            &WindowDefinition {
                input_callback: "GadgetPushButtonInput".into(),
                ..Default::default()
            },
        );
        layout.add_window(window.clone());
        window
    };
    let accept = button("OptionsMenu.wnd:ButtonAccept", 10);
    let defaults = button("OptionsMenu.wnd:ButtonDefaults", 80);
    let back = button("OptionsMenu.wnd:ButtonBack", 150);
    let id = key("OptionsMenu.wnd:SliderScrollSpeed");
    let slider = manager
        .test_create_window_with_id(Some(&parent), 10, 100, 200, 20, id)
        .unwrap();
    slider
        .borrow_mut()
        .set_widget(WindowWidget::HorizontalSlider(
            HorizontalSlider::new(id as u32, 0, 0, 200, 20)
                .with_range(0, 100)
                .with_value(99),
        ));
    layout.add_window(slider.clone());
    (manager, layout, accept, defaults, back, slider)
}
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
#[test]
#[cfg(not(target_arch = "wasm32"))]
fn receiving_options_layout_apply_defaults_and_cancel_keep_equal_id_peer_isolated() {
    crate::test_support::ensure_ambient_host();
    const NAME: &str =
        "receiving_options_layout_apply_defaults_and_cancel_keep_equal_id_peer_isolated";
    const MARKER: &str = "GENERALS_RECEIVING_CAMERA_OPTIONS_CHILD";
    if std::env::var(MARKER).as_deref() != Ok(NAME) {
        let module = module_path!().split_once("::").unwrap().1;
        let name = format!("{module}::{NAME}");
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &name, "--test-threads=1", "--nocapture"])
            .env(MARKER, NAME)
            .output()
            .unwrap();
        assert!(
            String::from_utf8_lossy(&output.stdout).contains("running 1 test"),
            "child must execute exactly one real regression"
        );
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    let directory = tempfile::tempdir().unwrap();
    // Options first-open also exercises the legacy LOD recommendation writer.
    // Its existing user-data owner must stay inside this already isolated child;
    // changing cwd would also change unrelated optional asset discovery.
    let legacy_user_data = directory.path().join("legacy-lod-user-data");
    game_engine::common::ini::ini_game_data::ensure_global_data()
        .write()
        .set_path_user_data(legacy_user_data.to_str().unwrap().to_string());
    let path_a = directory.path().join("A.ini");
    let path_b = directory.path().join("B.ini");
    std::fs::write(&path_a, "MusicVolume = 71\n").unwrap();
    std::fs::write(&path_b, "ScrollFactor = 25\n").unwrap();
    let (mut prefs_a, mut prefs_b) = (UserPreferences::new(), UserPreferences::new());
    let _ = prefs_a.load(path_a.to_str().unwrap());
    let _ = prefs_b.load(path_b.to_str().unwrap());
    let (mut a, layout_a, accept_a, defaults_a, back_a, slider_a) = options_wnd();
    let (mut b, layout_b, _accept_b, _defaults_b, _back_b, slider_b) = options_wnd();
    assert_eq!(slider_a.borrow().get_id(), slider_b.borrow().get_id());
    let rules = CameraInputRules {
        keyboard_default_scroll_factor: 0.675,
        ..Default::default()
    };
    {
        let mut global = game_engine::common::global_data::write();
        global.keyboard_scroll_factor = 0.99;
        global.keyboard_default_scroll_factor = 0.01;
    }
    let observation = OptionsCameraInputObservation::observe(rules, &prefs_a);
    run_options_init(&mut a, &layout_a, &observation);
    assert_eq!(value(&slider_a), 67);
    assert_eq!(rules.keyboard_scroll_factor(&prefs_a), 0.675);
    let peer = OptionsCameraInputObservation::observe(rules, &prefs_b);
    run_options_init(&mut b, &layout_b, &peer);
    assert_eq!(value(&slider_b), 25);
    assert_eq!(value(&slider_a), 67);
    slider_a
        .borrow_mut()
        .horizontal_slider_mut()
        .unwrap()
        .set_value(80);
    click_options(&mut a, &accept_a, &mut prefs_a, rules);
    assert_eq!(prefs_a.get_int("ScrollFactor"), Some(80));
    assert_eq!(rules.keyboard_scroll_factor(&prefs_a), 0.8);
    assert_eq!(prefs_b.get_int("ScrollFactor"), Some(25));
    assert_eq!(value(&slider_b), 25);
    assert!(
        std::fs::read_to_string(&path_a)
            .unwrap()
            .contains("ScrollFactor = 80")
    );
    assert_eq!(
        std::fs::read_to_string(&path_b).unwrap(),
        "ScrollFactor = 25\n"
    );
    let new_default = CameraInputRules {
        keyboard_default_scroll_factor: 0.375,
        ..rules
    };
    let reopened = OptionsCameraInputObservation::observe(new_default, &prefs_a);
    run_options_init(&mut a, &layout_a, &reopened);
    click_options(&mut a, &defaults_a, &mut prefs_a, new_default);
    assert_eq!(value(&slider_a), 37);
    assert_eq!(prefs_a.get_int("ScrollFactor"), Some(80));
    assert_eq!(new_default.keyboard_scroll_factor(&prefs_a), 0.8);
    click_options(&mut a, &back_a, &mut prefs_a, new_default);
    assert_eq!(prefs_a.get_int("ScrollFactor"), Some(80));
    assert_eq!(value(&slider_b), 25);
    assert_eq!(
        game_engine::common::global_data::read().keyboard_scroll_factor,
        0.99,
        "owned Apply cannot replace another adapter's runtime scroll value"
    );
    let legacy_options = std::fs::read_to_string(legacy_user_data.join("Options.ini")).unwrap();
    assert!(
        legacy_options
            .lines()
            .any(|line| line.starts_with("IdealStaticGameLOD = ")),
        "actual first-open LOD persistence must be contained in the child temp directory"
    );
    assert!(
        legacy_options
            .lines()
            .any(|line| line.starts_with("StaticGameLOD = "))
    );
}

#[test]
fn actual_quit_and_no_save_options_buttons_select_borrowed_camera_admission() {
    crate::test_support::ensure_ambient_host();
    for prefix in ["QuitMenu.wnd", "QuitNoSave.wnd", "MainMenu.wnd"] {
        let shell = prefix == "MainMenu.wnd";
        let mut manager = WindowManager::new();
        let key = |name: &str| NameKeyGenerator::name_to_key(name) as i32;
        let parent = manager
            .test_create_window_with_id(None, 0, 0, 500, 300, key(&format!("{prefix}:Parent")))
            .unwrap();
        manager.bind_window_callbacks(
            &mut parent.borrow_mut(),
            &WindowDefinition {
                system_callback: if shell { "MainMenuSystem" } else { "QuitMenuSystem" }.into(),
                ..Default::default()
            },
        );
        let mut panel = parent.clone();
        if shell {
            for name in ["MapBorder2", "EarthMap2"] {
                panel = manager.test_create_window_with_id(
                    Some(&panel), 0, 0, 500, 300, key(&format!("{prefix}:{name}")),
                ).unwrap();
                manager.bind_window_callbacks(
                    &mut panel.borrow_mut(),
                    &WindowDefinition {
                        system_callback: "PassSelectedButtonsToParentSystem".into(),
                        ..Default::default()
                    },
                );
            }
        }
        let id = key(&format!("{prefix}:ButtonOptions"));
        let button = manager
            .test_create_window_with_id(Some(&panel), 0, 0, 50, 24, id)
            .unwrap();
        button
            .borrow_mut()
            .set_widget(WindowWidget::PushButton(PushButton::new(
                id as u32, 0, 0, 50, 24,
            )));
        manager.bind_window_callbacks(
            &mut button.borrow_mut(),
            &WindowDefinition {
                input_callback: "GadgetPushButtonInput".into(),
                ..Default::default()
            },
        );
        button.borrow_mut().set_cursor_position(5, 5).unwrap();
        let (_, down) = crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            button.borrow_mut().send_input_with_control_bar_notification(
                WindowMessage::LeftDown,
                0,
                0,
                true,
                false,
                false,
                effects,
                None,
            )
        });
        assert!(down.is_none());
        let (_, up) = crate::gui::game_window::WindowEventEffects::with_standalone(|effects| {
            button.borrow_mut().send_input_with_control_bar_notification(
                WindowMessage::LeftUp,
                0,
                0,
                true,
                false,
                false,
                effects,
                None,
            )
        });
        let up = up.expect("the Options button must reach its actual menu owner");
        if shell {
            assert!(matches!(up.action, SelectedOwnerAction::ShowOptions));
        } else {
            assert!(matches!(up.action, SelectedOwnerAction::ShowQuitOptions));
        }
        assert_eq!(up.control_id, id as WindowMsgData);
        assert!(Rc::ptr_eq(&up.owner, &parent));
    }
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn receiving_replay_checkbox_actual_wnd_commits_only_own_store_before_accept() {
    crate::test_support::ensure_ambient_host();
    const NAME: &str = "receiving_replay_checkbox_actual_wnd_commits_only_own_store_before_accept";
    const MARKER: &str = "GENERALS_RECEIVING_REPLAY_OPTIONS_CHILD";
    if std::env::var(MARKER).as_deref() != Ok(NAME) {
        let module = module_path!().split_once("::").unwrap().1;
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                &format!("{module}::{NAME}"),
                "--test-threads=1",
                "--nocapture",
            ])
            .env(MARKER, NAME)
            .output()
            .unwrap();
        assert!(String::from_utf8_lossy(&output.stdout).contains("running 1 test"));
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    let directory = tempfile::tempdir().unwrap();
    game_engine::common::ini::ini_game_data::ensure_global_data()
        .write()
        .set_path_user_data(
            directory
                .path()
                .join("legacy")
                .to_string_lossy()
                .into_owned(),
        );
    let path = directory.path().join("A.ini");
    std::fs::write(
        &path,
        "UseCameraInReplays = yes\nSaveCameraInReplays = yes\n",
    )
    .unwrap();
    let mut owner = UserPreferences::new();
    owner.load(path.to_str().unwrap());
    let mut peer = UserPreferences::new();
    peer.set_string("UseCameraInReplays", "yes".into());
    let (mut manager, mut layout, accept, defaults, back, _) = options_wnd();
    // Layout insertion order is not hierarchy: attach to the actual Options parent.
    let parent = accept.borrow().get_parent().unwrap().borrow().get_parent().unwrap();
    let id = NameKeyGenerator::name_to_key("OptionsMenu.wnd:CheckBoxUseCamera") as i32;
    let checkbox = manager
        .test_create_window_with_id(Some(&parent), 10, 180, 30, 30, id)
        .unwrap();
    checkbox
        .borrow_mut()
        .set_widget(WindowWidget::CheckBox(crate::gui::gadgets::CheckBox::new(
            id as u32, 0, 0, 24,
        )));
    manager.bind_window_callbacks(
        &mut checkbox.borrow_mut(),
        &WindowDefinition {
            input_callback: "GadgetCheckBoxInput".into(),
            ..Default::default()
        },
    );
    // Authored OptionsMenu.wnd uses CHECKBOX+MOUSETRACK; entering arms release.
    checkbox.borrow_mut().instance_data_mut().style |= GWS_CHECK_BOX | GWS_MOUSE_TRACK;
    layout.add_window(checkbox.clone());
    let rules = CameraInputRules::default();
    let observation = OptionsCameraInputObservation::observe(rules, &owner);
    run_options_init(&mut manager, &layout, &observation);
    assert!(checkbox.borrow_mut().check_box_mut().unwrap().is_checked());
    game_engine::common::global_data::write().use_camera_in_replay = true;
    // Toolkit controls can be far outside their original WND parent.
    // Neither a WND hover nor a pointer grab should survive activation.
    let name = "OptionsMenu.wnd:CheckBoxUseCamera";
    checkbox.borrow_mut().set_name(name);
    checkbox.borrow_mut().set_position(1200, 900).unwrap();
    // Modal hit testing can return the owner even outside its bounds.
    assert!(!manager
        .get_window_under_cursor(15, 185, false)
        .is_some_and(|hit| Rc::ptr_eq(&hit, &checkbox)));
    for expected in [false, true] {
        let _ = click_options_with_terrain_lod(
            &mut manager,
            &checkbox,
            &mut owner,
            rules,
            ClientInputAuthority::NativeHosted,
            None,
            Some(name),
        );
        assert_eq!(owner.use_camera_in_replays(), expected);
        assert!(peer.use_camera_in_replays());
        assert!(manager.get_grab_window().is_none());
        assert!(!checkbox.borrow_mut().check_box_mut().unwrap().is_mouse_inside());
    }
    checkbox.borrow_mut().set_position(10, 180).unwrap();
    click_options(&mut manager, &checkbox, &mut owner, rules);
    assert!(
        !owner.use_camera_in_replays(),
        "actual WND checkbox must commit before Accept"
    );
    assert!(peer.use_camera_in_replays());
    assert!(game_engine::common::global_data::read().use_camera_in_replay);
    let disk = std::fs::read(&path).unwrap();
    click_options(&mut manager, &defaults, &mut owner, rules);
    assert!(!owner.use_camera_in_replays());
    click_options(&mut manager, &back, &mut owner, rules);
    assert!(!owner.use_camera_in_replays());
    assert_eq!(std::fs::read(&path).unwrap(), disk);
    // Reuse the real kernel after Back destroys its layout, without pretending
    // a destroyed button is a fresh input: source shared-store Apply is covered
    // separately by Main's actual custom Apply test.
    let _ = accept;
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn actual_options_terrain_lod_callback_precedes_common_level_commit() {
    use crate::test_process::{TestProcess, run_bounded};
    use game_engine::common::game_lod::{
        SessionStaticLodResult, get_static_lod, set_static_lod_from_string_for_session,
    };
    use game_engine::common::ini::ini_game_data::ensure_global_data;
    use game_engine::common::ini::ini_game_lod::{StaticGameLODLevel, get_game_lod_manager};

    if let TestProcess::ParentVerified = run_bounded(
        module_path!(),
        "actual_options_terrain_lod_callback_precedes_common_level_commit",
    ) {
        return;
    }
    let scratch = tempfile::tempdir().unwrap();
    let legacy_user_data = scratch.path().join("legacy-lod-user-data");
    let global = ensure_global_data();
    {
        let mut global = global.write();
        global.enable_static_lod = true;
        global.set_path_user_data(legacy_user_data.to_str().unwrap().to_owned());
    }
    let path = scratch.path().join("Options.ini");
    std::fs::write(&path, "ScrollFactor = 60\n").unwrap();
    let mut preferences = UserPreferences::new();
    let _ = preferences.load(path.to_str().unwrap());
    let rules = CameraInputRules::default();
    let (mut manager, layout, accept, _, _, _) = options_wnd();
    let initial = OptionsCameraInputObservation::observe(rules, &preferences);
    run_options_init(&mut manager, &layout, &initial);
    let _ = set_static_lod_from_string_for_session("Low");
    assert_eq!(get_static_lod(), "Low");
    let preset = get_game_lod_manager().static_game_lod_info
        [StaticGameLODLevel::Medium.to_index().unwrap()]
    .clone();
    let compatibility = [12, 5, 137];
    {
        let mut global = global.write();
        [
            global.max_tank_track_edges,
            global.max_tank_track_opaque_edges,
            global.max_tank_track_fade_delay,
        ] = compatibility;
        global.max_particle_count = -101;
    }

    let mut calls = 0;
    let mut receive = |effect| {
        let TerrainLodEffect::StaticDetail(SessionStaticLodResult::Apply {
            level: StaticGameLODLevel::Medium,
            rules,
            use_trees,
        }) = effect
        else {
            panic!("Options without a detail combo selects its Medium preset, got {effect:?}");
        };
        assert_eq!(
            get_static_lod(),
            "Low",
            "the WND terrain effect must observe the old Common level"
        );
        assert_eq!(
            [
                rules.max_tank_track_edges,
                rules.max_tank_track_opaque_edges,
                rules.max_tank_track_fade_delay,
            ],
            [
                preset.max_tank_track_edges,
                preset.max_tank_track_opaque_edges,
                preset.max_tank_track_fade_delay,
            ],
        );
        let written = global.read();
        assert_eq!(use_trees, written.use_trees);
        assert_eq!(written.max_particle_count, preset.max_particle_count);
        assert_eq!(
            [
                written.max_tank_track_edges,
                written.max_tank_track_opaque_edges,
                written.max_tank_track_fade_delay,
            ],
            compatibility,
            "the native WND request leaves compatibility track limits alone"
        );
        calls += 1;
    };
    let requests = click_options_with_terrain_lod(
        &mut manager,
        &accept,
        &mut preferences,
        rules,
        ClientInputAuthority::NativeHosted,
        Some(&mut receive),
        None,
    );
    assert_eq!(calls, 1);
    assert_eq!(get_static_lod(), "Medium");
    assert!(requests.iter().all(|request| !matches!(
        request,
        HostOptionsRequest::TerrainTrackRules { .. }
            | HostOptionsRequest::StaticLodMarkerOnly { .. }
    )));
}

#[test]
#[cfg(not(target_arch = "wasm32"))]
fn actual_standalone_options_wnd_keeps_the_legacy_track_callback() {
    use crate::terrain::terrain_visual::{init_terrain_visual, with_terrain_visual_mut};
    use crate::test_process::{TestProcess, run_bounded};
    use game_engine::common::game_lod::{get_static_lod, set_static_lod_from_string};
    use game_engine::common::ini::ini_game_data::ensure_global_data;
    use game_engine::common::ini::ini_game_lod::{StaticGameLODLevel, get_game_lod_manager};

    if let TestProcess::ParentVerified = run_bounded(
        module_path!(),
        "actual_standalone_options_wnd_keeps_the_legacy_track_callback",
    ) {
        return;
    }
    let scratch = tempfile::tempdir().unwrap();
    let global = ensure_global_data();
    {
        let mut global = global.write();
        global.enable_static_lod = true;
        global.set_path_user_data(scratch.path().to_str().unwrap().to_owned());
    }
    let path = scratch.path().join("Options.ini");
    std::fs::write(&path, "ScrollFactor = 60\n").unwrap();
    let mut preferences = UserPreferences::new();
    assert!(preferences.load(path.to_str().unwrap()));
    let rules = CameraInputRules::default();
    let (mut manager, layout, accept, _, _, _) = options_wnd();
    let initial = OptionsCameraInputObservation::observe(rules, &preferences);
    run_options_init(&mut manager, &layout, &initial);
    set_static_lod_from_string("Low");
    init_terrain_visual().unwrap();
    let slot = with_terrain_visual_mut(|terrain| {
        let terrain = terrain.as_mut().unwrap();
        let slot = terrain
            .terrain_tracks_mut()
            .bind_track(2.0, 10.0, "legacytrack.tga")
            .unwrap();
        for x in [0.0, 20.0, 40.0] {
            terrain.add_track_edge(slot, x, 0.0, 123);
        }
        assert_eq!(
            terrain
                .terrain_tracks()
                .track(slot)
                .unwrap()
                .active_edge_count(),
            2
        );
        slot
    })
    .unwrap();

    let requests = click_options_with_terrain_lod(
        &mut manager,
        &accept,
        &mut preferences,
        rules,
        ClientInputAuthority::StandaloneCore,
        None,
        None,
    );
    assert!(requests.is_empty());
    assert_eq!(get_static_lod(), "Medium");
    let lod = get_game_lod_manager();
    let preset = &lod.static_game_lod_info[StaticGameLODLevel::Medium.to_index().unwrap()];
    let global = global.read();
    assert_eq!(global.max_tank_track_edges, preset.max_tank_track_edges);
    assert_eq!(
        global.max_tank_track_opaque_edges,
        preset.max_tank_track_opaque_edges
    );
    assert_eq!(
        global.max_tank_track_fade_delay,
        preset.max_tank_track_fade_delay
    );
    let count = with_terrain_visual_mut(|terrain| {
        terrain
            .as_ref()
            .unwrap()
            .terrain_tracks()
            .track(slot)
            .unwrap()
            .active_edge_count()
    });
    assert_eq!(
        count,
        Some(0),
        "standalone accept clears the actual compatibility track ring"
    );
}
