//! `structuredClone(value)` of a typed value: a deep copy at the value's own
//! Rust type.
//!
//! The copy goes through the runtime trait `SmeltStructuredClone`
//! (`smelt-runtime/src/runtime/structured_clone.rs`), which has an impl per
//! runtime container (`SmeltList`, `SmeltJsMap`, the sets, `SmeltRecord`,
//! `SmeltDate`, `SmeltRegExp`, typed arrays, the erased carrier) and, emitted
//! here per program, per generated record struct and concrete union enum. So
//! the copy is chosen by the value's real Rust type, as a hand port would
//! write a `DeepClone` trait, and never erases the value to copy it.
//!
//! # Requirements
//!
//! - Behaviour: the copy is a new graph. Every list, record, map and set in
//!   it is a fresh object, so writes to the copy never reach the source (they
//!   did: the frontend passed the value through, and
//!   `const c = structuredClone(item); c.tags.push("y")` grew `item.tags`). A
//!   reference that occurs twice in the source (or a cycle) occurs twice in
//!   the copy as one new object, by the memo the runtime threads through the
//!   copy. A value holding a function throws `DataCloneError`.
//! - Type preservation: the copy has the operand's type; no value crosses
//!   into `SmeltUnknown` unless it was erased already.
//!
//! # Scope
//!
//! A type the rule cannot copy faithfully is refused at the call with a
//! blocker naming it, rather than aliased: a generic class related to another, a view
//! that may hold a generic record, a class that extends
//! one the program does not declare, and any type below one. An instance held as a base class is copied as
//! the class it was built as: each class of such a hierarchy has a function that
//! copies its cell, and the memo knows the cell. A structural-view target
//! (`crate::structural_views`) is copied as the record its object was built as,
//! so each of those must be copyable. A live record
//! (`emitter::live_view`) copies its declared fields: a property one of its
//! erased views added beyond them is not copied.
//! A class instance copies to an instance of its class, where the platform
//! answers a plain object without its prototype (the methods are then gone);
//! a program that clones a class instance and reads only its fields sees the
//! same values.

use std::collections::{HashMap, HashSet};

use crate::rust::RustExpr;
use smelt_hir::{Symbol, Type, TypeId};
use smelt_mir::{Mir, MirField, Operand, Rvalue};

use super::{EmitContext, EmitError, FunctionEmitter};
use crate::runtime_demand::Need;
use crate::structural_views::{
    instance_args_text, own_generics_text, own_impl_generics_text, record_type_params,
};

/// The most items a tuple the runtime copies has (`smelt_clone_tuple!`).
const MAX_TUPLE_ARITY: usize = 8;

/// The instance whose method slots a clone binds.
const COPY: &str = "smelt_copy";

/// A generated record struct the per-program impls copy.
pub(crate) struct CloneRecord {
    /// The Rust type name.
    rust_name: String,
    /// Its declared type parameters, and those its Rust type has (`crate::generic_elision`).
    type_params: Vec<(Symbol, bool)>,
    /// The data fields, copied one by one.
    fields: Vec<MirField>,
    /// Shared-cell storage (`struct Name(Rc<RefCell<NameInner>>)`).
    reference: bool,
    /// Where the record keeps a typed JSON decode's undeclared properties
    /// (`crate::json_extras`), which the copy owns too.
    json_extras: Option<crate::json_extras::ExtrasStorage>,
    /// Whether the handle holds a trait object over the cells of a class hierarchy.
    polymorphic: bool,
    /// For a class of a polymorphic hierarchy, the classes whose cells its handle may
    /// hold.
    cells: Vec<Symbol>,
    /// For a structural-view target, the other records its handle may hold.
    viewed: Vec<Symbol>,
    /// Whether a view may leave a property holding a value its field cannot
    /// (`crate::stray_storage`), which the copy holds too.
    strays: bool,
}

