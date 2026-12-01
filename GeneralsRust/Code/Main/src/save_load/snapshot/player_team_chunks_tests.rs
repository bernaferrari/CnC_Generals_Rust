//! Pure capsule checks: no fixture-wide mutex, registry reset or publication.
use super::*;
use crate::save_load::SnapshotBuilder;

fn snapshot() -> WorldSnapshot {
    SnapshotBuilder::new()
        .create_world_snapshot(&GameLogic::new())
        .unwrap()
}

fn raw_footer(world: &mut WorldSnapshot, bytes: &[u8]) {
    world.lifecycle_tail.clear();
    for b in bytes {
        world
            .lifecycle_tail
            .extend_from_slice(format!("{b:02x}").as_bytes());
    }
    let length = world.lifecycle_tail.len() as u32;
    world
        .lifecycle_tail
        .extend_from_slice(&length.to_le_bytes());
    world.lifecycle_tail.extend_from_slice(MAGIC);
}

#[test]
fn replace_capsule_preserves_prior_positional_bytes_in_typed_state() {
    let mut world = snapshot();
    world.lifecycle_tail = b"prior FSGM TMAI bytes".to_vec();
    let prefix = world.lifecycle_tail.clone();
    let chunks = PlayerTeamChunks {
        players: Some(PlayersChunkPersist {
            host_starting_cash_source: Some(HostStartingCashSource::GameInfo),
            players: vec![PlayerRuntimePersist {
                player_id: 1,
                sciences: vec!["TMAI".into(), "FSGM".into()],
                ..Default::default()
            }],
            ..Default::default()
        }),
        teams: None,
    };
    bind_chunks_to_world(&mut world, &chunks).unwrap();
    assert_eq!(chunks_from_world(&world).unwrap(), chunks);
    assert_eq!(world.lifecycle_tail, prefix);
    assert!(
        world
            .lifecycle_footers
            .player_team_chunks
            .as_ref()
            .is_some_and(|typed| !typed.payload.is_empty())
    );
    bind_chunks_to_world(&mut world, &PlayerTeamChunks::default()).unwrap();
    assert_eq!(
        chunks_from_world(&world).unwrap(),
        PlayerTeamChunks::default()
    );
    assert_eq!(world.lifecycle_tail, prefix);
}

#[test]
fn capsule_decoder_rejects_trailing_binary_bytes() {
    let mut world = snapshot();
    let mut encoded = bincode_legacy::serialize(&(None::<Vec<u8>>, None::<Vec<u8>>)).unwrap();
    encoded.push(7);
    raw_footer(&mut world, &encoded);
    assert!(chunks_from_world(&world).is_err());
}

#[test]
fn capsule_decoder_rejects_unbounded_length_and_invalid_option_without_allocating() {
    let mut world = snapshot();
    let mut bytes = vec![1];
    bytes.extend_from_slice(&u64::MAX.to_le_bytes());
    raw_footer(&mut world, &bytes);
    assert!(chunks_from_world(&world).is_err());
    raw_footer(&mut world, &[2, 0]);
    assert!(chunks_from_world(&world).is_err());
}

#[test]
fn capsule_decoder_rejects_truncated_footer_and_invalid_hex() {
    let mut world = snapshot();
    for bytes in [
        b"PTSC".as_slice(),
        b"00\xff\xff\xff\xffPTSC",
        b"z0\x02\0\0\0PTSC",
        b"0\x01\0\0\0PTSC",
    ] {
        world.lifecycle_tail = bytes.to_vec();
        assert!(chunks_from_world(&world).is_err(), "{bytes:?}");
    }
}

#[test]
fn rejected_footer_replacement_leaves_snapshot_bytes_unchanged() {
    let mut world = snapshot();
    world.lifecycle_tail = b"PTSC".to_vec();
    let before = world.lifecycle_tail.clone();
    assert!(bind_chunks_to_world(&mut world, &PlayerTeamChunks::default()).is_err());
    assert_eq!(world.lifecycle_tail, before);
}

#[test]
fn snapshot_without_capsule_has_no_implicit_players_or_teams() {
    let mut world = snapshot();
    world.lifecycle_tail = b"unrelated prior metadata".to_vec();
    world.lifecycle_footers.player_team_chunks = None;
    assert_eq!(
        chunks_from_world(&world).unwrap(),
        PlayerTeamChunks::default()
    );
}

