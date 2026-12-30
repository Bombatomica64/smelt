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
use smelt_hir::{BinOp, PrimitiveCastOp, Span, Symbol, Type, TypeId, TypeInterner};

use super::{LiteralVariants, has};
use crate::definitions::Slot;
use crate::stray_properties::receiver_types;
use crate::text_fields::{Field, OtherNames, TextFields};
use crate::{
    BasicBlock, BlockId, BodyOwner, Callee, Constant, GlobalProjection, LocalDecl, LocalId,
    LocalInit, LocalKind, Mir, Operand, Place, ReadMut, Rvalue, Statement, Terminator,
};

/// Retypes the variables of `mir` that can be enums. Answers whether there is one.
/// `names` says how else its objects are reached.
pub fn settle_literal_variants(mir: &mut Mir, names: &OtherNames) -> bool {
    let fields = TextFields::of(mir, names);
    let found = LiteralVariants::of(mir, &fields);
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
    let properties: HashMap<Field, u32> = fields
        .all()
        .filter_map(|(own, variable)| Some((own, *numbers.get(found.of_field(variable)?)?)))
        .collect();
    mir.variants = variants;
    retype(mir, &unions, &properties);
    // The default of a match that names every text is reached no more.
    crate::reachability::remove_unreachable_blocks(mir);
    true
}

