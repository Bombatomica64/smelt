//! Internal Rust source emission helpers split by concept.
#![allow(
    clippy::wildcard_imports,
    reason = "emitter shards share a common private helper surface through the parent module"
)]
#![allow(
    clippy::redundant_pub_crate,
    reason = "the private emitter module exposes helpers to its parent codegen module"
)]

use crate::classes::{NominalStorage, type_holds_function};
use crate::generic_bindings::CalleeTypeParamBindings;
use crate::runtime_demand::{Need, RuntimeDemand};
use crate::rust::RustExpr;
use crate::thrown::ERROR_BOX;
use crate::type_substitution::{Resolved, TypeSubstitution};
use crate::union_instances::UnionInstance;
use crate::{EmitError, compact_index, id_index};
use call_decision::StaticCall;
use literals::operand_mutation_root;
use render_scope::RenderScope;
use smelt_hir::{FileId, PropertyLookup, Span, Symbol, Type, TypeId};
use smelt_mir::{
    AbsentSpelling, BasicBlock, BodyOwner, BuiltinFn, Callee, ConsoleArgs, Constant, FuncId,
    HirOrigin, LocalDecl, LocalId, LocalKind, Mir, MirClass, MirClosure, MirDescriptor, MirField,
    MirFunction, MirListSpliceItem, NegativeIndex, Operand, Place, Read, Rvalue, Statement,
    Terminator,
};
use smelt_stdlib::runtime_symbols::markers::*;
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
};

/// Pick the environment a *callee-owned* type renders in at one call site.
///
/// A callee's `T` has no meaning in the caller's world: [`smelt_hir::Symbol`] is
/// name-interned, so rendering a callee type under the caller's lexical scope
/// captures a same-named caller parameter and erases every other one (`E0631`).
///
/// There are exactly two sound answers, and which one applies is decided once
/// per call site rather than once per argument:
///
/// * the site **monomorphized** the callee — every one of its type parameters is
///   pinned to a concrete type, and the sibling value arguments were passed
///   through at those types. The callee's names are then spelled at their
///   bindings and nothing is left to the lexical scope, which is why the base is
///   [`TypeSubstitution::erased`] rather than the caller's scope: a caller `T`
///   must not shadow the binding for a callee `T`;
/// * the site did **not** monomorphize — every argument is instead coerced to
///   the callee's declared parameter type as rendered in the caller's lexical
///   scope, so the callee is instantiated at whatever that rendering produced.
///   Rendering the callback in the same scope reproduces exactly that
///   instantiation, which is why this arm keeps the caller's scope instead of
///   erasing.
///
/// Mixing the two is precisely what fails to compile.
fn callee_substitution<'a>(
    caller_scope: &'a HashSet<Symbol>,
    callee_bindings: Option<&'a CalleeTypeParamBindings>,
) -> TypeSubstitution<'a> {
    match callee_bindings {
        Some(bindings) => TypeSubstitution::erased().with_bindings(bindings),
        None => TypeSubstitution::lexical(caller_scope),
    }
}

/// Scope guard that renders text for a hoisted module-level item.
///
/// Sets [`FunctionEmitter::hoisted_module_item`] for as long as it lives and
/// restores the previous value on drop, so an early `?` inside the rendered
/// region cannot leave the emitter stuck in the module-level scope.
struct HoistedModuleItemScope<'e, 'm> {
    /// The emitter whose render scope this guard switched.
    emitter: &'e FunctionEmitter<'m>,
    /// The scope flag to restore on drop.
    previous: bool,
}

impl<'e, 'm> HoistedModuleItemScope<'e, 'm> {
    /// Enter the module-level render scope on `emitter`.
    fn enter(emitter: &'e FunctionEmitter<'m>) -> Self {
        let previous = emitter.hoisted_module_item.replace(true);
        Self { emitter, previous }
    }
}

impl Drop for HoistedModuleItemScope<'_, '_> {
    /// Restore whatever render scope was active before this guard.
    fn drop(&mut self) {
        self.emitter.hoisted_module_item.set(self.previous);
    }
}

/// Hash set of MIR block ids using a fast, non-DoS-resistant hasher.
///
/// The control-flow reachability queries (`block_reaches_target*`,
/// `block_can_reach`, …) build short-lived visited sets keyed by `BlockId`, a
/// dense `u32`. Profiling `emit_crate` on es-toolkit showed the default
/// SipHash's per-key cost dominating those queries; `FxHashSet` hashes a `u32`
/// in a couple of instructions and removes that cost without changing behavior.
pub(crate) type BlockIdSet = rustc_hash::FxHashSet<smelt_mir::BlockId>;

pub(crate) mod absence_policy;
mod absent_value;
mod aggregate_literal;
mod async_op;
mod backend_erasure;
mod bigint;
mod binary_ops;
mod binding_storage;
mod body_analyses;
mod borrowed_selector;
pub(crate) mod bound_dispatch;
mod bound_functions;
mod call;
pub(crate) mod call_attribution;
mod call_decision;
pub(crate) use call_decision::{CallDecisions, erased_calls};
mod call_generics;
mod call_sites;
mod callable_object;
mod callback_handle;
mod callback_signature;
mod capture_analysis;
mod catch_region;
mod cfg_queries;
mod class_getter_slot;
mod class_keyed_read;
mod class_keyed_write;
mod closure_call;
mod closures;
mod coercion;
mod element_ref;
mod enumeration;
mod proto_argument;
pub(crate) mod record_absence;
mod record_spread;
mod render_state;
mod structured_clone;
pub(crate) mod typedness;
pub(crate) use coercion::record as record_coercion;
mod blob;
mod console_format;
mod console_inspect;
mod construct;
mod container_view;
mod control_flow;
mod control_flow_match;
mod core;
mod cycle_capture;
mod date_clock;
mod default_value;
mod dict_entry_update;
mod early_argument;
pub(crate) mod emit_role;
mod erased_index;
/// Emission of the operations that can throw.
mod fallible_op;
mod fetch_types;
mod field_access;
mod fixed_int;
mod flow_state;
mod function_identity_eq;
mod function_item;
mod function_name;
mod helper_reservation;
mod local_binding;
mod slot_function_names;
mod url;
pub(crate) use function_item::static_method_rust_name;
mod abort_signal;
mod crypto;
pub(crate) mod deep_equality;
mod form_data;
mod generator;
mod generic_scrutinee;
mod generic_trial;
mod generic_union_argument;
mod host_interop;
mod host_member_read;
mod host_module;
mod http_server;
mod in_bounds;
pub(crate) mod inherited_render;
mod instance_absence;
mod instance_of;
mod instance_view;
mod json_decode;
mod list;
mod list_link;
mod list_mutation;
mod list_ordering;
mod list_query;
pub(crate) mod literals;
pub(crate) mod live_view;
mod local_analysis;
mod local_declaration;
mod local_use;
mod map;
mod map_key_bounds;
mod mut_list_call;
mod numeric;
mod object_integrity;
mod operand;
mod optional_access;
mod optional_equality;
mod place;
mod place_type;
pub(crate) mod plan;
mod polymorphic_cast;
mod post_dominance;
mod present_value;
mod primitive_cast;
mod py_collections;
mod py_exception;
mod py_int;
mod py_memo;
mod py_str;
pub(crate) mod py_text_protocol;
mod python_equality;
pub(crate) mod python_value;
mod receiver_bound_slot;
mod record_slot_abi;
mod redeclared_field;
mod regexp_patterns;
mod render_scope;
mod rendered_value;
mod rest_list;
mod rvalue;
/// Debug-only emitter self-consistency checks; the module does not exist in a
/// release build, so neither do its assertions or their call sites.
#[cfg(debug_assertions)]
mod seam_assertions;
mod set;
mod sqlite;
mod static_call_args;
mod static_dispatch;
mod statics_frame;
mod string_units;
mod strings;
mod strings_io;
mod structural_view;
mod text_codec;
mod this_frame;
mod throw;
mod throwing_join;
mod truthiness;
mod tuple;
mod type_facts;
mod typed_array;
pub(crate) use type_facts::js_map_key_is_typed;
mod code_unit_locals;
mod typeof_str_locals;
mod vec_list_locals;
pub(crate) use vec_list_locals::by_function as vec_list_locals_by_function;
mod types;
pub(crate) mod union;
mod union_projection;
pub(crate) mod untyped_reads;
/// Property writes through an erased view of a reference-class instance.
pub(crate) mod view_write_through;
mod virtual_slots;
mod vitest_mock;
pub(crate) mod weak_receiver;
mod widened_view;

pub(crate) use callback_handle::is_erased_unknown_rest_function_in;
pub(crate) use capture_analysis::parameter_is_mutable_reference;
pub(crate) use console_format::{
    conversion_needs, is_drawn_directive, is_format_object, is_format_scalar,
};
pub(crate) use console_inspect::emit_console_inspect_support;
pub(crate) use json_decode::emit_json_decoders;
pub(crate) use list_link::emit_linked_function_impls;
use list_link::{absent_erasure, is_container_of_functions};
pub(crate) use literals::method_mutates_this;
use literals::{assigned_locals, constant_expr};
use rendered_value::RenderedValue;
pub(crate) use structured_clone::emit_structured_clone_support;
use types::MutablePrefix;
pub(crate) use union::emit_union_definitions;

/// Runtime state an emitted native test resets before its body.
///
/// Only the event loop's queues: every step of a test file's runner gets an
/// async runtime of its own (`test_runner.rs`), so a job or timer a finished
/// test left pending cannot run in the next one's. Vitest's one event loop
/// would still run it; that is a known divergence. The mocked clock is NOT
/// reset: vitest keeps one `FakeTimers` instance (and the real clock) for the
/// whole file, and resets between tests only what the `restoreMocks`,
/// `mockReset`, `clearMocks`, `unstubEnvs` and `unstubGlobals` options ask for
/// (`clearModuleMocks`), all off by default, so a `vi.setSystemTime` one test
/// makes is what the next test reads.
///
/// The flag is set only when the program uses the timer runtime, so a crate
/// that never touches it emits no reset.
#[derive(Clone, Copy)]
struct TestRuntimeResets {
    /// Virtual timer queue and job state.
    timers: bool,
}

/// Precomputed crate-level codegen facts shared by all function emitters.
/// The visibility a free function's definition is written with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FreeFunctionVisibility {
    /// Private to its module: the crate root, where every call can see it.
    Private,
    /// Visible to the crate root, which re-exports a sibling module's functions.
    Crate,
}

impl FreeFunctionVisibility {
    /// The text in front of `fn`.
    const fn text(self) -> &'static str {
        match self {
            Self::Private => "",
            Self::Crate => "pub(crate) ",
        }
    }
}

/// A call returning its callee's own generic unions, while the result converts.
#[derive(Debug, Clone)]
pub(crate) struct UnionReturn {
    /// The callee's declared return, which says where its unions are.
    pub(crate) declared: TypeId,
    /// What the call binds the callee's type parameters to.
    pub(crate) bindings: CalleeTypeParamBindings,
}

