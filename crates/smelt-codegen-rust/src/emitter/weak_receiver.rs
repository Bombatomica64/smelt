//! Closures stored on the instance they capture: the `Rc` cycle a class-field
//! arrow creates, and the rule that breaks it.
//!
//! # The cycle
//!
//! A class field initialized with an arrow function captures the instance under
//! construction (`json = (body) => this.render(body)`), and the arrow is then
//! stored IN that instance. JavaScript's collector reclaims the pair once the
//! instance is unreachable. A reference class is an `Rc<RefCell<Inner>>`
//! handle, so in the generated Rust the instance owns the closure and the
//! closure owns the instance: neither count ever reaches zero, and every such
//! instance leaks together with everything it reaches. Hono's `Context` has
//! seventeen of these fields and is built once per request, which made a
//! generated server leak its whole request graph on every request.
//!
//! # The rule
//!
//! A closure qualifies when, in the constructor of a reference class, it
//! captures the instance and its ONLY use is to be stored into a field of that
//! instance (`%t = closure [.., copy this, ..]; this.f = move %t`). Such a
//! closure captures the instance through `SmeltWeakReceiver` — a `Weak` to the
//! instance cell — and upgrades on each use. While the closure is reachable only
//! through its field, the instance is alive whenever the closure can run, so
//! the upgrade cannot fail and the behavior is exactly the strong capture's.
//!
//! The closure can stop being reachable only through its field in two ways,
//! and each restores a strong path to the instance:
//!
//! * the closure value is copied out of its field (`const f = c.json`, an
//!   argument, a callback registered elsewhere) and kept: when the LAST strong
//!   handle on the instance is dropped, the handle's `Drop` checks whether any
//!   such field's closure is still shared (`SmeltClosureShare`) and, if so,
//!   pins the instance for the rest of the program (`smelt_pin_receiver`),
//!   the lifetime a strong capture would have. Reads that are only called
//!   (`c.json(x)`, including through a temporary) are gone by then and pin
//!   nothing, so no read site has to be classified. The last handle may be of
//!   another type, a base class or a record the instance is seen as: it asks the
//!   instance ([`holds_others_closures`]);
//! * the instance is erased (`IntoSmeltUnknown`, the live callable-field
//!   getter): the erased value of each such field is wrapped to hold the
//!   instance strongly (`smelt_keep_receiver_alive`), so a callable read off the
//!   erased view keeps the instance alive as the arrow would. The erased object
//!   holding the instance does not make a cycle: the instance never holds its
//!   erasure;
//! * the field is overwritten while its closure is shared (only an erased-view
//!   write can do that, see the qualification below): the setter pins first.
//!
//! A field qualifies only when nothing but the constructor's single store
//! writes it, and its type is one whose closure the drop check can see (a
//! function, an optional function, a callable interface's `__smelt_call` slot,
//! or an erased value).
//!
//! A closure created INSIDE such a closure that also captures the instance gets
//! a strong capture (`SmeltWeakReceiver::clone`), because it may outlive the
//! call that created it (a promise continuation, a stored callback).
//!
//! The same rule covers a listener the constructor registers on an emitter
//! held in one of the instance's own fields (`this.em.on('data', () =>
//! this.n++)`): the instance owns the emitter, the emitter owns the
//! listener, the listener owns the instance. The listener captures the
//! instance weakly; it can run only when that emitter emits, and the emitter
//! is reachable without the instance only through another handle on it,
//! which the drop check sees (`SmeltClosureShare` of the emitter: its
//! listener list is shared) and answers by pinning, as for a copied field
//! closure. The field must be written only by that constructor, once.
//!
//! Anything else keeps the strong capture: a closure that is stored and also
//! passed elsewhere, one created outside the constructor, one stored into a
//! different object. Those are not proven cycle-only, so correctness wins and
//! they keep leaking as before (`docs/design/memory.md` lists them).

use crate::rust::RustExpr;
use crate::structural_views::cases::Method;
use smelt_stdlib::runtime_symbols::markers::SMELT_CALL;
use std::collections::{HashMap, HashSet};

use smelt_hir::Symbol;
use smelt_hir::Type;
use smelt_mir::{
    BasicBlock, ClosureId, FuncId, LocalDecl, LocalId, Mir, MirFunction, Operand, Place, Rvalue,
    Statement,
};

/// The closures that capture their receiver weakly, and the fields they live in.
#[derive(Debug, Default, Clone)]
pub(crate) struct WeakReceiverPlan {
    /// Closures whose capture of the constructed instance is weak.
    closures: HashSet<ClosureId>,
    /// `(class, field)` pairs initialized with such a closure.
    fields: HashSet<(Symbol, Symbol)>,
    /// Classes with at least one such field.
    classes: HashSet<Symbol>,
    /// Listener closures registered on an emitter they capture, with the
    /// enclosing body's emitter local (see [`listener_registrations`]).
    listeners: HashMap<ClosureId, LocalId>,
    /// Whether some weak field holds an emitter (see [`field_emitter_listeners`]).
    emitter_fields: bool,
    /// Methods bound to the record literal they were built in (see
    /// [`self_bound_record_methods`]), with the creating body's record local.
    record_methods: HashMap<ClosureId, LocalId>,
}

