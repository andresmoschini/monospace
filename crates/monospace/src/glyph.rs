//! The custom terminal glyph dialog: a single-line input, inline validation, `Ok`, and `Cancel`.
//!
//! **The framework's frame and buttons, and the application's field.** `rat-widget`'s
//! `DialogFrame` draws the box, the two buttons and the row they sit in, and its `TextInput` is the
//! one field: the application says which endpoint the glyph belongs to and validates the entered
//! string inline with [`monospace_core::Glyph::new`].
//!
//! **The dialog consumes every event while it is up**: an event it does not use returns
//! [`Reply::Consumed`], so nothing behind the overlay is asked. `Cancel` and `Esc` close it and
//! answer [`Reply::Repaint`]. `Ok` and `Enter` validate the field inline: an empty or invalid
//! value keeps the dialog open and renders the error message below the input (cleared on the next
//! edit), while a valid single glyph closes the dialog and answers
//! `Reply::Act(Action::SetEndpointGlyph { id, end, glyph })`.

use monospace_core::{Glyph, ShapeId};
use monospace_diagram::End;
use rat_theme4::StyleName;
use rat_theme4::WidgetStyle;
use rat_theme4::theme::SalsaTheme;
use rat_widget::dialog_frame::{DialogFrame, DialogFrameState};
use rat_widget::event::{ButtonOutcome, HandleEvent, Outcome, Regular, TextOutcome};
use rat_widget::focus::{Focus, FocusBuilder, HasFocus};
use rat_widget::text::HasScreenCursor;
use rat_widget::text_input::{TextInput, TextInputState};
use ratatui_core::buffer::Buffer;
use ratatui_core::layout::{Constraint, Layout, Rect};
use ratatui_core::style::Style;
use ratatui_core::widgets::{StatefulWidget, Widget};
use ratatui_crossterm::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui_widgets::block::Block;
use ratatui_widgets::paragraph::Paragraph;

use crate::overlay::Overlay;
use crate::vocabulary::{Action, Reply};

/// The largest the dialog grows: wide enough for the inline error message, compact enough to sit
/// cleanly over an 80-column canvas.
const MAX_WIDTH: u16 = 44;

/// The largest the dialog grows, in rows (border, label, input, inline error row, and buttons).
const MAX_HEIGHT: u16 = 8;

/// The label above the field.
const LABEL: &str = "Custom glyph";

/// Inline validation message shown when the field does not hold a single valid [`Glyph`].
const INVALID_GLYPH_MESSAGE: &str = "Enter a single non-control glyph";

/// The state of the custom terminal glyph dialog: the target endpoint, typed input, inline error,
/// and frame.
#[derive(Debug)]
pub(crate) struct GlyphDialogState {
    /// The connector being edited.
    id: ShapeId,

    /// The endpoint being edited.
    end: End,

    /// The frame and its two buttons.
    frame: DialogFrameState,

    /// The raw glyph text being typed.
    input: TextInputState,

    /// Inline validation error shown after an invalid confirmation attempt, cleared on edit.
    error: Option<String>,
}

impl GlyphDialogState {
    /// The dialog over endpoint `end` of connector `id`, optionally seeded with its current glyph.
    ///
    /// When opened with an existing glyph, the text is selected via `select_all()` so typing
    /// immediately replaces it.
    pub(crate) fn new(id: ShapeId, end: End, current: Option<&Glyph>) -> Self {
        let mut state = Self {
            id,
            end,
            frame: DialogFrameState::default(),
            input: TextInputState::default(),
            error: None,
        };

        if let Some(glyph) = current {
            state.input.set_value(glyph.as_str());
            state.input.select_all();
        }
        state.input.focus.set(true);
        state.frame.ok.focus.set(false);
        state.frame.cancel.focus.set(false);
        state
    }

    /// The title drawn in the dialog border.
    fn title(&self) -> String {
        let end_label = match self.end {
            End::From => "1. From",
            End::To => "2. To",
        };
        format!("Terminal glyph ({end_label})")
    }

