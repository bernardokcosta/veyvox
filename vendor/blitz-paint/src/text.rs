use anyrender::{AntiAliasing, PaintScene};
use blitz_dom::CopyStyleGetters;
use blitz_dom::{BaseDocument, NodeId, node::{TextBrush, TextLayout}};
use kurbo::{Affine, Rect};
use parley::{Affinity, Cursor, GlyphRun, Layout, Line, PositionedLayoutItem, Selection};
use peniko::Fill;
use std::sync::Arc;
use style::properties::ComputedValues;
use style::values::computed::BorderSideWidth;
use style::values::specified::BorderStyle;

use crate::color::{Color, ToColorColor as _};
use crate::text_decorations::{
    DecorationRunGeometry, DecorationStackEntry, LineDecoration, ResolvedDecoration,
    ResolvedTextShadow, WinAscentCache, draw_line_text_shadows, flush_line_decorations,
    resolve_decoration_entry,
};
use crate::{FONT_EMBOLDEN_ENABLED};

/// The part of an inline element that is on one line.
pub(crate) struct InlineFragment {
    pub(crate) node_id: NodeId,
    /// Around its text: as wide as the runs, as high as their fonts.
    pub(crate) rect: Rect,
    /// Whether the element begins here, and whether it ends here.
    pub(crate) is_first: bool,
    pub(crate) is_last: bool,
}

/// Whether the box of an inline element can be seen.
fn has_visible_box(doc: &BaseDocument, node_id: NodeId) -> bool {
    let Some(styles) = doc.get_node(node_id).and_then(|node| node.primary_styles()) else {
        return false;
    };
    let current_color = styles.clone_color();
    let background = styles.get_background().background_color.resolve_to_absolute(&current_color);
    background.as_srgb_color() != Color::TRANSPARENT
        || !styles.get_effects().box_shadow.0.is_empty()
        || border_widths(&styles) != taffy::Rect::zero()
}

/// How wide the border of an element is, which nothing is laid out for.
pub(crate) fn border_widths(styles: &ComputedValues) -> taffy::Rect<f32> {
    let border = styles.get_border();
    let width = |width: &BorderSideWidth, style: BorderStyle| {
        if style.none_or_hidden() {
            0.0
        } else {
            width.0.to_f32_px()
        }
    };
    taffy::Rect {
        left: width(&border.border_left_width, border.border_left_style),
        right: width(&border.border_right_width, border.border_right_style),
        top: width(&border.border_top_width, border.border_top_style),
        bottom: width(&border.border_bottom_width, border.border_bottom_style),
    }
}

/// The parts of the inline elements whose boxes can be seen, each one before those in it.
///
/// Each glyph run carries the node id of the innermost inline element it belongs to (via its
/// brush). The box of the inline root itself is painted separately, as a normal block box.
pub(crate) fn inline_fragments<'a>(
    lines: impl Iterator<Item = Line<'a, TextBrush>>,
    doc: &BaseDocument,
    inline_root_id: NodeId,
) -> Vec<InlineFragment> {
    let mut fragments: Vec<InlineFragment> = Vec::new();
    // The elements around the run before, from the outermost one, and their parts.
    let mut open: Vec<(NodeId, Option<usize>)> = Vec::new();
    let mut path = Vec::new();
    // Veyvox: a line with a block beside it is in a box of its own, which no element knows as
    // its parent. What is around that box is not part of the line.
    let root = doc.get_node(inline_root_id).filter(|root| root.is_anonymous());
    let around_root = root.and_then(|root| root.parent);
    for line in lines {
        open.clear();
        for item in line.items() {
            let PositionedLayoutItem::GlyphRun(glyph_run) = item else {
                continue;
            };
            path.clear();
            let mut next = Some(glyph_run.style().brush.id);
            while let Some(node_id) = next.filter(|id| *id != inline_root_id && Some(*id) != around_root) {
                path.push(node_id);
                next = doc.get_node(node_id).and_then(|node| node.parent);
            }
            path.reverse();
            let shared = open.iter().zip(&path).take_while(|((one, _), other)| one == *other);
            let shared = shared.count();
            open.truncate(shared);

            let metrics = glyph_run.run().font_metrics();
            let x = f64::from(glyph_run.offset());
            let baseline = f64::from(glyph_run.baseline());
            let rect = Rect::new(
                x,
                baseline - f64::from(metrics.ascent),
                x + f64::from(glyph_run.advance()),
                baseline + f64::from(metrics.descent),
            );
            for index in open.iter().filter_map(|(_, index)| *index) {
                fragments[index].rect = fragments[index].rect.union(rect);
            }
            for node_id in path[shared..].iter().copied() {
                let index = has_visible_box(doc, node_id).then(|| {
                    fragments.push(InlineFragment {
                        node_id,
                        rect,
                        is_first: true,
                        is_last: true,
                    });
                    fragments.len() - 1
                });
                open.push((node_id, index));
            }
        }
    }

    // An element that goes on over several lines begins on one of them and ends on another.
    let mut last: std::collections::HashMap<NodeId, usize> = std::collections::HashMap::new();
    for index in 0..fragments.len() {
        if let Some(before) = last.insert(fragments[index].node_id, index) {
            fragments[before].is_last = false;
            fragments[index].is_first = false;
        }
    }
    fragments
}

