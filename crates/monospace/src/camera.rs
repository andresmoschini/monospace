//! Pure viewport, scroll-origin, and scrollbar-range calculations.
//!
//! Keeps the plane arithmetic out of [`crate::diagram_state`] so every viewport calculation can be
//! tested directly without constructing a session or terminal buffer.
//!
//! **Free `i16` camera:** the viewport origin moves freely anywhere in the `i16` plane
//! (saturating at `i16::MIN..=i16::MAX` so arithmetic never overflows). Scrollbar ranges cover
//! `footprint ∪ first_screen((0, 0), window) ∪ current_viewport(origin, window)` so bars still
//! collapse when content and viewport fit inside the first screen.

use monospace_core::{Footprint, Pos, Size};
use rat_widget::scrolled::ScrollState;
use ratatui_core::layout::Rect;

/// Horizontal keyboard pan step (2 columns per press, matching ~2:1 monospace cell aspect ratio).
pub(crate) const PAN_STEP_X: i16 = 2;

/// Vertical keyboard pan step (1 row per press).
pub(crate) const PAN_STEP_Y: i16 = 1;

/// Clamps an `i32` plane coordinate into `i16::MIN..=i16::MAX`.
#[must_use]
fn clamp_i16(value: i32) -> i16 {
    let clamped = value.clamp(i32::from(i16::MIN), i32::from(i16::MAX));
    i16::try_from(clamped).expect("value was clamped to i16 bounds")
}

/// Displaces `origin` by `(dx, dy)` using saturating `i16` arithmetic.
#[must_use]
pub(crate) fn pan_origin(origin: Pos, dx: i16, dy: i16) -> Pos {
    Pos {
        x: origin.x.saturating_add(dx),
        y: origin.y.saturating_add(dy),
    }
}

/// The canvas position at the center of a viewport window starting at `origin` with `window_size`.
#[must_use]
pub(crate) fn viewport_center(origin: Pos, window_size: Size) -> Pos {
    let half_width = i32::from(window_size.width) / 2;
    let half_height = i32::from(window_size.height) / 2;
    Pos {
        x: clamp_i16(i32::from(origin.x) + half_width),
        y: clamp_i16(i32::from(origin.y) + half_height),
    }
}

/// Whether `footprint` shares at least one cell with the viewport starting at `origin` with
/// `window_size`.
///
/// Returns `false` when `window_size` is empty along either axis.
#[must_use]
pub(crate) fn intersects_viewport(footprint: Footprint, origin: Pos, window_size: Size) -> bool {
    if window_size.width == 0 || window_size.height == 0 {
        return false;
    }
    let left = i32::from(origin.x);
    let right = left + i32::from(window_size.width) - 1;
    let top = i32::from(origin.y);
    let bottom = top + i32::from(window_size.height) - 1;

    i32::from(footprint.max.x) >= left
        && i32::from(footprint.min.x) <= right
        && i32::from(footprint.max.y) >= top
        && i32::from(footprint.min.y) <= bottom
}

/// The scroll origin that centers `footprint` in a viewport of `window_size`, or `(0, 0)` when
/// `footprint` is `None`.
#[must_use]
pub(crate) fn center_origin_for_footprint(footprint: Option<Footprint>, window_size: Size) -> Pos {
    let Some(fp) = footprint else {
        return Pos { x: 0, y: 0 };
    };

    Pos {
        x: center_axis(fp.min.x, fp.max.x, window_size.width),
        y: center_axis(fp.min.y, fp.max.y, window_size.height),
    }
}

/// Centers `[min, max]` along one axis of `window` cells, clamped to `i16` bounds.
#[must_use]
fn center_axis(min: i16, max: i16, window: u16) -> i16 {
    let lo = i32::from(min);
    let hi = i32::from(max);
    let span = hi - lo + 1;
    let win = i32::from(window);
    clamp_i16(lo + (span - win) / 2)
}

