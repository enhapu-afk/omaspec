//! Soft word wrap for the monospace editor widget: breaks long lines at word
//! boundaries (falling back to character boundaries for tokens wider than the
//! viewport) without altering the underlying buffer, and maps between logical
//! display rows and wrapped visual rows.
//!
//! Omaspec addition to scrive 0.3.0.

use std::ops::Range;

use scrive_core::{display_map, Bias, BufferRow, DisplayRow, DocId, Document, FoldMap, Revision};

/// One visual segment of a logical buffer line when wrapped to `max_cols`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) struct WrapSeg {
    /// Start byte offset within the logical line.
    pub(crate) byte_start: u32,
    /// End byte offset within the logical line (exclusive).
    pub(crate) byte_end: u32,
    /// Start tab-expanded display cell within the logical line.
    pub(crate) cell_start: u32,
    /// End tab-expanded display cell within the logical line (exclusive).
    pub(crate) cell_end: u32,
}

/// Iterate visual segments of `line` wrapped to `max_cols` display cells
/// (expanding tabs at `tab`-cell stops). Shared by [`wrap_line`] and
/// [`wrap_line_count`] so they can never disagree.
fn for_each_wrap_seg(line: &str, max_cols: u32, tab: u32, mut emit: impl FnMut(WrapSeg)) {
    let max_cols = max_cols.max(1);
    if line.is_empty() {
        emit(WrapSeg { byte_start: 0, byte_end: 0, cell_start: 0, cell_end: 0 });
        return;
    }
    if !line.contains('\t') && line.len() <= max_cols as usize {
        emit(WrapSeg {
            byte_start: 0,
            byte_end: line.len() as u32,
            cell_start: 0,
            cell_end: line.chars().count() as u32,
        });
        return;
    }
    let mut seg_byte = 0u32;
    let mut seg_cell = 0u32;
    let mut cell = 0u32;
    let mut last_break: Option<(u32, u32)> = None;
    for (idx, ch) in line.char_indices() {
        let byte = idx as u32;
        let ch_end = byte + ch.len_utf8() as u32;
        let w = if ch == '\t' { display_map::tab_width(cell, tab) } else { 1 };
        let next_cell = cell + w;
        // Keep one trailing whitespace attached to the current segment when
        // the word before it ended flush at `max_cols`, preventing phantom
        // blank visual rows and stray leading spaces on continuation lines.
        let hang_space = ch.is_whitespace() && cell - seg_cell <= max_cols;
        if byte > seg_byte && next_cell - seg_cell > max_cols && !hang_space {
            if let Some((b_byte, b_cell)) = last_break.take() {
                emit(WrapSeg {
                    byte_start: seg_byte,
                    byte_end: b_byte,
                    cell_start: seg_cell,
                    cell_end: b_cell,
                });
                seg_byte = b_byte;
                seg_cell = b_cell;
            }
            if byte > seg_byte && next_cell - seg_cell > max_cols {
                emit(WrapSeg {
                    byte_start: seg_byte,
                    byte_end: byte,
                    cell_start: seg_cell,
                    cell_end: cell,
                });
                seg_byte = byte;
                seg_cell = cell;
                last_break = None;
            }
        }
        cell = next_cell;
        if ch.is_whitespace() && ch_end > seg_byte {
            last_break = Some((ch_end, cell));
        }
    }
    emit(WrapSeg {
        byte_start: seg_byte,
        byte_end: line.len() as u32,
        cell_start: seg_cell,
        cell_end: cell,
    });
}

/// Break `line` into visual segments of at most `max_cols` display cells
/// (expanding tabs at `tab`-cell stops). Prefers breaking right after
/// whitespace so words stay whole when they fit, and hard-breaks only when a
/// single token exceeds `max_cols`. Always produces at least one segment.
pub(crate) fn wrap_line(line: &str, max_cols: u32, tab: u32) -> Vec<WrapSeg> {
    let mut segs = Vec::new();
    for_each_wrap_seg(line, max_cols, tab, |seg| segs.push(seg));
    segs
}

/// Number of visual rows [`wrap_line`] produces for `line`, without allocating.
pub(crate) fn wrap_line_count(line: &str, max_cols: u32, tab: u32) -> u32 {
    let mut count = 0u32;
    for_each_wrap_seg(line, max_cols, tab, |_| count = count.saturating_add(1));
    count.max(1)
}

