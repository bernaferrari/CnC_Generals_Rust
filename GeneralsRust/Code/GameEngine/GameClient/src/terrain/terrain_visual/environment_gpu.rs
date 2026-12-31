// Enhanced ground memory sampled by the terrain base pass: one packed RGBA8
// word per 16-unit cell of the shared `EnvironmentField` (heat, wetness,
// disturbance, scorch), plus the field's finer crater/rut relief. The material group already uses all sixteen sampled
// textures, so the cells live in a read-only storage buffer and the shader
// filters them itself. Without an attached field, zeroed parameters disable reads.

// The CPU and the GPU sample the same published field. Repeated draws of
// a snapshot are free of uploads; a new revision sends only changed rows.
/// Inclusive of every nonzero texel, including gaps between marks. Maintained
/// from the same packed words as the GPU field.
#[derive(Default)]
struct MarkedRows {
    cols: usize,
    spans: Vec<std::ops::Range<usize>>,
}

impl MarkedRows {
    fn reset(&mut self, cols: usize, rows: usize) {
        self.cols = cols;
        self.spans.clear();
        self.spans.resize(rows, 0..0);
    }

    fn update(&mut self, first: usize, words: &[u32]) {
        for (i, row) in words.chunks_exact(self.cols).enumerate() {
            self.spans[first + i] = match row.iter().position(|&w| w != 0) {
                None => 0..0,
                Some(start) => start..row.iter().rposition(|&w| w != 0).map_or(start, |last| last + 1),
            };
        }
    }

    fn intersects(&self, origin: [f32; 2], step: f32, lo: [f32; 2], hi: [f32; 2]) -> bool {
        if self.spans.is_empty() || self.cols == 0 {
            return false;
        }
        // Bilinear reads of cell centres can reach a neighbour on either side.
        // Off-map positions clamp to the first/last texel just as in WGSL.
        let footprint = |axis: usize, size: usize| {
            let a = ((lo[axis] - origin[axis]) / step).floor() as usize;
            let b = ((hi[axis] - origin[axis]) / step).floor() as usize;
            a.saturating_sub(1).min(size - 1)..b.saturating_add(2).min(size)
        };
        let x = footprint(0, self.cols);
        self.spans[footprint(1, self.spans.len())].iter()
            .any(|span| span.end > x.start && span.start < x.end)
    }
}

#[derive(Default)]
struct GroundMemoryGpuState {
    surface_marks: MarkedRows,
    relief_marks: MarkedRows,
    layout: Option<Arc<BindGroupLayout>>,
    neutral: Option<BindGroup>,
    foundations: Option<Buffer>,
    lattice: Option<Buffer>,
    walls: Vec<generals_sim::airflow::AirObstacle>,
    incoming: Vec<generals_sim::airflow::AirObstacle>,
    wall_epoch: Option<(u32, usize)>,
    cells: Option<Buffer>,
    params: Option<Buffer>,
    /// Crater/rut words, one per relief cell (one zero word until marked).
    relief: Option<Buffer>,
    bind_group: Option<BindGroup>,
    /// Columns, rows and world origin of the uploaded field, then relief
    /// columns and rows (zero while the ground is unmarked).
    key: Option<(u32, u32, [u32; 2], [u32; 2])>,
    /// Revisions are local to a field, including after a same-size map reload.
    source: Option<Arc<()>>,
    /// Relief revision already on the GPU.
    relief_revision: u64,
    /// Cell revision already on the GPU.
    cell_revision: u64,
    deck_revision: u64,
    /// What lies on bridges, in the layout of the ground's own words. Only
    /// allocated once something has happened on one.
    deck_cells: Option<Buffer>,
    deck_group: Option<BindGroup>,
    deck_rows: Option<(usize, usize)>,
    upload_scratch: Vec<u32>,
    taint_scratch: Vec<u32>,
    /// Rows still containing a stain or a live dose, including skipped ticks.
    tainted_rows: Vec<bool>,
    tainted_count: usize,
    /// Parameters already written to the uniform; skipped while unchanged.
    last_params: Option<GroundMemoryParams>,
}

/// `GroundMemory` in `ground_memory.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct GroundMemoryParams {
    origin: [f32; 2],
    size: [f32; 2],
    relief_origin: [f32; 2],
    relief_size: [f32; 2],
    light: [f32; 4],
}

