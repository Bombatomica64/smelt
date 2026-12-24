//! Read a captured variable, or a field of a record, before the statement that
//! may write it.
//!
//! ```text
//! let mut n = 1;
//! let step = |x| { n = 5; x };
//! step(n)            =>   let given = n; step(given)
//! ```
//!
//! The variable lives in a cell the closure shares. Reading it inside the call
//! would keep the cell borrowed while the closure writes it
//! ([`crate::list_borrow::captured_reads`]). JavaScript and Python read each
//! operand before the call, so the value is the same.
//!
//! The same holds for a field of a record, whose cell every name of the object
//! shares: `step(w.n)` where `step` stores `v.n`, and `v` and `w` may be one
//! object, or `v.n = w.n` itself.
//!
//! Runs once, last: copy propagation would put the read back into the call.

use std::collections::{HashMap, HashSet};

use smelt_hir::{Type, TypeId};

use super::Pass;
use crate::list_borrow::{CapturedReads, RecordRead, captured_reads, operand_base};
use crate::type_arguments::substitute_and_intern;
use crate::{
    BasicBlock, BodyKey, LocalDecl, LocalId, LocalInit, LocalKind, Mir, Operand, Place, ReadMut,
    Rvalue, Statement,
};

/// See the module docs.
#[derive(Debug, Default)]
pub struct CapturedOperands;

/// The declared type of each field and getter, by class or record.
type FieldTypes = HashMap<(smelt_hir::Symbol, smelt_hir::Symbol), TypeId>;

impl Pass for CapturedOperands {
    fn run(&self, mir: &mut Mir) -> bool {
        let mut reads = captured_reads(mir);
        if reads.is_empty() {
            return false;
        }
        // Later statements first, so the positions of the earlier ones hold.
        reads.sort_by_key(|read| std::cmp::Reverse(read.site));
        let fields = plain_fields(mir);
        let records = record_field_types(mir, &reads);
        let types = &mir.types;
        let settle = |key: BodyKey, locals: &mut Vec<LocalDecl>, blocks: &mut [BasicBlock]| {
            for read in reads.iter().filter(|read| read.body == key) {
                let ty = |declared: &[LocalDecl], place: &Place| {
                    place_ty(types, &fields, declared, place).or_else(|| {
                        let Place::Field { base, field } = place else {
                            return None;
                        };
                        let record = declared.get(base.index())?.ty;
                        records.get(&(record, *field)).copied()
                    })
                };
                read_first(read, locals, blocks, &ty);
            }
        };
        for function in &mut mir.functions {
            settle(
                BodyKey::Function(function.id),
                &mut function.locals,
                &mut function.blocks,
            );
        }
        for closure in &mut mir.closures {
            settle(
                BodyKey::Closure(closure.id),
                &mut closure.locals,
                &mut closure.blocks,
            );
        }
        true
    }
}

/// The type of what a place reads, given the locals of its body.
type PlaceTypes<'a> = dyn Fn(&[LocalDecl], &Place) -> Option<TypeId> + 'a;

/// Bind every operand of the statement `read` names that reads one of its
/// variables or fields to a local of its own, right before the statement.
fn read_first(
    read: &CapturedReads,
    locals: &mut Vec<LocalDecl>,
    blocks: &mut [BasicBlock],
    ty: &PlaceTypes<'_>,
) {
    let (site, position) = read.site;
    let Some(block) = usize::try_from(site)
        .ok()
        .and_then(|index| blocks.get_mut(index))
    else {
        return;
    };
    let mut first = Vec::new();
    let mut bind = |operand: &mut Operand| {
        let Some(base) = operand_base(operand) else {
            return;
        };
        // A field whose type cannot be stated stays: holding its record would
        // not end the borrow.
        let of_record = matches!(operand, Operand::Copy(place) | Operand::Move(place)
            if matches!(place, Place::Field { field, .. }
                if read.fields.iter().any(|known| known.base == base && known.field == *field))
                && ty(locals, place).is_some());
        if of_record || read.locals.contains(&base) {
            bind_operand(operand, locals, &mut first, ty);
        }
    };
    let at = usize::try_from(position)
        .unwrap_or(usize::MAX)
        .min(block.statements.len());
    if let Some(statement) = block.statements.get_mut(at) {
        let changed_in_place = statement
            .value()
            .and_then(Rvalue::mutated_receiver)
            .cloned();
        statement.reads_mut(|part| {
            if let ReadMut::Operand(operand) = part
                && Some(&*operand) != changed_in_place.as_ref()
            {
                bind(operand);
            }
        });
    } else if let Some(terminator) = &mut block.terminator {
        terminator.reads_mut(bind);
    }
    block.statements.splice(at..at, first);
}

