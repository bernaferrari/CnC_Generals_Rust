use super::*;

fn click_first_row(listbox: &mut ListBox) -> Vec<GadgetMessage> {
    listbox.handle_input(&InputEvent::MouseUp {
        x: 1,
        y: 1,
        button: MouseButton::Left,
    })
}

fn value_changed_integer(messages: &[GadgetMessage]) -> Option<i32> {
    messages.iter().find_map(|message| {
        if let GadgetMessage::ValueChanged {
            value: GadgetValue::Integer(value),
            ..
        } = message
        {
            Some(*value)
        } else {
            None
        }
    })
}

fn custom_message<'a>(messages: &'a [GadgetMessage], expected: &str) -> Option<&'a str> {
    messages.iter().find_map(|message| {
        if let GadgetMessage::Custom { data, .. } = message {
            (data == expected).then_some(data.as_str())
        } else {
            None
        }
    })
}

#[test]
fn single_select_click_toggles_existing_selection_when_not_forced() {
    crate::test_support::ensure_ambient_host();
    let mut listbox = ListBox::new(7, 0, 0, 100, 40);
    listbox.add_item_with_id(42, "first");

    let first = click_first_row(&mut listbox);
    assert_eq!(listbox.selected_indices(), &[0]);
    assert_eq!(value_changed_integer(&first), Some(0));

    let second = click_first_row(&mut listbox);
    assert!(listbox.selected_indices().is_empty());
    assert_eq!(value_changed_integer(&second), Some(-1));
}

#[test]
fn content_top_inset_keeps_title_area_out_of_queries_but_input_selects_first_row_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut listbox = ListBox::new(7, 0, 0, 100, 60).with_item_height(10);
    listbox.add_item_with_id(42, "first");
    listbox.add_item_with_id(43, "second");
    listbox.set_content_top_inset(13);

    assert_eq!(listbox.entry_from_xy(1, 12), (-1, -1));
    assert_eq!(listbox.item_at_position(1, 12), None);
    assert_eq!(listbox.entry_from_xy(1, 13), (0, 0));
    assert_eq!(listbox.entry_from_xy(1, 23), (0, 0));
    assert_eq!(listbox.entry_from_xy(1, 24), (1, 0));

    let title_click = listbox.handle_input(&InputEvent::MouseUp {
        x: 1,
        y: 12,
        button: MouseButton::Left,
    });
    assert_eq!(value_changed_integer(&title_click), Some(0));
    assert_eq!(listbox.selected_indices(), &[0]);

    let content_click = listbox.handle_input(&InputEvent::MouseUp {
        x: 1,
        y: 13,
        button: MouseButton::Left,
    });
    assert_eq!(value_changed_integer(&content_click), Some(-1));
    assert!(listbox.selected_indices().is_empty());
}

