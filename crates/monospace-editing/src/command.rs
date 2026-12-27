//! What a caller means to do to a diagram: one thing, with the fields that go with it, and the
//! diagram's own operation underneath. See the _Vocabulary_ row for `Command` and §2 of
//! [`docs/editing-model.md`](../../../docs/editing-model.md).

use std::collections::HashSet;
use std::fmt;

use monospace_diagram::{
    Anchor, Delta, Diagram, Direction, End, Endpoint, EndpointAt, Pos, Reference, Shape, ShapeId,
    Stroke, Terminal, Text,
};

/// The deepest a `Command::Batch` may nest, counting the outermost batch as depth `1`.
///
/// A batch entered at a depth above this answers `Invalid(CommandError::BatchDepthExceeded)`
/// with no effect on the session, which bounds recursion for every caller in one place.
pub const MAX_BATCH_DEPTH: usize = 8;

/// The scope a command recorded as its step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Affected {
    /// A command with one target figure.
    One(ShapeId),
    /// A command that changed the whole diagram.
    Whole,
}

/// One thing a caller means to do to a diagram.
///
/// **It carries the meaning and not the finished figure, and each one says which of the diagram's
/// eight operations it becomes.** `Replace(ShapeId, Shape)` would restate the diagram's own
/// operation and throw away what the caller knew — a delta is what a person reading a list of
/// these recognizes, and what a line of a script has to be written in either way — and the
/// decision of which operation a meaning becomes is the work of this layer rather than of every
/// caller that has one.
///
/// **The set is open and a command added to it is additive.** A session already does whatever a
/// command says, so one more meaning is one more arm here and nothing else. The set below is
/// what the callers so far needed and is no promise that its size is final.
///
/// The identities are compared by value, so one issued by another diagram is a well-formed value
/// matching nothing here — the same answer the diagram gives everything that names a figure it
/// does not hold. **A command that changes nothing is not a step** (#285): the session records one
/// only for the diagram a command leaves, so one naming a figure the diagram does not hold, one
/// whose change gives the figure back, and a clear on an already empty diagram leave the history
/// where it was. See [`Session`](crate::Session) and §5 of the model.
#[derive(Clone)]
pub enum Command {
    /// The figure goes `by`, along each axis.
    ///
    /// A connector moves through its fixed endpoints only: an attached endpoint stays on the figure
    /// it hangs from, so a half-attached connector stretches and one attached at both ends comes
    /// back equal and records no step.
    Move {
        /// The figure to move.
        id: ShapeId,
        /// How far, along each screen axis. Negative amounts move against it.
        by: Delta,
    },
    /// The figure becomes so much wider and taller, or a line longer or shorter along its orientation.
    Resize {
        /// The figure to resize.
        id: ShapeId,
        /// How much the size changes along screen axes: for a box `dx` is width and `dy` is height;
        /// for a line the component along its orientation changes its length.
        by: Delta,
    },
    /// The line's orientation is toggled between horizontal and vertical.
    RotateLine {
        /// The line whose orientation is being toggled.
        id: ShapeId,
    },
    /// The figure's stroke is replaced with `stroke`.
    SetStroke {
        /// The figure whose stroke is being set.
        id: ShapeId,
        /// The stroke to apply.
        stroke: Stroke,
    },
    /// The box's text is replaced with `text`, or taken out when it is `None`.
    SetText {
        /// The box whose text is being set.
        id: ShapeId,
        /// The block to store, or `None` for no text at all.
        text: Option<Text>,
    },
    /// The connector's terminals are swapped.
    InvertTerminals {
        /// The connector whose terminals are being inverted.
        id: ShapeId,
    },
    /// The connector's endpoint specified by `end` goes `by` and adjusts standoff by `out`.
    MoveEndpoint {
        /// The connector whose endpoint is being moved.
        id: ShapeId,
        /// Which endpoint is targeted (`From` or `To`).
        end: End,
        /// How far to move the endpoint along screen axes.
        by: Delta,
        /// How far outward to adjust standoff.
        out: i16,
    },
    /// The connector's endpoint specified by `end` has its offset and standoff reset to zero.
    ResetEndpoint {
        /// The connector whose endpoint is being reset.
        id: ShapeId,
        /// Which endpoint is targeted (`From` or `To`).
        end: End,
    },
    /// The connector's endpoint specified by `end` has its terminal replaced by `terminal`.
    SetEndpointTerminal {
        /// The connector whose endpoint terminal is being set.
        id: ShapeId,
        /// Which endpoint is targeted (`From` or `To`).
        end: End,
        /// The terminal style to apply.
        terminal: Terminal,
    },
    /// The connector's endpoint specified by `end` is detached into an absolute canvas position.
    DetachEndpoint {
        /// The connector whose endpoint is being detached.
        id: ShapeId,
        /// Which endpoint is targeted (`From` or `To`).
        end: End,
    },
    /// The connector's detached endpoint specified by `end` has its departure direction set to `leaving`.
    SetEndpointLeaving {
        /// The connector whose endpoint leaving direction is being set.
        id: ShapeId,
        /// Which endpoint is targeted (`From` or `To`).
        end: End,
        /// The direction the connector leaves the endpoint in.
        leaving: Direction,
    },
    /// The connector's endpoint specified by `end` is set to the absolute point `at`.
    ///
    /// Works on a detached or an attached endpoint; an attached endpoint becomes an absolute point
    /// at `at`. When `leaving` is `None` the endpoint keeps the direction it leaves in — derived
    /// from its anchor for an attached endpoint — and otherwise it leaves in `leaving`.
    SetEndpointPoint {
        /// The connector whose endpoint is being set.
        id: ShapeId,
        /// Which endpoint is targeted (`From` or `To`).
        end: End,
        /// The point on the canvas where the endpoint stands.
        at: Pos,
        /// The direction the connector leaves the endpoint in, or `None` to keep the current one.
        leaving: Option<Direction>,
    },
    /// One end of a connector hangs from one of `target`'s four sides.
    ///
    /// A detached or already-attached endpoint becomes a reference to `target`'s side with zero
    /// offset and standoff, so re-attaching replaces target, anchor, offset and standoff; hanging
    /// where the end already hangs is no change.
    Hang {
        /// The connector whose end is being hung.
        id: ShapeId,
        /// Which endpoint hangs (`From` or `To`).
        end: End,
        /// The figure the end hangs from.
        target: ShapeId,
        /// Which of that figure's four sides it hangs from.
        anchor: Anchor,
    },
    /// The figure goes one place toward the front of the order.
    Forward {
        /// The figure to move forward.
        id: ShapeId,
    },
    /// The figure goes one place toward the back of the order.
    Backward {
        /// The figure to move backward.
        id: ShapeId,
    },
    /// The figure goes to the front of the order.
    ToFront {
        /// The figure to move to the front.
        id: ShapeId,
    },
    /// The figure goes to the back of the order.
    ToBack {
        /// The figure to move to the back.
        id: ShapeId,
    },
    /// The figure is added to the front of the drawing order.
    Add {
        /// The figure to add.
        shape: Shape,
    },
    /// The figure is taken out.
    Remove {
        /// The figure to take out.
        id: ShapeId,
    },
    /// The diagram is emptied, preserving its counter.
    Clear,
    /// The retained figures of `diagram` are appended in one step.
    Import {
        /// The diagram whose retained figures are imported.
        diagram: Diagram,
    },
    /// The commands run in order as one atomic step.
    ///
    /// Each subcommand is evaluated against the diagram the previous one left. If any returns
    /// `Invalid`, the whole batch is invalid with `BatchStepFailed { index, error }` and nothing
    /// changes. A batch whose applied subcommands cancel out to the starting diagram is a no-op.
    /// Nesting is bounded by [`MAX_BATCH_DEPTH`].
    Batch {
        /// The subcommands, in the order they run.
        commands: Vec<Command>,
    },
}

