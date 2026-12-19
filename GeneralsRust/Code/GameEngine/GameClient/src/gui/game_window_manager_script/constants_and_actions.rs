// ---------------------------------------------------------------------------
// Constants matching C++ GameWindowManagerScript.cpp
// ---------------------------------------------------------------------------

pub const WIN_BUFFER_LENGTH: usize = 2048;
pub const WIN_STACK_DEPTH: usize = 10;

/// Window status flag names — same order as `WindowStatus` bit flags in C++.
/// PARITY_NOTE: C++ `WindowStatusNames[]` array, used by `parseBitString()`.
pub const WINDOW_STATUS_NAMES: &[&str] = &[
    "ACTIVE",
    "TOGGLE",
    "DRAGABLE",
    "ENABLED",
    "HIDDEN",
    "ABOVE",
    "BELOW",
    "IMAGE",
    "TABSTOP",
    "NOINPUT",
    "NOFOCUS",
    "DESTROYED",
    "BORDER",
    "SMOOTH_TEXT",
    "ONE_LINE",
    "NO_FLUSH",
    "SEE_THRU",
    "RIGHT_CLICK",
    "WRAP_CENTERED",
    "CHECK_LIKE",
    "HOTKEY_TEXT",
    "USE_OVERLAY_STATES",
    "NOT_READY",
    "FLASHING",
    "ALWAYS_COLOR",
    "ON_MOUSE_DOWN",
];

/// Window style flag names — same order as `GWS_*` bit flags in C++.
/// PARITY_NOTE: C++ `WindowStyleNames[]` array.
pub const WINDOW_STYLE_NAMES: &[&str] = &[
    "PUSHBUTTON",
    "RADIOBUTTON",
    "CHECKBOX",
    "VERTSLIDER",
    "HORZSLIDER",
    "SCROLLLISTBOX",
    "ENTRYFIELD",
    "STATICTEXT",
    "PROGRESSBAR",
    "USER",
    "MOUSETRACK",
    "ANIMATED",
    "TABSTOP",
    "TABCONTROL",
    "TABPANE",
    "COMBOBOX",
];

// ---------------------------------------------------------------------------
// Bit-flag parsing helpers (matching C++ parseBitFlag / parseBitString)
// ---------------------------------------------------------------------------

/// Parse a single flag string and set the corresponding bit.
/// PARITY_NOTE: mirrors C++ `parseBitFlag()`.
pub fn parse_bit_flag(flag: &str, bits: &mut u32, flag_list: &[&str]) -> bool {
    if let Some(index) = flag_list
        .iter()
        .position(|candidate| candidate.eq_ignore_ascii_case(flag))
    {
        *bits |= 1 << index;
        true
    } else {
        false
    }
}

/// Parse a `'A+B+C'` style flag string into a bitfield.
/// PARITY_NOTE: mirrors C++ `parseBitString()`.
pub fn parse_bit_string(value: &str, bits: &mut u32, flag_list: &[&str]) {
    if value.trim().eq_ignore_ascii_case("NULL") {
        return;
    }
    for token in value
        .split('+')
        .map(str::trim)
        .filter(|token| !token.is_empty())
    {
        let _ = parse_bit_flag(token, bits, flag_list);
    }
}

// ---------------------------------------------------------------------------
// Scan helpers (matching C++ scanBool / scanShort / scanInt / scanUnsignedInt)
// ---------------------------------------------------------------------------

pub fn scan_bool(source: &str) -> Option<bool> {
    source.trim().parse::<i32>().ok().map(|value| value != 0)
}

pub fn scan_short(source: &str) -> Option<i16> {
    source.trim().parse::<i16>().ok()
}

pub fn scan_int(source: &str) -> Option<i32> {
    source.trim().parse::<i32>().ok()
}

pub fn scan_unsigned_int(source: &str) -> Option<u32> {
    source.trim().parse::<u32>().ok()
}

// ---------------------------------------------------------------------------
// ScriptAction — UI script actions used in .ini menu flow
// ---------------------------------------------------------------------------

