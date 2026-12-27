//! The contract tests for the editing layer, one per rule of
//! [`specs/197-an-editing-layer-above-the-diagram-model.md`](../../../specs/197-an-editing-layer-above-the-diagram-model.md)'s
//! `## Behavior`, named after the rule each one holds.
//!
//! **Everything here is asserted on a picture**, which is what a caller sees and what the model's
//! worked example is written in. Comparing figures would be a claim about a value nothing outside
//! this crate can see, and comparing a session's diagram against a diagram's would only say the
//! session hands back what it was given.
//!
//! **Two kinds of window are in use and neither is sampled.** `EXAMPLE` is the specification's
//! own `window(8, 3)`, which is exactly wide enough for a four-cell box and a displacement of
//! four, and the worked example in that document is reproduced here number for number. `FIXTURE`
//! is wider and taller because the fixture has two boxes and a connector under them.

use std::num::NonZeroU16;

use monospace_core::{
    Buffer, Direction, Glyph, GlyphCatalog, Orientation, Pos, Size, Stroke, Terminal, Text, Window,
    render,
};
use monospace_diagram::{
    Anchor, Delta, Diagram, End, Endpoint, EndpointAt, Reference, Shape, ShapeId,
};
use monospace_editing::{
    Affected, Command, CommandError, MAX_BATCH_DEPTH, PerformOutcome, PreviewOutcome, Session,
};

/// The specification's window: `window(8, 3)`, wide enough for a four-cell box at the origin and
/// for the same box four cells to the right, which is the largest displacement the worked example
/// uses.
const EXAMPLE: Size = Size {
    width: 8,
    height: 3,
};

/// The window the fixture is drawn in: two boxes on the first three rows and a connector under
/// them.
const FIXTURE: Size = Size {
    width: 12,
    height: 6,
};

/// The origin every window here starts at, so a picture is a window's worth of rows and columns
/// measured from the same place.
const ORIGIN: Pos = Pos { x: 0, y: 0 };

/// The box at the origin, in [`EXAMPLE`]. **The rows carry four cells of padding** because the
/// window is eight wide and a four-cell box leaves the other four blank — written out here so the
/// literals below say which figure they show rather than how wide the window is.
const AS_WRITTEN: &str = "┌──┐    \n│  │    \n└──┘    \n";

/// The same box four cells to the right, which is the displacement the specification's worked
/// example uses and the widest one that fits [`EXAMPLE`] whole.
const FOUR_RIGHT: &str = "    ┌──┐\n    │  │\n    └──┘\n";

/// The same box two cells left of [`AS_WRITTEN`] — three cells in, so the window pads it on the
/// right rather than on the left.
const ONE_RIGHT: &str = "   ┌──┐ \n   │  │ \n   └──┘ \n";

/// The same box two cells right of [`FOUR_RIGHT`], whose last two columns fall outside the window
/// and are not drawn at all — which is why this picture is narrower rather than padded.
const SIX_RIGHT: &str = "      ┌─\n      │ \n      └─\n";

/// An identity of the ordinal `ordinal`, which is how every test below names a figure.
fn id(ordinal: u16) -> ShapeId {
    ShapeId::new(NonZeroU16::new(ordinal).expect("no test names zero"))
}

/// The box the specification's example calls `small_box(0, 0, no fill)`: four cells by three, no
/// interior, drawn in the light table.
fn small_box(at: Pos) -> Shape {
    Shape::Box {
        at,
        size: Size {
            width: 4,
            height: 3,
        },
        stroke: Stroke::from("light"),
        fill: None,
        text: None,
    }
}

/// The smallest a box shrinks to: a `2×2`, under which `BoxShape` draws nothing.
fn smallest_box(at: Pos) -> Shape {
    Shape::Box {
        at,
        size: Size {
            width: 2,
            height: 2,
        },
        stroke: Stroke::from("light"),
        fill: None,
        text: None,
    }
}

/// A diagram holding one of the boxes above and nothing else, so its `add` hands back `1`.
fn one_box(at: Pos) -> Diagram {
    Diagram::new().add(small_box(at)).0
}

/// The drawing of `diagram` into a fresh window of `size`.
///
/// A window of its own every time, because a caller repaints on every event and the claim under
/// test is never about a buffer left over from an earlier one.
fn picture_in(diagram: &Diagram, size: Size) -> String {
    let mut buffer = Buffer::new(Window {
        origin: ORIGIN,
        size,
    });
    diagram.draw(&mut buffer);
    render(&buffer, &GlyphCatalog::light(), buffer.window())
}

/// The drawing of what `session` holds, in the window the specification's example is drawn in.
fn picture(session: &Session) -> String {
    picture_in(session.diagram(), EXAMPLE)
}

/// The drawing of `diagram` the specification's example calls the first picture.
fn example_picture(diagram: &Diagram) -> String {
    picture_in(diagram, EXAMPLE)
}

/// What `command` leaves behind, in the window the fixture is drawn in.
fn after(command: &Command) -> String {
    let session = Session::new(the_fixture()).perform(command.clone());
    picture_in(session.diagram(), FIXTURE)
}

/// What the diagram's own operation leaves behind, over the same fixture.
///
/// **Taken as a function rather than written out four times**, so the two sides of the comparison
/// are the command and the operation and not a restatement of the command written in the diagram's
/// vocabulary, which would make the test agree with itself.
fn after_operating(on_diagram: impl FnOnce(&Diagram) -> Diagram) -> String {
    let diagram = the_fixture();
    picture_in(&on_diagram(&diagram), FIXTURE)
}

/// A diagram with something for every command to act on: two overlapping boxes, where the order
/// decides a shared cell, and a connector whose two ends are both plain points, where hanging one
/// from a side shows.
fn the_fixture() -> Diagram {
    let mut diagram = Diagram::new();
    diagram = diagram.add(small_box(ORIGIN)).0;
    diagram = diagram
        .add(Shape::Box {
            at: Pos { x: 2, y: 0 },
            size: Size {
                width: 4,
                height: 3,
            },
            stroke: Stroke::from("heavy"),
            fill: None,
            text: None,
        })
        .0;
    diagram = diagram
        .add(Shape::Connector {
            from: Endpoint::absolute(Pos { x: 0, y: 4 }, Direction::Right, Terminal::Arm),
            to: Endpoint::absolute(
                Pos { x: 8, y: 4 },
                Direction::Left,
                Terminal::Glyph {
                    glyph: Glyph::new("▶").expect("\"▶\" is one glyph"),
                },
            ),
            stroke: Stroke::from("light"),
        })
        .0;
    diagram
}

/// A figure the fixture does not hold, added by whichever test needs `add` to answer.
fn an_extra_box() -> Shape {
    Shape::Box {
        at: Pos { x: 6, y: 5 },
        size: Size {
            width: 2,
            height: 1,
        },
        stroke: Stroke::from("light"),
        fill: None,
        text: None,
    }
}

/// Rule 1 — the diagram a session holds is the one it was created over.
///
/// **The diagram is taken by value and the caller's copy is a diagram of its own.** Changed however
/// the caller likes afterwards, and the session neither follows it nor is reached by it: what is
/// asserted is that the two are two diagrams, which is the difference between a session owning a
/// diagram and a session sharing one.
#[test]
fn a_session_owns_the_diagram_it_was_created_over() {
    let the_callers_own = one_box(ORIGIN);
    let session = Session::new(the_callers_own.clone());

    assert_eq!(
        picture(&session),
        example_picture(&the_callers_own),
        "a session over a diagram draws that diagram"
    );

    let theirs = the_callers_own.forward(id(1)).remove(id(1));

    assert_ne!(
        picture_in(&theirs, EXAMPLE),
        example_picture(&the_callers_own),
        "the caller's own copy did change"
    );
    assert_eq!(
        picture(&session),
        example_picture(&the_callers_own),
        "and the session, which was given the diagram by value, did not follow it"
    );
}

/// Rule 2 — the diagram a session owns is changed only by a command performed against it.
///
/// **Two sessions over equal diagrams, one command performed on one of them.** What is held back is
/// that the command reached the session it was given and not some diagram both of them share:
/// there is nothing behind the diagram for it to reach through, and this is what a shared handle
/// would look like.
#[test]
fn the_diagram_changes_only_by_a_command_performed_on_it() {
    let given_nothing = Session::new(one_box(ORIGIN));
    let given = given_nothing.perform(Command::Move {
        id: id(1),
        by: Delta { dx: 4, dy: 0 },
    });

    assert_eq!(
        picture(&given_nothing),
        AS_WRITTEN,
        "the session the command was not given still holds what it was created over"
    );
    assert_eq!(
        picture(&given),
        FOUR_RIGHT,
        "and the one it was given moved by four"
    );
}

/// Rule 10 — no method of a session changes the session it was given.
///
/// **Every public method of `Session`, taken as a value of its exact signature.** What this pins is
/// each one, so a method that took `&mut self` or that returned nothing where it returns a session
/// now fails here. **There is no `Command::perform` in the list because there is no such method:**
/// a command is handed to a session and the way in is one method rather than two, which is the
/// change this list exists to record.
///
/// What this does not pin is the absence of a method added later, which no test written against a
/// type can see; the `compile_fail` documentation example on [`Session`] carries that half, and
/// neither of the two is a substitute for reading the surface.
#[test]
fn no_session_method_changes_the_session_it_was_given() {
    let _: fn(Diagram) -> Session = Session::new;
    let _: for<'a> fn(&'a Session) -> &'a Diagram = Session::diagram;
    let _: fn(&Session) -> bool = Session::can_undo;
    let _: fn(&Session) -> bool = Session::can_redo;
    let _: fn(&Session) -> Session = Session::undo;
    let _: fn(&Session) -> Session = Session::redo;
    let _: fn(&Session, Command) -> Session = Session::perform;
    let _: fn(&Session, Shape) -> (Session, ShapeId) = Session::add;
}

/// Rule 4 — every command becomes one of the diagram's eight operations.
///
/// **Each command against the operation it names, over the same fixture and in the same window.**
/// What makes it the mapping and not the command is that the right-hand side is written in the
/// diagram's own vocabulary — `forward`, `replace` with a figure read and rebuilt, `clear`,
/// `remove` — and so a command that did something else, or something more, disagrees with it.
#[test]
#[expect(
    clippy::too_many_lines,
    reason = "the contract test covers each command in the set against its operation"
)]
fn each_command_becomes_one_of_the_diagrams_eight_operations() {
    let two_down = Delta { dx: 0, dy: 2 };

    assert_eq!(
        after(&Command::Move {
            id: id(1),
            by: two_down,
        }),
        after_operating(|diagram| {
            let moved = diagram.get(id(1)).map(|shape| shape.displaced_by(two_down));
            if let Some(moved) = moved {
                diagram.replace(id(1), moved)
            } else {
                diagram.clone()
            }
        }),
        "`Move` is `replace` with the figure displaced"
    );

    assert_eq!(
        after(&Command::Resize {
            id: id(1),
            by: two_down,
        }),
        after_operating(|diagram| {
            let resized = diagram.get(id(1)).map(|shape| shape.resized_by(two_down));
            if let Some(resized) = resized {
                diagram.replace(id(1), resized)
            } else {
                diagram.clone()
            }
        }),
        "`Resize` is `replace` with the figure resized"
    );

    assert_eq!(
        after(&Command::SetStroke {
            id: id(1),
            stroke: Stroke::from("double"),
        }),
        after_operating(|diagram| {
            let updated = diagram
                .get(id(1))
                .map(|shape| shape.with_stroke(Stroke::from("double")));
            if let Some(updated) = updated {
                diagram.replace(id(1), updated)
            } else {
                diagram.clone()
            }
        }),
        "`SetStroke` is `replace` with the figure's stroke changed"
    );

    assert_eq!(
        after(&Command::SetText {
            id: id(1),
            text: Some(Text::new("hi").unwrap()),
        }),
        after_operating(|diagram| {
            let updated = diagram
                .get(id(1))
                .map(|shape| shape.with_text(Some(Text::new("hi").unwrap())));
            if let Some(updated) = updated {
                diagram.replace(id(1), updated)
            } else {
                diagram.clone()
            }
        }),
        "`SetText` is `replace` with the figure's text changed"
    );

    assert_eq!(
        after(&Command::InvertTerminals { id: id(3) }),
        after_operating(|diagram| {
            let updated = diagram.get(id(3)).map(Shape::with_inverted_terminals);
            if let Some(updated) = updated {
                diagram.replace(id(3), updated)
            } else {
                diagram.clone()
            }
        }),
        "`InvertTerminals` is `replace` with the figure's terminals swapped"
    );

    assert_eq!(
        after(&Command::RotateLine { id: id(1) }),
        after_operating(|diagram| {
            let updated = diagram.get(id(1)).map(Shape::with_rotated_orientation);
            if let Some(updated) = updated {
                diagram.replace(id(1), updated)
            } else {
                diagram.clone()
            }
        }),
        "`RotateLine` is `replace` with the line's orientation toggled"
    );

    assert_eq!(
        after(&Command::MoveEndpoint {
            id: id(3),
            end: End::From,
            by: Delta { dx: 1, dy: 0 },
            out: 0,
        }),
        after_operating(|diagram| {
            let updated = diagram
                .get(id(3))
                .map(|shape| shape.with_endpoint_moved(End::From, Delta { dx: 1, dy: 0 }, 0));
            if let Some(updated) = updated {
                diagram.replace(id(3), updated)
            } else {
                diagram.clone()
            }
        }),
        "`MoveEndpoint` is `replace` with the endpoint moved"
    );

    assert_eq!(
        after(&Command::ResetEndpoint {
            id: id(3),
            end: End::From,
        }),
        after_operating(|diagram| {
            let updated = diagram
                .get(id(3))
                .map(|shape| shape.with_endpoint_reset(End::From));
            if let Some(updated) = updated {
                diagram.replace(id(3), updated)
            } else {
                diagram.clone()
            }
        }),
        "`ResetEndpoint` is `replace` with the endpoint reset"
    );

    assert_eq!(
        after(&Command::SetEndpointTerminal {
            id: id(3),
            end: End::From,
            terminal: Terminal::Glyph {
                glyph: Glyph::new("◆").unwrap(),
            },
        }),
        after_operating(|diagram| {
            let updated = diagram.get(id(3)).map(|shape| {
                shape.with_endpoint_terminal(
                    End::From,
                    Terminal::Glyph {
                        glyph: Glyph::new("◆").unwrap(),
                    },
                )
            });
            if let Some(updated) = updated {
                diagram.replace(id(3), updated)
            } else {
                diagram.clone()
            }
        }),
        "`SetEndpointTerminal` is `replace` with the endpoint terminal set"
    );

    assert_eq!(
        after(&Command::DetachEndpoint {
            id: id(3),
            end: End::From,
        }),
        after_operating(|diagram| {
            let updated = diagram
                .get(id(3))
                .map(|shape| shape.with_endpoint_detached(End::From, diagram));
            if let Some(updated) = updated {
                diagram.replace(id(3), updated)
            } else {
                diagram.clone()
            }
        }),
        "`DetachEndpoint` is `replace` with the endpoint detached"
    );

    assert_eq!(
        after(&Command::SetEndpointLeaving {
            id: id(3),
            end: End::From,
            leaving: Direction::Up,
        }),
        after_operating(|diagram| {
            let updated = diagram
                .get(id(3))
                .map(|shape| shape.with_endpoint_leaving(End::From, Direction::Up));
            if let Some(updated) = updated {
                diagram.replace(id(3), updated)
            } else {
                diagram.clone()
            }
        }),
        "`SetEndpointLeaving` is `replace` with the endpoint leaving direction set"
    );

    assert_eq!(
        after(&Command::SetEndpointPoint {
            id: id(3),
            end: End::From,
            at: Pos { x: 3, y: 3 },
            leaving: Some(Direction::Up),
        }),
        after_operating(|diagram| {
            let updated = diagram.get(id(3)).map(|shape| {
                shape.with_endpoint_point(End::From, Pos { x: 3, y: 3 }, Some(Direction::Up))
            });
            if let Some(updated) = updated {
                diagram.replace(id(3), updated)
            } else {
                diagram.clone()
            }
        }),
        "`SetEndpointPoint` is `replace` with the endpoint set to a point"
    );

    assert_eq!(
        after(&Command::Hang {
            id: id(3),
            end: End::From,
            target: id(1),
            anchor: Anchor::Bottom,
        }),
        after_operating(|diagram| {
            if let Some(shape) = diagram.get(id(3)).cloned() {
                diagram.replace(
                    id(3),
                    shape.with_endpoint_attached(
                        End::From,
                        Reference::new(id(1), Anchor::Bottom, Delta::ZERO, 0),
                        diagram,
                    ),
                )
            } else {
                diagram.clone()
            }
        }),
        "`Hang` is `replace` with one end of the connector attached"
    );

    assert_eq!(
        after(&Command::Forward { id: id(1) }),
        after_operating(|diagram| diagram.forward(id(1))),
        "`Forward` is `forward`"
    );

    assert_eq!(
        after(&Command::Backward { id: id(2) }),
        after_operating(|diagram| diagram.backward(id(2))),
        "`Backward` is `backward`"
    );

    assert_eq!(
        after(&Command::ToFront { id: id(1) }),
        after_operating(|diagram| diagram.to_front(id(1))),
        "`ToFront` is `to_front`"
    );

    assert_eq!(
        after(&Command::ToBack { id: id(2) }),
        after_operating(|diagram| diagram.to_back(id(2))),
        "`ToBack` is `to_back`"
    );

    assert_eq!(
        after(&Command::Add {
            shape: an_extra_box(),
        }),
        after_operating(|diagram| diagram.add(an_extra_box()).0),
        "`Add` is `add`"
    );

    assert_eq!(
        after(&Command::Remove { id: id(2) }),
        after_operating(|diagram| diagram.remove(id(2))),
        "`Remove` is `remove`"
    );

    assert_eq!(
        after(&Command::Clear),
        after_operating(Diagram::clear),
        "`Clear` is `clear`"
    );
}

