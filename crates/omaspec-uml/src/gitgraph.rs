//! Mermaid git graphs.
//!
//! The source is read here, statement by statement, as git would run it:
//! `commit`, `branch`, `checkout` (or `switch`), `merge` and `cherry-pick`.
//! Each branch is a lane, each commit a mark on its lane at the place its
//! turn gives it. `gitGraph LR` (the default) lets time run to the right
//! with the lanes below one another; `TB` lets it run down and `BT` up,
//! the lanes beside one another.
//!
//! A commit shows the id its writer gave it and its tag. An id Mermaid
//! would make up (`3-a1b2c3d`) is not shown: it says nothing and differs
//! with every drawing. What git itself would refuse (a branch that is not
//! there, a merge of a branch into itself) is refused here by name, and
//! the diagram is left to the engine that reports it.

use crate::Declined;
use crate::color::{Color, Paint};
use crate::common::Text;
use crate::svg::{Align, Canvas, Layer, Stroke};
use crate::text::{self, Block, Font};

mod read;
mod settings;

pub use settings::{SETTINGS, Settings};

/// The room one turn takes along the way time runs.
const STEP: f32 = 56.0;
/// The room a lane takes when nothing written beside it asks for more.
const LANE: f32 = 64.0;
/// A commit's mark.
const RADIUS: f32 = 9.0;
/// How round a line turns from one lane to another.
const TURN: f32 = 14.0;
/// Between a branch's label and its first turn.
const LEAD: f32 = 28.0;
/// The default lanes: Mermaid's `git0` to `git7`, ordered so adjacent
/// lanes stay at least ΔE2000 ≥ 10 apart under Deuteranopia and Protanopia
/// (REQ-200). A theme replaces them.
pub const LANES: [u32; 8] = [
    0x6E6ECC, 0xC9C95A, 0xCC6E9D, 0x8FB85A, 0xCC6ECC, 0xCC9D6E, 0xA06ECC, 0xCC6E6E,
];

/// A git graph.
#[derive(Debug, Clone, PartialEq)]
pub struct Diagram {
    pub title: Option<Text>,
    pub direction: Direction,
    /// The branches in the order of their lanes.
    pub branches: Vec<Branch>,
    /// The commits in the order they were made.
    pub commits: Vec<Commit>,
    pub look: Look,
    pub settings: Settings,
}

/// The way time runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    /// To the right, the lanes below one another.
    Across,
    /// Down the page, the lanes beside one another.
    Down,
    /// Up the page.
    Up,
}

/// A branch and its lane.
#[derive(Debug, Clone, PartialEq)]
pub struct Branch {
    pub name: String,
    pub line: usize,
}

/// One commit.
#[derive(Debug, Clone, PartialEq)]
pub struct Commit {
    /// The id its writer gave it; none for one Mermaid would make up.
    pub id: Option<String>,
    pub tag: Option<String>,
    pub kind: Kind,
    /// Its branch, by its place in [`Diagram::branches`].
    pub branch: usize,
    /// The commit before it on its branch, or the one its branch started
    /// from; none for the first commit of all.
    pub parent: Option<usize>,
    /// What a merge took in, or what a cherry-pick copied.
    pub from: Option<From>,
    pub line: usize,
}

/// The second commit a commit comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum From {
    /// The head of the branch a merge took in.
    Merged(usize),
    /// The commit a cherry-pick copied.
    Picked(usize),
}

/// How a commit is marked: `type: NORMAL`, `HIGHLIGHT` or `REVERSE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Kind {
    #[default]
    Normal,
    Highlight,
    Reverse,
}

/// Type, ink, page and the lanes' colors. The default colors are
/// Mermaid's; a theme replaces them.
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub font_name: String,
    /// Mermaid's `look: handDrawn`: shapes drawn by hand (docs/adr/0023).
    pub sketch: bool,
    pub label_size: f32,
    pub title_size: f32,
    pub ink: Color,
    pub background: Paint,
    pub lanes: [Color; 8],
}

impl Default for Look {
    fn default() -> Self {
        Self {
            font_name: crate::FACE.into(),
            sketch: false,
            label_size: 14.0,
            title_size: 20.0,
            ink: Color::hex(0x333333),
            background: None,
            lanes: LANES.map(Color::hex),
        }
    }
}

/// The git graph `source` describes, or `None` when it is not a
/// `gitGraph` or it uses a construct this reader refuses.
pub fn from_mermaid(source: &str) -> Option<Diagram> {
    from_mermaid_with(source, &Settings::default())
}

/// The git graph `source` describes with its `settings`.
pub fn from_mermaid_with(source: &str, settings: &Settings) -> Option<Diagram> {
    read::read(source, settings).ok()
}

/// The first construct [`from_mermaid_with`] refuses by name, and its
/// line. A source that is not a git graph, and one it accepts, are `None`.
pub fn mermaid_refusal(source: &str, settings: &Settings) -> Option<(usize, &'static str)> {
    match read::read(source, settings) {
        Err(read::Stop::At(reason)) => Some((reason.line, reason.what)),
        _ => None,
    }
}

/// What Mermaid refuses in a git graph as well, and its line: a second
/// `gitGraph` in the same text. None is drawn then, by mmdr either.
pub fn mermaid_wrong(source: &str) -> Option<(usize, String)> {
    match read::read(source, &Settings::default()) {
        Err(read::Stop::Wrong(reason)) => Some((
            reason.line,
            format!(
                "{} in the same text: a Mermaid text holds one diagram, and Mermaid refuses this one too",
                reason.what
            ),
        )),
        _ => None,
    }
}

/// The plate a branch's name stands on, as wide and high as it is: room
/// round the name, and never narrower than a short word asks, so a name of
/// two narrow letters (`jj`) is not squeezed into one (REQ-100).
fn plate(name: &Block, look: &Look) -> (f32, f32) {
    (
        (name.width + 24.0).max(look.label_size * 2.8),
        name.height + 10.0,
    )
}

/// The sine of 45°: how far turned words reach across and down.
const HALF: f32 = std::f32::consts::FRAC_1_SQRT_2;