impl WeakReceiverPlan {
    /// Find every qualifying closure in `mir` (see the module docs).
    pub(crate) fn of(mir: &Mir, reference_classes: &HashSet<Symbol>) -> Self {
        let mut plan = Self::default();
        for class in &mir.classes {
            if !reference_classes.contains(&class.name) {
                continue;
            }
            let Some(constructor) = class.constructor else {
                continue;
            };
            let Some(function) = usize::try_from(constructor.0)
                .ok()
                .and_then(|index| mir.functions.get(index))
            else {
                continue;
            };
            let Some(instance) =
                crate::classify::constructor_instance_local(mir, function, class.name)
            else {
                continue;
            };
            for (closure, field) in stored_self_capturing_closures(&function.blocks, instance) {
                let Some(declared) = class
                    .fields
                    .iter()
                    .find(|candidate| candidate.name == field)
                else {
                    continue;
                };
                if closure_slot(mir, declared.ty).is_none()
                    || field_written_elsewhere(mir, constructor, class.name, field)
                {
                    continue;
                }
                plan.closures.insert(closure);
                plan.fields.insert((class.name, field));
                plan.classes.insert(class.name);
            }
            for (closure, field) in field_emitter_listeners(function, instance) {
                let Some(declared) = class
                    .fields
                    .iter()
                    .find(|candidate| candidate.name == field)
                else {
                    continue;
                };
                if !is_event_emitter(mir, declared.ty)
                    || field_written_elsewhere(mir, constructor, class.name, field)
                    || field_stores(function, instance, field) != 1
                {
                    continue;
                }
                plan.closures.insert(closure);
                plan.fields.insert((class.name, field));
                plan.classes.insert(class.name);
                plan.emitter_fields = true;
            }
        }
        for (closure, instance, class, field) in self_bound_record_methods(mir, reference_classes) {
            plan.closures.insert(closure);
            plan.record_methods.insert(closure, instance);
            plan.fields.insert((class, field));
            plan.classes.insert(class);
        }
        for function in &mir.functions {
            plan.listeners
                .extend(listener_registrations(&function.blocks));
        }
        for closure in &mir.closures {
            plan.listeners
                .extend(listener_registrations(&closure.blocks));
        }
        // A subclass constructor replays its base's initializer with the
        // subclass as the instance (the same closures, stored into the same
        // inherited fields), so a subclass of a class with weak fields has them
        // too and needs the same handle support.
        loop {
            let inherited = mir
                .classes
                .iter()
                .filter(|class| {
                    !plan.classes.contains(&class.name) && reference_classes.contains(&class.name)
                })
                .filter_map(|class| {
                    class
                        .base
                        .filter(|base| plan.classes.contains(base))
                        .map(|base| (class.name, base))
                })
                .collect::<Vec<_>>();
            if inherited.is_empty() {
                break;
            }
            for (class, base) in inherited {
                let inherited_fields = plan
                    .fields
                    .iter()
                    .filter(|(owner, _)| *owner == base)
                    .map(|(_, field)| (class, *field))
                    .collect::<Vec<_>>();
                plan.fields.extend(inherited_fields);
                plan.classes.insert(class);
            }
        }
        plan
    }

    /// Whether `class` has any weak-receiver field (and so the handle support).
    pub(crate) fn has_weak_fields(&self, class: Symbol) -> bool {
        self.classes.contains(&class)
    }

    /// Whether `closure` captures its receiver weakly.
    pub(crate) fn is_weak_closure(&self, closure: ClosureId) -> bool {
        self.closures.contains(&closure)
    }

    /// Whether `field` of `class` holds a weak-receiver closure.
    pub(crate) fn is_weak_field(&self, class: Symbol, field: Symbol) -> bool {
        self.fields.contains(&(class, field))
    }

    /// The record local a method bound to its record literal captures
    /// weakly, if `closure` is such a method.
    pub(crate) fn bound_record_local(&self, closure: ClosureId) -> Option<LocalId> {
        self.record_methods.get(&closure).copied()
    }

    /// The emitter local a listener closure captures weakly, if it does.
    pub(crate) fn weak_listener_emitter(&self, closure: ClosureId) -> Option<LocalId> {
        self.listeners.get(&closure).copied()
    }

    /// Whether `capture` of closure `closure`, built in `function`, is the
    /// weak capture of the instance (or record literal) the closure is stored
    /// on: the record a bound method captures, or a constructor's instance.
    pub(crate) fn captures_receiver_weakly(
        &self,
        mir: &Mir,
        function: &MirFunction,
        closure: ClosureId,
        capture: &smelt_mir::MirClosureCapture,
    ) -> bool {
        if !self.is_weak_closure(closure) {
            return false;
        }
        if let Some(record) = self.bound_record_local(closure) {
            return record == capture.source_local;
        }
        let ty = usize::try_from(capture.source_local.0)
            .ok()
            .and_then(|index| function.locals.get(index))
            .map(|local| local.ty);
        let Some(Type::Class { name, .. }) = ty.and_then(|declared| mir.types.get(declared)) else {
            return false;
        };
        self.has_weak_fields(*name)
            && crate::classify::constructor_instance_local(mir, function, *name)
                == Some(capture.source_local)
    }

    /// Whether any class in the program has a weak-receiver field.
    pub(crate) fn is_empty(&self) -> bool {
        self.classes.is_empty()
    }

    /// Whether some weak field holds an emitter, so the prelude needs the
    /// emitter's share check.
    pub(crate) fn has_emitter_fields(&self) -> bool {
        self.emitter_fields
    }
}

