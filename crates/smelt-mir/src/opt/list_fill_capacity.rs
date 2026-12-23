//! List fill capacity: a list a counted loop pushes to once per turn is created
//! with room for all of its turns.
//!
//! ```text
//! P:     L = [a];  i = 1;  goto H
//! H:     n = len b;  c = i <= n;  switch c ? Body : Exit
//! Body:  ..;  list_push L, v;  ..;  i = i + 1;  goto H
//! ```
//!
//! A hand-written port says `Vec::with_capacity(b.len() + 1)` here. This pass
//! computes that number before `L` is made and turns the literal into
//! [`Rvalue::ListWithCapacity`] followed by a push of each literal item.
//!
//! # What has to be true
//!
//! The capacity is a hint. A wrong one costs a regrowth or some memory, never
//! an element, so nothing here is a proof: a closure may change `i` or `n`, the
//! body may resize `b` or pop from `L`, and the program still prints the same.
//! The runtime helper that makes the list bounds what a wrong or huge number
//! can reserve (`smelt_list_with_room`). Two things do need care:
//!
//! * **The program must not see the count being computed.** It is made only of
//!   constants, locals, and the length reads and global reads the header itself
//!   makes ([`Graph::end`]). None of them runs source code or throws, and each
//!   is evaluated where the header is about to evaluate it anyway.
//! * **`L` may move down past the statements that follow it in `P`**, when one
//!   of them assigns what the count reads (Python's `range`, evaluated after
//!   `out = []`). That is done only when none of them mentions `L` or an item
//!   of the literal, so where the empty list is made cannot be observed.
//!
//! # When it is worth it
//!
//! Only a push that every turn makes counts, and only in a loop that ends at
//! its header: after a conditional push, a `break` or a `return` the number of
//! turns is an upper bound that can be far from the final length, and a program
//! that keeps many such lists (the rows of a sparse graph) would keep the
//! unused room of each. A throw may still leave early; it drops the list.

use std::collections::{HashMap, HashSet};

use smelt_hir::{BinOp, IntWidth, PrimitiveCastOp, Span, Type, TypeId, TypeInterner, UnaryOp};

use crate::{
    BasicBlock, BlockId, Body, Constant, LocalDecl, LocalId, LocalInit, LocalKind, Mir, Operand,
    Place, Rvalue, Statement, Terminator,
};

/// The list fill capacity pass; see the module docs.
///
/// Like [`super::IntegerRange`] it is not a [`super::Pass`]: it reads the final
/// counters and bounds, and the analyses that know a list literal's length
/// ([`super::CertifiedBounds`]) must run before it takes the literal apart.
#[derive(Debug, Default)]
pub struct ListFillCapacity;

impl ListFillCapacity {
    /// Applies the pass to every function and closure body of `mir`, returning
    /// true if it was modified.
    pub fn run(&self, mir: &mut Mir) -> bool {
        let mut changed = false;
        for function in &mut mir.functions {
            changed |= reserve_in_body(&mut function.locals, &mut function.blocks, &mut mir.types);
        }
        for closure in &mut mir.closures {
            changed |= reserve_in_body(&mut closure.locals, &mut closure.blocks, &mut mir.types);
        }
        if changed {
            super::after_pass(mir);
        }
        changed
    }
}

/// Reserves for every fill of one body. Each rewrite removes a list literal, so
/// this ends.
fn reserve_in_body(
    locals: &mut Vec<LocalDecl>,
    blocks: &mut [BasicBlock],
    types: &mut TypeInterner,
) -> bool {
    let mut changed = false;
    while let Some(fill) = find_fill(Body { locals, blocks }, types) {
        if !rewrite(locals, blocks, types, &fill) {
            break;
        }
        changed = true;
    }
    changed
}

/// One end of a counter's walk: where it starts or where it stops.
#[derive(Debug, Clone)]
enum End {
    /// A number known here.
    Constant(f64),
    /// A numeric local, assigned before the loop.
    Local(LocalId),
    /// A read the header makes into the local `like`, repeated before the loop.
    Read {
        /// The read.
        value: Rvalue,
        /// The header's local, whose type the repeated read has.
        like: LocalId,
    },
}

