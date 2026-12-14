//! Modern GPUI planning is local to one view and match. Copying, staging and
//! undoing plans never enqueue simulation commands. Only explicit confirmation
//! goes through the same builder picker and placement checks as ordinary play.
use super::native_commands::HudTip;
use super::*;
use glam::Vec3;
use gpui::FontWeight;

#[derive(Clone)]
struct Building {
    template: String,
    facing: f32,
}

#[derive(Clone)]
struct Site {
    building: Building,
    position: Vec3,
}

#[derive(Default)]
pub(super) struct BuildPlans {
    session: Option<(u64, u32)>,
    last_tick: u32,
    favorites: [Option<Building>; 4],
    layout: Vec<Site>,
    staged: Vec<Site>,
}

fn available(engine: &CnCGameEngine) -> bool {
    engine.native_bar_visible()
        && engine.modern_production_enabled()
        && engine.lookat_input_enabled()
        && !engine.presentation_or_boot_in_replay_game()
        && !engine.chat_panel.is_open()
        && !engine.game_client.diplomacy().is_active()
        && !engine.control_bar.get_science_state().is_visible
        && engine.pending_map_command.is_none()
        && !engine
            .game_client
            .in_game_ui_subsystem()
            .is_some_and(|ui| ui.is_in_attack_move_to_mode())
        && engine
            .last_presentation_frame
            .as_ref()
            .is_some_and(|f| f.local_is_alive)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    Grid,
    Pin(usize),
    Recall(usize),
    Copy,
    Stage,
    Undo,
    Build,
    Clear,
    Skip,
}

fn shortcut(key: &str, mods: gpui::Modifiers) -> Option<Action> {
    if mods.platform {
        return None;
    }
    match (mods.control, mods.alt, mods.shift, key) {
        (true, false, false, "z") => Some(Action::Undo),
        (true, true, false, "c") => Some(Action::Copy),
        (true, true, false, "v") => Some(Action::Stage),
        (ctrl, true, shift, "1" | "2" | "3" | "4") if ctrl != shift => {
            let i = usize::from(key.as_bytes()[0] - b'1');
            Some(if ctrl {
                Action::Pin(i)
            } else {
                Action::Recall(i)
            })
        }
        _ => None,
    }
}

impl BuildPlans {
    fn observe(&mut self, epoch: u64, player: u32, tick: u32) {
        if self.session != Some((epoch, player)) || tick < self.last_tick {
            *self = Self {
                session: Some((epoch, player)),
                ..Self::default()
            };
        }
        self.last_tick = tick;
    }

    fn copy(&mut self, mut sites: Vec<Site>) {
        // The first building is the anchor, so pasting preserves even a
        // hand-spaced arrangement when the new anchor snaps to the grid.
        if let Some(origin) = sites.first().map(|s| s.position) {
            for site in &mut sites {
                site.position -= origin;
            }
            self.layout = sites;
        }
    }

    fn stage(&mut self, origin: Vec3, height: impl Fn(Vec3) -> f32) {
        self.staged = self
            .layout
            .iter()
            .cloned()
            .map(|mut site| {
                site.position += origin;
                site.position.y = height(site.position);
                site
            })
            .collect();
    }

    pub(super) fn key(&mut self, engine: &mut CnCGameEngine, key: &gpui::Keystroke) -> bool {
        let Some(action) = shortcut(&key.key, key.modifiers) else {
            return false;
        };
        if !available(engine) {
            return false;
        }
        let Some(frame) = engine.last_presentation_frame.as_ref() else {
            return false;
        };
        self.observe(
            engine.host_direct_visual_world_epoch,
            frame.local_player_id,
            frame.frame.0,
        );
        self.apply(engine, action)
    }

