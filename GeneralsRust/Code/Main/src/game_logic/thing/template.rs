use game_engine::common::thing::builder_ai_data::{DozerAIUpdateModuleData, WorkerAIUpdateModuleData};
use super::*;
use crate::assets::AuthoredDrawModel;
use generals_sim::crate_pickup::power_plant_sabotage::PowerPlantSabotageRule;
use std::sync::Arc;

/// ActiveBody subclasses expose health/history; InactiveBody inherits the
/// empty BodyModule interface. This is effective immutable content, not status.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum BodyKind {
    Active,
    Inactive,
    /// ActiveBody-family ImmortalBody (ImmortalBody.cpp:31-37 health floor).
    Immortal,
    /// ActiveBody-family HighlanderBody (HighlanderBody.cpp:33-34 floor;
    /// DAMAGE_UNRESISTABLE still kills).
    Highlander,
}

impl BodyKind {
    pub(crate) fn from_module_class(name: &str) -> Option<Self> {
        if name.eq_ignore_ascii_case("InactiveBody") {
            Some(Self::Inactive)
        } else if name.eq_ignore_ascii_case("ImmortalBody") {
            Some(Self::Immortal)
        } else if name.eq_ignore_ascii_case("HighlanderBody") {
            Some(Self::Highlander)
        } else if [
            "ActiveBody",
            "StructureBody",
            "HiveStructureBody",
            "UndeadBody",
        ]
        .iter()
        .any(|class| name.eq_ignore_ascii_case(class))
        {
            Some(Self::Active)
        } else {
            None
        }
    }
}

/// Backing slice of Draw modules: shares the immutable `Arc<ObjectDefinition>`
/// directly when admitted from `ReceivingObjectDefinitions` instead of cloning
/// ~22 MB of `DrawModuleDefinition` trees per world.
#[derive(Debug, Clone)]
enum DrawModuleStorage {
    Shared(std::sync::Arc<crate::assets::ObjectDefinition>),
    Owned(Box<[crate::assets::DrawModuleDefinition]>),
}

impl DrawModuleStorage {
    #[inline]
    fn as_slice(&self) -> &[crate::assets::DrawModuleDefinition] {
        match self {
            Self::Shared(def) => &def.draw_modules,
            Self::Owned(boxed) => boxed,
        }
    }
}

impl PartialEq for DrawModuleStorage {
    fn eq(&self, other: &Self) -> bool {
        self.as_slice() == other.as_slice()
    }
}

/// Thing Template - shared configuration data for Things
/// Immutable receiving Draw data copied from effective content. This runtime
/// identity is rebound after load and never extends historical save records.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ReceivingDrawModels {
    base_model: Option<String>,
    modules: DrawModuleStorage,
    // Tokenized once during admission; native projection shares this exact list.
    module_class_names: std::sync::Arc<Vec<String>>,
    transition_particle_modules: Box<[(u32, String)]>,
    /// Selection is a pure function of (immutable modules, bits); every object
    /// of this template asks for the same few condition masks every frame.
    select_cache: SelectCache<DrawSelection>,
    first_model_cache: SelectCache<String>,
}

/// Memo of `ReceivingDrawModels::select`. A copy starts empty and the cache is
/// never part of the value's identity.
#[derive(Debug)]
struct SelectCache<T>(
    std::sync::Mutex<
        game_engine::common::fast_hash::FxHashMap<u128, T>,
    >,
);

#[derive(Debug, Clone)]
struct DrawSelection {
    native: Arc<[AuthoredDrawModel]>,
    visible: Arc<[AuthoredDrawModel]>,
}

impl DrawSelection {
    fn new(rows: Vec<AuthoredDrawModel>) -> Self {
        let native: Arc<[AuthoredDrawModel]> = rows.into();
        // Model=None still owns playback. Most rosters can share the same
        // allocation for the native and mesh views of the selected state.
        let visible = if native.iter().any(|model| model.model_key.is_empty()) {
            native
                .iter()
                .filter(|model| !model.model_key.is_empty())
                .cloned()
                .collect()
        } else {
            Arc::clone(&native)
        };
        Self { native, visible }
    }
}

impl<T: Clone> SelectCache<T> {
    /// Distinct condition masks per template are few; bound it regardless.
    const MAX_ENTRIES: usize = 256;

    fn get(&self, bits: u128) -> Option<T> {
        self.0.lock().ok()?.get(&bits).cloned()
    }

    fn insert(&self, bits: u128, value: &T) {
        if let Ok(mut cache) = self.0.lock() {
            if cache.len() >= Self::MAX_ENTRIES {
                cache.clear();
            }
            cache.insert(bits, value.clone());
        }
    }
}

impl<T> Default for SelectCache<T> {
    fn default() -> Self {
        Self(Default::default())
    }
}

impl<T> Clone for SelectCache<T> {
    fn clone(&self) -> Self {
        Self::default()
    }
}

impl<T> PartialEq for SelectCache<T> {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl ReceivingDrawModels {
    #[cfg(feature = "game_client")]
    pub(crate) fn model_draw_shadow_module_indices(&self) -> impl Iterator<Item = u32> + '_ {
        self.modules
            .as_slice()
            .iter()
            .enumerate()
            .filter(|(_, module)| module.has_object_draw_interface())
            .map(|(index, _)| index as u32)
    }

    #[cfg(feature = "game_client")]
    pub(crate) fn draw_module_tags(&self) -> impl Iterator<Item = (u32, &str)> {
        self.modules.as_slice().iter().enumerate().filter_map(|(index, module)| {
            Some((index as u32, module.declaration.split_whitespace().nth(1)?))
        })
    }

    /// Drawable.cpp:436-448 reads ordered classes from its receiving ThingTemplate.
    /// This is authored identity, independent of selected models or GPU residency.
    pub(crate) fn module_class_names(&self) -> std::sync::Arc<Vec<String>> {
        std::sync::Arc::clone(&self.module_class_names)
    }

    #[cfg(feature = "game_client")]
    pub(crate) fn module_class_name(&self, index: u32) -> Option<&str> {
        self.module_class_names.get(index as usize).map(String::as_str)
    }

    pub(crate) fn object_draws(
        &self,
        bits: u128,
    ) -> std::result::Result<Vec<crate::assets::AuthoredDrawModel>, ()> {
        crate::assets::ObjectDefinition::select_object_draws_from_modules(self.modules.as_slice(), bits)
    }

    /// Complete receiving render-state roster; camera interfaces remain separate.
    pub(crate) fn native_render_draws(
        &self,
        bits: u128,
    ) -> std::result::Result<Arc<[AuthoredDrawModel]>, ()> {
        Ok(self.native_render_selection(bits)?.native)
    }

    fn native_render_selection(&self, bits: u128) -> std::result::Result<DrawSelection, ()> {
        if let Some(hit) = self.select_cache.get(bits) {
            return Ok(hit);
        }
        let rows = crate::assets::ObjectDefinition::select_native_render_draws_from_modules(
            self.modules.as_slice(),
            bits,
            self.base_model.as_deref(),
        )?;
        let selected = DrawSelection::new(rows);
        self.select_cache.insert(bits, &selected);
        Ok(selected)
    }

    pub(crate) fn apply_live_draw_transition_playback(
        &self,
        bits: u128,
        identity: &crate::assets::LiveDrawPlaybackIdentity,
        playback: &mut std::collections::HashMap<
            crate::assets::LiveDrawPlaybackKey,
            crate::assets::LiveDrawPlayback,
        >,
    ) -> std::result::Result<Arc<[AuthoredDrawModel]>, ()> {
        let dest = self.native_render_selection(bits)?;
        let mut changed = None;
        for (index, model) in dest.native.iter().enumerate() {
            if let Some(replacement) = crate::assets::ObjectDefinition::advance_live_draw_module(
                self.modules.as_slice(),
                playback,
                identity,
                model,
            ) {
                let models = changed.get_or_insert_with(|| dest.native.to_vec());
                models[index] = replacement;
            }
        }
        if let Some(mut models) = changed {
            models.retain(|model| !model.model_key.is_empty());
            Ok(models.into())
        } else {
            Ok(dest.visible)
        }
    }

    pub(crate) fn transition_particle_modules(&self) -> &[(u32, String)] {
        &self.transition_particle_modules
    }

    pub(crate) fn state_particle_rows(
        &self,
        module_index: u32,
        state_index: u32,
    ) -> Option<&[(String, String)]> {
        Some(self.modules.as_slice().get(module_index as usize)?
            .condition_states.get(state_index as usize)?
            .particle_sys_bones.as_slice())
    }

    pub(crate) fn first_object_draw(
        &self,
        bits: u128,
    ) -> std::result::Result<Option<crate::assets::AuthoredDrawModel>, ()> {
        crate::assets::ObjectDefinition::select_first_object_draw_from_modules(self.modules.as_slice(), bits)
    }

    /// First model key of `select`, without cloning the selected states.
    pub(crate) fn first_model_key(&self, bits: u128) -> String {
        if let Some(hit) = self.first_model_cache.get(bits) {
            return hit;
        }
        let key =
            crate::assets::ObjectDefinition::first_selected_model_key_from_modules(self.modules.as_slice(), bits)
                .unwrap_or_else(|| self.base_model.clone().unwrap_or_default());
        self.first_model_cache.insert(bits, &key);
        key
    }

    pub(crate) fn select(&self, bits: u128) -> Arc<[AuthoredDrawModel]> {
        self.native_render_selection(bits)
            .map(|selection| selection.visible)
            .unwrap_or_default()
    }
}

/// An immutable typed definition admitted by this content producer. Ordinary
/// template/frame clones retain the same definition identity. The mutable
/// namespace remains on GameLogic, never inside this shared value.
#[derive(Debug, Clone)]
pub(crate) struct ReceivingClientTemplate {
    definition: Arc<game_engine::common::thing::thing_template::AdmittedReceivingTemplate>,
    #[cfg(feature = "game_client")]
    supply_draw: Option<Arc<generals_presentation::supply_draw::SupplyDrawPlan>>,
    crate_collides: Option<Arc<[AuthoredCrateCollide]>>,
    sticky_bomb_offset_z: Option<f32>,
    pub(crate) open_contain_exit: Option<generals_sim::containment_exit::OpenContainExit>,
    pub(crate) railed_dock: Option<generals_sim::railed_transport::RailedDockDefinition>,
    pub(crate) railed_contain: Option<generals_sim::railed_transport::RailedContainDefinition>,
    pub(crate) railroad: Option<Arc<generals_sim::railroad::RailroadDefinition>>,
    ai_source: Option<ReceivingAiSource>,
    spawn_behavior: Option<Arc<generals_sim::object::spawn_behavior::SpawnBehaviorDefinition>>,
    has_whole_player_auto_heal: bool,
}

#[derive(Debug, Clone, Copy)]
struct ReceivingAiSource {
    ordinal: usize,
    is_jet: bool,
}

use generals_sim::crate_pickup::AuthoredCrateCollide;

impl PartialEq for ReceivingClientTemplate {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.definition, &other.definition)
    }
}

impl ReceivingClientTemplate {
    pub(crate) fn crate_collides(&self) -> Option<&std::sync::Arc<[AuthoredCrateCollide]>> {
        self.crate_collides.as_ref()
    }

    pub(crate) fn has_money_crate_collide(&self) -> bool {
        self.crate_collides.as_ref().is_some_and(|collides| {
            collides.iter().any(|collide| matches!(collide, AuthoredCrateCollide::Money(_)))
        })
    }

    #[inline]
    pub(crate) fn has_whole_player_auto_heal(&self) -> bool {
        self.has_whole_player_auto_heal
    }

    pub(crate) fn authored_kind_of_bits(&self) -> u128 {
        self.definition.template().get_kindof_bits()
    }

    #[cfg(feature = "game_client")]
    pub(crate) fn projected_model_decal(&self) -> Option<(&str, glam::Vec2, glam::Vec2)> {
        use game_engine::common::system::geometry::GeometryType;
        use game_engine::common::thing::thing_template::ShadowType;

        let template = self.definition.template();
        if template.get_shadow_type() != ShadowType::Decal {
            return None;
        }
        let texture_name = match template.get_shadow_texture_name().as_str() {
            "" => match template.get_template_geometry_info().geometry_type {
                GeometryType::Sphere | GeometryType::Cylinder => "shadow",
                GeometryType::Box => "shadows",
            },
            name if name.len() <= 1 => "shadow",
            name => name,
        };
        Some((
            texture_name,
            glam::Vec2::new(template.get_shadow_size_x(), template.get_shadow_size_y()),
            glam::Vec2::new(template.get_shadow_offset_x(), template.get_shadow_offset_y()),
        ))
    }

    /// Compare against another definition admitted by this receiving session.
    pub(crate) fn is_equivalent_to_admitted(
        &self,
        other: &game_engine::common::thing::thing_template::AdmittedReceivingTemplate,
    ) -> bool {
        self.definition.template().is_equivalent_to(other.template())
    }

    /// C++ ThingTemplate placement data from this session's admitted definition.
    pub(crate) fn placement_preview_facts(&self) -> (f32, (f32, f32, bool)) {
        let template = self.definition.template();
        let angle = template.get_placement_view_angle();
        let geometry = template.get_template_geometry_info();
        let major = geometry.major_radius().max(1.0);
        let is_box = matches!(
            geometry.geometry_type,
            game_engine::common::system::geometry::GeometryType::Box
        );
        let minor = if is_box {
            geometry.minor_radius().max(1.0)
        } else {
            major
        };
        (angle, (major, minor, is_box))
    }

    pub(crate) fn factory_exit_widths(&self) -> (f32, f32) {
        let template = self.definition.template();
        (
            template.get_factory_exit_width(),
            template.get_factory_extra_bib_width(),
        )
    }

    pub(crate) fn is_bridge(&self) -> bool {
        self.definition.is_bridge()
    }

    pub(crate) fn damage_sounds(&self) -> [Option<&str>; 2] {
        self.definition.damage_sounds()
    }

    pub(crate) fn behavior_modules(
        &self,
    ) -> &game_engine::common::thing::thing_template::ModuleInfo {
        self.definition.behavior_modules()
    }

    pub(crate) fn spawn_behavior(
        &self,
    ) -> Option<&Arc<generals_sim::object::spawn_behavior::SpawnBehaviorDefinition>> {
        self.spawn_behavior.as_ref()
    }

    /// TurretAI.cpp rejects a zero controlled-slot mask while constructing
    /// each authored turret, including an alternate on a non-selected AI.
    pub(crate) fn validate_turret_slots(&self) -> Result<(), String> {
        for entry in self.definition.behavior_modules().iter() {
            let data = entry.data.read();
            let Some(ai) = data.ai_update_data()
            else {
                continue;
            };
            for (name, turret) in [
                ("Turret", ai.turret_primary()),
                ("AltTurret", ai.turret_secondary()),
            ] {
                if turret.is_some_and(|data| data.turret_weapon_slots == 0) {
                    return Err(format!(
                        "{} {name} has no controlled weapon slots",
                        entry.name.as_str()
                    ));
                }
            }
        }
        Ok(())
    }

