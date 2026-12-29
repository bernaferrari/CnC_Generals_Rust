// The whole map's ground in two resources: a stack with every material, and
// one word per grid corner that says what lies there. `quilt.wgsl` finds the
// borders. Every chunk shares one binding, however many materials it shows.

/// Side of one material in the stack. The largest retail class is 512.
const QUILT_TEXELS: u32 = 512;
const QUILT_MATERIALS: usize = 64;

/// An ordered list of the inputs to the texture array. A missing layer uses
/// its index's default color. Map-local IDs and asset paths can both recur
/// with different pixels after a mount change.
#[derive(PartialEq)]
struct GroundMaterialSources {
    texels: u32,
    pictures: Vec<Option<Arc<image::DynamicImage>>>,
}

#[test]
fn ground_material_sources_compare_ordered_content_and_quality() {
    let sources = |texels, colors: &[Option<u8>]| GroundMaterialSources {
        texels,
        pictures: colors
            .iter()
            .map(|color| {
                color.map(|c| {
                    Arc::new(image::DynamicImage::ImageRgba8(
                        image::RgbaImage::from_pixel(2, 2, image::Rgba([c, 1, 2, 255])),
                    ))
                })
            })
            .collect(),
    };
    let layers = [Some(1), None, Some(2)];
    let original = sources(256, &layers);
    assert!(original == sources(256, &layers));
    assert!(original != sources(512, &layers));
    assert!(original != sources(256, &[Some(2), None, Some(1)]));
    assert!(original != sources(256, &[Some(1), Some(1), Some(2)]));
    assert!(original != sources(256, &[Some(1), None, Some(3)]));
}

/// Complete immutable inputs to the corner shader table. Keeping the weaving
/// code restricted to these fields makes new dependencies part of equality.
/// Heights and camera state affect the mesh, never the material pattern.
#[derive(PartialEq)]
struct GroundLayout {
    width: u32,
    height: u32,
    border_size: i32,
    scale: f32,
    tiles: Vec<i16>,
    blends: Vec<i16>,
    extra_blends: Vec<i16>,
    blended_tiles: Vec<crate::terrain::textures::BlendTileInfo>,
    classes: Vec<TerrainSourceTileClass>,
    surfaces: Vec<crate::terrain::scorch_mesh::ImpactSurface>,
}

impl GroundLayout {
    fn capture(
        map: &HeightMap,
        classes: &[TerrainSourceTileClass],
        surfaces: &[crate::terrain::scorch_mesh::ImpactSurface],
    ) -> Self {
        Self {
            width: map.width,
            height: map.height,
            border_size: map.border_size,
            scale: map.scale,
            tiles: map.tile_ndxes.clone(),
            blends: map.blend_tile_ndxes.clone(),
            extra_blends: map.extra_blend_tile_ndxes.clone(),
            blended_tiles: map.blended_tiles.clone(),
            classes: classes.to_vec(),
            surfaces: surfaces.to_vec(),
        }
    }

    fn upload(&self, device: &wgpu::Device) -> wgpu::Buffer {
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Ground quilt corners"),
            contents: cast_slice(&weave_quilt(self)),
            usage: wgpu::BufferUsages::STORAGE,
        })
    }
}

#[test]
fn ground_layout_tracks_both_blends_but_ignores_heights_and_scroll() {
    use crate::terrain::scorch_mesh::ImpactSurface;
    use crate::terrain::textures::BlendTileInfo;

    let mut map = HeightMap::new(3, 3, 1., 10.);
    map.blended_tiles = vec![BlendTileInfo::default(), BlendTileInfo::default()];
    map.blend_tile_ndxes = vec![0; 9];
    map.extra_blend_tile_ndxes = vec![0; 9];
    let capture = |map: &HeightMap| GroundLayout::capture(map, &[], &[ImpactSurface::Sand]);
    let original = capture(&map);
    map.heights.fill(1.);
    map.draw_origin_x = 1;
    assert!(original == capture(&map));
    assert!(original != GroundLayout::capture(&map, &[], &[ImpactSurface::Concrete]));
    map.extra_blend_tile_ndxes[0] = 1;
    assert!(original != capture(&map));
    map.extra_blend_tile_ndxes[0] = 0;
    map.blend_tile_ndxes[1] = 1;
    assert!(original != capture(&map));
    let blended = capture(&map);
    map.blended_tiles[1].horiz = 1;
    assert!(blended != capture(&map));
    map.blended_tiles[1].horiz = 0;
    map.border_size += 1;
    assert!(blended != capture(&map));
    map.border_size -= 1;
    map.scale *= 2.;
    assert!(blended != capture(&map));
}

