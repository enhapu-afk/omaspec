//! Fishbone geometry and guaranteed non-overlapping 2D layout for Ishikawa
//! diagrams (REQ-246).
//!
//! Primary categories alternate above (`side = -1`) and below (`side = +1`)
//! the central horizontal spine, angled at 60 degrees leftward. Every cause
//! and nested sub-cause is wrapped and measured first; each rib's internal
//! vertical bands are strictly disjoint, and consecutive ribs on the same
//! side are placed with an exact 2D clearance check against all preceding
//! ribs (diagonal bones, category headers, and cause text boxes) so long
//! causes never overlap (avoiding mermaid-js/mermaid#9578).

use super::{Diagram, Look, Node};
use crate::text::{self, Block, Family, Font, Style};

/// `cot(60°)`: horizontal leftward shift per unit vertical distance from spine.
const COT_ANGLE: f32 = 0.577_350_27;

/// Canvas outer padding in pixels.
pub(crate) const PADDING: f32 = 18.0;

/// A placed rectangle `(x, y, w, h)` in diagram coordinates (`y = 0` is the spine).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn right(self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(self) -> f32 {
        self.y + self.h
    }
}

/// A straight connector segment inside a rib (in final diagram coordinates).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Segment {
    pub from: (f32, f32),
    pub to: (f32, f32),
}

/// A placed cause or nested sub-cause inside a rib.
pub(crate) struct PlacedCause {
    pub text: String,
    pub line: usize,
    pub block: Block,
    /// Top-left corner of the text block in final diagram coordinates.
    pub rect: Rect,
    /// Horizontal/vertical connector segments belonging to this cause's line.
    pub segments: Vec<Segment>,
}

/// A placed primary cause category (one diagonal rib off the central spine).
pub(crate) struct PlacedRib {
    pub name: String,
    pub line: usize,
    /// `-1.0` above the spine, `+1.0` below the spine.
    pub side: f32,
    /// Attachment point on the central spine (`y = 0.0`).
    pub spine_x: f32,
    /// Outer tip of the diagonal bone where the category box attaches.
    pub tip: (f32, f32),
    /// Category header box.
    pub header_rect: Rect,
    pub header_block: Block,
    /// All causes and nested sub-causes on this rib in pre-order.
    pub causes: Vec<PlacedCause>,
}

/// Full laid-out Ishikawa diagram ready to paint.
pub(crate) struct Laid {
    pub title: Option<(Block, f32, f32, usize)>,
    pub spine_left: f32,
    pub head_rect: Rect,
    pub head_block: Block,
    pub ribs: Vec<PlacedRib>,
    pub min_x: f32,
    pub max_x: f32,
    pub min_y: f32,
    pub max_y: f32,
}

struct Metrics {
    max_head_w: f32,
    max_cat_w: f32,
    max_cause_w: f32,
    head_pad_x: f32,
    head_pad_y: f32,
    cat_pad_x: f32,
    cat_pad_y: f32,
    spine_clear: f32,
    head_clear: f32,
    min_rib_h: f32,
    cause_gap: f32,
    sub_gap: f32,
    twig_len: f32,
    label_gap: f32,
    stem_gap: f32,
    nest_step: f32,
    child_twig: f32,
    rib_gap: f32,
    cat_gap: f32,
    min_rib_step: f32,
    head_gap: f32,
    tail_ext: f32,
    pad_y: f32,
    title_gap: f32,
    stagger: f32,
}

impl Metrics {
    fn for_look(look: &Look) -> Self {
        let s = (look.size / 14.0).clamp(0.65, 2.5);
        Self {
            max_head_w: 220.0 * s,
            max_cat_w: 190.0 * s,
            max_cause_w: 210.0 * s,
            head_pad_x: 16.0 * s,
            head_pad_y: 11.0 * s,
            cat_pad_x: 12.0 * s,
            cat_pad_y: 7.0 * s,
            spine_clear: 18.0 * s,
            head_clear: 16.0 * s,
            min_rib_h: 84.0 * s,
            cause_gap: 12.0 * s,
            sub_gap: 7.0 * s,
            twig_len: 18.0 * s,
            label_gap: 6.0 * s,
            stem_gap: 14.0 * s,
            nest_step: 16.0 * s,
            child_twig: 12.0 * s,
            rib_gap: 28.0 * s,
            cat_gap: 18.0 * s,
            min_rib_step: 68.0 * s,
            head_gap: 36.0 * s,
            tail_ext: 28.0 * s,
            pad_y: 6.0 * s,
            title_gap: 18.0 * s,
            stagger: 24.0 * s,
        }
    }
}

