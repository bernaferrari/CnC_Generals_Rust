//! Retail push-button art for GPUI menu actions.

use gpui_kit::{IntoElement, ObjectFit, div, img, prelude::*};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

pub(super) const GROUP: &str = "retail-menu-action";

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct ButtonArtwork {
    pub normal: PathBuf,
    pub highlighted: Option<PathBuf>,
    pub pressed: Option<PathBuf>,
    pub disabled: Option<PathBuf>,
}

impl ButtonArtwork {
    pub(super) fn render(&self, enabled: bool) -> impl IntoElement {
        let normal = if enabled {
            &self.normal
        } else {
            self.disabled.as_ref().unwrap_or(&self.normal)
        };
        let layer = |path: &std::path::Path| {
            img(path)
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Fill)
        };
        div()
            .absolute()
            .inset_0()
            .child(layer(normal))
            .children(self.highlighted.as_deref().filter(|_| enabled).map(|path| {
                layer(path)
                    .opacity(0.)
                    .group_hover(GROUP, |style| style.opacity(1.))
            }))
            .children(self.pressed.as_deref().filter(|_| enabled).map(|path| {
                layer(path)
                    .opacity(0.)
                    .group_active(GROUP, |style| style.opacity(1.))
            }))
    }
}
