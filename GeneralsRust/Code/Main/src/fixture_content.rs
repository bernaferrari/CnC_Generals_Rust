//! Authored fixture content for Main lib tests.
//!
//! C++ GameEngine::init (GameEngine.cpp:428-458) loads Locomotor and Object
//! INI before any NewGame, and every Object is built from its authored
//! modules. Fixtures therefore declare the Objects they create here, as real
//! INI blocks, instead of inserting programmatic ThingTemplates afterwards
//! (an admitted world builds bodies, AI and locomotors from the INI only).

use crate::game_logic::{GameLogic, ObjectId, ThingTemplate};

#[path = "fixture_content/bridge_art.rs"]
pub(crate) mod bridge_art;

#[cfg(feature = "game_client")]
#[path = "fixture_content/supply_status.rs"]
pub(crate) mod supply_status;

/// Attach one authored behavior-module fact to a synthetic fixture template.
///
/// Most legacy behavior tests insert `Object`s directly instead of admitting a
/// complete startup world. When such a fixture needs a module-presence gate,
/// the module still has to live in the template's receiving definition: the
/// production behavior must never recover capability from the object name.
pub(crate) fn attach_fixture_behavior_module(template: &mut ThingTemplate, class_name: &str) {
    attach_fixture_module(template, class_name, &[]);
}

/// [`attach_fixture_behavior_module`] with authored fields.
pub(crate) fn attach_fixture_module(template: &mut ThingTemplate, class_name: &str, fields: &[(&str, &str)]) {
    let mut definition = template
        .modules.receiving_object_definition
        .as_deref()
        .cloned()
        .unwrap_or_else(|| crate::assets::ObjectDefinition::new(template.name.clone()));
    if !definition
        .behavior_modules
        .iter()
        .any(|module| module.class_name.eq_ignore_ascii_case(class_name))
    {
        definition
            .behavior_modules
            .push(crate::assets::ini_parser::BehaviorModuleDefinition {
                class_name: class_name.to_owned(),
                module_tag: Some(format!("Fixture{class_name}")),
                attributes: fields.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            });
    }
    template.modules.receiving_object_definition = Some(std::sync::Arc::new(definition));
}

pub(crate) fn retail_content_root() -> std::path::PathBuf {
    std::env::var_os("GENERALS_RETAIL_CONTENT_ROOT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            let default =
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../windows_game");
            if default.exists() {
                return default;
            }
            // A linked git worktree never contains the primary checkout's
            // windows_game assets; use the primary checkout's copy instead.
            if let Some(main_root) =
                game_engine::common::system::install_layout::worktree_main_checkout_root(
                    std::path::Path::new(env!("CARGO_MANIFEST_DIR")),
                )
            {
                let primary = main_root.join("windows_game");
                if primary.exists() {
                    return primary;
                }
            }
            default
        })
}

fn push_unique_dir(dirs: &mut Vec<std::path::PathBuf>, dir: std::path::PathBuf) {
    let key = dir.to_string_lossy().replace('\\', "/").to_ascii_lowercase();
    if dirs
        .iter()
        .any(|existing| existing.to_string_lossy().replace('\\', "/").to_ascii_lowercase() == key)
    {
        return;
    }
    dirs.push(dir);
}

fn push_install_and_data(dirs: &mut Vec<std::path::PathBuf>, install: std::path::PathBuf) {
    push_unique_dir(dirs, install.clone());
    push_unique_dir(dirs, install.join("Data"));
}

fn zero_hour_install_dirs() -> Vec<std::path::PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(install) = crate::parallel_harness::explicit_retail_install(&retail_content_root()) {
        push_install_and_data(&mut dirs, install);
    }
    for install in game_engine::common::system::install_layout::zh_install_roots() {
        push_install_and_data(&mut dirs, install);
    }
    if let Some(root) = crate::map_frame_scenario::find_lone_eagle_retail_install() {
        if let Ok(install) = crate::parallel_harness::explicit_retail_install(&root) {
            push_install_and_data(&mut dirs, install);
        }
    }
    dirs
}

/// Resolve the same retail map as the skirmish harness. Archive entries
/// use the portable game spelling so they round-trip through saved GameInfo.
/// Loose files retain their native path and case.
pub(crate) fn retail_lone_eagle() -> String {
    use crate::parallel_harness::{explicit_retail_install, explicit_retail_map};
    let path = explicit_retail_install(&retail_content_root())
        .and_then(|install| explicit_retail_map(&install))
        .ok()
        .or_else(|| crate::map_frame_scenario::find_lone_eagle_install_and_map().map(|(_, map)| map))
        .or_else(|| crate::game_logic::script_loader::find_map_file("Lone Eagle"))
        .expect("licensed Lone Eagle required");
    if path.is_absolute() || path.is_file() {
        path.to_string_lossy().into_owned()
    } else {
        path.to_string_lossy().replace('/', "\\").to_ascii_lowercase()
    }
}

/// Resolve one archive in the selected/discovered Zero Hour installation.
/// Retail layouts place `.big` files either directly in the install directory
/// or under its `Data` directory; `install_layout` owns that discovery.
pub(crate) fn retail_zero_hour_big_archive(file_name: &str) -> std::path::PathBuf {
    use game_engine::common::system::install_layout::find_file_case_insensitive;

    let dirs = zero_hour_install_dirs();
    for dir in &dirs {
        if let Some(path) = find_file_case_insensitive(dir, file_name) {
            return path;
        }
    }
    let searched = dirs
        .iter()
        .map(|dir| dir.display().to_string())
        .collect::<Vec<_>>()
        .join(", ");
    panic!(
        "retail Zero Hour archive {file_name} not found; set GENERALS_RETAIL_CONTENT_ROOT to a retail install or parent (searched: {searched})"
    );
}

/// Mount the selected Zero Hour installation through the game archive reader.
pub(crate) fn retail_archive() -> crate::assets::ArchiveFileSystem {
    let mut files = crate::assets::ArchiveFileSystem::new();
    files.add_search_path(retail_content_root().join("Command & Conquer Generals Zero Hour/Data"));
    files.init().expect("licensed retail archive mounts");
    files
}

