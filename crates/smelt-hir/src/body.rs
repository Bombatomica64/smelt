//! Body and statement representation for HIR.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::expr::{
    BinOp, DictProjectionOp, Expr, ExprKind, Literal, PrimitiveCastOp, UnaryOp, UnknownKind,
};
use crate::ids::{
    BlockId, BodyId, ExprId, ItemId, LocalId, PatternId, Span, StmtId, Symbol, TypeId, id_index,
};
use crate::ty::{Type, TypeInterner};

/// A function or constant body containing expressions, statements, blocks, and local variables.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Body {
    /// Unique identifier for this body.
    pub id: BodyId,
    /// The item that owns this body (function, constant, etc.).
    pub owner: Option<ItemId>,
    /// All local variable declarations in this body.
    pub locals: Vec<LocalDecl>,
    /// Parameter local IDs.
    pub params: Vec<LocalId>,
    /// All expressions in this body.
    pub exprs: Vec<Expr>,
    /// All statements in this body.
    pub stmts: Vec<Stmt>,
    /// All blocks in this body.
    pub blocks: Vec<Block>,
    /// All patterns in this body.
    pub patterns: Vec<Pattern>,
    /// Whether this is a plain, generator, async or async-generator body, with
    /// the async state machine of the async kinds. Set through
    /// [`Body::set_generator`] and [`Body::finish_async`]; read through
    /// [`Body::is_generator`] and [`Body::async_state_machine`].
    kind: BodyKind,
    /// ID of the root block.
    pub root: BlockId,
    /// Locals whose value-less `Stmt::Let` declares the binding UNASSIGNED
    /// rather than `undefined`: a JavaScript `let`/`const` a closure reads
    /// before its declaration, created when its block is entered (in its
    /// temporal dead zone) and first assigned by the declaration itself.
    #[serde(default)]
    pub unassigned_lets: Vec<LocalId>,
    /// The `TypeAssert`s that no source wrote, a read of a place at the type
    /// the source checker's flow analysis leaves there
    /// ([`Body::push_flow_narrowing`]), and the `UnknownCast`s that a source
    /// did ([`Body::push_written_cast`]).
    #[serde(default)]
    flow_narrowings: BTreeSet<ExprId>,
    /// The element reads (`xs[i]`) whose value the source uses as an object, by
    /// expression index, each with the `TypeError` JavaScript throws when there
    /// is no such element. Any other read of a missing element answers the
    /// element type's missing value. So has each assertion (`m.get(k)!`) that
    /// unwraps an optional nothing proves present.
    #[serde(default)]
    pub required_elements: BTreeMap<u32, String>,
    /// What the declared type of a property answered, by the expression that is the
    /// answer. See [`Body::note_typed_answer`].
    #[serde(default)]
    typed_answers: BTreeMap<ExprId, TypedAnswer>,
    /// The lists of what an object owns that were written out from its type, by the
    /// expression that is the list. See [`Body::note_listing`].
    #[serde(default)]
    listings: BTreeMap<ExprId, RecordListing>,
}

/// An `Object.keys`, `values` or `entries` written out from the declared properties.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordListing {
    /// The record whose type declares the properties.
    pub record: Symbol,
    /// The object that is listed.
    pub object: ExprId,
    /// What of each property is listed.
    pub op: DictProjectionOp,
}

impl RecordListing {
    /// Whether the list has the names alone. Their type is that of a text, whatever object is
    /// asked for them.
    #[must_use]
    pub const fn lists_names(self) -> bool {
        matches!(self.op, DictProjectionOp::Keys | DictProjectionOp::OwnNames)
    }
}

/// A read of a value that an object may hold at another type than it is declared at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeldRead {
    /// Of a property: the object, and the property's name.
    Property(ExprId, Symbol),
    /// Of an entry of this container.
    Entry(ExprId),
}

/// A question about a value that its type can answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ValueQuestion {
    /// `typeof v`.
    Typeof,
    /// Whether `typeof v` is this text.
    TypeofIs(String),
    /// Whether `v` is of this kind: `undefined`, `null`, an array.
    Is(UnknownKind),
    /// Whether `v` is `undefined` or `null`.
    IsNullish,
    /// Whether `v` is an instance of this class.
    IsInstance(Symbol),
    /// What this operator answers of `v` and another value.
    Compares(BinOp, ExprId),
    /// What this arithmetic operator, or this order, makes of `v` and another value.
    Computes(BinOp, ExprId),
    /// `-v`.
    Negates,
    /// `+v`.
    Number,
    /// Whether `v` is true.
    Truth,
    /// `v`, or this default where `v` is `undefined`. A type without `null` says
    /// that `??` is the same.
    OrDefault(ExprId),
}