    /// The raw text currently in the field.
    pub(crate) fn value(&self) -> &str {
        self.input.text()
    }

    /// The active inline validation error, if any.
    #[cfg(test)]
    pub(crate) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// The selected text in the input field, for tests verifying `select_all()` on open.
    #[cfg(test)]
    pub(crate) fn selected_text(&self) -> &str {
        self.input.selected_text()
    }

    /// Where the terminal cursor goes, if the field is focused.
    pub(crate) fn screen_cursor(&self) -> Option<(u16, u16)> {
        if self.input.is_focused() {
            self.input.screen_cursor()
        } else {
            None
        }
    }

    /// The focus order: the field, then `Ok`, then `Cancel`.
    fn build_focus(&self) -> Focus {
        let mut builder = FocusBuilder::default();
        builder
            .widget(&self.input)
            .widget(&self.frame.ok)
            .widget(&self.frame.cancel);
        builder.build()
    }

    /// Sets the raw input text and clears any stale validation error, for tests that do not type
    /// key by key.
    #[cfg(test)]
    pub(crate) fn set_value(&mut self, value: &str) {
        self.input.set_value(value);
        self.error = None;
    }
}

/// Validates the input field inline; closes and emits [`Action::SetEndpointGlyph`] when valid, or
/// retains the dialog with an inline error message when invalid.
fn confirm(dialog: &mut Overlay<GlyphDialogState>) -> Reply {
    let Some(state) = dialog.get_mut() else {
        return Reply::Ignored;
    };

    if let Some(glyph) = Glyph::new(state.value()) {
        let id = state.id;
        let end = state.end;
        dialog.close();
        Reply::Act(Action::SetEndpointGlyph { id, end, glyph })
    } else {
        state.error = Some(INVALID_GLYPH_MESSAGE.to_owned());
        if !state.input.is_focused() {
            state.build_focus().focus(&state.input);
            state.input.move_to_line_end(false);
        }
        Reply::Repaint
    }
}

/// What an event means to the custom terminal glyph dialog.
pub(crate) fn handle(event: &Event, dialog: &mut Overlay<GlyphDialogState>) -> Reply {
    let Some(state) = dialog.get_mut() else {
        return Reply::Ignored;
    };

    let mut changed = false;

    if state.build_focus().handle(event, Regular) == Outcome::Changed {
        changed = true;
    }

    let before_value = state.value().to_owned();
    match state.input.handle(event, Regular) {
        TextOutcome::TextChanged => {
            state.error = None;
            changed = true;
        }
        TextOutcome::Changed => {
            if state.value() != before_value {
                state.error = None;
            }
            changed = true;
        }
        TextOutcome::Unchanged | TextOutcome::Continue => {}
    }

    if state.frame.cancel.handle(event, Regular) == ButtonOutcome::Pressed {
        dialog.close();
        return Reply::Repaint;
    }

    if state.frame.ok.handle(event, Regular) == ButtonOutcome::Pressed {
        return confirm(dialog);
    }

    if is_escape(event) {
        dialog.close();
        return Reply::Repaint;
    }

    if is_enter(event) {
        return confirm(dialog);
    }

    if changed {
        Reply::Repaint
    } else {
        Reply::Consumed
    }
}

/// Paints the dialog, centered in `area`, and says where the terminal's cursor goes.
pub(crate) fn draw(
    area: Rect,
    buf: &mut Buffer,
    dialog: &mut Overlay<GlyphDialogState>,
    theme: &SalsaTheme,
) -> Option<(u16, u16)> {
    let state = dialog.get_mut()?;

    let pop_up = area.centered(Constraint::Max(MAX_WIDTH), Constraint::Max(MAX_HEIGHT));

    DialogFrame::new()
        .block(Block::bordered().title(state.title()))
        .styles(crate::dialog_style::style(theme))
        .left(Constraint::Length(2))
        .right(Constraint::Length(2))
        .top(Constraint::Length(0))
        .bottom(Constraint::Length(0))
        .render(pop_up, buf, &mut state.frame);

    let content = state.frame.widget_area;
    let [label, input, error_row] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(content);

    Paragraph::new(LABEL).render(label, buf);

    TextInput::new()
        .styles(theme.style(WidgetStyle::TEXT))
        .render(input, buf, &mut state.input);

    if let Some(error) = &state.error {
        let error_style: Style = theme.style(Style::INVALID);
        Paragraph::new(error.as_str())
            .style(error_style)
            .render(error_row, buf);
    }

    state.screen_cursor()
}