/// Adjusts `origin` by the minimal delta along each axis needed to keep `bounds` visible inside a
/// viewport of `window_size`, leaving `origin` unchanged when already visible or when `window_size`
/// is empty along an axis.
#[must_use]
pub(crate) fn ensure_bounds_visible_origin(
    origin: Pos,
    window_size: Size,
    bounds: Footprint,
) -> Pos {
    Pos {
        x: ensure_span_visible(origin.x, window_size.width, bounds.min.x, bounds.max.x),
        y: ensure_span_visible(origin.y, window_size.height, bounds.min.y, bounds.max.y),
    }
}

/// Minimal-delta 1D viewport follow for `[min, max]` inside `[origin, origin + window - 1]`.
///
/// When the span fits in `window`, clamps `origin` into `[max - window + 1, min]` so the entire
/// span lies inside the viewport. When the span is wider than `window`, clamps `origin` into
/// `[min, max - window + 1]` so the viewport stays filled by the span without jumping across it.
#[must_use]
fn ensure_span_visible(origin: i16, window: u16, min: i16, max: i16) -> i16 {
    if window == 0 {
        return origin;
    }
    let o = i32::from(origin);
    let w = i32::from(window);
    let lo = i32::from(min);
    let hi = i32::from(max);
    let aligned_end = hi - w + 1;
    let low = aligned_end.min(lo);
    let high = aligned_end.max(lo);
    clamp_i16(o.clamp(low, high))
}

/// One axis of the scrollbar range: `footprint ∪ first_screen((0, 0), window) ∪ current_viewport`.
///
/// **Scrollbars collapse when content and viewport fit the first screen**: when nothing was drawn
/// (or everything fits inside `[0, window - 1]`) and `origin == 0`, `span()` is zero so no bar is
/// drawn. When the camera pans or centers outside the first screen, the range extends to cover the
/// current viewport so the scrollbar remains coherent and allows scrolling back.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Axis {
    /// The range's first cell in the plane.
    first: i32,

    /// The range's last cell in the plane.
    last: i32,

    /// The interior's size along this axis.
    window: i32,
}

impl Axis {
    /// Builds the scrollbar range on one axis from the optional footprint `reach`, current
    /// `origin`, and `window` length.
    ///
    /// **A window of no size is no screen, and so no scrollable span**: when `window == 0`, the
    /// span is always zero regardless of footprint or origin.
    #[must_use]
    pub(crate) fn of(reach: Option<(i16, i16)>, origin: i16, window: u16) -> Self {
        let w = i32::from(window);
        let o = i32::from(origin);
        if w == 0 {
            return Self {
                first: o,
                last: o - 1,
                window: 0,
            };
        }

        let mut first = 0_i32.min(o);
        let mut last = (w - 1).max(o + w - 1);

        if let Some((fp_min, fp_max)) = reach {
            first = first.min(i32::from(fp_min));
            last = last.max(i32::from(fp_max));
        }

        Self {
            first,
            last,
            window: w,
        }
    }

    /// The first and last origin this scrollbar range covers, both included.
    #[must_use]
    fn origins(&self) -> (i32, i32) {
        if self.window == 0 {
            return (self.first, self.first);
        }
        (self.first, self.last - self.window + 1)
    }

    /// How far past the window the range reaches, which is how far the scrollbar thumb can travel.
    #[must_use]
    pub(crate) fn span(&self) -> usize {
        usize::try_from((self.last - self.first + 1 - self.window).max(0))
            .expect("a count of cells is a length")
    }

    /// Where `origin` stands, counted from the range's first cell.
    #[must_use]
    fn offset(&self, origin: i16) -> usize {
        usize::try_from(i32::from(origin) - self.first)
            .expect("the origin lies inside the range that includes the current viewport")
    }

