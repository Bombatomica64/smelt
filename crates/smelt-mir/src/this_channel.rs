//! Which frames must clear the receiver channel at entry.
//!
//! JavaScript passes `this` to each call like a hidden argument. The runtime
//! models it with a dynamically scoped channel (`smelt_push_this` installs a
//! receiver for one call, guard-restored), and the generated code keeps the
//! channel balanced by having each frame take the receiver (when its body reads
//! `this`) or discard it (`smelt_reset_this()`) as its first act, so a call the
//! body then makes WITHOUT installing a receiver observes `undefined`.
//!
//! A hand port has no channel, and a frame that cannot reach a reader of it
//! gains nothing from the discard. The discard is observable only through a
//! READER of the channel reached while this frame runs, through a call that
//! installs no receiver of its own:
//!
//! * a generated frame that takes its receiver (its body reads `this`,
//!   [`blocks_read_frame_this`]), called directly;
//! * any function VALUE called or invoked by an operation: it may be such a
//!   frame, or one of the runtime's unbound prototype methods, which read the
//!   channel (`smelt_this()`);
//! * code an operation runs on its own ([`Rvalue::runs_source_code`]: a
//!   constructor, a dispatch by runtime shape, an await).
//!
//! # Behavioural requirement
//!
//! A frame may omit the discard only when none of the calls its own body makes
//! without installing a receiver can reach a reader. Then whatever the channel
//! holds while the frame runs is never read, and on return it holds what it held
//! at entry, which is what the caller's install guard restores anyway. Frames it
//! calls decide for themselves: a callee that discards, or that may omit the
//! discard by this same rule, is safe to call whatever the channel holds, so the
//! question stays local to each body. A frame that reads `this` still takes its
//! receiver; this rule only removes discards.
//!
//! What counts as a reachable reader is answered conservatively, from operand
//! TYPES: an operation whose operands can hold no function value (numbers,
//! strings, lists and records of them, class instances whose fields hold none)
//! runs no source code beyond the class methods its operands' types name, and
//! class methods never read the channel (their `this` is the bound instance).
//! An erased value, a function, a future, an unmodelled class or a type
//! parameter whose bound may hold one may, so the frame keeps its discard. Runtime code that invokes
//! a function value held in an erased object or a host slot (a getter, a
//! setter, `toJSON`, `toString`, a constructor) installs the receiver it
//! supplies, so it reaches no reader through an uninstalled call.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use smelt_hir::{ClosureThis, Symbol, Type, TypeId};