#[test]
fn exact_default_team_identity_survives_encoded_restore_and_bad_ids_fail_closed() {
    let mut source = GameLogic::new();
    source.add_player(crate::game_logic::Player::new(
        1,
        crate::game_logic::Team::USA,
        "Local",
        true,
    ));
    let exact = source.host_default_team_id(1).expect("admitted Team");
    let chunks = stamp_from_live(&source).expect("capture owner state");
    let mut capsule = snapshot();
    bind_chunks_to_world(&mut capsule, &chunks).expect("encode capsule");
    let decoded = chunks_from_world(&capsule).expect("decode capsule");
    assert_eq!(
        decoded.players.as_ref().unwrap().players[0].host_default_team_id,
        Some(exact)
    );

    let mut receiving = GameLogic::new();
    receiving.add_player(crate::game_logic::Player::new(
        1,
        crate::game_logic::Team::USA,
        "Local",
        true,
    ));
    apply_pending(&mut receiving, &decoded).expect("restore exact Team binding");
    assert_eq!(receiving.host_default_team_id(1), Some(exact));

    let mut invalid = decoded.clone();
    invalid.players.as_mut().unwrap().players[0].host_default_team_id = Some(u32::MAX);
    let mut receiving = GameLogic::new();
    receiving.add_player(crate::game_logic::Player::new(
        1,
        crate::game_logic::Team::USA,
        "Local",
        true,
    ));
    assert!(apply_pending(&mut receiving, &invalid).is_err());

    let mut legacy = decoded.clone();
    let legacy_row = &mut legacy.players.as_mut().unwrap().players[0];
    legacy_row.source_version = 7;
    legacy_row.host_default_team_id = None;
    let mut receiving = GameLogic::new();
    receiving.add_player(crate::game_logic::Player::new(
        1,
        crate::game_logic::Team::USA,
        "Local",
        true,
    ));
    apply_pending(&mut receiving, &legacy).expect("unique legacy candidate binds");
    assert_eq!(receiving.host_default_team_id(1), Some(exact));

    let mut ambiguous = legacy;
    let duplicate = ambiguous.teams.as_mut().unwrap().teams[0].clone();
    let mut duplicate = duplicate;
    duplicate.team_id = u32::MAX - 1;
    ambiguous.teams.as_mut().unwrap().teams.push(duplicate);
    let mut receiving = GameLogic::new();
    receiving.add_player(crate::game_logic::Player::new(
        1,
        crate::game_logic::Team::USA,
        "Local",
        true,
    ));
    assert!(apply_pending(&mut receiving, &ambiguous).is_err());

    {
        fn neutral(id: u32) -> crate::game_logic::Player {
            let mut player = crate::game_logic::Player::new(
                id,
                crate::game_logic::Team::Neutral,
                "Neutral",
                false,
            );
            player.map_side.role = PlayerSideRole::Neutral;
            player.map_side.map_player_name.clear();
            player
        }

        let builder = SnapshotBuilder::new();
        let mut source = GameLogic::new();
        source.add_player(neutral(0));
        // Deliberately admit the higher player first: restore uses saved
        // prototype identity order, not sorted Player IDs.
        source.add_player(crate::game_logic::Player::new(
            42,
            crate::game_logic::Team::USA,
            "USA",
            false,
        ));
        source.add_player(crate::game_logic::Player::new(
            41,
            crate::game_logic::Team::GLA,
            "GLA",
            true,
        ));
        let source_defaults = [41, 42]
            .into_iter()
            .map(|id| (id, source.host_default_team_id(id).unwrap()))
            .collect::<std::collections::BTreeMap<_, _>>();
        let saved = builder.create_world_snapshot(&source).unwrap();
        let mut receiving = GameLogic::new();
        receiving.add_player(neutral(0));
        builder
            .restore_from_snapshot(&saved, &mut receiving)
            .expect("manually admitted player defaults are reconstructible");
        for id in [41, 42] {
            assert!(receiving.get_player(id).is_some(), "missing player {id}");
            assert_eq!(
                receiving.host_default_team_id(id),
                Some(source_defaults[&id])
            );
        }
        let factory = receiving.team_factory.lock().unwrap();
        for (id, name) in [(41, "teamRustPlayer41"), (42, "teamRustPlayer42")] {
            let prototype = factory.find_team_prototype(name).expect(name);
            assert_eq!(
                factory.admitted_prototype_controller(name),
                Some(Some(id)),
                "default prototype controller for {name}"
            );
            assert!(prototype.get_id() > 0);
        }
    }
}

