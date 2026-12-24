//! Soldiers' shared body and wardrobe, sculpted by Tools/field_models/soldier.py.
//! Every retail infantry skin becomes one outfit on the same sixteen joints.
use crate::assets::models::{W3DMesh, W3DVertex};
use serde_json::Value;
use ww3d_core::w3d_format::W3dVertInfStruct;

const NEAR: &[u8] = include_bytes!("../../../../../Tools/field_models/soldier.bin");
const FAR: &[u8] = include_bytes!("../../../../../Tools/field_models/soldier-distant.bin");
/// Rows of the palette strip: baked occlusion runs from cool shade to full colour.
pub(in crate::graphics) const SHADES: usize = 8;
pub(super) const JOINTS: usize = 16;

/// How the hands hold what they carry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::graphics) enum Hold {
    Rifle,
    /// Fired from the hip.
    Heavy,
    /// Tube on the right shoulder.
    Shoulder,
    Pistol,
    Tool,
    Empty,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::graphics) struct Outfit {
    /// Heads share the mesh. Each man shows one, picked by his identity.
    pub heads: &'static [&'static str],
    gear: &'static [&'static str],
    weapon: &'static str,
    /// Shown only while carrying (a worker's crate).
    pub load: Option<&'static str>,
    pub hold: Hold,
    dye: Dye,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Dye { Usa, Commando, Suit, China, Lotus, Gla, Toxin, Worker }

impl Outfit {
    /// None for civilians, animals and anything that is not infantry of a side.
    pub(in crate::graphics) fn of(container: &str) -> Option<Self> {
        use Dye::*;
        use Hold::*;
        let name = container.to_ascii_uppercase();
        let has = |keys: &[&str]| keys.iter().any(|k| name.starts_with(k));
        let make = |heads, gear, weapon, hold, dye| Self { heads, gear, weapon, load: None, hold, dye };
        Some(if has(&["AIRNGR"]) {
            make(&["helmet"], &["vest", "pack"], "carbine", Rifle, Usa)
        } else if has(&["AIHERO"]) {
            make(&["bandana"], &["vest"], "carbine", Rifle, Commando)
        } else if has(&["NITHNT"]) {
            make(&["helmet"], &["vest", "heavy"], "launcher", Shoulder, Usa)
        } else if has(&["AIPFDR"]) {
            make(&["hood"], &["vest"], "sniper", Rifle, Commando)
        } else if has(&["AITECH"]) {
            make(&["mask"], &["jacket", "pack"], "pistol", Empty, Usa)
        } else if has(&["AISSRV", "AICIA", "NIAMB", "NIAGNT"]) {
            make(&["bare"], &["jacket"], "pistol", Pistol, Suit)
        } else if has(&["AIRPLT", "AIOFCR"]) {
            make(&["cap"], &["jacket"], "pistol", Pistol, Usa)
        } else if has(&["NIHERO"]) {
            make(&["long"], &["jacket"], "pistol", Empty, Lotus)
        } else if has(&["NIHCKR", "NIHACK"]) {
            make(&["cap", "bare"], &["jacket", "pack"], "pistol", Empty, China)
        } else if has(&["NIMSST"]) {
            make(&["round"], &["rig", "heavy"], "launcher", Shoulder, China)
        } else if has(&["NICNSCI"]) {
            make(&["round"], &["vest", "heavy"], "minigun", Heavy, China)
        } else if has(&["NIOFCR"]) {
            make(&["cap"], &["jacket"], "pistol", Pistol, China)
        } else if has(&["NICNSC"]) {
            make(&["round"], &["rig", "pack"], "ak", Rifle, China)
        } else if has(&["UIHERO"]) {
            make(&["hood"], &["jacket"], "sniper", Rifle, Gla)
        } else if has(&["UITUNF", "UISMSD"]) {
            make(&["turban", "bandana"], &["rig"], "launcher", Shoulder, Gla)
        } else if has(&["UITRST"]) {
            make(&["bandana", "bare"], &["jacket", "bomb"], "pistol", Empty, Gla)
        } else if has(&["UIWRKR"]) {
            Self { load: Some("crate"), ..make(&["bare", "turban"], &["jacket"], "tool", Tool, Worker) }
        } else if has(&["UIRGRDTOX"]) {
            make(&["mask"], &["rig", "jacket"], "ak", Rifle, Toxin)
        } else if has(&["UIMOB02", "UIMOB04"]) {
            make(&["bare", "bandana", "turban"], &["jacket"], "tool", Tool, Gla)
        } else if has(&["UIRGRD", "UIPART", "UIPRT", "UIMOB"]) {
            make(&["turban", "bandana", "bare"], &["rig"], "ak", Rifle, Gla)
        } else if has(&["UIHJCK", "UISABOT"]) {
            make(&["hood"], &["jacket", "pack"], "pistol", Pistol, Gla)
        } else {
            return None;
        })
    }

