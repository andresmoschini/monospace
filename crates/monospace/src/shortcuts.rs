//! The table of the shortcuts the application answers to, and how far each one reaches.
//!
//! **The framework does not route them.** The menu shows the shortcut of an entry on the right of
//! it, and `rat-menu` says of that text that _"Hotkey handling is not included in this crate"_:
//! the shortcut is drawn by the widget and answered to by the application. The two are two
//! places that can disagree, and joining them is not this slice's work — it is #180's, where the
//! first command that needs a name arrives.
//!
//! **The framework's own keys are not here.** The navigation character that opens a drop-down,
//! the arrows that move it, `Enter` that takes an entry and `Esc` that closes it belong to the
//! menu widget, which answers to them without asking anybody. What is here is what the
//! application answers to on its own.
//!
//! **A shortcut that must not be consumed says so in the table, and not in an `if` somewhere
//! else.** The forced exit is the case: it has to be answered before the chrome, because a
//! drop-down may be open and an open drop-down holds the keyboard, and a forced exit that reached
//! it as a key would be answered by the widget. Which of the two reaches a shortcut has is a
//! column of the table, so the difference between the way out and the forced exit is a row the
//! reader sees, and the test that the promise holds walks the table rather than naming the key.

use ratatui_crossterm::crossterm::event::{Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};

use crate::camera;
use crate::vocabulary::{Action, Reply};

/// How far a shortcut reaches into the order the handlers are asked in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reach {
    /// **Nobody may consume it.** Answered before any handler, whatever the state is: not even an
    /// open drop-down, which holds the keyboard, is asked first.
    Always,

    /// Only if no handler wanted it. Answered after the last of them, so a key the chrome uses is
    /// the chrome's.
    Unclaimed,
}

/// One key combination: the key code and the exact modifiers that accompany it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct KeyChord {
    /// The key.
    key: KeyCode,

    /// The modifiers that go with it, and no others.
    modifiers: KeyModifiers,
}

impl KeyChord {
    const fn new(key: KeyCode, modifiers: KeyModifiers) -> Self {
        Self { key, modifiers }
    }

    fn matches(self, key: &KeyEvent) -> bool {
        self.key == key.code && self.modifiers == key.modifiers
    }

    #[cfg(test)]
    fn event(self) -> Event {
        Event::Key(KeyEvent::new(self.key, self.modifiers))
    }

    #[cfg(test)]
    fn format(self) -> String {
        let mut text = String::new();
        if self.modifiers.contains(KeyModifiers::CONTROL) {
            text.push_str("Ctrl+");
        }
        if self.modifiers.contains(KeyModifiers::ALT) {
            text.push_str("Alt+");
        }
        if self.modifiers.contains(KeyModifiers::SHIFT) {
            text.push_str("Shift+");
        }
        match self.key {
            KeyCode::Char(character) => {
                text.push(character.to_ascii_uppercase());
                text
            }
            KeyCode::Up => {
                text.push('↑');
                text
            }
            KeyCode::Down => {
                text.push('↓');
                text
            }
            KeyCode::Left => {
                text.push('←');
                text
            }
            KeyCode::Right => {
                text.push('→');
                text
            }
            _ => panic!("a shortcut that is not a character or arrow has no notation yet"),
        }
    }
}

/// One shortcut: its primary key combination, optional aliases, what it means, and how far it
/// reaches.
struct Shortcut {
    /// The primary key combination, drawn beside the menu entry.
    primary: KeyChord,

    /// Optional alternative key combinations that carry the same meaning at the same reach.
    aliases: &'static [KeyChord],

    /// What the key answers.
    ///
    /// **No row is a screen change**: a key answers with a meaning or with an exit, and the frame
    /// being owed again is not something a person asks for. The table holds no such row; the type
    /// cannot say so.
    reply: Reply,

    /// How far it reaches into the order the handlers are asked in.
    reach: Reach,
}

impl Shortcut {
    fn chords(&self) -> impl Iterator<Item = KeyChord> + '_ {
        std::iter::once(self.primary).chain(self.aliases.iter().copied())
    }

    fn matches(&self, key: &KeyEvent) -> bool {
        self.chords().any(|chord| chord.matches(key))
    }
}

