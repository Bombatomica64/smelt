//! Which declaration a type parameter's name means in a body.
//!
//! Two classes may each write `class Cage[A: Dog]` and `class Shelf[A: Book]`:
//! the type table holds one `A`, so only the body or the declaration that
//! spells it says whose bound it carries.

#![expect(
    clippy::redundant_pub_crate,
    reason = "the scopes are shared with the sibling emitter and plan modules"
)]

use std::collections::HashSet;

use smelt_hir::{Symbol, Type, TypeId, TypeParamDef};
use smelt_mir::{HirOrigin, Mir, MirClass, MirFunction, Place, Statement};

use crate::classes::{find_class, inherited_member_declaring_class};

/// The item that declares a type parameter.
#[derive(Debug, Clone, Copy)]
pub(crate) enum ParamOwner<'mir> {
    /// The function or method whose body spells it.
    Function,
    /// The class the body is a member of, or one of its bases.
    Class(&'mir MirClass),
}

/// The class whose member `function` is, then its bases, nearest first.
fn enclosing_classes<'mir>(mir: &'mir Mir, function: &MirFunction) -> Vec<&'mir MirClass> {
    let (HirOrigin::ClassMethod { class, .. }
    | HirOrigin::ClassConstructor { class, .. }
    | HirOrigin::ClassStaticMethod { class, .. }) = function.origin
    else {
        return Vec::new();
    };
    let wrote = inherited_member_declaring_class(mir, function, class).unwrap_or(class);
    let mut found: Vec<&MirClass> = Vec::new();
    let mut pending = vec![wrote];
    while let Some(name) = pending.pop() {
        if let Some(declared) = find_class(mir, name)
            && !found.iter().any(|known| known.name == name)
        {
            found.push(declared);
            pending.extend(declared.extra_bases.iter().rev().chain(&declared.base));
        }
    }
    found
}

/// The declaration `name` means in the body of `function`.
pub(crate) fn declaration_in<'mir>(
    mir: &'mir Mir,
    function: &'mir MirFunction,
    name: Symbol,
) -> Option<(ParamOwner<'mir>, &'mir TypeParamDef)> {
    let named = |params: &'mir [TypeParamDef]| params.iter().find(|param| param.name == name);
    if let Some(own) = named(&function.type_params) {
        return Some((ParamOwner::Function, own));
    }
    enclosing_classes(mir, function)
        .into_iter()
        .find_map(|class| Some((ParamOwner::Class(class), named(&class.type_params)?)))
}

/// A field a body writes on a value of a bounded type parameter.
#[derive(Debug, Clone, Copy)]
pub(crate) struct BoundWrite {
    /// The class or interface that bounds the parameter.
    pub(crate) bound: Symbol,
    /// The declaration's class, when a class declares the parameter.
    pub(crate) class: Option<Symbol>,
    /// The parameter.
    pub(crate) param: Symbol,
    /// The field.
    pub(crate) field: Symbol,
}

/// Every field write through a type parameter's bound (`a.hits = 1`, `a: A`).
pub(crate) fn bound_writes(mir: &Mir) -> Vec<BoundWrite> {
    let owners = crate::emitter::typedness::closure_owners(mir);
    let functions = mir
        .functions
        .iter()
        .map(|function| (Some(function), &function.locals, &function.blocks));
    let closures = mir.closures.iter().map(|closure| {
        let owner = owners
            .get(&closure.id)
            .and_then(|index| mir.functions.get(*index));
        (owner, &closure.locals, &closure.blocks)
    });
    let mut found = Vec::new();
    for (owner, locals, blocks) in functions.chain(closures) {
        for statement in blocks.iter().flat_map(|block| &block.statements) {
            let Statement::AssignPlace {
                place: Place::Field { base, field },
                ..
            } = statement
            else {
                continue;
            };
            let Some(Type::TypeParam { name }) = locals
                .get(base.index())
                .and_then(|local| mir.types.get(local.ty))
            else {
                continue;
            };
            let Some((declared, param)) =
                owner.and_then(|function| declaration_in(mir, function, *name))
            else {
                continue;
            };
            if let Some(bound) = crate::bound_traits::constraint_bound(mir, param.constraint) {
                found.push(BoundWrite {
                    bound,
                    class: match declared {
                        ParamOwner::Class(class) => Some(class.name),
                        ParamOwner::Function => None,
                    },
                    param: *name,
                    field: *field,
                });
            }
        }
    }
    found
}

