//! Retail push-button art for GPUI menu actions.

use super::MenuImage;
use gpui_kit::{IntoElement, ObjectFit, div, img, prelude::*};

pub(super) const GROUP: &str = "retail-menu-action";

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ButtonArtwork {
    pub normal: MenuImage,
    pub highlighted: Option<MenuImage>,
    pub pressed: Option<MenuImage>,
    pub disabled: Option<MenuImage>,
}

impl ButtonArtwork {
    pub(super) fn render(&self, enabled: bool) -> impl IntoElement {
        let normal = if enabled {
            &self.normal
        } else {
            self.disabled.as_ref().unwrap_or(&self.normal)
        };
        let layer = |path: &MenuImage| {
            img(path)
                .absolute()
                .inset_0()
                .size_full()
                .object_fit(ObjectFit::Fill)
        };
        let highlighted = self.highlighted.as_ref().filter(|_| enabled);
        let pressed = self.pressed.as_ref().filter(|_| enabled);
        div()
            .absolute()
            .inset_0()
            .child(
                layer(normal)
                    .when(highlighted.is_some(), |image| image.group_hover(GROUP, |style| style.opacity(0.)))
                    .when(pressed.is_some(), |image| image.group_active(GROUP, |style| style.opacity(0.))),
            )
            .children(highlighted.map(|path| {
                layer(path)
                    .opacity(0.)
                    .group_hover(GROUP, |style| style.opacity(1.))
                    .when(pressed.is_some(), |image| image.group_active(GROUP, |style| style.opacity(0.)))
            }))
            .children(pressed.map(|path| {
                layer(path)
                    .opacity(0.)
                    .group_active(GROUP, |style| style.opacity(1.))
            }))
    }
}
