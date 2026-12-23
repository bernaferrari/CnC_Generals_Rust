//! Rigid flight skins. Keep the W3D pivot, subobject transforms and FX bones.
//! Build once on a mesh cache miss, sharing one material across the whole body.
use super::{W3DMesh, W3DVertex};
use glam::Vec3;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Shape {
    Dart,
    Shoulder,
    SplitNose,
    Cruise,
}

fn shape(mesh: &W3DMesh) -> Option<Shape> {
    let model = |s| mesh.container_name.eq_ignore_ascii_case(s);
    let part = |s| mesh.name.eq_ignore_ascii_case(s);
    if model("EXStinger01") && part("BOX04") {
        Some(Shape::Dart)
    } else if model("ExMsslTm") && part("MISSILE01") {
        Some(Shape::Shoulder)
    } else if (model("UVRockBug_M") || model("AVRaptor_M")) && part(&mesh.container_name) {
        Some(Shape::SplitNose)
    } else if model("AVTomahawk_M") && part("MISSILE01") {
        Some(Shape::Cruise)
    } else {
        None
    }
}

pub(in crate::graphics::render_pipeline) fn supported(mesh: &W3DMesh) -> bool {
    shape(mesh).is_some()
}

const SIDES: u32 = 12;
const STEEL: usize = 0;
const PAINT: usize = 1;
const BAND: usize = 2;
const GRAPHITE: usize = 3;
const BORE: usize = 4;
const COLORS: [[u8; 4]; 5] = [
    [115, 128, 142, 255],
    [231, 229, 212, 255],
    [237, 93, 32, 255],
    [49, 60, 71, 255],
    [28, 24, 23, 255],
];

fn vertex(position: Vec3, normal: Vec3, paint: usize) -> W3DVertex {
    W3DVertex {
        position: position.to_array(),
        normal: normal.to_array(),
        uv: [(paint as f32 + 0.5) / COLORS.len() as f32, 0.5],
        color: [1.; 4],
    }
}

// Profile travels from the recessed throat around the lip to the nose.
// Split rings at paint boundaries so a stripe stays sharp even at grazing angles.
fn revolve(mesh: &mut W3DMesh, profile: &[(f32, f32, usize)]) {
    for segment in profile.windows(2) {
        let [(x, r, _), (end, radius, paint)] = [segment[0], segment[1]];
        let base = mesh.vertices.len() as u32;
        for i in 0..SIDES {
            let (s, c) = (std::f32::consts::TAU * i as f32 / SIDES as f32).sin_cos();
            let radial = Vec3::new(0., c, s);
            let normal = ((end - x) * radial + (r - radius) * Vec3::X).normalize();
            for (u, v) in [(x, r), (end, radius)] {
                mesh.vertices
                    .push(vertex(Vec3::X * u + radial * v, normal, paint));
            }
            let a = base + 2 * i;
            let b = base + 2 * ((i + 1) % SIDES);
            if r > 0. {
                mesh.indices.extend([a, b, a + 1]);
            }
            if radius > 0. {
                mesh.indices.extend([b, b + 1, a + 1]);
            }
        }
    }
}

fn fins(mesh: &mut W3DMesh, start: f32, chord: f32, radius: f32, span: f32, paint: usize) {
    for axis in [Vec3::Y, Vec3::Z, -Vec3::Y, -Vec3::Z] {
        let root = Vec3::X * start + axis * radius * 0.82;
        let tip = Vec3::X * start + axis * radius * span;
        let along = Vec3::X * chord;
        let normal = Vec3::X.cross(axis);
        let base = mesh.vertices.len() as u32;
        for side in [normal, -normal] {
            for pos in [root, root + along, tip + along * 0.38, tip - along * 0.14] {
                mesh.vertices.push(vertex(pos, side, paint));
            }
        }
        mesh.indices
            .extend([0, 1, 2, 0, 2, 3, 4, 6, 5, 4, 7, 6].map(|i| base + i));
    }
}

