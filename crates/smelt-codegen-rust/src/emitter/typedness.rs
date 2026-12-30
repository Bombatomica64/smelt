//! Positive typedness metric: how much of a program reaches Rust typed.
//!
//! Design adapted from Bun's `--aot` (oven-sh/bun#45631),
//! `test/aot/typedness/typedness.ts` and `run-typedness.ts`: one line per
//! program saying how many of its places and reads have a type that says
//! something, recorded so that a program may never become less typed.
//!
//! # What is counted
//!
//! Measured on optimized MIR, per source file, for three kinds:
//!
//! - **values** — every local of every function and closure (parameters,
//!   user bindings and temporaries), except a temporary nothing defines or
//!   reads: codegen never declares one, so it is not in the emitted program;
//! - **reads** — every assignment whose value is a property or element read:
//!   a `Use` of a field/index place, `OptionalField`, `OptionalIndex`,
//!   `ListIndex`, `TupleIndex` and `DictGet`, classified by the type of the
//!   local the read lands in, whether that is the local's declaration or a
//!   later assignment to it;
//! - **calls** — every `Call` terminator and every call of a closure value
//!   lowered as a statement (`ClosureCall`, `ClosureCallSpread`,
//!   `ClosureCallRest`), classified
//!   by its result type and, for a call through a value, by the type of the
//!   callee value (the worse of the two wins). Both spellings count because
//!   lowering picks between them by context alone: inside a `try` a closure
//!   call becomes a terminator so a throw reaches the handler, and a call
//!   must not appear or vanish from the metric when it moves.
//!
//! Each is **concrete**, **generic** (it mentions a type parameter that the
//! Rust output carries as a real generic) or **erased** (its Rust type
//! mentions `SmeltUnknown`, `SmeltErasedFunction` or, for a Python value of no
//! static type, `SmeltPyValue` anywhere).
//!
//! # Same predicates as codegen
//!
//! The classification renders each type through [`FunctionEmitter::rendered_type`]
//! with the function's real generic decision applied
//! ([`FunctionEmitter::apply_crate_generic_decision`], the one `emit` uses), so
//! union concreteness, erased type parameters, unresolved classes and `never`
//! are decided by exactly the code that decides them for the emitted crate. A
//! closure's locals are rendered in its owning function's emitter, because the
//! closure body is emitted inside that function and sees its type parameters.
//!
//! "Erased anywhere" is deliberately conservative: a `SmeltList<SmeltUnknown>`
//! counts as erased, so the metric can only under-state typedness.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};
use smelt_hir::{Type, TypeId};
use smelt_mir::{
    BasicBlock, Callee, ClosureId, LocalId, LocalKind, Mir, MirBody, Operand, Place, Rvalue,
    Statement, Terminator, answers_claimed_at_once,
};

use super::FunctionEmitter;
use super::call_sites::{CallSite, Through, for_each_call};
use super::plan::PlannedContext;
use crate::EmitError;
use crate::prepared::PreparedProgram;

/// How typed one value, read or call is in the generated Rust.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum Typedness {
    /// A concrete Rust type with no erased part.
    Concrete,
    /// Carries a type parameter as a real Rust generic, with no erased part.
    Generic,
    /// The Rust type mentions the erased runtime value somewhere.
    Erased,
}

/// Counts of one kind, by typedness.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct KindCounts {
    /// Concrete entries.
    pub concrete: usize,
    /// Generic entries.
    pub generic: usize,
    /// Erased entries.
    pub erased: usize,
}

impl KindCounts {
    /// Counts with the given concrete, generic and erased entries.
    #[must_use]
    pub const fn new(concrete: usize, generic: usize, erased: usize) -> Self {
        Self {
            concrete,
            generic,
            erased,
        }
    }

    /// Count one entry.
    pub fn add(&mut self, typedness: Typedness) {
        let slot = match typedness {
            Typedness::Concrete => &mut self.concrete,
            Typedness::Generic => &mut self.generic,
            Typedness::Erased => &mut self.erased,
        };
        *slot = slot.saturating_add(1);
    }

    /// Add another set of counts.
    pub fn merge(&mut self, other: Self) {
        self.concrete = self.concrete.saturating_add(other.concrete);
        self.generic = self.generic.saturating_add(other.generic);
        self.erased = self.erased.saturating_add(other.erased);
    }

    /// Concrete plus generic.
    #[must_use]
    pub const fn typed(self) -> usize {
        self.concrete.saturating_add(self.generic)
    }

