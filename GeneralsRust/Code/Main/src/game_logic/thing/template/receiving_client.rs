use super::*;
use game_engine::common::thing::builder_ai_data::{DozerAIUpdateModuleData, WorkerAIUpdateModuleData};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct AuthoredTransportExit {
    pub(crate) exit_delay_frames: u32,
    pub(crate) delay_exit_in_air: bool,
    pub(crate) go_aggressive_on_exit: bool,
    pub(crate) armed_riders_upgrade_weapon_set: bool,
    pub(crate) passengers_allowed_to_fire: bool,
    pub(crate) is_transport_contain: bool,
}

/// An immutable typed definition admitted by this content producer. Ordinary
/// template/frame clones retain the same definition identity. The mutable
/// namespace remains on GameLogic, never inside this shared value.
#[derive(Debug, Clone)]
pub(crate) struct ReceivingClientTemplate {
    pub(super) definition: Arc<game_engine::common::thing::thing_template::AdmittedReceivingTemplate>,
    #[cfg(feature = "game_client")]
    supply_draw: Option<Arc<generals_presentation::supply_draw::SupplyDrawPlan>>,
    crate_collides: Option<Arc<[AuthoredCrateCollide]>>,
    pub(super) sticky_bomb_offset_z: Option<f32>,
    pub(crate) open_contain_exit: Option<generals_sim::containment_exit::OpenContainExit>,
    pub(crate) transport_contain_exit: Option<AuthoredTransportExit>,
    pub(crate) railed_dock: Option<generals_sim::railed_transport::RailedDockDefinition>,
    pub(crate) railed_contain: Option<generals_sim::railed_transport::RailedContainDefinition>,
    pub(crate) railroad: Option<Arc<generals_sim::railroad::RailroadDefinition>>,
    ai_source: Option<ReceivingAiSource>,
    spawn_behavior: Option<Arc<generals_sim::object::spawn_behavior::SpawnBehaviorDefinition>>,
    has_whole_player_auto_heal: bool,
    pub(crate) has_fire_weapon_collide: bool,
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

    pub(super) fn particle_uplink_settings(
        &self,
    ) -> Option<generals_sim::special_power_strikes::ParticleUplinkSettings> {
        use generals_sim::object::particle_uplink_cannon_update::ParticleUplinkCannonUpdateModuleData;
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
        use game_engine::common::thing::draw_module_data::{
            W3DModelDrawModuleData, W3DSupplyDrawModuleData,
        };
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
                        .downcast_ref::<game_engine::common::thing::draw_module_data::W3DTreeDrawModuleData>()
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
            .filter_map(|entry| AuthoredCrateCollide::from_module_data(entry.name.as_str(), entry.data))
            .collect();
        let crate_collides = (!crate_collides.is_empty()).then(|| crate_collides.into());
        let sticky_bomb_offset_z = template.behavior_modules().iter().find_map(|entry| {
            if !entry.name.as_str().eq_ignore_ascii_case("StickyBombUpdate") {
                return None;
            }
            let data = entry.data.read();
            data.downcast_ref::<generals_sim::object::sticky_bomb_update::StickyBombUpdateModuleData>()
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
        let transport_contain_exit = template.behavior_modules().iter().find_map(|entry| {
            use gamelogic::contain_module_overrides::ContainModuleDataKind;
            let guard = entry.data.read();
            let data = match ContainModuleDataKind::from_module_data(&*guard)? {
                ContainModuleDataKind::Transport(data) => data,
                ContainModuleDataKind::Overlord(data) => &data.base,
                ContainModuleDataKind::Helix(data) => &data.base,
                ContainModuleDataKind::RiderChange(data) => &data.base,
                _ => return None,
            };
            let is_transport_contain = entry.name.as_str().eq_ignore_ascii_case("TransportContain");
            Some(AuthoredTransportExit {
                exit_delay_frames: data.exit_delay,
                delay_exit_in_air: data.is_delay_exit_in_air,
                go_aggressive_on_exit: data.go_aggressive_on_exit,
                armed_riders_upgrade_weapon_set: data.armed_riders_upgrade_weapon_set,
                passengers_allowed_to_fire: data.base.passengers_allowed_to_fire,
                is_transport_contain,
            })
        });
        let railed_dock = template.behavior_modules().iter()
            .find(|entry| entry.name.as_str().eq_ignore_ascii_case("RailedTransportDockUpdate"))
            .and_then(|entry| {
                use generals_sim::object::dock_module_data::RailedTransportDockUpdateData;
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
                use generals_sim::object::railroad_guide_ai_update::RailroadBehaviorModuleData;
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
                    running_sound: data.running_sound.clone(),
                    whistle_sound: data.whistle_sound.clone(),
                    clickety_clack_sound: data.clickety_clack_sound.clone(),
                    meaty_impact_sound: data.meaty_impact_default_sound.clone(),
                    big_metal_impact_sound: data.big_metal_impact_default_sound.clone(),
                    small_metal_impact_sound: data.small_metal_impact_default_sound.clone(),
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
                use generals_sim::object::spawn_behavior::SpawnBehaviorModuleData;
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
                .downcast_ref::<generals_sim::object::auto_heal_behavior::AutoHealBehaviorModuleData>()
                .is_some_and(|data| data.affects_whole_player && data.initially_active)
        });
        // Most contacts involve units without a collision weapon.
        // Keep only membership here. Its live data still belongs to the module.
        let has_fire_weapon_collide = template.behavior_modules().iter().any(|entry| {
            entry
                .name
                .as_str()
                .eq_ignore_ascii_case("FireWeaponCollide")
        });
        Self {
            #[cfg(feature = "game_client")]
            supply_draw: Self::freeze_supply_draw(template.draw_modules()),
            has_fire_weapon_collide,
            definition: template,
            crate_collides,
            sticky_bomb_offset_z,
            open_contain_exit,
            transport_contain_exit,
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
                    base.enter_sound.as_deref()
                } else {
                    base.exit_sound.as_deref()
                }?;
                return Some(game_engine::common::audio::AudioEventRts::with_event_name(event));
            }
        }
        None
    }

    pub(super) fn threat_value(&self) -> u16 {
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
