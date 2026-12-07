---
status: implemented
decided: "#417"
implemented: "#418"
date: 2026-12-07
---

# Adopt single-step menu bar focus and upgrade rat-widget

<!-- cspell:ignore ftable -->

## Why now

Renovate opened `#415` to bump `rat-salsa` (`4.0.3` -> `4.0.5`), `rat-theme4` (`4.5.3` -> `4.5.4`),
and `rat-widget` (`3.2.1` -> `3.4.0`). Two issues surfaced when testing that update:

1. Transitive crate `rat-ftable 2.3.3` calls `ScrollState::rows_changed` (added in
   `rat-scrolled 2.0.3`) while declaring `rat-scrolled = "^2.0"`, so Cargo left `rat-scrolled` at
   `2.0.2` in `Cargo.lock` and failed to compile.
2. Updating `rat-scrolled` to `2.0.3` fixes the build, but `rat-widget 3.4.0` pulls `rat-menu 3.3.0`
   (up from `3.1.1`), which intentionally redesigned `MenubarState`: focusing the menu bar now
   forces its drop-down open on every handled event, `PopupMenuState::handle` removed `Esc`, and
   re-triggering an already-selected top-level label toggles the drop-down closed.

That redesign directly contradicts `#189`'s two-step focus model (`F10` focuses a closed bar; a
first `Esc` closes the drop-down and a second `Esc` leaves the bar), breaking 55 tests in
`monospace`. Because newer `rat-widget` releases (`3.6.0+`) require `rat-menu ^3.3`, keeping the
two-step model would mean maintaining a permanent custom router around `MenubarState`'s internals.
Adopting the single-step model aligns Monospace with `rat-menu 3.3.0` and with standard TUI
conventions (Midnight Commander `F9`, Emacs `F10`) without adding framework workarounds.

## Scope

### In

- Adopt the single-step menu bar focus invariant: `Focus::Bar` and an open drop-down are one state;
  no intermediate "bar focused with no drop-down open" state exists (D1).
- Single-press `Esc` while the menu bar is open closes the drop-down and returns keyboard focus to
  the diagram region (D1).
- `F10` toggles the menu bar open (opening the selected top-level label, defaulting to `File`) and
  closed (returning focus to the diagram region) (D2).
- `Alt` plus a top-level label's navigation character (`Alt+F`, `Alt+E`, `Alt+H`) opens that label
  directly (or toggles it closed if already open), replacing bare-character translation (D3, D4).
- Re-activating the already-open top-level label (bare navigation character or double-click on the
  open label) closes the drop-down and returns focus to the region (D4).
- Narrow `Target::Bar` on row 0 to actual menu label areas plus an active drop-down; clicking
  `Target::Nothing` (empty row-0 space or the status bar) while a drop-down is open closes it and
  returns focus to the region (D5).
- Upgrade `rat-salsa` (`=4.0.5`), `rat-theme4` (`=4.5.4`), `rat-widget` (`=3.4.0`), and lock
  `rat-scrolled 2.0.3` in the building stage (superseding `#415`), keeping `#231`'s disabled-entry
  guards intact (D6).
- Amend `docs/application-model.md` and `docs/tui-conventions.md` §3.7 in the building stage to
  reflect the single-step model and `rat-menu 3.3.0`.

### Out

- Adding `rat-focus` as a direct dependency of `crates/monospace` (`Chrome` keeps its two-leaf
  `Focus` model).
- Upgrading to releases younger than the repository's 7-day `minimumReleaseAge` (`rat-widget 3.6.0`,
  `rat-salsa 4.0.6`, `rat-theme4 4.5.5`); Renovate will handle those once they age out.
- Changing overlay rules (`About`, `Open`, `Save`, `Export as Text`, text input), sub-mode
  preservation across menu focus, or unclaimed shortcut routing (`#189` D6).
- Changing `Edit > Undo` / `Edit > Redo` disabled rendering or guards (`#231`).
- Changing `renovate.json`.

## The decision

**D1 — Bar focus and an open drop-down are one state, and a single `Esc` exits both.**

