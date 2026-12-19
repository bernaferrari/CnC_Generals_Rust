use super::draw::{UIFrameBuffers, UiDiagnosticsState};
use super::pipelines::UIInstance;
use super::text::{TextCanvas, composite_glyph_pixel, prepare_text_canvas};
use super::*;
use cosmic_text::{
    Attrs, Buffer as TextBuffer, Color as TextColor, Family, FontSystem, Metrics, Shaping,
    SwashCache, Weight, Wrap,
};

#[test]
fn empty_overlay_diagnostics_do_not_share_a_process_budget() {
    crate::test_support::ensure_ambient_host();
    let mut first = UiDiagnosticsState::default();
    let mut second = UiDiagnosticsState::default();
    for _ in 0..5 {
        assert!(first.should_log_empty_overlay());
    }
    assert!(!first.should_log_empty_overlay());
    assert!(second.should_log_empty_overlay());
}

#[test]
fn glyph_pixels_fill_the_uploaded_text_canvas() {
    crate::test_support::ensure_ambient_host();
    let mut pixel = [0, 0, 0, 0];
    composite_glyph_pixel(&mut pixel, [255, 255, 255, 128]);
    assert_eq!(pixel, [255, 255, 255, 128]);

    composite_glyph_pixel(&mut pixel, [0, 0, 0, 128]);
    assert_eq!(pixel, [85, 85, 85, 192]);

    composite_glyph_pixel(&mut pixel, [255, 0, 0, 0]);
    assert_eq!(pixel, [85, 85, 85, 192]);
}

fn rasterized_label(text: &str) -> (TextLayout, Vec<(i32, i32, [u8; 4])>, [i32; 4], (i32, i32)) {
    rasterized_label_with_font(text, "Arial", false)
}

fn rasterized_label_with_font(
    text: &str,
    family: &str,
    bold: bool,
) -> (TextLayout, Vec<(i32, i32, [u8; 4])>, [i32; 4], (i32, i32)) {
    let mut font_system = FontSystem::new();
    for path in super::super::font::font_atlas_files() {
        if let Ok(bytes) = std::fs::read(path) {
            let source: Arc<dyn AsRef<[u8]> + Send + Sync> = Arc::new(bytes);
            font_system
                .db_mut()
                .load_font_source(cosmic_text::fontdb::Source::Binary(source));
        }
    }
    let layout = TextLayout {
        text: text.to_string(),
        font_size: 20.0,
        color: [1.0; 4],
        bounds: UIRect::new(30.0, 40.0, 240.0, 24.0),
        alignment: TextAlignment::Left,
        vertical_alignment: VerticalAlignment::Top,
        word_wrap: false,
        single_line: true,
    };
    let mut buffer = TextBuffer::new(&mut font_system, Metrics::new(20.0, 24.0));
    let mut buffer = buffer.borrow_with(&mut font_system);
    buffer.set_size(Some(240.0), Some(24.0));
    buffer.set_wrap(Wrap::None);
    buffer.set_text(
        text,
        &Attrs::new()
            .family(Family::Name(super::super::font::resolved_font_family(
                family,
            )))
            .weight(if bold { Weight::BOLD } else { Weight::NORMAL }),
        Shaping::Advanced,
        None,
    );
    buffer.shape_until_scroll(true);
    let size = buffer.layout_runs().fold((0, 0), |(w, h), run| {
        (
            w.max(run.line_w.ceil() as i32),
            h.max((run.line_top + run.line_height).ceil() as i32),
        )
    });
    let mut samples = Vec::new();
    let mut bounds = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
    buffer.draw(
        &mut SwashCache::new(),
        TextColor::rgba(255, 255, 255, 255),
        |x, y, _, _, color| {
            let rgba = color.as_rgba();
            if rgba[3] != 0 {
                bounds[0] = bounds[0].min(x);
                bounds[1] = bounds[1].min(y);
                bounds[2] = bounds[2].max(x);
                bounds[3] = bounds[3].max(y);
                samples.push((x, y, rgba));
            }
        },
    );
    assert!(
        !samples.is_empty(),
        "a system font is needed for the real glyph raster regression"
    );
    (layout, samples, bounds, size)
}