/// A list a loop fills, and how many elements it will have.
///
/// That is `(high - low + offset) / step`, rounded down.
struct Fill {
    /// The block that makes the list and enters the loop.
    block: usize,
    /// The statement that makes it.
    statement: usize,
    /// Whether the list has to be made at the end of that block instead.
    sinks: bool,
    /// The larger end of the counter's walk.
    high: End,
    /// The smaller one.
    low: End,
    /// The literal's items, an included end, and the rounding up.
    offset: f64,
    /// How far the counter moves each turn.
    step: f64,
}

/// A loop left only at its header, by a comparison of a stepped counter.
struct CountedLoop {
    /// The block that enters it.
    entry: usize,
    /// The block with the comparison.
    header: usize,
    /// The first block of the body.
    first: usize,
    /// The blocks of the body.
    region: HashSet<usize>,
    /// The counter's walk, as in [`Fill`]; `offset` counts no literal items.
    high: End,
    /// The smaller end.
    low: End,
    /// An included end and the rounding up.
    offset: f64,
    /// How far the counter moves each turn.
    step: f64,
}

/// The first list literal of `body` that a counted loop fills.
fn find_fill(body: Body<'_>, types: &TypeInterner) -> Option<Fill> {
    let graph = Graph::new(body, types);
    (0..body.blocks.len())
        .filter_map(|header| graph.counted_loop(header))
        .find_map(|found| graph.fill_of(&found))
}

/// One body's control-flow graph, by block index.
struct Graph<'a> {
    /// The body.
    body: Body<'a>,
    /// Block id to block index.
    index_of: HashMap<BlockId, usize>,
    /// The type table.
    types: &'a TypeInterner,
}

impl<'a> Graph<'a> {
    /// The graph of `body`.
    fn new(body: Body<'a>, types: &'a TypeInterner) -> Self {
        let index_of = body
            .blocks
            .iter()
            .enumerate()
            .map(|(index, block)| (block.id, index))
            .collect();
        Self {
            body,
            index_of,
            types,
        }
    }

    /// The successors of block `index`; `None` if one names no block.
    fn successors(&self, index: usize) -> Option<Vec<usize>> {
        let block = self.body.blocks.get(index)?;
        let ids = block.terminator.as_ref()?.successors();
        ids.iter()
            .map(|id| self.index_of.get(id).copied())
            .collect()
    }

    /// Blocks reachable from `start` (inclusive) without entering `stop`.
    fn reachable(&self, start: usize, stop: &[usize]) -> Option<HashSet<usize>> {
        let mut seen = HashSet::new();
        let mut work = vec![start];
        while let Some(index) = work.pop() {
            if !stop.contains(&index) && seen.insert(index) {
                work.extend(self.successors(index)?);
            }
        }
        Some(seen)
    }

    /// The counted loop whose header is block `header`.
    fn counted_loop(&self, header: usize) -> Option<CountedLoop> {
        let block = self.body.blocks.get(header)?;
        let Some(Terminator::Switch {
            cond, then_block, ..
        }) = &block.terminator
        else {
            return None;
        };
        let first = *self.index_of.get(then_block)?;
        let region = self.reachable(first, &[header])?;
        let mut turns_back = false;
        for &index in &region {
            if let Some(Terminator::Return(_)) = self.body.blocks.get(index)?.terminator {
                return None;
            }
            for successor in self.successors(index)? {
                turns_back |= successor == header;
            }
        }
        let mut entries = Vec::new();
        for index in 0..self.body.blocks.len() {
            if !region.contains(&index) && self.successors(index)?.contains(&header) {
                entries.push(index);
            }
        }
        // A way out of the body other than the header leads on to the rest of
        // the function: to a `return`, or round an outer loop to the entry.
        let &[entry] = entries.as_slice() else {
            return None;
        };
        let enters = self.body.blocks.get(entry)?.terminator.as_ref();
        if !turns_back || !matches!(enters, Some(Terminator::Goto(_))) {
            return None;
        }

        let (op, lhs, rhs) = comparison(block, cond.local()?)?;
        let (counter, op, bound) = self
            .counter_side(block, &region, lhs)
            .map(|counter| (counter, op, rhs))
            .or_else(|| Some((self.counter_side(block, &region, rhs)?, flipped(op)?, lhs)))?;
        let step = self.step(&region, counter)?;
        let start = self.start(entry, &region, counter)?;
        let bound = self.end(block, bound)?;
        let (high, low, inclusive) = match op {
            BinOp::Lt if step > 0.0 => (bound, start, false),
            BinOp::Lte if step > 0.0 => (bound, start, true),
            BinOp::Gt if step < 0.0 => (start, bound, false),
            BinOp::Gte if step < 0.0 => (start, bound, true),
            _ => return None,
        };
        let step = step.abs();
        Some(CountedLoop {
            entry,
            header,
            first,
            region,
            high,
            low,
            offset: f64::from(u8::from(inclusive)) + (step - 1.0).max(0.0),
            step,
        })
    }