/// Per glyph run values recorded while walking a line, so the line can be painted in
/// passes (shadows beneath, then glyphs) without re-resolving styles.
pub(crate) struct RunRecord {
    pub(crate) fill_color: Color,
    pub(crate) shadows: Option<Arc<[ResolvedTextShadow]>>,
}

/// Reusable scratch storage for drawing text across all inline formatting contexts in a
/// document. The vectors are cleared between uses without releasing their allocations.
#[derive(Default)]
pub(crate) struct DrawTextContext {
    stack: Vec<DecorationStackEntry>,
    path_scratch: Vec<NodeId>,
    deco_boxes: Vec<LineDecoration>,
    run_records: Vec<RunRecord>,
    win_ascent_ratios: WinAscentCache,
}

#[derive(Clone, Copy)]
pub(crate) struct TextPaintOptions {
    pub scale: f64,
    pub brush_override: Option<Color>,
}

pub(crate) fn stroke_text<'a>(
    scene: &mut impl PaintScene,
    lines: impl Iterator<Item = Line<'a, TextBrush>>,
    doc: &BaseDocument,
    transform: Affine,
    options: TextPaintOptions,
    inline_root_id: NodeId,
    context: &mut DrawTextContext,
) {
    let TextPaintOptions {
        scale,
        brush_override,
    } = options;
    let DrawTextContext {
        stack,
        path_scratch,
        deco_boxes,
        run_records,
        win_ascent_ratios,
    } = context;
    stack.clear();
    path_scratch.clear();
    deco_boxes.clear();
    run_records.clear();

    // Persistent stack mirroring the ancestor path (inline root -> current run's
    // node) as we walk the runs. The `text-decoration-*` properties are *not*
    // inherited; instead a decoration set on an ancestor is propagated to the
    // descendant text it wraps. Rather than re-resolving styles for the whole
    // ancestor chain on every run, we cache each node's resolved values here and,
    // for each run, only resolve styles for the nodes newly descended into (popping
    // as we ascend). `path_scratch` is a reusable buffer for the run's node path.
    for line in lines {
        // Decorations accumulated for this line, keyed by decorating box, so each box is
        // painted once (spanning all its runs) using its own font — matching Firefox, which
        // draws one decoration per box rather than one stepped segment per differently-sized
        // run. Clearing preserves the allocation for the next line and inline context.
        deco_boxes.clear();
        run_records.clear();
        let mut line_has_shadows = false;
        // The underline of the text an input method is composing on this line, spanning its runs.
        let mut composing: Option<LineDecoration> = None;

        // Pass 1: resolve styles for every glyph run on the line (recording the values
        // needed to paint it) and accumulate decorations. Painting is deferred so text
        // shadows can be drawn beneath *all* of the line's text and decorations.
        for item in line.items() {
            let PositionedLayoutItem::GlyphRun(glyph_run) = item else {
                continue;
            };
            let run = glyph_run.run();
            let font = run.font();
            let font_size = run.font_size();
            let metrics = run.font_metrics();
            let style = glyph_run.style();

            let css_font_size = font_size as f64 / scale;

            // Reconcile the stack with this run's ancestor path. Build the path
            // (inline root -> run node), keep the shared prefix already on the stack,
            // pop the rest, and resolve styles only for the newly-descended nodes.
            path_scratch.clear();
            let mut walk_id = Some(style.brush.id);
            while let Some(node_id) = walk_id {
                path_scratch.push(node_id);
                if node_id == inline_root_id {
                    break;
                }
                walk_id = doc.get_node(node_id).and_then(|node| node.parent);
            }
            path_scratch.reverse();

            let shared = stack
                .iter()
                .zip(path_scratch.iter())
                .take_while(|(entry, node_id)| entry.node_id == **node_id)
                .count();
            stack.truncate(shared);
            for &node_id in &path_scratch[shared..] {
                let entry = resolve_decoration_entry(doc, node_id, stack.last(), scale);
                stack.push(entry);
            }

            // The glyph colour and `text-shadow` come from the run's own node (the stack
            // top): both inherit, so the innermost inline element already carries the
            // right values. Shadows are not part of a `background-clip: text` mask, so
            // they are dropped when the brush is overridden.
            let (fill_color, shadows) = stack
                .last()
                .map(|e| (e.fill_color, e.text_shadows.clone()))
                .unwrap_or((Color::BLACK, None));
            let fill_color = brush_override.unwrap_or(fill_color);
            let shadows = shadows.filter(|_| brush_override.is_none());
            line_has_shadows |= shadows.is_some();
            run_records.push(RunRecord {
                fill_color,
                shadows,
            });

            // Accumulate this run's contribution to each decorating box on its ancestor
            // path. The decoration is drawn once per box after the whole line has been
            // walked (see `flush_line_decorations`), so mixed font sizes within a box
            // produce a single straight line rather than one stepped segment per run.
            let geometry = DecorationRunGeometry {
                baseline: glyph_run.baseline(),
                ascent: metrics.ascent,
                descent: metrics.descent,
                underline_offset: metrics.underline_offset,
                underline_size: metrics.underline_size,
                strikethrough_size: metrics.strikethrough_size,
                font: font.clone(),
                font_size,
                css_font_size,
            };
            let run_node_id = style.brush.id;
            let run_x0 = glyph_run.offset() as f64;
            let run_x1 = run_x0 + glyph_run.advance() as f64;

            for entry in stack.iter() {
                if entry.decoration.is_none() {
                    continue;
                }
                let idx = match deco_boxes.iter().position(|d| d.node_id == entry.node_id) {
                    Some(idx) => idx,
                    None => {
                        deco_boxes.push(LineDecoration {
                            node_id: entry.node_id,
                            deco: entry.decoration.clone().unwrap(),
                            min_x: f64::INFINITY,
                            max_x: f64::NEG_INFINITY,
                            own: None,
                            first: None,
                        });
                        deco_boxes.len() - 1
                    }
                };
                let acc = &mut deco_boxes[idx];
                acc.min_x = acc.min_x.min(run_x0);
                acc.max_x = acc.max_x.max(run_x1);
                if acc.first.is_none() {
                    acc.first = Some(geometry.clone());
                }
                // A run whose innermost node is the box itself is the box's own text, so
                // its font is the one Firefox positions and sizes the decoration with.
                if entry.node_id == run_node_id {
                    acc.own = Some(geometry.clone());
                }
            }

            // A text input's editor underlines the text an input method is composing.
            if style.underline.is_some() {
                let acc = composing.get_or_insert_with(|| LineDecoration {
                    node_id: run_node_id,
                    deco: ResolvedDecoration::composition_underline(fill_color),
                    min_x: f64::INFINITY,
                    max_x: f64::NEG_INFINITY,
                    own: None,
                    first: None,
                });
                acc.min_x = acc.min_x.min(run_x0);
                acc.max_x = acc.max_x.max(run_x1);
                acc.first.get_or_insert(geometry);
            }
        }

        // Pass 2: text shadows, beneath all of the line's text and decorations.
        if line_has_shadows {
            draw_line_text_shadows(
                scene,
                &line,
                run_records,
                deco_boxes,
                win_ascent_ratios,
                transform,
                options,
                inline_root_id,
            );
        }

        // Pass 3: the glyphs themselves.
        for (glyph_run, record) in glyph_runs(&line).zip(run_records.iter()) {
            draw_glyph_run(scene, &glyph_run, record.fill_color, transform);
        }

        // Pass 4: decorations, on top of the glyphs.
        flush_line_decorations(
            scene,
            transform,
            options,
            deco_boxes,
            win_ascent_ratios,
            inline_root_id,
            line.metrics().baseline,
            None,
        );
        if let Some(composing) = composing {
            flush_line_decorations(
                scene,
                transform,
                options,
                std::slice::from_ref(&composing),
                win_ascent_ratios,
                inline_root_id,
                line.metrics().baseline,
                None,
            );
        }
    }
}

