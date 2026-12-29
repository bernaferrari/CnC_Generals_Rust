//! Shared helpers for host GameLogic unit tests.
#![allow(unused_imports, non_snake_case, unused_variables)]
use super::super::*;

/// Extract a single retail object definition, including its nested modules.
pub(super) fn selected_object_source(text: &str, name: &str) -> String {
    fn header(line: &str) -> Option<&str> {
        let mut words = line.split(';').next().unwrap_or("").split_whitespace();
        let kind = words.next()?;
        let name = words.next()?;
        (["Object", "ChildObject", "ObjectReskin"].contains(&kind) && name != "=")
            .then_some(name)
    }

    let lines = text.lines().collect::<Vec<_>>();
    let start = lines
        .iter()
        .position(|line| header(line) == Some(name))
        .expect("actual retail Object declaration");
    let end = (start + 1..lines.len())
        .find(|&index| header(lines[index]).is_some())
        .unwrap_or(lines.len());
    format!("{}\n", lines[start..end].join("\n"))
}

/// SpawnBehavior and QueueProductionExitUpdate count update visits. Drive
/// both once per frame in the order declared by the nexus template.
pub(super) fn tick_nexus_spawn_modules(logic: &mut GameLogic, nid: ObjectId) {
    let parent = logic.host_object(nid).unwrap();
    let metadata = parent.get_template().construction.production_exit_metadata.unwrap();
    let before_spawn = parent.get_template().queue_exit_precedes_spawn_behavior();
    if before_spawn {
        logic.objects.get_mut(&nid).unwrap().tick_queue_exit(&metadata);
    }
    logic
        .update_spawn_behavior_with_effects(&mut Default::default())
        .unwrap();
    if !before_spawn {
        logic.objects.get_mut(&nid).unwrap().tick_queue_exit(&metadata);
    }
}

/// Explicit authored retail content for timing fixtures; never an implicit
/// constructor/player/template default (C++ GlobalData constructor stays zero).
pub(super) fn admit_retail_production_energy_rules(logic: &mut GameLogic) {
    crate::fixture_content::admit_retail_production_energy_rules(logic);
}

/// Retail GLAInfantryHijacker HijackerUpdate + AmericaParachute ParachuteContain
/// (Data/INI/Object/GLAInfantry.ini, AmericaMiscUnit.ini), minus art and the
/// locomotor sets. C++ reads HijackerUpdate's ParachuteName from this module
/// data; a hand-built template has none, so the receiving world rejects it.
pub(super) fn admit_authored_hijacker_content(logic: &mut GameLogic) {
    let source = r#"
Object GLAInfantryHijacker
 KindOf = INFANTRY SELECTABLE
 Body = ActiveBody ModuleTag_Body
  MaxHealth = 100
  InitialHealth = 100
 End
 Behavior = HijackerUpdate ModuleTag_Hijack
  ParachuteName = AmericaParachute
 End
 Behavior = ConvertToHijackedVehicleCrateCollide ModuleTag_HijackCollide
 End
End
Object AmericaParachute
 KindOf = PRELOAD PARACHUTE UNATTACKABLE
 Body = ActiveBody ModuleTag_03
  MaxHealth = 100000.0
  InitialHealth = 100000.0
 End
 Behavior = ParachuteContain ModuleTag_05
  PitchRateMax = 60
  RollRateMax = 60
  LowAltitudeDamping = 0.2
  ParachuteOpenDist = 25.0
  AllowInsideKindOf = INFANTRY PARACHUTABLE
 End
 Geometry = CYLINDER
 GeometryMajorRadius = 15.0
 GeometryHeight = 10.0
 GeometryIsSmall = Yes
End
"#;
    let content = crate::assets::ReceivingObjectContent::from_sources([(
        "authored-hijacker-parachute.ini".into(),
        source.to_owned(),
    )])
    .expect("authored hijacker content parses");
    logic
        .admit_receiving_module_content(content)
        .expect("authored hijacker content admitted");
}

/// ParachuteContain reads the PARACHUTE bone from the receiving model assets;
/// fixtures with no art state "no bones" explicitly instead of a missing store.
pub(super) struct NoPristineBones;
impl crate::assets::pristine_bones::PristineBoneAssets for NoPristineBones {
    fn pristine_bones_for_draws(
        &self,
        _: &crate::assets::pristine_bones::PristineBoneSource<'_>,
        _: &str,
        _: i32,
        _: usize,
    ) -> Result<Vec<glam::Mat4>, String> {
        Ok(Vec::new())
    }
}

/// `tick_hijacker_updates` with the receiving model assets published.
pub(super) fn tick_hijacker_updates_with_bones(logic: &mut GameLogic) {
    logic
        .tick_hijacker_updates_with_effects(&mut crate::game_logic::ScriptPresentationEffects {
            pristine_bones: Some(&NoPristineBones),
            ..Default::default()
        })
        .expect("receiving HijackerUpdate");
}

// Child module of game_logic.rs via `#[path]`.

pub(super) fn host_state_test_env_lock() -> parking_lot::ArcMutexGuard<parking_lot::RawMutex, ()> {
    let services = crate::main_services::main_services();
    services.host_state_test_env_lock.lock_arc()
}

/// Install a tall ridge through the pathfinding-grid mid X cells so
/// `is_clear_line_of_sight_terrain` fails between low endpoints on either side.
pub(super) fn install_test_mid_ridge(game_logic: &mut GameLogic) {
    let w = game_logic.pathfinding_system.grid.width().max(8) as u32;
    let h = game_logic.pathfinding_system.grid.height().max(8) as u32;
    let mut heights = vec![0.0f32; (w * h) as usize];
    let mid = w / 2;
    for y in 0..h {
        for x in mid.saturating_sub(1)..=(mid + 1).min(w - 1) {
            heights[(y * w + x) as usize] = 80.0;
        }
    }
    assert!(
        game_logic.restore_terrain_heights_from_grid(w, h, &heights),
        "height cache install"
    );
}

pub(super) fn ensure_test_tank_template(game_logic: &mut GameLogic) {
    if game_logic.definitions.templates.contains_key("TestTank") {
        return;
    }

    let mut test_tank = ThingTemplate::new("TestTank");
    test_tank
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .add_kind_of(KindOf::Score)
        .set_health(250.0)
        .set_cost(600, 0);
    // Explicit C++ TransportSlotCount test fixture; tanks consume three
    // passenger slots but are not containers themselves.
    test_tank.transport.transport_slot_count = Some(3);
    game_logic.admit_default_locomotors_if_unadmitted();
    test_tank.set_locomotor_name(crate::game_logic::locomotor_bootstrap::CRUSADER_LOCOMOTOR);
    game_logic
        .definitions.templates
        .insert("TestTank".to_string(), test_tank);
}

pub(super) fn ensure_test_dozer_template(game_logic: &mut GameLogic) {
    if game_logic.definitions.templates.contains_key("TestDozer") {
        return;
    }

    let mut test_dozer = ThingTemplate::new("TestDozer");
    test_dozer
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Worker)
        .add_kind_of(KindOf::Dozer)
        .add_kind_of(KindOf::Score)
        .set_health(300.0)
        .set_cost(1000, 0);
    game_logic.admit_default_locomotors_if_unadmitted();
    test_dozer.set_locomotor_name(crate::game_logic::locomotor_bootstrap::AMERICA_DOZER_LOCOMOTOR);
    game_logic
        .definitions.templates
        .insert("TestDozer".to_string(), test_dozer);
}

