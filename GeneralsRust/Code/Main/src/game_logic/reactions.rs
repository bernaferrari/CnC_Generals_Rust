//! What stored energy does to bodies once the surface lets it go: vapour that
//! flashes, wrecks that cook off, and slopes that come down. Every cause goes
//! through the same burst, so one can set off the next without either knowing
//! about it. Nothing here asks which weapon, faction or unit was involved.
use generals_game_domain::math::PortableMath as _;
use super::{GameLogic, KindOf, Object, ObjectId, ScriptPresentationEffects, combat::DamageType};
use generals_sim::GameLogicResult;
use generals_sim::environment::landscape::Deposit;
use generals_sim::material::Material;
use glam::{Vec2, Vec3, Vec3Swizzles};

/// Weakest blast that ruptures the tanks of a burning wreck.
const RUPTURE: f32 = 20.;
/// Fuel a wreck must still hold. Burned out hulls are safe cover.
const ENOUGH_FUEL: f32 = 0.35;
/// Ticks between body exchanges, which also clock the fuses.
const EXCHANGE: u32 = 6;

impl Object {
    /// A flying canopy: light, slow, and carried by whatever the air does.
    pub(super) fn under_canopy(&self) -> bool {
        self.is_alive()
            && self.transit.contained_by.is_none()
            && self.is_parachute_open()
            && self.thing().template.transport.contain_module.kind
                == super::ContainModuleKind::Parachute
    }

    /// Sound the wreck out as it is hit. Neighbours go one after another, so
    /// a crowded column goes up as a string and not as one flash.
    pub(super) fn arm_wreck(&mut self, energy: f32) {
        let seed = self.id.0;
        if let Some(body) = self.motion.loose.as_mut()
            && energy >= RUPTURE
            && body.fuel > ENOUGH_FUEL
            && body.fuse == 0
        {
            body.fuse = 2 + (seed % 3) as u8;
        }
    }
}

impl GameLogic {
    /// Burning fuel or vapour in the open. It scorches, shoves and spreads
    /// fire but digs no crater, and walls shelter what is behind them.
    pub(super) fn fire_burst(
        &mut self,
        at: Vec3,
        radius: f32,
        damage: f32,
        source: ObjectId,
        ui: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        let near = self.impact_candidates(at, radius);
        // Freeze cover before the first casualty.
        let hits: Vec<_> = near
            .into_iter()
            .filter(|&id| id != source)
            .filter_map(|id| {
                let o = self.objects.get(&id)?;
                if !o.is_alive() || o.status.destroyed || o.transit.contained_by.is_some()
                    || o.is_kind_of(KindOf::Projectile)
                    || o.effects.area_effect.anthrax_toxin_field || o.effects.area_effect.nuke_radiation_field
                {
                    return None;
                }
                let away = o.get_position().distance(at);
                if away >= radius {
                    return None;
                }
                let share = (1. - 0.7 * away / radius) * self.blast_exposure(at, radius, o, source);
                (share > 0.05).then_some((id, damage * share))
            })
            .collect();
        self.battle.environment.atmosphere.release_pressure(at + Vec3::Y, source.0, radius, damage * 0.4, false);
        self.push_loose_bodies(at, radius, damage);
        self.heat_surface(at, radius * 0.6, 0.5 * damage, source);
        for (id, amount) in hits {
            let kind = DamageType::Flame;
            let context = super::object::DamageHitContext::new(None, None, kind)
                .with_blast_offset(self.objects.get(&id).map_or(Vec3::ZERO, |o| o.get_position() - at), radius);
            self.apply_owned_damage_with_effects(
                id, amount, None, kind,
                super::host_usa_pilot::HostDeathType::from_host_damage_type(kind),
                None, &context, ui,
            )?;
        }
        Ok(())
    }

