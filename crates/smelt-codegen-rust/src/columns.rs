//! Which record types the crate stores as one array per field ([`smelt_mir::columns`]).
//!
//! The pass answers what the program does with the records. The other conditions are about
//! the crate it becomes:
//!
//! - no record of the type is a shared handle, nor reaches a value without a type: a
//!   handle is one object with several names, and a view of an untyped list needs the
//!   records whole;
//! - the cycle collector does not follow the list;
//! - the crate is a program: code outside a library may use the elements in any way;
//! - the names that `soa-rs` makes from the name of the type are free.
#![expect(
    clippy::redundant_pub_crate,
    reason = "the answer is shared by the plan and the emitter"
)]

use std::collections::{HashMap, HashSet};

use smelt_hir::list_layout::ListLayout;
use smelt_hir::{Span, Symbol, Type, TypeId};
use smelt_mir::Mir;
use smelt_mir::columns::{self, Columns};

use crate::CrateKind;
use crate::emitter::EmitContext;
use crate::runtime_demand::Need;

/// What `#[derive(Soars)]` adds to the name of a record for the types it declares.
const DERIVED: [&str; 7] = [
    "Deref",
    "Ref",
    "RefMut",
    "Slices",
    "SlicesMut",
    "Array",
    "SoaRaw",
];

/// How the lists of the program's record types are stored.
#[derive(Debug, Default)]
pub(crate) struct ListStorage {
    /// The types whose lists are columns.
    stored: HashSet<Symbol>,
    /// The types that are marked `@columns` and stay rows.
    refused: Vec<RefusedColumns>,
}

/// A record type that the program marks `@columns` and whose lists stay rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RefusedColumns {
    /// The name of the type.
    pub record: String,
    /// What prevents it, or the declaration where that is no single place.
    pub at: Span,
    /// The reason in words.
    pub why: &'static str,
}

impl ListStorage {
    /// The storage in the crate that `context` describes.
    pub(crate) fn decide(mir: &Mir, context: &EmitContext, kind: CrateKind) -> Self {
        let answer = Columns::of(mir, context.reference_classes());
        trace(mir, &answer);
        let untyped = if answer.stored.is_empty() {
            HashSet::new()
        } else {
            reached(mir, crate::untyped_records::of(mir))
        };
        let prevented = answer.stored.iter().filter_map(|record| {
            let why = if untyped.contains(record) {
                "a record of it, or what holds a list of it, becomes a value without a type"
            } else {
                prevents(mir, context, kind, *record)?
            };
            Some((*record, why))
        });
        let prevented: HashMap<Symbol, &'static str> = prevented.collect();
        let marked = mir.list_layouts.iter();
        let refused = marked.filter_map(|(record, (layout, declared))| {
            let (why, at) = match (answer.kept.get(record), prevented.get(record)) {
                (Some((why, at)), _) => (why.text(), at.unwrap_or(*declared)),
                (None, Some(why)) => (*why, *declared),
                (None, None) if answer.stored.contains(record) => return None,
                (None, None) => (
                    "no list holds it, or it has type parameters, a base class, or methods without a class",
                    *declared,
                ),
            };
            (*layout == ListLayout::Columns).then(|| RefusedColumns {
                record: mir.symbols.get(*record).unwrap_or_default().to_owned(),
                at,
                why,
            })
        });
        let refused = refused.collect();
        let stored = answer.stored.into_iter();
        Self {
            stored: stored
                .filter(|record| !prevented.contains_key(record))
                .collect(),
            refused,
        }
    }

    /// Whether lists of `record` are columns.
    pub(crate) fn has_columns(&self, record: Symbol) -> bool {
        self.stored.contains(&record)
    }

    /// The types marked `@columns` that stay rows.
    pub(crate) fn refused(&self) -> &[RefusedColumns] {
        &self.refused
    }

    /// The record that `ty` is, when its lists are columns.
    pub(crate) fn stored_record(&self, mir: &Mir, ty: TypeId) -> Option<Symbol> {
        match mir.types.get(ty)? {
            Type::Class { name, .. } => self.has_columns(*name).then_some(*name),
            _ => None,
        }
    }
}

