//! W3DGameWindow.cpp::W3DGameWinDefaultDraw for the image-only USER leaves
//! in ControlBar.wnd. Controls stay in their original slots, including the
//! experience grille above the independently painted rank meter.
use super::*;
use game_engine::common::ini::{
    ini_control_bar_scheme::ControlBarSchemeManager, ini_mapped_image::ICoord2D,
};

impl Hud {
    // W3DControlBar.cpp:612-659. Both callbacks measure the *background*
    // marker, even while the bar slides. The foreground has its own base.
    pub(super) fn read_frame_art(
        &mut self,
        windows: &game_client::gui::window_manager::WindowManager,
        scheme: &ControlBarSchemeManager,
        resolve: &mut impl FnMut(&str) -> Option<Artwork>,
    ) {
        if !scheme.marker_base_captured() || scheme.get_active_scheme().is_none() {
            return;
        }
        let Some(background) = windows.find_window_by_name("ControlBar.wnd:BackgroundMarker")
        else {
            return;
        };
        let position = background.borrow().get_screen_position();
        let foreground = windows.find_window_by_name("ControlBar.wnd:ForegroundMarker");
        for (marker, base, front) in [
            (Some(background), scheme.get_background_marker_pos(), false),
            (foreground, scheme.get_foreground_marker_pos(), true),
        ] {
            let Some(marker) = marker else { continue };
            let marker = marker.borrow();
            if marker.is_hidden()
                || marker
                    .get_status()
                    .intersects(WindowStatus::SEE_THRU | WindowStatus::BORDER)
                || !marker.children().is_empty()
                || marker.instance_data().video_buffer.is_some()
            {
                continue;
            }
            let id = marker.get_id();
            let offset = ICoord2D {
                x: position.0 - base.x,
                y: position.1 - base.y,
            };
            let start = self.scheme_images.len();
            let mut ready = true;
            let mut tile = |name: &str, x: i32, y: i32, right: i32, bottom: i32| {
                if right <= x || bottom <= y {
                    return;
                }
                if let Some(art) = resolve(name) {
                    self.scheme_images.push(SchemeImage {
                        id,
                        art,
                        bounds: Rect(x, y, right - x, bottom - y),
                    });
                } else {
                    ready = false;
                }
            };
            // Reuse the same INI layer order and endpoint rounding as WND.
            if front {
                scheme.draw_foreground_with(offset, &mut tile);
            } else {
                scheme.draw_background_with(offset, &mut tile);
            }
            // During atlas warm-up, never replace an entire layer with a
            // partially decoded one. The two markers can become ready independently.
            if ready && self.scheme_images.len() > start {
                self.delegated.push(id);
            } else {
                self.scheme_images.truncate(start);
            }
        }
    }
}

#[derive(PartialEq)]
pub(super) struct SchemeImage {
    pub(super) id: i32,
    bounds: Rect,
    art: Artwork,
}

impl SchemeImage {
    pub(super) fn read(
        win: &GameWindow,
        resolve: &mut impl FnMut(&str) -> Option<Artwork>,
    ) -> Option<Self> {
        let data = win.instance_data();
        let status = win.get_status();
        let mut bounds = Rect::from_window(win);
        if !matches!(win.widget(), Some(WindowWidget::User))
            || !status.contains(WindowStatus::IMAGE)
            || status.intersects(WindowStatus::SEE_THRU | WindowStatus::BORDER)
            || bounds.2 <= 0
            || bounds.3 <= 0
            || data.video_buffer.is_some()
            || !win.children().is_empty()
        {
            return None;
        }
        // ControlBarScheme.cpp:476 and the observer callback replace the
        // authored image at runtime. Read that slot again after each change.
        let bank = if !win.is_enabled() || data.state.contains(WindowState::DISABLED) {
            &data.disabled_draw_data
        } else if data.state.contains(WindowState::HILITED) {
            &data.hilite_draw_data
        } else {
            &data.enabled_draw_data
        };
        let image = bank.first()?.image.as_ref()?;
        bounds.0 += data.image_offset.x;
        bounds.1 += data.image_offset.y;
        Some(Self {
            id: win.get_id(),
            bounds,
            art: resolve(&image.name)?,
        })
    }

    // Keep the faction art clear of the four statistics and leave the
    // original Back button and all WND coordinates untouched.
    pub(super) fn fit_above_back(&mut self, back: &Rect) {
        let available = back.1 - self.bounds.1;
        if available <= 0 || back.2 <= 0 {
            return;
        }
        let height = (back.2 * self.bounds.3 / self.bounds.2).min(available);
        if height > 0 {
            self.bounds = Rect(
                back.0,
                self.bounds.1 + (available - height) / 2,
                back.2,
                height,
            );
        }
    }

