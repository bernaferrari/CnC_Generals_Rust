use super::terrain_tracks::{TerrainTrackVertex, track_quad_indices};

#[derive(Default)]
struct TankTrackDraws {
    materials: HashMap<String, Option<BindGroup>>,
    bands: Vec<TankTrackBand>,
    vertices: Vec<TerrainTrackVertex>,
    uploaded_vertices: Vec<TerrainTrackVertex>,
    vertex_buffer: Option<Buffer>,
    index_buffer: Option<Buffer>,
}

struct TankTrackBand {
    base_vertex: i32,
    index_count: u32,
    material: BindGroup,
}

impl TerrainTrackVertex {
    fn gpu_layout() -> wgpu::VertexBufferLayout<'static> {
        const ATTRIBUTES: [wgpu::VertexAttribute; 3] = wgpu::vertex_attr_array![
            0 => Float32x3,
            1 => Uint32,
            2 => Float32x2,
        ];
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Self>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &ATTRIBUTES,
        }
    }
}

impl TerrainVisualImpl {
    /// Age the receiving tread pool at the WW3D clock published before this Display.
    pub fn age_tank_tracks(&mut self, previous_sync_ms: u32) {
        self.terrain_tracks.update(previous_sync_ms as i32);
    }

    /// C++ W3DTerrainTracks::Render and ::flush. Build the bands in used-list
    /// order after the displayed world has completed its Drawable callbacks.
    pub fn prepare_tank_track_draws(
        &mut self,
        read_asset: impl FnMut(&str) -> Option<Vec<u8>>,
    ) {
        self.prepare_tank_track_draws_on_ground(None, read_asset);
    }