/// What of the crate prevents that lists of `record` are columns.
fn prevents(
    mir: &Mir,
    context: &EmitContext,
    kind: CrateKind,
    record: Symbol,
) -> Option<&'static str> {
    if kind == CrateKind::Library {
        return Some("code outside a library may use the records in any way");
    }
    if context.demand().has(Need::PyWide) {
        return Some("a list of the program may hold a value of another type beside its items");
    }
    if is_traced(mir, context, record) {
        return Some("a record of it can be part of a cycle, which the memory management follows");
    }
    (!has_free_names(mir, record))
        .then_some("a name that Smelt would give to a part of it is taken")
}

/// The records of `from` and those that a field of one leads to.
fn reached(mir: &Mir, from: HashSet<Symbol>) -> HashSet<Symbol> {
    let mut pending: Vec<Symbol> = from.iter().copied().collect();
    let mut found = from;
    while let Some(record) = pending.pop() {
        let own = columns::fields_of(mir, record).iter();
        let mut types: Vec<TypeId> = own.map(|field| field.ty).collect();
        let mut seen = HashSet::new();
        while let Some(ty) = types.pop() {
            let Some(kind) = mir.types.get(ty).filter(|_| seen.insert(ty)) else {
                continue;
            };
            if let Type::Class { name, .. } = kind
                && found.insert(*name)
            {
                pending.push(*name);
            }
            types.extend(kind.children());
        }
    }
    found
}

/// Whether the cycle collector follows the lists of `record`: it counts who holds a value
/// by looking at it in place, and a record of columns has no place.
fn is_traced(mir: &Mir, context: &EmitContext, record: Symbol) -> bool {
    mir.types.all().iter().any(|kind| {
        let Type::List(item) = kind else { return false };
        matches!(mir.types.get(*item), Some(Type::Class { name, .. }) if *name == record)
            && mir
                .types
                .lookup(kind)
                .is_some_and(|list| context.cycle_plan().traces(list))
    })
}

/// Whether what `soa-rs` declares for `record` and for each of its fields has a name of
/// its own.
fn has_free_names(mir: &Mir, record: Symbol) -> bool {
    let interfaces = mir.interfaces.iter().map(|own| own.name);
    let classes = mir.classes.iter().map(|own| own.name);
    let types: HashSet<&str> = interfaces
        .chain(classes)
        .filter_map(|name| mir.symbols.get(name))
        .collect();
    let Some(name) = mir.symbols.get(record) else {
        return false;
    };
    let fields: HashSet<&str> = columns::fields_of(mir, record)
        .iter()
        .filter_map(|field| mir.symbols.get(field.name))
        .collect();
    // The derived code names this trait without its path.
    !types.contains("Soars")
        && DERIVED
            .iter()
            .all(|end| !types.contains(format!("{name}{end}").as_str()))
        && fields
            .iter()
            .all(|field| !fields.contains(format!("{field}_mut").as_str()))
}

/// With `SMELT_COLUMNS_TRACE`, writes what was decided for each record type.
fn trace(mir: &Mir, answer: &Columns) {
    if std::env::var_os("SMELT_COLUMNS_TRACE").is_none() {
        return;
    }
    let stored = answer
        .stored
        .iter()
        .map(|record| (record, "columns".to_owned()));
    let kept = answer.kept.iter().map(|(record, (why, at))| {
        let at = at.map_or_else(String::new, |at| format!(" at {}..{}", at.start, at.end));
        (record, format!("rows, {why:?}{at}"))
    });
    for (record, line) in stored.chain(kept) {
        let name = mir.symbols.get(*record).unwrap_or_default();
        #[expect(
            clippy::print_stderr,
            reason = "SMELT_COLUMNS_TRACE is an opt-in developer trace"
        )]
        {
            eprintln!("columns: {name}: {line}");
        }
    }
}
