#![cfg(not(target_arch = "wasm32"))]

use game_client_rust::core::game_client::{ClientInputAuthority, GameClient};
use game_client_rust::display::view::View;
use game_client_rust::gui::callbacks::control_bar_callbacks::StandaloneControlBarViewport;
use game_client_rust::gui::callbacks::control_bar_observation::{
    ControlBarCallbackObservation, ControlBarPlayerObservation,
};
use game_client_rust::gui::control_bar::{
    CommandButtonMappedBorderType, ControlBar, HostControlBarInputProvenance,
    HostControlBarRequest, HostControlBarTarget, ReceivingShortcutSnapshot, SelectedContextFacts,
    SelectedUnitPortrait, take_host_control_bar_requests,
};
use game_client_rust::gui::gadgets::{ClockMode, Color, Gadget, GadgetState};
use game_client_rust::gui::game_window::{
    WindowEventEffects, WindowInputReturnCode, WindowMessage, WindowState, WindowStatus,
    WindowWidget,
};
use game_client_rust::gui::gui_callbacks::control_bar_popup_description::UpgradeTooltipSource;
use game_client_rust::gui::window_draw_context::WindowDrawContext;
use game_client_rust::gui::window_manager::{
    ControlBarInputContext, WindowManager, WindowMouseFacts,
    dispatch_os_mouse_to_window_manager_with_control_bar_for_owner,
};
use game_engine::common::{
    ini::{INI, INILoadType},
    rts::science::{ScienceNameFacts, ScienceStore},
    system::{
        big_file_system::BigFileSystem, build_assistant::CanMakeType,
        install_layout::find_file_case_insensitive, upgrade::UpgradeCenter,
    },
    thing::receiving_module_content::ReceivingActionDefinitions,
};
use gamelogic::system::engine_stores::{new_world_services, with_world_services};
use std::{io::Read, path::PathBuf, rc::Rc, sync::Arc, time::Duration};

fn retail_window_and_scheme(layout: &str) -> (tempfile::TempDir, PathBuf, PathBuf) {
    let root = PathBuf::from(std::env::var_os("GENERALS_ASSETS_DIR").expect("retail install"));
    let find_archive = |name| {
        find_file_case_insensitive(&root, name)
            .or_else(|| find_file_case_insensitive(&root.join("Data"), name))
            .unwrap_or_else(|| panic!("missing retail {name}"))
    };
    let mut archive = BigFileSystem::new();
    archive
        .open_archive_file(find_archive("WindowZH.big"))
        .unwrap();
    archive
        .open_archive_file(find_archive("INIZH.big"))
        .unwrap();
    let directory = tempfile::tempdir().unwrap();
    let mut extract = |entry: &str, filename| {
        let mut data = Vec::new();
        archive
            .open_file(entry, 1)
            .unwrap()
            .read_to_end(&mut data)
            .unwrap();
        let path = directory.path().join(filename);
        std::fs::write(&path, data).unwrap();
        path
    };
    let path = extract(&format!("Window/{layout}"), layout);
    let scheme = extract("Data/INI/ControlBarScheme.ini", "ControlBarScheme.ini");
    (directory, path, scheme)
}

