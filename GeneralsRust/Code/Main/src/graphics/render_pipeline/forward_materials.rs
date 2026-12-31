#![allow(
    unused_imports,
    unused_variables,
    dead_code,
    non_snake_case,
    unused_mut,
    unused_assignments,
    clippy::all
)]
use super::*;

/// A W3D material pass may carry one texture/shader ID for the whole mesh or
/// one ID for each polygon. C++ `MeshModelClass::read_texture_ids` installs
/// the latter on individual polygons (meshmdlio.cpp); the renderer must draw
/// each polygon once with its own material state.
#[derive(Clone, Debug, Hash, PartialEq, Eq)]
struct FaceMaterialKey {
    shader_id: Option<u32>,
    stage_texture_ids: Vec<Option<u32>>,
}

#[derive(Debug)]
struct FaceMaterialBatch {
    shader_id: Option<u32>,
    stage_texture_ids: Vec<Option<u32>>,
    /// Indices into the converted `MeshModelClass::triangles` array.
    faces: Vec<u32>,
}

fn face_material_id(ids: &[u32], source_face: usize, source_face_count: usize) -> Option<u32> {
    let id = if ids.len() == source_face_count {
        ids.get(source_face)
    } else {
        ids.first()
    }?;
    (*id != u32::MAX).then_some(*id)
}

fn plan_face_material_batches(
    mesh: &crate::assets::models::W3DMesh,
    pass_index: usize,
    source_face_indices: &[usize],
) -> Vec<FaceMaterialBatch> {
    let mut batches = Vec::<FaceMaterialBatch>::new();
    let mut by_key = HashMap::<FaceMaterialKey, usize>::new();
    let source_face_count = mesh.indices.len() / 3;
    let shader_ids = mesh
        .per_pass_shader_ids
        .get(pass_index)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let stages = mesh
        .per_pass_stage_texture_ids
        .get(pass_index)
        .filter(|stages| stages.iter().any(|ids| !ids.is_empty()));

    for (converted_face, &source_face) in source_face_indices.iter().enumerate() {
        let key = FaceMaterialKey {
            shader_id: face_material_id(shader_ids, source_face, source_face_count),
            stage_texture_ids: stages
                .into_iter()
                .flatten()
                .map(|ids| face_material_id(ids, source_face, source_face_count))
                .collect(),
        };
        let batch_index = *by_key.entry(key.clone()).or_insert_with(|| {
            let index = batches.len();
            batches.push(FaceMaterialBatch {
                shader_id: key.shader_id,
                stage_texture_ids: key.stage_texture_ids,
                faces: Vec::new(),
            });
            index
        });
        batches[batch_index].faces.push(converted_face as u32);
    }
    batches
}

#[cfg(test)]
mod face_material_tests {
    use super::*;

    #[test]
    fn per_face_texture_ids_partition_faces_without_duplication() {
        let mut mesh = crate::assets::models::W3DMesh::new("three_faces".to_string());
        mesh.indices = vec![0, 1, 2, 0, 2, 3, 1, 2, 3];
        mesh.per_pass_stage_texture_ids = vec![vec![vec![2, 7, 2]]];
        mesh.per_pass_shader_ids = vec![vec![0, 1, 0]];

        let batches = plan_face_material_batches(&mesh, 0, &[0, 1, 2]);
        assert_eq!(batches.len(), 2);
        assert_eq!(batches[0].stage_texture_ids, vec![Some(2)]);
        assert_eq!(batches[0].shader_id, Some(0));
        assert_eq!(batches[0].faces, vec![0, 2]);
        assert_eq!(batches[1].stage_texture_ids, vec![Some(7)]);
        assert_eq!(batches[1].shader_id, Some(1));
        assert_eq!(batches[1].faces, vec![1]);
    }

    #[test]
    fn scalar_stage_ids_apply_to_every_retained_source_face() {
        let mut mesh = crate::assets::models::W3DMesh::new("three_faces".to_string());
        mesh.indices = vec![0, 1, 2, 0, 2, 3, 1, 2, 3];
        mesh.per_pass_stage_texture_ids = vec![vec![vec![2, 7, 2], vec![9]]];
        mesh.per_pass_shader_ids = vec![vec![4]];

        let batches = plan_face_material_batches(&mesh, 0, &[0, 2]);
        assert_eq!(batches.len(), 1);
        assert_eq!(batches[0].shader_id, Some(4));
        assert_eq!(batches[0].stage_texture_ids, vec![Some(2), Some(9)]);
        assert_eq!(batches[0].faces, vec![0, 1]);
    }

    #[test]
    fn retail_command_center_preserves_its_polygon_texture_ids_when_available() {
        let Some(path) = crate::assets::mesh_asset_resolve::find_filesystem_w3d_with_resolver(
            "ABBtCmdHQ",
            &mut crate::assets::LiveAssetResolver::new(
                crate::assets::resolver::default_asset_roots(),
            ),
        ) else {
            eprintln!("skip: retail ABBtCmdHQ.W3D is not available on disk");
            return;
        };
        let model = crate::assets::models::W3DLoader::new()
            .load_model_from_path(&path)
            .expect("retail Command Center W3D should parse");
        let mesh = model
            .meshes
            .iter()
            .find(|mesh| {
                mesh.per_pass_stage_texture_ids
                    .iter()
                    .flatten()
                    .any(|ids| ids.len() == 474)
            })
            .expect("retail Command Center has a 474-polygon texture stage");
        let ids = mesh
            .per_pass_stage_texture_ids
            .iter()
            .flatten()
            .find(|ids| ids.len() == 474)
            .unwrap();
        assert!(
            !mesh.passes.is_empty(),
            "retail mesh must take the authored pass path"
        );
        assert_eq!(mesh.indices.len() / 3, 474);
        let source_faces: Vec<usize> = (0..mesh.indices.len() / 3).collect();
        let batches = plan_face_material_batches(mesh, 0, &source_faces);
        assert_eq!(batches.len(), 23);
        assert!(batches.iter().all(|batch| {
            batch.stage_texture_ids[0]
                .and_then(|id| mesh.texture_name_from_library(id))
                .is_some_and(ForwardPass::is_valid_texture_name)
        }));
        let mut seen = vec![false; source_faces.len()];
        for batch in &batches {
            for &face in &batch.faces {
                assert!(!std::mem::replace(&mut seen[face as usize], true));
                assert_eq!(batch.stage_texture_ids[0], Some(ids[face as usize]));
            }
        }
        assert!(seen.into_iter().all(|drawn| drawn));
    }
}

