//! .wnd parse helpers: path resolve, style/widget mapping, text/tooltip apply.
#![allow(unused_imports)]

use crate::gui::gadgets::{
    CheckBox, ComboBox, HorizontalSlider, ListBox, ProgressBar, PushButton, RadioButton,
    RadioButtonGroup, StaticText, TabControl, TextEntry, VerticalSlider,
};
use crate::gui::game_window::*;
use crate::gui::window_script::{
    TabControlData as ScriptTabControlData, WindowDefinition, WindowLayoutDefinition,
    parse_window_script,
};
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::sync::atomic::{AtomicI32, Ordering};
use crate::ClientInstant as Instant;

use super::*;

/// C++ WND `"[None]"` / empty string: FunctionLexicon lookup fails → NULL callback.
pub(crate) fn is_none_callback_name(name: &str) -> bool {
    let name = name.trim();
    name.is_empty() || name.eq_ignore_ascii_case("[none]")
}

const WINDOW_ASSET_ROOT_ENV: [&str; 4] = [
    "GENERALS_ASSETS_DIR",
    "GENERALS_INSTALL_PATH",
    "GENERALS_BASE_INSTALL_PATH",
    "GENERALS_BASE_DIR",
];

// Explicit immutable IO inputs; neither a world owner nor an active-manager selector.
fn window_script_candidates(
    filename: &str,
    current_dir: Option<&Path>,
    configured_roots: &[PathBuf],
    manifest_dir: &Path,
) -> Vec<PathBuf> {
    fn push_base_candidates(candidates: &mut Vec<PathBuf>, base: &Path, filename: &str) {
        candidates.push(
            base.join("windows_game/extracted_big_files_v2/WindowZH/Window")
                .join(filename),
        );
        candidates.push(
            base.join("windows_game/extracted_big_files_v2/WindowZH/Window/Menus")
                .join(filename),
        );
        candidates.push(
            base.join("windows_game/extracted_big_files/WindowZH/Window")
                .join(filename),
        );
        candidates.push(
            base.join("windows_game/extracted_big_files/WindowZH/Window/Menus")
                .join(filename),
        );
        if let Some(bare) = filename.rsplit(['/', '\\']).next() {
            if bare != filename {
                candidates.push(
                    base.join("windows_game/extracted_big_files_v2/WindowZH/Window/Menus")
                        .join(bare),
                );
                candidates.push(
                    base.join("windows_game/extracted_big_files/WindowZH/Window/Menus")
                        .join(bare),
                );
            }
        }
    }
    fn push_configured_candidates(candidates: &mut Vec<PathBuf>, base: &Path, filename: &str) {
        // Accept the same repo/extracted layout plus direct extracted or installed
        // loose Window trees. BIG-only windows remain an archive-loader obligation.
        push_base_candidates(candidates, base, filename);
        let normalized = filename.replace('\\', "/");
        let bare = normalized.rsplit('/').next().unwrap_or(&normalized);
        for directory in [
            "",
            "Window",
            "Window/Menus",
            "Data/Window",
            "Data/Window/Menus",
            "WindowZH/Window",
            "WindowZH/Window/Menus",
            "extracted_big_files_v2/WindowZH/Window",
            "extracted_big_files_v2/WindowZH/Window/Menus",
            "extracted_big_files/WindowZH/Window",
            "extracted_big_files/WindowZH/Window/Menus",
        ] {
            candidates.push(base.join(directory).join(&normalized));
            if bare != normalized {
                candidates.push(base.join(directory).join(bare));
            }
        }
    }
    let mut candidates = Vec::new();
    if let Some(current_dir) = current_dir {
        // C++ GameWindowManagerScript.cpp:2674-2702 prefixes every filename
        // without a backslash with `Window\` relative to the process current
        // directory. Runtime callers use forward slashes (`Menus/X.wnd`), so
        // loose installed layouts are Window/<filename>, not bare <filename>.
        let normalized = filename.replace('\\', "/");
        for base in current_dir.ancestors() {
            candidates.push(base.join("Window").join(&normalized));
            push_base_candidates(&mut candidates, base, filename);
        }
    }
    // Preserve existing CWD extracted-file precedence. Explicit application
    // asset roots precede the compile-time installation fallback.
    for root in configured_roots {
        for base in root.ancestors() {
            push_configured_candidates(&mut candidates, base, filename);
        }
    }
    for base in manifest_dir.ancestors() {
        push_base_candidates(&mut candidates, base, filename);
    }
    // A linked git worktree never contains the primary checkout's
    // windows_game assets; probe the primary checkout root as well.
    if let Some(main_root) =
        game_engine::common::system::install_layout::worktree_main_checkout_root(manifest_dir)
    {
        push_base_candidates(&mut candidates, &main_root, filename);
    }
    candidates
        .push(Path::new("windows_game/extracted_big_files_v2/WindowZH/Window").join(filename));
    candidates.push(
        Path::new("windows_game/extracted_big_files_v2/WindowZH/Window/Menus").join(filename),
    );
    candidates.push(Path::new("windows_game/extracted_big_files/WindowZH/Window").join(filename));
    candidates
        .push(Path::new("windows_game/extracted_big_files/WindowZH/Window/Menus").join(filename));
    candidates.push(Path::new(filename).to_path_buf());
    candidates
}

