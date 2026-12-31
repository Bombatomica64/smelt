//! Generated traits for class- and interface-bounded type parameters.
//!
//! A hand-written port of
//!
//! ```ts
//! function loud<A extends Animal>(a: A): A { console.log(a.speak(), a.legs); return a; }
//! ```
//!
//! keeps `A` generic and names what the body needs from it as a trait:
//!
//! ```rust,ignore
//! trait AnimalLike { fn speak(&self) -> String; fn legs(&self) -> f64; }
//! impl AnimalLike for Animal { .. }
//! impl AnimalLike for Dog { .. }      // every subclass
//! fn loud<A: AnimalLike + Clone + ..>(a: A) -> A { .. a.speak() .. a.legs() .. }
//! ```
//!
//! This module decides, from MIR alone, which such traits exist (the
//! [`BoundTraitPlan`]); `emitter::bound_dispatch` renders them and the
//! `Rvalue::BoundMethod` / `Rvalue::BoundField` reads that dispatch through
//! them. See `bounded-generics-plan.md` (in git history), increments 1-3.
//!
//! # Which members a trait carries
//!
//! Exactly the members the program reads through the bound (every
//! `BoundMethod` / `BoundField` naming it, in any body), methods as methods
//! and fields as getter methods of the same name. Where a value of the parameter
//! goes into a slot of the bound (`Rvalue::BoundValue`), one more that answers
//! the value as the bound.
//!
//! # When a bound gets no trait
//!
//! A trait is planned only for a declared, non-generic class or interface
//! bound, and it carries only the members that can be implemented faithfully
//! on the bound itself and on every implementor that is kept:
//!
//! * a method is synchronous, has no rest parameter, takes only plain value
//!   parameters and callbacks over them (see [`crosses_a_member`]), and every
//!   implementor's own resolution of it (an override, an inherited method, or
//!   a virtual slot) has the bound's exact parameter and return types;
//! * a field is a stored field of identical type on every implementor;
//! * no member name collides with a method of the bounds every generated type
//!   parameter already carries (`clone`, `default`, ...).
//!
//! A member outside these rules (a `this`-typed result, which Smelt erases) is
//! left out of the trait, and a function reading it
//! through the bound keeps the erased parameter. An implementor that cannot
//! implement a member is left out rather than
//! sinking the trait: a call that gives it is then made at the erased carrier,
//! whose own `impl` looks each member up by name. Without a trait the parameter erases exactly as it
//! did before bounds were supported.

#![expect(
    clippy::redundant_pub_crate,
    reason = "the plan is shared with the sibling emitter and class modules"
)]

use std::collections::{HashMap, HashSet};

use indexmap::IndexMap;

use smelt_hir::{Symbol, Type, TypeArgumentValue, TypeId, TypeParamDef};
use smelt_mir::{BasicBlock, Callee, Mir, MirClass, MirFunction, MirInterface, Rvalue, Terminator};

use crate::EmitError;
use crate::classes::{effective_class_fields, effective_interface_fields};
use crate::names::RustNames;

/// The traits generated for bounded type parameters, keyed by bound name.
#[derive(Debug, Default)]
pub(crate) struct BoundTraitPlan {
    /// One planned trait per bound that has one.
    traits: IndexMap<Symbol, BoundTrait>,
    /// The bound of each class's type parameter whose `impl`s carry its trait,
    /// by class and parameter.
    class_params: HashMap<(Symbol, Symbol), Symbol>,
    /// The bounds whose trait the erased carrier implements.
    erased_implementors: HashSet<Symbol>,
}

/// One generated trait: the members read through a bound, and the types that
/// implement them.
#[derive(Debug, Clone)]
pub(crate) struct BoundTrait {
    /// Rust name of the trait (`AnimalLike`).
    pub(crate) trait_name: String,
    /// Members in a stable order (methods then fields, each by first use).
    pub(crate) members: Vec<BoundMember>,
    /// Classes and interfaces that implement every member, the bound first.
    pub(crate) implementors: Vec<Implementor>,
}

/// One trait member.
#[derive(Debug, Clone)]
pub(crate) struct BoundMember {
    /// Source member name.
    pub(crate) name: Symbol,
    /// Rust method name in the trait.
    ///
    /// Escaped as an associated item (see [`crate::names`]): never a method of
    /// the bounds every generated type parameter carries (`Clone + Default +
    /// IntoSmeltUnknown + SmeltFromUnknown`), which would make `a.clone()`
    /// ambiguous (`E0034`). A method member is the class method's planned name.
    pub(crate) rust_name: String,
    /// The Rust field a stored member is read from on an implementor.
    pub(crate) field_name: String,
    /// What the member is.
    pub(crate) kind: BoundMemberKind,
}

/// The shape of one trait member.
#[derive(Debug, Clone)]
pub(crate) enum BoundMemberKind {
    /// A method; the trait method takes `&self` and these parameters.
    Method {
        /// Parameter types, receiver excluded.
        params: Vec<TypeId>,
        /// Declared return type.
        ret: TypeId,
        /// Whether any implementation can throw, so the trait method returns
        /// a `Result` and a call through it propagates with `?`.
        throws: bool,
    },
    /// A stored field, read through a getter of the same name.
    Field {
        /// Field type.
        ty: TypeId,
    },
    /// The write of a stored field.
    Store {
        /// Field type.
        ty: TypeId,
    },
    /// The value held as the bound itself (`Rvalue::BoundValue`).
    Upcast {
        /// The bound's type.
        ty: TypeId,
    },
}