/// Where a question about a value is written.
struct QuestionAt<'own> {
    /// The body it joins.
    body: &'own mut Body,
    /// The program's types.
    types: &'own mut TypeInterner,
    /// The answer it replaces.
    answer: ExprId,
    /// The source of that answer.
    span: Span,
}

impl QuestionAt<'_> {
    /// The expression that puts `question` to `value`.
    fn asking(&mut self, value: ExprId, question: ValueQuestion) -> ExprKind {
        match question {
            ValueQuestion::Typeof => ExprKind::TypeofValue { value },
            ValueQuestion::TypeofIs(kind) => {
                let lhs = self.text(ExprKind::TypeofValue { value });
                let rhs = self.text(ExprKind::Literal(Literal::String(kind)));
                ExprKind::BinOp {
                    op: BinOp::JsStrictEq,
                    lhs,
                    rhs,
                }
            }
            ValueQuestion::Is(kind) => ExprKind::UnknownIs { value, kind },
            ValueQuestion::IsNullish => {
                let mut is = |kind| self.boolean(ExprKind::UnknownIs { value, kind });
                let (lhs, rhs) = (is(UnknownKind::Undefined), is(UnknownKind::Null));
                ExprKind::BinOp {
                    op: BinOp::Or,
                    lhs,
                    rhs,
                }
            }
            ValueQuestion::IsInstance(class) => ExprKind::InstanceOf {
                value,
                class,
                rebound: false,
            },
            ValueQuestion::Compares(op, rhs) => ExprKind::BinOp {
                op,
                lhs: value,
                rhs,
            },
            ValueQuestion::Computes(op, rhs) => {
                // An order of two texts is one of texts, and `+` joins one to anything.
                let is_read =
                    |own: &Self, side: ExprId| own.body.handed_reads(side).next().is_some();
                let (left, right) = (is_read(self, value), is_read(self, rhs));
                let takes_text = op == BinOp::Add || (op.is_comparison() && left && right);
                // The other operand stays as the types made it ready for the operator.
                let plain = match self.body.expression(self.answer).map(|own| &own.kind) {
                    Some(ExprKind::BinOp { lhs, rhs, .. }) => (*lhs, *rhs),
                    _ => (value, rhs),
                };
                let mut side = |operand: ExprId, may_be_another: bool, ready: ExprId| {
                    if !may_be_another {
                        ready
                    } else if takes_text {
                        self.erased(operand)
                    } else {
                        self.number(operand)
                    }
                };
                let (lhs, rhs) = (side(value, left, plain.0), side(rhs, right, plain.1));
                ExprKind::BinOp { op, lhs, rhs }
            }
            ValueQuestion::Negates => ExprKind::UnaryOp {
                op: UnaryOp::Neg,
                operand: self.number(value),
            },
            ValueQuestion::Number => ExprKind::PrimitiveCast {
                op: PrimitiveCastOp::NumberOfAny,
                operand: self.body.asserted(value),
            },
            ValueQuestion::Truth => ExprKind::PrimitiveCast {
                op: PrimitiveCastOp::ToBool,
                operand: value,
            },
            ValueQuestion::OrDefault(fallback) => ExprKind::OptionalDefault {
                optional: value,
                fallback,
            },
        }
    }

    /// A string expression of this `kind`.
    fn text(&mut self, kind: ExprKind) -> ExprId {
        let ty = self.types.intern(Type::String);
        let span = self.span;
        self.body.push_expr(Expr { kind, ty, span })
    }

    /// `value`, whatever it is: what an assertion says of it is no part of it.
    fn erased(&mut self, asserted: ExprId) -> ExprId {
        let value = self.body.asserted(asserted);
        let ty = self.types.intern(Type::Unknown);
        let span = self.span;
        let kind = ExprKind::UnknownCast { value, target: ty };
        self.body.push_expr(Expr { kind, ty, span })
    }

    /// The number JavaScript converts `value` to.
    fn number(&mut self, value: ExprId) -> ExprId {
        let ty = self.types.intern(Type::Float);
        let span = self.span;
        let kind = self.asking(value, ValueQuestion::Number);
        self.body.push_expr(Expr { kind, ty, span })
    }

    /// A boolean expression of this `kind`.
    fn boolean(&mut self, kind: ExprKind) -> ExprId {
        let ty = self.types.intern(Type::Bool);
        let span = self.span;
        self.body.push_expr(Expr { kind, ty, span })
    }
}

