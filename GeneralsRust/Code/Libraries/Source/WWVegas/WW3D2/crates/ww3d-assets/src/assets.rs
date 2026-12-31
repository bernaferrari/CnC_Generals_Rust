use crate::prototypes::{AnimationPrototype, HierarchyPrototype};
use crate::sound::SoundRenderObject;
use crate::{W3DError, W3DResult, loaders};
use glam::Mat4;
use std::any::Any;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use ww3d_core::RenderObjClassId;

fn prototype_key(name: &str) -> String {
    name.to_ascii_lowercase()
}

/// Main asset manager for loading and managing W3D assets
pub struct AssetManager {
    pub prototypes: HashMap<String, Box<dyn Prototype>>,
    sound_objects: HashMap<String, SoundRenderObject>,
}

impl Default for AssetManager {
    fn default() -> Self {
        Self::new()
    }
}

impl AssetManager {
    pub fn new() -> Self {
        Self {
            prototypes: HashMap::new(),
            sound_objects: HashMap::new(),
        }
    }

    /// Load W3D file (alias for load_3d_assets)
    pub fn load_w3d<P: AsRef<Path>>(&mut self, filename: P) -> W3DResult<()> {
        self.load_3d_assets(filename)
    }

    /// Load 3D assets from a W3D file
    pub fn load_3d_assets<P: AsRef<Path>>(&mut self, filename: P) -> W3DResult<()> {
        let filename = filename.as_ref();

        // Determine file type by extension
        if let Some(ext) = filename.extension().and_then(|ext| ext.to_str()) {
            let ext = ext.to_ascii_lowercase();
            match ext.as_str() {
                "w3d" => {
                    self.load_w3d_file(filename)?;
                }
                _ => {
                    return Err(W3DError::InvalidParameter(
                        "Unsupported file format".to_string(),
                    ));
                }
            }
        } else {
            return Err(W3DError::InvalidParameter(
                "File has no extension".to_string(),
            ));
        }

        Ok(())
    }

    /// Load a W3D file using the chunk-based parser
    fn load_w3d_file<P: AsRef<Path>>(&mut self, filename: P) -> W3DResult<()> {
        let filename = filename.as_ref();
        let mut file = std::fs::File::open(filename)?;
        let asset_name = filename.file_stem().and_then(|stem| stem.to_str());
        loaders::parse_w3d_file_with_asset_name(&mut file, self, asset_name)?;

        Ok(())
    }

    /// Create a render object from a loaded asset
    pub fn create_render_obj(&self, name: &str) -> Option<Box<dyn RenderObj>> {
        self.create_instance(name)
    }

    /// Get a prototype by name
    pub fn get_prototype(&self, name: &str) -> Option<&dyn Prototype> {
        self.prototypes
            .get(&prototype_key(name))
            .map(|b| b.as_ref())
    }