    /// Every entry.
    #[must_use]
    pub const fn total(self) -> usize {
        self.typed().saturating_add(self.erased)
    }
}

/// Counts of every kind for one file (or a whole corpus).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct TypednessCounts {
    /// Locals of functions and closures.
    pub values: KindCounts,
    /// Property and element reads.
    pub reads: KindCounts,
    /// Call terminators.
    pub calls: KindCounts,
}

impl TypednessCounts {
    /// Add another file's counts.
    pub fn merge(&mut self, other: Self) {
        self.values.merge(other.values);
        self.reads.merge(other.reads);
        self.calls.merge(other.calls);
    }
}

/// Typedness of a lowered crate: per source file, and the total.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct TypednessMeasurement {
    /// Counts per source path (as MIR records it), sorted.
    pub files: BTreeMap<String, TypednessCounts>,
}

impl TypednessMeasurement {
    /// The sum over every file.
    #[must_use]
    pub fn total(&self) -> TypednessCounts {
        let mut total = TypednessCounts::default();
        for counts in self.files.values() {
            total.merge(*counts);
        }
        total
    }
}

/// Measure the typedness of optimized MIR; see the module docs.
pub(crate) fn measure(program: &PreparedProgram<'_>) -> Result<TypednessMeasurement, EmitError> {
    let context = PlannedContext::for_reading(program)?;
    let mut measurement = TypednessMeasurement::default();
    for_each_body(program.mir(), &context, |emitter, body, file| {
        let counts = measurement.files.entry(file.to_owned()).or_default();
        measure_body(emitter, body, counts);
        Ok(())
    })?;
    Ok(measurement)
}

/// Visit every body the crate emits with the emitter its types render in and
/// the source file it is counted under.
///
/// A closure's body is emitted inside the function that creates it, so it is
/// visited right after that function, with that function's emitter and file.
pub(super) fn for_each_body(
    mir: &Mir,
    context: &PlannedContext,
    mut visit: impl FnMut(&FunctionEmitter<'_>, MirBody<'_>, &str) -> Result<(), EmitError>,
) -> Result<(), EmitError> {
    let owners = closure_owners(mir);
    for (index, function) in mir.functions.iter().enumerate() {
        let mut emitter = FunctionEmitter::new(mir, context, function)?;
        emitter.apply_crate_generic_decision();
        let file = body_file(mir, function.as_mir_body());
        visit(&emitter, function.as_mir_body(), &file)?;
        for closure in mir
            .closures
            .iter()
            .filter(|closure| owners.get(&closure.id) == Some(&index))
        {
            visit(&emitter, closure.as_mir_body(), &file)?;
        }
    }
    // Closures whose owner could not be found (none in well-formed MIR) are
    // visited in a context with no type parameters in scope. A function item's
    // declared value is not of the program: it is what untyped code calls.
    if let Some(first) = mir.functions.first() {
        let mut emitter = FunctionEmitter::new(mir, context, first)?;
        emitter.erase_own_generics();
        for closure in mir
            .closures
            .iter()
            .filter(|closure| !owners.contains_key(&closure.id))
            .filter(|closure| !mir.is_declared_value(closure))
        {
            let body = closure.as_mir_body();
            visit(&emitter, body, &body_file(mir, body))?;
        }
    }
    Ok(())
}

/// Count one body's values, reads and calls into `counts`.
fn measure_body(emitter: &FunctionEmitter<'_>, body: MirBody<'_>, counts: &mut TypednessCounts) {
    for_each_call(body, |site| {
        if let Some(typedness) = counted_call(emitter, body, &site) {
            counts.calls.add(typedness);
        }
    });
    for_each_value(body, |local| {
        if let Some(decl) = body.local_decl(local) {
            counts.values.add(emitter.typedness_of(decl.ty));
        }
    });
    for_each_read(body.blocks, |read| {
        if let Some(typedness) = counted_read(emitter, body, read) {
            counts.reads.add(typedness);
        }
    });
}

/// Visit every value of a body the metric counts.
///
/// A temporary nothing defines or reads is never declared in the emitted Rust
/// (codegen writes a `let` at a local's definition), so it is not a value of
/// the program. Optimization passes leave such declarations behind
/// (`LetTempElision` retargets a temporary's definition to the binding it was
/// moved into). Nor is one whose value is read where its call is written
/// ([`answers_claimed_at_once`]). User bindings and parameters are always counted.
pub(super) fn for_each_value(body: MirBody<'_>, mut visit: impl FnMut(LocalId)) {
    let referenced = referenced_locals(body.blocks);
    let claimed = answers_claimed_at_once(body.view());
    for (index, decl) in body.locals.iter().enumerate() {
        let Ok(id) = u32::try_from(index).map(LocalId) else {
            continue;
        };
        if decl.kind != LocalKind::Temp || referenced.contains(&id) && !claimed.contains_key(&id) {
            visit(id);
        }
    }
}