/// Where the closure of a field of type `ty` lives, for the drop-time check.
///
/// `Some("")` for a value the check reads directly (a function, an optional
/// function, an erased value, an emitter holding the listener), `Some(".__smelt_call")`
/// for a callable interface's call slot, `None` for a type the check cannot see into.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "single-shape recogniser: only a function, an optional function or a callable record holds a closure slot"
)]
pub(crate) fn closure_slot(mir: &Mir, ty: smelt_hir::TypeId) -> Option<&'static str> {
    match mir.types.get(ty)? {
        Type::Function(_) | Type::Unknown => Some(""),
        Type::Optional(inner, _) if matches!(mir.types.get(*inner), Some(Type::Function(_))) => {
            Some("")
        }
        Type::Class { .. } if is_event_emitter(mir, ty) => Some(""),
        Type::Class { name, .. } => {
            let call = |field: &smelt_mir::MirField| {
                mir.names
                    .get(field.name)
                    .or_else(|| mir.symbols.get(field.name))
                    == Some(SMELT_CALL)
            };
            let has_call = mir
                .interfaces
                .iter()
                .any(|interface| interface.name == *name && interface.fields.iter().any(call))
                || mir
                    .classes
                    .iter()
                    .any(|class| class.name == *name && class.fields.iter().any(call));
            has_call.then_some(".__smelt_call")
        }
        _ => None,
    }
}

/// Whether anything other than `constructor` writes `field` of `class`.
///
/// Every function and closure body is scanned for a store into that field of
/// a local of the class type.
fn field_written_elsewhere(mir: &Mir, constructor: FuncId, class: Symbol, field: Symbol) -> bool {
    let writes = |locals: &[LocalDecl], blocks: &[BasicBlock]| {
        blocks.iter().any(|block| {
            block.statements.iter().any(|statement| {
                let Statement::AssignPlace { place: Place::Field { base, field: written }, .. } = statement else {
                    return false;
                };
                *written == field
                    && usize::try_from(base.0)
                        .ok()
                        .and_then(|index| locals.get(index))
                        .is_some_and(|decl| matches!(mir.types.get(decl.ty), Some(Type::Class { name, .. }) if *name == class))
            })
        })
    };
    mir.functions
        .iter()
        .any(|function| function.id != constructor && writes(&function.locals, &function.blocks))
        || mir
            .closures
            .iter()
            .any(|closure| writes(&closure.locals, &closure.blocks))
}

/// The closures in `function` that capture `instance` and are only stored into
/// one of its fields, with that field.
fn stored_self_capturing_closures(
    blocks: &[BasicBlock],
    instance: LocalId,
) -> Vec<(ClosureId, Symbol)> {
    let mut found = Vec::new();
    for block in blocks {
        for statement in &block.statements {
            let Statement::Assign {
                dest,
                value: Rvalue::Closure { id, captures },
            } = statement
            else {
                continue;
            };
            if *dest == instance
                || !captures
                    .iter()
                    .any(|capture| operand_is_local(capture, instance))
            {
                continue;
            }
            if let Some(field) = only_use_is_field_store(blocks, *dest, instance) {
                found.push((*id, field));
            }
        }
    }
    found
}

/// Methods bound to the record literal they belong to: `(closure, record
/// local, record type, field)`.
///
/// The record form of a constructor's self-capturing field closure. An object
/// literal whose method reads its own `this` is built into a local and has the
/// method, which captures that local, stored into its field right after
/// (`smelt-frontend-ts` `lowering::expr::bound_methods`):
///
/// ```text
/// %o = { .., "inc": <placeholder> }        // a record of reference type R
/// %c = closure [.., copy %o, ..]
/// %o.inc = move %c                          // the closure's only use
/// ```
///
/// Any body (a function or a closure) qualifies, for any local of a reference
/// record type assigned once, by a record literal. The field must be written
/// nowhere else in the program: every store into it is such a bound method.
fn self_bound_record_methods(
    mir: &Mir,
    reference_classes: &HashSet<Symbol>,
) -> Vec<(ClosureId, LocalId, Symbol, Symbol)> {
    let mut found = Vec::new();
    let bodies = mir
        .functions
        .iter()
        .map(|function| (function.locals.as_slice(), function.blocks.as_slice()))
        .chain(
            mir.closures
                .iter()
                .map(|closure| (closure.locals.as_slice(), closure.blocks.as_slice())),
        );
    for (locals, blocks) in bodies {
        let statements = || blocks.iter().flat_map(|block| block.statements.iter());
        for statement in statements() {
            let Statement::Assign {
                dest: record,
                value: Rvalue::Dict(..),
            } = statement
            else {
                continue;
            };
            let Some(Type::Class { name: class, .. }) = usize::try_from(record.0)
                .ok()
                .and_then(|index| locals.get(index))
                .and_then(|decl| mir.types.get(decl.ty))
            else {
                continue;
            };
            if !reference_classes.contains(class)
                || statements()
                    .filter(
                        |other| matches!(other, Statement::Assign { dest, .. } if dest == record),
                    )
                    .count()
                    != 1
            {
                continue;
            }
            found.extend(
                stored_self_capturing_closures(blocks, *record)
                    .into_iter()
                    .map(|(closure, field)| (closure, *record, *class, field)),
            );
        }
    }
    // A field some other store writes too keeps the strong capture: the
    // drop-time check reads the field as the bound method's.
    let bound_stores = |class: Symbol, field: Symbol| {
        found
            .iter()
            .filter(|(_, _, owner, written)| *owner == class && *written == field)
            .count()
    };
    found
        .iter()
        .filter(|(_, _, class, field)| {
            record_field_stores(mir, *class, *field) == bound_stores(*class, *field)
        })
        .copied()
        .collect()
}

