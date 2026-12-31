#[derive(Debug, Clone, Default)]
pub struct ShellSmokeResult {
    pub host_constructed: bool,
    pub skirmish_config_ok: bool,
    pub menu_config_ok: bool,
    pub map_resolved: bool,
    pub map_loaded: bool,
    pub frames_advanced: u32,
    pub frames_ok: bool,
    pub presentation_ok: bool,
    pub screen_skirmish_ok: bool,
    pub control_bar_layout_ok: bool,
    pub control_bar_path_resolved: bool,
    pub control_bar_wnd_validated: bool,
    pub control_bar_window_loaded: bool,
    pub control_bar_window_count: usize,
    pub control_bar_selection: ControlBarSelection,
    pub selection_consumers_ok: bool,
    pub hud_selection_ok: bool,
    pub session_ok: bool,
    pub status: &'static str,
    pub detail: String,
}

/// A selected object needs a native ControlBar observation for full shell success.
/// An empty synthetic map has no selection to project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ControlBarSelection {
    #[default]
    Unavailable,
    NoSelection,
    Healthy,
    Invalid,
}