/// Draws text whose lines end in an ellipsis where they do not fit into `width` device pixels.
#[allow(clippy::too_many_arguments)]
pub(crate) fn stroke_text_with_ellipsis(
    scene: &mut impl PaintScene,
    text: &TextLayout,
    width: f32,
    doc: &BaseDocument,
    transform: Affine,
    options: TextPaintOptions,
    inline_root_id: NodeId,
    context: &mut DrawTextContext,
) {
    for line in text.layout.lines() {
        let baseline = f64::from(line.metrics().baseline);
        let start = text.ellipsis_start(&line, width).map(f64::from);
        if let Some(start) = start {
            // Accents and tails may be higher or lower than the line; only the end is cut.
            let kept = Rect::new(-CLIP_FAR, -CLIP_FAR, start, CLIP_FAR);
            scene.push_clip_layer(Fill::NonZero, transform, &kept);
        }
        stroke_text(
            scene,
            std::iter::once(line),
            doc,
            transform,
            options,
            inline_root_id,
            context,
        );

        let (Some(start), Some(ellipsis)) = (start, &text.ellipsis) else {
            continue;
        };
        scene.pop_layer();
        if let Some(own) = ellipsis.lines().next() {
            let down = baseline - f64::from(own.metrics().baseline);
            stroke_text(
                scene,
                ellipsis.lines(),
                doc,
                transform * Affine::translate((start, down)),
                options,
                inline_root_id,
                context,
            );
        }
    }
}

