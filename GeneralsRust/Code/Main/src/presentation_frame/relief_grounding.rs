//! Enhanced: draw ground-resting bodies on the dented ground.
//!
//! The terrain shader sinks the mesh into crater bowls and ruts by
//! `relief_sink` (render-only, up to `RELIEF_MAX_SINK`). Anything that rests
//! on the ground is lowered by the same amount, sampled on the CPU from the
//! same uploaded words (`GroundRelief::sink_at`), so a tank parked in a bowl
//! sits in it instead of hovering at the undented logic height. Logic Z stays
//! authoritative; only the drawn transform moves. Classic, structures,
//! aircraft, riders and anything off the logic ground (bridge decks, hover
//! heights, flight) draw exactly where logic puts them.

use super::unit_render::UnitRenderInput;
use generals_sim::environment::relief::GroundRelief;
use generals_sim::environment::EnvironmentField;
use glam::{Mat4, Vec2};

/// How far a body's logic height may sit from the logic ground (either way)
/// and still count as resting on it. Bridge decks and hover heights sit well
/// above; a wreck settling into the ground stays inside.
pub(crate) const GROUND_REST_TOLERANCE: f32 = 1.0;

/// A body at logic height `y` over logic ground `ground` (None when the map
/// height is unknown) rests on the ground unless its kind never does.
pub(crate) fn rests_on_ground(ground: Option<f32>, y: f32, never_grounded: bool) -> bool {
    !never_grounded
        && ground.is_some_and(|g| g.is_finite() && y.is_finite() && (y - g).abs() <= GROUND_REST_TOLERANCE)
}

/// The relief the terrain draw actually sinks by: only with Enhanced surface
/// detail on (the shader's `mode & 4`) and only once something marked it.
pub(crate) fn drawn_relief(enhanced_surface: bool, ground: Option<&EnvironmentField>) -> Option<&GroundRelief> {
    if !enhanced_surface {
        return None;
    }
    ground.filter(|g| !g.is_empty()).map(EnvironmentField::relief).filter(|r| !r.is_empty())
}

impl UnitRenderInput {
    /// Lower the drawn world matrix of a ground-resting body by the relief
    /// sink under it. Without a drawn relief, or for anything not resting on
    /// the ground, the matrix is returned untouched.
    pub(crate) fn relief_grounded(&self, matrix: Mat4, relief: Option<&GroundRelief>) -> Mat4 {
        let Some(relief) = relief.filter(|_| self.rests_on_ground) else {
            return matrix;
        };
        let sink = relief.sink_at(Vec2::new(self.position.x, self.position.z));
        let mut matrix = matrix;
        if sink < 0. {
            matrix.w_axis.y += sink;
        }
        matrix
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use generals_sim::environment::relief::RELIEF_MAX_SINK;
    use generals_sim::material::Material;
    use glam::Vec3;

    fn cratered() -> EnvironmentField {
        let mut field = EnvironmentField::new(Vec2::ZERO, 200., 200.);
        field.set_materials(|_| Material::Soil);
        for _ in 0..3 {
            field.crater(Vec2::splat(100.), 24., 1.2);
        }
        field
    }

    fn unit(position: Vec3, rests: bool) -> UnitRenderInput {
        let mut world = crate::game_logic::GameLogic::new();
        let id = crate::game_logic::ObjectId(7);
        world.add_object(crate::game_logic::Object::new(
            crate::game_logic::ThingTemplate::new("Resting"),
            id,
            crate::game_logic::Team::USA,
        ));
        let frame = crate::presentation_frame::PresentationFrame::try_build_from_logic(&mut world, 0).unwrap();
        let mut input = UnitRenderInput::from_renderable(frame.objects.iter().find(|o| o.id == id).unwrap());
        input.position = position;
        input.orientation = 0.7;
        input.rests_on_ground = rests;
        input
    }

    #[test]
    fn only_bodies_on_the_logic_ground_rest_on_it() {
        assert!(rests_on_ground(Some(12.), 12., false));
        assert!(rests_on_ground(Some(12.), 12.9, false));
        assert!(rests_on_ground(Some(12.), 11.2, false), "a wreck settling in");
        assert!(!rests_on_ground(Some(12.), 30., false), "a bridge deck");
        assert!(!rests_on_ground(Some(12.), 14.5, false), "a hover height");
        assert!(!rests_on_ground(Some(12.), 12., true), "structures, aircraft, riders");
        assert!(!rests_on_ground(None, 0., false), "unknown map height");
        assert!(!rests_on_ground(Some(f32::NAN), 0., false));
    }

    #[test]
    fn classic_and_unmarked_ground_draw_at_logic_height_bit_for_bit() {
        let field = cratered();
        let input = unit(Vec3::new(100., 3., 100.), true);
        let logic = input.world_matrix();
        assert!(drawn_relief(false, Some(&field)).is_none(), "Classic never sinks");
        let classic = input.relief_grounded(logic, drawn_relief(false, Some(&field)));
        assert_eq!(classic.to_cols_array().map(f32::to_bits), logic.to_cols_array().map(f32::to_bits));
        let mut blank = EnvironmentField::new(Vec2::ZERO, 200., 200.);
        blank.set_materials(|_| Material::Soil);
        assert!(drawn_relief(true, Some(&blank)).is_none());
        assert!(drawn_relief(true, None).is_none());
    }

    #[test]
    fn a_resting_body_sinks_with_the_bowl_and_nothing_else_moves() {
        let field = cratered();
        let relief = drawn_relief(true, Some(&field)).expect("Enhanced relief");
        let centre = Vec3::new(100., 3., 100.);
        let tank = unit(centre, true);
        let logic = tank.world_matrix();
        let drawn = tank.relief_grounded(logic, Some(relief));
        let sink = relief.sink_at(Vec2::new(centre.x, centre.z));
        assert!(sink < -1. && sink >= -RELIEF_MAX_SINK, "{sink}");
        assert_eq!(drawn.w_axis.y, logic.w_axis.y + sink);
        assert_eq!((drawn.x_axis, drawn.y_axis, drawn.z_axis), (logic.x_axis, logic.y_axis, logic.z_axis));
        assert_eq!((drawn.w_axis.x, drawn.w_axis.z), (logic.w_axis.x, logic.w_axis.z));

        // A bridge deck, aircraft or structure over the same bowl stays put.
        let deck = unit(centre + Vec3::Y * 20., false);
        assert_eq!(deck.relief_grounded(deck.world_matrix(), Some(relief)), deck.world_matrix());
        // The thrown-up rim never lifts anything.
        let rim = Vec3::new(100. + 0.8 * 24. * 1.05, 3., 100.);
        let on_rim = unit(rim, true);
        assert!(field.relief().height_at(Vec2::new(rim.x, rim.z)) > 0.);
        assert_eq!(on_rim.relief_grounded(on_rim.world_matrix(), Some(relief)), on_rim.world_matrix());
        // Far from the bowl nothing changes.
        let away = unit(Vec3::new(20., 3., 20.), true);
        assert_eq!(away.relief_grounded(away.world_matrix(), Some(relief)), away.world_matrix());
    }
}