/// Measured tree node before coordinate assignment.
struct MeasuredNode {
    text: String,
    line: usize,
    block: Block,
    children: Vec<MeasuredNode>,
    /// Total height required by this node and all its descendants.
    subtree_h: f32,
}

/// Measures a cause subtree (depth >= 2).
fn measure_cause(
    node: &Node,
    depth: usize,
    look: &Look,
    family: Family,
    m: &Metrics,
) -> MeasuredNode {
    let font_size = if depth <= 2 {
        (look.size * 0.93).max(8.0)
    } else {
        (look.size * 0.87).max(8.0)
    };
    let font = Font::new(font_size, look.ink);
    let block =
        wrap_plain(&node.text, font, family, m.max_cause_w).written_at(node.line, Some(node.byte));
    let children: Vec<MeasuredNode> = node
        .children
        .iter()
        .map(|c| measure_cause(c, depth + 1, look, family, m))
        .collect();
    let mut subtree_h = block.height;
    for child in &children {
        subtree_h += m.sub_gap + child.subtree_h;
    }
    MeasuredNode {
        text: node.text.clone(),
        line: node.line,
        block,
        children,
        subtree_h,
    }
}

/// A rib with all internal coordinates relative to `spine_x = 0.0`.
struct RelRib {
    name: String,
    line: usize,
    side: f32,
    tip: (f32, f32),
    header_rect: Rect,
    header_block: Block,
    causes: Vec<PlacedCause>,
}

/// Lays out `diagram` in `family` font metrics with zero overlapping labels.
pub(crate) fn lay(diagram: &Diagram, family: Family) -> Laid {
    let look = &diagram.look;
    let m = Metrics::for_look(look);

    // Measure the Fish Head (root effect).
    let head_font = Font::new((look.size * 1.08).max(9.0), look.head_text).bold();
    let head_block = wrap_plain(&diagram.root.text, head_font, family, m.max_head_w)
        .written_at(diagram.root.line, Some(diagram.root.byte));
    let head_w = (head_block.width + 2.0 * m.head_pad_x).max(80.0);
    let head_h = (head_block.height + 2.0 * m.head_pad_y).max(38.0);

    // Partition primary categories into Top (even indices) and Bottom (odd indices).
    let cat_font = Font::new(look.size, look.cat_text).bold();
    let mut top_cats = Vec::new();
    let mut bot_cats = Vec::new();
    for (idx, cat) in diagram.root.children.iter().enumerate() {
        let header_block = wrap_plain(&cat.text, cat_font, family, m.max_cat_w)
            .written_at(cat.line, Some(cat.byte));
        let causes: Vec<MeasuredNode> = cat
            .children
            .iter()
            .map(|c| measure_cause(c, 2, look, family, &m))
            .collect();
        let content_h = causes_height(&causes, m.cause_gap);
        let needed_h = if causes.is_empty() {
            m.min_rib_h
        } else {
            (m.spine_clear + content_h + m.head_clear).max(m.min_rib_h)
        };
        let entry = (
            cat.text.clone(),
            cat.line,
            header_block,
            causes,
            content_h,
            needed_h,
        );
        if idx % 2 == 0 {
            top_cats.push(entry);
        } else {
            bot_cats.push(entry);
        }
    }

    let top_rib_h = top_cats.iter().map(|e| e.5).fold(0.0f32, f32::max);
    let bot_rib_h = bot_cats.iter().map(|e| e.5).fold(0.0f32, f32::max);

    let top_rel: Vec<RelRib> = top_cats
        .into_iter()
        .map(|(name, line, hb, causes, content_h, _)| {
            build_rel_rib(name, line, -1.0, top_rib_h, hb, causes, content_h, &m)
        })
        .collect();
    let bot_rel: Vec<RelRib> = bot_cats
        .into_iter()
        .map(|(name, line, hb, causes, content_h, _)| {
            build_rel_rib(name, line, 1.0, bot_rib_h, hb, causes, content_h, &m)
        })
        .collect();

    let mut top_placed = place_side(top_rel, &m);
    let mut bot_placed = place_side(bot_rel, &m);

    // Align the narrower side toward the fish head, staggering bottom slightly
    // left if its rightmost spine attachment would meet a top attachment head-on.
    if !top_placed.is_empty() && !bot_placed.is_empty() {
        let top_right = side_right(&top_placed);
        let bot_right = side_right(&bot_placed);
        let delta = top_right - bot_right;
        if delta > 0.0 {
            shift_side(&mut bot_placed, delta);
        } else if delta < 0.0 {
            shift_side(&mut top_placed, -delta);
        }
        // Subtle stagger if any bottom bone meets the spine right opposite a top bone.
        let coincides = bot_placed.iter().any(|b| {
            top_placed
                .iter()
                .any(|t| (b.spine_x - t.spine_x).abs() < m.stagger * 0.5)
        });
        if coincides {
            shift_side(&mut bot_placed, -m.stagger);
        }
    }

    let mut ribs = Vec::with_capacity(top_placed.len() + bot_placed.len());
    ribs.extend(top_placed);
    ribs.extend(bot_placed);

    // Position the Fish Head strictly to the right of every rib element.
    let head_x = if ribs.is_empty() {
        80.0
    } else {
        side_right(&ribs) + m.head_gap
    };
    let head_rect = Rect {
        x: head_x,
        y: -head_h * 0.5,
        w: head_w,
        h: head_h,
    };

    // Spine tail starts neatly to the left of the leftmost rib attachment or content.
    let min_x = ribs.iter().fold(0.0f32, |acc, r| acc.min(rib_left(r)));
    let min_attach = ribs.iter().map(|r| r.spine_x).fold(f32::INFINITY, f32::min);
    let spine_left = if ribs.is_empty() {
        0.0
    } else {
        min_x.min(min_attach - m.tail_ext)
    };

    let max_x = head_rect.right();
    let mut min_y = head_rect.y;
    let mut max_y = head_rect.bottom();
    for rib in &ribs {
        min_y = min_y.min(rib.header_rect.y);
        max_y = max_y.max(rib.header_rect.bottom());
        for c in &rib.causes {
            min_y = min_y.min(c.rect.y);
            max_y = max_y.max(c.rect.bottom());
        }
    }

    // Optional front-matter title centered above the entire diagram.
    let title = diagram.title.as_ref().map(|t| {
        let tfont = Font::new(look.title_size, look.ink).bold();
        let block = wrap_plain(&t.value, tfont, family, (max_x - spine_left).max(320.0))
            .written_at(t.line, t.col);
        let ty = min_y - m.title_gap - block.height;
        min_y = ty;
        let cx = (spine_left.min(min_x) + max_x) * 0.5;
        (block, cx, ty, t.line)
    });

    Laid {
        title,
        spine_left,
        head_rect,
        head_block,
        ribs,
        min_x: spine_left.min(min_x),
        max_x,
        min_y,
        max_y,
    }
}

