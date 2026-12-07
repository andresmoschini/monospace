//! The chrome's own state: the bar, the keyboard, and what a press lands on.
//!
//! **Bar focus and an open drop-down are one state** (D1 of #416): focusing the bar always opens a
//! drop-down (`is_bar() == popup_active()`), and closing it always returns the keyboard to the
//! diagram region. [`Chrome`] owns the pair so that no module can do half of it.
//!
//! **The leaf is not a meaning** (D1 of #189): a press, `F10`, `Alt` plus a label's character and
//! `Esc` move the keyboard where they are read, and none of them becomes an action. [`Target`] is
//! the one answer to where a press landed, and [`Keyboard`] is the only thing that moves the leaf.

use monospace_core::Offset;
use rat_widget::menu::MenubarState;

/// Which leaf of the chrome holds the keyboard.
///
/// **The bar and the region are the two leaves** (rule 1 of #189): the status line is not one, and
/// a control inside a leaf — a label, an entry, the dialog's button — never holds the keyboard on
/// its own. The dialog is an overlay and runs its own focus while it is up; the application's leaf
/// stays where it was, which is what makes closing the dialog give the keyboard back unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Focus {
    /// The menu bar, and the drop-down it opens: the pop-up is the bar's.
    Bar,

    /// The diagram region, border included.
    Region,
}

/// The keyboard, and the ways it moves.
///
/// **The leaf is not a meaning** (D1 of #189): a press, `F10`, `Alt` plus a label's character and
/// `Esc` move the keyboard where they are read, and none of them becomes an action. **The moves
/// are named here so that no module writes the leaf**: the bar asks for the keyboard and gives it
/// back, and a press addresses it by its target.
///
/// **A move says whether it moved**, which is what owes the frame: a key that asks for the leaf
/// already held changes nothing on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Keyboard {
    leaf: Focus,
}

impl Keyboard {
    /// A keyboard on the region, which is where an application starts (D1 of #189).
    fn region() -> Self {
        Self {
            leaf: Focus::Region,
        }
    }

    /// The leaf that holds it.
    fn leaf(self) -> Focus {
        self.leaf
    }

    /// Whether the bar holds it.
    fn is_bar(self) -> bool {
        self.leaf == Focus::Bar
    }

    /// The bar asks for the keyboard, saying whether it moved.
    fn move_to_bar(&mut self) -> bool {
        let moved = self.leaf != Focus::Bar;
        self.leaf = Focus::Bar;
        moved
    }

    /// The bar gives the keyboard back, saying whether it moved.
    fn move_to_region(&mut self) -> bool {
        let moved = self.leaf != Focus::Region;
        self.leaf = Focus::Region;
        moved
    }
}

/// The chrome's own state: the bar and the keyboard.
///
/// **Bar focus and an open drop-down are one state** (D1 of #416): focusing the bar always opens a
/// drop-down, and closing it always returns the keyboard to the region. They travel together so
/// that no handler can leave the bar focused with no drop-down open or a drop-down open without
/// focus.
pub(crate) struct Chrome {
    menu: MenubarState,

    keyboard: Keyboard,
}

impl Chrome {
    /// The chrome of an application that starts on the region (D1 of #189).
    pub(crate) fn new() -> Self {
        Self {
            menu: MenubarState::default(),
            keyboard: Keyboard::region(),
        }
    }

    /// The bar's own state, for the frame that paints it and the test that reads it.
    pub(crate) fn menu(&self) -> &MenubarState {
        &self.menu
    }

    /// The bar's own state, for the widget that answers its events and the frame that draws it.
    ///
    /// **The mutable door is the widget's and the frame's**: `rat-menu` paints and navigates the
    /// bar and its drop-down, while [`Self::open_bar`], [`Self::open_label`], and [`Self::close`]
    /// keep focus and drop-down visibility coupled.
    pub(crate) fn menu_mut(&mut self) -> &mut MenubarState {
        &mut self.menu
    }

    /// Whether the drop-down is open.
    pub(crate) fn popup_active(&self) -> bool {
        self.menu.popup_active()
    }

    /// Focuses the bar and opens the drop-down for the selected label (defaulting to `0`),
    /// returning whether focus or drop-down state changed (D1 and D2 of #416).
    pub(crate) fn open_bar(&mut self) -> bool {
        let moved = self.keyboard.move_to_bar();
        let opened = !self.menu.popup_active();
        if self.menu.bar.selected().is_none() {
            self.menu.bar.select(Some(0));
        }
        self.menu.set_popup_active(true);
        moved || opened
    }

    /// Focuses the bar and opens `label`'s drop-down, clearing stale drop-down selection when
    /// switching labels, returning whether anything changed (D3 of #416).
    pub(crate) fn open_label(&mut self, label: usize) -> bool {
        let switched = self.menu.bar.selected() != Some(label);
        if switched {
            self.menu.bar.select(Some(label));
            self.menu.popup.select(None);
        }
        self.open_bar() || switched
    }

    /// The leaf that holds the keyboard.
    pub(crate) fn leaf(&self) -> Focus {
        self.keyboard.leaf()
    }

    /// Whether the bar holds the keyboard.
    pub(crate) fn is_bar(&self) -> bool {
        self.keyboard.is_bar()
    }

    /// Moves focus for a left press at `target`, saying whether focus or drop-down state changed
    /// (D1 and D5 of #416).
    ///
    /// A press on a menu label or open drop-down opens the bar; a press anywhere else — the
    /// diagram's border, its interior, blank row-0 space, or the status bar — closes any open
    /// drop-down and returns the keyboard to the region.
    pub(crate) fn move_to(&mut self, target: Target) -> bool {
        match target {
            Target::Bar => self.open_bar(),
            Target::Border | Target::Interior(_) | Target::Nothing => self.close(),
        }
    }

    /// Closes the drop-down, clears its item selection, and returns the keyboard to the region
    /// together, returning whether anything changed (D1 of #416; rule 13 of #189).
    pub(crate) fn close(&mut self) -> bool {
        let moved = self.keyboard.move_to_region();
        let closed = self.menu.popup_active();
        self.menu.set_popup_active(false);
        self.menu.popup.select(None);
        moved || closed
    }
}

/// What a left press lands on.
///
/// **One answer, decided once.** The leaf the keyboard moves to and the cell of the drawing under
/// the pointer are two readings of the same press, so they are taken together: a rectangle cannot
/// belong to one reading and not to the other. The drop-down is asked about before the region
/// (rule 1 of #189), and the region's border is the keyboard's without being a cell of the
/// drawing (rule 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Target {
    /// A menu bar label, or the drop-down it opens.
    Bar,

    /// The region's border: the keyboard's, with no cell of the drawing under it.
    Border,

    /// The diagram's interior, at this cell of its window.
    Interior(Offset),

    /// Neither leaf: blank space on row 0, the status line, or a rectangle no frame drew into.
    Nothing,
}