    /// The counter `operand` names in the comparison: a local the body assigns
    /// and the header does not, read as it is or converted to a `number`.
    fn counter_side(
        &self,
        header: &BasicBlock,
        region: &HashSet<usize>,
        operand: &Operand,
    ) -> Option<LocalId> {
        let named = operand.local()?;
        let counter = match assigned_in(header, named) {
            None => named,
            Some(Rvalue::PrimitiveCast {
                op: PrimitiveCastOp::ToFloat,
                operand: converted,
            }) => converted.local()?,
            Some(_) => return None,
        };
        self.step(region, counter).map(|_| counter)
    }

    /// What the body adds to `counter`, when it does so in one place.
    fn step(&self, region: &HashSet<usize>, counter: LocalId) -> Option<f64> {
        let mut assigned = region
            .iter()
            .filter_map(|&index| self.body.blocks.get(index))
            .flat_map(|block| &block.statements)
            .filter(|statement| statement.defs() == Some(counter));
        let Some(Rvalue::Binary { op, lhs, rhs }) = assigned.next().and_then(whole_local_value)
        else {
            return None;
        };
        if assigned.next().is_some() || lhs.local() != Some(counter) {
            return None;
        }
        let by = constant_number(rhs)?;
        let step = match op {
            BinOp::Add => by,
            BinOp::Sub => -by,
            _ => return None,
        };
        (step.is_finite() && step != 0.0).then_some(step)
    }