#[derive(Clone, Copy)]
enum TextureDrain {
    Live,
    LoadingScreen,
}

/// A borrowed view keeps queue membership and FIFO order on the same pass.
struct TextureRequests<'a> {
    pending: &'a mut VecDeque<String>,
    queued: &'a mut HashSet<String>,
    resident: &'a HashMap<String, Arc<TextureClass>>,
}

impl TextureRequests<'_> {
    fn enqueue(&mut self, name: &str) -> bool {
        // The archive resolves these sentinels to default_white without
        // caching the requested name. They could otherwise retry forever.
        let name = name.trim();
        if name.is_empty() || name.eq_ignore_ascii_case("none") {
            return false;
        }
        let key = name.to_lowercase();
        if self.resident.contains_key(&key) || !self.queued.insert(key) {
            return false;
        }
        self.pending.push_back(name.to_owned());
        true
    }

    fn warm_model<'a>(&mut self, names: impl Iterator<Item = &'a str>) {
        // Repeated mesh references and resident textures cost no queue slots.
        // Bound the scan as well, even for a large, fully resident model.
        let mut slots = ForwardPass::SPECULATIVE_TEXTURE_LIMIT
            .saturating_sub(self.pending.len())
            .min(12);
        if slots == 0 {
            return;
        }
        for name in names.take(64) {
            if ForwardPass::is_valid_texture_name(name.trim()) && self.enqueue(name) {
                slots -= 1;
                if slots == 0 {
                    break;
                }
            }
        }
    }
}

impl ForwardPass {
    pub(super) fn build_mesh_model(
        &mut self,
        cache_key: &str,
        mesh: &crate::assets::models::W3DMesh,
        material: &W3DMaterial,
    ) -> Result<MeshModelClass> {
        let mut model = MeshModelClass::new(cache_key);
        let axis = if mesh.vertices_in_render_space {
            Mat4::IDENTITY
        } else {
            gameplay_to_render_axis_matrix()
        };

        model.vertices = mesh
            .vertices
            .iter()
            .map(|v| {
                let pos = axis.transform_point3(Vec3::from_array(v.position));
                W3dVectorStruct {
                    x: pos.x,
                    y: pos.y,
                    z: pos.z,
                }
            })
            .collect();
        model.normals = mesh
            .vertices
            .iter()
            .map(|v| {
                let normal = axis
                    .transform_vector3(Vec3::from_array(v.normal))
                    .normalize_or_zero();
                W3dVectorStruct {
                    x: normal.x,
                    y: normal.y,
                    z: normal.z,
                }
            })
            .collect();

        if mesh.has_explicit_vertex_colors && !mesh.vertices.is_empty() {
            let mut color_sum = Vec4::ZERO;
            for vertex in &mesh.vertices {
                color_sum += Vec4::new(
                    vertex.color[0],
                    vertex.color[1],
                    vertex.color[2],
                    vertex.color[3],
                );
            }
            let inv = 1.0 / mesh.vertices.len() as f32;
            let avg = color_sum * inv;
            if avg.x.max(avg.y).max(avg.z) <= 0.05 {
                if self.diagnostics.low_vertex_color_warnings < 20 {
                    self.diagnostics.low_vertex_color_warnings += 1;
                    warn!(
                        "Mesh '{}' has explicit vertex colors but near-black average ({:.3},{:.3},{:.3},{:.3}); model '{}'",
                        mesh.name, avg.x, avg.y, avg.z, avg.w, cache_key
                    );
                }
            } else if self.diagnostics.explicit_vertex_color_debugs < 8 {
                self.diagnostics.explicit_vertex_color_debugs += 1;
                debug!(
                    "Mesh '{}' explicit vertex-color average ({:.3},{:.3},{:.3},{:.3})",
                    mesh.name, avg.x, avg.y, avg.z, avg.w
                );
            }
        }

        model.stage_texture_coords = mesh
            .stage_texcoords
            .iter()
            .map(|layer| {
                layer
                    .iter()
                    .map(|uv| W3dTexCoordStruct { u: uv[0], v: uv[1] })
                    .collect()
            })
            .collect();

        model.stage_uv_sources = mesh.stage_uv_channels.clone();

        model.texture_coords = if let Some(stage0) = model.stage_texture_coords.first() {
            stage0.clone()
        } else {
            mesh.vertices
                .iter()
                .map(|v| W3dTexCoordStruct {
                    u: v.uv[0],
                    v: v.uv[1],
                })
                .collect()
        };
        if model.stage_texture_coords.is_empty() && !model.texture_coords.is_empty() {
            model
                .stage_texture_coords
                .push(model.texture_coords.clone());
        }
        let (source_face_indices, triangles): (Vec<usize>, Vec<W3dTriangleStruct>) = mesh
            .indices
            .chunks(3)
            .enumerate()
            .filter_map(|(source_face, chunk)| {
                if chunk.len() != 3 {
                    return None;
                }
                let i0 = chunk[0] as usize;
                let i1 = chunk[1] as usize;
                let i2 = chunk[2] as usize;
                if i0 >= mesh.vertices.len()
                    || i1 >= mesh.vertices.len()
                    || i2 >= mesh.vertices.len()
                {
                    return None;
                }

                let p0 = axis.transform_point3(Vec3::from_array(mesh.vertices[i0].position));
                let p1 = axis.transform_point3(Vec3::from_array(mesh.vertices[i1].position));
                let p2 = axis.transform_point3(Vec3::from_array(mesh.vertices[i2].position));

                let normal = (p1 - p0).cross(p2 - p0);
                let (normal_vec, distance) = if normal.length_squared() > f32::EPSILON {
                    let n = normal.normalize();
                    (n, n.dot(p0))
                } else {
                    (Vec3::Y, 0.0)
                };

                Some((
                    source_face,
                    W3dTriangleStruct {
                        vindex: [chunk[0], chunk[1], chunk[2]],
                        attributes: 0,
                        normal: W3dVectorStruct {
                            x: normal_vec.x,
                            y: normal_vec.y,
                            z: normal_vec.z,
                        },
                        distance,
                    },
                ))
            })
            .unzip();
        model.triangles = triangles;

        model.vertex_count = model.vertices.len() as u32;
        model.index_count = (model.triangles.len() * 3) as u32;
        let (pass_count, vertex_material_count, shader_count, texture_count) =
            if !mesh.passes.is_empty() {
                let texture_total = mesh
                    .per_pass_stage_texture_names
                    .iter()
                    .flat_map(|stages| stages.iter())
                    .map(|names| names.len() as u32)
                    .sum::<u32>();
                (
                    mesh.passes.len() as u32,
                    mesh.vertex_materials.len() as u32,
                    mesh.shaders.len() as u32,
                    texture_total,
                )
            } else {
                (
                    1,
                    1,
                    1,
                    if material.texture_name.is_some() {
                        1
                    } else {
                        0
                    },
                )
            };

        model.material_info = Some(W3dMaterialInfoStruct {
            pass_count,
            vert_matl_count: vertex_material_count.max(1),
            shader_count: shader_count.max(1),
            texture_count,
        });

        if !mesh.vertex_materials.is_empty() {
            model.vertex_materials = mesh.vertex_materials.clone();
        } else {
            model.vertex_materials = vec![Self::build_w3d_vertex_material(material)];
        }

        if !mesh.shaders.is_empty() {
            model.shaders = mesh.shaders.clone();
        }

        if let Some(influences) = &mesh.vertex_influences {
            model.set_vertex_influences(influences.clone());
        }
        model.per_stage_face_texcoord_ids = mesh.per_stage_face_texcoord_ids.clone();

        if !mesh.passes.is_empty() {
            let vertex_material_cache = self.build_vertex_material_cache(mesh, material);
            let mut passes = Vec::with_capacity(mesh.passes.len());
            for pass_index in 0..mesh.passes.len() {
                for batch in plan_face_material_batches(mesh, pass_index, &source_face_indices) {
                    if let Some(mut pass) = self.build_material_pass_from_mesh(
                        mesh,
                        pass_index,
                        &vertex_material_cache,
                        &batch,
                    )? {
                        if passes.len() == pass_index {
                            passes.push(pass.clone());
                        }
                        pass.set_pass_index(model.material_batches.len());
                        model.material_batches.push(
                            ww3d_renderer_3d::rendering::mesh_system::MeshMaterialBatch {
                                source_pass_index: pass_index,
                                material_pass: pass,
                                face_indices: batch.faces,
                            },
                        );
                    }
                }
            }
            if passes.is_empty() {
                passes.push(self.build_material_pass(material)?);
            }
            model.material_passes = passes;
        } else {
            model.material_passes = vec![self.build_material_pass(material)?];
        }

        Ok(model)
    }

