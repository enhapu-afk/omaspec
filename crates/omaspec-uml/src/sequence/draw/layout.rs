//! Horizontal spacing, column placement, and crowding calculation for sequence diagrams.

use super::*;

impl<'a> Drawer<'a> {
    pub(super) fn col(&self, participant: usize) -> usize {
        self.col_of.get(participant).copied().flatten().unwrap_or(0)
    }

    pub(super) fn end_col(&self, end: End) -> Option<usize> {
        match end {
            End::Participant(p) => Some(self.col(p)),
            _ => None,
        }
    }

    /// The room a message's text takes, with its number.
    pub(super) fn message_text_width(&self, k: usize) -> f32 {
        match &self.measured[k] {
            // A number in a circle stands at the arrow, not with the words.
            Measured::Message { text, .. } if self.d.numbers_circled => text.width,
            Measured::Message { text, number, .. } => {
                let gap = if number.is_empty() || text.is_empty() {
                    0.0
                } else {
                    4.0
                };
                text.width + number.width + gap
            }
            _ => 0.0,
        }
    }

    /// How far from the start of its arrow a message's words keep, clear
    /// of the circle its number stands in (Mermaid's); none without one.
    pub(super) fn circled(&self, k: usize) -> Option<f32> {
        match &self.measured[k] {
            Measured::Message { number, .. } if self.d.numbers_circled && !number.is_empty() => {
                Some(circle_radius(number) + 2.0)
            }
            _ => None,
        }
    }

    /// From where a message begins down to its arrow: its text is above,
    /// but for an answer whose words go under it.
    pub(super) fn arrow_drop(&self, k: usize) -> Option<f32> {
        match &self.measured[k] {
            Measured::Message { .. } if self.words_below(k) => Some(3.0),
            Measured::Message { text, number, .. } => {
                let height = text.height.max(number.height);
                Some(height + if height > 0.0 { 2.0 } else { 3.0 })
            }
            _ => None,
        }
    }

    /// `skinparam responseMessageBelowArrow`: whether the message at `k`
    /// points to the left, an answer, and has its words under its arrow.
    pub(super) fn words_below(&self, k: usize) -> bool {
        let Item::Message(m) = &self.d.items[k] else {
            return false;
        };
        // As PlantUML reads it: written with its head on the left
        // (`B <- A`), between two participants, whichever way it points.
        self.skin.response_below
            && m.written_back
            && matches!((m.from, m.to), (End::Participant(a), End::Participant(b)) if a != b)
    }

    /// The deepest [`Self::arrow_drop`] of the item at `k` and of those a
    /// `&` puts beside it.
    pub(super) fn shared_drop(&self, k: usize) -> f32 {
        let beside = self.d.items[k + 1..]
            .iter()
            .enumerate()
            .take_while(|(i, item)| match item {
                Item::Message(_) => self.beside[k + 1 + *i],
                Item::Note(note) => {
                    self.beside[k + 1 + *i] || matches!(note.place, NotePlace::Message(_))
                }
                Item::Activate { .. } | Item::Deactivate { .. } | Item::Destroy { .. } => true,
                _ => false,
            })
            .map(|(i, _)| k + 1 + i);
        std::iter::once(k)
            .chain(beside)
            .filter_map(|i| self.arrow_drop(i))
            .fold(0.0, f32::max)
    }

    /// Before the message or note at `k` is drawn: with `together` it goes
    /// back up to the height of the one before, and what is returned is
    /// how far down the others reach; otherwise a new height begins here.
    /// A message starts lower by what its text is shorter than the
    /// tallest, so that the arrows lie on one line.
    pub(super) fn share(&mut self, k: usize, together: bool) -> Option<f32> {
        let below = match self.level {
            Some(level) if together => {
                let below = self.y;
                self.y = level.top;
                Some(below)
            }
            _ => {
                self.level = Some(Level {
                    top: self.y,
                    drop: self.shared_drop(k),
                });
                None
            }
        };
        if let (Some(own), Some(level)) = (self.arrow_drop(k), self.level) {
            self.y += (level.drop - own).max(0.0);
        }
        below
    }

