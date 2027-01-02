//! The bar across the top, and the drop-down it opens.
//!
//! **The bar is drawn in two pieces with the body between them, so that the drop-down covers the
//! body instead of pushing it down.** The menu widget splits itself into a line and a pop-up, and
//! the two are drawn at different moments: the line with the rest of the frame, the pop-up after
//! the region it covers.
//!
//! **The bar is one of the two leaves that hold the keyboard, and focusing it opens its drop-down**
//! (D1 of #416). Which leaf holds the keyboard is kept in `Chrome`, coupled with whether the
//! drop-down is open: `F10` toggles the bar open and closed (D2), `Alt` plus a label's navigation
//! character opens that label or toggles it closed if already open (D3, D4), and a single `Esc`
//! closes the drop-down and returns the keyboard to the region (D1). **A leaf is not a meaning**
//! (D1 of #189): these keys move the keyboard where they are read, so no action names a leaf.
//!
//! **The framework's in-menu keys remain the framework's.** While a drop-down is open, the arrows
//! move across labels and entries, `Enter` and enabled navigation characters take an entry, and
//! re-activating the already-open top-level label closes the menu and returns focus to the region
//! (D4 of #416). What the bar adds is what an entry means.

use rat_theme4::WidgetStyle;
use rat_theme4::theme::SalsaTheme;
use rat_widget::event::MenuOutcome;
use rat_widget::menu::menubar;
use rat_widget::menu::{
    MenuBuilder, MenuStructure, MenuStyle, Menubar, MenubarLine, MenubarPopup, MenubarState,
};
use ratatui_core::buffer::Buffer;
use ratatui_core::layout::Rect;
use ratatui_core::style::{Modifier, Style};
use ratatui_core::widgets::StatefulWidget;
use ratatui_crossterm::crossterm::event::{
    Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEventKind,
};

use crate::camera;
use crate::chrome::Chrome;
use crate::vocabulary::{Action, Reply};

/// The bar, and what each of its entries means.
///
/// **The shortcut on the right of the entry is drawn by the widget and answered to by the
/// application**, which is what the table in `shortcuts` is for. The two are two places that can
/// disagree, and joining them is #180's.
///
/// **An entry whose precondition the session can answer is disabled while it does not hold**
/// (D1 of #231): `Edit > Undo` and `Edit > Redo` take [`MenuFlags`] on every frame, keep their
/// labels and positions, and are drawn dimmed while they cannot give a step back or forward.
/// Every `File`, `View`, and `Help` entry stays enabled.
///
/// **The label's navigation character is the letter after its `_`**, and it is the only table of
/// names: `Alt` reaches the same character here that a bare press answers when the bar holds the
/// keyboard (D4 of #189). Help is last, so adding View between Edit and Help leaves File and Edit
/// where they were.
/// The top-level labels on the bar, in display order.
const TOP_LABELS: [&str; 4] = ["_File", "_Edit", "_View", "_Help"];

/// Per-frame flags saying which conditional menu entries are active.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct MenuFlags {
    /// Whether `Edit > Undo` can walk a step back.
    pub(crate) can_undo: bool,

    /// Whether `Edit > Redo` can walk a step forward.
    pub(crate) can_redo: bool,

    /// Whether the diagram holds at least one shape (governs `Edit > Modify with AI`).
    pub(crate) has_shapes: bool,
}

/// The per-frame menu structure built from [`MenuFlags`].
#[derive(Debug, Clone, Copy)]
struct Menu {
    flags: MenuFlags,
}

impl Menu {
    /// Builds the menu structure for this frame's `flags`.
    fn new(flags: MenuFlags) -> Self {
        Self { flags }
    }

    /// Disabled flags for every entry in submenu `n`, matching [`MenuStructure::submenu`].
    fn submenu_disabled(self, n: usize) -> Vec<bool> {
        let mut builder = MenuBuilder::new();
        self.submenu(n, &mut builder);
        builder
            .items()
            .into_iter()
            .map(|item| item.disabled)
            .collect()
    }
}

impl<'a> MenuStructure<'a> for Menu {
    fn menus(&'a self, menu: &mut MenuBuilder<'a>) {
        for label in TOP_LABELS {
            menu.item_parsed(label);
        }
    }

    fn submenu(&'a self, n: usize, submenu: &mut MenuBuilder<'a>) {
        match n {
            FILE => {
                submenu
                    .item_parsed("_New|Ctrl+N")
                    .item_parsed("New from _AI")
                    .item_parsed("_Open|Ctrl+O")
                    .item_parsed("_Save|Ctrl+S")
                    .item_parsed("_Export as Text")
                    .item_parsed("Open _Demo")
                    .item_parsed("_Quit|Ctrl+Q");
            }
            EDIT => {
                submenu
                    .item_parsed("_Undo|Ctrl+Z")
                    .disabled(!self.flags.can_undo)
                    .item_parsed("_Redo|Ctrl+Shift+Z")
                    .disabled(!self.flags.can_redo)
                    .item_parsed("_Copy as Markdown|Ctrl+Shift+M")
                    .item_parsed("_Modify with AI|Ctrl+J")
                    .disabled(!self.flags.has_shapes);
            }
            VIEW => {
                submenu
                    .item_parsed("_Center View|Ctrl+F")
                    .item_parsed("Pan _Up|Alt+↑")
                    .item_parsed("Pan _Down|Alt+↓")
                    .item_parsed("Pan _Left|Alt+←")
                    .item_parsed("Pan _Right|Alt+→");
            }
            HELP => {
                submenu.item_parsed("_About");
            }
            _ => {}
        }
    }
}

/// The bar, and what each of its entries means.
///
/// **The shortcut on the right of the entry is drawn by the widget and answered to by the
/// application**, which is what the table in `shortcuts` is for. The two are two places that can
/// disagree, and joining them is #180's.
///
/// **Edit entries reflect [`MenuFlags`] on every frame while keeping the same labels and
/// positions**: `Edit > Undo` is disabled when `!can_undo` and `Edit > Redo` is disabled when
/// `!can_redo`. All `File`, `View`, and `Help` entries remain enabled.
///
/// The label of the way out.
const FILE: usize = 0;

/// The entry that starts a fresh blank diagram.
const NEW: usize = 0;

/// The entry that generates a fresh diagram with AI.
const NEW_FROM_AI: usize = 1;

/// The entry that asks for a description by name.
const OPEN: usize = 2;

/// The entry that saves a description by name.
const SAVE: usize = 3;

/// The entry that exports the diagram as plain text by name.
const EXPORT_TEXT: usize = 4;

/// The entry that loads the demonstration description.
const OPEN_DEMO: usize = 5;

/// The entry of the way out.
const QUIT: usize = 6;

/// The label of the editing commands.
const EDIT: usize = 1;

/// The entry that gives back the step behind.
const UNDO: usize = 0;

/// The entry that gives back the step ahead.
const REDO: usize = 1;

/// The entry that copies the rendered diagram as fenced Markdown.
const COPY_MARKDOWN: usize = 2;

/// The entry that modifies the current diagram with AI.
const MODIFY_WITH_AI: usize = 3;

/// The label of the viewport navigation commands.
const VIEW: usize = 2;

/// The entry that centers the viewport on the diagram footprint.
const CENTER_VIEW: usize = 0;

/// The entry that pans the viewport up by one row.
const PAN_UP: usize = 1;

/// The entry that pans the viewport down by one row.
const PAN_DOWN: usize = 2;

/// The entry that pans the viewport left by two columns.
const PAN_LEFT: usize = 3;

/// The entry that pans the viewport right by two columns.
const PAN_RIGHT: usize = 4;

/// The label of the dialog.
const HELP: usize = 3;

/// The entry that says what the application is.
const ABOUT: usize = 0;

