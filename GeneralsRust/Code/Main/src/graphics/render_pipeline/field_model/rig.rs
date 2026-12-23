//! Map the Blender kit onto both short and articulated infantry skeletons.
//! Work is performed at mesh admission. No bone-name lookups during playback.
use super::*;
use crate::assets::models::W3dHierarchy;

pub(super) struct Rig {
    joints: [usize; 14],
    forearms: [Option<usize>; 2],
    calves: [Option<usize>; 2],
    body: Vec<bool>,
    faction: u8,
    heavy: bool,
    scout: bool,
}

impl Rig {
    pub(super) fn fit(source: &W3DMesh, tree: &W3dHierarchy) -> Option<Self> {
        let name = source.container_name.to_ascii_uppercase();
        // Civilian actors, separate props and non-human rigs keep their source meshes.
        if !["AI", "NI", "UI"].iter().any(|s| name.starts_with(*s)) {
            return None;
        }
        let bones = &tree.pivots;
        if bones.len() > 256 {
            return None;
        }
        let joint = |suffix| tree.joint_ending_in(suffix);
        let [left, right, hip, head] = tree.infantry_contact_indices()?;
        let chest = joint(" SPINE1")?;
        let joints = [
            0,
            0,
            hip,
            chest,
            head,
            joint(" L UPPERA")?,
            joint(" L HAND")?,
            joint(" R UPPERA")?,
            joint(" R HAND")?,
            0,
            joint(" L THIGH")?,
            left,
            joint(" R THIGH")?,
            right,
        ];
        let mut used = vec![false; bones.len()];
        for j in source.vertex_influences.as_ref()? {
            *used.get_mut(j.bone_idx as usize)? = true;
        }
        if ![3, 4, 5, 7, 10, 11, 12, 13]
            .iter()
            .all(|&i| used[joints[i]])
        {
            return None;
        }
        let mut body = vec![false; bones.len()];
        for &i in &joints {
            let mut n = i;
            while !body[n] {
                body[n] = true;
                let parent = bones[n].parent_idx as usize;
                if parent == u32::MAX as usize {
                    break;
                }
                if parent >= n {
                    return None;
                }
                n = parent;
            }
        }
        for (i, bone) in bones.iter().enumerate() {
            body[i] |= bone.name_ends_with(" TOE0") || bone.name_ends_with(" HEADNUB");
        }
        let heavy = ["STNG", "THNT", "TUNF", "MSST", "SMSD"]
            .iter()
            .any(|s| name.contains(s));
        let scout = ["HERO", "PFDR", "SABOT", "HJCK"]
            .iter()
            .any(|s| name.contains(s));
        Some(Self {
            joints,
            forearms: [joint(" L FOREAR"), joint(" R FOREAR")],
            calves: [joint(" L CALF"), joint(" R CALF")],
            body,
            faction: name.as_bytes()[0],
            heavy,
            scout,
        })
    }

    pub(super) fn tint(&self, material: &str) -> Option<[u8; 4]> {
        let [r, g, b] = match (self.faction, material) {
            (_, "shell" | "fatigues") if self.scout => [70, 86, 77],
            (_, "shell") if self.heavy => [220, 161, 69],
            (_, "steel") if self.heavy => [34, 43, 52],
            (_, "armor") if self.heavy => [56, 69, 88],
            (_, "knees") if self.heavy => [123, 92, 56],
            (b'N', "fatigues") => [121, 133, 78],
            (b'N', "shell") => [85, 99, 62],
            (b'U', "fatigues") => [133, 96, 68],
            (b'U', "shell") => [193, 163, 111],
            (b'U', "armor") => [65, 70, 81],
            (_, "web") if self.heavy => [204, 170, 87],
            _ => return None,
        };
        Some([r, g, b, 255])
    }

    pub(super) fn part(
        &self,
        joint: usize,
        material: &str,
        mut p: [f32; 3],
        forearm: bool,
    ) -> Option<(u16, [f32; 3])> {
        let mut bone = *self.joints.get(joint)?;
        match joint {
            3 if self.heavy => {
                // Deep framed ammunition pack behind the shoulders.
                if p[1] < -1.0 && matches!(material, "knees" | "web") {
                    p[0] = p[0] * 1.55 + 0.55;
                    p[1] *= 1.42;
                    p[2] *= 1.45;
                } else {
                    p[1] *= 1.13;
                    p[2] *= 1.12;
                }
            }
            4 if self.heavy && matches!(material, "shell" | "band") => {
                // Broad helmet brim and prominent identification stripe.
                p[1] *= 1.17;
                p[2] *= 1.17;
                if material == "band" {
                    p[0] = 1.5 + (p[0] - 1.5) * 1.65;
                }
            }
            4 if self.scout || self.faction == b'U' => {
                if material == "shell" || material == "band" {
                    p[0] = 1.1 + (p[0] - 1.1) * 0.78;
                    p[1] *= 0.93;
                    p[2] *= 0.93;
                }
            }
            5 | 7 => {
                if let Some(elbow) = self.forearms[(joint - 5) / 2] {
                    if forearm {
                        bone = elbow;
                        p[0] *= 0.60;
                        p[1] *= 0.82;
                        p[2] *= 0.82;
                    } else {
                        p[0] *= 0.74;
                    }
                }
            }
            11 | 13 if material == "fatigues" => {
                if let Some(calf) = self.calves[(joint - 11) / 2] {
                    bone = calf;
                    p[0] += 3.5;
                } else {
                    return Some(compact_shin(self.joints[joint - 1] as u16, bone as u16, p));
                }
            }
            _ => {}
        }
        Some((bone as u16, p))
    }

