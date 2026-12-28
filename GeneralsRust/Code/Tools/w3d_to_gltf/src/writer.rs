//! glTF 2.0 writer for W3D data

use serde_json::Value as JsonValue;
use serde_json::json;

use crate::w3d::structs::*;
use crate::writer_buffers::*;
use crate::writer_materials::{build_materials_for_mesh, push_material_for_mesh};
use anyhow::Result;

/// Build the scene and its single binary buffer in W3D source order.
pub fn convert_to_gltf(file: &W3dFile) -> Result<(JsonValue, Vec<u8>)> {
    let mut root = json!({
        "asset": { "version": "2.0", "generator": "W3D->glTF (GeneralsRust)" },
        "scenes": [ { "nodes": [] } ],
        "scene": 0,
        "nodes": [],
        "meshes": [],
        "buffers": [ { "byteLength": 0 } ],
        "bufferViews": [],
        "accessors": [],
        "materials": [],
        "images": [],
        "textures": [],
        "samplers": [],
        "skins": [],
        "animations": []
    });

    let mut scene_nodes: Vec<usize> = Vec::new();
    let mut bin: Vec<u8> = Vec::new();
    let hierarchy = file.hierarchies.first();
    let joints = export_hierarchy(hierarchy, &mut root, &mut scene_nodes)?;
    let skin = export_skin(
        file,
        &mut root,
        &mut bin,
        joints.as_deref(),
        scene_nodes.first().copied(),
    )?;
    export_lights(&file.lights, &mut root, &mut scene_nodes)?;
    for mesh in &file.meshes {
        if let Some(node) = export_mesh(mesh, &mut root, &mut bin, skin)? {
            scene_nodes.push(node);
        }
    }
    root["scenes"][0]["nodes"] = json!(scene_nodes);
    export_animations(file, &mut root, &mut bin, BUFFER_INDEX, &joints, hierarchy)?;
    ensure_unit_normals(&root, &mut bin);
    finalize_document(&mut root, bin.len());
    Ok((root, bin))
}

// All views in this exporter refer to the same binary buffer.
const BUFFER_INDEX: usize = 0;
const ARRAY_BUFFER: u32 = 34962;
const ELEMENT_ARRAY_BUFFER: u32 = 34963;

fn export_hierarchy(
    hierarchy: Option<&W3dHierarchy>,
    root: &mut JsonValue,
    scene_nodes: &mut Vec<usize>,
) -> Result<Option<Vec<usize>>> {
    let Some(h) = hierarchy else { return Ok(None) };
    let mut node_indices: Vec<usize> = Vec::with_capacity(h.pivots.len());
    for p in &h.pivots {
        let node_index = push_node_json(
            root,
            json!({
                "name": p.name(),
                "translation": [p.translation.x, p.translation.y, p.translation.z],
                "rotation": [p.rotation.q[0], p.rotation.q[1], p.rotation.q[2], p.rotation.q[3]]
            }),
        )?;
        node_indices.push(node_index);
    }
    for (i, p) in h.pivots.iter().enumerate() {
        if p.parent_idx != 0xFFFF_FFFF {
            let parent = p.parent_idx as usize;
            ensure_children_vec_json(root, parent);
            if let Some(nodes) = root.get_mut("nodes").and_then(|v| v.as_array_mut()) {
                if let Some(parent_obj) = nodes.get_mut(parent).and_then(|v| v.as_object_mut()) {
                    let arr = parent_obj
                        .get_mut("children")
                        .and_then(|v| v.as_array_mut())
                        .ok_or_else(|| {
                            anyhow::anyhow!("glTF parent node missing children array")
                        })?;
                    arr.push(json!(node_indices[i]));
                }
            }
        } else {
            scene_nodes.push(node_indices[i]);
        }
    }
    Ok(Some(node_indices))
}

fn has_skin_weights(mesh: &W3dMesh) -> bool {
    !mesh.vertex_influences.is_empty() && mesh.vertex_influences.len() == mesh.vertices.len()
}

fn export_skin(
    file: &W3dFile,
    root: &mut JsonValue,
    bin: &mut Vec<u8>,
    joints: Option<&[usize]>,
    skeleton_root: Option<usize>,
) -> Result<Option<usize>> {
    let (Some(h), Some(joints)) = (file.hierarchies.first(), joints) else {
        return Ok(None);
    };
    if !file.meshes.iter().any(has_skin_weights) {
        return Ok(None);
    }
    let globals = compute_global_transforms(h);
    let start = align_buffer(bin);
    for matrix in &globals {
        for value in invert_rt_mat4(matrix) {
            bin.extend_from_slice(&value.to_le_bytes());
        }
    }
    let view = push_view_json(root, BUFFER_INDEX, start as u32, (bin.len() - start) as u32);
    let accessor = push_accessor_mat4_f32_json(root, view, globals.len() as u32);
    let skins = root["skins"]
        .as_array_mut()
        .ok_or_else(|| anyhow::anyhow!("glTF root missing skins array"))?;
    let index = skins.len();
    skins.push(json!({
        "inverseBindMatrices": accessor,
        "joints": joints,
        "skeleton": skeleton_root.unwrap_or(0)
    }));
    Ok(Some(index))
}

fn export_lights(
    lights: &[W3dLight],
    root: &mut JsonValue,
    scene_nodes: &mut Vec<usize>,
) -> Result<()> {
    if lights.is_empty() {
        return Ok(());
    }
    root["extensionsUsed"] = json!(["KHR_lights_punctual"]);
    let mut entries = Vec::with_capacity(lights.len());
    for (i, l) in lights.iter().enumerate() {
        let mut obj = json!({
            "type": match l.kind { W3dLightKind::Point => "point", W3dLightKind::Directional => "directional", W3dLightKind::Spot => "spot" },
            "color": [l.color.r as f32 / 255.0, l.color.g as f32 / 255.0, l.color.b as f32 / 255.0],
            "intensity": l.intensity
        });
        if let Some(range) = l.range {
            obj["range"] = json!(range);
        }
        if let W3dLightKind::Spot = l.kind
            && let Some(angle) = l.spot_angle
        {
            obj["spot"] = json!({"outerConeAngle": angle.to_radians()});
        }
        entries.push(obj);
        let mut node = json!({"name": format!("Light_{i}")});
        if let Some(p) = l.position {
            node["translation"] = json!([p.x, p.y, p.z]);
        }
        if let Some(d) = l.direction {
            node["rotation"] = json!(quat_from_to([0.0, 0.0, -1.0], [d.x, d.y, d.z]));
        }
        node["extensions"] = json!({ "KHR_lights_punctual": { "light": i } });
        scene_nodes.push(push_node_json(root, node)?);
    }
    root["extensions"]["KHR_lights_punctual"]["lights"] = JsonValue::Array(entries);
    Ok(())
}

