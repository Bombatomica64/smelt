//! The places a program keeps values in, and the erased part of their types.

use std::collections::{HashMap, HashSet};
use std::ops::ControlFlow;

use smelt_hir::{BodyId, Crate, ErasureReason, Item, Span, Symbol, Type, TypeId};
use smelt_mir::{
    BodyOwner, ClosureId, FuncId, HirOrigin, LocalId, LocalKind, Mir, MirBody, MirFunction,
    Operand, Place,
};

use crate::EmitError;
use crate::emitter::representation::Erased;
use crate::emitter::typedness::{Typedness, body_file, closure_owners};
use crate::emitter::{EmitContext, FunctionEmitter};
use crate::type_substitution::TypeSubstitution;

/// A place that keeps a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Slot {
    /// A local of a body.
    Local(BodyOwner, LocalId),
    /// What a body returns.
    Return(BodyOwner),
    /// A field of a class or an interface.
    Field(Symbol, Symbol),
    /// A module variable.
    Global(u32),
}

/// The erased part of a type.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Loss {
    /// `unknown`, or a Python value of no static type: what was lost is not in
    /// the type any more.
    Opaque,
    /// A type parameter that is no Rust generic here.
    Parameter(Symbol),
    /// A union without an enum of its own, and not for the sake of one arm that
    /// is erased for another reason.
    Union(TypeId),
    /// A class nothing declares or models.
    Class(Symbol),
    /// A `never` value.
    Never,
    /// A type only the checker evaluates.
    TypeLevel,
    /// A function type without a typed signature.
    Callable(TypeId),
    /// A type the renderer refused.
    Unrendered(TypeId),
}

impl Loss {
    /// The reason the erasure records use for it; `None` for a part whose
    /// reason has to be found where the value comes from.
    pub(super) const fn reason(self) -> Option<ErasureReason> {
        match self {
            Self::Opaque | Self::Callable(_) | Self::Unrendered(_) => None,
            Self::Parameter(_) => Some(ErasureReason::ErasedGeneric),
            Self::Union(_) => Some(ErasureReason::ErasedUnion),
            Self::Class(_) => Some(ErasureReason::UnresolvedClass),
            Self::Never => Some(ErasureReason::NeverValue),
            Self::TypeLevel => Some(ErasureReason::TypeLevel),
        }
    }
}

/// The program's places, with the emitters their types render in.
pub(super) struct Slots<'run> {
    /// The settled, optimized program.
    pub(super) mir: &'run Mir,
    /// The emission context.
    pub(super) context: &'run EmitContext,
    /// The HIR it was lowered from.
    pub(super) krate: &'run Crate,
    /// Each function's emitter, with the crate's generic decision applied.
    emitters: Vec<FunctionEmitter<'run>>,
    /// The function each closure is emitted in.
    owners: HashMap<ClosureId, usize>,
    /// The HIR function each body was lowered from.
    functions: HashMap<BodyId, &'run smelt_hir::Function>,
}