/// Unit vector toward the sun from the Y-up light direction, straight up when unset.
fn toward_sun(sun_direction: Vec3) -> [f32; 4] {
    let l = (-sun_direction).normalize_or(Vec3::Y);
    [l.x, l.y, l.z, 0.]
}

impl TerrainVisualImpl {
    fn ground_activity(&self, bounds: Option<&ChunkLightBounds>) -> flow_grid::GroundActivity {
        use flow_grid::GroundActivity::*;
        use generals_sim::environment::{CELL, relief::RELIEF_CELL};
        let (Some(bounds), Some(camera)) = (bounds, &self.gpu.terrain_uniforms_uploaded) else {
            return Wake;
        };
        let (lo, hi) = bounds.ground_extent();
        let activity = camera.pulses.ground_activity(&camera.wash, lo, hi);
        if activity != Undisturbed {
            return activity;
        }
        if camera.grid_center_step[2] > 0. {
            return Marked;
        }
        let state = &self.overlays.ground_memory_gpu;
        if state.bind_group.is_none() || state.last_params.is_some_and(|p| {
            !state.surface_marks.intersects(p.origin, CELL, lo, hi)
                && !state.relief_marks.intersects(p.relief_origin, RELIEF_CELL, lo, hi)
        }) {
            Undisturbed
        } else {
            Marked
        }
    }