#[test]
fn listbox_render_commands_cover_visible_rows_columns_selection_images_and_focus() {
    crate::test_support::ensure_ambient_host();
    let theme = GadgetTheme::default();
    let mut listbox = ListBox::new(7, 10, 20, 120, 50).with_item_height(10);
    listbox.set_content_top_inset(5);
    listbox.set_columns(2);
    listbox.set_column_width_percentages(vec![50, 50]);
    listbox.add_item_with_color("Alpha", Color::new(1, 2, 3, 4));
    listbox.add_item_with_id(43, "Bravo");
    assert!(listbox.set_item_column_data(
        1,
        0,
        ListBoxItemData::Image {
            name: "icon.dds".to_string(),
            width: 16,
            height: 8,
            text: None,
        },
    ));
    assert!(listbox.set_item_column_color(1, 0, Some(Color::new(9, 10, 11, 12))));
    assert!(listbox.set_item_column_data(1, 1, ListBoxItemData::Text("Bravo".to_string())));
    assert!(listbox.set_item_column_color(1, 1, Some(Color::new(5, 6, 7, 8))));
    listbox.set_selected_indices(&[1]);
    listbox.set_focus(true);

    let messages = listbox.handle_input(&InputEvent::MouseMove { x: 75, y: 36 });
    assert!(messages.is_empty());

    assert_eq!(
        listbox.render_commands(&theme),
        vec![
            ListBoxRenderCommand::Background {
                rect: Rect::new(10, 20, 120, 50),
                color: theme.normal_color,
                border_color: theme.border_color,
                border_width: theme.border_width,
            },
            ListBoxRenderCommand::TextCell {
                rect: Rect::new(10, 25, 60, 10),
                row: 0,
                column: 0,
                text: "Alpha".to_string(),
                color: Color::new(1, 2, 3, 4),
                selected: false,
                hovered: false,
                enabled: true,
            },
            ListBoxRenderCommand::Selection {
                rect: Rect::new(10, 36, 120, 10),
                row: 1,
                color: theme.pressed_color,
            },
            ListBoxRenderCommand::ImageCell {
                rect: Rect::new(10, 36, 60, 10),
                row: 1,
                column: 0,
                image_name: "icon.dds".to_string(),
                image_width: 16,
                image_height: 8,
                color: Color::new(9, 10, 11, 12),
                selected: true,
                hovered: true,
                enabled: true,
            },
            ListBoxRenderCommand::TextCell {
                rect: Rect::new(70, 36, 60, 10),
                row: 1,
                column: 1,
                text: "Bravo".to_string(),
                color: Color::new(5, 6, 7, 8),
                selected: true,
                hovered: true,
                enabled: true,
            },
            ListBoxRenderCommand::FocusOutline {
                rect: Rect::new(10, 20, 120, 50),
                color: theme.focused_color,
            },
        ]
    );
}

#[test]
fn listbox_render_commands_skip_hidden_and_use_disabled_background() {
    crate::test_support::ensure_ambient_host();
    let theme = GadgetTheme::default();
    let mut listbox = ListBox::new(7, 10, 20, 120, 50).with_item_height(10);
    listbox.add_item_with_id(42, "Alpha");

    listbox.set_enabled(false);
    assert!(matches!(
        listbox.render_commands(&theme).as_slice(),
        [ListBoxRenderCommand::Background { color, .. }, ..] if *color == theme.disabled_color
    ));

    listbox.set_visible(false);
    assert!(listbox.render_commands(&theme).is_empty());
}

#[test]
fn single_select_force_select_keeps_existing_selection_on_click() {
    crate::test_support::ensure_ambient_host();
    let mut listbox = ListBox::new(7, 0, 0, 100, 40);
    listbox.set_force_select(true);
    listbox.add_item_with_id(42, "first");

    let first = click_first_row(&mut listbox);
    assert_eq!(listbox.selected_indices(), &[0]);
    assert_eq!(value_changed_integer(&first), Some(0));

    let second = click_first_row(&mut listbox);
    assert_eq!(listbox.selected_indices(), &[0]);
    assert_eq!(value_changed_integer(&second), Some(0));
}

#[test]
fn single_select_char_key_selects_next_matching_initial_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut listbox = ListBox::new(7, 0, 0, 100, 40);
    listbox.add_item_with_id(10, "Alpha");
    listbox.add_item_with_id(20, "Bravo");
    listbox.add_item_with_id(30, "Beta");
    listbox.add_item_with_id(40, "Charlie");
    listbox.set_focus(true);
    listbox.select_index(1, KeyModifiers::none());

    let messages = listbox.handle_input(&InputEvent::KeyDown {
        key: KeyCode::Char('b'),
        modifiers: KeyModifiers::none(),
    });

    assert!(messages.is_empty());
    assert_eq!(listbox.selected_indices(), &[2]);

    listbox.handle_input(&InputEvent::KeyDown {
        key: KeyCode::Char('B'),
        modifiers: KeyModifiers::none(),
    });
    assert_eq!(listbox.selected_indices(), &[1]);
}

#[test]
fn multi_select_char_key_is_ignored_like_cpp_multi_listbox() {
    crate::test_support::ensure_ambient_host();
    let mut listbox =
        ListBox::new(7, 0, 0, 100, 40).with_selection_mode(SelectionMode::Multiple);
    listbox.add_item_with_id(10, "Alpha");
    listbox.add_item_with_id(20, "Bravo");
    listbox.set_focus(true);
    listbox.select_index(0, KeyModifiers::none());

    let messages = listbox.handle_input(&InputEvent::KeyDown {
        key: KeyCode::Char('b'),
        modifiers: KeyModifiers::none(),
    });

    assert!(messages.is_empty());
    assert_eq!(listbox.selected_indices(), &[0]);
}