impl CloneRecord {
    /// Whether this is a class of a polymorphic hierarchy whose handle holds its own
    /// cell and no other.
    const fn is_leaf_cell(&self) -> bool {
        !self.polymorphic && !self.cells.is_empty()
    }
}

/// The records whose struct layout the per-program impl can copy (module
/// scope), by symbol.
pub(crate) fn clone_records(mir: &Mir, context: &EmitContext) -> HashMap<Symbol, CloneRecord> {
    let mut records = HashMap::new();
    for decl in crate::names::type_claim_order(mir) {
        let symbol = decl.name();
        let Ok(planned) = context.names().type_name(symbol) else {
            continue;
        };
        let (fields, eligible) = match decl {
            crate::names::TypeDecl::Interface(interface) => (
                crate::classes::effective_interface_fields(mir, interface),
                views_name_their_type(mir, context, symbol),
            ),
            crate::names::TypeDecl::Class(class) => (
                copied_class_fields(mir, class),
                (context.is_reference_class(symbol)
                    || crate::classes::own_virtual_slot_names(mir, class).is_empty())
                    && has_copyable_relatives(mir, context, symbol)
                    && !mir.symbols.get(symbol).is_some_and(|source| {
                        smelt_stdlib::typescript_stdlib_class(source)
                            .is_some_and(smelt_stdlib::StdlibClass::has_concrete_runtime_type)
                    }),
            ),
        };
        let cells = hierarchy_cells(mir, context, symbol);
        let declared = record_type_params(mir, symbol);
        if !eligible || !(cells.is_empty() || declared.is_empty()) {
            continue;
        }
        let carried = context
            .type_param_elision()
            .retain_carried(symbol, declared.clone());
        records.insert(
            symbol,
            CloneRecord {
                rust_name: planned.as_str().to_owned(),
                type_params: declared
                    .into_iter()
                    .map(|param| (param, carried.contains(&param)))
                    .collect(),
                fields,
                reference: context.is_reference_class(symbol),
                polymorphic: context.is_polymorphic_class(symbol),
                cells,
                json_extras: crate::json_extras::storage(mir, context, symbol),
                viewed: context.structural_views().implementors(symbol).to_vec(),
                strays: context.strays().stores_any(symbol),
            },
        );
    }
    records
}

/// Whether each record a handle of `target` may hold tells the type the handle has:
/// one with type parameters of its own does not name their arguments.
fn views_name_their_type(mir: &Mir, context: &EmitContext, target: Symbol) -> bool {
    context
        .structural_views()
        .implementors(target)
        .iter()
        .all(|source| record_type_params(mir, *source).is_empty())
}

/// The data fields of `class`. A virtual method slot is none: the copy binds its own
/// ([`FunctionEmitter::bind_own_virtual_slots_expr`]).
fn copied_class_fields(mir: &Mir, class: &smelt_mir::MirClass) -> Vec<MirField> {
    let slots = crate::classes::own_virtual_slot_names(mir, class);
    crate::classes::effective_class_fields(mir, class)
        .into_iter()
        .filter(|field| !slots.contains(&field.name))
        .collect()
}

/// Whether the classes related to `class` leave its instances a layout this module
/// copies: each is declared by the program with at most one base, and none has a
/// converting view, or type parameters where another is related to it.
fn has_copyable_relatives(mir: &Mir, context: &EmitContext, class: Symbol) -> bool {
    let bases = mir.class_mro(class);
    let is_related =
        |other: Symbol| bases.contains(&other) || mir.class_mro(other).contains(&class);
    let bases_declared = bases.iter().all(|base| {
        crate::classes::find_class(mir, *base)
            .is_some_and(|found| found.base.is_none_or(|further| mir.has_class(further)))
    });
    bases_declared
        && mir
            .classes
            .iter()
            .filter(|other| is_related(other.name))
            .all(|other| {
                (other.type_params.is_empty() || other.name == class)
                    && other.extra_bases.is_empty()
                    && !(context.is_polymorphic_class(other.name)
                        && context.structural_views().is_target(other.name))
            })
}

