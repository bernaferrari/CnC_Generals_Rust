//! One session's baseline/effective lighting. Parser drafts carry values only.
pub(crate) use game_engine::common::ini::ini_game_data::LightingContentRules;
use game_engine::common::ini::ini_game_data::{TIME_OF_DAY_FIRST, TerrainLighting, TimeOfDay};
#[derive(Debug, Clone, Default)]
pub(crate) struct LightingDefinitions {
    pub(crate) base: LightingContentRules,
    pub(crate) effective: LightingContentRules,
    /// Last static LOD applied to this receiving session. The application
    /// GameLODManager is shared legacy preference state, not this authority.
    pub(crate) static_lod_level: Option<game_engine::common::ini::ini_game_lod::StaticGameLODLevel>,
    /// Receiver-owned `GlobalData::m_useTrees` after static LOD and Custom
    /// preference admission. Map creation must not re-read application globals.
    pub(crate) use_trees: bool,
}
impl LightingDefinitions {
    /// Install the track rules, run the original terrain reset, then publish the level.
    pub(crate) fn apply_static_lod(
        &mut self,
        selected: game_engine::common::ini::ini_game_lod::StaticGameLODLevel,
        rules: game_engine::common::ini::ini_game_data::TerrainTrackRules,
        reset_terrain: impl FnOnce(&Self),
    ) -> bool {
        use game_engine::common::ini::ini_game_lod::StaticGameLODLevel;
        let custom = selected == StaticGameLODLevel::Custom;
        if selected == StaticGameLODLevel::Unknown
            || (!custom && self.static_lod_level == Some(selected))
        {
            return false;
        }
        if !custom {
            let receiving = &mut self.effective.terrain_tracks;
            receiving.max_tank_track_edges = rules.max_tank_track_edges;
            receiving.max_tank_track_opaque_edges = rules.max_tank_track_opaque_edges;
            receiving.max_tank_track_fade_delay = rules.max_tank_track_fade_delay;
        }
        reset_terrain(self);
        self.static_lod_level = Some(selected);
        true
    }
}

/// Exact LightingData payload after version expansion; no native side effects.
#[derive(Debug, Clone)]
pub struct MapLighting {
    pub time_of_day: TimeOfDay,
    pub terrain: [[[f32; 9]; 3]; 4],
    pub objects: [[[f32; 9]; 3]; 4],
}
fn authored(row: [f32; 9]) -> TerrainLighting {
    use game_engine::common::ini::ini_game_data::{Coord3D, RGBColor};
    TerrainLighting {
        ambient: RGBColor::new(row[0], row[1], row[2]),
        diffuse: RGBColor::new(row[3], row[4], row[5]),
        light_pos: Coord3D::new(row[6], row[7], row[8]),
    }
}
impl super::GameLogic {
    pub(in crate::game_logic) fn apply_script_render_policy(
        &mut self,
        policy: generals_sim::scripting::world::ScriptRenderPolicy,
    ) {
        use generals_sim::scripting::world::ScriptRenderPolicy;

        match policy {
            ScriptRenderPolicy::DynamicLod(enabled) => self.set_show_dynamic_lod(enabled),
            ScriptRenderPolicy::InfantryLightScale(scale) => {
                self.rules.combat_rules.lighting_definitions.effective.infantry_override = scale;
            }
        }
    }

    pub(crate) fn apply_draw_dynamic_lod(&self, average_fps: f32) {
        game_engine::common::game_engine::GameEngine::apply_draw_dynamic_lod(
            self.services.world_services.common(),
            average_fps,
            self.show_dynamic_lod(),
        );
    }

    /// Admit the application-selected dynamic debris skip mask to this world.
    /// A separate generation counter then follows this world's OCL creation
    /// order rather than the process-global GameLODManager counter.
    pub fn admit_dynamic_debris_skip_mask(&mut self, mask: u32) {
        self.weapons.warheads.debris_lod.admit_dynamic_skip_mask(mask);
    }

    pub(crate) fn current_dynamic_debris_skip_mask(&self) -> u32 {
        self.weapons.warheads.debris_lod.dynamic_skip_mask
    }

    pub(crate) fn current_dynamic_debris_generations(&self) -> u32 {
        self.weapons.warheads.debris_lod.debris_generations
    }

    pub(crate) fn admit_dynamic_debris_runtime_state(&mut self, mask: u32, generations: u32) {
        self.weapons.warheads.debris_lod.admit_runtime_state(mask, generations);
    }

