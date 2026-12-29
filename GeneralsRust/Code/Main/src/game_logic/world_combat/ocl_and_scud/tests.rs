//! Host OCL execution tests.

use super::*;
use crate::game_logic::ThingTemplate;

#[test]
fn receiving_ocl_puts_a_child_in_its_new_parachute_before_setting_the_final_pose() {
    use crate::assets::pristine_bones::{PristineBoneAssets, PristineBoneSource};
    use crate::game_logic::{Player, ScriptPresentationEffects};
    use game_engine::common::random_value::SessionRandom;
    use generals_sim::object_creation_list::ObjectCreationNugget;

    struct NoBones;
    impl PristineBoneAssets for NoBones {
        fn pristine_bones_for_draws(
            &self,
            _: &PristineBoneSource<'_>,
            _: &str,
            _: i32,
            _: usize,
        ) -> Result<Vec<glam::Mat4>, String> {
            Ok(Vec::new())
        }
    }

    const OCL: &str = "ContainedEjection";
    let origin = Vec3::new(12.0, 40.0, 30.0);
    let fixture = |mask: &str, container: &str| {
        let mut world = GameLogic::new();
        world
            .admit_object_ini_sources([(
                "ocl-parachute.ini".into(),
                format!(
                    "Object Source
 KindOf = VEHICLE
End
Object Canopy
 KindOf = PARACHUTE
 Behavior = ParachuteContain Chute
  AllowInsideKindOf = {mask}
  PitchRateMax = 0
  RollRateMax = 0
 End
 Behavior = PhysicsBehavior Physics
  Mass = 10
 End
End
Object Rider
 KindOf = INFANTRY
 Behavior = PhysicsBehavior Physics
  Mass = 5
 End
End"
                ),
            )])
            .unwrap();
        world
            .admit_object_creation_list_sources([format!(
                "ObjectCreationList {OCL}
 CreateObject
  ObjectNames = Rider
  PutInContainer = {container}
  Count = 2
  IgnorePrimaryObstacle = Yes
  RequiresLivePlayer = Yes
  Disposition = RANDOM_FORCE
  MinForceMagnitude = 10
  MaxForceMagnitude = 12
  MinForcePitch = 50
  MaxForcePitch = 60
  SpinRate = 0
  Offset = X:1 Y:2 Z:3
 End
End"
            )])
            .unwrap();
        world.add_player(Player::new(1, Team::USA, "Player", true).with_script_identity("Player"));
        let source = world.create_object_for_player("Source", 1, origin).unwrap();
        (world, source)
    };

    let (mut owner, source) = fixture("INFANTRY", "Canopy");
    let (mut peer, peer_source) = fixture("VEHICLE", "Canopy");
    assert_eq!(source, peer_source);
    let random = SessionRandom::from_state(owner.timing.logic_random.snapshot());
    let list = owner.object_creation_list_definition(OCL).unwrap();
    let ObjectCreationNugget::Generic(nugget) = &list.nuggets()[0] else {
        panic!("expected a generic OCL nugget");
    };
    let execute = |world: &mut GameLogic, source| {
        world.execute_receiving_object_ocl_with_births(
            OCL,
            source,
            None,
            &mut ScriptPresentationEffects {
                pristine_bones: Some(&NoBones),
                ..Default::default()
            },
        )
    };
    let result = execute(&mut owner, source);
    assert!(result.error.is_none(), "{:?}", result.error);
    let [(chute, _), (attached, _), (overflow, _)] = result.created.as_slice() else {
        panic!("C++ creates the container first, then both candidate riders");
    };
    assert_eq!(owner.objects[chute].identity.template_name, "Canopy");
    assert_eq!(owner.objects[attached].transit.contained_by, Some(*chute));
    assert!(owner.objects[attached].is_held_disabled());
    assert_eq!(owner.objects[chute].contained_units(), vec![*attached]);
    assert_eq!(owner.objects[overflow].transit.contained_by, None);
    assert!(!owner.objects[overflow].is_held_disabled());
    for id in [chute, attached, overflow] {
        let object = &owner.objects[id];
        assert_eq!(object.work.producer_id, Some(source));
        assert_eq!(object.owner_player_id, Some(1));
        assert_eq!(object.get_position(), origin + Vec3::new(1.0, 3.0, 2.0));
        assert_eq!(object.motion.collision.collision_interaction.ignore_collisions_with, Some(source));
    }
    for id in [attached, overflow, chute] {
        if id != chute {
            random.next_int(0, 0);
        }
        let (force, _) = nugget.draw_flight(|min, max| random.next_real(min, max));
        let object = &owner.objects[id];
        let actual = object.motion.physics.pending_velocity_change * object.physics_get_mass()
            / generals_sim::time::LOGIC_FRAMES_PER_SECOND;
        assert!(actual.abs_diff_eq(Vec3::new(force.x, force.z, force.y), 1.0e-5));
    }
    assert_eq!(owner.timing.logic_random.snapshot(), random.snapshot());

    assert!(!peer.objects.contains_key(chute));
    let peer_result = execute(&mut peer, peer_source);
    assert!(peer_result.error.is_none(), "{:?}", peer_result.error);
    assert_eq!(peer_result.created.len(), 3);
    for (id, _) in peer_result.created {
        assert_eq!(peer.objects[&id].transit.contained_by, None);
        assert!(peer.objects[&id].contained_units().is_empty());
    }

    let (mut missing, missing_source) = fixture("INFANTRY", "Missing");
    let result = execute(&mut missing, missing_source);
    assert!(result.error.is_none(), "{:?}", result.error);
    assert_eq!(result.created.len(), 2);
    for (id, _) in result.created {
        assert_eq!(missing.objects[&id].identity.template_name, "Rider");
        assert_eq!(missing.objects[&id].transit.contained_by, None);
    }
}

#[test]
fn receiving_ocl_requires_an_active_controlling_player_before_drawing_randomness() {
    use crate::game_logic::Player;
    use crate::game_logic::game_logic::PlayerSideRole;
    use game_engine::common::random_value::SessionRandom;

    const LIST: &str = "OCL_ActiveOwner";
    const OWNER: u32 = 7;
    const NEUTRAL: u32 = 0;
    let fixture = |player: Option<(bool, bool)>| {
        let mut world = GameLogic::new();
        for name in ["Source", "Gated", "Ungated"] {
            world
                .definitions.templates
                .insert(name.into(), ThingTemplate::new(name));
        }
        world
            .admit_object_creation_list_sources([format!(
                "ObjectCreationList {LIST}
 CreateObject
  ObjectNames = Gated
  Disposition = LIKE_EXISTING
  RequiresLivePlayer = Yes
 End
 CreateObject
  ObjectNames = Ungated
  Disposition = LIKE_EXISTING
 End
End"
            )])
            .unwrap();
        let source = if let Some((alive, observer)) = player {
            let mut neutral = Player::new(NEUTRAL, Team::Neutral, "", false);
            neutral.map_side.role = PlayerSideRole::Neutral;
            world.add_player(neutral);
            let player = Player::new(OWNER, Team::USA, "Owner", true).with_script_identity("Owner");
            world.add_player(player);
            let source = world
                .create_object_for_player("Source", OWNER, Vec3::ZERO)
                .unwrap();
            // A source created after defeat would already belong to Neutral.
            let player = world.get_player_mut(OWNER).unwrap();
            player.is_alive = alive;
            player.is_observer = observer;
            source
        } else {
            world
                .create_object("Source", Team::Neutral, Vec3::ZERO)
                .unwrap()
        };
        assert_eq!(
            world.objects[&source].owner_player_id,
            player.map(|_| OWNER)
        );
        (world, source)
    };
    let verify = |world: &mut GameLogic, source, expected_names: &[&str], expected_owner| {
        let expected_random = SessionRandom::from_state(world.timing.logic_random.snapshot());
        for _ in expected_names {
            expected_random.next_int(0, 0);
        }

        let outcome = world.execute_receiving_object_ocl_with_births(
            LIST,
            source,
            None,
            &mut Default::default(),
        );
        assert!(outcome.error.is_none());
        let names: Vec<_> = outcome
            .created
            .iter()
            .map(|(id, _)| {
                let child = &world.objects[id];
                assert_eq!(child.work.producer_id, Some(source));
                assert_eq!(child.owner_player_id, expected_owner);
                child.identity.template_name.as_str()
            })
            .collect();
        assert_eq!(names, expected_names);
        assert_eq!(world.timing.logic_random.snapshot(), expected_random.snapshot());
    };

    let (mut active, source) = fixture(Some((true, false)));
    for player in [Some((false, false)), Some((true, true)), None] {
        let (mut peer, peer_source) = fixture(player);
        assert_eq!(source, peer_source);
        verify(&mut active, source, &["Gated", "Ungated"], Some(OWNER));
        verify(
            &mut peer,
            peer_source,
            &["Ungated"],
            player.map(|_| NEUTRAL),
        );
    }
}

