import unittest

from check_motion_writes import production_writes


class MotionWrites(unittest.TestCase):
    def test_reject_reset_compound_axis_and_borrow(self):
        source = """unit.movement.velocity = next;
            unit.movement.velocity += drift;
            unit.movement.velocity.z *= drag;
            unit.movement.velocity[axis] -= slip;
            edit(&mut unit.movement.velocity);
            other.movement
                .velocity.y = lift;
        """
        self.assertEqual(production_writes(source), [1, 2, 3, 4, 5, 6])

    def test_reads_and_descriptions_are_allowed(self):
        source = '''
            let stopped = unit.movement.velocity == Vec3::ZERO;
            // unit.movement.velocity = old;
            log::info!("unit.movement.velocity = {}", unit.physical_velocity());
            actor.set_physical_velocity(unit.movement.velocity);
        '''
        self.assertEqual(production_writes(source), [])

    def test_embedded_fixtures_do_not_exempt_later_production_code(self):
        source = """#[cfg(test)]
            mod tests {
                fn bad_input() { unit.movement.velocity = Vec3::NAN; }
            }
            #[test]
            fn raw_value() { actor.movement.velocity.x = f32::MAX; }
            fn update() { actor.movement.velocity.x = 0.; }
        """
        self.assertEqual(production_writes(source), [7])

    def test_test_module_in_another_file_only_exempts_its_declaration(self):
        source = """#[cfg(test)]
            #[path = "movement_fixtures.rs"]
            mod fixtures;
            fn update() { unit.movement.velocity.z *= drag; }
        """
        self.assertEqual(production_writes(source), [4])
