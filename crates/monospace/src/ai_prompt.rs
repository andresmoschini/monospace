//! Modal prompt overlay for AI diagram generation (`New from AI`) and modification
//! (`Modify with AI`).
//!
//! **Modal ownership and cancellation.** While up, this overlay consumes every event except
//! `Ctrl+Shift+Q` (which `callbacks::route` answers before any overlay). When a generation
//! request is in flight (`in_flight == true`), submission, profile switching, and prompt editing
//! are disabled while `"Generating…"` is displayed, and `Esc` or the `Cancel` button closes the
//! modal and emits [`Action::CancelAi`] so the active request id is invalidated and any late
//! response is ignored. When a request fails, flight unlocks and the modal stays open with the
//! prompt and profile intact, displaying the error inline in the wrapped footer.

use rat_theme4::StyleName;
use rat_theme4::WidgetStyle;
use rat_theme4::theme::SalsaTheme;
use rat_widget::dialog_frame::{DialogFrame, DialogFrameState};
use rat_widget::event::{ButtonOutcome, HandleEvent, Outcome, Regular, TextOutcome};
use rat_widget::focus::{Focus, FocusBuilder, FocusFlag, HasFocus, Navigation};
use rat_widget::text::HasScreenCursor;
use rat_widget::textarea::{TextArea, TextAreaState, TextWrap};
use ratatui_core::buffer::Buffer;
use ratatui_core::layout::{Constraint, Layout, Rect};
use ratatui_core::style::{Modifier, Style};
use ratatui_core::text::{Line, Span};
use ratatui_core::widgets::{StatefulWidget, Widget};
use ratatui_crossterm::crossterm::event::{
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind,
};
use ratatui_widgets::block::Block;
use ratatui_widgets::paragraph::{Paragraph, Wrap};

use crate::ai::client::MAX_PROMPT_LENGTH;
use crate::ai::{AiMode, GenerationProfile};
use crate::overlay::Overlay;
use crate::vocabulary::{Action, Reply};

/// Maximum modal width in columns.
const MAX_WIDTH: u16 = 62;

/// Maximum modal height in rows, including border, profile selector, prompt area, wrapped footer,
/// and button row.
const MAX_HEIGHT: u16 = 16;

/// Focusable leaf state for the inline profile selector row.
#[derive(Debug, Default)]
struct ProfileSelectorState {
    focus: FocusFlag,
    area: Rect,
}

impl HasFocus for ProfileSelectorState {
    fn build(&self, builder: &mut FocusBuilder) {
        builder.leaf_widget(self);
    }

    fn focus(&self) -> FocusFlag {
        self.focus.clone()
    }

    fn area(&self) -> Rect {
        self.area
    }
}

/// State held while the AI prompt overlay is open.
#[derive(Debug)]
pub(crate) struct AiPromptState {
    mode: AiMode,
    frame: DialogFrameState,
    prompt: TextAreaState,
    profile: GenerationProfile,
    profile_field: ProfileSelectorState,
    in_flight: bool,
    error: Option<String>,
}

impl AiPromptState {
    /// Opens a fresh prompt modal for `mode`, defaulting to `Luna · medium` with focus on the
    /// multiline prompt buffer.
    #[must_use]
    pub(crate) fn new(mode: AiMode) -> Self {
        let mut state = Self {
            mode,
            frame: DialogFrameState::default(),
            prompt: TextAreaState::default(),
            profile: GenerationProfile::default(),
            profile_field: ProfileSelectorState::default(),
            in_flight: false,
            error: None,
        };

        state.frame.ok.focus.set(false);
        state.frame.cancel.focus.set(false);
        state.profile_field.focus.set(false);
        state.prompt.focus.set(true);
        state.prompt.set_newline("\n");
        state.prompt.set_text_wrap(TextWrap::Word(1));
        state
    }

    /// Which AI workflow this modal was opened for.
    #[cfg(test)]
    pub(crate) fn mode(&self) -> AiMode {
        self.mode
    }

    /// Selected model/effort profile.
    #[cfg(test)]
    pub(crate) fn profile(&self) -> GenerationProfile {
        self.profile
    }

    /// Current prompt text buffer.
    #[cfg(test)]
    pub(crate) fn prompt_text(&self) -> String {
        self.prompt.text()
    }

    /// Whether a background AI request is currently running.
    #[cfg(test)]
    #[must_use]
    pub(crate) fn is_in_flight(&self) -> bool {
        self.in_flight
    }