/// The words of each commit on `lane`.
fn lane_words<'a>(
    diagram: &'a Diagram,
    words: &'a [Words],
    lane: usize,
) -> impl Iterator<Item = &'a Words> {
    diagram
        .commits
        .iter()
        .zip(words)
        .filter(move |(commit, _)| commit.branch == lane)
        .map(|(_, words)| words)
}

/// How far past the room beside a lane's marks its turned ids start, as
/// time runs down or up: past the widest of its tags.
fn id_column(diagram: &Diagram, words: &[Words], lane: usize) -> f32 {
    lane_words(diagram, words, lane)
        .filter_map(|w| w.tag.as_ref())
        .map(|tag| tag.width + 20.0)
        .fold(0.0, f32::max)
}

/// `id` turned by 45°, its right end at `anchor` and its words running down
/// to the left, on a plate of the page's color.
fn turned(canvas: &mut Canvas, id: &Block, anchor: (f32, f32), paper: Color) {
    plated(canvas, id, anchor, Align::Right, paper);
}

/// `id` turned by 45°, its left end at `anchor` and its words rising to
/// the right, on a plate of the page's color.
fn rising(canvas: &mut Canvas, id: &Block, anchor: (f32, f32), paper: Color) {
    plated(canvas, id, anchor, Align::Left, paper);
}

/// `id` turned by 45° about `anchor`, which `align` puts on its top line,
/// on a plate of the page's color.
fn plated(canvas: &mut Canvas, id: &Block, anchor: (f32, f32), align: Align, paper: Color) {
    let (x, y) = anchor;
    // The plate's corners, turned as the words are: along them up to the
    // right, and across them down to the right.
    let along = |d: f32| (d * HALF, -d * HALF);
    let across = |d: f32| (d * HALF, d * HALF);
    let corner = |a: f32, b: f32| {
        let (ax, ay) = along(a);
        let (bx, by) = across(b);
        (x + ax + bx, y + ay + by)
    };
    // Along the words from where they start to where they end, 3 past
    // them either way.
    let (from, to) = match align {
        Align::Right => (-id.width - 3.0, 3.0),
        Align::Left => (-3.0, id.width + 3.0),
        Align::Center => (-id.width / 2.0 - 3.0, id.width / 2.0 + 3.0),
    };
    let h = id.height + 1.0;
    canvas.polygon(
        Layer::Bars,
        &[
            corner(from, -1.0),
            corner(to, -1.0),
            corner(to, h),
            corner(from, h),
        ],
        Some(paper),
        None,
    );
    canvas.text_turned(Layer::Front, id, anchor, align, -45.0);
}

/// How far a lane begins before its first turn: [`LEAD`], or more where
/// the first turn's words reach `reach` back from it, so that they keep 4
/// units from the plates, which end 8 before the lane begins.
fn lead_for(reach: f32) -> f32 {
    LEAD.max(reach + 4.0 - 8.0)
}

/// Where a lane's plate stands, its lane beginning at `from`: before it
/// as time runs across, over it as time runs down, under it as up.
fn plate_at(plan: &Plan, name: &Block, look: &Look, from: (f32, f32)) -> (f32, f32, f32, f32) {
    let (w, h) = plate(name, look);
    let (x, y) = match plan.direction {
        Direction::Across => (from.0 - 8.0 - w, from.1 - h / 2.0),
        Direction::Down => (from.0 - w / 2.0, from.1 - 8.0 - h),
        Direction::Up => (from.0 - w / 2.0, from.1 + 8.0),
    };
    (x, y, w, h)
}

/// What stands written beside a commit, measured.
struct Words {
    id: Option<Block>,
    tag: Option<Block>,
}

impl Words {
    /// How far the words reach from the mark, the gap between them counted.
    fn reach(&self) -> f32 {
        let id = self.id.as_ref().map_or(0.0, |block| block.width + 8.0);
        let tag = self.tag.as_ref().map_or(0.0, |block| block.width + 20.0);
        id + tag
    }
}

/// Clearance between a cross-lane merge or branch line and a commit's label
/// or tag plate so the line stays unbroken (REQ-192).
const LINE_CLEAR: f32 = 5.0;

/// Cross-lane lines meeting a commit on its higher-lane side (`other > branch`:
/// right in TB/BT, below in LR) or lower-lane side (`other < branch`: left in
/// TB/BT, above in LR).
#[derive(Debug, Clone, Copy, Default)]
struct Crossings {
    merge_higher: bool,
    branch_higher: bool,
    merge_lower: bool,
    branch_lower: bool,
}

impl Crossings {
    fn of(diagram: &Diagram) -> Vec<Self> {
        let mut out = vec![Self::default(); diagram.commits.len()];
        for (turn, commit) in diagram.commits.iter().enumerate() {
            if let Some(From::Merged(head)) = commit.from {
                let other = diagram.commits[head].branch;
                if other > commit.branch {
                    out[turn].merge_higher = true;
                } else if other < commit.branch {
                    out[turn].merge_lower = true;
                }
            }
            if let Some(parent) = commit.parent {
                let other = diagram.commits[parent].branch;
                if commit.branch > other {
                    out[parent].branch_higher = true;
                } else if commit.branch < other {
                    out[parent].branch_lower = true;
                }
            }
        }
        out
    }

    fn higher(self) -> bool {
        self.merge_higher || self.branch_higher
    }

    fn lower(self) -> bool {
        self.merge_lower || self.branch_lower
    }
}

/// Which vertical side of the commit dot its words stand on in TB/BT.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VerticalSide {
    Center,
    Below,
    Above,
}

fn vertical_side(direction: Direction, cross: Crossings) -> VerticalSide {
    if !cross.higher() {
        return VerticalSide::Center;
    }
    match direction {
        Direction::Down => {
            if cross.merge_higher {
                VerticalSide::Below
            } else {
                VerticalSide::Above
            }
        }
        Direction::Up => {
            if cross.merge_higher {
                VerticalSide::Above
            } else {
                VerticalSide::Below
            }
        }
        Direction::Across => VerticalSide::Center,
    }
}

