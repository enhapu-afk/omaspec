//! Drawing sequence messages, self-loops, arrow lines, and arrowheads.

use super::*;

impl<'a> Drawer<'a> {
    pub(super) fn message(
        &mut self,
        canvas: &mut Canvas,
        k: usize,
        m: &Message,
        note: Option<&Note>,
    ) {
        let skin = self.skin;
        let d = self.d;
        let (text, number, color) = match &self.measured[k] {
            Measured::Message {
                text,
                number,
                color,
            } => (text.clone(), number.clone(), *color),
            _ => return,
        };
        let (from, to) = (self.end_col(m.from), self.end_col(m.to));
        // Bars the following items open count already: on the receiver,
        // and for the frames around, on the sender.
        let opened = |column: Option<usize>| {
            d.items[k + 1..]
                .iter()
                .enumerate()
                // A note beside the message is drawn with it.
                .skip_while(|(at, i)| {
                    *at == 0
                        && matches!(i, Item::Note(note) if matches!(note.place, NotePlace::Message(_)))
                })
                .map(|(_, i)| i)
                // In PlantUML across the notes after it too, as the bar
                // starts at the message.
                .take_while(|i| match i {
                    Item::Activate { .. } | Item::Deactivate { .. } | Item::Destroy { .. } => true,
                    Item::Note(_) => d.through_notes,
                    _ => false,
                })
                .filter(|i| matches!(i, Item::Activate { participant, .. } if Some(self.col(*participant)) == column))
                .count()
        };
        let opening = opened(to);
        let created = to.filter(|&c| self.cols[c].created_by == Some(k) && !self.head_drawn[c]);

        let text_w = self.message_text_width(k);
        let text_h = text.height.max(number.height);
        let band_top = self.y;
        let points: Vec<(f32, f32)>;
        let top = self.y + 9.0;
        // An answer's words under its arrow, else over it.
        let below = self.words_below(k);
        let mut arrow_y = if below {
            top + 3.0
        } else {
            top + text_h + if text_h > 0.0 { 2.0 } else { 3.0 }
        };
        if let Some(c) = created {
            arrow_y = arrow_y.max(self.y + self.cols[c].height / 2.0 + 4.0);
        }
        // Under the arrow where it ends lowest, a slant or a head made.
        let mut words_top = if below { arrow_y + 3.0 } else { top };
        let mut after = arrow_y + 3.0;

        let stroke = Stroke::new(
            color.unwrap_or(skin.arrow),
            skin.arrow_thickness * if m.arrow.bold { 2.0 } else { 1.0 },
        );
        let stroke = if m.arrow.dashed {
            stroke.dashed(2.0, 2.0)
        } else {
            stroke
        };

        // Where the text goes, where the message runs (its notes stand
        // beside that), and how far the frames around reach for it.
        let (text_left, lo, hi, reach);
        // Where activations and a destruction right after it happen.
        let lifecycle_y;
        if let (Some(a), Some(b)) = (from, to)
            && a == b
        {
            let start = self.bar_edge(a, Side::Right, 0);
            let back = self.bar_edge(a, Side::Right, opening);
            let out = start.max(back) + LOOP_WIDTH;
            let bottom = arrow_y + LOOP_HEIGHT;
            canvas.polyline(
                Layer::Front,
                &[
                    (start, arrow_y),
                    (out, arrow_y),
                    (out, bottom),
                    (back, bottom),
                ],
                stroke,
            );
            self.arrow_end(
                canvas,
                (back, bottom),
                -1.0,
                m.arrow.head,
                m.arrow.end_mark,
                stroke,
                None,
            );
            if m.arrow.tail != Head::None || m.arrow.start_mark != Mark::None {
                self.arrow_end(
                    canvas,
                    (start, arrow_y),
                    -1.0,
                    m.arrow.tail,
                    m.arrow.start_mark,
                    stroke,
                    None,
                );
            }
            points = vec![
                (start, arrow_y),
                (out, arrow_y),
                (out, bottom),
                (back, bottom),
            ];
            text_left = start
                + self
                    .circled(k)
                    .map_or(TEXT_INSET, |keep| keep.max(TEXT_INSET));
            lo = self.x[a] - BAR / 2.0;
            hi = out.max(text_left + text_w);
            reach = (lo, hi);
            after = bottom + 3.0;
            lifecycle_y = bottom;
        } else {
            let place = |end: End, other: Option<usize>, receiving: bool, s: &Self| -> f32 {
                let toward = |c: usize, o: f32| if o >= s.x[c] { Side::Right } else { Side::Left };
                match end {
                    End::Participant(p) => {
                        let c = s.col(p);
                        let other_x = match other {
                            Some(o) => s.x[o],
                            None => match if receiving { m.from } else { m.to } {
                                End::Edge(Side::Left) | End::Short(Side::Left) => f32::NEG_INFINITY,
                                _ => f32::INFINITY,
                            },
                        };
                        if receiving && created == Some(c) {
                            let half = s.cols[c].half();
                            return if other_x < s.x[c] {
                                s.x[c] - half
                            } else {
                                s.x[c] + half
                            };
                        }
                        s.bar_edge(c, toward(c, other_x), if receiving { opening } else { 0 })
                    }
                    End::Edge(Side::Left) => 0.0,
                    End::Edge(Side::Right) => s.right_edge,
                    End::Short(side) => {
                        let c = other.unwrap_or(0);
                        let len = (text_w + MESSAGE_ROOM).max(30.0);
                        match side {
                            Side::Left => s.x[c] - len,
                            Side::Right => s.x[c] + len,
                        }
                    }
                }
            };
            let sx = place(m.from, to, false, self);
            let tx = place(m.to, from, true, self);
            let dir = if tx >= sx { 1.0 } else { -1.0 };
            // A slanted arrow reaches its receiver lower down, and what
            // happens there happens at that height; one with heads at both
            // ends falls toward the right, as PlantUML draws it.
            let low = arrow_y + m.slant;
            let (sy, ty) = if m.arrow.tail != Head::None && tx < sx {
                (low, arrow_y)
            } else {
                (arrow_y, low)
            };
            self.arrow_line(canvas, (sx, sy), (tx, ty), dir, m, stroke);
            points = vec![(sx, sy), (tx, ty)];
            after = after.max(low + 3.0);
            lifecycle_y = low;
            if below {
                words_top = low + 3.0;
            }
            let (l, r) = (sx.min(tx), sx.max(tx));
            // Clear of a head at either end.
            let head_at = |left_end: bool| {
                let (head, mark) = if (dir < 0.0) == left_end {
                    (m.arrow.head, m.arrow.end_mark)
                } else {
                    (m.arrow.tail, m.arrow.start_mark)
                };
                if head != Head::None || mark != Mark::None {
                    HEAD_LENGTH - 3.0
                } else {
                    0.0
                }
            };
            let aligned = match skin.message_align {
                MessageAlign::Left => l + TEXT_INSET + head_at(true),
                MessageAlign::Center => (l + r - text_w) / 2.0,
                MessageAlign::Right => r - TEXT_INSET - head_at(false) - text_w,
            };
            // Clear of the circle its number stands in at the arrow's start.
            text_left = match self.circled(k) {
                Some(keep) if dir > 0.0 => aligned.max(sx + keep),
                Some(keep) => aligned.min(sx - keep - text_w),
                None => aligned,
            };
            let ends: Vec<f32> = [from, to].iter().flatten().map(|&c| self.x[c]).collect();
            lo = ends
                .iter()
                .copied()
                .fold(f32::INFINITY, f32::min)
                .min(text_left);
            hi = ends
                .iter()
                .copied()
                .fold(f32::NEG_INFINITY, f32::max)
                .max(text_left + text_w);
            // The frames around keep their margin from what stands at either
            // end: the bars on its lifelines, those opened right after it
            // too, and the head of a participant it creates.
            let sending = opened(from);
            let extent = |c: usize| {
                if created == Some(c) {
                    let half = self.cols[c].half();
                    return (self.x[c] - half, self.x[c] + half);
                }
                let extra = if Some(c) == to { opening } else { sending };
                (
                    self.bar_edge(c, Side::Left, extra),
                    self.bar_edge(c, Side::Right, extra),
                )
            };
            reach = [from, to]
                .iter()
                .flatten()
                .map(|&c| extent(c))
                .fold((lo, hi), |(l, h), (a, b)| (l.min(a), h.max(b)));
        }
        if let (Some(anchor), Some(&(sx, sy)), Some(&(tx, _))) =
            (&m.anchor, points.first(), points.last())
        {
            self.anchors.insert(anchor.clone(), (sy, (sx + tx) / 2.0));
        }
        let mut reach = reach;
        if below {
            after = after.max(words_top + text_h + 3.0);
        }
        if self.d.numbers_circled {
            canvas.text(Layer::Front, &text, (text_left, words_top), Align::Left);
            // The number in a circle of the arrows' color at its start,
            // held by its band and by what holds the message.
            if !number.is_empty()
                && let Some(&(x, y)) = points.first()
            {
                let radius = circle_radius(&number);
                reach = (reach.0.min(x - radius), reach.1.max(x + radius));
                after = after.max(y + radius + 2.0);
                canvas.ellipse(
                    Layer::Front,
                    (x, y),
                    (radius, radius),
                    Some(color.unwrap_or(skin.arrow)),
                    None,
                );
                canvas.text(
                    Layer::Front,
                    &number,
                    (x, y - number.height / 2.0),
                    Align::Center,
                );
            }
        } else {
            canvas.text(Layer::Front, &number, (text_left, words_top), Align::Left);
            let gap = if number.is_empty() {
                0.0
            } else {
                number.width + 4.0
            };
            canvas.text(
                Layer::Front,
                &text,
                (text_left + gap, words_top),
                Align::Left,
            );
        }
        self.touch(reach.0, reach.1);
        let ends: Vec<usize> = [from, to].into_iter().flatten().collect();
        let edge = |side: Side| [m.from, m.to].contains(&End::Edge(side));
        self.hold(&ends, [edge(Side::Left), edge(Side::Right)]);

        if let Some(c) = created {
            let head_top = arrow_y - self.cols[c].height / 2.0;
            self.head(canvas, c, head_top, false);
            self.head_drawn[c] = true;
            self.life_start[c] = head_top + self.cols[c].height;
            after = after.max(head_top + self.cols[c].height + 3.0);
        }

        // The note beside it, lit with it.
        let mut also = Vec::new();
        if let Some(note) = note
            && let Some(Measured::Note {
                text: note_text,
                width,
                height,
                fill,
                gradient,
            }) = self.measured.get(k + 1)
            && let NotePlace::Message(side) = note.place
        {
            // The note's words are its own line's, not the message's.
            canvas.tie(Some(note.text.line));
            let (width, height) = (*width, *height);
            // Beside the message and the bars at its ends.
            let nx = match side {
                Side::Left => reach.0 - 5.0 - width,
                Side::Right => reach.1 + 5.0,
            };
            let ny = self.y + 7.0;
            let ends = [from, to].into_iter().flatten();
            let column = match side {
                Side::Left => ends.min_by(|a, b| self.x[*a].total_cmp(&self.x[*b])),
                Side::Right => ends.max_by(|a, b| self.x[*a].total_cmp(&self.x[*b])),
            };
            if let Some(column) = column {
                self.drawn.notes.push(room::Note {
                    column,
                    right: side == Side::Right,
                    at: [nx, ny, nx + width, ny + height],
                });
            }
            // In a part of its own within the message's.
            let part = self.names.item(k + 1).to_owned();
            canvas.part_at(&part, Some(note.line), |canvas| {
                draw_note(
                    canvas,
                    skin,
                    note.shape,
                    (nx, ny, width, height),
                    note_text,
                    *fill,
                    *gradient,
                );
            });
            also.push([nx, ny, width, height]);
            self.touch(nx, nx + width);
            after = after.max(ny + height + 3.0);
        }
        self.y = after;
        self.last_arrow = Some((lifecycle_y, [from, to]));
        self.noted = false;
        self.steps.push(Step {
            line: m.line,
            points,
            top: band_top,
            bottom: after,
            also,
            label: None,
            states: Vec::new(),
        });
    }

