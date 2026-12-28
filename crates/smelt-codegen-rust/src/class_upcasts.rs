//! Subclass instances that reach a slot of an ancestor class.
//!
//! A value class is a plain Rust struct, so a `B` stored in a slot declared
//! `A` is converted to an `A`: the fields only `B` has are dropped, and
//! narrowing the slot back to `B` invents them. In the source language the
//! slot holds the `B` itself. A reference hierarchy keeps it
//! (`crate::class_polymorphism`), so [`lossy_upcasts`] names the subclasses
//! that need that representation: the ones a value flow hands to an ancestor
//! that lacks one of their fields. A hierarchy no such flow crosses stays by
//! value.
//!
//! A method only the subclass has is lost the same way, but typed code can not
//! name it through the ancestor. Code that reads a value of no static type can
//! (`(value: any) => !!value.extra`), so such a flow counts where the ancestor's
//! instances reach one (`crate::absent_properties::erased_records`). An
//! overridden method needs no flow: any override lifts its class
//! (`classify::collect_override_triggers`).
//!
//! # What a flow is
//!
//! A flow is a pair of types, a value's and its slot's, and [`Upcasts::flow`]
//! walks the two side by side: through optionals, containers, union arms,
//! function signatures (parameters backwards), type arguments and the fields
//! of records, against a dictionary of them too. The pairs come from every MIR position that names a slot
//! (assignments, literals, stores, arguments, answers, returns, captures,
//! yields), and from every operation that names none ([`Body::operation`]): a
//! value reaches the containers and callbacks beside it (`items.push(b)`) and
//! the operation's own answer (`o ?? b`).
//!
//! `classify::for_each_operand_flow` is not that list. It hands out a
//! method's receiver as an argument, which no other reader of it minds, and
//! leaves out the operations, a call's answer and what type parameters are.
//!
//! A type parameter is what the use says it is: a call states its callee's
//! arguments and a value's type states its class's ([`Scope`]).
//!
//! A receiver is not a flow: an inherited method is emitted again for the
//! subclass (`b.area()` runs on a `B`). What the method does with `this`
//! is one, for each subclass that inherits it: `registry.push(this)`.
#![expect(
    clippy::redundant_pub_crate,
    reason = "the pass is read by the class classifier"
)]

use std::collections::{HashMap, HashSet};

use smelt_hir::{FunctionType, PyValueOp, Symbol, Type, TypeId};
use smelt_mir::{
    BasicBlock, Callee, FuncId, HirOrigin, LocalDecl, LocalId, Mir, MirFunction, Operand, Place,
    Rvalue, Statement, Terminator,
};

use crate::classify::strip_optionals;
use crate::place_types::{self, element_ty};
use crate::structural_views::Subclasses;

/// How deep [`Upcasts::flow`] follows types that mention a type parameter. A
/// pair without one is walked once, however deep it is; a class whose
/// arguments grow at each level (`Tree<T>` holding a `Tree<T[]>`) never
/// repeats a pair.
const SCOPED_DEPTH: u8 = 8;

/// The records a program stores at a slot of another record type.
#[derive(Default)]
pub(crate) struct Stored {
    /// Each `(subclass, ancestor)` where an instance of the subclass reaches a
    /// slot of the ancestor.
    pub(crate) upcasts: HashSet<(Symbol, Symbol)>,
    /// Each `(record, slot)` where the slot's type is no ancestor of the
    /// record's: a class at an interface it conforms to.
    pub(crate) conforming: HashSet<(Symbol, Symbol)>,
}

/// The subclasses of `mir` that reach a slot of an ancestor lacking one of
/// their fields, or a method that slot's reader may look for (see the module
/// docs).
pub(crate) fn lossy_upcasts(mir: &Mir) -> HashSet<Symbol> {
    let upcasts = stored(mir).upcasts;
    let (mut lossy, others): (HashSet<_>, HashSet<_>) = upcasts
        .into_iter()
        .partition(|(sub, ancestor)| has_a_field_beyond(mir, *sub, *ancestor));
    let with_methods: Vec<_> = others
        .into_iter()
        .filter(|(sub, ancestor)| has_a_method_beyond(mir, *sub, *ancestor))
        .collect();
    if !with_methods.is_empty() {
        let erased = crate::absent_properties::erased_records(mir);
        lossy.extend(
            with_methods
                .into_iter()
                .filter(|(_, ancestor)| erased.contains(ancestor)),
        );
    }
    lossy.into_iter().map(|(sub, _)| sub).collect()
}

/// What `mir` stores at a slot of another record type; nothing when no class
/// has a base, which leaves no instance to mistake for its base's.
pub(crate) fn stored(mir: &Mir) -> Stored {
    if mir.classes.iter().all(|class| class.base.is_none()) {
        return Stored::default();
    }
    let mut upcasts = Upcasts::new(mir);
    for function in &mir.functions {
        let receiver = receiver_of(mir, function);
        Body {
            locals: &function.locals,
            return_ty: function.return_ty,
            receiver,
            constructs: matches!(function.origin, HirOrigin::ClassConstructor { .. }),
        }
        .scan(&function.blocks, &mut upcasts);
    }
    for closure in &mir.closures {
        Body {
            locals: &closure.locals,
            return_ty: closure.return_ty,
            receiver: None,
            constructs: false,
        }
        .scan(&closure.blocks, &mut upcasts);
    }
    upcasts.found
}