/// Why a command could not be applied to the diagram it was given.
///
/// Every precondition failure of the 22 commands is one of these variants; a command that is
/// applicable but changes nothing is not an error and is reported as a no-op instead.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandError {
    /// The command names a shape the diagram does not hold.
    ShapeNotFound(ShapeId),
    /// The command targets a shape of the wrong kind.
    IncompatibleShapeKind {
        /// The shape the command named.
        id: ShapeId,
        /// What kind of shape the command requires.
        expected: &'static str,
    },
    /// `Hang` names a target that is missing or answers no anchors.
    InvalidTarget(ShapeId),
    /// `ResetEndpoint` or `DetachEndpoint` targets an endpoint that is already absolute.
    EndpointAlreadyAbsolute {
        /// The connector that holds the endpoint.
        id: ShapeId,
        /// Which endpoint was targeted.
        end: End,
    },
    /// `SetEndpointLeaving` targets an endpoint attached to a figure.
    EndpointIsReference {
        /// The connector that holds the endpoint.
        id: ShapeId,
        /// Which endpoint was targeted.
        end: End,
    },
    /// `DetachEndpoint` targets a reference that does not resolve in the diagram.
    UnresolvedReference {
        /// The connector that holds the endpoint.
        id: ShapeId,
        /// Which endpoint was targeted.
        end: End,
    },
    /// A subcommand of a `Batch` was invalid.
    BatchStepFailed {
        /// The index of the failing subcommand in the batch.
        index: usize,
        /// The error the failing subcommand returned.
        error: Box<CommandError>,
    },
    /// A `Batch` nested deeper than [`MAX_BATCH_DEPTH`].
    BatchDepthExceeded,
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ShapeNotFound(id) => write!(f, "shape {id} not found"),
            Self::IncompatibleShapeKind { id, expected } => {
                write!(f, "shape {id} cannot be targeted: expected {expected}")
            }
            Self::InvalidTarget(target) => {
                write!(f, "target {target} is missing or answers no anchors")
            }
            Self::EndpointAlreadyAbsolute { id, end } => write!(
                f,
                "shape {id}'s {} endpoint is already absolute",
                end_name(*end)
            ),
            Self::EndpointIsReference { id, end } => write!(
                f,
                "shape {id}'s {} endpoint is attached to a figure",
                end_name(*end)
            ),
            Self::UnresolvedReference { id, end } => write!(
                f,
                "shape {id}'s {} endpoint does not resolve",
                end_name(*end)
            ),
            Self::BatchStepFailed { index, error } => {
                write!(f, "batch step {index} failed: {error}")
            }
            Self::BatchDepthExceeded => {
                write!(f, "batch nesting exceeds {MAX_BATCH_DEPTH} levels")
            }
        }
    }
}