#[test]
fn fire_ocl_never_uses_a_foreign_list_or_foreign_object_template() {
    const NAME: &str = "OCL_WeaponOwnerNegativeControl";
    let text = |child: &str| {
        format!(
            "ObjectCreationList {NAME}\n CreateObject\n ObjectNames = {child}\n Count = 1\n End\nEnd\n"
        )
    };
    let foreign = gamelogic::object_creation_list::store::parse_object_creation_lists_from_ini(
        &text("ForeignChild"),
    )
    .unwrap();
    for (name, list) in foreign {
        gamelogic::helpers::TheObjectCreationListStore::register_object_creation_list(&name, list);
    }
    let mut first = GameLogic::new();
    let mut peer = GameLogic::new();
    for world in [&mut first, &mut peer] {
        for name in ["SameSource", "OwnedChild", "ForeignChild"] {
            world
                .definitions.templates
                .insert(name.into(), ThingTemplate::new(name));
        }
    }
    peer.apply_receiving_ocl_overrides(&[text("OwnedChild")])
        .unwrap();
    let first_id = first
        .create_object("SameSource", Team::USA, Vec3::ZERO)
        .unwrap();
    let peer_id = peer
        .create_object("SameSource", Team::USA, Vec3::ZERO)
        .unwrap();
    assert_eq!(first_id, peer_id);
    let execute = |world: &mut GameLogic, id| {
        world.execute_parsed_weapon_ocl_at(
            NAME,
            Some(id),
            Team::USA,
            VeterancyLevel::Rookie,
            0.0,
            Vec3::ZERO,
            Vec3::ZERO,
        ).unwrap()
    };
    assert!(execute(&mut first, first_id).is_empty());
    let children = execute(&mut peer, peer_id);
    assert_eq!(children.len(), 1);
    assert_eq!(peer.objects[&children[0]].identity.template_name, "OwnedChild");
    peer.definitions.templates.remove("OwnedChild");
    assert!(execute(&mut peer, peer_id).is_empty());
}
#[test]
fn receiving_ocl_effects_follow_overlays_and_world_reset() {
    let text = |child: &str| format!(
        "ObjectCreationList SameEffect\n CreateObject\n ObjectNames = {child}\n Count = 1\n End\nEnd\n"
    );
    let mut left = GameLogic::new();
    let mut right = GameLogic::new();
    left.admit_ocl_application_sources(&[text("LeftBase")]).unwrap();
    right.admit_ocl_application_sources(&[text("RightBase")]).unwrap();
    for world in [&mut left, &mut right] {
        for name in ["Source", "LeftBase", "LeftMap", "LeftSolo", "RightBase"] {
            world.definitions.templates.insert(name.into(), ThingTemplate::new(name));
        }
    }
    let source = left.create_object("Source", Team::USA, Vec3::ZERO).unwrap();
    let peer_source = right.create_object("Source", Team::USA, Vec3::ZERO).unwrap();
    assert_eq!(source, peer_source);
    left.apply_receiving_ocl_overrides(&[text("LeftMap"), text("LeftSolo")]).unwrap();
    let execute = |world: &mut GameLogic, id| {
        let ids = world.execute_parsed_weapon_ocl_at(
            "SameEffect", Some(id), Team::USA, VeterancyLevel::Rookie,
            0.0, Vec3::ZERO, Vec3::ZERO,
        ).unwrap();
        assert_eq!(ids.len(), 1);
        world.objects[&ids[0]].identity.template_name.clone()
    };
    assert_eq!(execute(&mut left, source), "LeftSolo");
    assert_eq!(execute(&mut right, peer_source), "RightBase");
    left.reset();
    let source = left.create_object("Source", Team::USA, Vec3::ZERO).unwrap();
    assert_eq!(execute(&mut left, source), "LeftBase");
    assert_eq!(execute(&mut right, peer_source), "RightBase");
}

#[test]
fn retail_fire_field_ocl_creates_the_authored_object_for_the_source_team() {
    // Use the production asset filesystem's configured roots and BIG reader.
    // The compiled source directory and private runtime CWD need not contain
    // any extracted licensed INIs. Parse the owned retail bytes using the
    // existing OCL parser; absence is a genuine admission failure, not a skip.
    let mut assets = crate::assets::archive::ArchiveFileSystem::new();
    assets.init().expect("retail asset filesystem must initialize");
    let bytes = assets
        .open_file_sync("Data/INI/ObjectCreationList.ini")
        .expect("configured retail ObjectCreationList.ini must be readable");
    let text = std::str::from_utf8(&bytes)
        .expect("retail ObjectCreationList.ini must contain valid UTF-8");
    let mut logic = GameLogic::new();
    logic
        .apply_receiving_ocl_overrides(&[text.to_owned()])
        .expect("retail ObjectCreationList.ini must parse");
    logic.definitions.templates.insert(
        "__OclBridgeSource".into(),
        ThingTemplate::new("__OclBridgeSource"),
    );
    // The test supplies the exact existing Object identity; production
    // obtains it from the parsed asset definition before creating it.
    logic.definitions.templates.insert(
        "FireFieldSmall".into(),
        ThingTemplate::new("FireFieldSmall"),
    );
    let source = logic
        .create_object("__OclBridgeSource", Team::China, Vec3::new(10.0, 3.0, 20.0))
        .expect("source object");

    let created = logic.execute_parsed_weapon_ocl_at(
        "OCL_FireFieldSmall",
        Some(source),
        Team::China,
        VeterancyLevel::Veteran,
        0.0,
        Vec3::ZERO,
        Vec3::new(10.0, 3.0, 20.0),
    ).unwrap();

    assert_eq!(created.len(), 1);
    let field = logic.objects.get(&created[0]).expect("created field");
    assert_eq!(field.identity.template_name, "FireFieldSmall");
    assert_eq!(field.team, Team::China);
    assert_eq!(field.work.producer_id, Some(source));
    assert_eq!(field.get_position(), Vec3::new(10.0, 3.0, 20.0));
}

#[test]
fn mixed_ocl_still_creates_supported_nuggets_when_one_needs_physics() {
    // C++ ObjectCreationList.cpp:1524-1534 createInternal runs every nugget.
    // A leftover-physics CreateDebris must not drop the CreateObject spawn.
    let ini = r#"
ObjectCreationList OCL_HostMixedParity
  CreateObject
    ObjectNames = FireFieldSmall
    Count = 1
  End
  CreateDebris
    ModelNames = EXRockChunk
    Count = 1
    Disposition = SEND_IT_FLYING
    ExtraFriction = -0.3
  End
End
"#;
    let mut logic = GameLogic::new();
    logic
        .apply_receiving_ocl_overrides(&[ini.to_owned()])
        .expect("mixed OCL must parse");
    logic.definitions.templates.insert(
        "__OclBridgeSource".into(),
        ThingTemplate::new("__OclBridgeSource"),
    );
    logic.definitions.templates.insert(
        "FireFieldSmall".into(),
        ThingTemplate::new("FireFieldSmall"),
    );
    let source = logic
        .create_object("__OclBridgeSource", Team::China, Vec3::new(4.0, 1.0, 8.0))
        .expect("source object");

    let created = logic.execute_parsed_weapon_ocl_at(
        "OCL_HostMixedParity",
        Some(source),
        Team::China,
        VeterancyLevel::Rookie,
        0.0,
        Vec3::ZERO,
        Vec3::new(4.0, 1.0, 8.0),
    ).unwrap();

    assert_eq!(created.len(), 1);
    let field = logic.objects.get(&created[0]).expect("created field");
    assert_eq!(field.identity.template_name, "FireFieldSmall");
    assert_eq!(field.team, Team::China);
}