/// Program-wide facts and memos shared by every function emitter of one crate.
pub(crate) struct EmitContext {
    /// Everything a body render writes into the context (see
    /// [`render_state::MintedItems`]).
    minted: render_state::MintedItems,
    /// The type ID of the None type.
    pub(crate) none_ty: TypeId,
    /// Whether each union asked about so far is stored as a generated enum; a
    /// pure function of the MIR that every read of a union member asks.
    pub(crate) concrete_unions: RefCell<HashMap<TypeId, bool>>,
    /// The object types asked which arm of a union they enter
    /// ([`crate::union_arm_fit`]).
    pub(crate) record_facts: crate::union_arm_fit::RecordFacts,
    /// The unions the fields of generic declarations are declared with, found
    /// on first ask; see [`Self::union_instance`].
    field_unions: std::cell::OnceCell<crate::union_instances::FieldUnions>,
    /// Which union's enum stores each union asked about so far.
    union_instances: elsa::FrozenMap<TypeId, Box<Option<UnionInstance>>>,
    /// Each class's flattened field layout, derived on first ask; see
    /// [`Self::class_layout`].
    class_layouts: crate::classes::ClassLayouts,
    /// The descriptor each (class, field) resolves to, as the declaring
    /// class and the descriptor's index; see [`Self::field_descriptor`].
    field_descriptors: crate::classes::ClassMemberMemo<Option<(Symbol, usize)>>,
    /// The nested ancestor level storing each (class, field); see
    /// [`Self::nested_slot_level`].
    nested_slot_levels: crate::classes::ClassMemberMemo<Option<Symbol>>,
    /// The class names some interned `Type::Class` names, computed on first
    /// ask; see [`Self::is_class_type_name`].
    class_type_names: std::cell::OnceCell<HashSet<Symbol>>,
    /// Every (subclass, ancestor method) pair a `super` call reaches, found
    /// once per crate; see [`Self::super_calls`].
    super_calls: std::cell::OnceCell<Vec<(Symbol, FuncId)>>,
    /// The answer of [`Self::initializes_again`].
    initializes_again: std::cell::OnceCell<bool>,
    /// The value type that stores the records of each ([`crate::record_storage`]).
    record_storages: std::cell::OnceCell<HashMap<TypeId, TypeId>>,
    /// The generic call whose union-typed result is being converted to its
    /// destination (`FunctionEmitter::call_result_at`): the callee's own
    /// type-parameter arms resolve through its bindings.
    pub(crate) union_return: RefCell<Option<UnionReturn>>,
    /// The function type parameters that lift to Rust generics
    /// (`crate::generic_lifting::liftable_type_params`), computed on first
    /// use: a union arm of one of them is a generic enum's parameter
    /// (`crate::union_storage::union_is_concrete`).
    pub(crate) union_arm_params: RefCell<Option<HashSet<Symbol>>>,
    /// Whether the program builds through `new value.constructor()` anywhere
    /// (`Rvalue::ConstructLike`), which is what a class's erased `constructor`
    /// entry is for; computed on first ask.
    pub(crate) constructs_like: std::cell::OnceCell<bool>,
    /// The closure each function-typed slot provably holds, computed on first
    /// ask ([`slot_function_names`]).
    slot_functions: std::cell::OnceCell<slot_function_names::SlotFunctions>,
    /// See [`crate::generic_lifting::LiftingFacts`].
    lifting_facts: crate::generic_lifting::LiftingFacts,
    /// What this program demands of the runtime, computed once.
    demand: RuntimeDemand,
    /// See [`Self::linked_functions`].
    linked_functions: HashSet<TypeId>,
    /// Which frames must discard the `this` channel's receiver at entry
    /// (`this_frame`).
    this_channel: smelt_mir::this_channel::ThisChannelPlan,
    /// The module bodies `main` runs at start, in order (`crate::startup`).
    startup: Vec<crate::startup::StartupBody>,
    /// Whether the render under trial touched the erased carrier; see
    /// [`Self::note_carrier_use`].
    carrier_touched: std::cell::Cell<bool>,
    /// The emitter site that first touched the carrier since the last
    /// [`Self::take_carrier_touched`], for the `SMELT_GENERIC_TRIAL_TRACE`
    /// demotion-reason report (`FunctionEmitter::renders_real_generics`).
    carrier_first_touch: std::cell::Cell<Option<&'static std::panic::Location<'static>>>,
    /// Whether the render under trial emitted a demotion token, text that
    /// exists only to make the trial erase the caller
    /// (`FunctionEmitter::demoting_erased_argument_expr`); see
    /// [`Self::request_trial_demotion`].
    demotion_requested: std::cell::Cell<bool>,
    /// Nesting of real dynamic boundaries, inside which a carrier use does not
    /// count.
    carrier_boundaries: std::cell::Cell<usize>,
    /// Whether the render under trial erased a whole own `T` through its
    /// `IntoSmeltUnknown` bound; see [`Self::bound_conversion`].
    bound_conversion_used: std::cell::Cell<bool>,
    /// The generated traits of class- and interface-bounded type parameters
    /// (see [`crate::bound_traits`]).
    bound_traits: crate::bound_traits::BoundTraitPlan,
    /// Runtime state every emitted native test resets before its body.
    test_runtime_resets: TestRuntimeResets,
    /// Every declared item's Rust name (see [`crate::names`]).
    names: crate::names::RustNames,
    /// Emitted parameter types keyed by the emitted item's identity.
    function_param_types: HashMap<function_item::SignatureKey, Vec<TypeId>>,
    /// Emitted return types keyed by the emitted item's identity.
    function_return_types: HashMap<function_item::SignatureKey, TypeId>,
    /// Function parameters that must use an owned callback handle.
    owned_callback_params: HashSet<(FuncId, LocalId)>,
    /// MIR ids of free functions that emit real Rust generics.
    ///
    /// A generic free function only keeps real generics when its signature is
    /// generic-safe AND its body keeps every type parameter opaque (the body
    /// trial in [`FunctionEmitter::emit`]). This decision must be identical at
    /// the definition and at every call site — otherwise a call would pass an
    /// argument through concretely to a parameter that was actually emitted as
    /// erased `SmeltUnknown`. The set is computed once by
    /// [`EmitContext::populate_generic_functions`] and read through
    /// [`EmitContext::is_generic_function`].
    generic_functions: RefCell<HashSet<FuncId>>,
    /// Why the trials behind that set demoted a function.
    generic_demotions: RefCell<generic_trial::GenericDemotions>,
    /// Callback results used as Map keys, including through forwarding calls.
    map_key_bounds: HashSet<(FuncId, Symbol)>,
    /// The functions whose generic status the running trial asked about.
    generic_reads: RefCell<HashSet<FuncId>>,
    /// The analyses of the program's bodies, shared by every context that
    /// reads the same prepared program (see [`body_analyses`]).
    body_analyses: std::rc::Rc<body_analyses::BodyAnalyses>,
    /// What each call decided, once the representation plan is made
    /// ([`call_decision`]).
    call_decisions: Option<std::rc::Rc<CallDecisions>>,
    /// The type parameters told which absent value their `None` is
    /// ([`absence_policy`]); empty until the representation plan is made.
    absences: std::rc::Rc<absence_policy::AbsencePolicies>,
    /// Class symbols emitted as reference classes (handle newtype over
    /// `Rc<RefCell<Inner>>`), computed once by [`crate::classify`]. Every class
    /// not in this set stays a by-value value class with its current emission.
    reference_classes: HashSet<Symbol>,
    /// The Python classes written with `object`'s text (`crate::object_text`).
    object_text_classes: HashSet<Symbol>,
    /// The reference records whose erased and map views read and write the
    /// record itself (see [`live_view`]), computed once from the set above.
    live_records: HashSet<Symbol>,
    /// See [`live_view::map_viewed_classes`].
    map_viewed_classes: HashSet<Symbol>,
    /// See [`live_view::live_classes`].
    live_classes: HashSet<Symbol>,
    /// The reference records an erased object that contains itself may be
    /// converted to ([`crate::self_holding`]).
    self_holding_records: HashSet<Symbol>,
    /// The records with a generated `impl SmeltDeepEq` (`crate::deep_equality`).
    deep_equality: crate::deep_equality::DeepEquality,
    /// Classes whose instances carry the hidden runtime class tag, computed
    /// once by [`crate::class_identity::identity_classes`].
    identity_classes: HashSet<Symbol>,
    /// Records built from a function value that carry its identity token,
    /// computed once by [`crate::function_identity::token_records`].
    function_token_records: HashSet<Symbol>,
    /// Reference classes with reference subclasses, emitted as polymorphic
    /// handles over shared storage, computed once by
    /// [`crate::class_polymorphism::polymorphic_classes`].
    polymorphic_classes: HashSet<Symbol>,
    /// The Python classes whose instances are keys, or in one
    /// ([`crate::class_keys::keyed_classes`]).
    keyed_classes: HashSet<Symbol>,
    /// The widened generic classes ([`crate::class_widening`]).
    widened_classes: HashSet<Symbol>,
    /// Their types at known arguments whose handles may be views
    /// ([`crate::viewed_handles`]).
    viewed_handles: HashSet<TypeId>,
    /// The locals that hold only objects their function built, of those types.
    built_handles: HashSet<(FuncId, LocalId)>,
    /// The function types a generic class stores or answers
    /// ([`crate::stored_callables`]).
    stored_callables: crate::stored_callables::StoredCallables,
    /// The containers of functions that convert generically
    /// ([`crate::stored_shapes`]); empty until the plan is made.
    stored_shapes: std::rc::Rc<crate::stored_shapes::StoredShapes>,
    /// Which object shapes are viewed as which other shapes, sharing the
    /// object ([`crate::structural_views`]).
    structural_views: crate::structural_views::StructuralViews,
    /// The properties a view may leave holding a value their field cannot
    /// ([`crate::stray_storage`]).
    strays: crate::stray_storage::StrayPlan,
    /// Which static methods take their receiver class as a generic, and each
    /// class's statics trait ([`crate::static_receiver`]).
    static_receivers: crate::static_receiver::StaticReceiverPlan,
    /// Closures stored on the instance they capture, which capture it weakly
    /// (see [`weak_receiver`]).
    weak_receivers: weak_receiver::WeakReceiverPlan,
    /// Which types the cycle collector traces, and which records are its
    /// candidate roots ([`crate::cycle_collection`]).
    cycle_plan: crate::cycle_collection::CyclePlan,
    /// Which declared type-parameter positions each generated class and
    /// interface keeps in its emitted Rust, computed once by
    /// [`crate::generic_elision::compute`].
    ///
    /// A parameter the emitted Rust never spells is dropped from the struct,
    /// from every impl header and from every reference, so this map must be
    /// read by BOTH the declaration and the reference side or the two disagree
    /// on arity.
    type_param_elision: crate::generic_elision::TypeParamElision,
    /// Whether property writes through an erased reference-class view are
    /// forwarded to the instance (see [`view_write_through`]).
    erased_view_write_through: bool,
    /// Whether any body reads the dynamic `this` receiver channel (see
    /// [`receiver_bound_slot`]).
    program_reads_this: bool,
    /// What reading a value back from its untyped form has to know of the
    /// program (see [`untyped_reads`]).
    untyped_reads: untyped_reads::UntypedReads,
    /// Whether the crate carries a JavaScript `bigint` (see
    /// `Need::BigInt`). The `SmeltUnknown::BigInt` tag only
    /// exists in such a crate, so an exhaustive match over the erased carrier
    /// names that arm only when this is set.
    needs_bigint: bool,
    /// Why the conversion being rendered may move a Python value of no static
    /// type across the erased runtime (see [`python_value`]).
    python_crossing: std::cell::Cell<python_value::PythonCrossingState>,
}

/// The state of an [`EmitContext`]'s body-render outputs at one point, restored
/// when the checkpoint is dropped.
///
/// A body render does not only produce text: it MINTS module-level items into
/// the shared context as it goes — function-item value accessors (erased,
/// erased-`SmeltErasedFunction` and typed), hoisted record conversion and
/// adapter helpers — flags the `util.inspect` runtime as used, and records the
/// backend's own erasure decisions. The generic body-cleanliness trial
/// (`EmitContext::populate_generic_functions`) renders bodies whose text is
/// thrown away; without a rollback everything those renders minted was still
/// flushed into the crate (helpers no emitted code calls, ordinals shifted by
/// discarded renders, erasure records for decisions the real emission never
/// made). Holding a checkpoint across the trial makes a discarded render leave
/// nothing behind.
///
/// The outputs are cloned rather than journaled: trials run before any real
/// emission, when they are empty or hold only what earlier trials rolled
/// back, so the clones are of (near-)empty values.
pub(crate) struct ContextCheckpoint<'c> {
    /// The context restored on drop.
    context: &'c EmitContext,
    /// What the context had minted at the checkpoint.
    saved: render_state::MintedItems,
}

impl Drop for ContextCheckpoint<'_> {
    /// Restore every body-render output of the context to the checkpoint.
    fn drop(&mut self) {
        self.context.minted.restore(std::mem::take(&mut self.saved));
    }
}

impl EmitContext {
    /// Whether the union `ty` of `mir` is stored as a generated enum.
    pub(crate) fn is_stored_union(&self, mir: &Mir, ty: TypeId) -> bool {
        let cached = self.concrete_unions.borrow().get(&ty).copied();
        cached.unwrap_or_else(|| {
            let answer = self.has_own_enum(mir, ty) || self.field_union(mir, ty).is_some();
            self.concrete_unions.borrow_mut().insert(ty, answer);
            answer
        })
    }

    /// The value type that stores a record of `value` entries, when it can share
    /// them with a record of another type.
    pub(crate) fn record_storage(&self, mir: &Mir, value: TypeId) -> Option<TypeId> {
        self.record_storages
            .get_or_init(|| crate::record_storage::storages(mir))
            .get(&value)
            .copied()
    }

    /// Whether the arms of the union `ty` of `mir` give it an enum, with no
    /// generic record's field to store it for.
    pub(crate) fn has_own_enum(&self, mir: &Mir, ty: TypeId) -> bool {
        crate::union_storage::union_is_concrete(mir, ty, &|name| self.is_union_arm_param(mir, name))
    }

    /// Whether a union may hold the type parameter `name` as a generic arm:
    /// it is one `crate::generic_lifting::liftable_type_params` lifts.
    fn is_union_arm_param(&self, mir: &Mir, name: Symbol) -> bool {
        if self.union_arm_params.borrow().is_none() {
            let lifted = mir
                .functions
                .iter()
                .filter(|function| crate::generic_lifting::may_declare_own_generics(mir, function))
                .flat_map(|function| self.liftable_type_params(mir, function))
                .collect();
            *self.union_arm_params.borrow_mut() = Some(lifted);
        }
        self.union_arm_params
            .borrow()
            .as_ref()
            .is_some_and(|params| params.contains(&name))
    }

    /// The generic union whose enum stores the union `ty` of `mir`, at the
    /// arguments it does (`crate::union_instances`); `None` for a union with an
    /// enum of its own.
    pub(crate) fn union_instance(&self, mir: &Mir, ty: TypeId) -> Option<&UnionInstance> {
        self.field_union(mir, ty)
            .filter(|instance| instance.generic != ty)
    }

    /// The declared field union whose enum stores the union `ty` of `mir`, `ty`
    /// itself included.
    pub(crate) fn field_union(&self, mir: &Mir, ty: TypeId) -> Option<&UnionInstance> {
        if let Some(known) = self.union_instances.get(&ty) {
            return known.as_ref();
        }
        let instance = self
            .field_unions
            .get_or_init(|| {
                crate::union_instances::FieldUnions::of(
                    mir,
                    &|name| self.is_union_arm_param(mir, name),
                    self.lifting_facts.missing(mir),
                )
            })
            .instance(mir, ty);
        self.union_instances.insert(ty, Box::new(instance)).as_ref()
    }

