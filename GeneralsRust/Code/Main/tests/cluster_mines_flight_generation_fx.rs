use generals_main::game_logic::{GameLogic, ObjectId, Player, Team};
use glam::Vec3;

fn world_with_cluster_bomb(
    player: u32,
    position: Vec3,
    mine_name: &str,
    generation_fx: Option<&str>,
    include_mine_template: bool,
) -> (GameLogic, ObjectId) {
    let mut world = GameLogic::new();
    world.add_player(Player::new(player, Team::China, "cluster owner", true));

    let mut ini = format!(
        "Object ClusterMinesBomb\n KindOf = PROJECTILE\n Body = ActiveBody BodyTag\n MaxHealth = 50\n InitialHealth = 50\n End\n Behavior = GenerateMinefieldBehavior MinefieldTag\n MineName = {mine_name}\n SmartBorder = Yes\n DistanceAroundObject = 80\n"
    );
    if let Some(fx) = generation_fx {
        ini.push_str(&format!(
            " GenerationFX = {fx}\nEnd\n Behavior = TransitionDamageFX TransitionTag\n DamagedFXList1 = Loc: X:3 Y:4 Z:5 FXList:{fx}\n ReallyDamagedFXList1 = Loc: X:3 Y:4 Z:5 FXList:{fx}\n"
        ));
    }
    ini.push_str("End\nEnd\nObject TestClusterSource\n KindOf = SELECTABLE STRUCTURE\n Body = ActiveBody BodyTag\n MaxHealth = 100\n InitialHealth = 100\n End\nEnd\nObject ChinaJetCargoPlane\n KindOf = AIRCRAFT VEHICLE\n Body = ActiveBody BodyTag\n MaxHealth = 600\n InitialHealth = 600\n End\nEnd\n");
    if include_mine_template {
        ini.push_str(&format!(
            "Object {mine_name}\n KindOf = SELECTABLE VEHICLE\n Body = ActiveBody BodyTag\n MaxHealth = 50\n InitialHealth = 50\n End\nEnd\n"
        ));
    }
    world
        .admit_object_ini_sources([("ClusterMinesFlightGenerationFx.ini".into(), ini)])
        .unwrap();

    // The production flight admission must materialize its authored payload,
    // not install a bare same-named fallback before it reaches the factory.
    let source = world
        .create_object_for_player("TestClusterSource", player, position)
        .expect("authored source");
    world
        .spawn_cluster_mines_flight(source, position)
        .expect("authored cluster flight");

    // Start the live impact phase with an already-falling payload. This uses
    // the same public per-frame flight API that processes produced bombs.
    let bomb = world
        .create_object_for_player("ClusterMinesBomb", player, position)
        .expect("admitted ClusterMinesBomb");
    let payload = world.host_object_mut(bomb).unwrap();
    payload.effects.payload.cluster_mines_bomb = true;
    payload.movement.velocity = Vec3::ZERO;
    (world, bomb)
}

fn impact(world: &mut GameLogic) {
    world.update_cluster_mines_flights().unwrap();
}

fn mine_names(world: &GameLogic) -> Vec<String> {
    world
        .host_objects()
        .registered_values()
        .filter(|object| object.is_alive() && object.identity.template_name.ends_with("ReceivingMine"))
        .map(|object| object.identity.template_name.clone())
        .collect()
}

#[test]
fn authored_mine_name_is_resolved_from_each_receiving_world_on_the_real_impact_path() {
    let (mut left, left_bomb) = world_with_cluster_bomb(
        1,
        Vec3::new(188.0, 4.0, 190.0),
        "LeftReceivingMine",
        Some("FX_LeftClusterMine"),
        true,
    );
    let (mut right, right_bomb) = world_with_cluster_bomb(
        2,
        Vec3::new(311.0, 3.0, 337.0),
        "RightReceivingMine",
        Some("FX_RightClusterMine"),
        true,
    );
    assert_eq!(
        left_bomb, right_bomb,
        "peer bomb IDs are intentionally reused"
    );

    impact(&mut left);
    impact(&mut right);

    let left_mines = mine_names(&left);
    let right_mines = mine_names(&right);
    assert!(
        !left_mines.is_empty(),
        "left impact should place its minefield"
    );
    assert!(
        !right_mines.is_empty(),
        "right impact should place its minefield"
    );
    assert!(left_mines.iter().all(|name| name == "LeftReceivingMine"));
    assert!(right_mines.iter().all(|name| name == "RightReceivingMine"));
}

