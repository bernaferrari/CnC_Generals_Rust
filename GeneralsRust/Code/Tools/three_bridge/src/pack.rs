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
    for frame in &frames {
        for projectile in &frame.projectiles {
            if !projectile.model_key.trim().is_empty() {
                model_keys.insert(projectile.model_key.trim().to_owned());
            }
        }
        for obj in &frame.objects {
            if !obj.model_key.trim().is_empty() {
                model_keys.insert(obj.model_key.trim().to_string());
            }
            for dm in &obj.draw_models {
                if !dm.model_key.trim().is_empty() {
                    model_keys.insert(dm.model_key.trim().to_string());
                }
            }
        }
    }

    let mut total_bytes: u64 = 0;
    let mut exported_models: BTreeMap<String, String> = BTreeMap::new();
    let mut texture_names = BTreeSet::new();

    for key in &model_keys {
        if let Some(model) = assets.load_model(key) {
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
