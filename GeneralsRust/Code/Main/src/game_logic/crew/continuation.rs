//! Retain deadlines, queue order and the inputs still consumed by crew decisions.
//! Building IDs here can outlive the buildings. Their saved footprints and the
//! order of queued exits still determine spawn positions and newly issued IDs.

use super::{Crews, Fate, GameLogic, MOST, ObjectId};
use crate::game_logic::gunnery::{Charge, ChargeKind, Fall, Knock, Round, tick_age};
use game_engine::common::crc::WordCrc;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct CrewContinuation {
    crews: Crews,
    // Hearing samples these in order every fourth tick. Include already heard
    // entries because they still count towards the burst eviction limits.
    rounds: Vec<Round>,
    charges: Vec<Charge>,
    // A later collapse consults the last hit, and die callbacks consult falls.
    knocks: Vec<Knock>,
    falls: Vec<Fall>,
    // Pending Spectre damage outlives its firing aircraft and its visual tracers.
    #[serde(default)]
    falling: Vec<(u32, ObjectId, glam::Vec3)>,
}

impl CrewContinuation {
    pub(crate) fn capture(world: &GameLogic) -> Self {
        Self {
            crews: world.logistics.field_operations.crews.clone(),
            rounds: world.weapons.gunnery.rounds.clone(),
            charges: world.weapons.gunnery.charges.clone(),
            knocks: world.weapons.gunnery.knocks.clone(),
            falls: world.weapons.gunnery.falls.clone(),
            falling: world.weapons.gunnery.falling.clone(),
        }
    }

    pub(crate) fn restore(&self, world: &mut GameLogic) {
        world.logistics.field_operations.crews.clone_from(&self.crews);
        world.weapons.gunnery.rounds.clone_from(&self.rounds);
        world.weapons.gunnery.charges.clone_from(&self.charges);
        world.weapons.gunnery.knocks.clone_from(&self.knocks);
        world.weapons.gunnery.falls.clone_from(&self.falls);
        world.weapons.gunnery.falling.clone_from(&self.falling);
    }

    pub(crate) fn validate(
        &self,
        now: u32,
        player_exists: impl Fn(u32) -> bool,
    ) -> Result<(), &'static str> {
        // IDs are historically meaningful even after removal. In particular,
        // neither an absent building nor a wrapped next-ID counter is corruption.
        let valid_id = |id: ObjectId| id.0 != 0;
        let due_within = |tick, delay: i32| tick_age(now, tick) >= -delay;
        let crews = &self.crews;
        if !crews.bystanders.valid(now, valid_id)
            || crews.homes.iter().any(|(&id, home)| {
                !valid_id(id)
                    || home.inside > 12
                    || home.leaving > home.inside
                    || !due_within(home.next, 23)
                    || !home.from.is_normalized()
            })
        {
            return Err("invalid building occupants or civilian orders");
        }
        for find in &crews.finds {
            // Do not allow a save to turn an evacuation into arbitrary unit production.
            let allowed = match find.fate {
                Fate::Serves => {
                    find.who == "AmericaInfantryRanger" && find.side.is_some_and(&player_exists)
                }
                Fate::Digs | Fate::Runs => matches!(
                    find.who.as_str(),
                    "AmericanFarmer01"
                        | "AmericaInfantryPilot"
                        | "AmericaInfantryOfficer"
                        | "AsianFarmer01"
                        | "ChinaInfantryHacker"
                        | "ChinaInfantryOfficer"
                        | "GLAInfantryWorker"
                        | "MogadishuMaleCivilian01"
                        | "MogadishuMaleCivilian02"
                        | "MogadishuMaleCivilian03"
                        | "MogadishuFemaleCivilian01"
                ),
            };
            if !allowed
                || !find.walls.valid(valid_id)
                || !find.at.is_finite()
                || !find.away.is_finite()
                || !due_within(find.tick, 80 + 11 * 13 + 20)
            {
                return Err("invalid queued survivor");
            }
        }
        if crews.stores.iter().any(|s| {
            !s.at.is_finite()
                || !(0.55..=1.35).contains(&s.power)
                || !due_within(s.tick, 9 + 5 * 18)
        }) || crews.masonry.iter().any(|m| {
            !valid_id(m.id)
                || !m.at.is_finite()
                || !m.reach.is_finite()
                || m.reach < 12.
                || !(8.0..=60.).contains(&m.high)
                || !due_within(m.tick, 13)
        }) {
            return Err("invalid delayed building damage");
        }
        let mut runners = std::collections::BTreeSet::new();
        if crews.out.len() > MOST
            || crews.out.iter().any(|r| {
                !valid_id(r.id)
                    || !runners.insert(r.id)
                    || r.roof.is_some_and(|id| id == r.id || !valid_id(id))
                    || !due_within(r.until, 1500)
            })
            || crews
                .spared
                .iter()
                .any(|&(id, until)| !valid_id(id) || !due_within(until, 40))
        {
            return Err("invalid crew evacuation");
        }
        // A zero-distance shot can be queued after this frame's landing pass.
        if self.falling.iter().any(|&(due, source, point)| {
            !valid_id(source) || !point.is_finite() || due.saturating_add(1) < now
        }) {
            return Err("invalid pending Spectre shell");
        }
        // A rotary burst can append up to six rounds to a 399-round buffer.
        if self.rounds.len() > 405
            || self.charges.len() > 480
            || self.rounds.iter().any(|r| {
                !r.from.is_finite()
                    || !r.to.is_finite()
                    || !r.calibre.is_finite()
                    || r.age_ticks(now) < -10
            })
            || self.charges.iter().any(|c| {
                tick_age(now, c.tick) < 0
                    || !c.at.is_finite()
                    || !c.damage.is_finite()
                    || !c.reach.is_finite()
            })
            || self.knocks.iter().any(|k| {
                !valid_id(k.id)
                    || tick_age(now, k.tick) < 0
                    || !k.at.is_finite()
                    || !k.left.is_finite()
                    || !k.lost.is_finite()
            })
            || self.falls.iter().any(|f| {
                !valid_id(f.id)
                    || tick_age(now, f.tick) < 0
                    || !f.at.is_finite()
                    || !f.from.is_finite()
                    || !f.radius.is_finite()
                    || f.radius < 0.
            })
        {
            return Err("invalid crew combat observations");
        }
        Ok(())
    }
}

