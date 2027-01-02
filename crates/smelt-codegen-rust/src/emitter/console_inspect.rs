//! Which values `console.log` renders through `util.inspect`, and the
//! per-program half of that formatter (struct and union impls).
//!
//! The runtime half — the `SmeltInspect` trait, Node's layout routines and the
//! container impls — lives in [`crate::console_inspect_prelude`]. This module
//! decides, from the MIR type of a `console.log` argument, whether every Rust
//! type the value can hold implements that trait, and emits the impls for the
//! program's own record structs and union enums.
//!
//! Design adapted from Bun's `--aot` (oven-sh/bun#45631): compiled output is
//! judged against the JavaScript runtime running the same source
//! (`docs/bundler/aot-debugging.mdx`), which is how the Rust-`Debug` console
//! spelling this replaces was found.
//!
//! # The decision is a proof, not a guess
//!
//! A console argument is routed through the trait only when
//! [`FunctionEmitter::type_is_console_inspectable`] holds, and that predicate
//! mirrors the impl set exactly: a type is inspectable when its Rust storage
//! has an impl and every type it contains is inspectable. A record struct gets
//! an impl precisely when the same predicate holds for all its fields, so the
//! console site and the emitted impls cannot disagree — an argument the
//! predicate rejects keeps its previous rendering instead of producing Rust
//! that fails to compile (E0277).
//!
//! A generic record or union is generic in its impl too, bounding each type
//! parameter its Rust type declares by the trait, and is inspectable at a use
//! when its type arguments are. Its impl is a `smelt_inspect_with` that takes
//! one inspector per parameter, because an argument's storage type may not say
//! how it is drawn (`Cell<number | null>`, `emitter::absent_value`).
//!
//! The predicate rejects: functions, futures, generators, a function's own
//! type parameters kept as Rust generics, host classes the runtime has no
//! inspector for (`listed_host_object` names those it has), a class whose base chain leaves the program, and a
//! string-keyed `Record` stored in a `HashMap` (its iteration order is not
//! JavaScript's insertion order, so no faithful rendering exists).
//!
//! Requirements: see the behavioral and type-preservation statement on
//! [`crate::console_inspect_prelude`].

use super::*;
use crate::console_inspect_prelude::{
    self, InspectField, InspectGenerics, InspectedContents, InspectedInstance, InspectedSubclass,
    SubclassParams,
};
use crate::rust::Lending;
use crate::structural_views::instance_of::{Tested, test_text};
use smelt_hir::Step;

/// A generated record struct, as the inspect impl needs to see it.
struct InspectRecord {
    /// The emitted Rust type name.
    rust_name: String,
    /// The source class name Node prints, or empty for an object shape.
    constructor: String,
    /// Every stored field, base fields first.
    fields: Vec<MirField>,
    /// The container an instance of a class extending `Map` or `Set` holds.
    contents: Option<MirField>,
    /// Shared-cell storage (`struct Name(Rc<RefCell<NameInner>>)`).
    reference: bool,
    /// An object shape (interface / type literal) rather than a class.
    is_shape: bool,
    /// The type parameters its Rust struct declares
    /// ([`crate::generic_elision`]), in order.
    params: Vec<Symbol>,
    /// What draws it.
    drawn: Drawn,
}

/// What draws an instance of a record.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Drawn {
    /// Its fields: its base chain stays in the program.
    Fields,
    /// The runtime, as the untyped value it becomes: an error prints its stack.
    Erased,
    /// Nothing yet: it extends another class of the host.
    Nothing,
}

/// The type parameters in scope where a type is judged: `None` in a function
/// body, else the ones a generated type's impl is generic over, each of which
/// the impl bounds by `SmeltInspect`.
type ItemParams<'scope> = Option<&'scope [Symbol]>;

/// The types a query has judged or is judging, each in its scope.
type Judged<'scope> = HashSet<(TypeId, ItemParams<'scope>)>;

/// Whether a value of type `ty` is a scalar the console, and Python's `repr`,
/// print at its own type: the runtime implements `SmeltInspect` and
/// `SmeltPyRepr` for how each is stored. The one list every question about
/// printing asks, so a scalar added here is printed bare, in an optional, and
/// inside every list, record and class alike.
pub(crate) const fn is_printed_scalar(ty: &Type) -> bool {
    matches!(
        ty,
        Type::Bool
            | Type::Int
            | Type::FixedInt(smelt_hir::IntWidth::I32)
            | Type::Float
            | Type::Variants(_)
            | Type::String
            | Type::PyStr
            | Type::None(_)
    )
}

/// The runtime type of a host class whose instances the console lists by their
/// properties (`Headers { a: '1' }`).
fn listed_host_object(class: smelt_stdlib::StdlibClass) -> Option<Need> {
    use smelt_stdlib::ClassRuntime;
    if class.is_blob_runtime_type() {
        return Some(Need::Blob);
    }
    if class == smelt_stdlib::StdlibClass::ReadableStream {
        return Some(Need::Body);
    }
    [
        (ClassRuntime::Headers, Need::Headers),
        (ClassRuntime::UrlSearchParams, Need::UrlSearchParams),
        (ClassRuntime::FormData, Need::FormData),
        (ClassRuntime::Response, Need::Response),
        (ClassRuntime::Request, Need::Request),
    ]
    .into_iter()
    .find_map(|(runtime, need)| (class.runtime() == runtime).then_some(need))
}

