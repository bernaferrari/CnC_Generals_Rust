use super::{
    DrawBank, push_button_color_entry_index, push_button_one_image_source,
    w3d_gadget_push_button_draw,
};
use super::{
    TextEntryImageTileKind, text_entry_clip_region, text_entry_cursor_window_x,
    text_entry_draws_visible_composition, text_entry_focus_matches, text_entry_image_tile_rects,
    text_entry_password_composition_is_masked, text_entry_start_y, text_entry_text_color_defined,
    text_entry_text_draw_x, text_entry_w3d_display_text, truncate_to_i32,
};
use super::{
    WIN_COLOR_UNDEFINED, static_text_draw_data, static_text_text_colors, static_text_text_position,
};
use super::{
    check_box_image_source, combo_box_title_adjustment, compute_tab_layout,
    HORIZONTAL_SLIDER_THUMB_WIDTH, horizontal_slider_box_counts,
    horizontal_slider_box_image_sources, horizontal_slider_image_draw_a_sources,
    horizontal_slider_image_draw_b_sources, horizontal_slider_split_pos,
    progress_bar_image_draw_a_bank, progress_bar_image_draw_a_sources, progress_bar_image_sources,
    progress_bar_image_width, progress_bar_solid_sources, progress_bar_solid_width,
    progress_percent, push_button_three_piece_tail_clip, radio_button_image_set_complete,
    radio_button_image_sources, radio_button_solid_box_source, solid_check_box_mark_color,
};
use super::{
    list_box_image_content_width, list_box_selected_image_rect, list_box_selected_images,
    list_box_solid_content_width, list_box_solid_frame_and_content_widths,
};
use crate::gui::gadgets::{
    Color, InputEvent, ListBox, ListBoxItemData, ProgressBar, PushButton, TabControl,
    TabControlData, TextAlignment, TextEntry, VerticalAlignment,
};
use crate::gui::game_window::{
    GameWindow, WindowInstanceData, WindowMessage, WindowState, WindowStatus, WindowWidget,
};
use crate::gui::window_manager::WindowManager;

#[test]
fn test_truncate_to_i32_matches_cpp_cast_behavior() {
    crate::test_support::ensure_ambient_host();
    assert_eq!(truncate_to_i32(76.8), 76);
    assert_eq!(truncate_to_i32(76.2), 76);
    assert_eq!(truncate_to_i32(-3.7), -3);
}

#[test]
fn test_text_entry_image_tiles_match_cpp_order_and_overlap() {
    crate::test_support::ensure_ambient_host();
    let tiles = text_entry_image_tile_rects(100, 50, 73, 20, 3, 4, 8, 9, 16, 5);

    assert_eq!(
        tiles,
        vec![
            (TextEntryImageTileKind::Center, 111, 54, 127, 74),
            (TextEntryImageTileKind::Center, 127, 54, 143, 74),
            (TextEntryImageTileKind::Center, 143, 54, 159, 74),
            (TextEntryImageTileKind::SmallCenter, 159, 54, 164, 74),
            (TextEntryImageTileKind::SmallCenter, 164, 54, 169, 74),
            (TextEntryImageTileKind::Left, 103, 54, 111, 74),
            (TextEntryImageTileKind::Right, 167, 54, 176, 74),
        ]
    );
}

#[test]
fn test_text_entry_image_tiles_preserve_cpp_small_center_gap_behavior() {
    crate::test_support::ensure_ambient_host();
    let tiles = text_entry_image_tile_rects(0, 0, 20, 10, 0, 0, 8, 8, 16, 5);

    assert_eq!(
        tiles,
        vec![
            (TextEntryImageTileKind::SmallCenter, 8, 0, 13, 10),
            (TextEntryImageTileKind::Left, 0, 0, 8, 10),
            (TextEntryImageTileKind::Right, 12, 0, 20, 10),
        ]
    );
}

#[test]
fn text_entry_text_draw_x_keeps_long_end_visible_like_cpp() {
    crate::test_support::ensure_ambient_host();
    assert_eq!(text_entry_text_draw_x(false, 10, 100, 40), 12);
    assert_eq!(text_entry_text_draw_x(false, 10, 100, 240), -138);
}