    fn particle_uplink_settings(
        &self,
    ) -> Option<generals_sim::special_power_strikes::ParticleUplinkSettings> {
        use gamelogic::object::behavior::ParticleUplinkCannonUpdateModuleData;
        use generals_sim::damage::{CombatDamage, DeathOutcome};
        use generals_sim::special_power_strikes::{
            ParticleManualDriveSettings, ParticleSwathSettings, ParticleUplinkFxSettings,
            ParticleUplinkSettings,
        };

        let fx_name = |name: &str| {
            let name = name.trim();
            (!name.is_empty() && !name.eq_ignore_ascii_case("None")).then(|| Box::<str>::from(name))
        };
        self.definition.behavior_modules().iter().find_map(|entry| {
            let guard = entry.data.read();
            let data = guard.downcast_ref::<ParticleUplinkCannonUpdateModuleData>()?;
            Some(ParticleUplinkSettings {
                manual_drive: ParticleManualDriveSettings {
                    manual_driving_speed: data.manual_driving_speed,
                    manual_fast_driving_speed: data.manual_fast_driving_speed,
                    double_click_to_fast_drive_delay: data.double_click_to_fast_drive_delay,
                },
                swath: ParticleSwathSettings {
                    swath_of_death_distance: data.swath_of_death_distance,
                    swath_of_death_amplitude: data.swath_of_death_amplitude,
                },
                damage_type: CombatDamage::from_store(data.damage_type),
                death_type: DeathOutcome::from_store(data.death_type),
                fx: ParticleUplinkFxSettings::Authored {
                    launch: fx_name(data.beam_launch_fx_name.as_str()),
                    ground_hit: fx_name(data.ground_hit_fx_name.as_str()),
                    launch_interval_frames: data.frames_between_launch_fx_refresh,
                },
            })
        })
    }

    pub(crate) fn has_behavior_module(&self, name: &str) -> bool {
        self.definition
            .behavior_modules()
            .iter()
            .any(|entry| entry.name.as_str().eq_ignore_ascii_case(name))
    }

    #[cfg(feature = "game_client")]
    pub(crate) fn supply_draw(&self) -> Option<&generals_presentation::supply_draw::SupplyDrawPlan> {
        self.supply_draw.as_deref()
    }

    #[cfg(feature = "game_client")]
    fn freeze_supply_draw(
        draws: &game_engine::common::thing::thing_template::ModuleInfo,
    ) -> Option<Arc<generals_presentation::supply_draw::SupplyDrawPlan>> {
        use gamelogic::object::draw::{W3DModelDrawModuleData, W3DSupplyDrawModuleData};
        use generals_presentation::supply_draw::{
            SupplyDrawListener, SupplyDrawPlan, SupplyPublicBonePalette, SupplyPublicBoneState,
        };

        let listeners = draws.iter().enumerate().filter_map(|(module_index, entry)| {
            if !entry.name.as_str().eq_ignore_ascii_case("W3DSupplyDraw") {
                return None;
            }
            let data = entry.data.read();
            let prefix = data.downcast_ref::<W3DSupplyDrawModuleData>()
                .map(|supply| Arc::from(supply.supply_bone_prefix.as_str()))
                .ok_or("receiving supply Draw module type differs from its declaration");
            Some(SupplyDrawListener { module_index, prefix })
        }).collect::<Box<[_]>>();
        if listeners.is_empty() {
            return None;
        }

        let pristine_models = draws.iter().filter_map(|entry| {
            let data = entry.data.read();
            let model = if let Some(supply) = data.downcast_ref::<W3DSupplyDrawModuleData>() {
                &supply.base
            } else if let Some(model) = data.downcast_ref::<W3DModelDrawModuleData>() {
                model
            } else if matches!(entry.name.as_str(), "W3DDefaultDraw" | "W3DLaserDraw") {
                return None;
            } else {
                return Some(Err(entry.name.as_str().to_owned()));
            };
            Some(Ok(SupplyPublicBonePalette {
                ignored_conditions: model.ignore_condition_states.bits(),
                default_state: model.default_state as usize,
                module_bones: model.extra_public_bones.iter()
                    .map(|name| name.as_str().to_owned()).collect(),
                states: model.condition_states.iter().map(|state| SupplyPublicBoneState {
                    conditions: state.conditions_yes.iter().map(|mask| mask.bits()).collect(),
                    model: if state.model_name.is_none() {
                        String::new()
                    } else {
                        state.model_name.as_str().to_owned()
                    },
                    bones: state.public_bones.iter()
                        .map(|name| name.as_str().to_owned()).collect(),
                }).collect(),
            }))
        }).collect();
        Some(Arc::new(SupplyDrawPlan { listeners, pristine_models }))
    }

    /// W3DTreeDraw registers with the terrain tree buffer and leaves decal
    /// admission to its typed DoShadow field (W3DTreeBuffer.cpp:1565-1584).
    pub(crate) fn has_only_tree_draws(&self) -> bool {
        let draws = self.definition.draw_modules();
        !draws.is_empty()
            && draws.iter().all(|entry| entry.name.as_str().eq_ignore_ascii_case("W3DTreeDraw"))
    }

    pub(crate) fn has_only_shadowless_tree_draws(&self) -> bool {
        let mut draws = self.definition.draw_modules().iter().peekable();
        draws.peek().is_some()
            && draws.all(|entry| {
                entry.name.as_str().eq_ignore_ascii_case("W3DTreeDraw")
                    && entry
                        .data
                        .read()
                        .downcast_ref::<gamelogic::object::draw::W3DTreeDrawModuleData>()
                        .is_some_and(|data| !data.do_shadow)
            })
    }

    pub(crate) fn uses_overlord_rider_draw(&self) -> bool {
        self.definition.draw_modules().iter().any(|entry| {
            [
                "W3DOverlordTankDraw",
                "W3DOverlordTruckDraw",
                "W3DOverlordAircraftDraw",
            ]
            .iter()
            .any(|name| entry.name.as_str().eq_ignore_ascii_case(name))
        })
    }

    pub(crate) fn receiving_jet_ai_data(
        &self,
    ) -> Option<parking_lot::MappedRwLockReadGuard<'_, game_engine::common::thing::jet_ai_data::JetAIUpdateModuleData>> {
        let entry = self.definition.behavior_modules().iter().nth(self.receiving_ai_source_index()?)?;
        entry.data.read().into_downcast::<game_engine::common::thing::jet_ai_data::JetAIUpdateModuleData>()
    }

    fn receiving_ai_source_index(&self) -> Option<usize> {
        self.ai_source.map(|source| source.ordinal)
    }

    pub(crate) fn occlusion_delay_frames(&self) -> u32 {
        self.definition.occlusion_delay_frames()
    }
    pub(crate) fn receiving_ai_policy(&self) -> Option<(u32, bool)> {
        let entry = self
            .definition
            .behavior_modules()
            .iter()
            .nth(self.receiving_ai_source_index()?)?;
        Some(crate::game_logic::object::receiving_ai_policy_data(&*entry.data.read()))
    }

    pub(crate) fn receiving_ai_base_data(
        &self,
    ) -> Option<impl std::ops::Deref<Target = game_engine::common::thing::ai_update_data::AIUpdateModuleData> + '_> {
        let entry = self
            .definition
            .behavior_modules()
            .iter()
            .nth(self.receiving_ai_source_index()?)?;
        game_engine::common::thing::module::ModuleDataGuard::try_map(
            entry.data.read(),
            |data| data.ai_update_data(),
        )
    }

    pub(crate) fn receiving_ai_identity(&self) -> Option<(u32, String, String)> {
        let ordinal = self.receiving_ai_source_index()?;
        let entry = self.definition.behavior_modules().iter().nth(ordinal)?;
        Some((
            ordinal as u32,
            entry.module_tag.as_str().to_owned(),
            entry.name.as_str().to_owned(),
        ))
    }

    pub(crate) fn receiving_ai_module_name(&self) -> Option<&str> {
        Some(
            self.definition
                .behavior_modules()
                .iter()
                .nth(self.receiving_ai_source_index()?)?
                .name
                .as_str(),
        )
    }

    pub(crate) fn receiving_ai_is_jet(&self) -> bool {
        self.ai_source.is_some_and(|source| source.is_jet)
    }

    pub(crate) fn dozer_ai_is_worker(&self) -> Option<bool> {
        let entry = self
            .definition
            .behavior_modules()
            .iter()
            .nth(self.receiving_ai_source_index()?)?;
        let guard = entry.data.read();
        let data = guard.as_any();
        if data.is::<WorkerAIUpdateModuleData>() {
            Some(true)
        } else if data.is::<DozerAIUpdateModuleData>() {
            Some(false)
        } else {
            None
        }
    }

    /// Repair rate from the installed Dozer/Worker AI definition.
    pub(crate) fn dozer_repair_health_per_second(&self) -> Option<f32> {
        let entry = self
            .definition
            .behavior_modules()
            .iter()
            .nth(self.receiving_ai_source_index()?)?;
        let guard = entry.data.read();
        let data = guard.as_any();
        if let Some(dozer) = data.downcast_ref::<DozerAIUpdateModuleData>() {
            Some(dozer.repair_health_percent_per_second)
        } else {
            data.downcast_ref::<WorkerAIUpdateModuleData>()
            .map(|worker| worker.repair_health_percent_per_second)
        }
    }

    pub(crate) fn dozer_ai_identity(&self) -> Option<(u32, String)> {
        let ordinal = self.receiving_ai_source_index()?;
        self.dozer_ai_is_worker()?;
        Some((
            ordinal as u32,
            self.definition
                .behavior_modules()
                .iter()
                .nth(ordinal)?
                .module_tag
                .as_str()
                .to_owned(),
        ))
    }

    /// Immutable sound slot of this actor's admitted receiving definition.
    pub(crate) fn per_unit_sound_event(&self, slot: &str) -> Option<&str> {
        self.definition.per_unit_sound_event(slot)
    }

    /// Reuse the module facts derived at admission only for that exact definition.
    pub(crate) fn for_presentation(
        plan: Arc<game_engine::common::thing::thing_template::AdmittedReceivingTemplate>,
        installed: Option<&Self>,
    ) -> Self {
        match installed {
            Some(template) if Arc::ptr_eq(&template.definition, &plan) => template.clone(),
            _ => Self::new(plan),
        }
    }

    pub(crate) fn new(
        template: std::sync::Arc<
            game_engine::common::thing::thing_template::AdmittedReceivingTemplate,
        >,
    ) -> Self {
        let crate_collides: Vec<_> = template
            .behavior_modules()
            .iter()
            .filter_map(|entry| AuthoredCrateCollide::from_module_data(entry.name.as_str(), &entry.data))
            .collect();
        let crate_collides = (!crate_collides.is_empty()).then(|| crate_collides.into());
        let sticky_bomb_offset_z = template.behavior_modules().iter().find_map(|entry| {
            if !entry.name.as_str().eq_ignore_ascii_case("StickyBombUpdate") {
                return None;
            }
            let data = entry.data.read();
            data.downcast_ref::<gamelogic::object::behavior::StickyBombUpdateModuleData>()
                .map(|sticky| sticky.offset_z)
        });
        let open_contain_exit = template.behavior_modules().iter().find_map(|entry| {
            use gamelogic::contain_module_overrides::ContainModuleDataKind;
            let data = entry.data.read();
            let kind = ContainModuleDataKind::from_module_data(&*data)?;
            let open = kind.open_data();
            Some(generals_sim::containment_exit::OpenContainExit {
                path_count: open.number_of_exit_paths,
                door_open_time: open.door_open_time,
            })
        });
        let railed_dock = template.behavior_modules().iter()
            .find(|entry| entry.name.as_str().eq_ignore_ascii_case("RailedTransportDockUpdate"))
            .and_then(|entry| {
                use gamelogic::object::production::RailedTransportDockUpdateData;
                entry.data.read().downcast_ref::<RailedTransportDockUpdateData>()
                    .map(RailedTransportDockUpdateData::definition)
            });
        let railed_contain = template.behavior_modules().iter()
            .find(|entry| entry.name.as_str().eq_ignore_ascii_case("RailedTransportContain"))
            .and_then(|entry| {
                use gamelogic::contain_module_overrides::ContainModuleDataKind;
                use generals_sim::railed_transport::RailedContainDefinition;
                let guard = entry.data.read();
                let ContainModuleDataKind::RailedTransport(data) = ContainModuleDataKind::from_module_data(&*guard)? else {
                    return None;
                };
                let data = &data.base;
                Some(RailedContainDefinition {
                    passengers_in_turret: data.base.passengers_in_turret,
                    armed_riders_upgrade_weapon_set: data.armed_riders_upgrade_weapon_set,
                    exit_bone: data.exit_bone.clone(),
                    go_aggressive_on_exit: data.go_aggressive_on_exit,
                    keep_container_velocity_on_exit: data.keep_container_velocity_on_exit,
                    exit_delay: data.exit_delay,
                    reset_mood_check_time_on_exit: data.reset_mood_check_time_on_exit,
                    orient_like_container_on_exit: data.orient_like_container_on_exit,
                    exit_pitch_rate: data.exit_pitch_rate,
                })
            });
        let railroad = template.behavior_modules().iter()
            .find(|entry| entry.name.as_str().eq_ignore_ascii_case("RailroadBehavior"))
            .and_then(|entry| {
                use gamelogic::object::update::ai_update::railroad_guide_ai_update::RailroadBehaviorModuleData;
                use generals_sim::railroad::{RailroadDefinition, RailroadTemplateRole};

                let guard = entry.data.read();
                let data = guard.downcast_ref::<RailroadBehaviorModuleData>()?;
                Some(Arc::new(RailroadDefinition {
                    role: if data.is_locomotive {
                        RailroadTemplateRole::Locomotive
                    } else {
                        RailroadTemplateRole::Carriage
                    },
                    speed_max: data.speed_max,
                    acceleration: data.acceleration,
                    braking: data.braking,
                    friction: data.friction,
                    wait_at_station_time: data.wait_at_station_time as i32,
                    carriage_template_names: data.carriage_template_names.iter()
                        .map(|name| name.as_str().to_owned())
                        .collect(),
                    running_garrison_speed_max: data.running_garrison_speed_max,
                    kill_speed_min: data.kill_speed_min,
                    running_sound: data.running_sound.get_event_name().to_owned(),
                    whistle_sound: data.whistle_sound.get_event_name().to_owned(),
                    clickety_clack_sound: data.clickety_clack_sound.get_event_name().to_owned(),
                    meaty_impact_sound: data.meaty_impact_default_sound.get_event_name().to_owned(),
                    big_metal_impact_sound: data.big_metal_impact_default_sound.get_event_name().to_owned(),
                    small_metal_impact_sound: data.small_metal_impact_default_sound.get_event_name().to_owned(),
                }))
            });
        // ThingTemplate.cpp replaces older AI declarations during admission.
        // Object.cpp caches the first non-null interface of that effective list.
        let ai_source = template.behavior_modules().iter().enumerate().find_map(|(ordinal, entry)| {
            let builtin = game_engine::common::thing::module_factory::builtin_behavior_has_ai_update_interface(
                entry.name.as_str(),
            );
            let data = entry.data.read();
            (builtin == Some(true) || data.is_ai_module_data()).then(|| ReceivingAiSource {
                ordinal,
                is_jet: data.as_any().is::<game_engine::common::thing::jet_ai_data::JetAIUpdateModuleData>(),
            })
        });
        let spawn_behavior = template.behavior_modules().iter()
            .find(|entry| entry.name.as_str().eq_ignore_ascii_case("SpawnBehavior"))
            .and_then(|entry| {
                use gamelogic::object::behavior::spawn_behavior::SpawnBehaviorModuleData;
                use generals_sim::object::spawn_behavior::SpawnBehaviorDefinition;
                use generals_sim::object_death::ObjectDeathDieMux;

                let guard = entry.data.read();
                let data = guard.downcast_ref::<SpawnBehaviorModuleData>()?;
                let die = &data.die_mux_data;
                Some(Arc::new(SpawnBehaviorDefinition {
                    spawn_templates: data.spawn_template_name_data.iter()
                        .map(|name| name.as_str().to_owned())
                        .collect(),
                    spawn_number: data.spawn_number_data,
                    replacement_delay: data.spawn_replace_delay_data as u32,
                    initial_burst: data.initial_burst,
                    one_shot: data.is_one_shot_data,
                    can_reclaim_orphans: data.can_reclaim_orphans,
                    aggregate_health: data.aggregate_health,
                    exit_by_budding: data.exit_by_budding,
                    spawned_require_spawner: data.spawned_require_spawner,
                    slaves_have_free_will: data.slaves_have_free_will,
                    die_mux: ObjectDeathDieMux {
                        death_types: die.death_types,
                        veterancy_levels: die.veterancy_levels,
                        exempt_status: die.exempt_status.bits(),
                        required_status: die.required_status.bits(),
                    },
                }))
            });
        let has_whole_player_auto_heal = template.behavior_modules().iter().any(|entry| {
            if !entry.name.as_str().eq_ignore_ascii_case("AutoHealBehavior") {
                return false;
            }
            let guard = entry.data.read();
            guard
                .downcast_ref::<gamelogic::object::behavior::AutoHealBehaviorModuleData>()
                .is_some_and(|data| data.affects_whole_player && data.initially_active)
        });
        Self {
            #[cfg(feature = "game_client")]
            supply_draw: Self::freeze_supply_draw(template.draw_modules()),
            definition: template,
            crate_collides,
            sticky_bomb_offset_z,
            open_contain_exit,
            railed_dock,
            railed_contain,
            railroad,
            ai_source,
            spawn_behavior,
            has_whole_player_auto_heal,
        }
    }

    pub(crate) fn audio_event(
        &self,
        slot: game_engine::common::thing::thing_template::ThingTemplateAudioType,
    ) -> Option<&game_engine::common::audio::AudioEventRts> {
        self.definition.audio_event(slot)
    }

    pub(crate) fn containment_module_audio(
        &self,
        enter: bool,
    ) -> Option<game_engine::common::audio::AudioEventRts> {
        for entry in self.definition.behavior_modules().iter() {
            let guard = entry.data.read();
            if let Some(kind) = gamelogic::contain_module_overrides::ContainModuleDataKind::from_module_data(&*guard) {
                let base = kind.open_data();
                let event = if enter {
                    base.enter_sound.as_ref()
                } else {
                    base.exit_sound.as_ref()
                }?;
                return Some(game_engine::common::audio::AudioEventRts::with_event_name(event.get_event_name()));
            }
        }
        None
    }

    fn threat_value(&self) -> u16 {
        self.definition.threat_value()
    }

    #[cfg(feature = "game_client")]
    pub(crate) fn client_admission(
        &self,
    ) -> game_client::core::game_client::PresentationModuleAdmission {
        game_client::core::game_client::PresentationModuleAdmission::Authored(
            std::sync::Arc::clone(&self.definition),
        )
    }
}