/// The classes below `class` whose instances have its fields and no other, each
/// with its type: held by value, one becomes a `class` and loses nothing.
pub(crate) fn plain_values_below(mir: &Mir, class: Symbol) -> Vec<(Symbol, TypeId)> {
    mir.classes
        .iter()
        .filter(|below| below.name != class && below.type_params.is_empty())
        .filter(|below| mir.class_mro(below.name).contains(&class))
        .filter(|below| !has_a_field_beyond(mir, below.name, class))
        .filter_map(|below| {
            let held = crate::classes::class_self_type(mir, below.name)?;
            Some((below.name, held))
        })
        .collect()
}

/// Whether instances of `sub` store a field instances of `ancestor` do not. An
/// ancestor the program does not declare (`Error`) has no struct: its slots
/// take the erased value.
fn has_a_field_beyond(mir: &Mir, sub: Symbol, ancestor: Symbol) -> bool {
    if !mir.has_class(ancestor) {
        return false;
    }
    let fields = |name| {
        mir.class_named(name).map_or_default(|class| {
            crate::classes::effective_class_fields(mir, class)
                .into_iter()
                .map(|field| field.name)
                .collect::<HashSet<Symbol>>()
        })
    };
    !fields(sub).is_subset(&fields(ancestor))
}

/// Whether instances of `sub` answer a method instances of `ancestor` do not.
/// An ancestor the program does not declare takes the erased value, as in
/// [`has_a_field_beyond`].
fn has_a_method_beyond(mir: &Mir, sub: Symbol, ancestor: Symbol) -> bool {
    let methods = mir
        .class_mro(sub)
        .into_iter()
        .filter_map(|name| mir.class_named(name))
        .flat_map(|class| &class.methods);
    mir.has_class(ancestor)
        && methods
            .filter_map(|id| mir.functions.get(usize::try_from(id.0).ok()?))
            .any(|function| match function.origin {
                HirOrigin::ClassMethod { method, .. } => {
                    !crate::classify::class_chain_declares_method(mir, ancestor, method)
                }
                HirOrigin::Body(_)
                | HirOrigin::ClassConstructor { .. }
                | HirOrigin::ClassStaticMethod { .. } => false,
            })
}

/// The local holding `this` in a method or constructor, with its class.
fn receiver_of(mir: &Mir, function: &MirFunction) -> Option<(LocalId, Symbol)> {
    match function.origin {
        HirOrigin::ClassMethod { class, .. } => {
            function.params.first().map(|local| (*local, class))
        }
        HirOrigin::ClassConstructor { class, .. } => {
            crate::classify::constructor_instance_local(mir, function, class)
                .map(|local| (local, class))
        }
        HirOrigin::Body(_) | HirOrigin::ClassStaticMethod { .. } => None,
    }
}

/// What a declaration's type parameters are where it is used.
struct Scope<'a>(HashMap<Symbol, Scoped<'a>>);

/// A type, and what the type parameters it spells are.
#[derive(Clone, Copy)]
struct Scoped<'a> {
    /// The type.
    ty: TypeId,
    /// Its declaration's parameters; `None` when `ty` is spelled in the body
    /// that holds the value.
    scope: Option<&'a Scope<'a>>,
}

impl Scoped<'_> {
    /// `ty` as the body spells it.
    const fn plain(ty: TypeId) -> Self {
        Self { ty, scope: None }
    }

    /// The part `ty` of this type.
    const fn part(self, ty: TypeId) -> Self {
        Self {
            ty,
            scope: self.scope,
        }
    }

    /// This type without its optional layers, and with a type parameter
    /// replaced by what it is here.
    fn resolved(self, mir: &Mir) -> Self {
        let mut current = self;
        loop {
            current = match mir.types.get(current.ty) {
                Some(Type::Optional(inner, _)) => current.part(*inner),
                Some(Type::TypeParam { name }) => {
                    match current.scope.and_then(|scope| scope.0.get(name)) {
                        Some(argument) => *argument,
                        None => return current,
                    }
                }
                _ => return current,
            };
        }
    }
}

/// The function values of a call: what it takes and what it answers.
struct Signature<'a> {
    /// The parameters' types.
    params: Vec<Scoped<'a>>,
    /// The answer's type.
    result: Scoped<'a>,
}

/// The upcasts found so far.
struct Upcasts<'mir> {
    /// The program.
    mir: &'mir Mir,
    /// Its classes by base.
    subclasses: Subclasses<'mir>,
    /// The bound of each type parameter that has one. A parameter's symbol
    /// says which declaration it belongs to.
    bounds: HashMap<Symbol, TypeId>,
    /// The pairs of record types a flow hands an instance across.
    found: Stored,
    /// The pairs of types already walked.
    walked: HashSet<(TypeId, TypeId)>,
}