    /// Populate the immutable lookup once per device. Only world-space noise
    /// corners are static. The shaders still evaluate moving footprints live.
    fn prepare_surface_lattice(&mut self, device: &wgpu::Device, shader: &wgpu::ShaderModule) {
        let Some(queue) = &self.gpu.queue else { return };
        let state = &mut self.overlays.ground_memory_gpu;
        if state.lattice.as_ref().is_some_and(|b| b.size() > 16) {
            return;
        }
        // This cache is optional. A device with a small binding limit keeps
        // the exact procedural path through the neutral ground binding.
        const QUADS: u32 = 512 * 1024;
        let limits = device.limits();
        if limits.max_buffer_size.min(limits.max_storage_buffer_binding_size) < u64::from(QUADS) * 16
            || limits.max_compute_workgroups_per_dimension < QUADS.div_ceil(64)
        {
            return;
        }
        let lattice = Self::ground_memory_words(device, "World surface lattice", QUADS as usize * 4);
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Build terrain lattice"),
            layout: None,
            module: shader,
            entry_point: Some("prepare_surface_lattice"),
            compilation_options: Default::default(),
            cache: None,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Terrain lattice output"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry { binding: 1, resource: lattice.as_entire_binding() }],
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.dispatch_workgroups(QUADS.div_ceil(64), 1, 1);
        }
        queue.submit([encoder.finish()]);
        state.lattice = Some(lattice);
        if let Some(layout) = state.layout.clone() {
            self.bind_foundations(device, &layout);
        }
    }

    /// Group 2 of the terrain base and extra-blend pipelines.
    fn ground_memory_layout(&mut self, device: &wgpu::Device) -> Arc<BindGroupLayout> {
        if let Some(layout) = &self.overlays.ground_memory_gpu.layout {
            return Arc::clone(layout);
        }
        let buffer = |binding, ty, visibility| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: wgpu::BindingType::Buffer { ty, has_dynamic_offset: false, min_binding_size: None },
            count: None,
        };
        let storage = wgpu::BufferBindingType::Storage { read_only: true };
        let layout = Arc::new(device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Terrain ground memory layout"),
            entries: &[
                buffer(0, storage, wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE),
                // The terrain vertex stage sinks craters by the relief.
                buffer(1, wgpu::BufferBindingType::Uniform, wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE),
                buffer(2, storage, wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE),
                buffer(3, storage, wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE),
                buffer(4, storage, wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE),
            ],
        }));
        // Standalone water and road layouts can precede terrain setup.
        // A one-element binding always uses the procedural fallback.
        self.overlays.ground_memory_gpu.lattice.get_or_insert_with(|| {
            Self::ground_memory_words(device, "Neutral terrain lattice", 4)
        });
        self.overlays.ground_memory_gpu.layout = Some(Arc::clone(&layout));
        self.bind_foundations(device, &layout);
        layout
    }

    fn bind_foundations(&mut self, device: &wgpu::Device, layout: &BindGroupLayout) {
        let state = &mut self.overlays.ground_memory_gpu;
        let lattice = state.lattice.as_ref().expect("ground layout initializes lattice");
        let words = foundations::pack(&state.walls);
        let index = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Terrain foundation grid"),
            contents: bytemuck::cast_slice(&words),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let zero = Self::ground_memory_words(device, "Terrain neutral ground", 1);
        let params = Self::ground_memory_params(device);
        state.neutral = Some(Self::ground_memory_bind_group(device, layout, &zero, &params, &zero, &index, lattice));
        if state.key.is_some() {
            if let (Some(cells), Some(params), Some(relief)) = (&state.cells, &state.params, &state.relief) {
                state.bind_group = Some(Self::ground_memory_bind_group(device, layout, cells, params, relief, &index, lattice));
            }
        }
        state.foundations = Some(index);
        state.deck_group = None;
    }

    fn ground_memory_words(device: &wgpu::Device, label: &str, count: usize) -> Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: 4 * count.max(1) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    /// Zeroed parameters disable every group 2 read.
    fn ground_memory_params(device: &wgpu::Device) -> Buffer {
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Terrain ground memory params"),
            contents: bytemuck::bytes_of(&GroundMemoryParams::default()),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        })
    }

    fn ground_memory_bind_group(
        device: &wgpu::Device,
        layout: &BindGroupLayout,
        cells: &Buffer,
        params: &Buffer,
        relief: &Buffer,
        foundations: &Buffer,
        lattice: &Buffer,
    ) -> BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Terrain ground memory"),
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: cells.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: params.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 2, resource: relief.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 3, resource: foundations.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 4, resource: lattice.as_entire_binding() },
            ],
        })
    }

    /// Mirror the shared ground memory for the shaders. A
    /// missing field or a missing device leaves the neutral group bound.
    pub fn sync_ground_memory(&mut self, ground: Option<&generals_sim::environment::EnvironmentField>) {
        let ground = ground.filter(|g| !g.is_empty());
        let (Some(ground), Some(device), Some(queue)) =
            (ground, self.gpu.device.clone(), self.gpu.queue.clone())
        else {
            self.overlays.ground_memory_gpu.bind_group = None;
            self.overlays.ground_memory_gpu.key = None;
            return;
        };
        let layout = self.ground_memory_layout(&device);
        self.vegetation.grove.wither(self.clock.time, |at| ground.harm_at(at));
        let (cols, rows) = ground.dimensions();
        let origin = ground.origin();
        let relief = ground.relief();
        let (relief_cols, relief_rows) = if relief.is_empty() { (0, 0) } else { relief.dimensions() };
        let key = (cols as u32, rows as u32, [origin.x.to_bits(), origin.y.to_bits()],
            [relief_cols as u32, relief_rows as u32]);
        let light = toward_sun(self.lighting.sun_direction);
        let state = &mut self.overlays.ground_memory_gpu;
        let fresh = state.key != Some(key)
            || state.bind_group.is_none()
            || !state.source.as_ref().is_some_and(|s| Arc::ptr_eq(s, ground.revision_source()));
        if fresh {
            let cells = Self::ground_memory_words(&device, "Terrain ground memory cells", 2 * cols * rows);
            let relief_words = Self::ground_memory_words(&device, "Terrain ground relief", relief_cols * relief_rows);
            let params = Self::ground_memory_params(&device);
            state.bind_group = Some(Self::ground_memory_bind_group(&device, &layout, &cells, &params, &relief_words,
                state.foundations.as_ref().expect("ground layout initializes foundations"),
                state.lattice.as_ref().expect("ground layout initializes lattice")));
            state.cells = Some(cells);
            state.params = Some(params);
            state.relief = Some(relief_words);
            state.surface_marks.reset(cols, rows);
            (state.deck_cells, state.deck_group, state.deck_rows) = (None, None, None);
            state.relief_marks.reset(relief_cols, relief_rows);
            state.key = Some(key);
            state.source = Some(Arc::clone(ground.revision_source()));
            state.relief_revision = 0;
            state.cell_revision = 0;
            state.deck_revision = 0;
            state.tainted_count = 0;
            state.tainted_rows.clear();
            state.tainted_rows.resize(rows, false);
            state.last_params = None;
        }
        if !fresh && state.cell_revision == ground.cell_revision()
            && state.relief_revision == relief.revision()
            && state.deck_revision == ground.deck_revision()
            && state.last_params.is_some_and(|p| p.light[..3] == light[..3])
        {
            return;
        }
        if let Some(cells) = &state.cells {
            // Contamination follows the whole grid of surface words.
            let (marks, words, taint) = (&mut state.surface_marks, &mut state.upload_scratch, &mut state.taint_scratch);
            let (stains, count) = (&mut state.tainted_rows, &mut state.tainted_count);
            let mut upload = |r0: usize, r1: usize| {
                ground.pack_rows_into(r0, r1, words);
                ground.pack_taint_into(r0, r1, taint);
                let offset = |row: usize| (4 * row * cols) as u64;
                queue.write_buffer(cells, offset(r0), bytemuck::cast_slice(words));
                // New GPU buffers start clear. Send clean rows only to erase
                // earlier deposits, including the final fading trace.
                let mut write_taint = false;
                for (old, row) in stains[r0..=r1].iter_mut().zip(taint.chunks_exact(cols)) {
                    let active = row.iter().any(|&word| word != 0);
                    write_taint |= *old || active;
                    *count = *count - usize::from(*old) + usize::from(active);
                    *old = active;
                }
                if write_taint {
                    queue.write_buffer(cells, offset(rows + r0), bytemuck::cast_slice(taint));
                }
                for (word, stain) in words.iter_mut().zip(taint.iter()) { *word |= stain; }
                marks.update(r0, words);
            };
            if fresh {
                // A fresh binding owns no cells yet; upload the whole grid
                // once, then track the field's revision like the relief does.
                upload(0, rows - 1);
                state.cell_revision = ground.cell_revision();
            } else if ground.cell_revision() != state.cell_revision {
                // Only the rows stamped since the last upload move; quiet
                // frames upload nothing at all.
                for (r0, r1) in ground.changed_cell_rows(state.cell_revision) {
                    upload(r0, r1);
                }
                state.cell_revision = ground.cell_revision();
            }
        }
        // Publish the danger flag after packing, in the same draw as its first dose.
        if let Some(params) = &state.params {
            let relief_origin = relief.origin();
            let data = GroundMemoryParams {
                origin: [origin.x, origin.y],
                size: [cols as f32, rows as f32],
                relief_origin: [relief_origin.x, relief_origin.y],
                relief_size: [relief_cols as f32, relief_rows as f32],
                light: [light[0], light[1], light[2], f32::from(state.tainted_count != 0)],
            };
            if state.last_params != Some(data) {
                queue.write_buffer(params, 0, bytemuck::bytes_of(&data));
                state.last_params = Some(data);
            }
        }
        // Bridges carry their own memory, laid out like the ground's.
        if fresh || state.deck_revision != ground.deck_revision() {
            state.deck_revision = ground.deck_revision();
            let marked = ground.deck_rows();
            if let Some(r0) = marked.map(|r| r.0).into_iter().chain(state.deck_rows.map(|r| r.0)).min() {
                let r1 = marked.map(|r| r.1).into_iter().chain(state.deck_rows.map(|r| r.1)).max().unwrap_or(r0);
                let cells = state.deck_cells.get_or_insert_with(|| {
                    Self::ground_memory_words(&device, "Bridge deck memory", 2 * cols * rows)
                });
                ground.pack_decks_into(r0, r1, &mut state.upload_scratch, &mut state.taint_scratch);
                let offset = |row: usize| (4 * row * cols) as u64;
                queue.write_buffer(cells, offset(r0), bytemuck::cast_slice(&state.upload_scratch));
                queue.write_buffer(cells, offset(rows + r0), bytemuck::cast_slice(&state.taint_scratch));
                state.deck_rows = marked;
                if state.deck_group.is_none() {
                    let params = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("Bridge deck params"),
                        contents: bytemuck::bytes_of(&GroundMemoryParams {
                            origin: [origin.x, origin.y],
                            size: [cols as f32, rows as f32],
                            relief_origin: [0.; 2],
                            // Negative: a built deck, not worked earth.
                            relief_size: [-1.; 2],
                            light: [light[0], light[1], light[2], 1.],
                        }),
                        usage: wgpu::BufferUsages::UNIFORM,
                    });
                    let flat = Self::ground_memory_words(&device, "Bridge deck relief", 1);
                    state.deck_group = Some(Self::ground_memory_bind_group(&device, &layout, cells, &params, &flat,
                        state.foundations.as_ref().expect("ground layout initializes foundations"),
                        state.lattice.as_ref().expect("ground layout initializes lattice")));
                }
            }
        }
        // Craters and ruts only touch a few rows; upload just those.
        if let (Some(words), false) = (&state.relief, relief.is_empty()) {
            if relief.revision() != state.relief_revision {
                for (r0, r1) in relief.changed_rows(state.relief_revision) {
                    let offset = (4 * r0 * relief_cols) as u64;
                    relief.pack_rows_into(r0, r1, &mut state.upload_scratch);
                    state.relief_marks.update(r0, &state.upload_scratch);
                    queue.write_buffer(words, offset, bytemuck::cast_slice(&state.upload_scratch));
                }
                state.relief_revision = relief.revision();
            }
        }
    }

    /// Bridges read what happened on them, or nothing at all.
    fn deck_memory_binding(&self) -> Option<&BindGroup> {
        self.overlays.ground_memory_gpu.deck_group.as_ref().filter(|_| self.overlays.ground_memory_gpu.bind_group.is_some())
            .or(self.overlays.ground_memory_gpu.neutral.as_ref())
    }

    /// The group 2 binding for terrain draws: live memory or the zero word.
    fn ground_memory_binding(&self) -> Option<&BindGroup> {
        self.overlays.ground_memory_gpu.bind_group.as_ref().or(self.overlays.ground_memory_gpu.neutral.as_ref())
    }
}

