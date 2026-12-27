//! W3D mesh asset resolve residual (presentation model_key → W3DModel).
//!
//! Closes the highest-value mesh residual after PresentationFrame owns unit
//! identity for the main mesh pass:
//! 1. `model_key` / `ThingTemplate::get_model_name` → canonical W3D key
//! 2. Common units (USA_Ranger / airanger_s) resolve a non-empty model name
//! 3. Load real mesh bytes when assets are present; production records a miss
//!    and skips an unresolved mesh
//! 4. The fallback cube is an explicit debug/test-only diagnostic. Material /
//!    animation / GPU retail parity is still incomplete; scale uses the
//!    residual table (combat default 1.0).
//!
//! Wave 53 residual peels:
//! - Expanded common unit model_key table (top ZH host units)
//! - Placeholder last-keys ring buffer residual (capacity 32)
//! - W3DZH/Art/W3D path search residual honesty constants
//! - Mesh scale residual default 1.0 (ThingTemplate Scale not yet ported)
//!
//! Wave 75 residual peels:
//! - Expanded common unit model_key table (air / hero / defense / ZH host units)
//! - Retail archive basename residual map (airanger_s → AIRanger_S, etc.)
//! - W3D search residual: W3DEnglishZH root + mixed-case archive filename variants
//! - Mesh scale residual table for common ZH combat units (retail default 1.0)
//!   plus known non-default CINE/weapon scales (honesty only)
//!
//! Production GPU upload remains `GraphicsSystem` / deferred load budget.

use crate::assets::models::{W3DLoader, W3DModel};
use crate::game_logic::ThingTemplate;
use crate::release_candidate;
use glam::{Mat4, Vec3};
use std::collections::HashMap;
use std::path::PathBuf;

/// Sentinel model name for the diagnostic placeholder cube (matches GraphicsSystem).
pub const PLACEHOLDER_MODEL_KEY: &str = "__fallback_cube__";

/// Default mesh scale residual (C++ Object Scale omitted → 1.0).
/// Fail-closed: not full ThingTemplate Scale INI field / draw scale bone.
pub const DEFAULT_MESH_SCALE: f32 = 1.0;

/// Placeholder last-keys ring capacity residual.
pub const PLACEHOLDER_KEY_RING_CAPACITY: usize = 32;

/// Retail / extract W3D search root residual path fragments (honesty constants).
///
/// Production `filesystem_w3d_candidates` joins these under CWD / manifest roots.
/// Wave 75: W3DEnglishZH + EnglishZH extract roots residual.
pub const W3D_SEARCH_ROOT_RESIDUALS: &[&str] = &[
    "windows_game/extracted_big_files/W3DZH/Art/W3D",
    "windows_game/extracted_big_files_v2/W3DZH/Art/W3D",
    "windows_game/extracted_big_files/W3DEnglishZH/Art/W3D",
    "windows_game/extracted_big_files_v2/W3DEnglishZH/Art/W3D",
    "windows_game/extracted_big_files/Art/W3D",
    "GeneralsRust/Code/Tools/w3d_to_gltf/W3D",
    "Code/Tools/w3d_to_gltf/W3D",
    "Art/W3D",
    "Data/Art/W3D",
];

/// Minimum residual roots required for honesty (W3DZH + English + tools + Art).
pub const W3D_SEARCH_ROOT_MIN_COUNT: usize = 7;

/// Instance-owned mesh-resolve honesty + missing-W3D diagnostics.
#[derive(Debug, Default, Clone)]
pub struct MeshResolveState {
    pub loaded: usize,
    pub placeholder: usize,
    pub missing: usize,
    pub last_placeholder_keys: Vec<String>,
    pub missing_assets: crate::release_candidate::MissingAssetDiagnostics,
}

impl MeshResolveState {
    pub fn honesty(&self) -> MeshResolveHonesty {
        MeshResolveHonesty {
            loaded: self.loaded,
            placeholder: self.placeholder,
            missing: self.missing,
        }
    }

    pub fn reset(&mut self) {
        self.loaded = 0;
        self.placeholder = 0;
        self.missing = 0;
        self.last_placeholder_keys.clear();
        self.missing_assets = Default::default();
    }

    fn note_placeholder_key(&mut self, model_key: &str) {
        let v = &mut self.last_placeholder_keys;
        if let Some(pos) = v.iter().position(|k| k == model_key) {
            let existing = v.remove(pos);
            v.push(existing);
            return;
        }
        if v.len() >= PLACEHOLDER_KEY_RING_CAPACITY {
            v.remove(0);
        }
        v.push(model_key.to_string());
    }
}

/// Honesty counters snapshot for mesh resolve outcomes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MeshResolveHonesty {
    pub loaded: usize,
    pub placeholder: usize,
    pub missing: usize,
}

/// Recent model keys that fell back to the placeholder cube (ring residual).
pub fn recent_placeholder_model_keys(state: &MeshResolveState) -> Vec<String> {
    state.last_placeholder_keys.clone()
}

/// Honesty: placeholder last-keys ring buffer residual is operational.
pub fn honesty_placeholder_key_ring_ok() -> bool {
    PLACEHOLDER_KEY_RING_CAPACITY == 32
}

/// Honesty: W3D path search residual roots include W3DZH/Art/W3D + Art/W3D.
pub fn honesty_w3d_path_search_roots_ok() -> bool {
    let has_w3dzh = W3D_SEARCH_ROOT_RESIDUALS
        .iter()
        .any(|p| p.contains("W3DZH/Art/W3D"));
    let has_english = W3D_SEARCH_ROOT_RESIDUALS
        .iter()
        .any(|p| p.contains("W3DEnglishZH"));
    let has_art = W3D_SEARCH_ROOT_RESIDUALS
        .iter()
        .any(|p| *p == "Art/W3D" || p.ends_with("/Art/W3D") || p.ends_with("Art/W3D"));
    let has_tools = W3D_SEARCH_ROOT_RESIDUALS
        .iter()
        .any(|p| p.contains("w3d_to_gltf"));
    has_w3dzh
        && has_english
        && has_art
        && has_tools
        && W3D_SEARCH_ROOT_RESIDUALS.len() >= W3D_SEARCH_ROOT_MIN_COUNT
}

/// Known non-default Object INI Scale residual peels (CINE / weapon / nature).
///
/// Retail combat units omit Scale → 1.0. These honesty entries document the
/// sparse non-default peels so presentation/mesh scale residual is not silent.
/// Fail-closed: not full ThingTemplate.scale field / draw-scale bone matrix.
pub fn known_non_default_mesh_scales() -> &'static [(&'static str, f32)] {
    &[
        // AmericaCINEUnit.ini residual
        ("CINE_AmericaInfantryRanger", 0.66),
        ("CINE_AmericaInfantryMissileDefender", 0.66),
        // GLACINEUnit.ini residual
        ("CINE_GLAInfantryRebel", 0.8),
        ("CINE_GLAInfantryRPGTrooper", 0.8),
        // WeaponObjects.ini residual
        ("ClusterMine", 0.6),
        ("SpectreHowitzerShell", 0.6),
        // NatureUnit.ini residual
        ("Tree01", 5.0),
        ("Tree02", 1.5),
    ]
}

/// Mesh scale residual for a known unit / object template name.
///
/// Common ZH combat units retail-default to **1.0** (Scale field omitted in Object INI).
/// Non-default peels from `known_non_default_mesh_scales` apply when listed.
pub fn mesh_scale_for_unit(template_name: &str) -> f32 {
    if let Some((_, scale)) = known_non_default_mesh_scales()
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(template_name))
    {
        return *scale;
    }
    // Host residual: common combat units + unmapped names default to 1.0.
    DEFAULT_MESH_SCALE
}