/// C++ `UpgradeMuxData` trigger fields of one authored upgrade module
/// (`TriggeredBy`, `ConflictsWith`, `RequiresAllTriggers`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpgradeMuxTriggers {
    pub triggered_by: Vec<String>,
    pub conflicts_with: Vec<String>,
    pub requires_all: bool,
}

impl UpgradeMuxTriggers {
    /// UpgradeMux::testUpgradeConditions against the upgrade set `has`.
    pub fn satisfied_by(&self, has: &impl Fn(&str) -> bool) -> bool {
        if self.triggered_by.is_empty() || self.conflicts_with.iter().any(|name| has(name)) {
            return false;
        }
        if self.requires_all {
            self.triggered_by.iter().all(|name| has(name))
        } else {
            self.triggered_by.iter().any(|name| has(name))
        }
    }
}

/// One authored `HordeUpdate` module (HordeUpdate.cpp `HordeUpdateModuleData`).
/// Defaults are the C++ module-data constructor values.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HordeUpdateRules {
    /// `UpdateRate` in logic frames (default LOGICFRAMES_PER_SECOND).
    pub update_rate_frames: u32,
    /// `KindOf` the other object must match (C++ `isKindOfMulti`).
    pub kind_of_mask: u128,
    /// `Count` — members within `Radius` (including self) for true hordesman.
    pub min_count: i32,
    /// `Radius` — FROM_BOUNDINGSPHERE_3D scan range.
    pub min_dist: f32,
    /// `RubOffRadius` — FROM_CENTER_2D honorary distance to a true member.
    pub rub_off_radius: f32,
    pub allies_only: bool,
    pub exact_match: bool,
    pub allowed_nationalism: bool,
}

impl Default for HordeUpdateRules {
    fn default() -> Self {
        Self {
            update_rate_frames: 30,
            kind_of_mask: 0,
            min_count: 0,
            min_dist: 0.0,
            rub_off_radius: 20.0,
            allies_only: true,
            exact_match: false,
            allowed_nationalism: true,
        }
    }
}

/// One authored `ModelConditionUpgrade` (ModelConditionUpgrade.cpp).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelConditionUpgradeRule {
    /// Module tag; keys the Object's `UpgradeMux::m_upgradeExecuted` latch.
    pub tag: String,
    pub mux: UpgradeMuxTriggers,
    /// `ConditionFlag` as a C++ ModelConditionFlags bit index.
    pub condition_bit: Option<u32>,
}

/// One authored `SubObjectsUpgrade` (SubObjectsUpgrade.cpp).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubObjectsUpgradeRule {
    /// Module tag; keys the Object's `UpgradeMux::m_upgradeExecuted` latch.
    pub tag: String,
    pub mux: UpgradeMuxTriggers,
    pub show: Vec<String>,
    pub hide: Vec<String>,
}

/// Name-based compatibility checks used by recurring host updates.
#[derive(Debug, Clone)]
pub(crate) struct LegacyTemplateTraits {
    source_name: String,
    pub(crate) wave_guide: bool,
    pub(crate) ecm_jammer: bool,
    pub(crate) ambulance_healer: bool,
    pub(crate) microwave_tank: bool,
    pub(crate) black_market: bool,
    pub(crate) fake_black_market: bool,
    pub(crate) oil_derrick: bool,
    pub(crate) supply_drop_zone: bool,
    pub(crate) missile_launcher: Option<crate::command_system::SpecialPowerType>,
    pub(crate) bridge_span: bool,
    pub(crate) height_die: Option<crate::game_logic::host_height_die::HeightDieIni>,
    pub(crate) lifetime_msec_range: Option<(u32, u32)>,
    pub(crate) gla_worker: bool,
    pub(crate) auto_find_healing: bool,
    pub(crate) mobile_name_fallback: bool,
}

fn contains_ascii_icase(haystack: &str, needle: &[u8]) -> bool {
    let bytes = haystack.as_bytes();
    bytes.len() >= needle.len()
        && bytes
            .windows(needle.len())
            .any(|w| w.iter().zip(needle).all(|(a, b)| a.to_ascii_lowercase() == *b))
}