    fn apply(&mut self, engine: &mut CnCGameEngine, action: Action) -> bool {
        let Some(frame) = engine.last_presentation_frame.as_ref() else {
            return false;
        };
        if !available(engine)
            || self.session != Some((engine.host_direct_visual_world_epoch, frame.local_player_id))
        {
            return false;
        }
        let site_for = |id| {
            let obj = engine.presentation_ro(id)?;
            (obj.is_structure && !obj.destroyed && !obj.sold && frame.is_owned_by_local(obj)).then(
                || Site {
                    building: Building {
                        template: obj.template_name.clone(),
                        facing: obj.orientation,
                    },
                    position: obj.position,
                },
            )
        };
        match action {
            Action::Grid => {
                if engine.pending_structure_placement.is_some()
                    && let Some(host) = engine.gpui_menu.as_mut()
                {
                    host.cycle_build_grid();
                    engine.sync_pending_structure_placement_cursor();
                }
            }
            Action::Pin(index) => {
                let candidate = engine
                    .pending_structure_placement
                    .as_ref()
                    .map(|p| Building {
                        template: p.template.clone(),
                        facing: p.facing,
                    })
                    .or_else(|| {
                        engine
                            .host_pick_hover_object_at_cursor()
                            .and_then(site_for)
                            .map(|s| s.building)
                    });
                let Some(building) = candidate else {
                    engine.host_push_info_message(
                        "Point at one of your buildings or start placing it first.",
                    );
                    return true;
                };
                let name = engine.hud_template_label(&building.template);
                self.favorites[index] = Some(building);
                engine.host_push_info_message(&format!(
                    "{name} pinned · Alt + Shift + {}",
                    index + 1
                ));
            }
            Action::Recall(index) => {
                let Some(b) = &self.favorites[index] else {
                    engine.host_push_info_message(&format!(
                        "Point at your building and press Ctrl + Alt + {} to pin it.",
                        index + 1
                    ));
                    return true;
                };
                engine.arm_planned_build(b.template.clone(), b.facing, engine.mouse_world_position);
            }
            Action::Copy => {
                let mut sites: Vec<_> = frame
                    .selected
                    .iter()
                    .copied()
                    .filter_map(site_for)
                    .collect();
                if sites.is_empty()
                    && let Some(site) = engine.host_pick_hover_object_at_cursor().and_then(site_for)
                {
                    sites.push(site);
                }
                if sites.is_empty() {
                    engine.host_push_info_message("Select your buildings to copy their layout.");
                } else {
                    self.copy(sites);
                    engine.host_push_info_message(&format!(
                        "Layout copied · {} · Ctrl + Alt + V to plan",
                        self.layout.len()
                    ));
                }
            }
            Action::Stage => {
                if self.layout.is_empty() {
                    engine.host_push_info_message(
                        "Select buildings and press Ctrl + Alt + C to copy a layout.",
                    );
                } else if !self.staged.is_empty() {
                    engine.host_push_info_message("Finish or clear the current plan first.");
                } else if engine.pending_structure_placement.is_none()
                    && !engine.host_pixel_blocked_by_opaque_window(engine.mouse_position)
                {
                    self.stage(engine.placement_origin(None), |point| {
                        engine.sample_presentation_height_under(point)
                    });
                }
            }
            Action::Undo => {
                if engine.pending_structure_placement.is_some() || self.staged.pop().is_none() {
                    return false;
                }
            }
            Action::Clear => self.staged.clear(),
            Action::Skip => {
                if !self.staged.is_empty() {
                    self.staged.remove(0);
                }
            }
            Action::Build => {
                if engine.pending_structure_placement.is_some() || engine.modern_shift_order() {
                    return false;
                }
                let Some(site) = self.staged.first() else {
                    return false;
                };
                let b = &site.building;
                if !engine.arm_planned_build(b.template.clone(), b.facing, site.position) {
                    return true;
                }
                engine.confirm_structure_placement(&b.template, site.position, None);
                if engine.pending_structure_placement.is_some() {
                    // Blocked sites stay in the plan until skipped or retried.
                    engine.cancel_structure_placement_from_ui();
                } else {
                    self.staged.remove(0);
                }
            }
        }
        true
    }
}