/// Vertical band center relative to `at.1` for an unrotated TB/BT commit's id
/// and tag, keeping them clear of any horizontal merge or branch line.
fn tb_band_cy(at_y: f32, written: &Words, side: VerticalSide) -> f32 {
    let band_h = written
        .id
        .as_ref()
        .map_or(0.0, |b| b.height + 2.0)
        .max(written.tag.as_ref().map_or(0.0, |b| b.height + 6.0));
    match side {
        VerticalSide::Center => at_y,
        VerticalSide::Below => at_y + LINE_CLEAR + band_h / 2.0,
        VerticalSide::Above => at_y - LINE_CLEAR - band_h / 2.0,
    }
}

/// Vertical extents `(above, below)` from `at.1` for commit `turn` in TB/BT.
fn tb_extents(written: &Words, turned: bool, side: VerticalSide) -> (f32, f32) {
    if turned {
        let mut above = RADIUS;
        let mut below = RADIUS;
        if let Some(tag) = &written.tag {
            let h = tag.height + 6.0;
            match side {
                VerticalSide::Center => {
                    above = above.max(h / 2.0);
                    below = below.max(h / 2.0);
                }
                VerticalSide::Below => below = below.max(LINE_CLEAR + h),
                VerticalSide::Above => above = above.max(LINE_CLEAR + h),
            }
        }
        if let Some(id) = &written.id {
            if side == VerticalSide::Center {
                above = above.max(id.width * HALF + id.height * HALF / 2.0 + 2.0);
                below = below.max((id.height / 2.0 + 4.0) * HALF);
            } else {
                above = above.max(LINE_CLEAR + (id.width + id.height + 8.0) * HALF);
            }
        }
        return (above, below);
    }
    let band_h = written
        .id
        .as_ref()
        .map_or(0.0, |b| b.height + 2.0)
        .max(written.tag.as_ref().map_or(0.0, |b| b.height + 6.0));
    if band_h == 0.0 {
        return (RADIUS, RADIUS);
    }
    match side {
        VerticalSide::Center => ((band_h / 2.0).max(RADIUS), (band_h / 2.0).max(RADIUS)),
        VerticalSide::Below => (RADIUS, (LINE_CLEAR + band_h).max(RADIUS)),
        VerticalSide::Above => ((LINE_CLEAR + band_h).max(RADIUS), RADIUS),
    }
}

/// Horizontal extents `(left, right)` from `at.0` for commit `turn` in LR.
fn lr_extents(written: &Words, turned: bool, cross: Crossings) -> (f32, f32) {
    let mut left = RADIUS;
    let mut right = RADIUS;
    if let Some(id) = &written.id {
        if turned {
            let shift = if cross.higher() {
                LINE_CLEAR + (id.height + 4.0) * HALF
            } else {
                0.0
            };
            let reach_left = shift + (id.width + 3.0) * HALF;
            let reach_right = ((id.height + 4.0) * HALF - shift).max(0.0);
            left = left.max(reach_left);
            right = right.max(reach_right);
        } else if cross.higher() {
            let plate_w = id.width + 6.0;
            if cross.merge_higher {
                right = right.max(LINE_CLEAR + plate_w);
            } else {
                left = left.max(LINE_CLEAR + plate_w);
            }
        } else {
            let half = id.width / 2.0 + 3.0;
            left = left.max(half);
            right = right.max(half);
        }
    }
    if let Some(tag) = &written.tag {
        if cross.lower() {
            let plate_w = tag.width + 12.0;
            if cross.merge_lower {
                right = right.max(LINE_CLEAR + plate_w);
            } else {
                left = left.max(LINE_CLEAR + plate_w);
            }
        } else {
            let half = tag.width / 2.0 + 6.0;
            left = left.max(half);
            right = right.max(half);
        }
    }
    (left, right)
}

/// Where everything lies: along the way time runs (`t`) and across the
/// lanes (`l`), turned into the page's x and y by the direction.
struct Plan {
    direction: Direction,
    /// How far a lane begins before its first turn ([`lead_for`]).
    lead: f32,
    /// Each lane's middle, across.
    lanes: Vec<f32>,
    /// Where the first turn lies, and how far one is from the next.
    start: f32,
    step: f32,
    /// The last turn's place, for a time that runs up.
    end: f32,
    top: f32,
}

impl Plan {
    fn at(&self, turn: usize, lane: usize) -> (f32, f32) {
        let t = self.start + turn as f32 * self.step;
        self.page(t, self.lanes[lane])
    }

    fn page(&self, t: f32, l: f32) -> (f32, f32) {
        match self.direction {
            Direction::Across => (t, self.top + l),
            Direction::Down => (l, self.top + t),
            Direction::Up => (l, self.top + self.end + self.start - t),
        }
    }
}

/// The SVG. Words that the text engine cannot draw decline the graph.
pub fn draw(diagram: &Diagram) -> Result<String, Declined> {
    draw_mapped(diagram).map(|(svg, _)| svg)
}