impl LegacyTemplateTraits {
    fn from_name(name: &str) -> Self {
        use crate::game_logic::{
            host_black_market, host_ecm_jam, host_gla_worker, host_heal, host_height_die,
            host_microwave, host_missile_launcher_building_update, host_oil_derrick,
            host_supply_drop_zone, host_usa_pilot, host_wave_guide,
        };

        Self {
            source_name: name.to_owned(),
            wave_guide: host_wave_guide::is_wave_guide_template(name),
            ecm_jammer: host_ecm_jam::is_ecm_jammer(name),
            ambulance_healer: host_heal::is_ambulance_healer(name),
            microwave_tank: host_microwave::is_microwave_tank(name),
            black_market: host_black_market::is_black_market_template(name),
            fake_black_market: host_black_market::is_fake_black_market_template(name),
            oil_derrick: host_oil_derrick::is_oil_derrick_template(name),
            supply_drop_zone: host_supply_drop_zone::is_supply_drop_zone_template(name),
            missile_launcher: host_missile_launcher_building_update::special_power_from_object_template(name),
            bridge_span: generals_sim::bridge_behavior::is_bridge_span_template(name),
            height_die: host_height_die::height_die_ini_for_template(name),
            lifetime_msec_range: crate::game_logic::object::lifetime_msec_range_for_template(name),
            gla_worker: host_gla_worker::is_gla_worker_template(name),
            auto_find_healing: host_usa_pilot::is_auto_find_healing_template(name),
            mobile_name_fallback: contains_ascii_icase(name, b"dozer")
                || contains_ascii_icase(name, b"worker")
                || contains_ascii_icase(name, b"construction"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThingTemplate {
    pub name: String,
    #[serde(skip)]
    legacy_traits: std::sync::OnceLock<LegacyTemplateTraits>,
    /// Material and size classified once from the template name. Contacts,
    /// debris and surface responses read properties, never names.
    #[serde(skip)]
    physical_class: std::sync::OnceLock<(generals_sim::material::Material, generals_sim::material::SizeClass)>,
    pub display_name: String,
    pub kind_of: crate::game_logic::KindOfSet,
    /// C++ PartitionData::attachToObject excludes authored W3DDefaultDraw.
    #[serde(default)]
    pub(crate) default_draw_without_fog_memory: bool,
    /// Precomputed at admission: true iff any DrawModule authors ParticleSysBone.
    #[serde(skip)]
    pub(crate) has_particle_sys_bones: bool,
    /// Precomputed at admission: true iff a zero-condition (default) DrawModule
    /// condition state authors any ParticleSysBone.
    #[serde(skip)]
    pub(crate) has_default_particle_sys_bones: bool,
    /// Precomputed at admission: true iff any DrawModule authors an origin-bound
    /// (`NONE` or empty bone name) ParticleSysBone that can emit without bone pose data.
    #[serde(skip)]
    pub(crate) has_origin_particle_sys_bones: bool,
    /// Precomputed at admission: `Some(true/false)` when `receiving_object_definition`
    /// is present, avoiding per-frame `ThingFactory` lookups in `missile_launcher_ini`.
    #[serde(skip)]
    pub(crate) has_missile_launcher_behavior: Option<bool>,
    /// Precomputed at admission: `Some(true/false)` when `receiving_object_definition`
    /// is present, indicating whether any `PointDefenseLaserUpdate` behavior is authored.
    #[serde(skip)]
    pub(crate) has_point_defense_laser: Option<bool>,
    /// Precomputed at admission: `Some(true/false)` when `receiving_object_definition`
    /// is present, indicating whether any `PropagandaTowerBehavior` is authored.
    #[serde(skip)]
    pub(crate) has_propaganda_tower_behavior: Option<bool>,
    /// Precomputed at admission for `receiving_object_definition` templates:
    /// unconditional bits for `scan_active_frame_object_mask`.
    #[serde(skip)]
    pub(crate) static_frame_mask: Option<u64>,
    /// Precomputed at admission for `receiving_object_definition` templates:
    /// liveness-gated bits (`3`, `23`, `24`, `25`) for `scan_active_frame_object_mask`.
    #[serde(skip)]
    pub(crate) static_live_frame_mask: u64,
    /// Precomputed at admission: whether this template's name matches
    /// `is_bridge_span_template`.
    #[serde(skip)]
    pub(crate) is_bridge_span_name: Option<bool>,
    /// Precomputed at admission: whether this template's name matches the
    /// legacy `is_mobile()` name fallback (`dozer`/`worker`/`construction`).
    #[serde(skip)]
    pub(crate) is_mobile_name_fallback: Option<bool>,
    /// Effective immutable client module data; rebound from receiving content.
    /// Not serialized into the historical positional template wire format.
    #[serde(skip)]
    pub(crate) client_module_declarations: Option<Box<[crate::assets::ClientModuleDeclaration]>>,
    /// Complete effective source retained for receiving map overrides and rebind.
    #[serde(skip)]
    pub(crate) receiving_object_definition: Option<std::sync::Arc<crate::assets::ObjectDefinition>>,
    /// Turret configuration supplied with this template's effective definition.
    #[serde(skip)]
    pub(crate) turret_spawn_definition: Option<Box<crate::game_logic::object::TurretSpawnSpec>>,
    #[serde(skip)]
    pub(crate) receiving_client_template: Option<ReceivingClientTemplate>,
    /// SabotagePowerPlantCrateCollide rules in the template's behavior order.
    #[serde(skip)]
    pub(crate) power_plant_sabotage_rules: Box<[PowerPlantSabotageRule]>,
    /// Immutable transition-effect content rebound from the receiving catalog.
    #[serde(skip)]
    pub(crate) transition_damage_definition:
        Option<std::sync::Arc<crate::game_logic::host_transition_damage_fx::HostTransitionDamageFxData>>,
    #[serde(skip)]
    pub(crate) native_die_declarations:
        Option<Box<[crate::game_logic::native_die_definition::NativeDieDeclaration]>>,
    pub max_health: f32,
    /// Rebound from receiving content or validated saved module identity.
    /// Preserve the historical positional ThingTemplate serialization.
    #[serde(skip)]
    pub(crate) body_kind: Option<BodyKind>,
    /// C++ HighlanderBody is selected only by the authored Body module.
    #[serde(skip)]
    pub(crate) highlander_body: bool,
    /// Ordered receiving definitions; Some(empty) suppresses name inference.
    #[serde(skip)]
    pub(crate) native_lifecycle_definitions:
        Option<Box<[crate::game_logic::native_lifecycle_definition::NativeLifecycleDefinition]>>,
    #[serde(skip)]
    pub(crate) native_lifecycle_error: Option<String>,
    /// Immutable authored ActiveBody InitialHealth, bound before factory callbacks.
    /// Rebuild from receiving content; never change the historical template wire layout.
    #[serde(skip)]
    pub(crate) body_initial_health: Option<f32>,
    #[serde(skip)]
    pub(crate) body_definition_error: Option<String>,
    #[serde(skip)]
    pub(crate) selected_weapon_sets:
        Option<crate::game_logic::object::selected_weapon_set::BoundWeaponSets>,
    #[serde(skip)]
    pub(crate) mine_weapon_set_names: Option<[Option<String>; 3]>,
    #[serde(skip)]
    pub(crate) mine_weapon_set_shared: bool,
    pub armor: f32,
    /// C++ `ThingTemplate::m_visionRange` from Object INI `VisionRange`.
    /// Default 0 = reveal nothing (ThingTemplate.cpp:976).
    #[serde(default)]
    pub sight_range: f32,
    /// C++ `ThingTemplate::m_shroudClearingRange`. `-1` means use `sight_range`.
    #[serde(default = "default_template_shroud_clearing_range")]
    pub shroud_clearing_range: f32,
    /// C++ `ThingTemplate::m_shroudRevealToAllRange`. `-1` / `<= 0` means none.
    #[serde(default = "default_template_shroud_reveal_to_all_range")]
    pub shroud_reveal_to_all_range: f32,
    /// C++ `KINDOF_REVEAL_TO_ALL` — full ally-range looker for every player.
    #[serde(default)]
    pub reveal_to_all: bool,
    /// C++ `KINDOF_ALWAYS_VISIBLE` — never shrouded (UI feedback objects).
    #[serde(default)]
    pub always_visible: bool,
    pub build_cost: Resources,
    pub build_time: f32,
    /// C++ `ThingTemplate::m_buildable` (`BSTATUS_YES` = 0).
    #[serde(default)]
    pub buildable_status: u32,
    pub command_set_name: String,
    /// C++ `ThingTemplate::m_refundValue` from Object INI `RefundValue`.
    /// A zero value means "use BuildCost × GlobalData::SellPercentage";
    /// a non-zero value is an exact sale refund.
    #[serde(default)]
    pub refund_value: u16,
    /// C++ `ThingTemplate::m_threatValue` from Object INI `ThreatValue`.
    /// Object::addThreat stamps this, never BuildCost (Object.cpp:4873).
    #[serde(default)]
    pub threat_value: u16,
    pub model_name: Option<String>,
    /// Receiving effective content has resolved model presence, including an
    /// authored absence. Rebound on admission; never extends positional saves.
    #[serde(skip)]
    authored_draw_modules: Option<std::sync::Arc<ReceivingDrawModels>>,
    pub texture_name: Option<String>,
    /// C++ `ThingTemplate::m_assetScale` from Object INI `Scale`.
    #[serde(default = "default_asset_scale")]
    pub asset_scale: f32,
    /// Authored DockUpdate family.  Never infer this from a template name.
    #[serde(default)]
    pub dock_kind: DockKind,
    /// `DockUpdateModuleData::m_numberApproachPositionsData` from the
    /// receiving dock module. `None` means a test-built template with no
    /// authored module; admission always stores the effective C++ value.
    #[serde(default)]
    pub dock_number_approach_positions: Option<i32>,
    /// SupplyCenterDockUpdate::m_grantTemporaryStealthFrames.
    pub dock_temporary_stealth_frames: u32,
    /// `SupplyWarehouseDockUpdate::StartingBoxes`, when authored.  `Some(0)`
    /// is meaningful and must remain distinct from no warehouse module.
    #[serde(default)]
    pub dock_starting_boxes: Option<i32>,
    /// RepairDockUpdate module duration in real logic frames; absent means no module.
    /// The dock snapshot capsule preserves this immutable receiving definition.
    #[serde(skip)]
    pub(crate) repair_dock_frames_for_full_heal: Option<f32>,
    /// `SupplyWarehouseDockUpdate::DeleteWhenEmpty`.  It only applies to a
    /// warehouse dock; ordinary resource objects retain their own lifecycle.
    #[serde(default)]
    pub dock_delete_when_empty: bool,
    /// Exact `SupplyTruckAIUpdate` module data, when authored.
    #[serde(default)]
    pub supply_truck_metadata: Option<SupplyTruckMetadata>,
    /// C++ `SupplyTruckAIUpdateModuleData::m_suppliesDepletedVoice`.
    #[serde(default)]
    pub supplies_depleted_voice: String,
    /// Effective VoiceDefect content admitted by this session, not a global factory lookup.
    #[serde(skip)]
    pub voice_defect: Option<String>,
    /// Immutable per-template fear event admitted by the receiving session.
    #[serde(skip)]
    pub voice_fear: Option<String>,
    /// Effective receiving SoundPromotedVeteran/Elite/Hero cues; rebound on load.
    #[serde(skip)]
    pub sound_promoted: [Option<String>; 3],

    /// `RailedTransportContain::Slots`, when that exact contain module is
    /// present.  A railed dock with no contain module never gains synthetic
    /// transport capacity.
    #[serde(default)]
    pub railed_transport_slots: Option<usize>,
    /// C++ `RailedTransportAIUpdateModuleData::m_pathPrefixName`.
    /// Empty unless that exact AI module authored `PathPrefixName`.
    #[serde(default)]
    pub railed_path_prefix_name: String,

    /// Exact source containment behavior and capacity, parsed from the Object
    /// INI module rather than inferred from VEHICLE, dimensions, or a name.
    #[serde(default)]
    pub contain_module: ContainModuleMetadata,
    /// Effective authored or inherited `StealthUpdateModuleData`, selected
    /// by the receiving ThingTemplate's ordered module admission.
    #[serde(default)]
    pub stealth_update: Option<crate::game_logic::object::StealthUpdateData>,
    /// FX-list and EVA identities authored by the effective StealthUpdate.
    #[serde(default)]
    pub stealth_disguise_fx: Option<String>,
    #[serde(default)]
    pub stealth_disguise_reveal_fx: Option<String>,
    #[serde(default)]
    pub stealth_enemy_detection_eva: Option<String>,
    #[serde(default)]
    pub stealth_own_detection_eva: Option<String>,
    /// Exact `ParkingPlaceBehavior` data.  This remains absent when the
    /// source object has no such behavior, even if its KindOf is
    /// `FSAirfield`; physical aircraft landing then fails closed.
    #[serde(default)]
    pub parking_place: Option<ParkingPlaceMetadata>,
    /// Exact `FlightDeckBehavior` data.  Absent unless the source object
    /// declares that Behavior; a carrier KindOf never fabricates a deck.
    #[serde(default)]
    pub flight_deck: Option<FlightDeckMetadata>,
    /// Exact `DeployStyleAIUpdate` behavior.  It remains absent unless the
    /// source object actually declares that Behavior; a vehicle name or
    /// `CAN_ATTACK` KindOf never creates deploy authority.
    #[serde(default)]
    pub deploy_style_metadata: Option<DeployStyleMetadata>,
    #[serde(default)]
    pub(crate) slaved_update_metadata:
        Option<crate::game_logic::host_slave_drones::SlavedUpdateMetadata>,
    /// Exact `QueueProductionExitUpdate` or `DefaultProductionExitUpdate`
    /// module.  Missing data never grants a named producer a synthetic Queue
    /// delay, authored exit point, or batch-release policy.
    #[serde(default)]
    pub production_exit_metadata: Option<ProductionExitMetadata>,
    /// Exact authored StructureToppleUpdate interface. A Structure KindOf or
    /// building name never synthesizes this death animation module.
    #[serde(default)]
    pub authored_structure_topple: bool,
    /// Effective immutable module data belongs to the receiving definition
    /// catalog. It is reconstructed from Object INI, never appended to the
    /// historical positional raw Thing/ThingTemplate serde record.
    /// An authored parse error remains an explicit admission rejection.
    #[serde(skip)]
    pub(crate) structure_topple_definition: Option<
        Result<
            std::sync::Arc<
                crate::game_logic::host_structure_topple::definition::StructureToppleDefinition,
            >,
            String,
        >,
    >,
    /// Exact authored WaveGuideUpdate audio; absent modules have no audio authority.
    #[serde(default)]
    pub wave_guide_audio: Option<crate::game_logic::host_wave_guide::WaveGuideAudioMetadata>,
    /// Exact authored StructureCollapseUpdate interface, independent of name.
    #[serde(default)]
    pub authored_structure_collapse: bool,
    /// Exact `VeterancyCrateCollide IsPilot` data.  This remains absent for a
    /// pilot-named template unless its Object INI authors and parses the
    /// corresponding behavior module.
    #[serde(default)]
    pub veterancy_crate_collide: Option<VeterancyCrateCollideMetadata>,
    #[serde(default)]
    pub(crate) pilot_find_vehicle: Option<PilotFindVehicleMetadata>,
    /// Exact `EjectPilotDie` module data.  Presence records the C++ die
    /// interface for Hijacker behavior; active death spawning separately
    /// rejects unrepresentable filters or OCLs.
    #[serde(default)]
    pub eject_pilot_die: Option<EjectPilotDieMetadata>,
    /// Exact HijackerUpdate::ParachuteName; absence never selects a template fallback.
    #[serde(default)]
    pub hijacker_parachute_name: Option<String>,
    /// Exact `RebuildHoleExposeDie` module data. Presence, not a GLA/name
    /// heuristic, is the C++ hole-expose authority.
    #[serde(default)]
    pub rebuild_hole_expose: Option<RebuildHoleExposeDieMetadata>,
    /// Exact `HackInternetAIUpdate` module data.  This remains absent when a
    /// source unit is merely named like a hacker; active command and income
    /// authority require this typed behavior.
    #[serde(default)]
    pub hack_internet_ai_update: Option<HackInternetAIUpdateMetadata>,
    /// Exact paired `SpecialAbility` + `SpecialAbilityUpdate` data for the
    /// Hacker Disable Building channel.  No generic Hacker/template-name
    /// fallback may populate this capability.
    #[serde(default)]
    pub hacker_disable_building: Option<HackerDisableBuildingMetadata>,
    /// Authored `SpecialAbilityUpdate` rows for timed/remote C4 / TNT plants.
    #[serde(default)]
    pub charge_plant_abilities: Vec<ChargePlantAbilityMetadata>,

    /// Source-ordered SpecialPowerModule interfaces.  This is generic module
    /// identity, not a replacement for the HDB paired-channel metadata above.
    #[serde(default)]
    pub special_power_modules: Vec<SpecialPowerModuleMetadata>,
    /// Authored `CashHackSpecialPower` `MoneyAmount` and INI-ordered
    /// `UpgradeMoneyAmount` table (`CashHackSpecialPower.cpp:20-102`).
    #[serde(default)]
    pub cash_hack_module: Option<CashHackModuleMetadata>,
    /// Authored `DefectorSpecialPower`'s `SpecialPowerTemplate::DetectionTime`
    /// in logic frames (`DefectorSpecialPower.cpp:104-108`).
    #[serde(default)]
    pub defector_detection_frames: Option<u32>,
    /// Effective C++ Object INI `EnergyProduction` for receiving content,
    /// including the inherited or built-in default. Detached templates may
    /// leave this unset for the older building compatibility path.
    #[serde(default)]
    pub energy_production: Option<i32>,
    /// C++ Object INI `MaxSimultaneousLinkKey`; kept independently because a
    /// link-key object need not expose a player SpecialPowerModule.
    #[serde(default)]
    pub max_simultaneous_link_key: Option<String>,
    /// C++ Object INI `MaxSimultaneousOfType` numeric cap. `0` is unlimited
    /// unless `DeterminedBySuperweaponRestriction` overrides via GameLogic.
    #[serde(default)]
    pub max_simultaneous_of_type: u16,
    /// Exact `MaxSimultaneousOfType=DeterminedBySuperweaponRestriction`
    /// policy associated with this object template.
    #[serde(default)]
    pub max_simultaneous_determined_by_superweapon_restriction: bool,
    /// C++ Object INI `EnergyBonus`.  `None` is its constructor default of
    /// zero; a valid OverchargeBehavior therefore remains player-toggleable
    /// with no power delta.  The parser rejects a malformed *present* field
    /// before exposing the behavior as authority.
    #[serde(default)]
    pub energy_bonus: Option<i32>,
    /// Exact `OverchargeBehavior` data.  A missing or malformed behavior
    /// never receives a player-facing toggle merely because it is a China
    /// plant or has a PowerPlant KindOf.
    #[serde(default)]
    pub overcharge_behavior: Option<OverchargeBehaviorMetadata>,
    /// Exact `PowerPlantUpdate` data for visual rod state.  Its absence does
    /// not prevent an otherwise valid OverchargeBehavior from adding power.
    #[serde(default)]
    pub power_plant_update: Option<PowerPlantUpdateMetadata>,
    /// C++ Object INI `TransportSlotCount`: how much capacity this source
    /// consumes when boarding a normal transport.  `None` is intentionally
    /// unproven and fails closed in a player Enter command.
    #[serde(default)]
    pub transport_slot_count: Option<usize>,
    /// C++ `KINDOF_CAPTURABLE`, retained outside the packed KindOf bank so
    /// capture authorization is data-driven rather than inferred from a
    /// faction/building name.
    #[serde(default)]
    pub capturable: bool,
    /// C++ `KINDOF_IMMUNE_TO_CAPTURE`, likewise independent of targetability
    /// and ordinary structure classification.
    #[serde(default)]
    pub immune_to_capture: bool,
    /// Exact `GarrisonContain` module capacity.  `None` means this target is
    /// not garrisonable for the C++ capture legality check; `Some(0)` remains
    /// distinct and intentionally fail-closed.
    #[serde(default)]
    pub garrison_contain_max: Option<usize>,
    /// Exact `SpecialAbility` capture module on this source, if any.
    #[serde(default)]
    pub capture_power: CapturePowerKind,
    /// `SpecialAbility::StartsPaused` for the authored capture power.
    #[serde(default)]
    pub capture_starts_paused: bool,
    /// `UnpauseSpecialPowerUpgrade::TriggeredBy` for that same capture power.
    #[serde(default)]
    pub capture_upgrade_trigger: Option<String>,
    /// The template authors `WorkerAIUpdate` as its supply AI module (its
    /// `UpgradedSupplyBoost` is paid while the player has Worker Shoes).
    #[serde(default)]
    pub worker_ai_update: bool,
    /// UpgradeMux trigger rules of every authored `StealthUpgrade` module
    /// (StealthUpgrade.cpp sets CAN_STEALTH when one is satisfied).
    #[serde(default)]
    pub stealth_upgrades: Vec<UpgradeMuxTriggers>,
    /// The authored `HordeUpdate` module, if any (C++ `getHordeUpdateInterface`).
    #[serde(default)]
    pub horde_update: Option<HordeUpdateRules>,
    /// Every authored `ModelConditionUpgrade`, in declaration order.
    #[serde(default)]
    pub model_condition_upgrades: Vec<ModelConditionUpgradeRule>,
    /// Every authored `SubObjectsUpgrade`, in declaration order.
    #[serde(default)]
    pub sub_objects_upgrades: Vec<SubObjectsUpgradeRule>,
    /// `SpecialAbilityUpdate::StartAbilityRange`.  The authority state uses
    /// this rather than a hero/template-name range fallback.
    #[serde(default)]
    pub capture_start_ability_range: Option<f32>,
    /// `SpecialAbilityUpdate::UnpackTime` (milliseconds).  Capture cannot
    /// begin preparation until this authored animation phase has elapsed.
    #[serde(default)]
    pub capture_unpack_time_ms: Option<u32>,
    /// `SpecialAbilityUpdate::PreparationTime` (milliseconds).  This is the
    /// live channel duration after unpacking, not a click-time delay.
    #[serde(default)]
    pub capture_preparation_time_ms: Option<u32>,
    /// Authored SpecialAbilityUpdate::DoCaptureFX.
    #[serde(default)]
    pub capture_do_fx: bool,
    /// `SpecialAbilityUpdate::PackTime` (milliseconds).  C++ keeps the
    /// ability active through this post-trigger phase before returning idle.
    #[serde(default)]
    pub capture_pack_time_ms: Option<u32>,
    /// `SpecialAbilityUpdate::PackUnpackVariationFactor` for the capture pair.
    #[serde(default)]
    pub capture_pack_unpack_variation_factor: f32,
    /// `SpecialAbilityUpdate::UnpackSound` for the capture module.
    #[serde(default)]
    pub capture_unpack_sound: Option<String>,
    /// `SpecialAbilityUpdate::PackSound` for the capture module.
    #[serde(default)]
    pub capture_pack_sound: Option<String>,
    /// `SpecialAbilityUpdate::TriggerSound` for the capture module.
    #[serde(default)]
    pub capture_trigger_sound: Option<String>,
    /// `SpecialAbilityUpdate::TriggerSound` for leftover steal/disable modules.
    #[serde(default)]
    pub leftover_sa_trigger_sound: Option<String>,

    pub special_power_cooldown: f32,
    /// C++ parity: XP awarded to the killer when this object is destroyed.
    /// Rookie/Regular token; prefer `experience_values` when authored.
    pub experience_value: f32,
    /// C++ `ExperienceValue` 4-int list [Regular, Veteran, Elite, Heroic].
    #[serde(default)]
    pub experience_values: [f32; 4],
    /// C++ `SkillPointValue` 4-int list. `-999` (`USE_EXP_VALUE_FOR_SKILL_VALUE`)
    /// falls back to `ExperienceValue` for that level.
    #[serde(default = "default_template_skill_point_values")]
    pub skill_point_values: [i32; 4],
    /// C++ `ExperienceRequired` mapped to [Veteran, Elite, Heroic] thresholds.
    /// Defaults to [60, 150, 300] for unparsed templates.
    pub veterancy_xp_thresholds: [f32; 3],
    /// C++ ThingTemplate `IsTrainable` (default FALSE).
    #[serde(default)]
    pub is_trainable: bool,
    /// C++ ThingTemplate `EnterGuard` (default FALSE). Guard boards instead of shooting.
    #[serde(default)]
    pub enter_guard: bool,
    /// C++ ThingTemplate `HijackGuard` (default FALSE). Guard hijacks enemy vehicles.
    #[serde(default)]
    pub hijack_guard: bool,
    /// Authored `VeterancyGainCreate` modules (StartingLevel / ScienceRequired).
    #[serde(default)]
    pub veterancy_gain_creates: Vec<VeterancyGainCreateMetadata>,
    /// None is a synthesized seed adapter; Some(empty) is authored absence.
    #[serde(default)]
    pub radar_upgrade_rules: Option<Vec<crate::game_logic::host_radar::RadarUpgradeRules>>,
    /// Authored RadarUpdate duration in logic frames (C++ parseDurationReal).
    #[serde(default)]
    pub radar_extend_frames: Option<u32>,
    /// None denotes synthesized content; Some(empty) is authored absence.
    #[serde(default)]
    pub authored_instant_death:
        Option<Vec<crate::game_logic::host_instant_death::HostInstantDeathIni>>,
    /// Admitted SlowDeath modules; Some(empty) suppresses synthesized peels.
    #[serde(default)]
    pub authored_slow_death: Option<Vec<generals_sim::object::slow_death::HostSlowDeathIni>>,
    /// Authored `GrantUpgradeCreate` modules (UpgradeToGrant / ExemptStatus).
    #[serde(default)]
    pub grant_upgrade_creates: Vec<GrantUpgradeCreateMetadata>,
    /// Authored `LockWeaponCreate` slot (PRIMARY=0, SECONDARY=1, TERTIARY=2).
    #[serde(default)]
    pub lock_weapon_slot: Option<u8>,
    /// Authored `PreorderCreate` module presence (not a template-name heuristic).
    #[serde(default)]
    pub has_preorder_create: bool,
    /// Authored `SpecialPowerCreate` module presence.
    #[serde(default)]
    pub has_special_power_create: bool,
    /// Authored `SupplyCenterCreate` module presence.
    #[serde(default)]
    pub has_supply_center_create: bool,
    /// Authored `SupplyWarehouseCreate` module presence.
    #[serde(default)]
    pub has_supply_warehouse_create: bool,
    /// Host primary weapon stats when the template defines combat capability.
    /// Prefer this over ad-hoc `Weapon::default()` injection at create time.
    pub primary_weapon: Option<Weapon>,
    /// Weapon.ini / Object INI primary weapon template name (resolved via WeaponStore).
    pub primary_weapon_name: Option<String>,
    /// An authored no-flag `WeaponSet` explicitly contained `PRIMARY None`.
    /// This is distinct from a template with no retained WeaponSet at all:
    /// the latter may use legacy host fallback while the former must remain
    /// unarmed until a supported conditional set is selected.
    #[serde(default)]
    pub primary_weapon_explicitly_none: bool,
    /// Exact `WeaponSet Conditions = MINE_CLEARING_DETAIL` PRIMARY instance.
    /// It is separate from the ordinary primary so toggling the C++ detail bit
    /// cannot overwrite cooldown/ammo state of a normal combat weapon.
    #[serde(default)]
    pub mine_clearing_primary_weapon: Option<Weapon>,
    /// Source Weapon.ini name for the bounded mine-clearing conditional slot.
    #[serde(default)]
    pub mine_clearing_primary_weapon_name: Option<String>,
    /// Host secondary weapon stats (Weapon = SECONDARY Name). Optional; no kind fallback.
    pub secondary_weapon: Option<Weapon>,
    /// Weapon.ini / Object INI secondary weapon template name (resolved via WeaponStore).
    pub secondary_weapon_name: Option<String>,
    /// Host tertiary weapon stats (`Weapon = TERTIARY Name`).
    ///
    /// Kept separate from SECONDARY because C++ WeaponSet has three concrete
    /// slots. In particular, Comanche rocket pods must not replace its
    /// anti-tank SECONDARY weapon.
    #[serde(default)]
    pub tertiary_weapon: Option<Weapon>,
    /// Weapon.ini / Object INI tertiary weapon template name (resolved via WeaponStore).
    #[serde(default)]
    pub tertiary_weapon_name: Option<String>,
    /// C++ `WeaponTemplateSet::m_preferredAgainst` per slot (0=PRIMARY).
    /// Empty means the live chooser falls back to residual damage heuristics.
    #[serde(default)]
    pub preferred_against: [Vec<KindOf>; 3],
    /// C++ `WeaponTemplateSet::m_isReloadTimeShared`.
    #[serde(default)]
    pub share_weapon_reload_time: bool,
    /// C++ `WeaponTemplateSet::m_autoChooseMask` per slot. Default all-sources.
    #[serde(default = "default_auto_choose_masks")]
    pub auto_choose_masks: [u32; 3],
    /// C++ `WeaponTemplateSet::m_isWeaponLockSharedAcrossSets`.
    #[serde(default)]
    pub weapon_lock_shared_across_sets: bool,
    /// C++ `WeaponSet` `AutoChooseSources = PRIMARY NONE`.
    ///
    /// The authored PRIMARY still resolves from Weapon.ini when present, but
    /// Object construction must not invent a kind-based `Weapon::default`
    /// after a store miss (Strategy Center artillery starts turret-disabled).
    #[serde(default)]
    pub primary_auto_choose_none: bool,
    /// Source-ordered `FireWeaponWhenDamagedBehavior` module data.  This is
    /// retained separately from ordinary WeaponSet slots because C++ creates
    /// up to eight independent PRIMARY `Weapon` instances per module.  Main
    /// does not activate the records until Object snapshot persistence can
    /// carry each mutable Weapon state in C++ Xfer order.
    #[serde(default)]
    pub fire_weapon_when_damaged_behaviors:
        Vec<crate::game_logic::host_temporary_weapon_behavior::FireWeaponWhenDamagedMetadata>,
    /// Source-ordered `FireWeaponWhenDeadBehavior` module data.  C++ creates
    /// a fresh ephemeral PRIMARY Weapon for each qualifying death, so these
    /// records retain source gates/references only and add no object snapshot
    /// state by themselves.
    #[serde(default)]
    pub fire_weapon_when_dead_behaviors:
        Vec<crate::game_logic::host_temporary_weapon_behavior::FireWeaponWhenDeadMetadata>,
    /// Locomotor.ini SET_NORMAL template name (resolved via Common LocomotorStore).
    /// Primary member only; the full SET_* row lives in `locomotor_set_names`.
    pub locomotor_name: Option<String>,
    /// Authored SET_NORMAL (or current SET_*) members in declaration order.
    /// C++ `chooseGoodLocomotorFromCurrentSet` picks one by cell surface.
    #[serde(default)]
    pub locomotor_set_names: Vec<String>,
    /// None identifies legacy/catalog-less templates; Some retains authored rows,
    /// including an explicitly empty set, without consulting an ambient catalog.
    #[serde(default)]
    pub authored_locomotor_sets:
        Option<Vec<crate::game_logic::host_upgrade_module_residuals::AuthoredLocomotorSet>>,
    /// C++ CreateCrateDieModuleData::m_crateNameList residual (CrateData names).
    #[serde(default)]
    pub create_crate_data: Vec<String>,
    /// C++ `ThingTemplate::m_armorTemplateSets` from Object INI `ArmorSet`.
    #[serde(default)]
    pub armor_sets: Vec<HostArmorSet>,
    /// Receiving immutable Armor.ini definitions, rebound after historical Xfer.
    #[serde(skip)]
    pub(crate) armor_definitions:
        Option<std::sync::Arc<generals_sim::armor::ArmorDefinitions>>,
    /// C++ `ActiveBodyModuleData::m_subdualDamageCap`. Default 0 = immune.
    #[serde(default)]
    pub subdual_damage_cap: f32,
    /// C++ `SubdualDamageHealRate` converted to logic frames.
    #[serde(default)]
    pub subdual_heal_rate_frames: u32,
    /// C++ `SubdualDamageHealAmount`.
    #[serde(default)]
    pub subdual_heal_amount: f32,
    /// C++ PhysicsBehaviorModuleData::m_mass from Object INI `Mass`.
    #[serde(default = "default_template_physics_mass")]
    pub physics_mass: f32,
    /// C++ PhysicsBehaviorModuleData::m_shockResistance from `ShockResistance`.
    #[serde(default)]
    pub shock_resistance: f32,
    /// C++ PhysicsBehaviorModuleData::m_shockMaxYaw (PhysicsUpdate.cpp:149).
    #[serde(default = "default_template_shock_max_yaw")]
    pub shock_max_yaw: f32,
    /// C++ PhysicsBehaviorModuleData::m_shockMaxPitch (PhysicsUpdate.cpp:150).
    #[serde(default = "default_template_shock_max_pitch")]
    pub shock_max_pitch: f32,
    /// C++ PhysicsBehaviorModuleData::m_shockMaxRoll (PhysicsUpdate.cpp:151).
    #[serde(default = "default_template_shock_max_roll")]
    pub shock_max_roll: f32,
    /// C++ PhysicsBehaviorModuleData::m_pitchRollYawFactor (default 2.0).
    #[serde(default = "default_template_pitch_roll_yaw_factor")]
    pub pitch_roll_yaw_factor: f32,
    /// C++ PhysicsBehaviorModuleData friction (per-frame after parseFrictionPerSec).
    #[serde(default = "default_template_forward_friction")]
    pub forward_friction: f32,
    #[serde(default = "default_template_lateral_friction")]
    pub lateral_friction: f32,
    #[serde(default = "default_template_z_friction")]
    pub z_friction: f32,
    #[serde(default)]
    pub aerodynamic_friction: f32,
    /// C++ PhysicsBehaviorModuleData::m_centerOfMassOffset.
    #[serde(default)]
    pub center_of_mass_offset: f32,
    /// C++ PhysicsBehaviorModuleData::m_allowBouncing.
    #[serde(default)]
    pub allow_bouncing: bool,
    /// C++ PhysicsBehaviorModuleData::m_allowCollideForce (default true).
    #[serde(default = "default_template_allow_collide_force")]
    pub allow_collide_force: bool,
    /// C++ PhysicsBehaviorModuleData::m_killWhenRestingOnGround.
    #[serde(default)]
    pub kill_when_resting_on_ground: bool,
    /// Authored height used to resolve the receiving Physics module definition.
    #[serde(skip, default = "default_template_min_fall_height")]
    pub min_fall_height_for_damage: Option<f32>,
    /// C++ m_minFallSpeedForDamage after parseHeightToSpeed.
    #[serde(default = "default_template_min_fall_speed")]
    pub min_fall_speed_for_damage: f32,
    /// C++ PhysicsBehaviorModuleData::m_fallHeightDamageFactor (default 1).
    #[serde(default = "default_template_fall_height_damage_factor")]
    pub fall_height_damage_factor: f32,
    /// C++ `ThingTemplate::m_crusherLevel` from Object INI `CrusherLevel`.
    /// Default 0 = cannot crush anything (ThingTemplate.cpp:1023).
    #[serde(default)]
    pub crusher_level: u8,
    /// C++ `ThingTemplate::m_crushableLevel` from Object INI `CrushableLevel`.
    /// Default 255 = cannot be crushed (ThingTemplate.cpp:1024).
    #[serde(default = "default_template_crushable_level")]
    pub crushable_level: u8,
    /// C++ `ThingTemplate::m_fenceWidth` from Object INI `FenceWidth`.
    #[serde(default)]
    pub fence_width: f32,
    /// C++ `ThingTemplate::m_fenceXOffset` from Object INI `FenceXOffset`.
    #[serde(default)]
    pub fence_x_offset: f32,
    /// C++ `ThingTemplate::m_shadowSizeX` (Object INI `ShadowSizeX`).
    #[serde(default)]
    pub shadow_size_x: f32,
    /// C++ `ThingTemplate::m_shadowSizeY` (Object INI `ShadowSizeY`).
    #[serde(default)]
    pub shadow_size_y: f32,
    /// C++ `ThingTemplate::m_shadowType` (Object INI `Shadow` bitstring).
    #[serde(default)]
    pub shadow_type: u32,
    /// C++ `ThingTemplate::m_shadowOffsetX` (Object INI `ShadowOffsetX`).
    #[serde(default)]
    pub shadow_offset_x: f32,
    /// C++ `ThingTemplate::m_shadowOffsetY` (Object INI `ShadowOffsetY`).
    #[serde(default)]
    pub shadow_offset_y: f32,
    /// C++ `ThingTemplate::m_shadowTextureName` (Object INI `ShadowTexture`).
    #[serde(default)]
    pub shadow_texture: Option<String>,

    /// C++ `ThingTemplate::m_radarPriority` (Object INI `RadarPriority`).
    /// 0=INVALID, 1=NOT_ON_RADAR, 2=STRUCTURE, 3=UNIT, 4=LOCAL_UNIT_ONLY.
    #[serde(default)]
    pub radar_priority: u8,
    /// C++ `TTAUDIO_soundMoveStart`.
    #[serde(default)]
    pub sound_move_start: Option<String>,
    /// C++ `TTAUDIO_soundMoveStartDamaged`.
    #[serde(default)]
    pub sound_move_start_damaged: Option<String>,
    /// C++ `TTAUDIO_soundMoveLoop`.
    #[serde(default)]
    pub sound_move_loop: Option<String>,
    /// C++ `TTAUDIO_soundMoveLoopDamaged`.
    #[serde(default)]
    pub sound_move_loop_damaged: Option<String>,
    /// C++ `TTAUDIO_soundAmbient`.
    #[serde(default)]
    pub sound_ambient: Option<String>,
    /// C++ `TTAUDIO_soundAmbientDamaged`.
    #[serde(default)]
    pub sound_ambient_damaged: Option<String>,
    /// C++ `TTAUDIO_soundAmbientReallyDamaged`.
    #[serde(default)]
    pub sound_ambient_really_damaged: Option<String>,
    /// C++ `TTAUDIO_soundAmbientRubble`.
    #[serde(default)]
    pub sound_ambient_rubble: Option<String>,
    /// C++ `ThingTemplate::m_upgradeCameoUpgradeNames` (`UpgradeCameo1..5`).
    #[serde(default)]
    pub upgrade_cameo_names: std::sync::Arc<[String; 5]>,

    /// C++ `ThingTemplate::m_geometryInfo` from Object INI Geometry*.
    #[serde(default)]
    pub geometry_info: HostGeometryInfo,
    /// C++ `ThingTemplate::m_structureRubbleHeight` (unsigned byte; 0 = GameData default).
    #[serde(default)]
    pub structure_rubble_height: u8,
    /// C++ `AIUpdateModuleData::m_autoAcquireEnemiesWhenIdle` from Object INI.
    #[serde(default)]
    pub auto_acquire_enemies_when_idle: u32,
    /// Exact authored module-interface metadata. `None` means unproven
    /// (hand-built rules or an unknown class), not absence. This belongs to
    /// the template; Object snapshots retain only the template identity.
    #[serde(default)]
    authored_ai_update_interface: Option<bool>,
    /// C++ `AIUpdateModuleData::m_forbidPlayerCommands` (Spectre gunship).
    #[serde(default)]
    pub forbid_player_commands: bool,
    /// C++ `AIUpdateModuleData::m_moodAttackCheckRate`, already converted to logic frames.
    #[serde(skip, default = "crate::game_logic::object::default_mood_attack_check_rate")]
    pub mood_attack_check_rate: u32,
    /// Leftover `ThingTemplate::m_prereqInfo` from Object INI `Prerequisites`.
    /// Template data, not instance state — re-parsed from leftover factory / INI.
    #[serde(skip)]
    pub production_prerequisites: Vec<game_engine::common::rts::ProductionPrerequisite>,
    /// Names admitted with the prerequisite definitions, never resolved from
    /// another match's factory or science store during a gameplay query.
    #[serde(skip)]
    pub(crate) prerequisite_definitions: super::build_prerequisites::PrerequisiteDefinitions,
    /// CPP isEquivalentTo: reskins and authored build variations.
    #[serde(default)]
    pub(crate) reskinned_from: Option<String>,
    #[serde(default)]
    pub(crate) build_variations: Vec<String>,
}

impl ThingTemplate {
    pub(crate) fn install_receiving_client_plan(
        &mut self,
        plan: std::sync::Arc<game_engine::common::thing::thing_template::AdmittedReceivingTemplate>,
    ) {
        if self.receiving_client_template.as_ref().is_none_or(|current| {
            !Arc::ptr_eq(&current.definition, &plan)
        }) {
            self.receiving_client_template = Some(ReceivingClientTemplate::new(plan));
        }
    }

    pub(crate) fn is_optimized_map_tree(&self) -> bool {
        use game_engine::common::system::kind_of::KindOfMask;

        self.receiving_client_template.as_ref().is_some_and(|typed| {
            typed
                .definition
                .template()
                .is_kind_of_mask(KindOfMask::OPTIMIZED_TREE.bits())
        })
    }

    pub(crate) fn is_authored_cash_generator(&self) -> bool {
        use game_engine::common::system::kind_of::KindOfMask;

        self.receiving_client_template.as_ref().is_some_and(|typed| {
            typed.definition.template().is_kind_of_mask(KindOfMask::CASH_GENERATOR.bits())
        })
    }

    pub(crate) fn is_map_shrubbery(&self) -> bool {
        self.is_kind_of(crate::game_logic::KindOf::Shrubbery)
    }

    pub(crate) fn placement_preview_facts(&self) -> Option<(f32, (f32, f32, bool))> {
        self.receiving_client_template
            .as_ref()
            .map(ReceivingClientTemplate::placement_preview_facts)
    }

    /// C++ `ThingTemplate::getPlacementViewAngle` from the admitted definition.
    pub(crate) fn placement_view_angle(&self) -> Option<f32> {
        self.receiving_client_template
            .as_ref()
            .map(|typed| typed.definition.template().get_placement_view_angle())
    }

    pub(crate) fn factory_exit_widths(&self) -> Option<(f32, f32)> {
        self.receiving_client_template
            .as_ref()
            .map(ReceivingClientTemplate::factory_exit_widths)
    }

    /// StickyBombUpdate authored OffsetZ, projected once at admission.
    pub(crate) fn sticky_bomb_offset_z(&self) -> Option<f32> {
        self.receiving_client_template
            .as_ref()
            .and_then(|template| template.sticky_bomb_offset_z)
    }

    pub(crate) fn particle_uplink_settings(
        &self,
    ) -> Option<generals_sim::special_power_strikes::ParticleUplinkSettings> {
        self.receiving_client_template
            .as_ref()
            .and_then(ReceivingClientTemplate::particle_uplink_settings)
    }

    /// Whether QueueProductionExitUpdate runs before SpawnBehavior in the
    /// admitted behavior module list. Templates without a SpawnBehavior run
    /// their Queue update before production.
    pub(crate) fn queue_exit_precedes_spawn_behavior(&self) -> bool {
        if let Some(receiving) = self.receiving_client_template.as_ref() {
            for module in receiving.behavior_modules().iter() {
                let name = module.name.as_str();
                if name.eq_ignore_ascii_case("QueueProductionExitUpdate") {
                    return true;
                }
                if name.eq_ignore_ascii_case("SpawnBehavior") {
                    return false;
                }
            }
        }
        if let Some(definition) = self.receiving_object_definition.as_deref() {
            for module in &definition.behavior_modules {
                let name = module.class_name.as_str();
                if name.eq_ignore_ascii_case("QueueProductionExitUpdate") {
                    return true;
                }
                if name.eq_ignore_ascii_case("SpawnBehavior") {
                    return false;
                }
            }
        }
        true
    }

    /// C++ Object::getObjectExitInterface checks behavior modules in authored
    /// order before falling back to the OpenContain interface.
    pub(crate) fn rally_point_exit_owner(&self) -> RallyPointExitOwner {
        if let Some(definition) = self.receiving_object_definition.as_deref() {
            for module in &definition.behavior_modules {
                let class = module.class_name.as_str();
                if [
                    "QueueProductionExitUpdate",
                    "DefaultProductionExitUpdate",
                    "SupplyCenterProductionExitUpdate",
                ]
                .iter()
                .any(|name| class.eq_ignore_ascii_case(name))
                {
                    return RallyPointExitOwner::Production;
                }
                if class.eq_ignore_ascii_case("ParkingPlaceBehavior") {
                    return RallyPointExitOwner::Parking;
                }
                if ["SpawnPointProductionExitUpdate", "FlightDeckBehavior"]
                    .iter()
                    .any(|name| class.eq_ignore_ascii_case(name))
                {
                    return RallyPointExitOwner::OtherBehavior;
                }
            }
        } else if self.production_exit_metadata.is_some() {
            // Programmatic templates have no authored declaration list.
            return RallyPointExitOwner::Production;
        }

        if self.contain_module.kind != ContainModuleKind::None {
            RallyPointExitOwner::OpenContain
        } else {
            RallyPointExitOwner::None
        }
    }

    /// Whether the exact admitted source marks this template as a bridge.
    pub(crate) fn receiving_bridge(&self) -> Option<bool> {
        if let Some(typed) = &self.receiving_client_template {
            return Some(typed.is_bridge());
        }
        self.receiving_object_definition.as_ref().map(|definition| {
            definition
                .attributes
                .iter()
                .find_map(|(key, value)| key.eq_ignore_ascii_case("IsBridge").then_some(value))
                .is_some_and(|value| {
                    matches!(
                        value.trim().to_ascii_lowercase().as_str(),
                        "yes" | "true" | "1"
                    )
                })
        })
    }

    pub(crate) fn authored_ai_update_interface(&self) -> Option<bool> {
        self.authored_ai_update_interface
    }

    pub(crate) fn set_authored_ai_update_interface(&mut self, presence: Option<bool>) {
        self.authored_ai_update_interface = presence;
    }

    /// Fast inline string equality avoiding dynamic `DYLD-STUB$$memcmp` calls
    /// on short ASCII template names.
    #[inline]
    pub(crate) fn matches_name(&self, name: &str) -> bool {
        let a = self.name.as_bytes();
        let b = name.as_bytes();
        let len = a.len();
        if len != b.len() {
            return false;
        }
        if len >= 8 {
            let mut i = 0;
            let end = len - 8;
            while i < end {
                if a[i..i + 8] != b[i..i + 8] {
                    return false;
                }
                i += 8;
            }
            a[end..len] == b[end..len]
        } else {
            a == b
        }
    }

    /// Reuse compatibility checks for this exact source name. Renamed aliases
    /// use the effective Object name.
    #[inline]
    pub(crate) fn legacy_traits_for_name(&self, name: &str) -> Option<&LegacyTemplateTraits> {
        let traits = self
            .legacy_traits
            .get_or_init(|| LegacyTemplateTraits::from_name(&self.name));
        let a = traits.source_name.as_bytes();
        let b = name.as_bytes();
        let len = a.len();
        if len != b.len() {
            return None;
        }
        if len >= 8 {
            let mut i = 0;
            let end = len - 8;
            while i < end {
                if a[i..i + 8] != b[i..i + 8] {
                    return None;
                }
                i += 8;
            }
            if a[end..len] != b[end..len] {
                return None;
            }
            Some(traits)
        } else {
            (a == b).then_some(traits)
        }
    }

    /// Shared physical classification of this template's body.
    pub(crate) fn physical_class(
        &self,
    ) -> (generals_sim::material::Material, generals_sim::material::SizeClass) {
        *self.physical_class.get_or_init(|| {
            use generals_sim::material::{Material, SizeClass};
            (Material::classify_body(&self.name), SizeClass::classify(&self.name))
        })
    }

    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            legacy_traits: std::sync::OnceLock::new(),
            physical_class: std::sync::OnceLock::new(),
            display_name: name.to_string(),
            kind_of: crate::game_logic::KindOfSet::new(),
            default_draw_without_fog_memory: false,
            has_particle_sys_bones: false,
            has_default_particle_sys_bones: false,
            has_origin_particle_sys_bones: false,
            has_missile_launcher_behavior: None,
            has_point_defense_laser: None,
            has_propaganda_tower_behavior: None,
            static_frame_mask: None,
            static_live_frame_mask: 0,
            is_bridge_span_name: None,
            is_mobile_name_fallback: None,
            max_health: 100.0,
            client_module_declarations: None,
            receiving_object_definition: None,
            turret_spawn_definition: None,
            receiving_client_template: None,
            power_plant_sabotage_rules: Default::default(),
            transition_damage_definition: None,
            body_kind: None,
            highlander_body: false,
            native_lifecycle_definitions: None,
            native_lifecycle_error: None,
            body_initial_health: None,
            body_definition_error: None,
            selected_weapon_sets: None,
            mine_weapon_set_names: None,
            mine_weapon_set_shared: false,
            armor: 0.0,
            sight_range: 0.0,
            shroud_clearing_range: default_template_shroud_clearing_range(),
            shroud_reveal_to_all_range: default_template_shroud_reveal_to_all_range(),
            reveal_to_all: false,
            always_visible: false,
            build_cost: Resources::default(),
            build_time: 1.0,
            buildable_status: 0,
            command_set_name: String::new(),
            refund_value: 0,
            threat_value: 0,
            model_name: None,
            authored_draw_modules: None,
            texture_name: None,
            asset_scale: default_asset_scale(),
            dock_kind: DockKind::None,
            dock_number_approach_positions: None,
            dock_temporary_stealth_frames: 0,
            dock_starting_boxes: None,
            repair_dock_frames_for_full_heal: None,
            dock_delete_when_empty: false,
            supply_truck_metadata: None,
            supplies_depleted_voice: String::new(),
            voice_defect: None,
            voice_fear: None,
            sound_promoted: [None, None, None],
            railed_transport_slots: None,
            railed_path_prefix_name: String::new(),

            contain_module: ContainModuleMetadata::default(),

            stealth_update: None,
            stealth_disguise_fx: None,
            stealth_disguise_reveal_fx: None,
            stealth_enemy_detection_eva: None,
            stealth_own_detection_eva: None,
            parking_place: None,
            flight_deck: None,
            deploy_style_metadata: None,
            slaved_update_metadata: None,
            production_exit_metadata: None,
            authored_structure_topple: false,
            structure_topple_definition: None,
            wave_guide_audio: None,
            authored_structure_collapse: false,
            veterancy_crate_collide: None,
            pilot_find_vehicle: None,
            eject_pilot_die: None,
            hijacker_parachute_name: None,
            rebuild_hole_expose: None,
            hack_internet_ai_update: None,
            hacker_disable_building: None,
            charge_plant_abilities: Vec::new(),
            special_power_modules: Vec::new(),
            cash_hack_module: None,
            defector_detection_frames: None,
            energy_production: None,
            max_simultaneous_link_key: None,
            max_simultaneous_determined_by_superweapon_restriction: false,
            max_simultaneous_of_type: 0,
            energy_bonus: None,
            overcharge_behavior: None,
            power_plant_update: None,
            transport_slot_count: None,
            capturable: false,
            immune_to_capture: false,
            garrison_contain_max: None,
            capture_power: CapturePowerKind::None,
            capture_starts_paused: false,
            capture_upgrade_trigger: None,
            stealth_upgrades: Vec::new(),
            horde_update: None,
            model_condition_upgrades: Vec::new(),
            sub_objects_upgrades: Vec::new(),
            worker_ai_update: false,
            capture_start_ability_range: None,
            capture_unpack_time_ms: None,
            capture_preparation_time_ms: None,
            capture_do_fx: false,
            capture_pack_time_ms: None,
            capture_pack_unpack_variation_factor: 0.0,
            capture_unpack_sound: None,
            capture_pack_sound: None,
            capture_trigger_sound: None,
            leftover_sa_trigger_sound: None,

            special_power_cooldown: 10.0,

            experience_value: 0.0,
            experience_values: [0.0; 4],
            skill_point_values:
                [crate::game_logic::host_rank_ui_residual::USE_EXP_VALUE_FOR_SKILL_VALUE_RESIDUAL;
                    4],
            veterancy_xp_thresholds: [60.0, 150.0, 300.0],
            is_trainable: false,
            enter_guard: false,
            hijack_guard: false,
            veterancy_gain_creates: Vec::new(),
            radar_upgrade_rules: None,
            radar_extend_frames: None,
            native_die_declarations: None,
            authored_instant_death: None,
            authored_slow_death: None,
            grant_upgrade_creates: Vec::new(),
            lock_weapon_slot: None,
            has_preorder_create: false,
            has_special_power_create: false,
            has_supply_center_create: false,
            has_supply_warehouse_create: false,
            primary_weapon: None,
            primary_weapon_name: None,
            primary_weapon_explicitly_none: false,
            mine_clearing_primary_weapon: None,
            mine_clearing_primary_weapon_name: None,
            secondary_weapon: None,
            secondary_weapon_name: None,
            tertiary_weapon: None,
            tertiary_weapon_name: None,
            preferred_against: [Vec::new(), Vec::new(), Vec::new()],
            share_weapon_reload_time: false,
            auto_choose_masks: default_auto_choose_masks(),
            weapon_lock_shared_across_sets: false,
            primary_auto_choose_none: false,
            fire_weapon_when_damaged_behaviors: Vec::new(),
            fire_weapon_when_dead_behaviors: Vec::new(),
            locomotor_name: None,
            locomotor_set_names: Vec::new(),
            authored_locomotor_sets: None,
            create_crate_data: Vec::new(),
            armor_sets: Vec::new(),
            armor_definitions: None,
            subdual_damage_cap: 0.0,
            subdual_heal_rate_frames: 0,
            subdual_heal_amount: 0.0,
            physics_mass: 1.0,
            shock_resistance: 0.0,
            shock_max_yaw: 0.05,
            shock_max_pitch: 0.025,
            shock_max_roll: 0.025,
            pitch_roll_yaw_factor: 2.0,
            forward_friction: 0.15,
            lateral_friction: 0.15,
            z_friction: 0.8,
            aerodynamic_friction: 0.0,
            center_of_mass_offset: 0.0,
            allow_bouncing: false,
            allow_collide_force: true,
            kill_when_resting_on_ground: false,
            min_fall_height_for_damage: Some(40.0),
            min_fall_speed_for_damage: default_template_min_fall_speed(),
            fall_height_damage_factor: 1.0,
            crusher_level: 0,
            crushable_level: 255,
            fence_width: 0.0,
            fence_x_offset: 0.0,
            shadow_size_x: 0.0,
            shadow_size_y: 0.0,
            shadow_type: 0,
            shadow_offset_x: 0.0,
            shadow_offset_y: 0.0,
            shadow_texture: None,

            radar_priority: 0,
            sound_move_start: None,
            sound_move_start_damaged: None,
            sound_move_loop: None,
            sound_move_loop_damaged: None,
            sound_ambient: None,
            sound_ambient_damaged: None,
            sound_ambient_really_damaged: None,
            sound_ambient_rubble: None,
            upgrade_cameo_names: Default::default(),

            geometry_info: HostGeometryInfo::default(),
            structure_rubble_height: 0,
            auto_acquire_enemies_when_idle: 0,
            authored_ai_update_interface: None,
            forbid_player_commands: false,
            mood_attack_check_rate: crate::game_logic::object::default_mood_attack_check_rate(),
            production_prerequisites: Vec::new(),
            prerequisite_definitions: Default::default(),
            reskinned_from: None,
            build_variations: Vec::new(),
        }
    }
    /// C++ `ThingTemplate::getExperienceValue(level)`. Uses the authored
    /// 4-int table when any token is non-zero; otherwise the single
    /// `experience_value` field (tests / unparsed templates).
    pub fn experience_value_for_level(&self, level: VeterancyLevel) -> f32 {
        let idx = match level {
            VeterancyLevel::Rookie => 0,
            VeterancyLevel::Veteran => 1,
            VeterancyLevel::Elite => 2,
            VeterancyLevel::Heroic => 3,
        };
        if self.experience_values.iter().any(|v| *v != 0.0) {
            self.experience_values[idx]
        } else {
            self.experience_value
        }
    }

    /// C++ `ThingTemplate::getSkillPointValue(level)`.
    pub fn skill_point_value_for_level(&self, level: VeterancyLevel) -> i32 {
        let idx = match level {
            VeterancyLevel::Rookie => 0,
            VeterancyLevel::Veteran => 1,
            VeterancyLevel::Elite => 2,
            VeterancyLevel::Heroic => 3,
        };
        let value = self.skill_point_values[idx];
        if value == crate::game_logic::host_rank_ui_residual::USE_EXP_VALUE_FOR_SKILL_VALUE_RESIDUAL
        {
            self.experience_value_for_level(level) as i32
        } else {
            value
        }
    }

    pub fn charge_plant_ability_for_timed(&self) -> Option<&ChargePlantAbilityMetadata> {
        self.charge_plant_abilities
            .iter()
            .find(|ability| ability.is_timed_charge_power())
    }

    pub fn charge_plant_ability_for_remote(&self) -> Option<&ChargePlantAbilityMetadata> {
        self.charge_plant_abilities
            .iter()
            .find(|ability| ability.is_remote_charge_power())
    }

    /// Preserve finite authored C++ Scale values, including zero and reflection.
    /// Nonfinite values retain the prior value instead of entering a WGPU transform.
    pub fn set_asset_scale(&mut self, scale: f32) -> &mut Self {
        if scale.is_finite() {
            self.asset_scale = scale;
        }
        self
    }

    /// Whether this template crossed the typed authority boundary for an
    /// Overcharge command.  The behavior alone is authoritative: C++ permits
    /// an authored module when ThingTemplate::EnergyBonus retains its default
    /// zero.  The parser rejects malformed present bonus fields before this
    /// can return true.
    #[inline]
    pub fn supports_overcharge(&self) -> bool {
        self.overcharge_behavior.is_some()
    }

    /// C++ `Object::getSpecialPowerModule`-style lookup by the host command
    /// adapter.  The stored module record remains keyed by exact loaded
    /// template name/id; the enum comparison merely routes an already parsed
    /// command to the first matching source module in declaration order.
    #[inline]
    pub fn special_power_module_for_command(
        &self,
        power: &crate::command_system::SpecialPowerType,
    ) -> Option<&SpecialPowerModuleMetadata> {
        self.special_power_modules
            .iter()
            .find(|module| module.command_power.as_ref() == Some(power))
    }

    /// Whether this exact Object INI template participates in the C++
    /// `DeterminedBySuperweaponRestriction` link-key quota.
    #[inline]
    pub fn has_superweapon_restriction_link_key(&self) -> bool {
        self.max_simultaneous_determined_by_superweapon_restriction
            && self
                .max_simultaneous_link_key
                .as_deref()
                .is_some_and(|key| !key.trim().is_empty())
    }

    /// C++ `ThingTemplate::getMaxSimultaneousOfType`.
    #[inline]
    pub fn get_max_simultaneous_of_type(&self, superweapon_restriction: u32) -> u32 {
        if self.max_simultaneous_determined_by_superweapon_restriction {
            superweapon_restriction
        } else {
            u32::from(self.max_simultaneous_of_type)
        }
    }

    /// C++ `countExisting` template match: `isEquivalentTo` (name) or shared
    /// `MaxSimultaneousLinkKey`.
    #[inline]
    pub fn counts_toward_max_simultaneous_of(&self, wanted: &ThingTemplate) -> bool {
        if self.is_equivalent_to(wanted) {
            return true;
        }
        match (
            wanted
                .max_simultaneous_link_key
                .as_deref()
                .map(str::trim)
                .filter(|key| !key.is_empty()),
            self.max_simultaneous_link_key
                .as_deref()
                .map(str::trim)
                .filter(|key| !key.is_empty()),
        ) {
            (Some(wanted_key), Some(candidate_key))
                if wanted_key.eq_ignore_ascii_case(candidate_key) =>
            {
                true
            }
            _ => false,
        }
    }

    /// Attach host primary weapon stats (damage/range/reload) to this template.
    /// C++ CreateCrateDie CrateData residual append.
    pub fn add_create_crate_data(&mut self, crate_data_name: &str) -> &mut Self {
        let n = crate_data_name.trim();
        if !n.is_empty() {
            self.create_crate_data.push(n.to_string());
        }
        self
    }

    pub fn set_primary_weapon(&mut self, weapon: Weapon) -> &mut Self {
        self.primary_weapon = Some(weapon);
        self.primary_weapon_explicitly_none = false;
        self
    }

    /// Record the Weapon.ini template name for store lookup at create time.
    pub fn set_primary_weapon_name(&mut self, name: &str) -> &mut Self {
        let n = name.trim();
        if !n.is_empty() && !n.eq_ignore_ascii_case("none") {
            self.primary_weapon_name = Some(n.to_string());
            self.primary_weapon_explicitly_none = false;
        }
        self
    }

    /// Preserve `WeaponSet Conditions = None` / `Weapon = PRIMARY None`.
    /// This must suppress generic kind/name fallback so a dozer or worker
    /// cannot gain an invented ordinary primary before its authored mine-clear
    /// detail set is selected.
    pub fn set_primary_weapon_none(&mut self) -> &mut Self {
        self.primary_weapon = None;
        self.primary_weapon_name = None;
        self.primary_weapon_explicitly_none = true;
        self
    }

    /// Attach exact host stats for a supported mine-clearing conditional
    /// primary. This has no relation to a generic `Worker`/`Dozer` identity.
    pub fn set_mine_clearing_primary_weapon(&mut self, weapon: Weapon) -> &mut Self {
        self.mine_clearing_primary_weapon = Some(weapon);
        self
    }

    /// Record the exact Weapon.ini name used by `MINE_CLEARING_DETAIL`.
    /// Empty/`None` rows remain absent and therefore fail closed at arm time.
    pub fn set_mine_clearing_primary_weapon_name(&mut self, name: &str) -> &mut Self {
        let name = name.trim();
        if !name.is_empty() && !name.eq_ignore_ascii_case("none") {
            self.mine_clearing_primary_weapon_name = Some(name.to_string());
        }
        self
    }

    /// Attach host secondary weapon stats (damage/range/reload) to this template.
    pub fn set_secondary_weapon(&mut self, weapon: Weapon) -> &mut Self {
        self.secondary_weapon = Some(weapon);
        self
    }

    /// Record the Weapon.ini secondary template name for store lookup at create time.
    /// Fail-closed: "None"/empty does not register a secondary slot.
    pub fn set_secondary_weapon_name(&mut self, name: &str) -> &mut Self {
        let n = name.trim();
        if !n.is_empty() && !n.eq_ignore_ascii_case("none") {
            self.secondary_weapon_name = Some(n.to_string());
        }
        self
    }

    /// Attach host tertiary weapon stats (damage/range/reload) to this template.
    pub fn set_tertiary_weapon(&mut self, weapon: Weapon) -> &mut Self {
        self.tertiary_weapon = Some(weapon);
        self
    }

    /// Record the Weapon.ini tertiary template name for store lookup at create time.
    /// Fail-closed: "None"/empty does not register a tertiary slot.
    pub fn set_tertiary_weapon_name(&mut self, name: &str) -> &mut Self {
        let n = name.trim();
        if !n.is_empty() && !n.eq_ignore_ascii_case("none") {
            self.tertiary_weapon_name = Some(n.to_string());
        }
        self
    }

    /// Record the Locomotor.ini SET_NORMAL template name for store lookup at create time.
    /// Fail-closed: empty/"None" does not register a locomotor bind.
    pub fn set_locomotor_name(&mut self, name: &str) -> &mut Self {
        let n = name.trim();
        if !n.is_empty() && !n.eq_ignore_ascii_case("none") {
            self.locomotor_name = Some(n.to_string());
        }
        self
    }

    /// Store every authored SET_* member so live march can surface-switch.
    pub fn set_locomotor_set_names(&mut self, names: &[String]) -> &mut Self {
        self.locomotor_set_names = names
            .iter()
            .map(|n| n.trim())
            .filter(|n| !n.is_empty() && !n.eq_ignore_ascii_case("none"))
            .map(|n| n.to_string())
            .collect();
        if self.locomotor_name.is_none() {
            if let Some(first) = self.locomotor_set_names.first() {
                self.locomotor_name = Some(first.clone());
            }
        }
        self
    }

    /// Resolve host Movement stats from the Locomotor catalog:
    /// 1) explicit locomotor_name → LocomotorStore (seed/INI)
    /// Fail-closed: no kind-based default — units without a name keep Movement::default().
    pub fn resolve_movement(
        &self,
        locomotors: &game_engine::common::ini::ini_locomotor::LocomotorStore,
    ) -> Option<super::locomotor_bootstrap::LocomotorMovementRates> {
        let name = self.locomotor_name.as_deref()?;
        super::locomotor_bootstrap::movement_from_store(locomotors, name)
    }

    /// Resolve the authored primary weapon for a newly created unit.
    pub fn resolve_primary_weapon(&self, frame: u32) -> Option<Weapon> {
        if let Some(w) = &self.primary_weapon {
            return Some(w.clone());
        }
        if let Some(name) = self.primary_weapon_name.as_deref() {
            // Host residual: unit tests / early create often have an empty store
            // (no AssetManager archive load). Bootstrap seeds known weapons or
            // loads extracted Weapon.ini when present — see weapon_bootstrap.rs.
            if let Some(w) = Self::weapon_from_host_store_at(name, frame) {
                return Some(w);
            }
        }
        // C++ WeaponSet::updateWeaponSet arms only an authored WeaponSet.
        None
    }

    /// Resolve secondary weapon for a newly created combat unit.
    /// Fail-closed (not full WeaponSet):
    /// 1) explicit host stats, 2) WeaponStore by secondary_weapon_name,
    /// No kind-based `Weapon::default()` fallback — units without SECONDARY stay unarmed there.
    pub fn resolve_secondary_weapon(&self, frame: u32) -> Option<Weapon> {
        if let Some(w) = &self.secondary_weapon {
            return Some(w.clone());
        }
        if let Some(name) = self.secondary_weapon_name.as_deref() {
            if let Some(w) = Self::weapon_from_host_store_at(name, frame) {
                return Some(w);
            }
        }
        None
    }

    /// Resolve tertiary weapon for a newly created combat unit.
    ///
    /// TERTIARY has no template-name or KindOf fallback: it is generally a
    /// manual/conditional WeaponSet slot, so inventing one would turn an
    /// unavailable ability into a primary shot.
    pub fn resolve_tertiary_weapon(&self, frame: u32) -> Option<Weapon> {
        if let Some(w) = &self.tertiary_weapon {
            return Some(w.clone());
        }
        if let Some(name) = self.tertiary_weapon_name.as_deref() {
            return Self::weapon_from_host_store_at(name, frame);
        }
        None
    }

    /// Resolve the exact supported `MINE_CLEARING_DETAIL` primary. Unlike the
    /// ordinary primary there is intentionally no template-name or KindOf
    /// fallback: an untyped unit may not acquire mine-clearing authority.
    pub fn resolve_mine_clearing_primary_weapon(&self, frame: u32) -> Option<Weapon> {
        if let Some(weapon) = &self.mine_clearing_primary_weapon {
            return Some(weapon.clone());
        }
        let name = self.mine_clearing_primary_weapon_name.as_deref()?;
        Self::weapon_from_host_store_at(name, frame)
    }

    /// Convert a gamelogic WeaponStore template into Main host Weapon stats.
    /// Returns None if store is missing or stats are unusable (0 dmg/range).
    pub fn weapon_from_store(name: &str) -> Option<Weapon> {
        let template =
            gamelogic::weapon::with_weapon_store(|store| store.find_weapon_template(name).cloned())
                .ok()??;
        Self::weapon_from_template(&template)
    }

    fn weapon_from_host_store_at(name: &str, frame: u32) -> Option<Weapon> {
        let template = super::weapon_bootstrap::legacy_weapon_definition(name)?;
        Self::weapon_from_template_at(&template, frame)
    }

    pub(crate) fn weapon_from_template_at(
        template: &generals_sim::weapon::WeaponDefinition,
        frame: u32,
    ) -> Option<Weapon> {
        Some(Weapon::from_definition_at(template, frame))
    }

    fn weapon_from_template(wt: &generals_sim::weapon::WeaponDefinition) -> Option<Weapon> {
        Some(Weapon::from_definition(wt))
    }

    pub fn weapon_tracker_from_store(name: &str) -> WeaponTrackerBind {
        super::weapon_bootstrap::legacy_weapon_definition(name)
            .as_deref()
            .map(WeaponTrackerBind::from_definition)
            .unwrap_or_default()
    }

    /// Resolve the create-time tracker thresholds for the primary slot.
    pub fn weapon_tracker_bind(&self) -> WeaponTrackerBind {
        if let Some(rows) = self.selected_weapon_sets.as_ref().filter(|rows| rows.is_receiving()) {
            return rows.base().native_rule(0)
                .map(WeaponTrackerBind::from_definition)
                .unwrap_or_default();
        }
        self.primary_weapon_name.as_deref()
            .map(Self::weapon_tracker_from_store)
            .unwrap_or_default()
    }

    /// Apply one unconditional Object INI `WeaponSet` row (PreferredAgainst +
    /// ShareWeaponReloadTime + AutoChooseSources + WeaponLockSharedAcrossSets).
    /// C++ WeaponSet.cpp parsePreferredAgainst / parseAutoChoose / parseBool.
    pub fn apply_weapon_set_definition(&mut self, set: &crate::assets::WeaponSetDefinition) {
        for (key, value) in &set.attributes {
            if key.eq_ignore_ascii_case("ShareWeaponReloadTime")
                || key.eq_ignore_ascii_case("ShareReloadTime")
            {
                self.share_weapon_reload_time = parse_ini_bool(value);
                continue;
            }
            if key.eq_ignore_ascii_case("WeaponLockSharedAcrossSets")
                || key.eq_ignore_ascii_case("ShareWeaponLock")
            {
                self.weapon_lock_shared_across_sets = parse_ini_bool(value);
                continue;
            }
            let lower = key.to_ascii_lowercase();
            if lower == "preferredagainst" || lower.starts_with("preferredagainst") {
                if let Some((slot, kinds)) = parse_preferred_against_value(value) {
                    if let Some(slot_kinds) = self.preferred_against.get_mut(slot as usize) {
                        *slot_kinds = kinds;
                    }
                }
                continue;
            }
            if lower == "autochoosesources" || lower.starts_with("autochoosesources") {
                if let Some((slot, mask)) = parse_auto_choose_value(value) {
                    if let Some(slot_mask) = self.auto_choose_masks.get_mut(slot as usize) {
                        *slot_mask = mask;
                    }
                    if slot == 0 && mask == 0 {
                        self.primary_auto_choose_none = true;
                    }
                }
            }
        }
    }

    /// Fill create-time policy from the receiving Object INI. Standalone
    /// templates may still use the legacy asset manager.
    pub(in crate::game_logic) fn bind_weapon_set_create_policy(&mut self) {
        if self.preferred_against.iter().all(Vec::is_empty) && !self.share_weapon_reload_time {
            fn base_set(definition: &crate::assets::ObjectDefinition) -> Option<&crate::assets::WeaponSetDefinition> {
                definition.weapon_sets.iter().find(|set| set.is_unconditional())
            }

            let set = if let Some(definition) = self.receiving_object_definition.as_deref() {
                base_set(definition).cloned()
            } else if !self.has_receiving_weapon_sets() {
                crate::assets::get_asset_manager().and_then(|manager| {
                    let manager = manager.lock().ok()?;
                    base_set(manager.get_object_definition(&self.name)?).cloned()
                })
            } else {
                None
            };
            if let Some(set) = set {
                self.apply_weapon_set_definition(&set);
            }
        }
        self.apply_retail_button_only_auto_choose();
    }

    /// C++ `AutoChooseSources = SECONDARY NONE` (Jarmen snipe / Missile Defender
    /// laser). Stamp only while the slot is still the WeaponTemplateSet::clear
    /// default so authored INI bits win.
    pub fn apply_retail_button_only_auto_choose(&mut self) {
        if self.auto_choose_masks.get(1).copied() != Some(u32::MAX) {
            return;
        }
        if crate::game_logic::host_missile_defender::is_missile_defender_template(&self.name) {
            self.auto_choose_masks[1] = 0;
        }
    }

    /// C++ WeaponSet.cpp:869-877 — victim matches this slot's PreferredAgainst.

    /// C++ WeaponSet.cpp:816-822 — AutoChooseSources includes FROM_PLAYER /
    /// FROM_AI / DEFAULT_SWITCH_WEAPON. NONE (mask 0) is button-only.
    pub fn slot_allows_auto_choose(&self, slot: u8) -> bool {
        if slot == 0 && self.primary_auto_choose_none {
            return false;
        }
        let mask = self
            .auto_choose_masks
            .get(slot as usize)
            .copied()
            .unwrap_or(u32::MAX);
        // Missing INI still must not auto-pick retail button-only secondaries.
        if slot == 1
            && mask == u32::MAX
            && crate::game_logic::host_missile_defender::is_missile_defender_template(&self.name)
        {
            return false;
        }
        const COMBAT: u32 = (1 << 0) | (1 << 2) | (1 << 4);
        (mask & COMBAT) != 0
    }
    pub fn slot_preferred_against(&self, slot: u8, target_kinds: impl Fn(KindOf) -> bool) -> bool {
        let Some(kinds) = self.preferred_against.get(slot as usize) else {
            return false;
        };
        !kinds.is_empty() && kinds.iter().copied().any(target_kinds)
    }

    pub fn is_kind_of(&self, kind: KindOf) -> bool {
        self.kind_of.contains(&kind)
    }

    /// C++ Object ctor: `m_shroudClearingRange == -1` → `m_visionRange`.
    pub fn resolved_shroud_clearing_range(&self) -> f32 {
        if self.shroud_clearing_range < 0.0 {
            self.sight_range
        } else {
            self.shroud_clearing_range
        }
    }

    pub fn add_kind_of(&mut self, kind: KindOf) -> &mut Self {
        self.kind_of.insert(kind);
        self
    }

    pub fn set_health(&mut self, health: f32) -> &mut Self {
        self.max_health = health;
        self
    }

    /// Author a `RebuildHoleExposeDie` HoleName / HoleMaxHealth pair.
    pub fn set_rebuild_hole_expose(&mut self, hole_name: &str, hole_max_health: f32) -> &mut Self {
        self.rebuild_hole_expose = Some(RebuildHoleExposeDieMetadata::authored(
            hole_name,
            hole_max_health,
        ));
        self
    }

    pub fn set_cost(&mut self, supplies: u32, power: i32) -> &mut Self {
        self.build_cost = Resources { supplies, power };
        self
    }

    /// C++ `ThingTemplate::getThreatValue` reads this exact template version.
    /// Only explicit programmatic compatibility can consult the legacy factory.
    pub fn get_threat_value(&self) -> u16 {
        if let Some(receiving) = &self.receiving_client_template {
            return receiving.threat_value();
        }
        leftover_template_threat_value(&self.name).unwrap_or(self.threat_value)
    }

    /// C++ ControlBarCommand.cpp:1119-1121 / 1175-1177 — hide for humans.
    /// `ThingTemplate::getBuildable` consults GameLogic override first.
    /// C++ `ThingTemplate::parsePrerequisites` via leftover parse_prerequisites_block.
    pub fn parse_prerequisites_from_ini_lines(&mut self, lines: &[String]) {
        let mut scratch = game_engine::common::thing::thing_template::ThingTemplate::new();
        scratch.parse_prerequisites_block(lines);
        self.set_production_prerequisites(scratch.get_prereqs().to_vec());
    }

    /// Copy leftover-factory `m_prereqInfo` (already parsed + resolveNames).
    pub fn set_production_prerequisites(
        &mut self,
        prereqs: Vec<game_engine::common::rts::ProductionPrerequisite>,
    ) {
        self.prerequisite_definitions =
            super::build_prerequisites::PrerequisiteDefinitions::admit(&prereqs);
        self.production_prerequisites = prereqs;
    }

    pub fn set_model(&mut self, model: &str) -> &mut Self {
        self.model_name = Some(model.to_string());
        self
    }

    /// Admit exact effective Draw state from this session's content. An empty
    /// table is an authored absence, not permission to guess from the name.
    pub(crate) fn set_authored_draw_models(
        &mut self,
        model: Option<&str>,
        modules: &[crate::assets::DrawModuleDefinition],
    ) {
        self.set_authored_draw_models_storage(
            model,
            modules,
            DrawModuleStorage::Owned(modules.to_vec().into_boxed_slice()),
        );
    }

    /// Zero-clone variant sharing the already-Arc'd `ObjectDefinition`'s draw
    /// module slice directly instead of deep-cloning ~22 MB of DrawModuleDefinitions.
    pub(crate) fn set_authored_draw_models_from_arc(
        &mut self,
        definition_arc: &std::sync::Arc<crate::assets::ObjectDefinition>,
    ) {
        self.set_authored_draw_models_storage(
            definition_arc.model_name.as_deref(),
            &definition_arc.draw_modules,
            DrawModuleStorage::Shared(std::sync::Arc::clone(definition_arc)),
        );
    }

    fn set_authored_draw_models_storage(
        &mut self,
        model: Option<&str>,
        modules: &[crate::assets::DrawModuleDefinition],
        storage: DrawModuleStorage,
    ) {
        let independent_model = model
            .map(str::trim)
            .filter(|name| !name.is_empty() && !name.eq_ignore_ascii_case("none"))
            .map(str::to_owned);
        // The compatibility model_name row can come from any nested Model
        // field. Exact pristine Draw selection must take precedence, including
        // Model=None; only a definition without selectable Draw state may use
        // the independently authored base model.
        self.model_name =
            match crate::assets::ObjectDefinition::select_draw_models_from_modules(modules, 0) {
                Some(models) => models.into_iter().next().map(|model| model.model_key),
                None => independent_model,
            };
        self.authored_draw_modules = Some(std::sync::Arc::new(ReceivingDrawModels {
            base_model: self.model_name.clone(),
            select_cache: SelectCache::default(),
            first_model_cache: SelectCache::default(),
            modules: storage,
            transition_particle_modules: modules.iter().enumerate().filter_map(|(index, module)| {
                let has_transition = module.condition_states.iter().any(|state| state.is_transition);
                let has_particles = module.condition_states.iter().any(|state| !state.particle_sys_bones.is_empty());
                if !(has_transition && has_particles && module.has_object_draw_interface()) {
                    return None;
                }
                let tag = module.declaration.split_whitespace().nth(1)?;
                Some((index as u32, tag.to_owned()))
            }).collect(),
            module_class_names: std::sync::Arc::new(
                modules
                    .iter()
                    .filter_map(|module| {
                        module
                            .declaration
                            .split_whitespace()
                            .next()
                            .map(str::to_owned)
                    })
                    .collect(),
            ),
        }));
    }

    pub(crate) fn has_authored_draw_modules(&self) -> bool {
        self.authored_draw_modules.is_some()
    }

    pub(crate) fn has_authored_no_model(&self) -> bool {
        self.authored_draw_modules.is_some() && self.model_name.is_none()
    }

    /// `None` retains the historical curated fallback. `Some(empty)` is a
    /// resolved suppression for this condition bank, not a missing catalogue.
    pub(crate) fn authored_draw_models_for_conditions(
        &self,
        bits: u128,
    ) -> Option<Arc<[AuthoredDrawModel]>> {
        self.authored_draw_modules
            .as_deref()
            .map(|models| models.select(bits))
    }

    pub(crate) fn receiving_draw_models(&self) -> Option<std::sync::Arc<ReceivingDrawModels>> {
        self.authored_draw_modules.clone()
    }

    pub(crate) fn receiving_draw_models_ref(&self) -> Option<&ReceivingDrawModels> {
        self.authored_draw_modules.as_deref()
    }

    /// First actual model in original Draw-module order for this Object's
    /// current condition bank. An authored empty selection never guesses.
    pub(crate) fn model_name_for_conditions(&self, bits: u128) -> String {
        match self.authored_draw_modules.as_deref() {
            Some(models) => models.first_model_key(bits),
            None => self.get_model_name().to_owned(),
        }
    }

    /// Only unresolved curated templates may use their name as a model guess.
    pub fn get_model_name(&self) -> &str {
        if self.has_authored_no_model() {
            ""
        } else {
            self.model_name.as_deref().unwrap_or(&self.name)
        }
    }

    /// Get the W3D model filename (with .w3d extension if needed)
    pub fn get_w3d_filename(&self) -> String {
        let model_name = self.get_model_name();
        if model_name.is_empty() {
            return String::new();
        }
        if model_name.to_lowercase().ends_with(".w3d") {
            model_name.to_string()
        } else {
            format!("{}.w3d", model_name)
        }
    }
}

#[cfg(test)]
mod weapon_install_clock_tests {
    use super::*;
    #[test]
    fn authored_suspend_delay_wraps_at_actual_install_but_lookup_is_inert() {
        let mut definition = generals_sim::weapon::WeaponDefinition::new("OwnedSuspendDelay".into());
        definition.primary_damage = 10.0;
        definition.attack_range = 100.0;
        definition.suspend_fx_delay = 10;
        assert_eq!(
            ThingTemplate::weapon_from_template(&definition)
                .unwrap()
                .suspend_fx_frame,
            0
        );
        assert_eq!(
            ThingTemplate::weapon_from_template_at(&definition, 100)
                .unwrap()
                .suspend_fx_frame,
            110
        );
        assert_eq!(
            ThingTemplate::weapon_from_template_at(&definition, u32::MAX - 2)
                .unwrap()
                .suspend_fx_frame,
            7
        );
    }
}

fn default_template_min_fall_height() -> Option<f32> {
    Some(40.0)
}

#[cfg(test)]
mod authored_model_identity_tests {
    use super::*;

    #[test]
    fn authored_model_less_identity_suppresses_alias_but_keeps_curated_peer() {
        let mut authored = ThingTemplate::new("USA_Ranger");
        let peer = authored.clone();
        authored.set_authored_draw_models(None, &[]);
        assert_eq!(authored.get_model_name(), "");
        assert_eq!(authored.get_w3d_filename(), "");
        assert!(crate::assets::model_key_from_template(None, &authored).is_empty());
        assert!(authored.authored_draw_models_for_conditions(0).unwrap().is_empty());
        assert_eq!(peer.get_model_name(), "USA_Ranger");
        assert!(peer.authored_draw_models_for_conditions(0).is_none());
        for absent in ["", "None", " NONE "] {
            authored.set_authored_draw_models(Some(absent), &[]);
            assert!(authored.get_model_name().is_empty());
        }
    }

    #[test]
    fn authored_model_identity_selects_none_and_named_condition_states_per_receiver() {
        let mut parser = crate::assets::IniParser::new();
        parser.parse_ini_content("Object StateVisual\n Draw = W3DModelDraw ModuleTag_Draw\n DefaultConditionState\n Model = None\n End\n ConditionState = DAMAGED\n Model = DamagedActual\n End\n End\nEnd\n", "owned_model.ini").unwrap();
        let def = parser.get_definition("StateVisual").unwrap();
        let mut first = ThingTemplate::new("StateVisual");
        first.set_authored_draw_models(def.model_name.as_deref(), &def.draw_modules);
        // A later nested Model row is deliberately a misleading compatibility
        // hint: it must not replace the exact pristine Model=None decision.
        first.set_authored_draw_models(Some("DamagedActual"), &def.draw_modules);
        assert!(first.has_authored_no_model());
        assert!(first.get_model_name().is_empty());
        assert!(crate::assets::model_key_from_template(None, &first).is_empty());
        let bits = 1u128 << crate::game_logic::host_enum_table_residual::MC_BIT_DAMAGED;
        let receiving = first.receiving_draw_models_ref().unwrap();
        let no_model = receiving.native_render_draws(0).unwrap();
        assert_eq!(no_model.len(), 1);
        assert!(no_model[0].model_key.is_empty());
        assert!(Arc::ptr_eq(&no_model, &receiving.native_render_draws(0).unwrap()));
        let damaged = receiving.native_render_draws(bits).unwrap();
        assert_eq!(damaged[0].model_key, "DamagedActual");
        assert!(Arc::ptr_eq(&damaged, &receiving.native_render_draws(bits).unwrap()));
        assert!(
            first
                .authored_draw_models_for_conditions(0)
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            first.authored_draw_models_for_conditions(bits).unwrap()[0].model_key,
            "DamagedActual"
        );
        let mut peer_parser = crate::assets::IniParser::new();
        peer_parser.parse_ini_content("Object StateVisual\n Draw = W3DModelDraw ModuleTag_Draw\n DefaultConditionState\n Model = PristinePeer\n End\n ConditionState = DAMAGED\n Model = None\n End\n End\nEnd\n", "peer_model.ini").unwrap();
        let peer_def = peer_parser.get_definition("StateVisual").unwrap();
        let mut peer = ThingTemplate::new("StateVisual");
        peer.set_authored_draw_models(peer_def.model_name.as_deref(), &peer_def.draw_modules);
        assert_eq!(peer.get_model_name(), "PristinePeer");
        assert!(!peer.has_authored_no_model());
        assert_eq!(
            peer.authored_draw_models_for_conditions(0).unwrap()[0].model_key,
            "PristinePeer"
        );
        assert!(
            peer.authored_draw_models_for_conditions(bits)
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            first.authored_draw_models_for_conditions(bits).unwrap()[0].model_key,
            "DamagedActual"
        );
        let mut first_object = crate::game_logic::Object::new(
            first.clone(),
            crate::game_logic::ObjectId(42),
            crate::game_logic::Team::USA,
        );
        let peer_object = crate::game_logic::Object::new(
            peer.clone(),
            crate::game_logic::ObjectId(42),
            crate::game_logic::Team::USA,
        );
        first_object.model_condition_bits = bits;
        assert_eq!(
            first_object
                .get_template()
                .model_name_for_conditions(first_object.model_condition_bits),
            "DamagedActual"
        );
        assert_eq!(
            peer_object
                .get_template()
                .model_name_for_conditions(peer_object.model_condition_bits),
            "PristinePeer"
        );
        first_object.model_condition_bits = 0;
        assert!(
            first_object
                .get_template()
                .model_name_for_conditions(first_object.model_condition_bits)
                .is_empty()
        );
        // Immutable receiving metadata adds no bytes to positional template saves.
        let mut wire_peer = first.clone();
        wire_peer.authored_draw_modules = None;
        assert_eq!(
            generals_save::codec::encode(&first).unwrap(),
            generals_save::codec::encode(&wire_peer).unwrap()
        );
    }
}

#[cfg(test)]
#[path = "template_ai_source_tests.rs"]
mod template_ai_source_tests;
