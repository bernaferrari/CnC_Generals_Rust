//! Modern, match-local factory preferences. A paste reissues the rally order
//! through the command bridge. It never copies paid queue entries.
use super::*;
use crate::command_system::{CommandType, GameCommand};
use crate::game_logic::KindOf;
use crate::presentation_frame::{PresentationFrame, RenderableObject};
use glam::Vec3;

#[derive(Default)]
pub(super) struct FactoryTools {
    clipboard: Option<Settings>,
}

struct Settings {
    session: (u64, u32),
    rally: Option<Vec3>,
    repeat: Option<String>,
}

#[cfg(feature = "game_client")]
fn surface_warning(c: generals_sim::environment::landscape::Cell) -> Option<(&'static str, u32)> {
    if c.concentration() > 0.08 && c.water > 0. {
        Some(("Contaminated water", 0xb6eb84ff))
    } else if c.fallout > 0.1 {
        Some(("Fallout", 0xf6ed83ff))
    } else if c.gas > 0.08 {
        Some(("Toxic gas", 0xb6eb84ff))
    } else if c.blaze > 0. {
        Some(("Fire", 0xffaa68ff))
    } else if c.crossing_cost(false) > 0 && c.ice > 0.04 {
        Some(("Ice", 0xaee8ffff))
    } else {
        None
    }
}

fn local_building(frame: &PresentationFrame, o: &RenderableObject) -> bool {
    o.is_structure
        && !o.construction.under_construction
        && !o.destroyed
        && !o.construction.sold
        && o.health_current > 0.
        && !o.drawable_hidden
        && !o.stealth.masked
        && o.occupants.contained_by.is_none()
        && !o.vision.fow_visibility.fully_obscures_drawable()
        && frame.is_owned_by_local(o)
}

fn auto_rally(o: &RenderableObject) -> bool {
    PresentationFrame::object_has_kind(o, KindOf::AutoRallypoint)
}

fn factory(frame: &PresentationFrame, o: &RenderableObject) -> bool {
    local_building(frame, o) && o.production.can_produce && auto_rally(o)
}

fn repeat_compatible(o: &RenderableObject, template: &str) -> bool {
    o.production.queue
        .iter()
        .any(|item| !item.is_upgrade && item.template_name == template)
}

// Resolve short status labels before looking up localized unit names. This also
// sets the collision priority when several buildings project to the same spot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Inspection {
    Blocked(&'static str, u32),
    Producing,
    Idle,
}

fn inspection(o: &RenderableObject) -> Option<Inspection> {
    use Inspection::*;
    if o.disables.underpowered || o.disables.script_underpowered {
        Some(Blocked("Low power", 0xffbe72ff))
    } else if o.disables.emp {
        Some(Blocked("EMP", 0xff987cff))
    } else if o.disables.hacked {
        Some(Blocked("Hacked", 0xff987cff))
    } else if o.disables.disabled {
        Some(Blocked("Disabled", 0xff987cff))
    } else if o.production.paused && !o.production.queue.is_empty() {
        Some(Blocked("Paused", 0xffd381ff))
    } else if !o.production.queue.is_empty() {
        Some(Producing)
    } else if o.production.can_produce && auto_rally(o) {
        Some(Idle)
    } else {
        None
    }
}

fn progress(o: &RenderableObject) -> Option<f32> {
    o.production.queue
        .first()
        .map(|item| item.progress_ratio)
        .filter(|value| value.is_finite())
        .map(|value| value.clamp(0., 1.))
}

fn repeat_feedback(unit: &str, applied: usize, missing: usize, unsupported: usize) -> String {
    let mut parts = Vec::new();
    if applied > 0 {
        let total = applied + missing + unsupported;
        parts.push(format!("Repeating {unit} at {applied} of {total}"));
    }
    if missing > 0 {
        parts.push(if applied == 0 {
            format!("Queue {unit} first to enable repeat")
        } else {
            format!("{missing} missing a matching order")
        });
    }
    if unsupported > 0 {
        parts.push(format!("Single-slot factories skipped · {unsupported}"));
    }
    parts.join(" · ")
}

