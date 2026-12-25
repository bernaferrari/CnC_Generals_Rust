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
fn double_click_window_uses_os_get_double_click_time() {
    crate::test_support::ensure_ambient_host();
    let listbox = ListBox::new(7, 0, 0, 100, 40);
    assert_eq!(listbox.double_click_ms, os_double_click_time_ms());
    assert_ne!(listbox.double_click_ms, 0);
}