    /// Where `counter` starts: the constant it is given before the loop, or
    /// else whatever it holds there.
    fn start(&self, entry: usize, region: &HashSet<usize>, counter: LocalId) -> Option<End> {
        self.is_number(counter).then_some(())?;
        let last_in = |block: &'a BasicBlock| {
            let mut backwards = block.statements.iter().rev();
            backwards.find(|statement| statement.defs() == Some(counter))
        };
        let given = last_in(self.body.blocks.get(entry)?).or_else(|| {
            let outside = self.body.blocks.iter().enumerate();
            let mut given = outside
                .filter(|(index, _)| !region.contains(index))
                .filter_map(|(_, block)| last_in(block));
            // One assignment outside the loop, so it is the one in force.
            let only = given.next()?;
            given.next().is_none().then_some(only)
        });
        let constant = match given.and_then(whole_local_value) {
            Some(Rvalue::Use(value)) => constant_number(value),
            _ => None,
        };
        Some(constant.map_or(End::Local(counter), End::Constant))
    }

    /// The bound `operand` of the comparison in `header`, as something that can
    /// be evaluated before the loop unseen.
    fn end(&self, header: &BasicBlock, operand: &Operand) -> Option<End> {
        if let Some(number) = constant_number(operand) {
            return Some(End::Constant(number));
        }
        let named = operand.local()?;
        self.is_number(named).then_some(())?;
        let Some(value) = assigned_in(header, named) else {
            return Some(End::Local(named));
        };
        // `-1` is a negation of `1`.
        if let Rvalue::Unary {
            op: UnaryOp::Neg,
            operand: negated,
        } = value
        {
            return constant_number(negated).map(|number| End::Constant(-number));
        }
        let unseen = match value {
            // The length of a list or a string is stored; no getter runs.
            Rvalue::Len { operand: measured } => {
                let measured = measured.local()?;
                assigned_in(header, measured).is_none()
                    && matches!(
                        self.body
                            .local_decl(measured)
                            .map(|decl| self.types.get(decl.ty)),
                        Some(Some(Type::List(_) | Type::String))
                    )
            }
            Rvalue::GlobalGet { .. } => true,
            _ => false,
        };
        unseen.then(|| {
            let mut value = value.clone();
            // The header reads it again, so this read must not take it.
            value.reads_mut(|read| {
                if let Operand::Move(place) = read {
                    *read = Operand::Copy(place.clone());
                }
            });
            End::Read { value, like: named }
        })
    }

    /// Whether `local` holds a machine number. Python's unbounded `int` does
    /// not: converting one can overflow, which the program would see.
    fn is_number(&self, local: LocalId) -> bool {
        self.body.local_decl(local).is_some_and(|decl| {
            matches!(
                self.types.get(decl.ty),
                Some(Type::Int | Type::Float | Type::FixedInt(_))
            )
        })
    }

    /// The last list literal in the entry of `found` that its body fills.
    fn fill_of(&self, found: &CountedLoop) -> Option<Fill> {
        let entry = self.body.blocks.get(found.entry)?;
        let literals = entry.statements.iter().enumerate();
        literals.rev().find_map(|(at, statement)| {
            let list = statement.defs()?;
            let Some(Rvalue::List(items)) = whole_local_value(statement) else {
                return None;
            };
            let after = entry.statements.get(at.checked_add(1)?..)?;
            if after.iter().any(|later| later.defs() == Some(list))
                || !self.items_keep_their_type(list, items)
                || !self.pushed_every_turn(found, list)?
            {
                return None;
            }
            let read = |end: &End| match end {
                End::Constant(_) => None,
                End::Local(local) => Some(*local),
                End::Read { value, .. } => match value {
                    Rvalue::Len { operand } => operand.local(),
                    _ => None,
                },
            };
            let counted_from = [read(&found.high), read(&found.low)];
            if counted_from.contains(&Some(list)) {
                return None;
            }
            // In place, unless what the count reads is assigned further down.
            let ready = after.iter().all(|later| {
                later
                    .defs()
                    .is_none_or(|local| !counted_from.contains(&Some(local)))
            });
            let holds = |later: &Statement| {
                later.reads_local(list)
                    || items
                        .iter()
                        .filter_map(Operand::local)
                        .any(|item| later.reads_local(item) || later.defs() == Some(item))
            };
            if !ready && after.iter().any(holds) {
                return None;
            }
            let literal = f64::from(u32::try_from(items.len()).ok()?);
            Some(Fill {
                block: found.entry,
                statement: at,
                sinks: !ready,
                high: found.high.clone(),
                low: found.low.clone(),
                offset: found.offset + literal * found.step,
                step: found.step,
            })
        })
    }

    /// Whether pushing each of `items` stores what the literal would have:
    /// each already has the element type of `list`.
    fn items_keep_their_type(&self, list: LocalId, items: &[Operand]) -> bool {
        let Some(Some(Type::List(element))) = self
            .body
            .local_decl(list)
            .map(|decl| self.types.get(decl.ty))
        else {
            return false;
        };
        items.iter().all(|item| match item {
            Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) => self
                .body
                .local_decl(*local)
                .is_some_and(|decl| decl.ty == *element),
            Operand::Const(constant) => matches!(
                (constant, self.types.get(*element)),
                (Constant::Float(_), Some(Type::Float))
                    | (Constant::Int(_), Some(Type::Int))
                    | (Constant::String(_), Some(Type::String))
                    | (Constant::Bool(_), Some(Type::Bool))
            ),
            Operand::Copy(_) | Operand::Move(_) => false,
        })
    }

    /// Whether no turn of `found` gets back to the header without a push to
    /// `list`, and the loop never starts another list in its place.
    fn pushed_every_turn(&self, found: &CountedLoop, list: LocalId) -> Option<bool> {
        let mut pushing = vec![found.header];
        for &index in found.region.iter().chain([&found.header]) {
            let block = self.body.blocks.get(index)?;
            for statement in &block.statements {
                if statement.defs() == Some(list) {
                    return Some(false);
                }
                if let Some(Rvalue::ListPush { list: pushed, .. }) = whole_local_value(statement)
                    && pushed.local() == Some(list)
                {
                    pushing.push(index);
                }
            }
            if block.terminator.as_ref().and_then(Terminator::defs) == Some(list) {
                return Some(false);
            }
        }
        for index in self.reachable(found.first, &pushing)? {
            if self.successors(index)?.contains(&found.header) {
                return Some(false);
            }
        }
        Some(true)
    }
}

/// The comparison `header` branches on: `cond = lhs op rhs`.
fn comparison(header: &BasicBlock, cond: LocalId) -> Option<(BinOp, &Operand, &Operand)> {
    match assigned_in(header, cond)? {
        Rvalue::Binary { op, lhs, rhs } => Some((*op, lhs, rhs)),
        _ => None,
    }
}

