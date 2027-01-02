//! Reference-class classification.
//!
//! JavaScript objects are reference cells with shared mutable identity, but
//! Smelt emits classes as by-value Rust structs by default. A by-value struct is
//! correct only for *value classes* — objects that are constructed and read but
//! never mutated after construction, aliased-and-observed, or allowed to let
//! `this` escape into a stored closure. Any class that violates those
//! constraints must be emitted as a **reference class**: a thin handle newtype
//! over a shared cell (`crate::record_cell`) whose `Clone` shares identity (see
//! `specs/reference-class-modeling.md`).
//!
//! This module computes, once per crate, the set of class symbols that must be
//! lifted to the handle representation. The decision mirrors the module-globals
//! "lift only if mutated" rule: the heap allocation, refcount, and runtime
//! borrow-check are only paid when shared-mutable identity is actually required.
//!
//! ## Classification rule (V1)
//!
//! A class is a reference class if ANY of the following holds, else it stays a
//! by-value value class:
//! - a non-constructor instance method assigns to `this.<field>` (post-
//!   construction mutation), or
//! - any source path writes an instance field on a class-typed binding after
//!   construction (`obj.<field> = …` or `obj[key] = …`), or
//! - `this` (a method's `self`) is captured by a closure (the escaping-`this`
//!   case that needs a shareable handle), or
//! - its instances are compared by identity (`===`/`!==` against a
//!   non-literal, `indexOf`, `includes`), which only a handle can answer (see
//!   `crate::record_identity`), or
//! - its instances key a `Map`/`WeakMap` or are members of a `Set`/`WeakSet`,
//!   which find them by identity (see [`identity_keyed_classes`]), or
//! - it is an element of a list typed code writes and an erased value holds
//!   (see `crate::rewritten_elements`), or
//! - its integrity level is set, tested or guarded (`Object.freeze(o)`),
//!   which the runtime keys by identity (see [`collect_integrity_triggers`]), or
//! - its instances are installed as a callee's `this` in a program that writes
//!   properties through erased values (see [`collect_bound_receiver_triggers`]), or
//! - a collection method mutates one of its instance fields in place (see
//!   [`collect_body_field_write_triggers`]), or
//! - it stores a virtual method SLOT (see [`collect_virtual_slot_triggers`]), or
//! - it overrides a method of an ancestor (see
//!   [`collect_override_triggers`]), or
//! - it is an object shape whose values are handed to a slot of an erased or
//!   dictionary type (see [`collect_view_flow_triggers`]), or
//! - it is an object shape converted to, or from, another object shape that
//!   shares its properties (see `crate::structural_views`), or
//! - its instances are converted to an interface compared by identity (see
//!   [`collect_compared_instance_triggers`]), or
//! - its instances are THROWN (see [`collect_thrown_class_triggers`]), or it
//!   is a Python exception class (`MirClassProtocol::PyException`), or
//! - it is a subclass a test asks a value of no static type, or of a type
//!   parameter, about (see [`collect_dynamic_class_triggers`]), or
//! - it is a Python class with no `__repr__` whose instances are printed (see
//!   `crate::object_text`), or
//! - its instances reach a slot of an ancestor that lacks one of its fields
//!   (see `crate::class_upcasts`), or
//! - it contains itself by value, directly or through other shapes (see
//!   [`collect_by_value_cycle_triggers`]), or
//! - it is an object shape a typed dictionary is converted to, which then
//!   adopts the dictionary as its live view (see [`crate::dict_adoption`]), or
//! - it INHERITS from a reference class, or a class inheriting from it is one
//!   (see [`close_over_heritage`]).
//!
//! The heritage rule is not a heuristic: a subclass's instances are the same
//! JavaScript objects as its base's, so identity and mutation semantics cannot
//! differ between them -- and Smelt re-emits every inherited method body into the
//! subclass's own `impl`, so a subclass emitted by value would carry bodies that
//! read `self.0.borrow().field` against a struct that has no field `0`.
//!
//! Pure aliasing without any mutation (`const b = a;` where neither `a` nor `b`
//! is ever mutated) is intentionally NOT a trigger: a value class that is only
//! copied and read is byte-for-byte observationally identical under value and
//! reference semantics, so it stays a value class. This is the one narrowing
//! versus the spec's literal "reassigned or aliased and later observed" clause
//! and is sound because the observable difference only appears under mutation.
#![expect(
    clippy::redundant_pub_crate,
    reason = "classification helpers are shared with sibling emitter modules"
)]

use std::collections::{HashMap, HashSet};

use smelt_hir::{PyInstanceTarget, Step, Symbol, Type};
use smelt_mir::{
    Constant, HirOrigin, LocalId, Mir, MirFunction, Operand, Place, Rvalue, Statement,
};

use crate::new_objects::NewObjects;
use crate::structural_views::StructuralViews;
use crate::untyped_names::OtherNames;

/// Compute the set of class symbols that must be emitted as reference classes.
///
/// Scans every MIR function for the V1 classification triggers documented on
/// this module. The result is consulted by the emitter to choose between the
/// handle-newtype representation and the current by-value struct.
pub(crate) fn reference_classes(mir: &Mir, views: &StructuralViews) -> HashSet<Symbol> {
    // A record viewed as another record type, and the type it is viewed as:
    // one object behind two static types (`crate::structural_views`).
    references_with(mir, views.participants().collect(), views.other_names())
}

/// The `TypedDict`s that a dictionary of no static type can be read as: the
/// dictionary's other names then work on the instance.
fn typed_dicts_read_from_dictionaries(
    mir: &Mir,
    has_wider_names: bool,
) -> impl Iterator<Item = Symbol> {
    let dicts = mir
        .classes
        .iter()
        .filter(move |class| has_wider_names && class.dictionary_takers().next().is_some());
    dicts.map(|class| class.name)
}

/// The records shared for a reason other than a structural view, which is what
/// decides whether a view of a generic record can be told from a copy
/// (`crate::structural_views`).
pub(crate) fn references_besides_views(mir: &Mir, others: &OtherNames) -> HashSet<Symbol> {
    references_with(mir, HashSet::new(), others)
}

/// Every record a trigger of this module lifts, and `references`.
fn references_with(
    mir: &Mir,
    mut references: HashSet<Symbol>,
    others: &OtherNames,
) -> HashSet<Symbol> {
    for closure in &mir.closures {
        collect_body_field_write_triggers(
            mir,
            &closure.locals,
            &closure.blocks,
            None,
            &mut references,
        );
    }
    for function in &mir.functions {
        collect_field_write_triggers(mir, function, &mut references);
        collect_self_capture_triggers(mir, function, &mut references);
    }
    collect_bound_receiver_triggers(mir, &mut references);
    references.extend(crate::bound_traits::written_through_bounds(mir));
    references.extend(crate::rewritten_elements::rewritten_records(mir));
    let mut compared = crate::record_identity::identity_compared_records(mir);
    compared.extend(identity_keyed_classes(mir));
    compared.extend(crate::class_keys::keyed(mir).classes);
    collect_compared_instance_triggers(mir, &compared, &mut references);
    references.extend(compared);
    references.extend(crate::class_equality::identity_equal_classes(mir));
    references.extend(typed_dicts_read_from_dictionaries(mir, others.store_wider));
    collect_integrity_triggers(mir, &mut references);
    collect_view_flow_triggers(mir, &mut references);
    // An instance that can lose a field is the one object every holder reads.
    references.extend(
        mir.presence_fields
            .iter()
            .map(|(owner, _)| *owner)
            .filter(|owner| mir.has_class(*owner)),
    );
    // A value such a property cannot hold is kept beside the object's cell.
    references.extend(crate::absent_properties::kept_absences(mir).into_keys());
    // The object behind such a record owns properties its type does not declare.
    references.extend(crate::untyped_builds::records(mir));
    references.extend(others.written.keys());
    collect_virtual_slot_triggers(mir, &mut references);
    collect_override_triggers(mir, &mut references);
    // An object of a multiple-inheritance hierarchy is viewed as each of its
    // bases, and those views are the same object
    // (`docs/design/python-multiple-inheritance.md`).
    references.extend(
        mir.classes
            .iter()
            .filter(|class| mir.in_multiple_inheritance_hierarchy(class.name))
            .map(|class| class.name),
    );
    // A class value is one object, which every instance of the class and every
    // name of it share (`crate::emitter`'s statics frames).
    references.extend(
        mir.classes
            .iter()
            .filter(|class| class.statics_of.is_some())
            .map(|class| class.name),
    );
    collect_thrown_class_triggers(mir, &mut references);
    collect_dynamic_class_triggers(mir, &mut references);
    // The text of an instance without a `__repr__` names its identity.
    references.extend(crate::object_text::object_text_classes(mir));
    // A subclass instance in a slot of an ancestor whose struct cannot hold
    // it (`crate::class_upcasts`).
    references.extend(crate::class_upcasts::lossy_upcasts(mir));
    // A Python exception instance travels inside the raised
    // `SmeltPyException` and is recovered by a downcast of its shared cell
    // (`docs/design/python-exceptions.md`), so the caught name and the raised
    // one are the same object.
    references.extend(
        mir.classes
            .iter()
            .filter(|class| {
                class.protocols.iter().any(|protocol| {
                    matches!(protocol, smelt_mir::MirClassProtocol::PyException { .. })
                })
            })
            .map(|class| class.name),
    );
    // After every other trigger, so a shape those already lifted counts as the
    // indirection it is; before the heritage closure, so a lifted class's
    // chain follows it.
    collect_by_value_cycle_triggers(mir, &mut references);
    // Only a handle can be answered before its fields are converted.
    references.extend(crate::self_holding::self_holding_records(mir));
    // A record built from a typed dictionary adopts it: the dictionary
    // becomes a live view of the record, which only a reference record has
    // (`crate::dict_adoption`).
    references.extend(crate::dict_adoption::record_flows(mir).adopters);
    // An object whose type has an index signature has keys only the running
    // program knows; the dictionary that reads and writes them is a view of the
    // object (`emitter::live_view`), which only a handle has.
    references.extend(open_records(mir));
    close_over_heritage(mir, &mut references);
    references
}

/// The classes whose instances become a record in `compared`, the record types
/// told apart by identity.
///
/// The interface's record is another Rust value that stands for the instance,
/// and it names it by the address of the instance's cell
/// (`crate::function_identity`). A by-value instance has no cell, so two records
/// built from one instance would be two objects.
fn collect_compared_instance_triggers(
    mir: &Mir,
    compared: &HashSet<Symbol>,
    references: &mut HashSet<Symbol>,
) {
    crate::class_getter_slots::for_each_instance_into_interface(mir, |class, record| {
        if compared.contains(&record) {
            references.insert(class);
        }
    });
}

