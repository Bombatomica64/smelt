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
//! An object that the cycle collector registers keeps its place in the registry there too,
//! in `smelt_slot` (`crate::cycle_collection`).
//!
//! `ItemShared` lends its `RefCell` as its `Deref` target, so `item.0.borrow().label`
//! reads a field that is not `Copy` whatever the record's form is. A record with no
//! `Copy` field is that `RefCell` alone (`type ItemShared = RefCell<ItemInner>`), and
//! one with only `Copy` fields has none.
//!
//! An object of a class hierarchy is seen through each of its classes
//! (`crate::class_polymorphism`), so its `Cell`s nest as its `RefCell` content does, and
//! every handle reaches the ones of its own class with `smelt_cells()`:
//!
//! ```text
//! struct ShapeCells { x: Cell<f64> }
//! struct SquareCells { side: Cell<f64>, __smelt_base: ShapeCells }   // + Deref to ShapeCells
//! struct SquareShared { smelt_cells: SquareCells, smelt_rest: RefCell<SquareInner> }
//! trait ShapeSmeltCell { fn smelt_cells(&self) -> &ShapeCells; .. }
//! ```
//!
//! [`CellFields`] decides which fields have a cell of their own, and [`read_place`],
//! [`held_place`] and [`store`] spell the access.
//!
//! A field is `Copy` when its type is, whatever the type arguments of the record are:
//! one of a type parameter `T` stays in the `RefCell`, since `T` may be anything, and
//! an optional number is `Copy` as `Option<f64>` is. A field that is more than its value
//! (stored with its presence, or an accessor) stays there too, and so does one that a
//! handle may reach in another object than its own cell: a field of a widened class
//! (`crate::class_widening`) and of a class with several bases, whose record is flat.
#![expect(
    clippy::redundant_pub_crate,
    reason = "crate-visible items are shared with the crate root and the emitter shards"
)]

use std::collections::{HashMap, HashSet};

use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::{Mir, MirField};

use crate::EmitError;
use crate::emitter::{EmitContext, FunctionEmitter};
use crate::rust::{CodeWriter, FieldInit};
use crate::type_substitution::TypeSubstitution;

/// The field of a split cell that shares one `RefCell` among the fields that are not
/// `Copy`.
const REST: &str = "smelt_rest";

/// The field of a hierarchy's split cell that holds its `Cell`s, and the method of each
/// cell of the hierarchy that answers them.
const CELLS: &str = "smelt_cells";

/// The field of a split cell that holds the object's place in the registry of the cycle
/// collector.
const SLOT: &str = "smelt_slot";

/// The Rust type of the `Cell`s of the hierarchy class named `name`. It has no type
/// parameters: what mentions one is not `Copy`.
fn cells_type(name: &str) -> String {
    format!("{name}Cells")
}

/// The Rust type of the cell of the record `name` at the arguments `args` (`<T>`, or
/// nothing).
pub(crate) fn cell_type(name: &str, args: &str) -> String {
    format!("{name}Shared{args}")
}

/// A new cell of a `record`, shared by the handles that will be cloned from the first one,
/// whose content is `cell` ([`literal`], [`default_literal`]).
pub(crate) fn new_shared_cell(context: &EmitContext, record: Symbol, cell: &str) -> String {
    if context.cycle_plan().is_registered(record) {
        format!("smelt_cc_new({cell})")
    } else {
        format!("::std::rc::Rc::new({cell})")
    }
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
    /// Whether the `Cell`s nest, in a class hierarchy.
    nests: bool,
    /// Whether anything else is in the record.
    has_rest: bool,
    /// Whether it keeps a place in the cycle collector's registry.
    registered: bool,
}

/// The fields of the program's reference records that have a `Cell` of their own.
#[derive(Debug, Default)]
pub(crate) struct CellFields(HashMap<Symbol, Split>);

