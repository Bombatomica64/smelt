//! Which parameters a function writes into, so that it takes them as a `&mut T`:
//! what it does to the value, the caller sees.
//!
//! ```ts
//! function rename(user: User) { user.name = "x"; }   // writes into `user`
//! function both(user: User) { rename(user); }        // so does this
//! function other(user: User) { user = { name: "y" }; } // this does not
//! ```
//!
//! A function writes into a parameter by a store into a field or an element of
//! it, by an operation that changes it in place, and by giving it, under any
//! name, to a function or a callback that does. The backend writes the signatures
//! by this, and [`crate::sharing`] decides what is lent, moved and copied under
//! the same ones.
//!
//! An instance of a handle class is passed as the handle, which every holder
//! writes through. A list, a set and a dictionary are taken by a `&mut` too,
//! except where the function gives the parameter another value: a reference can
//! be neither re-bound nor written through then.

use std::collections::{HashMap, HashSet};
use std::hash::BuildHasher;

use smelt_hir::{FunctionType, Symbol, Type, TypeId};

use crate::changes::{Change, Target};
use crate::int_bools::place_ty;
use crate::shared_storage::{dict_renders_as_index_map, is_shared_handle};
use crate::{
    BasicBlock, Callee, ClosureId, FuncId, HirOrigin, LocalId, Mir, MirBody, MirFunction, Operand,
    Place, Rvalue, Statement, Terminator,
};

/// A parameter of a function of the program.
pub type Parameter = (FuncId, LocalId);

/// The parameters the functions of a program write into.
#[derive(Clone, Debug, Default)]
pub struct WrittenParameters {
    /// The classes whose instances are handles.
    handles: HashSet<Symbol>,
    /// The parameters.
    written: HashSet<Parameter>,
}

/// How a body writes into one of its parameters.
#[derive(Default)]
struct Writes {
    /// Whether it does so itself, or gives it to a callback that does.
    directly: bool,
    /// The parameters it is given for.
    given: Vec<Parameter>,
}

impl WrittenParameters {
    /// The parameters written into in `mir`, where the instances of the `handles`
    /// classes are handles.
    #[must_use]
    pub fn of(mir: &Mir, handles: &HashSet<Symbol, impl BuildHasher>) -> Self {
        let mut found = Self {
            handles: handles.iter().copied().collect(),
            written: HashSet::new(),
        };
        // Who gives each parameter one of its own.
        let mut givers: HashMap<Parameter, Vec<Parameter>> = HashMap::new();
        let mut open = Vec::new();
        for function in &mir.functions {
            for local in &function.params {
                let writes = found.writes(mir, function, *local);
                let own = (function.id, *local);
                if writes.directly {
                    open.push(own);
                }
                for given in writes.given {
                    givers.entry(given).or_default().push(own);
                }
            }
        }
        while let Some(parameter) = open.pop() {
            if found.written.insert(parameter) {
                open.extend(givers.get(&parameter).into_iter().flatten());
            }
        }
        found
    }

    /// Whether `function` writes into `local`, a parameter of it. `function` may be
    /// one the program does not have: a method as a subclass inherits it.
    #[must_use]
    pub fn contains(&self, mir: &Mir, function: &MirFunction, local: LocalId) -> bool {
        let is_known = mir
            .function(function.id)
            .is_some_and(|own| std::ptr::eq(own, function));
        if is_known {
            return self.written.contains(&(function.id, local));
        }
        let writes = self.writes(mir, function, local);
        writes.directly
            || writes
                .given
                .iter()
                .any(|given| self.written.contains(given))
    }

    /// Whether a callable of type `function` takes its argument `index` as a
    /// `&mut T`. An instance of a handle class is passed as the handle.
    #[must_use]
    pub fn callback_writes(&self, mir: &Mir, function: &FunctionType, index: usize) -> bool {
        function.mutable_params.contains(&index)
            && !function
                .params
                .get(index)
                .is_some_and(|ty| self.is_handle_class(mir, *ty))
    }

    /// Whether `ty` is a class whose instances are handles.
    fn is_handle_class(&self, mir: &Mir, ty: TypeId) -> bool {
        matches!(mir.types.get(ty), Some(Type::Class { name, .. }) if self.handles.contains(name))
    }

