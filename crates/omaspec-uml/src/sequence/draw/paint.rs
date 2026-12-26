//! Main vertical flow, item dispatch, durations, page breaks, and highlights.

use super::*;

impl<'a> Drawer<'a> {
    pub(super) fn run(&mut self, canvas: &mut Canvas) {
        let skin = self.skin;
        let mut top = self.annotations.top();
        let content_top = top;
        let boxes_top = top;
        top += self.box_bands().last().copied().unwrap_or(0.0);
        let heads = self
            .cols
            .iter()
            .filter(|c| c.created_by.is_none())
            .map(|c| c.height)
            .fold(0.0, f32::max);
        for i in 0..self.cols.len() {
            if self.cols[i].created_by.is_none() {
                let head_top = top + heads - self.cols[i].height;
                let (label, fill) = self.head(canvas, i, head_top, false);
                let col = &self.cols[i];
                self.heads.push(crate::map::Heading {
                    rect: crate::graph::Rect {
                        x: self.x[i] - col.half(),
                        y: head_top,
                        w: col.width,
                        h: col.height,
                    },
                    label,
                    line: col
                        .label
                        .lines
                        .first()
                        .map_or(col.label.height, |line| line.height),
                    fill: fill.map(|fill| canvas.color(fill)),
                    border: canvas.color(col.look.border),
                });
                self.life_start[i] = top + heads;
                self.head_drawn[i] = true;
            }
        }
        self.y = top + heads + 3.0;
        let (mut left, mut right) = (f32::MAX, f32::MIN);
        for i in 0..self.cols.len() {
            left = left.min(self.x[i] - self.cols[i].half() - self.pad_left[i]);
            right = right.max(self.x[i] + self.cols[i].half() + self.pad_right[i]);
        }
        let heads_band = (heads > 0.0 && left < right).then_some(crate::graph::Rect {
            x: left,
            y: boxes_top,
            w: right - left,
            h: top + heads - boxes_top,
        });

        let mut k = 0;
        while k < self.d.items.len() {
            k = self.item(canvas, k);
        }

        // Unclosed bars run to the end.
        let end = self.y + 10.0;
        self.bottom = end;
        // The heads stay over the lifelines, not over the feet below them.
        self.band = heads_band.map(|rect| crate::map::Band {
            rect,
            edge: crate::map::Edge::Top,
            // Over the first page: the next ones have heads of their own.
            over: crate::graph::Rect {
                x: rect.x,
                y: rect.y + rect.h,
                w: rect.w,
                h: (self.pages.first().map_or(end, |p| p.end) - rect.y - rect.h).max(0.0),
            },
        });
        for (column, open) in self.open_bars.iter_mut().enumerate() {
            for (depth, (start, fill, line)) in open.drain(..).enumerate() {
                self.bars.push(Bar {
                    column,
                    depth,
                    start,
                    end,
                    fill,
                    line,
                });
            }
        }
        self.lifelines(canvas, end);
        self.bars.sort_by_key(|b| b.depth);
        for bar in &self.bars {
            let x = self.x[bar.column] - BAR / 2.0 + BAR_SHIFT * bar.depth as f32;
            let rect = (x, bar.start, BAR, (bar.end - bar.start).max(4.0));
            // A bar is its participant's.
            canvas.part_at(
                &self.column_names[bar.column],
                Some(self.cols[bar.column].line),
                |canvas| {
                    canvas.rect(
                        Layer::Bars,
                        rect,
                        0.0,
                        bar.fill,
                        Some(Stroke::new(skin.lifeline, 1.0)),
                    );
                    canvas.shape_of(bar.line, rect);
                },
            );
        }
        let mut bottom = end;
        if self.d.footbox {
            let mut tallest: f32 = 0.0;
            for i in 0..self.cols.len() {
                if self.life_end[i].is_none() && self.head_drawn[i] {
                    self.head(canvas, i, end, true);
                    tallest = tallest.max(self.cols[i].height);
                }
            }
            bottom += tallest;
        }
        // A box on each page, from its top to under its feet; its title
        // on a page after the first is its words again.
        let mut pages = Vec::with_capacity(self.pages.len() + 1);
        let mut page_top = boxes_top;
        for p in &self.pages {
            pages.push((page_top, p.below));
            page_top = p.top;
        }
        pages.push((page_top, bottom));
        let bands = self.box_bands();
        let mut grounds = Vec::new();
        for b in &self.boxes {
            let part = self.names.group_box(b.of);
            // Inside another, it keeps the padding of those around it that
            // end at the same column clear, and starts under their titles.
            let (inset_left, inset_right) = inset(&self.boxes, b, skin.box_padding);
            let left =
                self.x[b.first] - self.cols[b.first].half() - (self.pad_left[b.first] - inset_left);
            let right =
                self.x[b.last] + self.cols[b.last].half() + (self.pad_right[b.last] - inset_right);
            let offset = bands.get(b.depth).copied().unwrap_or(0.0);
            for (page, &(top, under)) in pages.iter().enumerate() {
                let top = top + offset;
                let rect = (left, top, right - left, under + 5.0 - top);
                canvas.part_at(part, Some(b.line), |canvas| {
                    canvas.rect(
                        Layer::Background,
                        rect,
                        skin.round,
                        b.look.fill,
                        Some(Stroke::new(b.look.border, b.look.thickness)),
                    );
                });
                if let Some(fill) = b.look.fill {
                    grounds.push((
                        b.depth,
                        crate::map::Ground {
                            rect: crate::graph::Rect {
                                x: rect.0,
                                y: rect.1,
                                w: rect.2,
                                h: rect.3,
                            },
                            // As the canvas paints it: gray in monochrome.
                            fill: if skin.monochrome { fill.gray() } else { fill },
                        },
                    ));
                }
                let before = canvas.echo(page > 0);
                canvas.part_at(part, Some(b.line), |canvas| {
                    canvas.text(
                        Layer::Background,
                        &b.title,
                        ((left + right) / 2.0, top + 4.0),
                        Align::Center,
                    );
                });
                canvas.echo(before);
            }
        }
        // An inner box first: what looks for the ground under a point
        // finds the box it stands in, not the one around that.
        grounds.sort_by_key(|(depth, _)| std::cmp::Reverse(*depth));
        self.grounds
            .extend(grounds.into_iter().map(|(_, ground)| ground));
        // After the boxes: both sit on the background layer, and a box is
        // a full-height fill. Later in that layer paints on top, still
        // under the lifelines. Outer highlights were closed last, so they
        // are drawn first and an inner one covers them.
        self.paint_highlights(canvas);

        // What spans the whole width.
        let (mut left, mut right) = canvas.width_span();
        right = right.max(left + self.min_width).max(self.right_edge);
        left = left.min(0.0);
        canvas.include(left, content_top);
        canvas.include(right, content_top);
        self.annotations.draw(canvas);
        let dividers = std::mem::take(&mut self.dividers);
        for (cy, label, line, part) in dividers {
            canvas.tie(Some(line));
            canvas.part_at(&part, Some(line), |canvas| {
                self.divider(canvas, cy, &label, left, right)
            });
        }
        canvas.tie(None);
    }

