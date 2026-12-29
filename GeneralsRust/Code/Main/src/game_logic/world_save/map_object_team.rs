//! GameLogic.cpp1850–1860 / PlayerList.cpp262–275: validate originalOwner
//! before ThingFactory construction, retaining the exact receiving Team pointer.
use super::*;
use std::sync::{Arc, RwLock, Weak};

/// Receives map-instance properties between factory birth and map completion.
pub(in crate::game_logic) struct MapObjectBirth {
    pub(in crate::game_logic) id: ObjectId,
    actor: Weak<()>,
    team: Arc<RwLock<gamelogic::team::Team>>,
    ordinary_position: Option<Vec3>,
}

impl MapObjectBirth {
    // The original GameLogic keeps a destroyed Object allocated until the
    // destruction queue drains. Check the birth, not health or destroyed flags.
    pub(in crate::game_logic) fn require_current(
        &self,
        world: &GameLogic,
    ) -> generals_sim::GameLogicResult<()> {
        if !world.object_birth_matches(self.id, &self.actor) {
            return Err(generals_sim::GameLogicError::InvalidObject(self.id.0));
        }
        Ok(())
    }

    pub(in crate::game_logic) fn finish(
        self,
        world: &mut GameLogic,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<()> {
        self.require_current(world)?;
        if let Some(position) = self.ordinary_position {
            let layer = world.path_layer_for_point(position);
            world.set_owned_pathfinder_layer(self.id, layer);
            world.with_own_services_mut(|world| {
                world.apply_create_modules_on_build_complete_with_effects_checked(
                    self.id, None, effects,
                )
            })?;
            self.require_current(world)?;
        }

        self.activate_selected_team(world)?;
        if self.ordinary_position.is_some() {
            world.classify_object_path(self.id);
        }
        Ok(())
    }

    /// Original map loop activates the selected Team pointer even if the
    /// ThingFactory redirected the actor to neutral during construction.
    fn activate_selected_team(&self, world: &GameLogic) -> generals_sim::GameLogicResult<()> {
        let id = self
            .team
            .read()
            .map_err(|error| generals_sim::GameLogicError::Threading(error.to_string()))?
            .get_id();
        let current = world
            .team_factory
            .lock()
            .map_err(|error| generals_sim::GameLogicError::Threading(error.to_string()))?
            .instances()
            .find_by_id(id);
        if current.is_none_or(|current| !Arc::ptr_eq(&current, &self.team)) {
            return Err(generals_sim::GameLogicError::Configuration(
                "map Team was retired before activation".into(),
            ));
        }
        self.team
            .write()
            .map_err(|error| generals_sim::GameLogicError::Threading(error.to_string()))?
            .set_active();
        Ok(())
    }
}

impl GameLogic {
    pub(in crate::game_logic) fn create_placed_map_object_with_effects_checked(
        &mut self,
        placed: &crate::game_logic::script_loader::PlacedObject,
        position: Vec3,
        effects: &mut crate::game_logic::ScriptPresentationEffects<'_>,
    ) -> generals_sim::GameLogicResult<Option<MapObjectBirth>> {
        // GameLogic.cpp:640-656 handleNameChange — legacy map-object names are
        // remapped before the template lookup so older maps spawn the intended unit.
        let template = match placed.template.as_str() {
            "AmericaTankLeopard" => "AmericaTankCrusader",
            "AmericaVehicleHumVee" => "AmericaVehicleHumvee",
            other => other,
        };
        // Original prop/decorative/template misses do not run validateTeam.
        // Keep the existing map skip policy before any owned Team effects.
        if Self::should_skip_map_object_template(template)
            && !self
                .definitions.templates
                .keys()
                .any(|name| name.eq_ignore_ascii_case(template))
        {
            return Ok(None);
        }
        if !self.ensure_host_spawn_template(template) {
            return Ok(None);
        }
        if let Some(error) = self.team_creation_error() {
            return Err(error);
        }
        let invalid = |reason: &str| generals_sim::GameLogicError::Configuration(reason.into());
        let key =
            game_engine::common::name_key_generator::NameKeyGenerator::name_to_key("originalOwner");
        if placed
            .properties
            .get_type(key)
            .is_some_and(|kind| kind != game_engine::common::dict::DictType::AsciiString)
        {
            return Err(invalid(
                "map originalOwner must be an authored ASCII Team name",
            ));
        }
        // The projected team_name/player_id are auxiliary parser conveniences.
        // Only the actual originalOwner Dict selects the original Team pointer.
        let raw = placed.properties.get_ascii_string(key);
        self.require_owned_team_creation_interpreter(&raw, false, None)?;
        let selected = self
            .team_factory
            .lock()
            .map_err(|error| generals_sim::GameLogicError::Threading(error.to_string()))?
            .find_team_with_owned_effects(&raw);
        let (team, actions) = match selected {
            Some(selected) => selected,
            None => {
                let mut neutral = self
                    .roster.players
                    .values()
                    .filter(|player| player.is_reserved_neutral());
                let owner = neutral.next().map(|player| player.id).ok_or_else(|| {
                    invalid(
                        "map validateTeam fallback requires the receiving reserved neutral Player",
                    )
                })?;
                if neutral.next().is_some() {
                    return Err(invalid(
                        "map validateTeam has ambiguous receiving neutral Players",
                    ));
                }
                let identity = self.host_default_team_id(owner).ok_or_else(|| {
                    invalid("receiving neutral Player has no admitted default Team")
                })?;
                let team = self
                    .team_factory
                    .lock()
                    .map_err(|error| generals_sim::GameLogicError::Threading(error.to_string()))?
                    .instances()
                    .find_by_id(identity)
                    .ok_or_else(|| {
                        invalid("receiving neutral default Team identity disappeared")
                    })?;
                (team, Vec::new())
            }
        };
        let identity = team
            .read()
            .map_err(|error| generals_sim::GameLogicError::Threading(error.to_string()))?
            .get_id();
        // Implicit non-singleton creation runs its owned actions BEFORE the
        // incoming Object exists, just as validateTeam -> findTeam in C++.
        self.run_owned_team_creation_actions(&team, actions, None, effects)?;
        let current = self
            .team_factory
            .lock()
            .map_err(|error| generals_sim::GameLogicError::Threading(error.to_string()))?
            .instances()
            .find_by_id(identity);
        if current.is_none_or(|current| !Arc::ptr_eq(&current, &team)) {
            return Err(invalid(
                "map Team was retired during its creation callbacks",
            ));
        }
        let (name, owner) = {
            let team = team
                .read()
                .map_err(|error| generals_sim::GameLogicError::Threading(error.to_string()))?;
            (
                team.get_name().as_str().to_owned(),
                team.get_controlling_player_id(),
            )
        };
        let owner = owner
            .filter(|id| self.roster.players.contains_key(id))
            .ok_or_else(|| invalid("map Team has no admitted receiving controller"))?;
        // Original bridge and wall objects are handled in a separate prepass.
        // Leave their existing admission route until that prepass is ported.
        let bridge_or_wall = self
            .definitions
            .templates
            .get(template)
            .is_some_and(|template| {
                template.receiving_bridge().unwrap_or_else(|| {
                    template.is_kind_of(KindOf::LandmarkBridge)
                        || template.is_kind_of(KindOf::Bridge)
                }) || template.is_kind_of(KindOf::WalkOnTopOfWall)
            });
        use crate::game_logic::game_logic::world_objects::{SpawnTeam, TeamPlacement};
        let placement = if bridge_or_wall {
            TeamPlacement::Immediate(position)
        } else {
            TeamPlacement::Map(position)
        };
        let id = self.place_team_object(
            template,
            owner,
            SpawnTeam::pending(&name, identity),
            placement,
            None,
            effects,
        )?;
        let Some(id) = id else {
            return Ok(None);
        };
        let actor = self
            .host_object(id)
            .ok_or(generals_sim::GameLogicError::InvalidObject(id.0))?;
        Ok(Some(MapObjectBirth {
            id,
            actor: Arc::downgrade(&actor.display.visual_draw_identity_token),
            team,
            ordinary_position: (!bridge_or_wall).then_some(position),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{Player, PlayerSideRole};
    use game_engine::common::{dict::Dict, well_known_keys::*};

    fn fixture_world() -> GameLogic {
        let content = crate::assets::ReceivingObjectContent::from_sources([(
            "map-owner.ini".into(),
            "Object ChinaMapPlant\nKindOf = STRUCTURE\nEnergyProduction = 20\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\nObject MapCompletionFactory\nKindOf = STRUCTURE IMMOBILE\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\nBehavior = SupplyCenterCreate CompletionTag\nEnd\nGeometry = BOX\nGeometryIsSmall = No\nGeometryMajorRadius = 12\nGeometryMinorRadius = 8\nGeometryHeight = 10\nEnd\nObject MapPoweredConsumer\nKindOf = STRUCTURE POWERED\nEnergyProduction = -10\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\nObject MapCallbackWitness\nKindOf = VEHICLE\nBody = ActiveBody BodyTag\nMaxHealth = 100\nInitialHealth = 100\nEnd\nEnd\n".into(),
        )]).unwrap();
        let mut world = GameLogic::new();
        world.admit_receiving_module_content(content).unwrap();
        add_fixture_players(&mut world);
        world
    }

    fn add_fixture_players(world: &mut GameLogic) {
        let mut neutral = Player::new(0, Team::Neutral, "Neutral Label", false);
        neutral.map_side.role = PlayerSideRole::Neutral;
        neutral.map_side.map_player_name.clear();
        world.add_player(neutral);
        world.add_player(
            Player::new(1, Team::USA, "Same Display", true).with_script_identity("MapOne"),
        );
        world.add_player(
            Player::new(2, Team::USA, "Same Display", false).with_script_identity("MapTwo"),
        );
    }
    fn placed(raw: &str) -> crate::game_logic::script_loader::PlacedObject {
        let mut properties = Dict::new();
        properties.set_ascii_string(
            game_engine::common::name_key_generator::NameKeyGenerator::name_to_key("originalOwner"),
            raw,
        );
        crate::game_logic::script_loader::PlacedObject {
            template: "ChinaMapPlant".into(),
            flags: 0,
            name: None,
            position: glam::Vec3::new(0., 0., 0.),
            rotation: None,
            team_name: Some("teamMapOne".into()),
            player_id: Some(1),
            upgrade: None,
            unsellable: None,
            enabled: None,
            powered: None,
            indestructible: None,
            object_weather: None,
            properties,
        }
    }
    fn named(world: &mut GameLogic, scripted: bool) {
        let mut dict = Dict::new();
        dict.set_bool(key_team_executes_actions_on_create(), scripted);
        dict.set_ascii_string(key_team_production_condition(), "MapTeamCreate");
        let (_, effects) = world
            .team_factory
            .lock()
            .unwrap()
            .init_team_owned_with_effects(
                "ExactMapTeam".into(),
                "MapTwo".into(),
                false,
                Some(&dict),
                Some(2),
            )
            .unwrap();
        assert!(effects.is_empty());
    }
    #[test]
    fn authored_map_team_overrides_auxiliary_owner_and_template_faction_without_double_energy() {
        let mut world = fixture_world();
        let peer = fixture_world();
        named(&mut world, false);
        let birth = world
            .create_placed_map_object_with_effects_checked(
                &placed("ExactMapTeam"),
                Vec3::ZERO,
                &mut Default::default(),
            )
            .unwrap()
            .unwrap();
        let id = birth.id;
        let actor = world.host_object(id).unwrap();
        assert_eq!(actor.owner_player_id, Some(2));
        assert_eq!(actor.team, Team::USA);
        assert_eq!(actor.identity.team_instance_name, "ExactMapTeam");
        let team = world
            .team_factory
            .lock()
            .unwrap()
            .instances()
            .find_by_id(actor.identity.team_instance_id.unwrap())
            .unwrap();
        assert_eq!(team.read().unwrap().get_controlling_player_id(), Some(2));
        assert_eq!(team.read().unwrap().get_members(), [id.0]);
        assert!(
            !team.read().unwrap().is_active(),
            "map Team waits for instance properties before activation"
        );
        birth.finish(&mut world, &mut Default::default()).unwrap();
        assert!(team.read().unwrap().is_active());
        assert_eq!(world.get_player(1).unwrap().power_produced, 0);
        assert_eq!(world.get_player(2).unwrap().power_produced, 20);
        assert_eq!(world.get_player(0).unwrap().power_produced, 0);
        assert!(peer.host_object(id).is_none());
        assert_eq!(peer.get_player(2).unwrap().power_produced, 0);
    }
    #[test]
    fn ordinary_map_birth_defers_completion_and_static_path_until_after_properties() {
        let mut world = fixture_world();
        named(&mut world, false);
        let mut map_object = placed("ExactMapTeam");
        map_object.template = "MapCompletionFactory".into();
        map_object.properties.set_int(key_object_initial_health(), 50);
        let position = Vec3::new(45., 0., 55.);
        let cell = world.pathfinding_system.grid.world_to_grid(position);
        let mut effects = Default::default();
        let birth = world
            .create_placed_map_object_with_effects_checked(&map_object, position, &mut effects)
            .unwrap()
            .unwrap();
        let id = birth.id;
        assert_eq!(world.observations.construction.supply_create_center_registers, 0);
        assert!(!world.is_pathfinding_static_blocked(cell.x, cell.y));

        world.apply_update_obj_values_from_map_properties_with_effects(
            id, &map_object.properties, &mut effects,
        ).unwrap();
        assert_eq!(world.host_object(id).unwrap().unit_health_script_percent(), 50);
        birth.finish(&mut world, &mut effects).unwrap();

        assert_eq!(world.observations.construction.supply_create_center_registers, 1);
        assert!(world.is_pathfinding_static_blocked(cell.x, cell.y));
    }

    #[test]
    fn map_birth_cannot_complete_same_id_actor_in_peer_world() {
        let mut world = fixture_world();
        let mut peer = fixture_world();
        named(&mut world, false);
        named(&mut peer, false);
        let mut effects = Default::default();
        let mut map_object = placed("ExactMapTeam");
        map_object.template = "MapCompletionFactory".into();
        let birth = world
            .create_placed_map_object_with_effects_checked(&map_object, Vec3::ZERO, &mut effects)
            .unwrap()
            .unwrap();
        let peer_birth = peer
            .create_placed_map_object_with_effects_checked(&map_object, Vec3::ZERO, &mut effects)
            .unwrap()
            .unwrap();
        let id = birth.id;
        assert_eq!(peer_birth.id, id);

        assert!(matches!(
            birth.finish(&mut peer, &mut effects),
            Err(generals_sim::GameLogicError::InvalidObject(raw_id)) if raw_id == id.0
        ));
        assert_eq!(world.observations.construction.supply_create_center_registers, 0);
        assert_eq!(peer.observations.construction.supply_create_center_registers, 0);
        peer_birth.finish(&mut peer, &mut effects).unwrap();
        assert_eq!(peer.observations.construction.supply_create_center_registers, 1);
    }

    #[test]
    fn map_property_replacement_retains_the_original_birth_until_destruction_drains() {
        use crate::fixture_content::{FixtureObject, admit_fixture_objects};
        use game_engine::common::name_key_generator::NameKeyGenerator;

        const SOURCE: &str = "FakeGLAMapPlacementFixture";
        const REPLACEMENT: &str = "GLAMapPlacementFixture";
        const UPGRADE: &str = "Upgrade_BecomeRealMapPlacementFixture";
        let mut world = GameLogic::new();
        crate::game_logic::host_upgrade_rules::register_test_upgrade(
            &mut world, UPGRADE, "OBJECT", 0, 1,
        );
        admit_fixture_objects(
            &mut world,
            &[
                FixtureObject::new(SOURCE)
                    .kind_of("VEHICLE SELECTABLE")
                    .health(100.0)
                    .walker()
                    .module(format!(
                        "Behavior = ReplaceObjectUpgrade MapReplacement\n TriggeredBy = {UPGRADE}\n ReplaceObject = {REPLACEMENT}\nEnd"
                    )),
                FixtureObject::new(REPLACEMENT)
                    .kind_of("VEHICLE SELECTABLE")
                    .health(100.0)
                    .walker(),
            ],
        );
        add_fixture_players(&mut world);
        named(&mut world, false);
        let mut map_object = placed("ExactMapTeam");
        map_object.template = SOURCE.into();
        map_object.properties.set_ascii_string(
            NameKeyGenerator::name_to_key("objectGrantUpgrade0"),
            UPGRADE,
        );
        let position = Vec3::new(45., 0., 55.);
        let mut effects = Default::default();
        let birth = world
            .create_placed_map_object_with_effects_checked(&map_object, position, &mut effects)
            .unwrap()
            .unwrap();
        let source = birth.id;
        world.apply_update_obj_values_from_map_properties_with_effects(
            source, &map_object.properties, &mut effects,
        ).unwrap();
        assert!(world.host_object(source).unwrap().status.destroyed);
        let replacement = world
            .host_objects()
            .registered_values()
            .find(|object| object.identity.template_name == REPLACEMENT)
            .unwrap()
            .id;
        assert_ne!(replacement, source);
        assert_eq!(world.host_object(replacement).unwrap().owner_player_id, Some(2));

        birth.finish(&mut world, &mut effects).unwrap();
        world.process_destroy_list();
        assert!(world.host_object(source).is_none());
        assert!(world.host_object(replacement).is_some());
    }

    #[test]
    fn unknown_map_team_falls_back_to_actual_reserved_neutral_not_auxiliary_player() {
        let mut world = fixture_world();
        let peer = fixture_world();
        let neutral_team = world.host_default_team_id(0).unwrap();
        let id = world
            .create_placed_map_object_with_effects_checked(
                &placed("UnknownAuthoredTeam"),
                Vec3::ZERO,
                &mut Default::default(),
            )
            .unwrap()
            .unwrap();
        let id = id.id;
        let actor = world.host_object(id).unwrap();
        assert_eq!(actor.owner_player_id, Some(0));
        assert_eq!(actor.team, Team::Neutral);
        assert_eq!(actor.identity.team_instance_name, "team");
        assert_eq!(actor.identity.team_instance_id, Some(neutral_team));
        assert_eq!(world.get_player(0).unwrap().power_produced, 20);
        for id in [1, 2] {
            assert_eq!(world.get_player(id).unwrap().power_produced, 0);
        }
        assert!(
            world
                .team_factory
                .lock()
                .unwrap()
                .find_team_prototype("UnknownAuthoredTeam")
                .is_none()
        );
        assert_eq!(peer.get_player(0).unwrap().power_produced, 0);
    }
    #[test]
    fn implicit_map_team_creation_actions_finish_before_incoming_factory_birth() {
        use generals_sim::scripting::program::{
            Condition, ConditionType, OrCondition, Parameter, ParameterType, Script, ScriptAction,
            ScriptActionType, ScriptList,
        };
        let mut world = fixture_world();
        let peer = fixture_world();
        named(&mut world, true);
        let mut increment = ScriptAction::new(ScriptActionType::IncrementCounter);
        increment
            .add_parameter(Parameter::with_int(ParameterType::Int, 1))
            .unwrap();
        increment
            .add_parameter(Parameter::with_string(
                ParameterType::Counter,
                "MapTeamCreateCount".into(),
            ))
            .unwrap();
        let mut create = ScriptAction::new(ScriptActionType::CreateObject);
        create
            .add_parameter(Parameter::with_string(
                ParameterType::ObjectType,
                "MapCallbackWitness".into(),
            ))
            .unwrap();
        create
            .add_parameter(Parameter::with_string(
                ParameterType::Team,
                "ExactMapTeam".into(),
            ))
            .unwrap();
        create
            .add_parameter(Parameter::with_coord(
                ParameterType::Coord3D,
                glam::Vec3::new(77., 0., 0.),
            ))
            .unwrap();
        create
            .add_parameter(Parameter::with_real(ParameterType::Real, 0.))
            .unwrap();
        increment.next_action = Some(Box::new(create));
        let mut condition = OrCondition::new();
        condition
            .set_first_and_condition(Some(Box::new(Condition::new(ConditionType::ConditionTrue))));
        let mut script = Script::new();
        script.script_name = "MapTeamCreate".into();
        script.is_subroutine = true;
        script.condition = Some(Box::new(condition));
        script.action = Some(Box::new(increment));
        let mut list = ScriptList::new();
        list.append_script(Box::new(script));
        let engine = gamelogic::scripting::engine::ScriptEngine::new_in_published_world().unwrap();
        engine.set_counter("MapTeamCreateCount", 0).unwrap();
        engine
            .set_script_list_for_player(0, Some(Box::new(list)))
            .unwrap();
        world.install_owned_script_engine(engine);
        let parent = world
            .create_placed_map_object_with_effects_checked(
                &placed("ExactMapTeam"),
                Vec3::ZERO,
                &mut Default::default(),
            )
            .unwrap()
            .unwrap();
        let parent = parent.id;
        let child = world
            .host_objects()
            .registered_values()
            .find(|actor| actor.thing().template.name == "MapCallbackWitness")
            .unwrap();
        assert!(
            child.id.0 < parent.0,
            "actual nested constructor completes before incoming Object allocates its ID"
        );
        assert_eq!(child.owner_player_id, Some(2));
        assert_eq!(
            child.identity.team_instance_id,
            world.host_object(parent).unwrap().identity.team_instance_id
        );
        assert_eq!(world.get_player(2).unwrap().power_produced, 20);
        assert_eq!(world.get_player(1).unwrap().power_produced, 0);
        assert_eq!(
            world.with_owned_script_engine(|engine, _| engine
                .get_counter("MapTeamCreateCount")
                .unwrap()
                .value),
            Some(1)
        );
        assert!(peer.host_objects().registered_is_empty());
        assert_eq!(peer.get_player(2).unwrap().power_produced, 0);
    }

    #[test]
    fn inactive_map_controller_redirects_actor_but_map_activates_original_selected_team() {
        for observer in [false, true] {
            let mut world = fixture_world();
            let peer = fixture_world();
            named(&mut world, false);
            if observer {
                world.get_player_mut(2).unwrap().is_observer = true;
            } else {
                world.get_player_mut(2).unwrap().is_alive = false;
            }
            let neutral = world.host_default_team_id(0).unwrap();
            let birth = world
                .create_placed_map_object_with_effects_checked(
                    &placed("ExactMapTeam"),
                    Vec3::ZERO,
                    &mut Default::default(),
                )
                .unwrap()
                .unwrap();
            let id = birth.id;
            let selected = world
                .team_factory
                .lock()
                .unwrap()
                .instances()
                .snapshot_for_prototype("ExactMapTeam")[0]
                .clone();
            let actor = world.host_object(id).unwrap();
            assert_eq!(actor.owner_player_id, Some(0));
            assert_eq!(actor.team, Team::Neutral);
            assert_eq!(actor.identity.team_instance_name, "team");
            assert_eq!(actor.identity.team_instance_id, Some(neutral));
            assert!(!selected.read().unwrap().has_member(id.0));
            assert!(!selected.read().unwrap().is_active());
            birth.finish(&mut world, &mut Default::default()).unwrap();
            assert!(
                selected.read().unwrap().is_active(),
                "GameLogic map loop activates its retained validateTeam pointer, not the redirected actor's Team"
            );
            assert_eq!(world.get_player(0).unwrap().power_produced, 20);
            assert_eq!(world.get_player(2).unwrap().power_produced, 0);
            assert_eq!(peer.get_player(0).unwrap().power_produced, 0);
            assert!(peer.host_object(id).is_none());
        }
    }

    #[test]
    fn ordinary_player_factory_redirects_inactive_owner_without_rejecting_birth() {
        let mut world = fixture_world();
        world.get_player_mut(2).unwrap().is_alive = false;
        let id = world
            .create_object_for_player("ChinaMapPlant", 2, Vec3::ZERO)
            .unwrap();
        let actor = world.host_object(id).unwrap();
        assert_eq!(actor.owner_player_id, Some(0));
        assert_eq!(actor.identity.team_instance_name, "team");
        assert_eq!(world.get_player(0).unwrap().power_produced, 20);
        assert_eq!(world.get_player(2).unwrap().power_produced, 0);
    }

    #[test]
    fn encoded_restore_preserves_existing_dead_owner_instead_of_replaying_birth_redirect() {
        let mut source = fixture_world();
        let actor = source
            .create_object_for_player("ChinaMapPlant", 2, Vec3::ZERO)
            .unwrap();
        let team = source.host_object(actor).unwrap().identity.team_instance_id;
        source.get_player_mut(2).unwrap().is_alive = false;
        let builder = crate::save_load::snapshot::SnapshotBuilder::new();
        let snapshot = builder.create_world_snapshot(&source).unwrap();
        let bytes = generals_save::codec::encode(&snapshot).unwrap();
        let decoded = crate::save_load::snapshot::decode_bincode_world_snapshot(&bytes).unwrap();
        let mut receiving = fixture_world();
        builder
            .restore_from_snapshot(&decoded, &mut receiving)
            .unwrap();
        assert!(!receiving.get_player(2).unwrap().is_alive);
        let restored = receiving.host_object(actor).unwrap();
        assert_eq!(restored.owner_player_id, Some(2));
        assert_eq!(restored.team, Team::USA);
        assert_eq!(restored.identity.team_instance_name, "teamMapTwo");
        assert_eq!(restored.identity.team_instance_id, team);
        assert_eq!(receiving.get_player(0).unwrap().power_produced, 0);
    }
    #[test]
    fn script_create_object_redirects_dead_and_observer_teams_without_restamping_requested_name() {
        use generals_sim::scripting::program::{
            Parameter, ParameterType, ScriptAction, ScriptActionType,
        };
        for observer in [false, true] {
            let mut world = fixture_world();
            let mut peer = fixture_world();
            named(&mut world, false);
            if observer {
                world.get_player_mut(2).unwrap().is_observer = true;
            } else {
                world.get_player_mut(2).unwrap().is_alive = false;
            }
            let peer_id = peer
                .create_object_for_player("ChinaMapPlant", 2, Vec3::ZERO)
                .unwrap();
            let peer_team = peer.host_object(peer_id).unwrap().identity.team_instance_id;
            let neutral = world.host_default_team_id(0).unwrap();
            let mut action = ScriptAction::new(ScriptActionType::CreateObject);
            for parameter in [
                Parameter::with_string(ParameterType::ObjectType, "ChinaMapPlant".into()),
                Parameter::with_string(ParameterType::Team, "ExactMapTeam".into()),
                Parameter::with_coord(
                    ParameterType::Coord3D,
                    glam::Vec3::new(12., 0., 34.),
                ),
                Parameter::with_real(ParameterType::Real, 0.),
            ] {
                action.add_parameter(parameter).unwrap();
            }
            world.install_owned_script_engine(
                gamelogic::scripting::engine::ScriptEngine::new_in_published_world().unwrap(),
            );
            world
                .with_owned_script_engine(|engine, world| {
                    world.execute_script_team_actions_with_effects_checked(
                        world.script_execution_for(engine),
                        &action,
                        None,
                        &mut Default::default(),
                    )
                })
                .unwrap()
                .unwrap();
            let selected = world
                .team_factory
                .lock()
                .unwrap()
                .instances()
                .snapshot_for_prototype("ExactMapTeam")[0]
                .clone();
            assert_eq!(world.host_objects().registered_len(), 1);
            let actor = world.host_objects().registered_values().next().unwrap();
            assert_eq!(actor.id, peer_id, "same-ID peer is independently owned");
            assert_eq!(actor.owner_player_id, Some(0));
            assert_eq!(actor.team, Team::Neutral);
            assert_eq!(actor.identity.team_instance_id, Some(neutral));
            assert_eq!(
                actor.identity.team_instance_name, "team",
                "script action must not overwrite the factory's redirected canonical Team name"
            );
            assert!(!selected.read().unwrap().has_member(actor.id.0));
            assert_eq!(world.get_player(0).unwrap().power_produced, 20);
            assert_eq!(world.get_player(2).unwrap().power_produced, 0);
            let other = peer.host_object(peer_id).unwrap();
            assert_eq!(other.owner_player_id, Some(2));
            assert_eq!(other.identity.team_instance_id, peer_team);
            assert_eq!(other.identity.team_instance_name, "teamMapTwo");
            assert_eq!(peer.get_player(0).unwrap().power_produced, 0);
            assert_eq!(peer.get_player(2).unwrap().power_produced, 20);
            assert!(peer.get_player(2).unwrap().is_alive);
            assert!(!peer.get_player(2).unwrap().is_observer);
        }
    }
    fn assert_transfer_destination_policy(dead: bool, observer: bool) {
        let mut world = fixture_world();
        let mut peer = fixture_world();
        named(&mut world, false);
        let id = world
            .create_object_for_player("ChinaMapPlant", 1, Vec3::ZERO)
            .unwrap();
        let peer_id = peer
            .create_object_for_player("ChinaMapPlant", 1, Vec3::ZERO)
            .unwrap();
        assert_eq!(id, peer_id);
        let old_team = world.host_object(id).unwrap().identity.team_instance_id.unwrap();
        let peer_team = peer.host_object(peer_id).unwrap().identity.team_instance_id;
        let (destination, effects) = world
            .team_factory
            .lock()
            .unwrap()
            .find_team_with_owned_effects("ExactMapTeam")
            .unwrap();
        assert!(effects.is_empty());
        let destination = destination.read().unwrap().get_id();
        world.get_player_mut(2).unwrap().is_alive = !dead;
        world.get_player_mut(2).unwrap().is_observer = observer;
        let inactive = dead || observer;
        let expected_team = if inactive {
            world.host_default_team_id(0).unwrap()
        } else {
            destination
        };
        let expected_owner = if inactive { 0 } else { 2 };
        assert!(world.set_host_object_team(id, destination).unwrap());
        let actor = world.host_object(id).unwrap();
        assert_eq!(actor.owner_player_id, Some(expected_owner));
        assert_eq!(actor.identity.team_instance_id, Some(expected_team));
        assert_eq!(
            actor.identity.team_instance_name,
            if inactive { "team" } else { "ExactMapTeam" }
        );
        assert_eq!(actor.team, if inactive { Team::Neutral } else { Team::USA });
        {
            let factory = world.team_factory.lock().unwrap();
            assert!(
                !factory
                    .instances()
                    .find_by_id(old_team)
                    .unwrap()
                    .read()
                    .unwrap()
                    .has_member(id.0)
            );
            assert!(
                factory
                    .instances()
                    .find_by_id(expected_team)
                    .unwrap()
                    .read()
                    .unwrap()
                    .has_member(id.0)
            );
            if inactive {
                assert!(
                    !factory
                        .instances()
                        .find_by_id(destination)
                        .unwrap()
                        .read()
                        .unwrap()
                        .has_member(id.0)
                );
            }
        }
        assert_eq!(world.get_player(1).unwrap().power_produced, 0);
        assert_eq!(
            world.get_player(0).unwrap().power_produced,
            if inactive { 20 } else { 0 }
        );
        assert_eq!(
            world.get_player(2).unwrap().power_produced,
            if inactive { 0 } else { 20 }
        );
        let other = peer.host_object(peer_id).unwrap();
        assert_eq!(other.owner_player_id, Some(1));
        assert_eq!(other.identity.team_instance_id, peer_team);
        assert_eq!(other.identity.team_instance_name, "teamMapOne");
        assert_eq!(peer.get_player(1).unwrap().power_produced, 20);
        assert_eq!(peer.get_player(0).unwrap().power_produced, 0);
        assert_eq!(peer.get_player(2).unwrap().power_produced, 0);
    }

    #[test]
    fn dead_destination_team_transfer_redirects_to_neutral() {
        assert_transfer_destination_policy(true, false);
    }
    #[test]
    fn living_observer_destination_team_transfer_redirects_to_neutral() {
        assert_transfer_destination_policy(false, true);
    }
    #[test]
    fn active_destination_team_transfer_keeps_exact_selected_instance() {
        assert_transfer_destination_policy(false, false);
    }
    #[test]
    fn ambiguous_reserved_neutral_transfer_rejects_before_membership_or_energy_mutation() {
        let mut world = fixture_world();
        let mut peer = fixture_world();
        named(&mut world, false);
        let id = world
            .create_object_for_player("ChinaMapPlant", 1, Vec3::ZERO)
            .unwrap();
        let peer_id = peer
            .create_object_for_player("ChinaMapPlant", 1, Vec3::ZERO)
            .unwrap();
        assert_eq!(id, peer_id);
        let old_team = world.host_object(id).unwrap().identity.team_instance_id.unwrap();
        let (destination, effects) = world
            .team_factory
            .lock()
            .unwrap()
            .find_team_with_owned_effects("ExactMapTeam")
            .unwrap();
        assert!(effects.is_empty());
        let destination = destination.read().unwrap().get_id();
        let neutral = world.host_default_team_id(0).unwrap();
        world.get_player_mut(2).unwrap().is_alive = false;
        // Deliberately corrupt the already-admitted roster; ordinary admission
        // rejects this duplicate role before publication.
        world.get_player_mut(1).unwrap().map_side.role = PlayerSideRole::Neutral;
        assert!(!world.set_host_object_team(id, destination).unwrap());
        let actor = world.host_object(id).unwrap();
        assert_eq!(actor.owner_player_id, Some(1));
        assert_eq!(actor.team, Team::USA);
        assert_eq!(actor.identity.team_instance_name, "teamMapOne");
        assert_eq!(actor.identity.team_instance_id, Some(old_team));
        {
            let factory = world.team_factory.lock().unwrap();
            assert!(
                factory
                    .instances()
                    .find_by_id(old_team)
                    .unwrap()
                    .read()
                    .unwrap()
                    .has_member(id.0)
            );
            for team in [neutral, destination] {
                assert!(
                    !factory
                        .instances()
                        .find_by_id(team)
                        .unwrap()
                        .read()
                        .unwrap()
                        .has_member(id.0)
                );
            }
        }
        assert_eq!(world.get_player(1).unwrap().power_produced, 20);
        assert_eq!(world.get_player(0).unwrap().power_produced, 0);
        assert_eq!(world.get_player(2).unwrap().power_produced, 0);
        assert_eq!(peer.host_object(peer_id).unwrap().owner_player_id, Some(1));
        assert_eq!(peer.get_player(1).unwrap().power_produced, 20);
        assert_eq!(peer.get_player(0).unwrap().power_produced, 0);
        assert_eq!(peer.get_player(2).unwrap().power_produced, 0);
    }
    #[test]
    fn team_transfer_moves_energy_and_brownout_to_exact_players_before_returning() {
        let mut world = fixture_world();
        let peer = fixture_world();
        let plant = world
            .create_object_for_player("ChinaMapPlant", 1, Vec3::ZERO)
            .unwrap();
        let old_consumer = world
            .create_object_for_player("MapPoweredConsumer", 1, Vec3::ZERO)
            .unwrap();
        let new_consumer = world
            .create_object_for_player("MapPoweredConsumer", 2, Vec3::ZERO)
            .unwrap();
        assert!(
            !world
                .host_object(old_consumer)
                .unwrap()
                .status
                .disabled.underpowered
        );
        assert!(
            world
                .host_object(new_consumer)
                .unwrap()
                .status
                .disabled.underpowered
        );
        let destination = world.host_default_team_id(2).unwrap();
        assert!(world.set_host_object_team(plant, destination).unwrap());
        assert_eq!(world.get_player(1).unwrap().power_produced, 0);
        assert_eq!(world.get_player(2).unwrap().power_produced, 20);
        assert!(
            world
                .host_object(old_consumer)
                .unwrap()
                .status
                .disabled.underpowered
        );
        assert!(
            !world
                .host_object(new_consumer)
                .unwrap()
                .status
                .disabled.underpowered
        );
        assert!(
            world.set_host_object_team(plant, destination).unwrap(),
            "exact Team no-op"
        );
        assert_eq!(world.get_player(1).unwrap().power_produced, 0);
        assert_eq!(world.get_player(2).unwrap().power_produced, 20);
        assert_eq!(peer.get_player(1).unwrap().power_produced, 0);
        assert_eq!(peer.get_player(2).unwrap().power_produced, 0);
        assert!(peer.host_objects().registered_is_empty());
    }

    #[test]
    fn team_transfer_of_scaffold_never_charges_either_player_energy() {
        let mut world = fixture_world();
        let scaffold = world
            .create_object_under_construction_for_player("ChinaMapPlant", 1, Vec3::ZERO, 0.)
            .unwrap().expect("ObjectId");
        let destination = world.host_default_team_id(2).unwrap();
        assert!(world.set_host_object_team(scaffold, destination).unwrap());
        assert_eq!(
            world.host_object(scaffold).unwrap().owner_player_id,
            Some(2)
        );
        assert!(
            world
                .host_object(scaffold)
                .unwrap()
                .status
                .under_construction
        );
        assert_eq!(world.get_player(1).unwrap().power_produced, 0);
        assert_eq!(world.get_player(2).unwrap().power_produced, 0);
    }
}