/// A type implementing a bound trait, with how it implements each member
/// (parallel to [`BoundTrait::members`]).
#[derive(Debug, Clone)]
pub(crate) struct Implementor {
    /// Class or interface name.
    pub(crate) name: Symbol,
    /// How each member is implemented, in member order.
    pub(crate) members: Vec<MemberImpl>,
}

/// How one implementor provides one member.
#[derive(Debug, Clone)]
pub(crate) enum MemberImpl {
    /// Call the class's own (possibly inherited) method.
    Method {
        /// The method.
        function: smelt_mir::FuncId,
        /// Whether that method returns a `Result`.
        throws: bool,
        /// The class the call answers, where that is not the one the bound
        /// declares: an override may answer a subclass, and an inherited method
        /// that answers its receiver answers this class
        /// (`classes::inherited_copy_answers_its_class`).
        answers: Option<Symbol>,
    },
    /// Call the function stored in a field: a class's virtual slot, or an
    /// interface's method property.
    FunctionField {
        /// The stored function's type, whose parameters it takes.
        ty: TypeId,
        /// Whether the stored function returns a `Result`.
        throws: bool,
    },
    /// Read a stored field.
    Field,
    /// Write a stored field.
    Store,
    /// Convert the instance to the bound, as a slot of the bound does.
    Upcast,
}

impl BoundTraitPlan {
    /// Plan the trait of every bound the program reads members through.
    ///
    /// Each trait's name (`<Bound>Like`) is claimed in the crate's type
    /// namespace, so it can never shadow a declared type.
    pub(crate) fn compute(mir: &Mir, names: &mut RustNames) -> Result<Self, EmitError> {
        let mut uses: IndexMap<Symbol, BoundUses> = IndexMap::new();
        let bodies = mir
            .functions
            .iter()
            .map(|function| function.blocks.as_slice())
            .chain(mir.closures.iter().map(|closure| closure.blocks.as_slice()));
        for blocks in bodies {
            collect_uses(blocks, &mut uses);
        }
        // A parameter whose members no body reads still says what it takes, and
        // hands it to a function that reads them.
        for bound in mir
            .functions
            .iter()
            .flat_map(|function| &function.type_params)
            .filter_map(|param| constraint_bound(mir, param.constraint))
        {
            uses.entry(bound).or_default();
        }
        let writes = crate::param_scopes::bound_writes(mir);
        for write in &writes {
            let written = &mut uses.entry(write.bound).or_default().written;
            if !written.contains(&write.field) {
                written.push(write.field);
            }
        }
        let given = given_classes(mir);
        let mut traits = IndexMap::new();
        for (bound, bound_uses) in uses {
            let classes = given.get(&bound).map_or(&[][..], Vec::as_slice);
            if let Some(mut planned) = plan_trait(mir, names, (bound, &bound_uses), classes) {
                let base_name = format!("{}Like", names.type_name(bound)?);
                names
                    .claim_generated_type(&base_name)
                    .as_str()
                    .clone_into(&mut planned.trait_name);
                traits.insert(bound, planned);
            }
        }
        let mut plan = Self {
            traits,
            class_params: HashMap::new(),
            erased_implementors: HashSet::new(),
        };
        plan.decide_class_params(mir, &writes);
        Ok(plan)
    }

    /// Find the bounded type parameters of the program's classes that every use of
    /// the class gives a type implementing the bound's trait, and the bounds
    /// among them that some use gives the erased carrier.
    fn decide_class_params(&mut self, mir: &Mir, writes: &[crate::param_scopes::BoundWrite]) {
        let bounded: Vec<(&MirClass, usize, &TypeParamDef, Symbol)> = mir
            .classes
            .iter()
            .flat_map(|class| {
                let params = class.type_params.iter().enumerate();
                params.map(move |(position, param)| (class, position, param))
            })
            .filter_map(|(class, position, param)| {
                let bound = constraint_bound(mir, param.constraint)?;
                Some((class, position, param, bound))
            })
            .collect();
        if bounded.is_empty() {
            return;
        }
        let classes = bounded.iter().map(|(class, ..)| class.name).collect();
        let arguments = crate::param_scopes::given_arguments(mir, &classes);
        for (class, position, param, bound) in bounded {
            let given = || {
                arguments
                    .iter()
                    .filter(|arg| arg.class == class.name && arg.position == position)
            };
            // A write the trait does not carry lands on the erased value.
            let stores = writes
                .iter()
                .filter(|write| write.class == Some(class.name) && write.param == param.name)
                .all(|write| {
                    self.trait_for(bound)
                        .is_some_and(|planned| planned.store(write.field).is_some())
                });
            if !stores || !given().all(|arg| self.is_given_the_trait(mir, arg, bound)) {
                continue;
            }
            self.class_params.insert((class.name, param.name), bound);
            if given().any(|arg| is_erased_argument(mir, arg)) {
                self.erased_implementors.insert(bound);
            }
        }
    }

    /// Whether the argument `given` implements the trait of `bound`: an
    /// implementor, a type parameter declared with that bound, or the erased
    /// carrier, which looks the member up. A parameter no declaration in scope
    /// explains is erased.
    fn is_given_the_trait(
        &self,
        mir: &Mir,
        given: &crate::param_scopes::GivenArgument<'_>,
        bound: Symbol,
    ) -> bool {
        let Some(planned) = self.trait_for(bound) else {
            return false;
        };
        match (mir.types.get(given.ty), given.declared) {
            (Some(Type::TypeParam { .. }), Some(param)) => {
                constraint_bound(mir, param.constraint) == Some(bound)
            }
            _ => is_erased_argument(mir, given) || planned.implemented_by(mir, given.ty),
        }
    }

