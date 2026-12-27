//! Terrain editing system for World Builder

use crate::map::{Map, TerrainTile};
use anyhow::Result;
use eframe::egui;
use glam::Vec3;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, RwLock};
use world_builder::TextureClassEdit;

/// Terrain editor with advanced sculpting tools
pub struct TerrainEditor {
    current_map: Option<Arc<RwLock<Map>>>,
    active_tool: TerrainTool,
    brush: TerrainBrush,
    textures: Vec<TextureClassEdit>,
    pub selected_texture: usize,
    preview: Option<egui::TextureHandle>,
    stroke: Option<(Vec3, TerrainUndoAction)>,
    undo_stack: Vec<TerrainUndoAction>,
    redo_stack: Vec<TerrainUndoAction>,
    saved_depth: Option<usize>,
}

impl TerrainEditor {
    pub fn new() -> Self {
        Self {
            current_map: None,
            active_tool: TerrainTool::Raise,
            brush: TerrainBrush::default(),
            textures: Vec::new(),
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            selected_texture: 0,
            preview: None,
            stroke: None,
            saved_depth: Some(0),
        }
    }

    pub fn set_map(&mut self, map: Option<Arc<RwLock<Map>>>) -> Result<()> {
        self.textures = map
            .as_ref()
            .map(|map| {
                map.read()
                    .unwrap_or_else(|e| e.into_inner())
                    .texture_classes()
            })
            .unwrap_or_default();
        self.selected_texture = 0;
        self.current_map = map;
        self.stroke = None;
        self.preview = None;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.saved_depth = Some(0);
        Ok(())
    }

    /// Build all edits from one snapshot before changing any sample. In
    /// particular, FeatherTool reads its input copy independently of output.
    pub fn apply_tool(&mut self, center: Vec3, intensity: f32) -> Result<()> {
        let Some(owner) = &self.current_map else {
            return Ok(());
        };
        anyhow::ensure!(
            center.is_finite() && intensity.is_finite(),
            "invalid brush coordinates"
        );
        let mut map = owner.write().unwrap_or_else(|e| e.into_inner());
        let (cx, cy) = (center.x as i64, center.z as i64);
        let radius = self.active_tool.brush_size(&self.brush).ceil() as i64;
        if intensity <= 0.
            || radius <= 0
            || cx < 0
            || cy < 0
            || cx >= i64::from(map.width())
            || cy >= i64::from(map.height())
        {
            return Ok(());
        }
        let mut edits = Vec::new();
        let paint = self.active_tool.paints_tiles();
        // TileTool uses a square brush whose size is the full width.
        let (lo, hi) = if paint {
            (radius / 2, (radius - 1) / 2)
        } else {
            (radius, radius)
        };
        for y in (cy - lo).max(0)..=(cy + hi).min(i64::from(map.height()) - 1) {
            for x in (cx - lo).max(0)..=(cx + hi).min(i64::from(map.width()) - 1) {
                let distance = ((cx - x) as f32).hypot((cy - y) as f32);
                let (x, y) = (x as u32, y as u32);
                let value = if paint {
                    let Some(class) = self.textures.get(self.selected_texture) else {
                        continue;
                    };
                    let base = tile_index(class, x, y)?;
                    let next = TerrainTile {
                        base,
                        ..TerrainTile::default()
                    };
                    if map.tile(x, y) == next {
                        continue;
                    }
                    TerrainValue::Tile(next)
                } else {
                    let blend =
                        intensity * self.brush.get_falloff_factor(distance) * self.brush.strength;
                    if blend <= 0. {
                        continue;
                    }
                    let Some(old) = map.get_height(x, y) else {
                        continue;
                    };
                    // MoundTool and BrushTool round the blended height at each
                    // dab. The displayed and undoable value must fit CkMp.
                    let next = match self.active_tool {
                        TerrainTool::Raise => old + blend,
                        TerrainTool::Lower => old - blend,
                        TerrainTool::Flatten => old + (center.y - old) * blend.min(1.),
                        TerrainTool::Smooth => {
                            let average = feather_height(&map, x, y);
                            old + (average - old) * blend.min(1.)
                        }
                        TerrainTool::Tile | TerrainTool::Paint | TerrainTool::Ramp => continue,
                    }
                    .clamp(0., 255.)
                    .round();
                    if old == next {
                        continue;
                    }
                    TerrainValue::Height(next)
                };
                edits.push(TerrainEdit { x, y, value });
            }
        }
        if edits.is_empty() {
            return Ok(());
        }
        for edit in &mut edits {
            edit.swap(&mut map);
        }
        drop(map);
        self.preview = None;
        if let Some((_, pending)) = &mut self.stroke {
            pending.extend(edits);
        } else {
            self.commit(edits);
        }
        Ok(())
    }

