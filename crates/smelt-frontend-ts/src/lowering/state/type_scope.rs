//! Type-level declaration state for the module being lowered.
//!
//! [`TypeScope`] owns the type surface that is not an interface or a class: the
//! fields carried by structural type aliases, the fields attached to callable
//! intersection types, which aliases spell a callable-object surface, the
//! namespace path currently qualifying type-only declarations, and the two
//! parallel stacks of active generic type parameters.
//!
//! # The invariants this struct owns
//!
//! * **Type-parameter scopes are a paired stack.** A generic declaration
//!   contributes both a name-to-type scope and a symbol-to-constraint scope, and
//!   the two must be popped together — [`TypeScope::pop_param_scope`] pops both,
//!   so a caller cannot leave one stack deeper than the other and silently
//!   resolve a stale constraint. The two pushes stay separate because a
//!   constraint may reference the parameters of its own declaration
//!   (`<T, U extends T>`), so the name scope has to be visible while the
//!   constraints are being lowered.
//! * **Namespace qualification is a stack, not a string.** `qualify` is the only
//!   way to read it, so a type declared inside `namespace A.B` cannot be
//!   registered under an unqualified name by accident.

use crate::context::Published;
use std::collections::{HashMap, HashSet};

use smelt_hir::{Field, Symbol, TypeId};

/// Type-level lookups and active generic scopes for one module.
///
/// See the module docs for the invariants this owns.
#[derive(Debug, Default)]
pub(in crate::lowering) struct TypeScope {
    /// Fields carried by structural type aliases.
    alias_fields: Published<HashMap<Symbol, Vec<Field>>>,
    /// The base, with its type arguments, of each class a reader may see before
    /// its declaration lowers.
    class_bases_ahead: HashMap<Symbol, (Symbol, Vec<TypeId>)>,
    /// Fields attached to callable intersection types.
    callable_fields: Published<HashMap<TypeId, Vec<Field>>>,
    /// Type aliases whose source surface is a callable object intersection.
    callable_object_aliases: Published<HashSet<Symbol>>,
    /// Namespace path currently qualifying type-only declarations.
    namespace_prefix: Vec<String>,
    /// Active generic type parameter scopes, innermost last.
    param_scopes: Vec<HashMap<String, TypeId>>,
    /// Constraints for active generic type parameters, innermost last.
    param_constraint_scopes: Vec<HashMap<Symbol, TypeId>>,
    /// Type parameters that are what a promise given to their function gives.
    promised_params: HashSet<Symbol>,
    /// Source names of the types the current module declares at top level.
    ///
    /// A module-scope `interface`/`type`/`class`/`enum` binds its name for the
    /// whole module, so a type reference spelled with that name means the
    /// declaration, not a same-spelled global lib type (Hono's
    /// `interface Set<E> { (key, value): void }` is not the builtin `Set<T>`).
    /// Filled once by the module prepass, before any type reference is lowered.
    module_type_names: HashSet<String>,
}

impl TypeScope {
    /// Build the scope a fresh module starts from.
    ///
    /// `alias_fields`, `callable_fields` and `callable_object_aliases` carry the
    /// type surface published by earlier modules; the stacks start empty.
    pub(in crate::lowering) fn new(
        alias_fields: Published<HashMap<Symbol, Vec<Field>>>,
        callable_fields: Published<HashMap<TypeId, Vec<Field>>>,
        callable_object_aliases: Published<HashSet<Symbol>>,
    ) -> Self {
        Self {
            alias_fields,
            callable_fields,
            callable_object_aliases,
            ..Self::default()
        }
    }

    /// Return the structural fields recorded for the type alias `name`.
    pub(in crate::lowering) fn alias_fields(&self, name: Symbol) -> Option<&Vec<Field>> {
        self.alias_fields.get(&name)
    }

    /// Record the structural fields of the type alias `name`.
    pub(in crate::lowering) fn set_alias_fields(&mut self, name: Symbol, fields: Vec<Field>) {
        self.alias_fields.write().insert(name, fields);
    }

    /// Forget the structural fields recorded for the type alias `name`.
    pub(in crate::lowering) fn clear_alias_fields(&mut self, name: Symbol) {
        self.alias_fields.write().remove(&name);
    }

