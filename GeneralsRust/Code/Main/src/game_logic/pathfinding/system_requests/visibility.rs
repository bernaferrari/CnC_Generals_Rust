//! Firing lines, visibility and terrain height sampling.
use super::*;

impl PathfindingSystem {
    pub fn is_attack_view_blocked(
        &self,
        from: Vec3,
        to: Vec3,
        ground_source: &PathfindingGround<'_>,
    ) -> bool {
        self.is_attack_view_blocked_for(from, to, None, None, ground_source)
    }

    /// C++ `TheAI->getAiData()->m_attackUsesLineOfSight` (default true).
    pub(in crate::game_logic) fn set_ai_definitions(
        &mut self,
        definitions: std::sync::Arc<game_engine::common::ini::AIData>,
    ) {
        // CPP Pathfinder::reset/newMap admits the effective authored wall height
        // (AIPathfind.cpp:3873,4526), independently of wall-piece geometry.
        self.grid.set_wall_height(definitions.wall_height);
        self.ai_definitions = definitions;
    }

    pub(in super::super) fn attack_uses_line_of_sight(&self) -> bool {
        self.ai_definitions.attack_uses_line_of_sight
    }

    /// C++ `Pathfinder::isAttackViewBlockedByObstacle` leftover gates + static Bresenham.
    pub fn is_attack_view_blocked_for(
        &self,
        from: Vec3,
        to: Vec3,
        attacker: Option<&Object>,
        victim: Option<&Object>,
        ground_source: &PathfindingGround<'_>,
    ) -> bool {
        if !self.attack_uses_line_of_sight() {
            return false;
        }
        if let Some(atk) = attacker {
            if !atk.is_kind_of(KindOf::AttackNeedsLineOfSight) {
                return false;
            }
        }
        if let Some(v) = victim {
            // C++ isSignificantlyAboveTerrain — do not LOS-check flying victims.
            if v.is_significantly_above_terrain() {
                return false;
            }
        }
        // LOS_TERRAIN: leftover is_attack_view_blocked_by_obstacle
        // (skip Immobile — cannot path around terrain blockage).
        if let Some(atk) = attacker {
            if !atk.is_kind_of(KindOf::Immobile) {
                let has_weapon = atk.armament.weapon.is_some() || atk.armament.secondary_weapon.is_some();
                if has_weapon {
                    // leftover Weapon::is_clear_goal_firing_line_of_sight_terrain
                    // uses GeometryInfo::getMaxHeightAbovePosition as the eye.
                    let eye_from = Self::leftover_firing_los_eye_y(atk, from.y);
                    let eye_to = victim
                        .map(|v| Self::leftover_firing_los_eye_y(v, to.y))
                        .unwrap_or(to.y);
                    if !self.is_clear_line_of_sight_terrain(
                        Vec3::new(from.x, eye_from, from.z),
                        Vec3::new(to.x, eye_to, to.z),
                        ground_source,
                    ) {
                        return true;
                    }
                } else if !self.is_clear_line_of_sight_terrain(from, to, ground_source) {
                    // leftover: no current weapon → terrain.is_clear_line_of_sight
                    return true;
                }
            }
        }
        let mut skip_ids = [0u32; 5];
        let mut skip_len = 0usize;
        if let Some(atk) = attacker {
            skip_ids[skip_len] = atk.id.0;
            skip_len += 1;
            if let Some(c) = atk.transit.contained_by {
                skip_ids[skip_len] = c.0;
                skip_len += 1;
            }
            if let Some(p) = atk.work.producer_id {
                skip_ids[skip_len] = p.0;
                skip_len += 1;
            }
        }
        if let Some(v) = victim {
            skip_ids[skip_len] = v.id.0;
            skip_len += 1;
            if let Some(p) = v.work.producer_id {
                skip_ids[skip_len] = p.0;
                skip_len += 1;
            }
        }
        let skip_ids = &skip_ids[..skip_len];
        let skip_count = if attacker.is_some() {
            let layer = self.grid.layer_for_destination(from, ground_source);
            if !matches!(
                layer,
                PathfindLayerEnum::Ground | PathfindLayerEnum::Invalid
            ) {
                3
            } else {
                0
            }
        } else {
            0
        };
        self.grid
            .is_attack_view_blocked_static_ex(from, to, skip_count, skip_ids)
    }

    pub(in super::super) fn sample_terrain_height(
        &self,
        x: f32,
        z: f32,
        ground_source: &PathfindingGround<'_>,
    ) -> f32 {
        ground_source.height_at(Vec3::new(x, 0.0, z))
    }

    /// Leftover `Weapon::is_clear_goal_firing_line_of_sight_terrain` eye:
    /// `GeometryInfo::getMaxHeightAbovePosition` when authored, else selection radius.
    pub(in super::super) fn leftover_firing_los_eye_y(obj: &Object, pos_y: f32) -> f32 {
        let geom = &(*obj.geometry_info());
        let h = if geom.authored {
            geom.max_height_above_position()
        } else {
            obj.display.selection_radius.max(1.0)
        };
        pos_y + h
    }

    /// C++ `Weapon::isClearGoalFiringLineOfSightTerrain` residual (height samples).
    /// Fail-open when leftover terrain is empty and no cache is installed.
    pub fn is_clear_line_of_sight_terrain(
        &self,
        from: Vec3,
        to: Vec3,
        ground_source: &PathfindingGround<'_>,
    ) -> bool {
        let dx = to.x - from.x;
        let dz = to.z - from.z;
        let dist_xz = (dx * dx + dz * dz).sqrt();
        if dist_xz <= 0.001 {
            return true;
        }
        let from_y = from.y;
        let to_y = to.y;
        let step_len = 10.0_f32;
        let steps = (dist_xz / step_len).ceil().clamp(2.0, 512.0) as u32;
        const CLEARANCE: f32 = 5.0;
        for i in 1..steps {
            let tfrac = i as f32 / steps as f32;
            let x = from.x + dx * tfrac;
            let z = from.z + dz * tfrac;
            let expected_y = from_y + (to_y - from_y) * tfrac;
            if self.sample_terrain_height(x, z, ground_source) > expected_y + CLEARANCE {
                return false;
            }
        }
        true
    }
}