    pub(super) fn slots(&self) -> usize {
        JOINTS + self.heads.len() + usize::from(self.load.is_some())
    }

    /// Palette slot of a kit, or None when this outfit does not wear it.
    fn slot(&self, kit: &str, joint: usize) -> Option<usize> {
        if let Some(i) = self.heads.iter().position(|k| *k == kit) {
            return Some(JOINTS + i);
        }
        if self.load == Some(kit) {
            return Some(JOINTS + self.heads.len());
        }
        (kit == "body" || self.gear.contains(&kit) || (kit == self.weapon && self.hold != Hold::Empty))
            .then_some(joint)
    }

    fn tint(&self, material: &str) -> [u8; 3] {
        let base = match material {
            "steel" => [74, 79, 86],
            "grip" => [37, 40, 44],
            "glass" => [44, 78, 96],
            "skin" => match self.dye {
                Dye::China | Dye::Lotus => [208, 162, 122],
                Dye::Gla | Dye::Toxin | Dye::Worker => [168, 116, 82],
                _ => [204, 152, 116],
            },
            "hair" => [44, 34, 28],
            "boot" => [66, 52, 42],
            "bomb" => [196, 64, 40],
            _ => [0; 3],
        };
        if base != [0; 3] {
            return base;
        }
        // Slightly lifted from life so that a man reads against his ground.
        let [cloth, cloth2, armor, web, glove, head, scarf, pack] = match self.dye {
            Dye::Usa => [[152, 140, 104], [136, 126, 92], [104, 114, 84], [162, 144, 102], [70, 68, 60], [142, 146, 106], [184, 170, 132], [122, 116, 82]],
            Dye::Commando => [[92, 102, 82], [74, 84, 68], [62, 68, 58], [134, 122, 86], [48, 48, 46], [82, 96, 66], [120, 116, 88], [84, 88, 64]],
            Dye::Suit => [[54, 58, 68], [44, 47, 56], [50, 54, 62], [60, 60, 66], [186, 140, 108], [44, 47, 56], [60, 60, 66], [50, 50, 56]],
            Dye::China => [[126, 146, 86], [104, 124, 72], [82, 100, 62], [160, 138, 88], [58, 56, 48], [112, 134, 74], [150, 150, 100], [106, 114, 72]],
            Dye::Lotus => [[52, 52, 60], [110, 38, 44], [48, 48, 56], [88, 70, 60], [44, 42, 46], [52, 52, 60], [140, 50, 52], [58, 54, 58]],
            Dye::Gla => [[166, 136, 100], [96, 102, 114], [134, 104, 72], [112, 84, 56], [156, 112, 80], [136, 116, 86], [192, 174, 136], [138, 106, 70]],
            Dye::Toxin => [[146, 150, 82], [96, 116, 70], [98, 110, 66], [96, 82, 58], [58, 60, 46], [120, 134, 72], [178, 186, 104], [104, 112, 66]],
            Dye::Worker => [[176, 156, 128], [126, 100, 78], [134, 104, 72], [112, 84, 56], [168, 116, 82], [136, 116, 86], [210, 190, 150], [172, 128, 78]],
        };
        match material {
            "cloth" => cloth,
            "cloth2" => cloth2,
            "armor" => armor,
            "web" => web,
            "glove" => glove,
            "head" => head,
            "scarf" => scarf,
            _ => pack,
        }
    }

    fn palette(&self, materials: &[&str], livery: [u8; 4]) -> Vec<u8> {
        let mut pixels = Vec::with_capacity(materials.len() * SHADES * 4);
        for row in 0..SHADES {
            let k = row as f32 / (SHADES - 1) as f32;
            for material in materials {
                let [r, g, b] = if *material == "band" { [livery[0], livery[1], livery[2]] } else { self.tint(material) };
                // Shade cools as sky light replaces the sun.
                for (c, deep) in [(r, 0.34), (g, 0.37), (b, 0.46)] {
                    pixels.push((c as f32 * (deep + (1.04 - deep) * k)).round().min(255.) as u8);
                }
                pixels.push(255);
            }
        }
        pixels
    }

