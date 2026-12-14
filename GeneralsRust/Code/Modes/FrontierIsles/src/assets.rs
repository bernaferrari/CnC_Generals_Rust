//! Read the player's installation in place. No asset extraction or redistribution.
use super::gpu::Gpu;
use game_engine::common::system::{
    big_file_system::BigFile,
    install_layout::{find_file_case_insensitive, zh_install_roots},
};
use glam::{Mat4, Vec2, Vec3};
use std::{collections::HashMap, path::PathBuf};
use ww3d_assets::w3d_loader::W3DLoader;
pub const NAMES: [&str; 38] = [
    "CBFARMSILO",
    "CBOilRefny",
    "CBTower01",
    "CBBARN",
    "ZBODerrick",
    "AVConstDoz",
    "NVSupplyTk",
    "UVTechTrck",
    "AVChinook",
    "NVConstDoz",
    "UVPOWTruck",
    "PTPine01",
    "PTPalm01",
    "PTSpruce01",
    "AVRaptor",
    "NVMig",
    "AvCargoPln",
    "CBTOilTnk1",
    "PMBarrels02",
    "PMOilStTk",
    "ABWarFact",
    "NBWarFact",
    "UBArmDeal",
    "AvHummer",
    "NVLOutpost",
    "UVTechTrck",
    "ZBSupplyDk",
    "ABBarracks",
    "NBBarracks",
    "UBBarracks",
    "ABSupplyCt",
    "NBSupCent",
    "UBSupply",
    "PMCrates",
    "AVPaladin",
    "PMRocks02",
    "PMTent01",
    "CBSandBW1",
];
pub const UNIT: [&str; 6] = [
    "Construction Dozer",
    "Supply Truck",
    "Technical",
    "Chinook",
    "Construction Dozer",
    "Transport Truck",
];
// A static pose only needs meshes, the bind hierarchy and its LOD binding.
// Old animation streams can use encodings that the general loader rejects.
fn static_model(mut bytes: &[u8]) -> Option<ww3d_assets::w3d_loader::W3DModel> {
    let mut rigid = Vec::new();
    while !bytes.is_empty() {
        let kind = u32::from_le_bytes(bytes.get(..4)?.try_into().ok()?);
        let size =
            (u32::from_le_bytes(bytes.get(4..8)?.try_into().ok()?) & 0x7fff_ffff) as usize + 8;
        let (chunk, rest) = bytes.split_at_checked(size)?;
        if matches!(kind, 0 | 0x100 | 0x700) {
            rigid.extend_from_slice(chunk);
        }
        bytes = rest;
    }
    W3DLoader::load_from_bytes(&rigid).ok()
}
struct Library {
    loose: PathBuf,
    archives: Vec<BigFile>,
    index: HashMap<String, (usize, usize)>,
}
impl Library {
    fn open() -> Self {
        let loose = std::env::var_os("FRONTIER_W3D")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../Tools/w3d_to_gltf/W3D")
            });
        let mut dirs: Vec<_> = [
            "GENERALS_ASSETS_DIR",
            "GENERALS_INSTALL_PATH",
            "GENERALS_BASE_DIR",
            "GENERALS_BASE_INSTALL_PATH",
        ]
        .into_iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .collect();
        dirs.extend(zh_install_roots());
        let mut archives = vec![];
        let mut index = HashMap::new();
        let mut mounted = std::collections::HashSet::new();
        for dir in dirs {
            let dir = if dir
                .file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case("Data"))
            {
                dir.parent().unwrap_or(&dir)
            } else {
                &dir
            };
            for root in [
                dir.to_owned(),
                dir.join("../Command and Conquer Generals"),
                dir.join("../Command & Conquer Generals"),
            ] {
                for file in [
                    "W3DZH.big",
                    "TexturesZH.big",
                    "W3D.big",
                    "Textures.big",
                    "TerrainZH.big",
                    "Terrain.big",
                ] {
                    if mounted.contains(file) {
                        continue;
                    }
                    let Some(path) = find_file_case_insensitive(&root, file) else {
                        continue;
                    };
                    let mut archive = BigFile::new();
                    if archive.open(path).is_err() {
                        continue;
                    }
                    mounted.insert(file);
                    for (i, entry) in archive.entries().iter().enumerate() {
                        let key = entry
                            .filename
                            .rsplit(['\\', '/'])
                            .next()
                            .unwrap_or_default()
                            .to_ascii_lowercase();
                        index.entry(key).or_insert((archives.len(), i));
                    }
                    archives.push(archive);
                }
            }
        }
        Self {
            loose,
            archives,
            index,
        }
    }
    fn read(&self, id: &str) -> Option<Vec<u8>> {
        std::fs::read(self.loose.join(id)).ok().or_else(|| {
            let &(file, entry) = self.index.get(&id.to_ascii_lowercase())?;
            let archive = &self.archives[file];
            archive
                .extract_file_data_positional(&archive.entries()[entry])
                .ok()
        })
    }
}
pub struct Triangle {
    pub pos: [Vec3; 3],
    pub uv: [Vec2; 3],
    pub layer: usize,
    pub team: bool,
}
pub struct Models {
    pub meshes: [Vec<Triangle>; NAMES.len()],
    pub gpu: Option<Gpu>,
}
impl Models {
    pub fn load() -> Self {
        let library = Library::open();
        let mut layers = vec![image::RgbaImage::from_pixel(
            256,
            256,
            image::Rgba([255; 4]),
        )];
        // Layers 1..7 are ground materials, shared with island.wgsl. Terrain
        // TGAs may use alpha for blend masks. The terrain itself is opaque.
        for name in [
            "TXGras01a",
            "TMSand03a",
            "TMRock01a",
            "TMCrops01a",
            "TMDirt05a",
            "TMSnow02a",
            "TLSand02a",
        ] {
            let mut layer = library
                .read(&format!("{name}.tga"))
                .and_then(|bytes| {
                    image::load_from_memory_with_format(&bytes, image::ImageFormat::Tga).ok()
                })
                .map(|im| {
                    im.resize_exact(256, 256, image::imageops::FilterType::Triangle)
                        .to_rgba8()
                })
                .unwrap_or_else(|| {
                    eprintln!("Missing terrain {name}");
                    layers[0].clone()
                });
            for pixel in layer.pixels_mut() {
                pixel[3] = 255;
            }
            layers.push(layer);
        }
        let mut ids = HashMap::new();
        let meshes = NAMES.map(|name| {
            let mut faces = vec![];
            let Some(model) = library
                .read(&format!("{name}.W3D"))
                .and_then(|bytes| static_model(&bytes))
            else {
                return faces;
            };
            let lod = model.hlods.first().and_then(|h| h.lods.first());
            let mut lo = Vec3::splat(f32::INFINITY);
            let mut hi = -lo;
            for mesh in model.meshes {
                let part = mesh.header.mesh_name.to_ascii_uppercase();
                if part.contains("PROPELLER")
                    || part.contains("MUZZLE")
                    || part.contains("SHADOW")
                    || part.contains("HEADLIGHT")
                {
                    continue;
                }
                let team = part.contains("HOUSECOLOR");
                let mut transform = Mat4::IDENTITY;
                if let Some(h) = model.hierarchies.first()
                    && let Some(obj) = lod.and_then(|l| {
                        l.models.iter().find(|m| {
                            m.name
                                .rsplit('.')
                                .next()
                                .is_some_and(|n| n.eq_ignore_ascii_case(&part))
                        })
                    })
                {
                    let mut i = obj.bone_index as usize;
                    for _ in 0..h.num_pivots() {
                        transform = h.get_base_transform(i) * transform;
                        let Some(parent) = h.get_parent_index(i) else {
                            break;
                        };
                        i = parent;
                    }
                }
                let stage = mesh
                    .material_passes
                    .first()
                    .and_then(|p| p.texture_stages.first());
                let coords = stage.map_or(&mesh.tex_coords, |s| &s.tex_coords);
                let textures: Vec<_> = mesh
                    .textures
                    .iter()
                    .map(|t| {
                        let base = t
                            .name
                            .split('.')
                            .next()
                            .unwrap_or_default()
                            .to_ascii_lowercase();
                        *ids.entry(base.clone()).or_insert_with(|| {
                            for (ext, fmt) in [
                                ("dds", image::ImageFormat::Dds),
                                ("tga", image::ImageFormat::Tga),
                            ] {
                                if let Some(buf) = library.read(&format!("{base}.{ext}"))
                                    && let Ok(img) = image::load_from_memory_with_format(&buf, fmt)
                                {
                                    layers.push(
                                        img.resize_exact(
                                            256,
                                            256,
                                            image::imageops::FilterType::Triangle,
                                        )
                                        .to_rgba8(),
                                    );
                                    return layers.len() - 1;
                                }
                            }
                            0
                        })
                    })
                    .collect();
                for (k, tri) in mesh.triangles.iter().enumerate() {
                    if tri.iter().any(|&i| i as usize >= mesh.vertices.len()) {
                        continue;
                    }
                    let pos = tri.map(|i| transform.transform_point3(mesh.vertices[i as usize]));
                    for v in pos {
                        lo = lo.min(v);
                        hi = hi.max(v)
                    }
                    let uv = tri.map(|i| coords.get(i as usize).copied().unwrap_or_default());
                    let index = stage
                        .and_then(|s| s.texture_ids.get(k).or(s.texture_ids.first()))
                        .copied()
                        .unwrap_or(0);
                    let layer = textures.get(index as usize).copied().unwrap_or_default();
                    faces.push(Triangle {
                        pos,
                        uv,
                        layer,
                        team,
                    });
                }
            }
            let size = (hi - lo).max_element();
            if !size.is_finite() || size <= 0. {
                return vec![];
            }
            let origin = ((hi + lo) * 0.5).with_z(lo.z);
            for f in &mut faces {
                f.pos = f.pos.map(|p| (p - origin) / size)
            }
            eprintln!(
                "{name} {} triangles, {} textured",
                faces.len(),
                faces.iter().filter(|f| f.layer != 0).count()
            );
            faces
        });
        let gpu = pollster::block_on(Gpu::new(&layers));
        Self { meshes, gpu }
    }
}
