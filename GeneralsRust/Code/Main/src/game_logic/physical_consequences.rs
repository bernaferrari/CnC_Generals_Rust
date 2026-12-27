//! Enhanced consequences that follow from two bodies' physical profiles.
//!
//! Each rule asks [`Object::physical_profile`] for both participants and
//! applies [`PhysicalProfile::strike`]; nothing here matches template names.
//! Classic never reaches these paths: every entry point checks
//! `motion_rules.enhanced()` first.
use super::hit_cause::Cause;
use super::{GameLogic, KindOf, Object, ObjectId, ScriptPresentationEffects};
use glam::Vec3;

/// Damage fraction that leaks past an intact building to a sheltered body.
const BLAST_SHELTER: f32 = 0.35;
/// Broader waves wrap partially around buildings, never through mountains.
const BLAST_WRAPS_RADIUS: f32 = 200.;

/// Ground directions (x, z) of a structure's four sides, in `section_damage` order.
const SIDES: [[f32; 2]; 4] = [[1., 0.], [-1., 0.], [0., 1.], [0., -1.]];

/// The side of a structure centred at `center` that a hit from `from` lands on.
pub(crate) fn section_of(center: Vec3, from: Vec3) -> usize {
    let (dx, dz) = (from.x - center.x, from.z - center.z);
    if dx.abs() >= dz.abs() {
        if dx >= 0. { 0 } else { 1 }
    } else if dz >= 0. {
        2
    } else {
        3
    }
}

/// Missing support on opposite walls cancels. Adjacent failures can tip
/// the roof diagonally, while evenly undermined foundations settle in place.
pub(crate) fn weakened_side(sections: &[f32; 4]) -> Option<[f32; 2]> {
    let total: f32 = sections.iter().sum();
    let imbalance = glam::Vec2::new(sections[0] - sections[1], sections[2] - sections[3]);
    (total > 0. && imbalance.length_squared() >= (total * 0.4).powi(2))
        .then(|| imbalance.normalize().to_array())
}

impl GameLogic {
    /// Enhanced: remember which side of a structure lost `lost` health to a
    /// hit arriving from `from`.
    pub(crate) fn note_section_damage(&mut self, victim: ObjectId, from: Vec3, lost: f32, cause: Cause) {
        if !self.motion_rules.enhanced() || !(lost > 0.) || !from.is_finite() {
            return;
        }
        let Some(o) = self.objects.get_mut(&victim) else {
            return;
        };
        if !o.is_kind_of(KindOf::Structure) {
            return;
        }
        let center = o.get_position();
        let (now, info) = (self.frame, o.geometry_info());
        let (wide, left) = (info.bounding_circle_radius() * 0.8, o.health.current / o.health.maximum.max(1.));
        let out = from - center;
        // Several hits of one tick count as the most violent of them.
        let same = self.knocks.iter().find(|k| k.id == victim && k.tick == now);
        let knock = super::gunnery::Knock {
            id: victim, tick: now, left,
            cause: same.map_or(cause, |k| k.cause.max(cause)), lost: lost + same.map_or(0., |k| k.lost),
            // Where the line from the shooter meets the wall, a little above the ground.
            at: center + out.with_y(0.).clamp_length_max(wide) + Vec3::Y * (out.y.clamp(0., 60.) * (wide / out.length().max(1.)).min(1.) + 4.),
        };
        self.knocks.retain(|k| now < k.tick + 30 && (k.id != victim || k.tick != now));
        self.knocks.push(knock);
        self.alarm_crew(victim, from, left);
        let Some(o) = self.objects.get_mut(&victim) else { return };
        if (from - center).with_y(0.).length_squared() < 0.0001 {
            // A centered detonation has no preferred side.
            for face in &mut o.section_damage {
                *face += lost * 0.25;
            }
            return;
        }
        let side = section_of(center, from);
        let before = o.section_damage[side];
        let after = before + lost;
        o.section_damage[side] = after;
        if !o.health.is_alive() {
            return;
        }
        // Coalesce thresholds crossed by one hit into a single airborne load.
        let maximum = o.health.maximum.max(1.);
        let breaks = [0.15, 0.35, 0.60]
            .into_iter()
            .filter(|v| before < v * maximum && after >= v * maximum)
            .count();
        if breaks == 0 {
            return;
        }
        let material = o.body_material();
        let normal = glam::Vec2::from(SIDES[side]);
        let Some((start, face)) = self.facade_contact(victim, from - center) else {
            return;
        };
        if self.airflow_clear(start, face, |id| id != victim) {
            self.landscape
                .transport
                .shed(face, normal * 3., material, if cause.throws() { 0.3 } else { 0.1 } * breaks as f32);
        }
    }