/// What an event means to the chrome.
///
/// **The bar is asked about every event and says what it was worth**: `Ignored` if it took no
/// interest, `Repaint` if it changed what the screen shows, `Consumed` if it took the event without
/// changing anything, and `Act` for the entry that was taken. A shortcut is not the bar's to
/// answer: the application's own are asked around it, in `callbacks` — before it the ones that
/// reach everything, after it the ones nobody has claimed — so the bar says nothing about one.
///
/// **The widget's `Continue` is `Ignored` and its `Unchanged` is `Consumed`**, and the difference
/// is the point: an event the drop-down trapped on its border is the drop-down's, and the region
/// behind it must not be asked. **The widget's outcome is not the whole answer**: `rat-menu` closes
/// the pop-up when the bar loses the keyboard and reports `Continue` all the same, so the bar
/// compares the drop-down and the keyboard before and after it asks. A change made while the event
/// was taken upgrades `Consumed` to `Repaint`; an event the bar ignored goes on to the next
/// handler, and the keyboard that left is what owes that frame. **The widget only answers a key
/// while the bar holds the keyboard**: the leaf it is handed says whether it does, and a bar that
/// does not hold it answers no key and closes the drop-down the keyboard left behind.
///
/// **The three keys that move the keyboard are read here, and the bar moves it** (rule 5 of #189).
/// `F10` asks for the bar from either leaf (D4, amended). `Alt` plus a navigation character brings
/// the keyboard with the press: the character is looked up in the labels, so the menu stays the only
/// table of names, and the keyboard is the bar's before the widget is asked (D4). `Esc` while the
/// bar holds it and no drop-down is open gives it back to the region. **A leaf is not a meaning**:
/// the keyboard moves where the event is addressed, and for these three keys that is here — which is
/// why no action names a leaf, and why this is the one handler that moves the keyboard.
///
/// **A bar that moved the keyboard answers**, with the frame owed because a label reversed is a
/// label that changed. The caller's chain stops there, so nothing after the bar is asked with the
/// keyboard somewhere other than where it was when the event arrived.
pub(crate) fn handle(raw: &Event, chrome: &mut Chrome) -> Reply {
    // **`F10` toggles the menu bar open and closed** (D2 of #416): from the region it focuses the
    // bar and opens the selected label's drop-down; while open it closes the drop-down and returns
    // the keyboard to the region.
    if is_f10(raw) {
        if chrome.is_bar() {
            chrome.close();
        } else {
            chrome.open_bar();
        }
        return Reply::Repaint;
    }

    // **A single `Esc` closes the open drop-down and returns the keyboard to the region** (D1 of
    // #416): `rat-menu 3.3.0` no longer handles `Esc` inside `PopupMenuState`.
    if chrome.is_bar() && is_escape(raw) {
        chrome.close();
        return Reply::Repaint;
    }

    // **`Alt` plus a top-level label's navigation character addresses that label directly** (D3
    // and D4 of #416): opening a closed or different label, or closing the menu if that label is
    // already open, without translating to a bare character.
    if let Some(label) = alt_label(raw) {
        if chrome.is_bar() && chrome.menu().bar.selected() == Some(label) {
            chrome.close();
        } else {
            chrome.open_label(label);
        }
        return Reply::Repaint;
    }

    // **The guard protects disabled drop-down entries** (D5 of #231): `rat-menu 3.3.0` still
    // bypasses `disabled` on `Enter`, left click, `Up`/`Down`, `Home`/`End`, and bare navigation
    // characters.
    if let Some(reply) = guard_disabled_popup_event(raw, chrome) {
        return reply;
    }

    let focused = chrome.is_bar();

    match menubar::handle_popup_events(chrome.menu_mut(), focused, raw) {
        // An entry was taken: close the drop-down and return focus together before carrying out
        // its meaning (D1 of #416; rule 13 of #189). An unknown entry still closed the menu and
        // owes a repaint.
        MenuOutcome::MenuActivated(label, entry) => {
            chrome.close();
            meaning(label, entry)
        }

        // Re-activating the already-open top-level label (bare navigation character or
        // double-click) closes the drop-down in `rat-menu 3.3.0`; return focus to the region so
        // `Focus::Bar` never outlives the drop-down (D1 and D4 of #416).
        MenuOutcome::Activated(_) => {
            chrome.close();
            Reply::Repaint
        }

        // **The widget's vocabulary is finer than the application's.** Selecting, hiding and
        // changing are all "the screen changed"; `Unchanged` took the event and changed nothing,
        // so the chain stops there; `Continue` leaves it to the next handler.
        MenuOutcome::Changed
        | MenuOutcome::Hide
        | MenuOutcome::Selected(_)
        | MenuOutcome::MenuSelected(_, _) => Reply::Repaint,

        MenuOutcome::Unchanged => Reply::Consumed,

        MenuOutcome::Continue => Reply::Ignored,
    }
}

/// Guards an open drop-down against `rat-menu 3.1.1` paths that ignore `disabled` (D5 of #231).
///
/// Prevents `Enter`, left mouse clicks, `Up`, `Down`, `Home`, `End`, and bare navigation keys from
/// selecting or activating a disabled entry, activating another entry, panicking when
/// `selected == None`, closing the drop-down, or leaking a disabled navigation character behind it.
///
/// Called before the `Alt` translation, on the event as it arrived: every arm asks for
/// `KeyModifiers::NONE` or rejects `ALT`, so an `Alt` press that names a top-level label is left
/// for the bar.
fn guard_disabled_popup_event(raw: &Event, chrome: &mut Chrome) -> Option<Reply> {
    if !(chrome.is_bar() && chrome.popup_active()) {
        return None;
    }

    let popup = &mut chrome.menu_mut().popup;
    let disabled_at = |idx: usize| popup.disabled.get(idx).copied().unwrap_or(false);

    let key = match raw {
        Event::Mouse(mouse) => {
            let on_disabled = mouse.kind == MouseEventKind::Down(MouseButton::Left)
                && popup
                    .item_at((mouse.column, mouse.row))
                    .is_some_and(disabled_at);
            return on_disabled.then_some(Reply::Consumed);
        }
        Event::Key(key) if key.kind == KeyEventKind::Press => key,
        _ => return None,
    };

    let first_enabled = popup.disabled.iter().position(|&d| !d);
    // cspell:ignore rposition -- Rust DoubleEndedIterator::rposition
    let last_enabled = popup.disabled.iter().rposition(|&d| !d);

    match (key.code, key.modifiers) {
        // `rat-menu` takes a disabled selection, and falls through to close the drop-down on none.
        (KeyCode::Enter, KeyModifiers::NONE) => popup
            .selected
            .is_none_or(disabled_at)
            .then_some(Reply::Consumed),

        // With no other enabled entry to move to, `rat-menu` leaves the key for the bar.
        (KeyCode::Up | KeyCode::Down, KeyModifiers::NONE)
            if !popup.disabled.is_empty()
                && first_enabled == last_enabled
                && popup.selected == first_enabled =>
        {
            Some(Reply::Consumed)
        }

        // `rat-menu` selects entry `0` and entry `len - 1` whether or not they are disabled.
        (KeyCode::Home | KeyCode::End, KeyModifiers::NONE) if !popup.disabled.is_empty() => {
            let target = if key.code == KeyCode::Home {
                first_enabled
            } else {
                last_enabled
            };
            Some(match target {
                Some(idx) if popup.selected != Some(idx) => {
                    popup.selected = Some(idx);
                    Reply::Repaint
                }
                _ => Reply::Consumed,
            })
        }

        // A disabled entry's character is `rat-menu`'s to ignore, and it would reach the region.
        (KeyCode::Char(character), modifiers)
            if !modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) =>
        {
            let lower = character.to_ascii_lowercase();
            // cspell:ignore navchar -- external field name on rat_menu::PopupMenuState
            let names_disabled = popup
                .navchar
                .iter()
                .enumerate()
                .any(|(idx, &nav)| nav == Some(lower) && disabled_at(idx));
            names_disabled.then_some(Reply::Consumed)
        }

        _ => None,
    }
}

/// The top-level label index an `Alt` press names, or `None` where the event is not one.
///
/// **The answer comes from the labels** (D3 of #416): the character a label answers to is the
/// letter after its `_`, and looking up the index directly keeps the bar the single table of names
/// without forwarding a bare character into an open drop-down.
fn alt_label(raw: &Event) -> Option<usize> {
    let Event::Key(key) = raw else {
        return None;
    };

    if key.kind != KeyEventKind::Press || key.modifiers != KeyModifiers::ALT {
        return None;
    }

    let KeyCode::Char(character) = key.code else {
        return None;
    };
    let character = character.to_ascii_lowercase();

    TOP_LABELS
        .iter()
        .position(|label| navigation(label) == Some(character))
}

/// Whether the event is the `F10` press that toggles the menu bar (D2 of #416).
fn is_f10(event: &Event) -> bool {
    matches!(
        event,
        Event::Key(KeyEvent {
            code: KeyCode::F(10),
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Press,
            ..
        })
    )
}

/// Whether the event is an `Esc` press, with no modifier on it and no kind but a press.
fn is_escape(event: &Event) -> bool {
    matches!(
        event,
        Event::Key(KeyEvent {
            code: KeyCode::Esc,
            modifiers: KeyModifiers::NONE,
            kind: KeyEventKind::Press,
            ..
        })
    )
}

/// The navigation character a label carries: the letter after its `_`.
fn navigation(label: &str) -> Option<char> {
    label
        .strip_prefix('_')
        .and_then(|rest| rest.chars().next())
        .map(|character| character.to_ascii_lowercase())
}