    /// Downcast a stored prototype to its concrete type.
    pub fn get_prototype_as<T: 'static>(&self, name: &str) -> Option<&T> {
        self.get_prototype(name)?.as_any().downcast_ref()
    }

    /// Retrieve a hierarchy prototype by name.
    pub fn get_hierarchy_prototype(&self, name: &str) -> Option<&HierarchyPrototype> {
        self.get_prototype_as::<HierarchyPrototype>(name)
    }

    /// Find the best matching animation prototype for a hierarchy, optionally
    /// preferring names that align with a given mesh.
    pub fn find_animation_for_hierarchy(
        &self,
        hierarchy: &str,
        mesh_hint: Option<&str>,
    ) -> Option<&AnimationPrototype> {
        let hint = mesh_hint.and_then(MeshHint::new);
        // Rank in one pass. The name breaks ties independently of HashMap order.
        let ((score, ..), clip, info) = self
            .prototypes
            .values()
            .filter_map(|proto| proto.as_any().downcast_ref::<AnimationPrototype>())
            .filter(|clip| clip.hierarchy_name.eq_ignore_ascii_case(hierarchy))
            .map(|clip| {
                let info = AnimationNameInfo::new(&clip.name);
                let base = Self::animation_base_score(&info, clip);
                let bonus = hint
                    .as_ref()
                    .map_or(0, |hint| Self::animation_hint_bonus(&info, hint, hierarchy));
                let rank = (
                    base + bonus,
                    base,
                    clip.num_frames,
                    clip.frame_rate,
                    &clip.name,
                );
                (rank, clip, info)
            })
            .max_by_key(|(rank, ..)| *rank)?;

        if let Some(hint) = hint.filter(MeshHint::has_tags)
            && (score < hint.threshold()
                || !hint
                    .base_tokens
                    .iter()
                    .any(|token| info.token_set.contains(token)))
        {
            return None;
        }
        Some(clip)
    }

    /// Check if an asset is loaded
    pub fn is_asset_loaded(&self, name: &str) -> bool {
        self.prototypes.contains_key(&prototype_key(name))
    }

    /// Add a prototype to the asset manager
    pub fn add_prototype(&mut self, name: String, prototype: Box<dyn Prototype>) {
        self.prototypes.insert(prototype_key(&name), prototype);
    }

    /// Get an iterator over asset names
    pub fn asset_names(&self) -> impl Iterator<Item = &String> {
        self.prototypes.keys()
    }

    /// Iterate over all prototypes.
    pub fn prototypes(&self) -> impl Iterator<Item = (&String, &Box<dyn Prototype>)> {
        self.prototypes.iter()
    }

    /// Retrieve the legacy render object class ID associated with an asset.
    pub fn class_id_for_asset(&self, name: &str) -> Option<RenderObjClassId> {
        self.get_prototype(name)?.class_id()
    }

    /// Create an instance of an asset by name
    pub fn create_instance(&self, name: &str) -> Option<Box<dyn RenderObj>> {
        self.get_prototype(name)?.create_instance(self)
    }

    /// Iterate over all sound objects.
    pub fn sound_objects(&self) -> impl Iterator<Item = &SoundRenderObject> {
        self.sound_objects.values()
    }

    fn canonical_name(name: &str) -> String {
        let mut normalized = name
            .trim()
            .trim_matches(|c: char| c == '"' || c == '\'')
            .to_ascii_lowercase();
        if let Some(idx) = normalized.rfind('.') {
            let suffix = &normalized[idx..];
            if matches!(suffix, ".w3d" | ".w3x" | ".skl") {
                normalized.truncate(idx);
            }
        }
        normalized = normalized.replace(['-', '@', ':', '+'], "_");
        normalized = normalized.replace('\\', "/");
        normalized
            .trim_matches(|c: char| c == '_' || c == ' ' || c == '/')
            .to_string()
    }

    fn animation_base_score(info: &AnimationNameInfo, anim: &AnimationPrototype) -> i64 {
        let mut score = 0i64;

        if info.has_default {
            score += 26_000;
        }
        if info.has_idle {
            score += 30_000;
            if info.token_set.contains("ida") {
                score += 1_200;
            } else if info.token_set.contains("idb") {
                score += 600;
            } else if info.token_set.contains("idc") {
                score += 300;
            }
        }
        if info.has_walk {
            score += 18_000;
        }
        if info.has_run {
            score += 19_000;
        }
        if info.has_move {
            score += 14_000;
        }
        if info.has_stand {
            score += 17_000;
        }
        if info.is_damage {
            score += 5_000;
        }
        if info.is_death {
            score -= 40_000;
        }
        if info.has_loop {
            score += 1_200;
        }
        if info.has_fidget {
            score += 6_000;
        }
        if info.has_transition {
            score += 2_400;
        }

        score += (anim.num_frames as i64).min(800);
        score += (anim.frame_rate as i64).min(240);
        score
    }

    fn animation_hint_bonus(info: &AnimationNameInfo, hint: &MeshHint, hierarchy: &str) -> i64 {
        let mut score = 0i64;

        let hierarchy_canonical = AssetManager::canonical_name(hierarchy);
        let hierarchy_upper = hierarchy_canonical.to_ascii_uppercase();
        let hierarchy_base_upper = hierarchy_base(&hierarchy_upper);
        let hierarchy_base_lower = hierarchy_base_upper.to_ascii_lowercase();
        let hierarchy_tokens = split_tokens(&hierarchy_canonical);
        let hierarchy_token_set: HashSet<String> = hierarchy_tokens.iter().cloned().collect();

        if !hierarchy_canonical.is_empty() {
            if info.base_key.eq_ignore_ascii_case(&hierarchy_canonical) {
                score += 2_600_000;
            } else if info.base_key.eq_ignore_ascii_case(&hierarchy_base_lower) {
                score += 2_200_000;
            } else if hierarchy_base_lower.starts_with(&info.base_key)
                || info.base_key.starts_with(&hierarchy_base_lower)
            {
                score += 1_000_000;
            }
        }

        let shared_with_hierarchy = info.token_set.intersection(&hierarchy_token_set).count();
        if shared_with_hierarchy > 0 {
            score += shared_with_hierarchy as i64 * 160_000;
        }

        if info.canonical == hint.full_key {
            score += 3_000_000;
        }
        if !hint.base_key.is_empty() && info.canonical == hint.base_key {
            score += 2_400_000;
        }
        if !hint.base_key.is_empty() && !info.base_key.is_empty() {
            if info.base_key == hint.base_key {
                score += 2_200_000;
            } else if info.base_key.starts_with(&hint.base_key)
                || hint.base_key.starts_with(&info.base_key)
            {
                score += 900_000;
            }
        }

        if !hint.base_tokens.is_empty() {
            let prefix_matches = longest_common_token_prefix(&hint.base_tokens, &info.base_tokens);
            if prefix_matches > 0 {
                score += prefix_matches as i64 * 150_000;
            }
        }

        let shared_tokens = info.token_set.intersection(&hint.token_set).count();
        if shared_tokens > 0 {
            score += shared_tokens as i64 * 120_000;
        }

        let matched_tags = info.token_set.intersection(&hint.tag_tokens).count();
        if matched_tags > 0 {
            score += matched_tags as i64 * 240_000;
        } else if hint.has_tags() {
            score -= 60_000;
        }

        if (info.token_set.contains("damage") || info.token_set.contains("damaged"))
            && !hint.tag_tokens.contains("damage")
            && !hint.tag_tokens.contains("damaged")
        {
            score -= 20_000;
        }
        if info.is_death && !hint.tag_tokens.contains("death") && !hint.tag_tokens.contains("die") {
            score -= 80_000;
        }

        let prefix_len = longest_common_prefix(&hint.full_key, &info.canonical);
        if prefix_len > 0 {
            score += prefix_len as i64 * 3_000;
        }

        score
    }
}

