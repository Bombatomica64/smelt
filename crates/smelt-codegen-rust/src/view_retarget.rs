//! A generic view target seen at other type arguments than its object has.
//!
//! `interface Num { v?: number }` is a `Slot<number>`
//! (`crate::structural_views`), and the same cell is handed on as one. A
//! function whose type parameter is erased takes a `Slot<unknown>`, whose
//! trait object answers `Option<SmeltUnknown>`: the cell implements the trait
//! at `f64` alone. The handle then wraps the one it was made from:
//!
//! ```text
//! struct SlotSmeltViewAt<T, SmeltWT> { source: Slot<SmeltWT>, root: Rc<dyn Any>, .. }
//! impl<T, SmeltWT> SlotSmeltView<T> for SlotSmeltViewAt<T, SmeltWT> { .. }   // each access converts
//! Slot::<SmeltUnknown>::smelt_retarget(slot)
//! ```
//!
//! One wrapper serves every source, since each of them is a `Slot` at its own
//! arguments first.
//!
//! Requirements. Behaviour: a read through the wrapper is the source's present
//! value and a write is stored there before the statement ends, with a missing
//! property still missing and a `null` still `null`; identity, erasure, checked
//! casts and further views are the source's. Generic code cannot tell whether the
//! `None` of an `Option<f64>` is a `null`, so the place that makes the wrapper
//! hands it each argument's conversions (`SmeltCodec`) where its type says so. Going back to the arguments the
//! object has gives the handle it was wrapped from, not a wrapper of a wrapper.
//! Types: the object keeps the type of its properties; only the accesses through
//! the wrapper convert. Lifetime: the wrapper owns its source and nothing owns
//! the wrapper but its handles, so it makes no new cycle.
//!
//! A property that is a function, a list or any other type over a type parameter
//! (`hit(x: T): boolean`, `items: T[]`) has no conversion generic code could
//! write: its parts are converted by their types. The place that makes the wrapper
//! knows both, and hands it the two conversions of the property's type
//! ([`handed_properties`]), each the one an assignment between the two types makes:
//! a list seen at the other element type is still that list. A type whose conversion is
//! a copy has no wrapper to be read through ([`wrapped_records`]).
#![expect(
    clippy::redundant_pub_crate,
    reason = "the wrapper is planned with the views and emitted with the record storage"
)]

use std::collections::HashSet;

use smelt_hir::{Absence, Symbol, Type, TypeId};
use smelt_mir::{Mir, MirField};

use crate::{
    EmitError,
    class_widening::{between_brackets, source_side},
    emitter::EmitContext,
    generic_bindings::visit_type_params,
    presence_storage, stray_storage,
    structural_views::{self, AccessorNames, StructuralViews},
};

#[cfg(test)]
mod tests;

/// How a wrapper reaches one property of its source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Access {
    /// Its type names no type parameter: the source's own guard.
    Kept,
    /// A bare type parameter.
    Param,
    /// An optional type parameter, with the value that is its absence.
    OptionalParam(Absence),
    /// Any other type over a type parameter: a function, a container, a record.
    Handed,
}

/// The [`Access`] of a property declared at `ty`.
fn access(mir: &Mir, ty: TypeId) -> Access {
    if !visit_type_params(mir, ty, &mut |_| true) {
        return Access::Kept;
    }
    let is_param = |id: TypeId| matches!(mir.types.get(id), Some(Type::TypeParam { .. }));
    match mir.types.get(ty) {
        Some(Type::TypeParam { .. }) => Access::Param,
        Some(Type::Optional(inner, absence)) if is_param(*inner) => Access::OptionalParam(*absence),
        _ => Access::Handed,
    }
}

/// The records that can be wrapped: each is generic, a property of it names a type
/// parameter, and every such property is seen in place ([`is_seen_in_place`]). One whose
/// properties name none of those it declares is one Rust type, whatever it is given for
/// them.
///
/// A record with any other property is converted as a whole where it is seen at other type
/// arguments. A wrapper would convert that property at each read, and each reader would
/// have a copy of its own.
pub(crate) fn wrapped_records(mir: &Mir) -> HashSet<Symbol> {
    let mut records: HashSet<Symbol> = mir
        .interfaces
        .iter()
        .map(|interface| interface.name)
        .filter(|record| !converted_properties(mir, *record).is_empty())
        .collect();
    retain_settled(&mut records, |wrapped, record| {
        is_wrapped_whole(mir, record, &|held| wrapped.contains(&held))
    });
    records
}