    /// `arms`, the arms of the union `ty` of `mir`, in the order the enum that
    /// stores it declares them.
    pub(crate) fn arms_as_stored<'a>(
        &'a self,
        mir: &Mir,
        ty: TypeId,
        arms: &'a [TypeId],
    ) -> &'a [TypeId] {
        self.union_instance(mir, ty)
            .map_or(arms, |instance| &instance.arms)
    }

    /// The name of the generated enum that stores the union `ty` of `mir`.
    pub(crate) fn union_name(&self, mir: &Mir, ty: TypeId) -> String {
        let stored = self
            .union_instance(mir, ty)
            .map_or(ty, |instance| instance.generic);
        format!("SmeltUnion{}", stored.0)
    }

    /// The flattened field layout of `class` in `mir` (the MIR this context
    /// emits), derived once per class.
    pub(crate) fn class_layout(
        &self,
        mir: &Mir,
        class: &MirClass,
    ) -> std::rc::Rc<crate::classes::ClassLayout> {
        self.class_layouts.of(mir, class)
    }

    /// The descriptor `field` resolves to on the class `class`, as its
    /// declaring class and index: `search`'s answer, memoized for the crate
    /// (a pure function of the MIR, which no longer changes).
    pub(crate) fn field_descriptor(
        &self,
        class: Symbol,
        field: Symbol,
        search: impl FnOnce() -> Option<(Symbol, usize)>,
    ) -> Option<(Symbol, usize)> {
        self.field_descriptors.get_or(class, field, search)
    }

    /// The ancestor level of a nested class layout that stores `field` of
    /// `class` (`crate::class_polymorphism::storing_level`): `search`'s
    /// answer, memoized for the crate.
    pub(crate) fn nested_slot_level(
        &self,
        class: Symbol,
        field: Symbol,
        search: impl FnOnce() -> Option<Symbol>,
    ) -> Option<Symbol> {
        self.nested_slot_levels.get_or(class, field, search)
    }

    /// Whether some interned type of `mir` is the class type `name` (at any
    /// arguments).
    pub(crate) fn is_class_type_name(&self, mir: &Mir, name: Symbol) -> bool {
        self.class_type_names
            .get_or_init(|| {
                mir.types
                    .all()
                    .iter()
                    .filter_map(|ty| {
                        if let Type::Class { name: class, .. } = ty {
                            Some(*class)
                        } else {
                            None
                        }
                    })
                    .collect()
            })
            .contains(&name)
    }

    /// [`crate::classes::is_super_call`] through this context's layouts.
    pub(crate) fn is_super_call(&self, mir: &Mir, receiver: Symbol, function: FuncId) -> bool {
        crate::classes::is_super_call(mir, &self.class_layouts, receiver, function)
    }

    /// Every (subclass, ancestor method) pair a `super` call in `mir`
    /// reaches ([`crate::classes::super_calls`]), scanned once: each class's
    /// impl asks for it, and the MIR does not change during emission.
    pub(crate) fn super_calls(&self, mir: &Mir) -> &[(Symbol, FuncId)] {
        self.super_calls
            .get_or_init(|| crate::classes::super_calls(mir, &self.class_layouts))
    }

    /// [`crate::classes::initializes_again`], scanned once.
    pub(crate) fn initializes_again(&self, mir: &Mir) -> bool {
        *self
            .initializes_again
            .get_or_init(|| crate::classes::initializes_again(mir))
    }

    /// Builds crate-level name and signature indexes for Rust emission.
    pub(crate) fn new(mir: &Mir) -> Result<Self, EmitError> {
        Self::new_with(mir, crate::runtime_demand::GenericsCarrier::Always)
    }

    /// [`Self::new`], with the runtime demand's generics policy `generics`
    /// (see `runtime_demand::GenericsCarrier`).
    pub(crate) fn new_with(
        mir: &Mir,
        generics: crate::runtime_demand::GenericsCarrier,
    ) -> Result<Self, EmitError> {
        let none_ty = mir
            .types
            .lookup(&Type::UNDEFINED)
            .ok_or_else(|| EmitError::new("MIR is missing the undefined type"))?;
        let reference_classes = crate::classify::reference_classes(mir);
        let polymorphic_classes =
            crate::class_polymorphism::polymorphic_classes(mir, &reference_classes);
        // The widened generic classes (`crate::class_widening`), decided over
        // the handle arguments each class carries.
        let type_param_elision = crate::generic_elision::compute(mir);
        let widened_classes =
            crate::class_widening::widened_classes(mir, &reference_classes, &type_param_elision);
        let viewed_handles = crate::viewed_handles::viewed_handles(mir, &widened_classes);
        let built_handles = crate::viewed_handles::built_handles(mir, &viewed_handles);
        // Every declared item's Rust name, decided once by identity; see
        // `crate::names`. Declarations and references both read it.
        let mut names = crate::names::RustNames::plan(mir, none_ty, &reference_classes)?;
        let bound_traits = crate::bound_traits::BoundTraitPlan::compute(mir, &mut names)?;
        let mut function_param_types = HashMap::new();
        let mut function_return_types = HashMap::new();
        let mut function_param_type_priorities = HashMap::<function_item::SignatureKey, u8>::new();
        for function in &mir.functions {
            let params = function
                .params
                .iter()
                .map(|param| {
                    function
                        .locals
                        .get(id_index(param.0, "local index does not fit usize")?)
                        .map(|local| local.ty)
                        .ok_or_else(|| {
                            EmitError::new("function parameter references unknown local")
                        })
                })
                .collect::<Result<Vec<_>, _>>()?;
            let priority = emitted_signature_priority(function);
            // Keyed by the emitted item's identity, not its Rust name: a
            // method's name is unique only inside its own `impl` block (see
            // `function_item::SignatureKey`).
            let signature_key = function_item::SignatureKey::of(function);
            if function_param_type_priorities
                .get(&signature_key)
                .copied()
                .is_none_or(|existing| priority > existing)
            {
                function_param_types.insert(signature_key, params);
                function_return_types.insert(signature_key, function.return_ty);
                function_param_type_priorities.insert(signature_key, priority);
            }
        }
        let demand = RuntimeDemand::of_with(mir, &reference_classes, generics);
        let owned_callback_params = compute_owned_callback_params(mir, &demand, &widened_classes)?;
        let structural_views = crate::structural_views::StructuralViews::plan(mir);
        let strays = crate::stray_storage::StrayPlan::of(mir, &structural_views);
        crate::stray_storage::trace(mir, &structural_views, &strays);
        let mut map_viewed_classes =
            live_view::map_viewed_classes(mir, &reference_classes, &demand);
        map_viewed_classes.retain(|name| {
            !crate::class_polymorphism::in_polymorphic_hierarchy(mir, &polymorphic_classes, *name)
        });
        // A collected record's handle is the plain `Rc<RefCell<Inner>>`; a view
        // or polymorphic handle is opaque to the collector.
        let cycle_handles: HashSet<Symbol> = reference_classes
            .iter()
            .copied()
            .filter(|name| {
                !structural_views.is_target(*name)
                    && !crate::class_polymorphism::in_polymorphic_hierarchy(
                        mir,
                        &polymorphic_classes,
                        *name,
                    )
            })
            .collect();
        let weak_receivers = weak_receiver::WeakReceiverPlan::of(mir, &reference_classes);
        let cycle_plan = crate::cycle_collection::CyclePlan::plan(
            mir,
            &cycle_handles,
            &weak_receivers,
            demand.has(Need::Unknown),
        );

        let stored_callables =
            crate::stored_callables::StoredCallables::of(mir, &owned_callback_params);
        let mut context = Self {
            none_ty,
            bound_traits,
            test_runtime_resets: TestRuntimeResets {
                timers: demand.has(Need::Timers),
            },
            names,
            function_param_types,
            function_return_types,
            owned_callback_params,
            concrete_unions: ::std::cell::RefCell::default(),
            record_facts: crate::union_arm_fit::RecordFacts::default(),
            field_unions: std::cell::OnceCell::new(),
            union_instances: elsa::FrozenMap::new(),
            class_layouts: crate::classes::ClassLayouts::default(),
            field_descriptors: crate::classes::ClassMemberMemo::default(),
            nested_slot_levels: crate::classes::ClassMemberMemo::default(),
            class_type_names: std::cell::OnceCell::new(),
            super_calls: std::cell::OnceCell::new(),
            initializes_again: std::cell::OnceCell::new(),
            record_storages: std::cell::OnceCell::new(),
            union_return: ::std::cell::RefCell::default(),
            union_arm_params: ::std::cell::RefCell::default(),
            constructs_like: ::std::cell::OnceCell::new(),
            linked_functions: HashSet::new(),
            slot_functions: ::std::cell::OnceCell::new(),
            lifting_facts: crate::generic_lifting::LiftingFacts::of(mir),
            generic_functions: RefCell::new(HashSet::new()),
            generic_demotions: RefCell::default(),
            map_key_bounds: map_key_bounds::plan(mir),
            generic_reads: RefCell::new(HashSet::new()),
            body_analyses: std::rc::Rc::default(),
            call_decisions: None,
            absences: std::rc::Rc::default(),
            weak_receivers,
            function_token_records: crate::function_identity::token_records(mir),
            identity_classes: crate::class_identity::identity_classes(mir)
                .into_iter()
                .filter(|class| !polymorphic_classes.contains(class))
                .filter(|class| {
                    !crate::class_polymorphism::in_polymorphic_hierarchy(
                        mir,
                        &polymorphic_classes,
                        *class,
                    )
                })
                .collect(),
            polymorphic_classes,
            keyed_classes: crate::class_keys::keyed_classes(mir),
            widened_classes,
            viewed_handles,
            built_handles,
            stored_callables,
            stored_shapes: std::rc::Rc::default(),
            structural_views,
            strays,
            cycle_plan,
            live_records: live_view::live_records(mir, &reference_classes, &demand),
            map_viewed_classes,
            live_classes: live_view::live_classes(mir, &reference_classes, &demand),
            self_holding_records: crate::self_holding::self_holding_records(mir)
                .into_iter()
                .filter(|record| reference_classes.contains(record))
                .collect(),
            deep_equality: crate::deep_equality::DeepEquality::plan(mir, &reference_classes),
            object_text_classes: crate::object_text::object_text_classes(mir),
            reference_classes,
            static_receivers: crate::static_receiver::StaticReceiverPlan::compute(mir),
            type_param_elision,
            erased_view_write_through: view_write_through::program_writes_erased_fields(mir),
            program_reads_this: demand.has(Need::ThisRead),
            untyped_reads: untyped_reads::UntypedReads::of(mir),
            needs_bigint: demand.has(Need::BigInt),
            python_crossing: std::cell::Cell::default(),
            demand,
            this_channel: smelt_mir::this_channel::ThisChannelPlan::new(mir),
            carrier_touched: std::cell::Cell::new(false),
            carrier_first_touch: std::cell::Cell::new(None),
            demotion_requested: std::cell::Cell::new(false),
            carrier_boundaries: std::cell::Cell::new(0),
            bound_conversion_used: std::cell::Cell::new(false),
            minted: render_state::MintedItems::default(),
            startup: Vec::new(),
        };
        if live_view::holds_live_dicts(mir, &context) {
            context.demand = context.demand.with_need(Need::LiveDicts);
        }
        Ok(context)
    }

    /// The module bodies `main` runs at start, in order (`crate::startup`).
    pub(crate) fn startup(&self) -> &[crate::startup::StartupBody] {
        &self.startup
    }

    /// Set the module bodies `main` runs at start.
    pub(crate) fn set_startup(&mut self, startup: Vec<crate::startup::StartupBody>) {
        self.startup = startup;
    }

    /// Every declared item's Rust name.
    pub(crate) const fn names(&self) -> &crate::names::RustNames {
        &self.names
    }

    /// What this program demands of the runtime.
    pub(crate) const fn demand(&self) -> &RuntimeDemand {
        &self.demand
    }

    /// The function types the program converts both ways because a linked list
    /// holds them (`crate::list_links::SettledLinks`).
    pub(crate) const fn linked_functions(&self) -> &HashSet<TypeId> {
        &self.linked_functions
    }

    /// Capture everything a body render writes into this shared context, so a
    /// TRIAL render can be rolled back (see [`ContextCheckpoint`]).
    pub(crate) fn checkpoint(&self) -> ContextCheckpoint<'_> {
        ContextCheckpoint {
            context: self,
            saved: self.minted.clone(),
        }
    }

    /// Records that the output touched the erased runtime carrier.
    ///
    /// The generic trial reads this: a body that erases or inspects a value
    /// cannot keep its type parameters opaque.
    #[track_caller]
    pub(crate) fn note_carrier_use(&self) {
        if self.carrier_boundaries.get() == 0 {
            self.carrier_touched.set(true);
            if self.carrier_first_touch.get().is_none() {
                self.carrier_first_touch
                    .set(Some(std::panic::Location::caller()));
            }
        }
    }

    /// The emitter site that first touched the carrier since the last
    /// [`Self::take_carrier_touched`] (see [`Self::note_carrier_use`]).
    pub(crate) fn carrier_first_touch(&self) -> Option<&'static std::panic::Location<'static>> {
        self.carrier_first_touch.get()
    }

    /// Opens a real dynamic boundary, whose carrier uses say nothing about the
    /// surrounding body: a thrown payload, or a mutable-list adapter that erases
    /// and un-erases at the call it wraps. It closes when the guard drops.
    pub(crate) fn carrier_boundary(&self) -> CarrierBoundary<'_> {
        self.carrier_boundaries
            .set(self.carrier_boundaries.get().saturating_add(1));
        CarrierBoundary { context: self }
    }

    /// Opens the boundary of a whole own-`T` value erased through the
    /// `IntoSmeltUnknown` bound its lifted signature declares.
    ///
    /// The conversion is the bound's own method, which every instantiation
    /// supplies, so the generic trial does not count it as a carrier use. It
    /// is recorded instead ([`Self::take_bound_conversion_used`]): a lifted `T`
    /// that is a container at run time crosses the carrier whole, but a
    /// container OF `T` reaching an erased slot is rebuilt element by element
    /// and loses the JavaScript aliasing the erased signature keeps. The
    /// element erasures inside such a rebuild reach this same boundary, so a
    /// body that used it keeps its generics only when every erased seam keeps
    /// identity (`FunctionEmitter::erased_seams_keep_identity`), the MIR-level
    /// statement of "no container of `T` is rebuilt".
    ///
    /// Inside an already open real dynamic boundary (a mutable-list adapter,
    /// a thrown payload) nothing counts, so nothing is recorded either.
    pub(crate) fn bound_conversion(&self) -> CarrierBoundary<'_> {
        if self.carrier_boundaries.get() == 0 {
            self.bound_conversion_used.set(true);
        }
        self.carrier_boundary()
    }

    /// Answers whether a [`Self::bound_conversion`] was opened since the last
    /// call, and clears it.
    pub(crate) fn take_bound_conversion_used(&self) -> bool {
        self.bound_conversion_used.replace(false)
    }

    /// Answers whether the carrier was touched since the last call, and clears it.
    pub(crate) fn take_carrier_touched(&self) -> bool {
        self.carrier_first_touch.set(None);
        self.carrier_touched.replace(false)
    }

    /// Record that the render under trial needs its function erased whole:
    /// a `&mut` call argument whose caller and callee renderings disagree,
    /// with no bridge that keeps the callee's writes, or an optional `T`
    /// parameter read at `T`, whose absence only the erased carrier can keep. Neither
    /// a clean render nor the MIR-level lifting fallback
    /// (`generic_lifting::type_params_stay_opaque`) overrides that answer the
    /// way they override an ordinary carrier touch.
    pub(crate) fn request_trial_demotion(&self) {
        self.demotion_requested.set(true);
    }

    /// Answers whether a demotion was requested since the last call, and clears it.
    pub(crate) fn take_demotion_requested(&self) -> bool {
        self.demotion_requested.replace(false)
    }

    /// Record that a `console.log` argument renders through `SmeltInspect`.
    pub(crate) fn mark_console_inspect_used(&self) {
        self.minted.console_inspect_used.set(true);
    }

    /// Whether any `console.log` argument rendered through `SmeltInspect`.
    pub(crate) fn console_inspect_used(&self) -> bool {
        self.minted.console_inspect_used.get()
    }

    /// Record that the program being written uses `need`, one of
    /// [`crate::runtime_demand::EMITTED_NEEDS`]: the prelude, settled after
    /// the last body, carries it.
    pub(crate) fn note_emitted_need(&self, need: Need) {
        debug_assert!(
            crate::runtime_demand::EMITTED_NEEDS.contains(&need),
            "{need:?} is read by rendering choices, so only the scan may demand it"
        );
        let needs = &self.minted.emitted_needs;
        needs.set(needs.get().with_need(need));
    }

    /// The scan's demand with every need the written program recorded
    /// ([`Self::note_emitted_need`]): what the runtime prelude carries.
    pub(crate) fn settled_demand(&self) -> RuntimeDemand {
        self.demand.union(self.minted.emitted_needs.get())
    }

    /// Whether the crate carries a JavaScript `bigint`, and therefore the
    /// `SmeltUnknown::BigInt` tag.
    pub(crate) const fn needs_bigint(&self) -> bool {
        self.needs_bigint
    }

    /// Return whether property writes through an erased view reach the
    /// reference-class instance it stands for (see [`view_write_through`]).
    pub(crate) fn erased_view_write_through(&self) -> bool {
        self.erased_view_write_through && !self.reference_classes.is_empty()
    }

    /// Return whether any body reads the dynamic `this` receiver channel, so a
    /// receiver installed by a call is observable (see [`receiver_bound_slot`]).
    pub(crate) fn program_reads_this(&self) -> bool {
        self.program_reads_this
    }

    /// What reading a value back from its untyped form has to know of the program.
    pub(crate) const fn untyped_reads(&self) -> untyped_reads::UntypedReads {
        self.untyped_reads
    }

    /// Return whether any record type is emitted as a reference class.
    ///
    /// Gates the erased-view origin slot (see [`crate::reference_origin`]):
    /// only an erasure of a reference record ever stamps one.
    pub(crate) fn has_reference_classes(&self) -> bool {
        !self.reference_classes.is_empty()
    }

    /// Whether `symbol` is a live record (see [`live_view`]).
    pub(crate) fn is_live_record(&self, symbol: Symbol) -> bool {
        self.live_records.contains(&symbol)
    }

    /// Whether `symbol` is a class read as a typed dictionary (see
    /// [`live_view::map_viewed_classes`]).
    pub(crate) fn is_map_viewed_class(&self, symbol: Symbol) -> bool {
        self.map_viewed_classes.contains(&symbol)
    }

    /// Whether an erased instance of the class `symbol` is a live view of it
    /// (see [`live_view::live_classes`]).
    pub(crate) fn is_live_class(&self, symbol: Symbol) -> bool {
        self.live_classes.contains(&symbol)
    }

    /// Whether an erased object that contains itself may be converted to the
    /// record `symbol` ([`crate::self_holding`]).
    pub(crate) fn is_self_holding_record(&self, symbol: Symbol) -> bool {
        self.self_holding_records.contains(&symbol)
    }

    /// Whether the crate converts to any such record, which is what the
    /// runtime's `SmeltOpenRecord` is emitted for.
    pub(crate) fn has_self_holding_records(&self) -> bool {
        !self.self_holding_records.is_empty()
    }

    /// The records the program's deep comparisons compare field with field
    /// (see [`crate::deep_equality`]).
    pub(crate) fn deep_equality(&self) -> &crate::deep_equality::DeepEquality {
        &self.deep_equality
    }

    /// Whether the crate emits any live record, which is what the live-view
    /// runtime (`smelt-runtime/src/runtime/live_view.rs`) is emitted for.
    pub(crate) fn has_live_records(&self) -> bool {
        !(self.live_records.is_empty()
            && self.map_viewed_classes.is_empty()
            && self.live_classes.is_empty())
    }

    /// Which types sit on a possible reference cycle and are traced by the
    /// cycle collector (see [`crate::cycle_collection`]).
    pub(crate) const fn cycle_plan(&self) -> &crate::cycle_collection::CyclePlan {
        &self.cycle_plan
    }

    /// Closures stored on the instance they capture (see [`weak_receiver`]).
    pub(crate) fn weak_receivers(&self) -> &weak_receiver::WeakReceiverPlan {
        &self.weak_receivers
    }

    /// Return whether the class named `symbol` is emitted as a reference class.
    ///
    /// Reference classes use the handle-newtype representation with interior
    /// mutability; value classes keep the current by-value struct emission.
    pub(crate) fn is_reference_class(&self, symbol: Symbol) -> bool {
        self.reference_classes.contains(&symbol)
    }

    /// Whether instances of the class named `symbol` are written with
    /// `object`'s text (`crate::object_text`).
    pub(crate) fn has_object_text(&self, symbol: Symbol) -> bool {
        self.object_text_classes.contains(&symbol)
    }

    /// The `Class::method` key of an own-property method of a reference class,
    /// whose identity is per instance (`smelt_own_method_identity`), or `None`
    /// for any other method (whose identity is the prototype's,
    /// [`crate::class_proto::method_identity_expr`]).
    ///
    /// A value class has no shared cell to key an instance by; its own methods
    /// keep the per-class identity (a documented divergence of decision F).
    pub(crate) fn own_method_identity_key(
        &self,
        mir: &Mir,
        function: &MirFunction,
    ) -> Result<Option<String>, EmitError> {
        let HirOrigin::ClassMethod { class, method, .. } = function.origin else {
            return Ok(None);
        };
        let own = crate::classes::find_class(mir, class)
            .is_some_and(|item| item.own_methods.iter().any(|own| own.name == method));
        if !own || !self.is_reference_class(class) {
            return Ok(None);
        }
        let class_name = mir
            .symbols
            .get(class)
            .ok_or_else(|| EmitError::new("class method references an unknown class symbol"))?;
        let method_name = mir
            .symbols
            .get(method)
            .ok_or_else(|| EmitError::new("class method references an unknown symbol"))?;
        Ok(Some(format!("{class_name}::{method_name}")))
    }

    /// Return whether the class named `symbol` is a polymorphic handle over
    /// shared storage ([`crate::class_polymorphism`]).
    pub(crate) fn is_polymorphic_class(&self, symbol: Symbol) -> bool {
        self.polymorphic_classes.contains(&symbol)
    }

    /// The structural views of the program ([`crate::structural_views`]).
    pub(crate) fn structural_views(&self) -> &crate::structural_views::StructuralViews {
        &self.structural_views
    }

    /// The stray-capable properties ([`crate::stray_storage`]).
    pub(crate) const fn strays(&self) -> &crate::stray_storage::StrayPlan {
        &self.strays
    }

    /// The static methods taking a receiver class ([`crate::static_receiver`]).
    pub(crate) fn static_receivers(&self) -> &crate::static_receiver::StaticReceiverPlan {
        &self.static_receivers
    }

    /// The polymorphic classes ([`crate::class_polymorphism`]).
    pub(crate) fn polymorphic_classes(&self) -> &HashSet<Symbol> {
        &self.polymorphic_classes
    }

    /// Whether instances of the Python class `class` are the keys of a dict, the
    /// members of a set, or in one.
    pub(crate) fn is_keyed_class(&self, class: Symbol) -> bool {
        self.keyed_classes.contains(&class)
    }

    /// The widened generic classes ([`crate::class_widening`]).
    pub(crate) fn widened_classes(&self) -> &HashSet<Symbol> {
        &self.widened_classes
    }

    /// The widened class types at known arguments whose handles may be views
    /// ([`crate::viewed_handles`]).
    pub(crate) const fn viewed_handles(&self) -> &HashSet<TypeId> {
        &self.viewed_handles
    }

    /// The function types a generic class stores or answers
    /// ([`crate::stored_callables`]).
    pub(crate) const fn stored_callables(&self) -> &crate::stored_callables::StoredCallables {
        &self.stored_callables
    }

    /// The containers of functions that convert generically
    /// ([`crate::stored_shapes`]).
    pub(crate) fn stored_shapes(&self) -> &crate::stored_shapes::StoredShapes {
        &self.stored_shapes
    }

    /// Whether `local` of `function` only ever holds an object the function built
    /// ([`crate::viewed_handles::built_handles`]).
    pub(crate) fn is_built_handle(&self, function: FuncId, local: LocalId) -> bool {
        self.built_handles.contains(&(function, local))
    }

    /// Whether the class named `symbol` is widened ([`crate::class_widening`]).
    pub(crate) fn is_widened_class(&self, symbol: Symbol) -> bool {
        self.widened_classes.contains(&symbol)
    }

    /// Return whether instances of the class named `symbol` carry the hidden
    /// runtime class tag ([`crate::class_identity`]).
    pub(crate) fn carries_class_identity(&self, symbol: Symbol) -> bool {
        self.identity_classes.contains(&symbol)
    }

    /// Return whether values of the record named `symbol` carry the identity
    /// token of the function they were built from ([`crate::function_identity`]).
    ///
    /// A structural view target (`crate::structural_views`) holds whichever
    /// record an object was built as and keeps its own identity.
    pub(crate) fn carries_function_identity(&self, symbol: Symbol) -> bool {
        self.function_token_records.contains(&symbol) && !self.structural_views().is_target(symbol)
    }

    /// Whether some record carries a function-identity token, so the program
    /// needs the `SmeltFunctionToken` runtime type.
    pub(crate) fn has_function_tokens(&self) -> bool {
        self.function_token_records
            .iter()
            .any(|symbol| self.carries_function_identity(*symbol))
    }

    /// Return which type-parameter positions the emitted Rust declares.
    pub(crate) fn type_param_elision(&self) -> &crate::generic_elision::TypeParamElision {
        &self.type_param_elision
    }

    /// Compute, once, which free functions emit real Rust generics.
    ///
    /// Must be called after [`EmitContext::new`] and before any function is
    /// emitted. For each free function whose signature is generic-safe, this
    /// trial-renders the body with the type parameters in scope; the function
    /// keeps real generics only when the rendered body does not need the erased
    /// carrier (see `FunctionEmitter::renders_real_generics`). The result is
    /// shared by the definition and all call sites through
    /// [`EmitContext::is_generic_function`].
    ///
    /// The decision is a **fixed point**, not a single pass, because a trial
    /// body is not independent of the answer: a call site renders its arguments
    /// differently depending on whether the callee emits generics
    /// (`call::callee_free_function_type_params`), and a lifted caller statically
    /// calling a demoted callee renders a demotion signal that dirties the
    /// caller's own trial body. A single pass answers that question with "no
    /// callee is generic yet", which makes every such caller demote for a reason
    /// the final emission does not reproduce.
    ///
    /// The iteration starts from the empty set and recomputes the whole set
    /// each round until it stops changing. Recomputing rather than only removing
    /// is load-bearing: a caller demoted in one round because its callee looked
    /// generic must be reconsidered once that callee demotes, and vice versa.
    /// The result is self-consistent: every trial that produced it saw the same
    /// answer the emission will use.
    ///
    /// Convergence is not guaranteed in theory (the trial is not a monotone
    /// predicate: a callee's answer changes how its callers render), so the loop
    /// is capped and falls back to the first round's answer if it oscillates. In
    /// practice both compat corpora settle in two rounds.
    ///
    /// Private to the emitter: [`plan`] holds the answer, once per program.
    fn populate_generic_functions(&self, mir: &Mir) -> Result<(), EmitError> {
        /// Bound on the demotion rounds; each round holds out at least one more
        /// function, so the bound is never reached by a finite crate in
        /// practice and only caps a pathological one.
        const MAX_DEMOTION_ROUNDS: usize = 16;

        let signature_safe: Vec<&MirFunction> = mir
            .functions
            .iter()
            .filter(|function| crate::generic_lifting::may_declare_own_generics(mir, function))
            .filter(|function| self.function_emits_rust_generics(mir, function))
            .collect();

        // Functions demoted because a caller forwarding them its own bounded
        // type parameter did not lift it. Empty for every program without a
        // class- or interface-bounded generic, so the loop below then runs the
        // trial fixed point exactly once, as it always did.
        let mut forced_out: HashSet<FuncId> = HashSet::new();
        for _ in 0..MAX_DEMOTION_ROUNDS {
            let mut settled = self.trial_fixed_point(mir, &signature_safe, &forced_out)?;
            let before = settled.len();
            self.demote_unforwardable_bounded_callees(mir, &mut settled);
            if settled.len() == before {
                *self.generic_functions.borrow_mut() = settled;
                return Ok(());
            }
            // A demoted callee changes how its lifted callers render their
            // calls, so the trials are rerun with it held out.
            forced_out.extend(
                self.generic_functions
                    .borrow()
                    .iter()
                    .copied()
                    .filter(|id| !settled.contains(id)),
            );
            *self.generic_functions.borrow_mut() = settled;
        }
        Ok(())
    }

    /// The body-cleanliness trial iterated to a fixed point (see
    /// [`Self::populate_generic_functions`]), never admitting a function in
    /// `forced_out`. Leaves the answer in `generic_functions` and returns it.
    fn trial_fixed_point(
        &self,
        mir: &Mir,
        signature_safe: &[&MirFunction],
        forced_out: &HashSet<FuncId>,
    ) -> Result<HashSet<FuncId>, EmitError> {
        /// Rounds attempted before declaring the iteration non-convergent.
        const MAX_ROUNDS: usize = 16;

        self.generic_functions.borrow_mut().clear();
        let mut first_round: Option<HashSet<FuncId>> = None;
        // A trial's answer depends on the crate only through the callees whose
        // status it read, so a round re-runs just the trials that read a status
        // the previous round changed.
        let mut trials: HashMap<FuncId, TrialOutcome> = HashMap::new();
        let mut changed: HashSet<FuncId> = HashSet::new();
        for _ in 0..MAX_ROUNDS {
            let mut next = HashSet::new();
            for function in signature_safe {
                if forced_out.contains(&function.id) {
                    continue;
                }
                let outcome = match trials.get(&function.id) {
                    Some(outcome) if outcome.reads.is_disjoint(&changed) => outcome,
                    _ => {
                        self.generic_reads.borrow_mut().clear();
                        let emitter = FunctionEmitter::for_generic_trial(mir, self, function)?;
                        // The trial records only THAT the render touched the
                        // erased carrier, not whether a type parameter was
                        // involved: a local typed `any`, or the erased result
                        // of an erased callee, trips it as surely as an
                        // inspected `T`. MIR attributes every use to the local
                        // it reads, so a body whose type parameters are only
                        // ever moved, copied or handed on (into an erased
                        // callee, through the `IntoSmeltUnknown` bound every
                        // lifted parameter carries) keeps them generic
                        // (`generic_lifting::type_params_stay_opaque`).
                        self.take_demotion_requested();
                        let render = emitter.renders_real_generics()?;
                        let demotion_requested = self.take_demotion_requested();
                        // The first fallback condition that fails, in the
                        // order the rescue asks them; `None` when the
                        // function keeps its generics.
                        let fallback = if demotion_requested {
                            Some("demotion requested by the render")
                        } else if render.clean && !render.bound_conversions {
                            None
                        } else if render.clean {
                            // Clean only through whole-`T` bound conversions:
                            // those may inspect a `T` (`===`, a key), but no
                            // container of `T` may be rebuilt at an erased seam.
                            (!emitter.erased_seams_keep_identity()?)
                                .then_some("an element of a container of `T` is erased (a rebuild)")
                        } else if !crate::generic_lifting::type_params_stay_opaque(
                            mir,
                            function,
                            &self.liftable_type_params(mir, function),
                            &self.lifting_facts,
                        ) {
                            Some("a type parameter is inspected or constrained (MIR)")
                        } else if !emitter.signature_spells_own_type_params()? {
                            Some("the signature does not spell every type parameter")
                        } else if !emitter.erased_seams_keep_identity()? {
                            Some("an erased seam would copy a container")
                        } else {
                            None
                        };
                        let generic = fallback.is_none();
                        let demotion = fallback.map(|reason| generic_trial::GenericDemotion {
                            first_touch: render.first_touch,
                            fallback: reason,
                        });
                        let reads = self.generic_reads.take();
                        trials.insert(
                            function.id,
                            TrialOutcome {
                                generic,
                                reads,
                                demotion,
                            },
                        );
                        trials
                            .get(&function.id)
                            .ok_or_else(|| EmitError::new("trial outcome was not recorded"))?
                    }
                };
                if outcome.generic {
                    next.insert(function.id);
                }
            }
            if first_round.is_none() {
                first_round = Some(next.clone());
            }
            changed = self
                .generic_functions
                .borrow()
                .symmetric_difference(&next)
                .copied()
                .collect();
            if changed.is_empty() {
                for function in signature_safe {
                    if let Some(demotion) = trials
                        .get(&function.id)
                        .and_then(|outcome| outcome.demotion.as_ref())
                    {
                        FunctionEmitter::trace_generic_trial_demotion(mir, function, demotion);
                    }
                }
                self.record_trial_demotions(true, &trials);
                return Ok(next);
            }
            *self.generic_functions.borrow_mut() = next;
        }
        // Non-convergent: keep the first round's answer rather than an arbitrary
        // round of an oscillation.
        self.record_trial_demotions(false, &trials);
        let historical = first_round.unwrap_or_default();
        self.generic_functions.borrow_mut().clone_from(&historical);
        Ok(historical)
    }

    /// Remove from `generic` every function that receives a caller's own
    /// bounded type parameter (see `classes::bound_forwarding_callers`) from a
    /// caller that does not lift that parameter, to a fixed point.
    ///
    /// `liftable_type_params` accepts `loud(a)` inside
    /// `twice<A extends Animal>(a: A)` because the caller's `A` will carry
    /// `AnimalLike` too — but only if `twice` itself ends up generic. When it
    /// does not, `a` is a `SmeltUnknown` there, which implements no bound
    /// trait, so the callee must take the erased signature as well. Removing a
    /// callee can in turn strand its own forwarding callees, hence the loop.
    fn demote_unforwardable_bounded_callees(&self, mir: &Mir, generic: &mut HashSet<FuncId>) {
        loop {
            let stranded: Vec<FuncId> = generic
                .iter()
                .copied()
                .filter(|id| {
                    let Some(function) = usize::try_from(id.0)
                        .ok()
                        .and_then(|index| mir.functions.get(index))
                    else {
                        return false;
                    };
                    crate::generic_lifting::bound_forwarding_callers(mir, function)
                        .into_iter()
                        .any(|(caller_id, caller_param)| {
                            !generic.contains(&caller_id)
                                || usize::try_from(caller_id.0)
                                    .ok()
                                    .and_then(|index| mir.functions.get(index))
                                    .is_none_or(|caller| {
                                        !self
                                            .liftable_type_params(mir, caller)
                                            .contains(&caller_param)
                                    })
                        })
                })
                .collect();
            if stranded.is_empty() {
                return;
            }
            for id in stranded {
                generic.remove(&id);
            }
        }
    }

    /// Which call arguments each callee only reads (see
    /// [`smelt_mir::ReadOnlyArguments`]), summarized once per crate.
    pub(crate) fn read_only_arguments(&self, mir: &Mir) -> &smelt_mir::ReadOnlyArguments {
        self.body_analyses.read_only_arguments(mir)
    }

    /// The list locals of function `id` that its own frame owns: classified
    /// `LocalImmutable`, `LocalMutated` or `HandedOff` by
    /// [`smelt_mir::analyze_list_escapes`], which runs once per crate.
    pub(crate) fn frame_owned_lists(&self, mir: &Mir, id: FuncId) -> Option<&HashSet<LocalId>> {
        self.body_analyses.frame_owned_lists(mir, id)
    }

    /// Which list element reads may hold their list's borrow across their
    /// statement (see [`smelt_mir::list_borrow`]), analysed once per crate.
    pub(crate) fn list_borrow_facts(&self, mir: &Mir) -> &smelt_mir::list_borrow::ListBorrowFacts {
        self.body_analyses.list_borrow_facts(mir)
    }

    /// Whether some read of the optional `local` of `owner` at its payload type
    /// is one no presence test proves (`v!`, `v as T`), so an absent value can
    /// reach it. See [`smelt_mir::narrowing`].
    pub(crate) fn asserts_optional(&self, mir: &Mir, owner: BodyOwner, local: LocalId) -> bool {
        self.body_analyses
            .asserted_optionals(mir)
            .contains(owner, local)
    }

    /// The type parameters that stand only for record keys.
    pub(crate) const fn record_keys(&self) -> &crate::record_keys::RecordKeys {
        self.lifting_facts.record_keys()
    }

    /// Return whether the free function with `id` emits real Rust generics.
    pub(crate) fn is_generic_function(&self, id: FuncId) -> bool {
        self.generic_reads.borrow_mut().insert(id);
        self.generic_functions.borrow().contains(&id)
    }
}