/// Replace `operand` by a new local assigned in `first`. A projection whose
/// type is not known binds the value it projects from.
fn bind_operand(
    operand: &mut Operand,
    locals: &mut Vec<LocalDecl>,
    first: &mut Vec<Statement>,
    ty: &PlaceTypes<'_>,
) {
    let (Operand::Copy(place) | Operand::Move(place)) = operand else {
        return;
    };
    let base = match place {
        Place::Local(base) | Place::Field { base, .. } | Place::Index { base, .. } => *base,
        Place::Global { .. } => return,
    };
    let known = ty(locals, place);
    let read = if known.is_some() {
        place.clone()
    } else {
        Place::Local(base)
    };
    let Some(declared) = locals.get(base.index()).cloned() else {
        return;
    };
    let Ok(id) = u32::try_from(locals.len()) else {
        return;
    };
    let held = LocalId(id);
    locals.push(LocalDecl {
        kind: LocalKind::Temp,
        init: LocalInit::Definite,
        ty: known.unwrap_or(declared.ty),
        ..declared
    });
    first.push(Statement::Assign {
        dest: held,
        value: Rvalue::Use(Operand::Copy(read)),
    });
    if known.is_some() {
        *operand = Operand::Copy(Place::Local(held));
    } else if let Place::Field { base: from, .. } | Place::Index { base: from, .. } = place {
        *from = held;
    }
}

/// The type of what `place` reads, where the declaration alone says it.
fn place_ty(
    types: &smelt_hir::TypeInterner,
    fields: &FieldTypes,
    locals: &[LocalDecl],
    place: &Place,
) -> Option<TypeId> {
    let local = |local: &LocalId| locals.get(local.index()).map(|decl| decl.ty);
    match place {
        Place::Local(read) => local(read),
        Place::Index { base, .. } => {
            if let Type::List(item) = types.get(local(base)?)? {
                Some(*item)
            } else {
                None
            }
        }
        Place::Field { base, field } => {
            if let Type::Class { name, .. } = types.get(local(base)?)? {
                fields.get(&(*name, *field)).copied()
            } else {
                None
            }
        }
        Place::Global { .. } => None,
    }
}

/// The type of each record field `reads` names, by the type of the record.
fn record_field_types(
    mir: &mut Mir,
    reads: &[CapturedReads],
) -> HashMap<(TypeId, smelt_hir::Symbol), TypeId> {
    let wanted: HashSet<RecordRead> = reads
        .iter()
        .flat_map(|read| read.fields.iter().copied())
        .collect();
    wanted
        .into_iter()
        .filter_map(|read| {
            let ty = record_field_type(mir, read.record, read.field)?;
            Some(((read.record, read.field), ty))
        })
        .collect()
}