    /// Record that the class `name`, which has not lowered, extends `base`.
    pub(in crate::lowering) fn set_class_base_ahead(
        &mut self,
        name: Symbol,
        base: Symbol,
        base_args: Vec<TypeId>,
    ) {
        self.class_bases_ahead.insert(name, (base, base_args));
    }

    /// The base recorded by [`Self::set_class_base_ahead`].
    pub(in crate::lowering) fn class_base_ahead(
        &self,
        name: Symbol,
    ) -> Option<&(Symbol, Vec<TypeId>)> {
        self.class_bases_ahead.get(&name)
    }

    /// Return the fields attached to a callable intersection type.
    pub(in crate::lowering) fn callable_fields(&self, ty: TypeId) -> Option<&Vec<Field>> {
        self.callable_fields.get(&ty)
    }

    /// Record the fields attached to a callable intersection type.
    pub(in crate::lowering) fn set_callable_fields(&mut self, ty: TypeId, fields: Vec<Field>) {
        self.callable_fields.write().insert(ty, fields);
    }

    /// Return whether an alias spells a callable-object intersection surface.
    pub(in crate::lowering) fn is_callable_object_alias(&self, name: Symbol) -> bool {
        self.callable_object_aliases.contains(&name)
    }

    /// Record that an alias spells a callable-object intersection surface.
    pub(in crate::lowering) fn mark_callable_object_alias(&mut self, name: Symbol) {
        self.callable_object_aliases.write().insert(name);
    }

    /// Record the type names the current module declares at top level.
    pub(in crate::lowering) fn declare_module_type_names(&mut self, names: HashSet<String>) {
        self.module_type_names = names;
    }

    /// Return whether the current module declares a top-level type named `name`.
    pub(in crate::lowering) fn module_declares_type_name(&self, name: &str) -> bool {
        self.module_type_names.contains(name)
    }

    /// Enter a TypeScript namespace for type-only declarations.
    pub(in crate::lowering) fn push_namespace(&mut self, name: String) {
        self.namespace_prefix.push(name);
    }

    /// Whether a type parameter is in scope here.
    pub(in crate::lowering) fn has_param(&self) -> bool {
        self.param_scopes.iter().any(|scope| !scope.is_empty())
    }

    /// Leave the innermost TypeScript namespace.
    pub(in crate::lowering) fn pop_namespace(&mut self) {
        self.namespace_prefix.pop();
    }

    /// Prefix a local type declaration name with the active namespace path.
    pub(in crate::lowering) fn qualify(&self, name: &str) -> String {
        if self.namespace_prefix.is_empty() {
            return name.to_owned();
        }
        format!("{}.{}", self.namespace_prefix.join("."), name)
    }

    /// What `name` is called when the namespaces around declare it, from the innermost
    /// one outwards. Empty outside a namespace.
    pub(in crate::lowering) fn enclosing_names(&self, name: &str) -> Vec<String> {
        (1..=self.namespace_prefix.len())
            .rev()
            .filter_map(|depth| self.namespace_prefix.get(..depth))
            .map(|path| format!("{}.{name}", path.join(".")))
            .collect()
    }

    /// Push the name-to-type scope of a generic declaration.
    ///
    /// Pair it with [`Self::push_param_constraints`] and close both with
    /// [`Self::pop_param_scope`].
    pub(in crate::lowering) fn push_param_types(&mut self, scope: HashMap<String, TypeId>) {
        self.param_scopes.push(scope);
    }

    /// Push the constraint scope of the generic declaration whose names were
    /// pushed by [`Self::push_param_types`].
    pub(in crate::lowering) fn push_param_constraints(
        &mut self,
        constraints: HashMap<Symbol, TypeId>,
    ) {
        self.param_constraint_scopes.push(constraints);
    }

    /// Record that a promise given to its function gives the type parameter
    /// `name`, which is therefore no promise itself.
    pub(in crate::lowering) fn set_promised_param(&mut self, name: Symbol) {
        self.promised_params.insert(name);
    }