    pub(super) fn build_material_pass(
        &mut self,
        material: &W3DMaterial,
    ) -> Result<MaterialPassClass> {
        let mut pass = MaterialPassClass::new();
        // Simple single-material path: no mesh header, so the C++ default
        // `lighting_enabled = true` applies (meshmdlio.cpp:1801).
        let mut vertex_material = Self::build_vertex_material(material);
        vertex_material.use_lighting = true;
        pass.vertex_material = Some(Arc::new(vertex_material));
        pass.set_shader(Self::shader_for_material(material));

        if let Some(texture_name) = material_stage_texture(material, 0) {
            if let Some(texture) = self.ensure_texture(texture_name)? {
                pass.set_texture(0, texture);
            }
        }

        for stage in 1..4 {
            if let Some(texture_name) = material_stage_texture(material, stage) {
                if let Some(texture) = self.ensure_texture(texture_name)? {
                    pass.set_texture(stage, texture);
                }
            }
        }

        Ok(pass)
    }

    pub(super) fn build_vertex_material_cache(
        &self,
        mesh: &crate::assets::models::W3DMesh,
        fallback: &W3DMaterial,
    ) -> Vec<Arc<VertexMaterialClass>> {
        if mesh.vertex_materials.is_empty() {
            return vec![Arc::new(Self::build_vertex_material(fallback))];
        }

        mesh.vertex_materials
            .iter()
            .enumerate()
            .map(|(index, material)| {
                let name = format!("{}_VM{}", mesh.name, index);
                Arc::new(VertexMaterialClass::from_w3d_material(&name, material))
            })
            .collect()
    }

