//! Loading-screen briefing panel and progress bars.
use super::*;

pub(super) fn has_bio_detail(value: &str) -> bool {
    let value = value.trim();
    !value.is_empty() && !["Unknown", "Not Applicable", "N/A"].iter()
        .any(|placeholder| value.eq_ignore_ascii_case(placeholder))
}

fn render_loading_map(map: &MapPreview, compact: bool) -> Option<gpui::AnyElement> {
    if (map.image.is_none() && map.positions.is_empty()) || map.width == 0 || map.height == 0 {
        return None;
    }
    let edge = if compact { 112. } else { 156. };
    let scale = edge / map.width.max(map.height) as f32;
    Some(div().relative().flex_shrink_0()
        .w(px(map.width as f32 * scale)).h(px(map.height as f32 * scale))
        .bg(rgb(0x0d2032)).border_1().border_color(rgb(0x54748c))
        .children(map.image.as_deref().map(|path| {
            img(path).absolute().inset_0().size_full().object_fit(ObjectFit::Fill)
        }))
        .children(map.positions.iter().map(|pin| {
            let diameter = if pin.occupied { if compact { 16. } else { 20. } } else { 8. };
            div().absolute()
                .left(gpui::relative(f32::from(pin.x_thousandths) / 1000.))
                .top(gpui::relative(f32::from(pin.y_thousandths) / 1000.))
                .ml(px(-diameter / 2.)).mt(px(-diameter / 2.)).size(px(diameter))
                .flex().items_center().justify_center().rounded_full()
                .bg(if pin.occupied { rgb(0xffd68c) } else { rgb(0x102338) })
                .border_1().border_color(if pin.occupied { rgb(0x101923) } else { rgb(0xc0dbed) })
                .text_color(rgb(0x101923)).font_weight(FontWeight::BOLD).text_xs()
                .shadow_sm().child(pin.text.clone())
        })).into_any_element())
}

pub(super) fn render_briefing(info: &LoadingBriefing, colors: &ColorTokens, compact: bool) -> gpui::AnyElement {
    if !info.battlefield.is_empty() {
        // Offline map admission is synchronous. The network transfer bar
        // would stay at zero for the entire briefing.
        let general = &info.commanders[0];
        let features: Vec<_> = general.strategy.lines().map(str::trim)
            .filter(|s| !s.is_empty()).map(str::to_owned).collect();
        return div().flex().flex_col().w_full().gap_4()
            .child(div().flex().items_center().gap_5().w_full()
                .children(render_loading_map(&info.map, compact))
                .child(div().flex().flex_col().min_w(px(0.)).flex_1().gap_2()
                    .child(div().text_xl().font_weight(FontWeight::BOLD)
                        .text_color(colors.foreground).truncate().child(info.battlefield.clone()))
                    .children(info.slots.values().filter(|slot| !slot.name.is_empty()).map(|slot| {
                        let mut side = slot.side.clone();
                        if !slot.team.is_empty() && !slot.team.eq_ignore_ascii_case("none") {
                            if !side.is_empty() { side.push_str("  ·  "); }
                            side.push_str(&slot.team);
                        }
                        div().flex().items_center().justify_between().gap_2().w_full()
                            .border_t_1().border_color(rgb(0x284057)).pt_2().text_sm()
                            .child(div().min_w(px(0.)).truncate().text_color(colors.foreground).child(slot.name.clone()))
                            .child(div().truncate().text_color(rgb(0xb2c9df)).child(side))
                    }))))
            .when(!features.is_empty(), |card| card.child(
                div().flex().items_center().gap_3().pt_3().border_t_1().border_color(rgb(0x284057))
                    .children(general.portrait.path.clone().map(|path| {
                        img(path).size(px(46.)).flex_shrink_0().object_fit(ObjectFit::Contain)
                    }))
                    .child(div().flex().flex_col().flex_1().min_w(px(0.)).gap_1()
                        .child(div().text_xs().font_weight(FontWeight::BOLD)
                            .text_color(rgb(0xffd68c)).child(general.name.clone()))
                        .child(div().w_full().flex().flex_wrap().gap_x_3().gap_y_1()
                            .text_sm().text_color(rgb(0xb2c9df))
                            .children(features.into_iter().map(|feature| div().child(feature)))))))
            .into_any_element();
    }
    let portraits = info.commanders.iter().filter(|p| **p != LoadPersona::default());
    let height = if compact { 56. } else { 78. };
    div().flex().flex_col().gap_3().w_full().flex_shrink_0()
        .child(div().flex().w_full().gap_3().items_center()
            .children(portraits.map(|general| {
                div().flex().flex_1().min_w(px(0.)).items_center().gap_3()
                    .children(general.portrait.path.clone().map(|path| {
                        img(path).size(px(height)).object_fit(ObjectFit::Cover).flex_shrink_0()
                    }))
                    .child(div().flex().flex_1().min_w(px(0.)).flex_col().gap_1()
                        .child(div().text_base().font_weight(FontWeight::BOLD)
                            .text_color(colors.foreground).child(general.name.clone()))
                        .when(has_bio_detail(&general.rank), |d| d.child(div().text_xs()
                            .text_color(colors.muted_foreground).child(general.rank.clone())))
                        .child(div().text_sm().text_color(rgb(0xffd68c)).child(general.strategy.clone())))
            }))
            .children(render_loading_map(&info.map, compact)))
        .children(info.slots.values().map(|slot| {
            let label = [&slot.name, &slot.side, &slot.team].into_iter()
                .filter(|s| !s.is_empty()).map(String::as_str).collect::<Vec<_>>().join("  ·  ");
            if let Some(percent) = slot.percent {
                render_progress(&label, percent, colors)
            } else {
                div().text_sm().text_color(colors.muted_foreground).child(label).into_any_element()
            }
        }))
        .into_any_element()
}

pub(crate) fn render_progress(label: &str, percent: u8, colors: &ColorTokens) -> gpui::AnyElement {
    let clamped = percent.min(100);
    div()
        .flex()
        .flex_col()
        .gap_2()
        .w_full()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(colors.foreground)
                        .child(SharedString::from(if label.is_empty() {
                            "Loading battlefield…".to_owned()
                        } else {
                            label.to_owned()
                        })),
                )
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(0xffd18b))
                        .child(SharedString::from(format!("{clamped}%"))),
                ),
        )
        .child(
            div()
                .h(px(10.))
                .w_full()
                .overflow_hidden()
                .rounded_sm()
                .border_1()
                .border_color(rgba(0x6287a799))
                .bg(rgba(0x0b1628ff))
                .p(px(2.))
                .child(
                    div()
                        .h_full()
                        .w(gpui::relative(f32::from(clamped) / 100.0))
                        .rounded_sm()
                        .bg(gpui::linear_gradient(
                            180., gpui::linear_color_stop(rgb(0xffda92), 0.),
                            gpui::linear_color_stop(rgb(0xdba553), 1.),
                        )),
                ),
        )
        .into_any_element()
}