fn causes_height(causes: &[MeasuredNode], gap: f32) -> f32 {
    if causes.is_empty() {
        return 0.0;
    }
    let sum: f32 = causes.iter().map(|c| c.subtree_h).sum();
    sum + gap * (causes.len() - 1) as f32
}

/// Builds a single rib with all coordinates relative to `spine_x = 0.0`.
#[allow(clippy::too_many_arguments)]
fn build_rel_rib(
    name: String,
    line: usize,
    side: f32,
    rib_h: f32,
    header_block: Block,
    causes: Vec<MeasuredNode>,
    content_h: f32,
    m: &Metrics,
) -> RelRib {
    let tip_x = -rib_h * COT_ANGLE;
    let tip_y = side * rib_h;
    let cat_w = (header_block.width + 2.0 * m.cat_pad_x).max(60.0);
    let cat_h = (header_block.height + 2.0 * m.cat_pad_y).max(28.0);
    let header_y = if side < 0.0 { tip_y - cat_h } else { tip_y };
    let header_rect = Rect {
        x: tip_x - cat_w * 0.5,
        y: header_y,
        w: cat_w,
        h: cat_h,
    };

    let avail_h = (rib_h - m.spine_clear - m.head_clear).max(content_h);
    let mut cur_y = if side < 0.0 {
        -rib_h + m.head_clear + (avail_h - content_h) * 0.5
    } else {
        m.spine_clear + (avail_h - content_h) * 0.5
    };

    let mut placed = Vec::new();
    for (idx, cause) in causes.into_iter().enumerate() {
        if idx > 0 {
            cur_y += m.cause_gap;
        }
        let band_top = cur_y;
        let band_bot = cur_y + cause.subtree_h;
        // Leftmost point of the diagonal bone over this cause's full vertical band.
        let d_far = band_top.abs().max(band_bot.abs());
        let base_stem_x = -d_far * COT_ANGLE - m.twig_len;
        place_cause_subtree(cause, cur_y, base_stem_x, true, m, &mut placed);
        cur_y = band_bot;
    }

    RelRib {
        name,
        line,
        side,
        tip: (tip_x, tip_y),
        header_rect,
        header_block,
        causes: placed,
    }
}