    pub fn prepare_tank_track_draws_on_ground(
        &mut self,
        ground: Option<&generals_sim::environment::EnvironmentField>,
        mut read_asset: impl FnMut(&str) -> Option<Vec<u8>>,
    ) {
        let enhanced = self.surface_detail_enabled();
        let draws = &mut self.tank_track_draws;
        draws.bands.clear();
        let Some(map) = self.height_map.as_ref() else { return };
        if !self.enabled {
            return;
        }
        let (Some(device), Some(queue), Some(layout), Some(sampler)) = (
            self.device.as_deref(),
            self.queue.as_deref(),
            self.road_texture_bind_group_layout.as_deref(),
            self.road_sampler.as_ref(),
        ) else {
            return;
        };
        let lighting = self.chunk_manager.static_lighting();
        let diffuse = crate::terrain::scorch_mesh::scorch_diffuse_bgra(
            lighting.ambient,
            lighting.scorch_diffuse,
        );
        let config = self.terrain_tracks.config();
        draws.vertices.clear();
        for track in self.terrain_tracks.native_draw_bands() {
            let key = track.texture_key();
            let material = if let Some(material) = draws.materials.get(key) {
                material.clone()
            } else {
                let filename = key.replace('\\', "/");
                let asset_path = if filename.contains('/') {
                    filename
                } else {
                    format!("Art/Textures/{filename}")
                };
                let path = std::path::Path::new(&asset_path);
                let texture = ["dds", "tga"].into_iter().find_map(|extension| {
                    let path = path.with_extension(extension);
                    let bytes = read_asset(path.to_str()?)?;
                    Self::upload_runtime_texture(device, queue, &path, &bytes, u32::MAX).ok()
                });
                let material = texture.map(|texture| {
                    let view = texture.create_view(&Default::default());
                    device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("Authored Tank Track Texture"),
                        layout,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: wgpu::BindingResource::TextureView(&view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::Sampler(sampler),
                            },
                        ],
                    })
                });
                draws.materials.insert(key.to_owned(), material.clone());
                material
            };
            let Some(material) = material else {
                continue;
            };
            let base_vertex = draws.vertices.len() as i32;
            if enhanced {
                track.append_imprints(config, diffuse, &mut draws.vertices, |edge, alpha| {
                    use crate::terrain::{scorch_mesh::ImpactSurface, terrain_tracks::TerrainTrackLayer};
                    if alpha <= 0. { return (0., 1.); }
                    let p = (edge.endpoint_pos[0] + edge.endpoint_pos[1]) * 0.5;
                    let surface = match edge.layer {
                        TerrainTrackLayer::Ground => self.road_impact_surfaces.at(p.x, p.y)
                            .unwrap_or_else(|| surface_at(map, &self.source_surfaces, p.x, p.y)),
                        TerrainTrackLayer::Other => ImpactSurface::Stone,
                    };
                    let (dry, softness) = match surface {
                        ImpactSurface::Stone | ImpactSurface::Concrete => (0.42 * alpha * alpha, 0.),
                        ImpactSurface::Turf => (0.68 * alpha, 0.35),
                        ImpactSurface::Soil => (alpha, 0.7),
                        ImpactSurface::Sand => (alpha * (1. + 0.38 * (1. - alpha)), 0.9),
                        ImpactSurface::Snow => (alpha * (2. - alpha), 1.),
                    };
                    // Damp impressions keep contrast while the authored edge
                    // fades. Never change its lifetime or restart transparency.
                    // A road or bridge can cover wet sand. Its hard surface
                    // must not inherit the buried material's track depth.
                    let opacity = ground.filter(|_| softness > 0.).map_or(dry, |field| {
                        field.sample(glam::Vec2::new(p.x, p.y)).track_opacity(dry)
                    });
                    crate::terrain::terrain_tracks::weighted_imprint(opacity, edge.weight, softness)
                });
            } else {
                track.append_draw_vertices(config, diffuse, &mut draws.vertices);
            }
            draws.bands.push(TankTrackBand {
                base_vertex,
                index_count: (track.active_edge_count() as u32 - 1) * 6,
                material,
            });
        }
        if draws.bands.is_empty() {
            return;
        }

        // W3DTerrainTracks reuses one immutable index prefix with a different
        // base vertex for each band, even as the ring fills, wraps and fades.
        let quads = config.max_tank_track_edges - 1;
        let index_bytes = (quads * 6 * std::mem::size_of::<u32>()) as u64;
        if draws
            .index_buffer
            .as_ref()
            .is_none_or(|buffer| buffer.size() < index_bytes)
        {
            let indices: Vec<u32> = (0..quads as u32)
                .flat_map(|i| track_quad_indices(i * 2))
                .collect();
            draws.index_buffer = Some(device.create_buffer_init(
                &wgpu::util::BufferInitDescriptor {
                    label: Some("Tank Track Indices"),
                    contents: cast_slice(&indices),
                    usage: wgpu::BufferUsages::INDEX,
                },
            ));
        }
        // The fade clock can advance without changing the quantized alpha.
        // Compare the actual upload bytes, including positions and UVs.
        let data: &[u8] = cast_slice(&draws.vertices);
        if data != cast_slice::<_, u8>(&draws.uploaded_vertices) {
            Self::write_reusable_terrain_buffer(
                device,
                Some(queue),
                &mut draws.vertex_buffer,
                "Tank Track Vertices",
                data,
                wgpu::BufferUsages::VERTEX,
            );
            std::mem::swap(&mut draws.vertices, &mut draws.uploaded_vertices);
        }
    }

    fn record_tank_track_draws(&self, pass: &mut RenderPass<'_>) {
        let draws = &self.tank_track_draws;
        let (Some(pipeline), Some(camera), Some(vertices), Some(indices)) = (
            self.tank_track_pipeline.as_ref(),
            self.terrain_camera_bind_group.as_ref(),
            draws.vertex_buffer.as_ref(),
            draws.index_buffer.as_ref(),
        ) else {
            return;
        };
        if draws.bands.is_empty() {
            return;
        }
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, camera, &[]);
        pass.set_vertex_buffer(0, vertices.slice(..));
        pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
        let mut current_material = None;
        for band in &draws.bands {
            if current_material != Some(&band.material) {
                pass.set_bind_group(1, &band.material, &[]);
                current_material = Some(&band.material);
            }
            pass.draw_indexed(0..band.index_count, band.base_vertex, 0..1);
        }
    }
}