    /// Fraction of a blast at `blast` that reaches `victim`: 1 in the open,
    /// less behind an intact solid building. The struck building itself, the
    /// shooter and anything the blast started inside never shelter.
    pub(crate) fn blast_exposure(
        &self,
        blast: Vec3,
        radius: f32,
        victim: &Object,
        shooter: ObjectId,
    ) -> f32 {
        self.blast_exposure_with_cache(blast, radius, victim, victim.get_position(), shooter, None)
    }

    pub(in crate::game_logic) fn blast_exposure_with_cache(
        &self,
        blast: Vec3,
        radius: f32,
        victim: &Object,
        contact: Vec3,
        shooter: ObjectId,
        air_cache: Option<&super::StructureAirCache>,
    ) -> f32 {
        if !self.motion_rules.enhanced() {
            return 1.;
        }
        let height = super::partition_geometry::max_height_above(victim.geometry_info());
        self.blast_exposure_at_with_cache(
            blast,
            radius,
            contact,
            height,
            Some(victim.id),
            shooter,
            air_cache,
        )
    }

    pub(in crate::game_logic) fn blast_exposure_at(
        &self,
        blast: Vec3,
        radius: f32,
        root: Vec3,
        height: f32,
        victim_id: Option<ObjectId>,
        shooter: ObjectId,
    ) -> f32 {
        self.blast_exposure_at_with_cache(blast, radius, root, height, victim_id, shooter, None)
    }

    pub(in crate::game_logic) fn blast_exposure_at_with_cache(
        &self,
        blast: Vec3,
        radius: f32,
        root: Vec3,
        height: f32,
        victim_id: Option<ObjectId>,
        shooter: ObjectId,
        air_cache: Option<&super::StructureAirCache>,
    ) -> f32 {
        let from = blast + Vec3::Y;
        let aim = root + Vec3::Y * (height * 0.5).clamp(0.5, 3.);
        let shield = self.terrain_transmission(from, aim);
        let include = |id| Some(id) != victim_id && id != shooter;
        let barriers = match air_cache {
            Some(cache) => cache.blast_barriers(&self.partition_manager, from, aim, include),
            None => self.blast_barriers(from, aim, include),
        };
        let pit = self.landscape.ground.sample(glam::Vec2::new(root.x, root.z));
        let cover = if root.y <= pit.height + 6. && from.y < aim.y + 12. {
            (pit.cover() - height * 0.2).max(0.)
        } else { 0. };
        shield * Self::wall_transmission(radius, barriers) / (1. + 0.23 * cover)
    }

    pub(crate) fn wall_transmission(radius: f32, barriers: usize) -> f32 {
        if barriers == 0 { return 1.; }
        let wrap = (radius / BLAST_WRAPS_RADIUS).clamp(0., 1.);
        let pass = BLAST_SHELTER + 0.25 * wrap * wrap;
        // Beyond four rows the direct front has dispersed into ambient pressure.
        pass.powi(barriers.min(4) as i32)
    }

    /// Fraction of the impulse left after crossing the highest obstruction
    /// above the source-to-receiver line. A steady slope is not a ridge.
    pub(crate) fn ridge_transmission(from: Vec3, to: Vec3, height: impl Fn(Vec3) -> f32) -> f32 {
        let delta = to - from;
        let steps = (delta.with_y(0.).length() / 5.).ceil().clamp(1., 64.) as usize;
        let mut peak = 0_f32;
        for i in 1..steps {
            let p = from + delta * (i as f32 / steps as f32);
            peak = peak.max(height(p) - p.y);
            if peak >= 30. { return 0.01; }
        }
        1. / (1. + peak * peak / 9.)
    }

