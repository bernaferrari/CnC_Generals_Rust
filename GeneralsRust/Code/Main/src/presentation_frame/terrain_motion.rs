use super::*;
#[cfg(feature = "game_client")]
use generals_sim::surface_motion::{Interaction, Phase};

/// Read-only script/physics input to the receiving terrain renderer.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PresentationTerrainMotion {
    pub paused: bool,
    /// Logic frame this observation was taken on (drives the C++ W3DDisplay
    /// `syncTime` step: one frame length per new frame, frozen when paused).
    pub frame: u32,
    pub gravity: f32,
    pub breeze: Option<PresentationTreeBreeze>,
    #[serde(default)]
    pub sky: generals_sim::sky::Sky,
    /// Latest lightning: where it touched and how bright it still is.
    #[serde(default)]
    pub bolt: [f32; 4],
}
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PresentationTreeBreeze {
    pub version: i32,
    pub lean: f32,
    pub intensity: f32,
    pub direction: [f32; 2],
    pub randomness: f32,
    pub period: i32,
}
impl Default for PresentationTerrainMotion {
    fn default() -> Self {
        Self {
            paused: false,
            frame: 0,
            gravity: -1.0,
            breeze: None,
            sky: Default::default(),
            bolt: [0.; 4],
        }
    }
}
impl PresentationTerrainMotion {
    pub(crate) fn from_logic(logic: &GameLogic) -> Self {
        let interpreter = logic.script_interpreter();
        let sky = logic.sky();
        let gale = sky.gale();
        let bolt = logic.battle.environment.last_bolt.map_or([0.; 4], |(at, p)| {
            [p.x, p.y, p.z, generals_sim::sky::afterglow(logic.get_frame().wrapping_sub(at))]
        });
        let breeze = interpreter.map(|interpreter| {
            let frame = interpreter.frame();
            let info = &frame.breeze_info;
            PresentationTreeBreeze {
                version: i32::from(info.breeze_version),
                lean: info.lean * gale,
                intensity: info.intensity * gale,
                direction: info.direction_vec,
                randomness: info.randomness,
                period: i32::from(info.breeze_period.max(1)),
            }
        });
        Self {
            paused: logic.is_paused()
                || interpreter.is_some_and(|interpreter| {
                    let frame = interpreter.frame();
                    frame.freeze_by_debug || frame.freeze_by_script
                }),
            frame: logic.get_frame(),
            gravity: logic.rules.combat_rules.physics_definitions.effective.gravity,
            breeze,
            sky,
            bolt,
        }
    }
    #[cfg(feature = "game_client")]
    pub(crate) fn native(
        self,
    ) -> Result<game_client::terrain::terrain_visual::TerrainVisualMotion, String> {
        let info = self
            .breeze
            .ok_or("native terrain requires its receiving ScriptEngine observation")?;
        Ok(game_client::terrain::terrain_visual::TerrainVisualMotion {
            paused: self.paused,
            frame: self.frame,
            gravity: self.gravity,
            sky: self.sky,
            bolt: self.bolt,
            breeze: game_client::terrain::BreezeInfo {
                breeze_version: info.version,
                lean: info.lean,
                intensity: info.intensity,
                direction_vec: glam::Vec2::from(info.direction),
                randomness: info.randomness,
                breeze_period: info.period,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn receiving_terrain_motion_observes_only_its_script_and_physics_owner() {
        let mut first = GameLogic::new();
        let mut second = GameLogic::new();
        let first_engine =
            gamelogic::scripting::engine::ScriptEngine::new_in_published_world().unwrap();
        first_engine.set_breeze_info(0.25, 0.5, 0.75, 17, 0.125);
        first.install_owned_script_engine(first_engine);
        let mut second_engine =
            gamelogic::scripting::engine::ScriptEngine::new_in_published_world().unwrap();
        second_engine.set_breeze_info(1.25, 2.5, 3.75, 29, 0.625);
        second_engine.set_time_frozen_debug(true);
        second.install_owned_script_engine(second_engine);
        first.rules.combat_rules.physics_definitions.effective.gravity = -0.25;
        second.rules.combat_rules.physics_definitions.effective.gravity = -2.0;
        let baseline = PresentationTerrainMotion::from_logic(&first);
        let foreign = PresentationTerrainMotion::from_logic(&second);
        assert!(!baseline.paused);
        assert!(foreign.paused);
        assert_eq!(baseline.gravity, -0.25);
        assert_eq!(foreign.gravity, -2.0);
        assert_eq!(baseline.breeze.unwrap().intensity, 0.5);
        assert_eq!(foreign.breeze.unwrap().intensity, 2.5);
        second
            .script_interpreter()
            .unwrap()
            .frame_mut()
            .breeze_info
            .set_sway(2.0, 9.0, 8.0, 41, 0.0);
        second.set_paused(true);
        drop(second);
        assert_eq!(PresentationTerrainMotion::from_logic(&first), baseline);
        first.set_paused(true);
        assert!(PresentationTerrainMotion::from_logic(&first).paused);
    }

    #[cfg(feature = "game_client")]
    #[test]
    #[ignore = "requires retail Zero Hour content via GENERALS_RETAIL_CONTENT_ROOT"]
    fn retail_shell_transport_wake() {
        use crate::game_logic::GameMode;
        use crate::parallel_harness::RetailWorldDefinitions;

        let definitions = RetailWorldDefinitions::load_for_verification().unwrap();
        let mut world = definitions.boot_skirmish_world().unwrap();
        world.with_own_services_mut(|world| {
            world.start_new_game(GameMode::Shell).unwrap();
            assert!(world.load_map("Maps/ShellMapMD/ShellMapMD.map"));
        });
        let transports = world.host_objects().registered()
            .filter(|(_, obj)| obj.get_template().name == "AmphibiousTransport")
            .map(|(id, _)| *id)
            .collect::<Vec<_>>();
        assert_eq!(transports.len(), 2);
        let mut wet_trails = std::collections::HashSet::new();
        for tick in 1..=120 {
            world.with_own_services_mut(GameLogic::update);
            if tick % 30 != 0 {
                continue;
            }
            let frame = world.with_own_services_mut(|world| {
                PresentationFrame::try_build_from_logic(world, 0).unwrap()
            });
            for &id in &transports {
                let hull = frame.objects.iter().find(|o| o.id == id).unwrap();
                assert!(hull.terrain.cell_is_underwater);
                let [x, y, z, radius] = frame.interaction(hull).and_then(|i| pressure(i, Phase::Residual))
                    .unwrap_or_else(|| panic!("missing wake at tick {tick}, position {:?}, contact {:?}",
                        hull.position, hull.terrain.surface_contact));
                let behind = hull.position - glam::Vec3::new(x, y, z);
                assert!(radius < 0. && behind.length() < -radius);
                assert!(behind.dot(hull.motion.velocity) > 0.);
                assert_eq!(behind.y, 0.);
                let surface = hull.terrain.surface_contact.unwrap().height();
                let stern = glam::Vec3::new(x, surface + 2., z);
                if world.battle.environment.atmosphere.parcels().iter().any(|p|
                    p.heat == 0. && p.visible_vapor() && p.influence(stern) > 0.)
                {
                    wet_trails.insert(id);
                }
            }
        }
        assert_eq!(wet_trails.len(), transports.len(), "each transport should lift its own wake");
    }

    #[test]
    #[cfg(feature = "game_client")]
    fn receiving_terrain_motion_shares_visible_reefs_across_modes() {
        use crate::game_logic::{GameMode, Object, ThingTemplate};
        let mut world = GameLogic::new();
        world.add_object(Object::new(ThingTemplate::new("RocksG02"), ObjectId(77), Team::USA));
        let mut frame = PresentationFrame::try_build_from_logic(&mut world, 1).unwrap();
        let rock = &mut frame.objects[0];
        rock.position = Vec3::ZERO;
        rock.vision.fow_visibility = ObjectVisibility::FULLY_VISIBLE;
        rock.vision.drawable_shroud.raw_status = PresentationObjectShroudStatus::PartialClear;
        frame.poses.surface_motion = frame.freeze_surface_motion(None);
        let first = |f: &PresentationFrame| f.visible_coastal_rocks(glam::Mat4::IDENTITY).next();
        for mode in [GameMode::Shell, GameMode::Skirmish, GameMode::SinglePlayer] {
            frame.match_info.game_mode = mode;
            assert_eq!(first(&frame), Some([0., 0., 0., 43.]));
        }
        frame.objects[0].vision.drawable_shroud.raw_status = PresentationObjectShroudStatus::Fogged;
        frame.poses.surface_motion = frame.freeze_surface_motion(None);
        assert_eq!(first(&frame), None);
    }

    #[test]
    #[cfg(feature = "game_client")]
    fn receiving_terrain_motion_only_shelters_with_visible_structures() {
        use crate::game_logic::{Object, ThingTemplate};
        let mut world = GameLogic::new();
        let mut warehouse = ThingTemplate::new("Warehouse");
        warehouse.add_kind_of(KindOf::Structure);
        world.add_object(Object::new(warehouse, ObjectId(77), Team::USA));
        let mut frame = PresentationFrame::try_build_from_logic(&mut world, 1).unwrap();
        let wall = &mut frame.objects[0];
        wall.kind_of = vec![KindOf::Structure].into();
        wall.vision.fow_visibility = ObjectVisibility::FULLY_VISIBLE;
        wall.vision.drawable_shroud.raw_status = PresentationObjectShroudStatus::PartialClear;
        assert_eq!(frame.visible_shelters().next(), Some(ObjectId(77)));
        let mut inputs = crate::presentation_frame::environment::SurfaceDrawInputs::default();
        inputs.capture(&frame, &world);
        let expected = world.air_obstacle(ObjectId(77)).unwrap();
        let frozen = inputs.shelters.obstacles().next().unwrap();
        assert_eq!(frozen.center, expected.center);
        assert_eq!(frozen.half, expected.half);
        frame.objects[0].stealth.effectively_stealthed = true;
        assert_eq!(inputs.shelters.obstacles().count(), 1);
        inputs.capture(&frame, &world);
        assert_eq!(inputs.shelters.obstacles().count(), 0);
        assert_eq!(frame.visible_shelters().next(), None);
        frame.objects[0].stealth.effectively_stealthed = false;
        frame.objects[0].vision.drawable_shroud.raw_status = PresentationObjectShroudStatus::Fogged;
        assert_eq!(frame.visible_shelters().next(), None);
    }

    #[test]
    #[cfg(feature = "game_client")]
    fn receiving_terrain_motion_tracks_visible_horizontal_hull_travel() {
        use crate::game_logic::{Object, ThingTemplate};
        let mut world = GameLogic::new();
        world.add_object(Object::new(ThingTemplate::new("Hull"), ObjectId(77), Team::USA));
        let mut frame = PresentationFrame::try_build_from_logic(&mut world, 1).unwrap();
        let hull = &mut frame.objects[0];
        hull.kind_of = vec![KindOf::Boat].into();
        hull.vision.fow_visibility = ObjectVisibility::FULLY_VISIBLE;
        hull.vision.drawable_shroud.raw_status = PresentationObjectShroudStatus::PartialClear;
        hull.bounds.selection_radius = 24.;
        hull.motion.velocity = Vec3::Y * 30.;
        assert!(frame.freeze_surface_motion(None).live.is_empty());
        frame.objects[0].motion.velocity = Vec3::Z * 8.;
        let slow = frame.freeze_surface_motion(None).live[0].1[3];
        frame.objects[0].motion.velocity = Vec3::X * 60.;
        let fast = frame.freeze_surface_motion(None).live[0].1[3];
        assert!(fast < slow && slow < 0.);
        let trail = |f: &PresentationFrame| pressure(f.interaction(&f.objects[0])?, Phase::Residual);
        // A dry hull still moves air. A wet one sheds a wake behind it,
        // even when reversing or drifting sideways.
        assert!(trail(&frame).is_none());
        frame.objects[0].terrain.cell_is_underwater = true;
        let center = frame.objects[0].position;
        let forward = trail(&frame).unwrap();
        assert!(forward[0] < center.x);
        assert_eq!(forward[2], center.z);
        frame.objects[0].motion.velocity *= -1.;
        assert!(trail(&frame).unwrap()[0] > center.x);
        frame.world_env.terrain_motion.frame = 6;
        frame.poses.surface_motion = frame.freeze_surface_motion(None);
        // Tick 6 is never drawn. The hidden tick 7 carries only the old
        // visible wake and cannot mutate or expose the previous snapshot.
        let mut next = frame.clone();
        next.world_env.terrain_motion.frame = 7;
        next.objects[0].stealth.effectively_stealthed = true;
        let hidden = next.freeze_surface_motion(Some(&frame));
        assert!(hidden.live.is_empty());
        assert_eq!(frame.poses.surface_motion.live.len(), 1);
        let fresh = next.freeze_surface_motion(None);
        assert_ne!(hidden.deposits, fresh.deposits);
        next.local.player_id += 1;
        assert_eq!(next.freeze_surface_motion(Some(&frame)).deposits, fresh.deposits);
        next.local.player_id = frame.local.player_id;
        next.poses.host_physics_visuals.world_epoch += 1;
        assert_eq!(next.freeze_surface_motion(Some(&frame)).deposits, fresh.deposits);
        frame.objects[0].stealth.effectively_stealthed = true;
        assert!(trail(&frame).is_none());
        assert!(frame.freeze_surface_motion(None).live.is_empty());
    }

    #[test]
    #[cfg(feature = "game_client")]
    fn absent_receiving_script_observation_is_not_an_ambient_default() {
        assert!(PresentationTerrainMotion::default().native().is_err());
    }
}

#[cfg(feature = "game_client")]
impl PresentationTerrainMotion {
    pub(crate) fn wind(self) -> glam::Vec2 {
        self.native().map_or(glam::Vec2::ZERO, |motion| motion.air())
    }
}

#[cfg(feature = "game_client")]
pub(super) fn surface_visible(o: &RenderableObject) -> bool {
    !o.drawable_hidden
        && o.occupants.contained_by.is_none()
        && !o.stealth.effectively_stealthed
        && !o.vision.fow_visibility.fully_obscures_drawable()
        && (o.vision.drawable_shroud.raw_status as u8) < PresentationObjectShroudStatus::Fogged as u8
}

#[cfg(feature = "game_client")]
fn in_surface_view(matrix: glam::Mat4, point: glam::Vec3, margin: f32) -> bool {
    let clip = matrix * point.extend(1.);
    clip.w > 0. && clip.x.abs().max(clip.y.abs()) <= margin * clip.w
}

#[cfg(feature = "game_client")]
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct SurfaceMotion {
    pub(crate) live: Vec<(ObjectId, [f32; 4])>,
    pub(crate) wings: Vec<generals_sim::airflow::WingWake>,
    pub(crate) deposits: game_client::terrain::terrain_visual::SurfaceDeposits,
    rocks: Vec<[f32; 4]>,
}

#[cfg(feature = "game_client")]
fn pressure(interaction: Interaction, phase: Phase) -> Option<[f32; 4]> {
    use generals_sim::surface_motion::Pressure;
    let (patch, sign) = match interaction.pressure(phase)? {
        Pressure::Rotor(disc) => (disc, 1.),
        Pressure::Hull(hull) => (hull, -1.),
    };
    Some(patch.center.extend(sign * patch.radius).to_array())
}

#[cfg(feature = "game_client")]
impl PresentationFrame {
    /// One visibility decision per source, independent of camera and draw rate.
    pub(super) fn freeze_surface_motion(&self, previous: Option<&Self>) -> SurfaceMotion {
        let mut motion = SurfaceMotion::default();
        if let Some(prev) = previous.filter(|prev| {
            prev.local.player_id == self.local.player_id
                && prev.poses.host_physics_visuals.world_epoch == self.poses.host_physics_visuals.world_epoch
        }) {
            motion.deposits.clone_from(&prev.poses.surface_motion.deposits);
        }
        let mut sample = motion.deposits.advance(self.world_env.terrain_motion.frame);
        for o in self.objects.iter() {
            // Decorative reef props can have zero health.
            if o.template_name.starts_with("RocksG") && surface_visible(o) {
                let radius = match o.template_name.as_str() {
                    "RocksG05" | "RocksG07" | "RocksG14" => 76.,
                    "RocksG02" | "RocksG17" => 43.,
                    _ => 57.,
                };
                motion.rocks.push(o.position.extend(radius).to_array());
            }
            if !o.kind_of.iter().any(|k| matches!(k, KindOf::Aircraft | KindOf::Boat | KindOf::Vehicle)) {
                continue;
            }
            let Some(source) = self.interaction(o) else { continue };
            if let Interaction::Wake(wing) = source {
                motion.wings.push(wing);
            } else if let Some(live) = pressure(source, Phase::Live) {
                motion.live.push((o.id, live));
                if let Some(batch) = sample.as_deref_mut()
                    && let Some(trail) = pressure(source, Phase::Residual)
                {
                    batch.push(trail);
                }
            }
        }
        motion
    }

    pub(crate) fn visible_shelters(&self) -> impl Iterator<Item = ObjectId> + '_ {
        self.objects.iter()
            .filter(|o| !o.destroyed && o.kind_of.contains(&KindOf::Structure) && surface_visible(o))
            .map(|o| o.id)
    }

    /// Translate legacy classification once. Receivers need no unit names,
    /// locomotor rules or knowledge of visibility and containment flags.
    pub(super) fn interaction(&self, o: &RenderableObject) -> Option<Interaction> {
        use generals_sim::surface_motion::{Coupling, Motion};
        if o.destroyed || !surface_visible(o) {
            return None;
        }
        let has = |kind| o.kind_of.contains(&kind);
        let coupling = if has(KindOf::Aircraft) {
            self.physics_visual_facts(o.id)?.aircraft_coupling?
        } else if has(KindOf::Structure) {
            Coupling::Collapsing
        } else if o.orders.airborne_target || o.disables.held {
            return None;
        } else {
            crate::game_logic::Object::travel_kind(has)?
        };
        let motion = Motion {
            position: o.position,
            velocity: o.motion.velocity,
            radius: o.bounds.selection_radius,
            clearance: o.position.y - o.terrain.ground_height,
            in_water: o.terrain.cell_is_underwater || o.terrain.over_water,
        };
        match o.terrain.surface_contact {
            Some(contact) => contact.apply(motion, coupling)?,
            None => motion,
        }.resolve(coupling)
    }

    pub(crate) fn visible_coastal_rocks(
        &self,
        view_projection: glam::Mat4,
    ) -> impl Iterator<Item = [f32; 4]> + '_ {
        self.poses.surface_motion.rocks.iter().copied().filter(move |&[x, y, z, _]| {
            in_surface_view(view_projection, glam::Vec3::new(x, y, z), 1.4)
        })
    }
}