/// The classes whose cells a handle of `class` may hold, when it is one of a
/// polymorphic hierarchy (`crate::class_polymorphism`).
fn hierarchy_cells(mir: &Mir, context: &EmitContext, class: Symbol) -> Vec<Symbol> {
    if context.is_polymorphic_class(class) {
        mir.classes
            .iter()
            .map(|other| other.name)
            .filter(|other| mir.class_mro(*other).contains(&class))
            .collect()
    } else if mir
        .class_mro(class)
        .iter()
        .any(|base| context.is_polymorphic_class(*base))
    {
        vec![class]
    } else {
        Vec::new()
    }
}

/// What the typed clones of a program copy: the types of their operands, and every
/// type a value of one may hold.
struct Copied {
    /// The types.
    types: HashSet<TypeId>,
    /// The records among them.
    records: HashSet<Symbol>,
    /// Whether one is typed by a type parameter, whose arguments may be any type.
    any: bool,
}

impl Copied {
    /// Those of `mir`, whose records are `records`.
    fn of(mir: &Mir, records: &HashMap<Symbol, CloneRecord>) -> Self {
        let mut pending: Vec<TypeId> = Vec::new();
        for body in mir.bodies() {
            for value in body.blocks.iter().flat_map(smelt_mir::BasicBlock::values) {
                if let Rvalue::StructuredClone {
                    operand,
                    typed: true,
                    ..
                } = value
                    && let Some(place) = operand.place()
                {
                    pending.extend(crate::untyped_records::place_type(mir, body.locals, place));
                }
            }
        }
        let is_param = |ty: &Type| matches!(ty, Type::TypeParam { .. });
        let mut copied = Self {
            any: pending.iter().any(|ty| mir.types.holds(*ty, is_param)),
            types: HashSet::new(),
            records: HashSet::new(),
        };
        while let Some(ty) = pending.pop() {
            let Some(found) = mir.types.get(ty).filter(|_| copied.types.insert(ty)) else {
                continue;
            };
            // A function has no copy.
            if matches!(found, Type::Function(_)) {
                continue;
            }
            pending.extend(found.children());
            let Type::Class { name, .. } = found else {
                continue;
            };
            let mut seen = vec![*name];
            while let Some(symbol) = seen.pop() {
                if let Some(record) = records.get(&symbol)
                    && copied.records.insert(symbol)
                {
                    pending.extend(record.fields.iter().map(|field| field.ty));
                    seen.extend(record.viewed.iter().chain(&record.cells));
                }
            }
        }
        copied
    }
}

