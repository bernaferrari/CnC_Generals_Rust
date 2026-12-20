//! Height map constructors and file loaders (.hmp, .tga, .raw).

use super::*;

impl HeightMap {
    /// Create a new heightmap
    pub fn new(width: u32, height: u32, max_height: f32, scale: f32) -> Self {
        let sample_count = (width * height) as usize;
        Self {
            width,
            height,
            heights: vec![0.0; sample_count],
            max_height,
            scale,
            min_height: 0.0,
            height_range: max_height,
            border_size: 0,
            tile_ndxes: vec![0i16; sample_count],
            blend_tile_ndxes: vec![0i16; sample_count],
            extra_blend_tile_ndxes: vec![0i16; sample_count],
            blended_tiles: Vec::new(),
            extra_blended_tiles: Vec::new(),
            cliff_info: vec![TCliffInfo::default()],
            cliff_info_ndxes: vec![0i16; sample_count],
            adjust_cliff_textures: false,
            draw_origin_x: 0,
            draw_origin_y: 0,
            draw_width: width as i32,
            draw_height: height as i32,
        }
    }

    /// Load heightmap from .hmp file (Generals format)
    pub fn load_hmp(path: &str) -> TerrainResult<Self> {
        log::info!("Loading .hmp heightmap: {}", path);

        let file = File::open(path).map_err(|e| {
            TerrainError::HeightmapError(format!("Failed to open .hmp file: {}", e))
        })?;

        let mut reader = BufReader::new(file);
        let mut buffer = Vec::new();
        reader.read_to_end(&mut buffer).map_err(|e| {
            TerrainError::HeightmapError(format!("Failed to read .hmp file: {}", e))
        })?;

        // Parse HMP header
        if buffer.len() < 8 {
            return Err(TerrainError::HeightmapError(
                "Invalid .hmp file: too small".to_string(),
            ));
        }

        let width = u32::from_le_bytes([buffer[0], buffer[1], buffer[2], buffer[3]]);
        let height = u32::from_le_bytes([buffer[4], buffer[5], buffer[6], buffer[7]]);

        let expected_size = 8 + (width * height * 2) as usize; // 16-bit heights
        if buffer.len() != expected_size {
            return Err(TerrainError::HeightmapError(format!(
                "Invalid .hmp file size: expected {}, got {}",
                expected_size,
                buffer.len()
            )));
        }

        // Parse height data (16-bit unsigned integers)
        let mut heights = Vec::with_capacity((width * height) as usize);
        let mut min_height = f32::MAX;
        let mut max_height = f32::MIN;

        for i in 0..(width * height) as usize {
            let offset = 8 + i * 2;
            let height_value = u16::from_le_bytes([buffer[offset], buffer[offset + 1]]) as f32;

            min_height = min_height.min(height_value);
            max_height = max_height.max(height_value);
            heights.push(height_value);
        }

        // Normalize heights to 0.0 - 1.0 range
        let height_range = max_height - min_height;
        if height_range > 0.0 {
            for height in &mut heights {
                *height = (*height - min_height) / height_range;
            }
        }

        let world_min_height = min_height * MAP_HEIGHT_SCALE;
        let world_height_range = height_range * MAP_HEIGHT_SCALE;
        let world_max_height = max_height * MAP_HEIGHT_SCALE;
        let sample_count = (width * height) as usize;

        Ok(Self {
            width,
            height,
            heights,
            max_height: world_max_height,
            scale: 1.0,
            min_height: world_min_height,
            height_range: world_height_range,
            border_size: 0,
            tile_ndxes: vec![0i16; sample_count],
            blend_tile_ndxes: vec![0i16; sample_count],
            extra_blend_tile_ndxes: vec![0i16; sample_count],
            blended_tiles: Vec::new(),
            extra_blended_tiles: Vec::new(),
            cliff_info: vec![TCliffInfo::default()],
            cliff_info_ndxes: vec![0i16; sample_count],
            adjust_cliff_textures: false,
            draw_origin_x: 0,
            draw_origin_y: 0,
            draw_width: width as i32,
            draw_height: height as i32,
        })
    }

