//! Draws a laid-out Ishikawa (fishbone) diagram onto [`Canvas`] (REQ-246).

use super::Diagram;
use super::layout::{self, PADDING, PlacedCause, PlacedRib};
use crate::map::Map;
use crate::svg::{Align, Canvas, Given, Layer, Stroke};

/// Draws `diagram` to an SVG string and its interactive source [`Map`].
pub fn draw(diagram: &Diagram) -> (String, Map) {
    let look = &diagram.look;
    let mut canvas = Canvas::new(&look.font_name, false);
    canvas.sketch(look.sketch);
    let laid = layout::lay(diagram, canvas.family());

    canvas.whole();
    let mut given = Given::default();

    // 1. Central horizontal spine and arrowhead pointing into the Fish Head.
    let spine_stroke = Stroke::new(look.spine, 2.2);
    let arrow_w = (look.size * 0.72).clamp(8.0, 14.0);
    let arrow_h = (look.size * 0.44).clamp(5.0, 9.0);
    let tip_x = laid.head_rect.x;
    let shaft_end = (tip_x - arrow_w * 0.75).max(laid.spine_left);
    canvas.line(
        Layer::Lifelines,
        (laid.spine_left, 0.0),
        (shaft_end, 0.0),
        spine_stroke,
    );
    canvas.polygon(
        Layer::Lifelines,
        &[
            (tip_x, 0.0),
            (tip_x - arrow_w, -arrow_h),
            (tip_x - arrow_w, arrow_h),
        ],
        Some(look.spine),
        None,
    );

    // 2. Primary category ribs and their causes/sub-causes.
    let bone_stroke = Stroke::new(look.spine, 1.8);
    let twig_stroke = Stroke::new(look.twig, 1.25);
    let cat_border = Stroke::new(look.cat_border, 1.5);
    for rib in &laid.ribs {
        draw_rib(
            &mut canvas,
            &mut given,
            rib,
            bone_stroke,
            cat_border,
            look.cat_fill,
        );
        for cause in &rib.causes {
            draw_cause(&mut canvas, &mut given, cause, twig_stroke);
        }
    }

    // 3. Fish Head (root effect) box.
    let effect_part = given.unique(crate::svg::element(
        "effect",
        crate::svg::first_line(&diagram.root.text),
    ));
    let head_border = Stroke::new(look.head_border, 2.0);
    canvas.id_on(&effect_part, Layer::Front);
    canvas.part_at(&effect_part, Some(diagram.root.line), |canvas| {
        let r = laid.head_rect;
        canvas.rect(
            Layer::Frames,
            (r.x, r.y, r.w, r.h),
            8.0,
            Some(look.head_fill),
            Some(head_border),
        );
        canvas.shape_of(diagram.root.line, (r.x, r.y, r.w, r.h));
        let tx = r.x + r.w * 0.5;
        let ty = r.y + (r.h - laid.head_block.height) * 0.5;
        canvas.text(Layer::Front, &laid.head_block, (tx, ty), Align::Center);
    });

    // 4. Optional front-matter title.
    if let Some((ref block, cx, ty, line)) = laid.title {
        canvas.part_at(crate::TITLE_PART, Some(line), |canvas| {
            canvas.text(Layer::Front, block, (cx, ty), Align::Center);
        });
    }

    canvas.include(laid.min_x, laid.min_y);
    canvas.include(laid.max_x, laid.max_y);
    let map = canvas.place(Map::default(), PADDING);
    (canvas.finish(PADDING, look.page), map)
}

fn draw_rib(
    canvas: &mut Canvas,
    given: &mut Given,
    rib: &PlacedRib,
    bone_stroke: Stroke,
    cat_border: Stroke,
    cat_fill: crate::color::Color,
) {
    let part = given.unique(crate::svg::element(
        "category",
        crate::svg::first_line(&rib.name),
    ));
    canvas.id_on(&part, Layer::Front);
    canvas.part_at(&part, Some(rib.line), |canvas| {
        canvas.line(Layer::Lifelines, (rib.spine_x, 0.0), rib.tip, bone_stroke);
        let r = rib.header_rect;
        canvas.rect(
            Layer::Frames,
            (r.x, r.y, r.w, r.h),
            5.0,
            Some(cat_fill),
            Some(cat_border),
        );
        canvas.shape_of(rib.line, (r.x, r.y, r.w, r.h));
        let tx = r.x + r.w * 0.5;
        let ty = r.y + (r.h - rib.header_block.height) * 0.5;
        canvas.text(Layer::Front, &rib.header_block, (tx, ty), Align::Center);
    });
}