#[cfg(test)]
mod ground_memory_gpu_tests {
    use super::*;
    use generals_sim::environment::EnvironmentField;
    use generals_sim::material::Material;

    #[test]
    fn uploaded_coverage_handles_filter_edges_partial_clears_and_reloads() {
        let mut rows = MarkedRows::default();
        rows.reset(6, 6);
        let touches = |rows: &MarkedRows, x, z| rows.intersects([-20., 10.], 5., [x, z], [x, z]);
        rows.update(2, &[0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0, 0]);
        assert!(touches(&rows, -6., 19.));
        assert!(touches(&rows, -12., 27.));
        assert!(!touches(&rows, -20., 10.));
        rows.update(2, &[0; 6]);
        assert!(!touches(&rows, -6., 19.));
        assert!(touches(&rows, -12., 27.));
        rows.update(5, &[1, 0, 0, 0, 0, 1]);
        assert!(touches(&rows, -80., 70.));
        assert!(touches(&rows, 80., 70.));
        rows.reset(6, 6);
        assert!(!touches(&rows, 80., 70.));
    }

    #[test]
    #[ignore = "requires a serialized native GPU"]
    fn terrain_binds_each_ground_revision_and_clears_to_neutral() {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
        let (device, queue) =
            pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let (device, queue) = (Arc::new(device), Arc::new(queue));
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let mut visual = TerrainVisualImpl::new();
        visual.create_terrain_pipeline(&device).unwrap();
        // The sea pass shares group 2 with the terrain and must still compile.
        visual.create_water_pipeline(&device).unwrap();
        visual.create_shroud_overlay_pipelines(&device).unwrap();
        visual.create_river_pipeline(&device).unwrap();
        assert!(visual.water_gpu.river_gpu.sea_pipeline.is_some());
        visual.gpu.device = Some(Arc::clone(&device));
        visual.gpu.queue = Some(Arc::clone(&queue));
        let mut field = EnvironmentField::new(Vec2::new(-32., 16.), 320., 160.);
        field.set_materials(|_| Material::Turf);
        field.blast(Vec2::new(100., 80.), 30., 1.);

        visual.sync_ground_memory(None);
        assert!(visual.overlays.ground_memory_gpu.bind_group.is_none());
        assert!(visual.ground_memory_binding().is_some(), "the zero texel keeps group 2 valid");

        visual.hold_still(false);
        visual.sync_ground_memory(Some(&field));
        assert_eq!(
            visual.overlays.ground_memory_gpu.key,
            Some((20, 10, [(-32f32).to_bits(), 16f32.to_bits()], [0, 0]))
        );
        // The first crater allocates the relief and rebinds group 2 with it.
        field.crater(Vec2::new(100., 80.), 24., 1.);
        visual.sync_ground_memory(Some(&field));
        let (cols, rows) = field.relief().dimensions();
        assert_eq!(visual.overlays.ground_memory_gpu.key.unwrap().3, [cols as u32, rows as u32]);
        assert_eq!(visual.overlays.ground_memory_gpu.relief_revision, field.relief().revision());
        check_surface(&visual, &field, false);
        let mut stain = generals_sim::environment::landscape::Cell::default();
        stain.fallout = 1.;
        field.remember_ground(Vec2::new(104., 88.), &stain);
        field.crater(Vec2::new(120., 80.), 18., 1.);
        visual.sync_ground_memory(Some(&field));
        check_surface(&visual, &field, true);
        field.heat_on(generals_sim::environment::Receiver::Layer(1), Vec2::new(100., 80.), 30., 1.);
        visual.sync_ground_memory(Some(&field));
        assert!(visual.overlays.ground_memory_gpu.deck_rows.is_some());
        field.reconcile_floors(|_| None);
        visual.sync_ground_memory(Some(&field));
        assert!(visual.overlays.ground_memory_gpu.deck_rows.is_none());
        field.advance(600.);
        visual.sync_ground_memory(Some(&field));
        check_surface(&visual, &field, false);
        let live = visual.ground_memory_binding().unwrap() as *const BindGroup;
        assert_ne!(Some(live), visual.overlays.ground_memory_gpu.neutral.as_ref().map(|b| b as *const _));
        visual.sync_ground_memory(None);
        assert!(visual.overlays.ground_memory_gpu.bind_group.is_none());
        queue.submit([]);
        assert!(pollster::block_on(scope.pop()).is_none());
    }

