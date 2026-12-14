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

fn local_building(frame: &PresentationFrame, o: &RenderableObject) -> bool {
    o.is_structure
        && !o.under_construction
        && !o.destroyed
        && !o.sold
        && o.health_current > 0.
        && !o.drawable_hidden
        && frame.is_owned_by_local(o)
}

fn auto_rally(o: &RenderableObject) -> bool {
    PresentationFrame::object_has_kind(o, KindOf::AutoRallypoint)
}

fn factory(frame: &PresentationFrame, o: &RenderableObject) -> bool {
    local_building(frame, o) && o.can_produce && auto_rally(o)
}

fn repeat_compatible(o: &RenderableObject, template: &str) -> bool {
    o.production_queue
        .iter()
        .any(|item| !item.is_upgrade && item.template_name == template)
}

fn badge(o: &RenderableObject) -> Option<(&'static str, u32)> {
    if o.disabled_underpowered || o.disabled_script_underpowered {
        Some(("Low power", 0xffbe72ff))
    } else if o.disabled {
        Some(("Disabled", 0xff987cff))
    } else if o.production_paused && !o.production_queue.is_empty() {
        Some(("Paused", 0xffd381ff))
    } else if o.production_queue.is_empty() && o.can_produce && auto_rally(o) {
        Some(("Idle", 0x9be3f1ff))
    } else {
        None
    }
}

impl FactoryTools {
    pub(super) fn shortcut(&mut self, engine: &mut CnCGameEngine, key: &str) -> bool {
        let copy = key.eq_ignore_ascii_case("c");
        if (!copy && !key.eq_ignore_ascii_case("v"))
            || !engine.modern_production_enabled()
            || !engine.native_bar_visible()
            || !engine.host_effective_input_enabled()
            || engine.pending_structure_placement.is_some()
            || engine.pending_map_command.is_some()
        {
            return false;
        }
        let Some(frame) = engine.last_presentation_frame.as_ref() else {
            return false;
        };
        let player = frame.local_player_id;
        let session = (engine.host_direct_visual_world_epoch, player);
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
            let rally = source.rally_point.filter(|p| p.is_finite());
            let repeat = source
                .production_queue
                .iter()
                .find(|item| {
                    !item.is_upgrade
                        && engine
                            .production_loops
                            .enabled(session, source.id, &item.template_name)
                })
                .map(|item| item.template_name.clone());
            let message = match (rally.is_some(), repeat.is_some()) {
                (true, true) => "Copied rally point and repeat training.",
                (true, false) => "Copied rally point.",
                (false, true) => "Copied repeat training.",
                (false, false) => {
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
            engine.host_push_info_message(message);
            return true;
        }
        let Some(settings) = self.clipboard.as_ref().filter(|s| s.session == session) else {
            engine.host_push_info_message("Copy a factory's settings with Ctrl+Shift+C first.");
            return true;
        };
        let mut applied = 0;
        if let Some(template) = settings.repeat.as_deref() {
            for &id in &selected {
                // Match the production browser's eligibility rule. Repeat
                // needs a paid entry and space for a second batch.
                if engine
                    .presentation_ro(id)
                    .is_some_and(|o| repeat_compatible(o, template))
                    && engine.game_logic.host_object(id).is_some_and(|o| {
                        engine.game_logic.production_max_queue_entries_for_object(o) > 1
                    })
                {
                    if !engine.production_loops.enabled(session, id, template) {
                        engine.production_loops.toggle(session, id, template);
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
        if settings.repeat.is_some() {
            if applied == 0 {
                engine.host_push_info_message(
                    "To repeat training, queue the same unit at the destination first.",
                );
            } else {
                engine.host_push_info_message(&format!("Repeat enabled at {applied} of {total}."));
            }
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
            || !engine.native_bar_visible()
            || !engine.lookat_input_enabled()
            || engine.chat_panel.is_open()
            || engine.game_client.diplomacy().is_active()
            || engine.control_bar.get_science_state().is_visible
            || engine.pending_structure_placement.is_some()
        {
            return None;
        }
        let frame = engine.last_presentation_frame.as_ref()?;
        let camera = &engine.game_logic.session_view.camera;
        let transform = camera.projection_matrix * camera.view_matrix;
        let (dw, dh) = camera.viewport.display_size();
        let (x, y, w, h) = camera.viewport.pixel_rect();
        let sx = f32::from(window.viewport_size().width) / dw as f32;
        let sy = f32::from(window.viewport_size().height) / dh as f32;
        let mut overlay = div().absolute().inset_0();
        let mut occupied: Vec<(f32, f32, f32)> = Vec::new();
        for o in &frame.objects {
            if !local_building(frame, o) || o.fow_visibility.visibility_alpha < 1. {
                continue;
            }
            let Some((label, color)) = badge(o) else {
                continue;
            };
            let q = transform * (o.position + Vec3::Y * o.max_height_above_position).extend(1.);
            if !q.is_finite() || q.w <= 0. || q.z < 0. || q.z > q.w {
                continue;
            }
            let cx = (x + w * 0.5 * (1. + q.x / q.w)) * sx;
            let cy = (y + h * 0.5 * (1. - q.y / q.w)) * sy;
            let half = 8. + label.len() as f32 * 3.5;
            if cx - half < x * sx
                || cx + half > (x + w) * sx
                || cy - 10. < y * sy
                || cy + 10. > (y + h) * sy
                || occupied
                    .iter()
                    .any(|&(a, b, r)| (cy - b).abs() < 22. && (cx - a).abs() < half + r + 2.)
            {
                continue;
            }
            occupied.push((cx, cy, half));
            overlay = overlay.child(
                div()
                    .absolute()
                    .left(px((cx - half).round()))
                    .top(px((cy - 10.).round()))
                    .w(px(half * 2.))
                    .h(px(20.))
                    .rounded(px(3.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(rgba(0x07121eef))
                    .text_color(rgba(color))
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_size(px(11.))
                    .whitespace_nowrap()
                    .child(label),
            );
        }
        (!occupied.is_empty()).then(|| overlay.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{GameLogic, Object, ObjectId, Player, Team, ThingTemplate};
    use crate::presentation_frame::PresentationProductionItem;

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
        frame.objects[i].can_produce = true;
        frame.objects[i].under_construction = false;
        assert!(factory(&frame, &frame.objects[i]));
        assert_eq!(badge(&frame.objects[i]).unwrap().0, "Idle");
        frame.objects[i].owner_player_id = Some(1);
        assert!(!factory(&frame, &frame.objects[i]));
        frame.objects[i].owner_player_id = Some(0);
        frame.objects[i].under_construction = true;
        assert!(!factory(&frame, &frame.objects[i]));
        let o = &mut frame.objects[i];
        o.under_construction = false;
        o.production_queue.push(PresentationProductionItem {
            runtime_entry_identity: 7,
            template_name: "TestUnit".into(),
            progress: 0.,
            total_time: 10.,
            cost_supplies: 100,
            is_upgrade: false,
            progress_ratio: 0.,
        });
        assert!(badge(o).is_none());
        assert!(repeat_compatible(o, "TestUnit"));
        assert!(!repeat_compatible(o, "OtherUnit"));
        o.production_queue[0].is_upgrade = true;
        assert!(!repeat_compatible(o, "TestUnit"));
        o.production_paused = true;
        assert_eq!(badge(o).unwrap().0, "Paused");
        o.disabled_underpowered = true;
        assert_eq!(badge(o).unwrap().0, "Low power");
    }
}
