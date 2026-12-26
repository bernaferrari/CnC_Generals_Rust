//! Bind a Switchback encounter to the current retail skirmish. The director
//! chooses paths and resolves hits. The host admits the actual INI objects,
//! owns their transforms, partition and bodies, and retires them on deletion.

use crate::{
    field::{Field, SCALE},
    rangers::Squad,
};
use anyhow::{Context, Result, ensure};
use generals_main::game_logic::{
    GameLogic, HostStateChange, Object, ObjectId, host_strategy_center::HostAiAttitude,
};
use generals_main::parallel_harness::HeadlessSkirmish;
use generals_sim::object::VeterancyLevel;
use glam::{Vec2, Vec3};
use std::collections::BTreeMap;
use switchback::{Battle, Phase};

pub const TOWERS: [&str; 6] = [
    "ChinaGattlingCannon",
    "AmericaFireBase",
    "SupW_AmericaPatriotBattery",
    "Lazr_AmericaPatriotBattery",
    "GLAStingerSite",
    "AmericaPatriotBattery",
];
pub const ENEMIES: [&str; 8] = [
    "GLAVehicleTechnical",
    "GLAVehicleCombatBike",
    "GLATankScorpion",
    "GLAVehicleBattleBus",
    "AmericaVehicleMedic",
    "GLAVehicleRocketBuggy",
    "GLAVehicleRadarVan",
    "ChinaTankOverlord",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Role {
    Base,
    Gate(usize),
    Tower(usize),
    Unit(usize),
    Ranger(usize, usize),
}

struct Actor {
    id: ObjectId,
    template: &'static str,
    cooldown: u32,
    flash_until: u32,
}

pub struct Actors {
    live: BTreeMap<Role, Actor>,
    pub field: Field,
    initial_life: u32,
}

impl Actors {
    pub fn new(
        sim: &mut HeadlessSkirmish,
        battle: &Battle,
        field: Field,
        squads: &[Squad],
    ) -> Result<Self> {
        let world = sim.logic_mut();
        world.pause_skirmish_ai_and_clear_combat(1);
        world.set_skirmish_rules(false, false, false, true, 1.);
        world.reveal_lobby_slot_players_after_map_load();
        let plan = &battle.state().plan;
        let mut actors = Self {
            live: BTreeMap::new(),
            field,
            initial_life: (plan.life + plan.leaks).max(1),
        };
        let roads = &battle.map().roads[..actors.field.roads.len()];
        actors.spawn(
            world,
            Role::Base,
            "AmericaCommandCenter",
            *roads[0].last().context("missing HQ")?,
        )?;
        for (index, road) in roads.iter().enumerate() {
            if !roads[..index].iter().any(|other| other[0] == road[0]) {
                // Same tunnel model, without an extra pair of independent infantry.
                actors.spawn(world, Role::Gate(index), "GLATunnelNetworkNoSpawn", road[0])?;
            }
        }
        actors.sync(sim, battle, squads)?;
        Ok(actors)
    }

    pub fn ids(&self) -> impl Iterator<Item = (ObjectId, Role)> + '_ {
        self.live.iter().map(|(&role, a)| (a.id, role))
    }

    fn ground(&self, p: [f32; 2]) -> Vec3 {
        let at = Vec2::from(self.field.origin) + Vec2::from(p) * SCALE;
        Vec3::new(at.x, self.field.at(p.into()), at.y)
    }

    fn spawn(
        &mut self,
        world: &mut GameLogic,
        role: Role,
        template: &'static str,
        p: [f32; 2],
    ) -> Result<()> {
        let position = self.ground(p);
        let player = u32::from(matches!(role, Role::Gate(_) | Role::Unit(_)));
        let id = world
            .create_object_for_player(template, player, position)
            .with_context(|| format!("could not create {template} for {role:?}"))?;
        // The retail factory can snap to path cells. Restore the encounter's
        // exact site through the world's registered-object transform path.
        place(world, id, position);
        let o = world
            .host_object_mut(id)
            .context("missing newly admitted object")?;
        o.set_ai_attitude(HostAiAttitude::Sleep);
        o.auto_acquire_idle_bits = 0;
        o.set_status_no_collisions(true);
        o.set_indestructible(true);
        self.live.insert(
            role,
            Actor {
                id,
                template,
                cooldown: 0,
                flash_until: 0,
            },
        );
        Ok(())
    }

    /// Called after each order and each paired tick. A transfer between
    /// different sites retires both old footprints before placing either gun.
    pub fn sync(
        &mut self,
        sim: &mut HeadlessSkirmish,
        battle: &Battle,
        squads: &[Squad],
    ) -> Result<()> {
        let world = sim.logic_mut();
        let state = battle.state();
        let plan = &state.plan;
        let removed: Vec<_> = self
            .live
            .iter()
            .filter_map(|(&role, actor)| {
                let template = actor.template;
                let gone = match role {
                    Role::Tower(i) => plan.towers[i]
                        .as_ref()
                        .is_none_or(|t| TOWERS[t.kind] != template),
                    Role::Unit(i) => !state
                        .units
                        .iter()
                        .any(|u| u.id == i && ENEMIES[u.kind] == template),
                    Role::Ranger(source, _) => !squads.iter().any(|s| s.source == source),
                    _ => return None,
                };
                (gone || world.host_object(actor.id).is_none()).then_some((actor.id, role))
            })
            .collect();
        for (id, role) in removed {
            world
                .destroy_object(id)
                .map_err(|err| anyhow::anyhow!("retiring {role:?}: {err}"))?;
            self.live.remove(&role);
        }
        let base = self.live[&Role::Base].id;
        let hq = world.host_object_mut(base).context("missing HQ")?;
        health(hq, plan.life as f32 / self.initial_life as f32);

        let frame = world.get_frame();
        for (i, slot) in plan.towers.iter().enumerate() {
            let Some(tower) = slot else { continue };
            let role = Role::Tower(i);
            if !self.live.contains_key(&role) {
                self.spawn(world, role, TOWERS[tower.kind], battle.map().pads[i])?;
            }
            let actor = self.live.get_mut(&role).context("missing emplacement")?;
            let object = world.host_object_mut(actor.id).context("missing tower")?;
            object.experience.level = match tower.level {
                1 => VeterancyLevel::Rookie,
                2 => VeterancyLevel::Veteran,
                _ => VeterancyLevel::Elite,
            };
            // The draw module supplies yaw in degrees relative to the fixed hull.
            object.turret_ai.turret_angle_deg =
                (tower.facing + object.get_orientation()).to_degrees();
            if tower.cd > actor.cooldown {
                actor.flash_until = plan.ticks + 3;
            }
            actor.cooldown = tower.cd;
            let firing = plan.phase == Phase::Active && plan.ticks < actor.flash_until;
            object.set_status_attacking(firing);
            object.set_status_firing_weapon(firing);
            object.set_status_weapons_jammed(tower.jammed);
            if tower.boost > 0 {
                object.apply_weapon_bonus_frenzy(1, frame + tower.boost);
            } else if object.is_frenzy_buffed() {
                object.clear_weapon_bonus_frenzy();
            }
            object.refresh_model_condition_bits();
        }

        for squad in squads {
            for k in 0..3 {
                let role = Role::Ranger(squad.source, k);
                let point = squad.member(k);
                if !self.live.contains_key(&role) {
                    self.spawn(world, role, "AmericaInfantryRanger", point)?;
                }
                let id = self.live[&role].id;
                place(world, id, self.ground(point));
                world.unit_command_set_orientation(id, -squad.facing[k]);
                let o = world.host_object_mut(id).context("Missing Ranger")?;
                o.set_status_moving(squad.walking);
                o.set_status_firing_weapon(squad.firing[k]);
                o.refresh_model_condition_bits();
            }
        }
        for unit in &state.units {
            let role = Role::Unit(unit.id);
            let p = unit.pos;
            if !self.live.contains_key(&role) {
                self.spawn(world, role, ENEMIES[unit.kind], p)?;
            }
            let id = self.live[&role].id;
            let position = self.ground(p);
            // This is a scripted convoy. Publish its position through the
            // partition owner instead of enqueueing a second pathfinding goal
            // that can compete with the director or skip a stun.
            place(world, id, position);
            ensure!(
                world.unit_command_set_orientation(id, -unit.facing),
                "turn rejected for {role:?}"
            );
            let object = world.host_object_mut(id).context("missing convoy unit")?;
            health(object, unit.hp / unit.max);
            object.set_status_moving(unit.stun == 0);
            object.set_status_disabled_emp(unit.stun > 0);
            object.set_status_faerie_fire(unit.marked > 0);
            object.set_armor_set_player_upgrade(unit.shield);
            object.refresh_model_condition_bits();
        }
        Ok(())
    }
}

fn place(world: &mut GameLogic, id: ObjectId, position: Vec3) {
    world.apply_host_mutation_op(HostStateChange::SetPosition {
        id,
        position,
        sticky_follow_tick: false,
    });
}

fn health(object: &mut Object, fraction: f32) {
    // A positive sliver must stay alive. Let ActiveBody classify the damage
    // and rebuild its model conditions using the template's own hit points.
    let percent = if fraction > 0. {
        (fraction * 100.).round().clamp(1., 100.) as i32
    } else {
        0
    };
    if object.unit_health_script_percent() != percent {
        object.set_initial_health_percent(percent);
    }
}