/// Recursively places a cause node and its descendants inside its reserved
/// vertical band (relative to `spine_x = 0.0`). Returns `(node_mid_y, end_y)`.
fn place_cause_subtree(
    node: MeasuredNode,
    cur_y: f32,
    attach_x: f32,
    is_depth_two: bool,
    m: &Metrics,
    out: &mut Vec<PlacedCause>,
) -> (f32, f32) {
    let y_top = cur_y;
    let y_bot = cur_y + node.block.height;
    let y_mid = (y_top + y_bot) * 0.5;
    let bone_x_mid = -y_mid.abs() * COT_ANGLE;

    if node.children.is_empty() {
        let text_right = if is_depth_two {
            attach_x - m.label_gap
        } else {
            attach_x - m.child_twig - m.label_gap
        };
        let line_to = if is_depth_two { bone_x_mid } else { attach_x };
        let rect = Rect {
            x: text_right - node.block.width,
            y: y_top,
            w: node.block.width,
            h: node.block.height,
        };
        out.push(PlacedCause {
            text: node.text,
            line: node.line,
            block: node.block,
            rect,
            segments: vec![Segment {
                from: (text_right + m.label_gap, y_mid),
                to: (line_to, y_mid),
            }],
        });
        return (y_mid, y_bot);
    }

    // Node with sub-causes: drop a crisp vertical collector trunk at `my_stem_x`
    // and attach all children horizontally into it.
    let my_stem_x = if is_depth_two {
        attach_x
    } else {
        attach_x - m.nest_step
    };
    let text_right = my_stem_x - m.stem_gap;
    let line_to = if is_depth_two { bone_x_mid } else { attach_x };
    let rect = Rect {
        x: text_right - node.block.width,
        y: y_top,
        w: node.block.width,
        h: node.block.height,
    };
    let parent_idx = out.len();
    out.push(PlacedCause {
        text: node.text,
        line: node.line,
        block: node.block,
        rect,
        segments: vec![Segment {
            from: (text_right + m.label_gap, y_mid),
            to: (line_to, y_mid),
        }],
    });

    let mut child_y = y_bot;
    let mut last_child_mid = y_mid;
    for child in node.children {
        child_y += m.sub_gap;
        let (cmid, cend) = place_cause_subtree(child, child_y, my_stem_x, false, m, out);
        last_child_mid = cmid;
        child_y = cend;
    }

    out[parent_idx].segments.push(Segment {
        from: (my_stem_x, y_mid),
        to: (my_stem_x, last_child_mid),
    });

    (y_mid, child_y)
}

/// Places all ribs on one side (all top or all bottom) left-to-right using an
/// exact 2D clearance check against every preceding rib's diagonal bone,
/// category header box, and cause text boxes.
fn place_side(rels: Vec<RelRib>, m: &Metrics) -> Vec<PlacedRib> {
    let mut placed: Vec<PlacedRib> = Vec::with_capacity(rels.len());
    for rel in rels {
        let mut spine_x = 0.0f32;
        if let Some(prev) = placed.last() {
            spine_x = prev.spine_x + m.min_rib_step;
        }
        // Check every box of `rel` (header + all causes) against every earlier rib.
        for earlier in &placed {
            // 1. Category header vs earlier category header (cat_gap), diagonal bone, and causes.
            spine_x = spine_x.max(min_x_against_rib(
                rel.header_rect,
                earlier,
                m.cat_gap,
                m.rib_gap,
                m,
            ));
            // 2. Every cause of `rel` vs earlier diagonal bone, category box and causes.
            for cause in &rel.causes {
                spine_x = spine_x.max(min_x_against_rib(
                    cause.rect, earlier, m.rib_gap, m.rib_gap, m,
                ));
            }
        }
        placed.push(shift_rel(rel, spine_x));
    }
    placed
}

