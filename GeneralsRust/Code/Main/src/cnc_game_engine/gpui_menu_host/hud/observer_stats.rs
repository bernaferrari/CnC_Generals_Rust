//! ControlBarObserver.cpp::populateObserverInfoWindow. Read the live
//! controls individually so the flag, portrait and back button retain their
//! own paint order and callbacks.
use super::*;

#[derive(PartialEq)]
enum Role {
    Player,
    Heading,
    Count,
}

#[derive(PartialEq)]
pub(super) struct Label {
    pub(super) id: i32,
    role: Role,
    bounds: Rect,
    text: String,
    color: u32,
}

impl Hud {
    pub(super) fn read_observer_stats(
        &mut self,
        info: &GameWindow,
        localize: &impl Fn(&str) -> String,
    ) {
        if info.is_hidden() {
            return;
        }
        for child in info.children() {
            if let Some(label) = Label::read(&child.borrow(), localize) {
                self.delegated.push(label.id);
                self.observer_stats.push(label);
            }
        }
    }
}

impl Label {
    fn read(win: &GameWindow, localize: &impl Fn(&str) -> String) -> Option<Self> {
        let role = match win.get_name().strip_prefix("ControlBar.wnd:StaticText")? {
            "PlayerName" => Role::Player,
            "ObsUnits" | "ObsBuildings" | "ObsUnitsKilled" | "ObsUnitsLost" => Role::Heading,
            "NumberOfUnits" | "NumberOfBuildings" | "NumberOfUnitsKilled" | "NumberOfUnitsLost" => {
                Role::Count
            }
            _ => return None,
        };
        let data = win.instance_data();
        let bounds = Rect::from_window(win);
        if win.is_hidden()
            || bounds.2 <= 0
            || bounds.3 <= 0
            || !matches!(win.widget(), Some(WindowWidget::StaticText(_)))
            || win
                .get_status()
                .intersects(WindowStatus::IMAGE | WindowStatus::BORDER | WindowStatus::SEE_THRU)
            || !win.children().is_empty()
            || data.video_buffer.is_some()
        {
            return None;
        }
        let text = if win.get_text().is_empty() && !win.get_text_label().is_empty() {
            localize(win.get_text_label())
        } else {
            win.get_text().to_owned()
        };
        if text.trim().is_empty() || text.starts_with("MISSING:") {
            return None;
        }
        let color = if !win.is_enabled() || data.state.contains(WindowState::DISABLED) {
            data.disabled_text.color
        } else if data.state.contains(WindowState::HILITED) {
            data.hilite_text.color
        } else {
            data.enabled_text.color
        };
        Some(Self {
            id: win.get_id(),
            role,
            bounds,
            text,
            color: color.rotate_left(8),
        })
    }

