//! Nobody parks under fire he cannot answer. A tank shot at by a helicopter,
//! or a truck by anyone, drives to the nearest friend who can shoot back, or
//! else out of the line of fire, and returns once it has been quiet.
//!
//! Enhanced rules only.
use super::{AIState, GameLogic, KindOf, Object, ObjectId};
use generals_game_domain::math::PortableMath as _;
use glam::{Vec2, Vec3, Vec3Swizzles};

/// Quiet for this long, and he goes back to where he stood.
const QUIET: u32 = 300;
/// Between one dash and the next.
const BREATH: u32 = 75;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(super) struct Dodge { post: Vec3, since: u32, hit: u32 }

fn drives(o: &Object) -> bool {
    o.is_kind_of(KindOf::Vehicle) && !o.is_kind_of(KindOf::Aircraft) && !o.is_kind_of(KindOf::Immobile)
        && o.is_alive() && !o.status.destroyed && o.can_move() && !o.is_disabled() && o.transit.contained_by.is_none()
        && o.owner_player_id.is_some() && !o.is_kind_of(KindOf::IgnoredInGui)
}

/// Whether he has a weapon against that at all, near or far.
fn answers(o: &Object, foe: &Object) -> bool {
    if foe.is_effectively_stealthed() && !o.status.weapon.ignoring_stealth { return false; }
    let mask = foe.weapon_target_anti_mask();
    (0..3).any(|slot| o.armament.slot(slot).is_some_and(|w| w.damage > 0. && !o.slot_uses_disarm(slot)
        && o.weapon_allows_target_anti_mask(w, Some(slot), mask)))
}

impl GameLogic {
    pub(super) fn dodge(&mut self) {
        let now = self.timing.frame;
        let hit: Vec<_> = self.objects.registered().filter_map(|(_, o)| {
            let when = o.active_body_ledger.last_damage_timestamp.filter(|&t| t + 16 > now)?;
            let by = o.condition.damage.last_damage_source.filter(|_| drives(o))?;
            // Whoever is busy with an order carries on with it.
            (o.ai_state() == AIState::Idle && o.targeting.target.is_none() && !o.status.using_ability).then_some((o.id, by, when))
        }).collect();
        let mut dodges = std::mem::take(&mut self.logistics.field_operations.fieldcraft.room.dodges);
        for (id, by, when) in hit {
            if let Some(d) = dodges.get_mut(&id) {
                d.hit = when;
                if now < d.since + BREATH { continue; }
            }
            let Some((from, to)) = self.refuge(id, by) else { continue };
            if self.unit_command_script_move_to(id, to) {
                let d = dodges.entry(id).or_insert(Dodge { post: from, since: now, hit: when });
                d.since = now;
            }
        }
        dodges.retain(|&id, d| {
            let Some(o) = self.objects.get(&id).filter(|o| drives(o)) else { return false };
            // Anybody else's order settles where he belongs.
            if o.orders.last_command_source != super::host_command_button_hunt::HUNT_CMD_FROM_SCRIPT || o.targeting.target.is_some() { return false; }
            if o.ai_state() == AIState::Moving || now < d.hit + QUIET + id.0 % 40 { return true; }
            if o.ai_state() == AIState::Idle && o.get_position().xz().distance(d.post.xz()) > 12. {
                let post = d.post;
                self.unit_command_script_move_to(id, post);
            }
            false
        });
        self.logistics.field_operations.fieldcraft.room.dodges = dodges;
    }

