//! Rigid flight skins. Keep the W3D pivot, subobject transforms and FX bones.
//! Build once on a mesh cache miss, sharing one material across the whole body.
use super::{W3DMesh, W3DVertex};
use crate::game_logic::rocket::Rocket;
use crate::graphics::render_item::RenderItem;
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
const COLORS: [[u8; 4]; 12] = [
    [115, 128, 142, 255],
    [231, 229, 212, 255],
    [237, 93, 32, 255],
    [49, 60, 71, 255],
    [28, 24, 23, 255],
    [96, 108, 62, 255],
    [206, 40, 32, 255],
    [236, 184, 62, 255],
    [214, 186, 128, 255],
    [134, 78, 48, 255],
    [92, 168, 206, 255],
    [240, 120, 34, 255],
];
const OLIVE: usize = 5;
const RED: usize = 6;
const GOLD: usize = 7;
const SAND: usize = 8;
const RUST: usize = 9;
const LENS: usize = 10;
const FIRE: usize = 11;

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

/// Bodies of our own, one mesh for each kind of rocket.
pub(in crate::graphics::render_pipeline) const MODEL: &str = "@rocket";

/// Draw `kind` in place of whatever mesh the weapon came with.
pub(in crate::graphics::render_pipeline) fn fly(item: &mut RenderItem, kind: Rocket) {
    item.model_name = MODEL.into();
    item.material_key = MODEL.into();
    item.mesh_index = kind as usize;
    item.material = Default::default();
    item.field_skin = true;
    item.set_mesh_local_transform(glam::Mat4::IDENTITY);
}