/// What an entry of the bar means to the application.
///
/// **The bar carries text and nothing else**: an entry means what its position says, and an entry
/// nobody knows means nothing — it still closed the drop-down, so it owes the frame, which is
/// [`Reply::Repaint`] said here rather than by the caller.
fn meaning(label: usize, entry: usize) -> Reply {
    match (label, entry) {
        (FILE, NEW) => Reply::Act(Action::New),
        (FILE, NEW_FROM_AI) => Reply::Act(Action::NewFromAi),
        (FILE, OPEN) => Reply::Act(Action::Open),
        (FILE, SAVE) => Reply::Act(Action::Save),
        (FILE, EXPORT_TEXT) => Reply::Act(Action::ExportText),
        (FILE, OPEN_DEMO) => Reply::Act(Action::OpenDemo),
        (FILE, QUIT) => Reply::quit(),
        (EDIT, UNDO) => Reply::Act(Action::Undo),
        (EDIT, REDO) => Reply::Act(Action::Redo),
        (EDIT, COPY_MARKDOWN) => Reply::Act(Action::CopyMarkdown),
        (EDIT, MODIFY_WITH_AI) => Reply::Act(Action::ModifyWithAi),
        (VIEW, CENTER_VIEW) => Reply::Act(Action::CenterView),
        (VIEW, PAN_UP) => Reply::Act(Action::Pan {
            dx: 0,
            dy: -camera::PAN_STEP_Y,
        }),
        (VIEW, PAN_DOWN) => Reply::Act(Action::Pan {
            dx: 0,
            dy: camera::PAN_STEP_Y,
        }),
        (VIEW, PAN_LEFT) => Reply::Act(Action::Pan {
            dx: -camera::PAN_STEP_X,
            dy: 0,
        }),
        (VIEW, PAN_RIGHT) => Reply::Act(Action::Pan {
            dx: camera::PAN_STEP_X,
            dy: 0,
        }),
        (HELP, ABOUT) => Reply::Act(Action::About),

        _ => Reply::Repaint,
    }
}

/// Paints the bar across the top.
///
/// **The focus is given before the frame is drawn**, because the widget paints its selected label
/// differently only while it holds the keyboard: a frame that did not say which leaf holds it
/// would draw the label the way the last event left it.
pub(crate) fn draw_bar(
    area: Rect,
    buf: &mut Buffer,
    state: &mut MenubarState,
    theme: &SalsaTheme,
    focused: bool,
    flags: MenuFlags,
) {
    let menu = Menu::new(flags);
    let (bar, _) = widgets(&menu, theme);
    state.bar.focus.set(focused);
    bar.render(area, buf, state);
}

/// Paints the drop-down the bar opens, over what is under it.
///
/// The area is not the bar's: the pop-up hangs from the bar and covers the region, and the
/// widget works out where that is from the frame it was drawn in.
pub(crate) fn draw_drop_down(
    area: Rect,
    buf: &mut Buffer,
    state: &mut MenubarState,
    theme: &SalsaTheme,
    flags: MenuFlags,
) {
    let menu = Menu::new(flags);
    let active_disabled = state
        .bar
        .selected()
        .filter(|_| state.popup_active())
        .map(|label| menu.submenu_disabled(label));

    // Normalize before rendering so `rat-menu`'s `Some(0)` fallback does not select or reverse a
    // disabled first entry, and using `menu.submenu_disabled` avoids stale flags after switching
    // top-level labels (D4 of #231).
    if let Some(disabled) = &active_disabled {
        normalize_selection(state, disabled);
    }

    let (_, drop_down) = widgets(&menu, theme);
    drop_down.render(area, buf, state);

    // Normalize again after rendering because `render_popup_menu` overwrites `None` with
    // `Some(0)` whenever all entries in the submenu are disabled.
    if let Some(disabled) = &active_disabled {
        normalize_selection(state, disabled);
        normalize_disabled_rows(buf, state, theme);
    }
}

/// Moves `state.popup.selected` to the first enabled entry (or `None` when none is enabled) when
/// it is unset, out of bounds, or pointing at a disabled entry.
///
/// **An active drop-down never holds a disabled entry as `selected`**: after every frame
/// `selected` is `Some` exactly when the submenu has an enabled entry, and `None` exactly when all
/// of them are disabled. Events arrive between frames and read that invariant: it is what tells
/// [`guard_disabled_popup_event`] whether `Up` and `Down` have anywhere to move.
fn normalize_selection(state: &mut MenubarState, disabled: &[bool]) {
    let invalid = match state.popup.selected {
        None => true,
        Some(idx) => disabled.get(idx).copied().unwrap_or(true),
    };
    if invalid {
        state.popup.selected = disabled.iter().position(|&is_disabled| !is_disabled);
    }
}

/// Resets every cell of each disabled drop-down row to `MENU_BASE + Modifier::DIM` (D3 of #231).
///
/// `rat-menu` applies `popup_disabled` only to plain label spans, leaving the navigation character
/// underlined and the right-hand shortcut in `KEY_BINDING`, and paints item `0` in `REVERSED`
/// whenever selection falls on it. Resetting each disabled item row clears those per-span styles
/// while keeping the row's glyphs intact.
///
/// `Style::reset` carries `Modifier::all()` as its `sub_modifier`, and that is what makes
/// `Buffer::set_style` remove the `REVERSED` and `UNDERLINED` already painted into the cells;
/// `base_style.add_modifier(Modifier::DIM)` alone would keep them.
fn normalize_disabled_rows(buf: &mut Buffer, state: &MenubarState, theme: &SalsaTheme) {
    let base_style = menu_base_style(theme);
    let disabled_style = Style::reset().patch(base_style).add_modifier(Modifier::DIM);

    for (idx, &item_area) in state.popup.item_areas.iter().enumerate() {
        if state.popup.disabled.get(idx).copied().unwrap_or(false) {
            buf.set_style(item_area, disabled_style);
        }
    }
}

/// Base style of the menu bar and pop-up (`MENU_BASE`).
fn menu_base_style(theme: &SalsaTheme) -> Style {
    let style: MenuStyle = theme.style(WidgetStyle::MENU);
    style.popup_style.unwrap_or(style.style)
}