    fn commit(&mut self, edits: TerrainUndoAction) {
        if edits.is_empty() {
            return;
        }
        if self
            .saved_depth
            .is_some_and(|depth| depth > self.undo_stack.len())
        {
            self.saved_depth = None;
        }
        self.redo_stack.clear();
        self.undo_stack.push(edits);
    }

    pub fn finish_stroke(&mut self) {
        if let Some((_, edits)) = self.stroke.take() {
            self.commit(edits);
        }
    }

    fn replay(&mut self, undo: bool) {
        self.finish_stroke();
        let Some(owner) = &self.current_map else {
            return;
        };
        let (from, to) = if undo {
            (&mut self.undo_stack, &mut self.redo_stack)
        } else {
            (&mut self.redo_stack, &mut self.undo_stack)
        };
        let Some(mut edits) = from.pop() else { return };
        // A drag can visit a cell more than once. Reverse the operations on
        // every replay so the inverse always runs in the correct order.
        edits.reverse();
        let mut map = owner.write().unwrap_or_else(|e| e.into_inner());
        for edit in &mut edits {
            edit.swap(&mut map);
        }
        to.push(edits);
        self.preview = None;
    }

    pub fn undo(&mut self) {
        self.replay(true);
    }
    pub fn redo(&mut self) {
        self.replay(false);
    }

    pub fn mark_saved(&mut self) {
        self.finish_stroke();
        self.saved_depth = Some(self.undo_stack.len());
    }

    pub fn has_unsaved_changes(&self) -> bool {
        self.saved_depth != Some(self.undo_stack.len())
            || self
                .stroke
                .as_ref()
                .is_some_and(|(_, edits)| !edits.is_empty())
    }

