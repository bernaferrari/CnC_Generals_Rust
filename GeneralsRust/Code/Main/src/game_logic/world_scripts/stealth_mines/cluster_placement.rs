//! C++ ClusterMinesBomb field placement at the original accepted drop.
use super::*;

struct ClusterMinefield {
    mine_template: String,
    generation_fx: Option<String>,
}

impl GameLogic {
    fn cluster_minefield(&self) -> Option<ClusterMinefield> {
        use crate::game_logic::host_mines::{CLUSTER_MINES_BOMB_TEMPLATE, CLUSTER_MINES_MINE_TEMPLATE};

        let Some(definitions) = self.receiving_object_definitions.as_ref() else {
            // Programmatic worlds may create a minefield without authored FX.
            return Some(ClusterMinefield {
                mine_template: CLUSTER_MINES_MINE_TEMPLATE.to_owned(),
                generation_fx: None,
            });
        };
        let bomb = definitions.get(CLUSTER_MINES_BOMB_TEMPLATE)?;
        let behavior = bomb.behavior_modules.iter().find(|module| {
            module
                .class_name
                .eq_ignore_ascii_case("GenerateMinefieldBehavior")
        })?;
        let name = |field| {
            behavior
                .attribute(field)
                .map(str::trim)
                .filter(|name| !name.is_empty() && !name.eq_ignore_ascii_case("none"))
                .map(ToOwned::to_owned)
        };
        Some(ClusterMinefield {
            mine_template: name("MineName")?,
            generation_fx: name("GenerationFX"),
        })
    }

    /// Cluster Mines special-power residual: SmartBorder field around the drop.
    /// C++ ClusterMinesBomb GenerateMinefieldBehavior SmartBorder + DistanceAroundObject 80.
    pub fn place_cluster_mines(
        &mut self,
        team: Team,
        center: Vec3,
        producer: Option<ObjectId>,
    ) -> Vec<ObjectId> {
        self.place_cluster_mines_with_effects(team, center, producer, &mut Default::default())
    }

