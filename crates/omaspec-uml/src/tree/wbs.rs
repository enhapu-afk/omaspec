//! Lays out a WBS diagram the way PlantUML does and draws it.
//!
//! The root's children stand in a row below it, joined by a bar. Below
//! any other box its children hang in a column on a spine down from its
//! middle: those on the left side to the left of the spine, the others
//! to the right, each with a short line from the spine.

use super::skin::{Skin, TreeKind};
use super::{Annotations, Element, Label, MARGIN, NodeShape, Wbs};
use crate::Declined;
use crate::graph::Rect;
use crate::map::{Map, Place, Wire};
use crate::svg::{Canvas, Layer};
use crate::text::Family;

/// Between two children in the root's row.
const ROW_GAP: f32 = 20.0;
/// Between a spine and the column beside it.
const SPINE_GAP: f32 = 10.0;
/// From the root's box down to its children's row; the bar is halfway.
const ROW_DROP: f32 = 40.0;

pub fn draw(d: &Wbs) -> Result<String, Declined> {
    draw_mapped(d).map(|(svg, _)| svg)
}

/// Draws `d`, and says where its boxes are.
pub fn draw_mapped(d: &Wbs) -> Result<(String, Map), Declined> {
    let skin = Skin::from_params(&d.frame.skinparams, TreeKind::Wbs)?;
    let mut canvas = Canvas::new(&skin.font_name, skin.monochrome);
    canvas.sketch(skin.sketch);
    canvas.shadows(skin.shadow);
    let family = canvas.family();
    let annotations = Annotations::new(
        &d.frame,
        [
            skin.title_font,
            skin.header_font,
            skin.footer_font,
            skin.caption_font,
        ],
        family,
    )?;
    // The root's own children are the row, not a column.
    let alone = Element {
        node: d.root.node.clone(),
        left: Vec::new(),
        right: Vec::new(),
    };
    let holds = !d.root.right.is_empty() || !d.root.left.is_empty();
    // Measured alone, and still no leaf with boxes below it.
    let mut root = Branch::with(&alone, &skin, family, 0, !holds && d.root.node.folded == 0)?;
    root.frame = holds;
    let row = d
        .root
        .right
        .iter()
        .map(|e| Branch::new(e, &skin, family, 1))
        .collect::<Result<Vec<_>, _>>()?;
    let mut drawer = Drawer {
        skin: &skin,
        canvas: &mut canvas,
        places: Vec::new(),
        wires: Vec::new(),
        rects: std::collections::HashMap::new(),
        glides: d.root.named(),
        links: crate::svg::Given::default(),
    };
    drawer.root(&root, &row, annotations.top());
    drawer.draw_cross_links(&d.links, family)?;
    let (places, wires) = (drawer.places, drawer.wires);
    annotations.draw(&mut canvas);
    let map = canvas.place(
        Map {
            places,
            wires,
            ..Map::default()
        },
        MARGIN,
    );
    Ok((canvas.finish(MARGIN, skin.background), map))
}

/// A box with its children, measured.
struct Branch {
    label: Label,
    /// What the map calls the box, and whether boxes hang below it.
    key: String,
    /// Zero-based line that writes this box.
    line: usize,
    /// Optional WBS alias (`(code)` or `"label" as code`).
    alias: Option<String>,
    frame: bool,
    /// The box (or the text without one).
    main: (f32, f32),
    left: Vec<Branch>,
    right: Vec<Branch>,
    /// Space above each child in a column.
    margin: f32,
    width: f32,
    height: f32,
    /// From the branch's left edge to its box's middle: where the spine
    /// runs and the line from above arrives.
    middle: f32,
}

impl Branch {
    fn new(e: &Element, skin: &Skin, family: Family, depth: usize) -> Result<Branch, Declined> {
        // A folded box is the box it was: no leaf, though nothing hangs
        // below it now.
        let leaf = e.left.is_empty() && e.right.is_empty() && e.node.folded == 0;
        Branch::with(e, skin, family, depth, leaf)
    }