#[test]
fn unresolved_authored_mine_template_stops_real_impact_before_mine_births() {
    let (mut world, _) = world_with_cluster_bomb(
        1,
        Vec3::new(200.0, 4.0, 200.0),
        "MissingReceivingMine",
        Some("FX_ReceivingClusterMine"),
        false,
    );

    impact(&mut world);

    assert!(mine_names(&world).is_empty());
}

#[test]
fn nullable_generation_fx_does_not_block_authored_mine_placement_on_real_impact() {
    let (mut world, _) =
        world_with_cluster_bomb(1, Vec3::new(200.0, 4.0, 200.0), "ReceivingMine", None, true);

    impact(&mut world);

    assert!(!mine_names(&world).is_empty());
}

#[cfg(not(feature = "game_client"))]
#[test]
fn clientless_object_point_and_transition_fx_queue_receiving_sounds() {
    use game_engine::common::ini::ini_fx_list::{FXList, FXNugget, get_fx_list_store_mut};
    use generals_sim::object::ObjectShroudStatus;

    const FX: &str = "FX_ReceivingClientlessCatalog";
    let position = Vec3::new(188., 4., 190.);
    let (mut owner, bomb) = world_with_cluster_bomb(1, position, "ReceivingMine", Some(FX), true);
    let (peer, peer_bomb) =
        world_with_cluster_bomb(1, Vec3::new(261., 7., 222.), "PeerMine", Some(FX), true);
    assert_eq!(bomb, peer_bomb);
    assert!(owner.select_local_player(Some(1)));
    for (world, sound) in [(&owner, "OwnerFxSound"), (&peer, "PeerFxSound")] {
        world.with_own_services(|| {
            let mut fx = FXList::new(FX.into());
            fx.add_nugget(FXNugget::Sound { name: sound.into() });
            get_fx_list_store_mut().add_fx_list(fx);
        });
    }
    owner.with_own_services(|| {
        let services = gamelogic::system::engine_stores::try_active_services().unwrap();
        let shroud = services.shroud_control();
        shroud.init_grid(500., 500.).unwrap();
        shroud.reveal(&Vec3::new(position.x, position.z, position.y), 20., 0b10).unwrap();
        services.shroud().lock().unwrap()
            .set_host_object_shroud_status(1, bomb.0, ObjectShroudStatus::PartialClear);
    });

    let object_dispatched = peer.with_own_services(|| {
        let object_dispatched = owner.dispatch_fx_list_at_host_object(FX, bomb, None);
        assert!(!owner.dispatch_fx_list_at_host_object(FX, ObjectId(u32::MAX), None));
        owner.place_cluster_mines_unvaried(Team::China, position, None);
        owner.place_cluster_mines_unvaried(Team::China, Vec3::splat(900.), None);
        assert!(!owner.apply_host_damage(bomb, 30.).unwrap().0);
        assert!(gamelogic::helpers::host_fx_object_pose(bomb.0).is_none());
        object_dispatched
    });

    let sounds = owner.queued_audio_events.drain_requests().into_iter()
        .filter(|request| request.event_type.ends_with("FxSound"))
        .map(|request| (request.event_type, request.position, request.player_index, request.object_id))
        .collect::<Vec<_>>();
    assert_eq!(sounds, [
        ("OwnerFxSound".into(), Some(position), Some(1), None),
        ("OwnerFxSound".into(), Some(position), None, None),
        ("OwnerFxSound".into(), Some(position + Vec3::new(3., 5., 4.)), None, None),
    ]);
    assert!(object_dispatched);
    assert!(peer.queued_audio_events.is_empty());
    assert!(owner.with_own_services(|| gamelogic::helpers::host_fx_object_pose(bomb.0)).is_none());
}
