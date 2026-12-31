//! Interning of the types an inherited member copy is emitted at.
//!
//! Smelt flattens inheritance: a base class's methods and constructor body are
//! re-emitted into every subclass's `impl` block (codegen's
//! `effective_class_methods` and `base_init`). Inside that copy the base's type
//! parameters are not declared; they stand for the subclass's arguments
//! (`class YearParser extends Parser<number>` copies `Parser::run` with `T =
//! f64`). Codegen emits the copy from a clone of the function whose types are
//! substituted. It declares unions and record helpers from the table before it
//! renders any body, so a substituted union the copy spells has to be in the
//! table first, or the copy names an enum nothing declares (E0412). This pass
//! interns those types, once, in the pass that owns the type table.
//!
//! It adds types and never rewrites one, so no existing id changes meaning.
//!
//! A copy the frontend itself files under the subclass is a function of its own,
//! so [`retype_filed_base_methods`] rewrites that one here.

use crate::opt::shared_locals::created_closures;
use crate::type_arguments::{map_stated_types, substitute_and_intern};
use crate::{FuncId, HirOrigin, LocalId, Mir};
use smelt_hir::{Symbol, Type, TypeId, TypeInterner};
use std::collections::{HashMap, HashSet};

/// Intern every type an inherited method or base-constructor copy is emitted
/// at, for every class that extends a generic base.
#[expect(
    clippy::redundant_pub_crate,
    reason = "also run on the finished program, and by no other crate"
)]
pub(crate) fn intern_inherited_member_types(mir: &mut Mir) {
    let interned_before = mir.types.all().len();
    for class_index in 0..mir.classes.len() {
        for AncestorMembers {
            members,
            substitutions,
            ..
        } in ancestor_substitutions(mir, class_index)
        {
            for member in members {
                let Some(function) = usize::try_from(member.0)
                    .ok()
                    .and_then(|index| mir.functions.get(index))
                else {
                    continue;
                };
                let mut types = Vec::new();
                crate::for_each_function_type(function, |ty| types.push(ty));
                for ty in types {
                    let substituted = substitute_and_intern(&mut mir.types, ty, &substitutions);
                    if !mir.inherited_member_types.contains(&substituted) {
                        mir.inherited_member_types.push(substituted);
                    }
                }
            }
        }
    }
    // Substitution also interns the parts of what it substitutes (the field
    // types of a generic class instantiated at the subclass's arguments, a union
    // inside a record): the copy spells those too, so every type this pass added
    // to the table is one of its types.
    let interned_after = mir.types.all().len();
    for index in interned_before..interned_after {
        if let Ok(id) = u32::try_from(index) {
            let ty = TypeId(id);
            if !mir.inherited_member_types.contains(&ty) {
                mir.inherited_member_types.push(ty);
            }
        }
    }
}

/// Give every method a class holds as its own, but whose body is a generic
/// base's, the types it has in that class.
///
/// The Python frontend files the base's methods a `super()` call reaches under
/// the class that makes the call (`IntBox.__smelt$super$IntBox$put`, the body of
/// `Box[T].put`). The method belongs to `IntBox`, which has no `T`: its
/// receiver is an `IntBox`, and each `T` in it the `int` of
/// `class IntBox(Box[int])`. Codegen needs no substitution of its own for one,
/// and whatever reads the program sees the types it is emitted at.
pub(in crate::lower) fn retype_filed_base_methods(mir: &mut Mir) {
    for class_index in 0..mir.classes.len() {
        let ancestors = ancestor_substitutions(mir, class_index);
        let Some((own_type, methods)) = mir.classes.get(class_index).map(|class| {
            let args = class
                .type_params
                .iter()
                .map(|param| Type::TypeParam { name: param.name })
                .collect::<Vec<_>>();
            ((class.name, args), class.methods.clone())
        }) else {
            continue;
        };
        let copies = methods
            .into_iter()
            .filter_map(|method| {
                let declaring = filed_copy_receiver(mir, method, own_type.0)?;
                let ancestor = ancestors.iter().find(|above| above.class == declaring)?;
                Some((method, ancestor.substitutions.clone()))
            })
            .collect::<Vec<_>>();
        if copies.is_empty() {
            continue;
        }
        let (name, params) = own_type;
        let args = params
            .into_iter()
            .map(|param| mir.types.intern(param))
            .collect();
        let owner = mir.types.intern(Type::Class { name, args });
        for (method, substitutions) in copies {
            retype_copy(
                mir,
                method,
                &CopyTypes {
                    owner,
                    substitutions,
                },
            );
        }
    }
}

/// The base class whose instance the method `method`, held by `class` as its
/// own, declares as its receiver.
fn filed_copy_receiver(mir: &Mir, method: FuncId, class: Symbol) -> Option<Symbol> {
    let function = mir.function(method)?;
    let receiver = function.locals.first()?;
    match (function.origin, mir.types.get(receiver.ty)) {
        (HirOrigin::ClassMethod { class: holder, .. }, Some(&Type::Class { name, .. }))
            if holder == class && name != class =>
        {
            Some(name)
        }
        _ => None,
    }
}

