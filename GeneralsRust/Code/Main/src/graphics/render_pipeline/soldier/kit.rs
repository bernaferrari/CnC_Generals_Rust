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

/// Colours of one trade. Slightly lifted from life so that a man reads against his ground.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Dye {
    /// Shirt, trousers and what the arms show: a sleeve or bare skin.
    cloth: Rgb,
    legs: Rgb,
    arms: Rgb,
    /// Outer layer over the shirt.
    cloth2: Rgb,
    armor: Rgb,
    web: Rgb,
    glove: Rgb,
    head: Rgb,
    scarf: Rgb,
    pack: Rgb,
    skin: Rgb,
    glass: Rgb,
}

type Rgb = [u8; 3];
const FAIR: Rgb = [204, 152, 116];
const EAST: Rgb = [208, 162, 122];
const DARK: Rgb = [150, 102, 72];
const TAN: Rgb = [168, 116, 82];
const LENS: Rgb = [44, 78, 96];

/// The plain uniform of each side. Every trade starts from one and departs from it.
const USA: Dye = Dye {
    cloth: [156, 144, 108], legs: [146, 134, 100], arms: [156, 144, 108], cloth2: [136, 126, 92], armor: [104, 114, 84], web: [162, 144, 102],
    glove: [70, 68, 60], head: [142, 146, 106], scarf: [184, 170, 132], pack: [122, 116, 82], skin: FAIR, glass: LENS,
};
const CHINA: Dye = Dye {
    cloth: [122, 146, 84], legs: [108, 130, 76], arms: [122, 146, 84], cloth2: [104, 124, 72], armor: [82, 100, 62], web: [160, 138, 88],
    glove: [58, 56, 48], head: [112, 134, 74], scarf: [150, 150, 100], pack: [106, 114, 72], skin: EAST, glass: LENS,
};
const GLA: Dye = Dye {
    cloth: [172, 142, 104], legs: [104, 98, 92], arms: [172, 142, 104], cloth2: [96, 102, 114], armor: [134, 104, 72], web: [112, 84, 56],
    glove: TAN, head: [136, 116, 86], scarf: [196, 178, 140], pack: [138, 106, 70], skin: TAN, glass: LENS,
};

