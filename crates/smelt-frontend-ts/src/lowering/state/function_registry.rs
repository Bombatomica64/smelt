//! Function-signature state for the module being lowered.
//!
//! [`FunctionRegistry`] owns what the lowering pass knows about *named
//! functions* before or independently of their bodies: TypeScript overload
//! signatures, rest-parameter metadata, the forward-visible signatures of
//! hoisted declarations, and the narrowing tables for user assertion
//! (`asserts value is T`) and predicate (`value is T`) functions and methods.
//!
//! # The invariants this struct owns
//!
//! * **Overloads are a source-ordered list per implementation name**, and the
//!   return type inferred for an unannotated implementation is the *last*
//!   signature's. [`FunctionRegistry::push_overload`] appends and
//!   [`FunctionRegistry::last_overload`] reads that end, so no caller re-derives
//!   the ordering rule.
//! * **A local implementation shadows imported overloads.** Overload signatures
//!   are only valid for their own implementation, so a local helper sharing a
//!   name with an imported overloaded function must not inherit its return
//!   surface. [`FunctionRegistry::shadow_implementations`] performs that
//!   shadowing as one operation over the implemented names.

use crate::context::Published;
use std::collections::{HashMap, HashSet};

use smelt_hir::{ItemId, Symbol, TypeId};

use crate::OverloadSignature;
use crate::lowering::type_predicates::PredicateKind;

use crate::context::ItemPredicate;
use crate::lowering::{AssertionNarrowing, RestParam};

/// What a name narrows by.
#[derive(Debug, Default, Clone, Copy)]
pub(in crate::lowering) struct SavedNarrowings {
    /// As a `value is T` predicate declared here, or imported with a concrete
    /// target.
    predicate: Option<AssertionNarrowing>,
    /// As an `asserts value is T` function.
    assertion: Option<AssertionNarrowing>,
    /// As a predicate another module declares.
    imported: Option<ImportedPredicate>,
    /// Whether it is `Array.isArray`.
    is_array_test: bool,
}

/// A predicate another module declares: the function, and the index of the
/// parameter it tests.
#[derive(Debug, Clone, Copy)]
pub(in crate::lowering) struct ImportedPredicate {
    /// The function.
    pub(in crate::lowering) item: ItemId,
    /// The parameter it tests.
    pub(in crate::lowering) param_index: usize,
}

/// Forward-visible signature of a hoisted function declaration.
type ForwardFunctionType = (Symbol, TypeId);

/// A class member that may carry a type predicate: the class's source name,
/// whether the member is static, and the member name.
pub(in crate::lowering) type MethodPredicateKey = (String, bool, String);

/// Named-function signature knowledge for one module.
///
/// See the module docs for the invariants this owns.
#[derive(Debug, Default)]
pub(in crate::lowering) struct FunctionRegistry {
    /// TypeScript overload signatures keyed by implementation name, in source
    /// order.
    overloads: Published<HashMap<String, Vec<OverloadSignature>>>,
    /// Rest-parameter metadata for top-level function declarations.
    rests: Published<HashMap<String, RestParam>>,
    /// Forward-visible function declaration signatures for hoisted callback
    /// calls.
    forward_types: HashMap<String, ForwardFunctionType>,
    /// User assertion functions declared with `asserts value is T`.
    assertions: HashMap<String, AssertionNarrowing>,
    /// User predicate functions declared with `value is T`.
    predicates: HashMap<String, AssertionNarrowing>,
    /// The predicates another module declares, by their names here.
    imported_predicates: HashMap<String, ImportedPredicate>,
    /// The module bindings that hold `Array.isArray`.
    array_tests: HashSet<String>,
    /// Class methods whose return annotation is a type predicate, keyed by
    /// member and by which kind of predicate it is.
    method_predicates: HashMap<(MethodPredicateKey, PredicateKind), AssertionNarrowing>,
}

impl FunctionRegistry {
    /// Append one overload signature for `name`, preserving source order.
    pub(in crate::lowering) fn push_overload(
        &mut self,
        name: String,
        signature: OverloadSignature,
    ) {
        self.overloads
            .write()
            .entry(name)
            .or_default()
            .push(signature);
    }