/// The subclasses Python's `isinstance` or `type(x).__name__` can find in a
/// value of no static type or of a type parameter.
///
/// The value may have come from a slot of a base class. By value that slot
/// holds a base struct, which knows neither the subclass nor its fields; a
/// handle holds the object itself, whatever its slots declare.
fn collect_dynamic_class_triggers(mir: &Mir, references: &mut HashSet<Symbol>) {
    let programs: HashSet<Symbol> = mir.classes.iter().map(|class| class.name).collect();
    let subclasses: HashSet<Symbol> = mir
        .classes
        .iter()
        .filter(|class| class.base.is_some_and(|base| programs.contains(&base)))
        .map(|class| class.name)
        .collect();
    let bodies = mir.functions.iter().map(|function| &function.blocks);
    let statements = bodies
        .chain(mir.closures.iter().map(|closure| &closure.blocks))
        .flatten()
        .flat_map(|block| &block.statements);
    for statement in statements {
        let Statement::Assign { value, .. } = statement else {
            continue;
        };
        if let Rvalue::PyValueInstance { targets, .. } = value {
            for target in targets {
                if let PyInstanceTarget::Class(name) = target
                    && subclasses.contains(name)
                {
                    references.insert(*name);
                }
            }
        } else if matches!(value, Rvalue::PyValueTypeName { .. }) {
            references.extend(&subclasses);
        }
    }
}

/// A class storing a virtual method slot: a function-typed field named like
/// one of the class's own or inherited methods (or abstract methods), which
/// TypeScript only allows because the frontend synthesized it.
///
/// A base method calling `this.g()` dispatches through that slot, so every
/// instance needs it bound to its own most-derived method from construction
/// on, not only when converted to a base type. The constructor binds it
/// through a `Weak` handle on the instance's cell
/// (`FunctionEmitter::bind_own_virtual_slots_expr`), which only the
/// reference representation has: a value struct cannot hand a closure a
/// handle to itself. Before this, `new A().f()` with `f() { return this.g() }`
/// called the slot's default closure.
fn collect_virtual_slot_triggers(mir: &Mir, references: &mut HashSet<Symbol>) {
    for class in &mir.classes {
        if !crate::classes::own_virtual_slot_names(mir, class).is_empty() {
            references.insert(class.name);
        }
    }
}

/// A class overriding a method an ancestor declares.
///
/// A base-typed value may hold an instance of the overriding class, and a call
/// through it must reach the override. Only a reference hierarchy keeps one
/// object behind both static types (`crate::class_polymorphism`): a by-value
/// base struct built from a subclass instance would run the base body. The
/// override is reached through the polymorphic handle (the base method checks
/// the shared cell's concrete class and forwards), which also serves a
/// generic method, which no `dyn Fn` slot can carry, and an override of a
/// base declared in another module, which gets no slot. The heritage closure
/// lifts the whole chain.
fn collect_override_triggers(mir: &Mir, references: &mut HashSet<Symbol>) {
    for class in &mir.classes {
        let bases = class.program_bases();
        if bases.is_empty() {
            continue;
        }
        for method_id in &class.methods {
            let Some(function) = usize::try_from(method_id.0)
                .ok()
                .and_then(|index| mir.functions.get(index))
            else {
                continue;
            };
            let HirOrigin::ClassMethod { method, .. } = function.origin else {
                continue;
            };
            if bases
                .iter()
                .any(|base| class_chain_declares_method(mir, *base, method))
            {
                references.insert(class.name);
            }
        }
    }
}

/// Whether `class` or one of its ancestors declares an instance method named
/// `method`.
pub(crate) fn class_chain_declares_method(mir: &Mir, class: Symbol, method: Symbol) -> bool {
    for name in mir.class_mro(class) {
        let Some(found) = mir.class_named(name) else {
            return false;
        };
        let declares = found.methods.iter().any(|id| {
            usize::try_from(id.0)
                .ok()
                .and_then(|index| mir.functions.get(index))
                .is_some_and(|function| {
                    matches!(function.origin, HirOrigin::ClassMethod { method: own, .. } if own == method)
                })
        });
        if declares {
            return true;
        }
    }
    false
}

/// A class whose instances are thrown: `throw err` with `err` a class value.
///
/// A thrown value crosses the erased channel and comes back through `catch`,
/// a rejected promise or a test matcher, and JavaScript code checks it by
/// identity there (`expect(context.error).toBe(error)`, `e === err`, a
/// rethrow). A by-value struct erases to a fresh object each time, so those
/// checks failed; a reference class's erased view carries one stable id.
fn collect_thrown_class_triggers(mir: &Mir, references: &mut HashSet<Symbol>) {
    let mut note = |locals: &[smelt_mir::LocalDecl], blocks: &[smelt_mir::BasicBlock]| {
        for block in blocks {
            let Some(smelt_mir::Terminator::Throw(operand)) = &block.terminator else {
                continue;
            };
            let (Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))) = operand
            else {
                continue;
            };
            let Some(decl) = usize::try_from(local.0)
                .ok()
                .and_then(|index| locals.get(index))
            else {
                continue;
            };
            if let Some(Type::Class { name, .. }) = mir.types.get(decl.ty)
                && mir.has_class(*name)
            {
                references.insert(*name);
            }
        }
    };
    for function in &mir.functions {
        note(&function.locals, &function.blocks);
    }
    for closure in &mir.closures {
        note(&closure.locals, &closure.blocks);
    }
}

/// A shape (class or interface) that contains itself BY VALUE: through its
/// own fields, `Option`, tuples, union arms, or the by-value type arguments of
/// another by-value shape (`interface L { o?: O }` with `interface O { l?: L }`,
/// or `interface Tree { parent?: Tree }`).
///
/// A by-value Rust struct cannot hold itself (rustc E0072: a recursive type
/// has infinite size), so such a cycle needs an indirection. The reference
/// representation is that indirection: a `Name(Rc<RefCell<NameInner>>)`
/// handle, the same shape a hand-written Rust tree with parent links uses, and
/// the one JavaScript's own semantics call for (`l.o.l` IS `l` when the program
/// builds it so). Every shape on a cycle is lifted; one already lifted by
/// another trigger, and every collection (`SmeltList`, records, maps, sets,
/// functions, promises), already holds its contents behind a shared handle and
/// breaks the cycle, so `interface Tree { kids: Tree[] }` stays a value.
fn collect_by_value_cycle_triggers(mir: &Mir, references: &mut HashSet<Symbol>) {
    let mut shapes = Shapes::new();
    for interface in &mir.interfaces {
        let params = interface
            .type_params
            .iter()
            .map(|param| param.name)
            .collect();
        let fields = crate::classes::effective_interface_fields(mir, interface)
            .into_iter()
            .map(|field| field.ty)
            .collect();
        shapes.insert(interface.name, (params, fields));
    }
    for class in &mir.classes {
        let params = class.type_params.iter().map(|param| param.name).collect();
        let fields = crate::classes::effective_class_fields(mir, class)
            .into_iter()
            .map(|field| field.ty)
            .collect();
        // A class and an interface of one name are one emitted type: the
        // class's fields are its storage.
        shapes.insert(class.name, (params, fields));
    }
    let on_cycle = ByValueGraph::new(mir, &shapes, references).on_a_cycle();
    references.extend(on_cycle);
}

/// Each shape's type parameter names and stored field types.
type Shapes = HashMap<Symbol, (Vec<Symbol>, Vec<smelt_hir::TypeId>)>;

/// The by-value containment graph over not-yet-lifted shapes.
struct ByValueGraph<'a> {
    /// The crate.
    mir: &'a Mir,
    /// The shapes of the crate.
    shapes: &'a Shapes,
    /// Shapes already emitted behind a handle (an indirection).
    references: &'a HashSet<Symbol>,
    /// The type parameters each shape's fields store by value.
    held: HashMap<Symbol, HashSet<Symbol>>,
}

impl<'a> ByValueGraph<'a> {
    /// The graph of `shapes`.
    ///
    /// What a shape holds depends on what the shapes in its fields hold, and
    /// they may refer to each other (`interface N<T> { next?: N<T> }`): the
    /// table grows until no field adds a parameter. Following each path through
    /// the shapes instead takes time factorial in the arms of a recursive union.
    fn new(mir: &'a Mir, shapes: &'a Shapes, references: &'a HashSet<Symbol>) -> Self {
        let mut graph = Self {
            mir,
            shapes,
            references,
            held: HashMap::new(),
        };
        loop {
            let mut grown = false;
            for (name, (declared, fields)) in shapes {
                if declared.is_empty() {
                    continue;
                }
                let mut params = Vec::new();
                for ty in fields {
                    graph.collect(*ty, &mut Vec::new(), &mut params);
                }
                let known = graph.held.entry(*name).or_default();
                for param in params {
                    grown |= known.insert(param);
                }
            }
            if !grown {
                return graph;
            }
        }
    }

    /// The shapes whose by-value storage reaches themselves.
    fn on_a_cycle(&self) -> Vec<Symbol> {
        let direct: HashMap<Symbol, HashSet<Symbol>> = self
            .shapes
            .iter()
            .map(|(name, (_, fields))| {
                let mut stored = Vec::new();
                for ty in fields {
                    self.collect(*ty, &mut stored, &mut Vec::new());
                }
                (*name, stored.into_iter().collect())
            })
            .collect();
        let reaches_itself = |shape: Symbol| {
            let mut seen = HashSet::new();
            let mut stack = vec![shape];
            while let Some(next) = stack.pop() {
                for stored in direct.get(&next).into_iter().flatten() {
                    if *stored == shape {
                        return true;
                    }
                    if seen.insert(*stored) {
                        stack.push(*stored);
                    }
                }
            }
            false
        };
        self.shapes
            .keys()
            .copied()
            .filter(|name| !self.references.contains(name) && reaches_itself(*name))
            .collect()
    }

    /// Collect the by-value shapes of `ty` into `shapes`, and the type
    /// parameters it holds by value into `params`.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "a walk names the types it is about"
    )]
    fn collect(&self, ty: smelt_hir::TypeId, shapes: &mut Vec<Symbol>, params: &mut Vec<Symbol>) {
        self.mir.types.search(ty, |_, kind| match kind {
            Type::Optional(..) | Type::Tuple(_) | Type::Union(_) => Step::Into,
            Type::TypeParam { name } => {
                params.push(*name);
                Step::Past
            }
            Type::Class { name, args } => {
                let Some((declared, _)) = self.shapes.get(name) else {
                    return Step::Past;
                };
                if self.references.contains(name) {
                    return Step::Past;
                }
                shapes.push(*name);
                let held = self.held.get(name);
                let is_held = |param| held.is_some_and(|stored| stored.contains(param));
                let given = declared.iter().zip(args);
                Step::each(
                    given
                        .filter(|(param, _)| is_held(*param))
                        .map(|(_, arg)| arg),
                )
            }
            _ => Step::Past,
        });
    }
}