/// The bar and the drop-down, as the two widgets the menu splits itself into.
///
/// **The focus is reverse video over the theme's own colors** (D3 of #189): the two focus styles
/// are replaced with the modifier alone, so the base style painted under the label keeps its
/// colors and the widget adds `Modifier::REVERSED` to the cells it owns. The theme's `focus`
/// background is not used, which is what makes the bar and the dialog's `Ok` say the same thing.
///
/// **Disabled pop-up items take `Modifier::DIM` instead of `Style::DISABLED`** (D3 of #231):
/// `rat-theme4`'s `Style::DISABLED` paints a high-contrast light-gray block, so `popup_disabled` is
/// replaced with `Style::new().dim()`.
fn widgets<'a>(menu: &'a Menu, theme: &SalsaTheme) -> (MenubarLine<'a>, MenubarPopup<'a>) {
    let mut style: MenuStyle = theme.style(WidgetStyle::MENU);
    style.focus = Some(Style::new().reversed());
    style.popup_focus = Some(Style::new().reversed());
    style.popup_disabled = Some(Style::new().dim());
    Menubar::new(menu).styles(style).into_widgets()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chrome::{Chrome, Focus};
    use crate::config::Config;
    use ratatui_crossterm::crossterm::event::{
        KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseEvent, MouseEventKind,
    };

    /// The width of the screen these tests draw.
    const WIDTH: u16 = 40;

    /// The height of the screen these tests draw.
    const HEIGHT: u16 = 10;

    /// The theme the chrome is drawn in.
    fn theme() -> SalsaTheme {
        Config::default().theme
    }

    /// The bar and its drop-down, drawn into a buffer of the whole screen.
    fn draw(chrome: &mut Chrome) -> Buffer {
        draw_with(chrome, true)
    }

    /// The bar and its drop-down, drawn with explicit `flags`.
    fn draw_flags(chrome: &mut Chrome, flags: MenuFlags) -> Buffer {
        draw_with_flags(chrome, true, flags)
    }

    /// What the session can give back, as the menu is told each frame.
    fn flags(can_undo: bool, can_redo: bool) -> MenuFlags {
        MenuFlags {
            can_undo,
            can_redo,
            has_shapes: false,
        }
    }

    /// The bar and its drop-down, with the keyboard on the bar or not.
    fn draw_with(chrome: &mut Chrome, focused: bool) -> Buffer {
        draw_with_flags(chrome, focused, MenuFlags::default())
    }

    /// The bar and its drop-down, with the keyboard on the bar or not and explicit `flags`.
    fn draw_with_flags(chrome: &mut Chrome, focused: bool, flags: MenuFlags) -> Buffer {
        let area = Rect::new(0, 0, WIDTH, HEIGHT);
        let mut buffer = Buffer::empty(area);
        draw_bar(
            Rect::new(0, 0, WIDTH, 1),
            &mut buffer,
            chrome.menu_mut(),
            &theme(),
            focused,
            flags,
        );
        draw_drop_down(area, &mut buffer, chrome.menu_mut(), &theme(), flags);
        buffer
    }

    /// The bar, drawn once so that the widget knows where its labels are.
    fn drawn() -> Chrome {
        let mut chrome = Chrome::new();
        draw(&mut chrome);
        chrome
    }

    /// The picture of the frame, as text.
    fn picture(buffer: &Buffer) -> String {
        (buffer.area.top()..buffer.area.bottom())
            .map(|line| row_of(buffer, line))
            .collect::<Vec<String>>()
            .join("\n")
    }

    /// One row of the frame, as text.
    fn row_of(buffer: &Buffer, line: u16) -> String {
        (buffer.area.left()..buffer.area.right())
            .map(|column| buffer[(column, line)].symbol().to_string())
            .collect()
    }

    /// Where a piece of text is on the frame, found in the frame itself so that a growing
    /// label does not move the click away from it.
    fn cell_of(buffer: &Buffer, text: &str) -> (u16, u16) {
        crate::frame::cell_of(buffer, text)
    }

    /// Whether the cell at a frame position is painted in reverse video.
    fn reversed(buffer: &Buffer, column: u16, line: u16) -> bool {
        buffer[(column, line)]
            .style()
            .add_modifier
            .contains(ratatui_core::style::Modifier::REVERSED)
    }

    /// Hands the event to the bar with the keyboard on it, where the test is not about the focus.
    fn on_the_bar(event: &Event, chrome: &mut Chrome) -> Reply {
        chrome.open_bar();
        handle(event, chrome)
    }

    /// Opens the drop-down of the label, the way a person does.
    ///
    /// **The frame is drawn after the key as well as before it**: the widget knows what it
    /// holds only once it has been drawn, and a frame that is not drawn leaves the drop-down
    /// without an entry to take.
    fn open_with(chrome: &mut Chrome, navigation: char) {
        open_with_flags(chrome, navigation, MenuFlags::default());
    }

    /// Opens the drop-down of the label with explicit `flags`.
    fn open_with_flags(chrome: &mut Chrome, navigation: char, flags: MenuFlags) {
        let _ = handle(
            &key_with(KeyCode::Char(navigation), KeyModifiers::ALT),
            chrome,
        );
        draw_flags(chrome, flags);
    }

    /// Opens the File drop-down.
    fn open(chrome: &mut Chrome) {
        open_with(chrome, 'f');
    }

    /// Takes the entry whose text is `text`, by clicking it on the frame, the way a person does.
    ///
    /// **The entry is found by its name**: a menu that gains entries above one moves where it is
    /// but not what it says, and a test that pressed `Enter` would take whatever happens to be
    /// first. **The pointer moves onto it before the button goes down**, because the widget
    /// activates the entry it has selected and a press alone selects nothing.
    fn take(chrome: &mut Chrome, text: &str) -> Reply {
        take_with_flags(chrome, text, MenuFlags::default())
    }

    /// Takes the entry whose text is `text` after drawing with explicit `flags`.
    fn take_with_flags(chrome: &mut Chrome, text: &str, flags: MenuFlags) -> Reply {
        let buffer = draw_flags(chrome, flags);
        let (column, row) = cell_of(&buffer, text);
        let _ = on_the_bar(&moved(column, row), chrome);

        on_the_bar(&click(column, row), chrome)
    }

    fn key(code: KeyCode) -> Event {
        Event::Key(KeyEvent::new(code, KeyModifiers::NONE))
    }

    fn key_with(code: KeyCode, modifiers: KeyModifiers) -> Event {
        Event::Key(KeyEvent::new(code, modifiers))
    }

    fn click(column: u16, row: u16) -> Event {
        Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column,
            row,
            modifiers: KeyModifiers::NONE,
        })
    }

    /// The event the terminal reports for the pointer moving to `(column, row)`.
    fn moved(column: u16, row: u16) -> Event {
        Event::Mouse(MouseEvent {
            kind: MouseEventKind::Moved,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        })
    }

    /// **The control the keyboard is on is drawn in reverse video over the theme's colors**
    /// (D3 of #189): the focused label gains the modifier and keeps the foreground and background
    /// the base style gave it, so the theme's `focus` background is not what says where the
    /// keyboard is.
    #[test]
    fn a_control_the_keyboard_is_on_is_drawn_in_reverse_video() {
        let mut without = Chrome::new();
        let unfocused = draw_with(&mut without, false);
        let (column, row) = cell_of(&unfocused, "File");
        let plain = unfocused[(column, row)].style();

        let mut with = drawn();
        let focused = draw(&mut with);
        let lit = focused[(column, row)].style();

        assert!(
            !reversed(&unfocused, column, row),
            "a label is reversed while the bar does not hold the keyboard"
        );
        assert!(
            reversed(&focused, column, row),
            "the label the keyboard is on is not reversed"
        );
        assert_eq!(lit.fg, plain.fg, "the focus changed the label's foreground");
        assert_eq!(
            lit.bg, plain.bg,
            "the theme's focus background is used, not reverse video"
        );

        // The rest of the bar keeps the plain style: the cue is one label, not the whole row.
        let (column, row) = cell_of(&focused, "Edit");
        assert!(
            !reversed(&focused, column, row),
            "another label is reversed with the one the keyboard is on"
        );
    }

    #[test]
    fn alt_navigation_opens_the_drop_down_and_single_escape_closes_it() {
        let mut chrome = drawn();

        let outcome = handle(
            &key_with(KeyCode::Char('f'), KeyModifiers::ALT),
            &mut chrome,
        );

        assert!(
            matches!(outcome, Reply::Repaint),
            "Alt+F did not report a screen change"
        );
        assert_eq!(chrome.leaf(), Focus::Bar, "Alt+F did not focus the bar");
        assert!(chrome.popup_active(), "the drop-down did not open");

        let outcome = handle(&key(KeyCode::Esc), &mut chrome);

        assert!(
            matches!(outcome, Reply::Repaint),
            "escape did not report a screen change"
        );
        assert_eq!(
            chrome.leaf(),
            Focus::Region,
            "escape did not return focus to the region"
        );
        assert!(!chrome.popup_active(), "escape did not close the drop-down");
    }

    /// **The key that leaves the bar is a press and nothing else** (D1 of #416): a release, a
    /// repeat, and a press with a modifier on it are not `Esc`.
    #[test]
    fn an_escape_press_is_the_bars_way_out() {
        assert!(
            is_escape(&key(KeyCode::Esc)),
            "the escape press was not read"
        );

        for kind in [KeyEventKind::Release, KeyEventKind::Repeat] {
            let event = Event::Key(KeyEvent::new_with_kind(
                KeyCode::Esc,
                KeyModifiers::NONE,
                kind,
            ));

            assert!(!is_escape(&event), "{kind:?} was read as it");
        }

        assert!(
            !is_escape(&key_with(KeyCode::Esc, KeyModifiers::CONTROL)),
            "a modified escape was read as it"
        );
        assert!(
            !is_escape(&key(KeyCode::Enter)),
            "another key was read as it"
        );
    }

    /// **The key that toggles the bar is `F10` and nothing else** (D2 of #416): not with a
    /// modifier on it, not released or repeated, and not a character a label already answers to.
    #[test]
    fn a_key_that_asks_for_the_bar_is_a_press_and_nothing_else() {
        assert!(is_f10(&key(KeyCode::F(10))), "F10 did not ask for the bar");
        assert!(
            !is_f10(&key_with(KeyCode::F(10), KeyModifiers::SHIFT)),
            "a shifted F10 asked for the bar"
        );
        assert!(
            !is_f10(&key(KeyCode::F(9))),
            "another function key asked for the bar"
        );
        assert!(
            !is_f10(&key(KeyCode::Char('f'))),
            "a navigation character asked for the bar on its own"
        );

        for kind in [KeyEventKind::Release, KeyEventKind::Repeat] {
            let event = Event::Key(KeyEvent::new_with_kind(
                KeyCode::F(10),
                KeyModifiers::NONE,
                kind,
            ));

            assert!(!is_f10(&event), "{kind:?} asked for the bar");
        }
    }

    /// **`F10` toggles the menu bar open and closed** (D2 of #416): from the region it focuses the
    /// bar and opens its drop-down; pressed again while open it closes the drop-down and returns
    /// focus to the region.
    #[test]
    fn f10_toggles_the_bar_open_and_closed() {
        let mut chrome = drawn();

        let outcome = handle(&key(KeyCode::F(10)), &mut chrome);

        assert_eq!(
            chrome.leaf(),
            Focus::Bar,
            "F10 left the keyboard where it was"
        );
        assert!(matches!(outcome, Reply::Repaint), "F10 did not repaint");
        assert!(chrome.popup_active(), "F10 did not open a drop-down");

        let outcome = handle(&key(KeyCode::F(10)), &mut chrome);

        assert_eq!(
            chrome.leaf(),
            Focus::Region,
            "second F10 left the keyboard on the bar"
        );
        assert!(
            matches!(outcome, Reply::Repaint),
            "second F10 did not repaint"
        );
        assert!(!chrome.popup_active(), "second F10 left the drop-down open");
    }

    /// **A single `Esc` closes the drop-down and gives the keyboard back** (D1 of #416).
    #[test]
    fn a_single_escape_closes_the_drop_down_and_gives_the_keyboard_back() {
        let mut chrome = drawn();
        chrome.open_bar();

        let outcome = handle(&key(KeyCode::Esc), &mut chrome);

        assert_eq!(
            chrome.leaf(),
            Focus::Region,
            "the escape left the keyboard on the bar"
        );
        assert!(!chrome.popup_active(), "the escape left the drop-down open");
        assert!(
            matches!(outcome, Reply::Repaint),
            "the escape did not repaint"
        );
    }

    /// **`Alt+E` while `File` is open switches to `Edit` directly without triggering `File > Export
    /// as Text`** (D3 of #416).
    #[test]
    fn alt_e_while_file_is_open_switches_to_edit_without_triggering_export() {
        let mut chrome = drawn();
        open(&mut chrome);

        let outcome = handle(
            &key_with(KeyCode::Char('e'), KeyModifiers::ALT),
            &mut chrome,
        );

        assert!(matches!(outcome, Reply::Repaint), "Alt+E did not repaint");
        assert_eq!(chrome.leaf(), Focus::Bar, "Alt+E left the bar");
        assert!(chrome.popup_active(), "Alt+E closed the drop-down");
        assert_eq!(
            chrome.menu().bar.selected(),
            Some(EDIT),
            "Alt+E did not switch to Edit"
        );
    }

    /// **`Alt` on the already-open top-level label closes the menu and returns focus to the
    /// region** (D3 and D4 of #416).
    #[test]
    fn alt_on_the_open_label_closes_and_returns_to_region() {
        let mut chrome = drawn();
        open(&mut chrome);

        let outcome = handle(
            &key_with(KeyCode::Char('f'), KeyModifiers::ALT),
            &mut chrome,
        );

        assert!(matches!(outcome, Reply::Repaint), "Alt+F did not repaint");
        assert_eq!(
            chrome.leaf(),
            Focus::Region,
            "Alt+F on open File left focus on the bar"
        );
        assert!(
            !chrome.popup_active(),
            "Alt+F on open File left the drop-down open"
        );
    }

    /// **Re-activating the open top-level label with its bare navigation character closes the menu
    /// and returns focus to the region** (D4 of #416).
    #[test]
    fn bare_navigation_character_of_the_open_label_closes_and_returns_to_region() {
        let mut chrome = drawn();
        open(&mut chrome);

        let outcome = handle(&key(KeyCode::Char('f')), &mut chrome);

        assert!(
            matches!(outcome, Reply::Repaint),
            "bare 'f' did not repaint"
        );
        assert_eq!(
            chrome.leaf(),
            Focus::Region,
            "bare 'f' on open File left focus on the bar"
        );
        assert!(
            !chrome.popup_active(),
            "bare 'f' on open File left the drop-down open"
        );
    }

    /// **Double-clicking the already-open label closes the menu and returns focus to the region**
    /// (D4 of #416).
    #[test]
    fn double_click_on_the_open_label_closes_and_returns_to_region() {
        let mut chrome = drawn();
        open(&mut chrome);
        let buffer = draw(&mut chrome);
        let (column, row) = cell_of(&buffer, "File");
        let release = Event::Mouse(MouseEvent {
            kind: MouseEventKind::Up(MouseButton::Left),
            column,
            row,
            modifiers: KeyModifiers::NONE,
        });

        let _ = handle(&click(column, row), &mut chrome);
        let _ = handle(&release, &mut chrome);
        let _ = handle(&click(column, row), &mut chrome);
        let outcome = handle(&release, &mut chrome);

        assert!(
            matches!(outcome, Reply::Repaint),
            "double-click did not repaint"
        );
        assert_eq!(
            chrome.leaf(),
            Focus::Region,
            "double-click on open File left focus on the bar"
        );
        assert!(
            !chrome.popup_active(),
            "double-click on open File left the drop-down open"
        );
    }

    /// **A press the drop-down traps is consumed and not ignored** (rule 3 of #189): `rat-menu`
    /// answers `Unchanged` for a cell that is not an entry — the border or the padding — which is
    /// the bar's event with nothing changed. Mapping that to `Ignored` is what once let the press
    /// reach the diagram behind it.
    #[test]
    fn a_press_the_drop_down_traps_is_consumed_and_not_ignored() {
        let mut chrome = drawn();
        open_with(&mut chrome, 'e');

        let popup = chrome.menu().popup.area;
        let mut trapped = None;

        for row in popup.top()..popup.bottom() {
            for column in popup.left()..popup.right() {
                if chrome.menu().popup.item_at((column, row)).is_none() {
                    trapped = Some((column, row));
                    break;
                }
            }

            if trapped.is_some() {
                break;
            }
        }

        let (column, row) = trapped.expect("the drop-down has no cell that is not an entry");

        let outcome = on_the_bar(&click(column, row), &mut chrome);

        assert!(
            matches!(outcome, Reply::Consumed),
            "a press the drop-down trapped was not consumed"
        );
        assert!(chrome.popup_active(), "the press closed the drop-down");
    }

    /// **The File menu's first entry is New, which mints [`Action::New`].**
    #[test]
    fn taking_the_new_entry_becomes_the_action_of_new() {
        let mut chrome = drawn();
        open(&mut chrome);

        let outcome = take(&mut chrome, "New");

        assert!(
            matches!(outcome, Reply::Act(Action::New)),
            "the entry did not become the action of new"
        );
        assert!(
            !chrome.popup_active(),
            "the drop-down stayed open behind it"
        );
    }

    /// **The File menu's second entry is Open, which mints [`Action::Open`].**
    #[test]
    fn taking_the_open_entry_becomes_the_action_of_the_open_dialog() {
        let mut chrome = drawn();
        open(&mut chrome);

        let outcome = take(&mut chrome, "Open");

        assert!(
            matches!(outcome, Reply::Act(Action::Open)),
            "the entry did not become the action of the open dialog"
        );
        assert!(
            !chrome.popup_active(),
            "the drop-down stayed open behind it"
        );
    }

    /// **The File menu's third entry is Save, which mints [`Action::Save`].**
    #[test]
    fn taking_the_save_entry_becomes_the_action_of_the_save_dialog() {
        let mut chrome = drawn();
        open(&mut chrome);

        let outcome = take(&mut chrome, "Save");

        assert!(
            matches!(outcome, Reply::Act(Action::Save)),
            "the entry did not become the action of the save dialog"
        );
        assert!(
            !chrome.popup_active(),
            "the drop-down stayed open behind it"
        );
    }

    /// **The File menu's fourth entry is Open Demo, which mints [`Action::OpenDemo`].**
    #[test]
    fn taking_the_open_demo_entry_becomes_the_action_of_open_demo() {
        let mut chrome = drawn();
        open(&mut chrome);

        let outcome = take(&mut chrome, "Open Demo");

        assert!(
            matches!(outcome, Reply::Act(Action::OpenDemo)),
            "the entry did not become the action of open demo"
        );
        assert!(
            !chrome.popup_active(),
            "the drop-down stayed open behind it"
        );
    }

    #[test]
    fn taking_the_quit_entry_becomes_the_answer_of_the_way_out() {
        let mut chrome = drawn();
        open(&mut chrome);

        let outcome = take(&mut chrome, "Quit");

        assert!(
            matches!(outcome, Reply::Quit { forced: false }),
            "the entry did not become the answer of the way out"
        );
        assert!(
            !chrome.popup_active(),
            "the drop-down stayed open behind it"
        );
    }

    /// **The Edit menu's entries are the keys' actions.** The undo is the first, and taking it when
    /// enabled says `Action::Undo` rather than a second spelling of the walk.
    #[test]
    fn taking_the_undo_entry_becomes_the_action_of_the_key() {
        let flags = flags(true, false);
        let mut chrome = drawn();
        open_with_flags(&mut chrome, 'e', flags);

        let outcome = take_with_flags(&mut chrome, "Undo", flags);

        assert!(
            matches!(outcome, Reply::Act(Action::Undo)),
            "the entry did not become the action of the undo key"
        );
        assert!(
            !chrome.popup_active(),
            "the drop-down stayed open behind it"
        );
    }

    /// **Help is the third label and About its only entry, with no shortcut drawn** (rule 8):
    /// About opens a dialog rather than a command, so there is no key to show beside it.
    #[test]
    fn the_help_menu_holds_about_and_draws_no_shortcut() {
        let mut chrome = drawn();
        open_with(&mut chrome, 'h');

        let buffer = draw(&mut chrome);
        let frame = picture(&buffer);

        assert!(frame.contains("Help"), "the bar has no Help: {frame:?}");
        assert!(
            frame.contains("About"),
            "the Help menu offers no About: {frame:?}"
        );

        let (_, row) = cell_of(&buffer, "About");
        let line = row_of(&buffer, row);

        assert!(
            !line.contains("Ctrl") && !line.contains("Del"),
            "the About entry draws a shortcut: {line:?}"
        );
    }

    /// **Taking About mints `Action::About`** (rule 8): the entry is a meaning, and the dialog is
    /// opened where the action is carried out rather than by the bar.
    #[test]
    fn taking_the_about_entry_mints_the_about_action() {
        let mut chrome = drawn();
        open_with(&mut chrome, 'h');

        let outcome = take(&mut chrome, "About");

        assert!(
            matches!(outcome, Reply::Act(Action::About)),
            "the entry did not become the action of the About dialog"
        );
        assert!(
            !chrome.popup_active(),
            "the drop-down stayed open behind it"
        );
    }

    /// **The redo entry is the redo key's action**, the same way.
    #[test]
    fn taking_the_redo_entry_becomes_the_action_of_the_key() {
        let flags = flags(false, true);
        let mut chrome = drawn();
        open_with_flags(&mut chrome, 'e', flags);

        let outcome = take_with_flags(&mut chrome, "Redo", flags);

        assert!(
            matches!(outcome, Reply::Act(Action::Redo)),
            "the entry did not become the action of the redo key"
        );
        assert!(
            !chrome.popup_active(),
            "the drop-down stayed open behind it"
        );
    }

    /// **The Edit menu holds Undo, Redo, and Copy as Markdown with their shortcuts** (rule 9).
    #[test]
    fn the_edit_menu_shows_undo_redo_and_copy_markdown_with_their_shortcuts() {
        let mut chrome = drawn();
        open_with(&mut chrome, 'e');

        let frame = picture(&draw(&mut chrome));

        assert!(
            frame.contains("Undo"),
            "the Edit menu offers no undo: {frame:?}"
        );
        assert!(
            frame.contains("Redo"),
            "the Edit menu offers no redo: {frame:?}"
        );
        assert!(
            frame.contains("Copy as Markdown"),
            "the Edit menu offers no Copy as Markdown: {frame:?}"
        );
        assert!(
            frame.contains("Modify with AI"),
            "the Edit menu offers no Modify with AI: {frame:?}"
        );
        assert!(
            frame.contains("Ctrl+Z"),
            "the undo entry shows no shortcut: {frame:?}"
        );
        assert!(
            frame.contains("Ctrl+Shift+Z"),
            "the redo entry shows no shortcut: {frame:?}"
        );
        assert!(
            frame.contains("Ctrl+Shift+M"),
            "the copy as markdown entry shows no shortcut: {frame:?}"
        );
        assert!(
            frame.contains("Ctrl+J"),
            "the modify with AI entry shows no shortcut: {frame:?}"
        );

        let undo = frame.find("Undo").expect("the undo entry is on the frame");
        let redo = frame.find("Redo").expect("the redo entry is on the frame");
        let copy_md = frame
            .find("Copy as Markdown")
            .expect("the copy as markdown entry is on the frame");
        let modify_ai = frame
            .find("Modify with AI")
            .expect("the modify with AI entry is on the frame");

        assert!(
            undo < redo && redo < copy_md && copy_md < modify_ai,
            "the entries are not Undo, Redo, Copy as Markdown, Modify with AI: {frame:?}"
        );
    }

    #[test]
    fn taking_new_from_ai_and_modify_with_ai_entries_mint_expected_actions() {
        let mut chrome = drawn();
        open(&mut chrome);
        assert!(
            matches!(
                take(&mut chrome, "New from AI"),
                Reply::Act(Action::NewFromAi)
            ),
            "File > New from AI did not mint NewFromAi"
        );
        assert!(!chrome.popup_active());

        let mut chrome = drawn();
        let with_shapes = MenuFlags {
            can_undo: false,
            can_redo: false,
            has_shapes: true,
        };
        open_with_flags(&mut chrome, 'e', with_shapes);
        assert!(
            matches!(
                take_with_flags(&mut chrome, "Modify with AI", with_shapes),
                Reply::Act(Action::ModifyWithAi)
            ),
            "Edit > Modify with AI did not mint ModifyWithAi when shapes exist"
        );
        assert!(!chrome.popup_active());
    }

    #[test]
    fn the_edit_menu_excludes_delete() {
        let mut chrome = drawn();
        open_with(&mut chrome, 'e');

        let frame = picture(&draw(&mut chrome));

        assert!(
            frame.contains("Edit"),
            "the bar has no Edit menu: {frame:?}"
        );
        assert!(
            !frame.contains("Delete"),
            "the Edit menu still offers delete: {frame:?}"
        );
        assert!(
            !frame.contains("Del"),
            "the Edit menu still shows Del: {frame:?}"
        );
    }

    #[test]
    fn taking_the_copy_as_markdown_entry_mints_copy_markdown() {
        let mut chrome = drawn();
        open_with(&mut chrome, 'e');

        let outcome = take(&mut chrome, "Copy as Markdown");

        assert!(
            matches!(outcome, Reply::Act(Action::CopyMarkdown)),
            "the entry did not mint CopyMarkdown"
        );
        assert!(
            !chrome.popup_active(),
            "the drop-down stayed open behind it"
        );
    }

    #[test]
    fn alt_m_does_not_open_the_menu_bar() {
        let mut chrome = drawn();

        let outcome = handle(
            &key_with(KeyCode::Char('m'), KeyModifiers::ALT),
            &mut chrome,
        );

        assert!(
            matches!(outcome, Reply::Ignored),
            "Alt+M was claimed by the menu bar"
        );
        assert_eq!(chrome.leaf(), Focus::Region);
        assert!(!chrome.popup_active());
    }

    #[test]
    fn the_shortcuts_are_not_the_bars() {
        let mut chrome = drawn();
        chrome.open_bar();

        let outcome = handle(
            &key_with(KeyCode::Char('q'), KeyModifiers::CONTROL),
            &mut chrome,
        );

        assert!(
            matches!(outcome, Reply::Ignored),
            "the bar answered a shortcut"
        );
        assert_eq!(chrome.leaf(), Focus::Bar, "the bar gave the keyboard away");
        assert!(
            chrome.popup_active(),
            "an ignored shortcut closed the drop-down"
        );
    }

    #[test]
    fn a_click_on_the_entry_becomes_the_same_answer() {
        let mut chrome = drawn();
        open(&mut chrome);

        let outcome = take(&mut chrome, "Quit");

        assert!(
            matches!(outcome, Reply::Quit { forced: false }),
            "the click did not become the answer of the way out"
        );
    }

    #[test]
    fn a_click_on_the_label_opens_its_drop_down() {
        let mut chrome = drawn();
        let buffer = draw(&mut chrome);
        let (column, row) = cell_of(&buffer, "File");

        let outcome = on_the_bar(&click(column, row), &mut chrome);

        assert!(
            matches!(outcome, Reply::Repaint),
            "the click did not report a screen change"
        );
        assert!(
            chrome.popup_active(),
            "the click did not open the drop-down"
        );
    }

    #[test]
    fn a_key_the_bar_does_not_use_is_nothing() {
        let mut chrome = drawn();
        open(&mut chrome);

        let outcome = handle(&key(KeyCode::Char('z')), &mut chrome);

        assert!(
            matches!(outcome, Reply::Ignored),
            "an unused key was not ignored"
        );
        assert!(chrome.popup_active(), "an unused key closed the drop-down");
    }

    #[test]
    fn the_drop_down_shows_the_shortcut_the_entry_answers_to() {
        let mut chrome = drawn();
        open(&mut chrome);

        let buffer = draw(&mut chrome);
        let frame = picture(&buffer);

        assert!(
            frame.contains("Ctrl+Q"),
            "the drop-down shows no shortcut: {frame:?}"
        );
    }

    #[test]
    fn taking_the_export_as_text_entry_becomes_the_action_of_the_export_dialog() {
        let mut chrome = drawn();
        open(&mut chrome);

        let outcome = take(&mut chrome, "Export as Text");

        assert!(
            matches!(outcome, Reply::Act(Action::ExportText)),
            "the entry did not become the action of the export dialog"
        );
        assert!(
            !chrome.popup_active(),
            "the drop-down stayed open behind it"
        );
    }

    #[test]
    fn edit_entries_follow_menu_flags_while_file_and_help_stay_enabled() {
        for has_shapes in [false, true] {
            for (can_undo, can_redo) in [(false, false), (true, false), (false, true), (true, true)]
            {
                let menu = Menu::new(MenuFlags {
                    can_undo,
                    can_redo,
                    has_shapes,
                });

                let mut edit = MenuBuilder::new();
                menu.submenu(EDIT, &mut edit);
                let edit_items = edit.items();
                assert_eq!(edit_items.len(), 4);
                assert_eq!(edit_items[UNDO].disabled, !can_undo);
                assert_eq!(edit_items[REDO].disabled, !can_redo);
                assert!(!edit_items[COPY_MARKDOWN].disabled);
                assert_eq!(edit_items[MODIFY_WITH_AI].disabled, !has_shapes);

                for submenu_index in [FILE, VIEW, HELP] {
                    let mut builder = MenuBuilder::new();
                    menu.submenu(submenu_index, &mut builder);
                    assert!(
                        builder.items().iter().all(|item| !item.disabled),
                        "submenu {submenu_index} had a disabled entry for ({can_undo}, {can_redo}, {has_shapes})"
                    );
                }
            }
        }
    }

    #[test]
    fn disabled_rows_paint_with_menu_base_and_dim_across_label_nav_and_shortcut() {
        let theme = theme();
        let menu_style: MenuStyle = theme.style(WidgetStyle::MENU);
        let base_style = menu_style.popup_style.unwrap_or(menu_style.style);
        let key_binding_bg = menu_style.popup_right.and_then(|s| s.bg);
        let theme_disabled_bg = menu_style.popup_disabled.and_then(|s| s.bg);

        let mut chrome = drawn();
        let flags = flags(false, false);
        open_with_flags(&mut chrome, 'e', flags);
        let buffer = draw_flags(&mut chrome, flags);

        for item_idx in [UNDO, REDO] {
            let row_area = chrome.menu().popup.item_areas[item_idx];
            assert!(row_area.width > 0 && row_area.height == 1);
            for col in row_area.left()..row_area.right() {
                let style = buffer[(col, row_area.y)].style();
                assert_eq!(style.fg, base_style.fg, "col {col} fg mismatch");
                assert_eq!(style.bg, base_style.bg, "col {col} bg mismatch");
                assert!(
                    style.add_modifier.contains(Modifier::DIM),
                    "col {col} missing DIM: {style:?}"
                );
                assert!(
                    !style.add_modifier.contains(Modifier::REVERSED),
                    "col {col} has REVERSED: {style:?}"
                );
                assert!(
                    !style.add_modifier.contains(Modifier::UNDERLINED),
                    "col {col} has UNDERLINED: {style:?}"
                );
                if let Some(kb_bg) = key_binding_bg {
                    assert_ne!(style.bg, Some(kb_bg), "col {col} kept KEY_BINDING bg");
                }
                if let Some(dis_bg) = theme_disabled_bg {
                    assert_ne!(style.bg, Some(dis_bg), "col {col} used Style::DISABLED bg");
                }
            }
        }
    }

    #[test]
    fn enabled_entries_keep_active_styling_and_underlined_nav_char() {
        let theme = theme();
        let menu_style: MenuStyle = theme.style(WidgetStyle::MENU);
        let key_binding_bg = menu_style.popup_right.and_then(|s| s.bg);

        let mut chrome = drawn();
        let flags = flags(true, true);
        open_with_flags(&mut chrome, 'e', flags);
        let buffer = draw_flags(&mut chrome, flags);

        // Undo is selected by default; Redo is unselected and enabled.
        let redo_area = chrome.menu().popup.item_areas[REDO];
        for col in redo_area.left()..redo_area.right() {
            let style = buffer[(col, redo_area.y)].style();
            assert!(
                !style.add_modifier.contains(Modifier::DIM),
                "enabled Redo col {col} is DIM"
            );
            assert!(
                !style.add_modifier.contains(Modifier::REVERSED),
                "unselected Redo col {col} is REVERSED"
            );
        }

        let r_col = (redo_area.left()..redo_area.right())
            .find(|&col| buffer[(col, redo_area.y)].symbol() == "R")
            .expect("R cell in Redo");
        assert!(
            buffer[(r_col, redo_area.y)]
                .style()
                .add_modifier
                .contains(Modifier::UNDERLINED),
            "enabled Redo navigation character is not underlined"
        );

        let shortcut_col = (redo_area.left()..redo_area.right())
            .find(|&col| buffer[(col, redo_area.y)].symbol() == "C")
            .expect("Ctrl+Shift+Z cell in Redo");
        assert_eq!(
            buffer[(shortcut_col, redo_area.y)].style().bg,
            key_binding_bg,
            "enabled Redo shortcut lost KEY_BINDING background"
        );
    }

    #[test]
    fn initial_selection_lands_on_first_enabled_entry() {
        // Undo and Redo disabled, Copy as Markdown enabled -> Some(COPY_MARKDOWN) reversed.
        let mut both_off = drawn();
        let none_flags = flags(false, false);
        open_with_flags(&mut both_off, 'e', none_flags);
        let buf = draw_flags(&mut both_off, none_flags);
        assert_eq!(both_off.menu().popup.selected(), Some(COPY_MARKDOWN));
        for idx in [UNDO, REDO] {
            let area = both_off.menu().popup.item_areas[idx];
            assert!(!reversed(&buf, area.left(), area.y));
        }
        let copy_area = both_off.menu().popup.item_areas[COPY_MARKDOWN];
        assert!(reversed(&buf, copy_area.left(), copy_area.y));

        // Only Undo (and Copy as Markdown) enabled -> Some(UNDO), Undo reversed.
        let mut undo_only = drawn();
        let undo_flags = flags(true, false);
        open_with_flags(&mut undo_only, 'e', undo_flags);
        let buf = draw_flags(&mut undo_only, undo_flags);
        assert_eq!(undo_only.menu().popup.selected(), Some(UNDO));
        let undo_area = undo_only.menu().popup.item_areas[UNDO];
        let redo_area = undo_only.menu().popup.item_areas[REDO];
        assert!(reversed(&buf, undo_area.left(), undo_area.y));
        assert!(!reversed(&buf, redo_area.left(), redo_area.y));

        // Redo (and Copy as Markdown) enabled -> Some(REDO), Redo reversed and Undo not reversed.
        let mut redo_only = drawn();
        let redo_flags = flags(false, true);
        open_with_flags(&mut redo_only, 'e', redo_flags);
        let buf = draw_flags(&mut redo_only, redo_flags);
        assert_eq!(redo_only.menu().popup.selected(), Some(REDO));
        let undo_area = redo_only.menu().popup.item_areas[UNDO];
        let redo_area = redo_only.menu().popup.item_areas[REDO];
        assert!(!reversed(&buf, undo_area.left(), undo_area.y));
        assert!(reversed(&buf, redo_area.left(), redo_area.y));
    }

    #[test]
    fn switching_from_file_to_edit_normalizes_selection_on_frame_one() {
        let mut chrome = drawn();
        let flags = flags(false, true);
        open_with_flags(&mut chrome, 'f', flags);
        let _ = on_the_bar(&key(KeyCode::Down), &mut chrome);
        let _ = on_the_bar(&key(KeyCode::Down), &mut chrome);
        assert_eq!(chrome.menu().popup.selected(), Some(OPEN));

        // Switch from File to Edit and paint a single frame.
        let _ = on_the_bar(&key(KeyCode::Right), &mut chrome);
        let buf = draw_flags(&mut chrome, flags);

        assert_eq!(chrome.menu().bar.selected(), Some(EDIT));
        assert_eq!(chrome.menu().popup.selected(), Some(REDO));
        let undo_area = chrome.menu().popup.item_areas[UNDO];
        let redo_area = chrome.menu().popup.item_areas[REDO];
        assert!(!reversed(&buf, undo_area.left(), undo_area.y));
        assert!(reversed(&buf, redo_area.left(), redo_area.y));
    }

    #[test]
    fn arrows_home_and_end_respect_disabled_entries_and_keep_menu_open() {
        // Only Copy as Markdown enabled -> Up, Down, Home, End stay on Some(COPY_MARKDOWN).
        let mut copy_only = drawn();
        let none_flags = flags(false, false);
        open_with_flags(&mut copy_only, 'e', none_flags);
        assert_eq!(copy_only.menu().popup.selected(), Some(COPY_MARKDOWN));
        for code in [KeyCode::Up, KeyCode::Down, KeyCode::Home, KeyCode::End] {
            let reply = on_the_bar(&key(code), &mut copy_only);
            assert!(
                matches!(reply, Reply::Consumed),
                "{code:?} on sole Copy as Markdown"
            );
            assert!(copy_only.popup_active(), "{code:?} closed menu");
            assert_eq!(
                copy_only.menu().popup.selected(),
                Some(COPY_MARKDOWN),
                "{code:?} selected disabled entry"
            );
        }

        // Redo and Copy as Markdown enabled -> Home lands on Redo, End lands on Copy as Markdown.
        let mut redo_and_copy = drawn();
        let redo_flags = flags(false, true);
        open_with_flags(&mut redo_and_copy, 'e', redo_flags);
        assert_eq!(redo_and_copy.menu().popup.selected(), Some(REDO));
        assert!(matches!(
            on_the_bar(&key(KeyCode::End), &mut redo_and_copy),
            Reply::Repaint
        ));
        assert_eq!(redo_and_copy.menu().popup.selected(), Some(COPY_MARKDOWN));
        assert!(matches!(
            on_the_bar(&key(KeyCode::Home), &mut redo_and_copy),
            Reply::Repaint
        ));
        assert_eq!(redo_and_copy.menu().popup.selected(), Some(REDO));

        // Undo and Copy as Markdown enabled -> Home lands on Undo, End lands on Copy as Markdown.
        let mut undo_and_copy = drawn();
        let undo_flags = flags(true, false);
        open_with_flags(&mut undo_and_copy, 'e', undo_flags);
        assert_eq!(undo_and_copy.menu().popup.selected(), Some(UNDO));
        assert!(matches!(
            on_the_bar(&key(KeyCode::End), &mut undo_and_copy),
            Reply::Repaint
        ));
        assert_eq!(undo_and_copy.menu().popup.selected(), Some(COPY_MARKDOWN));
        assert!(matches!(
            on_the_bar(&key(KeyCode::Home), &mut undo_and_copy),
            Reply::Repaint
        ));
        assert_eq!(undo_and_copy.menu().popup.selected(), Some(UNDO));
    }

    #[test]
    fn enter_and_nav_keys_do_not_activate_disabled_entries() {
        // Both Undo and Redo disabled: 'u' and 'r' return Consumed and keep popup open.
        let mut none_enabled = drawn();
        let none_flags = flags(false, false);
        open_with_flags(&mut none_enabled, 'e', none_flags);
        for code in [KeyCode::Char('u'), KeyCode::Char('r')] {
            let reply = on_the_bar(&key(code), &mut none_enabled);
            assert!(matches!(reply, Reply::Consumed), "{code:?} on disabled");
            assert!(none_enabled.popup_active(), "{code:?} closed menu");
            assert_eq!(none_enabled.menu().popup.selected(), Some(COPY_MARKDOWN));
        }

        // Only Redo enabled: 'u' is consumed without closing or changing selection; 'r' activates.
        let mut redo_only = drawn();
        let redo_flags = flags(false, true);
        open_with_flags(&mut redo_only, 'e', redo_flags);
        assert!(matches!(
            on_the_bar(&key(KeyCode::Char('u')), &mut redo_only),
            Reply::Consumed
        ));
        assert!(redo_only.popup_active());
        assert_eq!(redo_only.menu().popup.selected(), Some(REDO));

        assert!(matches!(
            on_the_bar(&key(KeyCode::Char('r')), &mut redo_only),
            Reply::Act(Action::Redo)
        ));
        assert!(!redo_only.popup_active());

        // Only Undo enabled: 'r' is consumed; 'u' activates Undo.
        let mut undo_only = drawn();
        let undo_flags = flags(true, false);
        open_with_flags(&mut undo_only, 'e', undo_flags);
        assert!(matches!(
            on_the_bar(&key(KeyCode::Char('r')), &mut undo_only),
            Reply::Consumed
        ));
        assert!(undo_only.popup_active());
        assert_eq!(undo_only.menu().popup.selected(), Some(UNDO));

        assert!(matches!(
            on_the_bar(&key(KeyCode::Char('u')), &mut undo_only),
            Reply::Act(Action::Undo)
        ));
        assert!(!undo_only.popup_active());
    }

    #[test]
    fn mouse_hover_and_click_on_disabled_entries_stay_consumed_and_open() {
        // Undo and Redo disabled (selected == Some(COPY_MARKDOWN)): hover and click on Undo and Redo stay Consumed.
        let mut none_enabled = drawn();
        let none_flags = flags(false, false);
        open_with_flags(&mut none_enabled, 'e', none_flags);
        for idx in [UNDO, REDO] {
            let area = none_enabled.menu().popup.item_areas[idx];
            assert!(matches!(
                on_the_bar(&moved(area.left(), area.y), &mut none_enabled),
                Reply::Consumed
            ));
            assert_eq!(none_enabled.menu().popup.selected(), Some(COPY_MARKDOWN));
            assert!(matches!(
                on_the_bar(&click(area.left(), area.y), &mut none_enabled),
                Reply::Consumed
            ));
            assert!(none_enabled.popup_active());
            assert_eq!(none_enabled.menu().popup.selected(), Some(COPY_MARKDOWN));
        }

        // Only Redo enabled (selected == Some(REDO)): hover and click on disabled Undo do not activate Redo.
        let mut redo_only = drawn();
        let redo_flags = flags(false, true);
        open_with_flags(&mut redo_only, 'e', redo_flags);
        let undo_area = redo_only.menu().popup.item_areas[UNDO];
        assert!(matches!(
            on_the_bar(&moved(undo_area.left(), undo_area.y), &mut redo_only),
            Reply::Consumed
        ));
        assert_eq!(redo_only.menu().popup.selected(), Some(REDO));
        assert!(matches!(
            on_the_bar(&click(undo_area.left(), undo_area.y), &mut redo_only),
            Reply::Consumed
        ));
        assert!(redo_only.popup_active());
        assert_eq!(redo_only.menu().popup.selected(), Some(REDO));
    }

    #[test]
    fn home_and_end_move_between_first_and_last_enabled_entries() {
        let mut chrome = drawn();
        let both_flags = flags(true, true);
        open_with_flags(&mut chrome, 'e', both_flags);
        assert_eq!(chrome.menu().popup.selected(), Some(UNDO));

        assert!(matches!(
            on_the_bar(&key(KeyCode::End), &mut chrome),
            Reply::Repaint
        ));
        assert_eq!(chrome.menu().popup.selected(), Some(COPY_MARKDOWN));
        assert!(matches!(
            on_the_bar(&key(KeyCode::End), &mut chrome),
            Reply::Consumed
        ));
        assert_eq!(chrome.menu().popup.selected(), Some(COPY_MARKDOWN));

        assert!(matches!(
            on_the_bar(&key(KeyCode::Home), &mut chrome),
            Reply::Repaint
        ));
        assert_eq!(chrome.menu().popup.selected(), Some(UNDO));
        assert!(matches!(
            on_the_bar(&key(KeyCode::Home), &mut chrome),
            Reply::Consumed
        ));
        assert_eq!(chrome.menu().popup.selected(), Some(UNDO));
    }

    #[test]
    fn enter_activates_enabled_redo_when_undo_is_disabled() {
        let mut chrome = drawn();
        let redo_flags = flags(false, true);
        open_with_flags(&mut chrome, 'e', redo_flags);
        assert_eq!(chrome.menu().popup.selected(), Some(REDO));

        assert!(matches!(
            on_the_bar(&key(KeyCode::Enter), &mut chrome),
            Reply::Act(Action::Redo)
        ));
        assert!(!chrome.popup_active());
    }

    #[test]
    fn the_view_menu_sits_between_edit_and_help_with_all_five_entries_and_shortcuts() {
        let mut chrome = drawn();
        let bar_row = row_of(&draw(&mut chrome), 0);
        let edit_pos = bar_row.find("Edit").expect("bar shows Edit");
        let view_pos = bar_row.find("View").expect("bar shows View");
        let help_pos = bar_row.find("Help").expect("bar shows Help");
        assert!(
            edit_pos < view_pos && view_pos < help_pos,
            "View must sit between Edit and Help: {bar_row:?}"
        );

        open_with(&mut chrome, 'v');
        let frame = picture(&draw(&mut chrome));
        for expected in [
            "Center View",
            "Ctrl+F",
            "Pan Up",
            "Alt+↑",
            "Pan Down",
            "Alt+↓",
            "Pan Left",
            "Alt+←",
            "Pan Right",
            "Alt+→",
        ] {
            assert!(
                frame.contains(expected),
                "View drop-down missing {expected:?}: {frame:?}"
            );
        }
    }

    #[test]
    fn taking_each_view_menu_entry_mints_the_expected_action() {
        for (label, check) in [
            (
                "Center View",
                (|reply: &Reply| matches!(reply, Reply::Act(Action::CenterView)))
                    as fn(&Reply) -> bool,
            ),
            ("Pan Up", |reply| {
                matches!(
                    reply,
                    Reply::Act(Action::Pan { dx: 0, dy }) if *dy == -camera::PAN_STEP_Y
                )
            }),
            ("Pan Down", |reply| {
                matches!(
                    reply,
                    Reply::Act(Action::Pan { dx: 0, dy }) if *dy == camera::PAN_STEP_Y
                )
            }),
            ("Pan Left", |reply| {
                matches!(
                    reply,
                    Reply::Act(Action::Pan { dx, dy: 0 }) if *dx == -camera::PAN_STEP_X
                )
            }),
            ("Pan Right", |reply| {
                matches!(
                    reply,
                    Reply::Act(Action::Pan { dx, dy: 0 }) if *dx == camera::PAN_STEP_X
                )
            }),
        ] {
            let mut chrome = drawn();
            open_with(&mut chrome, 'v');
            let outcome = take(&mut chrome, label);
            assert!(
                check(&outcome),
                "View > {label} did not mint the expected action"
            );
            assert!(
                !chrome.popup_active(),
                "View > {label} left the drop-down open"
            );
        }
    }
}