impl FunctionEmitter<'_> {
    /// Whether a `console.log` argument of type `ty` renders through the
    /// `SmeltInspect` trait.
    ///
    /// Only the JavaScript console takes this route (`absent` is the
    /// language's spelling of an absent value: Python's `print` formats with
    /// `repr`, a different rule). Scalars keep their direct formatting, which
    /// already matches Node and keeps the generated text free of a trait call
    /// for the common case; a `SmeltUnknown` keeps `Display`, because an
    /// operand typed `unknown` does not always emit the erased carrier (see
    /// `console_arg`).
    fn console_inspects(&self, ty: TypeId, absent: AbsentSpelling) -> bool {
        if absent != AbsentSpelling::Undefined {
            return false;
        }
        let composite = match self.mir.types.get(ty) {
            Some(
                Type::List(_)
                | Type::Set(_)
                | Type::Dict(_, _)
                | Type::JsMap(_, _)
                | Type::Tuple(_)
                | Type::Class { .. }
                | Type::Function(_)
                | Type::Unknown
                | Type::Union(_),
            ) => true,
            Some(Type::Optional(inner, _)) => !matches!(
                self.mir.types.get(self.flatten_optional_inner(*inner)),
                Some(held) if is_printed_scalar(held) || matches!(held, Type::Unknown)
            ),
            _ => false,
        };
        let inspectable = composite && self.type_is_console_inspectable(ty);
        if inspectable {
            self.context.mark_console_inspect_used();
        }
        inspectable
    }

    /// Whether every Rust type a value of `ty` can hold implements
    /// `SmeltInspect`. See the module docs for what is rejected and why.
    pub(super) fn type_is_console_inspectable(&self, ty: TypeId) -> bool {
        let records = inspect_records(self.mir, self.context);
        self.inspectable_in(ty, None, &records, &mut HashSet::new())
    }

    /// [`Self::type_is_console_inspectable`] with the record table built and the
    /// set of types this query has met. A recursive type is inspectable when the
    /// rest of its structure is: the trait impls recurse the same way.
    ///
    /// A type met before answers yes and stays in the set: every part of a type
    /// must be inspectable, so one that is not has already made the whole query
    /// a no. Judging it again on each path to it would take time factorial in
    /// the records that refer to each other.
    fn inspectable_in<'scope>(
        &self,
        ty: TypeId,
        params: ItemParams<'scope>,
        records: &'scope HashMap<Symbol, InspectRecord>,
        judged: &mut Judged<'scope>,
    ) -> bool {
        if !judged.insert((ty, params)) {
            return true;
        }
        let needs_unknown = self.context.demand().has(Need::Unknown);
        match self.mir.types.get(ty) {
            Some(scalar) if is_printed_scalar(scalar) || matches!(scalar, Type::BigInt) => true,
            Some(Type::Unknown) => needs_unknown,
            // A type parameter rendered as the erased carrier holds what the
            // carrier holds. One kept as a Rust generic has `SmeltInspect` where
            // the generated type's impl asks for it, and not in a function body.
            Some(Type::TypeParam { name }) => match params {
                Some(declared) => declared.contains(name) || needs_unknown,
                None => needs_unknown && self.renders_erased(ty).unwrap_or(false),
            },
            Some(Type::Optional(inner, _)) => {
                self.inspectable_in(self.flatten_optional_inner(*inner), params, records, judged)
            }
            Some(Type::List(item)) => {
                self.context.demand().has(Need::SmeltList)
                    && self.inspectable_in(*item, params, records, judged)
            }
            Some(Type::Set(item)) => {
                let container_emitted = if self.set_container_name(*item) == "SmeltPrimSet" {
                    self.context.demand().has(Need::PrimSet)
                } else {
                    needs_unknown
                };
                container_emitted && self.inspectable_in(*item, params, records, judged)
            }
            Some(Type::JsMap(key, value)) => {
                needs_unknown
                    && self.inspectable_in(*key, params, records, judged)
                    && self.inspectable_in(*value, params, records, judged)
            }
            // Only the `SmeltRecord` backing keeps JavaScript's own-key order;
            // a `HashMap` or a `SmeltJsMap`-backed record has no faithful
            // object rendering.
            Some(Type::Dict(key, value)) => {
                self.dict_uses_smelt_record(*key)
                    && self.inspectable_in(*value, params, records, judged)
            }
            Some(Type::Tuple(items)) => {
                (1..=console_inspect_prelude::MAX_TUPLE_ARITY).contains(&items.len())
                    && items
                        .iter()
                        .all(|item| self.inspectable_in(*item, params, records, judged))
            }
            // A regex match inspects through its erasure (the runtime's
            // `impl SmeltInspect for SmeltMatch`), as Node prints a match array.
            Some(Type::Class { name, .. })
                if self.match_class_kind(*name).ok().flatten().is_some() =>
            {
                needs_unknown && self.context.demand().has(Need::DepRegress)
            }
            // A host object that Node draws by its properties.
            Some(Type::Class { name, .. })
                if let Some(need) = self
                    .symbol_name(*name)
                    .ok()
                    .and_then(smelt_stdlib::typescript_stdlib_class)
                    .and_then(listed_host_object) =>
            {
                self.context.demand().has(need)
            }
            // Drawn as the object it is.
            Some(Type::Class { .. }) if self.is_object_handle_type(ty) => true,
            Some(Type::Class { .. })
                if crate::bound_traits::constraint_is_date(self.mir, Some(ty)) =>
            {
                self.context.demand().has(Need::Date)
            }
            Some(Type::Class { name, .. }) => {
                records
                    .get(name)
                    .is_some_and(|record| self.record_is_inspectable(record, records, judged))
                    && self
                        .carried_type_args(ty)
                        .into_iter()
                        .all(|arg| self.inspectable_in(arg, params, records, judged))
            }
            // A union with no generated enum renders as the erased carrier
            // (`FunctionEmitter::rust_type`) and is drawn by its impl.
            Some(Type::Union(_)) if self.concrete_union_members(ty).is_none() => needs_unknown,
            Some(Type::Union(_)) => self.union_is_inspectable(ty, params, records, judged),
            // One impl draws every function handle, by its registered name.
            Some(Type::Function(_)) => {
                self.context.demand().has(Need::FunctionNames)
                    && self.is_callable_handle(ty).unwrap_or(false)
            }
            _ => false,
        }
    }

    /// Whether a record's own properties are all inspectable, its type
    /// parameters being so: the exact condition under which its impl is emitted.
    fn record_is_inspectable<'scope>(
        &self,
        record: &'scope InspectRecord,
        records: &'scope HashMap<Symbol, InspectRecord>,
        judged: &mut Judged<'scope>,
    ) -> bool {
        if record.drawn == Drawn::Erased {
            return self.context.demand().has(Need::Unknown);
        }
        record.drawn == Drawn::Fields
            && record
                .fields
                .iter()
                .filter(|field| field.visibility.is_own_property())
                .chain(&record.contents)
                .all(|field| self.inspectable_in(field.ty, Some(&record.params), records, judged))
    }

    /// Whether a union has a generated enum whose every member is inspectable
    /// in the scope `params`: in the enum's own, the exact condition under
    /// which its impl is emitted.
    fn union_is_inspectable<'scope>(
        &self,
        ty: TypeId,
        params: ItemParams<'scope>,
        records: &'scope HashMap<Symbol, InspectRecord>,
        judged: &mut Judged<'scope>,
    ) -> bool {
        // The erased carrier is what a JavaScript union's enum is written against.
        if !self.context.demand().has(Need::Unknown) {
            return false;
        }
        let Some(member_slice) = self.concrete_union_members(ty) else {
            return false;
        };
        let members = member_slice.to_vec();
        members.iter().all(|member| {
            !matches!(self.mir.types.get(*member), Some(Type::Generator { .. }))
                && self.inspectable_in(*member, params, records, judged)
        })
    }

    /// The generics of a generated type's `SmeltInspect` impl, for the type
    /// parameters `params` it declares; `None` without any.
    ///
    /// The bounds are the ones the type's other impls ask for, `impl_generics`,
    /// and `listed` is each parameter as the type lists it.
    fn inspect_generics(
        &self,
        params: &[Symbol],
        impl_generics: String,
        listed: Vec<String>,
    ) -> Result<Option<InspectGenerics>, EmitError> {
        if params.is_empty() {
            return Ok(None);
        }
        let params = params
            .iter()
            .map(|param| {
                self.symbol_name(*param)
                    .map(|name| crate::names::type_param(name).into_string())
            })
            .collect::<Result<_, _>>()?;
        Ok(Some(InspectGenerics {
            impl_generics,
            params,
            listed,
        }))
    }

    /// Whose class name and fields a value of the record `symbol` is drawn
    /// with. A slot of a class may hold an instance of any class below it, and
    /// Node prints the object, not the static type: a handle draws the
    /// subclass its cell is, a value names the class it was constructed as
    /// (`crate::class_identity`).
    fn inspected_instance(
        &self,
        symbol: Symbol,
        record: &InspectRecord,
        records: &HashMap<Symbol, InspectRecord>,
    ) -> Result<InspectedInstance, EmitError> {
        let mut instance = InspectedInstance::of(&record.constructor);
        if record.is_shape {
            return Ok(instance);
        }
        if let Some(class) = crate::classes::find_class(self.mir, symbol) {
            instance.conversions = self.own_conversion_text(class)?;
            if let Some(getter) = crate::container_classes::tag_getter(self.mir, class) {
                let tag = self.tag_getter_call(&RustExpr::receiver(Lending::Shared), getter)?;
                instance.tag = Some(tag.into_string());
            }
        }
        instance.contents = self.inspected_contents(record)?;
        if self.context.is_polymorphic_class(symbol) {
            for concrete in crate::class_polymorphism::concrete_classes(
                self.mir,
                self.context.polymorphic_classes(),
                symbol,
            ) {
                if concrete == symbol {
                    continue;
                }
                let Some(below) = records.get(&concrete) else {
                    continue;
                };
                if self.record_is_inspectable(below, records, &mut HashSet::new()) {
                    let held = self.subclass_params((concrete, below), (symbol, record))?;
                    let subclasses = held.into_iter().map(|params| InspectedSubclass {
                        rust_name: below.rust_name.clone(),
                        params,
                    });
                    instance.subclasses.extend(subclasses);
                }
            }
        } else if self.context.carries_class_identity(symbol) {
            let field = crate::class_identity::CLASS_IDENTITY_FIELD;
            instance.constructor = if record.reference {
                format!("self.0.borrow().{field}")
            } else {
                format!("self.{field}")
            };
        }
        Ok(instance)
    }

    /// How the container `record` holds is drawn.
    fn inspected_contents(
        &self,
        record: &InspectRecord,
    ) -> Result<Option<InspectedContents>, EmitError> {
        let Some(field) = &record.contents else {
            return Ok(None);
        };
        let (helper, parts) = match self.mir.types.get(field.ty) {
            Some(Type::JsMap(key, value)) => ("smelt_inspect_map_instance", vec![*key, *value]),
            Some(Type::Set(item)) => ("smelt_inspect_set_instance", vec![*item]),
            _ => return Ok(None),
        };
        let inspectors = parts
            .into_iter()
            .map(|part| {
                Ok(self
                    .console_inspector_in(part, &record.params)?
                    .unwrap_or_else(|| "SmeltInspect::smelt_inspect".to_owned()))
            })
            .collect::<Result<_, EmitError>>()?;
        Ok(Some(InspectedContents {
            rust_name: self
                .context
                .names()
                .field(self.mir, field.name)
                .into_string(),
            helper,
            inspectors,
        }))
    }

    /// The type arguments `concrete` may have in a handle of `ancestor`: those
    /// that follow from the ancestor's, or, where `concrete` bounds one by more
    /// than the ancestor does, each that the program names.
    fn subclass_params(
        &self,
        (concrete, below): (Symbol, &InspectRecord),
        (ancestor, above): (Symbol, &InspectRecord),
    ) -> Result<Vec<SubclassParams>, EmitError> {
        use crate::class_polymorphism::{asks_more, descendant_binding, descendant_handles};
        let (Some(declared), Some(upper)) = (
            crate::classes::find_class(self.mir, concrete),
            crate::classes::find_class(self.mir, ancestor),
        ) else {
            return Ok(Vec::new());
        };
        let asks = descendant_binding(self.mir, concrete, ancestor)
            .is_some_and(|binding| asks_more(self.mir, self.context, upper, (concrete, &binding)));
        if !asks {
            let positions = self.params_from_ancestor(concrete, below, ancestor, above);
            return Ok(positions.map(SubclassParams::OfBase).into_iter().collect());
        }
        let handles = descendant_handles(self.mir, self.context, upper, concrete)?;
        let given = handles.into_iter().map(|handle| {
            let params = declared.type_params.iter().zip(&handle.given);
            let inspectors = params
                .filter(|(param, _)| below.params.contains(&param.name))
                .map(|(_, ty)| {
                    let drawn = self.console_inspector_in(*ty, &[])?;
                    let drawn = drawn.unwrap_or_else(|| "SmeltInspect::smelt_inspect".to_owned());
                    Ok(format!("&{drawn}"))
                })
                .collect::<Result<_, EmitError>>()?;
            Ok(SubclassParams::Given {
                args: handle.args,
                inspectors,
            })
        });
        given.collect()
    }

    /// The position, among the parameters `ancestor`'s struct declares, of each
    /// parameter `concrete`'s struct declares; `None` where one of them does
    /// not follow from the ancestor's.
    fn params_from_ancestor(
        &self,
        concrete: Symbol,
        below: &InspectRecord,
        ancestor: Symbol,
        above: &InspectRecord,
    ) -> Option<Vec<usize>> {
        let binding = crate::class_polymorphism::descendant_binding(self.mir, concrete, ancestor)?;
        let declared = &crate::classes::find_class(self.mir, concrete)?.type_params;
        let inherited = &crate::classes::find_class(self.mir, ancestor)?.type_params;
        below
            .params
            .iter()
            .map(|param| {
                let own = declared.iter().position(|found| found.name == *param)?;
                let source = inherited.get(*binding.param_sources.get(own)?)?.name;
                above.params.iter().position(|found| *found == source)
            })
            .collect()
    }
}