    /// The trait that the `impl`s of `class` carry for its type parameter
    /// `param`.
    pub(crate) fn class_param_trait(&self, class: Symbol, param: Symbol) -> Option<&BoundTrait> {
        self.trait_for(*self.class_params.get(&(class, param))?)
    }

    /// Whether the `impl`s of some class carry the trait of `bound`.
    pub(crate) fn is_stated_by_a_class(&self, bound: Symbol) -> bool {
        self.class_params.values().any(|stated| *stated == bound)
    }

    /// Whether some class that carries the trait of `bound` is given the erased
    /// carrier, which then implements it. The calls that give a function's bounded
    /// parameter one are found in the plan (`emitter::bound_dispatch`).
    pub(crate) fn is_given_the_carrier(&self, bound: Symbol) -> bool {
        self.erased_implementors.contains(&bound)
    }

    /// The trait planned for `bound`, if any.
    pub(crate) fn trait_for(&self, bound: Symbol) -> Option<&BoundTrait> {
        self.traits.get(&bound)
    }

    /// Every planned trait, by bound.
    pub(crate) fn traits(&self) -> impl Iterator<Item = (Symbol, &BoundTrait)> {
        self.traits.iter().map(|(bound, planned)| (*bound, planned))
    }
}

/// Whether the argument `given` is held as the erased carrier: a value whose type
/// is not known, or a type parameter no declaration in scope explains.
fn is_erased_argument(mir: &Mir, given: &crate::param_scopes::GivenArgument<'_>) -> bool {
    match mir.types.get(given.ty) {
        Some(Type::Unknown) => true,
        Some(Type::TypeParam { .. }) => given.declared.is_none(),
        _ => false,
    }
}

impl BoundTrait {
    /// The member named `name`, if the trait carries it.
    pub(crate) fn member(&self, name: Symbol) -> Option<&BoundMember> {
        self.members.iter().find(|member| {
            member.name == name
                && matches!(
                    member.kind,
                    BoundMemberKind::Method { .. } | BoundMemberKind::Field { .. }
                )
        })
    }

    /// The member that holds a value as the bound, and the bound's type, if some
    /// code needs it.
    pub(crate) fn upcast(&self) -> Option<(&BoundMember, TypeId)> {
        self.members.iter().find_map(|member| {
            let BoundMemberKind::Upcast { ty } = member.kind else {
                return None;
            };
            Some((member, ty))
        })
    }

    /// The member that writes the field `name`, and the field's type, if the trait
    /// carries it.
    pub(crate) fn store(&self, name: Symbol) -> Option<(&BoundMember, TypeId)> {
        self.members.iter().find_map(|member| {
            let BoundMemberKind::Store { ty } = member.kind else {
                return None;
            };
            (member.name == name).then_some((member, ty))
        })
    }

    /// Whether values of type `ty` implement the trait.
    pub(crate) fn implemented_by(&self, mir: &Mir, ty: TypeId) -> bool {
        let Some(Type::Class { name, args }) = mir.types.get(ty) else {
            return false;
        };
        args.is_empty()
            && self
                .implementors
                .iter()
                .any(|implementor| implementor.name == *name)
    }
}

/// The members read through one bound, in first-use order.
#[derive(Debug, Default)]
struct BoundUses {
    /// Methods called through the bound.
    methods: Vec<Symbol>,
    /// Fields read through the bound.
    fields: Vec<Symbol>,
    /// Fields written through the bound.
    written: Vec<Symbol>,
    /// Whether a value is held as the bound.
    is_upcast: bool,
}

/// The value whose member `value` reads through a bound.
pub(crate) const fn bound_receiver(value: &Rvalue) -> Option<&smelt_mir::Operand> {
    if let Rvalue::BoundMethod { receiver, .. }
    | Rvalue::BoundField { receiver, .. }
    | Rvalue::BoundValue {
        value: receiver, ..
    } = value
    {
        Some(receiver)
    } else {
        None
    }
}

/// Record every bound member read in one body.
fn collect_uses(blocks: &[BasicBlock], uses: &mut IndexMap<Symbol, BoundUses>) {
    for value in blocks.iter().flat_map(BasicBlock::values) {
        if let Rvalue::BoundMethod { bound, method, .. } = value {
            let entry = uses.entry(*bound).or_default();
            if !entry.methods.contains(method) {
                entry.methods.push(*method);
            }
        } else if let Rvalue::BoundField { bound, field, .. } = value {
            let entry = uses.entry(*bound).or_default();
            if !entry.fields.contains(field) {
                entry.fields.push(*field);
            }
        } else if let Rvalue::BoundValue { bound, .. } = value {
            uses.entry(*bound).or_default().is_upcast = true;
        }
    }
}

