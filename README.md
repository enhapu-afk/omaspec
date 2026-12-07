<p align="center">
  <img src="packaging/omaspec.svg" width="96" alt="">
</p>

<h1 align="center">Omaspec</h1>

<p align="center">
  <b>PlantUML and Mermaid, drawn as you type and understood as behavior.</b><br>
  A native diagram editor for <a href="https://omarchy.org">Omarchy</a>, written in Rust.
</p>

<p align="center">
  <a href="https://github.com/enhapu-afk/omaspec/actions/workflows/ci.yml"><img src="https://github.com/enhapu-afk/omaspec/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/enhapu-afk/omaspec/releases/latest"><img src="https://img.shields.io/github/v/release/enhapu-afk/omaspec" alt="Release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue" alt="MIT license"></a>
</p>

<p align="center">
  <a href="#install">Install</a> ·
  <a href="docs/guide/README.md">Getting started</a> ·
  <a href="docs/guide/reference.md">Reference</a> ·
  <a href="ROADMAP.md">Roadmap</a>
</p>

![The editor: the project tree, a state machine in the source, the diagram in the theme's colors](docs/images/hero.png)

The source in the middle, the live diagram on the right, in the colors of your Omarchy
theme and the font `omarchy font set` picked. One binary with its own engines: no Java,
no browser, no network, and it sends nothing anywhere.

## Why Omaspec

### It draws as you type

Omaspec draws with its own engines, in a few milliseconds: PlantUML sequence, activity,
state, class, component, use case, deployment, object, timing and Gantt diagrams,
C4-PlantUML, ArchiMate, network diagrams, Salt wireframes, EBNF and regex railroads, Ditaa
drawings, mind maps, WBS, JSON, YAML and formulas, and Mermaid flowcharts, state and sequence diagrams.
Three kinds no other tool draws are its own: signal flow (`@startflow`), story maps
(`@startstorymap`), the backbone of a product with what goes into each release, and
capability maps (`@startcapabilities`), what a business can do, colored by how mature
each part is. The
other Mermaid types are drawn by mmdr, a Rust library, in the same process. A dense
flowchart, 150 boxes and 476 lines between them, is laid out in under half a second. Lint findings
are underlined while you type, and a Ctrl+click in the diagram jumps to its line in the
source.

Large diagrams too: the delivery drone in [`examples/drone`](examples/drone) has 45
states up to four levels deep, two regions running side by side and 72 transitions, and
Omaspec draws it in about 30 ms.

![A large state machine zoomed in: the flight of a delivery drone with two regions side by side, and its delivery](docs/images/drone.png)

Code becomes a picture: `omaspec play parcel.puml --build -o build.gif` walks a caret down
the source and lets the diagram build itself up beside it, each line setting down what it
draws; as `.html` it is a page in vectors that plays in any browser.

![Code becomes a picture: a caret walks down the source of a parcel's way, and the state machine builds itself up beside it](docs/images/build.gif)

### It reads your diagram as behavior

A state diagram is the state machine it specifies, and a sequence diagram is a scenario,
in PlantUML and Mermaid alike. Omaspec checks them while you type: a state no path
reaches, a state nothing leaves, one event leading two ways with no guard to choose. A
scenario is checked against the state machines of its project: every message must be an
event its receiver can take, in the order the scenario sends them.

![A scenario checked against the door's state machine: the door is open and cannot be locked](docs/images/specs.png)

F5 on a scenario, or `omaspec play keys.puml --lockstep -o lockstep.gif`, shows it happen: the scenario plays
beside the state machines of its participants, and as each message reaches its receiver,
the receiver's machine takes the transition it fires. Where a machine cannot take a
message, the message runs red, the machine's state flashes, and its bar says why. As
`.html` it is a page in vectors that plays in any browser.

![A scenario played in lockstep with the machines of a door and an alarm: the guest locks the door, arms the alarm, and tries to open the locked door, which the door's machine refuses](docs/images/lockstep.gif)

### Play it

F5 runs the diagram on screen. The states the machine is in light up, you pick what
happens next, and a light runs along each transition. A scenario unfolds message by
message, a timing diagram sweeps left to right along its time axis with each lane's
state in the bar, and a git graph steps commit by commit. `omaspec play door.puml -o door.gif --events open,close` writes such a play as
a GIF (or in full color as `.webp` or an animated `.png`, and on a timing diagram
`--events 20,26` jumps to named timestamps), for a presentation or a pull
request. Shift+F5 presents it: the diagram full screen, played with a presenter's remote,
and the comments above each step's line as speaker notes in the editor's window.

![A state machine playing: a light runs along the transition to the next state](docs/images/play.gif)

### Hold a recorded trace against it

`omaspec trace run.jsonl` plays what a running system logged through its state machines
and says where it deviated, with the time. The editor plays the trace in the diagram,
line by line, and the bar turns red where the system did what the specification does
not allow. `omaspec coverage door.puml --traces night.jsonl -o door-cov.svg` draws how
much of the machine the traces took: what was taken in green with how often, what never
was dashed in red; `--min 80` holds a share in CI.

![A recorded trace played in the diagram, stopped where the door took an event it cannot take](docs/images/trace.png)

`omaspec play order.puml --traffic week.jsonl -o traffic.gif` lets all of it flow at
once: every object of the traces a dot running through the machine, each way glowing
the more dots take it, the ways never taken blinking grey at the end, and a dot turning
red where its trace leaves the machine.

![A week of recorded orders flowing through the order's state machine as dots: the ways taken glow, the return was never taken, and one order shipped before it was paid turns red](docs/images/traffic.gif)

### It looks like your Omarchy

Omaspec follows `omarchy theme` and `omarchy font set` while it runs, and draws the
diagrams in the theme's colors without touching the files. Every bundled theme is
checked for legible colors, the gallery's diagrams in each of them too.

![Tokyo Night, Catppuccin Latte, Gruvbox and Rosé Pine](docs/images/themes.png)

### And more

- **Projects.** `omaspec new shop`, or *New project* in the editor, makes a folder with a
  first diagram and `omaspec-project.toml`. Every diagram below it is checked against
  the whole project, however it was opened.
- **Diagrams that link.** A state links to the diagram of its name: click it and the
  view zooms in, Alt+Left zooms back out. A project's map is made from its diagrams:
  each a tile with its picture, a folder a frame, and arrows for what plays, opens and
  includes what; a diagram stands above the one it leads to. `omaspec play
  omaspec-project.toml --dive Day/Order/Payment -o flight.gif` flies from the map down
  the links and back out.

![The map of a shop: three scenarios in a folder play the orders, which open the checkout](docs/images/map.png)

- **Fold and focus.** Fold a nested state, a package or a subgraph to its box, and
  Shift+click a box to see only it, its neighbors and the lines between them.
- **A layout you can steer.** Drag a line or a box with Alt; the shape goes into the
  file as a comment and holds in any theme. `skinparam handwritten true` or Mermaid's
  `look: handDrawn` draws the diagram by hand, the same picture every time.
- **Compare** a diagram with another tab or any git commit, as pictures side by side or
  as changed lines. `omaspec diff` says what changed in the *behavior*: states,
  transitions and messages, not layout. `omaspec play parcel.puml --history -o
  history.gif` plays how it grew: every commit that changed it glides into the next,
  the commit under it, what came glowing green and what changed amber. `--from v1.0`
  travels from one commit to now, for a review.

![A diagram's history: a parcel's state machine grows commit by commit, each version gliding into the next, the commit's message under it](docs/images/history.gif)
- **Convert** a state machine or scenario between PlantUML and Mermaid, only when the
  result means the same.
- **Images that remember.** Exported PNGs and SVGs carry their source; drop one on the
  window and it opens as a diagram again.
- **Next to Neovim.** `omaspec preview flow.puml` is a window that renders again on every
  save.
- **For scripts and AI agents.** Every check is on the command line, with JSON output and
  exit codes. `omaspec check DIR` runs them for CI, and `omaspec mcp` is an MCP server
  with the same tools.
- **The same picture everywhere.** A diagram is drawn byte for byte the same whatever
  language the system is set to; a test draws every example under five locales.
- **28 examples** to start from, as tiles drawn on the spot (Ctrl+Shift+E).

![The gallery of examples](docs/images/gallery.png)

## Install

On Omarchy (or any Arch Linux), build the package from this repository:

```bash
git clone https://github.com/enhapu-afk/omaspec
cd omaspec/packaging/aur/omaspec-bin   # the release, prebuilt
makepkg -si                            # or in ../omaspec: the release, built from source
```

The packages go to the AUR (`omaspec`, `omaspec-bin`, `omaspec-git`) as soon as it takes
new accounts again; then `yay -S omaspec-bin` will do.

The packages also install the desktop entry, the icon and the file types, so file
managers open `.puml` and `.mmd` files with Omaspec, and the Omarchy templates (a
Hyprland binding, a menu entry, themed colors) under `/usr/share/omaspec/omarchy`.

Elsewhere, take the binary from the [latest release](https://github.com/enhapu-afk/omaspec/releases/latest),
or build it with Rust 1.89 or newer. The binary runs on glibc 2.35 or newer (Ubuntu
22.04, Debian 12).

```bash
cargo build --release -p omaspec-app   # the binary is target/release/omaspec
```

The release also ships a portable Windows 11 `x86_64` `.zip` (`omaspec.exe`, no
installer or administrator rights needed, native file dialogs, clipboard, PerMonitorV2
HiDPI, and automatic Light/Dark mode). On ARM Linux (`aarch64`), `makepkg -si` in
`packaging/aur/omaspec-bin` installs it. ARM is best effort: Omaspec has not been run on ARM hardware yet,
and reports are welcome as issues.

Optional: `plantuml` for the few PlantUML types Omaspec does not draw itself yet (Graphviz and tree
diagrams), `wl-clipboard` to copy diagrams, `git` to compare with commits.

## Quick start

```bash
omaspec ~/diagrams          # the editor, with that folder in the sidebar
omaspec new ~/specs/shop    # or start a project: a first diagram, and a map made of all of them
```

1. **Ctrl+Shift+E** opens the examples. Pick *A coffee machine* and press **F5**: it
   plays.
2. **Ctrl+N** opens a new tab. Type a diagram; it is drawn after a short pause.
3. **Ctrl+Shift+P** lists every command, so you never need to remember a key.

The [getting started guide](docs/guide/README.md) walks you through a state machine, a
scenario and a recorded trace in ten minutes. The [reference](docs/guide/reference.md)
has every key and command.

## What's next

- **Even cleaner lines.** Fewer crossings and detours, lines that keep clear of frames and
  labels, closer to what Graphviz draws.

More in the [roadmap](ROADMAP.md#next). Ideas and wishes are welcome as
[issues](https://github.com/enhapu-afk/omaspec/issues).

## Status

Omaspec is young: well tested (unit and golden tests, a comparison with the Java
PlantUML, fuzzing), but little used outside its tests so far, so you will find rough
edges. Issues, and diagrams it draws wrong, are very welcome;
[CONTRIBUTING.md](CONTRIBUTING.md) says how to report them and how to build and test. The
[roadmap](ROADMAP.md) has the plan, [docs/adr](docs/adr) the decisions.

## License

MIT. The editor widget is [scrive](https://github.com/robbym/scrive) (MIT), built from a
copy with small additions in [vendor](vendor). JPEG export uses
[jpeg-encoder](https://github.com/vstroebel/jpeg-encoder), whose DCT is derived from the
Independent JPEG Group's software. The words of a sketch are set in
[Excalifont](https://plus.excalidraw.com/excalifont), copyright 2024 Excalidraw, built
into the binary as its Latin subset under the SIL Open Font License 1.1
([OFL.txt](crates/omaspec-render/fonts/OFL.txt)); Excalifont is a trademark of
Excalidraw. The words of every other diagram are set in
[Inter](https://rsms.me/inter/), copyright 2016 The Inter Project Authors, built in as
subsets of four cuts under the same license (the same file). A diagram drawn or
exported with either is not bound by that license.
