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

use crate::type_arguments::substitute_and_intern;
use crate::{FuncId, Mir};
use smelt_hir::{Symbol, TypeId};
use std::collections::{HashMap, HashSet};

/// Intern every type an inherited method or base-constructor copy is emitted
/// at, for every class that extends a generic base.
pub(in crate::lower) fn intern_inherited_member_types(mir: &mut Mir) {
    let interned_before = mir.types.all().len();
    for class_index in 0..mir.classes.len() {
        for (members, substitutions) in ancestor_substitutions(mir, class_index) {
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

/// One ancestor's members (methods and constructor) paired with the map from
/// its type parameters to their arguments in the subclass's scope.
type AncestorMembers = (Vec<FuncId>, HashMap<Symbol, TypeId>);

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
            result.push((members, map.clone()));
        }
        outer = map;
        current = base_index;
    }
    result
}