pub(super) fn ensure_test_infantry_template(game_logic: &mut GameLogic) {
    if game_logic.definitions.templates.contains_key("TestInfantry") {
        return;
    }

    let mut test_infantry = ThingTemplate::new("TestInfantry");
    test_infantry
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .add_kind_of(KindOf::Score)
        .set_health(80.0)
        .set_cost(100, 0);
    test_infantry.transport.transport_slot_count = Some(1);
    // Test fixtures model the explicit Object INI capture module rather than
    // relying on the `TestInfantry` basename.  Individual tests can pause
    // this power to exercise upgrade/readiness behavior.
    test_infantry.capture.power = CapturePowerKind::Ranger;
    // A mobile Object authors its Locomotor (Object.ini `Locomotor = SET_NORMAL`);
    // without one the pathfinder refuses every move/approach order.
    game_logic.admit_default_locomotors_if_unadmitted();
    test_infantry.set_locomotor_name(crate::game_logic::locomotor_bootstrap::BASIC_HUMAN_LOCOMOTOR);
    test_infantry.capture.start_ability_range = Some(5.0);
    test_infantry.capture.unpack_time_ms = Some(3_000);
    test_infantry.capture.preparation_time_ms = Some(20_000);
    test_infantry.capture.pack_time_ms = Some(2_000);
    // Retail Ranger authors UnpauseSpecialPowerUpgrade with the exact
    // `TriggeredBy = Upgrade_InfantryCaptureBuilding` row
    // (AmericaInfantry.ini:165156-165159); apply_upgrade_to_object unpauses
    // the capture power only when this trigger matches the upgrade name.
    test_infantry.capture.upgrade_trigger = Some("Upgrade_InfantryCaptureBuilding".to_string());
    game_logic
        .definitions.templates
        .insert("TestInfantry".to_string(), test_infantry);
}

pub(super) fn ensure_test_aircraft_template(game_logic: &mut GameLogic) {
    if game_logic.definitions.templates.contains_key("TestAircraft") {
        return;
    }

    let mut test_aircraft = ThingTemplate::new("TestAircraft");
    test_aircraft
        // Retail airframes carry VEHICLE as well as AIRCRAFT; C++
        // canGetRepairedAt checks VEHICLE before the airfield branch.
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Aircraft)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(220.0)
        .set_cost(1200, 0);
    game_logic
        .definitions.templates
        .insert("TestAircraft".to_string(), test_aircraft);
}

pub(super) fn ensure_test_structure_template(game_logic: &mut GameLogic) {
    if game_logic.definitions.templates.contains_key("TestBuilding") {
        return;
    }

    let mut test_building = ThingTemplate::new("TestBuilding");
    test_building
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::MpCountForVictory)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(1200.0)
        .set_cost(500, -1);
    test_building.capture.capturable = true;
    game_logic
        .definitions.templates
        .insert("TestBuilding".to_string(), test_building);
}

pub(super) fn ensure_test_command_center_template(game_logic: &mut GameLogic) {
    if game_logic.definitions.templates.contains_key("TestCommandCenter") {
        return;
    }

    let mut command_center = ThingTemplate::new("TestCommandCenter");
    command_center
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::CommandCenter)
        .add_kind_of(KindOf::MpCountForVictory)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(1800.0)
        .set_cost(2000, -10);
    game_logic
        .definitions.templates
        .insert("TestCommandCenter".to_string(), command_center);
}

pub(super) fn ensure_test_barracks_template(game_logic: &mut GameLogic) {
    if game_logic.definitions.templates.contains_key("TestBarracks") {
        return;
    }

    let mut barracks = ThingTemplate::new("TestBarracks");
    barracks
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSBarracks)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(1000.0)
        .set_cost(600, -1);
    barracks.capture.capturable = true;
    game_logic
        .definitions.templates
        .insert("TestBarracks".to_string(), barracks);
}

pub(super) fn ensure_test_garrison_template(game_logic: &mut GameLogic) {
    if game_logic.definitions.templates.contains_key("TestBunker") {
        return;
    }

    let mut garrison = ThingTemplate::new("TestBunker");
    garrison
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(1000.0)
        .set_cost(0, 0);
    garrison.transport.contain_module = ContainModuleMetadata {
        kind: ContainModuleKind::Garrison,
        slots: Some(5),
        admission: ContainAdmission::InfantryOnly,
        allow_allies_inside: true,
        allow_enemies_inside: true,
        allow_neutral_inside: true,
        ..ContainModuleMetadata::default()
    };
    game_logic
        .definitions.templates
        .insert("TestBunker".to_string(), garrison);
}

/// Residual Humvee-style transport (vehicle container with explicit slot capacity).
/// Fail-closed: not Chinook multi-door / air path parity.

/// Residual Humvee-style transport (vehicle container with explicit slot capacity).
/// Fail-closed: not Chinook multi-door / air path parity.
pub(super) fn ensure_test_transport_template(game_logic: &mut GameLogic) {
    if game_logic.definitions.templates.contains_key("TestTransport") {
        return;
    }

    let mut transport = ThingTemplate::new("TestTransport");
    transport
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(300.0)
        .set_cost(800, 0);
    transport.transport.contain_module = ContainModuleMetadata {
        kind: ContainModuleKind::Transport,
        slots: Some(1),
        admission: ContainAdmission::AnyMobile,
        allow_allies_inside: true,
        allow_enemies_inside: true,
        allow_neutral_inside: true,
        ..ContainModuleMetadata::default()
    };
    game_logic
        .definitions.templates
        .insert("TestTransport".to_string(), transport);
}

/// Spawn a residual transport with explicit infantry capacity.

/// Spawn a residual transport with explicit infantry capacity.
pub(super) fn create_test_transport(
    game_logic: &mut GameLogic,
    pos: Vec3,
    capacity: usize,
) -> ObjectId {
    ensure_test_transport_template(game_logic);
    let id = game_logic
        .create_object("TestTransport", Team::USA, pos)
        .expect("TestTransport");
    if let Some(obj) = game_logic.host_object_mut(id) {
        obj.transit.passengers.max_transport = capacity;
    }
    id
}

/// Residual China Overlord tank (OverlordContain style vehicle).
/// Fail-closed: not portable-structure payload / W3D rider draw parity.

/// Residual China Overlord tank (OverlordContain style vehicle).
/// Fail-closed: not portable-structure payload / W3D rider draw parity.
pub(super) fn ensure_test_overlord_template(game_logic: &mut GameLogic) {
    if game_logic.definitions.templates.contains_key("TestOverlord") {
        return;
    }

    let mut overlord = ThingTemplate::new("TestOverlord");
    overlord
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(1100.0)
        .set_cost(2000, 0);
    overlord.transport.contain_module.kind = ContainModuleKind::Transport;
    overlord.transport.contain_module.is_overlord_contain = true;
    overlord.transport.contain_module.slots = Some(1);
    game_logic
        .definitions.templates
        .insert("TestOverlord".to_string(), overlord);
}

/// Spawn a hull with an authored OverlordContain and, when requested, an
/// actual portable TransportContain rider.
pub(super) fn create_test_overlord(
    game_logic: &mut GameLogic,
    pos: Vec3,
    bunker_slots: Option<usize>,
) -> ObjectId {
    ensure_test_overlord_template(game_logic);
    // An Object is always born controlled by a Player.
    ensure_test_player_for_team(game_logic, Team::China);
    let id = game_logic
        .create_object("TestOverlord", Team::China, pos)
        .expect("TestOverlord");
    if let Some(slots) = bunker_slots {
        let name = crate::game_logic::host_overlord_addons::OVERLORD_PAYLOAD_BUNKER;
        let mut payload = ThingTemplate::new(name);
        payload.add_kind_of(KindOf::PortableStructure).set_health(100.0);
        payload.transport.contain_module = ContainModuleMetadata {
            kind: ContainModuleKind::Transport,
            slots: Some(slots),
            admission: ContainAdmission::InfantryOnly,
            passengers_allowed_to_fire: true,
            ..Default::default()
        };
        game_logic.definitions.templates.insert(name.into(), payload);
        let rider = game_logic
            .create_object(name, Team::China, pos)
            .expect("physical test bunker");
        game_logic.attach_overlord_portable_occupant(id, rider);
    }
    id
}

/// Residual GLA Battle Bus template (TransportContain Slots=8 residual).
/// Fail-closed: not SlowDeath undeath / multi-door exit matrix.

/// Residual GLA Battle Bus template (TransportContain Slots=8 residual).
/// Fail-closed: not SlowDeath undeath / multi-door exit matrix.
pub(super) fn ensure_test_battle_bus_template(game_logic: &mut GameLogic) {
    if game_logic.definitions.templates.contains_key("GLAVehicleBattleBus") {
        return;
    }

    let mut bus = ThingTemplate::new("GLAVehicleBattleBus");
    bus.add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(400.0)
        .set_cost(1000, 0);
    game_logic
        .definitions.templates
        .insert("GLAVehicleBattleBus".to_string(), bus);
}

