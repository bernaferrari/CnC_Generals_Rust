//! Pictures shown by menu screens.
use gpui_kit::{ImageSource, RenderImage};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum MenuImage {
    /// Game artwork, decoded from the archives.
    Pixels(Arc<RenderImage>),
    /// A save picture on disk. GPUI decodes it off the main thread.
    File(PathBuf),
}

impl MenuImage {
    /// A capture is written in the background, so its file can lag behind.
    pub(super) fn is_ready(&self) -> bool {
        match self {
            Self::Pixels(_) => true,
            Self::File(path) => path.is_file(),
        }
    }

    pub(crate) fn dimensions(&self) -> Option<(u32, u32)> {
        match self {
            Self::Pixels(image) => {
                let size = image.size(0);
                Some((size.width.0 as u32, size.height.0 as u32))
            }
            Self::File(path) => image::image_dimensions(path).ok(),
        }
    }
}

impl From<MenuImage> for ImageSource {
    fn from(image: MenuImage) -> Self {
        match image {
            MenuImage::Pixels(image) => image.into(),
            MenuImage::File(path) => path.into(),
        }
    }
}

impl From<&MenuImage> for ImageSource {
    fn from(image: &MenuImage) -> Self {
        image.clone().into()
    }
}