/// Close the reference set over the inheritance chain, in both directions.
///
/// A trigger fires on the class whose FIELD is written, which is the class that
/// declares it -- so a subclass that only inherits mutated state is never named
/// by one. It is still the same kind of object: Smelt re-emits each inherited
/// method body into the subclass's own `impl`, and those bodies were written
/// against the base's representation. Hono's
/// `class<T> extends RegExpRouter<T>` in `prepared-router.ts` is the shape:
/// `RegExpRouter` is a reference class, so the anonymous subclass's inherited
/// bodies read `self.0.borrow()._tries`, while the subclass itself was emitted
/// as a value struct -- `no field 0 on __smelt_anon_class_3050<T>` (E0609 x9 in
/// the router slice, and H30 in `hono-phase2-generated-rust.md` (in git history)).
///
/// UPWARD, a base of a reference class is a reference class too. A derived
/// constructor's `super(..)` runs the base constructor body re-emitted over the
/// derived receiver (`crate::base_init`), and inherited method bodies are
/// re-emitted the same way; each copy renders field access in the DECLARING
/// class's representation. A value base under a reference subclass therefore
/// emitted `this.x = ..` against a handle that has no field `x`. The reasoning
/// is the downward rule's: the subclass's instances ARE instances of the base,
/// so one identity model has to hold for the whole chain.
///
/// Iterated to a fixed point so a chain of any depth closes, and bounded by the
/// class count so a cyclic `base` chain (which the frontend rejects) cannot spin
/// here.
fn close_over_heritage(mir: &Mir, references: &mut HashSet<Symbol>) {
    for _ in 0..mir.classes.len() {
        let mut changed = false;
        for class in &mir.classes {
            for base in class.program_bases() {
                if references.contains(&base) && references.insert(class.name) {
                    changed = true;
                }
                if references.contains(&class.name)
                    && mir.has_class(base)
                    && references.insert(base)
                {
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
}

/// The classes and interfaces with an index signature.
pub(crate) fn open_records(mir: &Mir) -> impl Iterator<Item = Symbol> {
    let classes = mir.classes.iter().map(|class| class.name);
    let interfaces = mir.interfaces.iter().map(|interface| interface.name);
    classes
        .chain(interfaces)
        .filter(|name| class_has_index_store(mir, *name))
}

/// Return whether a class carries a synthesized dynamic index-signature store.
pub(crate) fn class_has_index_store(mir: &Mir, name: Symbol) -> bool {
    mir.index_dictionary(name).is_some()
}

/// Record classes mutated through a field or index write after construction.
///
/// A write to `base.<field>`/`base[key]` where `base` is class-typed lifts that
/// class, *except* a constructor's writes to the instance it is building (its
/// own class), which are initial construction rather than post-construction
/// mutation. A constructor's `this` is a user binding, not a parameter, so this
/// is keyed on the local that holds the instance under construction: writing
/// another instance of the same class (`constructor(peer: Node) { peer.n = 1 }`)
/// is a mutation of an object the caller holds.
fn collect_field_write_triggers(
    mir: &Mir,
    function: &MirFunction,
    references: &mut HashSet<Symbol>,
) {
    collect_body_field_write_triggers(
        mir,
        &function.locals,
        &function.blocks,
        instance_under_construction(mir, function),
        references,
    );
}

/// [`collect_field_write_triggers`] over one body's locals and blocks. A
/// closure body is a body too: `{ set: (flags) => { flags.era = 7 } }` writes
/// the caller's object, and missing it left `Flags` a value struct whose copy
/// took the write.
///
/// `this.items.push(x)` and `this.inner.v = 1` write the object `this` as much
/// as `this.v = 1` does: an erased view of it shows the change, and its methods
/// take `&self`. Both run on a temporary that copies the field, so a write is
/// followed through such temporaries to every object it is inside of.
fn collect_body_field_write_triggers(
    mir: &Mir,
    locals: &[smelt_mir::LocalDecl],
    blocks: &[smelt_mir::BasicBlock],
    constructing: Option<LocalId>,
    references: &mut HashSet<Symbol>,
) {
    let copied_from = copied_places(locals, blocks);
    // The objects written, and the locals whose value was changed in place.
    let mut written = Vec::new();
    let mut changed = Vec::new();
    for block in blocks {
        for statement in &block.statements {
            if let Statement::AssignPlace { place, .. } = statement {
                written.extend(projected_from(place));
            }
        }
        for (_, value) in assigned_values(block) {
            // `delete record.optional` writes the record as much as an
            // assignment does.
            if let Rvalue::DictRemoveKey {
                dict: Operand::Copy(Place::Local(base)) | Operand::Move(Place::Local(base)),
                key,
            } = value
            {
                written.push((*base, WrittenProperty::of_key(key)));
            }
            match value.mutated_receiver().and_then(Operand::place) {
                Some(Place::Local(local)) => changed.push(*local),
                Some(place) => written.extend(projected_from(place)),
                None => {}
            }
        }
    }
    let mut seen = HashSet::new();
    let outer = |local: LocalId| copied_from.get(&local).into_iter().flatten().copied();
    written.extend(changed.into_iter().flat_map(outer));
    while let Some((base, property)) = written.pop() {
        // A constructor initializing its own instance is construction, not
        // post-construction mutation.
        if constructing == Some(base) || !seen.insert((base, property)) {
            continue;
        }
        references.extend(union_arms_written(mir, locals, base, property));
        references.extend(class_name_of_decl(mir, locals, base));
        written.extend(outer(base));
    }
}

/// The local and the property a write through `place` writes, unless it writes
/// a whole local or a global, neither of which names a class to record.
fn projected_from(place: &Place) -> Option<(LocalId, WrittenProperty<'_>)> {
    match place {
        Place::Field { base, field } => Some((*base, WrittenProperty::Named(field))),
        Place::Index { base, index, .. } => Some((*base, WrittenProperty::of_key(index))),
        Place::Local(_) | Place::Global { .. } => None,
    }
}

/// The values a block assigns, each with the local it assigns them to.
fn assigned_values(block: &smelt_mir::BasicBlock) -> impl Iterator<Item = (LocalId, &Rvalue)> {
    let checked = match block.terminator.as_ref() {
        Some(smelt_mir::Terminator::Call {
            callee: smelt_mir::Callee::Op(value, _),
            dest,
            ..
        }) => Some((*dest, &**value)),
        _ => None,
    };
    block
        .statements
        .iter()
        .filter_map(|statement| match statement {
            Statement::Assign { dest, value } => Some((*dest, value)),
            Statement::AssignPlace { .. }
            | Statement::DictEntryUpdate { .. }
            | Statement::StorageLive(_) => None,
        })
        .chain(checked)
}

/// For each temporary that copies a place, the objects the place is a part of.
fn copied_places<'mir>(
    locals: &[smelt_mir::LocalDecl],
    blocks: &'mir [smelt_mir::BasicBlock],
) -> HashMap<LocalId, Vec<(LocalId, WrittenProperty<'mir>)>> {
    let mut copied: HashMap<LocalId, Vec<(LocalId, WrittenProperty<'mir>)>> = HashMap::new();
    for (dest, value) in blocks.iter().flat_map(assigned_values) {
        let is_temp = locals
            .get(dest.index())
            .is_some_and(|decl| matches!(decl.kind, smelt_mir::LocalKind::Temp));
        if is_temp
            && let Rvalue::Use(source) | Rvalue::PresentValue { value: source, .. } = value
            && let Some(place) = source.place()
        {
            let part_of = match place {
                // Another name of the same value, whose every property counts.
                Place::Local(aliased) => Some((*aliased, WrittenProperty::Computed)),
                Place::Field { .. } | Place::Index { .. } | Place::Global { .. } => {
                    projected_from(place)
                }
            };
            copied.entry(dest).or_default().extend(part_of);
        }
    }
    copied
}

/// The local holding the instance `function` builds, if it is a constructor.
fn instance_under_construction(mir: &Mir, function: &MirFunction) -> Option<LocalId> {
    let class = crate::base_init::constructor_class(function)?;
    constructor_instance_local(mir, function, class)
}

/// The property a write names.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum WrittenProperty<'mir> {
    /// `value.name = ..`.
    Named(&'mir Symbol),
    /// `value["name"] = ..` and `delete value.name`.
    Spelled(&'mir str),
    /// `value[key] = ..`: known when the program runs.
    Computed,
}

impl<'mir> WrittenProperty<'mir> {
    /// The property the key operand `key` names.
    fn of_key(key: &'mir Operand) -> Self {
        match key {
            Operand::Const(Constant::String(text)) => Self::Spelled(text),
            Operand::Const(_) | Operand::Copy(_) | Operand::Move(_) => Self::Computed,
        }
    }

    /// Whether the record type `record` declares it.
    fn is_declared_by(self, mir: &Mir, record: Symbol) -> bool {
        match self {
            Self::Named(field) => record_field_type(mir, record, *field).is_some(),
            Self::Spelled(key) => record_property(mir, record, key).is_some(),
            Self::Computed => true,
        }
    }
}

/// The records a write of `property` through the union held by `base` can
/// reach: every arm's record that declares it.
///
/// An arm holds the object the value entered with. By value that is a copy, and
/// the write is lost to every other name of the object: after
/// `const grow = (s: Round | Block) => { s.size = 9 }`, `grow(round)` left
/// `round.size` as it was. An arm the program ruled out before the write is not
/// in the type of `base`: a narrowed receiver is its own local.
fn union_arms_written(
    mir: &Mir,
    locals: &[smelt_mir::LocalDecl],
    base: LocalId,
    property: WrittenProperty<'_>,
) -> Vec<Symbol> {
    let arms = usize::try_from(base.0)
        .ok()
        .and_then(|index| locals.get(index))
        .and_then(|decl| match mir.types.get(decl.ty) {
            Some(Type::Union(arms)) => Some(arms.as_slice()),
            _ => None,
        });
    arms.unwrap_or_default()
        .iter()
        .filter_map(|arm| match mir.types.get(*arm) {
            Some(Type::Class { name, .. }) if is_record_type_symbol(mir, *name) => Some(*name),
            _ => None,
        })
        .filter(|record| property.is_declared_by(mir, *record))
        .collect()
}

/// The object a call through `callee`, a function-valued field read in place
/// (`counter.bump(..)`), runs on.
const fn called_on(callee: &Operand) -> Option<LocalId> {
    if let Operand::Copy(Place::Field { base, .. }) | Operand::Move(Place::Field { base, .. }) =
        callee
    {
        Some(*base)
    } else {
        None
    }
}

/// Record classes whose instances are installed as a call's `this` in a
/// program that writes properties through erased values.
///
/// A call through a function-valued field (`tally.describe(..)`) installs the
/// instance as the callee's `this` ([`Rvalue::BindThis`], or at the call where
/// it reads the field in place), and the callee sees
/// it only as an erased view. A property write through that view
/// (`this.builds = ..`) is a post-construction mutation of THE instance, and
/// `emitter::view_write_through` forwards it there — which needs the shared
/// identity only the handle representation has: a by-value instance's view is
/// a copy, so the write would land on nothing the program can read back.
/// Gated on the program reading a call's receiver and containing an erased
/// property write at all, the only statement the view can be mutated through,
/// so programs that merely bind a receiver keep their value classes.
fn collect_bound_receiver_triggers(mir: &Mir, references: &mut HashSet<Symbol>) {
    if !smelt_mir::this_channel::program_reads_receiver(mir)
        || !crate::emitter::view_write_through::program_writes_erased_fields(mir)
    {
        return;
    }
    let mut record = |locals: &[smelt_mir::LocalDecl], blocks: &[smelt_mir::BasicBlock]| {
        let receivers = blocks.iter().flat_map(|block| {
            let called = if let Some(smelt_mir::Terminator::Call {
                callee: smelt_mir::Callee::Indirect(callee),
                ..
            }) = &block.terminator
            {
                called_on(callee)
            } else {
                None
            };
            let installed = block.statements.iter().filter_map(|statement| {
                let value = statement.value()?;
                if let Rvalue::BindThis { receiver, .. } = value {
                    operand_base_local(receiver)
                } else if let Rvalue::ClosureCall { callee, .. }
                | Rvalue::ClosureCallSpread { callee, .. }
                | Rvalue::ClosureCallRest { callee, .. } = value
                {
                    called_on(callee)
                } else {
                    None
                }
            });
            installed.chain(called)
        });
        for local in receivers {
            let held = usize::try_from(local.0)
                .ok()
                .and_then(|index| locals.get(index))
                .and_then(|decl| mir.types.get(decl.ty));
            if let Some(Type::Class { name, .. }) = held
                && (mir.has_class(*name) || mir.has_interface(*name))
            {
                references.insert(*name);
            }
        }
    };
    for function in &mir.functions {
        record(&function.locals, &function.blocks);
    }
    for closure in &mir.closures {
        record(&closure.locals, &closure.blocks);
    }
}

/// A record class whose instances have their integrity level set or tested
/// (`Object.freeze(p)`, `Object.isFrozen(p)`) or a property change guarded.
///
/// The level belongs to the object and is kept by its identity (the
/// runtime's `SMELT_INTEGRITY` table), so `const q = p; Object.freeze(q)`
/// freezes `p` as well; a by-value struct has no identity to keep it by.
fn collect_integrity_triggers(mir: &Mir, references: &mut HashSet<Symbol>) {
    let class_of = |locals: &[smelt_mir::LocalDecl], operand: &Operand| -> Option<Symbol> {
        let (Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))) = operand
        else {
            return None;
        };
        let mut ty = locals.get(usize::try_from(local.0).ok()?)?.ty;
        if let Some(Type::Optional(inner, _)) = mir.types.get(ty) {
            ty = *inner;
        }
        match mir.types.get(ty) {
            Some(Type::Class { name, .. }) if is_record_type_symbol(mir, *name) => Some(*name),
            _ => None,
        }
    };
    let mut record = |locals: &[smelt_mir::LocalDecl], blocks: &[smelt_mir::BasicBlock]| {
        for block in blocks {
            let statement_values = block.statements.iter().filter_map(|statement| {
                if let Statement::Assign { value, .. } | Statement::AssignPlace { value, .. } =
                    statement
                {
                    Some(value)
                } else {
                    None
                }
            });
            let terminator_value = match block.terminator.as_ref() {
                Some(smelt_mir::Terminator::Call {
                    callee: smelt_mir::Callee::Op(value, _),
                    ..
                }) => Some(&**value),
                _ => None,
            };
            for value in statement_values.chain(terminator_value) {
                let (Rvalue::ObjectIntegritySet { object, .. }
                | Rvalue::ObjectIntegrityTest { object, .. }
                | Rvalue::ObjectIntegrityGuard { object, .. }) = value
                else {
                    continue;
                };
                if let Some(name) = class_of(locals, object) {
                    references.insert(name);
                }
            }
        }
    };
    for function in &mir.functions {
        record(&function.locals, &function.blocks);
    }
    for closure in &mir.closures {
        record(&closure.locals, &closure.blocks);
    }
}

/// An object shape whose value is handed to a slot of an erased or dictionary
/// type: an argument, an assignment or a return whose destination is
/// `unknown`/`any`, a type parameter or `Record<K, V>`
/// ([`for_each_record_flow`]), or an operation that puts it into an erased
/// container (`unknown[]`, `Set<unknown>`, a dictionary;
/// [`for_each_record_beside_an_erased_container`]).
///
/// JavaScript hands that slot the object itself. Whoever holds it can write a
/// property, add or delete one, keep it and read it later, or compare it by
/// identity, and none of that is visible in the shape's own typed uses, which
/// are all the other triggers look at. A by-value struct erases to a fresh
/// snapshot each time, so the callee of `function bump(p: any) { p.x = 1 }`
/// wrote a copy and `held === value` through two `unknown` slots was `false`.
/// The reference representation gives the slot a view of the one object
/// (`emitter::live_view`).
///
/// A class instance's erased view is the snapshot-plus-hook of
/// `emitter::view_write_through`, so a class is lifted only when the program
/// writes a property through an erased value at all (the one statement the
/// hook serves). Not a callable object
/// ([`is_callable_shape`]), which crosses as a function value, nor a shape
/// with a getter-backed property ([`has_accessor_fields`]), nor a GENERIC
/// shape: its erased view is still the snapshot (`emitter::live_view`), so
/// lifting it would share nothing, and a value of it at other type arguments
/// (`Matcher<unknown, string>` pushed into a `Matcher<unknown, unknown>[]`,
/// ts-pattern) is converted field by field, which only the by-value struct
/// spells. Only a value
/// read straight from a local is seen ([`for_each_record_flow`]); a value that
/// reaches such a slot some other way keeps the representation its other uses
/// give it, as before this trigger existed.
fn collect_view_flow_triggers(mir: &Mir, references: &mut HashSet<Symbol>) {
    // A class instance handed to an erased slot, in a program that writes a
    // property through an erased value: the write must reach the instance
    // (`function patch(o: any) { o.f = g }` on a `Box`), which only the
    // reference representation's write-through hook does
    // (`emitter::view_write_through`); a value struct erases to a snapshot
    // and the write lands on nothing the caller reads. Non-generic classes
    // only, as for shapes: a generic instance converts field by field.
    let writes_erased = crate::emitter::view_write_through::program_writes_erased_fields(mir);
    let liftable = |name: Symbol| {
        mir.interfaces.iter().any(|interface| {
            interface.name == name
                && interface.type_params.is_empty()
                && !is_callable_shape(mir, interface)
                && !has_accessor_fields(mir, interface)
        }) || (writes_erased
            && mir
                .class_named(name)
                .is_some_and(|class| class.type_params.is_empty()))
    };
    // An instance read as a typed dictionary (`o: { v?: number }`) is a live
    // view of its own properties (`emitter::live_view::map_viewed_classes`),
    // which a write through the dictionary can tell from a copy.
    let writes_maps = writes_typed_dictionaries(mir);
    let map_viewed = |name: Symbol, slot: smelt_hir::TypeId| {
        writes_maps && is_typed_dictionary(mir, slot) && is_map_viewable(mir, name)
    };
    let mut viewed = Vec::new();
    for_each_record_flow(mir, |name, slot| {
        let view_slot = matches!(
            mir.types.get(slot),
            Some(Type::Unknown | Type::TypeParam { .. } | Type::Dict(_, _))
        );
        if view_slot && (liftable(name) || map_viewed(name, slot)) {
            viewed.push(name);
        }
    });
    for_each_record_beside_an_erased_container(mir, |name| {
        if liftable(name) {
            viewed.push(name);
        }
    });
    viewed.extend(
        crate::dict_adoption::record_flows(mir)
            .read_as_dictionaries
            .into_iter()
            .filter(|name| liftable(*name) || (writes_maps && is_map_viewable(mir, *name))),
    );
    // A record seen through an erased view hands out the records its fields
    // hold through that same view: `merge(target, source)` reads
    // `target.a`, merges `source.a` into it and writes it back, and the
    // nested object must be the one the caller's `target.a` is, or the keys
    // merged into it land on a snapshot. So the records held by a viewed
    // record's fields (at any depth of their element types) are viewed too.
    // A record another trigger lifted is viewed as well, so what it holds is
    // looked at whether or not this one adds it.
    let mut seen = HashSet::new();
    while let Some(name) = viewed.pop() {
        references.insert(name);
        if !seen.insert(name) {
            continue;
        }
        let interface = mir
            .interfaces
            .iter()
            .find(|interface| interface.name == name);
        let fields = match (interface, mir.class_named(name)) {
            (Some(shape), _) => crate::classes::effective_interface_fields(mir, shape),
            (None, Some(class)) => crate::classes::effective_class_fields(mir, class),
            (None, None) => continue,
        };
        for field in fields {
            for_each_held_record(mir, field.ty, |held| {
                if liftable(held) {
                    viewed.push(held);
                }
            });
        }
    }
}

/// Whether `ty` is a dictionary with text keys and typed values.
pub(crate) fn is_typed_dictionary(mir: &Mir, ty: smelt_hir::TypeId) -> bool {
    matches!(
        mir.types.get(ty),
        Some(Type::Dict(key, value))
            if mir.types.get(*key) == Some(&Type::String)
                && mir.types.get(*value) != Some(&Type::Unknown)
    )
}

/// Whether a value of the record type `name`, not itself a live record, can be
/// read and written as a typed dictionary (`emitter::live_view`): an instance of
/// a class that is not generic and has no accessor, or a generic object shape.
/// A class value (`MirClass::statics_of`) is not one: it has its own live view,
/// which answers the statics as its hooks do (`emitter::statics_frame`).
pub(crate) fn is_map_viewable(mir: &Mir, name: Symbol) -> bool {
    mir.class_named(name).map_or_else(
        || {
            crate::structural_views::is_viewable_shape(mir, name)
                .is_some_and(|shape| !shape.type_params.is_empty())
        },
        |class| {
            class.type_params.is_empty()
                && class.descriptors.is_empty()
                && class.statics_of.is_none()
        },
    )
}

/// Whether some body writes a property of a typed dictionary.
fn writes_typed_dictionaries(mir: &Mir) -> bool {
    mir.bodies().any(|body| {
        let typed = |base: LocalId| {
            body.local_decl(base)
                .is_some_and(|decl| match mir.types.get(decl.ty) {
                    Some(Type::Union(arms)) => {
                        arms.iter().any(|arm| is_typed_dictionary(mir, *arm))
                    }
                    _ => is_typed_dictionary(mir, decl.ty),
                })
        };
        body.blocks
            .iter()
            .flat_map(|block| &block.statements)
            .any(|statement| match statement {
                Statement::AssignPlace {
                    place: Place::Field { base, .. } | Place::Index { base, .. },
                    ..
                }
                | Statement::DictEntryUpdate { base, .. } => typed(*base),
                Statement::Assign { .. }
                | Statement::AssignPlace { .. }
                | Statement::StorageLive(_) => false,
            })
    })
}

/// Call `held(record)` for every record type a value of type `ty` holds by
/// value: `ty` itself or, at any depth, its element types. A function's
/// signature is not looked into.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "a walk names the types it is about"
)]
fn for_each_held_record(mir: &Mir, ty: smelt_hir::TypeId, mut held: impl FnMut(Symbol)) {
    mir.types.search(ty, |_, kind| match kind {
        Type::Class { name, .. } => {
            held(*name);
            Step::Past
        }
        Type::Function(_) => Step::Past,
        _ => Step::Into,
    });
}

/// Whether a value of type `ty` holds, at any depth of its element types, a
/// slot an object crosses into erased: `unknown`/`any`, a type parameter, or a
/// dictionary. A record's own fields are not looked into (a record is a
/// record), nor a function's signature (a call is judged at the call).
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "a walk names the types it is about"
)]
fn holds_erased_slot(mir: &Mir, ty: smelt_hir::TypeId) -> bool {
    mir.types.search(ty, |_, kind| match kind {
        Type::Unknown | Type::TypeParam { .. } | Type::Dict(_, _) => Step::Found,
        Type::Class { .. } | Type::Function(_) => Step::Past,
        _ => Step::Into,
    })
}

