//! C++ ActiveBody.cpp:640–653 completes scoreTheKill/onDie/DamageFX for each
//! Weapon.cpp:1467 victim before advancing the iterator. These tests live under
//! AssetManager solely to install a real headless authored catalogue privately.
//! Each exact test executes in a fresh harness process; no production test API,
//! GPU initialization, inherited catalogues, or synthetic callback damage.
use super::*;
use crate::game_logic::{GameLogic, ObjectId, Player, Team, VeterancyLevel};
use game_engine::common::ini::INI;
use game_engine::common::ini::ini_damage_fx::init_global_damage_fx_store;
use game_engine::common::ini::ini_fx_list::DispatchedFxNugget;
use glam::Vec3;
use std::time::Duration;

#[derive(Clone, Copy, Debug)]
enum Splash {
    Hit,
    Scatter,
}
impl Splash {
    fn weapon(self) -> &'static str {
        match self {
            Self::Hit => "SplashCompletionHit",
            Self::Scatter => "SplashCompletionScatter",
        }
    }
    fn source(self) -> &'static str {
        match self {
            Self::Hit => "SplashCompletionShooter",
            Self::Scatter => "SplashCompletionScatterShooter",
        }
    }
    fn apply(self, world: &mut GameLogic, source: ObjectId, team: Team, skip: ObjectId) -> u32 {
        // The match's partition phase admits factory births before combat queries.
        world.update_owned_partition_with_effects(&mut Default::default()).unwrap();
        let rule = world.rules.combat_rules.weapon_definitions.as_ref().unwrap()
            .get_shared_by_name(self.weapon()).unwrap().clone();
        match self {
            Self::Hit => world.apply_instant_hit_splash_at(
                Vec3::new(30.0, 0.0, 0.0),
                100.0,
                0.0,
                5.0,
                0.0,
                source,
                team,
                skip,
                Some(&rule),
            ),
            Self::Scatter => world.apply_scatter_miss_splash_at(
                Vec3::new(30.0, 0.0, 0.0),
                100.0,
                5.0,
                source,
                team,
                skip,
                Some(&rule),
            ),
        }.unwrap()
    }
}