    pub(crate) fn terrain_transmission(&self, from: Vec3, to: Vec3) -> f32 {
        let terrain = crate::read_or_recover(self.world_services.terrain());
        self.pressure_over_ground(terrain.geometry(), from, to)
    }

    /// Also used by the dust front with the renderer’s existing terrain loan.
    pub(crate) fn pressure_over_ground(
        &self, geometry: &generals_sim::terrain::TerrainGeometry<game_engine::common::ascii_string::AsciiString>,
        from: Vec3, to: Vec3,
    ) -> f32 {
        self.transmission_over_ground(geometry, from, to, 0.12)
    }

    pub(crate) fn pressure_over_ground_with_grid(
        grid: &crate::game_logic::pathfinding::PathfindingGrid,
        geometry: &generals_sim::terrain::TerrainGeometry<game_engine::common::ascii_string::AsciiString>,
        from: Vec3, to: Vec3,
    ) -> f32 {
        Self::transmission_over_ground_with_grid(grid, geometry, from, to, 0.12)
    }

    /// Pressure leaks past a deck, direct heat does not. Both follow
    /// the same ray through ridges, wall cells and elevated spans.
    pub(crate) fn transmission_over_ground(
        &self, geometry: &generals_sim::terrain::TerrainGeometry<game_engine::common::ascii_string::AsciiString>,
        from: Vec3, to: Vec3, through_deck: f32,
    ) -> f32 {
        let base = Self::transmission_over_ground_with_grid(&self.pathfinding_system.grid, geometry, from, to, through_deck);
        if base == 0. || self.landscape.ground.is_empty() { return base; }
        base * Self::ridge_transmission(from, to, |p| {
            let cell = self.landscape.ground.sample(glam::Vec2::new(p.x,p.z));
            if cell.rubble + cell.relief > 0. { cell.height - cell.water } else { f32::NEG_INFINITY }
        })
    }

    pub(super) fn transmission_over_ground_with_grid(
        grid: &crate::game_logic::pathfinding::PathfindingGrid,
        geometry: &generals_sim::terrain::TerrainGeometry<game_engine::common::ascii_string::AsciiString>,
        from: Vec3, to: Vec3, through_deck: f32,
    ) -> f32 {
        let map = &geometry.height_map;
        let has_ground = map.has_height_map();
        let floor = if grid.crosses_solid_span(geometry, from, to) { through_deck } else { 1. };
        if floor == 0. { return 0.; }
        floor * Self::ridge_transmission(from, to, |p| {
            let ground = if has_ground { map.get_ground_height(p.x, p.z, None) } else { f32::NEG_INFINITY };
            if grid.is_point_on_wall(p) { ground.max(grid.wall_height()) } else { ground }
        })
    }

    pub(crate) fn neutron_reach() -> f32 {
        generals_sim::special_power_strikes::retail_neutron_blasts().iter()
            .filter(|b| b.enabled)
            .map(|b| b.outer_radius)
            .fold(0., f32::max)
    }

    /// Freeze cover before the first casualty. All victims of this wave
    /// see the same walls, even when a nearer one is itself destroyed.
    pub(in crate::game_logic) fn screen_pressure_wave(
        &self, origin: Vec3, radius: f32, source: ObjectId,
        objects: &[(ObjectId, bool)], hits: &mut [generals_sim::special_power_strikes::NeutronDamageHit],
    ) {
        if !self.motion_rules.enhanced() || !hits.iter().any(|h| h.damage > 0. || h.topple_speed > 0. || h.set_burned) {
            return;
        }
        let from = origin + Vec3::Y;
        let hulls = self.collect_visible_shelter_hulls(objects.iter().filter_map(|&(id, _)| {
            let hull = self.air_obstacle(id)?;
            let reach = radius + hull.half.length();
            (id != source && hull.center.distance_squared(from) <= reach * reach).then_some(id)
        }));
        let terrain = crate::read_or_recover(self.world_services.terrain());
        let geometry = terrain.geometry();
        for hit in hits {
            let Some(&(id, _)) = objects.get(hit.target_index) else { continue };
            let Some(body) = self.objects.get(&id) else { continue };
            if !hit.set_burned && hit.damage <= 0. && body.topple_data.is_none() { continue; }
            let height = super::partition_geometry::max_height_above(body.geometry_info());
            let aim = body.get_position() + Vec3::Y * (height * 0.5).clamp(0.5, 3.);
            let mut transmission = self.pressure_over_ground(geometry, from, aim);
            transmission *= Self::wall_transmission(radius, hulls.pressure_barriers(from, aim));
            // The authored burn bit is an all-or-nothing cosmetic change.
            // Do not blacken a facade behind a ridge or several rows of cover.
            hit.set_burned &= transmission >= BLAST_SHELTER;
            hit.damage *= transmission;
            hit.topple_speed *= if transmission < 0.2 { 0. } else { transmission };
        }
    }

