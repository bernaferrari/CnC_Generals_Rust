//! Sectional and fixed W3D decks. See W3DBridgeBuffer.cpp, load and
//! getIndicesNVertices. Geometry uses the simulation's already-lifted endpoints.
use super::{RuntimeBridgeAuthoring, TerrainVisualImpl, resolve_runtime_bridge_authoring};
use crate::terrain::roads::{RoadGeometry, RoadSegment, RoadSegmentId, RoadVertex};
use crate::terrain::{MAX_BRIDGE_INDEX, MAX_BRIDGE_VERTEX};
use game_engine::common::ini::ini_road::{BodyDamageType, TerrainRoadPresentation};
use glam::{Mat3, Vec3, Vec3Swizzles};
use std::collections::HashMap;
use std::path::PathBuf;
use ww3d_core::model_geometry::RigidSection;
use ww3d_core::{W3DError, W3DResult};

struct BridgeModel {
    left: RigidSection,
    sections: Option<(RigidSection, RigidSection)>,
}

fn x_bounds(section: &RigidSection) -> (f32, f32) {
    section
        .vertices
        .iter()
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), v| {
            (lo.min(v.position.x), hi.max(v.position.x))
        })
}

impl BridgeModel {
    fn load(bytes: &[u8], name: &str) -> W3DResult<Self> {
        let load = |part| RigidSection::load(bytes, name, part);
        let left = load("BRIDGE_LEFT")?;
        let sections = match (load("BRIDGE_SPAN"), load("BRIDGE_RIGHT")) {
            (Ok(span), Ok(right)) => Some((span, right)),
            (Err(W3DError::AssetNotFound(_)), _) | (_, Err(W3DError::AssetNotFound(_))) => None,
            (Err(err), _) | (_, Err(err)) => return Err(err),
        };
        Ok(Self { left, sections })
    }

    fn bake(&self, start: Vec3, end: Vec3, scale: f32) -> Option<RoadGeometry> {
        // Model axes are X along the span, Y across, Z up. The renderer is Y-up.
        let delta = (end - start).xzy();
        let desired = delta.length();
        let across = Vec3::new(-delta.y, delta.x, 0.).try_normalize()? * scale;
        let dz = delta.z / desired;
        let up = Vec3::new(-dz, 0., (1. - dz * dz).max(0.).sqrt()) * scale;

        let (first, left_end) = x_bounds(&self.left);
        let mut length = (left_end - first).max(1.);
        let mut step = 0.;
        let mut repeats = 0usize;
        let mut vertices = self.left.vertices.len();
        let mut indices = self.left.indices.len();
        if let Some((span, right)) = &self.sections {
            let (span_start, span_end) = x_bounds(span);
            let (right_start, last) = x_bounds(right);
            length = (last - first).max(1.);
            step = right_start - left_end;
            // Overlapping pieces are a fixed three-part model. Only repeat
            // clean joins, rounding to the closest number of center pieces.
            let tolerance = length * 0.05;
            repeats = if step > 0.
                && left_end <= span_start + tolerance
                && right_start >= span_end - tolerance
            {
                ((desired - (length - step) + step * 0.5) / step)
                    .floor()
                    .max(0.) as usize
            } else {
                1
            };
            length += (repeats as f32 - 1.) * step;
            vertices = vertices
                .checked_add(right.vertices.len())?
                .checked_add(span.vertices.len().checked_mul(repeats)?)?;
            indices = indices
                .checked_add(right.indices.len())?
                .checked_add(span.indices.len().checked_mul(repeats)?)?;
        }
        if vertices > MAX_BRIDGE_VERTEX
            || indices > MAX_BRIDGE_INDEX
            || !length.is_finite()
            || length <= 0.
        {
            return None;
        }
        let basis = Mat3::from_cols(delta / length, across, up);
        let mut geometry = empty_geometry(vertices, indices);
        let mut append = |section: &RigidSection, offset: f32| {
            let base = geometry.vertices.len() as u32;
            geometry.vertices.extend(section.vertices.iter().map(|v| {
                let local = v.position + Vec3::X * (offset - first);
                let position = start + (basis * local).xzy();
                let normal = (basis * v.normal).xzy().normalize_or(Vec3::Y);
                RoadVertex {
                    position: position.to_array(),
                    normal: normal.to_array(),
                    tex_coords: v.uv,
                    color: [1.; 4],
                    road_distance: 0.,
                }
            }));
            geometry
                .indices
                .extend(section.indices.iter().map(|i| base + i));
        };
        append(&self.left, 0.);
        if let Some((span, right)) = &self.sections {
            for i in 0..repeats {
                append(span, i as f32 * step);
            }
            append(right, (repeats as f32 - 1.) * step);
        }
        geometry
            .vertices
            .iter()
            .all(|v| v.position.iter().all(|value| value.is_finite()))
            .then_some(geometry)
    }
}