fn align_buffer(bin: &mut Vec<u8>) -> usize {
    bin.resize(bin.len().next_multiple_of(4), 0);
    bin.len()
}

fn write_vertex_view<const N: usize>(
    root: &mut JsonValue,
    bin: &mut Vec<u8>,
    rows: impl IntoIterator<Item = [f32; N]>,
) -> usize {
    let start = align_buffer(bin);
    for row in rows {
        for value in row {
            bin.extend_from_slice(&value.to_le_bytes());
        }
    }
    push_view_json_with_target(
        root,
        BUFFER_INDEX,
        start as u32,
        (bin.len() - start) as u32,
        ARRAY_BUFFER,
    )
}

fn mesh_normals(mesh: &W3dMesh) -> Vec<[f32; 3]> {
    if mesh.normals.len() == mesh.vertices.len() {
        let mut normals = Vec::with_capacity(mesh.normals.len());
        for n in &mesh.normals {
            let len2 = n.x * n.x + n.y * n.y + n.z * n.z;
            if !len2.is_finite() || len2 <= 1.0e-10 {
                return compute_vertex_normals(&mesh.vertices, &mesh.triangles);
            }
            let inv = 1.0 / len2.sqrt();
            normals.push([n.x * inv, n.y * inv, n.z * inv]);
        }
        return normals;
    }
    compute_vertex_normals(&mesh.vertices, &mesh.triangles)
}

fn export_attributes(mesh: &W3dMesh, root: &mut JsonValue, bin: &mut Vec<u8>) -> JsonValue {
    let count = mesh.vertices.len();
    let start = align_buffer(bin);
    for v in &mesh.vertices {
        for value in [v.x, v.y, v.z] {
            bin.extend_from_slice(&value.to_le_bytes());
        }
    }
    // Binary positions come first, but their view follows NORMAL and TEXCOORD_0.
    let normals = mesh_normals(mesh);
    let normal_count = normals.len() as u32;
    let norm_view = write_vertex_view(root, bin, normals);
    let stages = mesh
        .material_passes
        .first()
        .map(|p| p.texture_stages.as_slice())
        .unwrap_or_default();
    let uv0 = stages
        .first()
        .map(|stage| stage.tex_coords.as_slice())
        .unwrap_or_default();
    let uv_rows = |uv: &W3dTexCoord| [uv.u, 1.0 - uv.v];
    let uv_view =
        (uv0.len() == count).then(|| write_vertex_view(root, bin, uv0.iter().map(uv_rows)));
    let pos_view = push_view_json_with_target(
        root,
        BUFFER_INDEX,
        start as u32,
        (count * 12) as u32,
        ARRAY_BUFFER,
    );
    let pos = push_accessor_vec3_json_with_bounds(
        root,
        pos_view,
        count as u32,
        compute_min_max_vec3(&mesh.vertices),
    );
    // Regenerated normals can have a different length from the source array.
    let normal = push_accessor_vec3_json(root, norm_view, normal_count);
    let mut attributes = json!({ "POSITION": pos, "NORMAL": normal });
    if let Some(view) = uv_view {
        attributes["TEXCOORD_0"] = json!(push_accessor_vec2_json(root, view, count as u32));
    }
    for (i, stage) in stages.iter().enumerate().skip(1) {
        if stage.tex_coords.len() == count {
            let view = write_vertex_view(root, bin, stage.tex_coords.iter().map(uv_rows));
            attributes[format!("TEXCOORD_{i}")] =
                json!(push_accessor_vec2_json(root, view, count as u32));
        }
    }
    if mesh.vertex_colors.len() == count {
        let rows = mesh
            .vertex_colors
            .iter()
            .map(|c| [c.r as f32 / 255., c.g as f32 / 255., c.b as f32 / 255.]);
        let view = write_vertex_view(root, bin, rows);
        attributes["COLOR_0"] = json!(push_accessor_vec3_f32_json(root, view, count as u32));
    }
    let has_bump = mesh
        .textures
        .iter()
        .any(|t| t.info.attributes & crate::writer_materials::W3DTEXTURE_TYPE_BUMPMAP != 0);
    if has_bump && !uv0.is_empty() {
        let tangents = compute_tangents_basic(&mesh.vertices, uv0, &mesh.triangles, None);
        if !tangents.is_empty()
            && tangents.iter().all(|t| {
                let len2 = t[0] * t[0] + t[1] * t[1] + t[2] * t[2];
                len2.is_finite() && len2 > 1.0e-10
            })
        {
            let view = write_vertex_view(root, bin, tangents.iter().copied());
            attributes["TANGENT"] = json!(push_accessor_vec4_f32_json(
                root,
                view,
                tangents.len() as u32
            ));
        } else {
            log::info!(
                "Omitting TANGENT (not robust) for mesh '{}'",
                mesh.mesh_name()
            );
        }
    }
    if has_skin_weights(mesh) {
        let off = align_buffer(bin);
        for inf in &mesh.vertex_influences {
            for j in [inf.bone_idx, 0, 0, 0] {
                bin.extend_from_slice(&j.to_le_bytes());
            }
        }
        let view = push_view_json_with_target(
            root,
            BUFFER_INDEX,
            off as u32,
            (bin.len() - off) as u32,
            ARRAY_BUFFER,
        );
        attributes["JOINTS_0"] = json!(push_accessor_vec4_u16_json(root, view, count as u32));
        let weights = std::iter::repeat_n([1., 0., 0., 0.], count);
        let view = write_vertex_view(root, bin, weights);
        attributes["WEIGHTS_0"] = json!(push_accessor_vec4_f32_json(root, view, count as u32));
    }
    attributes
}

fn export_primitives(mesh: &W3dMesh, root: &mut JsonValue, bin: &mut Vec<u8>) -> Vec<JsonValue> {
    let attributes = export_attributes(mesh, root, bin);
    let mut primitive = json!({ "attributes": null, "indices": 0, "mode": 4, "material": 0 });
    primitive["attributes"] = attributes;
    if !mesh.morph_targets.is_empty() {
        let mut targets = Vec::with_capacity(mesh.morph_targets.len());
        let mut weights = Vec::with_capacity(mesh.morph_targets.len());
        for target in &mesh.morph_targets {
            let view = write_f32_view(root, bin, BUFFER_INDEX, target.deltas.as_flattened());
            let acc = push_accessor_vec3_json(root, view, mesh.vertices.len() as u32);
            targets.push(json!({"POSITION":acc}));
            weights.push(json!(target.weight));
        }
        primitive["weights"] = JsonValue::Array(weights);
        primitive["targets"] = JsonValue::Array(targets);
    }
    let narrow = mesh
        .triangles
        .iter()
        .flat_map(|t| t.v_indices)
        .all(|i| i <= u16::MAX as u32);
    if let Some(materials) = &mesh.per_tri_materials {
        let gltf_mats = build_materials_for_mesh(root, mesh);
        let mut groups = std::collections::BTreeMap::<u32, Vec<u32>>::new();
        for (&id, tri) in materials.iter().zip(&mesh.triangles) {
            groups
                .entry(id)
                .or_default()
                .extend_from_slice(&tri.v_indices);
        }
        let mut primitives = Vec::with_capacity(groups.len());
        for (id, indices) in groups {
            let accessor = export_indices(root, bin, indices, narrow, false);
            let material = gltf_mats
                .get(id as usize)
                .copied()
                .unwrap_or_else(|| push_material_for_mesh(root, mesh));
            primitive["indices"] = json!(accessor);
            primitive["material"] = json!(material);
            primitives.push(primitive.clone());
        }
        primitives
    } else {
        let indices = mesh.triangles.iter().flat_map(|t| t.v_indices);
        primitive["indices"] = json!(export_indices(root, bin, indices, narrow, true));
        primitive["material"] = json!(push_material_for_mesh(root, mesh));
        vec![primitive]
    }
}

