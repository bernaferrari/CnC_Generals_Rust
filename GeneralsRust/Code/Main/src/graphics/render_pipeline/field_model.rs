//! Small GLB profile for replacement skins. Blender nodes carry rigid joint
//! indices, and the existing actor supplies animation, shadow and fire bones.
//! Collapse the material primitives into one indexed draw and a colour strip.
use crate::assets::models::{ModelSource, W3DMesh, W3DVertex};
use serde_json::Value;
pub(super) mod missile;
mod rig;
use rig::Rig;
use ww3d_core::w3d_format::W3dVertInfStruct;

const DISTANT: &[u8] = include_bytes!("../../../../Tools/field_models/ranger-distant.glb");
pub(super) const RANGER: &[u8] = include_bytes!("../../../../Tools/field_models/ranger.glb");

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
    decode(bytes, source, team, Binding::Authored)
}

// Short skeletons animate the ankle directly under the thigh. Bind the
// two upper rings of the trouser tube to the knee and the cuff to the
// ankle, so the intervening triangles span the joints even in a fall.
// The 6.84-unit bind length comes from the field model's hip and ankle.
fn compact_shin(thigh: u16, foot: u16, mut p: [f32; 3]) -> (u16, [f32; 3]) {
    if p[0] < -1.5 {
        p[0] += 6.84;
        (thigh, p)
    } else {
        (foot, p)
    }
}

#[derive(Clone, Copy)]
enum Binding<'a> {
    Authored,
    Ranger,
    Adapted(&'a Rig),
}

fn decode(
    bytes: &[u8],
    source: &W3DMesh,
    team: [f32; 4],
    binding: Binding<'_>,
) -> Option<(W3DMesh, Vec<u8>)> {
    let rig = match binding {
        Binding::Adapted(rig) => Some(rig),
        _ => None,
    };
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
        if let Some(c) = rig.and_then(|r| r.tint(color["name"].as_str()?)) {
            pixels.extend(c);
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
        if rig.is_some() && joint == 14 {
            continue;
        }
        if rig.is_none() && !joints.iter().any(|j| j.bone_idx == joint) {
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
            let material = colors[slot]["name"].as_str().unwrap_or_default();
            let second = rig.is_some_and(|r| r.has_elbow(joint as usize)) && material == "fatigues";
            for forearm in [false, true].into_iter().take(if second { 2 } else { 1 }) {
                let base = mesh.vertices.len();
                let count = positions.len() / 12;
                if normals.len() != positions.len()
                    || base + count > 65535
                    || !triangles.len().is_multiple_of(6)
                {
                    return None;
                }
                for (pos, n) in positions.chunks_exact(12).zip(normals.chunks_exact(12)) {
                    let position = vector(pos)?;
                    let (bone_idx, position) = match binding {
                        Binding::Adapted(r) => r.part(joint as usize, material, position, forearm)?,
                        Binding::Ranger if matches!(joint, 11 | 13) && material == "fatigues" => {
                            compact_shin(joint - 1, joint, position)
                        }
                        _ => (joint, position),
                    };
                    mesh.vertices.push(W3DVertex {
                        position,
                        normal: vector(n)?,
                        uv: [(slot as f32 + 0.5) / colors.len() as f32, 0.5],
                        color: [1.; 4],
                    });
                    influences.push(W3dVertInfStruct {
                        bone_idx,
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
    if let Some(r) = rig {
        let steel = colors.iter().position(|m| m["name"] == "steel")?;
        r.equipment(
            source,
            &mut mesh,
            &mut influences,
            [(steel as f32 + 0.5) / colors.len() as f32, 0.5],
        )?;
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
}

impl Library {
    pub(super) fn replacement(
        &self, source: &W3DMesh, team: [f32; 4],
        tree: Option<&crate::assets::models::W3dHierarchy>,
    ) -> Option<Replacement> {
        if self.originals_only { return None; }
        if super::wheel_motion::tire(&source.name)
            && let Some(mesh) = super::wheel_mesh::rounded(source, tree) {
            return Some(Replacement { mesh, distant: None, palette: None });
        }
        let single = |(mesh, pixels)| Replacement { mesh, distant: None, palette: Some(pixels) };
        if source.vertex_influences.is_none() {
            return missile::build(source).map(single);
        }
        let key = format!("{}.{}", source.container_name, source.name).to_ascii_uppercase();
        if let Some(data) = self.skins.get(&key) {
            return load(data, source, team).map(single);
        }
        let rig;
        let binding = if key == "AIRNGR_SKN.AIRNGR-SKN" {
            Binding::Ranger
        } else {
            rig = Rig::fit(source, tree?)?;
            Binding::Adapted(&rig)
        };
        let (mesh, pixels) = decode(RANGER, source, team, binding)?;
        let distant = decode(DISTANT, source, team, binding)
            .filter(|(lod, strip)| strip == &pixels && lod.indices.len() < mesh.indices.len())
            .map(|(lod, _)| Box::new(lod));
        Some(Replacement { mesh, distant, palette: Some(pixels) })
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
    let replacement = library.replacement(&source, [1.; 4], None).unwrap();
    let far = replacement.distant.as_ref().expect("matching distant palette");
    assert!(far.indices.len() * 4 < replacement.mesh.indices.len() * 3);
    assert!(far.vertices.len() * 3 < replacement.mesh.vertices.len());
    for bound in [&replacement.mesh, far] {
        assert!(bound.indices.iter().all(|&i| (i as usize) < bound.vertices.len()));
        let weights = bound.vertex_influences.as_ref().unwrap();
        for thigh in [10, 12] {
            let spans_ankle = bound.indices.chunks_exact(3).any(|tri| {
                let touches = |joint| tri.iter().any(|&i| weights[i as usize].bone_idx == joint);
                touches(thigh) && touches(thigh + 1)
            });
            assert!(spans_ankle, "missing knee-to-ankle triangles");
        }
    }
    let blue = library.replacement(&source, [0., 0., 1., 1.], None).unwrap().palette.unwrap();
    assert_eq!(
        colors
            .chunks_exact(4)
            .zip(blue.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count(),
        1
    );
    library.skins.insert("AIRNGR_SKN.AIRNGR-SKN".into(), vec![]);
    assert!(library.replacement(&source, [1.; 4], None).is_none());
}