    /// Run every release that came due this tick.
    pub(super) fn release_stored_energy(
        &mut self,
        ui: &mut ScriptPresentationEffects<'_>,
    ) -> GameLogicResult<()> {
        if !self.rules.motion_rules.enhanced() {
            return Ok(());
        }
        let flashes = self.battle.environment.landscape.ground.take_flashes();
        self.show_flashes(&flashes, ui);
        for flash in flashes {
            let (at, energy) = (flash.at + Vec3::Y, flash.energy.min(3.));
            // A thin haze singes. Only a thick bank goes off like a bomb.
            self.fire_burst(at, 15. + 5. * energy, (36. * energy).min(14. + 22. * energy), ObjectId(0), ui)?;
            // A pool that keeps giving off vapour burns down with it, so
            // fire is an answer to poison and not a way to make it flicker.
            // Every flash under a bank eats some of it, wherever its middle is.
            let mut pools = Vec::new();
            self.partition_manager.visit_radius_coi_order(at.x, at.z, 110., |raw| pools.push(ObjectId(raw)));
            pools.retain(|id| self.objects.get(id).is_some_and(|o| {
                (o.effects.area_effect.anthrax_toxin_field || o.is_kind_of(KindOf::CleanupHazard)) && !o.effects.area_effect.nuke_radiation_field
                    && !o.identity.template_name.contains("adiation") && o.is_alive()
            }));
            pools.sort_unstable_by_key(|id| id.0);
            pools.dedup();
            for id in pools {
                let kind = DamageType::HazardCleanup;
                let Some(o) = self.objects.get(&id) else { continue };
                let away = o.get_position().xz().distance(at.xz());
                let loss = if away < 20. { 2. + 3. * energy } else { 0. }
                    .max(0.0006 * (1. + energy) * o.active_body_ledger.health.maximum);
                let context = super::object::DamageHitContext::new(None, None, kind);
                self.apply_owned_damage_with_effects(
                    id, loss, None, kind,
                    super::host_usa_pilot::HostDeathType::from_host_damage_type(kind),
                    None, &context, ui,
                )?;
            }
        }
        if self.timing.frame.is_multiple_of(EXCHANGE) {
            self.burn_fuses(ui)?;
            self.sweep_slides(ui)?;
        }
        Ok(())
    }

    /// One rolling sheet of flame, not one puff for every cell: neighbours
    /// that burn together share a fireball at their common middle.
    fn show_flashes(
        &mut self,
        flashes: &[generals_sim::environment::landscape::Flash],
        ui: &mut ScriptPresentationEffects<'_>,
    ) {
        const PATCH: f32 = 74.;
        let mut sheets = std::collections::BTreeMap::<(i32, i32), (Vec3, f32)>::new();
        for f in flashes {
            let bin = (f.at.xz() / PATCH).floor();
            let sheet = sheets.entry((bin.x as i32, bin.y as i32)).or_default();
            sheet.0 += f.at * f.energy;
            sheet.1 += f.energy;
        }
        for (sum, energy) in sheets.into_values() {
            if energy < 0.2 {
                continue;
            }
            let at = sum / energy;
            let turn = Vec2::from_angle(at.x * 0.37 + at.z * 0.61 + self.timing.frame as f32) * 7.;
            let name = if energy > 0.9 { "FX_BarrelDeathExplosion" } else { "FX_GenericCarExplode" };
            let at = at + Vec3::new(turn.x, 3., turn.y);
            // Vapour burns as a lick of flame, sized by what was in the air.
            self.note_charge(super::gunnery::ChargeKind::Vapour, at, 10. + 16. * energy.min(4.), 12. + 7. * energy.min(4.));
            self.dispatch_fx_list_at_host_position_with_effects(name, at, ui);
        }
    }

    fn burn_fuses(&mut self, ui: &mut ScriptPresentationEffects<'_>) -> GameLogicResult<()> {
        let mut lit: Vec<_> = self
            .objects
            .registered_values()
            .filter(|o| o.motion.loose.as_ref().is_some_and(|b| b.fuse > 0) && !o.status.destroyed)
            .map(|o| o.id)
            .collect();
        lit.sort_unstable_by_key(|id| id.0);
        for id in lit {
            let Some(o) = self.objects.get_mut(&id) else { continue };
            let at = o.get_position();
            let Some(body) = o.motion.loose.as_mut() else { continue };
            body.fuse = body.fuse.saturating_sub(1);
            if body.fuse > 0 {
                continue;
            }
            // It has nothing left to burn, so it can only do this once.
            let fuel = std::mem::take(&mut body.fuel);
            if fuel <= 0.1 {
                continue;
            }
            // It vents to one side and leaps the other way.
            let side = Vec2::from_angle(id.0 as f32 * 2.399);
            o.throw_loose(Vec3::new(side.x, 0., side.y), 34. + 18. * fuel);
            self.battle.environment.landscape.ground.deposit(at.xz(), Deposit::Fuel, 0.35 * fuel);
            self.battle.environment.landscape.ground.deposit(at.xz(), Deposit::Embers, 0.3 * fuel);
            self.dispatch_fx_list_at_host_position_with_effects(
                "FX_GenericTankDeathExplosion", at + Vec3::Y * 3., ui,
            );
            self.fire_burst(at + Vec3::Y * 2., 30., 34. + 30. * fuel, id, ui)?;
        }
        Ok(())
    }