/// Spawn residual GLA Battle Bus with C++ TransportContain residual installed.

/// Spawn residual GLA Battle Bus with C++ TransportContain residual installed.
pub(super) fn create_test_battle_bus(game_logic: &mut GameLogic, pos: Vec3) -> ObjectId {
    ensure_test_battle_bus_template(game_logic);
    let id = game_logic
        .create_object("GLAVehicleBattleBus", Team::GLA, pos)
        .expect("GLAVehicleBattleBus");
    // create_object auto-installs Battle Bus residual via template name.
    // Fail-closed reinstall for test honesty if auto-bind missed.
    if let Some(obj) = game_logic.host_object_mut(id) {
        if !obj.is_battle_bus_style_container() {
            obj.install_battle_bus_transport();
        }
    }
    id
}

/// Residual GLA Tunnel Network structure (TunnelContain MaxTunnelCapacity=10).
/// Fail-closed: not GuardTunnelNetwork AI / CaveSystem / TimeForFullHeal.

/// Residual GLA Tunnel Network structure (TunnelContain MaxTunnelCapacity=10).
/// Fail-closed: not GuardTunnelNetwork AI / CaveSystem / TimeForFullHeal.
pub(super) fn ensure_test_tunnel_network_template(game_logic: &mut GameLogic) {
    if game_logic.definitions.templates.contains_key("GLATunnelNetwork") {
        return;
    }
    let mut tunnel = ThingTemplate::new("GLATunnelNetwork");
    // Retail GLATunnelNetwork authors Body/Contain = TunnelContain.
    tunnel.transport.contain_module.kind = crate::game_logic::ContainModuleKind::Tunnel;
    tunnel
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(1000.0)
        .set_cost(800, 0);
    // Retail Object GLATunnelNetwork authors Body = TunnelContain
    // (ContainMax 10).  Authoring the module kind keeps the tunnel out of the
    // GarrisonContain branch (`is_garrison_contain`, orders.rs:798) so exit
    // walks the OpenContain ExitStart/End path instead of the Idle drop, and
    // occupants stay DISABLED_HELD per TunnelContain::isGarrisonable FALSE.
    tunnel.transport.contain_module.kind = crate::game_logic::ContainModuleKind::Tunnel;
    tunnel.transport.contain_module.slots = Some(10);
    game_logic
        .definitions.templates
        .insert("GLATunnelNetwork".to_string(), tunnel);
}

/// Spawn residual GLA Tunnel Network entrance with TunnelContain residual.
pub(super) fn create_test_tunnel_network(game_logic: &mut GameLogic, pos: Vec3) -> ObjectId {
    ensure_test_tunnel_network_template(game_logic);
    let id = game_logic
        .create_object("GLATunnelNetwork", Team::GLA, pos)
        .expect("GLATunnelNetwork");
    if let Some(obj) = game_logic.host_object_mut(id) {
        // The authored TunnelContain kind already marks the template
        // tunnel-style; install unconditionally so the entrance carries the
        // shared MaxTunnelCapacity building_data pool residual.
        obj.install_tunnel_network(10);
    }
    id
}

/// Residual AirF Combat Chinook template (TransportContain Slots=8 + fire residual).
/// Fail-closed: not ChinookAIUpdate ropes / supply / rappel / combat drop.

/// Residual AirF Combat Chinook template (TransportContain Slots=8 + fire residual).
/// Fail-closed: not ChinookAIUpdate ropes / supply / rappel / combat drop.
pub(super) fn ensure_test_combat_chinook_template(game_logic: &mut GameLogic) {
    if game_logic
        .definitions.templates
        .contains_key("AirF_AmericaVehicleChinook")
    {
        return;
    }

    let mut chinook = ThingTemplate::new("AirF_AmericaVehicleChinook");
    chinook
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Aircraft)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(350.0)
        .set_cost(1200, 0);
    crate::game_logic::host_combat_chinook::author_combat_chinook_contain(&mut chinook);
    game_logic
        .definitions.templates
        .insert("AirF_AmericaVehicleChinook".to_string(), chinook);
}

/// Spawn residual AirF Combat Chinook with TransportContain residual installed.

/// Spawn residual AirF Combat Chinook with TransportContain residual installed.
pub(super) fn create_test_combat_chinook(game_logic: &mut GameLogic, pos: Vec3) -> ObjectId {
    ensure_test_combat_chinook_template(game_logic);
    let id = game_logic
        .create_object("AirF_AmericaVehicleChinook", Team::USA, pos)
        .expect("AirF_AmericaVehicleChinook");
    let frame = game_logic.get_current_frame() as u32;
    if let Some(obj) = game_logic.host_object_mut(id) {
        if !obj.is_combat_chinook_style_container() {
            obj.install_combat_chinook_transport(frame);
        }
    }
    id
}

/// Residual China Listening Outpost template (detect 300 + transport Slots=2).
/// Fail-closed: not IR FX / multi-door / RIDERS_ATTACKING uncloak matrix.

/// Residual China Listening Outpost template (detect 300 + transport Slots=2).
/// Fail-closed: not IR FX / multi-door / RIDERS_ATTACKING uncloak matrix.
pub(super) fn ensure_test_listening_outpost_template(game_logic: &mut GameLogic) {
    if game_logic
        .definitions.templates
        .contains_key("ChinaVehicleListeningOutpost")
    {
        return;
    }
    let mut outpost = ThingTemplate::new("ChinaVehicleListeningOutpost");
    outpost
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(240.0)
        .set_cost(800, 0);
    // Authored `Behavior = StealthUpdate` (InnateStealth, MOVING forbidden).
    outpost.stealth.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        innate_stealth: true,
        stealth_delay_frames:
            crate::game_logic::host_listening_outpost::LISTENING_OUTPOST_STEALTH_DELAY_FRAMES,
        forbidden_conditions: crate::game_logic::object::StealthForbiddenConditions::MOVING,
        ..Default::default()
    });
    game_logic
        .definitions.templates
        .insert("ChinaVehicleListeningOutpost".to_string(), outpost);
}

/// Started China Listening Outpost with detect + transport behavior.
/// Factory admission followed by the first due TransportContain payload update.
pub(super) fn create_test_listening_outpost(game_logic: &mut GameLogic, pos: Vec3) -> ObjectId {
    ensure_test_listening_outpost_template(game_logic);
    let id = game_logic
        .create_object("ChinaVehicleListeningOutpost", Team::China, pos)
        .expect("ChinaVehicleListeningOutpost");
    let frame = game_logic.get_current_frame() as u32;
    if let Some(obj) = game_logic.host_object_mut(id) {
        if !obj.is_listening_outpost_style_container() {
            obj.install_listening_outpost_transport(frame);
        }
    }
    // A started transport fixture includes its first due TransportContain
    // update. Factory-only timing tests use create_object directly instead.
    game_logic.timing.frame = game_logic.timing.frame.max(1);
    game_logic
        .update_initial_transport_payloads_with_effects(&mut Default::default())
        .expect("first transport payload update");
    id
}

/// Residual China Troop Crawler template (TransportContain Slots=8 residual).

/// Residual China Troop Crawler template (TransportContain Slots=8 residual).
pub(super) fn ensure_test_troop_crawler_template(game_logic: &mut GameLogic) {
    if game_logic
        .definitions.templates
        .contains_key("ChinaVehicleTroopCrawler")
    {
        return;
    }
    let mut crawler = ThingTemplate::new("ChinaVehicleTroopCrawler");
    crawler
        .add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(240.0)
        .set_cost(1400, 0)
        // Retail WeaponSet PRIMARY (object_hit keys on it).
        .set_primary_weapon_name(crate::game_logic::host_troop_crawler::TROOP_CRAWLER_ASSAULT_WEAPON)
        // Authored WeaponSet PRIMARY (no create-time name peel).
        .set_primary_weapon(crate::game_logic::host_troop_crawler::troop_crawler_assault_weapon());
    crawler.vision.sight_range = 175.0;
    game_logic
        .definitions.templates
        .insert("ChinaVehicleTroopCrawler".to_string(), crawler);
}