/// Rule 4 — and no command reaches the diagram by any other way.
///
/// **Every command, once, over one session, and then two readings of what is left.** The figures
/// still there are the fixture's minus the one that was taken out, and the ordinal the next `add`
/// would hand back is the one the fixture issued before any of them ran — which is what says that
/// nothing added a figure on the way, since `add` is the only operation that moves that counter.
#[test]
fn no_command_reaches_the_diagram_by_another_way() {
    let mut session = Session::new(the_fixture());

    for command in [
        Command::Forward { id: id(1) },
        Command::Backward { id: id(2) },
        Command::ToFront { id: id(1) },
        Command::ToBack { id: id(2) },
        Command::Move {
            id: id(1),
            by: Delta { dx: 0, dy: 2 },
        },
        Command::Hang {
            id: id(3),
            end: End::From,
            target: id(1),
            anchor: Anchor::Bottom,
        },
        Command::MoveEndpoint {
            id: id(3),
            end: End::From,
            by: Delta { dx: 1, dy: 0 },
            out: 0,
        },
        Command::ResetEndpoint {
            id: id(3),
            end: End::From,
        },
        Command::Forward { id: id(7) },
        Command::Move {
            id: id(7),
            by: Delta { dx: 1, dy: 1 },
        },
        Command::Resize {
            id: id(7),
            by: Delta { dx: 2, dy: 1 },
        },
        Command::Remove { id: id(2) },
        Command::Remove { id: id(7) },
    ] {
        session = session.perform(command.clone());
    }

    let diagram = session.diagram();
    assert!(
        diagram.get(id(2)).is_none(),
        "`Remove` took the figure it named out"
    );
    assert!(diagram.get(id(1)).is_some(), "the first box is still there");
    assert!(
        diagram.get(id(3)).is_some(),
        "the connector is still there, whatever `Hang` did to one end of it"
    );

    let (copy, issued) = diagram.clone().add(an_extra_box());
    assert_eq!(
        issued,
        id(4),
        "no command reached `add`, so the next ordinal is the one the fixture issued"
    );
    // And the copy is where the addition landed: a copy advances its own counter and the diagram
    // the session hands out is not the one that was added to.
    assert!(
        copy.get(issued).is_some(),
        "the copy holds the figure that was added to it"
    );
    assert!(
        diagram.get(issued).is_none(),
        "and the diagram the session hands out does not"
    );
}

/// Rule 5 — a command that changes nothing is not a step.
///
/// **The specification's fifth line**, a command naming a figure the diagram does not hold. It
/// changes nothing, records no step, and leaves what was ahead of the position untouched — which is
/// the rule as a caller meets it.
#[test]
fn a_command_naming_nothing_records_no_step() {
    let mut session = Session::new(one_box(ORIGIN));
    let as_written = picture(&session);

    session = session.perform(Command::Move {
        id: id(7),
        by: Delta { dx: 1, dy: 0 },
    });

    assert_eq!(
        picture(&session),
        as_written,
        "a command naming a figure the diagram does not hold changes nothing"
    );
    assert!(!session.can_undo(), "and records no step");
    assert!(
        !session.can_redo(),
        "and leaves nothing ahead of a position that did not move"
    );
}

/// Rule 6 — every command is a step of its own and the session merges none.
///
/// **Three commands and then three gives back, each of which moves the figure.** What makes it the
/// merge and not the recording is that the three gives back produce three different pictures: a session
/// that had merged them would have left one step behind, and the first undo would have jumped the
/// whole way back rather than one cell.
#[test]
fn two_commands_are_two_steps_and_are_never_merged() {
    let mut session = Session::new(one_box(ORIGIN));
    let mut forwards = vec![picture(&session)];

    for _ in 0..3 {
        session = session.perform(Command::Move {
            id: id(1),
            by: Delta { dx: 2, dy: 0 },
        });

        forwards.push(picture(&session));
    }

    let mut backwards = Vec::new();
    while session.can_undo() {
        session = session.undo();
        backwards.push(picture(&session));
    }

    let expected: Vec<String> = forwards[..3].iter().rev().cloned().collect();
    assert_eq!(
        backwards, expected,
        "three commands left three steps, and giving them back one at a time walks the pictures \
         back in the order they were made"
    );
}

/// Rule 7 — undo restores the diagram one step back, whole.
///
/// **The specification's second and third blocks.** The picture an undo produces is the one the
/// session held before any command, byte for byte — not a reconstruction of it, and not the box
/// put back where it was, which is what an inverted command would have had to be. **One command is
/// what makes this the end of the history rather than the middle of it**, so what an undo reaches
/// here is the diagram the session was created over, which is the one state no step holds.
#[test]
fn undo_restores_the_diagram_one_step_back() {
    let mut session = Session::new(one_box(ORIGIN));

    session = session.perform(Command::Move {
        id: id(1),
        by: Delta { dx: 4, dy: 0 },
    });

    assert_eq!(
        picture(&session),
        FOUR_RIGHT,
        "the figure moved four to the right"
    );
    assert!(session.can_undo(), "which left a step behind it");

    session = session.undo();

    assert_eq!(
        picture(&session),
        AS_WRITTEN,
        "and the undo brought it back"
    );
    assert!(!session.can_undo(), "with nothing behind it now");
}

/// Rule 8 — redo restores the diagram the step ahead holds, whole.
///
/// **The specification's fourth block**, which is the same picture the second one was: the step
/// ahead holds the state the command left, and the diagram is that state again.
#[test]
fn redo_restores_the_diagram_the_step_ahead_holds() {
    let mut session = Session::new(one_box(ORIGIN));

    session = session.perform(Command::Move {
        id: id(1),
        by: Delta { dx: 4, dy: 0 },
    });

    session = session.undo();
    session = session.redo();

    assert_eq!(
        picture(&session),
        FOUR_RIGHT,
        "the redo brought the move back"
    );
    assert!(!session.can_redo(), "with nothing ahead of it now");
    assert_eq!(
        picture(&session),
        FOUR_RIGHT,
        "and it is the picture the move made, not the one the undo left"
    );
}

/// Rule 9 — undoing with no step behind changes nothing.
///
/// **The seventh block of the specification's example**, which is the end of the history rather than
/// the middle of it: two gives back after two commands put the figure back and then ask a third time.
#[test]
fn undo_with_nothing_behind_changes_nothing() {
    let mut session = Session::new(one_box(ORIGIN));
    let as_written = picture(&session);

    session = session.undo();

    assert_eq!(picture(&session), as_written, "nothing was given back");
    assert!(!session.can_undo(), "and nothing is behind the position");
}

/// Rule 9 — redoing with no step ahead changes nothing.
#[test]
fn redo_with_nothing_ahead_changes_nothing() {
    let mut session = Session::new(one_box(ORIGIN));

    session = session.perform(Command::Move {
        id: id(1),
        by: Delta { dx: 4, dy: 0 },
    });

    let as_left = picture(&session);

    session = session.redo();

    assert_eq!(picture(&session), as_left, "nothing was carried out again");
    assert!(!session.can_redo(), "and nothing is ahead of the position");
}

/// Rule 11 of `specs/212` — a step holds the diagram the command left.
///
/// **The step is the state a command produced, and giving the change back is what shows it.** A
/// session that recorded nothing but the state it was already holding would satisfy every
/// assertion here on its own, so the ones that matter are the ones where a state is reached *from
/// both ends*: the state the session holds, the state one give back reaches, and the state two give
/// back reaches. **All three directions are asserted**, because a history that kept only one of the
/// two states satisfies either assertion alone.
///
/// **A second command on top of the first**, so the state the first left is what the second found
/// and the walk back reaches three states rather than the same one twice. The deltas are four and
/// two columns, which is why `AS_WRITTEN`, `FOUR_RIGHT` and `SIX_RIGHT` are the three pictures
/// rather than three literals written out again.
#[test]
fn a_step_holds_the_diagram_the_command_left() {
    let session = Session::new(one_box(ORIGIN));
    let after_one = session.perform(Command::Move {
        id: id(1),
        by: Delta { dx: 4, dy: 0 },
    });
    let after_two = after_one.perform(Command::Move {
        id: id(1),
        by: Delta { dx: 2, dy: 0 },
    });

    assert_eq!(
        picture(&session),
        AS_WRITTEN,
        "the session the commands were not given is the one it was created over"
    );
    assert_eq!(
        picture(&after_two),
        SIX_RIGHT,
        "and both commands were carried out"
    );
    assert_eq!(
        picture(&after_two.undo()),
        FOUR_RIGHT,
        "one give back is the state the first command left, which is the step behind the position"
    );
    assert_eq!(
        picture(&after_two.redo()),
        SIX_RIGHT,
        "and the step ahead is the state the second left"
    );
    assert_eq!(
        picture(&after_two.undo().undo()),
        AS_WRITTEN,
        "giving both back reaches the diagram as it was rather than the one in between twice"
    );
}

/// Rule 13 of `specs/212` — the history is a line and a position cannot disagree with it.
///
/// **The whole walk both ways, asking at every place whether there is something behind and whether
/// there is something ahead.** The two answers are the position read two ways, so a session that
/// disagreed with itself about where it stood would be caught by one of them; and the two walks
/// are asserted to be reverses of each other, which is what a line is and what a pair of stacks
/// with a shared position could also be — so the pictures are what says it.
///
/// **A place in the middle has both answers true**, and that is asserted rather than left out: it
/// is the only place where `can_undo` and `can_redo` can disagree with each other if one of them
/// is derived from the wrong end.
#[test]
fn the_history_is_a_line_a_position_cannot_disagree_with() {
    let start = Session::new(one_box(ORIGIN));
    let after_one = start.perform(Command::Move {
        id: id(1),
        by: Delta { dx: 4, dy: 0 },
    });
    let after_two = after_one.perform(Command::Move {
        id: id(1),
        by: Delta { dx: 2, dy: 0 },
    });

    assert!(
        after_two.can_undo() && !after_two.can_redo(),
        "at the newest position there is something behind and nothing ahead"
    );

    let mut backwards = vec![picture(&after_two)];
    let mut behind = after_two.clone();
    while behind.can_undo() {
        behind = behind.undo();
        backwards.push(picture(&behind));
    }
    assert_eq!(
        backwards,
        vec![SIX_RIGHT, FOUR_RIGHT, AS_WRITTEN],
        "walking back passes through every state in the order it was made, the other way round"
    );

    assert!(
        !behind.can_undo(),
        "and at the oldest there is nothing behind"
    );
    assert!(
        behind.can_redo(),
        "while everything that was walked over is ahead, which is the same position read twice"
    );
    assert_eq!(
        picture(&behind.undo()),
        AS_WRITTEN,
        "and asking again at the oldest end answers with the session as it stands"
    );

    let mut forwards = vec![picture(&behind)];
    let mut ahead = behind;
    while ahead.can_redo() {
        ahead = ahead.redo();
        forwards.push(picture(&ahead));
    }
    assert_eq!(
        forwards,
        vec![AS_WRITTEN, FOUR_RIGHT, SIX_RIGHT],
        "walking forward retraces the same pictures in the other order"
    );
    assert!(
        !ahead.can_redo(),
        "and at the newest end there is nothing ahead"
    );
    assert_eq!(
        picture(&ahead.redo()),
        SIX_RIGHT,
        "and asking again at the newest end answers with the session as it stands"
    );
}

/// Rule 10 — a command carried out with steps ahead of the position discards them.
///
/// **Move, move, give one back, and move again**, which is the only way a position can be behind
/// the end. What is held is not that `redo` is unavailable afterwards — that alone would also be
/// true of a history truncated rather than discarded — but that **the undo out of the new command
/// reaches the state the first move left and not the state the second one left**, which is what the
/// discard dropped. The two differ by one cell, and the walk back over the discarded step would
/// land on the wrong one.
#[test]
fn a_command_with_steps_ahead_discards_them() {
    let mut session = Session::new(one_box(ORIGIN));

    session = session.perform(Command::Move {
        id: id(1),
        by: Delta { dx: 4, dy: 0 },
    });

    session = session.perform(Command::Move {
        id: id(1),
        by: Delta { dx: -1, dy: 0 },
    });

    session = session.undo();
    assert_eq!(
        picture(&session),
        FOUR_RIGHT,
        "one give back is the state the first move left"
    );

    session = session.perform(Command::Move {
        id: id(1),
        by: Delta { dx: 2, dy: 0 },
    });

    assert_eq!(
        picture(&session),
        SIX_RIGHT,
        "the new command was carried out from where the session stood"
    );
    assert!(
        !session.can_redo(),
        "the step that was ahead of the position was discarded"
    );

    session = session.undo();
    assert_eq!(
        picture(&session),
        FOUR_RIGHT,
        "one back is the state the first move left"
    );
    assert_ne!(
        picture(&session),
        ONE_RIGHT,
        "and not the state the discarded step held, which stood one cell nearer"
    );

    session = session.undo();
    assert_eq!(
        picture(&session),
        AS_WRITTEN,
        "and the second back is the diagram the session began with"
    );
}

/// Rule 11 — whether undo and redo are available is answerable without carrying either out.
///
/// **Asked at every position, drawing between the questions.** What is claimed is that answering
/// leaves the picture exactly where it was, which is what lets a caller grey out a control rather
/// than guess, and that the answers are right at each of the three positions a run passes through.
#[test]
fn whether_undo_is_available_is_answerable_without_carrying_it_out() {
    let mut session = Session::new(one_box(ORIGIN));
    let as_written = picture(&session);

    assert!(
        (session.can_undo(), session.can_redo()) == (false, false),
        "a session with nothing behind it has nothing to give back and nothing to carry out"
    );

    session = session.perform(Command::Move {
        id: id(1),
        by: Delta { dx: 4, dy: 0 },
    });

    assert!(
        (session.can_undo(), session.can_redo()) == (true, false),
        "after one command there is a step behind and none ahead"
    );
    assert!(
        session.can_undo(),
        "asked again, and the picture is untouched by being asked"
    );

    session = session.undo();

    assert!(
        (session.can_undo(), session.can_redo()) == (false, true),
        "at the oldest position it is the other way round"
    );
    assert!(session.can_redo());
    assert_eq!(
        picture(&session),
        as_written,
        "and every question left the picture where it was"
    );
}

/// Rule 12 — the diagram is drawn by borrowing it.
///
/// **A buffer drawn from `session.diagram()` and one drawn from the diagram the session was
/// created over, without anything copied in between.** The borrow is the claim: no `Diagram` is
/// taken, none is cloned, and the picture is the one the diagram model already draws. **The second
/// half is that a copy taken anyway is unconnected**: §7 of the model says a session hands out a
/// reference for drawing and a copy for keeping, and a copy a caller keeps does not follow the
/// session.
#[test]
fn drawing_what_a_session_holds_needs_no_copy() {
    let diagram = one_box(ORIGIN);

    let mut as_created = Buffer::new(Window {
        origin: ORIGIN,
        size: EXAMPLE,
    });
    diagram.draw(&mut as_created);

    let session = Session::new(diagram);
    let mut borrowed = Buffer::new(Window {
        origin: ORIGIN,
        size: EXAMPLE,
    });
    session.diagram().draw(&mut borrowed);

    assert_eq!(
        render(&borrowed, &GlyphCatalog::light(), borrowed.window()),
        render(&as_created, &GlyphCatalog::light(), as_created.window()),
        "a drawing of what a session holds is a drawing of the diagram it was created over"
    );
    assert_eq!(
        render(&borrowed, &GlyphCatalog::light(), borrowed.window()),
        AS_WRITTEN,
        "and it is the picture that diagram draws"
    );

    // And a copy is a diagram like any other: free of the session and unconnected to it, which is
    // what §7 is about. Nothing here is handed out but a borrow, so the copy is the caller's own.
    let theirs = session.diagram().clone();
    let mut session = session;
    session = session.perform(Command::Move {
        id: id(1),
        by: Delta { dx: 4, dy: 0 },
    });

    assert_eq!(
        picture_in(&theirs, EXAMPLE),
        AS_WRITTEN,
        "the copy did not move with the session's diagram"
    );
    assert_eq!(picture(&session), FOUR_RIGHT, "which did");
}

#[test]
fn a_resize_command_changes_the_size() {
    let session = Session::new(the_fixture()).perform(Command::Resize {
        id: id(1),
        by: Delta { dx: 2, dy: 1 },
    });

    let Shape::Box { size, .. } = session.diagram().get(id(1)).expect("box is still there") else {
        panic!("expected box");
    };

    assert_eq!(
        *size,
        Size {
            width: 6,
            height: 4
        }
    );
}

#[test]
fn a_resize_naming_nothing_leaves_the_diagram_untouched_and_records_no_step() {
    let session = Session::new(the_fixture()).perform(Command::Resize {
        id: id(999),
        by: Delta { dx: 2, dy: 1 },
    });
    assert_eq!(
        picture_in(session.diagram(), FIXTURE),
        picture_in(&the_fixture(), FIXTURE)
    );
    assert!(!session.can_undo(), "and no step was recorded");
}