    /// How `function` writes into `local`.
    fn writes(&self, mir: &Mir, function: &MirFunction, local: LocalId) -> Writes {
        if !self.may_be_written(mir, function, local) {
            return Writes::default();
        }
        let scan = Scan {
            mir,
            parameters: self,
            body: function.as_mir_body(),
            names: names_of(&function.blocks, local),
            local,
        };
        let mut writes = Writes::default();
        for block in &function.blocks {
            writes.directly |= block.statements.iter().any(|it| scan.statement(it));
            if let Some(Terminator::Call { callee, args, .. }) = &block.terminator {
                match callee {
                    Callee::Static(called, _) => {
                        let params = mir.function(*called).map_or(&[][..], |it| &it.params);
                        let given = params.iter().zip(args);
                        let own = given.filter(|(_, arg)| scan.is_given(arg));
                        writes.given.extend(own.map(|(param, _)| (*called, *param)));
                    }
                    Callee::Indirect(called) => writes.directly |= scan.callback(called, args),
                    // An operation that can throw.
                    Callee::Op(value, _) => writes.directly |= scan.operation(value),
                    Callee::Builtin(_) | Callee::BaseInit(_) => {}
                }
            }
        }
        writes
    }

    /// Whether a write of `function` into `local` can be one for the caller.
    fn may_be_written(&self, mir: &Mir, function: &MirFunction, local: LocalId) -> bool {
        // The body of an `async` function outlives the call, and so does a
        // generator's: neither can hold a borrow. They take a handle.
        if function.is_async || function.is_generator || !function.params.contains(&local) {
            return false;
        }
        // The rest parameter is a list of the function's own.
        let rest = function.rest.and_then(|index| function.params.get(index));
        if rest == Some(&local) {
            return false;
        }
        let body = function.as_mir_body();
        let Some(decl) = body.local_decl(local) else {
            return false;
        };
        match mir.types.get(decl.ty) {
            Some(Type::Class { .. }) => !self.is_handle_class(mir, decl.ty),
            // An instance often keeps the container it is made with, which a borrow
            // could not be: a constructor takes another handle on it.
            Some(Type::List(_) | Type::Set(_) | Type::Dict(..)) => {
                !matches!(function.origin, HirOrigin::ClassConstructor { .. })
                    && !is_assigned(mir, &function.blocks, local)
            }
            _ => false,
        }
    }
}

/// A body that is looked through for writes into one of its parameters.
struct Scan<'a> {
    /// The program.
    mir: &'a Mir,
    /// How callbacks take their arguments.
    parameters: &'a WrittenParameters,
    /// The body.
    body: MirBody<'a>,
    /// The locals that hold the parameter's value.
    names: HashSet<LocalId>,
    /// The parameter.
    local: LocalId,
}

impl Scan<'_> {
    /// Whether `operand` is the parameter, under any name.
    fn is_given(&self, operand: &Operand) -> bool {
        operand.local().is_some_and(|it| self.names.contains(&it))
    }

    /// Whether `statement` writes into the parameter. A new value for the
    /// parameter as a whole is no write: the caller does not see it.
    fn statement(&self, statement: &Statement) -> bool {
        match statement {
            // The store goes through a handle, which any binding of it reaches.
            Statement::AssignPlace {
                value: Rvalue::StoreBack(changed),
                ..
            } if self.is_handle(changed) => false,
            Statement::AssignPlace { place, .. } if matches!(place.stored(), Change::Property(Target::Local(base), _) if base == self.local) => {
                true
            }
            Statement::Assign { value, .. } | Statement::AssignPlace { value, .. } => {
                self.operation(value)
            }
            // Every dictionary with such an update is a shared handle, and what it
            // stores is made of constants and the entry.
            Statement::DictEntryUpdate { .. } | Statement::StorageLive(_) => false,
        }
    }

    /// Whether `value` writes into the parameter as it is evaluated.
    fn operation(&self, value: &Rvalue) -> bool {
        if let Rvalue::ClosureCall { callee, args } = value {
            return self.callback(callee, args);
        }
        if let Rvalue::DictAssign { target, .. } = value {
            // Only this kind of dictionary is no handle.
            let is_plain = target.local().and_then(|it| self.body.local_decl(it));
            return target.local() == Some(self.local)
                && is_plain.is_some_and(|decl| {
                    matches!(self.mir.types.get(decl.ty), Some(Type::Dict(key, _))
                        if dict_renders_as_index_map(&self.mir.types, *key))
                });
        }
        written_binding(value) == Some(self.local)
    }

    /// Whether the callback `callee`, a local or a field, writes into the
    /// parameter where it is one of `args`.
    fn callback(&self, callee: &Operand, args: &[Operand]) -> bool {
        let slot = callee
            .place()
            .filter(|place| matches!(place, Place::Local(_) | Place::Field { .. }));
        let ty = slot.and_then(|place| place_ty(self.mir, self.body, place));
        let Some(Type::Function(function)) = ty.and_then(|it| self.mir.types.get(it)) else {
            return false;
        };
        args.iter().enumerate().any(|(index, arg)| {
            self.parameters.callback_writes(self.mir, function, index) && self.is_given(arg)
        })
    }

    /// Whether `operand` shares its storage with every copy of it.
    fn is_handle(&self, operand: &Operand) -> bool {
        operand
            .local()
            .and_then(|local| self.body.local_decl(local))
            .is_some_and(|decl| is_shared_handle(&self.mir.types, decl.ty))
    }
}