/// C++ ObjectCreationList.cpp:1302-1305 — OCL create uses the source
/// controlling player, not `unique_player_id_for_team` (None in 2v2).
#[test]
fn weapon_ocl_create_uses_source_owner_player_id_in_2v2() {
    let ini = r#"
ObjectCreationList OCL_HostOwnerParity
  CreateObject
    ObjectNames = FireFieldSmall
    Count = 1
  End
End
"#;
    let mut logic = GameLogic::new();
    logic
        .apply_receiving_ocl_overrides(&[ini.to_owned()])
        .expect("owner OCL must parse");
    logic.add_player(Player::new(3, Team::China, "ChinaA", true));
    logic.add_player(Player::new(7, Team::China, "ChinaB", false));
    assert_eq!(logic.unique_player_id_for_team(Team::China), None);

    logic.definitions.templates.insert(
        "__OclOwnerSource".into(),
        ThingTemplate::new("__OclOwnerSource"),
    );
    logic.definitions.templates.insert(
        "FireFieldSmall".into(),
        ThingTemplate::new("FireFieldSmall"),
    );
    let source = logic
        .create_object_for_player("__OclOwnerSource", 7, Vec3::new(10.0, 3.0, 20.0))
        .expect("source object");
    assert_eq!(
        logic.objects.get(&source).and_then(|o| o.owner_player_id),
        Some(7)
    );

    let created = logic.execute_parsed_weapon_ocl_at(
        "OCL_HostOwnerParity",
        Some(source),
        Team::China,
        VeterancyLevel::Veteran,
        0.0,
        Vec3::ZERO,
        Vec3::new(10.0, 3.0, 20.0),
    ).unwrap();

    assert_eq!(created.len(), 1);
    let field = logic.objects.get(&created[0]).expect("created field");
    assert_eq!(field.identity.template_name, "FireFieldSmall");
    assert_eq!(field.team, Team::China);
    assert_eq!(field.owner_player_id, Some(7));
    assert_eq!(field.work.producer_id, Some(source));
}

/// C++ ObjectCreationList.cpp:996-1005 — inherit only if isTrainable
/// and transferObjectName with the source script name.
#[test]
fn ocl_inherit_veterancy_only_if_trainable_and_transfers_script_name() {
    let ini = r#"
ObjectCreationList OCL_HostInheritVetParity
  CreateObject
    ObjectNames = OclEjectedPilot
    Count = 1
    InheritsVeterancy = Yes
  End
End
ObjectCreationList OCL_HostInheritFieldParity
  CreateObject
    ObjectNames = FireFieldSmall
    Count = 1
    InheritsVeterancy = Yes
  End
End
"#;
    let mut logic = GameLogic::new();
    logic
        .apply_receiving_ocl_overrides(&[ini.to_owned()])
        .expect("inherit OCL must parse");
    let mut source_tpl = ThingTemplate::new("__OclVetSource");
    source_tpl.veterancy.is_trainable = true;
    logic.definitions.templates.insert("__OclVetSource".into(), source_tpl);

    let mut pilot = ThingTemplate::new("OclEjectedPilot");
    pilot.veterancy.is_trainable = true;
    logic.definitions.templates.insert("OclEjectedPilot".into(), pilot);
    logic.definitions.templates.insert(
        "FireFieldSmall".into(),
        ThingTemplate::new("FireFieldSmall"),
    );

    let source = logic
        .create_object("__OclVetSource", Team::USA, Vec3::new(2.0, 0.0, 4.0))
        .expect("source");
    logic
        .with_object_veterancy_feedback(source, |src, audio, feedback| {
            src.identity.name = "PilotOne".into();
            src.set_min_veterancy_level(VeterancyLevel::Elite, audio, feedback);
        })
        .expect("actual OCL source owner");

    logic.initialize_receiving_named_cache_for_fixture();
    assert_eq!(
        logic.host_object_id_by_script_name("PilotOne"),
        Some(source)
    );
    let created = logic.execute_parsed_weapon_ocl_at(
        "OCL_HostInheritVetParity",
        Some(source),
        Team::USA,
        VeterancyLevel::Elite,
        0.0,
        Vec3::ZERO,
        Vec3::new(2.0, 0.0, 4.0),
    ).unwrap();
    assert_eq!(created.len(), 1);
    let pilot_id = created[0];
    let spawned = logic.objects.get(&pilot_id).expect("pilot");
    assert_eq!(spawned.veterancy.experience.level, VeterancyLevel::Elite);
    assert_eq!(spawned.identity.name, "PilotOne");
    assert_eq!(
        logic.objects.get(&source).map(|o| o.identity.name.as_str()),
        Some("PilotOne"),
        "CPP transferObjectName preserves the donor's field"
    );
    assert_eq!(
        logic.host_object_id_by_script_name("PilotOne"),
        Some(pilot_id)
    );

    let field_src = logic
        .create_object("__OclVetSource", Team::USA, Vec3::new(8.0, 0.0, 4.0))
        .expect("field source");
    logic
        .with_object_veterancy_feedback(field_src, |src, audio, feedback| {
            src.identity.name = "FieldSrc".into();
            src.set_min_veterancy_level(VeterancyLevel::Elite, audio, feedback);
        })
        .expect("actual OCL source owner");
    let created_field = logic.execute_parsed_weapon_ocl_at(
        "OCL_HostInheritFieldParity",
        Some(field_src),
        Team::USA,
        VeterancyLevel::Elite,
        0.0,
        Vec3::ZERO,
        Vec3::new(8.0, 0.0, 4.0),
    ).unwrap();
    assert_eq!(created_field.len(), 1);
    let field = logic.objects.get(&created_field[0]).expect("field");
    assert!(!field.is_trainable());
    assert_eq!(field.veterancy.experience.level, VeterancyLevel::Rookie);
    assert!(field.identity.name.is_empty());
    assert_eq!(
        logic.objects.get(&field_src).map(|o| o.identity.name.as_str()),
        Some("FieldSrc")
    );
}

/// C++ ObjectCreationList.cpp:996-1001 calls the exact
/// `ExperienceTracker::setVeterancyLevel` (ExperienceTracker.cpp:82-95),
/// not setMinVeterancyLevel, after construction/onCreate already seeded the
/// receiving rank (Object.cpp:456, VeterancyGainCreate). The inherited
/// source rank therefore replaces — and may lower — that rank.
#[test]
fn ocl_inherits_veterancy_sets_exact_rank_over_receiving_create_rank() {
    let ini = r#"
ObjectCreationList OCL_Hq60Inherit
  CreateObject
    ObjectNames = Hq60Spawned
    Count = 1
    InheritsVeterancy = Yes
  End
End
"#;
    let mut logic = GameLogic::new();
    logic
        .apply_receiving_ocl_overrides(&[ini.to_owned()])
        .expect("inherit OCL must parse");
    let mut source_tpl = ThingTemplate::new("__Hq60Source");
    source_tpl.veterancy.is_trainable = true;
    logic.definitions.templates.insert("__Hq60Source".into(), source_tpl);
    let mut spawned_tpl = ThingTemplate::new("Hq60Spawned");
    spawned_tpl.veterancy.is_trainable = true;
    spawned_tpl.upgrades.veterancy_gain_creates = vec![crate::game_logic::VeterancyGainCreateMetadata {
        starting_level: VeterancyLevel::Elite,
        science_required: None,
    }];
    logic.definitions.templates.insert("Hq60Spawned".into(), spawned_tpl);
    let source = logic
        .create_object("__Hq60Source", Team::USA, Vec3::new(2.0, 0.0, 4.0))
        .expect("source");

    // C++ VeterancyGainCreate::onCreate only acts for a controlling player.
    logic.add_player(crate::game_logic::Player::new(0, Team::USA, "Hq60Owner", true));
    let baseline = logic
        .create_object_for_player("Hq60Spawned", 0, Vec3::new(20.0, 0.0, 4.0))
        .expect("baseline");
    assert_eq!(
        logic.objects.get(&baseline).unwrap().veterancy.experience.level,
        VeterancyLevel::Elite,
        "fixture: receiving create seeds Elite before OCL inherit"
    );

    for (source_rank, x) in [
        (VeterancyLevel::Veteran, 6.0),
        (VeterancyLevel::Rookie, 10.0),
    ] {
        let created = logic.execute_parsed_weapon_ocl_at(
            "OCL_Hq60Inherit",
            Some(source),
            Team::USA,
            source_rank,
            0.0,
            Vec3::ZERO,
            Vec3::new(x, 0.0, 4.0),
        ).unwrap();
        assert_eq!(created.len(), 1);
        assert_eq!(
            logic.objects.get(&created[0]).unwrap().veterancy.experience.level,
            source_rank,
            "C++ setVeterancyLevel is exact: source {source_rank:?} replaces created Elite"
        );
    }
}

