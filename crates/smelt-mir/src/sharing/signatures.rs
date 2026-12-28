//! How each parameter of the program is taken, where something other than the
//! program's own calls settles it.
//!
//! The answer the compiler gives is the cheapest one *given these*. A parameter
//! is settled when code that the program does not hold calls the function, or
//! when several functions have to agree on one signature:
//!
//! * a function another crate may call (a library's exports);
//! * a method that overrides or may be overridden, one that a class's interface,
//!   protocol, property or decorator names, and one that is called by its name
//!   alone, where the receiver decides which runs;
//! * an `async` function and a generator, whose body outlives the call;
//! * a rest parameter, a list the callee makes for itself;
//! * a closure, called through a value.
//!
//! A function used as a value is not among them: its value is a closure that
//! calls it.

use std::collections::HashSet;

use crate::shared_storage::dict_renders_as_index_map;
use smelt_hir::{StaticMember, Symbol, Type, TypeId};

use crate::{
    Body, FuncId, HirOrigin, LocalId, Mir, MirClass, MirClassProtocol, MirFunction, Operand, Place,
    Rvalue, Statement, Terminator,
};

/// How a parameter is taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Taken {
    /// As the answer says.
    Free,
    /// As a value of its own.
    Owned,
    /// By reference: a method's receiver.
    Lent,
    /// By a reference that writes: what the callee does to it, the caller sees.
    Written,
}

/// Who can call the functions the program exports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Exports {
    /// Other crates: the program is a library.
    Outside,
    /// Only the program: it is an application.
    Inside,
}

/// How every parameter is taken, by body and position, functions first.
#[derive(Clone, Debug)]
pub(super) struct Signatures {
    /// One row for each body.
    rows: Vec<Vec<Taken>>,
}

impl Signatures {
    /// The signatures of `mir`, where the instances of the `shared` classes are
    /// handles.
    pub(super) fn of(mir: &Mir, shared: &HashSet<Symbol>, exports: Exports) -> Self {
        let agreed = agreed_methods(mir);
        let functions = mir.functions.iter().map(|function| {
            let is_settled = function.is_async
                || function.is_generator
                || agreed.contains(&function.id)
                || (exports == Exports::Outside && !mir.private_functions.contains(&function.id));
            let has_receiver = matches!(function.origin, HirOrigin::ClassMethod { .. });
            let take = |(index, local): (usize, &LocalId)| {
                if is_written(mir, shared, function, *local) {
                    Taken::Written
                } else if index == 0 && has_receiver {
                    Taken::Lent
                } else if is_settled || function.rest == Some(index) {
                    Taken::Owned
                } else {
                    Taken::Free
                }
            };
            function.params.iter().enumerate().map(take).collect()
        });
        let closures = mir
            .closures
            .iter()
            .map(|closure| vec![Taken::Owned; closure.params.len()]);
        Self {
            rows: functions.chain(closures).collect(),
        }
    }

    /// How the parameters of the body in `row` are taken.
    pub(super) fn parameters(&self, row: usize) -> &[Taken] {
        self.rows.get(row).map_or(&[], Vec::as_slice)
    }
}

/// Whether a value of this type is a handle: every holder sees a write through
/// it. A write through a name of any other type changes what the variable holds.
///
/// `shared` are the classes whose instances are handles.
pub(super) fn is_handle(mir: &Mir, shared: &HashSet<Symbol>, ty: TypeId) -> bool {
    match mir.types.get(ty) {
        Some(
            Type::List(_)
            | Type::Set(_)
            | Type::JsMap(..)
            | Type::Function(_)
            | Type::Unknown
            | Type::PyValue
            | Type::Future(_)
            | Type::Generator { .. },
        ) => true,
        Some(Type::Dict(key, _)) => !dict_renders_as_index_map(&mir.types, *key),
        Some(Type::Class { name, .. }) => shared.contains(name),
        Some(
            Type::Bool
            | Type::Int
            | Type::PyInt
            | Type::Float
            | Type::FixedInt(_)
            | Type::BigInt
            | Type::String
            | Type::PyStr
            | Type::Symbol
            | Type::PropKey
            | Type::Never
            | Type::TypeParam { .. }
            | Type::Mapped(_)
            | Type::None(_)
            | Type::Tuple(_)
            | Type::Optional(..)
            | Type::Union(_)
            | Type::GeneratorResult { .. }
            | Type::IndexedAccess { .. },
        )
        | None => false,
    }
}