impl<'run> Slots<'run> {
    /// The places of `mir`.
    pub(super) fn new(
        mir: &'run Mir,
        context: &'run EmitContext,
        krate: &'run Crate,
    ) -> Result<Self, EmitError> {
        let emitters = mir
            .functions
            .iter()
            .map(|function| {
                let mut emitter = FunctionEmitter::new(mir, context, function)?;
                emitter.apply_crate_generic_decision();
                Ok(emitter)
            })
            .collect::<Result<Vec<_>, EmitError>>()?;
        let functions = krate
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Function(function) => Some((function.body?, function)),
                Item::Class(_)
                | Item::Interface(_)
                | Item::TypeAlias(_)
                | Item::Const(_)
                | Item::MutableGlobal(_) => None,
            })
            .collect();
        Ok(Self {
            mir,
            context,
            krate,
            emitters,
            owners: closure_owners(mir),
            functions,
        })
    }

    /// The function a body is emitted in.
    pub(super) fn emitted_function(&self, owner: BodyOwner) -> Option<&'run MirFunction> {
        match owner {
            BodyOwner::Function(id) => self.mir.function(id),
            BodyOwner::Closure(id) => self.mir.functions.get(*self.owners.get(&id)?),
        }
    }

    /// The emitter the types of a body render in.
    pub(super) fn emitter(&self, owner: BodyOwner) -> Option<&FunctionEmitter<'run>> {
        match owner {
            BodyOwner::Function(id) => self.emitters.get(id.index()),
            BodyOwner::Closure(id) => self.emitters.get(*self.owners.get(&id)?),
        }
    }

    /// The HIR function `function` was lowered from.
    pub(super) fn declared(&self, function: &MirFunction) -> Option<&'run smelt_hir::Function> {
        self.functions.get(&hir_body(function.origin)).copied()
    }

    /// The type of `slot`.
    pub(super) fn ty(&self, slot: Slot) -> Option<TypeId> {
        match slot {
            Slot::Local(owner, local) => Some(self.mir.body(owner)?.local_decl(local)?.ty),
            Slot::Return(BodyOwner::Function(id)) => Some(self.mir.function(id)?.return_ty),
            Slot::Return(BodyOwner::Closure(id)) => Some(self.mir.closure(id)?.return_ty),
            Slot::Field(record, field) => {
                crate::classify::record_field_type(self.mir, record, field)
            }
            Slot::Global(global) => Some(self.mir.global(global)?.ty),
        }
    }

    /// The type a place of the body `owner` holds, when the type table has it.
    pub(super) fn place_ty(&self, owner: BodyOwner, place: &Place) -> Option<TypeId> {
        let (base, field) = match place {
            Place::Local(local) => return self.ty(Slot::Local(owner, *local)),
            Place::Global { base, .. } => return self.ty(Slot::Global(*base)),
            Place::Field { base, field } => (*base, Some(*field)),
            Place::Index { base, .. } => (*base, None),
        };
        let held = self.ty(Slot::Local(owner, base))?;
        self.emitter(owner)?
            .projected_type(held, field)?
            .first()
            .copied()
    }

    /// The type of `operand` in the body `owner`; `None` for a constant.
    pub(super) fn operand_ty(&self, owner: BodyOwner, operand: &Operand) -> Option<TypeId> {
        self.place_ty(owner, operand.place()?)
    }

    /// The declared member `field` of a value of type `ty`, looked up through
    /// what its class extends.
    pub(super) fn member(&self, ty: TypeId, field: Symbol) -> Option<Slot> {
        let mut held = ty;
        while let Some(Type::Optional(inner, _)) = self.mir.types.get(held) {
            held = *inner;
        }
        let Some(Type::Class { name, .. }) = self.mir.types.get(held) else {
            return None;
        };
        let mut record = *name;
        // The bound only guards a malformed hierarchy.
        for _ in 0..self.mir.classes.len().saturating_add(1) {
            let slot = Slot::Field(record, field);
            if self.ty(slot).is_some() {
                return Some(slot);
            }
            record = crate::classes::find_class(self.mir, record)?.base?;
        }
        None
    }

    /// Whether `local` is a parameter of the body `owner`.
    pub(super) fn is_param(&self, owner: BodyOwner, local: LocalId) -> bool {
        self.mir
            .body(owner)
            .is_some_and(|body| body.params.contains(&local))
    }

    /// Whether HIR has a type for `slot` with no dynamic part.
    pub(super) fn is_typed_in_hir(&self, slot: Slot) -> bool {
        self.hir_ty(slot)
            .is_some_and(|ty| !mentions_dynamic(self.krate, ty, 0))
    }

    /// How typed the emitted type of `slot` is.
    pub(super) fn typedness(&self, slot: Slot) -> Typedness {
        if self.loss(slot).is_some() {
            return Typedness::Erased;
        }
        let generic = self
            .ty(slot)
            .zip(self.emitters.first())
            .is_some_and(|(ty, emitter)| emitter.type_mentions_param(ty, 0));
        if generic {
            Typedness::Generic
        } else {
            Typedness::Concrete
        }
    }

    /// The erased part of the type of `slot`, if any.
    pub(super) fn loss(&self, slot: Slot) -> Option<Loss> {
        let ty = self.ty(slot)?;
        match slot {
            Slot::Local(owner, _) | Slot::Return(owner) => self.loss_in(owner, ty),
            Slot::Field(record, _) => self.loss_of_field(record, ty),
            Slot::Global(_) => self.loss_unscoped(ty),
        }
    }

    /// The erased part of `ty` as the body `owner` spells it; `None` where the
    /// emitted type mentions no erased value.
    pub(super) fn loss_in(&self, owner: BodyOwner, ty: TypeId) -> Option<Loss> {
        let emitter = self.emitter(owner)?;
        if emitter.typedness_of(ty) != Typedness::Erased {
            return None;
        }
        let scope = emitter.current_function_type_params();
        Some(
            erased_part(emitter, &TypeSubstitution::lexical(&scope), ty)
                .unwrap_or(Loss::Unrendered(ty)),
        )
    }

    /// Every erased part of the type of `slot`, outermost first.
    pub(super) fn losses(&self, slot: Slot) -> Vec<Loss> {
        let Some(ty) = self.ty(slot).filter(|_| self.loss(slot).is_some()) else {
            return Vec::new();
        };
        let (emitter, scope) = match slot {
            Slot::Local(owner, _) | Slot::Return(owner) => {
                let emitter = self.emitter(owner);
                let names = emitter.map(FunctionEmitter::current_function_type_params);
                (emitter, names)
            }
            Slot::Field(record, _) => (self.emitters.first(), Some(self.record_scope(record))),
            Slot::Global(_) => (self.emitters.first(), None),
        };
        let substitution = scope
            .as_ref()
            .map_or_else(TypeSubstitution::erased, TypeSubstitution::lexical);
        let mut found = Vec::new();
        if let Some(rendered) = emitter {
            let every: ControlFlow<()> =
                each_erased_part(rendered, &substitution, ty, 0, &mut |part| {
                    if !found.contains(&part) {
                        found.push(part);
                    }
                    ControlFlow::Continue(())
                });
            debug_assert!(every.is_continue(), "nothing stops the enumeration");
        }
        found
    }

    /// The erased part of `ty` where no type parameter is in scope.
    fn loss_unscoped(&self, ty: TypeId) -> Option<Loss> {
        self.loss_of_item(ty, &TypeSubstitution::erased())
    }

    /// The erased part of `ty` as an item outside any function spells it.
    fn loss_of_item(&self, ty: TypeId, scope: &TypeSubstitution<'_>) -> Option<Loss> {
        FunctionEmitter::rust_type_with_scoped_type_params(self.mir, self.context, ty, scope)
            .map_or(true, |rendered| rendered.spells_erased())
            .then(|| erased_part(self.emitters.first()?, scope, ty).or(Some(Loss::Unrendered(ty))))
            .flatten()
    }

    /// The erased part of a field's type, in the scope of its record.
    fn loss_of_field(&self, record: Symbol, ty: TypeId) -> Option<Loss> {
        self.loss_of_item(ty, &TypeSubstitution::lexical(&self.record_scope(record)))
    }

    /// The names of the type parameters of a class or an interface.
    fn record_scope(&self, record: Symbol) -> HashSet<Symbol> {
        self.record_type_params(record)
            .iter()
            .map(|param| param.name)
            .collect()
    }

    /// The type parameters of a class or an interface.
    fn record_type_params(&self, record: Symbol) -> &'run [smelt_hir::TypeParamDef] {
        crate::classes::find_class(self.mir, record)
            .map(|class| class.type_params.as_slice())
            .or_else(|| {
                self.mir
                    .interfaces
                    .iter()
                    .find(|interface| interface.name == record)
                    .map(|interface| interface.type_params.as_slice())
            })
            .unwrap_or_default()
    }

    /// The Rust spelling of the type of `slot`.
    pub(super) fn rust(&self, slot: Slot) -> String {
        let Some(ty) = self.ty(slot) else {
            return String::new();
        };
        match slot {
            Slot::Local(owner, _) | Slot::Return(owner) => self.rust_in(owner, ty),
            Slot::Field(record, _) => {
                self.spelled(ty, &TypeSubstitution::lexical(&self.record_scope(record)))
            }
            Slot::Global(_) => self.spelled(ty, &TypeSubstitution::erased()),
        }
    }

    /// `ty` as the body `owner` spells it.
    pub(super) fn rust_in(&self, owner: BodyOwner, ty: TypeId) -> String {
        self.emitter(owner).map_or_else(String::new, |emitter| {
            emitter.lexical_rust_type(ty, false).map_or_else(
                |error| format!("<{error}>"),
                crate::rust::RustType::into_string,
            )
        })
    }

    /// `ty` as an item outside any function spells it.
    fn spelled(&self, ty: TypeId, scope: &TypeSubstitution<'_>) -> String {
        FunctionEmitter::rust_type_with_scoped_type_params(self.mir, self.context, ty, scope)
            .map_or_else(
                |error| format!("<{error}>"),
                crate::rust::RustType::into_string,
            )
    }

    /// The source file a body is counted under.
    pub(super) fn file(&self, owner: BodyOwner) -> String {
        self.emitted_function(owner).map_or_else(
            || "<synthesized>".to_owned(),
            |function| body_file(self.mir, function.as_mir_body()),
        )
    }

    /// The source file a span points into.
    pub(super) fn file_of(&self, span: Option<Span>) -> String {
        span.and_then(|place| self.mir.file_paths.get(&place.file))
            .cloned()
            .unwrap_or_else(|| "<synthesized>".to_owned())
    }

    /// The text of a symbol.
    pub(super) fn symbol(&self, name: Symbol) -> String {
        self.mir.symbols.get(name).unwrap_or("?").to_owned()
    }

    /// A function's name, a member's with its class.
    pub(super) fn function_name(&self, id: FuncId) -> String {
        self.mir.function(id).map_or_else(
            || "?".to_owned(),
            |function| crate::emitter::call_attribution::function_name(self.mir, function),
        )
    }

    /// The name of a body: a closure's with the function it is written in.
    pub(super) fn body_name(&self, owner: BodyOwner) -> String {
        match owner {
            BodyOwner::Function(id) => self.function_name(id),
            BodyOwner::Closure(id) => {
                let name = self
                    .mir
                    .closure(id)
                    .and_then(|closure| closure.name)
                    .map_or_else(|| "closure".to_owned(), |name| self.symbol(name));
                self.emitted_function(owner).map_or_else(
                    || format!("{name}#{}", id.0),
                    |function| format!("{name}#{} in {}", id.0, self.function_name(function.id)),
                )
            }
        }
    }

    /// The name of a slot and what it belongs to.
    pub(super) fn name(&self, slot: Slot) -> (String, String) {
        match slot {
            Slot::Local(owner, local) => (
                self.mir
                    .body(owner)
                    .and_then(|body| body.local_decl(local))
                    .map_or_else(|| "?".to_owned(), |decl| self.local_name(decl.kind)),
                self.body_name(owner),
            ),
            Slot::Return(owner) => ("<result>".to_owned(), self.body_name(owner)),
            Slot::Field(record, field) => (self.symbol(field), self.symbol(record)),
            Slot::Global(global) => (
                self.mir
                    .global(global)
                    .map_or_else(|| "?".to_owned(), |found| self.symbol(found.name)),
                "<module>".to_owned(),
            ),
        }
    }

    /// The name of a local, `_` for one the source does not name.
    fn local_name(&self, kind: LocalKind) -> String {
        match kind {
            LocalKind::Param { symbol: Some(name) } | LocalKind::UserBinding(name) => {
                self.symbol(name)
            }
            LocalKind::Param { symbol: None } | LocalKind::Temp => "_".to_owned(),
        }
    }

    /// Where a slot is declared.
    pub(super) fn span(&self, slot: Slot) -> Option<Span> {
        match slot {
            Slot::Local(owner, local) => Some(self.mir.body(owner)?.local_decl(local)?.span),
            Slot::Return(owner) => self.mir.body(owner).and_then(body_span),
            Slot::Field(record, field) => {
                self.declared_field(record, field).map(|found| found.span)
            }
            Slot::Global(global) => {
                let name = self.mir.global(global)?.name;
                self.declared_global(name).map(|found| found.span)
            }
        }
    }

    /// The declaration of the module variable `name`.
    fn declared_global(&self, name: Symbol) -> Option<&'run smelt_hir::MutableGlobalItem> {
        self.krate.items.iter().find_map(|item| match item {
            Item::MutableGlobal(found) => (found.name == name).then_some(found),
            Item::Function(_)
            | Item::Class(_)
            | Item::Interface(_)
            | Item::TypeAlias(_)
            | Item::Const(_) => None,
        })
    }

    /// Where the class or interface `record` is declared.
    fn declaration_of(&self, record: Symbol) -> Option<Span> {
        self.krate.items.iter().find_map(|item| match item {
            Item::Class(class) => (class.name == record).then_some(class.span),
            Item::Interface(interface) => (interface.name == record).then_some(interface.span),
            Item::Function(_) | Item::TypeAlias(_) | Item::Const(_) | Item::MutableGlobal(_) => {
                None
            }
        })
    }

    /// Whether a field of a class is one the class takes from a standard class
    /// it extends: it is placed at the class, having no declaration of its own.
    pub(super) fn is_inherited(&self, slot: Slot) -> bool {
        let Slot::Field(record, _) = slot else {
            return false;
        };
        crate::classes::find_class(self.mir, record).is_some()
            && self
                .span(slot)
                .zip(self.declaration_of(record))
                .is_some_and(|(own, class)| own.start < own.end && own == class)
    }

    /// The type alias whose object type became the interface `record`, which
    /// has no declaration of its own.
    fn alias_of(&self, record: Symbol) -> Option<Span> {
        self.krate.items.iter().find_map(|item| match item {
            Item::TypeAlias(alias) => (alias.name == record).then_some(alias.span),
            Item::Function(_)
            | Item::Class(_)
            | Item::Interface(_)
            | Item::Const(_)
            | Item::MutableGlobal(_) => None,
        })
    }

    /// Whether `ty` is a class or an interface of the program.
    pub(super) fn is_record(&self, ty: TypeId) -> bool {
        matches!(self.mir.types.get(ty), Some(Type::Class { name, .. })
            if crate::classes::find_class(self.mir, *name).is_some()
                || self.mir.interfaces.iter().any(|interface| interface.name == *name))
    }

    /// Where the class or interface a value of type `ty` is of is declared.
    pub(super) fn record_span(&self, ty: TypeId) -> Option<Span> {
        let Type::Class { name, .. } = self.mir.types.get(ty)? else {
            return None;
        };
        self.declaration_of(*name)
    }

    /// The declaration of the record a field was synthesized for, such as the
    /// call signature of a callable interface: the field has no place of its own.
    pub(super) fn synthesized_in(&self, slot: Slot) -> Option<Span> {
        let Slot::Field(record, _) = slot else {
            return None;
        };
        let declared = self
            .declaration_of(record)
            .filter(|span| span.start < span.end)
            .or_else(|| self.alias_of(record))?;
        let own = self.span(slot)?;
        let inside = own.start < own.end
            && own.file == declared.file
            && declared.start <= own.start
            && own.end <= declared.end;
        (!inside).then_some(declared)
    }

    /// The declaration of the field `field` of `record`.
    fn declared_field(&self, record: Symbol, field: Symbol) -> Option<&'run smelt_hir::Field> {
        let declared = |fields: &'run [smelt_hir::Field]| {
            fields.iter().find(|candidate| candidate.name == field)
        };
        self.krate.items.iter().find_map(|item| match item {
            Item::Class(class) if class.name == record => declared(&class.fields),
            Item::Interface(interface) if interface.name == record => declared(&interface.fields),
            Item::Class(_)
            | Item::Interface(_)
            | Item::Function(_)
            | Item::TypeAlias(_)
            | Item::Const(_)
            | Item::MutableGlobal(_) => None,
        })
    }

    /// The type of `slot` in the HIR the frontend chose, where HIR has it.
    pub(super) fn hir(&self, slot: Slot) -> Option<String> {
        Some(smelt_hir::type_display(self.krate, self.hir_ty(slot)?))
    }

    /// The type of `slot` in HIR.
    fn hir_ty(&self, slot: Slot) -> Option<TypeId> {
        Some(match slot {
            Slot::Local(BodyOwner::Function(id), local) => {
                let function = self.mir.function(id)?;
                let body = self
                    .krate
                    .bodies
                    .get(usize::try_from(hir_body(function.origin).0).ok()?)?;
                let found = body.locals.get(local.index())?;
                // MIR adds its temporaries after the body's own locals.
                (Some(found.span) == self.span(slot)).then_some(found.ty)?
            }
            Slot::Return(BodyOwner::Function(id)) => {
                self.declared(self.mir.function(id)?)?.return_ty
            }
            Slot::Field(record, field) => self.declared_field(record, field)?.ty,
            Slot::Global(global) => {
                let name = self.mir.global(global)?.name;
                self.declared_global(name)?.ty
            }
            Slot::Local(BodyOwner::Closure(_), _) | Slot::Return(BodyOwner::Closure(_)) => {
                return None;
            }
        })
    }
}