#[derive(Debug, Clone)]
struct AnimationNameInfo {
    canonical: String,
    token_set: HashSet<String>,
    base_tokens: Vec<String>,
    base_key: String,
    has_loop: bool,
    has_transition: bool,
    has_fidget: bool,
    has_default: bool,
    has_idle: bool,
    has_walk: bool,
    has_run: bool,
    has_move: bool,
    has_stand: bool,
    is_damage: bool,
    is_death: bool,
}

impl AnimationNameInfo {
    fn new(name: &str) -> Self {
        let canonical = AssetManager::canonical_name(name);
        let tokens = split_tokens(&canonical);
        let token_set: HashSet<String> = tokens.iter().cloned().collect();
        let base_tokens = extract_base_tokens(&tokens);
        let base_key = if base_tokens.is_empty() {
            canonical.clone()
        } else {
            base_tokens.join("_")
        };
        let has_idle = tokens.iter().any(|token| is_idle_token(token));
        let has_walk = tokens.iter().any(|token| is_walk_token(token));
        let has_run = tokens.iter().any(|token| is_run_token(token));
        let has_move = tokens.iter().any(|token| is_move_token(token));
        let has_stand = tokens.iter().any(|token| is_stand_token(token));
        let has_loop = tokens.iter().any(|token| is_loop_token(token));
        let has_transition = tokens.iter().any(|token| is_transition_token(token));
        let has_fidget = tokens.iter().any(|token| is_fidget_token(token));
        let is_damage = tokens.iter().any(|token| is_damage_token(token));
        let is_death = tokens.iter().any(|token| is_death_token(token));

        Self {
            has_default: token_set.contains("default"),
            has_idle,
            has_walk,
            has_run,
            has_move,
            has_stand,
            has_loop,
            has_transition,
            has_fidget,
            is_damage,
            is_death,
            canonical,
            token_set,
            base_tokens,
            base_key,
        }
    }
}