/// Every generated record struct, keyed by its MIR symbol, read off the
/// crate's one type claim order ([`crate::names::type_claim_order`]) and named
/// by its plan, so the inspector names exactly the struct `emit_source` wrote.
fn inspect_records(mir: &Mir, context: &EmitContext) -> HashMap<Symbol, InspectRecord> {
    let mut records = HashMap::new();
    for decl in crate::names::type_claim_order(mir) {
        let symbol = decl.name();
        let Some(source) = mir.symbols.get(symbol) else {
            continue;
        };
        if host_class_name(source) {
            continue;
        }
        let Ok(planned) = context.names().type_name(symbol) else {
            continue;
        };
        let rust_name = planned.as_str().to_owned();
        let record = match decl {
            crate::names::TypeDecl::Interface(interface) => InspectRecord {
                rust_name,
                constructor: String::new(),
                fields: crate::classes::effective_interface_fields(mir, interface),
                contents: None,
                reference: context.is_reference_class(symbol),
                is_shape: true,
                params: declared_params(context, symbol, &interface.type_params),
                drawn: Drawn::Fields,
            },
            crate::names::TypeDecl::Class(class) => InspectRecord {
                rust_name,
                constructor: mir.names.get(symbol).unwrap_or(source).to_owned(),
                // A virtual method slot is storage for a prototype method,
                // not an own property: Node prints the instance without it.
                fields: {
                    let slots = crate::classes::own_virtual_slot_names(mir, class);
                    let mut fields = crate::classes::effective_class_fields(mir, class);
                    fields.retain(|field| !slots.contains(&field.name));
                    crate::classes::in_key_order(mir, &mut fields);
                    fields
                },
                contents: crate::container_classes::contents_field(mir, class),
                reference: context.is_reference_class(symbol),
                is_shape: false,
                params: declared_params(context, symbol, &class.type_params),
                drawn: drawn_by(mir, class),
            },
        };
        records.insert(symbol, record);
    }
    records
}

