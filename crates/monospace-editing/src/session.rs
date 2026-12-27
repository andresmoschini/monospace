//! The session: a diagram being edited, the steps behind and ahead of it, and how far along them
//! it stands. See the _Vocabulary_ rows for `Session` and for `Position`, and §4 and §6 of
//! [`docs/editing-model.md`](../../../docs/editing-model.md).

use monospace_diagram::{Diagram, Shape, ShapeId};
use rpds::VectorSync;

use crate::utilities::kept_first;
use crate::{Affected, Command, CommandError, Evaluation, Step};

/// What [`Session::try_perform`] answers: the new session and the scope it touched, or why the
/// command changed nothing.
///
/// **`Noop` and `Invalid` are different answers.** A command that is applicable but leaves the
/// diagram as it found it is `Noop`; one that violates a precondition of the diagram it was given
/// is `Invalid(CommandError)`. Neither records a step, mutates the diagram or discards the redo
/// branch.
pub enum PerformOutcome {
    /// The command changed the diagram and recorded one step.
    Applied {
        /// The session standing over the diagram the command left.
        session: Session,
        /// The scope the command touched.
        affected: Affected,
    },
    /// The command is applicable to the diagram but changes nothing.
    Noop,
    /// The command is invalid against the diagram it was given.
    Invalid(CommandError),
}

/// What [`Session::preview`] answers: the diagram the command would leave, or why it would change
/// nothing, without mutating the session or its history.
pub enum PreviewOutcome {
    /// The command would change the diagram.
    Applied {
        /// The diagram the command would leave.
        diagram: Diagram,
        /// The scope the command would touch.
        affected: Affected,
    },
    /// The command is applicable to the diagram but would change nothing.
    Noop,
    /// The command is invalid against the diagram it was given.
    Invalid(CommandError),
}

/// A diagram being edited, the steps behind and ahead of it, and a position among them.
///
/// **Nothing here changes a session, and the type system says so rather than a rule this file
/// keeps.** No method takes `&mut self`: every one of them is asked over `&self` and hands a new
/// [`Session`] back, so a caller that forgets to keep what it was given changes nothing, and a
/// caller that keeps it still cannot have changed this one. **The guarantee §4 of the model makes —
/// the diagram a session owns is changed through the session and nowhere else — is what the absence
/// of a `&mut self` anywhere in this surface means**, and it is a stronger answer than the one a
/// private field was: nothing in this crate can break it, because there is no borrow that would let
/// it. **The price is that a caller has to keep what it is given**: discarding the result of
/// [`perform`](Session::perform) changes nothing at all, which is a warning rather than a failure.
/// The field below is written once on top of that: a command changes the diagram by way of the
/// steps, never by way of the field.
///
/// **The field holds the diagram the session was created over, and the steps hold every state after
/// it.** A step is the diagram a command *left*, so the state before the first command is the one
/// state no step holds, and it is the field — which is why nothing writes the field again, and why
/// the diagram in hand is either that field or a step and never anything else. One diagram per step
/// and one to start with, which is the model's "memory proportional to the diagram times the number
/// of steps", and each of them held once.
///
/// **What a session is made of is shareable, and the sharing is what pays for the copies.** Two
/// sessions standing at different positions in one history hold the same `VectorSync<Step>` and the
/// same `Diagram`s, and a new one costs a new position and at most a new leaf. Nothing in the layer
/// needs two sessions at once today — the demonstration walks one — but this is the property a
/// caller gets for free the first time one does, and it is why the steps are a persistent sequence
/// and not a `Vec`.
///
/// **Giving a step back moves the position and changes nothing else.** [`undo`](Session::undo) and
/// [`redo`](Session::redo) are one expression each for that reason, and neither removes a step or
/// rebuilds a diagram: the state that comes back is the state that was there, held since the command
/// that made it. Nothing is inverted, and every step stays where it is while the history walks over
/// them, which is what makes the walk go both ways.
///
/// **The history is a line, and `position` is where in it the session stands.** It is how many
/// steps are behind rather than an index into a pair of stacks, so it cannot disagree with either
/// of them: there is something behind exactly when `position` is above zero, and something ahead
/// exactly when it is below `steps.len()`. A command carried out from behind the end discards what
/// was ahead, which is the only end a line can discard from without changing what giving a step
/// back means.
///
/// **A command that changes nothing records nothing and discards nothing** (#285): the session
/// comes back as it was, so a branch is only ever cut by a command that moved the drawing.
///
/// **The steps are held in the same persistent sequence the diagram holds its figures in**, so a
/// session standing at one place in a history shares every step with one standing at another
/// rather than copying them — and a step is a whole diagram beside a command, which is what makes
/// the difference between sharing and copying the difference between 949 B and 40 122 B per step.
/// That sequence has no truncation, so what was ahead is dropped by a walk of `drop_last_mut`
/// rather than in one step: each of those is a trie descent where a `Vec` was one, and it is paid
/// only on the branch that carries a command out from behind the end. See `kept_first`, which is
/// where that walk is written and tested.
///
/// # The absence, shown rather than described
///
/// The rule that nothing here changes a session is held by nothing in this file, so it
/// is worth one documentation example that says it out loud: everything up to the last line compiles, and the
/// last line is a method this crate does not have.
///
/// ```compile_fail
/// use monospace_core::{Buffer, Pos, Size, Window};
/// use monospace_diagram::Diagram;
/// use monospace_editing::Session;
///
/// let session = Session::new(Diagram::new());
/// session.diagram().draw(&mut Buffer::new(Window {
///     origin: Pos { x: 0, y: 0 },
///     size: Size { width: 1, height: 1 },
/// }));
///
/// session.diagram_mut();
/// ```
#[derive(Clone)]
pub struct Session {
    /// The diagram this session was created over, and the one it hands out until a command has been
    /// carried out.
    ///
    /// **Written once, in [`new`](Session::new), and never again** — a stronger statement than the
    /// field being private, and it is what lets what the session hands out be read off the position
    /// alone: this field is the whole of the answer at the oldest position, and one step is the
    /// whole of it everywhere else. Private rather than `pub(crate)` because there is no longer
    /// anything another module needs to do to it.
    initial_diagram: Diagram,