    /// Ground on the move takes the trees with it.
    fn sweep_slides(&mut self, ui: &mut ScriptPresentationEffects<'_>) -> GameLogicResult<()> {
        let fronts: Vec<(Vec3, Vec2, f32, Material)> = self
            .battle.environment.landscape
            .ground
            .iter()
            .filter(|(_, c)| c.slide > 0.5 && c.impulse.length_squared() > 1.)
            .take(24)
            .map(|(p, c)| (Vec3::new(p.x, c.height, p.y), c.impulse.normalize(), c.slide, c.material))
            .collect();
        for (i, (at, dir, mass, material)) in fronts.into_iter().enumerate() {
            // Two pieces a cell, scattered by place and time, not by the RNG.
            for side in [-1., 1.] {
                let phase = (self.timing.frame / EXCHANGE) as f32 * 1.7 + i as f32 * 2.399 + side;
                let spot = dir.perp() * (side * (4. + 3. * phase.p_sin())) + dir * (6. * phase.p_cos());
                self.battle.environment.landscape.transport.tumble(
                    at + Vec3::new(spot.x, 0.5, spot.y),
                    dir * (22. + 6. * phase.p_cos()) + dir.perp() * (5. * phase.p_sin()),
                    material,
                    0.7 + 0.5 * mass.min(4.) * (0.6 + 0.4 * phase.p_sin().abs()),
                );
            }
            let behind = at - Vec3::new(dir.x, 0., dir.y) * 12.;
            #[cfg(feature = "game_client")]
            if let Some(trees) = ui.terrain.as_deref_mut().and_then(|t| t.simulation_trees()) {
                self.apply_terrain_tree_pressure(behind, 24., trees, |_, _, body, _| {
                    Some(30. * mass / (2. * body.resistance()))
                });
            }
            let mut trees = Vec::new();
            self.partition_manager
                .visit_radius_coi_order(at.x, at.z, 12., |raw| trees.push(ObjectId(raw)));
            trees.sort_unstable_by_key(|id| id.0);
            for id in trees {
                if self.objects.get(&id).is_some_and(|o| {
                    o.is_kind_of(KindOf::Shrubbery)
                        && !o.is_kind_of(KindOf::Structure)
                        && o.display.collapse.topple_data.as_ref().is_some_and(|t| t.is_able_to_be_toppled())
                }) {
                    self.topple_away_from_with_effects(id, behind, 0.25 + 0.05 * mass, ui)?;
                }
            }
        }
        Ok(())
    }

    /// Camouflage hides a unit, not what sticks to it. Flames, wet mud and
    /// glowing dust are seen, and so is the wake of someone wading.
    pub(super) fn gives_itself_away(&self, o: &Object) -> bool {
        if !self.rules.motion_rules.enhanced() || !o.status.stealthed || o.transit.contained_by.is_some()
            || !(o.is_kind_of(KindOf::Infantry) || o.is_kind_of(KindOf::Vehicle))
            || o.is_kind_of(KindOf::Aircraft)
        {
            return false;
        }
        let skin = self.battle.environment.landscape.carried.get(&o.id.0).copied().unwrap_or_default();
        if skin.burning() || skin.mud > 0.06 || skin.fallout > 0.05 || skin.toxin > 0.05
            || o.condition.damage.fire_spread.as_ref().is_some_and(|f| f.is_aflame())
        {
            return true;
        }
        let moving = o.movement.velocity.xz().length_squared() > 0.04;
        moving && self.battle.environment.landscape.ground.sample(o.get_position().xz()).water > 0.2
    }
}