#[test]
fn text_entry_draw_from_start_uses_cpp_x_and_full_window_clip() {
    crate::test_support::ensure_ambient_host();
    assert_eq!(text_entry_text_draw_x(true, 10, 100, 240), 15);
    assert_eq!(
        text_entry_clip_region(true, 10, 20, 100, 14, 7, 9, 120, 22),
        super::region_from_corners(7, 9, 127, 31)
    );
    assert_eq!(
        text_entry_clip_region(false, 10, 20, 100, 14, 7, 9, 120, 22),
        super::region_from_corners(10, 20, 110, 34)
    );
}

#[test]
fn text_entry_one_line_y_and_cursor_position_match_cpp() {
    crate::test_support::ensure_ambient_host();
    assert_eq!(text_entry_start_y(50, 20, 12, true), 4);
    assert_eq!(text_entry_start_y(50, 20, 12, false), 55);
    assert_eq!(text_entry_cursor_window_x(138, 100), 40);
}

#[test]
fn text_entry_skips_undefined_text_color_like_cpp() {
    crate::test_support::ensure_ambient_host();
    assert!(text_entry_text_color_defined(0xFF102030));
    assert!(!text_entry_text_color_defined(WIN_COLOR_UNDEFINED));
}

#[test]
fn text_entry_password_ime_composition_is_masked_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut entry = TextEntry::new(1, 0, 0, 100, 30).as_password();
    entry.set_text("abc");
    entry.set_ime_composition("de", 1);

    assert_eq!(text_entry_w3d_display_text(&entry), "*****");
    assert!(text_entry_password_composition_is_masked(&entry));
    assert!(!text_entry_draws_visible_composition(&entry));
}

#[test]
fn text_entry_normal_ime_composition_stays_visible_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut entry = TextEntry::new(1, 0, 0, 100, 30);
    entry.set_text("abc");
    entry.set_ime_composition("de", 1);

    assert_eq!(text_entry_w3d_display_text(&entry), "abc");
    assert!(!text_entry_password_composition_is_masked(&entry));
    assert!(text_entry_draws_visible_composition(&entry));
}

#[test]
fn text_entry_caret_focus_matches_cpp_entry_or_combo_parent_rule() {
    crate::test_support::ensure_ambient_host();
    assert!(text_entry_focus_matches(10, None, Some(10)));
    assert!(text_entry_focus_matches(10, Some(20), Some(20)));
    assert!(!text_entry_focus_matches(10, Some(20), Some(30)));
    assert!(!text_entry_focus_matches(10, None, None));
}

#[test]
fn push_button_one_image_enabled_selected_uses_hilite_selected() {
    crate::test_support::ensure_ambient_host();
    assert_eq!(
        push_button_one_image_source(WindowStatus::ENABLED, WindowState::SELECTED, true,),
        (DrawBank::Hilite, 1)
    );
}

#[test]
fn push_button_one_image_overlay_uses_enabled_base() {
    crate::test_support::ensure_ambient_host();
    assert_eq!(
        push_button_one_image_source(
            WindowStatus::ENABLED | WindowStatus::USE_OVERLAY_STATES,
            WindowState::HILITED | WindowState::SELECTED,
            true,
        ),
        (DrawBank::Enabled, 0)
    );
}

#[test]
fn push_button_color_selected_uses_current_bank_selected_slot() {
    crate::test_support::ensure_ambient_host();
    assert_eq!(
        push_button_color_entry_index(WindowStatus::ENABLED, WindowState::SELECTED, true),
        (DrawBank::Enabled, 1)
    );
    assert_eq!(
        push_button_color_entry_index(
            WindowStatus::ENABLED,
            WindowState::HILITED | WindowState::SELECTED,
            true,
        ),
        (DrawBank::Hilite, 1)
    );
    assert_eq!(
        push_button_color_entry_index(WindowStatus::empty(), WindowState::SELECTED, false),
        (DrawBank::Disabled, 1)
    );
}

#[test]
fn push_button_solid_draw_keeps_color_slot_separate_from_image_draw() {
    crate::test_support::ensure_ambient_host();
    assert_eq!(
        push_button_color_entry_index(WindowStatus::ENABLED, WindowState::SELECTED, true),
        (DrawBank::Enabled, 1)
    );
    assert_eq!(
        push_button_one_image_source(WindowStatus::ENABLED, WindowState::SELECTED, true),
        (DrawBank::Hilite, 1)
    );
}

