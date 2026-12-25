//! Offscreen damage points to the local casualty, never its attacker.
use super::*;
use crate::game_logic::ObjectId;
use crate::presentation_frame::{PresentationEvent, PresentationFrame};
use game_engine::common::game_common::LOGICFRAMES_PER_SECOND;
use glam::{Vec3, Vec4};
use std::collections::VecDeque;

const HISTORY_LIMIT: usize = 12;
const HISTORY_AGE: u32 = 180 * LOGICFRAMES_PER_SECOND;

pub(in crate::cnc_game_engine) struct RecentAlert {
    pub(in crate::cnc_game_engine) target: ObjectId,
    pub(in crate::cnc_game_engine) tick: u32,
    pub(in crate::cnc_game_engine) template: String,
    pub(in crate::cnc_game_engine) position: Vec3,
    pub(in crate::cnc_game_engine) facing: f32,
    pub(in crate::cnc_game_engine) lost: bool,
    pub(in crate::cnc_game_engine) building: bool,
    pub(in crate::cnc_game_engine) footprint: Option<(f32, f32)>,
}

#[derive(Default)]
pub(in crate::cnc_game_engine) struct AlertHistory {
    session: Option<(u64, u32)>,
    tick: u32,
    pub(in crate::cnc_game_engine) open: bool,
    pub(in crate::cnc_game_engine) rebuilding: Option<ObjectId>,
    pub(in crate::cnc_game_engine) entries: VecDeque<RecentAlert>,
}

impl AlertHistory {
    pub(in crate::cnc_game_engine) fn current(
        &self,
        epoch: u64,
        frame: &PresentationFrame,
    ) -> bool {
        self.session == Some((epoch, frame.local_player_id)) && self.tick <= frame.frame.0
    }

    fn observe(
        &mut self,
        epoch: u64,
        frame: &PresentationFrame,
        previous: Option<&PresentationFrame>,
        world: &crate::game_logic::GameLogic,
    ) {
        // Fatal hits can remove the victim before this tick's snapshot. Only
        // consult the last frame if it belongs to this exact viewing player.
        let previous = if self.current(epoch, frame) {
            previous
                .filter(|p| p.local_player_id == frame.local_player_id && p.frame.0 == self.tick)
        } else {
            *self = Self {
                session: Some((epoch, frame.local_player_id)),
                ..Self::default()
            };
            None
        };
        self.tick = frame.frame.0;
        self.entries.retain(|a| self.tick - a.tick < HISTORY_AGE);
        for event in &frame.events {
            let (target, lost) = match event {
                PresentationEvent::DamageApplied {
                    target,
                    amount,
                    destroyed,
                    ..
                } if *amount > 0. => (*target, *destroyed),
                PresentationEvent::ObjectDestroyed { id, .. } => (*id, true),
                _ => continue,
            };
            let current = frame.objects.iter().find(|o| o.id == target);
            let Some(victim) =
                current.or_else(|| previous?.objects.iter().find(|o| o.id == target))
            else {
                continue;
            };
            if !frame.is_owned_by_local(victim)
                || victim.sold
                || !(victim.is_unit || victim.is_structure)
                || !victim.position.is_finite()
                || !victim.orientation.is_finite()
            {
                continue;
            }
            let lost = lost || victim.destroyed;
            // Keep one entry per victim. A nonfatal damage event in the
            // destruction frame must not overwrite the rebuilding option.
            if let Some(index) = self.entries.iter().position(|a| a.target == target) {
                if self.entries[index].lost && !lost {
                    continue;
                }
                self.entries.remove(index);
            }
            self.entries.push_front(RecentAlert {
                target,
                tick: self.tick,
                template: victim.template_name.clone(),
                position: victim.position,
                facing: victim.orientation,
                building: victim.is_structure,
                footprint: (lost && victim.is_structure)
                    .then(|| world.placement_preview_facts(&victim.template_name).1),
                lost,
            });
            self.entries.truncate(HISTORY_LIMIT);
        }
    }
}

pub(in crate::cnc_game_engine::gpui_menu_host) struct Alert {
    epoch: u64,
    tick: u32,
    position: Vec3,
    target: crate::game_logic::ObjectId,
    lifetime: u32,
}

#[derive(PartialEq)]
pub(super) struct Marker {
    x: f32,
    y: f32,
    glyph: &'static str,
    opacity: f32,
}

