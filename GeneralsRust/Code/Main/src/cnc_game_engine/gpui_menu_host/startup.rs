//! GPUI owns startup before the retail shell or its controls exist.
use super::{CnCGameEngine, decode_menu_page, hud::gpui_image};
use gpui_kit::{
    Div, FontWeight, ObjectFit, RenderImage, Window, div, img, linear_color_stop, linear_gradient,
    prelude::*, px, relative, rgb, rgba,
};
use std::sync::Arc;

fn load_page(page: image::DynamicImage) -> image::DynamicImage {
    // LoadPageHuge occupies 800x600 in the top left of a 1024px atlas.
    // Keep the full picture for loose non-atlas replacements.
    let w = page.width();
    if w == page.height() && w >= 256 {
        page.crop_imm(0, 0, w * 800 / 1024, w * 600 / 1024)
    } else {
        page
    }
}

impl CnCGameEngine {
    pub(in crate::cnc_game_engine) fn startup_art(&self) -> Option<Arc<RenderImage>> {
        decode_menu_page("loadpageuserinterface.tga", &self.application.application_assets)
            .map(load_page)
            .map(gpui_image)
    }

    pub(in crate::cnc_game_engine) fn startup_screen(
        &self,
        window: &Window,
        art: Option<Arc<RenderImage>>,
    ) -> Div {
        let viewport = window.viewport_size();
        let width = f32::from(viewport.width).max(1.);
        let height = f32::from(viewport.height).max(1.);
        let unit = (height / 650.).min(width / 850.).clamp(0.75, 1.6);
        let fraction = self.startup.last_reported_progress.clamp(0., 1.);
        let progress = (fraction * 100.).round() as u8;
        let notice = self.control.game_client.host_startup_notice();
        let mut stage = div()
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(rgb(0x050b16));
        if let Some(art) = art {
            // Overscan past the old 4:3 frame and keep the title clear of
            // the footer. Limit the crop on ultrawide displays.
            let w = (width * 1.12).min(height * 2.15);
            let h = w * 0.75;
            let x = (width - w) * 0.5;
            let y = (height * 0.42 - h * 0.46).min(0.);
            stage = stage.child(
                img(art)
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(w))
                    .h(px(h))
                    .object_fit(ObjectFit::Contain),
            );
            if x > -0.04 * width {
                for (angle, left) in [(90., x), (270., x + w * 0.79)] {
                    stage = stage.child(
                        div()
                            .absolute()
                            .left(px(left))
                            .top_0()
                            .w(px(w * 0.21))
                            .h_full()
                            .bg(linear_gradient(
                                angle,
                                linear_color_stop(rgb(0x050b16), 0.),
                                linear_color_stop(rgba(0x050b1600), 1.),
                            )),
                    );
                }
            }
        } else {
            stage = stage.child(
                div()
                    .absolute()
                    .inset_0()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .text_color(rgb(0xf9d18a))
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(32. * unit))
                    .child("GENERALS")
                    .child(
                        div()
                            .text_size(px(17. * unit))
                            .text_color(rgb(0xd6e5f2))
                            .child("ZERO HOUR"),
                    ),
            );
        }
        let track = div()
            .relative()
            .w_full()
            .h(px(4. * unit))
            .bg(rgba(0x8cabca52))
            .child(div().h_full().w(relative(fraction)).bg(linear_gradient(
                90.,
                linear_color_stop(rgb(0xd08a34), 0.),
                linear_color_stop(rgb(0xffdd8b), 1.),
            )));
        let status = match progress {
            0..=19 => "Initializing",
            20..=79 => "Loading assets",
            80..=98 => "Preparing battlefield",
            _ => "Ready",
        };
        let footer = div()
            .absolute()
            .bottom(px(36. * unit))
            .left(px(0.5 * width))
            .w(px((width * 0.74).min(760. * unit)))
            .ml(px(-0.5 * (width * 0.74).min(760. * unit)))
            .flex()
            .flex_col()
            .gap(px(10. * unit))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(15. * unit))
                    .text_color(rgb(0xeaf2fa))
                    .child(status)
                    .child(
                        div()
                            .text_color(rgb(0xffd687))
                            .child(format!("{progress}%")),
                    ),
            )
            .child(track)
            .children(notice.map(|text| {
                div()
                    .mt(px(6. * unit))
                    .text_size(px(12. * unit))
                    .text_center()
                    .text_color(rgb(0xc3cfdb))
                    .child(text.to_owned())
            }));
        stage
            .child(div().absolute().inset_0().bg(linear_gradient(
                180.,
                linear_color_stop(rgba(0x040b1600), 0.5),
                linear_color_stop(rgb(0x040b16), 0.91),
            )))
            .child(footer)
    }
}

#[test]
fn startup_extracts_title_art_without_atlas_padding() {
    use image::{DynamicImage, GenericImageView};
    for (w, h, out) in [
        (1024, 1024, (800, 600)),
        (2048, 2048, (1600, 1200)),
        (800, 600, (800, 600)),
    ] {
        assert_eq!(load_page(DynamicImage::new_rgb8(w, h)).dimensions(), out);
    }
}
