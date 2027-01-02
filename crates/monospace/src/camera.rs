//! Pure viewport, scroll-origin, and scrollbar-range calculations.
//!
//! Keeps the plane arithmetic out of [`crate::diagram_state`] so every viewport calculation can be
//! tested directly without constructing a session or terminal buffer.

use monospace_core::{Footprint, Pos, Size};
use rat_widget::scrolled::ScrollState;
use ratatui_core::layout::Rect;

/// The canvas position at the center of a viewport window starting at `origin` with `window_size`.
#[must_use]
pub(crate) fn viewport_center(origin: Pos, window_size: Size) -> Pos {
    Pos {
        x: origin.x + window_size.width.cast_signed() / 2,
        y: origin.y + window_size.height.cast_signed() / 2,
    }
}

/// One axis of the content the view may show: the first and last cell it reaches in the plane, and
/// the window it is shown through (D1).
///
/// **The content is the drawing's footprint union the first screen** — the window at `(0, 0)`,
/// which is where the view opens. So the content reaches left of or above the origin only where the
/// drawing does, and its last cell is never before the first screen's: a drawing away from `(0, 0)`
/// still opens on the first screen, and one that stamped nothing leaves the content as that screen,
/// which does not scroll.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Axis {
    /// The content's first cell in the plane.
    first: i32,

    /// The content's last cell in the plane.
    last: i32,

    /// The interior's size along this axis.
    window: i32,
}

impl Axis {
    /// The content `footprint` and the first screen make on one axis, `reach` being the footprint's
    /// first and last cell there and `None` while nothing has been drawn.
    ///
    /// **A window of no size is no screen, and so no content**: the first screen's last cell is the
    /// window's own minus one, which is before `(0, 0)` when there is no window, and that is what
    /// leaves the span at zero rather than at the one cell the corner alone would make.
    #[must_use]
    pub(crate) fn of(reach: Option<(i16, i16)>, window: u16) -> Self {
        let window = i32::from(window);
        let (first, last) = match reach {
            Some((first, last)) => (i32::from(first), i32::from(last)),
            None => (0, window - 1),
        };

        Self {
            first: first.min(0),
            last: last.max(window - 1),
            window,
        }
    }

    /// The first and last origin D1 allows, both included.
    ///
    /// **Computed in `i32`**, because `last - window + 1` leaves an `i16` at the plane's own corner,
    /// and the `max` is what keeps a content smaller than the window still opening at `(0, 0)`.
    #[must_use]
    fn origins(&self) -> (i32, i32) {
        (self.first, (self.last - self.window + 1).max(0))
    }

    /// `origin` put at the nearest value of that range, which is what every frame does with it.
    #[must_use]
    pub(crate) fn clamp(&self, origin: i16) -> i16 {
        let (first, last) = self.origins();
        let at = i32::from(origin).clamp(first, last);

        i16::try_from(at).expect("a cell of the content fits the plane it was measured in")
    }

    /// How far past the window the content reaches, which is how far the view can travel.
    #[must_use]
    pub(crate) fn span(&self) -> usize {
        usize::try_from((self.last - self.first + 1 - self.window).max(0))
            .expect("a count of cells is a length")
    }

    /// Where `origin` stands, counted from the content's first cell.
    #[must_use]
    fn offset(&self, origin: i16) -> usize {
        usize::try_from(i32::from(origin) - self.first)
            .expect("the origin lies in the content, so it is never before it")
    }

    /// Writes `origin` and the content into a bar's own state, which is what the bar draws and what
    /// a press on it is answered against.
    pub(crate) fn place(&self, state: &mut ScrollState, origin: i16) {
        state.set_page_len(usize::try_from(self.window).expect("a window's size is a length"));
        state.set_max_offset(self.span());
        state.set_offset(self.offset(origin));
    }

    /// The origin the bar's `offset` names, put at the nearest value the range allows.
    ///
    /// **The bar's answer is not clamped before it arrives**: the helper maps the track's cells over
    /// the content's reach — `pos = row - base - 1` over `span = length - 2` — so a press on the
    /// track's last cell names the span itself, which is the furthest offset there is, and only a
    /// drag that carries the pointer past the track names more: nothing stops it at the area the
    /// drag began in. `set_offset` writes what it is given without limiting it, so the offset names
    /// an origin and the origin's range is what says where a view of nothing can still stand.
    #[must_use]
    pub(crate) fn at(&self, offset: usize) -> i16 {
        let at = self
            .first
            .saturating_add(i32::try_from(offset).unwrap_or(i32::MAX));
        let (first, last) = self.origins();
        let at = at.clamp(first, last);

        i16::try_from(at).expect("a cell of the content fits the plane it was measured in")
    }
}

/// The two axes of the content, from a footprint and the window it is shown through.
#[must_use]
pub(crate) fn axes(footprint: Option<Footprint>, interior: Rect) -> (Axis, Axis) {
    (
        Axis::of(footprint.map(|it| (it.min.x, it.max.x)), interior.width),
        Axis::of(footprint.map(|it| (it.min.y, it.max.y)), interior.height),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viewport_center_returns_origin_plus_half_window() {
        assert_eq!(
            viewport_center(
                Pos { x: 0, y: 0 },
                Size {
                    width: 20,
                    height: 10,
                },
            ),
            Pos { x: 10, y: 5 }
        );
        assert_eq!(
            viewport_center(
                Pos { x: 6, y: 2 },
                Size {
                    width: 5,
                    height: 3,
                },
            ),
            Pos { x: 8, y: 3 }
        );
    }

    #[test]
    fn axis_collapses_when_content_fits_first_screen() {
        let axis = Axis::of(Some((2, 5)), 18);
        assert_eq!(axis.span(), 0);
        assert_eq!(axis.clamp(0), 0);
        assert_eq!(axis.at(0), 0);
    }

    #[test]
    fn axis_tracks_reach_beyond_window() {
        let axis = Axis::of(Some((0, 11)), 5);
        assert_eq!(axis.span(), 7);
        assert_eq!(axis.clamp(-5), 0);
        assert_eq!(axis.clamp(20), 7);
        assert_eq!(axis.at(3), 3);
        assert_eq!(axis.at(100), 7);
    }
}