/// The per-program `SmeltStructuredClone` impls: one for each record struct and
/// concrete union enum that a typed `structuredClone` of the program may copy.
pub(crate) fn emit_structured_clone_support(
    mir: &Mir,
    context: &EmitContext,
) -> Result<String, EmitError> {
    if !context.demand().has(Need::StructuredCloneTyped) {
        return Ok(String::new());
    }
    let Some(function) = mir.functions.first() else {
        return Ok(String::new());
    };
    let emitter = FunctionEmitter::new(mir, context, function)?;
    let records = clone_records(mir, context);
    let reached = Copied::of(mir, &records);
    let mut ordered: Vec<(&Symbol, &CloneRecord)> = (records.iter())
        .filter(|(symbol, _)| reached.any || reached.records.contains(symbol))
        .collect();
    ordered.sort_by(|left, right| left.1.rust_name.cmp(&right.1.rust_name));
    let mut text = String::new();
    for (symbol, record) in ordered {
        let args = record
            .type_params
            .iter()
            .map(|(name, _)| emitter.type_id(Type::TypeParam { name: *name }))
            .collect::<Result<_, _>>()?;
        let ty = emitter.type_id(Type::Class {
            name: *symbol,
            args,
        })?;
        if !emitter.structured_cloneable_in(ty, &records, &mut HashSet::new())? {
            continue;
        }
        text.push('\n');
        let params = record.type_params.iter();
        let carried: Vec<Symbol> = params
            .filter_map(|(name, is_carried)| is_carried.then_some(*name))
            .collect();
        let item = FunctionEmitter::for_generated_item(
            mir,
            context,
            function,
            carried.iter().copied().collect(),
        )?;
        let slots = match crate::classes::find_class(mir, *symbol) {
            Some(class) => item.bind_own_virtual_slots_expr(class, ty, COPY)?,
            None => None,
        };
        text.push_str(&record_impl_text(
            (mir, context),
            (*symbol, record),
            &item.held_bounds(&carried)?,
            slots.as_ref(),
        )?);
    }
    // One impl for each enum, however many instances of it are copied.
    let mut copied = HashSet::new();
    for index in 0..mir.types.all().len() {
        let ty = TypeId(crate::error::compact_index(
            index,
            "union type index does not fit u32",
        )?);
        if !reached.any && !reached.types.contains(&ty) {
            continue;
        }
        let Some(members) = emitter.concrete_union_members(ty) else {
            continue;
        };
        if !emitter.structured_cloneable_in(ty, &records, &mut HashSet::new())? {
            continue;
        }
        let declared = context
            .union_instance(mir, ty)
            .map_or(ty, |instance| instance.generic);
        if !copied.insert(declared) {
            continue;
        }
        let params = emitter.union_type_params(declared)?;
        let item = FunctionEmitter::for_generated_item(
            mir,
            context,
            function,
            params.iter().copied().collect(),
        )?;
        let bounds = item.held_bounds(&params)?;
        text.push('\n');
        let generics = item.union_impl_generics(declared)?;
        let name = item.union_declared_type(declared)?;
        text.push_str(&union_impl_text(
            mir,
            (&generics, name.as_ref(), &bounds),
            (ty, members),
        ));
    }
    Ok(text)
}

/// How the copy of `record`, whose cell is `copied`, takes its field `field` from the cell
/// `source`: the read, and the statement that stores `smelt_field`.
fn copied_field(
    mir: &Mir,
    context: &EmitContext,
    record: Symbol,
    (source, copied): (&str, &str),
    field: &MirField,
) -> (String, String) {
    (
        crate::record_cell::read_place(mir, context, record, source, field.name),
        crate::record_cell::store(mir, context, record, copied, (field.name, "smelt_field")),
    )
}