impl<'mir> Upcasts<'mir> {
    /// No upcasts yet.
    fn new(mir: &'mir Mir) -> Self {
        let functions = mir.functions.iter().map(|function| &function.type_params);
        let bounds = functions
            .chain(mir.classes.iter().map(|class| &class.type_params))
            .flatten()
            .filter_map(|param| Some((param.name, param.constraint?)))
            .collect();
        Self {
            mir,
            subclasses: Subclasses::of(mir),
            bounds,
            found: Stored::default(),
            walked: HashSet::new(),
        }
    }

    /// A value of type `source` reaches a slot of type `slot`.
    fn flow(&mut self, source: Scoped<'_>, slot: Scoped<'_>, depth: u8) {
        let (from, to) = (source.resolved(self.mir), slot.resolved(self.mir));
        let mut deeper = depth;
        if from.scope.is_none() && to.scope.is_none() {
            if from.ty == to.ty || !self.walked.insert((from.ty, to.ty)) {
                return;
            }
        } else if depth >= SCOPED_DEPTH {
            return;
        } else {
            deeper = depth.saturating_add(1);
        }
        let mir = self.mir;
        let types = &mir.types;
        match (types.get(from.ty), types.get(to.ty)) {
            (Some(Type::Union(arms)), _) => {
                for arm in arms {
                    self.flow(from.part(*arm), slot, deeper);
                }
            }
            (_, Some(Type::Union(arms))) => {
                let slots: Vec<Scoped<'_>> = arms.iter().map(|arm| to.part(*arm)).collect();
                self.flow_into_an_arm(from, &slots, deeper);
            }
            (Some(Type::TypeParam { name }), Some(Type::Class { name: ancestor, .. })) => {
                self.bounded_flow(*name, *ancestor);
            }
            (Some(Type::Class { name, args }), Some(Type::Class { name: wanted, .. })) => {
                let held: Vec<Scoped<'_>> = args.iter().map(|arg| from.part(*arg)).collect();
                self.record_flow((*name, &held), (*wanted, to), deeper);
            }
            // A record and a dictionary of its properties are one object: a
            // record literal reaches its slot as `Dict<String, B>`.
            (Some(Type::Dict(_, value)), Some(Type::Class { name: wanted, .. })) => {
                let scope = self.scope_of(to);
                for (_, ty) in self.fields(*wanted) {
                    let member_slot = Scoped {
                        ty,
                        scope: Some(&scope),
                    };
                    self.flow(from.part(*value), member_slot, deeper);
                }
            }
            (Some(Type::Class { name, .. }), Some(Type::Dict(_, value))) => {
                let scope = self.scope_of(from);
                for (_, ty) in self.fields(*name) {
                    let member = Scoped {
                        ty,
                        scope: Some(&scope),
                    };
                    self.flow(member, to.part(*value), deeper);
                }
            }
            (Some(Type::Function(from_fn)), Some(Type::Function(to_fn))) => {
                let (held, wanted) = (signature(from, from_fn), signature(to, to_fn));
                self.signature_flow(&held, &wanted, deeper);
            }
            (Some(held), Some(wanted)) if same_container(held, wanted) => {
                for (part, part_slot) in held.children().zip(wanted.children()) {
                    self.flow(from.part(part), to.part(part_slot), deeper);
                }
            }
            _ => {}
        }
    }