/// Further than anything in a window.
const CLIP_FAR: f64 = 1e5;

/// The glyph runs of a line, in order (matching the order of the recorded `RunRecord`s).
pub(crate) fn glyph_runs<'a, 'b>(
    line: &'b Line<'a, TextBrush>,
) -> impl Iterator<Item = GlyphRun<'a, TextBrush>> + 'b {
    line.items().filter_map(|item| match item {
        PositionedLayoutItem::GlyphRun(glyph_run) => Some(glyph_run),
        PositionedLayoutItem::InlineBox(_) => None,
    })
}

/// Draw a glyph run's glyphs in a single colour.
pub(crate) fn draw_glyph_run(
    scene: &mut impl PaintScene,
    glyph_run: &GlyphRun<'_, TextBrush>,
    color: Color,
    transform: Affine,
) {
    let run = glyph_run.run();
    let font_size = run.font_size();
    // Zero-size text is invisible, but hinting can give its glyphs ink. Fully
    // transparent text is skipped too: backends draw color (emoji) glyphs opaque.
    if font_size <= 0.0 || color.components[3] <= 0.0 {
        return;
    }
    let glyph_xform = run
        .synthesis()
        .skew()
        .map(|angle| Affine::skew(-angle.to_radians().tan() as f64, 0.0));

    let embolden = if FONT_EMBOLDEN_ENABLED {
        font_embolden(font_size as f64, color, transform)
    } else {
        kurbo::Vec2::default()
    };

    let normalized_coords: &[i16] = bytemuck::cast_slice(run.normalized_coords());
    scene.draw_glyphs(
        run.font(),
        font_size,
        !FONT_EMBOLDEN_ENABLED,
        normalized_coords,
        embolden,
        Fill::NonZero,
        &anyrender::Paint::from(color),
        1.0,
        transform,
        glyph_xform,
        glyph_run.positioned_glyphs().map(|glyph| anyrender::Glyph {
            id: glyph.id as _,
            x: glyph.x,
            y: glyph.y,
        }),
        AntiAliasing::Enabled,
    );
}

/// The layout-space box covered by a glyph run: its advance horizontally and the font's
/// ascent/descent vertically.
pub(crate) fn glyph_run_rect(glyph_run: &GlyphRun<'_, TextBrush>) -> Rect {
    let metrics = glyph_run.run().font_metrics();
    let x0 = glyph_run.offset() as f64;
    let x1 = x0 + glyph_run.advance() as f64;
    let baseline = glyph_run.baseline() as f64;
    let y0 = baseline - metrics.ascent as f64;
    let y1 = baseline + metrics.descent as f64;
    Rect::new(x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1))
}