    /// Flight and strike registries already decide who is eligible and how
    /// much the weapon delivers. Freeze cover for that exact list before any
    /// excavation, structural failure or death callback can change the rays.
    /// Empty lists still transfer the payload to the landscape and air.
    pub(super) fn prepare_radial_impact<'a>(
        &mut self,
        origin: Vec3,
        radius: f32,
        medium: super::combat::DamageType,
        energy: f32,
        owner: ObjectId,
        hits: impl Iterator<Item = (ObjectId, &'a mut f32)>,
        effects: &mut ScriptPresentationEffects<'_>,
    ) {
        if !self.motion_rules.enhanced() || radius <= 0. || energy <= 0. {
            return;
        }
        let mut cache = None;
        for (id, damage) in hits {
            if let Some(obj) = self.objects.get(&id) {
                let air = cache.get_or_insert_with(|| self.build_structure_air_cache());
                *damage *= self.blast_exposure_with_cache(
                    origin, radius, obj, obj.get_position(), owner, Some(air),
                );
            }
        }
        let pressure = self.deliver_air_impact(origin, radius, medium, energy, 0., 0., owner);
        #[cfg(feature = "game_client")]
        if let Some(reach) = pressure
            && let Some(trees) = effects.terrain.as_deref_mut().and_then(|t| t.simulation_trees())
        {
            self.apply_terrain_tree_pressure(origin, reach, trees, |world, root, body, distance| {
                world.tree_pressure_load(origin, radius, owner, root, None, body,
                    energy * (1. - distance / reach))
            });
        }
        #[cfg(not(feature = "game_client"))]
        let _ = (pressure, effects);
    }

    pub(super) fn tree_pressure_load(
        &self, origin: Vec3, radius: f32, owner: ObjectId, root: Vec3, id: Option<ObjectId>,
        body: &generals_sim::material::PhysicalProfile, energy: f32,
    ) -> Option<f32> {
        let load = energy / (2. * body.resistance());
        if load < 0.01 { return None; }
        Some(load * self.blast_exposure_at(origin, radius, root, body.height, id, owner))
    }

    /// Optimized map trees have no Object or health pool. Their crown
    /// bounds supply size and their root is in native Z-up coordinates.
    #[cfg(feature = "game_client")]
    pub(in crate::game_logic) fn apply_terrain_tree_pressure(
        &mut self,
        center: Vec3,
        reach: f32,
        trees: &mut game_client::terrain::TreeStand,
        load_at: impl Fn(&Self, Vec3, &generals_sim::material::PhysicalProfile, f32) -> Option<f32>,
    ) {
        let swap = |p: Vec3| Vec3::new(p.x, p.z, p.y);
        let origin = swap(center);
        let branches = trees.apply_crown_load(origin, reach, |location, crown, rigid| {
            if !rigid {
                return None;
            }
            let root = swap(location);
            let body = super::falling_tree::terrain_profile(crown);
            let load = load_at(self, root, &body, root.distance(center))?;
            let away = (location - origin)
                .with_z(0.)
                .try_normalize()
                .unwrap_or(Vec3::X);
            game_client::terrain::tree_buffer::CrownLoad::from_pressure(away, load)
        });
        self.landscape.transport.shed_branches(branches);
    }

