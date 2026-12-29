<!-- The release announcement for r/omarchy and the Omarchy community. Before
posting: the version in the title, and the install section once the AUR takes
new accounts again (then it is one line: yay -S omaspec-bin). -->

# Omaspec 1.11.0: a PlantUML and Mermaid editor for Omarchy that understands behavior

Omaspec is a native diagram editor for Omarchy: the source next to the live diagram, in
your Omarchy theme and font. It is pure Rust, one binary that draws with its own
engines: no Java, no browser, no network, and it sends nothing anywhere.

![Omaspec](https://raw.githubusercontent.com/enhapu-afk/omaspec/main/docs/images/hero.png)

## What PlantUML and Mermaid cannot do

Omaspec reads a state diagram as the state machine it specifies, and a sequence
diagram as a scenario, in PlantUML and Mermaid alike:

- **Checks while you type.** A state no path reaches, a state nothing leaves, one event
  leading two ways with no guard to choose. A sequence diagram is checked against the
  state machines of its project: every message must be an event its receiver can take,
  in the order the scenario sends them.
- **Play it.** F5 runs the diagram on screen: the states the machine is in light up, you
  pick what happens next, a light runs along each transition or message.
  [See it play](https://raw.githubusercontent.com/enhapu-afk/omaspec/main/docs/images/play.gif).
- **Hold a recorded trace against it.** `omaspec trace run.jsonl` plays what a running
  system logged through its state machines and says where it deviated, with the time.
  The editor plays the trace in the diagram, line by line.
- **What changed in the behavior.** `omaspec diff` compares two versions, or a file
  with its last commit, by states, transitions and messages, not by lines; layout and
  colors do not count. `omaspec render --format text` writes a diagram as its behavior,
  one fact a line, for an agent or a terminal that shows no pictures.
- **Write it in the other language.** `omaspec convert` turns a PlantUML machine or
  scenario into Mermaid and back, and only when the result means the same.
- **For AI agents.** `omaspec mcp` is an MCP server with the command line's tools:
  lint, trace, diff, convert, format, render and more.

## New in 0.9: a layout you can steer

- **Lines by hand.** Hold Alt and drag a line of a state, class, component or flowchart
  diagram, or a bend in it, to route it yourself. The shape is kept in the file as a
  comment every other tool ignores, stretches with the diagram when it changes, and
  curves as wide as the layout's own lines.
- **Boxes held in place.** Drag a box to where it should stay, beside another; the layout
  keeps it there, in the file the same way.
- **Fold and focus.** A composite state, a package or a subgraph folds to its box with a
  click; the boxes glide to their new places and the lines glide with them. Shift and a
  click puts a box in focus: a veil over the rest, the box, its neighbors and their lines
  come through.
- **Cleaner lines.** A line through several ranks steps aside once instead of in every
  gap, labels keep clear of the curves, and lines that end at one box share a trunk,
  as Graphviz's `concentrate` does.
- **Skins with color.** The sketch pack draws by hand in pastel colors on warm paper, the
  new vivid pack colors by kind (blue boxes, violet interfaces, pink decisions, green
  stores, amber actors, yellow notes), presentation draws in one blue, plain in black on
  white. A pack is a few lines in the file, so the look travels with it.
- **Menus for the mouse.** The right mouse button opens a context menu over the diagram
  and the editor, a tap on Alt shows a menu bar, and a small toolbar sits over the
  diagram; every entry shows its shortcut.
- **Smoother to use.** Ctrl+click in the diagram puts the caret on the word, the light
  on the name under the caret travels to its next place, and a play's light runs along
  each arrow as one stroke.
- **A calmer map (0.9.1).** On a project's map the arrows run around the cards, and
  those into one diagram share a line. A click on a card zooms into its diagram as one
  sharp picture that grows, and back; a diagram changed in its tab shows that way on
  the map before it is saved.

## New in 0.9.2 and 0.9.3

- **The map is made, not written.** A project's map comes from its diagrams: a tile for
  each, an arrow where a state of one opens another, laid out by those arrows.
  `omaspec new DIR` starts a project, `omaspec render DIR/omaspec-project.toml` draws
  its map; nothing has to be kept in step by hand.
- **A picture that moves.** `omaspec play door.puml -o door.gif --events open,close`
  writes a play as a GIF, `--fold Brewing` a container folding and unfolding, and
  `--dive Orders` on a project the zoom from its map into a diagram and back: drawn as
  the window draws them, for a pull request or a talk.
- **Small things for the layout.** A color for one box and a label on the other side of
  its line, both from the caret and kept in the source; the skin the menu points at
  shows in the diagram before it is chosen; a folded container says what it holds.
- **What changed, as a glide.** Compare shows the change since another version as the
  boxes and lines gliding from there to here.
- **Cleaner lines.** A line through several ranks changes sides as a whole where that
  crosses less: on 300 random graphs 28 % fewer crossings.
- **Two small fixes (0.9.3).** A Mermaid sequence diagram draws the title of its front
  matter, and a component's name keeps clear of its icon.

## New in 1.11.0

- **Native Mermaid `ishikawa` / `ishikawa-beta` fishbone diagrams (REQ-246).**
  Draw indentation-driven cause-and-effect diagrams natively with wrapped
  multi-line causes, nested sub-cause trees, `look: handDrawn`, and exact 2D
  rib clearance so long causes never overlap (avoiding Mermaid #9578).
- **Readable contrast under Mermaid `theme: base` & `themeVariables` lint
  (REQ-245).** With a dark `primaryColor` and light `primaryTextColor`, node
  text stays light while subgraph/swimlane titles, Gantt sections, class
  namespaces, sequence headers, and edge labels automatically keep WCAG AA
  contrast against their true background (avoiding Mermaid #9565), and
  `omaspec lint` warns on faint `themeVariables` pairs.
- **Nested PlantUML `<<part>>` ports & `skinparam wrapWidth` (REQ-247).**
  Undirected `port` declarations attach cleanly to whichever border their wire
  crosses with endpoints anchored to port square centers regardless of
  port-name length (avoiding PlantUML #3180), enclosing frames expand around
  long internal port labels, and `skinparam wrapWidth` wraps labels and notes
  natively.
- **ISO 8601 timestamps in `@startchart` (REQ-248).** Plot full timestamps
  (`2026-12-28T07:20:47`, fractional seconds, and timezone offsets)
  chronologically on `h-axis` with automatic sub-day ticks, explicit timestamp
  ranges/ticks, and bulleted `* TIMESTAMP : value` points (PlantUML #3184).

## New in 1.10.0

- **`@startflow` channel router & uniform `elk.radial` rays.** Block-diagram
  wires route cleanly through free corridors with skip-input pulling and zero
  block cuts, and radial hub-and-spoke diagrams draw uniform straight rays with
  visibility-graph deflection around blocking siblings.
- **Cleaner Sankey, requirement, component, state, ArchiMate & project-map
  layouts.** Column-skipping Sankey bands clear intermediate bars and avoid
  foreign-band label overlaps; budgeted sifting minimizes bipartite crossings;
  large component packages stay compact with zero foreign-package edge cuts;
  multi-arrival state `[*]` endpoints keep arrows and labels apart; ArchiMate
  hollow triangles keep a straight departure stem; and project maps collapse
  parallel arrival arrows onto a single comb bus.
- **Horizontal `@startchart` annotations, `\n` category breaks & `swapped-axes`
  lint (REQ-242, REQ-243, REQ-244).** Multi-line horizontal annotations reserve
  row height and clear bars, value labels, and axis titles; `\n` breaks
  category labels onto multiple lines; and reversed `h-axis`/`v-axis` on
  horizontal charts auto-map when drawing while `omaspec lint --fix` offers the
  new `swapped-axes` autofix.
- **Faster interactive zoom on large diagrams.** Partial tile rasters cull
  off-screen SVG subtrees before calling `resvg`, large overviews reuse their
  buffer across a 2× zoom band, and a non-blocking coalescing delay queue keeps
  wheel and touchpad zooming responsive.

## New in 1.9.0

- **Opt-in undeclared node lint (REQ-241).** Pass `--require-declared` to
  `omaspec lint` or `omaspec check`, set `[lint] require-declared = true` in
  `omaspec-project.toml`, or pass `require_declared: true` to MCP `lint` and
  `inspect` to flag any node, participant, state, class, entity, or block used
  only in an edge, message, note, or style without an explicit declaration
  (`undeclared-node` and strict `undeclared-participant`, with safe `--fix`
  support).
- **Source-line mapping on exported SVG elements (REQ-240).** Every native
  PlantUML and Mermaid drawer wraps rendered diagram elements—including
  duplicate labels and textless shapes like `fork`/`join` bars—in `<g>` groups
  with zero-based `data-source-line="<n>"` attributes, preserved across
  sanitization, `--look`, `--id-prefix`, project maps, and HTML exports.
- **Multi-line Creole `@startchart` annotations & overlap avoidance (REQ-237,
  REQ-238).** Annotations render `\n` line breaks and inline Creole markup,
  reserve headroom below titles for `<<arrow>>` annotations, stop clamping
  against open right edges, nudge clear of overlapping neighboring bars, and
  account for right-side legends.
- **Hexagonal `concise` timing states, version in *Help*/*Settings* & expanded
  gallery.** PlantUML `concise` timing rows draw classic hexagons meeting
  tip-to-tip; the *Help* menu (click to copy) and *Settings* show Omaspec's
  version; six new showcase examples join the gallery; and `gitGraph` passes
  WCAG contrast across every theme.
- **Eight visual parity fixes.** ER `|{`/`}|` perpendicular `1` bars, ArchiMate
  `Rel_Assignment` filled dot starts, cleaner `binary`/`robust`/message timing
  layouts, PlantUML Gantt dependency arrows and `Start`/`End`/`Duration`
  columns, automatic attribute/method class dividers, WCAG-contrasting Mermaid
  pie percentage labels, hierarchical ZenUML call numbers and outer returns,
  and JSON/YAML tree arrows that clear wider column cards.

## New in 1.8.0

- **Soft word wrap in the text editor (#8).** Toggle soft word wrap with
  `Alt+Z`, *View → Word wrap*, *Settings* (`Ctrl+,`), or the command palette
  (`Ctrl+Shift+P`). Long lines wrap visually at word boundaries without altering
  the buffer, hiding horizontal scrolling while keeping selections, find
  highlights, diagnostic squiggles, bracket colors, gutter markers, code folds,
  popups, and visual-line navigation (`Up`/`Down`/`PageUp`/`PageDown`/`Home`/`End`)
  aligned; persisted in `session.json` across tabs, themes, and font changes.
- **Chronological ISO dates & bulleted lists in PlantUML `@startchart`
  (REQ-232).** `scatter` and `line` series now accept bulleted `* x : y` items
  with or without an explicit `h-axis`, and `YYYY-MM-DD` dates in `h-axis [...]`,
  `h-axis DATE1 --> DATE2`, bracketed points, bulleted items, and annotations
  stand at their true chronological spacing with calendar-aligned ticks and
  distinct fine y-axis labels.
- **Horizontal rules (`<hr>`) in Mermaid state diagrams (REQ-233).** `<hr>`,
  `<hr/>`, `<hr />`, and consecutive `<hr>` tags draw real horizontal dividing
  rules across Mermaid state labels, descriptions, transitions, and notes
  without breaking `omaspec diff` or Mermaid↔PlantUML `omaspec convert`
  round-trips, while keeping literal `<hr>` untouched in PlantUML diagrams and
  guard expressions like `[a < hr && b > c]` intact.
- **Indented multi-line PlantUML mind maps, readable colored timing bars &
  Mermaid `click … call` checks (REQ-225, REQ-236, REQ-235).** Multi-line
  mind map entries (`*:` / `#:` … `;`) follow indentation levels just like
  single-line items (keeping multi-line roots and indented children in one
  tree); `#Color`-filled `concise` and `rectangle` timing bars keep
  high-contrast label ink on both light and dark fills across plain, light, and
  dark looks; and Mermaid `click A call cb` without parentheses is refused on
  its line instead of drawing a stray `click` node.

## New in 1.7.9

- **Escaped quotes and backslashes in Mermaid titles & labels (REQ-222).**
  Mermaid frontmatter `title:` lines and quoted node, subgraph, edge, state,
  class, sequence, pie, and chart labels now unescape `\"` and `\\` cleanly
  (including trailing backslashes like `A["dir\\"]` and escaped quotes around
  brackets) instead of drawing literal escape characters.
- **`omaspec matrix --scale` & `--look`, header wrapping, cycle frames & empty
  subgraphs (REQ-223, REQ-224, REQ-208).** `omaspec matrix` now accepts
  `--scale` and `--look` for SVG, PNG, and PDF exports; matrix headers and cells
  honor explicit `<br/>`/`<br />`/`<br>`/`\n` breaks and wrap long text
  automatically so wide tables stay compact; dependency matrices visually frame
  coupled cycle blocks (`dsm-block-*`) and show empty subgraphs as group banners
  (or as nodes when referenced by edges).
- **Nodes named `Note` & `play` stepping docs (REQ-050, REQ-057).** Naming a
  node, state, or component `Note` no longer triggers false `"Unclosed note"`
  warnings or native parser declines in Mermaid or PlantUML, and `omaspec play
  --help` plus the guide document that automatic stepping prefers unvisited
  transitions over already-taken ones.

## New in 1.7.8

- **Directional cycle layout & radial subgraphs (REQ-215, REQ-216, REQ-210).**
  Competing horizontal holds in directional cycles (`A -right-> B`, `B -down-> C`,
  `C -left-> A`) resolve via Graphviz/Smetana `minlen=0`/`minlen=1` DAG rank
  prediction so `[A, B]` stay on the top row with `C` below, matching Java
  PlantUML. Mermaid `layout: elk.radial` now places subgraphs on their concentric
  rings and routes cross-border edges cleanly to inner nodes.
- **Mermaid class visibility markers & `white-space:nowrap` styles (REQ-218, REQ-027).**
  Visibility markers (`+`, `-`, `#`, `~`, with or without trailing spaces and
  alongside `~T~` generics) render verbatim in Mermaid `classDiagram` without
  `# ` turning into `"1. "` or `~` disappearing. Flowchart `style` and `classDef`
  rules now honor `white-space:nowrap` (and `pre` / `normal`) natively while
  emitting `unheeded-setting` warnings on unsupported CSS properties.
- **Native `dateFormat HH:mm` Gantt charts & `unknown-task` lint (REQ-219).**
  Mermaid `gantt` charts with `dateFormat HH:mm` (`H:mm`, `HH:mm:ss`) draw
  natively with clock ticks (`08:00`, `08:30`, …), minute/hour durations, and
  intraday `tickInterval`. Unknown `until` task ids fall back to a compact single
  unit instead of stretching the canvas, and `lint` emits `unknown-task` warnings
  with typo autofixes for unknown `after` and `until` task ids.
- **24-color high-contrast CVD-safe pies & subnormal precision (REQ-200, REQ-220, REQ-221).**
  Mermaid `pie` charts expand to a 24-color lightness-staggered palette keeping
  strong visibility on white (contrast ≥ 1.7 even after `pieOpacity` mixing) and
  ΔE2000 ≥ 10 across `2..=24` slices under Deuteranopia and Protanopia, scale the
  pie radius beside tall single-column legends, and normalize decimal mantissas
  and exponents so tiny equal values below `f32`/`f64` subnormals still draw two
  50% wedges.
- **Peak `@startchart` arrows & curve-only `--build` sweeps (REQ-202, REQ-204, REQ-217).**
  `annotation … <<arrow>>` reserves headroom near peak values so arrows always
  point downward toward their data point, and `omaspec play --build` on line
  charts keeps the title, axes, ticks, and grid static from frame 0 while
  sweeping only the data curve left-to-right.

## New in 1.7.7

- **Dependency Structure Matrix / DSM / N² (REQ-207, REQ-208).** `omaspec matrix`
  (and MCP `matrix`) now derives square `N × N` dependency matrices from Mermaid
  flowcharts, blocks, architectures, and class diagrams as well as PlantUML
  component, structure, and `@startflow` diagrams — without changing the source.
  Rows are sources, columns are targets, cells show edge labels or edge counts,
  subgraphs and packages render as spanning group headers, and matrices past 10
  nodes switch to compact numbered `1..N` columns so 30-node charts stay crisp.
  `--order source`, `--order group`, and `--order flow` (Tarjan SCC cycle blocks
  in topological flow order) highlight feedback cells and list `blocks` and
  `feedback` in JSON.
- **Radial layout & honest layout lint (REQ-209, REQ-210, REQ-211).**
  `layout: elk.radial` lays out Mermaid flowcharts and PlantUML component /
  structure diagrams (`!pragma layout elk.radial` / `skinparam layout
  elk.radial`) in concentric rings around the root with crossing-free angular
  sectors and separated disconnected subgraphs. Uncarried ELK layout values
  (`elk.stress`, `elk.mrtree`, `elk.force`, `circular`, and `elk.radial` on
  non-flowcharts) emit `unheeded-setting` warnings on the `layout:` line.
- **Mermaid `xychart` outlier clipping & `out-of-range` lint (REQ-205).** Values
  outside an explicit `y-axis low --> high` range clip cleanly at the plot area
  border instead of stretching the canvas, while `lint` emits an `out-of-range`
  warning on offending data lines.
- **Play bar wrapping & PlantUML `linetype` / hint parity (REQ-206, REQ-212–214).**
  Transition target names in the play bar never truncate with `…` or vanish
  across width changes; PlantUML `skinparam linetype curved` and `spline` draw
  natively, `polyline` draws straight diagonal segments distinct from `ortho`,
  and conflicting `A -right-> B`, `B -right-> C`, `A --> C` directional hints
  place `A` above `[B, C]` like Java PlantUML.

## New in 1.7.6

- **Lint and render always agree (REQ-197).** Every Mermaid diagram that `render`
  rejects (such as an incomplete edge `A -->`) is now reported as a `not-drawn`
  error on its line with exit 1 in `lint`, `lint --strict`, `check`, and
  `inspect`. PlantUML timing notes on `robust`/`analog`/`clock` rows are refused
  as errors instead of falsely claiming Java draws them.
- **Mermaid Markdown links, images, and `layout: grid` (REQ-198, REQ-199).**
  `[text](url)` and `<a href>` render as clickable links in Mermaid labels,
  `![alt](url)` renders as a clean `[image: alt]` notice without leaking `](`,
  and `layout: grid` with `@{ row, column }` arranges nodes on aligned grid
  tracks with no unheeded-setting warning.
- **Colorblind-safe palettes (REQ-200).** Sequential palettes across charts,
  git graphs, user journeys, and themes (`Palette::series()`) are ordered and
  tested for ΔE2000 ≥ 10 between adjacent colors under Deuteranopia and
  Protanopia.
- **Timing & `@startchart` fixes (REQ-165, REQ-201–204).** Robust timing state
  comments sit clear of vertical transition lines; dense scaled axes
  (`scale 1 as 8 pixels`) stagger up to 4 rows without dropping highlight
  boundaries; `@startchart` `annotation … <<arrow>>` points cleanly toward its
  data point and clears x-axis tick labels; and line-chart `--build` animations
  sweep left-to-right.
- **First-class Windows desktop polish.** Persisted main and detached window
  bounds, single-instance tab handoff via the private local `inbox/`,
  DX12 `Mailbox` presentation, a lightweight `omaspec.com` console companion,
  and user-level `install-windows.ps1` / `uninstall-windows.ps1` scripts.

## New in 1.7.5

- **Windows GUI launch & smoother multi-monitor DPI.** Double-clicking
  `omaspec.exe` on Windows no longer opens or keeps open a console window
  (`windows_subsystem = "windows"`), while redirected CLI pipes keep working.
  Detached windows inherit the main window's DPI scale immediately, redundant
  scale-factor events are ignored, and re-rasterization debounces across monitor
  boundaries.
- **Detached window pill & real corner minimap.** Ctrl+clicking in the detached
  diagram window keeps it foregrounded so the glowing pill glides smoothly from
  text to text, and internal focus switches between main and detached windows no
  longer trigger synchronous filesystem rescans. The corner minimap now renders
  the actual rasterized diagram miniature with a crisp viewport frame.
- **State-machine Ctrl+click pill on transition labels.** Ctrl+clicking a
  transition label in PlantUML or Mermaid `stateDiagram-v2` jumps to the label's
  column and moves the glowing pill onto the transition label instead of column 0.
- **Complete `<color:…>` and PlantUML note coverage.** Inline `<color:…>` tags
  now work in sequence `alt`/`opt`/`loop`/`group` headers, bracket components
  (`[ <color:…>Name</color> ]`), and Mermaid `journey` tasks. PlantUML
  `note bottom`/`note top` without `of` works in sequence, state (after `state`
  declarations/descriptions, with a clear `legend bottom` hint otherwise), and
  colored structure notes; activity `floating note` attaches to any step
  (`start`, `stop`, `endif`, `end fork`, stacked notes); and state diagrams
  support colored floating notes and `note left/right/top/bottom on link [#color]`.

## New in 1.7.4

- **Dark-look named colors & emoji PNG export (REQ-006 addendum, REQ-196).**
  Named inline and tag colors (`blue`, `green`, `DarkBlue`, `navy`, etc. in
  `<color:…>`, `<font color=…>`, `<span style="color:…">`, PlantUML inline
  styles, CSS `<style>`, and Mermaid `rect`) now lighten on `--look dark`
  identically to their hex equivalents even when no hex color appears in the
  diagram. Emoji sequences in Salt and PlantUML/Mermaid mindmaps emit explicit
  `x` coordinates per emoji chunk so `usvg` PNG exports never shift, overlap,
  or clip emojis.
- **Reliable *Color this box* & *Label to the other side*.** Right-clicking a
  box no longer lets arrow halos steal clicks on zoomed-out diagrams, exact
  delimited labels beat longer substrings, minimal-diff recolor edits keep
  focus on the colored box, and *Label to the other side* now works cleanly on
  self-loops, detoured/parallel level edges, swimlanes, mirrored `BT`/`RL`
  flowcharts, corner-adjacent wide labels, and chained arrows (verified across
  all 226 labeled wires in `examples/`).
- **Windows menu bar, folder persistence & global export path.** `Alt+Tab` no
  longer disarms/hides the menu bar and tapping `Alt` on Windows never hides a
  visible bar; opening a folder (menu, CLI, or drag-and-drop) persists both the
  folder and expanded subfolders immediately across restarts; exports reliably
  default beside each file on Windows (normalized Win32 dialog paths); and a
  new persistent global default export folder can be set or reset in
  *Settings → Export*, *File → Default export folder…*, or the Command Palette.
- **Lower-memory animation encoding.** `omaspec play` stores frame deltas and
  drops the GPU stage before encoding, keeping 600-frame plays well within
  memory budget.

## New in 1.7.3

- **Optional editorial look (`--look editorial`, REQ-195).** Draws with 1-px hairlines,
  no shadows (`<filter>`), and a strictly neutral achromatic palette when unmarked,
  reserving a single cobalt accent color (`#1D4ED8` / `#EFF6FF` / `#1E3A8A`) for marked
  nodes (`<<accent>>`/`<<highlight>>`, `:::accent`/`:::highlight`, or explicit node
  colors) with ≥ 4.5:1 contrast enforced throughout. Available in `render`, `play`,
  `export`, `[look]` in `omaspec-project.toml`, and *Edit → Skin → Editorial*.
- **Steadier layouts on small edits (REQ-002).** Unlabelled flat dead-end leaves pull
  less aggressively during upward straightening passes and zero-crossing framed layouts
  keep unframed boxes from jumping across sibling containers — cutting total `moved`
  across the 81-diagram line suite by 32.8 % (`1336.1 → 897.6`, `smart-home.puml`
  `88.7 → 11.4`) with zero regressions.
- **`timeline TD` long-word and tall-row polish (REQ-194).** Vertical timelines widen
  columns cleanly for long unbreakable words, wrap ultra-long tokens inside their
  cards, and space rows by their true tallest event height so section headers never
  touch or overlap wrapped events.

## New in 1.7.2

- **Windows editor & compatibility polish.** On Windows, the menu bar now starts visible
  by default, `Alt + drag` routes diagram lines smoothly without triggering the Win32
  system menu (`SC_KEYMENU`), export color and animation fold-container choices open in
  Omaspec's picker before the native save dialog, path comparisons across file watchers,
  tabs, `Ctrl+P`, and `omaspec git setup` handle casing, backslashes, and `\\?\` prefixes,
  Java PlantUML discovery finds `.exe`/`.cmd`/`.bat` wrappers with `COMSPEC`/`PATHEXT`,
  and theme labels adapt outside Omarchy.
- **Reliable color & label actions.** `<color:...>` (as well as `<font color=...>` and
  `<span style="color:...">`) parses consistently across PlantUML Creole, Mermaid labels,
  and state diagrams; *Color this box* works on aliases, IDs, declarations, and formatted
  labels across all supported diagram kinds; and *Label to the other side* flips labels
  cleanly across PlantUML and Mermaid diagrams (including inside nested containers).
- **Layout, playback, and chart fixes.** Component interface circle labels reserve space
  so adjacent names never overlap (REQ-190), `gitGraph` merge paths stay unbroken past
  commit labels (REQ-192), tall diagrams scale to fill `play --whole` and `--size` frames
  (REQ-193), sequence `--build` films no longer reveal half-clipped labels early
  (REQ-191), `skinparam nodesep`/`ranksep` applies to state machines (REQ-027 addendum),
  and Mermaid treemaps honor `valueFormat` natively (REQ-185).

## New in 1.7.1

- **Windows DirectX 12 default backend.** `omaspec.exe` now defaults to DirectX 12 on
  Windows instead of probing Vulkan and OpenGL in the same process, fixing immediate
  startup crashes (`0xC0000005` in `atio6axx.dll`) on AMD Radeon and hybrid-graphics
  laptops (`WGPU_BACKEND` and `ICED_BACKEND=tiny-skia` remain available as overrides).
- **No silent Mermaid fallbacks (`mmdr-only`).** `omaspec lint` and `omaspec check` now
  report every fallback to `mmdr` with its line and reason, and fail under `--strict`.
  Flowchart `~~~` edges to subgraphs, `fill:none,stroke:none` styles, and `gitGraph`
  frontmatter `config:` settings now render natively instead of falling back.
- **Cleaner flowcharts & git graphs.** Converging flowchart labels keep clear of foreign
  lines, multi-dash links (`---->`) span extra ranks, edges from the last sibling keep
  sibling order (`proven | assumed | wrong`), `flowchart.wrappingWidth`, `-->|"…"|`
  unquoting, centered `<br/>`/`<small>` titles, `direction LR` in disconnected subgraphs,
  and wrapped cherry-pick labels / full-width `gitGraph` playback framing all work cleanly.
- **Sharper `--build` and state machine playback.** `play --build --no-code` opens
  immediately on a visible frame 0, nodes sharing a name with a `classDef` appear on their
  own line, mindmap/WBS build edges never draw before their target nodes, and state
  machine titles stay crisp above the veil (including in HTML presentations).

## New in 1.7

- **Polished for Windows 11 (portable, zero-install).** Native Windows 10/11 COM file
  open/save/folder dialogs (no PowerShell), embedded multi-size app icon, `PerMonitorV2`
  HiDPI / `UTF-8` / `longPathAware` / `asInvoker` manifest, quiet background `git`
  (`CREATE_NO_WINDOW`), Defender-resilient atomic saves, and a portable `README-WINDOWS.txt`
  in the Windows ZIP.
- **Timing diagram playback & layout polish.** Playhead and play bar stay locked in sync
  on every moment, the play bar and HTML presentation show each lane's active state, the
  final frame clears all residual glow, `omaspec play --events 20,26` jumps to named
  timestamps, dense axis ticks stay visible (even under tight `scale`), and highlight
  captions stay inside their zone.
- **Salt columns & shape-preserving folds.** Multiline Salt groups joined with `|` render
  side by side as columns as Java PlantUML does, inline `} | {` combinations parse cleanly,
  and folding containers glide smoothly by their shape.

## New in 1.6

- **Play timing diagrams along the time axis.** Press F5 (or run `omaspec play` / export
  to HTML, GIF, WebP or APNG) on a timing diagram to scrub and step through timestamps
  with active-state highlights along the timeline.
- **Custom sketch looks from Excalidraw.** `omaspec theme --from-excalidraw FILE [--apply [DIR]]`
  extracts stroke, fill, paper, font and roughness into a reusable `[look]` sketch style
  for any diagram or project.
- **Collapsed Mermaid subgraphs & smoother folds.** Mermaid subgraphs with
  `view: collapsed` draw directly as folded nodes, container folds glide more smoothly
  with their wires, and column diagrams (Kanban, story maps, swimlanes, activity lanes)
  keep floating pill headers visible while scrolling.
- **Fixes & modular internals.** Robust timing labels stay cleanly on the Y-axis,
  `note top` / `note bottom` in activity diagrams are caught by lint, Windows debug test
  stacks stay well within limits, and the largest engine and editor modules were split
  into focused submodules.

## New in 1.5

- **Complete native PlantUML coverage.** Timing diagrams, Salt wireframes, Gantt charts
  with localized calendars, resources, closed days, `Print between`, `same_row_as`,
  notes and `<style>`, PlantUML 1.2026 structure diagrams, lines across containers,
  Creole (`<code>`, `<plain>`, `<sub>`, `<sup>`, hex emoji, inline `<math>`/`<latex>`),
  gradients across state/sequence/activity diagrams, SVG & sizeless sprites,
  preprocessor `!foreach`/JSON/`%splitstr`/`%invoke_procedure`, JSON highlight classes,
  YAML anchors/aliases/merge keys/tags, nested `nwdiag` groups, and cross-tree WBS
  arrows — all drawn natively in pure Rust with zero Java needed.
- **Source-derived SVG ids, onion & tighter C4 layouts.** Every box, line and icon
  carries a stable id from the source (ADR 0037), dense graphs stay readable with the
  onion layout (ADR 0039), C4 diagrams stay compact without label overlaps, and framed
  container ordering holds cleanly under fuzz testing.
- **Polished window & Windows builds.** Settings dialog, minimap overview, draggable
  pane grips, tooltips on every tool icon, subsetted Inter fonts in exported SVGs,
  bundled Omarchy themes, and native Windows `x86_64` releases alongside Linux
  `x86_64` and `aarch64`.

## New in 1.2

- **Between agents and people.** A state machine is the contract an agent implements:
  the system's trace is held against it (`omaspec trace --json`), and each deviation
  comes back as a task on its line of the diagram.
- **A run, live.** `omaspec preview flow.puml --follow run.jsonl` shows each agent where
  it stands as its orchestrator writes, filled where it waits for a person
  (`state Review <<decide>>`), red where it deviates.
- **Review by behavior.** `omaspec diff . --rev main --markdown` writes a pull request's
  comment, each changed machine drawn as Mermaid; a workflow to copy posts it.
- **Fixes an agent can make alone.** 13 of the 36 lint rules say their fix;
  `omaspec lint --fix` makes them.

## New in 1.1

- **PlantUML without Java, all of the three.** Every sequence, activity and state
  diagram of PlantUML's *Language Reference Guide* is drawn by Omaspec's own engines,
  the old activity syntax `(*) --> "Action"` too, with Creole headings and rules,
  `<img:…>` pictures from the project folder, gradients and a font per kind of element.
- **Mermaid swimlanes** drawn as bands, and git graphs that play commit by commit.
- **Folds on the command line.** `omaspec render FILE --fold Brewing` and
  `omaspec export DIR --fold NAME` draw containers folded, as the editor folds them.
- **Safer.** The sanitizer's fixes from a security review, and what the nightly
  fuzzing found.

## New in 1.0

- **Show it.** Shift+F5 presents a diagram full screen, the speaker's notes in the
  editor's window; `omaspec render door.puml -o talk.html` hands the talk on as one page
  that plays offline. `omaspec play` writes films and pages in vectors: a diagram
  building itself from its source, a scenario in lockstep with the machines of its
  participants, a file's history commit by commit, recorded traces flowing through a
  machine, a sweep through the themes, from sketch to ink.
- **A project as one page.** `omaspec export DIR --html` writes the map and every
  diagram into one file; a click zooms into a tile as the editor does.
- **More views of a machine.** Its table of states and events (`omaspec matrix`), its
  life cycle on a ring (`omaspec orbit`), its coverage as a trace river
  (`omaspec coverage --river`).
- **Diagrams only Omaspec draws.** Story maps (`@startstorymap`) and capability maps
  (`@startcapabilities`), beside signal flow.
- **Long diagrams stay readable.** A sequence diagram's participants stay on top as
  pills while it scrolls; a click on a word in the picture lands on its line.
- **A guide.** Every function with examples, as a
  [PDF](https://enhapu-afk.github.io/omaspec/guide/omaspec-guide.pdf).

## New in 0.9.9

A tester's round of 0.9.8, taken in:

- **Errors that name their cause.** An EBNF rule named `header` is the picture's header to
  PlantUML, and the error says so; an empty file is empty; a first line no diagram knows
  says that, not what a sequence diagram lacks; a Mermaid error names the line it is
  about, not the front matter above it.
- **Emoji drawn whole.** A family, a skin tone, a flag, a keycap or `🛋️` is one picture
  in the pane and in every export, and the words around it keep their spacing.
- **Interfaces as lollipops.** `[Renderer] ..> () "Clipboard"`, `() HTTP` and an
  `interface` beside components are small circles with their names beside them, as
  PlantUML draws them. `skinparam componentStyle` and `packageStyle`, and `+{static}`
  members, draw without Java too.
- **Mermaid Gantt charts** name their axis in `axisFormat`, tick by `tickInterval` and draw
  `vert` lines natively.
- **Steadier plays.** Options that would show their numbers alone take a second row, and
  the bar has it from the start; a fold's inner end no longer glides onto the diagram's;
  a box under a scenario's veil keeps its color. `omaspec play --colors 32 --lossy 15`
  makes a GIF about a third smaller.
- **Lint.** An Open Iconic name the set lacks (`<&camera>`) is drawn as nothing, as in
  PlantUML, and lint names the icons that come close; `--strict` fails on a diagram only
  the Java PlantUML draws.

## New in 0.9.8

- **A fold that glides.** Fold a container and its boxes glide to their new places, each
  drawn from a picture of its own that the engine marks as it draws: states, classes,
  packages, components, use cases, C4, Mermaid flowcharts, mind maps, WBS and JSON or
  YAML cards. Lines travel with their boxes and their words with them, the title and the
  legend glide to where they go, and a JSON card keeps its rows where they are. Nothing
  of one box is cut out of another any more, and the first frame is the picture before
  to the pixel, the last the new one. A picture from the Java PlantUML fades.
- **Steadier on screen.** The fold buttons wait until the boxes have arrived; folding at
  the caret works while the last fold still glides; a pan that stops a zoom no longer
  leaves the new picture behind the old one.
- **Plays and folds recorded as the window draws them.** `omaspec play` takes its
  pictures the way the window does, so a GIF shows what the window shows.
- **`--version` tells the commit** a build comes from: `0.9.8+3b94dc3` for a build of
  `main`, `0.9.8` for the release.

## New in 0.9.7

- **Plays that record anywhere.** A play recorded without a GPU looks as it does on one,
  and every GIF is drawn frame by frame on a clock of its own: all its frames, the same
  each time, and on a GPU in a third of the time. `play` checks its `--events` before it
  draws, keeps to `--width`, and without events walks ways it has not taken yet.
- **Mermaid as Mermaid draws it.** The thirty shapes Mermaid 11 names, `A@{ shape: doc }`
  and its kin, are drawn, not written into a box; a node named `title`, a dash in an
  asymmetric box and a node beside an invisible link are no longer lost or doubled;
  generics read `Crate<T>`.
- **Clearer pictures.** A generic PlantUML class is one class; a Salt tree keeps its
  columns, and a block may stand in a row; a cloud holds what it says; a Sankey's columns
  stand as far apart as their names need; timing states keep their names; a state's note
  keeps off the lines into it; `Re-run` stays a word in Ditaa.
- **Told, not hidden.** Lint names a line only the Java PlantUML draws; `render` names
  the characters no installed font draws, and `--fit` draws a picture past 100 million
  pixels at the largest scale that fits.

## New in 0.9.6

- **Export as you would expect.** Right-click the diagram, *Export as ›* SVG, PNG, JPEG,
  PDF, Markdown or ZIP, and Omarchy's own save dialog opens, with the colors to draw it
  in as a choice beside the name.
- **Gantt charts over years.** `printscale weekly`, `monthly`, `quarterly` and `yearly`,
  as PlantUML draws them, up to 20 × 365 days, and durations in months.
- **A steadier play.** The bar under a play keeps its height, so the diagram above it never
  jumps; options that would not fit one line with their names take a second from the
  start. It calls a state by the name its box shows, an option by its whole label with
  its action, and a diagram with two ways from the start ends when both have.
- **Timelines that wrap.** A long event breaks inside its card, as Mermaid draws it.
- **Tested harder.** Every reader and drawer is fuzzed each night, and properties of
  machines, scenarios and traces are checked on thousands of generated ones.

## New in 0.9.5

- **Views from the behavior.** A state machine as a table, states down and events across;
  what changed since the last commit drawn over its new version; what recorded traces
  covered, and missed, drawn over the machine; a trace as a timing diagram.
- **Architectures, elegant or playful.** C4-PlantUML and ArchiMate drawn by Omaspec,
  Open Iconic icons and sprites in the color of the words, cards with lists and emoji,
  a line within a rank, and a box placed by a word: `D below C`, `level with`.
- **More PlantUML without Java.** JSON and YAML (as a tree or nested, branches that
  fold), network diagrams, Salt wireframes, EBNF and regular expressions as railroads,
  and Ditaa.
- **More Mermaid on Omaspec's own drawers.** Requirement diagrams, ZenUML, and the
  packet, radar, treemap, sankey, XY and quadrant charts.
- **Fast when dense.** A flowchart of 150 boxes and 476 lines is laid out in under half a
  second, where it took close to a minute; CI holds it there.
- **An outline beside the source**, and an example from the gallery put in where the caret
  is.

## New in 0.9.4

- **Runs outside Arch.** The release binary starts on glibc 2.35 and newer (Ubuntu 22.04,
  Debian 12); the one of 0.9.3 asked for Arch's. There is one for ARM (aarch64) too.
- **An editor that helps.** The source colored by what a word is, what could be written
  offered as you type, a finding with its fix, find in the file, and the menus a mouse
  expects.
- **More of both languages.** Mermaid's git graph and kanban board drawn by Omaspec;
  `<style>`, stereotypes and shadows in PlantUML's structure diagrams, mind maps and WBS.
- **Trees that fold.** A branch of a mind map or a WBS folds into its box and glides out
  of it.

## The editor

- Lint findings while you type; outline; Ctrl+click in the diagram jumps to the word.
- Compare a diagram with another tab or with any git commit, as pictures or changed lines;
  a project's history by what changed in the behavior.
- The diagram in its own window for a second monitor; a preview window for Neovim users.
- Follows `omarchy theme` and `omarchy font set` live; a Hyprland binding, a menu entry
  and themed colors included.
- Exports SVG, PNG and PDF with the source inside, so an image opens as a diagram again;
  a whole project as linked SVGs and a ZIP anyone can open in a browser.
- 28 examples to start from (Ctrl+Shift+E), and every command in a palette
  (Ctrl+Shift+P).

## Drawing

Omaspec draws most diagrams with its own engines, in a few milliseconds: PlantUML
sequence, activity, state, class, component, use case, deployment, object, timing and
Gantt diagrams, mind maps, WBS, JSON, YAML, network diagrams, Salt wireframes, EBNF and regex railroads, Ditaa drawings and formulas, and Mermaid flowcharts, state and
sequence diagrams (state diagrams of both languages by the same engine). The other
Mermaid types are drawn by mmdr, a Rust library, in the same
process. A few PlantUML types (Graphviz and tree diagrams) it does not draw yet and says so; if you
install the optional `plantuml` package (Java), Omaspec hands just those to it,
confined with Landlock. Omaspec reads state and sequence diagrams as PlantUML 1.2026.8
does; a test holds the two readings against each other.

Large diagrams too: a delivery drone with 45 states up to four levels deep, two regions
side by side and 72 transitions, drawn in about 30 ms
([its source](https://github.com/enhapu-afk/omaspec/blob/main/examples/drone/delivery-drone.puml)).

![A large state machine: the flight of a delivery drone with two regions side by side, and its delivery](https://raw.githubusercontent.com/enhapu-afk/omaspec/main/docs/images/drone.png)

## Install

Omaspec is not in the AUR yet, because the AUR takes no new accounts at the moment.
Until it does, build the package from the repository:

```bash
git clone https://github.com/enhapu-afk/omaspec
cd omaspec/packaging/aur/omaspec-bin
makepkg -si
```

This installs the release binary with the desktop entry, the icon and the file types,
so file managers open `.puml` and `.mmd` files with Omaspec. On other distributions, take
the binary from the [release](https://github.com/enhapu-afk/omaspec/releases/latest).

The [getting started guide](https://github.com/enhapu-afk/omaspec/blob/main/docs/guide/README.md)
walks you through a state machine, a scenario and a recorded trace in ten minutes.

## What's next

- **Windows.** The engine and the binary already build for it; the clipboard, the font
  and the palette without Omarchy come next.
- **Even cleaner lines.** Labels of lines between closed containers, fewer crossings where
  frames set the order.
- **The AUR**, as soon as it takes new accounts.

## Status

Omaspec is young: well tested (unit and golden tests, a comparison with the Java
PlantUML, fuzzing, a measure of how clean the lines are), but little used outside its
tests so far, so you will find rough edges. Issues, diagrams it draws wrong, and wishes
are very welcome: https://github.com/enhapu-afk/omaspec/issues