/// Call `beside(record)` for every record value an operation reads next to an
/// erased container: the operation's destination, the container it assigns
/// into, or another of its operands has a type that holds an erased slot
/// ([`holds_erased_slot`]).
///
/// This is how a record reaches an erased slot WITHOUT a call, assignment or
/// return ([`for_each_record_flow`]): `registry.push(record)` into an
/// `unknown[]`, `seen.add(record)` on a `Set<unknown>`, `[record]` built at
/// `Record<string, unknown>[]`, `bag[key] = record`. No operation is named:
/// the IR's own traversal ([`Statement::reads`]) says what each one reads, so
/// a new collection operation is covered the day it is added. An operation
/// whose types hold no erased slot (`records.push(record)` on a `Point[]`,
/// `JSON.stringify(record)`) hands the record to nothing that could keep or
/// write it erased, and is not a flow.
fn for_each_record_beside_an_erased_container(mir: &Mir, mut beside: impl FnMut(Symbol)) {
    let strip = |mut ty: smelt_hir::TypeId| {
        while let Some(Type::Optional(inner, _)) = mir.types.get(ty) {
            ty = *inner;
        }
        ty
    };
    let local_ty = |locals: &[smelt_mir::LocalDecl], local: LocalId| {
        usize::try_from(local.0)
            .ok()
            .and_then(|index| locals.get(index))
            .map(|decl| decl.ty)
    };
    let mut scan = |locals: &[smelt_mir::LocalDecl], blocks: &[smelt_mir::BasicBlock]| {
        for statement in blocks.iter().flat_map(|block| &block.statements) {
            // A plain move or copy between locals is a flow of its own kind.
            if matches!(
                statement,
                Statement::Assign {
                    value: Rvalue::Use(_),
                    ..
                }
            ) {
                continue;
            }
            let mut records = Vec::new();
            let mut erased = match statement {
                Statement::Assign { dest, .. } => {
                    local_ty(locals, *dest).is_some_and(|ty| holds_erased_slot(mir, ty))
                }
                // A projected target's container is visited below as the
                // statement's base read, and a fused entry update's `current`
                // is a primitive scalar, which holds no erased slot.
                Statement::AssignPlace { .. }
                | Statement::DictEntryUpdate { .. }
                | Statement::StorageLive(_) => false,
            };
            statement.reads(|read| {
                let local = match read {
                    smelt_mir::Read::Base(local) => Some(local),
                    smelt_mir::Read::Operand(
                        Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local)),
                    ) => Some(*local),
                    smelt_mir::Read::Operand(_) => None,
                };
                let Some(ty) = local.and_then(|read_local| local_ty(locals, read_local)) else {
                    return;
                };
                match mir.types.get(strip(ty)) {
                    Some(Type::Class { name, .. }) if is_record_type_symbol(mir, *name) => {
                        records.push(*name);
                    }
                    _ => erased |= holds_erased_slot(mir, ty),
                }
            });
            if erased {
                records.into_iter().for_each(&mut beside);
            }
        }
    };
    for function in &mir.functions {
        scan(&function.locals, &function.blocks);
    }
    for closure in &mir.closures {
        scan(&closure.locals, &closure.blocks);
    }
}