impl FactoryTools {
    pub(super) fn shortcut(&mut self, engine: &mut CnCGameEngine, key: &str) -> bool {
        let copy = key.eq_ignore_ascii_case("c");
        if (!copy && !key.eq_ignore_ascii_case("v"))
            || !engine.modern_production_enabled()
            || engine.presentation_or_boot_in_replay_game()
            || !engine.native_bar_visible()
            || !engine.host_effective_input_enabled()
            || engine.orders.pending_structure_placement.is_some()
            || engine.orders.pending_map_command.is_some()
        {
            return false;
        }
        let Some(frame) = engine.last_presentation_frame.as_ref() else {
            return false;
        };
        if !frame.local.is_alive {
            return false;
        }
        let player = frame.local.player_id;
        let session = (engine.render.host_direct_visual_world_epoch, player);
        let selected = engine.ui_selected_ids(player);
        if selected.is_empty()
            || (copy && selected.len() != 1)
            || !selected.iter().all(|&id| {
                engine
                    .presentation_ro(id)
                    .is_some_and(|o| factory(frame, o))
            })
        {
            engine.host_push_info_message(if copy {
                "Select one completed factory to copy its settings."
            } else {
                "Select completed factories to paste settings."
            });
            return true;
        }
        if copy {
            let Some(source) = engine.presentation_ro(selected[0]) else {
                return true;
            };
            let rally = source.production.rally_point.filter(|p| p.is_finite());
            let repeat = source
                .production.queue
                .iter()
                .find(|item| {
                    !item.is_upgrade
                        && engine
                            .orders.production_loops
                            .enabled(session, source.id, &item.template_name)
                })
                .map(|item| item.template_name.clone());
            let message = match (rally.is_some(), repeat.as_deref()) {
                (true, Some(unit)) => format!(
                    "Copied rally point and repeat training for {}.",
                    engine.hud_template_label(unit)
                ),
                (true, None) => "Copied rally point.".into(),
                (false, Some(unit)) => format!(
                    "Copied repeat training for {}.",
                    engine.hud_template_label(unit)
                ),
                (false, None) => {
                    self.clipboard = None;
                    engine.host_push_info_message(
                        "Set a rally point or enable repeat training first.",
                    );
                    return true;
                }
            };
            self.clipboard = Some(Settings {
                session,
                rally,
                repeat,
            });
            engine.host_push_info_message(&message);
            return true;
        }
        let Some(settings) = self.clipboard.as_ref().filter(|s| s.session == session) else {
            engine.host_push_info_message("Copy a factory's settings with Ctrl+Shift+C first.");
            return true;
        };
        let mut applied = 0;
        let mut unsupported = 0;
        if let Some(template) = settings.repeat.as_deref() {
            for &id in &selected {
                // Match the production browser's eligibility rule. Repeat
                // needs a paid entry and space for a second batch.
                if !engine.game_logic.host_object(id).is_some_and(|o| {
                    engine.game_logic.production_max_queue_entries_for_object(o) > 1
                }) {
                    unsupported += 1;
                    continue;
                }
                if engine
                    .presentation_ro(id)
                    .is_some_and(|o| repeat_compatible(o, template))
                {
                    if !engine.orders.production_loops.enabled(session, id, template) {
                        engine.orders.production_loops.toggle(session, id, template);
                    }
                    applied += 1;
                }
            }
        }
        let total = selected.len();
        if let Some(location) = settings.rally {
            engine.host_admit_user_command(GameCommand {
                command_type: CommandType::SetRallyPoint { location },
                player_id: player,
                command_id: 0,
                timestamp: crate::platform::wall_time_now(),
                selected_units: selected,
                modifier_keys: Default::default(),
            });
        }
        // The game publishes success or "No path" after command admission.
        // Only report the preference we applied synchronously here.
        if let Some(unit) = settings.repeat.as_deref() {
            let name = engine.hud_template_label(unit);
            engine.host_push_info_message(&repeat_feedback(
                &name,
                applied,
                total - applied - unsupported,
                unsupported,
            ));
        }
        true
    }