/// `op` with its operands exchanged, for an ordering.
const fn flipped(op: BinOp) -> Option<BinOp> {
    match op {
        BinOp::Lt => Some(BinOp::Gt),
        BinOp::Lte => Some(BinOp::Gte),
        BinOp::Gt => Some(BinOp::Lt),
        BinOp::Gte => Some(BinOp::Lte),
        _ => None,
    }
}

/// The value `block` last stores into `local`.
fn assigned_in(block: &BasicBlock, local: LocalId) -> Option<&Rvalue> {
    block
        .statements
        .iter()
        .rev()
        .find(|statement| statement.defs() == Some(local))
        .and_then(whole_local_value)
}

/// The value a statement stores into a whole local (`x = v`, either form).
const fn whole_local_value(statement: &Statement) -> Option<&Rvalue> {
    match statement {
        Statement::Assign { value, .. }
        | Statement::AssignPlace {
            place: Place::Local(_),
            value,
        } => Some(value),
        Statement::AssignPlace { .. }
        | Statement::DictEntryUpdate { .. }
        | Statement::StorageLive(_) => None,
    }
}

/// The number a constant operand is.
#[expect(
    clippy::cast_precision_loss,
    reason = "a count of turns: beyond 2^53 the runtime clamps it anyway"
)]
const fn constant_number(operand: &Operand) -> Option<f64> {
    match operand {
        Operand::Const(Constant::Int(value)) => Some(*value as f64),
        Operand::Const(Constant::Float(value)) => Some(*value),
        Operand::Const(_) | Operand::Copy(_) | Operand::Move(_) => None,
    }
}

/// Makes the list of `fill` with room for its elements; false when the
/// statement is not the literal `fill` was found at.
fn rewrite(
    locals: &mut Vec<LocalDecl>,
    blocks: &mut [BasicBlock],
    types: &mut TypeInterner,
    fill: &Fill,
) -> bool {
    let Some(block) = blocks.get_mut(fill.block) else {
        return false;
    };
    let Some(mut literal) = block.statements.get(fill.statement).cloned() else {
        return false;
    };
    let (Some(list), Some(value)) = (literal.defs(), literal.value_mut()) else {
        return false;
    };
    let Rvalue::List(items) = value else {
        return false;
    };
    let Some(span) = locals.get(list.index()).map(|decl| decl.span) else {
        return false;
    };
    let items = std::mem::take(items);
    let mut temps = Temps {
        locals,
        types,
        span,
        made: Vec::new(),
    };
    *value = Rvalue::ListWithCapacity {
        capacity: temps.count(fill),
    };
    temps.made.push(literal);
    if !items.is_empty() {
        let none_ty = temps.types.intern(Type::UNDEFINED);
        for item in items {
            let list = Operand::Copy(Place::Local(list));
            temps.store(none_ty, Rvalue::ListPush { list, item });
        }
    }
    let made = temps.made;
    block.statements.remove(fill.statement);
    let at = if fill.sinks {
        block.statements.len()
    } else {
        fill.statement
    };
    block.statements.splice(at..at, made);
    true
}

/// The statements a rewrite adds, and the temporaries they assign.
struct Temps<'a> {
    /// The body's locals.
    locals: &'a mut Vec<LocalDecl>,
    /// The type table.
    types: &'a mut TypeInterner,
    /// The span of the list being made.
    span: Span,
    /// The statements, in order.
    made: Vec<Statement>,
}