fn nontransparent_positions(canvas: &TextCanvas) -> Vec<(i32, i32)> {
    let width = canvas.relative_quad.width as usize;
    canvas
        .pixels
        .chunks_exact(4)
        .enumerate()
        .filter_map(|(i, p)| {
            (p[3] != 0).then_some((
                (i % width) as i32 + canvas.relative_quad.x as i32,
                (i / width) as i32 + canvas.relative_quad.y as i32,
            ))
        })
        .collect()
}

#[test]
fn label_raster_preserves_native_baseline_and_bearings() {
    crate::test_support::ensure_ambient_host();
    // C++ Store_GDI_Char keeps the native top bearing in the CharHeight cell.
    // Compare real shaped glyph coordinates with the actual upload canvas.
    for text in ["ABC", "gy", "ABCgy", "  W  "] {
        let (layout, samples, bounds, size) = rasterized_label(text);
        let mut expected: Vec<_> = samples.iter().map(|&(x, y, _)| (x, y)).collect();
        expected.sort_unstable();
        expected.dedup();
        let canvas = prepare_text_canvas(&layout, Wrap::None, samples, bounds, size);
        let mut actual = nontransparent_positions(&canvas);
        actual.sort_unstable();
        assert_eq!(
            actual, expected,
            "{text:?} lost its font cell bearing or baseline"
        );
    }
}

#[test]
fn label_alignment_uses_advance_and_cell_height_not_ink() {
    crate::test_support::ensure_ambient_host();
    let (mut layout, samples, bounds, size) = rasterized_label("  Wgy  ");
    layout.alignment = TextAlignment::Center;
    layout.vertical_alignment = VerticalAlignment::Middle;
    layout.bounds.height = 41.0;
    let offset = (120 - size.0 / 2, 20 - size.1 / 2);
    let mut expected: Vec<_> = samples
        .iter()
        .map(|&(x, y, _)| (x + offset.0, y + offset.1))
        .collect();
    expected.sort_unstable();
    expected.dedup();
    let canvas = prepare_text_canvas(&layout, Wrap::None, samples, bounds, size);
    let mut actual = nontransparent_positions(&canvas);
    actual.sort_unstable();
    assert_eq!(actual, expected);
}

#[test]
fn label_bearings_outside_layout_survive_and_cache_coordinates_stay_relative() {
    crate::test_support::ensure_ambient_host();
    let (mut layout, samples, bounds, size) = rasterized_label("ABCgy");
    layout.bounds.width = 12.0;
    layout.bounds.height = 9.0;
    layout.alignment = TextAlignment::Right;
    layout.vertical_alignment = VerticalAlignment::Bottom;
    let offset = (12 - size.0, 9 - size.1);
    let mut expected: Vec<_> = samples
        .iter()
        .map(|&(x, y, _)| (x + offset.0, y + offset.1))
        .collect();
    expected.sort_unstable();
    expected.dedup();
    let canvas = prepare_text_canvas(&layout, Wrap::None, samples.clone(), bounds, size);
    assert!(canvas.relative_quad.x < 0.0 && canvas.relative_quad.y < 0.0);
    let mut actual = nontransparent_positions(&canvas);
    actual.sort_unstable();
    assert_eq!(actual, expected);
    layout.bounds.x += 70.0;
    layout.bounds.y += 50.0;
    let moved = prepare_text_canvas(&layout, Wrap::None, samples, bounds, size);
    assert_eq!(moved.relative_quad, canvas.relative_quad);
    assert_eq!(moved.pixels, canvas.pixels);
}

#[test]
fn generals_bold_raster_and_measurement_resolve_the_arial_bold_face() {
    crate::test_support::ensure_ambient_host();
    let label = "fiftill";
    let (layout, samples, bounds, size) = rasterized_label_with_font(label, "Generals", true);
    let generals = prepare_text_canvas(&layout, Wrap::None, samples, bounds, size);
    let (layout, samples, bounds, size) = rasterized_label_with_font(label, "Arial", true);
    let arial = prepare_text_canvas(&layout, Wrap::None, samples, bounds, size);
    assert_eq!(generals.pixels, arial.pixels);
    let (layout, samples, bounds, size) = rasterized_label_with_font(label, "Arial", false);
    let regular = prepare_text_canvas(&layout, Wrap::None, samples, bounds, size);
    assert_ne!(
        generals.pixels, regular.pixels,
        "real raster must distinguish bold weight"
    );
    let generals =
        super::super::font::GameFont::new(super::super::font::FontDesc::new("Generals", 15, true))
            .unwrap();
    let arial =
        super::super::font::GameFont::new(super::super::font::FontDesc::new("Arial", 15, true))
            .unwrap();
    assert_eq!(generals.measure_text(label), arial.measure_text(label));
}