#[test]
fn complete_roster_requires_exact_unique_map_definitions() {
    let world = GameLogic::new();
    world
        .team_factory
        .lock()
        .unwrap()
        .init_team("Definition".into(), "".into(), false, None)
        .unwrap();
    let chunks = stamp_from_live(&world).unwrap();
    validate_definitions(&world, &chunks).unwrap();
    let mut missing = chunks.clone();
    missing.teams.as_mut().unwrap().prototypes.clear();
    assert!(validate_definitions(&world, &missing).is_err());
    let mut no_id = chunks.clone();
    no_id.teams.as_mut().unwrap().prototypes[0].prototype_id = None;
    assert!(validate_definitions(&world, &no_id).is_err());
    let mut duplicate = chunks.clone();
    let p = duplicate.teams.as_ref().unwrap().prototypes[0].clone();
    duplicate.teams.as_mut().unwrap().prototypes.push(p);
    assert!(validate_definitions(&world, &duplicate).is_err());
    let mut historical = missing;
    historical.teams.as_mut().unwrap().persist_roster = false;
    validate_definitions(&world, &historical).unwrap();
}

#[test]
fn historical_named_relationship_resolves_before_destination_write_borrow() {
    let mut world = GameLogic::new();
    let (self_id, other_id) = {
        let mut factory = world.team_factory.lock().unwrap();
        factory
            .init_team("Self".into(), "".into(), false, None)
            .unwrap();
        factory
            .init_team("Other".into(), "".into(), false, None)
            .unwrap();
        let a = factory
            .create_inactive_team("Self")
            .unwrap()
            .read()
            .unwrap()
            .get_id();
        let b = factory
            .create_inactive_team("Other")
            .unwrap()
            .read()
            .unwrap()
            .get_id();
        (a, b)
    };
    let mut chunks = stamp_from_live(&world).unwrap();
    let saved = chunks.teams.as_mut().unwrap();
    saved.persist_roster = false;
    for team in &mut saved.teams {
        team.members = None;
    }
    let team = saved
        .teams
        .iter_mut()
        .find(|t| t.team_id == self_id)
        .unwrap();
    team.team_relations = vec![
        TeamRelPersist {
            team_name: "Self".into(),
            team_id: 0,
            relationship: 2,
        },
        TeamRelPersist {
            team_name: "Other".into(),
            team_id: 0,
            relationship: 0,
        },
    ];
    apply_pending(&mut world, &chunks).unwrap();
    let factory = world.team_factory.lock().unwrap();
    let team = factory.find_team_by_id(self_id).unwrap();
    let relations = team.read().unwrap().team_relation_override_pairs();
    assert!(relations.contains(&(self_id, game_engine::common::game_common::Relationship::Allies)));
    assert!(relations.contains(&(other_id, game_engine::common::game_common::Relationship::Enemies)));
}