fn export_indices(
    root: &mut JsonValue,
    bin: &mut Vec<u8>,
    indices: impl IntoIterator<Item = u32>,
    narrow: bool,
    pad_view: bool,
) -> usize {
    let start = align_buffer(bin);
    let mut count = 0;
    for index in indices {
        if narrow {
            bin.extend_from_slice(&(index as u16).to_le_bytes());
        } else {
            bin.extend_from_slice(&index.to_le_bytes());
        }
        count += 1;
    }
    // The single-primitive path includes padding in the view. Material
    // groups align the next start while keeping their own byte length exact.
    if pad_view {
        align_buffer(bin);
    }
    let view = push_view_json_with_target(
        root,
        BUFFER_INDEX,
        start as u32,
        (bin.len() - start) as u32,
        ELEMENT_ARRAY_BUFFER,
    );
    if narrow {
        push_accessor_scalar_u16_json(root, view, count)
    } else {
        push_accessor_scalar_u32_json(root, view, count)
    }
}

fn export_mesh(
    mesh: &W3dMesh,
    root: &mut JsonValue,
    bin: &mut Vec<u8>,
    skin_index_opt: Option<usize>,
) -> Result<Option<usize>> {
    // Skip meshes without vertices or triangles
    if mesh.vertices.is_empty() {
        log::warn!("Skipping mesh '{}' - no vertices", mesh.mesh_name());
        return Ok(None);
    }
    if mesh.triangles.is_empty() {
        log::warn!("Skipping mesh '{}' - no triangles", mesh.mesh_name());
        return Ok(None);
    }

    let primitives = export_primitives(mesh, root, bin);
    // Build mesh object, including AABTree extras if present
    let mut mesh_obj = json!({});
    mesh_obj["primitives"] = JsonValue::Array(primitives);
    if let Some(tree) = &mesh.aabtree {
        let nodes: Vec<JsonValue> = tree
            .nodes
            .iter()
            .map(|n| {
                json!({
                    "min": [n.min.x, n.min.y, n.min.z],
                    "max": [n.max.x, n.max.y, n.max.z],
                    "frontOrPoly0": n.front_or_poly0,
                    "backOrPolyCount": n.back_or_poly_count
                })
            })
            .collect();
        let extras = json!({"w3dAABTree": {"polyIndices": tree.poly_indices, "nodes": nodes}});
        mesh_obj["extras"] = extras;
    }
    let mesh_idx = push_mesh_json(root, mesh_obj)?;

    // attach to a node, link skin if present and mesh has influences
    let mut node_obj = json!({ "name": mesh.container_name(), "mesh": mesh_idx });
    if let Some(skin_index) = skin_index_opt
        && !mesh.vertex_influences.is_empty()
    {
        node_obj["skin"] = json!(skin_index);
    }
    let node_idx = push_node_json(root, node_obj)?;
    Ok(Some(node_idx))
}

fn finalize_document(root: &mut JsonValue, byte_length: usize) {
    for key in [
        "animations",
        "skins",
        "accessors",
        "bufferViews",
        "materials",
        "images",
        "textures",
        "samplers",
        "nodes",
        "meshes",
    ] {
        if root
            .get(key)
            .and_then(JsonValue::as_array)
            .is_some_and(Vec::is_empty)
            && let Some(obj) = root.as_object_mut()
        {
            obj.remove(key);
        }
    }
    if let Some(scene) = root["scenes"][0].as_object_mut()
        && scene
            .get("nodes")
            .and_then(JsonValue::as_array)
            .is_some_and(Vec::is_empty)
    {
        scene.remove("nodes");
    }
    if byte_length == 0 {
        if let Some(obj) = root.as_object_mut() {
            obj.remove("buffers");
        }
    } else {
        root["buffers"][0]["byteLength"] = json!(byte_length);
    }
}

fn ensure_unit_normals(root: &JsonValue, bin: &mut [u8]) {
    let meshes = match root.get("meshes").and_then(|v| v.as_array()) {
        Some(m) => m,
        None => return,
    };
    let accessors = match root.get("accessors").and_then(|v| v.as_array()) {
        Some(a) => a,
        None => return,
    };
    let views = match root.get("bufferViews").and_then(|v| v.as_array()) {
        Some(v) => v,
        None => return,
    };
    for m in meshes {
        if let Some(prims) = m.get("primitives").and_then(|v| v.as_array()) {
            for p in prims {
                let attrs = match p.get("attributes").and_then(|v| v.as_object()) {
                    Some(a) => a,
                    None => continue,
                };
                let Some(norm_acc_idx) = attrs
                    .get("NORMAL")
                    .and_then(|x| x.as_u64())
                    .map(|u| u as usize)
                else {
                    continue;
                };
                if norm_acc_idx >= accessors.len() {
                    continue;
                }
                let acc = &accessors[norm_acc_idx];
                // Only handle float32 VEC3 tightly packed
                let ctype = acc
                    .get("componentType")
                    .and_then(|x| x.as_u64())
                    .unwrap_or(0) as u32;
                let type_str = acc.get("type").and_then(|x| x.as_str()).unwrap_or("");
                if ctype != 5126 || type_str != "VEC3" {
                    continue;
                }
                let count = acc.get("count").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
                let view_idx = acc.get("bufferView").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
                if view_idx >= views.len() {
                    continue;
                }
                let view = &views[view_idx];
                let view_off =
                    view.get("byteOffset").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
                let acc_off = acc.get("byteOffset").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
                let base = view_off + acc_off;
                let stride = 12usize; // tightly packed 3*f32
                for k in 0..count {
                    let i = base + k * stride;
                    if i + 12 > bin.len() {
                        break;
                    }
                    let mut x = f32::from_le_bytes([bin[i], bin[i + 1], bin[i + 2], bin[i + 3]]);
                    let mut y =
                        f32::from_le_bytes([bin[i + 4], bin[i + 5], bin[i + 6], bin[i + 7]]);
                    let mut z =
                        f32::from_le_bytes([bin[i + 8], bin[i + 9], bin[i + 10], bin[i + 11]]);
                    let len2 = x * x + y * y + z * z;
                    if !len2.is_finite() || len2 <= 1.0e-10 {
                        x = 0.0;
                        y = 0.0;
                        z = 1.0;
                    } else {
                        let inv = 1.0 / len2.sqrt();
                        x *= inv;
                        y *= inv;
                        z *= inv;
                        if !x.is_finite() || !y.is_finite() || !z.is_finite() {
                            x = 0.0;
                            y = 0.0;
                            z = 1.0;
                        }
                    }
                    let xb = x.to_le_bytes();
                    bin[i..i + 4].copy_from_slice(&xb);
                    let yb = y.to_le_bytes();
                    bin[i + 4..i + 8].copy_from_slice(&yb);
                    let zb = z.to_le_bytes();
                    bin[i + 8..i + 12].copy_from_slice(&zb);
                }
            }
        }
    }
}