    /// Return every overload signature recorded for `name`.
    pub(in crate::lowering) fn overloads(&self, name: &str) -> Option<&Vec<OverloadSignature>> {
        self.overloads.get(name)
    }

    /// Return the last overload signature declared for `name`.
    ///
    /// An unannotated implementation infers its return type from this end of the
    /// list, which is why the ordering rule lives here.
    pub(in crate::lowering) fn last_overload(&self, name: &str) -> Option<&OverloadSignature> {
        self.overloads
            .get(name)
            .and_then(|signatures| signatures.last())
    }

    /// Return whether `name` carries overload signatures.
    pub(in crate::lowering) fn has_overloads(&self, name: &str) -> bool {
        self.overloads.contains_key(name)
    }

    /// Replace the overload signatures recorded for `name`.
    pub(in crate::lowering) fn set_overloads(
        &mut self,
        name: String,
        signatures: Vec<OverloadSignature>,
    ) {
        self.overloads.write().insert(name, signatures);
    }

    /// Drop imported overloads shadowed by implementations in this module.
    ///
    /// Each implemented name is left with an empty signature list rather than
    /// removed, so a later lookup sees "declared here, no overloads" instead of
    /// falling back to the imported surface.
    pub(in crate::lowering) fn shadow_implementations(&mut self, implemented: &HashSet<String>) {
        #[expect(clippy::iter_over_hash_type, reason = "keyed inserts of one value")]
        for name in implemented {
            self.overloads.write().insert(name.clone(), Vec::new());
        }
    }

    /// Return the rest-parameter metadata of the function named `name`.
    pub(in crate::lowering) fn rest(&self, name: &str) -> Option<RestParam> {
        self.rests.get(name).copied()
    }

    /// Record the rest-parameter metadata of the function named `name`.
    pub(in crate::lowering) fn set_rest(&mut self, name: String, rest: RestParam) {
        self.rests.write().insert(name, rest);
    }

    /// Record the forward-visible signature of a hoisted function declaration.
    pub(in crate::lowering) fn set_forward_type(
        &mut self,
        name: String,
        symbol: Symbol,
        ty: TypeId,
    ) {
        self.forward_types.insert(name, (symbol, ty));
    }

    /// Return the narrowing performed by the assertion function `name`.
    pub(in crate::lowering) fn assertion(&self, name: &str) -> Option<AssertionNarrowing> {
        self.assertions.get(name).copied()
    }

    /// Record the narrowing performed by an `asserts value is T` function.
    pub(in crate::lowering) fn set_assertion(
        &mut self,
        name: String,
        narrowing: AssertionNarrowing,
    ) {
        self.assertions.insert(name, narrowing);
    }

    /// Return the narrowing performed by the predicate function `name`.
    pub(in crate::lowering) fn predicate(&self, name: &str) -> Option<AssertionNarrowing> {
        self.predicates.get(name).copied()
    }

    /// Record the narrowing performed by a `value is T` predicate function.
    pub(in crate::lowering) fn set_predicate(
        &mut self,
        name: String,
        narrowing: AssertionNarrowing,
    ) {
        self.predicates.insert(name, narrowing);
    }

    /// Remove and return what the name `name` narrows by, for a binding that
    /// hides it to restore with [`Self::restore_narrowings`].
    pub(in crate::lowering) fn take_narrowings(&mut self, name: &str) -> SavedNarrowings {
        SavedNarrowings {
            predicate: self.predicates.remove(name),
            assertion: self.assertions.remove(name),
            imported: self.imported_predicates.remove(name),
            is_array_test: self.array_tests.remove(name),
        }
    }

    /// Put back what [`Self::take_narrowings`] took for `name`.
    pub(in crate::lowering) fn restore_narrowings(&mut self, name: &str, saved: SavedNarrowings) {
        let SavedNarrowings {
            predicate,
            assertion,
            imported,
            is_array_test,
        } = saved;
        let _ = self.take_narrowings(name);
        let key = || name.to_owned();
        self.predicates
            .extend(predicate.map(|found| (key(), found)));
        self.assertions
            .extend(assertion.map(|found| (key(), found)));
        self.imported_predicates
            .extend(imported.map(|found| (key(), found)));
        self.array_tests.extend(is_array_test.then(key));
    }