#[test]
fn single_select_left_right_and_tab_keys_match_cpp_tab_navigation() {
    crate::test_support::ensure_ambient_host();
    let mut listbox = ListBox::new(7, 0, 0, 100, 40);
    listbox.set_focus(true);

    let right = listbox.handle_input(&InputEvent::KeyDown {
        key: KeyCode::Right,
        modifiers: KeyModifiers::none(),
    });
    assert_eq!(custom_message(&right, "tab_next"), Some("tab_next"));

    let tab = listbox.handle_input(&InputEvent::KeyDown {
        key: KeyCode::Tab,
        modifiers: KeyModifiers {
            shift: true,
            ctrl: false,
            alt: false,
        },
    });
    assert_eq!(custom_message(&tab, "tab_next"), Some("tab_next"));

    let left = listbox.handle_input(&InputEvent::KeyDown {
        key: KeyCode::Left,
        modifiers: KeyModifiers::none(),
    });
    assert_eq!(custom_message(&left, "tab_prev"), Some("tab_prev"));
}

#[test]
fn multi_select_keyboard_ignores_single_select_navigation_keys_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut listbox =
        ListBox::new(7, 0, 0, 100, 40).with_selection_mode(SelectionMode::Multiple);
    listbox.add_item_with_id(10, "Alpha");
    listbox.add_item_with_id(20, "Bravo");
    listbox.set_focus(true);
    listbox.set_selected_indices(&[0]);

    for key in [
        KeyCode::Up,
        KeyCode::Down,
        KeyCode::Left,
        KeyCode::Right,
        KeyCode::Home,
        KeyCode::End,
        KeyCode::PageUp,
        KeyCode::PageDown,
    ] {
        let messages = listbox.handle_input(&InputEvent::KeyDown {
            key,
            modifiers: KeyModifiers::none(),
        });
        assert!(messages.is_empty(), "key {key:?} should be ignored");
        assert_eq!(listbox.selected_indices(), &[0]);
    }

    let tab = listbox.handle_input(&InputEvent::KeyDown {
        key: KeyCode::Tab,
        modifiers: KeyModifiers::none(),
    });
    assert_eq!(custom_message(&tab, "tab_next"), Some("tab_next"));
}

#[test]
fn multi_select_mouse_click_toggles_row_without_ctrl_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut listbox =
        ListBox::new(7, 0, 0, 100, 60).with_selection_mode(SelectionMode::Multiple);
    listbox.add_item_with_id(10, "Alpha");
    listbox.add_item_with_id(20, "Bravo");
    listbox.add_item_with_id(30, "Charlie");
    listbox.set_selected_indices(&[0, 2]);

    let remove_first = listbox.handle_input(&InputEvent::MouseUp {
        x: 1,
        y: 1,
        button: MouseButton::Left,
    });
    assert_eq!(value_changed_integer(&remove_first), Some(0));
    assert_eq!(listbox.selected_indices(), &[2]);

    let add_second = listbox.handle_input(&InputEvent::MouseUp {
        x: 1,
        y: 19,
        button: MouseButton::Left,
    });
    assert_eq!(value_changed_integer(&add_second), Some(1));
    assert_eq!(listbox.selected_indices(), &[2, 1]);
}

#[test]
fn audio_feedback_click_asks_the_window_layer_for_one_combo_click() {
    crate::test_support::ensure_ambient_host();
    let mut silent = ListBox::new(7, 0, 0, 100, 40);
    silent.handle_input(&InputEvent::MouseDown {
        x: 1,
        y: 1,
        button: MouseButton::Left,
    });
    assert_eq!(silent.take_gui_sound(), None, "no AudioFeedback, no sound");

    let mut listbox = ListBox::new(7, 0, 0, 100, 40);
    listbox.set_audio_feedback(true);
    listbox.handle_input(&InputEvent::MouseDown {
        x: 1,
        y: 1,
        button: MouseButton::Left,
    });
    assert_eq!(
        listbox.take_gui_sound(),
        Some("GUIComboBoxClick"),
        "GadgetListBox.cpp plays GUIComboBoxClick for its client's engine"
    );
    assert_eq!(listbox.take_gui_sound(), None, "played once");
}