#[test]
fn w3d_push_button_draw_consumes_clock_request_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut window = GameWindow::new();
    window.set_status(WindowStatus::ENABLED);
    let mut button = PushButton::new(7, 0, 0, 100, 30);
    button.set_clock_progress(50, Color::GREEN);
    window.set_widget(WindowWidget::PushButton(button));

    w3d_gadget_push_button_draw(&window, window.instance_data(), &mut crate::gui::window_draw_context::WindowDrawContext::default());

    let Some(WindowWidget::PushButton(button)) = window.widget() else {
        panic!("push button widget missing");
    };
    assert_eq!(button.clock_request(), None);
    assert_eq!(button.consume_clock_request(), None);
}

#[test]
fn push_button_three_piece_tail_uses_full_tile_with_clip_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let (draw, clip) = push_button_three_piece_tail_clip(132, 137, 40, 64, 16).unwrap();

    assert_eq!(draw, (132, 40, 148, 64));
    assert_eq!(clip, super::region_from_corners(132, 40, 137, 64));
    assert_eq!(clip.width, 5);
}

#[test]
fn push_button_three_piece_tail_skips_exact_fit_like_cpp() {
    crate::test_support::ensure_ambient_host();
    assert_eq!(
        push_button_three_piece_tail_clip(144, 144, 40, 64, 16),
        None
    );
}

#[test]
fn list_box_draw_variants_share_rows_but_only_image_reserves_the_content_inset() {
    use super::{w3d_gadget_list_box_draw, w3d_gadget_list_box_image_draw};
    use crate::gui::game_window::WindowEventEffects;
    use crate::gui::window_draw_context::WindowDrawContext;

    crate::test_support::ensure_ambient_host();
    let mut window = GameWindow::new();
    let mut messages = Vec::new();
    window
        .set_size(120, 40, &mut WindowEventEffects::new(&mut messages))
        .unwrap();
    let mut listbox = ListBox::new(3, 0, 0, 120, 40);
    listbox.add_item("Alpha");
    window.set_widget(WindowWidget::ListBox(listbox));

    let draws = |window: &GameWindow| {
        let mut solid = WindowDrawContext::default();
        let mut image = WindowDrawContext::default();
        w3d_gadget_list_box_draw(window, window.instance_data(), &mut solid);
        w3d_gadget_list_box_image_draw(window, window.instance_data(), &mut image);
        (
            solid.shipped_ui_draw_commands,
            image.shipped_ui_draw_commands,
        )
    };
    // Both callbacks draw the fallback fill, border and one text row.
    assert_eq!(draws(&window), (3, 3));
    let Some(WindowWidget::ListBox(listbox)) = window.widget_mut() else {
        unreachable!();
    };
    listbox.set_content_top_inset(40);
    assert_eq!(draws(&window), (3, 2));
}

#[test]
fn list_box_selected_image_slots_require_all_cpp_images() {
    use crate::gui::game_window::{Image, WindowDrawData};
    let mut data: [WindowDrawData; 5] = std::array::from_fn(|slot| WindowDrawData {
        image: Some(Image {
            name: slot.to_string(),
            width: 5,
            height: 5,
        }),
        ..Default::default()
    });
    let images = list_box_selected_images(&data).unwrap();
    assert_eq!(
        images.map(|image| image.name.as_str()),
        ["1", "2", "3", "4"]
    );
    assert!(list_box_selected_images(&data[..4]).is_none());
    for slot in 1..=4 {
        let image = data[slot].image.take();
        assert!(list_box_selected_images(&data).is_none());
        data[slot].image = image;
    }
}

#[test]
fn list_box_cell_images_center_and_leave_room_for_the_left_border() {
    use super::list_box_cell_image_rect;
    let cell = super::region_from_corners(10, 20, 30, 36);
    // A zero dimension inherits the column width or row height.
    assert_eq!(
        list_box_cell_image_rect(&cell, 11, 0, 0, 0),
        (11, 21, 30, 37)
    );
    assert_eq!(
        list_box_cell_image_rect(&cell, 11, 0, 9, 10),
        (16, 24, 24, 34)
    );
    assert_eq!(
        list_box_cell_image_rect(&cell, 11, 1, 9, 10),
        (15, 24, 24, 34)
    );
    // Oversized art is anchored and left for the renderer to clip.
    assert_eq!(
        list_box_cell_image_rect(&cell, 11, 0, 32, 32),
        (11, 21, 42, 53)
    );
}