/// Tab-expanded display cell of `byte` (within `seg`) computed locally from
/// `seg.byte_start` instead of rescanning from byte 0 of `line`.
pub(crate) fn cell_within(line: &str, seg: WrapSeg, byte: u32, tab: u32) -> u32 {
    let start = (seg.byte_start as usize).min(line.len());
    let end = (byte as usize).clamp(start, line.len());
    let slice = &line[start..end];
    if !slice.contains('\t') {
        return seg.cell_start + slice.chars().count() as u32;
    }
    let mut cell = seg.cell_start;
    for ch in slice.chars() {
        cell += if ch == '\t' { display_map::tab_width(cell, tab) } else { 1 };
    }
    cell
}

/// Previous valid UTF-8 character boundary strictly before `end` in `line`,
/// clamped at `min_byte`.
pub(crate) fn prev_char_boundary(line: &str, end: u32, min_byte: u32) -> u32 {
    let mut pos = (end as usize).min(line.len());
    let floor = (min_byte as usize).min(pos);
    if pos <= floor {
        return floor as u32;
    }
    pos -= 1;
    while pos > floor && !line.is_char_boundary(pos) {
        pos -= 1;
    }
    pos as u32
}

/// Map a byte column `col` on a wrapped plain line to `(sub_row, local_cell)`.
/// A caret sitting at the boundary between two visual segments renders at the
/// start of the following segment (`local_cell == 0`), matching where typed
/// characters insert; only EOL renders at the end of the last segment.
pub(crate) fn col_to_sub(segs: &[WrapSeg], line: &str, col: u32, tab: u32) -> (u32, u32) {
    let col = col.min(line.len() as u32);
    let idx = segs
        .iter()
        .position(|s| col < s.byte_end)
        .unwrap_or_else(|| segs.len().saturating_sub(1));
    let seg = segs[idx];
    let abs_cell = cell_within(line, seg, col, tab);
    (idx as u32, abs_cell.saturating_sub(seg.cell_start))
}

/// Inverse of [`col_to_sub`]: a `(sub_row, local_cell)` click/navigation target
/// on a wrapped plain line → byte column within `line`. Clicking past the end
/// of a non-final wrapped segment stays on that segment (just before its wrap
/// point) instead of jumping onto the next visual line.
pub(crate) fn hit_sub(
    segs: &[WrapSeg],
    line: &str,
    sub_row: u32,
    local_cell: f32,
    bias: Bias,
    tab: u32,
) -> u32 {
    if segs.is_empty() {
        return 0;
    }
    let idx = (sub_row as usize).min(segs.len() - 1);
    let seg = segs[idx];
    let is_last = idx + 1 == segs.len();
    let seg_w = seg.cell_end.saturating_sub(seg.cell_start);
    let clamped = local_cell.max(0.0);
    if !is_last && clamped >= seg_w as f32 {
        return prev_char_boundary(line, seg.byte_end, seg.byte_start);
    }
    let abs_cell = seg.cell_start + (clamped.min(seg_w as f32).round() as u32);
    let col = display_map::collapse(line, abs_cell, tab, bias);
    if !is_last && col >= seg.byte_end {
        prev_char_boundary(line, seg.byte_end, seg.byte_start)
    } else {
        col.max(seg.byte_start).min(seg.byte_end)
    }
}

/// Byte column of the visual end of `sub_row`: for a non-final segment, the
/// last landable slot on that visual line; for the final segment, logical EOL.
pub(crate) fn visual_line_end_col(segs: &[WrapSeg], line: &str, sub_row: u32) -> u32 {
    if segs.is_empty() {
        return line.len() as u32;
    }
    let idx = (sub_row as usize).min(segs.len() - 1);
    let seg = segs[idx];
    if idx + 1 < segs.len() {
        prev_char_boundary(line, seg.byte_end, seg.byte_start)
    } else {
        line.len() as u32
    }
}

/// Expand tabs in `text` starting at logical display cell `start_cell`, so tab
/// stops inside highlight spans and wrapped continuations stay aligned with
/// `display_map::expand`.
pub(crate) fn expand_tabs_from(text: &str, start_cell: u32, tab: u32) -> String {
    if !text.contains('\t') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut cell = start_cell;
    for ch in text.chars() {
        if ch == '\t' {
            let w = display_map::tab_width(cell, tab);
            for _ in 0..w {
                out.push(' ');
            }
            cell += w;
        } else {
            out.push(ch);
            cell += 1;
        }
    }
    out
}