    /// Current inline error message displayed in the modal, if any.
    #[cfg(test)]
    pub(crate) fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Screen area of the `Cancel` button from the last paint, for click tests.
    #[cfg(test)]
    pub(crate) fn cancel_area(&self) -> Rect {
        self.frame.cancel.area
    }

    /// Replaces the prompt buffer text (clamped to [`MAX_PROMPT_LENGTH`]) for tests.
    #[cfg(test)]
    pub(crate) fn set_prompt_text(&mut self, text: &str) {
        let clamped: String = text.chars().take(MAX_PROMPT_LENGTH).collect();
        self.prompt.set_text(clamped);
    }

    /// Unlocks flight after an error and keeps the prompt and profile intact for retry.
    pub(crate) fn fail_request(&mut self, message: String) {
        self.in_flight = false;
        self.error = Some(message);
        self.frame.ok.focus.set(false);
        self.frame.cancel.focus.set(false);
        self.profile_field.focus.set(false);
        self.prompt.focus.set(true);
    }

    /// Focus traversal order: prompt buffer -> profile selector -> Generate (`Ok`) -> Cancel.
    fn build_focus(&self) -> Focus {
        let mut builder = FocusBuilder::default();
        builder
            .widget_navigate(&self.prompt, Navigation::Regular)
            .widget(&self.profile_field)
            .widget(&self.frame.ok)
            .widget(&self.frame.cancel);
        builder.build()
    }

    /// Enforces the [`MAX_PROMPT_LENGTH`] character cap on the textarea buffer.
    fn clamp_prompt(&mut self) {
        let current = self.prompt.text();
        if current.chars().count() > MAX_PROMPT_LENGTH {
            let clamped: String = current.chars().take(MAX_PROMPT_LENGTH).collect();
            self.prompt.set_text(clamped);
        }
    }

    /// Validates the prompt and transitions into the in-flight state, or records an inline error.
    fn try_submit(&mut self) -> Reply {
        self.clamp_prompt();
        let prompt = self.prompt.text();
        let trimmed = prompt.trim();
        if trimmed.is_empty() {
            self.error = Some("Please enter a prompt.".to_owned());
            return Reply::Repaint;
        }

        self.error = None;
        self.in_flight = true;
        self.prompt.focus.set(false);
        self.profile_field.focus.set(false);
        self.frame.ok.focus.set(false);
        self.frame.cancel.focus.set(true);
        Reply::Act(Action::SubmitAi {
            mode: self.mode,
            prompt: trimmed.to_owned(),
            profile: self.profile,
        })
    }
}

/// Routes an event to the AI prompt modal while it is open.
///
/// While a request is in flight, `Esc` and the `Cancel` button close the modal and emit
/// [`Action::CancelAi`]; every other event is consumed so the user cannot submit again, edit the
/// prompt, switch profiles, or mutate the diagram underneath.
pub(crate) fn handle(event: &Event, modal: &mut Overlay<AiPromptState>) -> Reply {
    let Some(state) = modal.get_mut() else {
        return Reply::Ignored;
    };

    if state.in_flight {
        if is_submit(event) {
            return Reply::Consumed;
        }
        if is_escape(event) {
            modal.close();
            return Reply::Act(Action::CancelAi);
        }
        return match state.frame.cancel.handle(event, Regular) {
            ButtonOutcome::Pressed => {
                modal.close();
                Reply::Act(Action::CancelAi)
            }
            ButtonOutcome::Changed => Reply::Repaint,
            ButtonOutcome::Continue | ButtonOutcome::Unchanged => Reply::Consumed,
        };
    }

    // `Ctrl+Enter` and `Ctrl+S` submit from anywhere in the modal.
    if is_submit(event) {
        return state.try_submit();
    }

    // `Esc` closes the modal when idle.
    if is_escape(event) {
        modal.close();
        return Reply::Repaint;
    }

    let mut changed = state.build_focus().handle(event, Regular) == Outcome::Changed;

    if is_tab(event) {
        return if changed {
            Reply::Repaint
        } else {
            Reply::Consumed
        };
    }

    // Profile selector keyboard and mouse handling when focused or clicked.
    if handle_profile_event(event, state) {
        return Reply::Repaint;
    }

    match state.prompt.handle(event, Regular) {
        TextOutcome::TextChanged => {
            state.clamp_prompt();
            state.error = None;
            changed = true;
        }
        TextOutcome::Changed => changed = true,
        TextOutcome::Unchanged | TextOutcome::Continue => {}
    }

    if state.frame.cancel.handle(event, Regular) == ButtonOutcome::Pressed {
        modal.close();
        return Reply::Repaint;
    }

    if state.frame.ok.handle(event, Regular) == ButtonOutcome::Pressed {
        return state.try_submit();
    }

    if changed {
        Reply::Repaint
    } else {
        Reply::Consumed
    }
}