fn empty_geometry(vertices: usize, indices: usize) -> RoadGeometry {
    RoadGeometry {
        vertices: Vec::with_capacity(vertices),
        indices: Vec::with_capacity(indices),
        uvs: Vec::new(),
        colors: Vec::new(),
        row_height_samples: Vec::new(),
        edge_geometry: None,
        marking_geometry: None,
    }
}

/// Missing art must still cover the admitted crossing. Never infer width
/// from a hardcoded ten-unit source mesh or project a deck onto the river.
fn fallback(start: Vec3, end: Vec3, width: f32) -> RoadGeometry {
    let delta = end - start;
    let lateral = Vec3::new(-delta.z, 0., delta.x).normalize_or(Vec3::Z);
    let normal = lateral.cross(delta).normalize_or(Vec3::Y);
    let mut geometry = empty_geometry(4, 6);
    for (center, u) in [(start, 0.), (end, delta.length() / width)] {
        for v in [0., 1.] {
            let position = center + lateral * ((v - 0.5) * width);
            geometry.vertices.push(RoadVertex {
                position: position.to_array(),
                normal: normal.to_array(),
                tex_coords: [u, v],
                color: [1.; 4],
                road_distance: 0.,
            });
        }
    }
    geometry.indices.extend([0, 1, 2, 2, 1, 3]);
    geometry
}

struct Span {
    index: usize,
    authored: RuntimeBridgeAuthoring,
    texture: String,
}

#[derive(Default)]
pub(super) struct BridgeDecks {
    models: HashMap<String, BridgeModel>,
    // Keep compressed source bytes only for bridge families used by this map.
    // GPU textures are uploaded on first use, including damage transitions.
    pub(super) textures: HashMap<String, (PathBuf, Vec<u8>)>,
    spans: HashMap<RoadSegmentId, Span>,
    damage: Vec<BodyDamageType>,
}

impl BridgeDecks {
    pub(super) fn clear_spans(&mut self) {
        self.spans.clear();
    }

    pub(super) fn texture(&self, id: RoadSegmentId) -> Option<&str> {
        self.spans.get(&id).map(|span| span.texture.as_str())
    }

    pub(super) fn admit(
        &mut self,
        index: usize,
        authored: RuntimeBridgeAuthoring,
        segment: &mut RoadSegment,
        roads: &TerrainRoadPresentation,
    ) {
        self.spans.insert(
            segment.id,
            Span {
                index,
                authored,
                texture: String::new(),
            },
        );
        self.rebuild(segment, roads);
    }

    fn rebuild(&mut self, segment: &mut RoadSegment, roads: &TerrainRoadPresentation) {
        let Some(span) = self.spans.get_mut(&segment.id) else {
            return;
        };
        let authored = &span.authored;
        let definition = roads
            .bridges
            .iter()
            .find(|road| road.name.eq_ignore_ascii_case(&authored.template_name));
        let damage = self.damage.get(span.index).copied().unwrap_or_default();
        let variant = definition
            .and_then(|road| road.bridge_damage_art.as_deref())
            .and_then(|variants| variants.get((damage.ordinal() as usize).checked_sub(1)?));
        let pristine = authored.model_name.to_ascii_lowercase();
        let replacement = variant.and_then(|art| self.models.get(&art.model.to_ascii_lowercase()));
        let model = replacement.or_else(|| self.models.get(&pristine));
        let texture = variant
            .filter(|art| {
                !art.texture.is_empty() && (replacement.is_some() || art.model.is_empty())
            })
            .map(|art| art.texture.as_str())
            .or_else(|| definition.map(|road| road.texture.as_str()))
            .unwrap_or_default();
        span.texture = texture.trim().to_owned();
        segment.geometry = Some(
            model
                .and_then(|m| m.bake(segment.start, segment.end, authored.scale))
                .unwrap_or_else(|| fallback(segment.start, segment.end, segment.width)),
        );
        segment.dirty = false;
    }

