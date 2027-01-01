//! Which absent value the `None` of a generic class's `T` is.
//!
//! A class asks the question of [`super::absence_policy`] about a `T` its
//! instance was built at, so the instance's type is told the answer:
//!
//! ```rust,ignore
//! struct Cell<T, SmeltAbsenceT>(Rc<RefCell<CellInner<T, SmeltAbsenceT>>>);
//! Cell::<Option<f64>, SmeltNullAbsence<SmeltOwnAbsence>>::new(None)
//! ```
//!
//! # The rule
//!
//! A type parameter `T` of a class or an interface has a policy when both hold:
//!
//! - some instance type of the program gives `T` a type whose `null` its Rust
//!   type would call `undefined`;
//! - some body observes it: a method of the record, or of a record or function
//!   the record's own type hands its `T` to.
//!
//! A record with a policy is always spelled with it, right after the type
//! argument it reads. The policy is a function of that argument alone, so
//! `Cell<number | null>` is one Rust type wherever a program writes it.

use std::collections::BTreeSet;

use super::absence_policy::{OWN_ABSENCE, Owner, Param, Uses, defined_policy, policy_param};
use super::*;
use crate::generic_bindings::collect_type_param_occurrences;
use crate::type_substitution::{Resolved, TypeSubstitution};
use smelt_hir::TypeParamDef;

/// Every class and interface with the type parameters it declares.
pub(super) fn declared_records(mir: &Mir) -> impl Iterator<Item = (Symbol, &[TypeParamDef])> {
    let classes = mir
        .classes
        .iter()
        .map(|class| (class.name, class.type_params.as_slice()));
    let interfaces = mir
        .interfaces
        .iter()
        .map(|interface| (interface.name, interface.type_params.as_slice()));
    classes.chain(interfaces)
}

/// The type parameters `record` declares.
fn record_params(mir: &Mir, record: Symbol) -> &[TypeParamDef] {
    if let Some(class) = crate::classes::find_class(mir, record) {
        return &class.type_params;
    }
    mir.interfaces
        .iter()
        .find(|interface| interface.name == record)
        .map_or(&[], |interface| interface.type_params.as_slice())
}

/// Every record type the program names, with its type arguments: those of its
/// types, and those a declaration gives the ones it extends.
fn record_instances(mir: &Mir) -> impl Iterator<Item = (Symbol, &[TypeId])> {
    let named = mir.types.all().iter().filter_map(|ty| {
        let Type::Class { name, args } = ty else {
            return None;
        };
        Some((*name, args.as_slice()))
    });
    let bases = mir
        .classes
        .iter()
        .filter_map(|class| class.base.map(|base| (base, class.base_args.as_slice())));
    let parents = mir.interfaces.iter().flat_map(|interface| {
        interface
            .extends
            .iter()
            .map(|parent| (parent.parent, parent.args.as_slice()))
    });
    named.chain(bases).chain(parents)
}

/// What each type parameter of a record a type parameter of `mir` is handed to,
/// and those given a `null` of their own.
pub(super) fn collect_record_instances(
    mir: &Mir,
    context: &EmitContext,
    uses: &mut Uses,
) -> Result<(), EmitError> {
    let Some(host) = mir.functions.first() else {
        return Ok(());
    };
    let emitter = FunctionEmitter::for_generated_item(mir, context, host, HashSet::new())?;
    let mut owners: HashMap<Symbol, Vec<Owner>> = HashMap::new();
    for function in &mir.functions {
        for param in &function.type_params {
            let owner = Owner::Function(function.id);
            owners.entry(param.name).or_default().push(owner);
        }
    }
    for (record, params) in declared_records(mir) {
        for param in params {
            let owner = Owner::Record(record);
            owners.entry(param.name).or_default().push(owner);
        }
    }
    for (record, args) in record_instances(mir) {
        for (param, arg) in record_params(mir, record).iter().zip(args) {
            let target = (Owner::Record(record), param.name);
            if emitter.own_reading_differs(*arg, 0) {
                uses.given_null.insert(target);
            }
            if emitter.can_be_absent(*arg) {
                uses.given_absent.insert(target);
            }
            let mut names = HashSet::new();
            collect_type_param_occurrences(mir, *arg, &mut names);
            for name in names {
                for owner in owners.get(&name).into_iter().flatten() {
                    uses.handed.push(((*owner, name), target));
                }
            }
        }
    }
    Ok(())
}