    /// Where he stands, and where he is better off. None if he can answer.
    fn refuge(&self, id: ObjectId, by: ObjectId) -> Option<(Vec3, Vec3)> {
        use game_engine::common::game_common::Relationship::{Allies, Enemies};
        let me = self.objects.get(&id)?;
        let foe = self.objects.get(&by).filter(|f| f.is_alive() && f.transit.contained_by.is_none())?;
        if answers(me, foe) || self.object_relationship(me, foe) != Enemies { return None; }
        let (at, danger) = (me.get_position(), foe.get_position());
        let guard = self.partition_manager.ids_in_radius(at.x, at.z, 450.).into_iter().filter_map(|raw| {
            let o = self.objects.get(&ObjectId(raw))?;
            if o.id == id || !o.is_alive() || o.transit.contained_by.is_some() || o.status.under_construction || o.is_kind_of(KindOf::Aircraft)
                || !o.can_attack() || self.object_relationship(me, o) != Allies || !answers(o, foe) { return None; }
            Some((o.get_position().distance_squared(at), o.id, o.get_position().xz(), o.geometry_info().bounding_circle_radius()))
        }).min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        let away = (at.xz() - danger.xz()).try_normalize().unwrap_or(Vec2::X);
        let own = me.geometry_info().bounding_circle_radius();
        let goal = match guard {
            // Behind his back, as the enemy sees it.
            Some((_, _, spot, size)) => {
                let behind = (spot - danger.xz()).try_normalize().unwrap_or(away);
                spot + behind * (size + own + 12.)
            }
            None => at.xz() + away * 130.,
        };
        // He is as safe as he gets already.
        if guard.is_some() && goal.distance(at.xz()) < 45. { return None; }
        let grid = &self.pathfinding_system.grid;
        let surfaces = if me.motion.locomotor.locomotor_surfaces == 0 { generals_sim::pathfinding::SURFACE_GROUND } else { me.motion.locomotor.locomotor_surfaces };
        [0., 0.5, -0.5, 1., -1., 1.5, -1.5].into_iter().find_map(|turn| {
            let to = match guard {
                Some((_, _, spot, _)) => spot + Vec2::from_angle(turn).rotate(goal - spot),
                None => at.xz() + Vec2::from_angle(turn).rotate(goal - at.xz()),
            };
            let to = Vec3::new(to.x, at.y, to.y);
            let cell = grid.world_to_grid(to);
            (grid.is_valid_pos(cell) && grid.cell_passable_for(cell, surfaces, false) && grid.quick_path_exists(at, to)
                && self.peril(to.xz()) < 0.04).then_some((at, to))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{Player, Team, ThingTemplate, Weapon};
    use generals_sim::world_rules::MotionRules;

    #[test]
    fn a_tank_leaves_the_gunship_behind_and_keeps_his_post_in_mind() {
        let mut world = GameLogic::new();
        world.rules.motion_rules = MotionRules::Enhanced;
        world.pathfinding_system.grid = crate::game_logic::PathfindingGrid::new(640., 640., 10.);
        for (id, team) in [(0, Team::USA), (1, Team::GLA)] {
            let mut player = Player::new(id, team, team.get_name(), true);
            player.set_map_relationship(1 - id, game_engine::common::game_common::Relationship::Enemies);
            world.add_player(player);
        }
        let mut place = |name: &str, kind, owner, at: Vec3, air: bool| {
            let mut t = ThingTemplate::new(name);
            t.add_kind_of(kind).add_kind_of(KindOf::Attackable).set_health(1000.);
            t.add_kind_of(KindOf::Vehicle);
            world.definitions.templates.insert(name.into(), t);
            let id = world.create_object_for_player(name, owner, at).unwrap();
            let o = world.objects.get_mut(&id).unwrap();
            o.armament.weapon = Some(Weapon { range: 150., damage: 10., can_target_air: air, can_target_ground: true, ..Weapon::default() });
            o.movement.max_speed = 30.;
            id
        };
        let start = Vec3::new(200., 0., 200.);
        let tank = place("Tank", KindOf::Vehicle, 0, start, false);
        let gunship = place("Gunship", KindOf::Aircraft, 1, Vec3::new(120., 40., 200.), true);
        world.objects.get_mut(&gunship).unwrap().status.airborne_target = true;
        world.timing.frame = 100;
        let o = world.objects.get_mut(&tank).unwrap();
        o.condition.damage.last_damage_source = Some(gunship);
        o.active_body_ledger.last_damage_timestamp = Some(100);
        let (_, to) = world.refuge(tank, gunship).expect("he cannot answer");
        assert!(to.x > start.x + 60., "away from it: {to}");
        world.dodge();
        assert_eq!(world.objects[&tank].ai_state(), AIState::Moving);
        // Under fire again on the way: he keeps going, and still knows his post.
        world.timing.frame = 120;
        world.objects.get_mut(&tank).unwrap().active_body_ledger.last_damage_timestamp = Some(120);
        world.dodge();
        assert_eq!(world.logistics.field_operations.fieldcraft.room.dodges[&tank].post, start);
        // One who can shoot back stays.
        world.objects.get_mut(&tank).unwrap().armament.weapon.as_mut().unwrap().can_target_air = true;
        assert!(world.refuge(tank, gunship).is_none());
    }
}
