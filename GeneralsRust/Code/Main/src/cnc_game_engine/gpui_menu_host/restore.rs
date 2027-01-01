//! One restore belongs to the receiving window. The archive is decoded on
//! the game thread, so prepare the picture before that thread starts loading.
use crate::platform::MonotonicInstant as Instant;
use super::{CnCGameEngine, hud::gpui_image, save_browser::SaveCard};
use crate::gpui_menu::{MenuImage, SavePreview, match_clock};
use crate::save_load::AvailableGameInfo;
use game_client::gui::load_screen::LoadScreenInitContext;
use gpui_kit::{
    AnyElement, FontWeight, ObjectFit, RenderImage, Window, div, img, linear_color_stop,
    linear_gradient, prelude::*, px, rgb, rgba,
};
use std::{
    path::Path,
    sync::Arc,
    time::Duration,
};

enum Phase {
    Queued(Instant),
    Painted,
    Loading,
    Accepted,
}

pub(in crate::cnc_game_engine) struct Restore {
    slot: String,
    /// Only a confirmed PopupSaveLoad request owns a QuitMenu and input receipt.
    pub(in crate::cnc_game_engine) popup_confirmation: Option<bool>,
    preview: SavePreview,
    image: Option<Arc<RenderImage>>,
    is_map: bool,
    phase: Phase,
    roster: Vec<String>,
}

fn picture(path: &Path) -> Option<Arc<RenderImage>> {
    let mut reader = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(64 << 20);
    reader.limits(limits);
    Some(gpui_image(reader.decode().ok()?))
}

impl CnCGameEngine {
    pub(in crate::cnc_game_engine) fn queue_gpui_restore(
        &mut self,
        slot: &str,
        popup_confirmation: Option<bool>,
    ) -> bool {
        let Some(host) = self.application.gpui_menu.as_mut() else {
            return false;
        };
        // The WND callback has already resolved the real slot. Never look it
        // up again by gallery index or let a double-click replace the request.
        if host.restore.is_none() {
            let preview = self
                .saves.save_file_manager
                .get_save_info(slot)
                .ok()
                .map(|save_info| {
                    SaveCard::new(
                        AvailableGameInfo {
                            filename: slot.to_owned(),
                            save_info,
                        },
                        self.saves.save_file_manager.get_save_path(slot),
                        &self.control.game_client,
                    )
                    .preview
                })
                .unwrap_or_default();
            let mut restore = Restore::new(slot.to_owned(), preview, Instant::now());
            if restore.image.is_none()
                && let Some(path) = super::save_map_path(&restore.preview.map_source)
                && let Some(map) = super::map_thumbnail(
                    &path,
                    &self.game_logic.services.world_services,
                    &self.application.application_assets,
                )
            {
                restore.image = Some(gpui_image(map));
                restore.is_map = true;
            }
            restore.popup_confirmation = popup_confirmation;
            host.restore = Some(restore);
        }
        true
    }
}

impl Restore {
    fn new(slot: String, preview: SavePreview, now: Instant) -> Self {
        let image = preview.image.as_ref().and_then(|image| match image {
            MenuImage::Pixels(image) => Some(image.clone()),
            MenuImage::File(path) => picture(path),
        });
        Self {
            slot,
            popup_confirmation: None,
            preview,
            image,
            is_map: false,
            phase: Phase::Queued(now),
            roster: Vec::new(),
        }
    }

    pub(in crate::cnc_game_engine) fn loading(&self) -> bool {
        matches!(self.phase, Phase::Loading)
    }

    pub(in crate::cnc_game_engine) fn waiting(&self) -> bool {
        matches!(self.phase, Phase::Queued(_) | Phase::Painted)
    }

    pub(in crate::cnc_game_engine) fn begin(&mut self, now: Instant) -> Option<String> {
        // AppKit may stop delivering paints while the window is occluded.
        match self.phase {
            Phase::Queued(at) if now.duration_since(at) >= Duration::from_millis(150) => {}
            Phase::Painted => {}
            _ => return None,
        }
        self.phase = Phase::Loading;
        Some(self.slot.clone())
    }

    pub(in crate::cnc_game_engine) fn accept(&mut self, context: &LoadScreenInitContext) {
        if !self.loading() {
            return;
        }
        self.roster = context
            .slots
            .iter()
            .filter(|slot| slot.visible)
            .map(|slot| {
                let mut fields = vec![slot.player_name.clone(), slot.side_name.clone()];
                if slot.team_number >= 0 {
                    fields.push(format!("Team {}", slot.team_number + 1));
                }
                fields.retain(|s| !s.trim().is_empty());
                fields.join("  ·  ")
            })
            .filter(|line| !line.is_empty())
            .collect();
        self.phase = Phase::Accepted;
    }

    pub(in crate::cnc_game_engine) fn accepted(&self) -> bool {
        matches!(self.phase, Phase::Accepted)
    }

    pub(in crate::cnc_game_engine) fn retire(self, window: &mut Window) {
        if let Some(image) = self.image {
            let _ = window.drop_image(image);
        }
    }

