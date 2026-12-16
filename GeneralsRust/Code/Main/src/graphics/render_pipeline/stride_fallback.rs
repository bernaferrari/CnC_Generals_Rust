//! Enhanced walk cadence for locomotion clips authored without
//! `DistanceCovered`. C++ `W3DModelDraw::adjustAnimSpeedToMovementSpeed`
//! leaves those clips at their fixed HAnim rate, so a unit slowed by mud or
//! damage slides its feet. Enhanced assumes the authored rate matches the
//! unit's full speed and scales the cadence by the fraction it reaches.
//! Classic, clips that already carry a stride distance, and non-walk clips
//! keep the original path.

use super::pipeline_drawable_state::movement_synced_animation_multiplier;
use crate::presentation_frame::RenderableObject;
use glam::Vec2;

/// Walk and run clip suffixes in retail infantry and vehicle models.
fn is_walk_clip(name: &str) -> bool {
    let upper = name.to_ascii_uppercase();
    ["_WKA", "_WKB", "_WKC", "_WLK", "_WALK", "_RNA", "_RNB", "_RUN", "_CRWL", "_CRAWL"]
        .iter()
        .any(|suffix| upper.contains(suffix))
}

/// Ground-speed playback multiplier, or `None` to leave the rate as is.
pub(super) fn walk_cadence_multiplier(
    draw_model: &crate::assets::AuthoredDrawModel,
    animation_name: &str,
    num_frames: u32,
    frame_rate: f32,
    animation_object: Option<&RenderableObject>,
) -> Option<f32> {
    let synced = movement_synced_animation_multiplier(
        draw_model,
        animation_name,
        num_frames,
        frame_rate,
        animation_object,
    );
    if synced.is_some() {
        return synced;
    }
    let obj = animation_object.filter(|obj| obj.stride_from_speed)?;
    inferred_cadence(animation_name, obj.move_max_speed, Vec2::new(obj.velocity.x, obj.velocity.z).length())
}

fn inferred_cadence(animation_name: &str, max_speed: f32, speed: f32) -> Option<f32> {
    if !is_walk_clip(animation_name) || !(max_speed > 0.5) || !speed.is_finite() {
        return None;
    }
    Some((speed / max_speed).clamp(0.15, 1.5))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walk_clips_without_stride_follow_the_fraction_of_full_speed() {
        assert_eq!(inferred_cadence("AIRngr_WKA", 20., 20.), Some(1.));
        assert_eq!(inferred_cadence("AIRngr_RUN", 20., 13.), Some(0.65));
        assert_eq!(inferred_cadence("AIRngr_WKA", 20., 0.), Some(0.15));
        assert_eq!(inferred_cadence("AIRngr_IDLA", 20., 10.), None, "idles keep their rate");
        assert_eq!(inferred_cadence("AIRngr_WKA", 0., 10.), None, "no authored speed, no guess");
    }
}