/// The type parameters `type_params` of `owner` that its Rust struct declares.
fn declared_params(
    context: &EmitContext,
    owner: Symbol,
    type_params: &[smelt_hir::TypeParamDef],
) -> Vec<Symbol> {
    context
        .type_param_elision()
        .retain_carried(owner, type_params.iter().map(|param| param.name).collect())
}

/// The bounded generics of a record's impls (`<T: Clone + ..>`), from its
/// declaration; empty for a record its struct declares no parameter for.
fn record_impl_generics(
    mir: &Mir,
    context: &EmitContext,
    symbol: Symbol,
) -> Result<String, EmitError> {
    if let Some(class) = crate::classes::find_class(mir, symbol) {
        return crate::classes::class_impl_generics_text(mir, context, class);
    }
    mir.interfaces
        .iter()
        .find(|interface| interface.name == symbol)
        .map_or_else(
            || Ok(String::new()),
            |interface| crate::classes::interface_impl_generics_text(mir, context, interface),
        )
}

/// The object id of `self`, an instance of the reference record `symbol`: the
/// id its erased view has, so a cycle through both is found, or the address of
/// its cell in a program without erased values. A widened handle may stand for
/// another record's cell (`crate::class_widening`), whose address it answers.
fn inspected_identity(context: &EmitContext, symbol: Symbol) -> String {
    if context.is_widened_class(symbol) || context.structural_views().retargets(symbol) {
        "self.smelt_identity() as usize".to_owned()
    } else if context.demand().has(Need::Unknown) {
        crate::function_identity::reference_object_id(context, symbol, "self")
    } else {
        let address = crate::structural_views::cases::address_text(context, symbol, "self");
        if context.carries_function_identity(symbol) {
            format!(
                "self.0.borrow().{}.key().unwrap_or({address})",
                crate::function_identity::FUNCTION_IDENTITY_FIELD
            )
        } else {
            address
        }
    }
}

/// Whether a source class name is a modeled host class with its own runtime
/// type (`Request`, `Blob`, …): such a class is not a generated record.
fn host_class_name(name: &str) -> bool {
    smelt_stdlib::typescript_stdlib_class(name)
        .is_some_and(smelt_stdlib::StdlibClass::has_concrete_runtime_type)
}

/// What draws an instance of `class`: its fields where every base is a class this
/// program declares.
fn drawn_by(mir: &Mir, class: &MirClass) -> Drawn {
    let mut current = class;
    // A base chain longer than the class list is a cycle, which no accepted
    // program has; bounding the walk keeps a malformed one from looping.
    for _ in 0..=mir.classes.len() {
        let Some(base) = current.base else {
            return Drawn::Fields;
        };
        let Some(next) = crate::classes::find_class(mir, base) else {
            let is_error = (mir.symbols.get(base)).is_some_and(smelt_stdlib::is_error_class_name);
            return if is_error && class.type_params.is_empty() {
                Drawn::Erased
            } else {
                Drawn::Nothing
            };
        };
        current = next;
    }
    Drawn::Nothing
}