/// `impl SmeltStructuredClone` for a class of a polymorphic hierarchy, and the
/// function that copies a cell of it, which the handles of its bases call too.
/// `slots` binds the method slots of the copy.
fn hierarchy_impl_text(
    mir: &Mir,
    context: &EmitContext,
    (symbol, record): (Symbol, &CloneRecord),
    slots: Option<&RustExpr>,
) -> Result<String, EmitError> {
    let name = &record.rust_name;
    let cell = format!(
        "::std::rc::Rc<{record_cell}>",
        record_cell = crate::record_cell::cell_type(name, "")
    );
    let mut text = format!(
        "impl {name} {{\n    /// The copy `structuredClone` makes of an instance of this class.\n    fn {CELL_CLONE_FN}(smelt_own: &{cell}, memo: &mut SmeltCloneMemo) -> Result<{cell}, SmeltDataCloneError> {{\n    let smelt_key = ::std::rc::Rc::as_ptr(smelt_own) as *const () as usize;\n    if let Some(smelt_done) = memo.get::<{cell}>(smelt_key) {{ return Ok(smelt_done); }}\n    let smelt_cell = {fresh};\n    memo.insert(smelt_key, &smelt_cell);\n",
        fresh = crate::record_cell::new_shared_cell(&crate::record_cell::default_literal(name))
    );
    if let Some(bindings) = slots {
        text.push_str(&format!(
            "    let {COPY} = {name}(smelt_cell.clone()); {}\n",
            bindings.delimited()
        ));
    }
    for field in &record.fields {
        let (read, store) = copied_field(mir, context, symbol, ("smelt_own", "smelt_cell"), field);
        text.push_str(&format!(
            "    let smelt_field = {read}.smelt_clone_in(memo)?; {store}\n"
        ));
    }
    if record.strays {
        text.push_str("    let smelt_kept: ::std::rc::Rc<dyn ::std::any::Any> = smelt_cell.clone(); smelt_stray_clone(smelt_key, &smelt_kept);\n");
    }
    text.push_str(&format!(
        "    Ok(smelt_cell)\n    }}\n}}\nimpl SmeltStructuredClone for {name} {{\n    fn smelt_clone_in(&self, memo: &mut SmeltCloneMemo) -> Result<Self, SmeltDataCloneError> {{\n"
    ));
    if record.is_leaf_cell() {
        text.push_str(&format!(
            "        Ok({name}(Self::{CELL_CLONE_FN}(&self.0, memo)?))\n    }}\n}}\n"
        ));
        return Ok(text);
    }
    text.push_str("        let smelt_held = self.0.clone().smelt_any();\n");
    for held in &record.cells {
        let class = context.names().type_name(*held)?;
        text.push_str(&format!(
            "        if let Ok(smelt_cell) = smelt_held.clone().downcast::<{record_cell}>() {{ return Ok({name}({class}::{CELL_CLONE_FN}(&smelt_cell, memo)?)); }}\n", record_cell = crate::record_cell::cell_type(class.as_str(), "")));
    }
    text.push_str(
        "        unreachable!(\"an instance is one of the classes of its hierarchy\")\n    }\n}\n",
    );
    Ok(text)
}

/// The name of the function of a class that copies a cell of it.
const CELL_CLONE_FN: &str = "smelt_cloned_cell";

