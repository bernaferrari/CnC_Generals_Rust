// Derive a consistent asymmetry from the root, even for a row of trees
// placed with identical yaw. Calculate once per upload, outside the vertex loop.
fn crown_shape(tree: &TreeEntry) -> Vec2 {
    if !tree.detailed { return Vec2::ZERO; }
    Vec2::from_angle(tree.location.x * 1.317 + tree.location.y * 2.579)
}

/// Only combustion consumes leaf area. A singe preserves the silhouette.
/// Fold in local space so a burning crown follows the same hinge as its wood.
fn posed_branch(
    tree: &TreeEntry,
    info: &TreeTypeInfo,
    mut p: [f32; 3],
    tip: f32,
    shape: Vec2,
    enhanced: bool,
) -> (Vec3, [f32; 2], f32) {
    if tip < 0. {
        let open = if tree.topple_state == W3DToppleState::Upright {
            0.
        } else {
            ((1. - tree.matrix.z_axis.z) * 3.).clamp(0., 1.)
        };
        let xy =
            Vec2::new(tree.cos, tree.sin).rotate(Vec2::new(p[0], p[1]) + info.offset.truncate());
        let z =
            (p[2] * tree.scale + info.offset.z) * (1. + shape.dot(xy.normalize_or_zero()) * 0.29);
        let local = (xy * tree.scale).extend(z) * open;
        return (
            tree.location + local + Vec3::Z * tree.relief_sink,
            [0., 0.],
            tree.foliage.charred,
        );
    }
    let mut charred = tree.foliage.charred;
    let lost = generals_sim::environment::landscape::foliage_loss(charred) * tip;
    if tip > 0. {
        let radial = Vec2::new(p[0], p[1]);
        let mut spread = 1. + tip * (shape.y * 0.09) - lost * 0.57;
        if charred > 0. || tree.foliage.stripped != Vec2::ZERO {
            let face = Vec2::new(tree.cos, tree.sin).rotate(radial.normalize_or_zero());
            let fire = tree.foliage.scorch_from;
            let shade = (fire.length() - face.dot(fire)) * 0.5;
            charred *= 1. - shade.clamp(0., 1.) * (1. - lost / tip);
            let broken = face.dot(tree.foliage.stripped).max(0.) * tip.sqrt();
            spread *= 1. - 0.94 * broken;
            p[2] -= radial.length() * 0.31 * broken;
        }
        let sweep = radial + radial.perp() * (shape.x * 0.39 * tip);
        p[0] = sweep.x * spread;
        p[1] = sweep.y * spread;
        p[2] += radial.dot(shape) * 0.15 * tip;
    }
    let (position, fall) = tree_vertex_pose(tree, info, p, enhanced);
    // Wood stays in [0,1]. Further coverage loss affects only fine foliage.
    // All vertices on a tree share the sign, so interpolation preserves
    // ignition without another vertex attribute or an extra draw.
    let damage = charred + lost * 0.64;
    (position, fall, if tree.foliage.burning { -damage } else { damage })
}