/// Started China Troop Crawler with transport, detector, and assault behavior.
/// Factory admission followed by the first due TransportContain payload update.
pub(super) fn create_test_troop_crawler(game_logic: &mut GameLogic, pos: Vec3) -> ObjectId {
    ensure_test_troop_crawler_template(game_logic);
    let id = game_logic
        .create_object("ChinaVehicleTroopCrawler", Team::China, pos)
        .expect("ChinaVehicleTroopCrawler");
    if let Some(obj) = game_logic.host_object_mut(id) {
        if !obj.is_troop_crawler_style_container() {
            obj.install_troop_crawler_transport();
        }
    }
    // Mapless stand-in for the retail StealthDetectorUpdate module
    // (DetectionRange 175 / DetectionRate 500ms) this hand-built template lacks.
    author_test_stealth_detector(
        game_logic,
        id,
        crate::game_logic::host_troop_crawler::TROOP_CRAWLER_DETECTION_RANGE,
        15,
    );
    // A started transport fixture includes its first due TransportContain
    // update. Factory-only timing tests use create_object directly instead.
    game_logic.timing.frame = game_logic.timing.frame.max(1);
    game_logic
        .update_initial_transport_payloads_with_effects(&mut Default::default())
        .expect("first transport payload update");
    id
}

pub(super) fn ensure_test_repair_pad_template(game_logic: &mut GameLogic) {
    if game_logic.definitions.templates.contains_key("TestRepairPad") {
        return;
    }

    let mut repair_pad = ThingTemplate::new("TestRepairPad");
    repair_pad.docking.repair_dock_frames_for_full_heal = Some(150.0);
    repair_pad
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::RepairPad)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(1000.0)
        .set_cost(500, -1);
    game_logic
        .definitions.templates
        .insert("TestRepairPad".to_string(), repair_pad);
}

pub(super) fn ensure_test_heal_pad_template(game_logic: &mut GameLogic) {
    if game_logic.definitions.templates.contains_key("TestHealPad") {
        return;
    }

    let mut heal_pad = ThingTemplate::new("TestHealPad");
    heal_pad
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::HealPad)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(900.0)
        .set_cost(400, -1);
    // C++ heal pads are not proximity aura buildings: the service target is
    // an authored OpenContain/HealContain.  Retail barracks use a 2000ms
    // TimeForFullHeal (60 logic frames) and admit infantry by ContainMax.
    heal_pad.transport.contain_module = crate::game_logic::ContainModuleMetadata {
        kind: crate::game_logic::ContainModuleKind::Heal,
        slots: Some(10),
        admission: crate::game_logic::ContainAdmission::InfantryOnly,
        frames_for_full_heal: Some(60),
        ..Default::default()
    };
    game_logic
        .definitions.templates
        .insert("TestHealPad".to_string(), heal_pad);
}

pub(super) fn ensure_test_airfield_template(game_logic: &mut GameLogic) {
    if game_logic.definitions.templates.contains_key("TestAirfield") {
        return;
    }

    let mut airfield = ThingTemplate::new("TestAirfield");
    airfield
        .add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::FSAirfield)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(1200.0)
        .set_cost(1000, -2);
    // C++ airfields always author ParkingPlaceBehavior; production
    // production-gates fail closed without authored stall metadata.
    airfield.docking.parking_place = Some(crate::game_logic::ParkingPlaceMetadata {
        num_rows: 2,
        num_cols: 2,
        approach_height: 50.0,
        landing_deck_height_offset: 0.0,
        has_runways: true,
        park_in_hangars: true,
        heal_amount_per_second: 10.0,
    });
    game_logic
        .definitions.templates
        .insert("TestAirfield".to_string(), airfield);
}

pub(super) fn ensure_test_player_for_team(game_logic: &mut GameLogic, team: Team) {
    // C++ default-team names derive from the exact player name. Distinct
    // receiving players must not accidentally share one default prototype.
    let (player_id, player_name) = match team {
        Team::USA => (0, "TestPlayer"),
        Team::China => (1, "TestPlayerChina"),
        Team::GLA => (2, "TestPlayerGLA"),
        Team::Neutral => (3, "TestPlayerNeutral"),
    };

    if game_logic.get_player(player_id).is_none() {
        let mut player =
            Player::new(player_id, team, player_name, true).with_script_identity(player_name);
        player.resources.supplies = 100_000;
        player.power_available = 100;
        player.resources.power = 100;
        game_logic.add_player(player);
    }
}

pub(super) fn setup_ground_attacker(
    game_logic: &mut GameLogic,
    position: Vec3,
    target_location: Vec3,
) -> ObjectId {
    ensure_test_tank_template(game_logic);
    let attacker_id = game_logic
        .create_object("TestTank", Team::USA, position)
        .expect("attacker should be created from template");

    let frame = game_logic.timing.frame;
    let attacker = game_logic
        .host_object_mut(attacker_id)
        .expect("attacker should exist");
    attacker.set_force_attack(true);
    attacker.set_target_location(
        Some(target_location),
        frame,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    attacker.set_ai_state(
        AIState::AttackingGround,
        frame,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    attacker.set_status_attacking(true);
    // The tank template authors no weapon: arm the instance's slots from the stated
    // stats so the WeaponSet (anti masks, ranges, reload) sees a real primary.
    crate::fixture_content::arm_with_stats(
        attacker,
        crate::game_logic::Weapon {
            damage: 40.0,
            range: 150.0,
            reload_time: 0.25,
            last_fire_time: 0.0,
            // A ground shot has no victim: it harms only through the weapon's
            // PrimaryDamageRadius around the impact point.
            splash_radius: 10.0,
            // WeaponSpeed 0 authors the instant-hit sentinel; the default 200/s
            // would delay the 15-unit shot by three frames (Weapon.cpp:1006).
            projectile_speed: 0.0,
            ..Default::default()
        },
    );

    attacker_id
}

pub(super) fn ensure_test_saboteur_template(game_logic: &mut GameLogic) {
    if game_logic.definitions.templates.contains_key("GLAInfantrySaboteur") {
        return;
    }
    let mut t = ThingTemplate::new("GLAInfantrySaboteur");
    t.add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(120.0)
        .set_cost(800, 0);
    game_logic.admit_default_locomotors_if_unadmitted();
    t.set_locomotor_name(crate::game_logic::locomotor_bootstrap::BASIC_HUMAN_LOCOMOTOR);
    game_logic
        .definitions.templates
        .insert("GLAInfantrySaboteur".to_string(), t);
}

pub(super) fn ensure_test_power_plant_template(game_logic: &mut GameLogic) {
    if game_logic.definitions.templates.contains_key("AmericaPowerPlant") {
        return;
    }
    let mut t = ThingTemplate::new("AmericaPowerPlant");
    t.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::FSPower)
        .add_kind_of(KindOf::PowerPlant)
        .set_health(1500.0);
    game_logic
        .definitions.templates
        .insert("AmericaPowerPlant".to_string(), t);
}

pub(super) fn ensure_test_war_factory_template(game_logic: &mut GameLogic) {
    if game_logic.definitions.templates.contains_key("AmericaWarFactory") {
        return;
    }
    let mut t = ThingTemplate::new("AmericaWarFactory");
    t.add_kind_of(KindOf::Structure)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::FSWarFactory)
        .set_health(2000.0);
    game_logic
        .definitions.templates
        .insert("AmericaWarFactory".to_string(), t);
}

/// Residual: GLA Saboteur power-plant brownout after reach (consumed).