// Compute quaternion rotating vector a to b (both 3D), return [x,y,z,w]
fn quat_from_to(a: [f32; 3], b: [f32; 3]) -> [f32; 4] {
    // use std::f32::consts::PI; // not needed currently
    let ax = a[0];
    let ay = a[1];
    let az = a[2];
    let bx = b[0];
    let by = b[1];
    let bz = b[2];
    let dot = ax * bx + ay * by + az * bz;
    let v = [ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx];
    let w = (1.0 + dot).max(1e-6);
    let mut q = [v[0], v[1], v[2], w];
    // normalize
    let len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if len > 0.0 {
        q = [q[0] / len, q[1] / len, q[2] / len, q[3] / len];
    }
    q
}

fn push_node_json(root: &mut JsonValue, node_obj: JsonValue) -> Result<usize> {
    let nodes = root
        .get_mut("nodes")
        .and_then(|v| v.as_array_mut())
        .ok_or_else(|| anyhow::anyhow!("glTF root missing nodes array"))?;
    nodes.push(node_obj);
    Ok(nodes.len() - 1)
}

fn push_mesh_json(root: &mut JsonValue, mesh_obj: JsonValue) -> Result<usize> {
    let meshes = root
        .get_mut("meshes")
        .and_then(|v| v.as_array_mut())
        .ok_or_else(|| anyhow::anyhow!("glTF root missing meshes array"))?;
    meshes.push(mesh_obj);
    Ok(meshes.len() - 1)
}

fn ensure_children_vec_json(root: &mut JsonValue, parent_index: usize) {
    if let Some(nodes) = root.get_mut("nodes").and_then(|v| v.as_array_mut()) {
        if let Some(obj) = nodes.get_mut(parent_index).and_then(|v| v.as_object_mut()) {
            if !obj.contains_key("children") {
                obj.insert("children".to_string(), JsonValue::Array(Vec::new()));
            }
        }
    }
}

fn compute_tangents_basic(
    positions: &[W3dVector],
    uvs: &[W3dTexCoord],
    triangles: &[W3dTriangle],
    _normals_opt: Option<&[W3dVector]>,
) -> Vec<[f32; 4]> {
    let n = positions.len();
    if n == 0 || uvs.len() != n {
        return Vec::new();
    }
    let mut tan1 = vec![[0.0f32; 3]; n];
    let mut tan2 = vec![[0.0f32; 3]; n];
    for tri in triangles {
        let i0 = tri.v_indices[0] as usize;
        let i1 = tri.v_indices[1] as usize;
        let i2 = tri.v_indices[2] as usize;
        if i0 >= n || i1 >= n || i2 >= n {
            continue;
        }
        let p0 = &positions[i0];
        let p1 = &positions[i1];
        let p2 = &positions[i2];
        let w0 = &uvs[i0];
        let w1 = &uvs[i1];
        let w2 = &uvs[i2];
        let x1 = p1.x - p0.x;
        let x2 = p2.x - p0.x;
        let y1 = p1.y - p0.y;
        let y2 = p2.y - p0.y;
        let z1 = p1.z - p0.z;
        let z2 = p2.z - p0.z;
        let s1 = w1.u - w0.u;
        let s2 = w2.u - w0.u;
        let t1 = (1.0 - w1.v) - (1.0 - w0.v); // account for V flip
        let t2 = (1.0 - w2.v) - (1.0 - w0.v);
        let denom = s1 * t2 - s2 * t1;
        if denom.abs() <= 1.0e-12 {
            continue;
        }
        let r = 1.0 / denom;
        let sdir = [
            (t2 * x1 - t1 * x2) * r,
            (t2 * y1 - t1 * y2) * r,
            (t2 * z1 - t1 * z2) * r,
        ];
        let tdir = [
            (s1 * x2 - s2 * x1) * r,
            (s1 * y2 - s2 * y1) * r,
            (s1 * z2 - s2 * z1) * r,
        ];
        for &i in &[i0, i1, i2] {
            tan1[i][0] += sdir[0];
            tan1[i][1] += sdir[1];
            tan1[i][2] += sdir[2];
            tan2[i][0] += tdir[0];
            tan2[i][1] += tdir[1];
            tan2[i][2] += tdir[2];
        }
    }
    let mut tangents = Vec::with_capacity(n);
    for i in 0..n {
        let t = tan1[i];
        let l2 = t[0] * t[0] + t[1] * t[1] + t[2] * t[2];
        if l2 <= 1.0e-10 || !l2.is_finite() {
            tangents.push([0.0, 0.0, 0.0, 1.0]);
        } else {
            let inv = 1.0 / l2.sqrt();
            tangents.push([t[0] * inv, t[1] * inv, t[2] * inv, 1.0]);
        }
    }
    tangents
}

fn compute_vertex_normals(positions: &[W3dVector], triangles: &[W3dTriangle]) -> Vec<[f32; 3]> {
    let n = positions.len();
    let mut sums = vec![[0.0f32; 3]; n];
    for tri in triangles {
        let i0 = tri.v_indices[0] as usize;
        let i1 = tri.v_indices[1] as usize;
        let i2 = tri.v_indices[2] as usize;
        if i0 >= n || i1 >= n || i2 >= n {
            continue;
        }
        let p0 = &positions[i0];
        let p1 = &positions[i1];
        let p2 = &positions[i2];
        let ux = p1.x - p0.x;
        let uy = p1.y - p0.y;
        let uz = p1.z - p0.z;
        let vx = p2.x - p0.x;
        let vy = p2.y - p0.y;
        let vz = p2.z - p0.z;
        let cx = uy * vz - uz * vy;
        let cy = uz * vx - ux * vz;
        let cz = ux * vy - uy * vx;
        let l2 = cx * cx + cy * cy + cz * cz;
        if l2 <= 1.0e-16 || !l2.is_finite() {
            continue;
        }
        // area-weighted (use cross as-is)
        sums[i0][0] += cx;
        sums[i0][1] += cy;
        sums[i0][2] += cz;
        sums[i1][0] += cx;
        sums[i1][1] += cy;
        sums[i1][2] += cz;
        sums[i2][0] += cx;
        sums[i2][1] += cy;
        sums[i2][2] += cz;
    }
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let x = sums[i][0];
        let y = sums[i][1];
        let z = sums[i][2];
        let l2 = x * x + y * y + z * z;
        if l2 <= 1.0e-12 || !l2.is_finite() {
            out.push([0.0, 0.0, 1.0]);
        } else {
            let inv = 1.0 / l2.sqrt();
            out.push([x * inv, y * inv, z * inv]);
        }
    }
    out
}

