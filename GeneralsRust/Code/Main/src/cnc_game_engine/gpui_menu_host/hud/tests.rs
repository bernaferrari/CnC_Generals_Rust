use super::*;
use std::{cell::RefCell, rc::Rc};

#[test]
fn retained_artwork_defers_one_miss_until_the_next_decode_budget() {
    let mut art = HudArt::default();
    assert!(!art.take_decode("Dozer", None));
    assert!(!art.take_decode("Promotion", None));
    let request = art.pending_image.take().unwrap();
    assert_eq!(request, "Dozer");
    let mut available = true;
    assert!(art.take_decode(&request, Some(&mut available)));
    assert!(!art.take_decode("Promotion", Some(&mut available)));
    assert!(art.pending_image.is_none());
    assert!(!art.take_decode("Promotion", None));
    assert_eq!(art.pending_image.as_deref(), Some("Promotion"));
}

fn queue_slot() -> GameWindow {
    let mut win = GameWindow::new();
    win.set_name("ControlBar.wnd:ButtonQueue01");
    win.set_id(91);
    win.set_status(WindowStatus::ENABLED | WindowStatus::USE_OVERLAY_STATES);
    let mut command = CommandButton::default();
    command.button_image = "Dozer".into();
    win.set_user_data(command);
    win.set_widget(WindowWidget::PushButton(
        game_client::gui::gadgets::button::PushButton::new(91, 0, 0, 44, 33),
    ));
    win
}

fn sample_art(_: &str) -> Option<Artwork> {
    Some(gpui_image(image::DynamicImage::ImageRgba8(
        image::RgbaImage::from_pixel(1, 1, image::Rgba([1, 2, 3, 4])),
    )))
}

#[test]
fn shortcut_count_projects_with_clock_and_clears_without_consuming_the_request() {
    let mut win = queue_slot();
    win.set_name("ShortcutButton");
    win.set_status(WindowStatus::SHORTCUT_BUTTON | WindowStatus::FLASHING);
    win.instance_data_mut().text = "2".into();
    win.instance_data_mut().state = WindowState::HILITED;
    let Some(WindowWidget::PushButton(button)) = win.widget_mut() else {
        panic!()
    };
    button.set_inverse_clock(37, game_client::gui::gadgets::Color::rgba(0, 0, 0, 128));
    let mut hud = Hud::default();
    hud.visit(&win, &str::to_owned, &mut sample_art);
    assert_eq!(hud.delegated, [91]);
    assert!(hud.icons[0].caption.is_some());
    assert_eq!(hud.icons[0].clock.unwrap().percent, 37);
    assert!(hud.icons[0].flash.is_some() && hud.icons[0].interaction.is_some());
    let Some(WindowWidget::PushButton(button)) = win.widget() else {
        panic!()
    };
    assert_eq!(button.consume_clock_request().unwrap().1, 37);
    assert!(button.clock_request().is_none());

    win.instance_data_mut().text.clear();
    let mut hud = Hud::default();
    hud.visit(&win, &str::to_owned, &mut sample_art);
    assert_eq!(hud.delegated, [91]);
    assert!(hud.icons[0].clock.is_none());
    assert!(hud.icons[0].caption.is_none());
    assert!(hud.icons[0].flash.is_some() && hud.icons[0].interaction.is_some());
}

#[test]
fn disabled_label_button_uses_the_receiving_translation_or_keeps_the_callback() {
    let mut win = queue_slot();
    win.clear_status(WindowStatus::ENABLED);
    win.instance_data_mut().text_label = "GUI:Cancel".into();
    let mut hud = Hud::default();
    hud.visit(&win, &|_| "MISSING: GUI:Cancel".to_owned(), &mut sample_art);
    assert!(hud.delegated.is_empty() && hud.icons.is_empty());
    hud.visit(
        &win,
        &|key| {
            assert_eq!(key, "GUI:Cancel");
            "Annuler".to_owned()
        },
        &mut sample_art,
    );
    assert_eq!(hud.delegated, [91]);
    assert!(hud.icons[0].caption.is_some());
}

