//! Offscreen damage alert preview card and click-to-focus handler.
use super::super::native_commands::HudTip;
use super::super::native_dock;
use super::*;
use gpui::FontWeight;

impl GeneralsGpuiHostView {
    pub(in super::super) fn native_damage(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let engine = self.engine.as_ref()?;
        let width = f32::from(window.viewport_size().width);
        let side = engine.side_layout(window);
        let screen_h = f32::from(window.viewport_size().height);
        let (left, usable, height) = if let Some(s) = side {
            (if s.left { s.width } else { 0. }, width - s.width, screen_h)
        } else {
            (
                0.,
                width,
                screen_h - engine.control.control_bar.native_panel_height(width) - native_dock::RAIL_H,
            )
        };
        let (x, y, glyph, opacity, position, target) =
            engine.native_damage_button(usable, height)?;
        let epoch = engine.render.host_direct_visual_world_epoch;
        let preview =
            if engine.modern_setting("ModernDamage", 1) == 1 && usable >= 360. && height >= 240. {
                self.radar.damage_preview(position, 146., 60.)
            } else {
                None
            };
        // Styled like the HUD tooltips: an alarm-red header band over dark
        // glass, the radar preview framed in the body and the victim's
        // health on the same segmented LED bar as the unit card.
        let mut alert = div()
            .id("hud-damage-alert")
            .absolute()
            .occlude()
            .flex()
            .cursor_pointer()
            .rounded(px(2.))
            .overflow_hidden()
            .border_1()
            .border_color(rgba(0xd4553aff))
            .shadow_lg()
            .opacity(opacity)
            .hover(|s| s.border_color(rgba(0xffb08aff)));
        alert = if let Some(map) = preview {
            let victim = target.and_then(|id| engine.presentation_ro(id));
            let card = alert
                .left(px(left + (x - 80.).clamp(8., usable - 168.)))
                .top(px((y - 60.).clamp(8., height - 128.)))
                .w(px(160.))
                .flex_col()
                .bg(rgba(0x061017f7))
                .child(
                    div()
                        .w_full()
                        .h(px(22.))
                        .px(px(8.))
                        .flex()
                        .items_center()
                        .justify_between()
                        .bg(gpui::linear_gradient(
                            180.,
                            gpui::linear_color_stop(rgba(0x9a2a16ff), 0.),
                            gpui::linear_color_stop(rgba(0x4e1009ff), 1.),
                        ))
                        .text_size(px(11.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgba(0xffe6dcff))
                        .child("UNDER ATTACK")
                        .child(div().text_size(px(15.)).line_height(px(16.)).child(glyph)),
                )
                .child(
                    div().p(px(4.)).pb(px(0.)).child(
                        div()
                            .overflow_hidden()
                            .border_1()
                            .border_color(rgba(0x000000ff))
                            .child(map),
                    ),
                );
            if let Some(unit) = victim {
                let name = engine.hud_template_label(&unit.template_name);
                let hp = (unit.health_current / unit.health_max.max(1.)).clamp(0., 1.);
                let tone = health_tone(hp);
                const SEGMENTS: usize = 16;
                card.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(6.))
                        .px(px(6.))
                        .pt(px(4.))
                        .text_size(px(11.))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgba(0xe8f4faff))
                                .child(name),
                        )
                        .child(
                            div()
                                .flex_none()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgba(tone))
                                .child(format!("{:.0}%", hp * 100.)),
                        ),
                )
                .child(
                    div()
                        .m(px(6.))
                        .mt(px(3.))
                        .h(px(7.))
                        .flex()
                        .gap(px(1.))
                        .p(px(1.))
                        .bg(rgba(0x03080bff))
                        .border_1()
                        .border_color(rgba(0x000000ff))
                        .children((0..SEGMENTS).map(|i| {
                            let lit = (i as f32 + 0.5) / SEGMENTS as f32 <= hp;
                            div()
                                .flex_1()
                                .h_full()
                                .bg(rgba(if lit { tone } else { 0x10231aff }))
                        })),
                )
            } else {
                // Keep the same hit area when the first victim dies or the
                // warning grows into a battle involving several units.
                card.child(
                    div()
                        .h(px(38.))
                        .px(px(7.))
                        .flex()
                        .flex_col()
                        .justify_center()
                        .text_size(px(11.))
                        .text_color(rgba(0xe8f4faff))
                        .child(if target.is_none() {
                            "Multiple targets"
                        } else {
                            "Last position"
                        })
                        .child(div().text_color(rgba(0xa4bbc6ff)).child("Click to focus")),
                )
            }
        } else {
            alert
                .left(px(left + x - 15.))
                .top(px(y - 15.))
                .size(px(30.))
                .items_center()
                .justify_center()
                .bg(gpui::linear_gradient(
                    180.,
                    gpui::linear_color_stop(rgba(0x9a2a16f7), 0.),
                    gpui::linear_color_stop(rgba(0x4e1009f7), 1.),
                ))
                .text_size(px(20.))
                .line_height(px(22.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgba(0xffe6dcff))
                .child(glyph)
        };
        if !engine.receiving_tooltips_disabled() {
            alert = alert.tooltip(|_, cx| {
                cx.new(|_| {
                    HudTip::new(
                        "Under attack".into(),
                        "Jump to this location without changing selection.".into(),
                        "",
                    )
                })
                .into()
            });
        }
        Some(
            alert
                .on_click(cx.listener(move |view, _, _, cx| {
                    if let Some(e) = view.engine.as_mut()
                        && e.render.host_direct_visual_world_epoch == epoch
                        && e.modern_production_enabled()
                        && e.native_bar_visible()
                    {
                        e.modern_focus_group(position);
                        cx.notify();
                    }
                }))
                .into_any_element(),
        )
    }
}