#[derive(Debug, Clone)]
struct MeshHint {
    full_key: String,
    base_key: String,
    base_tokens: Vec<String>,
    token_set: HashSet<String>,
    tag_tokens: HashSet<String>,
}

fn hierarchy_base(value: &str) -> String {
    let mut upper = value.to_ascii_uppercase();
    const SUFFIXES: &[&str] = &[
        "_SKIN", "_SKN", "_SKL", "_SKA", "_SKA2", "_SKL2", "_SKEL", "_SKELTON", "_HIER", "_ANIM",
    ];
    for suffix in SUFFIXES {
        if upper.ends_with(suffix) {
            let new_len = upper.len() - suffix.len();
            upper.truncate(new_len);
        }
    }
    upper
}

impl MeshHint {
    fn new(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }

        let full_key = AssetManager::canonical_name(trimmed);
        if full_key.is_empty() {
            return None;
        }

        let mut parts = trimmed.split('@');
        let base_part = parts.next().unwrap_or_default();
        let base_tokens = split_tokens(base_part);
        let base_key = if base_tokens.is_empty() {
            full_key.clone()
        } else {
            base_tokens.join("_")
        };

        let mut tag_tokens: HashSet<String> = HashSet::new();
        for tag in parts {
            for token in split_tokens(tag) {
                tag_tokens.insert(token);
            }
        }

        let mut token_set: HashSet<String> = base_tokens.iter().cloned().collect();
        token_set.extend(tag_tokens.iter().cloned());

        Some(Self {
            full_key,
            base_key,
            base_tokens,
            token_set,
            tag_tokens,
        })
    }

    fn has_tags(&self) -> bool {
        !self.tag_tokens.is_empty()
    }

    fn threshold(&self) -> i64 {
        let mut threshold = 40_000;
        if !self.base_tokens.is_empty() {
            threshold += 20_000;
        }
        if self.has_tags() {
            threshold += (self.tag_tokens.len() as i64) * 120_000;
            threshold = threshold.max(160_000);
        }
        threshold
    }
}

fn split_tokens(value: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();

    for ch in value.chars() {
        let lower = ch.to_ascii_lowercase();
        if is_token_separator(lower) {
            if !current.is_empty() {
                push_token(&mut tokens, &current);
                current.clear();
            }
        } else {
            current.push(lower);
        }
    }

    if !current.is_empty() {
        push_token(&mut tokens, &current);
    }

    tokens
}

fn is_token_separator(ch: char) -> bool {
    matches!(
        ch,
        '\\' | '/'
            | '.'
            | '-'
            | '_'
            | ' '
            | '+'
            | ':'
            | ';'
            | ','
            | '@'
            | '['
            | ']'
            | '('
            | ')'
            | '{'
            | '}'
            | '\t'
            | '\r'
            | '\n'
    )
}

