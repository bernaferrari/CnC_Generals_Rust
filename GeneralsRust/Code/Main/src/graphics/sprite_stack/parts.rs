//! Bake one strip per rigid joint, keeping the live animation palette authoritative.
//! W3D stores vertices in their own joint's coordinates. A triangle spanning
//! joints must be expressed in one local frame before it can be sliced.
use super::*;
use crate::assets::W3DMesh;
use std::collections::BTreeMap;

// A band connecting two joints must stay in one piece. Keep the centers of
// both edge loops in bone space so a bent limb needs no per-frame voxelization.
pub(super) struct Binding {
    pub first: usize,
    pub last: usize,
    start: Vec3,
    end: Vec3,
    rest: Vec3,
}

impl Binding {
    pub fn transform(&self, pose: &[Mat4]) -> Mat4 {
        let base = pose[self.first];
        if self.first == self.last {
            return base;
        }
        let origin = base.transform_point3(self.start);
        let span = pose[self.last].transform_point3(self.end) - origin;
        let rest = base.transform_vector3(self.rest);
        let (Some(axis), Some(direction)) = (rest.try_normalize(), span.try_normalize()) else {
            return base;
        };
        // Rotate around the first attachment and stretch only along the limb.
        let rotation = glam::Quat::from_rotation_arc(axis, direction);
        let stretch = span.length() / rest.length() - 1.;
        let map = |v: Vec3| rotation * (v + axis * (stretch * axis.dot(v)));
        let linear = glam::Mat3::from_cols(map(Vec3::X), map(Vec3::Y), map(Vec3::Z));
        Mat4::from_mat3_translation(linear, origin - linear * origin) * base
    }
}

pub(super) fn split(mesh: &W3DMesh, bind: &[Mat4]) -> Option<Vec<(Binding, W3DMesh)>> {
    if !mesh.has_complete_skin_influences_for_palette(bind.len()) {
        return None;
    }
    let joints = mesh.vertex_influences.as_ref()?;
    let basis = if mesh.vertices_in_render_space {
        Mat4::IDENTITY
    } else {
        slicer::gameplay_to_render_axis()
    };
    let mut faces = BTreeMap::<(usize, usize), Vec<usize>>::new();
    for (face, tri) in mesh.indices.as_chunks::<3>().0.iter().enumerate() {
        let [a, b, c] =
            [tri[0], tri[1], tri[2]].map(|i| joints.get(i as usize).map(|j| j.bone_idx as usize));
        let (a, b, c) = (a?, b?, c?);
        let owner = if a == b || a == c || b == c {
            (a.min(b).min(c), a.max(b).max(c))
        } else {
            (a, a)
        };
        faces.entry(owner).or_default().push(face);
    }
    let mut parts = Vec::with_capacity(faces.len());
    for ((joint, last), owned) in faces {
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
        let mut sums = [Vec3::ZERO; 2];
        let mut counts = [0.; 2];
        for face in owned {
            for i in 3 * face..3 * face + 3 {
                let index = mesh.indices[i] as usize;
                let source = mesh.vertices.get(index)?;
                if joint != last && part.vertices[index].position[0].is_nan() {
                    let slot = usize::from(joints[index].bone_idx as usize == last);
                    sums[slot] += basis.transform_point3(Vec3::from_array(source.position));
                    counts[slot] += 1.;
                }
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
        let [start, end] = if joint == last {
            [Vec3::ZERO; 2]
        } else {
            [sums[0] / counts[0], sums[1] / counts[1]]
        };
        let rest = (inverse * bind[last]).transform_point3(end) - start;
        parts.push((
            Binding {
                first: joint,
                last,
                start,
                end,
                rest,
            },
            part,
        ));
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
        assert_eq!(parts.len(), 1);
        for (binding, part) in parts {
            assert!(part.vertex_influences.is_none());
            assert_eq!(part.indices, mesh.indices);
            assert!(binding.transform(&bind).abs_diff_eq(Mat4::IDENTITY, 1e-5));
            let pose = [
                Mat4::from_rotation_z(0.3),
                Mat4::from_translation(Vec3::X * 2.),
            ];
            let motion = binding.transform(&pose);
            for (i, anchor) in [binding.start, binding.end].into_iter().enumerate() {
                let rest = bind[i].transform_point3(anchor);
                assert!(
                    motion
                        .transform_point3(rest)
                        .abs_diff_eq(pose[i].transform_point3(anchor), 1e-5)
                );
            }
            assert!(slicer::slice_w3d_mesh("Sleeve", 0, &part, None, None, 24, 24).is_some());
        }
    }
}