impl std::error::Error for CommandError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::BatchStepFailed { error, .. } => Some(error.as_ref()),
            _ => None,
        }
    }
}

/// `from` or `to`, for the messages a [`CommandError`] writes.
fn end_name(end: End) -> &'static str {
    match end {
        End::From => "from",
        End::To => "to",
    }
}

/// The outcome of evaluating a command against a diagram, before a session wraps it.
pub(crate) enum Evaluation {
    /// The command changed the diagram.
    Applied {
        /// The diagram the command left.
        diagram: Diagram,
        /// The scope the command touched.
        affected: Affected,
    },
    /// The command is applicable but leaves the diagram as it found it.
    Noop,
    /// The command violates a precondition of the diagram it was given.
    Invalid(CommandError),
}

impl Command {
    /// The one of the diagram's eight operations this command is, carried out on `diagram`.
    ///
    /// **The whole of this method is the layer's mapping**, and it is why a caller does not have to
    /// write it: reading the figure, rebuilding the one end that changes and keeping everything
    /// else is logic that is subtly wrong in four different ways when each caller writes it. Every
    /// operation is the diagram's and unchanged, and a command that changed the diagram by any
    /// other way is not a command.
    ///
    /// **It takes the diagram and returns a typed outcome rather than writing into it**: `Applied`
    /// carries the diagram the command left beside the scope it touched, `Noop` says the command is
    /// applicable but leaves the diagram as it found it, and `Invalid(CommandError)` names the
    /// precondition that failed — including a command naming a figure the diagram does not hold,
    /// which answers `ShapeNotFound` rather than silently leaving the diagram unchanged.
    ///
    /// **`pub(crate)` and no longer the public way in.** A caller performs a command by handing it
    /// to a session — `Session::perform` is where it is recorded, discarded-with and carried out,
    /// and only the session can do any of that. **What this method stays is what the model's
    /// "a command that changed the diagram by any other way is not a command" is about**: it is
    /// reachable from inside the crate and nowhere else, so the claim is a rule about the type
    /// rather than a request from outside it.
    ///
    /// **`Noop` means the command is applicable and leaves the diagram as it found it; it is not a
    /// failure.** A change that gives the figure back as it was, a figure brought forward or to
    /// the front when it is already at the front, or backward or to the back when it is already at
    /// the back, and a clear on an already empty diagram are one answer: nothing changed.
    /// **`Invalid` is the other answer**: a figure the diagram does not hold, a figure of the
    /// wrong kind, or an endpoint or target that violates the command's precondition, each naming
    /// the precondition in a [`CommandError`].
    ///
    /// **The scope is handed back rather than read off the command at walk time**, because
    /// `Add` is the one single-target command that cannot name the figure it creates: the diagram
    /// assigns it, and this is the call that learns which one it was. Every other single-target
    /// command names its figure — with `Hang` naming the connector rather than the target it hangs
    /// from — and records `Affected::One(id)`. Whole-diagram commands (`Clear`, `Import`) record
    /// `Affected::Whole`, and `Batch` records `Affected::One(id)` only when every applied
    /// subcommand touched that same one figure and `Affected::Whole` otherwise.
    ///
    /// **`depth` is the batch nesting depth this evaluation runs at**, where the outermost `Batch`
    /// is evaluated at depth `1` and a nested one at `depth + 1`. Commands other than `Batch` ignore
    /// it; a `Batch` entered above [`MAX_BATCH_DEPTH`] is invalid.
    #[expect(
        clippy::too_many_lines,
        reason = "the flat match keeps all 22 commands' outcomes in one place"
    )]
    pub(crate) fn evaluate(&self, diagram: &Diagram, depth: usize) -> Evaluation {
        match self {
            Self::Add { shape } => {
                let (made, id) = diagram.add(shape.clone());
                Evaluation::Applied {
                    diagram: made,
                    affected: Affected::One(id),
                }
            }
            Self::Move { id, by } => match diagram.get(*id) {
                None => Evaluation::Invalid(CommandError::ShapeNotFound(*id)),
                Some(shape) => applied_or_noop(diagram, *id, shape, shape.displaced_by(*by)),
            },
            Self::Resize { id, by } => match diagram.get(*id) {
                None => Evaluation::Invalid(CommandError::ShapeNotFound(*id)),
                Some(Shape::Connector { .. }) => {
                    Evaluation::Invalid(CommandError::IncompatibleShapeKind {
                        id: *id,
                        expected: "box or line",
                    })
                }
                Some(shape) => applied_or_noop(diagram, *id, shape, shape.resized_by(*by)),
            },
            Self::RotateLine { id } => match diagram.get(*id) {
                None => Evaluation::Invalid(CommandError::ShapeNotFound(*id)),
                Some(shape) if !matches!(shape, Shape::Line { .. }) => {
                    Evaluation::Invalid(CommandError::IncompatibleShapeKind {
                        id: *id,
                        expected: "line",
                    })
                }
                Some(shape) => {
                    applied_or_noop(diagram, *id, shape, shape.with_rotated_orientation())
                }
            },
            Self::SetStroke { id, stroke } => match diagram.get(*id) {
                None => Evaluation::Invalid(CommandError::ShapeNotFound(*id)),
                Some(shape) => {
                    let stroke = stroke.clone();
                    applied_or_noop(diagram, *id, shape, shape.with_stroke(stroke))
                }
            },
            Self::SetText { id, text } => match diagram.get(*id) {
                None => Evaluation::Invalid(CommandError::ShapeNotFound(*id)),
                Some(shape) if !matches!(shape, Shape::Box { .. }) => {
                    Evaluation::Invalid(CommandError::IncompatibleShapeKind {
                        id: *id,
                        expected: "box",
                    })
                }
                Some(shape) => {
                    let text = text.clone();
                    applied_or_noop(diagram, *id, shape, shape.with_text(text))
                }
            },
            Self::InvertTerminals { id } => {
                connector_change(diagram, *id, Shape::with_inverted_terminals)
            }
            Self::MoveEndpoint { id, end, by, out } => connector_change(diagram, *id, |shape| {
                shape.with_endpoint_moved(*end, *by, *out)
            }),
            Self::ResetEndpoint { id, end } => match diagram.get(*id) {
                None => Evaluation::Invalid(CommandError::ShapeNotFound(*id)),
                Some(shape @ Shape::Connector { from, to, .. }) => {
                    if matches!(endpoint(from, to, *end).at, EndpointAt::Absolute { .. }) {
                        Evaluation::Invalid(CommandError::EndpointAlreadyAbsolute {
                            id: *id,
                            end: *end,
                        })
                    } else {
                        applied_or_noop(diagram, *id, shape, shape.with_endpoint_reset(*end))
                    }
                }
                Some(_) => Evaluation::Invalid(CommandError::IncompatibleShapeKind {
                    id: *id,
                    expected: "connector",
                }),
            },
            Self::SetEndpointTerminal { id, end, terminal } => {
                connector_change(diagram, *id, |s| {
                    s.with_endpoint_terminal(*end, terminal.clone())
                })
            }
            Self::DetachEndpoint { id, end } => match diagram.get(*id) {
                None => Evaluation::Invalid(CommandError::ShapeNotFound(*id)),
                Some(shape @ Shape::Connector { from, to, .. }) => {
                    let targeted = endpoint(from, to, *end);
                    if matches!(targeted.at, EndpointAt::Absolute { .. }) {
                        Evaluation::Invalid(CommandError::EndpointAlreadyAbsolute {
                            id: *id,
                            end: *end,
                        })
                    } else if targeted.resolve(diagram).is_none() {
                        Evaluation::Invalid(CommandError::UnresolvedReference {
                            id: *id,
                            end: *end,
                        })
                    } else {
                        applied_or_noop(
                            diagram,
                            *id,
                            shape,
                            shape.with_endpoint_detached(*end, diagram),
                        )
                    }
                }
                Some(_) => Evaluation::Invalid(CommandError::IncompatibleShapeKind {
                    id: *id,
                    expected: "connector",
                }),
            },
            Self::SetEndpointLeaving { id, end, leaving } => match diagram.get(*id) {
                None => Evaluation::Invalid(CommandError::ShapeNotFound(*id)),
                Some(shape @ Shape::Connector { from, to, .. }) => {
                    if matches!(endpoint(from, to, *end).at, EndpointAt::Reference(_)) {
                        Evaluation::Invalid(CommandError::EndpointIsReference {
                            id: *id,
                            end: *end,
                        })
                    } else {
                        applied_or_noop(
                            diagram,
                            *id,
                            shape,
                            shape.with_endpoint_leaving(*end, *leaving),
                        )
                    }
                }
                Some(_) => Evaluation::Invalid(CommandError::IncompatibleShapeKind {
                    id: *id,
                    expected: "connector",
                }),
            },
            Self::SetEndpointPoint {
                id,
                end,
                at,
                leaving,
            } => connector_change(diagram, *id, |shape| {
                shape.with_endpoint_point(*end, *at, *leaving)
            }),
            Self::Hang {
                id,
                end,
                target,
                anchor,
            } => match diagram.get(*id) {
                None => Evaluation::Invalid(CommandError::ShapeNotFound(*id)),
                Some(shape @ Shape::Connector { .. }) => {
                    if diagram
                        .get(*target)
                        .and_then(|target| target.anchor(*anchor))
                        .is_none()
                    {
                        Evaluation::Invalid(CommandError::InvalidTarget(*target))
                    } else {
                        applied_or_noop(
                            diagram,
                            *id,
                            shape,
                            shape.with_endpoint_attached(
                                *end,
                                Reference::new(*target, *anchor, Delta::ZERO, 0),
                                diagram,
                            ),
                        )
                    }
                }
                Some(_) => Evaluation::Invalid(CommandError::IncompatibleShapeKind {
                    id: *id,
                    expected: "connector",
                }),
            },
            Self::Forward { id } => {
                z_order(diagram, *id, diagram.can_forward(*id), |d| d.forward(*id))
            }
            Self::Backward { id } => {
                z_order(diagram, *id, diagram.can_backward(*id), |d| d.backward(*id))
            }
            Self::ToFront { id } => {
                z_order(diagram, *id, diagram.can_forward(*id), |d| d.to_front(*id))
            }
            Self::ToBack { id } => {
                z_order(diagram, *id, diagram.can_backward(*id), |d| d.to_back(*id))
            }
            Self::Remove { id } => match diagram.get(*id) {
                None => Evaluation::Invalid(CommandError::ShapeNotFound(*id)),
                Some(_) => Evaluation::Applied {
                    diagram: diagram.remove(*id),
                    affected: Affected::One(*id),
                },
            },
            Self::Import { diagram: source } => match import(diagram, source) {
                Some((made, affected)) => Evaluation::Applied {
                    diagram: made,
                    affected,
                },
                None => Evaluation::Noop,
            },
            Self::Clear => {
                if diagram.shape_count() > 0 {
                    Evaluation::Applied {
                        diagram: diagram.clear(),
                        affected: Affected::Whole,
                    }
                } else {
                    Evaluation::Noop
                }
            }
            Self::Batch { commands } => evaluate_batch(commands, diagram, depth),
        }
    }
}