#[test]
fn a_resize_at_the_smallest_size_records_no_step() {
    let diagram = Diagram::new().add(smallest_box(ORIGIN)).0;
    let session = Session::new(diagram);
    let before = picture_in(session.diagram(), EXAMPLE);

    let shrunk = session.perform(Command::Resize {
        id: id(1),
        by: Delta { dx: -1, dy: -1 },
    });
    assert_eq!(
        picture_in(shrunk.diagram(), EXAMPLE),
        before,
        "shrinking a 2×2 box changes nothing"
    );
    assert!(!shrunk.can_undo(), "and records no step");

    let grown = shrunk.perform(Command::Resize {
        id: id(1),
        by: Delta { dx: 1, dy: 0 },
    });
    assert!(
        grown.can_undo(),
        "but growing it again records its step as any other command"
    );
}

#[test]
fn hanging_an_end_where_it_already_hangs_records_no_step() {
    let session = Session::new(the_fixture());
    let initial_pic = picture_in(session.diagram(), FIXTURE);

    let hung = session.perform(Command::Hang {
        id: id(3),
        end: End::From,
        target: id(1),
        anchor: Anchor::Bottom,
    });
    assert!(hung.can_undo(), "hanging an end records its step");

    let hung_again = hung.perform(Command::Hang {
        id: id(3),
        end: End::From,
        target: id(1),
        anchor: Anchor::Bottom,
    });
    assert_eq!(
        picture_in(hung_again.diagram(), FIXTURE),
        picture_in(hung.diagram(), FIXTURE),
        "hanging it where it already hangs changes nothing"
    );

    let undone = hung_again.undo();
    assert_eq!(
        picture_in(undone.diagram(), FIXTURE),
        initial_pic,
        "so a single undo returns to the initial state"
    );
}

#[test]
fn attaching_the_to_end_attaches_to_the_target() {
    let session = Session::new(the_fixture());
    let initial_pic = picture_in(session.diagram(), FIXTURE);

    let attached = session.perform(Command::Hang {
        id: id(3),
        end: End::To,
        target: id(2),
        anchor: Anchor::Bottom,
    });
    assert!(attached.can_undo(), "attaching the to end records its step");
    assert_ne!(
        picture_in(attached.diagram(), FIXTURE),
        initial_pic,
        "attaching the to end changes the diagram"
    );

    let Shape::Connector { to, from, .. } = attached.diagram().get(id(3)).unwrap() else {
        panic!("id(3) must be a connector");
    };
    assert_eq!(
        to.at,
        EndpointAt::Reference(Reference::new(id(2), Anchor::Bottom, Delta::ZERO, 0))
    );
    assert!(matches!(from.at, EndpointAt::Absolute { .. }));

    let undone = attached.undo();
    assert_eq!(
        picture_in(undone.diagram(), FIXTURE),
        initial_pic,
        "undo returns to the initial state"
    );
}

#[test]
fn attaching_to_a_missing_target_records_no_step() {
    let session = Session::new(the_fixture());
    let initial_pic = picture_in(session.diagram(), FIXTURE);

    let attempted = session.perform(Command::Hang {
        id: id(3),
        end: End::From,
        target: id(99),
        anchor: Anchor::Bottom,
    });
    assert!(
        !attempted.can_undo(),
        "attaching to a missing target records no step"
    );
    assert_eq!(
        picture_in(attempted.diagram(), FIXTURE),
        initial_pic,
        "attaching to a missing target leaves diagram unchanged"
    );
}

#[test]
fn attaching_to_a_connector_records_no_step() {
    let session = Session::new(the_fixture());
    let initial_pic = picture_in(session.diagram(), FIXTURE);

    // id(3) is a connector in the_fixture, and connectors have no anchors
    let attempted = session.perform(Command::Hang {
        id: id(3),
        end: End::From,
        target: id(3),
        anchor: Anchor::Top,
    });
    assert!(
        !attempted.can_undo(),
        "attaching to a connector records no step"
    );
    assert_eq!(
        picture_in(attempted.diagram(), FIXTURE),
        initial_pic,
        "attaching to a connector leaves diagram unchanged"
    );
}

#[test]
fn reattaching_an_already_attached_end_records_one_step() {
    let session = Session::new(the_fixture());

    let hung = session.perform(Command::Hang {
        id: id(3),
        end: End::From,
        target: id(1),
        anchor: Anchor::Bottom,
    });
    assert!(hung.can_undo());

    // Re-attaching an already-attached end to a different target or anchor replaces the reference,
    // resets offset and standoff to zero, and records one step (#493).
    let reattached = hung.perform(Command::Hang {
        id: id(3),
        end: End::From,
        target: id(2),
        anchor: Anchor::Top,
    });
    let Shape::Connector { from, to, .. } = reattached.diagram().get(id(3)).unwrap() else {
        panic!("id(3) must be a connector");
    };
    assert_eq!(
        from.at,
        EndpointAt::Reference(Reference::new(id(2), Anchor::Top, Delta::ZERO, 0)),
        "the end hangs from the new target and anchor with zero gap"
    );
    assert_eq!(from.terminal, Terminal::Arm, "the terminal is preserved");
    assert!(
        matches!(to.at, EndpointAt::Absolute { .. }),
        "the other end is untouched"
    );
    assert_eq!(reattached.affected_by_undo(), Some(Affected::One(id(3))));

    let undone = reattached.undo();
    assert_eq!(
        undone.diagram().get(id(3)),
        hung.diagram().get(id(3)),
        "one undo returns to the first attachment"
    );
    let undone_again = undone.undo();
    assert_eq!(
        picture_in(undone_again.diagram(), FIXTURE),
        picture_in(session.diagram(), FIXTURE),
        "each attach was one step"
    );
}

#[test]
fn hanging_an_end_from_a_broken_reference_attaches_it_to_a_valid_target() {
    let (diagram, box_id) = Diagram::new().add(small_box(ORIGIN));
    let terminal = Terminal::Glyph {
        glyph: Glyph::new("◆").expect("\"◆\" is one glyph"),
    };
    let broken = Shape::Connector {
        from: Endpoint::reference(
            Reference::new(id(99), Anchor::Right, Delta { dx: 1, dy: 1 }, 2),
            terminal.clone(),
        ),
        to: Endpoint::absolute(Pos { x: 10, y: 3 }, Direction::Left, Terminal::Arm),
        stroke: Stroke::from("light"),
    };
    let (diagram, connector_id) = diagram.add(broken.clone());
    let session = Session::new(diagram);

    let hung = session.perform(Command::Hang {
        id: connector_id,
        end: End::From,
        target: box_id,
        anchor: Anchor::Bottom,
    });
    assert!(hung.can_undo(), "attaching a broken end records one step");
    assert_eq!(hung.affected_by_undo(), Some(Affected::One(connector_id)));

    let Shape::Connector { from, to, stroke } = hung.diagram().get(connector_id).unwrap() else {
        panic!("the figure must be a connector");
    };
    assert_eq!(
        from.at,
        EndpointAt::Reference(Reference::new(box_id, Anchor::Bottom, Delta::ZERO, 0)),
        "the dangling reference is replaced with a valid one"
    );
    assert_eq!(from.terminal, terminal, "the terminal is preserved");
    assert_eq!(
        *to,
        Endpoint::absolute(Pos { x: 10, y: 3 }, Direction::Left, Terminal::Arm),
        "the other end is untouched"
    );
    assert_eq!(*stroke, Stroke::from("light"));

    let undone = hung.undo();
    assert_eq!(
        undone.diagram().get(connector_id),
        Some(&broken),
        "one undo restores the dangling reference"
    );
}

#[test]
fn reattaching_an_attached_end_to_a_missing_or_connector_target_preserves_it() {
    let session = Session::new(the_fixture());
    let hung = session.perform(Command::Hang {
        id: id(3),
        end: End::From,
        target: id(1),
        anchor: Anchor::Bottom,
    });
    let held = hung.diagram().get(id(3)).cloned().expect("connector");

    for (label, target) in [("missing", id(99)), ("connector", id(3))] {
        let attempted = hung.perform(Command::Hang {
            id: id(3),
            end: End::From,
            target,
            anchor: Anchor::Top,
        });
        assert_eq!(
            attempted.diagram().get(id(3)),
            Some(&held),
            "a {label} target preserves the already-attached reference"
        );
        let Shape::Connector { from, .. } = attempted.diagram().get(id(3)).unwrap() else {
            panic!("the figure must be a connector");
        };
        assert_eq!(
            from.at,
            EndpointAt::Reference(Reference::new(id(1), Anchor::Bottom, Delta::ZERO, 0)),
            "the held reference to the valid target is unchanged"
        );

        let undone = attempted.undo();
        assert_eq!(
            picture_in(undone.diagram(), FIXTURE),
            picture_in(session.diagram(), FIXTURE),
            "the invalid re-attach to a {label} target records no step"
        );
    }
}

#[test]
fn hanging_an_end_with_a_nonzero_gap_resets_it_in_one_step() {
    let session = Session::new(the_fixture());
    let hung = session.perform(Command::Hang {
        id: id(3),
        end: End::From,
        target: id(1),
        anchor: Anchor::Bottom,
    });
    let moved = hung.perform(Command::MoveEndpoint {
        id: id(3),
        end: End::From,
        by: Delta { dx: 1, dy: 0 },
        out: 2,
    });
    let Shape::Connector { from, .. } = moved.diagram().get(id(3)).unwrap() else {
        panic!("id(3) must be a connector");
    };
    assert_eq!(
        from.at,
        EndpointAt::Reference(Reference::new(
            id(1),
            Anchor::Bottom,
            Delta { dx: 1, dy: 0 },
            2
        )),
        "the setup leaves a non-zero offset and standoff"
    );

    let rehung = moved.perform(Command::Hang {
        id: id(3),
        end: End::From,
        target: id(1),
        anchor: Anchor::Bottom,
    });
    assert_eq!(
        rehung.diagram().get(id(3)),
        hung.diagram().get(id(3)),
        "hanging the same side again resets offset and standoff"
    );
    assert_eq!(rehung.affected_by_undo(), Some(Affected::One(id(3))));
}

#[test]
fn set_endpoint_point_converts_an_attached_end_to_a_free_point() {
    let session = Session::new(the_fixture());
    let hung = session.perform(Command::Hang {
        id: id(3),
        end: End::From,
        target: id(1),
        anchor: Anchor::Bottom,
    });

    let at = Pos { x: 5, y: 3 };
    let pointed = hung.perform(Command::SetEndpointPoint {
        id: id(3),
        end: End::From,
        at,
        leaving: None,
    });
    let Shape::Connector { from, to, .. } = pointed.diagram().get(id(3)).unwrap() else {
        panic!("id(3) must be a connector");
    };
    assert_eq!(
        from.at,
        EndpointAt::Absolute {
            at,
            leaving: Direction::Down,
        },
        "the end becomes an absolute point keeping the anchor's leaving direction"
    );
    assert_eq!(from.terminal, Terminal::Arm, "the terminal is preserved");
    assert_eq!(
        to.at,
        EndpointAt::Absolute {
            at: Pos { x: 8, y: 4 },
            leaving: Direction::Left,
        },
        "the other end is untouched"
    );
    assert_eq!(pointed.affected_by_undo(), Some(Affected::One(id(3))));

    let undone = pointed.undo();
    assert_eq!(undone.diagram().get(id(3)), hung.diagram().get(id(3)));
}

#[test]
fn set_endpoint_point_at_the_resolved_cell_still_records_a_step() {
    let session = Session::new(the_fixture());
    let hung = session.perform(Command::Hang {
        id: id(3),
        end: End::From,
        target: id(1),
        anchor: Anchor::Bottom,
    });

    // Box 1 is 4x3 at the origin, so its bottom centre is (1, 2) — the cell the reference resolves
    // to. Converting the reference to a point there still changes the shape and records one step.
    let resolved = Pos { x: 1, y: 2 };
    let pointed = hung.perform(Command::SetEndpointPoint {
        id: id(3),
        end: End::From,
        at: resolved,
        leaving: None,
    });
    let Shape::Connector { from, to, .. } = pointed.diagram().get(id(3)).unwrap() else {
        panic!("id(3) must be a connector");
    };
    assert_eq!(
        from.at,
        EndpointAt::Absolute {
            at: resolved,
            leaving: Direction::Down,
        }
    );
    assert_eq!(
        to.at,
        EndpointAt::Absolute {
            at: Pos { x: 8, y: 4 },
            leaving: Direction::Left,
        }
    );
    assert_eq!(pointed.affected_by_undo(), Some(Affected::One(id(3))));
}

#[test]
fn set_endpoint_point_sets_the_given_leaving_direction_and_keeps_the_terminal() {
    let session = Session::new(the_fixture());
    let at = Pos { x: 2, y: 5 };

    let pointed = session.perform(Command::SetEndpointPoint {
        id: id(3),
        end: End::From,
        at,
        leaving: Some(Direction::Up),
    });
    let Shape::Connector { from, .. } = pointed.diagram().get(id(3)).unwrap() else {
        panic!("id(3) must be a connector");
    };
    assert_eq!(
        from.at,
        EndpointAt::Absolute {
            at,
            leaving: Direction::Up,
        }
    );
    assert_eq!(from.terminal, Terminal::Arm);

    // An absolute `to` end keeps its leaving direction and glyph terminal when `leaving` is `None`.
    let pointed_to = session.perform(Command::SetEndpointPoint {
        id: id(3),
        end: End::To,
        at,
        leaving: None,
    });
    let Shape::Connector { to, .. } = pointed_to.diagram().get(id(3)).unwrap() else {
        panic!("id(3) must be a connector");
    };
    assert_eq!(
        to.at,
        EndpointAt::Absolute {
            at,
            leaving: Direction::Left,
        }
    );
    assert!(matches!(to.terminal, Terminal::Glyph { .. }));
}

#[test]
fn set_endpoint_point_rescues_a_broken_reference() {
    let broken = Shape::Connector {
        from: Endpoint::reference(
            Reference::new(id(99), Anchor::Right, Delta::ZERO, 0),
            Terminal::Arm,
        ),
        to: Endpoint::absolute(Pos { x: 8, y: 4 }, Direction::Left, Terminal::Arm),
        stroke: Stroke::from("light"),
    };
    let session = Session::new(Diagram::new().add(broken).0);
    let at = Pos { x: 3, y: 3 };

    let pointed = session.perform(Command::SetEndpointPoint {
        id: id(1),
        end: End::From,
        at,
        leaving: None,
    });
    let Shape::Connector { from, .. } = pointed.diagram().get(id(1)).unwrap() else {
        panic!("id(1) must be a connector");
    };
    assert_eq!(
        from.at,
        EndpointAt::Absolute {
            at,
            leaving: Direction::Right,
        },
        "the broken reference is rescued using its anchor's leaving direction"
    );
    assert_eq!(pointed.affected_by_undo(), Some(Affected::One(id(1))));
}

#[test]
fn set_endpoint_point_that_changes_nothing_records_no_step() {
    let session = Session::new(the_fixture());
    let initial_pic = picture_in(session.diagram(), FIXTURE);

    let same_leaving_absent = session.perform(Command::SetEndpointPoint {
        id: id(3),
        end: End::From,
        at: Pos { x: 0, y: 4 },
        leaving: None,
    });
    assert_eq!(
        picture_in(same_leaving_absent.diagram(), FIXTURE),
        initial_pic,
        "setting an absolute endpoint to its own point with the same leaving direction changes nothing"
    );
    assert!(
        !same_leaving_absent.can_undo(),
        "an absolute endpoint already at the point with the same leaving direction records no step"
    );

    let same_leaving_given = session.perform(Command::SetEndpointPoint {
        id: id(3),
        end: End::From,
        at: Pos { x: 0, y: 4 },
        leaving: Some(Direction::Right),
    });
    assert_eq!(
        picture_in(same_leaving_given.diagram(), FIXTURE),
        initial_pic
    );
    assert!(
        !same_leaving_given.can_undo(),
        "an identical explicit leaving direction records no step"
    );

    let non_connector = session.perform(Command::SetEndpointPoint {
        id: id(1),
        end: End::From,
        at: Pos { x: 9, y: 9 },
        leaving: Some(Direction::Up),
    });
    assert_eq!(picture_in(non_connector.diagram(), FIXTURE), initial_pic);
    assert!(
        !non_connector.can_undo(),
        "setting a point on a non-connector records no step"
    );

    let missing = session.perform(Command::SetEndpointPoint {
        id: id(99),
        end: End::From,
        at: Pos { x: 9, y: 9 },
        leaving: Some(Direction::Up),
    });
    assert_eq!(picture_in(missing.diagram(), FIXTURE), initial_pic);
    assert!(
        !missing.can_undo(),
        "setting a point on a missing figure records no step"
    );
}

#[test]
fn a_forward_of_the_front_most_figure_records_no_step() {
    let session = Session::new(the_fixture());
    let initial_pic = picture_in(session.diagram(), FIXTURE);

    let no_op = session.perform(Command::Forward { id: id(3) });
    assert_eq!(
        picture_in(no_op.diagram(), FIXTURE),
        initial_pic,
        "forwarding the front-most figure changes nothing"
    );
    assert!(!no_op.can_undo(), "and records no step");

    let moved = session.perform(Command::Forward { id: id(1) });
    assert!(
        moved.can_undo(),
        "forwarding an obscured figure records a step"
    );
}

#[test]
fn a_remove_naming_nothing_records_no_step() {
    let session = Session::new(one_box(ORIGIN));
    let initial_pic = picture(&session);

    let after_remove = session.perform(Command::Remove { id: id(9) });
    assert_eq!(picture(&after_remove), initial_pic);
    assert!(!after_remove.can_undo());
}