pub(crate) fn read_retail_ini(
    files: &mut crate::assets::ArchiveFileSystem,
    relative: &str,
) -> String {
    let bytes = files
        .read_optional_definition_source(&format!("Data/INI/{relative}"))
        .unwrap_or_else(|error| panic!("read retail {relative}: {error}"))
        .unwrap_or_else(|| panic!("retail {relative} exists"));
    String::from_utf8(bytes).unwrap_or_else(|error| panic!("retail {relative} UTF-8: {error}"))
}

pub(crate) fn retail_ini_text(relative: &str) -> String {
    read_retail_ini(&mut retail_archive(), relative)
}

/// The complete licensed retail Object namespace in GameEngine load order:
/// `Default/Object.ini`, then the top-level Object directory, then nested
/// overrides. Partial retail files cannot supply prerequisite/reskin
/// identity, so execution-grade retail fixtures admit the whole namespace.
pub(crate) fn retail_object_namespace_sources() -> Vec<(String, String)> {
    use std::collections::BTreeSet;
    let mut files = retail_archive();
    let mut current = BTreeSet::new();
    let mut nested = BTreeSet::new();
    for path in files.list_all_files() {
        let path = path.replace('\\', "/");
        let lower = path.to_ascii_lowercase();
        if lower.starts_with("data/ini/object/") && lower.ends_with(".ini") {
            if path["Data/INI/Object/".len()..].contains('/') {
                nested.insert(path);
            } else {
                current.insert(path);
            }
        }
    }
    let paths = std::iter::once("Data/INI/Default/Object.ini".to_owned())
        .chain(current)
        .chain(nested)
        .collect::<Vec<_>>();
    assert_eq!(paths.len(), 45, "complete licensed retail Object namespace");
    paths
        .into_iter()
        .map(|path| {
            let bytes = files
                .read_optional_definition_source(&path)
                .expect("retail Object source read")
                .expect("listed retail Object source exists");
            (path, String::from_utf8(bytes).expect("retail Object UTF-8"))
        })
        .collect()
}

/// Execution-grade licensed retail receiving content: the complete Object
/// namespace plus the Science and SpecialPower catalogs its prerequisite
/// grammar validates against. Mirrors the GameEngine.cpp load order; partial
/// retail files cannot supply prerequisite/reskin identity.
pub(crate) fn retail_receiving_content() -> crate::assets::ReceivingObjectContent {
    use std::sync::Arc;
    let mut files = retail_archive();
    let mut sciences = game_engine::common::rts::science::ScienceStore::new();
    let science_sources = ["Data/INI/Default/Science.ini", "Data/INI/Science.ini"]
        .into_iter()
        .filter_map(|path| {
            files
                .read_optional_definition_source(path)
                .expect("retail Science source read")
                .map(|bytes| (path.to_owned(), bytes))
        })
        .collect::<Vec<_>>();
    assert!(
        science_sources
            .iter()
            .any(|(path, _)| path == "Data/INI/Science.ini")
    );
    let refs = science_sources
        .iter()
        .map(|(path, bytes)| (path.as_str(), bytes.as_slice(), false))
        .collect::<Vec<_>>();
    sciences
        .load_from_sources(&refs)
        .expect("owned retail Science definitions");
    let facts =
        Arc::new(game_engine::common::rts::science::ScienceNameFacts::from_store(&sciences));
    let mut actions =
        game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions::default();
    let power_source = files
        .read_optional_definition_source("Data/INI/SpecialPower.ini")
        .expect("retail SpecialPower source read")
        .expect("licensed retail SpecialPower definitions");
    actions
        .apply_source(
            std::str::from_utf8(&power_source).expect("retail SpecialPower UTF-8"),
            &facts,
        )
        .expect("owned retail SpecialPower definitions with receiving Science facts");
    crate::assets::ReceivingObjectContent::from_sources_with_catalogs(
        retail_object_namespace_sources(),
        facts,
        Arc::new(actions),
    )
    .expect("complete licensed retail receiving content")
}

pub(crate) fn retail_base_w3d_archive() -> std::path::PathBuf {
    retail_base_big_archive("W3D.big")
}

pub(crate) fn retail_base_big_archive(name: &str) -> std::path::PathBuf {
    use game_engine::common::system::install_layout::find_file_case_insensitive;

    let explicit = std::env::var_os("GENERALS_BASE_W3D_BIG").map(std::path::PathBuf::from);
    let root = retail_content_root();
    let mut candidates = Vec::new();
    if let Some(path) = explicit {
        if name.eq_ignore_ascii_case("W3D.big") {
            candidates.push(path);
        } else if let Some(parent) = path.parent() {
            candidates.extend(find_file_case_insensitive(parent, name));
        }
    }
    candidates.extend([
        root.join("Command & Conquer Generals").join(name),
        root.join("Command & Conquer Generals/Data").join(name),
        root.join("Command and Conquer Generals").join(name),
        root.join("Command and Conquer Generals/Data").join(name),
    ]);
    for dir in crate::assets::archive::base_generals_mount_dirs() {
        if let Some(path) = find_file_case_insensitive(&dir, name) {
            candidates.push(path);
        }
    }
    candidates
        .into_iter()
        .find(|path| path.metadata().is_ok_and(|metadata| metadata.is_file() && metadata.len() > 0))
        .unwrap_or_else(|| panic!("missing original Generals archive {name}"))
}

// WeaponObjects.ini RemoteC4Charge and Weapon.ini BurtonC4ChargeWeapon.
pub(crate) fn admit_retail_remote_c4(game: &mut GameLogic) {
    admit_retail_remote_c4_with_actions(game, "");
}

/// Colonel Burton's retail remote-charge modules (AmericaInfantry.ini
/// ModuleTag_08/09). They name SpecialAbilityColonelBurtonRemoteCharges, so
/// they are authored only when the caller also admits that SpecialPower.
fn burton_header(actions: &str) -> String {
    let mut header = String::from("Object AmericaInfantryColonelBurton\n");
    if actions.contains("SpecialAbilityColonelBurtonRemoteCharges") {
        header.push_str(" Behavior = SpecialAbility ModuleTag_08\n  SpecialPowerTemplate = SpecialAbilityColonelBurtonRemoteCharges\n  UpdateModuleStartsAttack = Yes\n End\n Behavior = SpecialAbilityUpdate ModuleTag_09\n  SpecialPowerTemplate = SpecialAbilityColonelBurtonRemoteCharges\n  StartAbilityRange = 0.0\n  PreparationTime = 0\n  SpecialObject = RemoteC4Charge\n  MaxSpecialObjects = 8\n  SpecialObjectsPersistWhenOwnerDies = No\n  AlwaysValidateSpecialObjects = Yes\n  SpecialObjectsPersistent = Yes\n  UniqueSpecialObjectTargets = Yes\n  UnpackTime = 5500\n  PackTime = 0\n  SkipPackingWithNoTarget = Yes\n  FlipOwnerAfterUnpacking = Yes\n End\n");
    }
    header
}