#[test]
fn interrupted_snapshot_preserves_queue_clock_until_delegated_draw() {
    let mut win = queue_slot();
    if let Some(WindowWidget::PushButton(button)) = win.widget_mut() {
        button.set_inverse_clock(37, game_client::gui::gadgets::Color::rgba(0, 0, 0, 128));
    }
    let mut hud = Hud::default();
    hud.visit(&win, &str::to_owned, &mut |_| None);
    assert!(hud.delegated.is_empty());
    let Some(WindowWidget::PushButton(button)) = win.widget() else {
        panic!()
    };
    assert_eq!(button.clock_request().unwrap().1, 37);
    hud.visit(&win, &str::to_owned, &mut sample_art);
    assert_eq!(hud.delegated, [91]);
    assert_eq!(hud.production.unwrap().1, 37);
    assert_eq!(hud.icons[0].clock.unwrap().color, 128);
    assert_eq!(button.clock_request().unwrap().1, 37);
    let mut next = Hud::default();
    next.visit(&win, &str::to_owned, &mut sample_art);
    assert_eq!(next.icons[0].clock.unwrap().percent, 37);
    assert_eq!(next.icons[0].id, 91);
}

#[test]
fn queue_and_power_shading_survive_repaints_until_the_next_client_sample() {
    for name in [
        "ControlBar.wnd:ButtonQueue01",
        "ControlBar.wnd:ButtonCommand12",
        "ShortcutButton",
    ] {
        let mut win = queue_slot();
        win.set_name(name);
        if name == "ShortcutButton" {
            win.set_status(WindowStatus::SHORTCUT_BUTTON);
        }
        for sample in [Some(0), Some(37), Some(99), None, Some(2)] {
            let Some(WindowWidget::PushButton(button)) = win.widget_mut() else {
                panic!()
            };
            button.set_control_bar_clock(sample, game_client::gui::gadgets::Color::RED);
            for _ in 0..4 {
                let mut hud = Hud::default();
                hud.visit(&win, &str::to_owned, &mut sample_art);
                assert_eq!(hud.icons[0].clock.map(|c| c.percent), sample);
                assert_eq!(
                    hud.production.map(|p| p.1),
                    sample.filter(|_| name.ends_with("Queue01"))
                );
                let Some(WindowWidget::PushButton(button)) = win.widget() else {
                    panic!()
                };
                assert_eq!(button.consume_clock_request().map(|clock| clock.1), sample);
            }
        }
    }
}

#[test]
fn cooldown_corners_follow_the_two_cpp_clock_cutoffs() {
    let edge = |mode, percent| {
        IconClock {
            mode,
            percent,
            color: 0,
        }
        .edge()
        .1
    };
    assert_eq!(edge(ClockMode::Normal, 12), (1., 0.));
    assert_eq!(edge(ClockMode::Inverse, 13), (1., 0.));
    assert_eq!(edge(ClockMode::Normal, 37), (1., 1.));
    assert_eq!(edge(ClockMode::Inverse, 38), (1., 1.));
    assert_eq!(edge(ClockMode::Normal, 62), (0., 1.));
    assert_eq!(edge(ClockMode::Inverse, 88), (0., 0.));
    assert_eq!(edge(ClockMode::Normal, 100), (0.5, 0.));
}

#[test]
fn disabled_overlay_art_respects_not_ready_and_always_color() {
    let mut win = queue_slot();
    win.clear_status(WindowStatus::ENABLED);
    for (flag, grayscale, dim) in [
        (WindowStatus::empty(), true, false),
        (WindowStatus::ALWAYS_COLOR, false, true),
        (WindowStatus::NOT_READY, false, false),
    ] {
        win.set_status(flag);
        let mut hud = Hud::default();
        hud.visit(&win, &str::to_owned, &mut sample_art);
        assert_eq!(hud.icons[0].grayscale, grayscale);
        assert_eq!(hud.icons[0].dim, dim);
        let alpha = image_opacity(1., hud.icons[0].grayscale);
        assert_eq!(alpha, if flag.is_empty() { 0.5 } else { 1. });
        win.clear_status(flag);
    }
}

#[test]
fn flashing_stacks_with_selected_image_but_see_thru_skips_art() {
    let mut win = queue_slot();
    let mut hud = Hud::default();
    win.set_status(WindowStatus::SEE_THRU);
    hud.visit(&win, &str::to_owned, &mut |_| {
        panic!("see-through draws no image")
    });
    win.clear_status(WindowStatus::SEE_THRU);
    win.set_status(WindowStatus::FLASHING);
    win.instance_data_mut().state = WindowState::HILITED | WindowState::SELECTED;
    let push = sample_art("").unwrap();
    hud.visit(&win, &str::to_owned, &mut |name| {
        if name == "Cameo_push" {
            Some(push.clone())
        } else {
            sample_art(name)
        }
    });
    assert!(Arc::ptr_eq(hud.icons[0].flash.as_ref().unwrap(), &push));
    assert!(Arc::ptr_eq(
        hud.icons[0].interaction.as_ref().unwrap(),
        &push
    ));
}