    /// The arrow of a message from `(sx, sy)` to its tip at `(tx, ty)`,
    /// `dir` 1 to the right, -1 to the left; one that slants (`->(10)`)
    /// has its heads and marks turned along it.
    pub(super) fn arrow_line(
        &self,
        canvas: &mut Canvas,
        (sx, sy): (f32, f32),
        (tx, ty): (f32, f32),
        dir: f32,
        m: &Message,
        stroke: Stroke,
    ) {
        let a = &m.arrow;
        // Along the arrow toward its tip, and how far that turns a head
        // drawn level.
        let (ux, uy, turn) = if ty == sy {
            (dir, 0.0, None)
        } else {
            let (dx, dy) = (tx - sx, ty - sy);
            let length = dx.hypot(dy);
            let (ux, uy) = (dx / length, dy / length);
            (ux, uy, Some((ux * dir, uy * dir)))
        };
        let mut start = (sx, sy);
        let mut end = (tx, ty);
        // An `o` is a dot in the arrow's color, as PlantUML draws it.
        let circle = Stroke {
            dash: None,
            ..stroke
        };
        let dot = Some(stroke.color);
        match a.end_mark {
            Mark::Circle => {
                canvas.ellipse(
                    Layer::Front,
                    (tx - ux * 4.0, ty - uy * 4.0),
                    (4.0, 4.0),
                    dot,
                    Some(circle),
                );
                end = (tx - ux * 8.0, ty - uy * 8.0);
            }
            Mark::Cross => {}
            Mark::None => {}
        }
        match a.start_mark {
            Mark::Circle => {
                canvas.ellipse(
                    Layer::Front,
                    (sx + ux * 4.0, sy + uy * 4.0),
                    (4.0, 4.0),
                    dot,
                    Some(circle),
                );
                start = (sx + ux * 8.0, sy + uy * 8.0);
            }
            Mark::Cross => cross(canvas, (sx, sy), stroke),
            Mark::None => {}
        }
        canvas.line(Layer::Front, start, end, stroke);
        if a.end_mark == Mark::Cross {
            cross(canvas, (tx, ty), stroke);
        } else {
            self.arrow_end(canvas, end, dir, a.head, Mark::None, stroke, turn);
        }
        if a.tail != Head::None {
            self.arrow_end(canvas, start, -dir, a.tail, Mark::None, stroke, turn);
        }
    }

