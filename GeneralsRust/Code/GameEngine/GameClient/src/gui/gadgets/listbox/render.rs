//! Renderer-facing command emission for [`ListBox`].

use super::*;

impl ListBox {
    fn row_rect(&self, visible_row: usize) -> Rect {
        let mut y = self.bounds.y + self.content_top_inset as i32;
        for offset in 0..visible_row {
            y += self.row_stride(self.scroll_offset + offset) as i32;
        }
        let height = self.row_height(self.scroll_offset + visible_row);
        let bottom = self.bounds.y + self.bounds.height as i32;
        let remaining_height = (bottom - y).max(0) as u32;
        Rect::new(
            self.bounds.x,
            y,
            self.content_width(),
            height.min(remaining_height),
        )
    }

    fn cell_color(&self, item: &ListBoxItem, column: usize) -> Color {
        item.column_colors
            .get(column)
            .and_then(|color| *color)
            .or(if column == 0 { item.text_color } else { None })
            .unwrap_or_else(|| Color::new(0, 0, 0, 0))
    }

    fn push_cell_render_command(
        &self,
        commands: &mut Vec<ListBoxRenderCommand>,
        item: &ListBoxItem,
        row: usize,
        column: usize,
        rect: Rect,
        selected: bool,
        hovered: bool,
    ) {
        let color = self.cell_color(item, column);
        if let Some(data) = item.column_data.get(column) {
            match data {
                ListBoxItemData::Text(text) => {
                    commands.push(ListBoxRenderCommand::TextCell {
                        rect,
                        row,
                        column,
                        text: text.clone(),
                        color,
                        selected,
                        hovered,
                        enabled: item.enabled,
                    });
                    return;
                }
                ListBoxItemData::Image {
                    name,
                    width,
                    height,
                    ..
                } => {
                    commands.push(ListBoxRenderCommand::ImageCell {
                        rect,
                        row,
                        column,
                        image_name: name.clone(),
                        image_width: *width,
                        image_height: *height,
                        color,
                        selected,
                        hovered,
                        enabled: item.enabled,
                    });
                    return;
                }
                ListBoxItemData::Integer(_) => {}
            }
        }

        if column == 0 {
            commands.push(ListBoxRenderCommand::TextCell {
                rect,
                row,
                column,
                text: item.text.clone(),
                color,
                selected,
                hovered,
                enabled: item.enabled,
            });
        }
    }

    /// Build renderer-facing commands for the current list-box state.
    pub fn render_commands(&self, theme: &GadgetTheme) -> Vec<ListBoxRenderCommand> {
        if !self.visible {
            return Vec::new();
        }

        let mut commands = vec![ListBoxRenderCommand::Background {
            rect: self.bounds,
            color: if self.enabled {
                theme.normal_color
            } else {
                theme.disabled_color
            },
            border_color: theme.border_color,
            border_width: theme.border_width,
        }];

        let visible_rows = self.visible_rows();
        let column_widths = self.column_widths_for_width(self.content_width());
        for visible_row in 0..visible_rows {
            let row = self.scroll_offset + visible_row;
            let Some(item) = self.items.get(row) else {
                break;
            };

            let row_rect = self.row_rect(visible_row);
            if row_rect.height == 0 {
                break;
            }

            let selected = self.selected_indices.contains(&row);
            let hovered = self.hovered_index == Some(row);
            if selected {
                commands.push(ListBoxRenderCommand::Selection {
                    rect: row_rect,
                    row,
                    color: theme.pressed_color,
                });
            }

            let mut cell_x = self.bounds.x;
            for (column, width) in column_widths.iter().enumerate() {
                if *width == 0 {
                    continue;
                }
                let rect = Rect::new(cell_x, row_rect.y, *width, row_rect.height);
                self.push_cell_render_command(
                    &mut commands,
                    item,
                    row,
                    column,
                    rect,
                    selected,
                    hovered,
                );
                cell_x += *width as i32;
            }
        }

        if self.focused {
            commands.push(ListBoxRenderCommand::FocusOutline {
                rect: self.bounds,
                color: theme.focused_color,
            });
        }

        commands
    }
}