fn compute_global_transforms(h: &W3dHierarchy) -> Vec<[f32; 16]> {
    let n = h.pivots.len();
    let mut globals: Vec<[f32; 16]> = vec![[0.0; 16]; n];
    for i in 0..n {
        let local = mat4_from_tr_quat(&h.pivots[i]);
        let g = if h.pivots[i].parent_idx != 0xFFFF_FFFF {
            let p = h.pivots[i].parent_idx as usize;
            mat4_mul(&globals[p], &local)
        } else {
            local
        };
        globals[i] = g;
    }
    globals
}

fn mat4_from_tr_quat(p: &W3dPivot) -> [f32; 16] {
    let x = p.rotation.q[0];
    let y = p.rotation.q[1];
    let z = p.rotation.q[2];
    let w = p.rotation.q[3];
    let xx = x * x;
    let yy = y * y;
    let zz = z * z;
    let xy = x * y;
    let xz = x * z;
    let yz = y * z;
    let wx = w * x;
    let wy = w * y;
    let wz = w * z;
    let m00 = 1.0 - 2.0 * (yy + zz);
    let m01 = 2.0 * (xy - wz);
    let m02 = 2.0 * (xz + wy);
    let m10 = 2.0 * (xy + wz);
    let m11 = 1.0 - 2.0 * (xx + zz);
    let m12 = 2.0 * (yz - wx);
    let m20 = 2.0 * (xz - wy);
    let m21 = 2.0 * (yz + wx);
    let m22 = 1.0 - 2.0 * (xx + yy);
    let tx = p.translation.x;
    let ty = p.translation.y;
    let tz = p.translation.z;
    [
        m00, m01, m02, 0.0, m10, m11, m12, 0.0, m20, m21, m22, 0.0, tx, ty, tz, 1.0,
    ]
}

fn mat4_mul(a: &[f32; 16], b: &[f32; 16]) -> [f32; 16] {
    let mut r = [0.0; 16];
    for i in 0..4 {
        for j in 0..4 {
            r[i * 4 + j] = a[i * 4 + 0] * b[0 * 4 + j]
                + a[i * 4 + 1] * b[1 * 4 + j]
                + a[i * 4 + 2] * b[2 * 4 + j]
                + a[i * 4 + 3] * b[3 * 4 + j];
        }
    }
    r
}

fn invert_rt_mat4(m: &[f32; 16]) -> [f32; 16] {
    // inverse of rotation-translation: R^T and -R^T t
    let r00 = m[0];
    let r01 = m[1];
    let r02 = m[2];
    let r10 = m[4];
    let r11 = m[5];
    let r12 = m[6];
    let r20 = m[8];
    let r21 = m[9];
    let r22 = m[10];
    let tx = m[12];
    let ty = m[13];
    let tz = m[14];
    let rt00 = r00;
    let rt01 = r10;
    let rt02 = r20;
    let rt10 = r01;
    let rt11 = r11;
    let rt12 = r21;
    let rt20 = r02;
    let rt21 = r12;
    let rt22 = r22;
    let itx = -(rt00 * tx + rt01 * ty + rt02 * tz);
    let ity = -(rt10 * tx + rt11 * ty + rt12 * tz);
    let itz = -(rt20 * tx + rt21 * ty + rt22 * tz);
    [
        rt00, rt01, rt02, 0.0, rt10, rt11, rt12, 0.0, rt20, rt21, rt22, 0.0, itx, ity, itz, 1.0,
    ]
}

fn write_f32_view(
    root: &mut JsonValue,
    bin: &mut Vec<u8>,
    buffer_index: usize,
    vals: &[f32],
) -> usize {
    let off = align_buffer(bin);
    for f in vals {
        bin.extend_from_slice(&f.to_le_bytes());
    }
    push_view_json(root, buffer_index, off as u32, (bin.len() - off) as u32)
}

