// ---------------------------------------------------------------------------
// ScriptCallbackRegistry — maps callback names to typed handler closures
// ---------------------------------------------------------------------------

/// Callback types for layout-level lifecycle events.
/// PARITY_NOTE: mirrors C++ `WindowLayoutInfo` function pointers resolved
/// from `TheFunctionLexicon->winLayoutInitFunc()` etc.
pub type LayoutInitFn =
    Box<dyn for<'a> Fn(&WindowLayout, &mut crate::gui::game_window::WindowEventEffects<'a>)>;
pub type LayoutUpdateFn =
    Box<dyn for<'a> Fn(&WindowLayout, &mut crate::gui::game_window::WindowEventEffects<'a>)>;
pub type LayoutShutdownFn = Box<
    dyn for<'a> Fn(
        &WindowLayout,
        Option<&dyn Any>,
        &mut crate::gui::game_window::WindowEventEffects<'a>,
    ),
>;

/// Callback types for window-level events.
/// PARITY_NOTE: mirrors C++ `GameWinSystemFunc`, `GameWinInputFunc`,
/// `GameWinTooltipFunc`, `GameWinDrawFunc` resolved from `TheFunctionLexicon`.
///
/// Stored as `Arc` so [`ScriptCallbackRegistry::create_system_callback`] and
/// siblings can clone the handler into a `'static` box. That matches C++
/// function-pointer lexicon semantics: a resolved pointer stays valid if the
/// table entry is later replaced or dropped.
type LegacyWinCallback = Arc<
    dyn Fn(&mut GameWindow, WindowMessage, WindowMsgData, WindowMsgData) -> WindowMsgHandled
        + Send
        + Sync,
>;
pub type WinSystemFn = Arc<
    dyn for<'a> Fn(
            &mut GameWindow,
            WindowMessage,
            WindowMsgData,
            WindowMsgData,
            &mut crate::gui::game_window::WindowEventEffects<'a>,
        ) -> WindowMsgHandled
        + Send
        + Sync,
>;
pub type WinInputFn = Arc<
    dyn for<'a> Fn(
            &mut GameWindow,
            WindowMessage,
            WindowMsgData,
            WindowMsgData,
            &mut crate::gui::game_window::WindowEventEffects<'a>,
        ) -> WindowMsgHandled
        + Send
        + Sync,
>;
pub type WinTooltipFn = Arc<dyn Fn(&GameWindow, u32, &mut crate::input::Mouse) + Send + Sync>;
pub type WinDrawFn = Arc<
    dyn Fn(
            &GameWindow,
            &WindowInstanceData,
            &mut crate::gui::window_draw_context::WindowDrawContext<'_>,
        ) + Send
        + Sync,
>;

/// Registry that maps callback name strings to handler closures.
///
/// In C++, `TheFunctionLexicon` stores function pointers indexed by
/// `NameKeyType`. This registry serves the same purpose but uses
/// string keys and `Arc`-owned closures for safe Rust.
///
/// PARITY_NOTE: maps to C++ `FunctionLexicon` lookups:
///   `gameWinSystemFunc(key)`, `gameWinInputFunc(key)`,
///   `gameWinTooltipFunc(key)`, `gameWinDrawFunc(key)`,
///   `winLayoutInitFunc(key)`, `winLayoutUpdateFunc(key)`,
///   `winLayoutShutdownFunc(key)`
pub struct ScriptCallbackRegistry {
    layout_init: HashMap<String, LayoutInitFn>,
    layout_update: HashMap<String, LayoutUpdateFn>,
    layout_shutdown: HashMap<String, LayoutShutdownFn>,
    win_system: HashMap<String, WinSystemFn>,
    win_system_legacy: HashMap<String, LegacyWinCallback>,
    win_input: HashMap<String, WinInputFn>,
    win_input_legacy: HashMap<String, LegacyWinCallback>,
    win_tooltip: HashMap<String, WinTooltipFn>,
    win_draw: HashMap<String, WinDrawFn>,
}