/// Whether `function` writes into what `local` holds, where that is no handle.
fn is_written(mir: &Mir, shared: &HashSet<Symbol>, function: &MirFunction, local: LocalId) -> bool {
    let body = Body {
        locals: &function.locals,
        blocks: &function.blocks,
    };
    let Some(decl) = body.local_decl(local) else {
        return false;
    };
    if is_handle(mir, shared, decl.ty)
        || !matches!(mir.types.get(decl.ty), Some(Type::Class { .. }))
    {
        return false;
    }
    function
        .blocks
        .iter()
        .flat_map(|block| &block.statements)
        .any(|statement| {
            let through = match statement {
                Statement::AssignPlace {
                    place: Place::Field { base, .. } | Place::Index { base, .. },
                    ..
                } => Some(*base),
                Statement::Assign { .. }
                | Statement::AssignPlace { .. }
                | Statement::DictEntryUpdate { .. }
                | Statement::StorageLive(_) => None,
            };
            let inside = statement
                .value()
                .and_then(Rvalue::mutated_receiver)
                .and_then(Operand::local);
            through == Some(local) || inside == Some(local)
        })
}

/// The methods whose signature something other than their calls settles.
fn agreed_methods(mir: &Mir) -> HashSet<FuncId> {
    let named = names_called(mir);
    let bases: HashSet<Symbol> = mir
        .classes
        .iter()
        .flat_map(MirClass::program_bases)
        .collect();
    let mut agreed = HashSet::new();
    for class in &mir.classes {
        let is_shared = bases.contains(&class.name)
            || !class.program_bases().is_empty()
            || !class.implements.is_empty();
        let methods = class.methods.iter().chain(&class.static_methods);
        if is_shared || named.contains(&class.name) {
            agreed.extend(class.constructor);
            agreed.extend(&class.static_methods);
        }
        agreed.extend(methods.copied().filter(|id| {
            is_shared
                || mir.function(*id).is_none_or(|function| {
                    let name = method_name(function);
                    named.contains(&name) || is_reserved(mir, name)
                })
        }));
        agreed.extend(class.protocols.iter().flat_map(protocol_methods));
        for descriptor in &class.descriptors {
            agreed.extend(descriptor.getter.into_iter().chain(descriptor.setter));
        }
    }
    agreed
}

/// Whether Python reserves `name` for what it calls itself (`__add__`): the code
/// that answers an operator beside a value of no static type calls such a method.
fn is_reserved(mir: &Mir, name: Symbol) -> bool {
    mir.symbols
        .get(name)
        .is_some_and(|text| text.starts_with("__") && text.ends_with("__"))
}

/// The source name of a method.
const fn method_name(function: &MirFunction) -> Symbol {
    match function.origin {
        HirOrigin::ClassMethod { method, .. } | HirOrigin::ClassStaticMethod { method, .. } => {
            method
        }
        HirOrigin::Body(_) | HirOrigin::ClassConstructor { .. } => function.name,
    }
}

/// The methods a protocol of the source language names.
fn protocol_methods(protocol: &MirClassProtocol) -> Vec<FuncId> {
    match *protocol {
        MirClassProtocol::Str { method } | MirClassProtocol::Repr { method } => vec![method],
        MirClassProtocol::Eq { method, written } => {
            std::iter::once(method).chain(written).collect()
        }
        MirClassProtocol::Hash { method } => method.into_iter().collect(),
        MirClassProtocol::ObjectRepr { .. } | MirClassProtocol::PyEnum { .. } => Vec::new(),
        MirClassProtocol::PyException { args, context, .. } => {
            std::iter::once(args).chain(context).collect()
        }
    }
}

/// The members called by their name, and the classes reached through a value.
fn names_called(mir: &Mir) -> HashSet<Symbol> {
    let mut names = HashSet::new();
    let mut note = |value: &Rvalue| {
        if let Rvalue::UnionMethod { method, .. }
        | Rvalue::BoundMethod { method, .. }
        | Rvalue::OptionalMethod { method, .. } = value
        {
            names.insert(*method);
        }
        if let Rvalue::ClassValue { class, .. } = value {
            names.insert(*class);
        }
        if let Rvalue::StaticDispatch { class, member, .. } = value {
            names.insert(match member {
                StaticMember::Call(method) | StaticMember::Super(method) => *method,
                StaticMember::Construct
                | StaticMember::Get(_)
                | StaticMember::Set(_)
                | StaticMember::ClassValue => *class,
            });
        }
    };
    for block in mir.bodies().flat_map(|body| body.blocks) {
        for statement in &block.statements {
            statement.value().into_iter().for_each(&mut note);
        }
        if let Some(Terminator::Call {
            callee: crate::Callee::Op(value, _),
            ..
        }) = &block.terminator
        {
            note(value);
        }
    }
    names
}
