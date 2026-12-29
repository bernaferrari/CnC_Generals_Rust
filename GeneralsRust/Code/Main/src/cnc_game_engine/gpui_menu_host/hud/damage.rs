//! Offscreen damage points to the local casualty, never its attacker.
use super::*;
use crate::game_logic::ObjectId;
use crate::presentation_frame::{PresentationEvent, PresentationFrame};
use game_engine::common::game_common::LOGICFRAMES_PER_SECOND;
use glam::{Vec3, Vec4};
use std::collections::VecDeque;

// A warning belongs to a fight, while the history retains individual losses.
// Keep the first location fixed so a moving column cannot drag a click target.
const FIGHT_RADIUS: f32 = 280.;
const QUIET_TICKS: u32 = 8 * LOGICFRAMES_PER_SECOND;

struct Fight {
    target: ObjectId,
    position: Vec3,
    last_hit: u32,
    building: bool,
    grouped: bool,
    seen: bool,
}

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
    fights: VecDeque<Fight>,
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
        self.session == Some((epoch, frame.local.player_id)) && self.tick <= frame.frame.0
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
                .filter(|p| p.local.player_id == frame.local.player_id && p.frame.0 == self.tick)
        } else {
            *self = Self {
                session: Some((epoch, frame.local.player_id)),
                ..Self::default()
            };
            None
        };
        self.tick = frame.frame.0;
        self.entries.retain(|a| self.tick - a.tick < HISTORY_AGE);
        self.expire_quiet_fights();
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
            let current = frame.objects.by_id(target);
            let Some(victim) = current.or_else(|| previous?.objects.by_id(target)) else {
                continue;
            };
            if !frame.is_owned_by_local(victim)
                || victim.construction.sold
                || !(victim.is_unit || victim.is_structure)
                || !victim.position.is_finite()
                || !victim.orientation.is_finite()
            {
                continue;
            }
            if matches!(event, PresentationEvent::DamageApplied { .. }) {
                self.hit(target, victim.position, victim.is_structure);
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
            if self.entries.len() > HISTORY_LIMIT {
                // Damage spam must not bury the rebuild action for a lost building.
                let i = self
                    .entries
                    .iter()
                    .rposition(|a| !(a.building && a.lost))
                    .unwrap_or(HISTORY_LIMIT);
                self.entries.remove(i);
            }
        }
    }

    fn expire_quiet_fights(&mut self) {
        self.fights.retain(|a| self.tick - a.last_hit < QUIET_TICKS);
    }

    fn hit(&mut self, target: ObjectId, position: Vec3, building: bool) {
        if let Some(fight) = self.fights.iter_mut().find(|f| {
            (f.position - position).with_y(0.).length_squared() <= FIGHT_RADIUS * FIGHT_RADIUS
        }) {
            fight.last_hit = self.tick;
            fight.grouped |= fight.target != target;
            // Prefer a threatened building in a new fight. Once presented,
            // neither another casualty nor a death can move the button.
            if building && !fight.building && !fight.seen {
                fight.target = target;
                fight.position = position;
                fight.building = true;
            }
            return;
        }
        if self.fights.len() == HISTORY_LIMIT {
            let Some(oldest) = self
                .fights
                .iter()
                .enumerate()
                .min_by_key(|(_, f)| f.last_hit)
                .filter(|(_, f)| self.tick - f.last_hit >= 2 * LOGICFRAMES_PER_SECOND)
                .map(|(i, _)| i)
            else {
                return;
            };
            self.fights.remove(oldest);
        }
        self.fights.push_back(Fight {
            target,
            position,
            building,
            grouped: false,
            last_hit: self.tick,
            seen: false,
        });
    }

    fn present(
        &mut self,
        active: &mut Option<Alert>,
        epoch: u64,
        camera: &crate::presentation_frame::camera::SessionCamera,
        lifetime: u32,
    ) {
        let tick = self.tick;
        if active
            .as_ref()
            .is_some_and(|a| a.marker(epoch, tick, camera).is_none())
        {
            *active = None;
        }
        // Seeing an area acknowledges it, including queued incidents. Keep
        // separate fronts in arrival order, giving buildings first priority.
        let mut next: Option<(&mut Fight, Alert)> = None;
        for fight in self.fights.iter_mut().filter(|f| !f.seen) {
            let alert = Alert {
                epoch,
                tick,
                position: fight.position,
                target: fight.target,
                lifetime,
            };
            if alert.marker(epoch, tick, camera).is_none() {
                fight.seen = true;
            } else if active.is_none()
                && next
                    .as_ref()
                    .is_none_or(|(f, _)| fight.building && !f.building)
            {
                next = Some((fight, alert));
            }
        }
        if let Some((fight, alert)) = next {
            fight.seen = true;
            *active = Some(alert);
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
    ) -> Option<(f32, f32, &'static str, f32, Vec3, Option<ObjectId>)> {
        let host = self.application.gpui_menu.as_ref()?;
        let alert = host.damage.as_ref()?;
        let frame = self.last_presentation_frame.as_ref()?;
        if !self.modern_production_enabled()
            || !self.lookat_input_enabled()
            || self.control.game_client.diplomacy().is_active()
            || self.control.control_bar.get_science_state().is_visible
            || self.orders.pending_structure_placement.is_some()
            || self.modern_setting("ModernDamage", 1) == 0
        {
            return None;
        }
        let camera = self.displayed_camera();
        let marker = alert.marker(self.render.host_direct_visual_world_epoch, frame.frame.0, camera)?;
        let (x, y) = marker.anchor(camera.viewport.pixel_rect(), width, height)?;
        Some((
            x,
            y,
            marker.glyph,
            marker.opacity,
            alert.position,
            // A fight involving several victims has no single health bar.
            (!host
                .alert_history
                .fights
                .iter()
                .any(|f| f.target == alert.target && f.position == alert.position && f.grouped))
            .then_some(alert.target),
        ))
    }

    pub(in crate::cnc_game_engine) fn observe_modern_damage(&mut self, frame: &PresentationFrame) {
        if !self.modern_production_enabled() || frame.captions.cinematic_letterbox || !frame.local.is_alive {
            if let Some(host) = self.application.gpui_menu.as_mut() {
                host.damage = None;
                host.alert_history = AlertHistory::default();
            }
            return;
        }
        let mode = self.modern_setting("ModernDamage", 1);
        let preview = mode == 1;
        let Some(host) = self.application.gpui_menu.as_mut() else {
            return;
        };
        let camera = &self.game_logic.view.session_view.camera;
        let epoch = self.render.host_direct_visual_world_epoch;
        if !host.alert_history.current(epoch, frame) {
            host.damage = None;
        }
        host.alert_history.observe(
            epoch,
            frame,
            self.last_presentation_frame.as_deref(),
            self.game_logic.host(),
        );
        if self.orders.pending_structure_placement.is_none() {
            host.alert_history.rebuilding = None;
        }
        if mode == 0 {
            host.damage = None;
            host.alert_history.fights.clear();
            return;
        }
        host.alert_history.present(
            &mut host.damage,
            epoch,
            camera,
            if preview { 120 } else { 45 },
        );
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
        assert_eq!(
            history.entries[0].footprint,
            Some(world.placement_preview_facts("TestPlant").1)
        );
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
    fn modern_damage_pins_the_first_fight_queues_the_base_and_waits_for_quiet() {
        let mut camera = crate::presentation_frame::camera::SessionCamera::default();
        camera.view_matrix = glam::Mat4::IDENTITY;
        camera.projection_matrix = glam::Mat4::IDENTITY;
        let mut history = AlertHistory::default();
        let mut active = None;
        let start = Vec3::X * 800.;
        for tick in 0..360 {
            history.tick = tick;
            history.expire_quiet_fights();
            for id in 0..100 {
                history.hit(
                    ObjectId(id),
                    start + Vec3::Z * ((id + tick) % 100) as f32,
                    false,
                );
            }
            if tick == 12 {
                history.hit(ObjectId(123), -start, false);
                history.hit(ObjectId(124), -start + Vec3::Z, true);
            }
            history.present(&mut active, 1, &camera, 120);
            match tick {
                0..=119 => {
                    let a = active.as_ref().unwrap();
                    assert_eq!((a.target, a.position, a.tick), (ObjectId(0), start, 0));
                }
                120..=239 => assert_eq!(active.as_ref().unwrap().target, ObjectId(124)),
                _ => assert!(active.is_none(), "a continuous battle only alerts once"),
            }
        }
        assert_eq!(history.fights.len(), 1);
        assert!(history.fights.front().unwrap().grouped);
        history.tick += QUIET_TICKS;
        history.expire_quiet_fights();
        history.hit(ObjectId(202), start, false);
        history.present(&mut active, 1, &camera, 120);
        assert_eq!(active.unwrap().target, ObjectId(202));
    }

    #[test]
    fn modern_damage_visiting_a_fight_acknowledges_even_an_ongoing_attack() {
        let mut camera = crate::presentation_frame::camera::SessionCamera::default();
        camera.view_matrix = glam::Mat4::IDENTITY;
        camera.projection_matrix = glam::Mat4::IDENTITY;
        let mut history = AlertHistory::default();
        let mut active = None;
        history.hit(ObjectId(1), Vec3::X * 500., false);
        history.present(&mut active, 1, &camera, 45);
        assert!(active.is_some());
        camera.view_matrix = glam::Mat4::from_translation(-Vec3::X * 500.);
        history.present(&mut active, 1, &camera, 45);
        assert!(active.is_none());
        camera.view_matrix = glam::Mat4::IDENTITY;
        history.hit(ObjectId(2), Vec3::X * 520., false);
        history.present(&mut active, 1, &camera, 45);
        assert!(active.is_none());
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