    /// A value of type `source` reaches a union slot: the arm of its own type
    /// when there is one, else any arm that can hold it.
    fn flow_into_an_arm(&mut self, source: Scoped<'_>, arms: &[Scoped<'_>], depth: u8) {
        if arms
            .iter()
            .any(|arm| arm.resolved(self.mir).ty == source.ty)
        {
            return;
        }
        for arm in arms {
            self.flow(source, *arm, depth);
        }
    }

    /// A function value reaches a slot for one: the slot's callers hand their
    /// arguments to its parameters, and its answers to the callers.
    fn signature_flow(&mut self, held: &Signature<'_>, slot: &Signature<'_>, depth: u8) {
        for (param, argument) in held.params.iter().zip(&slot.params) {
            self.flow(*argument, *param, depth);
        }
        self.flow(held.result, slot.result, depth);
    }

    /// A value of the type parameter `param` reaches a slot of `ancestor`: an
    /// instance of its bound, or of any class below it.
    fn bounded_flow(&mut self, param: Symbol, ancestor: Symbol) {
        let Some(bound) = self.bounds.get(&param) else {
            return;
        };
        if let Some(Type::Class { name, .. }) = self.mir.types.get(*bound) {
            self.any_below(*name, ancestor);
        }
    }

    /// A value declared `class`, which may be an instance of any class below
    /// it, reaches a slot of `ancestor`.
    fn any_below(&mut self, class: Symbol, ancestor: Symbol) {
        if !self.mir.class_derives_from(class, ancestor) {
            return;
        }
        let below = self.subclasses.descendants(class);
        self.found
            .upcasts
            .extend(below.into_iter().map(|sub| (sub, ancestor)));
        if class != ancestor {
            self.found.upcasts.insert((class, ancestor));
        }
    }

    /// An instance of the record type `name` at `args` reaches a slot of the
    /// record type `wanted`, whose type is `slot`.
    fn record_flow(
        &mut self,
        (name, args): (Symbol, &[Scoped<'_>]),
        (wanted, slot): (Symbol, Scoped<'_>),
        depth: u8,
    ) {
        if name == wanted {
            if let Some(Type::Class { args: slots, .. }) = self.mir.types.get(slot.ty) {
                for (arg, arg_slot) in args.iter().zip(slots) {
                    self.flow(*arg, slot.part(*arg_slot), depth);
                }
            }
            return;
        }
        let scope = self.record_scope(name, args);
        if !self.mir.class_derives_from(name, wanted) {
            self.found.conforming.insert((name, wanted));
            self.fieldwise_flow((name, &scope), (wanted, slot), depth);
            return;
        }
        self.found.upcasts.insert((name, wanted));
        // The same instance at its base's type arguments.
        if let Some(class) = self.mir.class_named(name)
            && let Some(base) = class.base
        {
            let base_args: Vec<Scoped<'_>> = class
                .base_args
                .iter()
                .map(|ty| Scoped {
                    ty: *ty,
                    scope: Some(&scope),
                })
                .collect();
            self.record_flow((base, &base_args), (wanted, slot), depth);
        }
    }

    /// A record reaches a slot of an unrelated record type, which takes its
    /// members one by one.
    fn fieldwise_flow(
        &mut self,
        (name, scope): (Symbol, &Scope<'_>),
        (wanted, slot): (Symbol, Scoped<'_>),
        depth: u8,
    ) {
        let slot_scope = self.scope_of(slot);
        for (field, slot_ty) in self.fields(wanted) {
            let member_slot = Scoped {
                ty: slot_ty,
                scope: Some(&slot_scope),
            };
            if let Some(ty) = crate::classify::record_field_type(self.mir, name, field) {
                let member = Scoped {
                    ty,
                    scope: Some(scope),
                };
                self.flow(member, member_slot, depth);
            } else if let Some(Type::Function(expected)) =
                self.mir.types.get(member_slot.resolved(self.mir).ty)
                && let Some(method) = self.method(name, field)
            {
                let held = method_signature(method, scope);
                self.signature_flow(&held, &signature(member_slot, expected), depth);
            }
        }
    }

    /// The fields of the record type `name`, inherited ones included.
    fn fields(&self, name: Symbol) -> Vec<(Symbol, TypeId)> {
        let fields = if let Some(class) = self.mir.class_named(name) {
            crate::classes::effective_class_fields(self.mir, class)
        } else if let Some(shape) = self.mir.interface_named(name) {
            crate::classes::effective_interface_fields(self.mir, shape)
        } else {
            Vec::new()
        };
        fields
            .into_iter()
            .map(|field| (field.name, field.ty))
            .collect()
    }

    /// The method `name` of the class `class`, its own or inherited.
    fn method(&self, class: Symbol, name: Symbol) -> Option<&'mir MirFunction> {
        self.mir
            .class_mro(class)
            .into_iter()
            .filter_map(|level| self.mir.class_named(level))
            .flat_map(|level| &level.methods)
            .filter_map(|id| self.mir.function(*id))
            .find(|function| {
                matches!(function.origin, HirOrigin::ClassMethod { method, .. } if method == name)
            })
    }

    /// The type parameters of the record type `name` at `args`.
    fn record_scope<'a>(&self, name: Symbol, args: &[Scoped<'a>]) -> Scope<'a> {
        let params = self
            .mir
            .class_named(name)
            .map(|class| &class.type_params)
            .or_else(|| {
                self.mir
                    .interface_named(name)
                    .map(|shape| &shape.type_params)
            });
        Scope(
            params
                .into_iter()
                .flatten()
                .map(|param| param.name)
                .zip(args.iter().copied())
                .collect(),
        )
    }

    /// The type parameters of `declaring`, a class at or above the class
    /// `instance` whose own parameters are `at`: what each is for the instance.
    fn declaring_scope<'a>(
        &self,
        instance: Symbol,
        declaring: Symbol,
        at: &'a Scope<'a>,
    ) -> Scope<'a> {
        if instance == declaring {
            return Scope(at.0.clone());
        }
        Scope(
            crate::classes::inherited_type_substitution(self.mir, instance, declaring)
                .into_iter()
                .map(|(param, ty)| {
                    (
                        param,
                        Scoped {
                            ty,
                            scope: Some(at),
                        },
                    )
                })
                .collect(),
        )
    }

    /// The type parameters of the record type `ty` is, at its arguments.
    fn scope_of<'a>(&self, ty: Scoped<'a>) -> Scope<'a> {
        let record = ty.resolved(self.mir);
        let Some(Type::Class { name, args }) = self.mir.types.get(record.ty) else {
            return Scope(HashMap::new());
        };
        let given: Vec<Scoped<'a>> = args.iter().map(|arg| record.part(*arg)).collect();
        self.record_scope(*name, &given)
    }

    /// `holder` and the types of the values it holds, at any depth. A function
    /// holds none of its parameters: `callback` picks which side counts.
    fn held(&self, holder: TypeId, callback: CallbackSide, held: &mut Vec<TypeId>) {
        let ty = strip_optionals(self.mir, holder);
        if held.contains(&ty) {
            return;
        }
        held.push(ty);
        match self.mir.types.get(ty) {
            Some(Type::Function(function)) => match callback {
                CallbackSide::Answers => self.held(function.return_ty, callback, held),
                CallbackSide::Parameters => {
                    for param in &function.params {
                        self.held(*param, callback, held);
                    }
                }
                CallbackSide::Neither => {}
            },
            Some(kind) => {
                for child in kind.children() {
                    self.held(child, callback, held);
                }
            }
            None => {}
        }
    }
}