/// Call `flow(record, slot)` for every value of a record type (a class or an
/// object shape, named `record`) that a body hands to a slot of type `slot`:
/// an argument of a direct or indirect call against the callee's parameter,
/// an assignment to a local, a `return` against the body's return type.
/// `Optional` is looked through on both sides.
///
/// Only a value read straight from a local is seen. The two readers, the
/// classification above and the runtime demand scan
/// (`RuntimeDemand::of`, for a record converted at a `Record<K, V>` slot),
/// each treat a flow this misses as they did before either existed.
pub(crate) fn for_each_record_flow(mir: &Mir, mut flow: impl FnMut(Symbol, smelt_hir::TypeId)) {
    let strip = |mut ty: smelt_hir::TypeId| {
        while let Some(Type::Optional(inner, _)) = mir.types.get(ty) {
            ty = *inner;
        }
        ty
    };
    for_each_value_flow(mir, |source, slot| {
        if let Some(Type::Class { name, .. }) = mir.types.get(strip(source))
            && is_record_type_symbol(mir, *name)
        {
            flow(*name, strip(slot));
        }
    });
}

/// Call `flow(source, slot)` for every value a body hands to a slot, with the
/// value's own type and the slot's: an argument of a direct or indirect call
/// against the callee's parameter, an assignment to a local, a `return`
/// against the body's return type.
///
/// Only a value read straight from a local is seen; see
/// [`for_each_record_flow`], which is this restricted to record values.
pub(crate) fn for_each_value_flow(
    mir: &Mir,
    flow: impl FnMut(smelt_hir::TypeId, smelt_hir::TypeId),
) {
    scan_value_flows(mir, false, &NewObjects::default(), flow);
}

/// [`for_each_value_flow`], and also the flows into a slot that is part of
/// another value: a property of a record literal against the property's
/// declared type, an element of an array literal or one put into a list
/// (`push`, `unshift`, `splice`, `xs[i] = v`) against the list's element type, a store into a field (`holder.part = value`) or a module-level
/// binding against its declared type.
///
/// Read by `crate::structural_views` only, which pairs record types on both
/// sides; the narrower scan keeps deciding what the erased-slot trigger lifts.
pub(crate) fn for_each_value_flow_into_parts(
    mir: &Mir,
    flow: impl FnMut(smelt_hir::TypeId, smelt_hir::TypeId),
) {
    for_each_value_flow_but(mir, &NewObjects::default(), flow);
}

/// [`for_each_value_flow_into_parts`], without those of the objects `new` names.
pub(crate) fn for_each_value_flow_but(
    mir: &Mir,
    new: &NewObjects,
    mut flow: impl FnMut(smelt_hir::TypeId, smelt_hir::TypeId),
) {
    scan_value_flows(mir, true, new, &mut flow);
    crate::protocol_objects::for_each_dynamic_flow(mir, flow);
}

/// The fields of the record type named `record` (a class, heritage included,
/// or an object shape); a name the program does not declare has none.
pub(crate) fn record_fields(mir: &Mir, record: Symbol) -> Vec<smelt_mir::MirField> {
    if let Some(class) = crate::classes::find_class(mir, record) {
        return crate::classes::effective_class_fields(mir, class);
    }
    mir.interface_named(record)
        .map_or_default(|interface| crate::classes::effective_interface_fields(mir, interface))
}

/// The declared type of the field `field` of the record type named `record`
/// (a class, heritage included, or an object shape).
pub(crate) fn record_field_type(
    mir: &Mir,
    record: Symbol,
    field: Symbol,
) -> Option<smelt_hir::TypeId> {
    record_fields(mir, record)
        .into_iter()
        .find(|candidate| candidate.name == field)
        .map(|candidate| candidate.ty)
}

/// The type a read of the property `property` answers on the record type named
/// `record`: a field's declared type, or what an instance getter returns.
pub(crate) fn property_read_type(
    mir: &Mir,
    record: Symbol,
    property: Symbol,
) -> Option<smelt_hir::TypeId> {
    record_field_type(mir, record, property).or_else(|| {
        crate::class_getter_slots::instance_getter(mir, record, property)
            .map(|getter| getter.read_ty)
    })
}

/// The `typeof` spelling every present value of `ty` has, when the type alone
/// decides it. `None` leaves the question to the value: an erased, generic,
/// optional or union type, a future, a type with no storage of its own, and a
/// record that carries a call signature. The emitter and the runtime-demand scan both ask here, so a
/// `typeof` written without the erased carrier never demands it, and one that
/// needs it always does.
pub(crate) fn fixed_typeof(mir: &Mir, ty: smelt_hir::TypeId) -> Option<&'static str> {
    let declared = mir.types.get(ty)?;
    if matches!(declared, Type::Future(_)) {
        return None;
    }
    if let Type::Class { name, .. } = declared {
        // A constructor held as a value, of the host or of the program.
        if mir.symbols.get(*name) == Some(smelt_stdlib::HOST_CONSTRUCTOR_CLASS_NAME)
            || mir
                .class_named(*name)
                .is_some_and(|class| class.statics_of.is_some())
        {
            return Some(smelt_hir::UnknownKind::Function.typeof_name());
        }
        // A type with no storage of its own (`Function`, `Object`) holds an
        // erased value, which may be of any kind.
        let stored = mir.class_named(*name).is_some()
            || mir.interface_named(*name).is_some()
            || mir
                .symbols
                .get(*name)
                .is_some_and(|text| smelt_stdlib::typescript_stdlib_class(text).is_some());
        let call = smelt_stdlib::runtime_symbols::markers::SMELT_CALL;
        if !stored
            || record_fields(mir, *name)
                .iter()
                .any(|field| mir.symbols.get(field.name) == Some(call))
        {
            return None;
        }
    }
    declared
        .runtime_kind()
        .map(smelt_hir::UnknownKind::typeof_name)
}

/// The property spelled `key` in source of the record type named `record`.
pub(crate) fn record_property(mir: &Mir, record: Symbol, key: &str) -> Option<smelt_mir::MirField> {
    let fields = match crate::classes::find_class(mir, record) {
        Some(class) => crate::classes::effective_class_fields(mir, class),
        None => crate::classes::effective_interface_fields(
            mir,
            mir.interfaces
                .iter()
                .find(|interface| interface.name == record)?,
        ),
    };
    fields.into_iter().find(|candidate| {
        mir.names
            .get(candidate.name)
            .or_else(|| mir.symbols.get(candidate.name))
            == Some(key)
    })
}

/// The properties of the record type named `record`, by their spelling in
/// source: [`record_property`] for a literal, which asks for each of them.
pub(crate) fn record_properties(mir: &Mir, record: Symbol) -> HashMap<&str, smelt_mir::MirField> {
    let mut properties = HashMap::new();
    for field in record_fields(mir, record) {
        let spelled = mir
            .names
            .get(field.name)
            .or_else(|| mir.symbols.get(field.name));
        if let Some(spelled) = spelled {
            properties.entry(spelled).or_insert(field);
        }
    }
    properties
}

/// `ty` without its optional layers.
pub(crate) fn strip_optionals(mir: &Mir, mut ty: smelt_hir::TypeId) -> smelt_hir::TypeId {
    while let Some(Type::Optional(inner, _)) = mir.types.get(ty) {
        ty = *inner;
    }
    ty
}

/// The declared type of `local` in `locals`.
pub(crate) fn declared_local_type(
    locals: &[smelt_mir::LocalDecl],
    local: LocalId,
) -> Option<smelt_hir::TypeId> {
    usize::try_from(local.0)
        .ok()
        .and_then(|index| locals.get(index))
        .map(|decl| decl.ty)
}

/// Whose type parameters a slot's type spells.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum SlotOwner {
    /// The body's, assigned the operand as it is: this local.
    Local(LocalId),
    /// The body's: an element of one of its containers, or its return.
    Body,
    /// The declaration's that holds the slot: a callee's parameter, a record's
    /// field. The use may have them at other types.
    Declaration,
    /// The declaration's, at the types this instance has them: a field of a
    /// value of this type, a parameter of its constructor or of a method on it.
    Instance(smelt_hir::TypeId),
}

impl SlotOwner {
    /// Whether the slot spells the type parameters of a declaration, not those
    /// of the body.
    pub(crate) const fn is_declaration(self) -> bool {
        matches!(self, Self::Declaration | Self::Instance(_))
    }
}