#[test]
fn authored_disabled_bank_uses_selected_image_without_grayscale() {
    let mut win = queue_slot();
    win.clear_status(WindowStatus::ENABLED | WindowStatus::USE_OVERLAY_STATES);
    win.instance_data_mut().state = WindowState::SELECTED;
    win.instance_data_mut().disabled_draw_data[1].image =
        Some(game_client::gui::game_window::Image {
            name: "SelectedDisabled".into(),
            width: 1,
            height: 1,
        });
    let mut hud = Hud::default();
    hud.visit(&win, &str::to_owned, &mut |name| {
        assert_eq!(name, "SelectedDisabled");
        sample_art(name)
    });
    assert!(!hud.icons[0].grayscale);
}

#[test]
fn queue_uses_live_art() {
    let mut win = queue_slot();
    let mut hud = Hud::default();
    win.instance_data_mut().enabled_draw_data[0].image =
        Some(game_client::gui::game_window::Image {
            name: "Updated".into(),
            width: 1,
            height: 1,
        });
    hud.visit(&win, &str::to_owned, &mut |name| {
        assert_eq!(name, "Updated");
        Some(gpui_image(image::DynamicImage::ImageRgba8(
            image::RgbaImage::from_pixel(1, 1, image::Rgba([1, 2, 3, 4])),
        )))
    });
    assert_eq!(hud.delegated, [91]);
    let button::Face::Cameo(image) = &hud.icons[0].face else {
        panic!()
    };
    assert_eq!(image.as_bytes(0).unwrap(), &[3, 2, 1, 4]);
}

#[test]
fn replay_labels_keep_team_assignments_and_localized_names() {
    assert_eq!(
        observer_parts("Player None", "Player", "None"),
        ("Player", "")
    );
    assert_eq!(
        observer_parts("Medium Army CPU", "Medium Army", "None"),
        ("Medium Army", "CPU")
    );
    assert_eq!(observer_parts("None 3", "None", "None"), ("None", "3"));
    assert_eq!(
        observer_parts("Équipe 2 – Lee", "Lee", "Aucune"),
        ("Équipe 2 – Lee", "")
    );
}

#[test]
fn popup_tracks_authored_slide_and_literal_ampersands() {
    let mut tip = Tip {
        x: -100,
        width: 100,
        ..Default::default()
    };
    assert_eq!(tip.left(0.5, 328.), -328.);
    tip.x = 20;
    assert_eq!(tip.left(0.5, 328.), 22.);
    let mut label = GameWindow::new();
    label.set_name("ControlBarPopupDescription.wnd:StaticTextName");
    label.instance_data_mut().text = "&Search && Destroy".into();
    tip.read(&label);
    assert_eq!(tip.name, "Search & Destroy");
}

#[test]
fn popup_delegates_only_visible_content_and_keeps_its_wnd_anchor() {
    let mut popup = GameWindow::new();
    popup.set_name("ControlBarPopupDescription.wnd:Parent");
    popup.set_id(32);
    let mut hud = Hud::default();
    hud.visit(&popup, &str::to_owned, &mut |_| None);
    assert!(hud.delegated.is_empty());
    for (name, text, hidden) in [
        ("StaticTextName", "Construction &Dozer", false),
        (
            "StaticTextDescription",
            "Builds and repairs structures",
            false,
        ),
        ("StaticTextCost", "Stale cost", true),
    ] {
        let mut child = GameWindow::new();
        child.set_name(&format!("ControlBarPopupDescription.wnd:{name}"));
        child.instance_data_mut().text = text.into();
        if hidden {
            child.set_status(WindowStatus::HIDDEN);
        }
        popup.children_mut().push(Rc::new(RefCell::new(child)));
    }
    hud.visit(&popup, &str::to_owned, &mut |_| None);
    assert_eq!(hud.delegated, [32]);
    let tip = hud.tip.unwrap();
    assert_eq!(tip.name, "Construction Dozer");
    assert_eq!(tip.body, "Builds and repairs structures");
    assert_eq!(tip.cost, "");
    assert_eq!(
        tip.bottom_edge,
        popup.get_screen_position().1 + popup.get_size().1
    );
}