/// The generic classes whose objects can be seen at other type arguments
/// ([`crate::class_widening`]) with all they hold seen in place, `records` being those
/// that can be wrapped. Asked before the reference classes are known, so a class that
/// turns out to be no reference is among them too.
pub(crate) fn classes_seen_whole(mir: &Mir, records: &HashSet<Symbol>) -> HashSet<Symbol> {
    let mut classes: HashSet<Symbol> = mir
        .classes
        .iter()
        .filter(|class| class.statics_of.is_none() && !class.type_params.is_empty())
        .map(|class| class.name)
        .collect();
    retain_settled(&mut classes, |whole, class| {
        crate::classify::record_fields(mir, class)
            .iter()
            .all(|field| {
                is_seen_in_place(mir, field.ty, &|held| {
                    records.contains(&held) || whole.contains(&held)
                })
            })
    });
    classes
}

/// Whether each property of `record` whose type names a type parameter is a value of that
/// parameter: no container of them would be copied with it.
pub(crate) fn holds_bare_parameters(mir: &Mir, record: Symbol) -> bool {
    crate::classify::record_fields(mir, record)
        .iter()
        .all(|field| !matches!(access(mir, field.ty), Access::Handed))
}

/// Whether each property a wrapper of `record` is handed the conversions of has a type at
/// other type arguments. A union over one of its parameters does not: with that arm
/// replaced it would be another enum, which no phase planned
/// ([`substituted_type_id_interning`](crate::generic_bindings::substituted_type_id_interning)).
pub(crate) fn is_typed_at_any_arguments(mir: &Mir, record: Symbol) -> bool {
    fn has_open_union(mir: &Mir, ty: TypeId, params: &[Symbol]) -> bool {
        mir.types.get(ty).is_some_and(|kind| {
            matches!(kind, Type::Union(_))
                && visit_type_params(mir, ty, &mut |param| params.contains(&param))
                || kind
                    .children()
                    .any(|child| has_open_union(mir, child, params))
        })
    }
    let params = structural_views::record_type_params(mir, record);
    handed_properties(mir, record)
        .iter()
        .all(|(_, ty)| !has_open_union(mir, *ty, &params))
}

/// Leave out of `records` each for which `stays` is false, asked again once others are out.
fn retain_settled(records: &mut HashSet<Symbol>, stays: impl Fn(&HashSet<Symbol>, Symbol) -> bool) {
    loop {
        let left: Vec<Symbol> = records
            .iter()
            .copied()
            .filter(|record| !stays(records, *record))
            .collect();
        if left.is_empty() {
            return;
        }
        for record in left {
            records.remove(&record);
        }
    }
}

/// Whether each property of `record` is seen in place, `is_wrapped` saying so of the
/// records it holds.
fn is_wrapped_whole(mir: &Mir, record: Symbol, is_wrapped: &dyn Fn(Symbol) -> bool) -> bool {
    handed_properties(mir, record)
        .iter()
        .all(|(_, ty)| is_seen_in_place(mir, *ty, is_wrapped))
}

/// Whether the property type `ty` over a type parameter is, at other type arguments, seen
/// as the value it is, `is_wrapped` saying so of the records.
///
/// This is the one place that decides it. A type it does not know is no such type.
fn is_seen_in_place(mir: &Mir, ty: TypeId, is_wrapped: &dyn Fn(Symbol) -> bool) -> bool {
    if !visit_type_params(mir, ty, &mut |_| true) {
        return true;
    }
    match mir.types.get(ty) {
        // A callable is adapted and stays the same function.
        Some(Type::TypeParam { .. } | Type::Function(_)) => true,
        Some(Type::Class { name, .. }) => is_wrapped(*name),
        Some(Type::Optional(held, _)) => is_seen_in_place(mir, *held, is_wrapped),
        Some(Type::List(item)) => is_linked_item(mir, *item, is_wrapped),
        // Their entries cross the erased value, where a record would be a copy.
        Some(Type::Set(item)) => is_plain_entry(mir, *item),
        Some(Type::JsMap(key, item)) => is_plain_entry(mir, *key) && is_plain_entry(mir, *item),
        _ => false,
    }
}