    /// Enhanced: a crashing aircraft that reaches the ground lands on whatever
    /// is beneath it. Each body under the wreck's footprint takes the share of
    /// the impact its own profile cannot absorb, as crush damage attributed to
    /// the wreck.
    pub(crate) fn apply_crash_landing_impact(
        &mut self,
        id: ObjectId,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Vec<ObjectId>> {
        if !self.motion_rules.enhanced() {
            return Ok(Vec::new());
        }
        let Some(wreck) = self.objects.get(&id) else { return Ok(Vec::new()) };
        let at = wreck.get_position();
        // The wreck falls at least as fast as a drop from where it began
        // tipping; never slower than a hard landing.
        let closing = (-wreck.movement.velocity.y).max(CRASH_MIN_SPEED)
            + wreck.movement.velocity.with_y(0.).length() * 0.25;
        let hits = self.crash_strikes(id, at, closing, |_| true);
        let struck = hits.iter().map(|&(victim, _)| victim).collect();
        self.apply_crash_hits(id, hits, effects)?;
        Ok(struck)
    }

    /// Bodies under a wreck's footprint at `at`, with the crush damage each
    /// takes from a contact at `closing` units per second. `admit` filters
    /// victims (a skid strikes each body once).
    pub(crate) fn crash_strikes(
        &self,
        id: ObjectId,
        at: Vec3,
        closing: f32,
        admit: impl Fn(ObjectId) -> bool,
    ) -> Vec<(ObjectId, f32)> {
        let Some(wreck) = self.objects.get(&id) else { return Vec::new() };
        let surface = self.ground_surface.as_ref();
        let mut striker = wreck.physical_profile(surface, self.frame);
        let reach = striker.radius;
        striker.integrity = 1.;
        let mut ids = Vec::new();
        self.partition_manager.visit_radius_coi_order(at.x, at.z, reach + 12., |raw| ids.push(ObjectId(raw)));
        ids.sort_unstable_by_key(|o| o.0);
        ids.dedup();
        let mut hits = Vec::new();
        for other in ids {
            if other == id || !admit(other) {
                continue;
            }
            let Some(o) = self.objects.get(&other) else { continue };
            if o.status.destroyed || !o.is_alive() || o.contained_by.is_some()
                || o.is_physics_held() || o.is_kind_of(KindOf::Projectile)
            {
                continue;
            }
            let p = o.get_position();
            let flat = (p - at).with_y(0.).length();
            let top = p.y + super::partition_geometry::max_height_above(o.geometry_info());
            if flat > reach + o.geometry_info().bounding_circle_radius() * 0.5
                || at.y > top + 2. || p.y > at.y + striker.height
                || self.separated_by_floor(at, p)
            {
                continue;
            }
            let struck = o.physical_profile(surface, self.frame);
            if matches!(struck.mobility, generals_sim::material::Mobility::Flying) {
                continue;
            }
            // Bodies at the edge of the footprint take a glancing share.
            let centered = 1. - (flat / (reach + 1.)).clamp(0., 0.7);
            let outcome = striker.strike(&struck, closing * centered);
            let damage = outcome.struck_damage * o.max_health.max(o.health.maximum);
            if damage > 0. {
                hits.push((other, damage));
            }
        }
        hits
    }

    /// Apply crush damage attributed to the wreck `id`.
    pub(crate) fn apply_crash_hits(
        &mut self,
        id: ObjectId,
        hits: Vec<(ObjectId, f32)>,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        for (victim, damage) in hits {
            self.apply_crushing_impact(Some(id), victim, damage, effects)?;
        }
        Ok(())
    }

    pub(in crate::game_logic) fn apply_crushing_impact(
        &mut self,
        source: Option<ObjectId>,
        victim: ObjectId,
        damage: f32,
        effects: &mut ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        use crate::game_logic::combat::DamageType;
        let context = crate::game_logic::object::DamageHitContext::new(
            source.and_then(|id| self.objects.get(&id)),
            None,
            DamageType::Crush,
        );
        self.apply_owned_damage_with_effects(
            victim,
            damage,
            source,
            DamageType::Crush,
            crate::game_logic::host_usa_pilot::HostDeathType::Crushed,
            None,
            &context,
            effects,
        )?;
        Ok(())
    }
}

/// Slowest touchdown a crash is treated as, in units per second.
const CRASH_MIN_SPEED: f32 = 12.;

#[cfg(test)]
pub(crate) mod tests {
    use crate::game_logic::{GameLogic, ObjectId, Team};
    use generals_sim::world_rules::MotionRules;
    use glam::Vec3;