#[cfg(test)]
mod tests {
    use super::super::physical_consequences::tests::{CENTER, health, spawn, world};
    use super::*;
    use generals_sim::body::loose::Loose;
    use generals_sim::world_rules::MotionRules;

    fn tick(w: &mut GameLogic) {
        w.timing.frame += 1;
        let frame = w.timing.frame;
        if let Some(scene) = w.advance_landscape(frame, 0.) {
            w.exchange_atmosphere(frame, 0., Some(scene));
        }
        w.update_owned_partition_with_effects(&mut Default::default()).unwrap();
        w.release_stored_energy(&mut Default::default()).unwrap();
        w.exchange_with_bodies(&mut Default::default()).unwrap();
    }

    fn wreck(w: &mut GameLogic, offset: Vec3, fuel: f32) -> ObjectId {
        let id = spawn(w, "Tank", offset);
        w.objects.get_mut(&id).unwrap().set_loose(Vec3::new(8., 3., 5.)).fuel = fuel;
        id
    }
    fn body(w: &GameLogic, id: ObjectId) -> Loose {
        **w.objects[&id].motion.loose.as_ref().unwrap()
    }

    #[test]
    fn a_flame_turns_a_poison_cloud_into_a_blast_that_uses_it_up() {
        let run = |flame: bool| {
            let mut w = world(MotionRules::Enhanced);
            let far = CENTER + Vec3::X * 48.;
            let soldier = spawn(&mut w, "Rifleman", Vec3::X * 50.);
            for i in 0..4 {
                w.battle.environment.landscape.ground.deposit((CENTER + Vec3::X * 16. * i as f32).xz(), Deposit::Gas, 1.4);
            }
            if flame {
                w.battle.environment.landscape.ground.burn(CENTER.xz(), 1.5);
            }
            let mut early = None;
            for i in 0..24 {
                tick(&mut w);
                if i == 23 {
                    early = Some(health(&w, soldier));
                }
            }
            (early.unwrap(), w.battle.environment.landscape.ground.sample(far.xz()).gas)
        };
        let (poisoned, cloud) = run(false);
        let (burned, left) = run(true);
        // A thin haze is left, too starved of air to burn.
        assert!(cloud > 0.3 && left < 0.4 * cloud, "{cloud} {left}");
        assert!(burned < poisoned - 10., "{burned} {poisoned}");
    }

    #[test]
    fn cover_protects_wreck_fuel_and_incoming_bodies_receive_one_push() {
        let mut w = world(MotionRules::Enhanced);
        let sheltered = wreck(&mut w, Vec3::X * 20., 1.);
        let exposed = wreck(&mut w, Vec3::Z * 20., 1.);
        let entering = wreck(&mut w, Vec3::Z * 240., 1.);
        spawn(&mut w, "Shelter", Vec3::X * 10.);
        w.update_owned_partition_with_effects(&mut Default::default()).unwrap();
        assert!(w.set_owned_object_position_with_effects(
            entering, CENTER - Vec3::Z * 20., w.timing.frame, &mut Default::default(),
        ));
        w.push_loose_bodies(CENTER, 40., 50.);
        assert_eq!(body(&w, sheltered).fuse, 0);
        assert!(body(&w, exposed).fuse > 0 && body(&w, entering).fuse > 0);
        let forward = body(&w, exposed).velocity.z;
        assert!((forward + body(&w, entering).velocity.z).abs() < 0.001);
        assert!(body(&w, sheltered).velocity.x < forward);
    }