/// Emit the `SmeltInspect` runtime and every per-program impl, or nothing when
/// no `console.log` argument took the inspect route.
///
/// Called after every function body is emitted, so the context flag set by
/// [`FunctionEmitter::console_inspects`] is final.
pub(crate) fn emit_console_inspect_support(
    mir: &Mir,
    context: &EmitContext,
) -> Result<String, EmitError> {
    let prints = context.console_inspect_used() || context.demand().has(Need::InspectStyles);
    let mut writer = crate::rust::CodeWriter::new();
    crate::runtime_prelude::emit_entries(
        &mut writer,
        crate::runtime_prelude::inspect_entries(context.demand(), prints),
        mir,
        context,
        &context.settled_demand(),
    )?;
    let Some(function) = mir.functions.first().filter(|_| prints) else {
        return Ok(writer.finish());
    };
    let emitter = FunctionEmitter::new(mir, context, function)?;
    for union in 0..mir.variants.len() {
        let names = context
            .names()
            .variants(compact_index(union, "literal union")?)?;
        writer.line(format!("smelt_inspect_variants!({});", names.name));
    }
    let mut text = writer.finish();
    let records = inspect_records(mir, context);
    let mut ordered = records.iter().collect::<Vec<_>>();
    ordered.sort_by(|left, right| left.1.rust_name.cmp(&right.1.rust_name));
    for (symbol, record) in ordered {
        let named = |ty: &Type| matches!(ty, Type::Class { name, .. } if name == symbol);
        if !mir.types.all().iter().any(named)
            || !emitter.record_is_inspectable(record, &records, &mut HashSet::new())
        {
            continue;
        }
        // The statics of a class made at each evaluation are that class, which Node
        // prints as `[class Name] { .. }`: its erased value says so.
        if record.drawn == Drawn::Erased || emitter.is_statics_frame_class(*symbol) {
            text.push('\n');
            text.push_str(&console_inspect_prelude::erased_impl_text(
                &record.rust_name,
            ));
            continue;
        }
        // The fields render in the struct's own scope.
        let item = FunctionEmitter::for_generated_item(
            mir,
            context,
            function,
            record.params.iter().copied().collect(),
        )?;
        let listed = record
            .params
            .iter()
            .map(|param| {
                let ident = crate::names::type_param(item.symbol_name(*param)?).into_string();
                record_absence::listed_param(mir, context, *symbol, *param, ident)
            })
            .collect::<Result<_, _>>()?;
        let generics = item.inspect_generics(
            &record.params,
            record_impl_generics(mir, context, *symbol)?,
            listed,
        )?;
        // A view target is inspected as the record its cell is, when that
        // record is inspectable (`crate::structural_views`).
        let view = if context.structural_views().is_target(*symbol) {
            let mut implementors = Vec::new();
            for implementor in context.structural_views().implementors(*symbol) {
                let inspectable = records.contains_key(implementor)
                    && crate::structural_views::record_type_params(mir, *implementor).is_empty()
                    && emitter
                        .type_id(Type::Class {
                            name: *implementor,
                            args: Vec::new(),
                        })
                        .is_ok_and(|ty| {
                            emitter.inspectable_in(ty, None, &records, &mut HashSet::new())
                        });
                if inspectable {
                    implementors.push(crate::structural_views::cases::picked(
                        context,
                        (*symbol, *implementor),
                        "self",
                    )?);
                }
            }
            let accessors =
                crate::structural_views::accessor_names(mir, context, *symbol, &record.fields);
            let views = context.structural_views();
            let unnamed = views.holds_unnamed_cells(mir, *symbol)
                || (views.retargets(*symbol) && context.strays().stores_any(*symbol));
            Some(console_inspect_prelude::ViewInspect {
                records: implementors,
                other_cells: unnamed.then(|| record.rust_name.clone()),
                class_test: if context.demand().has(Need::ClassValue) {
                    test_text(mir, context, ("self", *symbol), Tested::Function)?
                } else {
                    None
                },
                getters: record
                    .fields
                    .iter()
                    .filter(|field| field.visibility.is_own_property())
                    .filter_map(|field| {
                        let read = accessors.get(&field.name)?.read_call("self");
                        Some(
                            if crate::accessor_prelude::is_accessor_field(mir, *symbol, field.name)
                            {
                                held_accessor_text(
                                    &record.rust_name,
                                    &context.names().field_text(mir, field.name),
                                    &read,
                                )
                            } else {
                                read
                            },
                        )
                    })
                    .collect(),
            })
        } else {
            None
        };
        let fields = record
            .fields
            .iter()
            .filter(|field| field.visibility.is_own_property())
            .map(|field| -> Result<InspectField, EmitError> {
                let presence = crate::presence_storage::is_presence_field(mir, *symbol, field.name);
                let accessor = crate::accessor_prelude::is_accessor_field(mir, *symbol, field.name);
                let omitted =
                    record.is_shape && crate::presence_storage::omits_empty(mir, *symbol, field);
                Ok(InspectField {
                    own_cell: context
                        .cell_fields()
                        .path(
                            *symbol,
                            field.name,
                            &context.names().field_text(mir, field.name),
                        )
                        .filter(|_| !context.structural_views().is_target(*symbol)),
                    presence,
                    accessor,
                    key: mir
                        .names
                        .get(field.name)
                        .or_else(|| mir.symbols.get(field.name))
                        .unwrap_or("field")
                        .to_owned(),
                    rust_name: context.names().field(mir, field.name).into_string(),
                    // Only an optional property makes a field absent; a `T | null` field holds `null` when empty
                    // and is printed.
                    skip_when_absent: !presence
                        && omitted
                        && matches!(
                            mir.types.get(field.ty),
                            Some(Type::Optional(_, smelt_hir::Absence::Undefined))
                        ),
                    inspector: match mir.types.get(field.ty) {
                        // A skipped-when-absent field draws only its present
                        // value, whose own `null` layer (`x?: T | null`) is
                        // drawn as `null`.
                        Some(Type::Optional(inner, smelt_hir::Absence::Undefined))
                            if omitted && !presence && !accessor =>
                        {
                            item.console_inspector_in(*inner, &record.params)?
                        }
                        _ => item.console_inspector_in(field.ty, &record.params)?,
                    },
                })
            })
            .collect::<Result<Vec<_>, EmitError>>()?;
        text.push('\n');
        text.push_str(&console_inspect_prelude::struct_impl_text(
            &record.rust_name,
            &item.inspected_instance(*symbol, record, &records)?,
            &fields,
            record
                .reference
                .then(|| inspected_identity(context, *symbol))
                .as_deref(),
            // A live record's views may have given the object properties and
            // a key order its fields do not describe (`emitter::live_view`).
            (context.is_live_record(*symbol)
                || context.is_live_class(*symbol)
                || context.strays().stores_any(*symbol))
            .then(|| crate::structural_views::cases::shared_cell(context, *symbol, "self"))
            .as_deref(),
            crate::json_extras::has_field(mir, context, *symbol),
            view.as_ref(),
            generics.as_ref(),
        ));
    }
    for index in 0..mir.types.all().len() {
        let ty = TypeId(compact_index(index, "union type index does not fit u32")?);
        let Some(members) = emitter.concrete_union_members(ty) else {
            continue;
        };
        if context.union_instance(mir, ty).is_some() {
            continue;
        }
        let member_types = members.to_vec();
        let params = emitter.union_type_params(ty)?;
        if !emitter.union_is_inspectable(ty, Some(&params), &records, &mut HashSet::new()) {
            continue;
        }
        let item = FunctionEmitter::for_generated_item(
            mir,
            context,
            function,
            params.iter().copied().collect(),
        )?;
        let inspectors_for = |drawn: &[Symbol]| {
            member_types
                .iter()
                .map(|member| item.console_inspector_in(*member, drawn))
                .collect::<Result<Vec<_>, EmitError>>()
        };
        text.push('\n');
        text.push_str(&console_inspect_prelude::union_impl_text(
            &context.union_name(mir, ty),
            &inspectors_for(&params)?,
            &inspectors_for(&[])?,
            item.inspect_generics(
                &params,
                item.union_impl_generics(ty)?,
                item.union_listed_params(ty)?,
            )?
            .as_ref(),
        ));
    }
    Ok(text)
}