    /// Places the columns.
    pub(super) fn place(&mut self) {
        let d = self.d;
        let n = self.cols.len();
        let mut space = Space::new(n);
        let pad = self.skin.participant_padding;
        for i in 0..n {
            let half = self.cols[i].half();
            space.left[i] = half + self.pad_left[i] + pad;
            space.right[i] = half + self.pad_right[i] + pad;
            if i + 1 < n {
                let next = self.cols[i + 1].half();
                let boxed = if self.pad_right[i] > 0.0 || self.pad_left[i + 1] > 0.0 {
                    5.0
                } else {
                    0.0
                };
                space.need(
                    i,
                    i + 1,
                    half + self.pad_right[i]
                        + next
                        + self.pad_left[i + 1]
                        + HEAD_GAP
                        + 2.0 * pad
                        + boxed,
                );
            }
        }
        for b in &self.boxes {
            if b.first < b.last {
                // Inside the boxes around it, it has less of the padding.
                let (left, right) = inset(&self.boxes, b, self.skin.box_padding);
                let inner = self.cols[b.first].half() + self.pad_left[b.first] - left
                    + self.cols[b.last].half()
                    + self.pad_right[b.last]
                    - right;
                space.need(b.first, b.last, b.title.width + 10.0 - inner);
            }
        }

        // Groups: the columns they hold, to fit their header.
        // Open groups: the columns they hold so far, the width they need.
        // Each open frame: the columns it spans, the width its tab and
        // labels need, the frames closed inside it, each with its columns
        // and how many frames stand inside it at either side, and the
        // participants created inside it, whose heads it holds.
        type Closed = ((usize, usize), (usize, usize));
        type Opened = (Option<(usize, usize)>, f32, Vec<Closed>, Vec<usize>);
        let mut open: Vec<Opened> = Vec::new();
        for (k, item) in d.items.iter().enumerate() {
            let cols: Vec<usize> = participants_of(item)
                .into_iter()
                .map(|p| self.col(p))
                .collect();
            for (_, _, _, heads) in open.iter_mut() {
                heads.extend(cols.iter().filter(|&&c| self.cols[c].created_by == Some(k)));
            }
            for (span, _, _, _) in open.iter_mut() {
                for &c in &cols {
                    *span = Some(match *span {
                        Some((lo, hi)) => (lo.min(c), hi.max(c)),
                        None => (c, c),
                    });
                }
            }
            match (item, &self.measured[k]) {
                (Item::GroupStart { .. }, Measured::Group { header, label, .. }) => {
                    let width = header.width
                        + 18.0
                        + if label.is_empty() {
                            0.0
                        } else {
                            label.width + 5.0
                        };
                    open.push((None, width + 10.0, Vec::new(), Vec::new()));
                }
                (Item::GroupElse { .. }, Measured::Else { label, .. }) => {
                    if let Some(last) = open.last_mut() {
                        last.1 = last.1.max(label.width + 15.0);
                    }
                }
                (Item::GroupEnd { .. }, _) => {
                    if let Some((span, width, inner, heads)) = open.pop() {
                        let (lo, hi) = span.unwrap_or((0, n - 1));
                        // The frames inside that share a side with this one
                        // stand in its margin there.
                        let left = inner
                            .iter()
                            .filter(|((at, _), _)| *at == lo)
                            .map(|((_, depth), _)| depth + 1)
                            .max()
                            .unwrap_or(0);
                        let right = inner
                            .iter()
                            .filter(|(_, (at, _))| *at == hi)
                            .map(|(_, (_, depth))| depth + 1)
                            .max()
                            .unwrap_or(0);
                        // Its sides keep their margin from what stands at
                        // the lifeline they stand by, a bar or a head made
                        // inside, and from a bar on the lifeline beside,
                        // and stay in the picture.
                        let room = |c: usize, depth: usize| {
                            let half = if heads.contains(&c) {
                                self.cols[c].half()
                            } else {
                                BAR / 2.0
                            };
                            FRAME * (depth + 1) as f32 + half
                        };
                        let beside = BAR / 2.0 + FRAME;
                        let (at_lo, at_hi) = (room(lo, left), room(hi, right));
                        if lo > 0 {
                            space.need(lo - 1, lo, at_lo + beside);
                        }
                        space.left[lo] = space.left[lo].max(at_lo);
                        if hi + 1 < n {
                            space.need(hi, hi + 1, at_hi + beside);
                        }
                        space.right[hi] = space.right[hi].max(at_hi);
                        // The words of its tab and of its `else`s reach
                        // `width` from its left side, their margin to its
                        // right side with them. Over several lifelines
                        // they end that margin before the last one, clear
                        // of a bar on it, also where no bar pushes the
                        // left side out; over one, the frame holds them
                        // right of it, clear of the lifeline beside.
                        if lo < hi {
                            space.need(lo, hi, width - at_lo + BAR / 2.0);
                        } else {
                            let past = width - at_lo;
                            if lo + 1 < n {
                                space.need(lo, lo + 1, past + beside);
                            }
                            space.right[lo] = space.right[lo].max(past);
                        }
                        if let Some(outer) = open.last_mut() {
                            outer.2.push(((lo, left), (hi, right)));
                        }
                    }
                }
                _ => {}
            }
        }

        let mut min_width = self.min_width;
        for (k, item) in d.items.iter().enumerate() {
            match item {
                Item::Message(m) => {
                    // Its words keep clear of the circle its number stands
                    // in, further than they keep from the arrow's start.
                    let clear = self
                        .circled(k)
                        .map_or(0.0, |keep| (keep - TEXT_INSET).max(0.0));
                    let w = self.message_text_width(k) + clear;
                    let room = w + MESSAGE_ROOM;
                    let (from, to) = (self.end_col(m.from), self.end_col(m.to));
                    let (lo, hi, self_loop) = match (from, to) {
                        (Some(a), Some(b)) if a == b => {
                            let reach = (w + 2.0 * TEXT_INSET).max(LOOP_WIDTH + 10.0) + BAR;
                            space.after(a, reach + 5.0);
                            (a, a, Some(reach))
                        }
                        (Some(a), Some(b)) => {
                            // A head it creates takes the half of it its
                            // arrow ends at the side of.
                            let head = if self.cols[b].created_by == Some(k) {
                                self.cols[b].half()
                            } else {
                                0.0
                            };
                            space.need(a, b, room + BAR + head);
                            (a.min(b), a.max(b), None)
                        }
                        (Some(c), None) | (None, Some(c)) => {
                            let other = if from.is_some() { m.to } else { m.from };
                            match other {
                                End::Edge(Side::Left) => space.left[c] = space.left[c].max(room),
                                End::Edge(Side::Right) => {
                                    space.right[c] = space.right[c].max(room);
                                }
                                End::Short(Side::Left) => space.before(c, room.max(30.0) + 5.0),
                                End::Short(Side::Right) => space.after(c, room.max(30.0) + 5.0),
                                End::Participant(_) => {}
                            }
                            (c, c, None)
                        }
                        (None, None) => continue,
                    };
                    if let Some(Item::Note(note)) = d.items.get(k + 1)
                        && let NotePlace::Message(side) = note.place
                        && let Measured::Note { width, .. } = self.measured[k + 1]
                    {
                        match side {
                            Side::Left => space.before(lo, width + 15.0),
                            Side::Right => space.after(hi, self_loop.unwrap_or(0.0) + width + 15.0),
                        }
                    }
                }
                Item::Note(note) => {
                    let Measured::Note { width, .. } = self.measured[k] else {
                        continue;
                    };
                    match note.place {
                        NotePlace::LeftOf(p) => space.before(self.col(p), width + 10.0),
                        NotePlace::RightOf(p) => space.after(self.col(p), width + 10.0),
                        NotePlace::Over(a, b) => {
                            let (a, b) = (self.col(a), self.col(b));
                            over(&mut space, a.min(b), a.max(b), width);
                        }
                        NotePlace::Across => over(&mut space, 0, n - 1, width),
                        NotePlace::Message(_) => {}
                    }
                }
                Item::Ref { over: list, .. } => {
                    let Measured::Ref { text, header, .. } = &self.measured[k] else {
                        continue;
                    };
                    let width = (text.width + 20.0).max(header.width + 30.0);
                    let cols: Vec<usize> = list.iter().map(|&p| self.col(p)).collect();
                    let lo = cols.iter().copied().min().unwrap_or(0);
                    let hi = cols.iter().copied().max().unwrap_or(0);
                    over(&mut space, lo, hi, width);
                }
                Item::Delay { .. } | Item::Divider { .. } => {
                    if let Measured::Label(label) = &self.measured[k] {
                        let width = label.width + 40.0;
                        if n > 1 {
                            space.need(0, n - 1, width - 2.0 * OVER);
                        }
                        min_width = min_width.max(width);
                    }
                }
                _ => {}
            }
        }

        // Notes at one height stand beside one another.
        let mut row: Vec<Reach> = Vec::new();
        for (k, item) in d.items.iter().enumerate() {
            match item {
                Item::Note(note) => {
                    if !self.beside[k] {
                        row.clear();
                    }
                    let Measured::Note { width, .. } = self.measured[k] else {
                        continue;
                    };
                    let (lo, hi, left, right) = match note.place {
                        NotePlace::LeftOf(p) => (self.col(p), self.col(p), width + BAR, 0.0),
                        NotePlace::RightOf(p) => (self.col(p), self.col(p), 0.0, width + 2.0 * BAR),
                        NotePlace::Over(a, b) if a == b => {
                            (self.col(a), self.col(a), width / 2.0, width / 2.0)
                        }
                        NotePlace::Over(a, b) => {
                            let (a, b) = (self.col(a), self.col(b));
                            (a.min(b), a.max(b), OVER, OVER)
                        }
                        NotePlace::Across => (0, n - 1, OVER, OVER),
                        NotePlace::Message(_) => continue,
                    };
                    let new = Reach {
                        lo,
                        hi,
                        left,
                        right,
                    };
                    for old in &row {
                        if old.hi < new.lo {
                            space.need(old.hi, new.lo, old.right + new.left + NOTE_GAP);
                        } else if new.hi < old.lo {
                            space.need(new.hi, old.lo, new.right + old.left + NOTE_GAP);
                        }
                    }
                    row.push(new);
                }
                Item::Message(_) if self.beside[k] => {}
                Item::Activate { .. } | Item::Deactivate { .. } | Item::Destroy { .. } => {}
                _ => row.clear(),
            }
        }

        self.min_width = min_width;
        for &(a, b, d) in &self.extra.need {
            space.need(a, b, d);
        }
        for &(c, d) in &self.extra.left {
            space.left[c] = space.left[c].max(d);
        }
        for &(c, d) in &self.extra.right {
            space.right[c] = space.right[c].max(d);
        }
        let (x, right) = space.solve();
        self.x = x;
        self.right_edge = right;
    }

