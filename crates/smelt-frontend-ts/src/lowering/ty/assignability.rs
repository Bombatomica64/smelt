//! Type assignability: the parts of TypeScript assignability that survive Smelt's
//! erased HIR types, with the function, map and numeric compatibility rules.

use crate::lowering::{FunctionType, ModuleBuilder, Type};

impl ModuleBuilder<'_> {
    /// Return whether a lowered actual type can be assigned to an expected type.
    ///
    /// This models the parts of TypeScript assignability that survive Smelt's
    /// erased HIR types: bottom `never`, top-like annotations, union inclusion,
    /// nullish optionals, and recursive container/function shapes.
    pub(in crate::lowering) fn type_assignable_to(
        &self,
        actual: smelt_hir::TypeId,
        expected: smelt_hir::TypeId,
    ) -> bool {
        self.type_assignable_to_inner(actual, expected, 0)
    }

    /// Recursive implementation for `type_assignable_to` with a depth guard.
    pub(in crate::lowering) fn type_assignable_to_inner(
        &self,
        actual: smelt_hir::TypeId,
        expected: smelt_hir::TypeId,
        depth: usize,
    ) -> bool {
        if depth > 32 {
            return actual == expected;
        }
        let actual = self.type_param_constraint_or_self(actual);
        let expected = self.type_param_constraint_or_self(expected);
        if actual == expected {
            return true;
        }
        let Some(actual_ty) = self.ctx.krate.types.get(actual).cloned() else {
            return false;
        };
        let Some(expected_ty) = self.ctx.krate.types.get(expected).cloned() else {
            return false;
        };
        match (actual_ty, expected_ty) {
            (Type::Never, _) | (Type::None(_), Type::Optional(..)) => true,
            (_, Type::Never) | (Type::Int, Type::Float) => false,
            (_, Type::Unknown) | (Type::Unknown, _) => true,
            // An unconstrained generic parameter (constrained ones were already
            // resolved to their constraint above) is erased by tsc before Smelt
            // sees it: at any instantiated use site it stands for the concrete
            // type tsc already checked, so it is assignable in both directions
            // — including nested inside containers such as `T[]` vs `number[]`.
            (Type::TypeParam { .. } | Type::Mapped(_), _)
            | (_, Type::TypeParam { .. } | Type::Mapped(_)) => true,
            (Type::Union(actual_items), _) => actual_items
                .iter()
                .all(|item| self.type_assignable_to_inner(*item, expected, depth + 1)),
            (_, Type::Union(expected_items)) => expected_items
                .iter()
                .any(|item| self.type_assignable_to_inner(actual, *item, depth + 1)),
            (Type::Optional(actual_item, _), Type::Optional(expected_item, _))
            | (Type::List(actual_item), Type::List(expected_item))
            | (Type::Set(actual_item), Type::Set(expected_item))
            | (Type::Future(actual_item), Type::Future(expected_item)) => {
                self.type_assignable_to_inner(actual_item, expected_item, depth + 1)
            }
            (Type::Optional(..), _) => false,
            (_, Type::Optional(expected_item, _)) => {
                self.type_assignable_to_inner(actual, expected_item, depth + 1)
            }
            (Type::Tuple(actual_items), Type::Tuple(expected_items)) => {
                actual_items.len() == expected_items.len()
                    && actual_items.iter().zip(expected_items.iter()).all(
                        |(actual_item, expected_item)| {
                            self.type_assignable_to_inner(*actual_item, *expected_item, depth + 1)
                        },
                    )
            }
            (Type::Tuple(actual_items), Type::List(expected_item)) => {
                actual_items.iter().all(|actual_item| {
                    self.type_assignable_to_inner(*actual_item, expected_item, depth + 1)
                })
            }
            // `Dict` and `JsMap` are structurally identical and share the same
            // internal machinery: `JsMap` exists only to preserve the `Map`
            // spelling through interning so erasure can stamp the `__smelt_map`
            // marker. At the type-check level the source-spelling distinction is
            // irrelevant, so the two are assignable in both directions with the
            // same recursive key/value check.
            (
                Type::Dict(actual_key, actual_value) | Type::JsMap(actual_key, actual_value),
                Type::Dict(expected_key, expected_value)
                | Type::JsMap(expected_key, expected_value),
            ) => {
                self.type_assignable_to_inner(actual_key, expected_key, depth + 1)
                    && self.type_assignable_to_inner(actual_value, expected_value, depth + 1)
            }
            (Type::Function(actual_fn), Type::Function(expected_fn)) => {
                Self::function_arity_assignable(&actual_fn, &expected_fn)
                    && self.function_async_assignable(&actual_fn, &expected_fn, depth)
                    && actual_fn
                        .params
                        .iter()
                        .enumerate()
                        .all(|(index, actual_param)| {
                            // A parameter at or past the expected rest takes
                            // that rest's elements by position, as TypeScript
                            // compares it: `(a: number) => ..` inhabits
                            // `(...args: number[]) => ..`. A rest of the actual
                            // function at the same index is a list against a
                            // list.
                            let expected_param = if actual_fn.rest == Some(index) {
                                expected_fn.params.get(index).copied()
                            } else {
                                self.contextual_param_type_at(&expected_fn, index)
                            };
                            expected_param.is_none_or(|expected_param| {
                                self.type_assignable_to_inner(
                                    expected_param,
                                    *actual_param,
                                    depth + 1,
                                )
                            })
                        })
                    && self.type_assignable_to_inner(
                        actual_fn.return_ty,
                        expected_fn.return_ty,
                        depth + 1,
                    )
            }
            (
                Type::Class {
                    name: actual_name,
                    args: actual_args,
                },
                Type::Class {
                    name: expected_name,
                    args: expected_args,
                },
            ) => {
                actual_name == expected_name
                    && actual_args.len() == expected_args.len()
                    && actual_args.iter().zip(expected_args.iter()).all(
                        |(actual_arg, expected_arg)| {
                            self.type_assignable_to_inner(*actual_arg, *expected_arg, depth + 1)
                        },
                    )
            }
            (actual_ty, expected_ty) => actual_ty == expected_ty,
        }
    }

    /// Return whether a function VALUE of `actual` can be adapted to `expected`
    /// by ignoring the arguments it does not declare.
    ///
    /// JavaScript drops the trailing arguments a callback does not name, so
    /// `() => boolean` inhabits `(attempt: number) => boolean` and TypeScript
    /// reduces the union of the two to the wider one. A Rust closure has a fixed
    /// arity, so the adaptation is not free: the Rust backend renders it with the
    /// arity-widening branch of its function-shape adapter. That is why this is a
    /// separate question from [`Self::function_arity_assignable`], which answers
    /// whether the value can be used AS IS.
    ///
    /// Only a narrower value with the same parameter prefix, the same async bit
    /// and an assignable return type widens; a rest parameter in the value is
    /// left to the ordinary assignability rule, which already covers it.
    pub(in crate::lowering) fn function_value_widens_to(
        &self,
        actual: smelt_hir::TypeId,
        expected: smelt_hir::TypeId,
    ) -> bool {
        let (Some(Type::Function(actual_fn)), Some(Type::Function(expected_fn))) = (
            self.ctx.krate.types.get(actual).cloned(),
            self.ctx.krate.types.get(expected).cloned(),
        ) else {
            return false;
        };
        if actual_fn.rest.is_some() || actual_fn.params.len() >= expected_fn.params.len() {
            return false;
        }
        actual_fn.is_async == expected_fn.is_async
            && actual_fn
                .params
                .iter()
                .zip(expected_fn.params.iter())
                .all(|(actual_param, expected_param)| actual_param == expected_param)
            && self.type_assignable_to(actual_fn.return_ty, expected_fn.return_ty)
    }

    /// Return whether a function VALUE of `actual` reaches `expected` through
    /// a view of the generator it returns: the same parameters and async bit,
    /// and two synchronous generators whose channels are assignable in the
    /// direction each value travels (yield and return out of the callee, the
    /// resumed value in).
    ///
    /// `function* g(): Generator<number>` at a `() => Iterator<number>` slot
    /// differs only in the resume channel (TypeScript's `unknown` against the
    /// iterator's own), which TypeScript accepts. The representations differ
    /// (`SmeltGenerator<f64, (), SmeltUnknown>` vs `SmeltGenerator<f64, (),
    /// ()>`), so the value is not usable as is: the Rust backend wraps it in
    /// its function-shape adapter, which views the returned generator through
    /// `SmeltGenerator::adapt`.
    pub(in crate::lowering) fn function_value_adapts_generator_to(
        &self,
        actual: smelt_hir::TypeId,
        expected: smelt_hir::TypeId,
    ) -> bool {
        let (Some(Type::Function(actual_fn)), Some(Type::Function(expected_fn))) = (
            self.ctx.krate.types.get(actual).cloned(),
            self.ctx.krate.types.get(expected).cloned(),
        ) else {
            return false;
        };
        let (
            Some(Type::Generator {
                is_async: false,
                yield_ty: actual_yield,
                return_ty: actual_return,
                next_ty: actual_next,
            }),
            Some(Type::Generator {
                is_async: false,
                yield_ty: expected_yield,
                return_ty: expected_return,
                next_ty: expected_next,
            }),
        ) = (
            self.ctx.krate.types.get(actual_fn.return_ty).cloned(),
            self.ctx.krate.types.get(expected_fn.return_ty).cloned(),
        )
        else {
            return false;
        };
        actual_fn.params == expected_fn.params
            && actual_fn.rest == expected_fn.rest
            && actual_fn.is_async == expected_fn.is_async
            && self.type_assignable_to(actual_yield, expected_yield)
            && self.type_assignable_to(actual_return, expected_return)
            && self.type_assignable_to(expected_next, actual_next)
    }

    /// Return whether a source function's arity can satisfy an expected function type.
    ///
    /// TypeScript permits assigning a function to a target type that calls it with
    /// fewer arguments, provided every parameter the target would *not* supply is
    /// optional (declared after the source's required-parameter count) or absorbed
    /// by a rest parameter. This is what makes a `Promise<void>` `resolve`, typed
    /// `(value?: T) => void`, assignable to a `() => void` slot such as the FIFO
    /// `Array<() => void>` deferred-task queue in a semaphore.
    ///
    /// A target with *more* parameters than the source is only acceptable when the
    /// source has a rest parameter to absorb the extras; otherwise the source could
    /// not be called with all the arguments the target promises to pass.
    pub(in crate::lowering) fn function_arity_assignable(
        actual: &FunctionType,
        expected: &FunctionType,
    ) -> bool {
        let actual_required = actual.required_params.unwrap_or(actual.params.len());
        // A target with a rest parameter may pass any number of arguments, so
        // the source's required parameters are all reachable through it.
        if expected.rest.is_none() && expected.params.len() < actual_required {
            // The target would call the source with fewer arguments than the
            // source requires — only legal if those extra source params are
            // optional, which they are not here.
            return false;
        }
        if expected.params.len() > actual.params.len() {
            // The target promises to pass more arguments than the source declares;
            // only a source rest parameter can absorb the surplus.
            return actual.rest.is_some();
        }
        true
    }

    /// Return whether function async metadata is compatible for assignment.
    ///
    /// TypeScript allows an `async` implementation where the expected function
    /// returns a `Promise<T>`-compatible union, such as `T | Promise<T>`. Smelt
    /// keeps both the async bit and the return surface, so the async bit can be
    /// relaxed when the actual return type already satisfies the expected one.
    pub(in crate::lowering) fn function_async_assignable(
        &self,
        actual: &FunctionType,
        expected: &FunctionType,
        depth: usize,
    ) -> bool {
        actual.is_async == expected.is_async
            || self.type_assignable_to_inner(actual.return_ty, expected.return_ty, depth + 1)
    }

    /// Return whether a key argument can be used with a lowered map key type.
    pub(in crate::lowering) fn map_key_type_compatible(
        &self,
        expected: smelt_hir::TypeId,
        actual: smelt_hir::TypeId,
    ) -> bool {
        let expected = self.type_param_constraint_or_self(expected);
        let actual = self.type_param_constraint_or_self(actual);
        if expected == actual {
            return true;
        }
        if matches!(self.ctx.krate.types.get(expected), Some(Type::Unknown))
            || matches!(self.ctx.krate.types.get(actual), Some(Type::Unknown))
        {
            return !matches!(self.ctx.krate.types.get(actual), Some(Type::None(_)));
        }
        // A function key is the function it denotes, whatever its spelling
        // (`tsc` checked it is assignable): codegen adapts it to the key type
        // and the runtime compares the adapter by the function's identity.
        if matches!(self.ctx.krate.types.get(expected), Some(Type::Function(_)))
            && matches!(self.ctx.krate.types.get(actual), Some(Type::Function(_)))
        {
            return true;
        }
        // A property-key record takes ANY key: JavaScript converts whatever is
        // used as a key with `ToPropertyKey`, and so does codegen at the site.
        if matches!(self.ctx.krate.types.get(expected), Some(Type::PropKey)) {
            return true;
        }
        // A key that may be absent (`Map<Row | undefined, string>`) is looked up
        // by an absence or by a present value, which codegen puts at the key type.
        if matches!(self.ctx.krate.types.get(expected), Some(Type::Optional(..))) {
            let peel = |ty| smelt_hir::type_normalize::peel_optional(&self.ctx.krate.types, ty).0;
            let present = peel(actual);
            return self
                .ctx
                .krate
                .types
                .get(present)
                .is_some_and(Type::is_bare_absent)
                || self.map_key_type_compatible(peel(expected), present);
        }
        if let Some(Type::Union(items)) = self.ctx.krate.types.get(expected) {
            return items
                .iter()
                .any(|item| self.map_key_type_compatible(*item, actual));
        }
        if let Some(Type::Union(items)) = self.ctx.krate.types.get(actual) {
            return items
                .iter()
                .all(|item| self.map_key_type_compatible(expected, *item));
        }
        if let Some(Type::Optional(inner, _)) = self.ctx.krate.types.get(actual) {
            return self.map_key_type_compatible(expected, *inner);
        }
        // A string-keyed record takes a symbol key too: it stores it under
        // the symbol's reserved string spelling.
        self.ctx.krate.types.get(expected) == Some(&Type::String)
            && matches!(
                self.ctx.krate.types.get(actual),
                Some(Type::Symbol | Type::PropKey)
            )
    }

    /// Return whether numeric literal widening makes two map value types compatible.
    pub(in crate::lowering) fn numeric_type_compatible(
        &self,
        expected: smelt_hir::TypeId,
        actual: smelt_hir::TypeId,
    ) -> bool {
        expected == actual
            || (self.is_numeric_like_type(expected) && self.is_numeric_like_type(actual))
    }

    /// Return whether a type is represented by Smelt's numeric runtime value.
    pub(in crate::lowering) fn is_numeric_like_type(&self, ty: smelt_hir::TypeId) -> bool {
        match self
            .ctx
            .krate
            .types
            .get(self.type_param_constraint_or_self(ty))
        {
            Some(Type::Float | Type::Int) => true,
            Some(Type::Union(items)) => items
                .iter()
                .copied()
                .all(|item| self.is_numeric_like_type(item)),
            _ => false,
        }
    }

    /// Return whether a type is an `Optional<...>` (or union containing one)
    /// wrapping a numeric-like inner type, i.e. the surface produced by a JS
    /// `number | undefined` / optional parameter.
    pub(in crate::lowering) fn optional_numeric_surface(&self, ty: smelt_hir::TypeId) -> bool {
        match self
            .ctx
            .krate
            .types
            .get(self.type_param_constraint_or_self(ty))
        {
            Some(Type::Optional(inner_ty, _)) => {
                self.is_numeric_like_type(*inner_ty) || self.optional_numeric_surface(*inner_ty)
            }
            Some(Type::Union(items)) => {
                let items = items.clone();
                items.iter().copied().all(|item| {
                    self.ctx
                        .krate
                        .types
                        .get(item)
                        .is_some_and(Type::is_bare_absent)
                        || self.is_numeric_like_type(item)
                }) && items
                    .iter()
                    .copied()
                    .any(|item| self.is_numeric_like_type(item))
            }
            _ => false,
        }
    }

    /// Whether a type is a *declared* class or interface — one this program
    /// actually materializes as a concrete Rust struct.
    ///
    /// `Type::Class` is overloaded in the TypeScript frontend: it names both a
    /// real declared class and the placeholder an unresolved/opaque type name
    /// lowers to. Predicates that ask "is this a dynamic JavaScript surface?"
    /// mean the *placeholder* sense, so they must not sweep up a declared class
    /// that has a concrete Rust representation. This mirrors the emitter's own
    /// discriminator (`is_erased_class_type`): a class type is erased exactly
    /// when neither a class nor an interface of that name is materialized.
    pub(in crate::lowering) fn declared_class_type(&self, ty: smelt_hir::TypeId) -> bool {
        let Some(Type::Class { name, .. }) = self.ctx.krate.types.get(ty) else {
            return false;
        };
        let name = *name;
        self.is_program_class(name) || self.find_interface(name).is_some()
    }

    /// Whether `name` is a class the program declares, lowered yet or not.
    pub(in crate::lowering) fn is_program_class(&self, name: smelt_hir::Symbol) -> bool {
        self.class_by_symbol(name).is_some() || self.class_lowers_later(name)
    }

    /// Whether `name` is a class of this module whose item does not exist yet:
    /// the class whose body is being lowered, or one declared further down.
    fn names_class_ahead(&self, name: smelt_hir::Symbol) -> bool {
        self.ctx
            .krate
            .symbols
            .get(name)
            .is_some_and(|source_name| self.classes.is_known(source_name))
    }

    /// Whether `name` is a class whose item does not exist yet: one of this module,
    /// or one an import cycle lowers after it, known by its predeclared members.
    pub(in crate::lowering) fn class_lowers_later(&self, name: smelt_hir::Symbol) -> bool {
        self.class_by_symbol(name).is_none()
            && self.find_interface(name).is_none()
            && self.find_type_alias(name).is_none()
            && (self.names_class_ahead(name) || self.types.alias_fields(name).is_some())
    }

    /// Whether `name` is an interface of this module whose item does not exist
    /// yet: the one whose members are being lowered, or one declared further down.
    pub(in crate::lowering) fn interface_lowers_later(&self, name: smelt_hir::Symbol) -> bool {
        self.find_interface(name).is_none()
            && self
                .ctx
                .krate
                .symbols
                .get(name)
                .is_some_and(|source_name| self.interfaces.resolves_locally(source_name, name))
    }

    /// Return whether a type comes from an erased JavaScript surface.
    pub(in crate::lowering) fn erased_or_union_surface(&self, ty: smelt_hir::TypeId) -> bool {
        match self
            .ctx
            .krate
            .types
            .get(self.type_param_constraint_or_self(ty))
        {
            Some(Type::Unknown | Type::Class { .. } | Type::TypeParam { .. } | Type::Mapped(_)) => {
                true
            }
            Some(Type::Optional(item, _)) => self.erased_or_union_surface(*item),
            Some(Type::Union(items)) => items
                .iter()
                .copied()
                .any(|item| self.erased_or_union_surface(item)),
            _ => false,
        }
    }

    // Continued in the next split builder file.
}
