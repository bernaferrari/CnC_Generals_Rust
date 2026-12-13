//! Toolkit-independent input requests for existing menu controls.
use super::prelude::*;

/// Which receiving services must be lent for one toolkit activation.
/// The gadget remains responsible for validation and notifications. A route
/// is never permission to retry a rejected click on another input path.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MenuButtonRoute {
    Gadget,
    OpenOptions,
    AcceptOptions,
    ResetOptions,
    CancelOptions,
    WithHost,
}

pub fn menu_button_route(name: &str, effects: &mut WindowEventEffects<'_>) -> MenuButtonRoute {
    use MenuButtonRoute::*;
    match name {
        "MainMenu.wnd:ButtonOptions" | "QuitMenu.wnd:ButtonOptions"
        | "QuitNoSave.wnd:ButtonOptions" => OpenOptions,
        "OptionsMenu.wnd:ButtonAccept" => AcceptOptions,
        "OptionsMenu.wnd:ButtonDefaults" => ResetOptions,
        "OptionsMenu.wnd:ButtonBack" => CancelOptions,
        "OptionsMenu.wnd:CheckBoxUseCamera" | "OptionsMenu.wnd:CheckBoxSaveCamera"
        | "QuitMenu.wnd:ButtonRestart" | "QuitNoSave.wnd:ButtonRestart"
        | "ReplayMenu.wnd:ButtonLoadReplay" => WithHost,
        "MessageBox.wnd:ButtonOk" | "MessageBox.wnd:ButtonYes" => {
            use crate::gui::callbacks::message_box::WindowMessageBoxData;
            // The same layout also handles deletes and overwrites. Only a
            // recorder-owned dialog can borrow the replay operation.
            if effects.with_manager_ref(|manager| manager.modal_window().is_some_and(|modal| {
                modal.borrow().get_user_data::<Rc<WindowMessageBoxData>>()
                    .is_some_and(|data| data.has_owned_replay())
            })) {
                WithHost
            } else {
                Gadget
            }
        }
        _ => Gadget,
    }
}

pub(in crate::gui) fn projected_menu_target(
    manager: &crate::gui::window_manager::WindowManager,
    name: &str,
) -> Option<Rc<RefCell<GameWindow>>> {
    let window = manager.find_window_by_name(name)?;
    let button = window.borrow();
    if !button.is_enabled() || button.get_status().contains(WindowStatus::NO_INPUT) {
        return None;
    }
    drop(button);
    // A projected action cannot escape a modal or steal another drag.
    if manager.get_capture().is_some() || manager.get_grab_window().is_some() {
        return None;
    }
    // GameWindowManager.cpp routes input to the grabbing/capturing window
    // or the top modal first. Enforce that scope for every projected control,
    // including edits and choices queued before the dialog was opened.
    let mut root = window.clone();
    loop {
        let current = root.borrow();
        if current
            .get_status()
            .intersects(WindowStatus::HIDDEN | WindowStatus::DESTROYED)
            || current
                .get_layout()
                .is_some_and(|layout| layout.borrow().is_hidden())
        {
            return None;
        }
        let Some(parent) = current.get_parent() else {
            break;
        };
        drop(current);
        root = parent;
    }
    if manager
        .modal_window()
        .is_some_and(|modal| !Rc::ptr_eq(&root, modal))
    {
        return None;
    }
    Some(window)
}

/// A projected activation has already passed toolkit hit testing. Arm only
/// the gadget's release check, without moving the WND cursor, changing its
/// hover owner or sending enter/leave notifications to the enclosing menu.
pub(in crate::gui) fn with_projected_hover<R>(
    window: &Rc<RefCell<GameWindow>>,
    activate: impl FnOnce() -> R,
) -> R {
    let mut target = window.borrow_mut();
    let (x, y) = target.get_cursor_position();
    let arm = match target.widget() {
        Some(WindowWidget::PushButton(button)) => !button.is_mouse_inside(),
        Some(WindowWidget::CheckBox(check)) => !check.is_mouse_inside(),
        _ => false,
    };
    if arm && let Some(widget) = target.widget_mut() {
        widget.handle_input(&InputEvent::MouseEnter { x, y });
    }
    drop(target);
    let result = activate();
    if arm {
        let mut target = window.borrow_mut();
        if let Some(widget) = target.widget_mut() {
            widget.handle_input(&InputEvent::MouseLeave { x, y });
            target.sync_state_from_widget();
        }
    }
    result
}