/// An answer the declared type of a property gave about its value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TypedAnswer {
    /// The value asked about.
    value: ExprId,
    /// What was asked.
    question: ValueQuestion,
    /// Whether the answer is the opposite.
    negated: bool,
    /// The read `value` was bound to, for a value read once and used twice.
    bound: Option<ExprId>,
}

impl TypedAnswer {
    /// The answer to `question` about `value`.
    #[must_use]
    pub const fn new(value: ExprId, question: ValueQuestion) -> Self {
        Self {
            value,
            question,
            negated: false,
            bound: None,
        }
    }

    /// The same about a value that is the name of what `read` found.
    #[must_use]
    pub fn bound_to(self, read: ExprId) -> Self {
        Self {
            bound: Some(read),
            ..self
        }
    }

    /// The same, or the opposite when `negated`.
    #[must_use]
    pub fn negated_if(self, negated: bool) -> Self {
        Self { negated, ..self }
    }

    /// Whether the answer is a sum, which is a text where one of the values is.
    const fn is_sum(&self) -> bool {
        matches!(self.question, ValueQuestion::Computes(BinOp::Add, _))
    }

    /// The values the question is about, and the read one of them names.
    pub fn values(&self) -> impl Iterator<Item = ExprId> {
        let other = match self.question {
            ValueQuestion::Compares(_, other) | ValueQuestion::Computes(_, other) => Some(other),
            ValueQuestion::Typeof
            | ValueQuestion::TypeofIs(_)
            | ValueQuestion::Is(_)
            | ValueQuestion::IsNullish
            | ValueQuestion::IsInstance(_)
            | ValueQuestion::OrDefault(_)
            | ValueQuestion::Negates
            | ValueQuestion::Number
            | ValueQuestion::Truth => None,
        };
        std::iter::once(self.value).chain(other).chain(self.bound)
    }
}

impl Body {
    /// Creates a new body with the given owner and root block span.
    #[must_use]
    pub fn new(owner: Option<ItemId>, span: Span) -> Self {
        Self {
            id: BodyId(u32::MAX),
            owner,
            locals: Vec::new(),
            params: Vec::new(),
            exprs: Vec::new(),
            stmts: Vec::new(),
            blocks: vec![Block {
                stmts: Vec::new(),
                tail: None,
                span,
            }],
            patterns: Vec::new(),
            kind: BodyKind::Sync,
            root: BlockId(0),
            unassigned_lets: Vec::new(),
            flow_narrowings: BTreeSet::new(),
            required_elements: BTreeMap::new(),
            typed_answers: BTreeMap::new(),
            listings: BTreeMap::new(),
        }
    }

    /// Adds a local variable and returns its ID.
    pub fn push_local(&mut self, local: LocalDecl) -> LocalId {
        let id = LocalId(id_index(self.locals.len()));
        self.locals.push(local);
        id
    }

    /// Adds an expression and returns its ID.
    pub fn push_expr(&mut self, expr: Expr) -> ExprId {
        let id = ExprId(id_index(self.exprs.len()));
        self.exprs.push(expr);
        id
    }

    /// Adds the read `value` of a place, at the type `ty` that a test or an
    /// assignment before it leaves.
    ///
    /// It is the same checked assertion as a written `value as T`, with a mark:
    /// nobody asked for `ty`. The place can hold another member of its declared
    /// type by now, stored through a second name, and a use that takes any
    /// value of the declared type then reads that one.
    pub fn push_flow_narrowing(&mut self, value: ExprId, ty: TypeId, span: Span) -> ExprId {
        let id = self.push_expr(Expr {
            kind: ExprKind::TypeAssert { value },
            ty,
            span,
        });
        self.flow_narrowings.insert(id);
        id
    }

    /// Adds `value as target`, written in the source of an erased `value`.
    ///
    /// The assertion does nothing at run time, so a use that takes any value
    /// reads `value` itself ([`Self::unnarrowed`]). One that needs a `target`
    /// converts it.
    pub fn push_written_cast(&mut self, value: ExprId, target: TypeId, span: Span) -> ExprId {
        let id = self.push_expr(Expr {
            kind: ExprKind::UnknownCast { value, target },
            ty: target,
            span,
        });
        self.flow_narrowings.insert(id);
        id
    }