#[test]
fn list_box_selected_image_rect_matches_cpp_clip() {
    crate::test_support::ensure_ambient_host();
    let clip = super::region_from_corners(11, 17, 79, 60);
    assert_eq!(
        list_box_selected_image_rect(10, 14, 70, 9, &clip),
        Some((11, 17, 80, 24))
    );
    assert_eq!(
        list_box_selected_image_rect(10, 55, 70, 9, &clip),
        Some((11, 55, 80, 60))
    );
    assert_eq!(list_box_selected_image_rect(10, 60, 70, 9, &clip), None);
}

#[test]
fn list_box_scrollbar_width_adjustment_matches_cpp_draw_variants() {
    crate::test_support::ensure_ambient_host();
    assert_eq!(list_box_solid_content_width(100, Some((17, false))), 80);
    assert_eq!(list_box_solid_content_width(100, Some((17, true))), 100);
    assert_eq!(list_box_solid_content_width(100, None), 100);

    assert_eq!(list_box_image_content_width(100, Some(17)), 83);
    assert_eq!(list_box_image_content_width(100, None), 100);
}

#[test]
fn solid_list_box_keeps_full_frame_width_when_scrollbar_is_visible_like_cpp() {
    crate::test_support::ensure_ambient_host();
    assert_eq!(
        list_box_solid_frame_and_content_widths(100, Some((17, false))),
        (100, 80)
    );
    assert_eq!(
        list_box_solid_frame_and_content_widths(100, Some((17, true))),
        (100, 100)
    );
}

#[test]
fn horizontal_slider_default_image_sources_match_cpp() {
    crate::test_support::ensure_ambient_host();
    assert_eq!(horizontal_slider_box_image_sources(), (0, 1, 0));
}

#[test]
fn horizontal_slider_box_counts_match_cpp_centering() {
    crate::test_support::ensure_ambient_host();
    assert_eq!(horizontal_slider_box_counts(10, 52, 0.5), (4, 3, 2));
    assert_eq!(horizontal_slider_box_counts(10, 52, 0.0), (4, 0, 2));
}

#[test]
fn horizontal_slider_image_draw_b_sources_match_cpp() {
    crate::test_support::ensure_ambient_host();
    assert_eq!(horizontal_slider_image_draw_b_sources(), (0, 1, 0));
}

#[test]
fn horizontal_slider_image_draw_a_sources_match_cpp_enabled_path() {
    crate::test_support::ensure_ambient_host();
    assert_eq!(
        horizontal_slider_image_draw_a_sources(true),
        [
            (DrawBank::Hilite, 0),
            (DrawBank::Hilite, 1),
            (DrawBank::Hilite, 2),
            (DrawBank::Hilite, 3),
            (DrawBank::Enabled, 0),
            (DrawBank::Enabled, 1),
            (DrawBank::Enabled, 2),
            (DrawBank::Enabled, 3),
        ]
    );
}

#[test]
fn horizontal_slider_image_draw_a_sources_share_disabled_images() {
    crate::test_support::ensure_ambient_host();
    assert_eq!(
        horizontal_slider_image_draw_a_sources(false),
        [
            (DrawBank::Disabled, 0),
            (DrawBank::Disabled, 1),
            (DrawBank::Disabled, 2),
            (DrawBank::Disabled, 3),
            (DrawBank::Disabled, 0),
            (DrawBank::Disabled, 1),
            (DrawBank::Disabled, 2),
            (DrawBank::Disabled, 3),
        ]
    );
}

#[test]
fn horizontal_slider_track_split_uses_cpp_thumb_width_13() {
    // C++ Gadget.h:33 / W3DHorizontalSlider.cpp:314: thumb width is 13 (half = 6).
    assert_eq!(HORIZONTAL_SLIDER_THUMB_WIDTH, 13);
    assert_eq!(
        HORIZONTAL_SLIDER_THUMB_WIDTH,
        crate::gui::game_window::HORIZONTAL_SLIDER_THUMB_WIDTH
    );
    // At minVal, split is HORIZONTAL_SLIDER_THUMB_WIDTH / 2 = 6 (not 4 from width 8).
    assert_eq!(horizontal_slider_split_pos(2.5, 10, 10), 6);
    // Fractional numTicks multiplies in float before truncation, matching C++.
    assert_eq!(horizontal_slider_split_pos(2.5, 13, 10), 13);
}