/// The bound's own declaration: a non-generic class or interface.
enum BoundDecl<'mir> {
    /// A class bound.
    Class(&'mir MirClass),
    /// An interface bound.
    Interface(&'mir MirInterface),
}

/// The classes that some call gives as the type argument of a parameter, by the
/// bound of the parameter: each has the members of the bound, or the source would
/// not type-check, whether it declares so or not.
fn given_classes(mir: &Mir) -> HashMap<Symbol, Vec<Symbol>> {
    let mut given: HashMap<Symbol, Vec<Symbol>> = HashMap::new();
    let calls = mir
        .bodies()
        .flat_map(|body| body.blocks)
        .filter_map(|block| match &block.terminator {
            Some(Terminator::Call {
                callee: Callee::Static(callee, stated),
                ..
            }) => Some((mir.function(*callee)?, stated)),
            _ => None,
        });
    for (function, stated) in calls {
        for param in &function.type_params {
            if let Some(bound) = constraint_bound(mir, param.constraint)
                && let Some(TypeArgumentValue::Resolved(ty)) = stated.of(param.name)
                && let Some(Type::Class { name, args }) = mir.types.get(ty)
                && args.is_empty()
                && crate::classes::find_class(mir, *name).is_some()
            {
                let classes = given.entry(bound).or_default();
                if !classes.contains(name) {
                    classes.push(*name);
                }
            }
        }
    }
    given
}

/// Plan one bound's trait, or `None` when it cannot have one (module docs).
/// `given` are the classes calls give as a parameter with the bound.
fn plan_trait(
    mir: &Mir,
    names: &RustNames,
    (bound, uses): (Symbol, &BoundUses),
    given: &[Symbol],
) -> Option<BoundTrait> {
    let decl = if let Some(class) = crate::classes::find_class(mir, bound) {
        class
            .type_params
            .is_empty()
            .then_some(BoundDecl::Class(class))?
    } else {
        let interface = mir.interface_named(bound)?;
        interface
            .type_params
            .is_empty()
            .then_some(BoundDecl::Interface(interface))?
    };
    // A member the trait cannot carry is left out, not the whole trait: a
    // function reading it through the bound then keeps the erased parameter
    // (`generic_lifting::signature_type_params` checks every member it reads), while
    // functions reading only representable members still lift.
    let mut members = Vec::new();
    let mut seen_names = HashSet::new();
    let mut keep = |candidate: Option<BoundMember>, kept: &mut Vec<BoundMember>| {
        if let Some(planned) = candidate
            && seen_names.insert(planned.rust_name.clone())
        {
            kept.push(planned);
        }
    };
    for &method in &uses.methods {
        let planned = bound_method_signature(mir, &decl, method).and_then(|(params, ret)| {
            member(
                mir,
                names,
                method,
                BoundMemberKind::Method {
                    params,
                    ret,
                    throws: false,
                },
            )
        });
        keep(planned, &mut members);
    }
    for &field in &uses.fields {
        let planned = bound_field_type(mir, &decl, field)
            .and_then(|ty| member(mir, names, field, BoundMemberKind::Field { ty }));
        keep(planned, &mut members);
    }
    for &field in &uses.written {
        let planned = bound_field_type(mir, &decl, field)
            .filter(|_| is_written_in_place(mir, bound, field))
            .and_then(|ty| member(mir, names, field, BoundMemberKind::Store { ty }));
        keep(planned, &mut members);
    }
    let bound_ty = mir.types.lookup(&Type::Class {
        name: bound,
        args: Vec::new(),
    });
    if let Some(ty) = bound_ty.filter(|_| uses.is_upcast) {
        keep(
            member(mir, names, bound, BoundMemberKind::Upcast { ty }),
            &mut members,
        );
    }
    if members.is_empty() && !(uses.methods.is_empty() && uses.fields.is_empty()) {
        return None;
    }

    let mut candidates = match decl {
        BoundDecl::Class(_) => class_implementors(mir, bound),
        BoundDecl::Interface(_) => interface_implementors(mir, bound),
    };
    // What holds a value as the bound, or writes to it, knows only the classes
    // that declare it ([`upcast_flows`], [`is_written_in_place`]).
    if !uses.is_upcast && uses.written.is_empty() {
        for class in given {
            if !candidates.iter().any(|(name, _)| name == class) {
                candidates.push((*class, true));
            }
        }
    }
    // One that cannot provide every member has no impl, be it the bound itself (a
    // protocol whose field is written): a call that gives it is found by
    // [`BoundTrait::implemented_by`].
    let implementors: Vec<Implementor> = candidates
        .into_iter()
        .filter(|(name, is_class)| {
            !(uses.is_upcast && *is_class) || has_the_shape(mir, *name, bound)
        })
        .filter_map(|(name, is_class)| {
            let provided = members
                .iter()
                .map(|planned| implement_member(mir, name, is_class, (planned.name, &planned.kind)))
                .collect::<Option<Vec<_>>>()?;
            Some(Implementor {
                name,
                members: provided,
            })
        })
        .collect();
    if implementors.is_empty() {
        return None;
    }
    // A method throws through the trait when any implementation does.
    for (index, planned) in members.iter_mut().enumerate() {
        if let BoundMemberKind::Method { throws, .. } = &mut planned.kind {
            *throws = implementors.iter().any(|implementor| {
                matches!(
                    implementor.members.get(index),
                    Some(
                        MemberImpl::Method { throws: true, .. }
                            | MemberImpl::FunctionField { throws: true, .. }
                    )
                )
            });
        }
    }

    Some(BoundTrait {
        // Claimed by the caller in the crate's type namespace.
        trait_name: String::new(),
        members,
        implementors,
    })
}

/// Whether an instance of the class `name` can be held as `bound`. A Python class
/// says so by having the members of the protocol, which the record of a protocol
/// value is built from.
fn has_the_shape(mir: &Mir, name: Symbol, bound: Symbol) -> bool {
    let Some(interface) = mir.interface_named(bound) else {
        return true;
    };
    effective_interface_fields(mir, interface)
        .iter()
        .all(|field| {
            let kind = match mir.types.get(field.ty) {
                Some(Type::Function(function)) => BoundMemberKind::Method {
                    params: function.params.clone(),
                    ret: function.return_ty,
                    throws: function.may_throw,
                },
                _ => BoundMemberKind::Field { ty: field.ty },
            };
            implement_member(mir, name, true, (field.name, &kind)).is_some()
        })
}

/// The types of the instances that `value` holds as a bound, and the bound's type:
/// one flow for each class that may stand for the parameter.
pub(crate) fn upcast_flows(mir: &Mir, value: &Rvalue) -> Vec<(TypeId, TypeId)> {
    let Rvalue::BoundValue { bound, .. } = value else {
        return Vec::new();
    };
    let plain = |name: Symbol| {
        mir.types.lookup(&Type::Class {
            name,
            args: Vec::new(),
        })
    };
    let Some(slot) = plain(*bound) else {
        return Vec::new();
    };
    let candidates = if mir.interface_named(*bound).is_some() {
        interface_implementors(mir, *bound)
    } else {
        class_implementors(mir, *bound)
    };
    candidates
        .into_iter()
        .filter(|(name, is_class)| *is_class && has_the_shape(mir, *name, *bound))
        .filter_map(|(name, _)| Some((plain(name)?, slot)))
        .collect()
}

/// The trait method that holds a value as the bound.
const UPCAST: &str = "__smelt_upcast";

/// Build a member record with its Rust names: the trait method's (the class
/// method's planned name for a method) and the implementor field's.
fn member(
    mir: &Mir,
    names: &RustNames,
    name: Symbol,
    kind: BoundMemberKind,
) -> Option<BoundMember> {
    let spelling = crate::names::Spelling::of(mir, name)?;
    let rust_name = match (&kind, names.method(name)) {
        (BoundMemberKind::Method { .. }, Some(planned)) => planned.as_str().to_owned(),
        (BoundMemberKind::Store { .. }, _) => format!(
            "{}{}",
            crate::class_proto::SETTER_PREFIX,
            names.field_text(mir, name)
        ),
        (BoundMemberKind::Upcast { .. }, _) => UPCAST.to_owned(),
        _ => crate::names::trait_member(spelling).into_string(),
    };
    Some(BoundMember {
        name,
        rust_name,
        field_name: names.field_text(mir, name),
        kind,
    })
}

/// Whether a type can cross a trait method boundary unchanged: a primitive, a
/// non-generic class or interface value, or a list/optional of one.
/// A callback is no such type; [`crosses_a_member`] takes one as a parameter.
fn plain_member_type(mir: &Mir, ty: TypeId) -> bool {
    match mir.types.get(ty) {
        Some(
            Type::Float
            | Type::Int
            | Type::Bool
            | Type::String
            | Type::PyStr
            | Type::Variants(_)
            | Type::BigInt
            | Type::PyInt
            | Type::PyValue
            | Type::None(_),
        ) => true,
        Some(Type::Class { args: items, .. } | Type::Tuple(items)) => {
            items.iter().all(|item| plain_member_type(mir, *item))
        }
        Some(Type::List(item) | Type::Set(item) | Type::Optional(item, _)) => {
            plain_member_type(mir, *item)
        }
        Some(Type::Dict(key, value)) => {
            plain_member_type(mir, *key) && plain_member_type(mir, *value)
        }
        Some(Type::Generator {
            is_async: false,
            yield_ty,
            return_ty,
            next_ty,
        }) => [yield_ty, return_ty, next_ty]
            .into_iter()
            .all(|part| plain_member_type(mir, *part)),
        _ => false,
    }
}

/// Whether a trait method can take a parameter of type `ty`: a plain value
/// ([`plain_member_type`]), or a synchronous callback over plain values.
///
/// The trait declares the callback as the owned handle its value type is; the
/// implementor's own method may only borrow it, depending on what its body does
/// with it, so each `impl` lends it as that method takes it
/// (`emitter::bound_dispatch`).
fn crosses_a_member(mir: &Mir, ty: TypeId) -> bool {
    let Some(Type::Function(callback)) = mir.types.get(ty) else {
        return plain_member_type(mir, ty);
    };
    !callback.is_async
        && callback.rest.is_none()
        && callback
            .params
            .iter()
            .all(|param| plain_member_type(mir, *param))
        && plain_member_type(mir, callback.return_ty)
}

/// The bound's own signature for `method`: parameter types (receiver
/// excluded) and return type.
fn bound_method_signature(
    mir: &Mir,
    decl: &BoundDecl<'_>,
    method: Symbol,
) -> Option<(Vec<TypeId>, TypeId)> {
    let (params, ret) = match decl {
        BoundDecl::Class(class) => {
            if let Some(function) = resolve_class_method(mir, class, method) {
                method_function_signature(function)?
            } else {
                // An abstract method is declared by signature only.
                let signature = class_chain(mir, class)
                    .into_iter()
                    .flat_map(|level| level.abstract_methods.iter())
                    .find(|signature| signature.name == method)?;
                if signature.is_async || signature.rest.is_some() {
                    return None;
                }
                (
                    signature.params.iter().map(|param| param.ty).collect(),
                    signature.return_ty,
                )
            }
        }
        BoundDecl::Interface(interface) => {
            if let Some(signature) = interface
                .methods
                .iter()
                .find(|signature| signature.name == method)
            {
                if signature.is_async || signature.rest.is_some() {
                    return None;
                }
                (
                    signature.params.iter().map(|param| param.ty).collect(),
                    signature.return_ty,
                )
            } else {
                let field = effective_interface_fields(mir, interface)
                    .into_iter()
                    .find(|field| field.name == method)?;
                let Some(Type::Function(function)) = mir.types.get(field.ty) else {
                    return None;
                };
                if function.rest.is_some() {
                    return None;
                }
                (function.params.clone(), function.return_ty)
            }
        }
    };
    (params.iter().all(|param| crosses_a_member(mir, *param)) && plain_member_type(mir, ret))
        .then_some((params, ret))
}

/// A synchronous method's signature with its receiver dropped, or `None` for
/// a shape the trait cannot carry (async, rest parameter).
fn method_function_signature(function: &MirFunction) -> Option<(Vec<TypeId>, TypeId)> {
    if function.is_async || function.rest.is_some() {
        return None;
    }
    let params = function
        .params
        .iter()
        .skip(1)
        .map(|param| {
            function
                .locals
                .get(usize::try_from(param.0).ok()?)
                .map(|local| local.ty)
        })
        .collect::<Option<Vec<_>>>()?;
    Some((params, function.return_ty))
}

/// The bound's own declared type for field `field`.
fn bound_field_type(mir: &Mir, decl: &BoundDecl<'_>, field: Symbol) -> Option<TypeId> {
    let fields = match decl {
        BoundDecl::Class(class) => effective_class_fields(mir, class),
        BoundDecl::Interface(interface) => effective_interface_fields(mir, interface),
    };
    let declared = fields
        .into_iter()
        .find(|candidate| candidate.name == field)?;
    plain_member_type(mir, declared.ty).then_some(declared.ty)
}

/// `class` and the classes above it, in the order a member is looked up in.
pub(crate) fn class_chain<'mir>(mir: &'mir Mir, class: &'mir MirClass) -> Vec<&'mir MirClass> {
    mir.class_mro(class.name)
        .into_iter()
        .filter_map(|name| crate::classes::find_class(mir, name))
        .collect()
}

/// The method `method` as `class` resolves it: its own, else the nearest
/// base's (which the emitter copies into the subclass's `impl`).
fn resolve_class_method<'mir>(
    mir: &'mir Mir,
    class: &'mir MirClass,
    method: Symbol,
) -> Option<&'mir MirFunction> {
    class_chain(mir, class).into_iter().find_map(|level| {
        level
            .methods
            .iter()
            .filter_map(|id| mir.functions.get(usize::try_from(id.0).ok()?))
            .find(|function| function.name == method)
    })
}