#[test]
fn right_mouse_down_is_handled_like_cpp_listbox() {
    crate::test_support::ensure_ambient_host();
    let mut listbox = ListBox::new(7, 0, 0, 100, 40);
    let messages = listbox.handle_input(&InputEvent::MouseDown {
        x: 1,
        y: 1,
        button: MouseButton::Right,
    });

    assert!(matches!(
        messages.as_slice(),
        [GadgetMessage::Custom { data, .. }] if data == "input_handled"
    ));
}

#[test]
fn id_and_data_add_paths_apply_cpp_add_entry_buffer_rules() {
    crate::test_support::ensure_ambient_host();
    let mut listbox = ListBox::new(7, 0, 0, 100, 40);
    listbox.set_max_length(2);
    listbox.set_auto_purge(true);
    listbox.set_force_select(true);

    listbox.add_item_with_id(10, "Alpha");
    listbox.add_item_with_data(20, "Bravo", Some(ListBoxItemData::Integer(2)));
    listbox.add_item_with_id(30, "Charlie");

    assert_eq!(
        listbox
            .items()
            .iter()
            .map(|item| item.id)
            .collect::<Vec<_>>(),
        vec![20, 30]
    );
    assert_eq!(listbox.selected_indices(), &[0]);
    assert!(matches!(
        listbox.get_item_data(0),
        Some(ListBoxItemData::Integer(2))
    ));
}

#[test]
fn empty_text_entries_are_normalized_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut listbox = ListBox::new(7, 0, 0, 100, 40);

    listbox.add_item("");
    listbox.add_item_with_id(2, "");

    assert_eq!(listbox.items()[0].text, " ");
    assert_eq!(listbox.items()[1].text, " ");
}

#[test]
fn single_select_scroll_buffer_preserves_shifted_first_row_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut listbox = ListBox::new(7, 0, 0, 100, 40);
    listbox.add_item_with_id(10, "Alpha");
    listbox.add_item_with_id(20, "Bravo");
    listbox.add_item_with_id(30, "Charlie");
    listbox.select_index(0, KeyModifiers::none());

    assert!(listbox.scroll_buffer(1));

    assert_eq!(
        listbox
            .items()
            .iter()
            .map(|item| item.id)
            .collect::<Vec<_>>(),
        vec![20, 30]
    );
    assert_eq!(listbox.selected_indices(), &[0]);
}

#[test]
fn multi_select_scroll_buffer_drops_purged_entries_and_shifts_rest() {
    crate::test_support::ensure_ambient_host();
    let mut listbox =
        ListBox::new(7, 0, 0, 100, 40).with_selection_mode(SelectionMode::Multiple);
    listbox.add_item_with_id(10, "Alpha");
    listbox.add_item_with_id(20, "Bravo");
    listbox.add_item_with_id(30, "Charlie");
    listbox.set_selected_indices(&[0, 2]);

    assert!(listbox.scroll_buffer(1));

    assert_eq!(listbox.selected_indices(), &[1]);
}

#[test]
fn bottom_visible_entry_and_fullness_match_cpp_index_rules() {
    crate::test_support::ensure_ambient_host();
    let mut listbox = ListBox::new(1, 0, 0, 100, 30).with_item_height(10);
    assert_eq!(listbox.get_bottom_visible_entry(), 0);
    assert!(!listbox.is_full());

    listbox.add_item("alpha");
    listbox.add_item("bravo");
    assert_eq!(listbox.get_bottom_visible_entry(), 1);
    assert!(!listbox.is_full());

    listbox.add_item("charlie");
    listbox.add_item("delta");
    assert_eq!(listbox.get_top_visible_entry(), 0);
    assert_eq!(listbox.get_bottom_visible_entry(), 2);
    assert!(listbox.is_full());

    listbox.set_bottom_visible_entry(3);
    assert_eq!(listbox.get_top_visible_entry(), 1);
    assert_eq!(listbox.get_bottom_visible_entry(), 3);

    listbox.set_bottom_visible_entry(1);
    assert_eq!(listbox.get_top_visible_entry(), 0);
    assert_eq!(listbox.get_bottom_visible_entry(), 2);
}