#[test]
fn progress_bar_image_sources_match_cpp_slots() {
    crate::test_support::ensure_ambient_host();
    assert_eq!(progress_bar_image_sources(), (0, 1, 2, 5, 6));
}

#[test]
fn progress_bar_image_draw_a_sources_match_cpp_enabled_slots() {
    crate::test_support::ensure_ambient_host();
    assert_eq!(progress_bar_image_draw_a_sources(), (6, 5, 0, 1, 2));
    assert_eq!(
        progress_bar_image_draw_a_bank(),
        DrawBank::Enabled
    );
}

#[test]
fn progress_bar_solid_sources_match_cpp_color_slots() {
    crate::test_support::ensure_ambient_host();
    assert_eq!(progress_bar_solid_sources(), (0, 4));
}

#[test]
fn progress_bar_w3d_draw_uses_raw_user_data_without_clamping() {
    crate::test_support::ensure_ambient_host();
    assert_eq!(progress_bar_solid_width(100, 125), 125);
    assert_eq!(progress_bar_image_width(120, 125), 125);
    assert_eq!(progress_bar_solid_width(100, -25), -25);
    assert_eq!(progress_bar_image_width(120, -25), -25);
}

#[test]
fn progress_bar_w3d_progress_prefers_raw_user_data_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut window = GameWindow::new();
    let mut bar = ProgressBar::new(7, 0, 0, 100, 16);
    bar.set_percentage(50.0);
    window.set_widget(WindowWidget::ProgressBar(bar));
    window.set_user_data(125i32);

    assert_eq!(progress_percent(&window), 125);
}

#[test]
fn static_text_draw_data_ignores_hilite_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut window = GameWindow::new();
    window.enable(true).unwrap();
    let mut inst_data = WindowInstanceData::default();
    inst_data.state = WindowState::HILITED | WindowState::SELECTED;
    inst_data.enabled_draw_data[0].color = 0xFF112233;
    inst_data.disabled_draw_data[0].color = 0xFF445566;
    inst_data.hilite_draw_data[0].color = 0xFF778899;
    inst_data.enabled_text.color = 0xFFABCDEF;
    inst_data.disabled_text.color = 0xFF102030;
    inst_data.hilite_text.color = 0xFF506070;

    let (draw_data, text) = static_text_draw_data(&window, &inst_data);

    assert_eq!(draw_data[0].color, 0xFF112233);
    assert_eq!(text.color, 0xFFABCDEF);
}

#[test]
fn static_text_draw_data_uses_disabled_when_window_disabled() {
    crate::test_support::ensure_ambient_host();
    let window = GameWindow::new();
    let mut inst_data = WindowInstanceData::default();
    inst_data.enabled_draw_data[0].color = 0xFF112233;
    inst_data.disabled_draw_data[0].color = 0xFF445566;
    inst_data.enabled_text.color = 0xFFABCDEF;
    inst_data.disabled_text.color = 0xFF102030;

    let (draw_data, text) = static_text_draw_data(&window, &inst_data);

    assert_eq!(draw_data[0].color, 0xFF445566);
    assert_eq!(text.color, 0xFF102030);
}

#[test]
fn static_text_text_colors_skip_undefined_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut window = GameWindow::new();
    window.enable(true).unwrap();
    let mut inst_data = WindowInstanceData::default();
    inst_data.enabled_text.color = WIN_COLOR_UNDEFINED;
    inst_data.enabled_text.border_color = 0xFF102030;

    assert_eq!(static_text_text_colors(&window, &inst_data), None);
}

#[test]
fn static_text_position_ignores_right_and_bottom_like_cpp() {
    crate::test_support::ensure_ambient_host();
    assert_eq!(
        static_text_text_position(
            10,
            20,
            100,
            40,
            30,
            12,
            7,
            5,
            TextAlignment::Right,
            VerticalAlignment::Bottom,
        ),
        (17, 25)
    );
}

#[test]
fn static_text_position_centers_only_cpp_center_flags() {
    crate::test_support::ensure_ambient_host();
    assert_eq!(
        static_text_text_position(
            10,
            20,
            100,
            40,
            30,
            12,
            7,
            5,
            TextAlignment::Center,
            VerticalAlignment::Center,
        ),
        (45, 34)
    );
}