#[test]
fn side_identity_capsule_retains_roles_names_and_unresolved_start() {
    use super::super::player_team_persist::HostSideIdentityPersist;
    let mut world = snapshot();
    let roles = [
        (PlayerSideRole::Participant, "player3"),
        (PlayerSideRole::Neutral, ""),
        (PlayerSideRole::ReplayObserver, "ReplayObserver"),
        (PlayerSideRole::Authored, "PlyrCivilian"),
    ];
    let chunks = PlayerTeamChunks {
        players: Some(PlayersChunkPersist {
            host_starting_cash_source: Some(HostStartingCashSource::GameInfo),
            players: roles
                .into_iter()
                .enumerate()
                .map(|(id, (role, name))| PlayerRuntimePersist {
                    player_id: id as u32,
                    host_alliance_team: Some(-1),
                    host_side_identity: Some(HostSideIdentityPersist {
                        role,
                        authored_name: name.into(),
                        start_position: -1,
                    }),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }),
        teams: None,
    };
    bind_chunks_to_world(&mut world, &chunks).unwrap();
    assert_eq!(chunks_from_world(&world).unwrap(), chunks);
}

#[test]
fn admission_cash_wire_distinguishes_zero_and_old_absence() {
    assert_eq!(
        parse_players_block(&[5, 0, 0]).unwrap().host_starting_cash,
        None
    );
    assert_eq!(
        parse_players_block(&[6, 0, 0, 0])
            .unwrap()
            .host_starting_cash,
        None
    );
    for cash in [0u32, 12_500, u32::MAX] {
        let mut payload = vec![6, 0, 0, 1];
        payload.extend_from_slice(&cash.to_le_bytes());
        assert_eq!(
            parse_players_block(&payload).unwrap().host_starting_cash,
            Some(cash)
        );
    }
}

#[test]
fn default_current_world_has_valid_owned_cash_metadata() {
    let saved = WorldSnapshot::default();
    let chunks = chunks_from_world(&saved).unwrap();
    assert_eq!(
        chunks.players.as_ref().unwrap().host_starting_cash,
        Some(crate::game_logic::Player::DEFAULT_STARTING_MONEY)
    );
    validate_roster(&saved, &chunks).unwrap();
}

#[test]
fn admission_cash_wire_rejects_invalid_presence_truncation_and_trailing_bytes() {
    for payload in [
        &[6, 0, 0, 2][..],
        &[6, 0, 0, 1],
        &[6, 0, 0, 1, 0, 0, 0],
        &[6, 0, 0, 0, 9],
    ] {
        assert!(parse_players_block(payload).is_err(), "{payload:?}");
    }
}

#[test]
fn missing_admission_cash_rejects_empty_world_before_restore_mutation() {
    let builder = SnapshotBuilder::new();
    let mut live = GameLogic::new();
    live.set_session_starting_cash(12_500);
    let mut saved = builder.create_world_snapshot(&GameLogic::new()).unwrap();
    let mut chunks = chunks_from_world(&saved).unwrap();
    chunks.players.as_mut().unwrap().host_starting_cash = None;
    bind_chunks_to_world(&mut saved, &chunks).unwrap();
    assert!(builder.restore_from_snapshot(&saved, &mut live).is_err());
    assert_eq!(live.skirmish_rules().starting_cash, 12_500);
    // Pre-admission-cash v25 envelopes were Rust-only history: rejected too.
    saved.version = 25;
    assert!(builder.restore_from_snapshot(&saved, &mut live).is_err());
    assert_eq!(live.skirmish_rules().starting_cash, 12_500);
}

#[test]
fn admission_capability_rejects_missing_malformed_and_duplicate_identities() {
    let mut source = GameLogic::new();
    source.add_player(crate::game_logic::Player::new(
        0,
        crate::game_logic::Team::USA,
        "Human",
        true,
    ));
    source.add_player(crate::game_logic::Player::new(
        3,
        crate::game_logic::Team::GLA,
        "AI",
        false,
    ));
    let world = SnapshotBuilder::new()
        .create_world_snapshot(&source)
        .unwrap();
    let original = chunks_from_world(&world).unwrap();
    assert!(validate_host_alliances(&world, &original).is_ok());
    for broken in 0..4 {
        let mut chunks = original.clone();
        let rows = &mut chunks.players.as_mut().unwrap().players;
        match broken {
            0 => rows[0].host_side_identity = None,
            1 => {
                let identity = rows[0].host_side_identity.as_mut().unwrap();
                identity.role = PlayerSideRole::ReplayObserver;
                identity.authored_name = "player0".into();
            }
            2 => {
                for row in rows {
                    row.host_side_identity.as_mut().unwrap().authored_name = "same-key".into();
                }
            }
            3 => {
                let identity = rows[0].host_side_identity.as_mut().unwrap();
                identity.role = PlayerSideRole::Neutral;
                identity.authored_name.clear();
            }
            _ => unreachable!(),
        }
        assert!(
            validate_host_alliances(&world, &chunks).is_err(),
            "broken identity case {broken}"
        );
    }
}

#[test]
fn admission_cash_wire_keeps_definition_base_distinct_from_fixed_game_info() {
    for base in [None, Some(0), Some(9_000), Some(u32::MAX)] {
        let mut payload = vec![7, 0, 0, 1];
        payload.extend_from_slice(&17_321u32.to_le_bytes());
        payload.push(u8::from(base.is_some()));
        if let Some(base) = base {
            payload.extend_from_slice(&base.to_le_bytes());
        }
        let parsed = parse_players_block(&payload).unwrap();
        assert_eq!(parsed.host_starting_cash, Some(17_321));
        assert_eq!(
            parsed.host_starting_cash_source,
            Some(base.map_or(
                HostStartingCashSource::GameInfo,
                HostStartingCashSource::Definitions
            ))
        );
    }
    assert_eq!(
        parse_players_block(&[6, 0, 0, 0])
            .unwrap()
            .host_starting_cash_source,
        None
    );
}

#[test]
fn admission_cash_wire_rejects_missing_or_invalid_definition_source() {
    for suffix in [vec![], vec![2], vec![1], vec![1, 0, 0, 0], vec![0, 9]] {
        let mut payload = vec![7, 0, 0, 1];
        payload.extend_from_slice(&17_321u32.to_le_bytes());
        payload.extend_from_slice(&suffix);
        assert!(parse_players_block(&payload).is_err(), "{payload:?}");
    }
}

#[test]
fn current_envelope_rejects_historical_players_without_cash_source() {
    let mut payload = vec![6, 0, 0, 1];
    payload.extend_from_slice(&17_321u32.to_le_bytes());
    let chunks = PlayerTeamChunks {
        players: Some(parse_players_block(&payload).unwrap()),
        teams: None,
    };
    let mut saved = WorldSnapshot::default();
    assert!(validate_host_alliances(&saved, &chunks).is_err());
    saved.version = 26;
    validate_host_alliances(&saved, &chunks).unwrap();
}
