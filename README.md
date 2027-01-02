# Monospace

[![crates.io](https://img.shields.io/crates/v/monospace.svg)](https://crates.io/crates/monospace)
[![docs.rs](https://docs.rs/monospace-core/badge.svg)](https://docs.rs/monospace-core)
[![CI](https://github.com/andresmoschini/monospace/actions/workflows/ci.yml/badge.svg)](https://github.com/andresmoschini/monospace/actions/workflows/ci.yml)
[![Built With Ratatui](https://ratatui.rs/built-with-ratatui/badge.svg)](https://ratatui.rs/)
[![MIT license](https://img.shields.io/crates/l/monospace.svg)](LICENSE)
[![Sponsor on GitHub](https://img.shields.io/badge/Sponsor-GitHub%20Sponsors-ea4aaa?logo=githubsponsors&logoColor=white)](https://github.com/sponsors/andresmoschini)
[![Support on Ko-fi](https://img.shields.io/badge/Ko--fi-Support-72a4f2?logo=kofi&logoColor=white)](https://ko-fi.com/andresmoschini)
[![Monospace Studio — live in your browser](https://img.shields.io/badge/Monospace_Studio-Live_in_your_browser-B91C1C?labelColor=15803D)](https://monospace-studio.andresmoschini.workers.dev/)

> ASCII diagramming, built one honest commit at a time.

**Monospace** is a set of applications and libraries for creating diagrams using ASCII characters —
think boxes, connectors, flowcharts, and architecture sketches, all rendered in plain monospaced
text.

🌐 **Project page:** <https://andresmoschini.github.io/monospace/> — features, gallery and
downloads.

🌐 **In your browser:** [Monospace Studio](https://monospace-studio.andresmoschini.workers.dev/)
renders Monospace diagrams through WebAssembly, no install needed, and was shipped for
[Merry Shipmas ’26](https://merryshipmas.com/). Its source is in
[andresmoschini/monospace-studio](https://github.com/andresmoschini/monospace-studio).

![Monospace routing connectors between two boxes in the terminal](site/assets/demo-connectors.gif)

```sh
brew install andresmoschini/tap/monospace   # macOS and Linux
scoop bucket add andresmoschini https://github.com/andresmoschini/homebrew-tap
scoop install andresmoschini/monospace      # Windows, after the bucket
cargo install monospace --locked            # or compile from source
cargo binstall monospace                    # or download the pre-built archive
```

Pre-built binaries for Linux, macOS and Windows are on the
[releases page](https://github.com/andresmoschini/monospace/releases/latest).

## What is Monospace?

Diagrams belong where engineers read and write: next to the code, in commit messages and in design
discussions. Monospace draws them in plain text, with monospaced ASCII and Unicode box-drawing
characters, so a diagram diffs cleanly with `git diff`, sits inside a Markdown fence, pastes into a
pull request and reads in a terminal without a special viewer.

- **Shapes that compose.** Crossing lines become junctions, adjacent boxes share their borders, and
  the front-most fill covers what is behind it.
- **Connectors that route themselves.** They find an orthogonal path between two shapes and follow
  along as the shapes move.
- **Edit in the terminal.** Select, type labels in place, resize boxes and lines, and drive
  everything from a menu bar with the mouse or the keyboard.
- **Undo without fear.** Every change is a reversible step.

![Editing text and resizing shapes](site/assets/demo-edit-text-resize.gif)

## How it compares

Monospace is not the first way to draw a diagram from text, and it is not the right tool for every
diagram. The honest shape of the choice:

|                         | Monospace               | Mermaid                      | ditaa             | Hand-written ASCII |
| ----------------------- | ----------------------- | ---------------------------- | ----------------- | ------------------ |
| Interactive terminal UI | Yes                     | No                           | No                | —                  |
| Non-interactive CLI     | `monospace-cli`         | `mmdc`                       | Yes               | —                  |
| Connectors route        | Yes, when a shape moves | Yes, by the layout engine    | No, you draw them | No                 |
| Layout                  | Manual placement        | Automatic                    | Manual            | Manual             |
| Output                  | The plain text itself   | SVG, PNG or HTML from source | PNG from ASCII    | The text itself    |
| Runs on                 | Linux, macOS, Windows   | Node.js or a browser         | Java              | Any editor         |

If the diagram should be computed from a compact description, Mermaid's automatic layout is the
better tool. Monospace is for the case where the picture is the artifact and its exact cells matter:
architecture sketches, sequence flows and annotated notes that a person places and then edits.

The project is early — the terminal editor is still evolving alongside the web app — and this
section names what it is good at now, not what it will grow into.

More pictures are in the [gallery](https://andresmoschini.github.io/monospace/#gallery), and
pre-built binaries on the [project page](https://andresmoschini.github.io/monospace/).

## Install

Homebrew, on macOS and Linux, installs the pre-built binary and upgrades it with `brew upgrade`:

```sh
brew install andresmoschini/tap/monospace
```

Scoop, on Windows, installs the same release:

```sh
scoop bucket add andresmoschini https://github.com/andresmoschini/homebrew-tap
scoop install andresmoschini/monospace
```

Both install `monospace`, the interactive editor. Neither installs `monospace-cli`, the
non-interactive renderer, which is published on crates.io only.

Or compile the [`monospace`](https://crates.io/crates/monospace) crate from crates.io. `--locked`
builds from the versions in the crate's `Cargo.lock` rather than from whatever the registry resolves
that day, and this workspace pins the crates it is built from with `=` for the same reason:

```sh
cargo install monospace --locked
```

With [`cargo-binstall`](https://github.com/cargo-bins/cargo-binstall), the same crate installs from
the pre-built archive instead of compiling:

```sh
cargo binstall monospace
```

The libraries it is built from are published beside it, under the same version:
[`monospace-core`](https://crates.io/crates/monospace-core),
[`monospace-diagram`](https://crates.io/crates/monospace-diagram),
[`monospace-editing`](https://crates.io/crates/monospace-editing),
[`monospace-description`](https://crates.io/crates/monospace-description),
[`monospace-glyph-sets`](https://crates.io/crates/monospace-glyph-sets), and the non-interactive
renderer [`monospace-cli`](https://crates.io/crates/monospace-cli).

The libraries' API documentation is built on docs.rs, and the badge above opens it at
[`monospace-core`](https://docs.rs/monospace-core), the crate that holds the domain. The two
applications are binaries with no library API of their own, so docs.rs has nothing to build for
them.

## Working with AI agents

An agent can drive the renderer without a screen, a session or a model of the terminal: it writes a
JSON description, runs `monospace-cli`, and reads the picture back. Every coordinate is explicit, so
the output does not depend on a layout engine and the same description always draws the same cells.

```sh
cargo install monospace-cli --locked    # the renderer, which is not the editor
monospace-cli diagram.json --size 60x20
```

Ask for a description rather than for ASCII art:

> Write a Monospace description for a three-tier web application: a browser box, an API box and a
> database box, connected left to right with light connectors. Put it in a 60×20 window as JSON with
> `next_id` and `shapes`, using boxes of at least 12×3, and render it with
> `monospace-cli diagram.json --size 60x20`. Fix any shape the window clips rather than widening it.

The full format, the connector endpoints and the mistakes worth checking are in
[docs/ai-agents.md](docs/ai-agents.md). The repository also ships [`llms.txt`](llms.txt) for an
agent that reads a single index, and a portable [`SKILL.md`](skills/monospace-diagrams/SKILL.md) for
an agent that supports skills.

## Why this project exists

This isn't primarily about shipping a diagramming tool. It's a deliberate exercise in learning how
to work effectively with **Spec-Driven Development**, and in practicing solid **Rust architecture,
design, and idioms** along the way. The diagrams are the vehicle; the process is the point.

The idea, part of the domain logic, the design and the model come from a private project of the same
author that will not be published — see [the model](docs/model.md) for the full note. The Rust
architecture, the implementation and the reasoning behind each decision are this repository's own,
even where some carry over an approach already worked out in that project.

## How we're building it

- **Methodology:** Spec-Driven Development — one issue, one branch, one pull request, and a spec
  when there is a decision to agree before the code.
- **Language:** Rust.
- **Cadence:** small, incremental commits. Each one aims to leave the project in a working,
  demonstrable state — no long-lived broken branches, no giant reveals.

The process, the commands and what each check owns are in [CONTRIBUTING.md](CONTRIBUTING.md);
[docs/workflow.md](docs/workflow.md) is the same thing written long, for when the question needs
more than a table.

## Roadmap

Two boards carry the plan, both built from the open issues:

- **[Roadmap](https://github.com/users/andresmoschini/projects/2/views/1)** lanes every open issue
  under **Now**, **Next** or **Later**. Each one also carries an `Area` — `core`, `tui`, `tooling`,
  `wasm` or `web` — which is the stage of the project it belongs to.
- **[Active](https://github.com/users/andresmoschini/projects/2/views/2)** narrows the same items to
  what is in flight: the ones under `Now` and the ones marked `In Progress`.

**Where it stands.** The stages are the core library, a minimal CLI, the interactive TUI,
WebAssembly (`monospace-wasm`), and the web app, each built on a working foundation from the one
before it. Core, CLI, TUI, and WebAssembly are all shipped in the current release and continue to
evolve in parallel — new primitives, editing commands, and TUI polish land alongside the browser
work. The horizons say what comes next, not when: nothing on the board is a promise of a date.

**The web stage is live and in progress.**
[Monospace Studio](https://monospace-studio.andresmoschini.workers.dev/) is its first app: it lives
in [andresmoschini/monospace-studio](https://github.com/andresmoschini/monospace-studio) and renders
and edits diagrams directly in the browser through `monospace-wasm`.

**Why the CLI comes before the TUI.** The CLI is the smallest consumer that can prove the domain
works end to end: it has no editing surface, no state and no event loop, so what it exercises is the
drawing and nothing else. A TUI is a far larger consumer, and building it first means debugging
rendering and input handling in the same sitting, with the drawing the least trustworthy of the
three. Splitting them means the rendering is trusted before anything has to be interactive, and it
means the core's public API is settled by its first consumer rather than by its most demanding one —
the TUI then adds no domain logic at all. The name `monospace` is reserved for that interactive
binary, which is why this one is `monospace-cli`.

## Current status

🚧 **It draws, and it edits.** Boxes, optionally filled; lines; text; and connectors that route
themselves between two endpoints, however far apart those are. Where two shapes meet, their strokes
compose into a single cell rather than one overwriting the other, so a crossing becomes a junction
and two boxes share a corner — and the front-most shape's fill is what covers what is behind it:

<!-- render: 20x7
{
  "next_id": 7,
  "shapes": [
    { "kind": "box", "id": 1, "at": { "x": 0, "y": 0 }, "size": { "width": 4, "height": 3 },
      "stroke": "light", "fill": "░" },
    { "kind": "box", "id": 2, "at": { "x": 3, "y": 1 }, "size": { "width": 4, "height": 3 },
      "stroke": "double", "fill": "░" },
    { "kind": "line", "id": 3, "at": { "x": 0, "y": 5 }, "len": 9, "orientation": "horizontal",
      "stroke": "light" },
    { "kind": "line", "id": 4, "at": { "x": 5, "y": 3 }, "len": 4, "orientation": "vertical",
      "stroke": "light" },
    { "kind": "connector", "id": 5, "from": { "at": { "kind": "point", "x": 7, "y": 1 }, "leaving": "right",
        "terminal": { "kind": "glyph", "glyph": "◄" } },
      "to": { "at": { "kind": "point", "x": 16, "y": 4 }, "leaving": "left",
        "terminal": { "kind": "arm" } },
      "stroke": "light" },
    { "kind": "box", "id": 6, "at": { "x": 16, "y": 3 }, "size": { "width": 4, "height": 3 },
      "stroke": "heavy", "fill": "▓" } ] }
-->

```text
┌──┐
│░░╠══╗◄───┐
└──╢░░║    │
   ╚═╤╝    │    ┏━━┓
     │     └────┨▓▓┃
─────┼───       ┗━━┛
     │
```

<!-- /render -->

A diagram is an ordered set of shapes, each carrying the identity the order is addressed by, and it
draws front to back into a window the caller gives it — which is what makes moving one shape forward
change the picture. Nine glyph tables are in reach: the core's own Light and eight more held beside
it, so the same box draws in ASCII, Double, Heavy and their combinations without a second code path.

**The interactive application is here.** It starts from a blank diagram or from the demonstration,
opens a description by name, saves it and exports it as plain text; it selects, moves, resizes,
rotates, duplicates, labels, restyles, reorders and deletes shapes; and it undoes and redoes,
disabling each menu entry when nothing is left to give back. The two rows along the bottom say what
the diagram reaches — or what the selected shape is — and offer only the commands that shape can
take, so the shortest way to learn a key is to select a shape and read the row. The table below is
the map.

Behind that, and all of it enforced rather than merely intended:

- **162** tests in `monospace-core`, **1207** across the workspace.
- **1856** renderings across 8 snapshots, pinning every arrangement of the connector's route — a
  range too wide to assert by hand, so a change to it is **reported** rather than reviewed: how many
  cases moved, in which families, and three examples with before and after.
- A single quality gate (`cargo xtask check`) the pre-commit hook and CI run identically, including
  the check that keeps the portable crates compiling for WebAssembly, so stage 4 stays reachable
  instead of becoming a rewrite.

Still missing, and named here rather than implied: choosing a box's fill from the keyboard, which
the description sets and the application does not
([#306](https://github.com/andresmoschini/monospace/issues/306)); and a status line too long for the
screen, which is truncated rather than wrapped
([#280](https://github.com/andresmoschini/monospace/issues/280)).

## Keys

The editor answers to two kinds of key: the ones below, which mean the same thing wherever the
diagram has the keyboard, and the ones the status bar offers for whatever is selected. This table is
the first kind and the map of the second; [`docs/contextual-ui.md`](docs/contextual-ui.md) is the
exhaustive list.

All but the forced exit reach the application wherever the keyboard is, when nothing else has
claimed the key; `Ctrl+Shift+Q` is answered before anything else, even a dialog that holds the
keyboard:

<!-- keys: anywhere -->

| Key            | Does                                                |
| -------------- | --------------------------------------------------- |
| `Ctrl+N`       | Starts a new blank diagram                          |
| `Ctrl+O`       | Opens a description                                 |
| `Ctrl+S`       | Saves the diagram                                   |
| `Ctrl+Q`       | Quits                                               |
| `Ctrl+Z`       | Undoes                                              |
| `Ctrl+Shift+Z` | Redoes                                              |
| `Ctrl+Y`       | Redoes                                              |
| `Ctrl+Shift+M` | Copies the diagram as fenced Markdown               |
| `Alt+M`        | Copies the diagram as fenced Markdown               |
| `Ctrl+J`       | Generates or modifies the diagram with AI           |
| `Ctrl+F`       | Centers the view on the diagram                     |
| `Alt+↑`        | Pans the view up (1 row)                            |
| `Alt+↓`        | Pans the view down (1 row)                          |
| `Alt+←`        | Pans the view left (2 columns)                      |
| `Alt+→`        | Pans the view right (2 columns)                     |
| `Ctrl+Shift+Q` | Quits whatever is holding the keyboard, no question |

In the diagram, where the third column says when a key applies:

<!-- keys: the diagram -->

| Key          | Does                                    | When                            |
| ------------ | --------------------------------------- | ------------------------------- |
| `Tab`        | Selects the next shape                  | the diagram holds one           |
| `Shift+Tab`  | Selects the previous shape              | the diagram holds one           |
| `b`          | Creates a box in the middle of the view | nothing is selected             |
| `l`          | Creates a vertical line                 | nothing is selected             |
| `c`          | Creates a connector                     | nothing is selected             |
| `↑↓←→`       | Moves the shape one cell                | it is a shape an arrow can move |
| `Shift+↑↓←→` | Resizes the shape                       | it is a box                     |
| `Shift+←→`   | Lengthens or shortens it                | it is a horizontal line         |
| `Shift+↑↓`   | Lengthens or shortens it                | it is a vertical line           |
| `r`          | Rotates it                              | it is a line                    |
| `Enter`      | Edits its text                          | it is a box                     |
| `1`          | Edits the end the connector leaves from | it is a connector               |
| `2`          | Edits the end it arrives at             | it is a connector               |
| `x`          | Swaps its two terminals                 | it is a connector               |
| `s`          | Picks its stroke                        | a shape is selected             |
| `z`          | Moves it through the order              | a shape is selected             |
| `Ctrl+D`     | Duplicates it                           | a shape is selected             |
| `Del`        | Deletes it (or `Backspace`)             | a shape is selected             |
| `Esc`        | Deselects                               | a shape is selected             |

The menu bar is the other keyboard: `F10` opens it, `Alt` plus the underlined character of a label
(`Alt+F`, `Alt+E`, `Alt+V`, `Alt+H`) opens that one, the arrows and `Home`/`End` move inside it,
`Enter` takes the entry, and `Esc` closes it. A click does the same thing at the same places, and a
click in the diagram selects the shape under the pointer, with `Ctrl+Click` adding to a
multi-selection.

A sub-mode is a second row of keys while it lasts: `1`–`5` pick a stroke, `1`–`8` pick a terminal
style (`9` enters a custom glyph), `Home`/`End` and `PgUp`/`PgDn` move a shape through the order,
the arrows move an endpoint, `+` and `-` adjust how far it stands off, `0` detaches it, `a` attaches
or re-hangs it, `d` picks the direction it leaves in, `t` picks its terminal, and `Esc` leaves the
sub-mode. The row under the diagram offers exactly those, and nothing a sub-mode does not take.

## Getting started

```sh
rustup toolchain install   # reads rust-toolchain.toml
cargo xtask setup          # installs the Node tooling the gate needs

cargo run -p monospace-cli                      # a demonstration: eight pictures, then the walk back
cargo run -p monospace-cli -- path/to.json      # one picture, for the description you give it
cargo run -p monospace-cli -- --symbols         # the sheet: one row per style, one cell per symbol
cargo run -p monospace                          # the interactive application: the frame, the menu, the diagram and the way out
cargo run -p monospace -- path/to.json          # the same screen, drawing the description you give it
cargo xtask check                               # the whole quality gate
cargo xtask check [step...]                     # only the named steps of the gate while iterating
```

A description is JSON: an ordinal and a list of shapes, documented by the crate that owns it,
`crates/monospace-description`. `monospace-cli` holds no domain logic of its own — it reads a
description and draws the `Diagram` it gets back.

**The window is the caller's**, and this binary names it with two flags: `--size <width>x<height>`
and, beside it, `--origin <x>,<y>`. A path given neither is drawn into `50x17` at `(0, 0)`, which is
the demonstration's own window — a convenience for a person running the binary by hand rather than a
rule any file depends on. **The sheet takes neither**, because it draws no description: `--symbols`
prints every style the catalog holds and the seven symbols each draws, which is
[`docs/symbols.md`](docs/symbols.md).

### Layout

| Path                                 | What it is                                                                               |
| ------------------------------------ | ---------------------------------------------------------------------------------------- |
| `crates/monospace-core`              | The library. All domain logic lives here, and nothing else.                              |
| `crates/monospace-diagram`           | The model: a diagram as an ordered set of shapes, drawable.                              |
| `crates/monospace-editing`           | A diagram being edited, and the steps behind and ahead of it.                            |
| `crates/monospace-glyph-sets`        | The glyph tables the core does not ship as built-in data.                                |
| `crates/monospace-description`       | The JSON file format, read into a `Diagram`.                                             |
| `crates/monospace-cli`               | The command-line application. Holds no logic of its own.                                 |
| `crates/monospace`                   | The interactive application: the frame, the menu, the diagram and the way out.           |
| `xtask/`                             | Repository automation. `cargo xtask check` is the gate.                                  |
| `site/`                              | The static landing page published to GitHub Pages. See [site/README.md](site/README.md). |
| `docs/ai-agents.md`                  | Driving `monospace-cli` from an agent: the format, the windows and the errors.           |
| `llms.txt`                           | A single index of the project for tools that read one.                                   |
| `skills/monospace-diagrams/SKILL.md` | A portable skill that teaches an agent to draw with `monospace-cli`.                     |
| `docs/model.md`                      | The domain's design, its provenance, and its open questions.                             |
| `docs/diagram-model.md`              | The diagram model's rules: shapes, order, positions.                                     |
| `docs/diagram-demo.md`               | What a diagram can draw, every picture generated from its description.                   |
| `docs/editing-model.md`              | The editing layer above it: commands, steps, giving back.                                |
| `docs/application-model.md`          | The layer above that one: the frame, the state, the actions.                             |
| `docs/connector-editing.md`          | The non-binding direction for editing connectors and their terminals.                    |
| `docs/contextual-ui.md`              | The non-binding direction for the contextual bar and its workflows.                      |
| `docs/glyph-sets.md`                 | The glyph tables and how they degrade.                                                   |
| `docs/symbols.md`                    | The seven symbols, the styles that draw them, and the sheet.                             |
| `docs/tui-conventions.md`            | A survey of terminal interface conventions. Decides nothing.                             |
| `docs/memory-cost.md`                | What a diagram and a session cost, measured. Decides nothing.                            |
| `docs/workflow.md`                   | Why the process works the way it does, written at length.                                |
| `specs/`                             | One spec per change that had a decision to agree first.                                  |

## Guiding principles

Process over product, demonstrable increments, and claims that are measured rather than assumed. The
rules are in [CONTRIBUTING.md](CONTRIBUTING.md) and [`AGENTS.md`](AGENTS.md) — which is where they
are enforced from, not merely listed. Where the reasoning behind a decision lives — the module's
rustdoc, the model documents, or the pull request body where it was taken — is
[the section on it](CONTRIBUTING.md#where-the-reasoning-lives).

## Supporting the project

Monospace is built in the open, one honest commit at a time, and it stays free under the MIT
License. If it saves you time — or you want to support the specs, the tests and the drawings that go
into it — you can sponsor or support the work through GitHub Sponsors or Ko-fi:

[![Sponsor on GitHub](https://img.shields.io/badge/Sponsor_on-GitHub_Sponsors-ea4aaa?style=for-the-badge&logo=githubsponsors&logoColor=white)](https://github.com/sponsors/andresmoschini)
[![ko-fi](https://ko-fi.com/img/githubbutton_sm.svg)](https://ko-fi.com/L8B22AHS6N)

Supporting the project is optional and buys no priority, no private access and no say in the
roadmap: issues and pull requests are the contribution path, and they stay open to everyone.

## How it's built

Monospace is developed through **human-reviewed agentic engineering** backed by a strict **harness**
(`cargo xtask check` in pre-commit and CI), **lightweight spec-driven development** for
hard-to-reverse decisions, and **Kent Beck's _Tidy First?_** commit discipline. See
[`docs/workflow.md`](docs/workflow.md) for the end-to-end change flow and
[`CONTRIBUTING.md`](CONTRIBUTING.md) for the quality gate and contributor rules.

## License

This project is licensed under the MIT License - see the [LICENSE](LICENSE) file for details.

The MIT License is a permissive open source license that allows you to use, copy, modify, and
distribute the code freely, with only the requirement to include the original copyright notice.

---

_This project is a learning journey as much as a piece of software. Expect the specs, the code, and
this README to evolve together._