/// [`admit_retail_remote_c4`] plus authored CommandButton, CommandSet and
/// SpecialPower blocks (C++ loads them with the other startup INI,
/// GameEngine.cpp:428-458), also filling this world's own ControlBar.
pub(crate) fn admit_retail_remote_c4_with_actions(game: &mut GameLogic, actions: &str) {
    let mut weapons = std::collections::HashMap::new();
    crate::assets::ini_template_loader::parse_weapon_definitions_ini_into(
        &mut weapons,
        "Weapon BurtonC4ChargeWeapon\n LeechRangeWeapon = Yes\n PrimaryDamage = 2000\n PrimaryDamageRadius = 25\n SecondaryDamage = 150\n SecondaryDamageRadius = 75\n AttackRange = 5\n DamageType = EXPLOSION\n DeathType = EXPLODED\n WeaponSpeed = 99999\n ProjectileObject = NONE\n RadiusDamageAffects = SELF ALLIES ENEMIES NEUTRALS\n DelayBetweenShots = 0\n ClipSize = 1\n ClipReloadTime = 0\n AutoReloadsClip = No\n FireSound = RemoteDemoChargeExplosion\nEnd\n",
        crate::assets::ini_template_loader::WeaponDefinitionLoadType::Normal,
    );
    let sources = [(
        "retail-remote-c4.ini".into(),
        "Object RemoteC4Charge\n Side = America\n VisionRange = 75\n ShroudClearingRange = 75\n KindOf = PROJECTILE MINE NO_COLLIDE\n Body = HighlanderBody ModuleTag_NewBody\n MaxHealth = 1\n InitialHealth = 1\n End\n Behavior = StealthUpdate ModuleTag_03\n StealthDelay = 0\n StealthForbiddenConditions = NONE\n FriendlyOpacityMin = 50%\n InnateStealth = Yes\n End\n Behavior = StickyBombUpdate ModuleTag_04\n End\n Behavior = SlowDeathBehavior ModuleTag_05\n DestructionDelay = 1\n FX = INITIAL WeaponFX_TNTStickyBombDetonation\n Weapon = FINAL BurtonC4ChargeWeapon\n End\n UnitSpecificSounds\n UnitBombPing = BombTickRemote\n StickyBombCreated = ColonelBurtonSetDemoCharge\n End\n Geometry = CYLINDER\n GeometryMajorRadius = 8\n GeometryHeight = 8\n GeometryIsSmall = Yes\nEnd\n".into(),
    ), (
        "remote-c4-test-roster.ini".into(),
        "Object AmericaInfantryColonelBurton\n KindOf = INFANTRY SELECTABLE HERO\n CommandSet = AmericaInfantryColonelBurtonCommandSet\n Body = ActiveBody Body\n MaxHealth = 200\n InitialHealth = 200\n End\n Behavior = AIUpdateInterface AI\n End\nEnd\nObject TestBuilding\n KindOf = STRUCTURE MP_COUNT_FOR_VICTORY SELECTABLE\n Body = ActiveBody Body\n MaxHealth = 1200\n InitialHealth = 1200\n End\nEnd\nObject TestInfantry\n KindOf = INFANTRY SELECTABLE SCORE\n Body = ActiveBody Body\n MaxHealth = 80\n InitialHealth = 80\n End\nEnd\nObject TestTank\n KindOf = VEHICLE SELECTABLE SCORE\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\nEnd\nObject ChinaInfantryTankHunter\n KindOf = INFANTRY\n Body = ActiveBody Body\n MaxHealth = 100\n InitialHealth = 100\n End\nEnd\nObject GLATunnelNetwork\n KindOf = STRUCTURE\n Body = ActiveBody Body\n MaxHealth = 1000\n InitialHealth = 1000\n End\n Behavior = TunnelContain Tunnel\n End\nEnd\nObject TimedC4Charge\n KindOf = PROJECTILE MINE NO_COLLIDE\n Body = HighlanderBody Body\n MaxHealth = 1\n InitialHealth = 1\n End\n Behavior = StickyBombUpdate Sticky\n End\n Behavior = LifetimeUpdate Lifetime\n MinLifetime = 20000\n MaxLifetime = 20000\n End\nEnd\nObject TNTStickyBomb\n KindOf = PROJECTILE MINE NO_COLLIDE\n Body = HighlanderBody Body\n MaxHealth = 1\n InitialHealth = 1\n End\n Behavior = StickyBombUpdate Sticky\n End\n Behavior = LifetimeUpdate Lifetime\n MinLifetime = 10000\n MaxLifetime = 10000\n End\nEnd\n"
            .replacen("Object AmericaInfantryColonelBurton\n", &burton_header(actions), 1),
    )];
    let source = if actions.is_empty() {
        crate::assets::ReceivingObjectContent::from_sources(sources)
    } else {
        let sciences =
            std::sync::Arc::new(game_engine::common::rts::science::ScienceNameFacts::default());
        let mut definitions =
            game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions::default();
        definitions
            .apply_source(actions, &sciences)
            .expect("retail action definitions parse");
        crate::assets::ReceivingObjectContent::from_sources_with_catalogs(
            sources,
            sciences,
            std::sync::Arc::new(definitions),
        )
    }
    .expect("retail remote C4 object content");
    game.admit_receiving_module_content_with_weapons(
        source,
        Some(
            generals_sim::weapon::WeaponCatalog::from_named_definitions(weapons)
                .expect("retail remote C4 weapon catalog"),
        ),
    ).expect("admit retail remote C4 and weapon");
    if !actions.is_empty() {
        game.load_own_command_ini_for_test(actions);
    }
}

