//! Small GLB profile for replacement skins. Blender nodes carry rigid joint
//! indices, and the existing actor supplies animation, shadow and fire bones.
//! Collapse the material primitives into one indexed draw and a colour strip.
use crate::assets::models::{ModelSource, W3DMesh, W3DVertex};
use serde_json::Value;
pub(super) mod cargo;
pub(super) mod crane;
pub(super) mod site;
pub(super) mod worksite;
pub(super) mod missile;
use super::soldier::kit::{is_body, Outfit, SHADES};
use ww3d_core::w3d_format::W3dVertInfStruct;

/// Sample of the GLB profile that disk replacements follow.
#[cfg(test)]
const RANGER: &[u8] = include_bytes!("../../../../Tools/field_models/ranger.glb");

fn word(b: &[u8], i: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?) as usize)
}

fn index(v: &Value) -> Option<usize> {
    v.as_u64()?.try_into().ok()
}

struct Scene<'a> {
    json: Value,
    bin: &'a [u8],
}

impl<'a> Scene<'a> {
    fn open(bytes: &'a [u8]) -> Option<Self> {
        if bytes.get(..4)? != b"glTF"
            || word(bytes, 4)? != 2
            || word(bytes, 8)? != bytes.len()
            || bytes.get(16..20)? != b"JSON"
        {
            return None;
        }
        let end = 20 + word(bytes, 12)?;
        let json = serde_json::from_slice(bytes.get(20..end)?).ok()?;
        if bytes.get(end + 4..end + 8)? != b"BIN\0" {
            return None;
        }
        let bin = bytes.get(end + 8..)?;
        (bin.len() == word(bytes, end)?).then_some(Self { json, bin })
    }
    fn data(&self, id: &Value, kind: &str, component: u32, width: usize) -> Option<&[u8]> {
        let a = self.json["accessors"].get(index(id)?)?;
        let v = self.json["bufferViews"].get(index(&a["bufferView"])?)?;
        if a["type"] != kind
            || a["componentType"] != component
            || v["buffer"] != 0
            || !a["sparse"].is_null()
            || !v["byteStride"].is_null()
        {
            return None;
        }
        let start = index(&v["byteOffset"]).unwrap_or(0);
        let view = self.bin.get(start..)?.get(..index(&v["byteLength"])?)?;
        let offset = index(&a["byteOffset"]).unwrap_or(0);
        view.get(offset..)?
            .get(..index(&a["count"])?.checked_mul(width)?)
    }
}

fn vector(b: &[u8]) -> Option<[f32; 3]> {
    let [x, y, z] = [
        f32::from_le_bytes(b.get(0..4)?.try_into().ok()?),
        f32::from_le_bytes(b.get(4..8)?.try_into().ok()?),
        f32::from_le_bytes(b.get(8..12)?.try_into().ok()?),
    ];
    // glTF is right handed, the renderer uses positive Z for local left.
    [x, y, z]
        .iter()
        .all(|x| x.is_finite())
        .then_some([x, y, -z])
}

fn load(bytes: &[u8], source: &W3DMesh, team: [f32; 4]) -> Option<(W3DMesh, Vec<u8>)> {
    let scene = Scene::open(bytes)?;
    let joints = source.vertex_influences.as_ref()?;
    let mut mesh = W3DMesh::new(source.name.clone());
    mesh.vertices_in_render_space = true;
    mesh.source_attributes = source.source_attributes;
    let mut influences = Vec::new();
    let colors = scene.json["materials"].as_array()?;
    if colors.is_empty() || colors.len() > 64 {
        return None;
    }
    let mut pixels = Vec::new();
    for color in colors {
        if color["name"] == "band" {
            pixels.extend(livery(team).to_le_bytes());
            continue;
        }
        let rgb = color["pbrMetallicRoughness"]["baseColorFactor"].as_array()?;
        for channel in rgb.get(..3)? {
            pixels.push((channel.as_f64()?.clamp(0., 1.).powf(1. / 2.2) * 255.).round() as u8);
        }
        pixels.push(255);
    }
    for node in scene.json["nodes"].as_array()? {
        let joint = u16::try_from(index(&node["extras"]["joint"])?).ok()?;
        if !joints.iter().any(|j| j.bone_idx == joint) {
            return None;
        }
        let part = scene.json["meshes"].get(index(&node["mesh"])?)?;
        for p in part["primitives"].as_array()? {
            let slot = index(&p["material"])?;
            if slot >= colors.len() || index(&p["mode"]).unwrap_or(4) != 4 {
                return None;
            }
            let positions = scene.data(&p["attributes"]["POSITION"], "VEC3", 5126, 12)?;
            let normals = scene.data(&p["attributes"]["NORMAL"], "VEC3", 5126, 12)?;
            let triangles = scene.data(&p["indices"], "SCALAR", 5123, 2)?;
            {
                let base = mesh.vertices.len();
                let count = positions.len() / 12;
                if normals.len() != positions.len()
                    || base + count > 65535
                    || !triangles.len().is_multiple_of(6)
                {
                    return None;
                }
                for (pos, n) in positions.chunks_exact(12).zip(normals.chunks_exact(12)) {
                    mesh.vertices.push(W3DVertex {
                        position: vector(pos)?,
                        normal: vector(n)?,
                        uv: [(slot as f32 + 0.5) / colors.len() as f32, 0.5],
                        color: [1.; 4],
                    });
                    influences.push(W3dVertInfStruct {
                        bone_idx: joint,
                        pad: [0; 6],
                    });
                }
                for tri in triangles.chunks_exact(6) {
                    for i in [0, 4, 2] {
                        let idx = u16::from_le_bytes([tri[i], tri[i + 1]]) as usize;
                        if idx >= count {
                            return None;
                        }
                        mesh.indices.push((base + idx) as u32);
                    }
                }
            }
        }
    }
    mesh.vertex_influences = Some(influences);
    (!mesh.indices.is_empty()).then_some((mesh, pixels))
}