#[test]
#[ignore = "requires the installed Zero Hour WindowZH.big and INIZH.big archives"]
fn unused_china_shortcut_slots_stay_hidden_at_both_resolutions() {
    const LAYOUT: &str = "GenPowersShortcutBarChina.wnd";
    let (_directory, path, _) = retail_window_and_scheme(LAYOUT);
    let world = new_world_services();
    with_world_services(&world, || {
        for (width, height) in [(640, 480), (1280, 960)] {
            let mut client = GameClient::new().unwrap();
            let mut bar = ControlBar::new();
            client.with_window_event_effects(None, |effects| {
                effects.with_manager(|manager, effects| {
                    manager.set_screen_size(width, height);
                    manager
                        .load_window(path.to_str().unwrap(), effects)
                        .unwrap();
                    bar.apply_receiving_shortcuts(
                        ReceivingShortcutSnapshot {
                            layout: LAYOUT.into(),
                            button_count: 10,
                            player_active: true,
                            ..Default::default()
                        },
                        manager,
                        effects,
                    );
                    let tray = manager
                        .find_window_by_name(&format!("{LAYOUT}:GenPowersShortcutBarParent"))
                        .unwrap();
                    manager.hide_window(&tray, false).unwrap();
                    for slot in 1..=11 {
                        for role in ["ButtonParent", "ButtonCommand"] {
                            let name = format!("{LAYOUT}:{role}{slot}");
                            let window = manager.find_window_by_name(&name).unwrap();
                            assert!(window.borrow().is_hidden(), "{name} at {width}×{height}");
                        }
                    }
                });
            });
        }
    });
}