#[derive(Default)]
struct GroundReuse {
    materials: bool,
    corners: bool,
}

struct GroundResources {
    layout: GroundLayout,
    corners: wgpu::Buffer,
    device: Arc<wgpu::Device>,
    sources: GroundMaterialSources,
    view: wgpu::TextureView,
}

impl TerrainVisualImpl {
    /// Offer the outgoing visual's immutable resources to the incoming world.
    /// The next draw validates both independently. Geometry, samplers and
    /// bind groups stay local to each visual.
    pub fn inherit_ground_resources(&mut self, previous: &mut Self) {
        if self.ground.ground_resources.is_none() {
            self.ground.ground_resources = previous.ground.ground_resources.take();
        }
    }
}

impl GroundMaterialSources {
    fn prepare(
        self,
        device: &Arc<wgpu::Device>,
        queue: &wgpu::Queue,
        layout: GroundLayout,
        previous: Option<GroundResources>,
    ) -> (GroundResources, GroundReuse) {
        // Compare only when the quilt goes stale. Retain the current visual's
        // decoded images even on a hit so we can release the outgoing map.
        // Device IDs can repeat across wgpu instances. Compare the owner's Arc.
        let (view, corners) = match previous.filter(|old| Arc::ptr_eq(&old.device, device)) {
            Some(old) => (
                (old.sources == self).then_some(old.view),
                (old.layout == layout).then_some(old.corners),
            ),
            None => (None, None),
        };
        let reused = GroundReuse {
            materials: view.is_some(),
            corners: corners.is_some(),
        };
        let corners = corners.unwrap_or_else(|| layout.upload(device));
        let view = view.unwrap_or_else(|| {
            let materials = self
                .pictures
                .par_iter()
                .enumerate()
                .map(|(i, picture)| {
                    let Some(image) = picture else {
                        let color = DEFAULT_TERRAIN_COLORS[i % DEFAULT_TERRAIN_COLORS.len()];
                        return quilt_material(
                            &image::RgbaImage::from_pixel(1, 1, image::Rgba(color)),
                            self.texels,
                        );
                    };
                    match image.as_rgba8() {
                        Some(rgba) => quilt_material(rgba, self.texels),
                        None => quilt_material(&image.to_rgba8(), self.texels),
                    }
                })
                .collect();
            GroundQuilt::upload_materials(device, queue, materials, self.texels)
        });
        (
            GroundResources {
                layout,
                corners,
                device: Arc::clone(device),
                sources: self,
                view,
            },
            reused,
        )
    }
}

struct GroundQuilt {
    layout: BindGroupLayout,
    bind_group: Option<BindGroup>,
}

fn quilt_weights(t: f32) -> [f32; 4] {
    [
        -0.5 * t + t * t - 0.5 * t * t * t,
        1. - 2.5 * t * t + 1.5 * t * t * t,
        0.5 * t + 2. * t * t - 1.5 * t * t * t,
        -0.5 * t * t + 0.5 * t * t * t,
    ]
}

/// Each row and column reuses the same four wrapped source offsets and weights.
fn quilt_taps(extent: u32, side: usize, stride: usize) -> Vec<[(usize, f32); 4]> {
    let extent = extent.max(1) as i32;
    (0..side)
        .map(|i| {
            let u = (i as f32 + 0.5) * extent as f32 / side as f32 - 0.5;
            let base = u.floor();
            let weights = quilt_weights(u - base);
            std::array::from_fn(|k| {
                let index = (base as i32 + k as i32 - 1).rem_euclid(extent) as usize;
                (index * stride, weights[k])
            })
        })
        .collect()
}

/// Resample a tiling picture and put the height of its grains in alpha.
fn quilt_material(source: &image::RgbaImage, texels: u32) -> Vec<u8> {
    let n = texels as usize;
    let pixels = source.as_raw().as_chunks::<4>().0;
    let rgb = if source.dimensions() == (texels, texels) {
        // At a texel center the cubic weights are exactly [0, 1, 0, 0].
        pixels[..n * n]
            .iter()
            .map(|&[r, g, b, _]| [r, g, b].map(f32::from))
            .collect()
    } else {
        let columns = quilt_taps(source.width(), n, 1);
        let rows = quilt_taps(source.height(), n, source.width() as usize);
        let mut rgb = vec![[0f32; 3]; n * n];
        rgb.par_chunks_mut(n).enumerate().for_each(|(y, row)| {
            for (out, taps) in row.iter_mut().zip(&columns) {
                // Keep the 4x4 accumulation order. A rounded intermediate
                // between two one-dimensional passes can change relief bytes.
                for &(dy, wy) in &rows[y] {
                    for &(dx, wx) in taps {
                        let p = pixels[dy + dx];
                        for (c, value) in out.iter_mut().enumerate() {
                            *value += f32::from(p[c]) * wx * wy;
                        }
                    }
                }
            }
        });
        rgb
    };
    encode_quilt_material(&rgb, texels)
}

