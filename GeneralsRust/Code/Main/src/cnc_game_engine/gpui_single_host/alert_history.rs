//! The recent damage list and lost-site guides never issue build orders.
//! Rebuild arms the regular placement tool, preserving checks and cancellation.
use super::*;
use crate::game_logic::ObjectId;
use game_engine::common::game_common::LOGICFRAMES_PER_SECOND;
use gpui::{FontWeight, PathBuilder, canvas, point};

impl CnCGameEngine {
    fn can_inspect_alerts(&self) -> bool {
        self.native_bar_visible()
            && self.modern_production_enabled()
            && self.lookat_input_enabled()
            && !self.control.game_client.diplomacy().is_active()
            && !self.control.control_bar.get_science_state().is_visible
            && self.orders.pending_map_command.is_none()
            && self.orders.pending_structure_placement.is_none()
            && !self
                .control.game_client
                .in_game_ui_subsystem()
                .is_some_and(|ui| ui.is_in_attack_move_to_mode())
    }

    pub(in crate::cnc_game_engine) fn toggle_alert_history(&mut self) {
        if self.can_inspect_alerts()
            && let Some(host) = self.application.gpui_menu.as_mut()
        {
            host.alert_history.open = !host.alert_history.open;
        }
    }

    fn visit_alert(&mut self, epoch: u64, target: ObjectId, rebuild: bool) {
        if epoch != self.render.host_direct_visual_world_epoch || !self.can_inspect_alerts() {
            return;
        }
        let Some(frame) = self.last_presentation_frame.as_deref() else {
            return;
        };
        let Some(history) = self
            .application.gpui_menu
            .as_ref()
            .map(|h| &h.alert_history)
            .filter(|h| h.open && h.current(epoch, frame))
        else {
            return;
        };
        let Some(entry) = history.entries.iter().find(|e| e.target == target) else {
            return;
        };
        let position = entry.position;
        if rebuild {
            if !entry.building || !entry.lost {
                return;
            }
            let facing = entry.facing;
            let template = entry.template.clone();
            if !self.arm_planned_build(template, facing, position) {
                return;
            }
        }
        if let Some(host) = self.application.gpui_menu.as_mut() {
            host.alert_history.open = false;
            host.alert_history.rebuilding = rebuild.then_some(target);
        }
        self.modern_focus_group(position);
        if rebuild {
            self.sync_pending_structure_placement_cursor();
        }
    }
}