/// Retail GameData.ini `WeaponBonus` table (Zero Hour INI/GameData.ini). C++
/// GlobalData loads it at startup; a world that never loads GameData has no
/// condition bonuses, so bonus fixtures admit the retail rows explicitly.
pub(crate) fn admit_retail_weapon_bonuses(logic: &mut GameLogic) {
    logic
        .admit_combat_bonus_ini_sources([
            "GameData\n\
  WeaponBonus = HORDE RATE_OF_FIRE 150%\n\
  WeaponBonus = NATIONALISM RATE_OF_FIRE 125%\n\
  WeaponBonus = FANATICISM RATE_OF_FIRE 125%\n\
  WeaponBonus = ENTHUSIASTIC RATE_OF_FIRE 125%\n\
  WeaponBonus = SUBLIMINAL RATE_OF_FIRE 125%\n\
  WeaponBonus = GARRISONED RANGE 133%\n\
  WeaponBonus = GARRISONED DAMAGE 125%\n\
  WeaponBonus = TARGET_FAERIE_FIRE RATE_OF_FIRE 150%\n\
  WeaponBonus = FRENZY_ONE DAMAGE 110%\n\
  WeaponBonus = FRENZY_TWO DAMAGE 120%\n\
  WeaponBonus = FRENZY_THREE DAMAGE 130%\n\
  WeaponBonus = VETERAN RATE_OF_FIRE 120%\n\
  WeaponBonus = VETERAN DAMAGE 110%\n\
  WeaponBonus = ELITE RATE_OF_FIRE 140%\n\
  WeaponBonus = ELITE DAMAGE 120%\n\
  WeaponBonus = HERO RATE_OF_FIRE 160%\n\
  WeaponBonus = HERO DAMAGE 130%\n\
  WeaponBonus = BATTLEPLAN_BOMBARDMENT DAMAGE 120%\n\
  WeaponBonus = BATTLEPLAN_SEARCHANDDESTROY RANGE 120%\n\
  WeaponBonus = BATTLEPLAN_HOLDTHELINE RATE_OF_FIRE 100%\n\
End\n",
        ])
        .expect("retail WeaponBonus table admitted");
}

/// Retail GameData.ini production-energy fields. C++ GlobalData's constructor
/// leaves these zero, so a world that never loads GameData builds at rate 0;
/// timing fixtures state the authored retail values explicitly.
pub(crate) fn admit_retail_production_energy_rules(logic: &mut GameLogic) {
    let rules = game_engine::common::ini::ini_game_data::ProductionEnergyRules::default()
        .overlay_ini_text("GameData\nLowEnergyPenaltyModifier=1\nMinLowEnergyProductionSpeed=.5\nMaxLowEnergyProductionSpeed=.8\nEnd")
        .expect("authored retail production energy fields");
    logic.admit_production_energy_base(rules);
}

/// Upgrade granted at creation to fixture radar providers.
pub(crate) const FIXTURE_RADAR_UPGRADE: &str = "Upgrade_FixtureRadar";

/// Two-legged ground locomotor shared by fixture walkers.
pub(crate) const FIXTURE_WALK_LOCOMOTOR: &str = "FixtureWalk";

/// Thrust flight shared by fixture missiles: the retail
/// MissileDefenderMissileLocomotor rows (Locomotor.ini).
pub(crate) const FIXTURE_MISSILE_LOCOMOTOR: &str = "FixtureMissileFlight";

/// The retail MissileDefenderMissileLocomotor block (Locomotor.ini).
const RETAIL_MISSILE_DEFENDER_LOCOMOTOR: &str = "Locomotor MissileDefenderMissileLocomotor\n Surfaces = AIR\n Speed = 225\n MinSpeed = 120\n Acceleration = 675\n Braking = 0\n TurnRate = 100\n MaxThrustAngle = 45\n AllowAirborneMotiveForce = Yes\n Appearance = THRUST\nEnd\n";

/// The application Locomotor catalog a fixture admits before Object content
/// (C++ GameEngine::init loads Locomotor.ini before Object INI,
/// GameEngine.cpp:428-458), guaranteed to hold the retail missile flight
/// locomotor that WeaponObjects.ini MissileDefenderMissile names.
pub(crate) fn retail_locomotors_with_missile_flight(
) -> game_engine::common::ini::ini_locomotor::LocomotorStore {
    let mut store = crate::game_logic::locomotor_bootstrap::default_host_locomotor_store();
    if store.find_template("MissileDefenderMissileLocomotor").is_none() {
        store
            .apply_source(RETAIL_MISSILE_DEFENDER_LOCOMOTOR)
            .expect("retail missile locomotor parses");
    }
    store
}

/// One authored fixture Object definition.
#[derive(Clone, Debug)]
pub(crate) struct FixtureObject {
    name: String,
    kind_of: String,
    health: Option<f32>,
    fields: Vec<String>,
    walker: bool,
    missile: bool,
    modules: Vec<String>,
    weapon_slots: Vec<(String, String)>,
}