/// The method `class` or its nearest base with one has under the source name
/// `name`, with its parameters, receiver excluded, and its return type.
pub(crate) fn method_named<'mir>(
    mir: &'mir Mir,
    class: &'mir MirClass,
    name: &str,
) -> Option<(&'mir MirFunction, Vec<TypeId>, TypeId)> {
    let found = class_chain(mir, class).into_iter().find_map(|level| {
        level
            .methods
            .iter()
            .filter_map(|id| mir.functions.get(usize::try_from(id.0).ok()?))
            .find(|function| mir.symbols.get(function.name) == Some(name))
    })?;
    let (params, ret) = method_function_signature(found)?;
    Some((found, params, ret))
}

/// The classes that may stand for a parameter `bound` bounds and store `field`.
fn classes_storing(mir: &Mir, bound: Symbol, field: Symbol) -> Vec<Symbol> {
    let candidates = if crate::classes::find_class(mir, bound).is_some() {
        class_implementors(mir, bound)
    } else {
        interface_implementors(mir, bound)
    };
    candidates
        .into_iter()
        .filter(|(_, is_class)| *is_class)
        .map(|(name, _)| name)
        .filter(|name| {
            crate::classes::find_class(mir, *name).is_some_and(|class| {
                effective_class_fields(mir, class)
                    .iter()
                    .any(|stored| stored.name == field)
            })
        })
        .collect()
}

