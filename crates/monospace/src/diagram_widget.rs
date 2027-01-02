//! The region the diagram goes into, and the diagram inside it.
//!
//! **The box and what it holds are two things.** The box says where the diagram's place is and
//! comes from #174; the cells inside it are the diagram's, drawn into a window the size of the
//! interior and copied here one at a time.
//!
//! **The drawing is the state's, and the picture is this module's.** The buffer is rebuilt on
//! every frame at the scroll origin and kept in `DiagramState`, because a click is answered from
//! the picture the person saw rather than from a drawing made when the click arrives. See
//! _Drawing_ and _Ownership_ in `docs/diagram-model.md` §7 and §8.
//!
//! **A click is two questions and this module answers both.** Which shape decided the cell under
//! the pointer is the drawing's record, and what the screen shows about that answer is reverse
//! video painted on the cells the copy writes. The record keeps no style and the state keeps an
//! identity, so nothing below this module learns what a selection looks like.

use rat_theme4::StyleName;
use rat_theme4::theme::SalsaTheme;
use rat_widget::event::{HandleEvent, MouseOnly};
use rat_widget::scrolled::{Scroll, ScrollbarPolicy};
use ratatui_widgets::block::Block;

use monospace_core::{GlyphCatalog, Offset};
use ratatui_core::{
    buffer::Buffer,
    layout::Rect,
    style::Style,
    widgets::{StatefulWidget, Widget},
};
use ratatui_crossterm::crossterm::event::{Event, KeyModifiers};

use crate::chrome::{Focus, Target};
use crate::diagram_state::{DiagramState, SubMode};
use crate::vocabulary::Reply;

/// Paints the region, and the diagram the state draws inside it.
pub(crate) fn draw(
    area: Rect,
    buf: &mut Buffer,
    state: &mut DiagramState,
    catalog: &GlyphCatalog,
    theme: &SalsaTheme,
) {
    draw_region(area, buf, theme);
    let interior = inner_region(area);
    state.redraw(area, interior);
    draw_diagram(interior, buf, state, catalog);
    draw_bars(area, buf, state);
}

/// What an event means to the region.
///
/// **The bars are asked first, and the region after them** (D3): a wheel turn over the region and a
/// press or a drag on either bar are the bars' own answers, and only what they leave alone is a
/// question about the drawing.
///
/// **The region answers a click and the keys the contextual table offers.** A click is the
/// region's whatever leaf holds the keyboard (D1), and a key is the region's only while it does.
/// [`crate::context_table::dispatch_key`] is what the region does with the keyboard it is given,
/// and a key the table does not offer is `Reply::Ignored` so that the next handler is asked.
///
/// **Everything else is answered with nothing** so that the event goes on to the next handler
/// (rule 3).
pub(crate) fn handle(raw: &Event, state: &mut DiagramState, focus: Focus, target: Target) -> Reply {
    match scroll(raw, state) {
        Reply::Ignored => {}
        reply => return reply,
    }

    match raw {
        Event::Mouse(mouse) => click(target, mouse.modifiers, state),
        Event::Key(key) if focus == Focus::Region => crate::context_table::dispatch_key(state, key),
        _ => Reply::Ignored,
    }
}

/// What the bars make of the event, and the frame that owes when the view moved.
///
/// **The helper is asked once for both bars** (D3): the wheel over the region, a press on a track
/// and a drag that follows the pointer are one call, and the answer already names the axis it spoke
/// for. **A press is the bar's only where the bar is drawn**: a track the content collapsed answers
/// nothing, so the interior's press reaches [`click`] as it always did.
///
/// **Only a view that moved owes a frame** (rules 3 and 4): a turn the content refuses and a press
/// where the view already stands leave the screen as it was, but the bar took the event, so the
/// answer is `Consumed` rather than `Ignored` and the region's click does not see it twice.
fn scroll(raw: &Event, state: &mut DiagramState) -> Reply {
    let area = state.region();
    let answer = state.scroll_area(area).handle(raw, MouseOnly);

    state.scrolled(answer)
}

/// What a click means to the region.
///
/// **The acceptor of `Trigger::Click` in the `SELECT` contextual block.** A left press inside the
/// interior selects the shape the drawing records at the cell the router found, and a press on a
/// cell nobody owns drops the selection (rules 1 and 2). In [`SubMode::AttachSelect`], a click on
/// a cell the record assigns to a candidate box or line moves the focus to that candidate (D2); a
/// click on a connector, an empty cell, or outside the window does not move the focus, and
/// clicking the candidate that already holds the focus changes nothing. The cell is
/// [`Target::Interior`]'s, counted from the interior's corner, so the region never reads the
/// pointer a second time.
///
/// **`Ctrl` turns the press into a toggle** (D2 of #378): with `CONTROL` held, a figure under the
/// pointer joins the set or leaves it, and a cell nobody owns changes nothing. **No other
/// modifier changes what a press does**: without `CONTROL` it is a plain click that replaces the
/// selection, whether `Shift`, `Alt` or both accompany it. `Shift` was left out of the toggle
/// because several terminals reserve `Shift` plus the mouse for local text selection.
///
/// **Everything else is not the region's**, and it is answered with nothing so that the event goes
/// on to the next handler (rule 3): a press on the bar, the region's border or the status bar, and
/// a press on a rectangle no frame drew into. A press of another button is no target at all, and a
/// release is not a press, so neither is the region's either.
///
/// **The answer is `Repaint` only when the selection or focus moved.** Selecting what is already
/// selected, a toggle that changed nothing, focusing the candidate that already holds the focus,
/// or dropping a selection that is not there, changed nothing and owes no frame — but the press
/// was still the region's, so it is `Consumed` rather than `Ignored`.
fn click(target: Target, modifiers: KeyModifiers, state: &mut DiagramState) -> Reply {
    let Target::Interior(offset) = target else {
        return Reply::Ignored;
    };

    let owner = state.owner(offset);

    if matches!(state.sub_mode(), Some(SubMode::AttachSelect { .. })) {
        if let Some(owner) = owner
            && state.focus_attach_target(owner)
        {
            return Reply::Repaint;
        }
        return Reply::Consumed;
    }

    let changed = if modifiers.contains(KeyModifiers::CONTROL) {
        owner.is_some_and(|owner| state.toggle_selected(owner))
    } else {
        state.select(owner)
    };

    if changed {
        Reply::Repaint
    } else {
        Reply::Consumed
    }
}

/// Copies the drawing into the frame, one cell at a time.
///
/// **Only the cells the drawing holds are written.** The frame clears the whole screen before it
/// draws, so a cell the diagram does not speak for keeps the space the clear painted.
///
/// **The inversion is decided while the cell is copied** (D1): the cell's recorded owner is
/// compared with the set of members (and in [`SubMode::AttachSelect`], also with the candidate
/// target), and the copy paints reverse video where it is a member. A style on the core's cell
/// would be a front end's decision in the domain, and a picture built for the inversion would be
/// one nobody clicked. **Every member is inverted and none is singled out** (D4 of #378).
///
/// **A selected shape is not a second drawing.** The cells that are inverted are the ones the copy
/// writes and the record says belong to the selection, so a shape clipped by the window inverts the
/// part the window holds, and a shape behind another everywhere it draws inverts nothing (rule 5).
///
/// **`monospace_core::render` is deliberately not used.** It hands back the picture as a `String`,
/// and the buffer behind it is what answers a click; one drawing with one window is what keeps
/// those two the same thing.
fn draw_diagram(area: Rect, buf: &mut Buffer, state: &DiagramState, catalog: &GlyphCatalog) {
    if area.is_empty() {
        return;
    }

    for y in 0..area.height {
        for x in 0..area.width {
            let at = Offset { x, y };
            let Some(glyph) = state.glyph(at, catalog) else {
                continue;
            };

            let cell = &mut buf[(area.x + x, area.y + y)];
            cell.set_symbol(glyph);

            if state.is_cell_selected(at) {
                cell.set_style(Style::new().reversed());
            }
        }
    }
}

/// Paints the region the diagram goes into.
///
/// A box needs two rows, one for its top and one for its bottom, and a region that is shorter
/// than that is not drawn at all: the frame clears it, and what a previous frame left in it is
/// gone.
fn draw_region(area: Rect, buf: &mut Buffer, theme: &SalsaTheme) {
    if area.height < 2 {
        return;
    }

    let border: Style = theme.style(Style::CONTAINER_BORDER_FG);
    Block::bordered().style(border).render(area, buf);
}

/// Lays the two bars on the region's border.
///
/// **On the border and not inside it** (D4): the vertical bar is drawn on the block's right column
/// and the horizontal one on its bottom row, over the glyphs the block put there and between its
/// four corners — which are the margin, so the run is the border's own from one corner to the next.
/// The window keeps every cell it had, so a bar that appears moves no bound. **Collapsed and not
/// minimized**: an axis whose content fits shows no bar at all, which is what leaves the empty
/// screen at rest a plain border.
///
/// **Each bar is drawn into its own run rather than through `ScrollArea`**: the helper lays its bars
/// inside an area it shrinks by one for every bar it shows, which is what a block of its own needs
/// and not what a border of ours does — through it, the track stopped a cell short of the far corner
/// and left a border glyph between its arrow and the corner. Drawing into the run keeps the two ends
/// of the track symmetric.
///
/// **The bar is the helper's own**, style and glyphs included: a `║` track with `▲` and `▼` at the
/// ends and a solid thumb, and `═`, `◄`, `►` across.
fn draw_bars(area: Rect, buf: &mut Buffer, state: &mut DiagramState) {
    if area.height < 2 || area.width < 2 {
        return;
    }

    let across = Scroll::horizontal().policy(ScrollbarPolicy::Collapse);
    let down = Scroll::vertical().policy(ScrollbarPolicy::Collapse);
    let (hscroll, vscroll) = state.scroll_states();

    across.render(
        Rect::new(area.x + 1, area.bottom() - 1, area.width - 2, 1),
        buf,
        hscroll,
    );
    down.render(
        Rect::new(area.right() - 1, area.y + 1, 1, area.height - 2),
        buf,
        vscroll,
    );
}