    /// Draws the item at `k` (and the note beside it); the next item.
    pub(super) fn item(&mut self, canvas: &mut Canvas, k: usize) -> usize {
        let d = self.d;
        let item = &d.items[k];
        // A duration is drawn over what came before: the row goes on. In
        // PlantUML a note leaves the message before it the last arrow: a
        // bar opened or a participant destroyed after the note starts or
        // ends at that message ([`Diagram::through_notes`]).
        let passes = match item {
            Item::Activate { .. }
            | Item::Deactivate { .. }
            | Item::Destroy { .. }
            | Item::Duration { .. } => true,
            Item::Note(_) => d.through_notes,
            _ => false,
        };
        if matches!(item, Item::Note(_)) {
            self.noted = true;
        }
        if !passes {
            self.last_arrow = None;
            if !matches!(item, Item::Message(_) | Item::Note(_)) {
                self.level = None;
            }
        }
        // What this line alone draws is tied to it; a group's words are
        // drawn where it ends, and tied there.
        canvas.tie(match item {
            Item::Message(m) => Some(m.line),
            Item::Note(note) => Some(note.text.line),
            Item::Delay { line, .. } => Some(*line),
            Item::Ref { text, .. } => Some(text.line),
            Item::NewPage { line, .. } | Item::Duration { line, .. } => Some(*line),
            _ => None,
        });
        // In its element: a group's frame is drawn where it ends.
        let part = match item {
            Item::GroupEnd { .. } => self.groups.last().map(|g| g.part.clone()),
            // The cross that ends a lifeline is its participant's.
            Item::Destroy { participant, .. } => {
                Some(self.names.participant(*participant).to_owned())
            }
            _ => Some(self.names.item(k).to_owned()),
        }
        .unwrap_or_default();
        let part_line = match item {
            Item::Message(m) => Some(m.line),
            Item::Note(note) => Some(note.line),
            Item::GroupStart { line, .. } => Some(*line),
            Item::GroupEnd { .. } => self.groups.last().map(|g| g.line),
            Item::Divider { label } => Some(label.line),
            Item::Delay { line, .. } => Some(*line),
            Item::Ref { text, .. } => Some(text.line),
            Item::Destroy { participant, .. } => self
                .col_of
                .get(*participant)
                .copied()
                .flatten()
                .map(|c| self.cols[c].line),
            Item::NewPage { line, .. } | Item::Duration { line, .. } => Some(*line),
            _ => None,
        };
        let next = canvas.part_at(&part, part_line, |canvas| self.item_of(canvas, k));
        canvas.tie(None);
        next
    }