fn tree_vertex_pose(
    tree: &TreeEntry,
    tree_type: &TreeTypeInfo,
    position: [f32; 3],
    enhanced: bool,
) -> (Vec3, [f32; 2]) {
    let x = position[0] + tree_type.offset.x;
    let y = position[1] + tree_type.offset.y;
    let mut location = Vec3::new(
        x * tree.scale * tree.cos - y * tree.scale * tree.sin,
        y * tree.scale * tree.cos + x * tree.scale * tree.sin,
        position[2] * tree.scale + tree_type.offset.z,
    );
    let along = if enhanced {
        let height = ((tree_type.bounds.center.z + tree_type.bounds.radius)
            * tree.scale).max(0.01);
        (location.z / height).clamp(0., 1.)
    } else { 0. };
    let mut fall = [0., along];
    if tree.bend != Vec2::ZERO {
        // A curve that starts at the foot. The tip dips as it travels out,
        // so the wood bends without growing longer.
        let height = location.z.max(0.);
        let shift = tree.bend * (along * (0.35 + 0.65 * along) * height);
        location += shift.extend(-shift.length_squared() / (2. * height).max(0.1));
    }
    if tree.topple_state != W3DToppleState::Upright {
        let across = -location.dot(tree.topple_direction);
        location = tree.matrix.transform_point3(location);
        if enhanced {
            // The original conifer mesh has horizontal fans. Rigidly rotating
            // them with the stem leaves a stack of vertical, edge-on slices.
            // Sweep each bough along the log as its weight comes to rest,
            // retaining its authored span across the trunk and its atlas UVs.
            let t = (1. - tree.matrix.z_axis.z.max(0.) / 0.68).clamp(0., 1.);
            let contact = t * t * (3. - 2. * t);
            if contact > 0. {
                let axis = tree.topple_direction;
                let relative = location - tree.location;
                let side = axis.x * relative.y - axis.y * relative.x;
                let radius = tree.bounds.radius.max(0.1);
                let radial = (side * side + across * across).sqrt();
                let branch = ((radial / radius - 0.04) * 7.).clamp(0., 1.);
                let tip = along * along;
                // Smaller apical branches bend more. The whole fan keeps a
                // shallow pitch, with a different roll at each growth tier.
                let roll = (along * 19. + tree.cos * 4.).sin();
                // Settle the fan almost parallel to the ground. A steep
                // pitch disappears edge-on when the tree falls away from
                // the camera, even when the trunk is fully horizontal.
                let pitch = across * (0.08 * roll - 0.06) + side * (0.12 * roll);
                let flex = branch * contact;
                let rake = across * (0.95 + tip * 0.14) + side * roll * 0.24;
                location -= axis * (rake * flex);
                // The stem may be a single long triangle. Its joints must
                // follow that straight segment. Only the outer boughs arch.
                let support = radius * along * (0.28 + 0.72 * branch * (1. - along));
                let bed = if tree_type.data.do_topple {
                    support * 0.47 + 0.28 * branch
                } else {
                    0.12 * support
                };
                let folded = relative.z + branch * (pitch - relative.z);
                let height = (bed + folded).max(0.08 * branch);
                location.z += (height - relative.z) * contact;
            }
            // The widened foot meets the ground before the crown does.
            // Apply crater relief afterwards so sinking remains coherent.
            location.z = location.z.max(tree.location.z);
            fall = [contact, along];
        }
    } else {
        if tree.push_aside > 0.0 {
            // A gust bends the flexible top most. The root stays fixed.
            let bend = if enhanced && tree.push_aside_source == u32::MAX {
                let front = (tree.push_aside * 2. - along * 0.78).clamp(0., 1.);
                (0.15 + 0.85 * along) * front * tree.push_aside * 1.25
            } else { tree.push_aside };
            location.x += position[2]
                * bend
                * tree.push_aside_cos
                * tree_type.data.max_outward_movement;
            location.y += position[2]
                * bend
                * tree.push_aside_sin
                * tree_type.data.max_outward_movement;
        }
        if enhanced {
            for plane in tree.crown_limits {
                if plane.z == 0. || location.z > plane.w + 1. { continue; }
                let normal = Vec3::new(plane.x, plane.y, 0.);
                let margin = (plane.z * 0.25).min(1.);
                let overlap = location.dot(normal) - (plane.z - margin);
                location -= normal * overlap.max(0.);
            }
        }
        location += tree.location;
    }
    location.z += tree.relief_sink;
    (location, fall)
}

fn pre_rotate_topple_matrix(tree: &mut TreeEntry, angle: f32, enhanced: bool) {
    if enhanced {
        // A fixed horizontal hinge prevents diagonal impacts twisting the trunk.
        let axis = Vec3::Z.cross(tree.topple_direction).try_normalize().unwrap_or(Vec3::Y);
        tree.matrix = Mat4::from_axis_angle(axis, angle) * tree.matrix;
    } else {
        tree.matrix = Mat4::from_rotation_x(-angle * tree.topple_direction.y) * tree.matrix;
        tree.matrix = Mat4::from_rotation_y(angle * tree.topple_direction.x) * tree.matrix;
    }
    // WWMath In_Place_Pre_Rotate_X/Y rotates only the three basis columns.
    // Full matrix multiplication also orbits the root around the map origin.
    set_matrix_translation(tree);
}