impl Temps<'_> {
    /// Assigns `value` to a new temporary of type `ty`.
    fn store(&mut self, ty: TypeId, value: Rvalue) -> Operand {
        let dest = LocalId(u32::try_from(self.locals.len()).unwrap_or(u32::MAX));
        self.locals.push(LocalDecl {
            ty,
            kind: LocalKind::Temp,
            span: self.span,
            init: LocalInit::Definite,
        });
        self.made.push(Statement::Assign { dest, value });
        Operand::Copy(Place::Local(dest))
    }

    /// The type of `local`.
    fn type_of(&self, local: LocalId) -> Option<TypeId> {
        self.locals.get(local.index()).map(|decl| decl.ty)
    }

    /// `(high - low + offset) / step` of `fill`: a constant when both ends are,
    /// an integer sum when the end is an integer and no division is needed, and
    /// a `number` otherwise.
    #[expect(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        reason = "saturates, and NaN is 0: a count of turns out of range is a hint the runtime clamps"
    )]
    fn count(&mut self, fill: &Fill) -> Operand {
        let low = match fill.low {
            End::Constant(low) => low,
            End::Local(_) | End::Read { .. } => 0.0,
        };
        let plus = fill.offset - low;
        if let (End::Constant(high), End::Constant(_)) = (&fill.high, &fill.low) {
            self.types.intern(Type::Int);
            let turns = ((high + plus) / fill.step) as i64;
            return Operand::Const(Constant::Int(turns.max(0)));
        }
        if matches!(fill.low, End::Constant(_))
            && fill.step.to_bits() == 1.0_f64.to_bits()
            && plus.fract() == 0.0
            && let Some(count) = self.integer_sum(&fill.high, plus as i64)
        {
            return count;
        }
        let number = self.types.intern(Type::Float);
        let mut count = self.number(number, &fill.high);
        if !matches!(fill.low, End::Constant(_)) {
            let rhs = self.number(number, &fill.low);
            count = self.binary(number, BinOp::Sub, count, rhs);
        }
        if plus != 0.0 {
            let op = if plus > 0.0 { BinOp::Add } else { BinOp::Sub };
            let by = Operand::Const(Constant::Float(plus.abs()));
            count = self.binary(number, op, count, by);
        }
        if fill.step.to_bits() != 1.0_f64.to_bits() {
            let by = Operand::Const(Constant::Float(fill.step));
            count = self.binary(number, BinOp::Div, count, by);
        }
        count
    }

    /// Stores `lhs op rhs` at type `ty`.
    fn binary(&mut self, ty: TypeId, op: BinOp, lhs: Operand, rhs: Operand) -> Operand {
        self.store(ty, Rvalue::Binary { op, lhs, rhs })
    }

    /// `end + plus` in the integer type `end` has, if that cannot overflow: a
    /// `usize` never goes below zero, and `IntegerRange` bounds an `i64`.
    fn integer_sum(&mut self, end: &End, plus: i64) -> Option<Operand> {
        let named = match end {
            End::Local(local) | End::Read { like: local, .. } => *local,
            End::Constant(_) => return None,
        };
        let ty = self.type_of(named)?;
        let fits = match self.types.get(ty)? {
            Type::FixedInt(IntWidth::Usize) => plus >= 0,
            Type::FixedInt(IntWidth::I64) => true,
            _ => false,
        };
        if !fits {
            return None;
        }
        let value = match end {
            End::Read { value, .. } => self.store(ty, value.clone()),
            End::Constant(_) | End::Local(_) => Operand::Copy(Place::Local(named)),
        };
        if plus == 0 {
            return Some(value);
        }
        let op = if plus > 0 { BinOp::Add } else { BinOp::Sub };
        let by = Operand::Const(Constant::Int(plus.saturating_abs()));
        Some(self.binary(ty, op, value, by))
    }

    /// `end` as a `number` operand.
    fn number(&mut self, number: TypeId, end: &End) -> Operand {
        let (operand, ty) = match end {
            End::Constant(value) => return Operand::Const(Constant::Float(*value)),
            End::Local(local) => (
                Operand::Copy(Place::Local(*local)),
                self.type_of(*local).unwrap_or(number),
            ),
            End::Read { value, like } => {
                let ty = self.type_of(*like).unwrap_or(number);
                (self.store(ty, value.clone()), ty)
            }
        };
        if ty == number {
            return operand;
        }
        let op = PrimitiveCastOp::ToFloat;
        self.store(number, Rvalue::PrimitiveCast { op, operand })
    }
}

#[cfg(test)]
mod tests {
    //! Which lists get room, how much, and which are left alone.

    use super::ListFillCapacity;
    use crate::{format_compact, lower_hir, opt, validate};
    use smelt_frontend_ts::{HirCtx, to_hir};
    use smelt_hir::FileId;

    /// The optimized MIR text of `source` after the pass, checked valid and
    /// unchanged by a second run.
    fn reserved(source: &str) -> String {
        let mut ctx = HirCtx::new();
        to_hir(source, FileId(0), &mut ctx)
            .unwrap_or_else(|error| panic!("HIR lowering failed: {error:?}"));
        let mut mir =
            lower_hir(&ctx.krate).unwrap_or_else(|error| panic!("MIR lowering failed: {error:?}"));
        opt::optimize(&mut mir);
        ListFillCapacity.run(&mut mir);
        let errors = validate(&mir);
        assert!(errors.is_empty(), "invalid MIR: {errors:?}");
        assert!(!ListFillCapacity.run(&mut mir), "a second run changed it");
        format_compact(&mir)
    }