fn draw_cause(canvas: &mut Canvas, given: &mut Given, cause: &PlacedCause, stroke: Stroke) {
    let part = given.unique(crate::svg::element(
        "cause",
        crate::svg::first_line(&cause.text),
    ));
    canvas.id_on(&part, Layer::Front);
    canvas.part_at(&part, Some(cause.line), |canvas| {
        for seg in &cause.segments {
            canvas.line(Layer::Lifelines, seg.from, seg.to, stroke);
        }
        canvas.text(
            Layer::Front,
            &cause.block,
            (cause.rect.right(), cause.rect.y),
            Align::Right,
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ishikawa::from_mermaid;
    use crate::ishikawa::layout::{Rect, lay};
    use crate::text::Family;

    fn rects_overlap(a: Rect, b: Rect) -> bool {
        a.x < b.right() && b.x < a.right() && a.y < b.bottom() && b.y < a.bottom()
    }

    /// REQ-246 (mermaid-js/mermaid#9578): long cause and nested sub-cause
    /// labels across multiple top and bottom categories must never overlap
    /// one another, any category box, or the fish head.
    #[test]
    fn req_246_long_causes_and_nested_sub_causes_never_overlap() {
        let src = "\
ishikawa-beta
High P99 API Checkout Latency
    Infrastructure
        Underpowered database instances during flash sales and peak traffic
            CPU throttling under sustained burst load from batch workers
                Unbounded background cron job spawning simultaneous queries
            Insufficient connection pool size causing request queueing
        Missing edge CDN caching for static storefront responses
    Codebase
        Unindexed N+1 queries inside order history serialization loop
            ORM lazy loading triggered per line item in JSON serializer
        Synchronous third-party payment webhook retries blocking worker threads
    Process
        Performance regression tests omitted from continuous integration pipeline
        Lack of alerting on slow database query plans before release
    Observability
        Missing distributed trace spans across checkout and inventory services
        Log sampling drops slow tail requests during high volume spikes
";
        let diagram = from_mermaid(src).unwrap();
        let laid = lay(&diagram, Family::Inter);

        // Collect every text/box rectangle (fish head + all category headers + all causes).
        let mut boxes: Vec<(String, Rect)> = Vec::new();
        boxes.push((format!("head:{}", diagram.root.text), laid.head_rect));
        for rib in &laid.ribs {
            boxes.push((format!("cat:{}", rib.name), rib.header_rect));
            for cause in &rib.causes {
                boxes.push((format!("cause:{}", cause.text), cause.rect));
            }
        }
        assert_eq!(boxes.len(), 17, "expected all 17 nodes laid out");

        // Assert zero pairwise overlaps across every single box/label in the diagram.
        for i in 0..boxes.len() {
            for j in (i + 1)..boxes.len() {
                assert!(
                    !rects_overlap(boxes[i].1, boxes[j].1),
                    "overlap between `{}` ({:?}) and `{}` ({:?})",
                    boxes[i].0,
                    boxes[i].1,
                    boxes[j].0,
                    boxes[j].1
                );
            }
        }

        // Also assert every cause stays strictly to the left of its own diagonal bone.
        for rib in &laid.ribs {
            for cause in &rib.causes {
                let d_far = cause.rect.y.abs().max(cause.rect.bottom().abs());
                let bone_leftmost = rib.spine_x - d_far * 0.577_350_27;
                assert!(
                    cause.rect.right() < bone_leftmost,
                    "cause `{}` right edge {} crosses diagonal bone {}",
                    cause.text,
                    cause.rect.right(),
                    bone_leftmost
                );
            }
        }

        // Draw SVG and confirm every node text and source line is present.
        let (svg, map) = draw(&diagram);
        assert!(svg.contains("<svg"), "{svg}");
        assert!(svg.contains("High P99 API"), "{svg}");
        assert!(svg.contains("Infrastructure"), "{svg}");
        assert!(svg.contains("Observability"), "{svg}");
        assert!(svg.contains("data-source-line=\"1\""), "{svg}");
        assert_eq!(map.tied.len(), 17, "every node tied to its source line");
    }

    #[test]
    fn handles_effect_only_and_empty_categories() {
        let only_root = from_mermaid("ishikawa\nUnplanned Downtime\n").unwrap();
        let (svg, map) = draw(&only_root);
        assert!(svg.contains("Unplanned Downtime"), "{svg}");
        assert_eq!(map.tied.len(), 1);

        let empty_cats = from_mermaid("ishikawa\nDefect\n  Machine\n  Method\n").unwrap();
        let (svg, map) = draw(&empty_cats);
        assert!(svg.contains("Machine") && svg.contains("Method"), "{svg}");
        assert_eq!(map.tied.len(), 3);
    }
}