pub(crate) fn resolve_window_script_path(filename: &str) -> WindowResult<PathBuf> {
    let current_dir = std::env::current_dir().ok();
    let roots = WINDOW_ASSET_ROOT_ENV
        .into_iter()
        .filter_map(std::env::var_os)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .collect::<Vec<_>>();
    for path in window_script_candidates(
        filename,
        current_dir.as_deref(),
        &roots,
        Path::new(env!("CARGO_MANIFEST_DIR")),
    ) {
        if path.is_file() {
            return Ok(path);
        }
    }
    log::warn!(
        "resolve_window_script_path: no loose candidate for '{filename}' cwd={current_dir:?} configured_roots={roots:?}"
    );
    Err(WindowError::InvalidParameter)
}

pub(crate) fn style_for_window_type(window_type: &str) -> u32 {
    match window_type.trim().to_ascii_uppercase().as_str() {
        "PUSHBUTTON" => GWS_PUSH_BUTTON,
        "RADIOBUTTON" => GWS_RADIO_BUTTON,
        "CHECKBOX" => GWS_CHECK_BOX,
        "VERTSLIDER" => GWS_VERT_SLIDER,
        "HORZSLIDER" => GWS_HORZ_SLIDER,
        "SCROLLLISTBOX" => GWS_SCROLL_LISTBOX,
        "ENTRYFIELD" => GWS_ENTRY_FIELD,
        "STATICTEXT" => GWS_STATIC_TEXT,
        "PROGRESSBAR" => GWS_PROGRESS_BAR,
        "USER" => GWS_USER_WINDOW,
        "TABCONTROL" => GWS_TAB_CONTROL,
        "TABPANE" => GWS_TAB_PANE,
        "COMBOBOX" => GWS_COMBO_BOX,
        _ => 0,
    }
}