/// Draw selection highlight rectangles for the given byte range in a layout.
/// Uses Parley's Selection type for accurate geometry calculation.
pub(crate) fn draw_text_selection(
    scene: &mut impl PaintScene,
    layout: &Layout<TextBrush>,
    transform: Affine,
    color: Color,
    selection_start: usize,
    selection_end: usize,
) {
    let anchor = Cursor::from_byte_index(layout, selection_start, Affinity::Downstream);
    let focus = Cursor::from_byte_index(layout, selection_end, Affinity::Downstream);
    let selection = Selection::new(anchor, focus);

    selection.geometry_with(layout, |rect, _line_idx| {
        let rect = kurbo::Rect::new(rect.x0, rect.y0, rect.x1, rect.y1);
        scene.fill(
            Fill::NonZero,
            transform,
            color,
            None,
            &rect,
            AntiAliasing::Enabled,
        );
    });
}

/// Approximates macOS font smoothing (stem dilation). CoreGraphics dilates each side by an amount
/// in device pixels that grows with the device ppem up to 0.3px (fitted to Safari's ink at 9-72px
/// and 1x-3x scale), and keeps dilating at large sizes, so there is no ppem cutoff. glifo applies
/// the embolden in user units, so the device amounts are divided by the transform's scale.
fn font_embolden(font_size: f64, color: Color, transform: Affine) -> kurbo::Vec2 {
    const MAX_DEVICE_EMBOLDEN: f64 = 0.3;
    let [a, b, c, d, _, _] = transform.as_coeffs();
    let (scale_x, scale_y) = (a.hypot(b), c.hypot(d));
    let device_ppem = font_size * (a * d - b * c).abs().sqrt();
    if scale_x == 0.0 || scale_y == 0.0 || !device_ppem.is_finite() {
        return kurbo::Vec2::default();
    }
    let fs = device_ppem * embolden_scale(color);
    kurbo::Vec2::new(
        (0.0121 * fs).min(MAX_DEVICE_EMBOLDEN) / scale_x,
        (0.015125 * fs).min(MAX_DEVICE_EMBOLDEN) / scale_y,
    )
}

/// Scales Pathfinder's stem-darkening factors by the text's relative luminance. CoreText
/// dilates light text more than dark text; the points are fitted to Safari's ink for text
/// colours from black to white on black and white backgrounds.
fn embolden_scale(color: Color) -> f64 {
    const POINTS: [(f64, f64); 4] = [(0.1, 0.5), (0.125, 0.72), (0.35, 0.72), (1.0, 1.3)];
    let lum = color.discard_alpha().relative_luminance() as f64;
    let mut prev = POINTS[0];
    if lum <= prev.0 {
        return prev.1;
    }
    for point in &POINTS[1..] {
        if lum <= point.0 {
            return prev.1 + (point.1 - prev.1) * (lum - prev.0) / (point.0 - prev.0);
        }
        prev = *point;
    }
    prev.1
}

#[cfg(test)]
mod inline_box_tests {
    use anyrender::{Scene, recording::RenderCommand};
    use blitz_dom::{BaseDocument, DocumentConfig, qual_name};
    use blitz_traits::shell::{ColorScheme, Viewport};

    /// Paints `one two three` in a block of that width, with a style for `two three`.
    fn paint(width: &str, style: &[(&str, &str)]) -> Vec<RenderCommand> {
        let mut doc = BaseDocument::new(DocumentConfig {
            viewport: Some(Viewport::new(800, 300, 1.0, ColorScheme::Light)),
            ..Default::default()
        });
        let root = doc.root_node().id;
        let mut mutator = doc.mutate();
        let html = mutator.create_element(qual_name!("html"), vec![]);
        let block = mutator.create_element(qual_name!("div"), vec![]);
        let span = mutator.create_element(qual_name!("span"), vec![]);
        mutator.set_style_property(html, "display", "block");
        mutator.set_style_property(block, "display", "block");
        mutator.set_style_property(block, "width", width);
        for (name, value) in style {
            mutator.set_style_property(span, name, value);
        }
        let before = mutator.create_text_node("one ");
        let inside = mutator.create_text_node("two three");
        mutator.append_children(span, &[inside]);
        mutator.append_children(block, &[before, span]);
        mutator.append_children(html, &[block]);
        mutator.append_children(root, &[html]);
        drop(mutator);
        doc.resolve(0.0);

        let mut scene = Scene::new();
        crate::paint_scene(&mut scene, &mut doc, 1.0, 800, 300, 0, 0);
        scene.commands
    }

