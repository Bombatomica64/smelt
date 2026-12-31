//! The cell of a reference record: what the handle `Name(Rc<NameShared>)` shares.
//!
//! JavaScript hands one object to everyone who holds it, so a record that is written
//! after it is made lives in a shared cell. A field whose Rust type is `Copy` needs no
//! borrow to be read or written, and has a [`std::cell::Cell`] of its own; the others
//! share one `RefCell`:
//!
//! ```text
//! struct Item(Rc<ItemShared>);
//! struct ItemShared { count: Cell<f64>, smelt_rest: RefCell<ItemInner> }
//! struct ItemInner { label: JsString }
//! ```
//!
//! `ItemShared` lends its `RefCell` as its `Deref` target, so `item.0.borrow().label`
//! reads a field that is not `Copy` whatever the record's form is. A record with no
//! `Copy` field is that `RefCell` alone (`type ItemShared = RefCell<ItemInner>`), and
//! one with only `Copy` fields has none.
//!
//! [`CellFields`] decides which fields have a cell of their own, and [`read_place`],
//! [`held_place`] and [`store`] spell the access.
//!
//! A field is `Copy` when its type is, whatever the type arguments of the record are:
//! one of a type parameter `T` stays in the `RefCell`, since `T` may be anything, and
//! an optional number is `Copy` as `Option<f64>` is. A field that is more than its value
//! (stored with its presence, or an accessor) stays there too.
#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-visible items are shared with the crate root and the emitter shards"
)]

use std::collections::{HashMap, HashSet};

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::{Mir, MirField};

use crate::EmitError;
use crate::emitter::{EmitContext, FunctionEmitter};
use crate::rust::CodeWriter;
use crate::type_substitution::TypeSubstitution;

/// The field of a split cell that shares one `RefCell` among the fields that are not
/// `Copy`.
const REST: &str = "smelt_rest";

/// The Rust type of the cell of the record `name` at the arguments `args` (`<T>`, or
/// nothing).
pub(crate) fn cell_type(name: &str, args: &str) -> String {
    format!("{name}Shared{args}")
}

/// A new cell, shared by the handles that will be cloned from the first one, whose
/// content is `cell` ([`literal`], [`default_literal`]).
pub(crate) fn new_shared_cell(cell: &str) -> String {
    format!("::std::rc::Rc::new({cell})")
}

/// The cell of a record of the type `name` that holds its default.
pub(crate) fn default_literal(name: &str) -> String {
    format!("{name}Shared::default()")
}

/// Whether a value of `ty` lowers to a `Copy` Rust type: a number, a boolean, `null` or
/// `undefined`, and an optional or a tuple of such values.
pub(crate) fn is_copy(mir: &Mir, ty: TypeId) -> bool {
    match mir.types.get(ty) {
        Some(
            Type::Bool
            | Type::Int
            | Type::Float
            | Type::FixedInt(_)
            | Type::Variants(_)
            | Type::None(_),
        ) => true,
        Some(Type::Optional(item, _)) => is_copy(mir, *item),
        Some(Type::Tuple(items)) => items.iter().all(|item| is_copy(mir, *item)),
        _ => false,
    }
}

/// How one record's fields are stored.
#[derive(Debug)]
struct Split {
    /// The fields with a `Cell` of their own.
    cells: HashSet<Symbol>,
    /// Whether anything else is in the record.
    has_rest: bool,
}

/// The fields of the program's reference records that have a `Cell` of their own.
#[derive(Debug, Default)]
pub(crate) struct CellFields(HashMap<Symbol, Split>);

impl CellFields {
    /// Those of the `records`, each with whether it carries more than its fields.
    pub(crate) fn plan(mir: &Mir, records: impl Iterator<Item = (Symbol, bool)>) -> Self {
        Self(
            records
                .filter_map(|(record, has_more)| {
                    let fields = record_fields(mir, record)?;
                    let cells: HashSet<Symbol> = fields
                        .iter()
                        .filter(|field| {
                            is_copy(mir, field.ty)
                                && !crate::presence_storage::is_presence_field(
                                    mir, record, field.name,
                                )
                                && !crate::accessor_prelude::is_accessor_field(
                                    mir, record, field.name,
                                )
                        })
                        .map(|field| field.name)
                        .collect();
                    let has_rest = has_more || cells.len() < fields.len();
                    (!cells.is_empty()).then_some((record, Split { cells, has_rest }))
                })
                .collect(),
        )
    }