    pub(crate) const CENTER: Vec3 = Vec3::new(105., 0., 105.);

    pub(crate) fn world(rules: MotionRules) -> GameLogic {
        let mut world = GameLogic::new();
        world.motion_rules = rules;
        let ini = r#"
Object Shelter
  KindOf = STRUCTURE IMMOBILE
  Geometry = BOX
  GeometryMajorRadius = 0.6
  GeometryMinorRadius = 6
  GeometryHeight = 12
  Body = ActiveBody BodyTag
    MaxHealth = 1000
    InitialHealth = 1000
  End
End
Object Tank
  KindOf = VEHICLE
  Geometry = BOX
  GeometryMajorRadius = 3
  GeometryMinorRadius = 2
  GeometryHeight = 3
  Body = ActiveBody BodyTag
    MaxHealth = 400
    InitialHealth = 400
  End
  Behavior = PhysicsBehavior Physics
    Mass = 50
  End
End
Object Rifleman
  KindOf = INFANTRY
  Geometry = CYLINDER
  GeometryMajorRadius = 1
  GeometryHeight = 2
  Body = ActiveBody BodyTag
    MaxHealth = 100
    InitialHealth = 100
  End
End
Object Tree
  KindOf = IMMOBILE SHRUBBERY
  Geometry = CYLINDER
  GeometryMajorRadius = 2
  GeometryHeight = 10
  Body = ActiveBody BodyTag
    MaxHealth = 50
    InitialHealth = 50
  End
End
Object Copter
  KindOf = AIRCRAFT VEHICLE
  Geometry = CYLINDER
  GeometryMajorRadius = 8
  GeometryHeight = 4
  Body = ActiveBody BodyTag
    MaxHealth = 300
    InitialHealth = 300
  End
  Behavior = PhysicsBehavior Physics
    Mass = 80
  End
End
"#;
        world.admit_object_ini_sources([("consequences.ini".into(), ini.into())]).unwrap();
        world
    }

    pub(crate) fn spawn(world: &mut GameLogic, name: &str, offset: Vec3) -> ObjectId {
        world.create_object(name, Team::Neutral, CENTER + offset).unwrap()
    }

    pub(crate) fn health(world: &GameLogic, id: ObjectId) -> f32 {
        world.objects[&id].health.current
    }

    #[test]
    fn interactive_fuel_tracks_follow_the_body_and_continue_after_reload() {
        use glam::Vec3Swizzles;
        let mut w = world(MotionRules::Enhanced);
        let id = spawn(&mut w, "Tank", Vec3::ZERO);
        w.landscape.ground.spill(CENTER.xz(), 1.);
        w.frame = 6;
        w.exchange_with_bodies(&mut Default::default()).unwrap();
        assert!(w.landscape.carried[&id.0].fuel > 0.);
        let mut restored = world(MotionRules::Enhanced);
        let builder = crate::save_load::SnapshotBuilder::new();
        let bytes =
            generals_save::codec::encode(&builder.create_world_snapshot(&w).unwrap()).unwrap();
        let snapshot = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .unwrap();
        assert_eq!(restored.landscape, w.landscape);
        let dest = CENTER + Vec3::X * 18.;
        for game in [&mut w, &mut restored] {
            assert!(game.set_owned_object_position_with_effects(
                id, dest, game.frame, &mut Default::default()
            ));
            game.frame = 12;
            game.exchange_with_bodies(&mut Default::default()).unwrap();
            assert!(game.landscape.ground.sample(dest.xz()).fuel > 0.);
        }
        assert_eq!(restored.landscape, w.landscape);
    }

    #[test]
    fn street_cover_accumulates_and_the_last_building_cannot_shield_itself() {
        let mut w = world(generals_sim::world_rules::MotionRules::Enhanced);
        let ids = [10., 20., 30.].map(|x| spawn(&mut w, "Shelter", Vec3::X * x));
        w.update_owned_partition_with_effects(&mut Default::default()).unwrap();
        let hulls = w.collect_visible_shelter_hulls(ids);
        for (id, count) in ids.into_iter().zip(0..) {
            let target = &w.objects[&id];
            let from = CENTER + Vec3::Y;
            let to = target.get_position() + 3. * Vec3::Y;
            assert_eq!(hulls.pressure_barriers(from, to), count);
            let expected = GameLogic::wall_transmission(210., count);
            assert_eq!(w.blast_exposure(CENTER, 210., target, ObjectId(9001)), expected);
        }
        assert_eq!(hulls.pressure_barriers(CENTER + Vec3::Y, CENTER + Vec3::Z * 80.), 0);
    }