#[test]
fn a_move_by_nothing_records_no_step() {
    let session = Session::new(one_box(ORIGIN));
    let initial_pic = picture(&session);

    let after_move = session.perform(Command::Move {
        id: id(1),
        by: Delta { dx: 0, dy: 0 },
    });
    assert_eq!(picture(&after_move), initial_pic);
    assert!(!after_move.can_undo());
}

/// A connector hanging from a box at one end and fixed at the other, with the box's identity and its
/// own. Built here rather than shared with [`the_fixture`], whose connector is fixed at both ends and
/// therefore says nothing about attachments.
fn a_connector_hanging_from_a_box() -> (Diagram, ShapeId, ShapeId) {
    let diagram = Diagram::new();
    let (diagram, box_id) = diagram.add(small_box(ORIGIN));
    let (diagram, connector_id) = diagram.add(Shape::Connector {
        from: Endpoint::reference(
            Reference::new(box_id, Anchor::Right, Delta::ZERO, 0),
            Terminal::Arm,
        ),
        to: Endpoint::absolute(Pos { x: 10, y: 1 }, Direction::Left, Terminal::Arm),
        stroke: Stroke::from("light"),
    });
    (diagram, box_id, connector_id)
}

/// A connector with one attached and one fixed endpoint moves through the fixed end alone, keeps the
/// attachment, and records **one** step.
///
/// The picture is the half that says "keeps the attachment": the moved connector hangs from the same
/// box and reaches two rows lower, so it bends rather than sliding off the side. The step count is
/// the other half: the figure changed, so #285 has something to remember and one undo reverses it.
#[test]
fn moving_a_connector_with_a_fixed_endpoint_records_one_step_and_keeps_attachments() {
    let (diagram, box_id, connector_id) = a_connector_hanging_from_a_box();
    let session = Session::new(diagram);
    let before = picture_in(session.diagram(), FIXTURE);

    let moved = session.perform(Command::Move {
        id: connector_id,
        by: Delta { dx: 0, dy: 2 },
    });

    assert!(moved.can_undo(), "the move recorded no step");
    assert!(!moved.can_redo(), "the move recorded more than one step");

    let Shape::Connector { from, .. } = moved.diagram().get(connector_id).expect("connector")
    else {
        unreachable!("the figure moved is a connector")
    };
    let EndpointAt::Reference(reference) = from.at else {
        unreachable!("its near end was a reference")
    };
    assert_eq!(reference.id, box_id);
    assert_eq!(reference.anchor, Anchor::Right);
    assert_eq!(reference.offset, Delta::ZERO);

    let expected = Diagram::new();
    let (expected, expected_box) = expected.add(small_box(ORIGIN));
    let expected = expected
        .add(Shape::Connector {
            from: Endpoint::reference(
                Reference::new(expected_box, Anchor::Right, Delta::ZERO, 0),
                Terminal::Arm,
            ),
            to: Endpoint::absolute(Pos { x: 10, y: 3 }, Direction::Left, Terminal::Arm),
            stroke: Stroke::from("light"),
        })
        .0;
    let after = picture_in(moved.diagram(), FIXTURE);

    assert_eq!(
        after,
        picture_in(&expected, FIXTURE),
        "the moved connector did not stay attached to the box it hangs from"
    );
    assert_ne!(after, before, "the move changed nothing");
}

/// A connector attached at **both** ends has no fixed point for a move to displace, so it comes back
/// equal and #285 records **no** step.
///
/// The command is still performed and still answers a session: it is neither an error nor a mode
/// change, which is what the bar and the key table already say by not offering the gesture.
#[test]
fn moving_a_connector_with_two_references_records_no_step() {
    let diagram = Diagram::new();
    let (diagram, left) = diagram.add(small_box(ORIGIN));
    let (diagram, right) = diagram.add(small_box(Pos { x: 8, y: 0 }));
    let (diagram, connector_id) = diagram.add(Shape::Connector {
        from: Endpoint::reference(
            Reference::new(left, Anchor::Right, Delta { dx: 1, dy: 0 }, 0),
            Terminal::Arm,
        ),
        to: Endpoint::reference(
            Reference::new(right, Anchor::Left, Delta { dx: -1, dy: 0 }, 0),
            Terminal::Arm,
        ),
        stroke: Stroke::from("light"),
    });
    let session = Session::new(diagram);
    let before = picture_in(session.diagram(), FIXTURE);

    let moved = session.perform(Command::Move {
        id: connector_id,
        by: Delta { dx: 2, dy: -1 },
    });

    assert_eq!(
        picture_in(moved.diagram(), FIXTURE),
        before,
        "the move drew something on a connector with nothing fixed to move"
    );
    assert!(!moved.can_undo(), "the move recorded a step");
}

#[test]
fn a_command_that_changes_nothing_leaves_what_was_ahead() {
    let session = Session::new(one_box(ORIGIN));
    let moved = session.perform(Command::Move {
        id: id(1),
        by: Delta { dx: 2, dy: 0 },
    });
    let moved_pic = picture(&moved);

    let undone = moved.undo();
    assert!(undone.can_redo());

    let no_op = undone.perform(Command::Move {
        id: id(9),
        by: Delta { dx: 1, dy: 0 },
    });
    assert!(
        no_op.can_redo(),
        "a command that changed nothing preserves what was ahead"
    );

    let redone = no_op.redo();
    assert_eq!(
        picture(&redone),
        moved_pic,
        "and redo restores the state that was ahead"
    );
}

#[test]
fn two_resizes_are_two_steps() {
    let session = Session::new(one_box(ORIGIN));
    let after_one = session.perform(Command::Resize {
        id: id(1),
        by: Delta { dx: 1, dy: 0 },
    });
    let after_two = after_one.perform(Command::Resize {
        id: id(1),
        by: Delta { dx: 0, dy: 1 },
    });

    let Shape::Box { size: size_two, .. } = after_two.diagram().get(id(1)).expect("box") else {
        panic!("expected box");
    };
    assert_eq!(
        *size_two,
        Size {
            width: 5,
            height: 4
        }
    );

    let undone = after_two.undo();
    let Shape::Box { size: size_one, .. } = undone.diagram().get(id(1)).expect("box") else {
        panic!("expected box");
    };
    assert_eq!(
        *size_one,
        Size {
            width: 5,
            height: 3
        }
    );

    let undone_twice = undone.undo();
    let Shape::Box {
        size: size_orig, ..
    } = undone_twice.diagram().get(id(1)).expect("box")
    else {
        panic!("expected box");
    };
    assert_eq!(
        *size_orig,
        Size {
            width: 4,
            height: 3
        }
    );
}

#[test]
fn setting_a_figures_stroke_records_one_step() {
    let session = Session::new(one_box(ORIGIN));
    let updated = session.perform(Command::SetStroke {
        id: id(1),
        stroke: Stroke::from("double"),
    });

    assert!(
        updated.can_undo(),
        "setting a different stroke records a step"
    );
    let Shape::Box { stroke, .. } = updated.diagram().get(id(1)).expect("box") else {
        panic!("expected box");
    };
    assert_eq!(*stroke, Stroke::from("double"));

    let undone = updated.undo();
    let Shape::Box {
        stroke: orig_stroke,
        ..
    } = undone.diagram().get(id(1)).expect("box")
    else {
        panic!("expected box");
    };
    assert_eq!(*orig_stroke, Stroke::from("light"));
}

#[test]
fn setting_the_stroke_a_figure_already_has_records_no_step() {
    let session = Session::new(one_box(ORIGIN));
    let moved = session.perform(Command::Move {
        id: id(1),
        by: Delta { dx: 1, dy: 0 },
    });
    let moved_pic = picture(&moved);

    let undone = moved.undo();
    assert!(undone.can_redo());

    let no_op = undone.perform(Command::SetStroke {
        id: id(1),
        stroke: Stroke::from("light"),
    });
    assert!(
        no_op.can_redo(),
        "setting the stroke the figure already has preserves what was ahead"
    );

    let redone = no_op.redo();
    assert_eq!(
        picture(&redone),
        moved_pic,
        "and redo restores the state that was ahead"
    );
}

#[test]
fn setting_the_stroke_of_a_figure_the_diagram_does_not_hold_changes_nothing() {
    let session = Session::new(one_box(ORIGIN));
    let initial_pic = picture(&session);

    let no_op = session.perform(Command::SetStroke {
        id: id(999),
        stroke: Stroke::from("heavy"),
    });
    assert_eq!(picture(&no_op), initial_pic);
    assert!(!no_op.can_undo(), "and no step was recorded");
}

#[test]
fn a_set_text_command_changes_only_a_box() {
    let text = Text::new("hi").expect("\"hi\" holds no control character");

    assert_eq!(
        after(&Command::SetText {
            id: id(1),
            text: Some(text.clone()),
        }),
        after_operating(|diagram| {
            let updated = diagram
                .get(id(1))
                .map(|shape| shape.with_text(Some(text.clone())));
            if let Some(updated) = updated {
                diagram.replace(id(1), updated)
            } else {
                diagram.clone()
            }
        }),
        "`SetText` is `replace` with the figure's text changed"
    );
}

#[test]
fn an_invert_terminals_command_changes_only_a_connector() {
    assert_eq!(
        after(&Command::InvertTerminals { id: id(3) }),
        after_operating(|diagram| {
            let updated = diagram.get(id(3)).map(Shape::with_inverted_terminals);
            if let Some(updated) = updated {
                diagram.replace(id(3), updated)
            } else {
                diagram.clone()
            }
        }),
        "`InvertTerminals` is `replace` with the figure's terminals swapped"
    );
}

#[test]
fn setting_the_same_text_records_no_step() {
    let text = Text::new("hi").expect("\"hi\" holds no control character");
    let with_text = Session::new(one_box(ORIGIN)).perform(Command::SetText {
        id: id(1),
        text: Some(text.clone()),
    });

    let twice = with_text.perform(Command::SetText {
        id: id(1),
        text: Some(text),
    });
    let back = twice.undo();

    let Shape::Box { text: restored, .. } = back.diagram().get(id(1)).expect("box") else {
        panic!("expected box");
    };
    assert_eq!(
        *restored, None,
        "the second command recorded a step, so one undo stayed on the same text"
    );
}

#[test]
fn clearing_a_text_is_one_step() {
    let text = Text::new("hi").expect("\"hi\" holds no control character");
    let with_text = Session::new(one_box(ORIGIN)).perform(Command::SetText {
        id: id(1),
        text: Some(text.clone()),
    });
    let cleared = with_text.perform(Command::SetText {
        id: id(1),
        text: None,
    });

    assert!(cleared.can_undo(), "clearing the text recorded no step");
    let Shape::Box { text: now, .. } = cleared.diagram().get(id(1)).expect("box") else {
        panic!("expected box");
    };
    assert_eq!(*now, None);

    let undone = cleared.undo();
    let Shape::Box { text: restored, .. } = undone.diagram().get(id(1)).expect("box") else {
        panic!("expected box");
    };
    assert_eq!(*restored, Some(text), "one undo did not give the text back");
}

/// A movement at the end it is already at changes nothing and records no step.
#[test]
fn the_moves_that_change_nothing_record_no_step() {
    let session = Session::new(the_fixture());
    let initial_pic = picture_in(session.diagram(), FIXTURE);

    for command in [
        Command::Backward { id: id(1) },
        Command::ToFront { id: id(3) },
        Command::ToBack { id: id(1) },
    ] {
        let name = command_name(&command);
        let no_op = session.perform(command);
        assert_eq!(
            picture_in(no_op.diagram(), FIXTURE),
            initial_pic,
            "{name} changed the picture"
        );
        assert!(!no_op.can_undo(), "{name} recorded a step");
    }
}

/// `Home` and `End` are one command each, so one undo reverses them whole.
#[test]
fn each_absolute_move_is_one_step_that_undo_reverses() {
    for command in [
        Command::ToFront { id: id(1) },
        Command::ToBack { id: id(2) },
    ] {
        let name = command_name(&command);
        let session = Session::new(the_fixture());
        let before = picture_in(session.diagram(), FIXTURE);
        let moved = session.perform(command);

        assert!(moved.can_undo(), "{name} recorded no step");
        assert!(!moved.can_redo(), "{name} recorded more than one step");
        assert_eq!(
            picture_in(moved.undo().diagram(), FIXTURE),
            before,
            "one undo did not reverse {name}"
        );
    }
}

#[test]
fn inverting_terminals_swaps_terminals_and_records_one_step() {
    let session = Session::new(the_fixture());
    let before_pic = picture_in(session.diagram(), FIXTURE);

    let inverted = session.perform(Command::InvertTerminals { id: id(3) });
    assert!(inverted.can_undo(), "inverting terminals recorded no step");
    assert!(
        !inverted.can_redo(),
        "inverting terminals recorded more than one step"
    );

    let Shape::Connector { from, to, .. } = inverted.diagram().get(id(3)).expect("connector")
    else {
        panic!("expected connector");
    };
    assert_eq!(
        from.terminal,
        Terminal::Glyph {
            glyph: Glyph::new("▶").expect("glyph"),
        }
    );
    assert_eq!(to.terminal, Terminal::Arm);

    let after_pic = picture_in(inverted.diagram(), FIXTURE);
    assert_ne!(
        before_pic, after_pic,
        "picture should change after terminal swap"
    );

    let undone = inverted.undo();
    assert_eq!(
        picture_in(undone.diagram(), FIXTURE),
        before_pic,
        "single undo should restore initial terminals"
    );
}

#[test]
fn inverting_identical_terminals_records_no_step() {
    let mut diagram = Diagram::new();
    diagram = diagram
        .add(Shape::Connector {
            from: Endpoint::absolute(Pos { x: 0, y: 0 }, Direction::Right, Terminal::Arm),
            to: Endpoint::absolute(Pos { x: 5, y: 0 }, Direction::Left, Terminal::Arm),
            stroke: Stroke::from("light"),
        })
        .0;

    let session = Session::new(diagram);
    let initial_pic = picture_in(session.diagram(), EXAMPLE);

    let no_op = session.perform(Command::InvertTerminals { id: id(1) });
    assert_eq!(
        picture_in(no_op.diagram(), EXAMPLE),
        initial_pic,
        "identical terminals should not change picture"
    );
    assert!(
        !no_op.can_undo(),
        "identical terminals should record no step (#285)"
    );
}

#[test]
fn inverting_terminals_on_a_box_or_nonexistent_shape_records_no_step() {
    let session = Session::new(the_fixture());
    let initial_pic = picture_in(session.diagram(), FIXTURE);

    // Box id(1)
    let no_op_box = session.perform(Command::InvertTerminals { id: id(1) });
    assert_eq!(picture_in(no_op_box.diagram(), FIXTURE), initial_pic);
    assert!(
        !no_op_box.can_undo(),
        "inverting terminals on a box should record no step"
    );

    // Nonexistent id(99)
    let no_op_missing = session.perform(Command::InvertTerminals { id: id(99) });
    assert_eq!(picture_in(no_op_missing.diagram(), FIXTURE), initial_pic);
    assert!(
        !no_op_missing.can_undo(),
        "inverting terminals on nonexistent shape should record no step"
    );
}

#[test]
fn rotating_a_line_toggles_its_orientation_and_records_one_step() {
    let mut diagram = Diagram::new();
    diagram = diagram
        .add(Shape::Line {
            at: Pos { x: 1, y: 1 },
            len: 5,
            orientation: Orientation::Vertical,
            stroke: Stroke::from("light"),
        })
        .0;

    let session = Session::new(diagram);
    let initial_pic = picture_in(session.diagram(), FIXTURE);

    let rotated = session.perform(Command::RotateLine { id: id(1) });
    assert!(rotated.can_undo(), "rotating a line should record one step");
    assert!(!rotated.can_redo());

    let Shape::Line {
        orientation,
        at,
        len,
        stroke,
    } = rotated.diagram().get(id(1)).expect("line")
    else {
        panic!("expected line");
    };
    assert_eq!(*orientation, Orientation::Horizontal);
    assert_eq!(*at, Pos { x: 1, y: 1 });
    assert_eq!(*len, 5);
    assert_eq!(*stroke, Stroke::from("light"));

    let rotated_pic = picture_in(rotated.diagram(), FIXTURE);
    assert_ne!(initial_pic, rotated_pic);

    let undone = rotated.undo();
    assert_eq!(picture_in(undone.diagram(), FIXTURE), initial_pic);
}

#[test]
fn rotating_a_box_connector_or_nonexistent_shape_records_no_step() {
    let session = Session::new(the_fixture());
    let initial_pic = picture_in(session.diagram(), FIXTURE);

    // Box id(1)
    let no_op_box = session.perform(Command::RotateLine { id: id(1) });
    assert_eq!(picture_in(no_op_box.diagram(), FIXTURE), initial_pic);
    assert!(
        !no_op_box.can_undo(),
        "rotating a box should record no step"
    );

    // Connector id(3)
    let no_op_conn = session.perform(Command::RotateLine { id: id(3) });
    assert_eq!(picture_in(no_op_conn.diagram(), FIXTURE), initial_pic);
    assert!(
        !no_op_conn.can_undo(),
        "rotating a connector should record no step"
    );

    // Nonexistent id(99)
    let no_op_missing = session.perform(Command::RotateLine { id: id(99) });
    assert_eq!(picture_in(no_op_missing.diagram(), FIXTURE), initial_pic);
    assert!(
        !no_op_missing.can_undo(),
        "rotating nonexistent shape should record no step"
    );
}

