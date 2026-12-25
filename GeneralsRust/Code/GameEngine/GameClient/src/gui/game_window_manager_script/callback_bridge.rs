// ---------------------------------------------------------------------------
// Bridge: create WindowCallbacks from registry lookups
// PARITY_NOTE: mirrors C++ parseSystemCallback/parseInputCallback which
// resolves a callback name from TheFunctionLexicon and assigns it to the
// GameWindow's callback slot.
// ---------------------------------------------------------------------------

impl ScriptCallbackRegistry {
    /// Resolve a system callback name and create a `GwCallbacks` struct
    /// with the system callback wired. Returns `None` if the name resolves
    /// to nothing or is "[None]".
    pub fn create_system_callback(
        &self,
        name: &str,
    ) -> Option<
        Rc<
            dyn for<'a> Fn(
                &mut GameWindow,
                WindowMessage,
                WindowMsgData,
                WindowMsgData,
                &mut crate::gui::game_window::WindowEventEffects<'a>,
            ) -> WindowMsgHandled,
        >,
    > {
        let normalized = normalize_callback_name(name);
        if normalized.is_empty() {
            return None;
        }
        let cb = Arc::clone(self.win_system.get(&normalized)?);
        Some(Rc::new(move |win, msg, d1, d2, effects| {
            cb(win, msg, d1, d2, effects)
        }))
    }

    pub fn create_input_callback(
        &self,
        name: &str,
    ) -> Option<
        Rc<
            dyn for<'a> Fn(
                &mut GameWindow,
                WindowMessage,
                WindowMsgData,
                WindowMsgData,
                &mut crate::gui::game_window::WindowEventEffects<'a>,
            ) -> WindowMsgHandled,
        >,
    > {
        let normalized = normalize_callback_name(name);
        if normalized.is_empty() {
            return None;
        }
        let cb = Arc::clone(self.win_input.get(&normalized)?);
        Some(Rc::new(move |win, msg, d1, d2, effects| {
            cb(win, msg, d1, d2, effects)
        }))
    }

    pub fn create_tooltip_callback(
        &self,
        name: &str,
    ) -> Option<Box<dyn Fn(&GameWindow, u32, &mut crate::input::Mouse)>> {
        let normalized = normalize_callback_name(name);
        if normalized.is_empty() {
            return None;
        }
        let cb = Arc::clone(self.win_tooltip.get(&normalized)?);
        Some(Box::new(move |win, time, mouse| cb(win, time, mouse)))
    }

    pub fn create_draw_callback(
        &self,
        name: &str,
    ) -> Option<
        Box<
            dyn Fn(
                &GameWindow,
                &WindowInstanceData,
                &mut crate::gui::window_draw_context::WindowDrawContext<'_>,
            ),
        >,
    > {
        let normalized = normalize_callback_name(name);
        if normalized.is_empty() {
            return None;
        }
        let cb = Arc::clone(self.win_draw.get(&normalized)?);
        Some(Box::new(move |win, inst, draw_context| {
            cb(win, inst, draw_context)
        }))
    }

}

/// Normalize a callback name: strip brackets/quotes, convert "None"/empty to "".
/// PARITY_NOTE: C++ treats "[None]" and empty as no callback.
fn normalize_callback_name(name: &str) -> String {
    let n = name.trim().trim_start_matches('[').trim_end_matches(']');
    if n.eq_ignore_ascii_case("none") || n.is_empty() {
        String::new()
    } else {
        n.to_string()
    }
}