/// The SVG, and where the words of each commit's line stand: its id and
/// its tag, which that line alone writes.
pub fn draw_mapped(diagram: &Diagram) -> Result<(String, crate::map::Map), Declined> {
    let mut canvas = Canvas::new(&diagram.look.font_name, false);
    canvas.sketch(diagram.look.sketch);
    let family = canvas.family();
    let look = &diagram.look;
    let title = match &diagram.title {
        Some(title) => Some((
            title.line,
            text::block(
                &title.value,
                Font::new(look.title_size, look.ink).bold(),
                family,
            )
            .map_err(|reason| Declined::at(title.line, reason))?,
        )),
        None => None,
    };
    let top = title.as_ref().map_or(0.0, |(_, block)| block.height + 16.0);

    let names = diagram
        .branches
        .iter()
        .enumerate()
        .map(|(lane, branch)| {
            let fill = lane_color(look, lane);
            text::block(
                &branch.name,
                Font::new(look.label_size, on_fill(fill)),
                family,
            )
            .map_err(|reason| Declined::at(branch.line, reason))
        })
        .collect::<Result<Vec<Block>, Declined>>()?;
    let small = look.label_size * 0.82;
    let pick_wrap = small * 16.0;
    let words = diagram
        .commits
        .iter()
        .map(|commit| {
            let block = |words: &Option<String>, wrap: Option<f32>| match words {
                Some(words) => {
                    let font = Font::new(small, look.ink);
                    let wrapped = match wrap {
                        Some(limit) => wrap_words(words, limit, font, family),
                        None => words.clone(),
                    };
                    text::block(&wrapped, font, family)
                        .map(|block| Some(block.written_on(commit.line)))
                        .map_err(|reason| Declined::at(commit.line, reason))
                }
                None => Ok(None),
            };
            let id = commit
                .id
                .as_ref()
                .filter(|_| diagram.settings.show_commit_label)
                .cloned();
            let id_wrap = (!diagram.settings.rotate_commit_label).then_some(pick_wrap);
            let tag_wrap = matches!(commit.from, Some(From::Picked(_))).then_some(pick_wrap);
            Ok(Words {
                id: block(&id, id_wrap)?,
                tag: block(&commit.tag, tag_wrap)?,
            })
        })
        .collect::<Result<Vec<Words>, Declined>>()?;

    let plan = plan(diagram, &names, &words, top);
    paint(&mut canvas, diagram, &plan, &names, &words);
    if let Some((line, block)) = &title {
        let (left, right) = canvas.width_span();
        canvas.part_on(crate::TITLE_PART, *line, |canvas| {
            canvas.text(
                Layer::Front,
                block,
                ((left + right) / 2.0, 0.0),
                Align::Center,
            );
        });
    }
    // Each commit a step a play takes, along the way time runs.
    let map = crate::map::Map {
        messages: steps(diagram, &plan, &words),
        bands: branch_bands(diagram, &plan, &names),
        run: match diagram.direction {
            Direction::Across => crate::map::Run::Right,
            Direction::Down => crate::map::Run::Down,
            Direction::Up => crate::map::Run::Up,
        },
        ..crate::map::Map::default()
    };
    let map = canvas.place(map, 10.0);
    Ok((canvas.finish(10.0, look.background), map))
}

/// Lays the lanes and the turns out so that no words meet.
fn plan(diagram: &Diagram, names: &[Block], words: &[Words], top: f32) -> Plan {
    let across = diagram.direction == Direction::Across;
    let turns = diagram.commits.len().max(1);
    let shown = diagram.settings.show_branches;
    let cross = Crossings::of(diagram);
    let plates = names
        .iter()
        .filter(|_| shown)
        .map(|name| plate(name, &diagram.look));
    let (widest_plate, highest_plate) =
        plates.fold((0.0f32, 0.0f32), |(w, h), (pw, ph)| (w.max(pw), h.max(ph)));
    if across {
        // The names stand before the lanes; an id stands under its
        // commit, so the widest of them sets how far the turns are apart.
        // An id turned by 45° asks for no room along the lane, and its
        // lane stands as far from the next as it drops.
        let turned = diagram.settings.rotate_commit_label;
        let widest = words
            .iter()
            .flat_map(|w| [w.id.as_ref().filter(|_| !turned), w.tag.as_ref()])
            .flatten()
            .map(|block| block.width)
            .fold(0.0, f32::max);
        let extents: Vec<(f32, f32)> = words
            .iter()
            .zip(&cross)
            .map(|(w, &c)| lr_extents(w, turned, c))
            .collect();
        let mut step = STEP.max(widest + 14.0);
        for (a, ca) in diagram.commits.iter().enumerate() {
            for (b, cb) in diagram.commits.iter().enumerate().skip(a + 1) {
                if ca.branch == cb.branch {
                    let need = (extents[a].1 + extents[b].0 + 12.0) / (b - a) as f32;
                    step = step.max(need);
                    break;
                }
            }
        }
        let has_wrapped = words.iter().any(|w| {
            w.id.as_ref().is_some_and(|b| b.lines.len() > 1)
                || w.tag.as_ref().is_some_and(|b| b.lines.len() > 1)
        });
        let drop = words
            .iter()
            .filter_map(|w| w.id.as_ref())
            .map(|id| {
                if turned {
                    RADIUS + 4.0 + (id.width + id.height) * HALF
                } else {
                    RADIUS + 5.0 + id.height
                }
            })
            .fold(RADIUS.max(highest_plate / 2.0), f32::max);
        let rise = words
            .iter()
            .filter_map(|w| w.tag.as_ref())
            .map(|tag| RADIUS + 8.0 + tag.height)
            .fold(RADIUS.max(highest_plate / 2.0), f32::max);
        // Lanes as far apart as their plates are high, at a large label
        // too, and as turned or wrapped ids and tags reach.
        let lane = (highest_plate + 16.0)
            .max(LANE)
            .max(if turned || has_wrapped {
                drop + rise + 6.0
            } else {
                0.0
            });
        let lanes = (0..diagram.branches.len())
            .map(|at| at as f32 * lane + lane / 2.0)
            .collect();
        // The first turn's words keep clear of the plates before it.
        let reach = extents.first().map_or(0.0, |&(left, _)| left);
        let lead = lead_for(reach);
        let start = widest_plate + 4.0 + lead;
        return Plan {
            direction: diagram.direction,
            lead,
            lanes,
            start,
            step,
            end: start + (turns - 1) as f32 * step,
            top,
        };
    }
    // The names stand over the lanes; the words stand beside their commit,
    // so each lane is as wide as its name and its longest words ask.
    // Turned, a lane's ids stand in a column after its tags, so they run
    // side by side and never meet.
    let turned = diagram.settings.rotate_commit_label;
    let mut lanes = Vec::with_capacity(names.len());
    let mut edge = 0.0;
    for (lane, name) in names.iter().enumerate() {
        let beside = if turned {
            let ids = lane_words(diagram, words, lane)
                .filter_map(|w| w.id.as_ref())
                .map(|id| (id.width + id.height) * HALF + 6.0)
                .fold(0.0, f32::max);
            id_column(diagram, words, lane) + ids
        } else {
            lane_words(diagram, words, lane)
                .map(Words::reach)
                .fold(0.0, f32::max)
        };
        let wide = if shown {
            plate(name, &diagram.look).0
        } else {
            0.0
        };
        let half = (wide / 2.0 + 2.0).max(RADIUS + 6.0);
        lanes.push(edge + half);
        edge += (half + (half.max(RADIUS + 6.0 + beside)) + 12.0).max(LANE);
    }
    let extents: Vec<(f32, f32)> = words
        .iter()
        .zip(&cross)
        .map(|(w, &c)| tb_extents(w, turned, vertical_side(diagram.direction, c)))
        .collect();
    // The first turn's words keep clear of the plates over (TB) or under (BT) it.
    let reach = extents
        .first()
        .map_or(0.0, |&(above, below)| match diagram.direction {
            Direction::Down => above,
            Direction::Up => below,
            Direction::Across => 0.0,
        });
    let tallest = words
        .iter()
        .flat_map(|w| {
            [
                w.id.as_ref().map(|b| b.height + 2.0),
                w.tag.as_ref().map(|b| b.height + 6.0),
            ]
        })
        .flatten()
        .fold(0.0, f32::max);
    let mut step = STEP.max(tallest + 12.0);
    for (a, ca) in diagram.commits.iter().enumerate() {
        for (b, cb) in diagram.commits.iter().enumerate().skip(a + 1) {
            if ca.branch == cb.branch {
                let need = match diagram.direction {
                    Direction::Down => extents[a].1 + extents[b].0 + 10.0,
                    Direction::Up => extents[a].0 + extents[b].1 + 10.0,
                    Direction::Across => 0.0,
                } / (b - a) as f32;
                step = step.max(need);
                break;
            }
        }
    }
    let start = highest_plate + 8.0 + lead_for(reach);
    Plan {
        direction: diagram.direction,
        lead: lead_for(reach),
        lanes,
        start,
        step,
        end: start + (turns - 1) as f32 * step,
        top,
    }
}