/// How the types of a base's method read in the class that holds a copy of it.
struct CopyTypes {
    /// The type of the class that holds the copy: its receiver's.
    owner: TypeId,
    /// The base's type parameters, each with its argument.
    substitutions: HashMap<Symbol, TypeId>,
}

impl CopyTypes {
    /// The type `ty` of the base's body has in the copy.
    fn of(&self, types: &mut TypeInterner, ty: TypeId) -> TypeId {
        substitute_and_intern(types, ty, &self.substitutions)
    }
}

/// Rewrite the types of the copy `method` and of the closures it creates.
fn retype_copy(mir: &mut Mir, method: FuncId, copy: &CopyTypes) {
    let Some(function) = usize::try_from(method.0)
        .ok()
        .and_then(|index| mir.functions.get_mut(index))
    else {
        return;
    };
    // An absent literal spilled into a `T` temp (`value is None`) stays a
    // literal once `T` is concrete; see `inline_absent_constant_temps`.
    let spilled = (0_u32..)
        .zip(&function.locals)
        .filter(|(_, local)| {
            matches!(mir.types.get(local.ty), Some(Type::TypeParam { name }) if copy.substitutions.contains_key(name))
        })
        .map(|(index, _)| LocalId(index))
        .collect::<Vec<_>>();
    crate::opt::inline_absent_constant_temps(function, &spilled);
    crate::map_function_types(function, |ty| copy.of(&mut mir.types, ty));
    crate::map_type_arguments(function, |ty| copy.of(&mut mir.types, ty));
    if let Some(receiver) = function.locals.first_mut() {
        receiver.ty = copy.owner;
    }
    let mut created = created_closures(&function.blocks)
        .map(|closure| (closure, Some(LocalId(0))))
        .collect::<Vec<_>>();
    while let Some((id, receiver)) = created.pop() {
        let Some(closure) = usize::try_from(id.0)
            .ok()
            .and_then(|index| mir.closures.get_mut(index))
        else {
            continue;
        };
        closure.map_types(&mut |ty| copy.of(&mut mir.types, ty));
        map_stated_types(&mut closure.blocks, |ty| copy.of(&mut mir.types, ty));
        // A closure that doesn't use the receiver can still create one whose
        // types name the base's parameters.
        let captured = closure
            .captures
            .iter_mut()
            .find(|capture| Some(capture.source_local) == receiver);
        let target = captured.and_then(|capture| {
            capture.ty = copy.owner;
            capture.target_local
        });
        if let Some(local) = target
            .and_then(|local| usize::try_from(local.0).ok())
            .and_then(|index| closure.locals.get_mut(index))
        {
            local.ty = copy.owner;
        }
        created.extend(created_closures(&closure.blocks).map(|inner| (inner, target)));
    }
}

/// The members of one ancestor of a class.
struct AncestorMembers {
    /// The ancestor.
    class: Symbol,
    /// Its methods and constructor.
    members: Vec<FuncId>,
    /// Its type parameters, each with its argument in the class's scope.
    substitutions: HashMap<Symbol, TypeId>,
}

/// For each ancestor of `mir.classes[class_index]` whose type parameters are
/// bound by the chain, its members and their substitution (interning each
/// composed argument).
fn ancestor_substitutions(mir: &mut Mir, class_index: usize) -> Vec<AncestorMembers> {
    let mut result = Vec::new();
    let mut outer: HashMap<Symbol, TypeId> = HashMap::new();
    let mut current = class_index;
    let mut seen = HashSet::new();
    while seen.insert(current) {
        let Some(class) = mir.classes.get(current) else {
            break;
        };
        let Some(base_name) = class.base else {
            break;
        };
        let base_args = class.base_args.clone();
        let Some(base_index) = mir.classes.iter().position(|item| item.name == base_name) else {
            break;
        };
        let mut map: HashMap<Symbol, TypeId> = HashMap::new();
        for (position, arg) in base_args.into_iter().enumerate() {
            let Some(param) = mir
                .classes
                .get(base_index)
                .and_then(|base| base.type_params.get(position))
                .map(|param| param.name)
            else {
                break;
            };
            let bound = substitute_and_intern(&mut mir.types, arg, &outer);
            map.insert(param, bound);
        }
        if !map.is_empty()
            && let Some(base) = mir.classes.get(base_index)
        {
            let members = base
                .methods
                .iter()
                .copied()
                .chain(base.constructor)
                .collect();
            result.push(AncestorMembers {
                class: base_name,
                members,
                substitutions: map.clone(),
            });
        }
        outer = map;
        current = base_index;
    }
    result
}