/// The type a value of type `record` has its member `field` at: as the class or
/// interface declares it, or the one it inherits it from, with the type
/// arguments on the way filled in.
fn record_field_type(mir: &mut Mir, record: TypeId, field: smelt_hir::Symbol) -> Option<TypeId> {
    let held = smelt_hir::type_normalize::peel_optional(&mir.types, record).0;
    let Some(Type::Class { name, args }) = mir.types.get(held) else {
        return None;
    };
    let mut pending = vec![(*name, args.clone())];
    let mut seen = HashSet::new();
    while let Some((owner, arguments)) = pending.pop() {
        if !seen.insert(owner) {
            continue;
        }
        let shape = Shape::of(mir, owner, field)?;
        if shape.params.len() != arguments.len() {
            return None;
        }
        let bound: HashMap<_, _> = shape.params.into_iter().zip(arguments).collect();
        if let Some(declared) = shape.member {
            return Some(substitute_and_intern(&mut mir.types, declared, &bound));
        }
        for (parent, given) in shape.parents {
            let given = given
                .into_iter()
                .map(|arg| substitute_and_intern(&mut mir.types, arg, &bound))
                .collect();
            pending.push((parent, given));
        }
    }
    None
}

/// What [`record_field_type`] asks of one class or interface.
struct Shape {
    /// Its type parameters.
    params: Vec<smelt_hir::Symbol>,
    /// The type it declares the member at, if it does.
    member: Option<TypeId>,
    /// What it inherits from, with the type arguments given.
    parents: Vec<(smelt_hir::Symbol, Vec<TypeId>)>,
}

impl Shape {
    /// The class or interface `owner`, asked about its member `field`.
    fn of(mir: &Mir, owner: smelt_hir::Symbol, field: smelt_hir::Symbol) -> Option<Self> {
        if let Some(class) = mir.classes.iter().find(|class| class.name == owner) {
            let getter = class
                .descriptors
                .iter()
                .find(|member| member.name == field && member.getter.is_some())
                .map(|member| member.read_ty);
            let declared = class
                .fields
                .iter()
                .find(|member| member.name == field)
                .map(|member| member.ty);
            let first = class.base.map(|base| (base, class.base_args.clone()));
            let others = class.extra_bases.iter().map(|base| (*base, Vec::new()));
            return Some(Self {
                params: class.type_params.iter().map(|param| param.name).collect(),
                member: getter.or(declared),
                parents: first.into_iter().chain(others).collect(),
            });
        }
        let interface = mir.interfaces.iter().find(|record| record.name == owner)?;
        Some(Self {
            params: interface
                .type_params
                .iter()
                .map(|param| param.name)
                .collect(),
            member: interface
                .fields
                .iter()
                .find(|member| member.name == field)
                .map(|member| member.ty),
            parents: interface
                .extends
                .iter()
                .map(|heritage| (heritage.parent, heritage.args.clone()))
                .collect(),
        })
    }
}

/// The fields and getters of the classes and records without type parameters.
/// A getter's answer is held like any operand: it may write a variable a later
/// operand reads.
fn plain_fields(mir: &Mir) -> FieldTypes {
    let getters = mir
        .classes
        .iter()
        .filter(|class| class.type_params.is_empty())
        .flat_map(|class| {
            class
                .descriptors
                .iter()
                .filter(|member| member.getter.is_some())
                .map(|member| ((class.name, member.name), member.read_ty))
        });
    let classes = mir
        .classes
        .iter()
        .filter(|class| class.type_params.is_empty())
        .map(|class| (class.name, &class.fields));
    let records = mir
        .interfaces
        .iter()
        .filter(|record| record.type_params.is_empty())
        .map(|record| (record.name, &record.fields));
    classes
        .chain(records)
        .flat_map(|(owner, fields)| {
            fields
                .iter()
                .map(move |field| ((owner, field.name), field.ty))
        })
        .filter(|(key, _)| !mir.accessor_fields.contains(key))
        .chain(getters)
        .collect()
}

#[cfg(test)]
mod tests {
    //! An argument is read before the call only where a closure writes its
    //! variable.

    use crate::list_borrow::captured_reads;
    use crate::{format_compact, lower_hir, opt};
    use smelt_frontend_ts::{HirCtx, to_hir};
    use smelt_hir::FileId;

    /// What the pass made of one program.
    struct Optimized {
        /// The optimized MIR.
        text: String,
        /// How many statements still read a variable their call writes.
        left: usize,
    }