#[test]
fn column_count_and_width_getters_match_cpp_invalid_rules() {
    crate::test_support::ensure_ambient_host();
    let mut listbox = ListBox::new(1, 0, 0, 120, 30);
    assert_eq!(listbox.columns(), 1);
    assert_eq!(listbox.column_width(0), 120);
    assert_eq!(listbox.column_width(-1), 0);
    assert_eq!(listbox.column_width(1), 0);

    listbox.set_columns(3);
    listbox.set_column_width_percentages(vec![50, 25, 25]);
    assert_eq!(listbox.columns(), 3);
    assert_eq!(listbox.column_width(0), 60);
    assert_eq!(listbox.column_width(1), 30);
    assert_eq!(listbox.column_width(2), 30);
    assert_eq!(listbox.column_width(3), 0);

    listbox.set_content_width(100);
    assert_eq!(listbox.column_width(0), 50);
    assert_eq!(listbox.column_width(1), 25);
    assert_eq!(listbox.column_width(2), 25);
}

#[test]
fn toggle_multi_selection_matches_cpp_multi_only_rules() {
    crate::test_support::ensure_ambient_host();
    let mut single = ListBox::new(7, 0, 0, 100, 40);
    single.add_item_with_id(10, "Alpha");
    assert!(!single.toggle_multi_selection(0));
    assert!(single.selected_indices().is_empty());

    let mut multi = ListBox::new(8, 0, 0, 100, 40).with_selection_mode(SelectionMode::Multiple);
    multi.add_item_with_id(10, "Alpha");
    multi.add_item_with_id(20, "Bravo");
    multi.add_item_with_id(30, "Charlie");

    assert!(multi.toggle_multi_selection(1));
    assert_eq!(multi.selected_indices(), &[1]);
    assert!(multi.toggle_multi_selection(2));
    assert_eq!(multi.selected_indices(), &[1, 2]);
    assert!(multi.toggle_multi_selection(1));
    assert_eq!(multi.selected_indices(), &[2]);
    assert!(multi.toggle_multi_selection(-1));
    assert!(multi.selected_indices().is_empty());
}

#[test]
fn get_text_and_color_matches_cpp_invalid_and_text_cell_rules() {
    crate::test_support::ensure_ambient_host();
    let mut listbox = ListBox::new(7, 0, 0, 100, 40);
    listbox.set_columns(2);
    let row = listbox.add_item_with_color("Alpha", Color::new(0x11, 0x22, 0x33, 0x44));
    let _ = listbox.set_item_column_data(row, 1, ListBoxItemData::Text("Bravo".to_string()));
    let _ = listbox.set_item_column_color(row, 1, Some(Color::new(0x55, 0x66, 0x77, 0x88)));
    let image_row = listbox.add_item_with_data_and_color(2, "Image", None, None);
    let _ = listbox.set_item_column_data(
        image_row,
        0,
        ListBoxItemData::Image {
            name: "icon".to_string(),
            width: 16,
            height: 16,
            text: Some("ignored".to_string()),
        },
    );

    assert_eq!(
        listbox.get_text_and_color(0, 0),
        ListBoxTextAndColor {
            text: "Alpha".to_string(),
            color: Color::new(0x11, 0x22, 0x33, 0x44),
        }
    );
    assert_eq!(
        listbox.get_text_and_color(0, 1),
        ListBoxTextAndColor {
            text: "Bravo".to_string(),
            color: Color::new(0x55, 0x66, 0x77, 0x88),
        }
    );
    assert_eq!(
        listbox.get_text_and_color(image_row as i32, 0),
        ListBoxTextAndColor {
            text: String::new(),
            color: Color::new(0, 0, 0, 0),
        }
    );
    assert_eq!(
        listbox.get_text_and_color(-1, 0),
        ListBoxTextAndColor {
            text: String::new(),
            color: Color::new(0, 0, 0, 0),
        }
    );
    assert_eq!(
        listbox.get_text_and_color(0, 2),
        ListBoxTextAndColor {
            text: String::new(),
            color: Color::new(0, 0, 0, 0),
        }
    );
}