/// Whether a list of items of type `ty` is linked to itself at other type arguments
/// (`SmeltList::linked_view`, `SmeltList::into_seen_list`).
fn is_linked_item(mir: &Mir, ty: TypeId, is_wrapped: &dyn Fn(Symbol) -> bool) -> bool {
    match mir.types.get(ty) {
        Some(Type::Class { name, .. }) => is_wrapped(*name),
        Some(Type::Optional(held, _)) => is_linked_item(mir, *held, is_wrapped),
        Some(Type::List(item)) => is_linked_item(mir, *item, is_wrapped),
        _ => is_plain_entry(mir, ty),
    }
}

/// Whether a value of type `ty` is its erased value at any type arguments: a type
/// parameter, or a type that names none.
pub(crate) fn is_plain_entry(mir: &Mir, ty: TypeId) -> bool {
    match mir.types.get(ty) {
        Some(Type::TypeParam { .. }) => true,
        Some(Type::Optional(held, _)) => is_plain_entry(mir, *held),
        _ => !visit_type_params(mir, ty, &mut |_| true),
    }
}

/// The properties of `target` a wrapper converts.
pub(crate) fn converted_properties(mir: &Mir, target: Symbol) -> Vec<Symbol> {
    structural_views::is_viewable_shape(mir, target)
        .map(|shape| structural_views::viewed_properties(mir, shape))
        .into_iter()
        .flatten()
        .filter(|field| access(mir, field.ty) != Access::Kept)
        .map(|field| field.name)
        .collect()
}

/// The properties of `target` whose conversions a wrapper is handed where it
/// is made, each with its declared type, in the order of the record's
/// properties. One whose key is kept (`crate::presence_storage`) is converted
/// in the option the key holds.
pub(crate) fn handed_properties(mir: &Mir, target: Symbol) -> Vec<(Symbol, TypeId)> {
    structural_views::is_viewable_shape(mir, target)
        .map(|shape| structural_views::viewed_properties(mir, shape))
        .into_iter()
        .flatten()
        .filter(|field| access(mir, field.ty) == Access::Handed)
        .map(|field| (field.name, field.ty))
        .collect()
}

/// Whether an object of `target` may hold another one, through the properties that a
/// wrapper is handed the conversions of: those then have themselves inside.
pub(crate) fn holds_itself(mir: &Mir, target: Symbol) -> bool {
    let mut pending: Vec<TypeId> = Vec::new();
    let open = |record: Symbol, found: &mut Vec<TypeId>| {
        found.extend(handed_properties(mir, record).into_iter().map(|(_, ty)| ty));
    };
    open(target, &mut pending);
    let mut seen = HashSet::new();
    while let Some(ty) = pending.pop() {
        let Some(kind) = mir.types.get(ty).filter(|_| seen.insert(ty)) else {
            continue;
        };
        if let Type::Class { name, .. } = kind {
            if *name == target {
                return true;
            }
            open(*name, &mut pending);
        }
        pending.extend(kind.children());
    }
    false
}

/// Leave in `targets` only those whose further views can be given from a
/// wrapper: each is `targets`' own, with no handed property (whose
/// conversions a wrapper does not have for another record), or names no type
/// parameter. The records it holds are in `targets` too, or are copied where nobody can
/// tell.
pub(crate) fn settle(mir: &Mir, views: &StructuralViews, targets: &mut HashSet<Symbol>) {
    retain_settled(targets, |wrapped, target| {
        views.targets(target).iter().all(|further| {
            wrapped.contains(further) && handed_properties(mir, *further).is_empty()
                || structural_views::record_type_params(mir, *further).is_empty()
        }) && is_wrapped_whole(mir, target, &|held| {
            wrapped.contains(&held) || views.copies(held, held)
        })
    });
}

/// The trait methods a wrapped view target declares besides the others.
pub(crate) const TRAIT_METHODS: &[&str] = &[
    "fn smelt_identity(&self) -> *const ()",
    "fn smelt_root(&self) -> Option<::std::rc::Rc<dyn ::std::any::Any>>",
];

/// The bodies of the [`TRAIT_METHODS`] of a cell, which is its own object.
pub(crate) const CELL_BODIES: [&str; 2] = ["::std::ptr::from_ref(self).cast()", "None"];