/// The type parameters a subclass passes to its base as they are, both ways:
/// one cell is spelled as either class, so they declare the same policies.
pub(super) fn shared_with_bases(mir: &Mir) -> Vec<(Param, Param)> {
    let mut shared = Vec::new();
    for class in &mir.classes {
        let Some(base) = class.base else { continue };
        for (param, arg) in record_params(mir, base).iter().zip(&class.base_args) {
            if let Some(Type::TypeParam { name }) = mir.types.get(*arg) {
                let own = (Owner::Record(class.name), *name);
                let inherited = (Owner::Record(base), param.name);
                shared.extend([(own, inherited), (inherited, own)]);
            }
        }
    }
    shared
}

/// The type parameter `ident` of `record`, named `name`, as its struct lists
/// it: with its policy after it when it has one.
pub(crate) fn listed_param(
    mir: &Mir,
    context: &EmitContext,
    record: Symbol,
    name: Symbol,
    ident: String,
) -> Result<String, EmitError> {
    if !context.absences.carried_by_record(record).contains(&name) {
        return Ok(ident);
    }
    Ok(format!("{ident}, {}", policy_param(mir, name)?))
}

/// The type parameter `ident`, as [`listed_param`] lists it, with `bound` for
/// an `impl`.
pub(crate) fn bounded_param(listed: &str, bound: &str) -> String {
    match listed.split_once(", ") {
        Some((ident, policy)) => format!("{ident}: {bound}, {policy}: SmeltAbsence<{ident}>"),
        None => format!("{listed}: {bound}"),
    }
}

/// `argument`, one that no instance decides, given to the type parameter `name`
/// of `record`: the value's own type reads it.
pub(crate) fn listed_placeholder(
    context: &EmitContext,
    record: Symbol,
    name: Symbol,
    argument: &str,
) -> String {
    if context.absences.carried_by_record(record).contains(&name) {
        return format!("{argument}, {OWN_ABSENCE}");
    }
    argument.to_owned()
}

/// Whether the struct of `record` lists a policy.
pub(crate) fn record_has_policy(context: &EmitContext, record: Symbol) -> bool {
    !context.absences.carried_by_record(record).is_empty()
}

/// The type arguments `args` of `record` in the scope of `substitution`, each
/// as [`listed_param`] lists its parameter.
pub(crate) fn listed_args(
    mir: &Mir,
    context: &EmitContext,
    record: Symbol,
    args: &[TypeId],
    substitution: &TypeSubstitution<'_>,
) -> Result<Vec<String>, EmitError> {
    let none = mir.types.lookup(&Type::None(smelt_hir::Absence::Undefined));
    let Some(host) = args.first().copied().or(none) else {
        return Ok(Vec::new());
    };
    FunctionEmitter::type_renderer(mir, context, host)?.listed_args_in(record, args, substitution)
}

