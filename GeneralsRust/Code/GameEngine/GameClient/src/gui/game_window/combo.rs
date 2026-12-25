//! Split from `gui/game_window.rs` for module-size parity.
//! Observable window behavior is unchanged.

use super::font::Color;
use super::listbox::gadget_list_box_set_colors;
use super::messages::{
    GCM_DEL_ALL, GCM_GET_ITEM_DATA, GCM_GET_SELECTION, GCM_SET_ITEM_DATA, GCM_SET_SELECTION,
    GCM_SET_TEXT, WindowMessage,
};
use super::payload::{WindowMsgData, WindowMsgPayload, pop_payload, push_payload, with_payload};
use super::window_struct::{GameWindow, WindowWidget};
use crate::gui::gadgets::ComboBoxItem;

pub fn gadget_combo_box_get_text(combo_box: &GameWindow) -> String {
    let Some(links) = combo_box.combobox_links else {
        return String::new();
    };
    combo_box
        .find_child_by_id(links.edit_box)
        .and_then(|edit_box| {
            edit_box.borrow().widget().and_then(|widget| match widget {
                WindowWidget::TextEntry(entry) => Some(entry.text().to_string()),
                _ => None,
            })
        })
        .unwrap_or_default()
}

pub fn gadget_combo_box_add_entry(
    combo_box: &mut GameWindow,
    text: &str,
    color: crate::gui::shell::Color,
    effects: &mut crate::gui::game_window::WindowEventEffects<'_>,
) -> i32 {
    let index = {
        let Some(WindowWidget::ComboBox(combo)) = combo_box.widget.as_mut() else {
            return -1;
        };
        let index = combo.items().len() as i32;
        combo.add_item(ComboBoxItem::new(index as u32, text));
        index
    };
    if let Some(links) = combo_box.combobox_links {
        if let Some(list_box) = combo_box.find_child_by_id(links.list_box) {
            combo_box.sync_combobox_listbox(&list_box, effects);
            if let Some(WindowWidget::ListBox(listbox)) = list_box.borrow_mut().widget_mut() {
                let _ = listbox.set_item_color(index as usize, color);
            }
            combo_box.resize_combobox_listbox(&list_box, effects);
        }
    }
    index
}

#[allow(clippy::too_many_arguments)]
pub fn gadget_combo_box_set_colors(
    combo_box: &mut GameWindow,
    enabled_color: Color,
    enabled_border_color: Color,
    enabled_selected_item_color: Color,
    enabled_selected_item_border_color: Color,
    disabled_color: Color,
    disabled_border_color: Color,
    disabled_selected_item_color: Color,
    disabled_selected_item_border_color: Color,
    hilite_color: Color,
    hilite_border_color: Color,
    hilite_selected_item_color: Color,
    hilite_selected_item_border_color: Color,
) {
    let _ = combo_box.set_enabled_draw_colors(0, enabled_color, enabled_border_color);
    let _ = combo_box.set_enabled_draw_colors(
        1,
        enabled_selected_item_color,
        enabled_selected_item_border_color,
    );
    let _ = combo_box.set_disabled_draw_colors(0, disabled_color, disabled_border_color);
    let _ = combo_box.set_disabled_draw_colors(
        1,
        disabled_selected_item_color,
        disabled_selected_item_border_color,
    );
    let _ = combo_box.set_hilite_draw_colors(0, hilite_color, hilite_border_color);
    let _ = combo_box.set_hilite_draw_colors(
        1,
        hilite_selected_item_color,
        hilite_selected_item_border_color,
    );

    let Some(links) = combo_box.combobox_links else {
        return;
    };

    for child_id in [links.edit_box, links.drop_down] {
        if let Some(child) = combo_box.find_child_by_id(child_id) {
            let mut child = child.borrow_mut();
            let _ = child.set_enabled_draw_colors(0, enabled_color, enabled_border_color);
            let _ = child.set_enabled_draw_colors(
                1,
                enabled_selected_item_color,
                enabled_selected_item_border_color,
            );
            let _ = child.set_disabled_draw_colors(0, disabled_color, disabled_border_color);
            let _ = child.set_disabled_draw_colors(
                1,
                disabled_selected_item_color,
                disabled_selected_item_border_color,
            );
            let _ = child.set_hilite_draw_colors(0, hilite_color, hilite_border_color);
            let _ = child.set_hilite_draw_colors(
                1,
                hilite_selected_item_color,
                hilite_selected_item_border_color,
            );
        }
    }

    if let Some(list_box) = combo_box.find_child_by_id(links.list_box) {
        gadget_list_box_set_colors(
            &mut list_box.borrow_mut(),
            enabled_color,
            enabled_border_color,
            enabled_selected_item_color,
            enabled_selected_item_border_color,
            disabled_color,
            disabled_border_color,
            disabled_selected_item_color,
            disabled_selected_item_border_color,
            hilite_color,
            hilite_border_color,
            hilite_selected_item_color,
            hilite_selected_item_border_color,
        );
    }
}