#[test]
fn get_selection_matches_cpp_single_and_multi_return_shapes() {
    crate::test_support::ensure_ambient_host();
    let mut single = ListBox::new(7, 0, 0, 100, 40);
    single.add_item_with_id(10, "Alpha");
    single.add_item_with_id(20, "Bravo");

    assert_eq!(single.get_selection(), ListBoxSelection::Single(-1));
    single.select_index(1, KeyModifiers::none());
    assert_eq!(single.get_selection(), ListBoxSelection::Single(1));
    single.set_selected_indices(&[]);
    assert_eq!(single.get_selection(), ListBoxSelection::Single(-1));

    let mut multi = ListBox::new(8, 0, 0, 100, 40).with_selection_mode(SelectionMode::Multiple);
    multi.add_item_with_id(10, "Alpha");
    multi.add_item_with_id(20, "Bravo");
    multi.add_item_with_id(30, "Charlie");

    assert_eq!(
        multi.get_selection(),
        ListBoxSelection::Multiple(Vec::new())
    );
    multi.set_selected_indices(&[0, 2]);
    assert_eq!(
        multi.get_selection(),
        ListBoxSelection::Multiple(vec![0, 2])
    );
}

#[test]
fn forced_selection_rejects_off_list_rows_like_cpp_set_selected() {
    crate::test_support::ensure_ambient_host();
    let mut single = ListBox::new(7, 0, 0, 100, 40);
    single.add_item_with_id(10, "Alpha");
    single.add_item_with_id(20, "Bravo");
    single.set_selected_indices(&[2]);
    assert_eq!(single.get_selection(), ListBoxSelection::Single(-1));

    let mut multi = ListBox::new(8, 0, 0, 100, 40).with_selection_mode(SelectionMode::Multiple);
    multi.add_item_with_id(10, "Alpha");
    multi.add_item_with_id(20, "Bravo");
    multi.set_selected_indices(&[0, 2, 1]);
    assert_eq!(
        multi.get_selection(),
        ListBoxSelection::Multiple(vec![0, 1])
    );
}

#[test]
fn item_data_at_matches_cpp_signed_row_column_rules() {
    crate::test_support::ensure_ambient_host();
    let mut listbox = ListBox::new(7, 0, 0, 100, 40);
    listbox.set_columns(2);
    listbox.add_item_with_id(10, "Alpha");

    assert!(listbox.set_item_data_at(0, 1, Some(ListBoxItemData::Integer(99))));
    assert!(matches!(
        listbox.get_item_data_at(0, 1),
        Some(ListBoxItemData::Integer(99))
    ));

    assert!(listbox.set_item_data_at(0, 1, None));
    assert!(listbox.get_item_data_at(0, 1).is_none());
    assert!(!listbox.set_item_data_at(-1, 0, Some(ListBoxItemData::Integer(1))));
    assert!(!listbox.set_item_data_at(0, -1, Some(ListBoxItemData::Integer(1))));
    assert!(!listbox.set_item_data_at(1, 0, Some(ListBoxItemData::Integer(1))));
    assert!(listbox.get_item_data_at(-1, 0).is_none());
    assert!(listbox.get_item_data_at(0, -1).is_none());
    assert!(listbox.get_item_data_at(1, 0).is_none());
}