    /// Whether [`Self::set_promised_param`] recorded `name`.
    pub(in crate::lowering) fn is_promised_param(&self, name: Symbol) -> bool {
        self.promised_params.contains(&name)
    }

    /// Fold the innermost generic scope into the one enclosing it: its names
    /// become the enclosing declaration's own.
    pub(in crate::lowering) fn merge_param_scope_into_enclosing(&mut self) {
        if self.param_scopes.len() < 2 {
            return;
        }
        if let (Some(names), Some(constraints)) =
            (self.param_scopes.pop(), self.param_constraint_scopes.pop())
        {
            if let Some(enclosing) = self.param_scopes.last_mut() {
                enclosing.extend(names);
            }
            if let Some(enclosing) = self.param_constraint_scopes.last_mut() {
                enclosing.extend(constraints);
            }
        }
    }

    /// Resolve `name` in the innermost generic scope to `ty` from now on (a
    /// closure's own type parameter instantiated at its contextual type).
    pub(in crate::lowering) fn rebind_innermost(&mut self, name: &str, ty: TypeId) {
        if let Some(scope) = self.param_scopes.last_mut() {
            scope.insert(name.to_owned(), ty);
        }
    }

    /// Whether a generic scope enclosing the innermost one resolves some name
    /// to `ty`.
    pub(in crate::lowering) fn enclosing_scopes_hold(&self, ty: TypeId) -> bool {
        let enclosing = self.param_scopes.len().saturating_sub(1);
        self.param_scopes
            .iter()
            .take(enclosing)
            .any(|scope| scope.values().any(|held| *held == ty))
    }

    /// Whether any generic scope resolves some name to `ty`.
    pub(in crate::lowering) fn any_scope_holds(&self, ty: TypeId) -> bool {
        self.param_scopes
            .iter()
            .any(|scope| scope.values().any(|held| *held == ty))
    }

    /// Pop a generic declaration's name *and* constraint scopes together.
    pub(in crate::lowering) fn pop_param_scope(&mut self) {
        self.param_scopes.pop();
        self.param_constraint_scopes.pop();
    }

    /// Resolve a type parameter by source name, innermost scope first.
    pub(in crate::lowering) fn param_type(&self, name: &str) -> Option<TypeId> {
        self.param_scopes
            .iter()
            .rev()
            .find_map(|scope| scope.get(name).copied())
    }

    /// Resolve an active type parameter's constraint, innermost scope first.
    pub(in crate::lowering) fn param_constraint(&self, name: Symbol) -> Option<TypeId> {
        self.param_constraint_scopes
            .iter()
            .rev()
            .find_map(|scope| scope.get(&name).copied())
    }
}

#[cfg(test)]
mod tests {
    use super::TypeScope;
    use smelt_hir::{Symbol, TypeId};
    use std::collections::HashMap;

    /// Popping a generic scope closes the name and constraint stacks together,
    /// so an outer declaration's constraint cannot outlive its parameters.
    #[test]
    fn popping_a_param_scope_closes_both_stacks() {
        let mut scope = TypeScope::default();
        scope.push_param_types(HashMap::from([("T".to_owned(), TypeId(1))]));
        scope.push_param_constraints(HashMap::from([(Symbol(1), TypeId(2))]));

        assert_eq!(scope.param_type("T"), Some(TypeId(1)));
        assert_eq!(scope.param_constraint(Symbol(1)), Some(TypeId(2)));

        scope.pop_param_scope();
        assert_eq!(scope.param_type("T"), None);
        assert_eq!(scope.param_constraint(Symbol(1)), None);
    }

    /// Namespace qualification composes the active path.
    #[test]
    fn qualify_uses_the_active_namespace_path() {
        let mut scope = TypeScope::default();
        assert_eq!(scope.qualify("Shape"), "Shape");
        scope.push_namespace("A".to_owned());
        scope.push_namespace("B".to_owned());
        assert_eq!(scope.qualify("Shape"), "A.B.Shape");
        assert_eq!(scope.enclosing_names("Shape"), ["A.B.Shape", "A.Shape"]);
        scope.pop_namespace();
        assert_eq!(scope.qualify("Shape"), "A.Shape");
    }
}