/// Whether a write of `field` on every class that may stand for the parameter
/// stores into the field and nothing else. Only a Python class says so by its
/// declaration: a JavaScript object may be frozen, or keep an accessor there.
fn is_written_in_place(mir: &Mir, bound: Symbol, field: Symbol) -> bool {
    classes_storing(mir, bound, field).iter().all(|name| {
        crate::classes::find_class(mir, *name).is_some_and(|class| is_python_class(mir, class))
            && !crate::accessor_prelude::is_accessor_field(mir, *name, field)
            && !mir.presence_fields.contains(&(*name, field))
    })
}

/// The classes whose instances a write through a type parameter's bound changes:
/// every one that may stand for the parameter.
pub(crate) fn written_through_bounds(mir: &Mir) -> impl Iterator<Item = Symbol> {
    let written: HashSet<(Symbol, Symbol)> = crate::param_scopes::bound_writes(mir)
        .into_iter()
        .map(|write| (write.bound, write.field))
        .collect();
    written
        .into_iter()
        .flat_map(|(bound, field)| classes_storing(mir, bound, field))
}

/// Non-generic classes that are `bound` or extend it, the bound first.
fn class_implementors(mir: &Mir, bound: Symbol) -> Vec<(Symbol, bool)> {
    let mut found = vec![(bound, true)];
    for class in &mir.classes {
        if class.name != bound
            && class.type_params.is_empty()
            && class_chain(mir, class)
                .iter()
                .any(|level| level.name == bound)
        {
            found.push((class.name, true));
        }
    }
    found
}