    fn load_art(&mut self, model: &str, texture: &str, read: &dyn Fn(&str) -> Option<Vec<u8>>) {
        let name = model.to_ascii_lowercase();
        if !name.is_empty() && !self.models.contains_key(&name) {
            let stem = name.split('.').next().unwrap_or_default();
            let path = format!("art/w3d/{stem}.w3d");
            if let Some(bytes) = read(&path) {
                match BridgeModel::load(&bytes, &name) {
                    Ok(model) => {
                        self.models.insert(name, model);
                    }
                    Err(error) => log::warn!("Could not load bridge model {path}: {error}"),
                }
            }
        }
        let key = texture.trim().to_ascii_lowercase();
        if key.is_empty() || self.textures.contains_key(&key) {
            return;
        }
        // Roads.ini references TGA names. Retail BIGs store the DDS equivalent.
        let path = PathBuf::from("art/textures").join(&key);
        for candidate in [path.with_extension("dds"), path] {
            if let Some(bytes) = read(&candidate.to_string_lossy()) {
                self.textures.insert(key, (candidate, bytes));
                break;
            }
        }
    }
}

impl TerrainVisualImpl {
    /// Hydrate from the receiving map's virtual files. Never open models from a draw call.
    pub fn hydrate_bridge_models<'a>(
        &mut self,
        names: impl IntoIterator<Item = &'a str>,
        read: &dyn Fn(&str) -> Option<Vec<u8>>,
    ) {
        let mut seen = std::collections::HashSet::new();
        for raw in names {
            if !seen.insert(raw) {
                continue;
            }
            let Some(authored) = resolve_runtime_bridge_authoring(raw, &self.roads.road_presentation)
            else {
                continue;
            };
            let definition = self
                .roads.road_presentation
                .bridges
                .iter()
                .find(|road| road.name.eq_ignore_ascii_case(&authored.template_name));
            self.bridges.bridge_decks.load_art(
                &authored.model_name,
                definition.map_or("", |road| road.texture.as_str()),
                read,
            );
            if let Some(variants) = definition.and_then(|road| road.bridge_damage_art.as_deref()) {
                for art in variants {
                    self.bridges.bridge_decks.load_art(&art.model, &art.texture, read);
                }
            }
        }
        // Late hydration can follow CPU admission of the road system.
        self.refresh_bridge_decks(None);
    }

    pub fn set_bridge_damage(&mut self, damage: &[BodyDamageType]) {
        if self.bridges.bridge_decks.damage == damage {
            return;
        }
        let previous = std::mem::replace(&mut self.bridges.bridge_decks.damage, damage.to_vec());
        self.refresh_bridge_decks(Some(&previous));
    }

    fn refresh_bridge_decks(&mut self, previous: Option<&[BodyDamageType]>) {
        let changed: Vec<_> = self
            .bridges.bridge_decks
            .spans
            .iter()
            .filter_map(|(&id, span)| {
                if let Some(previous) = previous
                    && previous.get(span.index) == self.bridges.bridge_decks.damage.get(span.index)
                {
                    return None;
                }
                Some(id)
            })
            .collect();
        for id in changed {
            if let Some(segment) = self.roads.road_system.get_segment_mut(id) {
                self.bridges.bridge_decks.rebuild(segment, &self.roads.road_presentation);
                self.overlays.overlay_gpu_meshes_dirty = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game_engine::common::ini::ini_road::TerrainRoadCollection;
    use ww3d_core::model_geometry::RigidVertex;

    fn section(first: f32, last: f32) -> RigidSection {
        RigidSection {
            vertices: [(first, -3., 0.), (first, 5., 2.), (last, -3., 0.)]
                .into_iter()
                .map(|(x, y, z)| RigidVertex {
                    position: Vec3::new(x, y, z),
                    normal: Vec3::Z,
                    uv: [0.2, 0.7],
                })
                .collect(),
            indices: vec![0, 1, 2],
        }
    }

    fn sectional() -> BridgeModel {
        BridgeModel {
            left: section(-15., -5.),
            sections: Some((section(-5., 5.), section(5., 15.))),
        }
    }

    #[test]
    fn sectional_decks_repeat_center_only_and_keep_authored_edges() {
        let model = sectional();
        let start = Vec3::new(50., 7.25, 20.);
        for (length, count) in [(20., 2), (24., 2), (25., 3), (51., 5)] {
            let end = start + Vec3::Z * length;
            let geometry = model.bake(start, end, 2.).unwrap();
            assert_eq!(geometry.vertices.len(), count * 3);
            assert_eq!(
                geometry.indices,
                (0..(count as u32 * 3)).collect::<Vec<_>>()
            );
            assert_eq!(geometry.vertices[0].position, [56., 7.25, 20.]);
            assert_eq!(geometry.vertices[1].position, [40., 11.25, 20.]);
            assert_eq!(geometry.vertices[0].normal, [0., 1., 0.]);
            assert_eq!(geometry.vertices[0].tex_coords, [0.2, 0.7]);
            let last = geometry.vertices.last().unwrap();
            assert!((last.position[2] - end.z).abs() < 0.001);
        }
        assert!(model.bake(start, Vec3::Z * 1.0e9, 1.).is_none());
    }

    #[test]
    fn overlapping_or_single_part_decks_stretch_once_and_follow_grade() {
        let mut model = sectional();
        model.sections = Some((section(-8., 8.), section(5., 15.)));
        let end = Vec3::new(100., 10., 0.);
        let fixed = model.bake(Vec3::ZERO, end, 1.).unwrap();
        assert_eq!(fixed.vertices.len(), 9);
        model.sections = None;
        let single = model.bake(Vec3::ZERO, end, 1.).unwrap();
        assert_eq!(single.vertices.len(), 3);
        assert_eq!(single.vertices[2].position, [100., 10., -3.]);
        assert!(single.vertices[0].normal[0] < 0.);
    }

    #[test]
    fn damage_and_repair_keep_neighbor_geometry_and_never_drape_a_deck() {
        crate::test_support::ensure_ambient_host();
        let mut roads = TerrainRoadCollection::new();
        let bridge = roads.new_bridge("Example".into());
        bridge.bridge_model_name = "Whole".into();
        bridge.texture = "whole.tga".into();
        bridge.bridge_model_name_broken = "Broken".into();
        bridge.texture_broken = "broken.tga".into();
        bridge.bridge_scale = 1.;
        let mut visual = TerrainVisualImpl::new();
        visual.admit_road_presentation(roads.presentation());
        visual
            .bridges.bridge_decks
            .models
            .insert("whole".into(), sectional());
        visual.bridges.bridge_decks.models.insert(
            "broken".into(),
            BridgeModel {
                left: section(-15., 15.),
                sections: None,
            },
        );
        let span = |z| ([0., 9.25, z], [40., 9.25, z], 8., "Example".into());
        visual
            .set_runtime_map_road_segments(&[], &[span(0.), span(80.)])
            .unwrap();
        let check = |visual: &mut TerrainVisualImpl, expected: &[(usize, &str)]| {
            let mut actual = Vec::new();
            visual
                .roads.road_system
                .apply_terrain_heights_and_normals(|_| -100., |_| Vec3::X);
            visual
                .roads.road_system
                .for_each_visible_overlay_source(|_, segment| {
                    let geometry = segment.geometry.as_ref().unwrap();
                    assert_eq!(geometry.vertices[0].position[1], 9.25);
                    assert_eq!(geometry.vertices[0].normal, [0., 1., 0.]);
                    actual.push((
                        geometry.vertices.len(),
                        visual.bridges.bridge_decks.texture(segment.id).unwrap(),
                    ));
                });
            assert_eq!(actual, expected);
        };
        check(&mut visual, &[(12, "whole.tga"), (12, "whole.tga")]);
        visual.set_bridge_damage(&[BodyDamageType::Rubble, BodyDamageType::Pristine]);
        check(&mut visual, &[(3, "broken.tga"), (12, "whole.tga")]);
        visual.set_bridge_damage(&[BodyDamageType::Pristine; 2]);
        check(&mut visual, &[(12, "whole.tga"), (12, "whole.tga")]);
    }

    #[test]
    fn unreadable_art_keeps_the_simulation_width_and_elevation() {
        assert!(BridgeModel::load(&[0; 2], "bad").is_err());
        let start = Vec3::new(10., 12.25, 0.);
        let end = Vec3::new(10., 22.25, 100.);
        let geometry = fallback(start, end, 83.18);
        assert_eq!(geometry.indices.len(), 6);
        for pair in geometry.vertices.chunks_exact(2) {
            let width = pair[0].position[0] - pair[1].position[0];
            assert!((width - 83.18).abs() < 0.001);
        }
        assert_eq!(geometry.vertices[0].position[1], start.y);
        assert_eq!(geometry.vertices[3].position[1], end.y);
    }
}