/// A type argument a class is given, where it is written.
#[derive(Debug, Clone, Copy)]
pub(crate) struct GivenArgument<'mir> {
    /// The class.
    pub(crate) class: Symbol,
    /// Which of its type parameters the argument is for.
    pub(crate) position: usize,
    /// The argument.
    pub(crate) ty: TypeId,
    /// The declaration the argument means, when it is a type parameter in scope.
    pub(crate) declared: Option<&'mir TypeParamDef>,
}

/// Every argument the program gives the type parameters of `classes`.
pub(crate) fn given_arguments<'mir>(
    mir: &'mir Mir,
    classes: &HashSet<Symbol>,
) -> Vec<GivenArgument<'mir>> {
    let owners = crate::emitter::typedness::closure_owners(mir);
    let mut found = Vec::new();
    for function in &mir.functions {
        let locals = function.locals.iter().map(|local| local.ty);
        let mut walk = ArgumentWalk::new(mir, classes, |name| {
            declaration_in(mir, function, name).map(|(_, param)| param)
        });
        locals
            .chain([function.return_ty])
            .for_each(|ty| walk.visit(ty));
        found.append(&mut walk.found);
    }
    for closure in &mir.closures {
        let owner = owners
            .get(&closure.id)
            .and_then(|index| mir.functions.get(*index));
        let mut walk = ArgumentWalk::new(mir, classes, |name| {
            declaration_in(mir, owner?, name).map(|(_, param)| param)
        });
        let locals = closure.locals.iter().map(|local| local.ty);
        locals
            .chain([closure.return_ty])
            .for_each(|ty| walk.visit(ty));
        found.append(&mut walk.found);
    }
    let records = mir
        .classes
        .iter()
        .map(|class| (&class.type_params, &class.fields))
        .chain(
            mir.interfaces
                .iter()
                .map(|record| (&record.type_params, &record.fields)),
        );
    for (params, fields) in records {
        let mut walk = ArgumentWalk::new(mir, classes, |name| {
            params.iter().find(|param| param.name == name)
        });
        for field in fields {
            walk.visit(field.ty);
        }
        found.append(&mut walk.found);
    }
    for class in &mir.classes {
        let mut walk = ArgumentWalk::new(mir, classes, |name| {
            class.type_params.iter().find(|param| param.name == name)
        });
        if let Some(base) = class.base {
            walk.give(base, &class.base_args);
        }
        found.append(&mut walk.found);
    }
    found
}

/// A walk of the types one scope spells.
struct ArgumentWalk<'mir, 'scope, F> {
    /// The program.
    mir: &'mir Mir,
    /// The classes whose arguments are looked at.
    classes: &'scope HashSet<Symbol>,
    /// The declaration of a type parameter in scope.
    declaration: F,
    /// The types already walked.
    seen: HashSet<TypeId>,
    /// What was found so far.
    found: Vec<GivenArgument<'mir>>,
}

impl<'mir, 'scope, F> ArgumentWalk<'mir, 'scope, F>
where
    F: Fn(Symbol) -> Option<&'mir TypeParamDef>,
{
    /// A walk that has seen nothing yet.
    fn new(mir: &'mir Mir, classes: &'scope HashSet<Symbol>, declaration: F) -> Self {
        Self {
            mir,
            classes,
            declaration,
            seen: HashSet::new(),
            found: Vec::new(),
        }
    }

    /// Record the arguments `args` of `class`, and what they are made of.
    fn give(&mut self, class: Symbol, args: &[TypeId]) {
        if self.classes.contains(&class) {
            for (position, ty) in args.iter().copied().enumerate() {
                let declared = match self.mir.types.get(ty) {
                    Some(Type::TypeParam { name }) => (self.declaration)(*name),
                    _ => None,
                };
                self.found.push(GivenArgument {
                    class,
                    position,
                    ty,
                    declared,
                });
            }
        }
        for ty in args {
            self.visit(*ty);
        }
    }

    /// Record the arguments `ty` and its parts give.
    fn visit(&mut self, ty: TypeId) {
        if !self.seen.insert(ty) {
            return;
        }
        match self.mir.types.get(ty) {
            Some(Type::Class { name, args }) => self.give(*name, args),
            Some(other) => other.children().for_each(|child| self.visit(child)),
            None => {}
        }
    }
}
