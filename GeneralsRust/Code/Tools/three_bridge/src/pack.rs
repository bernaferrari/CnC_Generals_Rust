//! Offline self-contained scene pack exporter (`generals.scene_pack.v1`).
//!
//! Exports a map's `world.json`, `frames.json`, referenced W3D model JSONs, and
//! decoded PNG textures so `GeneralsThree` can replay the battle offline with
//! zero running Rust bridge process.

use crate::assets::BridgeAssets;
use crate::session::{BridgeConfig, SimSession, load_shared_retail_assets};
use crate::wire::WireFrame;
use anyhow::{Context, Result};
use log::info;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackManifest {
    pub schema: String,
    pub map_name: String,
    pub map_path: String,
    pub frame_count: usize,
    pub first_frame: u32,
    pub final_frame: u32,
    pub models: Vec<String>,
    pub textures: Vec<String>,
    pub total_bytes: u64,
}

fn sanitize_filename(name: &str) -> String {
    let base = name
        .replace('\\', "/")
        .rsplit('/')
        .next()
        .unwrap_or(name)
        .trim()
        .to_ascii_lowercase();
    base.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

// A short replay may only show an intact building, or just its construction
// scaffold (e.g. UBBarracks_A4). Derive the common W3D stem before looking
// up the damage states that the viewer may need later.
fn structure_stem(key: &str) -> &str {
    let leaf = key.trim().rsplit(['/', '\\']).next().unwrap_or_default();
    let stem = leaf.split('.').next().unwrap_or_default();
    let Some((base, suffix)) = stem.rsplit_once('_') else {
        return stem;
    };
    let suffix = suffix.to_ascii_uppercase();
    let state = suffix.strip_suffix('G').unwrap_or(&suffix);
    let state = state
        .strip_prefix(['D', 'E', 'R'])
        .or_else(|| state.strip_prefix("A4"))
        .or_else(|| state.strip_prefix("A6"))
        .unwrap_or(state);
    if matches!(state, "" | "S" | "N" | "SN" | "NS") {
        base
    } else {
        stem
    }
}

fn damage_variants(stem: &str, snow: bool, night: bool) -> impl Iterator<Item = String> + '_ {
    // Civilian night snow uses _DSN while faction buildings often use _DNS.
    // Some rubble has only a snow or plain version even on a night map.
    let suffixes: &[&str] = match (snow, night) {
        (true, true) => &["SN", "NS", "S", "N", ""],
        (true, false) => &["S", ""],
        (false, true) => &["N", ""],
        (false, false) => &[""],
    };
    ["D", "E", "R"].into_iter().flat_map(move |damage| {
        suffixes
            .iter()
            .map(move |weather| format!("{stem}_{damage}{weather}"))
    })
}