/// Residual helper: ensure ChinaInfantryBlackLotus / TestBlackLotus template.
pub(super) fn ensure_test_black_lotus_template(game_logic: &mut GameLogic) {
    if game_logic.definitions.templates.contains_key("ChinaInfantryBlackLotus") {
        return;
    }
    let mut t = ThingTemplate::new("ChinaInfantryBlackLotus");
    t.add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .add_kind_of(KindOf::Hero)
        .set_health(200.0)
        .set_cost(1500, 0);
    // Retail BlackLotus authors the three leftover SpecialAbility modules
    // (steal / disable / capture). The host prep channel consumes the typed
    // charge at preparation (C++ SpecialPower.cpp:308 fail-closed: no
    // any-unit fallback), so the bare fixture cannot progress past unpack
    // without them. ReloadTime 0 keeps the tests deterministic (spawn-ready,
    // like C++ modules with no authored recharge).
    use crate::command_system::SpecialPowerType;
    use crate::game_logic::{SpecialPowerModuleKind, SpecialPowerModuleMetadata};
    for (template, power) in [
        (
            "SpecialAbilityBlackLotusStealCashHack",
            SpecialPowerType::BlackLotusStealCash,
        ),
        (
            "SpecialAbilityBlackLotusDisableVehicleHack",
            SpecialPowerType::BlackLotusDisableVehicle,
        ),
        (
            "SpecialAbilityBlackLotusCaptureBuilding",
            SpecialPowerType::BlackLotusCaptureBuilding,
        ),
    ] {
        t.powers.special_power_modules.push(SpecialPowerModuleMetadata {
            source_index: 0,
            module_tag: None,
            module_kind: SpecialPowerModuleKind::SpecialAbility,
            special_power_template: template.into(),
            special_power_template_id: 1,
            command_power: Some(power),
            reload_time_frames: 0,
            required_science: None,
            public_timer: false,
            shared_n_sync: false,
            shortcut_power: false,
            update_module_starts_attack: true,
            starts_paused: false,
            scripted_special_power_only: false,
            cash_bounty: None,
            reference_object: None,
});
    }
    game_logic.admit_default_locomotors_if_unadmitted();
    t.set_locomotor_name(crate::game_logic::locomotor_bootstrap::BASIC_HUMAN_LOCOMOTOR);
    game_logic
        .definitions.templates
        .insert("ChinaInfantryBlackLotus".to_string(), t);
}

/// Use the retail Turret declaration that drives the C++ ctor's initial pose.
pub(super) fn author_strategy_center_turret(template: &mut ThingTemplate) {
    let mut parser = crate::assets::IniParser::new();
    parser
        .parse_ini_content(
            r#"
Object AmericaStrategyCenter
 Behavior = AIUpdateInterface FixtureStrategyCenterAI
  Turret
   TurretTurnRate = 60
   TurretPitchRate = 60
   AllowsPitch = Yes
   InitiallyDisabled = Yes
   NaturalTurretAngle = -90
   NaturalTurretPitch = 45
   MinIdleScanAngle = 0
   MaxIdleScanAngle = 60
   MinIdleScanInterval = 500
   MaxIdleScanInterval = 1000
   ControlledWeaponSlots = PRIMARY
  End
 End
End
"#,
            "strategy-center-turret.ini",
        )
        .unwrap();
    let definition = parser.get_definition("AmericaStrategyCenter").unwrap();
    template.modules.turret_spawn_definition =
        Some(Box::new(crate::game_logic::object::turret_spawn_for_receiving_definition(definition)));
}

/// EmpPulse is not a superweapon residual strike (separate disable residual path).

/// Advance Strategy Center door residual through AnimationTime frames to ACTIVE.
pub(super) fn advance_battle_plan_door_to_active(game_logic: &mut GameLogic) {
    use crate::game_logic::host_strategy_center::BATTLE_PLAN_ANIMATION_FRAMES;
    game_logic.timing.frame = game_logic
        .timing.frame
        .saturating_add(BATTLE_PLAN_ANIMATION_FRAMES);
    let _ = game_logic.tick_battle_plan_door();
}

/// Advance pack (210) then unpack (210) for a plan switch residual.

/// Advance pack (210) then unpack (210) for a plan switch residual.
pub(super) fn advance_battle_plan_switch_to_active(game_logic: &mut GameLogic) {
    advance_battle_plan_door_to_active(game_logic); // pack complete → IDLE
    advance_battle_plan_door_to_active(game_logic); // IDLE update → unpack
    advance_battle_plan_door_to_active(game_logic); // unpack complete → ACTIVE
}

/// Residual: USA Strategy Center battle plans apply army residual bonuses.
///
/// C++ BattlePlanUpdate::setBattlePlan → Player::changeBattlePlan after unpack ACTIVE:
/// Bombardment DAMAGE 120%, HoldTheLine armor 0.9, SearchAndDestroy RANGE 120%.
/// Fail-closed: not full turret pitch matrix / vision-object residual.

/// Observed residual damage under default DAMAGE_AUTHORITY (HP log) or host HP delta.

/// Observed supplies under ECONOMY_AUTHORITY (effective includes pending delta).
/// Observed residual damage under default DAMAGE_AUTHORITY (HP log) or host HP delta.

/// Observed supplies under ECONOMY_AUTHORITY (effective includes pending delta).
pub(super) fn test_observed_supplies(player: &crate::game_logic::Player) -> u32 {
    player.effective_supplies()
}

pub(super) fn test_observed_damage_to(
    health_events: &crate::game_logic::HostHealthEvents,
    target: ObjectId,
    hp_before: f32,
    hp_after: f32,
) -> f32 {
    (hp_before - hp_after).max(0.0)
}

// -----------------------------------------------------------------------
// Bomb Truck disguise (SpecialAbilityDisguiseAsVehicle)
// Fail-closed: not full StealthUpdate transition opacity / model swap.
// -----------------------------------------------------------------------

/// Spawn both players before their units so orders and disguises use the
/// controllers assigned by normal object creation.
pub(super) fn gla_vs_usa_world() -> GameLogic {
    let mut world = GameLogic::new();
    ensure_test_player_for_team(&mut world, Team::GLA);
    ensure_test_player_for_team(&mut world, Team::USA);
    world
}

pub(super) fn ensure_test_bomb_truck_template(game_logic: &mut GameLogic) {
    if game_logic.definitions.templates.contains_key("TestBombTruck") {
        return;
    }
    let mut t = ThingTemplate::new("TestBombTruck");
    t.add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(200.0)
        .set_cost(1200, 0);
    t.stealth.stealth_update = Some(crate::game_logic::object::StealthUpdateData {
        innate_stealth: false,
        disguises_as_team: true,
        disguise_transition_frames: 60,
        disguise_reveal_transition_frames: 30,
        // Retail GLAVehicleBombTruck StealthUpdate RevealDistanceFromTarget = 100.
        reveal_distance_from_target: 100.0,
        ..Default::default()
    });
    t.stealth.stealth_disguise_fx = Some("FX_BombTruckDisguise".into());
    t.stealth.stealth_disguise_reveal_fx = Some("FX_BombTruckDisguiseReveal".into());
    game_logic.definitions.templates.insert("TestBombTruck".to_string(), t);
}

/// Advance disguise transition residual past halfpoint (model swap).

/// Advance disguise transition residual past halfpoint (model swap).
pub(super) fn advance_disguise_halfpoint(game_logic: &mut GameLogic, ids: &[ObjectId]) {
    use crate::game_logic::host_bomb_truck_disguise::BOMB_TRUCK_DISGUISE_TRANSITION_FRAMES;
    let frames = (BOMB_TRUCK_DISGUISE_TRANSITION_FRAMES / 2).saturating_add(1);
    for _ in 0..frames {
        game_logic
            .update_ai(ids, 1.0 / 30.0)
            .expect("receiving AI operation succeeds");
    }
}

/// C++ `StealthDetectorUpdate` ctor staggers first wake; run detection at that frame.
pub(super) fn run_detector_first_scan(game_logic: &mut GameLogic, detector_id: ObjectId) {
    let due = game_logic
        .host_object(detector_id)
        .map(|o| o.sensors.detector.next_scan_frame)
        .unwrap_or(0)
        .max(1);
    game_logic.timing.frame = due;
    game_logic.update_stealth_and_detection().unwrap();
}

/// Advance disguise reveal transition residual past halfpoint.

/// Advance disguise reveal transition residual past halfpoint.
pub(super) fn advance_disguise_reveal_halfpoint(game_logic: &mut GameLogic, ids: &[ObjectId]) {
    use crate::game_logic::host_bomb_truck_disguise::BOMB_TRUCK_DISGUISE_REVEAL_TRANSITION_FRAMES;
    let frames = (BOMB_TRUCK_DISGUISE_REVEAL_TRANSITION_FRAMES / 2).saturating_add(1);
    for _ in 0..frames {
        game_logic
            .update_ai(ids, 1.0 / 30.0)
            .expect("receiving AI operation succeeds");
    }
}