    /// Overhead terrain view, in map cells. This is independent of the
    /// optional 3D viewport so brushes also work without a renderer texture.
    pub fn show_map(&mut self, ui: &mut egui::Ui) -> Result<()> {
        let Some(owner) = self.current_map.clone() else {
            ui.label("Create or open a map to edit terrain.");
            return Ok(());
        };
        let map = owner.read().unwrap_or_else(|e| e.into_inner());
        let (width, height) = (map.width(), map.height());
        if width == 0 || height == 0 {
            return Ok(());
        }
        ui.label(format!(
            "Terrain overview  ·  {}  ·  {} × {} cells",
            self.active_tool.name(),
            width,
            height
        ));
        let dims = egui::vec2(width as f32, height as f32);
        let scale = (ui.available_width() / dims.x)
            .min(ui.available_height() / dims.y)
            .max(0.);
        if scale <= 0. {
            return Ok(());
        }
        let (rect, response) = ui.allocate_exact_size(dims * scale, egui::Sense::click_and_drag());
        let preview = self.preview.get_or_insert_with(|| {
            // One swatch per texture class. Adjacent portions of the same
            // bitmap must keep the same color, including multi-tile sheets.
            let mut colors = vec![[65u8; 3]; 1 << 14];
            for (index, class) in self.textures.iter().enumerate() {
                let Ok(first) = usize::try_from(class.first_tile) else {
                    continue;
                };
                let Ok(count) = usize::try_from(class.num_tiles) else {
                    continue;
                };
                if let Some(range) = colors.get_mut(first..first.saturating_add(count)) {
                    range.fill(texture_swatch(index));
                }
            }
            let mut pixels = Vec::with_capacity(width as usize * height as usize);
            for y in 0..height {
                for x in 0..width {
                    let h = map.get_height(x, y).unwrap_or_default();
                    let tile = map.tile(x, y).base >> 2;
                    let shade = (h.clamp(0., 255.) * 0.64).round() as u8;
                    let color = colors[usize::from(tile)];
                    pixels.push(egui::Color32::from_rgb(
                        color[0] + shade,
                        color[1] + shade,
                        color[2] + shade,
                    ));
                }
            }
            let image = egui::ColorImage::new([width as usize, height as usize], pixels);
            ui.ctx()
                .load_texture("terrain", image, egui::TextureOptions::NEAREST)
        });
        ui.painter().image(
            preview.id(),
            rect,
            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
            egui::Color32::WHITE,
        );
        let down = response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down());
        let pos = response
            .interact_pointer_pos()
            .or_else(|| response.hover_pos());
        let hit = pos.filter(|pos| rect.contains(*pos)).and_then(|pos| {
            let cell = (pos - rect.min) / scale;
            let (x, y) = (cell.x.floor(), cell.y.floor());
            let h = map.get_height(x as u32, y as u32)?;
            let size = self.active_tool.brush_size(&self.brush);
            let stroke = (1., egui::Color32::WHITE);
            if self.active_tool.paints_tiles() {
                let side = size.ceil();
                let lo = (side / 2.).floor();
                let min = rect.min + egui::vec2(x - lo, y - lo) * scale;
                let area = egui::Rect::from_min_size(min, egui::Vec2::splat(side * scale));
                ui.painter().rect_stroke(
                    area.intersect(rect),
                    0.,
                    stroke,
                    egui::StrokeKind::Inside,
                );
            } else {
                ui.painter().circle_stroke(pos, scale * size, stroke);
            }
            Some(Vec3::new(x, h, y))
        });
        drop(map);
        if let Some(point) = hit
            && (down || response.clicked())
        {
            self.continue_stroke(point)?;
            ui.ctx().request_repaint();
        }
        if !down {
            self.finish_stroke();
        }
        Ok(())
    }

    fn continue_stroke(&mut self, mut point: Vec3) -> Result<()> {
        if let Some((last, _)) = &self.stroke {
            let previous = *last;
            point.y = previous.y;
            let steps = (point.x - previous.x)
                .abs()
                .max((point.z - previous.z).abs()) as usize;
            for step in 1..=steps {
                let mut at = previous.lerp(point, step as f32 / steps as f32);
                at.x = at.x.round();
                at.z = at.z.round();
                self.apply_tool(at, 1.)?;
            }
            if let Some((last, _)) = &mut self.stroke {
                *last = point;
            }
        } else {
            self.stroke = Some((point, Vec::new()));
            self.apply_tool(point, 1.)?;
        }
        Ok(())
    }

    // Getters and setters
    pub fn active_tool(&self) -> TerrainTool {
        self.active_tool
    }
    pub fn set_active_tool(&mut self, tool: TerrainTool) {
        if self.active_tool != tool {
            self.finish_stroke();
            self.active_tool = tool;
        }
    }

    pub fn brush(&self) -> &TerrainBrush {
        &self.brush
    }
    pub fn brush_mut(&mut self) -> &mut TerrainBrush {
        &mut self.brush
    }

    pub fn textures(&self) -> &[TextureClassEdit] {
        &self.textures
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }
}

/// Available terrain editing tools
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TerrainTool {
    Raise,
    Lower,
    Smooth,
    Flatten,
    Tile,
    Paint,
    Ramp,
}

