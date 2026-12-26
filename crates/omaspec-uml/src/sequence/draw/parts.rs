//! Drawing notes, references, groups, dividers, lifelines, and participant heads.

use super::*;

impl<'a> Drawer<'a> {
    pub(super) fn note(&mut self, canvas: &mut Canvas, k: usize, note: &Note) {
        let (text, mut width, height, fill, gradient) = match &self.measured[k] {
            Measured::Note {
                text,
                width,
                height,
                fill,
                gradient,
            } => (text.clone(), *width, *height, *fill, *gradient),
            _ => return,
        };
        let last = self.cols.len() - 1;
        // The lifeline a note stands beside, and on which side.
        let mut beside: Option<(usize, bool)> = None;
        let held: Vec<usize> = match note.place {
            NotePlace::LeftOf(p) | NotePlace::RightOf(p) => vec![self.col(p)],
            NotePlace::Over(a, b) => {
                let (a, b) = (self.col(a), self.col(b));
                (a.min(b)..=a.max(b)).collect()
            }
            NotePlace::Across => (0..=last).collect(),
            NotePlace::Message(_) => Vec::new(),
        };
        let x = match note.place {
            NotePlace::LeftOf(p) => {
                let c = self.col(p);
                beside = Some((c, false));
                self.bar_edge(c, Side::Left, 0) - 5.0 - width
            }
            NotePlace::RightOf(p) => {
                let c = self.col(p);
                beside = Some((c, true));
                self.bar_edge(c, Side::Right, 0) + 5.0
            }
            NotePlace::Over(a, b) => {
                let (a, b) = (self.col(a), self.col(b));
                let (lo, hi) = (a.min(b), a.max(b));
                let (x, w) = over_span(&self.x, lo, hi, width);
                width = w;
                x
            }
            NotePlace::Across => {
                let (x, w) = over_span(&self.x, 0, last, width);
                width = w;
                x
            }
            // Beside a message, drawn with it.
            NotePlace::Message(_) => return,
        };
        let top = self.y;
        let y = self.y + 7.0;
        draw_note(
            canvas,
            self.skin,
            note.shape,
            (x, y, width, height),
            &text,
            fill,
            gradient,
        );
        // A step of a play of its own, lit as a message is (REQ-106). One
        // beside what stands before it (`/`) reaches at least as far down,
        // so the veil does not climb back over it.
        let before = self
            .steps
            .iter()
            .chain(&self.note_steps)
            .map(|step| step.bottom)
            .fold(0.0, f32::max);
        self.note_steps.push(Step {
            line: note.line,
            points: Vec::new(),
            top,
            bottom: if note.together {
                (y + height + 3.0).max(before)
            } else {
                y + height + 3.0
            },
            also: vec![[x, y, width, height]],
            label: None,
            states: Vec::new(),
        });
        if let Some((column, right)) = beside {
            self.drawn.notes.push(room::Note {
                column,
                right,
                at: [x, y, x + width, y + height],
            });
        }
        self.touch(x, x + width);
        self.hold(&held, [false; 2]);
        self.y = y + height + 3.0;
    }

    pub(super) fn reference(&mut self, canvas: &mut Canvas, k: usize, list: &[usize]) {
        let skin = self.skin;
        let (text, header, fill, gradient) = match &self.measured[k] {
            Measured::Ref {
                text,
                header,
                fill,
                gradient,
            } => (text.clone(), header.clone(), *fill, *gradient),
            _ => return,
        };
        let cols: Vec<usize> = list.iter().map(|&p| self.col(p)).collect();
        let lo = cols.iter().copied().min().unwrap_or(0);
        let hi = cols.iter().copied().max().unwrap_or(0);
        let wanted = (text.width + 20.0).max(header.width + 30.0);
        let (x, w) = over_span(&self.x, lo, hi, wanted);
        let top = self.y + 7.0;
        let tab_h = header.height + 4.0;
        let h = tab_h + text.height + 10.0;
        let border = Stroke::new(skin.reference.border, skin.reference.thickness);
        canvas.gradient(gradient, |canvas| {
            canvas.rect(Layer::Front, (x, top, w, h), skin.round, fill, Some(border));
        });
        let tab_w = header.width + 18.0;
        canvas.polygon(
            Layer::Front,
            &tab(x, top, tab_w, tab_h),
            skin.reference_header_fill,
            Some(border),
        );
        canvas.text(Layer::Front, &header, (x + 6.0, top + 2.0), Align::Left);
        canvas.text(
            Layer::Front,
            &text,
            (x + w / 2.0, top + tab_h + 5.0),
            Align::Center,
        );
        self.touch(x, x + w);
        self.hold(&(lo..=hi).collect::<Vec<_>>(), [false; 2]);
        self.y = top + h + 3.0;
    }