/// Residual: DisguiseAsVehicle on bomb truck → DISGUISED + stealthed,
/// apparent team for enemies = disguise team; auto-target skips same-team.
// -----------------------------------------------------------------------
// China Helix NapalmBomb special ability
// Fail-closed: not full SpecialObject fall / Firestorm expand animation.
// -----------------------------------------------------------------------

pub(super) fn ensure_test_helix_template(game_logic: &mut GameLogic) {
    if game_logic.definitions.templates.contains_key("TestHelix") {
        return;
    }
    let mut t = ThingTemplate::new("TestHelix");
    t.add_kind_of(KindOf::Vehicle)
        .add_kind_of(KindOf::Aircraft)
        .add_kind_of(KindOf::Selectable)
        .add_kind_of(KindOf::Attackable)
        .set_health(300.0);
    game_logic.definitions.templates.insert("TestHelix".to_string(), t);
}

/// Author the retail `VeterancyCrateCollide` pilot module on a hand-built
/// pilot template.  C++ `PilotFindVehicleUpdate` / `VeterancyCrateCollide`
/// gate re-crew on the authored module, not the basename
/// (VeterancyCrateCollide.cpp: IsPilot, RequiredKindOf = VEHICLE,
/// ForbiddenKindOf = DOZER, RangeOfEffect = 0, AddsOwnerVeterancy = Yes,
/// plus the companion `VeterancyGainCreate` StartingLevel that retail
/// AmericaInfantryPilot authors).
pub(super) fn author_pilot_recrew_module(template: &mut ThingTemplate) {
    template.destruction.veterancy_crate_collide = Some(VeterancyCrateCollideMetadata {
        is_pilot: true,
        required_kind_of_vehicle: true,
        forbidden_kind_of_dozer: true,
        effect_range: Some(0.0),
        adds_owner_veterancy: true,
        starting_level: Some(VeterancyLevel::Veteran),
    });
}

pub(super) fn author_pilot_find_vehicle(template: &mut ThingTemplate) {
    use crate::game_logic::host_usa_pilot::{
        PILOT_FIND_VEHICLE_MIN_HEALTH, PILOT_FIND_VEHICLE_SCAN_FRAMES,
        PILOT_FIND_VEHICLE_SCAN_RANGE,
    };

    author_pilot_recrew_module(template);
    template.destruction.pilot_find_vehicle = Some(PilotFindVehicleMetadata {
        scan_frames: PILOT_FIND_VEHICLE_SCAN_FRAMES,
        scan_range: PILOT_FIND_VEHICLE_SCAN_RANGE,
        min_health: PILOT_FIND_VEHICLE_MIN_HEALTH,
    });
}

pub(super) fn pilot_find_vehicle_test_world(human: bool) -> (GameLogic, ObjectId) {
    let mut world = GameLogic::new();
    world.add_player(Player::new(0, Team::USA, "PilotOwner", human));
    ensure_test_tank_template(&mut world);
    world.definitions.templates.get_mut("TestTank").unwrap().veterancy.is_trainable = true;

    let mut pilot = ThingTemplate::new("AuthoredPilot");
    pilot
        .add_kind_of(KindOf::Infantry)
        .add_kind_of(KindOf::Selectable)
        .set_health(100.0);
    author_pilot_find_vehicle(&mut pilot);
    pilot.veterancy.is_trainable = true;
    pilot.set_locomotor_name(crate::game_logic::locomotor_bootstrap::BASIC_HUMAN_LOCOMOTOR);
    world.definitions.templates.insert("AuthoredPilot".into(), pilot);
    let id = world
        .create_object_for_player("AuthoredPilot", 0, Vec3::ZERO)
        .unwrap();
    assert_eq!(
        world.host_object(id).unwrap().veterancy.experience.level,
        VeterancyLevel::Veteran
    );
    (world, id)
}

/// Advance the normal AI, pathfinding and locomotor phases after aiEnter.
pub(super) fn drive_pilot_to_vehicle(logic: &mut GameLogic, pilot: ObjectId, vehicle: ObjectId) {
    for _ in 0..120 {
        assert_eq!(logic.host_object(pilot).unwrap().targeting.target, Some(vehicle));
        logic.update_with_dt_budget(LOGIC_FRAME_TIMESTEP, 1);
        if logic.host_object(pilot).is_none_or(|pilot| !pilot.is_alive()) {
            return;
        }
    }
    let actor = logic.host_object(pilot).unwrap();
    let target = logic.host_object(vehicle).unwrap();
    panic!(
        "pilot failed to reach its vehicle at frame {}: pilot {:?}, vehicle {:?}, path nodes {}, waiting {}",
        logic.timing.frame,
        actor.get_position(),
        target.get_position(),
        actor.movement.path.len(),
        actor.motion.navigation.waiting_for_path,
    );
}

/// Author a retail-shaped `EjectPilotDie` module on a hand-built vehicle
/// template.  Retail INIZH (e.g. AmericaVehicleHumvee) authors
/// `GroundCreationList = OCL_EjectPilotOnGround` /
/// `AirCreationList = OCL_EjectPilotViaParachute` with the DieMux filter
/// carried by the caller; module `InvulnerableTime` keeps its 0 default
/// (C++ EjectPilotDie.cpp: the selected OCL owns the real grant).
pub(super) fn author_eject_pilot_die_module(
    template: &mut ThingTemplate,
    death_types: EjectPilotDeathTypes,
    veterancy_levels: EjectPilotVeterancyLevels,
    exempt_status: EjectPilotExemptStatus,
) {
    template.destruction.eject_pilot_die = Some(EjectPilotDieMetadata {
        ground_creation_list: Some(EjectPilotCreationList::OnGround),
        air_creation_list: Some(EjectPilotCreationList::ViaParachute),
        invulnerable_time_ms: Some(0),
        death_types,
        veterancy_levels,
        exempt_status,
        required_status: EjectPilotRequiredStatus::None,
    });
}

/// Admit the two retail `ObjectCreationList.ini` EjectPilot blocks into the
/// fixture's own world.
/// `InvulnerableTime` is authored in ms and parsed as frames at 30 FPS
/// (2000 ms → 60f).  Idempotent: repeated loads write identical nuggets.
pub(super) fn register_retail_eject_pilot_ocls(game_logic: &mut GameLogic) {
    const RETAIL_EJECT_PILOT_OCLS: &str = r#"
ObjectCreationList OCL_EjectPilotOnGround
  CreateObject
    ObjectNames = AmericaInfantryPilot
    Count = 1
    IgnorePrimaryObstacle = Yes
    InheritsVeterancy = Yes
    Disposition = RANDOM_FORCE
    MinForceMagnitude = 2
    MaxForceMagnitude = 3
    MinForcePitch = 50
    MaxForcePitch = 60
    SpinRate = 0
    InvulnerableTime = 2000ms
    RequiresLivePlayer = Yes
  End
End

ObjectCreationList OCL_EjectPilotViaParachute
  CreateObject
    ObjectNames = AmericaInfantryPilot
    Count = 1
    PutInContainer = AmericaParachute
    IgnorePrimaryObstacle = Yes
    InheritsVeterancy = Yes
    Disposition = RANDOM_FORCE
    MinForceMagnitude = 10
    MaxForceMagnitude = 12
    MinForcePitch = 50
    MaxForcePitch = 60
    SpinRate = 0
    InvulnerableTime = 2000ms
    RequiresLivePlayer = Yes
  End
End
"#;
    game_logic
        .apply_receiving_ocl_overrides(&[RETAIL_EJECT_PILOT_OCLS.to_owned()])
        .expect("receiving retail EjectPilot lists");
}

/// Ensure the shared ejection fixture: retail OCLs registered, the
/// `AmericaInfantryPilot` Object template (OCL_EjectPilot* ObjectNames
/// target), and a live owning USA player (C++ EjectPilotDie requires a live
/// source controller, `RequiresLivePlayer = Yes`).
pub(super) fn ensure_eject_pilot_fixture(game_logic: &mut GameLogic) {
    register_retail_eject_pilot_ocls(game_logic);
    let eject_pilot_template = crate::game_logic::host_usa_pilot::EJECT_PILOT_TEMPLATE;
    if !game_logic.definitions.templates.contains_key(eject_pilot_template) {
        let mut pilot_tpl = ThingTemplate::new(eject_pilot_template);
        pilot_tpl
            .add_kind_of(KindOf::Infantry)
            .add_kind_of(KindOf::Selectable)
            .set_health(100.0);
        pilot_tpl.veterancy.is_trainable = true;
        game_logic
            .definitions.templates
            .insert(eject_pilot_template.to_string(), pilot_tpl);
    }
    if game_logic.get_player(0).is_none() {
        game_logic.add_player(Player::new(0, Team::USA, "USA", true));
    }
}