    /// Load heightmap from .tga file
    pub fn load_tga(path: &str) -> TerrainResult<Self> {
        log::info!("Loading .tga heightmap: {}", path);

        let img = image::open(path).map_err(|e| {
            TerrainError::HeightmapError(format!("Failed to load .tga file: {}", e))
        })?;

        let gray_img = img.to_luma8();
        let (width, height) = gray_img.dimensions();

        let mut heights = Vec::with_capacity((width * height) as usize);

        // C++ terrain uses raw 8-bit samples scaled by MAP_HEIGHT_SCALE.
        let mut min_sample = f32::MAX;
        let mut max_sample = f32::MIN;

        // Convert 8-bit grayscale values to normalized heights
        for pixel in gray_img.pixels() {
            let sample = pixel[0] as f32;
            min_sample = min_sample.min(sample);
            max_sample = max_sample.max(sample);
            heights.push(sample / 255.0);
        }

        let world_min_height = min_sample * MAP_HEIGHT_SCALE;
        let world_height_range = (max_sample - min_sample) * MAP_HEIGHT_SCALE;
        let world_max_height = max_sample * MAP_HEIGHT_SCALE;
        let sample_count = (width * height) as usize;

        Ok(Self {
            width,
            height,
            heights,
            max_height: world_max_height,
            scale: 1.0,
            min_height: world_min_height,
            height_range: world_height_range,
            border_size: 0,
            tile_ndxes: vec![0i16; sample_count],
            blend_tile_ndxes: vec![0i16; sample_count],
            extra_blend_tile_ndxes: vec![0i16; sample_count],
            blended_tiles: Vec::new(),
            extra_blended_tiles: Vec::new(),
            cliff_info: vec![TCliffInfo::default()],
            cliff_info_ndxes: vec![0i16; sample_count],
            adjust_cliff_textures: false,
            draw_origin_x: 0,
            draw_origin_y: 0,
            draw_width: width as i32,
            draw_height: height as i32,
        })
    }

    /// Load heightmap from .raw file (16-bit unsigned)
    pub fn load_raw(path: &str) -> TerrainResult<Self> {
        log::info!("Loading .raw heightmap: {}", path);

        let file = File::open(path).map_err(|e| {
            TerrainError::HeightmapError(format!("Failed to open .raw file: {}", e))
        })?;

        let mut reader = BufReader::new(file);
        let mut buffer = Vec::new();
        reader.read_to_end(&mut buffer).map_err(|e| {
            TerrainError::HeightmapError(format!("Failed to read .raw file: {}", e))
        })?;

        // Assume square heightmap
        let total_samples = buffer.len() / 2; // 16-bit samples
        let dimension = (total_samples as f32).sqrt() as u32;

        if dimension * dimension != total_samples as u32 {
            return Err(TerrainError::HeightmapError(
                "Raw heightmap must be square".to_string(),
            ));
        }

        let mut heights = Vec::with_capacity(total_samples);
        let mut min_height = f32::MAX;
        let mut max_height = f32::MIN;

        // Parse 16-bit height data
        for i in 0..total_samples {
            let offset = i * 2;
            let height_value = u16::from_le_bytes([buffer[offset], buffer[offset + 1]]) as f32;

            min_height = min_height.min(height_value);
            max_height = max_height.max(height_value);
            heights.push(height_value);
        }

        // Normalize heights
        let height_range = max_height - min_height;
        if height_range > 0.0 {
            for height in &mut heights {
                *height = (*height - min_height) / height_range;
            }
        }

        let world_min_height = min_height * MAP_HEIGHT_SCALE;
        let world_height_range = height_range * MAP_HEIGHT_SCALE;
        let world_max_height = max_height * MAP_HEIGHT_SCALE;
        let sample_count = (dimension * dimension) as usize;

        Ok(Self {
            width: dimension,
            height: dimension,
            heights,
            max_height: world_max_height,
            scale: 1.0,
            min_height: world_min_height,
            height_range: world_height_range,
            border_size: 0,
            tile_ndxes: vec![0i16; sample_count],
            blend_tile_ndxes: vec![0i16; sample_count],
            extra_blend_tile_ndxes: vec![0i16; sample_count],
            blended_tiles: Vec::new(),
            extra_blended_tiles: Vec::new(),
            cliff_info: vec![TCliffInfo::default()],
            cliff_info_ndxes: vec![0i16; sample_count],
            adjust_cliff_textures: false,
            draw_origin_x: 0,
            draw_origin_y: 0,
            draw_width: dimension as i32,
            draw_height: dimension as i32,
        })
    }
}