    pub(super) fn has_elbow(&self, joint: usize) -> bool {
        matches!(joint, 5 | 7) && self.forearms[(joint - 5) / 2].is_some()
    }

    // Keep weapons, tool packs and clips on their actual pivots. A launcher
    // must still aim and recoil around its original muzzle and exhaust.
    pub(super) fn equipment(
        &self,
        source: &W3DMesh,
        mesh: &mut W3DMesh,
        influences: &mut Vec<W3dVertInfStruct>,
        uv: [f32; 2],
    ) -> Option<()> {
        let src = source.vertex_influences.as_ref()?;
        let mut mapped = vec![None; source.vertices.len()];
        for tri in source.indices.chunks_exact(3) {
            if !tri.iter().all(|&i| {
                src.get(i as usize)
                    .is_some_and(|j| !self.body[j.bone_idx as usize])
            }) {
                continue;
            }
            for &i in tri {
                let i = i as usize;
                let out = mapped.get_mut(i)?;
                let id = *out.get_or_insert_with(|| {
                    let mut v = source.vertices[i];
                    if !source.vertices_in_render_space {
                        v.position.swap(1, 2);
                        v.normal.swap(1, 2);
                    }
                    v.uv = uv;
                    influences.push(src[i].clone());
                    mesh.vertices.push(v);
                    (mesh.vertices.len() - 1) as u32
                });
                mesh.indices.push(id);
            }
        }
        Some(())
    }
}

#[test]
fn ranger_requires_a_complete_rig_and_preserves_launcher_geometry() {
    use crate::assets::models::W3dPivot;
    let names = [
        "ROOT",
        " PELVIS",
        " SPINE1",
        " HEAD",
        " L UPPERA",
        " L FOREAR",
        " L HAND",
        " R UPPERA",
        " R HAND",
        " L THIGH",
        " L CALF",
        " L FOOT",
        " R THIGH",
        " R FOOT",
        "LAUNCHER",
    ];
    let mut tree = W3dHierarchy {
        name: "AISTNG".into(),
        pivots: names
            .iter()
            .enumerate()
            .map(|(i, name)| W3dPivot {
                name: format!("AISTNG{name}"),
                parent_idx: if i == 0 { u32::MAX } else { 0 },
                translation: [0.; 3],
                euler_angles: [0.; 3],
                rotation: [0., 0., 0., 1.],
            })
            .collect(),
        pivot_fixups: vec![],
    };
    let mut source = W3DMesh::new("test".into());
    source.container_name = "AISTNG_SKN".into();
    source.vertices = vec![
        W3DVertex {
            position: [1., 0., 0.],
            normal: [0., 1., 0.],
            uv: [0.; 2],
            color: [1.; 4],
        };
        17
    ];
    source.indices = vec![14, 15, 16];
    source.vertex_influences = Some(
        (0..17)
            .map(|i| W3dVertInfStruct {
                bone_idx: i.min(14),
                pad: [0; 6],
            })
            .collect(),
    );
    let kit = Library::default();
    let bound = kit.replacement(&source, [1.; 4], Some(&tree)).unwrap();
    assert!(bound.distant.is_some());
    let skin = bound.mesh;
    let weights = skin.vertex_influences.unwrap();
    assert_eq!(weights.len(), skin.vertices.len());
    assert_eq!(weights.iter().filter(|v| v.bone_idx == 14).count(), 3);
    assert!(weights.iter().any(|v| v.bone_idx == 5));
    // Both retail skeleton layouts must sample the very same joints.
    assert_eq!(tree.infantry_contact_indices(), Some([11, 13, 1, 3]));
    tree.pivots[1].name = "AIRNGR".into();
    tree.pivots[2].parent_idx = 1;
    assert_eq!(tree.infantry_contact_indices(), Some([11, 13, 1, 3]));
    assert_eq!(Rig::fit(&source, &tree).unwrap().joints[2], 1);
    tree.pivots[2].parent_idx = u32::MAX;
    assert!(tree.infantry_contact_indices().is_none());
    tree.pivots[2].parent_idx = 1;
    tree.pivots[3].name.clear();
    assert!(kit.replacement(&source, [1.; 4], Some(&tree)).is_none());
}