#[test]
fn moving_an_endpoint_records_one_step_and_zero_delta_records_none() {
    let mut diagram = Diagram::new();
    diagram = diagram.add(small_box(ORIGIN)).0; // id(1): 4x3 at (0,0)
    diagram = diagram
        .add(Shape::Connector {
            from: Endpoint::reference(
                Reference::new(id(1), Anchor::Top, Delta::ZERO, 0),
                Terminal::Arm,
            ),
            to: Endpoint::absolute(Pos { x: 10, y: 0 }, Direction::Down, Terminal::Arm),
            stroke: Stroke::from("light"),
        })
        .0; // id(2)

    let session = Session::new(diagram);
    assert!(!session.can_undo());

    // Move horizontally records one step
    let moved_x = session.perform(Command::MoveEndpoint {
        id: id(2),
        end: End::From,
        by: Delta { dx: 1, dy: 0 },
        out: 0,
    });
    assert!(
        moved_x.can_undo(),
        "moving endpoint horizontally records a step"
    );

    // Move vertically records another step
    let moved_xy = moved_x.perform(Command::MoveEndpoint {
        id: id(2),
        end: End::From,
        by: Delta { dx: 0, dy: 2 },
        out: 0,
    });
    assert!(
        moved_xy.can_undo(),
        "moving endpoint vertically records a step"
    );
    let Shape::Connector { from, .. } = moved_xy.diagram().get(id(2)).unwrap() else {
        panic!()
    };
    let monospace_diagram::EndpointAt::Reference(ref r) = from.at else {
        panic!()
    };
    assert_eq!(r.offset, Delta { dx: 1, dy: 2 });

    // Moving with zero delta and zero out records no step (#285)
    let pic_before = picture_in(moved_xy.diagram(), FIXTURE);
    let no_op = moved_xy.perform(Command::MoveEndpoint {
        id: id(2),
        end: End::From,
        by: Delta::ZERO,
        out: 0,
    });
    assert_eq!(picture_in(no_op.diagram(), FIXTURE), pic_before);
    let undone = no_op.undo();
    let Shape::Connector { from, .. } = undone.diagram().get(id(2)).unwrap() else {
        panic!()
    };
    let monospace_diagram::EndpointAt::Reference(ref r) = from.at else {
        panic!()
    };
    assert_eq!(
        r.offset,
        Delta { dx: 1, dy: 0 },
        "zero delta move was a no-op so undo stepped back to moved_x"
    );
}

#[test]
fn adjusting_endpoint_out_via_move_endpoint_records_one_step_including_negative_out() {
    let mut diagram = Diagram::new();
    diagram = diagram.add(small_box(ORIGIN)).0; // id(1)
    diagram = diagram
        .add(Shape::Connector {
            from: Endpoint::reference(
                Reference::new(id(1), Anchor::Top, Delta::ZERO, 0),
                Terminal::Arm,
            ),
            to: Endpoint::absolute(Pos { x: 10, y: 0 }, Direction::Down, Terminal::Arm),
            stroke: Stroke::from("light"),
        })
        .0; // id(2)

    let session = Session::new(diagram);

    // Increase out by 1
    let out_plus = session.perform(Command::MoveEndpoint {
        id: id(2),
        end: End::From,
        by: Delta::ZERO,
        out: 1,
    });
    assert!(out_plus.can_undo(), "adjusting out records a step");
    let Shape::Connector { from, .. } = out_plus.diagram().get(id(2)).unwrap() else {
        panic!()
    };
    let monospace_diagram::EndpointAt::Reference(ref r) = from.at else {
        panic!()
    };
    assert_eq!(r.out, 1);

    // Decrease out to negative (-1)
    let out_neg = out_plus.perform(Command::MoveEndpoint {
        id: id(2),
        end: End::From,
        by: Delta::ZERO,
        out: -2,
    });
    assert!(out_neg.can_undo(), "negative out records a step");
    let Shape::Connector { from, .. } = out_neg.diagram().get(id(2)).unwrap() else {
        panic!()
    };
    let monospace_diagram::EndpointAt::Reference(ref r) = from.at else {
        panic!()
    };
    assert_eq!(r.out, -1);
}

#[test]
fn resetting_an_endpoint_clears_offset_and_out_in_one_step_and_zero_endpoint_records_none() {
    let mut diagram = Diagram::new();
    diagram = diagram.add(small_box(ORIGIN)).0; // id(1)
    diagram = diagram
        .add(Shape::Connector {
            from: Endpoint::reference(
                Reference::new(id(1), Anchor::Top, Delta { dx: 1, dy: 0 }, 2),
                Terminal::Arm,
            ),
            to: Endpoint::absolute(Pos { x: 10, y: 0 }, Direction::Down, Terminal::Arm),
            stroke: Stroke::from("light"),
        })
        .0; // id(2)

    let session = Session::new(diagram);
    assert!(!session.can_undo());

    // Resetting displaced endpoint records one step and clears both offset and out
    let reset = session.perform(Command::ResetEndpoint {
        id: id(2),
        end: End::From,
    });
    assert!(
        reset.can_undo(),
        "resetting non-zero endpoint records a step"
    );
    let Shape::Connector { from, .. } = reset.diagram().get(id(2)).unwrap() else {
        panic!()
    };
    let monospace_diagram::EndpointAt::Reference(ref r) = from.at else {
        panic!()
    };
    assert_eq!(r.offset, Delta::ZERO);
    assert_eq!(r.out, 0);

    // Resetting when already at zero records no step (#285)
    let no_op = reset.perform(Command::ResetEndpoint {
        id: id(2),
        end: End::From,
    });
    // Undoing should undo the first reset, proving no new step was pushed
    let undone = no_op.undo();
    let Shape::Connector { from, .. } = undone.diagram().get(id(2)).unwrap() else {
        panic!()
    };
    let monospace_diagram::EndpointAt::Reference(ref r) = from.at else {
        panic!()
    };
    assert_eq!(r.offset, Delta { dx: 1, dy: 0 });
    assert_eq!(r.out, 2);
}

#[test]
fn setting_endpoint_terminal_records_one_step_and_identical_terminal_records_none() {
    let mut diagram = Diagram::new();
    diagram = diagram.add(small_box(ORIGIN)).0; // id(1)
    diagram = diagram
        .add(Shape::Connector {
            from: Endpoint::reference(
                Reference::new(id(1), Anchor::Top, Delta { dx: 1, dy: 0 }, 2),
                Terminal::Arm,
            ),
            to: Endpoint::absolute(Pos { x: 10, y: 0 }, Direction::Down, Terminal::Arm),
            stroke: Stroke::from("light"),
        })
        .0; // id(2)

    let session = Session::new(diagram);
    assert!(!session.can_undo());

    let glyph_terminal = Terminal::Glyph {
        glyph: Glyph::new("◆").unwrap(),
    };

    // Setting a different terminal records one step and updates the targeted endpoint
    let updated = session.perform(Command::SetEndpointTerminal {
        id: id(2),
        end: End::From,
        terminal: glyph_terminal.clone(),
    });
    assert!(
        updated.can_undo(),
        "setting different terminal records a step"
    );
    let Shape::Connector { from, to, .. } = updated.diagram().get(id(2)).unwrap() else {
        panic!()
    };
    assert_eq!(from.terminal, glyph_terminal);
    assert_eq!(to.terminal, Terminal::Arm);

    // Setting identical terminal records no step (#285)
    let no_op = updated.perform(Command::SetEndpointTerminal {
        id: id(2),
        end: End::From,
        terminal: glyph_terminal,
    });
    // Undoing should undo the first set, proving no new step was pushed
    let undone = no_op.undo();
    let Shape::Connector { from, .. } = undone.diagram().get(id(2)).unwrap() else {
        panic!()
    };
    assert_eq!(from.terminal, Terminal::Arm);
}

#[test]
fn setting_endpoint_terminal_on_non_connector_records_none() {
    let mut diagram = Diagram::new();
    diagram = diagram.add(small_box(ORIGIN)).0; // id(1)

    let session = Session::new(diagram);
    assert!(!session.can_undo());

    let no_op = session.perform(Command::SetEndpointTerminal {
        id: id(1),
        end: End::From,
        terminal: Terminal::Glyph {
            glyph: Glyph::new("◆").unwrap(),
        },
    });

    assert!(
        !no_op.can_undo(),
        "setting endpoint terminal on non-connector records no step"
    );
}

#[test]
fn detaching_attached_endpoint_records_one_step_and_already_detached_records_none() {
    use monospace_diagram::EndpointAt;

    let mut diagram = Diagram::new();
    diagram = diagram.add(small_box(ORIGIN)).0; // id(1)
    diagram = diagram
        .add(Shape::Connector {
            from: Endpoint::reference(
                Reference::new(id(1), Anchor::Top, Delta { dx: 1, dy: 0 }, 2),
                Terminal::Arm,
            ),
            to: Endpoint::absolute(Pos { x: 10, y: 0 }, Direction::Down, Terminal::Arm),
            stroke: Stroke::from("light"),
        })
        .0; // id(2)

    let session = Session::new(diagram);
    assert!(!session.can_undo());

    // Detaching the attached From endpoint records one step and freezes to Absolute
    let detached_session = session.perform(Command::DetachEndpoint {
        id: id(2),
        end: End::From,
    });
    assert!(
        detached_session.can_undo(),
        "detaching attached endpoint records a step"
    );
    let Shape::Connector { from, to, .. } = detached_session.diagram().get(id(2)).unwrap() else {
        panic!()
    };
    assert!(
        matches!(from.at, EndpointAt::Absolute { .. }),
        "targeted endpoint becomes Absolute"
    );
    assert_eq!(
        to.at,
        EndpointAt::Absolute {
            at: Pos { x: 10, y: 0 },
            leaving: Direction::Down
        }
    );

    // Detaching an already-detached endpoint records no step (#285)
    let no_op_from = detached_session.perform(Command::DetachEndpoint {
        id: id(2),
        end: End::From,
    });
    assert_eq!(
        no_op_from.diagram().get(id(2)),
        detached_session.diagram().get(id(2)),
        "detaching already-detached endpoint does not modify shape"
    );

    let no_op_to = no_op_from.perform(Command::DetachEndpoint {
        id: id(2),
        end: End::To,
    });
    assert_eq!(
        no_op_to.diagram().get(id(2)),
        detached_session.diagram().get(id(2)),
        "detaching already-detached endpoint does not modify shape"
    );

    // Undoing should undo the first detachment, proving no extra step was pushed
    let undone = no_op_to.undo();
    let Shape::Connector {
        from: undone_from, ..
    } = undone.diagram().get(id(2)).unwrap()
    else {
        panic!()
    };
    assert!(
        matches!(undone_from.at, EndpointAt::Reference(_)),
        "undo restores reference endpoint"
    );
    assert!(!undone.can_undo(), "only one step was recorded");
}

#[test]
fn setting_endpoint_leaving_records_one_step_and_identical_or_attached_records_none() {
    use monospace_diagram::EndpointAt;

    let mut diagram = Diagram::new();
    diagram = diagram.add(small_box(ORIGIN)).0; // id(1)
    diagram = diagram
        .add(Shape::Connector {
            from: Endpoint::absolute(Pos { x: 5, y: 5 }, Direction::Right, Terminal::Arm),
            to: Endpoint::reference(
                Reference::new(id(1), Anchor::Top, Delta::ZERO, 0),
                Terminal::Arm,
            ),
            stroke: Stroke::from("light"),
        })
        .0; // id(2)

    let session = Session::new(diagram);
    assert!(!session.can_undo());

    // Setting a different leaving direction on detached endpoint records one step
    let updated = session.perform(Command::SetEndpointLeaving {
        id: id(2),
        end: End::From,
        leaving: Direction::Down,
    });
    assert!(
        updated.can_undo(),
        "setting different leaving direction records a step"
    );
    let Shape::Connector { from, to, .. } = updated.diagram().get(id(2)).unwrap() else {
        panic!()
    };
    assert_eq!(
        from.at,
        EndpointAt::Absolute {
            at: Pos { x: 5, y: 5 },
            leaving: Direction::Down
        }
    );
    assert!(
        matches!(to.at, EndpointAt::Reference(_)),
        "attached endpoint remains unchanged"
    );

    // Setting identical leaving records no step (#285)
    let no_op_identical = updated.perform(Command::SetEndpointLeaving {
        id: id(2),
        end: End::From,
        leaving: Direction::Down,
    });
    assert_eq!(
        no_op_identical.diagram().get(id(2)),
        updated.diagram().get(id(2)),
        "setting identical leaving records no step"
    );

    // Setting leaving on attached endpoint (To) records no step (#285)
    let no_op_attached = no_op_identical.perform(Command::SetEndpointLeaving {
        id: id(2),
        end: End::To,
        leaving: Direction::Left,
    });
    assert_eq!(
        no_op_attached.diagram().get(id(2)),
        updated.diagram().get(id(2)),
        "setting leaving on attached endpoint records no step"
    );

    // Undoing should undo the first set, proving no extra steps were pushed
    let undone = no_op_attached.undo();
    let Shape::Connector {
        from: undone_from, ..
    } = undone.diagram().get(id(2)).unwrap()
    else {
        panic!()
    };
    assert_eq!(
        undone_from.at,
        EndpointAt::Absolute {
            at: Pos { x: 5, y: 5 },
            leaving: Direction::Right
        }
    );
    assert!(!undone.can_undo(), "only one step was recorded");
}

#[test]
fn adding_a_shape_via_session_add_assigns_id_records_one_step_and_undo_redo_walk_it() {
    let session = Session::new(Diagram::new());
    assert!(!session.can_undo());
    assert!(!session.can_redo());
    assert_eq!(session.diagram().shape_count(), 0);

    let (added, assigned_id) = session.add(small_box(ORIGIN));
    assert_eq!(assigned_id, id(1));
    assert_eq!(added.diagram().shape_count(), 1);
    assert!(added.diagram().get(assigned_id).is_some());
    assert!(added.can_undo());
    assert!(!added.can_redo());
    assert_eq!(picture(&added), AS_WRITTEN);

    let undone = added.undo();
    assert_eq!(undone.diagram().shape_count(), 0);
    assert!(!undone.can_undo());
    assert!(undone.can_redo());

    let redone = undone.redo();
    assert_eq!(redone.diagram().shape_count(), 1);
    assert_eq!(picture(&redone), AS_WRITTEN);
    assert_eq!(
        redone.diagram().get(assigned_id),
        added.diagram().get(assigned_id)
    );
}

#[test]
fn adding_a_shape_truncates_redo_history_when_called_after_undo() {
    let session = Session::new(Diagram::new());
    let (s1, id1) = session.add(small_box(ORIGIN));
    let s2 = s1.perform(Command::Move {
        id: id1,
        by: Delta { dx: 4, dy: 0 },
    });
    assert_eq!(picture(&s2), FOUR_RIGHT);

    let s_undone = s2.undo();
    assert_eq!(picture(&s_undone), AS_WRITTEN);
    assert!(s_undone.can_redo());

    // Adding a shape while in the middle of history truncates what was ahead
    let (s_branched, id2) = s_undone.add(an_extra_box());
    assert_eq!(id2, id(2));
    assert!(!s_branched.can_redo(), "redo history is truncated");
    assert!(s_branched.can_undo());
    assert_eq!(s_branched.diagram().shape_count(), 2);
}

#[test]
fn performing_command_add_via_session_perform_records_step_and_adds_shape() {
    let session = Session::new(Diagram::new());
    let added = session.perform(Command::Add {
        shape: small_box(ORIGIN),
    });
    assert_eq!(added.diagram().shape_count(), 1);
    assert_eq!(picture(&added), AS_WRITTEN);
    assert!(added.can_undo());

    let undone = added.undo();
    assert_eq!(undone.diagram().shape_count(), 0);
}

/// **Rules 1–4 of the specification**: the figure a step records is the one its command named, and
/// the session answers it in both directions without walking.
///
/// **Every command that names a figure is here, and the awkward one is `Hang`**: what it touches is
/// the connector whose end moves, not the `target` it hangs from. `DetachEndpoint`, `ResetEndpoint`
/// and `RotateLine` need a state to change and are checked from the state they change.
#[test]
fn affected_by_undo_and_redo_name_the_figure_each_step_touched() {
    let fixture = the_fixture();

    for (command, expected) in commands_that_name_their_figure() {
        holds_the_figure(&fixture, &command, expected);
    }

    let line = Diagram::new()
        .add(Shape::Line {
            at: ORIGIN,
            len: 4,
            orientation: Orientation::Horizontal,
            stroke: Stroke::from("light"),
        })
        .0;
    let rotated = Session::new(line).perform(Command::RotateLine { id: id(1) });
    assert_eq!(
        rotated.affected_by_undo(),
        Some(Affected::One(id(1))),
        "`RotateLine` named another figure"
    );

    let hung = Session::new(fixture.clone()).perform(Command::Hang {
        id: id(3),
        end: End::From,
        target: id(1),
        anchor: Anchor::Right,
    });
    let detached = hung.perform(Command::DetachEndpoint {
        id: id(3),
        end: End::From,
    });
    assert_eq!(
        detached.affected_by_undo(),
        Some(Affected::One(id(3))),
        "`DetachEndpoint` named another figure"
    );

    let moved = Session::new(fixture).perform(Command::MoveEndpoint {
        id: id(3),
        end: End::From,
        by: Delta { dx: 1, dy: 0 },
        out: 2,
    });
    let reset = moved.perform(Command::ResetEndpoint {
        id: id(3),
        end: End::From,
    });
    assert_eq!(
        reset.affected_by_undo(),
        Some(Affected::One(id(3))),
        "`ResetEndpoint` named another figure"
    );
}