    pub(super) fn overlay(
        &self,
        engine: Option<&CnCGameEngine>,
        window: &Window,
        alt: bool,
    ) -> Option<gpui::AnyElement> {
        let engine = engine?;
        if !alt
            || !engine.modern_production_enabled()
            || engine.presentation_or_boot_in_replay_game()
            || !engine.native_bar_visible()
            || !engine.lookat_input_enabled()
            || engine.control.chat_panel.is_open()
            || engine.control.game_client.diplomacy().is_active()
            || engine.control.control_bar.get_science_state().is_visible
            || engine.orders.pending_structure_placement.is_some()
            || engine.orders.pending_map_command.is_some()
        {
            return None;
        }
        let frame = engine
            .last_presentation_frame
            .as_ref()
            .filter(|f| f.local.is_alive)?;
        let session = (engine.render.host_direct_visual_world_epoch, frame.local.player_id);
        let camera = engine.displayed_camera();
        let transform = camera.projection_matrix * engine.displayed_view_matrix();
        let (dw, dh) = camera.viewport.display_size();
        let (x, y, w, h) = camera.viewport.pixel_rect();
        if dw == 0 || dh == 0 {
            return None;
        }
        let sx = f32::from(window.viewport_size().width) / dw as f32;
        let sy = f32::from(window.viewport_size().height) / dh as f32;
        let mut badges = Vec::new();
        let mut occupied: Vec<(f32, f32, f32)> = Vec::new();
        let mut badge = |cx: f32, cy: f32, label: String, color: u32, suffix: String,
                         repeat: bool, amount: Option<f32>| {
            let half = 8.
                + label.chars().count().min(16) as f32 * 3.6
                + if suffix.is_empty() {
                    0.
                } else {
                    3. + suffix.len() as f32 * 3.6
                }
                + if repeat { 8. } else { 0. };

            if cx - half < x * sx
                || cx + half > (x + w) * sx
                || cy - 10. < y * sy
                || cy + 10. > (y + h) * sy
                || occupied
                    .iter()
                    .any(|&(a, b, r)| (cy - b).abs() < 22. && (cx - a).abs() < half + r + 2.)
            {
                return;
            }
            occupied.push((cx, cy, half));
            badges.push(
                div()
                    .absolute()
                    .left(px((cx - half).round()))
                    .top(px((cy - 10.).round()))
                    .w(px(half * 2.))
                    .h(px(20.))
                    .rounded(px(3.))
                    .overflow_hidden()
                    .px(px(5.))
                    .gap(px(4.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(rgba(0x07121eef))
                    .text_color(rgba(color))
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_size(px(11.))
                    .whitespace_nowrap()
                    .when(repeat, |d| d.child(div().flex_none().child("↻")))
                    .child(div().min_w_0().truncate().child(label))
                    .when(!suffix.is_empty(), |d| {
                        d.child(div().flex_none().text_color(rgba(0xe2edfcff)).child(suffix))
                    })
                    .when_some(amount, |d, amount| {
                        d.child(
                            div()
                                .absolute()
                                .bottom_0()
                                .left_0()
                                .w_full()
                                .h(px(2.))
                                .bg(rgba(0x324858ff))
                                .child(div().h_full().w(gpui::relative(amount)).bg(rgba(color))),
                        )
                    }),
            );
        };
        let project = |point: Vec3| {
            let q = transform * point.extend(1.);
            if !q.is_finite() || q.w <= 0. || q.z < 0. || q.z > q.w
                || q.x.abs() > q.w || q.y.abs() > q.w {
                return None;
            }
            Some(((x + w * 0.5 * (1. + q.x / q.w)) * sx,
                  (y + h * 0.5 * (1. - q.y / q.w)) * sy))
        };
        let mut visible = Vec::new();
        for o in &frame.objects {
            if !local_building(frame, o) {
                continue;
            }
            let Some(status) = inspection(o) else {
                continue;
            };
            if let Some((cx, cy)) = project(o.position + Vec3::Y * o.bounds.max_height_above_position) {
                visible.push((status, o, cx, cy));
            }
        }
        visible.sort_by_key(|(status, o, _, _)| (*status, !o.selected, o.id.0));
        for (status, o, cx, cy) in visible {
            let (label, color) = match status {
                Inspection::Blocked(reason, color) => (reason.to_owned(), color),
                Inspection::Idle => ("Idle".to_owned(), 0x9be3f1ff),
                Inspection::Producing => {
                    let item = &o.production.queue[0];
                    let color = if item.is_upgrade {
                        0xd5c1ffff
                    } else {
                        0x8fe2c4ff
                    };
                    (engine.hud_template_label(&item.template_name), color)
                }
            };
            // Count future entries only. A paused or disabled factory has no
            // active entry, so its badge shows the total waiting instead.
            let waiting = o
                .production.queue
                .len()
                .saturating_sub(usize::from(status == Inspection::Producing));
            let suffix = if waiting == 0 {
                String::new()
            } else if status == Inspection::Producing {
                format!("+{waiting}")
            } else {
                waiting.to_string()
            };
            let repeat = o.production.queue.iter().any(|item| {
                !item.is_upgrade
                    && engine
                        .orders.production_loops
                        .enabled(session, o.id, &item.template_name)
            });
            badge(cx, cy, label, color, suffix, repeat, progress(o));
        }
        // Inspect only published effects. No live unit lookup, extra physics
        // tick, or probe through fog when Option is held on the Mac.
        #[cfg(feature = "game_client")]
        if let Some(air) = &frame.effects.airborne {
            use crate::fow_rendering::PresentationFowGrid;
            let env = &engine.effects.world_environment;
            let mut labels = Vec::<(f32, f32, &'static str)>::new();
            let mut mark = |at: Vec3, label: &'static str, color| {
                if labels.len() >= 16 || frame.visibility.fow_grid.state_at_world_xy(at.x, at.z)
                    != PresentationFowGrid::CELL_VISIBLE { return; }
                let Some((cx, cy)) = project(at) else { return };
                if labels.iter().any(|&(a, b, kind)| kind == label
                    && (a - cx).abs() < 190. && (b - cy).abs() < 95.) { return; }
                labels.push((cx, cy, label));
                badge(cx, cy, label.into(), color, String::new(), false, None);
            };
            if !air.fronts().is_empty() {
                for o in frame.objects.iter().filter(|o| o.selected && frame.is_owned_by_local(o)
                    && !o.destroyed && !o.drawable_hidden && o.occupants.contained_by.is_none()) {
                    let at = o.position + Vec3::Y * (o.bounds.max_height_above_position * 0.5).clamp(0.5, 3.);
                    if air.fronts().iter().any(|f| at.distance_squared(f.origin) <= f.reach().powi(2)
                        && env.surfaces.shelters.pressure_barriers(f.origin + Vec3::Y, at) > 0) {
                        mark(at + Vec3::Y * o.bounds.max_height_above_position, "Blast cover", 0x83ddffff);
                    }
                }
            }
            for &(p, c) in &env.surface_fx.ground_effects {
                if let Some((text, color)) = surface_warning(c) {
                    mark(Vec3::new(p.x, c.height + c.water, p.y), text, color);
                }
            }
            for p in air.parcels().iter().filter(|p| p.visible_cloud() && p.opacity() > 0.25) {
                if p.vapor > p.smoke {
                    mark(p.center, "Steam", 0xaee8ffff);
                } else {
                    mark(p.center, "Smoke", 0xd6e1e9ff);
                }
            }
        }
        (!badges.is_empty()).then(|| div().absolute().inset_0().children(badges).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{GameLogic, Object, ObjectId, Player, Team, ThingTemplate};
    use crate::presentation_frame::PresentationProductionItem;

    #[cfg(feature = "game_client")]
    #[test]
    fn inspection_follows_dilution_and_road_clearance() {
        let mut c = generals_sim::environment::landscape::Cell::default();
        c.dissolved = 0.2;
        c.water = 1.;
        assert_eq!(surface_warning(c).unwrap().0, "Contaminated water");
        c.water = 6.;
        assert_eq!(surface_warning(c), None);
    }

    #[test]
    fn factory_tools_require_owned_completed_factories_and_paid_matching_units() {
        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::USA, "Local", true));
        let mut template = ThingTemplate::new("TrainingBuilding");
        template.set_health(100.);
        template.add_kind_of(KindOf::Structure);
        template.add_kind_of(KindOf::AutoRallypoint);
        let id = ObjectId(13);
        let mut producer = Object::new(template, id, Team::USA);
        producer.owner_player_id = Some(0);
        world.add_object(producer);
        let mut frame = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
        let i = frame.objects.iter().position(|o| o.id == id).unwrap();
        frame.objects[i].production.can_produce = true;
        frame.objects[i].vision.fow_visibility = crate::fow_rendering::ObjectVisibility::FOGGED;
        assert!(!factory(&frame, &frame.objects[i]));
        frame.objects[i].vision.fow_visibility = crate::fow_rendering::ObjectVisibility::VISIBLE;
        frame.objects[i].construction.under_construction = false;
        assert!(factory(&frame, &frame.objects[i]));
        assert_eq!(inspection(&frame.objects[i]), Some(Inspection::Idle));
        frame.objects[i].owner_player_id = Some(1);
        assert!(!factory(&frame, &frame.objects[i]));
        frame.objects[i].owner_player_id = Some(0);
        frame.objects[i].construction.under_construction = true;
        assert!(!factory(&frame, &frame.objects[i]));
        let o = &mut frame.objects[i];
        o.construction.under_construction = false;
        o.production.queue.push(PresentationProductionItem {
            runtime_entry_identity: 7,
            template_name: "TestUnit".into(),
            progress: 0.,
            total_time: 10.,
            cost_supplies: 100,
            is_upgrade: false,
            progress_ratio: 0.,
        });
        assert_eq!(inspection(o), Some(Inspection::Producing));
        o.production.queue[0].progress_ratio = 0.65;
        assert_eq!(progress(o), Some(0.65));
        o.production.queue[0].progress_ratio = f32::NAN;
        assert_eq!(progress(o), None);
        o.stealth.masked = true;
        assert!(!factory(&frame, &frame.objects[i]));
        let o = &mut frame.objects[i];
        o.stealth.masked = false;
        assert!(repeat_compatible(o, "TestUnit"));
        assert!(!repeat_compatible(o, "OtherUnit"));
        o.production.queue[0].is_upgrade = true;
        assert!(!repeat_compatible(o, "TestUnit"));
        o.production.paused = true;
        assert!(matches!(
            inspection(o),
            Some(Inspection::Blocked("Paused", _))
        ));
        o.disables.underpowered = true;
        assert!(matches!(
            inspection(o),
            Some(Inspection::Blocked("Low power", _))
        ));
    }

    #[test]
    fn paste_feedback_identifies_missing_units_and_one_slot_factories() {
        assert_eq!(
            repeat_feedback("Worker", 1, 1, 0),
            "Repeating Worker at 1 of 2 · 1 missing a matching order"
        );
        assert!(repeat_feedback("Worker", 0, 1, 0).contains("Queue Worker first"));
        assert!(!repeat_feedback("Worker", 0, 0, 1).contains("Queue Worker"));
    }
}