    /// The places that are filled with red.
    fn red(commands: &[RenderCommand]) -> Vec<kurbo::Rect> {
        use kurbo::Shape as _;
        let red = anyrender::Paint::Solid(peniko::color::palette::css::RED);
        let fills = commands.iter().filter_map(|command| match command {
            RenderCommand::Fill(fill) if fill.brush == red => {
                Some(fill.transform.transform_rect_bbox(fill.shape.bounding_box()))
            }
            _ => None,
        });
        fills.collect()
    }

    /// Veyvox: what is around a line of text was painted again as a box of that line, if the
    /// line has a block beside it and so no element of its own.
    #[test]
    fn what_is_around_a_line_is_no_part_of_it() {
        let mut doc = BaseDocument::new(DocumentConfig {
            viewport: Some(Viewport::new(800, 300, 1.0, ColorScheme::Light)),
            ..Default::default()
        });
        let root = doc.root_node().id;
        let mut mutator = doc.mutate();
        let html = mutator.create_element(qual_name!("html"), vec![]);
        let around = mutator.create_element(qual_name!("div"), vec![]);
        let inside = mutator.create_element(qual_name!("div"), vec![]);
        let span = mutator.create_element(qual_name!("span"), vec![]);
        let beside = mutator.create_element(qual_name!("div"), vec![]);
        for block in [html, around, inside, beside] {
            mutator.set_style_property(block, "display", "block");
        }
        mutator.set_style_property(around, "width", "400px");
        mutator.set_style_property(around, "background-color", "red");
        mutator.set_style_property(span, "background-color", "blue");
        let text = mutator.create_text_node("one");
        mutator.append_children(span, &[text]);
        mutator.append_children(inside, &[span, beside]);
        mutator.append_children(around, &[inside]);
        mutator.append_children(html, &[around]);
        mutator.append_children(root, &[html]);
        drop(mutator);
        doc.resolve(0.0);

        let mut scene = Scene::new();
        crate::paint_scene(&mut scene, &mut doc, 1.0, 800, 300, 0, 0);

        assert_eq!(red(&scene.commands).len(), 1);
        let blue = anyrender::Paint::Solid(peniko::color::palette::css::BLUE);
        let is_blue = |it: &&RenderCommand| matches!(it, RenderCommand::Fill(fill) if fill.brush == blue);
        assert_eq!(scene.commands.iter().filter(is_blue).count(), 1);
    }

    #[test]
    fn an_inline_box_is_as_wide_as_its_text() {
        let plain = red(&paint("700px", &[("background-color", "red")]));
        assert_eq!(plain.len(), 1);
        // Without room for it, padding would lie over what is beside the element.
        let padded = [("background-color", "red"), ("padding-right", "8px")];
        assert_eq!(red(&paint("700px", &padded)), plain);
    }

    #[test]
    fn an_inline_box_takes_the_room_that_a_negative_margin_gives_back() {
        let plain = red(&paint("700px", &[("background-color", "red")]))[0];
        let wider = [
            ("background-color", "red"),
            ("padding-right", "8px"),
            ("margin-right", "-8px"),
        ];
        let wider = red(&paint("700px", &wider))[0];
        assert!((wider.x1 - plain.x1 - 8.0).abs() < 0.01);
        assert!((wider.x0 - plain.x0).abs() < 0.01);
    }

    #[test]
    fn an_inline_box_on_two_lines_is_cut_where_they_end() {
        let is_clip = |command: &&RenderCommand| matches!(command, RenderCommand::PushClipLayer(_));
        let style = [("background-color", "red"), ("border-radius", "4px")];
        let one = paint("700px", &style);
        let two = paint("60px", &style);
        assert_eq!(red(&one).len(), 1);
        assert_eq!(red(&two).len(), 2);
        let clips = |commands: &[RenderCommand]| commands.iter().filter(is_clip).count();
        assert_eq!(clips(&two), clips(&one) + 2);
    }

    #[test]
    fn an_inline_box_has_shadows_and_borders() {
        let is_shadow = |command: &RenderCommand| matches!(command, RenderCommand::BoxShadow(_));
        let shadow = [("box-shadow", "inset 0 0 0 1px red")];
        assert!(paint("700px", &shadow).iter().any(is_shadow));

        let is_line = |command: &RenderCommand| matches!(command, RenderCommand::Stroke(_));
        let border = [("border", "1px solid red")];
        assert!(paint("700px", &border).iter().any(is_line));
        assert!(!paint("700px", &[]).iter().any(is_line));
    }
}
