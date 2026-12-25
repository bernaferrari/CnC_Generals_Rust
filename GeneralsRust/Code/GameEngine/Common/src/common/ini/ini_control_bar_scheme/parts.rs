use super::*;

/// Represents a single image entry within a control bar scheme layer
#[derive(Debug, Clone)]
pub struct SchemeImage {
    /// Name of the image (resolved via mapped image collection at draw time)
    pub image_name: String,
    /// Draw position offset
    pub position: ICoord2D,
    /// Draw size
    pub size: ICoord2D,
    /// Layer index (0-5, 0 = top/foreground, 5 = bottom/background)
    pub layer: i32,
}

impl Default for SchemeImage {
    fn default() -> Self {
        Self {
            image_name: String::new(),
            position: ICoord2D { x: 0, y: 0 },
            size: ICoord2D { x: 0, y: 0 },
            layer: 0,
        }
    }
}

/// Parsed `ImagePart` content from a control bar scheme.
#[derive(Debug, Clone, Default)]
pub struct ControlBarSchemeImagePart {
    pub image: SchemeImage,
}

/// Parsed `AnimatingPart` content from a control bar scheme.
#[derive(Debug, Clone, Default)]
pub struct ControlBarSchemeAnimationPart {
    pub name: String,
    pub animation_name: String,
    pub duration_ms: u32,
    pub final_pos: ICoord2D,
    pub image: SchemeImage,
}

/// Parsed `VideoPart` content from a control bar scheme.
#[derive(Debug, Clone, Default)]
pub struct ControlBarSchemeVideoPart {
    pub name: String,
    pub image: SchemeImage,
    pub properties: HashMap<String, String>,
}