pub fn right_click_named_menu_button(name: &str, effects: &mut WindowEventEffects<'_>) -> bool {
    if effects.menu_lifecycle_pending() {
        return false;
    }
    let Some(window) = effects.with_manager_ref(|manager| projected_menu_target(manager, name))
    else {
        return false;
    };
    if !window
        .borrow()
        .get_status()
        .contains(WindowStatus::RIGHT_CLICK)
    {
        return false;
    }
    match window.borrow().widget() {
        Some(WindowWidget::PushButton(button)) if button.accepts_right_click() => {}
        Some(WindowWidget::CheckBox(_)) => {}
        _ => return false,
    }
    effects
        .window_manager_owner
        .expect("menu activation requires a receiving owner")
        .record_widget_tree_navigation();
    with_projected_hover(&window, || {
        press_button(
            &window,
            [WindowMessage::RightDown, WindowMessage::RightUp],
            effects,
        )
    })
}

fn press_button(
    window: &Rc<RefCell<GameWindow>>,
    phases: [WindowMessage; 2],
    effects: &mut WindowEventEffects<'_>,
) -> bool {
    effects.with_manager(|manager, effects| {
        let mut handled = false;
        for phase in phases {
            handled |= manager
                .send_input_selected_with_message_sink(window, phase, 0, 0, false, effects)
                .is_handled();
        }
        handled
    })
}