impl ScriptCallbackRegistry {
    /// Create a new empty registry.
    pub fn new() -> Self {
        Self {
            layout_init: HashMap::new(),
            layout_update: HashMap::new(),
            layout_shutdown: HashMap::new(),
            win_system: HashMap::new(),
            win_system_legacy: HashMap::new(),
            win_input: HashMap::new(),
            win_input_legacy: HashMap::new(),
            win_tooltip: HashMap::new(),
            win_draw: HashMap::new(),
        }
    }

    // -- Layout lifecycle callback registration --

    /// Register a layout init callback by name.
    /// PARITY_NOTE: mirrors C++ `TheFunctionLexicon->winLayoutInitFunc()`.
    pub fn register_layout_init<
        F: for<'a> Fn(&WindowLayout, &mut crate::gui::game_window::WindowEventEffects<'a>) + 'static,
    >(
        &mut self,
        name: &str,
        callback: F,
    ) {
        self.layout_init.insert(
            name.to_string(),
            Box::new(move |layout, effects| callback(layout, effects)),
        );
    }

    /// Register a layout update callback by name.
    /// PARITY_NOTE: mirrors C++ `TheFunctionLexicon->winLayoutUpdateFunc()`.
    pub fn register_layout_update<
        F: for<'a> Fn(&WindowLayout, &mut crate::gui::game_window::WindowEventEffects<'a>) + 'static,
    >(
        &mut self,
        name: &str,
        callback: F,
    ) {
        self.layout_update.insert(
            name.to_string(),
            Box::new(move |layout, effects| callback(layout, effects)),
        );
    }

    /// Register a layout shutdown callback by name.
    /// PARITY_NOTE: mirrors C++ `TheFunctionLexicon->winLayoutShutdownFunc()`.
    pub fn register_layout_shutdown<
        F: for<'a> Fn(
                &WindowLayout,
                Option<&dyn Any>,
                &mut crate::gui::game_window::WindowEventEffects<'a>,
            ) + 'static,
    >(
        &mut self,
        name: &str,
        callback: F,
    ) {
        self.layout_shutdown.insert(
            name.to_string(),
            Box::new(move |layout, data, effects| callback(layout, data, effects)),
        );
    }

    pub fn register_layout_shutdown_without_data<
        F: for<'a> Fn(&WindowLayout, &mut crate::gui::game_window::WindowEventEffects<'a>) + 'static,
    >(
        &mut self,
        name: &str,
        callback: F,
    ) {
        self.register_layout_shutdown(name, move |layout, _data, effects| {
            callback(layout, effects)
        });
    }

    // -- Window-level callback registration --

    /// Register a window system callback by name.
    /// PARITY_NOTE: mirrors C++ `TheFunctionLexicon->gameWinSystemFunc()`.
    pub fn register_win_system<
        F: Fn(&mut GameWindow, WindowMessage, WindowMsgData, WindowMsgData) -> WindowMsgHandled
            + Send
            + Sync
            + 'static,
    >(
        &mut self,
        name: &str,
        callback: F,
    ) {
        let callback: LegacyWinCallback = Arc::new(callback);
        self.win_system_legacy
            .insert(name.to_string(), Arc::clone(&callback));
        self.win_system.insert(
            name.to_string(),
            Arc::new(move |win, msg, d1, d2, _effects| callback(win, msg, d1, d2)),
        );
    }

    /// Register a window input callback by name.
    /// PARITY_NOTE: mirrors C++ `TheFunctionLexicon->gameWinInputFunc()`.
    pub fn register_win_input<
        F: Fn(&mut GameWindow, WindowMessage, WindowMsgData, WindowMsgData) -> WindowMsgHandled
            + Send
            + Sync
            + 'static,
    >(
        &mut self,
        name: &str,
        callback: F,
    ) {
        let callback: LegacyWinCallback = Arc::new(callback);
        self.win_input_legacy
            .insert(name.to_string(), Arc::clone(&callback));
        self.win_input.insert(
            name.to_string(),
            Arc::new(move |win, msg, d1, d2, _effects| callback(win, msg, d1, d2)),
        );
    }

    pub fn register_win_system_with_effects<F>(&mut self, name: &str, callback: F)
    where
        F: for<'a> Fn(
                &mut GameWindow,
                WindowMessage,
                WindowMsgData,
                WindowMsgData,
                &mut crate::gui::game_window::WindowEventEffects<'a>,
            ) -> WindowMsgHandled
            + Send
            + Sync
            + 'static,
    {
        self.win_system_legacy.remove(name);
        self.win_system.insert(name.to_string(), Arc::new(callback));
    }

    pub fn register_win_input_with_effects<F>(&mut self, name: &str, callback: F)
    where
        F: for<'a> Fn(
                &mut GameWindow,
                WindowMessage,
                WindowMsgData,
                WindowMsgData,
                &mut crate::gui::game_window::WindowEventEffects<'a>,
            ) -> WindowMsgHandled
            + Send
            + Sync
            + 'static,
    {
        self.win_input_legacy.remove(name);
        self.win_input.insert(name.to_string(), Arc::new(callback));
    }

    /// Register a window tooltip callback by name.
    /// PARITY_NOTE: mirrors C++ `TheFunctionLexicon->gameWinTooltipFunc()`.
    pub fn register_win_tooltip<
        F: Fn(&GameWindow, u32, &mut crate::input::Mouse) + Send + Sync + 'static,
    >(
        &mut self,
        name: &str,
        callback: F,
    ) {
        self.win_tooltip
            .insert(name.to_string(), Arc::new(callback));
    }

    /// Register a window draw callback by name.
    /// PARITY_NOTE: mirrors C++ `TheFunctionLexicon->gameWinDrawFunc()`.
    pub fn register_win_draw<
        F: Fn(
                &GameWindow,
                &WindowInstanceData,
                &mut crate::gui::window_draw_context::WindowDrawContext<'_>,
            ) + Send
            + Sync
            + 'static,
    >(
        &mut self,
        name: &str,
        callback: F,
    ) {
        self.win_draw.insert(name.to_string(), Arc::new(callback));
    }

    // -- Lookup helpers --

    /// Look up a layout init callback by name.
    /// PARITY_NOTE: mirrors C++ `info->init = TheFunctionLexicon->winLayoutInitFunc(key)`.
    pub fn get_layout_init(&self, name: &str) -> Option<&LayoutInitFn> {
        let normalized = normalize_callback_name(name);
        if normalized.is_empty() {
            return None;
        }
        self.layout_init.get(&normalized)
    }

    /// Look up a layout update callback by name.
    pub fn get_layout_update(&self, name: &str) -> Option<&LayoutUpdateFn> {
        let normalized = normalize_callback_name(name);
        if normalized.is_empty() {
            return None;
        }
        self.layout_update.get(&normalized)
    }

    /// Look up a layout shutdown callback by name.
    pub fn get_layout_shutdown(&self, name: &str) -> Option<&LayoutShutdownFn> {
        let normalized = normalize_callback_name(name);
        if normalized.is_empty() {
            return None;
        }
        self.layout_shutdown.get(&normalized)
    }

    /// Look up a window system callback by name.
    /// PARITY_NOTE: mirrors C++ `systemFunc = TheFunctionLexicon->gameWinSystemFunc(key)`.
    pub fn get_win_system(&self, name: &str) -> Option<&WinSystemFn> {
        let normalized = normalize_callback_name(name);
        if normalized.is_empty() {
            return None;
        }
        self.win_system.get(&normalized)
    }

    /// Look up a window input callback by name.
    pub fn get_win_input(&self, name: &str) -> Option<&WinInputFn> {
        let normalized = normalize_callback_name(name);
        if normalized.is_empty() {
            return None;
        }
        self.win_input.get(&normalized)
    }

    /// Look up a window tooltip callback by name.
    pub fn get_win_tooltip(&self, name: &str) -> Option<&WinTooltipFn> {
        let normalized = normalize_callback_name(name);
        if normalized.is_empty() {
            return None;
        }
        self.win_tooltip.get(&normalized)
    }

    /// Look up a window draw callback by name.
    pub fn get_win_draw(&self, name: &str) -> Option<&WinDrawFn> {
        let normalized = normalize_callback_name(name);
        if normalized.is_empty() {
            return None;
        }
        self.win_draw.get(&normalized)
    }
}
