//! Constant-value state for the module being lowered.
//!
//! [`ConstRegistry`] owns the five name-keyed constant tables the lowering pass
//! folds through — literal constants, `RegExp` literals, object constants,
//! array/set collections and the value projections of object constants — plus
//! what each `enum` folds to.
//!
//! # The invariants this struct owns
//!
//! * **A constant is one name resolving to at most one kind of folded value**,
//!   and "is this name a constant at all?" is a single question
//!   ([`ConstRegistry::is_folded_const`]).

use crate::context::Published;
use std::collections::HashMap;
use std::rc::Rc;

use smelt_hir::TypeId;

use crate::ObjectConst;
use crate::lowering::resolve::EnumBinding;
use crate::lowering::{ConstCollection, ConstLiteral, EnumFacts};

/// A `RegExp` literal constant.
#[derive(Debug, Clone)]
pub(in crate::lowering) struct ConstRegexp {
    /// The pattern source, without the flags.
    pub(in crate::lowering) pattern: String,
    /// The flags as written.
    pub(in crate::lowering) flags: String,
    /// The `RegExp` HIR type.
    pub(in crate::lowering) ty: TypeId,
    /// The declaring literal. It names the ONE `RegExp` object the module
    /// builds, so every read shares its slot, `lastIndex` included (see
    /// `lowering::module_init::identity_slots`).
    pub(in crate::lowering) site: smelt_hir::Span,
    /// Whether a function of the module, or another module, reads the constant.
    /// The module body then reads the shared slot as well, and its declaration
    /// makes no local.
    pub(in crate::lowering) is_shared: bool,
}

/// Every folded constant visible to the module being lowered. It starts empty:
/// another module's constant is visible only through an import, which binds it
/// under the local name (`ModuleBuilder::bind_declaration`).
///
/// See the module docs for the invariants this owns.
#[derive(Debug, Default)]
pub(in crate::lowering) struct ConstRegistry {
    /// Literal constants this module declares or imports.
    literals: HashMap<String, ConstLiteral>,
    /// What each `enum` this module declares or imports folds to.
    enums: Published<HashMap<String, Rc<EnumFacts>>>,
    /// `RegExp` literal constants visible from nested function bodies.
    regexps: HashMap<String, ConstRegexp>,
    /// Object literal constants this module declares or imports.
    objects: Published<HashMap<String, ObjectConst>>,
    /// What the object constants lifted to a module slot were declared with.
    lifted_objects: HashMap<String, ObjectConst>,
    /// Array/set constants visible from nested function bodies.
    collections: Published<HashMap<String, ConstCollection>>,
    /// Object constants whose values can be projected by `Object.values`.
    object_value_collections: Published<HashMap<String, ConstCollection>>,
}

impl ConstRegistry {
    /// Return whether `name` resolves to a folded literal, object, or collection constant.
    ///
    /// Used both to decide that an import alias already has concrete metadata
    /// and to recognize a resolvable module reference.
    pub(in crate::lowering) fn is_folded_const(&self, name: &str) -> bool {
        self.literals.contains_key(name)
            || self.objects.contains_key(name)
            || self.collections.contains_key(name)
    }

    /// Return the folded literal constant named `name`.
    pub(in crate::lowering) fn literal(&self, name: &str) -> Option<&ConstLiteral> {
        self.literals.get(name)
    }

    /// Return whether `name` is a folded literal constant.
    pub(in crate::lowering) fn has_literal(&self, name: &str) -> bool {
        self.literals.contains_key(name)
    }

    /// Record a folded literal constant.
    pub(in crate::lowering) fn set_literal(&mut self, name: String, value: ConstLiteral) {
        self.literals.insert(name, value);
    }

    /// Return whether `name` names an `enum` this module declares or imports.
    ///
    /// Only the resolver asks: whether a READ of `name` is the enum also
    /// depends on the lexical scope (`crate::lowering::resolve`).
    pub(in crate::lowering) fn has_enum(&self, name: &str) -> bool {
        self.enums.contains_key(name)
    }

    /// Return what the resolved `enum` folds to.
    ///
    /// Takes an [`EnumBinding`], which only `ModuleBuilder::resolve_value`
    /// mints after asking the lexical scope, so a parameter that shadows the
    /// enum (`function f(Mode: { Fast: number })`) can never fold to a member.
    pub(in crate::lowering) fn enum_facts(
        &self,
        binding: &EnumBinding<'_>,
    ) -> Option<&Rc<EnumFacts>> {
        self.enums.get(binding.name())
    }

    /// Record what one `enum` folds to.
    pub(in crate::lowering) fn set_enum(&mut self, enum_name: String, facts: Rc<EnumFacts>) {
        self.enums.write().insert(enum_name, facts);
    }