    pub(super) fn group_end(&mut self, canvas: &mut Canvas) {
        let Some(g) = self.groups.pop() else {
            return;
        };
        let skin = self.skin;
        let bottom = self.y + 7.0;
        let (lo, hi) = if g.lo <= g.hi {
            (g.lo, g.hi)
        } else {
            (self.x[0], self.x[self.x.len() - 1])
        };
        let tab_w = g.header.width + 18.0;
        let tab_h = g.header.height + 4.0;
        // A message from the left edge enters it there.
        let left = if g.edge[0] {
            (lo - FRAME).max(0.0)
        } else {
            lo - FRAME
        };
        let mut right = (hi + FRAME).max(left + tab_w + 10.0);
        if !g.label.is_empty() {
            right = right.max(left + tab_w + 5.0 + g.label.width + 10.0);
        }
        for (_, label, _) in &g.elses {
            right = right.max(left + label.width + 15.0);
        }
        // A message to the right edge leaves it there.
        if g.edge[1] {
            right = right.min(self.right_edge).max(left + tab_w + 10.0);
        }
        let border = Stroke::new(skin.group_border, skin.group_thickness);
        canvas.rect(
            Layer::Frames,
            (left, g.top, right - left, bottom - g.top),
            0.0,
            None,
            Some(border),
        );
        // The tab and the labels above activation bars.
        canvas.polygon(
            Layer::Front,
            &tab(left, g.top, tab_w, tab_h),
            g.tab,
            Some(border),
        );
        // Each part's color behind it (`alt #LightBlue`, `else #Pink`),
        // painted with the highlights, under the lifelines.
        let tops = std::iter::once(g.top).chain(g.elses.iter().map(|(y, _, _)| *y));
        let bottoms = g
            .elses
            .iter()
            .map(|(y, _, _)| *y)
            .chain(std::iter::once(bottom));
        let fills = std::iter::once(g.fill).chain(g.else_fills.iter().copied());
        for ((top, end), fill) in tops.zip(bottoms).zip(fills) {
            if fill.is_some() {
                self.highlights.push(Highlight {
                    top,
                    bottom: end,
                    left,
                    right,
                    fill,
                });
            }
        }
        canvas.tie(Some(g.line));
        canvas.text(
            Layer::Front,
            &g.header,
            (left + 6.0, g.top + 2.0),
            Align::Left,
        );
        canvas.text(
            Layer::Front,
            &g.label,
            (
                left + tab_w + 5.0,
                g.top + 2.0 + (g.header.height - g.label.height).max(0.0) / 2.0,
            ),
            Align::Left,
        );
        for (y, label, line) in &g.elses {
            canvas.line(
                Layer::Frames,
                (left, *y),
                (right, *y),
                Stroke::new(skin.group_border, 1.0).dashed(2.0, 2.0),
            );
            canvas.tie(Some(*line));
            canvas.text(Layer::Front, label, (left + 5.0, *y + 1.0), Align::Left);
        }
        canvas.tie(None);
        let mut words = Vec::new();
        if !g.label.is_empty() {
            let from = left + tab_w + 5.0;
            words.push([
                from,
                g.top + 2.0,
                from + g.label.width,
                g.top + 2.0 + g.label.height,
            ]);
        }
        for (y, label, _) in &g.elses {
            if !label.is_empty() {
                words.push([
                    left + 5.0,
                    *y + 1.0,
                    left + 5.0 + label.width,
                    *y + 1.0 + label.height,
                ]);
            }
        }
        self.drawn.frames.push(room::Frame {
            left,
            right,
            top: g.top,
            bottom,
            words,
            held: g.cols,
            edge: g.edge,
        });
        self.y = bottom;
        self.touch(left, right);
        if let Some((lo, hi)) = g.cols {
            self.hold(&[lo, hi], g.edge);
        }
    }

    pub(super) fn divider(
        &self,
        canvas: &mut Canvas,
        cy: f32,
        label: &Block,
        left: f32,
        right: f32,
    ) {
        let skin = self.skin;
        let look = &skin.divider;
        canvas.gradient(look.gradient, |canvas| {
            canvas.rect(
                Layer::Front,
                (left, cy - 1.5, right - left, 3.0),
                0.0,
                look.fill,
                Some(Stroke::new(look.border, look.thickness)),
            );
        });
        if label.width > 0.0 {
            let w = label.width + 12.0;
            let h = label.height + 6.0;
            let middle = (left + right) / 2.0;
            canvas.gradient(look.gradient, |canvas| {
                canvas.rect(
                    Layer::Front,
                    (middle - w / 2.0, cy - h / 2.0, w, h),
                    skin.round,
                    look.fill,
                    Some(Stroke::new(look.border, 2.0 * look.thickness)),
                );
            });
            canvas.text(
                Layer::Front,
                label,
                (middle, cy - label.height / 2.0),
                Align::Center,
            );
        }
    }