fn inner_region(area: Rect) -> Rect {
    let Rect {
        x,
        y,
        width,
        height,
    } = area;
    Rect {
        x: x + 1,
        y: y + 1,
        width: width.saturating_sub(2),
        height: height.saturating_sub(2),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::diagram_state::{End, SubMode};
    use crate::vocabulary::Action;
    use monospace_core::{Direction, ShapeId, Terminal};
    use monospace_diagram::Delta;
    use monospace_editing::Command;
    use ratatui_core::layout::Position;
    use ratatui_crossterm::crossterm::event::{
        KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
    };
    use std::num::NonZeroU16;

    /// The region these tests draw into. **Its interior is `18×6` at `(1, 1)` of the screen**, which
    /// is what says where a click's column and row land.
    const REGION: Rect = Rect::new(0, 0, 20, 8);

    /// A description whose only shape is a light 4×3 box at `(2, 1)` of the window.
    const A_BOX: &str = r#"{
        "next_id": 2,
        "shapes": [ { "kind": "box", "id": 1, "at": { "x": 2, "y": 1 },
                      "size": { "width": 4, "height": 3 }, "stroke": "light" } ]
    }"#;

    /// A description with two light `4×3` boxes at `(0, 0)` and `(8, 0)` of the window, far enough
    /// apart that a press can land on either or on the cells between them.
    const TWO_BOXES: &str = r#"{
        "next_id": 3,
        "shapes": [
            { "kind": "box", "id": 1, "at": { "x": 0, "y": 0 }, "size": { "width": 4, "height": 3 }, "stroke": "light" },
            { "kind": "box", "id": 2, "at": { "x": 8, "y": 0 }, "size": { "width": 4, "height": 3 }, "stroke": "light" }
        ]
    }"#;

    /// A description whose only shape is a light horizontal line of length 6 at `(2, 1)`.
    const A_LINE: &str = r#"{
        "next_id": 2,
        "shapes": [ { "kind": "line", "id": 1, "at": { "x": 2, "y": 1 },
                      "len": 6, "orientation": "horizontal", "stroke": "light" } ]
    }"#;

    /// A description whose only shape is a light vertical line of length 3 at `(2, 1)`.
    const A_VERTICAL_LINE: &str = r#"{
        "next_id": 2,
        "shapes": [ { "kind": "line", "id": 1, "at": { "x": 2, "y": 1 },
                      "len": 3, "orientation": "vertical", "stroke": "light" } ]
    }"#;

    /// A description whose only shape is a light connector between `(2, 1)` and `(10, 1)`.
    const A_CONNECTOR: &str = r#"{
        "next_id": 2,
        "shapes": [ { "kind": "connector", "id": 1,
                      "from": { "at": { "kind": "point", "x": 2, "y": 1 },
                                "leaving": "right", "terminal": { "kind": "arm" } },
                      "to": { "at": { "kind": "point", "x": 10, "y": 1 },
                              "leaving": "left", "terminal": { "kind": "arm" } },
                      "stroke": "light" } ]
    }"#;

    /// A description with two boxes and a connector attached between them.
    const AN_ATTACHED_CONNECTOR: &str = r#"{
        "next_id": 4,
        "shapes": [
            { "kind": "box", "id": 1, "at": { "x": 0, "y": 0 }, "size": { "width": 8, "height": 4 }, "stroke": "light" },
            { "kind": "box", "id": 2, "at": { "x": 20, "y": 0 }, "size": { "width": 8, "height": 4 }, "stroke": "light" },
            { "kind": "connector", "id": 3,
              "from": { "at": { "kind": "reference", "shape": 1, "anchor": "top", "offset": { "dx": 0, "dy": 0 }, "out": 0 },
                        "terminal": { "kind": "arm" } },
              "to":   { "at": { "kind": "reference", "shape": 2, "anchor": "left", "offset": { "dx": 0, "dy": 1 }, "out": 2 },
                        "terminal": { "kind": "symbol", "style": "solid" } },
              "stroke": "light" }
        ]
    }"#;

    /// A description whose only shape is a light 30×9 box at `(0, 0)`: larger than the region's
    /// `18×6` interior on both axes, so both bars appear and the view has room to travel.
    const A_BOX_TOO_BIG: &str = r#"{
        "next_id": 2,
        "shapes": [ { "kind": "box", "id": 1, "at": { "x": 0, "y": 0 },
                      "size": { "width": 30, "height": 9 }, "stroke": "light" } ]
    }"#;

    /// The state of a region that has not drawn a frame yet, over the diagram `json` describes.
    fn a_state_over(json: &str) -> DiagramState {
        let diagram =
            monospace_description::parse(json).expect("the test's description is readable");

        DiagramState::new(monospace_editing::Session::new(diagram))
    }

    /// Paints the region into a frame of its own.
    fn paint(state: &mut DiagramState) -> Buffer {
        let mut buffer = Buffer::empty(REGION);
        draw(
            REGION,
            &mut buffer,
            state,
            &monospace_glyph_sets::all(),
            &Config::default().theme,
        );
        buffer
    }

    /// The event the terminal reports for a press of `button` at the screen position
    /// `(column, row)`.
    fn press(button: MouseButton, column: u16, row: u16) -> Event {
        Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(button),
            column,
            row,
            modifiers: KeyModifiers::NONE,
        })
    }

    /// The event the terminal reports for a left press on the screen position `(column, row)`.
    fn click(column: u16, row: u16) -> Event {
        press(MouseButton::Left, column, row)
    }

    /// The event the terminal reports for a left press with `modifiers` held at the screen position
    /// `(column, row)`.
    fn press_with(modifiers: KeyModifiers, column: u16, row: u16) -> Event {
        Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column,
            row,
            modifiers,
        })
    }

    /// `Ctrl` plus a left press on the screen position `(column, row)`: the gesture that toggles a
    /// figure in and out of the set.
    fn control_click(column: u16, row: u16) -> Event {
        press_with(KeyModifiers::CONTROL, column, row)
    }

    /// `Shift` plus a left press on the screen position `(column, row)`: a plain click, because
    /// several terminals never deliver it.
    fn shift_click(column: u16, row: u16) -> Event {
        press_with(KeyModifiers::SHIFT, column, row)
    }

    /// The screen position of the window's `(x, y)`: the interior's corner is the region's plus one
    /// in each direction.
    fn screen(x: u16, y: u16) -> Position {
        Position { x: x + 1, y: y + 1 }
    }

    /// Hands the event to the region the way `callbacks` does: the target of a left press is read
    /// from the frame, and every other event carries none.
    fn handle(event: &Event, state: &mut DiagramState, focus: Focus) -> Reply {
        let target = match event {
            Event::Mouse(mouse) if mouse.kind == MouseEventKind::Down(MouseButton::Left) => {
                state.target_at(Position::new(mouse.column, mouse.row))
            }
            _ => Target::Nothing,
        };

        super::handle(event, state, focus, target)
    }

    /// **The bar sits on the region's border and takes no cell from the window** (rule 4). The
    /// window is the interior it always was, `18×6` at `(1, 1)`, and the bar is drawn over the
    /// block's own column and row: the last column of the window is still the window's, and the one
    /// after it is the bar's.
    ///
    /// **The run is the border's own from corner to corner** — rows `1` to `6` of the right column
    /// and columns `1` to `18` of the bottom row — so the arrows sit against the corners and no
    /// glyph of the block's is left between an arrow and one.
    #[test]
    fn the_bar_is_on_the_border_and_takes_no_cell_from_the_window() {
        let mut state = a_state_over(A_BOX_TOO_BIG);
        let buffer = paint(&mut state);

        assert_eq!(
            buffer[(19, 1)].symbol(),
            "▲",
            "the vertical bar does not begin on the right border"
        );
        assert_eq!(
            buffer[(19, 6)].symbol(),
            "▼",
            "the vertical bar does not end on the right border"
        );
        assert_eq!(
            buffer[(1, 7)].symbol(),
            "◄",
            "the horizontal bar does not begin on the bottom border"
        );
        assert_eq!(
            buffer[(18, 7)].symbol(),
            "►",
            "the horizontal bar does not end on the bottom border"
        );

        // The window's own last column and row are the window's: a press there is a press on the
        // drawing, and the bar's column and row are outside it.
        assert!(
            state.offset_of(screen(17, 5)).is_some(),
            "the bar took the window's last column"
        );
        assert_eq!(
            state.offset_of(screen(18, 5)),
            None,
            "the bar's column answered as the window"
        );
    }

    /// **A bar shows only where the content does not fit** (rule 4): a box inside the first screen
    /// leaves the region's border exactly as the block drew it, on both axes.
    #[test]
    fn the_bar_is_hidden_when_the_content_fits() {
        let mut state = a_state_over(A_BOX);
        let buffer = paint(&mut state);

        assert_eq!(
            buffer[(19, 1)].symbol(),
            "│",
            "the empty right border carries a bar"
        );
        assert_eq!(
            buffer[(1, 7)].symbol(),
            "─",
            "the empty bottom border carries a bar"
        );
    }

    /// **The four corners stay the block's** (rule 4): the bars are laid between them with a cell of
    /// margin at each end, so a scrolled drawing's border reads as a border drawn twice rather than
    /// as a bar that took the corners.
    #[test]
    fn the_corners_are_the_blocks() {
        let mut state = a_state_over(A_BOX_TOO_BIG);
        let buffer = paint(&mut state);

        for (at, glyph) in [((0, 0), "┌"), ((19, 0), "┐"), ((0, 7), "└"), ((19, 7), "┘")] {
            assert_eq!(
                buffer[at].symbol(),
                glyph,
                "the corner at {at:?} is not the block's"
            );
        }
    }

    /// **The window is one cell in from the region's corner, and a click is a position of the
    /// screen.** The box is at `(2, 1)` of the window, so the screen's `(3, 2)` asks about it, and
    /// the sum the terminal reports is the one that goes in — nothing is added to it on the way.
    #[test]
    fn the_click_offset_is_counted_from_the_interiors_corner() {
        let mut state = a_state_over(A_BOX);
        let _ = paint(&mut state);

        assert_eq!(
            state.offset_of(screen(2, 1)),
            Some(Offset { x: 2, y: 1 }),
            "the click's own position is not the offset asked for"
        );

        // The region's own row and column are the border's, and a press on either is outside the
        // window. A translation that forgot the interior's corner would answer `Some` here.
        assert_eq!(
            state.offset_of(Position { x: 0, y: 0 }),
            None,
            "a press on the region's corner reached the window"
        );
        assert_eq!(
            state.offset_of(Position { x: 3, y: 0 }),
            None,
            "a press on the region's top border reached the window"
        );
        assert_eq!(
            state.offset_of(Position { x: 0, y: 2 }),
            None,
            "a press on the region's left border reached the window"
        );
    }

    /// **A press of another button is not the region's**, and neither is a release of the left one:
    /// the notification a terminal sends when a button comes back up would otherwise select or drop
    /// a selection on every click.
    #[test]
    fn a_press_of_another_button_changes_nothing() {
        let mut state = a_state_over(A_BOX);
        let _ = paint(&mut state);
        let at = screen(2, 1);
        let _ = handle(&click(at.x, at.y), &mut state, Focus::Region);
        assert!(state.selected().is_some(), "the box was not selected");

        for button in [MouseButton::Right, MouseButton::Middle] {
            assert!(
                matches!(
                    handle(&press(button, at.x, at.y), &mut state, Focus::Region),
                    Reply::Ignored
                ),
                "{button:?} was the region's"
            );
        }

        let released = Event::Mouse(MouseEvent {
            kind: MouseEventKind::Up(MouseButton::Left),
            column: at.x,
            row: at.y,
            modifiers: KeyModifiers::NONE,
        });
        assert!(
            matches!(handle(&released, &mut state, Focus::Region), Reply::Ignored),
            "a release was a press"
        );

        assert!(
            state.selected().is_some(),
            "a press that is not the left button dropped the selection"
        );
    }

    /// The event the terminal reports for a press of `code` with no modifiers.
    fn key(code: KeyCode) -> Event {
        Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    /// **The four arrows are the region's while it holds the keyboard** (rule 6), each carrying the
    /// delta of its own axis and no identity (rule 1).
    #[test]
    fn the_arrows_are_the_regions_while_it_holds_the_keyboard() {
        let mut state = a_state_over(A_BOX);
        let id = ShapeId::new(NonZeroU16::new(1).unwrap());
        state.select(Some(id));

        for (arrow, delta) in [
            (KeyCode::Right, (1, 0)),
            (KeyCode::Left, (-1, 0)),
            (KeyCode::Up, (0, -1)),
            (KeyCode::Down, (0, 1)),
        ] {
            if let Reply::Act(Action::Command(Command::Move {
                id: got_id,
                by: got_by,
            })) = handle(&key(arrow), &mut state, Focus::Region)
            {
                assert!(got_id == id && got_by == (delta.0, delta.1).into());
            } else {
                panic!("{arrow:?} did not answer the movement");
            }
        }
    }

    /// **The action is the command naming the selected figure**: the region answers `Command::Move` with
    /// the delta the arrow names and the selected shape's identity.
    #[test]
    fn the_arrows_say_only_that_they_move() {
        let mut state = a_state_over(A_BOX);
        let id = ShapeId::new(NonZeroU16::new(1).unwrap());
        state.select(Some(id));

        let answer = handle(&key(KeyCode::Right), &mut state, Focus::Region);

        if let Reply::Act(Action::Command(Command::Move {
            id: got_id,
            by: got_by,
        })) = answer
        {
            assert!(got_id == id && got_by == (1, 0).into());
        } else {
            panic!("unexpected reply");
        }
        assert_eq!(
            state.selected(),
            Some(id),
            "the region changed the selection"
        );
    }

    /// **The arrows are ignored when nothing is selected**: the region answers `Reply::Ignored` so
    /// the key is left unhandled when there is no figure to move.
    #[test]
    fn arrows_are_ignored_when_nothing_is_selected() {
        let mut state = a_state_over(A_BOX);
        assert_eq!(state.selected(), None);

        for arrow in [KeyCode::Right, KeyCode::Left, KeyCode::Up, KeyCode::Down] {
            assert!(
                matches!(
                    handle(&key(arrow), &mut state, Focus::Region),
                    Reply::Ignored
                ),
                "{arrow:?} was not ignored with nothing selected"
            );
        }
    }

    /// **A move is the arrow and no modifier** (rule 8): another combination, a release and a
    /// repeat are not the region's, and neither is a key that is no arrow.
    #[test]
    fn a_move_is_the_arrow_and_no_modifier() {
        let mut state = a_state_over(A_BOX);

        for modifiers in [
            KeyModifiers::SHIFT,
            KeyModifiers::CONTROL,
            KeyModifiers::ALT,
        ] {
            assert!(
                matches!(
                    handle(
                        &Event::Key(KeyEvent::new(KeyCode::Right, modifiers)),
                        &mut state,
                        Focus::Region,
                    ),
                    Reply::Ignored
                ),
                "a modified arrow was the region's"
            );
        }

        for kind in [KeyEventKind::Release, KeyEventKind::Repeat] {
            let event = Event::Key(KeyEvent::new_with_kind(
                KeyCode::Right,
                KeyModifiers::NONE,
                kind,
            ));
            assert!(
                matches!(handle(&event, &mut state, Focus::Region), Reply::Ignored),
                "{kind:?} was a press"
            );
        }

        assert!(
            matches!(
                handle(&key(KeyCode::Char('x')), &mut state, Focus::Region),
                Reply::Ignored
            ),
            "a key that is no arrow was the region's"
        );
    }

    /// **Shift plus an arrow resizes when a box is selected** (rule 1 of #284).
    #[test]
    fn shift_arrows_resize_when_a_box_is_selected() {
        let mut state = a_state_over(A_BOX);
        let _ = paint(&mut state);
        let at = screen(2, 1);
        let _ = handle(&click(at.x, at.y), &mut state, Focus::Region);
        let id = state.selected().expect("box is selected");

        for (arrow, delta) in [
            (KeyCode::Right, (1, 0)),
            (KeyCode::Left, (-1, 0)),
            (KeyCode::Up, (0, -1)),
            (KeyCode::Down, (0, 1)),
        ] {
            if let Reply::Act(Action::Command(Command::Resize {
                id: got_id,
                by: got_by,
            })) = handle(
                &Event::Key(KeyEvent::new(arrow, KeyModifiers::SHIFT)),
                &mut state,
                Focus::Region,
            ) {
                assert!(got_id == id && got_by == (delta.0, delta.1).into());
            } else {
                panic!("{arrow:?} with Shift did not answer the resize");
            }
        }
    }

    /// **Shift plus horizontal arrows resize a horizontal line; vertical arrows are ignored** (D1 of #301).
    #[test]
    fn shift_arrows_resize_a_horizontal_line_along_its_row() {
        let mut state = a_state_over(A_LINE);
        let id = ShapeId::new(NonZeroU16::new(1).unwrap());
        state.select(Some(id));

        if let Reply::Act(Action::Command(Command::Resize {
            id: got_id,
            by: got_by,
        })) = handle(
            &Event::Key(KeyEvent::new(KeyCode::Left, KeyModifiers::SHIFT)),
            &mut state,
            Focus::Region,
        ) {
            assert!(got_id == id && got_by == (-1, 0).into());
        } else {
            panic!("unexpected reply");
        }
        if let Reply::Act(Action::Command(Command::Resize {
            id: got_id,
            by: got_by,
        })) = handle(
            &Event::Key(KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT)),
            &mut state,
            Focus::Region,
        ) {
            assert!(got_id == id && got_by == (1, 0).into());
        } else {
            panic!("unexpected reply");
        }
        assert!(matches!(
            handle(
                &Event::Key(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT)),
                &mut state,
                Focus::Region,
            ),
            Reply::Ignored
        ));
        assert!(matches!(
            handle(
                &Event::Key(KeyEvent::new(KeyCode::Down, KeyModifiers::SHIFT)),
                &mut state,
                Focus::Region,
            ),
            Reply::Ignored
        ));
    }

    /// **Shift plus vertical arrows resize a vertical line; horizontal arrows are ignored** (D1 of #301).
    #[test]
    fn shift_arrows_resize_a_vertical_line_along_its_column() {
        let mut state = a_state_over(A_VERTICAL_LINE);
        let id = ShapeId::new(NonZeroU16::new(1).unwrap());
        state.select(Some(id));

        if let Reply::Act(Action::Command(Command::Resize {
            id: got_id,
            by: got_by,
        })) = handle(
            &Event::Key(KeyEvent::new(KeyCode::Up, KeyModifiers::SHIFT)),
            &mut state,
            Focus::Region,
        ) {
            assert!(got_id == id && got_by == (0, -1).into());
        } else {
            panic!("unexpected reply");
        }
        if let Reply::Act(Action::Command(Command::Resize {
            id: got_id,
            by: got_by,
        })) = handle(
            &Event::Key(KeyEvent::new(KeyCode::Down, KeyModifiers::SHIFT)),
            &mut state,
            Focus::Region,
        ) {
            assert!(got_id == id && got_by == (0, 1).into());
        } else {
            panic!("unexpected reply");
        }
        assert!(matches!(
            handle(
                &Event::Key(KeyEvent::new(KeyCode::Left, KeyModifiers::SHIFT)),
                &mut state,
                Focus::Region,
            ),
            Reply::Ignored
        ));
        assert!(matches!(
            handle(
                &Event::Key(KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT)),
                &mut state,
                Focus::Region,
            ),
            Reply::Ignored
        ));
    }

    /// **Shift plus an arrow is ignored when a connector is selected** (rule 5 of contextual bar).
    #[test]
    fn shift_arrows_are_ignored_when_a_connector_is_selected() {
        let mut state = a_state_over(A_CONNECTOR);
        state.select(Some(ShapeId::new(NonZeroU16::new(1).unwrap())));
        assert!(matches!(
            handle(
                &Event::Key(KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT)),
                &mut state,
                Focus::Region,
            ),
            Reply::Ignored
        ));
    }

    /// **Shift plus an arrow is ignored when nothing is selected** (rule 4 of #284).
    #[test]
    fn shift_arrows_are_ignored_when_nothing_is_selected() {
        let mut state = a_state_over(A_BOX);
        assert_eq!(state.selected(), None);

        assert!(matches!(
            handle(
                &Event::Key(KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT)),
                &mut state,
                Focus::Region,
            ),
            Reply::Ignored
        ));
    }

    /// **A bar that holds the keyboard answers the arrows itself** (rule 6): `Up` and `Down` are
    /// nobody's there, so the region must not move the figure from a leaf that does not hold it.
    #[test]
    fn an_arrow_with_the_bar_focused_moves_nothing() {
        let mut state = a_state_over(A_BOX);
        let _ = paint(&mut state);
        let _ = handle(&click(3, 2), &mut state, Focus::Region);
        assert!(state.selected().is_some(), "the box was not selected");

        for arrow in [KeyCode::Up, KeyCode::Down] {
            assert!(
                matches!(handle(&key(arrow), &mut state, Focus::Bar), Reply::Ignored),
                "{arrow:?} reached the region while the bar held the keyboard"
            );
        }

        assert!(state.selected().is_some(), "the box lost its selection");
    }

    /// **Escape clears the active selection** (D1 of #279): pressing Escape while the region holds
    /// the keyboard drops the active selection and requests a repaint.
    #[test]
    fn pressing_esc_in_the_region_clears_the_selection_and_requests_repaint() {
        let mut state = a_state_over(A_BOX);
        let _ = paint(&mut state);
        let _ = handle(&click(3, 2), &mut state, Focus::Region);
        assert!(state.selected().is_some(), "the box was not selected");

        let outcome = handle(&key(KeyCode::Esc), &mut state, Focus::Region);

        assert!(matches!(outcome, Reply::Repaint));
        assert_eq!(state.selected(), None);
    }

    /// **Escape with nothing selected changes nothing and is ignored** (D1 of #279): no event is
    /// answered and no frame is owed.
    #[test]
    fn pressing_esc_with_nothing_selected_is_ignored() {
        let mut state = a_state_over(A_BOX);
        assert_eq!(state.selected(), None);

        let outcome = handle(&key(KeyCode::Esc), &mut state, Focus::Region);

        assert!(matches!(outcome, Reply::Ignored));
        assert_eq!(state.selected(), None);
    }

    /// **Escape while the bar holds the keyboard does not drop the selection** (D1 of #279): the key
    /// is not the region's while the bar holds the keyboard.
    #[test]
    fn escape_with_the_bar_focused_does_not_drop_the_selection() {
        let mut state = a_state_over(A_BOX);
        let _ = paint(&mut state);
        let _ = handle(&click(3, 2), &mut state, Focus::Region);
        assert!(state.selected().is_some(), "the box was not selected");

        let outcome = handle(&key(KeyCode::Esc), &mut state, Focus::Bar);

        assert!(matches!(outcome, Reply::Ignored));
        assert!(state.selected().is_some(), "the box lost its selection");
    }

    /// Keys the region must never answer, whatever the context: another change's shortcuts and
    /// keys nobody claims.
    const NEVER_AN_ACTION: [(KeyCode, KeyModifiers); 4] = [
        (KeyCode::Char('q'), KeyModifiers::NONE),
        (KeyCode::Char('w'), KeyModifiers::NONE),
        (KeyCode::Char('k'), KeyModifiers::NONE),
        (KeyCode::F(1), KeyModifiers::NONE),
    ];

    /// **The rule holds three ways**: the table the test writes, the bar the application draws and
    /// the keys the region answers all say the same thing.
    ///
    /// **An unoffered key is answered with `Reply::Ignored`**, so it falls through to whatever
    /// comes after the region; a key the table offers is never ignored, because the bar said it
    /// was there.
    fn assert_offer_matches_acceptance(
        fixture: &str,
        selected: Option<u16>,
        sub_mode: Option<crate::diagram_state::SubMode>,
    ) {
        let selected: Vec<u16> = selected.into_iter().collect();
        assert_offer_matches_acceptance_with(fixture, &selected, sub_mode);
    }

    /// The same rule for a selection of any size: each identity in `selected` is toggled into the
    /// set, so one identity is today's single selection and several are a multi-selection.
    fn assert_offer_matches_acceptance_with(
        fixture: &str,
        selected: &[u16],
        sub_mode: Option<crate::diagram_state::SubMode>,
    ) {
        let make_state = || {
            let mut state = a_state_over(fixture);
            for &id in selected {
                state.toggle_selected(ShapeId::new(NonZeroU16::new(id).unwrap()));
            }
            if let Some(mode) = sub_mode {
                state.set_sub_mode(Some(mode));
            }
            state
        };

        let state = make_state();
        let bar = crate::status::command_line(&state);

        let mut offered_keys = Vec::new();
        for block in crate::context_table::context_blocks(&state) {
            if let Some(category) = block.category {
                assert!(
                    bar.contains(category),
                    "bar missing category {category} in: {bar}"
                );
            }
            for action in block.actions {
                assert!(
                    bar.contains(&action.text()),
                    "bar missing action display {:?} in: {bar}",
                    action.text()
                );
                for (code, modifiers) in action.trigger.samples() {
                    offered_keys.push((code, modifiers));
                    let mut s = make_state();
                    let event = Event::Key(KeyEvent::new(code, modifiers));
                    let reply = handle(&event, &mut s, Focus::Region);
                    assert!(
                        !matches!(reply, Reply::Ignored),
                        "offered key {code:?} with modifiers {modifiers:?} in context with bar {bar:?} was ignored"
                    );
                }
            }
        }

        let universe = crate::context_table::all_offered_samples();
        let shortcut_keys = crate::shortcuts::events_unclaimed()
            .into_iter()
            .filter_map(|event| match event {
                Event::Key(key) => Some((key.code, key.modifiers)),
                _ => None,
            });

        for (code, modifiers) in universe.into_iter().chain(shortcut_keys) {
            if !offered_keys.contains(&(code, modifiers)) {
                let mut s = make_state();
                let event = Event::Key(KeyEvent::new(code, modifiers));
                let reply = handle(&event, &mut s, Focus::Region);
                assert!(
                    matches!(reply, Reply::Ignored),
                    "unoffered key {code:?} with modifiers {modifiers:?} answered unexpected reply in: {bar}"
                );
            }
        }

        for (code, modifiers) in NEVER_AN_ACTION {
            let mut s = make_state();
            let event = Event::Key(KeyEvent::new(code, modifiers));
            let reply = handle(&event, &mut s, Focus::Region);

            assert!(
                matches!(reply, Reply::Ignored),
                "{code:?} with modifiers {modifiers:?} was unexpected in: {bar}"
            );
        }
    }

    /// **In IDLE, key acceptance matches what the contextual bar offers**: the bar offers creation
    /// keys (`[b]`, `[l]`, `[c]`) unconditionally and selection cycling (`Tab`, `Shift+Tab`) when
    /// shapes exist; navigation arrows, Shift+arrows, and Esc are ignored.
    #[test]
    fn key_acceptance_matches_contextual_bar_in_idle() {
        assert_offer_matches_acceptance(A_BOX, None, None);
    }

    /// **For a selected box, key acceptance matches what the contextual bar offers**: the bar offers
    /// MOVE, RESIZE, and Deselect, so plain arrows, Shift+arrows, and Esc are all accepted.
    #[test]
    fn key_acceptance_matches_contextual_bar_for_selected_box() {
        assert_offer_matches_acceptance(A_BOX, Some(1), None);
    }

    /// **For a selected horizontal line, key acceptance matches what the contextual bar offers**:
    /// the bar offers MOVE, RESIZE: Shift+←→, and Deselect; horizontal Shift+arrows are accepted,
    /// and vertical Shift+arrows are ignored.
    #[test]
    fn key_acceptance_matches_contextual_bar_for_selected_horizontal_line() {
        assert_offer_matches_acceptance(A_LINE, Some(1), None);
    }

    /// **For a selected vertical line, key acceptance matches what the contextual bar offers**:
    /// the bar offers MOVE, RESIZE: Shift+↑↓, and Deselect; vertical Shift+arrows are accepted,
    /// and horizontal Shift+arrows are ignored.
    #[test]
    fn key_acceptance_matches_contextual_bar_for_selected_vertical_line() {
        assert_offer_matches_acceptance(A_VERTICAL_LINE, Some(1), None);
    }

    /// **For a selected connector, key acceptance matches what the contextual bar offers**: with a
    /// fixed endpoint the bar offers MOVE first, and plain arrows are accepted; with two attached
    /// endpoints there is no MOVE, and plain arrows are ignored. Resize is absent either way, and
    /// endpoint selectors, invert, stroke, order, and Esc are accepted.
    #[test]
    fn key_acceptance_matches_contextual_bar_for_selected_connector() {
        assert_offer_matches_acceptance(A_CONNECTOR, Some(1), None);
        assert_offer_matches_acceptance(AN_ATTACHED_CONNECTOR, Some(3), None);
    }

    /// **The four arrows move a selected connector that has a fixed endpoint** (rules 6 and 8 of
    /// #373): each arrow carries the delta of its own axis and the connector's identity, exactly as
    /// it does for a box and a line.
    #[test]
    fn arrows_move_a_selected_connector_with_a_fixed_endpoint() {
        for (arrow, delta) in [
            (KeyCode::Right, (1, 0)),
            (KeyCode::Left, (-1, 0)),
            (KeyCode::Up, (0, -1)),
            (KeyCode::Down, (0, 1)),
        ] {
            let mut state = a_state_over(A_CONNECTOR);
            let id = ShapeId::new(NonZeroU16::new(1).unwrap());
            state.select(Some(id));

            if let Reply::Act(Action::Command(Command::Move {
                id: got_id,
                by: got_by,
            })) = handle(&key(arrow), &mut state, Focus::Region)
            {
                assert!(got_id == id && got_by == delta.into());
            } else {
                panic!("{arrow:?} did not answer the movement");
            }
        }
    }

    /// **The four arrows are ignored for a connector without a fixed endpoint** (rule 7 of #373):
    /// the bar offers no `MOVE`, so there is no key for the region to answer. The connector itself
    /// stands still — a domain move on it comes back equal — which is why ignoring the key is the
    /// whole of the answer rather than an error.
    #[test]
    fn arrows_are_ignored_for_a_connector_without_a_fixed_endpoint() {
        for arrow in [KeyCode::Right, KeyCode::Left, KeyCode::Up, KeyCode::Down] {
            let mut state = a_state_over(AN_ATTACHED_CONNECTOR);
            state.select(Some(ShapeId::new(NonZeroU16::new(3).unwrap())));

            assert!(
                matches!(
                    handle(&key(arrow), &mut state, Focus::Region),
                    Reply::Ignored
                ),
                "{arrow:?} was not ignored for a connector with two attached endpoints"
            );
        }
    }

    #[test]
    fn pressing_x_inverts_connector_terminals_when_selected_and_i_is_ignored() {
        let mut state = a_state_over(A_CONNECTOR);
        let id = ShapeId::new(NonZeroU16::new(1).unwrap());
        state.select(Some(id));

        let answer = handle(
            &Event::Key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE)),
            &mut state,
            Focus::Region,
        );
        assert!(matches!(
            answer,
            Reply::Act(Action::Command(Command::InvertTerminals { id: got })) if got == id
        ));

        // Legacy `i` is ignored on a connector.
        let legacy = handle(
            &Event::Key(KeyEvent::new(KeyCode::Char('i'), KeyModifiers::NONE)),
            &mut state,
            Focus::Region,
        );
        assert!(matches!(legacy, Reply::Ignored));

        // Pressing x when a box is selected is ignored.
        let mut box_state = a_state_over(A_BOX);
        box_state.select(Some(id));
        let box_answer = handle(
            &Event::Key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE)),
            &mut box_state,
            Focus::Region,
        );
        assert!(matches!(box_answer, Reply::Ignored));

        // Pressing x when nothing is selected is ignored.
        let mut idle_state = a_state_over(A_CONNECTOR);
        let idle_answer = handle(
            &Event::Key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE)),
            &mut idle_state,
            Focus::Region,
        );
        assert!(matches!(idle_answer, Reply::Ignored));
    }

    #[test]
    fn pressing_backspace_removes_selected_shape_like_delete() {
        let mut state = a_state_over(A_BOX);
        let id = ShapeId::new(NonZeroU16::new(1).unwrap());
        state.select(Some(id));

        let answer = handle(&key(KeyCode::Backspace), &mut state, Focus::Region);
        assert!(matches!(
            answer,
            Reply::Act(Action::Command(Command::Remove { id: got })) if got == id
        ));
    }

    #[test]
    fn pressing_r_rotates_selected_line_and_is_ignored_otherwise() {
        let mut state = a_state_over(A_LINE);
        let id = ShapeId::new(NonZeroU16::new(1).unwrap());
        state.select(Some(id));

        let answer = handle(
            &Event::Key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::NONE)),
            &mut state,
            Focus::Region,
        );
        assert!(matches!(
            answer,
            Reply::Act(Action::Command(Command::RotateLine { id: got })) if got == id
        ));

        // Pressing r when a box is selected is ignored.
        let mut box_state = a_state_over(A_BOX);
        box_state.select(Some(id));
        let box_answer = handle(
            &Event::Key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::NONE)),
            &mut box_state,
            Focus::Region,
        );
        assert!(matches!(box_answer, Reply::Ignored));

        // Pressing r when a connector is selected is ignored.
        let mut conn_state = a_state_over(A_CONNECTOR);
        conn_state.select(Some(id));
        let conn_answer = handle(
            &Event::Key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::NONE)),
            &mut conn_state,
            Focus::Region,
        );
        assert!(matches!(conn_answer, Reply::Ignored));

        // Pressing r when nothing is selected is ignored.
        let mut idle_state = a_state_over(A_LINE);
        let idle_answer = handle(
            &Event::Key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::NONE)),
            &mut idle_state,
            Focus::Region,
        );
        assert!(matches!(idle_answer, Reply::Ignored));
    }

    /// **In `STROKE_SELECT`, key acceptance matches what the contextual bar offers**: the bar offers
    /// digits 1..=5 and Esc Cancel; offered keys are accepted, and unoffered keys are ignored.
    #[test]
    fn key_acceptance_matches_contextual_bar_in_stroke_select() {
        assert_offer_matches_acceptance(
            A_BOX,
            Some(1),
            Some(crate::diagram_state::SubMode::StrokeSelect),
        );
    }

    /// **In `ORDER_MODE`, key acceptance matches what the contextual bar offers**: the bar offers
    /// `Home`, `End`, `PageUp`, `PageDown` and `Esc`; offered keys are accepted, and unoffered keys
    /// are ignored.
    #[test]
    fn key_acceptance_matches_contextual_bar_in_order_mode() {
        assert_offer_matches_acceptance(
            A_BOX,
            Some(1),
            Some(crate::diagram_state::SubMode::OrderMode),
        );
    }

    #[test]
    fn key_acceptance_matches_contextual_bar_in_endpoint_sub_mode() {
        assert_offer_matches_acceptance(A_CONNECTOR, Some(1), Some(SubMode::Endpoint(End::From)));
        assert_offer_matches_acceptance(A_CONNECTOR, Some(1), Some(SubMode::Endpoint(End::To)));
        assert_offer_matches_acceptance(
            AN_ATTACHED_CONNECTOR,
            Some(3),
            Some(SubMode::Endpoint(End::From)),
        );
        assert_offer_matches_acceptance(
            AN_ATTACHED_CONNECTOR,
            Some(3),
            Some(SubMode::Endpoint(End::To)),
        );
    }

    #[test]
    fn key_acceptance_matches_contextual_bar_in_terminal_select_sub_mode() {
        assert_offer_matches_acceptance(
            A_CONNECTOR,
            Some(1),
            Some(SubMode::TerminalSelect(End::From)),
        );
        assert_offer_matches_acceptance(
            A_CONNECTOR,
            Some(1),
            Some(SubMode::TerminalSelect(End::To)),
        );
    }

    #[test]
    fn key_acceptance_matches_contextual_bar_in_leaving_select_sub_mode() {
        assert_offer_matches_acceptance(
            A_CONNECTOR,
            Some(1),
            Some(SubMode::LeavingSelect(End::From)),
        );
        assert_offer_matches_acceptance(
            A_CONNECTOR,
            Some(1),
            Some(SubMode::LeavingSelect(End::To)),
        );
    }

    #[test]
    fn endpoint_sub_mode_moves_adjusts_out_and_resets_endpoints() {
        let mut state = a_state_over(AN_ATTACHED_CONNECTOR);
        let id = ShapeId::new(NonZeroU16::new(3).unwrap());
        state.select(Some(id));
        state.set_sub_mode(Some(SubMode::Endpoint(End::From)));

        // From is on Top anchor: all four arrows move offset (dx, dy)
        let right_arrow = key(KeyCode::Right);
        assert!(matches!(
            handle(&right_arrow, &mut state, Focus::Region),
            Reply::Act(Action::Command(Command::MoveEndpoint {
                id: got,
                end: End::From,
                by: Delta { dx: 1, dy: 0 },
                out: 0,
            })) if got == id
        ));
        let up_arrow = key(KeyCode::Up);
        assert!(matches!(
            handle(&up_arrow, &mut state, Focus::Region),
            Reply::Act(Action::Command(Command::MoveEndpoint {
                id: got,
                end: End::From,
                by: Delta { dx: 0, dy: -1 },
                out: 0,
            })) if got == id
        ));

        // Adjust out on attached endpoint: '+' and '-'
        let key_plus = key(KeyCode::Char('+'));
        assert!(matches!(
            handle(&key_plus, &mut state, Focus::Region),
            Reply::Act(Action::Command(Command::MoveEndpoint {
                id: got,
                end: End::From,
                by: Delta::ZERO,
                out: 1,
            })) if got == id
        ));
        let key_minus = key(KeyCode::Char('-'));
        assert!(matches!(
            handle(&key_minus, &mut state, Focus::Region),
            Reply::Act(Action::Command(Command::MoveEndpoint {
                id: got,
                end: End::From,
                by: Delta::ZERO,
                out: -1,
            })) if got == id
        ));

        // Reset is not offered when offset is 0 and out is 0
        let key_r = key(KeyCode::Char('r'));
        assert!(matches!(
            handle(&key_r, &mut state, Focus::Region),
            Reply::Ignored
        ));

        // Switch to To endpoint (which has offset: (0, 1), out: 2 on Left anchor)
        state.set_sub_mode(Some(SubMode::Endpoint(End::To)));

        // All four arrows move offset on To endpoint too
        let down_arrow = key(KeyCode::Down);
        assert!(matches!(
            handle(&down_arrow, &mut state, Focus::Region),
            Reply::Act(Action::Command(Command::MoveEndpoint {
                id: got,
                end: End::To,
                by: Delta { dx: 0, dy: 1 },
                out: 0,
            })) if got == id
        ));
        assert!(matches!(
            handle(&right_arrow, &mut state, Focus::Region),
            Reply::Act(Action::Command(Command::MoveEndpoint {
                id: got,
                end: End::To,
                by: Delta { dx: 1, dy: 0 },
                out: 0,
            })) if got == id
        ));

        // Reset IS offered and accepted on To endpoint
        assert!(matches!(
            handle(&key_r, &mut state, Focus::Region),
            Reply::Act(Action::Command(Command::ResetEndpoint { id: got, end: End::To }))
                if got == id
        ));

        // On detached endpoint (A_CONNECTOR): all 4 arrows move, '+', '-', 'r' are ignored
        let mut detached_state = a_state_over(A_CONNECTOR);
        let conn_id = ShapeId::new(NonZeroU16::new(1).unwrap());
        detached_state.select(Some(conn_id));
        detached_state.set_sub_mode(Some(SubMode::Endpoint(End::From)));

        assert!(matches!(
            handle(&up_arrow, &mut detached_state, Focus::Region),
            Reply::Act(Action::Command(Command::MoveEndpoint {
                id: got,
                end: End::From,
                by: Delta { dx: 0, dy: -1 },
                out: 0,
            })) if got == conn_id
        ));
        assert!(matches!(
            handle(&key_plus, &mut detached_state, Focus::Region),
            Reply::Ignored
        ));
        assert!(matches!(
            handle(&key_minus, &mut detached_state, Focus::Region),
            Reply::Ignored
        ));
        assert!(matches!(
            handle(&key_r, &mut detached_state, Focus::Region),
            Reply::Ignored
        ));
    }

    #[test]
    fn pressing_0_on_attached_endpoint_dispatches_detach_endpoint() {
        let mut state = a_state_over(AN_ATTACHED_CONNECTOR);
        let id = ShapeId::new(NonZeroU16::new(3).unwrap());
        state.select(Some(id));
        state.set_sub_mode(Some(SubMode::Endpoint(End::From)));

        let bar = crate::status::command_line(&state);
        assert!(bar.contains("[0] Detach"), "bar was: {bar}");

        let answer = handle(&key(KeyCode::Char('0')), &mut state, Focus::Region);
        assert!(matches!(
            answer,
            Reply::Act(Action::Command(Command::DetachEndpoint {
                id: got,
                end: End::From,
            })) if got == id
        ));

        // On detached endpoint (A_CONNECTOR), '0' is ignored
        let mut detached_state = a_state_over(A_CONNECTOR);
        detached_state.select(Some(ShapeId::new(NonZeroU16::new(1).unwrap())));
        detached_state.set_sub_mode(Some(SubMode::Endpoint(End::From)));
        let answer = handle(&key(KeyCode::Char('0')), &mut detached_state, Focus::Region);
        assert!(matches!(answer, Reply::Ignored));
    }

    #[test]
    fn pressing_1_and_2_enters_and_switches_endpoint_sub_mode_until_esc() {
        let mut state = a_state_over(A_CONNECTOR);
        let id = ShapeId::new(NonZeroU16::new(1).unwrap());
        state.select(Some(id));

        let key_1 = key(KeyCode::Char('1'));
        let key_2 = key(KeyCode::Char('2'));
        let key_esc = key(KeyCode::Esc);

        // Pressing '1' enters End::From and returns Reply::Repaint
        let answer = handle(&key_1, &mut state, Focus::Region);
        assert!(matches!(answer, Reply::Repaint));
        assert_eq!(state.sub_mode(), Some(SubMode::Endpoint(End::From)));
        assert_eq!(state.selected(), Some(id));

        // Pressing '1' again while in End::From returns Reply::Ignored and stays in End::From
        let answer = handle(&key_1, &mut state, Focus::Region);
        assert!(matches!(answer, Reply::Ignored));
        assert_eq!(state.sub_mode(), Some(SubMode::Endpoint(End::From)));

        // Pressing '2' while in End::From switches to End::To and returns Reply::Repaint
        let answer = handle(&key_2, &mut state, Focus::Region);
        assert!(matches!(answer, Reply::Repaint));
        assert_eq!(state.sub_mode(), Some(SubMode::Endpoint(End::To)));
        assert_eq!(state.selected(), Some(id));

        // Pressing '2' again while in End::To returns Reply::Ignored and stays in End::To
        let answer = handle(&key_2, &mut state, Focus::Region);
        assert!(matches!(answer, Reply::Ignored));
        assert_eq!(state.sub_mode(), Some(SubMode::Endpoint(End::To)));

        // Pressing '1' while in End::To switches back to End::From and returns Reply::Repaint
        let answer = handle(&key_1, &mut state, Focus::Region);
        assert!(matches!(answer, Reply::Repaint));
        assert_eq!(state.sub_mode(), Some(SubMode::Endpoint(End::From)));
        assert_eq!(state.selected(), Some(id));

        // Pressing Esc leaves sub-mode (None), keeps ShapeId selected, and returns Reply::Repaint
        let answer = handle(&key_esc, &mut state, Focus::Region);
        assert!(matches!(answer, Reply::Repaint));
        assert_eq!(state.sub_mode(), None);
        assert_eq!(state.selected(), Some(id));

        // Verify state.session().can_undo() is false (zero history steps recorded)
        assert!(!state.session().can_undo());

        // Pressing '1' or '2' on a selected box returns Reply::Ignored and leaves sub_mode() as None
        let mut box_state = a_state_over(A_BOX);
        box_state.select(Some(id));
        assert!(matches!(
            handle(&key_1, &mut box_state, Focus::Region),
            Reply::Ignored
        ));
        assert_eq!(box_state.sub_mode(), None);
        assert!(matches!(
            handle(&key_2, &mut box_state, Focus::Region),
            Reply::Ignored
        ));
        assert_eq!(box_state.sub_mode(), None);

        // Pressing '1' or '2' on a selected line returns Reply::Ignored and leaves sub_mode() as None
        let mut line_state = a_state_over(A_LINE);
        line_state.select(Some(id));
        assert!(matches!(
            handle(&key_1, &mut line_state, Focus::Region),
            Reply::Ignored
        ));
        assert_eq!(line_state.sub_mode(), None);
        assert!(matches!(
            handle(&key_2, &mut line_state, Focus::Region),
            Reply::Ignored
        ));
        assert_eq!(line_state.sub_mode(), None);

        // Pressing '1' or '2' in IDLE returns Reply::Ignored and leaves sub_mode() as None
        let mut idle_state = a_state_over(A_CONNECTOR);
        assert!(matches!(
            handle(&key_1, &mut idle_state, Focus::Region),
            Reply::Ignored
        ));
        assert_eq!(idle_state.sub_mode(), None);
        assert!(matches!(
            handle(&key_2, &mut idle_state, Focus::Region),
            Reply::Ignored
        ));
        assert_eq!(idle_state.sub_mode(), None);
    }

    #[test]
    fn endpoint_sub_mode_offers_terminal_t_action() {
        let mut state = a_state_over(A_CONNECTOR);
        let id = ShapeId::new(NonZeroU16::new(1).unwrap());
        state.select(Some(id));
        state.set_sub_mode(Some(SubMode::Endpoint(End::From)));

        let bar = crate::status::command_line(&state);
        assert!(bar.contains("TERMINAL: [t]"), "bar was: {bar}");

        let answer = handle(&key(KeyCode::Char('t')), &mut state, Focus::Region);
        assert!(matches!(answer, Reply::Repaint));
        assert_eq!(state.sub_mode(), Some(SubMode::TerminalSelect(End::From)));
    }

    #[test]
    fn pressing_t_enters_terminal_select_and_esc_returns_to_endpoint() {
        let mut state = a_state_over(A_CONNECTOR);
        let id = ShapeId::new(NonZeroU16::new(1).unwrap());
        state.select(Some(id));

        // Test End::From
        state.set_sub_mode(Some(SubMode::Endpoint(End::From)));
        let answer_t = handle(&key(KeyCode::Char('t')), &mut state, Focus::Region);
        assert!(matches!(answer_t, Reply::Repaint));
        assert_eq!(state.sub_mode(), Some(SubMode::TerminalSelect(End::From)));

        let answer_esc = handle(&key(KeyCode::Esc), &mut state, Focus::Region);
        assert!(matches!(answer_esc, Reply::Repaint));
        assert_eq!(state.sub_mode(), Some(SubMode::Endpoint(End::From)));
        assert_eq!(state.selected(), Some(id));

        // Test End::To
        state.set_sub_mode(Some(SubMode::Endpoint(End::To)));
        let answer_t_to = handle(&key(KeyCode::Char('t')), &mut state, Focus::Region);
        assert!(matches!(answer_t_to, Reply::Repaint));
        assert_eq!(state.sub_mode(), Some(SubMode::TerminalSelect(End::To)));

        let answer_esc_to = handle(&key(KeyCode::Esc), &mut state, Focus::Region);
        assert!(matches!(answer_esc_to, Reply::Repaint));
        assert_eq!(state.sub_mode(), Some(SubMode::Endpoint(End::To)));
        assert_eq!(state.selected(), Some(id));
    }

    #[test]
    fn terminal_select_dispatches_set_endpoint_terminal_and_returns_to_endpoint() {
        use monospace_core::SymbolStyleName;

        let mut state = a_state_over(A_CONNECTOR);
        let id = ShapeId::new(NonZeroU16::new(1).unwrap());
        state.select(Some(id));

        let cases = [
            ('1', Terminal::Arm),
            (
                '2',
                Terminal::Symbol {
                    style: SymbolStyleName::from("solid"),
                },
            ),
            (
                '3',
                Terminal::Symbol {
                    style: SymbolStyleName::from("outline"),
                },
            ),
            (
                '4',
                Terminal::Symbol {
                    style: SymbolStyleName::from("arrow"),
                },
            ),
            (
                '5',
                Terminal::Symbol {
                    style: SymbolStyleName::from("solid-pointer"),
                },
            ),
            (
                '6',
                Terminal::Symbol {
                    style: SymbolStyleName::from("small-solid"),
                },
            ),
            (
                '7',
                Terminal::Symbol {
                    style: SymbolStyleName::from("small-outline"),
                },
            ),
            (
                '8',
                Terminal::Symbol {
                    style: SymbolStyleName::from("ascii"),
                },
            ),
        ];

        for (key_char, expected_terminal) in cases {
            state.set_sub_mode(Some(SubMode::TerminalSelect(End::From)));
            let answer = handle(&key(KeyCode::Char(key_char)), &mut state, Focus::Region);
            match answer {
                Reply::Act(Action::Command(Command::SetEndpointTerminal {
                    id: got_id,
                    end,
                    terminal,
                })) => {
                    assert_eq!(got_id, id);
                    assert_eq!(end, End::From);
                    assert_eq!(terminal, expected_terminal);
                }
                _ => panic!("expected SetEndpointTerminal for From ({key_char})"),
            }
            assert_eq!(state.sub_mode(), Some(SubMode::Endpoint(End::From)));

            state.set_sub_mode(Some(SubMode::TerminalSelect(End::To)));
            let answer_to = handle(&key(KeyCode::Char(key_char)), &mut state, Focus::Region);
            match answer_to {
                Reply::Act(Action::Command(Command::SetEndpointTerminal {
                    id: got_id,
                    end,
                    terminal,
                })) => {
                    assert_eq!(got_id, id);
                    assert_eq!(end, End::To);
                    assert_eq!(terminal, expected_terminal);
                }
                _ => panic!("expected SetEndpointTerminal for To ({key_char})"),
            }
            assert_eq!(state.sub_mode(), Some(SubMode::Endpoint(End::To)));
        }

        // Key '9' opens the custom glyph dialog without leaving TerminalSelect yet.
        state.set_sub_mode(Some(SubMode::TerminalSelect(End::From)));
        let custom_reply = handle(&key(KeyCode::Char('9')), &mut state, Focus::Region);
        assert!(matches!(
            custom_reply,
            Reply::Act(Action::EditEndpointGlyph)
        ));
        assert_eq!(state.sub_mode(), Some(SubMode::TerminalSelect(End::From)));
    }

    #[test]
    fn pressing_a_on_attached_endpoint_enters_attach_select_for_direct_rehang() {
        let mut state = a_state_over(AN_ATTACHED_CONNECTOR);
        let id3 = ShapeId::new(NonZeroU16::new(3).unwrap());
        let id1 = ShapeId::new(NonZeroU16::new(1).unwrap());
        state.select(Some(id3));
        state.set_sub_mode(Some(SubMode::Endpoint(End::From)));

        let answer = handle(&key(KeyCode::Char('a')), &mut state, Focus::Region);
        assert!(matches!(answer, Reply::Repaint));
        assert_eq!(
            state.sub_mode(),
            Some(SubMode::AttachSelect {
                end: End::From,
                target: id1,
            })
        );
    }

    #[test]
    fn pressing_d_enters_leaving_select_and_1_to_4_or_esc_returns_to_endpoint() {
        let mut state = a_state_over(A_CONNECTOR);
        let id = ShapeId::new(NonZeroU16::new(1).unwrap());
        state.select(Some(id));

        // Test End::From
        state.set_sub_mode(Some(SubMode::Endpoint(End::From)));
        let bar = crate::status::command_line(&state);
        assert!(bar.contains("LEAVING: [d]"), "bar was: {bar}");

        let answer_d = handle(&key(KeyCode::Char('d')), &mut state, Focus::Region);
        assert!(matches!(answer_d, Reply::Repaint));
        assert_eq!(state.sub_mode(), Some(SubMode::LeavingSelect(End::From)));

        // Pressing Esc in LeavingSelect returns to Endpoint(End::From)
        let answer_esc = handle(&key(KeyCode::Esc), &mut state, Focus::Region);
        assert!(matches!(answer_esc, Reply::Repaint));
        assert_eq!(state.sub_mode(), Some(SubMode::Endpoint(End::From)));
        assert_eq!(state.selected(), Some(id));

        // Keys 1..=4 dispatch SetEndpointLeaving and return to Endpoint(end)
        let cases = [
            ('1', Direction::Up),
            ('2', Direction::Right),
            ('3', Direction::Down),
            ('4', Direction::Left),
        ];

        for (ch, direction) in cases {
            state.set_sub_mode(Some(SubMode::LeavingSelect(End::From)));
            let answer = handle(&key(KeyCode::Char(ch)), &mut state, Focus::Region);
            match answer {
                Reply::Act(Action::Command(Command::SetEndpointLeaving {
                    id: got_id,
                    end,
                    leaving,
                })) => {
                    assert_eq!(got_id, id);
                    assert_eq!(end, End::From);
                    assert_eq!(leaving, direction);
                }
                _ => panic!("expected SetEndpointLeaving for From"),
            }
            assert_eq!(state.sub_mode(), Some(SubMode::Endpoint(End::From)));

            state.set_sub_mode(Some(SubMode::LeavingSelect(End::To)));
            let answer_to = handle(&key(KeyCode::Char(ch)), &mut state, Focus::Region);
            match answer_to {
                Reply::Act(Action::Command(Command::SetEndpointLeaving {
                    id: got_id,
                    end,
                    leaving,
                })) => {
                    assert_eq!(got_id, id);
                    assert_eq!(end, End::To);
                    assert_eq!(leaving, direction);
                }
                _ => panic!("expected SetEndpointLeaving for To"),
            }
            assert_eq!(state.sub_mode(), Some(SubMode::Endpoint(End::To)));
        }

        // On attached endpoint (AN_ATTACHED_CONNECTOR), 'd' is ignored
        let mut attached_state = a_state_over(AN_ATTACHED_CONNECTOR);
        attached_state.select(Some(ShapeId::new(NonZeroU16::new(3).unwrap())));
        attached_state.set_sub_mode(Some(SubMode::Endpoint(End::From)));
        let answer = handle(&key(KeyCode::Char('d')), &mut attached_state, Focus::Region);
        assert!(matches!(answer, Reply::Ignored));
    }

    #[test]
    fn arrows_are_ignored_when_the_selection_names_a_figure_the_drawing_does_not_record() {
        let mut state = a_state_over(A_BOX);
        state.select(Some(ShapeId::new(NonZeroU16::new(999).unwrap())));
        assert_eq!(state.selected_shape(), None);

        let answer = handle(
            &Event::Key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE)),
            &mut state,
            Focus::Region,
        );
        assert!(matches!(answer, Reply::Ignored));
    }

    #[test]
    fn pressing_s_on_selected_shape_enters_stroke_select_sub_mode() {
        let mut state = a_state_over(A_BOX);
        state.select(Some(ShapeId::new(NonZeroU16::new(1).unwrap())));

        let answer = handle(
            &Event::Key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE)),
            &mut state,
            Focus::Region,
        );
        assert!(matches!(answer, Reply::Repaint));
        assert_eq!(
            state.sub_mode(),
            Some(crate::diagram_state::SubMode::StrokeSelect)
        );
    }

    #[test]
    fn pressing_s_in_idle_is_ignored() {
        let mut state = a_state_over(A_BOX);
        assert_eq!(state.selected(), None);

        let answer = handle(
            &Event::Key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE)),
            &mut state,
            Focus::Region,
        );
        assert!(matches!(answer, Reply::Ignored));
        assert_eq!(state.sub_mode(), None);
    }

    #[test]
    fn digits_in_stroke_select_dispatch_set_stroke_and_clear_sub_mode() {
        use monospace_diagram::Stroke;

        let pairs = [
            ('1', "light"),
            ('2', "double"),
            ('3', "light-round"),
            ('4', "heavy"),
            ('5', "ascii"),
        ];

        for (c, stroke_name) in pairs {
            let mut state = a_state_over(A_BOX);
            let id = ShapeId::new(NonZeroU16::new(1).unwrap());
            state.select(Some(id));
            state.set_sub_mode(Some(crate::diagram_state::SubMode::StrokeSelect));

            let answer = handle(
                &Event::Key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)),
                &mut state,
                Focus::Region,
            );
            if let Reply::Act(Action::Command(Command::SetStroke { id: got_id, stroke })) = answer {
                assert!(got_id == id && stroke == Stroke::from(stroke_name));
            } else {
                panic!("unexpected reply");
            }
            assert_eq!(state.sub_mode(), None);
        }
    }

    #[test]
    fn escape_in_stroke_select_cancels_sub_mode_and_leaves_figure_selected() {
        let mut state = a_state_over(A_BOX);
        let id = ShapeId::new(NonZeroU16::new(1).unwrap());
        state.select(Some(id));
        state.set_sub_mode(Some(crate::diagram_state::SubMode::StrokeSelect));

        let answer = handle(
            &Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
            &mut state,
            Focus::Region,
        );
        assert!(matches!(answer, Reply::Repaint));
        assert_eq!(state.sub_mode(), None);
        assert_eq!(state.selected(), Some(id));
    }

    #[test]
    fn unoffered_keys_in_stroke_select_are_ignored() {
        let mut state = a_state_over(A_BOX);
        state.select(Some(ShapeId::new(NonZeroU16::new(1).unwrap())));
        state.set_sub_mode(Some(crate::diagram_state::SubMode::StrokeSelect));

        let unoffered = [
            KeyCode::Char('x'),
            KeyCode::Char('a'),
            KeyCode::Right,
            KeyCode::Delete,
            KeyCode::Enter,
            KeyCode::Tab,
            KeyCode::Char('6'),
        ];

        for code in unoffered {
            let answer = handle(
                &Event::Key(KeyEvent::new(code, KeyModifiers::NONE)),
                &mut state,
                Focus::Region,
            );
            assert!(matches!(answer, Reply::Ignored), "{code:?} was not ignored");
            assert_eq!(
                state.sub_mode(),
                Some(crate::diagram_state::SubMode::StrokeSelect)
            );
        }
    }

    #[test]
    fn unclaimed_global_shortcuts_in_stroke_select_are_ignored() {
        let mut state = a_state_over(A_BOX);
        state.select(Some(ShapeId::new(NonZeroU16::new(1).unwrap())));
        state.set_sub_mode(Some(crate::diagram_state::SubMode::StrokeSelect));

        let global_shortcuts = [
            (KeyCode::Char('z'), KeyModifiers::CONTROL),
            (KeyCode::Char('s'), KeyModifiers::CONTROL),
            (KeyCode::Char('q'), KeyModifiers::CONTROL),
            (KeyCode::Char('n'), KeyModifiers::CONTROL),
            (KeyCode::Char('o'), KeyModifiers::CONTROL),
        ];

        for (code, modifiers) in global_shortcuts {
            let answer = handle(
                &Event::Key(KeyEvent::new(code, modifiers)),
                &mut state,
                Focus::Region,
            );
            assert!(matches!(answer, Reply::Ignored), "{code:?} was not ignored");
        }
    }

    #[test]
    fn pressing_z_on_a_selected_figure_enters_order_mode() {
        for fixture in [A_BOX, A_LINE, A_CONNECTOR] {
            let mut state = a_state_over(fixture);
            state.select(Some(ShapeId::new(NonZeroU16::new(1).unwrap())));

            let answer = handle(
                &Event::Key(KeyEvent::new(KeyCode::Char('z'), KeyModifiers::NONE)),
                &mut state,
                Focus::Region,
            );
            assert!(matches!(answer, Reply::Repaint));
            assert_eq!(
                state.sub_mode(),
                Some(crate::diagram_state::SubMode::OrderMode)
            );
        }
    }

    #[test]
    fn pressing_z_in_idle_is_ignored() {
        let mut state = a_state_over(A_BOX);
        assert_eq!(state.selected(), None);

        let answer = handle(
            &Event::Key(KeyEvent::new(KeyCode::Char('z'), KeyModifiers::NONE)),
            &mut state,
            Focus::Region,
        );
        assert!(matches!(answer, Reply::Ignored));
        assert_eq!(state.sub_mode(), None);
    }

    #[test]
    fn page_up_in_order_mode_dispatches_forward() {
        let mut state = a_state_over(A_BOX);
        let id = ShapeId::new(NonZeroU16::new(1).unwrap());
        state.select(Some(id));
        state.set_sub_mode(Some(crate::diagram_state::SubMode::OrderMode));

        let answer = handle(
            &Event::Key(KeyEvent::new(KeyCode::PageUp, KeyModifiers::NONE)),
            &mut state,
            Focus::Region,
        );
        assert!(matches!(
            answer,
            Reply::Act(Action::Command(Command::Forward { id: got })) if got == id
        ));
        assert_eq!(
            state.sub_mode(),
            Some(crate::diagram_state::SubMode::OrderMode)
        );
    }

    #[test]
    fn page_down_in_order_mode_dispatches_backward() {
        let mut state = a_state_over(A_BOX);
        let id = ShapeId::new(NonZeroU16::new(1).unwrap());
        state.select(Some(id));
        state.set_sub_mode(Some(crate::diagram_state::SubMode::OrderMode));

        let answer = handle(
            &Event::Key(KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE)),
            &mut state,
            Focus::Region,
        );
        assert!(matches!(
            answer,
            Reply::Act(Action::Command(Command::Backward { id: got })) if got == id
        ));
        assert_eq!(
            state.sub_mode(),
            Some(crate::diagram_state::SubMode::OrderMode)
        );
    }

    #[test]
    fn home_in_order_mode_dispatches_to_front() {
        let mut state = a_state_over(A_BOX);
        let id = ShapeId::new(NonZeroU16::new(1).unwrap());
        state.select(Some(id));
        state.set_sub_mode(Some(crate::diagram_state::SubMode::OrderMode));

        let answer = handle(
            &Event::Key(KeyEvent::new(KeyCode::Home, KeyModifiers::NONE)),
            &mut state,
            Focus::Region,
        );
        assert!(matches!(
            answer,
            Reply::Act(Action::Command(Command::ToFront { id: got })) if got == id
        ));
        assert_eq!(
            state.sub_mode(),
            Some(crate::diagram_state::SubMode::OrderMode)
        );
    }

    #[test]
    fn end_in_order_mode_dispatches_to_back() {
        let mut state = a_state_over(A_BOX);
        let id = ShapeId::new(NonZeroU16::new(1).unwrap());
        state.select(Some(id));
        state.set_sub_mode(Some(crate::diagram_state::SubMode::OrderMode));

        let answer = handle(
            &Event::Key(KeyEvent::new(KeyCode::End, KeyModifiers::NONE)),
            &mut state,
            Focus::Region,
        );
        assert!(matches!(
            answer,
            Reply::Act(Action::Command(Command::ToBack { id: got })) if got == id
        ));
        assert_eq!(
            state.sub_mode(),
            Some(crate::diagram_state::SubMode::OrderMode)
        );
    }

    #[test]
    fn escape_in_order_mode_leaves_the_sub_mode_and_keeps_the_selection() {
        let mut state = a_state_over(A_BOX);
        let id = ShapeId::new(NonZeroU16::new(1).unwrap());
        state.select(Some(id));
        state.set_sub_mode(Some(crate::diagram_state::SubMode::OrderMode));

        let answer = handle(
            &Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)),
            &mut state,
            Focus::Region,
        );
        assert!(matches!(answer, Reply::Repaint));
        assert_eq!(state.sub_mode(), None);
        assert_eq!(state.selected(), Some(id));
    }

    #[test]
    fn unoffered_keys_in_order_mode_are_ignored() {
        let mut state = a_state_over(A_BOX);
        let id = ShapeId::new(NonZeroU16::new(1).unwrap());
        state.select(Some(id));
        state.set_sub_mode(Some(crate::diagram_state::SubMode::OrderMode));

        let unoffered = [
            KeyCode::Right,
            KeyCode::Left,
            KeyCode::Delete,
            KeyCode::Enter,
            KeyCode::Tab,
            KeyCode::Char('s'),
            KeyCode::Char('z'),
            KeyCode::Char('6'),
            KeyCode::F(1),
        ];

        for code in unoffered {
            let answer = handle(
                &Event::Key(KeyEvent::new(code, KeyModifiers::NONE)),
                &mut state,
                Focus::Region,
            );
            assert!(matches!(answer, Reply::Ignored), "{code:?} was not ignored");
            assert_eq!(
                state.sub_mode(),
                Some(crate::diagram_state::SubMode::OrderMode)
            );
        }
    }

    #[test]
    fn tab_and_shift_tab_cycle_selection_in_drawing_order_and_wrap() {
        const THREE_SHAPES: &str = r#"{
            "next_id": 4,
            "shapes": [
                { "kind": "box", "id": 1, "at": { "x": 0, "y": 0 }, "size": { "width": 10, "height": 3 }, "stroke": "light" },
                { "kind": "box", "id": 2, "at": { "x": 16, "y": 0 }, "size": { "width": 10, "height": 3 }, "stroke": "light" },
                { "kind": "connector", "id": 3,
                  "from": { "at": { "kind": "reference", "shape": 1, "anchor": "right" }, "terminal": { "kind": "arm" } },
                  "to": { "at": { "kind": "reference", "shape": 2, "anchor": "left" }, "terminal": { "kind": "symbol", "style": "solid" } },
                  "stroke": "light" }
            ]
        }"#;
        let mut state = a_state_over(THREE_SHAPES);
        let id1 = ShapeId::new(NonZeroU16::new(1).unwrap());
        let id2 = ShapeId::new(NonZeroU16::new(2).unwrap());
        let id3 = ShapeId::new(NonZeroU16::new(3).unwrap());

        let tab = Event::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        let back_tab = Event::Key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT));

        assert!(matches!(
            handle(&tab, &mut state, Focus::Region),
            Reply::Repaint
        ));
        assert_eq!(state.selected(), Some(id1));

        assert!(matches!(
            handle(&tab, &mut state, Focus::Region),
            Reply::Repaint
        ));
        assert_eq!(state.selected(), Some(id2));

        assert!(matches!(
            handle(&tab, &mut state, Focus::Region),
            Reply::Repaint
        ));
        assert_eq!(state.selected(), Some(id3));

        assert!(matches!(
            handle(&tab, &mut state, Focus::Region),
            Reply::Repaint
        ));
        assert_eq!(state.selected(), Some(id1));

        assert!(matches!(
            handle(&back_tab, &mut state, Focus::Region),
            Reply::Repaint
        ));
        assert_eq!(state.selected(), Some(id3));

        assert!(matches!(
            handle(&back_tab, &mut state, Focus::Region),
            Reply::Repaint
        ));
        assert_eq!(state.selected(), Some(id2));

        state.select(None);
        assert!(matches!(
            handle(&back_tab, &mut state, Focus::Region),
            Reply::Repaint
        ));
        assert_eq!(state.selected(), Some(id3));
        assert!(!state.can_undo());
    }

    #[test]
    fn tab_and_shift_tab_on_empty_diagram_or_active_sub_mode_are_ignored() {
        const EMPTY: &str = r#"{ "next_id": 1, "shapes": [] }"#;
        let mut empty = a_state_over(EMPTY);
        let tab = Event::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        let back_tab = Event::Key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT));

        assert!(matches!(
            handle(&tab, &mut empty, Focus::Region),
            Reply::Ignored
        ));
        assert!(matches!(
            handle(&back_tab, &mut empty, Focus::Region),
            Reply::Ignored
        ));
        assert_eq!(empty.selected(), None);

        let mut state = a_state_over(A_CONNECTOR);
        let id1 = ShapeId::new(NonZeroU16::new(1).unwrap());
        let sub_modes = [
            crate::diagram_state::SubMode::StrokeSelect,
            crate::diagram_state::SubMode::OrderMode,
            crate::diagram_state::SubMode::Endpoint(crate::diagram_state::End::From),
            crate::diagram_state::SubMode::Endpoint(crate::diagram_state::End::To),
            crate::diagram_state::SubMode::TerminalSelect(crate::diagram_state::End::From),
            crate::diagram_state::SubMode::LeavingSelect(crate::diagram_state::End::From),
        ];

        for mode in sub_modes {
            state.select(Some(id1));
            state.set_sub_mode(Some(mode));
            assert!(matches!(
                handle(&tab, &mut state, Focus::Region),
                Reply::Ignored
            ));
            assert!(matches!(
                handle(&back_tab, &mut state, Focus::Region),
                Reply::Ignored
            ));
            assert_eq!(state.selected(), Some(id1));
            assert_eq!(state.sub_mode(), Some(mode));
        }
    }

    #[test]
    fn tab_on_single_selected_shape_is_consumed_without_history_step() {
        let mut state = a_state_over(A_BOX);
        let id1 = ShapeId::new(NonZeroU16::new(1).unwrap());
        state.select(Some(id1));

        let tab = Event::Key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        let back_tab = Event::Key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT));

        assert!(matches!(
            handle(&tab, &mut state, Focus::Region),
            Reply::Consumed
        ));
        assert_eq!(state.selected(), Some(id1));
        assert!(!state.can_undo());

        assert!(matches!(
            handle(&back_tab, &mut state, Focus::Region),
            Reply::Consumed
        ));
        assert_eq!(state.selected(), Some(id1));
        assert!(!state.can_undo());
    }

    #[test]
    fn guardian_offer_equals_acceptance_across_idle_selected_and_sub_modes() {
        const EMPTY: &str = r#"{ "next_id": 1, "shapes": [] }"#;
        assert_offer_matches_acceptance(EMPTY, None, None);
        assert_offer_matches_acceptance(A_BOX, None, None);
        assert_offer_matches_acceptance(A_BOX, Some(1), None);
        assert_offer_matches_acceptance(A_LINE, Some(1), None);
        assert_offer_matches_acceptance(A_VERTICAL_LINE, Some(1), None);
        assert_offer_matches_acceptance(A_CONNECTOR, Some(1), None);
        assert_offer_matches_acceptance(
            A_BOX,
            Some(1),
            Some(crate::diagram_state::SubMode::StrokeSelect),
        );
        assert_offer_matches_acceptance(
            A_BOX,
            Some(1),
            Some(crate::diagram_state::SubMode::OrderMode),
        );
        assert_offer_matches_acceptance(
            A_CONNECTOR,
            Some(1),
            Some(crate::diagram_state::SubMode::Endpoint(
                crate::diagram_state::End::From,
            )),
        );
        assert_offer_matches_acceptance(
            A_CONNECTOR,
            Some(1),
            Some(crate::diagram_state::SubMode::Endpoint(
                crate::diagram_state::End::To,
            )),
        );
        assert_offer_matches_acceptance(
            AN_ATTACHED_CONNECTOR,
            Some(3),
            Some(crate::diagram_state::SubMode::Endpoint(
                crate::diagram_state::End::From,
            )),
        );
        assert_offer_matches_acceptance(
            AN_ATTACHED_CONNECTOR,
            Some(3),
            Some(crate::diagram_state::SubMode::Endpoint(
                crate::diagram_state::End::To,
            )),
        );
        assert_offer_matches_acceptance(
            A_CONNECTOR,
            Some(1),
            Some(crate::diagram_state::SubMode::TerminalSelect(
                crate::diagram_state::End::From,
            )),
        );
        assert_offer_matches_acceptance(
            A_CONNECTOR,
            Some(1),
            Some(crate::diagram_state::SubMode::TerminalSelect(
                crate::diagram_state::End::To,
            )),
        );
        assert_offer_matches_acceptance(
            A_CONNECTOR,
            Some(1),
            Some(crate::diagram_state::SubMode::LeavingSelect(
                crate::diagram_state::End::From,
            )),
        );
        assert_offer_matches_acceptance(
            A_CONNECTOR,
            Some(1),
            Some(crate::diagram_state::SubMode::LeavingSelect(
                crate::diagram_state::End::To,
            )),
        );
    }

    #[test]
    fn ctrl_d_d_and_0_are_tested_in_guardian_and_ignored_where_they_do_not_belong() {
        let universe = crate::context_table::all_offered_samples();
        assert!(universe.contains(&(KeyCode::Char('d'), KeyModifiers::CONTROL)));
        assert!(universe.contains(&(KeyCode::Char('d'), KeyModifiers::NONE)));
        assert!(universe.contains(&(KeyCode::Char('0'), KeyModifiers::NONE)));

        let ctrl_d = Event::Key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL));

        // In IDLE, neither 'Ctrl+D', 'd' nor '0' is offered, so all are ignored.
        let mut idle_state = a_state_over(A_BOX);
        assert!(matches!(
            handle(&ctrl_d, &mut idle_state, Focus::Region),
            Reply::Ignored
        ));
        assert!(matches!(
            handle(&key(KeyCode::Char('d')), &mut idle_state, Focus::Region),
            Reply::Ignored
        ));
        assert!(matches!(
            handle(&key(KeyCode::Char('0')), &mut idle_state, Focus::Region),
            Reply::Ignored
        ));

        // For a selected box, 'Ctrl+D' is offered (Duplicate) while bare 'd' and '0' are ignored.
        let mut box_state = a_state_over(A_BOX);
        box_state.select(Some(ShapeId::new(NonZeroU16::new(1).unwrap())));
        assert!(matches!(
            handle(&ctrl_d, &mut box_state, Focus::Region),
            Reply::Act(Action::Duplicate)
        ));
        assert!(matches!(
            handle(&key(KeyCode::Char('d')), &mut box_state, Focus::Region),
            Reply::Ignored
        ));
        assert!(matches!(
            handle(&key(KeyCode::Char('0')), &mut box_state, Focus::Region),
            Reply::Ignored
        ));

        // In StrokeSelect and OrderMode sub-modes, 'Ctrl+D' and 'd' are not offered and are ignored.
        box_state.set_sub_mode(Some(SubMode::StrokeSelect));
        assert!(matches!(
            handle(&ctrl_d, &mut box_state, Focus::Region),
            Reply::Ignored
        ));
        assert!(matches!(
            handle(&key(KeyCode::Char('d')), &mut box_state, Focus::Region),
            Reply::Ignored
        ));
        box_state.set_sub_mode(Some(SubMode::OrderMode));
        assert!(matches!(
            handle(&ctrl_d, &mut box_state, Focus::Region),
            Reply::Ignored
        ));
        assert!(matches!(
            handle(&key(KeyCode::Char('d')), &mut box_state, Focus::Region),
            Reply::Ignored
        ));

        // On detached connector endpoint, 'd' is offered (leaving select), 'Ctrl+D' and '0' are ignored.
        let mut detached_state = a_state_over(A_CONNECTOR);
        detached_state.select(Some(ShapeId::new(NonZeroU16::new(1).unwrap())));
        detached_state.set_sub_mode(Some(SubMode::Endpoint(End::From)));
        assert!(!matches!(
            handle(&key(KeyCode::Char('d')), &mut detached_state, Focus::Region),
            Reply::Ignored
        ));
        assert!(matches!(
            handle(&ctrl_d, &mut detached_state, Focus::Region),
            Reply::Ignored
        ));
        assert!(matches!(
            handle(&key(KeyCode::Char('0')), &mut detached_state, Focus::Region),
            Reply::Ignored
        ));

        // On attached connector endpoint, '0' is offered (detach), 'Ctrl+D' and 'd' are ignored.
        let mut attached_state = a_state_over(AN_ATTACHED_CONNECTOR);
        attached_state.select(Some(ShapeId::new(NonZeroU16::new(3).unwrap())));
        attached_state.set_sub_mode(Some(SubMode::Endpoint(End::From)));
        assert!(matches!(
            handle(&ctrl_d, &mut attached_state, Focus::Region),
            Reply::Ignored
        ));
        assert!(matches!(
            handle(&key(KeyCode::Char('d')), &mut attached_state, Focus::Region),
            Reply::Ignored
        ));
        assert!(!matches!(
            handle(&key(KeyCode::Char('0')), &mut attached_state, Focus::Region),
            Reply::Ignored
        ));
    }

    #[test]
    fn pressing_b_l_c_in_idle_creates_shapes_selects_and_repaints() {
        use monospace_diagram::Shape;

        const EMPTY: &str = r#"{ "next_id": 1, "shapes": [] }"#;
        let mut state = a_state_over(EMPTY);
        let b = Event::Key(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::NONE));
        let l = Event::Key(KeyEvent::new(KeyCode::Char('l'), KeyModifiers::NONE));
        let c = Event::Key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE));
        let esc = Event::Key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));

        assert!(matches!(
            handle(&b, &mut state, Focus::Region),
            Reply::Repaint
        ));
        let box_id = state.selected().expect("shape selected after b");
        assert!(matches!(state.selected_shape(), Some(Shape::Box { .. })));
        assert_eq!(state.sub_mode(), None);

        // Deselect back to IDLE
        assert!(matches!(
            handle(&esc, &mut state, Focus::Region),
            Reply::Repaint
        ));
        assert_eq!(state.selected(), None);

        assert!(matches!(
            handle(&l, &mut state, Focus::Region),
            Reply::Repaint
        ));
        let line_id = state.selected().expect("shape selected after l");
        assert_ne!(line_id, box_id);
        assert!(matches!(state.selected_shape(), Some(Shape::Line { .. })));
        assert_eq!(state.sub_mode(), None);

        // Deselect back to IDLE
        assert!(matches!(
            handle(&esc, &mut state, Focus::Region),
            Reply::Repaint
        ));
        assert_eq!(state.selected(), None);

        assert!(matches!(
            handle(&c, &mut state, Focus::Region),
            Reply::Repaint
        ));
        let conn_id = state.selected().expect("shape selected after c");
        assert_ne!(conn_id, line_id);
        assert!(matches!(
            state.selected_shape(),
            Some(Shape::Connector { .. })
        ));
        assert_eq!(state.sub_mode(), None);
    }

    #[test]
    fn pressing_b_l_c_while_shape_is_selected_is_ignored() {
        let mut state = a_state_over(A_BOX);
        let id1 = ShapeId::new(NonZeroU16::new(1).unwrap());
        state.select(Some(id1));

        let b = Event::Key(KeyEvent::new(KeyCode::Char('b'), KeyModifiers::NONE));
        let l = Event::Key(KeyEvent::new(KeyCode::Char('l'), KeyModifiers::NONE));
        let c = Event::Key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE));

        assert!(matches!(
            handle(&b, &mut state, Focus::Region),
            Reply::Ignored
        ));
        assert!(matches!(
            handle(&l, &mut state, Focus::Region),
            Reply::Ignored
        ));
        assert!(matches!(
            handle(&c, &mut state, Focus::Region),
            Reply::Ignored
        ));
        assert_eq!(state.selected(), Some(id1));
        assert_eq!(state.session().diagram().shape_count(), 1);
    }

    #[test]
    fn key_acceptance_matches_contextual_bar_in_idle_on_empty_diagram() {
        const EMPTY: &str = r#"{ "next_id": 1, "shapes": [] }"#;
        assert_offer_matches_acceptance(EMPTY, None, None);
    }

    #[test]
    fn clicking_a_shape_when_pick_is_offered_selects_it() {
        let mut state = a_state_over(A_BOX);
        let bar = crate::status::command_line(&state);
        assert!(bar.contains("[Click] Pick"));
        assert!(state.selected().is_none());

        let _ = paint(&mut state);
        let at = screen(2, 1);
        let reply = handle(&click(at.x, at.y), &mut state, Focus::Region);

        assert!(matches!(reply, Reply::Repaint));
        assert_eq!(
            state.selected(),
            Some(ShapeId::new(NonZeroU16::new(1).unwrap()))
        );
        assert!(!crate::status::command_line(&state).contains("[Click] Pick"));
    }

    /// A description with two boxes and a detached connector.
    const TWO_BOXES_AND_A_CONNECTOR: &str = r#"{
        "next_id": 4,
        "shapes": [
            { "kind": "box", "id": 1, "at": { "x": 0, "y": 0 },
              "size": { "width": 4, "height": 3 }, "stroke": "light" },
            { "kind": "box", "id": 2, "at": { "x": 8, "y": 0 },
              "size": { "width": 4, "height": 3 }, "stroke": "light" },
            { "kind": "connector", "id": 3,
              "from": { "at": { "kind": "point", "x": 0, "y": 5 },
                        "leaving": "right", "terminal": { "kind": "arm" } },
              "to": { "at": { "kind": "point", "x": 6, "y": 5 },
                      "leaving": "left", "terminal": { "kind": "arm" } },
              "stroke": "light" }
        ]
    }"#;

    /// A description with a detached connector and a box candidate for attaching.
    const A_CONNECTOR_AND_A_BOX: &str = r#"{
        "next_id": 3,
        "shapes": [
            { "kind": "connector", "id": 1,
              "from": { "at": { "kind": "point", "x": 2, "y": 1 },
                        "leaving": "right", "terminal": { "kind": "arm" } },
              "to": { "at": { "kind": "point", "x": 10, "y": 1 },
                      "leaving": "left", "terminal": { "kind": "arm" } },
              "stroke": "light" },
            { "kind": "box", "id": 2, "at": { "x": 10, "y": 3 },
              "size": { "width": 4, "height": 3 }, "stroke": "light" }
        ]
    }"#;

    #[test]
    fn clicking_a_candidate_in_attach_select_focuses_it_without_attaching() {
        let mut state = a_state_over(TWO_BOXES_AND_A_CONNECTOR);
        let id1 = ShapeId::new(NonZeroU16::new(1).unwrap());
        let id2 = ShapeId::new(NonZeroU16::new(2).unwrap());
        let id3 = ShapeId::new(NonZeroU16::new(3).unwrap());

        state.select(Some(id3));
        state.set_sub_mode(Some(SubMode::AttachSelect {
            end: End::From,
            target: id1,
        }));
        let _ = paint(&mut state);

        let at = screen(8, 0);
        let reply = handle(&click(at.x, at.y), &mut state, Focus::Region);

        assert!(matches!(reply, Reply::Repaint));
        assert_eq!(
            state.sub_mode(),
            Some(SubMode::AttachSelect {
                end: End::From,
                target: id2,
            })
        );
        assert_eq!(state.selected(), Some(id3));
        assert!(matches!(
            state.selected_shape(),
            Some(monospace_diagram::Shape::Connector {
                from: monospace_diagram::Endpoint {
                    at: monospace_diagram::EndpointAt::Absolute { .. },
                    ..
                },
                ..
            })
        ));
    }

    #[test]
    fn clicking_the_same_target_is_consumed_without_a_repaint() {
        let mut state = a_state_over(TWO_BOXES_AND_A_CONNECTOR);
        let id2 = ShapeId::new(NonZeroU16::new(2).unwrap());
        let id3 = ShapeId::new(NonZeroU16::new(3).unwrap());

        state.select(Some(id3));
        state.set_sub_mode(Some(SubMode::AttachSelect {
            end: End::From,
            target: id2,
        }));
        let _ = paint(&mut state);

        let at = screen(8, 0);
        let reply = handle(&click(at.x, at.y), &mut state, Focus::Region);

        assert!(matches!(reply, Reply::Consumed));
        assert_eq!(
            state.sub_mode(),
            Some(SubMode::AttachSelect {
                end: End::From,
                target: id2,
            })
        );
        assert_eq!(state.selected(), Some(id3));
    }

    #[test]
    fn clicking_a_connector_or_empty_cell_in_attach_select_leaves_the_focus_unchanged() {
        let mut state = a_state_over(TWO_BOXES_AND_A_CONNECTOR);
        let id2 = ShapeId::new(NonZeroU16::new(2).unwrap());
        let id3 = ShapeId::new(NonZeroU16::new(3).unwrap());

        state.select(Some(id3));
        state.set_sub_mode(Some(SubMode::AttachSelect {
            end: End::From,
            target: id2,
        }));
        let _ = paint(&mut state);

        let at_conn = screen(0, 5);
        let reply_conn = handle(&click(at_conn.x, at_conn.y), &mut state, Focus::Region);
        assert!(matches!(reply_conn, Reply::Consumed));
        assert_eq!(
            state.sub_mode(),
            Some(SubMode::AttachSelect {
                end: End::From,
                target: id2,
            })
        );
        assert_eq!(state.selected(), Some(id3));

        let at_empty = screen(15, 5);
        let reply_empty = handle(&click(at_empty.x, at_empty.y), &mut state, Focus::Region);
        assert!(matches!(reply_empty, Reply::Consumed));
        assert_eq!(
            state.sub_mode(),
            Some(SubMode::AttachSelect {
                end: End::From,
                target: id2,
            })
        );
        assert_eq!(state.selected(), Some(id3));
    }

    #[test]
    fn clicking_outside_the_interior_in_attach_select_is_ignored() {
        let mut state = a_state_over(TWO_BOXES_AND_A_CONNECTOR);
        let id2 = ShapeId::new(NonZeroU16::new(2).unwrap());
        let id3 = ShapeId::new(NonZeroU16::new(3).unwrap());

        state.select(Some(id3));
        state.set_sub_mode(Some(SubMode::AttachSelect {
            end: End::From,
            target: id2,
        }));
        let _ = paint(&mut state);

        let reply_border = handle(&click(0, 0), &mut state, Focus::Region);
        assert!(matches!(reply_border, Reply::Ignored));
        assert_eq!(
            state.sub_mode(),
            Some(SubMode::AttachSelect {
                end: End::From,
                target: id2,
            })
        );
        assert_eq!(state.selected(), Some(id3));

        let reply_outside = handle(&click(25, 25), &mut state, Focus::Region);
        assert!(matches!(reply_outside, Reply::Ignored));
        assert_eq!(
            state.sub_mode(),
            Some(SubMode::AttachSelect {
                end: End::From,
                target: id2,
            })
        );
        assert_eq!(state.selected(), Some(id3));
    }

    /// **A plain click on a figure selects exactly that figure** (rule 1 of #378): the set of two
    /// becomes the one under the pointer.
    #[test]
    fn a_plain_click_selects_only_the_figure_under_the_pointer() {
        let mut state = a_state_over(TWO_BOXES);
        let _ = paint(&mut state);
        handle(&control_click(1, 1), &mut state, Focus::Region);
        handle(&control_click(9, 1), &mut state, Focus::Region);
        assert_eq!(state.selected_ids(), vec![shape_id(1), shape_id(2)]);

        let reply = handle(&click(1, 1), &mut state, Focus::Region);

        assert!(matches!(reply, Reply::Repaint));
        assert_eq!(state.selected_ids(), vec![shape_id(1)]);
        assert_eq!(state.selected(), Some(shape_id(1)));
    }

    /// **A plain click on a cell nobody owns clears every member** (rule 2 of #378).
    #[test]
    fn a_plain_click_on_an_unowned_cell_clears_every_member() {
        let mut state = a_state_over(TWO_BOXES);
        let _ = paint(&mut state);
        handle(&control_click(1, 1), &mut state, Focus::Region);
        handle(&control_click(9, 1), &mut state, Focus::Region);

        let reply = handle(&click(6, 1), &mut state, Focus::Region);

        assert!(matches!(reply, Reply::Repaint));
        assert_eq!(state.selected_ids(), Vec::new());
    }

    /// **`Ctrl` plus a click on a figure adds it to the set** (rule 3 of #378).
    #[test]
    fn control_click_adds_a_figure_to_the_set() {
        let mut state = a_state_over(TWO_BOXES);
        let _ = paint(&mut state);
        handle(&click(1, 1), &mut state, Focus::Region);

        let reply = handle(&control_click(9, 1), &mut state, Focus::Region);

        assert!(matches!(reply, Reply::Repaint));
        assert_eq!(state.selected_ids(), vec![shape_id(1), shape_id(2)]);
        assert_eq!(state.selected(), None);
    }

    /// **`Ctrl` plus a click on a member takes it out and leaves the rest** (rule 3 of #378).
    #[test]
    fn control_click_removes_a_member() {
        let mut state = a_state_over(TWO_BOXES);
        let _ = paint(&mut state);
        handle(&control_click(1, 1), &mut state, Focus::Region);
        handle(&control_click(9, 1), &mut state, Focus::Region);

        let reply = handle(&control_click(1, 1), &mut state, Focus::Region);

        assert!(matches!(reply, Reply::Repaint));
        assert_eq!(state.selected_ids(), vec![shape_id(2)]);
        assert_eq!(
            state.selected(),
            Some(shape_id(2)),
            "one member left is one selection"
        );
    }

    /// **`Ctrl` plus a click that removes the last member leaves nothing selected** (rule 3 of
    /// #378).
    #[test]
    fn control_click_that_removes_the_last_member_clears_the_selection() {
        let mut state = a_state_over(TWO_BOXES);
        let _ = paint(&mut state);
        handle(&click(1, 1), &mut state, Focus::Region);

        let reply = handle(&control_click(1, 1), &mut state, Focus::Region);

        assert!(matches!(reply, Reply::Repaint));
        assert_eq!(state.selected_ids(), Vec::new());
        assert_eq!(state.selected(), None);
    }

    /// **A toggle ends an active sub-mode** (rule 3 of #378): the sub-mode belonged to the figure
    /// whose membership changed.
    #[test]
    fn control_click_ends_an_active_sub_mode() {
        let mut state = a_state_over(TWO_BOXES);
        let _ = paint(&mut state);
        handle(&click(1, 1), &mut state, Focus::Region);
        assert!(matches!(
            handle(&key(KeyCode::Char('s')), &mut state, Focus::Region),
            Reply::Repaint
        ));
        assert_eq!(state.sub_mode(), Some(SubMode::StrokeSelect));

        handle(&control_click(9, 1), &mut state, Focus::Region);

        assert_eq!(state.sub_mode(), None);
        assert_eq!(state.selected_ids(), vec![shape_id(1), shape_id(2)]);
    }

    /// **`Ctrl` plus a click on a cell nobody owns changes nothing** (rule 4 of #378).
    #[test]
    fn control_click_on_an_unowned_cell_changes_nothing() {
        let mut state = a_state_over(TWO_BOXES);
        let _ = paint(&mut state);
        handle(&control_click(1, 1), &mut state, Focus::Region);
        handle(&control_click(9, 1), &mut state, Focus::Region);

        let reply = handle(&control_click(6, 1), &mut state, Focus::Region);

        assert!(
            matches!(reply, Reply::Consumed),
            "an untouched set owed a frame"
        );
        assert_eq!(state.selected_ids(), vec![shape_id(1), shape_id(2)]);
    }

    /// **A press without `Ctrl` is a plain click whatever else it carries** (rule 5 of #378).
    #[test]
    fn shift_click_is_a_plain_click() {
        let mut state = a_state_over(TWO_BOXES);
        let _ = paint(&mut state);
        handle(&click(1, 1), &mut state, Focus::Region);
        handle(&control_click(9, 1), &mut state, Focus::Region);

        let reply = handle(&shift_click(9, 1), &mut state, Focus::Region);

        assert!(matches!(reply, Reply::Repaint));
        assert_eq!(state.selected_ids(), vec![shape_id(2)]);
    }

    /// **With exactly one member `Tab` and `Shift+Tab` still replace the selection** (rule 6 of
    /// #378): a one-member set is today's single selection.
    #[test]
    fn tab_and_shift_tab_still_replace_a_single_selection() {
        let mut state = a_state_over(TWO_BOXES);
        let _ = paint(&mut state);
        handle(&click(1, 1), &mut state, Focus::Region);

        let reply = handle(&key(KeyCode::Tab), &mut state, Focus::Region);
        assert!(matches!(reply, Reply::Repaint));
        assert_eq!(state.selected_ids(), vec![shape_id(2)]);

        let back_tab = Event::Key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT));
        let reply = handle(&back_tab, &mut state, Focus::Region);
        assert!(matches!(reply, Reply::Repaint));
        assert_eq!(state.selected_ids(), vec![shape_id(1)]);
    }

    /// **With more than one member `Tab` and `Shift+Tab` replace the set from the ends**:
    /// because `selected()` answers `None` for a set of several, cycling treats it like `IDLE` —
    /// `Tab` selects the back-most figure and `Shift+Tab` selects the front-most, recording no
    /// history step.
    #[test]
    fn tab_and_shift_tab_replace_a_multi_selection() {
        const THREE_BOXES: &str = r#"{
            "next_id": 4,
            "shapes": [
                { "kind": "box", "id": 1, "at": { "x": 0, "y": 0 }, "size": { "width": 3, "height": 3 }, "stroke": "light" },
                { "kind": "box", "id": 2, "at": { "x": 5, "y": 0 }, "size": { "width": 3, "height": 3 }, "stroke": "light" },
                { "kind": "box", "id": 3, "at": { "x": 10, "y": 0 }, "size": { "width": 3, "height": 3 }, "stroke": "light" }
            ]
        }"#;

        let mut state = a_state_over(THREE_BOXES);
        let _ = paint(&mut state);
        handle(&click(1, 1), &mut state, Focus::Region);
        handle(&control_click(6, 1), &mut state, Focus::Region);
        let steps_before = state.can_undo();

        assert!(matches!(
            handle(&key(KeyCode::Tab), &mut state, Focus::Region),
            Reply::Repaint
        ));
        assert_eq!(state.selected_ids(), vec![shape_id(1)]);
        assert_eq!(state.can_undo(), steps_before);

        handle(&control_click(6, 1), &mut state, Focus::Region);
        assert_eq!(state.selected_ids(), vec![shape_id(1), shape_id(2)]);

        let back_tab = Event::Key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT));
        assert!(matches!(
            handle(&back_tab, &mut state, Focus::Region),
            Reply::Repaint
        ));
        assert_eq!(state.selected_ids(), vec![shape_id(3)]);
        assert_eq!(state.can_undo(), steps_before);
    }

    /// **With more than one member every single-figure editing key is ignored**: `Space` and the
    /// single-figure actions neither act on the set nor enter a sub-mode.
    #[test]
    fn space_and_single_figure_keys_are_ignored_while_a_set_exists() {
        let mut state = a_state_over(TWO_BOXES);
        let _ = paint(&mut state);
        handle(&click(1, 1), &mut state, Focus::Region);
        handle(&control_click(9, 1), &mut state, Focus::Region);

        let ignored = [
            key(KeyCode::Char(' ')),
            key(KeyCode::Char('s')),
            key(KeyCode::Char('z')),
            Event::Key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL)),
            key(KeyCode::Enter),
            key(KeyCode::Char('r')),
            key(KeyCode::Char('x')),
            key(KeyCode::Char('1')),
            key(KeyCode::Char('2')),
            key(KeyCode::Delete),
            key(KeyCode::Backspace),
            key(KeyCode::Left),
            key(KeyCode::Up),
            Event::Key(KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT)),
        ];

        for event in ignored {
            assert!(
                matches!(handle(&event, &mut state, Focus::Region), Reply::Ignored),
                "{event:?} was accepted while a set exists"
            );
            assert_eq!(state.selected_ids(), vec![shape_id(1), shape_id(2)]);
            assert_eq!(state.sub_mode(), None, "{event:?} entered a sub-mode");
        }
    }

    /// **`Esc` clears the whole set and records no step** (rule 8 of #378).
    #[test]
    fn escape_clears_the_whole_set_and_records_no_step() {
        let mut state = a_state_over(TWO_BOXES);
        let _ = paint(&mut state);
        handle(&click(1, 1), &mut state, Focus::Region);
        handle(&control_click(9, 1), &mut state, Focus::Region);
        let steps_before = state.can_undo();

        let reply = handle(&key(KeyCode::Esc), &mut state, Focus::Region);

        assert!(matches!(reply, Reply::Repaint));
        assert_eq!(state.selected_ids(), Vec::new());
        assert_eq!(
            state.can_undo(),
            steps_before,
            "clearing the set recorded a step"
        );
    }

    /// **A sub-mode cannot be entered with more than one member** (rule 12 of #378): every key
    /// that opens one is not offered, so none of them changes the sub-mode.
    #[test]
    fn a_sub_mode_cannot_be_entered_with_more_than_one_member() {
        let mut state = a_state_over(TWO_BOXES);
        let _ = paint(&mut state);
        handle(&click(1, 1), &mut state, Focus::Region);
        handle(&control_click(9, 1), &mut state, Focus::Region);

        for (code, modifiers) in [
            (KeyCode::Char('s'), KeyModifiers::NONE),
            (KeyCode::Char('z'), KeyModifiers::NONE),
            (KeyCode::Char('1'), KeyModifiers::NONE),
            (KeyCode::Char('2'), KeyModifiers::NONE),
            (KeyCode::Char('x'), KeyModifiers::NONE),
            (KeyCode::Enter, KeyModifiers::NONE),
            (KeyCode::Char('f'), KeyModifiers::NONE),
        ] {
            let event = Event::Key(KeyEvent::new(code, modifiers));
            assert!(
                matches!(handle(&event, &mut state, Focus::Region), Reply::Ignored),
                "{code:?} was accepted while a set exists"
            );
            assert_eq!(state.sub_mode(), None, "{code:?} entered a sub-mode");
        }
    }

    /// **Every member is inverted and no figure is underlined** (rule 13 of #378).
    #[test]
    fn every_member_is_inverted_and_no_figure_is_underlined() {
        use ratatui_core::style::Modifier;

        let mut state = a_state_over(TWO_BOXES);
        let _ = paint(&mut state);
        handle(&click(1, 1), &mut state, Focus::Region);
        handle(&control_click(9, 1), &mut state, Focus::Region);
        let buffer = paint(&mut state);

        for (column, row) in [(1, 1), (9, 1)] {
            let modifier = buffer[(column, row)].style().add_modifier;
            assert!(
                modifier.contains(Modifier::REVERSED),
                "the member at ({column}, {row}) is not inverted"
            );
            assert!(
                !modifier.contains(Modifier::UNDERLINED),
                "the member at ({column}, {row}) is underlined"
            );
        }

        assert!(
            !buffer[(7, 2)]
                .style()
                .add_modifier
                .contains(Modifier::REVERSED),
            "a cell nobody owns was inverted"
        );
    }

    /// **The bar offers `Tab`, `Shift+Tab` and `Esc` while a set exists and the keys the region
    /// accepts are exactly those**.
    #[test]
    fn key_acceptance_matches_contextual_bar_in_multi_selection() {
        assert_offer_matches_acceptance_with(TWO_BOXES, &[1, 2], None);
    }

    /// The identity `n` names.
    fn shape_id(n: u16) -> ShapeId {
        ShapeId::new(NonZeroU16::new(n).expect("a test identity is not zero"))
    }

    #[test]
    fn key_acceptance_matches_contextual_bar_in_attach_select() {
        assert_offer_matches_acceptance(
            A_CONNECTOR_AND_A_BOX,
            Some(1),
            Some(SubMode::AttachSelect {
                end: End::From,
                target: ShapeId::new(NonZeroU16::new(2).unwrap()),
            }),
        );
        assert_offer_matches_acceptance(
            A_CONNECTOR_AND_A_BOX,
            Some(1),
            Some(SubMode::AttachSelect {
                end: End::To,
                target: ShapeId::new(NonZeroU16::new(2).unwrap()),
            }),
        );
    }
}