/// Cached prefix-sum map between logical [`DisplayRow`]s and wrapped visual
/// rows, keyed on `(document id, document revision, fold-map generation,
/// wrap_cols, tab)`.
#[derive(Debug, Default)]
pub(crate) struct WrapIndex {
    /// `starts[dr]` = first visual row of `DisplayRow(dr)`;
    /// `starts[display_row_count]` = total visual rows.
    starts: Vec<u32>,
    wrap_cols: u32,
    tab: u32,
    doc_id: Option<DocId>,
    doc_rev: Option<Revision>,
    fold_gen: u64,
}

impl WrapIndex {
    /// Rebuild the prefix-sum table when the document, fold map, tab width, or
    /// wrap width changed; O(1) no-op on cache hit.
    pub(crate) fn ensure(
        &mut self,
        doc: &Document,
        fold_map: &FoldMap,
        wrap_cols: u32,
        tab: u32,
    ) {
        let wrap_cols = wrap_cols.max(1);
        let doc_id = doc.buffer().doc_id();
        let rev = doc.revision();
        let fgen = doc.folds().generation();
        if self.wrap_cols == wrap_cols
            && self.tab == tab
            && self.doc_id == Some(doc_id)
            && self.doc_rev == Some(rev)
            && self.fold_gen == fgen
            && !self.starts.is_empty()
        {
            return;
        }
        let n = fold_map.display_row_count();
        self.starts.clear();
        self.starts.reserve(n as usize + 1);
        let buffer = doc.buffer();
        let mut total = 0u32;
        for vr in fold_map.visible_rows(0..n) {
            self.starts.push(total);
            let count = if vr.is_fold_header
                || !fold_map.inline_folds_on_row(vr.buffer_row.0).is_empty()
            {
                // Keep rows carrying collapsed fold chips/tails on one visual
                // row so chip pills and closing tails stay whole.
                1
            } else {
                wrap_line_count(&buffer.line(vr.buffer_row.0), wrap_cols, tab)
            };
            total = total.saturating_add(count);
        }
        self.starts.push(total);
        self.wrap_cols = wrap_cols;
        self.tab = tab;
        self.doc_id = Some(doc_id);
        self.doc_rev = Some(rev);
        self.fold_gen = fgen;
    }

    /// Wrap column width this index was built for.
    pub(crate) fn wrap_cols(&self) -> u32 {
        self.wrap_cols.max(1)
    }

    /// Total number of visual rows in the wrapped document.
    pub(crate) fn total_visual_rows(&self) -> u32 {
        self.starts.last().copied().unwrap_or(0)
    }

    /// Number of logical display rows covered by this index.
    pub(crate) fn display_row_count(&self) -> u32 {
        self.starts.len().saturating_sub(1) as u32
    }

    /// First visual row of logical display row `dr`.
    pub(crate) fn visual_start(&self, dr: DisplayRow) -> u32 {
        let idx = dr.index() as usize;
        if idx < self.starts.len() {
            self.starts[idx]
        } else {
            self.total_visual_rows()
        }
    }

    /// How many visual rows logical display row `dr` spans (always `>= 1` for
    /// valid display rows).
    pub(crate) fn visual_count(&self, dr: DisplayRow) -> u32 {
        let idx = dr.index() as usize;
        if idx + 1 < self.starts.len() {
            self.starts[idx + 1].saturating_sub(self.starts[idx]).max(1)
        } else {
            1
        }
    }

    /// Visual row ordinal → `(display_row_index, sub_row)`, clamped to the
    /// document's bounds. O(log N).
    pub(crate) fn locate_visual(&self, vrow: u32) -> (u32, u32) {
        let count = self.display_row_count();
        let total = self.total_visual_rows();
        if count == 0 || total == 0 {
            return (0, 0);
        }
        let vrow = vrow.min(total - 1);
        let idx = self.starts.partition_point(|&s| s <= vrow).saturating_sub(1);
        let dr = (idx as u32).min(count - 1);
        let sub = vrow.saturating_sub(self.starts[dr as usize]);
        (dr, sub)
    }

