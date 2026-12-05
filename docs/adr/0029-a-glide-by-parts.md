# 0029: A glide draws each part from a picture of its own

Status: accepted, 2026-11-14. Replaces how a glide takes its boxes in the
addendum to [0024](0024-focus-and-collapse.md); the lines keep gliding as
written there. Point 2, and how point 1 writes the names, are replaced
by [0037](0037-an-id-for-every-box-and-line.md) (2026-11-26): every
picture marks its parts, named from the source, by class and id.

## Context

When a picture changes its layout, after an edit or a fold, its boxes glide
to their new places (`paper::morph`). Each box was cut out of the picture as
a rectangle and drawn at its place of the moment. A picture does not say
what in it belongs to which box, so the glide guessed:

- what is a box, and where its rim runs, from the outline of the shape
  nearest its rectangle (`pick::Fills::bend`): a hand-drawn side, a step in
  a side, a box drawn only as its outline each needed a rule of their own;
- what a container holds, by rectangles inside it: their holes in its
  pixels were filled from a column beside them that is one color, else
  from its fill as the picture names it;
- what a line's words are: they lie in the picture of the box around them,
  and stayed in a folding container until its inside was faded by hand.

Each guess had cases it got wrong, and each fix added the next guess. Two
reviews of a fold's glide found fifteen such cases each, most of them in
the fixes of the one before. The engine knows all of it: which shapes and
words it draws for which state, which words belong to which line.

## Decision

1. **The engine marks the parts it draws.** While it draws a box, a mark
   (a start, an end, a choice) or the words of a line, everything it draws
   on each of its layers lies in a group of that part,
   `<g id="part-…">`, the part's name written in hex. A box is named by its
   key (`state:Brewing`, `box:Pack`) or by where it is in the diagram's
   tree (`box:2.0`), a mark and a line's words by where they are
   (`mark:0`, `words:3:0`), the title and its kind by what they are
   (`frame:title`); each kind of name has its own prefix, so no box's
   words name another part. The map's `Spot`, `Place` and `Wire` carry
   the names. A container's group holds its rim and its title, never what
   it holds.
2. **Only for the pane.** The pane asks for the parts with a line after
   the diagram, `' parts (Omaspec)` (`%%` in Mermaid), as it asks for a
   fold. A render for a file or an export draws no part groups: the
   pictures and the golden SVGs stay as they are.
3. **A picture of each part.** For a glide the pane draws, in the
   background, the picture without its lines and its parts (the ground),
   and each part on its own (`resvg::render_node` on its groups), at the
   scale of the overview. A box glides as its own picture: nothing of
   another box is in it, nothing has to be cut out of it, filled or faded.
   A box that changes its shape is still drawn in parts, its corners kept
   ([`paper::sprite`](../../crates/omaspec-app/src/paper/sprite.rs)); its
   rim and its fill come from its own outline, read from its part alone
   (`pick::fills_of`). The room a box gains is filled from a patch of
   its fill on the same sheet, so it is on the GPU with the sheet
   (2026-11-15). The sheet is mapped onto the screen by the size its
   ground's pixels cover, as the pane maps the overview, so the first
   frame lies on the picture before to the pixel and the last on the new
   one; `paper/tests/promises.rs` holds a glide to that.
4. **Words go with their lines.** A line's words are a part of their own
   and travel with the line (`paper::wires`): from their old place to their
   new one, or away and in with the line when it goes or comes.
5. **What no box takes glides on its own.** The title, header, caption,
   footer and legend (`frame:title` and so on) and the top card of a JSON
   diagram are parts without a place. One in both pictures glides from
   where it was to where it is; one in only one of them comes or goes with
   the ground. The main frame stays on the ground: around everything, its
   picture would be as large as the ground again.
6. **A card keeps its rows where they are.** A box whose rows are laid
   from its top left and whose size follows them, as a JSON card or a
   tree's box (`Place::fixed`), and a part of point 5, is drawn at its own
   size from the top left of its place of the moment and within it,
   rather than stretched: rows that are in both pictures lie on each
   other, and what it gains or loses is wiped in or out. Its old picture
   stays opaque to the end where the new one covers it (a card with a
   fill, or one that keeps its size); words that change fade from one to
   the other.