/// Bright grains stand up relative to the surrounding ground.
fn encode_quilt_material(rgb: &[[f32; 3]], texels: u32) -> Vec<u8> {
    let n = texels as usize;
    let light: Vec<f32> = rgb.iter().map(|c| 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]).collect();
    // A wrapped box blur along each axis is the local ground level.
    let reach = (20 * texels / QUILT_TEXELS) as i32;
    let blur = |src: &[f32], stride_x: bool| -> Vec<f32> {
        let at = |line: usize, k: i32| {
            let k = k.rem_euclid(n as i32) as usize;
            if stride_x { src[line * n + k] } else { src[k * n + line] }
        };
        let mut out = vec![0.; n * n];
        for line in 0..n {
            let mut sum: f32 = (-reach..=reach).map(|k| at(line, k)).sum();
            for k in 0..n as i32 {
                let mean = sum / (2 * reach + 1) as f32;
                if stride_x { out[line * n + k as usize] = mean } else { out[k as usize * n + line] = mean }
                sum += at(line, k + reach + 1) - at(line, k - reach);
            }
        }
        out
    };
    let level = blur(&blur(&light, true), false);
    let spread = (light.iter().zip(&level).map(|(a, b)| (a - b) * (a - b)).sum::<f32>() / light.len() as f32).sqrt().max(1.5);
    let mut out = Vec::with_capacity(n * n * 4);
    for ((c, l), mean) in rgb.iter().zip(&light).zip(&level) {
        out.extend(c.map(|v| v.round().clamp(0., 255.) as u8));
        out.push((127.5 + 51. * (l - mean) / spread).round().clamp(0., 255.) as u8);
    }
    out
}

#[test]
fn quilt_resampling_preserves_wrapped_rgb_and_relief_bytes() {
    // Direct scalar reference, including the edge taps, for both sampling paths.
    const SIDE: u32 = 64;
    for (w, h) in [(64, 64), (13, 19), (128, 128), (101, 31), (1, 1)] {
        let source = image::RgbaImage::from_fn(w, h, |x, y| {
            image::Rgba([(x * 71 + y) as u8, (y * 29) as u8, (x ^ y) as u8, x as u8])
        });
        let mut rgb = Vec::new();
        for y in 0..SIDE {
            let v = (y as f32 + 0.5) * h as f32 / SIDE as f32 - 0.5;
            for x in 0..SIDE {
                let u = (x as f32 + 0.5) * w as f32 / SIDE as f32 - 0.5;
                let mut color = [0.; 3];
                for (j, wy) in quilt_weights(v - v.floor()).into_iter().enumerate() {
                    for (i, wx) in quilt_weights(u - u.floor()).into_iter().enumerate() {
                        let pixel = source.get_pixel(
                            (u.floor() as i32 + i as i32 - 1).rem_euclid(w as i32) as u32,
                            (v.floor() as i32 + j as i32 - 1).rem_euclid(h as i32) as u32,
                        );
                        for c in 0..3 {
                            color[c] += f32::from(pixel[c]) * wx * wy;
                        }
                    }
                }
                rgb.push(color);
            }
        }
        assert!(
            quilt_material(&source, SIDE) == encode_quilt_material(&rgb, SIDE),
            "{w}x{h}"
        );
    }
}

// Each of the four adjacent cells contributes a base and up to two blends.
const QUILT_CELL_LAYERS: usize = 3;
type QuiltCornerLayers = [(u8, f32); 4 * QUILT_CELL_LAYERS];