/// A property or element read of a body.
#[derive(Clone, Copy)]
pub(super) enum ReadSite<'mir> {
    /// An operand that may be a projection ([`projected_read`]).
    Operand(&'mir Operand),
    /// An assignment whose value is a property read, by the local it lands in.
    Assigned(LocalId),
    /// A member access through a type parameter's bound: `BoundField` (a
    /// `BoundMethod` is a call, `call_sites`).
    Bound {
        /// The local the member lands in.
        dest: LocalId,
        /// The value of the bounded type parameter.
        receiver: &'mir Operand,
    },
}

/// Visit every operand and assignment of a body that can be a read.
pub(super) fn for_each_read(blocks: &[BasicBlock], mut visit: impl FnMut(ReadSite<'_>)) {
    for block in blocks {
        for statement in &block.statements {
            for_each_statement_operand(statement, &mut |operand| visit(ReadSite::Operand(operand)));
            let (Some(dest), Some(value)) = (statement.assigned_local(), statement.value()) else {
                continue;
            };
            if is_property_read(value) {
                visit(ReadSite::Assigned(dest));
            }
            if let Rvalue::BoundField { receiver, .. } = value {
                visit(ReadSite::Bound { dest, receiver });
            }
        }
        if let Some(terminator) = &block.terminator {
            for_each_terminator_operand(terminator, &mut |operand| {
                visit(ReadSite::Operand(operand));
            });
        }
    }
}

/// Visit the operands of a statement.
fn for_each_statement_operand(statement: &Statement, read: &mut impl FnMut(&Operand)) {
    match statement {
        Statement::Assign { value, .. } | Statement::AssignPlace { value, .. } => {
            value.reads(&mut *read);
        }
        Statement::DictEntryUpdate {
            index,
            default,
            value,
            ..
        } => {
            read(index);
            read(default);
            value.reads(&mut *read);
        }
        Statement::StorageLive(_) => {}
    }
}

/// Visit the operands of a terminator.
fn for_each_terminator_operand(terminator: &Terminator, read: &mut impl FnMut(&Operand)) {
    match terminator {
        Terminator::Call { callee, args, .. } => {
            match callee {
                Callee::Indirect(operand) => read(operand),
                Callee::Op(op, _) => op.reads(&mut *read),
                Callee::Static(_, _) | Callee::Builtin(_) | Callee::BaseInit(_) => {}
            }
            args.iter().for_each(read);
        }
        Terminator::Await {
            future: operand, ..
        }
        | Terminator::Switch { cond: operand, .. }
        | Terminator::Match {
            scrutinee: operand, ..
        }
        | Terminator::Return(operand)
        | Terminator::Throw(operand) => read(operand),
        Terminator::Goto(_) => {}
    }
}

/// How the metric classifies a read; `None` for an operand that reads no
/// property or element.
///
/// A member read through a bound is as typed as both its result and its
/// receiver: through the bound's trait the receiver is a generic, and where the
/// parameter erased it is the dynamic carrier.
pub(super) fn counted_read(
    emitter: &FunctionEmitter<'_>,
    body: MirBody<'_>,
    read: ReadSite<'_>,
) -> Option<Typedness> {
    let local_ty = |local: LocalId| body.local_decl(local).map(|decl| decl.ty);
    match read {
        ReadSite::Operand(operand) => projected_read(emitter, operand, &local_ty),
        ReadSite::Assigned(dest) => local_ty(dest).map(|ty| emitter.typedness_of(ty)),
        ReadSite::Bound { dest, receiver } => {
            let result = local_ty(dest).map_or(Typedness::Erased, |ty| emitter.typedness_of(ty));
            let through = receiver
                .local()
                .and_then(local_ty)
                .map_or(Typedness::Concrete, |ty| emitter.typedness_of(ty));
            Some(result.max(through))
        }
    }
}

/// How the metric classifies a call: the worse of its result and the value it
/// goes through; `None` for a call the metric does not count
/// ([`super::call_sites`]).
pub(super) fn counted_call(
    emitter: &FunctionEmitter<'_>,
    body: MirBody<'_>,
    site: &CallSite<'_>,
) -> Option<Typedness> {
    let local_ty = |local: LocalId| body.local_decl(local).map(|decl| decl.ty);
    let whole_local = |operand: &Operand| {
        operand
            .local()
            .and_then(local_ty)
            .map(|ty| emitter.typedness_of(ty))
    };
    let through = match site.counted? {
        Through::Nothing => None,
        Through::Local(value) => whole_local(value),
        Through::Projected(value) => {
            whole_local(value).or_else(|| projected_read(emitter, value, &local_ty))
        }
    };
    let result = site
        .dest
        .and_then(local_ty)
        .map_or(Typedness::Erased, |ty| emitter.typedness_of(ty));
    Some(result.max(through.unwrap_or(Typedness::Concrete)))
}

/// Every local a body defines or reads: statement destinations,
/// call and await results, exception bindings, and every local an operand or
/// place mentions.
fn referenced_locals(blocks: &[BasicBlock]) -> std::collections::HashSet<LocalId> {
    let mut out = std::collections::HashSet::new();
    for block in blocks {
        for statement in &block.statements {
            out.extend(statement.defs());
            statement.read_locals(|local| {
                out.insert(local);
            });
        }
        if let Some(terminator) = &block.terminator {
            out.extend(terminator.defs());
            terminator.read_locals(|local| {
                out.insert(local);
            });
            if let Terminator::Call { unwind, .. } | Terminator::Await { unwind, .. } = terminator {
                out.extend(unwind.and_then(|handler| handler.exception_local));
            }
        }
    }
    out
}

/// The typedness of an operand that reads a field or element of a local
/// (`base.field`, `base[index]`), or `None` for any other operand.
///
/// Classified by the projected type: the element of a list, set or tuple, the
/// value of a dictionary, the declared type of a class or interface field
/// (with the receiver's type arguments substituted for the owner's
/// parameters). A base whose projection the table cannot answer (an erased
/// receiver, a string) is classified by the base type itself.
fn projected_read(
    emitter: &FunctionEmitter<'_>,
    operand: &Operand,
    local_ty: &impl Fn(LocalId) -> Option<TypeId>,
) -> Option<Typedness> {
    let (Operand::Copy(place) | Operand::Move(place)) = operand else {
        return None;
    };
    let (base, field) = match place {
        Place::Field { base, field } => (*base, Some(*field)),
        Place::Index { base, .. } => (*base, None),
        Place::Local(_) | Place::Global { .. } => return None,
    };
    let base_ty = local_ty(base)?;
    let projected = emitter.projected_type(base_ty, field);
    Some(projected.map_or_else(
        || emitter.typedness_of(base_ty),
        |types| {
            types
                .into_iter()
                .map(|ty| emitter.typedness_of(ty))
                .max()
                .unwrap_or(Typedness::Concrete)
        },
    ))
}

/// Whether an rvalue reads a property or an element.
fn is_property_read(value: &Rvalue) -> bool {
    matches!(
        value,
        Rvalue::OptionalField { .. }
            | Rvalue::OptionalIndex { .. }
            | Rvalue::ListIndex { .. }
            | Rvalue::TupleIndex { .. }
            | Rvalue::DictGet { .. }
    )
}

/// The source file a body belongs to: its entry block's span file, by path.
pub(super) fn body_file(mir: &Mir, body: MirBody<'_>) -> String {
    body.blocks
        .iter()
        .find(|block| block.id == body.entry)
        .or_else(|| body.blocks.first())
        .and_then(|block| mir.file_paths.get(&block.span.file))
        .cloned()
        .unwrap_or_else(|| "<synthesized>".to_owned())
}

/// Map every closure to the index of the function whose emitted body contains
/// it (directly, or through an enclosing closure).
pub(crate) fn closure_owners(mir: &Mir) -> HashMap<ClosureId, usize> {
    /// The closures a body constructs.
    fn created(blocks: &[BasicBlock]) -> impl Iterator<Item = ClosureId> + '_ {
        blocks.iter().flat_map(|block| {
            block.statements.iter().filter_map(|statement| {
                if let Some(Rvalue::Closure { id, .. }) = statement.value() {
                    Some(*id)
                } else {
                    None
                }
            })
        })
    }
    let mut owners = HashMap::new();
    for (index, function) in mir.functions.iter().enumerate() {
        for id in created(&function.blocks) {
            owners.entry(id).or_insert(index);
        }
    }
    // Nested closures inherit their parent's owner; iterate to a fixpoint.
    loop {
        let mut changed = false;
        for closure in &mir.closures {
            let Some(owner) = owners.get(&closure.id).copied() else {
                continue;
            };
            for id in created(&closure.blocks) {
                if let std::collections::hash_map::Entry::Vacant(entry) = owners.entry(id) {
                    entry.insert(owner);
                    changed = true;
                }
            }
        }
        if !changed {
            return owners;
        }
    }
}