    /// The steps behind `position` and the steps ahead of it, in the order they were made. **Step
    /// `j` is the diagram as it was left by command `j + 1`**, so the step behind the position is
    /// the state the session hands out and the step ahead of it is what a command starting from
    /// here would put behind. The state before the first command is not here, and `position == 0`
    /// is what says so.
    ///
    /// Held in the same persistent sequence the diagram holds its figures in, so two sessions over
    /// one history are sharing it rather than copying it — see [`perform`](Session::perform), which
    /// is the one place it is written to.
    steps: VectorSync<Step>,

    /// How many of `steps` are behind the state the session hands out.
    position: usize,
}

impl Session {
    /// A session over `diagram`, holding it and no history behind it.
    ///
    /// The diagram is taken by value, so the caller has handed it over rather than lent it, and a
    /// copy the caller kept is a diagram of its own that this session never sees. **Where it came
    /// from is not asked and not refused**: a diagram is a value and any of them can be opened,
    /// which §8 of the model lists as deliberately unresolved rather than as missing.
    #[must_use]
    pub fn new(initial_diagram: Diagram) -> Session {
        Self {
            initial_diagram,
            steps: VectorSync::new_sync(),
            position: 0,
        }
    }

    /// The diagram this session holds, borrowed.
    ///
    /// **The step behind the position, and the diagram this session was created over when nothing is
    /// behind it** — read rather than rebuilt, and whole. Nothing is copied and nothing can be
    /// changed through it, which is what makes it the answer for a caller that repaints on every
    /// event. A caller that wants to keep one copies it — `Diagram` is `Clone` — and the copy is a
    /// diagram like any other: changeable, free of the session and unconnected to it.
    #[must_use]
    pub fn diagram(&self) -> &Diagram {
        let behind = self.position.checked_sub(1).and_then(|i| self.steps.get(i));
        behind.map_or(&self.initial_diagram, |step| &step.diagram)
    }

    /// Whether there is a step behind the position, and so whether [`undo`](Session::undo) would
    /// change anything.
    ///
    /// **Answerable without carrying it out**, which is what lets a caller grey out a control
    /// rather than guess — the same answer the diagram gives a reference to a figure that is not
    /// there.
    #[must_use]
    pub fn can_undo(&self) -> bool {
        self.position > 0
    }

    /// Whether there is a step ahead of the position, and so whether [`redo`](Session::redo)
    /// would change anything.
    #[must_use]
    pub fn can_redo(&self) -> bool {
        self.position < self.steps.len()
    }

    /// The scope the step behind the position touched, or `None` when there is nothing behind.
    ///
    /// **Answerable without walking, like [`can_undo`](Session::can_undo)**, which is why the walk
    /// keeps its signature (§4 of the application model asks before it gives the step back). A
    /// caller that has to know where to leave the selection asks this first and keeps the answer
    /// across the one call that moves the position.
    ///
    /// **The answer is the step's and not the command's.** Single-target commands record
    /// `Affected::One(id)` — using the command's `id` or, for `Command::Add`, the identity the
    /// diagram assigned — while whole-diagram commands (`Command::Clear`) record
    /// `Affected::Whole` (§5 of the editing model). `None` means no step lies behind the position,
    /// distinct from `Some(Affected::Whole)`.
    #[must_use]
    pub fn affected_by_undo(&self) -> Option<Affected> {
        self.position
            .checked_sub(1)
            .and_then(|index| self.steps.get(index))
            .map(|step| step.affected)
    }