#[test]
fn check_box_image_source_uses_cpp_checked_slots() {
    crate::test_support::ensure_ambient_host();
    assert_eq!(
        check_box_image_source(WindowState::empty(), true),
        (DrawBank::Enabled, 1)
    );
    assert_eq!(
        check_box_image_source(WindowState::SELECTED, true),
        (DrawBank::Enabled, 2)
    );
    assert_eq!(
        check_box_image_source(WindowState::HILITED | WindowState::SELECTED, true),
        (DrawBank::Hilite, 2)
    );
    assert_eq!(
        check_box_image_source(WindowState::DISABLED | WindowState::SELECTED, true),
        (DrawBank::Disabled, 2)
    );
    assert_eq!(
        check_box_image_source(WindowState::SELECTED, false),
        (DrawBank::Disabled, 2)
    );
}

#[test]
fn solid_check_box_mark_draws_whenever_slot_color_is_defined_like_cpp() {
    crate::test_support::ensure_ambient_host();
    assert_eq!(solid_check_box_mark_color(0xFF123456), Some(0xFF123456));
    assert_eq!(solid_check_box_mark_color(WIN_COLOR_UNDEFINED), None);
}

#[test]
fn radio_button_image_sources_match_cpp_branch_order() {
    crate::test_support::ensure_ambient_host();
    assert_eq!(
        radio_button_image_sources(WindowState::SELECTED, true),
        (DrawBank::Hilite, [3, 4, 5])
    );
    assert_eq!(
        radio_button_image_sources(WindowState::SELECTED | WindowState::DISABLED, false),
        (DrawBank::Hilite, [3, 4, 5])
    );
    assert_eq!(
        radio_button_image_sources(WindowState::DISABLED, true),
        (DrawBank::Disabled, [0, 1, 2])
    );
    assert_eq!(
        radio_button_image_sources(WindowState::HILITED, true),
        (DrawBank::Hilite, [0, 1, 2])
    );
    assert_eq!(
        radio_button_image_sources(WindowState::empty(), true),
        (DrawBank::Enabled, [0, 1, 2])
    );
}

#[test]
fn radio_button_solid_box_source_uses_selected_slot_like_cpp() {
    crate::test_support::ensure_ambient_host();
    assert_eq!(
        radio_button_solid_box_source(WindowState::empty(), true),
        (DrawBank::Enabled, 1)
    );
    assert_eq!(
        radio_button_solid_box_source(WindowState::SELECTED, true),
        (DrawBank::Enabled, 2)
    );
    assert_eq!(
        radio_button_solid_box_source(WindowState::HILITED | WindowState::SELECTED, true),
        (DrawBank::Hilite, 2)
    );
    assert_eq!(
        radio_button_solid_box_source(WindowState::DISABLED | WindowState::SELECTED, true),
        (DrawBank::Disabled, 2)
    );
    assert_eq!(
        radio_button_solid_box_source(WindowState::SELECTED, false),
        (DrawBank::Disabled, 2)
    );
}

#[test]
fn radio_button_image_draw_requires_all_strip_images_like_cpp() {
    crate::test_support::ensure_ambient_host();
    assert!(radio_button_image_set_complete([true, true, true]));
    assert!(!radio_button_image_set_complete([false, true, true]));
    assert!(!radio_button_image_set_complete([true, false, true]));
    assert!(!radio_button_image_set_complete([true, true, false]));
}

#[test]
fn combo_box_title_adjustment_matches_cpp_draw_variants() {
    crate::test_support::ensure_ambient_host();
    assert_eq!(combo_box_title_adjustment(false, 14, false), None);
    assert_eq!(combo_box_title_adjustment(true, 14, false), Some((15, 15)));
    assert_eq!(combo_box_title_adjustment(true, 14, true), Some((14, 15)));
}

#[test]
fn text_entry_blink_phase_is_per_window_manager() {
    let a = crate::gui::window_manager::WindowManager::new();
    let b = crate::gui::window_manager::WindowManager::new();
    assert_eq!(a.next_text_entry_draw_count(), 0);
    assert_eq!(a.next_text_entry_draw_count(), 1);
    assert_eq!(b.next_text_entry_draw_count(), 0);
}