    /// Record what `item`, a predicate or assertion another module declares,
    /// narrows under its local name here.
    pub(in crate::lowering) fn adopt_predicate(
        &mut self,
        name: String,
        item: ItemId,
        declared: ItemPredicate,
    ) {
        let param_index = declared.param_index;
        let narrowing = AssertionNarrowing {
            param_index,
            target: declared.target,
        };
        if declared.is_assertion {
            self.set_assertion(name, narrowing);
            return;
        }
        if declared.has_carrier {
            self.set_predicate(name.clone(), narrowing);
        }
        self.imported_predicates
            .insert(name, ImportedPredicate { item, param_index });
    }

    /// The predicate another module declares that `name` names. A library's
    /// `isKey(path)` answers `false` for string paths it would still accept, so
    /// its false branch proves less than the signature claims. What it proves
    /// is what its body says of each type.
    pub(in crate::lowering) fn imported_predicate(&self, name: &str) -> Option<ImportedPredicate> {
        self.imported_predicates.get(name).copied()
    }

    /// Record that the module binding `name` holds `Array.isArray`.
    pub(in crate::lowering) fn set_array_test(&mut self, name: String) {
        self.array_tests.insert(name);
    }

    /// Whether the module binding `name` holds `Array.isArray`.
    pub(in crate::lowering) fn is_array_test(&self, name: &str) -> bool {
        self.array_tests.contains(name)
    }

    /// Return the `kind` predicate declared by the class member `key`.
    pub(in crate::lowering) fn method_type_predicate(
        &self,
        key: &MethodPredicateKey,
        kind: PredicateKind,
    ) -> Option<AssertionNarrowing> {
        self.method_predicates.get(&(key.clone(), kind)).copied()
    }

    /// Record the `kind` predicate declared by the class member `key`.
    pub(in crate::lowering) fn set_method_type_predicate(
        &mut self,
        key: MethodPredicateKey,
        kind: PredicateKind,
        narrowing: AssertionNarrowing,
    ) {
        self.method_predicates.insert((key, kind), narrowing);
    }
}

#[cfg(test)]
mod tests {
    use super::FunctionRegistry;
    use crate::{CloserResults, OverloadSignature};
    use smelt_hir::TypeId;
    use std::collections::HashSet;

    /// Build an overload signature identified by its return type.
    fn signature(return_ty: u32) -> OverloadSignature {
        OverloadSignature {
            declared_at: (String::new(), 0),
            type_params: Vec::new(),
            params: Vec::new(),
            rest: None,
            required_params: None,
            return_ty: TypeId(return_ty),
            deferred_return: None,
            deferred_params: Vec::new(),
            accesses: Vec::new(),
            is_async: false,
            param_names: Vec::new(),
            bindings: Vec::new(),
            keeps_arity: false,
            closer_results: CloserResults::None,
            read_by_key: Vec::new(),
            by_argument: Vec::new(),
            given: Vec::new(),
        }
    }

    /// Overloads keep source order and the last one is what an unannotated
    /// implementation infers its return type from.
    #[test]
    fn overloads_keep_source_order_and_last_wins() {
        let mut functions = FunctionRegistry::default();
        functions.push_overload("f".to_owned(), signature(1));
        functions.push_overload("f".to_owned(), signature(2));

        assert_eq!(functions.overloads("f").map(Vec::len), Some(2));
        assert_eq!(
            functions
                .last_overload("f")
                .map(|signature| signature.return_ty),
            Some(TypeId(2))
        );
    }

    /// A local implementation shadows imported overloads: the name stays known
    /// but carries no signatures, so lookup cannot fall back to the import.
    #[test]
    fn shadowing_leaves_the_name_known_with_no_signatures() {
        let mut functions = FunctionRegistry::default();
        functions.push_overload("imported".to_owned(), signature(1));
        functions.shadow_implementations(&HashSet::from(["imported".to_owned()]));

        assert!(functions.has_overloads("imported"));
        assert_eq!(functions.overloads("imported").map(Vec::len), Some(0));
        assert!(functions.last_overload("imported").is_none());
    }
}