    /// Makes the assertion or cast `expr` an assertion about `value`. A cast the source
    /// wrote is then no flow narrowing: no test found the value there.
    pub(crate) fn assert_about(&mut self, expr: ExprId, value: ExprId) {
        if self.written_cast(expr).is_some() {
            self.flow_narrowings.remove(&expr);
        }
        if let Some(own) = self.exprs.get_mut(expr.0 as usize) {
            own.kind = ExprKind::TypeAssert { value };
        }
    }

    /// Makes `expr` a flow narrowing, at its own type, of what it was: a read of
    /// a place whose type is `held`. Answers that read. See
    /// [`Self::push_flow_narrowing`].
    pub fn narrow_from(&mut self, expr: ExprId, held: TypeId) -> ExprId {
        let value = ExprId(id_index(self.exprs.len()));
        let Some(narrowed) = self.exprs.get_mut(expr.0 as usize) else {
            return expr;
        };
        let read = Expr {
            kind: std::mem::replace(&mut narrowed.kind, ExprKind::TypeAssert { value }),
            ty: held,
            span: narrowed.span,
        };
        self.exprs.push(read);
        self.flow_narrowings.insert(expr);
        value
    }

    /// Forgets every expression after the first `count`, and what was noted of
    /// them.
    pub fn truncate_exprs(&mut self, count: usize) {
        self.exprs.truncate(count);
        self.flow_narrowings = std::mem::take(&mut self.flow_narrowings)
            .into_iter()
            .take_while(|id| (id.0 as usize) < count)
            .collect();
        self.typed_answers.retain(|answer, own| {
            own.values()
                .chain([*answer])
                .all(|id| (id.0 as usize) < count)
        });
        self.listings
            .retain(|list, own| [*list, own.object].iter().all(|id| (id.0 as usize) < count));
    }

    /// Notes that `list` is right for an object that owns what its type declares, and no more.
    pub fn note_listing(&mut self, list: ExprId, listing: RecordListing) {
        self.listings.insert(list, listing);
    }