    #[test]
    fn falling_facade_strikes_the_broken_side_and_leaves_cover() {
        let mut w = world(MotionRules::Enhanced);
        let wall = spawn(&mut w, "Shelter", Vec3::ZERO);
        let front = spawn(&mut w, "Rifleman", Vec3::X * 10.);
        let back = spawn(&mut w, "Rifleman", -Vec3::X * 10.);
        w.update_owned_partition_with_effects(&mut Default::default()).unwrap();
        w.drop_structure(wall, glam::Vec2::X, &mut Default::default()).unwrap();
        assert!(health(&w, front) < 100.);
        assert_eq!(health(&w, back), 100.);
        assert!(w.landscape.ground.iter().any(|(p, c)| p.x > CENTER.x && c.rubble > 0.));
    }

    #[test]
    fn collapse_pile_shadows_low_pressure_but_a_high_pass_clears_it() {
        use generals_sim::environment::transport::Release;
        let mut w = world(MotionRules::Enhanced);
        let from = CENTER - Vec3::X * 60.;
        let to = CENTER + Vec3::X * 60.;
        let before = w.terrain_transmission(from + Vec3::Y, to + Vec3::Y);
        w.release_structure(
            ObjectId(901),
            Release {
                at: CENTER,
                radius: 28.,
                direction: glam::Vec2::ZERO,
                fuel: 0.,
                material: generals_sim::material::Material::Concrete,
            },
            60.,
            false,
        );
        assert!(w.terrain_transmission(from + Vec3::Y, to + Vec3::Y) < 0.5 * before);
        assert_eq!(w.terrain_transmission(from.with_y(80.), to.with_y(80.)), 1.);
    }

    #[test]
    fn ridge_breaks_pressure_without_shielding_a_continuous_slope() {
        let from = Vec3::Y;
        let to = Vec3::new(100., 11., 0.);
        let slope = |p: Vec3| 0.1 * p.x;
        let strength = |bump| GameLogic::ridge_transmission(from, to, |p| {
            slope(p) + if (40.0..60.0).contains(&p.x) { bump } else { 0. }
        });
        assert_eq!(strength(0.), 1.);
        assert!(strength(4.) < 1. && strength(4.) > strength(12.));
        assert!(strength(40.) < 0.02);
        assert_eq!(GameLogic::ridge_transmission(from, to + Vec3::Y * 40., |p| {
            slope(p) + if (40.0..60.0).contains(&p.x) { 10. } else { 0. }
        }), 1.);
    }

    #[test]
    fn a_crash_respects_vertical_clearance_and_deck_support() {
        use generals_sim::material::{Mobility, Support};
        let mut world = world(MotionRules::Enhanced);
        let wreck = spawn(&mut world, "Copter", Vec3::ZERO);
        let upper = spawn(&mut world, "Tank", Vec3::Y * 25.);
        let tank = world.objects.get_mut(&upper).unwrap();
        tank.pathfind_layer = 2;
        tank.ground_height = tank.get_position().y;
        let body = tank.physical_profile(None, 0);
        assert_eq!((body.mobility, body.support), (Mobility::Chassis, Support::Deck));
        world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
        world.apply_crash_landing_impact(wreck, &mut Default::default()).unwrap();
        assert_eq!(health(&world, upper), 400.);
    }