impl CnCGameEngine {
    /// Native HUDs can have an empty compatibility surface, so project the
    /// clickable marker directly into the logical battlefield rectangle.
    pub(in crate::cnc_game_engine) fn native_damage_button(
        &self,
        width: f32,
        height: f32,
    ) -> Option<(
        f32,
        f32,
        &'static str,
        f32,
        Vec3,
        crate::game_logic::ObjectId,
    )> {
        let alert = self.gpui_menu.as_ref()?.damage.as_ref()?;
        let frame = self.last_presentation_frame.as_ref()?;
        if !self.modern_production_enabled()
            || !self.lookat_input_enabled()
            || self.game_client.diplomacy().is_active()
            || self.control_bar.get_science_state().is_visible
            || self.pending_structure_placement.is_some()
            || self.modern_setting("ModernDamage", 1) == 0
        {
            return None;
        }
        let camera = self.displayed_camera();
        let marker = alert.marker(self.host_direct_visual_world_epoch, frame.frame.0, camera)?;
        let (x, y) = marker.anchor(camera.viewport.pixel_rect(), width, height)?;
        Some((
            x,
            y,
            marker.glyph,
            marker.opacity,
            alert.position,
            alert.target,
        ))
    }

    pub(in crate::cnc_game_engine) fn observe_modern_damage(&mut self, frame: &PresentationFrame) {
        if !self.modern_production_enabled() || frame.cinematic_letterbox || !frame.local_is_alive {
            if let Some(host) = self.gpui_menu.as_mut() {
                host.damage = None;
                host.alert_history = AlertHistory::default();
            }
            return;
        }
        let mode = self.modern_setting("ModernDamage", 1);
        let preview = mode == 1;
        let Some(host) = self.gpui_menu.as_mut() else {
            return;
        };
        let camera = &self.game_logic.session_view.camera;
        let epoch = self.host_direct_visual_world_epoch;
        let tick = frame.frame.0;
        host.alert_history
            .observe(epoch, frame, self.last_presentation_frame.as_deref(), self.game_logic.host());
        if self.pending_structure_placement.is_none() {
            host.alert_history.rebuilding = None;
        }
        if mode == 0 {
            host.damage = None;
            return;
        }
        // A visit acknowledges the warning. Panning away again shouldn't
        // resurrect it, and damage already in view can't replace a distant hit.
        if host
            .damage
            .as_ref()
            .is_some_and(|a| a.marker(epoch, tick, camera).is_none())
        {
            host.damage = None;
        }
        for event in frame.events.iter().rev() {
            let PresentationEvent::DamageApplied { target, amount, .. } = event else {
                continue;
            };
            if *amount <= 0. {
                continue;
            }
            if let Some(victim) = frame.objects.iter().find(|object| object.id == *target)
                && frame.is_owned_by_local(victim)
                && (victim.is_structure || victim.is_unit)
            {
                let alert = Alert {
                    epoch,
                    tick,
                    position: victim.position,
                    target: victim.id,
                    lifetime: if preview { 120 } else { 45 },
                };
                if alert.marker(epoch, tick, camera).is_some() {
                    host.damage = Some(alert);
                    break;
                }
            }
        }
    }
}

impl Alert {
    pub(super) fn marker(
        &self,
        epoch: u64,
        tick: u32,
        camera: &crate::presentation_frame::camera::SessionCamera,
    ) -> Option<Marker> {
        let age = tick.checked_sub(self.tick)?;
        if self.epoch != epoch || age >= self.lifetime {
            return None;
        }
        let clip = camera.projection_matrix * camera.view_matrix * self.position.extend(1.);
        edge(
            clip,
            camera.viewport.pixel_rect(),
            ((self.lifetime - age) as f32 / 15.).min(1.),
        )
    }
}

fn edge(
    clip: Vec4,
    (left, top, width, height): (f32, f32, f32, f32),
    opacity: f32,
) -> Option<Marker> {
    if !clip.is_finite()
        || width <= 0.
        || height <= 0.
        || (clip.x.abs() <= clip.w && clip.y.abs() <= clip.w)
    {
        return None;
    }
    // Homogeneous X and Y keep the correct direction behind the camera.
    let length = clip.x.abs().max(clip.y.abs());
    if length < f32::EPSILON {
        return None;
    }
    let glyph = if clip.x.abs() > clip.y.abs() {
        if clip.x > 0. { "›" } else { "‹" }
    } else if clip.y > 0. {
        "⌃"
    } else {
        "⌄"
    };
    Some(Marker {
        x: left + width * 0.5 * (1. + clip.x / length),
        y: top + height * 0.5 * (1. - clip.y / length),
        glyph,
        opacity,
    })
}

impl Marker {
    fn anchor(
        &self,
        (left, top, w, h): (f32, f32, f32, f32),
        width: f32,
        height: f32,
    ) -> Option<(f32, f32)> {
        if width < 64. || height < 64. || w <= 0. || h <= 0. {
            return None;
        }
        Some((
            ((self.x - left) * width / w).clamp(22., width - 22.),
            ((self.y - top) * height / h).clamp(22., height - 22.),
        ))
    }
}