/// Return precedence for cross-module emitted ABI signatures.
///
/// Manifest builds can contain imported or test-local function entries that
/// resolve to the same Rust symbol as the real source function. Calls must be
/// adapted to the concrete Rust function definition, so body-backed non-test
/// functions win over test/import-like entries when the registry sees the same
/// emitted name more than once.
fn emitted_signature_priority(function: &MirFunction) -> u8 {
    match (function.is_test, function.origin) {
        (false, HirOrigin::Body(_)) => 2,
        (false, _) => 1,
        (true, _) => 0,
    }
}

/// Computes which callback parameters need owned reentrant `Rc<dyn Fn...>` handles.
///
/// A callback parameter needs ownership if it escapes its defining function, or
/// if it is forwarded to another function parameter that itself needs
/// ownership. The latter is a fixpoint because helper functions often pass
/// callbacks through multiple layers before one layer returns or stores them.
fn compute_owned_callback_params(
    mir: &Mir,
    demand: &RuntimeDemand,
    widened: &HashSet<Symbol>,
) -> Result<HashSet<(FuncId, LocalId)>, EmitError> {
    let mut owned = HashSet::new();
    let bound_targets_are_read =
        demand.has(Need::FunctionLengths) || demand.has(Need::FunctionNames);
    for function in &mir.functions {
        // A bound function reads its length and name off its target, which only
        // an owned handle carries.
        let bound_targets = if bound_targets_are_read {
            bound_functions::bound_target_locals(mir, function)
        } else {
            HashSet::new()
        };
        let identified = if demand.has(Need::FunctionIdentity) {
            captures_of_identified_closures(mir, function)
        } else {
            HashSet::new()
        };
        // Called on a view, the method hands its callback to the object's own
        // method through the erased adapter, which holds it.
        let forwards = demand.has(Need::Unknown)
            && crate::class_proto::method_may_run_on_a_view(mir, widened, function);
        for param in &function.params {
            let local = function
                .locals
                .get(id_index(param.0, "local index does not fit usize")?)
                .ok_or_else(|| EmitError::new("function parameter references unknown local"))?;
            if !matches!(mir.types.get(local.ty), Some(Type::Function(_))) {
                continue;
            }
            // A generator's parameters move into its producer, which outlives
            // the call: a callback (an `Iterable<T>`'s thunk among them) is
            // held, not borrowed.
            if function.is_generator
                || forwards
                || callback_param_escapes_locally(mir, function, *param)?
                || callback_param_compared_by_identity(function, *param)
                || callback_param_reads_own_property(function, *param)
                || bound_targets.contains(param)
                || identified.contains(param)
            {
                owned.insert((function.id, *param));
            }
        }
    }

    let closures_by_function: Vec<_> = mir.functions.iter().map(closure_definitions).collect();
    let mut changed = true;
    while changed {
        changed = false;
        for (function, closure_defs) in mir.functions.iter().zip(&closures_by_function) {
            for block in &function.blocks {
                let Some(Terminator::Call {
                    callee: Callee::Static(callee_id, _),
                    args,
                    ..
                }) = &block.terminator
                else {
                    continue;
                };
                let Some(callee) = mir
                    .functions
                    .get(id_index(callee_id.0, "function index does not fit usize")?)
                else {
                    continue;
                };
                for (arg, callee_param) in args.iter().zip(callee.params.iter()) {
                    if !owned.contains(&(callee.id, *callee_param))
                        && !callee_param_is_owned_callback_sink(mir, callee, *callee_param)
                    {
                        continue;
                    }
                    let Some(arg_local) = arg.local() else {
                        continue;
                    };
                    if function.params.contains(&arg_local)
                        && owned.insert((function.id, arg_local))
                    {
                        changed = true;
                    }
                    if let Some(closure_id) = closure_defs.get(&arg_local)
                        && let Some(closure) = mir
                            .closures
                            .get(id_index(closure_id.0, "closure index does not fit usize")?)
                    {
                        for capture in &closure.captures {
                            if function.params.contains(&capture.source_local)
                                && owned.insert((function.id, capture.source_local))
                            {
                                changed = true;
                            }
                        }
                    }
                }
            }
        }
    }

    Ok(owned)
}

