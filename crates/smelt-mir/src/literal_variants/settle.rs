//! Gives each variable that can be an enum of its texts the type of that enum.
//!
//! The last change to a program before it is written: every pass before this one sees
//! strings. An operation keeps its strings too. It reads an enum through a temporary
//! that holds the text, and a text goes into an enum through one:
//!
//! ```text
//! mode = const "fast"            mode = Mode "fast"
//! if mode === const "slow"   =>  if mode === Mode "slow"
//! print(mode)                    %4: String = mode; print(%4)
//! ```
//!
//! So only a few places handle an enum as one: a copy, a comparison, a `switch`, the
//! argument and the result of a direct call. A copy between two types converts, as every
//! copy does.

use std::collections::{BTreeMap, HashMap};

use smelt_hir::literal_texts::TextUnion;
use smelt_hir::type_normalize::peel_optional;
use smelt_hir::{BinOp, PrimitiveCastOp, Span, Type, TypeId, TypeInterner};

use super::{LiteralVariants, has};
use crate::definitions::Slot;
use crate::{
    BasicBlock, BlockId, BodyOwner, Callee, Constant, LocalDecl, LocalId, LocalInit, LocalKind,
    Mir, Operand, Place, ReadMut, Rvalue, Statement, Terminator,
};

/// Retypes the variables of `mir` that can be enums. Answers whether there is one.
pub fn settle_literal_variants(mir: &mut Mir) -> bool {
    let found = LiteralVariants::of(mir);
    if found.enums.is_empty() {
        return false;
    }
    let numbers: BTreeMap<&[String], u32> = found
        .enums
        .values()
        .copied()
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .zip(0..)
        .collect();
    let variants = numbers
        .keys()
        .filter_map(|texts| TextUnion::new(found.name(texts).map(str::to_owned), texts.to_vec()))
        .collect();
    let unions = found
        .enums
        .iter()
        .filter_map(|(slot, texts)| Some((*slot, *numbers.get(texts)?)))
        .collect();
    mir.variants = variants;
    retype(mir, &unions);
    true
}

/// Gives each variable of `unions` the type of its enum, and every body the
/// conversions that takes.
fn retype(mir: &mut Mir, unions: &HashMap<Slot, u32>) {
    let params = mir
        .functions
        .iter()
        .map(|function| function.params.clone())
        .collect::<Vec<_>>();
    let program = Program {
        unions,
        variants: &mir.variants,
        params: &params,
    };
    let mut given = HashMap::new();
    for (function, index) in mir.functions.iter_mut().zip(0..) {
        let answer = Slot::Answer(crate::FuncId(index));
        if let Some(union) = unions.get(&answer) {
            function.return_ty = with_union(&mut mir.types, function.return_ty, *union);
            given.insert(answer, function.return_ty);
        }
    }
    for (global, index) in mir.globals.iter_mut().zip(0..) {
        if let Some(union) = unions.get(&Slot::Global(index)) {
            global.ty = with_union(&mut mir.types, global.ty, *union);
            given.insert(Slot::Global(index), global.ty);
            if let crate::MirGlobalInit::Constant(constant) = &mut global.init {
                program.name_text(constant, *union);
            }
        }
    }
    for closure in &mut mir.closures {
        let owner = BodyOwner::Closure(closure.id);
        for capture in &mut closure.captures {
            let inside = capture.target_local.map(|local| Slot::Local(owner, local));
            if let Some(union) = inside.and_then(|slot| unions.get(&slot)) {
                capture.ty = with_union(&mut mir.types, capture.ty, *union);
            }
        }
    }
    let functions = mir
        .functions
        .iter_mut()
        .map(crate::MirFunction::as_mir_body_mut);
    let closures = mir
        .closures
        .iter_mut()
        .map(crate::MirClosure::as_mir_body_mut);
    for body in functions.chain(closures) {
        let texts = body.locals.iter().map(|local| local.ty).collect();
        for (local, index) in body.locals.iter_mut().zip(0..) {
            if let Some(union) = unions.get(&Slot::Local(body.owner, LocalId(index))) {
                local.ty = with_union(&mut mir.types, local.ty, *union);
            }
        }
        Rewriter {
            program,
            given: &given,
            owner: body.owner,
            types: &mut mir.types,
            locals: body.locals,
            texts,
        }
        .rewrite(body.blocks);
    }
}

