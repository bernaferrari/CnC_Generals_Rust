//! Enhanced slide spray sources: wheels and tracks scrubbing loose or wet
//! ground on the presented frame. Stateless and presentation-only: it reads
//! the completed simulation pose and the saved ground surface, never writes
//! them, and Classic yields nothing.
#![cfg(feature = "game_client")]
use crate::game_logic::GameLogic;
use crate::presentation_frame::PresentationFrame;
use game_client::effects::particle_renderer::SlideSpray;
use glam::{Vec2, Vec3};

/// One spray source per side of the running gear for every presented
/// vehicle whose contacts slide past their onset or skid under hard braking.
pub(crate) fn capture(frame: &PresentationFrame, world: &GameLogic, sources: &mut Vec<SlideSpray>) {
    sources.clear();
    let rules = world.rules.motion_rules;
    if !rules.enhanced() || world.is_paused() {
        return;
    }
    let surface = world.battle.environment.ground_surface.as_ref();
    for o in &frame.objects {
        let Some(obj) = world.objects.get(&o.id) else { continue };
        let Some((slip, load)) = obj.contact_scrub(rules, surface) else { continue };
        contacts(obj, slip, load, sources);
    }
}

fn contacts(obj: &crate::game_logic::Object, slip: Vec2, load: f32, sources: &mut Vec<SlideSpray>) {
    let p = obj.get_position();
    let dir = obj.unit_direction_vector_2d();
    let geometry = obj.geometry_info();
    let (half_length, half_width) = if geometry.authored {
        (geometry.major_radius, geometry.minor_radius)
    } else {
        (obj.display.selection_radius, obj.display.selection_radius * 0.7)
    };
    let side = Vec2::new(-dir.y, dir.x) * (half_width * 0.75);
    // Material leaves the trailing half of the patch.
    let rear = dir * (-half_length * 0.35);
    let world_velocity = obj.physical_velocity();
    let velocity = Vec2::new(world_velocity.x, world_velocity.z);
    let single = obj.motion.locomotor.loco_appearance == crate::game_logic::LocomotorAppearance::Motorcycle;
    let offsets: &[(Vec2, u32)] = if single { &[(Vec2::ZERO, 0)] } else { &[(side, 0), (-side, 1)] };
    sources.extend(offsets
        .iter()
        .map(|&(offset, lane)| {
            let at = Vec2::new(p.x, p.z) + rear + offset;
            SlideSpray {
                // Host Y-up to the particle path's Z-up.
                contact: Vec3::new(at.x, at.y, obj.motion.surface.ground_height),
                velocity,
                slip,
                width: (half_width * 0.35).max(1.),
                load,
                in_water: false,
                seed: obj.id.0.wrapping_mul(2).wrapping_add(lane),
            }
        }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::ground_surface::GroundSurface;
    use crate::game_logic::{KindOf, LocomotorAppearance, Object, ObjectId, Team, ThingTemplate};
    use generals_sim::{material::Material, world_rules::MotionRules};

    fn slider(appearance: LocomotorAppearance, velocity: glam::Vec3, braking: bool) -> Object {
        let mut template = ThingTemplate::new("Slider");
        template.add_kind_of(KindOf::Vehicle);
        let mut unit = Object::new(template, ObjectId(31), Team::USA);
        unit.motion.locomotor.loco_appearance = appearance;
        unit.motion.surface.ground_height = 0.;
        unit.active_body_ledger.health.current = 100.;
        unit.set_position(glam::Vec3::new(50., 0., 50.));
        unit.set_orientation(0.);
        unit.movement.velocity = velocity;
        unit.motion.locomotor.is_braking = braking;
        unit
    }

    fn map(material: Material) -> GroundSurface {
        GroundSurface::new(16, 0, vec![material as u8; 256].into())
    }

    #[test]
    fn a_shock_and_a_motor_at_equal_speed_throw_the_same_spray() {
        let mud = map(Material::Mud);
        let mut vehicle = slider(LocomotorAppearance::Treads, Vec3::Z * 15., false);
        let scrub = |vehicle: &Object| vehicle.contact_scrub(MotionRules::Enhanced, Some(&mud)).unwrap();
        let driven = scrub(&vehicle);
        vehicle.motion.shock.stun_frames = 4;
        let (slip, load) = scrub(&vehicle);
        assert_eq!((slip, load), driven);
        let mut spray = Vec::new();
        contacts(&vehicle, slip, load, &mut spray);
        assert_eq!(spray.len(), 2);
        assert!(spray.iter().all(|source| source.velocity == Vec2::Y * 15.));
    }

    #[test]
    fn only_enhanced_contacts_past_the_onset_scrub() {
        use LocomotorAppearance::{Treads, WheelsFour};
        let enhanced = MotionRules::Enhanced;
        let sideways = glam::Vec3::Z * 8.;
        let mud = map(Material::Mud);
        let (slip, load) = slider(WheelsFour, sideways, false).contact_scrub(enhanced, Some(&mud)).unwrap();
        assert!(slip.y.abs() > 0. && slip.x.abs() < 1e-4 && load > 0.);
        // A gentle creep holds; Classic never scrubs.
        assert!(slider(WheelsFour, glam::Vec3::Z * 1., false).contact_scrub(enhanced, Some(&mud)).is_none());
        assert!(slider(WheelsFour, sideways, false).contact_scrub(MotionRules::Classic, Some(&mud)).is_none());
        // Faster slides throw more.
        let (_, fast) = slider(WheelsFour, sideways * 2., false).contact_scrub(enhanced, Some(&mud)).unwrap();
        assert!(fast > load);
        // Hard braking skids on loose ground, not on paving; tyres harder than tracks.
        let ahead = glam::Vec3::X * 25.;
        let tyre = slider(WheelsFour, ahead, true).contact_scrub(enhanced, Some(&mud)).unwrap().1;
        let track = slider(Treads, ahead, true).contact_scrub(enhanced, Some(&mud)).unwrap().1;
        assert!(tyre > track);
        assert!(slider(WheelsFour, ahead, true).contact_scrub(enhanced, Some(&map(Material::Concrete))).is_none());
        assert!(slider(WheelsFour, ahead, false).contact_scrub(enhanced, Some(&mud)).is_none());
        // Each side of the running gear sprays; a motorcycle has one track.
        let unit = slider(Treads, sideways, false);
        let mut spray = Vec::new();
        contacts(&unit, slip, load, &mut spray);
        assert_eq!(spray.len(), 2);
        spray.clear();
        contacts(
            &slider(LocomotorAppearance::Motorcycle, sideways, false),
            slip,
            load,
            &mut spray,
        );
        assert_eq!(spray.len(), 1);
    }
}