/// C++ HelixContain.cpp:340 — portable gattling fires without host shot.
#[test]
fn overlord_gattling_independent_acquire_not_stacked_primary() {
    use crate::game_logic::{AIState, KindOf, Team};
    let mut logic = GameLogic::new();
    let mut overlord = ThingTemplate::new("ChinaTankOverlord");
    overlord
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(1100.0);
    overlord.transport.contain_module.kind = crate::game_logic::ContainModuleKind::Transport;
    overlord.transport.contain_module.is_overlord_contain = true;
    overlord.transport.contain_module.slots = Some(1);
    overlord.transport.contain_module.passengers_allowed_to_fire = true;
    let mut turret = ThingTemplate::new("AuthoredPortableGun");
    turret.add_kind_of(KindOf::PortableStructure).set_health(100.0);
    logic.definitions.templates.insert(turret.name.clone(), turret);
    logic
        .definitions.templates
        .insert("ChinaTankOverlord".to_string(), overlord);
    let mut enemy = ThingTemplate::new("UsaRanger");
    enemy
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(200.0);
    logic.definitions.templates.insert("UsaRanger".to_string(), enemy);

    let tank = logic
        .create_object("ChinaTankOverlord", Team::China, Vec3::new(0.0, 0.0, 0.0))
        .expect("overlord");
    let turret = logic
        .create_object("AuthoredPortableGun", Team::China, Vec3::ZERO)
        .expect("portable gun");
    logic.attach_overlord_portable_occupant(tank, turret);
    let frame = logic.timing.frame;
    {
        let o = logic.host_object_mut(turret).unwrap();
        o.set_ai_state(AIState::Idle, frame, &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()));
        crate::fixture_content::arm_with_stats(
            o,
            crate::game_logic::Weapon {
                damage: 10.0,
                range: 150.0,
                reload_time: 0.1,
                last_fire_time: -10.0,
                projectile_speed: 0.0, // WeaponSpeed 999999: instant hit
                ..crate::game_logic::Weapon::default()
            },
        );
    }
    let victim = logic
        .create_object("UsaRanger", Team::USA, Vec3::new(20.0, 0.0, 0.0))
        .expect("victim");
    let hp_before = logic.host_object(victim).unwrap().active_body_ledger.health.current;
    logic.set_current_frame(30);
    logic
        .try_transport_passenger_fire_with_effects(
            turret,
            &mut crate::game_logic::ScriptPresentationEffects::default(),
        )
        .expect("transport passenger fire");
    let hp_after = logic.host_object(victim).unwrap().active_body_ledger.health.current;
    let dealt = hp_before - hp_after;
    assert!(
        (dealt - crate::game_logic::host_overlord_addons::OVERLORD_GATTLING_GROUND_DAMAGE).abs()
            < 0.2,
        "independent gattling deals 10 not stacked primary+10, dealt={dealt}"
    );
    assert!(logic.host_object(tank).unwrap().targeting.target.is_none());
}

#[test]
fn fade_in_nugget_spawns_and_starts_drawable_fade() {
    let ini = r#"
ObjectCreationList OCL_HostFadeInParity
  CreateObject
    ObjectNames = FadeDebris
    Count = 1
    FadeIn = Yes
    FadeTime = 1000
  End
End
"#;
    let mut logic = GameLogic::new();
    logic
        .apply_receiving_ocl_overrides(&[ini.to_owned()])
        .expect("fade OCL must parse");
    logic.timing.frame = 40;
    logic.definitions.templates.insert(
        "__OclBridgeSource".into(),
        ThingTemplate::new("__OclBridgeSource"),
    );
    logic
        .definitions.templates
        .insert("FadeDebris".into(), ThingTemplate::new("FadeDebris"));
    let source = logic
        .create_object("__OclBridgeSource", Team::USA, Vec3::new(1.0, 0.0, 1.0))
        .expect("source object");

    let created = logic.execute_parsed_weapon_ocl_at(
        "OCL_HostFadeInParity",
        Some(source),
        Team::USA,
        VeterancyLevel::Rookie,
        0.0,
        Vec3::ZERO,
        Vec3::new(1.0, 0.0, 1.0),
    ).unwrap();
    assert_eq!(created.len(), 1);
    let debris = logic.objects.get(&created[0]).expect("faded debris");
    assert_eq!(
        debris.display.appearance.drawable_fade_mode,
        crate::game_logic::DRAWABLE_FADE_IN
    );
    assert_eq!(debris.display.appearance.drawable_fade_start_frame, 40);
    assert!(debris.display.appearance.drawable_fade_frames > 0);
    assert!((debris.drawable_fade_opacity(40) - 0.0).abs() < 1e-5);
    assert!(debris.drawable_fade_opacity(40 + debris.display.appearance.drawable_fade_frames) > 0.99);
}

/// C++ ObjectCreationUpgrade -> OCL CreateObject
/// ContainInsideSourceObject -> OverlordContain (TransportContain)
/// addToContain. The retail gattling rider must be admitted, and the
/// host_overlord_addons occupant path must reuse it (no double spawn).
#[test]
fn overlord_contain_admits_retail_gattling_ocl_exactly_once() {
    // The retail name also drives the native host_overlord_addons occupant
    // (double-spawn guard); the arbitrary name has only the authored
    // OverlordContain + ObjectCreationUpgrade, so it proves OCL admission.
    for host_name in ["ChinaTankOverlord", "ArbitraryAuthoredContainHost"] {
        overlord_contain_gattling_ocl_case(host_name);
    }
}

fn overlord_contain_gattling_ocl_case(host_name: &str) {
    use crate::game_logic::host_overlord_addons::{
        OCL_OVERLORD_GATTLING, OVERLORD_PAYLOAD_GATTLING, UPGRADE_OVERLORD_GATTLING,
    };
    let mut logic = GameLogic::new();
    logic
            .admit_object_creation_list_sources([format!(
                "ObjectCreationList {OCL_OVERLORD_GATTLING}\nCreateObject\nObjectNames = {OVERLORD_PAYLOAD_GATTLING}\nCount = 1\nContainInsideSourceObject = Yes\nEnd\nEnd"
            )])
            .expect("retail Overlord addon OCL parses");
    logic
            .admit_object_ini_sources([(
                "OverlordPortable.ini".into(),
                format!(
                    "Object {host_name}\n KindOf = VEHICLE SELECTABLE\n Body = ActiveBody Body\n MaxHealth = 1100\n InitialHealth = 1100\n End\n Behavior = OverlordContain Contain\n Slots = 1\n AllowInsideKindOf = PORTABLE_STRUCTURE\n End\n Behavior = ObjectCreationUpgrade Gattling\n TriggeredBy = {UPGRADE_OVERLORD_GATTLING}\n UpgradeObject = {OCL_OVERLORD_GATTLING}\n End\nEnd\nObject {OVERLORD_PAYLOAD_GATTLING}\n KindOf = VEHICLE PORTABLE_STRUCTURE SELECTABLE\n Body = ActiveBody Body\n MaxHealth = 1100\n InitialHealth = 1100\n End\nEnd\n"
                ),
            )])
            .expect("ini");
    let mut ini = game_engine::common::ini::INI::new();
    ini.with_inline_source(
        &format!("Upgrade {UPGRADE_OVERLORD_GATTLING}\nType = OBJECT\nEnd\n"),
        |ini| {
            ini.read_line()?;
            logic.definitions.map_definitions.upgrade_definitions.parse_upgrade_definition(ini)
        },
    )
    .expect("object upgrade definition should admit");
    logic.roster.players.insert(
        1,
        crate::game_logic::Player::new(1, Team::China, "Owner", true),
    );
    let overlord = logic
        .create_object_for_player(host_name, 1, Vec3::ZERO)
        .expect("overlord");
    logic.apply_upgrade_to_object(overlord, UPGRADE_OVERLORD_GATTLING);

    let all: Vec<_> = logic
        .host_objects()
        .registered_values()
        .filter(|object| object.identity.template_name == OVERLORD_PAYLOAD_GATTLING)
        .map(|object| (object.id, object.status.destroyed, object.transit.contained_by))
        .collect();
    assert_eq!(
        all.len(),
        1,
        "{host_name}: exactly one gattling payload: {all:?}"
    );
    let (payload, destroyed, contained_by) = all[0];
    assert!(!destroyed);
    assert_eq!(contained_by, Some(overlord));
    assert_eq!(
        logic
            .host_object(overlord)
            .unwrap()
            .transit.passengers.overlord_portable_occupant,
        Some(payload)
    );
}