impl Outfit {
    /// None for animals and anything that is not a man on foot.
    pub(in crate::graphics) fn of(container: &str) -> Option<Self> {
        use Hold::*;
        let name = container.to_ascii_uppercase();
        let has = |keys: &[&str]| keys.iter().any(|k| name.starts_with(k));
        let make = |heads, gear, weapon, hold, dye| Self { heads, gear, weapon, load: None, hold, dye };
        // ---- America: clean kit, hard edges, tan and olive.
        Some(if has(&["AIRNGR"]) {
            make(&["helmet"], &["vest", "pack"], "carbine", Rifle, USA)
        } else if has(&["NITHNT"]) {
            make(&["headset"], &["vest", "rockets"], "javelin", Shoulder, Dye {
                cloth: [118, 128, 92], arms: [118, 128, 92], legs: [152, 138, 104], armor: [150, 134, 98], head: [118, 128, 92], ..USA })
        } else if has(&["AIPFDR"]) {
            make(&["leaves"], &["ghillie"], "sniper", Rifle, Dye {
                cloth: [84, 98, 62], legs: [92, 100, 66], arms: [84, 98, 62], head: [88, 110, 58], scarf: [146, 150, 86], pack: [112, 98, 62], ..USA })
        } else if has(&["AIHERO"]) {
            // No sleeves, no helmet, no worries.
            make(&["bandana"], &["belts"], "carbine", Rifle, Dye {
                cloth: [50, 52, 54], arms: FAIR, legs: [98, 108, 78], web: [84, 68, 50], ..USA })
        } else if has(&["AIRPLT"]) {
            make(&["flight"], &["harness"], "pistol", Pistol, Dye {
                cloth: [96, 116, 86], arms: [96, 116, 86], legs: [96, 116, 86], head: [226, 226, 218], web: [206, 112, 44], glass: [34, 38, 46], ..USA })
        } else if has(&["AITECH"]) {
            let suit = [228, 190, 58];
            make(&["hazmat"], &["tanks"], "pistol", Empty, Dye {
                cloth: suit, arms: suit, legs: suit, head: suit, glove: [52, 56, 60], web: [70, 72, 70], glass: [86, 142, 160], ..USA })
        } else if has(&["AISSRV"]) {
            make(&["shades"], &["suit"], "pistol", Pistol, Dye {
                cloth: [40, 42, 50], arms: [40, 42, 50], legs: [36, 38, 46], cloth2: [44, 46, 55], scarf: [232, 230, 224], glove: FAIR, ..USA })
        } else if has(&["AICIA", "NIAGNT"]) {
            make(&["shades"], &["coat"], "pistol", Pistol, Dye {
                cloth: [184, 158, 116], arms: [184, 158, 116], legs: [60, 60, 66], cloth2: [184, 158, 116], scarf: [166, 140, 100], web: [116, 86, 58], glove: FAIR, ..USA })
        } else if has(&["AIOFCR"]) {
            make(&["peaked"], &["suit", "harness"], "pistol", Pistol, Dye {
                cloth: [128, 124, 92], cloth2: [128, 124, 92], legs: [168, 154, 118], scarf: [206, 196, 160], head: [120, 118, 86], glove: FAIR, ..USA })
        } else if has(&["CIUNSL"]) {
            make(&["helmet"], &["vest"], "carbine", Rifle, Dye {
                head: [92, 156, 214], armor: [92, 146, 200], cloth: [186, 178, 152], arms: [186, 178, 152], legs: [164, 156, 130], ..USA })
        // ---- China: heavy, padded, moss green and brass.
        } else if has(&["NIMSST"]) {
            make(&["ushanka"], &["rig", "rockets"], "launcher", Shoulder, Dye {
                cloth: [112, 104, 74], arms: [112, 104, 74], head: [104, 80, 58], scarf: [150, 118, 84], ..CHINA })
        } else if has(&["NICNSCI"]) {
            make(&["welder"], &["vest", "drum"], "minigun", Heavy, Dye {
                cloth: [84, 100, 66], arms: [84, 100, 66], armor: [98, 104, 96], head: [82, 92, 74], glass: [232, 168, 62], ..CHINA })
        } else if has(&["NIHACKER"]) {
            make(&["peaked"], &["suit"], "pistol", Pistol, Dye {
                cloth: [52, 62, 58], arms: [44, 52, 50], legs: [40, 46, 46], cloth2: [44, 52, 50], head: [44, 52, 50], scarf: [130, 36, 36], ..CHINA })
        } else if has(&["NIOFCR"]) {
            make(&["peaked"], &["coat"], "pistol", Pistol, Dye {
                cloth2: [116, 134, 80], head: [106, 124, 72], scarf: [178, 44, 38], legs: [84, 98, 62], ..CHINA })
        } else if has(&["NICNSC"]) {
            make(&["round"], &["rig", "pack"], "ak", Rifle, CHINA)
        } else if has(&["NIHERO"]) {
            // Black silk and a red sash.
            make(&["tail"], &["sash"], "pistol", Empty, Dye {
                cloth: [44, 42, 50], arms: [44, 42, 50], legs: [38, 36, 44], scarf: [196, 40, 50], glove: EAST, web: [60, 48, 46], ..CHINA })
        } else if has(&["NIHCKR", "NIHACK"]) {
            make(&["headset", "shades"], &["terminal"], "pistol", Empty, Dye {
                cloth: [70, 84, 104], arms: [70, 84, 104], legs: [120, 108, 82], head: [178, 60, 46], pack: [64, 66, 70], glove: EAST, glass: [96, 232, 214], ..CHINA })
        } else if has(&["NIAMB"]) {
            make(&["bare"], &["suit"], "pistol", Empty, Dye {
                cloth: [74, 66, 62], arms: [74, 66, 62], legs: [66, 58, 56], cloth2: [74, 66, 62], scarf: [232, 230, 224], glove: EAST, ..CHINA })
        // ---- GLA: whatever was at hand.
        } else if has(&["UIHERO"]) {
            make(&["hood"], &["cape"], "sniper", Rifle, Dye {
                cloth: [118, 96, 74], arms: [118, 96, 74], legs: [86, 74, 64], head: [186, 160, 118], scarf: [186, 160, 118], ..GLA })
        } else if has(&["UITUNF"]) && !name.contains("TOX") {
            make(&["turban"], &["rig", "rockets"], "rpg", Shoulder, Dye {
                cloth: [150, 78, 56], arms: [150, 78, 56], legs: [150, 128, 96], scarf: [214, 198, 164], armor: [96, 104, 70], ..GLA })
        } else if has(&["UISMSD"]) {
            make(&["pakol"], &["jacket", "rockets"], "launcher", Shoulder, Dye {
                cloth: [98, 104, 78], arms: [98, 104, 78], cloth2: [104, 108, 82], head: [146, 122, 92], scarf: [164, 140, 106], ..GLA })
        } else if has(&["UITRST"]) {
            make(&["ski", "bandana"], &["bomb"], "pistol", Empty, Dye {
                cloth: [222, 212, 188], arms: [222, 212, 188], legs: [74, 82, 104], head: [48, 46, 46], ..GLA })
        } else if has(&["UIWRKR"]) {
            Self { load: Some("crate"), ..make(&["veil", "bare", "pakol"], &["apron"], "tool", Tool, Dye {
                cloth: [198, 184, 156], arms: TAN, legs: [120, 100, 80], armor: [136, 96, 62], scarf: [206, 188, 150], ..GLA }) }
        } else if has(&["UIRGRDTOX", "UITUNFTOX"]) {
            let suit = [142, 156, 70];
            let dye = Dye { cloth: suit, arms: suit, legs: [96, 108, 62], cloth2: suit, scarf: [186, 196, 98], glove: [58, 60, 46], glass: [170, 232, 96], ..GLA };
            if has(&["UITUNF"]) { make(&["mask"], &["rig", "rockets"], "rpg", Shoulder, dye) } else { make(&["mask"], &["rig", "tanks"], "ak", Rifle, dye) }
        } else if has(&["UIHJCK"]) {
            make(&["goggles"], &["jacket", "satchel"], "pistol", Pistol, Dye {
                cloth: [70, 60, 54], arms: [96, 66, 46], cloth2: [96, 66, 46], legs: [62, 66, 78], head: [74, 62, 54], scarf: [188, 60, 44], glass: [238, 176, 66], ..GLA })
        } else if has(&["UISABOT"]) {
            make(&["ski"], &["satchel", "bouncer"], "pistol", Pistol, Dye {
                cloth: [58, 62, 72], arms: [58, 62, 72], legs: [50, 54, 62], head: [44, 46, 54], armor: [70, 74, 84], glove: [40, 40, 44], ..GLA })
        } else if has(&["UIMOB02", "UIMOB04"]) {
            make(&["bare", "bandana", "turban"], &[], "tool", Tool, Dye {
                cloth: [190, 88, 54], arms: TAN, legs: [82, 92, 116], ..GLA })
        } else if has(&["UIMOB03", "UIMOB05"]) {
            make(&["bandana", "ski", "bare"], &["jacket"], "ak", Rifle, Dye {
                cloth: [214, 204, 180], cloth2: [82, 106, 98], arms: [82, 106, 98], legs: [116, 100, 80], ..GLA })
        } else if has(&["UIMOB"]) {
            make(&["bare", "pakol", "bandana"], &["satchel"], "pistol", Pistol, Dye {
                cloth: [86, 122, 142], arms: TAN, legs: [142, 124, 94], ..GLA })
        } else if has(&["UIPART", "UIPRT"]) {
            make(&["pakol", "bare", "ski"], &["coat"], "ak", Rifle, Dye {
                cloth2: [104, 88, 70], arms: [104, 88, 70], legs: [80, 80, 76], ..GLA })
        } else if has(&["UIRGRD"]) {
            make(&["turban", "bandana", "goggles"], &["rig"], "ak", Rifle, Dye { head: [120, 100, 74], ..GLA })
        // ---- Everyone else, unarmed.
        } else if has(&["CIEFMR"]) {
            make(&["hard"], &["harness"], "tool", Empty, Dye {
                cloth: [84, 108, 142], arms: [84, 108, 142], legs: [74, 90, 118], web: [240, 134, 44], head: [240, 200, 62], glove: FAIR, ..USA })
        } else if has(&["CIUFRM"]) {
            make(&["hard", "cap"], &["apron"], "tool", Empty, Dye {
                cloth: [120, 132, 140], arms: [120, 132, 140], legs: [92, 102, 112], armor: [96, 88, 74], head: [206, 72, 52], glove: EAST, ..CHINA })
        } else if has(&["CIUMC3", "CIUC", "CIAFEM", "CINFCIV"]) {
            let fair = has(&["CIAFEM", "CINFCIV"]);
            let dress = if has(&["CIUMC3"]) { [92, 82, 128] } else if fair { [188, 84, 92] } else { [64, 124, 128] };
            make(if fair { &["long", "tail"] } else { &["veil"] }, &["coat"], "tool", Empty, Dye {
                cloth: dress, cloth2: dress, arms: dress, legs: [82, 72, 72], web: dress, scarf: if fair { dress } else { [214, 190, 150] },
                skin: if fair { FAIR } else { DARK }, glove: if fair { FAIR } else { DARK }, ..GLA })
        } else if has(&["CIUMC", "CISCIV", "CISTV"]) {
            let shirt = if has(&["CIUMC"]) { [218, 206, 178] } else if has(&["CISTV"]) { [202, 146, 60] } else { [118, 148, 92] };
            make(&["bare", "pakol", "turban"], &["jacket"], "tool", Empty, Dye {
                cloth: shirt, arms: DARK, cloth2: shirt, legs: [112, 98, 82], skin: DARK, glove: DARK, ..GLA })
        } else if has(&["CIAMAN", "CINMCIV", "CIHMLSS"]) {
            let shirt = if has(&["CIAMAN"]) { [72, 116, 170] } else if has(&["CINM"]) { [170, 66, 58] } else { [112, 106, 92] };
            make(&["bare", "cap"], if has(&["CIHM"]) { &["coat"] } else { &[] }, "tool", Empty, Dye {
                cloth: shirt, arms: if has(&["CIAMAN"]) { FAIR } else { shirt }, cloth2: shirt, legs: [78, 88, 112], glove: FAIR, head: shirt, ..USA })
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

    fn tint(&self, material: &str) -> Rgb {
        let d = &self.dye;
        match material {
            "steel" => [74, 79, 86],
            "grip" => [37, 40, 44],
            "hair" => [44, 34, 28],
            "boot" => [66, 52, 42],
            "bomb" => [196, 64, 40],
            "glass" => d.glass,
            "skin" => d.skin,
            "cloth" => d.cloth,
            "legs" => d.legs,
            "arms" => d.arms,
            "cloth2" => d.cloth2,
            "armor" => d.armor,
            "web" => d.web,
            "glove" => d.glove,
            "head" => d.head,
            "scarf" => d.scarf,
            _ => d.pack,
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
        let mut materials: Vec<&str> = head["materials"].as_array()?.iter().filter_map(Value::as_str).collect();
        materials.extend(["legs", "arms"]);
        let index = |v: &Value| v.as_u64().map(|n| n as usize);
        let mut mesh = W3DMesh::new(source.name.clone());
        mesh.vertices_in_render_space = true;
        mesh.source_attributes = source.source_attributes;
        let mut influences = Vec::new();
        for piece in head["pieces"].as_array()? {
            let joint = index(&piece["joint"])?;
            let Some(slot) = self.slot(piece["kit"].as_str()?, joint) else { continue };
            let material = match (piece["material"].as_str()?, piece["kit"] == "body", joint) {
                ("cloth", true, 0 | 9..=14) => "legs",
                ("cloth", true, 3..=8) => "arms",
                (m, ..) => m,
            };
            let column = materials.iter().position(|m| material == *m)?;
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
    let mut looks: Vec<(&str, Outfit)> = Vec::new();
    for name in ["AIRNGR_SKN", "AIHERO_SKN", "NITHNT_SKN", "AIPFDR_SKN", "AIRPLT_SKN", "AITECH_SKN", "AISSRV_SKN", "AICIAOFF_SKN",
        "AIOFCR_SKN", "CIUNSL_SKN", "NICNSC_SKN", "NICNSCI_SKN", "NIMSST_SKN", "NIHERO_SKN", "NIHCKR_SKN", "NIHACKER", "NIOFCR_SKN",
        "NIAMBSDR_SKN", "UIRGRD_SKN", "UIRGRDTOX_SKN", "UITUNF_SKN", "UITUNFTOX_SKN", "UISMSD_SKN", "UITRST_SKN", "UIWRKR_SKN", "UIHERO_SKN",
        "UIHJCK_SKN", "UISABOTR_SKN", "UIMOB01_SKN", "UIMOB04_SKN", "UIMOB03_SKN", "UIPART_SKN", "CIEFMR1_SKN", "CIUFRM1_SKN", "CIUMC01_SKN",
        "CIUC01_SKN", "CIUMC3S_SKN", "CIAMAN01_SKN", "CINMCIV01_SKN", "CIHMLSS01_SKN", "CISTV01_SKN", "CISCIV02_SKN"] {
        source.container_name = name.into();
        let outfit = Outfit::of(name).unwrap();
        // Nobody shares a look with another trade, nor merely a colour swap among the armed.
        for (other, look) in &looks {
            assert_ne!(*look, outfit, "{name} {other}");
            assert!(name.starts_with("CI") || other.starts_with("CI") || (look.heads, look.gear, look.weapon) != (outfit.heads, outfit.gear, outfit.weapon), "{name} {other}");
        }
        looks.push((name, outfit));
        let (near, far, pixels) = outfit.dress(&source, [200, 20, 20, 255]).unwrap();
        assert_eq!(pixels.len(), 18 * SHADES * 4);
        assert!((1500..14000).contains(&(near.indices.len() / 3)), "{name}");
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