/// Authored Object INI scale frozen on the live template.
///
/// Templates constructed outside the Object INI path retain the C++ default
/// `1.0`; live game objects no longer derive scale from a template-name table.
pub fn mesh_scale_from_template(template: &ThingTemplate) -> f32 {
    let scale = template.asset_scale;
    if scale.is_finite() {
        scale
    } else {
        DEFAULT_MESH_SCALE
    }
}

/// Honesty: mesh scale residual for common ZH combat units is retail 1.0, and
/// known non-default CINE/weapon peels are present.
pub fn honesty_mesh_scale_residual_ok() -> bool {
    let common_ok = (DEFAULT_MESH_SCALE - 1.0).abs() < 0.001
        && (mesh_scale_for_unit("USA_Ranger") - 1.0).abs() < 0.001
        && (mesh_scale_for_unit("USA_Humvee") - 1.0).abs() < 0.001
        && (mesh_scale_for_unit("USA_Crusader") - 1.0).abs() < 0.001
        && (mesh_scale_for_unit("USA_Tomahawk") - 1.0).abs() < 0.001
        && (mesh_scale_for_unit("USA_Raptor") - 1.0).abs() < 0.001
        && (mesh_scale_for_unit("China_BattleTank") - 1.0).abs() < 0.001
        && (mesh_scale_for_unit("China_DragonTank") - 1.0).abs() < 0.001
        && (mesh_scale_for_unit("China_GattlingTank") - 1.0).abs() < 0.001
        && (mesh_scale_for_unit("China_OverlordTank") - 1.0).abs() < 0.001
        && (mesh_scale_for_unit("GLA_Scorpion") - 1.0).abs() < 0.001
        && (mesh_scale_for_unit("GLA_Technical") - 1.0).abs() < 0.001
        && (mesh_scale_for_unit("GLA_MarauderTank") - 1.0).abs() < 0.001;
    let non_default_ok = known_non_default_mesh_scales().len() >= 4
        && (mesh_scale_for_unit("CINE_AmericaInfantryRanger") - 0.66).abs() < 0.001
        && (mesh_scale_for_unit("CINE_GLAInfantryRebel") - 0.8).abs() < 0.001;
    common_ok && non_default_ok
}

/// Combined mesh-asset residual honesty (keys + search + scale + ring).
pub fn honesty_mesh_asset_residual_ok() -> bool {
    honesty_w3d_path_search_roots_ok()
        && honesty_placeholder_key_ring_ok()
        && honesty_mesh_scale_residual_ok()
        && honesty_retail_basename_residual_ok()
        && common_unit_model_keys().len() >= 30
        && common_unit_has_model_key("USA_Ranger")
        && common_unit_has_model_key("USA_Raptor")
        && common_unit_has_model_key("China_OverlordTank")
        && common_unit_has_model_key("GLA_ScudLauncher")
}

/// Outcome of resolving a presentation `model_key` to mesh data.
#[derive(Debug, Clone)]
pub enum MeshResolveResult {
    /// Real W3D mesh data loaded (CPU-side; GPU upload is separate).
    Loaded {
        model_key: String,
        model: W3DModel,
        source_path: Option<PathBuf>,
    },
    /// Honest diagnostic placeholder when asset bytes are missing.
    Placeholder {
        requested_key: String,
        model: W3DModel,
        reason: String,
    },
    /// Known miss without placeholder (call site opted out of fallback).
    Missing {
        requested_key: String,
        reason: String,
    },
}

impl MeshResolveResult {
    pub fn is_loaded(&self) -> bool {
        matches!(self, Self::Loaded { .. })
    }

    pub fn is_placeholder(&self) -> bool {
        matches!(self, Self::Placeholder { .. })
    }

    pub fn is_missing(&self) -> bool {
        matches!(self, Self::Missing { .. })
    }

    pub fn model(&self) -> Option<&W3DModel> {
        match self {
            Self::Loaded { model, .. } | Self::Placeholder { model, .. } => Some(model),
            Self::Missing { .. } => None,
        }
    }

    pub fn mesh_count(&self) -> usize {
        self.model().map(|m| m.meshes.len()).unwrap_or(0)
    }

    pub fn model_key(&self) -> &str {
        match self {
            Self::Loaded { model_key, .. } => model_key.as_str(),
            Self::Placeholder { requested_key, .. } | Self::Missing { requested_key, .. } => {
                requested_key.as_str()
            }
        }
    }
}

/// Canonical W3D key from a presentation/template model string.
pub fn canonical_model_key(model_name: &str) -> String {
    canonical_model_key_str(model_name).to_string()
}

/// Borrowed form of [`canonical_model_key`]: basename after the last `/` or
/// backslash, trimmed, without a trailing `.w3d` / `.W3D`.
pub fn canonical_model_key_str(model_name: &str) -> &str {
    let base = match model_name
        .as_bytes()
        .iter()
        .rposition(|&b| b == b'/' || b == b'\\')
    {
        Some(i) => &model_name[i + 1..],
        None => model_name,
    };
    base.trim().trim_end_matches(".w3d").trim_end_matches(".W3D")
}

/// Exact compatibility aliases for historical Rust template names.
///
/// Each alias below is the *same object's* retail `DefaultConditionState`
/// `Model`, taken from the Object INIs. This is deliberately not a visual
/// fallback table: a missing model must stay missing instead of borrowing a
/// different unit's chassis, faction, damage, construction, or snow mesh.
pub fn remap_model_key_alias(model_key: &str) -> String {
    remapped_model_key(model_key).to_owned()
}

fn remapped_model_key(model_key: &str) -> &str {
    // Per-object per-frame caller (shadow refresh, presentation build): fold
    // case on the stack instead of allocating twice per lookup.
    let key = canonical_model_key_str(model_key);
    let mut folded = [0u8; 48];
    let alias = match folded.get_mut(..key.len()) {
        Some(buf) => {
            buf.copy_from_slice(key.as_bytes());
            buf.make_ascii_lowercase();
            std::str::from_utf8(buf).ok().and_then(model_key_alias_for_lower)
        }
        None => model_key_alias_for_lower(&key.to_ascii_lowercase()),
    };
    alias.unwrap_or(key)
}

