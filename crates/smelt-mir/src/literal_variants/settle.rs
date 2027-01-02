//! Gives each text that can be an enum the type of that enum, wherever in a type it
//! stands.
//!
//! The last change to a program before it is written: every pass before this one sees
//! strings. An operation that hands a value on takes it as the enum its container or its
//! result has ([`smelt_hir::moves`]). Any other keeps its strings: it reads an enum
//! through a temporary that holds the text, and a text goes into an enum through one:
//!
//! ```text
//! mode = const "fast"            mode = Mode "fast"
//! if mode === const "slow"   =>  if mode === Mode "slow"
//! print(mode)                    %4: String = mode; print(%4)
//! ```
//!
//! A copy between two types converts, as every copy does.

use std::collections::HashMap;

use smelt_hir::moves::Moved;
use smelt_hir::type_normalize::peel_optional;
use smelt_hir::{
    AsyncOp, BinOp, Language, PrimitiveCastOp, Span, Step, Symbol, Type, TypeArgumentValue,
    TypeArguments, TypeId, TypeInterner, UnknownKind,
};

use super::LiteralVariants;
use super::typed::{element_type, operand_type, part_type, place_type, property_type, signature};
use crate::places::Slot;
use crate::{
    BasicBlock, BlockId, BodyOwner, Callee, Constant, GlobalProjection, LocalDecl, LocalId,
    LocalInit, LocalKind, Mir, MirGlobalInit, MirInterface, Operand, Place, Rvalue, Statement,
    Terminator,
};

/// Retypes the texts of `mir` that can be enums. Answers whether there is one.
pub fn settle_literal_variants(mir: &mut Mir) -> bool {
    let Some(mut found) = LiteralVariants::of(mir) else {
        return false;
    };
    if found.enums.is_empty() {
        return false;
    }
    mir.variants = std::mem::take(&mut found.unions);
    let known = mir.types.all().len();
    retype(mir, &found);
    let owners: Vec<_> = mir.bodies().map(|body| body.owner).collect();
    for owner in owners {
        let mut blocks = std::mem::take(body_of(mir, owner).2);
        Rewriter { mir, owner }.rewrite(&mut blocks);
        *body_of(mir, owner).2 = blocks;
    }
    // Those of a call are asked for with its type arguments, and most say nothing new.
    let named = mir.named_types();
    mir.types.forget_added(known, |ty| named.contains(&ty));
    crate::lower::intern_inherited_member_types(mir);
    // The default of a match that names every text is reached no more.
    crate::reachability::remove_unreachable_blocks(mir);
    true
}

/// The language of a body, its locals and its blocks.
type BodyParts<'mir> = (
    Language,
    &'mir mut Vec<LocalDecl>,
    &'mir mut Vec<BasicBlock>,
);

/// The parts of the body `owner`.
#[expect(
    clippy::indexing_slicing,
    reason = "the owners are those of the bodies of the program"
)]
fn body_of(mir: &mut Mir, owner: BodyOwner) -> BodyParts<'_> {
    match owner {
        BodyOwner::Function(id) => {
            let own = &mut mir.functions[id.index()];
            (own.language, &mut own.locals, &mut own.blocks)
        }
        BodyOwner::Closure(id) => {
            let own = &mut mir.closures[id.index()];
            (own.language, &mut own.locals, &mut own.blocks)
        }
    }
}