    /// A function that fills `out` in `for (head) { body }`.
    fn filling(head: &str, body: &str) -> String {
        reserved(&format!(
            "export function f(n: number, m: number, xs: number[], s: string): number[] {{ \
             const out: number[] = []; for ({head}) {{ {body} }} return out; }}"
        ))
    }

    /// Asserts each of `parts` is in `text`, in order.
    fn assert_in_order(text: &str, parts: &[&str]) {
        let mut rest = text;
        for part in parts {
            let Some((_, after)) = rest.split_once(part) else {
                panic!("no `{part}` (in this order: {parts:?}) in:\n{text}");
            };
            rest = after;
        }
    }

    #[test]
    fn a_length_bound_is_read_before_the_list() {
        for head in [
            "const x of xs",
            "let i = 0; i < xs.length; i++",
            "let i = 0; xs.length > i; i += 1",
        ] {
            let text = filling(head, "out.push(1);");
            assert_in_order(&text, &["= len copy", "= list_with_capacity copy", "goto"]);
        }
    }

    #[test]
    fn a_constant_count_is_computed_here() {
        for (head, turns) in [
            ("let i = 0; i < 4; i++", 4),
            ("let i = 1; i <= 4; i++", 4),
            ("let i = 0; i < 7; i += 3", 3),
            ("let i = 9; i >= 0; i -= 2", 5),
            ("let i = 5; i > 5; i--", 0),
            ("let i = 5; i > -1; i--", 6),
            ("let i = 0; i < -3; i++", 0),
        ] {
            let text = filling(head, "out.push(1);");
            assert!(
                text.contains(&format!("= list_with_capacity {turns}\n")),
                "`{head}` should reserve {turns}:\n{text}"
            );
        }
    }

    #[test]
    fn a_number_bound_counts_from_the_start_and_by_the_step() {
        let text = filling("let i = 0; i < n; i++", "out.push(i);");
        assert_in_order(&text, &["= list_with_capacity copy %0\n"]);
        let text = filling("let i = m; i < n; i += 2", "out.push(i);");
        assert_in_order(
            &text,
            &[" - ", " + 1.0", " / 2.0", "= list_with_capacity copy"],
        );
    }

    #[test]
    fn literal_items_are_counted_and_pushed_first() {
        let text = reserved(
            "export function row(a: number, b: string): number[] { const cur: number[] = [a]; \
             for (let j = 1; j <= b.length; j++) { cur.push(j); } return cur; }",
        );
        assert_in_order(
            &text,
            &[
                "= len copy",
                " + 1\n",
                "= list_with_capacity copy",
                "= list_push",
                "goto",
            ],
        );
    }

    #[test]
    fn a_count_that_is_only_an_upper_bound_reserves_nothing() {
        for (head, body) in [
            ("const x of xs", "if (x > 2) out.push(x);"),
            ("const x of xs", "if (x > 2) continue; out.push(x);"),
            ("const x of xs", "if (x > 2) break; out.push(x);"),
            ("const x of xs", "out.push(x); if (x > 2) return out;"),
            ("const x of xs", "for (const y of xs) out.push(x + y);"),
        ] {
            let text = filling(head, body);
            assert!(!text.contains("list_with_capacity"), "`{body}`:\n{text}");
        }
    }

    #[test]
    fn a_bound_the_pass_cannot_repeat_unseen_reserves_nothing() {
        let text = reserved(
            "let calls = 0; function bound(): number { calls++; return 3; } \
             export function f(): number[] { const out: number[] = []; \
             for (let i = 0; i < bound(); i++) { out.push(i); } return out; }",
        );
        assert!(!text.contains("list_with_capacity"), "{text}");
        // The list being filled is its own bound.
        let text = filling(
            "let i = 0; i < out.length + 1 && i < n; i++",
            "out.push(i);",
        );
        assert!(!text.contains("list_with_capacity"), "{text}");
    }

    #[test]
    fn a_list_replaced_in_the_loop_reserves_nothing() {
        let text = reserved(
            "export function f(xs: number[]): number[] { let out: number[] = []; \
             for (const x of xs) { out.push(x); if (x > 2) out = []; } return out; }",
        );
        assert!(!text.contains("list_with_capacity"), "{text}");
    }
}