fn push_token(tokens: &mut Vec<String>, token: &str) {
    const IGNORED: &[&str] = &[
        "",
        "skl",
        "skn",
        "ska",
        "hka",
        "w3d",
        "w3x",
        "lod",
        "skin",
        "skel",
        "skeleton",
        "hierarchy",
        "hier",
        "model",
        "mesh",
        "geo",
        "geom",
    ];

    if IGNORED.contains(&token) {
        return;
    }

    tokens.push(token.to_string());
}

fn extract_base_tokens(tokens: &[String]) -> Vec<String> {
    let mut base = Vec::new();
    for token in tokens {
        if is_state_token(token) {
            break;
        }
        base.push(token.clone());
    }

    if base.is_empty() {
        tokens
            .iter()
            .filter(|token| !is_state_token(token))
            .cloned()
            .collect()
    } else {
        base
    }
}

fn is_state_token(token: &str) -> bool {
    if is_idle_token(token)
        || is_walk_token(token)
        || is_run_token(token)
        || is_move_token(token)
        || is_stand_token(token)
        || is_attack_token(token)
        || is_transition_token(token)
        || is_damage_token(token)
        || is_death_token(token)
        || is_loop_token(token)
        || is_fidget_token(token)
    {
        return true;
    }

    const STATE_TOKENS: &[&str] = &[
        "shoot",
        "shooting",
        "fire",
        "aim",
        "reload",
        "deploy",
        "undeploy",
        "taunt",
        "victory",
        "celebrate",
        "charge",
        "turn",
        "left",
        "right",
        "up",
        "down",
        "start",
        "stop",
        "landing",
        "takeoff",
        "land",
        "rise",
        "fall",
        "jump",
        "stunned",
        "slp",
        "swklp",
        "swkst",
    ];

    if STATE_TOKENS.contains(&token) {
        return true;
    }

    if token.chars().all(|c| c.is_ascii_digit()) {
        return true;
    }

    if token.len() > 1 {
        let (prefix, digits) = token.split_at(1);
        if ("av".contains(prefix) || prefix == "a" || prefix == "v")
            && digits.chars().all(|c| c.is_ascii_digit())
        {
            return true;
        }
    }

    false
}

fn longest_common_prefix(a: &str, b: &str) -> usize {
    a.chars()
        .zip(b.chars())
        .take_while(|(lhs, rhs)| lhs == rhs)
        .count()
}

fn longest_common_token_prefix(a: &[String], b: &[String]) -> usize {
    a.iter()
        .zip(b.iter())
        .take_while(|(lhs, rhs)| lhs == rhs)
        .count()
}

fn is_idle_token(token: &str) -> bool {
    matches!(
        token,
        "idle"
            | "idle1"
            | "idle2"
            | "idle3"
            | "idl"
            | "idl1"
            | "idl2"
            | "idl3"
            | "idle_a"
            | "idle_b"
            | "idle_c"
            | "idta"
            | "idtb"
            | "idtc"
    ) || token.starts_with("id")
}

fn is_walk_token(token: &str) -> bool {
    matches!(
        token,
        "walk"
            | "walk1"
            | "walk2"
            | "walkfast"
            | "walkf"
            | "walkp"
            | "walklp"
            | "walkst"
            | "wlk"
            | "wlk1"
            | "wlk2"
            | "wlkfast"
    ) || token.starts_with("wk")
        || token.starts_with("wl")
        || token.contains("walk")
        || token.contains("wk")
}

fn is_run_token(token: &str) -> bool {
    token.starts_with("rn") || token.contains("run") || token.starts_with("spd")
}

fn is_move_token(token: &str) -> bool {
    token.starts_with("mv")
        || token.contains("move")
        || token.starts_with("adv")
        || token.starts_with("mvf")
}

fn is_stand_token(token: &str) -> bool {
    matches!(
        token,
        "stand"
            | "standby"
            | "ready"
            | "std"
            | "sta"
            | "sst"
            | "stb"
            | "stc"
            | "stalp"
            | "stloop"
            | "stlp"
            | "stlp1"
    ) || (token.starts_with("st") && token.len() <= 5 && !token.chars().any(|c| c.is_ascii_digit()))
}