/// `ty`, a string or that beside an absent value, with the enum of `union` for the string.
fn with_union(types: &mut TypeInterner, ty: TypeId, union: u32) -> TypeId {
    match types.get(ty) {
        Some(Type::Optional(inner, absence)) => {
            let (inner, absence) = (*inner, *absence);
            let held = with_union(types, inner, union);
            types.intern(Type::Optional(held, absence))
        }
        _ => types.intern(Type::Variants(union)),
    }
}

/// What the rewrite of a body reads of the program.
#[derive(Clone, Copy)]
struct Program<'mir> {
    /// The union of each variable that is an enum.
    unions: &'mir HashMap<Slot, u32>,
    /// The unions, by their number.
    variants: &'mir [TextUnion],
    /// The parameters of each function.
    params: &'mir [Vec<LocalId>],
}

impl Program<'_> {
    /// Whether `text` is one of `union`.
    fn is_of(&self, text: &str, union: u32) -> bool {
        usize::try_from(union)
            .ok()
            .and_then(|index| self.variants.get(index))
            .is_some_and(|own| has(own.texts(), text))
    }

    /// Makes `constant` the arm of `union` it is the text of. Answers whether it now
    /// fits the enum: an absent value does as it is.
    fn name_text(&self, constant: &mut Constant, union: u32) -> bool {
        match constant {
            Constant::String(text) if self.is_of(text, union) => {
                *constant = Constant::Variant(union, std::mem::take(text));
                true
            }
            Constant::None | Constant::Undefined => true,
            _ => false,
        }
    }

    /// The union of the parameter of `callee` at `position`, if it is an enum.
    fn parameter(&self, callee: crate::FuncId, position: usize) -> Option<u32> {
        let param = self.params.get(callee.index())?.get(position)?;
        let slot = Slot::Local(BodyOwner::Function(callee), *param);
        self.unions.get(&slot).copied()
    }
}

/// Rewrites one body.
struct Rewriter<'body> {
    /// The program.
    program: Program<'body>,
    /// The type of each function's result and each module variable that is an enum.
    given: &'body HashMap<Slot, TypeId>,
    /// The body.
    owner: BodyOwner,
    /// The type table.
    types: &'body mut TypeInterner,
    /// Its locals, with their new types.
    locals: &'body mut Vec<LocalDecl>,
    /// The type each of them had, with a string where there is an enum now.
    texts: Vec<TypeId>,
}

/// Whether `op` compares two values for being the same one.
const fn is_equality(op: BinOp) -> bool {
    matches!(
        op,
        BinOp::Eq
            | BinOp::NotEq
            | BinOp::StrictEq
            | BinOp::StrictNotEq
            | BinOp::JsStrictEq
            | BinOp::JsStrictNotEq
    )
}