#[test]
fn authored_helix_creation_uses_payload_and_weapon_not_carrier_name() {
    use crate::save_load::snapshot::{
        SnapshotBuilder, WorldSnapshot, apply_world_lifecycle,
    };
    let authored = "Object CustomAirCarrier\n\
         KindOf = VEHICLE AIRCRAFT\n\
         WeaponSet\n Conditions = None\n Weapon = PRIMARY HelixMinigunWeapon\n End\n\
         Behavior = HelixContain Cargo\n Slots = 2\n AllowInsideKindOf = INFANTRY\n\
         PayloadTemplateName = CustomPortableGun\n PayloadTemplateName = CustomPassenger CustomPassenger\n End\nEnd\n\
         Object CustomPortableGun\n KindOf = VEHICLE PORTABLE_STRUCTURE\n End\n\
         Object CustomPassenger\n KindOf = INFANTRY\n TransportSlotCount = 1\n End\n\
         Object ChinaVehicleHelix\n KindOf = VEHICLE AIRCRAFT\n End\n";
    let session = || {
        let mut world = GameLogic::new();
        world
            .admit_object_ini_sources([("AuthoredHelixPayload.ini".into(), authored.into())])
            .unwrap();
        world.add_player(crate::game_logic::Player::new(1, Team::China, "Owner", true));
        world
    };
    let mut world = session();
    let carrier = world.create_object_for_player("CustomAirCarrier", 1, Vec3::ZERO).unwrap();
    let decoy = world.create_object_for_player("ChinaVehicleHelix", 1, Vec3::ZERO).unwrap();
    let host = world.host_object(carrier).unwrap();
    assert!(host.transit.passengers.is_helix_transport);
    assert_eq!(host.authored_weapon_name_for_slot(0), Some("HelixMinigunWeapon"));
    let payload = host.transit.passengers.overlord_portable_occupant.expect("authored initial rider");
    assert_eq!(world.host_object(payload).unwrap().transit.contained_by, Some(carrier));
    assert!(!world.host_object(carrier).unwrap().transit.occupants.contains(&payload));
    assert!(!world.host_object(payload).unwrap().is_held_disabled());
    assert_eq!(world.host_object(carrier).unwrap().transit.occupants.len(), 2);
    let passenger = world.host_object(carrier).unwrap().transit.occupants.iter().copied()
        .find(|&id| id != payload).expect("second authored payload");
    assert_eq!(world.host_object(passenger).unwrap().transit.contained_by, Some(carrier));
    assert!(world.host_object(passenger).unwrap().is_held_disabled());
    let named = world.host_object(decoy).unwrap();
    assert!(!named.transit.passengers.is_helix_transport);
    assert!(named.transit.passengers.overlord_portable_occupant.is_none());
    assert_eq!(named.authored_weapon_name_for_slot(0), None);
    let expected_passengers = host.contained_units();
    let mut receiver = session();
    let peer_carrier = receiver
        .create_object_for_player("CustomAirCarrier", 1, Vec3::X)
        .unwrap();
    assert_eq!(peer_carrier, carrier);
    receiver.host_object_mut(carrier).unwrap().transit.occupants.reverse();

    let builder = SnapshotBuilder::new();
    let archive = builder.create_world_snapshot(&world).unwrap().to_bytes().unwrap();
    let snapshot = WorldSnapshot::from_bytes(&archive).unwrap();

    let peer = receiver.host_object(carrier).unwrap();
    let peer_passengers = peer.contained_units();
    let peer_position = peer.get_position();
    let mut duplicate = WorldSnapshot::from_bytes(&archive).unwrap();
    duplicate
        .objects
        .get_mut(&carrier)
        .unwrap()
        .contained_objects
        .push(passenger);
    let mut cycle = WorldSnapshot::from_bytes(&archive).unwrap();
    cycle.objects.get_mut(&carrier).unwrap().container_object = Some(payload);
    for (malformed, reason) in [
        (duplicate, "appears more than once"),
        (cycle, "contains a cycle"),
    ] {
        let error = builder
            .restore_from_snapshot(&malformed, &mut receiver)
            .unwrap_err();
        assert!(error.to_string().contains(reason), "{error}");
        let untouched = receiver.host_object(carrier).unwrap();
        assert_eq!(untouched.contained_units(), peer_passengers);
        assert_eq!(untouched.get_position(), peer_position);
    }

    builder.restore_from_snapshot(&snapshot, &mut receiver).unwrap();

    let restored = receiver.host_object(carrier).unwrap();
    assert_eq!(restored.contained_units(), expected_passengers);
    assert_eq!(restored.transit.passengers.overlord_portable_occupant, Some(payload));
    assert_eq!(receiver.host_object(payload).unwrap().transit.contained_by, Some(carrier));
    assert!(!receiver.host_object(payload).unwrap().is_held_disabled());
    for traveler in expected_passengers {
        assert_eq!(receiver.host_object(traveler).unwrap().transit.contained_by, Some(carrier));
    }
    assert_eq!(world.host_object(passenger).unwrap().transit.contained_by, Some(carrier));
    let saved = SnapshotBuilder::new().create_world_snapshot(&world).unwrap();
    world.host_object_mut(carrier).unwrap().transit.passengers.overlord_portable_occupant = None;
    world.host_object_mut(payload).unwrap().transit.contained_by = None;
    apply_world_lifecycle(&saved, &mut world).unwrap();
    assert_eq!(world.host_object(carrier).unwrap().transit.passengers.overlord_portable_occupant, Some(payload));
    assert_eq!(world.host_object(payload).unwrap().transit.contained_by, Some(carrier));
}

#[test]
fn authored_overlord_initial_payload_redirects_after_bunker_is_installed() {
    use crate::save_load::snapshot::{SnapshotBuilder, WorldSnapshot};
    let mut world = GameLogic::new();
    world.admit_object_ini_sources([(
        "AuthoredOverlordPayload.ini".into(),
        "Object CustomGroundCarrier\n KindOf = VEHICLE\n\
         Behavior = OverlordContain Cargo\n Slots = 1\n AllowInsideKindOf = PORTABLE_STRUCTURE\n\
         PayloadTemplateName = CustomRiderBunker\n PayloadTemplateName = CustomBunkerPassenger\n\
         End\nEnd\n\
         Object CustomRiderBunker\n KindOf = VEHICLE PORTABLE_STRUCTURE\n TransportSlotCount = 1\n\
         Behavior = TransportContain Cargo\n Slots = 2\n AllowInsideKindOf = INFANTRY\n End\nEnd\n\
         Object CustomBunkerPassenger\n KindOf = INFANTRY\n TransportSlotCount = 1\n End\n\
         Object ChinaTankOverlord\n KindOf = VEHICLE\n End\n".into(),
    )]).unwrap();
    world.add_player(crate::game_logic::Player::new(1, Team::China, "Owner", true));
    let host = world.create_object_for_player("CustomGroundCarrier", 1, Vec3::ZERO).unwrap();
    let named = world.create_object_for_player("ChinaTankOverlord", 1, Vec3::ZERO).unwrap();
    let bunker = world.host_object(host).unwrap().transit.passengers.overlord_portable_occupant.unwrap();
    let passenger = world.host_object(bunker).unwrap().contained_units()[0];
    assert_eq!(world.host_object(host).unwrap().contained_units(), vec![bunker]);
    assert_eq!(world.host_object(passenger).unwrap().transit.contained_by, Some(bunker));
    assert!(world.host_object(passenger).unwrap().is_held_disabled());
    assert!(world.host_object(named).unwrap().transit.occupants.is_empty());
    let builder = SnapshotBuilder::new();
    let bytes = builder.create_world_snapshot(&world).unwrap().to_bytes().unwrap();
    world.host_object_mut(bunker).unwrap().transit.occupants.clear();
    world.host_object_mut(passenger).unwrap().transit.contained_by = None;
    let saved = WorldSnapshot::from_bytes(&bytes).unwrap();
    builder.restore_from_snapshot(&saved, &mut world).unwrap();
    assert_eq!(world.host_object(passenger).unwrap().transit.contained_by, Some(bunker));
    assert_eq!(world.host_object(bunker).unwrap().contained_units(), vec![passenger]);
}