fn paint(canvas: &mut Canvas, diagram: &Diagram, plan: &Plan, names: &[Block], words: &[Words]) {
    // Each branch's and commit's part, named once: a name two would
    // share takes `-2` (docs/adr/0037).
    let mut given = crate::svg::Given::default();
    let branch_parts: Vec<String> = diagram
        .branches
        .iter()
        .map(|branch| given.unique(branch_part(&branch.name)))
        .collect();
    let commit_parts: Vec<String> = (0..diagram.commits.len())
        .map(|turn| given.unique(commit_part(diagram, turn)))
        .collect();
    let look = &diagram.look;
    let paper = look.background.unwrap_or(Color::WHITE);
    let across = plan.direction == Direction::Across;

    // Each lane: a faint guide rail under its commits, and its name before it;
    // neither where the branches are not shown.
    let shown = if diagram.settings.show_branches {
        names
    } else {
        &[]
    };
    if !shown.is_empty() {
        canvas.begin_group(Layer::Background, crate::svg::GRID);
        for (lane, _) in shown.iter().enumerate() {
            let color = lane_color(look, lane);
            let l = plan.lanes[lane];
            let from = plan.page(plan.start - plan.lead, l);
            let to = plan.page(plan.end + plan.step / 2.0, l);
            let faint = Stroke::new(color.mix(paper, 0.55), 1.5).dashed(3.0, 4.0);
            canvas.line(Layer::Background, from, to, faint);
        }
        canvas.end_group(Layer::Background);
    }
    for (lane, name) in shown.iter().enumerate() {
        let branch = &diagram.branches[lane];
        canvas.part_on(&branch_parts[lane], branch.line, |canvas| {
            let color = lane_color(look, lane);
            let l = plan.lanes[lane];
            let from = plan.page(plan.start - plan.lead, l);
            let (x, y, w, h) = plate_at(plan, name, look, from);
            canvas.card(Layer::Bars, (x, y, w, h), 4.0, color);
            canvas.text(
                Layer::Front,
                name,
                (x + w / 2.0, y + (h - name.height) / 2.0),
                Align::Center,
            );
        });
    }

    // The lines between the commits, under their marks.
    for (turn, commit) in diagram.commits.iter().enumerate() {
        // A commit's lines come with it: what it came from runs to it.
        canvas.part_on(&commit_parts[turn], commit.line, |canvas| {
            let here = plan.at(turn, commit.branch);
            let own = Stroke::new(lane_color(look, commit.branch), 3.0);
            if let Some(parent) = commit.parent {
                let before = &diagram.commits[parent];
                let there = plan.at(parent, before.branch);
                if before.branch == commit.branch {
                    canvas.line(Layer::Frames, there, here, own);
                } else {
                    // A branch leaves its commit across the lanes first, then
                    // runs along its own.
                    let corner = plan.at(parent, commit.branch);
                    canvas.curve(Layer::Frames, &[there, corner, here], TURN, own);
                }
            }
            match commit.from {
                Some(From::Merged(head)) => {
                    // What is merged runs along its own lane, then across.
                    let merged = &diagram.commits[head];
                    let there = plan.at(head, merged.branch);
                    let corner = plan.at(turn, merged.branch);
                    let stroke = Stroke::new(lane_color(look, merged.branch), 3.0);
                    canvas.curve(Layer::Frames, &[there, corner, here], TURN, stroke);
                }
                Some(From::Picked(source)) => {
                    // Straight across: along a lane it would lie under that
                    // lane's own line.
                    let picked = &diagram.commits[source];
                    let there = plan.at(source, picked.branch);
                    let stroke = Stroke::new(
                        look.ink.mix(paper, 0.35).legible_on(paper, look.ink, 3.0),
                        1.5,
                    )
                    .dashed(4.0, 4.0);
                    canvas.line(Layer::Frames, there, here, stroke);
                }
                None => {}
            }
        });
    }

    let cross = Crossings::of(diagram);
    for (turn, commit) in diagram.commits.iter().enumerate() {
        canvas.part_on(&commit_parts[turn], commit.line, |canvas| {
            let at = plan.at(turn, commit.branch);
            let color = lane_color(look, commit.branch);
            mark(canvas, commit, at, color, paper);
            let written = &words[turn];
            let c = cross[turn];
            if across {
                if let Some(id) = written
                    .id
                    .as_ref()
                    .filter(|_| diagram.settings.rotate_commit_label)
                {
                    // Turned, ending under the mark, shifted left of any
                    // vertical merge or branch line leaving downward (REQ-192).
                    let shift = if c.higher() {
                        LINE_CLEAR + (id.height + 4.0) * HALF
                    } else {
                        0.0
                    };
                    turned(canvas, id, (at.0 - shift, at.1 + RADIUS + 4.0), paper);
                } else if let Some(id) = &written.id {
                    // Beside any vertical merge or branch line below the mark,
                    // else centered under it (REQ-192).
                    let y = at.1 + RADIUS + 5.0;
                    let (plate_x, text_x, align) = if c.higher() {
                        if c.merge_higher {
                            (at.0 + LINE_CLEAR, at.0 + LINE_CLEAR + 3.0, Align::Left)
                        } else {
                            (
                                at.0 - LINE_CLEAR - id.width - 6.0,
                                at.0 - LINE_CLEAR - 3.0,
                                Align::Right,
                            )
                        }
                    } else {
                        (at.0 - id.width / 2.0 - 3.0, at.0, Align::Center)
                    };
                    let plate = (plate_x, y - 1.0, id.width + 6.0, id.height + 2.0);
                    canvas.rect(Layer::Bars, plate, 2.0, Some(paper), None);
                    canvas.text(Layer::Front, id, (text_x, y), align);
                }
                if let Some(tag) = &written.tag {
                    let y = at.1 - RADIUS - 8.0 - tag.height;
                    let x = if c.lower() {
                        if c.merge_lower {
                            at.0 + LINE_CLEAR + 6.0
                        } else {
                            at.0 - LINE_CLEAR - 6.0 - tag.width
                        }
                    } else {
                        at.0 - tag.width / 2.0
                    };
                    label(canvas, tag, (x, y), look, paper);
                }
            } else {
                let mut x = at.0 + RADIUS + 8.0;
                let side = vertical_side(plan.direction, c);
                if diagram.settings.rotate_commit_label {
                    // The tag level beside the mark (shifted off any horizontal
                    // merge/branch line), the id rising to the right and clear
                    // of the line (REQ-192).
                    if let Some(tag) = &written.tag {
                        let tag_cy = match side {
                            VerticalSide::Center => at.1,
                            VerticalSide::Below => at.1 + LINE_CLEAR + (tag.height + 6.0) / 2.0,
                            VerticalSide::Above => at.1 - LINE_CLEAR - (tag.height + 6.0) / 2.0,
                        };
                        label(
                            canvas,
                            tag,
                            (x + 4.0, tag_cy - tag.height / 2.0),
                            look,
                            paper,
                        );
                    }
                    if let Some(id) = &written.id {
                        let column = x + id_column(diagram, words, commit.branch);
                        let anchor_y = if side == VerticalSide::Center {
                            at.1 - id.height * HALF / 2.0
                        } else {
                            at.1 - LINE_CLEAR - (id.height + 4.0) * HALF
                        };
                        rising(canvas, id, (column, anchor_y), paper);
                    }
                    return;
                }
                let cy = tb_band_cy(at.1, written, side);
                if let Some(id) = &written.id {
                    let y = cy - id.height / 2.0;
                    let plate = (x - 3.0, y - 1.0, id.width + 6.0, id.height + 2.0);
                    canvas.rect(Layer::Bars, plate, 2.0, Some(paper), None);
                    canvas.text(Layer::Front, id, (x, y), Align::Left);
                    x += id.width + 10.0;
                }
                if let Some(tag) = &written.tag {
                    label(canvas, tag, (x + 4.0, cy - tag.height / 2.0), look, paper);
                }
            }
        });
    }
}