/// UI script actions that can be executed on windows.
///
/// PARITY_NOTE: In C++ these are handled by the `AnimateWindowManager`,
/// `ProcessAnimateWindow`, and individual callback dispatch. This enum
/// consolidates the set of named actions that appear in .ini script blocks
/// for menu flow control.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScriptAction {
    /// Show a named window
    ShowWindow(String),
    /// Hide a named window
    HideWindow(String),
    /// Animate a window using a named animation type
    AnimateWindow {
        window_name: String,
        animation_type: String,
    },
    /// Fade a window over a duration
    FadeWindow {
        window_name: String,
        duration_ms: i32,
    },
    /// Set the text label of a window
    SetWindowText { window_name: String, text: String },
    /// Play a named sound
    PlaySound(String),
    /// Run a `ProcessAnimateWindow` on a named window
    RunProcessAnimateWindow {
        window_name: String,
        process_name: String,
    },
}

impl ScriptAction {
    /// Parse a script action from an INI-style key-value pair.
    ///
    /// Expected formats (matching C++ script block parsing):
    /// ```text
    /// ShowWindow = "WindowName"
    /// HideWindow = "WindowName"
    /// AnimateWindow = "WindowName", "AnimationType"
    /// FadeWindow = "WindowName", duration_ms
    /// SetWindowText = "WindowName", "text"
    /// PlaySound = "soundName"
    /// RunProcessAnimateWindow = "WindowName", "ProcessName"
    /// ```
    pub fn parse_from_ini(key: &str, value: &str) -> Option<ScriptAction> {
        let key = key.trim();
        let value = value.trim().trim_end_matches(';');
        let parts: Vec<&str> = split_csv(value);

        match key.to_ascii_uppercase().as_str() {
            "SHOWWINDOW" => {
                let name = unquote(parts.first().unwrap_or(&"")).to_string();
                Some(ScriptAction::ShowWindow(name))
            }
            "HIDEWINDOW" => {
                let name = unquote(parts.first().unwrap_or(&"")).to_string();
                Some(ScriptAction::HideWindow(name))
            }
            "ANIMATEWINDOW" => {
                let window_name = unquote(parts.first().unwrap_or(&"")).to_string();
                let animation_type = unquote(parts.get(1).unwrap_or(&"")).to_string();
                Some(ScriptAction::AnimateWindow {
                    window_name,
                    animation_type,
                })
            }
            "FADEWINDOW" => {
                let window_name = unquote(parts.first().unwrap_or(&"")).to_string();
                let duration_ms = parts
                    .get(1)
                    .and_then(|s| s.trim().parse::<i32>().ok())
                    .unwrap_or(0);
                Some(ScriptAction::FadeWindow {
                    window_name,
                    duration_ms,
                })
            }
            "SETWINDOWTEXT" => {
                let window_name = unquote(parts.first().unwrap_or(&"")).to_string();
                let text = unquote(parts.get(1).unwrap_or(&"")).to_string();
                Some(ScriptAction::SetWindowText { window_name, text })
            }
            "PLAYSOUND" => {
                let name = unquote(parts.first().unwrap_or(&"")).to_string();
                Some(ScriptAction::PlaySound(name))
            }
            "RUNPROCESSANIMATEWINDOW" => {
                let window_name = unquote(parts.first().unwrap_or(&"")).to_string();
                let process_name = unquote(parts.get(1).unwrap_or(&"")).to_string();
                Some(ScriptAction::RunProcessAnimateWindow {
                    window_name,
                    process_name,
                })
            }
            _ => None,
        }
    }
}

/// Split a comma-separated value string, respecting quoted strings.
fn split_csv(value: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut in_quotes = false;
    for (i, ch) in value.char_indices() {
        match ch {
            '"' => in_quotes = !in_quotes,
            ',' if !in_quotes => {
                parts.push(value[start..i].trim());
                start = i + 1;
            }
            _ => {}
        }
    }
    if start < value.len() {
        parts.push(value[start..].trim());
    }
    parts
}

/// Strip surrounding quotes from a value.
fn unquote(s: &str) -> &str {
    let s = s.trim();
    if s == "\"" {
        return "";
    }
    if s.starts_with('"') && s.ends_with('"') && s.len() >= 2 {
        &s[1..s.len() - 1]
    } else {
        s
    }
}