/// Which side of a function type [`Upcasts::held`] looks into.
#[derive(Clone, Copy)]
enum CallbackSide {
    /// What calling it answers.
    Answers,
    /// What calling it takes.
    Parameters,
    /// Neither.
    Neither,
}

/// Whether two types are the same container, whose parts correspond.
fn same_container(held: &Type, wanted: &Type) -> bool {
    std::mem::discriminant(held) == std::mem::discriminant(wanted)
        && held.children().count() == wanted.children().count()
}

/// The signature of the function type `function`, which `ty` is.
fn signature<'a>(ty: Scoped<'a>, function: &FunctionType) -> Signature<'a> {
    Signature {
        params: function
            .params
            .iter()
            .map(|param| ty.part(*param))
            .collect(),
        result: ty.part(function.return_ty),
    }
}

/// The signature callers of a method of an instance at `scope` see: without
/// the receiver.
fn method_signature<'a>(method: &MirFunction, scope: &'a Scope<'a>) -> Signature<'a> {
    let scoped = |ty| Scoped {
        ty,
        scope: Some(scope),
    };
    Signature {
        params: local_types(&method.locals, method.params.get(1..).unwrap_or_default())
            .map(scoped)
            .collect(),
        result: scoped(method.return_ty),
    }
}

/// The declared types of `wanted`.
fn local_types<'a>(
    locals: &'a [LocalDecl],
    wanted: &'a [LocalId],
) -> impl Iterator<Item = TypeId> + 'a {
    wanted
        .iter()
        .filter_map(|local| crate::classify::declared_local_type(locals, *local))
}

/// One function's or closure's body.
struct Body<'a> {
    /// Its locals.
    locals: &'a [LocalDecl],
    /// What it returns.
    return_ty: TypeId,
    /// The local holding `this`, with the class that declares the body.
    receiver: Option<(LocalId, Symbol)>,
    /// Whether it is a constructor, whose return is no flow of `this`: the
    /// object it answers is of the class it constructs.
    constructs: bool,
}