/// Every command that names the figure it touches, beside the identity it names.
///
/// **A table rather than fifteen cases**, so "every command that names one" is a list a reader can
/// check against the enum rather than an argument made by repetition.
fn commands_that_name_their_figure() -> [(Command, ShapeId); 15] {
    let text = Text::new("hi").expect("\"hi\" holds no control character");

    [
        (
            Command::Move {
                id: id(1),
                by: Delta { dx: 1, dy: 0 },
            },
            id(1),
        ),
        (
            Command::Resize {
                id: id(1),
                by: Delta { dx: 1, dy: 0 },
            },
            id(1),
        ),
        (
            Command::SetStroke {
                id: id(2),
                stroke: Stroke::from("double"),
            },
            id(2),
        ),
        (
            Command::SetText {
                id: id(1),
                text: Some(text),
            },
            id(1),
        ),
        (Command::InvertTerminals { id: id(3) }, id(3)),
        (
            Command::MoveEndpoint {
                id: id(3),
                end: End::From,
                by: Delta { dx: 1, dy: 1 },
                out: 2,
            },
            id(3),
        ),
        (
            Command::SetEndpointTerminal {
                id: id(3),
                end: End::To,
                terminal: Terminal::Arm,
            },
            id(3),
        ),
        (
            Command::SetEndpointLeaving {
                id: id(3),
                end: End::To,
                leaving: Direction::Up,
            },
            id(3),
        ),
        (
            Command::SetEndpointPoint {
                id: id(3),
                end: End::To,
                at: Pos { x: 5, y: 5 },
                leaving: Some(Direction::Up),
            },
            id(3),
        ),
        (
            Command::Hang {
                id: id(3),
                end: End::From,
                target: id(1),
                anchor: Anchor::Right,
            },
            id(3),
        ),
        (Command::Forward { id: id(1) }, id(1)),
        (Command::Backward { id: id(3) }, id(3)),
        (Command::ToFront { id: id(1) }, id(1)),
        (Command::ToBack { id: id(2) }, id(2)),
        (Command::Remove { id: id(2) }, id(2)),
    ]
}

/// Carries `command` out over `diagram` and holds that the step it records names `expected`, that
/// nothing is ahead of it, and that walking it back names the same figure in the other direction.
///
/// **Both directions and the empty ends are asserted**, which is rules 1 and 2 together with rule 3:
/// a session recording the first command's identity forever would pass the first read and fail the
/// second, and one recording anything always would fail the empty ones.
fn command_name(command: &Command) -> &'static str {
    match command {
        Command::Move { .. } => "Move",
        Command::Resize { .. } => "Resize",
        Command::RotateLine { .. } => "RotateLine",
        Command::SetStroke { .. } => "SetStroke",
        Command::SetText { .. } => "SetText",
        Command::InvertTerminals { .. } => "InvertTerminals",
        Command::MoveEndpoint { .. } => "MoveEndpoint",
        Command::ResetEndpoint { .. } => "ResetEndpoint",
        Command::SetEndpointTerminal { .. } => "SetEndpointTerminal",
        Command::DetachEndpoint { .. } => "DetachEndpoint",
        Command::SetEndpointLeaving { .. } => "SetEndpointLeaving",
        Command::SetEndpointPoint { .. } => "SetEndpointPoint",
        Command::Hang { .. } => "Hang",
        Command::Forward { .. } => "Forward",
        Command::Backward { .. } => "Backward",
        Command::ToFront { .. } => "ToFront",
        Command::ToBack { .. } => "ToBack",
        Command::Add { .. } => "Add",
        Command::Remove { .. } => "Remove",
        Command::Clear => "Clear",
        Command::Import { .. } => "Import",
        Command::Batch { .. } => "Batch",
    }
}

fn holds_the_figure(diagram: &Diagram, command: &Command, expected: ShapeId) {
    let name = command_name(command);
    let session = Session::new(diagram.clone());
    assert_eq!(
        session.affected_by_undo(),
        None,
        "a session with no history named a figure behind it"
    );
    assert_eq!(
        session.affected_by_redo(),
        None,
        "a session with no history named a figure ahead of it"
    );

    let walked = session.perform(command.clone());

    assert_eq!(
        walked.affected_by_undo(),
        Some(Affected::One(expected)),
        "{name} recorded the wrong figure"
    );
    assert_eq!(walked.affected_by_redo(), None, "{name} left a step ahead");

    let given_back = walked.undo();

    assert_eq!(
        given_back.affected_by_undo(),
        None,
        "{name} left a second step behind"
    );
    assert_eq!(
        given_back.affected_by_redo(),
        Some(Affected::One(expected)),
        "{name} lost its figure when it was walked back"
    );
}

/// **Rule 5 of the specification**: the one command that cannot name what it made records the
/// identity the diagram assigned.
///
/// **Both doors record it, and both record the same one**: `Session::add` learns the identity from
/// `Diagram::add` to hand it to the caller, and `Session::perform(Command::Add)` records it from the
/// answer `apply_to` gives. The second `add` is here so that a session recording a constant would
/// not pass.
#[test]
fn the_affected_figure_of_an_add_is_the_one_the_diagram_assigned() {
    let (added, assigned) = Session::new(Diagram::new()).add(small_box(ORIGIN));

    assert_eq!(assigned, id(1), "the diagram assigned another identity");
    assert_eq!(
        added.affected_by_undo(),
        Some(Affected::One(assigned)),
        "`add` recorded another figure"
    );

    let performed = Session::new(Diagram::new()).perform(Command::Add {
        shape: small_box(ORIGIN),
    });
    assert_eq!(
        performed.affected_by_undo(),
        Some(Affected::One(assigned)),
        "`perform(Add)` recorded another figure than `add`"
    );

    let second = added.add(small_box(Pos { x: 2, y: 0 })).0;
    assert_eq!(
        second.affected_by_undo(),
        Some(Affected::One(id(2))),
        "the second add recorded the first identity"
    );
    assert_eq!(
        second.undo().affected_by_redo(),
        Some(Affected::One(id(2))),
        "walking the second add back lost its figure"
    );
}

fn snapshot(diagram: &Diagram) -> (NonZeroU16, Vec<(ShapeId, Shape)>) {
    (
        diagram.next_id(),
        diagram
            .shapes()
            .map(|(shape_id, shape)| (shape_id, shape.clone()))
            .collect(),
    )
}

fn box_with_hanging_connector() -> Diagram {
    let (diagram, box_id) = Diagram::new().add(small_box(ORIGIN));
    let connector = Shape::Connector {
        from: Endpoint {
            at: EndpointAt::Reference(Reference::new(box_id, Anchor::Right, Delta::ZERO, 0)),
            terminal: Terminal::Arm,
        },
        to: Endpoint {
            at: EndpointAt::Absolute {
                at: Pos { x: 9, y: 1 },
                leaving: Direction::Right,
            },
            terminal: Terminal::Arm,
        },
        stroke: Stroke::from("light"),
    };
    diagram.add(connector).0
}

/// Rules 2 and 7 of #478: clearing a nonempty diagram records one step with `Affected::Whole`,
/// undo restores exact figures, identities, order, references and counter, and redo empties again.
#[test]
fn clear_on_nonempty_diagram_records_one_whole_step_and_restores_on_undo() {
    let before = box_with_hanging_connector();
    let expected_before = snapshot(&before);
    let session = Session::new(before);

    assert_eq!(session.affected_by_undo(), None);
    assert_eq!(session.affected_by_redo(), None);

    let cleared = session.perform(Command::Clear);
    assert!(cleared.can_undo());
    assert!(!cleared.can_redo());
    assert_eq!(cleared.affected_by_undo(), Some(Affected::Whole));
    assert_eq!(cleared.affected_by_redo(), None);
    assert_eq!(
        snapshot(cleared.diagram()),
        (NonZeroU16::new(3).expect("nonzero"), Vec::new())
    );

    let undone = cleared.undo();
    assert!(!undone.can_undo());
    assert!(undone.can_redo());
    assert_eq!(undone.affected_by_undo(), None);
    assert_eq!(undone.affected_by_redo(), Some(Affected::Whole));
    assert_eq!(snapshot(undone.diagram()), expected_before);

    let redone = undone.redo();
    assert!(redone.can_undo());
    assert!(!redone.can_redo());
    assert_eq!(redone.affected_by_undo(), Some(Affected::Whole));
    assert_eq!(
        snapshot(redone.diagram()),
        (NonZeroU16::new(3).expect("nonzero"), Vec::new())
    );

    // Even a single-figure diagram records `Affected::Whole` when cleared.
    let one = Session::new(one_box(ORIGIN)).perform(Command::Clear);
    assert_eq!(one.affected_by_undo(), Some(Affected::Whole));
    assert_eq!(one.undo().affected_by_redo(), Some(Affected::Whole));
}

/// Rule 3 of #478: clearing an already empty diagram records no step and preserves redo ahead,
/// including right after a prior `Clear`.
#[test]
fn clear_on_empty_diagram_records_no_step_and_preserves_redo() {
    let fresh = Session::new(Diagram::numbered_from(NonZeroU16::new(4).expect("nonzero")));
    let after_noop = fresh.perform(Command::Clear);
    assert!(!after_noop.can_undo());
    assert!(!after_noop.can_redo());
    assert_eq!(after_noop.affected_by_undo(), None);
    assert_eq!(
        after_noop.diagram().next_id(),
        NonZeroU16::new(4).expect("nonzero")
    );

    let cleared = Session::new(one_box(ORIGIN)).perform(Command::Clear);
    let (with_added, added_id) = cleared.add(small_box(Pos { x: 2, y: 0 }));
    let back_to_empty = with_added.undo();
    assert_eq!(back_to_empty.affected_by_undo(), Some(Affected::Whole));
    assert_eq!(
        back_to_empty.affected_by_redo(),
        Some(Affected::One(added_id))
    );

    let after_second_clear = back_to_empty.perform(Command::Clear);
    assert!(after_second_clear.can_redo());
    assert_eq!(after_second_clear.affected_by_undo(), Some(Affected::Whole));
    assert_eq!(
        after_second_clear.affected_by_redo(),
        Some(Affected::One(added_id))
    );
    assert_eq!(
        snapshot(after_second_clear.undo().diagram()),
        snapshot(&one_box(ORIGIN))
    );
    assert_eq!(
        snapshot(after_second_clear.redo().diagram()),
        snapshot(with_added.diagram())
    );
}

/// Rule 4 of #478: a changing clear performed from behind the end discards what was ahead.
#[test]
fn clear_on_nonempty_diagram_from_behind_end_discards_redo() {
    let session = Session::new(one_box(ORIGIN));
    let moved = session.perform(Command::Move {
        id: id(1),
        by: Delta { dx: 2, dy: 0 },
    });
    let undone = moved.undo();
    assert!(undone.can_redo());

    let cleared = undone.perform(Command::Clear);
    assert!(!cleared.can_redo());
    assert_eq!(cleared.affected_by_redo(), None);
    assert_eq!(cleared.affected_by_undo(), Some(Affected::Whole));
    assert_eq!(cleared.diagram().shape_count(), 0);
}

/// Rules 5 and 6 of #478: clear, add reusing an ordinal, undo, undo, redo, redo restores each
/// exact snapshot without mixing old and new figures sharing ordinal 1.
#[test]
fn clear_add_walk_restores_each_snapshot_when_ordinal_is_reused() {
    let box_shape = small_box(ORIGIN);
    let line_shape = Shape::Line {
        at: ORIGIN,
        len: 5,
        orientation: Orientation::Vertical,
        stroke: Stroke::from("light"),
    };
    let initial = Diagram::new().add_under(id(1), box_shape.clone());
    let s0 = Session::new(initial);
    let s1 = s0.perform(Command::Clear);
    let (s2, added_id) = s1.add(line_shape.clone());
    assert_eq!(added_id, id(1));

    let u1 = s2.undo();
    assert_eq!(
        snapshot(u1.diagram()),
        (NonZeroU16::new(1).expect("nonzero"), Vec::new())
    );

    let u2 = u1.undo();
    assert_eq!(
        snapshot(u2.diagram()),
        (
            NonZeroU16::new(1).expect("nonzero"),
            vec![(id(1), box_shape)]
        )
    );

    let r1 = u2.redo();
    assert_eq!(
        snapshot(r1.diagram()),
        (NonZeroU16::new(1).expect("nonzero"), Vec::new())
    );

    let r2 = r1.redo();
    assert_eq!(
        snapshot(r2.diagram()),
        (
            NonZeroU16::new(2).expect("nonzero"),
            vec![(id(1), line_shape)]
        )
    );
}

/// Rule 7 of #478: `Remove` freezing a hanging reference still records `Affected::One(box_id)`,
/// both `add` doors record `Affected::One(id)`, `Clear` records `Affected::Whole`, and boundaries
/// report `None`.
#[test]
fn affected_scope_distinguishes_one_from_whole_and_boundaries() {
    let session = Session::new(box_with_hanging_connector());
    let removed = session.perform(Command::Remove { id: id(1) });
    assert_eq!(removed.affected_by_undo(), Some(Affected::One(id(1))));
    assert_eq!(
        removed.undo().affected_by_redo(),
        Some(Affected::One(id(1)))
    );

    let cleared = removed.perform(Command::Clear);
    assert_eq!(cleared.affected_by_undo(), Some(Affected::Whole));
    assert_eq!(cleared.undo().affected_by_redo(), Some(Affected::Whole));
    assert_eq!(cleared.affected_by_redo(), None);
    assert_eq!(cleared.undo().undo().affected_by_undo(), None);
}

fn import_snapshot(diagram: &Diagram) -> (NonZeroU16, Vec<(ShapeId, Shape)>) {
    snapshot(diagram)
}

fn titled_box(at: Pos, width: u16, label: &str) -> Shape {
    Shape::Box {
        at,
        size: Size { width, height: 3 },
        stroke: Stroke::from("light"),
        fill: None,
        text: Some(Text::new(label).expect("valid label")),
    }
}

fn ref_connector(from_id: ShapeId, to_id: ShapeId) -> Shape {
    Shape::Connector {
        from: Endpoint {
            at: EndpointAt::Reference(Reference::new(from_id, Anchor::Right, Delta::ZERO, 0)),
            terminal: Terminal::Arm,
        },
        to: Endpoint {
            at: EndpointAt::Reference(Reference::new(to_id, Anchor::Left, Delta::ZERO, 0)),
            terminal: Terminal::Arm,
        },
        stroke: Stroke::from("light"),
    }
}

fn hanging_to_point(from_id: ShapeId, x: i16, y: i16) -> Shape {
    Shape::Connector {
        from: Endpoint {
            at: EndpointAt::Reference(Reference::new(from_id, Anchor::Right, Delta::ZERO, 0)),
            terminal: Terminal::Arm,
        },
        to: Endpoint {
            at: EndpointAt::Absolute {
                at: Pos { x, y },
                leaving: Direction::Right,
            },
            terminal: Terminal::Arm,
        },
        stroke: Stroke::from("light"),
    }
}

/// Rules 1, 2, 3, 4, 7 and 8 of #473: the main spec example with Client (1), Server (2),
/// broken connector (2 -> 7), Database (1), Cache (3), and connector (4: 1 -> 3).
#[test]
fn import_merges_retained_figures_renames_references_and_undoes_as_one_step() {
    let client = titled_box(ORIGIN, 8, "Client");
    let server = titled_box(Pos { x: 10, y: 0 }, 8, "Server");
    let destination = Diagram::new().add(client.clone()).0.add(server.clone()).0;
    let before = import_snapshot(&destination);
    let before_count = destination.shape_count();

    let database = titled_box(ORIGIN, 9, "Database");
    let cache = titled_box(Pos { x: 12, y: 0 }, 7, "Cache");
    let source = Diagram::numbered_from(NonZeroU16::new(9).expect("nonzero"))
        .add_under(id(1), database.clone())
        .add_under(id(2), hanging_to_point(id(7), 20, 1))
        .add_under(id(3), cache.clone())
        .add_under(id(4), ref_connector(id(1), id(3)));

    let session = Session::new(destination);
    let imported = session.perform(Command::Import { diagram: source });

    assert_eq!(imported.affected_by_undo(), Some(Affected::Whole));
    assert_eq!(imported.affected_by_redo(), None);
    assert_eq!(
        imported.diagram().next_id(),
        NonZeroU16::new(6).expect("nonzero")
    );

    let after_shapes: Vec<(ShapeId, Shape)> = imported
        .diagram()
        .shapes()
        .map(|(shape_id, shape)| (shape_id, shape.clone()))
        .collect();
    assert_eq!(
        after_shapes,
        vec![
            (id(1), client),
            (id(2), server),
            (id(3), database),
            (id(4), cache),
            (id(5), ref_connector(id(3), id(4))),
        ]
    );

    // D4: pairing retained source ids [1, 3, 4] with appended tail yields 1->3, 3->4, 4->5.
    let appended_ids: Vec<ShapeId> = after_shapes[before_count..]
        .iter()
        .map(|(shape_id, _)| *shape_id)
        .collect();
    assert_eq!(appended_ids, vec![id(3), id(4), id(5)]);

    let after = import_snapshot(imported.diagram());
    let undone = imported.undo();
    assert_eq!(undone.affected_by_undo(), None);
    assert_eq!(undone.affected_by_redo(), Some(Affected::Whole));
    assert_eq!(import_snapshot(undone.diagram()), before);

    let redone = undone.redo();
    assert_eq!(redone.affected_by_undo(), Some(Affected::Whole));
    assert_eq!(import_snapshot(redone.diagram()), after);
}

