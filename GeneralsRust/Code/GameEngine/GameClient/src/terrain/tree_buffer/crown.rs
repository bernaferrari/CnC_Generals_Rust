//! Build one reusable crown per source mesh, in W3D's local Z-up coordinates.
//! Separate UV islands let us bend leaf clusters without tearing trunk seams.
use super::{TreeTypeMesh, Vec2, Vec3};

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Crown {
    pub mesh: TreeTypeMesh,
    // Negative weights mark anchored wood. Positive weights control leaf loss.
    pub tips: Vec<f32>,
}

impl Crown {
    pub fn build(src: &TreeTypeMesh) -> Option<Self> {
        let n = src.positions.len();
        if !(8..=512).contains(&n) || src.uvs.len() != n || src.polygons.len() > 1024 {
            return None;
        }
        let mut adjacent = vec![Vec::new(); n];
        for (face, triangle) in src.polygons.iter().enumerate() {
            for &v in triangle {
                adjacent.get_mut(v as usize)?.push(face);
            }
        }
        let point = |i: usize| Vec3::from_array(src.positions[i]);
        let foot = (0..n).min_by(|&a, &b| point(a).z.total_cmp(&point(b).z))?;
        let base = point(foot).z;
        let top = src.positions.iter().map(|p| p[2]).fold(base, f32::max);
        let height = top - base;
        if height < 0.01 {
            return None;
        }

        // The bark strip of the original texture also supplies the new limbs.
        let bark = src.polygons[*adjacent[foot].first()?]
            .map(|i| Vec2::from_array(src.uvs[i as usize]).clamp(Vec2::ZERO, Vec2::ONE));
        let uv = (bark[0] + bark[1] + bark[2]) / 3.;
        let mut out = Self {
            mesh: src.clone(),
            tips: vec![0.; n],
        };
        out.mesh.polygons.clear();
        let mut seen = vec![false; src.polygons.len()];
        let mut faces = Vec::new();
        let mut corners = Vec::new();
        let mut layers = 0;
        let mut spurs = Vec::new();
        for first in 0..seen.len() {
            if seen[first] {
                continue;
            }
            faces.clear();
            corners.clear();
            faces.push(first);
            seen[first] = true;
            let mut cursor = 0;
            while cursor < faces.len() {
                for &v in &src.polygons[faces[cursor]] {
                    if !corners.contains(&v) {
                        corners.push(v);
                    }
                    for &next in &adjacent[v as usize] {
                        if !std::mem::replace(&mut seen[next], true) {
                            faces.push(next);
                        }
                    }
                }
                cursor += 1;
            }
            let mut lo = Vec3::splat(f32::MAX);
            let mut hi = Vec3::splat(f32::MIN);
            for &v in &corners {
                let p = point(v as usize);
                lo = lo.min(p);
                hi = hi.max(p);
            }
            let span = (hi - lo).truncate().length();
            // Exclude stems, large connected models and long vertical billboards.
            if lo.z < base + height * 0.06
                || span < height * 0.07
                || hi.z - lo.z > span * 1.25
                || !(3..=12).contains(&corners.len())
            {
                out.mesh
                    .polygons
                    .extend(faces.iter().map(|&f| src.polygons[f]));
                continue;
            }
            // The golden angle avoids repeatedly aligning successive tiers.
            let phase = layers as f32 * 2.399_963;
            layers += 1;
            let dir = Vec2::from_angle(phase);
            let radius = span * 0.38;
            let center =
                corners.iter().map(|&v| point(v as usize)).sum::<Vec3>() / corners.len() as f32;
            // Stagger the ends of the boughs and vary their reach. UVs stay
            // attached to their original tips, including snow and fall colors.
            for &v in &corners {
                let i = v as usize;
                let p = point(i);
                let delta = p.truncate() - center.truncate();
                let tip = (delta.length() / radius).min(1.);
                let variation = (i as f32 * 17.31 + phase).sin();
                let sweep = delta.perp() * (0.17 * dir.x) + delta * (0.12 * variation);
                let drop = 0.18 + 0.12 * variation + 0.10 * dir.dot(delta) / radius;
                let z = (p.z - drop * radius * tip).max(base + height * 0.04);
                out.mesh.positions[i] = (p.truncate() + sweep).extend(z).to_array();
                out.tips[i] = 0.27 + tip * (0.65 + 0.08 * variation);
            }
            // Replace a flat two-triangle sheet with four sloping faces.
            // Keep the original winding and interpolate along the UV diagonal.
            if faces.len() == 2 && corners.len() == 4 {
                let a = src.polygons[first];
                let b = src.polygons[faces[1]];
                let mut shared = a.into_iter().filter(|i| b.contains(i));
                let (i, j) = (shared.next()? as usize, shared.next()? as usize);
                let mid = (point(i) + point(j)) * 0.5;
                let peak = mid.with_z((hi.z + radius * 0.13).min(top));
                let tex = (Vec2::from_array(src.uvs[i]) + Vec2::from_array(src.uvs[j])) * 0.5;
                let hub = out.vertex(peak, tex, 0.18);
                for tri in [a, b] {
                    for k in 0..3 {
                        let (u, v) = (tri[k], tri[(k + 1) % 3]);
                        if ![u, v].iter().all(|&x| x == i as u16 || x == j as u16) {
                            out.mesh.polygons.push([u, v, hub]);
                        }
                    }
                }
            } else {
                out.mesh
                    .polygons
                    .extend(faces.iter().map(|&f| src.polygons[f]));
            }
            if radius > height * 0.10 {
                spurs.push((radius, center, dir));
            }
        }
        if layers == 0 {
            return None;
        }
        // Slight basal flare. Apply the same transform at every UV seam.
        for (i, p) in out.mesh.positions[..n].iter_mut().enumerate() {
            if out.tips[i] == 0. && p[2] < base + height * 0.04 {
                p[0] *= 1.18;
                p[1] *= 1.18;
            }
        }
        // One hub per four sheet vertices and at most one four-vertex limb
        // per sixteen source vertices. Keep the largest tiers, even when the
        // asset stores the little shoots at the top first.
        spurs.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (radius, center, dir) in spurs.into_iter().take((n / 16).min(4)) {
            let z = center.z - radius * 0.08;
            // Anchor to the actual stem cross section. Some palms lean
            // far away from the model origin or end below their fronds.
            let Some(joint) = out.stem_at(src, z) else {
                continue;
            };
            let axis = (center.truncate() - joint.truncate() + dir * radius).normalize_or_zero();
            let end = (center.truncate() + axis * radius * 0.76)
                .extend((center.z - radius * 0.23).max(base + 0.04 * height));
            let width = (radius * 0.047).min(height * 0.013);
            let across = axis.perp().extend(0.) * width;
            let p = out.vertex(joint + across, uv.lerp(bark[0], 0.45), 0.);
            let q = out.vertex(joint - across, uv.lerp(bark[1], 0.45), 0.);
            let r = out.vertex(joint + Vec3::Z * width * 1.6, uv, 0.);
            let s = out.vertex(end, uv.lerp(bark[2], 0.8), 0.);
            out.mesh.polygons.extend([[p, q, s], [q, r, s], [r, p, s]]);
        }
        // A fractured socket stays planted as the stem rotates away. Share
        // the bark atlas and the existing optional detail budget.
        let anchor = out
            .stem_at(src, base + height * 0.02)
            .unwrap_or(point(foot));
        let radius = (point(foot) - anchor)
            .truncate()
            .length()
            .clamp(height * 0.013, height * 0.04);
        let start = out.mesh.positions.len() as u16;
        for i in 0..4 {
            let axis = Vec2::from_angle(i as f32 * std::f32::consts::FRAC_PI_2 + 0.28);
            let socket = anchor.truncate() + axis * radius * 1.28;
            let split = anchor.truncate() + axis * radius * 0.8;
            let y = [0.065, 0.119, 0.046, 0.088][i];
            out.vertex(socket.extend(base), bark[i % 3], -1.);
            out.vertex(
                split.extend(base + height * y),
                uv.lerp(bark[(i + 1) % 3], 0.68),
                -1.,
            );
        }
        let cap = out.vertex(anchor.truncate().extend(base + height * 0.043), uv, -1.);
        for i in 0..4 {
            let l = start + 2 * i;
            let r = start + 2 * ((i + 1) % 4);
            out.mesh
                .polygons
                .extend([[l, r, l + 1], [l + 1, r, r + 1], [l + 1, r + 1, cap]]);
        }
        Some(out)
    }

    fn stem_at(&self, src: &TreeTypeMesh, z: f32) -> Option<Vec3> {
        let mut sum = Vec3::ZERO;
        let mut count = 0;
        for triangle in &src.polygons {
            if self.tips[triangle[0] as usize] > 0. {
                continue;
            }
            let points = triangle.map(|i| Vec3::from_array(self.mesh.positions[i as usize]));
            for k in 0..3 {
                let (a, b) = (points[k], points[(k + 1) % 3]);
                if (a.z < z) != (b.z < z) {
                    sum += a.lerp(b, (z - a.z) / (b.z - a.z));
                    count += 1;
                }
            }
        }
        (count > 0).then(|| sum / count as f32)
    }

    fn vertex(&mut self, p: Vec3, uv: Vec2, tip: f32) -> u16 {
        let index = self.mesh.positions.len();
        self.mesh.positions.push(p.to_array());
        self.mesh.uvs.push(uv.to_array());
        if let Some(normals) = self.mesh.normals.as_mut() {
            normals.push(Vec3::Z.to_array());
        }
        if let Some(colors) = self.mesh.colors.as_mut() {
            colors.push(u32::MAX);
        }
        self.tips.push(tip);
        index as u16
    }
}
