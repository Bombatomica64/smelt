//! How a function type over a class's type parameter is called at the class's
//! type arguments.
//!
//! `class Bus<T> { listeners: ((value: T) => void)[] }` is one generic struct,
//! and a callback takes a bare type parameter by reference:
//!
//! ```ignore
//! struct Bus<T> { listeners: SmeltList<Rc<dyn Fn(&T)>> }
//! ```
//!
//! so the `listeners` of a `Bus<number>` holds `Rc<dyn Fn(&f64)>`. The program
//! spells the element's type `(value: number) => void`, which on its own passes a
//! number by value. A function stored directly in a field is adapted where it is
//! read and written (`emitter::record_slot_abi`), but a list, a dictionary or a
//! `Map` of functions cannot be: an adapted copy would not be the same list.
//!
//! So such a function type has one calling form in the whole program, the one the
//! class's declaration gives it: here every `(value: number) => ...` takes
//! `&f64`. The same holds for a function a method answers (`maker(): (value: T) =>
//! string`), which reaches its caller with nothing between them, and for one
//! inside a container that a generic function takes or answers
//! (`counter<T>(value: T): [() => T, (next: T) => void]`), at each call.

#![expect(
    clippy::redundant_pub_crate,
    reason = "asked by the emission context and the callback signatures"
)]

use std::collections::{HashMap, HashSet};

use smelt_hir::{Step, Symbol, Type, TypeArgument, TypeArgumentValue, TypeArguments, TypeId};
use smelt_mir::{Callee, FuncId, LocalId, Mir, Terminator};

use crate::generic_bindings::substitute_existing_type;
use crate::reachable_types::ReachableTypes;

/// The parameters that function types take by reference because a generic class
/// stores or answers them: the types of all the function's parameters, and the
/// position of the one.
#[derive(Debug, Default)]
pub(crate) struct StoredCallables {
    /// The positions, by the function's parameter types.
    by_reference: HashMap<Vec<TypeId>, HashSet<usize>>,
}

impl StoredCallables {
    /// Those of every class and interface `mir` instantiates, where `owned` are the
    /// callback parameters a function keeps: such a parameter takes the caller's
    /// function itself, with nothing between them.
    pub(crate) fn of(mir: &Mir, owned: &HashSet<(FuncId, LocalId)>) -> Self {
        let mut found = Self::default();
        let mut seen = HashSet::new();
        let mut pending: Vec<(Symbol, Vec<TypeId>)> = ReachableTypes::of(mir)
            .ids()
            .filter_map(|ty| match mir.types.get(ty) {
                Some(Type::Class { name, args }) => Some((*name, args.clone())),
                _ => None,
            })
            .chain(mir.classes.iter().map(|class| (class.name, Vec::new())))
            .collect();
        while let Some((name, args)) = pending.pop() {
            if !seen.insert((name, args.clone())) {
                continue;
            }
            pending.extend(found.instance(mir, owned, name, &args));
        }
        let bodies = mir
            .functions
            .iter()
            .map(|function| &function.blocks)
            .chain(mir.closures.iter().map(|closure| &closure.blocks));
        for terminator in bodies
            .flatten()
            .filter_map(|block| block.terminator.as_ref())
        {
            if let Terminator::Call {
                callee: Callee::Static(id, TypeArguments::Each(stated)),
                ..
            } = terminator
            {
                found.call(mir, *id, stated);
            }
        }
        found
    }

    /// Whether a function whose parameters are `params` takes the one at `index`
    /// by reference.
    pub(crate) fn takes_by_reference(&self, params: &[TypeId], index: usize) -> bool {
        self.by_reference
            .get(params)
            .is_some_and(|positions| positions.contains(&index))
    }

    /// Whether the program has none.
    pub(crate) fn is_empty(&self) -> bool {
        self.by_reference.is_empty()
    }