/// Rules 3 and 5 of #473: transitive missing-target chains drop out even when the missing id
/// exists in the destination, whereas mutual connector cycles survive with renamed references.
#[test]
fn import_drops_transitive_missing_chains_but_keeps_mutual_connector_cycles() {
    let destination = Diagram::new().add_under(id(7), small_box(ORIGIN));
    let session = Session::new(destination);
    let before = import_snapshot(session.diagram());

    // [connector 8 -> 9, connector 9 -> 7], with 7 absent from source (though present in dest).
    let broken_chain = Diagram::new()
        .add_under(id(8), hanging_to_point(id(9), 10, 1))
        .add_under(id(9), hanging_to_point(id(7), 12, 1));
    let after_broken = session.perform(Command::Import {
        diagram: broken_chain,
    });
    assert!(!after_broken.can_undo());
    assert_eq!(import_snapshot(after_broken.diagram()), before);

    // [connector 8 -> 9, connector 9 -> 8]: mutual cycle survives with renamed ids 1 and 2.
    let cycle = Diagram::new()
        .add_under(id(8), hanging_to_point(id(9), 10, 1))
        .add_under(id(9), hanging_to_point(id(8), 12, 1));
    let after_cycle = session.perform(Command::Import { diagram: cycle });
    assert_eq!(after_cycle.affected_by_undo(), Some(Affected::Whole));
    let shapes: Vec<(ShapeId, Shape)> = after_cycle
        .diagram()
        .shapes()
        .map(|(shape_id, shape)| (shape_id, shape.clone()))
        .collect();
    assert_eq!(
        shapes,
        vec![
            (id(7), small_box(ORIGIN)),
            (id(1), hanging_to_point(id(2), 10, 1)),
            (id(2), hanging_to_point(id(1), 12, 1)),
        ]
    );
}

/// Rules 1, 4 and 7 of #473: importing a single box assigns it `next_id`, resolving a pre-existing
/// destination connector naming that missing id, records `Whole`, and undo makes it unresolved
/// again.
#[test]
fn import_can_resolve_existing_destination_reference_until_undone() {
    let dest = Diagram::numbered_from(NonZeroU16::new(2).expect("nonzero"))
        .add_under(id(1), hanging_to_point(id(2), 9, 1));
    let window = Size {
        width: 12,
        height: 4,
    };
    let before_pic = picture_in(&dest, window);

    let source = Diagram::new().add_under(id(9), small_box(ORIGIN));
    let imported = Session::new(dest).perform(Command::Import { diagram: source });

    assert_eq!(imported.affected_by_undo(), Some(Affected::Whole));
    assert!(imported.diagram().get(id(2)).is_some());
    assert_ne!(picture_in(imported.diagram(), window), before_pic);

    let undone = imported.undo();
    assert_eq!(undone.affected_by_redo(), Some(Affected::Whole));
    assert!(undone.diagram().get(id(2)).is_none());
    assert_eq!(picture_in(undone.diagram(), window), before_pic);
}

/// Rules 1, 2 and 8 of #473: forward references in source drawing order, an occupied destination
/// counter stepping over taken ordinals, and repeated source ids keeping first place / last content.
#[test]
fn import_handles_forward_references_occupied_counter_and_repeated_source_ids() {
    // Destination has id 2 already taken while next_id stands at 2 -> fresh ids step over 2.
    let destination = Diagram::numbered_from(NonZeroU16::new(2).expect("nonzero"))
        .add_under(id(2), small_box(Pos { x: 20, y: 0 }));

    // Source: connector 10 placed BEFORE its target box 20; id 10 initially broken (names 99)
    // then replaced via repeated add_under with a valid forward reference to 20.
    let target_box = small_box(Pos { x: 10, y: 0 });
    let source = Diagram::new()
        .add_under(id(10), hanging_to_point(id(99), 5, 1))
        .add_under(id(20), target_box.clone())
        .add_under(id(10), hanging_to_point(id(20), 5, 1));

    let imported = Session::new(destination).perform(Command::Import { diagram: source });
    let shapes: Vec<(ShapeId, Shape)> = imported
        .diagram()
        .shapes()
        .map(|(shape_id, shape)| (shape_id, shape.clone()))
        .collect();
    assert_eq!(
        shapes,
        vec![
            (id(2), small_box(Pos { x: 20, y: 0 })),
            (id(3), hanging_to_point(id(4), 5, 1)),
            (id(4), target_box),
        ]
    );
    assert_eq!(
        imported.diagram().next_id(),
        NonZeroU16::new(5).expect("nonzero")
    );
}

/// Rules 4, 5, 6 and 7 of #473: clear followed by import walks cleanly in both directions;
/// empty / all-omitted imports preserve redo; changing import from behind the end discards redo.
#[test]
fn import_history_with_clear_noop_and_redo_discard() {
    let original = one_box(ORIGIN);
    let original_snap = import_snapshot(&original);
    let imported_box = small_box(Pos { x: 6, y: 0 });
    let source = Diagram::new().add(imported_box.clone()).0;

    let cleared = Session::new(original).perform(Command::Clear);
    let after_import = cleared.perform(Command::Import {
        diagram: source.clone(),
    });
    let imported_snap = import_snapshot(after_import.diagram());

    // First undo leaves empty canvas; second restores original.
    let back_to_empty = after_import.undo();
    assert_eq!(back_to_empty.diagram().shape_count(), 0);
    assert_eq!(back_to_empty.affected_by_undo(), Some(Affected::Whole));
    assert_eq!(back_to_empty.affected_by_redo(), Some(Affected::Whole));

    // Empty and all-omitted imports with redo available record nothing and keep redo intact.
    let after_empty = back_to_empty.perform(Command::Import {
        diagram: Diagram::new(),
    });
    assert!(after_empty.can_redo());
    assert_eq!(after_empty.affected_by_redo(), Some(Affected::Whole));

    let only_broken = Diagram::new().add_under(id(1), hanging_to_point(id(7), 9, 1));
    let after_omitted = after_empty.perform(Command::Import {
        diagram: only_broken,
    });
    assert!(after_omitted.can_redo());
    assert_eq!(
        import_snapshot(after_omitted.redo().diagram()),
        imported_snap
    );

    // Second undo reaches original; two redos return to post-import.
    let back_to_original = back_to_empty.undo();
    assert_eq!(import_snapshot(back_to_original.diagram()), original_snap);
    assert_eq!(
        import_snapshot(back_to_original.redo().redo().diagram()),
        imported_snap
    );

    // Changing import from behind the end discards redo.
    let replacement = back_to_original.perform(Command::Import { diagram: source });
    assert!(!replacement.can_redo());
    assert_eq!(replacement.affected_by_undo(), Some(Affected::Whole));
    assert_eq!(replacement.diagram().shape_count(), 2);
}

/// Rule 9 of #473: only retained figures consume ordinals; issuing `u16::MAX` saturates there;
/// exhausting ordinals mid-import panics without corrupting the caller's original session.
#[test]
fn import_at_u16_max_issues_ceiling_and_mid_import_panic_preserves_session() {
    let max_nz = NonZeroU16::new(u16::MAX).expect("nonzero");
    let destination = Diagram::numbered_from(max_nz);

    // Source has one omitted broken connector and one retained box: only the retained box
    // consumes `u16::MAX`.
    let one_survivor = Diagram::new()
        .add_under(id(1), hanging_to_point(id(99), 5, 1))
        .add_under(id(2), small_box(ORIGIN));
    let imported = Session::new(destination.clone()).perform(Command::Import {
        diagram: one_survivor,
    });
    assert_eq!(imported.diagram().shape_count(), 1);
    assert!(imported.diagram().get(id(u16::MAX)).is_some());
    assert_eq!(imported.diagram().next_id(), max_nz);

    // Two retained figures when only `u16::MAX` is left panics mid-import; the caller's
    // original session remains completely intact.
    let session = Session::new(destination);
    let before = import_snapshot(session.diagram());
    let two_survivors = Diagram::new()
        .add(small_box(ORIGIN))
        .0
        .add(small_box(Pos { x: 6, y: 0 }))
        .0;

    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = session.perform(Command::Import {
            diagram: two_survivors,
        });
    }));
    assert!(
        panicked.is_err(),
        "exhausting ordinals mid-import must panic"
    );
    assert!(!session.can_undo());
    assert!(!session.can_redo());
    assert_eq!(import_snapshot(session.diagram()), before);
}

/// A chain of `count` nested `Batch` commands around `inner`, so the outermost batch runs at depth
/// 1 and the innermost at `count`.
fn nested_batches(count: usize, inner: Command) -> Command {
    (0..count).fold(inner, |command, _| Command::Batch {
        commands: vec![command],
    })
}

/// Holds that `command` evaluates to `Noop` both when performed and when previewed.
fn assert_noop(session: &Session, command: Command, label: &str) {
    assert!(
        matches!(session.preview(&command), PreviewOutcome::Noop),
        "{label}: expected preview Noop"
    );
    assert!(
        matches!(session.try_perform(command), PerformOutcome::Noop),
        "{label}: expected try_perform Noop"
    );
}

/// A connector whose `from` is a reference to an identity the diagram does not hold.
fn broken_reference_session() -> Session {
    let diagram = Diagram::new()
        .add(Shape::Connector {
            from: Endpoint::reference(
                Reference::new(id(99), Anchor::Right, Delta::ZERO, 0),
                Terminal::Arm,
            ),
            to: Endpoint::absolute(Pos { x: 8, y: 4 }, Direction::Left, Terminal::Arm),
            stroke: Stroke::from("light"),
        })
        .0;
    Session::new(diagram)
}

#[test]
fn try_perform_records_step_only_on_applied_and_preserves_redo_on_noop_and_invalid() {
    let session = Session::new(the_fixture());
    let initial_pic = picture_in(session.diagram(), FIXTURE);
    let moved = session.perform(Command::Move {
        id: id(1),
        by: Delta { dx: 1, dy: 0 },
    });
    let behind = moved.undo();
    assert!(behind.can_redo(), "the setup leaves a redo branch ahead");

    let noop = behind.try_perform(Command::Move {
        id: id(1),
        by: Delta::ZERO,
    });
    assert!(matches!(noop, PerformOutcome::Noop));
    assert!(
        !behind
            .try_perform(Command::Move {
                id: id(1),
                by: Delta::ZERO
            })
            .is_applied()
    );
    assert!(behind.can_redo(), "a noop preserves the redo branch");
    assert!(!behind.can_undo());

    let invalid = behind.try_perform(Command::Move {
        id: id(99),
        by: Delta { dx: 1, dy: 0 },
    });
    assert!(matches!(
        invalid,
        PerformOutcome::Invalid(CommandError::ShapeNotFound(missing)) if missing == id(99)
    ));
    assert!(
        behind.can_redo(),
        "an invalid command preserves the redo branch"
    );
    assert!(!behind.can_undo());
    assert_eq!(picture_in(behind.diagram(), FIXTURE), initial_pic);

    let applied = behind.try_perform(Command::Move {
        id: id(1),
        by: Delta { dx: 1, dy: 0 },
    });
    let PerformOutcome::Applied {
        session: after,
        affected,
    } = applied
    else {
        panic!("a move that changes the diagram must be Applied");
    };
    assert_eq!(affected, Affected::One(id(1)));
    assert_eq!(after.affected_by_undo(), Some(Affected::One(id(1))));
    assert!(after.can_undo());
    assert!(
        !after.can_redo(),
        "an applied command truncates the redo branch"
    );
    assert_eq!(
        picture_in(after.undo().diagram(), FIXTURE),
        initial_pic,
        "one undo returns to the state the command found"
    );
}

/// Small helper so the test above reads without an extra `matches!`.
trait PerformOutcomeExt {
    fn is_applied(&self) -> bool;
}

impl PerformOutcomeExt for PerformOutcome {
    fn is_applied(&self) -> bool {
        matches!(self, PerformOutcome::Applied { .. })
    }
}

#[test]
fn perform_delegates_to_try_perform_ignoring_noop_and_invalid() {
    let session = Session::new(the_fixture());
    let initial_pic = picture_in(session.diagram(), FIXTURE);

    let noop = session.perform(Command::Move {
        id: id(1),
        by: Delta::ZERO,
    });
    assert_eq!(picture_in(noop.diagram(), FIXTURE), initial_pic);
    assert!(!noop.can_undo(), "a noop records no step through perform");

    let invalid = session.perform(Command::Move {
        id: id(99),
        by: Delta { dx: 1, dy: 0 },
    });
    assert_eq!(picture_in(invalid.diagram(), FIXTURE), initial_pic);
    assert!(
        !invalid.can_undo(),
        "an invalid command records no step through perform"
    );

    let command = Command::Move {
        id: id(1),
        by: Delta { dx: 1, dy: 0 },
    };
    let via_perform = session.perform(command.clone());
    let PerformOutcome::Applied {
        session: via_try, ..
    } = session.try_perform(command)
    else {
        panic!("the applied move must be Applied");
    };
    assert_eq!(
        picture_in(via_perform.diagram(), FIXTURE),
        picture_in(via_try.diagram(), FIXTURE),
        "perform returns what try_perform records"
    );
    assert!(via_perform.can_undo());
}

#[test]
fn preview_returns_outcome_without_mutating_session_or_history() {
    let session = Session::new(the_fixture());
    let initial_pic = picture_in(session.diagram(), FIXTURE);

    let invalid = session.preview(&Command::Move {
        id: id(99),
        by: Delta { dx: 1, dy: 0 },
    });
    assert!(matches!(
        invalid,
        PreviewOutcome::Invalid(CommandError::ShapeNotFound(missing)) if missing == id(99)
    ));

    let noop = session.preview(&Command::Move {
        id: id(1),
        by: Delta::ZERO,
    });
    assert!(matches!(noop, PreviewOutcome::Noop));

    let command = Command::Move {
        id: id(1),
        by: Delta { dx: 2, dy: 0 },
    };
    let PreviewOutcome::Applied { diagram, affected } = session.preview(&command) else {
        panic!("a move that changes the diagram must preview as Applied");
    };
    assert_eq!(affected, Affected::One(id(1)));
    assert_ne!(picture_in(&diagram, FIXTURE), initial_pic);
    assert_eq!(
        picture_in(session.diagram(), FIXTURE),
        initial_pic,
        "preview does not mutate the session's diagram"
    );
    assert!(!session.can_undo());
    assert!(!session.can_redo());

    // With a redo branch ahead, a preview leaves it intact as well.
    let moved = session.perform(command.clone());
    let behind = moved.undo();
    assert!(behind.can_redo());
    let _ = behind.preview(&Command::Clear);
    assert!(
        behind.can_redo(),
        "a preview discards no pending redo steps"
    );
    assert_eq!(picture_in(behind.diagram(), FIXTURE), initial_pic);

    // The previewed diagram is exactly what performing the command leaves.
    assert_eq!(
        picture_in(moved.diagram(), FIXTURE),
        picture_in(&diagram, FIXTURE)
    );
}

#[test]
fn try_perform_classifies_missing_id_and_incompatible_shape_kinds_as_invalid() {
    let session = Session::new(the_fixture());
    let invalid = |command: Command| match session.try_perform(command) {
        PerformOutcome::Invalid(error) => error,
        other => panic!("expected Invalid, got applied={}", other.is_applied()),
    };

    assert_eq!(
        invalid(Command::Move {
            id: id(99),
            by: Delta { dx: 1, dy: 0 },
        }),
        CommandError::ShapeNotFound(id(99))
    );
    assert_eq!(
        invalid(Command::Resize {
            id: id(3),
            by: Delta { dx: 1, dy: 0 },
        }),
        CommandError::IncompatibleShapeKind {
            id: id(3),
            expected: "box or line"
        }
    );
    assert_eq!(
        invalid(Command::RotateLine { id: id(1) }),
        CommandError::IncompatibleShapeKind {
            id: id(1),
            expected: "line"
        }
    );
    assert_eq!(
        invalid(Command::SetText {
            id: id(3),
            text: None,
        }),
        CommandError::IncompatibleShapeKind {
            id: id(3),
            expected: "box"
        }
    );
    assert_eq!(
        invalid(Command::InvertTerminals { id: id(1) }),
        CommandError::IncompatibleShapeKind {
            id: id(1),
            expected: "connector"
        }
    );
    assert_eq!(
        invalid(Command::Hang {
            id: id(1),
            end: End::From,
            target: id(2),
            anchor: Anchor::Top,
        }),
        CommandError::IncompatibleShapeKind {
            id: id(1),
            expected: "connector"
        }
    );
}

#[test]
fn try_perform_classifies_endpoint_and_target_precondition_failures_as_invalid() {
    let session = Session::new(the_fixture());
    let invalid = |session: &Session, command: Command| match session.try_perform(command) {
        PerformOutcome::Invalid(error) => error,
        _ => panic!("expected Invalid"),
    };

    assert_eq!(
        invalid(
            &session,
            Command::Hang {
                id: id(3),
                end: End::From,
                target: id(99),
                anchor: Anchor::Top,
            }
        ),
        CommandError::InvalidTarget(id(99))
    );
    assert_eq!(
        invalid(
            &session,
            Command::Hang {
                id: id(3),
                end: End::From,
                target: id(3),
                anchor: Anchor::Top,
            }
        ),
        CommandError::InvalidTarget(id(3))
    );
    assert_eq!(
        invalid(
            &session,
            Command::ResetEndpoint {
                id: id(3),
                end: End::From,
            }
        ),
        CommandError::EndpointAlreadyAbsolute {
            id: id(3),
            end: End::From
        }
    );
    assert_eq!(
        invalid(
            &session,
            Command::DetachEndpoint {
                id: id(3),
                end: End::To,
            }
        ),
        CommandError::EndpointAlreadyAbsolute {
            id: id(3),
            end: End::To
        }
    );

    let hung = session.perform(Command::Hang {
        id: id(3),
        end: End::From,
        target: id(1),
        anchor: Anchor::Bottom,
    });
    assert_eq!(
        invalid(
            &hung,
            Command::SetEndpointLeaving {
                id: id(3),
                end: End::From,
                leaving: Direction::Up,
            }
        ),
        CommandError::EndpointIsReference {
            id: id(3),
            end: End::From
        }
    );

    let broken = broken_reference_session();
    assert_eq!(
        invalid(
            &broken,
            Command::DetachEndpoint {
                id: id(1),
                end: End::From,
            }
        ),
        CommandError::UnresolvedReference {
            id: id(1),
            end: End::From
        }
    );
}

