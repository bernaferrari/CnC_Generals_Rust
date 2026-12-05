//! Toolkit-independent input requests for existing menu controls.
use super::prelude::*;

/// Resolve an enabled choice on the receiving instance and send its gadget message.
pub fn select_named_menu_item(
    name: &str,
    index: usize,
    effects: &mut WindowEventEffects<'_>,
) -> bool {
    if effects.menu_lifecycle_pending() || i32::try_from(index).is_err() {
        return false;
    }
    let Some((window, message)) = effects.with_manager_ref(|manager| {
        let window = manager.find_window_by_name(name)?;
        let receiving = window.borrow();
        if receiving.is_hidden() || !receiving.is_enabled() {
            return None;
        }
        let message = match receiving.widget() {
            Some(WindowWidget::ListBox(list))
                if list.items().get(index).is_some_and(|item| item.enabled) =>
            {
                GLM_SET_SELECTION
            }
            Some(WindowWidget::ComboBox(combo))
                if !combo.is_editable()
                    && combo.items().get(index).is_some_and(|item| item.enabled) =>
            {
                GCM_SET_SELECTION
            }
            _ => return None,
        };
        drop(receiving);
        Some((window, message))
    }) else {
        return false;
    };
    effects
        .send_system_message_to_rc(&window, WindowMessage::User(message), index, 0)
        .is_handled()
}

/// Apply a value on the receiving slider and notify the same owner as a WND drag.
pub fn set_named_menu_slider(name: &str, value: i32, effects: &mut WindowEventEffects<'_>) -> bool {
    if effects.menu_lifecycle_pending() {
        return false;
    }
    let Some(window) = effects.with_manager_ref(|manager| {
        let window = manager.find_window_by_name(name)?;
        let receiving = window.borrow();
        if receiving.is_hidden() || !receiving.is_enabled() {
            return None;
        }
        let range = match receiving.widget() {
            Some(WindowWidget::HorizontalSlider(widget)) => widget.range(),
            Some(WindowWidget::VerticalSlider(widget)) => widget.range(),
            _ => return None,
        };
        drop(receiving);
        (range.0..=range.1).contains(&value).then_some(window)
    }) else {
        return false;
    };
    let mut receiving = window.borrow_mut();
    receiving.apply_slider_value(value);
    receiving.notify_slider_track(effects);
    true
}

/// Apply committed single-line input to the receiving text gadget.
pub fn set_named_menu_text(name: &str, text: &str, effects: &mut WindowEventEffects<'_>) -> bool {
    if effects.menu_lifecycle_pending() {
        return false;
    }
    let Some(window) = effects.with_manager_ref(|manager| {
        let window = manager.find_window_by_name(name)?;
        let receiving = window.borrow();
        let Some(WindowWidget::TextEntry(entry)) = receiving.widget() else {
            return None;
        };
        if receiving.is_hidden()
            || !receiving.is_enabled()
            || entry.is_multiline()
            || entry.is_password()
            || text.len() > entry.max_typed_len()
            || text
                .chars()
                .any(|ch| ch.is_control() || !entry.validation_mode().accepts(ch))
        {
            return None;
        }
        drop(receiving);
        Some(window)
    }) else {
        return false;
    };

    let mut receiving = window.borrow_mut();
    if receiving.set_text(text).is_err() {
        return false;
    }
    if !receiving.owner_is_self
        && let Some(owner) = receiving.get_owner()
    {
        let id = receiving.id as WindowMsgData;
        effects.with_lent_window(&mut receiving, |effects| {
            effects.send_system_message_to_rc(&owner, WindowMessage::GadgetValueChanged, id, 0);
        });
    }
    true
}

/// Send the edit completion used by WND when the receiving text field handles Enter.
pub fn submit_named_menu_text(name: &str, effects: &mut WindowEventEffects<'_>) -> bool {
    if effects.menu_lifecycle_pending() {
        return false;
    }
    let Some(window) = effects.with_manager_ref(|manager| manager.find_window_by_name(name)) else {
        return false;
    };
    let mut receiving = window.borrow_mut();
    if receiving.is_hidden()
        || !receiving.is_enabled()
        || !matches!(receiving.widget(), Some(WindowWidget::TextEntry(entry))
            if !entry.is_password() && !entry.is_multiline())
    {
        return false;
    }
    let Some(owner) = receiving.get_owner().filter(|_| !receiving.owner_is_self) else {
        return false;
    };
    let id = receiving.id as WindowMsgData;
    effects.with_lent_window(&mut receiving, |effects| {
        effects
            .send_system_message_to_rc(&owner, WindowMessage::GadgetEditDone, id, 0)
            .is_handled()
    })
}
