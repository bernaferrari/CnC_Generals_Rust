//! Dragon Tank FireWall integration for the receiving world.

pub use generals_sim::firewall::*;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{ObjectId, Team};
    use glam::Vec3;

    #[test]
    fn build_segments_form_line_toward_target() {
        let segs = HostFireWallRegistry::build_segments(
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(100.0, 0.0, 0.0),
        );
        assert!(
            segs.len() >= 3,
            "expected multiple segments, got {}",
            segs.len()
        );
        // First segment starts near FIREWALL_START_OFFSET along +X.
        assert!((segs[0].position.x - FIREWALL_START_OFFSET).abs() < 0.1);
        assert!(segs.last().unwrap().position.x > segs[0].position.x);
        for s in &segs {
            assert!((s.position.z).abs() < 0.1);
            assert!((s.radius - FIREWALL_SEGMENT_RADIUS).abs() < 0.01);
        }
    }

    #[test]
    fn activate_and_tick_damages_enemy_on_line() {
        let mut reg = HostFireWallRegistry::new();
        let id = reg.activate(
            ObjectId(1),
            Team::China,
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(80.0, 0.0, 0.0),
            0,
            false,
        );
        assert_eq!(reg.activations(), 1);
        assert_eq!(reg.damage_applications, 0);
        assert_eq!(reg.active_count(), 1);
        assert_eq!(reg.active_walls()[0].id, id);

        // Enemy on the line near first segment.
        let first = reg.active_walls()[0].segments[0].position;
        let objects = vec![
            (ObjectId(1), Vec3::new(0.0, 0.0, 0.0), Team::China, true),
            (ObjectId(2), first, Team::GLA, true),
            (ObjectId(3), Vec3::new(0.0, 0.0, 500.0), Team::GLA, true),
        ];
        let mut reads = 0;
        let plans = reg.plan_due_ticks_with_objects(0, || {
            reads += 1;
            &objects
        });
        assert_eq!(reads, 1);
        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].hits.len(), 1);
        assert_eq!(plans[0].hits[0].target_id, ObjectId(2));
        assert!((plans[0].hits[0].damage - FIREWALL_DAMAGE_PER_TICK).abs() < 0.01);

        reg.record_tick_complete(id, FIREWALL_DAMAGE_PER_TICK, 1, 0, 0);
        assert!(reg.plan_due_ticks_with_objects::<[(ObjectId, Vec3, Team, bool); 0]>(1, || {
            panic!("a firewall between pulses must not observe the object roster")
        }).is_empty());
        assert_eq!(reg.damage_applications, 1);
        assert!(reg.total_damage_applied > 0.0);
        assert_eq!(
            reg.active_walls()[0].next_tick_frame,
            FIREWALL_TICK_INTERVAL_FRAMES
        );

        // Not due again until interval elapses.
        assert!(reg.plan_due_ticks(1, &objects).is_empty());
        assert!(
            !reg.plan_due_ticks(FIREWALL_TICK_INTERVAL_FRAMES, &objects)
                .is_empty()
        );
    }

    #[test]
    fn prune_expired_after_duration() {
        let mut reg = HostFireWallRegistry::new();
        reg.activate(
            ObjectId(1),
            Team::China,
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(50.0, 0.0, 0.0),
            10,
            false,
        );
        reg.prune_expired(10 + FIREWALL_DURATION_FRAMES - 1);
        assert_eq!(reg.active_count(), 1);
        reg.prune_expired(10 + FIREWALL_DURATION_FRAMES);
        assert_eq!(reg.active_count(), 0);
        assert_eq!(reg.expirations, 1);
    }

    #[test]
    fn firewall_black_napalm_upgraded_damage() {
        assert!((HostFireWallRegistry::wall_damage_per_tick(false) - 4.0).abs() < 0.01);
        assert!((HostFireWallRegistry::wall_damage_per_tick(true) - 5.0).abs() < 0.01);
        assert_eq!(
            HostFireWallRegistry::wall_segment_template(true),
            "FireWallSegmentUpgraded"
        );
        assert_eq!(
            HostFireWallRegistry::wall_segment_template(false),
            "FireWallSegment"
        );

        let mut reg = HostFireWallRegistry::new();
        let id = reg.activate(
            ObjectId(1),
            Team::China,
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(80.0, 0.0, 0.0),
            0,
            true,
        );
        assert_eq!(reg.upgraded_activations, 1);
        let wall = reg.active_walls().iter().find(|w| w.id == id).unwrap();
        assert!(wall.upgraded);

        let seg = wall.segments[0].position;
        let plans = reg.plan_due_ticks(0, &[(ObjectId(99), seg, Team::USA, true)]);
        assert_eq!(plans.len(), 1);
        assert!((plans[0].hits[0].damage - 5.0).abs() < 0.01);
    }
    #[test]
    fn firewall_inch_forward_crawls_segments() {
        let mut reg = HostFireWallRegistry::new();
        let id = reg.activate(
            ObjectId(1),
            Team::China,
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(100.0, 0.0, 0.0),
            0,
            false,
        );
        let before = reg
            .active_walls()
            .iter()
            .find(|w| w.id == id)
            .unwrap()
            .segments[0]
            .position;
        reg.crawl_segments();
        let after = reg
            .active_walls()
            .iter()
            .find(|w| w.id == id)
            .unwrap()
            .segments[0]
            .position;
        assert!((after.x - before.x - FIREWALL_INCH_PER_FRAME).abs() < 0.001);
        assert!((after.z - before.z).abs() < 0.001);
        assert!(reg.crawl_steps >= 1);
        let (dx, dz) = reg.inch_step_for_wall(id).unwrap();
        assert!((dx - FIREWALL_INCH_PER_FRAME).abs() < 0.001);
        assert!(dz.abs() < 0.001);
    }
}
