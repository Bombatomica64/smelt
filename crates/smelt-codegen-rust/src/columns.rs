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

use std::collections::HashSet;

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::Mir;
use smelt_mir::columns::Columns;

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

/// The record types of `mir` whose lists are stored as columns in the crate that `context`
/// describes.
pub(crate) fn decide(mir: &Mir, context: &EmitContext, kind: CrateKind) -> HashSet<Symbol> {
    // A Python list may hold a value of another type beside its items.
    if kind == CrateKind::Library || context.demand().has(Need::PyWide) {
        return HashSet::new();
    }
    let answer = Columns::of(mir, context.reference_classes());
    trace(mir, &answer);
    let mut stored: HashSet<Symbol> = answer.stored.into_iter().collect();
    if stored.is_empty() {
        return stored;
    }
    let untyped = reached(mir, crate::untyped_records::of(mir));
    let interfaces = mir.interfaces.iter().map(|own| own.name);
    let classes = mir.classes.iter().map(|own| own.name);
    let types: HashSet<&str> = interfaces
        .chain(classes)
        .filter_map(|name| mir.symbols.get(name))
        .collect();
    stored.retain(|record| {
        !untyped.contains(record)
            && !is_traced(mir, context, *record)
            && has_free_names(mir, *record, &types)
    });
    stored
}

/// The records of `from` and those that a field of one leads to.
fn reached(mir: &Mir, from: HashSet<Symbol>) -> HashSet<Symbol> {
    let mut pending: Vec<Symbol> = from.iter().copied().collect();
    let mut found = from;
    while let Some(record) = pending.pop() {
        let own = mir.interface_named(record).map(|own| &own.fields);
        let class = mir.class_named(record).map(|own| &own.fields);
        let mut types: Vec<TypeId> = own
            .into_iter()
            .chain(class)
            .flatten()
            .map(|field| field.ty)
            .collect();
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

/// Whether what `soa-rs` declares for `record` has names of its own among `types`, and
/// for each of its fields.
fn has_free_names(mir: &Mir, record: Symbol, types: &HashSet<&str>) -> bool {
    let (Some(name), Some(own)) = (mir.symbols.get(record), mir.interface_named(record)) else {
        return false;
    };
    let fields: HashSet<&str> = own
        .fields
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

/// The record that `ty` is, when its lists are among the `stored`.
pub(crate) fn stored_record(mir: &Mir, stored: &HashSet<Symbol>, ty: TypeId) -> Option<Symbol> {
    match mir.types.get(ty)? {
        Type::Class { name, .. } => stored.contains(name).then_some(*name),
        _ => None,
    }
}