    /// `e` measured, a `leaf` or not whatever hangs below it here.
    fn with(
        e: &Element,
        skin: &Skin,
        family: Family,
        depth: usize,
        leaf: bool,
    ) -> Result<Branch, Declined> {
        let label = Label::new(&e.node, skin, family, (depth, leaf))?;
        let main = label.size(skin, 0.0, 3.0);
        let measure = |list: &[Element]| {
            list.iter()
                .map(|c| Branch::new(c, skin, family, depth + 1))
                .collect::<Result<Vec<_>, _>>()
        };
        let (left, right) = (measure(&e.left)?, measure(&e.right)?);
        let margin = if label.shape == NodeShape::Pseudo {
            0.0
        } else {
            skin.margin
        };
        let column_width = |list: &[Branch]| list.iter().map(|b| b.width).fold(0.0, f32::max);
        let column_height = |list: &[Branch]| list.iter().map(|b| margin + b.height).sum::<f32>();
        let (width, height, middle) = if left.is_empty() && right.is_empty() {
            (main.0, main.1, main.0 / 2.0)
        } else {
            let half = main.0 / 2.0;
            let middle = half.max(SPINE_GAP + column_width(&left));
            let width = middle + half.max(SPINE_GAP + column_width(&right));
            let height = main.1 + column_height(&left).max(column_height(&right));
            (width, height, middle)
        };
        Ok(Branch {
            label,
            key: e.node.key.clone(),
            line: e.node.text.line,
            alias: e.node.alias.clone(),
            frame: !e.left.is_empty() || !e.right.is_empty(),
            main,
            left,
            right,
            margin,
            width,
            height,
            middle,
        })
    }

    /// Where the line from the spine meets the box on its left and on its
    /// right side, from the branch's top left corner.
    fn sides(&self) -> (f32, f32, f32) {
        (
            self.middle - self.main.0 / 2.0,
            self.middle + self.main.0 / 2.0,
            self.main.1 / 2.0,
        )
    }
}

struct Drawer<'a> {
    skin: &'a Skin,
    canvas: &'a mut Canvas,
    /// Where each box is, for the map.
    places: Vec<Place>,
    /// The way from each box to each box below it, for the map.
    wires: Vec<Wire>,
    /// Drawn boxes by alias and key, for cross-tree WBS arrows (`A -> B`).
    rects: std::collections::HashMap<String, Rect>,
    /// Every box has a name, so every link is a line of the map and
    /// stands in the picture's group of lines. A link without its line in
    /// the map would be gone while a pane glides.
    glides: bool,
    /// Each link's name given once (docs/adr/0037).
    links: crate::svg::Given,
}