impl FixtureObject {
    pub(crate) fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            kind_of: String::new(),
            health: None,
            fields: Vec::new(),
            walker: false,
            missile: false,
            modules: Vec::new(),
            weapon_slots: Vec::new(),
        }
    }

    /// INI KindOf tokens, e.g. `"STRUCTURE POWERED"`.
    pub(crate) fn kind_of(mut self, kinds: &str) -> Self {
        if !self.kind_of.is_empty() {
            self.kind_of.push(' ');
        }
        self.kind_of.push_str(kinds);
        self
    }

    /// ActiveBody MaxHealth and InitialHealth.
    pub(crate) fn health(mut self, health: f32) -> Self {
        self.health = Some(health);
        self
    }

    pub(crate) fn energy(self, production: i32) -> Self {
        self.field(format!("EnergyProduction = {production}"))
    }

    pub(crate) fn build_cost(self, cost: u32) -> Self {
        self.field(format!("BuildCost = {cost}"))
    }

    pub(crate) fn build_time(self, seconds: f32) -> Self {
        self.field(format!("BuildTime = {seconds}"))
    }

    /// Any other top-level Object field line.
    pub(crate) fn field(mut self, line: impl Into<String>) -> Self {
        self.fields.push(line.into());
        self
    }

    /// AIUpdateInterface plus the shared fixture walking locomotor.
    pub(crate) fn walker(mut self) -> Self {
        self.walker = true;
        self
    }

    /// The flight body every retail MissileAIUpdate projectile authors
    /// (WeaponObjects.ini MissileDefenderMissile): a SET_NORMAL thrust
    /// Locomotor and a PhysicsBehavior. MissileAIUpdate::projectileFireAtObjectOrPosition
    /// (MissileAIUpdate.cpp:191-245) applies its launch force through the
    /// PhysicsBehavior and flies on the current Locomotor.
    pub(crate) fn missile_flight(mut self) -> Self {
        self.missile = true;
        self
    }

    /// A raw module block, e.g. `"Behavior = InstantDeathBehavior Death\nEnd"`.
    pub(crate) fn module(mut self, block: impl Into<String>) -> Self {
        self.modules.push(block.into());
        self
    }

    /// Radar comes only from an authored RadarUpgrade (RadarUpgrade.cpp:72-96),
    /// granted at creation like a completed command center.
    pub(crate) fn radar_provider(self) -> Self {
        self.module(format!(
            "Behavior = RadarUpgrade FixtureRadar\n TriggeredBy = {FIXTURE_RADAR_UPGRADE}\nEnd\nBehavior = GrantUpgradeCreate FixtureRadarGrant\n UpgradeToGrant = {FIXTURE_RADAR_UPGRADE}\nEnd"
        ))
    }

    /// DozerAIUpdate: the only builder that advances construction.
    pub(crate) fn dozer(self) -> Self {
        self.module("Behavior = DozerAIUpdate FixtureDozerAI\nEnd")
    }

    /// One slot of the default (`Conditions = None`) WeaponSet, e.g.
    /// `.weapon("SECONDARY", "FixtureRocket")`. C++ Objects fire only weapons
    /// their authored WeaponSet names (WeaponSet.cpp); kind never implies a gun.
    pub(crate) fn weapon(mut self, slot: &str, weapon: &str) -> Self {
        self.weapon_slots.push((slot.into(), weapon.into()));
        self
    }

    /// The default WeaponSet's PRIMARY weapon.
    pub(crate) fn armed(self, weapon: &str) -> Self {
        self.weapon("PRIMARY", weapon)
    }

    /// W3DModelDraw DefaultConditionState Model (W3DModelDraw.cpp
    /// parseConditionState): the Object's authored presentation model.
    pub(crate) fn model(self, model: &str) -> Self {
        self.module(format!(
            "Draw = W3DModelDraw FixtureDraw\n DefaultConditionState\n  Model = {model}\n End\nEnd"
        ))
    }

    pub(crate) fn instant_death(self) -> Self {
        self.module("Behavior = InstantDeathBehavior FixtureDeath\nEnd")
    }

    pub(crate) fn ini(&self) -> String {
        let mut text = format!("Object {}\n", self.name);
        if !self.kind_of.is_empty() {
            text.push_str(&format!(" KindOf = {}\n", self.kind_of));
        }
        for field in &self.fields {
            text.push_str(&format!(" {field}\n"));
        }
        if self.walker {
            text.push_str(&format!(
                " Locomotor = SET_NORMAL {FIXTURE_WALK_LOCOMOTOR}\n"
            ));
        }
        if self.missile {
            text.push_str(&format!(
                " Locomotor = SET_NORMAL {FIXTURE_MISSILE_LOCOMOTOR}\n Behavior = PhysicsBehavior FixtureMissilePhysics\n  Mass = 1\n End\n"
            ));
        }
        if let Some(health) = self.health {
            text.push_str(&format!(
                " Body = ActiveBody FixtureBody\n  MaxHealth = {health}\n  InitialHealth = {health}\n End\n"
            ));
        }
        if !self.weapon_slots.is_empty() {
            text.push_str(" WeaponSet\n  Conditions = None\n");
            for (slot, weapon) in &self.weapon_slots {
                text.push_str(&format!("  Weapon = {slot} {weapon}\n"));
            }
            text.push_str(" End\n");
        }
        // An Object has one AIUpdate; an authored specialised one (e.g.
        // DozerAIUpdate) is the walker's brain (AIUpdate.h getAIUpdateInterface).
        if self.walker && !self.modules.iter().any(|m| m.contains("AIUpdate")) {
            text.push_str(" Behavior = AIUpdateInterface FixtureBrain\n End\n");
        }
        for module in &self.modules {
            text.push_str(module);
            text.push('\n');
        }
        text.push_str("End\n");
        text
    }
}

/// Admit fixture Objects (and the walker locomotor when any walks) as the
/// world's ordered startup content, before NewGame.
pub(crate) fn admit_fixture_objects(world: &mut GameLogic, objects: &[FixtureObject]) {
    admit_fixture_content(world, objects, &[]);
}

/// Admit fixture Objects together with the authored Weapons their WeaponSets
/// name, as one ordered startup admission (C++ loads Weapon.ini with the
/// other INI before Object templates are built, GameEngine.cpp:428-458).
pub(crate) fn admit_fixture_content(
    world: &mut GameLogic,
    objects: &[FixtureObject],
    weapons: &[FixtureWeapon],
) {
    admit_fixture_content_with_actions(world, objects, weapons, "");
}