impl GeneralsGpuiHostView {
    pub(super) fn alert_history(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let engine = self.engine.as_ref()?;
        let history = &engine.application.gpui_menu.as_ref()?.alert_history;
        if !history.open && history.rebuilding.is_none() {
            return None;
        }
        let frame = engine.last_presentation_frame.as_deref()?;
        let epoch = engine.render.host_direct_visual_world_epoch;
        if !history.current(epoch, frame) || !engine.modern_production_enabled() {
            return None;
        }
        let show_list = history.open && engine.can_inspect_alerts() && !self.economy.open;
        let width = f32::from(window.viewport_size().width);
        let height = f32::from(window.viewport_size().height);
        let side = engine.side_layout(window);
        let panel_width = (width - side.map_or(0., |s| s.width) - 24.).min(310.);
        let room = height
            - side.map_or_else(
                || engine.control.control_bar.native_panel_height(width) + 42.,
                |_| 12.,
            )
            - 66.;
        if panel_width < 180. || room < 100. {
            return None;
        }
        let left = side.filter(|s| s.left).map_or(12., |s| s.width + 12.);
        let mut list = div()
            .id("combat-history")
            .flex()
            .flex_col()
            .min_h_0()
            .max_h(px(room - 40.))
            .overflow_y_scroll();
        let mut footprints = Vec::new();
        for entry in &history.entries {
            let target = entry.target;
            let rebuilding = history.rebuilding == Some(target)
                && engine
                    .orders.pending_structure_placement
                    .as_ref()
                    .is_some_and(|p| p.template == entry.template);
            if !show_list && !rebuilding {
                continue;
            }
            let rebuild = entry.building
                && entry.lost
                && !frame.objects.iter().any(|o| {
                    o.is_structure
                        && !o.construction.sold
                        && !o.destroyed
                        && frame.is_owned_by_local(o)
                        && o.template_name == entry.template
                        && o.position.distance_squared(entry.position) < 25.
                });
            if rebuild && let Some((major, minor)) = entry.footprint {
                let camera = engine.displayed_camera();
                let transform = camera.projection_matrix * engine.displayed_view_matrix();
                let (dw, dh) = camera.viewport.display_size();
                let (x, y, w, h) = camera.viewport.pixel_rect();
                let yaw = glam::Mat4::from_rotation_y(entry.facing);
                let corners = [
                    (-major, -minor),
                    (major, -minor),
                    (major, minor),
                    (-major, minor),
                ];
                let points = corners.map(|(a, b)| {
                    let mut p = entry.position + yaw.transform_vector3(glam::Vec3::new(a, 0., b));
                    p.y = engine.sample_presentation_height_under(p);
                    let q = transform * p.extend(1.);
                    if q.w <= 0. || !q.is_finite() {
                        return None;
                    }
                    Some(point(
                        px((x + w * 0.5 * (1. + q.x / q.w)) * width / dw as f32),
                        px((y + h * 0.5 * (1. - q.y / q.w)) * height / dh as f32),
                    ))
                });
                if let [Some(a), Some(b), Some(c), Some(d)] = points {
                    footprints.push([a, b, c, d, a]);
                }
            }
            if !show_list {
                continue;
            }
            let seconds = frame.frame.0.saturating_sub(entry.tick) / LOGICFRAMES_PER_SECOND;
            let state = if entry.lost { "Lost" } else { "Hit" };
            let row = div()
                .flex_none()
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .h(px(47.))
                .border_t_1()
                .border_color(rgba(0x324858ff))
                .child(
                    div()
                        .id(("visit-alert", target.0 as usize))
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .cursor_pointer()
                        .hover(|s| s.text_color(rgba(0xffd884ff)))
                        .child(
                            div()
                                .truncate()
                                .child(engine.hud_template_label(&entry.template)),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgba(if entry.lost { 0xffac77ff } else { 0x9abacfff }))
                                .child(format!("{state} · {seconds}s ago")),
                        )
                        .on_click(cx.listener(move |view, _, _, cx| {
                            if let Some(e) = view.engine.as_mut() {
                                e.visit_alert(epoch, target, false);
                            }
                            cx.notify();
                        })),
                )
                .when(rebuild, |d| {
                    d.child(
                        div()
                            .id(("rebuild-alert", target.0 as usize))
                            .cursor_pointer()
                            .text_xs()
                            .px_2()
                            .py_1()
                            .rounded_sm()
                            .bg(rgba(0x354552ff))
                            .text_color(rgba(0xffd884ff))
                            .hover(|s| s.bg(rgba(0x485f70ff)))
                            .child("Rebuild")
                            .on_click(cx.listener(move |view, _, _, cx| {
                                if let Some(e) = view.engine.as_mut() {
                                    e.visit_alert(epoch, target, true);
                                }
                                cx.notify();
                            })),
                    )
                });
            list = list.child(row);
        }
        if !show_list && footprints.is_empty() {
            return None;
        }
        if history.entries.is_empty() {
            list = list.child(
                div()
                    .px_3()
                    .py_2()
                    .text_color(rgba(0x9abacfff))
                    .child("No recent damage"),
            );
        }
        let mut layer = div().absolute().inset_0();
        if !footprints.is_empty() {
            layer = layer.child(
                canvas(
                    |_, _, _| (),
                    move |_, _, window, _| {
                        for points in footprints {
                            let mut path = PathBuilder::stroke(px(2.));
                            path.move_to(points[0]);
                            for p in &points[1..] {
                                path.line_to(*p);
                            }
                            if let Ok(path) = path.build() {
                                window.paint_path(path, rgba(0xffcf72e0));
                            }
                        }
                    },
                )
                .absolute()
                .inset_0(),
            );
        }
        if show_list {
            layer = layer.child(
                div()
                    .absolute()
                    .left(px(left))
                    .top(px(64.))
                    .w(px(panel_width))
                    .occlude()
                    .overflow_hidden()
                    .rounded_md()
                    .border_1()
                    .border_color(rgba(0x526e83ff))
                    .bg(rgba(0x081828f7))
                    .text_color(rgba(0xe4f0fbff))
                    .text_sm()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .h(px(38.))
                            .px_2()
                            .flex()
                            .items_center()
                            .justify_between()
                            .bg(rgba(0x193149ff))
                            .child(div().font_weight(FontWeight::BOLD).child("Recent damage"))
                            .child(
                                div()
                                    .id("close-alerts")
                                    .cursor_pointer()
                                    .px_2()
                                    .py_1()
                                    .text_xs()
                                    .hover(|s| s.text_color(rgba(0xffd884ff)))
                                    .child("Close")
                                    .on_click(cx.listener(|view, _, _, cx| {
                                        if let Some(h) =
                                            view.engine.as_mut().and_then(|e| e.application.gpui_menu.as_mut())
                                        {
                                            h.alert_history.open = false;
                                        }
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(list),
            );
        }
        Some(layer.into_any_element())
    }
}