fn handle_profile_event(event: &Event, state: &mut AiPromptState) -> bool {
    match event {
        Event::Key(key) if key.kind == KeyEventKind::Press && state.profile_field.is_focused() => {
            match (key.code, key.modifiers) {
                (KeyCode::Left | KeyCode::Up, KeyModifiers::NONE) => {
                    state.profile = state.profile.prev();
                    true
                }
                (KeyCode::Right | KeyCode::Down | KeyCode::Char(' '), KeyModifiers::NONE) => {
                    state.profile = state.profile.next();
                    true
                }
                _ => false,
            }
        }
        Event::Mouse(mouse)
            if mouse.kind == MouseEventKind::Down(MouseButton::Left)
                && state
                    .profile_field
                    .area
                    .contains((mouse.column, mouse.row).into()) =>
        {
            state.profile = state.profile.next();
            true
        }
        _ => false,
    }
}

/// Paints the AI prompt modal centered inside `area` and returns the terminal cursor position
/// when the prompt buffer holds focus and no request is in flight.
pub(crate) fn draw(
    area: Rect,
    buf: &mut Buffer,
    modal: &mut Overlay<AiPromptState>,
    theme: &SalsaTheme,
) -> Option<(u16, u16)> {
    let state = modal.get_mut()?;

    let pop_up = area.centered(Constraint::Max(MAX_WIDTH), Constraint::Max(MAX_HEIGHT));
    let ok_label = if state.in_flight {
        "Generating…"
    } else {
        "Generate"
    };

    DialogFrame::new()
        .block(Block::bordered().title(state.mode.title()))
        .styles(crate::dialog_style::style(theme))
        .ok_text(ok_label)
        .cancel_text("Cancel")
        .left(Constraint::Length(2))
        .right(Constraint::Length(2))
        .top(Constraint::Length(0))
        .bottom(Constraint::Length(0))
        .render(pop_up, buf, &mut state.frame);

    let content = state.frame.widget_area;
    let [profile_row, prompt_area, footer_area] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Fill(1),
        Constraint::Length(2),
    ])
    .areas(content);

    state.profile_field.area = profile_row;

    let count = state.prompt.text().chars().count();
    let count_text = format!("  {count}/{MAX_PROMPT_LENGTH}");
    let selector_style = if state.profile_field.is_focused() && !state.in_flight {
        Style::new().add_modifier(Modifier::REVERSED)
    } else {
        Style::default()
    };
    let profile_line = Line::from(vec![
        Span::raw("Profile: "),
        Span::styled(format!("◄ {} ►", state.profile.label()), selector_style),
        Span::raw(count_text),
    ]);
    Paragraph::new(profile_line).render(profile_row, buf);

    TextArea::new()
        .styles(theme.style(WidgetStyle::TEXTAREA))
        .render(prompt_area, buf, &mut state.prompt);

    if state.in_flight {
        Paragraph::new("Generating… (Esc / Cancel to abort)")
            .wrap(Wrap { trim: true })
            .render(footer_area, buf);
    } else if let Some(error) = &state.error {
        let error_style: Style = theme.style(Style::INVALID);
        Paragraph::new(format!("Error: {error}"))
            .style(error_style)
            .wrap(Wrap { trim: true })
            .render(footer_area, buf);
    } else {
        Paragraph::new("Ctrl+Enter / Ctrl+S: Generate · Tab: Profile · Esc: Cancel")
            .wrap(Wrap { trim: true })
            .render(footer_area, buf);
    }

    if state.in_flight {
        None
    } else {
        state.prompt.screen_cursor()
    }
}