/// [`admit_fixture_content`] plus authored `CommandButton`, `CommandSet` and
/// `SpecialPower` blocks. C++ loads CommandButton.ini and SpecialPower.ini with
/// the other startup INI (GameEngine.cpp:428-458), so a fixture's buttons and
/// powers exist before any Object template binds them.
pub(crate) fn admit_fixture_content_with_actions(
    world: &mut GameLogic,
    objects: &[FixtureObject],
    weapons: &[FixtureWeapon],
    actions: &str,
) {
    let walks = objects.iter().any(|object| object.walker);
    let flies = objects.iter().any(|object| object.missile);
    if walks || flies {
        let mut locomotors = game_engine::common::ini::ini_locomotor::LocomotorStore::new_owned();
        let mut source = String::new();
        if walks {
            source.push_str(&format!(
                "Locomotor {FIXTURE_WALK_LOCOMOTOR}\n Surfaces = GROUND\n Speed = 30\n Acceleration = 60\n TurnRate = 360\n Appearance = TWO_LEGS\nEnd\n"
            ));
        }
        if flies {
            source.push_str(&format!(
                "Locomotor {FIXTURE_MISSILE_LOCOMOTOR}\n Surfaces = AIR\n Speed = 225\n MinSpeed = 120\n Acceleration = 675\n Braking = 0\n TurnRate = 100\n MaxThrustAngle = 45\n AllowAirborneMotiveForce = Yes\n Appearance = THRUST\nEnd\n"
            ));
        }
        locomotors
            .apply_source(&source)
            .expect("fixture locomotor");
        world
            .admit_locomotor_definitions(locomotors)
            .expect("fixture locomotor admitted before Object content");
    }
    if objects.iter().any(|object| {
        object
            .modules
            .iter()
            .any(|m| m.contains(FIXTURE_RADAR_UPGRADE))
    }) {
        crate::game_logic::host_upgrade_rules::register_test_upgrade(
            world,
            FIXTURE_RADAR_UPGRADE,
            "OBJECT",
            0,
            1,
        );
    }
    let text: String = objects.iter().map(FixtureObject::ini).collect();
    let sources = [("fixture-objects.ini".to_string(), text)];
    if !actions.is_empty() {
        let sciences =
            std::sync::Arc::new(game_engine::common::rts::science::ScienceNameFacts::default());
        let mut definitions =
            game_engine::common::thing::receiving_module_content::ReceivingActionDefinitions::default();
        definitions
            .apply_source(actions, &sciences)
            .expect("fixture action definitions parse");
        let content = crate::assets::ReceivingObjectContent::from_sources_with_catalogs(
            sources,
            sciences,
            std::sync::Arc::new(definitions),
        )
        .expect("fixture Object content parses");
        let weapons = (!weapons.is_empty()).then(|| fixture_weapon_catalog(weapons));
        world
            .admit_receiving_module_content_with_weapons(content, weapons)
            .expect("fixture Object, Weapon and action content admitted before NewGame");
        // As the shell does, the same CommandButton/CommandSet source also
        // fills this world's own ControlBar (C++ TheControlBar INI load).
        world.load_own_command_ini_for_test(actions);
        return;
    }
    if weapons.is_empty() {
        world
            .admit_object_ini_sources(sources)
            .expect("fixture Object content admitted before NewGame");
        return;
    }
    let content = crate::assets::ReceivingObjectContent::from_sources(sources)
        .expect("fixture Object content parses");
    world
        .admit_receiving_module_content_with_weapons(content, Some(fixture_weapon_catalog(weapons)))
        .expect("fixture Object and Weapon content admitted before NewGame");
}

/// One authored fixture Weapon definition (Weapon.ini block). Unset fields
/// keep the C++ WeaponTemplate defaults (Weapon.cpp WeaponTemplate ctor).
#[derive(Clone, Debug)]
pub(crate) struct FixtureWeapon {
    name: String,
    fields: Vec<String>,
}

impl FixtureWeapon {
    pub(crate) fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            fields: Vec::new(),
        }
    }

    /// A raw Weapon field line, e.g. `"AntiAirborneVehicle = Yes"`.
    pub(crate) fn field(mut self, line: impl Into<String>) -> Self {
        self.fields.push(line.into());
        self
    }

    pub(crate) fn damage(self, damage: f32) -> Self {
        self.field(format!("PrimaryDamage = {damage}"))
    }

    pub(crate) fn radius(self, radius: f32) -> Self {
        self.field(format!("PrimaryDamageRadius = {radius}"))
    }

    pub(crate) fn range(self, range: f32) -> Self {
        self.field(format!("AttackRange = {range}"))
    }

    pub(crate) fn min_range(self, range: f32) -> Self {
        self.field(format!("MinimumAttackRange = {range}"))
    }

    pub(crate) fn delay_ms(self, delay: u32) -> Self {
        self.field(format!("DelayBetweenShots = {delay}"))
    }

    pub(crate) fn damage_type(self, damage_type: &str) -> Self {
        self.field(format!("DamageType = {damage_type}"))
    }

    pub(crate) fn clip(self, size: u32, reload_ms: u32) -> Self {
        self.field(format!("ClipSize = {size}"))
            .field(format!("ClipReloadTime = {reload_ms}"))
    }

    pub(crate) fn anti_air(self) -> Self {
        self.field("AntiAirborneVehicle = Yes")
            .field("AntiAirborneInfantry = Yes")
    }

    /// Author the stat fields a test states as a host `Weapon` as Weapon.ini
    /// lines (seconds become msec, the C++ INI unit); runtime fire state is
    /// not authored content and stays the caller's to set on the instance.
    pub(crate) fn from_stats(name: impl Into<String>, stats: &crate::game_logic::Weapon) -> Self {
        fn yes(flag: bool) -> &'static str {
            if flag { "Yes" } else { "No" }
        }
        fn msec(seconds: f32) -> u32 {
            (seconds.max(0.0) * 1000.0).round() as u32
        }
        let mut weapon = Self::new(name)
            .damage(stats.damage)
            .range(stats.range)
            .delay_ms(msec(stats.reload_time))
            .field(format!("AntiGround = {}", yes(stats.can_target_ground)))
            .field(format!(
                "AntiAirborneVehicle = {}",
                yes(stats.can_target_air)
            ))
            .field(format!(
                "AntiAirborneInfantry = {}",
                yes(stats.can_target_air)
            ));
        // C++ WeaponSpeed 999999 is the instant-hit sentinel.
        weapon = weapon.field(if stats.projectile_speed > 0.0 {
            format!("WeaponSpeed = {}", stats.projectile_speed)
        } else {
            "WeaponSpeed = 999999".to_string()
        });
        if stats.min_range > 0.0 {
            weapon = weapon.min_range(stats.min_range);
        }
        if stats.splash_radius > 0.0 {
            weapon = weapon.radius(stats.splash_radius);
        }
        if stats.pre_attack_delay > 0.0 {
            weapon = weapon.field(format!("PreAttackDelay = {}", msec(stats.pre_attack_delay)));
        }
        if stats.clip_size > 0 {
            weapon = weapon.clip(stats.clip_size, msec(stats.clip_reload_time));
        }
        weapon
    }

    pub(crate) fn ini(&self) -> String {
        let mut text = format!("Weapon {}\n", self.name);
        for field in &self.fields {
            text.push_str(&format!(" {field}\n"));
        }
        text.push_str("End\n");
        text
    }
}