fn is_escape(event: &Event) -> bool {
    matches!(
        event,
        Event::Key(KeyEvent {
            code: KeyCode::Esc,
            kind: KeyEventKind::Press,
            ..
        })
    )
}

fn is_enter(event: &Event) -> bool {
    matches!(
        event,
        Event::Key(KeyEvent {
            code: KeyCode::Enter,
            kind: KeyEventKind::Press,
            modifiers: KeyModifiers::NONE,
            ..
        })
    )
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU16;

    use super::*;
    use rat_widget::focus::HasFocus;
    use ratatui_crossterm::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    const REGION: Rect = Rect::new(0, 1, 50, 12);

    fn id(n: u16) -> ShapeId {
        ShapeId::new(NonZeroU16::new(n).expect("non-zero test id"))
    }

    fn theme() -> SalsaTheme {
        crate::config::Config::default().theme
    }

    fn drawn(current: Option<&Glyph>) -> (Overlay<GlyphDialogState>, Buffer) {
        let mut dialog = Overlay::up(GlyphDialogState::new(id(1), End::From, current));
        let mut buffer = Buffer::empty(REGION);
        let _ = draw(REGION, &mut buffer, &mut dialog, &theme());
        (dialog, buffer)
    }

    fn repaint(dialog: &mut Overlay<GlyphDialogState>) -> String {
        let mut buffer = Buffer::empty(REGION);
        let _ = draw(REGION, &mut buffer, dialog, &theme());
        picture(&buffer)
    }

    fn key(code: KeyCode) -> Event {
        Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn picture(buffer: &Buffer) -> String {
        (buffer.area.top()..buffer.area.bottom())
            .map(|line| {
                (buffer.area.left()..buffer.area.right())
                    .map(|column| buffer[(column, line)].symbol().to_string())
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect::<Vec<String>>()
            .join("\n")
    }

    #[test]
    fn the_glyph_dialog_holds_a_field_and_two_buttons() {
        let (_, buffer) = drawn(None);
        let frame = picture(&buffer);

        assert!(frame.contains("Terminal glyph (1. From)"), "{frame:?}");
        assert!(frame.contains(LABEL), "{frame:?}");
        assert!(frame.contains("Ok"), "{frame:?}");
        assert!(frame.contains("Cancel"), "{frame:?}");
    }

    #[test]
    fn typing_and_enter_close_the_dialog_and_mint_set_endpoint_glyph() {
        let (mut state, _) = drawn(None);

        assert!(state.get().expect("dialog up").input.is_focused());
        let _ = handle(&key(KeyCode::Char('◆')), &mut state);
        assert_eq!(state.get().expect("dialog up").value(), "◆");

        let reply = handle(&key(KeyCode::Enter), &mut state);
        assert!(matches!(
            reply,
            Reply::Act(Action::SetEndpointGlyph {
                id: got_id,
                end: End::From,
                glyph,
            }) if got_id == id(1) && glyph.as_str() == "◆"
        ));
        assert!(!state.is_up(), "Enter did not close the dialog");
    }

    #[test]
    fn seeded_glyph_is_selected_on_open_and_typing_replaces_it() {
        let diamond = Glyph::new("◆").expect("valid glyph");
        let (mut state, _) = drawn(Some(&diamond));
        assert_eq!(state.get().expect("dialog up").value(), "◆");
        assert_eq!(state.get().expect("dialog up").selected_text(), "◆");

        // Typing a new character immediately replaces the pre-selected glyph.
        let _ = handle(&key(KeyCode::Char('★')), &mut state);
        assert_eq!(state.get().expect("dialog up").value(), "★");

        let reply = handle(&key(KeyCode::Enter), &mut state);
        assert!(matches!(
            reply,
            Reply::Act(Action::SetEndpointGlyph {
                id: got_id,
                end: End::From,
                glyph,
            }) if got_id == id(1) && glyph.as_str() == "★"
        ));
        assert!(!state.is_up());
    }

    #[test]
    fn invalid_input_keeps_dialog_open_with_inline_error_that_clears_on_edit() {
        let (mut state, _) = drawn(None);

        // Confirming empty input shows inline error and stays open.
        assert!(matches!(
            handle(&key(KeyCode::Enter), &mut state),
            Reply::Repaint
        ));
        assert!(state.is_up(), "empty input should keep dialog open");
        assert_eq!(
            state.get().expect("dialog up").error(),
            Some(INVALID_GLYPH_MESSAGE)
        );
        let frame = repaint(&mut state);
        assert!(frame.contains(INVALID_GLYPH_MESSAGE), "{frame:?}");

        // Typing clears the inline error.
        assert!(matches!(
            handle(&key(KeyCode::Char('a')), &mut state),
            Reply::Repaint
        ));
        assert_eq!(state.get().expect("dialog up").error(), None);

        // Entering a multi-glyph string and confirming via Ok also stays open with inline error.
        let _ = handle(&key(KeyCode::Char('b')), &mut state);
        assert_eq!(state.get().expect("dialog up").value(), "ab");
        let _ = handle(&key(KeyCode::Tab), &mut state); // focus Ok
        assert!(matches!(
            handle(&key(KeyCode::Enter), &mut state),
            Reply::Repaint
        ));
        assert!(state.is_up(), "multi-glyph input should keep dialog open");
        assert_eq!(
            state.get().expect("dialog up").error(),
            Some(INVALID_GLYPH_MESSAGE)
        );

        // Focus returns to the input so editing back to a single glyph clears the error and
        // succeeds on Enter.
        assert!(state.get().expect("dialog up").input.is_focused());
        let _ = handle(&key(KeyCode::Backspace), &mut state);
        assert_eq!(state.get().expect("dialog up").value(), "a");
        assert_eq!(state.get().expect("dialog up").error(), None);

        let reply = handle(&key(KeyCode::Enter), &mut state);
        assert!(matches!(
            reply,
            Reply::Act(Action::SetEndpointGlyph {
                id: got_id,
                end: End::From,
                glyph,
            }) if got_id == id(1) && glyph.as_str() == "a"
        ));
        assert!(!state.is_up());
    }

    #[test]
    fn escape_and_cancel_close_without_minting_an_action() {
        let (mut state, _) = drawn(None);
        state.get_mut().expect("dialog up").set_value("★");

        assert!(matches!(
            handle(&key(KeyCode::Esc), &mut state),
            Reply::Repaint
        ));
        assert!(!state.is_up());

        // Cancel button closes without emitting an action too.
        let (mut state, _) = drawn(None);
        let _ = handle(&key(KeyCode::Tab), &mut state); // Ok
        let _ = handle(&key(KeyCode::Tab), &mut state); // Cancel
        assert!(matches!(
            handle(&key(KeyCode::Enter), &mut state),
            Reply::Repaint
        ));
        assert!(!state.is_up());
    }

    #[test]
    fn down_dialog_ignores_events_and_up_dialog_consumes_unused_keys() {
        let mut down = Overlay::Down;
        assert!(matches!(
            handle(&key(KeyCode::Enter), &mut down),
            Reply::Ignored
        ));

        let (mut up, _) = drawn(None);
        assert!(matches!(
            handle(&key(KeyCode::Right), &mut up),
            Reply::Consumed
        ));
    }
}