impl Body<'_> {
    /// Hand every flow of this body to `upcasts`.
    fn scan(&self, blocks: &[BasicBlock], upcasts: &mut Upcasts<'_>) {
        for block in blocks {
            for statement in &block.statements {
                self.statement(statement, upcasts);
            }
            if let Some(terminator) = &block.terminator {
                self.terminator(terminator, upcasts);
            }
        }
    }

    /// `operand` reaches a slot of type `slot`.
    fn hand(&self, operand: &Operand, slot: Scoped<'_>, upcasts: &mut Upcasts<'_>) {
        if let Some((this, class)) = self.receiver
            && operand.local() == Some(this)
            && let Some(Type::Class { name, .. }) =
                upcasts.mir.types.get(slot.resolved(upcasts.mir).ty)
            && !(self.constructs && *name == class)
        {
            upcasts.any_below(class, *name);
        }
        if let Some(source) = self.operand_ty(operand, upcasts.mir) {
            upcasts.flow(Scoped::plain(source), slot, 0);
        }
    }

    /// The type of the slot `operand` reads.
    fn operand_ty(&self, operand: &Operand, mir: &Mir) -> Option<TypeId> {
        place_types::operand_ty(mir, self.locals, operand)
    }

    /// The declared type of `local`, without its optional layers.
    fn local_ty(&self, local: LocalId, mir: &Mir) -> Option<TypeId> {
        place_types::local_ty(mir, self.locals, local)
    }

    /// The type of the slot `place` names.
    fn place_ty(&self, place: &Place, mir: &Mir) -> Option<TypeId> {
        place_types::place_ty(mir, self.locals, place)
    }

    /// The type of the record whose field `place` names, which says what the
    /// field's type parameters are.
    fn owner_ty(&self, place: &Place, mir: &Mir) -> Option<TypeId> {
        place_types::owner_ty(mir, self.locals, place)
    }

    /// The flows of one statement.
    fn statement(&self, statement: &Statement, upcasts: &mut Upcasts<'_>) {
        let mir = upcasts.mir;
        match statement {
            Statement::Assign { dest, value } => {
                if let Some(dest_ty) = self.local_ty(*dest, mir) {
                    self.value(value, dest_ty, upcasts);
                }
            }
            Statement::AssignPlace { place, value } => {
                let Some(slot) = self.place_ty(place, mir) else {
                    return;
                };
                if let Rvalue::Use(operand) = value {
                    let owner = self.owner_ty(place, mir);
                    let scope = owner.map(|ty| upcasts.scope_of(Scoped::plain(ty)));
                    let field_slot = Scoped {
                        ty: slot,
                        scope: scope.as_ref(),
                    };
                    self.hand(operand, field_slot, upcasts);
                } else {
                    self.value(value, slot, upcasts);
                }
            }
            Statement::DictEntryUpdate {
                base,
                default,
                value,
                ..
            } => {
                let element = self.local_ty(*base, mir).and_then(|ty| element_ty(mir, ty));
                if let Some(slot) = element {
                    self.hand(default, Scoped::plain(slot), upcasts);
                    self.value(value, slot, upcasts);
                }
            }
            Statement::StorageLive(_) => {}
        }
    }

    /// The flows of evaluating `value` into a slot of type `dest`.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every other rvalue is an operation, whose operands say what they are"
    )]
    fn value(&self, value: &Rvalue, dest: TypeId, upcasts: &mut Upcasts<'_>) {
        let mir = upcasts.mir;
        let slot = Scoped::plain(dest);
        match value {
            Rvalue::Use(operand) => self.hand(operand, slot, upcasts),
            Rvalue::BoundValue { .. } => {
                for (held, bound) in crate::bound_traits::upcast_flows(mir, value) {
                    upcasts.flow(Scoped::plain(held), Scoped::plain(bound), 0);
                }
            }
            Rvalue::List(items) | Rvalue::Set(items) | Rvalue::Tuple(items) => {
                self.sequence(items, dest, upcasts);
            }
            Rvalue::Dict(entries) => self.entries(entries, dest, upcasts),
            Rvalue::PySorted { .. }
            | Rvalue::PyListSort { .. }
            | Rvalue::PyExtremum { .. }
            | Rvalue::PyValueCall {
                op: PyValueOp::Lt | PyValueOp::Lte | PyValueOp::Gt | PyValueOp::Gte,
                ..
            } => {
                for (held, operand) in crate::emitter::python_operators::operand_flows(mir) {
                    upcasts.flow(Scoped::plain(held), Scoped::plain(operand), 0);
                }
                self.operation(value, dest, upcasts);
            }
            Rvalue::Struct { class, fields } => {
                let scope = upcasts.scope_of(slot);
                for (field, operand) in fields {
                    if let Some(ty) = crate::classify::record_field_type(mir, *class, *field) {
                        let field_slot = Scoped {
                            ty,
                            scope: Some(&scope),
                        };
                        self.hand(operand, field_slot, upcasts);
                    }
                }
            }
            Rvalue::Closure { id, captures } => self.closure(*id, (captures, dest), upcasts),
            Rvalue::GlobalGet { global } => {
                if let Some(held) = mir.global(*global) {
                    upcasts.flow(Scoped::plain(held.ty), slot, 0);
                }
            }
            Rvalue::GlobalSet {
                global,
                value: stored,
            } => {
                if let Some(held) = mir.global(*global) {
                    self.hand(stored, Scoped::plain(held.ty), upcasts);
                }
            }
            Rvalue::GeneratorYield {
                value: yielded,
                delegate,
                ..
            } => self.yielded(yielded, delegate.as_ref(), upcasts),
            Rvalue::UnionMethod {
                receiver,
                method,
                args,
                ..
            } => {
                if let Some(ty) = self.operand_ty(receiver, mir) {
                    self.method_call((ty, *method), args, dest, upcasts);
                }
            }
            Rvalue::BoundMethod {
                receiver,
                bound,
                method,
                args,
                ..
            } => {
                if let Some(ty) = self.operand_ty(receiver, mir) {
                    self.record_method_call((*bound, *method, ty), args, dest, upcasts);
                }
            }
            Rvalue::Binary { lhs, rhs, .. } => {
                self.hand(lhs, slot, upcasts);
                self.hand(rhs, slot, upcasts);
            }
            _ => self.operation(value, dest, upcasts),
        }
    }

    /// The elements of a list, set or tuple literal of type `dest`.
    fn sequence(&self, items: &[Operand], dest: TypeId, upcasts: &mut Upcasts<'_>) {
        let slots: Vec<TypeId> = match upcasts.mir.types.get(dest) {
            Some(Type::List(item) | Type::Set(item)) => vec![*item; items.len()],
            Some(Type::Tuple(slots)) => slots.clone(),
            _ => Vec::new(),
        };
        for (item, slot) in items.iter().zip(slots) {
            self.hand(item, Scoped::plain(slot), upcasts);
        }
    }

    /// The keys and values of a dictionary literal of type `dest`, or the
    /// properties of a record literal.
    fn entries(&self, entries: &[(Operand, Operand)], dest: TypeId, upcasts: &mut Upcasts<'_>) {
        let mir = upcasts.mir;
        match mir.types.get(dest) {
            Some(Type::Dict(key_slot, value_slot) | Type::JsMap(key_slot, value_slot)) => {
                for (key, value) in entries {
                    self.hand(key, Scoped::plain(*key_slot), upcasts);
                    self.hand(value, Scoped::plain(*value_slot), upcasts);
                }
            }
            Some(Type::Class { name, .. }) => {
                let scope = upcasts.scope_of(Scoped::plain(dest));
                let declared = crate::classify::record_properties(mir, *name);
                for (key, value) in entries {
                    if let Operand::Const(smelt_mir::Constant::String(property)) = key
                        && let Some(ty) = declared.get(property.as_str()).map(|found| found.ty)
                    {
                        let slot = Scoped {
                            ty,
                            scope: Some(&scope),
                        };
                        self.hand(value, slot, upcasts);
                    }
                }
            }
            _ => {}
        }
    }

    /// A closure is built: what it captures reaches its own locals, and the
    /// function it is reaches a slot of type `dest`.
    fn closure(
        &self,
        id: smelt_mir::ClosureId,
        (captures, dest): (&[Operand], TypeId),
        upcasts: &mut Upcasts<'_>,
    ) {
        let mir = upcasts.mir;
        let Some(closure) = mir.closure(id) else {
            return;
        };
        for (operand, capture) in captures.iter().zip(&closure.captures) {
            let target = capture
                .target_local
                .and_then(|local| crate::classify::declared_local_type(&closure.locals, local));
            self.hand(
                operand,
                Scoped::plain(target.unwrap_or(capture.ty)),
                upcasts,
            );
        }
        if let Some(Type::Function(slot)) = mir.types.get(dest) {
            let held = Signature {
                params: local_types(&closure.locals, &closure.params)
                    .map(Scoped::plain)
                    .collect(),
                result: Scoped::plain(closure.return_ty),
            };
            upcasts.signature_flow(&held, &signature(Scoped::plain(dest), slot), 0);
        }
    }

    /// `value`, or each value of the iterator `delegate`, reaches the
    /// consumers of the generator this body is.
    fn yielded(&self, value: &Operand, delegate: Option<&Operand>, upcasts: &mut Upcasts<'_>) {
        let mir = upcasts.mir;
        let Some(Type::Generator { yield_ty, .. }) = mir.types.get(self.return_ty) else {
            return;
        };
        let slot = Scoped::plain(*yield_ty);
        self.hand(value, slot, upcasts);
        let held = delegate.and_then(|operand| self.operand_ty(operand, mir));
        if let Some(part) = held.and_then(|ty| mir.types.get(ty)?.children().next()) {
            upcasts.flow(Scoped::plain(part), slot, 0);
        }
    }

    /// The call of `method` on a value of type `receiver`: each record type it
    /// may be takes the arguments.
    fn method_call(
        &self,
        (receiver, method): (TypeId, Symbol),
        args: &[Operand],
        dest: TypeId,
        upcasts: &mut Upcasts<'_>,
    ) {
        match upcasts.mir.types.get(receiver) {
            Some(Type::Union(arms)) => {
                for arm in arms {
                    self.method_call((*arm, method), args, dest, upcasts);
                }
            }
            Some(Type::Class { name, .. }) => {
                self.record_method_call((*name, method, receiver), args, dest, upcasts);
            }
            _ => {}
        }
    }

    /// The call of the member `method` of the record type `record`, which the
    /// type `receiver` is.
    fn record_method_call(
        &self,
        (record, method, receiver): (Symbol, Symbol, TypeId),
        args: &[Operand],
        dest: TypeId,
        upcasts: &mut Upcasts<'_>,
    ) {
        let mir = upcasts.mir;
        let at = upcasts.scope_of(Scoped::plain(receiver));
        if let Some(found) = upcasts.method(record, method) {
            let declaring = if let HirOrigin::ClassMethod { class, .. } = found.origin {
                class
            } else {
                record
            };
            let scope = upcasts.declaring_scope(record, declaring, &at);
            self.call(args, &method_signature(found, &scope), dest, upcasts);
        } else if let Some(ty) = crate::classify::record_field_type(mir, record, method) {
            let member = Scoped {
                ty: strip_optionals(mir, ty),
                scope: Some(&at),
            };
            if let Some(Type::Function(function)) = mir.types.get(member.ty) {
                self.call(args, &signature(member, function), dest, upcasts);
            }
        }
    }

    /// `args` reach the parameters of `called`, and its answer a slot of type
    /// `dest`.
    fn call(
        &self,
        args: &[Operand],
        called: &Signature<'_>,
        dest: TypeId,
        upcasts: &mut Upcasts<'_>,
    ) {
        for (arg, param) in args.iter().zip(&called.params) {
            self.hand(arg, *param, upcasts);
        }
        upcasts.flow(called.result, Scoped::plain(dest), 0);
    }

    /// An operation that names no slot, answering a `dest`.
    ///
    /// The value of each operand, and the values it holds, reach what the
    /// containers and callbacks beside it hold (`items.push(b)`,
    /// `bs.forEach(readsAnA)`) and what the answer holds. A value whose own
    /// type is held there too stays what it is: `zip(circles, shapes)`
    /// answers pairs that hold a circle as a circle.
    fn operation(&self, value: &Rvalue, dest: TypeId, upcasts: &mut Upcasts<'_>) {
        let mir = upcasts.mir;
        let mut operands: Vec<TypeId> = Vec::new();
        value.reads(|operand| {
            if let Some(ty) = self.operand_ty(operand, mir) {
                operands.push(ty);
            }
        });
        let mut answer = Vec::new();
        upcasts.held(dest, CallbackSide::Neither, &mut answer);
        for (index, operand) in operands.iter().enumerate() {
            let mut answers = Vec::new();
            upcasts.held(*operand, CallbackSide::Answers, &mut answers);
            each_into(&answers, &answer, upcasts);
            let mut values = Vec::new();
            upcasts.held(*operand, CallbackSide::Neither, &mut values);
            for (other, container) in operands.iter().enumerate() {
                if other != index {
                    let mut slots = Vec::new();
                    upcasts.held(*container, CallbackSide::Parameters, &mut slots);
                    // A lone value beside another is no slot for it.
                    if slots.len() > 1 {
                        each_into(&values, &slots, upcasts);
                    }
                }
            }
        }
    }

    /// The flows of a block's terminator.
    fn terminator(&self, terminator: &Terminator, upcasts: &mut Upcasts<'_>) {
        let mir = upcasts.mir;
        match terminator {
            Terminator::Call {
                callee, args, dest, ..
            } => {
                if let Some(dest_ty) = self.local_ty(*dest, mir) {
                    self.callee(callee, args, dest_ty, upcasts);
                }
            }
            Terminator::Await { future, dest, .. } => {
                if let Some(held) = self.operand_ty(future, mir)
                    && let Some(Type::Future(value)) = mir.types.get(held)
                    && let Some(slot) = self.local_ty(*dest, mir)
                {
                    upcasts.flow(Scoped::plain(*value), Scoped::plain(slot), 0);
                }
            }
            Terminator::Return(operand) => {
                self.hand(operand, Scoped::plain(self.return_ty), upcasts);
            }
            Terminator::Goto(_)
            | Terminator::Switch { .. }
            | Terminator::Match { .. }
            | Terminator::Throw(_) => {}
        }
    }

    /// A call of `callee` answering a `dest`.
    fn callee(&self, callee: &Callee, args: &[Operand], dest: TypeId, upcasts: &mut Upcasts<'_>) {
        let mir = upcasts.mir;
        match callee {
            Callee::Static(function, stated) => {
                self.static_call((*function, stated), args, dest, upcasts);
            }
            Callee::Indirect(operand) => {
                if let Some(ty) = self.operand_ty(operand, mir)
                    && let Some(Type::Function(function)) = mir.types.get(ty)
                {
                    let signature = signature(Scoped::plain(ty), function);
                    self.call(args, &signature, dest, upcasts);
                }
            }
            Callee::Op(value, _) => self.value(value, dest, upcasts),
            // The first argument is the instance under construction.
            Callee::BaseInit(id) => {
                if let Some(function) = mir.function(*id) {
                    let given = args.get(1..).unwrap_or_default();
                    let params = local_types(&function.locals, &function.params);
                    for (value, param) in given.iter().zip(params) {
                        self.hand(value, Scoped::plain(param), upcasts);
                    }
                }
            }
            // A builtin prints or throws what it is handed.
            Callee::Builtin(_) => {}
        }
    }

    /// A call of the function `id` at the type arguments the call states.
    fn static_call(
        &self,
        (id, stated): (FuncId, &smelt_hir::TypeArguments),
        args: &[Operand],
        dest: TypeId,
        upcasts: &mut Upcasts<'_>,
    ) {
        let mir = upcasts.mir;
        let Some(function) = mir.function(id) else {
            return;
        };
        // The instance a method is called on, or a constructor builds, says what
        // its class's parameters are.
        let instance = match function.origin {
            HirOrigin::ClassMethod { class, .. } => {
                let receiver = args.first().and_then(|arg| self.operand_ty(arg, mir));
                receiver.map(|ty| (class, strip_optionals(mir, ty)))
            }
            HirOrigin::ClassConstructor { class, .. } => Some((class, dest)),
            HirOrigin::Body(_) | HirOrigin::ClassStaticMethod { .. } => None,
        };
        let at = instance.map_or_else(
            || Scope(HashMap::new()),
            |(_, ty)| upcasts.scope_of(Scoped::plain(ty)),
        );
        let mut scope = match instance.map(|(class, ty)| (class, mir.types.get(ty))) {
            Some((class, Some(Type::Class { name, .. }))) => {
                upcasts.declaring_scope(*name, class, &at)
            }
            _ => Scope(HashMap::new()),
        };
        scope
            .0
            .extend(mir.own_type_params(function).iter().filter_map(|param| {
                match stated.of(param.name)? {
                    smelt_hir::TypeArgumentValue::Resolved(ty) => {
                        Some((param.name, Scoped::plain(ty)))
                    }
                    smelt_hir::TypeArgumentValue::Unresolved(_) => None,
                }
            }));
        let on_an_instance = matches!(function.origin, HirOrigin::ClassMethod { .. });
        let (given, called) = if on_an_instance {
            (
                args.get(1..).unwrap_or_default(),
                method_signature(function, &scope),
            )
        } else {
            let scoped = |ty| Scoped {
                ty,
                scope: Some(&scope),
            };
            let params = local_types(&function.locals, &function.params)
                .map(scoped)
                .collect();
            let result = scoped(function.return_ty);
            (args, Signature { params, result })
        };
        self.call(given, &called, dest, upcasts);
    }
}

/// Every type of `values` not itself among `slots` reaches each of them.
fn each_into(values: &[TypeId], slots: &[TypeId], upcasts: &mut Upcasts<'_>) {
    for value in values {
        if slots.contains(value) {
            continue;
        }
        for slot in slots {
            upcasts.flow(Scoped::plain(*value), Scoped::plain(*slot), 0);
        }
    }
}