/// Gives everything `mir` declares its type with the enums `found`.
fn retype(mir: &mut Mir, found: &LiteralVariants) {
    let types = &mut mir.types;
    let mut records = HashMap::new();
    let mut settle = |interner: &mut TypeInterner, slot, ty: &mut TypeId| {
        let made = found.retyped(interner, slot, *ty);
        if made != *ty {
            records.insert(made, *ty);
            *ty = made;
        }
    };
    for function in &mut mir.functions {
        let owner = BodyOwner::Function(function.id);
        settle(types, Slot::Answer(owner), &mut function.return_ty);
        settle_body(
            types,
            owner,
            &mut function.locals,
            &mut function.blocks,
            &mut settle,
        );
    }
    for closure in &mut mir.closures {
        let owner = BodyOwner::Closure(closure.id);
        settle(types, Slot::Answer(owner), &mut closure.return_ty);
        settle_body(
            types,
            owner,
            &mut closure.locals,
            &mut closure.blocks,
            &mut settle,
        );
        for capture in &mut closure.captures {
            if let Some(local) = capture.target_local {
                settle(types, Slot::Local(owner, local), &mut capture.ty);
            }
        }
    }
    for (global, index) in mir.globals.iter_mut().zip(0..) {
        settle(types, Slot::Global(index), &mut global.ty);
    }
    for class in &mut mir.classes {
        for field in &mut class.fields {
            settle(types, Slot::Field(class.name, field.name), &mut field.ty);
        }
        if let Some(base) = class.base {
            for (position, ty) in class.base_args.iter_mut().enumerate() {
                settle(types, Slot::Heritage(class.name, base, position), ty);
            }
        }
        for method in &mut class.abstract_methods {
            settle_signature(types, class.name, method, &mut settle);
        }
        for field in &mut class.static_fields {
            let index = field.global.and_then(|own| usize::try_from(own).ok());
            if let Some(global) = index.and_then(|own| mir.globals.get(own)) {
                field.ty = global.ty;
            }
        }
    }
    for interface in &mut mir.interfaces {
        for field in &mut interface.fields {
            settle(
                types,
                Slot::Field(interface.name, field.name),
                &mut field.ty,
            );
        }
        for method in &mut interface.methods {
            settle_signature(types, interface.name, method, &mut settle);
        }
        for parent in &mut interface.extends {
            for (position, ty) in parent.args.iter_mut().enumerate() {
                settle(
                    types,
                    Slot::Heritage(interface.name, parent.parent, position),
                    ty,
                );
            }
        }
    }
    for global in &mut mir.globals {
        if let Some(union) = union_in(&mir.types, global.ty)
            && let MirGlobalInit::Constant(constant) = &mut global.init
        {
            name_text(&mir.variants, constant, union);
        }
    }
    // What a computed key of a record reads is said of each type of it.
    let reads: Vec<_> = records
        .iter()
        .flat_map(|(made, was)| {
            let of_it = mir
                .keyed_record_reads
                .iter()
                .filter(move |(record, _)| record == was);
            of_it.map(move |(_, read)| (*made, *read))
        })
        .collect();
    mir.keyed_record_reads.extend(reads);
}

/// Gives a slot its type with the enums.
type Settle<'run> = dyn FnMut(&mut TypeInterner, Slot, &mut TypeId) + 'run;

/// Has `settle` see each variable of the body `owner` and each type its calls state.
fn settle_body(
    types: &mut TypeInterner,
    owner: BodyOwner,
    locals: &mut [LocalDecl],
    blocks: &mut [BasicBlock],
    settle: &mut Settle<'_>,
) {
    for (local, index) in locals.iter_mut().zip(0..) {
        settle(types, Slot::Local(owner, LocalId(index)), &mut local.ty);
    }
    for block in blocks {
        if let Some(Terminator::Call {
            callee: Callee::Static(_, TypeArguments::Each(arguments)),
            ..
        }) = &mut block.terminator
        {
            for (position, argument) in arguments.iter_mut().enumerate() {
                if let TypeArgumentValue::Resolved(ty) = &mut argument.value {
                    settle(types, Slot::Argument(owner, block.id, position), ty);
                }
            }
        }
    }
}

/// Has `settle` see what `method` of `record`, which has no body, takes and gives.
fn settle_signature(
    types: &mut TypeInterner,
    record: Symbol,
    method: &mut smelt_hir::MethodSig,
    settle: &mut Settle<'_>,
) {
    let name = method.name;
    let params = method.params.iter_mut().map(|param| &mut param.ty);
    for (position, ty) in params.chain([&mut method.return_ty]).enumerate() {
        settle(types, Slot::Signature(record, name, position), ty);
    }
}

/// The union a value of type `ty` is the enum of, if it is one or an absent value.
fn union_in(types: &TypeInterner, ty: TypeId) -> Option<u32> {
    match types.get(peel_optional(types, ty).0) {
        Some(Type::Variants(union)) => Some(*union),
        _ => None,
    }
}

/// Whether a value of type `ty` is a text or an enum of some, or absent.
fn is_text(types: &TypeInterner, ty: TypeId) -> bool {
    let held = types.get(peel_optional(types, ty).0);
    held.is_some_and(|own| own.is_text() || matches!(own, Type::Variants(_)))
}