/// How many stores anywhere in the program write `field` of a local of
/// record or class type `class`.
fn record_field_stores(mir: &Mir, class: Symbol, field: Symbol) -> usize {
    let count = |locals: &[LocalDecl], blocks: &[BasicBlock]| {
        blocks
            .iter()
            .flat_map(|block| block.statements.iter())
            .filter(|statement| {
                let Statement::AssignPlace { place: Place::Field { base, field: written }, .. } = statement else {
                    return false;
                };
                *written == field
                    && usize::try_from(base.0)
                        .ok()
                        .and_then(|index| locals.get(index))
                        .is_some_and(|decl| matches!(mir.types.get(decl.ty), Some(Type::Class { name, .. }) if *name == class))
            })
            .count()
    };
    mir.functions
        .iter()
        .map(|function| count(&function.locals, &function.blocks))
        .chain(
            mir.closures
                .iter()
                .map(|closure| count(&closure.locals, &closure.blocks)),
        )
        .sum()
}

/// Listener closures registered on an emitter they capture.
///
/// The second shape of the same cycle: `req.on('end', () => use(req))` stores
/// the closure in `req`'s listener list while the closure owns `req`. A
/// listener only runs when its emitter emits, so it never needs to keep the
/// emitter alive, and the runtime models no API that hands a registered
/// listener back out (`listeners()`/`rawListeners()`). A closure qualifies when
/// its ONLY use is to be registered with `on`/`once` on a local it captures,
/// and its body builds no closure of its own (a nested closure could take the
/// emitter somewhere that outlives it).
fn listener_registrations(blocks: &[BasicBlock]) -> Vec<(ClosureId, LocalId)> {
    let statements = || blocks.iter().flat_map(|block| block.statements.iter());
    let mut found = Vec::new();
    for statement in statements() {
        let Statement::Assign {
            dest,
            value: Rvalue::Closure { id, captures },
        } = statement
        else {
            continue;
        };
        let registration = statements().find_map(|candidate| {
            let Statement::Assign {
                value:
                    Rvalue::EventEmitterOp {
                        op: smelt_hir::EventEmitterOp::On | smelt_hir::EventEmitterOp::Once,
                        emitter: receiver,
                        args,
                    },
                ..
            } = candidate
            else {
                return None;
            };
            let (Operand::Copy(Place::Local(receiver_local))
            | Operand::Move(Place::Local(receiver_local))) = receiver
            else {
                return None;
            };
            (args
                .get(1)
                .is_some_and(|listener| operand_is_local(listener, *dest)))
            .then_some(*receiver_local)
        });
        let Some(emitter) = registration else {
            continue;
        };
        let uses = statements()
            .filter(|candidate| {
                candidate
                    .value()
                    .is_some_and(|value| value.reads_local(*dest))
            })
            .count()
            .saturating_add(
                blocks
                    .iter()
                    .filter(|block| {
                        block
                            .terminator
                            .as_ref()
                            .is_some_and(|terminator| terminator.reads_local(*dest))
                    })
                    .count(),
            );
        if uses == 1
            && captures
                .iter()
                .any(|capture| operand_is_local(capture, emitter))
        {
            found.push((*id, emitter));
        }
    }
    found
}

/// Whether `ty` is Node's `EventEmitter` (the runtime's `SmeltEventEmitter`).
fn is_event_emitter(mir: &Mir, ty: smelt_hir::TypeId) -> bool {
    matches!(mir.types.get(ty), Some(Type::Class { name, .. })
        if crate::stdlib::stdlib_class_of_class_symbol(mir, *name)
            == Some(smelt_stdlib::StdlibClass::EventEmitter))
}

/// How many statements of `function` store into `field` of `instance`.
fn field_stores(function: &MirFunction, instance: LocalId, field: Symbol) -> usize {
    function
        .blocks
        .iter()
        .flat_map(|block| block.statements.iter())
        .filter(|statement| {
            matches!(statement, Statement::AssignPlace { place: Place::Field { base, field: written }, .. }
                if *base == instance && *written == field)
        })
        .count()
}

/// Listener closures registered on an emitter held in a field of `instance`.
///
/// The third shape of the cycle (see the module docs): in the constructor,
/// `%c = closure [.., copy this, ..]; on(copy this.F, evt, move %c)` (or with
/// `this.F` read into a local first), where registering is the closure's only
/// use. Returns each closure with the field `F`.
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "shape recogniser: only a field read of the instance and an on/once registration qualify"
)]
fn field_emitter_listeners(function: &MirFunction, instance: LocalId) -> Vec<(ClosureId, Symbol)> {
    let statements = || {
        function
            .blocks
            .iter()
            .flat_map(|block| block.statements.iter())
    };
    // The locals that hold a field of the instance, with that field.
    let field_reads: HashMap<LocalId, Symbol> = statements()
        .filter_map(|statement| match statement {
            Statement::Assign {
                dest,
                value:
                    Rvalue::Use(
                        Operand::Copy(Place::Field { base, field })
                        | Operand::Move(Place::Field { base, field }),
                    ),
            } if *base == instance => Some((*dest, *field)),
            _ => None,
        })
        .collect();
    let mut found = Vec::new();
    for statement in statements() {
        let Statement::Assign {
            dest,
            value: Rvalue::Closure { id, captures },
        } = statement
        else {
            continue;
        };
        if !captures
            .iter()
            .any(|capture| operand_is_local(capture, instance))
        {
            continue;
        }
        let registered_on = statements().find_map(|candidate| {
            let Statement::Assign {
                value:
                    Rvalue::EventEmitterOp {
                        op: smelt_hir::EventEmitterOp::On | smelt_hir::EventEmitterOp::Once,
                        emitter: Operand::Copy(place) | Operand::Move(place),
                        args,
                    },
                ..
            } = candidate
            else {
                return None;
            };
            if !args
                .get(1)
                .is_some_and(|listener| operand_is_local(listener, *dest))
            {
                return None;
            }
            // The emitter operand is the field place itself, or a local the
            // field was read into.
            match place {
                Place::Field { base, field } if *base == instance => Some(*field),
                Place::Local(emitter) => field_reads.get(emitter).copied(),
                _ => None,
            }
        });
        let Some(field) = registered_on else {
            continue;
        };
        if local_uses(&function.blocks, *dest) == 1 {
            found.push((*id, field));
        }
    }
    found
}