    /// Whether the property `field` of `record` has a `Cell` of its own.
    pub(crate) fn holds(&self, record: Symbol, field: Symbol) -> bool {
        self.0
            .get(&record)
            .is_some_and(|split| split.cells.contains(&field))
    }

    /// Whether some field of `record` has a `Cell` of its own.
    pub(crate) fn splits(&self, record: Symbol) -> bool {
        self.0.contains_key(&record)
    }

    /// Whether `record` has a `RefCell`: something in it is not in a `Cell` of its own.
    pub(crate) fn has_rest(&self, record: Symbol) -> bool {
        self.0.get(&record).is_none_or(|split| split.has_rest)
    }
}

/// The fields a value of `record` stores.
fn record_fields(mir: &Mir, record: Symbol) -> Option<Vec<MirField>> {
    if let Some(class) = crate::classes::find_class(mir, record) {
        return Some(crate::classes::effective_class_fields(mir, class));
    }
    mir.interfaces
        .iter()
        .find(|interface| interface.name == record)
        .map(|interface| crate::classes::effective_interface_fields(mir, interface))
}

/// Where the value of `field` of a `record` whose cell is `cell` is read: a place in a
/// borrow of the `RefCell`, or the value its own `Cell` answers.
pub(crate) fn read_place(
    mir: &Mir,
    context: &EmitContext,
    record: Symbol,
    cell: &str,
    field: Symbol,
) -> String {
    held_place(
        mir,
        context,
        record,
        (cell, &format!("{cell}.borrow()")),
        field,
    )
}

/// [`read_place`] where the statements around it hold a borrow of the cell in `guard`
/// ([`hold`]).
pub(crate) fn held_place(
    mir: &Mir,
    context: &EmitContext,
    record: Symbol,
    (cell, guard): (&str, &str),
    field: Symbol,
) -> String {
    let name = context.names().field_text(mir, field);
    if context.cell_fields().holds(record, field) {
        format!("{cell}.{name}.get()")
    } else {
        format!("{guard}.{name}")
    }
}

/// The statement that binds `guard` to a borrow of `cell`, for [`held_place`]; nothing
/// for a `record` with no `RefCell`.
pub(crate) fn hold(context: &EmitContext, record: Symbol, cell: &str, guard: &str) -> String {
    if context.cell_fields().has_rest(record) {
        format!("let {guard} = {cell}.borrow();")
    } else {
        String::new()
    }
}

/// The statement storing `value` in `field` of a `record` whose cell is `cell`.
pub(crate) fn store(
    mir: &Mir,
    context: &EmitContext,
    record: Symbol,
    cell: &str,
    (field, value): (Symbol, &str),
) -> String {
    let name = context.names().field_text(mir, field);
    if context.cell_fields().holds(record, field) {
        format!("{cell}.{name}.set({value});")
    } else {
        format!("{cell}.borrow_mut().{name} = {value};")
    }
}

/// The cell of a new `record` of the type `name`, from the initializers of its fields
/// (`"name: value"`).
pub(crate) fn literal(
    mir: &Mir,
    context: &EmitContext,
    record: Symbol,
    name: &str,
    parts: &[String],
) -> String {
    let cells = context.cell_fields();
    let names: HashSet<String> = cells
        .0
        .get(&record)
        .into_iter()
        .flat_map(|split| &split.cells)
        .map(|field| context.names().field_text(mir, *field))
        .collect();
    let (own, rest): (Vec<_>, Vec<_>) = parts.iter().partition(|part| {
        part.split_once(':')
            .is_some_and(|(field, _)| names.contains(field.trim()))
    });
    let rest = rest.into_iter().map(String::as_str).collect::<Vec<_>>();
    let rest = format!(
        "::std::cell::RefCell::new({name}Inner {{ {} }})",
        rest.join(", ")
    );
    if names.is_empty() {
        return rest;
    }
    let mut fields: Vec<String> = own
        .into_iter()
        .filter_map(|part| part.split_once(':'))
        .map(|(field, value)| format!("{field}: ::std::cell::Cell::new({})", value.trim()))
        .collect();
    if cells.has_rest(record) {
        fields.push(format!("{REST}: {rest}"));
    }
    format!("{name}Shared {{ {} }}", fields.join(", "))
}

