use super::*;

/// Read-only script/physics input to the receiving terrain renderer.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PresentationTerrainMotion {
    pub paused: bool,
    /// Logic frame this observation was taken on (drives the C++ W3DDisplay
    /// `syncTime` step: one frame length per new frame, frozen when paused).
    pub frame: u32,
    pub gravity: f32,
    pub breeze: Option<PresentationTreeBreeze>,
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
        }
    }
}
impl PresentationTerrainMotion {
    pub(crate) fn from_logic(logic: &GameLogic) -> Self {
        let interpreter = logic.script_interpreter();
        let breeze = interpreter.map(|interpreter| {
            let frame = interpreter.frame();
            let info = &frame.breeze_info;
            PresentationTreeBreeze {
                version: i32::from(info.breeze_version),
                lean: info.lean,
                intensity: info.intensity,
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
            gravity: logic.physics_definitions.effective.gravity,
            breeze,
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
        first.physics_definitions.effective.gravity = -0.25;
        second.physics_definitions.effective.gravity = -2.0;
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
    #[test]
    #[cfg(feature = "game_client")]
    fn absent_receiving_script_observation_is_not_an_ambient_default() {
        assert!(PresentationTerrainMotion::default().native().is_err());
    }
}

#[cfg(feature = "game_client")]
impl PresentationTerrainMotion {
    pub(crate) fn wind(self) -> glam::Vec2 {
        self.breeze.map_or(glam::Vec2::ZERO, |b| {
            let period = b.period.max(1) as u32;
            let phase = (self.frame % period) as f32 * std::f32::consts::TAU / period as f32;
            glam::Vec2::from(b.direction).normalize_or_zero()
                * (b.lean + b.intensity * phase.cos()).sin()
        })
    }
}

#[cfg(feature = "game_client")]
fn in_surface_view(matrix: glam::Mat4, point: glam::Vec3, margin: f32) -> bool {
    let clip = matrix * point.extend(1.);
    clip.w > 0. && clip.x.abs().max(clip.y.abs()) <= margin * clip.w
}

#[cfg(feature = "game_client")]
impl PresentationFrame {
    /// Only visible sources may disturb the surface. Keep completed ticks
    /// for history and interpolated positions for immediate pressure.
    pub(crate) fn visible_surface_wakes(
        &self,
        view_projection: glam::Mat4,
        interpolate: impl Fn(ObjectId, glam::Vec3) -> glam::Vec3,
    ) -> [[[f32; 4]; 2]; 4] {
        let sources = self.objects.iter().filter_map(|o| {
            if o.destroyed
                || o.drawable_hidden
                || o.contained_by.is_some()
                || o.effectively_stealthed
                || o.fow_visibility.fully_obscures_drawable()
                || o.drawable_shroud.raw_status as u8
                    >= PresentationObjectShroudStatus::Fogged as u8
            {
                return None;
            }
            let p = o.position;
            if !in_surface_view(view_projection, p, 1.2) {
                return None;
            }
            let radius = if o.kind_of.contains(&KindOf::Aircraft)
                && p.y > o.ground_height + 2.
                && self.physics_visual_facts(o.id).is_some_and(|f| {
                    f.appearance == game_client::physics_visual::PhysicsVisualAppearance::Hover
                        && !f.object_disabled_held
                }) {
                (o.selection_radius * 3.).clamp(28., 58.)
            } else if o.kind_of.contains(&KindOf::Vehicle)
                && o.velocity.length_squared() > 4.
                && !o.airborne_target
            {
                -16.
            } else {
                return None;
            };
            let draw = interpolate(o.id, p);
            Some([[p.x, p.y, p.z, radius], [draw.x, draw.y, draw.z, radius]])
        });
        game_client::terrain::terrain_visual::TerrainVisualImpl::select_surface_wakes(sources)
    }

    pub(crate) fn visible_coastal_rocks(
        &self,
        view_projection: glam::Mat4,
    ) -> impl Iterator<Item = [f32; 4]> + '_ {
        (self.game_mode == crate::game_logic::GameMode::Shell)
            .then_some(&self.objects)
            .into_iter()
            .flat_map(|objects| objects.iter())
            .filter_map(move |o| {
                // Decorative props can have zero hit points while visible.
                if o.drawable_hidden || !o.template_name.starts_with("RocksG") {
                    return None;
                }
                let p = o.position;
                if !in_surface_view(view_projection, p, 1.4) {
                    return None;
                }
                // World-space footprints of the stock PRG clusters.
                let radius = match o.template_name.as_str() {
                    "RocksG05" | "RocksG07" | "RocksG14" => 76.,
                    "RocksG02" | "RocksG17" => 43.,
                    _ => 57.,
                };
                Some([p.x, p.y, p.z, radius])
            })
    }
}