impl CellFields {
    /// Those of the `records`, each with whether it carries more than its fields. The
    /// classes `polymorphic` have subclasses; `is_moved` tells the ones whose handle may
    /// stand for an object that is not the cell it holds, and `is_registered` the ones
    /// whose objects the cycle collector registers.
    pub(crate) fn plan(
        mir: &Mir,
        polymorphic: &HashSet<Symbol>,
        is_moved: &dyn Fn(Symbol) -> bool,
        is_registered: &dyn Fn(Symbol) -> bool,
        records: impl Iterator<Item = (Symbol, bool)>,
    ) -> Self {
        Self(
            records
                .filter_map(|(record, has_more)| {
                    let fields = record_fields(mir, record)?;
                    let nests = crate::class_polymorphism::in_polymorphic_hierarchy(
                        mir,
                        polymorphic,
                        record,
                    );
                    if nests && mir.in_multiple_inheritance_hierarchy(record) {
                        return None;
                    }
                    // Whether the class that stores the field, at the type it stores,
                    // has it in a `Cell`.
                    let has_own_cell = |field: &MirField| {
                        let level = crate::class_polymorphism::storing_level(
                            mir,
                            polymorphic,
                            record,
                            field.name,
                        )
                        .unwrap_or(record);
                        !is_moved(record)
                            && !crate::class_polymorphism::concrete_classes(mir, polymorphic, level)
                                .into_iter()
                                .any(is_moved)
                            && record_fields(mir, level)
                                .into_iter()
                                .flatten()
                                .any(|stored| stored.name == field.name && is_copy(mir, stored.ty))
                    };
                    let cells: HashSet<Symbol> = fields
                        .iter()
                        .filter(|field| {
                            has_own_cell(field)
                                && !crate::presence_storage::is_presence_field(
                                    mir, record, field.name,
                                )
                                && !crate::accessor_prelude::is_accessor_field(
                                    mir, record, field.name,
                                )
                        })
                        .map(|field| field.name)
                        .collect();
                    let has_rest = has_more || nests || cells.len() < fields.len();
                    let registered = is_registered(record);
                    (registered || !cells.is_empty()).then_some((
                        record,
                        Split {
                            cells,
                            nests,
                            has_rest,
                            registered,
                        },
                    ))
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

    /// The way from the cell of a `record` to the `Cell` of its property `field`, whose
    /// Rust name is `name`; `None` for one that is in the `RefCell`.
    pub(crate) fn path(&self, record: Symbol, field: Symbol, name: &str) -> Option<String> {
        let split = self.0.get(&record)?;
        split.cells.contains(&field).then(|| {
            if split.nests {
                format!("{CELLS}().{name}")
            } else {
                name.to_owned()
            }
        })
    }

    /// Whether the `Cell`s of `record` nest, in a class hierarchy.
    fn nests(&self, record: Symbol) -> bool {
        self.0.get(&record).is_some_and(|split| split.nests)
    }

    /// Whether the cell of `record` is more than a `RefCell`: some field has a `Cell` of
    /// its own, or the object a place in the cycle collector's registry.
    pub(crate) fn splits(&self, record: Symbol) -> bool {
        self.0.contains_key(&record)
    }

    /// Whether `record` keeps a place in the cycle collector's registry.
    fn is_registered(&self, record: Symbol) -> bool {
        self.0.get(&record).is_some_and(|split| split.registered)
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
    if let Some(own) = context.cell_fields().path(record, field, &name) {
        format!("{cell}.{own}.get()")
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
    if let Some(own) = context.cell_fields().path(record, field, &name) {
        format!("{cell}.{own}.set({value});")
    } else {
        format!("{cell}.borrow_mut().{name} = {value};")
    }
}

/// The cell of a new `record` of the type `name`, from the initializers of its fields in
/// the order the program evaluates them. `levels` are the classes whose records nest in
/// it, its own first, and `inner` renders what is in the `RefCell`.
///
/// The `Cell`s come before the `RefCell`, and an initializer may read an untyped value,
/// which runs a getter or throws. Those that would run out of turn are bound before.
pub(crate) fn literal(
    mir: &Mir,
    context: &EmitContext,
    levels: &[(Symbol, String)],
    parts: &[FieldInit],
    inner: impl FnOnce(Vec<FieldInit>) -> String,
) -> String {
    let Some(&(record, ref name)) = levels.first() else {
        return String::new();
    };
    let cells = context.cell_fields();
    let names: HashSet<String> = cells
        .0
        .get(&record)
        .into_iter()
        .flat_map(|split| &split.cells)
        .map(|field| context.names().field_text(mir, *field))
        .collect();
    let (before, in_turn) = bound_in_turn(parts, &names);
    let (own, shared): (Vec<_>, Vec<_>) = in_turn
        .into_iter()
        .partition(|part| names.contains(&part.name));
    let rest = format!("::std::cell::RefCell::new({})", inner(shared));
    if !cells.splits(record) {
        return rest;
    }
    let mut fields: Vec<FieldInit> = own
        .into_iter()
        .map(|part| {
            let cell = format!("::std::cell::Cell::new({})", part.value);
            FieldInit::new(part.name, cell)
        })
        .collect();
    // No slot: the handle of a class with subclasses is opaque to the cycle collector.
    if cells.nests(record) {
        fields = vec![FieldInit::new(
            CELLS,
            nested_cells(mir, context, levels, &fields),
        )];
    }
    if cells.is_registered(record) {
        fields.push(FieldInit::new(SLOT, "SmeltCcSlot::default()"));
    }
    if cells.has_rest(record) {
        fields.push(FieldInit::new(REST, rest));
    }
    let made = format!("{name}Shared {{ {} }}", FieldInit::list(&fields));
    if before.is_empty() {
        made
    } else {
        format!("{{ {before}{made} }}")
    }
}

/// The initializers `parts` where those of the `cells` are evaluated first, and the
/// statements before them that evaluate the ones whose turn comes earlier.
///
/// An initializer of the `RefCell` is out of turn when a later one of a `Cell` could tell:
/// one of the two acts, and the other acts or reads what that may change.
fn bound_in_turn(parts: &[FieldInit], cells: &HashSet<String>) -> (String, Vec<FieldInit>) {
    let in_cell = |part: &FieldInit| cells.contains(&part.name);
    let is_out_of_turn = |at: usize, part: &FieldInit| {
        !in_cell(part)
            && part.has_a_turn()
            && parts
                .iter()
                .skip(at)
                .any(|later| in_cell(later) && later.has_a_turn() && (part.acts() || later.acts()))
    };
    let early = parts
        .iter()
        .enumerate()
        .rev()
        .find(|(at, part)| is_out_of_turn(*at, part))
        .map_or(0, |(last, _)| last.saturating_add(1));
    let mut before = String::new();
    let in_turn = parts
        .iter()
        .enumerate()
        .map(|(at, part)| {
            if at >= early || !part.has_a_turn() {
                return part.clone();
            }
            let bound = format!("smelt_own_{}", part.name.trim_start_matches("r#"));
            before.push_str(&format!("let {bound} = {}; ", part.value));
            FieldInit::new(part.name.as_str(), bound)
        })
        .collect();
    (before, in_turn)
}

/// The `Cell`s of an object of the hierarchy `levels`, from the `initializers` of all of
/// them.
fn nested_cells(
    mir: &Mir,
    context: &EmitContext,
    levels: &[(Symbol, String)],
    initializers: &[FieldInit],
) -> String {
    let mut nested = String::new();
    for (level, name) in levels.iter().rev() {
        let own = own_level(mir, context, *level);
        if own.is_empty() {
            continue;
        }
        let names: HashSet<String> = own
            .iter()
            .map(|field| context.names().field_text(mir, field.name))
            .collect();
        let mut parts: Vec<FieldInit> = initializers
            .iter()
            .filter(|part| names.contains(&part.name))
            .cloned()
            .collect();
        if !nested.is_empty() {
            parts.push(FieldInit::new(
                crate::class_polymorphism::BASE_FIELD,
                nested,
            ));
        }
        nested = format!("{} {{ {} }}", cells_type(name), FieldInit::list(&parts));
    }
    nested
}

/// The fields with a `Cell` of their own that the hierarchy class `record` stores itself.
fn own_level(mir: &Mir, context: &EmitContext, record: Symbol) -> Vec<MirField> {
    crate::classes::find_class(mir, record)
        .map_or_else(Vec::new, |class| {
            crate::class_polymorphism::level_fields(mir, context.polymorphic_classes(), class)
        })
        .into_iter()
        .filter(|field| context.cell_fields().holds(record, field.name))
        .collect()
}

/// The type of the `Cell`s a handle of the hierarchy class `record` reaches: those of the
/// nearest class with some. `None` when no field of it has one.
pub(crate) fn seen_cells_type(
    mir: &Mir,
    context: &EmitContext,
    record: Symbol,
) -> Result<Option<String>, EmitError> {
    let mut level = context.cell_fields().splits(record).then_some(record);
    while let Some(found) = level {
        if !own_level(mir, context, found).is_empty() {
            return Ok(Some(cells_type(context.names().type_name(found)?.as_str())));
        }
        level = crate::class_polymorphism::nested_base(mir, context.polymorphic_classes(), found);
    }
    Ok(None)
}

/// The method of a cell trait that answers the `Cell`s of the type `cells`.
pub(crate) fn cells_method(cells: &str) -> String {
    format!("fn {CELLS}(&self) -> &{cells};")
}

/// That method of the cell of a class at or below the trait's.
pub(crate) fn cells_method_impl(cells: &str) -> String {
    format!("fn {CELLS}(&self) -> &{cells} {{ &self.{CELLS} }}")
}

/// How the cycle collector (`crate::cycle_collection`) goes through the split cell of the
/// `record` of the type `name`: a `Copy` field owns nothing, so a record with no other is
/// never traced. A registered object answers its slot.
pub(crate) fn trace_impl(
    context: &EmitContext,
    record: Symbol,
    name: &str,
    impl_generics: &str,
    args: &str,
) -> Result<String, EmitError> {
    if !context.cell_fields().has_rest(record) {
        return Err(EmitError::new(
            "internal: a traced record with no field that owns anything",
        ));
    }
    let slot = if context.cell_fields().is_registered(record) {
        format!("    fn smelt_cc_slot(&self) -> Option<&SmeltCcSlot> {{ Some(&self.{SLOT}) }}\n")
    } else {
        String::new()
    };
    Ok(format!(
        "impl{impl_generics} SmeltCcCell for {name}Shared{args} {{\n    fn smelt_cc_cell_edges(&self, smelt_cc: &mut SmeltCcEdges) -> bool {{ self.{REST}.smelt_cc_cell_edges(smelt_cc) }}\n    fn smelt_cc_cell_clear(&self, smelt_sink: &mut SmeltCcSink) {{ self.{REST}.smelt_cc_cell_clear(smelt_sink); }}\n{slot}}}\n"
    ))
}

/// The `Default` of `ty` from the `defaults` of its fields, and where the program converts
/// an object that holds itself, the exchange of two: the conversion fills the record it
/// lent meanwhile (`crate::reference_origin`). The collector's slot belongs to the cell, not
/// to its content, and stays.
fn write_default_and_swap(
    writer: &mut CodeWriter,
    impl_params: &str,
    ty: &str,
    defaults: &[FieldInit],
    is_swapped: bool,
) {
    writer.line(format!(
        "impl{impl_params} Default for {ty} {{ fn default() -> Self {{ Self {{ {} }} }} }}",
        FieldInit::list(defaults)
    ));
    if is_swapped {
        let swaps: Vec<String> = defaults
            .iter()
            .filter(|field| field.name != SLOT)
            .map(|field| format!("self.{0}.swap(&smelt_other.{0});", field.name))
            .collect();
        writer.line(format!(
            "#[allow(dead_code)]\nimpl{impl_params} {ty} {{ fn swap(&self, smelt_other: &Self) {{ {} }} }}",
            swaps.join(" ")
        ));
    }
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
    if plan.nests(record) {
        return emit_nested_items(writer, mir, context, shape);
    }
    let has_rest = plan.has_rest(record);
    let mut declared = Vec::new();
    let mut defaults = Vec::new();
    let mut printed = Vec::new();
    for field in fields {
        let text = context.names().field_text(mir, field.name);
        if !plan.holds(record, field.name) {
            printed.push(format!(".field({text:?}, &smelt_rest.{text})"));
            continue;
        }
        let (declaration, default) = cell_items(mir, context, field, scope)?;
        declared.push(declaration);
        defaults.push(default);
        printed.push(format!(".field({text:?}, &self.{text}.get())"));
    }
    if plan.is_registered(record) {
        declared.push(format!("{SLOT}: SmeltCcSlot,"));
        defaults.push(FieldInit::new(SLOT, "SmeltCcSlot::default()"));
    }
    if has_rest {
        declared.push(format!("{REST}: ::std::cell::RefCell<{name}Inner{args}>,"));
        defaults.push(FieldInit::new(REST, "::std::default::Default::default()"));
    }
    writer.line("#[allow(dead_code)]");
    writer.block(format!("struct {shared}{params}"), |block| {
        for line in declared {
            block.line(line);
        }
    });
    if has_rest {
        writer.line(format!("impl{params} ::std::ops::Deref for {shared}{args} {{ type Target = ::std::cell::RefCell<{name}Inner{args}>; fn deref(&self) -> &Self::Target {{ &self.{REST} }} }}"));
    }
    write_default_and_swap(
        writer,
        impl_params,
        &format!("{shared}{args}"),
        &defaults,
        context.is_self_holding_record(record),
    );
    let print = if prints {
        let hold = if has_rest {
            format!("let smelt_rest = self.{REST}.borrow(); ")
        } else {
            String::new()
        };
        format!(
            "{hold}formatter.debug_struct(\"{name}\"){}.finish()",
            printed.concat()
        )
    } else {
        format!("formatter.debug_struct(\"{name}\").finish_non_exhaustive()")
    };
    writer.line(format!(
        "impl{impl_params} ::std::fmt::Debug for {shared}{args} {{ fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {{ {print} }} }}"
    ));
    Ok(())
}

/// The declaration and the default of the `Cell` of `field`.
fn cell_items(
    mir: &Mir,
    context: &EmitContext,
    field: &MirField,
    scope: &HashSet<Symbol>,
) -> Result<(String, FieldInit), EmitError> {
    let text = context.names().field_text(mir, field.name);
    let substitution = TypeSubstitution::lexical(scope);
    let ty = FunctionEmitter::type_text_for_with_scoped_type_params(
        mir,
        context,
        field.ty,
        &substitution,
    )?;
    let value = FunctionEmitter::absent_member_value_for(mir, context, field, &substitution)?;
    Ok((
        format!("{text}: ::std::cell::Cell<{ty}>,"),
        FieldInit::new(
            text,
            format!("::std::cell::Cell::new({})", value.delimited()),
        ),
    ))
}

/// [`emit_items`] for a class of a hierarchy: the `Cell`s it adds to those of its base, and
/// its cell.
fn emit_nested_items(
    writer: &mut CodeWriter,
    mir: &Mir,
    context: &EmitContext,
    shape: &Shape<'_>,
) -> Result<(), EmitError> {
    let Shape {
        record,
        name,
        generics: (params, args, impl_params),
        scope,
        ..
    } = *shape;
    let base = crate::class_polymorphism::nested_base(mir, context.polymorphic_classes(), record)
        .map(|above| seen_cells_type(mir, context, above))
        .transpose()?
        .flatten();
    let own = own_level(mir, context, record);
    if !own.is_empty() {
        let cells = cells_type(name);
        let base_field = crate::class_polymorphism::BASE_FIELD;
        let mut declared = Vec::new();
        let mut defaults = Vec::new();
        for field in &own {
            let (declaration, default) = cell_items(mir, context, field, scope)?;
            declared.push(declaration);
            defaults.push(default);
        }
        if let Some(inherited) = &base {
            declared.push(format!("{base_field}: {inherited},"));
            defaults.push(FieldInit::new(
                base_field,
                "::std::default::Default::default()",
            ));
        }
        writer.line("#[derive(Debug)]");
        writer.line("#[allow(dead_code)]");
        writer.block(format!("struct {cells}"), |block| {
            for line in declared {
                block.line(line);
            }
        });
        write_default_and_swap(
            writer,
            "",
            &cells,
            &defaults,
            context.has_self_holding_records(),
        );
        if let Some(inherited) = &base {
            writer.line(format!("impl ::std::ops::Deref for {cells} {{ type Target = {inherited}; fn deref(&self) -> &Self::Target {{ &self.{base_field} }} }}"));
        }
    }
    let Some(cells) = seen_cells_type(mir, context, record)? else {
        return Ok(());
    };
    let inner = format!("{name}Inner{args}");
    writer.line("#[allow(dead_code)]");
    writer.line(format!(
        "struct {name}Shared{params} {{ {CELLS}: {cells}, {REST}: ::std::cell::RefCell<{inner}> }}"
    ));
    writer.line(format!("impl{params} ::std::ops::Deref for {name}Shared{args} {{ type Target = ::std::cell::RefCell<{inner}>; fn deref(&self) -> &Self::Target {{ &self.{REST} }} }}"));
    write_default_and_swap(
        writer,
        impl_params,
        &format!("{name}Shared{args}"),
        &[
            FieldInit::new(CELLS, "::std::default::Default::default()"),
            FieldInit::new(REST, "::std::default::Default::default()"),
        ],
        context.has_self_holding_records(),
    );
    writer.line(format!("impl{params} ::std::fmt::Debug for {name}Shared{args} {{ fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {{ ::std::fmt::Debug::fmt(&self.{CELLS}, formatter)?; ::std::fmt::Debug::fmt(&*self.{REST}.borrow(), formatter) }} }}"));
    // The methods of the class's own cell come before those that see it as a base.
    writer.line(format!("#[allow(dead_code)]\nimpl{params} {name}Shared{args} {{ fn {CELLS}(&self) -> &{cells} {{ &self.{CELLS} }} fn borrow(&self) -> ::std::cell::Ref<'_, {inner}> {{ self.{REST}.borrow() }} fn borrow_mut(&self) -> ::std::cell::RefMut<'_, {inner}> {{ self.{REST}.borrow_mut() }} fn try_borrow(&self) -> Result<::std::cell::Ref<'_, {inner}>, ::std::cell::BorrowError> {{ self.{REST}.try_borrow() }} }}"));
    Ok(())
}