impl Drawer<'_> {
    fn line(&mut self, from: (f32, f32), to: (f32, f32)) {
        let layer = if self.glides {
            Layer::Lines
        } else {
            Layer::Lifelines
        };
        self.canvas.line(layer, from, to, self.skin.link);
    }

    /// The piece of the link from `from` to `to` that is its own, in its
    /// part (docs/adr/0037): the drop into a box of a row, the stub out
    /// of a spine. A spine and a row's bar many links share are no one's.
    fn own_line(&mut self, (parent, child): (&Branch, &Branch), from: (f32, f32), to: (f32, f32)) {
        let name = match self.glides {
            true => self.links.unique(super::link(&parent.key, &child.key)),
            false => String::new(),
        };
        let (layer, link) = (
            if self.glides {
                Layer::Lines
            } else {
                Layer::Lifelines
            },
            self.skin.link,
        );
        self.canvas.part_at(&name, Some(child.line), |canvas| {
            canvas.line(layer, from, to, link)
        });
    }

    /// The box of `b`, whose branch has its top left corner at `(x, y)`.
    fn rect(b: &Branch, (x, y): (f32, f32)) -> Rect {
        Rect {
            x: x + b.middle - b.main.0 / 2.0,
            y,
            w: b.main.0,
            h: b.main.1,
        }
    }

    /// Notes the way from `from` to `to` through `points`.
    fn wire(&mut self, from: (&Branch, Rect), to: (&Branch, Rect), points: Vec<(f32, f32)>) {
        if !self.glides {
            return;
        }
        self.wires.extend(super::wire(
            (&from.0.key, from.1),
            (&to.0.key, to.1),
            points,
            self.skin.link,
            Some(from.0.line.max(to.0.line)),
        ));
    }

    /// Draws the box of `b`.
    fn label(&mut self, b: &Branch, (x, y): (f32, f32)) {
        // Each box in its part (docs/adr/0029), by its key.
        let skin = self.skin;
        self.canvas.part_on(&super::part(&b.key), b.line, |canvas| {
            b.label.draw(canvas, skin, (x, y), 0.0);
        });
        let rect = Rect {
            x,
            y,
            w: b.main.0,
            h: b.main.1,
        };
        if let Some(alias) = &b.alias {
            self.rects.insert(alias.clone(), rect);
        }
        if !b.key.is_empty() {
            self.rects.insert(b.key.clone(), rect);
        }
        self.places.extend(super::place(&b.key, rect, b.frame));
    }

    /// Paints cross-tree arrows (`A -> B`, `A ..> B`) between resolved boxes.
    fn draw_cross_links(
        &mut self,
        links: &[super::WbsLink],
        family: Family,
    ) -> Result<(), Declined> {
        for link in links {
            let (Some(&a), Some(&b)) = (self.rects.get(&link.from), self.rects.get(&link.to))
            else {
                continue;
            };
            let (acx, acy) = (a.x + a.w / 2.0, a.y + a.h / 2.0);
            let (bcx, bcy) = (b.x + b.w / 2.0, b.y + b.h / 2.0);
            let (from, to) = if (bcx - acx).abs() >= (bcy - acy).abs() {
                if bcx >= acx {
                    ((a.x + a.w, acy), (b.x, bcy))
                } else {
                    ((a.x, acy), (b.x + b.w, bcy))
                }
            } else if bcy >= acy {
                ((acx, a.y + a.h), (bcx, b.y))
            } else {
                ((acx, a.y), (bcx, b.y + b.h))
            };
            let stroke = if link.dashed {
                self.skin.link.dashed(4.0, 4.0)
            } else {
                self.skin.link
            };
            let (dx, dy) = (to.0 - from.0, to.1 - from.1);
            let len = dx.hypot(dy).max(1.0);
            let (ux, uy) = (dx / len, dy / len);
            let tip = to;
            let back = (tip.0 - ux * 8.0, tip.1 - uy * 8.0);
            let side = (-uy * 3.5, ux * 3.5);
            self.canvas.line(Layer::Front, from, back, stroke);
            self.canvas.polygon(
                Layer::Front,
                &[
                    (back.0 + side.0, back.1 + side.1),
                    tip,
                    (back.0 - side.0, back.1 - side.1),
                ],
                Some(stroke.color),
                Some(self.skin.link),
            );
            if let Some(text) = &link.label {
                let block = crate::text::block(text, self.skin.font, family)
                    .map_err(|e| Declined::at(link.line, e))?
                    .written_on(link.line);
                let mid = (
                    (from.0 + to.0) / 2.0,
                    (from.1 + to.1) / 2.0 - block.height - 2.0,
                );
                self.canvas
                    .text(Layer::Front, &block, mid, crate::svg::Align::Center);
            }
        }
        Ok(())
    }

    /// The root at `top`, its children in a row below it.
    fn root(&mut self, root: &Branch, row: &[Branch], top: f32) {
        let (main_w, main_h) = root.main;
        let y0 = top + main_h;
        let y1 = y0 + ROW_DROP / 2.0;
        let y2 = y0 + ROW_DROP;
        if row.is_empty() {
            self.label(root, (0.0, top));
            // No link to a box: it stays in the picture.
            self.canvas.line(
                Layer::Lifelines,
                (main_w / 2.0, y0),
                (main_w / 2.0, y1),
                self.skin.link,
            );
            return;
        }
        let first = row[0].middle;
        let mut last = first;
        let mut x = 0.0;
        for b in row {
            last = x + b.middle;
            self.own_line((root, b), (last, y1), (last, y2));
            self.branch(b, (x, y2));
            x += b.width + ROW_GAP;
        }
        let at = if last > first {
            self.line((first, y1), (last, y1));
            first + (last - first - main_w) / 2.0
        } else {
            let at = (row[0].width.max(main_w) - main_w) / 2.0;
            self.line((first, y1), (at + main_w / 2.0, y1));
            at
        };
        self.label(root, (at, top));
        let middle = at + main_w / 2.0;
        self.line((middle, y0), (middle, y1));
        let root_rect = Rect {
            x: at,
            y: top,
            w: main_w,
            h: main_h,
        };
        let mut x = 0.0;
        for b in row {
            let down = x + b.middle;
            let points = vec![(middle, y0), (middle, y1), (down, y1), (down, y2)];
            self.wire((root, root_rect), (b, Self::rect(b, (x, y2))), points);
            x += b.width + ROW_GAP;
        }
    }

    /// `b` with its top left corner at `(x, y)`.
    fn branch(&mut self, b: &Branch, (x, y): (f32, f32)) {
        self.label(b, (x + b.middle - b.main.0 / 2.0, y));
        if b.left.is_empty() && b.right.is_empty() {
            return;
        }
        let spine = x + b.middle;
        let below = y + b.main.1;
        let own = Self::rect(b, (x, y));
        let mut bottom = below;
        let mut cy = below;
        for c in &b.left {
            cy += b.margin;
            let (_, right, mid) = c.sides();
            let cx = spine - c.width - SPINE_GAP;
            self.own_line((b, c), (cx + right, cy + mid), (spine, cy + mid));
            let points = vec![(spine, below), (spine, cy + mid), (cx + right, cy + mid)];
            self.wire((b, own), (c, Self::rect(c, (cx, cy))), points);
            bottom = bottom.max(cy + mid);
            self.branch(c, (cx, cy));
            cy += c.height;
        }
        let mut cy = below;
        for c in &b.right {
            cy += b.margin;
            let (left, _, mid) = c.sides();
            self.own_line(
                (b, c),
                (spine, cy + mid),
                (spine + SPINE_GAP + left, cy + mid),
            );
            let points = vec![
                (spine, below),
                (spine, cy + mid),
                (spine + SPINE_GAP + left, cy + mid),
            ];
            self.wire(
                (b, own),
                (c, Self::rect(c, (spine + SPINE_GAP, cy))),
                points,
            );
            bottom = bottom.max(cy + mid);
            self.branch(c, (spine + SPINE_GAP, cy));
            cy += c.height;
        }
        self.line((spine, below), (spine, bottom));
    }
}