    pub(crate) fn admit_lighting_rules_base(&mut self, rules: LightingContentRules) {
        self.rules.combat_rules.lighting_definitions = LightingDefinitions {
            base: rules.clone(),
            effective: rules,
            static_lod_level: self.rules.combat_rules.lighting_definitions.static_lod_level,
            use_trees: self.rules.combat_rules.lighting_definitions.use_trees,
        };
    }
    pub(crate) fn lighting_rules_baseline(&self) -> &LightingContentRules {
        &self.rules.combat_rules.lighting_definitions.base
    }
    pub(crate) fn lighting_rules(&self) -> &LightingContentRules {
        &self.rules.combat_rules.lighting_definitions.effective
    }
    #[cfg(feature = "game_client")]
    pub(crate) fn native_lighting_time_of_day(&self) -> Option<game_client::system::TimeOfDay> {
        use game_client::system::TimeOfDay as Native;
        Some(match self.lighting_rules().time_of_day {
            TimeOfDay::Morning => Native::Morning,
            TimeOfDay::Afternoon => Native::Afternoon,
            TimeOfDay::Evening => Native::Evening,
            TimeOfDay::Night => Native::Night,
            TimeOfDay::Invalid => return None,
        })
    }
    #[cfg(test)]
    pub(crate) fn set_receiving_time_of_day(&mut self, time: TimeOfDay) {
        self.rules.combat_rules.lighting_definitions.effective.time_of_day = time;
    }
    pub(crate) fn admit_static_lod_level(
        &mut self,
        level: Option<game_engine::common::ini::ini_game_lod::StaticGameLODLevel>,
    ) {
        self.rules.combat_rules.lighting_definitions.static_lod_level = level;
    }
    pub(crate) fn current_static_lod_level(
        &self,
    ) -> Option<game_engine::common::ini::ini_game_lod::StaticGameLODLevel> {
        self.rules.combat_rules.lighting_definitions.static_lod_level
    }
    pub(crate) fn admit_map_tree_setting(&mut self, use_trees: bool) {
        self.rules.combat_rules.lighting_definitions.use_trees = use_trees;
    }
    pub(crate) fn current_map_tree_setting(&self) -> bool {
        self.rules.combat_rules.lighting_definitions.use_trees
    }
    /// Record the application-selected LOD and return whether it applied here.
    /// Custom retains this world's effective track rules and always applies.
    pub fn apply_receiving_static_lod(
        &mut self,
        selected_level: game_engine::common::ini::ini_game_lod::StaticGameLODLevel,
        rules: game_engine::common::ini::ini_game_data::TerrainTrackRules,
    ) -> bool {
        self.rules.combat_rules.lighting_definitions
            .apply_static_lod(selected_level, rules, |_| {})
    }
    /// Current effective terrain-track rules admitted by this world.
    pub fn effective_terrain_track_rules(
        &self,
    ) -> game_engine::common::ini::ini_game_data::TerrainTrackRules {
        self.rules.combat_rules.lighting_definitions.effective.terrain_tracks
    }
    /// A rejected companion draft never partially mutates the receiving owner.
    pub(crate) fn admit_lighting_companion_sources(
        &mut self,
        texts: &[String],
    ) -> Result<(), String> {
        let mut rules = self.rules.combat_rules.lighting_definitions.base.clone();
        for text in texts {
            rules = rules.overlay_ini_text(text)?;
            rules.water_definitions = rules
                .water_definitions
                .overlay_ini_text(text, game_engine::common::ini::INILoadType::CreateOverrides)?;
        }
        self.rules.combat_rules.lighting_definitions.effective = rules;
        Ok(())
    }
    pub(crate) fn apply_map_lighting(&mut self, lighting: &MapLighting) {
        let rules = &mut self.rules.combat_rules.lighting_definitions.effective;
        rules.time_of_day = lighting.time_of_day;
        for tod in 0..4 {
            for slot in 0..3 {
                rules.terrain[tod + TIME_OF_DAY_FIRST][slot] =
                    authored(lighting.terrain[tod][slot]);
                rules.objects[tod + TIME_OF_DAY_FIRST][slot] =
                    authored(lighting.objects[tod][slot]);
            }
        }
    }
}

/// C++ GameLogic.cpp skips every SHRUBBERY map row while trees are disabled,
/// except when Recorder::isMultiplayer forces tree creation for multiplayer.
#[inline]
pub(crate) const fn map_object_allowed_by_tree_lod(
    is_shrubbery: bool,
    use_trees: bool,
    recorder_is_multiplayer: bool,
) -> bool {
    !is_shrubbery || use_trees || recorder_is_multiplayer
}

#[cfg(test)]
mod map_tree_lod_tests {
    use super::map_object_allowed_by_tree_lod;

    #[test]
    fn shrubbery_rows_follow_receiver_trees_and_recorder_override() {
        for (shrubbery, use_trees, recorder_mp, expected) in [
            (false, false, false, true),
            (true, false, false, false),
            (true, true, false, true),
            (true, false, true, true),
            (false, false, true, true),
        ] {
            assert_eq!(
                map_object_allowed_by_tree_lod(shrubbery, use_trees, recorder_mp),
                expected,
                "shrubbery={shrubbery}, use_trees={use_trees}, recorder_mp={recorder_mp}"
            );
        }
    }
}