    /// The scope the step ahead of the position touched, or `None` when there is nothing ahead.
    ///
    /// **The other direction of [`affected_by_undo`](Session::affected_by_undo)**, asked the same
    /// way and recorded the same way.
    #[must_use]
    pub fn affected_by_redo(&self) -> Option<Affected> {
        self.steps.get(self.position).map(|step| step.affected)
    }

    /// Gives the step behind the position back: what the session this returns holds is one step
    /// earlier than what this one holds.
    ///
    /// **Nothing here is changed, and the same is true of [`redo`](Session::redo) and
    /// [`perform`](Session::perform).** What comes back is a session standing one place earlier
    /// over the same steps: a new position rather than a new history, every step a node this one
    /// was already holding, and no diagram copied to produce it. **At the oldest position there is
    /// nothing behind, and what comes back is this session unchanged** — no error, no report and no
    /// panic, which is the answer the diagram gives a figure it does not hold and the reason
    /// `can_undo` is asked rather than a result waited for.
    #[must_use]
    pub fn undo(&self) -> Self {
        if !self.can_undo() {
            return self.clone();
        }

        Self {
            initial_diagram: self.initial_diagram.clone(),
            steps: self.steps.clone(),
            position: self.position - 1,
        }
    }

    /// Carries the step ahead of the position out again: the diagram it holds is what the session
    /// this returns holds again.
    ///
    /// **This session is not changed**, for the reason [`undo`](Session::undo) gives. **At the
    /// newest position there is nothing ahead, and what comes back is this session unchanged** — the
    /// same silence in the other direction, and asked about by
    /// [`can_redo`](Session::can_redo) rather than waited for.
    #[must_use]
    pub fn redo(&self) -> Self {
        if !self.can_redo() {
            return self.clone();
        }

        Self {
            initial_diagram: self.initial_diagram.clone(),
            steps: self.steps.clone(),
            position: self.position + 1,
        }
    }

    /// Carries `command` out against the diagram this session holds, and hands back the session
    /// standing over what it left: records the diagram the command leaves as a step, and discards
    /// whatever was ahead of the position.
    ///
    /// **This session is not changed, and discarding what comes back changes nothing.** That is
    /// what keeping a session out of reach of a `&mut` buys, and it is why this is the one method
    /// here whose result has to be kept rather than merely read.
    ///
    /// **The step is the diagram the command left, and that order is what fixes what the field
    /// holds.** The state the first command found is the one state no step holds, and it is the
    /// field — which is why nothing writes the field again, and why the diagram in hand is either
    /// that field or a step and never a third thing. **The other order would work too**, and it
    /// would make the field hold the newest state rather than the first: a field whose contents
    /// change with every command, and a newest state kept outside the history, which is what makes
    /// the answer at the end of the history a case of its own instead of a step like any other.
    ///
    /// **The diagram in hand is the one the step is handed, so no diagram is copied to record it.**
    /// The command's evaluation builds the state and hands it back, and that value is both what the step holds and
    /// what the next call to [`diagram`](Session::diagram) reads — a whole diagram on the write
    /// path, which is what the other order would have cost, since a step written before the command
    /// it belongs to has to be handed a copy of what that command went on to replace.
    ///
    /// **What the command becomes is carried out here and nowhere else.** The mapping from a
    /// meaning to one of the diagram's eight operations is the one in [`Command`], and the session
    /// is what carries it out because only what was asked knows whether what it was asked to do
    /// was one gesture or several: a figure dragged across a screen is one thing to the person
    /// dragging it and many displacements to the diagram. Nothing reads that answer yet — §8 of
    /// the model says what is left to write — and the field it will be read from is the step's
    /// command, which is recorded beside the diagram from this first version.
    ///
    /// **Nothing is inverted, and the steps are what make that unnecessary.** `Diagram::remove`
    /// freezes every reference naming the figure it takes and states that nothing re-hangs them,
    /// so an inverse of that command cannot be derived — it could only be reconstructed from what
    /// the caller happened to capture beforehand. Every state the history passes through is kept
    /// instead, and giving a change back is one of them becoming the diagram again.
    ///
    /// **What was ahead of the position is discarded**, which is what makes the history a line
    /// rather than a tree. Branching earns its keep when a state somebody discarded is worth
    /// returning to, and nothing here says one is: a caller that moves on from a state it gave back
    /// has said the state was not worth keeping. What would reopen it is the first caller that
    /// wants one back, and §6 of the model says so. **It is `kept_first` rather than a
    /// `Vec::truncate`**, because the sequence holding the steps is not one that can be truncated
    /// in place; the walk is where the cost of that choice is written down rather than paid
    /// silently here.
    ///
    /// **A command that changed nothing records no step** (#285). The diagram's operations cannot
    /// fail, so a command naming a figure it does not hold changes nothing, and neither does one
    /// whose change gives the figure back as it was — a box at its smallest shrunk again, a line
    /// at its shortest shrunk again, a connector resized, a figure brought forward or to the front
    /// when it is already at the front, backward or to the back when it is already at the back, or
    /// `Command::Clear` on an already empty diagram. **What comes back is this session**: the same
    /// steps, the same position and the same diagram, so what was ahead of the position stays ahead
    /// and a no-op discards no branch. Each command decides whether it changed anything and hands
    /// back its recorded [`Affected`] scope when it did; nothing here compares two diagrams, which
    /// a diagram has no way of doing.
    ///
    /// **It delegates to [`try_perform`](Self::try_perform) and ignores `Noop` and `Invalid` alike**,
    /// returning this session unchanged in both cases. That keeps existing TUI and CLI callers
    /// working while a caller that needs to tell a no-op from a rejection asks
    /// [`try_perform`](Self::try_perform) directly.
    #[must_use]
    pub fn perform(&self, command: Command) -> Self {
        match self.try_perform(command) {
            PerformOutcome::Applied { session, .. } => session,
            PerformOutcome::Noop | PerformOutcome::Invalid(_) => self.clone(),
        }
    }

