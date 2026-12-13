//! Text blocks, icons, table grids, and hand-drawn inline arrows on [`Canvas`].

use super::*;

impl Canvas {
    /// `block` with its top at `y`; `x` is its left edge, middle or right
    /// edge by `align`, and every line is aligned the same way.
    pub fn text(&mut self, layer: Layer, block: &Block, (x, y): (f32, f32), align: Align) {
        if block.is_empty() {
            return;
        }
        // What the drawer said, or what the words say of themselves; words
        // no line writes ([`crate::NO_LINE`]) are tied to none.
        let tie = self
            .tie
            .map(|line| crate::text::Written { line, col: None })
            .or(block.written)
            .filter(|written| written.line != crate::NO_LINE);
        if self.echo || tie.is_some() {
            let left = match align {
                Align::Left => x,
                Align::Center => x - block.width / 2.0,
                Align::Right => x - block.width,
            };
            let rect = crate::graph::Rect {
                x: left,
                y,
                w: block.width,
                h: block.height,
            };
            if self.echo {
                self.echoes.push(rect);
            } else if let Some(written) = tie {
                self.ties.push(crate::map::Tied {
                    rect,
                    line: written.line,
                    col: written.col,
                    span: block.lines.iter().map(|line| line.rows).sum(),
                });
            }
        }
        let mut out = String::new();
        let _ = write!(
            out,
            r#"<text font-family="{}" xml:space="preserve""#,
            escape(&faces(&self.font))
        );
        // An emoji keeps its own colors whatever the fill: in monochrome
        // the words with one are grayed as a whole.
        if self.monochrome
            && block
                .lines
                .iter()
                .flat_map(|line| &line.runs)
                .any(|run| !crate::text::emoji(&run.text).is_empty())
        {
            let _ = write!(out, r#" filter="url(#{GRAY})""#);
            self.grayed = true;
        }
        out.push('>');
        let mut top = y;
        let mut beside = Beside::default();
        let block_left = match align {
            Align::Left => x,
            Align::Center => x - block.width / 2.0,
            Align::Right => x - block.width,
        };
        for line in &block.lines {
            let left = match align {
                Align::Left => x,
                // An item of a list starts at the block's left edge.
                Align::Center if line.flush => x - block.width / 2.0,
                Align::Right if line.flush => x - block.width,
                Align::Center => x - line.width / 2.0,
                Align::Right => x - line.width,
            };
            self.grow(left, top);
            self.grow(left + line.width, top + line.height);
            if let Some((rule, color)) = line.rule {
                let (from, to) = self
                    .across
                    .unwrap_or((block_left, block_left + block.width));
                self.grow(from, top);
                self.grow(to, top + line.height);
                let words: f32 = line.runs.iter().map(|run| run.width).sum();
                let middle = if line.runs.is_empty() {
                    top + line.height / 2.0
                } else {
                    let size = line.runs.iter().map(|r| r.style.size).fold(0.0, f32::max);
                    top + line.ascent - size * 0.3
                };
                let start = (from + to) / 2.0 - words / 2.0;
                let gap = if line.runs.is_empty() { 0.0 } else { 3.0 };
                let mut stretch = |a: f32, b: f32| {
                    if b - a <= 0.0 {
                        return;
                    }
                    let mut push = |y: f32, width: f32, kind: Mark| {
                        beside.rules.push(Rule {
                            from: a,
                            to: b,
                            y,
                            width,
                            color,
                            kind,
                        })
                    };
                    match rule {
                        crate::text::Rule::Single => push(middle, 1.0, Mark::Line),
                        crate::text::Rule::Dotted => push(middle, 1.0, Mark::Dots),
                        crate::text::Rule::Strong => push(middle, 2.0, Mark::Line),
                        crate::text::Rule::Double => {
                            push(middle - 1.0, 1.0, Mark::Line);
                            push(middle + 1.0, 1.0, Mark::Line);
                        }
                    }
                };
                if line.runs.is_empty() {
                    stretch(from, to);
                } else {
                    stretch(from, start - gap);
                    stretch(start + words + gap, to);
                    self.write_line(&mut out, line, start, top + line.ascent, &mut beside);
                }
            } else if let Some(row) = &line.table {
                self.table_grid(layer, line, row, left, top);
                for cell in &row.cells {
                    let mut cell_top = top;
                    for inner in &cell.lines {
                        self.write_line(
                            &mut out,
                            inner,
                            left + cell.left + TABLE_PAD,
                            cell_top + inner.ascent,
                            &mut beside,
                        );
                        cell_top += inner.height;
                    }
                }
            } else {
                self.write_line(&mut out, line, left, top + line.ascent, &mut beside);
            }
            top += line.height;
        }
        out.push_str("</text>");
        let Beside {
            icons,
            rules,
            backs,
        } = beside;
        for rule in rules {
            let d = match rule.kind {
                Mark::Wave => wave_path(rule.from, rule.to, rule.y, rule.width),
                _ => format!("M{} {}H{}", n(rule.from), n(rule.y), n(rule.to)),
            };
            let _ = write!(
                out,
                r#"<path d="{d}" fill="none" stroke="{}" stroke-width="{}"{}/>"#,
                self.color(rule.color),
                n(rule.width),
                match rule.kind {
                    Mark::Dots => r#" stroke-dasharray="1 2""#,
                    _ => "",
                }
            );
        }
        if !backs.is_empty() {
            let mut behind = String::new();
            for (bx, by, bw, bh, color) in backs {
                let _ = write!(
                    behind,
                    r#"<rect x="{}" y="{}" width="{}" height="{}" fill="{}"/>"#,
                    n(bx),
                    n(by),
                    n(bw),
                    n(bh),
                    self.color(color)
                );
            }
            out.insert_str(0, &behind);
        }
        for (x, baseline, icon, color) in icons {
            let id = self.icon_id();
            let _ = write!(out, r#"<g id="{id}">"#);
            self.icon(&mut out, &icon, (x, baseline), color);
            out.push_str("</g>");
        }
        self.at(layer).push_str(&out);
    }

    /// [`Self::text`] in a box from `x0` to `x1` of `span`: a rule among
    /// the words (`----`) reaches its edges ([`Self::across`]).
    pub fn text_across(
        &mut self,
        layer: Layer,
        block: &Block,
        at: (f32, f32),
        align: Align,
        span: (f32, f32),
    ) {
        let before = self.across(Some(span));
        self.text(layer, block, at, align);
        self.across(before);
    }

    /// `block` turned about `(x, y)` by `degrees`, clockwise as SVG turns
    /// (a negative angle turns its words up): before it is turned,
    /// `(x, y)` is where `align` puts its top line. It takes the room its
    /// turned corners take, and words tied to a line are found within it.
    pub fn text_turned(
        &mut self,
        layer: Layer,
        block: &Block,
        (x, y): (f32, f32),
        align: Align,
        degrees: f32,
    ) {
        if block.is_empty() {
            return;
        }
        let left = match align {
            Align::Left => x,
            Align::Center => x - block.width / 2.0,
            Align::Right => x - block.width,
        };
        let (sin, cos) = degrees.to_radians().sin_cos();
        let corners = [
            (left, y),
            (left + block.width, y),
            (left, y + block.height),
            (left + block.width, y + block.height),
        ]
        .map(|(px, py)| {
            let (dx, dy) = (px - x, py - y);
            (x + dx * cos - dy * sin, y + dx * sin + dy * cos)
        });
        let bounds = (self.left, self.top, self.right, self.bottom);
        let (ties, echoes) = (self.ties.len(), self.echoes.len());
        let _ = write!(
            self.at(layer),
            r#"<g transform="rotate({} {} {})">"#,
            n(degrees),
            n(x),
            n(y)
        );
        self.text(layer, block, (x, y), align);
        self.at(layer).push_str("</g>");
        // The room of the words as they stand, not as they would lie.
        (self.left, self.top, self.right, self.bottom) = bounds;
        let (mut low, mut high) = (
            (f32::INFINITY, f32::INFINITY),
            (f32::NEG_INFINITY, f32::NEG_INFINITY),
        );
        for (cx, cy) in corners {
            self.grow(cx, cy);
            low = (low.0.min(cx), low.1.min(cy));
            high = (high.0.max(cx), high.1.max(cy));
        }
        let turned = crate::graph::Rect {
            x: low.0,
            y: low.1,
            w: high.0 - low.0,
            h: high.1 - low.1,
        };
        for tied in &mut self.ties[ties..] {
            tied.rect = turned;
        }
        for echo in &mut self.echoes[echoes..] {
            *echo = turned;
        }
    }

    /// `icon` with its left edge at `x`, standing on `baseline`, in
    /// `color` unless it has its own.
    fn icon(&self, out: &mut String, icon: &Icon, (x, baseline): (f32, f32), color: Color) {
        let fill = self.color(icon.color.unwrap_or(color));
        match &icon.picture {
            Picture::Raster(raster) => {
                let _ = write!(
                    out,
                    r#"<image x="{}" y="{}" width="{}" height="{}" preserveAspectRatio="none" href="data:{};base64,{}"/>"#,
                    n(x),
                    n(baseline - icon.height),
                    n(icon.width),
                    n(icon.height),
                    raster.mime,
                    raster.data
                );
            }
            Picture::Diagram(diagram) => {
                let _ = write!(
                    out,
                    r#"<svg x="{}" y="{}" width="{}" height="{}" viewBox="0 0 {} {}">{}</svg>"#,
                    n(x),
                    n(baseline - icon.height),
                    n(icon.width),
                    n(icon.height),
                    n(diagram.view.0),
                    n(diagram.view.1),
                    diagram.body
                );
            }
            Picture::Arrow(arrow) => {
                let d = arrow_path(*arrow, x, baseline, icon.width, icon.height);
                let width = (icon.height * 0.075).max(0.8);
                let _ = write!(
                    out,
                    r#"<path d="{d}" fill="none" stroke="{fill}" stroke-width="{}" stroke-linecap="round" stroke-linejoin="round"/>"#,
                    n(width)
                );
            }
            Picture::Line { d, filled } => {
                let scale = icon.height / 16.0;
                let top = baseline - icon.height;
                let paint = if *filled {
                    format!(r#"fill="{fill}""#)
                } else {
                    format!(
                        r#"fill="none" stroke="{fill}" stroke-width="1.2" stroke-linejoin="round" stroke-linecap="round""#
                    )
                };
                let _ = write!(
                    out,
                    r#"<path d="{d}" transform="translate({} {}) scale({})" {paint}/>"#,
                    n(x),
                    n(top),
                    scale
                );
            }
            Picture::Pixels(sprite) => {
                // A path for each level, its pixels run by run.
                let unit = icon.height / sprite.height.max(1) as f32;
                let top = baseline - icon.height;
                let mut paths: [String; 16] = Default::default();
                for y in 0..sprite.height {
                    let row = &sprite.levels[y * sprite.width..(y + 1) * sprite.width];
                    let mut x0 = 0;
                    while x0 < row.len() {
                        let level = row[x0];
                        let mut x1 = x0 + 1;
                        while x1 < row.len() && row[x1] == level {
                            x1 += 1;
                        }
                        if level > 0 {
                            let _ = write!(
                                paths[usize::from(level.min(15))],
                                "M{} {}h{}v{}h-{}z",
                                n(x + x0 as f32 * unit),
                                n(top + y as f32 * unit),
                                n((x1 - x0) as f32 * unit),
                                n(unit),
                                n((x1 - x0) as f32 * unit)
                            );
                        }
                        x0 = x1;
                    }
                }
                for (level, d) in paths.iter().enumerate().filter(|(_, d)| !d.is_empty()) {
                    let opacity = level as f32 / 15.0;
                    if level == 15 {
                        let _ = write!(out, r#"<path d="{d}" fill="{fill}"/>"#);
                    } else {
                        let _ = write!(
                            out,
                            r#"<path d="{d}" fill="{fill}" fill-opacity="{}"/>"#,
                            n(opacity)
                        );
                    }
                }
            }
            Picture::Path { d, dx, dy } => {
                let scale = icon.height / crate::icons::SIDE;
                let top = baseline - icon.height;
                let _ = write!(
                    out,
                    r#"<path d="{d}" transform="translate({} {}) scale({}) translate({} {})" fill="{fill}"/>"#,
                    n(x),
                    n(top),
                    scale,
                    n(*dx),
                    n(*dy)
                );
            }
        }
    }

    /// The grid of one table row. The first row draws the top edge; every
    /// row draws its bottom and the verticals, so a shared edge is one line.
    fn table_grid(&mut self, layer: Layer, line: &Line, row: &TableRow, left: f32, top: f32) {
        let stroke = Stroke::new(row.color, 1.0);
        let bottom = top + line.height;
        let right = left + line.width;
        if row.top {
            self.line(layer, (left, top), (right, top), stroke);
        }
        self.line(layer, (left, bottom), (right, bottom), stroke);
        for cell in &row.cells {
            let x = left + cell.left;
            self.line(layer, (x, top), (x, bottom), stroke);
        }
        self.line(layer, (right, top), (right, bottom), stroke);
    }

    /// The words of `run` in pieces, each emoji one of its own, with how
    /// wide each is drawn (the run's width shared as they measure) and
    /// whether it is an emoji. An emoji is set in the emoji faces: a
    /// viewer that goes down a text's faces for each character it lacks
    /// takes the first that has it, and DejaVu Sans, before the emoji
    /// faces in Mermaid's list, has `😱` as an outline of its own, drawn
    /// small and in one color (REQ-051). The pieces stand side by side,
    /// each with its own length: resvg spreads a length given around
    /// pieces over the letters outside them.
    fn pieces<'a>(&self, run: &'a crate::text::Run) -> Vec<(&'a str, f32, bool)> {
        let pictures = crate::text::emoji(&run.text);
        if pictures.is_empty() {
            return vec![(run.text.as_str(), run.width, false)];
        }
        let mut pieces = Vec::new();
        let mut from = 0;
        for picture in pictures {
            if from < picture.start {
                pieces.push((&run.text[from..picture.start], false));
            }
            pieces.push((&run.text[picture.clone()], true));
            from = picture.end;
        }
        if from < run.text.len() {
            pieces.push((&run.text[from..], false));
        }
        let measured: Vec<f32> = pieces
            .iter()
            .map(|(words, _)| crate::text::measure(words, &run.style, self.family))
            .collect();
        let total: f32 = measured.iter().sum();
        let share = if total > 0.0 { run.width / total } else { 0.0 };
        pieces
            .into_iter()
            .zip(measured)
            .map(|((words, picture), width)| (words, width * share, picture))
            .collect()
    }

    /// One line of `out`'s `<text>`, its first run anchored at `x` and
    /// `baseline`; its icons, lines and backgrounds go `beside` it, with
    /// where they stand, and the words after an icon start where it ends.
    fn write_line(
        &self,
        out: &mut String,
        line: &Line,
        x: f32,
        baseline: f32,
        beside: &mut Beside,
    ) {
        let mut at = x;
        let mut placed = false;
        let mut prev_shifted = false;
        let mut prev_picture = false;
        // The handwriting face has no arrows: drawn in its hand instead.
        let runs = if self.font == HAND_FONT {
            hand_arrows(&line.runs, self.family)
        } else {
            std::borrow::Cow::Borrowed(line.runs.as_slice())
        };
        for run in runs.iter() {
            let s = &run.style;
            if let Some(icon) = &run.icon {
                beside.icons.push((at, baseline, icon.clone(), s.color));
                at += run.width;
                placed = false;
                prev_picture = false;
                continue;
            }
            if let Some(back) = s.back {
                let top = baseline - s.size * 0.928;
                beside
                    .backs
                    .push((at, top, run.width, s.size * 1.164, back));
            }
            if let Some(link) = &run.link {
                open_link(out, link);
            }
            let pieces = self.pieces(run);
            // The handwriting face has a regular cut only. A bold or an
            // italic ask would send usvg to a plain face for that run.
            let hand = self.font == HAND_FONT && !s.mono;
            let cut = |out: &mut String| {
                let _ = write!(
                    out,
                    r#" font-size="{}" fill="{}""#,
                    n(s.size),
                    self.color(s.color)
                );
                if s.bold && !hand {
                    out.push_str(r#" font-weight="bold""#);
                }
                if s.italic && !hand {
                    out.push_str(r#" font-style="italic""#);
                }
            };
            let decoration = match (s.underline, s.strike) {
                (true, true) => Some("underline line-through"),
                (true, false) => Some("underline"),
                (false, true) => Some("line-through"),
                _ => None,
            };
            // Words with an emoji among them are underlined or struck by
            // lines of their own: a viewer draws a piece's decoration where
            // its face asks, and the emoji face's steps under the emoji,
            // even with one span around the pieces. So are words whose
            // lines have a color of their own (`<u:red>`).
            let ruled = decoration.is_some() && (pieces.len() > 1 || s.lines.is_some());
            let width = (s.size * 0.07).max(0.6);
            let (from, to, color) = (at, at + run.width, s.lines.unwrap_or(s.color));
            if ruled {
                if s.underline {
                    let y = baseline + s.size * 0.12;
                    beside.rules.push(Rule {
                        from,
                        to,
                        y,
                        width,
                        color,
                        kind: Mark::Line,
                    });
                }
                if s.strike {
                    let y = baseline - s.size * 0.28;
                    beside.rules.push(Rule {
                        from,
                        to,
                        y,
                        width,
                        color,
                        kind: Mark::Line,
                    });
                }
            }
            // A wavy underline is a line of its own: viewers differ on
            // `text-decoration-style`, and resvg draws none.
            if s.wave {
                beside.rules.push(Rule {
                    from,
                    to,
                    y: baseline + s.size * 0.16,
                    width,
                    color,
                    kind: Mark::Wave,
                });
            }
            let run_y = match s.script {
                crate::text::Script::Normal => baseline,
                crate::text::Script::Sub => baseline + s.size * 0.30,
                crate::text::Script::Sup => baseline - s.size * 0.45,
            };
            let shifted = s.script != crate::text::Script::Normal;
            let mut piece_x = at;
            for (words, width, picture) in pieces {
                out.push_str("<tspan");
                if !placed {
                    let _ = write!(out, r#" x="{}" y="{}""#, n(piece_x), n(run_y));
                    placed = true;
                } else {
                    // Each emoji and the piece after it starts its own SVG
                    // text chunk: usvg shapes one chunk in a single pass, so
                    // otherwise spaces or digits between emojis take the emoji
                    // face's wide advance, and symbols like ❤️ or ⭐ beside
                    // words fall back to a text face's monochrome outlines
                    // (REQ-196).
                    if picture || prev_picture {
                        let _ = write!(out, r#" x="{}""#, n(piece_x));
                    }
                    if shifted {
                        let _ = write!(out, r#" y="{}""#, n(run_y));
                    } else if prev_shifted {
                        let _ = write!(out, r#" y="{}""#, n(baseline));
                    }
                }
                prev_shifted = shifted;
                prev_picture = picture;
                if picture {
                    // The emoji face has one cut: a bold or a slant asked
                    // of it is a browser's own, thickened or skewed.
                    let _ = write!(
                        out,
                        r#" font-size="{}" fill="{}" font-family="{EMOJI_FACES}""#,
                        n(s.size),
                        self.color(s.color)
                    );
                } else {
                    cut(out);
                    if s.mono {
                        let _ = write!(out, r#" font-family="{MONO_FACES}""#);
                    } else if let Some(face) = s.face {
                        // A skin drawn by hand names no face of its own;
                        // words that name one (`<font:courier>`) keep it.
                        match face.name.and_then(|at| self.faces.get(at as usize)) {
                            Some(name) => {
                                let _ = write!(
                                    out,
                                    r#" font-family="{}""#,
                                    escape(&named_faces(name, face.family))
                                );
                            }
                            None if face.family != self.family => {
                                let _ =
                                    write!(out, r#" font-family="{}""#, family_faces(face.family));
                            }
                            None => {}
                        }
                    }
                }
                if let Some(decoration) = decoration.filter(|_| !ruled) {
                    let _ = write!(out, r#" text-decoration="{decoration}""#);
                }
                if width > 0.0 {
                    let _ = write!(out, r#" textLength="{}" lengthAdjust="spacing""#, n(width));
                }
                let _ = write!(out, ">{}</tspan>", escape(words));
                piece_x += width;
            }
            at += run.width;
            if run.link.is_some() {
                out.push_str("</a>");
            }
        }
    }
}

/// The arrows the handwriting face lacks.
const ARROWS: [char; 6] = ['→', '←', '↑', '↓', '↔', '⇒'];

/// `runs` with each arrow of [`ARROWS`] a picture of its own, as wide as
/// the face would set it, drawn by hand: the words around it keep their
/// widths in the same proportion.
fn hand_arrows(
    runs: &[crate::text::Run],
    family: Family,
) -> std::borrow::Cow<'_, [crate::text::Run]> {
    use crate::text::{Run, measure};
    if !runs
        .iter()
        .any(|run| run.icon.is_none() && !run.style.mono && run.text.contains(ARROWS))
    {
        return std::borrow::Cow::Borrowed(runs);
    }
    let mut out: Vec<Run> = Vec::with_capacity(runs.len() + 2);
    for run in runs {
        if run.icon.is_some() || run.style.mono || !run.text.contains(ARROWS) {
            out.push(run.clone());
            continue;
        }
        let whole = measure(&run.text, &run.style, family);
        let share = if whole > 0.0 { run.width / whole } else { 1.0 };
        let mut words = String::new();
        let flush = |words: &mut String, out: &mut Vec<Run>| {
            if !words.is_empty() {
                let text = std::mem::take(words);
                out.push(Run {
                    width: measure(&text, &run.style, family) * share,
                    text,
                    ..run.clone()
                });
            }
        };
        for c in run.text.chars() {
            if ARROWS.contains(&c) {
                flush(&mut words, &mut out);
                out.push(Run {
                    text: String::new(),
                    width: measure(&c.to_string(), &run.style, family) * share,
                    icon: Some(Icon {
                        picture: Picture::Arrow(c),
                        width: measure(&c.to_string(), &run.style, family) * share,
                        height: run.style.size,
                        color: None,
                    }),
                    ..run.clone()
                });
            } else {
                words.push(c);
            }
        }
        flush(&mut words, &mut out);
    }
    std::borrow::Cow::Owned(out)
}

/// An arrow drawn as a hand draws it, in a box `width` wide on `baseline`
/// for text of `size`: a shaft at the height of a dash with a head.
fn arrow_path(arrow: char, x: f32, baseline: f32, width: f32, size: f32) -> String {
    let middle = baseline - size * 0.3;
    let (left, right) = (x + width * 0.12, x + width * 0.88);
    let head = (size * 0.22).min(width * 0.4);
    let horizontal = |from: f32, to: f32| {
        // A shaft with a slight bow, and the head at `to`.
        let back = if to > from { -head } else { head };
        format!(
            "M{} {}Q{} {} {} {}M{} {}L{} {}L{} {}",
            n(from),
            n(middle + 0.4),
            n((from + to) / 2.0),
            n(middle - 0.6),
            n(to),
            n(middle),
            n(to + back),
            n(middle - head * 0.75),
            n(to),
            n(middle),
            n(to + back),
            n(middle + head * 0.75)
        )
    };
    match arrow {
        '←' => horizontal(right, left),
        '↔' => {
            let mut d = horizontal(left, right);
            d.push_str(&format!(
                "M{} {}L{} {}L{} {}",
                n(left + head),
                n(middle - head * 0.75),
                n(left),
                n(middle),
                n(left + head),
                n(middle + head * 0.75)
            ));
            d
        }
        '⇒' => {
            let gap = size * 0.08;
            format!(
                "M{} {}L{} {}M{} {}L{} {}M{} {}L{} {}L{} {}",
                n(left),
                n(middle - gap),
                n(right - head * 0.4),
                n(middle - gap),
                n(left),
                n(middle + gap),
                n(right - head * 0.4),
                n(middle + gap),
                n(right - head),
                n(middle - head * 0.85),
                n(right),
                n(middle),
                n(right - head),
                n(middle + head * 0.85)
            )
        }
        '↑' | '↓' => {
            let centre = x + width / 2.0;
            let (top, bottom) = (baseline - size * 0.72, baseline - size * 0.02);
            let (from, to, back) = if arrow == '↑' {
                (bottom, top, head)
            } else {
                (top, bottom, -head)
            };
            format!(
                "M{} {}Q{} {} {} {}M{} {}L{} {}L{} {}",
                n(centre + 0.3),
                n(from),
                n(centre - 0.5),
                n((from + to) / 2.0),
                n(centre),
                n(to),
                n(centre - head * 0.75),
                n(to + back),
                n(centre),
                n(to),
                n(centre + head * 0.75),
                n(to + back)
            )
        }
        _ => horizontal(left, right),
    }
}

/// What is drawn beside a block's words, outside its `<text>`: icons, and
/// the lines under words with an emoji ([`Rule`]), after it; what is
/// behind words (`<back:…>`) before it.
#[derive(Default)]
struct Beside {
    icons: Vec<(f32, f32, Icon, Color)>,
    rules: Vec<Rule>,
    backs: Vec<(f32, f32, f32, f32, Color)>,
}

/// A line under words with an emoji, or through them, or a Creole rule,
/// from `from` to `to` at `y`.
struct Rule {
    from: f32,
    to: f32,
    y: f32,
    width: f32,
    color: Color,
    kind: Mark,
}

/// How a [`Rule`] is drawn.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mark {
    Line,
    Dots,
    /// A wavy underline.
    Wave,
}

/// A wave from `from` to `to` about `y`, as high as fits a line `width`
/// thick under words.
fn wave_path(from: f32, to: f32, y: f32, width: f32) -> String {
    let step = (width * 3.5).max(2.0);
    let high = (width * 1.6).max(0.8);
    let mut d = format!("M{} {}", n(from), n(y));
    let mut x = from;
    let mut up = true;
    while x < to {
        let next = (x + step).min(to);
        let peak = if up { y - high } else { y + high };
        let _ = write!(
            d,
            "Q{} {} {} {}",
            n((x + next) / 2.0),
            n(peak),
            n(next),
            n(y)
        );
        x = next;
        up = !up;
    }
    d
}

/// The faces written for words in the face `name` of `family`: its name,
/// and where that is no generic family's, the faces of its family behind
/// it, which a viewer without it takes (`Impact, Arial, …, sans-serif`).
fn named_faces(name: &str, family: Family) -> String {
    let written = faces(name);
    if written == name && !name.contains(',') {
        format!("{name}, {}", family_faces(family))
    } else {
        written.into_owned()
    }
}

/// The faces written for words in `family` amid others.
fn family_faces(family: Family) -> &'static str {
    match family {
        Family::Inter => INTER_FACES,
        Family::Sans => SANS_FACES,
        Family::Serif => SERIF_FACES,
        Family::Mono => MONO_FACES,
    }
}