/// Parse fixture Weapons through the ordinary Weapon.ini loader.
pub(crate) fn fixture_weapon_rules(
    weapons: &[FixtureWeapon],
) -> Vec<(String, generals_sim::weapon::WeaponDefinition)> {
    let text: String = weapons.iter().map(FixtureWeapon::ini).collect();
    let mut rules = std::collections::HashMap::new();
    let parsed = crate::assets::ini_template_loader::parse_weapon_definitions_ini_into(
        &mut rules,
        &text,
        crate::assets::ini_template_loader::WeaponDefinitionLoadType::Normal,
    );
    assert_eq!(
        parsed,
        weapons.len(),
        "every fixture Weapon parses:\n{text}"
    );
    let mut rules: Vec<_> = rules
        .into_values()
        .map(|rule| (rule.name.clone(), rule))
        .collect();
    rules.sort_by(|a, b| a.0.cmp(&b.0));
    rules
}

fn fixture_weapon_catalog(weapons: &[FixtureWeapon]) -> generals_sim::weapon::WeaponCatalog {
    generals_sim::weapon::WeaponCatalog::from_named_definitions(fixture_weapon_rules(weapons))
        .expect("valid fixture weapon catalog")
}

/// Author a hand-built template's default WeaponSet (`Weapon = PRIMARY/
/// SECONDARY/TERTIARY` from `weapons` in slot order) bound to the fixture
/// Weapons parsed as Weapon.ini, as C++ ThingTemplate WeaponSets name
/// TheWeaponStore templates.
pub(crate) fn arm_template(
    template: &mut crate::game_logic::ThingTemplate,
    slots: [Option<FixtureWeapon>; 3],
) {
    let names = slots.each_ref().map(|slot| slot.as_ref().map(|weapon| weapon.name.clone()));
    assert!(names.iter().any(Option::is_some), "a WeaponSet authors a slot");
    template.weapons.primary_weapon_name = names[0].clone();
    template.weapons.secondary_weapon_name = names[1].clone();
    template.weapons.tertiary_weapon_name = names[2].clone();
    let weapons: Vec<_> = slots.into_iter().flatten().collect();
    let catalog = fixture_weapon_catalog(&weapons);
    template.bind_receiving_weapon_sets(&catalog);
}

/// Give an Object a fixture-authored default WeaponSet (PRIMARY, SECONDARY,
/// TERTIARY) and instantiate it, as C++ WeaponSet::updateWeaponSet does when
/// an Object's set is (re)selected.
pub(crate) fn arm_slots(object: &mut crate::game_logic::Object, slots: [Option<FixtureWeapon>; 3]) {
    arm_template(object.template_mut(), slots);
    assert!(
        object.rebind_receiving_weapon_row_if_changed(None, 0),
        "authored WeaponSet row binds"
    );
}

/// [`arm_slots`] filling PRIMARY.. in order.
pub(crate) fn arm(object: &mut crate::game_logic::Object, weapons: &[FixtureWeapon]) {
    assert!(weapons.len() <= 3, "a WeaponSet has three slots");
    arm_slots(object, std::array::from_fn(|slot| weapons.get(slot).cloned()));
}

/// Equip a secondary pilot rifle without granting it to other infantry.
pub(crate) fn arm_pilot_sniper(object: &mut crate::game_logic::Object, range: f32) {
    arm_slots(object, [
        None,
        Some(FixtureWeapon::new("PilotRifle").damage(1.).range(range).damage_type("KILL_PILOT")),
        None,
    ]);
}

/// [`arm`] with one PRIMARY authored from a test's stated stats.
pub(crate) fn arm_with_stats(object: &mut crate::game_logic::Object, stats: crate::game_logic::Weapon) {
    arm_with_stats_and_fields(object, stats, &[]);
}

pub(crate) fn arm_with_stats_and_fields(
    object: &mut crate::game_logic::Object,
    stats: crate::game_logic::Weapon,
    fields: &[&str],
) {
    arm_with_slot_stats_and_fields(object, [Some(stats), None, None], [fields, &[], &[]]);
}

/// [`arm_slots`] authored from a test's stated stats (plus its stated fire
/// state on the instance). A slot keeps the Weapon
/// name its template already authors (name-keyed rules such as Jarmen Kell's
/// rifle read it), else gets a per-slot fixture name.
pub(crate) fn arm_with_slot_stats(
    object: &mut crate::game_logic::Object,
    slots: [Option<crate::game_logic::Weapon>; 3],
) {
    arm_with_slot_stats_and_fields(object, slots, [&[], &[], &[]]);
}

/// [`arm_with_slot_stats`] with extra Weapon.ini lines per slot, for rules
/// the stat struct does not carry (`PreAttackType = PER_CLIP`, ...).
pub(crate) fn arm_with_slot_stats_and_fields(
    object: &mut crate::game_logic::Object,
    slots: [Option<crate::game_logic::Weapon>; 3],
    fields: [&[&str]; 3],
) {
    let template = &object.thing().template;
    let authored = [
        template.weapons.primary_weapon_name.clone(),
        template.weapons.secondary_weapon_name.clone(),
        template.weapons.tertiary_weapon_name.clone(),
    ];
    let mut slot = 0;
    let weapons = slots.each_ref().map(|stats| {
        let name = authored[slot]
            .clone()
            .unwrap_or_else(|| format!("FixtureWeapon{slot}"));
        let extra = fields[slot];
        slot += 1;
        stats.as_ref().map(|stats| {
            extra
                .iter()
                .fold(FixtureWeapon::from_stats(name, stats), |weapon, line| {
                    weapon.field(*line)
                })
        })
    });
    arm_slots(object, weapons);
    // Fire state the test states is instance state, not authored content.
    for (slot, stats) in (0u8..).zip(slots) {
        if let (Some(stats), Some(weapon)) = (stats, object.armament.slot_mut(slot)) {
            weapon.last_fire_time = stats.last_fire_time;
            weapon.last_fire_frame = stats.last_fire_frame;
            if stats.ammo.is_some() {
                weapon.ammo = stats.ammo;
            }
            weapon.reloading_clip |= stats.reloading_clip;
            if stats.last_bonus_rof != 0.0 {
                weapon.last_bonus_rof = stats.last_bonus_rof;
            }
            if stats.next_fire_frame != 0 {
                weapon.next_fire_frame = stats.next_fire_frame;
            }
            // Weapon::getStatus before the deadline reports the status the
            // last shot left (BetweenFiringShots / ReloadingClip).
            if stats.frame_clock_status != Default::default() {
                weapon.frame_clock_status = stats.frame_clock_status;
            }
        }
    }
}