/// The shortcuts the application answers to.
///
/// **The rows differ in one column, and that column is the whole of the precedence.** The forced
/// exit is answered before anything, and the other four after everything: they are the same
/// mechanism with a different scope, rather than one mechanism per row and an `if` somewhere else.
/// The undo and the redo are `Unclaimed` because they are not the chrome's to swallow: which keys
/// the chrome keeps is the focus rule #189 owns, and neither of the two is one of the bar's own
/// (D3 of #181).
///
/// **A slice rather than an array of a counted length**: the count of an array is a number beside
/// the rows it counts, and a row added without it is an error the compiler reports about the wrong
/// thing.
const SHORTCUTS: &[Shortcut] = &[
    // **The shifted character, not `q` with `SHIFT` set**, as the redo row below explains: a
    // terminal that reports the combination at all reports the character the shift produces with
    // `Control` and `Shift` set, and one that folds the shift reports `Ctrl+Q`, the way out, rather
    // than a dead key.
    Shortcut {
        primary: KeyChord::new(
            KeyCode::Char('Q'),
            KeyModifiers::CONTROL.union(KeyModifiers::SHIFT),
        ),
        aliases: &[],
        reply: Reply::force_quit(),
        reach: Reach::Always,
    },
    Shortcut {
        primary: KeyChord::new(KeyCode::Char('n'), KeyModifiers::CONTROL),
        aliases: &[],
        reply: Reply::Act(Action::New),
        reach: Reach::Unclaimed,
    },
    Shortcut {
        primary: KeyChord::new(KeyCode::Char('o'), KeyModifiers::CONTROL),
        aliases: &[],
        reply: Reply::Act(Action::Open),
        reach: Reach::Unclaimed,
    },
    Shortcut {
        primary: KeyChord::new(KeyCode::Char('s'), KeyModifiers::CONTROL),
        aliases: &[],
        reply: Reply::Act(Action::Save),
        reach: Reach::Unclaimed,
    },
    Shortcut {
        primary: KeyChord::new(KeyCode::Char('q'), KeyModifiers::CONTROL),
        aliases: &[],
        reply: Reply::quit(),
        reach: Reach::Unclaimed,
    },
    Shortcut {
        primary: KeyChord::new(KeyCode::Char('z'), KeyModifiers::CONTROL),
        aliases: &[],
        reply: Reply::Act(Action::Undo),
        reach: Reach::Unclaimed,
    },
    // **The shifted character, not `z` with `SHIFT` set.** A terminal that reports the
    // combination at all reports it as the character the shift produces with `Control` and `Shift`
    // set; and one that folds the shift into the control character reports the undo instead, which
    // is the cost D1 of #181 names. The two rows are told apart by the character.
    Shortcut {
        primary: KeyChord::new(
            KeyCode::Char('Z'),
            KeyModifiers::CONTROL.union(KeyModifiers::SHIFT),
        ),
        aliases: &[KeyChord::new(KeyCode::Char('y'), KeyModifiers::CONTROL)],
        reply: Reply::Act(Action::Redo),
        reach: Reach::Unclaimed,
    },
    // **The shifted character, not `m` with `SHIFT` set**, matching `Ctrl+Shift+Z` and
    // `Ctrl+Shift+Q` above; `Alt+M` provides a terminal-safe alias when `Ctrl+Shift+M` is folded.
    Shortcut {
        primary: KeyChord::new(
            KeyCode::Char('M'),
            KeyModifiers::CONTROL.union(KeyModifiers::SHIFT),
        ),
        aliases: &[KeyChord::new(KeyCode::Char('m'), KeyModifiers::ALT)],
        reply: Reply::Act(Action::CopyMarkdown),
        reach: Reach::Unclaimed,
    },
    Shortcut {
        primary: KeyChord::new(KeyCode::Char('j'), KeyModifiers::CONTROL),
        aliases: &[],
        reply: Reply::Act(Action::OpenAiContextual),
        reach: Reach::Unclaimed,
    },
    Shortcut {
        primary: KeyChord::new(KeyCode::Char('f'), KeyModifiers::CONTROL),
        aliases: &[],
        reply: Reply::Act(Action::CenterView),
        reach: Reach::Unclaimed,
    },
    Shortcut {
        primary: KeyChord::new(KeyCode::Up, KeyModifiers::ALT),
        aliases: &[],
        reply: Reply::Act(Action::Pan {
            dx: 0,
            dy: -camera::PAN_STEP_Y,
        }),
        reach: Reach::Unclaimed,
    },
    Shortcut {
        primary: KeyChord::new(KeyCode::Down, KeyModifiers::ALT),
        aliases: &[],
        reply: Reply::Act(Action::Pan {
            dx: 0,
            dy: camera::PAN_STEP_Y,
        }),
        reach: Reach::Unclaimed,
    },
    Shortcut {
        primary: KeyChord::new(KeyCode::Left, KeyModifiers::ALT),
        aliases: &[],
        reply: Reply::Act(Action::Pan {
            dx: -camera::PAN_STEP_X,
            dy: 0,
        }),
        reach: Reach::Unclaimed,
    },
    Shortcut {
        primary: KeyChord::new(KeyCode::Right, KeyModifiers::ALT),
        aliases: &[],
        reply: Reply::Act(Action::Pan {
            dx: camera::PAN_STEP_X,
            dy: 0,
        }),
        reach: Reach::Unclaimed,
    },
];