    /// The lists written out from a type ([`Self::note_listing`]).
    pub fn listings(&self) -> impl Iterator<Item = (ExprId, RecordListing)> + '_ {
        self.listings.iter().map(|(at, own)| (*at, *own))
    }

    /// Makes `list`, which [names](RecordListing::lists_names) the properties, ask the object
    /// for them.
    pub(crate) fn ask_names(&mut self, list: ExprId, types: &mut TypeInterner) {
        let (Some(listing), Some(own)) = (self.listings.remove(&list), self.expression(list))
        else {
            return;
        };
        let (span, op) = (own.span, listing.op);
        let mut target = types.intern(Type::Unknown);
        if op == DictProjectionOp::Keys {
            let text = types.intern(Type::String);
            target = types.intern(Type::Dict(text, target));
        }
        let value = listing.object;
        let dict = self.push_expr(Expr {
            kind: ExprKind::UnknownCast { value, target },
            ty: target,
            span,
        });
        if let Some(own) = self.exprs.get_mut(list.0 as usize) {
            own.kind = ExprKind::DictProjection { op, dict };
        }
    }

    /// Notes that `answer` is what the type of a value says to a question about it.
    /// Does nothing where no such value is read from a property or an entry.
    ///
    /// The property, or the entry, can hold a value its type does not have, stored through a wider
    /// view of the object. Lowering, which knows where the program may do that,
    /// then asks the value ([`Self::ask_values`]).
    pub fn note_typed_answer(&mut self, answer: ExprId, asked: TypedAnswer) {
        if asked
            .values()
            .any(|value| self.handed_reads(value).next().is_some())
        {
            self.typed_answers.insert(answer, asked);
        }
    }

    /// The reads of a property or an entry whose value `value` can be: itself, or what a
    /// `??`, a default, a conditional or an assertion hands on, or a text it is added to.
    pub fn handed_reads(&self, value: ExprId) -> impl Iterator<Item = HeldRead> + '_ {
        let mut pending = vec![value];
        std::iter::from_fn(move || {
            while let Some(next) = pending.pop() {
                if let Some(sum) = self.typed_answers.get(&next).filter(|own| own.is_sum()) {
                    pending.extend(sum.values());
                    continue;
                }
                let handed = match self.expression(next).map(|expr| &expr.kind) {
                    Some(
                        ExprKind::Field { receiver, field }
                        | ExprKind::OptionalField { receiver, field },
                    ) => return Some(HeldRead::Property(*receiver, *field)),
                    Some(
                        ExprKind::DictGet {
                            dict: container, ..
                        }
                        | ExprKind::Index {
                            receiver: container,
                            ..
                        }
                        | ExprKind::OptionalIndex {
                            receiver: container,
                            ..
                        }
                        | ExprKind::OptionalMethod {
                            receiver: container,
                            ..
                        },
                    ) => return Some(HeldRead::Entry(*container)),
                    Some(
                        ExprKind::OptionalCoalesce { optional, fallback }
                        | ExprKind::OptionalDefault { optional, fallback },
                    ) => [Some(*optional), Some(*fallback)],
                    Some(ExprKind::Conditional {
                        then_expr,
                        else_expr,
                        ..
                    }) => [Some(*then_expr), Some(*else_expr)],
                    Some(ExprKind::TypeAssert { value: asserted }) => [Some(*asserted), None],
                    _ => continue,
                };
                pending.extend(handed.into_iter().flatten());
            }
            None
        })
    }

    /// What the assertions around `value` are about.
    fn asserted(&self, value: ExprId) -> ExprId {
        let mut own = value;
        while let Some(ExprKind::TypeAssert { value: inner }) =
            self.expression(own).map(|expr| &expr.kind)
        {
            own = *inner;
        }
        own
    }

    /// The expression `id` names.
    #[must_use]
    pub fn expression(&self, id: ExprId) -> Option<&Expr> {
        self.exprs.get(id.0 as usize)
    }

    /// The answers a declared type gave ([`Self::note_typed_answer`]).
    pub fn typed_answers(&self) -> impl Iterator<Item = (ExprId, &TypedAnswer)> {
        self.typed_answers.iter().map(|(at, own)| (*at, own))
    }

    /// Asks the value itself in each of `answers`.
    ///
    /// They stay noted until all are asked: a sum is a side of another (`a + o.v + 1`),
    /// which learns from the note what it may be.
    pub fn ask_values(&mut self, answers: &[ExprId], types: &mut TypeInterner) {
        for answer in answers {
            let Some(noted) = self.typed_answers.get(answer).cloned() else {
                continue;
            };
            let (Some(own), Some(asked)) = (self.expression(*answer), self.expression(noted.value))
            else {
                continue;
            };
            let (span, asked) = (own.span, asked.clone());
            // A boolean property is its own truth, and a predicate answers with
            // any value: the read becomes the question, about a read of its own.
            let value = if noted.value == *answer {
                self.push_expr(asked)
            } else {
                noted.value
            };
            let asks_truth = noted.question == ValueQuestion::Truth;
            // A sum is a text where a value is one: a use that needs the number checks.
            let adds = noted.is_sum();
            let mut at = QuestionAt {
                body: self,
                types,
                answer: *answer,
                span,
            };
            let mut kind = at.asking(value, noted.question);
            if noted.negated {
                let operand = at.boolean(kind);
                kind = ExprKind::UnaryOp {
                    op: UnaryOp::Not,
                    operand,
                };
            }
            let in_place = asks_truth && noted.value == *answer;
            let truth = in_place.then(|| types.intern(Type::Bool));
            if let Some(own) = self.exprs.get_mut(answer.0 as usize) {
                own.kind = kind;
                own.ty = truth.unwrap_or(own.ty);
            }
            if adds {
                self.narrow_from(*answer, types.intern(Type::Unknown));
            }
        }
        self.typed_answers
            .retain(|answer, _| !answers.contains(answer));
    }

    /// The read that `expr` narrows, when flow analysis alone narrowed it
    /// ([`Self::push_flow_narrowing`]).
    #[must_use]
    pub fn flow_narrowed(&self, expr: ExprId) -> Option<ExprId> {
        if !self.flow_narrowings.contains(&expr) {
            return None;
        }
        let ExprKind::TypeAssert { value } = self.exprs.get(expr.0 as usize)?.kind else {
            return None;
        };
        Some(value)
    }

    /// The erased value that `expr` casts, when it is a cast the source wrote
    /// ([`Self::push_written_cast`]), before the check that it is present.
    #[must_use]
    pub fn written_cast(&self, expr: ExprId) -> Option<ExprId> {
        if !self.flow_narrowings.contains(&expr) {
            return None;
        }
        let ExprKind::UnknownCast { value, .. } = self.expression(expr)?.kind else {
            return None;
        };
        if let ExprKind::PresentValue { value: held, .. } = self.expression(value)?.kind {
            Some(held)
        } else {
            Some(value)
        }
    }

    /// `expr` as an operation reads it that takes any value of a place's
    /// declared type: without the narrowing, when flow analysis alone narrowed it,
    /// and without the cast of an erased value.
    #[must_use]
    pub fn unnarrowed(&self, expr: ExprId) -> ExprId {
        self.flow_narrowed(expr)
            .or_else(|| self.written_cast(expr))
            .unwrap_or(expr)
    }

    /// Adds a statement to the root block and returns its ID.
    pub fn push_stmt(&mut self, stmt: Stmt) -> StmtId {
        self.push_stmt_to_block(self.root, stmt)
    }

    /// Adds a statement to a specific block and returns its ID.
    pub fn push_stmt_to_block(&mut self, block: BlockId, stmt: Stmt) -> StmtId {
        let id = StmtId(id_index(self.stmts.len()));
        self.stmts.push(stmt);
        self.blocks[block.0 as usize].stmts.push(id);
        id
    }

    /// Adds a block and returns its ID.
    pub fn push_block(&mut self, span: Span) -> BlockId {
        let id = BlockId(id_index(self.blocks.len()));
        self.blocks.push(Block {
            stmts: Vec::new(),
            tail: None,
            span,
        });
        id
    }

    /// Adds a pattern and returns its ID.
    pub fn push_pattern(&mut self, pattern: Pattern) -> PatternId {
        let id = PatternId(id_index(self.patterns.len()));
        self.patterns.push(pattern);
        id
    }

    /// Whether this body belongs to a source generator function.
    #[must_use]
    pub const fn is_generator(&self) -> bool {
        matches!(self.kind, BodyKind::Generator | BodyKind::AsyncGenerator(_))
    }

    /// The async state machine of an async (or async generator) body; `None`
    /// for a body that is not async.
    #[must_use]
    pub const fn async_state_machine(&self) -> Option<&AsyncStateMachine> {
        match &self.kind {
            BodyKind::Async(machine) | BodyKind::AsyncGenerator(machine) => Some(machine),
            BodyKind::Sync | BodyKind::Generator => None,
        }
    }

    /// The body's kind.
    #[must_use]
    pub const fn kind(&self) -> &BodyKind {
        &self.kind
    }

    /// Marks this body as a source generator's (or not), keeping its async-ness.
    pub fn set_generator(&mut self, is_generator: bool) {
        let kind = std::mem::replace(&mut self.kind, BodyKind::Sync);
        self.kind = match (kind, is_generator) {
            (BodyKind::Sync | BodyKind::Generator, false) => BodyKind::Sync,
            (BodyKind::Sync | BodyKind::Generator, true) => BodyKind::Generator,
            (BodyKind::Async(machine) | BodyKind::AsyncGenerator(machine), false) => {
                BodyKind::Async(machine)
            }
            (BodyKind::Async(machine) | BodyKind::AsyncGenerator(machine), true) => {
                BodyKind::AsyncGenerator(machine)
            }
        };
    }

    /// Makes this body async, deriving its state machine from its `await`
    /// expressions.
    ///
    /// Call once the body is complete: the machine records the awaits present
    /// *now*. [`crate::validate`] rejects a machine that misses an `await`
    /// pushed afterwards, so calling this too early is caught rather than
    /// silently dropping a suspension point. Calling it again re-derives the
    /// machine.
    pub fn finish_async(&mut self) {
        let suspensions = self
            .exprs
            .iter()
            .enumerate()
            .filter_map(|(idx, expr)| {
                if let ExprKind::Await(future) = expr.kind {
                    Some(AsyncSuspensionPoint {
                        await_expr: ExprId(id_index(idx)),
                        future,
                        resume_state: AsyncStateId(id_index(idx + 1)),
                        span: expr.span,
                    })
                } else {
                    None
                }
            })
            .collect::<Vec<_>>();
        let state_count = suspensions.len() + 1;
        let machine = AsyncStateMachine {
            states: (0..state_count)
                .map(|idx| AsyncState {
                    id: AsyncStateId(id_index(idx)),
                })
                .collect(),
            suspensions,
        };
        self.kind = if self.is_generator() {
            BodyKind::AsyncGenerator(machine)
        } else {
            BodyKind::Async(machine)
        };
    }

    /// Removes the exit drain a module body ends with, when it is the only
    /// thing the body awaits: the body then runs to its end without
    /// suspending. Answers whether it was removed.
    pub(crate) fn remove_exit_drain(&mut self) -> bool {
        let BodyKind::Async(machine) = &self.kind else {
            return false;
        };
        let [only] = machine.suspensions.as_slice() else {
            return false;
        };
        let (awaited, drain) = (only.await_expr, only.future);
        let is_drain = usize::try_from(drain.0)
            .ok()
            .and_then(|index| self.exprs.get(index))
            .is_some_and(|expr| {
                matches!(
                    expr.kind,
                    ExprKind::AsyncOp {
                        op: crate::AsyncOp::ExitDrain,
                        ..
                    }
                )
            });
        if !is_drain {
            return false;
        }
        for removed in [awaited, drain] {
            if let Some(expr) = usize::try_from(removed.0)
                .ok()
                .and_then(|index| self.exprs.get_mut(index))
            {
                expr.kind = ExprKind::Literal(Literal::None);
            }
        }
        let statements = &self.stmts;
        if let Some(root) = usize::try_from(self.root.0)
            .ok()
            .and_then(|index| self.blocks.get_mut(index))
        {
            root.stmts.retain(|id| {
                !usize::try_from(id.0)
                    .ok()
                    .and_then(|index| statements.get(index))
                    .is_some_and(|stmt| matches!(stmt, Stmt::Expr(expr) if *expr == awaited))
            });
        }
        self.kind = BodyKind::Sync;
        true
    }
}