    /// Fractional visual-row viewport `[top_vrow, bottom_vrow)` → half-open
    /// range of logical `DisplayRow` indices intersecting it.
    pub(crate) fn display_window(&self, top_vrow: f64, bottom_vrow: f64) -> Range<u32> {
        let count = self.display_row_count();
        let total = self.total_visual_rows();
        if count == 0
            || total == 0
            || !(bottom_vrow > top_vrow && bottom_vrow > 0.0 && top_vrow < f64::from(total))
        {
            return 0..0;
        }
        let first_v = top_vrow.floor().max(0.0).min(f64::from(total - 1)) as u32;
        let last_v_excl = bottom_vrow.ceil().max(0.0).min(f64::from(total)) as u32;
        let first_dr = self.locate_visual(first_v).0;
        let last_dr = if last_v_excl <= first_v {
            first_dr
        } else {
            self.locate_visual(last_v_excl - 1).0
        };
        first_dr..(last_dr + 1).min(count)
    }

    /// Whether buffer row `row` is wrapped as a plain row (false when it has a
    /// collapsed block header or inline fold, which stays on one visual row).
    pub(crate) fn row_wraps(fold_map: &FoldMap, row: BufferRow) -> bool {
        fold_map.fold_at_header(row).is_none() && fold_map.inline_folds_on_row(row.0).is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TAB: u32 = 4;

    #[test]
    fn wraps_at_word_boundaries_and_matches_count() {
        let line = "Alice -> Bob : hello world";
        let segs = wrap_line(line, 10, TAB);
        let pieces: Vec<&str> = segs
            .iter()
            .map(|s| &line[s.byte_start as usize..s.byte_end as usize])
            .collect();
        assert_eq!(pieces, vec!["Alice -> ", "Bob : ", "hello ", "world"]);
        assert_eq!(wrap_line_count(line, 10, TAB), segs.len() as u32);
        // Contiguous byte and cell coverage.
        assert_eq!(segs[0].byte_start, 0);
        assert_eq!(segs[0].cell_start, 0);
        for w in segs.windows(2) {
            assert_eq!(w[0].byte_end, w[1].byte_start);
            assert_eq!(w[0].cell_end, w[1].cell_start);
        }
        assert_eq!(segs.last().unwrap().byte_end, line.len() as u32);
    }

    #[test]
    fn hard_breaks_long_unbreakable_token_and_utf8() {
        let line = "https://example.com/über/lang";
        let segs = wrap_line(line, 10, TAB);
        assert_eq!(wrap_line_count(line, 10, TAB), segs.len() as u32);
        let rebuilt: String = segs
            .iter()
            .map(|s| &line[s.byte_start as usize..s.byte_end as usize])
            .collect();
        assert_eq!(rebuilt, line);
        for seg in &segs {
            assert!(seg.cell_end - seg.cell_start <= 10, "{seg:?}");
            assert!(seg.byte_end > seg.byte_start, "{seg:?}");
        }
    }

    #[test]
    fn handles_empty_lines_and_narrow_tabs_without_looping() {
        let empty = wrap_line("", 10, TAB);
        assert_eq!(empty.len(), 1);
        assert_eq!(wrap_line_count("", 10, TAB), 1);

        let tabbed = "\tfoo\tbar";
        for cols in 1..=12 {
            let segs = wrap_line(tabbed, cols, TAB);
            assert_eq!(wrap_line_count(tabbed, cols, TAB), segs.len() as u32, "cols={cols}");
            let rebuilt: String = segs
                .iter()
                .map(|s| &tabbed[s.byte_start as usize..s.byte_end as usize])
                .collect();
            assert_eq!(rebuilt, tabbed, "cols={cols}");
        }
    }

    #[test]
    fn col_to_sub_and_hit_sub_roundtrip_including_wrap_boundaries() {
        let line = "Alice -> Bob : hello world";
        let segs = wrap_line(line, 10, TAB);
        // Boundary col 9 ("Bob") sits at the start of visual sub-row 1.
        assert_eq!(col_to_sub(&segs, line, 0, TAB), (0, 0));
        assert_eq!(col_to_sub(&segs, line, 8, TAB), (0, 8));
        assert_eq!(col_to_sub(&segs, line, 9, TAB), (1, 0));
        assert_eq!(col_to_sub(&segs, line, line.len() as u32, TAB), (3, 5));

        // Clicking past the end of sub-row 0 stays on sub-row 0 (col 8), while
        // clicking at cell 0 of sub-row 1 lands on col 9 ("Bob").
        assert_eq!(hit_sub(&segs, line, 0, 15.0, Bias::Left, TAB), 8);
        assert_eq!(hit_sub(&segs, line, 1, 0.0, Bias::Left, TAB), 9);
        // Clicking past the end of the last segment lands on EOL.
        assert_eq!(hit_sub(&segs, line, 3, 20.0, Bias::Left, TAB), line.len() as u32);
        // Visual line end matches click-past-end.
        assert_eq!(visual_line_end_col(&segs, line, 0), 8);
        assert_eq!(visual_line_end_col(&segs, line, 3), line.len() as u32);
    }

    #[test]
    fn wrap_index_maps_visual_and_display_rows() {
        let text = "short\nAlice -> Bob : hello world\nend\n";
        let doc = Document::new(text).unwrap();
        let fm = doc.fold_map();
        let mut idx = WrapIndex::default();
        idx.ensure(&doc, &fm, 10, TAB);
        // Line 0: 1, Line 1: 4, Line 2: 1, Line 3 (empty trailing): 1 => 7.
        assert_eq!(idx.total_visual_rows(), 7);
        assert_eq!(idx.visual_start(fm.to_display_row(BufferRow(0))), 0);
        assert_eq!(idx.visual_start(fm.to_display_row(BufferRow(1))), 1);
        assert_eq!(idx.visual_count(fm.to_display_row(BufferRow(1))), 4);
        assert_eq!(idx.visual_start(fm.to_display_row(BufferRow(2))), 5);
        assert_eq!(idx.locate_visual(0), (0, 0));
        assert_eq!(idx.locate_visual(1), (1, 0));
        assert_eq!(idx.locate_visual(4), (1, 3));
        assert_eq!(idx.locate_visual(5), (2, 0));
        assert_eq!(idx.display_window(2.0, 4.0), 1..2);
        assert_eq!(idx.display_window(4.5, 6.0), 1..3);
        // Empty, out-of-bounds, and NaN viewports return an empty range.
        assert_eq!(idx.display_window(0.0, 0.0), 0..0);
        assert_eq!(idx.display_window(3.0, 3.0), 0..0);
        assert_eq!(idx.display_window(-2.0, 0.0), 0..0);
        assert_eq!(idx.display_window(7.0, 10.0), 0..0);
        assert_eq!(idx.display_window(f64::NAN, 3.0), 0..0);

        // Swapping to a different Document with the same Revision(0) rebuilds.
        let other = Document::new("one line").unwrap();
        let other_fm = other.fold_map();
        idx.ensure(&other, &other_fm, 10, TAB);
        assert_eq!(idx.total_visual_rows(), 1);
        assert_eq!(idx.display_row_count(), 1);
    }

    #[test]
    fn word_ending_flush_at_max_cols_emits_no_phantom_row() {
        let pieces = |line: &str, cols: u32| -> Vec<String> {
            let segs = wrap_line(line, cols, TAB);
            assert_eq!(wrap_line_count(line, cols, TAB), segs.len() as u32, "{line}");
            segs.iter()
                .map(|s| line[s.byte_start as usize..s.byte_end as usize].to_owned())
                .collect()
        };
        assert_eq!(pieces("hello world", 5), vec!["hello ", "world"]);
        assert_eq!(pieces("hello x", 5), vec!["hello ", "x"]);
        assert_eq!(pieces("hello ", 5), vec!["hello "]);
        assert_eq!(pieces("foo barbaz quxxxx", 6), vec!["foo ", "barbaz ", "quxxxx"]);

        let tabbed = "\talpha\tbeta gamma";
        let segs = wrap_line(tabbed, 8, TAB);
        for seg in &segs {
            for (idx, _) in tabbed[seg.byte_start as usize..seg.byte_end as usize].char_indices() {
                let b = seg.byte_start + idx as u32;
                assert_eq!(cell_within(tabbed, *seg, b, TAB), display_map::expand(tabbed, b, TAB));
            }
            assert_eq!(
                cell_within(tabbed, *seg, seg.byte_end, TAB),
                display_map::expand(tabbed, seg.byte_end, TAB)
            );
        }
    }
}