pub(crate) fn create_widget_for_style(
    radio_groups: &mut HashMap<u32, RadioButtonGroup>,
    window_def: &WindowDefinition,
    window_id: WindowId,
    x: i32,
    y: i32,
    width: i32,
    height: i32,
) -> Option<WindowWidget> {
    let gadget_id = if window_id > 0 { window_id as u32 } else { 0 };
    let width_u = width.max(0) as u32;
    let height_u = height.max(0) as u32;
    let size = width.min(height).max(0) as u32;
    let text = if !window_def.text.is_empty() {
        window_def.text.clone()
    } else {
        window_def.text_label.clone()
    };

    let style = window_def.style | style_for_window_type(&window_def.window_type);
    if style & GWS_PUSH_BUTTON != 0 {
        let mut button = PushButton::new(gadget_id, x, y, width_u, height_u);
        if !text.is_empty() {
            button.set_text(text);
        }
        return Some(WindowWidget::PushButton(button));
    }
    if style & GWS_RADIO_BUTTON != 0 {
        let group_id = window_def
            .radio_button_data
            .as_ref()
            .map(|data| data.group)
            .unwrap_or(gadget_id);
        let group = radio_groups
            .entry(group_id)
            .or_insert_with(|| RadioButtonGroup::new(group_id))
            .clone();
        let mut radio = RadioButton::new(gadget_id, x, y, size, group);
        if !text.is_empty() {
            radio.set_label(text);
        }
        return Some(WindowWidget::RadioButton(radio));
    }
    if style & GWS_CHECK_BOX != 0 {
        let checkbox = crate::gui::gadgets::CheckBox::new(gadget_id, x, y, size);
        return Some(WindowWidget::CheckBox(checkbox));
    }
    // Slider input arrives relative to the receiving window.
    if style & GWS_VERT_SLIDER != 0 {
        return Some(WindowWidget::VerticalSlider(VerticalSlider::new(
            gadget_id, 0, 0, width_u, height_u,
        )));
    }
    if style & GWS_HORZ_SLIDER != 0 {
        return Some(WindowWidget::HorizontalSlider(HorizontalSlider::new(
            gadget_id, 0, 0, width_u, height_u,
        )));
    }
    if style & GWS_SCROLL_LISTBOX != 0 {
        // WindowManager delivers coordinates relative to this window.
        return Some(WindowWidget::ListBox(ListBox::new(
            gadget_id, 0, 0, width_u, height_u,
        )));
    }
    if style & GWS_ENTRY_FIELD != 0 {
        let mut entry = TextEntry::new(gadget_id, x, y, width_u, height_u);
        if !text.is_empty() {
            entry.set_text(text);
        }
        return Some(WindowWidget::TextEntry(entry));
    }
    if style & GWS_STATIC_TEXT != 0 {
        let mut label = StaticText::new(gadget_id, x, y, width_u, height_u);
        if !text.is_empty() {
            label.set_text(text);
        }
        return Some(WindowWidget::StaticText(label));
    }
    if style & GWS_PROGRESS_BAR != 0 {
        return Some(WindowWidget::ProgressBar(ProgressBar::new(
            gadget_id, x, y, width_u, height_u,
        )));
    }
    if style & GWS_USER_WINDOW != 0 {
        return Some(WindowWidget::User);
    }
    if style & GWS_ANIMATED != 0 {
        return Some(WindowWidget::Animated);
    }
    if style & GWS_TAB_CONTROL != 0 {
        return Some(WindowWidget::TabControl(TabControl::new(
            gadget_id, x, y, width_u, height_u,
        )));
    }
    if style & GWS_TAB_PANE != 0 {
        return Some(WindowWidget::TabPane);
    }
    if style & GWS_COMBO_BOX != 0 {
        return Some(WindowWidget::ComboBox(ComboBox::new(
            gadget_id, x, y, width_u, height_u,
        )));
    }

    // Mouse tracking also modifies typed gadgets such as retail combo boxes.
    if style & GWS_MOUSE_TRACK != 0 {
        return Some(WindowWidget::MouseTrack);
    }

    None
}

impl WindowManager {
    pub(super) fn apply_window_text(&self, window: &mut GameWindow, window_def: &WindowDefinition) {
        let text = if !window_def.text_label.is_empty() {
            self.fetch_game_text(&window_def.text_label)
        } else if !window_def.text.is_empty() {
            if window_def.text.contains(':') && !window_def.text.contains(' ') {
                self.fetch_game_text(&window_def.text)
            } else {
                window_def.text.clone()
            }
        } else {
            return;
        };

        let _ = window.set_text(&text);
    }

    pub(super) fn apply_window_tooltip(&self, window: &mut GameWindow, window_def: &WindowDefinition) {
        if window_def.tooltip.is_empty() {
            return;
        }
        let tooltip = self.fetch_game_text(&window_def.tooltip);
        window.set_tooltip(&tooltip);
        if let Some(widget) = window.widget_mut() {
            if let WindowWidget::ListBox(listbox) = widget {
                listbox.set_tooltip(tooltip);
            }
        }
    }
}

pub(crate) fn map_window_message_to_main_menu(msg: WindowMessage) -> u32 {
    match msg {
        WindowMessage::Create => 1,
        WindowMessage::Destroy => 2,
        WindowMessage::Char => 21,
        WindowMessage::InputFocus => 23,
        WindowMessage::MousePos => 24,
        WindowMessage::GadgetMouseEntering => GBM_MOUSE_ENTERING,
        WindowMessage::GadgetMouseLeaving => GBM_MOUSE_LEAVING,
        WindowMessage::GadgetSelected => GBM_SELECTED,
        WindowMessage::GadgetRightClick => GBM_SELECTED_RIGHT,
        _ => 0,
    }
}

pub(crate) fn apply_window_status_to_widget(window: &mut GameWindow) {
    let status = window.get_status();
    if let Some(widget) = window.widget_mut() {
        if let WindowWidget::PushButton(button) = widget {
            // GadgetPushButton.cpp gates both phases on WIN_STATUS_RIGHT_CLICK.
            button.set_accepts_right_click(status.contains(WindowStatus::RIGHT_CLICK));
            if status.contains(WindowStatus::CHECK_LIKE) {
                button.set_checkbox(true, false);
            }
            if status.contains(WindowStatus::ON_MOUSE_DOWN) {
                button.set_triggers_on_mouse_down(true);
            }
        }
    }
}

