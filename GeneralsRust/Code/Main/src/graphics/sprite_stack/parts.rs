//! Bake one strip per rigid joint, keeping the live animation palette authoritative.
//! W3D stores vertices in their own joint's coordinates. A triangle spanning
//! joints must be expressed in one local frame before it can be sliced.
use super::*;
use crate::assets::W3DMesh;
use std::collections::BTreeMap;

pub(super) fn split(mesh: &W3DMesh, bind: &[Mat4]) -> Option<Vec<(usize, W3DMesh)>> {
    if !mesh.has_complete_skin_influences_for_palette(bind.len()) {
        return None;
    }
    let joints = mesh.vertex_influences.as_ref()?;
    let basis = if mesh.vertices_in_render_space {
        Mat4::IDENTITY
    } else {
        slicer::gameplay_to_render_axis()
    };
    let mut faces = BTreeMap::<usize, Vec<usize>>::new();
    for (face, tri) in mesh.indices.chunks_exact(3).enumerate() {
        let [a, b, c] =
            [tri[0], tri[1], tri[2]].map(|i| joints.get(i as usize).map(|j| j.bone_idx as usize));
        let owner = if b == c { b? } else { a? };
        faces.entry(owner).or_default().push(face);
    }
    let mut parts = Vec::with_capacity(faces.len());
    for (joint, owned) in faces {
        let inverse = bind.get(joint)?.inverse();
        if !inverse.is_finite() {
            return None;
        }
        let mut part = mesh.clone();
        part.vertex_influences = None;
        part.header = None;
        // Keep face indices stable for per-face textures and UVs. The slicer
        // excludes unused vertices from bounds and ignores invalid faces.
        part.indices.fill(u32::MAX);
        for v in &mut part.vertices {
            v.position = [f32::NAN; 3];
        }
        for face in owned {
            for i in 3 * face..3 * face + 3 {
                let index = mesh.indices[i] as usize;
                let source = mesh.vertices.get(index)?;
                let relative =
                    basis * inverse * *bind.get(joints[index].bone_idx as usize)? * basis;
                let v = &mut part.vertices[index];
                v.position = relative
                    .transform_point3(Vec3::from_array(source.position))
                    .to_array();
                v.normal = relative
                    .transform_vector3(Vec3::from_array(source.normal))
                    .normalize_or_zero()
                    .to_array();
                part.indices[i] = index as u32;
            }
        }
        parts.push((joint, part));
    }
    Some(parts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::models::W3DVertex;
    use ww3d_core::w3d_format::W3dVertInfStruct;

    #[test]
    fn shared_joint_faces_keep_bind_positions_and_independent_motion() {
        let mut mesh = W3DMesh::new("Sleeve".into());
        mesh.vertices_in_render_space = true;
        mesh.vertices = [[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [1., 1., 0.]]
            .map(|position| W3DVertex {
                position,
                normal: [0., 0., 1.],
                uv: [0.; 2],
                color: [1.; 4],
            })
            .to_vec();
        mesh.indices = vec![0, 1, 2, 1, 3, 2];
        mesh.vertex_influences = Some(
            [0, 0, 1, 1]
                .map(|bone_idx| W3dVertInfStruct {
                    bone_idx,
                    pad: [0; 6],
                })
                .to_vec(),
        );
        let bind = [Mat4::IDENTITY, Mat4::from_translation(Vec3::Y)];
        assert!(split(&mesh, &bind[..1]).is_none());
        let parts = split(&mesh, &bind).unwrap();
        assert_eq!(parts.len(), 2);
        for (joint, part) in parts {
            assert!(part.vertex_influences.is_none());
            assert_eq!(part.indices.iter().filter(|&&i| i != u32::MAX).count(), 3);
            for i in part.indices.iter().copied().filter(|i| *i != u32::MAX) {
                let v = Vec3::from_array(part.vertices[i as usize].position);
                let original = Vec3::from_array(mesh.vertices[i as usize].position);
                let rest = bind[usize::from(i >= 2)].transform_point3(original);
                assert_eq!(bind[joint].transform_point3(v), rest);
                let motion = if joint == 0 {
                    Mat4::IDENTITY
                } else {
                    Mat4::from_rotation_z(1.)
                };
                assert!(
                    (motion * bind[joint])
                        .transform_point3(v)
                        .abs_diff_eq(motion.transform_point3(rest), 1e-5)
                );
            }
            assert!(slicer::slice_w3d_mesh("Sleeve", 0, &part, None, None, 24, 24).is_some());
        }
    }
}