    pub(crate) fn place_cluster_mines_with_effects(
        &mut self,
        team: Team,
        center: Vec3,
        producer: Option<ObjectId>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Vec<ObjectId> {
        use crate::game_logic::host_mines::apply_cluster_mines_drop_variance;
        let center = apply_cluster_mines_drop_variance(center, &self.logic_random);
        self.place_cluster_mines_unvaried_with_effects(team, center, producer, None, effects)
    }

    /// SmartBorder around an already-offset drop (cargo-bomb impact).
    pub fn place_cluster_mines_unvaried(
        &mut self,
        team: Team,
        center: Vec3,
        producer: Option<ObjectId>,
    ) -> Vec<ObjectId> {
        self.place_cluster_mines_unvaried_with_effects(
            team,
            center,
            producer,
            None,
            &mut Default::default(),
        )
    }

    pub(crate) fn place_cluster_mines_unvaried_with_effects(
        &mut self,
        team: Team,
        center: Vec3,
        producer: Option<ObjectId>,
        source_object: Option<ObjectId>,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> Vec<ObjectId> {
        use crate::game_logic::host_mines::cluster_smart_border_positions;
        let Some(minefield) = self.cluster_minefield() else {
            return Vec::new();
        };
        // C++ placeMines returns before GenerationFX when the selected mine
        // template cannot be resolved.
        if self
            .receiving_object_definitions
            .as_ref()
            .is_some_and(|definitions| definitions.get(&minefield.mine_template).is_none())
        {
            return Vec::new();
        }
        let positions = cluster_smart_border_positions(center);
        let mut ids = Vec::with_capacity(positions.len());
        for mut pos in positions {
            // C++ GenerateMinefieldBehavior.cpp:246,307: snap each ring mine
            // to local ground height before placement and collision checks.
            if let Some(ground_y) = self.terrain_height_at(pos) {
                pos.y = ground_y;
            }
            if self.mine_spot_blocked(pos) {
                continue;
            }
            if let Some(id) = self.place_land_mine_named_with_effects(
                &minefield.mine_template,
                team,
                pos,
                producer,
                effects,
            ) {
                // C++ ClusterMinesBomb is the producer; scoot from impact, not the plane.
                self.apply_land_mine_scoot_with_effects(id, center, pos, effects);
                ids.push(id);
            }
        }
        if !ids.is_empty() {
            self.queue_audio_event(
                AudioEventRequest::new("MineFieldPlaced")
                    .with_position(center)
                    .with_priority(160),
            );
        }
        // C++ GenerateMinefieldBehavior::place_mines dispatches GenerationFX
        // only after every mine placement attempt has completed.
        if let Some(generation_fx) = minefield.generation_fx {
            if let Some(source_object) = source_object {
                let _ = self.dispatch_fx_list_at_host_object_with_effects(
                    &generation_fx,
                    source_object,
                    None,
                    effects,
                );
            } else {
                let _ = self.dispatch_fx_list_at_host_position_with_effects(
                    &generation_fx,
                    center,
                    effects,
                );
            }
        }
        ids
    }
}

#[cfg(all(test, feature = "game_client"))]
mod tests {
    use super::*;
    use crate::game_logic::{NativeObjectRetirement, NativeSlaveSource, NativeViewEffects};
    use game_engine::common::ini::ini_fx_list::{FXList, FXNugget};
    use glam::Vec3 as Coord3D;
    use parking_lot::Mutex;
    use std::sync::Arc;

    struct OrderedView {
        events: Arc<Mutex<Vec<&'static str>>>,
        particles: game_client::effects::particle_manager::ParticleSystemManager,
    }

    impl OrderedView {
        fn new(events: Arc<Mutex<Vec<&'static str>>>) -> Self {
            let mut particles =
                game_client::effects::particle_manager::ParticleSystemManager::new();
            particles.new_template("ClusterFxParticle".into());
            Self { events, particles }
        }
    }

    impl NativeViewEffects for OrderedView {
        fn local_player_id(&self) -> u32 {
            1
        }
        fn sample_slave(
            &mut self,
            _: &NativeSlaveSource,
            _: &str,
        ) -> crate::presentation_frame::camera::build::SlaveCameraSample {
            crate::presentation_frame::camera::build::SlaveCameraSample::MissingObject
        }
        fn retire_physical_object_drawable(
            &mut self,
            _: &NativeObjectRetirement<'_>,
        ) -> Result<(), String> {
            Ok(())
        }
        fn host_epoch(&self) -> u64 {
            1
        }
        fn admit_factory_drawable(
            &mut self,
            _: crate::game_logic::NativeFactoryDrawableSource,
            _: game_client::core::game_client::NativeDrawableBirthContext,
            _: &mut game_engine::common::thing::module_factory::ModuleFactory,
        ) -> Result<(), String> {
            self.events.lock().push("mine");
            Ok(())
        }
        fn particle_systems_mut(
            &mut self,
        ) -> Option<&mut game_client::effects::particle_manager::ParticleSystemManager> {
            Some(&mut self.particles)
        }
    
    fn body_visual_changed(
        &mut self,
        _: &crate::game_logic::NativeBodyVisualChange,
        _: Option<&mut dyn game_client::drawable::drawable::NativeAmbientAudio>,
    ) -> Result<bool, String> {
        Ok(false)
    }
}

    struct OrderedAudio(Arc<Mutex<Vec<&'static str>>>);
    impl crate::game_logic::NativeAudioEffects for OrderedAudio {
        fn add_audio_event(
            &mut self,
            _: &game_engine::common::audio::AudioEventRts,
            _: &game_engine::common::audio::AudioSubmissionLocality,
        ) {
        }
        fn submit_fx_sound(
            &mut self,
            name: &str,
            position: Option<&Coord3D>,
            player: Option<i32>,
            _: &game_engine::common::audio::AudioSubmissionLocality,
            _: &mut dyn game_engine::common::audio::audio_event_rts::AudioEventSelection,
            _: &game_engine::common::audio::script_policy::ScriptAudioPolicy,
        ) -> Result<(), String> {
            assert_eq!(name, "ClusterGenerationFxSound");
            assert_eq!(player, Some(1), "object-source FX carries its owner");
            assert_eq!(
                position,
                Some(&Coord3D::new(200.0, 200.0, 3.0)),
                "object-source FX uses the generating bomb pose"
            );
            self.0.lock().push("fx");
            Ok(())
        }
    }

    #[test]
    fn receiving_generation_fx_runs_after_mine_factory_callbacks() {
        let mut world = GameLogic::new();
        world.clear_all_players();
        world.add_player(crate::game_logic::Player::new(
            1,
            Team::China,
            "receiver",
            true,
        ));
        {
            let mut shroud = world
                .world_services
                .shroud()
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            shroud.init_shroud_grid(256.0, 256.0);
            shroud.reveal_map_for_player_permanently(1).unwrap();
        }
        world.admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "cluster-fx.ini".into(),
                "Object ClusterMinesBomb\nBehavior = GenerateMinefieldBehavior MinefieldTag\n MineName = ReceivingClusterMine\n SmartBorder = Yes\n DistanceAroundObject = 80\n GenerationFX = FX_ReceivingClusterMine\nEnd\nEnd\nObject ReceivingClusterMine\nKindOf = MINE\nBody = ActiveBody BodyTag\nMaxHealth = 50\nInitialHealth = 50\nEnd\nEnd\n".into(),
            )])
            .unwrap(),
        ).unwrap();

