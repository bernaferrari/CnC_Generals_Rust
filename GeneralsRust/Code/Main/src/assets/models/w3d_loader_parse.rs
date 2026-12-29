//! Mechanical split from `assets/models.rs`. No behavior change.
#![allow(dead_code, unused_imports)]
use super::prelude::*;
use super::w3d_anim::*;
use super::w3d_format::*;
use super::w3d_loader::*;
use super::w3d_mesh::*;
use super::w3d_mesh_build::*;
use super::w3d_model::*;
use super::*;
use std::io::Cursor;
use ww3d_core::w3d_io::{W3DChunk, W3DReader};

impl W3DLoader {
    /// Numeric texture references index the model's table. If the table is
    /// absent, retain the legacy order of distinct named material textures.
    pub(super) fn resolve_texture_indices(&self, model: &mut W3DModel) {
        if model.texture_names.is_empty() {
            let needs_table = model
                .materials
                .values()
                .chain(model.meshes.iter().map(|mesh| &mesh.material))
                .filter_map(|material| material.texture_name.as_deref())
                .any(|name| name.parse::<usize>().is_ok());
            if !needs_table {
                return;
            }
            let mut seen = game_engine::common::fast_hash::FxHashSet::default();
            for name in model
                .materials
                .values()
                .filter_map(|m| m.texture_name.as_deref())
            {
                if name.parse::<usize>().is_err() && seen.insert(name) {
                    model.texture_names.push(name.to_owned());
                }
            }
            if model.texture_names.is_empty() {
                return;
            }
        }

        let names = &model.texture_names;
        let resolve = |material: &mut W3DMaterial| {
            let Some(index) = material
                .texture_name
                .as_deref()
                .and_then(|name| name.parse::<usize>().ok())
            else {
                return;
            };
            if let Some(name) = names.get(index) {
                material.texture_name = Some(name.clone());
            } else {
                warn!(
                    "Texture index {index} out of bounds ({} textures)",
                    names.len()
                );
            }
        };
        for mesh in &mut model.meshes {
            // Mesh-local textures take precedence. A top-level table may
            // follow its mesh, so bind a missing library here as well.
            mesh.inherit_texture_library(names);
            resolve(&mut mesh.material);
            if mesh.material.texture_name.is_none() && !mesh.per_pass_stage_texture_ids.is_empty() {
                mesh.material.texture_name = Self::stage_texture_from_mesh(mesh, 0, 0);
            }
        }
        model.materials.values_mut().for_each(resolve);
    }

    pub(super) fn parse_u32_array(&self, data: &[u8]) -> Result<Vec<u32>> {
        if !data.len().is_multiple_of(4) {
            return Err(anyhow!("invalid u32 array length {}", data.len()));
        }
        Ok(data
            .as_chunks::<4>()
            .0
            .iter()
            .copied()
            .map(u32::from_le_bytes)
            .collect())
    }

    pub(super) fn parse_rgba_colors(&self, data: &[u8]) -> Result<Vec<W3dRGBAStruct>> {
        let (colors, tail) = data.as_chunks::<4>();
        if !tail.is_empty() {
            return Err(anyhow!("invalid RGBA array length {}", data.len()));
        }
        Ok(colors
            .iter()
            .map(|&[r, g, b, a]| W3dRGBAStruct { r, g, b, a })
            .collect())
    }

    pub(super) fn parse_per_face_texcoord_ids(&self, data: &[u8]) -> Result<Vec<[u32; 3]>> {
        if !data.len().is_multiple_of(12) {
            return Err(anyhow!(
                "invalid per-face texcoord id array length {}",
                data.len()
            ));
        }
        Ok(word_records::<3>(data)
            .map(|row| row.map(u32::from_le_bytes))
            .collect())
    }

    pub(super) fn parse_texture_stage_chunk(&self, data: &[u8]) -> Result<ParsedTextureStage> {
        let mut stage = ParsedTextureStage::default();
        for chunk in sub_chunks(data) {
            let chunk_data = chunk.data;
            match chunk.chunk_type {
                W3D_CHUNK_TEXTURE_IDS => {
                    stage.texture_ids = self.parse_u32_array(chunk_data)?;
                }
                W3D_CHUNK_STAGE_TEXCOORDS | W3D_CHUNK_TEXCOORDS => {
                    stage.texcoords = self.parse_texcoords(chunk_data)?;
                }
                W3D_CHUNK_PER_FACE_TEXCOORD_IDS => {
                    stage.per_face_texcoord_ids = self.parse_per_face_texcoord_ids(chunk_data)?;
                }
                _ => {}
            }
        }
        Ok(stage)
    }

    pub(super) fn parse_material_pass_chunk(&self, data: &[u8]) -> Result<ParsedMaterialPass> {
        let mut pass = ParsedMaterialPass::default();
        for chunk in sub_chunks(data) {
            let chunk_data = chunk.data;
            match chunk.chunk_type {
                W3D_CHUNK_VERTEX_MATERIAL_IDS => {
                    pass.vertex_material_ids = self.parse_u32_array(chunk_data)?;
                }
                W3D_CHUNK_SHADER_IDS => {
                    pass.shader_ids = self.parse_u32_array(chunk_data)?;
                }
                W3D_CHUNK_DCG => {
                    pass.dcg_colors = self.parse_rgba_colors(chunk_data)?;
                }
                W3D_CHUNK_DIG => {
                    // C++ reads DIG as W3dRGBAStruct and uses RGB channels.
                    pass.dig_colors = self.parse_rgba_colors(chunk_data)?;
                }
                W3D_CHUNK_TEXTURE_STAGE => {
                    let stage = self.parse_texture_stage_chunk(chunk_data)?;
                    pass.stage_texture_ids.push(stage.texture_ids);
                    pass.stage_texcoords.push(stage.texcoords);
                    pass.stage_per_face_texcoord_ids
                        .push(stage.per_face_texcoord_ids);
                }
                _ => {}
            }
        }

        Ok(pass)
    }

