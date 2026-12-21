//! Control group status, nearby ungrouped squad expansion, and the HUD
//! control-group strip.
use super::super::native_commands::HudTip;
use super::super::native_dock::RAIL_H;
use super::*;
use crate::presentation_frame::PresentationFrame;
use gpui::{FontWeight, relative};

struct GroupStatus {
    count: usize,
    selected: bool,
    mean: f32,
    critical: usize,
    weakest: Option<(f32, glam::Vec3)>,
}

fn group_status(
    frame: &PresentationFrame,
    ids: &[crate::game_logic::ObjectId],
) -> Option<GroupStatus> {
    let mut status = GroupStatus {
        count: 0,
        selected: true,
        mean: 0.,
        critical: 0,
        weakest: None,
    };
    for id in ids {
        let Ok(i) = frame.objects.binary_search_by_key(&id.0, |o| o.id.0) else {
            continue;
        };
        let unit = &frame.objects[i];
        if unit.destroyed
            || unit.sold
            || unit.health_current <= 0.
            || !frame.is_owned_by_local(unit)
        {
            continue;
        }
        let fraction = (unit.health_current / unit.health_max.max(1.)).clamp(0., 1.);
        status.count += 1;
        status.mean += fraction;
        status.selected &= unit.selected;
        status.critical += usize::from(fraction < 0.25);
        // Garrisoned members still count, but their hidden positions are not
        // meaningful camera destinations. Keep the first member on ties.
        if unit.contained_by.is_none()
            && !unit.drawable_hidden
            && unit.position.is_finite()
            && status.weakest.is_none_or(|(low, _)| fraction < low)
        {
            status.weakest = Some((fraction, unit.position));
        }
    }
    if status.count == 0 {
        return None;
    }
    status.mean /= status.count as f32;
    status.selected &= status.count == frame.selected.len();
    Some(status)
}

fn suggested_slot(occupied: u16, exact_match: bool) -> Option<u8> {
    (1..=9)
        .chain([0])
        .find(|slot| !exact_match && occupied & (1 << slot) == 0)
}

fn visit_nearby(
    frame: &PresentationFrame,
    anchor: &crate::presentation_frame::RenderableObject,
    grouped: impl Fn(crate::game_logic::ObjectId) -> bool,
    mut visit: impl FnMut(f32, crate::game_logic::ObjectId),
) {
    use crate::game_logic::KindOf;
    use crate::presentation_frame::{PresentationObjectType, RenderableObject};
    let eligible = |o: &RenderableObject| {
        o.is_mobile
            && o.has_weapon
            && !o.is_structure
            && o.health_current > 0.
            && !o.sold
            && !o.destroyed
            && o.contained_by.is_none()
            && !o
                .kind_of
                .iter()
                .any(|k| matches!(k, KindOf::Dozer | KindOf::Worker | KindOf::Harvester))
            && frame.is_owned_by_local(o)
            && crate::unit_control::UnitControlSystem::presentation_is_selectable(o)
    };
    let air = |o: &RenderableObject| {
        o.object_type == PresentationObjectType::Aircraft || o.kind_of.contains(&KindOf::Aircraft)
    };
    if !eligible(anchor) {
        return;
    }
    let airborne = air(anchor);
    for o in &frame.objects {
        if o.selected || o.id == anchor.id {
            continue;
        }
        let delta = o.position - anchor.position;
        let distance = delta.x * delta.x + delta.z * delta.z;
        if distance <= 120. * 120. && eligible(o) && air(o) == airborne && !grouped(o.id) {
            visit(distance, o.id);
        }
    }
}