/// Breaks a long cherry-pick label into lines no wider than `limit`,
/// preferring spaces, then `-`, `_`, `/` and `:` boundaries, and finally
/// character boundaries so even a long unbroken id or hash wraps cleanly
/// without dropping any character (REQ-178).
fn wrap_words(text: &str, limit: f32, font: Font, family: crate::Family) -> String {
    let style = text::Style::from(font);
    let width = |s: &str| crate::measure_run(s, &style, family);
    if width(text) <= limit {
        return text.to_owned();
    }
    let mut lines: Vec<String> = Vec::new();
    for raw_line in text.split('\n') {
        let mut current = String::new();
        for piece in split_wrappable(raw_line) {
            let trimmed = if current.is_empty() {
                piece.trim_start()
            } else {
                piece
            };
            if trimmed.is_empty() {
                continue;
            }
            let mut candidate = current.clone();
            candidate.push_str(trimmed);
            if !current.is_empty() && width(&candidate) > limit {
                lines.push(current.trim_end().to_owned());
                current.clear();
                let piece = trimmed.trim_start();
                push_fitting(&mut lines, &mut current, piece, limit, &width);
            } else if current.is_empty() && width(trimmed) > limit {
                push_fitting(&mut lines, &mut current, trimmed, limit, &width);
            } else {
                current = candidate;
            }
        }
        if !current.is_empty() {
            lines.push(current.trim_end().to_owned());
        }
    }
    lines.join("\n")
}

/// Splits `line` into chunks keeping spaces and punctuation breaks (`-`,
/// `_`, `/`, `:`) attached to the piece before or after so rejoining
/// preserves the exact text.
fn split_wrappable(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut iter = line.char_indices().peekable();
    while let Some((i, ch)) = iter.next() {
        if ch.is_whitespace() {
            if i > start {
                out.push(&line[start..i]);
            }
            let ws_start = i;
            while iter.peek().is_some_and(|(_, c)| c.is_whitespace()) {
                iter.next();
            }
            let ws_end = iter.peek().map_or(line.len(), |(next, _)| *next);
            out.push(&line[ws_start..ws_end]);
            start = ws_end;
        } else if matches!(ch, '-' | '_' | '/' | ':') {
            let after = i + ch.len_utf8();
            out.push(&line[start..after]);
            start = after;
        }
    }
    if start < line.len() {
        out.push(&line[start..]);
    }
    out
}