    pub(super) fn build_material_pass_from_mesh(
        &mut self,
        mesh: &crate::assets::models::W3DMesh,
        pass_index: usize,
        vertex_materials: &[Arc<VertexMaterialClass>],
        face_batch: &FaceMaterialBatch,
    ) -> Result<Option<MaterialPassClass>> {
        if pass_index >= mesh.passes.len() {
            return Ok(None);
        }

        let mut pass = MaterialPassClass::new();
        Self::assign_vertex_material_for_pass(&mut pass, mesh, pass_index, vertex_materials);
        if let Some(shader_id_list) = mesh.per_pass_shader_ids.get(pass_index) {
            if let Some(shader_id) = face_batch
                .shader_id
                .or_else(|| shader_id_list.first().copied())
            {
                if let Some(shader_struct) = mesh.shaders.get(shader_id as usize) {
                    pass.shader = ShaderClass::from_w3d_shader(shader_struct);
                }
            }
        } else if let Some(shader_struct) = mesh.shaders.first() {
            pass.shader = ShaderClass::from_w3d_shader(shader_struct);
        } else {
            pass.set_shader(Self::shader_for_material(&mesh.material));
        }
        // C++ MeshModelClass::Load_W3D: W3D_MESH_FLAG_TWO_SIDED (0x2000)
        // disables backface culling on flags, foliage, glass, and muzzle cones.
        if mesh.is_source_two_sided() {
            pass.shader.set_cull_mode(
                ww3d_renderer_3d::rendering::shader_system::shader::CullModeType::Disable,
            );
        }

        if pass.shader.get_color_mask()
            == ww3d_renderer_3d::rendering::shader_system::shader::ColorMaskType::Disable
        {
            if self.diagnostics.disabled_color_mask_warnings < 40 {
                self.diagnostics.disabled_color_mask_warnings += 1;
                warn!(
                    "Shader color mask disabled for mesh='{}' pass={} (shader_bits=0x{:08X})",
                    mesh.name,
                    pass_index,
                    pass.shader.get_bits()
                );
            }
        }

        let has_bound_texture = if face_batch.stage_texture_ids.is_empty() {
            self.assign_stage_textures_for_pass(&mut pass, mesh, pass_index)?
        } else {
            self.assign_stage_textures_for_face_batch(
                &mut pass,
                mesh,
                pass_index,
                &face_batch.stage_texture_ids,
            )?
        };
        if !has_bound_texture {
            // Masts and rails that never name a texture are painted by their
            // material alone. A name that cannot be found still shows magenta.
            pass.set_texture(0, self.ensure_plain_texture()?);
        }
        Self::assign_vertex_colors_for_pass(&mut pass, mesh, pass_index);
        Self::configure_vertex_material_for_pass(&mut pass, mesh);
        Self::assign_mapper_for_pass(&mut pass, mesh, pass_index);
        pass.pass_index = pass_index;
        Ok(Some(pass))
    }

    pub(super) fn assign_vertex_material_for_pass(
        pass: &mut MaterialPassClass,
        mesh: &crate::assets::models::W3DMesh,
        pass_index: usize,
        cache: &[Arc<VertexMaterialClass>],
    ) {
        let material = mesh
            .per_pass_vertex_material_ids
            .get(pass_index)
            .and_then(|ids| ids.first())
            .and_then(|&id| cache.get(id as usize))
            .or_else(|| cache.first());
        if let Some(material) = material {
            pass.vertex_material = Some(Arc::clone(material));
        }
    }

    pub(super) fn assign_stage_textures_for_pass(
        &mut self,
        pass: &mut MaterialPassClass,
        mesh: &crate::assets::models::W3DMesh,
        pass_index: usize,
    ) -> Result<bool> {
        let mut assigned = false;
        if let Some(stage_sets) = mesh.per_pass_stage_texture_names.get(pass_index) {
            for (stage, names) in stage_sets.iter().enumerate() {
                let channel = Self::stage_uv_channel_for(mesh, pass_index, stage);
                pass.set_stage_uv_channel(stage, channel);

                let preferred = names
                    .iter()
                    .map(String::as_str)
                    .find(|name| Self::is_valid_texture_name(name));
                let fallback = mesh
                    .stage_texture_names(pass_index, stage)
                    .filter(|name| Self::is_valid_texture_name(name));
                for name in preferred.into_iter().chain(fallback) {
                    if let Some(texture) = self.ensure_texture(name)? {
                        pass.set_texture(stage, texture);
                        assigned = true;
                        break;
                    }
                }
            }
        }

        if !assigned {
            let channel = Self::stage_uv_channel_for(mesh, pass_index, 0);
            pass.set_stage_uv_channel(0, channel);
            self.apply_base_texture(pass, &mesh.material)?;
            assigned = pass.get_texture(0).is_some();
        }
        Ok(assigned)
    }

    fn assign_stage_textures_for_face_batch(
        &mut self,
        pass: &mut MaterialPassClass,
        mesh: &crate::assets::models::W3DMesh,
        pass_index: usize,
        stage_texture_ids: &[Option<u32>],
    ) -> Result<bool> {
        let mut assigned = false;
        for (stage, texture_id) in stage_texture_ids.iter().enumerate() {
            pass.set_stage_uv_channel(stage, Self::stage_uv_channel_for(mesh, pass_index, stage));
            let Some(name) = texture_id.and_then(|id| mesh.texture_name_from_library(id)) else {
                continue;
            };
            if !Self::is_valid_texture_name(name) {
                continue;
            }
            if let Some(texture) = self.ensure_texture(name)? {
                pass.set_texture(stage, texture);
                assigned = true;
            }
        }
        Ok(assigned)
    }

    pub(super) fn stage_uv_channel_for(
        mesh: &crate::assets::models::W3DMesh,
        pass_index: usize,
        stage_index: usize,
    ) -> u8 {
        let preceding_stages = Self::stage_layer_offset(mesh, pass_index);
        let idx = preceding_stages + stage_index;
        mesh.stage_uv_channels
            .get(idx)
            .copied()
            .unwrap_or(stage_index as u8)
    }

    pub(super) fn stage_layer_offset(
        mesh: &crate::assets::models::W3DMesh,
        pass_index: usize,
    ) -> usize {
        if !mesh.per_pass_stage_texture_ids.is_empty() {
            mesh.per_pass_stage_texture_ids
                .iter()
                .take(pass_index)
                .map(|stages| stages.len())
                .sum()
        } else if !mesh.per_pass_stage_texture_names.is_empty() {
            mesh.per_pass_stage_texture_names
                .iter()
                .take(pass_index)
                .map(|stages| stages.len())
                .sum()
        } else {
            mesh.passes
                .iter()
                .take(pass_index)
                .map(|info| info.texture_count as usize)
                .sum()
        }
    }

    pub(super) fn is_valid_texture_name(name: &str) -> bool {
        if name.is_empty() {
            return false;
        }
        if name.eq_ignore_ascii_case("default") {
            return false;
        }
        name.parse::<usize>().is_err()
    }