/// Return whether a callee parameter is a position that always stores an owned
/// callback handle, so any callback argument passed into it must itself be owned.
///
/// An `Optional<fn(..)>` (and any container-wrapped function) parameter cannot be
/// emitted as a borrowed `&dyn Fn`: it lowers to `Option<Rc<dyn Fn>>` (an owned,
/// `'static` handle). Passing a borrowed callback parameter straight into such a
/// sink forces codegen to wrap it in an escaping `Rc::new(move || borrowed(..))`
/// adapter, and a non-`'static` borrow cannot satisfy the `Rc`'s `'static` bound
/// (borrowck "lifetime may not live long enough"). Treating these sinks as
/// ownership requirements propagates ownership back to the caller's parameter so
/// it is emitted as an owned `Rc<dyn Fn>` in the first place. A bare `Type::Function`
/// sink is handled separately through the `owned` set (it may still be borrowed).
fn callee_param_is_owned_callback_sink(mir: &Mir, callee: &MirFunction, param: LocalId) -> bool {
    let Ok(index) = id_index(param.0, "local index does not fit usize") else {
        return false;
    };
    let Some(local) = callee.locals.get(index) else {
        return false;
    };
    match mir.types.get(local.ty) {
        Some(Type::Optional(inner, _)) => {
            matches!(mir.types.get(*inner), Some(Type::Function(_)))
        }
        _ => false,
    }
}