pub(super) fn build(source: &W3DMesh) -> Option<(W3DMesh, Vec<u8>)> {
    let kind = shape(source)?;
    let (mut tail, mut nose) = (f32::INFINITY, f32::NEG_INFINITY);
    for v in &source.vertices {
        let x = v.position[0];
        if !x.is_finite() {
            return None;
        }
        tail = tail.min(x);
        nose = nose.max(x);
    }
    let length = nose - tail;
    if !length.is_finite() || length <= 0. {
        return None;
    }
    let mut mesh = W3DMesh::new(source.name.clone());
    mesh.vertices_in_render_space = true;
    mesh.source_attributes = source.source_attributes;
    let r = length
        * match kind {
            Shape::Dart => 0.069,
            Shape::Shoulder => 0.096,
            Shape::SplitNose => {
                if length < 4.7 {
                    0.062
                } else {
                    0.084
                }
            }
            Shape::Cruise => 0.059,
        };
    let x = |t: f32| tail + length * t;
    let mut profile = vec![
        (x(0.033), 0., BORE),
        (tail, r * 0.57, BORE),
        (tail, r * 0.76, STEEL),
        (x(0.055), r * 0.81, GRAPHITE),
        (x(0.085), r, STEEL),
        (x(0.235), r, PAINT),
        (x(0.285), r, GRAPHITE),
        (x(0.665), r, PAINT),
        (x(0.728), r, BAND),
    ];
    if kind == Shape::SplitNose {
        // Separate house-colour cone starts exactly here.
        profile.extend([(nose, r, PAINT), (nose, 0., STEEL)]);
    } else {
        profile.extend([
            (x(0.81), r, PAINT),
            (x(0.895), r * 0.79, STEEL),
            (x(0.965), r * 0.38, GRAPHITE),
            (nose, 0., GRAPHITE),
        ]);
    }
    revolve(&mut mesh, &profile);
    // The cruise model already has a full, independently coloured wing set.
    if kind != Shape::Cruise {
        fins(&mut mesh, x(0.065), length * 0.20, r, 2.15, GRAPHITE);
        if kind == Shape::Dart {
            fins(&mut mesh, x(0.61), length * 0.10, r, 1.52, STEEL);
        }
    }
    Some((mesh, COLORS.concat()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missile_profiles_fit_the_source_and_face_outward() {
        for (model, name, tail, nose) in [
            ("exstinger01", "BOX04", -1.19, 6.07),
            ("EXMSSLTM", "MISSILE01", -4.98, 0.66),
            ("AVRaptor_M", "AVRAPTOR_M", -3.18, 1.73),
            ("UVRockBug_M", "UVROCKBUG_M", -2.36, 2.08),
            ("AVTomahawk_M", "MISSILE01", -12.24, 12.24),
        ] {
            let mut source = W3DMesh::new(name.into());
            source.container_name = model.into();
            source
                .vertices
                .extend([tail, nose].map(|x| vertex(Vec3::X * x, Vec3::Y, 0)));
            let (skin, pixels) = build(&source).unwrap();
            assert_eq!(pixels.len(), COLORS.len() * 4);
            assert!((200..=340).contains(&(skin.indices.len() / 3)));
            for tri in skin.indices.chunks_exact(3) {
                let [a, b, c] = [0, 1, 2].map(|i| &skin.vertices[tri[i] as usize]);
                let [p, q, r] = [a, b, c].map(|v| Vec3::from_array(v.position));
                let face = (q - p).cross(r - p);
                for v in [a, b, c] {
                    assert!(face.dot(Vec3::from_array(v.normal)) > 0.);
                    assert!((tail..=nose).contains(&v.position[0]));
                    assert_eq!(v.uv, a.uv);
                }
            }
            source.name = "HOUSECOLOR01".into();
            assert!(build(&source).is_none());
        }
    }
}

#[test]
#[ignore = "requires licensed base Generals W3D.big under GENERALS_BASE_DIR"]
fn missile_retail_models_replace_one_body_and_preserve_attachments() {
    use crate::assets::models::W3DLoader;
    use game_engine::common::system::archive_file_system::ArchiveFileSystem;
    use std::io::Read;

    let base = std::path::PathBuf::from(std::env::var_os("GENERALS_BASE_DIR").unwrap());
    let mut archive = ArchiveFileSystem::new();
    archive
        .open_archive_file(base.join("W3D.big").to_str().unwrap())
        .unwrap();
    let library = super::Library::default();
    for name in [
        "EXStinger01",
        "EXMsslTm",
        "AVRaptor_M",
        "UVRockBug_M",
        "AVTomahawk_M",
    ] {
        let mut bytes = Vec::new();
        archive
            .open_file(&format!("Art/W3D/{name}.w3d"), 0)
            .unwrap()
            .read_to_end(&mut bytes)
            .unwrap();
        let model = W3DLoader::new()
            .load_model_from_bytes(&bytes, name)
            .unwrap();
        let mut replaced = 0;
        for mesh in &model.meshes {
            if let Some(replacement) = library.replacement(mesh, [1.; 4], None) {
                let skin = replacement.mesh;
                assert!(supported(mesh));
                assert_eq!(skin.name, mesh.name);
                replaced += 1;
            }
        }
        assert_eq!(replaced, 1, "{name}");
    }
}