impl FunctionEmitter<'_> {
    /// The type(s) a field (`Some(name)`) or element (`None`) read of a value
    /// of type `base` produces, when the type table answers it.
    pub(super) fn projected_type(
        &self,
        base: TypeId,
        field: Option<smelt_hir::Symbol>,
    ) -> Option<Vec<TypeId>> {
        let base = self.flatten_optional_inner(base);
        match (self.mir.types.get(base)?, field) {
            (Type::List(item) | Type::Set(item), None) => Some(vec![*item]),
            (Type::Tuple(items), None) => Some(items.clone()),
            (Type::Dict(_, value) | Type::JsMap(_, value), _) => Some(vec![*value]),
            (Type::Class { name, args }, Some(field)) => {
                let (params, fields) = crate::classes::find_class(self.mir, *name)
                    .map(|class| (&class.type_params, &class.fields))
                    .or_else(|| {
                        self.mir
                            .interfaces
                            .iter()
                            .find(|interface| interface.name == *name)
                            .map(|interface| (&interface.type_params, &interface.fields))
                    })?;
                let declared = fields.iter().find(|candidate| candidate.name == field)?.ty;
                // A field reads at the receiver's instantiation: its owner's
                // parameters are the receiver's arguments, however deep they
                // sit in the field's type (`swap: () => Pair<T>` read off a
                // `Pair<f64>` is `() => Pair<f64>`, which is what the emitted
                // struct field is). MIR's `generic_records` pass interns the
                // substituted types.
                let substitutions: HashMap<smelt_hir::Symbol, TypeId> = params
                    .iter()
                    .map(|def| def.name)
                    .zip(args.iter().copied())
                    .collect();
                Some(vec![crate::generic_bindings::substitute_existing_type(
                    self.mir,
                    declared,
                    &substitutions,
                )])
            }
            _ => None,
        }
    }

    /// Classify one type as the Rust output renders it in this function.
    pub(crate) fn typedness_of(&self, ty: TypeId) -> Typedness {
        let Ok(rendered) = self.lexical_rust_type(ty, true) else {
            return Typedness::Erased;
        };
        if rendered.spells_erased() {
            Typedness::Erased
        } else if self.type_mentions_param(ty, 0) {
            Typedness::Generic
        } else {
            Typedness::Concrete
        }
    }

    /// Whether `ty` mentions a type parameter anywhere (bounded depth).
    pub(super) fn type_mentions_param(&self, ty: TypeId, depth: usize) -> bool {
        /// Interned types are trees, but cap the walk defensively.
        const MAX_DEPTH: usize = 64;
        if depth > MAX_DEPTH {
            return false;
        }
        let next = depth.saturating_add(1);
        let any = |items: &[TypeId]| {
            items
                .iter()
                .any(|item| self.type_mentions_param(*item, next))
        };
        match self.mir.types.get(ty) {
            Some(Type::TypeParam { .. }) => true,
            Some(
                Type::List(item) | Type::Set(item) | Type::Optional(item, _) | Type::Future(item),
            ) => self.type_mentions_param(*item, next),
            Some(Type::Dict(key, value) | Type::JsMap(key, value)) => any(&[*key, *value]),
            Some(Type::Tuple(items) | Type::Union(items)) => any(items),
            Some(Type::Class { args, .. }) => any(args),
            Some(Type::Function(function)) => {
                any(&function.params) || self.type_mentions_param(function.return_ty, next)
            }
            Some(Type::Generator {
                yield_ty,
                return_ty,
                next_ty,
                ..
            }) => any(&[*yield_ty, *return_ty, *next_ty]),
            Some(Type::GeneratorResult {
                yield_ty,
                return_ty,
            }) => any(&[*yield_ty, *return_ty]),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kind_counts_add_and_total() {
        let mut counts = KindCounts::default();
        counts.add(Typedness::Concrete);
        counts.add(Typedness::Generic);
        counts.add(Typedness::Erased);
        counts.add(Typedness::Erased);
        assert_eq!(counts.typed(), 2);
        assert_eq!(counts.total(), 4);
    }
}