fn set_matrix_translation(tree: &mut TreeEntry) {
    tree.matrix.w_axis = tree.location.extend(1.0);
}

pub trait TreeRandom {
    fn int_range(&mut self, min: i32, max: i32) -> i32;
    fn real_range(&mut self, min: f32, max: f32) -> f32;
}

/// TGA header fields consumed by C++ `WorldHeightMap::countTiles`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TreeTgaHeader {
    pub color_map_type: u8,
    pub image_type: u8,
    pub pixel_depth: u8,
    pub image_width: i32,
    pub image_height: i32,
}

impl TreeTgaHeader {
    /// Uncompressed truecolor TGA (type 2) 32bpp.
    #[must_use]
    pub fn truecolor(image_width: i32, image_height: i32) -> Self {
        Self {
            color_map_type: 0,
            image_type: 0x2,
            pixel_depth: 32,
            image_width,
            image_height,
        }
    }
}

/// Named TGA stand-in for `W3DTreeBuffer::updateTexture` file open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeTileImageSpec {
    pub texture_name: String,
    pub header: TreeTgaHeader,
}

fn load_tree_texture_source(
    name: &str,
    read_virtual_file: &mut impl FnMut(&str) -> Option<Vec<u8>>,
) -> Option<(TreeTgaHeader, Vec<Vec<u8>>)> {
    // CPP W3DTreeBuffer.cpp:438–442. Only failure to open the terrain
    // path tries Art/Textures. An opened but invalid file owns this lookup.
    let mut bytes = read_virtual_file(&format!("Art/Terrain/{name}"))
        .or_else(|| read_virtual_file(&format!("Art/Textures/{name}")))?;
    let bytes_header = bytes.get_mut(..18)?;
    let header = TreeTgaHeader {
        color_map_type: bytes_header[1],
        image_type: bytes_header[2],
        pixel_depth: bytes_header[16],
        image_width: i16::from_le_bytes([bytes_header[12], bytes_header[13]]) as i32,
        image_height: i16::from_le_bytes([bytes_header[14], bytes_header[15]]) as i32,
    };
    let width = square_width_from_tile_count(count_tree_tiles(header).0);
    if width == 0 {
        return None;
    }

    // CPP WorldHeightMap::readTiles reads file-order rows. The atlas pack
    // reverses tile rows and the blit reverses each tile's rows. Bypass the
    // image decoder's orientation normalization so those flips happen once.
    bytes_header[17] = (bytes_header[17] & !0x30) | 0x20;
    let image = image::load_from_memory_with_format(&bytes, image::ImageFormat::Tga)
        .ok()?
        .into_rgba8();
    Some((header, split_image_into_tree_tiles(&image, width as usize)))
}

fn split_image_into_tree_tiles(image: &image::RgbaImage, rows: usize) -> Vec<Vec<u8>> {
    let mut tiles = vec![vec![0u8; TREE_TILE_DATA_LEN]; rows.saturating_mul(rows)];
    let extent = TILE_PIXEL_EXTENT as usize;
    for tile_row in 0..rows {
        for tile_col in 0..rows {
            let ndx = tile_row * rows + tile_col;
            let tile = &mut tiles[ndx];
            for y in 0..extent {
                for x in 0..extent {
                    let src_x = tile_col * extent + x;
                    let src_y = tile_row * extent + y;
                    let dst = (y * extent + x) * TILE_BYTES_PER_PIXEL;
                    if src_x < image.width() as usize && src_y < image.height() as usize {
                        let rgba = image.get_pixel(src_x as u32, src_y as u32).0;
                        tile[dst] = rgba[2];
                        tile[dst + 1] = rgba[1];
                        tile[dst + 2] = rgba[0];
                        tile[dst + 3] = rgba[3];
                    }
                }
            }
        }
    }
    tiles
}

