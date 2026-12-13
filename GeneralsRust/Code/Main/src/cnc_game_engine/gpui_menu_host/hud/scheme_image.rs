//! W3DGameWindow.cpp::W3DGameWinDefaultDraw for the image-only USER leaves
//! in ControlBar.wnd. Controls stay in their original slots, including the
//! experience grille above the independently painted rank meter.
use super::*;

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
}