**Answer:** `Focus::Bar` always implies `popup_active() == true`, and `Focus::Region` always implies
`popup_active() == false`. There is no state where the bar holds the keyboard with no drop-down
open. Pressing `Esc` while the bar is open closes the drop-down and returns the keyboard to the
diagram region in one press. `Chrome` couples focus and drop-down visibility (`open_bar` and `close`
rather than decoupled `move_to_bar` and `close_popup`), and `menu::handle` handles `Esc` directly
because `rat-menu 3.3.0` removed `Esc` from `PopupMenuState::handle`. **Why not** preserving
`#189`'s two-step model by bypassing `MenubarState::handle` and driving `bar` and `popup`
separately: `rat-menu 3.3.0` deliberately unified focus and drop-down visibility
(`MenubarState::handle` forces `set_popup_active(true)` whenever focused), so preserving the
two-step model would require a permanent custom event dispatcher fighting upstream, while
single-step entry and single-`Esc` dismissal already match standard TUI conventions (Midnight
Commander, Emacs). **Why not** adding `rat-focus` (`Focus` / `flip_focus`): Monospace has only two
non-overlay leaves (`Bar` and `Region`) and deliberately avoids adding a seventh external crate to
`crates/monospace/Cargo.toml` (`#189`); coupling `Focus::Bar` and `popup_active` inside `Chrome`
holds the same invariant with zero new dependencies. **Answered by** the maintainer, in `#416`.

**D2 — `F10` toggles the menu bar open and closed.**

**Answer:** When the diagram region holds the keyboard, `F10` focuses the bar and immediately opens
the drop-down for `bar.selected` (defaulting to `File` if none is selected). When the bar is already
open, `F10` closes the drop-down and returns keyboard focus to the diagram region. Both transitions
return `Reply::Repaint`. **Why not** always resetting to `File` on `F10`: keeping `bar.selected`
matches `MenubarState`'s own selection state and `flip_focus` while still opening `File` on first
entry (frame 1 initializes `bar.selected` to `File`). **Why not** making `F10` open-only and
ignoring it while open: toggling on `F10` matches `rat-menu::flip_focus` and standard TUI/CUA
conventions so the key that entered the bar can also leave it. **Answered by** the maintainer, in
`#416`.

**D3 — `Alt` plus a label's navigation character addresses that label directly instead of
translating to a bare character.**

**Answer:** `menu::handle` resolves `Alt` plus a letter directly against `TOP_LABELS` to a label
index. If the bar is closed or another label is open, `Alt+<label>` focuses the bar, selects that
label, clears the drop-down item selection (so the next frame picks its first enabled entry), and
opens its drop-down, returning `Reply::Repaint`. If that exact label is already open, `Alt+<label>`
closes the drop-down and returns focus to the region (D4). An `Alt` press that names no top-level
label changes nothing and leaves focus untouched. **Why not** keeping `#189`'s translation to a bare
`Char` event forwarded to `MenubarState::handle`: in `rat-menu 3.3.0`, forwarding bare `'f'` when
`File` is already `bar.selected == Some(0)` returns `MenuOutcome::Activated(0)` and closes the
drop-down instead of opening it; moreover, forwarding bare `'e'` while `File` is open is intercepted
by `File > _Export as Text` inside `PopupMenuState` before `MenuLineState` sees it. Direct index
resolution eliminates both failures. **Answered by** the maintainer, in `#416`.

**D4 — Re-activating the already-open top-level label closes the menu and returns focus to the
region.**

**Answer:** Any action that re-activates the currently open top-level menu — `Alt+<same label>`, a
bare top-level navigation character that no open entry claims (e.g. `'f'` while `File` is open), or
double-clicking the open label (`MenuOutcome::Activated(_)` from `MenubarState::handle`) — closes
the drop-down and returns keyboard focus to the diagram region (`chrome.close()`, returning
`Reply::Repaint`). Single-clicking an already-open label still yields `MenuOutcome::Selected(_)` and
keeps it open. **Why not** keeping the drop-down open on `MenuOutcome::Activated(_)`:
`rat-menu 3.3.0` sets `popup.set_active(false)` natively on `MenuOutcome::Activated(_)` for an
already-open label; leaving `Focus::Bar` active would break D1 (and the next handled event would
silently reopen the drop-down), whereas re-opening it would fight the widget's native toggle
behavior. **Answered by** the maintainer, in `#416`.

