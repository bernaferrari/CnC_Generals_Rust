//! Live window-resize layout scaling with per-window reference rectangles.
use super::*;

// WND scales layouts at creation. Keep a per-window reference rectangle across
// live resizes so rounding hundreds of intermediate macOS sizes cannot drift.
// A script or animation moving a control establishes a new reference.
#[derive(Default)]
pub(super) struct WindowLayoutScale {
    rects: std::collections::HashMap<usize, LayoutReference>,
}

struct LayoutReference {
    window: std::rc::Weak<std::cell::RefCell<game_client::gui::GameWindow>>,
    original: [i32; 4],
    extent: (i32, i32),
    last: [i32; 4],
}

fn scaled_bounds(rect: [i32; 4], from: (i32, i32), to: (i32, i32)) -> [i32; 4] {
    let x = |v: i32| (f64::from(v) * f64::from(to.0) / f64::from(from.0)).round() as i32;
    let y = |v: i32| (f64::from(v) * f64::from(to.1) / f64::from(from.1)).round() as i32;
    let [left, top, width, height] = rect;
    [x(left), y(top), x(left + width) - x(left), y(top + height) - y(top)]
}

impl LayoutReference {
    fn update(&mut self, before: [i32; 4], from: (i32, i32), to: (i32, i32)) {
        if self.last != before {
            self.original = before;
            self.extent = from;
        }
        self.last = scaled_bounds(self.original, self.extent, to);
    }
}

impl WindowLayoutScale {
    pub(super) fn resize(&mut self, engine: &mut CnCGameEngine, to: (i32, i32)) {
        let owner = engine.control.game_client.window_manager_owner_ref();
        let from = owner.with_manager_ref(|manager| manager.screen_size());
        if from == to || from.0 <= 0 || from.1 <= 0 {
            return;
        }
        engine.restore_gpui_roster_layout();
        self.rects.retain(|_, entry| entry.window.strong_count() != 0);
        // Resize notifications (e.g. a list box updating its scrollbar) can
        // borrow the manager again. Snapshot the tree and release it first.
        let mut pending = engine.control.game_client.window_manager_owner().with_manager(|manager| {
            manager.set_screen_size(to.0, to.1);
            manager.get_window_list().to_vec()
        });
        let mut changes = Vec::new();
        while let Some(handle) = pending.pop() {
            let win = handle.borrow();
            pending.extend(win.children().iter().cloned());
            let (x, y) = win.get_position();
            let (w, h) = win.get_size();
            let before = [x, y, w, h];
            drop(win);
            let entry = self.rects.entry(std::rc::Rc::as_ptr(&handle) as usize)
                .or_insert_with(|| LayoutReference {
                    window: std::rc::Rc::downgrade(&handle),
                    original: before, extent: from, last: before,
                });
            entry.update(before, from, to);
            if entry.last != before {
                changes.push((handle, entry.last));
            }
        }
        let facts = engine.receiving_menu_world_facts();
        engine.control.game_client.with_window_and_control_bar_effects(Some(facts), |effects, _| {
            // Composite controls get the final say over their child layout.
            for (handle, [left, top, width, height]) in changes.into_iter().rev() {
                let mut win = handle.borrow_mut();
                if win.get_position() != (left, top) {
                    let _ = win.set_position(left, top);
                }
                if win.get_size() != (width, height) {
                    let _ = win.set_size(width, height, effects);
                }
            }
        });
        engine.control.game_client.window_manager_owner_ref().with_manager_ref(|manager| {
            gamelogic::system::engine_stores::with_world_services(&engine.game_logic.services.world_services, || {
                engine.control.control_bar.resize_control_bar_display(manager, from);
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_resizes_preserve_authored_edges_and_accept_script_moves() {
        let rect = [7, 641, 113, 39];
        let mut layout = LayoutReference {
            window: std::rc::Weak::new(), original: rect, extent: (1280, 800), last: rect,
        };
        let mut from = layout.extent;
        for width in (860..=1280).rev().chain(860..=1280) {
            let to = (width, 800);
            layout.update(layout.last, from, to);
            from = to;
        }
        assert_eq!(layout.last, rect);
        let moved = [7, 720, 113, 39];
        layout.update(moved, from, (2560, 1600));
        assert_eq!(layout.last, [14, 1440, 226, 78]);
    }

    #[test]
    fn hud_edges_follow_window_fullscreen_and_retina_sizes() {
        let original = (1280, 800);
        for size in [(860, 600), (2560, 1440), (3840, 2160), original] {
            let left = scaled_bounds([0, 640, 311, 160], original, size);
            let right = scaled_bounds([311, 640, 969, 160], original, size);
            assert_eq!(left[0] + left[2], right[0]);
            assert_eq!(right[0] + right[2], size.0);
            assert_eq!(right[1] + right[3], size.1);
        }
    }
}