#[test]
fn add_entry_appends_and_writes_columns_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut listbox = ListBox::new(7, 0, 0, 100, 40);
    listbox.set_columns(2);

    let row = listbox.add_entry(ListBoxAddEntry {
        row: -1,
        column: -1,
        overwrite: true,
        data: ListBoxItemData::Text("Alpha".to_string()),
        color: Some(Color::new(10, 20, 30, 40)),
    });
    assert_eq!(row, 0);

    let same_row = listbox.add_entry(ListBoxAddEntry {
        row: 0,
        column: 1,
        overwrite: true,
        data: ListBoxItemData::Text("Bravo".to_string()),
        color: Some(Color::new(50, 60, 70, 80)),
    });
    assert_eq!(same_row, 0);

    assert_eq!(
        listbox.get_text_and_color(0, 0),
        ListBoxTextAndColor {
            text: "Alpha".to_string(),
            color: Color::new(10, 20, 30, 40),
        }
    );
    assert_eq!(
        listbox.get_text_and_color(0, 1),
        ListBoxTextAndColor {
            text: "Bravo".to_string(),
            color: Color::new(50, 60, 70, 80),
        }
    );
}

#[test]
fn add_entry_insert_and_overwrite_selection_rules_match_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut listbox = ListBox::new(7, 0, 0, 100, 60);
    listbox.add_item_with_id(10, "Alpha");
    listbox.add_item_with_id(20, "Bravo");
    listbox.select_index(1, KeyModifiers::none());

    let inserted = listbox.add_entry(ListBoxAddEntry {
        row: 1,
        column: 0,
        overwrite: false,
        data: ListBoxItemData::Text("Inserted".to_string()),
        color: None,
    });
    assert_eq!(inserted, 1);
    assert_eq!(
        listbox
            .items()
            .iter()
            .map(|item| item.text.as_str())
            .collect::<Vec<_>>(),
        vec!["Alpha", "Inserted", "Bravo"]
    );
    assert_eq!(listbox.selected_indices(), &[2]);

    let overwritten = listbox.add_entry(ListBoxAddEntry {
        row: 2,
        column: 0,
        overwrite: true,
        data: ListBoxItemData::Text("Overwritten".to_string()),
        color: None,
    });
    assert_eq!(overwritten, 2);
    assert!(listbox.selected_indices().is_empty());
    assert_eq!(listbox.items()[2].text, "Overwritten");
}

#[test]
fn add_entry_capacity_and_auto_purge_match_cpp_buffer_rules() {
    crate::test_support::ensure_ambient_host();
    let mut full = ListBox::new(7, 0, 0, 100, 40);
    full.set_max_length(2);
    full.add_item_with_id(10, "Alpha");
    full.add_item_with_id(20, "Bravo");
    assert_eq!(
        full.add_entry(ListBoxAddEntry {
            row: -1,
            column: 0,
            overwrite: true,
            data: ListBoxItemData::Text("Charlie".to_string()),
            color: None,
        }),
        -1
    );
    assert_eq!(full.items().len(), 2);

    assert_eq!(
        full.add_entry(ListBoxAddEntry {
            row: 1,
            column: 0,
            overwrite: true,
            data: ListBoxItemData::Text("Replaced".to_string()),
            color: None,
        }),
        1
    );
    assert_eq!(
        full.items()
            .iter()
            .map(|item| item.text.as_str())
            .collect::<Vec<_>>(),
        vec!["Alpha", "Replaced"]
    );

    let mut purging = ListBox::new(8, 0, 0, 100, 40);
    purging.set_max_length(2);
    purging.set_auto_purge(true);
    purging.add_item_with_id(10, "Alpha");
    purging.add_item_with_id(20, "Bravo");
    purging.select_index(0, KeyModifiers::none());

    assert_eq!(
        purging.add_entry(ListBoxAddEntry {
            row: -1,
            column: 0,
            overwrite: true,
            data: ListBoxItemData::Text("Charlie".to_string()),
            color: None,
        }),
        1
    );
    assert_eq!(
        purging
            .items()
            .iter()
            .map(|item| item.text.as_str())
            .collect::<Vec<_>>(),
        vec!["Bravo", "Charlie"]
    );
    assert_eq!(purging.selected_indices(), &[0]);

    let mut insert_purging = ListBox::new(9, 0, 0, 100, 40);
    insert_purging.set_max_length(2);
    insert_purging.set_auto_purge(true);
    insert_purging.add_item_with_id(10, "Alpha");
    insert_purging.add_item_with_id(20, "Bravo");

    assert_eq!(
        insert_purging.add_entry(ListBoxAddEntry {
            row: 1,
            column: 0,
            overwrite: false,
            data: ListBoxItemData::Text("Inserted".to_string()),
            color: None,
        }),
        1
    );
    assert_eq!(
        insert_purging
            .items()
            .iter()
            .map(|item| item.text.as_str())
            .collect::<Vec<_>>(),
        vec!["Bravo", "Inserted"]
    );
}