fn is_attack_token(token: &str) -> bool {
    token.starts_with("at")
        || token.starts_with("ad")
        || token.contains("attack")
        || token.contains("shot")
        || token.contains("fire")
        || token.starts_with("phg")
        || token.starts_with("pfl")
        || token.starts_with("ptd")
}

fn is_transition_token(token: &str) -> bool {
    token.starts_with("trans")
        || token.starts_with("tr")
        || token.contains("transition")
        || (token.starts_with("st") && token.chars().any(|c| c.is_ascii_digit()))
}

fn is_loop_token(token: &str) -> bool {
    token.contains("loop") || token.ends_with("lp") || token.ends_with("loop")
}

fn is_fidget_token(token: &str) -> bool {
    token.contains("fidget") || token.contains("fgt")
}

fn is_damage_token(token: &str) -> bool {
    token.contains("damage")
        || token.contains("damaged")
        || token.starts_with("hit")
        || token.contains("impact")
        || token.starts_with("dmg")
        || token.starts_with("dm")
}

fn is_death_token(token: &str) -> bool {
    token.starts_with("dt") || token.contains("death") || token == "die" || token == "dead"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_animation(name: &str, hierarchy: &str, frames: u32) -> AnimationPrototype {
        let mut anim = AnimationPrototype::new(name.to_string(), hierarchy.to_string());
        anim.num_frames = frames;
        anim.frame_rate = 30;
        anim
    }

    #[test]
    fn prefers_idle_without_hint() {
        let mut manager = AssetManager::new();
        let idle = make_animation("INFANTRY_IDLE", "INFANTRY", 32);
        let attack = make_animation("INFANTRY_ATTACK", "INFANTRY", 48);

        manager.add_prototype(idle.name.clone(), Box::new(idle));
        manager.add_prototype(attack.name.clone(), Box::new(attack));

        let selected = manager
            .find_animation_for_hierarchy("INFANTRY", None)
            .expect("expected an animation");
        assert_eq!(selected.name, "INFANTRY_IDLE");
    }

    #[test]
    fn mesh_hint_prefers_tagged_variant() {
        let mut manager = AssetManager::new();
        let idle = make_animation("INFANTRY_IDLE", "INFANTRY", 32);
        let mut damaged = make_animation("INFANTRY_DAMAGED_IDLE", "INFANTRY", 30);
        damaged.frame_rate = 24;

        manager.add_prototype(idle.name.clone(), Box::new(idle));
        manager.add_prototype(damaged.name.clone(), Box::new(damaged));

        let selected = manager
            .find_animation_for_hierarchy("Infantry", Some("Infantry@Damaged"))
            .expect("expected damaged variant to match");
        assert_eq!(selected.name, "INFANTRY_DAMAGED_IDLE");
    }

    #[test]
    fn mismatched_hint_falls_back_to_default() {
        let mut manager = AssetManager::new();
        let idle = make_animation("INFANTRY_IDLE", "INFANTRY", 32);
        manager.add_prototype(idle.name.clone(), Box::new(idle));

        let result = manager
            .find_animation_for_hierarchy("Infantry", Some("Tank_Main"))
            .expect("expected default fallback");
        assert_eq!(result.name, "INFANTRY_IDLE");
    }

    #[test]
    fn prefers_ida_tokens_for_idle() {
        let mut manager = AssetManager::new();
        let idle = make_animation("AISTNG_IDA", "AISTNG_SKL", 32);
        let stand = make_animation("AISTNG_STA", "AISTNG_SKL", 48);

        manager.add_prototype(idle.name.clone(), Box::new(idle));
        manager.add_prototype(stand.name.clone(), Box::new(stand));

        let selected = manager
            .find_animation_for_hierarchy("AISTNG_SKL", None)
            .expect("expected selection");
        assert_eq!(selected.name, "AISTNG_IDA");
    }

    #[derive(serde::Deserialize)]
    struct AnimationSample {
        hierarchy: String,
        hint: String,
        candidates: Vec<String>,
        selected: String,
    }

    #[test]
    fn animation_samples_match_snapshot() {
        let samples: Vec<AnimationSample> =
            serde_json::from_str(include_str!("../validation/animation_probe_snapshot.json"))
                .unwrap();
        assert_eq!(samples.len(), 13);
        let retail = std::env::var_os("GENERALS_W3D_SAMPLE_DIR").map(std::path::PathBuf::from);
        for sample in samples {
            let mut manager = AssetManager::new();
            if let Some(root) = &retail {
                manager
                    .load_w3d(root.join(format!("{}.W3D", sample.hierarchy)))
                    .unwrap();
                assert!(manager.get_hierarchy_prototype(&sample.hierarchy).is_some());
            }
            for clip in &sample.candidates {
                if let Some(root) = &retail {
                    manager
                        .load_w3d(root.join(format!("{clip}.W3D")))
                        .unwrap_or_else(|error| panic!("{clip}: {error}"));
                } else {
                    // The pinned catalog supplies the same names on clean checkouts.
                    let animation = make_animation(clip, &sample.hierarchy, 30);
                    manager.add_prototype(clip.clone(), Box::new(animation));
                }
                assert!(
                    manager
                        .get_prototype_as::<AnimationPrototype>(clip)
                        .is_some(),
                    "{clip}"
                );
            }
            let selected = manager
                .find_animation_for_hierarchy(&sample.hierarchy, Some(&sample.hint))
                .unwrap_or_else(|| panic!("no animation for {}", sample.hierarchy));
            assert_eq!(selected.name, sample.selected, "{}", sample.hierarchy);
        }
    }

    #[test]
    fn prototype_lookup_is_case_insensitive_like_cpp_asset_manager() {
        use crate::prototypes::MeshPrototype;

        let mut manager = AssetManager::new();
        let mesh = MeshPrototype::new("CaseMesh".to_string());
        manager.add_prototype("CaseMesh".to_string(), Box::new(mesh));

        assert!(manager.is_asset_loaded("casemesh"));
        assert!(manager.is_asset_loaded("CASEMESH"));
        assert!(manager.get_prototype("caseMESH").is_some());
        assert!(manager.create_render_obj("CASEMESH").is_some());
        assert_eq!(
            manager.class_id_for_asset("caseMESH"),
            Some(RenderObjClassId::Mesh)
        );

        let replacement = make_animation("CASEMESH", "SKL", 30);
        manager.add_prototype("CASEMESH".into(), Box::new(replacement));
        assert_eq!(manager.class_id_for_asset("casemesh"), None);
    }
}

/// Trait for asset prototypes that can create instances
pub trait Prototype: std::fmt::Debug + Send + Sync {
    fn create_instance(&self, assets: &AssetManager) -> Option<Box<dyn RenderObj>>;
    fn name(&self) -> &str;
    fn as_any(&self) -> &dyn Any;
    fn class_id(&self) -> Option<RenderObjClassId> {
        None
    }
}

/// Trait for renderable objects
pub trait RenderObj: std::fmt::Debug + Send + Sync {
    fn render(&self);
    fn get_name(&self) -> &str;
    fn set_name(&mut self, _name: &str) {}
    fn set_transform(&mut self, transform: Mat4);
    fn get_transform(&self) -> &Mat4;
    fn get_obj_space_bounding_box(&self) -> Option<(glam::Vec3, glam::Vec3)> {
        None
    }
    fn get_obj_space_bounding_sphere(&self) -> Option<(glam::Vec3, f32)> {
        None
    }
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;

    fn clone_box(&self) -> Box<dyn RenderObj>;
    fn class_id(&self) -> Option<ww3d_core::RenderObjClassId> {
        None
    }
}

impl std::fmt::Debug for AssetManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AssetManager")
            .field("prototypes", &self.prototypes.len())
            .finish()
    }
}