/// Whether the callback parameter `local` is an operand of an equality or of
/// a search by identity (`fs.includes(f)`, Python's `f in fs`, `names[f]`).
///
/// `a === b` asks for the callers' function identities, which only an owned
/// handle carries: a borrowed parameter is whatever adapter the call site
/// built for it, so `same(f, f)` compared two fresh adapters and answered
/// `false`. Owning the parameter makes each caller pass its shared `Rc`.
fn callback_param_compared_by_identity(function: &MirFunction, local: LocalId) -> bool {
    function
        .blocks
        .iter()
        .flat_map(crate::function_identity::block_operations)
        .flat_map(|value| {
            crate::function_identity::identity_operands(value)
                .into_iter()
                .flatten()
                .chain(crate::function_identity::looked_up_key(value))
        })
        .any(|operand| operand.reads_local(local))
}

/// Whether the callback parameter `local` has its `length` or `name` read.
///
/// Rule (ECMA-262 `FunctionLength`, set by `SetFunctionLength` when the
/// function object is created): `f.length` is a property of the function
/// VALUE, the number of parameters before the first default or rest one;
/// passing the value through a parameter of any static type never changes it.
/// A borrowed `&dyn Fn` parameter is whatever adapter the call site built for
/// the callee's signature, a stack closure with no allocation that could carry
/// the recorded arity, so a read through it could only answer the static
/// signature's count (`(...args: never) => unknown` answered `0` for every
/// function, and a remeda-style `args.length === fn.length` dispatcher threw).
/// Owning the parameter makes every caller pass an owned handle built from its
/// own value: an `SmeltErasedFunction` whose `length` field, or an `Rc` whose
/// linked identity, carries the source function's arity.
///
/// Type preservation: the parameter keeps its signature; only the borrowed
/// handle becomes the owned one of the same callable type.
fn callback_param_reads_own_property(function: &MirFunction, local: LocalId) -> bool {
    function
        .blocks
        .iter()
        .flat_map(|block| &block.statements)
        .any(|statement| {
            matches!(
                statement,
                Statement::Assign {
                    value: Rvalue::Len { operand }
                        | Rvalue::FunctionName { operand }
                        | Rvalue::FunctionNamedAs { source: operand, .. },
                    ..
                } if operand.reads_local(local)
            )
        })
}

/// The locals captured by the closures of a `function` that needs its closures'
/// identity: it reads the length or name of a function value it holds
/// (`f = wide ? broad : narrow; f.name`), or stores one under another signature,
/// whose adapter links the two.
///
/// An identity is kept for a `'static` allocation only, so such a closure owns
/// the callbacks it captures.
fn captures_of_identified_closures(mir: &Mir, function: &MirFunction) -> HashSet<LocalId> {
    let function_type = |operand: &Operand| {
        crate::place_types::operand_ty(mir, &function.locals, operand)
            .filter(|ty| matches!(mir.types.get(*ty), Some(Type::Function(_))))
    };
    let needs_identity = function
        .blocks
        .iter()
        .flat_map(|block| &block.statements)
        .any(|statement| {
            let Statement::Assign { dest, value } = statement else {
                return false;
            };
            if let Rvalue::Len { operand }
            | Rvalue::FunctionName { operand }
            | Rvalue::FunctionNamedAs {
                source: operand, ..
            } = value
            {
                function_type(operand).is_some()
            } else if let Rvalue::Use(operand) = value {
                function_type(operand).is_some_and(|held| {
                    crate::place_types::operand_ty(
                        mir,
                        &function.locals,
                        &Operand::Copy(Place::Local(*dest)),
                    )
                    .is_some_and(|stored| {
                        stored != held && matches!(mir.types.get(stored), Some(Type::Function(_)))
                    })
                })
            } else {
                false
            }
        });
    if !needs_identity {
        return HashSet::new();
    }
    closure_definitions(function)
        .values()
        .filter_map(|id| mir.closures.get(usize::try_from(id.0).ok()?))
        .flat_map(|closure| &closure.captures)
        .map(|capture| capture.source_local)
        .collect()
}

/// Returns whether a callback parameter escapes inside its own function body.
fn callback_param_escapes_locally(
    mir: &Mir,
    function: &MirFunction,
    local: LocalId,
) -> Result<bool, EmitError> {
    let directly_returned = function.blocks.iter().any(|block| {
        matches!(
            &block.terminator,
            Some(Terminator::Return(Operand::Copy(place) | Operand::Move(place)))
                if *place == Place::Local(local)
        )
    });
    let closure_ids = function
        .blocks
        .iter()
        .flat_map(|block| &block.statements)
        .filter_map(|statement| {
            if let Some(Rvalue::Closure { id, .. }) = statement.value() {
                Some(*id)
            } else {
                None
            }
        })
        .collect::<HashSet<_>>();
    let captured_by_any_closure = mir
        .closures
        .iter()
        .filter(|closure| closure_ids.contains(&closure.id))
        .any(|closure| {
            closure
                .captures
                .iter()
                .any(|capture| capture.source_local == local)
        });
    let closure_defs = closure_definitions(function);
    let captured_by_erased_closure_value = function.blocks.iter().any(|block| {
        block.statements.iter().any(|statement| {
            let Statement::Assign { dest, value } = statement else {
                return false;
            };
            let Some(dest_ty) = id_index(dest.0, "local index does not fit usize")
                .ok()
                .and_then(|index| function.locals.get(index))
                .map(|decl| decl.ty)
            else {
                return false;
            };
            if !type_erases_values(mir, dest_ty) {
                return false;
            }
            let Rvalue::Use(
                Operand::Copy(
                    Place::Local(source_local)
                    | Place::Field {
                        base: source_local, ..
                    },
                )
                | Operand::Move(
                    Place::Local(source_local)
                    | Place::Field {
                        base: source_local, ..
                    },
                ),
            ) = value
            else {
                return false;
            };
            let Some(closure_id) = closure_defs.get(source_local) else {
                return false;
            };
            mir.closures
                .get(
                    id_index(closure_id.0, "closure index does not fit usize")
                        .unwrap_or(usize::MAX),
                )
                .is_some_and(|closure| {
                    closure
                        .captures
                        .iter()
                        .any(|capture| capture.source_local == local)
                })
        })
    });
    let captured_by_erased_return = type_erases_values(mir, function.return_ty)
        && function.blocks.iter().any(|block| {
            let Some(Terminator::Return(
                Operand::Copy(Place::Local(returned)) | Operand::Move(Place::Local(returned)),
            )) = &block.terminator
            else {
                return false;
            };
            closure_source_for_local(function, *returned, Some(&closure_defs))
                .and_then(|closure_id| {
                    mir.closures.get(
                        id_index(closure_id.0, "closure index does not fit usize")
                            .unwrap_or(usize::MAX),
                    )
                })
                .is_some_and(|closure| {
                    closure
                        .captures
                        .iter()
                        .any(|capture| capture.source_local == local)
                })
        });
    let erased_or_dynamic_escape = function.blocks.iter().any(|block| {
        block.statements.iter().any(|statement| {
            statement_erases_callback_param(mir, function, &closure_defs, statement, local)
        })
    });
    // A callback parameter PACKED INTO A CONTAINER (a list/set/tuple/dict
    // literal, including the one a call site builds for a container-shaped or
    // rest callback parameter) escapes. Every emitted container stores a
    // function-typed element as an owned `::std::rc::Rc<dyn Fn(..)>` handle —
    // `SmeltList<Rc<dyn Fn(..)>>` — and no container type carries a lifetime
    // parameter, so a borrowed `&dyn Fn` element has to be wrapped in an
    // `Rc::new(move |..| (&*borrowed)(..))` adapter whose `'static` bound the
    // borrow cannot meet (E0521 "borrowed data escapes outside of function").
    // The rule is about the DESTINATION's representation, not about who is
    // called with it, so it holds for a local container as much as for the
    // temporary a call site builds for `cbs: ((v: T) => T)[]` / `...cbs`.
    let packed_into_container = function.blocks.iter().any(|block| {
        block.statements.iter().any(|statement| {
            statement_packs_callback_param_into_container(
                mir,
                function,
                &closure_defs,
                statement,
                local,
            )
        })
    });
    // A callback parameter STORED by an operation into a container, field,
    // index or global it does not itself build (`seen.push(make)`,
    // `map.set(k, cb)`, `globalCb = cb`) escapes the same way: the
    // destination owns its elements as `'static` handles (an erased one as
    // `SmeltUnknown::Function`), which a borrowed `&dyn Fn` cannot become
    // (E0521). Which operands an operation stores is the MIR role table's
    // answer (`smelt_mir::rvalue_stored_operands`), not a list kept here.
    let stored_by_operation = function_rvalues(function).any(|value| {
        smelt_mir::rvalue_stored_operands(value)
            .into_iter()
            .any(|operand| {
                operand_refs_callback_param_or_capturing_closure(
                    mir,
                    function,
                    operand,
                    local,
                    Some(&closure_defs),
                )
            })
    });
    // A callback parameter that is rebound in the body (`callback = …`, e.g. the
    // `mapAsync`/`filterAsync` concurrency wrappers reassign their callback to a
    // `limitAsync`-wrapped handle) receives an owned `Rc<dyn Fn…>` on the right.
    // A borrowed `&dyn Fn` binding cannot hold that owned value, so the parameter
    // must enter the function as an owned handle.
    let rebound_locally = function.blocks.iter().any(|block| {
        block.statements.iter().any(|statement| match statement {
            Statement::Assign { dest, .. } => *dest == local,
            Statement::AssignPlace {
                place: Place::Local(candidate),
                ..
            } => *candidate == local,
            // A projected write leaves the binding itself in place, and a
            // fused entry update binds only its scalar `current` temporary;
            // a fresh binding cell is a loop declaration's, never a parameter.
            Statement::AssignPlace { .. }
            | Statement::DictEntryUpdate { .. }
            | Statement::StorageLive(_) => false,
        })
    });
    // A callback passed as the function argument of a timer async op
    // (`setTimeout`/`setInterval`) is wrapped by the backend into a `'static`
    // timer closure (see the emitter's timer callback lowering). A borrowed
    // `&dyn Fn` cannot escape into that `'static` closure, so the parameter must
    // enter the function as an owned handle. Mirrors es-toolkit `delay`.
    let escapes_into_timer = function_rvalues(function).any(|value| {
        matches!(
            value,
                Rvalue::AsyncOp {
                    op: smelt_hir::AsyncOp::SetTimeout | smelt_hir::AsyncOp::SetInterval,
                    args,
                } if matches!(
                    args.first(),
                    Some(Operand::Copy(Place::Local(callback)) | Operand::Move(Place::Local(callback)))
                        if *callback == local
                )
        )
    });
    // A continuation handed to `.then`/`.catch`/`.finally` runs after the settling
    // promise's `'static` future, so it is retained past this call.
    let escapes_into_promise_chain = function_rvalues(function).any(|value| {
        matches!(
            value,
                Rvalue::AsyncOp {
                    op: smelt_hir::AsyncOp::Then | smelt_hir::AsyncOp::Catch | smelt_hir::AsyncOp::Finally,
                    args,
                } if args.iter().any(|arg| matches!(
                    arg,
                    Operand::Copy(Place::Local(callback)) | Operand::Move(Place::Local(callback))
                        if *callback == local
                ))
        )
    });
    // A borrowed callback parameter bound to a LOCAL whose own Rust type is the
    // owned `SmeltErasedFunction` struct (the erased-unknown-rest shape) has to
    // enter the function owned. `SmeltErasedFunction` stores its callback as an
    // `Rc<dyn Fn(Vec<SmeltUnknown>) -> SmeltUnknown>`, i.e. a `'static` trait
    // object: a borrowed `&dyn Fn` cannot be wrapped into one (the borrow would
    // escape). A bare `Rc::new(move |..| borrowed(..))` closure instead would
    // type the local as something that is NOT `SmeltErasedFunction`, so the call
    // site's erased `.call(..)` ABI would disagree with the value. Requiring
    // ownership here keeps the value and its call ABI in agreement with the type
    // the renderer already assigned to that local.
    let bound_to_erased_handle = function.blocks.iter().any(|block| {
        block.statements.iter().any(|statement| {
            let Statement::Assign { dest, value } = statement else {
                return false;
            };
            let reads_param = matches!(
                value,
                Rvalue::Use(
                    Operand::Copy(Place::Local(source)) | Operand::Move(Place::Local(source)),
                ) if *source == local
            );
            if !reads_param {
                return false;
            }
            let Some(dest_ty) = id_index(dest.0, "local index does not fit usize")
                .ok()
                .and_then(|index| function.locals.get(index))
                .map(|decl| decl.ty)
            else {
                return false;
            };
            matches!(
                mir.types.get(dest_ty),
                Some(Type::Function(dest_function))
                    if !dest_function.may_throw
                        && is_erased_unknown_rest_function_in(
                            &mir.types,
                            dest_function,
                        )
            )
        })
    });
    // An async function runs its entire body inside the returned future, so any
    // callback parameter it references is retained past the caller's statement
    // (the future outlives the call expression). A borrowed `&dyn Fn` parameter
    // cannot survive that, and callers passing `&*(temporary)` would drop the
    // temporary at the end of the call statement (E0716/E0515). Async
    // function-typed params must therefore enter as owned `Rc<dyn Fn…>` handles.
    let retained_by_async_body = function.is_async;
    // A closure bound straight to an erased destination is an escape whatever
    // `MirClosure::escapes` says: the erased form is a `'static` handle.
    let captured_by_closure_bound_to_erased = function.blocks.iter().any(|block| {
        block.statements.iter().any(|statement| {
            let Statement::Assign {
                dest,
                value: Rvalue::Closure { id, .. },
            } = statement
            else {
                return false;
            };
            let dest_is_function = id_index(dest.0, "local index does not fit usize")
                .ok()
                .and_then(|index| function.locals.get(index))
                .is_some_and(|decl| matches!(mir.types.get(decl.ty), Some(Type::Function(_))));
            !dest_is_function
                && id_index(id.0, "closure index does not fit usize")
                    .ok()
                    .and_then(|index| mir.closures.get(index))
                    .is_some_and(|closure| {
                        closure
                            .captures
                            .iter()
                            .any(|capture| capture.source_local == local)
                    })
        })
    });
    // Storing into a field, element or entry outlives the frame: containers and
    // objects hold `'static` handles, for the callback and for a closure over it.
    let stored_through_place = function.blocks.iter().any(|block| {
        block.statements.iter().any(|statement| {
            let Statement::AssignPlace {
                place,
                value: Rvalue::Use(stored),
            } = statement
            else {
                return false;
            };
            !matches!(place, Place::Local(_))
                && operand_refs_callback_param_or_capturing_closure(
                    mir,
                    function,
                    stored,
                    local,
                    Some(&closure_defs),
                )
        })
    });
    Ok(directly_returned
        || captured_by_closure_bound_to_erased
        || stored_through_place
        || packed_into_container
        || stored_by_operation
        || bound_to_erased_handle
        || retained_by_async_body
        || rebound_locally
        || escapes_into_timer
        || escapes_into_promise_chain
        || erased_or_dynamic_escape
        || captured_by_erased_closure_value
        || captured_by_erased_return
        || type_holds_function(mir, function.return_ty, NominalStorage::Followed)
        || (matches!(mir.types.get(function.return_ty), Some(Type::Function(_)))
            && captured_by_any_closure)
        || mir.closures.iter().any(|closure| {
            closure_ids.contains(&closure.id)
                && closure.escapes
                && closure
                    .captures
                    .iter()
                    .any(|capture| capture.source_local == local)
        }))
}