    /// Where across the words of a delay `width` wide stand, and whether
    /// clear of the lifelines: in the middle of the room between two
    /// lifelines that holds them [`DELAY_ROOM`] from either and its bars,
    /// the one nearest the picture's middle; else in the middle, over the
    /// lifelines.
    pub(super) fn delay_x(&self, width: f32) -> (f32, bool) {
        let middle = (self.x[0] + self.x[self.x.len() - 1]) / 2.0;
        let alive: Vec<usize> = (0..self.x.len())
            .filter(|&c| self.head_drawn[c] && self.life_end[c].is_none())
            .collect();
        alive
            .windows(2)
            .filter_map(|pair| {
                let from = self.bar_edge(pair[0], Side::Right, 0);
                let to = self.bar_edge(pair[1], Side::Left, 0);
                (to - from >= width + 2.0 * DELAY_ROOM - 0.01).then_some((from + to) / 2.0)
            })
            .min_by(|a, b| (a - middle).abs().total_cmp(&(b - middle).abs()))
            .map_or((middle, false), |x| (x, true))
    }

    /// The room this drawing found the columns lack ([`room`]).
    pub(super) fn crowded(&self) -> room::Extra {
        room::crowded(
            &self.drawn,
            &room::Lives {
                x: &self.x,
                bars: &self.bars,
                start: &self.life_start,
                end: &self.life_end,
                bottom: self.bottom,
                right_edge: self.right_edge,
            },
        )
    }