#[test]
fn try_perform_classifies_unchanged_applicable_commands_as_noop() {
    let session = Session::new(the_fixture());

    assert_noop(
        &session,
        Command::Move {
            id: id(1),
            by: Delta::ZERO,
        },
        "zero move",
    );
    assert_noop(
        &session,
        Command::Resize {
            id: id(1),
            by: Delta::ZERO,
        },
        "zero resize",
    );
    assert_noop(
        &session,
        Command::MoveEndpoint {
            id: id(3),
            end: End::From,
            by: Delta::ZERO,
            out: 3,
        },
        "absolute endpoint ignores out",
    );
    assert_noop(
        &session,
        Command::SetStroke {
            id: id(1),
            stroke: Stroke::from("light"),
        },
        "same stroke",
    );
    assert_noop(
        &session,
        Command::SetText {
            id: id(1),
            text: None,
        },
        "same text",
    );
    assert_noop(
        &session,
        Command::SetEndpointTerminal {
            id: id(3),
            end: End::From,
            terminal: Terminal::Arm,
        },
        "same terminal",
    );
    assert_noop(
        &session,
        Command::SetEndpointLeaving {
            id: id(3),
            end: End::From,
            leaving: Direction::Right,
        },
        "same leaving",
    );
    assert_noop(
        &session,
        Command::SetEndpointPoint {
            id: id(3),
            end: End::From,
            at: Pos { x: 0, y: 4 },
            leaving: None,
        },
        "same absolute point",
    );
    assert_noop(
        &session,
        Command::Forward { id: id(3) },
        "front-most forward",
    );
    assert_noop(
        &session,
        Command::ToFront { id: id(3) },
        "front-most to_front",
    );
    assert_noop(
        &session,
        Command::Backward { id: id(1) },
        "back-most backward",
    );
    assert_noop(&session, Command::ToBack { id: id(1) }, "back-most to_back");
}

/// The no-op classification for endpoint commands: hanging where an end already hangs, resetting an
/// endpoint already at zero, and moving a connector attached at both ends.
#[test]
fn try_perform_classifies_hanging_and_attached_end_noops() {
    let session = Session::new(the_fixture());
    let hung = session.perform(Command::Hang {
        id: id(3),
        end: End::From,
        target: id(1),
        anchor: Anchor::Bottom,
    });
    assert_noop(
        &hung,
        Command::Hang {
            id: id(3),
            end: End::From,
            target: id(1),
            anchor: Anchor::Bottom,
        },
        "same hang",
    );
    assert_noop(
        &hung,
        Command::ResetEndpoint {
            id: id(3),
            end: End::From,
        },
        "already reset",
    );
    let both_hung = hung.perform(Command::Hang {
        id: id(3),
        end: End::To,
        target: id(2),
        anchor: Anchor::Bottom,
    });
    assert_noop(
        &both_hung,
        Command::Move {
            id: id(3),
            by: Delta { dx: 1, dy: 0 },
        },
        "fully attached connector move",
    );
}

/// The other half of the no-op classification: `Clear` on an empty diagram, `Import` that retains
/// nothing (even when the source holds a connector that is pruned), and a resize along a line's
/// orthogonal axis.
#[test]
fn try_perform_classifies_empty_clear_import_and_line_noops() {
    let session = Session::new(the_fixture());
    let empty = Session::new(Diagram::new());
    assert_noop(&empty, Command::Clear, "clear on empty diagram");
    assert_noop(
        &session,
        Command::Import {
            diagram: Diagram::new(),
        },
        "import retaining nothing",
    );
    assert_noop(
        &broken_reference_session(),
        Command::Import {
            diagram: Diagram::new()
                .add(Shape::Connector {
                    from: Endpoint::reference(
                        Reference::new(id(99), Anchor::Top, Delta::ZERO, 0),
                        Terminal::Arm,
                    ),
                    to: Endpoint::absolute(Pos { x: 0, y: 0 }, Direction::Left, Terminal::Arm),
                    stroke: Stroke::from("light"),
                })
                .0,
        },
        "import pruned to nothing",
    );

    let line_session = Session::new(
        Diagram::new()
            .add(Shape::Line {
                at: ORIGIN,
                len: 3,
                orientation: Orientation::Horizontal,
                stroke: Stroke::from("light"),
            })
            .0,
    );
    assert_noop(
        &line_session,
        Command::Resize {
            id: id(1),
            by: Delta { dx: 0, dy: 2 },
        },
        "resize along a line's orthogonal axis",
    );
}

#[test]
fn batch_applies_single_target_commands_as_one_undo_step_with_affected_one() {
    let session = Session::new(the_fixture());
    let command = Command::Batch {
        commands: vec![
            Command::Move {
                id: id(1),
                by: Delta { dx: 2, dy: 1 },
            },
            Command::Resize {
                id: id(1),
                by: Delta { dx: -2, dy: -1 },
            },
        ],
    };

    let PerformOutcome::Applied {
        session: after,
        affected,
    } = session.try_perform(command)
    else {
        panic!("top-left resize must be Applied");
    };
    assert_eq!(affected, Affected::One(id(1)));
    assert_eq!(
        after.diagram().get(id(1)),
        Some(&Shape::Box {
            at: Pos { x: 2, y: 1 },
            size: Size {
                width: 2,
                height: 2,
            },
            stroke: Stroke::from("light"),
            fill: None,
            text: None,
        })
    );
    assert_eq!(after.affected_by_undo(), Some(Affected::One(id(1))));
    assert!(!after.can_redo());

    let undone = after.undo();
    assert_eq!(
        undone.diagram().get(id(1)),
        session.diagram().get(id(1)),
        "one undo restores the box"
    );
    assert_eq!(undone.affected_by_undo(), None);
}

#[test]
fn batch_clear_and_import_records_one_whole_step() {
    let session = Session::new(the_fixture());
    let initial_pic = picture_in(session.diagram(), FIXTURE);
    let replacement = Diagram::new()
        .add(Shape::Box {
            at: Pos { x: 6, y: 1 },
            size: Size {
                width: 4,
                height: 3,
            },
            stroke: Stroke::from("heavy"),
            fill: None,
            text: None,
        })
        .0;
    let expected_pic = picture_in(&replacement, FIXTURE);

    let PerformOutcome::Applied {
        session: after,
        affected,
    } = session.try_perform(Command::Batch {
        commands: vec![
            Command::Clear,
            Command::Import {
                diagram: replacement,
            },
        ],
    })
    else {
        panic!("clear plus import must be Applied");
    };
    assert_eq!(affected, Affected::Whole);
    assert_eq!(picture_in(after.diagram(), FIXTURE), expected_pic);
    assert_eq!(after.affected_by_undo(), Some(Affected::Whole));

    let undone = after.undo();
    assert_eq!(picture_in(undone.diagram(), FIXTURE), initial_pic);
    assert!(!undone.can_undo());
}

#[test]
fn batch_across_multiple_shapes_records_affected_whole() {
    let session = Session::new(the_fixture());
    let PerformOutcome::Applied { affected, .. } = session.try_perform(Command::Batch {
        commands: vec![
            Command::Move {
                id: id(1),
                by: Delta { dx: 1, dy: 0 },
            },
            Command::Move {
                id: id(2),
                by: Delta { dx: 1, dy: 0 },
            },
        ],
    }) else {
        panic!("moving two boxes must be Applied");
    };
    assert_eq!(affected, Affected::Whole);

    // A noop subcommand is ignored when the applied ones share one figure.
    let PerformOutcome::Applied { affected, .. } = session.try_perform(Command::Batch {
        commands: vec![
            Command::Move {
                id: id(1),
                by: Delta::ZERO,
            },
            Command::Move {
                id: id(1),
                by: Delta { dx: 1, dy: 0 },
            },
        ],
    }) else {
        panic!("one applied move must be Applied");
    };
    assert_eq!(affected, Affected::One(id(1)));

    // Two applied subcommands on the same figure also collapse to One(id).
    let PerformOutcome::Applied { affected, .. } = session.try_perform(Command::Batch {
        commands: vec![
            Command::Move {
                id: id(1),
                by: Delta { dx: 1, dy: 0 },
            },
            Command::Resize {
                id: id(1),
                by: Delta { dx: 1, dy: 0 },
            },
        ],
    }) else {
        panic!("move plus resize must be Applied");
    };
    assert_eq!(affected, Affected::One(id(1)));
}

#[test]
fn batch_rolls_back_atomically_reporting_failing_index_and_preserving_redo() {
    let session = Session::new(the_fixture());
    let initial_pic = picture_in(session.diagram(), FIXTURE);
    let moved = session.perform(Command::Move {
        id: id(1),
        by: Delta { dx: 1, dy: 0 },
    });
    let behind = moved.undo();
    assert!(behind.can_redo());

    let failed = behind.try_perform(Command::Batch {
        commands: vec![
            Command::Move {
                id: id(1),
                by: Delta { dx: 3, dy: 0 },
            },
            Command::Resize {
                id: id(99),
                by: Delta { dx: 1, dy: 0 },
            },
        ],
    });
    assert_eq!(
        match failed {
            PerformOutcome::Invalid(error) => error,
            _ => panic!("the failing batch must be Invalid"),
        },
        CommandError::BatchStepFailed {
            index: 1,
            error: Box::new(CommandError::ShapeNotFound(id(99))),
        }
    );
    assert_eq!(picture_in(behind.diagram(), FIXTURE), initial_pic);
    assert!(!behind.can_undo());
    assert!(behind.can_redo(), "the redo branch survives a failed batch");
    assert_eq!(
        picture_in(behind.redo().diagram(), FIXTURE),
        picture_in(moved.diagram(), FIXTURE)
    );
}

#[test]
fn batch_empty_all_noop_and_net_zero_cancelling_sequences_return_noop() {
    let session = Session::new(the_fixture());
    let moved = session.perform(Command::Move {
        id: id(1),
        by: Delta { dx: 1, dy: 0 },
    });
    let behind = moved.undo();

    for (label, command) in [
        ("empty batch", Command::Batch { commands: vec![] }),
        (
            "all noop",
            Command::Batch {
                commands: vec![
                    Command::Move {
                        id: id(1),
                        by: Delta::ZERO,
                    },
                    Command::Resize {
                        id: id(1),
                        by: Delta::ZERO,
                    },
                ],
            },
        ),
        (
            "cancelling moves",
            Command::Batch {
                commands: vec![
                    Command::Move {
                        id: id(1),
                        by: Delta { dx: 1, dy: 0 },
                    },
                    Command::Move {
                        id: id(1),
                        by: Delta { dx: -1, dy: 0 },
                    },
                ],
            },
        ),
        (
            "forward then backward",
            Command::Batch {
                commands: vec![
                    Command::Forward { id: id(1) },
                    Command::Backward { id: id(1) },
                ],
            },
        ),
        (
            "add then remove",
            Command::Batch {
                commands: vec![
                    Command::Add {
                        shape: small_box(Pos { x: 6, y: 0 }),
                    },
                    Command::Remove { id: id(4) },
                ],
            },
        ),
    ] {
        assert_noop(&behind, command, label);
        assert!(behind.can_redo(), "{label}: redo branch survives");
        assert!(!behind.can_undo(), "{label}: no step recorded");
    }

    // The added-then-removed ordinal is free again because the cancelled batch left next_id alone.
    let PerformOutcome::Applied { session: added, .. } = behind.try_perform(Command::Add {
        shape: small_box(Pos { x: 6, y: 0 }),
    }) else {
        panic!("add must be Applied");
    };
    assert!(
        added.diagram().get(id(4)).is_some(),
        "the cancelled add did not advance the counter"
    );
}

#[test]
fn batch_allows_depth_eight_and_rejects_depth_nine_atomically() {
    assert_eq!(MAX_BATCH_DEPTH, 8);
    let session = Session::new(the_fixture());
    let initial_pic = picture_in(session.diagram(), FIXTURE);
    let move_one = Command::Move {
        id: id(1),
        by: Delta { dx: 1, dy: 0 },
    };

    let eight = session.try_perform(nested_batches(8, move_one.clone()));
    assert!(
        matches!(
            eight,
            PerformOutcome::Applied { affected, .. } if affected == Affected::One(id(1))
        ),
        "depth 8 must apply"
    );

    let nine = session.try_perform(nested_batches(9, move_one));
    let mut expected = CommandError::BatchDepthExceeded;
    for _ in 0..8 {
        expected = CommandError::BatchStepFailed {
            index: 0,
            error: Box::new(expected),
        };
    }
    assert_eq!(
        match nine {
            PerformOutcome::Invalid(error) => error,
            _ => panic!("depth 9 must be Invalid"),
        },
        expected
    );
    assert_eq!(picture_in(session.diagram(), FIXTURE), initial_pic);
    assert!(!session.can_undo());
}

#[test]
fn preview_evaluates_batch_without_mutating_session() {
    let session = Session::new(the_fixture());
    let initial_pic = picture_in(session.diagram(), FIXTURE);
    let command = Command::Batch {
        commands: vec![
            Command::Move {
                id: id(1),
                by: Delta { dx: 2, dy: 0 },
            },
            Command::Resize {
                id: id(1),
                by: Delta { dx: 1, dy: 0 },
            },
        ],
    };

    let PreviewOutcome::Applied { diagram, affected } = session.preview(&command) else {
        panic!("the batch must preview as Applied");
    };
    assert_eq!(affected, Affected::One(id(1)));
    assert_eq!(
        picture_in(session.diagram(), FIXTURE),
        initial_pic,
        "preview leaves the session's diagram alone"
    );
    assert!(!session.can_undo());
    assert!(!session.can_redo());
    assert_eq!(
        picture_in(&diagram, FIXTURE),
        picture_in(session.perform(command).diagram(), FIXTURE)
    );

    let failing = Command::Batch {
        commands: vec![
            Command::Move {
                id: id(1),
                by: Delta { dx: 2, dy: 0 },
            },
            Command::Resize {
                id: id(99),
                by: Delta { dx: 1, dy: 0 },
            },
        ],
    };
    assert_eq!(
        match session.preview(&failing) {
            PreviewOutcome::Invalid(error) => error,
            _ => panic!("the failing batch must preview as Invalid"),
        },
        CommandError::BatchStepFailed {
            index: 1,
            error: Box::new(CommandError::ShapeNotFound(id(99))),
        }
    );

    assert_noop(
        &session,
        Command::Batch {
            commands: vec![
                Command::Move {
                    id: id(1),
                    by: Delta { dx: 1, dy: 0 },
                },
                Command::Move {
                    id: id(1),
                    by: Delta { dx: -1, dy: 0 },
                },
            ],
        },
        "net-zero batch preview",
    );
}

#[test]
fn command_error_display_formats_readable_messages_and_implements_error() {
    fn assert_error<E: std::error::Error>() {}
    assert_error::<CommandError>();

    assert_eq!(
        CommandError::ShapeNotFound(id(7)).to_string(),
        "shape 7 not found"
    );
    assert_eq!(
        CommandError::IncompatibleShapeKind {
            id: id(3),
            expected: "connector"
        }
        .to_string(),
        "shape 3 cannot be targeted: expected connector"
    );
    assert_eq!(
        CommandError::InvalidTarget(id(9)).to_string(),
        "target 9 is missing or answers no anchors"
    );
    assert_eq!(
        CommandError::EndpointAlreadyAbsolute {
            id: id(3),
            end: End::From
        }
        .to_string(),
        "shape 3's from endpoint is already absolute"
    );
    assert_eq!(
        CommandError::EndpointIsReference {
            id: id(3),
            end: End::To
        }
        .to_string(),
        "shape 3's to endpoint is attached to a figure"
    );
    assert_eq!(
        CommandError::UnresolvedReference {
            id: id(3),
            end: End::From
        }
        .to_string(),
        "shape 3's from endpoint does not resolve"
    );
    assert_eq!(
        CommandError::BatchStepFailed {
            index: 1,
            error: Box::new(CommandError::ShapeNotFound(id(7))),
        }
        .to_string(),
        "batch step 1 failed: shape 7 not found"
    );
    assert_eq!(
        CommandError::BatchDepthExceeded.to_string(),
        "batch nesting exceeds 8 levels"
    );

    let inner = CommandError::ShapeNotFound(id(7));
    let batch = CommandError::BatchStepFailed {
        index: 1,
        error: Box::new(inner.clone()),
    };
    assert!(
        std::error::Error::source(&batch)
            .and_then(|source| source.downcast_ref::<CommandError>())
            .is_some_and(|source| source == &inner)
    );
    for error in [
        inner,
        CommandError::IncompatibleShapeKind {
            id: id(3),
            expected: "connector",
        },
        CommandError::InvalidTarget(id(9)),
        CommandError::EndpointAlreadyAbsolute {
            id: id(3),
            end: End::From,
        },
        CommandError::EndpointIsReference {
            id: id(3),
            end: End::To,
        },
        CommandError::UnresolvedReference {
            id: id(3),
            end: End::From,
        },
        CommandError::BatchDepthExceeded,
    ] {
        assert!(std::error::Error::source(&error).is_none());
    }
}