/// Nose along +X, in world units. Bigger than life: a rocket is twenty pixels
/// long, so its outline and one strong colour have to tell it from the next.
pub(in crate::graphics::render_pipeline) fn rocket(index: usize) -> Option<(W3DMesh, Vec<u8>)> {
    let kind = *Rocket::ALL.get(index)?;
    let mut mesh = W3DMesh::new("ROCKET".into());
    mesh.vertices_in_render_space = true;
    // Stations as (x, radius, paint of the skin that ends there), then fins as
    // (start, chord, body radius, span in radii, paint).
    type Fin = (f32, f32, f32, f32, usize);
    let (body, wings): (&[(f32, f32, usize)], &[Fin]) = match kind {
        Rocket::Rpg => (&[(-4.6, 0., BORE), (-4.8, 0.3, BORE), (-4.2, 0.34, STEEL), (0.6, 0.34, RUST), (1.3, 0.62, GRAPHITE), (2.0, 1.25, OLIVE),
            (2.5, 1.3, OLIVE), (2.8, 1.2, GOLD), (4.7, 0.34, OLIVE), (5.2, 0., STEEL)], &[(-4.6, 1.5, 0.34, 4.6, STEEL)]),
        Rocket::RedArrow => (&[(-4.2, 0., BORE), (-4.4, 0.6, BORE), (-4.0, 0.78, GRAPHITE), (-1.8, 0.82, RED), (-1.3, 0.82, GOLD), (2.0, 0.82, RED),
            (2.5, 0.82, GOLD), (3.2, 0.74, RED), (4.6, 0.32, GOLD), (5.4, 0., GOLD)], &[(-4.1, 2.2, 0.8, 2.7, GOLD)]),
        Rocket::Javelin => (&[(-3.6, 0., BORE), (-3.8, 0.5, BORE), (-3.4, 0.66, STEEL), (0.8, 0.7, GRAPHITE), (1.2, 0.74, PAINT), (2.9, 0.74, GRAPHITE),
            (3.5, 0.62, LENS), (4.0, 0., LENS)], &[(-0.9, 1.9, 0.7, 2.7, STEEL), (-3.5, 0.9, 0.66, 2.3, PAINT)]),
        Rocket::Stinger => (&[(-4.9, 0., BORE), (-5.1, 0.34, BORE), (-4.7, 0.42, GRAPHITE), (1.6, 0.42, SAND), (2.0, 0.42, BAND), (4.2, 0.42, SAND),
            (5.4, 0.2, STEEL), (5.8, 0., LENS)], &[(-4.8, 1.3, 0.42, 2.9, SAND), (2.8, 0.8, 0.42, 2.6, GRAPHITE)]),
        Rocket::Tow => (&[(-2.9, 0., BORE), (-3.0, 0.7, BORE), (-2.6, 0.95, GRAPHITE), (1.2, 0.95, SAND), (1.6, 0.95, GRAPHITE), (2.2, 0.8, SAND),
            (2.5, 0.3, STEEL), (4.1, 0.24, STEEL), (4.3, 0., STEEL)], &[(-1.2, 1.7, 0.95, 3.0, OLIVE), (-2.8, 0.8, 0.95, 2.3, GRAPHITE)]),
        Rocket::Hellfire => (&[(-4.0, 0., BORE), (-4.2, 0.6, BORE), (-3.8, 0.8, STEEL), (-0.8, 0.84, GRAPHITE), (-0.4, 0.84, GOLD), (2.4, 0.84, GRAPHITE),
            (2.8, 0.84, GOLD), (3.6, 0.7, GRAPHITE), (4.3, 0., LENS)], &[(-3.8, 2.6, 0.84, 2.3, GRAPHITE), (1.0, 0.9, 0.84, 1.8, GOLD)]),
        Rocket::Hydra => (&[(-2.6, 0., BORE), (-2.7, 0.3, BORE), (-2.4, 0.4, STEEL), (1.0, 0.42, PAINT), (1.4, 0.42, BAND), (2.4, 0.3, OLIVE),
            (3.0, 0., OLIVE)], &[(-2.8, 1.0, 0.4, 3.0, GRAPHITE)]),
        Rocket::Scrap => (&[(-4.4, 0., BORE), (-4.6, 0.82, BORE), (-4.0, 0.6, RUST), (-2.4, 0.78, RUST), (-2.1, 0.9, STEEL), (0.6, 0.78, OLIVE),
            (0.9, 0.92, RUST), (2.6, 0.78, PAINT), (2.9, 1.0, RUST), (4.2, 0.5, BAND), (4.8, 0., GRAPHITE)], &[(-4.3, 2.8, 0.7, 3.1, RUST)]),
        Rocket::Patriot => (&[(-6.6, 0., BORE), (-6.9, 0.8, BORE), (-6.4, 1.0, STEEL), (-2.2, 1.0, PAINT), (-1.6, 1.0, GRAPHITE), (2.6, 1.0, PAINT),
            (3.1, 1.0, LENS), (5.0, 0.66, PAINT), (6.8, 0.2, GRAPHITE), (7.4, 0., GRAPHITE)], &[(-6.5, 2.4, 1.0, 2.3, GRAPHITE)]),
        Rocket::Falcon => (&[(-4.8, 0., BORE), (-5.0, 0.42, BORE), (-4.6, 0.54, STEEL), (-0.6, 0.54, PAINT), (-0.2, 0.54, LENS), (3.0, 0.54, PAINT),
            (4.4, 0.34, STEEL), (5.6, 0., STEEL)], &[(-4.7, 1.3, 0.54, 3.0, STEEL), (-0.8, 1.8, 0.54, 2.8, LENS)]),
        Rocket::Napalm => (&[(-4.2, 0., BORE), (-4.4, 0.5, BORE), (-3.8, 0.7, GRAPHITE), (-2.6, 1.2, FIRE), (-0.4, 1.32, FIRE), (0.2, 1.32, GRAPHITE),
            (2.4, 1.24, FIRE), (4.0, 0.6, FIRE), (4.7, 0., GRAPHITE)], &[(-4.3, 1.7, 0.8, 2.6, GRAPHITE)]),
        Rocket::Maverick => (&[(-4.4, 0., BORE), (-4.6, 0.8, BORE), (-4.0, 1.1, STEEL), (1.9, 1.1, OLIVE), (2.4, 1.1, PAINT), (3.4, 0.96, OLIVE),
            (3.9, 0.76, LENS), (4.4, 0., LENS)], &[(-3.8, 4.2, 1.1, 1.95, OLIVE)]),
    };
    revolve(&mut mesh, body);
    for &(start, chord, radius, span, paint) in wings {
        fins(&mut mesh, start, chord, radius, span, paint);
    }
    Some((mesh, COLORS.concat()))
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
    fn every_rocket_has_its_own_closed_body() {
        let mut seen: Vec<Vec<[f32; 3]>> = Vec::new();
        for (i, kind) in Rocket::ALL.into_iter().enumerate() {
            assert_eq!(kind as usize, i);
            let (mesh, pixels) = rocket(i).unwrap();
            assert_eq!(pixels.len(), COLORS.len() * 4);
            assert!((120..=420).contains(&(mesh.indices.len() / 3)), "{kind:?}");
            for tri in mesh.indices.chunks_exact(3) {
                let [a, b, c] = [0, 1, 2].map(|i| &mesh.vertices[tri[i] as usize]);
                let [p, q, r] = [a, b, c].map(|v| Vec3::from_array(v.position));
                assert!((q - p).cross(r - p).dot(Vec3::from_array(a.normal)) > 0., "{kind:?}");
            }
            let shape: Vec<_> = mesh.vertices.iter().map(|v| v.position).collect();
            assert!(!seen.contains(&shape), "{kind:?}");
            seen.push(shape);
        }
        assert!(rocket(Rocket::ALL.len()).is_none());
    }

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