/// Whether a HIR type mentions a dynamic value.
fn mentions_dynamic(krate: &Crate, ty: TypeId, depth: usize) -> bool {
    /// Interned types are trees; the bound only guards a malformed table.
    const MAX_DEPTH: usize = 64;
    depth > MAX_DEPTH
        || krate.types.get(ty).is_none_or(|found| {
            matches!(found, Type::Unknown | Type::PyValue)
                || found
                    .children()
                    .any(|child| mentions_dynamic(krate, child, depth.saturating_add(1)))
        })
}

/// The HIR body a function was lowered from.
const fn hir_body(origin: HirOrigin) -> BodyId {
    match origin {
        HirOrigin::Body(body)
        | HirOrigin::ClassConstructor { body, .. }
        | HirOrigin::ClassMethod { body, .. }
        | HirOrigin::ClassStaticMethod { body, .. } => body,
    }
}

/// The span of a body: its entry block's.
pub(super) fn body_span(body: MirBody<'_>) -> Option<Span> {
    body.blocks
        .iter()
        .find(|block| block.id == body.entry)
        .or_else(|| body.blocks.first())
        .map(|block| block.span)
}

/// The first erased part of `ty` in `scope`, outermost first.
fn erased_part(
    emitter: &FunctionEmitter<'_>,
    scope: &TypeSubstitution<'_>,
    ty: TypeId,
) -> Option<Loss> {
    each_erased_part(emitter, scope, ty, 0, &mut ControlFlow::Break).break_value()
}