    pub(super) fn item_of(&mut self, canvas: &mut Canvas, k: usize) -> usize {
        let d = self.d;
        let item = &d.items[k];
        match item {
            Item::Message(m) => {
                let note = match d.items.get(k + 1) {
                    Some(Item::Note(note)) if matches!(note.place, NotePlace::Message(_)) => {
                        Some(note)
                    }
                    _ => None,
                };
                let below = self.share(k, self.beside[k]);
                self.message(canvas, k, m, note);
                self.y = self.y.max(below.unwrap_or(self.y));
                return k + if note.is_some() { 2 } else { 1 };
            }
            Item::Note(note) => {
                let below = self.share(k, self.beside[k]);
                self.note(canvas, k, note);
                self.y = self.y.max(below.unwrap_or(self.y));
            }
            Item::GroupStart { line, .. } => {
                if let Measured::Group {
                    header,
                    label,
                    tab: tab_fill,
                    fill,
                } = &self.measured[k]
                {
                    let (header, label, tab_fill, fill) =
                        (header.clone(), label.clone(), *tab_fill, *fill);
                    let top = self.y + 7.0;
                    let tab = header.height + 4.0;
                    self.y = top + tab.max(label.height + 4.0);
                    self.groups.push(OpenGroup {
                        top,
                        header,
                        label,
                        tab: tab_fill,
                        fill,
                        line: *line,
                        part: self.names.item(k).to_owned(),
                        elses: Vec::new(),
                        else_fills: Vec::new(),
                        lo: f32::INFINITY,
                        hi: f32::NEG_INFINITY,
                        cols: None,
                        edge: [false; 2],
                    });
                }
            }
            Item::GroupElse { line, .. } => {
                if let Measured::Else { label, fill } = &self.measured[k] {
                    let (label, fill) = (label.clone(), *fill);
                    let y = self.y + 7.0;
                    self.y = y + if label.is_empty() {
                        3.0
                    } else {
                        label.height + 2.0
                    };
                    if let Some(g) = self.groups.last_mut() {
                        g.elses.push((y, label, *line));
                        g.else_fills.push(fill);
                    }
                }
            }
            Item::GroupEnd { .. } => self.group_end(canvas),
            Item::Divider { label: written } => {
                if let Measured::Label(label) = &self.measured[k] {
                    let label = label.clone();
                    let h = label.height + 6.0;
                    let cy = self.y + 10.0 + h / 2.0;
                    self.dividers
                        .push((cy, label, written.line, self.names.item(k).to_owned()));
                    self.y = cy + h / 2.0 + 7.0;
                }
            }
            Item::Delay { .. } => {
                if let Measured::Label(label) = &self.measured[k] {
                    let label = label.clone();
                    let start = self.y + 5.0;
                    let end = start + 20.0 + label.height;
                    let (x, clear) = self.delay_x(label.width);
                    canvas.text(Layer::Front, &label, (x, start + 10.0), Align::Center);
                    // Over the lifelines, the dotted lines stop short of them;
                    // the room between two is found by drawing ([`room`]).
                    // A delay without words leaves its lifelines whole.
                    let words = (!clear && !label.is_empty()).then_some([
                        x - label.width / 2.0 - DELAY_ROOM,
                        start + 10.0 - DELAY_ROOM / 2.0,
                        x + label.width / 2.0 + DELAY_ROOM,
                        start + 10.0 + label.height + DELAY_ROOM / 2.0,
                    ]);
                    if let Some([left, top, right, bottom]) = words {
                        self.drawn.delays.push(room::Delay {
                            width: right - left,
                            top,
                            bottom,
                        });
                    }
                    self.delays.push((start, end, words));
                    self.y = end;
                }
            }
            Item::Space { height, .. } => self.y += height.unwrap_or(20.0),
            Item::Ref { over, .. } => self.reference(canvas, k, over),
            Item::Activate {
                participant, line, ..
            } => {
                let c = self.col(*participant);
                let start = self.lifecycle_y(c);
                let fill = match self.measured[k] {
                    Measured::Activate { fill } => fill,
                    _ => self.skin.activation_fill,
                };
                self.open_bars[c].push((start, fill, *line));
            }
            Item::Deactivate { participant, .. } => {
                let c = self.col(*participant);
                let mut end = self.lifecycle_y(c);
                // A bar opened at the message before the notes stays open
                // across them, as PlantUML draws it: it ends below them.
                if self.noted
                    && self.open_bars[c]
                        .last()
                        .is_some_and(|&(start, ..)| start == end)
                {
                    end = self.y;
                }
                if let Some((start, fill, line)) = self.open_bars[c].pop() {
                    let depth = self.open_bars[c].len();
                    self.bars.push(Bar {
                        column: c,
                        depth,
                        start,
                        end,
                        fill,
                        line,
                    });
                }
            }
            Item::RectStart { .. } => {
                let fill = match self.measured[k] {
                    Measured::Rect { fill } => fill,
                    _ => None,
                };
                self.open_rects.push(OpenRect {
                    top: self.y,
                    fill,
                    lo: f32::INFINITY,
                    hi: f32::NEG_INFINITY,
                });
            }
            Item::RectEnd { .. } => {
                if let Some(open) = self.open_rects.pop() {
                    let bottom = self.y;
                    let held = open.lo <= open.hi;
                    let (left, right) = if held {
                        (open.lo - RECT_PAD, open.hi + RECT_PAD)
                    } else {
                        let last = self.x.len() - 1;
                        (
                            self.x[0] - self.cols[0].half() - RECT_PAD,
                            self.x[last] + self.cols[last].half() + RECT_PAD,
                        )
                    };
                    self.highlights.push(Highlight {
                        top: open.top,
                        bottom,
                        left,
                        right,
                        fill: open.fill,
                    });
                    // What holds it holds it all; one that holds nothing
                    // widens no frame around it to the participants.
                    if held {
                        self.touch(left, right);
                    }
                    self.y = bottom + 4.0;
                }
            }
            Item::Destroy { participant, .. } => {
                let c = self.col(*participant);
                let at = match self.last_arrow {
                    Some((y, cols)) if cols.contains(&Some(c)) => y,
                    _ => {
                        self.y += 12.0;
                        self.y
                    }
                };
                let x = self.x[c];
                let stroke = Stroke::new(self.skin.destroy, 2.0);
                canvas.line(
                    Layer::Front,
                    (x - 9.0, at - 9.0),
                    (x + 9.0, at + 9.0),
                    stroke,
                );
                canvas.line(
                    Layer::Front,
                    (x - 9.0, at + 9.0),
                    (x + 9.0, at - 9.0),
                    stroke,
                );
                for (depth, (start, fill, line)) in self.open_bars[c].drain(..).enumerate() {
                    self.bars.push(Bar {
                        column: c,
                        depth,
                        start,
                        end: at,
                        fill,
                        line,
                    });
                }
                if self.life_end[c].is_none() {
                    self.life_end[c] = Some(at);
                }
                self.y = self.y.max(at + 12.0);
            }
            Item::NewPage { .. } => self.new_page(canvas, k),
            Item::Duration { from, to, .. } => self.duration(canvas, k, from, to),
        }
        k + 1
    }