fn queued_command() -> UIDrawCommand {
    UIDrawCommand {
        vertices: vec![UIVertex {
            position: [0.0, 0.0, 0.0],
            tex_coord: [0.0, 0.0],
            color: [1.0, 1.0, 1.0, 1.0],
        }],
        indices: vec![0],
        texture: None,
        blend_mode: UIBlendMode::Alpha,
        scissor_rect: None,
        z_order: 0.0,
    }
}

#[test]
fn ui_draw_and_vertex_budgets_reject_a_flood_at_the_boundary() {
    crate::test_support::ensure_ambient_host();
    let mut buffers = UIFrameBuffers::default();
    let mut command = queued_command();
    command.vertices.clear();
    command.indices.clear();
    buffers
        .draw_commands
        .resize(UIRenderer::MAX_DRAW_COMMANDS_PER_FRAME - 1, command.clone());
    assert!(buffers.try_push_draw_command(command.clone()));
    assert!(!buffers.try_push_draw_command(command));
    assert_eq!(
        buffers.draw_commands.len(),
        UIRenderer::MAX_DRAW_COMMANDS_PER_FRAME
    );

    let max = UIRenderer::MAX_UI_VERTICES;
    assert!(UIRenderer::vertex_budget_allows(max - 1, 1));
    assert!(!UIRenderer::vertex_budget_allows(max, 1));
    assert!(!UIRenderer::vertex_budget_allows(usize::MAX, 1));
}

#[test]
fn overlay_frame_preserves_presentation_commands_and_resets_render_scratch() {
    crate::test_support::ensure_ambient_host();
    let mut buffers = UIFrameBuffers::default();
    buffers.draw_commands.push(queued_command());
    buffers.vertex_data.push(UIVertex {
        position: [1.0, 1.0, 0.0],
        tex_coord: [1.0, 1.0],
        color: [1.0, 1.0, 1.0, 1.0],
    });
    buffers.index_data.push(0);
    buffers.instance_data.push(UIInstance {
        transform: [[0.0; 4]; 4],
        color_modifier: [1.0, 1.0, 1.0, 1.0],
        texture_rect: [0.0, 0.0, 1.0, 1.0],
    });

    buffers.begin_overlay();

    assert!(buffers.open);
    assert_eq!(buffers.draw_commands.len(), 1);
    assert!(buffers.vertex_data.is_empty());
    assert!(buffers.index_data.is_empty());
    assert!(buffers.instance_data.is_empty());
}

#[test]
fn overlay_frame_discards_an_abandoned_open_frame() {
    crate::test_support::ensure_ambient_host();
    let mut buffers = UIFrameBuffers::default();
    buffers.begin_fresh();
    buffers.draw_commands.push(queued_command());

    buffers.begin_overlay();

    assert!(buffers.open);
    assert!(
        buffers.draw_commands.is_empty(),
        "an already-open frame is stale rather than new presentation work"
    );
}

#[test]
fn frame_end_closes_and_clears_every_buffer() {
    crate::test_support::ensure_ambient_host();
    let mut buffers = UIFrameBuffers::default();
    buffers.begin_fresh();
    buffers.draw_commands.push(queued_command());
    buffers.vertex_data.push(UIVertex {
        position: [1.0, 1.0, 0.0],
        tex_coord: [1.0, 1.0],
        color: [1.0, 1.0, 1.0, 1.0],
    });
    buffers.index_data.push(0);

    buffers.end();

    assert!(!buffers.open);
    assert!(buffers.draw_commands.is_empty());
    assert!(buffers.vertex_data.is_empty());
    assert!(buffers.index_data.is_empty());
    assert!(buffers.instance_data.is_empty());
}