/// C++ `WorldHeightMap::countTiles` (width/height in pixels, no stream).
#[must_use]
pub fn count_tree_tiles(header: TreeTgaHeader) -> (i32, bool) {
    if header.color_map_type != 0 {
        return (0, false);
    }
    if header.image_type != 0x2 && header.image_type != 0xA {
        return (0, false);
    }
    if header.pixel_depth < 24 || header.pixel_depth > 32 {
        return (0, false);
    }
    let tile_width = header.image_width / TILE_PIXEL_EXTENT;
    let tile_height = header.image_height / TILE_PIXEL_EXTENT;
    if tile_width > 10 || tile_height > 10 {
        return (0, false);
    }
    for size in (1..=10).rev() {
        if tile_width >= size && tile_height >= size {
            return (size * size, false);
        }
    }
    if header.image_height == TILE_PIXEL_EXTENT / 2 && header.image_width == TILE_PIXEL_EXTENT / 2 {
        return (1, true);
    }
    (0, false)
}

/// C++ `updateTexture` width loop: largest square `width` with `width*width <= numTiles`.
#[must_use]
pub fn square_width_from_tile_count(num_tiles: i32) -> i32 {
    for width in (1..=10).rev() {
        if num_tiles >= width * width {
            return width;
        }
    }
    0
}

/// C++ `tmpWidth` / `m_textureWidth` from total unique tiles.
#[must_use]
pub fn tree_atlas_pixel_size(num_tiles: i32) -> (i32, i32, bool) {
    let mut tmp_width = 8;
    while tmp_width * tmp_width < num_tiles {
        tmp_width *= 2;
    }
    let texture_width = tmp_width * TILE_PIXEL_EXTENT;
    if texture_width > MAX_TEX_WIDTH {
        return (64, 64, true);
    }
    (texture_width, texture_width, false)
}

fn pack_tree_atlas(
    tree_types: &mut [TreeTypeInfo],
    tile_locations: &mut [(i32, i32)],
    num_tiles: i32,
) {
    let mut tmp_width = 8;
    while tmp_width * tmp_width < num_tiles {
        tmp_width *= 2;
    }
    let tiles_per_row = tmp_width;
    let grid = MAX_TEX_WIDTH / TILE_PIXEL_EXTENT;
    let mut available = vec![vec![true; grid as usize]; grid as usize];

    for tile_width in (1..=tiles_per_row).rev() {
        for tex_class in 0..tree_types.len() {
            let width = tree_types[tex_class].tile_width;
            if width != tile_width {
                continue;
            }
            let texture_name = tree_types[tex_class].data.texture_name.clone();
            let mut tex_found = false;
            for i in 0..tex_class {
                if tree_types[i]
                    .data
                    .texture_name
                    .eq_ignore_ascii_case(&texture_name)
                {
                    tree_types[tex_class].texture_origin = tree_types[i].texture_origin;
                    tex_found = true;
                    break;
                }
            }
            if tex_found {
                continue;
            }

            let mut found = false;
            let mut found_row = 0i32;
            let mut found_column = 0i32;
            let limit = (tiles_per_row - width) + 1;
            let mut row = 0i32;
            while row < limit && !found {
                let mut column = 0i32;
                while column < limit && !found {
                    if available[row as usize][column as usize] {
                        let mut open = true;
                        let mut i = 0;
                        while i < width && open {
                            let mut j = 0;
                            while j < width && open {
                                if !available[(row + j) as usize][(column + i) as usize] {
                                    open = false;
                                }
                                j += 1;
                            }
                            i += 1;
                        }
                        if open {
                            found = true;
                            found_row = row;
                            found_column = column;
                        }
                        break;
                    }
                    column += 1;
                }
                if found {
                    break;
                }
                row += 1;
            }
            if !found {
                tree_types[tex_class].texture_origin = (0, 0);
                continue;
            }

            let x_origin = found_column * TILE_PIXEL_EXTENT;
            let y_origin = found_row * TILE_PIXEL_EXTENT;
            tree_types[tex_class].texture_origin = (x_origin, y_origin);
            let first_tile = tree_types[tex_class].first_tile;
            for i in 0..width {
                for j in 0..width {
                    available[(found_row + j) as usize][(found_column + i) as usize] = false;
                    let base_ndx = (first_tile + i + j * width) as usize;
                    let x = x_origin + i * TILE_PIXEL_EXTENT;
                    let y = y_origin + ((width - j) - 1) * TILE_PIXEL_EXTENT;
                    if let Some(loc) = tile_locations.get_mut(base_ndx) {
                        *loc = (x, y);
                    }
                }
            }
        }
    }
}