impl GeneralsGpuiHostView {
    pub(super) fn build_plan_overlay(
        &mut self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let engine = self.engine.as_ref()?;
        if !available(engine) || self.economy.open {
            return None;
        }
        let frame = engine.last_presentation_frame.as_ref()?;
        let epoch = engine.host_direct_visual_world_epoch;
        self.build_plans
            .observe(epoch, frame.local_player_id, frame.frame.0);
        let plans = &self.build_plans;
        let placing = engine.pending_structure_placement.is_some();
        let next = plans.staged.first().filter(|_| !placing);
        if next.is_none()
            && !placing
            && !(plans.favorites.iter().any(Option::is_some)
                && frame.selected.iter().any(|id| {
                    engine.presentation_ro(*id).is_some_and(|obj| {
                        frame.is_owned_by_local(obj)
                            && super::super::ui_commands::object_is_construct_builder(obj)
                    })
                }))
        {
            return None;
        }
        let viewport = &engine.game_logic.session_view.camera.viewport;
        let (dw, dh) = viewport.display_size();
        let (x, y, w, h) = viewport.pixel_rect();
        let sx = f32::from(window.viewport_size().width) / dw as f32;
        let sy = f32::from(window.viewport_size().height) / dh as f32;
        let top = if engine.gpui_menu.as_ref().is_some_and(|h| h.freeze) {
            64.
        } else {
            10.
        };
        let pinned = plans.favorites.iter().flatten().count();
        let width = (w * sx - 20.).min(if next.is_some() {
            510.
        } else if placing {
            322. + 72. * pinned as f32
        } else {
            (124. * pinned as f32).min(420.)
        });
        let mut strip = div()
            .absolute()
            .top(px(top))
            .left(px((x + w * 0.5) * sx - width * 0.5))
            .w(px(width))
            .h(px(34.))
            .px(px(4.))
            .flex()
            .items_center()
            .gap(px(4.))
            .occlude()
            .bg(rgba(0x081827ed))
            .rounded_md()
            .border_1()
            .border_color(rgba(0x416579ff))
            .text_size(px(12.))
            .text_color(rgba(0xe0efffff));
        let mut layer = div().absolute().inset_0();
        let button = |id: usize, label: String, action: Action, help: String| {
            let hint = HudTip::new(label.clone(), help, "");
            div()
                .id(("build-plan", id))
                .flex_1()
                .when(action == Action::Grid, |d| d.flex_none().w(px(91.)))
                .when(matches!(action, Action::Pin(_)), |d| {
                    d.flex_none().w(px(if pinned == 0 { 31. } else { 45. }))
                })
                .min_w_0()
                .h(px(24.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_sm()
                .px(px(4.))
                .font_weight(FontWeight::SEMIBOLD)
                .cursor_pointer()
                .bg(rgba(
                    if action == Action::Build
                        || (action == Action::Grid && engine.build_grid_mode() == 2)
                    {
                        0x23655bff
                    } else {
                        0x173649ff
                    },
                ))
                .hover(|d| d.bg(rgba(0x345b72ff)))
                .child(div().truncate().child(label))
                .when(!engine.receiving_tooltips_disabled(), |b| {
                    b.tooltip(move |_, cx| cx.new(|_| hint.clone()).into())
                })
                .on_click(cx.listener(move |view, _, _, cx| {
                    if let Some(engine) = view.engine.as_mut()
                        && engine.host_direct_visual_world_epoch == epoch
                    {
                        view.build_plans.apply(engine, action);
                        cx.notify();
                    }
                }))
        };
        if let Some(site) = next {
            let name = engine.hud_template_label(&site.building.template);
            strip = strip
                .child(
                    div()
                        .w(px(width * 0.36))
                        .pl_1()
                        .truncate()
                        .child(format!("{} · {name}", plans.staged.len())),
                )
                .child(button(
                    4,
                    "Build next".into(),
                    Action::Build,
                    "Send an idle builder to the highlighted site.".into(),
                ))
                .child(button(
                    7,
                    "Skip".into(),
                    Action::Skip,
                    "Remove the highlighted site from this plan.".into(),
                ))
                .child(button(
                    5,
                    "Undo".into(),
                    Action::Undo,
                    "Remove the last planned building · Ctrl + Z".into(),
                ))
                .child(button(
                    6,
                    "Clear".into(),
                    Action::Clear,
                    "Discard all unissued sites. Keep the copied layout.".into(),
                ));
            let camera = &engine.game_logic.session_view.camera;
            let transform = camera.projection_matrix * camera.view_matrix;
            for (i, site) in plans.staged.iter().enumerate() {
                let q = transform * site.position.extend(1.);
                if q.w <= 0. || q.x.abs() > q.w || q.y.abs() > q.w {
                    continue;
                }
                let left = (x + w * 0.5 * (1. + q.x / q.w)) * sx - 12.;
                let top = (y + h * 0.5 * (1. - q.y / q.w)) * sy - 12.;
                layer = layer.child(
                    div()
                        .absolute()
                        .left(px(left))
                        .top(px(top))
                        .size(px(24.))
                        .rounded_full()
                        .bg(rgba(0x0a1926e0))
                        .border_1()
                        .border_color(rgba(if i == 0 { 0xffc85cff } else { 0x7ed1feff }))
                        .text_color(rgba(0xffffffff))
                        .text_size(px(12.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child((i + 1).to_string()),
                );
            }
        } else {
            if placing {
                let mode = match engine.build_grid_mode() {
                    2 => "Snap on",
                    1 => "Guides only",
                    _ => "Grid off",
                };
                strip = strip.child(button(
                    9,
                    mode.into(),
                    Action::Grid,
                    "G · Cycle snapping, guides and free placement".into(),
                ));
            }
            if placing && pinned == 0 {
                strip = strip.child(
                    div()
                        .px_1()
                        .text_color(rgba(0xb8cedaff))
                        .child("Pin favorite"),
                );
            }
            for (i, b) in plans.favorites.iter().enumerate() {
                let n = i + 1;
                if let Some(b) = b {
                    let name = engine.hud_template_label(&b.template);
                    strip = strip.child(button(
                        i,
                        format!("{n}  {name}"),
                        Action::Recall(i),
                        format!("Alt + Shift + {n} to place · Ctrl + Alt + {n} to replace"),
                    ));
                } else if placing {
                    strip = strip.child(button(
                        i,
                        if pinned == 0 {
                            n.to_string()
                        } else {
                            format!("Pin {n}")
                        },
                        Action::Pin(i),
                        format!("Ctrl + Alt + {n} to pin · Alt + Shift + {n} to place"),
                    ));
                }
            }
        }
        Some(layer.child(strip).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn modern_build_plans_preserve_offsets_and_recalculate_terrain_height() {
        let mut plans = BuildPlans::default();
        plans.observe(3, 1, 40);
        let site = |position| Site {
            building: Building {
                template: "Power".into(),
                facing: 1.4,
            },
            position,
        };
        plans.copy(vec![
            site(Vec3::new(40., 0., 60.)),
            site(Vec3::new(120., 7., 50.)),
        ]);
        plans.stage(Vec3::new(140., 0., -20.), |v| v.z * 0.5);
        assert_eq!(plans.staged[1].position, Vec3::new(220., -15., -30.));
        assert_eq!(plans.staged[1].building.facing, 1.4);
        plans.staged.pop();
        assert_eq!(plans.layout.len(), 2);
        plans.observe(3, 1, 10);
        assert!(plans.staged.is_empty() && plans.layout.is_empty());
    }

    #[test]
    fn modern_build_plans_do_not_steal_control_groups() {
        for n in ["1", "2", "3", "4"] {
            for (control, alt, shift) in [
                (true, false, false),
                (false, true, false),
                (false, false, true),
                (true, false, true),
            ] {
                assert_eq!(
                    shortcut(
                        n,
                        gpui::Modifiers {
                            control,
                            alt,
                            shift,
                            ..Default::default()
                        }
                    ),
                    None
                );
            }
        }
    }
}