pub(crate) fn apply_window_widget_data(window: &mut GameWindow, window_def: &WindowDefinition) {
    if let Some(widget) = window.widget_mut() {
        match widget {
            WindowWidget::ListBox(listbox) => {
                if let Some(data) = window_def.listbox_data.as_ref() {
                    if data.length > 0 {
                        listbox.set_max_length(data.length);
                    }
                    listbox.set_auto_purge(data.autopurge);
                    listbox.set_auto_scroll(data.autoscroll);
                    listbox.set_scroll_if_at_end(data.scroll_if_at_end);
                    listbox.set_force_select(data.force_select);
                    listbox.set_columns(data.columns);
                    if !data.column_widths.is_empty() {
                        listbox.set_column_width_percentages(data.column_widths.clone());
                    }
                    if data.multiselect {
                        listbox.set_selection_mode(crate::gui::gadgets::SelectionMode::Multiple);
                    }
                }
            }
            WindowWidget::TextEntry(entry) => {
                if let Some(data) = window_def.text_entry_data.as_ref() {
                    if data.max_len > 0 {
                        entry.set_max_length(data.max_len);
                    }
                    entry.set_password(data.secret_text);
                    let validation = if data.numerical_only {
                        crate::gui::gadgets::ValidationMode::NumericOnly
                    } else if data.alphanumerical_only {
                        crate::gui::gadgets::ValidationMode::AlphanumericOnly
                    } else if data.ascii_only {
                        crate::gui::gadgets::ValidationMode::AsciiOnly
                    } else {
                        crate::gui::gadgets::ValidationMode::None
                    };
                    entry.set_validation(validation);
                }
            }
            WindowWidget::StaticText(label) => {
                if let Some(data) = window_def.static_text_data.as_ref() {
                    let horizontal = if data.centered {
                        crate::gui::gadgets::TextAlignment::Center
                    } else {
                        crate::gui::gadgets::TextAlignment::Left
                    };
                    let vertical = if data.centered_vertically {
                        crate::gui::gadgets::VerticalAlignment::Center
                    } else {
                        crate::gui::gadgets::VerticalAlignment::Top
                    };
                    label.set_alignment(horizontal, vertical);
                    label.set_margins(data.left_margin, data.top_margin);
                }
            }
            WindowWidget::HorizontalSlider(slider) => {
                if let Some(data) = window_def.slider_data.as_ref() {
                    slider.set_range(data.min_value, data.max_value);
                    window.update_slider_thumb();
                }
            }
            WindowWidget::VerticalSlider(slider) => {
                if let Some(data) = window_def.slider_data.as_ref() {
                    slider.set_range(data.min_value, data.max_value);
                    window.update_slider_thumb();
                }
            }
            WindowWidget::ComboBox(combo) => {
                if let Some(data) = window_def.combo_box_data.as_ref() {
                    combo.set_editable(data.is_editable);
                    if data.max_chars > 0 {
                        combo.set_max_chars(data.max_chars);
                    }
                    combo.set_ascii_only(data.ascii_only);
                    combo.set_letters_and_numbers(data.letters_and_numbers);
                    if data.max_display > 0 {
                        combo.set_max_display(data.max_display);
                    }
                }
            }
            WindowWidget::TabControl(tab_control) => {
                if let Some(data) = window_def.tab_control_data.as_ref() {
                    tab_control.set_tab_data(crate::gui::gadgets::TabControlData {
                        tab_orientation: data.tab_orientation,
                        tab_edge: data.tab_edge,
                        tab_width: data.tab_width,
                        tab_height: data.tab_height,
                        tab_count: data.tab_count,
                        pane_border: data.pane_border,
                        sub_pane_disabled: data.sub_pane_disabled,
                    });
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod asset_root_tests {
    use super::*;
    const NAME: &str = "OwnedWndAssetRootProbe.wnd";
    const SCRIPT: &str = "FILE_VERSION = 2;\nWINDOW\nWINDOWTYPE = USER;\nNAME = \"OwnedWndAssetRootProbe:Root\";\nEND\n";
    fn write(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, SCRIPT).unwrap();
    }
    fn first(filename: &str, cwd: &Path, roots: &[PathBuf], manifest: &Path) -> Option<PathBuf> {
        window_script_candidates(filename, Some(cwd), roots, manifest)
            .into_iter()
            .find(|path| path.is_file())
    }
    #[test]
    fn explicit_loose_layouts_resolve_without_cwd_copy() {
        crate::test_support::ensure_ambient_host();
        let private = tempfile::tempdir().unwrap();
        for layout in [
            "windows_game/extracted_big_files_v2/WindowZH/Window/Menus",
            "windows_game/extracted_big_files/WindowZH/Window/Menus",
            "Window/Menus",
            "Data/Window/Menus",
            "WindowZH/Window/Menus",
            "Menus",
            "",
        ] {
            let assets = tempfile::tempdir().unwrap();
            let file = assets.path().join(layout).join(NAME);
            write(&file);
            assert_eq!(
                first(
                    &format!("Menus/{NAME}"),
                    private.path(),
                    &[assets.path().to_owned()],
                    private.path()
                ),
                Some(file.clone()),
                "layout={layout}"
            );
            assert_eq!(
                first(
                    &format!("Menus\\{NAME}"),
                    private.path(),
                    &[assets.path().to_owned()],
                    private.path()
                ),
                Some(file),
                "Windows separator layout={layout}"
            );
            assert!(!private.path().join(NAME).exists());
        }
    }
    #[test]
    fn existing_cwd_extracted_precedence_and_configured_root_order_are_preserved() {
        crate::test_support::ensure_ambient_host();
        let cwd = tempfile::tempdir().unwrap();
        let first_root = tempfile::tempdir().unwrap();
        let second_root = tempfile::tempdir().unwrap();
        let manifest = tempfile::tempdir().unwrap();
        let relative = format!("windows_game/extracted_big_files_v2/WindowZH/Window/Menus/{NAME}");
        let local = cwd.path().join(&relative);
        write(&local);
        write(&first_root.path().join(NAME));
        write(&second_root.path().join(NAME));
        write(&manifest.path().join(&relative));
        let roots = [first_root.path().to_owned(), second_root.path().to_owned()];
        assert_eq!(
            first(NAME, cwd.path(), &roots, manifest.path()),
            Some(local.clone())
        );
        std::fs::remove_file(local).unwrap();
        assert_eq!(
            first(NAME, cwd.path(), &roots, manifest.path()),
            Some(first_root.path().join(NAME))
        );
        assert_eq!(
            first(NAME, cwd.path(), &[], manifest.path()),
            Some(manifest.path().join(relative))
        );
    }
    #[test]
    fn configured_environment_loads_actual_window_in_private_child() {
        crate::test_support::ensure_ambient_host();
        const CHILD: &str = "GENERALS_WND_ASSET_ROOT_TEST_CHILD";
        if std::env::var_os(CHILD).is_some() {
            let expected = PathBuf::from(std::env::var_os(CHILD).unwrap());
            assert_eq!(
                resolve_window_script_path(&format!("Menus/{NAME}")).unwrap(),
                expected
            );
            let mut manager = WindowManager::new();
            let actual = manager
                .test_create_windows_from_script(&format!("Menus/{NAME}"))
                .unwrap();
            assert_eq!(actual.windows.len(), 1);
            return;
        }
        let test = format!(
            "{}::configured_environment_loads_actual_window_in_private_child",
            module_path!().split_once("::").unwrap().1
        );
        for key in WINDOW_ASSET_ROOT_ENV {
            let private = tempfile::tempdir().unwrap();
            let assets = tempfile::tempdir().unwrap();
            let file = assets.path().join("Data/Window/Menus").join(NAME);
            write(&file);
            let mut command = std::process::Command::new(std::env::current_exe().unwrap());
            command
                .current_dir(private.path())
                .args(["--exact", &test, "--nocapture", "--test-threads=1"])
                .env(CHILD, &file);
            for inherited in WINDOW_ASSET_ROOT_ENV {
                command.env_remove(inherited);
            }
            command.env(key, assets.path());
            let output = command.output().unwrap();
            assert!(
                output.status.success(),
                "{key}: {}",
                String::from_utf8_lossy(&output.stderr)
            );
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(
                stdout.contains("running 1 test") && stdout.contains("1 passed; 0 failed"),
                "{key}: {stdout}"
            );
            assert!(!private.path().join(NAME).exists());
        }
    }
}