/// Every rvalue a function computes: its assignments, and the operation a call
/// terminator carries when the operation runs inside a `try`.
fn function_rvalues(function: &MirFunction) -> impl Iterator<Item = &Rvalue> {
    function.blocks.iter().flat_map(|block| {
        let assigned = block
            .statements
            .iter()
            .filter_map(|statement| match statement {
                Statement::Assign { value, .. } | Statement::AssignPlace { value, .. } => {
                    Some(value)
                }
                Statement::DictEntryUpdate { .. } | Statement::StorageLive(_) => None,
            });
        let carried = match &block.terminator {
            Some(Terminator::Call {
                callee: Callee::Op(value, _),
                ..
            }) => Some(value.as_ref()),
            _ => None,
        };
        assigned.chain(carried)
    })
}

/// Return whether a statement may put a callback parameter behind erased state.
///
/// `SmeltUnknown::Function` is stored as a `'static` callable handle in the
/// generated runtime. If a source callback parameter is wrapped into unknown
/// state, or passed to an erased closure-call result, the parameter cannot stay
/// as `&dyn Fn`; it must enter the function as an owned handle.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "single-shape recogniser: only container literals, callable-object assembly and plain copies wrap an operand into erased state"
)]
fn statement_erases_callback_param(
    mir: &Mir,
    function: &MirFunction,
    closure_defs: &HashMap<LocalId, smelt_mir::ClosureId>,
    statement: &Statement,
    local: LocalId,
) -> bool {
    let Statement::Assign {
        dest,
        value: statement_value,
    } = statement
    else {
        return false;
    };
    let dest_ty = id_index(dest.0, "local index does not fit usize")
        .ok()
        .and_then(|dest_index| function.locals.get(dest_index))
        .map(|decl| decl.ty);
    let function_erases_return = type_erases_values(mir, function.return_ty);
    match statement_value {
        Rvalue::Dict(entries) => {
            (function_erases_return || dest_ty.is_some_and(|ty| type_erases_values(mir, ty)))
                && entries.iter().any(|(_, entry_value)| {
                    operand_refs_callback_param_or_capturing_closure(
                        mir,
                        function,
                        entry_value,
                        local,
                        Some(closure_defs),
                    )
                })
        }
        Rvalue::List(items) | Rvalue::Set(items) | Rvalue::Tuple(items) => {
            (function_erases_return || dest_ty.is_some_and(|ty| type_erases_values(mir, ty)))
                && items.iter().any(|item| {
                    operand_refs_callback_param_or_capturing_closure(
                        mir,
                        function,
                        item,
                        local,
                        Some(closure_defs),
                    )
                })
        }
        // `smelt_construct_like` retains its erased arguments: a Proxy keeps its
        // target and traps, so what they capture must be owned.
        Rvalue::ConstructLike { args, .. } => args.iter().any(|arg| {
            operand_refs_callback_param_or_capturing_closure(
                mir,
                function,
                arg,
                local,
                Some(closure_defs),
            )
        }),
        Rvalue::ClosureCall { args, .. } => {
            dest_ty.is_some_and(|ty| type_erases_values(mir, ty))
                && args.iter().any(|arg| {
                    operand_refs_callback_param_or_capturing_closure(
                        mir,
                        function,
                        arg,
                        local,
                        Some(closure_defs),
                    )
                })
        }
        Rvalue::CallableObjectAssign {
            callable,
            props,
            spreads,
        } => {
            dest_ty.is_some_and(|ty| type_erases_values(mir, ty))
                && (callable.local() == Some(local)
                    || callable
                        .local()
                        .and_then(|callable_local| {
                            closure_source_for_local(function, callable_local, Some(closure_defs))
                        })
                        .and_then(|closure_id| {
                            mir.closures.get(
                                id_index(closure_id.0, "closure index does not fit usize").ok()?,
                            )
                        })
                        .is_some_and(|closure| {
                            closure
                                .captures
                                .iter()
                                .any(|capture| capture.source_local == local)
                        })
                    || props
                        .iter()
                        .any(|(_, prop_value)| prop_value.local() == Some(local))
                    || spreads
                        .iter()
                        .any(|spread_value| spread_value.local() == Some(local)))
        }
        Rvalue::Use(operand) => {
            dest_ty.is_some_and(|ty| type_erases_values(mir, ty)) && operand.local() == Some(local)
        }
        _ => false,
    }
}

/// Return whether a statement packs a callback parameter into a container value.
///
/// A container literal (`Rvalue::List`/`Set`/`Tuple`/`Dict`) whose destination
/// type stores function values renders those elements as owned
/// `::std::rc::Rc<dyn Fn(..)>` handles: `SmeltList<Rc<dyn Fn(..)>>`,
/// `SmeltRecord`, and the tuple/set equivalents all own their elements and none
/// of them carries a lifetime parameter. A borrowed `&dyn Fn` parameter placed
/// into one is therefore wrapped in an `Rc::new(move |..| (&*borrowed)(..))`
/// adapter that outlives the borrow, which borrowck rejects with E0521
/// ("borrowed data escapes outside of function"; `'1` must outlive `'static`).
/// Counting this as an escape makes the parameter enter its function as an owned
/// handle, which the adapter can then move into the container.
///
/// This is deliberately independent of `type_erases_values`: the erasure gate in
/// [`statement_erases_callback_param`] only catches a container that *also*
/// erases (`SmeltList<SmeltUnknown>`), while a concretely typed
/// `SmeltList<Rc<dyn Fn(f64) -> f64>>` owns its elements just as hard. It is
/// also independent of the callee: the container may be a local (`const kept =
/// [cb]`) or the temporary a call site builds for a container-shaped or rest
/// callback parameter (`run(items, [cb])`, `run(items, cb)`).
///
/// A container whose element type is *not* function-shaped cannot be holding the
/// callback at all, so the destination type is checked with
/// [`type_holds_function`] rather than assuming every container is a sink.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "single-shape recogniser: only list, set, tuple and dict literals pack an operand into a container"
)]
fn statement_packs_callback_param_into_container(
    mir: &Mir,
    function: &MirFunction,
    closure_defs: &HashMap<LocalId, smelt_mir::ClosureId>,
    statement: &Statement,
    local: LocalId,
) -> bool {
    let (dest, value) = match statement {
        Statement::Assign { dest, value } => (*dest, value),
        Statement::AssignPlace {
            place:
                Place::Local(dest) | Place::Field { base: dest, .. } | Place::Index { base: dest, .. },
            value,
        } => (*dest, value),
        // A global's cell has no local whose type could say it holds a
        // callback, and a fused entry update stores scalar arithmetic.
        Statement::AssignPlace {
            place: Place::Global { .. },
            ..
        }
        | Statement::DictEntryUpdate { .. }
        | Statement::StorageLive(_) => return false,
    };
    let Some(dest_ty) = id_index(dest.0, "local index does not fit usize")
        .ok()
        .and_then(|index| function.locals.get(index))
        .map(|decl| decl.ty)
    else {
        return false;
    };
    if !type_holds_function(mir, dest_ty, NominalStorage::Followed) {
        return false;
    }
    let mut refs = |operand: &Operand| {
        operand_refs_callback_param_or_capturing_closure(
            mir,
            function,
            operand,
            local,
            Some(closure_defs),
        )
    };
    match value {
        Rvalue::List(items) | Rvalue::Set(items) | Rvalue::Tuple(items) => {
            items.iter().any(&mut refs)
        }
        Rvalue::Dict(entries) => entries.iter().any(|(_, entry_value)| refs(entry_value)),
        _ => false,
    }
}

/// Return whether an erased operand is a callback parameter or a closure capturing it.
fn operand_refs_callback_param_or_capturing_closure(
    mir: &Mir,
    function: &MirFunction,
    operand: &Operand,
    local: LocalId,
    closure_defs: Option<&HashMap<LocalId, smelt_mir::ClosureId>>,
) -> bool {
    if operand.local() == Some(local) {
        return true;
    }
    operand
        .local()
        .and_then(|operand_local| closure_source_for_local(function, operand_local, closure_defs))
        .and_then(|closure_id| {
            mir.closures
                .get(id_index(closure_id.0, "closure index does not fit usize").ok()?)
        })
        .is_some_and(|closure| {
            closure
                .captures
                .iter()
                .any(|capture| capture.source_local == local)
        })
}

/// Resolve a local through simple copy aliases to the closure assigned to it.
fn closure_source_for_local(
    function: &MirFunction,
    local: LocalId,
    closure_defs: Option<&HashMap<LocalId, smelt_mir::ClosureId>>,
) -> Option<smelt_mir::ClosureId> {
    let closure_definitions = closure_defs?;
    if let Some(closure_id) = closure_definitions.get(&local).copied() {
        return Some(closure_id);
    }
    let mut current = local;
    let mut seen = HashSet::new();
    while seen.insert(current) {
        let next = function.blocks.iter().find_map(|block| {
            block.statements.iter().find_map(|statement| {
                let Statement::Assign { dest, value } = statement else {
                    return None;
                };
                if *dest != current {
                    return None;
                }
                let Rvalue::Use(
                    Operand::Copy(Place::Local(source) | Place::Field { base: source, .. })
                    | Operand::Move(Place::Local(source) | Place::Field { base: source, .. }),
                ) = value
                else {
                    return None;
                };
                Some(*source)
            })
        })?;
        if let Some(closure_id) = closure_definitions.get(&next).copied() {
            return Some(closure_id);
        }
        current = next;
    }
    None
}