**D5 — `Target::Bar` covers only menu labels and an open drop-down; clicking `Target::Nothing` while
open dismisses the menu.**

**Answer:** `AppState::target_at` classifies a row-0 cell as `Target::Bar` only when it lies inside
one of `menu.bar.item_areas` (or inside `menu.popup.area` while the drop-down is open). Empty space
on row 0 to the right of `Help` and the status bar are both `Target::Nothing`. When the bar is
closed, a left press on `Target::Nothing` changes nothing and owes no frame. When a drop-down is
open, a left press on `Target::Nothing` closes the drop-down and returns keyboard focus to the
diagram region (leaving the diagram's selection intact and repainting). **Why not** keeping
`Target::Bar` as the entire `menu.area` row: under D1, clicking blank space right of `Help` would
focus the bar and unexpectedly pop open the last selected menu. **Why not** leaving the drop-down
open when clicking `Target::Nothing`: clicking outside the menu labels and drop-down box is
universally read as dismissing the menu, and leaving it open when clicking blank space beside `Help`
would feel stuck. **Answered by** the maintainer, in `#416`.

**D6 — Upgrade `rat-salsa`, `rat-theme4`, and `rat-widget` (with `rat-scrolled 2.0.3`) in the
building stage and retain `#231`'s disabled-entry guards.**

**Answer:** The building stage pins `rat-salsa = "=4.0.5"`, `rat-theme4 = "=4.5.4"`, and
`rat-widget = "=3.4.0"` in `crates/monospace/Cargo.toml` and updates `rat-scrolled` from `2.0.2` to
`2.0.3` in `Cargo.lock` so `rat-ftable 2.3.3` compiles. All `#231` workarounds
(`normalize_disabled_rows`, `normalize_selection`, `guard_disabled_popup_event`) stay in place, as
`rat-menu 3.3.0` still ignores `disabled` on those paths. Merging the building PR supersedes `#415`.
**Why not** jumping directly to `rat-widget 3.6.0` / `rat-salsa 4.0.6` / `rat-theme4 4.5.5`: those
releases are under the 7-day `minimumReleaseAge` as of `2026-12-07`; Renovate will pick them up
automatically once they age out, now cleanly. **Why not** dropping `#231`'s guards: inspection of
`rat-menu 3.3.0/src/popup_menu.rs` confirms that rendering, initial selection, `Enter`, left click,
`Up`/`Down`, `Home`/`End`, and bare navigation characters still bypass `disabled`. **Answered by**
the maintainer, in `#416`.

## Model slice

- `docs/application-model.md` §3: amend the chrome state description and focus paragraph so bar
  focus and an open drop-down are stated as one state, with a single `Esc` returning the keyboard to
  the region and no intermediate closed-bar focus state.
- `docs/application-model.md` §4: amend the bar-keys paragraph and widget-ownership paragraph so
  `F10` toggles the bar open/closed, `Esc` closes the open drop-down and leaves the bar in one press
  (owned by the bar handler rather than the widget), and `Alt+<label>` addresses top-level labels
  directly.
- `docs/application-model.md` §5: amend the `Alt` and `F10` paragraphs to drop bare-character
  translation for `Alt` and reflect single-step `F10` toggling.
- `docs/application-model.md` §7: amend the menu-bar testable properties (single `Esc`, `F10`
  toggle, direct `Alt+<label>`, dismissing click on `Target::Nothing`).
- `docs/tui-conventions.md` §3.7: update the `rat-menu` description so it reflects `rat-menu 3.3.0`
  (focusing opens the drop-down; `Esc` is owned by the application rather than the widget).

## Public surface

No library crate gains or loses a public item, and the binary's CLI arguments do not change.

- `crates/monospace/Cargo.toml`: `rat-salsa = "=4.0.5"`, `rat-theme4 = "=4.5.4"`,
  `rat-widget = "=3.4.0"` (and `Cargo.lock` locks `rat-scrolled 2.0.3`).
- `crates/monospace/src/chrome.rs`: `Chrome` enforces `is_bar() == popup_active()`. Replace
  decoupled `move_to_bar()` / `move_to_region()` / `close_popup()` with coupled transitions:
  `open_bar(&mut self) -> bool` (moves leaf to `Focus::Bar`, selects `Some(0)` if `bar.selected` is
  `None`, sets `popup_active(true)`), `close(&mut self) -> bool` (sets `popup_active(false)` and
  moves leaf to `Focus::Region`), and `move_to(&mut self, target: Target) -> bool` (opens bar on
  `Target::Bar`, closes on `Target::Border | Target::Interior(_)`, and closes on `Target::Nothing`
  when the bar is currently open).
- `crates/monospace/src/state.rs`: `AppState::target_at` returns `Target::Bar` only when the cell is
  inside `menu.bar.item_areas` or inside an open `menu.popup.area`; blank row-0 space right of
  `Help` returns `Target::Nothing`.
- `crates/monospace/src/menu.rs`:
  - `F10` toggles between `chrome.open_bar()` and `chrome.close()`.
  - `Esc` while `chrome.is_bar()` calls `chrome.close()` and returns `Reply::Repaint`.
  - `Alt` plus a top-level label navigation character resolves the index against `TOP_LABELS`: if
    that label is already open, calls `chrome.close()`; otherwise selects the label, clears
    `popup.selected` when switching labels, and opens the bar (`Reply::Repaint`).
  - `MenuOutcome::MenuActivated(label, entry)` calls `chrome.close()` before returning
    `meaning(label, entry)`.
  - `MenuOutcome::Activated(_)` from `MenubarState::handle` calls `chrome.close()` and returns
    `Reply::Repaint`.
  - `#231`'s `guard_disabled_popup_event`, `normalize_disabled_rows`, and `normalize_selection`
    remain unchanged in purpose.

## Behavior

1. **Single-step focus invariant:** At the end of every event,
   `chrome.is_bar() == chrome.popup_active()`. The application starts on `Focus::Region` with no
   drop-down open.
2. **`F10` toggle:** From `Focus::Region`, `F10` focuses the bar and opens the drop-down for the
   selected top-level label (`File` initially). From `Focus::Bar`, `F10` closes the drop-down and
   returns focus to `Focus::Region`.
3. **Single `Esc` exit:** From `Focus::Bar`, a single `Esc` press closes the drop-down and returns
   focus to `Focus::Region`. From `Focus::Region`, `Esc` is ignored by the bar.
4. **Direct `Alt+<label>`:** From `Focus::Region`, `Alt+F`, `Alt+E`, or `Alt+H` focuses the bar and
   opens that label's drop-down in one press. From `Focus::Bar` with another label open (including
   `Alt+E` while `File` is open), it switches to the named label without triggering
   `File > Export as Text`. From `Focus::Bar` with the same label open, it closes the drop-down and
   returns focus to `Focus::Region`. `Alt` with any other character changes nothing.