impl Rewriter<'_> {
    /// Rewrites every block, and adds one after each call whose result has another type
    /// than what it is stored in.
    fn rewrite(&mut self, blocks: &mut Vec<BasicBlock>) {
        let mut stores = Vec::new();
        for block in blocks.iter_mut() {
            let mut rewritten = Vec::with_capacity(block.statements.len());
            for mut statement in std::mem::take(&mut block.statements) {
                self.statement(&mut statement, &mut rewritten);
                rewritten.push(statement);
            }
            if let Some(terminator) = &mut block.terminator {
                self.terminator(terminator, &mut rewritten);
                if let Some(store) = self.result(terminator) {
                    stores.push((block.id, store));
                }
            }
            block.statements = rewritten;
        }
        for (from, store) in stores {
            let id = BlockId(u32::try_from(blocks.len()).unwrap_or(u32::MAX));
            let Some(block) = blocks.get_mut(from.index()) else {
                continue;
            };
            let Some(Terminator::Call { target, .. } | Terminator::Await { target, .. }) =
                &mut block.terminator
            else {
                continue;
            };
            let after = std::mem::replace(target, id);
            let span = block.span;
            blocks.push(BasicBlock {
                id,
                statements: vec![store],
                terminator: Some(Terminator::Goto(after)),
                method_walk: false,
                span,
            });
        }
    }

    /// The union of `local`, if it is an enum.
    fn union_of(&self, local: LocalId) -> Option<u32> {
        self.union_in(self.locals.get(local.index())?.ty)
    }

    /// The union a value of type `ty` is the enum of, if it is one.
    fn union_in(&self, mut ty: TypeId) -> Option<u32> {
        while let Some(Type::Optional(inner, _)) = self.types.get(ty) {
            ty = *inner;
        }
        match self.types.get(ty) {
            Some(Type::Variants(union)) => Some(*union),
            _ => None,
        }
    }

    /// The union of the variable `operand` reads, if that is an enum.
    fn operand_union(&self, operand: &Operand) -> Option<u32> {
        match operand {
            Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) => {
                self.union_of(*local)
            }
            Operand::Copy(_) | Operand::Move(_) | Operand::Const(_) => None,
        }
    }

    /// A temporary for a value of `local`: of type `given`, or as text.
    fn temporary(&mut self, local: LocalId, given: Option<TypeId>) -> LocalId {
        let text = self.texts.get(local.index()).copied();
        let text = text.unwrap_or(TypeId(u32::MAX));
        let span = self.locals.get(local.index()).map(|decl| decl.span);
        let made = LocalId(u32::try_from(self.locals.len()).unwrap_or(u32::MAX));
        self.locals.push(LocalDecl {
            ty: given.unwrap_or(text),
            kind: LocalKind::Temp,
            span: span.unwrap_or_else(|| Span::new(smelt_hir::FileId(0), 0, 0)),
            init: LocalInit::Definite,
        });
        self.texts.push(text);
        made
    }

    /// Whether a value of type `given`, or a text when that is none, has to be
    /// converted to be stored in `dest`. One that is stored in no text is dropped.
    fn converts(&self, dest: LocalId, given: Option<TypeId>) -> bool {
        let text = self.texts.get(dest.index());
        let is_text = text.is_some_and(|ty| {
            let held = peel_optional(self.types, *ty).0;
            self.types.get(held).is_some_and(Type::is_text)
        });
        is_text && given.and_then(|ty| self.union_in(ty)) != self.union_of(dest)
    }

    /// The type of the value there is in `operand` when it is an enum.
    fn present(&mut self, operand: &Operand) -> Option<TypeId> {
        let union = self.operand_union(operand)?;
        Some(self.types.intern(Type::Variants(union)))
    }

    /// `local` as text, if it is an enum.
    fn text_local(&mut self, local: &mut LocalId, before: &mut Vec<Statement>) {
        if self.union_of(*local).is_some() {
            let dest = self.temporary(*local, None);
            let value = Rvalue::Use(Operand::Copy(Place::Local(*local)));
            before.push(Statement::Assign { dest, value });
            *local = dest;
        }
    }

    /// The variables an element read goes through, as text.
    fn place(&mut self, place: &mut Place, before: &mut Vec<Statement>) {
        match place {
            Place::Index { base, index, .. } => {
                self.text_local(base, before);
                self.text(index, before);
            }
            Place::Global {
                projection: crate::GlobalProjection::Index { index, .. },
                ..
            } => self.text(index, before),
            Place::Field { base, .. } => self.text_local(base, before),
            Place::Local(_) | Place::Global { .. } => {}
        }
    }

    /// `operand` as text.
    fn text(&mut self, operand: &mut Operand, before: &mut Vec<Statement>) {
        match operand {
            Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)) => {
                self.text_local(local, before);
            }
            Operand::Copy(place) | Operand::Move(place) => self.place(place, before),
            Operand::Const(_) => {}
        }
    }

    /// `operand` for a slot of the enum `union`, or for one of text. What it reads is
    /// converted where it is stored.
    fn given(&mut self, operand: &mut Operand, union: Option<u32>, before: &mut Vec<Statement>) {
        let Some(union) = union else {
            self.text(operand, before);
            return;
        };
        match operand {
            Operand::Const(constant) => {
                self.program.name_text(constant, union);
            }
            Operand::Copy(place) | Operand::Move(place) => self.place(place, before),
        }
    }

    /// The operands of `value`, which is stored in `into`. Answers the type of what it
    /// gives when that is an enum.
    fn operands(
        &mut self,
        value: &mut Rvalue,
        into: Option<LocalId>,
        before: &mut Vec<Statement>,
    ) -> Option<TypeId> {
        match value {
            Rvalue::Use(operand) | Rvalue::StoreBack(operand) => {
                let union = into.and_then(|local| self.union_of(local));
                self.given(operand, union, before);
                Some(self.locals.get(into?.index())?.ty)
            }
            Rvalue::PresentValue { value: operand, .. } => self.present(operand),
            Rvalue::GlobalGet { global } => self.given.get(&Slot::Global(*global)).copied(),
            Rvalue::GlobalSet { global, value } => {
                let union = self.program.unions.get(&Slot::Global(*global)).copied();
                self.given(value, union, before);
                self.given.get(&Slot::Global(*global)).copied()
            }
            // One of the two values: both as the enum of the variable it goes to.
            Rvalue::OptionalCoalesce { optional, fallback }
            | Rvalue::OptionalDefault { optional, fallback }
                if let Some(local) = into
                    && let Some(union) = self.union_of(local) =>
            {
                self.fitted(optional, union, before);
                self.fitted(fallback, union, before);
                Some(self.locals.get(local.index())?.ty)
            }
            // Whether it is the empty text, or absent.
            Rvalue::PrimitiveCast {
                op: PrimitiveCastOp::ToBool,
                operand,
            } => {
                self.given(operand, self.operand_union(operand), before);
                None
            }
            // A captured variable is the variable itself.
            Rvalue::Closure { .. } => None,
            Rvalue::Binary { op, lhs, rhs } if is_equality(*op) => {
                self.compared(lhs, rhs, before);
                None
            }
            _ => {
                value.reads_mut(|operand| self.text(operand, before));
                None
            }
        }
    }

    /// `operand`, whose texts are all of `union`, as that enum.
    fn fitted(&mut self, operand: &mut Operand, union: u32, before: &mut Vec<Statement>) {
        self.given(operand, Some(union), before);
        if let Some(local) = operand.local()
            && self.union_of(local) != Some(union)
            && let Some(text) = self.texts.get(local.index()).copied()
        {
            let ty = with_union(self.types, text, union);
            let dest = self.temporary(local, Some(ty));
            let value = Rvalue::Use(std::mem::replace(
                operand,
                Operand::Move(Place::Local(dest)),
            ));
            before.push(Statement::Assign { dest, value });
        }
    }

    /// Makes `operand`, if it is a constant, the arm of `union` it is the text of.
    /// Answers whether it now fits the enum.
    fn is_named(&self, operand: &mut Operand, union: u32) -> bool {
        match operand {
            Operand::Const(constant) => self.program.name_text(constant, union),
            Operand::Copy(_) | Operand::Move(_) => false,
        }
    }

    /// Two operands that are compared: as enums when both are of one union, else as
    /// text.
    fn compared(&mut self, lhs: &mut Operand, rhs: &mut Operand, before: &mut Vec<Statement>) {
        let is_one = match (self.operand_union(lhs), self.operand_union(rhs)) {
            (Some(left), Some(right)) => left == right,
            (Some(union), None) => self.is_named(rhs, union),
            (None, Some(union)) => self.is_named(lhs, union),
            (None, None) => false,
        };
        if !is_one {
            self.text(lhs, before);
            self.text(rhs, before);
        }
    }

    /// Rewrites `statement`, with what has to run first pushed to `before`.
    fn statement(&mut self, statement: &mut Statement, before: &mut Vec<Statement>) {
        statement.target_reads_mut(|read| match read {
            ReadMut::Base(base) => self.text_local(base, before),
            ReadMut::Operand(index) => self.text(index, before),
        });
        let (Statement::Assign { dest, value }
        | Statement::AssignPlace {
            place: Place::Local(dest),
            value,
        }) = statement
        else {
            if let Some(value) = statement.value_mut() {
                self.operands(value, None, before);
            }
            return;
        };
        let gives = self.operands(value, Some(*dest), before);
        if self.converts(*dest, gives) {
            let held = self.temporary(*dest, gives);
            let stored = Rvalue::Use(Operand::Move(Place::Local(held)));
            let value = std::mem::replace(value, stored);
            before.push(Statement::Assign { dest: held, value });
        }
    }

    /// Rewrites `terminator`, with what has to run first pushed to `before`.
    fn terminator(&mut self, terminator: &mut Terminator, before: &mut Vec<Statement>) {
        match terminator {
            Terminator::Call { callee, args, .. } => {
                for (position, arg) in args.iter_mut().enumerate() {
                    let union = match callee {
                        Callee::Static(function, _) => self.program.parameter(*function, position),
                        Callee::Indirect(_)
                        | Callee::Op(..)
                        | Callee::Builtin(_)
                        | Callee::BaseInit(_) => None,
                    };
                    self.given(arg, union, before);
                }
                match callee {
                    Callee::Indirect(operand) => self.text(operand, before),
                    Callee::Op(value, _) => {
                        self.operands(value, None, before);
                    }
                    Callee::Static(..) | Callee::Builtin(_) | Callee::BaseInit(_) => {}
                }
            }
            Terminator::Return(value) => {
                let union = match self.owner {
                    BodyOwner::Function(function) => {
                        self.program.unions.get(&Slot::Answer(function)).copied()
                    }
                    BodyOwner::Closure(_) => None,
                };
                self.given(value, union, before);
            }
            Terminator::Match {
                scrutinee, arms, ..
            } => {
                let union = self.operand_union(scrutinee).filter(|union| {
                    arms.iter().all(|arm| {
                        matches!(&arm.label, Constant::String(text) if self.program.is_of(text, *union))
                    })
                });
                self.given(scrutinee, union, before);
                for arm in arms {
                    if let Some(union) = union {
                        self.program.name_text(&mut arm.label, union);
                    }
                }
            }
            Terminator::Await {
                future: operand, ..
            }
            | Terminator::Switch { cond: operand, .. }
            | Terminator::Throw(operand) => self.text(operand, before),
            Terminator::Goto(_) => {}
        }
    }

    /// Has a call whose result is of another type than the variable it is stored in
    /// give it to a temporary. Answers the store that is left to do.
    fn result(&mut self, terminator: &mut Terminator) -> Option<Statement> {
        let (dest, gives) = match terminator {
            Terminator::Call { dest, callee, .. } => {
                let gives = match callee {
                    Callee::Static(function, _) => {
                        self.given.get(&Slot::Answer(*function)).copied()
                    }
                    Callee::Op(value, _) => match &**value {
                        Rvalue::GlobalGet { global } | Rvalue::GlobalSet { global, .. } => {
                            self.given.get(&Slot::Global(*global)).copied()
                        }
                        Rvalue::PresentValue { value, .. } => self.present(value),
                        _ => None,
                    },
                    Callee::Indirect(_) | Callee::Builtin(_) | Callee::BaseInit(_) => None,
                };
                (dest, gives)
            }
            Terminator::Await { dest, .. } => (dest, None),
            _ => return None,
        };
        if !self.converts(*dest, gives) {
            return None;
        }
        let held = self.temporary(*dest, gives);
        let stored = std::mem::replace(dest, held);
        Some(Statement::Assign {
            dest: stored,
            value: Rvalue::Use(Operand::Move(Place::Local(held))),
        })
    }
}
