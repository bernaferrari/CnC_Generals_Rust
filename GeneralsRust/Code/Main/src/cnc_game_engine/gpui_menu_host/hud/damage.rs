//! Offscreen damage points to the local casualty, never its attacker.
use super::*;
use crate::presentation_frame::{PresentationEvent, PresentationFrame};
use glam::{Vec3, Vec4};

pub(in crate::cnc_game_engine::gpui_menu_host) struct Alert {
    epoch: u64,
    tick: u32,
    position: Vec3,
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
    ) -> Option<(f32, f32, &'static str, f32, Vec3)> {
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
        let camera = &self.game_logic.session_view.camera;
        let marker = alert.marker(self.host_direct_visual_world_epoch, frame.frame.0, camera)?;
        let (x, y) = marker.anchor(camera.viewport.pixel_rect(), width, height)?;
        Some((x, y, marker.glyph, marker.opacity, alert.position))
    }

    pub(in crate::cnc_game_engine) fn observe_modern_damage(&mut self, frame: &PresentationFrame) {
        if !self.modern_production_enabled()
            || self.modern_setting("ModernDamage", 1) == 0
            || frame.cinematic_letterbox
            || !frame.local_is_alive
        {
            if let Some(host) = self.gpui_menu.as_mut() {
                host.damage = None;
            }
            return;
        }
        let Some(host) = self.gpui_menu.as_mut() else {
            return;
        };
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
                host.damage = Some(Alert {
                    epoch: self.host_direct_visual_world_epoch,
                    tick: frame.frame.0,
                    position: victim.position,
                });
                break;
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
        if self.epoch != epoch || age >= 45 {
            return None;
        }
        let clip = camera.projection_matrix * camera.view_matrix * self.position.extend(1.);
        edge(
            clip,
            camera.viewport.pixel_rect(),
            ((45 - age) as f32 / 15.).min(1.),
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