    pub(super) fn lifelines(&self, canvas: &mut Canvas, end: f32) {
        let skin = self.skin;
        let line = Stroke::new(skin.lifeline, skin.lifeline_thickness);
        let dashed = if skin.lifeline_solid {
            line
        } else {
            line.dashed(5.0, 5.0)
        };
        let dotted = Stroke::new(skin.lifeline, skin.lifeline_thickness.max(1.0)).dashed(1.0, 4.0);
        for c in 0..self.cols.len() {
            if !self.head_drawn[c] {
                continue;
            }
            // A lifeline is its participant's.
            canvas.part_at(&self.column_names[c], Some(self.cols[c].line), |canvas| {
                self.lifeline(canvas, c, end, (dashed, dotted))
            });
        }
    }

    /// Column `c`'s lifeline, down to `end` but where it ends earlier;
    /// `dashed` where it runs, `dotted` over a delay.
    pub(super) fn lifeline(
        &self,
        canvas: &mut Canvas,
        c: usize,
        end: f32,
        (dashed, dotted): (Stroke, Stroke),
    ) {
        let x = self.x[c];
        let mut y = self.life_start[c];
        let stop = self.life_end[c].unwrap_or(end);
        // Between pages it does not run; past a page it starts below.
        let mut breaks: Vec<(f32, f32, Break)> = self
            .delays
            .iter()
            .map(|&(d0, d1, words)| (d0, d1, Break::Delay(words)))
            .chain(self.pages.iter().map(|p| (p.end, p.resume, Break::Page)))
            .collect();
        breaks.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (d0, d1, kind) in breaks {
            let Break::Delay(words) = kind else {
                if d0 > y && y < stop {
                    canvas.line(Layer::Lifelines, (x, y), (x, d0.min(stop)), dashed);
                }
                y = y.max(d1);
                continue;
            };
            if d1 <= y || d0 >= stop {
                continue;
            }
            if d0 > y {
                canvas.line(Layer::Lifelines, (x, y), (x, d0), dashed);
            }
            let (from, to) = (d0.max(y), d1.min(stop));
            match words {
                Some([left, top, right, bottom]) if x > left && x < right => {
                    if top > from {
                        canvas.line(Layer::Lifelines, (x, from), (x, top), dotted);
                    }
                    if to > bottom {
                        canvas.line(Layer::Lifelines, (x, bottom), (x, to), dotted);
                    }
                }
                _ => canvas.line(Layer::Lifelines, (x, from), (x, to), dotted),
            }
            y = to;
        }
        if stop > y {
            canvas.line(Layer::Lifelines, (x, y), (x, stop), dashed);
        }
    }

    /// Draws column `c`'s head with its top at `top`; at the bottom the
    /// label of an icon goes above it. A linked head is a link. Gives
    /// where its name stands, and the fill under the name (none under a
    /// figure, where it stands on the paper).
    pub(super) fn head(
        &self,
        canvas: &mut Canvas,
        c: usize,
        top: f32,
        bottom: bool,
    ) -> (crate::graph::Rect, Paint) {
        self.head_drawn_again(canvas, c, top, bottom, bottom)
    }

    /// [`Self::head_shape_drawn`] in its participant's element.
    pub(super) fn head_drawn_again(
        &self,
        canvas: &mut Canvas,
        c: usize,
        top: f32,
        bottom: bool,
        again: bool,
    ) -> (crate::graph::Rect, Paint) {
        // Its id on its head, not on the lifeline under it; a linked head
        // is a link, drawn in no part, and its lifeline keeps the id.
        let linked = (0..self.d.participants.len())
            .any(|p| self.col_of[p] == Some(c) && self.d.participants[p].link.is_some());
        if !linked {
            canvas.id_on(&self.column_names[c], Layer::Front);
        }
        canvas.part_at(&self.column_names[c], Some(self.cols[c].line), |canvas| {
            self.head_shape_drawn(canvas, c, top, bottom, again)
        })
    }