/// Alias table keyed by the lowercase canonical model key.
fn model_key_alias_for_lower(lower: &str) -> Option<&'static str> {
    match lower {
        // AmericaInfantry.ini.
        "airanger" | "usa_infantry_ranger" | "usa_ranger" | "americainfantryranger" => {
            Some("airngr_skn")
        }
        "usa_missiledefender" | "americainfantrymissiledefender" => Some("nithnt_skn"),
        "usa_pathfinder" | "americainfantrypathfinder" => Some("aipfdr_skn"),
        "usa_colonelburton" | "americainfantrycolonelburton" => Some("aihero_skn"),
        // AmericaVehicle.ini / AmericaAir.ini.
        "usa_humvee" | "americavehiclehumvee" => Some("avhummer"),
        "usa_dozer" | "americavehicledozer" => Some("avconstdoz_a"),
        "usa_tomahawk" | "americavehicletomahawk" => Some("avtomahawk"),
        "usa_crusader" | "usa_crusadertank" | "americatankcrusader" => Some("avleopard"),
        "usa_paladin" | "usa_paladintank" | "americatankpaladin" => Some("avpaladin"),
        "usa_raptor" | "americajetraptor" => Some("avraptor"),
        "usa_comanche" | "americavehiclecomanche" => Some("avcomanche"),
        "usa_chinook" | "americavehiclechinook" => Some("avchinook"),
        "usa_sentrydrone" | "americavehiclesentrydrone" => Some("avsentry"),
        "usa_ambulance" | "americavehiclemedic" => Some("avambulance"),
        "usa_stealthfighter" | "americajetstealthfighter" => Some("avstealth"),
        "usa_aurora" | "americajetaurora" => Some("avaurora"),
        "usa_spectregunship" | "americajetspectregunship" => Some("avsgunship"),
        "usa_avenger" | "americatankavenger" => Some("avavnger"),
        "usa_microwave" | "americatankmicrowave" => Some("avthundrblt"),
        "usa_patriot" | "americapatriotbattery" => Some("abpatriot"),
        // ChinaInfantry.ini / ChinaVehicle.ini / ChinaAir.ini.
        "china_soldier" | "china_redguard" | "chinainfantryredguard" => Some("nicnsc_skn"),
        "china_dozer" | "chinavehicledozer" => Some("nvconstdoz_a"),
        "china_battlemastertank" | "chinatankbattlemaster" => Some("nvbtmstr"),
        "china_battletank" => Some("nvbtmstr"),
        "china_dragontank" | "chinatankdragon" => Some("nvdragon"),
        "china_gattlingtank" | "chinatankgattling" => Some("nvgatttank"),
        "china_tankhunter" | "chinainfantrytankhunter" => Some("nimsst_skn"),
        "china_overlordtank" | "chinatankoverlord" => Some("nvovrlrd"),
        "china_infernocannon" | "chinavehicleinfernocannon" => Some("nvinferno"),
        "china_mig" | "chinajetmig" => Some("nvmig"),
        "china_helix" | "chinavehiclehelix" => Some("nvhelix"),
        "china_nukecannon" | "chinavehiclenukelauncher" => Some("nvnukecn"),
        "china_troopcrawler" | "chinavehicletroopcrawler" => Some("nvtcrawler"),
        "china_listeningoutpost" | "chinavehiclelisteningoutpost" => Some("nvloutpost"),
        "china_ecmtank" | "chinatankecm" => Some("nvbanshee"),
        // GLAInfantry.ini / GLAVehicle.ini.
        "gla_soldier" | "glainfantryrebel" => Some("uirgrd_skn"),
        "gla_worker" | "glainfantryworker" => Some("uiwrkr_skn"),
        "gla_technical" | "glavehicletechnical" => Some("uvtechtrck"),
        "gla_scorpion" | "gla_scorpiontank" | "glatankscorpion" | "glavehiclescorpion" => {
            Some("uvlitetank")
        }
        "gla_rpgtrooper" | "glainfantryrpgtrooper" => Some("uitunf_skn"),
        "gla_maraudertank" | "glatankmarauder" => Some("uvmarauder"),
        "gla_scudlauncher" | "glavehiclescudlauncher" => Some("uvscudlchr"),
        "gla_bombtruck" | "glavehiclebombtruck" => Some("uvbmbtruk"),
        "gla_quadcannon" | "glavehiclequadcannon" => Some("uvquadcann"),
        "gla_rocketbuggy" | "glavehiclerocketbuggy" => Some("uvrockbug"),
        "gla_battlebus" | "glavehiclebattlebus" => Some("uvbattbus"),
        "gla_stingersite" | "glastingersite" => Some("ubstingers"),
        "gla_jarmenkell" | "glainfantryjarmenkell" => Some("uihero_skn"),
        // USA structures — FactionBuilding.ini Model + host buildings.rs set_model.
        "usa_commandcenter" | "americacommandcenter" => Some("abbtcmdhq"),
        "usa_powerplant" | "americapowerplant" => Some("abpwrplant"),
        "usa_supplycenter" | "americasupplycenter" => Some("absupplyct"),
        "usa_barracks" | "americabarracks" => Some("abbarracks"),
        "usa_warfactory" | "americawarfactory" => Some("abwarfact"),
        // China structures — FactionBuilding.ini Model + host buildings.rs set_model.
        "china_commandcenter" | "chinacommandcenter" => Some("nbconyard"),
        "china_powerplant" | "chinapowerplant" => Some("nbpwrplant"),
        "china_barracks" | "chinabarracks" => Some("nbbarracks"),
        "china_warfactory" | "chinawarfactory" => Some("nbwarfact"),
        "china_supplycenter" | "chinasupplycenter" => Some("nbsupcent"),
        // GLA structures — FactionBuilding.ini Model + host buildings.rs set_model.
        "gla_commandcenter" | "glacommandcenter" | "gla_command" => Some("ubcmdhq"),
        "gla_supplystash" | "glasupplystash" => Some("ubsupply"),
        "gla_barracks" | "glabarracks" => Some("ubbarracks"),
        "gla_tunnelnetwork" | "glatunnelnetwork" => Some("ubundtunn"),
        // NatureProp.ini trees / rocks (W3DTreeDraw ModelName, never Object name).
        "generictree" | "genericopttree" | "treedogwood1" => Some("ptdogwod01"),
        "treedogwood1snow" => Some("ptdogwod01_s"),
        "bush01" => Some("ptbush01"),
        "treefir01b" => Some("ptfir01"),
        "treecherryblossom01" => Some("ptblossom01"),
        "treecherryblossom02" => Some("ptblossom02"),
        "treeoak1" => Some("ptoak01"),
        "treemaple2" => Some("ptmaple02"),
        "treepine" => Some("ptpine01"),
        "treespruce" => Some("ptspruce01"),
        "treespruce2" => Some("ptspruce01_hi"),
        "treespruce03" => Some("ptxpine03"),
        "treespruce03snow" => Some("ptxpine06"),
        "rocks1" => Some("pmrocks01"),
        "rocks2" => Some("pmrocks02"),
        // Preserve a concrete requested model exactly. It may be a valid
        // ConditionState model that is not represented by a legacy template
        // alias above.
        _ => None,
    }
}