// Match the repository's exact-test subprocess isolation: process-wide asset
// OnceLocks cannot be restored after publication. The parent never installs one.
fn isolated(test: &str, run: impl FnOnce()) {
    const CHILD: &str = "GENERALS_SPLASH_COMPLETION_CHILD";
    let module = module_path!().split_once("::").unwrap().1;
    let exact = format!("{module}::{test}");
    if std::env::var(CHILD).ok().as_deref() == Some(exact.as_str()) {
        run();
        return;
    }
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &exact, "--nocapture", "--test-threads=1"])
        .env(CHILD, &exact)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("run isolated exact splash witness");
    let pipes: [Box<dyn Read + Send>; 2] = [
        Box::new(child.stdout.take().unwrap()),
        Box::new(child.stderr.take().unwrap()),
    ];
    let readers = pipes.map(|mut pipe| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            pipe.read_to_end(&mut bytes).unwrap();
            bytes
        })
    });
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    let mut timed_out = false;
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if std::time::Instant::now() >= deadline {
            timed_out = true;
            child.kill().unwrap();
            break child.wait().unwrap();
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let output =
        readers.map(|reader| String::from_utf8_lossy(&reader.join().unwrap()).into_owned());
    assert!(
        !timed_out,
        "isolated witness timed out: {exact}: {output:?}"
    );
    assert!(status.success(), "{exact}: {output:?}");
    assert!(
        output[0].contains("running 1 test") && output[0].contains("1 passed; 0 failed"),
        "exact test did not run: {output:?}"
    );
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct FxCall {
    name: String,
    victim: Option<u32>,
    source: Option<u32>,
}
struct Observer(std::sync::mpsc::Receiver<FxCall>);
#[cfg(feature = "game_client")]
struct ObserveList {
    name: String,
    sender: std::sync::mpsc::Sender<FxCall>,
}
#[cfg(feature = "game_client")]
impl game_client::fx_list::FXNugget for ObserveList {
    fn do_fx_pos(
        &self,
        _: Option<&glam::Vec3>,
        _: Option<&glam::Mat4>,
        _: f32,
        _: Option<&glam::Vec3>,
        _: f32,
    ) {
        panic!("Armor FX must retain object dispatch");
    }
    fn do_fx_obj_host(
        &self,
        victim: &generals_presentation::fx::HostFxObjectPose,
        source: Option<&generals_presentation::fx::HostFxObjectPose>,
    ) {
        self.sender
            .send(FxCall {
                name: self.name.clone(),
                victim: Some(victim.id),
                source: source.map(|pose| pose.id),
            })
            .unwrap();
    }
}
impl Observer {
    fn take(&self) -> Vec<FxCall> {
        self.0.try_iter().collect()
    }
}
// Read actual native Sound-nugget submissions in admission order. This checks
// queued audio names, not hardware playback or the obsolete Common dispatch log.
fn take_dispatched_fx_nuggets(world: &mut GameLogic) -> Vec<DispatchedFxNugget> {
    world
        .queued_audio_events
        .drain_requests()
        .into_iter()
        .filter(|event| {
            event.resolved_sound_event && event.event_type.starts_with("Sound_SplashCompletion")
        })
        .map(|event| DispatchedFxNugget::Sound(event.event_type))
        .collect()
}

fn object(
    name: &str,
    health: u32,
    xp: u32,
    rows: &str,
    weapon: Option<&str>,
    behavior: &str,
) -> String {
    let weapon = weapon
        .map(|name| format!("WeaponSet\n Conditions = None\n Weapon = PRIMARY {name}\nEnd"))
        .unwrap_or_default();
    format!(
        r#"
Object {name}
 KindOf = INFANTRY SELECTABLE CAN_ATTACK SCORE
 IsTrainable = Yes
 ExperienceRequired = 0 10 20 1000
 ExperienceValue = {xp} {xp} {xp} {xp}
 Geometry = SPHERE
 GeometryMajorRadius = 1
 Body = ActiveBody ModuleTag_Body
  MaxHealth = {health}
  InitialHealth = {health}
 End
 ArmorSet
  Conditions = None
  DamageFX = {rows}
 End
 {weapon}
 {behavior}
End
"#
    )
}

fn create_single_file_big(path: &Path, virtual_path: &str, data: &[u8]) {
    let data_offset = 0x10 + 8 + virtual_path.len() + 1;
    let mut file = File::create(path).unwrap();
    file.write_all(b"BIGF").unwrap();
    file.write_all(&((data_offset + data.len()) as u32).to_le_bytes())
        .unwrap();
    file.write_all(&1u32.to_be_bytes()).unwrap();
    file.write_all(&(data_offset as u32).to_be_bytes()).unwrap();
    file.write_all(&(data_offset as u32).to_be_bytes()).unwrap();
    file.write_all(&(data.len() as u32).to_be_bytes()).unwrap();
    file.write_all(virtual_path.as_bytes()).unwrap();
    file.write_all(&[0]).unwrap();
    file.write_all(data).unwrap();
}

fn install() -> (GameLogic, Observer) {
    let mut weapons = String::new();
    for (name, radius, affects, scatter) in [
        ("SplashCompletionHit", 5, "ENEMIES NEUTRALS", ""),
        (
            "SplashCompletionScatter",
            5,
            "ENEMIES NEUTRALS",
            "ScatterTarget = X:0 Y:10\n ScatterTargetScalar = 1",
        ),
        ("SplashCompletionDeath", 20, "ALLIES ENEMIES NEUTRALS", ""),
    ] {
        weapons.push_str(&format!(
            r#"
Weapon {name}
 PrimaryDamage = 100
 PrimaryDamageRadius = {radius}
 AttackRange = 200
 DamageType = MELEE
 RadiusDamageAffects = {affects}
 ProjectileObject = NONE
 WeaponSpeed = 30000000
 DelayBetweenShots = 1000
 ClipSize = 8
 ClipReloadTime = 1000
 PreAttackDelay = 0
 AntiGround = Yes
 {scatter}
End
"#
        ));
    }
    let slow = "Behavior = SlowDeathBehavior ModuleTag_Retain\n DestructionDelay = 10000\n SinkDelay = 10000\nEnd";
    let instant = "Behavior = InstantDeathBehavior ModuleTag_Explosion\n DeathTypes = ALL\n Weapon = SplashCompletionDeath\nEnd";
    let mut objects = object(
        "SplashCompletionShooter",
        500,
        0,
        "SplashCompletionRows",
        Some("SplashCompletionHit"),
        "",
    );
    objects.push_str(&object(
        "SplashCompletionScatterShooter",
        500,
        0,
        "SplashCompletionRows",
        Some("SplashCompletionScatter"),
        "",
    ));
    objects.push_str(&object(
        "SplashCompletionVictim",
        100,
        10,
        "SplashCompletionRows",
        None,
        slow,
    ));
    objects.push_str(&object(
        "SplashCompletionNonlethal",
        150,
        10,
        "SplashCompletionRows",
        None,
        slow,
    ));
    objects.push_str(&object(
        "SplashCompletionAnchor",
        500,
        0,
        "SplashCompletionRows",
        None,
        "",
    ));
    objects.push_str(&object(
        "SplashCompletionOuter",
        100,
        10,
        "SplashCompletionRows",
        None,
        instant,
    ));
    objects.push_str(&object(
        "SplashCompletionNested",
        100,
        10,
        "SplashCompletionNestedRows",
        None,
        slow,
    ));
    objects.push_str(&object(
        "SplashCompletionImmediate",
        100,
        10,
        "SplashCompletionRows",
        None,
        "Behavior = DestroyDie ModuleTag_ImmediateDelete\nEnd",
    ));
    let temp = tempfile::tempdir().unwrap();
    let big = temp.path().join("splash.big");
    create_single_file_big(
        &big,
        "Data/INI/Object/SplashCompletion.ini",
        objects.as_bytes(),
    );
    let mut manager = AssetManager::new().unwrap();
    let mut receiving_weapons = std::collections::HashMap::new();
    assert_eq!(
        crate::assets::ini_template_loader::parse_weapon_definitions_ini_into(
            &mut receiving_weapons,
            &weapons,
            crate::assets::ini_template_loader::WeaponDefinitionLoadType::Normal,
        ),
        3
    );
    manager.weapon_definitions =
        generals_sim::weapon::WeaponCatalog::from_named_definitions(receiving_weapons).unwrap();
    manager.archive_system.load_big_file(&big).unwrap();
    manager.archive_system.set_local_search_roots(Vec::new());
    futures::executor::block_on(manager.ww3d_manager.initialize(&mut manager.archive_system))
        .unwrap();
    assert_eq!(manager.get_object_definition_count(), 8);
    let weapon_catalog = manager.weapon_definitions_snapshot();
    // Keep the AssetManager alive for this test; process ASSET_MANAGER is gone.
    let _asset_manager = Arc::new(Mutex::new(manager));
    let (_sender, receiver) = std::sync::mpsc::channel();

    // World owns CommonServices; register DamageFX / FXList / audio into
    // that bag, then leave it published for the isolated child (apply uses free-fns).
    let mut world = GameLogic::new();
    #[cfg(feature = "game_client")]
    let mut fx_catalog = game_client::fx_list::FXListStore::new();
    world.with_own_services(|| {
        init_global_damage_fx_store();
        let mut effects = String::new();
        for rows in ["SplashCompletionRows", "SplashCompletionNestedRows"] {
            effects.push_str(&format!("DamageFX {rows}\n"));
            for (level, ms) in [("REGULAR", 100), ("VETERAN", 500), ("ELITE", 900)] {
                effects.push_str(&format!(" VeterancyMajorFX = {level} MELEE FX_{rows}_{level}\n VeterancyAmountForMajorFX = {level} MELEE 0\n VeterancyThrottleTime = {level} MELEE {ms}\n"));
            }
            effects.push_str("End\n");
            for level in ["REGULAR", "VETERAN", "ELITE"] {
                effects.push_str(&format!(
                    "FXList FX_{rows}_{level}\n Sound\n  Name = Sound_{rows}_{level}\n End\nEnd\n"
                ));
            }
        }
        INI::new()
            .with_inline_source(&effects, |ini| ini.parse_current_file())
            .unwrap();
        for rows in ["SplashCompletionRows", "SplashCompletionNestedRows"] {
            for level in ["REGULAR", "VETERAN", "ELITE"] {
                let name = format!("FX_{rows}_{level}");
                let definition = game_engine::common::ini::ini_fx_list::get_fx_list_store()
                    .find_fx_list(&name)
                    .expect("actual parsed FX list")
                    .clone();
                #[cfg(feature = "game_client")]
                {
                    let mut list = game_client::fx_list::FXList::from_definition(&definition);
                    list.add_fx_nugget(Box::new(ObserveList {
                        name: name.clone(),
                        sender: _sender.clone(),
                    }));
                    fx_catalog.add_fx_list(name, list);
                }
                let sound = format!("Sound_{rows}_{level}");
                let manager = game_engine::common::audio::game_audio::get_global_audio_manager()
                    .unwrap_or_else(
                        game_engine::common::audio::game_audio::initialize_global_audio_manager,
                    );
                manager.lock().unwrap().register_audio_event_info(
                    game_engine::common::audio::audio_event_rts::AudioEventInfo {
                        audio_name: sound.clone(),
                        sounds: vec![format!("{sound}.wav")],
                        volume: 1.0,
                        type_field: game_engine::common::audio::audio_event_rts::ST_WORLD,
                        ..Default::default()
                    },
                );
            }
        }
        #[cfg(feature = "game_client")]
        assert!(
            fx_catalog
                .find_fx_list("FX_SplashCompletionRows_VETERAN")
                .is_some(),
            "fixture catalog must retain ObserveList FX"
        );
    });
    world.install_as_active_stores();
    {
        let store = game_engine::common::ini::ini_damage_fx::get_damage_fx_store()
            .expect("DamageFX store after install");
        assert!(
            store.find_damage_fx("SplashCompletionRows").is_some(),
            "Common DamageFX rows must exist before world copy"
        );
        world.rules.combat_rules.damage_fx_definitions = (*store).clone();
        world.rules.combat_rules.damage_fx_base = (*store).clone();
        assert!(
            world
                .rules.combat_rules.damage_fx_definitions
                .find_damage_fx("SplashCompletionRows")
                .is_some(),
            "world.damage_fx_definitions must retain SplashCompletionRows"
        );
    }
    // Object damage FX plays from this world's admitted catalog (ObserveList lives here).
    #[cfg(feature = "game_client")]
    world.admit_fx_catalog(fx_catalog);

    let content = crate::assets::ReceivingObjectContent::from_sources([(
        "Data/INI/Object/SplashCompletion.ini".into(),
        objects,
    )])
    .expect("actual ordered fixture content");
    world
        .admit_receiving_module_content_with_weapons(content, Some(weapon_catalog))
        .expect("receiving authored content admission");
    for (id, team) in [(0, Team::USA), (1, Team::China), (2, Team::GLA)] {
        let mut player = Player::new(id, team, &format!("SplashPlayer{id}"), true);
        player.alliance_team = id as i32;
        player.is_alive = true;
        world.add_player(player);
    }
    assert!(world.select_local_player(Some(0)));
    world.set_current_frame(100);
    {
        let mut shroud = world.services.world_services.shroud().lock().unwrap();
        shroud.init_shroud_grid_at_origin([-128.0, -128.0], 256.0, 256.0);
        shroud.reveal_map_for_player_permanently(0).unwrap();
    }
    let observer = Observer(receiver);
    assert!(take_dispatched_fx_nuggets(&mut world).is_empty());
    (world, observer)
}

fn admit(world: &mut GameLogic, name: &str, player: u32, pos: Vec3) -> ObjectId {
    let id = world
        .create_object_for_player(name, player, pos)
        .expect("actual authored admission");
    world
        .services.world_services
        .shroud()
        .lock()
        .unwrap()
        .set_host_object_shroud_status(0, id.0, generals_sim::object::ObjectShroudStatus::Clear);
    let o = &world.objects[&id];
    assert_eq!(o.owner_player_id, Some(player));
    assert!(o.is_alive(), "authored ActiveBody must begin alive");
    assert_eq!(o.active_body_ledger.health.current, o.active_body_ledger.health.maximum);
    assert_eq!(o.veterancy.experience.current, 0.0);
    assert_eq!(o.veterancy.experience.level, VeterancyLevel::Rookie);
    assert!(o.is_trainable());
    assert_eq!(
        world.definitions.templates[name].veterancy.veterancy_xp_thresholds,
        [10.0, 20.0, 1000.0]
    );
    id
}
fn source(world: &mut GameLogic, kind: Splash) -> ObjectId {
    admit(world, kind.source(), 0, Vec3::ZERO)
}
fn victim(world: &mut GameLogic, name: &str) -> ObjectId {
    admit(world, name, 1, Vec3::new(30.0, 0.0, 0.0))
}
fn assert_fx(
    world: &mut GameLogic,
    observer: &Observer,
    victim: ObjectId,
    source: Option<ObjectId>,
    rows: &str,
    level: &str,
) {
    #[cfg(feature = "game_client")]
    assert_eq!(
        observer.take(),
        [FxCall {
            name: format!("FX_{rows}_{level}"),
            victim: Some(victim.0),
            source: source.map(|id| id.0)
        }]
    );
    assert_eq!(
        take_dispatched_fx_nuggets(world),
        [DispatchedFxNugget::Sound(format!("Sound_{rows}_{level}"))]
    );
}
fn promotion(kind: Splash) {
    let (mut world, fx) = install();
    let source = source(&mut world, kind);
    let target = victim(&mut world, "SplashCompletionVictim");
    assert_eq!(kind.apply(&mut world, source, Team::USA, ObjectId(0)), 1);
    assert_eq!(world.objects[&source].veterancy.experience.current, 10.0);
    assert_eq!(
        world.objects[&source].veterancy.experience.level,
        VeterancyLevel::Veteran
    );
    assert!(!world.objects[&target].is_alive());
    assert!(world.objects[&target].active_body_ledger.kill_experience_awarded);
    assert_fx(&mut world, &fx, target, Some(source), "SplashCompletionRows", "VETERAN");
    assert_eq!(world.objects[&target].active_body_ledger.last_damage_timestamp, Some(100));
    assert_eq!(world.objects[&target].active_body_ledger.next_damage_fx_time, 115);
}
fn two_victims(kind: Splash) {
    let (mut world, fx) = install();
    let source = source(&mut world, kind);
    let a = victim(&mut world, "SplashCompletionVictim");
    let b = victim(&mut world, "SplashCompletionVictim");
    assert_eq!(kind.apply(&mut world, source, Team::USA, ObjectId(0)), 2);
    assert_eq!(world.objects[&source].veterancy.experience.current, 20.0);
    #[cfg(feature = "game_client")]
    {
        let calls = fx.take();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].name, "FX_SplashCompletionRows_VETERAN");
        assert_eq!(calls[1].name, "FX_SplashCompletionRows_ELITE");
        assert_ne!(calls[0].victim, calls[1].victim);
        for (call, deadline) in calls.iter().zip([115, 127]) {
            let id = ObjectId(call.victim.unwrap());
            assert!(id == a || id == b);
            assert_eq!(call.source, Some(source.0));
            assert_eq!(world.objects[&id].active_body_ledger.next_damage_fx_time, deadline);
            assert!(world.objects[&id].active_body_ledger.kill_experience_awarded);
        }
    }
    let mut deadlines = [a, b].map(|id| {
        let ledger = &world.objects[&id].active_body_ledger;
        assert!(ledger.kill_experience_awarded);
        ledger.next_damage_fx_time
    });
    deadlines.sort_unstable();
    assert_eq!(deadlines, [115, 127]);
    assert_eq!(
        take_dispatched_fx_nuggets(&mut world),
        [
            DispatchedFxNugget::Sound("Sound_SplashCompletionRows_VETERAN".into()),
            DispatchedFxNugget::Sound("Sound_SplashCompletionRows_ELITE".into()),
        ]
    );
    assert_eq!(kind.apply(&mut world, source, Team::USA, ObjectId(0)), 0);
    assert_eq!(world.objects[&source].veterancy.experience.current, 20.0);
    assert!(fx.take().is_empty());
    assert!(take_dispatched_fx_nuggets(&mut world).is_empty());
}
fn nested(kind: Splash) {
    let (mut world, fx) = install();
    let source = source(&mut world, kind);
    let outer = victim(&mut world, "SplashCompletionOuter");
    let secondary = admit(
        &mut world,
        "SplashCompletionNested",
        0,
        Vec3::new(42.0, 0.0, 0.0),
    );
    // 12 units between centers: outside the original 5+1 splash, inside the
    // real InstantDeathBehavior weapon's 20+1 radius. No injected callback.
    assert_eq!(kind.apply(&mut world, source, Team::USA, ObjectId(0)), 1);
    assert!(!world.objects[&secondary].is_alive());
    assert_eq!(world.objects[&secondary].condition.damage.last_damage_source, Some(outer));
    assert_eq!(world.objects[&source].veterancy.experience.current, 10.0);
    assert_eq!(world.objects[&outer].veterancy.experience.current, 10.0);
    #[cfg(feature = "game_client")]
    assert_eq!(
        fx.take(),
        [
            FxCall {
                name: "FX_SplashCompletionNestedRows_VETERAN".into(),
                victim: Some(secondary.0),
                source: Some(outer.0)
            },
            FxCall {
                name: "FX_SplashCompletionRows_VETERAN".into(),
                victim: Some(outer.0),
                source: Some(source.0)
            },
        ]
    );
    assert_eq!(world.objects[&secondary].active_body_ledger.next_damage_fx_time, 115);
    assert_eq!(world.objects[&outer].active_body_ledger.next_damage_fx_time, 115);
    assert_eq!(
        take_dispatched_fx_nuggets(&mut world),
        [
            DispatchedFxNugget::Sound("Sound_SplashCompletionNestedRows_VETERAN".into()),
            DispatchedFxNugget::Sound("Sound_SplashCompletionRows_VETERAN".into()),
        ]
    );
}
fn target_update(kind: Splash) {
    let mut _attack_output = crate::game_logic::host_attack_log::AttackEvents::default();

    let (mut world, fx) = install();
    let source = source(&mut world, kind);
    let anchor = admit(
        &mut world,
        "SplashCompletionAnchor",
        1,
        Vec3::new(10.0, 0.0, 0.0),
    );
    let pos = match kind {
        Splash::Hit => Vec3::new(12.0, 0.0, 0.0),
        Splash::Scatter => Vec3::new(10.0, 0.0, 10.0),
    };
    let target = admit(&mut world, "SplashCompletionVictim", 1, pos);
    let frame = world.timing.frame;
    // Public target assignment selects host combat; AttackObject commands
    // select the separately scoped queued-damage attack-machine runtime.
    world.objects.get_mut(&source).unwrap().set_target(
        Some(anchor),
        frame,
        &mut _attack_output,
        &mut crate::game_logic::ObjectAudio::record(&mut Vec::new()),
    );
    world.update();
    let shooter = &world.objects[&source];
    assert_eq!(shooter.armament.weapon.as_ref().unwrap().ammo, Some(7));
    assert_eq!(shooter.weapon_discharge_marker().logic_frame, 100);
    assert_eq!(shooter.veterancy.experience.current, 10.0);
    assert_eq!(shooter.veterancy.experience.level, VeterancyLevel::Veteran);
    assert!(!world.objects[&target].is_alive());
    assert_eq!(world.objects[&target].active_body_ledger.last_damage_timestamp, Some(100));
    assert_eq!(world.objects[&target].active_body_ledger.next_damage_fx_time, 115);
    #[cfg(feature = "game_client")]
    {
        let calls = fx.take();
        let splash: Vec<_> = calls
            .iter()
            .filter(|call| call.victim == Some(target.0))
            .collect();
        assert_eq!(splash.len(), 1);
        assert_eq!(splash[0].name, "FX_SplashCompletionRows_VETERAN");
        assert_eq!(splash[0].source, Some(source.0));
    }
    assert_eq!(
        world.objects[&anchor].active_body_ledger.health.current,
        match kind {
            Splash::Hit => 400.0,
            Splash::Scatter => 500.0,
        }
    );
}
fn controls(kind: Splash) {
    let (mut world, fx) = install();
    let source = source(&mut world, kind);
    let target = victim(&mut world, "SplashCompletionNonlethal");
    assert_eq!(kind.apply(&mut world, source, Team::USA, ObjectId(0)), 1);
    assert_eq!(world.objects[&target].active_body_ledger.health.current, 50.0);
    assert_eq!(world.objects[&source].veterancy.experience.current, 0.0);
    assert_fx(&mut world, &fx, target, Some(source), "SplashCompletionRows", "REGULAR");
    assert_eq!(world.objects[&target].active_body_ledger.next_damage_fx_time, 103);
    let sink = admit(
        &mut world,
        "SplashCompletionAnchor",
        0,
        Vec3::new(-100.0, 0.0, 0.0),
    );
    world
        .objects
        .get_mut(&source)
        .unwrap()
        .set_experience_sink(Some(sink));
    world.set_current_frame(104);
    assert_eq!(kind.apply(&mut world, source, Team::USA, ObjectId(0)), 1);
    assert_eq!(world.objects[&sink].veterancy.experience.current, 10.0);
    assert_eq!(world.objects[&source].veterancy.experience.current, 0.0);
    assert_fx(&mut world, &fx, target, Some(source), "SplashCompletionRows", "REGULAR");
    assert_eq!(world.objects[&target].active_body_ledger.next_damage_fx_time, 107);
}