    /// Evaluates `command` against the diagram this session holds and hands back a typed
    /// [`PerformOutcome`].
    ///
    /// On `Applied`, the redo branch ahead of `position` is truncated, one step holding the
    /// resulting diagram, the command and the affected scope is pushed, and the new session comes
    /// back in [`PerformOutcome::Applied`]. On `Noop` or `Invalid(error)` no step is recorded, this
    /// session's diagram is unchanged, and the redo branch survives — the caller gets the variant
    /// and, for `Invalid`, the [`CommandError`] naming the failed precondition.
    #[must_use]
    pub fn try_perform(&self, command: Command) -> PerformOutcome {
        match command.evaluate(self.diagram(), 1) {
            Evaluation::Applied { diagram, affected } => {
                let mut steps = kept_first(&self.steps, self.position);
                steps.push_back_mut(Step::new(command, affected, diagram));

                PerformOutcome::Applied {
                    session: Self {
                        initial_diagram: self.initial_diagram.clone(),
                        steps,
                        position: self.position + 1,
                    },
                    affected,
                }
            }
            Evaluation::Noop => PerformOutcome::Noop,
            Evaluation::Invalid(error) => PerformOutcome::Invalid(error),
        }
    }

    /// Evaluates `command` against the diagram this session holds without mutating the session,
    /// recording history or discarding the redo branch, and hands back a [`PreviewOutcome`].
    ///
    /// **A preview is the same evaluation a perform runs**, against the diagram the session stands
    /// on now. `PreviewOutcome::Applied` carries the diagram the command would leave and the scope
    /// it would touch; `Noop` and `Invalid(CommandError)` carry no diagram, exactly as
    /// [`try_perform`](Self::try_perform) reports them.
    #[must_use]
    pub fn preview(&self, command: &Command) -> PreviewOutcome {
        match command.evaluate(self.diagram(), 1) {
            Evaluation::Applied { diagram, affected } => {
                PreviewOutcome::Applied { diagram, affected }
            }
            Evaluation::Noop => PreviewOutcome::Noop,
            Evaluation::Invalid(error) => PreviewOutcome::Invalid(error),
        }
    }

    /// Adds `shape` to the diagram this session holds, assigns it a [`ShapeId`], records the
    /// resulting diagram as a step, and hands back the new session beside the assigned identity.
    ///
    /// **This session is not changed**, for the reason every method here gives: a new session is
    /// returned holding the step ahead and the original is left intact.
    ///
    /// **The step records `Command::Add { shape }` and the diagram `add` produced**, so
    /// [`undo`](Session::undo) gives the diagram back without the added figure and
    /// [`redo`](Session::redo) restores it.
    ///
    /// **What was ahead of the position is discarded**, exactly as in
    /// [`perform`](Session::perform): a branch is cut when a new figure is added from behind the
    /// end of the history.
    #[must_use]
    pub fn add(&self, shape: Shape) -> (Self, ShapeId) {
        let (made, id) = self.diagram().add(shape.clone());
        let mut steps = kept_first(&self.steps, self.position);
        steps.push_back_mut(Step::new(Command::Add { shape }, Affected::One(id), made));

        (
            Self {
                initial_diagram: self.initial_diagram.clone(),
                steps,
                position: self.position + 1,
            },
            id,
        )
    }
}