        let mut definition = FXList::new("FX_ReceivingClusterMine".into());
        definition.add_nugget(FXNugget::Sound {
            name: "ClusterGenerationFxSound".into(),
        });
        definition.add_nugget(FXNugget::ParticleSystem {
            name: "ClusterFxParticle".into(),
            count: 1,
            offset: (3.0, 1.0, 0.0),
            radius: 0.0.into(),
            height: 0.0.into(),
            initial_delay: (-1.0).into(),
            rotate_x: 0.0,
            rotate_y: 0.0,
            rotate_z: 0.0,
            orient_to_object: true,
            ricochet: false,
            attach_to_object: false,
            create_at_ground_height: false,
            use_callers_radius: false,
        });
        let mut catalog = game_client::fx_list::FXListStore::new();
        catalog.add_fx_list(
            "FX_ReceivingClusterMine".into(),
            game_client::fx_list::FXList::from_definition(&definition),
        );
        world.admit_fx_catalog(catalog);

        let mut bomb = crate::game_logic::ThingTemplate::new("ClusterMinesBomb");
        bomb.set_health(50.0);
        world.templates.insert(bomb.name.clone(), bomb);
        let bomb_id = world
            .create_object_for_player("ClusterMinesBomb", 1, Vec3::new(200.0, 3.0, 200.0))
            .unwrap();
        let expected_transform;
        let (bomb, partition) = world.host_object_and_partition_mut(bomb_id).unwrap();
        bomb.cluster_mines_bomb = true;
        bomb.movement.velocity = Vec3::ZERO;
        bomb.set_orientation_with_partition_owner(0.75, partition);
        expected_transform = glam::Mat3::from_mat4(
            crate::game_logic::host_fx_list_dispatch::host_to_leftover_mat4(
                bomb.get_transform_matrix(),
            ),
        );