/// `impl SmeltStructuredClone` for one record struct.
///
/// A value struct is copied whole (`Clone`) and each data field replaced by
/// its deep copy. A shared cell is a new cell holding its `Default`, recorded
/// in the memo BEFORE its fields are copied (a cycle back to the source finds
/// the copy), then filled field by field.
///
/// A structural-view target asks its object for the record it was built as and
/// is that record's copy, seen the same way. `slots` binds the method slots of a
/// class's copy.
fn record_impl_text(
    (mir, context): (&Mir, &EmitContext),
    (symbol, record): (Symbol, &CloneRecord),
    bounds: &str,
    slots: Option<&RustExpr>,
) -> Result<String, EmitError> {
    let name = &record.rust_name;
    let generics = own_impl_generics_text(mir, context, symbol)?;
    let args = own_generics_text(mir, context, symbol)?;
    if !record.cells.is_empty() {
        return hierarchy_impl_text(mir, context, (symbol, record), slots);
    }
    let mut text = format!(
        "impl{generics} SmeltStructuredClone for {name}{args}{bounds} {{\n    fn smelt_clone_in(&self, memo: &mut SmeltCloneMemo) -> Result<Self, SmeltDataCloneError> {{\n"
    );
    let field_names: Vec<String> = record
        .fields
        .iter()
        .map(|field| context.names().field(mir, field.name).into_string())
        .collect();
    let view_target = context.structural_views().is_target(symbol);
    if view_target {
        for concrete in &record.viewed {
            let (found, own) =
                crate::structural_views::cases::picked(context, (symbol, *concrete), "self")?;
            let seen = crate::structural_views::upcast_handle_expr(
                mir,
                context,
                (*concrete, symbol),
                &instance_args_text(mir, context, *concrete, symbol)?,
                &RustExpr::bound("smelt_copy"),
            )?;
            // Which arguments a handle of a generic record has, its type tells.
            let found_copy = if args.is_empty() {
                format!("return Ok({seen});")
            } else {
                format!(
                    "let smelt_seen = {seen}; if let Some(smelt_seen) = (&smelt_seen as &dyn ::std::any::Any).downcast_ref::<Self>() {{ return Ok(smelt_seen.clone()); }}"
                )
            };
            text.push_str(&format!(
                "        if {found} {{ let smelt_copy = {own}.smelt_clone_in(memo)?; {found_copy} }}\n"
            ));
        }
        text.push_str(&format!(
            "        let smelt_own = self.0.clone().smelt_any().downcast::<{record_cell}>().expect(\"a view holds one of its records\");\n", record_cell = crate::record_cell::cell_type(name, &args)));
    }
    let (source, copied) = if view_target {
        ("smelt_own", "smelt_cell")
    } else {
        ("self.0", "smelt_copy.0")
    };
    if record.reference {
        text.push_str(&format!(
            "        let smelt_key = {};\n",
            crate::structural_views::cases::address_text(context, symbol, "self")
        ));
        text.push_str("        if let Some(smelt_done) = memo.get::<Self>(smelt_key) { return Ok(smelt_done); }\n");
        if view_target {
            text.push_str(&format!(
                "        let smelt_cell = {fresh};\n        let smelt_copy = {name}({});\n",
                crate::structural_views::cases::held_text(
                    context,
                    symbol,
                    symbol,
                    &format!(
                        "::std::rc::Rc::<{record_cell}>::clone(&smelt_cell)",
                        record_cell = crate::record_cell::cell_type(name, &args)
                    )
                )?,
                fresh =
                    crate::record_cell::new_shared_cell(&crate::record_cell::default_literal(name))
            ));
        } else {
            text.push_str(&format!(
                "        let smelt_copy = {name}({fresh});\n",
                fresh =
                    crate::record_cell::new_shared_cell(&crate::record_cell::default_literal(name))
            ));
        }
        text.push_str("        memo.insert(smelt_key, &smelt_copy);\n");
        if let Some(bindings) = slots {
            text.push_str(&format!("        {}\n", bindings.delimited()));
        }
        for field in &record.fields {
            let (read, store) = copied_field(mir, context, symbol, (source, copied), field);
            text.push_str(&format!(
                "        let smelt_field = {read}.smelt_clone_in(memo)?; {store}\n"
            ));
        }
        if record.strays {
            // The type is named so that the clone is of the cell, not of the `dyn`.
            text.push_str(&format!(
                "        let smelt_kept: ::std::rc::Rc<dyn ::std::any::Any> = ::std::rc::Rc::<{cell}>::clone(&{copied}); smelt_stray_clone(smelt_key, &smelt_kept);\n",
                cell = crate::record_cell::cell_type(name, &args)
            ));
        }
        if record.json_extras == Some(crate::json_extras::ExtrasStorage::OpenShape) {
            text.push_str(&format!(
                "        SmeltSpreadParts(vec![SmeltSpreadPart {{ keys: smelt_live_own_keys(self), extras: {}::of_live(self).smelt_clone_in(memo)? }}]).adopt_into_live(&smelt_copy);\n",
                crate::json_extras::EXTRAS_TYPE
            ));
        }
    } else {
        text.push_str("        let mut smelt_copy = self.clone();\n");
        for field in &field_names {
            text.push_str(&format!(
                "        smelt_copy.{field} = self.{field}.smelt_clone_in(memo)?;\n"
            ));
        }
        if record.json_extras == Some(crate::json_extras::ExtrasStorage::Field) {
            text.push_str(&format!(
                "        smelt_copy.{field} = self.{field}.smelt_clone_in(memo)?;\n",
                field = crate::json_extras::EXTRAS_FIELD
            ));
        }
    }
    text.push_str("        Ok(smelt_copy)\n    }\n}\n");
    Ok(text)
}