fn quilt_corner_mix<'a>(
    map: &GroundLayout,
    x: i32,
    y: i32,
    mix: &'a mut QuiltCornerLayers,
) -> &'a [(u8, f32)] {
    let mut count = 0;
    let class = |tile: i32| {
        texture_class_index_from_ndx((tile >> 2).max(0) as u32, &map.classes)
            .unwrap_or(0)
            .min(QUILT_MATERIALS - 1) as u8
    };
    for (dx, dy) in [(-1, -1), (0, -1), (-1, 0), (0, 0)] {
        let (cx, cy) = (x + dx, y + dy);
        if cx < 0 || cy < 0 || cx >= map.width as i32 - 1 || cy >= map.height as i32 - 1 {
            continue;
        }
        let corner = cell_corner((-dx) as f32, (-dy) as f32);
        let mut cell = [(0, 0.); QUILT_CELL_LAYERS];
        let index = cy as usize * map.width as usize + cx as usize;
        // Absent layers on sparse maps use the same zero defaults as HeightMap.
        let tile = |layer: &[i16]| layer.get(index).copied().unwrap_or(0);
        cell[0] = (class(i32::from(tile(&map.tiles))), 0.25f32);
        let mut layers = 1;
        let first = tile(&map.blends);
        let extra = tile(&map.extra_blends);
        for index in [first, extra] {
            if index <= 0 {
                continue;
            }
            let Some(blend) = map.blended_tiles.get(index as usize) else {
                continue;
            };
            let alpha = cpp_blend_corner_alpha(blend).0[corner];
            for (_, w) in &mut cell[..layers] {
                *w *= 1. - alpha;
            }
            cell[layers] = (class(blend.blend_ndx), 0.25 * alpha);
            layers += 1;
        }
        for &(id, w) in &cell[..layers] {
            if w <= 0. {
                continue;
            }
            match mix[..count].iter_mut().find(|(other, _)| *other == id) {
                Some((_, total)) => *total += w,
                None => {
                    mix[count] = (id, w);
                    count += 1;
                }
            }
        }
    }
    let mix = &mut mix[..count];
    mix.sort_unstable_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    mix
}

/// Header, material table and corners, as `quilt.wgsl` reads them.
fn weave_quilt(map: &GroundLayout) -> Vec<u32> {
    use crate::terrain::scorch_mesh::ImpactSurface;
    let (classes, surfaces) = (&map.classes, &map.surfaces);
    let (w, h) = (map.width as usize, map.height as usize);
    let scale = if map.scale.abs() > f32::EPSILON {
        map.scale
    } else {
        generals_sim::terrain::MAP_XY_FACTOR
    };
    let mut out = Vec::with_capacity(4 + 2 * QUILT_MATERIALS + w * h);
    out.extend([
        w as u32,
        h as u32,
        (map.border_size as f32).to_bits(),
        (1. / scale).to_bits(),
    ]);
    let surface = |class: &TerrainSourceTileClass| {
        surfaces
            .get(class.first_tile.max(0) as usize)
            .copied()
            .unwrap_or_default()
    };
    for id in 0..QUILT_MATERIALS {
        let Some(class) = classes.get(id) else {
            out.extend([0, 0]);
            continue;
        };
        out.push(u32::from_le_bytes(
            surface_channels(surface(class)).map(|v| (v * 255.) as u8),
        ));
        // A source tile covers two cells.
        out.push((1. / (2. * scale * class.width.max(1) as f32)).to_bits());
    }
    // Reuse one stack buffer across the corners in each parallel job.
    let corners: Vec<_> = (0..w * h)
        .into_par_iter()
        .map_init(QuiltCornerLayers::default, |layers, i| {
            let mix = quilt_corner_mix(map, (i % w) as i32, (i / w) as i32, layers);
            let paved = mix.iter().any(|(id, _)| {
                classes
                    .get(*id as usize)
                    .is_some_and(|class| surface(class) == ImpactSurface::Concrete)
            });
            let (a, wa) = mix.first().copied().unwrap_or((0, 1.));
            let (b, wb) = mix.get(1).copied().unwrap_or((a, 0.));
            let share = (255. * wb / (wa + wb).max(1e-6)).round() as u32;
            (u32::from(a) | u32::from(b) << 8 | share << 16, paved)
        })
        .collect();
    out.par_extend(
        (0..corners.len())
            .into_par_iter()
            .map(|i| quilt_word(&corners, w, h, i)),
    );
    out
}

// The two unused bits in the first material byte identify uniform 3x3
// and 7x7 neighborhoods. Reuse the paving distance traversal at map load.
// Clamping at the map edge only duplicates corners already checked here.
fn quilt_word(corners: &[(u32, bool)], w: usize, h: usize, i: usize) -> u32 {
    let (x, y) = (i % w, i / w);
    let word = corners[i].0;
    let mut paving = 4;
    let mut different = 4;
    for cy in y.saturating_sub(3)..=(y + 3).min(h - 1) {
        for cx in x.saturating_sub(3)..=(x + 3).min(w - 1) {
            let (other, paved) = corners[cy * w + cx];
            let distance = x.abs_diff(cx).max(y.abs_diff(cy));
            if paved {
                paving = paving.min(distance);
            }
            if other & 0xff != word & 0xff || other >> 16 != 0 {
                different = different.min(distance);
            }
        }
    }
    let loose = [20, 60, 130, 200, 255][paving];
    word | u32::from(different > 1) << 6 | u32::from(different > 3) << 7 | loose << 24
}