/// Minimum `spine_x` for a rib containing relative box `b` so that `b` stays
/// clear of `earlier`'s diagonal bone, header box (`header_gap`), and cause
/// labels (`body_gap`) wherever their vertical bands overlap.
fn min_x_against_rib(
    b: Rect,
    earlier: &PlacedRib,
    header_gap: f32,
    body_gap: f32,
    m: &Metrics,
) -> f32 {
    let mut need = f32::NEG_INFINITY;
    let by0 = b.y - m.pad_y;
    let by1 = b.bottom() + m.pad_y;

    // Against earlier diagonal bone (d in [0, |earlier.tip.1|] on `earlier.side`).
    let earlier_h = earlier.tip.1.abs();
    let (bone_y0, bone_y1) = if earlier.side < 0.0 {
        (-earlier_h, 0.0)
    } else {
        (0.0, earlier_h)
    };
    if by1 >= bone_y0 && by0 <= bone_y1 {
        let clamped0 = by0.clamp(bone_y0, bone_y1);
        let clamped1 = by1.clamp(bone_y0, bone_y1);
        // Rightmost point of earlier's bone is at the smallest |y| in the overlap.
        let d_min = clamped0.abs().min(clamped1.abs());
        let earlier_bone_right = earlier.spine_x - d_min * COT_ANGLE;
        need = need.max(earlier_bone_right - b.x + body_gap);
    }

    // Against earlier category header box.
    if y_overlaps(
        b.y,
        b.bottom(),
        earlier.header_rect.y,
        earlier.header_rect.bottom(),
        m.pad_y,
    ) {
        need = need.max(earlier.header_rect.right() - b.x + header_gap);
    }

    // Against every cause text box of earlier rib.
    for ec in &earlier.causes {
        if y_overlaps(b.y, b.bottom(), ec.rect.y, ec.rect.bottom(), m.pad_y) {
            need = need.max(ec.rect.right() - b.x + body_gap);
        }
    }

    need
}

fn y_overlaps(a0: f32, a1: f32, b0: f32, b1: f32, pad: f32) -> bool {
    a1 + pad >= b0 && a0 - pad <= b1
}

fn shift_rel(rel: RelRib, dx: f32) -> PlacedRib {
    let causes = rel
        .causes
        .into_iter()
        .map(|mut c| {
            c.rect.x += dx;
            for seg in &mut c.segments {
                seg.from.0 += dx;
                seg.to.0 += dx;
            }
            c
        })
        .collect();
    PlacedRib {
        name: rel.name,
        line: rel.line,
        side: rel.side,
        spine_x: dx,
        tip: (rel.tip.0 + dx, rel.tip.1),
        header_rect: Rect {
            x: rel.header_rect.x + dx,
            ..rel.header_rect
        },
        header_block: rel.header_block,
        causes,
    }
}

fn shift_side(ribs: &mut [PlacedRib], dx: f32) {
    for rib in ribs {
        rib.spine_x += dx;
        rib.tip.0 += dx;
        rib.header_rect.x += dx;
        for c in &mut rib.causes {
            c.rect.x += dx;
            for seg in &mut c.segments {
                seg.from.0 += dx;
                seg.to.0 += dx;
            }
        }
    }
}

fn rib_left(rib: &PlacedRib) -> f32 {
    let mut left = rib.header_rect.x.min(rib.tip.0).min(rib.spine_x);
    for c in &rib.causes {
        left = left.min(c.rect.x);
    }
    left
}

fn rib_right(rib: &PlacedRib) -> f32 {
    let mut right = rib.header_rect.right().max(rib.tip.0).max(rib.spine_x);
    for c in &rib.causes {
        right = right.max(c.rect.right());
    }
    right
}

fn side_right(ribs: &[PlacedRib]) -> f32 {
    ribs.iter()
        .map(rib_right)
        .fold(f32::NEG_INFINITY, f32::max)
        .max(0.0)
}

/// Wraps plain text (no Creole parsing, respecting explicit `<br/>` and `\n`)
/// at `max_width` using built-in font metrics.
fn wrap_plain(raw: &str, font: Font, family: Family, max_width: f32) -> Block {
    let normalized = split_br(raw);
    let trimmed = normalized.trim_end_matches('\n');
    let style = Style::from(font);
    let mut lines: Vec<Vec<(String, Style)>> = Vec::new();
    for para in trimmed.split('\n') {
        let para = para.trim();
        if para.is_empty() {
            lines.push(vec![(String::new(), style)]);
            continue;
        }
        let mut current = String::new();
        for word in para.split_whitespace() {
            if current.is_empty() {
                current.push_str(word);
                continue;
            }
            let candidate = format!("{current} {word}");
            if text::measure(&candidate, &style, family) > max_width {
                lines.push(vec![(std::mem::take(&mut current), style)]);
                current.push_str(word);
            } else {
                current = candidate;
            }
        }
        lines.push(vec![(current, style)]);
    }
    text::styled(lines, font, family)
}

/// Replaces HTML `<br>`, `<br/>`, `<br />` tags (case-insensitively) with `\n`.
fn split_br(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(open) = rest.find('<') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        if let Some(close) = after.find('>') {
            let tag = after[..close].trim().trim_end_matches('/').trim();
            if tag.eq_ignore_ascii_case("br") {
                out.push('\n');
                rest = &after[close + 1..];
                continue;
            }
        }
        out.push('<');
        rest = after;
    }
    out.push_str(rest);
    out
}