/// C++ `W3DTreeTextureClass::update` row invert blit into A8R8G8B8 atlas.
pub fn blit_tree_tile_into_atlas(
    atlas: &mut [u8],
    atlas_width: i32,
    tile_bgra: &[u8],
    dest_x: i32,
    dest_y: i32,
) {
    if tile_bgra.len() < TREE_TILE_DATA_LEN || atlas_width <= 0 {
        return;
    }
    let atlas_height = (atlas.len() / (atlas_width as usize * TILE_BYTES_PER_PIXEL)) as i32;
    let stride = atlas_width as usize * TILE_BYTES_PER_PIXEL;
    for j in 0..TILE_PIXEL_EXTENT {
        let src_row = TILE_PIXEL_EXTENT - (1 + j);
        let dest_row = dest_y + j;
        if dest_row < 0 || dest_row >= atlas_height {
            continue;
        }
        let src_off = (src_row as usize) * TILE_PIXEL_EXTENT as usize * TILE_BYTES_PER_PIXEL;
        let dest_off =
            (dest_row as usize) * stride + (dest_x.max(0) as usize) * TILE_BYTES_PER_PIXEL;
        for i in 0..TILE_PIXEL_EXTENT {
            let column = dest_x + i;
            if column < 0 || column >= atlas_width {
                continue;
            }
            let s = src_off + (i as usize) * TILE_BYTES_PER_PIXEL;
            let d = dest_off + (i as usize) * TILE_BYTES_PER_PIXEL;
            if s + 4 <= tile_bgra.len() && d + 4 <= atlas.len() {
                atlas[d..d + 4].copy_from_slice(&tile_bgra[s..s + 4]);
            }
        }
    }
}

/// C++ `TileData::doMip` / D3DX_FILTER_BOX 2×2 average with `+2 / 4`.
pub fn do_tree_atlas_mip(hi: &[u8], hi_row: i32) -> Vec<u8> {
    if hi_row < 2 {
        return hi.to_vec();
    }
    let lo_row = hi_row / 2;
    let mut lo = vec![0u8; (lo_row as usize) * (lo_row as usize) * TILE_BYTES_PER_PIXEL];
    for i in (0..hi_row).step_by(2) {
        for j in (0..hi_row).step_by(2) {
            let ndx = ((j * hi_row + i) as usize) * TILE_BYTES_PER_PIXEL;
            let mut lo_ndx = ((j / 2) * lo_row + (i / 2)) as usize;
            lo_ndx *= TILE_BYTES_PER_PIXEL;
            for p in 0..TILE_BYTES_PER_PIXEL {
                let src = ndx + p;
                let pxl = hi[src] as i32
                    + hi[src + TILE_BYTES_PER_PIXEL] as i32
                    + hi[src + TILE_BYTES_PER_PIXEL * hi_row as usize] as i32
                    + hi[src + TILE_BYTES_PER_PIXEL * hi_row as usize + TILE_BYTES_PER_PIXEL]
                        as i32
                    + 2;
                lo[lo_ndx + p] = (pxl / 4) as u8;
            }
        }
    }
    lo
}

/// Full mip chain starting at level 0 (atlas width×height BGRA).
#[must_use]
pub fn generate_box_mip_chain(level0: &[u8], width: i32, height: i32) -> Vec<Vec<u8>> {
    let mut mips = vec![level0.to_vec()];
    let mut w = width.min(height);
    let mut current = level0.to_vec();
    while w > 1 {
        current = do_tree_atlas_mip(&current, w);
        mips.push(current.clone());
        w /= 2;
    }
    mips
}

/// C++ `MAX_GLOBAL_LIGHTS` used by `W3DTreeBuffer::doLighting`.
pub const TREE_MAX_GLOBAL_LIGHTS: usize = 3;

/// One `GlobalData::TerrainLighting` slot for object/tree lighting.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TreeObjectLight {
    pub ambient: [f32; 3],
    pub diffuse: [f32; 3],
    pub light_pos: [f32; 3],
}

