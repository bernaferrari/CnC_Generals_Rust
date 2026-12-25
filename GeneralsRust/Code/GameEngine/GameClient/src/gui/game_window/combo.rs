//! Split from `gui/game_window.rs` for module-size parity.
//! Observable window behavior is unchanged.

use super::font::Color;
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