#[test]
fn quilt_skip_flags_cover_the_full_warp_and_preserve_mixed_edges() {
    let mut corners = [(5 | 5 << 8, false); 81];
    assert_eq!(quilt_word(&corners, 9, 9, 0) & 255, 5 | 192);
    corners[10] = (5 | 6 << 8 | 1 << 16, true);
    // Diagonal at distance three can still contribute after warping.
    assert_eq!(quilt_word(&corners, 9, 9, 40) & 255, 5 | 64);
    assert_eq!(quilt_word(&corners, 9, 9, 40) >> 24, 200);
    assert_eq!(quilt_word(&corners, 9, 9, 0) & 255, 5);
    assert_eq!(quilt_word(&corners, 9, 9, 10) & 0xffffff, corners[10].0);
    corners[10] = (6 | 6 << 8, false);
    assert_eq!(quilt_word(&corners, 9, 9, 0) & 255, 5);
    assert_eq!(quilt_word(&corners, 9, 9, 80) & 255, 5 | 192);
}

impl GroundQuilt {
    fn new(device: &wgpu::Device) -> Self {
        let entry = |binding, ty| wgpu::BindGroupLayoutEntry { binding, visibility: wgpu::ShaderStages::FRAGMENT | wgpu::ShaderStages::COMPUTE, ty, count: None };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Ground quilt"),
            entries: &[
                entry(0, wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2Array, multisampled: false,
                }),
                entry(1, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering)),
                entry(2, wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true }, has_dynamic_offset: false, min_binding_size: None,
                }),
            ],
        });
        Self { layout, bind_group: None }
    }

    /// `materials` holds one finished level-zero picture per layer.
    fn upload_materials(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        materials: Vec<Vec<u8>>,
        texels: u32,
    ) -> wgpu::TextureView {
        let levels = texels.ilog2() + 1;
        // One spare layer keeps the view an array on every backend.
        let count = materials.len().max(2) as u32;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Ground materials"),
            size: wgpu::Extent3d { width: texels, height: texels, depth_or_array_layers: count },
            mip_level_count: levels, sample_count: 1, dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST, view_formats: &[],
        });
        let chains: Vec<Vec<Vec<u8>>> = materials.into_par_iter().map(|top| {
            let mut chain = vec![top];
            let mut side = texels as usize;
            while side > 1 {
                let above = chain.last().expect("level zero");
                let half = side / 2;
                let mut level = Vec::with_capacity(half * half * 4);
                for y in 0..half {
                    for x in 0..half {
                        for c in 0..4 {
                            let at = |dx: usize, dy: usize| u32::from(above[((2 * y + dy) * side + 2 * x + dx) * 4 + c]);
                            level.push(((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8);
                        }
                    }
                }
                chain.push(level);
                side = half;
            }
            chain
        }).collect();
        for (layer, chain) in chains.iter().enumerate() {
            for (level, data) in chain.iter().enumerate() {
                let side = texels >> level;
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &texture, mip_level: level as u32,
                        origin: wgpu::Origin3d { x: 0, y: 0, z: layer as u32 }, aspect: wgpu::TextureAspect::All,
                    },
                    data,
                    wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(side * 4), rows_per_image: Some(side) },
                    wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
                );
            }
        }
        texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default()
        })
    }

    fn bind(&mut self, device: &wgpu::Device, sampler: &Sampler, view: &wgpu::TextureView, corners: &wgpu::Buffer) {
        self.bind_group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Ground quilt"), layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: corners.as_entire_binding() },
            ],
        }));
    }
}

/// One plain white material everywhere, for tests which draw bare triangles.
#[cfg(test)]
fn white_quilt(visual: &TerrainVisualImpl, device: &wgpu::Device, queue: &wgpu::Queue) -> BindGroup {
    let mut quilt = GroundQuilt { layout: visual.ground.quilt.as_ref().unwrap().layout.clone(), bind_group: None };
    let texels = vec![255; (QUILT_TEXELS * QUILT_TEXELS * 4) as usize];
    let corners = GroundLayout::capture(&HeightMap::new(3, 3, 0., 1.), &[], &[]).upload(device);
    let view = GroundQuilt::upload_materials(device, queue, vec![texels], QUILT_TEXELS);
    quilt.bind(device, &device.create_sampler(&Default::default()), &view, &corners);
    quilt.bind_group.unwrap()
}