use crate::traversal::MirBody;
use crate::{
    BasicBlock, Callee, HirOrigin, LocalDecl, Mir, MirFunction, Operand, Place, Rvalue, Statement,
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

/// Whether a body reads a method off an instance without calling it, and the
/// method asks for its receiver ([`method_asks_for_receiver`]).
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
    mir.bodies().any(|body| {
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

/// The program-wide facts [`Self::frame_needs_reset`] reads: which functions
/// take their receiver, and which named types can hold a function value.
#[derive(Debug)]
pub struct ThisChannelPlan {
    /// Per `FuncId`: the function's body reads `this`, so it takes the
    /// channel's receiver at entry and is a reader.
    function_takes: Vec<bool>,
    /// Every user class and interface name.
    declared_names: HashSet<Symbol>,
    /// The declared names whose values may hold a function value (see
    /// [`Self::callable_names`]).
    callable_names: HashSet<Symbol>,
    /// Type parameter names whose every declaration is bounded by a type
    /// that holds no function value, or not bounded at all (see
    /// [`Self::inert_type_params`]).
    inert_type_params: HashSet<Symbol>,
    /// Memoized answers of [`Self::type_may_hold_function`].
    callable_types: RefCell<HashMap<TypeId, bool>>,
}

impl ThisChannelPlan {
    /// Computes the plan for `mir`.
    #[must_use]
    pub fn new(mir: &Mir) -> Self {
        let mut plan = Self {
            function_takes: mir
                .functions
                .iter()
                .map(|function| blocks_read_frame_this(mir, &function.blocks))
                .collect(),
            declared_names: mir
                .classes
                .iter()
                .map(|class| class.name)
                .chain(mir.interfaces.iter().map(|interface| interface.name))
                .collect(),
            callable_names: HashSet::new(),
            inert_type_params: HashSet::new(),
            callable_types: RefCell::new(HashMap::new()),
        };
        plan.callable_names = plan.callable_names(mir);
        plan.inert_type_params = plan.inert_type_params(mir);
        plan
    }

    /// The type parameter names no operation can invoke a value of.
    ///
    /// Source code calls a value of a type parameter only through its bound
    /// (`F extends (x: T) => U`, or a bound with a function-valued member), and
    /// the checker rejects a call of an unbounded one; any other operation on
    /// it (storing, comparing, hashing, converting to text through the runtime's
    /// receiver-installing coercions) runs none of its code. A name is inert
    /// when every declaration of it in the program (functions, classes,
    /// interfaces; the analysis does not resolve which one a use refers to) has
    /// no bound or a bound that holds no function value. A bound that names a
    /// type parameter is not resolved: it counts as one that may.
    fn inert_type_params(&self, mir: &Mir) -> HashSet<Symbol> {
        let declarations = mir
            .functions
            .iter()
            .flat_map(|function| &function.type_params)
            .chain(mir.classes.iter().flat_map(|class| &class.type_params))
            .chain(
                mir.interfaces
                    .iter()
                    .flat_map(|interface| &interface.type_params),
            );
        let mut callable = HashSet::new();
        let mut declared = HashSet::new();
        for param in declarations {
            declared.insert(param.name);
            if param
                .constraint
                .is_some_and(|bound| self.walk_type(mir, bound, false, &mut HashSet::new()))
            {
                callable.insert(param.name);
            }
        }
        declared.difference(&callable).copied().collect()
    }

    /// Whether a frame whose body is `blocks` (over `locals`) must discard the
    /// channel's receiver at entry; see the module documentation for the rule.
    #[must_use]
    pub fn frame_needs_reset(
        &self,
        mir: &Mir,
        blocks: &[BasicBlock],
        locals: &[LocalDecl],
    ) -> bool {
        blocks.iter().any(|block| {
            block
                .statements
                .iter()
                .filter_map(Statement::value)
                .any(|value| self.rvalue_may_reach_reader(mir, locals, value))
                || block.terminator.as_ref().is_some_and(|terminator| {
                    self.terminator_may_reach_reader(mir, locals, terminator)
                })
        })
    }

    /// Whether `terminator` may call a reader without installing a receiver.
    fn terminator_may_reach_reader(
        &self,
        mir: &Mir,
        locals: &[LocalDecl],
        terminator: &Terminator,
    ) -> bool {
        match terminator {
            Terminator::Call { callee, args, .. } => match callee {
                // The callee frame discards or takes at its own entry; only a
                // taking one reads what this frame left in the channel.
                Callee::Static(function, _) => self
                    .function_takes
                    .get(function.index())
                    .copied()
                    .unwrap_or(true),
                // A function value may be any frame, or a runtime prototype
                // method; a base constructor's body is re-emitted over the
                // derived instance and not asked here.
                Callee::Indirect(_) | Callee::BaseInit(_) => true,
                Callee::Builtin(_) => args
                    .iter()
                    .any(|arg| self.operand_may_hold_function(mir, locals, arg)),
                Callee::Op(op, _) => self.rvalue_may_reach_reader(mir, locals, op),
            },
            Terminator::Await { .. } => true,
            Terminator::Goto(_)
            | Terminator::Switch { .. }
            | Terminator::Match { .. }
            | Terminator::Return(_)
            | Terminator::Throw(_) => false,
        }
    }

    /// Whether evaluating `value` may call a reader without installing a
    /// receiver: it runs source code of its own, or it is an operation (not a
    /// construction or copy, which never call what they hold) handed an
    /// operand that may hold a function.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "every operation of the op table answers by one rule, from its `side_effect` fact and its operands' types; only the constructions and copies, and the static dispatch, are named"
    )]
    fn rvalue_may_reach_reader(&self, mir: &Mir, locals: &[LocalDecl], value: &Rvalue) -> bool {
        match value {
            Rvalue::Use(_)
            | Rvalue::StoreBack(_)
            | Rvalue::DictEntryPush { .. }
            | Rvalue::List(_)
            | Rvalue::Set(_)
            | Rvalue::Dict(_)
            | Rvalue::Tuple(_)
            | Rvalue::Struct { .. }
            | Rvalue::Closure { .. }
            | Rvalue::GlobalGet { .. }
            | Rvalue::GlobalSet { .. }
            | Rvalue::GlobalTextPush { .. } => false,
            // A static method, accessor or constructor reached by name: its
            // body is not asked here.
            Rvalue::StaticDispatch { member, .. }
                if !matches!(member, smelt_hir::StaticMember::ClassValue) =>
            {
                true
            }
            _ if value.runs_source_code() => true,
            _ => {
                let mut may = false;
                value.reads(|operand| {
                    may = may || self.operand_may_hold_function(mir, locals, operand);
                });
                may
            }
        }
    }

    /// Whether `operand` may hold a function value, anywhere inside it.
    ///
    /// A projected place answers for its whole base: the base's type covers
    /// every field and element it holds.
    fn operand_may_hold_function(
        &self,
        mir: &Mir,
        locals: &[LocalDecl],
        operand: &Operand,
    ) -> bool {
        let (base_ty, index) = match operand {
            Operand::Const(_) => return false,
            Operand::Copy(place) | Operand::Move(place) => match place {
                Place::Local(local) | Place::Field { base: local, .. } => {
                    (locals.get(local.index()).map(|decl| decl.ty), None)
                }
                Place::Index { base, index, .. } => {
                    (locals.get(base.index()).map(|decl| decl.ty), Some(&**index))
                }
                Place::Global { base, projection } => (
                    mir.global(*base).map(|global| global.ty),
                    match projection {
                        crate::GlobalProjection::Field(_) => None,
                        crate::GlobalProjection::Index { index, .. } => Some(&**index),
                    },
                ),
            },
        };
        base_ty.is_none_or(|ty| self.type_may_hold_function(mir, ty))
            || index.is_some_and(|key| self.operand_may_hold_function(mir, locals, key))
    }

    /// Whether a value of type `ty` may hold a function value, anywhere
    /// inside it.
    fn type_may_hold_function(&self, mir: &Mir, ty: TypeId) -> bool {
        if let Some(answer) = self.callable_types.borrow().get(&ty) {
            return *answer;
        }
        let answer = self.walk_type(mir, ty, false, &mut HashSet::new());
        self.callable_types.borrow_mut().insert(ty, answer);
        answer
    }

    /// The walk behind [`Self::type_may_hold_function`]. Inside a class's
    /// fields (`in_fields`) a type parameter is the class's own, instantiated
    /// by the class type's arguments, which are walked where the class type is
    /// named; anywhere else it is a function's own and may be instantiated
    /// with a function. A class name that is not declared (a runtime-modelled
    /// host class) may hold one: its methods run the runtime's code.
    fn walk_type(
        &self,
        mir: &Mir,
        ty: TypeId,
        in_fields: bool,
        seen: &mut HashSet<(TypeId, bool)>,
    ) -> bool {
        if !seen.insert((ty, in_fields)) {
            return false;
        }
        let Some(kind) = mir.types.get(ty) else {
            return true;
        };
        match kind {
            Type::Bool
            | Type::Int
            | Type::PyInt
            | Type::Float
            | Type::FixedInt(_)
            | Type::BigInt
            | Type::String
            | Type::Variants(_)
            | Type::PyStr
            | Type::Symbol
            | Type::PropKey
            | Type::Never
            | Type::None(_) => false,
            Type::Unknown
            | Type::PyValue
            | Type::Function(_)
            | Type::Future(_)
            | Type::Generator { .. }
            | Type::IndexedAccess { .. } => true,
            Type::TypeParam { name } => !in_fields && !self.inert_type_params.contains(name),
            // A mapped type holds what its base holds, reshaped key by key.
            Type::List(inner)
            | Type::Set(inner)
            | Type::Optional(inner, _)
            | Type::Mapped(inner) => self.walk_type(mir, *inner, in_fields, seen),
            Type::Dict(key, value) | Type::JsMap(key, value) => {
                self.walk_type(mir, *key, in_fields, seen)
                    || self.walk_type(mir, *value, in_fields, seen)
            }
            Type::Tuple(items) | Type::Union(items) => items
                .iter()
                .any(|item| self.walk_type(mir, *item, in_fields, seen)),
            Type::GeneratorResult {
                yield_ty,
                return_ty,
            } => {
                self.walk_type(mir, *yield_ty, in_fields, seen)
                    || self.walk_type(mir, *return_ty, in_fields, seen)
            }
            Type::Class { name, args } => {
                !self.declared_names.contains(name)
                    || self.callable_names.contains(name)
                    || args
                        .iter()
                        .any(|arg| self.walk_type(mir, *arg, in_fields, seen))
            }
        }
    }

    /// The declared class and interface names whose values may hold a
    /// function value, as a least fixpoint over field types.
    ///
    /// Closed over heritage in both directions: a value typed by a base class
    /// or an interface may be an instance of any class below it, so a heritage
    /// group (a connected component of the extends/implements graph) answers
    /// as one. A group may when one of its members has a field that may, an
    /// interface method (a function-valued member), a method or constructor
    /// that reads the channel, or extra members kept erased.
    fn callable_names(&self, mir: &Mir) -> HashSet<Symbol> {
        let groups = HeritageGroups::of(mir, &self.declared_names);
        let mut callable = HashSet::new();
        loop {
            let probe = Self {
                function_takes: self.function_takes.clone(),
                declared_names: self.declared_names.clone(),
                callable_names: callable.clone(),
                inert_type_params: HashSet::new(),
                callable_types: RefCell::new(HashMap::new()),
            };
            let fields_may = |fields: &[crate::MirField]| {
                fields
                    .iter()
                    .any(|field| probe.walk_type(mir, field.ty, true, &mut HashSet::new()))
            };
            let mut roots = HashSet::new();
            for class in &mir.classes {
                let takes = class
                    .methods
                    .iter()
                    .chain(&class.static_methods)
                    .chain(&class.constructor)
                    .any(|function| {
                        self.function_takes
                            .get(function.index())
                            .copied()
                            .unwrap_or(true)
                    });
                if takes
                    || fields_may(&class.fields)
                    || mir.json_extras_records.contains(&class.name)
                {
                    roots.insert(groups.root(class.name));
                }
            }
            for interface in &mir.interfaces {
                if !interface.methods.is_empty()
                    || fields_may(&interface.fields)
                    || mir.json_extras_records.contains(&interface.name)
                {
                    roots.insert(groups.root(interface.name));
                }
            }
            let next: HashSet<Symbol> = self
                .declared_names
                .iter()
                .copied()
                .filter(|name| roots.contains(&groups.root(*name)))
                .collect();
            if next.len() == callable.len() {
                return next;
            }
            callable = next;
        }
    }
}

/// The connected components of the extends/implements graph over declared
/// class and interface names, as a union-find.
struct HeritageGroups {
    /// Each name's parent in the union-find; a root is its own parent.
    parent: HashMap<Symbol, Symbol>,
}

impl HeritageGroups {
    /// The groups over `declared`, joined along every extends, implements and
    /// statics-of edge of `mir`.
    fn of(mir: &Mir, declared: &HashSet<Symbol>) -> Self {
        let mut groups = Self {
            parent: declared.iter().map(|name| (*name, *name)).collect(),
        };
        for class in &mir.classes {
            for parent in class
                .base
                .iter()
                .chain(&class.extra_bases)
                .chain(&class.implements)
                .chain(&class.statics_of)
            {
                groups.join(class.name, *parent);
            }
        }
        for interface in &mir.interfaces {
            for heritage in &interface.extends {
                groups.join(interface.name, heritage.parent);
            }
        }
        groups
    }

    /// The representative of `name`'s group.
    fn root(&self, name: Symbol) -> Symbol {
        let mut root = name;
        while let Some(parent) = self
            .parent
            .get(&root)
            .copied()
            .filter(|parent| *parent != root)
        {
            root = parent;
        }
        root
    }

    /// Joins the groups of `child` and `parent`; a name that is not declared (a host
    /// base class such as `Error`) joins nothing.
    fn join(&mut self, child: Symbol, parent: Symbol) {
        if self.parent.contains_key(&child) && self.parent.contains_key(&parent) {
            let (root_a, root_b) = (self.root(child), self.root(parent));
            if root_a != root_b {
                self.parent.insert(root_a, root_b);
            }
        }
    }
}

#[cfg(test)]
mod tests;