    pub(super) fn parse_shaders_chunk(&self, data: &[u8]) -> Result<Vec<W3dShaderStruct>> {
        // C++ W3dShaderStruct is 16 bytes (15 data bytes + 1 pad byte).
        if !data.len().is_multiple_of(16) {
            return Err(anyhow!("invalid shader chunk length {}", data.len()));
        }

        let mut shaders = Vec::with_capacity(data.len() / 16);
        let mut offset = 0usize;
        while offset + 16 <= data.len() {
            shaders.push(W3dShaderStruct {
                depth_compare: data[offset],
                depth_mask: data[offset + 1],
                color_mask: data[offset + 2],
                dest_blend: data[offset + 3],
                fog_func: data[offset + 4],
                pri_gradient: data[offset + 5],
                sec_gradient: data[offset + 6],
                src_blend: data[offset + 7],
                texturing: data[offset + 8],
                detail_color_func: data[offset + 9],
                detail_alpha_func: data[offset + 10],
                shader_preset: data[offset + 11],
                alpha_test: data[offset + 12],
                post_detail_color_func: data[offset + 13],
                post_detail_alpha_func: data[offset + 14],
            });
            offset += 16;
        }
        Ok(shaders)
    }

    pub(super) fn default_vertex_material() -> W3dVertexMaterialStruct {
        W3dVertexMaterialStruct {
            attributes: 0,
            ambient: W3dRGBAStruct {
                r: 255,
                g: 255,
                b: 255,
                a: 255,
            },
            diffuse: W3dRGBAStruct {
                r: 255,
                g: 255,
                b: 255,
                a: 255,
            },
            specular: W3dRGBAStruct {
                r: 0,
                g: 0,
                b: 0,
                a: 255,
            },
            emissive: W3dRGBAStruct {
                r: 0,
                g: 0,
                b: 0,
                a: 255,
            },
            shininess: 1.0,
            opacity: 1.0,
            translucency: 0.0,
        }
    }

    pub(super) fn parse_vertex_material_info_chunk(
        &self,
        data: &[u8],
    ) -> Result<W3dVertexMaterialStruct> {
        // C++ W3dVertexMaterialStruct uses 3-byte RGB triplets with 4-byte alignment.
        // Accept both canonical 28-byte layout and 32-byte RGBA-expanded variant.
        if data.len() < 28 {
            return Err(anyhow!(
                "vertex material info chunk too small: {} bytes",
                data.len()
            ));
        }

        let mut material = Self::default_vertex_material();
        material.attributes = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);

        if data.len() >= 32 {
            material.ambient = W3dRGBAStruct {
                r: data[4],
                g: data[5],
                b: data[6],
                a: data[7],
            };
            material.diffuse = W3dRGBAStruct {
                r: data[8],
                g: data[9],
                b: data[10],
                a: data[11],
            };
            material.specular = W3dRGBAStruct {
                r: data[12],
                g: data[13],
                b: data[14],
                a: data[15],
            };
            material.emissive = W3dRGBAStruct {
                r: data[16],
                g: data[17],
                b: data[18],
                a: data[19],
            };
            material.shininess = f32::from_le_bytes([data[20], data[21], data[22], data[23]]);
            material.opacity = f32::from_le_bytes([data[24], data[25], data[26], data[27]]);
            material.translucency = f32::from_le_bytes([data[28], data[29], data[30], data[31]]);
        } else {
            material.ambient = W3dRGBAStruct {
                r: data[4],
                g: data[5],
                b: data[6],
                a: 255,
            };
            material.diffuse = W3dRGBAStruct {
                r: data[7],
                g: data[8],
                b: data[9],
                a: 255,
            };
            material.specular = W3dRGBAStruct {
                r: data[10],
                g: data[11],
                b: data[12],
                a: 255,
            };
            material.emissive = W3dRGBAStruct {
                r: data[13],
                g: data[14],
                b: data[15],
                a: 255,
            };
            material.shininess = f32::from_le_bytes([data[16], data[17], data[18], data[19]]);
            material.opacity = f32::from_le_bytes([data[20], data[21], data[22], data[23]]);
            material.translucency = f32::from_le_bytes([data[24], data[25], data[26], data[27]]);
        }