impl TerrainTool {
    pub fn for_tool_id(id: &str) -> Option<Self> {
        match id {
            "terrain_raise" | "brush_add" => Some(Self::Raise),
            "terrain_lower" | "brush_subtract" => Some(Self::Lower),
            "terrain_flatten" | "brush" => Some(Self::Flatten),
            "terrain_smooth" | "feather" => Some(Self::Smooth),
            "tile" => Some(Self::Tile),
            "terrain_paint" | "big_tile" => Some(Self::Paint),
            _ => None,
        }
    }

    fn paints_tiles(self) -> bool {
        matches!(self, Self::Tile | Self::Paint)
    }

    fn brush_size(self, brush: &TerrainBrush) -> f32 {
        if self == Self::Tile { 1. } else { brush.size }
    }

    pub fn name(&self) -> &'static str {
        match self {
            TerrainTool::Raise => "Raise",
            TerrainTool::Lower => "Lower",
            TerrainTool::Smooth => "Smooth",
            TerrainTool::Flatten => "Flatten",
            TerrainTool::Tile => "Tile",
            TerrainTool::Paint => "Paint",
            TerrainTool::Ramp => "Ramp",
        }
    }

    pub fn description(&self) -> &'static str {
        match self {
            TerrainTool::Raise => "Raise terrain height",
            TerrainTool::Lower => "Lower terrain height",
            TerrainTool::Smooth => "Smooth terrain irregularities",
            TerrainTool::Flatten => "Flatten terrain to target height",
            TerrainTool::Tile => "Paint a single terrain cell",
            TerrainTool::Paint => "Paint terrain textures",
            TerrainTool::Ramp => "Create terrain ramps",
        }
    }
}

/// Brush for terrain editing
#[derive(Debug, Clone)]
pub struct TerrainBrush {
    pub size: f32,
    pub strength: f32,
    pub hardness: f32, // 0.0 = soft, 1.0 = hard
    pub falloff: BrushFalloff,
}

impl Default for TerrainBrush {
    fn default() -> Self {
        Self {
            size: 10.0,
            strength: 1.0,
            hardness: 0.5,
            falloff: BrushFalloff::Linear,
        }
    }
}

impl TerrainBrush {
    /// Calculate falloff factor based on distance from brush center
    pub fn get_falloff_factor(&self, distance: f32) -> f32 {
        if distance >= self.size {
            return 0.0;
        }

        let normalized_distance = distance / self.size;
        let base_factor = match self.falloff {
            BrushFalloff::Linear => 1.0 - normalized_distance,
            BrushFalloff::Smooth => {
                let t = 1.0 - normalized_distance;
                t * t * (3.0 - 2.0 * t)
            }
            BrushFalloff::Sharp => {
                let t = 1.0 - normalized_distance;
                t * t
            }
        };

        // Apply hardness
        if self.hardness > 0.5 {
            // Sharper falloff
            let sharpness = (self.hardness - 0.5) * 2.0;
            base_factor.powf(1.0 + sharpness * 3.0)
        } else {
            // Softer falloff
            let softness = (0.5 - self.hardness) * 2.0;
            base_factor.powf(1.0 / (1.0 + softness * 3.0))
        }
    }
}

/// Brush falloff patterns
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BrushFalloff {
    Linear,
    Smooth,
    Sharp,
}

pub fn texture_swatch(index: usize) -> [u8; 3] {
    match index {
        0 => [40, 84, 50],
        1 => [72, 73, 80],
        2 => [90, 76, 44],
        _ => [0, 1, 2].map(|channel| 30 + ((index.wrapping_mul([37, 43, 53][channel])) % 60) as u8),
    }
}