/// The names the wrapper of one target is spelled with.
struct Spelling {
    /// The handle's Rust name.
    name: String,
    /// Its view trait's.
    view: String,
    /// The type parameters it carries.
    idents: Vec<String>,
    /// `<T>`.
    args: String,
    /// `<SmeltWT>`.
    source_args: String,
}

impl Spelling {
    /// Those of `target`.
    fn of(mir: &Mir, context: &EmitContext, target: Symbol) -> Result<Self, EmitError> {
        let name = context.names().type_name(target)?.as_str().to_owned();
        let args = structural_views::own_generics_text(mir, context, target)?;
        let idents: Vec<String> = args
            .trim_matches(['<', '>'])
            .split(',')
            .map(|ident| ident.trim().to_owned())
            .filter(|ident| !ident.is_empty())
            .collect();
        Ok(Self {
            view: structural_views::view_trait_name(&name),
            source_args: source_side(&args, &idents),
            name,
            idents,
            args,
        })
    }
}

/// The two conversions (`SmeltCodec`) of a wrapper's converted property: its
/// type parameter's own and the source's for it.
struct Codecs {
    /// The wrapper's.
    own: String,
    /// The source's.
    source: String,
}

impl Codecs {
    /// Those of the type parameter `param`, one of `idents`.
    fn of(param: &str, idents: &[String]) -> Self {
        idents.iter().position(|ident| ident == param).map_or_else(
            || Self {
                own: DEFAULT_CODEC.to_owned(),
                source: DEFAULT_CODEC.to_owned(),
            },
            |index| Self {
                own: format!("self.codecs.{index}"),
                source: format!("self.source_codecs.{index}"),
            },
        )
    }
}

/// The conversions a type argument has by itself.
pub(crate) const DEFAULT_CODEC: &str = "SmeltCodec::default()";

/// `value`, an owned property value, moved from the conversions `from` to
/// `into` through the erased carrier.
fn moved_value(value: &str, access: Access, (from, into): (&str, &str)) -> String {
    match access {
        Access::Kept => value.to_owned(),
        Access::Handed => format!("({into})({value})"),
        Access::Param => format!("({into}.take)(({from}.erase)({value}))"),
        Access::OptionalParam(absence) => {
            format!(
                "{value}.and_then(|smelt_held| match ({from}.erase)(smelt_held) {{ {} => None, smelt_present => Some(({into}.take)(smelt_present)) }})",
                stray_storage::absent_text(absence)
            )
        }
    }
}

/// The accessor pair of one property of a wrapper.
fn accessor_methods(
    mir: &Mir,
    (field, field_type): (&MirField, &str),
    names: &AccessorNames,
    spelling: &Spelling,
    (read, write): (&str, &str),
    leaves: bool,
    handed: Option<usize>,
) -> Vec<String> {
    let kind = access(mir, field.ty);
    let (get, get_mut) = (&names.get, &names.get_mut);
    let (read_body, write_body) = if kind == Access::Kept {
        (
            format!("self.source.0.{get}()"),
            format!(
                "self.source.0.{get_mut}({})",
                if leaves { "smelt_cell" } else { "" }
            ),
        )
    } else {
        let keyed = field_type.strip_prefix(presence_storage::PRESENCE_TYPE);
        let param = keyed
            .unwrap_or(field_type)
            .trim_start_matches("Option")
            .trim_matches(['<', '>']);
        // A handed property's one conversion each way takes the place of the pair
        // a type parameter's value passes through.
        let codecs = handed.map_or_else(
            || Codecs::of(param, &spelling.idents),
            |index| Codecs {
                own: format!("self.handed.{index}.0"),
                source: format!("self.handed.{index}.1"),
            },
        );
        let moved = |value: &str, between: (&str, &str)| {
            if keyed.is_some() {
                presence_storage::mapped_text(value, &moved_value("smelt_held", kind, between))
            } else {
                moved_value(value, kind, between)
            }
        };
        let current = moved(
            &format!("(*self.source.0.{get}()).clone()"),
            (&codecs.source, &codecs.own),
        );
        if leaves && kind != Access::Handed {
            return stray_methods(
                mir,
                field,
                (names, field_type),
                (kind, &codecs.own),
                &current,
            );
        }
        let stored = moved("smelt_value", (&codecs.own, &codecs.source));
        (
            format!("SmeltFieldRead::Owned({current})"),
            format!(
                "SmeltFieldWrite::converted({current}, move |smelt_value| {{ let smelt_stored = {stored}; *self.source.0.{get_mut}({}) = smelt_stored; }})",
                if leaves { "smelt_cell" } else { "" }
            ),
        )
    };
    let mut methods = Vec::from([
        format!("fn {get}(&self) -> {read}<'_, {field_type}> {{ {read_body} }}"),
        format!(
            "fn {get_mut}(&self{}) -> {write}<'_, {field_type}> {{ {write_body} }}",
            structural_views::cell_param(leaves)
        ),
    ]);
    if leaves {
        methods.push(forwarded_store(get_mut));
    }
    methods
}