    pub(super) fn assign_vertex_colors_for_pass(
        pass: &mut MaterialPassClass,
        mesh: &crate::assets::models::W3DMesh,
        pass_index: usize,
    ) {
        if let Some(colors) = mesh.per_pass_dcg_colors.get(pass_index) {
            if !colors.is_empty() {
                pass.diffuse_vertex_colors = Some(Self::colors_to_vec4(colors));
            }
        }

        if let Some(colors) = mesh.per_pass_dig_colors.get(pass_index) {
            if !colors.is_empty() {
                pass.illumination_vertex_colors = Some(Self::colors_to_vec4(colors));
            }
        }

        if pass.diffuse_vertex_colors.is_none() && mesh.has_explicit_vertex_colors {
            pass.diffuse_vertex_colors = Some(
                mesh.vertices
                    .iter()
                    .map(|vertex| {
                        Vec4::new(
                            vertex.color[0],
                            vertex.color[1],
                            vertex.color[2],
                            vertex.color[3],
                        )
                    })
                    .collect(),
            );
        }
    }

    /// MeshMatDescClass::Configure_Material parity (meshmatdesc.cpp:903-917
    /// with meshmdlio.cpp:1800-1808): each pass owns a configured material —
    /// dynamic lighting on unless the mesh is prelit-vertex, diffuse source
    /// COLOR1 exactly when the pass carries a diffuse (DCG) vertex-color
    /// array, emissive source COLOR1 when it carries a DIG array. The shared
    /// cache material is cloned per pass, matching the C++ per-pass material
    /// instances.
    ///
    /// Prelit detection: the mesh header flag is authoritative, but Main's
    /// W3D loader currently drops `W3dMeshHeader3Struct::attrs`
    /// (w3d_loader_parse.rs parses it and never stores it — `W3DMesh.header`
    /// stays `None`). While the header is absent, a pass carrying a diffuse
    /// vertex-color array is the loader-lane prelit signal: Generals exports
    /// DCG arrays precisely on `W3D_MESH_FLAG_PRELIT_VERTEX` meshes, where the
    /// array is the baked lighting. A populated header flag wins when it
    /// exists, so authentic metadata is honoured once the loader carries it.
    pub(super) fn configure_vertex_material_for_pass(
        pass: &mut MaterialPassClass,
        mesh: &crate::assets::models::W3DMesh,
    ) {
        let Some(material) = pass.vertex_material.as_ref().map(Arc::clone) else {
            return;
        };
        let mut configured = (*material).clone();
        let header_prelit = mesh.header.as_ref().map(|header| {
            (header.attrs & ww3d_renderer_3d::w3d_format::W3D_MESH_FLAG_PRELIT_VERTEX) != 0
        });
        let pass_has_dcg = pass
            .diffuse_vertex_colors
            .as_ref()
            .is_some_and(|colors| !colors.is_empty());
        let prelit_vertex = match header_prelit {
            Some(prelit) => prelit,
            None => pass_has_dcg,
        };
        configured.use_lighting = !prelit_vertex;
        configured.diffuse_color_source = if pass_has_dcg {
            ww3d_renderer_3d::material_system::ColorSourceType::Color1
        } else {
            ww3d_renderer_3d::material_system::ColorSourceType::Material
        };
        configured.emissive_color_source = if pass
            .illumination_vertex_colors
            .as_ref()
            .is_some_and(|colors| !colors.is_empty())
        {
            ww3d_renderer_3d::material_system::ColorSourceType::Color1
        } else {
            ww3d_renderer_3d::material_system::ColorSourceType::Material
        };
        pass.vertex_material = Some(Arc::new(configured));
    }

    pub(super) fn assign_mapper_for_pass(
        pass: &mut MaterialPassClass,
        mesh: &crate::assets::models::W3DMesh,
        pass_index: usize,
    ) {
        let vm_index = mesh
            .per_pass_vertex_material_ids
            .get(pass_index)
            .and_then(|ids| ids.first())
            .copied()
            .and_then(|id| usize::try_from(id).ok());

        if let Some(index) = vm_index {
            if let Some(mapper_info) = mesh.vertex_mappers.get(index) {
                if let Some(mapper) = mapper_info.stage0.or(mapper_info.stage1) {
                    pass.set_mapper_id(mapper.mapper_type);
                    for (idx, arg) in mapper.args.iter().enumerate() {
                        pass.set_mapper_arg(idx, *arg);
                    }
                    pass.set_mapper_float_args(mapper.float_args);
                }
            }
        }
    }

    pub(super) fn colors_to_vec4(colors: &[W3dRGBAStruct]) -> Vec<Vec4> {
        colors
            .iter()
            .map(|c| {
                Vec4::new(
                    c.r as f32 / 255.0,
                    c.g as f32 / 255.0,
                    c.b as f32 / 255.0,
                    c.a as f32 / 255.0,
                )
            })
            .collect()
    }

    pub(super) fn apply_base_texture(
        &mut self,
        pass: &mut MaterialPassClass,
        material: &W3DMaterial,
    ) -> Result<()> {
        if let Some(name) = material_stage_texture(material, 0) {
            if let Some(texture) = self.ensure_texture(name)? {
                pass.set_texture(0, texture);
            } else {
                pass.set_texture(0, self.ensure_fallback_texture()?);
            }
        }
        Ok(())
    }

    pub(super) fn ensure_texture(
        &mut self,
        texture_name: &str,
    ) -> Result<Option<Arc<TextureClass>>> {
        if texture_name.is_empty() {
            return Ok(None);
        }

        let cache_key = texture_name.to_lowercase();
        if let Some(texture) = self.texture_cache.get(&cache_key) {
            return Ok(Some(texture.clone()));
        }

        let texture = match self.resolve_blocking_texture(texture_name) {
            Ok(Some(texture)) => texture,
            // Keep texturing enabled on a miss (dx8wrapper.cpp:2875-2889).
            Ok(None) | Err(_) => self.ensure_fallback_texture()?,
        };
        self.texture_cache.insert(cache_key, texture.clone());
        Ok(Some(texture))
    }