pub fn export_scene_pack(
    out_dir: &Path,
    config: &BridgeConfig,
    frame_count: u32,
) -> Result<PackManifest> {
    let count = frame_count.clamp(1, 600);
    let models_dir = out_dir.join("models");
    let textures_dir = out_dir.join("textures");
    fs::create_dir_all(&models_dir).context("create pack models dir")?;
    fs::create_dir_all(&textures_dir).context("create pack textures dir")?;

    let shared_assets = load_shared_retail_assets(config.retail_root.as_deref())?;
    let install_root = shared_assets.install_root().map(|p| p.to_path_buf());
    let mut assets = BridgeAssets::mount(install_root.as_deref())?;
    let (mut session, world, first_frame) =
        SimSession::start(shared_assets, config, &mut assets)?;

    let mut frames: Vec<WireFrame> = Vec::with_capacity(count as usize);
    frames.push((*first_frame).clone());
    for _ in 1..count {
        let next = session.tick_and_snapshot(true, &mut assets)?;
        frames.push((*next).clone());
    }
    if let Some(last) = frames.last_mut() {
        session.attach_preview_defenses(last);
    }

    // Collect every unique model key referenced across all frames and static map props.
    let mut model_keys = BTreeSet::new();
    for prop in &world.props {
        if !prop.model_key.trim().is_empty() {
            model_keys.insert(prop.model_key.trim().to_string());
        }
    }
    // AUTHBR records carry the span W3D and up to four ObjectReskin tower
    // names. They aren't game objects and so never enter the frame loop.
    for bridge in &world.bridge_segments {
        let mut fields = bridge.template_name.split('\x1f');
        if fields.next() != Some("AUTHBR") {
            continue;
        }
        let template = fields.next().unwrap_or_default();
        let snow = world.is_snow || template.to_ascii_lowercase().contains("snow");
        if let Some(span) = fields.next().filter(|s| !s.is_empty()) {
            model_keys.insert(span.to_string());
        }
        for tower in fields.skip(1).take(4).filter(|s| !s.is_empty()) {
            let key = assets.lookup_template_model(tower).unwrap_or_else(|| tower.to_string());
            let winter = format!("{key}_s");
            model_keys.insert(if snow && assets.has_model_stem(&winter) { winter } else { key });
        }
    }
    let mut structures = BTreeSet::new();
    let mut motions: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for frame in &frames {
        for projectile in &frame.projectiles {
            if !projectile.model_key.trim().is_empty() {
                model_keys.insert(projectile.model_key.trim().to_owned());
            }
        }
        for obj in &frame.objects {
            for draw in &obj.draw_models {
                if let Some(name) = &draw.animation_name {
                    motions.entry(draw.model_key.to_ascii_lowercase())
                        .or_default().insert(name.to_ascii_lowercase());
                }
            }
            for key in std::iter::once(&obj.model_key)
                .chain(obj.draw_models.iter().map(|dm| &dm.model_key))
            {
                if !key.trim().is_empty() {
                    model_keys.insert(key.trim().to_string());
                    if obj.is_structure {
                        structures.insert(structure_stem(key));
                    }
                }
            }
        }
        for loss in &frame.destructions {
            if loss.is_structure {
                structures.insert(structure_stem(&loss.model_key));
            }
        }
    }
    for stem in structures.into_iter().filter(|s| !s.is_empty()) {
        model_keys.extend(
            damage_variants(stem, world.is_snow, world.is_night)
                .filter(|key| assets.has_model_stem(key)),
        );
    }

    let mut total_bytes: u64 = 0;
    let mut exported_models: BTreeMap<String, String> = BTreeMap::new();
    let mut texture_names = BTreeSet::new();

    for key in &model_keys {
        if let Some(mut model) = assets.load_model(key) {
            let safe = sanitize_filename(key);
            if safe.is_empty() {
                continue;
            }
            for mesh in &model.meshes {
                if let Some(tex) = mesh.material.texture_name.as_deref() {
                    let t = tex.trim();
                    // Match the viewer's last-resort diffuse lookup when an
                    // environment texture is the only W3D texture available.
                    if crate::assets::is_env_tex(t) {
                        for stem in [mesh.name.trim(), model.name.trim()] {
                            if !stem.is_empty() {
                                texture_names.insert(format!("{stem}.tga"));
                            }
                        }
                        continue;
                    }
                    if !t.is_empty() && !t.eq_ignore_ascii_case("none") {
                        texture_names.insert(t.to_string());
                    }
                }
            }
            // Packs never issue live motion lookups. Embed only the compatible
            // companion clips actually referenced by this recording.
            if let Some(names) = motions.get(&key.to_ascii_lowercase()) {
                for name in names {
                    let Some((hierarchy, clip)) = name.split_once('.') else { continue };
                    if !model.hierarchy.as_ref().is_some_and(|h| h.name.eq_ignore_ascii_case(hierarchy))
                        || model.animations.iter().any(|a| a.name.eq_ignore_ascii_case(clip))
                    {
                        continue;
                    }
                    if let Some(extra) = assets.load_model(&format!("{}~{name}", model.name)) {
                        std::sync::Arc::make_mut(&mut model).animations.extend(extra.animations.iter().cloned());
                    }
                }
            }
            let bytes = serde_json::to_vec(&*model)?;
            let path = models_dir.join(format!("{safe}.json"));
            fs::write(&path, &bytes).with_context(|| format!("write {}", path.display()))?;
            total_bytes += bytes.len() as u64;
            exported_models.insert(key.to_ascii_lowercase(), key.clone());
        }
    }

    // Collect terrain tile, tree override, & road textures.
    for prop in &world.props {
        if let Some(tex) = prop.texture_override.as_deref() {
            let t = tex.trim();
            if !t.is_empty() && !t.eq_ignore_ascii_case("none") {
                texture_names.insert(t.to_string());
            }
        }
    }
    for tc in &world.texture_classes {
        let candidate = tc.resolved_texture.as_deref().unwrap_or(&tc.name).trim();
        if !candidate.is_empty() {
            texture_names.insert(candidate.to_string());
        }
    }
    for road in &world.road_segments {
        if let Some(tex) = road.texture_name.as_deref() {
            let t = tex.trim();
            if !t.is_empty() {
                texture_names.insert(t.to_string());
            }
        }
    }

    let mut exported_textures: BTreeMap<String, String> = BTreeMap::new();
    for tex in &texture_names {
        let safe = sanitize_filename(tex);
        if safe.is_empty() || exported_textures.contains_key(&safe) {
            continue;
        }
        if let Some(png) = assets.load_texture_png(tex) {
            let path = textures_dir.join(format!("{safe}.png"));
            fs::write(&path, &*png).with_context(|| format!("write {}", path.display()))?;
            total_bytes += png.len() as u64;
            exported_textures.insert(safe, tex.clone());
        }
    }

    // Write world.json and frames.json.
    let world_bytes = serde_json::to_vec(&*world)?;
    fs::write(out_dir.join("world.json"), &world_bytes)?;
    total_bytes += world_bytes.len() as u64;

    let frames_bytes = serde_json::to_vec(&frames)?;
    fs::write(out_dir.join("frames.json"), &frames_bytes)?;
    total_bytes += frames_bytes.len() as u64;

    let first_tick = frames.first().map_or(0, |f| f.frame);
    let final_tick = frames.last().map_or(first_tick, |f| f.frame);
    let manifest = PackManifest {
        schema: "generals.scene_pack.v1".to_string(),
        map_name: world.map_name.clone(),
        map_path: world.map_path.clone(),
        frame_count: frames.len(),
        first_frame: first_tick,
        final_frame: final_tick,
        models: exported_models.into_values().collect(),
        textures: exported_textures.into_values().collect(),
        total_bytes,
    };

    let manifest_bytes = serde_json::to_vec_pretty(&manifest)?;
    fs::write(out_dir.join("manifest.json"), &manifest_bytes)?;
    info!(
        "Exported scene pack '{}' to {}: {} frames, {} models, {} textures ({:.2} MB)",
        manifest.map_name,
        out_dir.display(),
        manifest.frame_count,
        manifest.models.len(),
        manifest.textures.len(),
        (manifest.total_bytes as f64) / (1024.0 * 1024.0)
    );
    Ok(manifest)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn structure_stems_preserve_names_and_strip_known_states() {
        assert_eq!(structure_stem("art/W3D/CBIndWhs01_dsng.W3D"), "CBIndWhs01");
        assert_eq!(structure_stem("UBBarracks_A4"), "UBBarracks");
        assert_eq!(structure_stem("ABPwrPlant_A6SN"), "ABPwrPlant");
        assert_eq!(structure_stem("ABBtCmdHQ_A7"), "ABBtCmdHQ_A7");
        assert_eq!(structure_stem("Custom_Tower.Custom_Tower"), "Custom_Tower");
    }

    #[test]
    fn damage_models_follow_map_weather_and_keep_plain_fallbacks() {
        let day = damage_variants("CBIndWhs01", false, false).collect::<Vec<_>>();
        assert_eq!(day, ["CBIndWhs01_D", "CBIndWhs01_E", "CBIndWhs01_R"]);
        let winter = damage_variants("X", true, true).collect::<BTreeSet<_>>();
        for key in ["X_DSN", "X_DNS", "X_ES", "X_EN", "X_RS", "X_R"] {
            assert!(winter.contains(key));
        }
    }
}