#[test]
fn delivery_progress_tracks_widget_value_and_window_override() {
    let mut win = GameWindow::new();
    win.set_name("ControlBar.wnd:OCLTimerProgressBar");
    win.set_status(WindowStatus::ENABLED);
    win.set_id(93);
    game_client::gui::game_window::WindowEventEffects::with_standalone(|effects| {
        win.set_size(153, 12, effects).unwrap();
    });
    let mut bar = game_client::gui::gadgets::progressbar::ProgressBar::new(93, 0, 0, 153, 12);
    bar.set_progress(37.);
    win.set_widget(WindowWidget::ProgressBar(bar));
    win.instance_data_mut().enabled_draw_data[4].color = 0xff8a8c8c;
    let mut hud = Hud::default();
    hud.visit(&win, &str::to_owned, &mut |_| None);
    assert_eq!(hud.delegated, [93]);
    let progress = hud.delivery.unwrap();
    assert_eq!(progress.filled, 56);
    assert_eq!(progress.bar.0, 0x8a8c8cff);
    win.set_user_data(100i32);
    assert_eq!(DeliveryProgress::read(&win).unwrap().filled, 153);
    win.set_status(WindowStatus::IMAGE);
    assert!(DeliveryProgress::read(&win).is_none());
}

#[test]
fn construction_and_timer_follow_localized_wnd_text() {
    for name in [
        "ControlBar.wnd:UnderConstructionDesc",
        "ControlBar.wnd:OCLTimerStaticText",
    ] {
        let mut label = GameWindow::new();
        label.set_name(name);
        label.set_id(23);
        let mut hud = Hud::default();
        hud.visit(&label, &str::to_owned, &mut |_| None);
        assert!(hud.delegated.is_empty());
        label.instance_data_mut().text = "Construção 42%".into();
        hud.visit(&label, &str::to_owned, &mut |_| None);
        assert_eq!(hud.delegated, [23]);
        assert_eq!(hud.status[0].1, "Construção 42%");
    }
}

#[test]
fn briefing_moves_finished_orders_to_the_log_without_merging_distinct_tasks() {
    let entries = [
        "MISSION OBJECTIVE #1: \n First",
        "MISSION OBJECTIVE #2: \n Second",
        "MISSION OBJECTIVE #1 Accomplished",
        "MISSION OBJECTIVE #2: \n Accomplished",
        "MISSION OBJECTIVE #1: \n New order",
        "MISSION OBJECTIVE: \n Third",
        "MISSION OBJECTIVE: \n Fourth",
        "INCOMING TRANSMISSION: \n Report",
    ]
    .map(String::from);
    let (orders, reports) = MissionBriefing::sections(&entries);
    assert_eq!(orders, [6, 5, 4].map(|i| entries[i].as_str()));
    assert_eq!(reports, [7, 3, 2, 1, 0].map(|i| entries[i].as_str()));
    assert_eq!(MissionBriefing::sections(&entries[..4]).0.len(), 0);
}

#[test]
fn communicator_close_has_equal_insets_after_nonuniform_scaling() {
    let (width, footer) =
        communicator_frame(&Rect(8, 5, 950, 528), &Rect(800, 491, 146, 36), 0.75, 1.25);
    let bottom = (533. - 491. - 36.) * 1.25;
    assert_eq!(width - (800. + 146. - 8.) * 0.75, bottom);
    assert_eq!(footer - bottom - 36. * 1.25, bottom);
}

#[test]
fn hud_text_scales_in_logical_points_only_on_large_displays() {
    assert_eq!(hud_reading_scale(860., 600.), 1.);
    assert_eq!(hud_reading_scale(1280., 800.), 1.);
    assert!((1.3..1.4).contains(&hud_reading_scale(2560., 1440.)));
    assert_eq!(hud_reading_scale(3840., 2160.), 1.5);
}

#[test]
fn compact_roster_scales_with_occupied_rows_and_keeps_close_in_header() {
    for (w, h, scale) in [
        (1280., 800., 0.5),
        (800., 480., 1.),
        (1920., 1080., 1.5),
        (3840., 2160., 1.),
    ] {
        let mut previous = 0;
        for rows in 1..=8 {
            let (panel, close) = roster_geometry((8, 4), w, h, rows, scale, scale);
            assert!(panel.3 > previous);
            assert!(((panel.0 + panel.2) as f32 * scale) < w);
            assert!(((panel.1 + panel.3) as f32 * scale) < h);
            assert!((panel.2 - close.0 - close.2 - close.1).abs() <= 1);
            assert!(close.1 + close.3 < panel.3);
            previous = panel.3;
        }
    }
}