    /// The edge of `column`'s activation bars facing `side`; `extra` bars
    /// that are about to open count too.
    pub(super) fn bar_edge(&self, column: usize, side: Side, extra: usize) -> f32 {
        let depth = self.open_bars[column].len() + extra;
        let x = self.x[column];
        match (depth, side) {
            (0, _) => x,
            (_, Side::Left) => x - BAR / 2.0,
            (d, Side::Right) => x + BAR / 2.0 + BAR_SHIFT * (d - 1) as f32,
        }
    }

    /// Every open frame holds the lifelines `cols`, and a message from or
    /// to the picture's left or right edge where `edge` says so.
    pub(super) fn hold(&mut self, cols: &[usize], edge: [bool; 2]) {
        for g in &mut self.groups {
            for &c in cols {
                g.cols = Some(match g.cols {
                    Some((lo, hi)) => (lo.min(c), hi.max(c)),
                    None => (c, c),
                });
            }
            g.edge[0] |= edge[0];
            g.edge[1] |= edge[1];
        }
    }

    /// Widens every open frame and `rect` to hold `lo..hi`.
    pub(super) fn touch(&mut self, lo: f32, hi: f32) {
        for g in &mut self.groups {
            g.lo = g.lo.min(lo);
            g.hi = g.hi.max(hi);
        }
        for r in &mut self.open_rects {
            r.lo = r.lo.min(lo);
            r.hi = r.hi.max(hi);
        }
    }
}