    pub(in crate::cnc_game_engine) fn render(&mut self, window: &Window) -> AnyElement {
        if matches!(self.phase, Phase::Queued(_)) {
            self.phase = Phase::Painted;
        }
        let compact = f32::from(window.viewport_size().width) < 700.
            || f32::from(window.viewport_size().height) < 540.;
        let mut details = vec![self.preview.faction.clone(), self.preview.mode.clone()];
        if let Some(elapsed) = self.preview.elapsed {
            details.push(match_clock(elapsed));
        }
        details.retain(|s| !s.trim().is_empty());
        let title = if self.preview.map.trim().is_empty() {
            "Saved game".to_owned()
        } else {
            self.preview.map.clone()
        };
        let message = if self.accepted() {
            "GAME RESTORED"
        } else {
            "RESTORING SAVED GAME"
        };
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(rgb(0x0c1e32))
            .children(self.image.as_ref().filter(|_| !self.is_map).map(|image| {
                img(image.clone())
                    .absolute()
                    .inset_0()
                    .size_full()
                    .object_fit(ObjectFit::Cover)
            }))
            .child(div().absolute().inset_0().bg(linear_gradient(
                180.,
                linear_color_stop(rgba(0x06122330), 0.10),
                linear_color_stop(rgba(0x030b16fa), 1.),
            )))
            .child(
                div()
                    .relative()
                    .size_full()
                    .flex()
                    .flex_col()
                    .justify_end()
                    .p(px(if compact { 22. } else { 48. }))
                    .gap_3()
                    .children(self.image.as_ref().filter(|_| self.is_map).map(|image| {
                        div()
                            .size(px(if compact { 108. } else { 172. }))
                            .border_1()
                            .border_color(rgb(0x7794a9))
                            .p_1()
                            .child(
                                img(image.clone())
                                    .size_full()
                                    .object_fit(ObjectFit::Contain),
                            )
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().w(px(26.)).h(px(2.)).bg(rgb(0xffce76)))
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .text_xs()
                                    .text_color(rgb(0xffd58c))
                                    .child(message),
                            ),
                    )
                    .child(
                        div()
                            .when(!compact, |d| d.max_w(gpui_kit::relative(0.47)))
                            .text_size(px(if compact { 25. } else { 36. }))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(0xf4f8ff))
                            .truncate()
                            .child(title),
                    )
                    .when(!details.is_empty(), |el| {
                        el.child(
                            div()
                                .text_base()
                                .text_color(rgb(0xdce7f4))
                                .truncate()
                                .child(details.join("   ·   ")),
                        )
                    })
                    .when(!self.roster.is_empty(), |el| {
                        el.child(
                            div()
                                .absolute()
                                .when(compact, |d| d.top(px(16.)).right(px(22.)))
                                .when(!compact, |d| d.bottom(px(48.)).right(px(48.)))
                                .max_w(gpui_kit::relative(0.44))
                                .bg(rgba(0x04101cba))
                                .border_l_1()
                                .border_color(rgb(0x7794a9))
                                .py_2()
                                .px_3()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .max_h(px(216.))
                                .overflow_hidden()
                                .children(self.roster.iter().map(|row| {
                                    div()
                                        .text_sm()
                                        .truncate()
                                        .text_color(rgb(0xc7d7ea))
                                        .child(row.clone())
                                })),
                        )
                    }),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn older_saves_use_only_local_map_art() {
        use super::super::save_map_path;
        for path in ["Alpine", "Alpine.map", r"Maps\Alpine", r"Maps\Alpine\Alpine.map"] {
            assert_eq!(
                save_map_path(path).as_deref(),
                Some("Maps/Alpine/Alpine.map")
            );
        }
        for path in [
            "",
            "../foo",
            "/tmp/wrong.map",
            "Maps/../bad.map",
            "Maps/other.txt",
        ] {
            assert!(save_map_path(path).is_none());
        }
    }

    #[test]
    fn restore_uses_only_the_accepted_visible_roster() {
        use game_client::gui::load_screen::LoadScreenSlotInitContext;
        let now = Instant::now();
        let mut r = Restore::new("slot".into(), SavePreview::default(), now);
        let slot = |id, visible, team_number, name: &str| LoadScreenSlotInitContext {
            player_id: id,
            player_name: name.into(),
            side_name: "Random".into(),
            team_number,
            apparent_color: None,
            apparent_text_color: None,
            is_ai: id != 0,
            has_map: true,
            visible,
        };
        let context = LoadScreenInitContext {
            slots: vec![
                slot(0, true, 0, "Player"),
                slot(1, false, 1, "Hidden"),
                slot(2, true, -1, "Medium Army"),
            ],
            ..LoadScreenInitContext::default()
        };
        r.accept(&context);
        assert!(!r.accepted());
        r.begin(now + Duration::from_secs(1)).unwrap();
        r.accept(&context);
        assert_eq!(
            r.roster,
            ["Player  ·  Random  ·  Team 1", "Medium Army  ·  Random"]
        );
    }

    #[test]
    fn restore_waits_for_paint_and_consumes_the_slot_once_even_if_occluded() {
        let now = Instant::now();
        let mut r = Restore::new("selected".into(), SavePreview::default(), now);
        assert!(r.begin(now).is_none());
        r.phase = Phase::Painted;
        assert_eq!(r.begin(now).as_deref(), Some("selected"));
        assert!(r.begin(now + Duration::from_secs(1)).is_none());
        r.accept(&LoadScreenInitContext::default());
        assert!(r.accepted());
        assert!(!r.waiting());
        let mut hidden = Restore::new("quicksave".into(), SavePreview::default(), now);
        assert_eq!(
            hidden.begin(now + Duration::from_millis(150)).as_deref(),
            Some("quicksave")
        );
    }
}