// WHeightMapEdit.cpp:954. Each bitmap tile contains four terrain cells.
fn tile_index(class: &TextureClassEdit, x: u32, y: u32) -> Result<u16> {
    let width = u32::try_from(class.width)?;
    let first = u32::try_from(class.first_tile)?;
    anyhow::ensure!(
        width > 0 && width <= 10 && width * width <= u32::try_from(class.num_tiles)?,
        "invalid terrain sheet {}",
        class.name
    );
    let tile = first + (x / 2) % width + width * ((y / 2) % width);
    anyhow::ensure!(tile <= i16::MAX as u32 / 4, "terrain tile index overflow");
    Ok((tile * 4 + (y & 1) * 2 + (x & 1)) as u16)
}

fn feather_height(map: &Map, x: u32, y: u32) -> f32 {
    // FeatherTool.cpp samples the one-cell neighborhood from the original
    // copy, mapping negative coordinates to 1 and high coordinates to last.
    let edge = |index: i64, size: u32| index.unsigned_abs().min(u64::from(size - 1)) as u32;
    let mut total = 0.;
    for dy in -1..=1 {
        for dx in -1..=1 {
            total += map
                .get_height(
                    edge(i64::from(x) + dx, map.width()),
                    edge(i64::from(y) + dy, map.height()),
                )
                .unwrap_or_default();
        }
    }
    (total / 9.).floor()
}

type TerrainUndoAction = Vec<TerrainEdit>;

struct TerrainEdit {
    x: u32,
    y: u32,
    value: TerrainValue,
}

enum TerrainValue {
    Height(f32),
    Tile(TerrainTile),
}

impl TerrainEdit {
    fn swap(&mut self, map: &mut Map) {
        match &mut self.value {
            TerrainValue::Height(value) => {
                let old = map.get_height(self.x, self.y).unwrap_or_default();
                map.set_height(self.x, self.y, *value);
                *value = old;
            }
            TerrainValue::Tile(value) => {
                let old = map.tile(self.x, self.y);
                map.set_tile(self.x, self.y, *value);
                *value = old;
            }
        }
    }
}

/// Terrain editing settings
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TerrainSettings {
    pub enable_height_constraints: bool,
    pub min_height: f32,
    pub max_height: f32,
    pub default_texture: u8,
    pub auto_smooth_enabled: bool,
    pub texture_blend_sharpness: f32,
}

