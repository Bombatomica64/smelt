//! Which frames must clear the receiver channel at entry.
//!
//! JavaScript passes `this` to each call like a hidden argument. The runtime
//! models it with a dynamically scoped channel: a call that names a receiver
//! installs it (`smelt_push_this`, or `smelt_push_binding` for one that the frame
//! was itself given), and a guard puts back what was there when the call ends, by
//! a throw too. A frame whose body reads `this` takes the receiver as its first
//! act and leaves `undefined`. Any other call installs nothing: what it calls must
//! find `undefined`.
//!
//! So the channel holds a receiver only from the install to the entry of the
//! function it is for, if every function that can be entered so takes it or
//! clears it (`smelt_reset_this()`). A hand port has no channel, and most frames
//! need neither. A frame clears the channel when all of this holds:
//!
//! 1. a call that installs a receiver can enter it. A function called by name
//!    cannot be entered so, nor a callback handed straight to `items.map(..)`;
//! 2. it does not take the receiver;
//! 3. it can hand the receiver on: it calls, without installing one, a value or
//!    code that is not known, or a function that takes the channel's receiver or
//!    hands it on in turn.
//!
//! [`entered`] finds both sets. `proofs/src/Receiver.antt` proves that a function
//! which reads `this` then finds what its own call supplied.

mod entered;

use std::collections::HashSet;

pub use entered::ClearingFrames;
use smelt_hir::{ClosureThis, Symbol, Type};

use crate::traversal::MirBody;
use crate::{
    BasicBlock, Callee, HirOrigin, Mir, MirClosure, MirFunction, Operand, Place, Rvalue, Statement,
    Terminator,
};

/// Whether `blocks` read the `this` of the frame they belong to.
///
/// A `Rvalue::ThisRead`, `RequirePromiseReceiver` or `BindOwnThis` does, and
/// so does an ARROW created there that reads it (at any depth of arrows). Such
/// a frame takes the channel's receiver at entry.
#[must_use]
pub fn blocks_read_frame_this(mir: &Mir, blocks: &[BasicBlock]) -> bool {
    blocks_need_enclosing_this(mir, blocks, 0)
}

/// Whether the arrow closure `closure` reads its enclosing frame's `this`
/// (directly or through a nested arrow); `false` for any other closure, whose
/// `this` is its own.
#[must_use]
pub fn arrow_reads_frame_this(mir: &Mir, id: crate::ClosureId) -> bool {
    mir.closure(id).is_some_and(|closure| {
        closure.this_binding == ClosureThis::Lexical
            && blocks_need_enclosing_this(mir, &closure.blocks, 1)
    })
}

/// [`blocks_read_frame_this`] with `depth` bounding the walk through nested
/// arrows. An rvalue is asked the same question wherever it sits: as a
/// statement's value or as the operation a call terminator carries
/// (`Callee::Op`), which is where a callback op such as `fn.apply(this, args)`
/// lands inside a `try`.
fn blocks_need_enclosing_this(mir: &Mir, blocks: &[BasicBlock], depth: usize) -> bool {
    blocks.iter().any(|block| {
        block.statements.iter().any(|statement| {
            statement
                .value()
                .is_some_and(|value| rvalue_needs_enclosing_this(mir, value, depth))
        }) || matches!(
            &block.terminator,
            Some(Terminator::Call { callee: Callee::Op(op, _), .. })
                if rvalue_needs_enclosing_this(mir, op, depth)
        )
    })
}

/// Whether evaluating `value` reads the `this` of the frame it is in (see
/// [`blocks_need_enclosing_this`]).
#[expect(
    clippy::wildcard_enum_match_arm,
    reason = "single-shape recogniser: only `ThisRead`, `RequirePromiseReceiver`, `BindOwnThis` and an arrow `Closure` read the frame's `this`; every other rvalue reads only its operands"
)]
fn rvalue_needs_enclosing_this(mir: &Mir, value: &Rvalue, depth: usize) -> bool {
    const MAX_DEPTH: usize = 64;
    match value {
        Rvalue::ThisRead | Rvalue::RequirePromiseReceiver { .. } | Rvalue::BindOwnThis { .. } => {
            true
        }
        Rvalue::Closure { id, .. } if depth < MAX_DEPTH => {
            mir.closure(*id).is_some_and(|closure| {
                closure.this_binding == ClosureThis::Lexical
                    && blocks_need_enclosing_this(mir, &closure.blocks, depth.saturating_add(1))
            })
        }
        _ => false,
    }
}

/// Whether the program reads the receiver a call installs.
///
/// A body does ([`Rvalue::ThisRead`], a builtin's receiver check), or a method
/// is taken as a value, which a later `f.call(other)` runs on another instance.
#[must_use]
pub fn program_reads_receiver(mir: &Mir) -> bool {
    let read_in_a_body = mir.bodies().any(|body| {
        body.blocks.iter().any(|block| {
            block
                .statements
                .iter()
                .filter_map(Statement::value)
                .any(|value| {
                    matches!(
                        value,
                        Rvalue::ThisRead
                            | Rvalue::RequirePromiseReceiver { .. }
                            | Rvalue::BindOwnThis { .. }
                    )
                })
        })
    });
    read_in_a_body || takes_a_method_as_a_value(mir)
}