fn push_fitting(
    lines: &mut Vec<String>,
    current: &mut String,
    piece: &str,
    limit: f32,
    width: &impl Fn(&str) -> f32,
) {
    if width(piece) <= limit {
        current.push_str(piece);
        return;
    }
    for ch in piece.chars() {
        let mut next = current.clone();
        next.push(ch);
        if !current.is_empty() && width(&next) > limit {
            lines.push(std::mem::take(current));
        }
        current.push(ch);
    }
}

/// Sticky heading band holding the branch plates on the left (`Across`) or
/// top (`Down`) when branches are shown, so a following camera keeps them
/// in view (REQ-177).
fn branch_bands(diagram: &Diagram, plan: &Plan, names: &[Block]) -> Vec<crate::map::Band> {
    if !diagram.settings.show_branches || names.is_empty() {
        return Vec::new();
    }
    let edge = match plan.direction {
        Direction::Across => crate::map::Edge::Left,
        Direction::Down => crate::map::Edge::Top,
        Direction::Up => return Vec::new(),
    };
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for (lane, name) in names.iter().enumerate() {
        let from = plan.page(plan.start - plan.lead, plan.lanes[lane]);
        let (x, y, w, h) = plate_at(plan, name, &diagram.look, from);
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x + w);
        max_y = max_y.max(y + h);
    }
    if !min_x.is_finite() {
        return Vec::new();
    }
    let (rect, over) = match edge {
        crate::map::Edge::Left => {
            let right = max_x + 4.0;
            let body_end = plan.end + plan.step / 2.0;
            (
                crate::graph::Rect {
                    x: min_x,
                    y: min_y,
                    w: right - min_x,
                    h: max_y - min_y,
                },
                crate::graph::Rect {
                    x: right,
                    y: min_y,
                    w: (body_end - right).max(0.0),
                    h: max_y - min_y,
                },
            )
        }
        crate::map::Edge::Top => {
            let bottom = max_y + 4.0;
            let body_end = plan.top + plan.end + plan.step / 2.0;
            (
                crate::graph::Rect {
                    x: min_x,
                    y: min_y,
                    w: max_x - min_x,
                    h: (bottom - min_y).max(0.0),
                },
                crate::graph::Rect {
                    x: min_x,
                    y: bottom,
                    w: max_x - min_x,
                    h: (body_end - bottom).max(0.0),
                },
            )
        }
    };
    vec![crate::map::Band { edge, rect, over }]
}

/// Each commit as a step of a play (REQ-037), in the order they were made:
/// the line it came along, which the play's light runs (what a merge took
/// in, what a cherry-pick copied, else the line from the commit before,
/// or for the first the lane from its start), and its turn's stretch of
/// the way time runs, half a turn either side.
fn steps(diagram: &Diagram, plan: &Plan, words: &[Words]) -> Vec<crate::map::Step> {
    let across = plan.direction == Direction::Across;
    let turned = diagram.settings.rotate_commit_label;
    let cross = Crossings::of(diagram);
    diagram
        .commits
        .iter()
        .enumerate()
        .map(|(turn, commit)| {
            let here = plan.at(turn, commit.branch);
            let way = match (commit.from, commit.parent) {
                (Some(From::Merged(head)), _) => {
                    let lane = diagram.commits[head].branch;
                    vec![plan.at(head, lane), plan.at(turn, lane), here]
                }
                (Some(From::Picked(source)), _) => {
                    vec![plan.at(source, diagram.commits[source].branch), here]
                }
                (None, Some(parent)) => {
                    let lane = diagram.commits[parent].branch;
                    if lane == commit.branch {
                        vec![plan.at(parent, lane), here]
                    } else {
                        vec![plan.at(parent, lane), plan.at(parent, commit.branch), here]
                    }
                }
                (None, None) => vec![
                    plan.page(plan.start - plan.lead, plan.lanes[commit.branch]),
                    here,
                ],
            };
            let points = if way.len() > 2 {
                crate::curve::flatten(&way, TURN)
            } else {
                way
            };
            let t = plan.start + turn as f32 * plan.step;
            let l = plan.lanes[commit.branch];
            let (a, b) = (
                plan.page(t - plan.step / 2.0, l),
                plan.page(t + plan.step / 2.0, l),
            );
            let (a, b) = match diagram.direction {
                Direction::Across => (a.0, b.0),
                Direction::Down | Direction::Up => (a.1, b.1),
            };
            let mut also = vec![[here.0 - RADIUS, here.1 - RADIUS, RADIUS * 2.0, RADIUS * 2.0]];
            let written = &words[turn];
            let c = cross[turn];
            if across {
                if let Some(id) = &written.id {
                    if turned {
                        let shift = if c.higher() {
                            LINE_CLEAR + (id.height + 4.0) * HALF
                        } else {
                            0.0
                        };
                        let span = (id.width + id.height) * HALF;
                        let right_over = (id.height + 4.0) * HALF;
                        also.push([
                            here.0 - shift - span - 2.0,
                            here.1 + RADIUS + 3.0,
                            span + right_over + 4.0,
                            span + 4.0,
                        ]);
                    } else {
                        let y = here.1 + RADIUS + 5.0;
                        let plate_x = if c.higher() {
                            if c.merge_higher {
                                here.0 + LINE_CLEAR
                            } else {
                                here.0 - LINE_CLEAR - id.width - 6.0
                            }
                        } else {
                            here.0 - id.width / 2.0 - 3.0
                        };
                        also.push([plate_x, y - 1.0, id.width + 6.0, id.height + 2.0]);
                    }
                }
                if let Some(tag) = &written.tag {
                    let y = here.1 - RADIUS - 8.0 - tag.height;
                    let rect_x = if c.lower() {
                        if c.merge_lower {
                            here.0 + LINE_CLEAR
                        } else {
                            here.0 - LINE_CLEAR - tag.width - 12.0
                        }
                    } else {
                        here.0 - tag.width / 2.0 - 6.0
                    };
                    also.push([rect_x, y - 3.0, tag.width + 12.0, tag.height + 6.0]);
                }
            } else {
                let mut x = here.0 + RADIUS + 8.0;
                let side = vertical_side(plan.direction, c);
                if turned {
                    if let Some(tag) = &written.tag {
                        let tag_cy = match side {
                            VerticalSide::Center => here.1,
                            VerticalSide::Below => here.1 + LINE_CLEAR + (tag.height + 6.0) / 2.0,
                            VerticalSide::Above => here.1 - LINE_CLEAR - (tag.height + 6.0) / 2.0,
                        };
                        also.push([
                            x - 2.0,
                            tag_cy - tag.height / 2.0 - 3.0,
                            tag.width + 12.0,
                            tag.height + 6.0,
                        ]);
                    }
                    if let Some(id) = &written.id {
                        let column = x + id_column(diagram, words, commit.branch);
                        let span = (id.width + id.height) * HALF;
                        let top_y = if side == VerticalSide::Center {
                            here.1 - span - 2.0
                        } else {
                            here.1 - LINE_CLEAR - (id.width + id.height + 8.0) * HALF
                        };
                        let below = (id.height / 2.0 + 4.0) * HALF;
                        also.push([column - 2.0, top_y, span + 6.0, span + below + 4.0]);
                    }
                } else {
                    let cy = tb_band_cy(here.1, written, side);
                    if let Some(id) = &written.id {
                        also.push([
                            x - 3.0,
                            cy - id.height / 2.0 - 1.0,
                            id.width + 6.0,
                            id.height + 2.0,
                        ]);
                        x += id.width + 10.0;
                    }
                    if let Some(tag) = &written.tag {
                        also.push([
                            x - 2.0,
                            cy - tag.height / 2.0 - 3.0,
                            tag.width + 12.0,
                            tag.height + 6.0,
                        ]);
                    }
                }
            }
            crate::map::Step {
                line: commit.line,
                points,
                top: a.min(b),
                bottom: a.max(b),
                also,
                label: None,
                states: Vec::new(),
            }
        })
        .collect()
}