impl Default for TreeObjectLight {
    fn default() -> Self {
        Self {
            ambient: [0.0; 3],
            diffuse: [0.0; 3],
            light_pos: [0.0, 0.0, -1.0],
        }
    }
}

fn tree_real_to_int(value: f32) -> i32 {
    if value >= 0.0 {
        (value + 0.5) as i32
    } else {
        (value - 0.5) as i32
    }
}

/// C++ `W3DTreeBuffer::doLighting` (global object lights + optional vertex tint).
pub fn do_lighting(
    normal: [f32; 3],
    object_lighting: &[TreeObjectLight],
    emissive: [f32; 3],
    vert_diffuse: u32,
    scale: f32,
) -> u32 {
    let light0 = object_lighting.first().copied().unwrap_or_default();
    let mut shade_r = light0.ambient[0] + emissive[0];
    let mut shade_g = light0.ambient[1] + emissive[1];
    let mut shade_b = light0.ambient[2] + emissive[2];

    for i in 0..TREE_MAX_GLOBAL_LIGHTS {
        let light = object_lighting.get(i).copied().unwrap_or_default();
        let len = (light.light_pos[0] * light.light_pos[0]
            + light.light_pos[1] * light.light_pos[1]
            + light.light_pos[2] * light.light_pos[2])
            .sqrt();
        if len <= 1.0e-8 {
            continue;
        }
        let inv = 1.0 / len;
        let light_ray = [
            -light.light_pos[0] * inv,
            -light.light_pos[1] * inv,
            -light.light_pos[2] * inv,
        ];
        let mut shade =
            light_ray[0] * normal[0] + light_ray[1] * normal[1] + light_ray[2] * normal[2];
        shade = shade.clamp(0.0, 1.0);
        shade_r += shade * light.diffuse[0];
        shade_g += shade * light.diffuse[1];
        shade_b += shade * light.diffuse[2];
    }

    shade_r = (shade_r * scale).clamp(0.0, 1.0);
    shade_g = (shade_g * scale).clamp(0.0, 1.0);
    shade_b = (shade_b * scale).clamp(0.0, 1.0);

    if vert_diffuse != 0xFFFF_FFFF {
        shade_b *= (vert_diffuse & 0xFF) as f32 / 255.0;
        shade_g *= ((vert_diffuse >> 8) & 0xFF) as f32 / 255.0;
        shade_r *= ((vert_diffuse >> 16) & 0xFF) as f32 / 255.0;
    }

    shade_r *= 255.0;
    shade_g *= 255.0;
    shade_b *= 255.0;
    (tree_real_to_int(shade_b) as u32)
        | ((tree_real_to_int(shade_g) as u32) << 8)
        | ((tree_real_to_int(shade_r) as u32) << 16)
        | (255u32 << 24)
}

/// Crossed card used when `addTreeType` has no WW3D mesh snapshot.
/// Map C++ Z-up tree VB into the shipped wgpu Y-up upload layout.
/// `diffuse` is the exact `doLighting` packed BGRA written into the GPU VB.
pub fn fill_tree_gpu_upload_vertices(cpu: &[TreeVertexXyznduv1]) -> Vec<TreeGpuVertex> {
    cpu.iter()
        .map(|vertex| {
            let r = ((vertex.diffuse >> 16) & 0xFF) as f32 / 255.0;
            let g = ((vertex.diffuse >> 8) & 0xFF) as f32 / 255.0;
            let b = (vertex.diffuse & 0xFF) as f32 / 255.0;
            TreeGpuVertex {
                fall: vertex.fall,
                scorch: vertex.scorch,
                position: [vertex.x, vertex.z, vertex.y],
                color: [r, g, b],
                tex_coords: [vertex.u1, vertex.v1],
                diffuse: vertex.diffuse,
                tree_effects: [vertex.nx, vertex.ny, vertex.nz],
            }
        })
        .collect()
}

struct DeterministicTreeRandom;

impl TreeRandom for DeterministicTreeRandom {
    fn int_range(&mut self, min: i32, _max: i32) -> i32 {
        min
    }

    fn real_range(&mut self, min: f32, max: f32) -> f32 {
        (min + max) * 0.5
    }
}