/// `impl SmeltStructuredClone` for the concrete union enum `name`, generic as
/// `generics` says where `bounds` hold: each member is copied as itself.
fn union_impl_text(
    mir: &Mir,
    (generics, name, bounds): (&str, &str, &str),
    (union, members): (TypeId, &[TypeId]),
) -> String {
    let mut arms = String::new();
    for (index, member) in members.iter().enumerate() {
        let copy = "smelt_value.smelt_clone_in(memo)?";
        let held = crate::shared_arms::stored(mir, (union, *member), copy);
        arms.push_str(&format!(
            "            Self::M{index}(smelt_value) => Self::M{index}({held}),\n"
        ));
    }
    format!(
        "impl{generics} SmeltStructuredClone for {name}{bounds} {{\n    fn smelt_clone_in(&self, memo: &mut SmeltCloneMemo) -> Result<Self, SmeltDataCloneError> {{\n        Ok(match self {{\n{arms}        }})\n    }}\n}}\n"
    )
}

impl FunctionEmitter<'_> {
    /// The `where` clause by which a value of each of the type parameters `params`
    /// has a copy, or nothing.
    fn held_bounds(&self, params: &[Symbol]) -> Result<String, EmitError> {
        let bounds = params
            .iter()
            .map(|param| {
                let ident = crate::names::type_param(self.symbol_name(*param)?);
                Ok(format!("{ident}: SmeltStructuredClone"))
            })
            .collect::<Result<Vec<_>, EmitError>>()?;
        Ok(if bounds.is_empty() {
            String::new()
        } else {
            format!(" where {}", bounds.join(", "))
        })
    }

    /// `structuredClone(operand)` of a typed value. `can_throw` selects the
    /// fallible form, whose `Result` the caller propagates; otherwise the
    /// value holds no function and the copy cannot fail.
    pub(super) fn typed_structured_clone_expr(
        &self,
        operand: &Operand,
        can_throw: bool,
    ) -> Result<RustExpr, EmitError> {
        let ty = self.operand_ty(operand)?;
        let records = clone_records(self.mir, self.context);
        if !self.structured_cloneable_in(ty, &records, &mut HashSet::new())? {
            return Err(EmitError::new(format!(
                "structuredClone of a `{}` value is not modelled",
                self.blocker_type_text(ty)
            )));
        }
        let value = self.operand_expr(operand)?;
        let call = format!(
            "smelt_structured_clone_value({})",
            value.looked_at().delimited()
        );
        if can_throw {
            return Ok(RustExpr::chain(format!(
                "{call}.map_err(smelt_data_clone_error)"
            )));
        }
        if self.context.demand().has(Need::MixedEntries) {
            // A dictionary may have been given a function through an untyped name.
            return Ok(RustExpr::atom(format!(
                "match {call} {{ Ok(smelt_copy) => smelt_copy, Err(smelt_refused) => smelt_panic_throw(smelt_data_clone_error(smelt_refused)) }}"
            )));
        }
        Ok(RustExpr::atom(format!(
            "match {call} {{ Ok(smelt_copy) => smelt_copy, Err(_) => unreachable!(\"a value that holds no function always clones\") }}"
        )))
    }

    /// `structuredClone(operand)` of a value the frontend left to the erased
    /// helper: an erased value, or one typed by a type parameter, which no
    /// `SmeltStructuredClone` bound reaches. A value that is not the erased
    /// carrier crosses into it, is copied, and is read back at the type of the
    /// slot: a narrowed `T` may be cloned into an `unknown` one.
    pub(super) fn erased_structured_clone_expr(
        &self,
        operand: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let copy = self.structured_clone_expr(operand)?;
        if self.renders_erased(self.operand_ty(operand)?)? || self.renders_erased(dest_ty)? {
            return Ok(copy);
        }
        let unknown_ty = self.type_id(Type::Unknown)?;
        self.rendered_at_type(&copy, unknown_ty, dest_ty, &self.render_scope())
    }

    /// Whether a value of type `ty` has a `SmeltStructuredClone` impl: a
    /// runtime container, or a record of `records` (or a concrete union)
    /// whose every field (member) has one. `visiting` breaks the recursion of
    /// a record that reaches itself.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every type not listed has no `SmeltStructuredClone` impl, and the answer for a new variant is the same `false`"
    )]
    fn structured_cloneable_in(
        &self,
        ty: TypeId,
        records: &HashMap<Symbol, CloneRecord>,
        visiting: &mut HashSet<TypeId>,
    ) -> Result<bool, EmitError> {
        let Some(found) = self.mir.types.get(ty) else {
            return Ok(false);
        };
        let rendered =
            || -> Result<String, EmitError> { Ok(self.lexical_rust_type(ty, false)?.to_string()) };
        Ok(match found {
            Type::Float
            | Type::Int
            | Type::FixedInt(smelt_hir::IntWidth::I32)
            | Type::Bool
            | Type::String
            | Type::Variants(_)
            | Type::None(_) => true,
            // An erased value is copied by the erased helper, which the
            // program carries when it clones an erased value itself.
            Type::Unknown => self.context.demand().has(Need::StructuredClone),
            Type::Optional(inner, _) => self.structured_cloneable_in(*inner, records, visiting)?,
            Type::List(item) => self.structured_cloneable_in(*item, records, visiting)?,
            Type::Tuple(items) => {
                (1..=MAX_TUPLE_ARITY).contains(&items.len())
                    && self.all_cloneable(items, records, visiting)?
            }
            Type::Dict(key, value) | Type::JsMap(key, value) => {
                let text = rendered()?;
                (text.starts_with("SmeltRecord<") || text.starts_with("SmeltJsMap<"))
                    && self.structured_cloneable_in(*key, records, visiting)?
                    && self.structured_cloneable_in(*value, records, visiting)?
            }
            Type::Set(item) => {
                let text = rendered()?;
                (text.starts_with("SmeltJsSet<") || text.starts_with("SmeltPrimSet<"))
                    && self.structured_cloneable_in(*item, records, visiting)?
            }
            Type::Function(_) => self.is_callable_handle(ty)?,
            // One of the record whose impl is judged, which says so
            // ([`Self::held_bounds`]): the frontend leaves a value typed by one of a
            // function to the erased helper.
            Type::TypeParam { .. } => true,
            Type::Union(_) if self.mir.types.is_part_of_itself(ty) && !visiting.insert(ty) => true,
            Type::Union(members) if self.concrete_union_members(ty).is_some() => {
                self.all_cloneable(members, records, visiting)?
            }
            Type::Class { name, args } => {
                let text = rendered()?;
                if matches!(
                    text.as_str(),
                    "SmeltDate" | "SmeltRegExp" | "SmeltTypedArray" | "SmeltError"
                ) {
                    return Ok(true);
                }
                let Some(record) = records.get(name) else {
                    return Ok(false);
                };
                if !visiting.insert(ty) {
                    return Ok(true);
                }
                let mut held: Vec<TypeId> = record.fields.iter().map(|field| field.ty).collect();
                for concrete in record.viewed.iter().chain(&record.cells) {
                    held.push(self.type_id(Type::Class {
                        name: *concrete,
                        args: Vec::new(),
                    })?);
                }
                let params = record.type_params.iter().zip(args);
                held.extend(params.filter_map(|((_, carried), arg)| carried.then_some(*arg)));
                self.all_cloneable(&held, records, visiting)?
            }
            _ => false,
        })
    }

    /// Whether every type of `tys` is cloneable (see
    /// [`Self::structured_cloneable_in`]).
    fn all_cloneable(
        &self,
        tys: &[TypeId],
        records: &HashMap<Symbol, CloneRecord>,
        visiting: &mut HashSet<TypeId>,
    ) -> Result<bool, EmitError> {
        for ty in tys {
            if !self.structured_cloneable_in(*ty, records, visiting)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
}