/// How the cycle collector (`crate::cycle_collection`) goes through the split cell of the
/// record type `name`: a `Copy` field owns nothing.
pub(crate) fn trace_impl(name: &str, impl_generics: &str, args: &str) -> String {
    format!(
        "impl{impl_generics} SmeltCcCell for {name}Shared{args} {{\n    fn smelt_cc_cell_edges(&self, smelt_cc: &mut SmeltCcEdges) -> bool {{ self.{REST}.smelt_cc_cell_edges(smelt_cc) }}\n    fn smelt_cc_cell_clear(&self, smelt_sink: &mut SmeltCcSink) {{ self.{REST}.smelt_cc_cell_clear(smelt_sink); }}\n    fn smelt_cc_cell_may_have_edges(&self) -> bool {{ self.{REST}.smelt_cc_cell_may_have_edges() }}\n}}\n"
    )
}

/// What the items of a cell are written with.
pub(crate) struct Shape<'text> {
    /// The record.
    pub(crate) record: Symbol,
    /// Its Rust type.
    pub(crate) name: &'text str,
    /// Its generic parameters where it is declared, where it is used, and on an `impl`.
    pub(crate) generics: (&'text str, &'text str, &'text str),
    /// The type parameters in scope.
    pub(crate) scope: &'text HashSet<Symbol>,
    /// Whether its fields print themselves for `Debug`.
    pub(crate) prints: bool,
}

/// Writes the type of a cell and what the rest of the program asks of it.
pub(crate) fn emit_items(
    writer: &mut CodeWriter,
    mir: &Mir,
    context: &EmitContext,
    shape: &Shape<'_>,
    fields: &[MirField],
) -> Result<(), EmitError> {
    let Shape {
        record,
        name,
        generics: (params, args, impl_params),
        scope,
        prints,
    } = *shape;
    let plan = context.cell_fields();
    let shared = format!("{name}Shared");
    if !plan.splits(record) {
        writer.line("#[allow(dead_code)]");
        writer.line(format!(
            "type {shared}{params} = ::std::cell::RefCell<{name}Inner{args}>;"
        ));
        return Ok(());
    }
    let has_rest = plan.has_rest(record);
    let mut declared = Vec::new();
    let mut defaults = Vec::new();
    let mut copied = Vec::new();
    let mut printed = Vec::new();
    for field in fields {
        let text = context.names().field_text(mir, field.name);
        if !plan.holds(record, field.name) {
            printed.push(format!(".field({text:?}, &smelt_rest.{text})"));
            continue;
        }
        let substitution = TypeSubstitution::lexical(scope);
        let ty = FunctionEmitter::type_text_for_with_scoped_type_params(
            mir,
            context,
            field.ty,
            &substitution,
        )?;
        let value = FunctionEmitter::absent_member_value_for(mir, context, field, &substitution)?;
        declared.push(format!("{text}: ::std::cell::Cell<{ty}>,"));
        defaults.push(format!(
            "{text}: ::std::cell::Cell::new({})",
            value.delimited()
        ));
        copied.push(format!("self.{text}.swap(&smelt_other.{text});"));
        printed.push(format!(".field({text:?}, &self.{text}.get())"));
    }
    if has_rest {
        declared.push(format!("{REST}: ::std::cell::RefCell<{name}Inner{args}>,"));
        defaults.push(format!("{REST}: ::std::default::Default::default()"));
        copied.push(format!("self.{REST}.swap(&smelt_other.{REST});"));
    }
    writer.line("#[allow(dead_code)]");
    writer.block(format!("struct {shared}{params}"), |block| {
        for line in declared {
            block.line(line);
        }
    });
    if has_rest {
        writer.line(format!("impl{impl_params} ::std::ops::Deref for {shared}{args} {{ type Target = ::std::cell::RefCell<{name}Inner{args}>; fn deref(&self) -> &Self::Target {{ &self.{REST} }} }}"));
    }
    writer.line(format!(
        "impl{impl_params} Default for {shared}{args} {{ fn default() -> Self {{ Self {{ {} }} }} }}",
        defaults.join(", ")
    ));
    // The conversion of an object that holds itself fills the record it lent meanwhile
    // (`crate::reference_origin`).
    writer.line(format!(
        "#[allow(dead_code)]\nimpl{impl_params} {shared}{args} {{ fn swap(&self, smelt_other: &Self) {{ {} }} }}",
        copied.join(" ")
    ));
    if prints {
        let hold = if has_rest {
            format!("let smelt_rest = self.{REST}.borrow(); ")
        } else {
            String::new()
        };
        writer.line(format!(
            "impl{impl_params} ::std::fmt::Debug for {shared}{args} {{ fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {{ {hold}formatter.debug_struct(\"{name}\"){}.finish() }} }}",
            printed.concat()
        ));
    }
    Ok(())
}