/// Author a retail `SpecialPower` module record on a hand-built template
/// (OCLSpecialPower behavior + loaded SpecialPowerTemplate).  C++ refuses an
/// any-unit fallback when the object carries no SpecialPowerModule
/// (SpecialPower.cpp:308 canUseSpecialPower), so command-driven casts need
/// the authored module even on test fixtures.
pub(super) fn author_superweapon_special_power_module(
    game_logic: &mut GameLogic,
    template_name: &str,
    command_power: crate::command_system::SpecialPowerType,
    special_power_template: &str,
    reload_time_frames: u32,
) {
    use crate::game_logic::{SpecialPowerModuleKind, SpecialPowerModuleMetadata};
    let Some(template) = game_logic.definitions.templates.get_mut(template_name) else {
        panic!("template {template_name} must exist before authoring its module");
    };
    template
        .powers.special_power_modules
        .push(SpecialPowerModuleMetadata {
            source_index: 0,
            module_tag: Some(format!("ModuleTag_{}", special_power_template)),
            module_kind: SpecialPowerModuleKind::OclSpecialPower,
            special_power_template: special_power_template.into(),
            special_power_template_id: 1,
            command_power: Some(command_power),
            reload_time_frames,
            required_science: None,
            public_timer: false,
            shared_n_sync: false,
            shortcut_power: false,
            update_module_starts_attack: false,
            starts_paused: false,
            scripted_special_power_only: false,
            cash_bounty: None,
            reference_object: None,
});
}

/// Mapless fixtures have no admitted module list; this stands in for an
/// authored `StealthDetectorUpdate` (range, DetectionRate frames) including
/// its constructor scan stagger. Production detectors come only from the
/// authored module (`Object::install_authored_stealth_detector`).
pub(super) fn author_test_stealth_detector(
    game_logic: &mut GameLogic,
    id: ObjectId,
    range: f32,
    rate_frames: u32,
) {
    let frame = game_logic.timing.frame;
    let random = game_logic.timing.logic_random.clone();
    if let Some(obj) = game_logic.host_object_mut(id) {
        obj.set_detector_state(true, range, rate_frames);
        obj.apply_stealth_detector_ctor_stagger(frame, &random);
    }
}

/// One combat frame as the simulation tick runs it: direct combat, then the
/// WeaponSpeed-delayed damage and projectile impacts the authored shot
/// operation scheduled (C++ WeaponStore::update / ProjectileUpdate).
pub(super) fn step_authored_combat(game_logic: &mut GameLogic, ids: &[ObjectId]) {
    game_logic
        .update_combat(ids, LOGIC_FRAME_TIMESTEP)
        .expect("combat frame");
    game_logic.apply_owned_projectileless_delayed_damage().unwrap();
    let _ = game_logic.update_owned_projectile_impacts(LOGIC_FRAME_TIMESTEP).unwrap();
}

/// Admit authored module/weapon content for older mapless PDL behavior tests.
pub(super) fn author_test_point_defense(
    world: &mut GameLogic, carrier: ObjectId, modules: usize,
    range: u32, delay_ms: u32, secondary: bool, laser: &str,
) {
    for (id, team, name) in [(1, Team::USA, "PDL owner"), (2, Team::GLA, "PDL enemy"), (3, Team::China, "PDL enemy 2")] {
        let mut player = Player::new(id, team, name, id == 1);
        player.alliance_team = id as i32;
        for other in 1..=3 { if other != id {
            player.set_map_relationship(other, game_engine::common::game_common::Relationship::Enemies);
        }}
        world.add_player(player);
    }
    let name = world.host_object(carrier).unwrap().identity.template_name.clone();
    let mut source = format!("Object {name}\n");
    for index in 0..modules {
        source.push_str(&format!(" Behavior = PointDefenseLaserUpdate PDL{index}\n WeaponTemplate = FixtureDefense\n PrimaryTargetTypes = SMALL_MISSILE\n {} ScanRange = {}\n ScanRate = 0\n End\n",
            if secondary { "SecondaryTargetTypes = INFANTRY\n" } else { "" }, range + 50));
    }
    source.push_str("End\n");
    let mut parser = crate::assets::IniParser::new();
    parser.parse_ini_content(&source, "pdl-fixture.ini").unwrap();
    world.host_object_mut(carrier).unwrap().template_mut().modules.receiving_object_definition =
        Some(std::sync::Arc::new(parser.get_definition(&name).unwrap().clone()));
    let mut weapons = std::collections::HashMap::new();
    crate::assets::ini_template_loader::parse_weapon_definitions_ini_into(
        &mut weapons,
        &format!("Weapon FixtureDefense\n PrimaryDamage = 100\n DamageType = UNRESISTABLE\n DeathType = NORMAL\n AttackRange = {range}\n WeaponSpeed = 999999\n ProjectileObject = NONE\n DelayBetweenShots = {delay_ms}\n AntiGround = Yes\n LaserName = {laser}\nEnd\n"),
        crate::assets::ini_template_loader::WeaponDefinitionLoadType::Normal,
    );
    world.admit_weapon_content_snapshot(weapons.into_values().map(|w| (w.name.clone(), w)).collect(), &[]).unwrap();
}

pub(super) fn step_test_point_defense(world: &mut GameLogic) {
    for object in world.objects.registered_values_mut() {
        object.owner_player_id = match object.team {
            Team::USA => Some(1), Team::GLA => Some(2), Team::China => Some(3), _ => None,
        };
        if object.is_kind_of(KindOf::Projectile) {
            object.template_mut().add_kind_of(KindOf::SmallMissile);
        }
    }
    world.update_point_defense_intercept().unwrap();
    world.apply_owned_projectileless_delayed_damage().unwrap();
}

/// Dozer and structures authored as Object INI and admitted before any live
/// Object, so the dozer owns its `DozerAIUpdate` module data the way retail
/// `AmericaVehicleDozer` does (DozerAIUpdate.cpp: RepairHealthPercentPerSecond
/// feeds DozerActionDoActionState; newTask only records the request and the
/// dozer machine picks it on its next update, DozerAIUpdate.cpp:1948-2008).
/// Clock starts past frame 0 like a live session (Object.cpp:1905 sole
/// benefactor gate compares `now > expirationFrame`).
pub(super) const ADMITTED_DOZER_INI: &str = "Object TestDozer\nKindOf = VEHICLE DOZER SELECTABLE\nLocomotor = SET_NORMAL AmericaVehicleDozerLocomotor\nBody = ActiveBody Body\nMaxHealth = 300\nInitialHealth = 300\nEnd\nBehavior = DozerAIUpdate DozerAI\nRepairHealthPercentPerSecond = 2\nEnd\nEnd\nObject TestDozerTank\nKindOf = VEHICLE SELECTABLE\nBody = ActiveBody Body\nMaxHealth = 300\nInitialHealth = 300\nEnd\nEnd\nObject TestBuilding\nKindOf = STRUCTURE SELECTABLE\nBuildCost = 0\nBuildTime = 10\nBody = ActiveBody Body\nMaxHealth = 1000\nInitialHealth = 1000\nEnd\nUnitSpecificSounds\nUnderConstruction = BuildingConstructionLoop\nEnd\nEnd\nObject TestPowerPlant\nKindOf = STRUCTURE SELECTABLE\nEnergyProduction = 10\nBody = ActiveBody Body\nMaxHealth = 500\nInitialHealth = 500\nEnd\nEnd\nObject USA_WarFactory\nKindOf = STRUCTURE SELECTABLE FS_WARFACTORY\nBuildCost = 2000\nBuildTime = 10\nBody = ActiveBody Body\nMaxHealth = 1500\nInitialHealth = 1500\nEnd\nEnd\n";