/// Whether `function` is an arrow in a class field: its `this` is the instance
/// that holds it, whatever a call names.
#[must_use]
pub fn is_arrow_field(mir: &Mir, function: &MirFunction) -> bool {
    let HirOrigin::ClassMethod { class, method, .. } = function.origin else {
        return false;
    };
    mir.class_named(class)
        .is_some_and(|item| item.own_methods.iter().any(|own| own.name == method))
}

/// Whether the method `method` of `class`, taken as a value, asks a call which
/// instance it names.
///
/// It does when some body the call can reach, its own or an override's, uses
/// its instance: `upper(s) { return s.toUpperCase(); }` answers the same on
/// any. An arrow keeps the instance that holds it.
#[must_use]
pub fn method_asks_for_receiver(mir: &Mir, class: Symbol, method: Symbol) -> bool {
    mir.functions.iter().any(|function| {
        matches!(function.origin, HirOrigin::ClassMethod { class: declaring, method: named, .. }
            if named == method
                && (mir.class_derives_from(class, declaring)
                    || mir.class_derives_from(declaring, class)))
            && !is_arrow_field(mir, function)
            && uses_its_instance(function)
    })
}

/// Whether the body of the method `function` reads the instance it runs on.
fn uses_its_instance(function: &MirFunction) -> bool {
    function.params.first().is_some_and(|instance| {
        function.blocks.iter().any(|block| {
            block
                .statements
                .iter()
                .any(|statement| statement.reads_local(*instance))
                || block
                    .terminator
                    .as_ref()
                    .is_some_and(|terminator| terminator.reads_local(*instance))
        })
    })
}

/// The method a closure stands for when it is `super.method` read as a value:
/// it hands the instance it captured to an ancestor's method.
#[must_use]
pub fn super_method_of<'mir>(mir: &'mir Mir, closure: &MirClosure) -> Option<&'mir MirFunction> {
    if closure.this_binding != ClosureThis::Forwarded {
        return None;
    }
    let is_captured = |operand: &Operand| {
        operand.local().is_some_and(|local| {
            closure
                .captures
                .iter()
                .any(|capture| capture.target_local == Some(local))
        })
    };
    closure.blocks.iter().find_map(|block| {
        let Some(Terminator::Call {
            callee: Callee::Static(id, _),
            args,
            ..
        }) = &block.terminator
        else {
            return None;
        };
        mir.function(*id).filter(|function| {
            matches!(function.origin, HirOrigin::ClassMethod { .. })
                && args.first().is_some_and(is_captured)
        })
    })
}

/// Whether a body reads a method off an instance, or off `super`, without
/// calling it, and the method asks for its receiver
/// ([`method_asks_for_receiver`]).
#[must_use]
pub fn takes_a_method_as_a_value(mir: &Mir) -> bool {
    let methods = mir
        .functions
        .iter()
        .filter_map(|function| {
            if let HirOrigin::ClassMethod { method, .. } = function.origin {
                Some(method)
            } else {
                None
            }
        })
        .collect::<HashSet<_>>();
    let is_method_read = |body: MirBody<'_>, operand: &Operand| {
        let Some(Place::Field { base, field }) = operand.place() else {
            return false;
        };
        let held = body.local_decl(*base).map(|decl| decl.ty);
        methods.contains(field)
            && matches!(held.and_then(|ty| mir.types.get(ty)), Some(Type::Class { name, .. })
                if method_asks_for_receiver(mir, *name, *field))
    };
    let of_super = mir.closures.iter().any(|closure| {
        super_method_of(mir, closure).is_some_and(|function| {
            matches!(function.origin, HirOrigin::ClassMethod { class, method, .. }
                if method_asks_for_receiver(mir, class, method))
        })
    });
    of_super
        || mir.bodies().any(|body| {
            body.blocks.iter().any(|block| {
                let mut read = false;
                for value in block.statements.iter().filter_map(Statement::value) {
                    if !calls_on_its_own(value) {
                        value.reads(|operand| read = read || is_method_read(body, operand));
                    }
                }
                if let Some(terminator) = &block.terminator {
                    terminator.reads(|operand| read = read || is_method_read(body, operand));
                }
                read
            })
        })
}

/// Whether `value` binds what it reads off an object to that object, as the
/// call `object.method(..)` does.
fn calls_on_its_own(value: &Rvalue) -> bool {
    let Rvalue::BindThis { callee, receiver } = value else {
        return false;
    };
    matches!((callee.place(), receiver.place()),
        (Some(Place::Field { base, .. }), Some(Place::Local(object))) if base == object)
}

#[cfg(test)]
mod tests;