        Ok(material)
    }

    pub(super) fn parse_single_vertex_material_chunk(
        &self,
        data: &[u8],
    ) -> Result<(W3dVertexMaterialStruct, VertexMapperConfig)> {
        let mut material = Self::default_vertex_material();
        let mapper = VertexMapperConfig::default();
        for chunk in sub_chunks(data) {
            let chunk_data = chunk.data;
            if chunk.chunk_type == W3D_CHUNK_VERTEX_MATERIAL_INFO {
                material = self.parse_vertex_material_info_chunk(chunk_data)?;
            }
        }

        Ok((material, mapper))
    }

    pub(super) fn parse_vertex_materials_chunk(
        &self,
        data: &[u8],
    ) -> Result<(Vec<W3dVertexMaterialStruct>, Vec<VertexMapperConfig>)> {
        let mut materials = Vec::new();
        let mut mappers = Vec::new();
        for chunk in sub_chunks(data) {
            let chunk_data = chunk.data;
            if chunk.chunk_type == W3D_CHUNK_VERTEX_MATERIAL {
                let (material, mapper) = self.parse_single_vertex_material_chunk(chunk_data)?;
                materials.push(material);
                mappers.push(mapper);
            }
        }

        Ok((materials, mappers))
    }

    /// Parse a W3D mesh chunk
    pub(super) fn parse_mesh_chunk(&self, data: &[u8]) -> Result<W3DMesh> {
        debug!("parse_mesh_chunk called, data size: {} bytes", data.len());
        let mut mesh = W3DMesh::new("unknown_mesh".to_string());
        let mut has_valid_mesh_header = false;

        let mut vertices: Vec<[f32; 3]> = Vec::new();
        let mut normals: Vec<[f32; 3]> = Vec::new();
        let mut texcoords: Vec<[f32; 2]> = Vec::new();
        let mut vertex_colors: Vec<[f32; 4]> = Vec::new();
        let mut triangles: Vec<[u32; 3]> = Vec::new();
        let mut expected_vertex_count: Option<u32> = None;
        let mut mesh_header_version: Option<u32> = None;
        // C++ `MeshGeometryClass::read_vertex_influences` writes its one
        // allocated link array on every occurrence. Retain only the last
        // complete chunk here for the same overwrite behavior; a short chunk
        // returns an error immediately, so Main fails the whole mesh closed
        // instead of retaining its partial trusted-data link array.
        let mut vertex_influences: Option<Vec<W3dVertInfStruct>> = None;
        // C++ MeshLoadContextClass::PrelitChunkID (meshmdlio.cpp:256-293).
        let mut prelit_chunk_id: Option<u32> = None;

        const MAX_MESH_CHUNKS: usize = 1000;
        for (index, result) in checked_chunks(data).take(MAX_MESH_CHUNKS).enumerate() {
            if index + 1 == MAX_MESH_CHUNKS {
                warn!("Mesh chunk parsing hit safety limit ({MAX_MESH_CHUNKS} chunks)");
            }
            let chunk = match result {
                Ok(chunk) => chunk,
                Err(header) => {
                    warn!(
                        "Mesh sub-chunk extends beyond mesh: type {:#X}, size {}",
                        header.chunk_type,
                        header.actual_size()
                    );
                    break;
                }
            };
            let chunk_type = chunk.chunk_type;
            let chunk_data = chunk.data;
            let chunk_size = chunk_data.len();
            if chunk_data.is_empty() {
                warn!("Skipping empty mesh chunk {chunk_type:#X}");
                continue;
            }
            match chunk_type {
                W3D_CHUNK_MESH_HEADER => {
                    debug!(
                        "Parsing mesh header (W3dMeshHeader3Struct), size: {}",
                        chunk_size
                    );
                    let header = self
                        .parse_mesh_header(chunk_data)
                        .map_err(|e| anyhow!("invalid mesh header in '{}': {}", mesh.name, e))?;
                    has_valid_mesh_header = true;
                    mesh.name = header.mesh_name;
                    mesh.container_name = header.container_name;
                    mesh.source_attributes = header.flags;
                    // Preserve the existing short-header path and renderer flags.
                    let source_chunk = chunk.encoded;
                    mesh.source_object_bounds =
                        match W3DReader::new(Cursor::new(source_chunk)).read_chunk() {
                            Ok(W3DChunk::MeshHeader(source)) => Some(SourceMeshBounds {
                                min: source.bbox_min.into(),
                                max: source.bbox_max.into(),
                            }),
                            _ => None,
                        };
                    expected_vertex_count = Some(header.num_vertices);
                    mesh_header_version = Some(header.version);
                    prelit_chunk_id = selected_prelit_chunk_id(header.flags);
                    debug!(
                        "Mesh name: '{}', expecting {} vertices, {} triangles",
                        mesh.name, header.num_vertices, header.num_triangles
                    );
                }
                W3D_CHUNK_VERTICES => {
                    vertices = self.parse_vertices_with_count(chunk_data, expected_vertex_count)?;
                    debug!("Parsed {} vertices", vertices.len());
                }
                W3D_CHUNK_VERTEX_NORMALS => {
                    normals = self.parse_normals(chunk_data)?;
                    debug!("Parsed {} normals", normals.len());
                }
                W3D_CHUNK_TEXCOORDS => {
                    texcoords = self.parse_texcoords(chunk_data)?;
                    debug!("Parsed {} texture coordinates", texcoords.len());
                }
                W3D_CHUNK_VERTEX_COLORS => {
                    vertex_colors = self.parse_vertex_colors(chunk_data)?;
                    debug!("Parsed {} vertex colors", vertex_colors.len());
                }
                W3D_CHUNK_VERTEX_INFLUENCES => {
                    vertex_influences = Some(
                        self.parse_vertex_influences_with_count(chunk_data, expected_vertex_count)?,
                    );
                    debug!(
                        "Parsed {} exact W3dVertInfStruct records",
                        vertex_influences
                            .as_ref()
                            .map_or(0, |influences| influences.len())
                    );
                }
                W3D_CHUNK_TRIANGLES => {
                    triangles = self.parse_triangles(chunk_data)?;
                    debug!("Parsed {} triangles", triangles.len());
                }
                W3D_CHUNK_MATERIAL_INFO
                | W3D_CHUNK_SHADERS
                | W3D_CHUNK_VERTEX_MATERIALS
                | W3D_CHUNK_MATERIAL_PASS
                | W3D_CHUNK_TEXTURES => {
                    self.read_mesh_material_chunk(chunk_type, chunk_data, &mut mesh);
                }
                // C++ MeshModelClass::read_prelit_material (meshmdlio.cpp:1508-1546):
                // only the wrapper selected from the header is read; its
                // material chunks load exactly like the top-level ones.
                W3D_CHUNK_PRELIT_UNLIT
                | W3D_CHUNK_PRELIT_VERTEX
                | W3D_CHUNK_PRELIT_LIGHTMAP_MULTI_PASS
                | W3D_CHUNK_PRELIT_LIGHTMAP_MULTI_TEXTURE => {
                    if prelit_chunk_id == Some(chunk_type) {
                        for sub in sub_chunks(chunk_data) {
                            self.read_mesh_material_chunk(sub.chunk_type, sub.data, &mut mesh);
                        }
                    }
                }
                W3D_CHUNK_MAP3_FILENAME => {
                    if let Some(name) = asset_name(chunk_data) {
                        mesh.material.texture_name = Some(name);
                    }
                }
                W3D_CHUNK_VERTEX_SHADE_INDICES => {
                    // Shade indices for vertex coloring - skip for now
                    debug!(
                        "Skipping W3D_CHUNK_VERTEX_SHADE_INDICES ({} bytes)",
                        chunk_size
                    );
                }
                _ => {
                    debug!("Unknown mesh sub-chunk: 0x{:08X}", chunk_type);
                }
            }
        }

        if !has_valid_mesh_header {
            return Err(anyhow!("mesh chunk missing required W3D mesh header"));
        }

        let stage0_fallback_texcoords = texcoords;
        self.build_mesh_from_data(
            &mut mesh,
            vertices,
            normals,
            &stage0_fallback_texcoords,
            vertex_colors,
            triangles,
        )?;

        if let Some(mut influences) = vertex_influences {
            let expected_count = expected_vertex_count
                .and_then(|count| usize::try_from(count).ok())
                .ok_or_else(|| anyhow!("vertex influences require a valid mesh header"))?;
            if influences.len() != expected_count || influences.len() != mesh.vertices.len() {
                return Err(anyhow!(
                    "mesh '{}' vertex influences do not match its exact vertex count",
                    mesh.name
                ));
            }

            // `MeshModelClass::Load_W3D` adjusts only successfully loaded
            // pre-3.0 skin links after all mesh chunks have been read. C++
            // stores those links as uint16, so the increment wraps at u16::MAX.
            if mesh_header_version.is_some_and(|version| version < W3D_HTREE_ROOT_VERSION) {
                for influence in &mut influences {
                    influence.bone_idx = influence.bone_idx.wrapping_add(1);
                }
            }
            mesh.vertex_influences = Some(influences);
        }

        if mesh.stage_texcoords.is_empty() && !stage0_fallback_texcoords.is_empty() {
            mesh.stage_texcoords.push(stage0_fallback_texcoords);
            mesh.stage_uv_channels = vec![0];
            if mesh.per_stage_face_texcoord_ids.is_empty() {
                mesh.per_stage_face_texcoord_ids.push(Vec::new());
            }
        } else if !mesh.stage_texcoords.is_empty() {
            let (unique_layers, stage_channels) =
                deduplicate_stage_uv_layers(std::mem::take(&mut mesh.stage_texcoords));
            mesh.stage_texcoords = unique_layers;
            mesh.stage_uv_channels = stage_channels;
            if mesh.per_stage_face_texcoord_ids.is_empty() {
                mesh.per_stage_face_texcoord_ids = vec![Vec::new(); mesh.stage_texcoords.len()];
            }
        }

        mesh.bind_stage_textures();
        // A mesh-local table supplies the single-material fallback before
        // the first bound stage. Inherited tables only supply stage names.
        if mesh.material.texture_name.is_none() {
            mesh.material.texture_name = mesh
                .texture_library
                .first()
                .cloned()
                .or_else(|| Self::stage_texture_from_mesh(&mesh, 0, 0));
        }

        // Map W3D shader blend factors to material blend_mode for C++ parity.
        // Uses the first shader, or the shader referenced by the first material pass.
        let shader_idx = mesh
            .passes
            .first()
            .map(|p| p.shader_id as usize)
            .unwrap_or(0);
        if let Some(shader) = mesh.shaders.get(shader_idx) {
            let (mode, alpha_test) =
                shader_blend_to_mode(shader.src_blend, shader.dest_blend, shader.alpha_test);
            mesh.material.blend_mode = mode;
            mesh.material.alpha_test_enabled = alpha_test;
            debug!(
                "Mesh '{}' blend_mode={:?}, alpha_test={} (src={}, dest={})",
                mesh.name,
                mesh.material.blend_mode,
                mesh.material.alpha_test_enabled,
                shader.src_blend,
                shader.dest_blend
            );
        }

        Ok(mesh)
    }

    /// C++ `MeshModelClass::read_chunks` material arms (meshmdlio.cpp:440-458),
    /// shared with `read_prelit_material`. Other chunk types are ignored,
    /// as in the prelit wrapper's `default:`.
    fn read_mesh_material_chunk(&self, chunk_type: u32, chunk_data: &[u8], mesh: &mut W3DMesh) {
        let chunk_size = chunk_data.len();
        match chunk_type {
            W3D_CHUNK_MATERIAL_INFO => {
                debug!("Parsing material info chunk, size: {}", chunk_size);
                if let Ok(material) = self.parse_material_info(chunk_data) {
                    mesh.material = material;
                    debug!(
                        "Parsed material: {} (texture: {:?})",
                        mesh.material.name, mesh.material.texture_name
                    );
                } else {
                    warn!("Failed to parse material info chunk");
                }
            }
            W3D_CHUNK_SHADERS => match self.parse_shaders_chunk(chunk_data) {
                Ok(shaders) => {
                    debug!("Parsed {} shaders", shaders.len());
                    mesh.shaders = shaders;
                }
                Err(err) => {
                    warn!("Failed to parse W3D_CHUNK_SHADERS: {}", err);
                }
            },
            W3D_CHUNK_VERTEX_MATERIALS => match self.parse_vertex_materials_chunk(chunk_data) {
                Ok((materials, mappers)) => {
                    debug!(
                        "Parsed {} vertex materials and {} mapper configs",
                        materials.len(),
                        mappers.len()
                    );
                    mesh.vertex_materials = materials;
                    mesh.vertex_mappers = mappers;
                }
                Err(err) => {
                    warn!("Failed to parse W3D_CHUNK_VERTEX_MATERIALS: {}", err);
                }
            },
            W3D_CHUNK_MATERIAL_PASS => match self.parse_material_pass_chunk(chunk_data) {
                Ok(pass_data) => {
                    mesh.passes.push(MaterialPassInfo {
                        vm_id: pass_data.vertex_material_ids.first().copied().unwrap_or(0),
                        shader_id: pass_data.shader_ids.first().copied().unwrap_or(0),
                        texture_count: pass_data.stage_texture_ids.len() as u32,
                    });
                    mesh.per_pass_vertex_material_ids
                        .push(pass_data.vertex_material_ids);
                    mesh.per_pass_shader_ids.push(pass_data.shader_ids);
                    mesh.per_pass_dcg_colors.push(pass_data.dcg_colors);
                    mesh.per_pass_dig_colors.push(pass_data.dig_colors);
                    mesh.per_pass_stage_texture_ids
                        .push(pass_data.stage_texture_ids);
                    mesh.stage_texcoords.extend(pass_data.stage_texcoords);
                    mesh.per_stage_face_texcoord_ids
                        .extend(pass_data.stage_per_face_texcoord_ids);
                }
                Err(err) => {
                    warn!("Failed to parse W3D_CHUNK_MATERIAL_PASS: {}", err);
                }
            },
            W3D_CHUNK_TEXTURES => {
                mesh.texture_library.extend(texture_names_in(chunk_data));
            }
            _ => {}
        }
    }

    /// Parse mesh header - C++ compatible W3dMeshHeader3Struct format
    pub(super) fn parse_mesh_header(&self, data: &[u8]) -> Result<MeshHeader> {
        // W3dMeshHeader3Struct layout:
        // 0: uint32 Version
        // 4: uint32 Attributes
        // 8: char MeshName[16]
        // 24: char ContainerName[16]
        // 40: uint32 NumTris
        // 44: uint32 NumVertices
        // 48: uint32 NumMaterials
        // 52: uint32 NumDamageStages
        // 56: sint32 SortLevel
        // 60: uint32 PrelitVersion
        // 64: uint32 FutureCounts[1]
        // 68: uint32 VertexChannels
        // 72: uint32 FaceChannels
        // Plus bounding box, sphere data...

        if data.len() < 76 {
            // Minimum size for core header fields
            return Err(anyhow!("Mesh header too small: {} bytes", data.len()));
        }

        let version = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
        let attributes = u32::from_le_bytes([data[4], data[5], data[6], data[7]]);
        let num_triangles = u32::from_le_bytes([data[40], data[41], data[42], data[43]]);
        let num_vertices = u32::from_le_bytes([data[44], data[45], data[46], data[47]]);

        // Extract mesh name (null-terminated string at offset 8, max 16 chars)
        let mut mesh_name = String::new();
        for i in 8..24 {
            if i >= data.len() || data[i] == 0 {
                break;
            }
            mesh_name.push(data[i] as char);
        }

        // Extract container name (null-terminated string at offset 24, max 16 chars)
        let mut container_name = String::new();
        for i in 24..40 {
            if i >= data.len() || data[i] == 0 {
                break;
            }
            container_name.push(data[i] as char);
        }

        debug!(
            "Mesh header - version: 0x{:08X}, attributes: 0x{:08X}, triangles: {}, vertices: {}, mesh_name: '{}', container: '{}'",
            version, attributes, num_triangles, num_vertices, mesh_name, container_name
        );

        Ok(MeshHeader {
            version,
            flags: attributes, // attributes field is what was called flags in the old structure
            num_triangles,
            num_vertices,
            mesh_name: if mesh_name.is_empty() {
                "unnamed_mesh".to_string()
            } else {
                mesh_name
            },
            container_name,
        })
    }

    /// Parse one exact source `W3dVertInfStruct` per declared mesh vertex.
    ///
    /// `MeshGeometryClass::read_vertex_influences` reads `sizeof` bytes for
    /// every `Get_Vertex_Count()` entry and returns `WW3D_ERROR_LOAD_FAILED`
    /// on the first short read. It does not validate or reinterpret the pad
    /// bytes, and `Close_Chunk` discards any remaining trailing data. Keeping
    /// that shape matters: an arbitrary extra byte is not a malformed record,
    /// while even one missing byte from the required records makes the C++
    /// reader fail. Main rejects that mesh rather than leaving a partial skin
    /// array behind.
    pub(super) fn parse_vertex_influences_with_count(
        &self,
        data: &[u8],
        expected_count: Option<u32>,
    ) -> Result<Vec<W3dVertInfStruct>> {
        let vertex_count = usize::try_from(
            expected_count.ok_or_else(|| anyhow!("vertex influences precede mesh header"))?,
        )
        .map_err(|_| anyhow!("mesh vertex count does not fit usize"))?;
        let required_size = vertex_count
            .checked_mul(W3D_VERTEX_INFLUENCE_RECORD_SIZE)
            .ok_or_else(|| anyhow!("vertex influence byte count overflow"))?;
        if data.len() < required_size {
            return Err(anyhow!(
                "insufficient vertex influence data: need {} bytes, have {} (for {} vertices)",
                required_size,
                data.len(),
                vertex_count
            ));
        }

        let mut influences = Vec::with_capacity(vertex_count);
        for record in data[..required_size]
            .as_chunks::<W3D_VERTEX_INFLUENCE_RECORD_SIZE>()
            .0
        {
            let bone_idx = u16::from_le_bytes([record[0], record[1]]);
            let mut pad = [0u8; 6];
            pad.copy_from_slice(&record[2..W3D_VERTEX_INFLUENCE_RECORD_SIZE]);
            influences.push(W3dVertInfStruct { bone_idx, pad });
        }
        Ok(influences)
    }

    /// Parse vertices array with expected count validation - C++ compatible version
    pub(super) fn parse_vertices_with_count(
        &self,
        data: &[u8],
        expected_count: Option<u32>,
    ) -> Result<Vec<[f32; 3]>> {
        // A declared vertex count limits the read. Extra padding is allowed.
        let count = expected_count.map_or(data.len() / 12, |n| n as usize);
        if count > data.len() / 12 {
            return Err(anyhow!(
                "Insufficient vertex data: need {} bytes, have {} (for {} vertices)",
                count as u64 * 12,
                data.len(),
                count
            ));
        }
        let mut vertices = Vec::with_capacity(count);
        for (index, row) in word_records::<3>(data).take(count).enumerate() {
            let point = row.map(f32::from_le_bytes);
            if point.iter().all(|v| v.is_finite()) {
                vertices.push(point);
            } else {
                warn!("Vertex {index} has non-finite coordinates: {point:?}");
            }
        }
        if vertices.is_empty() {
            return Err(anyhow!("No valid vertices parsed from data"));
        }
        Ok(vertices)
    }

    pub(super) fn parse_normals(&self, data: &[u8]) -> Result<Vec<[f32; 3]>> {
        if !data.len().is_multiple_of(12) {
            return Err(anyhow!("Invalid normals data size: {}", data.len()));
        }
        Ok(word_records::<3>(data)
            .map(|row| row.map(f32::from_le_bytes))
            .collect())
    }

    pub(super) fn parse_texcoords(&self, data: &[u8]) -> Result<Vec<[f32; 2]>> {
        if !data.len().is_multiple_of(8) {
            return Err(anyhow!("Invalid texcoords data size: {}", data.len()));
        }
        // WW3D stores the V coordinate upside down.
        Ok(word_records::<2>(data)
            .map(|row| {
                let [u, v] = row.map(f32::from_le_bytes);
                [u, 1.0 - v]
            })
            .collect())
    }

    pub(super) fn parse_vertex_colors(&self, data: &[u8]) -> Result<Vec<[f32; 4]>> {
        let channel = |byte| f32::from(byte) / 255.0;
        // RGB takes precedence when both layouts fit.
        if let (rgb, []) = data.as_chunks::<3>() {
            return Ok(rgb
                .iter()
                .map(|&[r, g, b]| [channel(r), channel(g), channel(b), 1.0])
                .collect());
        }
        if let (rgba, []) = data.as_chunks::<4>() {
            return Ok(rgba.iter().map(|pixel| pixel.map(channel)).collect());
        }
        Err(anyhow!("Invalid vertex colors data size: {}", data.len()))
    }

    /// Parse material info
    pub(super) fn parse_material_info(&self, data: &[u8]) -> Result<W3DMaterial> {
        if data.len() < 4 {
            // Need at least 4 bytes for basic parsing
            return Err(anyhow!("Material info chunk too small: {}", data.len()));
        }

        // Material info structure is complex, let's extract basic information
        let mut material = W3DMaterial::default();

        // For small material info chunks (16 bytes), extract basic properties
        // For larger chunks, try to extract more detailed information

        if data.len() >= 48 {
            // Extract C++ VertexMaterialClass compatible color values for larger chunks
            let diffuse_r = f32::from_le_bytes(data[32..36].try_into().unwrap_or([0; 4]));
            let diffuse_g = f32::from_le_bytes(data[36..40].try_into().unwrap_or([0; 4]));
            let diffuse_b = f32::from_le_bytes(data[40..44].try_into().unwrap_or([0; 4]));

            if diffuse_r.is_finite() && diffuse_g.is_finite() && diffuse_b.is_finite() {
                material.diffuse_color = Vec3::new(diffuse_r, diffuse_g, diffuse_b);
            }
        }

        if data.len() >= 32 {
            // Try to extract material name for larger chunks
            let mut name = String::new();
            for i in 0..std::cmp::min(32, data.len()) {
                if data[i] == 0 {
                    break;
                }
                if data[i].is_ascii() && data[i] >= 32 {
                    name.push(data[i] as char);
                }
            }
            if !name.is_empty() {
                material.name = name;
            }
        } else if data.len() >= 16 {
            // For small material info chunks (16 bytes), extract basic properties
            debug!("Parsing 16-byte material info chunk - basic material properties");

            // Try to extract some basic properties from the first few bytes
            // Material index or type might be at the beginning
            let material_type = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
            debug!("Material type/index: 0x{:08X}", material_type);

            // Set basic properties for small chunks
            material.name = format!("material_{:08X}", material_type);
            material.diffuse_color = Vec3::new(0.8, 0.8, 0.8); // Default gray
        }

        // Note: Texture names are now loaded separately from W3D_CHUNK_TEXTURES
        // They will be associated with materials through material passes

        // Set C++ compatible material properties
        material.stage0_mapping.uv_source = UVSource::UV0;
        material.stage0_mapping.blend_mode = TextureBlendMode::Modulate;
        material.blend_mode = BlendMode::Opaque;

        // Set texture name in stage 0 if found
        if let Some(ref texture_name) = material.texture_name {
            material.stage0_mapping.texture_name = Some(texture_name.clone());
        }

        debug!(
            "Parsed material: name='{}', diffuse={:?}, texture={:?}",
            material.name, material.diffuse_color, material.texture_name
        );

        Ok(material)
    }

    pub(super) fn parse_materials3_chunk(&self, data: &[u8], model: &mut W3DModel) {
        for result in checked_chunks(data) {
            let chunk = match result {
                Ok(chunk) => chunk,
                Err(header) => {
                    warn!("Invalid materials3 chunk size: {}", header.actual_size());
                    break;
                }
            };
            if chunk.chunk_type != W3D_CHUNK_MATERIAL3 || !chunk.is_container {
                continue;
            }
            let material = parse_material3(chunk.data);
            if let Some(texture) = &material.texture_name {
                model.texture_names.push(texture.clone());
            }
            model.materials.insert(material.name.clone(), material);
        }
    }

    pub(super) fn parse_triangles(&self, data: &[u8]) -> Result<Vec<[u32; 3]>> {
        // W3dTriStruct format: 3 x uint32 vertex indices, uint32 attributes, W3dVectorStruct normal, float32 distance
        // Total size: 3*4 + 4 + 3*4 + 4 = 32 bytes per triangle
        pub(super) const TRI_STRUCT_SIZE: usize = 32;

        if !data.len().is_multiple_of(TRI_STRUCT_SIZE) {
            return Err(anyhow!(
                "Invalid triangles data size: {} (expected multiple of {})",
                data.len(),
                TRI_STRUCT_SIZE
            ));
        }

        // The first three of eight words in W3dTriStruct are vertex IDs.
        Ok(word_records::<8>(data)
            .map(|&[a, b, c, ..]| [a, b, c].map(u32::from_le_bytes))
            .collect())
    }

    /// Build final mesh from parsed data
    pub(super) fn build_mesh_from_data(
        &self,
        mesh: &mut W3DMesh,
        vertices: Vec<[f32; 3]>,
        normals: Vec<[f32; 3]>,
        texcoords: &[[f32; 2]],
        vertex_colors: Vec<[f32; 4]>,
        triangles: Vec<[u32; 3]>,
    ) -> Result<()> {
        if vertices.is_empty() {
            return Err(anyhow!("No vertices in mesh"));
        }

        let vertex_count = vertices.len();
        mesh.vertices.clear();
        mesh.vertices.reserve(vertex_count);
        mesh.indices.clear();

        // Build vertices with available data
        for i in 0..vertex_count {
            let position = w3d_position_to_world(vertices[i]);
            let normal = if i < normals.len() {
                w3d_normal_to_world(normals[i])
            } else {
                [0.0, 1.0, 0.0]
            };
            let uv = if i < texcoords.len() {
                texcoords[i]
            } else {
                [0.0, 0.0]
            };
            let color = if i < vertex_colors.len() {
                vertex_colors[i]
            } else {
                [1.0, 1.0, 1.0, 1.0]
            };

            mesh.vertices.push(W3DVertex {
                position,
                normal,
                uv,
                color,
            });
        }
        mesh.vertices_in_render_space = true;
        mesh.has_explicit_vertex_colors = !vertex_colors.is_empty();

        // Build indices from triangles
        for triangle in triangles {
            if triangle[0] < vertex_count as u32
                && triangle[1] < vertex_count as u32
                && triangle[2] < vertex_count as u32
            {
                push_world_space_triangle(&mut mesh.indices, triangle[0], triangle[1], triangle[2]);
            }
        }

        // C++ parity: never synthesize triangle lists when triangle chunks are missing/invalid.
        if mesh.indices.is_empty() {
            return Err(anyhow!("mesh '{}' has no valid triangles", mesh.name));
        }

        debug!(
            "Built mesh with {} vertices and {} indices",
            mesh.vertices.len(),
            mesh.indices.len()
        );
        Ok(())
    }

    /// Load C&C model by exact asset name.
    pub async fn load_cnc_model(
        &self,
        archive_system: &mut ArchiveFileSystem,
        unit_name: &str,
    ) -> Result<W3DModel> {
        self.load_model(archive_system, unit_name).await
    }

    /// List available W3D models in archives
    pub fn list_available_models(&self, archive_system: &ArchiveFileSystem) -> Vec<String> {
        let mut models = Vec::new();
        let all_files = archive_system.list_all_files();

        for file in all_files {
            if file.to_lowercase().ends_with(".w3d") {
                models.push(file);
            }
        }

        models.sort();
        models
    }
}