#[test]
#[ignore = "requires the installed Zero Hour WindowZH.big and INIZH.big archives"]
fn production_queue_binds_frame_cameos_and_uses_retail_progress_clock() {
    let (_directory, path, scheme) = retail_window_and_scheme("ControlBar.wnd");
    let world = new_world_services();
    with_world_services(&world, || {
        INI::new().load(&scheme, INILoadType::Overwrite).unwrap();
        game_client_rust::display::image::get_mapped_image_collection()
            .write()
            .add_image(game_client_rust::display::image::Image::with_name(
                "SCBigButton",
            ));
        let mut bar = ControlBar::new();
        let mut client = GameClient::new().unwrap();
        client.with_window_event_effects(None, |effects| {
            effects.with_manager(|manager, effects| {
                manager.set_screen_size(800, 600);
                manager
                    .load_window(path.to_str().unwrap(), effects)
                    .unwrap();
                let mut view = View::new();
                let mut viewport = StandaloneControlBarViewport::new(manager, &mut view);
                let parent = manager.find_window_by_name("ControlBar.wnd:ControlBarParent");
                bar.set_control_bar_scheme_by_player_side_owned(
                    "America",
                    &mut viewport,
                    false,
                    false,
                    parent,
                    manager,
                    effects,
                );
                let bar = &mut bar;
                const UPGRADE: &str = "Upgrade_TestQueue";
                const ART: &str = "TestQueueCameo";
                const PORTRAIT: &str = "TestFactoryPortrait";
                game_client_rust::display::image::get_mapped_image_collection()
                    .write()
                    .add_image(game_client_rust::display::image::Image::with_name(ART));
                let mut upgrades = UpgradeCenter::new();
                let mut ini = INI::new();
                ini.with_inline_source(
                    &format!("Upgrade {UPGRADE}\n ButtonImage = {ART}\nEnd\n"),
                    |ini| {
                        ini.read_line()?;
                        upgrades.parse_upgrade_definition(ini)
                    },
                )
                .unwrap();
                let mut actions = ReceivingActionDefinitions::default();
                actions
                    .apply_source_with_load_type(
                        "CommandSet TestFactoryCommands\nEnd\n",
                        &ScienceNameFacts::from_store(&ScienceStore::new_owned()),
                        INILoadType::Overwrite,
                    )
                    .unwrap();
                bar.set_receiving_upgrade_definitions(&upgrades, Some(Arc::new(actions)));
                use game_engine::common::ini::ini_mapped_image::{
                    Image, ImageCollection, OwnedMappedImages,
                };
                let mut source_images = ImageCollection::new();
                let mut source_image = Image::new();
                source_image.set_name(ART.into());
                source_images.add_image(source_image);
                let mut source_portrait = Image::new();
                source_portrait.set_name(PORTRAIT.into());
                source_images.add_image(source_portrait);
                bar.set_receiving_cameo_images(&OwnedMappedImages::from_collection(&source_images));
                bar.sync_upgrade_cameos_from_presentation(
                    &[UPGRADE.into()],
                    &[UPGRADE.into()],
                    None,
                    false,
                    0.0,
                    0.0,
                );
                bar.apply_presentation_selected_context(SelectedContextFacts {
                    controllable: true,
                    ..Default::default()
                });
                bar.admit_presentation_selection(0, vec![1]);
                bar.sync_command_set_from_presentation(Some("TestFactoryCommands"));

                let fill_queue = |bar: &mut ControlBar,
                                  manager: &mut WindowManager,
                                  effects: &mut WindowEventEffects<'_>,
                                  progress: Option<f32>| {
                    let queue = [(UPGRADE.to_string(), progress.unwrap_or(0.0_f32), true)];
                    bar.sync_selection_display_from_presentation(
                        Some("TestFactory"),
                        100.0,
                        100.0,
                        1,
                        None,
                        progress,
                        Some(UPGRADE),
                        &queue,
                        false,
                    );
                    bar.update_owned(Duration::from_millis(33), manager, effects)
                        .unwrap();
                };
                fill_queue(bar, manager, effects, Some(0.25));

                let parent = manager
                    .find_window_by_name("ControlBar.wnd:ProductionQueueWindow")
                    .unwrap();
                let first = manager
                    .find_window_by_name("ControlBar.wnd:ButtonQueue01")
                    .unwrap();
                let second = manager
                    .find_window_by_name("ControlBar.wnd:ButtonQueue02")
                    .unwrap();
                let upgrade = manager
                    .find_window_by_name("ControlBar.wnd:UnitUpgrade1")
                    .unwrap();
                let portrait_panel = manager
                    .find_window_by_name("ControlBar.wnd:WinUnitSelected")
                    .unwrap();
                let cameo = manager
                    .find_window_by_name("ControlBar.wnd:CameoWindow")
                    .unwrap();
                let background = manager
                    .find_window_by_name("ControlBar.wnd:RightHUD")
                    .unwrap();
                let selected_portrait = |name| {
                    Some(SelectedUnitPortrait {
                        image: Some(name),
                        veterancy: None,
                    })
                };
                bar.apply_selected_portrait_to_windows(selected_portrait(PORTRAIT), manager);
                assert!(portrait_panel.borrow().is_hidden());
                assert!(
                    background
                        .borrow()
                        .get_status()
                        .contains(WindowStatus::IMAGE)
                );
                assert!(!parent.borrow().is_hidden());
                assert!(
                    upgrade.borrow().is_hidden(),
                    "selection upgrade art must not cover a production slot"
                );
                let clock = || {
                    let window = first.borrow();
                    let Some(WindowWidget::PushButton(button)) = window.widget() else {
                        panic!("queue slot is a PushButton");
                    };
                    button.clock_request()
                };
                assert!(
                    first.borrow().is_enabled(),
                    "the active queue entry must appear as a clickable cameo"
                );
                assert_eq!(
                    first
                        .borrow()
                        .get_enabled_draw_data(0)
                        .unwrap()
                        .image
                        .unwrap()
                        .name,
                    ART
                );
                assert!(
                    first
                        .borrow()
                        .get_status()
                        .contains(WindowStatus::USE_OVERLAY_STATES)
                );
                assert_eq!(
                    clock(),
                    Some((ClockMode::Inverse, 25, Color::rgba(0, 0, 0, 160)))
                );
                assert!(!second.borrow().is_enabled());
                assert_eq!(
                    second
                        .borrow()
                        .get_disabled_draw_data(0)
                        .unwrap()
                        .image
                        .unwrap()
                        .name,
                    "SCBigButton"
                );
                assert!(
                    !second
                        .borrow()
                        .get_status()
                        .contains(WindowStatus::USE_OVERLAY_STATES)
                );

                let (x, y) = first.borrow().get_screen_position();
                let (width, height) = first.borrow().get_size();
                let (x, y) = (x + width / 2, y + height / 2);
                let packed = (((y as u32) << 16) | ((x as u32) & 0xFFFF)) as usize;
                manager.process_mouse_event(WindowMessage::MousePos, x, y, packed, effects);
                assert!(
                    first
                        .borrow()
                        .instance_data()
                        .state
                        .contains(WindowState::HILITED)
                );
                fill_queue(bar, manager, effects, None);
                assert!(
                    first
                        .borrow()
                        .instance_data()
                        .state
                        .contains(WindowState::HILITED)
                );
                assert_eq!(
                    clock(),
                    None,
                    "the next frame can withdraw an unpainted clock"
                );

                bar.sync_selection_display_from_presentation(
                    Some("TestFactory"),
                    100.0,
                    100.0,
                    1,
                    None,
                    None,
                    None,
                    &[],
                    false,
                );
                bar.update_owned(Duration::from_millis(33), manager, effects)
                    .unwrap();
                assert!(parent.borrow().is_hidden());
                bar.apply_selected_portrait_to_windows(selected_portrait(PORTRAIT), manager);
                assert!(
                    !portrait_panel.borrow().is_hidden(),
                    "selected portrait returns when the queue empties"
                );
                assert!(
                    !background
                        .borrow()
                        .get_status()
                        .contains(WindowStatus::IMAGE)
                );
                assert_eq!(
                    cameo
                        .borrow()
                        .get_enabled_draw_data(0)
                        .and_then(|slot| slot.image)
                        .map(|image| image.name)
                        .as_deref(),
                    Some(PORTRAIT),
                );
                let mut draw = WindowDrawContext {
                    manager: Some(manager),
                    ..Default::default()
                };
                let mut render_images = game_client_rust::display::image::ImageCollection::new();
                render_images
                    .add_image(game_client_rust::display::image::Image::with_name(PORTRAIT));
                draw.set_receiving_images(&mut render_images);
                cameo.borrow().draw(&mut draw);
                assert_eq!(
                    draw.win_draw_image_commands, 1,
                    "stock CameoWindow draws the selected portrait"
                );
                assert!(
                    !upgrade.borrow().is_hidden(),
                    "empty queue restores the selection upgrade strip"
                );
                assert_eq!(
                    upgrade
                        .borrow()
                        .get_enabled_draw_data(0)
                        .and_then(|data| data.image)
                        .map(|image| image.name)
                        .as_deref(),
                    Some(ART),
                );
                assert!(!first.borrow().is_enabled());
                assert!(
                    !first
                        .borrow()
                        .get_status()
                        .contains(WindowStatus::USE_OVERLAY_STATES)
                );
                bar.apply_selected_portrait_to_windows(
                    selected_portrait("UnknownTestPortrait"),
                    manager,
                );
                assert!(!portrait_panel.borrow().is_hidden());
                assert!(
                    cameo
                        .borrow()
                        .get_enabled_draw_data(0)
                        .unwrap()
                        .image
                        .is_none(),
                    "an eligible selection with absent art must clear the previous image"
                );
                bar.apply_selected_portrait_to_windows(None, manager);
                assert!(portrait_panel.borrow().is_hidden());
                assert!(
                    background
                        .borrow()
                        .get_status()
                        .contains(WindowStatus::IMAGE)
                );

                fill_queue(bar, manager, effects, Some(0.5));
                assert!(!parent.borrow().is_hidden());
                bar.sync_selection_display_from_presentation(
                    Some("TestConstruction"),
                    50.0,
                    100.0,
                    1,
                    None,
                    None,
                    None,
                    &[],
                    false,
                );
                bar.sync_structure_context_from_presentation(0, 0, true, 0.5);
                bar.admit_presentation_selection(0, vec![2]);
                bar.update_owned(Duration::from_millis(33), manager, effects)
                    .unwrap();
                assert!(
                    parent.borrow().is_hidden(),
                    "switching from a producing factory to construction clears the old queue"
                );
            });
        });
    });
}