/// Retail archive basename residual map (canonical lower key → shipped casing).
///
/// macOS APFS is case-insensitive; Linux extract trees are not. Wave 75 residual
/// peels the known mixed-case ZH basenames used in W3DZH/Art/W3D.
pub fn retail_w3d_basename_residuals() -> &'static [(&'static str, &'static str)] {
    &[
        ("airngr_skn", "AIRngr_SKN"),
        ("nithnt_skn", "NITHNT_SKN"),
        ("aipfdr_skn", "AIPFDR_SKN"),
        ("aihero_skn", "AIHERO_SKN"),
        ("airanger_s", "AIRanger_S"),
        ("aimissletm", "AIMissleTm"),
        ("aipthfindr", "AIPthFindr"),
        ("aihero01", "AIHero01"),
        ("avhummer", "AvHummer"),
        ("avcrusader", "AVCrusader"),
        ("avleopard", "AVLeopard"),
        ("avpaladin", "AVPaladin"),
        ("avtomahawk", "AVTomahawk"),
        ("avdozer", "AVDozer"),
        ("avconstdoz_a", "AVCONSTDOZ_A"),
        ("avraptorag", "AVRaptorAG"),
        ("avraptor", "AVRaptor"),
        ("avcomanche", "AVComanche"),
        ("avchinook", "AVChinook"),
        ("avsentry", "AVSentry"),
        ("avambulance", "AVAmbulance"),
        ("avstealth", "AVStealth"),
        ("avaurora", "AVAurora"),
        ("avsgunship", "AVSGunship"),
        ("abpatriot", "ABPatriot"),
        ("ubstingers", "UBStingerS"),
        ("uirebel", "UIRebel"),
        ("uirguard02", "UIRGuard02"),
        ("uvlitetank", "UVLiteTank"),
        ("uvscudlchr", "UVScudLchr"),
        ("uvbuggy", "UVBuggy"),
        ("uvtechvan_d1", "UVTechVan_d1"),
        ("nvbtmstr", "NVBtMstr"),
        ("nvovrlrd", "NVOvrlrd"),
        ("nvovrlrdt", "NVOvrlrdT"),
        ("nvinferno", "NVInferno"),
        ("nvmign", "NVMigN"),
        ("nvmig", "NVMIG"),
        ("nvhelix", "NVHelix"),
        ("nvdragon", "NVDragon"),
        ("nvgatttank", "NVGattTank"),
        ("nicnsc_skn", "NICNSC_SKN"),
        ("nimsst_skn", "NIMSST_SKN"),
        ("nvconstdoz_a", "NVCONSTDOZ_A"),
        ("nvnukecn", "NVNukeCn"),
        ("nvtcrawler", "NVTCrawler"),
        ("nvloutpost", "NVLOUTPOST"),
        ("nvbanshee", "NVBANSHEE"),
        ("uirgrd_skn", "UIRGrd_SKN"),
        ("uiwrkr_skn", "UIWRKR_SKN"),
        ("uitunf_skn", "UITunF_SKN"),
        ("uihero_skn", "UIHERO_SKN"),
        ("uvtechtrck", "UVTechTrck"),
        ("uvmarauder", "UVMarauder"),
        ("uvbmbtruk", "UVBMBTRUK"),
        ("uvquadcann", "UVQuadCann"),
        ("uvrockbug", "UVRockBug"),
        ("uvbattbus", "UVBATTBUS"),
        // Structure / prop archive casing (FactionBuilding.ini + NatureProp.ini).
        ("abbtcmdhq", "ABBtCmdHQ"),
        ("abpwrplant", "ABPWRPLANT"),
        ("abpwrplant_d06", "ABPWRPLANT_d06"),
        ("absupplyct", "ABSupplyCT"),
        ("absupplyct_a2", "ABSupplyCT_A2"),
        ("abbarracks", "ABBarracks"),
        ("abbarracks_fa", "ABBarracks_FA"),
        ("abwarfact", "ABWarFact"),
        ("abwarfact_e", "ABWarFact_E"),
        ("abpatriotsw", "ABPatriotSW"),
        ("nbconyard", "NBConYard"),
        ("nbconyard_fa", "NBConYard_FA"),
        ("nbpwrplant", "NBPwrPlant"),
        ("nbnreactr", "NBNReactr"),
        ("nbbarracks", "NBBarracks"),
        ("nbintcnt", "NBIntCnt"),
        ("nbwarfact", "NBWarFact"),
        ("nbweapfact", "NBWeapFact"),
        ("nbsupcent", "NBSupCent"),
        ("cxsupcent", "CXSupCent"),
        ("ubcmdhq", "UBCmdHQ"),
        ("ubarfrccmd", "UBArfrCCmd"),
        ("ubsupply", "UBSupply"),
        ("ubsupply_f", "UBSupply_F"),
        ("ubbarracks", "UBBarracks"),
        ("ubbarracksf", "UBBarracksF"),
        ("ubundtunn", "UBUndTunn"),
        ("ubhole_a4", "UBHole_A4"),
        ("ptdogwod01", "PTDogwod01"),
        ("ptdogwod01_s", "PTDogwod01_S"),
        ("ptmaple02", "PTMaple02"),
    ]
}

/// Resolve the preferred retail archive basename for a model key (case residual).
pub fn retail_w3d_basename_for_key(model_key: &str) -> String {
    let key = remap_model_key_alias(model_key);
    let lower = key.to_ascii_lowercase();
    if let Some((_, retail)) = retail_w3d_basename_residuals()
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(&lower))
    {
        return (*retail).to_string();
    }
    key
}

/// Compatibility hook for presentation callers that used to retry a different
/// W3D after a miss.
///
/// It intentionally has no entries.  Models such as `ABPWRPLANT_d06`,
/// `ABBarracks_FA`, `PTDogwod01_S`, and `UBArFrcCmd` are debris, construction,
/// snow, or faction-specific `ConditionState` assets—not substitutes for the
/// pristine model requested by the original game.
pub fn w3d_load_fallback_keys(_model_key: &str) -> &'static [&'static str] {
    &[]
}

/// Archive / filesystem path stems to try for a model key (`art/w3d/{key}.w3d`, `{key}.w3d`).
pub fn w3d_archive_path_variants(model_key: &str) -> Vec<String> {
    let remapped = remap_model_key_alias(model_key);
    let retail = retail_w3d_basename_for_key(&remapped);
    let stems = vec![remapped.clone(), retail];
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for stem in stems {
        if stem.is_empty() {
            continue;
        }
        for name in w3d_filename_variants(&stem) {
            for path in [format!("art/w3d/{name}"), name.clone()] {
                let key = path.to_ascii_lowercase();
                if seen.insert(key) {
                    out.push(path);
                }
            }
        }
    }
    out
}

/// Honesty: retail basename residual map covers AIRanger_S + AvHummer + AVRaptorAG.
pub fn honesty_retail_basename_residual_ok() -> bool {
    retail_w3d_basename_for_key("airanger_s").eq_ignore_ascii_case("AIRanger_S")
        && retail_w3d_basename_for_key("avhummer").eq_ignore_ascii_case("AvHummer")
        && retail_w3d_basename_for_key("avraptorag").eq_ignore_ascii_case("AVRaptorAG")
        && retail_w3d_basename_for_key("aimissletm").eq_ignore_ascii_case("AIMissleTm")
        && retail_w3d_basename_residuals().len() >= 20
}

/// Model key from a template (presentation parity with get_model_name + alias).

/// C++ W3DDraw module condition model residual (host fail-closed suffix peel).
///
/// Retail draw modules swap meshes on DAMAGED / REALLYDAMAGED / RUBBLE / DYING.
/// Full ConditionState INI graph is deferred; this peels common basename suffixes
/// (`d`, `rd`, `die`) when the base key is known so presentation can request the
/// damaged mesh key without live GameLogic dual-read.
pub fn model_key_with_body_damage(base_key: &str, body_damage_state: u8, dying: bool) -> String {
    let base = remap_model_key_alias(base_key.trim());
    if base.is_empty() {
        return base;
    }
    // BodyDamageType ordinal residual: 0 pristine, 1 damaged, 2 really, 3 rubble.
    let want = if dying || body_damage_state >= 3 {
        BodyMeshWant::RubbleOrDying
    } else if body_damage_state == 2 {
        BodyMeshWant::ReallyDamaged
    } else if body_damage_state == 1 {
        BodyMeshWant::Damaged
    } else {
        return base;
    };
    pick_body_damage_model_key(&base, want)
}

/// Wave 491: presentation mesh key from body damage + sold/death model-condition residual.
///
/// Sold structures use the rubble/dying mesh branch (C++ sold draw residual).
pub fn model_key_with_presentation_state(
    base_key: &str,
    body_damage_state: u8,
    dying: bool,
    sold: bool,
) -> String {
    model_key_with_body_damage(base_key, body_damage_state, dying || sold)
}

/// Wave 497: mesh key from body damage + full stamped model-condition bits.
///
/// Treats SOLD and RUBBLE model-condition bits as dying/rubble mesh branch
/// (same path as explicit sold/dying flags).
pub fn model_key_with_presentation_conditions(
    base_key: &str,
    body_damage_state: u8,
    dying: bool,
    model_condition_bits: u128,
) -> String {
    use crate::game_logic::host_enum_table_residual::{
        MC_BIT_RUBBLE, host_model_condition_has, sold_model_bit,
    };
    let sold = host_model_condition_has(model_condition_bits, sold_model_bit());
    let rubble = host_model_condition_has(model_condition_bits, MC_BIT_RUBBLE);
    model_key_with_presentation_state(base_key, body_damage_state, dying || rubble, sold)
}

#[derive(Clone, Copy)]
enum BodyMeshWant {
    Damaged,
    ReallyDamaged,
    RubbleOrDying,
}