/// C++ `MeshModelClass::Load_W3D` prelit wrapper choice (meshmdlio.cpp:256-293)
/// under `WW3D::PRELIT_MODE_LIGHTMAP_MULTI_PASS`, the mode the game sets
/// (ww3d.cpp:127, W3DDisplay.cpp:712): multi-pass, else vertex, else unlit.
pub(super) fn selected_prelit_chunk_id(attributes: u32) -> Option<u32> {
    if attributes & W3D_MESH_FLAG_PRELIT_MASK == 0 {
        return None;
    }
    Some(if attributes & W3D_MESH_FLAG_PRELIT_LIGHTMAP_MULTI_PASS != 0 {
        W3D_CHUNK_PRELIT_LIGHTMAP_MULTI_PASS
    } else if attributes & W3D_MESH_FLAG_PRELIT_VERTEX != 0 {
        W3D_CHUNK_PRELIT_VERTEX
    } else {
        W3D_CHUNK_PRELIT_UNLIT
    })
}

/// File and nested model readers reject malformed compressed animations.
/// Other truncated payloads retain the already decoded prefix.
pub(super) fn model_chunks<'a>(
    data: &'a [u8],
    scope: &'static str,
    limit: usize,
) -> impl Iterator<Item = Result<W3dChunkRef<'a>>> {
    checked_chunks(data)
        .take(limit)
        .enumerate()
        .filter_map(move |(i, result)| {
            if i + 1 == limit {
                warn!("W3D {scope} reached its {limit}-chunk limit");
            }
            match result {
                Err(header) if header.chunk_type == W3D_CHUNK_COMPRESSED_ANIMATION => {
                    Some(Err(anyhow!("compressed animation exceeds {scope}")))
                }
                Err(header) => {
                    warn!(
                        "W3D chunk {:#X} exceeds {scope} ({} bytes)",
                        header.chunk_type,
                        header.actual_size()
                    );
                    None
                }
                Ok(chunk) if chunk.data.is_empty() => {
                    if chunk.chunk_type == W3D_CHUNK_COMPRESSED_ANIMATION {
                        return Some(Err(anyhow!("empty compressed animation")));
                    }
                    warn!("Skipping empty W3D {scope} chunk {:#X}", chunk.chunk_type);
                    None
                }
                Ok(chunk) => Some(Ok(chunk)),
            }
        })
}