    /// First visible use and prewarming share the same archive lookup. None
    /// denotes a previously confirmed miss. Prewarming can retry other errors.
    pub(super) fn resolve_blocking_texture(
        &mut self,
        name: &str,
    ) -> Result<Option<Arc<TextureClass>>> {
        let assets = self
            .application_assets
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Asset manager unavailable"))?;
        let lock = || {
            assets
                .lock()
                .map_err(|_| anyhow::anyhow!("Asset manager mutex poisoned"))
        };
        let mut manager = lock()?;
        if manager.is_known_missing_texture(name) {
            return Ok(None);
        }
        let key = name.to_lowercase();
        if let Some(raw) = manager.get_raw_texture_shared(&key) {
            match self.build_cached_texture(name, &key, manager, raw) {
                Ok(texture) => return Ok(Some(texture)),
                // Preserve the original retry if a resident payload failed
                // to materialize. CPU conversion released the manager.
                Err(_) => manager = lock()?,
            }
        }
        manager.prime_frame_texture(name, &mut self.texture_dirs);
        let raw = manager
            .get_raw_texture_shared(&key)
            .ok_or_else(|| anyhow::anyhow!("Texture '{name}' not cached"))?;
        self.build_cached_texture(name, &key, manager, raw).map(Some)
    }

    fn build_cached_texture(
        &self,
        texture_name: &str,
        texture_key: &str,
        asset_manager: std::sync::MutexGuard<'_, crate::assets::AssetManager>,
        raw: Arc<RawTexture>,
    ) -> Result<Arc<TextureClass>> {
        if raw.dds_compression.is_some() {
            let view = super::resolve_primed_texture_view(
                asset_manager, &self.device, &self.queue, texture_key,
            )?;
            return Ok(Arc::new(
                TextureClass::from_gpu_texture(texture_name, view)
                    .map_err(|e| anyhow::anyhow!("Invalid GPU texture '{}': {e}", texture_name))?,
            ));
        }
        drop(asset_manager);
        // One CPU TextureClass per exact archive payload for the whole host.
        match self.shared_retail.as_ref() {
            Some(shared) => shared.retail_texture_class_or_build(texture_key, &raw, || {
                Self::build_texture(texture_name, &raw)
            }),
            None => Self::build_texture(texture_name, &raw),
        }
    }

    pub(super) const SPECULATIVE_TEXTURE_LIMIT: usize = 64;