#[test]
fn add_entry_stores_image_entries_like_cpp_image_path() {
    crate::test_support::ensure_ambient_host();
    let mut listbox = ListBox::new(7, 0, 0, 100, 40);

    assert_eq!(
        listbox.add_entry(ListBoxAddEntry {
            row: -1,
            column: 0,
            overwrite: true,
            data: ListBoxItemData::Image {
                name: "icon".to_string(),
                width: 16,
                height: 12,
                text: Some("Icon".to_string()),
            },
            color: None,
        }),
        0
    );

    assert!(matches!(
        listbox.items()[0].column_data.first(),
        Some(ListBoxItemData::Image {
            name,
            width: 16,
            height: 12,
            text: Some(text),
        }) if name == "icon" && text == "Icon"
    ));
    assert_eq!(
        listbox.items()[0].column_colors.first(),
        Some(&Some(Color::new(255, 255, 255, 255)))
    );
    assert_eq!(
        listbox.get_text_and_color(0, 0),
        ListBoxTextAndColor {
            text: String::new(),
            color: Color::new(0, 0, 0, 0),
        }
    );
}

#[test]
fn single_select_home_end_page_keys_are_ignored_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut listbox = ListBox::new(7, 0, 0, 100, 40);
    listbox.add_item_with_id(10, "Alpha");
    listbox.add_item_with_id(20, "Bravo");
    listbox.add_item_with_id(30, "Charlie");
    listbox.set_focus(true);
    listbox.select_index(1, KeyModifiers::none());

    for key in [
        KeyCode::Home,
        KeyCode::End,
        KeyCode::PageUp,
        KeyCode::PageDown,
    ] {
        let messages = listbox.handle_input(&InputEvent::KeyDown {
            key,
            modifiers: KeyModifiers::none(),
        });
        assert!(messages.is_empty(), "key {key:?} should be ignored");
        assert_eq!(listbox.selected_indices(), &[1]);
    }
}

#[test]
fn click_sets_keyboard_focus_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut listbox = ListBox::new(7, 0, 0, 100, 40);
    listbox.add_item_with_id(10, "Alpha");
    assert!(!listbox.has_focus());

    let messages = listbox.handle_input(&InputEvent::MouseDown {
        x: 1,
        y: 1,
        button: MouseButton::Left,
    });
    assert!(listbox.has_focus());
    assert!(matches!(
        messages.as_slice(),
        [GadgetMessage::FocusChanged {
            gadget_id: 7,
            has_focus: true
        }]
    ));
}

#[test]
fn double_click_window_uses_os_get_double_click_time() {
    crate::test_support::ensure_ambient_host();
    let listbox = ListBox::new(7, 0, 0, 100, 40);
    assert_eq!(listbox.double_click_ms, os_double_click_time_ms());
    assert_ne!(listbox.double_click_ms, 0);
}

#[test]
fn multi_list_wheel_requires_buttons_like_cpp() {
    crate::test_support::ensure_ambient_host();
    let mut listbox =
        ListBox::new(7, 0, 0, 100, 36).with_selection_mode(SelectionMode::Multiple);
    for i in 0..8 {
        listbox.add_item_with_id(i, &format!("Row {i}"));
    }
    assert_eq!(listbox.scroll_offset(), 0);

    let without = listbox.handle_input(&InputEvent::MouseWheel {
        x: 1,
        y: 1,
        delta: -1,
    });
    assert!(without.is_empty());
    assert_eq!(listbox.scroll_offset(), 0);

    listbox.set_scroll_buttons(true, true);
    let with_buttons = listbox.handle_input(&InputEvent::MouseWheel {
        x: 1,
        y: 1,
        delta: -1,
    });
    assert_eq!(
        custom_message(&with_buttons, "input_handled"),
        Some("input_handled")
    );
    assert_eq!(listbox.scroll_offset(), 1);
}