impl FunctionEmitter<'_> {
    /// Whether `ty` is a concrete union the emitter gives a `SmeltPyRepr`
    /// impl (`emit_union_definitions`): every member has Python text, and
    /// the program is Python's alone or one of them only occurs in a Python
    /// crate (`is_python_only_type`), where the trait is demanded.
    pub(crate) fn union_has_py_repr(&self, ty: TypeId) -> bool {
        self.union_has_py_repr_where(ty, &[])
    }

    /// Whether the union `ty` has a `SmeltPyRepr` impl where each of `params`, type
    /// parameters, has one.
    pub(super) fn union_has_py_repr_where(&self, ty: TypeId, params: &[Symbol]) -> bool {
        matches!(self.mir.types.get(ty), Some(Type::Union(_)))
            && self.type_has_py_repr_where(ty, params)
    }

    /// Whether `ty` only occurs in a Python crate: Python's own `int` or
    /// `str`, a class with a Python `__repr__` protocol, a Python exception,
    /// or a list, set, tuple, dict or optional of such a type. A union with
    /// such a member is Python source, so it prints through `SmeltPyRepr`
    /// (`[A(1), B()]`, `[[A(1)], [B()]]`), never Rust's `Debug`.
    fn is_python_only_type(&self, ty: TypeId) -> bool {
        match self.mir.types.get(ty) {
            Some(Type::PyInt | Type::PyStr | Type::PyValue) => true,
            Some(Type::Class { name, .. }) => {
                py_text_protocol::class_has_python_repr(self.mir, self.context, *name)
                    || self.is_py_exception_type(ty)
                    || self.is_py_library_class(ty)
            }
            Some(Type::List(item) | Type::Set(item) | Type::Optional(item, _)) => {
                self.is_python_only_type(*item)
            }
            Some(Type::Dict(key, value)) => {
                self.is_python_only_type(*key) || self.is_python_only_type(*value)
            }
            Some(Type::Tuple(items)) => items.iter().any(|item| self.is_python_only_type(*item)),
            _ => false,
        }
    }

    /// Whether a value of type `ty` has a `SmeltPyRepr` impl
    /// (`runtime/py_repr.rs`): Python's scalars, `None`, and lists, tuples,
    /// dicts and sets of such values.
    pub(super) fn type_has_py_repr(&self, ty: TypeId) -> bool {
        self.type_has_py_repr_where(ty, &[])
    }

    /// [`Self::type_has_py_repr`] where each of `params`, type parameters, has one.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "a walk names the types it is about"
    )]
    pub(super) fn type_has_py_repr_where(&self, ty: TypeId, params: &[Symbol]) -> bool {
        // The bound of every type parameter then says so.
        let writes_all = self.context.demand().has(Need::PyTextParams);
        !self.mir.types.search(ty, |part, kind| match kind {
            Type::TypeParam { name } => Step::found(!writes_all && !params.contains(name)),
            Type::PyInt | Type::PyValue => Step::Past,
            scalar if is_printed_scalar(scalar) => Step::Past,
            Type::Optional(..) | Type::List(_) | Type::Set(_) | Type::Dict(..) => Step::Into,
            Type::Tuple(items) => Step::found_or_into(items.len() > 12),
            Type::Union(members) => {
                let is_printed = self.concrete_union_members(part).is_some()
                    && (crate::stdlib::is_python(self.mir)
                        || members
                            .iter()
                            .any(|member| self.is_python_only_type(*member)))
                    && !members
                        .iter()
                        .any(|member| matches!(self.mir.types.get(*member), Some(Type::Union(_))));
                Step::found_or_into(!is_printed)
            }
            Type::Class { .. } if let Some(parts) = self.py_collection_repr_parts(part) => {
                Step::Each(parts)
            }
            Type::Class { name, .. }
                if py_text_protocol::class_has_python_repr(self.mir, self.context, *name) =>
            {
                Step::Past
            }
            Type::Function(_) => {
                Step::found(!keyed_functions::has_key_text(self.mir, self.context, part))
            }
            _ => Step::found(
                !self.is_py_exception_type(part) && !self.is_py_exception_args_type(part),
            ),
        })
    }

    /// Converts an operand to console.log argument format and returns format string and value.
    /// Python's `repr` of the value `reference` borrows, as a `String`, for a type
    /// built of primitives, lists, tuples and options; `None` for any other type.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "the types not listed have no Python `repr` the emitter renders statically: the caller falls back"
    )]
    fn python_repr_expr(&self, reference: &RustExpr, ty: TypeId) -> Option<RustExpr> {
        let item = RustExpr::path("smelt_item");
        Some(match self.mir.types.get(ty)? {
            Type::String | Type::PyStr => RustExpr::chain(format!(
                "smelt_py_str_repr({reference})",
                reference = reference.delimited()
            )),
            // An `int` that may hold a member of an `Enum` has two texts.
            Type::PyInt if self.context.demand().has(Need::IntMembers) => RustExpr::chain(format!(
                "SmeltPyRepr::py_repr({reference})",
                reference = reference.delimited()
            )),
            Type::PyValue => RustExpr::chain(format!(
                "SmeltPyRepr::py_repr({reference})",
                reference = reference.delimited()
            )),
            Type::Int | Type::PyInt => RustExpr::chain(format!(
                "({reference}).to_string()",
                reference = reference.delimited()
            )),
            Type::Float => RustExpr::chain(format!(
                "{}({reference})",
                smelt_stdlib::runtime_symbols::number_text::PY_FLOAT_REPR_FN,
                reference = reference.delimited()
            )),
            Type::Bool => RustExpr::atom(format!(
                "(if *{reference} {{ \"True\" }} else {{ \"False\" }}).to_owned()",
                reference = reference.tight()
            )),
            Type::Optional(inner, _) => {
                let inner_repr = self.python_repr_expr(&item, *inner)?;
                RustExpr::atom(format!(
                    "match {reference} {{ Some(smelt_item) => {inner_repr}, None => \"None\".to_owned() }}",
                    reference = reference.delimited(),
                    inner_repr = inner_repr.delimited()
                ))
            }
            Type::List(inner) => {
                let inner_repr = self.python_repr_expr(&item, *inner)?;
                RustExpr::chain(format!(
                    "format!(\"[{{}}]\", ({reference}).borrow().iter().map(|smelt_item| {inner_repr}).collect::<Vec<String>>().join(\", \"))",
                    reference = reference.delimited(),
                    inner_repr = inner_repr.delimited()
                ))
            }
            Type::Tuple(members) => {
                let parts = members
                    .iter()
                    .enumerate()
                    .map(|(index, member)| {
                        self.python_repr_expr(
                            &RustExpr::atom(format!(
                                "&({reference}).{index}",
                                reference = reference.delimited()
                            )),
                            *member,
                        )
                        .map(RustExpr::into_string)
                    })
                    .collect::<Option<Vec<_>>>()?;
                // The empty tuple's repr is `()`; an empty `[]` array has no
                // element type for `join` to infer.
                if parts.is_empty() {
                    return Some(RustExpr::chain("String::from(\"()\")"));
                }
                let trailing = if parts.len() == 1 { "," } else { "" };
                RustExpr::chain(format!(
                    "format!(\"({{}}{trailing})\", [{}].join(\", \"))",
                    parts.join(", ")
                ))
            }
            _ => return None,
        })
    }

    /// The format specifier and argument text that print `operand` as a
    /// console call does, in the language selected by `absent` (`None` is
    /// Python's `print`, whose `str(value)` spellings differ from JavaScript's).
    pub(super) fn console_arg(
        &self,
        operand: &Operand,
        absent: AbsentSpelling,
    ) -> Result<(&'static str, String), EmitError> {
        let ty = self.operand_ty(operand)?;
        if let Some(absence) = self.mir.types.get(ty).and_then(Type::bare_absence) {
            // The language's word for the absent value: `console.log(null)` is
            // `null`, `console.log(undefined)` is `undefined`, Python's
            // `print(None)` is `None`.
            Ok(("{}", format!("{:?}", absent.text_for(absence))))
        } else if absent == AbsentSpelling::None
            && matches!(self.mir.types.get(ty), Some(Type::Bool))
        {
            // Python's `print` writes `str(value)`, and `str(True)` is `True`;
            // Rust's `Display` (and JavaScript) write `true`. `AbsentSpelling`
            // is the console's language: `None` is Python's `print`.
            Ok((
                "{}",
                format!(
                    "if {} {{ \"True\" }} else {{ \"False\" }}",
                    self.operand_expr(operand)?.delimited()
                ),
            ))
        } else if matches!(self.mir.types.get(ty), Some(Type::PyValue)) {
            // Its `Display` is the `str` of whatever it holds.
            Ok((
                "{}",
                self.operand_expr(operand)?.read_in_place().into_string(),
            ))
        } else if self.is_py_exception_type(ty) || self.is_py_exception_args_type(ty) {
            // `print(e)` writes `str(e)`, the exception's `Display`.
            Ok((
                "{}",
                self.operand_expr(operand)?.read_in_place().into_string(),
            ))
        } else if absent == AbsentSpelling::None && self.union_has_py_repr(ty) {
            // A Python union of printable members (`int | float`, the result
            // of a mixed `max`) writes its live member's `str`, never the
            // erased carrier's JavaScript spelling (`4.0`, not `4`).
            Ok((
                "{}",
                format!(
                    "SmeltPyRepr::py_str({})",
                    self.operand_expr(operand)?.looked_at().delimited()
                ),
            ))
        } else if absent == AbsentSpelling::None
            && matches!(
                self.mir.types.get(ty),
                Some(Type::List(_) | Type::Tuple(_) | Type::Dict(_, _) | Type::Set(_))
            )
            && self.type_has_py_repr(ty)
        {
            // Python's `print` of a container writes `str(container)`, built
            // from each element's `repr` (`['a', True, None]`), not Rust's
            // `Debug` (`["a", true, ()]`).
            Ok((
                "{}",
                format!(
                    "SmeltPyRepr::py_repr({})",
                    self.operand_expr(operand)?.looked_at().delimited()
                ),
            ))
        } else if self.console_inspects(ty, absent) && self.needs_inspector(ty, &[]) {
            // A `T | null` inside it draws its absent value as `null`, which
            // the Rust storage type's impl cannot tell from `undefined`
            // (`emitter::absent_value`).
            Ok((
                "{}",
                self.console_text_of(ty, self.operand_expr(operand)?.looked_at().delimited())?,
            ))
        } else if self.console_inspects(ty, absent) {
            // A container, record or union prints the way Node's
            // `util.inspect` draws it (`[ 1, 2 ]`, `{ x: 1 }`, `Map(1) { .. }`),
            // through the trait impl of the value's own Rust type; see
            // `console_inspect_prelude`.
            Ok((
                "{}",
                format!(
                    "{}::{}({})",
                    console_inspect_prelude::INSPECT_TRAIT,
                    console_inspect_prelude::CONSOLE_TEXT_METHOD,
                    self.operand_expr(operand)?.looked_at().delimited()
                ),
            ))
        } else if absent == AbsentSpelling::Undefined && self.console_draws_erased(ty) {
            self.context.mark_console_inspect_used();
            Ok((
                "{}",
                format!(
                    "{}::{}({})",
                    console_inspect_prelude::INSPECT_TRAIT,
                    console_inspect_prelude::CONSOLE_TEXT_METHOD,
                    self.erase(operand)?.looked_at().delimited()
                ),
            ))
        } else if absent == AbsentSpelling::None
            && matches!(self.mir.types.get(ty), Some(Type::List(_) | Type::Tuple(_)))
            && let Some(repr) = self.python_repr_expr(&self.operand_expr(operand)?.looked_at(), ty)
        {
            Ok(("{}", repr.into_string()))
        } else if matches!(
            self.mir.types.get(ty),
            Some(Type::List(_) | Type::Dict(_, _) | Type::Tuple(_))
        ) {
            Ok((
                "{:?}",
                self.operand_expr(operand)?.read_in_place().into_string(),
            ))
        } else if matches!(self.mir.types.get(ty), Some(Type::Optional(..))) {
            // An `Optional<T>` prints the value INSIDE it, never the Rust
            // wrapper. `{:?}` on an `Option` put `Some("ada")` / `None` into
            // program output, which is a shape no JavaScript runtime prints.
            Ok((
                "{}",
                self.console_optional_expr(operand, absent)?.into_string(),
            ))
        } else if matches!(self.mir.types.get(ty), Some(Type::BigInt)) {
            // `console.log(10n)` prints `10n`: the console shows a bigint with
            // its suffix, where `String(10n)` (and a template) is `"10"`.
            Ok((
                "{}n",
                self.operand_expr(operand)?.read_in_place().into_string(),
            ))
        } else if absent == AbsentSpelling::None
            && matches!(self.mir.types.get(ty), Some(Type::Int | Type::PyInt))
        {
            // Python's `int` is an integer, not a JavaScript number: `print`
            // writes its decimal digits, exactly (no `f64` round trip).
            Ok((
                "{}",
                self.operand_expr(operand)?.read_in_place().into_string(),
            ))
        } else if absent == AbsentSpelling::None
            && matches!(self.mir.types.get(ty), Some(Type::Float))
        {
            // Python's `print(12.0)` writes `repr(12.0)`, `12.0`.
            Ok((
                "{}",
                format!(
                    "{fn_name}({})",
                    self.operand_expr(operand)?.delimited(),
                    fn_name = smelt_stdlib::runtime_symbols::number_text::PY_FLOAT_REPR_FN,
                ),
            ))
        } else if matches!(self.mir.types.get(ty), Some(Type::Int | Type::Float)) {
            // A NUMBER goes through the console's own formatter, not Rust's
            // `Display`: JavaScript switches to exponential notation at both
            // ends of the range (`1e+21`, `1e-7`), prints `Infinity` where Rust
            // prints `inf`, and — this being `util.inspect` rather than
            // `String()` — shows a negative zero as `-0`.
            let width = if matches!(self.mir.types.get(ty), Some(Type::Int)) {
                " as f64"
            } else {
                ""
            };
            Ok((
                "{}",
                format!(
                    "{fn_name}({}{width})",
                    self.operand_expr(operand)?.delimited(),
                    fn_name = smelt_stdlib::runtime_symbols::number_text::CONSOLE_NUMBER_FN,
                ),
            ))
        } else if matches!(
            self.mir.types.get(ty),
            Some(Type::Bool | Type::String | Type::PyStr | Type::Unknown)
        ) {
            // These render through their own `Display` impl, which matches
            // JavaScript: a bool and a string print as themselves, and
            // `Display for SmeltUnknown` routes its number tag through the
            // spec's rule.
            //
            // An erased value takes the SPEC's rule rather than the console's,
            // which differs for exactly one value: `console.log(-0)` prints
            // `-0` in Node and this prints `0`. Distinguishing them here is not
            // possible — an operand typed `Unknown` does not always emit a
            // `SmeltUnknown` expression (a typed-array element read is an
            // `f64`), so the console formatter cannot be applied on the static
            // type alone. A `SmeltConsoleFormat` trait with one impl per
            // reachable Rust type would close it; see
            // `blocker-logs/hono-fetch-demand.md`.
            Ok((
                "{}",
                self.operand_expr(operand)?.read_in_place().into_string(),
            ))
        } else {
            // A class instance, generic type parameter, union, function, or set
            // has no Rust `Display` impl, so `{}` would fail to compile (E0277).
            // Erase to the runtime `SmeltUnknown` form, which does implement
            // `Display`, matching how the same values stringify everywhere
            // else. NOT wrapped in the console formatter: `erase_rendered`
            // is the identity for a type that is already erased at runtime, so
            // the text here is not always a `SmeltUnknown` (a typed-array
            // element read is an `f64`), and none of the shapes that reach this
            // arm is a number needing the `-0` spelling.
            Ok((
                "{}",
                self.erase_rendered(&self.operand_expr(operand)?, ty)?
                    .into_string(),
            ))
        }
    }

    /// Whether a JavaScript console draws a `ty` through its erased form.
    ///
    /// An iterator result is the `{ value, done }` object, and the erased
    /// carrier is what draws an object. A container, class or union of a Rust
    /// generic has no `SmeltInspect` impl to call: the generic carries no such
    /// bound, so its values print through the erased carrier their bound
    /// provides. A record backed by a `SmeltJsMap` (its keys are not plain
    /// strings) has no object rendering of its own either; erased, it is the
    /// object JavaScript prints, keyed by property-key strings. Nor has a union with
    /// one of these.
    pub(super) fn console_draws_erased(&self, ty: TypeId) -> bool {
        match self.mir.types.get(ty) {
            Some(Type::GeneratorResult { .. } | Type::TypeParam { .. }) => true,
            Some(Type::Dict(key, _)) if self.dict_uses_js_key_map(*key) => true,
            Some(Type::Union(arms)) if arms.iter().any(|arm| self.console_draws_erased(*arm)) => {
                true
            }
            Some(
                Type::List(_)
                | Type::Dict(_, _)
                | Type::Tuple(_)
                | Type::Set(_)
                | Type::JsMap(..)
                | Type::Class { .. }
                | Type::Union(_),
            ) => self.type_mentions_any(ty, &self.current_function_type_params()),
            _ => false,
        }
    }

    /// Render an `Optional<T>` console argument as a `String` expression.
    ///
    /// The present arm renders the inner value the way `console.log` renders
    /// that type on its own, so the wrapper is invisible: a `string | undefined`
    /// holding `"ada"` prints `ada`, and a `number[] | undefined` holding
    /// `[1, 2]` prints through the container's `{:?}`.
    ///
    /// # Which word the absent arm prints
    ///
    /// The optional's own type says which absent value its `None` is
    /// (`smelt_hir::Absence`): a `string | null` prints `null`, a
    /// `string | undefined` (`find`, `pop`, `Map.get`, an optional property,
    /// `?.`) prints `undefined`. A type admitting both is two layers, and each
    /// layer prints its own word.
    fn console_optional_expr(
        &self,
        operand: &Operand,
        absent: AbsentSpelling,
    ) -> Result<RustExpr, EmitError> {
        let ty = self.operand_ty(operand)?;
        let Some(&Type::Optional(inner, absence)) = self.mir.types.get(ty) else {
            return Err(EmitError::new(
                "console optional rendering requires an optional operand",
            ));
        };
        let present = self.console_value(&RustExpr::path("smelt_value"), inner, absent)?;
        Ok(RustExpr::atom(format!(
            "match {} {{ Some(smelt_value) => {present}, None => {:?}.to_owned() }}",
            self.operand_expr(operand)?.looked_at().delimited(),
            absent.text_for(absence),
            present = present.delimited()
        )))
    }

    /// Render `value_text` of type `ty` as a `String` expression, console-style.
    ///
    /// The same three cases as [`Self::console_arg`], but producing an
    /// owned `String` rather than a format-spec pair, so it can be used inside a
    /// match arm. `value_text` names a *reference* to the value.
    fn console_value(
        &self,
        value_text: &RustExpr,
        ty: TypeId,
        absent: AbsentSpelling,
    ) -> Result<RustExpr, EmitError> {
        if let Some(absence) = self.mir.types.get(ty).and_then(Type::bare_absence) {
            return Ok(RustExpr::chain(format!(
                "{:?}.to_owned()",
                absent.text_for(absence)
            )));
        }
        // Python's `print` writes `str(value)`: `1.0`, `True`, `['a']`, which
        // Rust's `Display`/`Debug` spell `1`, `true`, `["a"]`.
        if absent == AbsentSpelling::None && self.type_has_py_repr(ty) {
            return Ok(RustExpr::chain(format!(
                "SmeltPyRepr::py_str({value_text})",
                value_text = value_text.delimited()
            )));
        }
        if matches!(
            self.mir.types.get(ty),
            Some(Type::List(_) | Type::Dict(_, _) | Type::Tuple(_))
        ) {
            return Ok(RustExpr::atom(format!(
                "format!(\"{{:?}}\", {value_text})",
                value_text = value_text.delimited()
            )));
        }
        // A number takes the console's own formatter, as a bare argument does.
        if absent != AbsentSpelling::None
            && let Some(number @ (Type::Int | Type::FixedInt(_) | Type::Float)) =
                self.mir.types.get(ty)
        {
            let width = if matches!(number, Type::Float) {
                ""
            } else {
                " as f64"
            };
            return Ok(RustExpr::chain(format!(
                "{fn_name}(*{value_text}{width})",
                fn_name = smelt_stdlib::runtime_symbols::number_text::CONSOLE_NUMBER_FN,
                value_text = value_text.delimited()
            )));
        }
        if matches!(
            self.mir.types.get(ty),
            Some(Type::Bool | Type::Int | Type::Float | Type::String | Type::PyStr | Type::Unknown)
        ) {
            return Ok(RustExpr::atom(format!(
                "format!(\"{{}}\", {value_text})",
                value_text = value_text.delimited()
            )));
        }
        // A nested optional recurses, so `Array<string | undefined>`'s element
        // prints its own inner value rather than a wrapper.
        if let Some(&Type::Optional(inner, absence)) = self.mir.types.get(ty) {
            let present = self.console_value(value_text, inner, absent)?;
            return Ok(RustExpr::atom(format!(
                "match {value_text} {{ Some(smelt_value) => {present}, None => {:?}.to_owned() }}",
                absent.text_for(absence),
                value_text = value_text.delimited(),
                present = present.delimited()
            )));
        }
        // Every remaining non-`Display` type takes the same erasure route the
        // top-level argument takes.
        let erased = self.erase_rendered(&value_text.cloned_value(), ty)?;
        Ok(RustExpr::atom(format!(
            "format!(\"{{}}\", {erased})",
            erased = erased.delimited()
        )))
    }
}

/// The accessor the view handle `self` of the record `rust_name` holds for its property
/// `stored`, or one of the value `read` when the object was built as another record.
fn held_accessor_text(rust_name: &str, stored: &str, read: &str) -> String {
    format!(
        "self.0.clone().smelt_any().downcast::<{record_cell}>().map_or_else(|_| SmeltAccessor::constant({read}.clone()), |smelt_own| ::std::cell::RefCell::borrow(&smelt_own).{stored}.clone())",
        record_cell = crate::record_cell::cell_type(rust_name, "")
    )
}