    #[test]
    fn enhanced_crash_landing_damages_what_it_lands_on_by_its_properties() {
        let mut outcomes = Vec::new();
        for rules in [MotionRules::Classic, MotionRules::Enhanced] {
            let mut world = world(rules);
            let wreck = spawn(&mut world, "Copter", Vec3::new(0., 1., 0.));
            let tank = spawn(&mut world, "Tank", Vec3::ZERO);
            let soldier = spawn(&mut world, "Rifleman", Vec3::new(5., 0., 0.));
            let far = spawn(&mut world, "Tank", Vec3::new(40., 0., 0.));
            world.objects.get_mut(&wreck).unwrap().movement.velocity = Vec3::new(0., -20., 0.);
            world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
            world.apply_crash_landing_impact(wreck, &mut Default::default()).unwrap();
            let lost = |id: ObjectId, max: f32| {
                let o = &world.objects[&id];
                if o.is_alive() { 1. - o.health.current / max } else { 1. }
            };
            outcomes.push((lost(tank, 400.), lost(soldier, 100.), lost(far, 400.)));
        }
        assert_eq!(outcomes[0], (0., 0., 0.), "Classic: authored OCLs only");
        let (tank, soldier, far) = outcomes[1];
        assert!(tank > 0., "the hull under the wreck is hit: {outcomes:?}");
        assert!(soldier > tank, "flesh gives way before armour: {outcomes:?}");
        assert_eq!(far, 0., "outside the footprint nothing happens");
    }

    #[test]
    fn enhanced_toppled_trees_stay_where_they_fall_and_classic_removes_them() {
        let mut states = Vec::new();
        for rules in [MotionRules::Classic, MotionRules::Enhanced] {
            let mut world = world(rules);
            let tree = spawn(&mut world, "Tree", Vec3::ZERO);
            world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
            let trunk = world.objects.get_mut(&tree).unwrap();
            assert!(!trunk.try_topple_from_crusher(2, CENTER.x - 5., CENTER.z, 1.), "not killed at once");
            assert_eq!(
                trunk.topple_data.as_ref().map(|t| t.state),
                Some(crate::game_logic::host_topple::HostToppleState::Falling)
            );
            for _ in 0..300 {
                world.frame += 1;
                world.update_ai(&[tree], 1. / 30.).unwrap();
            }
            let fallen = world.objects.get(&tree).map(|o| {
                (
                    o.is_alive() && !o.status.destroyed,
                    o.topple_data.as_ref().is_some_and(|t| !t.kill_when_toppled && t.state == crate::game_logic::host_topple::HostToppleState::Down),
                    o.topple_data.as_ref().map(|t| t.lean_radians).unwrap_or(0.),
                    o.topple_data.as_ref().map(|t| (t.state, t.kill_when_toppled, t.angular_velocity)),
                )
            });
            states.push(fallen);
        }
        let classic = states[0];
        assert!(classic.is_none_or(|(alive, lying, _, _)| !alive && !lying), "Classic kills on landing: {states:?}");
        let (alive, lying, lean, _) = states[1].expect("Enhanced keeps the trunk");
        assert!(alive && lying, "{states:?}");
        assert!(lean > 1.4, "lying flat, not upright: {lean}");
    }

    /// cnc-svbd: a fast crusher used to hand ToppleUpdate its per-second
    /// speed, so the trunk bounced forever a few degrees off the ground.
    #[test]
    fn trees_crushed_at_speed_finish_falling_in_both_modes() {
        for rules in [MotionRules::Classic, MotionRules::Enhanced] {
            let mut world = world(rules);
            let tree = spawn(&mut world, "Tree", Vec3::ZERO);
            let tank = spawn(&mut world, "Tank", Vec3::new(-4., 0., 0.));
            {
                let tank = world.objects.get_mut(&tank).unwrap();
                tank.crusher_level = 2;
                tank.movement.velocity = Vec3::X * 90.;
            }
            world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
            world.try_topple_on_collide_with_effects(tank, tree, &mut Default::default()).unwrap();
            let mut landed = None;
            for frame in 0..300 {
                world.frame += 1;
                world.update_ai(&[tree], 1. / 30.).unwrap();
                let down = world.objects.get(&tree).is_none_or(|o| {
                    o.status.destroyed
                        || o.topple_data.as_ref().is_some_and(|t| t.state == crate::game_logic::host_topple::HostToppleState::Down)
                });
                if down {
                    landed = Some(frame);
                    break;
                }
            }
            let landed = landed.unwrap_or_else(|| panic!("{rules:?}: the trunk never settled"));
            assert!(landed > 5, "{rules:?}: a tree falls over time, not at once ({landed})");
        }
    }
}