/// The endpoint `end` of a connector's two endpoints.
fn endpoint<'a>(from: &'a Endpoint, to: &'a Endpoint, end: End) -> &'a Endpoint {
    match end {
        End::From => from,
        End::To => to,
    }
}

/// The command's result once the figure it names exists: `Applied` when the changed figure differs
/// from the one it found, `Noop` when it comes back equal.
fn applied_or_noop(diagram: &Diagram, id: ShapeId, before: &Shape, after: Shape) -> Evaluation {
    if after == *before {
        Evaluation::Noop
    } else {
        Evaluation::Applied {
            diagram: diagram.replace(id, after),
            affected: Affected::One(id),
        }
    }
}

/// Applies `change` to the connector `id` names, answering `ShapeNotFound` for a missing figure
/// and `IncompatibleShapeKind { expected: "connector" }` for any other kind.
fn connector_change(
    diagram: &Diagram,
    id: ShapeId,
    change: impl FnOnce(&Shape) -> Shape,
) -> Evaluation {
    match diagram.get(id) {
        None => Evaluation::Invalid(CommandError::ShapeNotFound(id)),
        Some(shape @ Shape::Connector { .. }) => applied_or_noop(diagram, id, shape, change(shape)),
        Some(_) => Evaluation::Invalid(CommandError::IncompatibleShapeKind {
            id,
            expected: "connector",
        }),
    }
}