/// The interface `bound` itself, non-generic interfaces extending it, and
/// non-generic classes that (directly, through a base, or through an extending
/// interface) declare they implement it; the bound first.
fn interface_implementors(mir: &Mir, bound: Symbol) -> Vec<(Symbol, bool)> {
    // Interfaces that are `bound` or extend it, to a fixed point.
    let mut family: Vec<Symbol> = vec![bound];
    let mut changed = true;
    while changed {
        changed = false;
        for interface in &mir.interfaces {
            if !family.contains(&interface.name)
                && interface
                    .extends
                    .iter()
                    .any(|heritage| family.contains(&heritage.parent))
            {
                family.push(interface.name);
                changed = true;
            }
        }
    }
    let mut found: Vec<(Symbol, bool)> = family
        .iter()
        .filter(|name| {
            mir.interfaces
                .iter()
                .any(|interface| interface.name == **name && interface.type_params.is_empty())
        })
        .map(|name| (*name, false))
        .collect();
    for class in &mir.classes {
        if class.type_params.is_empty()
            && class_chain(mir, class)
                .iter()
                .any(|level| level.implements.iter().any(|name| family.contains(name)))
            || class.type_params.is_empty() && is_python_class(mir, class)
        {
            found.push((class.name, true));
        }
    }
    found
}

/// Whether `class` is written in Python, where a class has a protocol by having
/// its members, without naming it.
fn is_python_class(mir: &Mir, class: &MirClass) -> bool {
    class
        .constructor
        .iter()
        .chain(&class.methods)
        .filter_map(|id| mir.function(*id))
        .any(|function| function.language == smelt_hir::Language::Python)
}

/// How implementor `name` provides `member`, or `None` when it cannot with the
/// bound's exact types.
fn implement_member(
    mir: &Mir,
    name: Symbol,
    is_class: bool,
    (wanted, kind): (Symbol, &BoundMemberKind),
) -> Option<MemberImpl> {
    let fields = if is_class {
        effective_class_fields(mir, crate::classes::find_class(mir, name)?)
    } else {
        effective_interface_fields(mir, mir.interface_named(name)?)
    };
    match kind {
        BoundMemberKind::Field { ty } => fields
            .iter()
            .any(|field| field.name == wanted && field.ty == *ty)
            .then_some(MemberImpl::Field),
        BoundMemberKind::Store { ty } => (is_class
            && fields
                .iter()
                .any(|field| field.name == wanted && field.ty == *ty))
        .then_some(MemberImpl::Store),
        BoundMemberKind::Upcast { .. } => Some(MemberImpl::Upcast),
        BoundMemberKind::Method { params, ret, .. } => {
            // A function-valued field of the member's name is a virtual slot
            // (class) or a method property (interface struct); it is what a
            // call on a value of this static type dispatches through.
            if let Some(field) = fields.iter().find(|field| field.name == wanted) {
                let Some(Type::Function(function)) = mir.types.get(field.ty) else {
                    return None;
                };
                return (function.rest.is_none()
                    && function.params == *params
                    && function.return_ty == *ret)
                    .then_some(MemberImpl::FunctionField {
                        ty: field.ty,
                        throws: function.may_throw,
                    });
            }
            if !is_class {
                return None;
            }
            let function =
                resolve_class_method(mir, crate::classes::find_class(mir, name)?, wanted)?;
            let (own_params, own_ret) = method_function_signature(function)?;
            let answers = if crate::classes::inherited_copy_answers_its_class(mir, function, name) {
                Some(name)
            } else if own_ret == *ret {
                None
            } else {
                Some(narrower_answer(mir, own_ret, *ret)?)
            };
            (own_params == *params).then_some(MemberImpl::Method {
                function: function.id,
                throws: function.can_throw && !function.is_generator,
                answers,
            })
        }
    }
}

/// The class `own`, when it derives from the class `declared`: what an override may
/// answer in its place.
fn narrower_answer(mir: &Mir, own: TypeId, declared: TypeId) -> Option<Symbol> {
    let class_of = |ty: TypeId| match mir.types.get(ty) {
        Some(Type::Class { name, args }) if args.is_empty() => Some(*name),
        _ => None,
    };
    let base = class_of(declared)?;
    let class = crate::classes::find_class(mir, class_of(own)?)?;
    class_chain(mir, class)
        .iter()
        .any(|level| level.name == base)
        .then_some(class.name)
}

/// The bound recorded on a type parameter declaration, for
/// `generic_lifting::signature_type_params`: the symbol of a non-generic `Type::Class`
/// constraint that names a declared class or interface, or the builtin `Date`
/// (see [`constraint_is_date`]). Any other builtin bound answers `None`.
pub(crate) fn constraint_bound(mir: &Mir, constraint: Option<TypeId>) -> Option<Symbol> {
    match mir.types.get(constraint?) {
        Some(Type::Class { name, args })
            if args.is_empty()
                && (crate::classes::find_class(mir, *name).is_some()
                    || mir.has_interface(*name)) =>
        {
            Some(*name)
        }
        _ if constraint_is_date(mir, constraint) => match mir.types.get(constraint?) {
            Some(Type::Class { name, .. }) => Some(*name),
            _ => None,
        },
        _ => None,
    }
}

