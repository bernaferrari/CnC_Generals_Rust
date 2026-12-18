//! Offline conversion, without GPU initialization or per-unit special cases.
use super::{W3DLoader, packages, w3d_loader::w3d_model_basename};
use crate::assets::{
    archive::ArchiveFileSystem,
    textures::{TextureManager, texture_candidate_paths},
};
use anyhow::{Result, ensure};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

/// Mount in caller order, using the same virtual filesystem as gameplay.
pub fn convert_library(paths: Vec<PathBuf>) -> Result<()> {
    let loader = W3DLoader::for_game();
    ensure!(
        !loader.packages.offline && loader.packages.enabled(),
        "run conversion with GENERALS_MODEL_SOURCE unset"
    );
    let mut archive = ArchiveFileSystem::new();
    if paths.is_empty() {
        archive.init()?;
    }
    for path in paths {
        if path.is_dir() {
            archive.load_big_files_from_directory(path, "*.big")?;
        } else {
            archive.load_big_file(path)?;
        }
    }
    let mut references = BTreeMap::<String, BTreeSet<String>>::new();
    let mut physical = BTreeSet::new();
    let mut models = 0;
    let mut clips = 0;
    let mut skipped = 0;
    let mut missing_rigs = 0;
    for path in archive.list_all_files() {
        let leaf = path.rsplit(['/', '\\']).next().unwrap_or_default();
        let lower = leaf.to_ascii_lowercase();
        if lower.ends_with(".tga") || lower.ends_with(".dds") || lower.ends_with(".bmp") {
            // Map previews and terrain have their own loaders. A matching
            // basename there must never satisfy or mask an actor texture.
            let normalized = path.replace('\\', "/").to_ascii_lowercase();
            if texture_candidate_paths(&lower)
                .iter()
                .any(|candidate| candidate.eq_ignore_ascii_case(&normalized))
            {
                physical.insert(lower);
            }
            continue;
        }
        if !lower.ends_with(".w3d") {
            continue;
        }
        let name = w3d_model_basename(leaf);
        let bytes = archive.open_file_sync(&path)?;
        let Ok(mut model) = loader.parse_w3d_animation_data(&bytes, name.to_owned()) else {
            eprintln!("Skipped invalid source {path}");
            skipped += 1;
            continue;
        };
        let source = || packages::origin(&archive, std::slice::from_ref(&path));
        for clip in &model.animations {
            let identity = format!("{}.{}", clip.hierarchy_name, clip.name);
            if !clip.name.eq_ignore_ascii_case(name) {
                continue;
            }
            loader
                .packages
                .entry("clip", &identity, source)
                .ok_or_else(|| anyhow::anyhow!("no origin for {path}"))?
                .write(clip)?;
            clips += 1;
        }
        // Pure HTree sources are folded into actors by the same companion resolver.
        if !model.has_prototypes() {
            continue;
        }
        loader.attach_missing_named_hlod_hierarchies(&mut archive, &mut model);
        // Localized and modded actors can keep their companion skeleton
        // beside the skin, outside the normal art/w3d search roots. Keep
        // the retail search order and require an exact embedded HTree name.
        for name in model.missing_named_hlod_hierarchy_names() {
            if let Some((dir, _)) = path.rsplit_once(['/', '\\'])
                && !name.contains(['/', '\\', ':'])
                && let Ok(data) = archive.open_file_sync(&format!("{dir}/{name}.w3d"))
                && loader.import_named_hlod_hierarchy_from_bytes(&mut model, &name, &data)
            {
                continue;
            }
            eprintln!("Missing skeleton {name} for {path}");
            missing_rigs += 1;
        }
        let mesh_textures = model.meshes.iter().flat_map(|mesh| {
            mesh.texture_library
                .iter()
                .chain(mesh.material.texture_name.iter())
        });
        for texture in model.texture_names.iter().chain(mesh_textures) {
            references
                .entry(texture.to_ascii_lowercase())
                .or_default()
                .insert(name.to_owned());
        }
        loader
            .packages
            .entry("prototype", name, || {
                packages::origin(&archive, std::slice::from_ref(&path))
            })
            .ok_or_else(|| anyhow::anyhow!("no origin for {path}"))?
            .write(&model)?;
        models += 1;
    }
    ensure!(
        models + clips > 0,
        "no W3D actors or animations found in supplied archives"
    );
    // W3D often references a TGA whose only physical asset is a DDS.
    // Resolve aliases once instead of storing a second copy of each mip chain.
    references.retain(|name, _| {
        !texture_candidate_paths(name)
            .iter()
            .any(|candidate| physical.contains(candidate.rsplit('/').next().unwrap_or(candidate)))
    });
    for name in physical {
        references.entry(name).or_default();
    }
    let mut manager = TextureManager::for_game();
    let mut loaded = 0;
    let mut unresolved = 0;
    for (name, owners) in references {
        if name.is_empty() || name == "none" {
            continue;
        }
        if manager.prime_raw_texture_sync(&mut archive, &name).is_ok()
            && !manager.is_known_missing_texture(&name)
            && manager.get_raw_texture(&name).is_some()
        {
            loaded += 1;
        } else {
            if owners.is_empty() {
                eprintln!("Unreadable texture {name}");
            } else {
                eprintln!("No usable texture for {name}, referenced by {owners:?}");
            }
            unresolved += 1;
        }
        manager.clear_cache();
    }
    println!(
        "Converted {models} actors, {clips} animations and {loaded} textures. Skipped {skipped} invalid models. Unresolved references include {missing_rigs} skeletons and {unresolved} textures."
    );
    Ok(())
}