    /// Return the `RegExp` literal constant named `name`.
    pub(in crate::lowering) fn regexp(&self, name: &str) -> Option<&ConstRegexp> {
        self.regexps.get(name)
    }

    /// Record that `name`, if it is a `RegExp` constant, is read outside the
    /// module body.
    pub(in crate::lowering) fn share_regexp(&mut self, name: &str) {
        if let Some(regexp) = self.regexps.get_mut(name) {
            regexp.is_shared = true;
        }
    }

    /// Record a `RegExp` literal constant.
    pub(in crate::lowering) fn set_regexp(&mut self, name: String, value: ConstRegexp) {
        self.regexps.insert(name, value);
    }

    /// Return the object constant named `name`.
    pub(in crate::lowering) fn object(&self, name: &str) -> Option<&ObjectConst> {
        self.objects.get(name)
    }

    /// Return whether `name` is an object constant.
    pub(in crate::lowering) fn has_object(&self, name: &str) -> bool {
        self.objects.contains_key(name)
    }

    /// Record an object constant.
    pub(in crate::lowering) fn set_object(&mut self, name: String, value: ObjectConst) {
        self.objects.write().insert(name, value);
    }

    /// Return the array/set constant named `name`.
    pub(in crate::lowering) fn collection(&self, name: &str) -> Option<&ConstCollection> {
        self.collections.get(name)
    }

    /// Record an array/set constant.
    pub(in crate::lowering) fn set_collection(&mut self, name: String, value: ConstCollection) {
        self.collections.write().insert(name, value);
    }

    /// Drop the folded array/set value of `name`, returning whether one existed.
    ///
    /// A binding the module mutates is not a constant: once it is lifted to a
    /// module slot its folded elements would describe only its initial value.
    pub(in crate::lowering) fn forget_collection(&mut self, name: &str) -> bool {
        self.collections.write().remove(name).is_some()
    }

    /// Drop the folded object value of `name` and its `Object.values`
    /// projection, returning whether one existed.
    ///
    /// A binding lifted to a module slot is read through the slot; a folded
    /// copy of its initializer would be a second object. Its declaration is
    /// kept apart ([`Self::lifted_object`]).
    pub(in crate::lowering) fn forget_object(&mut self, name: &str) -> bool {
        self.object_value_collections.write().remove(name);
        let Some(object) = self.objects.write().remove(name) else {
            return false;
        };
        self.lifted_objects.insert(name.to_owned(), object);
        true
    }

    /// The literal the slot `name` was declared with. Only a member no code
    /// can change may be read off it instead of the slot.
    pub(in crate::lowering) fn lifted_object(&self, name: &str) -> Option<&ObjectConst> {
        self.lifted_objects.get(name)
    }

    /// Return the `Object.values` projection of the object constant `name`.
    pub(in crate::lowering) fn object_value_collection(
        &self,
        name: &str,
    ) -> Option<&ConstCollection> {
        self.object_value_collections.get(name)
    }

    /// Record the `Object.values` projection of an object constant.
    pub(in crate::lowering) fn set_object_value_collection(
        &mut self,
        name: String,
        value: ConstCollection,
    ) {
        self.object_value_collections.write().insert(name, value);
    }
}

#[cfg(test)]
mod tests {
    use super::ConstRegistry;
    use crate::ObjectConst;
    use crate::lowering::{ConstCollection, ConstLiteral};
    use smelt_hir::{Literal, TypeId};

    /// Build a folded string literal constant.
    fn literal(text: &str) -> ConstLiteral {
        ConstLiteral {
            literal: Literal::String(text.to_owned()),
            ty: TypeId(0),
        }
    }

    /// Build an empty object constant.
    fn object() -> ObjectConst {
        ObjectConst {
            entries: Vec::new(),
            ty: TypeId(0),
            site: None,
        }
    }

    /// Build an empty array collection constant.
    fn collection() -> ConstCollection {
        ConstCollection {
            items: Vec::new(),
            ty: TypeId(0),
            is_set: false,
            site: None,
        }
    }

    /// Every kind answers the one "is this a constant?" question, so a new kind
    /// cannot be forgotten at one of the call sites that used to chain
    /// `contains_key` by hand.
    #[test]
    fn is_folded_const_covers_every_value_kind() {
        let mut consts = ConstRegistry::default();
        assert!(!consts.is_folded_const("A"));
        consts.set_literal("A".to_owned(), literal("a"));
        consts.set_object("B".to_owned(), object());
        consts.set_collection("C".to_owned(), collection());

        assert!(consts.is_folded_const("A"));
        assert!(consts.is_folded_const("B"));
        assert!(consts.is_folded_const("C"));
    }
}