    /// From the top of a page's boxes down: where the boxes of each depth
    /// start, under the titles of those around them, and last where the
    /// heads start. Empty without boxes.
    pub(super) fn box_bands(&self) -> Vec<f32> {
        if self.boxes.is_empty() {
            return Vec::new();
        }
        let deepest = self.boxes.iter().map(|b| b.depth).max().unwrap_or(0);
        let mut bands = vec![0.0];
        for depth in 0..=deepest {
            let title = self
                .boxes
                .iter()
                .filter(|b| b.depth == depth)
                .map(|b| b.title.height)
                .fold(0.0, f32::max);
            let below = bands.last().copied().unwrap_or(0.0);
            bands.push(below + title + if title > 0.0 { 8.0 } else { 5.0 });
        }
        bands
    }

    /// Teoz's `{start} <-> {end} : words`: an arrow up and down from the
    /// height of one anchored message to the other's, at the middle of the
    /// first, its words beside it. It takes no room of its own.
    pub(super) fn duration(&mut self, canvas: &mut Canvas, k: usize, from: &str, to: &str) {
        let (Some(&(y0, x)), Some(&(y1, _))) = (self.anchors.get(from), self.anchors.get(to))
        else {
            return;
        };
        let label = match &self.measured[k] {
            Measured::Label(label) => label.clone(),
            _ => Block::empty(),
        };
        let stroke = Stroke::new(self.skin.arrow, self.skin.arrow_thickness);
        let (top, bottom) = (y0.min(y1), y0.max(y1));
        // A piece on each page it crosses, as Teoz draws one: the head up
        // on the first, the head down on the last.
        let mut pieces = Vec::new();
        let mut from = top;
        for p in self
            .pages
            .iter()
            .filter(|p| p.end > top && p.resume < bottom)
        {
            pieces.push((from, p.end));
            from = p.resume;
        }
        pieces.push((from, bottom));
        for &(a, b) in &pieces {
            canvas.line(Layer::Front, (x, a), (x, b), stroke);
        }
        // A head drawn pointing right, turned down and up.
        for (tip, turn) in [((x, bottom), (0.0, 1.0)), ((x, top), (0.0, -1.0))] {
            self.arrow_end(
                canvas,
                tip,
                1.0,
                Head::Filled,
                Mark::None,
                stroke,
                Some(turn),
            );
        }
        // The words beside the longest piece, where they have room.
        let (a, b) = pieces
            .iter()
            .copied()
            .max_by(|p, q| (p.1 - p.0).total_cmp(&(q.1 - q.0)))
            .unwrap_or((top, bottom));
        canvas.text(
            Layer::Front,
            &label,
            (x + 6.0, (a + b - label.height) / 2.0),
            Align::Left,
        );
    }