#[test]
fn roster_uses_visible_slot_order_and_keeps_live_controls_with_wnd() {
    fn child(parent: &mut GameWindow, name: &str, text: &str) -> Rc<RefCell<GameWindow>> {
        let mut win = GameWindow::new();
        win.set_name(&format!("Diplomacy.wnd:{name}"));
        win.set_status(WindowStatus::ENABLED);
        win.instance_data_mut().text = text.into();
        let node = Rc::new(RefCell::new(win));
        parent.children_mut().push(node.clone());
        node
    }
    let mut root = GameWindow::new();
    root.set_name("Diplomacy.wnd:Parent");
    let close = child(&mut root, "ButtonHide", "Exit");
    close.borrow_mut().set_position(501, 370).unwrap();
    let solo = child(&mut root, "SoloParent", "");
    let history = child(&mut solo.borrow_mut(), "ListboxSolo", "");
    let mut list = game_client::gui::gadgets::ListBox::new(1, 0, 0, 480, 60);
    list.add_item("Objective 1\nReach the base.\nProtect the convoy.");
    list.add_item("Reinforcements have arrived.");
    history.borrow_mut().set_widget(WindowWidget::ListBox(list));
    let briefing = MissionBriefing::read(&root).unwrap();
    assert!(MissionBriefing::is_order(&briefing.entries[0]));
    assert!(MissionBriefing::is_order("Ziel 2:\nBasis sichern"));
    assert!(!MissionBriefing::is_order(
        "U.S. Naval Base\nNorthern Europe"
    ));
    assert!(!MissionBriefing::is_order(&briefing.entries[1]));
    assert_eq!(briefing.entries[0].lines().count(), 3);
    assert_eq!(briefing.entries[1], "Reinforcements have arrived.");
    solo.borrow_mut().set_status(WindowStatus::HIDDEN);
    assert!(MissionBriefing::read(&root).is_none());
    let body = child(&mut root, "InGameParent", "");
    {
        let mut body = body.borrow_mut();
        child(&mut body, "StaticTextPlayer4", "MISSING: 'GUI:Monkey'");
        child(&mut body, "StaticTextPlayer2", "CPU");
        child(&mut body, "StaticTextPlayer1", "Stale")
            .borrow_mut()
            .set_status(WindowStatus::HIDDEN);
        child(&mut body, "StaticTextPlayer0", "Player")
            .borrow_mut()
            .set_enabled_text_colors(0xffabcdef, 0);
        child(&mut body, "StaticTextSideTitle", "Exército");
        child(&mut body, "StaticTextTeam2", "CPU");
    }
    let roster = MatchRoster::read(&root).unwrap();
    assert_eq!(roster.rows.len(), 2);
    assert_eq!(roster.rows[0].fields[0], "Player");
    assert_eq!(roster.rows[0].color, 0xabcdef);
    assert_eq!(roster.rows[1].fields[2], "CPU");
    assert_eq!(roster.headings[1], "Exército");
    assert_eq!((roster.close.0, roster.close.1), (501, 370));
    let mute = child(&mut body.borrow_mut(), "ButtonMute2", "");
    assert!(MatchRoster::read(&root).is_none());
    mute.borrow_mut().set_status(WindowStatus::HIDDEN);
    body.borrow_mut().set_status(WindowStatus::HIDDEN);
    assert!(MatchRoster::read(&root).is_none());
}

#[test]
fn hidden_parent_and_unbound_command_stay_out_of_overlay() {
    let mut root = GameWindow::new();
    let mut cash = GameWindow::new();
    cash.set_name("ControlBar.wnd:MoneyDisplay");
    cash.set_id(17);
    cash.instance_data_mut().text = "$ 9000".into();
    root.children_mut().push(Rc::new(RefCell::new(cash)));
    root.set_name("ControlBar.wnd:ButtonCommand01");
    root.set_status(WindowStatus::HIDDEN);
    let mut hud = Hud::default();
    hud.visit(&root, &str::to_owned, &mut |_| panic!("unexpected lookup"));
    assert!(hud.delegated.is_empty());
    root.clear_status(WindowStatus::HIDDEN);
    hud.visit(&root, &str::to_owned, &mut |_| panic!("unexpected lookup"));
    assert_eq!(hud.delegated, [17]);
    assert_eq!(hud.cash.unwrap().1, "$ 9000");
}