/// The local whose binding `value` writes through as it changes a value in place:
/// the changed value itself, or the container whose element it is
/// (`base[key].push(x)`).
///
/// Neither for a spread into an object, which is settled by how the object is
/// stored, nor for an `unshift`, which goes through the handle of the list.
#[must_use]
pub fn written_binding(value: &Rvalue) -> Option<LocalId> {
    if matches!(
        value,
        Rvalue::DictAssign { .. } | Rvalue::ListUnshift { .. }
    ) {
        return None;
    }
    value.mutated_receiver().and_then(changed_binding)
}

/// The local whose binding a change of `operand` in place goes through.
#[must_use]
pub const fn changed_binding(operand: &Operand) -> Option<LocalId> {
    match operand {
        Operand::Copy(Place::Local(local) | Place::Index { base: local, .. })
        | Operand::Move(Place::Local(local) | Place::Index { base: local, .. }) => Some(*local),
        Operand::Copy(_) | Operand::Move(_) | Operand::Const(_) => None,
    }
}

/// `origin` and the locals of `blocks` that are given its value: MIR copies an
/// argument into a temporary before the call.
#[must_use]
pub fn names_of(blocks: &[BasicBlock], origin: LocalId) -> HashSet<LocalId> {
    let handed: Vec<(LocalId, LocalId)> = blocks
        .iter()
        .flat_map(|block| &block.statements)
        .filter_map(|statement| match statement {
            Statement::Assign {
                dest,
                value: Rvalue::Use(source),
            } => Some((source.local()?, *dest)),
            Statement::Assign { .. }
            | Statement::AssignPlace { .. }
            | Statement::DictEntryUpdate { .. }
            | Statement::StorageLive(_) => None,
        })
        .collect();
    let mut names = HashSet::from([origin]);
    loop {
        let known = names.len();
        for (source, dest) in &handed {
            if names.contains(source) {
                names.insert(*dest);
            }
        }
        if names.len() == known {
            return names;
        }
    }
}

/// Whether `blocks` give their local `local` another value, by themselves or in a
/// closure they make, however deep.
fn is_assigned(mir: &Mir, blocks: &[BasicBlock], local: LocalId) -> bool {
    let in_closure = |id: ClosureId| {
        mir.closures.get(id.index()).is_some_and(|closure| {
            let own = closure.captures.iter();
            own.filter(|capture| capture.source_local == local)
                .filter_map(|capture| capture.target_local)
                .any(|target| is_assigned(mir, &closure.blocks, target))
        })
    };
    blocks.iter().any(|block| {
        block.terminator.as_ref().and_then(Terminator::defs) == Some(local)
            || block.statements.iter().any(|statement| {
                statement.defs() == Some(local)
                    || matches!(statement.value(), Some(Rvalue::Closure { id, .. }) if in_closure(*id))
            })
    })
}