/// Whether `constraint` is the builtin `Date` class, the bound a `D extends
/// Date` parameter lifts through the prelude's `DateLike` trait with
/// (`smelt-runtime`'s `date.rs`) rather than through a planned trait.
pub(crate) fn constraint_is_date(mir: &Mir, constraint: Option<TypeId>) -> bool {
    matches!(constraint.and_then(|ty| mir.types.get(ty)), Some(Type::Class { name, args })
        if args.is_empty()
            && crate::classes::find_class(mir, *name).is_none()
            && mir.symbols.get(*name).and_then(smelt_stdlib::typescript_stdlib_class)
                == Some(smelt_stdlib::StdlibClass::Date))
}

/// Whether `constraint` only admits property keys: `string`, `number` and
/// `symbol`, alone or as a union (`K extends PropertyKey`, `K extends string |
/// number`, and a `keyof T`, which Smelt lowers to `string`).
///
/// Such a bound names no member, only a key space, and every type it admits
/// renders as a Rust type implementing the runtime's `SmeltToPropKey` (a
/// string, a number, a symbol). A hand port writes the same thing:
///
/// ```rust,ignore
/// fn group_by<T, K: SmeltToPropKey>(xs: SmeltList<T>, key: &impl Fn(&T) -> K)
///     -> SmeltPropKeyRecord<SmeltList<T>>
/// ```
///
/// so a parameter so bounded lifts with `SmeltToPropKey` as its trait, and a
/// value of it stored as a record key converts through that trait
/// (`ToPropertyKey`) instead of through the erased carrier.
pub(crate) fn constraint_is_property_key(mir: &Mir, constraint: Option<TypeId>) -> bool {
    let Some(bound) = constraint else {
        return false;
    };
    let key_member = |ty: TypeId| {
        matches!(
            mir.types.get(ty),
            Some(Type::String | Type::Float | Type::Int | Type::FixedInt(_) | Type::Symbol)
        )
    };
    match mir.types.get(bound) {
        Some(Type::Union(members)) => !members.is_empty() && members.iter().all(|m| key_member(*m)),
        Some(_) => key_member(bound),
        None => false,
    }
}

/// Whether `constraint` is an open bound: one Smelt lowers to the erased
/// carrier because it admits every layout (`T extends object`, `T extends
/// {}`, `T extends unknown`), so it names no member a body could use.
///
/// `tsc` already rejects a primitive argument at an `object` bound; Smelt
/// does not re-check it. What
/// the bound leaves is a parameter like an unconstrained one: a hand port
/// writes `fn first_of<T>(xs: &[T]) -> Option<T>`, not a function over the
/// carrier.
pub(crate) fn constraint_is_open(mir: &Mir, constraint: Option<TypeId>) -> bool {
    constraint.is_some_and(|bound| matches!(mir.types.get(bound), Some(Type::Unknown)))
}

/// Whether `constraint` names no member: none at all, an open bound
/// ([`constraint_is_open`]) or a key space ([`constraint_is_property_key`]).
/// A parameter so bounded is judged for lifting like an unconstrained one:
/// its values may be moved and (for a key space) converted to a property
/// key, never inspected.
pub(crate) fn constraint_names_no_member(mir: &Mir, constraint: Option<TypeId>) -> bool {
    constraint.is_none()
        || constraint_is_open(mir, constraint)
        || constraint_is_property_key(mir, constraint)
}

/// Whether type parameter `name`, as seen from `function`, is bounded by a
/// key space ([`constraint_is_property_key`]): declared so by `function`, or,
/// for a closure, by the free function that declares it.
pub(crate) fn type_param_is_key_bounded(mir: &Mir, function: &MirFunction, name: Symbol) -> bool {
    let declared = |params: &[TypeParamDef]| {
        params
            .iter()
            .find(|param| param.name == name)
            .map(|param| constraint_is_property_key(mir, param.constraint))
    };
    // A closure declares no parameters and MIR keeps no link to its parent,
    // so it reads the name's declarations across the module: key-bounded
    // only when every declaration of `name` is (an unbounded `K` elsewhere
    // would otherwise be handed a `SmeltToPropKey` call it does not carry).
    declared(&function.type_params).unwrap_or_else(|| {
        let mut declarations = mir
            .functions
            .iter()
            .filter_map(|candidate| declared(&candidate.type_params))
            .peekable();
        declarations.peek().is_some() && declarations.all(|is_key| is_key)
    })
}

/// Whether type parameter `name`, as seen from `function`, is bounded by
/// `Date`: declared so by `function`, or — for a closure, which declares no
/// parameters of its own — by the free function that does declare it.
pub(crate) fn type_param_is_date_bounded(mir: &Mir, function: &MirFunction, name: Symbol) -> bool {
    let declared = |params: &[TypeParamDef]| {
        params
            .iter()
            .find(|param| param.name == name)
            .map(|param| constraint_is_date(mir, param.constraint))
    };
    declared(&function.type_params).unwrap_or_else(|| {
        mir.functions
            .iter()
            .filter_map(|candidate| declared(&candidate.type_params))
            .any(|is_date| is_date)
    })
}

/// Map from type-parameter name to bound for a declaration list.
pub(crate) fn declared_bounds(mir: &Mir, params: &[TypeParamDef]) -> HashMap<Symbol, Symbol> {
    params
        .iter()
        .filter_map(|param| Some((param.name, constraint_bound(mir, param.constraint)?)))
        .collect()
}
