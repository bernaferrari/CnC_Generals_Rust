//! Rest-space gun envelope from indexed rigid geometry. Source coordinates
//! are X forward, Y left, Z up. Both import paths expose the same vertices.
use super::{W3DModel, w3d_anim::compute_bind_pose_global_transforms};
use glam::{Mat4, Vec3};

#[derive(Debug, Clone, Copy)]
pub(crate) struct Barrel {
    pub art_angles: (f32, f32),
    pub pivot: Vec3,
    pub hinge: Vec3,
    pub center: Vec3,
    pub half: Vec3,
}

impl W3DModel {
    pub(crate) fn barrel(
        &self,
        yaw: &str,
        pitch: Option<&str>,
        recoil: Option<&str>,
        scale: f32,
    ) -> Option<Barrel> {
        let h = self.hierarchy_for_sampled_hlod_or_legacy()?;
        let index = |s: &str| h.pivots.iter().position(|p| p.name.eq_ignore_ascii_case(s));
        let yaw = index(yaw)?;
        let pitch = pitch.and_then(index);
        let pose = compute_bind_pose_global_transforms(h)?;
        let at = |i| Mat4::from_cols_array(&pose[i]);
        let mut lo = Vec3::splat(f32::INFINITY);
        let mut hi = -lo;
        let mut hinge = None;
        for (i, m) in self.meshes.iter().enumerate() {
            let Some(b) = self.rigid_hlod_bone_index_for_mesh(i) else {
                continue;
            };
            let Some(p) = h.pivots.get(b) else { continue };
            let named = |name: &str| {
                let base = name.trim_end_matches(|c: char| c.is_ascii_digit());
                base.eq_ignore_ascii_case("BARREL")
                    || recoil.is_some_and(|r| !r.is_empty() && base.eq_ignore_ascii_case(r))
            };
            if b == yaw || !(Some(b) == pitch || named(&p.name) || named(&m.name)) {
                continue;
            }
            let mut parent = b;
            for _ in 0..h.pivots.len() {
                if parent == yaw {
                    break;
                }
                let Some(next) = h.pivots.get(parent) else {
                    break;
                };
                parent = next.parent_idx as usize;
            }
            if parent != yaw {
                continue;
            }
            let transform = at(b);
            for &v in &m.indices {
                let [x, y, z] = m.vertices.get(v as usize)?.position;
                let local = if m.vertices_in_render_space {
                    Vec3::new(x, z, y)
                } else {
                    Vec3::new(x, y, z)
                };
                let point = transform.transform_point3(local) * scale;
                lo = lo.min(point);
                hi = hi.max(point);
            }
            hinge.get_or_insert(b);
        }
        let half = (hi - lo) * 0.5;
        if !half.is_finite() || half.min_element() <= 0. || half.x <= half.z {
            return None;
        }
        Some(Barrel {
            art_angles: (0., 0.),
            pivot: at(yaw).w_axis.truncate() * scale,
            hinge: at(pitch.unwrap_or(hinge?)).w_axis.truncate() * scale,
            center: (lo + hi) * 0.5,
            half,
        })
    }
}

#[test]
#[ignore = "requires retail W3D.big"]
fn crusader_barrel_uses_authored_pivots_and_indexed_tip() {
    use game_engine::common::system::archive_file_system::ArchiveFileSystem;
    use std::io::Read;
    let base = std::path::PathBuf::from(std::env::var_os("GENERALS_BASE_DIR").unwrap());
    let mut archive = ArchiveFileSystem::new();
    archive
        .open_archive_file(base.join("W3D.big").to_str().unwrap())
        .unwrap();
    let mut bytes = Vec::new();
    archive
        .open_file("Art/W3D/AVLeopard.w3d", 0)
        .unwrap()
        .read_to_end(&mut bytes)
        .unwrap();
    let model = super::W3DLoader::new()
        .load_model_from_bytes(&bytes, "AVLeopard")
        .unwrap();
    let gun = model.barrel("Turret", Some("Barrel01"), None, 1.).unwrap();
    assert!((gun.center.x + gun.half.x - 29.09).abs() < 0.2, "{gun:?}");
    assert!((gun.pivot.x - 0.49).abs() < 0.1);
    assert!(gun.half.y < 1.3);
    let bytes = super::geometry_glb::encode(&model, "test", "stamp").unwrap();
    let decoded: W3DModel = super::geometry_glb::decode(&bytes, "test", None).unwrap();
    let scaled = decoded
        .barrel("TURRET", Some("BARREL01"), None, 0.5)
        .unwrap();
    assert!(scaled.half.abs_diff_eq(gun.half * 0.5, 1e-4));
    assert!(scaled.center.abs_diff_eq(gun.center * 0.5, 1e-4));
}