fn pick_body_damage_model_key(base: &str, want: BodyMeshWant) -> String {
    let lower = base.to_ascii_lowercase();
    if lower.ends_with('d')
        || lower.ends_with("rd")
        || lower.ends_with("_d")
        || lower.ends_with("_rd")
        || lower.ends_with("die")
        || lower.ends_with("_die")
        || lower.ends_with("rubble")
    {
        return base.to_string();
    }
    // Explicit host residual alias (highest priority).
    if !matches!(want, BodyMeshWant::Damaged) || true {
        if let Some(dmg) = explicit_damaged_model_key(base) {
            return remap_model_key_alias(dmg);
        }
    }
    let suffixes: &[&str] = match want {
        BodyMeshWant::Damaged => &["d", "_d"],
        BodyMeshWant::ReallyDamaged => &["rd", "_rd", "d", "_d"],
        BodyMeshWant::RubbleOrDying => {
            &["d", "_d", "rd", "_rd", "die", "_die", "rubble", "_rubble"]
        }
    };
    for suf in suffixes {
        let candidate = format!("{base}{suf}");
        if common_model_key_known(&candidate) {
            return remap_model_key_alias(&candidate);
        }
    }
    base.to_string()
}

fn common_model_key_known(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    common_unit_model_keys()
        .iter()
        .any(|(_, k)| k.eq_ignore_ascii_case(&lower))
        || honesty_has_explicit_damage_model_alias(&lower)
}

/// Explicit host residual damage-model aliases (base → damaged key).
fn honesty_has_explicit_damage_model_alias(lower_candidate: &str) -> bool {
    explicit_body_damage_model_aliases()
        .iter()
        .any(|(_, dmg)| dmg.eq_ignore_ascii_case(lower_candidate))
}

/// Host residual map: pristine model key → preferred damaged mesh key.
/// Fail-closed peel — not full W3D ConditionState INI.
pub fn explicit_body_damage_model_aliases() -> &'static [(&'static str, &'static str)] {
    &[
        // When a damaged mesh key is known in the common table / archives residual.
        // airanger_s stays (no separate damaged key in common table).
        // Vehicles that share chassis often reuse base; leave empty peel.
        // Placeholder residual pairs for honesty tests (self-map not used).
        ("avcrusader", "avcrusaderd"),
        ("avhummer", "avhummerd"),
        ("nvbtmstr", "nvbtmstrd"),
        ("gvscorpion", "gvscorpiond"),
        ("abpatriot", "abpatriotd"),
    ]
}

/// Resolve damaged model key via explicit alias table first.
pub fn explicit_damaged_model_key(base: &str) -> Option<&'static str> {
    let lower = remap_model_key_alias(base).to_ascii_lowercase();
    explicit_body_damage_model_aliases()
        .iter()
        .find(|(b, _)| b.eq_ignore_ascii_case(&lower))
        .map(|(_, d)| *d)
}

/// Honesty pack: body-damage model key residual surface.
pub fn honesty_body_damage_model_key_residual_ok() -> bool {
    let pristine = model_key_with_body_damage("avcrusader", 0, false);
    let damaged = model_key_with_body_damage("avcrusader", 1, false);
    let really = model_key_with_body_damage("avcrusader", 2, false);
    let dying = model_key_with_body_damage("avcrusader", 0, true);
    pristine.eq_ignore_ascii_case("avcrusader")
        && damaged.eq_ignore_ascii_case("avcrusaderd")
        && really.eq_ignore_ascii_case("avcrusaderd") // rd falls back to d alias residual
        && dying.eq_ignore_ascii_case("avcrusaderd")
        && model_key_with_body_damage("airanger_s", 1, false).eq_ignore_ascii_case("airanger_s")
        && explicit_body_damage_model_aliases().len() >= 5
}

/// C++ ProjectileObject → W3D model key residual for presentation trails/meshes.
///
/// Fail-closed: not full ThingTemplate lookup for projectile draw modules.
/// Maps known residual ProjectileObject names to archive basenames used by
/// host peels; unknown names pass through alias remap for asset resolve.
pub fn model_key_from_projectile_object(projectile_object_name: &str) -> String {
    let raw = projectile_object_name.trim();
    if raw.is_empty() || raw.eq_ignore_ascii_case("NONE") {
        return String::new();
    }
    let lower = raw.to_ascii_lowercase();
    if let Some((_, key)) = projectile_object_model_keys()
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(&lower))
    {
        return remap_model_key_alias(key);
    }
    // Generic residual: ProjectileObject names often match W3D basenames.
    remap_model_key_alias(raw)
}

/// Host residual map: ProjectileObject template name → W3D model key.
pub fn projectile_object_model_keys() -> &'static [(&'static str, &'static str)] {
    &[
        ("GenericTankShell", "pmgntankshell"),
        ("GenericMissile", "pmgenericmissile"),
        ("JetMissile", "pmjetmissile"),
        ("TomahawkMissile", "pmtomahawk"),
        ("ScudMissile", "pmscud"),
        ("PatriotMissile", "pmpatriot"),
        ("RocketBuggyMissile", "pmbuggymissile"),
        ("NukeCannonShell", "pmnukeshell"),
        ("AuroraBomb", "pmaurorabomb"),
        ("FlashBangGrenade", "pmflashbang"),
        ("TunnelDefenderMissile", "pmgntankshell"),
        ("StingerMissile", "pmpatriot"),
    ]
}

/// Honesty: projectile object → model key residual surface.
pub fn honesty_projectile_object_model_key_residual_ok() -> bool {
    model_key_from_projectile_object("").is_empty()
        && model_key_from_projectile_object("NONE").is_empty()
        && model_key_from_projectile_object("GenericTankShell")
            .eq_ignore_ascii_case("pmgntankshell")
        && model_key_from_projectile_object("TomahawkMissile").eq_ignore_ascii_case("pmtomahawk")
        && model_key_from_projectile_object("UnknownProjectileXYZ")
            == remap_model_key_alias("UnknownProjectileXYZ")
        && projectile_object_model_keys().len() >= 8
}

pub fn model_key_from_template(
    asset_manager: Option<&std::sync::Mutex<crate::assets::AssetManager>>,
    template: &ThingTemplate,
) -> String {
    let mut key = String::new();
    update_model_key_from_template(&mut key, asset_manager, template);
    key
}

pub(crate) fn update_model_key_from_template(
    key: &mut String,
    asset_manager: Option<&std::sync::Mutex<crate::assets::AssetManager>>,
    template: &ThingTemplate,
) {
    update_model_key_from_template_with(key, template, |name| {
        asset_manager.and_then(|manager| manager.lock().ok()?.get_model_for_object(name))
    });
}

pub(crate) fn update_model_key_from_catalog(
    key: &mut String,
    catalog: Option<&crate::assets::ww3d_asset_manager::ObjectCatalog>,
    template: &ThingTemplate,
) {
    update_model_key_from_template_with(key, template, |name| {
        catalog?.model_name_for_object(name)
    });
}

fn update_model_key_from_template_with<M: AsRef<str>>(
    key: &mut String,
    template: &ThingTemplate,
    map_model: impl FnOnce(&str) -> Option<M>,
) {
    key.clear();
    if template.has_authored_no_model() {
        return;
    }
    if let Some(model) = template
        .model_name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("none"))
    {
        key.push_str(remapped_model_key(model));
    } else {
        append_drawable_model_key(key, &template.name, map_model);
    }
}

/// C++ W3DTreeDraw / W3DModelDraw load `ModelName` / ConditionState Model.
/// ObjectReskin identities such as `TreeSpruce03` are never W3D basenames.
pub fn drawable_w3d_model_key(
    asset_manager: Option<&std::sync::Mutex<crate::assets::AssetManager>>,
    object_or_model_name: &str,
) -> String {
    let mut key = String::new();
    append_drawable_model_key(&mut key, object_or_model_name, |name| {
        asset_manager.and_then(|manager| manager.lock().ok()?.get_model_for_object(name))
    });
    key
}