/// What kind of function a [`Body`] implements.
///
/// The four combinations of generator-ness and async-ness are all real
/// (`function*`, `async function`, `async function*`), and only the async
/// kinds carry a state machine, so "an async machine on a sync body" cannot be
/// represented.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum BodyKind {
    /// A plain body.
    Sync,
    /// A synchronous generator body.
    Generator,
    /// An async body and its state machine.
    Async(AsyncStateMachine),
    /// An async generator body and its state machine.
    AsyncGenerator(AsyncStateMachine),
}

/// Identifier for a state in an async body state machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AsyncStateId(pub u32);

/// Explicit state-machine metadata for an async body.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AsyncStateMachine {
    /// States in execution order.
    pub states: Vec<AsyncState>,
    /// Suspension points that transition between states.
    pub suspensions: Vec<AsyncSuspensionPoint>,
}

/// One state in an async body.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AsyncState {
    /// State identifier.
    pub id: AsyncStateId,
}

/// One await-derived suspension point in an async body.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AsyncSuspensionPoint {
    /// Await expression that causes suspension.
    pub await_expr: ExprId,
    /// Future expression being awaited.
    pub future: ExprId,
    /// State resumed after this await completes.
    pub resume_state: AsyncStateId,
    /// Source location of the await.
    pub span: Span,
}