        let events = Arc::new(Mutex::new(Vec::new()));
        let mut view = OrderedView::new(events.clone());
        let mut audio = OrderedAudio(events.clone());
        let mut effects = crate::game_logic::ScriptPresentationEffects {
            view: Some(&mut view),
            audio: Some(&mut audio),
            ..Default::default()
};
        world
            .update_cluster_mines_flights_with_effects(&mut effects)
            .unwrap();
        drop(effects);
        let mine_count = world
            .host_objects()
            .registered_values()
            .filter(|object| object.template_name == "ReceivingClusterMine")
            .count();
        assert!(mine_count > 0, "flight impact must create authored mines");
        let events = events.lock();
        assert_eq!(events.last(), Some(&"fx"));
        assert!(
            events[..events.len() - 1]
                .iter()
                .all(|event| *event == "mine")
        );
        assert_eq!(events.len(), mine_count + 1);
        let particle = view
            .particles
            .find_particle_system(1)
            .expect("object FX particle nugget must run");
        assert_eq!(particle.local_transform(), expected_transform);
    }

    #[test]
    fn missing_receiving_mine_template_returns_before_generation_fx() {
        let mut world = GameLogic::new();
        world.admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "cluster-fx-missing-mine.ini".into(),
                "Object ClusterMinesBomb\nBehavior = GenerateMinefieldBehavior MinefieldTag\n MineName = ChinaClusterMine\n SmartBorder = Yes\n DistanceAroundObject = 80\n GenerationFX = FX_ReceivingClusterMine\nEnd\nEnd\n".into(),
            )])
            .unwrap(),
        ).unwrap();

        let mut definition = FXList::new("FX_ReceivingClusterMine".into());
        definition.add_nugget(FXNugget::Sound {
            name: "ClusterGenerationFxSound".into(),
        });
        let mut catalog = game_client::fx_list::FXListStore::new();
        catalog.add_fx_list(
            "FX_ReceivingClusterMine".into(),
            game_client::fx_list::FXList::from_definition(&definition),
        );
        world.admit_fx_catalog(catalog);

        let events = Arc::new(Mutex::new(Vec::new()));
        let mut view = OrderedView::new(events.clone());
        let mut audio = OrderedAudio(events.clone());
        let mut effects = crate::game_logic::ScriptPresentationEffects {
            view: Some(&mut view),
            audio: Some(&mut audio),
            ..Default::default()
};
        let ids = world.place_cluster_mines_unvaried_with_effects(
            Team::China,
            Vec3::new(200., 0., 200.),
            None,
            None,
            &mut effects,
        );
        assert!(ids.is_empty());
        assert!(events.lock().is_empty());
    }

    #[test]
    fn unconfigured_cluster_field_does_not_invent_generation_fx() {
        let mut world = GameLogic::new();
        world.clear_all_players();
        world.add_player(crate::game_logic::Player::new(1, Team::China, "receiver", true));
        {
            let mut shroud = world
                .world_services
                .shroud()
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            shroud.init_shroud_grid(500., 500.);
            shroud.reveal_map_for_player_permanently(1).unwrap();
        }
        let mut definition = FXList::new("WeaponFX_ClusterMineImpact".into());
        definition.add_nugget(FXNugget::Sound {
            name: "ClusterGenerationFxSound".into(),
        });
        let mut catalog = game_client::fx_list::FXListStore::new();
        catalog.add_fx_list(
            "WeaponFX_ClusterMineImpact".into(),
            game_client::fx_list::FXList::from_definition(&definition),
        );
        world.admit_fx_catalog(catalog);

        let events = Arc::new(Mutex::new(Vec::new()));
        let mut view = OrderedView::new(events.clone());
        let mut audio = OrderedAudio(events.clone());
        let mut effects = crate::game_logic::ScriptPresentationEffects {
            view: Some(&mut view),
            audio: Some(&mut audio),
            ..Default::default()
        };
        world.place_cluster_mines_unvaried_with_effects(
            Team::China,
            Vec3::new(200., 0., 200.),
            None,
            None,
            &mut effects,
        );
        assert!(events.lock().iter().all(|event| *event == "mine"));
    }

    #[test]
    fn admitted_none_generation_fx_does_not_invent_the_retail_fx() {
        let mut world = GameLogic::new();
        world.clear_all_players();
        world.add_player(crate::game_logic::Player::new(
            1,
            Team::China,
            "receiver",
            true,
        ));
        {
            let mut shroud = world
                .world_services
                .shroud()
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            shroud.init_shroud_grid(256.0, 256.0);
            shroud.reveal_map_for_player_permanently(1).unwrap();
        }
        world.admit_receiving_module_content(
            crate::assets::ReceivingObjectContent::from_sources([(
                "cluster-fx-none.ini".into(),
                "Object ClusterMinesBomb\nBehavior = GenerateMinefieldBehavior MinefieldTag\n MineName = ChinaClusterMine\n SmartBorder = Yes\n DistanceAroundObject = 80\nEnd\nEnd\nObject ChinaClusterMine\nKindOf = MINE\nBody = ActiveBody BodyTag\nMaxHealth = 50\nInitialHealth = 50\nEnd\nEnd\n".into(),
            )])
            .unwrap(),
        )
        .unwrap();

        let mut definition = FXList::new("WeaponFX_ClusterMineImpact".into());
        definition.add_nugget(FXNugget::Sound {
            name: "ClusterGenerationFxSound".into(),
        });
        let mut catalog = game_client::fx_list::FXListStore::new();
        catalog.add_fx_list(
            "WeaponFX_ClusterMineImpact".into(),
            game_client::fx_list::FXList::from_definition(&definition),
        );
        world.admit_fx_catalog(catalog);

        let events = Arc::new(Mutex::new(Vec::new()));
        let mut view = OrderedView::new(events.clone());
        let mut audio = OrderedAudio(events.clone());
        let mut effects = crate::game_logic::ScriptPresentationEffects {
            view: Some(&mut view),
            audio: Some(&mut audio),
            ..Default::default()
};
        let ids = world.place_cluster_mines_unvaried_with_effects(
            Team::China,
            Vec3::new(200., 0., 200.),
            None,
            None,
            &mut effects,
        );
        assert!(!ids.is_empty());
        let events = events.lock();
        assert_eq!(events.len(), ids.len());
        assert!(events.iter().all(|event| *event == "mine"));
    }
}