    fn texture_requests(&mut self) -> TextureRequests<'_> {
        TextureRequests {
            pending: &mut self.pending_texture_stream,
            queued: &mut self.queued_texture_stream,
            resident: &self.texture_cache,
        }
    }

    pub(super) fn queue_texture_stream(&mut self, texture_name: &str) {
        self.texture_requests().enqueue(texture_name);
    }

    pub(super) fn queue_nearby_textures<'a>(&mut self, names: impl Iterator<Item = &'a str>) {
        self.texture_requests().warm_model(names);
    }

    pub(super) fn texture_stream_budget(&self) -> usize {
        let pending = self.pending_texture_stream.len();
        if pending == 0 {
            0
        } else if pending > 256 {
            64
        } else if pending > 96 {
            32
        } else if pending > 24 {
            16
        } else {
            8
        }
    }

    pub(super) fn stream_pending_textures(&mut self, per_frame_budget: usize) {
        self.drain_texture_queue(per_frame_budget, TextureDrain::Live);
    }

    pub(super) fn drain_textures_blocking(&mut self, budget: usize) {
        self.drain_texture_queue(budget, TextureDrain::LoadingScreen);
    }

    fn drain_texture_queue(&mut self, per_frame_budget: usize, mode: TextureDrain) {
        // Visit only the prefix present at entry. Failed uploads may retry
        // at the back, but an unfinished CPU request keeps its place.
        let pending = self.pending_texture_stream.len();
        if per_frame_budget == 0 || pending == 0 { return; }
        let Some(assets) = self.application_assets.clone() else { return };
        let start = crate::platform::MonotonicInstant::now();
        let mut bytes = 0usize;
        let mut attempts = 0;
        let mut retained_guard = None;
        for index in 0..pending {
            // A single large payload must still make progress. A decode in
            // progress is indivisible, so the wall-clock budget is soft.
            if attempts >= per_frame_budget
                || (index > 0
                    && (bytes >= 2 * 1024 * 1024
                        || start.elapsed() >= std::time::Duration::from_millis(1)))
            {
                break;
            }
            // Visible material resolution can overtake a queued request.
            // Retire it without locking the archive or spending a load.
            let Some(name) = self.pending_texture_stream.front() else { break };
            let key = name.to_lowercase();
            if self.texture_cache.contains_key(&key) {
                self.pending_texture_stream.pop_front();
                self.queued_texture_stream.remove(&key);
                continue;
            }
            // Scheduling and the first poll share one acquisition. Reacquire
            // only when building a texture released the asset manager.
            let Some(mut manager) = retained_guard.take().or_else(|| match mode {
                TextureDrain::Live => assets.try_lock().ok(),
                TextureDrain::LoadingScreen => assets.lock().ok(),
            }) else { break };
            match mode {
                TextureDrain::Live => {
                    if attempts == 0 {
                        manager.prefetch_frame_textures(
                            self.pending_texture_stream.iter().map(String::as_str).take(per_frame_budget),
                        );
                    }
                    if !manager.try_prime_frame_texture(name, &mut self.texture_dirs) {
                        break;
                    }
                }
                TextureDrain::LoadingScreen => {
                    manager.prime_frame_texture(name, &mut self.texture_dirs);
                }
            }
            let Some(name) = self.pending_texture_stream.pop_front() else { break };
            self.queued_texture_stream.remove(&key);
            attempts += 1;
            if manager.is_known_missing_texture(&name) {
                retained_guard = Some(manager);
                if let Ok(fallback) = self.ensure_fallback_texture() {
                    self.texture_cache.insert(key, fallback);
                }
                continue;
            }
            let Some(raw) = manager.get_raw_texture_shared(&key) else {
                drop(manager);
                self.queue_texture_stream(&name);
                continue;
            };
            bytes = bytes.saturating_add(raw.data.len());
            match self.build_cached_texture(&name, &key, manager, raw) {
                Ok(texture) => { self.texture_cache.insert(key, texture); }
                Err(_) => self.queue_texture_stream(&name),
            }
        }
    }

    pub(super) fn create_fallback_texture(&self, texture_name: &str) -> Result<Arc<TextureClass>> {
        let raw = RawTexture::solid_color(texture_name.to_string(), 4, 4, [255, 0, 255, 255]);
        Self::build_texture(&raw.name, &raw)
    }

    fn ensure_plain_texture(&mut self) -> Result<Arc<TextureClass>> {
        const NAME: &str = "@plain";
        if let Some(texture) = self.texture_cache.get(NAME) { return Ok(texture.clone()); }
        let texture = Self::build_texture(NAME, &RawTexture::solid_color(NAME.into(), 4, 4, [255; 4]))?;
        self.texture_cache.insert(NAME.into(), texture.clone());
        Ok(texture)
    }

    pub(super) fn ensure_fallback_texture(&mut self) -> Result<Arc<TextureClass>> {
        if let Some(texture) = &self.fallback_texture {
            return Ok(texture.clone());
        }
        let texture = self.create_fallback_texture("__missing_texture__")?;
        self.fallback_texture = Some(texture.clone());
        Ok(texture)
    }

    /// Decode and package an archive texture for the mesh bind path.
    ///
    /// Format: colour textures upload as `Rgba8Unorm` onto a `*Unorm` scene
    /// target. DX8 never linearizes: texture bytes, lighting, blending and fog
    /// all operate on stored (gamma-space) values (renderer plan R8 / G6).
    /// Alpha content does not change the format; `raw.has_alpha` stays on
    /// RawTexture for blend consumers.
    fn build_texture(texture_name: &str, raw: &RawTexture) -> Result<Arc<TextureClass>> {
        debug_assert!(raw.dds_compression.is_none());
        let data = raw.data.clone();

        let mut texture = TextureClass::with_format(
            texture_name,
            raw.width,
            raw.height,
            TextureFormat::Rgba8Unorm,
        );
        texture
            .replace_pixels(data)
            .map_err(|e| anyhow::anyhow!("Failed to upload pixels for '{}': {e}", texture_name))?;
        Ok(Arc::new(texture))
    }
    pub(super) fn build_vertex_material(material: &W3DMaterial) -> VertexMaterialClass {
        let mut vm = VertexMaterialClass::new(&material.name);
        vm.diffuse = glam::Vec3::new(
            material.diffuse_color.x,
            material.diffuse_color.y,
            material.diffuse_color.z,
        );
        vm.specular = glam::Vec3::new(
            material.specular_color.x,
            material.specular_color.y,
            material.specular_color.z,
        );
        vm.emissive = glam::Vec3::new(
            material.emissive_color.x,
            material.emissive_color.y,
            material.emissive_color.z,
        );
        vm.opacity = material.opacity;
        vm.shininess = material.shininess.max(1.0);
        vm.translucency = 1.0 - material.opacity;
        vm
    }

    pub(super) fn build_w3d_vertex_material(material: &W3DMaterial) -> W3dVertexMaterialStruct {
        W3dVertexMaterialStruct {
            attributes: 0,
            ambient: Self::vec_to_rgba(glam::Vec3::splat(0.2), 1.0),
            diffuse: Self::vec_to_rgba(material.diffuse_color, material.opacity),
            specular: Self::vec_to_rgba(material.specular_color, 1.0),
            emissive: Self::vec_to_rgba(material.emissive_color, 1.0),
            shininess: material.shininess,
            opacity: material.opacity,
            translucency: 1.0 - material.opacity,
        }
    }

    pub(super) fn vec_to_rgba(color: glam::Vec3, alpha: f32) -> W3dRGBAStruct {
        fn to_u8(value: f32) -> u8 {
            (value.clamp(0.0, 1.0) * 255.0).round() as u8
        }

        W3dRGBAStruct {
            r: to_u8(color.x),
            g: to_u8(color.y),
            b: to_u8(color.z),
            a: to_u8(alpha),
        }
    }

    pub(super) fn shader_for_material(material: &W3DMaterial) -> ShaderClass {
        match material.blend_mode {
            crate::assets::models::BlendMode::Opaque => ShaderClass::get_opaque_shader(),
            crate::assets::models::BlendMode::Alpha => ShaderClass::get_alpha_shader(),
            crate::assets::models::BlendMode::Additive => ShaderClass::get_additive_shader(),
            crate::assets::models::BlendMode::Modulate => ShaderClass::get_opaque_shader(),
        }
    }
}

#[cfg(test)]
mod build_texture_tests {
    use super::*;
    use crate::assets::textures::RawTexture;

    fn raw_with(width: u32, height: u32) -> RawTexture {
        RawTexture::solid_color("plain".to_string(), width, height, [128, 128, 128, 255])
    }

    #[test]
    fn speculative_texture_slots_count_only_new_payloads_in_authored_order() {
        let resident = HashMap::from([(
            "roof.dds".to_owned(),
            ForwardPass::build_texture("roof.dds", &raw_with(4, 4)).unwrap(),
        )]);
        let mut pending = VecDeque::new();
        let mut queued = HashSet::new();
        let mut requests = TextureRequests {
            pending: &mut pending,
            queued: &mut queued,
            resident: &resident,
        };
        assert!(!requests.enqueue("  NoNe "));
        assert!(!requests.enqueue(" "));
        assert!(requests.enqueue("Wall.TGA"));
        let names = ["default", "0", "NONE", "RoOf.DDS", "wall.tga"]
            .into_iter()
            .cycle()
            .take(15)
            .chain(["Trim.tga", "trim.TGA", "Light.dds"]);
        requests.warm_model(names);
        assert_eq!(pending, ["Wall.TGA", "Trim.tga", "Light.dds"]);
        assert_eq!(queued.len(), 3);
        assert!(queued.contains("trim.tga"));
    }