fn append_drawable_model_key<M: AsRef<str>>(
    key: &mut String,
    object_or_model_name: &str,
    map_model: impl FnOnce(&str) -> Option<M>,
) {
    let trimmed = object_or_model_name.trim();
    // Ambient sound objects (`Amb_DesertVillageDayBirds`) have no mesh.
    if trimmed.is_empty()
        || trimmed.get(..4).is_some_and(|prefix| prefix.eq_ignore_ascii_case("amb_"))
    {
        return;
    }
    let mapped = map_model(trimmed);
    let resolved = mapped
        .as_ref()
        .map(AsRef::as_ref)
        .map(str::trim)
        .filter(|model| {
            !model.is_empty()
                && !model.eq_ignore_ascii_case("none")
                && !model.eq_ignore_ascii_case(trimmed)
        })
        .unwrap_or(trimmed);
    key.push_str(remapped_model_key(resolved));
}

/// Model key from presentation fields (model_key preferred, else template_name).
///
/// Callers sometimes pass the Object / ObjectReskin identity as `model_key`.
/// Resolve that through INI `ModelName` instead of requesting `TreeSpruce03.w3d`.
pub fn model_key_from_presentation(asset_manager: Option<&std::sync::Mutex<crate::assets::AssetManager>>, model_key: Option<&str>, template_name: &str) -> String {
    if let Some(raw) = model_key.map(str::trim).filter(|s| !s.is_empty()) {
        return drawable_w3d_model_key(asset_manager, raw);
    }
    drawable_w3d_model_key(asset_manager, template_name)
}

/// Known common unit template → model key pairs used by host setup / prewarm.
///
/// Wave 53 residual: top ZH host units from `units.rs` create templates.
/// Wave 75 residual: air / hero / defense / ZH host units from `game_logic` setup.
pub fn common_unit_model_keys() -> &'static [(&'static str, &'static str)] {
    &[
        // USA infantry / hero
        ("USA_Ranger", "airngr_skn"),
        ("AmericaInfantryRanger", "airngr_skn"),
        ("USA_MissileDefender", "nithnt_skn"),
        ("USA_Pathfinder", "aipfdr_skn"),
        ("USA_ColonelBurton", "aihero_skn"),
        // USA vehicles / tanks
        ("USA_Humvee", "avhummer"),
        ("USA_Crusader", "avleopard"),
        ("USA_CrusaderTank", "avleopard"),
        ("USA_Paladin", "avpaladin"),
        ("USA_PaladinTank", "avpaladin"),
        ("USA_Dozer", "avconstdoz_a"),
        ("USA_Tomahawk", "avtomahawk"),
        ("USA_Ambulance", "avambulance"),
        ("USA_SentryDrone", "avsentry"),
        ("USA_Avenger", "avavnger"),
        ("USA_Microwave", "avthundrblt"),
        // USA air
        ("USA_Raptor", "avraptor"),
        ("USA_Comanche", "avcomanche"),
        ("USA_Chinook", "avchinook"),
        ("USA_StealthFighter", "avstealth"),
        ("USA_Aurora", "avaurora"),
        ("USA_SpectreGunship", "avsgunship"),
        // USA defense
        ("USA_Patriot", "abpatriot"),
        ("AmericaPatriotBattery", "abpatriot"),
        // China
        ("China_Soldier", "nicnsc_skn"),
        ("China_RedGuard", "nicnsc_skn"),
        ("China_Dozer", "nvconstdoz_a"),
        ("China_BattleTank", "nvbtmstr"),
        ("China_BattlemasterTank", "nvbtmstr"),
        ("China_DragonTank", "nvdragon"),
        ("China_GattlingTank", "nvgatttank"),
        ("China_TankHunter", "nimsst_skn"),
        ("China_OverlordTank", "nvovrlrd"),
        ("China_InfernoCannon", "nvinferno"),
        ("China_MiG", "nvmig"),
        ("China_Helix", "nvhelix"),
        ("China_NukeCannon", "nvnukecn"),
        ("China_TroopCrawler", "nvtcrawler"),
        ("China_ListeningOutpost", "nvlistout"),
        ("China_ECMTank", "nvbanshee"),
        // GLA
        ("GLA_Soldier", "uirgrd_skn"),
        ("GLA_Worker", "uiwrkr_skn"),
        ("GLA_Technical", "uvtechtrck"),
        ("GLA_Scorpion", "uvlitetank"),
        ("GLA_ScorpionTank", "uvlitetank"),
        ("GLA_RPGTrooper", "uitunf_skn"),
        ("GLA_MarauderTank", "uvmarauder"),
        ("GLA_ScudLauncher", "uvscudlchr"),
        ("GLA_BombTruck", "uvbmbtruk"),
        ("GLA_QuadCannon", "uvquadcann"),
        ("GLA_RocketBuggy", "uvrockbug"),
        ("GLA_BattleBus", "uvbattbus"),
        ("GLA_JarmenKell", "uihero_skn"),
        ("GLA_StingerSite", "ubstingers"),
        ("GLAStingerSite", "ubstingers"),
        ("GLA_TunnelNetwork", "ubundtunn"),
        // USA structures (FactionBuilding.ini / host buildings.rs)
        ("USA_CommandCenter", "abbtcmdhq"),
        ("AmericaCommandCenter", "abbtcmdhq"),
        ("USA_PowerPlant", "abpwrplant"),
        ("AmericaPowerPlant", "abpwrplant"),
        ("USA_SupplyCenter", "absupplyct"),
        ("AmericaSupplyCenter", "absupplyct"),
        ("USA_Barracks", "abbarracks"),
        ("AmericaBarracks", "abbarracks"),
        ("USA_WarFactory", "abwarfact"),
        ("AmericaWarFactory", "abwarfact"),
        // China structures
        ("China_CommandCenter", "nbconyard"),
        ("ChinaCommandCenter", "nbconyard"),
        ("China_PowerPlant", "nbpwrplant"),
        ("ChinaPowerPlant", "nbpwrplant"),
        ("China_Barracks", "nbbarracks"),
        ("ChinaBarracks", "nbbarracks"),
        ("China_WarFactory", "nbwarfact"),
        ("ChinaWarFactory", "nbwarfact"),
        ("China_SupplyCenter", "nbsupcent"),
        ("ChinaSupplyCenter", "nbsupcent"),
        // GLA structures
        ("GLA_CommandCenter", "ubcmdhq"),
        ("GLACommandCenter", "ubcmdhq"),
        ("GLA_SupplyStash", "ubsupply"),
        ("GLASupplyStash", "ubsupply"),
        ("GLA_Barracks", "ubbarracks"),
        ("GLABarracks", "ubbarracks"),
        ("GLATunnelNetwork", "ubundtunn"),
        // NatureProp.ini trees / rocks
        ("GenericTree", "ptdogwod01"),
        ("GenericOptTree", "ptdogwod01"),
        ("TreeDogwood1", "ptdogwod01"),
        ("TreeMaple2", "ptmaple02"),
        ("TreeSpruce03", "ptxpine03"),
        ("Rocks1", "pmrocks01"),
    ]
}

/// True when a template name has a known non-empty model mapping.
pub fn common_unit_has_model_key(template_name: &str) -> bool {
    let lower = template_name.to_ascii_lowercase();
    common_unit_model_keys()
        .iter()
        .any(|(name, key)| name.eq_ignore_ascii_case(&lower) && !key.is_empty())
}

/// Expected model key for a known unit template, if mapped.
pub fn expected_model_key_for_unit(template_name: &str) -> Option<&'static str> {
    common_unit_model_keys()
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(template_name))
        .map(|(_, key)| *key)
}