/// Give `found` the erased parts of `ty` in `scope`, outermost first, until it
/// stops.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "every type without a rule of its own is searched through its children"
)]
fn each_erased_part<Stop>(
    emitter: &FunctionEmitter<'_>,
    scope: &TypeSubstitution<'_>,
    ty: TypeId,
    depth: usize,
    found: &mut dyn FnMut(Loss) -> ControlFlow<Stop>,
) -> ControlFlow<Stop> {
    /// Interned types are trees; the bound only guards a malformed table.
    const MAX_DEPTH: usize = 64;
    if depth > MAX_DEPTH {
        return ControlFlow::Continue(());
    }
    let mir = emitter.mir;
    match emitter.erased_at(ty, scope) {
        Err(_) => return found(Loss::Unrendered(ty)),
        Ok(Some(erased)) => {
            return match erased {
                Erased::Unknown => found(Loss::Opaque),
                Erased::Parameter(name) => found(Loss::Parameter(name)),
                Erased::Class(name) => found(Loss::Class(name)),
                Erased::Never => found(Loss::Never),
                Erased::TypeLevel => found(Loss::TypeLevel),
                Erased::Union(_) => each_erased_arm(emitter, scope, ty, depth, found),
            };
        }
        Ok(None) => {}
    }
    let Some(spelled) = mir.types.get(ty) else {
        return ControlFlow::Continue(());
    };
    let children: Vec<TypeId> = match spelled {
        Type::PyValue => return found(Loss::Opaque),
        Type::Function(function)
            if emitter.is_erased_unknown_rest_function(function) && !function.may_throw =>
        {
            return found(Loss::Callable(ty));
        }
        // An argument the emitted class does not declare is not spelled.
        Type::Class { name, args } => emitter
            .context
            .type_param_elision()
            .retain_carried(*name, args.clone())
            .into_iter()
            .collect(),
        other => other.children().collect(),
    };
    for child in children {
        each_erased_part(emitter, scope, child, depth.saturating_add(1), found)?;
    }
    ControlFlow::Continue(())
}

/// Why the union `ty` has no enum: those of its arms that are erased by
/// themselves, else the union.
fn each_erased_arm<Stop>(
    emitter: &FunctionEmitter<'_>,
    scope: &TypeSubstitution<'_>,
    ty: TypeId,
    depth: usize,
    found: &mut dyn FnMut(Loss) -> ControlFlow<Stop>,
) -> ControlFlow<Stop> {
    let mut by_an_arm = false;
    if let Some(Type::Union(arms)) = emitter.mir.types.get(ty) {
        for arm in arms {
            each_erased_part(emitter, scope, *arm, depth.saturating_add(1), &mut |loss| {
                by_an_arm = true;
                found(loss)
            })?;
        }
    }
    if by_an_arm {
        ControlFlow::Continue(())
    } else {
        found(Loss::Union(ty))
    }
}