7. **One drawer at a time, then no cutting.** State diagrams of both
   languages marked their parts first, then structure, flowcharts and
   trees, activity diagrams on 2026-11-18 (their shapes named by kind
   and words, as their layout knows no names). Every drawer whose boxes glide marks them now, and the cutting
   and its guesses are gone: the holes cut into the picture, the columns
   that filled them, the faded inside of a folding container, the search
   of the whole picture for each box's outline. A glide runs only between
   two sheets of parts; a picture without parts (the Java engine's), or
   one too large for a sheet, fades into the other, as a recolor does.

## Why

The engine has the answer the glide was guessing; asking it for the answer
removes a kind of bug rather than one bug. Groups with ids are what an SVG
has for this, `sanitize` keeps them, and resvg draws a group alone. A
picture of each part costs about one more rendering of the diagram, in the
background, once a glide.

## Not now

The sketch look keeps drawing its lines straight while they glide.

## Addendum (2026-12-05): a box that changes its shape

A container that folds to its box was the glide's weakest picture. Its
box was drawn in nine parts, corners kept, only where its outline is a
box (point 3): a package, with its tab, and a node, with its slanted
sides, are none, and were stretched whole, their words with them, as
high as the open package and as flat as the folded one within the same
glide. The two pictures faded one into the other, each half there in the
middle, so the rim paled and what lay under the box showed through. The
mark of a fold appeared when the glide was over, and a line into a box
inside kept its end there while the container closed around it.

1. **Shapes along rails.** A part says where its shapes do not run
   straight, across and down (`pick::Fills::stiff`): a corner, a slant,
   the end of a tab, a rule as thick as it is. Between two such
   stretches every shape of the part runs straight, so the picture drawn
   longer or shorter there is the same shape. A box that changes its size
   is drawn so (`paper::sprite::railed`): stiff stretches as they are,
   the longest of the others taking what the box gains, or giving what it
   loses until it is as short as the next. Stiff stretches the picture
   before and the new one share from the start, or from the end, are
   stiff in both with all between them, so a tab stays as wide as it is
   though its top runs straight. Any outline glides so, not only a box's.
   A side drawn by hand bows, and ends a little off its corner, in each
   picture another way: it runs straight all the same, two stretches a
   few units apart are the same one in both pictures, and of more
   stretches than a glide draws (`MOST_STRETCHES`) the shortest that
   give are stiff with what lies beside them. A picture that runs
   straight nowhere along one way, as the low box of a folded package
   whose short sides lean, beside one that does, is stiff where that one
   is at its ends: the two are one shape.
2. **Words apart.** For such a box the sheet holds its shapes without its
   words, and each run of its words, and the mark of its kind, as a
   picture of its own (`paper::sheet`, `Run`); a text of several lines
   is a run for each. A run keeps its size and travels from where it
   stood to where it stands. A run that says the
   same in both pictures is one word; one before and one after on the
   same row of the box are one word that changes; what is left goes or
   comes beside the word of both pictures nearest to it, as a folded
   package's count under its name.
3. **Over, then out.** The new picture of such a box comes over the old
   one, which stays as it is under it, and only then the old one goes
   (`over_then_out`). Where both cover the box, nothing under it shows on
   the way, and its rim keeps its strength.
4. **A line into a folding container is cut where it enters it**
   (`paper::wires::tail`, by the container's own outline,
   `pick::Fills::crossing`). What lies outside travels to the line that
   ends on the folded box and ends on the container's rim all the way;
   what lies inside goes with the boxes inside, the mark at its end and
   the words beside that end with it, while those on the rim come. The other way round as it
   unfolds.
5. **The mark of a fold rides on its box** (`paper::fold::Riding`): it
   comes with a box that folds, goes with one that unfolds, and stays on
   one that only moves. It sits where the box's own line comes nearest
   to the corner of the rectangle around it (`pick::Fills::rim_near`): on
   a package's body, not in the air beside its tab.
6. **No part across two tiles.** The GPU keeps a picture larger than
   2048 pixels as tiles and draws them one beside the other; where two
   met on the middle of a pixel, as they did in a glide's first frame,
   that pixel was left out, a hair across a box for one frame. A sheet
   lays each part within one tile (`paper::sheet::TILE`).

A card whose rows are laid from its top left (point 6 above) is drawn as
before. The page that plays a fold in vectors (`export::folding`) draws
its lines whole and stretches a box that changes its size; that is left
in the ROADMAP.