fn nested_kills_next_candidate(kind: Splash) {
    let (mut world, fx) = install();
    let source = source(&mut world, kind);
    let a = victim(&mut world, "SplashCompletionOuter");
    let b = victim(&mut world, "SplashCompletionOuter");
    let secondary = admit(
        &mut world,
        "SplashCompletionNested",
        0,
        Vec3::new(42.0, 0.0, 0.0),
    );
    // Whichever HashMap candidate comes first owns the original hit. Its real
    // death weapon kills the other candidate before the outer iterator resumes.
    assert_eq!(kind.apply(&mut world, source, Team::USA, ObjectId(0)), 1);
    assert_eq!(world.objects[&source].veterancy.experience.current, 10.0);
    for id in [a, b, secondary] {
        assert!(!world.objects[&id].is_alive());
    }
    #[cfg(feature = "game_client")]
    {
        let calls = fx.take();
        assert_eq!(calls.len(), 3);
        let mut observed: Vec<_> = calls.iter().map(|call| call.victim.unwrap()).collect();
        observed.sort_unstable();
        let mut expected = vec![a.0, b.0, secondary.0];
        expected.sort_unstable();
        assert_eq!(observed, expected, "each victim completes exactly once");
        assert_eq!(
            calls
                .iter()
                .filter(|call| call.source == Some(source.0))
                .count(),
            1
        );
        assert_eq!(calls.last().unwrap().source, Some(source.0));
    }
    assert_eq!(take_dispatched_fx_nuggets(&mut world).len(), 3);
    assert_eq!(kind.apply(&mut world, source, Team::USA, ObjectId(0)), 0);
    assert_eq!(world.objects[&source].veterancy.experience.current, 10.0);
    assert!(fx.take().is_empty());
}
fn missing_source(kind: Splash) {
    let (mut world, fx) = install();
    let missing = ObjectId(98765);
    let target = victim(&mut world, "SplashCompletionImmediate");
    assert_eq!(kind.apply(&mut world, missing, Team::USA, ObjectId(0)), 1);
    assert_fx(&mut world, &fx, target, None, "SplashCompletionRows", "REGULAR");
    assert_eq!(world.objects[&target].active_body_ledger.next_damage_fx_time, 103);
    assert_eq!(world.objects[&target].condition.damage.last_damage_source, Some(missing));
    world.process_destroy_list();
    assert!(!world.objects.contains_key(&target));
    assert_eq!(
        world.get_player(1).unwrap().statistics.units_lost(),
        0,
        "ActiveBody.cpp640-649 skips scoreTheKill when no damager exists; removal alone does not addObjectLost"
    );
}
fn current_controller(kind: Splash) {
    let mut _ownership_output = crate::game_logic::host_owner_log::OwnershipEvents::default();

    let (mut world, fx) = install();
    let source = source(&mut world, kind);
    // The caller retained the old faction, but C++ Object::scoreTheKill
    // rereads the actual killer controller before score and FX completion.
    {
        let (source, partition) = world.host_object_and_partition_mut(source).unwrap();
        source.set_team_and_owner_with_partition_owner(
            Team::GLA,
            Some(2),
            &mut _ownership_output,
            partition,
        );
    }
    let target = victim(&mut world, "SplashCompletionImmediate");
    assert_eq!(kind.apply(&mut world, source, Team::USA, ObjectId(0)), 1);
    assert_eq!(world.objects[&source].veterancy.experience.current, 10.0);
    assert_fx(&mut world, &fx, target, Some(source), "SplashCompletionRows", "VETERAN");
    world.process_destroy_list();
    assert_eq!(
        world.get_player(2).unwrap().statistics.units_destroyed(),
        1,
        "Object.cpp2890-2940 credits the current controlling player, not a cached faction"
    );
    assert_eq!(
        world.get_player(0).unwrap().statistics.units_destroyed(),
        0,
        "the former controller must not receive duplicate kill credit"
    );
    assert_eq!(world.get_player(1).unwrap().statistics.units_lost(), 1);
}