/// A z-order command naming `id`: `ShapeNotFound` when the diagram holds no such shape, `Noop` when
/// the figure is already at the boundary the command moves it away from, and `Applied` otherwise.
fn z_order(
    diagram: &Diagram,
    id: ShapeId,
    would_move: bool,
    change: impl FnOnce(&Diagram) -> Diagram,
) -> Evaluation {
    if diagram.get(id).is_none() {
        Evaluation::Invalid(CommandError::ShapeNotFound(id))
    } else if would_move {
        Evaluation::Applied {
            diagram: change(diagram),
            affected: Affected::One(id),
        }
    } else {
        Evaluation::Noop
    }
}

/// Evaluates `commands` sequentially against `before` at nesting depth `depth`.
///
/// Any invalid subcommand aborts the whole batch with `BatchStepFailed { index, error }` and
/// discards the intermediate diagram, so the caller sees no change. A batch that applied nothing,
/// or applied two or more subcommands whose effect cancels out to the starting diagram, is a
/// no-op; the net-zero check uses `shape_count()` and `shapes()`, since `Diagram` withholds
/// equality on purpose.
fn evaluate_batch(commands: &[Command], before: &Diagram, depth: usize) -> Evaluation {
    if depth > MAX_BATCH_DEPTH {
        return Evaluation::Invalid(CommandError::BatchDepthExceeded);
    }

    let mut current = before.clone();
    let mut applied_count: usize = 0;
    let mut affected: Option<Affected> = None;

    for (index, command) in commands.iter().enumerate() {
        match command.evaluate(&current, depth + 1) {
            Evaluation::Applied {
                diagram,
                affected: step_affected,
            } => {
                applied_count += 1;
                affected = Some(match affected {
                    None => step_affected,
                    Some(accumulated) => merge_affected(accumulated, step_affected),
                });
                current = diagram;
            }
            Evaluation::Noop => {}
            Evaluation::Invalid(error) => {
                return Evaluation::Invalid(CommandError::BatchStepFailed {
                    index,
                    error: Box::new(error),
                });
            }
        }
    }

    let Some(affected) = affected else {
        return Evaluation::Noop;
    };

    if applied_count >= 2
        && before.shape_count() == current.shape_count()
        && before.shapes().eq(current.shapes())
    {
        return Evaluation::Noop;
    }

    Evaluation::Applied {
        diagram: current,
        affected,
    }
}