#[test]
fn receiving_object_ocl_places_and_orients_children_with_the_complete_source_basis() {
    const LIST: &str = "OCL_ObjectBasis";
    let source_pos = Vec3::new(20.0, 4.0, 30.0);
    let pose = glam::Mat4::from_cols(
        Vec3::Y.extend(0.0),
        Vec3::Z.extend(0.0),
        Vec3::X.extend(0.0),
        source_pos.extend(1.0),
    );
    let fixture = |matrix: glam::Mat4| {
        let mut world = GameLogic::new();
        world.admit_object_ini_sources([("ocl-basis.ini".into(), r"
Object OclBasisSource
 KindOf = VEHICLE
End
Object OclBasisChild
 KindOf = IMMOBILE
End
".into())]).unwrap();
        world.admit_object_creation_list_sources([format!(
            "ObjectCreationList {LIST}\nCreateObject\nObjectNames = OclBasisChild\nCount = 1\nDisposition = LIKE_EXISTING\nOffset = X:1 Y:2 Z:3\nEnd\nEnd"
        )]).unwrap();
        let id = world.create_object("OclBasisSource", Team::USA, source_pos).unwrap();
        assert!(world.set_registered_object_transform(id, matrix));
        (world, id)
    };
    let (mut world, id) = fixture(pose);
    let (peer, peer_id) = fixture(glam::Mat4::from_translation(source_pos));
    assert_eq!(peer_id, id);

    let outcome = world.execute_receiving_object_ocl_with_births(
        LIST, id, None, &mut Default::default(),
    );
    assert!(outcome.error.is_none());
    let [(child, _)] = outcome.created.as_slice() else {
        panic!("the original LIKE_EXISTING OCL creates one child");
    };
    let transform = world.objects[child].get_transform_matrix();
    let observed: Vec<_> = [transform.x_axis, transform.y_axis, transform.z_axis, transform.w_axis]
        .into_iter()
        .flat_map(|column| column.truncate().to_array())
        .collect();
    let original: Vec<f32> = include_str!("object_basis.trace")
        .split_whitespace()
        .map(|value| value.parse().unwrap())
        .collect();
    assert_eq!(observed, original);
    assert_eq!(world.objects[child].work.producer_id, Some(id));
    assert_eq!(peer.objects[&peer_id].get_position(), source_pos);
    assert!(!peer.objects.contains_key(child));
}

#[test]
fn on_ground_aligned_assigns_highest_layer_and_adds_non_ground_lift() {
    let mut world = GameLogic::new();
    world
        .admit_object_ini_sources([(
            "ocl-on-ground-layer.ini".into(),
            "Object SourceActor\n KindOf = VEHICLE\n Body = ActiveBody Body\n  MaxHealth = 100\n  InitialHealth = 100\n End\nEnd\n\
Object GroundSpawn\n KindOf = INFANTRY\n Body = ActiveBody Body\n  MaxHealth = 50\n  InitialHealth = 50\n End\nEnd\n\
Object RaisedWall\n KindOf = STRUCTURE WALK_ON_TOP_OF_WALL\n Geometry = BOX\n GeometryMajorRadius = 20\n GeometryMinorRadius = 20\n GeometryHeight = 20\n Body = ActiveBody Body\n  MaxHealth = 500\n  InitialHealth = 500\n End\nEnd\n"
                .into(),
        )])
        .unwrap();
    world
        .admit_object_creation_list_sources([
            "ObjectCreationList OCL_OnGroundOverLayer\n CreateObject\n  ObjectNames = GroundSpawn\n  Count = 1\n  Disposition = ON_GROUND_ALIGNED\n End\nEnd\n"
                .into(),
        ])
        .unwrap();
    let wall_pos = Vec3::new(50.0, 0.0, 50.0);
    let wall_id = world
        .create_object("RaisedWall", Team::USA, wall_pos)
        .unwrap();
    let wall = world.objects[&wall_id].clone();
    world
        .pathfinding_system
        .add_wall_piece_from_object(&wall, 20.0);
    world
        .pathfinding_system
        .grid
        .allocate_and_classify_wall_layer();

    let source = world
        .create_object("SourceActor", Team::USA, wall_pos)
        .unwrap();
    let outcome = world.execute_receiving_object_ocl_with_births(
        "OCL_OnGroundOverLayer",
        source,
        None,
        &mut Default::default(),
    );
    assert!(outcome.error.is_none());
    let [(spawned, _)] = outcome.created.as_slice() else {
        panic!("expected one spawned object");
    };
    let obj = &world.objects[spawned];
    assert_eq!(
        obj.motion.pathfind_layer,
        generals_sim::pathfinding::PathfindLayerEnum::Wall as u8
    );
    assert!(
        (obj.get_position().y - 21.0).abs() < 1e-4,
        "non-ground layer should receive +1.0 lift above deck height 20.0, got {}",
        obj.get_position().y
    );
}

#[test]
fn like_existing_structure_flattens_terrain_and_registers_pathfind_footprint() {
    let mut world = GameLogic::new();
    world
        .admit_object_ini_sources([(
            "ocl-like-existing-struct.ini".into(),
            "Object TunnelCaster\n KindOf = VEHICLE\n Body = ActiveBody Body\n  MaxHealth = 100\n  InitialHealth = 100\n End\nEnd\n\
Object SneakStructure\n KindOf = STRUCTURE IMMOBILE\n Geometry = BOX\n GeometryMajorRadius = 15\n GeometryMinorRadius = 15\n GeometryHeight = 20\n Body = ActiveBody Body\n  MaxHealth = 500\n  InitialHealth = 500\n End\nEnd\n"
                .into(),
        )])
        .unwrap();
    world
        .admit_object_creation_list_sources([
            "ObjectCreationList OCL_SneakStructure\n CreateObject\n  ObjectNames = SneakStructure\n  Count = 1\n  Disposition = LIKE_EXISTING\n End\nEnd\n"
                .into(),
        ])
        .unwrap();
    let pos = Vec3::new(60.0, 0.0, 60.0);
    let cell = world.pathfinding_system.grid.world_to_grid(pos);
    assert_eq!(
        world.pathfinding_system.grid.cell_type(cell),
        generals_sim::pathfinding::PathfindCellType::Clear
    );
    let caster = world.create_object("TunnelCaster", Team::GLA, pos).unwrap();
    let outcome = world.execute_receiving_object_ocl_with_births(
        "OCL_SneakStructure",
        caster,
        None,
        &mut Default::default(),
    );
    assert!(outcome.error.is_none());
    let [(structure_id, _)] = outcome.created.as_slice() else {
        panic!("expected one LIKE_EXISTING structure");
    };
    assert_eq!(world.objects[structure_id].identity.template_name, "SneakStructure");
    assert_ne!(
        world.pathfinding_system.grid.cell_type(cell),
        generals_sim::pathfinding::PathfindCellType::Clear,
        "LIKE_EXISTING structure must be stamped into the pathfind map"
    );
}

#[test]
fn inherited_velocity_is_mass_independent_and_combines_with_launch_impulses() {
    let mut world = GameLogic::new();
    world
        .admit_object_ini_sources([(
            "ocl-inherit-vel.ini".into(),
            "Object MovingSource\n KindOf = VEHICLE\n Body = ActiveBody Body\n  MaxHealth = 100\n  InitialHealth = 100\n End\n Behavior = PhysicsBehavior Phys\n  Mass = 10\n End\nEnd\n\
Object InheritingChild\n KindOf = PROJECTILE\n Body = ActiveBody Body\n  MaxHealth = 50\n  InitialHealth = 50\n End\n Behavior = PhysicsBehavior Phys\n  Mass = 4\n End\nEnd\n"
                .into(),
        )])
        .unwrap();
    world
        .admit_object_creation_list_sources([
            "ObjectCreationList OCL_InheritVel\n CreateObject\n  ObjectNames = InheritingChild\n  Count = 1\n  Disposition = INHERIT_VELOCITY\n End\n CreateObject\n  ObjectNames = MovingSource\n  Count = 1\n  Disposition = INHERIT_VELOCITY\n End\nEnd\n"
                .into(),
        ])
        .unwrap();
    let source = world
        .create_object("MovingSource", Team::USA, Vec3::new(20.0, 0.0, 20.0))
        .unwrap();
    let vel = Vec3::new(8.0, 2.0, -4.0);
    let actor = world.objects.get_mut(&source).unwrap();
    actor.movement.velocity = vel;
    actor.motion.locomotor.horizontal_stepped_frame = Some(0);

    let outcome = world.execute_receiving_object_ocl_with_births(
        "OCL_InheritVel",
        source,
        None,
        &mut Default::default(),
    );
    assert!(outcome.error.is_none());
    let [(light, _), (heavy, _)] = outcome.created.as_slice() else {
        panic!("expected both children");
    };
    for (&child, mass) in [(light, 4.), (heavy, 10.)] {
        let obj = world.objects.get_mut(&child).unwrap();
        assert_eq!(obj.physics_get_mass(), mass);
        assert_eq!(obj.movement.velocity, Vec3::ZERO);
        assert_eq!(obj.motion.physics.pending_velocity_change, vel);
        // Both children inherit the same speed, but the lighter one gets
        // a larger boost from the same separately authored impulse.
        obj.apply_physics_force(Vec3::Y * 20., 0);
        obj.apply_pending_velocity_change();
        assert_eq!(obj.movement.velocity, vel + Vec3::Y * (20. / mass));
        assert_eq!(obj.motion.physics.pending_velocity_change, Vec3::ZERO);
    }
}

#[test]
fn create_object_die_transfer_previous_health_targets_put_in_container() {
    let mut world = GameLogic::new();
    world
        .admit_object_ini_sources([(
            "ocl-put-in-container-die.ini".into(),
            "Object DyingUnit\n KindOf = VEHICLE\n Body = ActiveBody Body\n  MaxHealth = 100\n  InitialHealth = 100\n End\n Behavior = CreateObjectDie DieOcl\n  CreationList = OCL_DropInChute\n  TransferPreviousHealth = Yes\n End\nEnd\n\
Object DropChute\n KindOf = PARACHUTE\n Body = ActiveBody Body\n  MaxHealth = 100\n  InitialHealth = 100\n End\n Behavior = ParachuteContain Chute\n  AllowInsideKindOf = INFANTRY\n End\nEnd\n\
Object DropRider\n KindOf = INFANTRY\n Body = ActiveBody Body\n  MaxHealth = 100\n  InitialHealth = 100\n End\nEnd\n"
                .into(),
        )])
        .unwrap();
    world
        .admit_object_creation_list_sources([
            "ObjectCreationList OCL_DropInChute\n CreateObject\n  ObjectNames = DropRider\n  PutInContainer = DropChute\n  Count = 1\n  Disposition = ON_GROUND_ALIGNED\n End\nEnd\n"
                .into(),
        ])
        .unwrap();
    let dying = world
        .create_object("DyingUnit", Team::USA, Vec3::new(30.0, 0.0, 30.0))
        .unwrap();
    // Damage from 100 -> 60, then deal lethal damage so previous_health == 60.
    let _ = world.apply_owned_damage_with_effects(
        dying,
        40.0,
        None,
        crate::game_logic::combat::DamageType::Explosive,
        crate::game_logic::host_usa_pilot::HostDeathType::Normal,
        None,
        &crate::game_logic::DamageHitContext::default(),
        &mut Default::default(),
    );
    let _ = world.apply_owned_damage_with_effects(
        dying,
        200.0,
        None,
        crate::game_logic::combat::DamageType::Explosive,
        crate::game_logic::host_usa_pilot::HostDeathType::Normal,
        None,
        &crate::game_logic::DamageHitContext::default(),
        &mut Default::default(),
    );
    let chute = world
        .objects
        .registered_values()
        .find(|o| o.identity.template_name == "DropChute")
        .expect("container created");
    let rider = world
        .objects
        .registered_values()
        .find(|o| o.identity.template_name == "DropRider")
        .expect("rider created");
    assert!(
        (chute.active_body_ledger.health.current - 60.0).abs() < 1e-4,
        "TransferPreviousHealth must apply to PutInContainer container (got {})",
        chute.active_body_ledger.health.current
    );
    assert!(
        (rider.active_body_ledger.health.current - 100.0).abs() < 1e-4,
        "TransferPreviousHealth must not fall through to the child rider (got {})",
        rider.active_body_ledger.health.current
    );
}

#[test]
fn create_object_supports_send_it_out_whirling_floating_spread_and_dies_on_bad_land() {
    let mut world = GameLogic::new();
    world
        .admit_object_ini_sources([(
            "ocl-dispositions.ini".into(),
            "Object Emitter\n KindOf = VEHICLE\n Body = ActiveBody Body\n  MaxHealth = 100\n  InitialHealth = 100\n End\nEnd\n\
Object FloatPhysChild\n KindOf = VEHICLE\n Body = ActiveBody Body\n  MaxHealth = 100\n  InitialHealth = 100\n End\n Behavior = PhysicsBehavior Phys\n  Mass = 5\n End\n Behavior = FloatUpdate Float\n  Enabled = No\n End\nEnd\n"
                .into(),
        )])
        .unwrap();
    world
        .admit_object_creation_list_sources([
            "ObjectCreationList OCL_SendOutWhirlFloat\n CreateObject\n  ObjectNames = FloatPhysChild\n  Count = 1\n  Disposition = SEND_IT_OUT WHIRLING FLOATING\n  DispositionIntensity = 2.0\n  SpreadFormation = Yes\n  MinDistanceAFormation = 5\n  MinDistanceBFormation = 10\n  MaxDistanceFormation = 25\n End\nEnd\n".into(),
            "ObjectCreationList OCL_DiesBadLand\n CreateObject\n  ObjectNames = FloatPhysChild\n  Count = 1\n  Disposition = ON_GROUND_ALIGNED\n  DiesOnBadLand = Yes\n End\nEnd\n".into(),
        ])
        .unwrap();
    let emitter = world
        .create_object("Emitter", Team::USA, Vec3::new(50.0, 0.0, 50.0))
        .unwrap();
    let outcome = world.execute_receiving_object_ocl_with_births(
        "OCL_SendOutWhirlFloat",
        emitter,
        None,
        &mut Default::default(),
    );
    assert!(outcome.error.is_none());
    let [(child, _)] = outcome.created.as_slice() else {
        panic!("expected one spawned child");
    };
    let obj = &world.objects[child];
    assert_eq!(obj.motion.physics.pending_velocity_change.y, 0.0);
    assert!(obj.motion.physics.pending_velocity_change.x != 0.0 || obj.motion.physics.pending_velocity_change.z != 0.0);
    assert!(obj.motion.shock.yaw_rate.abs() <= 2.0 && obj.motion.shock.yaw_rate != 0.0);
    assert!(obj.display.collapse.float_update.as_ref().is_some_and(|f| f.enabled));

    // Mark a cell impassable and spawn with DiesOnBadLand = Yes.
    let bad_pos = Vec3::new(80.0, 0.0, 80.0);
    let bad_cell = world.pathfinding_system.grid.world_to_grid(bad_pos);
    world
        .pathfinding_system
        .grid
        .set_cell_type(bad_cell, generals_sim::pathfinding::PathfindCellType::Cliff);
    let bad_outcome = world.execute_receiving_positional_ocl_with_births(
        "OCL_DiesBadLand",
        emitter,
        bad_pos,
        &mut Default::default(),
    );
    assert!(bad_outcome.error.is_none());
    let [(doomed, _)] = bad_outcome.created.as_slice() else {
        panic!("expected doomed object");
    };
    assert!(
        !world.objects.get(doomed).is_some_and(|o| o.is_alive()),
        "DiesOnBadLand must kill an object spawned on a cliff cell"
    );
}

#[test]
fn create_debris_supports_default_on_ground_aligned_and_anim_sets() {
    let mut world = GameLogic::new();
    world
        .admit_object_ini_sources([(
            "ocl-default-debris.ini".into(),
            "Object SourceDebris\n KindOf = VEHICLE\n Body = ActiveBody Body\n  MaxHealth = 100\n  InitialHealth = 100\n End\nEnd\n\
Object GenericDebris\n KindOf = PROJECTILE\n Body = ActiveBody Body\n  MaxHealth = 100\n  InitialHealth = 100\n End\n Draw = W3DDebrisDraw DebrisDraw\n End\nEnd\n"
                .into(),
        )])
        .unwrap();
    world
        .admit_object_creation_list_sources([
            // Default disposition (no Disposition line) is ON_GROUND_ALIGNED.
            "ObjectCreationList OCL_DefaultGroundDebris\n CreateDebris\n  ModelNames = ChunkGround\n  Count = 1\n  AnimationSet = AnimInit AnimFly AnimEnd\n  FXFinal = FX_DebrisFinal\n End\nEnd\n".into(),
            "ObjectCreationList OCL_WhirlingDebris\n CreateDebris\n  ModelNames = ChunkWhirl\n  Count = 1\n  Mass = 3\n  Disposition = SEND_IT_OUT WHIRLING\n  DispositionIntensity = 1.5\n End\nEnd\n".into(),
        ])
        .unwrap();
    let source = world
        .create_object("SourceDebris", Team::USA, Vec3::new(40.0, 0.0, 40.0))
        .unwrap();

    let ground_outcome = world.execute_receiving_object_ocl_with_births(
        "OCL_DefaultGroundDebris",
        source,
        None,
        &mut Default::default(),
    );
    assert!(ground_outcome.error.is_none());
    let [(ground_debris, _)] = ground_outcome.created.as_slice() else {
        panic!("default ON_GROUND_ALIGNED CreateDebris must not be dropped");
    };
    let draw = world.objects[ground_debris]
        .display.appearance.debris_draw
        .as_ref()
        .expect("DebrisDrawState installed");
    assert_eq!(draw.model_name, "ChunkGround");
    assert_eq!(draw.anim_initial, "AnimInit");
    assert_eq!(draw.anim_flying, "AnimFly");
    assert_eq!(draw.anim_final, "AnimEnd");
    assert_eq!(draw.fx_final.as_deref(), Some("FX_DebrisFinal"));

    let whirl_outcome = world.execute_receiving_object_ocl_with_births(
        "OCL_WhirlingDebris",
        source,
        None,
        &mut Default::default(),
    );
    assert!(whirl_outcome.error.is_none());
    let [(whirl_debris, _)] = whirl_outcome.created.as_slice() else {
        panic!("SEND_IT_OUT WHIRLING CreateDebris must spawn");
    };
    let obj = &world.objects[whirl_debris];
    assert_eq!(obj.motion.physics.physics_mass, 3.0);
    assert!(obj.motion.physics.pending_velocity_change.x != 0.0 || obj.motion.physics.pending_velocity_change.z != 0.0);
    assert!(obj.motion.shock.yaw_rate != 0.0);
}

fn generic_delivery_world() -> (GameLogic, ObjectId) {
    let mut world = GameLogic::new();
    world.add_player(crate::game_logic::Player::new(1, Team::USA, "USA", true));
    world
        .admit_object_ini_sources([(
            "ocl-attack-deliver.ini".into(),
            "Object StrikeCaster\n KindOf = STRUCTURE\n Body = ActiveBody Body\n  MaxHealth = 500\n  InitialHealth = 500\n End\n Behavior = RadiusDecalUpdate DecalTag\n End\nEnd\n\
Object DeliveryPlane\n KindOf = AIRCRAFT\n Body = ActiveBody Body\n  MaxHealth = 300\n  InitialHealth = 300\n End\n Behavior = TransportContain Cargo\n  Slots = 8\n  AllowInsideKindOf = INFANTRY PARACHUTE\n End\n Behavior = DeliverPayloadAIUpdate Delivery\n  DoorDelay = 0\n End\nEnd\n\
Object DropCanopy\n KindOf = PARACHUTE\n Body = ActiveBody Body\n  MaxHealth = 50\n  InitialHealth = 50\n End\n Behavior = ParachuteContain Chute\n  AllowInsideKindOf = INFANTRY\n End\nEnd\n\
Object ParaTrooper\n KindOf = INFANTRY\n Body = ActiveBody Body\n  MaxHealth = 100\n  InitialHealth = 100\n End\nEnd\n"
                .into(),
        )])
        .unwrap();
    world
        .admit_object_creation_list_sources([
            "ObjectCreationList OCL_GenericAttack\n Attack\n  NumberOfShots = 3\n  WeaponSlot = PRIMARY\n  DeliveryDecalRadius = 45\n  DeliveryDecal\n   Texture = SCCScudTarget\n  End\n End\nEnd\n".into(),
            "ObjectCreationList OCL_GenericDeliver\n DeliverPayload\n  Transport = DeliveryPlane\n  FormationSize = 2\n  FormationSpacing = 40\n  StartAtPreferredHeight = Yes\n  Payload = ParaTrooper 2\n  PutInContainer = DropCanopy\n  DeliveryDistance = 50\n  DeliveryDecalRadius = 35\n  DeliveryDecal\n   Texture = SCCParadrop\n  End\n End\nEnd\n".into(),
            "ObjectCreationList OCL_RejectedContainer\n DeliverPayload\n  Transport = DeliveryPlane\n  FormationSize = 1\n  Payload = ParaTrooper 1\n  PutInContainer = StrikeCaster\n End\nEnd\n".into(),
        ])
        .unwrap();
    let caster = world
        .create_object_for_player("StrikeCaster", 1, Vec3::new(10.0, 0.0, 10.0))
        .unwrap();
    (world, caster)
}

#[test]
fn deliver_payload_boards_passenger_directly_when_inner_container_rejects_it() {
    let (mut world, caster) = generic_delivery_world();
    let outcome = world.execute_positional_ocl(
        "OCL_RejectedContainer",
        caster,
        Vec3::new(10.0, 0.0, 10.0),
        0.0,
        Some(Vec3::new(200.0, 0.0, 150.0)),
        &mut Default::default(),
    );
    assert!(outcome.error.is_none());
    assert_eq!(outcome.created.len(), 1);
    let plane = outcome.created[0].0;
    assert_eq!(world.objects[&plane].work.producer_id, Some(caster));
    let riders = world.objects[&plane].contained_units();
    assert_eq!(riders.len(), 1);
    let passenger = &world.objects[&riders[0]];
    assert_eq!(passenger.identity.template_name, "ParaTrooper");
    assert_eq!(passenger.work.producer_id, Some(plane));
    // A second StrikeCaster was actually created. It has no contain module.
    assert!(world.objects.registered().any(|(id, object)| {
        *id != caster
            && object.identity.template_name == "StrikeCaster"
            && object.work.producer_id == Some(plane)
            && object.contained_units().is_empty()
    }));
}

#[test]
fn generic_ocl_executes_attack_and_deliver_payload_nuggets() {
    let (mut world, caster) = generic_delivery_world();
    let target = Vec3::new(200.0, 0.0, 150.0);

    let attack_outcome = world.execute_positional_ocl(
        "OCL_GenericAttack",
        caster,
        Vec3::new(10.0, 0.0, 10.0),
        0.0,
        Some(target),
        &mut Default::default(),
    );
    assert!(attack_outcome.error.is_none());
    let decal = world.objects[&caster]
        .display.appearance.radius_decal_update
        .as_ref()
        .expect("Attack nugget stamped RadiusDecalUpdate");
    assert!(!decal.delivery_decal.is_empty());

    let deliver_outcome = world.execute_positional_ocl(
        "OCL_GenericDeliver",
        caster,
        Vec3::new(10.0, 0.0, 10.0),
        0.0,
        Some(target),
        &mut Default::default(),
    );
    assert!(deliver_outcome.error.is_none());
    assert_eq!(
        deliver_outcome.created.len(),
        2,
        "DeliverPayload with FormationSize = 2 creates 2 transports"
    );
    let lead = deliver_outcome.created[0].0;
    let wingman = deliver_outcome.created[1].0;
    assert_eq!(world.objects[&lead].identity.template_name, "DeliveryPlane");
    assert_eq!(world.objects[&wingman].identity.template_name, "DeliveryPlane");
    assert!(world.objects[&lead].aircraft.flights.artillery_barrage_transport.is_some());
    assert!(world.objects[&wingman].aircraft.flights.artillery_barrage_transport.is_some());
    // Only formation 0 gets the delivery decal.
    assert!(world.objects[&lead].display.appearance.radius_decal_update.is_some());
    assert!(world.objects[&wingman].display.appearance.radius_decal_update.is_none());
    // Each transport holds 2 DropCanopy containers, each containing 1 ParaTrooper.
    for plane in [lead, wingman] {
        let chutes = world.objects[&plane].contained_units();
        assert_eq!(chutes.len(), 2);
        for chute in chutes {
            assert_eq!(world.objects[&chute].identity.template_name, "DropCanopy");
            let riders = world.objects[&chute].contained_units();
            assert_eq!(riders.len(), 1);
            assert_eq!(world.objects[&riders[0]].identity.template_name, "ParaTrooper");
        }
    }
}