/// The type of what `place` holds: a local, a record's field or a container's
/// element. A module-level binding is read into a local first.
fn stored_type(
    mir: &Mir,
    locals: &[smelt_mir::LocalDecl],
    place: &Place,
) -> Option<smelt_hir::TypeId> {
    let holder = |base: LocalId| {
        declared_local_type(locals, base).and_then(|ty| mir.types.get(strip_optionals(mir, ty)))
    };
    match place {
        Place::Local(local) => declared_local_type(locals, *local),
        Place::Field { base, field } => match holder(*base) {
            Some(Type::Class { name, .. }) => property_read_type(mir, *name, *field),
            _ => None,
        },
        Place::Index { base, .. } => match holder(*base) {
            Some(Type::List(element) | Type::Dict(_, element)) => Some(*element),
            _ => None,
        },
        Place::Global { .. } => None,
    }
}

/// The signature of the function value `callee`, looked through `Optional`.
fn called_signature<'mir>(
    mir: &'mir Mir,
    locals: &[smelt_mir::LocalDecl],
    callee: &Operand,
) -> Option<&'mir smelt_hir::FunctionType> {
    let (Operand::Copy(place) | Operand::Move(place)) = callee else {
        return None;
    };
    let ty = stored_type(mir, locals, place)?;
    match mir.types.get(strip_optionals(mir, ty)) {
        Some(Type::Function(function)) => Some(function),
        _ => None,
    }
}

/// Call `hand(argument, parameter type)` for every argument `value` passes to a
/// function value it calls. A call that cannot throw is an rvalue; one that can
/// is a terminator ([`smelt_mir::Callee::Indirect`]).
fn for_each_closure_argument(
    mir: &Mir,
    locals: &[smelt_mir::LocalDecl],
    value: &Rvalue,
    mut hand: impl FnMut(&Operand, smelt_hir::TypeId),
) {
    if let Rvalue::ClosureCall { callee, args } = value {
        let signature = called_signature(mir, locals, callee);
        for (operand, slot) in args
            .iter()
            .zip(signature.iter().flat_map(|called| &called.params))
        {
            hand(operand, *slot);
        }
    } else if let Rvalue::ClosureCallSpread { callee, args } = value
        && let Some(slot) =
            called_signature(mir, locals, callee).and_then(|called| called.params.first())
    {
        hand(args, *slot);
    } else if let Rvalue::ClosureCallRest { callee, items } = value
        && let Some(slot) =
            called_signature(mir, locals, callee).and_then(|called| called.params.first())
        && let Some(Type::List(element)) = mir.types.get(*slot)
    {
        for operand in items {
            hand(operand, *element);
        }
    }
}

/// Call `hand(argument, parameter type)` for every argument one body gives to a
/// function value, called as an operation or, inside a `try`, as a call.
pub(crate) fn for_each_function_value_argument(
    mir: &Mir,
    (locals, blocks): (&[smelt_mir::LocalDecl], &[smelt_mir::BasicBlock]),
    mut hand: impl FnMut(&Operand, smelt_hir::TypeId),
) {
    for block in blocks {
        for value in block.statements.iter().filter_map(Statement::value) {
            for_each_closure_argument(mir, locals, value, &mut hand);
        }
        let Some(smelt_mir::Terminator::Call { callee, args, .. }) = &block.terminator else {
            continue;
        };
        if let smelt_mir::Callee::Op(operation, _) = callee {
            for_each_closure_argument(mir, locals, operation, &mut hand);
        } else if let smelt_mir::Callee::Indirect(function) = callee {
            let signature = called_signature(mir, locals, function);
            for (argument, slot) in args
                .iter()
                .zip(signature.iter().flat_map(|called| &called.params))
            {
                hand(argument, *slot);
            }
        }
    }
}

/// The type, less its optionals, of the container `operand` names.
fn container_type(
    mir: &Mir,
    locals: &[smelt_mir::LocalDecl],
    operand: &Operand,
) -> Option<smelt_hir::TypeId> {
    stored_type(mir, locals, operand.place()?).map(|holder| strip_optionals(mir, holder))
}

/// The type of what the container type `holder` holds: a list's or a set's
/// element, a dictionary's or a map's value.
fn held_type(mir: &Mir, holder: smelt_hir::TypeId) -> Option<smelt_hir::TypeId> {
    match mir.types.get(holder) {
        Some(Type::List(held) | Type::Set(held) | Type::Dict(_, held) | Type::JsMap(_, held)) => {
            Some(*held)
        }
        _ => None,
    }
}

/// Call `hand(operand, slot, owner)` for every operand `operation`
/// puts into a slot, `dest` being the type its result is stored at.
///
/// An operation whose operand is a whole container of what it puts (`l.push(...xs)`,
/// `[...xs, ...ys]`) hands that container to the type of the one it lands in.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "an operation that is not here stores none of its operands"
)]
fn for_each_stored_operand(
    mir: &Mir,
    locals: &[smelt_mir::LocalDecl],
    operation: &Rvalue,
    dest: Option<smelt_hir::TypeId>,
    hand: &mut impl FnMut(&Operand, smelt_hir::TypeId, SlotOwner),
) {
    let result = dest.map(|ty| strip_optionals(mir, ty));
    let built = result.map_or(SlotOwner::Declaration, SlotOwner::Instance);
    // What is put into the container `into`, one value of it at a time.
    let held = |into: &Operand| {
        container_type(mir, locals, into).and_then(|holder| held_type(mir, holder))
    };
    match operation {
        Rvalue::Struct { class, fields } => {
            let declared: HashMap<Symbol, smelt_hir::TypeId> = record_fields(mir, *class)
                .into_iter()
                .map(|slot| (slot.name, slot.ty))
                .collect();
            for (field, operand) in fields {
                if let Some(slot) = declared.get(field) {
                    hand(operand, *slot, built);
                }
            }
        }
        // A record literal is a keyed aggregate at a record type: each value
        // lands in the property its key names.
        Rvalue::Dict(entries) => match result.and_then(|ty| mir.types.get(ty)) {
            Some(Type::Class { name, .. }) => {
                let declared = record_properties(mir, *name);
                for (key, operand) in entries {
                    let Operand::Const(Constant::String(property)) = key else {
                        continue;
                    };
                    if let Some(slot) = declared.get(property.as_str()) {
                        hand(operand, slot.ty, built);
                    }
                }
            }
            Some(Type::Dict(key_slot, value_slot) | Type::JsMap(key_slot, value_slot)) => {
                for (key, operand) in entries {
                    hand(key, *key_slot, SlotOwner::Body);
                    hand(operand, *value_slot, SlotOwner::Body);
                }
            }
            _ => {}
        },
        Rvalue::List(items) | Rvalue::Set(items) => {
            if let Some(element) = result.and_then(|ty| held_type(mir, ty)) {
                for operand in items {
                    hand(operand, element, SlotOwner::Body);
                }
            }
        }
        Rvalue::Tuple(items) => {
            if let Some(Type::Tuple(slots)) = result.and_then(|ty| mir.types.get(ty)) {
                for (operand, slot) in items.iter().zip(slots) {
                    hand(operand, *slot, SlotOwner::Body);
                }
            }
        }
        // What is put into a list lands in its element type, like an element
        // written in a literal.
        Rvalue::ListPush { list: into, item }
        | Rvalue::ListInsert {
            list: into, item, ..
        }
        | Rvalue::ListFill {
            list: into,
            value: item,
            ..
        }
        | Rvalue::ListWith {
            list: into,
            value: item,
            ..
        }
        | Rvalue::SetAdd { set: into, item } => {
            if let Some(element) = held(into) {
                hand(item, element, SlotOwner::Body);
            }
        }
        Rvalue::ListUnshift { list, items } | Rvalue::ListSplice { list, items, .. } => {
            let Some(holder) = container_type(mir, locals, list) else {
                return;
            };
            for item in items {
                if item.spread {
                    hand(&item.value, holder, SlotOwner::Body);
                } else if let Some(element) = held_type(mir, holder) {
                    hand(&item.value, element, SlotOwner::Body);
                }
            }
        }
        Rvalue::ListExtend { list: into, other }
        | Rvalue::SetUpdate {
            set: into, other, ..
        }
        | Rvalue::DictUpdate { dict: into, other } => {
            if let Some(holder) = container_type(mir, locals, into) {
                hand(other, holder, SlotOwner::Body);
            }
        }
        Rvalue::ListConcat { left, right } => {
            if let Some(holder) = result {
                hand(left, holder, SlotOwner::Body);
                hand(right, holder, SlotOwner::Body);
            }
        }
        Rvalue::DictSet { dict, key, value }
        | Rvalue::DictSetDefault {
            dict,
            key,
            default: value,
        } => {
            if let Some(Type::Dict(key_slot, value_slot) | Type::JsMap(key_slot, value_slot)) =
                container_type(mir, locals, dict).and_then(|ty| mir.types.get(ty))
            {
                hand(key, *key_slot, SlotOwner::Body);
                hand(value, *value_slot, SlotOwner::Body);
            }
        }
        Rvalue::GlobalSet { global, value } => {
            if let Some(slot) = usize::try_from(*global)
                .ok()
                .and_then(|index| mir.globals.get(index))
            {
                hand(value, slot.ty, SlotOwner::Declaration);
            }
        }
        _ => {}
    }
}

/// The type of the instance a call of `function` builds or is made on: a
/// constructor's result, a method's receiver.
pub(crate) fn called_instance(
    mir: &Mir,
    locals: &[smelt_mir::LocalDecl],
    function: smelt_mir::FuncId,
    args: &[Operand],
    dest: LocalId,
) -> Option<smelt_hir::TypeId> {
    let origin = &mir.function(function)?.origin;
    if matches!(origin, HirOrigin::ClassConstructor { .. }) {
        declared_local_type(locals, dest)
    } else if matches!(origin, HirOrigin::ClassMethod { .. }) {
        stored_type(mir, locals, args.first()?.place()?)
    } else {
        None
    }
}