impl Hud {
    pub(in crate::cnc_game_engine::gpui_menu_host) fn paint_damage(
        &self,
        layer: Div,
        sx: f32,
        sy: f32,
    ) -> Div {
        if self.native_frame.is_some() {
            return layer;
        }
        let Some(marker) = self.damage.as_ref() else {
            return layer;
        };
        let width = self.size.0 as f32 * sx;
        let height = self.size.1 as f32 * sy;
        if width < 64. || height < 64. {
            return layer;
        }
        let x = (marker.x * sx).clamp(20., width - 20.);
        let y = (marker.y * sy).clamp(20., height - 20.);
        layer.child(
            div()
                .absolute()
                .left(px(x - 13.))
                .top(px(y - 13.))
                .size(px(26.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .bg(rgba(0x261611ea))
                .border_1()
                .border_color(rgb(0xff9551))
                .text_size(px(24.))
                .line_height(px(24.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(0xffb76c))
                .opacity(marker.opacity)
                .child(marker.glyph),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn modern_alert_history_resolves_fatal_hits_from_previous_local_frame_only() {
        use crate::game_logic::{GameLogic, KindOf, Object, Player, Team, ThingTemplate};
        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::USA, "Local", true));
        let mut template = ThingTemplate::new("TestPlant");
        template.set_health(100.);
        template.add_kind_of(KindOf::Structure);
        let id = ObjectId(13);
        let mut plant = Object::new(template, id, Team::USA);
        plant.owner_player_id = Some(0);
        world.add_object(plant);
        let mut before = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
        before.events.clear();
        let mut after = PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
        after.objects.clear();
        after.events = vec![
            PresentationEvent::ObjectDestroyed {
                id,
                team: Team::USA,
            },
            PresentationEvent::DamageApplied {
                target: id,
                amount: 4.,
                source: None,
                destroyed: false,
            },
        ];
        let mut history = AlertHistory::default();
        history.observe(1, &before, None, &world);
        history.observe(1, &after, Some(&before), &world);
        assert_eq!(history.entries.len(), 1);
        assert!(history.entries[0].building && history.entries[0].lost);
        assert_eq!(history.entries[0].footprint, Some(world.placement_preview_facts("TestPlant").1));
        history.open = true;
        history.observe(2, &after, Some(&before), &world);
        assert!(history.entries.is_empty() && !history.open);
        before
            .objects
            .iter_mut()
            .find(|o| o.id == id)
            .unwrap()
            .owner_player_id = Some(1);
        history.observe(2, &before, None, &world);
        history.observe(2, &after, Some(&before), &world);
        assert!(history.entries.is_empty());
    }

    #[test]
    fn modern_damage_preview_expires_and_cannot_follow_a_world_change() {
        let mut camera = crate::presentation_frame::camera::SessionCamera::default();
        camera.view_matrix = glam::Mat4::IDENTITY;
        camera.projection_matrix = glam::Mat4::IDENTITY;
        let alert = Alert {
            epoch: 7,
            tick: 200,
            position: Vec3::X * 2.,
            target: crate::game_logic::ObjectId(1),
            lifetime: 120,
        };
        assert_eq!(alert.marker(7, 200, &camera).unwrap().opacity, 1.);
        assert!(alert.marker(7, 319, &camera).unwrap().opacity < 0.1);
        assert!(alert.marker(7, 320, &camera).is_none());
        assert!(alert.marker(7, 199, &camera).is_none());
        assert!(alert.marker(8, 202, &camera).is_none());
    }

    #[test]
    fn native_damage_marker_accounts_for_view_origin_and_retina_scale() {
        let source = (20., 40., 1920., 960.);
        let right = edge(Vec4::new(2., 0., 0., 1.), source, 1.).unwrap();
        assert_eq!(right.anchor(source, 960., 480.), Some((938., 240.)));
        let bottom = edge(Vec4::new(0., -2., 0., 1.), source, 1.).unwrap();
        assert_eq!(bottom.anchor(source, 960., 480.), Some((480., 458.)));
        assert_eq!(bottom.anchor(source, 50., 480.), None);
    }

    #[test]
    fn modern_damage_tracks_victim_direction_and_hides_visible_targets() {
        let view = (0., 0., 960., 480.);
        assert!(edge(Vec4::new(0.3, 0., 0., 1.), view, 1.).is_none());
        let left = edge(Vec4::new(-2., 1., 0., 1.), view, 1.).unwrap();
        assert_eq!((left.x, left.y, left.glyph), (0., 120., "‹"));
        let behind = edge(Vec4::new(0., -2., 0., -1.), view, 1.).unwrap();
        assert_eq!((behind.x, behind.y, behind.glyph), (480., 480., "⌄"));
    }
}