    pub(super) fn paint(&self, layer: Div, sx: f32, sy: f32, scale: f32) -> Div {
        let (size, weight) = match self.role {
            Role::Player => (16., FontWeight::BOLD),
            Role::Heading => (11., FontWeight::MEDIUM),
            Role::Count => (15., FontWeight::SEMIBOLD),
        };
        let height = self.bounds.3 as f32 * sy;
        let font = (size * scale).min(height * 0.7);
        layer.child(
            self.bounds
                .layer(sx, sy)
                .flex()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .text_center()
                .text_color(rgba(self.color))
                .font_weight(weight)
                .text_size(px(font))
                .line_height(px(font * 1.12))
                .child(div().min_w_0().truncate().child(self.text.clone())),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_client::gui::{gadgets::StaticText, game_window::WindowEventEffects};
    use std::{cell::RefCell, rc::Rc};

    #[test]
    fn observer_stats_follow_live_name_color_and_zero_counts_without_claiming_other_children() {
        let mut info = GameWindow::new();
        info.set_status_exact(WindowStatus::ENABLED | WindowStatus::SEE_THRU);
        for (id, name, value) in [
            (1, "PlayerName", "A & B"),
            (2, "NumberOfUnits", "0"),
            (3, "Player0", "Roster"),
        ] {
            let mut win = GameWindow::new();
            win.set_name(&format!("ControlBar.wnd:StaticText{name}"));
            win.set_id(id);
            win.set_widget(WindowWidget::StaticText(StaticText::new(7, 0, 0, 90, 32)));
            win.set_status_exact(WindowStatus::ENABLED);
            WindowEventEffects::with_standalone(|effects| win.set_size(90, 32, effects).unwrap());
            win.instance_data_mut().text = value.to_owned();
            win.set_enabled_text_colors(0xff123456, 0xff000000);
            info.add_child(Rc::new(RefCell::new(win)));
        }
        let mut hud = Hud::default();
        hud.read_observer_stats(&info, &str::to_owned);
        assert_eq!(hud.delegated.len(), 2);
        assert!(
            hud.observer_stats
                .iter()
                .any(|l| l.id == 1 && l.text == "A & B" && l.color == 0x123456ff)
        );
        assert!(
            hud.observer_stats
                .iter()
                .any(|l| l.id == 2 && l.text == "0")
        );
        info.set_status(WindowStatus::HIDDEN);
        let mut hidden = Hud::default();
        hidden.read_observer_stats(&info, &str::to_owned);
        assert!(hidden.delegated.is_empty());
    }
}

#[cfg(test)]
#[test]
#[ignore = "requires the mounted retail WindowZH.big"]
fn observer_stats_retail_projection_owns_only_the_nine_visible_text_slots() {
    use game_client::gui::{game_window::WindowEventEffects, window_manager::WindowManager};
    crate::game_logic::ensure_world_ambient();
    let mut files = crate::assets::archive::ArchiveFileSystem::new();
    files.set_local_search_roots(Vec::new());
    files
        .load_big_file(crate::fixture_content::retail_zero_hour_big_archive(
            "WindowZH.big",
        ))
        .unwrap();
    let path = files
        .list_all_files()
        .into_iter()
        .find(|name| {
            name.rsplit(['/', '\\'])
                .next()
                .unwrap()
                .eq_ignore_ascii_case("ControlBar.wnd")
        })
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("ControlBar.wnd");
    std::fs::write(&script, files.open_file_sync(&path).unwrap()).unwrap();
    let mut manager = WindowManager::new();
    let (layout, _) = WindowEventEffects::with_standalone(|effects| {
        manager
            .create_layout_with_windows(script.to_str().unwrap(), effects)
            .unwrap()
    });
    layout.borrow().hide(&mut manager, false);
    let info = manager
        .find_window_by_name("ControlBar.wnd:ObserverPlayerInfoWindow")
        .unwrap();
    info.borrow_mut().show().unwrap();
    let mut expected = Vec::new();
    for (name, value) in [
        ("PlayerName", "General"),
        ("ObsUnits", "Units"),
        ("ObsBuildings", "Buildings"),
        ("ObsUnitsKilled", "Units killed"),
        ("ObsUnitsLost", "Units lost"),
        ("NumberOfUnits", "57"),
        ("NumberOfBuildings", "13"),
        ("NumberOfUnitsKilled", "42"),
        ("NumberOfUnitsLost", "0"),
    ] {
        let handle = manager
            .find_window_by_name(&format!("ControlBar.wnd:StaticText{name}"))
            .unwrap();
        let mut win = handle.borrow_mut();
        win.set_text(value).unwrap();
        expected.push(win.get_id());
    }
    let mut hud = Hud::default();
    hud.read_observer_stats(&info.borrow(), &str::to_owned);
    hud.delegated.sort_unstable();
    expected.sort_unstable();
    assert_eq!(hud.delegated, expected);
    assert_eq!(
        hud.observer_stats
            .iter()
            .filter(|label| label.role == Role::Count)
            .count(),
        4
    );
}