/// Call `hand(operand, slot, owner)` for every operand one body hands to a slot,
/// with the slot's declared type.
///
/// These are the operands [`for_each_value_flow_into_parts`] reads the types
/// of, or those of [`for_each_value_flow`] with `parts` off.
pub(crate) fn for_each_operand_flow(
    mir: &Mir,
    (locals, blocks): (&[smelt_mir::LocalDecl], &[smelt_mir::BasicBlock]),
    return_ty: smelt_hir::TypeId,
    parts: bool,
    mut hand: impl FnMut(&Operand, smelt_hir::TypeId, SlotOwner),
) {
    let strip = |ty| strip_optionals(mir, ty);
    let local_ty = declared_local_type;
    for block in blocks {
        for statement in &block.statements {
            if let Some(Rvalue::Use(operand)) = statement.value()
                && let Some(dest) = statement.assigned_local()
                && let Some(slot) = local_ty(locals, dest)
            {
                hand(operand, slot, SlotOwner::Local(dest));
            }
            if let Some(value) = statement.value() {
                for_each_closure_argument(mir, locals, value, |operand, slot| {
                    hand(operand, slot, SlotOwner::Declaration);
                });
            }
            if !parts {
                continue;
            }
            match statement {
                Statement::Assign { dest, value }
                | Statement::AssignPlace {
                    place: Place::Local(dest),
                    value,
                } => {
                    for_each_stored_operand(mir, locals, value, local_ty(locals, *dest), &mut hand);
                }
                Statement::AssignPlace {
                    place: Place::Index { base, .. },
                    value: Rvalue::Use(operand),
                } => {
                    if let Some(Type::List(element) | Type::Dict(_, element)) =
                        local_ty(locals, *base).and_then(|ty| mir.types.get(strip(ty)))
                    {
                        hand(operand, *element, SlotOwner::Body);
                    }
                }
                Statement::AssignPlace {
                    place: Place::Field { base, field },
                    value: Rvalue::Use(operand),
                } => {
                    if let Some(holder) = local_ty(locals, *base).map(strip)
                        && let Some(Type::Class { name, .. }) = mir.types.get(holder)
                        && let Some(slot) = record_field_type(mir, *name, *field)
                    {
                        hand(operand, slot, SlotOwner::Instance(holder));
                    }
                }
                Statement::AssignPlace { .. }
                | Statement::DictEntryUpdate { .. }
                | Statement::StorageLive(_) => {}
            }
        }
        match &block.terminator {
            // An operation inside a `try` is a call terminator.
            Some(smelt_mir::Terminator::Call {
                callee: smelt_mir::Callee::Op(value, stated),
                dest,
                ..
            }) => {
                if let Rvalue::Use(operand) = value.as_ref()
                    && let Some(slot) = local_ty(locals, *dest)
                {
                    hand(operand, slot, SlotOwner::Local(*dest));
                }
                for_each_closure_argument(mir, locals, value, |operand, slot| {
                    hand(operand, slot, SlotOwner::Declaration);
                });
                if parts {
                    let result = stated.or_else(|| local_ty(locals, *dest));
                    for_each_stored_operand(mir, locals, value, result, &mut hand);
                }
            }
            Some(smelt_mir::Terminator::Call {
                callee, args, dest, ..
            }) => {
                let static_params = |function: &smelt_mir::FuncId| -> Vec<smelt_hir::TypeId> {
                    usize::try_from(function.0)
                        .ok()
                        .and_then(|index| mir.functions.get(index))
                        .map_or_default(|target| {
                            target
                                .params
                                .iter()
                                .filter_map(|param| local_ty(&target.locals, *param))
                                .collect()
                        })
                };
                // `(arguments, parameter types)`: a base initializer's
                // first argument is the derived receiver, and the rest are
                // the base constructor's own arguments (`super(record)`).
                let (handed, params): (&[Operand], Vec<smelt_hir::TypeId>) = match callee {
                    smelt_mir::Callee::Static(function, _) => (args, static_params(function)),
                    smelt_mir::Callee::BaseInit(function) => {
                        (args.get(1..).unwrap_or_default(), static_params(function))
                    }
                    smelt_mir::Callee::Indirect(operand) => {
                        let signature = called_signature(mir, locals, operand);
                        (
                            args,
                            signature.map_or_default(|called| called.params.clone()),
                        )
                    }
                    // A builtin's or an op's operands are not parameters
                    // of a body: what they keep is read beside the
                    // container they write (see above).
                    smelt_mir::Callee::Builtin(_) | smelt_mir::Callee::Op(..) => (args, Vec::new()),
                };
                let instance = if let smelt_mir::Callee::Static(function, _) = callee {
                    called_instance(mir, locals, *function, args, *dest)
                } else {
                    None
                };
                let owner =
                    instance.map_or(SlotOwner::Declaration, |ty| SlotOwner::Instance(strip(ty)));
                for (operand, slot) in handed.iter().zip(params) {
                    hand(operand, slot, owner);
                }
            }
            Some(smelt_mir::Terminator::Return(operand)) => {
                hand(operand, return_ty, SlotOwner::Body);
            }
            _ => {}
        }
    }
}

/// Which way a value crosses the erased boundary.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Crossing {
    /// An erased value read at a type.
    In,
    /// A typed value handed to an erased slot.
    Out,
}

/// How a value gets another type.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Handed {
    /// By a cast.
    Cast,
    /// By an assignment, an argument or a `return`.
    Moved,
}

/// Call `cross(ty, way)` for every value a body hands to a slot of another type or
/// asserts to one, where one of the two types is made of something erased (`erased`):
/// the slot's type takes in what the value holds erased, and the value's own type
/// goes out to what the slot holds erased.
///
/// ```ts
/// const open: { xs: unknown } = { xs: JSON.parse("[1]") };
/// const tight = open as { xs: number[] };          // its `number[]` comes in
/// const add: (xs: any) => void = (xs: number[]) => { xs.push(1); };  // goes out
/// ```
///
/// `proofs/src/Crossed.antt` proves that a value whose type is made of nothing
/// erased gives no erased value to the type it is handed to.
pub(crate) fn for_each_erased_crossing(
    mir: &Mir,
    erased: &impl Fn(smelt_hir::TypeId) -> bool,
    mut cross: impl FnMut(smelt_hir::TypeId, Crossing),
) {
    // Asked once of a type: a `switch` casts one union to each of its arms.
    let mut clean = HashMap::new();
    let mut is_clean = |ty: smelt_hir::TypeId, by: Handed| {
        *clean.entry((ty, by)).or_insert_with(|| {
            // What a type parameter stands for is typed where the value comes from: a
            // `T[]` is given a `number[]` as it is.
            let is_erased = |part| {
                erased(part)
                    && (by == Handed::Cast
                        || !matches!(mir.types.get(part), Some(Type::TypeParam { .. })))
            };
            !is_made_of(mir, ty, &is_erased, &mut HashSet::new())
        })
    };
    // `source` is `None` for a member of an erased value.
    let mut hand = |source: Option<smelt_hir::TypeId>, slot: smelt_hir::TypeId, by: Handed| {
        if source
            .is_some_and(|ty| ty == slot || by == Handed::Moved && is_an_instance_of(mir, ty, slot))
        {
            return;
        }
        if !erased(slot) && !source.is_some_and(|ty| !erased(ty) && is_clean(ty, by)) {
            cross(slot, Crossing::In);
        }
        if let Some(typed) = source.filter(|ty| !erased(*ty))
            && (erased(slot) || !is_clean(slot, by))
        {
            cross(typed, Crossing::Out);
        }
    };
    let mut moved = HashSet::new();
    for_each_value_flow_into_parts(mir, |source, slot| {
        // An arm of a union is the same value there.
        if moved.insert((source, slot))
            && !is_arm_of(mir, source, slot)
            && !is_arm_of(mir, slot, source)
        {
            hand(Some(source), slot, Handed::Moved);
        }
    });
    let functions = mir
        .functions
        .iter()
        .map(|body| (&body.locals, &body.blocks, body.return_ty));
    let closures = mir
        .closures
        .iter()
        .map(|body| (&body.locals, &body.blocks, body.return_ty));
    for (locals, blocks, return_ty) in functions.chain(closures) {
        let member_of_erased = |operand: &Operand| {
            matches!(
                operand,
                Operand::Copy(Place::Field { base, .. } | Place::Index { base, .. })
                | Operand::Move(Place::Field { base, .. } | Place::Index { base, .. })
                    if declared_local_type(locals, *base).is_some_and(erased)
            )
        };
        for_each_operand_flow(
            mir,
            (locals, blocks),
            return_ty,
            true,
            |operand, slot, _| {
                if member_of_erased(operand) {
                    hand(None, slot, Handed::Moved);
                }
            },
        );
        // In a `try` the assertion, which may throw, ends its block.
        for operation in blocks.iter().flat_map(smelt_mir::BasicBlock::values) {
            if let Rvalue::UnknownCast { value, target } = operation {
                let source = value
                    .place()
                    .filter(|_| !member_of_erased(value))
                    .and_then(|place| stored_type(mir, locals, place));
                hand(source, *target, Handed::Cast);
            }
        }
    }
}

/// Whether `one` and `other` are the same type once each type parameter of either stands
/// for what the other type has in its place: an `unknown[]` handed to a `T[]` is a list of
/// what `T` is there. A function may take fewer parameters than its slot gives it.
fn is_an_instance_of(mir: &Mir, one: smelt_hir::TypeId, other: smelt_hir::TypeId) -> bool {
    let same = |left: &[smelt_hir::TypeId], right: &[smelt_hir::TypeId]| {
        let mut pairs = left.iter().zip(right);
        pairs.all(|(part, its_other)| is_an_instance_of(mir, *part, *its_other))
    };
    one == other
        || match (mir.types.get(one), mir.types.get(other)) {
            (Some(Type::TypeParam { .. }), _) | (_, Some(Type::TypeParam { .. })) => true,
            (Some(Type::Function(left)), Some(Type::Function(right))) => {
                left.rest == right.rest
                    && same(&left.params, &right.params)
                    && is_an_instance_of(mir, left.return_ty, right.return_ty)
            }
            (
                Some(Type::Class { name, args }),
                Some(Type::Class {
                    name: other_name,
                    args: other_args,
                }),
            ) => name == other_name && same(args, other_args),
            (Some(left), Some(right)) => {
                let parts = |kind: &Type| kind.children().collect::<Vec<_>>();
                let (left_parts, right_parts) = (parts(left), parts(right));
                std::mem::discriminant(left) == std::mem::discriminant(right)
                    && !left_parts.is_empty()
                    && left_parts.len() == right_parts.len()
                    && same(&left_parts, &right_parts)
            }
            _ => false,
        }
}

/// Whether `arm` is one of the types of the union `ty`, or what the optional `ty` holds.
fn is_arm_of(mir: &Mir, arm: smelt_hir::TypeId, ty: smelt_hir::TypeId) -> bool {
    matches!(mir.types.get(ty), Some(Type::Union(_) | Type::Optional(..)))
        && mir
            .types
            .get(ty)
            .is_some_and(|kind| kind.children().any(|part| part == arm))
}

/// Whether `wanted` holds of `ty` or of a type it is made of, the fields of its
/// records included.
fn is_made_of(
    mir: &Mir,
    ty: smelt_hir::TypeId,
    wanted: &impl Fn(smelt_hir::TypeId) -> bool,
    seen: &mut HashSet<smelt_hir::TypeId>,
) -> bool {
    if !seen.insert(ty) {
        return false;
    }
    let mut holds = |part| is_made_of(mir, part, wanted, seen);
    wanted(ty)
        || match mir.types.get(ty) {
            Some(Type::Class { name, args }) => {
                args.iter().any(|arg| holds(*arg))
                    || record_fields(mir, *name)
                        .iter()
                        .any(|field| holds(field.ty))
            }
            Some(other) => other.children().any(holds),
            None => true,
        }
}

/// The flows [`for_each_value_flow_into_parts`] visits in one body, each with
/// whose type parameters its slot spells.
pub(crate) fn for_each_value_flow_in(
    mir: &Mir,
    (locals, blocks): (&[smelt_mir::LocalDecl], &[smelt_mir::BasicBlock]),
    return_ty: smelt_hir::TypeId,
    mut flow: impl FnMut(smelt_hir::TypeId, smelt_hir::TypeId, SlotOwner),
) {
    for_each_operand_flow(
        mir,
        (locals, blocks),
        return_ty,
        true,
        |operand, slot, owner| {
            if let Operand::Copy(place) | Operand::Move(place) = operand
                && let Some(source) = stored_type(mir, locals, place)
            {
                flow(source, slot, owner);
            }
        },
    );
}