5. **In-menu navigation and re-activation:** While open, `Left` / `Right` switch drop-downs across
   `File`, `Edit`, `Help`; `Up` / `Down` / `Home` / `End` move within the open drop-down (respecting
   `#231` disabled guards); `Enter` or an enabled entry's bare navigation character activates the
   entry, closes the drop-down, and leaves focus on `Focus::Region`. A bare top-level navigation
   character not claimed by the open drop-down switches to another label, or closes the menu and
   returns focus to `Focus::Region` when it names the already-open label. Double-clicking the open
   label likewise closes the menu and returns focus to `Focus::Region`.
6. **Pointer targets:** Left-clicking a label on row 0 focuses the bar and opens its drop-down
   (single-clicking an already-open label keeps it open). Left-clicking inside the diagram region
   while a drop-down is open closes the drop-down, returns focus to `Focus::Region`, and processes
   the click on the diagram in the same press. Left-clicking empty space on row 0 right of `Help` or
   on the status bar does nothing while closed, and closes the drop-down returning focus to
   `Focus::Region` (without changing diagram selection) while open.
7. **Unchanged rules:** Overlays (`About`, `Open`, `Save`, `Export as Text`, text input) still take
   precedence over the bar (`#189` D6); unclaimed shortcuts (`Ctrl+Z`, `Ctrl+Shift+Z`, `Ctrl+N/O/S`,
   `Ctrl+Q`, `Ctrl+C`) still reach the application while a drop-down is open and close it when a
   meaning is carried out; `Delete` does not reach the diagram while a drop-down is open; active
   diagram sub-modes are preserved across opening and closing the menu bar.

