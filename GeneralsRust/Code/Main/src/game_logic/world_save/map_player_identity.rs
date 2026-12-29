//! PlayerList.cpp97–139: neutral0, then exact named sides in declaration order.
//! Admit identity before any default Team or singleton creation callback.
use super::*;
impl GameLogic {
    pub(in crate::game_logic) fn prepared_side_identity_is_complete(&self) -> bool {
        if self.definitions.player_setup.prepared_map_sides.get_num_sides() == 0 {
            return false;
        }
        (0..self.definitions.player_setup.prepared_map_sides.get_num_sides()).all(|index| {
            let Some(side) = self.definitions.player_setup.prepared_map_sides.get_side_info(index) else {
                return false;
            };
            let name = side.get_dict().get_ascii_string(key_player_name());
            self.roster.players
                .values()
                .any(|player| player.script_identity() == Some(name.as_str()))
        })
    }
    pub(in crate::game_logic) fn admit_direct_map_players_from_prepared_sides(
        &mut self,
        general_name: Option<&str>,
    ) -> generals_sim::GameLogicResult<()> {
        let invalid = |reason: &str| generals_sim::GameLogicError::Configuration(reason.into());
        if let Some(error) = self.object_retirement_error() {
            return Err(error);
        }
        if !self.host_objects().registered_is_empty() || self.has_pending_object_removals() {
            return Err(invalid(
                "direct map Player admission requires the retired outgoing Object roster",
            ));
        }
        let rows = (0..self.definitions.player_setup.prepared_map_sides.get_num_sides())
            .map(|index| {
                self.definitions.player_setup.prepared_map_sides
                    .get_side_info(index)
                    .expect("prepared side ordinal")
                    .get_dict()
                    .clone()
            })
            .collect::<Vec<_>>();
        let mut names = std::collections::HashSet::new();
        let mut candidates = Vec::new();
        let mut bindings = Vec::new();
        let mut local = None;
        let mut next = 1u32;
        let mut neutral = Player::new(0, Team::Neutral, "", false);
        if let Some(name) = general_name {
            neutral.general_name = name.to_owned();
        }
        neutral.map_side.role = PlayerSideRole::Neutral;
        neutral.map_side.map_player_name.clear();
        neutral.resources.supplies = 0;
        neutral
            .map_side
            .relations
            .insert(0, game_engine::common::game_common::Relationship::Allies);
        candidates.push(neutral);
        for row in &rows {
            let name = row.get_ascii_string(key_player_name());
            if name.is_empty() {
                continue;
            }
            if !names.insert(name.clone()) {
                return Err(invalid("duplicate authored map playerName"));
            }
            if next as usize >= generals_game_domain::primitives::MAX_PLAYER_COUNT {
                return Err(invalid("authored map exceeds original PlayerList capacity"));
            }
            let faction = row.get_ascii_string(key_player_faction());
            let identity = self
                .player_template_identity_from_name(&faction)
                .ok_or_else(|| {
                    invalid("authored map PlayerFaction has no exact receiving PlayerTemplate")
                })?;
            let team = self
                .resolve_player_template_identity(&identity)
                .as_ref()
                .and_then(PlayerTemplateIdentity::team_for_template)
                .ok_or_else(|| invalid("authored map PlayerTemplate has no supported base side"))?;
            let controller = match self.definitions.player_setup.prepared_player_controllers.for_side(&name) {
                Some(controller) => controller,
                None if !row.get_bool(key_player_is_skirmish()) => {
                    crate::game_logic::player_controllers::ControllerClass::ordinary(
                        row.get_bool(key_player_is_human()),
                    )
                }
                None => {
                    return Err(invalid(
                        "requested skirmish player has no receiving controller definition admission",
                    ));
                }
            };
            let human = controller.human;
            let mut player = Player::new(
                next,
                team,
                &row.get_unicode_string(key_player_display_name()),
                human,
            );
            if let Some(name) = general_name {
                player.general_name = name.to_owned();
            }
            player.apply_map_side_identity_from_dict(row);
            controller.apply(&mut player);
            player.resources.supplies = self.rules.match_rules.skirmish_rules.starting_cash;
            let local_key = game_engine::common::name_key_generator::NameKeyGenerator::name_to_key(
                "multiplayerIsLocal",
            );
            if row.get_bool(local_key) || (local.is_none() && human) {
                local = Some(next)
            }
            bindings.push((next, identity));
            candidates.push(player);
            next += 1;
        }
        let fallback_human = if local.is_none() {
            candidates
                .iter()
                .find(|player| !player.is_reserved_neutral())
                .map(|player| player.id)
        } else {
            None
        };
        // PlayerList::init selects neutral before newGame chooses an authored
        // local/human or the first non-neutral fallback. With no named side,
        // the neutral selection remains active.
        let local = local.or(fallback_human).or(Some(0));
        // Every input identity/template/capacity is resolved before replacing
        // the inert records. No Object or native lifetime is dropped here.
        // PlayerList::newGame clears the OLD TeamFactory before init/new
        // Players. Preserve the old controller records until this teardown.
        {
            let mut factory = self.team_factory.lock().map_err(|_| {
                invalid("receiving TeamFactory is unavailable before Player admission")
            })?;
            for team in factory.instances().snapshot() {
                team.read()
                    .map_err(|_| invalid("receiving Team is unavailable before Player admission"))?
                    .validate_creation_snapshot()
                    .map_err(|reason| invalid(&reason))?;
            }
            let mut catalog_host =
                gamelogic::team::WorldTeamCatalogHost::new(&self.services.world_services);
            factory.reset_with_host(&mut catalog_host);
        }
        self.clear_all_players();
        for mut player in candidates {
            self.roster.players.insert(player.id, player);
        }
        self.select_local_player(local);
        for (id, identity) in bindings {
            if !self.bind_player_template_identity(id, identity) {
                return Err(invalid(
                    "prepared receiving PlayerTemplate changed during map admission",
                ));
            }
        }
        // Existing implementation owns handicap/color/deposit/relationship
        // order; invoke it ONCE, after template initialization, not before it.
        self.apply_host_players_from_side_dicts(&rows, true, general_name);
        if let Some(id) = fallback_human {
            self.roster.players
                .get_mut(&id)
                .expect("admitted fallback human")
                .is_human = true;
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mounted_md_usa01_installs_ordinary_ai_and_runs_its_first_player_phase() {
        crate::game_logic::game_logic::pose_owner_tests::isolated_at(
            module_path!(),
            "mounted_md_usa01_installs_ordinary_ai_and_runs_its_first_player_phase",
            || {
                let definitions =
                    crate::parallel_harness::RetailWorldDefinitions::load_for_verification()
                        .expect("mounted Zero Hour startup definitions");
                // The map comes out of the mounted game archives.
                let mut world = definitions.new_mounted_world().unwrap();
                world
                    .with_own_services_mut(|world| definitions.admit(world))
                    .unwrap();
                world
                    .start_new_game_in_campaign_session(GameMode::SinglePlayer, true, false)
                    .unwrap();
                let frame_at_admission = world.getFrame();
                assert!(world.load_map("Maps/MD_USA01/MD_USA01.map"));
                assert!(world.has_campaign_session());
                let id_of = |name| {
                    world
                        .get_players()
                        .iter()
                        .find(|(_, player)| player.script_identity() == Some(name))
                        .map(|(&id, _)| id)
                        .expect("stock campaign side")
                };
                let owner = id_of("INTRO_Euro_Base");
                let human = id_of("The_Player");
                assert_ne!(human, 0, "slot zero is neutral");
                assert_eq!(world.local_player_id(), Some(human));
                let civilian = id_of("PlyrCivilian");
                let player = world.get_player(owner).unwrap();
                assert!(!player.is_human && !player.map_side.is_skirmish_ai);
                assert!(world.is_host_ai_active(owner));
                assert!(world.is_host_ai_active(civilian));
                assert!(!world.is_host_ai_active(0));
                assert!(!world.is_host_ai_active(human));
                assert!(player.can_build_base);
                assert!(!player.can_build_units);
                assert!(player.map_side.build_list.is_empty());

                let ai = &world.behavior.ai_manager.ai_players[&owner];
                let initial = ai.ordinary_timing.expect("ordinary controller timing");
                assert!(!initial.ready_to_build_structure && !initial.ready_to_build_team);
                assert_eq!((initial.structure_timer, initial.team_timer), (2, 2));
                assert_eq!((initial.build_delay, initial.team_delay), (0, 0));
                assert_eq!(initial.frame_last_building_built, frame_at_admission as i32);
                assert_eq!(
                    initial.team_seconds,
                    world.definitions.map_definitions.ai_definitions.data().team_seconds as i32
                );
                let factory_ids = world
                    .host_objects()
                    .registered_values()
                    .rev()
                    .filter(|object| {
                        object.owner_player_id == Some(owner)
                            && matches!(
                                object.identity.template_name.as_str(),
                                "AmericaBarracks" | "AmericaCommandCenter",
                            )
                    })
                    .map(|object| object.id)
                    .collect::<Vec<_>>();
                assert_eq!(factory_ids.len(), 2);
                assert_eq!(
                    ai.building_queue
                        .iter()
                        .filter(|pad| {
                            matches!(
                                pad.template_name.as_str(),
                                "AmericaBarracks" | "AmericaCommandCenter",
                            )
                        })
                        .map(|pad| pad.object_id.unwrap())
                        .collect::<Vec<_>>(),
                    factory_ids,
                );
                assert!(
                    ai.building_queue.iter().all(|pad| {
                        pad.object_id.is_some() && pad.is_built && pad.max_rebuilds == 0
                    })
                );

                // The native logic loop calls this same pathfinding and PlayerList
                // phase. Drive it before mission actions change build permissions.
                world
                    .with_own_services_mut(|world| {
                        world.update_match_ai_with_effects(&mut Default::default())
                    })
                    .unwrap();
                let ai = &world.behavior.ai_manager.ai_players[&owner];
                let after = ai.ordinary_timing.unwrap();
                assert_eq!(after.structure_timer, 1);
                assert_eq!(after.build_delay, 60);
                assert!(!after.ready_to_build_structure && !after.ready_to_build_team);
                assert_eq!((after.team_timer, after.team_delay), (2, 0));
                assert_eq!(
                    after.frame_last_building_built,
                    initial.frame_last_building_built
                );
                assert_eq!(ai.activity_count, 0);
            },
        );
    }

    fn row(name: &str, human: bool, money: i32) -> Dict {
        let mut row = Dict::new();
        row.set_ascii_string(key_player_name(), name);
        row.set_ascii_string(key_player_faction(), "FactionAmerica");
        row.set_unicode_string(key_player_display_name(), "Shared Display");
        row.set_bool(key_player_is_human(), human);
        row.set_int(key_player_start_money(), money);
        row
    }
    #[cfg(feature = "game_client")]
    #[test]
    fn map_player_initialization_uses_receiving_text_before_team_creation() {
        crate::game_logic::game_logic::pose_owner_tests::isolated_at(
            module_path!(),
            "map_player_initialization_uses_receiving_text_before_team_creation",
            || {
                use std::sync::Arc;
                crate::skirmish_config::lobby_definition_tests::admit_slot_definitions();
                let root = tempfile::tempdir().unwrap();
                let alpha = root.path().join("alpha");
                let beta = root.path().join("beta");
                std::fs::create_dir_all(&alpha).unwrap();
                std::fs::create_dir_all(&beta).unwrap();
                std::fs::write(alpha.join("map.str"), "SCIENCE:GeneralName\n\"Alpha General\"\nEND\n").unwrap();
                std::fs::write(beta.join("map.str"), "SCIENCE:GeneralName\n\"Beta General\"\nEND\n").unwrap();
                let mut client_a = game_client::core::GameClient::new().unwrap();
                let mut client_b = game_client::core::GameClient::new().unwrap();
                client_a.admit_map_text(&alpha.join("map.map"));
                client_b.admit_map_text(&beta.join("map.map"));
                let name_a = client_a.game_text_store().write().unwrap().fetch_owned("SCIENCE:GeneralName");
                let name_b = client_b.game_text_store().write().unwrap().fetch_owned("SCIENCE:GeneralName");
                let mut a = GameLogic::new();
                let mut b = GameLogic::new();
                for world in [&mut a, &mut b] {
                    world.with_own_services_mut(|world| {
                        world.definitions.player_setup.prepared_map_sides.add_side(&row("Owner", true, 0));
                        world.definitions.player_setup.prepared_map_sides.add_side(&row("", false, 0));
                    });
                }
                let foreign = Arc::clone(&b.services.world_services);
                gamelogic::system::engine_stores::with_world_services(&foreign, || {
                    a.with_own_services_mut(|world| {
                        world.admit_direct_map_players_from_prepared_sides(Some(&name_a)).unwrap();
                    });
                    b.with_own_services_mut(|world| {
                        world.admit_direct_map_players_from_prepared_sides(Some(&name_b)).unwrap();
                    });
                    assert_eq!(a.get_player(0).unwrap().general_name, "Alpha General");
                    assert_eq!(a.get_player(1).unwrap().general_name, "Alpha General");
                    assert_eq!(b.get_player(0).unwrap().general_name, "Beta General");
                    assert_eq!(b.get_player(1).unwrap().general_name, "Beta General");
                    a.with_own_services_mut(|world| world.ensure_host_default_team(1));
                    assert_eq!(a.get_player(1).unwrap().general_name, "Alpha General");
                    let mut lobby = GameLogic::new();
                    lobby.prepare_native_command_mode(GameMode::Skirmish);
                    let mut existing = Player::new(9, Team::USA, "Lobby", true)
                        .with_script_identity("Lobby");
                    existing.general_name = name_a.clone();
                    lobby.add_player(existing);
                    lobby.with_own_services_mut(|world| {
                        let mut civilian = row("Civilian", false, 0);
                        civilian.set_ascii_string(key_player_faction(), "FactionCivilian");
                        world.sync_legacy_sides_list_from_dicts(
                            &[civilian, row("", false, 0)], &[], &[], &[], Some(&name_a),
                        );
                    });
                    assert!(lobby.get_players().values().any(|player|
                        player.script_identity() == Some("Civilian")
                            && player.general_name == "Alpha General"
                    ));
                    assert!(lobby.get_players().values().any(|player|
                        player.is_reserved_neutral() && player.general_name == "Alpha General"
                    ));
                });
            },
        );
    }

    #[test]
    fn prepared_authored_rows_admit_exact_players_before_teams_with_neutral_last_and_human_fallback()
     {
        crate::game_logic::game_logic::pose_owner_tests::isolated_at(
            module_path!(),
            "prepared_authored_rows_admit_exact_players_before_teams_with_neutral_last_and_human_fallback",
            || {
                crate::skirmish_config::lobby_definition_tests::admit_slot_definitions();
                let mut owner = GameLogic::new();
                owner.set_session_starting_cash(10_000);
                let peer = GameLogic::new();
                for row in [
                    row("FirstAuthored", false, 41),
                    row("SecondAuthored", false, 73),
                    row("", false, 0),
                ] {
                    owner.definitions.player_setup.prepared_map_sides.add_side(&row);
                }
                owner
                    .admit_direct_map_players_from_prepared_sides(None)
                    .unwrap();
                assert!(owner.prepared_side_identity_is_complete());
                assert_eq!(owner.host_player_id_for_side_index(0), Some(1));
                assert_eq!(owner.host_player_id_for_side_index(1), Some(2));
                assert_eq!(owner.host_player_id_for_side_index(2), Some(0));
                assert_eq!(
                    owner.get_player(1).unwrap().script_identity(),
                    Some("FirstAuthored")
                );
                assert_eq!(
                    owner.get_player(2).unwrap().script_identity(),
                    Some("SecondAuthored")
                );
                assert!(owner.get_player(1).unwrap().is_human);
                assert!(owner.is_local_player(1));
                assert!(!owner.get_player(2).unwrap().is_human);
                assert!(!owner.is_local_player(2));
                assert_eq!(owner.get_player(1).unwrap().resources.supplies, 10_041);
                assert_eq!(owner.get_player(2).unwrap().resources.supplies, 10_073);
                let neutral = owner.get_player(0).unwrap();
                assert_eq!(neutral.script_identity(), Some(""));
                assert_eq!(neutral.map_side.map_player_name, "");
                assert_eq!(
                    neutral.map_side.relations.get(&0),
                    Some(&game_engine::common::game_common::Relationship::Allies)
                );
                assert_eq!(neutral.resources.supplies, 0);
                owner.ensure_host_default_team(1);
                owner.ensure_host_default_team(2);
                let factory = owner.team_factory.lock().unwrap();
                for (id, name) in [(1, "teamFirstAuthored"), (2, "teamSecondAuthored")] {
                    let teams = factory.instances().snapshot_for_prototype(name);
                    assert_eq!(teams.len(), 1);
                    assert_eq!(
                        teams[0].read().unwrap().get_controlling_player_id(),
                        Some(id)
                    );
                }
                assert!(factory.find_team_prototype("teamRustPlayer1").is_none());
                assert!(peer.get_players().is_empty());
            },
        );
    }
    #[test]
    fn explicit_map_local_overrides_first_human_without_changing_second_player_type() {
        crate::game_logic::game_logic::pose_owner_tests::isolated_at(
            module_path!(),
            "explicit_map_local_overrides_first_human_without_changing_second_player_type",
            || {
                crate::skirmish_config::lobby_definition_tests::admit_slot_definitions();
                let mut owner = GameLogic::new();
                let first = row("FirstAuthored", true, 0);
                let mut second = row("SecondAuthored", false, 0);
                second.set_bool(
                    game_engine::common::name_key_generator::NameKeyGenerator::name_to_key(
                        "multiplayerIsLocal",
                    ),
                    true,
                );
                for row in [first, second, row("", false, 0)] {
                    owner.definitions.player_setup.prepared_map_sides.add_side(&row);
                }
                owner
                    .admit_direct_map_players_from_prepared_sides(None)
                    .unwrap();
                assert!(!owner.is_local_player(1));
                assert!(owner.get_player(1).unwrap().is_human);
                assert!(owner.is_local_player(2));
                assert!(!owner.get_player(2).unwrap().is_human);
            },
        );
    }
}

#[cfg(test)]
mod reordered_civilian_tests {
    use super::*;
    #[test]
    fn retry_reordered_authored_civilians_retires_old_default_teams_before_player_reinitialization()
    {
        crate::game_logic::game_logic::pose_owner_tests::isolated_at(
            module_path!(),
            "retry_reordered_authored_civilians_retires_old_default_teams_before_player_reinitialization",
            || {
                crate::skirmish_config::lobby_definition_tests::admit_slot_definitions();
                let mut owner = GameLogic::new();
                owner.set_session_starting_cash(10_000);
                let peer = GameLogic::new();
                let row = |name: &str, money| {
                    let mut row = Dict::new();
                    row.set_ascii_string(key_player_name(), name);
                    row.set_ascii_string(key_player_faction(), "FactionCivilian");
                    row.set_unicode_string(key_player_display_name(), "Shared Civilian Display");
                    row.set_int(key_player_start_money(), money);
                    row
                };
                for row in [row("CivilianA", 11), row("CivilianB", 22), row("", 0)] {
                    owner.definitions.player_setup.prepared_map_sides.add_side(&row);
                }
                owner
                    .admit_direct_map_players_from_prepared_sides(None)
                    .unwrap();
                assert_eq!(
                    owner.get_player(1).unwrap().script_identity(),
                    Some("CivilianA")
                );
                assert_eq!(
                    owner.get_player(2).unwrap().script_identity(),
                    Some("CivilianB")
                );
                {
                    let factory = owner.team_factory.lock().unwrap();
                    assert_eq!(
                        factory.instances().snapshot_for_prototype("teamCivilianA")[0]
                            .read()
                            .unwrap()
                            .get_controlling_player_id(),
                        Some(1)
                    );
                }
                owner.definitions.player_setup.prepared_map_sides.clear();
                for row in [row("CivilianB", 22), row("CivilianA", 11), row("", 0)] {
                    owner.definitions.player_setup.prepared_map_sides.add_side(&row);
                }
                owner
                    .admit_direct_map_players_from_prepared_sides(None)
                    .unwrap();
                assert_eq!(
                    owner.get_player(1).unwrap().script_identity(),
                    Some("CivilianB")
                );
                assert_eq!(
                    owner.get_player(2).unwrap().script_identity(),
                    Some("CivilianA")
                );
                assert_eq!(owner.get_player(1).unwrap().resources.supplies, 10_022);
                assert_eq!(owner.get_player(2).unwrap().resources.supplies, 10_011);
                let factory = owner.team_factory.lock().unwrap();
                for (name, id) in [("teamCivilianB", 1), ("teamCivilianA", 2)] {
                    let teams = factory.instances().snapshot_for_prototype(name);
                    assert_eq!(teams.len(), 1);
                    assert_eq!(
                        teams[0].read().unwrap().get_controlling_player_id(),
                        Some(id)
                    );
                }
                assert!(peer.get_players().is_empty());
            },
        );
    }
}