/// What the event means to a shortcut answered before any handler.
///
/// This is the one `callbacks` asks first, before the chrome. A resize never reaches it: that is
/// answered before anything is routed.
pub(crate) fn handle_always(event: &Event) -> Reply {
    handle(event, Reach::Always)
}

/// What the event means to a shortcut nobody has claimed.
///
/// This is the one `callbacks` asks last, after the chrome.
pub(crate) fn handle_unclaimed(event: &Event) -> Reply {
    handle(event, Reach::Unclaimed)
}

/// What the event means to a shortcut of this reach.
///
/// **A shortcut is the combination it shows and not another one**, and it answers to that
/// combination at its own reach: `Ctrl+Q` is the way out, `Q` is neither, and `Ctrl+Shift+Q` is
/// the forced exit — the three are told apart by the character. A release and a repeat are not a
/// press, so none of them answers.
fn handle(event: &Event, reach: Reach) -> Reply {
    let Event::Key(key) = event else {
        return Reply::Ignored;
    };

    if key.kind != KeyEventKind::Press {
        return Reply::Ignored;
    }

    SHORTCUTS
        .iter()
        .find(|shortcut| shortcut.reach == reach && shortcut.matches(key))
        .map_or(Reply::Ignored, |shortcut| shortcut.reply.clone())
}

/// The events that trigger the shortcuts of `reach`.
///
/// **They exist for the tests that the promise holds** — that a shortcut of a reach answers where
/// the order says it does — and they are compiled for tests alone: a test that named the keys
/// would stop covering the next shortcut added to the table.
#[cfg(test)]
fn events_at(reach: Reach) -> Vec<Event> {
    SHORTCUTS
        .iter()
        .filter(|shortcut| shortcut.reach == reach)
        .flat_map(Shortcut::chords)
        .map(KeyChord::event)
        .collect()
}

/// The events that trigger the shortcuts answered before any handler.
#[cfg(test)]
pub(crate) fn events_answered_first() -> Vec<Event> {
    events_at(Reach::Always)
}

/// The events that trigger the shortcuts nobody has claimed.
#[cfg(test)]
pub(crate) fn events_unclaimed() -> Vec<Event> {
    events_at(Reach::Unclaimed)
}

/// How every active shortcut (primary and alias) is written for a reader: `Ctrl+`, `Alt+`, and
/// then `Shift+`, in that order, then the character the key carries in upper case (or arrow glyph).
///
/// Compiled for tests alone: it is what holds the README's table to this one. A row that is not a
/// character is refused rather than given a `Debug` name nobody chose — the next row of that kind
/// has to decide what it reads as, which is the moment to think about it.
#[cfg(test)]
pub(crate) fn documented() -> Vec<String> {
    SHORTCUTS
        .iter()
        .flat_map(Shortcut::chords)
        .map(KeyChord::format)
        .collect()
}