/// A local variable declaration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalDecl {
    /// The name of the local variable.
    pub name: Option<Symbol>,
    /// The type of the local variable.
    pub ty: TypeId,
    /// Whether this local is mutable.
    pub mutable: bool,
    /// Source location of the declaration.
    pub span: Span,
}

/// A block of statements with an optional tail expression.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Block {
    /// IDs of statements in this block.
    pub stmts: Vec<StmtId>,
    /// Optional tail expression of the block.
    pub tail: Option<ExprId>,
    /// Source location of the block.
    pub span: Span,
}

/// A statement in the HIR.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Stmt {
    /// Let binding with a pattern, type, and optional value.
    Let {
        /// The pattern being bound.
        pat: PatternId,
        /// The type of the binding.
        ty: TypeId,
        /// Optional initializer expression.
        value: Option<ExprId>,
    },
    /// Variable assignment.
    Assign {
        /// The target expression.
        target: ExprId,
        /// The value expression.
        value: ExprId,
    },
    /// Expression statement.
    Expr(ExprId),
    /// Return statement with optional value.
    Return(Option<ExprId>),
    /// If statement with condition and optional else block.
    If {
        /// The condition expression.
        cond: ExprId,
        /// The then block.
        then_block: BlockId,
        /// Optional else block.
        else_block: Option<BlockId>,
    },
    /// While loop with condition and body.
    While {
        /// The loop condition.
        cond: ExprId,
        /// The loop body.
        body: BlockId,
    },
    /// While loop with an update assignment that runs before each next test.
    WhileUpdate {
        /// The loop condition.
        cond: ExprId,
        /// The loop body.
        body: BlockId,
        /// Assignment target updated after each iteration.
        update_target: ExprId,
        /// Assignment value evaluated after each iteration.
        update_value: ExprId,
    },
    /// While loop whose update *block* runs before each next test.
    ///
    /// This is the desugaring target for a C-style `for (init; test; update)`
    /// loop. Unlike [`Stmt::WhileUpdate`], the update is an entire block of
    /// statements rather than a single assignment, so it models compound and
    /// comma-sequence updates (`i += 2`, `i++, j++`). MIR lowers the update
    /// block into a dedicated latch block that becomes the `continue` target,
    /// so a `continue` inside the body re-runs the update before re-testing the
    /// condition (mirroring for-of lowering). Appending the update to the body
    /// instead would skip it on `continue`, causing an infinite loop.
    WhileUpdateBlock {
        /// The loop condition.
        cond: ExprId,
        /// The loop body.
        body: BlockId,
        /// The update block, run after the body and on every `continue`; a
        /// `break` in it leaves the loop (the test of a `do`/`while`).
        update: BlockId,
    },
    /// For-in loop with pattern, iterator, and body.
    For {
        /// The pattern binding the iterator value.
        pat: PatternId,
        /// The iterable expression.
        iter: ExprId,
        /// The loop body.
        body: BlockId,
        /// Where the loop stops when its body changes the iterable.
        walk: crate::ListWalk,
    },
    /// Match statement with scrutinee, arms, and optional default.
    Match {
        /// The expression being matched.
        scrutinee: ExprId,
        /// The match arms.
        arms: Vec<MatchArm>,
        /// Optional default block.
        default: Option<BlockId>,
    },
    /// Throw statement.
    Throw(ExprId),
    /// Try/catch/finally exception control flow.
    TryCatch {
        /// The protected block.
        body: BlockId,
        /// Optional local bound by the catch clause.
        catch_binding: Option<LocalId>,
        /// Optional catch block.
        catch_body: Option<BlockId>,
        /// Optional finally block.
        finally_body: Option<BlockId>,
    },
    /// The block of a Python `with`, or a TypeScript `for...of` that closes its
    /// iterator: `leave_body` runs each time control goes
    /// out of `body` with no exception (its end, a `return`, a `break`, a
    /// `continue`), and `catch_body` runs in its place when `body` raises.
    ///
    /// Unlike a `finally`, `leave_body` does not run after `catch_body`, and
    /// what it raises is not caught here.
    Managed {
        /// The guarded block.
        body: BlockId,
        /// The local that holds the exception in `catch_body`.
        caught: LocalId,
        /// Runs when `body` raises.
        catch_body: BlockId,
        /// Runs when control leaves `body` in any other way.
        leave_body: BlockId,
    },
    /// Break statement.
    Break,
    /// Continue statement.
    Continue,
    /// Opens the region of a labelled statement (`outer: for (...) { ... }`).
    ///
    /// The labelled statement's own lowering follows in the same block, up to
    /// the matching [`Stmt::LabelEnd`]; the region is a marker pair rather than
    /// a child block so every pass that walks blocks sees the labelled
    /// statement exactly as it would without its label. `loops` says whether
    /// the labelled statement is a loop, which a `continue` of the label may
    /// only target.
    LabelStart {
        /// The label.
        label: Symbol,
        /// Whether the labelled statement is an iteration statement.
        loops: bool,
    },
    /// Closes the region [`Stmt::LabelStart`] opened for `label`: a
    /// `break label` resumes here.
    LabelEnd(Symbol),
    /// `break label`: leaves the labelled statement.
    BreakLabel(Symbol),
    /// `continue label`: starts the next iteration of the labelled loop.
    ContinueLabel(Symbol),
}

/// An arm in a match statement.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MatchArm {
    /// The literal pattern for this arm.
    pub label: Literal,
    /// The body block for this arm.
    pub body: BlockId,
}

/// A pattern in a binding or match.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Pattern {
    /// A binding pattern that binds to a local variable.
    Binding(LocalId),
    /// A tuple pattern.
    Tuple(Vec<PatternId>),
}