fn asset_name(data: &[u8]) -> Option<String> {
    let name: String = data
        .iter()
        .copied()
        .take_while(|&byte| byte != 0)
        .filter(|&byte| (32..=127).contains(&byte))
        .map(char::from)
        .collect();
    (!name.is_empty()).then_some(name)
}

pub(super) fn texture_names_in(data: &[u8]) -> impl Iterator<Item = String> + '_ {
    checked_chunks(data)
        .map_while(|result| match result {
            Ok(chunk) => Some(chunk),
            Err(header) => {
                warn!("Invalid W3D texture chunk size: {}", header.actual_size());
                None
            }
        })
        .filter(|chunk| chunk.chunk_type == W3D_CHUNK_TEXTURE && chunk.is_container)
        .filter_map(|chunk| {
            // Texture leaves store a plain length. A tagged leaf ended the old
            // walk. Of the valid names before it, the last nonempty one wins.
            sub_chunks(chunk.data)
                .take_while(|leaf| !leaf.is_container)
                .filter(|leaf| leaf.chunk_type == W3D_CHUNK_TEXTURE_NAME)
                .filter_map(|leaf| asset_name(leaf.data))
                .last()
        })
}

fn parse_material3(data: &[u8]) -> W3DMaterial {
    let mut material = W3DMaterial {
        name: "unnamed_material3".into(),
        blend_mode: BlendMode::Opaque,
        ..Default::default()
    };
    material.stage0_mapping.uv_source = UVSource::UV0;
    material.stage0_mapping.blend_mode = TextureBlendMode::Modulate;
    for chunk in sub_chunks(data) {
        match chunk.chunk_type {
            W3D_CHUNK_MATERIAL3_NAME => {
                if let Some(name) = asset_name(chunk.data) {
                    material.name = name;
                }
            }
            W3D_CHUNK_MATERIAL3_INFO => {
                material.diffuse_color = Vec3::splat(0.8);
                material.specular_color = Vec3::splat(0.2);
                material.shininess = 16.0;
                material.opacity = 1.0;
            }
            W3D_CHUNK_MATERIAL3_DC_MAP => {
                // Unlike texture names, the first nonempty filename wins.
                let filename = sub_chunks(chunk.data)
                    .take_while(|leaf| !leaf.is_container)
                    .filter(|leaf| leaf.chunk_type == W3D_CHUNK_MAP3_FILENAME)
                    .find_map(|leaf| asset_name(leaf.data));
                if let Some(name) = filename {
                    material.stage0_mapping.texture_name = Some(name.clone());
                    material.texture_name = Some(name);
                }
            }
            _ => {}
        }
    }
    material
}

/// Complete rows of little-endian words. Each reader decides whether a
/// partial trailing record is legal for its chunk type.
fn word_records<const N: usize>(data: &[u8]) -> std::slice::Iter<'_, [[u8; 4]; N]> {
    let (words, _) = data.as_chunks::<4>();
    words.as_chunks::<N>().0.iter()
}