/// Return whether a Rust value of `ty` erases nested values into unknown state.
fn type_erases_values(mir: &Mir, ty: TypeId) -> bool {
    match mir.types.get(ty) {
        Some(Type::Unknown | Type::TypeParam { .. } | Type::Union(_)) => true,
        Some(Type::List(item) | Type::Set(item) | Type::Optional(item, _) | Type::Future(item)) => {
            type_erases_values(mir, *item)
        }
        Some(Type::Dict(key, value) | Type::JsMap(key, value)) => {
            type_erases_values(mir, *key) || type_erases_values(mir, *value)
        }
        Some(Type::Tuple(items)) => items.iter().any(|item| type_erases_values(mir, *item)),
        _ => false,
    }
}

/// Return closure definitions in a function keyed by destination local.
pub(super) fn closure_definitions(
    function: &MirFunction,
) -> HashMap<LocalId, smelt_mir::ClosureId> {
    let mut definitions = HashMap::new();
    for block in &function.blocks {
        for statement in &block.statements {
            match statement {
                Statement::Assign {
                    dest,
                    value: Rvalue::Closure { id, .. },
                } => {
                    definitions.insert(*dest, *id);
                }
                Statement::Assign {
                    dest,
                    value: Rvalue::Use(Operand::Copy(place) | Operand::Move(place)),
                } => {
                    if let Place::Local(source) = place
                        && let Some(id) = definitions.get(source).copied()
                    {
                        definitions.insert(*dest, id);
                    }
                }
                // Only a closure construction or a copy of a closure local
                // defines one; any other statement defines no closure local.
                Statement::Assign { .. }
                | Statement::AssignPlace { .. }
                | Statement::DictEntryUpdate { .. }
                | Statement::StorageLive(_) => {}
            }
        }
    }
    definitions
}

/// What one body-cleanliness trial answered and what its answer rests on.
struct TrialOutcome {
    /// Whether the function keeps its generics.
    generic: bool,
    /// The functions whose generic status the trial read.
    reads: HashSet<FuncId>,
    /// Why the function was left erased, for the demotion trace.
    demotion: Option<generic_trial::GenericDemotion>,
}

/// An open [`EmitContext::carrier_boundary`].
pub(crate) struct CarrierBoundary<'a> {
    /// The context whose boundary this holds open.
    context: &'a EmitContext,
}

impl Drop for CarrierBoundary<'_> {
    fn drop(&mut self) {
        let open = self.context.carrier_boundaries.get();
        self.context.carrier_boundaries.set(open.saturating_sub(1));
    }
}

/// Emits Rust source for one MIR function.
pub(crate) struct FunctionEmitter<'mir> {
    /// Per-body analyses computed on first ask.
    caches: render_state::AnalysisCaches,
    /// Conversions in progress, the recursion guards of the coercion seam.
    conversions: render_state::ConversionGuards,
    /// Reference to the MIR.
    mir: &'mir Mir,
    /// Shared crate-level emission indexes.
    context: &'mir EmitContext,
    /// The function being emitted.
    function: &'mir MirFunction,
    /// How each local is bound in the generated Rust scope.
    bindings: HashMap<LocalId, local_binding::LocalBinding>,
    /// Binding uses recorded while this body and its nested closures render.
    binding_uses: local_binding::SharedBindingUses,
    /// Set of locals that are mutated.
    mutable_locals: HashSet<LocalId>,
    /// Locals that have already been introduced in the generated Rust scope.
    declared_locals: RefCell<HashSet<LocalId>>,
    /// Locals that must be declared before structured block emission.
    predeclared_locals: HashSet<LocalId>,
    /// Predeclared shared-capture locals whose `Rc<RefCell<T>>` cell is
    /// declared uninitialized and created at the local's single assignment
    /// (see `capture_cell_created_at_assignment`), instead of being seeded
    /// with `T`'s default at function entry.
    deferred_capture_cells: RefCell<HashSet<LocalId>>,
    /// Member-read temporaries whose receiver is snapshotted for a later
    /// erased call (see `FunctionEmitter::receiver_snapshot_slots`); computed
    /// once from the MIR.
    receiver_snapshot_slots: std::cell::OnceCell<HashSet<LocalId>>,
    /// Locals whose emitted Rust type is `&'static str` rather than `String`.
    ///
    /// A `typeof` produces one of seven fixed spellings, so its destination
    /// never needs an owned copy. See [`typeof_str_locals`] for exactly which
    /// locals qualify and why the analysis is a whitelist.
    static_typeof_str_locals: HashSet<LocalId>,
    /// Temporaries emitted as `[u16; N]`, with their N; see [`code_unit_locals`].
    code_unit_locals: HashMap<LocalId, usize>,
    /// List locals emitted as a plain `Vec<T>` rather than a `SmeltList<T>`;
    /// see [`vec_list_locals`].
    vec_list_locals: HashSet<LocalId>,
    /// The MIR body this emitter renders, as [`smelt_mir::list_borrow`] keys
    /// it: the function, or the closure an inline closure emitter renders.
    /// `None` for synthetic emitters, whose element reads keep the copying
    /// form.
    list_body: Option<smelt_mir::BodyKey>,
    /// The statement being rendered; see [`Self::read_is_released`].
    statement: std::cell::Cell<element_ref::RenderedStatement>,
    /// The element locals of this body bound as views of their list's slot
    /// (`let item: SmeltElementRef<'_, T> = xs.element_ref(i, ..)`), each with
    /// its list; computed on first use (see `element_ref`).
    element_views: ::std::cell::OnceCell<HashMap<LocalId, LocalId>>,
    /// The list temporaries of this body that are only compared
    /// ([`smelt_mir::lists_only_compared`]); computed on first use.
    compared_lists: ::std::cell::OnceCell<HashSet<LocalId>>,
    /// Whether the conversion being rendered makes one of them, whose elements
    /// are copied rather than linked; see [`Self::converts_for`].
    copies_elements: std::cell::Cell<bool>,
    /// Single-use primitive fields read from narrowed concrete unions.
    union_projections: ::std::cell::OnceCell<HashMap<LocalId, union_projection::Projection>>,
    /// Counted traversal whose body can borrow the whole list.
    enumeration: ::std::cell::OnceCell<Option<enumeration::Enumeration>>,
    /// Compiler temporaries folded into the `throw` expression that consumes
    /// them, so neither their declaration nor their assignment is emitted.
    folded_throw_payloads: HashSet<LocalId>,
    /// Closure-body locals bound to a captured callback parameter that the
    /// emitted Rust keeps as a borrowed `Fn` value.
    borrowed_callback_locals: HashSet<LocalId>,
    /// The `loop`s the closure-body emitter has open on the current path, by
    /// header block, each with whether a labelled `continue` or `break` named
    /// it, its exit join (`closure_loop_exit_join`), and whether an exit broke
    /// to that join. See [`FunctionEmitter::emit_closure_block_inner`].
    closure_loops: RefCell<Vec<(smelt_mir::BlockId, bool, Option<smelt_mir::BlockId>, bool)>>,
    /// Parameter locals whose emitted Rust binding is already a shared
    /// reference (`name: &T`) rather than an owned `T`.
    ///
    /// A closure assigned to a `dyn Fn(&T, ..)` spells its parameters with the
    /// `&` that ABI owes them (see `callback_param_is_shared_reference`), but
    /// MIR still types the local as the bare `T`. A call site that wants a `&T`
    /// argument would then borrow the place again and hand the callee a `&&T`,
    /// which only compiles because Rust deref-coerces it away. Recording the
    /// borrowed parameters lets such a call pass the binding straight through,
    /// which is what a hand-writing Rust team would spell.
    by_reference_param_locals: HashSet<LocalId>,
    /// Whether returning a promise settles this body's own promise with it
    /// ([`smelt_mir::Terminator::Return`]): an `async` function, or a closure
    /// emitted as an `async` block. A function whose declared result is a
    /// promise inside a promise (Python's coroutines) hands it out instead.
    settles_returns: bool,
    /// The type ID of the None type.
    none_ty: TypeId,
    /// Synthetic unknown local used when malformed MIR references a missing local.
    unknown_local: LocalDecl,
    /// What this emitter renders (own item, inherited copy, base initializer
    /// copy, closure body) and the scope that role carries; see
    /// [`emit_role`]. Fixed by the constructor, except an own item's
    /// [`emit_role::OwnGenerics`] decision.
    role: emit_role::EmitRole,
    /// The name a method is emitted under instead of its own: the copy a
    /// `super` call reaches (`classes::super_copy_name`).
    method_name: Option<String>,
    /// Set while rendering the DECLARED side of a slot a nested base level
    /// stores (`record_slot_abi`): a declaring base's bare type parameter then
    /// keeps the by-reference ABI the nested record declares, instead of the
    /// by-value ABI an inherited copy gives it everywhere else
    /// (`callback_signature::param_type_is_by_shared_reference`).
    declared_slot_abi: std::cell::Cell<bool>,
    /// Whether the text goes into an impl whose type parameters carry
    /// `SmeltFromUnknown` (a record's `SmeltLiveObject`), so a container of
    /// them has a live view as one of any other type does.
    recovers_type_params: std::cell::Cell<bool>,
    /// Set while rendering text that is HOISTED to module level.
    ///
    /// `function_item_erased_accessor` builds the body of a module-level
    /// `fn __smelt_fn_value_<key>() -> SmeltUnknown` accessor, but it builds it
    /// from inside whatever function first referenced the function item. That
    /// accessor declares no type parameters, so any `T` the enclosing function
    /// has in scope must NOT be spelled in it — the hoisted item would reference
    /// an undeclared type (`E0412`). While this is set,
    /// [`FunctionEmitter::current_function_type_params`] answers with the empty
    /// scope, which is the truthful answer for a module-level item: a generic
    /// function's erased *value* is its `T = SmeltUnknown` instantiation.
    hoisted_module_item: std::cell::Cell<bool>,
    /// Set while a bound from the inherited type-argument map is rendered, so
    /// the map does not apply inside it; read as `types::InheritedScope` and
    /// held through the `InheritedBoundSuspension` guard.
    inherited_bound_suspended: std::cell::Cell<bool>,
    /// Structured control-flow emission state (recursion depths, the flow of
    /// the last emitted region tail, pending loop joins); see [`flow_state`].
    flow: flow_state::ControlFlowState,
}

/// Wraps a list-valued expression so it reads as its backing `Vec`.
///
/// `SmeltList<T>` keeps its elements in a shared `Rc<RefCell<Vec<T>>>` (a JS
/// array is a reference value), so there is no `Deref` to a `&Vec<T>`: every
/// read receiver has to take its own short-lived borrow. The returned `Ref`
/// guard lives to the end of the enclosing statement, which is safe because
/// emitted code is three-address — see the invariant on
/// [`FunctionEmitter::local_value`].
///
/// Use this, never [`list_write_expr`], for a *read*: an index expression such
/// as `arr.get({ .. arr.len() .. })` takes two simultaneous borrows of one cell,
/// and two shared borrows are allowed where a second mutable one panics with
/// "already borrowed".
///
/// A frame-owned list held in a plain `Vec<T>` ([`vec_list_locals`]) is
/// already that `Vec`, and is read in place.
pub(super) fn list_read_expr(list_text: &RustExpr) -> RustExpr {
    if list_text.is_plain_vec() {
        return list_text.clone();
    }
    list_text.postfix(".borrow()")
}

/// Wraps a list-valued expression so it reads as its backing `Vec`, mutably.
///
/// The `RefMut` guard reaches `Vec`'s `&mut self` surface — `push`, `resize`,
/// `sort_by`, `IndexMut` — and the write lands in the buffer every other handle
/// on the array shares, which is what makes `b.push(x)` visible through `a`.
/// The receiver itself is only borrowed immutably (`RefCell` is interior
/// mutability), so this composes with a receiver held behind `&`.
///
/// Never combine this with [`list_read_expr`] on the same list inside one
/// expression: the two guards would coexist and panic "already borrowed".
///
/// A frame-owned list held in a plain `Vec<T>` ([`vec_list_locals`]) is
/// written in place; its binding is `mut`.
pub(super) fn list_write_expr(list_text: &RustExpr) -> RustExpr {
    if list_text.is_plain_vec() {
        return list_text.clone();
    }
    list_text.postfix(".borrow_mut()")
}

/// Which ABI the callee behind an erased `smelt_args` adapter was rendered with.
///
/// See [`FunctionEmitter::function_args_from_smelt_args_text`]: the two callers
/// of that ladder disagree about the callee, not about the by-shared-reference
/// rule itself, so each states which callee it holds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum ErasedCallTargetAbi {
    /// The callee is reached through a declared function type, so its parameters
    /// follow [`FunctionEmitter::callback_param_is_shared_reference`].
    Declared,
    /// The callee is a closure this emitter rendered against some other
    /// contextual type, so every parameter is owned whatever the synthesized
    /// `FunctionType` used to describe it would say.
    ByValueClosure,
}