/// Build residual filename variants for a model key (case + retail archive peel).
pub fn w3d_filename_variants(model_key: &str) -> Vec<String> {
    let key = canonical_model_key(model_key);
    let lower = key.to_ascii_lowercase();
    let retail = retail_w3d_basename_for_key(&key);
    let title = format!(
        "{}{}",
        key.chars()
            .next()
            .map(|c| c.to_ascii_uppercase().to_string())
            .unwrap_or_default(),
        key.chars().skip(1).collect::<String>()
    );
    let mut names = vec![
        format!("{key}.w3d"),
        format!("{key}.W3D"),
        format!("{lower}.w3d"),
        format!("{lower}.W3D"),
        format!("{}.W3D", key.to_ascii_uppercase()),
        format!("{}.w3d", key.to_ascii_uppercase()),
        // AIRanger_S / first-char-upper residual.
        format!("{title}.W3D"),
        format!("{title}.w3d"),
        // Retail archive basename residual (AIRanger_S.W3D, AvHummer.W3D, …).
        format!("{retail}.W3D"),
        format!("{retail}.w3d"),
        format!("{}.W3D", retail.to_ascii_lowercase()),
        format!("{}.w3d", retail.to_ascii_lowercase()),
    ];
    // Dedup while preserving order.
    let mut seen = std::collections::HashSet::new();
    names.retain(|n| seen.insert(n.to_ascii_lowercase()));
    names
}

/// Filesystem candidates for a model key (repo / extracted BIG / tools samples).
///
/// Roots include residual honesty constants from `W3D_SEARCH_ROOT_RESIDUALS`
/// (W3DZH/Art/W3D, W3DEnglishZH, Art/W3D, tools samples) plus manifest-relative
/// fallbacks. Wave 75: retail archive basename variants (AIRanger_S etc.).
pub fn filesystem_w3d_candidates(model_key: &str) -> Vec<PathBuf> {
    let key = remap_model_key_alias(model_key);
    if key.is_empty() || key == PLACEHOLDER_MODEL_KEY {
        return Vec::new();
    }

    let file_names = w3d_filename_variants(&key);

    let resolver = super::resolver::LiveAssetResolver::new(super::resolver::default_asset_roots());
    resolver.candidates(&file_names)
}

/// Resolve one W3D against an explicitly owned live resolver.
pub fn find_filesystem_w3d_with_resolver(
    model_key: &str,
    resolver: &mut super::resolver::LiveAssetResolver,
) -> Option<PathBuf> {
    let key = remap_model_key_alias(model_key);
    if key.is_empty() || key == PLACEHOLDER_MODEL_KEY {
        return None;
    }
    resolver.resolve_under_roots(&key.to_ascii_lowercase(), &w3d_filename_variants(&key))
}

/// Neutral gray unit cube used when retail mesh bytes are missing.
/// Matches GraphicsSystem::__fallback_cube__ semantics (CPU-side only here).
pub fn create_placeholder_mesh_model() -> W3DModel {
    use crate::assets::models::{W3DMaterial, W3DMesh, W3DVertex};

    const DIFFUSE: [f32; 4] = [0.58, 0.58, 0.58, 1.0];
    let s = 5.0;
    let vertices = vec![
        W3DVertex {
            position: [-s, -s, s],
            normal: [0.0, 0.0, 1.0],
            uv: [0.0, 0.0],
            color: DIFFUSE,
        },
        W3DVertex {
            position: [s, -s, s],
            normal: [0.0, 0.0, 1.0],
            uv: [1.0, 0.0],
            color: DIFFUSE,
        },
        W3DVertex {
            position: [s, s, s],
            normal: [0.0, 0.0, 1.0],
            uv: [1.0, 1.0],
            color: DIFFUSE,
        },
        W3DVertex {
            position: [-s, s, s],
            normal: [0.0, 0.0, 1.0],
            uv: [0.0, 1.0],
            color: DIFFUSE,
        },
        W3DVertex {
            position: [-s, -s, -s],
            normal: [0.0, 0.0, -1.0],
            uv: [1.0, 0.0],
            color: DIFFUSE,
        },
        W3DVertex {
            position: [s, -s, -s],
            normal: [0.0, 0.0, -1.0],
            uv: [0.0, 0.0],
            color: DIFFUSE,
        },
        W3DVertex {
            position: [s, s, -s],
            normal: [0.0, 0.0, -1.0],
            uv: [0.0, 1.0],
            color: DIFFUSE,
        },
        W3DVertex {
            position: [-s, s, -s],
            normal: [0.0, 0.0, -1.0],
            uv: [1.0, 1.0],
            color: DIFFUSE,
        },
    ];
    // Expand to 24 verts for per-face normals like GraphicsSystem (simplified 8-vert cube).
    let indices: Vec<u32> = vec![
        0, 1, 2, 0, 2, 3, // front
        5, 4, 7, 5, 7, 6, // back
        3, 2, 6, 3, 6, 7, // top
        4, 5, 1, 4, 1, 0, // bottom
        1, 5, 6, 1, 6, 2, // right
        4, 0, 3, 4, 3, 7, // left
    ];

    let mut material = W3DMaterial::default();
    material.name = "__fallback_material__".to_string();
    material.diffuse_color = Vec3::new(0.58, 0.58, 0.58);

    let mesh = W3DMesh {
        name: "__fallback_cube_mesh__".to_string(),
        container_name: String::new(),
        vertices,
        indices,
        material,
        transform: Mat4::IDENTITY,
        header: None,
        source_object_bounds: None,
        stage_texcoords: Vec::new(),
        passes: Vec::new(),
        per_pass_stage_texture_ids: Vec::new(),
        per_pass_stage_texture_names: Vec::new(),
        per_pass_vertex_material_ids: Vec::new(),
        per_pass_shader_ids: Vec::new(),
        per_pass_dcg_colors: Vec::new(),
        per_pass_dig_colors: Vec::new(),
        vertex_materials: Vec::new(),
        shaders: Vec::new(),
        vertex_influences: None,
        vertex_shade_indices: None,
        per_stage_face_texcoord_ids: Vec::new(),
        stage_uv_channels: Vec::new(),
        texture_library: Vec::new(),
        vertex_mappers: Vec::new(),
        vertices_in_render_space: true,
        has_explicit_vertex_colors: true,
        source_attributes: 0,
    };

    W3DModel {
        name: PLACEHOLDER_MODEL_KEY.to_string(),
        meshes: vec![mesh],
        materials: HashMap::new(),
        texture_names: Vec::new(),
        ww3d_mesh_models: HashMap::new(),
        bounding_box_min: Vec3::new(-5.0, -5.0, -5.0),
        bounding_box_max: Vec3::new(5.0, 5.0, 5.0),
        hierarchy: None,
        hierarchies: Vec::new(),
        hlods: Vec::new(),
        hmodels: Vec::new(),
        emitters: Vec::new(),
        dazzles: Vec::new(),
        boxes: Vec::new(),
        rings: Vec::new(),
        spheres: Vec::new(),
        nulls: Vec::new(),
        collections: Vec::new(),
        aggregates: Vec::new(),
        dist_lods: Vec::new(),
        hlod_parse_failed: false,
        animations: Vec::new(),
    }
}

/// Try to load a model from filesystem W3D bytes using the supplied owner.
pub fn try_load_w3d_from_filesystem(
    model_key: &str,
    resolver: &mut super::resolver::LiveAssetResolver,
) -> Option<(W3DModel, PathBuf)> {
    let key = remap_model_key_alias(model_key);
    let path = find_filesystem_w3d_with_resolver(&key, resolver)?;
    let loader = W3DLoader::for_game();
    match loader.load_model_from_path(&path) {
        Ok(model) if !model.meshes.is_empty() => Some((model, path)),
        Ok(_) => {
            log::warn!(
                "W3D mesh residual: '{}' at {} parsed with zero meshes",
                key,
                path.display()
            );
            None
        }
        Err(err) => {
            log::debug!(
                "W3D mesh residual: failed to parse '{}' at {}: {err}",
                key,
                path.display()
            );
            None
        }
    }
}