## Examples

The state transitions below have not been observed against `rat-widget 3.4.0` in code yet; they
specify the intended transitions for the building stage.

| Starting state      | Input                                       | Ending leaf | Drop-down | Outcome       |
| ------------------- | ------------------------------------------- | ----------- | --------- | ------------- |
| `Region`            | `F10`                                       | `Bar`       | `File`    | `Repaint`     |
| `Bar` (`File` open) | `F10`                                       | `Region`    | closed    | `Repaint`     |
| `Bar` (`File` open) | `Esc`                                       | `Region`    | closed    | `Repaint`     |
| `Region`            | `Alt+F`                                     | `Bar`       | `File`    | `Repaint`     |
| `Bar` (`File` open) | `Alt+E`                                     | `Bar`       | `Edit`    | `Repaint`     |
| `Bar` (`File` open) | `Alt+F`                                     | `Region`    | closed    | `Repaint`     |
| `Bar` (`File` open) | `'f'` (bare)                                | `Region`    | closed    | `Repaint`     |
| `Region`            | Left click on empty row 0 (right of `Help`) | `Region`    | closed    | `Continue`    |
| `Bar` (`File` open) | Left click on empty row 0 or status bar     | `Region`    | closed    | `Repaint`     |
| `Bar` (`File` open) | Left click inside diagram interior          | `Region`    | closed    | Selects shape |

## What proves it

- `menu::tests::f10_toggles_the_bar_open_and_closed` and
  `callbacks::tests::f10_toggles_the_menu_bar_open_and_closed` prove `F10` toggles the bar and its
  drop-down open and closed (D2).
- `menu::tests::a_single_escape_closes_the_drop_down_and_gives_the_keyboard_back`,
  `menu::tests::alt_navigation_opens_the_drop_down_and_single_escape_closes_it`, and
  `callbacks::tests::a_single_escape_closes_the_drop_down_and_gives_the_keyboard_back` prove a
  single `Esc` closes the drop-down and returns focus to `Focus::Region` (D1).
- `menu::tests::alt_e_while_file_is_open_switches_to_edit_without_triggering_export` and
  `menu::tests::alt_on_the_open_label_closes_and_returns_to_region` prove direct `Alt+<label>`
  resolution without bare-character collisions (D3, D4).
- `menu::tests::bare_navigation_character_of_the_open_label_closes_and_returns_to_region` and
  `menu::tests::double_click_on_the_open_label_closes_and_returns_to_region` prove re-activating an
  open top-level label closes the menu and returns focus to `Focus::Region` (D4).
- `callbacks::tests::a_click_on_the_status_bar_moves_nothing`,
  `callbacks::tests::a_click_on_nothing_dismisses_an_open_drop_down`,
  `callbacks::tests::a_press_inside_the_region_moves_the_keyboard_and_selects`, and
  `callbacks::tests::a_press_on_the_border_moves_the_keyboard_and_selects_nothing` prove narrowed
  `Target::Bar` and dismissal on `Target::Nothing` (D5).
- Existing tests for unclaimed shortcuts (`Ctrl+Z`, `Ctrl+Q`, `Ctrl+Shift+Q`), `Delete` protection
  while open, sub-mode preservation across `F10` + `Esc`, and `#231` disabled `Edit > Undo` / `Redo`
  guards all pass alongside full `cargo xtask check` with `rat-salsa =4.0.5`, `rat-theme4 =4.5.4`,
  `rat-widget =3.4.0`, and `rat-scrolled 2.0.3` (D6).

## Open questions

None.