fn is_submit(event: &Event) -> bool {
    matches!(
        event,
        Event::Key(KeyEvent {
            code: KeyCode::Enter | KeyCode::Char('s'),
            modifiers: KeyModifiers::CONTROL,
            kind: KeyEventKind::Press,
            ..
        })
    )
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

fn is_tab(event: &Event) -> bool {
    matches!(
        event,
        Event::Key(KeyEvent {
            code: KeyCode::Tab | KeyCode::BackTab,
            kind: KeyEventKind::Press,
            ..
        })
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use ratatui_crossterm::crossterm::event::MouseEvent;

    const REGION: Rect = Rect::new(0, 1, 70, 20);

    fn theme() -> SalsaTheme {
        Config::default().theme
    }

    fn key(code: KeyCode) -> Event {
        Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn key_with(code: KeyCode, modifiers: KeyModifiers) -> Event {
        Event::Key(KeyEvent::new(code, modifiers))
    }

    fn mouse_down(column: u16, row: u16) -> Event {
        Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column,
            row,
            modifiers: KeyModifiers::NONE,
        })
    }

    fn mouse_up(column: u16, row: u16) -> Event {
        Event::Mouse(MouseEvent {
            kind: MouseEventKind::Up(MouseButton::Left),
            column,
            row,
            modifiers: KeyModifiers::NONE,
        })
    }

    fn paint(modal: &mut Overlay<AiPromptState>) -> (Buffer, Option<(u16, u16)>) {
        paint_in(REGION, modal)
    }

    fn paint_in(area: Rect, modal: &mut Overlay<AiPromptState>) -> (Buffer, Option<(u16, u16)>) {
        let mut buf = Buffer::empty(area);
        let cursor = draw(area, &mut buf, modal, &theme());
        (buf, cursor)
    }

    fn picture(buf: &Buffer) -> String {
        (buf.area.top()..buf.area.bottom())
            .map(|row| {
                (buf.area.left()..buf.area.right())
                    .map(|col| buf[(col, row)].symbol().to_string())
                    .collect::<String>()
                    .trim_end()
                    .to_string()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn title_reflects_mode_and_default_profile_is_luna_medium() {
        let mut replace = Overlay::up(AiPromptState::new(AiMode::Replace));
        let (buf, cursor) = paint(&mut replace);
        let text = picture(&buf);
        assert!(
            text.contains("New from AI"),
            "missing replace title: {text}"
        );
        assert!(text.contains("Luna · medium"));
        assert!(cursor.is_some());

        let mut modify = Overlay::up(AiPromptState::new(AiMode::Modify));
        let (buf, _) = paint(&mut modify);
        assert!(picture(&buf).contains("Modify with AI"));
    }

    #[test]
    fn keyboard_cycles_profiles_and_ctrl_enter_or_ctrl_s_submits() {
        for submit_code in [KeyCode::Enter, KeyCode::Char('s')] {
            let mut modal = Overlay::up(AiPromptState::new(AiMode::Replace));
            let _ = paint(&mut modal);
            modal.get_mut().expect("up").set_prompt_text("draw a flow");

            // Tab from prompt to profile selector, press Right twice -> MiniLow.
            assert!(matches!(
                handle(&key(KeyCode::Tab), &mut modal),
                Reply::Repaint
            ));
            assert!(matches!(
                handle(&key(KeyCode::Right), &mut modal),
                Reply::Repaint
            ));
            assert_eq!(
                modal.get().expect("up").profile(),
                GenerationProfile::LunaLow
            );
            assert!(matches!(
                handle(&key(KeyCode::Right), &mut modal),
                Reply::Repaint
            ));
            assert_eq!(
                modal.get().expect("up").profile(),
                GenerationProfile::MiniLow
            );

            let reply = handle(&key_with(submit_code, KeyModifiers::CONTROL), &mut modal);
            match reply {
                Reply::Act(Action::SubmitAi {
                    mode,
                    prompt,
                    profile,
                }) => {
                    assert_eq!(mode, AiMode::Replace);
                    assert_eq!(prompt, "draw a flow");
                    assert_eq!(profile, GenerationProfile::MiniLow);
                }
                _ => panic!("expected SubmitAi for {submit_code:?}"),
            }
            assert!(
                modal
                    .get()
                    .expect("stays up while in flight")
                    .is_in_flight()
            );
        }
    }

    #[test]
    fn empty_prompt_refuses_submission_and_stays_editable() {
        let mut modal = Overlay::up(AiPromptState::new(AiMode::Replace));
        modal.get_mut().expect("up").set_prompt_text("   \n ");

        let reply = handle(&key_with(KeyCode::Enter, KeyModifiers::CONTROL), &mut modal);
        assert!(matches!(reply, Reply::Repaint));
        let state = modal.get().expect("stays open");
        assert!(!state.is_in_flight());
        assert!(state.error().is_some());
    }

    #[test]
    fn prompt_is_capped_at_1000_characters() {
        let mut modal = Overlay::up(AiPromptState::new(AiMode::Replace));
        modal
            .get_mut()
            .expect("up")
            .set_prompt_text(&"a".repeat(MAX_PROMPT_LENGTH));
        assert_eq!(
            modal.get().expect("up").prompt_text().chars().count(),
            MAX_PROMPT_LENGTH
        );

        let _ = handle(&key(KeyCode::Char('z')), &mut modal);
        assert_eq!(
            modal.get().expect("up").prompt_text().chars().count(),
            MAX_PROMPT_LENGTH
        );
    }

    #[test]
    fn in_flight_blocks_edits_and_resubmits_but_allows_esc_and_cancel_button_to_abort() {
        // Test Esc cancellation while in flight.
        let mut modal = Overlay::up(AiPromptState::new(AiMode::Replace));
        modal.get_mut().expect("up").set_prompt_text("a box");
        let _ = handle(&key_with(KeyCode::Enter, KeyModifiers::CONTROL), &mut modal);
        assert!(modal.get().expect("up").is_in_flight());

        // Resubmit and typing are consumed without changing prompt.
        assert!(matches!(
            handle(&key_with(KeyCode::Enter, KeyModifiers::CONTROL), &mut modal),
            Reply::Consumed
        ));
        assert!(matches!(
            handle(&key(KeyCode::Char('x')), &mut modal),
            Reply::Consumed
        ));
        assert!(modal.is_up());
        assert_eq!(modal.get().expect("up").prompt_text(), "a box");

        let (buf, cursor) = paint(&mut modal);
        assert!(picture(&buf).contains("Generating…"));
        assert!(cursor.is_none());

        // Esc closes the modal and emits Action::CancelAi.
        assert!(matches!(
            handle(&key(KeyCode::Esc), &mut modal),
            Reply::Act(Action::CancelAi)
        ));
        assert!(!modal.is_up());

        // Test Cancel button click (press + release) while in flight.
        let mut modal = Overlay::up(AiPromptState::new(AiMode::Replace));
        modal.get_mut().expect("up").set_prompt_text("another box");
        let _ = handle(&key_with(KeyCode::Enter, KeyModifiers::CONTROL), &mut modal);
        let _ = paint(&mut modal);
        let cancel_area = modal.get().expect("up").cancel_area();
        assert!(cancel_area.width > 0);
        assert!(matches!(
            handle(&mouse_down(cancel_area.x, cancel_area.y), &mut modal),
            Reply::Repaint
        ));
        assert!(matches!(
            handle(&mouse_up(cancel_area.x, cancel_area.y), &mut modal),
            Reply::Act(Action::CancelAi)
        ));
        assert!(!modal.is_up());
    }

    #[test]
    fn failure_unlocks_flight_preserves_prompt_and_wraps_long_footer_text() {
        let narrow = Rect::new(0, 1, 44, 18);
        let mut modal = Overlay::up(AiPromptState::new(AiMode::Replace));
        modal.get_mut().expect("up").set_prompt_text("a box");

        // Hint wraps across both footer rows on a narrow viewport instead of truncating "Esc: Cancel".
        let (buf, _) = paint_in(narrow, &mut modal);
        let hint_text = picture(&buf);
        assert!(
            hint_text.contains("Esc: Cancel"),
            "wrapped footer hint truncated Esc: Cancel:\n{hint_text}"
        );

        let _ = handle(&key_with(KeyCode::Enter, KeyModifiers::CONTROL), &mut modal);
        modal
            .get_mut()
            .expect("up")
            .fail_request("Could not reach server: dns lookup timed out".to_owned());

        assert!(!modal.get().expect("up").is_in_flight());
        assert_eq!(modal.get().expect("up").prompt_text(), "a box");
        let (buf, cursor) = paint_in(narrow, &mut modal);
        let error_text = picture(&buf);
        assert!(
            error_text.contains("Could not reach server") && error_text.contains("timed out"),
            "wrapped footer error truncated tail:\n{error_text}"
        );
        assert!(cursor.is_some());
    }
}