fn export_animations(
    file: &W3dFile,
    root: &mut JsonValue,
    bin: &mut Vec<u8>,
    buffer_index: usize,
    joint_node_indices: &Option<Vec<usize>>,
    hierarchy_ref: Option<&W3dHierarchy>,
) -> Result<()> {
    if file.animations.is_empty() {
        return Ok(());
    }
    let nodes_for_pivots = if let Some(v) = joint_node_indices {
        v
    } else {
        return Ok(());
    };
    let hname = hierarchy_ref.map(|h| h.name()).unwrap_or_default();

    for anim in &file.animations {
        // Match animation to current hierarchy if named
        let anim_hname = anim.hierarchy_name();
        if !anim_hname.is_empty() && !hname.is_empty() && anim_hname != hname {
            continue;
        }

        // Ensure animations array exists only when we actually push
        if root.get("animations").is_none() {
            if let Some(obj) = root.as_object_mut() {
                obj.insert("animations".into(), json!([]));
            }
        }
        let mut anim_obj = json!({ "name": anim.name(), "samplers": [], "channels": [] });
        // Build per-pivot aggregation for translation (X,Y,Z) and rotation (Q)
        let mut trans_src: std::collections::HashMap<
            u16,
            (
                Option<&W3dAnimationChannel>,
                Option<&W3dAnimationChannel>,
                Option<&W3dAnimationChannel>,
            ),
        > = std::collections::HashMap::new();
        let mut quat_src: std::collections::HashMap<u16, &W3dAnimationChannel> =
            std::collections::HashMap::new();
        // include classic channels
        for ch in &anim.channels {
            match ch.flags as u16 {
                0 => {
                    // X
                    let entry = trans_src.entry(ch.pivot).or_insert((None, None, None));
                    entry.0 = Some(ch);
                }
                1 => {
                    // Y
                    let entry = trans_src.entry(ch.pivot).or_insert((None, None, None));
                    entry.1 = Some(ch);
                }
                2 => {
                    // Z
                    let entry = trans_src.entry(ch.pivot).or_insert((None, None, None));
                    entry.2 = Some(ch);
                }
                6 => {
                    // Q quaternion
                    quat_src.insert(ch.pivot, ch);
                }
                _ => {}
            }
        }
        // include densified extra channels (from timecoded/compressed)
        for ch in &anim.extra_channels {
            match ch.flags as u16 {
                0 => {
                    let entry = trans_src.entry(ch.pivot).or_insert((None, None, None));
                    entry.0 = Some(ch);
                }
                1 => {
                    let entry = trans_src.entry(ch.pivot).or_insert((None, None, None));
                    entry.1 = Some(ch);
                }
                2 => {
                    let entry = trans_src.entry(ch.pivot).or_insert((None, None, None));
                    entry.2 = Some(ch);
                }
                6 => {
                    quat_src.insert(ch.pivot, ch);
                }
                _ => {}
            }
        }

        // For each pivot with XYZ translation present, create sampler+channel
        for (pivot, (cx_opt, cy_opt, cz_opt)) in trans_src.into_iter() {
            // Ensure all X,Y,Z present
            let (cx, cy, cz) = match (cx_opt, cy_opt, cz_opt) {
                (Some(a), Some(b), Some(c)) => (a, b, c),
                _ => continue,
            };
            if cx.vector_len != 1 || cy.vector_len != 1 || cz.vector_len != 1 {
                continue;
            }
            let first = cx.first_frame.max(cy.first_frame).max(cz.first_frame) as u32;
            let last = cx.last_frame.min(cy.last_frame).min(cz.last_frame) as u32;
            if last < first {
                continue;
            }
            let frame_count = (last - first + 1) as usize;
            let mut times: Vec<f32> = Vec::with_capacity(frame_count);
            let mut values: Vec<f32> = Vec::with_capacity(frame_count * 3);
            let fps = anim.header.frame_rate as f32;
            for f in 0..frame_count {
                let frame = first + f as u32;
                times.push(frame as f32 / fps);
                let ix = (frame as i32 - cx.first_frame as i32) as usize;
                let iy = (frame as i32 - cy.first_frame as i32) as usize;
                let iz = (frame as i32 - cz.first_frame as i32) as usize;
                values.push(cx.data[ix]);
                values.push(cy.data[iy]);
                values.push(cz.data[iz]);
            }
            let t_view = write_f32_view(root, bin, buffer_index, &times);
            let v_view = write_f32_view(root, bin, buffer_index, &values);
            let (tmin, tmax) = times
                .iter()
                .fold((f32::INFINITY, f32::NEG_INFINITY), |(mn, mx), &v| {
                    (mn.min(v), mx.max(v))
                });
            let t_acc =
                push_accessor_scalar_f32_with_bounds(root, t_view, times.len() as u32, tmin, tmax);
            let v_acc = push_accessor_vec3_json(root, v_view, frame_count as u32);
            // Add sampler
            let samplers = anim_obj
                .get_mut("samplers")
                .and_then(|v| v.as_array_mut())
                .ok_or_else(|| anyhow::anyhow!("glTF animation missing samplers array"))?;
            let s_idx = samplers.len();
            samplers.push(json!({ "input": t_acc, "output": v_acc, "interpolation": "LINEAR" }));
            // Channel
            let channels = anim_obj
                .get_mut("channels")
                .and_then(|v| v.as_array_mut())
                .ok_or_else(|| anyhow::anyhow!("glTF animation missing channels array"))?;
            let node_index = *nodes_for_pivots.get(pivot as usize).unwrap_or(&0usize);
            channels.push(json!({ "sampler": s_idx, "target": { "node": node_index, "path": "translation" } }));
        }

        // Rotation tracks: prefer quaternion; if absent but Euler XR/YR/ZR present, synthesize quaternions per frame
        let quat_pivots: std::collections::HashSet<u16> = quat_src.keys().copied().collect();
        for (pivot, cq) in quat_src.into_iter() {
            if cq.vector_len != 4 {
                continue;
            }
            let first = cq.first_frame as u32;
            let last = cq.last_frame as u32;
            if last < first {
                continue;
            }
            let frame_count = (last - first + 1) as usize;
            let mut times: Vec<f32> = Vec::with_capacity(frame_count);
            let mut values: Vec<f32> = Vec::with_capacity(frame_count * 4);
            let fps = anim.header.frame_rate as f32;
            for i in 0..frame_count {
                let frame = first + i as u32;
                times.push(frame as f32 / fps);
                let base = (i + (first as usize - cq.first_frame as usize)) * 4;
                // x,y,z,w already in file order
                values.extend_from_slice(&[
                    cq.data[base + 0],
                    cq.data[base + 1],
                    cq.data[base + 2],
                    cq.data[base + 3],
                ]);
            }
            let t_view = write_f32_view(root, bin, buffer_index, &times);
            let v_view = write_f32_view(root, bin, buffer_index, &values);
            let (tmin, tmax) = times
                .iter()
                .fold((f32::INFINITY, f32::NEG_INFINITY), |(mn, mx), &v| {
                    (mn.min(v), mx.max(v))
                });
            let t_acc =
                push_accessor_scalar_f32_with_bounds(root, t_view, times.len() as u32, tmin, tmax);
            let v_acc = push_accessor_vec4_f32_json(root, v_view, frame_count as u32);
            let samplers = anim_obj
                .get_mut("samplers")
                .and_then(|v| v.as_array_mut())
                .ok_or_else(|| anyhow::anyhow!("glTF animation missing samplers array"))?;
            let s_idx = samplers.len();
            samplers.push(json!({ "input": t_acc, "output": v_acc, "interpolation": "LINEAR" }));
            let channels = anim_obj
                .get_mut("channels")
                .and_then(|v| v.as_array_mut())
                .ok_or_else(|| anyhow::anyhow!("glTF animation missing channels array"))?;
            let node_index = *nodes_for_pivots.get(pivot as usize).unwrap_or(&0usize);
            channels.push(
                json!({ "sampler": s_idx, "target": { "node": node_index, "path": "rotation" } }),
            );
        }

        // Fallback Euler rotation to quaternion if no Q channel exists for that pivot but XR/YR/ZR channels do
        // Look through original channels to find XR/YR/ZR sets
        use std::collections::HashMap;
        let mut euler_map: HashMap<
            u16,
            (
                Option<&W3dAnimationChannel>,
                Option<&W3dAnimationChannel>,
                Option<&W3dAnimationChannel>,
            ),
        > = HashMap::new();
        for ch in &anim.channels {
            match ch.flags as u16 {
                3 => {
                    let e = euler_map.entry(ch.pivot).or_insert((None, None, None));
                    e.0 = Some(ch);
                } // XR
                4 => {
                    let e = euler_map.entry(ch.pivot).or_insert((None, None, None));
                    e.1 = Some(ch);
                } // YR
                5 => {
                    let e = euler_map.entry(ch.pivot).or_insert((None, None, None));
                    e.2 = Some(ch);
                } // ZR
                _ => {}
            }
        }
        for (pivot, (xr, yr, zr)) in euler_map.into_iter() {
            if quat_pivots.contains(&pivot) {
                continue;
            } // already have quaternion
            let (xr, yr, zr) = match (xr, yr, zr) {
                (Some(a), Some(b), Some(c)) => (a, b, c),
                _ => continue,
            };
            if xr.vector_len != 1 || yr.vector_len != 1 || zr.vector_len != 1 {
                continue;
            }
            // Determine overlapping frame range
            let first = xr.first_frame.max(yr.first_frame).max(zr.first_frame) as u32;
            let last = xr.last_frame.min(yr.last_frame).min(zr.last_frame) as u32;
            if last < first {
                continue;
            }
            let frame_count = (last - first + 1) as usize;
            let mut times: Vec<f32> = Vec::with_capacity(frame_count);
            let mut values: Vec<f32> = Vec::with_capacity(frame_count * 4);
            let fps = anim.header.frame_rate as f32;
            for i in 0..frame_count {
                let frame = first + i as u32;
                times.push(frame as f32 / fps);
                let ix = (frame as i32 - xr.first_frame as i32) as usize;
                let iy = (frame as i32 - yr.first_frame as i32) as usize;
                let iz = (frame as i32 - zr.first_frame as i32) as usize;
                let rx = xr.data[ix];
                let ry = yr.data[iy];
                let rz = zr.data[iz];
                // Convert Euler (XYZ order, radians assumed) to quaternion
                let (sx, cx) = (0.5 * rx).sin_cos();
                let (sy, cy) = (0.5 * ry).sin_cos();
                let (sz, cz) = (0.5 * rz).sin_cos();
                let qx = sx * cy * cz + cx * sy * sz;
                let qy = cx * sy * cz - sx * cy * sz;
                let qz = cx * cy * sz + sx * sy * cz;
                let qw = cx * cy * cz - sx * sy * sz;
                values.extend_from_slice(&[qx, qy, qz, qw]);
            }
            let t_view = write_f32_view(root, bin, buffer_index, &times);
            let v_view = write_f32_view(root, bin, buffer_index, &values);
            let t_acc = push_accessor_scalar_f32_json(root, t_view, times.len() as u32);
            let v_acc = push_accessor_vec4_f32_json(root, v_view, frame_count as u32);
            let samplers = anim_obj
                .get_mut("samplers")
                .and_then(|v| v.as_array_mut())
                .ok_or_else(|| anyhow::anyhow!("glTF animation missing samplers array"))?;
            let s_idx = samplers.len();
            samplers.push(json!({ "input": t_acc, "output": v_acc, "interpolation": "LINEAR" }));
            let channels = anim_obj
                .get_mut("channels")
                .and_then(|v| v.as_array_mut())
                .ok_or_else(|| anyhow::anyhow!("glTF animation missing channels array"))?;
            let node_index = *nodes_for_pivots.get(pivot as usize).unwrap_or(&0usize);
            channels.push(
                json!({ "sampler": s_idx, "target": { "node": node_index, "path": "rotation" } }),
            );
        }

        // Morph animations: drive primitive weights if morph targets exist
        if !anim.morph_tracks.is_empty() {
            // For simplicity: apply morph animation to all mesh primitives in the scene
            // Build a map from morph target name to weight index
            let mut target_name_to_index: std::collections::HashMap<String, usize> =
                std::collections::HashMap::new();
            if let Some(meshes) = root.get("meshes").and_then(|v| v.as_array()) {
                if let Some(first_primitive) = meshes
                    .get(0)
                    .and_then(|m| m.get("primitives"))
                    .and_then(|p| p.as_array())
                    .and_then(|a| a.get(0))
                {
                    if let Some(_weights) =
                        first_primitive.get("weights").and_then(|w| w.as_array())
                    {
                        if let Some(names) = first_primitive
                            .get("attributes")
                            .and_then(|a| a.get("_MORPH_TARGET_NAMES"))
                            .and_then(|n| n.as_array())
                        {
                            for (i, n) in names.iter().enumerate() {
                                if let Some(s) = n.as_str() {
                                    target_name_to_index.insert(s.to_string(), i);
                                }
                            }
                            // Build times and weight arrays per track index
                            let mut sampler_inputs: Vec<Vec<f32>> = vec![Vec::new(); names.len()];
                            let mut sampler_outputs: Vec<Vec<f32>> = vec![Vec::new(); names.len()];
                            for tr in &anim.morph_tracks {
                                if let Some(&idx) = target_name_to_index.get(&tr.target_name) {
                                    let mut times = Vec::with_capacity(tr.keys.len());
                                    let mut vals = Vec::with_capacity(tr.keys.len());
                                    let fps = anim.header.frame_rate as f32;
                                    for k in &tr.keys {
                                        times.push(k.frame as f32 / fps);
                                        vals.push(k.weight);
                                    }
                                    sampler_inputs[idx] = times;
                                    sampler_outputs[idx] = vals;
                                }
                            }
                            // Create one animation sampler per target index and a channel targeting "weights"
                            for (idx, (times, vals)) in sampler_inputs
                                .into_iter()
                                .zip(sampler_outputs.into_iter())
                                .enumerate()
                            {
                                if times.is_empty() {
                                    continue;
                                }
                                let t_view = write_f32_view(root, bin, buffer_index, &times);
                                let v_view = write_f32_view(root, bin, buffer_index, &vals);
                                let (tmin, tmax) = times
                                    .iter()
                                    .fold((f32::INFINITY, f32::NEG_INFINITY), |(mn, mx), &v| {
                                        (mn.min(v), mx.max(v))
                                    });
                                let t_acc = push_accessor_scalar_f32_with_bounds(
                                    root,
                                    t_view,
                                    times.len() as u32,
                                    tmin,
                                    tmax,
                                );
                                let v_acc =
                                    push_accessor_scalar_f32_json(root, v_view, vals.len() as u32);
                                let samplers = anim_obj
                                    .get_mut("samplers")
                                    .and_then(|v| v.as_array_mut())
                                    .ok_or_else(|| {
                                        anyhow::anyhow!("glTF animation missing samplers array")
                                    })?;
                                let s_idx = samplers.len();
                                samplers.push(json!({ "input": t_acc, "output": v_acc, "interpolation": "LINEAR" }));
                                let channels = anim_obj
                                    .get_mut("channels")
                                    .and_then(|v| v.as_array_mut())
                                    .ok_or_else(|| {
                                        anyhow::anyhow!("glTF animation missing channels array")
                                    })?;
                                // Route to node 0 (first mesh node) for now
                                let node_index = 0usize;
                                channels.push(json!({ "sampler": s_idx, "target": { "node": node_index, "path": "weights", "extensions": {"_targetMorphIndex": idx} } }));
                            }
                        }
                    }
                }
            }
        }

        // Visibility (bit) channels -> animate node scale between [1,1,1] and [0,0,0]
        if !anim.bit_channels.is_empty() {
            for bch in &anim.bit_channels {
                let pivot = bch.pivot as usize;
                if pivot >= nodes_for_pivots.len() {
                    continue;
                }
                let node_index = nodes_for_pivots[pivot];
                let first = bch.first_frame as u32;
                let last = bch.last_frame as u32;
                if last < first {
                    continue;
                }
                let frame_count = (last - first + 1) as usize;
                let mut times: Vec<f32> = Vec::with_capacity(frame_count);
                let mut values: Vec<f32> = Vec::with_capacity(frame_count * 3);
                let fps = anim.header.frame_rate as f32;
                // decode bit stream
                for i in 0..frame_count {
                    let frame = first + i as u32;
                    times.push(frame as f32 / fps);
                    let bit_index = i;
                    let byte_index = bit_index / 8;
                    let bit_in_byte = bit_index % 8;
                    let visible = if byte_index < bch.data.len() {
                        ((bch.data[byte_index] >> bit_in_byte) & 1) != 0
                    } else {
                        bch.default_val != 0
                    };
                    if visible {
                        values.extend_from_slice(&[1.0, 1.0, 1.0]);
                    } else {
                        values.extend_from_slice(&[0.0, 0.0, 0.0]);
                    }
                }
                let t_view = write_f32_view(root, bin, buffer_index, &times);
                let v_view = write_f32_view(root, bin, buffer_index, &values);
                let (tmin, tmax) = times
                    .iter()
                    .fold((f32::INFINITY, f32::NEG_INFINITY), |(mn, mx), &v| {
                        (mn.min(v), mx.max(v))
                    });
                let t_acc = push_accessor_scalar_f32_with_bounds(
                    root,
                    t_view,
                    times.len() as u32,
                    tmin,
                    tmax,
                );
                let v_acc = push_accessor_vec3_f32_json(root, v_view, frame_count as u32);
                let samplers = anim_obj
                    .get_mut("samplers")
                    .and_then(|v| v.as_array_mut())
                    .ok_or_else(|| anyhow::anyhow!("glTF animation missing samplers array"))?;
                let s_idx = samplers.len();
                samplers.push(json!({ "input": t_acc, "output": v_acc, "interpolation": "STEP" }));
                let channels = anim_obj
                    .get_mut("channels")
                    .and_then(|v| v.as_array_mut())
                    .ok_or_else(|| anyhow::anyhow!("glTF animation missing channels array"))?;
                channels.push(
                    json!({ "sampler": s_idx, "target": { "node": node_index, "path": "scale" } }),
                );
            }
        }

        // Push animation if it has channels
        let channel_count = anim_obj
            .get("channels")
            .and_then(|v| v.as_array())
            .map(|a| a.len())
            .unwrap_or(0);
        if channel_count > 0 {
            let animations = root
                .get_mut("animations")
                .and_then(|v| v.as_array_mut())
                .ok_or_else(|| anyhow::anyhow!("glTF root missing animations array"))?;
            animations.push(anim_obj);
        }
    }
    Ok(())
}