/// The wrapper's store of an erased value, which is its source's.
fn forwarded_store(get_mut: &str) -> String {
    format!(
        "{} {{ self.source.0.{}(smelt_cell, smelt_value) }}",
        stray_storage::store_signature(get_mut),
        stray_storage::store_method(get_mut)
    )
}

/// [`accessor_methods`] of a converted property a write may leave holding a
/// value its field cannot (`crate::stray_storage`), `seen` being the value of
/// the source's own accessor: what the object keeps for it is read first, and
/// the source's cell decides where a value written goes.
fn stray_methods(
    mir: &Mir,
    field: &MirField,
    (names, field_type): (&AccessorNames, &str),
    (kind, codec): (Access, &str),
    seen: &str,
) -> Vec<String> {
    let (get, get_mut) = (&names.get, &names.get_mut);
    let keyed = field_type.starts_with(presence_storage::PRESENCE_TYPE);
    let key = mir
        .names
        .get(field.name)
        .or_else(|| mir.symbols.get(field.name))
        .unwrap_or("field");
    let taken = match kind {
        Access::OptionalParam(absence) => format!(
            "match smelt_present {{ {} => None, smelt_other => Some(({codec}.take)(smelt_other)) }}",
            stray_storage::absent_text(absence)
        ),
        Access::Kept | Access::Param | Access::Handed => {
            format!("({codec}.take)(smelt_present)")
        }
    };
    let reading = |replaced: &str| {
        format!(
            "match smelt_stray_get(self.source.0.smelt_identity() as usize, {key:?}) {{ {replaced}Some(smelt_stray) => {}, None => {seen} }}",
            stray_storage::seen_text(mir, field.name, field.ty, &taken, keyed)
        )
    };
    let present = field_type
        .strip_prefix(presence_storage::PRESENCE_TYPE)
        .and_then(|rest| rest.strip_prefix('<')?.strip_suffix('>'))
        .unwrap_or(field_type);
    let replaced = reading(&stray_storage::replaced_arm(
        mir,
        (field.ty, present),
        "Default::default()",
        keyed,
    ));
    let current = reading("");
    let erased = |value: &str| match kind {
        Access::OptionalParam(absence) => format!(
            "match {value} {{ Some(smelt_present) => ({codec}.erase)(smelt_present), None => {} }}",
            stray_storage::absent_text(absence)
        ),
        Access::Kept | Access::Param | Access::Handed => {
            format!("({codec}.erase)({value})")
        }
    };
    let written = if keyed {
        format!(
            "match smelt_value {{ {} => None, {}::Present(smelt_held) => Some({}) }}",
            presence_storage::ABSENT,
            presence_storage::PRESENCE_TYPE,
            erased("smelt_held")
        )
    } else {
        format!("Some({})", erased("smelt_value"))
    };
    Vec::from([
        format!(
            "fn {get}(&self) -> SmeltFieldRead<'_, {field_type}> {{ SmeltFieldRead::Owned({current}) }}"
        ),
        format!(
            "fn {get_mut}(&self, {}) -> SmeltFieldWrite<'_, {field_type}> {{ SmeltFieldWrite::converted({replaced}, move |smelt_value| {{ let smelt_written = {written}; self.source.0.{}(smelt_cell, smelt_written); }}) }}",
            stray_storage::CELL_PARAM,
            stray_storage::store_method(get_mut)
        ),
        forwarded_store(get_mut),
    ])
}