/// How many statements and terminators in `blocks` read `local`.
fn local_uses(blocks: &[BasicBlock], local: LocalId) -> usize {
    let statements = blocks
        .iter()
        .flat_map(|block| block.statements.iter())
        .filter(|statement| {
            statement
                .value()
                .is_some_and(|value| value.reads_local(local))
        })
        .count();
    let terminators = blocks
        .iter()
        .filter(|block| {
            block
                .terminator
                .as_ref()
                .is_some_and(|terminator| terminator.reads_local(local))
        })
        .count();
    statements.saturating_add(terminators)
}

/// Whether `operand` reads exactly the local `local` (not a projection of it).
fn operand_is_local(operand: &Operand, local: LocalId) -> bool {
    matches!(operand, Operand::Copy(Place::Local(candidate)) | Operand::Move(Place::Local(candidate)) if *candidate == local)
}

/// The field of `instance` that `holder` is stored into, when that store is the
/// ONLY use of `holder` anywhere in `function`.
fn only_use_is_field_store(
    blocks: &[BasicBlock],
    holder: LocalId,
    instance: LocalId,
) -> Option<Symbol> {
    let mut store = None;
    let mut uses = 0usize;
    for block in blocks {
        for statement in &block.statements {
            // Reassigned: the closure is not the only value it holds.
            if let Statement::Assign { dest, value } = statement
                && *dest == holder
                && !matches!(value, Rvalue::Closure { .. })
            {
                return None;
            }
            if statement.reads_local(holder) {
                uses = uses.saturating_add(1);
                if let Statement::AssignPlace {
                    place: Place::Field { base, field },
                    value:
                        Rvalue::Use(operand)
                        | Rvalue::AccessorFunction {
                            function: operand, ..
                        },
                } = statement
                    && *base == instance
                    && operand_is_local(operand, holder)
                {
                    store = Some(*field);
                }
            }
        }
        if block
            .terminator
            .as_ref()
            .is_some_and(|terminator| terminator.reads_local(holder))
        {
            uses = uses.saturating_add(1);
        }
    }
    if uses == 1 { store } else { None }
}

/// The runtime support every program with a weak-receiver field carries.
///
/// A class-field arrow lives in the instance it captures, so a strong capture
/// is an `Rc` cycle keeping both alive forever. The closure is only reachable
/// through its field, and every other path to it pins or keeps the instance
/// alive, so whenever it runs the instance is alive and the upgrade succeeds.
///
/// `SmeltWeakReceiver::clone` is deliberately inherent rather than `Clone`: a
/// nested closure's capture prelude is `let c = c.clone();` for every capture
/// kind, and this is the one kind whose copy must change strength. The copy is
/// strong because a closure created while this one runs (a promise
/// continuation, a stored callback) can outlive every other handle on the
/// receiver.
///
/// `SmeltReceiverRef` hands out the handle itself from `borrow`/`borrow_mut`,
/// so `(*capture.smelt_receiver_cell().borrow_mut())` reads as it does for a
/// strongly captured `this`, for one refcount and no allocation; the handle's
/// own cell does the interior borrowing.
///
/// `SmeltClosureShare` is read by a weak-receiver class's `Drop` when its last
/// strong handle goes: a closure someone else still holds can still run, so
/// the instance is pinned. `smelt_pin_receiver` leaks one strong handle, which
/// is exactly the lifetime a strong capture would have had, with no table to
/// maintain.
///
/// These explanations live here rather than in the string below so that the
/// text pasted into each generated crate stays short.
const PRELUDE: &str = r#"/// A reference-class handle seen through its shared cell (see `SmeltWeakReceiver`).
trait SmeltReferenceHandle: Clone + 'static {
    type Cell: ?Sized;
    fn smelt_handle_cell(&self) -> &::std::rc::Rc<Self::Cell>;
    fn smelt_from_handle_cell(cell: ::std::rc::Rc<Self::Cell>) -> Self;
}

/// The instance a closure stored on it captures, held weakly.
enum SmeltWeakReceiver<H: SmeltReferenceHandle> {
    Weak(::std::rc::Weak<H::Cell>),
    Strong(H),
}

impl<H: SmeltReferenceHandle> SmeltWeakReceiver<H> {
    fn new(receiver: &H) -> Self { Self::Weak(::std::rc::Rc::downgrade(receiver.smelt_handle_cell())) }
    fn smelt_receiver(&self) -> H {
        match self {
            Self::Weak(cell) => H::smelt_from_handle_cell(cell.upgrade().expect("a closure stored on an instance ran after the instance was dropped")),
            Self::Strong(receiver) => receiver.clone(),
        }
    }
    fn smelt_receiver_cell(&self) -> SmeltReceiverRef<H> { SmeltReceiverRef(self.smelt_receiver()) }
    #[allow(clippy::should_implement_trait)]
    fn clone(&self) -> Self { Self::Strong(self.smelt_receiver()) }
}