    #[test]
    fn speculative_texture_limits_do_not_reject_required_retries() {
        let mut pending = VecDeque::new();
        let mut queued = HashSet::new();
        let mut requests = TextureRequests {
            pending: &mut pending,
            queued: &mut queued,
            resident: &HashMap::new(),
        };
        let names: Vec<_> = (0..80).map(|i| format!("part{i}.dds")).collect();
        requests.warm_model(names.iter().map(String::as_str));
        assert_eq!(requests.pending.len(), 12);
        for name in &names[12..63] {
            assert!(requests.enqueue(name));
        }
        requests.warm_model(names[63..].iter().map(String::as_str));
        assert_eq!(requests.pending.len(), 64);
        assert_eq!(requests.pending.back(), Some(&names[63]));
        requests.warm_model(names[64..].iter().map(String::as_str));
        assert_eq!(requests.pending.len(), 64);
        assert!(requests.enqueue(&names[64]));
        assert_eq!(requests.pending.len(), 65);
        assert_eq!(requests.queued.len(), 65);
    }

    #[test]
    #[ignore = "requires native WGPU and retail TexturesZH.big"]
    fn first_visible_and_prewarmed_textures_share_residency_and_missing_art() {
        let engine = ww3d_engine::init_headless_blocking(ww3d_engine::EngineConfig {
            width: 32,
            height: 32,
            ..Default::default()
        })
        .unwrap();
        let graphics = {
            let engine = engine.lock();
            GraphicsSystem::new(
                engine.device(),
                engine.queue(),
                engine.color_format(),
                engine.depth_format(),
            )
            .unwrap()
        };
        let mut pass = ForwardPass::initialize(engine, &graphics).unwrap();
        let mut assets = crate::assets::AssetManager::new().unwrap();
        assets.archive_file_system_mut().set_local_search_roots(Vec::new());
        assets.archive_file_system_mut()
            .load_big_file(crate::fixture_content::retail_zero_hour_big_archive("TexturesZH.big"))
            .unwrap();
        let assets = Arc::new(Mutex::new(assets));
        pass.application_assets = Some(Arc::clone(&assets));

        const ART: &str = "EXLighteningTile2.tga";
        const ABSENT: &str = "NoSuchMaterialTgdg.tga";
        const QUEUED: &str = "NoSuchQueuedMaterialTgdg.tga";
        // Same archive payload, different lookup key for a cold stream request.
        const STREAMED: &str = "./EXLighteningTile2.tga";
        pass.queue_nearby_textures([ART, ABSENT, QUEUED, STREAMED].into_iter());
        let visible = pass.ensure_texture(ART).unwrap().unwrap();
        let fallback = pass.ensure_texture(ABSENT).unwrap().unwrap();
        {
            // Visible use overtook both a hit and a miss. A busy archive
            // leaves the next two requests in place without waiting.
            let _busy = assets.lock().unwrap();
            pass.stream_pending_textures(0);
            assert_eq!(pass.pending_texture_stream, [ART, ABSENT, QUEUED, STREAMED]);
            pass.stream_pending_textures(1);
            pass.stream_pending_textures(1);
            assert_eq!(pass.pending_texture_stream, [QUEUED, STREAMED]);
            assert_eq!(
                pass.queued_texture_stream,
                HashSet::from([QUEUED.to_lowercase(), STREAMED.to_lowercase()])
            );
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !pass.pending_texture_stream.is_empty() {
            pass.stream_pending_textures(2);
            if pass.pending_texture_stream.is_empty() {
                break;
            }
            let pending = &pass.pending_texture_stream;
            assert!(pending == &[QUEUED, STREAMED] || pending == &[STREAMED]);
            for name in pending {
                let key = name.to_lowercase();
                assert!(pass.queued_texture_stream.contains(&key));
                assert!(!pass.texture_cache.contains_key(&key));
            }
            assert!(std::time::Instant::now() < deadline, "pending: {pending:?}");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(pass.queued_texture_stream.is_empty());
        let streamed = &pass.texture_cache[&STREAMED.to_lowercase()];
        assert!(!Arc::ptr_eq(streamed, &fallback));
        assert_eq!((streamed.width, streamed.height), (visible.width, visible.height));
        assert_eq!(streamed.data, visible.data);
        assert!(Arc::ptr_eq(&pass.texture_cache[&QUEUED.to_lowercase()], &fallback));
        assert!(Arc::ptr_eq(&fallback, &pass.ensure_fallback_texture().unwrap()));
        assert!(!Arc::ptr_eq(&visible, &fallback));
        let (pixels, width, height) = archive_texture_rgba8(&assets, ART).unwrap();
        assert_eq!((visible.width, visible.height), (width, height));
        assert_eq!(pixels.len(), (width * height * 4) as usize);
        let archive = resolve_archive_pass_texture(&assets, &pass.device, &pass.queue, ART).unwrap();
        if let Some(view) = visible.gpu_view() {
            assert_eq!(archive.gpu_view(), Some(view));
        } else {
            assert_eq!(archive.data, pixels);
            assert_eq!(visible.data, pixels);
        }

        pass.texture_cache.clear();
        const LOADING: &str = "NoSuchLoadingMaterialTgdg.tga";
        pass.queue_texture_stream(LOADING);
        let stats = pass.prewarm_textures_blocking([ART, ABSENT, "exlighteningtile2.tga"]).unwrap();
        assert_eq!((stats.requested, stats.resolved, stats.missing), (2, 1, 1));
        assert_eq!(stats.queued_remaining, 0);
        let guard = assets.lock().unwrap();
        assert!(guard.is_known_missing_texture(LOADING));
        assert!(Arc::ptr_eq(&pass.texture_cache[&LOADING.to_lowercase()], &fallback));
        assert!(guard.is_known_missing_texture(ABSENT));
        let resident = pass.texture_cache.get(&ART.to_lowercase()).unwrap();
        assert_eq!(resident.gpu_view(), visible.gpu_view());
        assert_eq!(resident.data, visible.data);
        assert!(Arc::ptr_eq(&pass.texture_cache[&ABSENT.to_lowercase()], &fallback));
    }

    #[test]
    fn color_textures_upload_as_gamma_space_unorm() {
        // Uncompressed payload: the format choice itself is the contract. The
        // scene target is *Unorm; DX8 samples and blends stored bytes as-is.
        let texture =
            ForwardPass::build_texture("plain", &raw_with(4, 4)).expect("uncompressed build");
        assert_eq!(
            texture.format,
            TextureFormat::Rgba8Unorm,
            "color pass textures are never linearized"
        );
    }
}