/// Whether two types are one but for which texts are enums.
fn is_same_but_for_enums(types: &TypeInterner, one: TypeId, other: TypeId) -> bool {
    !types.search_pairs((one, other), |(part, wanted_part), own, wanted| {
        if part == wanted_part {
            return Step::Past;
        }
        let is_text = |ty: &Type| ty.is_text() || matches!(ty, Type::Variants(_));
        if is_text(own) || is_text(wanted) {
            return Step::found(!(is_text(own) && is_text(wanted)));
        }
        // The rest of each is the same when it has the parts of the other.
        let mut parts = wanted.children();
        let is_alike = own.try_map_children(|_| parts.next()).as_ref() == Some(wanted)
            && parts.next().is_none();
        Step::found_or_into(!is_alike)
    })
}

/// Makes `constant` the arm of `union` it is the text of. Answers whether it now fits
/// the enum: an absent value does as it is.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "a constant that is neither a text nor an absent value is no value of the enum"
)]
fn name_text(
    unions: &[smelt_hir::literal_texts::TextUnion],
    constant: &mut Constant,
    union: u32,
) -> bool {
    match constant {
        Constant::String(text) if is_of(unions, text, union) => {
            *constant = Constant::Variant(union, std::mem::take(text));
            true
        }
        Constant::None | Constant::Undefined => true,
        _ => false,
    }
}