macro_rules! cases {
    ($kind:expr; $($name:ident => $run:ident),+ $(,)?) => { $(#[test] fn $name() { isolated(stringify!($name), || $run($kind)); })+ };
}
cases!(Splash::Hit;
    instant_splash_promotion_before_fx=>promotion,
    instant_splash_two_victims_complete_in_order=>two_victims,
    instant_splash_nested_death_finishes_before_outer_fx=>nested,
    instant_splash_target_update_uses_promoted_fx=>target_update,
    instant_splash_nonlethal_and_sink_controls=>controls,
    instant_splash_nested_killed_candidate_is_not_replayed=>nested_kills_next_candidate,
    instant_splash_missing_source_keeps_team_and_regular_fx=>missing_source,
    instant_splash_credits_current_controller_after_team_change=>current_controller,
);
cases!(Splash::Scatter;
    scatter_splash_promotion_before_fx=>promotion,
    scatter_splash_two_victims_complete_in_order=>two_victims,
    scatter_splash_nested_death_finishes_before_outer_fx=>nested,
    scatter_splash_target_update_uses_promoted_fx=>target_update,
    scatter_splash_nonlethal_and_sink_controls=>controls,
    scatter_splash_nested_killed_candidate_is_not_replayed=>nested_kills_next_candidate,
    scatter_splash_missing_source_keeps_team_and_regular_fx=>missing_source,
    scatter_splash_credits_current_controller_after_team_change=>current_controller,
);