// accessors & views moved to writer_buffers.rs

#[cfg(test)]
mod tests {
    use super::*;

    fn triangle() -> W3dMesh {
        W3dMesh {
            vertices: vec![
                W3dVector::zero(),
                W3dVector::new(1., 0., 0.),
                W3dVector::new(0., 1., 0.),
            ],
            triangles: vec![W3dTriangle::new(0, 1, 2)],
            material_passes: vec![W3dMaterialPass {
                texture_stages: vec![W3dTextureStage {
                    tex_coords: vec![W3dTexCoord::new(0.25, 0.25); 3],
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    #[test]
    fn regenerated_normals_have_one_entry_per_vertex_and_leave_uvs_intact() {
        for source_count in [0, 1, 4] {
            let mut mesh = triangle();
            mesh.normals = vec![W3dVector::new(0., 1., 0.); source_count];
            let file = W3dFile {
                meshes: vec![mesh],
                lights: vec![W3dLight::default()],
                ..Default::default()
            };
            let (doc, bin) = convert_to_gltf(&file).unwrap();
            assert_eq!(doc["scenes"][0]["nodes"], json!([0, 1]));
            assert_eq!(
                doc["nodes"][0]["extensions"]["KHR_lights_punctual"]["light"],
                0
            );
            assert_eq!(doc["nodes"][1]["mesh"], 0);
            let prim = &doc["meshes"][0]["primitives"][0];
            assert_eq!(
                prim["attributes"],
                json!({"POSITION":0,"NORMAL":1,"TEXCOORD_0":2})
            );
            assert_eq!(doc["accessors"][1]["count"], 3);
            assert_eq!(doc["accessors"][1]["bufferView"], 0);
            assert_eq!(doc["bufferViews"][0]["byteOffset"], 36);
            assert_eq!(doc["bufferViews"][0]["byteLength"], 36);
            assert_eq!(doc["bufferViews"][1]["byteOffset"], 72);
            for normal in bin[36..72].chunks_exact(12) {
                assert_eq!(normal, [0f32, 0., 1.].map(f32::to_le_bytes).as_flattened());
            }
            for uv in bin[72..96].chunks_exact(8) {
                assert_eq!(uv, [0.25f32, 0.75].map(f32::to_le_bytes).as_flattened());
            }
            assert_eq!(&bin[96..], &[0, 0, 1, 0, 2, 0, 0, 0]);
            assert_eq!(doc["bufferViews"][3]["byteLength"], 8);
            assert_eq!(doc["buffers"][0]["byteLength"], 104);
        }
    }

    #[test]
    fn material_groups_share_morph_targets_and_align_each_index_view() {
        let mut mesh = triangle();
        mesh.triangles.push(W3dTriangle::new(1, 2, 0));
        mesh.per_tri_materials = Some(vec![1, 0]);
        mesh.materials = vec![W3dMaterial3::default(); 2];
        mesh.morph_targets.push(W3dMorphTarget {
            weight: 0.5,
            deltas: vec![[0., 0., 1.]; 3],
            ..Default::default()
        });
        let (doc, bin) = convert_to_gltf(&W3dFile {
            meshes: vec![mesh],
            ..Default::default()
        })
        .unwrap();
        let primitives = doc["meshes"][0]["primitives"].as_array().unwrap();
        assert_eq!(primitives.len(), 2);
        for (i, prim) in primitives.iter().enumerate() {
            assert_eq!(prim["material"], json!(i));
            assert_eq!(prim["indices"], json!(4 + i));
            assert_eq!(prim["targets"], json!([{"POSITION":3}]));
            assert_eq!(prim["weights"], json!([0.5]));
            assert_eq!(doc["bufferViews"][4 + i]["byteOffset"], json!(132 + i * 8));
            assert_eq!(doc["bufferViews"][4 + i]["byteLength"], 6);
        }
        assert_eq!(&bin[132..], &[1, 0, 2, 0, 0, 0, 0, 0, 0, 0, 1, 0, 2, 0]);
        assert!(doc.get("animations").is_none());
        assert!(doc.get("skins").is_none());
    }
}