    pub(super) fn paint(&self, layer: Div, sx: f32, sy: f32) -> Div {
        let aspect = self.bounds.2 as f32 * sx / (self.bounds.3 as f32 * sy);
        layer.child(
            self.bounds.layer(sx, sy).child(
                img(self.art.clone())
                    .absolute()
                    .inset_0()
                    .size_full()
                    .aspect_ratio(aspect)
                    .object_fit(ObjectFit::Fill),
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_client::gui::game_window::{Image, WindowEventEffects};
    use std::{cell::RefCell, rc::Rc};

    fn image(name: &str) -> Image {
        Image {
            name: name.into(),
            width: 21,
            height: 107,
        }
    }

    fn foreground() -> GameWindow {
        let mut win = GameWindow::new();
        win.set_name("ControlBar.wnd:ExpBarForeground");
        win.set_id(96);
        win.set_status_exact(WindowStatus::ENABLED | WindowStatus::IMAGE);
        win.set_widget(WindowWidget::User);
        win.set_position(766, 484).unwrap();
        WindowEventEffects::with_standalone(|effects| {
            win.set_size(21, 107, effects).unwrap();
        });
        win.set_enabled_image(0, image("SNExpBar")).unwrap();
        win
    }

    #[test]
    fn scheme_image_observer_flag_fits_above_back_and_clear_of_counts() {
        let mut flag = SchemeImage {
            id: 7,
            bounds: Rect(320, 496, 160, 96),
            art: gpui_image(image::DynamicImage::new_rgba8(8, 8)),
        };
        flag.fit_above_back(&Rect(532, 567, 66, 23));
        assert_eq!(flag.bounds, Rect(532, 512, 66, 39));
    }

    #[test]
    fn scheme_image_uses_live_faction_grille_and_offsets_only_the_artwork() {
        let mut win = foreground();
        win.instance_data_mut().image_offset.x = -2;
        win.instance_data_mut().image_offset.y = 3;
        for name in ["SNExpBar", "SAExpBar", "SUExpBar"] {
            win.set_enabled_image(0, image(name)).unwrap();
            let mut hud = Hud::default();
            hud.visit(&win, &str::to_owned, &mut |key| {
                assert_eq!(key, name);
                Some(gpui_image(image::DynamicImage::new_rgba8(21, 107)))
            });
            assert_eq!(hud.delegated, [96]);
            assert_eq!(hud.scheme_images[0].bounds, Rect(764, 487, 21, 107));
            assert_eq!(win.get_screen_position(), (766, 484));
        }
    }

    #[test]
    fn scheme_image_replay_art_uses_state_bank_and_preserves_wnd_fallback() {
        for name in [
            "ControlBar.wnd:WinFlag",
            "ControlBar.wnd:WinGeneralPortrait",
        ] {
            let mut win = foreground();
            win.set_name(name);
            let mut hud = Hud::default();
            hud.visit(&win, &str::to_owned, &mut |_| None);
            assert!(hud.delegated.is_empty());
            win.instance_data_mut().state.insert(WindowState::HILITED);
            hud.visit(&win, &str::to_owned, &mut |_| panic!("empty bank"));
            assert!(hud.delegated.is_empty());
            win.instance_data_mut().hilite_draw_data[0].image = Some(image("Highlight"));
            hud.visit(&win, &str::to_owned, &mut |key| {
                assert_eq!(key, "Highlight");
                Some(gpui_image(image::DynamicImage::new_rgba8(21, 107)))
            });
            assert_eq!(hud.delegated, [96]);
            win.add_child(Rc::new(RefCell::new(GameWindow::new())));
            assert!(SchemeImage::read(&win, &mut |_| panic!("child owns its draw")).is_none());
        }
    }

    #[test]
    fn frame_art_follows_background_anchor_and_preserves_each_layer_atomically() {
        use game_client::gui::window_manager::WindowManager;
        use game_engine::common::ini::ini_control_bar_scheme::SchemeImage as Tile;
        let mut scheme = ControlBarSchemeManager::new();
        scheme.new_control_bar_scheme("Test".into());
        scheme.set_active_scheme("Test".into()).unwrap();
        scheme.set_multiplier(1.5, 2.);
        for (name, layer) in [("rim", 0), ("panel", 3), ("screen", 5), ("glass", 2)] {
            scheme.add_scheme_image(Tile {
                image_name: name.into(),
                position: ICoord2D { x: 1, y: 7 },
                size: ICoord2D { x: 3, y: 6 },
                layer,
            });
        }
        let mut windows = WindowManager::new();
        let (background, foreground) = WindowEventEffects::with_standalone(|effects| {
            let back = windows.create_window(None, 11, 50, 4, 4, effects).unwrap();
            let front = windows.create_window(None, 12, 20, 4, 4, effects).unwrap();
            back.borrow_mut()
                .set_name("ControlBar.wnd:BackgroundMarker");
            front
                .borrow_mut()
                .set_name("ControlBar.wnd:ForegroundMarker");
            (back, front)
        });
        let ids = [background.borrow().get_id(), foreground.borrow().get_id()];
        let mut hud = Hud::default();
        hud.read_frame_art(&windows, &scheme, &mut |_| panic!("uncaptured marker"));
        scheme.capture_marker_base_once(10, 30);
        let mut names = Vec::new();
        let icon = gpui_image(image::DynamicImage::new_rgba8(4, 4));
        hud.read_frame_art(&windows, &scheme, &mut |name| {
            names.push(name.to_owned());
            Some(icon.clone())
        });
        assert_eq!(names, ["screen", "panel", "glass", "rim"]);
        assert_eq!(hud.delegated, ids);
        assert_eq!(hud.scheme_images.len(), 4);
        assert!(
            hud.scheme_images
                .iter()
                .all(|tile| tile.bounds == Rect(2, 34, 5, 12))
        );
        background.borrow_mut().set_position(10, 40).unwrap();
        let mut hud = Hud::default();
        hud.read_frame_art(&windows, &scheme, &mut |name| {
            (name != "panel").then(|| icon.clone())
        });
        assert_eq!(hud.delegated, [ids[1]]);
        assert_eq!(hud.scheme_images.len(), 2);
        assert!(
            hud.scheme_images
                .iter()
                .all(|tile| tile.id == ids[1] && tile.bounds == Rect(1, 24, 5, 12))
        );
    }
}