    /// `newpage`: this page ends, with its feet, and the next starts under
    /// it with its title, its boxes and the heads again; the bars open now
    /// go on.
    pub(super) fn new_page(&mut self, canvas: &mut Canvas, k: usize) {
        let title = match &self.measured[k] {
            Measured::Label(title) => title.clone(),
            _ => Block::empty(),
        };
        let end = self.y + 10.0;
        let live: Vec<usize> = (0..self.cols.len())
            .filter(|&c| self.head_drawn[c] && self.life_end[c].is_none())
            .collect();
        let mut feet: f32 = 0.0;
        if self.d.footbox {
            for &c in &live {
                self.head(canvas, c, end, true);
                feet = feet.max(self.cols[c].height);
            }
        }
        let below = end + feet;
        let mut top = below + PAGE_GAP;
        // Over the heads alive, or over all of them when none is.
        let spanned = if live.is_empty() {
            (0..self.cols.len()).collect()
        } else {
            live.clone()
        };
        if let (false, Some(&first), Some(&last)) =
            (title.is_empty(), spanned.first(), spanned.last())
        {
            let left = self.x[first] - self.cols[first].half();
            let right = self.x[last] + self.cols[last].half();
            canvas.text(
                Layer::Front,
                &title,
                ((left + right) / 2.0, top),
                Align::Center,
            );
            top += title.height + 8.0;
        }
        let boxes_top = top;
        top += self.box_bands().last().copied().unwrap_or(0.0);
        let heads = live
            .iter()
            .map(|&c| self.cols[c].height)
            .fold(0.0, f32::max);
        for &c in &live {
            let head_top = top + heads - self.cols[c].height;
            self.head_drawn_again(canvas, c, head_top, false, true);
        }
        let resume = top + heads;
        for (column, open) in self.open_bars.iter_mut().enumerate() {
            for (depth, (start, fill, line)) in open.iter_mut().enumerate() {
                self.bars.push(Bar {
                    column,
                    depth,
                    start: *start,
                    end,
                    fill: *fill,
                    line: *line,
                });
                *start = resume;
            }
        }
        self.pages.push(PageBreak {
            end,
            below,
            top: boxes_top,
            resume,
        });
        self.y = resume + 3.0;
    }

    /// The `rect` highlights, each as wide as what it holds.
    pub(super) fn paint_highlights(&self, canvas: &mut Canvas) {
        for band in self.highlights.iter().rev() {
            let (left, right) = (band.left, band.right);
            let Some(fill) = band.fill else {
                continue;
            };
            let height = band.bottom - band.top;
            if height <= 0.0 {
                continue;
            }
            canvas.plain(|canvas| {
                canvas.rect(
                    Layer::Background,
                    (left, band.top, right - left, height),
                    0.0,
                    Some(fill),
                    None,
                );
            });
        }
    }

    /// Where an activation change of column `c` happens: at the arrow of
    /// the message right before it, if that message touched `c`.
    pub(super) fn lifecycle_y(&self, c: usize) -> f32 {
        match self.last_arrow {
            Some((y, cols)) if cols.contains(&Some(c)) => y,
            _ => self.y,
        }
    }
}