    /// A function that calls `step` with `body` as `call` says, optimized.
    fn optimized(body: &str, call: &str) -> Result<Optimized, String> {
        let source = format!(
            "export function f(): number {{\n\
             \x20 let n = 1; let other = 2;\n\
             \x20 const step = (x: number): number => {{ {body} }};\n\
             \x20 const got = {call};\n\
             \x20 return got + other + n;\n\
             }}\n"
        );
        let mut ctx = HirCtx::new();
        to_hir(&source, FileId(0), &mut ctx).map_err(|error| format!("{error:?}"))?;
        let mut mir = lower_hir(&ctx.krate).map_err(|errors| format!("{errors:?}"))?;
        opt::optimize(&mut mir);
        Ok(Optimized {
            text: format_compact(&mir),
            left: captured_reads(&mir).len(),
        })
    }

    #[test]
    fn a_variable_the_callee_writes_is_read_before_the_call() -> Result<(), String> {
        let written = optimized("n = 5; return x;", "step(n)")?;
        let read_only = optimized("return x + n;", "step(n)")?;
        let reads_in_call = |text: &str| text.contains("(copy %1)");
        if written.left == 0 && !reads_in_call(&written.text) && reads_in_call(&read_only.text) {
            Ok(())
        } else {
            Err(format!("{}\n{}", written.text, read_only.text))
        }
    }

    /// How many statements of `source` read a field of a record they may store
    /// into: before the pass, and after it.
    fn stored_reads(source: &str) -> Result<(usize, usize), String> {
        let mut ctx = HirCtx::new();
        to_hir(source, FileId(0), &mut ctx).map_err(|error| format!("{error:?}"))?;
        let mut mir = lower_hir(&ctx.krate).map_err(|errors| format!("{errors:?}"))?;
        let before = field_reads(&mir);
        opt::optimize(&mut mir);
        Ok((before, field_reads(&mir)))
    }

    /// How many statements of `mir` read a field of a record they may store
    /// into.
    fn field_reads(mir: &crate::Mir) -> usize {
        captured_reads(mir)
            .iter()
            .filter(|read| !read.fields.is_empty())
            .count()
    }

    #[test]
    fn a_field_the_callee_may_store_into_is_read_before_the_call() -> Result<(), String> {
        let types = "interface One { n: number; s: string }\n\
             interface Left { a: number }\n\
             interface Right { b: number }\n\
             interface Both { a: number; b: number }\n\
             interface Far { z: number }\n";
        for (program, stored) in [
            // One type, two names.
            (
                "function f(o: One, a: number): number { o.n = 5; return a; }\n\
              export function g(v: One, w: One): number { return f(v, w.n); }",
                true,
            ),
            // The store is two calls down.
            (
                "function h(o: One): void { o.n = 5; }\n\
              function f(o: One, a: number): number { h(o); return a; }\n\
              export function g(v: One, w: One): number { return f(v, w.n); }",
                true,
            ),
            // Two views of `Both` with no member in common.
            (
                "function f(o: Left, a: number): number { o.a = 5; return a; }\n\
              export function g(v: Left, w: Right): number { return f(v, w.b); }",
                true,
            ),
            // The statement stores itself.
            (
                "export function g(v: One, w: One): void { v.n = w.n; }",
                true,
            ),
            // No object is both.
            (
                "function f(o: Far, a: number): number { o.z = 5; return a; }\n\
              export function g(v: Far, w: One): number { return f(v, w.n); }",
                false,
            ),
            // Nothing is stored.
            (
                "function f(o: One, a: number): number { return o.n + a; }\n\
              export function g(v: One, w: One): number { return f(v, w.n); }",
                false,
            ),
        ] {
            let (before, after) = stored_reads(&format!("{types}{program}\n"))?;
            if (before > 0) != stored || after != 0 {
                return Err(format!("{before} before, {after} after: {program}"));
            }
        }
        Ok(())
    }
}
