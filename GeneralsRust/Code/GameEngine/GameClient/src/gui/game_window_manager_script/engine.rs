// ---------------------------------------------------------------------------
// WindowDefaults — per-file default state (matching C++ static globals)
// ---------------------------------------------------------------------------

/// Per-file default state for color and font settings.
///
/// PARITY_NOTE: In C++ these are static globals (`defEnabledColor`,
/// `defDisabledColor`, `defBackgroundColor`, `defHiliteColor`,
/// `defSelectedColor`, `defTextColor`, `defFont`) that get reset at
/// the start of each `winCreateFromScript()` call via `resetWindowDefaults()`.
#[derive(Debug, Clone, Default)]
pub struct WindowDefaults {
    pub enabled_color: u32,
    pub disabled_color: u32,
    pub background_color: u32,
    pub hilite_color: u32,
    pub selected_color: u32,
    pub text_color: u32,
    pub font: Option<super::game_window::GameFont>,
}

impl WindowDefaults {
    /// Create a fresh defaults state.
    /// PARITY_NOTE: mirrors C++ `resetWindowDefaults()`.
    pub fn reset() -> Self {
        Self::default()
    }

    /// Apply a named color field from a parsed value.
    /// PARITY_NOTE: mirrors C++ `parseDefaultColor()` and the
    /// `ENABLEDCOLOR` / `DISABLEDCOLOR` / etc. keywords.
    pub fn set_color(&mut self, field: &str, color: u32) {
        match field.to_ascii_uppercase().as_str() {
            "ENABLEDCOLOR" => self.enabled_color = color,
            "DISABLEDCOLOR" => self.disabled_color = color,
            "BACKGROUNDCOLOR" => self.background_color = color,
            "HILITECOLOR" => self.hilite_color = color,
            "SELECTEDCOLOR" => self.selected_color = color,
            "TEXTCOLOR" => self.text_color = color,
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------
// ScriptBlock — parsed INI script block
// ---------------------------------------------------------------------------

/// A parsed script block from an INI file.
///
/// PARITY_NOTE: C++ parses these via `parseWindowManagerScript(INI* ini)`
/// from `[ScriptBlock]` sections in .ini files. Each block has a name and
/// a list of actions to execute.
#[derive(Debug, Clone)]
pub struct ScriptBlock {
    /// Name of the script block (used for lookup by the UI flow).
    pub name: String,
    /// Ordered list of actions to execute.
    pub actions: Vec<ScriptAction>,
}

impl ScriptBlock {
    /// Parse a script block from INI key-value pairs.
    ///
    /// The expected INI format is:
    /// ```ini
    /// [ScriptBlock]
    ///   ScriptName = "MyScript"
    ///   ShowWindow = "SomeWindow"
    ///   AnimateWindow = "SomeWindow", "FadeIn"
    /// ```
    pub fn parse_from_ini(entries: &[(String, String)]) -> Option<ScriptBlock> {
        let mut name = String::new();
        let mut actions = Vec::new();

        for (key, value) in entries {
            let key_trimmed = key.trim();
            if key_trimmed.eq_ignore_ascii_case("ScriptName") {
                name = value.trim().trim_matches('"').to_string();
            } else if let Some(action) = ScriptAction::parse_from_ini(key_trimmed, value) {
                actions.push(action);
            }
        }

        if name.is_empty() {
            return None;
        }

        Some(ScriptBlock { name, actions })
    }
}

// ---------------------------------------------------------------------------
// WindowScriptEngine — central orchestrator
// ---------------------------------------------------------------------------

/// Central engine for the window script system.
///
/// Ties together `.wnd` file parsing, callback resolution, and
/// script action execution. This is the primary interface between
/// the parsed window definitions and the window manager.
///
/// PARITY_NOTE: This struct encapsulates the behavior that C++ spreads
/// across `GameWindowManager::winCreateFromScript()`, the static globals
/// in `GameWindowManagerScript.cpp`, and the `FunctionLexicon` lookups.
pub struct WindowScriptEngine {
    /// Callback registry for layout and window callbacks.
    registry: ScriptCallbackRegistry,
    /// Per-file default state, reset for each layout load.
    defaults: WindowDefaults,
    /// Cached script blocks parsed from INI.
    script_blocks: HashMap<String, ScriptBlock>,
}

impl WindowScriptEngine {
    /// Create a new engine with a fully populated callback registry.
    /// PARITY_NOTE: mirrors C++ `TheFunctionLexicon->init()` which loads all
    /// callback tables at startup.
    pub fn new() -> Self {
        let mut registry = ScriptCallbackRegistry::new();
        registry.populate_defaults();
        Self {
            registry,
            defaults: WindowDefaults::reset(),
            script_blocks: HashMap::new(),
        }
    }

    /// Get a reference to the callback registry for registration.
    pub fn registry(&self) -> &ScriptCallbackRegistry {
        &self.registry
    }

    /// Get a mutable reference to the callback registry for registration.
    pub fn registry_mut(&mut self) -> &mut ScriptCallbackRegistry {
        &mut self.registry
    }

    /// Get the current per-file defaults.
    pub fn defaults(&self) -> &WindowDefaults {
        &self.defaults
    }

    /// Reset per-file defaults for a new layout load.
    /// PARITY_NOTE: mirrors C++ `resetWindowDefaults()` called at the
    /// start of `winCreateFromScript()`.
    pub fn reset_defaults(&mut self) {
        self.defaults = WindowDefaults::reset();
    }

    // -- Parsing --

    /// Load and parse a `.wnd` file into a layout definition.
    /// PARITY_NOTE: mirrors C++ `GameWindowManager::winCreateFromScript()`
    /// file loading and parsing phase.
    pub fn load_window_layout(
        &self,
        path: &Path,
    ) -> Result<WindowLayoutDefinition, WindowScriptError> {
        parse_window_script(path)
    }

    // -- Callback resolution --

    /// Resolve layout init callback name to a callable.
    /// PARITY_NOTE: mirrors C++ `parseInit()` which does:
    /// `info->init = TheFunctionLexicon->winLayoutInitFunc(key)`.
    pub fn resolve_layout_init(&self, callback_name: &str) -> Option<&LayoutInitFn> {
        self.registry.get_layout_init(callback_name)
    }

    /// Resolve layout update callback name to a callable.
    pub fn resolve_layout_update(&self, callback_name: &str) -> Option<&LayoutUpdateFn> {
        self.registry.get_layout_update(callback_name)
    }

    /// Resolve layout shutdown callback name to a callable.
    pub fn resolve_layout_shutdown(&self, callback_name: &str) -> Option<&LayoutShutdownFn> {
        self.registry.get_layout_shutdown(callback_name)
    }

    /// Resolve a window system callback name.
    /// PARITY_NOTE: mirrors C++ `parseSystemCallback()` which does:
    /// `systemFunc = TheFunctionLexicon->gameWinSystemFunc(key)`.
    pub fn resolve_win_system(&self, callback_name: &str) -> Option<&WinSystemFn> {
        self.registry.get_win_system(callback_name)
    }

    /// Resolve a window input callback name.
    /// PARITY_NOTE: mirrors C++ `parseInputCallback()`.
    pub fn resolve_win_input(&self, callback_name: &str) -> Option<&WinInputFn> {
        self.registry.get_win_input(callback_name)
    }

    /// Resolve a window tooltip callback name.
    /// PARITY_NOTE: mirrors C++ `parseTooltipCallback()`.
    pub fn resolve_win_tooltip(&self, callback_name: &str) -> Option<&WinTooltipFn> {
        self.registry.get_win_tooltip(callback_name)
    }

    /// Resolve a window draw callback name.
    /// PARITY_NOTE: mirrors C++ `parseDrawCallback()`.
    pub fn resolve_win_draw(&self, callback_name: &str) -> Option<&WinDrawFn> {
        self.registry.get_win_draw(callback_name)
    }

    // -- Script block management --

    /// Register a script block parsed from INI.
    pub fn register_script_block(&mut self, block: ScriptBlock) {
        self.script_blocks.insert(block.name.clone(), block);
    }

    /// Look up a script block by name.
    pub fn get_script_block(&self, name: &str) -> Option<&ScriptBlock> {
        self.script_blocks.get(name)
    }

    /// Execute all actions in a named script block.
    ///
    /// PARITY_NOTE: mirrors C++ `executeScript()` which dispatches
    /// script actions. Returns the list of actions for the caller
    /// to execute against the window manager (since actual window
    /// manipulation requires `WindowManager` access).
    pub fn execute_script_block(&self, name: &str) -> &[ScriptAction] {
        match self.script_blocks.get(name) {
            Some(block) => &block.actions,
            None => &[],
        }
    }

    // -- Default application --

    /// Apply per-file color default for a named color field.
    /// PARITY_NOTE: mirrors C++ parseDefaultColor called during
    /// the top-level parsing loop of `winCreateFromScript()`.
    pub fn apply_default_color(&mut self, field: &str, value: &str) {
        let cleaned = value.trim().trim_end_matches(';');
        if cleaned.eq_ignore_ascii_case("TRANSPARENT") {
            self.defaults
                .set_color(field, super::game_window::WIN_COLOR_UNDEFINED);
            return;
        }
        let mut components = Vec::new();
        for part in cleaned.split(|c: char| c.is_whitespace() || c == ',') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            if let Ok(v) = part.parse::<u8>() {
                components.push(v);
            }
        }
        match components.as_slice() {
            [r, g, b, a] => {
                self.defaults.set_color(field, pack_color([*r, *g, *b, *a]));
            }
            [r, g, b] => {
                self.defaults
                    .set_color(field, pack_color([*r, *g, *b, 255]));
            }
            _ => {}
        }
    }
}

impl Default for WindowScriptEngine {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// Internal helpers
// ---------------------------------------------------------------------------

/// Pack RGBA components into a 32-bit color value.
/// PARITY_NOTE: mirrors C++ `GameMakeColor(r, g, b, a)`.
fn pack_color(rgba: [u8; 4]) -> u32 {
    ((rgba[3] as u32) << 24) | ((rgba[0] as u32) << 16) | ((rgba[1] as u32) << 8) | (rgba[2] as u32)
}
