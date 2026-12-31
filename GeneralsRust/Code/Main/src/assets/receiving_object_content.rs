//! Opaque paired admission from one ordered archive-source stream.
use super::ReceivingObjectDefinitions;
use game_engine::common::{
    ini::INILoadType,
    name_key_generator::NameKeyNamespace,
    thing::{
        module_factory::{ModuleFactory, ReceivingModuleError},
        receiving_module_content::ReceivingModuleContent,
    },
};
use generals_sim::weapon::WeaponCatalog;
#[cfg(not(target_arch = "wasm32"))]
use std::time::Instant;
#[cfg(target_arch = "wasm32")]
use web_time::Instant;

/// Owned startup definitions from one ordered Object source stream and the
/// application-selected weapon, science and action catalogs.
#[derive(Clone)]
pub struct ReceivingStartupContent {
    pub(crate) objects: ReceivingObjectContent,
    pub(crate) weapons: WeaponCatalog,
}

impl ReceivingStartupContent {
    /// Admit ordered sources, retaining typed module INI failures and source context.
    pub fn from_sources<I>(
        sources: I,
        sciences: std::sync::Arc<game_engine::common::rts::science::ScienceNameFacts>,
        actions: std::sync::Arc<
            game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions,
        >,
        weapons: Vec<(String, generals_sim::weapon::WeaponDefinition)>,
    ) -> Result<Self, ReceivingModuleError>
    where
        I: IntoIterator<Item = (String, String)>,
    {
        let weapons = WeaponCatalog::from_named_definitions(weapons)
            .map_err(|error| ReceivingModuleError::from(error.to_string()))?;
        Self::from_sources_with_weapons(sources, sciences, actions, weapons)
    }

    pub(crate) fn from_sources_with_weapons<I>(
        sources: I,
        sciences: std::sync::Arc<game_engine::common::rts::science::ScienceNameFacts>,
        actions: std::sync::Arc<
            game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions,
        >,
        weapons: WeaponCatalog,
    ) -> Result<Self, ReceivingModuleError>
    where
        I: IntoIterator<Item = (String, String)>,
    {
        let objects =
            ReceivingObjectContent::from_sources_with_catalogs(sources, sciences, actions)?;
        Ok(Self::from_admitted(objects, weapons))
    }

    pub(crate) fn from_admitted(objects: ReceivingObjectContent, weapons: WeaponCatalog) -> Self {
        Self { objects, weapons }
    }
}