/// Re-author one WeaponSet slot from a test's stated stats, keeping the
/// Object's other current slots, as a test that swaps one weapon intends.
pub(crate) fn arm_slot_with_stats(
    object: &mut crate::game_logic::Object,
    slot: u8,
    stats: crate::game_logic::Weapon,
) {
    let mut slots: [Option<crate::game_logic::Weapon>; 3] =
        std::array::from_fn(|index| object.armament.slot(index as u8).cloned());
    slots[usize::from(slot)] = Some(stats);
    arm_with_slot_stats(object, slots);
}

/// Give a hand-built Object an authored current Locomotor parsed from
/// Locomotor.ini `fields` (C++ AIUpdateInterface `m_curLocomotor`): movement,
/// turning and lift run only `if (m_curLocomotor)` (AIUpdate.cpp doLocomotor).
/// Fields the test then assigns on the instance override the authored ones.
pub(crate) fn locomote(object: &mut crate::game_logic::Object, fields: &[&str]) {
    let mut text = String::from("Locomotor FixtureHandLocomotor\n");
    for field in fields {
        text.push_str(&format!(" {field}\n"));
    }
    text.push_str("End\n");
    let mut store = game_engine::common::ini::ini_locomotor::LocomotorStore::new_owned();
    store.apply_source(&text).expect("fixture Locomotor parses");
    let binding = crate::game_logic::locomotor_bootstrap::resolve_host_locomotor_binding_in(
        Some(&store),
        "FixtureHandLocomotor",
    )
    .expect("fixture Locomotor resolves");
    crate::game_logic::locomotor_bootstrap::apply_host_locomotor_binding(object, &binding);
}

/// Author Locomotor.ini `source` into `world`'s own catalog (C++ the
/// engine's TheLocomotorStore holds Locomotor.ini before Object content).
pub(crate) fn author_locomotors(world: &mut GameLogic, source: &str) -> usize {
    world
        .rules.combat_rules.locomotor_definitions
        .store_mut()
        .apply_source(source)
        .expect("fixture Locomotor parses")
}

/// Declare named Objects with no authored modules (content-only witnesses).
pub(crate) fn admit_declared_objects(world: &mut GameLogic, names: &[&str]) {
    let objects: Vec<_> = names.iter().map(|name| FixtureObject::new(*name)).collect();
    admit_fixture_objects(world, &objects);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_logic::{Player, Team};

    #[test]
    fn armed_fixture_object_fires_only_its_authored_weapon_set() {
        let mut world = GameLogic::new();
        world.add_player(Player::new(0, Team::USA, "Gunner", true));
        admit_fixture_content(
            &mut world,
            &[
                FixtureObject::new("FixtureGunner")
                    .kind_of("INFANTRY CAN_ATTACK")
                    .health(100.0)
                    .walker()
                    .armed("FixtureGun"),
                FixtureObject::new("FixtureUnarmed")
                    .kind_of("INFANTRY")
                    .health(100.0),
            ],
            &[FixtureWeapon::new("FixtureGun").damage(12.0).range(150.0)],
        );
        let gunner = world
            .create_object_for_player("FixtureGunner", 0, glam::Vec3::ZERO)
            .expect("armed fixture object");
        let weapon = world
            .host_object(gunner)
            .unwrap()
            .armament.weapon
            .as_ref()
            .expect("authored WeaponSet instantiates its PRIMARY");
        assert_eq!(weapon.damage, 12.0);
        assert_eq!(weapon.range, 150.0);
        let unarmed = world
            .create_object_for_player("FixtureUnarmed", 0, glam::Vec3::ZERO)
            .expect("unarmed fixture object");
        assert!(world.host_object(unarmed).unwrap().armament.weapon.is_none());
    }

    #[test]
    fn arm_instantiates_its_authored_weapon_set() {
        use crate::game_logic::{ObjectId, ThingTemplate};
        let mut object =
            crate::game_logic::Object::new(ThingTemplate::new("FixtureHandGunner"), ObjectId(7), Team::USA);
        arm(
            &mut object,
            &[
                FixtureWeapon::new("FixtureHandGun").damage(9.0).range(80.0),
                FixtureWeapon::new("FixtureHandRocket")
                    .damage(30.0)
                    .anti_air(),
            ],
        );
        let primary = object.armament.slot(0).expect("PRIMARY");
        assert_eq!((primary.damage, primary.range), (9.0, 80.0));
        assert_eq!(object.armament.slot(1).expect("SECONDARY").damage, 30.0);
        assert!(object.armament.slot(2).is_none());
    }
}

/// Apply explosive damage from no source through the receiving world's body.
pub(crate) fn apply_fixture_damage(logic: &mut GameLogic, id: ObjectId, amount: f32) {
    use crate::game_logic::{
        combat::DamageType, host_usa_pilot::HostDeathType, object::DamageHitContext,
    };
    let kind = DamageType::Explosive;
    let context = DamageHitContext::new(None, None, kind);
    let _ = logic.apply_owned_damage(
        id,
        amount,
        None,
        kind,
        HostDeathType::from_host_damage_type(kind),
        None,
        &context,
    );
}

/// Heal up to the requested amount or use the script setter to reduce health.
pub(crate) fn set_fixture_health(logic: &mut GameLogic, id: ObjectId, health: f32) {
    let Some(current) = logic.host_object(id).map(|o| o.active_body_ledger.health.current) else {
        return;
    };
    if health > current {
        let body_frame = logic.timing.frame;
        let Some((object, observations)) = logic.host_object_and_health_events_mut(id) else {
            return;
        };
        object.heal(health - current, observations, body_frame);
    } else {
        logic.set_health_absolute_authority_aware(id, health);
    }
}