    /// A head with its tip at `tip`, pointing in `dir` (1 right, -1 left),
    /// and turned about its tip by `turn` (the cosine and sine) where its
    /// arrow slants.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn arrow_end(
        &self,
        canvas: &mut Canvas,
        (x, y): (f32, f32),
        dir: f32,
        head: Head,
        mark: Mark,
        stroke: Stroke,
        turn: Option<(f32, f32)>,
    ) {
        if mark == Mark::Cross {
            cross(canvas, (x, y), stroke);
            return;
        }
        // A dot at the tip (a self message's `->o`), the head behind it.
        if mark == Mark::Circle {
            let ring = Stroke {
                dash: None,
                ..stroke
            };
            canvas.ellipse(
                Layer::Front,
                (x - dir * 4.0, y),
                (4.0, 4.0),
                Some(stroke.color),
                Some(ring),
            );
            self.arrow_end(
                canvas,
                (x - dir * 8.0, y),
                dir,
                head,
                Mark::None,
                stroke,
                turn,
            );
            return;
        }
        let solid = Stroke {
            dash: None,
            width: stroke.width.min(1.5),
            ..stroke
        };
        let at = |px: f32, py: f32| match turn {
            None => (px, py),
            Some((cos, sin)) => (
                x + cos * (px - x) - sin * (py - y),
                y + sin * (px - x) + cos * (py - y),
            ),
        };
        let back = x - dir * HEAD_LENGTH;
        let fill = Some(stroke.color);
        match head {
            Head::None => {}
            Head::Filled if self.skin.strict => canvas.polygon(
                Layer::Front,
                &[at(back, y - HEAD_HALF), (x, y), at(back, y + HEAD_HALF)],
                fill,
                Some(solid),
            ),
            Head::Filled => canvas.polygon(
                Layer::Front,
                &[
                    at(back, y - HEAD_HALF),
                    (x, y),
                    at(back, y + HEAD_HALF),
                    at(x - dir * 6.0, y),
                ],
                fill,
                Some(solid),
            ),
            Head::Open => canvas.polyline(
                Layer::Front,
                &[at(back, y - HEAD_HALF), (x, y), at(back, y + HEAD_HALF)],
                solid,
            ),
            Head::UpperFilled => canvas.polygon(
                Layer::Front,
                &[at(back, y - HEAD_HALF), (x, y), at(back, y)],
                fill,
                Some(solid),
            ),
            Head::LowerFilled => canvas.polygon(
                Layer::Front,
                &[at(back, y + HEAD_HALF), (x, y), at(back, y)],
                fill,
                Some(solid),
            ),
            Head::UpperOpen => canvas.line(Layer::Front, at(back, y - HEAD_HALF), (x, y), solid),
            Head::LowerOpen => canvas.line(Layer::Front, at(back, y + HEAD_HALF), (x, y), solid),
        }
    }
}