    #[test]
    fn params_match_the_wgsl_struct_and_light_points_at_the_sun() {
        assert_eq!(std::mem::size_of::<GroundMemoryParams>(), 48);
        assert_eq!(GroundMemoryParams::default(), bytemuck::Zeroable::zeroed());
        let l = toward_sun(Vec3::new(1., -1., 0.));
        assert!((l[0] + std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6 && l[1] > 0.7);
        assert_eq!(toward_sun(Vec3::ZERO), [0., 1., 0., 0.]);
    }

    /// Draw one white terrain triangle through the shipped pipeline and read
    /// back its centre pixel. `mode` is the packed surface-detail word.
    // Run the actual terrain vertex displacement and contamination reads against
    // the live bindings. A CPU-side revision check alone misses stale GPU bytes.
    fn check_surface(visual: &TerrainVisualImpl, field: &EnvironmentField, tainted: bool) {
        let device = visual.gpu.device.as_ref().unwrap();
        let queue = visual.gpu.queue.as_ref().unwrap();
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Ground agreement probe"),
            source: wgpu::ShaderSource::Wgsl(concat!(
                include_str!("../../shaders/ground_memory.wgsl"),
                include_str!("../../shaders/ground_relief.wgsl"),
                r#"
                @group(0) @binding(0) var<storage, read_write> samples: array<vec4f>;
                @compute @workgroup_size(1)
                fn probe(@builtin(global_invocation_id) id: vec3u) {
                    let p = samples[id.x].xy;
                    samples[id.x] = vec4f(ground_vertex(vec3f(p.x, 0., p.y)).y,
                        ground_memory_params.light.w, ground_taint_at(p));
                }
                "#
            ).into()),
        });
        let output = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0, visibility: wgpu::ShaderStages::COMPUTE,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: false },
                    has_dynamic_offset: false, min_binding_size: None,
                },
                count: None,
            }],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None, immediate_size: 0,
            bind_group_layouts: &[Some(&output), None, visual.overlays.ground_memory_gpu.layout.as_deref()],
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: None, layout: Some(&layout), module: &shader, entry_point: Some("probe"),
            compilation_options: Default::default(), cache: None,
        });
        let points = [[104f32, 88., 0., 0.], [120., 80., 0., 0.], [113.5, 84.5, 0., 0.], [-32., 16., 0., 0.]];
        let samples = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None, contents: bytemuck::cast_slice(&points),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None, layout: &output,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: samples.as_entire_binding() }],
        });
        let read = device.create_buffer(&wgpu::BufferDescriptor {
            label: None, size: samples.size(), mapped_at_creation: false,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.set_bind_group(2, visual.ground_memory_binding().unwrap(), &[]);
            pass.dispatch_workgroups(points.len() as u32, 1, 1);
        }
        encoder.copy_buffer_to_buffer(&samples, 0, &read, 0, read.size());
        queue.submit([encoder.finish()]);
        read.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let bytes = read.slice(..).get_mapped_range().unwrap();
        let results: &[[f32; 4]] = bytemuck::cast_slice(&bytes);
        for ([x, z, ..], &[gpu, flag, ..]) in points.into_iter().zip(results) {
            let cpu = field.relief().sink_at(Vec2::new(x, z));
            assert!((cpu - gpu).abs() < 0.0002, "({x},{z}) CPU {cpu} GPU {gpu}");
            assert_eq!(flag, f32::from(tainted));
        }
        assert_eq!(results[0][2] > 0., tainted);
    }

    fn centre_pixel(visual: &TerrainVisualImpl, device: &wgpu::Device, queue: &wgpu::Queue, mode: f32) -> [u8; 4] {
        let extent = wgpu::Extent3d { width: 4, height: 4, depth_or_array_layers: 1 };
        let texture = |format, usage| device.create_texture(&wgpu::TextureDescriptor {
            label: None, size: extent, mip_level_count: 1, sample_count: 1,
            dimension: wgpu::TextureDimension::D2, format, usage, view_formats: &[],
        });
        let target = texture(wgpu::TextureFormat::Bgra8Unorm,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC);
        let depth = texture(TERRAIN_PIPELINES_DEPTH_FORMAT, wgpu::TextureUsages::RENDER_ATTACHMENT);
        let materials = white_quilt(visual, device, queue);
        let (fog_color, fog_range) = visual.terrain_fog_uniforms();
        let data = TerrainUniforms {
            pulses: Default::default(), wakes: Default::default(), coastal_rocks: Default::default(), wash: Default::default(), sink_rings: Default::default(),
            water_bursts: Default::default(),
            foliage_wind: Default::default(),
            sun_meadow: visual.sun_meadow(),
            view_proj: Mat4::IDENTITY.to_cols_array_2d(), view_matrix: Mat4::IDENTITY.to_cols_array_2d(),
            projection_matrix: Mat4::IDENTITY.to_cols_array_2d(), camera_position: [0., 0., 10., mode], time: 0.,
            grid_center_step: [0.; 3], grid_footprint: [0.; 4], grid_tiles: [0; 16], grid_row: [0.; 4],
            fog_color, fog_range,
        };
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None, contents: bytemuck::bytes_of(&data), usage: wgpu::BufferUsages::UNIFORM,
        });
        let camera = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None, layout: visual.gpu.terrain_camera_bind_group_layout.as_ref().unwrap(),
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() }],
        });
        let vertices = [Vec3::new(-1., -1., 0.5), Vec3::new(3., -1., 0.5), Vec3::new(-1., 3., 0.5)]
            .map(|p| TerrainVertex::from_components(p, Vec3::Y, (0., 0.), [0; 4], [1., 0., 0., 0.], [1.; 4]));
        let vertex = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None, contents: bytemuck::cast_slice(&vertices), usage: wgpu::BufferUsages::VERTEX,
        });
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: None, size: 256 * 4, usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let (target_view, depth_view) = (target.create_view(&Default::default()), depth.create_view(&Default::default()));
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target_view, resolve_target: None, depth_slice: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &depth_view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: None, occlusion_query_set: None, multiview_mask: None,
            });
            pass.set_pipeline(&visual.gpu.terrain_pipeline.as_ref().unwrap().wake);
            pass.set_bind_group(0, &camera, &[]);
            pass.set_bind_group(1, &materials, &[]);
            pass.set_bind_group(2, visual.ground_memory_binding().unwrap(), &[]);
            pass.set_vertex_buffer(0, vertex.slice(..));
            pass.draw(0..3, 0..1);
        }
        encoder.copy_texture_to_buffer(target.as_image_copy(), wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(256), rows_per_image: Some(4) },
        }, extent);
        queue.submit([encoder.finish()]);
        readback.slice(..).map_async(wgpu::MapMode::Read, |r| r.unwrap());
        device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let mapped = readback.slice(..).get_mapped_range().unwrap();
        let pixel = mapped[256 * 2 + 8..256 * 2 + 12].try_into().unwrap();
        drop(mapped);
        readback.unmap();
        pixel
    }

    #[test]
    #[ignore = "requires a serialized native GPU"]
    fn clean_ground_skips_distant_stains_but_keeps_clamped_stains_and_doses() {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
        let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let (device, queue) = (Arc::new(device), Arc::new(queue));
        let mut visual = TerrainVisualImpl::new();
        visual.create_terrain_pipeline(&device).unwrap();
        visual.gpu.device = Some(Arc::clone(&device));
        visual.gpu.queue = Some(Arc::clone(&queue));
        visual.hold_still(false);

        // The witness at (0.25, 0.5) clamps to the first corner even at
        // maximum drift. A remote deposit enables the live shader branch.
        let mut field = EnvironmentField::new(Vec2::splat(32.), 64., 64.);
        field.set_materials(|_| Material::Turf);
        visual.sync_ground_memory(Some(&field));
        let clean = centre_pixel(&visual, &device, &queue, 4.);
        let mut stain = generals_sim::environment::landscape::Cell::default();
        stain.fallout = 1.;
        field.remember_ground(Vec2::splat(88.), &stain);
        visual.sync_ground_memory(Some(&field));
        let state = &visual.overlays.ground_memory_gpu;
        assert_eq!(state.last_params.unwrap().light[3], 1.);
        assert_eq!(centre_pixel(&visual, &device, &queue, 4.), clean);

        // Isolate each packed channel without waiting for the simulation
        // to decay its dose. A constant field is the exact clamp reference.
        let draw = |words: [u32; 16]| {
            let offset = std::mem::size_of_val(&words) as u64;
            queue.write_buffer(state.cells.as_ref().unwrap(), offset, bytemuck::cast_slice(&words));
            centre_pixel(&visual, &device, &queue, 4.)
        };
        for word in [0xff, 0xff00, 0xff0000, 0xff000000] {
            let reference = draw([word; 16]);
            assert_ne!(reference, clean, "inactive channel {word:#x}");
            let mut corner = [0; 16];
            corner[0] = word;
            assert_eq!(draw(corner), reference, "clamped channel {word:#x}");
        }
        assert_eq!(draw([0; 16]), clean);
    }

    #[test]
    #[ignore = "requires a serialized native GPU"]
    fn scorched_memory_darkens_pixels_until_the_field_is_detached() {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default())).unwrap();
        let (device, queue) = pollster::block_on(adapter.request_device(&Default::default())).unwrap();
        let (device, queue) = (Arc::new(device), Arc::new(queue));
        let mut visual = TerrainVisualImpl::new();
        visual.create_terrain_pipeline(&device).unwrap();
        visual.gpu.device = Some(Arc::clone(&device));
        visual.gpu.queue = Some(Arc::clone(&queue));
        let enhanced = centre_pixel(&visual, &device, &queue, 4.);

        let mut field = EnvironmentField::new(Vec2::splat(-64.), 128., 128.);
        field.set_materials(|_| Material::Snow);
        visual.hold_still(false);
        field.wet(Vec2::ZERO, 60., 0.8);
        visual.sync_ground_memory(Some(&field));
        let slush = centre_pixel(&visual, &device, &queue, 4.);
        // BGRA. Compare changes from the warm dry surface, not absolute channels.
        assert!(slush[0] < enhanced[0] && slush[2] < enhanced[2]);
        assert!(enhanced[2] - slush[2] > enhanced[0] - slush[0], "{slush:?} vs {enhanced:?}");

        field.blast(Vec2::ZERO, 60., 1.5);
        visual.sync_ground_memory(Some(&field));
        let scorched = centre_pixel(&visual, &device, &queue, 4.);
        visual.sync_ground_memory(None);
        assert_eq!(centre_pixel(&visual, &device, &queue, 4.), enhanced);
        let luma = |p: [u8; 4]| p[0] as u32 + p[1] as u32 + p[2] as u32;
        assert!(luma(enhanced) > 0, "the witness draws terrain");
        assert!(luma(scorched) * 2 < luma(enhanced), "{scorched:?} vs {enhanced:?}");
    }
}