/// Effective lighting captured for world restore.
/// The application baseline remains admitted from content; this is current state.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct LightingContinuation {
    time_of_day: u8,
    terrain: [[[f32; 9]; 3]; 5],
    objects: [[[f32; 9]; 3]; 5],
    num_global_lights: i32,
    infantry_light_scale: [f32; 5],
    infantry_override: f32,
    force_models_to_follow_time_of_day: bool,
    force_models_to_follow_weather: bool,
    use_draw_module_lod: bool,
    use_tree_sway: bool,
}

/// Exact serde representation of `LightingContinuation` used by typed save
/// state. Every float is stored as its IEEE binary32 bits so `-0.0`,
/// subnormals, and NaN payloads remain distinguishable until validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct LightingContinuationBits {
    pub(crate) time_of_day: u8,
    pub(crate) terrain: [[[u32; 9]; 3]; 5],
    pub(crate) objects: [[[u32; 9]; 3]; 5],
    pub(crate) num_global_lights: i32,
    pub(crate) infantry_light_scale: [u32; 5],
    pub(crate) infantry_override: u32,
    pub(crate) force_models_to_follow_time_of_day: bool,
    pub(crate) force_models_to_follow_weather: bool,
    pub(crate) use_draw_module_lod: bool,
    pub(crate) use_tree_sway: bool,
}

impl LightingContinuation {
    pub(crate) fn to_exact_bits(&self) -> LightingContinuationBits {
        LightingContinuationBits {
            time_of_day: self.time_of_day,
            terrain: std::array::from_fn(|tod| {
                std::array::from_fn(|i| self.terrain[tod][i].map(f32::to_bits))
            }),
            objects: std::array::from_fn(|tod| {
                std::array::from_fn(|i| self.objects[tod][i].map(f32::to_bits))
            }),
            num_global_lights: self.num_global_lights,
            infantry_light_scale: self.infantry_light_scale.map(f32::to_bits),
            infantry_override: self.infantry_override.to_bits(),
            force_models_to_follow_time_of_day: self.force_models_to_follow_time_of_day,
            force_models_to_follow_weather: self.force_models_to_follow_weather,
            use_draw_module_lod: self.use_draw_module_lod,
            use_tree_sway: self.use_tree_sway,
        }
    }

    pub(crate) fn from_exact_bits(bits: &LightingContinuationBits) -> Self {
        Self {
            time_of_day: bits.time_of_day,
            terrain: std::array::from_fn(|tod| {
                std::array::from_fn(|i| bits.terrain[tod][i].map(f32::from_bits))
            }),
            objects: std::array::from_fn(|tod| {
                std::array::from_fn(|i| bits.objects[tod][i].map(f32::from_bits))
            }),
            num_global_lights: bits.num_global_lights,
            infantry_light_scale: bits.infantry_light_scale.map(f32::from_bits),
            infantry_override: f32::from_bits(bits.infantry_override),
            force_models_to_follow_time_of_day: bits.force_models_to_follow_time_of_day,
            force_models_to_follow_weather: bits.force_models_to_follow_weather,
            use_draw_module_lod: bits.use_draw_module_lod,
            use_tree_sway: bits.use_tree_sway,
        }
    }
}
fn row(light: &TerrainLighting) -> [f32; 9] {
    [
        light.ambient.r,
        light.ambient.g,
        light.ambient.b,
        light.diffuse.r,
        light.diffuse.g,
        light.diffuse.b,
        light.light_pos.x,
        light.light_pos.y,
        light.light_pos.z,
    ]
}
impl super::GameLogic {
    pub(crate) fn capture_lighting_continuation(&self) -> LightingContinuation {
        let rules = self.lighting_rules();
        LightingContinuation {
            time_of_day: rules.time_of_day as u8,
            terrain: std::array::from_fn(|tod| {
                std::array::from_fn(|i| row(&rules.terrain[tod][i]))
            }),
            objects: std::array::from_fn(|tod| {
                std::array::from_fn(|i| row(&rules.objects[tod][i]))
            }),
            num_global_lights: rules.num_global_lights,
            infantry_light_scale: rules.infantry_light_scale,
            infantry_override: rules.infantry_override,
            force_models_to_follow_time_of_day: rules.force_models_to_follow_time_of_day,
            force_models_to_follow_weather: rules.force_models_to_follow_weather,
            use_draw_module_lod: rules.use_draw_module_lod,
            use_tree_sway: rules.use_tree_sway,
        }
    }
    pub(crate) fn validate_lighting_continuation(
        &self,
        saved: &LightingContinuation,
    ) -> Result<LightingContentRules, String> {
        let time = match saved.time_of_day {
            0 => TimeOfDay::Invalid,
            1 => TimeOfDay::Morning,
            2 => TimeOfDay::Afternoon,
            3 => TimeOfDay::Evening,
            4 => TimeOfDay::Night,
            _ => return Err("invalid receiving lighting time-of-day".into()),
        };
        if saved
            .terrain
            .iter()
            .chain(saved.objects.iter())
            .flatten()
            .flatten()
            .any(|f| !f.is_finite())
            || saved.infantry_light_scale.iter().any(|f| !f.is_finite())
            || !saved.infantry_override.is_finite()
        {
            return Err("non-finite receiving lighting continuation".into());
        }
        let mut rules = self.lighting_rules().clone();
        rules.time_of_day = time;
        rules.terrain =
            std::array::from_fn(|tod| std::array::from_fn(|i| authored(saved.terrain[tod][i])));
        rules.objects =
            std::array::from_fn(|tod| std::array::from_fn(|i| authored(saved.objects[tod][i])));
        rules.num_global_lights = saved.num_global_lights;
        rules.infantry_light_scale = saved.infantry_light_scale;
        rules.infantry_override = saved.infantry_override;
        rules.force_models_to_follow_time_of_day = saved.force_models_to_follow_time_of_day;
        rules.force_models_to_follow_weather = saved.force_models_to_follow_weather;
        rules.use_draw_module_lod = saved.use_draw_module_lod;
        rules.use_tree_sway = saved.use_tree_sway;
        Ok(rules)
    }
    #[cfg(test)]
    pub(crate) fn restore_lighting_continuation(
        &mut self,
        saved: &LightingContinuation,
    ) -> Result<(), String> {
        let rules = self.validate_lighting_continuation(saved)?;
        self.rules.combat_rules.lighting_definitions.effective = rules;
        Ok(())
    }