/// Activate a projected button by identity. Its authored center can be
/// outside the source window while the toolkit presents a visible control.
/// GadgetPushButton.cpp:132–191 selects on down for check-like buttons and
/// on up for ordinary buttons. Keep both phases on the same receiving
/// widget, including its click sound and synchronous owner callback.
pub fn activate_named_menu_button(name: &str, effects: &mut WindowEventEffects<'_>) -> bool {
    if effects.menu_lifecycle_pending() {
        return false;
    }
    let Some(window) = effects.with_manager_ref(|manager| projected_menu_target(manager, name))
    else {
        log::debug!("Projected button unavailable or outside the active input scope: {name}");
        return false;
    };

    // Select through the same GBM_SET_SELECTION handler used by the
    // original gadgets. A toolkit click has no WND MouseEntering event.
    let selection = match window.borrow().widget() {
        Some(WindowWidget::CheckBox(check)) => Some(!check.is_checked()),
        Some(WindowWidget::RadioButton(_)) => Some(true),
        Some(WindowWidget::PushButton(_)) => None,
        _ => return false,
    };
    let owner = effects
        .window_manager_owner
        .expect("menu activation requires a receiving owner");
    owner.record_widget_tree_navigation();
    // The outer event scope drains callbacks after releasing its manager
    // loan. Re-entering that owner here would borrow the same manager twice.
    if let Some(selected) = selection {
        effects
            .send_system_message_to_rc(
                &window,
                WindowMessage::User(GBM_SET_SELECTION),
                selected as WindowMsgData,
                0,
            )
            .is_handled()
    } else {
        press_button(
            &window,
            [WindowMessage::LeftDown, WindowMessage::LeftUp],
            effects,
        )
    }
}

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
        let window = projected_menu_target(manager, name)?;
        let receiving = window.borrow();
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
        let window = projected_menu_target(manager, name)?;
        let receiving = window.borrow();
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
        let window = projected_menu_target(manager, name)?;
        let receiving = window.borrow();
        let Some(WindowWidget::TextEntry(entry)) = receiving.widget() else {
            return None;
        };
        if entry.is_multiline()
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
    let Some(window) = effects.with_manager_ref(|manager| projected_menu_target(manager, name)) else {
        return false;
    };
    let mut receiving = window.borrow_mut();
    if !matches!(receiving.widget(), Some(WindowWidget::TextEntry(entry))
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

#[cfg(test)]
mod tests {
    use super::*;

    const BUTTON: &str = "Projected.wnd:ButtonBack";

    fn projected_button(
        effects: &mut WindowEventEffects<'_>,
        trigger_on_down: bool,
        events: Rc<RefCell<Vec<WindowMessage>>>,
    ) -> Rc<RefCell<GameWindow>> {
        effects.with_manager(|manager, effects| {
            let parent = manager
                .create_window_with_id(None, 0, 0, 20, 20, 1, effects)
                .unwrap();
            // The new toolkit positions this button independently of the
            // original parent. A click at the old coordinates misses it.
            let child = manager
                .create_window_with_id(Some(&parent), 60, 60, 10, 10, 7, effects)
                .unwrap();
            let mut button = PushButton::new(7, 60, 60, 10, 10);
            button.set_triggers_on_mouse_down(trigger_on_down);
            child.borrow_mut().set_name(BUTTON);
            child
                .borrow_mut()
                .set_widget(WindowWidget::PushButton(button));
            let input = events.clone();
            child.borrow_mut().set_input_callback(move |_, msg, _, _| {
                input.borrow_mut().push(msg);
                WindowMsgHandled::Ignored
            });
            parent
                .borrow_mut()
                .set_system_callback(move |_, msg, id, _| {
                    if matches!(
                        msg,
                        WindowMessage::GadgetSelected | WindowMessage::GadgetRightClick
                    ) {
                        assert_eq!(id, 7);
                        events.borrow_mut().push(msg);
                    }
                    WindowMsgHandled::Handled
                });
            child
        })
    }

    #[test]
    fn projected_buttons_select_exactly_once_at_the_authored_phase() {
        crate::test_support::ensure_ambient_host();
        use WindowMessage::{GadgetSelected, LeftDown, LeftUp};
        for (on_down, expected) in [
            (false, [LeftDown, LeftUp, GadgetSelected]),
            (true, [LeftDown, GadgetSelected, LeftUp]),
        ] {
            WindowEventEffects::with_standalone(|effects| {
                let events = Rc::new(RefCell::new(Vec::new()));
                let child = projected_button(effects, on_down, events.clone());
                assert!(effects.with_manager_ref(|manager| {
                    manager.get_window_under_cursor(65, 65, false).is_none()
                }));
                assert_eq!(menu_button_route(BUTTON, effects), MenuButtonRoute::Gadget);
                assert!(activate_named_menu_button(BUTTON, effects));
                assert_eq!(&*events.borrow(), &expected);
                assert!(
                    matches!(child.borrow().widget(), Some(WindowWidget::PushButton(button)) if !button.is_pressed())
                );
            });
        }
    }

    #[test]
    fn projected_right_click_requires_opt_in_and_leaves_no_hover_or_grab() {
        crate::test_support::ensure_ambient_host();
        WindowEventEffects::with_standalone(|effects| {
            let events = Rc::new(RefCell::new(Vec::new()));
            let child = projected_button(effects, false, events.clone());
            assert!(!right_click_named_menu_button(BUTTON, effects));
            assert!(events.borrow().is_empty());
            child.borrow_mut().set_status(WindowStatus::RIGHT_CLICK);
            crate::gui::window_manager::apply_window_status_to_widget(&mut child.borrow_mut());
            assert!(right_click_named_menu_button(BUTTON, effects));
            use WindowMessage::{GadgetRightClick, RightDown, RightUp};
            assert_eq!(&*events.borrow(), &[RightDown, RightUp, GadgetRightClick]);
            assert!(
                matches!(child.borrow().widget(), Some(WindowWidget::PushButton(button)) if !button.is_pressed() && !button.is_mouse_inside())
            );
            assert!(effects.with_manager_ref(|manager| manager.get_grab_window().is_none()));
        });
    }

    #[test]
    fn projected_choices_notify_only_when_the_original_gadget_would() {
        use crate::gui::gadgets::RadioButtonGroup;
        crate::test_support::ensure_ambient_host();
        WindowEventEffects::with_standalone(|effects| {
            let events = Rc::new(RefCell::new(Vec::new()));
            let child = projected_button(effects, false, events.clone());
            child
                .borrow_mut()
                .set_widget(WindowWidget::CheckBox(CheckBox::new(7, 0, 0, 10)));
            for expected in [true, false] {
                assert!(activate_named_menu_button(BUTTON, effects));
                assert!(
                    matches!(child.borrow().widget(), Some(WindowWidget::CheckBox(check)) if check.is_checked() == expected)
                );
            }
            child
                .borrow_mut()
                .set_widget(WindowWidget::RadioButton(RadioButton::new(
                    7,
                    0,
                    0,
                    10,
                    RadioButtonGroup::new(4),
                )));
            assert!(activate_named_menu_button(BUTTON, effects));
            assert!(activate_named_menu_button(BUTTON, effects));
            assert!(
                matches!(child.borrow().widget(), Some(WindowWidget::RadioButton(radio)) if radio.is_selected())
            );
            assert_eq!(&*events.borrow(), &[WindowMessage::GadgetSelected; 3]);
        });
    }

    #[test]
    fn projected_fields_reject_background_edits_and_resume_after_capture() {
        crate::test_support::ensure_ambient_host();
        WindowEventEffects::with_standalone(|effects| {
            let child = projected_button(effects, false, Rc::new(RefCell::new(Vec::new())));
            let parent = child.borrow().get_parent().unwrap();
            child.borrow_mut().set_widget(WindowWidget::TextEntry(TextEntry::new(7, 0, 0, 100, 20)));
            assert!(set_named_menu_text(BUTTON, "a", effects));
            effects.with_manager(|manager, _| manager.capture_mouse(&parent).unwrap());
            assert!(!set_named_menu_text(BUTTON, "b", effects));
            assert!(!submit_named_menu_text(BUTTON, effects));
            effects.with_manager(|manager, _| manager.release_capture(&parent).unwrap());
            assert!(set_named_menu_text(BUTTON, "c", effects));
            effects.with_manager(|manager, effects| {
                let modal = manager.create_window_with_id(None, 0, 0, 40, 40, 2, effects).unwrap();
                manager.set_modal(modal).unwrap();
            });
            assert!(!set_named_menu_text(BUTTON, "d", effects));
            assert!(!submit_named_menu_text(BUTTON, effects));
            child.borrow_mut().set_widget(WindowWidget::HorizontalSlider(
                HorizontalSlider::new(7, 0, 0, 100, 20).with_range(0, 100),
            ));
            assert!(!set_named_menu_slider(BUTTON, 70, effects));
            let mut list = ListBox::new(7, 0, 0, 100, 40);
            list.add_item("alpha");
            child.borrow_mut().set_widget(WindowWidget::ListBox(list));
            assert!(!select_named_menu_item(BUTTON, 0, effects));
        });
    }

    #[test]
    fn projected_buttons_reject_hidden_disabled_captured_and_obscured_controls() {
        crate::test_support::ensure_ambient_host();
        WindowEventEffects::with_standalone(|effects| {
            let events = Rc::new(RefCell::new(Vec::new()));
            let child = projected_button(effects, false, events.clone());
            let parent = child.borrow().get_parent().unwrap();
            child.borrow_mut().enable(false).unwrap();
            assert!(!activate_named_menu_button(BUTTON, effects));
            child.borrow_mut().enable(true).unwrap();
            parent.borrow_mut().set_hidden_status(true);
            assert!(!activate_named_menu_button(BUTTON, effects));
            parent.borrow_mut().set_hidden_status(false);
            effects.with_manager(|manager, _| manager.capture_mouse(&parent).unwrap());
            assert!(!activate_named_menu_button(BUTTON, effects));
            effects.with_manager(|manager, effects| {
                manager.release_capture(&parent).unwrap();
                let modal = manager
                    .create_window_with_id(None, 0, 0, 40, 40, 2, effects)
                    .unwrap();
                manager.set_modal(modal).unwrap();
            });
            assert!(!activate_named_menu_button(BUTTON, effects));
            assert!(events.borrow().is_empty());
        });
    }
}