impl GameLogic {
    /// Hash gameplay fields in processing order, without allocating a snapshot
    /// or including tracer colours, muzzle FX sizes or other visual details.
    pub(in crate::game_logic) fn write_crew_crc(&self, crc: &mut WordCrc) {
        let c = &self.logistics.field_operations.crews;
        if c.homes.is_empty()
            && c.finds.is_empty()
            && c.stores.is_empty()
            && c.masonry.is_empty()
            && c.out.is_empty()
            && c.spared.is_empty()
            && c.bystanders.idle()
            && self.weapons.gunnery.rounds.is_empty()
            && self.weapons.gunnery.charges.is_empty()
            && self.weapons.gunnery.knocks.is_empty()
            && self.weapons.gunnery.falls.is_empty()
            && self.weapons.gunnery.falling.is_empty()
        {
            return;
        }
        crc.write_ascii("MARKER:Crews");
        crc.write_u32(c.homes.len() as u32);
        for (id, h) in &c.homes {
            crc.write_u32(id.0);
            crc.write_u8(h.inside);
            crc.write_u8(h.leaving);
            crc.write_u32(h.next);
            for x in h.from.to_array() {
                crc.write_f32(x);
            }
            crc.write_bool(h.lost);
        }
        crc.write_u32(c.finds.len() as u32);
        for f in &c.finds {
            crc.write_u32(f.tick);
            f.walls.write_crc(crc);
            for x in f.at.to_array().into_iter().chain(f.away.to_array()) {
                crc.write_f32(x);
            }
            crc.write_ascii(&f.who);
            crc.write_u32(f.side.unwrap_or(u32::MAX));
            crc.write_u8(f.fate as u8);
        }
        crc.write_u32(c.stores.len() as u32);
        for s in &c.stores {
            crc.write_u32(s.tick);
            for x in s.at.to_array() {
                crc.write_f32(x);
            }
            crc.write_f32(s.power);
        }
        crc.write_u32(c.masonry.len() as u32);
        for m in &c.masonry {
            crc.write_u32(m.tick);
            crc.write_u32(m.id.0);
            for x in m.at.to_array() {
                crc.write_f32(x);
            }
            crc.write_f32(m.high);
            crc.write_f32(m.reach);
        }
        crc.write_u32(c.out.len() as u32);
        for r in &c.out {
            crc.write_u32(r.id.0);
            crc.write_u32(r.until);
            crc.write_u32(r.roof.map_or(0, |id| id.0));
        }
        crc.write_u32(c.spared.len() as u32);
        for (id, until) in &c.spared {
            crc.write_u32(id.0);
            crc.write_u32(*until);
        }
        c.bystanders.write_crc(crc);
        crc.write_u32(self.weapons.gunnery.rounds.len() as u32);
        for r in &self.weapons.gunnery.rounds {
            crc.write_u32(r.tick);
            for x in [r.from.x, r.from.z, r.to.x, r.to.z] {
                crc.write_f32(x);
            }
        }
        crc.write_u32(self.weapons.gunnery.charges.len() as u32);
        for c in &self.weapons.gunnery.charges {
            crc.write_u32(c.tick);
            crc.write_bool(c.kind == ChargeKind::Blast);
            if c.kind == ChargeKind::Blast {
                crc.write_f32(c.at.x);
                crc.write_f32(c.at.z);
            }
        }
        crc.write_u32(self.weapons.gunnery.knocks.len() as u32);
        for k in &self.weapons.gunnery.knocks {
            crc.write_u32(k.id.0);
            crc.write_u32(k.tick);
            crc.write_u8(k.cause as u8);
            for x in k.at.to_array() {
                crc.write_f32(x);
            }
        }
        crc.write_u32(self.weapons.gunnery.falls.len() as u32);
        for f in &self.weapons.gunnery.falls {
            crc.write_u32(f.id.0);
            crc.write_u32(f.tick);
        }
        if !self.weapons.gunnery.falling.is_empty() {
            crc.write_u32(self.weapons.gunnery.falling.len() as u32);
            for &(due, source, point) in &self.weapons.gunnery.falling {
                crc.write_u32(due);
                crc.write_u32(source.0);
                for x in point.to_array() {
                    crc.write_f32(x);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{Player, Team};
    use crate::save_load::{SnapshotBuilder, WorldSnapshot};
    use glam::Vec3;

    fn world() -> GameLogic {
        let mut world = GameLogic::new();
        world.rules.motion_rules = generals_sim::world_rules::MotionRules::Enhanced;
        world.set_logic_random_seed(42);
        world.add_player(Player::new(0, Team::USA, "Local", true));
        let ini = r#"
Object Barracks
  KindOf = STRUCTURE IMMOBILE
  Geometry = BOX
  GeometryMajorRadius = 40
  GeometryMinorRadius = 30
  GeometryHeight = 25
  Body = ActiveBody BodyTag
    MaxHealth = 1000
    InitialHealth = 1000
  End
End
Object AmericaInfantryRanger
  KindOf = INFANTRY
  Geometry = CYLINDER
  GeometryMajorRadius = 1
  GeometryHeight = 2
  Body = ActiveBody BodyTag
    MaxHealth = 100
    InitialHealth = 100
  End
End
"#;
        world
            .admit_object_ini_sources([("crew.ini".into(), ini.into())])
            .unwrap();
        {
            let mut shroud = world.services.world_services.shroud().lock().unwrap();
            let cell = crate::game_logic::partition_manager::PARTITION_CELL_SIZE_RESIDUAL;
            shroud
                .init_shroud_grid_at_origin_with_cell_size([0., 0.], 512., 512., cell)
                .unwrap();
            world.partition_manager.configure_grid_from_shroud(&shroud);
        }
        world
    }

    fn collapse(world: &mut GameLogic) -> ObjectId {
        let at = Vec3::new(100., 0., 100.);
        let house = world.create_object_for_player("Barracks", 0, at).unwrap();
        let near = world
            .create_object_for_player("AmericaInfantryRanger", 0, at + Vec3::X * 40.)
            .unwrap();
        world
            .update_owned_partition_with_effects(&mut Default::default())
            .unwrap();
        world.note_fall(house);
        world.dig_out(house, "AmericaInfantryRanger", 2);
        world.destroy_object(house).unwrap();
        world.update();
        assert!(world.host_object(house).is_none());
        assert_eq!(world.logistics.field_operations.crews.masonry.len(), 1);
        assert_eq!(
            world
                .logistics.field_operations.crews
                .finds
                .iter()
                .filter(|f| f.fate == Fate::Serves)
                .count(),
            2
        );
        near
    }

    #[test]
    fn spectre_shell_survives_reload_and_hits_once_at_the_saved_frame() {
        let mut live = world();
        let point = Vec3::new(100., 0., 100.);
        let target = live.create_object_for_player("Barracks", 0, point).unwrap();
        let initial_hp = live.objects[&target].active_body_ledger.health.current;
        let empty_crc = live.logic_crc();
        // The gunship has already gone. The queued damage still belongs to it.
        live.weapons.gunnery.falling.push((10, ObjectId(42), point));
        assert_ne!(live.logic_crc(), empty_crc);
        let builder = SnapshotBuilder::new();
        let saved = builder.create_world_snapshot(&live).unwrap();
        let decoded = WorldSnapshot::from_bytes(&saved.to_bytes().unwrap()).unwrap();
        let mut resumed = world();
        resumed.weapons.gunnery.falling.push((1, ObjectId(2), point));
        builder.restore_from_snapshot(&decoded, &mut resumed).unwrap();
        assert_eq!(resumed.weapons.gunnery.falling, live.weapons.gunnery.falling);
        let mut hit_hp = initial_hp;
        for tick in [9, 10, 11] {
            for w in [&mut live, &mut resumed] {
                w.timing.frame = tick;
                w.land_howitzer_shells(&mut Default::default()).unwrap();
            }
            let hp = resumed.objects[&target].active_body_ledger.health.current;
            assert_eq!(hp, live.objects[&target].active_body_ledger.health.current);
            if tick == 10 {
                assert!(hp < initial_hp);
                hit_hp = hp;
            }
            assert_eq!(hp, hit_hp);
        }
        assert!(resumed.weapons.gunnery.falling.is_empty());
    }

    #[test]
    fn invalid_pending_spectre_shells_fail_admission() {
        for shell in [
            (12, ObjectId(0), Vec3::ZERO),
            (12, ObjectId(7), Vec3::NAN),
            (1, ObjectId(7), Vec3::ZERO),
        ] {
            let mut saved = CrewContinuation::default();
            saved.falling.push(shell);
            assert!(saved.validate(10, |_| true).is_err());
        }
    }

    #[test]
    fn collapse_damage_and_owned_rangers_continue_once_at_the_original_ticks() {
        let mut live = world();
        let near = collapse(&mut live);
        let builder = SnapshotBuilder::new();
        let saved = builder.create_world_snapshot(&live).unwrap();
        let bytes = saved.to_bytes().unwrap();
        let decoded = WorldSnapshot::from_bytes(&bytes).unwrap();
        let mut resumed = world();
        builder
            .restore_from_snapshot(&decoded, &mut resumed)
            .unwrap();
        assert_eq!(
            CrewContinuation::capture(&live),
            CrewContinuation::capture(&resumed)
        );
        let due = live.logistics.field_operations.crews.masonry[0].tick;
        let expected = live
            .logistics.field_operations.crews
            .finds
            .iter()
            .filter(|f| f.fate == Fate::Serves)
            .map(|f| f.tick)
            .collect::<Vec<_>>();
        for tick in live.timing.frame..=120 {
            for w in [&mut live, &mut resumed] {
                w.timing.frame = tick;
                w.tick_crews(&mut Default::default()).unwrap();
                let hp = w.host_object(near).unwrap().active_body_ledger.health.current;
                assert_eq!(hp < 100., tick >= due, "crush at tick {tick}");
                let returned = w
                    .objects
                    .registered_values()
                    .filter(|o| o.id != near && o.identity.template_name == "AmericaInfantryRanger")
                    .map(|o| (o.owner_player_id, o.active_body_ledger.health.current))
                    .collect::<Vec<_>>();
                assert_eq!(
                    returned,
                    vec![(Some(0), 70.); expected.iter().filter(|&&t| t <= tick).count()]
                );
            }
            assert_eq!(
                live.host_object(near).unwrap().active_body_ledger.health.current,
                resumed.host_object(near).unwrap().active_body_ledger.health.current
            );
            assert_eq!(
                live.next_object_id_for_snapshot(),
                resumed.next_object_id_for_snapshot()
            );
            assert_eq!(live.logistics.field_operations.crews, resumed.logistics.field_operations.crews);
        }
    }

    #[test]
    fn saved_damage_rejects_invalid_geometry_and_unauthorized_spawns() {
        let mut live = world();
        collapse(&mut live);
        let crc = live.logic_crc();
        let mut saved = CrewContinuation::capture(&live);
        saved.crews.masonry[0].high = f32::NAN;
        assert!(saved.validate(live.timing.frame, |_| true).is_err());
        let mut saved = CrewContinuation::capture(&live);
        assert!(saved.validate(live.timing.frame, |_| false).is_err());
        saved
            .crews
            .finds
            .iter_mut()
            .find(|f| f.fate == Fate::Serves)
            .unwrap()
            .who = "Barracks".to_owned();
        assert!(saved.validate(live.timing.frame, |_| true).is_err());
        live.logistics.field_operations.crews.masonry[0].tick -= 1;
        assert_ne!(crc, live.logic_crc());
        live.logistics.field_operations.crews.masonry[0].high = f32::INFINITY;
        let bad = SnapshotBuilder::new().create_world_snapshot(&live).unwrap();
        assert!(bad.to_bytes().is_err());
        let mut other = world();
        let before = other.logic_crc();
        assert!(
            SnapshotBuilder::new()
                .restore_from_snapshot(&bad, &mut other)
                .is_err()
        );
        assert_eq!(other.logic_crc(), before);
    }

    #[test]
    fn wrapped_observations_and_delayed_damage_survive_frame_zero() {
        let mut live = world();
        live.timing.frame = u32::MAX - 3;
        live.mind_bystanders(&mut Default::default());
        live.timing.frame += 1;
        live.note_charge(ChargeKind::Blast, Vec3::X * 10., 90., 10.);
        let house = live
            .create_object_for_player("Barracks", 0, Vec3::X * 100.)
            .unwrap();
        live.note_fall(house);
        assert_eq!(live.logistics.field_operations.crews.masonry[0].tick, 10);
        live.tick_crews(&mut Default::default()).unwrap();
        assert_eq!(live.logistics.field_operations.crews.masonry.len(), 1);
        live.timing.frame = 0;
        live.expire_combat_effects(0);
        live.tick_crews(&mut Default::default()).unwrap();
        assert!(!live.dangers_near(glam::Vec2::ZERO).is_empty());
        assert_eq!(live.weapons.gunnery.falls.len(), 1);
        let saved = CrewContinuation::capture(&live);
        saved.validate(0, |_| true).unwrap();
        let mut resumed = world();
        saved.restore(&mut resumed);
        assert_eq!(CrewContinuation::capture(&resumed), saved);
        resumed.timing.frame = 9;
        resumed.tick_crews(&mut Default::default()).unwrap();
        assert_eq!(resumed.logistics.field_operations.crews.masonry.len(), 1);
        resumed.timing.frame = 10;
        resumed.tick_crews(&mut Default::default()).unwrap();
        assert!(resumed.logistics.field_operations.crews.masonry.is_empty());
    }

    #[test]
    fn unheard_bursts_and_pending_secondary_explosions_continue_after_a_named_save() {
        let mut live = world();
        live.timing.frame = 5;
        live.note_charge(ChargeKind::Blast, Vec3::X * 10., 90., 10.);
        live.rain_rounds(None, Vec3::X, Vec3::Z * 60., 1.);
        live.logistics.field_operations.crews.stores.push(super::super::Store {
            tick: 7,
            at: Vec3::X * 200.,
            power: 1.,
        });
        let builder = SnapshotBuilder::new();
        let saved = builder.create_world_snapshot(&live).unwrap();
        let bytes = generals_save::named::encode(&saved).unwrap();
        let decoded: WorldSnapshot = generals_save::named::decode_exact(&bytes).unwrap();
        let mut resumed = world();
        builder
            .restore_from_snapshot(&decoded, &mut resumed)
            .unwrap();
        for tick in 6..=8 {
            for w in [&mut live, &mut resumed] {
                w.timing.frame = tick;
                w.tick_crews(&mut Default::default()).unwrap();
            }
            assert_eq!(
                CrewContinuation::capture(&live),
                CrewContinuation::capture(&resumed)
            );
        }
        assert!(resumed.logistics.field_operations.crews.stores.is_empty());
        assert!(!resumed.dangers_near(glam::Vec2::ZERO).is_empty());
        let mut bad = CrewContinuation::capture(&resumed);
        bad.charges[0].tick = resumed.timing.frame + 1;
        assert!(bad.validate(resumed.timing.frame, |_| true).is_err());
    }
}