/// Whether the closure held in a weak-receiver field is shared beyond the field.
trait SmeltClosureShare { fn smelt_closure_shared(&self) -> bool; }

impl<F: ?Sized> SmeltClosureShare for ::std::rc::Rc<F> {
    fn smelt_closure_shared(&self) -> bool { ::std::rc::Rc::strong_count(self) > 1 }
}

impl<T: SmeltClosureShare> SmeltClosureShare for Option<T> {
    fn smelt_closure_shared(&self) -> bool { self.as_ref().is_some_and(SmeltClosureShare::smelt_closure_shared) }
}

/// An upgraded weak receiver, read the way a shared capture cell is read.
struct SmeltReceiverRef<H>(H);

impl<H> SmeltReceiverRef<H> {
    #[allow(dead_code)]
    fn borrow(&self) -> &H { &self.0 }
    #[allow(dead_code)]
    fn borrow_mut(&mut self) -> &mut H { &mut self.0 }
}

/// Keep `receiver` alive for the rest of the program.
#[allow(dead_code)]
fn smelt_pin_receiver<H: SmeltReferenceHandle>(receiver: &H) {
    ::std::mem::forget(::std::rc::Rc::clone(receiver.smelt_handle_cell()));
}"#;

/// The erasure-side helper, emitted only with the erased runtime.
///
/// A callable read off an erased view can outlive the view and the instance's
/// other handles, so its erased value carries a strong handle the way the
/// arrow's own capture would. It is the same JavaScript function: it shares
/// the field value's identity, and through it its `length` and properties.
const UNKNOWN_PRELUDE: &str = r#"/// An erased field value is shared when its callable (or its object) is.
impl SmeltClosureShare for SmeltUnknown {
    fn smelt_closure_shared(&self) -> bool {
        match self {
            SmeltUnknown::Function(function) => ::std::rc::Rc::strong_count(function) > 1,
            SmeltUnknown::Object(object) => ::std::rc::Rc::strong_count(&object.store) > 1 || "__smelt_call".with_js_key(|key| object.store.borrow().get(key.units()).is_some_and(|call| matches!(call, SmeltUnknown::Function(function) if ::std::rc::Rc::strong_count(function) > 1))),
            _ => false,
        }
    }
}

/// The erased value of a weak-receiver field, holding its instance strongly.
#[allow(dead_code)]
fn smelt_keep_receiver_alive<H: SmeltReferenceHandle>(erased: SmeltUnknown, receiver: &H) -> SmeltUnknown {
    let wrap = |function: ::std::rc::Rc<dyn Fn(Vec<SmeltUnknown>) -> Result<SmeltUnknown, Box<dyn std::error::Error>>>| -> SmeltUnknown {
        let keep = receiver.clone();
        let inner = function.clone();
        let kept: ::std::rc::Rc<dyn Fn(Vec<SmeltUnknown>) -> Result<SmeltUnknown, Box<dyn std::error::Error>>> = ::std::rc::Rc::new(move |args: Vec<SmeltUnknown>| { let _ = &keep; inner(args) });
        smelt_link_function_identity(&kept, &function);
        SmeltUnknown::Function(kept)
    };
    match erased {
        SmeltUnknown::Function(function) => wrap(function),
        // A callable-interface field erases to a FRESH `{ __smelt_call, .. }`
        // object per erasure, so its call slot is rewrapped in place.
        SmeltUnknown::Object(object) => { if let Some(SmeltUnknown::Function(function)) = object.get("__smelt_call") { object.insert("__smelt_call".to_owned(), wrap(function)); } SmeltUnknown::Object(object) }
        other => other,
    }
}"#;

/// A runtime type that can hold a closure over the instance, and so needs to say
/// whether another handle shares that closure.
#[derive(Clone, Copy)]
pub(crate) enum ShareCheck {
    /// `SmeltErasedFunction`.
    ErasedFunction,
    /// An emitter field: its listener list is shared when any other handle on the
    /// emitter exists, and only through such a handle can a listener run without
    /// the instance.
    Emitter,
    /// A literal's getter and setter.
    Accessor,
    /// A method at an optional field stored with its presence.
    Presence,
}

impl ShareCheck {
    /// Its `SmeltClosureShare` impl.
    const fn source(self) -> &'static str {
        match self {
            Self::ErasedFunction => {
                "impl SmeltClosureShare for SmeltErasedFunction { fn smelt_closure_shared(&self) -> bool { ::std::rc::Rc::strong_count(&self.callback) > 1 } }"
            }
            Self::Emitter => {
                "impl SmeltClosureShare for SmeltEventEmitter { fn smelt_closure_shared(&self) -> bool { ::std::rc::Rc::strong_count(&self.listeners) > 1 } }"
            }
            Self::Accessor => {
                "impl<T> SmeltClosureShare for SmeltAccessor<T> { fn smelt_closure_shared(&self) -> bool { match self { Self::Value(_) | Self::Absent(_) => false, Self::Getter(getter, _) => getter.smelt_closure_shared(), Self::Property(getter, setter) => getter.smelt_closure_shared() || setter.smelt_closure_shared() } } }"
            }
            Self::Presence => {
                "impl<T: SmeltClosureShare> SmeltClosureShare for SmeltPresence<T> { fn smelt_closure_shared(&self) -> bool { matches!(self, Self::Present(Some(closure)) if closure.smelt_closure_shared()) } }"
            }
        }
    }
}