    #[test]
    fn scattered_army_local_blast_matches_exhaustive_candidates() {
        use std::time::Instant;
        let mut w = world(MotionRules::Enhanced);
        for i in 0..1024 {
            wreck(&mut w, Vec3::new((i % 32) as f32, 0., (i / 32) as f32) * 40., 0.);
        }
        w.update_owned_partition_with_effects(&mut Default::default()).unwrap();
        let centers: Vec<_> = (0..128).map(|i| {
            CENTER + Vec3::new((i % 31) as f32, 0., ((i * 17) % 31) as f32) * 40.
        }).collect();
        let began = Instant::now();
        let mut count = 0;
        let local: Vec<_> = centers.iter().map(|&p| {
            let mut ids = w.impact_candidates(p, 32.);
            count += ids.len();
            ids.retain(|id| w.objects[id].get_position().distance_squared(p) < 32. * 32.);
            ids
        }).collect();
        let local_time = began.elapsed();
        let began = Instant::now();
        for (&p, hits) in centers.iter().zip(local) {
            let mut all: Vec<_> = w.objects.registered_values()
                .filter(|o| o.get_position().distance_squared(p) < 32. * 32.)
                .map(|o| o.id).collect();
            all.sort_unstable();
            assert_eq!(all, hits);
        }
        eprintln!("128 blasts, 1024 wrecks: {count} candidates in {local_time:?}, exhaustive {:?}", began.elapsed());
        assert!(count < centers.len() * 32, "a local hit should only visit nearby cells");
    }

    #[test]
    fn burning_wrecks_set_each_other_off_once_and_cold_ones_stay_put() {
        let mut w = world(MotionRules::Enhanced);
        let row: Vec<_> = (0..4).map(|i| wreck(&mut w, Vec3::X * 24. * i as f32, 1.)).collect();
        let cold = wreck(&mut w, Vec3::Z * 24., 0.1);
        tick(&mut w);
        w.push_loose_bodies(CENTER - Vec3::X * 4., 20., 60.);
        let mut went = vec![None; row.len()];
        for t in 0..160 {
            tick(&mut w);
            for (slot, &id) in went.iter_mut().zip(&row) {
                if slot.is_none() && body(&w, id).fuel == 0. {
                    *slot = Some(t);
                }
            }
        }
        let when: Vec<_> = went.iter().map(|w| w.expect("the whole row goes")).collect();
        assert!(when.windows(2).all(|p| p[0] < p[1]), "one after another: {when:?}");
        assert!(w.objects[&row[0]].motion.loose.as_ref().unwrap().fuse == 0);
        assert_eq!(body(&w, cold).fuse, 0);
    }

    #[test]
    fn what_sticks_to_a_hidden_unit_betrays_it() {
        let mut w = world(MotionRules::Enhanced);
        let id = spawn(&mut w, "Rifleman", Vec3::ZERO);
        w.objects.get_mut(&id).unwrap().status.stealthed = true;
        assert!(!w.gives_itself_away(&w.objects[&id]));
        w.battle.environment.landscape.carried.entry(id.0).or_default().mud = 0.1;
        assert!(w.gives_itself_away(&w.objects[&id]));
        w.battle.environment.landscape.carried.clear();
        w.battle.environment.landscape.ground.wet(CENTER.xz(), 0.5);
        assert!(!w.gives_itself_away(&w.objects[&id]), "still water hides a still unit");
        w.objects.get_mut(&id).unwrap().movement.velocity = Vec3::X;
        assert!(w.gives_itself_away(&w.objects[&id]));
    }

    #[test]
    fn a_saved_fuse_and_flash_finish_the_same_after_reload() {
        let mut w = world(MotionRules::Enhanced);
        let id = wreck(&mut w, Vec3::ZERO, 1.);
        w.battle.environment.landscape.ground.deposit(CENTER.xz() + Vec2::X * 32., Deposit::Gas, 1.);
        w.battle.environment.landscape.ground.burn(CENTER.xz() + Vec2::X * 32., 1.5);
        w.push_loose_bodies(CENTER - Vec3::X * 4., 20., 60.);
        w.advance_landscape(3, 0.);
        let mut restored = world(MotionRules::Enhanced);
        let builder = crate::save_load::SnapshotBuilder::new();
        let bytes = generals_save::codec::encode(&builder.create_world_snapshot(&w).unwrap()).unwrap();
        let snapshot = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
        builder.restore_from_snapshot(&snapshot, &mut restored).unwrap();
        assert_eq!(restored.battle.environment.landscape, w.battle.environment.landscape);
        assert!(body(&restored, id).fuse > 0);
        assert_eq!(restored.battle.environment.landscape.ground.take_flashes().len(), 1);
    }
}