    /// Writes `origin` and the range into a bar's own state, which is what the bar draws and what
    /// a press on it is answered against.
    pub(crate) fn place(&self, state: &mut ScrollState, origin: i16) {
        state.set_page_len(usize::try_from(self.window).expect("a window's size is a length"));
        state.set_max_offset(self.span());
        state.set_offset(self.offset(origin));
    }

    /// The origin the bar's `offset` names, clamped to this scrollbar range and `i16` bounds.
    #[must_use]
    pub(crate) fn at(&self, offset: usize) -> i16 {
        let at = self
            .first
            .saturating_add(i32::try_from(offset).unwrap_or(i32::MAX));
        let (first, last) = self.origins();
        clamp_i16(at.clamp(first, last))
    }
}

/// The two scrollbar axes from `footprint`, current `origin`, and `interior`.
#[must_use]
pub(crate) fn axes(footprint: Option<Footprint>, origin: Pos, interior: Rect) -> (Axis, Axis) {
    (
        Axis::of(
            footprint.map(|it| (it.min.x, it.max.x)),
            origin.x,
            interior.width,
        ),
        Axis::of(
            footprint.map(|it| (it.min.y, it.max.y)),
            origin.y,
            interior.height,
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pan_origin_moves_freely_and_saturates_at_i16_bounds() {
        assert_eq!(pan_origin(Pos { x: 0, y: 0 }, -2, -1), Pos { x: -2, y: -1 });
        assert_eq!(
            pan_origin(
                Pos {
                    x: i16::MIN,
                    y: i16::MIN,
                },
                -2,
                -1,
            ),
            Pos {
                x: i16::MIN,
                y: i16::MIN,
            }
        );
        assert_eq!(
            pan_origin(
                Pos {
                    x: i16::MAX,
                    y: i16::MAX,
                },
                2,
                1,
            ),
            Pos {
                x: i16::MAX,
                y: i16::MAX,
            }
        );
    }

    #[test]
    fn viewport_center_returns_origin_plus_half_window_without_overflow() {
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
                Pos { x: -10, y: -4 },
                Size {
                    width: 6,
                    height: 4,
                },
            ),
            Pos { x: -7, y: -2 }
        );
        assert_eq!(
            viewport_center(
                Pos {
                    x: i16::MAX,
                    y: i16::MAX,
                },
                Size {
                    width: 40,
                    height: 20,
                },
            ),
            Pos {
                x: i16::MAX,
                y: i16::MAX,
            }
        );
    }

    #[test]
    fn intersects_viewport_checks_overlap_and_empty_window() {
        let win = Size {
            width: 20,
            height: 10,
        };
        let origin = Pos { x: 0, y: 0 };

        // Inside [0..20, 0..10).
        let inside = Footprint {
            min: Pos { x: 2, y: 1 },
            max: Pos { x: 5, y: 3 },
        };
        assert!(intersects_viewport(inside, origin, win));

        // Partially overlapping left edge (x = -2..=0).
        let partial = Footprint {
            min: Pos { x: -2, y: 0 },
            max: Pos { x: 0, y: 2 },
        };
        assert!(intersects_viewport(partial, origin, win));

        // Completely left of viewport (max.x = -1).
        let left_outside = Footprint {
            min: Pos { x: -5, y: 0 },
            max: Pos { x: -1, y: 2 },
        };
        assert!(!intersects_viewport(left_outside, origin, win));

        // Completely right of viewport (min.x = 20).
        let right_outside = Footprint {
            min: Pos { x: 20, y: 0 },
            max: Pos { x: 24, y: 2 },
        };
        assert!(!intersects_viewport(right_outside, origin, win));

        // Completely below viewport (min.y = 10).
        let below_outside = Footprint {
            min: Pos { x: 2, y: 10 },
            max: Pos { x: 5, y: 12 },
        };
        assert!(!intersects_viewport(below_outside, origin, win));

        // Empty viewport never intersects.
        assert!(!intersects_viewport(
            inside,
            origin,
            Size {
                width: 0,
                height: 10,
            }
        ));
    }

    #[test]
    fn center_origin_for_footprint_handles_empty_small_and_large_diagrams() {
        let win = Size {
            width: 20,
            height: 10,
        };
        assert_eq!(center_origin_for_footprint(None, win), Pos { x: 0, y: 0 });

        // Small box [2..=5, 1..=3] (4x3) centered inside 20x10 -> negative origin.
        let small = Footprint {
            min: Pos { x: 2, y: 1 },
            max: Pos { x: 5, y: 3 },
        };
        assert_eq!(
            center_origin_for_footprint(Some(small), win),
            Pos { x: -6, y: -2 }
        );

        // Large diagram [0..=11, 0..=4] (12x5) centered inside 5x3.
        let large = Footprint {
            min: Pos { x: 0, y: 0 },
            max: Pos { x: 11, y: 4 },
        };
        assert_eq!(
            center_origin_for_footprint(
                Some(large),
                Size {
                    width: 5,
                    height: 3,
                },
            ),
            Pos { x: 3, y: 1 }
        );
    }

    #[test]
    fn ensure_bounds_visible_origin_adjusts_by_minimal_delta() {
        let win = Size {
            width: 20,
            height: 10,
        };
        let origin = Pos { x: 0, y: 0 };

        // Already visible: unchanged.
        let inside = Footprint {
            min: Pos { x: 2, y: 1 },
            max: Pos { x: 5, y: 3 },
        };
        assert_eq!(ensure_bounds_visible_origin(origin, win, inside), origin);

        // Crosses left and top edges: minimal negative shift.
        let top_left = Footprint {
            min: Pos { x: -3, y: -2 },
            max: Pos { x: 1, y: 0 },
        };
        assert_eq!(
            ensure_bounds_visible_origin(origin, win, top_left),
            Pos { x: -3, y: -2 }
        );

        // Crosses right and bottom edges: minimal positive shift.
        let bottom_right = Footprint {
            min: Pos { x: 18, y: 9 },
            max: Pos { x: 22, y: 12 },
        };
        assert_eq!(
            ensure_bounds_visible_origin(origin, win, bottom_right),
            Pos { x: 3, y: 3 }
        );

        // Empty viewport: unchanged.
        assert_eq!(
            ensure_bounds_visible_origin(
                origin,
                Size {
                    width: 0,
                    height: 0,
                },
                bottom_right,
            ),
            origin
        );
    }

    #[test]
    fn axis_collapses_when_content_and_viewport_fit_first_screen() {
        let axis = Axis::of(Some((2, 5)), 0, 18);
        assert_eq!(axis.span(), 0);
        assert_eq!(axis.at(0), 0);

        let empty = Axis::of(None, 0, 18);
        assert_eq!(empty.span(), 0);
        assert_eq!(empty.at(0), 0);
    }

    #[test]
    fn axis_extends_to_include_negative_and_far_origins_and_i16_limits() {
        // Panned left into negative coordinates while content fits first screen.
        let negative = Axis::of(Some((2, 5)), -4, 18);
        assert_eq!(negative.span(), 4);
        assert_eq!(negative.offset(-4), 0);
        assert_eq!(negative.at(0), -4);
        assert_eq!(negative.at(4), 0);

        // Panned past content's far end.
        let far = Axis::of(Some((0, 11)), 20, 5);
        assert_eq!(far.span(), 20);
        assert_eq!(far.offset(20), 20);
        assert_eq!(far.at(20), 20);
        assert_eq!(far.at(100), 20);

        // Extreme i16 limits do not panic.
        let min_axis = Axis::of(None, i16::MIN, 18);
        assert_eq!(min_axis.offset(i16::MIN), 0);
        assert_eq!(min_axis.at(0), i16::MIN);

        let max_axis = Axis::of(None, i16::MAX, 18);
        assert_eq!(max_axis.at(max_axis.span()), i16::MAX);
    }
}