/// Emit the weak-receiver runtime; `needs_unknown` adds the erasure helpers,
/// `checks` names the runtime types the program uses that can hold a closure.
pub(crate) fn emit_prelude(
    writer: &mut crate::rust::CodeWriter,
    needs_unknown: bool,
    checks: impl IntoIterator<Item = ShareCheck>,
) {
    for line in PRELUDE.lines() {
        writer.line(line);
    }
    writer.blank_line();
    if needs_unknown {
        for line in UNKNOWN_PRELUDE.lines() {
            writer.line(line);
        }
        writer.blank_line();
    }
    for check in checks {
        writer.line(check.source());
        writer.blank_line();
    }
}

/// The method of a generated trait that says whether a closure stored on the
/// object behind the handle is still held elsewhere.
const SHARED_CLOSURES: &str = "smelt_closures_shared";

/// Whether a closure stored in a weak field of the record `record` is shared, its
/// cell being `cell`; `None` when it has no such field.
fn shared_closures_text(
    mir: &Mir,
    context: &super::EmitContext,
    record: Symbol,
    cell: &str,
) -> Option<String> {
    let plan = context.weak_receivers();
    if !plan.has_weak_fields(record) {
        return None;
    }
    let shared = crate::classify::record_fields(mir, record)
        .iter()
        .filter(|field| plan.is_weak_field(record, field.name))
        .map(|field| {
            let slot = if crate::accessor_prelude::is_accessor_field(mir, record, field.name) {
                ""
            } else {
                closure_slot(mir, field.ty).unwrap_or("")
            };
            format!(
                "smelt_inner.{}{slot}.smelt_closure_shared()",
                context.names().field(mir, field.name)
            )
        })
        .collect::<Vec<_>>()
        .join(" || ");
    Some(format!("{cell}.map_or(true, |smelt_inner| {shared})"))
}

/// Whether a handle of the record type `name` may hold an object with weak fields
/// `name` does not know: one of a subclass, or one seen as `name`. The handle then
/// asks the object (see [`drop_impl_text`]).
pub(crate) fn holds_others_closures(mir: &Mir, context: &super::EmitContext, name: Symbol) -> bool {
    let plan = context.weak_receivers();
    if plan.is_empty() {
        return false;
    }
    let polymorphic = context.polymorphic_classes();
    if polymorphic.contains(&name) {
        return plan.fields.iter().any(|(class, field)| {
            !plan.is_weak_field(name, *field)
                && crate::class_polymorphism::polymorphic_ancestors(mir, polymorphic, *class)
                    .contains(&name)
        });
    }
    let views = context.structural_views();
    views.is_target(name)
        && std::iter::once(&name)
            .chain(views.implementors(name))
            .any(|record| plan.has_weak_fields(*record))
}

/// [`SHARED_CLOSURES`] as the trait of the record type `name` declares it, when
/// [`holds_others_closures`]: an object without such fields shares none.
pub(crate) fn closure_check_declaration(
    mir: &Mir,
    context: &super::EmitContext,
    name: Symbol,
) -> Option<Method> {
    holds_others_closures(mir, context, name).then(|| {
        Method::new(
            format!("fn {SHARED_CLOSURES}(&self) -> bool"),
            "false".to_owned(),
        )
    })
}

/// [`SHARED_CLOSURES`] as the cell of `record`, which `borrowed` tries to borrow, answers it in the trait of `owner`,
/// when that one declares it.
pub(crate) fn closure_check_impl(
    mir: &Mir,
    context: &super::EmitContext,
    (owner, record): (Symbol, Symbol),
    borrowed: &str,
) -> Option<Method> {
    if !holds_others_closures(mir, context, owner) {
        return None;
    }
    let shared = shared_closures_text(mir, context, record, borrowed)?;
    Some(Method::new(
        format!("fn {SHARED_CLOSURES}(&self) -> bool"),
        shared,
    ))
}

/// The `Drop` of the handle of the record type `declared`, when an object behind it
/// has weak-receiver fields.
///
/// Only the LAST strong handle checks: while any other handle exists the instance
/// is alive anyway. A handle whose object may have been built as another type asks
/// the object, which knows its own fields. `type_params` is the struct's own
/// (unbounded) generic list: a `Drop` impl may not add bounds, which is also why
/// the pin leaks a handle rather than storing it in a table.
pub(crate) fn drop_impl_text(
    mir: &Mir,
    context: &super::EmitContext,
    declared: Symbol,
    (name, type_params, type_args): (&str, &str, &str),
    release: bool,
) -> Option<String> {
    let (counted, another) = if context.structural_views().is_closed(declared) {
        ("self.0.smelt_handles()", "self.0.clone()")
    } else {
        (
            "::std::rc::Rc::strong_count(&self.0)",
            "::std::rc::Rc::clone(&self.0)",
        )
    };
    let shared = if holds_others_closures(mir, context, declared) {
        format!("self.0.{SHARED_CLOSURES}()")
    } else {
        shared_closures_text(mir, context, declared, "self.0.try_borrow()")?
    };
    // A cycle-collector root also releases a candidate
    // (`crate::cycle_collection`): the pin above only acts at the last handle.
    let release_text = if release {
        format!(" {}", crate::cycle_collection::RELEASE_STATEMENT)
    } else {
        String::new()
    };
    Some(format!(
        "impl{type_params} Drop for {name}{type_args} {{ fn drop(&mut self) {{ if {counted} == 1 {{ let smelt_shared = {shared}; if smelt_shared {{ ::std::mem::forget({another}); }} }}{release_text} }} }}"
    ))
}