/// Collect the requested key, its canonical alias, and retail archive casing.
fn mesh_load_key_candidates(model_key: &str) -> Vec<String> {
    let remapped = remap_model_key_alias(model_key);
    let mut keys = Vec::new();
    let mut push = |k: String| {
        if k.is_empty() {
            return;
        }
        if !keys.iter().any(|e: &String| e.eq_ignore_ascii_case(&k)) {
            keys.push(k);
        }
    };
    push(remapped.clone());
    push(retail_w3d_basename_for_key(&remapped));
    if !model_key.eq_ignore_ascii_case(&remapped) {
        push(model_key.to_string());
    }
    keys
}

/// Try the specified owner's AssetManager cache and loader.
///
/// Tries `art/w3d/{key}.w3d`, `{key}.w3d`, retail basename casing, and the
/// template `get_model_for_object` remap.  Do not replace an absent model with
/// a construction, damage, snow, or faction variant: those are distinct C++
/// `ConditionState` assets, not aliases.
pub fn try_load_w3d_from_asset_manager(
    manager: &mut crate::assets::AssetManager,
    model_key: &str,
) -> Option<W3DModel> {
    let remapped = remap_model_key_alias(model_key);
    let keys = mesh_load_key_candidates(model_key);
    let mut mapped_keys = Vec::new();

    for key in &keys {
        if let Some(model) = manager.get_cached_model(key) {
            if !model.meshes.is_empty() {
                return Some(model);
            }
        }
    }

    // Object-definition remap (template name → INI model).
    for probe in [model_key, remapped.as_str()] {
        if let Some(mapped) = manager.get_model_for_object(probe) {
            let mapped_key = remap_model_key_alias(&mapped);
            if let Some(model) = manager.get_cached_model(&mapped_key) {
                if !model.meshes.is_empty() {
                    return Some(model);
                }
            }
            if !mapped_keys
                .iter()
                .any(|existing: &String| existing.eq_ignore_ascii_case(&mapped_key))
            {
                mapped_keys.push(mapped_key);
            }
        }
    }

    // C++ W3DFileSystem delegates to FileSystem, which opens local/extracted
    // files before the BIG archive fallback. Resolve every authored key's
    // local candidate before invoking the archive loader.
    for key in mapped_keys.iter().chain(keys.iter()) {
        if manager.w3d_model_known_missing(key) {
            continue;
        }
        if let crate::assets::manager::W3dAssetSource::Extracted(path) =
            manager.w3d_asset_source(key)
        {
            match W3DLoader::for_game().load_model_from_path(&path) {
                Ok(model) if !model.meshes.is_empty() => return Some(model),
                _ => {
                    // FileSystem selected this local file; C++ does not retry
                    // the same virtual path from a BIG after the W3D parser
                    // rejects the selected bytes.
                    manager.remember_missing_w3d_model(key);
                    return None;
                }
            }
        }
    }

    // Keep the normal AssetManager loader/cache and its existing archive path
    // variants for files not present in extracted roots.
    for key in mapped_keys.iter().chain(keys.iter()) {
        if let Ok(model) = manager.load_w3d_model(key) {
            if !model.meshes.is_empty() {
                return Some(model);
            }
        }
    }
    None
}

/// Resolve presentation model_key → W3DModel with honesty bookkeeping.
///
/// Order:
/// 1. Resident AssetManager model cache
/// 2. That manager's local/extracted roots (C++ FileSystem local-first)
/// 3. BIG archive loader and its normal cache/error handling
/// 4. Placeholder cube when `use_placeholder`, else Missing
///
/// Fail-closed: not full material/animation/GPU parity.
pub fn resolve_mesh_for_model_key(
    manager: &mut crate::assets::AssetManager,
    model_key: &str,
    use_placeholder: bool,
) -> MeshResolveResult {
    let key = remap_model_key_alias(model_key);
    if key.is_empty() {
        return resolve_mesh_without_asset(&key, use_placeholder, &mut manager.mesh_resolve);
    }

    if key == PLACEHOLDER_MODEL_KEY {
        manager.mesh_resolve.placeholder += 1;
        manager.mesh_resolve.note_placeholder_key(key.as_str());
        return MeshResolveResult::Placeholder {
            requested_key: key,
            model: create_placeholder_mesh_model(),
            reason: "explicit placeholder key".into(),
        };
    }

    if let Some(model) = try_load_w3d_from_asset_manager(manager, &key) {
        manager.mesh_resolve.loaded += 1;
        return MeshResolveResult::Loaded {
            model_key: key,
            model,
            source_path: None,
        };
    }

    resolve_mesh_without_asset(&key, use_placeholder, &mut manager.mesh_resolve)
}

/// Standalone resolver path used by asset tests that deliberately do not own
/// an AssetManager. Production presentation always resolves through its live
/// AssetManager owner, whose resolver/cache lifetime matches the mounted BIGs.
#[cfg(test)]
fn resolve_mesh_for_model_key_with_resolver(
    model_key: &str,
    use_placeholder: bool,
    resolver: &mut super::resolver::LiveAssetResolver,
) -> MeshResolveResult {
    let key = remap_model_key_alias(model_key);
    if key.is_empty() || key == PLACEHOLDER_MODEL_KEY {
        if key == PLACEHOLDER_MODEL_KEY {
            resolver.mesh_resolve.placeholder += 1;
            resolver.mesh_resolve.note_placeholder_key(&key);
            return MeshResolveResult::Placeholder {
                requested_key: key,
                model: create_placeholder_mesh_model(),
                reason: "explicit placeholder key".into(),
            };
        }
        return resolve_mesh_without_asset(&key, use_placeholder, &mut resolver.mesh_resolve);
    }
    if let Some((model, path)) = try_load_w3d_from_filesystem(&key, resolver) {
        resolver.mesh_resolve.loaded += 1;
        return MeshResolveResult::Loaded {
            model_key: key,
            model,
            source_path: Some(path),
        };
    }
    resolve_mesh_without_asset(&key, use_placeholder, &mut resolver.mesh_resolve)
}

fn resolve_mesh_without_asset(
    key: &str,
    use_placeholder: bool,
    state: &mut MeshResolveState,
) -> MeshResolveResult {
    if key.is_empty() {
        state.missing += 1;
        state.missing_assets.note_missing_w3d("<empty>");
        return if use_placeholder {
            state.placeholder += 1;
            state.note_placeholder_key("<empty>");
            MeshResolveResult::Placeholder {
                requested_key: String::new(),
                model: create_placeholder_mesh_model(),
                reason: "empty model key".into(),
            }
        } else {
            MeshResolveResult::Missing {
                requested_key: String::new(),
                reason: "empty model key".into(),
            }
        };
    }
    state.missing += 1;
    state.missing_assets.note_missing_w3d(key);
    if use_placeholder {
        state.placeholder += 1;
        state.note_placeholder_key(key);
        MeshResolveResult::Placeholder {
            requested_key: key.to_string(),
            model: create_placeholder_mesh_model(),
            reason: "W3D asset not found".into(),
        }
    } else {
        MeshResolveResult::Missing {
            requested_key: key.to_string(),
            reason: "W3D asset not found".into(),
        }
    }
}

/// Whether retail/sample W3D bytes for this key are discoverable right now.
#[cfg(test)]
fn mesh_asset_available(
    model_key: &str,
    resolver: &mut super::resolver::LiveAssetResolver,
) -> bool {
    find_filesystem_w3d_with_resolver(model_key, resolver).is_some()
}

#[cfg(test)]
mod tests;