/// Gives each variable of `unions` and each of `properties` the type of its enum, and
/// every body the conversions that takes.
fn retype(mir: &mut Mir, unions: &HashMap<Slot, u32>, fields: &HashMap<Field, u32>) {
    let globals: Vec<TypeId> = mir.globals.iter().map(|global| global.ty).collect();
    let properties = retype_properties(mir, fields);
    let spelled = properties
        .keys()
        .filter_map(|(_, field)| {
            let text = mir.names.get(*field).or_else(|| mir.symbols.get(*field))?;
            Some((text.to_owned(), *field))
        })
        .collect();
    let params = mir
        .functions
        .iter()
        .map(|function| function.params.clone())
        .collect::<Vec<_>>();
    let program = Program {
        unions,
        variants: &mir.variants,
        params: &params,
        properties: &properties,
        globals: &globals,
        spelled: &spelled,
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

/// A property that is an enum.
#[derive(Debug, Clone, Copy)]
struct Property {
    /// Its union.
    union: u32,
    /// The type it had, with a string.
    text: TypeId,
    /// Its type.
    ty: TypeId,
}

/// Gives each of `properties` the type of its enum where a record declares it.
fn retype_properties(mir: &mut Mir, properties: &HashMap<Field, u32>) -> HashMap<Field, Property> {
    let mut found = HashMap::new();
    let types = &mut mir.types;
    let mut settle = |record: Symbol, fields: &mut Vec<crate::MirField>| {
        for field in fields {
            if let Some(union) = properties.get(&(record, field.name)) {
                let text = field.ty;
                field.ty = with_union(types, text, *union);
                let own = Property {
                    union: *union,
                    text,
                    ty: field.ty,
                };
                found.insert((record, field.name), own);
            }
        }
    };
    for class in &mut mir.classes {
        settle(class.name, &mut class.fields);
    }
    for interface in &mut mir.interfaces {
        settle(interface.name, &mut interface.fields);
    }
    // What a class inherits is declared by the class it extends.
    for own @ (record, field) in properties.keys() {
        if !found.contains_key(own)
            && let Some(declared) = mir
                .class_mro(*record)
                .into_iter()
                .find_map(|ancestor| found.get(&(ancestor, *field)).copied())
        {
            found.insert(*own, declared);
        }
    }
    found
}

/// `ty`, a string or that beside an absent value, with the enum of `union` for the string.
fn with_union(types: &mut TypeInterner, ty: TypeId, union: u32) -> TypeId {
    match types.get(ty) {
        Some(&Type::Optional(inner, absence)) => {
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
    /// The properties that are enums, by record and name.
    properties: &'mir HashMap<Field, Property>,
    /// The type of each module variable, with a string where there is an enum now.
    globals: &'mir [TypeId],
    /// The names of those properties, by their spelling in the source.
    spelled: &'mir HashMap<String, Symbol>,
}

impl Program<'_> {
    /// The texts of `union`.
    fn texts(&self, union: u32) -> &[String] {
        let number = usize::try_from(union).ok();
        let found = number.and_then(|index| self.variants.get(index));
        found.map_or(&[], TextUnion::texts)
    }

    /// Whether `text` is one of `union`.
    fn is_of(&self, text: &str, union: u32) -> bool {
        has(self.texts(union), text)
    }

    /// Makes `constant` the arm of `union` it is the text of. Answers whether it now
    /// fits the enum: an absent value does as it is.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "a constant that is neither a text nor an absent value is no value of the enum"
    )]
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
            Operand::Copy(place) | Operand::Move(place) => match place {
                Place::Local(local) => self.union_of(*local),
                Place::Field { .. } | Place::Index { .. } | Place::Global { .. } => {
                    self.property(place).map(|own| own.union)
                }
            },
            Operand::Const(_) => None,
        }
    }

    /// Whether the enum at `place` may be absent.
    fn is_optional(&self, place: &Place) -> bool {
        let ty = match place {
            Place::Local(local) => self.locals.get(local.index()).map(|decl| decl.ty),
            Place::Field { .. } | Place::Index { .. } | Place::Global { .. } => {
                self.property(place).map(|own| own.ty)
            }
        };
        ty.is_some_and(|own| matches!(self.types.get(own), Some(Type::Optional(..))))
    }

    /// The property at `place`, if that is an enum.
    fn property(&self, place: &Place) -> Option<Property> {
        let (object, field) = match place {
            Place::Field { base, field } => (self.locals.get(base.index())?.ty, field),
            Place::Global {
                base,
                projection: GlobalProjection::Field(field),
            } => (
                *self.program.globals.get(usize::try_from(*base).ok()?)?,
                field,
            ),
            Place::Local(_) | Place::Index { .. } | Place::Global { .. } => return None,
        };
        self.property_of(object, *field)
    }

    /// The property `field` of an object of type `ty`, if that is an enum: the same one
    /// for each record of a union.
    fn property_of(&self, ty: TypeId, field: Symbol) -> Option<Property> {
        let records = receiver_types(self.types, ty).into_iter();
        let mut found = records.filter_map(|held| match self.types.get(held) {
            Some(Type::Class { name, .. }) => self.program.properties.get(&(*name, field)),
            _ => None,
        });
        found.next().copied()
    }

    /// Whether an object of type `ty` can be one of a record.
    fn is_record(&self, ty: TypeId) -> bool {
        let mut held = receiver_types(self.types, ty).into_iter();
        held.any(|one| matches!(self.types.get(one), Some(Type::Class { .. })))
    }

    /// `value` in a temporary of type `ty`.
    fn hold(&mut self, value: Rvalue, ty: TypeId, before: &mut Vec<Statement>) -> Operand {
        let dest = LocalId(u32::try_from(self.locals.len()).unwrap_or(u32::MAX));
        self.locals.push(LocalDecl {
            ty,
            kind: LocalKind::Temp,
            span: Span::new(smelt_hir::FileId(0), 0, 0),
            init: LocalInit::Definite,
        });
        self.texts.push(ty);
        before.push(Statement::Assign { dest, value });
        Operand::Move(Place::Local(dest))
    }

    /// Reads `operand` into a temporary of type `ty`.
    fn read_first(&mut self, operand: &mut Operand, ty: TypeId, before: &mut Vec<Statement>) {
        let read = std::mem::replace(operand, Operand::Const(Constant::Undefined));
        *operand = self.hold(Rvalue::Use(read), ty, before);
    }

    /// `value` for the property `field` of an object of type `ty`.
    fn entry(
        &mut self,
        value: &mut Operand,
        ty: Option<TypeId>,
        field: Option<Symbol>,
        before: &mut Vec<Statement>,
    ) {
        match ty
            .zip(field)
            .and_then(|(object, name)| self.property_of(object, name))
        {
            Some(own) => self.fitted(value, own.union, before),
            None => self.text(value, before),
        }
    }

    /// A temporary for a value of `local`: of type `given`, or as text.
    fn temporary(&mut self, local: LocalId, given: Option<TypeId>) -> LocalId {
        let known = self.texts.get(local.index()).copied();
        let text = known.unwrap_or(TypeId(u32::MAX));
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
                projection: GlobalProjection::Index { index, .. },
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
            Operand::Copy(place) | Operand::Move(place) => {
                self.place(place, before);
                if let Some(own) = self.property(place) {
                    self.read_first(operand, own.text, before);
                }
            }
            Operand::Const(_) => {}
        }
    }

    /// `operand` for a slot of the enum `union`, or for one of text. What it reads is
    /// converted where it is stored.
    fn given(&mut self, operand: &mut Operand, slot: Option<u32>, before: &mut Vec<Statement>) {
        let Some(union) = slot else {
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

    /// The operands of `value`, which is stored in something of type `into`. Answers the
    /// type of what it gives when that is an enum.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "an operation that is not here works on the text"
    )]
    fn operands(
        &mut self,
        value: &mut Rvalue,
        into: Option<TypeId>,
        before: &mut Vec<Statement>,
    ) -> Option<TypeId> {
        match value {
            Rvalue::Use(operand) | Rvalue::StoreBack(operand) => {
                let union = into.and_then(|ty| self.union_in(ty));
                self.given(operand, union, before);
                into
            }
            Rvalue::PresentValue { value: operand, .. } => self.present(operand),
            Rvalue::GlobalGet { global } => self.given.get(&Slot::Global(*global)).copied(),
            Rvalue::GlobalSet {
                global,
                value: stored,
            } => {
                let union = self.program.unions.get(&Slot::Global(*global)).copied();
                self.given(stored, union, before);
                self.given.get(&Slot::Global(*global)).copied()
            }
            // One of the two values: both as the enum of the variable it goes to.
            Rvalue::OptionalCoalesce { optional, fallback }
            | Rvalue::OptionalDefault { optional, fallback }
                if let Some(union) = into.and_then(|ty| self.union_in(ty)) =>
            {
                self.fitted(optional, union, before);
                self.fitted(fallback, union, before);
                into
            }
            Rvalue::OptionalField { receiver, field } => {
                let object = receiver
                    .local()
                    .and_then(|own| self.locals.get(own.index()));
                let read = object.and_then(|decl| self.property_of(decl.ty, *field));
                self.text(receiver, before);
                Some(with_union(self.types, into?, read?.union))
            }
            // Whether it is the empty text, or absent.
            Rvalue::PrimitiveCast {
                op: PrimitiveCastOp::ToBool,
                operand,
            } => {
                self.given(operand, self.operand_union(operand), before);
                None
            }
            // A spread takes the properties of a record, which is no text.
            Rvalue::Struct { fields, .. }
            | Rvalue::RecordSpread {
                entries: fields, ..
            } => {
                for (field, held) in fields {
                    self.entry(held, into, Some(*field), before);
                }
                None
            }
            Rvalue::Dict(entries) if into.is_some_and(|ty| self.is_record(ty)) => {
                for (key, held) in entries {
                    let field = if let Operand::Const(Constant::String(text)) = key {
                        self.program.spelled.get(text).copied()
                    } else {
                        None
                    };
                    self.text(key, before);
                    self.entry(held, into, field, before);
                }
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
        if let Operand::Copy(place) | Operand::Move(place) = operand
            && let Some(own) = self.property(place)
        {
            self.read_first(operand, own.ty, before);
        }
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
            self.store(statement, before);
            return;
        };
        let into = self.locals.get(dest.index()).map(|decl| decl.ty);
        let gives = self.operands(value, into, before);
        if self.converts(*dest, gives) {
            let held = self.temporary(*dest, gives);
            let stored = Rvalue::Use(Operand::Move(Place::Local(held)));
            before.push(Statement::Assign {
                dest: held,
                value: std::mem::replace(value, stored),
            });
        }
    }

    /// Rewrites a store in a part of something, with what has to run first pushed to
    /// `before`.
    fn store(&mut self, statement: &mut Statement, before: &mut Vec<Statement>) {
        let property = if let Statement::AssignPlace { place, .. } = &*statement {
            self.property(place)
        } else {
            None
        };
        let Some(value) = statement.value_mut() else {
            return;
        };
        let gives = self.operands(value, property.map(|own| own.ty), before);
        let Some(own) = property else { return };
        let given = gives.unwrap_or(own.text);
        if given != own.ty {
            let made = std::mem::replace(value, Rvalue::Use(Operand::Const(Constant::Undefined)));
            *value = Rvalue::Use(self.hold(made, given, before));
        }
    }

    /// Rewrites `terminator`, with what has to run first pushed to `before`.
    fn terminator(&mut self, terminator: &mut Terminator, before: &mut Vec<Statement>) {
        match terminator {
            Terminator::Call {
                callee, args, dest, ..
            } => {
                let leading = callee.leading_arguments();
                for (position, arg) in args.iter_mut().enumerate() {
                    let union = match &*callee {
                        Callee::Static(function, _) | Callee::BaseInit(function) => position
                            .checked_sub(leading)
                            .and_then(|at| self.program.parameter(*function, at)),
                        Callee::Indirect(_) | Callee::Op(..) | Callee::Builtin(_) => None,
                    };
                    self.given(arg, union, before);
                }
                match callee {
                    Callee::Indirect(operand) => self.text(operand, before),
                    Callee::Op(value, _) => {
                        let into = self.locals.get(dest.index()).map(|decl| decl.ty);
                        self.operands(value, into.filter(|ty| self.is_record(*ty)), before);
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
                scrutinee,
                arms,
                default,
            } => {
                let tested = self.operand_union(scrutinee).filter(|union| {
                    arms.iter().all(|arm| {
                        matches!(&arm.label, Constant::String(text) if self.program.is_of(text, *union))
                    })
                });
                let is_optional = scrutinee
                    .place()
                    .is_some_and(|place| self.is_optional(place));
                self.given(scrutinee, tested, before);
                let Some(union) = tested else { return };
                // Nothing is left for the default when the arms name every text.
                if !is_optional
                    && self.program.texts(union).iter().all(|text| {
                        let mut labels = arms.iter().map(|arm| &arm.label);
                        labels.any(|label| matches!(label, Constant::String(one) if one == text))
                    })
                {
                    *default = None;
                }
                for arm in arms {
                    self.program.name_text(&mut arm.label, union);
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
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "a call and an `await` give a result; nothing else does"
    )]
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
                        Rvalue::PresentValue { value: read, .. } => self.present(read),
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