pub(super) fn livery(team: [f32; 4]) -> u32 {
    let [r, g, b, _] = team.map(|v| (v.clamp(0., 1.) * 220.).round() as u8);
    u32::from_le_bytes([35 + r, 35 + g, 35 + b, 255])
}

/// Only authored replacements live here. Do directory IO once, outside the draw loop.
#[derive(Default)]
pub(super) struct Library {
    originals_only: bool,
    skins: std::collections::HashMap<String, Vec<u8>>,
}

/// A replacement either inherits the original material or supplies its own palette.
/// Both render paths consume this exact choice, including procedural geometry.
pub(in crate::graphics) struct Replacement {
    pub mesh: W3DMesh,
    pub distant: Option<Box<W3DMesh>>,
    pub palette: Option<Vec<u8>>,
    /// Shades of the palette strip, top to bottom.
    pub rows: u32,
}

impl Library {
    pub(super) fn replacement(
        &self, source: &W3DMesh, team: [f32; 4],
        tree: Option<&crate::assets::models::W3dHierarchy>,
    ) -> Option<Replacement> {
        if self.originals_only { return None; }
        if super::wheel_motion::tire(&source.name)
            && let Some(mesh) = super::wheel_mesh::rounded(source, tree) {
            return Some(Replacement { mesh, distant: None, palette: None, rows: 1 });
        }
        let single = |(mesh, pixels)| Replacement { mesh, distant: None, palette: Some(pixels), rows: 1 };
        if !is_body(source) {
            return missile::build(source).or_else(|| cargo::build(source)).map(single);
        }
        let key = format!("{}.{}", source.container_name, source.name).to_ascii_uppercase();
        if let Some(data) = self.skins.get(&key) {
            return load(data, source, team).map(single);
        }
        let (mesh, distant, pixels) = self.outfit(source)?.dress(source, livery(team).to_le_bytes())?;
        Some(Replacement { mesh, distant: Some(Box::new(distant)), palette: Some(pixels), rows: SHADES as u32 })
    }

    /// The clothes of an infantry skin, unless a disk model replaces it.
    pub(super) fn outfit(&self, source: &W3DMesh) -> Option<Outfit> {
        if !is_body(source) {
            return None;
        }
        if !self.skins.is_empty()
            && self.skins.contains_key(&format!("{}.{}", source.container_name, source.name).to_ascii_uppercase()) {
            return None;
        }
        Outfit::of(&source.container_name)
    }

    pub(super) fn use_replacements(&self, enhanced: bool) -> bool {
        enhanced && !self.originals_only
    }

    pub(super) fn discover() -> Self {
        if matches!(ModelSource::configured(), ModelSource::Westwood | ModelSource::Original) {
            return Self { originals_only: true, ..Self::default() };
        }
        let mut library = Self::default();
        let dir = ModelSource::library().join("fork");
        if let Ok(entries) = dir.read_dir() {
            for entry in entries.flatten() {
                let path = entry.path();
                if path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("glb"))
                    && let Some(key) = path.file_stem().and_then(|s| s.to_str())
                    && entry
                        .metadata()
                        .is_ok_and(|m| m.is_file() && m.len() <= 4194304)
                    && let Ok(data) = std::fs::read(&path)
                {
                    library.skins.insert(key.to_ascii_uppercase(), data);
                }
            }
        }
        library
    }
}

#[test]
fn source_choice_preserves_classic_and_can_disable_enhanced_models() {
    let default = Library::default();
    assert!(default.use_replacements(true));
    assert!(!default.use_replacements(false));
    let original = Library { originals_only: true, ..default };
    assert!(!original.use_replacements(true));
    assert!(!original.use_replacements(false));
}

#[test]
fn ranger_requires_compatible_palette_and_complete_binary() {
    let mut source = W3DMesh::new("skin".into());
    assert!(load(RANGER, &source, [1.; 4]).is_none());
    source.vertex_influences = Some(
        (0..16)
            .map(|bone_idx| W3dVertInfStruct {
                bone_idx,
                pad: [0; 6],
            })
            .collect(),
    );
    assert!(load(&RANGER[..RANGER.len() - 1], &source, [1.; 4]).is_none());
    let (skin, colors) = load(RANGER, &source, [1.; 4]).unwrap();
    assert_eq!(skin.vertices.len(), skin.vertex_influences.unwrap().len());
    assert!((300..=1300).contains(&(skin.indices.len() / 3)));
    assert!(colors.len() > 12);
    let mut library = Library::default();
    assert!(library.replacement(&source, [1.; 4], None).is_none());
    source.name = "AIRNGR-SKN".into();
    source.container_name = "AIRNGR_SKN".into();
    let near = library.replacement(&source, [1.; 4], None).unwrap();
    assert!(near.distant.is_some());
    let colors = near.palette.unwrap();
    let blue = library.replacement(&source, [0., 0., 1., 1.], None).unwrap().palette.unwrap();
    let changed = colors.chunks_exact(4).zip(blue.chunks_exact(4)).filter(|(a, b)| a != b).count();
    assert_eq!(changed, 2 * SHADES, "helmet and armband carry the side's colour");
    library.skins.insert("AIRNGR_SKN.AIRNGR-SKN".into(), vec![]);
    assert!(library.replacement(&source, [1.; 4], None).is_none());
}