impl FunctionEmitter<'_> {
    /// [`listed_args`] here.
    pub(super) fn listed_args_in(
        &self,
        record: Symbol,
        args: &[TypeId],
        substitution: &TypeSubstitution<'_>,
    ) -> Result<Vec<String>, EmitError> {
        let carried = self.context.absences.carried_by_record(record);
        let params = record_params(self.mir, record);
        args.iter()
            .enumerate()
            .map(|(index, arg)| {
                let text = self.rust_type(*arg, false, substitution)?.into_string();
                match params.get(index) {
                    Some(param) if carried.contains(&param.name) => Ok(format!(
                        "{text}, {}",
                        self.policy_in(*arg, substitution, &mut BTreeSet::new())?
                    )),
                    _ => Ok(text),
                }
            })
            .collect()
    }

    /// [`Self::listed_args_in`] the scope of this body.
    pub(super) fn listed_args_here(
        &self,
        record: Symbol,
        args: &[TypeId],
    ) -> Result<Vec<String>, EmitError> {
        let scope = self.current_function_type_params();
        self.listed_args_in(record, args, &TypeSubstitution::lexical(&scope))
    }

    /// The policy after the argument `arg` of the type parameter at `index` of
    /// `record`, when it has one.
    pub(super) fn record_policy_at(
        &self,
        record: Symbol,
        index: usize,
        arg: TypeId,
        substitution: &TypeSubstitution<'_>,
    ) -> Result<Option<String>, EmitError> {
        let carried = self.context.absences.carried_by_record(record);
        if carried.is_empty() {
            return Ok(None);
        }
        match record_params(self.mir, record).get(index) {
            Some(param) if carried.contains(&param.name) => self
                .policy_in(arg, substitution, &mut BTreeSet::new())
                .map(Some),
            _ => Ok(None),
        }
    }

    /// The policy that reads a `ty`, rendered through `substitution`, as its
    /// source type says. A type no runtime policy reads is added to `defined`.
    pub(super) fn policy_in(
        &self,
        ty: TypeId,
        substitution: &TypeSubstitution<'_>,
        defined: &mut BTreeSet<u32>,
    ) -> Result<String, EmitError> {
        match self.mir.types.get(ty) {
            Some(Type::TypeParam { name }) => self.param_policy_in(*name, substitution, defined),
            Some(&Type::Mapped(base)) => self.policy_in(base, substitution, defined),
            Some(&Type::Optional(inner, absence)) => {
                let present = self.policy_in(inner, substitution, defined)?;
                Ok(match absence {
                    smelt_hir::Absence::Null | smelt_hir::Absence::Declined => {
                        format!("SmeltNullAbsence<{present}>")
                    }
                    smelt_hir::Absence::Undefined if present == OWN_ABSENCE => present,
                    smelt_hir::Absence::Undefined => format!("SmeltUndefinedAbsence<{present}>"),
                })
            }
            _ => {
                let handed = self
                    .params_of(ty)
                    .into_iter()
                    .map(|name| self.param_policy_in(name, substitution, defined))
                    .collect::<Result<Vec<_>, _>>()?;
                let own_params = handed.iter().all(|policy| policy == OWN_ABSENCE);
                if own_params && !self.own_reading_differs(ty, 0) {
                    return Ok(OWN_ABSENCE.to_owned());
                }
                defined.insert(ty.0);
                let policy = defined_policy(self.mir, ty);
                Ok(if handed.is_empty() {
                    policy
                } else {
                    format!("{policy}<{}>", handed.join(", "))
                })
            }
        }
    }

    /// The policy that reads the type parameter `name` through `substitution`.
    fn param_policy_in(
        &self,
        name: Symbol,
        substitution: &TypeSubstitution<'_>,
        defined: &mut BTreeSet<u32>,
    ) -> Result<String, EmitError> {
        if !substitution.has_bindings()
            && let Some(bound) = self.inherited_bound(name)
        {
            return self.with_inherited_bound(|| self.policy_in(bound, substitution, defined));
        }
        match substitution.resolve(name)? {
            Resolved::Spelled(param) if self.context.absences.names_a_policy(param) => {
                policy_param(self.mir, param)
            }
            Resolved::Substituted(bound) => {
                let scope = self.current_function_type_params();
                let lexical = TypeSubstitution::lexical(&scope);
                self.policy_in(bound, &lexical, defined)
            }
            Resolved::Spelled(_) | Resolved::Erased => Ok(OWN_ABSENCE.to_owned()),
        }
    }

    /// Add to `defined` the types a record type of the program needs a policy
    /// of its own for.
    pub(super) fn define_record_policies(
        &self,
        defined: &mut BTreeSet<u32>,
    ) -> Result<(), EmitError> {
        let mut all = HashSet::new();
        for ty in self.mir.types.all() {
            if let Type::TypeParam { name } = ty {
                all.insert(*name);
            }
        }
        for (record, args) in record_instances(self.mir) {
            let carried = self.context.absences.carried_by_record(record);
            for (param, arg) in record_params(self.mir, record).iter().zip(args) {
                if carried.contains(&param.name) {
                    self.policy_in(*arg, &TypeSubstitution::lexical(&all), defined)?;
                }
            }
        }
        Ok(())
    }

    /// The type parameters of `ty` whose policy its Rust type spells: those an
    /// argument of a record with a policy mentions.
    pub(super) fn policies_spelled_by(&self, ty: TypeId) -> HashSet<Symbol> {
        let mut spelled = HashSet::new();
        if !self.context.absences.has_records() {
            return spelled;
        }
        let mut pending = vec![ty];
        let mut seen = HashSet::new();
        while let Some(next) = pending.pop() {
            let Some(kind) = self.mir.types.get(next).filter(|_| seen.insert(next)) else {
                continue;
            };
            if let Type::Class { name, args } = kind {
                let carried = self.context.absences.carried_by_record(*name);
                for (param, arg) in record_params(self.mir, *name).iter().zip(args) {
                    if carried.contains(&param.name) {
                        collect_type_param_occurrences(self.mir, *arg, &mut spelled);
                    }
                }
            }
            pending.extend(kind.children());
        }
        spelled.retain(|name| self.context.absences.names_a_policy(*name));
        spelled
    }

    /// The path a `new C(..)` that makes a `made` calls the constructor of
    /// `class` through. A class with a policy is told it there: no argument
    /// lets rustc infer one.
    pub(super) fn constructed_class_path(
        &self,
        class: Symbol,
        made: Option<TypeId>,
    ) -> Result<String, EmitError> {
        if record_has_policy(self.context, class)
            && let Some(ty) = made
            && matches!(self.mir.types.get(ty), Some(Type::Class { name, .. }) if *name == class)
        {
            return Ok(self.rendered_type(ty)?.expression_path());
        }
        self.type_rust_name(class)
    }
}