    /// Add those of a call of the function `id` at the type arguments `stated`.
    /// A function it takes or answers itself is adapted at the call, and one it
    /// may answer (`((next: T) => T) | undefined`) is not.
    fn call(&mut self, mir: &Mir, id: FuncId, stated: &[TypeArgument]) {
        let Some(callee) = mir.function(id) else {
            return;
        };
        let arguments: HashMap<Symbol, TypeId> = stated
            .iter()
            .filter_map(|argument| match argument.value {
                TypeArgumentValue::Resolved(ty) => Some((argument.param, ty)),
                TypeArgumentValue::Unresolved(_) => None,
            })
            .collect();
        if arguments.is_empty() {
            return;
        }
        let answers_function = matches!(mir.types.get(callee.return_ty), Some(Type::Function(_)));
        self.visit(mir, callee.return_ty, &arguments, !answers_function);
        for local in callee.params.iter().filter_map(|param| {
            let at = usize::try_from(param.0).ok()?;
            callee.locals.get(at)
        }) {
            self.visit(mir, local.ty, &arguments, false);
        }
    }

    /// Add those of the class or interface `name` at `args`. Answers the base it
    /// extends, at the arguments it passes on.
    fn instance(
        &mut self,
        mir: &Mir,
        owned: &HashSet<(FuncId, LocalId)>,
        name: Symbol,
        args: &[TypeId],
    ) -> Option<(Symbol, Vec<TypeId>)> {
        let class = crate::classes::find_class(mir, name);
        let interface = mir.interface_named(name);
        let type_params = class
            .map(|found| &found.type_params)
            .or_else(|| interface.map(|found| &found.type_params))?;
        let arguments: HashMap<Symbol, TypeId> = type_params
            .iter()
            .zip(args)
            .map(|(param, arg)| (param.name, *arg))
            .collect();
        if !arguments.is_empty() {
            let fields = class
                .map(|found| &found.fields)
                .or_else(|| interface.map(|found| &found.fields));
            for field in fields.into_iter().flatten() {
                self.visit(mir, field.ty, &arguments, false);
            }
            for id in class.into_iter().flat_map(|found| &found.methods) {
                let Some(method) = mir.function(*id) else {
                    continue;
                };
                self.visit(mir, method.return_ty, &arguments, true);
                for param in &method.params {
                    if let Some(local) = usize::try_from(param.0)
                        .ok()
                        .and_then(|at| method.locals.get(at))
                    {
                        self.visit(mir, local.ty, &arguments, owned.contains(&(*id, *param)));
                    }
                }
            }
        }
        let extended = class.filter(|found| !found.base_args.is_empty())?;
        let passed = extended
            .base_args
            .iter()
            .map(|arg| substitute_existing_type(mir, *arg, &arguments))
            .collect();
        Some((extended.base?, passed))
    }

    /// Add those inside the declared type `ty`; `held` where nothing adapts a
    /// function on its way to and from the place of that type.
    #[expect(
        clippy::wildcard_enum_match_arm,
        reason = "a walk names the types it is about"
    )]
    fn visit(&mut self, mir: &Mir, ty: TypeId, arguments: &HashMap<Symbol, TypeId>, held: bool) {
        let Some(declared) = mir.types.get(ty) else {
            return;
        };
        if !held && matches!(declared, Type::Function(_) | Type::Optional(..)) {
            for child in declared.children() {
                self.visit(mir, child, arguments, held);
            }
            return;
        }
        mir.types.search(ty, |_, part| match part {
            Type::Class { args, .. } if args.iter().all(|arg| is_type_param(mir, *arg)) => {
                Step::Past
            }
            Type::Function(function) => {
                self.function(mir, &function.params, arguments);
                Step::Into
            }
            _ => Step::Into,
        });
    }

    /// Add the bare type parameters among `params`.
    fn function(&mut self, mir: &Mir, params: &[TypeId], arguments: &HashMap<Symbol, TypeId>) {
        let positions: Vec<usize> = params
            .iter()
            .enumerate()
            .filter(|(_, param)| {
                matches!(mir.types.get(**param), Some(Type::TypeParam { name }) if arguments.contains_key(name))
            })
            .map(|(index, _)| index)
            .collect();
        if positions.is_empty() {
            return;
        }
        let spelled = params
            .iter()
            .map(|param| substitute_existing_type(mir, *param, arguments))
            .collect();
        self.by_reference
            .entry(spelled)
            .or_default()
            .extend(positions);
    }
}

/// Whether `ty` is a type parameter.
fn is_type_param(mir: &Mir, ty: TypeId) -> bool {
    matches!(mir.types.get(ty), Some(Type::TypeParam { .. }))
}