impl Default for TerrainSettings {
    fn default() -> Self {
        Self {
            enable_height_constraints: true,
            min_height: -50.0,
            max_height: 200.0,
            default_texture: 0,
            auto_smooth_enabled: false,
            texture_blend_sharpness: 0.5,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::MapSettings;

    #[test]
    fn presentation_regression_height_bytes_survive_save_and_half_step_raise() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Heights.map");
        let mut source = world_builder::HeightMapEdit::new(16, 16, 0).unwrap();
        let mut expected: Vec<u8> = (0..=255).collect();
        source.data.clone_from(&expected);
        world_builder::MapDocument::new(source)
            .save_to_path(&path)
            .unwrap();
        let mut map = Map::load(&path).unwrap();
        map.save(&path).unwrap();
        let saved = || {
            world_builder::MapDocument::load_from_path(&path)
                .unwrap()
                .heightmap
                .data
        };
        assert_eq!(saved(), expected);

        let owner = Arc::new(RwLock::new(map));
        let mut editor = TerrainEditor::new();
        editor.set_map(Some(owner.clone())).unwrap();
        editor.brush_mut().size = 1.;
        editor.brush_mut().strength = 0.5;
        editor.apply_tool(Vec3::ZERO, 1.).unwrap();
        assert_eq!(owner.read().unwrap().get_height(0, 0), Some(1.));
        owner.write().unwrap().save(&path).unwrap();
        expected[0] = 1;
        assert_eq!(saved(), expected);
        editor.undo();
        assert_eq!(owner.read().unwrap().get_height(0, 0), Some(0.));
    }

    #[test]
    fn presentation_regression_feather_uses_original_heights_and_undo_groups_a_drag() {
        let mut map = Map::new(MapSettings {
            width: 5,
            height: 4,
            ..Default::default()
        })
        .unwrap();
        map.set_height(2, 2, 90.);
        let owner = Arc::new(RwLock::new(map));
        let mut editor = TerrainEditor::new();
        editor.set_map(Some(owner.clone())).unwrap();
        editor.set_active_tool(TerrainTool::for_tool_id("feather").unwrap());
        editor.brush_mut().size = 2.;
        editor.brush_mut().strength = 1.;
        editor.apply_tool(Vec3::new(2., 0., 2.), 1.).unwrap();
        {
            let map = owner.read().unwrap();
            assert_eq!(map.get_height(2, 2), Some(10.));
            assert_eq!(map.get_height(1, 2), Some(5.));
            assert_eq!(map.get_height(3, 2), Some(5.));
        }
        editor.undo();
        assert_eq!(owner.read().unwrap().get_height(2, 2), Some(90.));
        assert!(!editor.has_unsaved_changes());
        editor.redo();
        editor.mark_saved();
        editor.set_active_tool(TerrainTool::Raise);
        editor.continue_stroke(Vec3::new(1., 5., 2.)).unwrap();
        editor.continue_stroke(Vec3::new(3., 5., 2.)).unwrap();
        editor.finish_stroke();
        // The center gets two half-strength dabs and one full dab.
        assert_eq!(owner.read().unwrap().get_height(2, 2), Some(13.));
        editor.undo();
        assert_eq!(owner.read().unwrap().get_height(2, 2), Some(10.));
        assert!(!editor.has_unsaved_changes());
        editor.apply_tool(Vec3::new(1., 0., 2.), 0.).unwrap();
        assert!(editor.can_redo());
        editor.undo();
        editor.apply_tool(Vec3::new(2., 90., 2.), 1.).unwrap();
        assert!(editor.has_unsaved_changes());
        assert!(!editor.can_redo());
    }

    #[test]
    fn presentation_regression_paint_keeps_full_tile_indices_and_restores_blends() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("terrain.map");
        let mut doc =
            world_builder::MapDocument::new(world_builder::HeightMapEdit::new(8, 6, 1).unwrap());
        doc.texture_classes.push(TextureClassEdit {
            first_tile: 70,
            width: 2,
            num_tiles: 4,
            name: "Rock".into(),
        });
        doc.blend_tiles.num_bitmap_tiles = 74;
        let idx = 3 * 8 + 3;
        doc.blend_tiles.tile_ndxes[idx] = 281;
        doc.blend_tiles.blend_tile_ndxes[idx] = 1;
        doc.blend_tiles.extra_blend_tile_ndxes[idx] = 2;
        doc.blend_tiles.cliff_info_ndxes[idx] = 3;
        doc.save_to_path(&path).unwrap();
        let owner = Arc::new(RwLock::new(Map::load(&path).unwrap()));
        let mut editor = TerrainEditor::new();
        editor.set_map(Some(owner.clone())).unwrap();
        editor.set_active_tool(TerrainTool::for_tool_id("tile").unwrap());
        let old = owner.read().unwrap().tile(3, 3);
        assert_eq!(
            old,
            TerrainTile {
                base: 281,
                blend: 1,
                extra: 2,
                cliff: 3
            }
        );
        editor.apply_tool(Vec3::new(3., 0., 3.), 1.).unwrap();
        let expected = TerrainTile {
            base: 295,
            ..Default::default()
        };
        assert_eq!(owner.read().unwrap().tile(3, 3), expected);
        editor.undo();
        assert_eq!(owner.read().unwrap().tile(3, 3), old);
        editor.redo();
        owner.write().unwrap().save(&path).unwrap();
        assert_eq!(Map::load(&path).unwrap().tile(3, 3), expected);
        let restored = world_builder::MapDocument::load_from_path(&path).unwrap();
        assert_eq!(restored.texture_classes, doc.texture_classes);
        assert_eq!(restored.heightmap.border_size, 1);
        assert_eq!(restored.blend_tiles.tile_ndxes[idx + 1], 0);
    }
}