    /// [`Self::head`]; `again` where the name is drawn a second time, at
    /// the foot or on a page after the first.
    pub(super) fn head_shape_drawn(
        &self,
        canvas: &mut Canvas,
        c: usize,
        top: f32,
        bottom: bool,
        again: bool,
    ) -> (crate::graph::Rect, Paint) {
        // A participant's name is no one line's: many mention it, also
        // where a message's line creates it.
        let line = canvas.tie(None);
        // At the foot, or on a later page, it is the head's name again.
        let before = canvas.echo(again);
        let mut name = (crate::graph::Rect::default(), None);
        canvas.linked(self.cols[c].link.as_ref(), &[Layer::Front], |canvas| {
            name = self.head_shape(canvas, c, top, bottom);
        });
        canvas.echo(before);
        canvas.tie(line);
        name
    }

    pub(super) fn head_shape(
        &self,
        canvas: &mut Canvas,
        c: usize,
        top: f32,
        bottom: bool,
    ) -> (crate::graph::Rect, Paint) {
        let named = |cx: f32, top: f32, col: &Column| crate::graph::Rect {
            x: cx - col.label.width / 2.0,
            y: top,
            w: col.label.width,
            h: col.label.height,
        };
        let col = &self.cols[c];
        let skin = self.skin;
        let cx = self.x[c];
        let look = &col.look;
        let stroke = Some(Stroke::new(look.border, look.thickness));
        let text_h = col.stereo_h + col.label.height;
        let left = cx - col.half();
        if let Some((_, icon_h)) = icon(col.shape, skin.actor_style) {
            let (icon_top, text_top) = if bottom {
                (top + text_h + 3.0, top)
            } else {
                (top, top + icon_h + 3.0)
            };
            canvas.gradient(look.gradient, |canvas| {
                draw_icon(canvas, col.shape, skin.actor_style, cx, icon_top, look);
            });
            let (stereo_top, label_top) = self.stacked(col, text_top);
            stereotype(canvas, col, cx, stereo_top);
            canvas.text(Layer::Front, &col.label, (cx, label_top), Align::Center);
            return (named(cx, label_top, col), None);
        }
        let rx = skin.round;
        let (w, h) = (col.width, col.height);
        let text_top = canvas.gradient(look.gradient, |canvas| match col.shape {
            Shape::Collections => {
                canvas.rect(
                    Layer::Front,
                    (left + 4.0, top, w - 4.0, h - 4.0),
                    rx,
                    look.fill,
                    stroke,
                );
                canvas.rect(
                    Layer::Front,
                    (left, top + 4.0, w - 4.0, h - 4.0),
                    rx,
                    look.fill,
                    stroke,
                );
                top + 4.0 + HEAD_PAD
            }
            Shape::Queue => {
                let r = 5.0;
                let (l, rr, t, b) = (left, left + w, top, top + h);
                let d = format!(
                    "M{},{} L{},{} A{},{} 0 0 1 {},{} L{},{} A{},{} 0 0 1 {},{} Z",
                    n(l + r),
                    n(t),
                    n(rr - r),
                    n(t),
                    n(r),
                    n(h / 2.0),
                    n(rr - r),
                    n(b),
                    n(l + r),
                    n(b),
                    n(r),
                    n(h / 2.0),
                    n(l + r),
                    n(t)
                );
                canvas.path(Layer::Front, &d, (l, t, rr, b), look.fill, stroke);
                let cap = format!(
                    "M{},{} A{},{} 0 0 0 {},{}",
                    n(rr - r),
                    n(t),
                    n(r),
                    n(h / 2.0),
                    n(rr - r),
                    n(b)
                );
                canvas.path(Layer::Front, &cap, (rr - 2.0 * r, t, rr, b), None, stroke);
                top + HEAD_PAD
            }
            _ => {
                canvas.rect(Layer::Front, (left, top, w, h), rx, look.fill, stroke);
                top + HEAD_PAD
            }
        });
        let middle = if col.shape == Shape::Collections || col.shape == Shape::Queue {
            cx - 2.0
        } else {
            cx
        };
        let (stereo_top, label_top) = self.stacked(col, text_top);
        stereotype(canvas, col, middle, stereo_top);
        canvas.text_across(
            Layer::Front,
            &col.label,
            (middle, label_top),
            Align::Center,
            (left, left + w),
        );
        (named(middle, label_top, col), look.fill)
    }

    /// Where a head's stereotype and its name stand, from `top` down: the
    /// stereotype over the name, or under it with `stereotypePosition
    /// bottom`.
    pub(super) fn stacked(&self, col: &Column, top: f32) -> (f32, f32) {
        if self.skin.stereotype_below {
            (top + col.label.height, top)
        } else {
            (top, top + col.stereo_h)
        }
    }
}