/// The part of commit `turn` (docs/adr/0029): its mark, its words and the
/// lines that run to it, set down at the line that makes it. It is named by
/// what an edit elsewhere leaves: its id where one is written, else its
/// branch and how many commits came on it before; so a glide takes each
/// commit to where it now stands, and a new one comes in alone.
fn commit_part(diagram: &Diagram, turn: usize) -> String {
    let commit = &diagram.commits[turn];
    if let Some(id) = &commit.id {
        return crate::svg::element("commit", id);
    }
    let before = diagram.commits[..turn]
        .iter()
        .filter(|other| other.branch == commit.branch && other.id.is_none())
        .count();
    let branch = diagram
        .branches
        .get(commit.branch)
        .map_or("", |b| b.name.as_str());
    format!("{}-{before}", crate::svg::element("commit", branch))
}

/// The part of the branch `name`: its lane and the plate with its name.
fn branch_part(name: &str) -> String {
    crate::svg::element("branch", name)
}

/// A commit's mark: a dot, a square for `HIGHLIGHT`, a crossed dot for
/// `REVERSE`, a ring for a merge, a dot with two seeds for a cherry-pick.
fn mark(canvas: &mut Canvas, commit: &Commit, (x, y): (f32, f32), color: Color, paper: Color) {
    let ring = Stroke::new(color, 3.0);
    match (commit.from, commit.kind) {
        (Some(From::Merged(_)), _) => {
            canvas.ellipse(
                Layer::Bars,
                (x, y),
                (RADIUS, RADIUS),
                Some(paper),
                Some(ring),
            );
            canvas.ellipse(Layer::Bars, (x, y), (3.5, 3.5), Some(color), None);
        }
        (Some(From::Picked(_)), _) => {
            canvas.ellipse(Layer::Bars, (x, y), (RADIUS, RADIUS), Some(color), None);
            for side in [-3.5, 3.5] {
                canvas.ellipse(
                    Layer::Bars,
                    (x + side, y + 1.5),
                    (2.2, 2.2),
                    Some(paper),
                    None,
                );
            }
        }
        (None, Kind::Highlight) => {
            let side = RADIUS * 2.0;
            canvas.rect(
                Layer::Bars,
                (x - RADIUS, y - RADIUS, side, side),
                2.0,
                Some(color),
                None,
            );
        }
        (None, Kind::Reverse) => {
            canvas.ellipse(Layer::Bars, (x, y), (RADIUS, RADIUS), Some(color), None);
            let arm = RADIUS * 0.45;
            let d = 0.71;
            let cross = on_fill(color);
            canvas.polygon(
                Layer::Bars,
                &[
                    (x - arm - d, y - arm + d),
                    (x - arm + d, y - arm - d),
                    (x + arm + d, y + arm - d),
                    (x + arm - d, y + arm + d),
                ],
                Some(cross),
                None,
            );
            canvas.polygon(
                Layer::Bars,
                &[
                    (x - arm - d, y + arm - d),
                    (x - arm + d, y + arm + d),
                    (x + arm + d, y - arm + d),
                    (x + arm - d, y - arm - d),
                ],
                Some(cross),
                None,
            );
        }
        (None, Kind::Normal) => {
            canvas.ellipse(Layer::Bars, (x, y), (RADIUS, RADIUS), Some(color), None);
        }
    }
}

/// A tag: its words on a plate with a border, the corner at `(x, y)`.
fn label(canvas: &mut Canvas, words: &Block, (x, y): (f32, f32), look: &Look, paper: Color) {
    let plate = look.ink.mix(paper, 0.88);
    let border = look.ink.mix(paper, 0.5).legible_on(paper, look.ink, 3.0);
    canvas.rect(
        Layer::Bars,
        (x - 6.0, y - 3.0, words.width + 12.0, words.height + 6.0),
        3.0,
        Some(plate),
        Some(Stroke::new(border, 1.0)),
    );
    canvas.text(Layer::Front, words, (x, y), Align::Left);
}

fn lane_color(look: &Look, lane: usize) -> Color {
    look.lanes[lane % look.lanes.len()]
}

/// Black or white on `fill`, whichever gives higher WCAG contrast (always >= 4.58:1).
fn on_fill(fill: Color) -> Color {
    if Color::WHITE.contrast(fill) >= Color::BLACK.contrast(fill) {
        Color::WHITE
    } else {
        Color::BLACK
    }
}

#[cfg(test)]
mod tests;