/// The scan behind [`for_each_value_flow`] (`parts` off) and
/// [`for_each_value_flow_into_parts`] (`parts` on), without the objects `new` names.
fn scan_value_flows(
    mir: &Mir,
    parts: bool,
    new: &NewObjects,
    mut flow: impl FnMut(smelt_hir::TypeId, smelt_hir::TypeId),
) {
    let mut scan = |body: smelt_mir::MirBody<'_>, return_ty: smelt_hir::TypeId| {
        let (locals, blocks) = (body.locals, body.blocks);
        for_each_operand_flow(
            mir,
            (locals, blocks),
            return_ty,
            parts,
            |operand, slot, _| {
                let (Operand::Copy(place) | Operand::Move(place)) = operand else {
                    return;
                };
                if new.has(body.owner, operand) {
                    return;
                }
                // A value read out of a record's field or a container's
                // element, handed on without a local of its own, is a part.
                if !parts && !matches!(place, Place::Local(_)) {
                    return;
                }
                if let Some(source) = stored_type(mir, locals, place) {
                    flow(source, slot);
                }
            },
        );
        for value in blocks.iter().flat_map(smelt_mir::BasicBlock::values) {
            for (held, bound) in crate::bound_traits::upcast_flows(mir, value) {
                flow(held, bound);
            }
        }
    };
    for function in &mir.functions {
        scan(function.as_mir_body(), function.return_ty);
    }
    for closure in &mir.closures {
        scan(closure.as_mir_body(), closure.return_ty);
    }
}

/// Whether some body compares, with the deep `==`/`!=` ([`BinOp::Eq`],
/// [`BinOp::NotEq`]: `toEqual` and the structural comparisons, never `===`),
/// two values whose type is or holds a reference object shape of `references`.
///
/// A reference record's own `PartialEq` is identity, so such a comparison is
/// emitted over the records' views (`operators::contents`,
/// `smelt_live_deep_eq`). Views exist only in a program that carries the
/// erased runtime, so the runtime demand scan asks this to carry it.
///
/// "Holds" follows the containers that comparison walks: a list, an optional,
/// a tuple and a dictionary's values. Only a non-generic shape counts, the
/// ones that can be live records (`emitter::live_view`).
///
/// [`BinOp::Eq`]: smelt_hir::BinOp::Eq
/// [`BinOp::NotEq`]: smelt_hir::BinOp::NotEq
pub(crate) fn deep_compares_a_reference_shape(mir: &Mir, references: &HashSet<Symbol>) -> bool {
    fn holds(mir: &Mir, references: &HashSet<Symbol>, ty: smelt_hir::TypeId, depth: u8) -> bool {
        if depth > 16 {
            return false;
        }
        let deeper = depth.saturating_add(1);
        match mir.types.get(ty) {
            Some(Type::Class { name, args }) => {
                args.is_empty() && references.contains(name) && !mir.has_class(*name)
            }
            Some(Type::List(item) | Type::Optional(item, _) | Type::Dict(_, item)) => {
                holds(mir, references, *item, deeper)
            }
            Some(Type::Tuple(items)) => items
                .iter()
                .any(|item| holds(mir, references, *item, deeper)),
            _ => false,
        }
    }
    if references.is_empty() {
        return false;
    }
    let compares = |locals: &[smelt_mir::LocalDecl], blocks: &[smelt_mir::BasicBlock]| {
        blocks
            .iter()
            .flat_map(|block| &block.statements)
            .any(|statement| {
                let Statement::Assign {
                    value:
                        Rvalue::Binary {
                            op: smelt_hir::BinOp::Eq | smelt_hir::BinOp::NotEq,
                            lhs,
                            rhs,
                        },
                    ..
                } = statement
                else {
                    return false;
                };
                [lhs, rhs].into_iter().any(|operand| {
                    let (Operand::Copy(Place::Local(local)) | Operand::Move(Place::Local(local))) =
                        operand
                    else {
                        return false;
                    };
                    usize::try_from(local.0)
                        .ok()
                        .and_then(|index| locals.get(index))
                        .is_some_and(|decl| holds(mir, references, decl.ty, 0))
                })
            })
    };
    mir.functions
        .iter()
        .any(|function| compares(&function.locals, &function.blocks))
        || mir
            .closures
            .iter()
            .any(|closure| compares(&closure.locals, &closure.blocks))
}

/// Whether `interface` is a callable object: a shape with a call signature,
/// which carries the function in a synthetic `__smelt_call` slot.
///
/// A callable object crosses an erased slot as a FUNCTION value carrying its
/// properties (`emitter::callable_object`), not as an object view, and is
/// built and read as the by-value struct that emitter spells. It is therefore
/// neither lifted by [`collect_view_flow_triggers`] nor a live record.
pub(crate) fn is_callable_shape(mir: &Mir, interface: &smelt_mir::MirInterface) -> bool {
    // The slot is named by its SOURCE spelling, and an interface that extends
    // a callable one inherits it.
    crate::classes::effective_interface_fields(mir, interface)
        .iter()
        .any(|field| {
            mir.names
                .get(field.name)
                .or_else(|| mir.symbols.get(field.name))
                == Some(smelt_stdlib::runtime_symbols::markers::SMELT_CALL)
        })
}

/// Whether some property of `interface` is stored as an accessor: an object
/// literal supplies it through `get f()` (`accessor_prelude`).
///
/// Such a shape is not lifted by [`collect_view_flow_triggers`]: an erased view of its
/// by-value struct has the getter itself, not a value of it. Read from an object without
/// a static type (`crate::untyped_builds`) it is stored by reference all the same.
pub(crate) fn has_accessor_fields(mir: &Mir, interface: &smelt_mir::MirInterface) -> bool {
    mir.accessor_fields
        .iter()
        .any(|(owner, _)| *owner == interface.name)
}

/// The record classes whose instances are the keys of a `Map` (or
/// `WeakMap`) or the members of a `Set` (or `WeakSet`) the program spells.
///
/// Those collections compare an object key by identity (`SameValueZero`), so
/// `map.get(n)` finds the entry set with that same object and no other, even
/// one with equal fields. A by-value struct has no identity to compare (its
/// map did not even compile: `Node: SmeltKey` was unsatisfied), so each
/// such class is a reference class, and its handle implements
/// `SmeltKey` by `Rc` identity (`reference_storage`).
pub(crate) fn identity_keyed_classes(mir: &Mir) -> HashSet<Symbol> {
    let class_of = |ty: smelt_hir::TypeId| -> Option<Symbol> {
        let payload = match mir.types.get(ty) {
            Some(Type::Optional(inner, _)) => *inner,
            _ => ty,
        };
        match mir.types.get(payload) {
            Some(Type::Class { name, .. }) if is_record_type_symbol(mir, *name) => Some(*name),
            _ => None,
        }
    };
    mir.types
        .all()
        .iter()
        .filter_map(|ty| {
            if let Type::JsMap(key, _) = ty {
                class_of(*key)
            } else if let Type::Set(member) = ty {
                class_of(*member)
            } else {
                None
            }
        })
        .collect()
}

/// Whether `name` is a record type this crate declares: a class, or an object
/// shape (`interface` / lowered type literal). See [`class_name_of_local`].
pub(crate) fn is_record_type_symbol(mir: &Mir, name: Symbol) -> bool {
    mir.has_class(name)
        || mir
            .interfaces
            .iter()
            .any(|interface| interface.name == name)
}

/// Record classes whose method captures `this` into a closure.
///
/// A closure that captures the method receiver needs a shareable handle to the
/// same object (the resolver stored in `deferredTasks` is the canonical case),
/// which only the reference representation provides.
fn collect_self_capture_triggers(
    mir: &Mir,
    function: &MirFunction,
    references: &mut HashSet<Symbol>,
) {
    let (class, self_local) = match function.origin {
        HirOrigin::ClassMethod { class, .. } => {
            let Some(self_local) = function.params.first().copied() else {
                return;
            };
            (class, self_local)
        }
        // A CONSTRUCTOR whose instance escapes into a closure needs the same
        // handle. A class-field arrow (`status = (s) => { this.#status = s }`)
        // is initialized in the constructor and captures the instance under
        // construction, then mutates it long after the constructor returned.
        // With a by-value struct the closure mutates the constructor's cell and
        // the returned struct is a snapshot of it, so every write through such
        // an arrow is lost. The constructor's own direct writes stay excluded in
        // `collect_field_write_triggers` -- those really are construction; this
        // trigger is about the instance ESCAPING, which construction is not.
        HirOrigin::ClassConstructor { class, .. } => {
            let Some(self_local) = constructor_instance_local(mir, function, class) else {
                return;
            };
            (class, self_local)
        }
        // A static method or a free body has no instance to capture.
        HirOrigin::ClassStaticMethod { .. } | HirOrigin::Body(_) => return,
    };
    for block in &function.blocks {
        for statement in &block.statements {
            let Statement::Assign {
                value: Rvalue::Closure { captures, .. },
                ..
            } = statement
            else {
                continue;
            };
            if captures
                .iter()
                .any(|capture| operand_base_local(capture) == Some(self_local))
            {
                references.insert(class);
            }
        }
    }
}

/// Return the local a constructor builds its instance in (`this`).
///
/// A constructor's instance is a user binding (not a parameter, which is what
/// [`collect_self_capture_triggers`] uses for a method's receiver), so it is
/// identified by its type: the first user binding whose type is the class under
/// construction. That is the local a class-field arrow captures.
pub(crate) fn constructor_instance_local(
    mir: &Mir,
    function: &MirFunction,
    class: Symbol,
) -> Option<LocalId> {
    function
        .locals
        .iter()
        .enumerate()
        .filter(|(_, decl)| matches!(decl.kind, smelt_mir::LocalKind::UserBinding(_)))
        .filter_map(|(index, _)| u32::try_from(index).ok().map(LocalId))
        .find(|local| class_name_of_local(mir, function, *local) == Some(class))
}

/// Return the class symbol of a local's type, if the local is a *nominal class*.
///
/// Only classes declared in `mir.classes` can carry the handle representation;
/// interfaces and other structurally-typed records are also spelled
/// `Type::Class` internally but stay plain value structs, so they are excluded
/// here to avoid routing their field access through a nonexistent cell.
fn class_name_of_local(mir: &Mir, function: &MirFunction, local: LocalId) -> Option<Symbol> {
    class_name_of_decl(mir, &function.locals, local)
}

/// [`class_name_of_local`] over a body's own locals.
fn class_name_of_decl(
    mir: &Mir,
    locals: &[smelt_mir::LocalDecl],
    local: LocalId,
) -> Option<Symbol> {
    class_name_of_type(mir, locals.get(local.index())?.ty)
}

/// The record type `ty` is, if it is one this crate declares.
fn class_name_of_type(mir: &Mir, ty: smelt_hir::TypeId) -> Option<Symbol> {
    match mir.types.get(ty) {
        // An object *shape* — an `interface`, or an inline object type literal
        // lowered to a synthetic one — is emitted as a Rust struct exactly like a
        // value class, and is just as wrong by value once a field is written:
        // `const b = a; b.x = 1` must be visible through `a`. Shapes therefore
        // classify on the same rule as classes.
        Some(Type::Class { name, .. }) if is_record_type_symbol(mir, *name) => Some(*name),
        _ => None,
    }
}

/// Return the base local an operand reads from, ignoring field/index projection.
fn operand_base_local(operand: &Operand) -> Option<LocalId> {
    let place = match operand {
        Operand::Copy(place) | Operand::Move(place) => place,
        Operand::Const(_) => return None,
    };
    match place {
        Place::Local(local) => Some(*local),
        Place::Field { base, .. } | Place::Index { base, .. } => Some(*base),
        // A global-rooted place is an assignment target, never an operand, so
        // it names no local here.
        Place::Global { .. } => None,
    }
}