/// The `SmeltReferenceHandle` impl of the view target `name` whose handle holds an enum
/// (`crate::structural_views::cases`). The closures are the methods of a literal bound to
/// it ([`self_bound_record_methods`]), so the receiver is an object of the target itself.
pub(crate) fn case_handle_impl_text(name: &str) -> String {
    let own = |cell: &str| crate::structural_views::cases::case_text(name, name, cell);
    format!(
        "impl SmeltReferenceHandle for {name} {{ type Cell = {record_cell}; #[allow(unreachable_patterns)] fn smelt_handle_cell(&self) -> &::std::rc::Rc<Self::Cell> {{ match &self.0 {{ {} => cell, _ => unreachable!(\"a bound method is of an object of its own record\") }} }} fn smelt_from_handle_cell(cell: ::std::rc::Rc<Self::Cell>) -> Self {{ Self({}) }} }}",
        own("cell"),
        own("cell"),
        record_cell = crate::record_cell::cell_type(&name, "")
    )
}

/// The `SmeltReferenceHandle` impl of one reference class with weak fields;
/// `cell` is the type its `Rc` holds (`RefCell<NameInner>`, or the cell trait
/// object of a polymorphic class, see `crate::class_polymorphism`).
pub(crate) fn handle_impl_text(
    name: &str,
    impl_generics: &str,
    type_args: &str,
    cell: &str,
) -> String {
    format!(
        "impl{impl_generics} SmeltReferenceHandle for {name}{type_args} {{ type Cell = {cell}; fn smelt_handle_cell(&self) -> &::std::rc::Rc<Self::Cell> {{ &self.0 }} fn smelt_from_handle_cell(cell: ::std::rc::Rc<Self::Cell>) -> Self {{ Self(cell) }} }}"
    )
}

/// The capture-prelude line of a weak-receiver capture named `name`.
///
/// `shared` says whether the instance binding already lives in a shared
/// capture cell (`smelt_capture_<name>`) or is a plain binding.
pub(crate) fn capture_prelude_text(name: &str, source: &str, shared: bool) -> String {
    if shared {
        format!(
            "let smelt_capture_{name} = SmeltWeakReceiver::new(&*smelt_capture_{name}.borrow());"
        )
    } else {
        format!("let smelt_capture_{name} = SmeltWeakReceiver::new(&{source});")
    }
}

impl super::FunctionEmitter<'_> {
    /// Whether `capture` of closure `closure` is the weak capture of the
    /// emitter the closure is registered on (see [`listener_registrations`]).
    ///
    /// Only emitter types with a weak handle qualify (`SmeltEmitterHandle`).
    pub(super) fn is_weak_emitter_capture(
        &self,
        closure: ClosureId,
        capture: &smelt_mir::MirClosureCapture,
    ) -> bool {
        if self.context.weak_receivers().weak_listener_emitter(closure)
            != Some(capture.source_local)
        {
            return false;
        }
        if self
            .mir
            .closures
            .get(usize::try_from(closure.0).unwrap_or(usize::MAX))
            .is_none_or(|body| {
                body.blocks.iter().any(|block| {
                    block.statements.iter().any(|statement| {
                        matches!(
                            statement,
                            Statement::Assign {
                                value: Rvalue::Closure { .. },
                                ..
                            }
                        )
                    })
                })
            })
        {
            return false;
        }
        self.local_decl(capture.source_local)
            .ok()
            .and_then(|local| {
                self.rust_type(
                    local.ty,
                    false,
                    &crate::type_substitution::TypeSubstitution::erased(),
                )
                .ok()
            })
            .is_some_and(|text| {
                matches!(text.as_str(), "SmeltEventEmitter" | "SmeltIncomingMessage")
            })
    }

    /// Whether `field` of the class this function belongs to is a
    /// weak-receiver field.
    pub(super) fn weak_receiver_field(&self, field: Symbol) -> bool {
        let class = match self.function.origin {
            smelt_mir::HirOrigin::ClassMethod { class, .. }
            | smelt_mir::HirOrigin::ClassConstructor { class, .. } => class,
            // A static method or a free body has no instance fields.
            smelt_mir::HirOrigin::ClassStaticMethod { .. } | smelt_mir::HirOrigin::Body(_) => {
                return false;
            }
        };
        self.context.weak_receivers().is_weak_field(class, field)
    }

    /// Whether `capture` of closure `closure` is the weak capture of the
    /// instance the closure is stored on (see the module docs).
    pub(super) fn is_weak_receiver_capture(
        &self,
        closure: ClosureId,
        capture: &smelt_mir::MirClosureCapture,
    ) -> bool {
        self.context.weak_receivers().captures_receiver_weakly(
            self.mir,
            self.function,
            closure,
            capture,
        )
    }
}

/// The capture-prelude line of a weak emitter capture named `name`.
pub(crate) fn emitter_prelude_text(name: &str, source: &str) -> String {
    format!("let smelt_weak_{name} = SmeltWeakEmitter::new(&{source});")
}

/// How a weak emitter capture named `name` is read inside the listener body.
pub(crate) fn emitter_access_expr(name: &str) -> RustExpr {
    RustExpr::opaque(format!("smelt_weak_{name}.smelt_emitter()"))
}