impl CnCGameEngine {
    // Expand around one fixed point. Repeated clicks must never flood-fill
    // through a chain of units into the next army.
    fn nearby_squad_additions(
        &self,
        mut visit: impl FnMut(f32, crate::game_logic::ObjectId),
    ) -> usize {
        let Some(frame) = self.last_presentation_frame.as_ref() else {
            return 0;
        };
        let Some(anchor) = frame
            .selected
            .first()
            .and_then(|id| self.presentation_ro(*id))
        else {
            return 0;
        };
        let Some(player) = self.game_logic.get_player(self.current_player_id) else {
            return 0;
        };
        let mut count = 0;
        visit_nearby(
            frame,
            anchor,
            |id| (0..10).any(|i| player.hotkey_squad(i).is_some_and(|ids| ids.contains(&id))),
            |distance, id| {
                count += 1;
                visit(distance, id);
            },
        );
        let limit = self.live_max_select_count();
        if limit > 0 {
            count.min((limit as usize).saturating_sub(frame.selected.len()))
        } else {
            count
        }
    }
}

pub(super) fn render_control_groups(
    engine: &CnCGameEngine,
    frame: &PresentationFrame,
    layout: &BarLayout,
    mut strip: gpui::Div,
    cx: &mut Context<GeneralsGpuiHostView>,
) -> gpui::Div {
    let Some(player) = engine.game_logic.get_player(engine.current_player_id) else {
        return strip;
    };
    let BarLayout {
        width,
        compact,
        tips,
        modern,
        side,
        console,
        dock,
        ..
    } = *layout;
    // On the bottom dock the groups sit in the command tab, left of
    // the money readout, and the selection actions to its right, on
    // the same line as the slots baked into the tab.
    let bottom = side.is_none();
    let tab_x = dock.tabs()[0][0];
    let [cash_x, band_y, cash_w, band_h] = dock.cash_slot();
    let rank_x = dock.rank_slot()[0];
    let lane = |d: gpui::Div, x0: f32, x1: f32| {
        d.absolute()
            .left(px(x0))
            .top(px(RAIL_H + band_y))
            .w(px((x1 - x0).max(0.)))
            .h(px(band_h))
            .overflow_hidden()
            .flex()
            .items_center()
            .gap(px(4.))
    };
    let mut groups = if bottom {
        lane(div(), tab_x + 16., cash_x - 10.)
    } else {
        div()
            .absolute()
            .left(px(
                side.map_or(0., |s| if s.left { s.width + 8. } else { 8. - s.x })
            ))
            .bottom(px(8.))
            .flex()
            .gap_1()
    };
    let mut extras = if bottom {
        lane(div(), cash_x + cash_w + 10., rank_x - 10.).justify_end()
    } else {
        div().flex().gap_1()
    };
    let mut extra_count = 0;
    let mut occupied = 0u16;
    let mut exact_match = false;
    for slot in (1..=9).chain([0]) {
        let Some(ids) = player.hotkey_squad(slot) else {
            continue;
        };
        let Some(status) = group_status(frame, ids) else {
            continue;
        };
        occupied |= 1 << slot;
        let selected = status.selected;
        let count = status.count;
        exact_match |= selected;
        let health = status.mean;
        let critical = modern && status.critical > 0;
        let warning = if critical {
            format!(" · {} below 25%", status.critical)
        } else {
            String::new()
        };
        let can_focus = modern && engine.modern_camera_enabled() && status.weakest.is_some();
        let epoch = engine.host_direct_visual_world_epoch;
        let hint = HudTip::new(
            format!("Group {slot}"),
            format!(
                "Strength ×{count} · {:.0}% average health{warning}\nCtrl+{slot} replaces · Shift+{slot} adds to selection{}",
                health * 100.,
                if modern {
                    format!("\nCtrl+Shift+{slot} adds units to the group")
                } else {
                    String::new()
                }
            ),
            if can_focus {
                "Right-click to view the weakest visible member"
            } else {
                "Double-tap the number to center"
            },
        );
        let cell_width = (width * 0.052 - 4.).clamp(30., 58.);
        let number = div()
            .font_weight(FontWeight::BOLD)
            .text_color(rgba(if critical {
                health_tone(0.)
            } else {
                0xffce80ff
            }))
            .child(if critical {
                format!("{slot}!")
            } else {
                slot.to_string()
            });
        let mut cell = div()
            .id(("hud-group", slot as usize))
            .cursor_pointer()
            .occlude()
            .flex();
        if bottom {
            // A glass key cut into the tab, styled like the slots:
            // gold when the group is the selection, cyan on hover.
            cell = cell
                .relative()
                .flex_none()
                .h_full()
                .min_w(px(38.))
                .px(px(7.))
                .items_center()
                .justify_center()
                .gap(px(4.))
                .rounded(px(2.))
                .border_1()
                .border_color(rgba(if selected { 0xffcf4aff } else { 0x000000e0 }))
                .bg(gpui::linear_gradient(
                    180.,
                    gpui::linear_color_stop(
                        rgba(if selected { 0x3b2f0cff } else { 0x10262fff }),
                        0.,
                    ),
                    gpui::linear_color_stop(rgba(0x050e14ff), 1.),
                ))
                .hover(|d| d.border_color(rgba(0x8fe3ffff)))
                .child(number.text_size(px(13.)))
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgba(0xb8d4e0ff))
                        .child(format!("×{count}")),
                );
        } else {
            cell = cell
                .flex_col()
                .w(px(cell_width))
                .overflow_hidden()
                .rounded(px(3.))
                .shadow_md()
                .border_1()
                .border_color(rgba(if selected { console.light } else { console.rim }))
                .bg(if selected {
                    steel(console.reflection, console.key)
                } else {
                    steel(console.key, console.recess)
                })
                .hover(move |d| d.bg(rgba(console.reflection)))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .px(px(if compact { 2. } else { 5. }))
                        .h(px(22.))
                        .text_size(px((cell_width * 0.31).clamp(10., 14.)))
                        .child(number)
                        .child(
                            div()
                                .text_size(px((cell_width * 0.27).clamp(9., 13.)))
                                .child(format!("×{count}")),
                        ),
                );
        }
        if modern && bottom {
            // Health as a hairline along the key's lower edge.
            cell = cell.child(
                div()
                    .absolute()
                    .left(px(3.))
                    .right(px(3.))
                    .bottom(px(2.))
                    .h(px(2.))
                    .bg(rgba(0x0b1a22ff))
                    .child(
                        div()
                            .h_full()
                            .w(relative(health.clamp(0., 1.)))
                            .bg(rgba(health_tone(health))),
                    ),
            );
        } else if modern {
            cell = cell.child(meter(health, health_tone(health)));
            if can_focus {
                cell = cell.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |view, _, _, cx| {
                        cx.stop_propagation();
                        if let Some(e) = view.engine.as_mut()
                            && e.host_direct_visual_world_epoch == epoch
                            && e.native_bar_visible()
                            && e.host_effective_input_enabled()
                            && e.modern_production_enabled()
                            && let Some(player) = e.game_logic.get_player(e.current_player_id)
                            && let Some(ids) = player.hotkey_squad(slot)
                            && let Some(frame) = e.last_presentation_frame.as_ref()
                            && let Some((_, pos)) = group_status(frame, ids).and_then(|s| s.weakest)
                        {
                            e.modern_focus_group(pos);
                            cx.notify();
                        }
                    }),
                );
            }
        }
        groups = groups.child(
            cell.when(tips, |d| {
                d.tooltip(move |_, cx| cx.new(|_| hint.clone()).into())
            })
            .on_click(cx.listener(move |view, _, _, cx| {
                if let Some(e) = view.engine.as_mut() {
                    e.handle_control_group_hotkey(slot);
                    cx.notify();
                }
            })),
        );
    }
    if modern
        && engine.pending_structure_placement.is_none()
        && !frame.selected.is_empty()
        && frame.selected.iter().all(|id| {
            engine.presentation_ro(*id).is_some_and(|o| {
                frame.is_owned_by_local(o) && !o.destroyed && !o.sold && o.health_current > 0.
            })
        })
    {
        let action = |id: &'static str, label: String, hint: HudTip| {
            let base = div()
                .id(id)
                .cursor_pointer()
                .occlude()
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .font_weight(FontWeight::SEMIBOLD);
            if bottom {
                base.h_full()
                    .px(px(8.))
                    .rounded(px(2.))
                    .border_1()
                    .border_color(rgba(0x000000e0))
                    .bg(gpui::linear_gradient(
                        180.,
                        gpui::linear_color_stop(rgba(0x10262fff), 0.),
                        gpui::linear_color_stop(rgba(0x050e14ff), 1.),
                    ))
                    .hover(|d| d.border_color(rgba(0x8fe3ffff)))
                    .text_size(px(11.))
                    .text_color(rgba(0x9fdcf0ff))
            } else {
                base.h(px(26.))
                    .px(px(8.))
                    .rounded(px(3.))
                    .border_1()
                    .border_color(rgba(console.rim))
                    .bg(steel(console.reflection, console.recess))
                    .shadow_md()
                    .hover(move |d| {
                        d.bg(steel(console.reflection, console.key))
                            .border_color(rgba(console.light))
                    })
                    .text_size(px(12.))
                    .text_color(rgba(console.light))
            }
            .child(label)
            .when(tips, |d| {
                d.tooltip(move |_, cx| cx.new(|_| hint.clone()).into())
            })
        };
        if let Some(slot) = suggested_slot(occupied, exact_match) {
            let hint = HudTip::new(
                format!("Create group {slot}"),
                format!("Save this selection with Ctrl+{slot}. Press {slot} to recall it."),
                "Ctrl + any number assigns that slot",
            );
            extra_count += 1;
            extras = extras.child(
                action("save-group", format!("+ Group {slot}"), hint).on_click(cx.listener(
                    move |view, _, _, cx| {
                        if let Some(e) = view.engine.as_mut()
                            && e.game_logic
                                .live_player_hotkey_squad_ids(e.current_player_id, slot)
                                .is_none_or(|ids| ids.is_empty())
                            && !e.ui_selected_ids(e.current_player_id).is_empty()
                        {
                            e.create_control_group(slot, false);
                            cx.notify();
                        }
                    },
                )),
            );
        }
        let nearby = engine.nearby_squad_additions(|_, _| {});
        if nearby > 0 {
            let hint = HudTip::new(
                "Expand selection".into(),
                "Add nearby ungrouped combat units. Ground and air stay separate.".into(),
                "Existing groups stay unchanged",
            );
            extra_count += 1;
            extras = extras.child(
                action("expand-group", format!("+ {nearby} nearby"), hint).on_click(cx.listener(
                    |view, _, _, cx| {
                        if let Some(e) = view.engine.as_mut() {
                            let mut ids = e.ui_selected_ids(e.current_player_id);
                            let mut more = Vec::new();
                            let count = e.nearby_squad_additions(|d, id| more.push((d, id)));
                            if count > 0 {
                                more.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.0.cmp(&b.1.0)));
                                ids.extend(more.into_iter().take(count).map(|(_, id)| id));
                                e.host_set_selection(e.current_player_id, ids);
                                cx.notify();
                            }
                        }
                    },
                )),
            );
        }
    }
    if extra_count > 0 && !bottom {
        groups = groups.child(extras);
        strip = strip.child(groups);
    } else {
        strip = strip.child(groups);
        if extra_count > 0 {
            strip = strip.child(extras);
        }
    }
    strip
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearby_only_adds_free_local_squadmates_inside_the_original_radius() {
        use crate::game_logic::{GameLogic, KindOf, ObjectId, Team, ThingTemplate};
        use crate::presentation_frame::PresentationFrame;
        let mut logic = GameLogic::new();
        let mut template = ThingTemplate::new("Scout");
        template.add_kind_of(KindOf::Vehicle);
        template.add_kind_of(KindOf::Selectable);
        template.set_health(80.);
        logic.templates.insert("Scout".into(), template);
        let id = logic
            .create_object("Scout", Team::USA, glam::Vec3::ZERO)
            .unwrap();
        let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        let mut anchor = frame.objects.iter().find(|o| o.id == id).unwrap().clone();
        anchor.is_mobile = true;
        anchor.has_weapon = true;
        anchor.selectable = true;
        anchor.owner_player_id = Some(0);
        frame.objects = (10..=19)
            .map(|n| {
                let mut o = anchor.clone();
                o.id = ObjectId(n);
                o.position.x += 120.;
                match n {
                    10 => o.selected = true,
                    11 => o.position.x += 1.,
                    12 => o.owner_player_id = Some(1),
                    13 => o.contained_by = Some(id),
                    14 => std::sync::Arc::make_mut(&mut o.kind_of).push(KindOf::Aircraft),
                    15 => std::sync::Arc::make_mut(&mut o.kind_of).push(KindOf::Worker),
                    16 => o.drawable_hidden = true,
                    17 => o.health_current = 0.,
                    _ => {}
                }
                o
            })
            .collect();
        let mut ids = Vec::new();
        visit_nearby(
            &frame,
            &anchor,
            |id| id == ObjectId(18),
            |_, id| ids.push(id),
        );
        assert_eq!(ids, [ObjectId(19)]);
    }

    #[test]
    fn group_health_distinguishes_critical_members_and_tracks_live_focus() {
        use crate::game_logic::{GameLogic, ObjectId, Team, ThingTemplate};
        use crate::presentation_frame::PresentationFrame;
        let mut logic = GameLogic::new();
        let mut template = ThingTemplate::new("Scout");
        template.set_health(100.);
        logic.templates.insert("Scout".into(), template);
        let id = logic
            .create_object("Scout", Team::USA, glam::Vec3::ZERO)
            .unwrap();
        let mut frame = PresentationFrame::try_build_from_logic(&mut logic, 0).unwrap();
        let anchor = frame.objects.iter().find(|o| o.id == id).unwrap().clone();
        let ids = [10, 11, 12, 13, 14, 15, 16].map(ObjectId);
        frame.objects = ids[..6]
            .iter()
            .map(|&id| {
                let mut o = anchor.clone();
                o.id = id;
                o.owner_player_id = Some(if id.0 == 13 { 1 } else { 0 });
                o.position.x = id.0 as f32;
                o.health_max = 100.;
                o.health_current = match id.0 {
                    10 => 100.,
                    11 => 20.,
                    _ => 5.,
                };
                o.destroyed = id.0 == 14;
                o.sold = id.0 == 15;
                o.drawable_hidden = id.0 == 12;
                o
            })
            .collect();
        let status = group_status(&frame, &ids).unwrap();
        assert_eq!((status.count, status.critical), (3, 2));
        assert!((status.mean - 1.25 / 3.).abs() < 0.001);
        assert_eq!(status.weakest.unwrap().1.x, 11.);
        frame.objects[1].health_current = 0.;
        assert_eq!(
            group_status(&frame, &ids).unwrap().weakest.unwrap().1.x,
            10.
        );
        assert!(group_status(&frame, &ids[3..]).is_none());
    }

    #[test]
    fn group_suggestion_never_replaces_a_group_or_duplicates_the_selection() {
        assert_eq!(suggested_slot(0, false), Some(1));
        assert_eq!(suggested_slot(0b1010, false), Some(2));
        assert_eq!(suggested_slot(1022, false), Some(0));
        assert_eq!(suggested_slot(1023, false), None);
        assert_eq!(suggested_slot(2, true), None);
    }
}