#[cfg(test)]
mod tests {
    /// A link is named by what it joins, on the piece of its line that is
    /// its own (docs/adr/0037).
    #[test]
    fn a_link_is_named_by_what_it_joins() {
        let svg =
            crate::render("@startwbs\n* Move\n** Pack\n*** Books\n** Clean\n@endwbs\n").unwrap();
        for name in ["link-Move-Pack", "link-Pack-Books", "link-Move-Clean"] {
            let own = format!(r#"<g class="{name}" id="{name}""#);
            let at = svg.find(&own).unwrap_or_else(|| panic!("{name}: {svg}"));
            let close = svg[at..].find('>').unwrap() + at + 1;
            assert!(svg[close..].starts_with("<line"), "{name}: {svg}");
        }
    }

    /// Asked for its parts, a WBS draws each box in a group of its own,
    /// named as its map names it, the lines between them outside.
    #[test]
    fn a_wbs_s_boxes_are_parts_named_as_its_map_names_them() {
        let source = "@startwbs\n* Move\n** Pack\n*** Books\n** Clean\n@endwbs\n";
        let (svg, map) = crate::render_mapped(source, None).unwrap();
        let groups = crate::part_groups(&svg);
        assert_eq!(map.places.len(), 4, "{:?}", map.places);
        for place in &map.places {
            assert!(
                groups
                    .iter()
                    .any(|(n, g)| Some(n.as_str()) == place.part.as_deref()
                        && g.contains(&format!(">{}<", place.name))),
                "{} not drawn: {groups:?}",
                place.name
            );
        }
        assert!(
            groups
                .iter()
                .all(|(_, g)| !g.contains("<line") && !g.contains("<path")),
            "{groups:?}"
        );
        let ground = crate::without_parts(&svg).unwrap();
        assert!(!ground.contains(">Books<"), "{ground}");
    }
}