/// How each primary shortcut is written for the menu bar.
#[cfg(test)]
fn primary_documented() -> Vec<String> {
    SHORTCUTS
        .iter()
        .map(|shortcut| shortcut.primary.format())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui_crossterm::crossterm::event::{
        KeyCode, KeyEvent, KeyEventKind, KeyModifiers, MouseButton, MouseEvent, MouseEventKind,
    };

    fn key(code: KeyCode, modifiers: KeyModifiers) -> Event {
        Event::Key(KeyEvent::new(code, modifiers))
    }

    /// Hands the event to the entry point of one reach, the way `callbacks` does.
    fn handle_at(event: &Event, reach: Reach) -> Reply {
        match reach {
            Reach::Always => handle_always(event),
            Reach::Unclaimed => handle_unclaimed(event),
        }
    }

    #[test]
    fn the_way_out_is_the_shortcut_the_menu_shows() {
        let event = key(KeyCode::Char('q'), KeyModifiers::CONTROL);

        assert!(matches!(
            handle_unclaimed(&event),
            Reply::Quit { forced: false }
        ));
    }

    /// **The two ways out differ in their reach, and that is the decision.** The forced exit is
    /// answered before anything and the way out after everything, so neither answers at the other
    /// one's reach.
    #[test]
    fn the_forced_exit_is_answered_first_and_the_way_out_last() {
        let forced_exit = key(
            KeyCode::Char('Q'),
            KeyModifiers::CONTROL.union(KeyModifiers::SHIFT),
        );
        let way_out = key(KeyCode::Char('q'), KeyModifiers::CONTROL);

        assert!(matches!(
            handle_always(&forced_exit),
            Reply::Quit { forced: true }
        ));
        assert!(matches!(
            handle_unclaimed(&way_out),
            Reply::Quit { forced: false }
        ));
        assert!(
            matches!(handle_unclaimed(&forced_exit), Reply::Ignored),
            "the forced exit answered after the chrome"
        );
        assert!(
            matches!(handle_always(&way_out), Reply::Ignored),
            "the way out answered before the chrome"
        );
    }

    #[test]
    fn a_shortcut_answers_to_nothing_but_a_press() {
        for shortcut in SHORTCUTS {
            for chord in shortcut.chords() {
                for kind in [KeyEventKind::Release, KeyEventKind::Repeat] {
                    let event =
                        Event::Key(KeyEvent::new_with_kind(chord.key, chord.modifiers, kind));

                    assert!(
                        matches!(handle_at(&event, shortcut.reach), Reply::Ignored),
                        "{:?} ({kind:?}) was not ignored",
                        chord.key
                    );
                }
            }
        }
    }

    /// **A shortcut is the combination it shows and not another one.** Every combination a terminal
    /// can report other than the row's own is handed to its reach, and none of them answers.
    ///
    /// **The alternatives are walked rather than named**: the walk has to contain the empty set,
    /// and a row with two modifiers has to be handed the ones it does not have — a hand-written
    /// list of single modifiers would try neither.
    #[test]
    fn a_shortcut_is_the_combination_it_shows_and_not_another_one() {
        for shortcut in SHORTCUTS {
            for chord in shortcut.chords() {
                for modifiers in combinations_but(chord.modifiers) {
                    assert!(
                        matches!(
                            handle_at(&key(chord.key, modifiers), shortcut.reach),
                            Reply::Ignored
                        ),
                        "{:?} with modifiers {modifiers:?} was not ignored",
                        chord.key
                    );
                }
            }
        }

        let another_key = key(KeyCode::Char('x'), KeyModifiers::CONTROL);
        assert!(matches!(handle_unclaimed(&another_key), Reply::Ignored));
    }

    /// Every combination of the modifiers a terminal reports for these keys, other than `own`.
    fn combinations_but(own: KeyModifiers) -> Vec<KeyModifiers> {
        let mut combinations = Vec::new();

        for shift in [false, true] {
            for control in [false, true] {
                for alt in [false, true] {
                    let mut modifiers = KeyModifiers::NONE;
                    modifiers.set(KeyModifiers::SHIFT, shift);
                    modifiers.set(KeyModifiers::CONTROL, control);
                    modifiers.set(KeyModifiers::ALT, alt);

                    if modifiers != own {
                        combinations.push(modifiers);
                    }
                }
            }
        }

        combinations
    }

    #[test]
    fn a_key_that_is_not_a_shortcut_is_not_an_action() {
        let event = Event::Mouse(MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: 0,
            row: 0,
            modifiers: KeyModifiers::NONE,
        });

        for reach in [Reach::Always, Reach::Unclaimed] {
            assert!(matches!(handle_at(&event, reach), Reply::Ignored));
        }
    }

    /// The primary string every one of these keys is written as, which the menu draws.
    #[test]
    fn the_shortcuts_read_as_the_menu_draws_them() {
        assert_eq!(
            primary_documented(),
            [
                "Ctrl+Shift+Q",
                "Ctrl+N",
                "Ctrl+O",
                "Ctrl+S",
                "Ctrl+Q",
                "Ctrl+Z",
                "Ctrl+Shift+Z",
                "Ctrl+Shift+M",
                "Ctrl+J",
                "Ctrl+F",
                "Alt+↑",
                "Alt+↓",
                "Alt+←",
                "Alt+→",
            ]
        );
    }

    /// Every documented shortcut includes all primary chords and any aliases.
    #[test]
    fn documented_includes_primary_and_alias_shortcuts() {
        assert_eq!(
            documented(),
            [
                "Ctrl+Shift+Q",
                "Ctrl+N",
                "Ctrl+O",
                "Ctrl+S",
                "Ctrl+Q",
                "Ctrl+Z",
                "Ctrl+Shift+Z",
                "Ctrl+Y",
                "Ctrl+Shift+M",
                "Alt+M",
                "Ctrl+J",
                "Ctrl+F",
                "Alt+↑",
                "Alt+↓",
                "Alt+←",
                "Alt+→",
            ]
        );
    }

    #[test]
    fn view_shortcuts_are_unclaimed_and_carry_expected_steps() {
        assert!(matches!(
            handle_unclaimed(&key(KeyCode::Char('f'), KeyModifiers::CONTROL)),
            Reply::Act(Action::CenterView)
        ));
        assert!(matches!(
            handle_always(&key(KeyCode::Char('f'), KeyModifiers::CONTROL)),
            Reply::Ignored
        ));

        for (code, expected_dx, expected_dy) in [
            (KeyCode::Up, 0, -camera::PAN_STEP_Y),
            (KeyCode::Down, 0, camera::PAN_STEP_Y),
            (KeyCode::Left, -camera::PAN_STEP_X, 0),
            (KeyCode::Right, camera::PAN_STEP_X, 0),
        ] {
            let event = key(code, KeyModifiers::ALT);
            assert!(
                matches!(
                    handle_unclaimed(&event),
                    Reply::Act(Action::Pan { dx, dy }) if dx == expected_dx && dy == expected_dy
                ),
                "Alt+{code:?} did not produce expected Pan({expected_dx}, {expected_dy})"
            );
            assert!(
                matches!(handle_always(&event), Reply::Ignored),
                "Alt+{code:?} must not fire at Reach::Always"
            );
        }
    }

    #[test]
    fn ctrl_y_is_an_unclaimed_alias_for_redo() {
        let ctrl_y = key(KeyCode::Char('y'), KeyModifiers::CONTROL);

        assert!(matches!(
            handle_unclaimed(&ctrl_y),
            Reply::Act(Action::Redo)
        ));
        assert!(matches!(handle_always(&ctrl_y), Reply::Ignored));
    }

    #[test]
    fn ctrl_shift_m_and_alt_m_are_unclaimed_copy_markdown_shortcuts() {
        let ctrl_shift_m = key(
            KeyCode::Char('M'),
            KeyModifiers::CONTROL.union(KeyModifiers::SHIFT),
        );
        let alt_m = key(KeyCode::Char('m'), KeyModifiers::ALT);

        for event in [ctrl_shift_m, alt_m] {
            assert!(matches!(
                handle_unclaimed(&event),
                Reply::Act(Action::CopyMarkdown)
            ));
            assert!(matches!(handle_always(&event), Reply::Ignored));
        }
    }
}