    /// Commit rules that were fully validated while the WorldSnapshot was
    /// still a read-only candidate. This commit is infallible and belongs
    /// before restored Objects are reconstructed from the snapshot.
    pub(crate) fn install_validated_lighting_rules(&mut self, rules: LightingContentRules) {
        self.rules.combat_rules.lighting_definitions.effective = rules;
    }
}

#[cfg(test)]
mod debris_generation_snapshot_tests {
    use crate::game_logic::GameLogic;
    use crate::save_load::snapshot::SnapshotBuilder;

    #[test]
    fn dynamic_debris_generation_continues_from_save_per_world() {
        let builder = SnapshotBuilder::new();
        let mut source = GameLogic::new();
        source.admit_dynamic_debris_skip_mask(1);
        let _ = source.weapons.warheads.debris_lod.is_debris_skipped();
        let _ = source.weapons.warheads.debris_lod.is_debris_skipped();
        let snapshot = builder.create_world_snapshot(&source).expect("capture");
        let expected: Vec<_> = (0..6)
            .map(|_| source.weapons.warheads.debris_lod.is_debris_skipped())
            .collect();
        let bytes = generals_save::codec::encode(&snapshot).expect("encode save");
        let snapshot: crate::save_load::snapshot::WorldSnapshot =
            generals_save::codec::decode_exact(&bytes).expect("decode save");

        let mut restored = GameLogic::new();
        restored.admit_dynamic_debris_skip_mask(1);
        for _ in 0..5 {
            let _ = restored.weapons.warheads.debris_lod.is_debris_skipped();
        }
        let mut peer = GameLogic::new();
        peer.admit_dynamic_debris_skip_mask(1);
        let _ = peer.weapons.warheads.debris_lod.is_debris_skipped();
        let peer_before = peer.current_dynamic_debris_generations();

        builder
            .restore_from_snapshot(&snapshot, &mut restored)
            .expect("restore save");
        let actual: Vec<_> = (0..6)
            .map(|_| restored.weapons.warheads.debris_lod.is_debris_skipped())
            .collect();
        assert_eq!(actual, expected);
        assert_eq!(peer.current_dynamic_debris_generations(), peer_before);
    }

    #[test]
    fn rejected_snapshot_keeps_receiving_debris_counter() {
        let builder = SnapshotBuilder::new();
        let source = GameLogic::new();
        let mut snapshot = builder.create_world_snapshot(&source).expect("capture");
        snapshot.audio_policy.policy.volumes.sound = f32::NAN;

        let mut receiving = GameLogic::new();
        receiving.admit_dynamic_debris_skip_mask(3);
        for _ in 0..7 {
            let _ = receiving.weapons.warheads.debris_lod.is_debris_skipped();
        }
        let before = receiving.current_dynamic_debris_generations();
        assert!(
            builder
                .restore_from_snapshot(&snapshot, &mut receiving)
                .is_err()
        );
        assert_eq!(receiving.current_dynamic_debris_generations(), before);
    }
}