    /// Near and distant skins with the palette strip (`SHADES` rows).
    pub(in crate::graphics) fn dress(&self, source: &W3DMesh, livery: [u8; 4]) -> Option<(W3DMesh, W3DMesh, Vec<u8>)> {
        let (near, pixels) = self.sew(NEAR, source, livery)?;
        let (far, _) = self.sew(FAR, source, livery)?;
        Some((near, far, pixels))
    }

    fn sew(&self, bytes: &[u8], source: &W3DMesh, livery: [u8; 4]) -> Option<(W3DMesh, Vec<u8>)> {
        let word = |i: usize| Some(u32::from_le_bytes(bytes.get(i..i + 4)?.try_into().ok()?));
        if bytes.get(..4)? != b"SLDR" {
            return None;
        }
        let start = 8 + word(4)? as usize;
        let head: Value = serde_json::from_slice(bytes.get(8..start)?).ok()?;
        let materials: Vec<&str> = head["materials"].as_array()?.iter().filter_map(Value::as_str).collect();
        let index = |v: &Value| v.as_u64().map(|n| n as usize);
        let mut mesh = W3DMesh::new(source.name.clone());
        mesh.vertices_in_render_space = true;
        mesh.source_attributes = source.source_attributes;
        let mut influences = Vec::new();
        for piece in head["pieces"].as_array()? {
            let joint = index(&piece["joint"])?;
            let Some(slot) = self.slot(piece["kit"].as_str()?, joint) else { continue };
            let column = materials.iter().position(|m| piece["material"] == **m)?;
            let u = (column as f32 + 0.5) / materials.len() as f32;
            let base = mesh.vertices.len() as u32;
            let (from, count) = (index(&piece["vertices"][0])?, index(&piece["vertices"][1])?);
            for v in bytes.get(start + from..)?.get(..count * 28)?.chunks_exact(28) {
                let f = |i: usize| f32::from_le_bytes([v[i * 4], v[i * 4 + 1], v[i * 4 + 2], v[i * 4 + 3]]);
                let shade = f32::from(v[24]) / 255.;
                // The sculpture is Z up. Render space swaps the last two axes.
                mesh.vertices.push(W3DVertex {
                    position: [f(0), f(2), f(1)],
                    normal: [f(3), f(5), f(4)],
                    uv: [u, (0.5 + shade * (SHADES - 1) as f32) / SHADES as f32],
                    color: [1.; 4],
                });
                influences.push(W3dVertInfStruct { bone_idx: slot as u16, pad: [0; 6] });
            }
            let (from, count) = (index(&piece["indices"][0])?, index(&piece["indices"][1])?);
            for t in bytes.get(start + from..)?.get(..count * 2)?.chunks_exact(6) {
                for i in [0, 4, 2] {
                    mesh.indices.push(base + u32::from(u16::from_le_bytes([t[i], t[i + 1]])));
                }
            }
        }
        mesh.vertex_influences = Some(influences);
        (!mesh.indices.is_empty()).then(|| (mesh, self.palette(&materials, livery)))
    }
}

#[test]
fn every_outfit_is_sewn_from_complete_parts_within_its_palette() {
    let mut source = W3DMesh::new("SKIN".into());
    for name in ["AIRNGR_SKN", "AIHERO_SKN", "NITHNT_SKN", "AIPFDR_SKN", "NICNSC_SKN", "NICNSCI_SKN",
        "NIMSST_SKN", "UIRGRD_SKN", "UIRGRDTOX_SKN", "UITUNF_SKN", "UITRST_SKN", "UIWRKR_SKN", "UIMOB04_SKN"] {
        source.container_name = name.into();
        let outfit = Outfit::of(name).unwrap();
        let (near, far, pixels) = outfit.dress(&source, [200, 20, 20, 255]).unwrap();
        assert_eq!(pixels.len(), 16 * SHADES * 4);
        assert!((1500..12000).contains(&(near.indices.len() / 3)), "{name}");
        assert!(far.indices.len() * 2 < near.indices.len(), "{name}");
        for mesh in [&near, &far] {
            assert!(mesh.indices.iter().all(|&i| (i as usize) < mesh.vertices.len()));
            let joints = mesh.vertex_influences.as_ref().unwrap();
            assert_eq!(joints.len(), mesh.vertices.len());
            assert!(joints.iter().all(|j| (j.bone_idx as usize) < outfit.slots()));
        }
        // Elbows and knees exist whatever the retail skeleton had.
        for joint in 0..15 {
            assert!(near.vertex_influences.as_ref().unwrap().iter().any(|j| j.bone_idx == joint), "{name} {joint}");
        }
    }
    assert!(Outfit::of("CIVMAN_SKN").is_none());
    assert!(Outfit::of("AVTANK").is_none());
}
