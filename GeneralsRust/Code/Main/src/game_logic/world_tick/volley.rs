//! One acquisition pass, in simulation order. Count one prospective shot per
//! newly committed shooter. Never reserve a kill or disturb an existing lock.
use super::{GameLogic, Object, ObjectId};
use std::collections::HashMap;

#[derive(Default)]
pub(in super::super) struct Volley {
    damage: HashMap<(u32, ObjectId), f32>,
    /// Men already shooting at each enemy soldier.
    crowd: HashMap<(u32, ObjectId), u32>,
}

impl Volley {
    /// Count who is engaged before anyone new chooses.
    pub(in super::super) fn note_engaged(&mut self, world: &GameLogic) {
        // Rest admission excludes actors with a target.
        for (_, unit) in world.objects.awake() {
            if let (Some(owner), Some(target)) = (unit.owner_player_id, unit.targeting.target)
                && unit.is_alive() && unit.is_kind_of(super::KindOf::Infantry)
            {
                *self.crowd.entry((owner, target)).or_default() += 1;
            }
        }
    }

    pub(in super::super) fn commit(
        &mut self,
        world: &GameLogic,
        shooter: ObjectId,
        target: ObjectId,
    ) {
        let Some(unit) = world.host_object(shooter) else {
            return;
        };
        let Some(owner) = unit.owner_player_id else {
            return;
        };
        let Some(victim) = world.host_object(target) else {
            return;
        };
        *self.crowd.entry((owner, target)).or_default() += 1;
        let Some(slot) = unit.armament.selected_slot() else {
            return;
        };
        if !unit.is_within_attack_range_for_slot_with_solo_set(
            slot,
            victim,
            &world.rules.combat_rules.solo_weapon_bonus_set,
        ) {
            return;
        }
        if let Some((_, amount)) = world.physical_slot_damage_estimate(unit, victim, slot)
            && amount.is_finite()
            && amount > 0.
        {
            *self.damage.entry((owner, target)).or_default() += amount;
        }
    }

    pub(super) fn rank(&self, unit: &Object, victim: &Object, distance: f32) -> f32 {
        // Once a volley covers the remaining health, prefer another legal
        // target within roughly two infantry spacings. Never veto the only shot.
        if let Some(owner) = unit.owner_player_id
            && self
                .damage
                .get(&(owner, victim.id))
                .is_some_and(|&d| d >= victim.active_body_ledger.health.current)
        {
            return distance + 24.;
        }
        // Each rifle already on him makes the next man worth a few more steps.
        if victim.is_kind_of(super::KindOf::Infantry) && unit.is_kind_of(super::KindOf::Infantry)
            && let Some(owner) = unit.owner_player_id
        {
            let taken = self.crowd.get(&(owner, victim.id)).copied().unwrap_or(0);
            return distance + 8. * taken.min(3) as f32;
        }
        distance
    }
}

#[test]
fn covered_targets_yield_to_nearby_alternatives_for_the_same_owner_only() {
    use crate::game_logic::{KindOf, Team, ThingTemplate, Weapon};
    use glam::Vec3;
    let mut world = GameLogic::new();
    let mut template = ThingTemplate::new("VolleyTest");
    template.add_kind_of(KindOf::Infantry);
    template.add_kind_of(KindOf::Attackable);
    template.set_health(100.);
    let id = ObjectId(1);
    let near = ObjectId(2);
    let far = ObjectId(3);
    let mut unit = Object::new(template.clone(), id, Team::USA);
    unit.owner_player_id = Some(1);
    crate::fixture_content::arm_with_stats(
        &mut unit,
        Weapon {
            damage: 60.,
            range: 90.,
            can_target_ground: true,
            ..Default::default()
        },
    );
    world.objects.insert(id, unit);
    for (key, x) in [(near, 40.), (far, 49.)] {
        let mut enemy = Object::new(template.clone(), key, Team::China);
        enemy.set_position(Vec3::X * x);
        enemy.active_body_ledger.health.current = 100.;
        world.objects.insert(key, enemy);
    }
    let mut volley = Volley::default();
    let scan = |v: &Volley| world.scan_enemy(id, 90., 0, Some(v), None);
    assert_eq!(scan(&volley), Some(near));
    volley.commit(&world, id, near);
    assert_eq!(scan(&volley), Some(near));
    volley.commit(&world, id, near);
    assert_eq!(scan(&volley), Some(far));
    assert_eq!(world.find_closest_enemy(id, 90., 0), Some(near));
    assert_eq!(world.scan_enemy(id, 41., 0, Some(&volley), None), Some(near));
    world.objects.get_mut(&id).unwrap().owner_player_id = Some(2);
    assert_eq!(world.scan_enemy(id, 90., 0, Some(&volley), None), Some(near));
}