/// The [`Codecs`], as two tuples, of the view target `further` of a wrapper of
/// `target`: a type argument that is one of the wrapper's own is converted as
/// the wrapper converts it.
fn further_codecs(
    mir: &Mir,
    context: &EmitContext,
    (target, further): (Symbol, Symbol),
    idents: &[String],
) -> Codecs {
    let args = structural_views::instance_args(mir, target, further).unwrap_or_default();
    let codecs = |side: &dyn Fn(Codecs) -> String| {
        let each = args.iter().map(|arg| {
            let param = match mir.types.get(*arg) {
                Some(Type::TypeParam { name }) => mir.symbols.get(*name).unwrap_or_default(),
                _ => "",
            };
            side(Codecs::of(
                &crate::names::type_param(param).into_string(),
                idents,
            ))
        });
        codec_tuple(context, further, each.collect())
    };
    Codecs {
        own: codecs(&|found| found.own),
        source: codecs(&|found| found.source),
    }
}

/// `codecs`, one for each type parameter of `target`, as the tuple of those it
/// carries.
pub(crate) fn codec_tuple(context: &EmitContext, target: Symbol, codecs: Vec<String>) -> String {
    let carried = context.type_param_elision().retain_carried(target, codecs);
    format!("({},)", carried.join(", "))
}

/// The view of a wrapper as each further target of its source.
fn further_views(
    mir: &Mir,
    context: &EmitContext,
    target: Symbol,
    spelling: &Spelling,
) -> Result<Vec<String>, EmitError> {
    let views = context.structural_views();
    views
        .targets(target)
        .iter()
        .map(|further| {
            let name = context.names().type_name(*further)?.as_str().to_owned();
            let method = structural_views::upcast_method_name(&name);
            let args = structural_views::instance_args_text(mir, context, target, *further)?;
            let source = format!("self.source.0.clone().{method}()");
            let body = if views.retargets(*further) {
                let codecs = further_codecs(mir, context, (target, *further), &spelling.idents);
                format!(
                    "{name}::{args}::smelt_retarget_as({name}::{}({source}), {}, {}).0",
                    source_side(&args, &spelling.idents),
                    codecs.source,
                    codecs.own
                )
            } else {
                source
            };
            Ok(format!(
                "fn {method}(self: ::std::rc::Rc<Self>) -> {} {{ {body} }}",
                structural_views::held_type_text(context, *further, &args)?
            ))
        })
        .collect()
}