/// The scope a batch reports for two applied subcommands: `One(id)` only when both touched that
/// same single figure, and `Whole` otherwise.
fn merge_affected(accumulated: Affected, next: Affected) -> Affected {
    match (accumulated, next) {
        (Affected::One(a), Affected::One(b)) if a == b => Affected::One(a),
        _ => Affected::Whole,
    }
}

/// Appends the retained figures of `source` onto `diagram` under fresh identities and renames
/// references among them, or answers `None` when nothing survives.
fn import(diagram: &Diagram, source: &Diagram) -> Option<(Diagram, Affected)> {
    let mut retained: Vec<(ShapeId, &Shape)> = source.shapes().collect();
    loop {
        let present: HashSet<ShapeId> = retained.iter().map(|(id, _)| *id).collect();
        let before = retained.len();
        retained.retain(|(_, shape)| match shape {
            Shape::Connector { from, to, .. } => {
                endpoint_in_set(from.at, &present) && endpoint_in_set(to.at, &present)
            }
            Shape::Box { .. } | Shape::Line { .. } => true,
        });
        if retained.len() == before {
            break;
        }
    }

    if retained.is_empty() {
        return None;
    }

    let mut current = diagram.clone();
    let mut mapping: Vec<(ShapeId, ShapeId)> = Vec::with_capacity(retained.len());
    for &(old, shape) in &retained {
        let (next, new_id) = current.add(shape.clone());
        current = next;
        mapping.push((old, new_id));
    }

    for (&(_, shape), &(_, new_id)) in retained.iter().zip(&mapping) {
        let renamed = shape.with_renamed_references(&mapping);
        current = current.replace(new_id, renamed);
    }

    Some((current, Affected::Whole))
}

fn endpoint_in_set(at: EndpointAt, present: &HashSet<ShapeId>) -> bool {
    match at {
        EndpointAt::Reference(reference) => present.contains(&reference.id),
        EndpointAt::Absolute { .. } => true,
    }
}