#[derive(Clone)]
pub(crate) struct ReceivingObjectContent {
    modules: ReceivingModuleContent,
    projections: ReceivingObjectDefinitions,
}
impl ReceivingObjectContent {
    pub(crate) fn from_sources<I>(sources: I) -> Result<Self, ReceivingModuleError>
    where
        I: IntoIterator<Item = (String, String)>,
    {
        Self::from_sources_with_sciences(
            sources,
            std::sync::Arc::new(game_engine::common::rts::science::ScienceNameFacts::default()),
        )
    }
    pub(crate) fn from_sources_with_sciences<I>(
        sources: I,
        sciences: std::sync::Arc<game_engine::common::rts::science::ScienceNameFacts>,
    ) -> Result<Self, ReceivingModuleError>
    where
        I: IntoIterator<Item = (String, String)>,
    {
        Self::from_sources_with_catalogs(sources,sciences,std::sync::Arc::new(game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions::default()))
    }
    pub(crate) fn from_sources_with_catalogs<I>(
        sources: I,
        sciences: std::sync::Arc<game_engine::common::rts::science::ScienceNameFacts>,
        actions: std::sync::Arc<
            game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions,
        >,
    ) -> Result<Self, ReceivingModuleError>
    where
        I: IntoIterator<Item = (String, String)>,
    {
        // ThingTemplate / GlobalData paths still read CommonServices. Callers
        // with a GameLogic bind already publish; free/test constructors get a
        // temporary scope so they do not depend on process ambient state.
        let _common = if game_engine::common::common_services::try_common_services().is_none() {
            Some(game_engine::common::common_services::CommonServicesScope::new())
        } else {
            None
        };
        let build = || -> Result<Self, ReceivingModuleError> {
            let sources = sources.into_iter().collect::<Vec<_>>();
            let mut factory =
                ModuleFactory::new_receiving_with_sciences(NameKeyNamespace::new(), sciences);
            gamelogic::contain_module_overrides::register_native_module_data_catalog(&mut factory)?;
            #[cfg(feature = "game_client")]
            game_client::drawable::register_native_client_update_modules(&mut factory)?;
            #[cfg(not(feature = "game_client"))]
            game_engine::common::thing::client_update_data::register_data_parsers(&mut factory);
            let mut modules = ReceivingModuleContent::new(factory);
            modules.admit_action_definitions(actions);
            let shared =
                crate::assets::ww3d_asset_manager::SharedRetailContent::for_current_application();
            let fingerprint = crate::assets::ww3d_asset_manager::retail_sources_fingerprint(
                sources
                    .iter()
                    .map(|(path, text)| (path.as_str(), text.as_str())),
            );
            let build_projections = || {
                let started = Instant::now();
                let build = || ReceivingObjectDefinitions::from_boot_sources(&sources);
                let result = match shared.as_ref() {
                    Some(shared) => shared.object_projections_or_build(fingerprint, build),
                    None => build(),
                };
                (result, started.elapsed())
            };
            let mut admit_modules = || {
                let started = Instant::now();
                modules.load_ini_sources(
                    sources
                        .iter()
                        .map(|(path, text)| (path.as_str(), text.as_str())),
                    INILoadType::Overwrite,
                )?;
                modules.validate_production_prerequisites()?;
                Ok::<_, ReceivingModuleError>(started.elapsed())
            };
            // Native projection construction can run beside typed admission.
            // Both paths return module errors first and replay sources in order.
            #[cfg(not(target_arch = "wasm32"))]
            let (module_content_elapsed, (projection_result, projection_elapsed)) =
                std::thread::scope(|scope| {
                    let projection = scope.spawn(build_projections);
                    let modules = admit_modules();
                    let projections = projection.join();
                    Ok::<_, ReceivingModuleError>((
                        modules?,
                        projections.unwrap_or_else(|payload| std::panic::resume_unwind(payload)),
                    ))
                })?;
            #[cfg(target_arch = "wasm32")]
            let (module_content_elapsed, (projection_result, projection_elapsed)) =
                (admit_modules()?, build_projections());
            let projections = projection_result?;
            log::info!(
                "Receiving Object admission timing: module-content {:.3}s, projections {:.3}s",
                module_content_elapsed.as_secs_f64(),
                projection_elapsed.as_secs_f64(),
            );
            Ok(Self {
                modules,
                projections,
            })
        };
        if gamelogic::system::engine_stores::try_active_services().is_none() {
            let services = gamelogic::system::engine_stores::new_world_services();
            gamelogic::system::engine_stores::with_world_services(&services, build)
        } else {
            build()
        }
    }
    /// Extend this application's action catalog using its own science identities.
    #[cfg(any(test, target_arch = "wasm32"))]
    pub(crate) fn admit_command_source(&mut self, source: &str) -> Result<(), String> {
        let mut definitions = self.modules.action_definitions().clone();
        definitions.apply_source_with_load_type(
            source,
            self.modules.science_facts_ref(),
            game_engine::common::ini::INILoadType::Overwrite,
        )?;
        self.modules
            .admit_action_definitions(std::sync::Arc::new(definitions));
        Ok(())
    }
    /// Adopt an action catalog assembled elsewhere from this admission's exact
    /// base definitions. The startup command lane applies the same
    /// Default/retail CommandButton-then-CommandSet order onto a clone of the
    /// same post-SpecialPower catalog, so the adopted end state matches the
    /// per-source serial admissions exactly.
    pub(crate) fn admit_action_catalog(
        &mut self,
        definitions: game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions,
    ) {
        self.modules
            .admit_action_definitions(std::sync::Arc::new(definitions));
    }
    pub(crate) fn module_content(&self) -> &ReceivingModuleContent {
        &self.modules
    }
    #[cfg(test)]
    pub(crate) fn projections(&self) -> &ReceivingObjectDefinitions {
        &self.projections
    }
    pub(crate) fn into_parts(self) -> (ReceivingModuleContent, ReceivingObjectDefinitions) {
        (self.modules, self.projections)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_engine::common::thing::module::ModuleDataHandle;
    use std::sync::Arc;
    // W3DTankDraw.cpp58 + INI.cpp1709: authored dist/sec becomes dist/frame.
    const FIRST_RATE_PER_FRAME: f32 = 2.5 * (1.0 / 30.0);
    const PEER_RATE_PER_FRAME: f32 = 7.5 * (1.0 / 30.0);
    fn sources(rate: f32) -> [(String, String); 2] {
        [
            (
                "Data/INI/Default/Object.ini".into(),
                format!(
                    "Object Actual\nScale = {rate}\nDraw = W3DTankDraw TankTag\nTreadAnimationRate = {rate}\nEnd\nEnd"
                ),
            ),
            (
                "Data/INI/Object/Actual.ini".into(),
                "Object Actual\nScale = 4\nEnd\nChildObject ActualChild Actual\nEnd".into(),
            ),
        ]
    }
    fn rate(content: &ReceivingObjectContent, name: &str) -> f32 {
        content
            .module_content()
            .admitted_template(name)
            .unwrap()
            .draw_modules()
            .iter()
            .next()
            .unwrap()
            .data
            .read()
            .as_any()
            .downcast_ref::<gamelogic::object::draw::W3DTankDrawModuleData>()
            .unwrap()
            .tread_animation_rate
    }
    #[test]
    fn startup_bundle_preserves_ordered_inheritance_and_owned_catalogs() {
        use game_engine::common::rts::science::{ScienceNameFacts, ScienceStore};
        use game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions;
        let mut sciences = ScienceStore::new_owned();
        sciences
            .load_from_sources(&[(
                "Science.ini",
                b"Science SCIENCE_Owned\n SciencePurchasePointCost = 1\nEnd\n",
                false,
            )])
            .unwrap();
        let facts = Arc::new(ScienceNameFacts::from_store(&sciences));
        let mut actions = ReceivingActionDefinitions::default();
        actions.apply_source_with_load_type(
            "CommandButton OwnedButton\n Command = PURCHASE_SCIENCE\n Science = SCIENCE_Owned\nEnd\nCommandSet OwnedSet\n 1 = OwnedButton\nEnd\n",
            &facts,
            INILoadType::Overwrite,
        ).unwrap();
        let weapons = vec![(
            "OwnedWeapon".into(),
            generals_sim::weapon::WeaponDefinition::new("OwnedWeapon".into()),
        )];
        let bundle =
            ReceivingStartupContent::from_sources(sources(2.5), facts, Arc::new(actions), weapons)
                .unwrap();
        let mut world = crate::game_logic::GameLogic::new();
        world.admit_startup_content(bundle).unwrap();
        world
            .start_new_game(crate::game_logic::GameMode::Skirmish)
            .unwrap();
        let content = world.definitions.object_content.receiving_module_content.as_ref().unwrap();
        let parent = content.admitted_template("Actual").unwrap();
        let child = content.admitted_template("ActualChild").unwrap();
        assert!(ModuleDataHandle::ptr_eq(
            parent.draw_modules().iter().next().unwrap().data,
            child.draw_modules().iter().next().unwrap().data
        ));
        assert!(
            content
                .action_definitions()
                .buttons
                .find_command_button_resolved("OwnedButton")
                .is_some()
        );
        assert!(
            content
                .science_facts_ref()
                .science("SCIENCE_Owned")
                .is_some()
        );
    }
    #[test]
    fn startup_rejects_missing_content_before_reset() {
        let mut world = crate::game_logic::GameLogic::new();
        let error = world
            .start_new_game(crate::game_logic::GameMode::Skirmish)
            .unwrap_err();
        assert!(
            error.contains("ordered receiving Object content"),
            "{error}"
        );
        assert_eq!(world.game_mode(), crate::game_logic::GameMode::None);
        assert!(world.get_players().is_empty());
    }

    #[test]
    fn session_start_wrappers_propagate_missing_content() {
        use crate::game_logic::{
            GameLogic, GameMode, PlayerTemplateIdentity, SessionControlOp, Team,
        };

        let identity = PlayerTemplateIdentity {
            template_name: "MissingTemplate".into(),
            template_index: None,
        };
        let mut world = GameLogic::new();
        let error = world
            .start_new_game_with_faction(GameMode::Skirmish, 0, Team::USA, true)
            .unwrap_err();
        assert!(
            error.contains("ordered receiving Object content"),
            "{error}"
        );
        let error = world
            .start_new_game_with_player_template(GameMode::SinglePlayer, 0, identity.clone())
            .unwrap_err();
        assert!(
            error.contains("ordered receiving Object content"),
            "{error}"
        );
        for op in [
            SessionControlOp::StartNewGameWithFaction {
                mode: GameMode::Skirmish,
                player_id: 0,
                faction_team: Team::USA,
                setup_skirmish_ai: true,
            },
            SessionControlOp::StartNewGameWithPlayerTemplate {
                mode: GameMode::SinglePlayer,
                player_id: 0,
                player_template: identity,
            },
            SessionControlOp::StartNewGameInCampaignSession {
                mode: GameMode::SinglePlayer,
                player_id: 0,
                faction_team: Team::USA,
                player_template: None,
                setup_skirmish_ai: false,
                is_campaign: true,
                is_challenge: false,
            },
        ] {
            let error = world.apply_session_control_op(op).unwrap_err();
            assert!(
                error.contains("ordered receiving Object content"),
                "{error}"
            );
            assert_eq!(world.game_mode(), GameMode::None);
            assert!(world.get_players().is_empty());
        }
    }

    #[test]
    fn session_start_reports_rejected_player_template() {
        use crate::game_logic::{
            GameLogic, GameMode, PlayerTemplateIdentity, SessionControlOp, Team,
        };

        let mut world = GameLogic::new();
        world.admit_object_ini_sources(std::iter::empty()).unwrap();
        let identity = PlayerTemplateIdentity {
            template_name: "MissingTemplate".into(),
            template_index: None,
        };
        for op in [
            SessionControlOp::StartNewGameWithPlayerTemplate {
                mode: GameMode::SinglePlayer,
                player_id: 0,
                player_template: identity.clone(),
            },
            SessionControlOp::StartNewGameInCampaignSession {
                mode: GameMode::SinglePlayer,
                player_id: 0,
                faction_team: Team::USA,
                player_template: Some(identity),
                setup_skirmish_ai: false,
                is_campaign: true,
                is_challenge: false,
            },
        ] {
            assert!(!world.apply_session_control_op(op).unwrap());
            assert!(world.get_player(0).is_none());
        }
    }

    #[test]
    fn one_ordered_source_pair_keeps_typed_parent_data_and_host_projection_together() {
        let first = ReceivingObjectContent::from_sources(sources(2.5)).unwrap();
        let peer = ReceivingObjectContent::from_sources(sources(7.5)).unwrap();
        assert_eq!(first.projections().get("Actual").unwrap().scale, 4.0);
        assert_eq!(first.projections().get("ActualChild").unwrap().scale, 4.0);
        assert_eq!(rate(&first, "Actual"), FIRST_RATE_PER_FRAME);
        assert_eq!(rate(&peer, "Actual"), PEER_RATE_PER_FRAME);
        let parent = first.module_content().admitted_template("Actual").unwrap();
        let child = first
            .module_content()
            .admitted_template("ActualChild")
            .unwrap();
        assert!(
            ModuleDataHandle::ptr_eq(
                parent.draw_modules().iter().next().unwrap().data,
                child.draw_modules().iter().next().unwrap().data
            ),
            "child shares actual declaration data, never reparses parent history"
        );
        let (_, mut projections) = first.into_parts();
        projections.reset_map_overrides();
        assert_eq!(
            projections.get("Actual").unwrap().scale,
            4.0,
            "final boot stream, not an intermediate file, is the base"
        );
    }
    #[test]
    fn client_update_data_survives_without_a_live_drawable() {
        use game_engine::common::thing::client_update_data::LaserUpdateModuleData;

        let admit = |scalar: &str| {
            ReceivingObjectContent::from_sources([(
                "ClientUpdate.ini".into(),
                format!(
                    "Object Beam\n\
                     ClientUpdate = LaserUpdate BeamTag\n\
                     MuzzleParticleSystem = Spark\n\
                     TargetParticleSystem = Hit\n\
                     PunchThroughScalar = {scalar}\nEnd\nEnd\n\
                     Object Signal\nClientUpdate = BeaconClientUpdate SignalTag\n\
                     RadarPulseFrequency = 1000\nEnd\nEnd\n\
                     Object Tree\nClientUpdate = SwayClientUpdate TreeTag\nEnd\nEnd\n\
                     Object Exhaust\nClientUpdate = AnimatedParticleSysBoneClientUpdate ExhaustTag\nEnd\nEnd"
                ),
            )])
        };
        let first = admit("2.5").unwrap();
        assert!(admit("not_a_number").is_err());
        let peer = admit("0.5").unwrap();
        for (content, scalar) in [(&first, 2.5), (&peer, 0.5)] {
            let module = |name: &str| {
                content.module_content().admitted_template(name).unwrap()
                    .client_update_modules().iter().next().unwrap().data.clone()
            };
            let beam = module("Beam");
            let data = beam.read();
            let laser = data.as_any().downcast_ref::<LaserUpdateModuleData>().unwrap();
            assert_eq!(laser.particle_system_name, "Spark");
            assert_eq!(laser.target_particle_system_name, "Hit");
            assert_eq!(laser.punch_through_scalar, scalar);
            let beacon = module("Signal").read().get_beacon_client_update_config().unwrap();
            assert_eq!(beacon.frames_between_radar_pulses, 30);
            for name in ["Tree", "Exhaust"] {
                assert!(module(name).is::<game_engine::common::thing::module::BaseModuleData>());
            }
        }
    }

    #[test]
    fn paired_source_loading_preserves_native_ini_error_and_filename() {
        use game_engine::common::ini::INIError;
        let error = ReceivingObjectContent::from_sources([(
            "bad-native.ini".into(),
            "Object Bad\nClientUpdate = SwayClientUpdate ClientTag\nUnknownField = 7\nEnd\nEnd"
                .into(),
        )])
        .err()
        .unwrap();
        assert!(error.to_string().contains("bad-native.ini"));
        assert!(error.to_string().contains("Object Bad at line 1"));
        let mut cause = &error;
        while let ReceivingModuleError::Context(_, inner) = cause {
            cause = inner;
        }
        assert_eq!(*cause, ReceivingModuleError::Ini(INIError::UnknownToken));
    }

    #[test]
    fn rejected_paired_source_tail_cannot_publish_partial_typed_or_projection_content() {
        let accepted = ReceivingObjectContent::from_sources(sources(2.5)).unwrap();
        let retained = accepted
            .module_content()
            .admitted_template("Actual")
            .unwrap();
        let mut bad = sources(7.5).to_vec();
        bad.push((
            "Data/INI/Object/Bad.ini".into(),
            "Object Bad\nUnknownReceivingField = Yes\nEnd".into(),
        ));
        let error = ReceivingObjectContent::from_sources(bad).err().unwrap();
        assert!(
            error.to_string().contains("Bad.ini")
                && error.to_string().contains("Unknown Object field"),
            "{error}"
        );
        assert!(Arc::ptr_eq(
            &retained,
            &accepted
                .module_content()
                .admitted_template("Actual")
                .unwrap()
        ));
        assert_eq!(rate(&accepted, "Actual"), FIRST_RATE_PER_FRAME);
        assert_eq!(accepted.projections().get("Actual").unwrap().scale, 4.0);
        assert!(accepted.projections().get("Bad").is_none());
    }
    #[test]
    fn default_draw_is_inherited_only_until_an_actual_child_draw_is_declared() {
        let text = "Object DefaultThingTemplate\nDraw = W3DModelDraw DefaultDraw\nDefaultConditionState\nModel = ActualDefaultModel\nEnd\nEnd\nEnd\nObject Plain\nEnd\nObject Changed\nDraw = W3DModelDraw ChangedDraw\nDefaultConditionState\nModel = ActualChangedModel\nEnd\nEnd\nEnd";
        let content =
            ReceivingObjectContent::from_sources([("defaults.ini".into(), text.into())]).unwrap();
        let default = content
            .module_content()
            .admitted_template("DefaultThingTemplate")
            .unwrap();
        let plain = content.module_content().admitted_template("Plain").unwrap();
        assert_eq!(plain.draw_modules().iter().count(), 1);
        assert!(ModuleDataHandle::ptr_eq(
            default.draw_modules().iter().next().unwrap().data,
            plain.draw_modules().iter().next().unwrap().data
        ));
        let plain_projection = content.projections().get("Plain").unwrap();
        assert_eq!(
            plain_projection.model_name.as_deref(),
            Some("ActualDefaultModel")
        );
        assert_eq!(plain_projection.draw_modules.len(), 1);
        let changed = content.projections().get("Changed").unwrap();
        assert_eq!(changed.model_name.as_deref(), Some("ActualChangedModel"));
        assert_eq!(changed.draw_modules.len(), 1);
        assert!(changed.draw_modules[0].declaration.contains("ChangedDraw"));
    }
}