/// The wrapper of the view target `target` and the handle's functions making
/// and seeing through it (see the module docs).
///
/// `fields` are the target's properties and `field_types` their Rust types;
/// `guards` answers the guard types of a property's accessors.
pub(crate) fn items_text(
    mir: &Mir,
    context: &EmitContext,
    target: Symbol,
    (fields, field_types): (&[MirField], &[String]),
    guards: &dyn Fn(Symbol) -> (&'static str, &'static str),
) -> Result<String, EmitError> {
    let spelling = Spelling::of(mir, context, target)?;
    let Spelling {
        name,
        view,
        idents,
        args,
        source_args,
    } = &spelling;
    let bounds = structural_views::own_impl_generics_text(mir, context, target)?;
    let source_bounds = source_side(&bounds, idents);
    let both = |left: &str, right: &str| {
        format!("<{}, {}>", between_brackets(left), between_brackets(right))
    };
    let (params, impl_params) = (both(args, source_args), both(&bounds, &source_bounds));
    let names = structural_views::accessor_names(mir, context, target, fields);
    let mut methods: Vec<String> = Vec::new();
    let handed = handed_properties(mir, target);
    let mut handed_types: Vec<String> = Vec::new();
    for (field, field_type) in fields.iter().zip(field_types) {
        let place = handed
            .iter()
            .position(|(property, _)| *property == field.name);
        if place.is_some() {
            let own = field_type
                .strip_prefix(presence_storage::PRESENCE_TYPE)
                .map_or_else(|| field_type.to_owned(), |held| format!("Option{held}"));
            let held = source_side(&own, idents);
            handed_types.push(format!("(fn({held}) -> {own}, fn({own}) -> {held})"));
        }
        let pair = names.get(&field.name).map(|accessors| {
            accessor_methods(
                mir,
                (field, field_type),
                accessors,
                &spelling,
                guards(field.name),
                context.strays().leaves(target, field.name),
                place,
            )
        });
        methods.extend(pair.into_iter().flatten());
    }
    methods.extend(further_views(mir, context, target, &spelling)?);
    if context.structural_views().names_class(target) {
        methods.push(format!(
            "{} {{ self.source.0.smelt_viewed_class() }}",
            structural_views::instance_of::CLASS_METHOD
        ));
    }
    let method_text = methods.join(" ");
    let codec_types = |carried: &[String]| {
        let each: Vec<String> = carried
            .iter()
            .map(|param| format!("SmeltCodec<{param}>"))
            .collect();
        format!("({},)", each.join(", "))
    };
    let sources: Vec<String> = idents
        .iter()
        .map(|ident| source_side(ident, idents))
        .collect();
    let (own_codecs, source_codecs) = (codec_types(idents), codec_types(&sources));
    let defaults = format!("({},)", vec![DEFAULT_CODEC; idents.len()].join(", "));
    // Conversions of handed properties are only had where the wrapper is made.
    let (handed_field, handed_param, handed_init, plain) = if handed_types.is_empty() {
        (
            String::new(),
            String::new(),
            "",
            format!(
                "\x20   /// `source` at these type arguments: itself, the handle it wraps, or a wrapper of it.\n\
                 \x20   fn smelt_retarget{source_bounds}(source: {name}{source_args}) -> Self {{ Self::smelt_retarget_as(source, {defaults}, {defaults}) }}\n"
            ),
        )
    } else {
        let types = format!("({},)", handed_types.join(", "));
        (
            format!(", handed: {types}"),
            format!(", handed: {types}"),
            ", handed",
            String::new(),
        )
    };
    let object_text = if crate::protocol_objects::are_kept(context) {
        format!(
            "{} {{ ::std::rc::Rc::clone(&self.source.0).{}() }} ",
            crate::protocol_objects::OBJECT_SIGNATURE,
            crate::protocol_objects::OBJECT_METHOD
        )
    } else {
        String::new()
    };
    Ok(format!(
        "#[allow(dead_code)]\n\
         struct {view}At{params} {{ source: {name}{source_args}, root: ::std::rc::Rc<dyn ::std::any::Any>, codecs: {own_codecs}, source_codecs: {source_codecs}{handed_field} }}\n\
         #[allow(non_snake_case)]\n\
         impl{impl_params} {view}{args} for {view}At{params} {{ {method_text} fn smelt_any(self: ::std::rc::Rc<Self>) -> ::std::rc::Rc<dyn ::std::any::Any> {{ ::std::rc::Rc::clone(&self.source.0).smelt_any() }} fn smelt_debug(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {{ self.source.0.smelt_debug(formatter) }} fn into_smelt_unknown_as_concrete(self: ::std::rc::Rc<Self>) -> SmeltUnknown {{ ::std::rc::Rc::clone(&self.source.0).into_smelt_unknown_as_concrete() }} {object_text}fn smelt_identity(&self) -> *const () {{ self.source.0.smelt_identity() }} fn smelt_root(&self) -> Option<::std::rc::Rc<dyn ::std::any::Any>> {{ Some(::std::rc::Rc::clone(&self.root)) }} }}\n\
         #[allow(dead_code)]\n\
         impl{bounds} {name}{args} {{\n\
         \x20   /// The address of the object behind the handle.\n\
         \x20   fn smelt_identity(&self) -> *const () {{ self.0.smelt_identity() }}\n\
         {plain}\
         \x20   /// `source` at these type arguments, where the types alone do not say how it is converted.\n\
         \x20   fn smelt_retarget_as{source_bounds}(source: {name}{source_args}, source_codecs: {source_codecs}, codecs: {own_codecs}{handed_param}) -> Self {{ let smelt_root = source.0.smelt_root().unwrap_or_else(|| ::std::rc::Rc::new(source.clone())); let smelt_same: ::std::rc::Rc<dyn ::std::any::Any> = ::std::rc::Rc::new(source.clone()); if let Some(smelt_found) = smelt_same.downcast_ref::<Self>().or_else(|| smelt_root.downcast_ref::<Self>()) {{ return smelt_found.clone(); }} {name}(::std::rc::Rc::new({view}At {{ source, root: smelt_root, codecs, source_codecs{handed_init} }})) }}\n\
         }}"
    ))
}