/// Whether `text` is one of `union`.
fn is_of(unions: &[smelt_hir::literal_texts::TextUnion], text: &str, union: u32) -> bool {
    let found = usize::try_from(union)
        .ok()
        .and_then(|index| unions.get(index));
    found.is_some_and(|own| own.texts().iter().any(|one| one == text))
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

/// The union that each letter of an operation's line has, or `None` for text.
type Letters = HashMap<u8, Option<u32>>;

/// Rewrites one body, whose blocks are taken out of the program.
struct Rewriter<'run> {
    /// The program, with everything it declares retyped.
    mir: &'run mut Mir,
    /// The body.
    owner: BodyOwner,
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
            if let Some(terminator) = &mut block.terminator
                && let Some(store) = self.terminator(terminator, &mut rewritten)
            {
                stores.push((block.id, store));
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

    /// The type of `local`.
    fn local_type(&self, local: LocalId) -> Option<TypeId> {
        Some(self.mir.body(self.owner)?.local_decl(local)?.ty)
    }

    /// The union a value of type `ty` is the enum of.
    fn union_of(&self, ty: Option<TypeId>) -> Option<u32> {
        union_in(&self.mir.types, ty?)
    }

    /// The type of what `operand` reads.
    fn type_of(&mut self, operand: &Operand) -> Option<TypeId> {
        operand_type(self.mir, self.owner, operand)
    }

    /// The union of what `operand` reads, if that is an enum.
    fn operand_union(&mut self, operand: &Operand) -> Option<u32> {
        let ty = self.type_of(operand);
        self.union_of(ty)
    }

    /// `ty`, of a text or an enum, with the enum of `union` for it, or with a text.
    fn with_union(&mut self, ty: TypeId, union: Option<u32>) -> TypeId {
        if let Some(&Type::Optional(inner, absence)) = self.mir.types.get(ty) {
            let held = self.with_union(inner, union);
            return self.mir.types.intern(Type::Optional(held, absence));
        }
        let language = body_of(self.mir, self.owner).0;
        self.mir.types.intern(match (union, language) {
            (Some(number), _) => Type::Variants(number),
            (None, Language::Python) => Type::PyStr,
            (None, _) => Type::String,
        })
    }

    /// A new temporary of type `ty`.
    fn temporary(&mut self, ty: TypeId) -> LocalId {
        let locals = body_of(self.mir, self.owner).1;
        let made = LocalId(u32::try_from(locals.len()).unwrap_or(u32::MAX));
        locals.push(LocalDecl {
            ty,
            kind: LocalKind::Temp,
            span: Span::new(smelt_hir::FileId(0), 0, 0),
            init: LocalInit::Definite,
        });
        made
    }

    /// `value` in a temporary of type `ty`.
    fn hold(&mut self, value: Rvalue, ty: TypeId, before: &mut Vec<Statement>) -> LocalId {
        let dest = self.temporary(ty);
        before.push(Statement::Assign { dest, value });
        dest
    }

    /// `operand` as the enum of `union`, or as text.
    fn fit(&mut self, operand: &mut Operand, union: Option<u32>, before: &mut Vec<Statement>) {
        let place = match operand {
            Operand::Const(constant) => {
                if let Some(number) = union {
                    name_text(&self.mir.variants, constant, number);
                }
                return;
            }
            Operand::Copy(place) | Operand::Move(place) => place,
        };
        self.place(place, before);
        let Some(ty) = place_type(self.mir, self.owner, place) else {
            return;
        };
        if is_text(&self.mir.types, ty) && union_in(&self.mir.types, ty) != union {
            let wanted = self.with_union(ty, union);
            let read = std::mem::replace(operand, Operand::Const(Constant::Undefined));
            let held = self.hold(Rvalue::Use(read), wanted, before);
            *operand = Operand::Move(Place::Local(held));
        }
    }

    /// `operand` for a slot of type `ty`.
    fn fit_type(&mut self, operand: &mut Operand, ty: Option<TypeId>, before: &mut Vec<Statement>) {
        self.fit(operand, self.union_of(ty), before);
    }

    /// `operand` as text.
    fn text(&mut self, operand: &mut Operand, before: &mut Vec<Statement>) {
        self.fit(operand, None, before);
    }

    /// `operand` for a slot of the enum `union`, or for one of text. What it reads is
    /// converted where it is stored.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other kind is treated alike, a new one included"
    )]
    fn given(&mut self, operand: &mut Operand, union: Option<u32>, before: &mut Vec<Statement>) {
        match operand {
            Operand::Copy(place) | Operand::Move(place) if union.is_some() => {
                self.place(place, before);
            }
            _ => self.fit(operand, union, before),
        }
    }

    /// `local`, which a part is read of, as text if it is an enum.
    fn base(&mut self, local: &mut LocalId, before: &mut Vec<Statement>) {
        if self.union_of(self.local_type(*local)).is_some() {
            let mut read = Operand::Copy(Place::Local(*local));
            self.text(&mut read, before);
            *local = read.local().unwrap_or(*local);
        }
    }

    /// What the place `place` is a part of, and the key that names it.
    fn place(&mut self, place: &mut Place, before: &mut Vec<Statement>) {
        let (object, index, of_local) = match place {
            Place::Index { base, index, .. } => {
                self.base(base, before);
                (self.local_type(*base), index, true)
            }
            Place::Global {
                base,
                projection: GlobalProjection::Index { index, .. },
            } => (self.mir.global(*base).map(|own| own.ty), index, false),
            Place::Field { base, .. } => return self.base(base, before),
            Place::Local(_) | Place::Global { .. } => return,
        };
        // Only a place in a local can have the key of a record: of a global it is text.
        if of_local && self.names_fields(object, index) {
            return;
        }
        let key = self.key_type(object);
        self.fit_type(index, key, before);
    }

    /// Whether `index` is an enum each text of which names a field of the record
    /// `object`, so that a `match` on it finds one.
    fn names_fields(&mut self, object: Option<TypeId>, index: &Operand) -> bool {
        let key = self.type_of(index);
        let Some(&Type::Variants(union)) = key.and_then(|ty| self.mir.types.get(ty)) else {
            return false;
        };
        let found = usize::try_from(union)
            .ok()
            .and_then(|number| self.mir.variants.get(number));
        object.is_some_and(|ty| {
            matches!(self.mir.types.get(ty), Some(Type::Class { .. }))
                && found.is_some_and(|own| {
                    let mut texts = own.texts().iter();
                    texts.all(|text| self.field_named(Some(ty), text).is_some())
                })
        })
    }

    /// The type of the keys of the map `object`.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other kind is treated alike, a new one included"
    )]
    fn key_type(&self, object: Option<TypeId>) -> Option<TypeId> {
        let held = peel_optional(&self.mir.types, object?).0;
        match self.mir.types.get(held)? {
            Type::JsMap(key, _) => Some(*key),
            _ => None,
        }
    }

    /// Whether the type of `operand` has room for an absence.
    fn is_optional(&mut self, operand: &Operand) -> bool {
        let ty = self.type_of(operand);
        let ty = ty.and_then(|own| self.mir.types.get(own));
        matches!(ty, Some(Type::Optional(..)))
    }

    /// The operands of `value`, which is stored in something of type `into`. Answers the
    /// union of what it gives when that is an enum.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "an operation that is not here is rewritten by its line, or works on text"
    )]
    fn operands(
        &mut self,
        value: &mut Rvalue,
        into: Option<TypeId>,
        before: &mut Vec<Statement>,
    ) -> Option<u32> {
        if let Rvalue::UnknownCast {
            value: operand,
            target,
        } = value
            && let Some(ty) = self.type_of(operand)
        {
            let types = &self.mir.types;
            if let Some(own) = into
                && is_same_but_for_enums(types, own, *target)
            {
                *target = own;
            }
            // The checker's own: nothing at run time, whatever the texts are now.
            if ty != *target && is_same_but_for_enums(types, ty, *target) {
                let read = std::mem::replace(operand, Operand::Const(Constant::Undefined));
                *value = Rvalue::Use(read);
            }
        }
        match value {
            Rvalue::Use(operand) | Rvalue::StoreBack(operand) => {
                let union = self.union_of(into);
                self.given(operand, union, before);
                return union;
            }
            Rvalue::PresentValue { value: operand, .. } => {
                let union = self.operand_union(operand);
                self.given(operand, union, before);
                return union;
            }
            Rvalue::Await(future) => return self.settled(future, before),
            Rvalue::GlobalGet { global } => {
                return self.union_of(self.mir.global(*global).map(|own| own.ty));
            }
            Rvalue::GlobalSet {
                global,
                value: stored,
            } => {
                let union = self.union_of(self.mir.global(*global).map(|own| own.ty));
                self.given(stored, union, before);
                return union;
            }
            Rvalue::OptionalField { receiver, field } => {
                let object = self.type_of(receiver);
                self.text(receiver, before);
                let read = object.and_then(|ty| property_type(self.mir, ty, *field));
                return self.union_of(read);
            }
            Rvalue::OptionalIndex {
                receiver, index, ..
            } => {
                let object = self.type_of(receiver);
                self.text(receiver, before);
                self.fit_type(index, self.key_type(object), before);
                return self.union_of(object.and_then(|ty| element_type(self.mir, ty)));
            }
            Rvalue::TupleIndex { tuple, index } => {
                let object = self.type_of(tuple);
                self.text(tuple, before);
                return self.union_of(object.and_then(|ty| part_type(self.mir, ty, *index)));
            }
            // Whether it is the empty text, absent, or not assigned yet.
            Rvalue::PrimitiveCast {
                op: PrimitiveCastOp::ToBool,
                operand,
            }
            | Rvalue::BindingCheck {
                binding: operand, ..
            } => {
                let union = self.operand_union(operand);
                self.given(operand, union, before);
            }
            // Whether an optional one is there.
            Rvalue::UnknownIs {
                kind: UnknownKind::Undefined | UnknownKind::Null,
                value: operand,
            } if self.is_optional(operand) => {
                let union = self.operand_union(operand);
                self.given(operand, union, before);
            }
            // A spread takes the properties of a record, which is no text.
            Rvalue::Struct { fields, .. }
            | Rvalue::RecordSpread {
                entries: fields, ..
            } => {
                for (field, held) in fields {
                    let ty = into.and_then(|own| property_type(self.mir, own, *field));
                    self.fit_type(held, ty, before);
                }
            }
            Rvalue::Dict(entries) => self.entries(entries, into, before),
            Rvalue::List(items) | Rvalue::Set(items) => {
                let item = into.and_then(|own| part_type(self.mir, own, 0));
                for operand in items {
                    self.fit_type(operand, item, before);
                }
            }
            Rvalue::Tuple(items) => {
                for (position, operand) in items.iter_mut().enumerate() {
                    let item = into.and_then(|own| part_type(self.mir, own, position));
                    self.fit_type(operand, item, before);
                }
            }
            Rvalue::DictEntryPush { entry, item, .. } => {
                let list = self.type_of(entry);
                self.text(entry, before);
                let own = list.and_then(|ty| part_type(self.mir, ty, 0));
                self.fit_type(item, own, before);
            }
            // A captured variable is the variable itself.
            Rvalue::Closure { .. } => {}
            Rvalue::ClosureCall { callee, args } => return self.call_value(callee, args, before),
            Rvalue::GeneratorYield {
                value: yielded,
                delegate,
                ..
            } => {
                let steps = self.answer_type();
                let gives = steps.and_then(|ty| part_type(self.mir, ty, 0));
                self.fit_type(yielded, gives, before);
                if let Some(other) = delegate {
                    self.text(other, before);
                }
                return self.union_of(steps.and_then(|ty| part_type(self.mir, ty, 2)));
            }
            Rvalue::AsyncOp {
                op: AsyncOp::Resolve,
                args,
            } => {
                let held = into.and_then(|own| part_type(self.mir, own, 0));
                for arg in args {
                    self.fit_type(arg, held, before);
                }
            }
            Rvalue::Binary { op, lhs, rhs } if is_equality(*op) => {
                self.compared(lhs, rhs, before);
            }
            _ => return self.by_line(value, into, before),
        }
        None
    }

    /// The operands of `value`, by its line in the op table. One without any works on
    /// text.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other kind is treated alike, a new one included"
    )]
    fn by_line(
        &mut self,
        value: &mut Rvalue,
        into: Option<TypeId>,
        before: &mut Vec<Statement>,
    ) -> Option<u32> {
        let Some((operands, gives)) = value.moved() else {
            value.reads_mut(|operand| self.text(operand, before));
            return None;
        };
        let mut letters = Letters::new();
        for (operand, moved) in operands {
            if !matches!(moved, Moved::Is(_))
                && let Some(ty) = self.type_of(operand)
            {
                self.spell(ty, moved, &mut letters);
            }
        }
        if let Some(ty) = into {
            self.spell(ty, gives, &mut letters);
        }
        for (operand, moved) in value.moved_mut().map_or_default(|(own, _)| own) {
            let union = match moved {
                Moved::Is(letter) => letters.get(&letter).copied().flatten(),
                _ => None,
            };
            self.fit(operand, union, before);
        }
        match gives {
            Moved::Is(letter) => letters.get(&letter).copied().flatten(),
            _ => None,
        }
    }

    /// Notes the union of each letter of `moved` that a value of type `ty` has.
    fn spell(&self, ty: TypeId, moved: Moved, letters: &mut Letters) {
        let part = |position| part_type(self.mir, ty, position);
        match moved {
            Moved::Read => {}
            Moved::Is(letter) => {
                if is_text(&self.mir.types, ty) {
                    letters
                        .entry(letter)
                        .or_insert_with(|| union_in(&self.mir.types, ty));
                }
            }
            Moved::Of(parts) | Moved::SeenOf(parts) => {
                for (position, own) in parts.iter().enumerate() {
                    if let Some(inside) = part(position) {
                        self.spell(inside, *own, letters);
                    }
                }
            }
            Moved::Each(own) => {
                if let Some(first) = part(0) {
                    self.spell(first, *own, letters);
                }
            }
            Moved::Function(takes, gives) => {
                let held = peel_optional(&self.mir.types, ty).0;
                let Some(Type::Function(function)) = self.mir.types.get(held) else {
                    return;
                };
                for (param, own) in function.params.iter().zip(takes) {
                    self.spell(*param, *own, letters);
                }
                self.spell(function.return_ty, *gives, letters);
            }
        }
    }

    /// The entries of a literal that is stored in something of type `into`.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other kind is treated alike, a new one included"
    )]
    fn entries(
        &mut self,
        entries: &mut [(Operand, Operand)],
        into: Option<TypeId>,
        before: &mut Vec<Statement>,
    ) {
        let held = into.map(|ty| peel_optional(&self.mir.types, ty).0);
        let kind = held.and_then(|ty| self.mir.types.get(ty)).cloned();
        for (key, value) in entries {
            let (key_ty, value_ty) = match &kind {
                Some(Type::Dict(own, inside) | Type::JsMap(own, inside)) => {
                    (Some(*own), Some(*inside))
                }
                Some(Type::Class { .. } | Type::Union(_)) => {
                    let field = match &*key {
                        Operand::Const(Constant::String(text)) => self.field_named(held, text),
                        _ => None,
                    };
                    let read = held.zip(field);
                    (
                        None,
                        read.and_then(|(ty, name)| property_type(self.mir, ty, name)),
                    )
                }
                _ => (None, None),
            };
            self.fit_type(key, key_ty, before);
            self.fit_type(value, value_ty, before);
        }
    }

    /// The interface `name` and those it extends.
    fn interfaces_of(&self, name: Symbol) -> Vec<&MirInterface> {
        let mut found: Vec<&MirInterface> = self.mir.interface_named(name).into_iter().collect();
        let mut next = 0;
        while let Some(own) = found.get(next) {
            for parent in &own.extends {
                if let Some(above) = self.mir.interface_named(parent.parent)
                    && found.iter().all(|known| known.name != above.name)
                {
                    found.push(above);
                }
            }
            next = next.saturating_add(1);
        }
        found
    }

    /// The property that `text` names of an object of type `ty`.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other kind is treated alike, a new one included"
    )]
    fn field_named(&self, ty: Option<TypeId>, text: &str) -> Option<Symbol> {
        match self.mir.types.get(ty?)? {
            Type::Union(arms) => arms
                .iter()
                .find_map(|arm| self.field_named(Some(*arm), text)),
            Type::Class { name, .. } => {
                let classes = self.mir.class_mro(*name).into_iter();
                let of_classes = classes
                    .filter_map(|class| self.mir.class_named(class))
                    .flat_map(|class| &class.fields);
                let interfaces = self.interfaces_of(*name);
                let mut fields = of_classes.chain(interfaces.iter().flat_map(|own| &own.fields));
                let spelled = |symbol| {
                    let names = self.mir.names.get(symbol);
                    names.or_else(|| self.mir.symbols.get(symbol)) == Some(text)
                };
                fields
                    .find(|field| spelled(field.name))
                    .map(|field| field.name)
            }
            _ => None,
        }
    }

    /// Calls the function value `callee` with `args`. Answers the union of its result.
    fn call_value(
        &mut self,
        callee: &mut Operand,
        args: &mut [Operand],
        before: &mut Vec<Statement>,
    ) -> Option<u32> {
        let ty = self.type_of(callee);
        self.text(callee, before);
        let held = ty.map(|own| peel_optional(&self.mir.types, own).0);
        let called = match held.and_then(|own| self.mir.types.get(own)) {
            Some(Type::Function(called)) => Some(called.clone()),
            _ => None,
        };
        for (position, arg) in args.iter_mut().enumerate() {
            let rest = called
                .as_ref()
                .and_then(|own| own.rest)
                .filter(|rest| *rest <= position);
            let param = called
                .as_ref()
                .and_then(|own| own.params.get(rest.unwrap_or(position)));
            let mut wanted = param.copied();
            if rest.is_some() {
                wanted = wanted.and_then(|own| part_type(self.mir, own, 0));
            }
            self.fit_type(arg, wanted, before);
        }
        self.union_of(called.map(|own| own.return_ty))
    }

    /// Two operands that are compared: as enums when both are of one union, else as
    /// text.
    fn compared(&mut self, lhs: &mut Operand, rhs: &mut Operand, before: &mut Vec<Statement>) {
        let is_named = |of: &Self, operand: &mut Operand, union| match operand {
            Operand::Const(constant) => name_text(&of.mir.variants, constant, union),
            Operand::Copy(_) | Operand::Move(_) => false,
        };
        let union = match (self.operand_union(lhs), self.operand_union(rhs)) {
            (Some(left), Some(right)) if left == right => Some(left),
            (Some(union), None) if is_named(self, rhs, union) => Some(union),
            (None, Some(union)) if is_named(self, lhs, union) => Some(union),
            _ => None,
        };
        self.fit(lhs, union, before);
        self.fit(rhs, union, before);
    }

    /// The promise `future` is waited for. Answers the union of what it settles to.
    fn settled(&mut self, future: &mut Operand, before: &mut Vec<Statement>) -> Option<u32> {
        let ty = self.type_of(future);
        let held = ty.map(|own| peel_optional(&self.mir.types, own).0);
        let is_promise = matches!(
            held.and_then(|own| self.mir.types.get(own)),
            Some(Type::Future(_))
        );
        // Anything else is what it settles to.
        let settles = if is_promise {
            ty.and_then(|own| part_type(self.mir, own, 0))
        } else {
            ty
        };
        let union = self.union_of(settles);
        self.given(future, if is_promise { None } else { union }, before);
        union
    }

    /// The type of what the body returns.
    fn answer_type(&self) -> Option<TypeId> {
        match self.owner {
            BodyOwner::Function(id) => self.mir.function(id).map(|own| own.return_ty),
            BodyOwner::Closure(id) => self.mir.closure(id).map(|own| own.return_ty),
        }
    }

    /// Whether what gives the enum of `union`, or a text, has to be converted to be
    /// stored in something of type `into`. One that is stored in no text is dropped.
    fn converts(&self, into: TypeId, union: Option<u32>) -> bool {
        is_text(&self.mir.types, into) && union_in(&self.mir.types, into) != union
    }

    /// Rewrites `statement`, with what has to run first pushed to `before`.
    fn statement(&mut self, statement: &mut Statement, before: &mut Vec<Statement>) {
        let (into, value) = match statement {
            Statement::Assign { dest, value } => (self.local_type(*dest), value),
            Statement::AssignPlace { place, value } => {
                self.place(place, before);
                (place_type(self.mir, self.owner, place), value)
            }
            Statement::DictEntryUpdate {
                index,
                default,
                current,
                value,
                ..
            } => {
                self.text(index, before);
                self.text(default, before);
                (self.local_type(*current), value)
            }
            Statement::StorageLive(_) => return,
        };
        let gives = self.operands(value, into, before);
        if let Some(ty) = into
            && self.converts(ty, gives)
        {
            let wanted = self.with_union(ty, gives);
            let made = std::mem::replace(value, Rvalue::Use(Operand::Const(Constant::Undefined)));
            let held = self.hold(made, wanted, before);
            *value = Rvalue::Use(Operand::Move(Place::Local(held)));
        }
    }

    /// Rewrites `terminator`, with what has to run first pushed to `before`. Answers the
    /// store that is left to do after a call whose result has another type than the
    /// variable it is stored in.
    fn terminator(
        &mut self,
        terminator: &mut Terminator,
        before: &mut Vec<Statement>,
    ) -> Option<Statement> {
        let (dest, gives) = match terminator {
            Terminator::Call {
                callee, args, dest, ..
            } => {
                let into = self.local_type(*dest);
                (dest, self.call(callee, args, into, before))
            }
            Terminator::Await { future, dest, .. } => (dest, self.settled(future, before)),
            Terminator::Return(value) => {
                let mut answer = self.answer_type();
                let held = answer.map(|own| peel_optional(&self.mir.types, own).0);
                if matches!(
                    held.and_then(|own| self.mir.types.get(own)),
                    Some(Type::Generator { .. })
                ) {
                    answer = answer.and_then(|own| part_type(self.mir, own, 1));
                }
                self.given(value, self.union_of(answer), before);
                return None;
            }
            Terminator::Match {
                scrutinee,
                arms,
                default,
            } => {
                self.matched(scrutinee, arms, default, before);
                return None;
            }
            Terminator::Switch { cond: operand, .. } | Terminator::Throw(operand) => {
                self.text(operand, before);
                return None;
            }
            Terminator::Goto(_) => return None,
        };
        let into = self.local_type(*dest)?;
        if !self.converts(into, gives) {
            return None;
        }
        let wanted = self.with_union(into, gives);
        let held = self.temporary(wanted);
        let stored = std::mem::replace(dest, held);
        Some(Statement::Assign {
            dest: stored,
            value: Rvalue::Use(Operand::Move(Place::Local(held))),
        })
    }

    /// Calls `callee` with `args`, for a variable of type `into`. Answers the union of
    /// what it gives.
    fn call(
        &mut self,
        callee: &mut Callee,
        args: &mut [Operand],
        into: Option<TypeId>,
        before: &mut Vec<Statement>,
    ) -> Option<u32> {
        let leading = callee.leading_arguments();
        let takes = match callee {
            Callee::Static(function, stated) => {
                let object = args.first().and_then(|own| self.type_of(own));
                signature(self.mir, *function, Some(stated), object)
            }
            Callee::BaseInit(function) => signature(self.mir, *function, None, into),
            Callee::Indirect(called) => return self.call_value(called, args, before),
            Callee::Op(value, _) => return self.operands(value, into, before),
            Callee::Builtin(_) => Vec::new(),
        };
        for (position, arg) in args.iter_mut().enumerate() {
            let param = position.checked_sub(leading).and_then(|own| takes.get(own));
            self.given(arg, self.union_of(param.copied()), before);
        }
        self.union_of(takes.last().copied())
    }

    /// Rewrites a choice between texts: one between the arms of the enum when each is
    /// one.
    fn matched(
        &mut self,
        scrutinee: &mut Operand,
        arms: &mut [crate::MatchArm],
        default: &mut Option<BlockId>,
        before: &mut Vec<Statement>,
    ) {
        let ty = self.type_of(scrutinee);
        let tested = self.union_of(ty).filter(|union| {
            arms.iter().all(|arm| {
                matches!(&arm.label, Constant::String(text) if is_of(&self.mir.variants, text, *union))
            })
        });
        self.given(scrutinee, tested, before);
        let (Some(union), Some(own)) = (tested, ty) else {
            return;
        };
        let is_optional = matches!(self.mir.types.get(own), Some(Type::Optional(..)));
        let number = usize::try_from(union).ok();
        let texts = number.and_then(|index| self.mir.variants.get(index));
        // Nothing is left for the default when the arms name every text.
        let is_named = |text: &String| {
            let mut labels = arms.iter().map(|arm| &arm.label);
            labels.any(|label| matches!(label, Constant::String(one) if one == text))
        };
        if !is_optional && texts.is_some_and(|all| all.texts().iter().all(is_named)) {
            *default = None;
        }
        for arm in arms {
            name_text(&self.mir.variants, &mut arm.label, union);
        }
    }
}