/// Admits the authored dozer content (and the locomotor baseline it walks on) into a
/// still-empty world.
pub(super) fn ensure_admitted_dozer_content(logic: &mut GameLogic) -> Result<(), String> {
    // The dozer walks its authored Locomotor: baseline definitions precede content.
    logic.admit_default_locomotors_if_unadmitted();
    ensure_test_player_for_team(logic, Team::USA);
    logic
        .admit_object_ini_sources([(
            "admitted-dozer-world.ini".to_string(),
            ADMITTED_DOZER_INI.to_string(),
        )])
        .map_err(|error| format!("{error:?}"))
}

/// A completed authored power plant for `player`, so the builder's grid is
/// not the empty (half speed) one: Energy consumption 0 returns production
/// (Energy.cpp getEnergySupplyRatio), so produced > 0 means full speed.
pub(super) fn add_completed_power_plant(logic: &mut GameLogic, player: u32) -> ObjectId {
    let id = logic
        .create_object_for_player("TestPowerPlant", player, glam::Vec3::new(-300.0, 0.0, -300.0))
        .expect("authored power plant");
    let plant = logic.host_object_mut(id).expect("plant");
    plant.set_status_under_construction(false);
    plant.work.construction.percent = 1.0;
    id
}

pub(super) fn admitted_dozer_world() -> GameLogic {
    let mut logic = GameLogic::new();
    logic.timing.frame = 10;
    ensure_admitted_dozer_content(&mut logic).expect("authored dozer content admits");
    logic
}

/// One original logic frame for the listed actors (inherited AI update, then
/// the derived dozer machine).
pub(super) fn drive_dozer_frame(logic: &mut GameLogic, ids: &[ObjectId]) {
    logic.timing.frame += 1;
    logic
        .update_ai(ids, 1.0 / 30.0)
        .expect("receiving AI operation succeeds");
}

/// Whole logic frames (AI, movement, construction) at the original 30 Hz step.
pub(super) fn advance_logic_frames(logic: &mut GameLogic, frames: u32) {
    for _ in 0..frames {
        let _ = logic.update_with_dt(1.0 / 30.0);
    }
}

/// Walks a resumed builder (full logic frames) to the frame its Dozer machine picks the
/// dock, then runs that one AI frame alone so the BUILD action's own audio and state
/// are observed before the session drains its audio queue.
pub(super) fn dock_builder_for_site(logic: &mut GameLogic, site: ObjectId) -> ObjectId {
    use generals_sim::dozer::DozerBuildSubTask;
    let builder = logic
        .host_object(site)
        .and_then(|o| o.work.construction.builder_id)
        .expect("resumed construction records its builder");
    for _ in 0..300 {
        let arrived = logic.host_object(builder).is_some_and(|o| {
            o.ai_state() == AIState::Idle
                && o.work.dozer_tasks.build_sub_task == DozerBuildSubTask::MovingToBuildDockLocation
        });
        if arrived {
            break;
        }
        advance_logic_frames(logic, 1);
    }
    drive_dozer_frame(logic, &[builder, site]);
    builder
}

/// Diagnostic for a builder/site pair (assertion messages only).
pub(super) fn dozer_site_state(logic: &GameLogic, builder: ObjectId, site: ObjectId) -> String {
    let b = logic.host_object(builder);
    let t = logic.host_object(site);
    format!(
        "builder(state={:?} sub={:?} owner={:?} pos={:?}) site(under_construction={:?} builder_id={:?} owner={:?} pct={:?} pos={:?})",
        b.map(|o| o.ai_state()),
        b.map(|o| o.work.dozer_tasks.build_sub_task),
        b.map(|o| o.owner_player_id),
        b.map(|o| o.get_position()),
        t.map(|o| o.status.under_construction),
        t.map(|o| o.work.construction.builder_id),
        t.map(|o| o.owner_player_id),
        t.map(|o| o.work.construction.percent),
        t.map(|o| o.get_position()),
    )
}

pub(super) use crate::fixture_content::retail_ini_text;

/// Original retail Science.ini admitted as this world's science catalog: the
/// receiving facts (host grants, ranks) and the world's own ScienceStore
/// (core PLAYER_GRANT_SCIENCE / PLAYER_PURCHASE_SCIENCE lookup).
pub(super) fn admit_retail_science_catalog(logic: &mut GameLogic) {
    use game_engine::common::rts::science::{ScienceStore, get_science_store_mut};
    use game_engine::common::thing::{
        module_factory::ModuleFactory, receiving_module_content::ReceivingModuleContent,
    };
    let text = retail_ini_text("Science.ini");
    logic
        .definitions.object_content.receiving_module_content
        .get_or_insert_with(|| ReceivingModuleContent::new(ModuleFactory::new()))
        .admit_science_overrides(&[text.clone()])
        .expect("retail Science.ini receiving definitions");
    let mut store = ScienceStore::new();
    store
        .apply_override_text(&text)
        .expect("retail Science.ini core store");
    logic.with_own_services(|| {
        *get_science_store_mut().expect("world ScienceStore") = store;
    });
}

/// Original retail CommandButton.ini + CommandSet.ini admitted to this world
/// (receiving action catalog and the shared control-bar catalog), after its
/// science catalog, the order the shell loads them in.
pub(super) fn admit_retail_command_catalog(logic: &mut GameLogic) {
    admit_retail_science_catalog(logic);
    let mut action_source = String::new();
    for file in ["CommandButton.ini", "CommandSet.ini"] {
        let text = retail_ini_text(file);
        // C++ INI::load into the owning engine's TheControlBar.
        logic.load_own_command_ini_for_test(&text);
        action_source.push_str(&text);
        action_source.push('\n');
    }
    // One admission: each one rebuilds the receiving action catalog from its
    // base, and CommandSet validation needs the CommandButtons beside it.
    logic
        .admit_fixture_command_action_source(&action_source)
        .unwrap_or_else(|error| panic!("admit retail command catalog: {error}"));
}

// Minimal object definitions for tests that exercise the mission scheduler
// without loading INI. Runtime deployment never writes substitute definitions.
impl GameLogic {
    pub(crate) fn install_test_delivery_units(&mut self, units: &[(&str, KindOf)]) {
        for &(name, kind) in units {
            let mut template = ThingTemplate::new(name);
            template.add_kind_of(kind).add_kind_of(KindOf::Selectable)
                .add_kind_of(KindOf::Attackable).set_health(100.0);
            self.definitions.templates.insert(name.to_owned(), template);
        }
    }

    pub(crate) fn install_test_supply_drop(&mut self) {
        use crate::game_logic::host_deliver_payload::{SUPPLY_DROP_CARGO_TRANSPORT, SUPPLY_DROP_PAYLOAD_TEMPLATE};
        self.install_test_delivery_units(&[(SUPPLY_DROP_PAYLOAD_TEMPLATE, KindOf::Resource)]);
        let mut plane = ThingTemplate::new(SUPPLY_DROP_CARGO_TRANSPORT);
        plane.set_health(1000.0)
            .add_kind_of(KindOf::Aircraft)
            .add_kind_of(KindOf::Vehicle)
            .add_kind_of(KindOf::Transport)
            .add_kind_of(KindOf::ForceAttackable);
        self.definitions.templates.insert(SUPPLY_DROP_CARGO_TRANSPORT.into(), plane);
    }

    pub(crate) fn install_test_paradrop(&mut self) {
        self.install_test_delivery_units(&[
            ("AmericaInfantryRanger", KindOf::Infantry),
            ("Infa_AmericaInfantryRanger", KindOf::Infantry),
            ("Tank_AmericaTankCrusader", KindOf::Vehicle),
            ("AmericaJetCargoPlane", KindOf::Aircraft),
            ("AmericaParachute", KindOf::Projectile),
        ]);
    }

    pub(crate) fn install_test_ambush(&mut self) {
        self.install_test_delivery_units(&[
            ("GLAInfantryRebel", KindOf::Infantry),
            ("Chem_GLAInfantryRebel", KindOf::Infantry),
        ]);
    }

    pub(crate) fn install_test_sneak_attack(&mut self) {
        self.install_test_delivery_units(&[
            ("GLASneakAttackTunnelNetwork", KindOf::Structure),
            ("GLASneakAttackTunnelNetworkStart", KindOf::Structure),
        ]);
    }
}
