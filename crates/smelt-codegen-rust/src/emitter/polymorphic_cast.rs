//! Casts between the classes of a polymorphic hierarchy
//! (`crate::class_polymorphism`): an upcast re-views the same shared cell, a
//! downcast checks the cell's concrete class.

use super::coercion::{Held, Wanted, Wrapped};
use super::*;
use crate::class_polymorphism::{concrete_classes, descendant_binding, polymorphic_ancestors};
use crate::rust::RustExpr;
use std::collections::HashMap;

impl FunctionEmitter<'_> {
    /// The handle type `ty` (a class type) as a constructor path with its
    /// arguments as a turbofish (`Base::<JsString>`), so building it from a
    /// coerced `Rc` never leaves the arguments to inference.
    fn handle_constructor_path(&self, ty: TypeId) -> Result<String, EmitError> {
        Ok(self.rendered_type(ty)?.expression_path())
    }

    /// The source and target class names of a class-to-class conversion
    /// between two distinct reference classes.
    fn reference_class_pair(&self, source: TypeId, target: TypeId) -> Option<(Symbol, Symbol)> {
        let (Some(Type::Class { name: from, .. }), Some(Type::Class { name: to, .. })) =
            (self.mir.types.get(source), self.mir.types.get(target))
        else {
            return None;
        };
        (from != to
            && self.context.is_reference_class(*from)
            && self.context.is_reference_class(*to))
        .then_some((*from, *to))
    }

    /// `value` (of class type `source`) viewed as its polymorphic ancestor
    /// `target`: the same `Rc`, unsized into the ancestor's cell trait object
    /// (or re-viewed through a polymorphic source's upcast method). `None`
    /// when `target` is not a polymorphic strict ancestor of `source`.
    pub(super) fn polymorphic_upcast_expr(
        &self,
        value: &RustExpr,
        source: TypeId,
        target: TypeId,
    ) -> Result<Option<RustExpr>, EmitError> {
        let Some((from, to)) = self.reference_class_pair(source, target) else {
            return Ok(None);
        };
        if !self.context.is_polymorphic_class(to)
            || !polymorphic_ancestors(self.mir, self.context.polymorphic_classes(), from)
                .contains(&to)
            || !self.upcast_keeps_type_arguments(source, target)
        {
            return Ok(None);
        }
        let constructor = self.handle_constructor_path(target)?;
        let cell = self.upcast_cell_text(value, source, from, to)?;
        Ok(Some(RustExpr::atom(format!("{constructor}({cell})"))))
    }

    /// The `Rc` of `value` (of class type `source`, class `from`) as a cell of
    /// its polymorphic ancestor `to`: the same `Rc` unsized, or re-viewed
    /// through a polymorphic source's upcast method. A widened source that
    /// may be a placeholder (`crate::class_widening`) is upcast through its
    /// view, which upcasts the object it stands for.
    fn upcast_cell_text(
        &self,
        value: &RustExpr,
        source: TypeId,
        from: Symbol,
        to: Symbol,
    ) -> Result<String, EmitError> {
        let target_type = self.type_rust_name(to)?;
        let method = crate::class_polymorphism::upcast_method_name(&target_type);
        let direct = if self.context.is_polymorphic_class(from) {
            format!("{}.0.clone().{method}()", value.tight())
        } else {
            format!("{}.0.clone()", value.tight())
        };
        Ok(
            if crate::class_widening::handle_may_be_view(self.mir, self.context, source) {
                format!(
                    "match {}.smelt_view() {{ Some(smelt_view) => smelt_view.{method}(), None => {direct} }}",
                    value.tight()
                )
            } else {
                direct
            },
        )
    }

    /// `value` (of class type `source`) as the widened class type `target`
    /// at other type arguments (`crate::class_widening`): the same object,
    /// first viewed as `target`'s class at the arguments it has
    /// (an upcast of a subclass), then retargeted, which hands out the same
    /// cell when it is at `target`'s arguments and a converting view of it
    /// otherwise. `None` when `target` is not widened or the arguments do not
    /// change.
    pub(super) fn widened_retarget_expr(
        &self,
        value: &RustExpr,
        source: TypeId,
        target: TypeId,
    ) -> Result<Option<RustExpr>, EmitError> {
        let (Some(Type::Class { name: from, .. }), Some(Type::Class { name: to, .. })) =
            (self.mir.types.get(source), self.mir.types.get(target))
        else {
            return Ok(None);
        };
        let (source_text, target_text) = (
            self.rendered_type(source)?.as_str().to_owned(),
            self.rendered_type(target)?.as_str().to_owned(),
        );
        // An argument left to inference (`Node<_>` from `new Node()`) is the
        // target's own: the handle is taken as it is.
        if !self.context.is_widened_class(*to)
            || crate::class_widening::renders_placeholder(&source_text)
            || crate::class_widening::renders_placeholder(&target_text)
            || (from == to && source_text == target_text)
            || (from != to && self.upcast_keeps_type_arguments(source, target))
        {
            return Ok(None);
        }
        let constructor = self.handle_constructor_path(target)?;
        let to_type = self.type_rust_name(*to)?;
        let kept = if from == to {
            value.cloned_value().into_string()
        } else if polymorphic_ancestors(self.mir, self.context.polymorphic_classes(), *from)
            .contains(to)
        {
            format!(
                "{to_type}({})",
                self.upcast_cell_text(value, source, *from, *to)?
            )
        } else {
            return Ok(None);
        };
        Ok(Some(RustExpr::atom(format!(
            "{constructor}::smelt_retarget({kept})"
        ))))
    }

    /// Whether viewing `source` (a class type) as its ancestor `target` keeps
    /// the ancestor's type arguments: the arguments `source`'s class passes
    /// its ancestor, read at `source`'s own arguments, are `target`'s.
    ///
    /// Only then is the shared cell's ancestor record the record `target`
    /// names. TypeScript also accepts an upcast that changes them
    /// (`Parser<number>` to `Parser<any>`); the cell's record is typed at the
    /// arguments it was built with, so such an upcast keeps the field-wise
    /// conversion (a copy, as before).
    fn upcast_keeps_type_arguments(&self, source: TypeId, target: TypeId) -> bool {
        let (
            Some(Type::Class {
                name: from,
                args: source_args,
            }),
            Some(Type::Class {
                name: to,
                args: target_args,
            }),
        ) = (self.mir.types.get(source), self.mir.types.get(target))
        else {
            return false;
        };
        if target_args.is_empty() {
            return true;
        }
        let (Some(source_class), Some(target_class)) = (
            crate::classes::find_class(self.mir, *from),
            crate::classes::find_class(self.mir, *to),
        ) else {
            return false;
        };
        let own: HashMap<Symbol, TypeId> = source_class
            .type_params
            .iter()
            .map(|param| param.name)
            .zip(source_args.iter().copied())
            .collect();
        let inherited = crate::classes::inherited_type_substitution(self.mir, *from, *to);
        target_class
            .type_params
            .iter()
            .zip(target_args)
            .all(|(param, target_arg)| {
                inherited.get(&param.name).is_some_and(|declared| {
                    crate::generic_bindings::substitute_existing_type(self.mir, *declared, &own)
                        == *target_arg
                })
            })
    }

    /// The checked downcast of the handle bound to `smelt_struct_value` (of
    /// polymorphic class type `source`) to its descendant `target`: an
    /// `Option` holding the same object when its cell is one of `target`'s
    /// concrete classes. `None` (no expression) when the pair is not a
    /// downcast of a polymorphic handle.
    ///
    /// A concrete class whose type arguments do not follow from `target`'s
    /// (`descendant_binding`), or that fixes one of them to a type other than
    /// `target`'s, cannot be the class of a `target` instance and is skipped.
    pub(super) fn polymorphic_downcast_expr(
        &self,
        source: TypeId,
        target: TypeId,
    ) -> Result<Option<String>, EmitError> {
        let Some((from, to)) = self.reference_class_pair(source, target) else {
            return Ok(None);
        };
        let polymorphic = self.context.polymorphic_classes();
        if !self.context.is_polymorphic_class(from)
            || !polymorphic_ancestors(self.mir, polymorphic, to).contains(&from)
        {
            return Ok(None);
        }
        let Some(Type::Class { args, .. }) = self.mir.types.get(target) else {
            return Ok(None);
        };
        let target_args = self.listed_args_here(to, args)?;
        let constructor = self.handle_constructor_path(target)?;
        let mut arms = Vec::new();
        for concrete in concrete_classes(self.mir, polymorphic, to) {
            let concrete_args = if concrete == to {
                self.context
                    .type_param_elision()
                    .retain_carried(to, target_args.clone())
            } else {
                let Some(binding) = descendant_binding(self.mir, concrete, to) else {
                    continue;
                };
                if binding
                    .fixed
                    .iter()
                    .any(|(index, ty)| args.get(*index) != Some(ty))
                {
                    continue;
                }
                let Some(bound) = binding
                    .param_sources
                    .iter()
                    .map(|index| target_args.get(*index).cloned())
                    .collect::<Option<Vec<_>>>()
                else {
                    continue;
                };
                self.context
                    .type_param_elision()
                    .retain_carried(concrete, bound)
            };
            let generics = if concrete_args.is_empty() {
                String::new()
            } else {
                format!("<{}>", concrete_args.join(", "))
            };
            let inner = format!("{}Inner{generics}", self.type_rust_name(concrete)?);
            arms.push(format!(
                "match smelt_any.downcast::<::std::cell::RefCell<{inner}>>() {{ Ok(smelt_cell) => return Some({constructor}(smelt_cell)), Err(smelt_other) => smelt_other }}"
            ));
        }
        if arms.is_empty() {
            return Ok(None);
        }
        let mut body = String::from("let smelt_any = smelt_struct_value.0.clone().smelt_any(); ");
        for arm in arms {
            body.push_str(&format!("let smelt_any = {arm}; "));
        }
        body.push_str("let _ = smelt_any; None");
        Ok(Some(format!("(|| {{ {body} }})()")))
    }

    /// The cast of an instance of `source` to `target`, two classes of one
    /// polymorphic hierarchy that no object is an instance of both of; `None`
    /// for any other pair.
    ///
    /// It is written where a base method narrows `this` to one of the base's
    /// subclasses and a sibling of that subclass inherits the method: in the
    /// sibling's copy the test never holds, so the narrowed branch never runs.
    pub(super) fn sibling_cast_expr(&self, source: TypeId, target: TypeId) -> Option<RustExpr> {
        let (from, to) = self.reference_class_pair(source, target)?;
        let polymorphic = self.context.polymorphic_classes();
        let above_target = polymorphic_ancestors(self.mir, polymorphic, to);
        let shares_an_ancestor = polymorphic_ancestors(self.mir, polymorphic, from)
            .iter()
            .any(|ancestor| above_target.contains(ancestor));
        let below_target = concrete_classes(self.mir, polymorphic, to);
        let shares_an_instance = concrete_classes(self.mir, polymorphic, from)
            .iter()
            .any(|class| below_target.contains(class));
        (shares_an_ancestor && !shares_an_instance).then(|| {
            RustExpr::atom(
                "panic!(\"a narrowed value is not an instance of its narrowed class\")".to_owned(),
            )
        })
    }

    /// The concrete class name of the polymorphic handle `value` (an
    /// `&'static str`), which `instanceof` compares, through the handle's
    /// inherent `smelt_class_name` (`crate::class_polymorphism::class_name_method`).
    pub(super) fn polymorphic_class_name_expr(value: &str) -> String {
        format!("{value}.smelt_class_name()")
    }
}

impl FunctionEmitter<'_> {
    /// The inherent method a class of a polymorphic hierarchy erases itself
    /// through (`crate::class_polymorphism::OWN_ERASURE_METHOD`), rendered by
    /// the same field-wise projection an erasure of a value of exactly that
    /// class gets inline, so an instance erases identically whatever static
    /// type it was held at.
    ///
    /// `class_ty` is the class at its own type parameters; `fallback` is the
    /// body used when no such type is interned.
    pub(crate) fn own_erasure_method_text(
        &self,
        class_ty: Option<TypeId>,
        fallback: &str,
    ) -> Result<String, EmitError> {
        let body = match class_ty {
            Some(ty) => self
                .concrete_class_unknown_object_expr(&RustExpr::path("smelt_own"), ty)?
                .into_string(),
            None => fallback.to_owned(),
        };
        Ok(format!(
            "    #[allow(dead_code)]\n    fn {}(self) -> SmeltUnknown {{ let smelt_own = self; let _ = &smelt_own; {body} }}\n",
            crate::class_polymorphism::OWN_ERASURE_METHOD
        ))
    }
}

use crate::class_polymorphism::implementing_method;

impl FunctionEmitter<'_> {
    /// The class whose `impl` this method emitter renders into.
    pub(super) fn method_impl_owner(&self) -> Option<Symbol> {
        self.role
            .inherited_impl_owner()
            .or(match self.function.origin {
                HirOrigin::ClassMethod { class, .. } => Some(class),
                // Only an instance method renders into a class's `impl` here.
                HirOrigin::ClassConstructor { .. }
                | HirOrigin::ClassStaticMethod { .. }
                | HirOrigin::Body(_) => None,
            })
    }

    /// The dispatch prologue of a method of a polymorphic class
    /// (`crate::class_polymorphism`) that a subclass overrides.
    ///
    /// The method checks the shared cell's concrete class and forwards to
    /// the override (`return Sub(cell).area()`), so a call through the base
    /// type reaches it however the call was lowered: through a base declared
    /// in another module (which gets no callable slot), as a plain method call
    /// on `this`, or to a GENERIC method, which a `dyn Fn` slot would erase to
    /// `SmeltUnknown` and a `dyn` trait method cannot carry: the forward is
    /// monomorphized at the caller's own instantiation (`return
    /// Sub(cell).map(f)` inside `fn map<U>(&self, f) -> SmeltList<U>`). The body
    /// that follows is the class's own implementation.
    ///
    /// An override is forwarded to when its class's type arguments follow
    /// from the owner's (`descendant_binding`, a parameter passed through or
    /// fixed to a concrete type). Empty when nothing is forwarded.
    pub(super) fn override_dispatch_prologue(&self) -> Result<String, EmitError> {
        let HirOrigin::ClassMethod { method, .. } = self.function.origin else {
            return Ok(String::new());
        };
        // A copy emitted under another name is one specific class's body, the
        // one a `super` call or a class prototype's method names: JavaScript
        // runs exactly that body, never the receiver's override.
        if self.method_name.is_some() {
            return Ok(String::new());
        }
        // Every call of a Python `__init__` names its body, unless the source
        // calls one again on a finished instance.
        if crate::classes::is_python_initializer(self.mir, self.function)
            && !self.context.initializes_again(self.mir)
        {
            return Ok(String::new());
        }
        let Some(owner) = self.method_impl_owner() else {
            return Ok(String::new());
        };
        if self.function.is_async
            || self.function.is_generator
            || !self.context.is_polymorphic_class(owner)
        {
            return Ok(String::new());
        }
        let own_generic = !self.method_own_generics_declared().is_empty();
        let Some(owner_class) = crate::classes::find_class(self.mir, owner) else {
            return Ok(String::new());
        };
        let own_implementation = implementing_method(self.mir, owner, method);
        let owner_params: Vec<Symbol> = owner_class
            .type_params
            .iter()
            .map(|param| param.name)
            .collect();
        let owner_param_idents = owner_params
            .iter()
            .map(|param| {
                self.mir
                    .symbols
                    .get(*param)
                    .map(|name| crate::names::type_param(name).into_string())
                    .ok_or_else(|| EmitError::new("class type parameter has unknown symbol"))
                    .and_then(|ident| {
                        record_absence::listed_param(self.mir, self.context, owner, *param, ident)
                    })
            })
            .collect::<Result<Vec<_>, _>>()?;
        let own_throws = self.call_is_throwing(self.function);
        let scope = self.render_scope();
        let method_name = self.method_rust_name(method)?;
        let polymorphic = self.context.polymorphic_classes();
        let mut arms = String::new();
        for concrete in concrete_classes(self.mir, polymorphic, owner) {
            if concrete == owner {
                continue;
            }
            let Some(implementation) = implementing_method(self.mir, concrete, method) else {
                continue;
            };
            if Some(implementation) == own_implementation
                || self.context.is_generic_function(implementation) != own_generic
                || self
                    .function_by_id(implementation)
                    .is_none_or(|function| function.is_async || function.is_generator)
            {
                continue;
            }
            let Some(binding) = descendant_binding(self.mir, concrete, owner) else {
                continue;
            };
            // A subclass fixing the owner's parameters (`Sub extends
            // Base<string>`) is forwarded to all the same: the forward
            // converts each argument and the answer between the two
            // signatures (`override_forward_expr`), through the erased
            // boundary where they differ only by that runtime fact.
            let Some(bound_args) = binding
                .param_sources
                .iter()
                .map(|index| owner_param_idents.get(*index).cloned())
                .collect::<Option<Vec<_>>>()
            else {
                continue;
            };
            let concrete_args = self
                .context
                .type_param_elision()
                .retain_carried(concrete, bound_args);
            let generics = if concrete_args.is_empty() {
                String::new()
            } else {
                format!("<{}>", concrete_args.join(", "))
            };
            let concrete_type = self.type_rust_name(concrete)?;
            let turbofish = if generics.is_empty() {
                String::new()
            } else {
                format!("::{generics}")
            };
            // The override's types are spelled in its class's scope; its
            // class parameters are the owner's they follow from.
            let concrete_class = crate::classes::find_class(self.mir, concrete);
            let mut substitution = HashMap::new();
            if let Some(found) = concrete_class {
                for (param, source) in found.type_params.iter().zip(&binding.param_sources) {
                    if let Some(owner_param) = owner_params.get(*source)
                        && let Some(owner_ty) =
                            self.existing_type_id(Type::TypeParam { name: *owner_param })
                    {
                        substitution.insert(param.name, owner_ty);
                    }
                }
            }
            // A method's OWN type parameters are its own symbols
            // (`Expr.accept<R>` and `Num.accept<R>` declare two `R`s); an
            // override is checked against the overridden signature position
            // by position, so inside this forward the override's `R` is the
            // owner's. Without this the forward saw `Visitor<R>` and
            // `Visitor<R'>` as different types and round-tripped the argument
            // through the erased boundary, which a record of closures does not
            // survive (`visitNum` came back "not a function").
            if let Some(target) = self.function_by_id(implementation) {
                for (target_param, own_param) in
                    target.type_params.iter().zip(&self.function.type_params)
                {
                    if let Some(own_ty) = self.existing_type_id(Type::TypeParam {
                        name: own_param.name,
                    }) {
                        substitution.insert(target_param.name, own_ty);
                    }
                }
            }
            // The override answers for the absent values this method was told.
            let absences = match self.function_by_id(implementation) {
                Some(target) => {
                    let given: Vec<_> = target
                        .type_params
                        .iter()
                        .map(|param| substitution.get(&param.name).copied())
                        .collect();
                    self.absence_turbofish(target, &given)?
                }
                None => String::new(),
            };
            let Some(forward) = self.override_forward_expr(
                implementation,
                &format!("{concrete_type}{turbofish}(smelt_cell).{method_name}{absences}"),
                own_throws,
                &substitution,
                &scope,
            )?
            else {
                continue;
            };
            arms.push_str(&format!(
                "        let smelt_any = match smelt_any.downcast::<::std::cell::RefCell<{concrete_type}Inner{generics}>>() {{ Ok(smelt_cell) => return {forward}, Err(smelt_other) => smelt_other }};\n"
            ));
        }
        if arms.is_empty() {
            return Ok(String::new());
        }
        Ok(format!(
            "    {{\n        let smelt_any = self.0.clone().smelt_any();\n{arms}        let _ = smelt_any;\n    }}\n"
        ))
    }
}

impl FunctionEmitter<'_> {
    /// The call forwarding this method's own arguments to the override
    /// `implementation` (`callee` is its receiver-bound path), with its answer
    /// converted to this method's return type; `None` when the two ABIs
    /// cannot meet (one takes a parameter by mutable reference the other takes
    /// by value, or only the override can throw).
    ///
    /// JavaScript passes arguments by position: an argument the override does
    /// not declare is dropped, a parameter it adds takes its default.
    fn override_forward_expr(
        &self,
        implementation: FuncId,
        callee: &str,
        own_throws: bool,
        substitution: &HashMap<Symbol, TypeId>,
        scope: &RenderScope,
    ) -> Result<Option<String>, EmitError> {
        let bindings =
            CalleeTypeParamBindings::stated(substitution.iter().map(|(param, ty)| (*param, *ty)));
        let in_owner_scope = |ty: TypeId| {
            crate::generic_bindings::substituted_type_id_interning(self.mir, ty, &bindings)
                .unwrap_or(ty)
        };
        let Some(target) = self.function_by_id(implementation) else {
            return Ok(None);
        };
        let target_throws = self.call_is_throwing(target);
        if target_throws && !own_throws {
            return Ok(None);
        }
        let own_params = self.function.params.get(1..).unwrap_or_default();
        let mut args = Vec::new();
        let mut bound = String::new();
        // One of the two collects arguments where the other takes them one by
        // one: the call is the one a function at another function type makes.
        if target.rest != self.function.rest {
            let parameters = target.params.get(1..).unwrap_or_default();
            for param in parameters {
                if self.parameter_needs_mutable_reference_in(target, *param) {
                    return Ok(None);
                }
            }
            for param in own_params {
                if self.parameter_needs_mutable_reference_in(self.function, *param) {
                    return Ok(None);
                }
            }
            let taken = self.receiver_bound_type(target, target_throws)?;
            let taken_params: Vec<TypeId> =
                taken.params.iter().map(|ty| in_owner_scope(*ty)).collect();
            let given = self.receiver_bound_type(self.function, own_throws)?;
            // A type parameter the override fixes (`T` where it takes `number`)
            // is that type only at run time: its values cross erased.
            let mut kept = HashSet::new();
            for ty in &taken_params {
                crate::generic_bindings::collect_type_param_occurrences(self.mir, *ty, &mut kept);
            }
            let mut fixed = HashSet::new();
            for ty in &given.params {
                crate::generic_bindings::collect_type_param_occurrences(self.mir, *ty, &mut fixed);
            }
            fixed.retain(|param| !kept.contains(param));
            let crossing = if fixed.is_empty() {
                given.params.clone()
            } else {
                let unknown = self.type_id(Type::Unknown)?;
                let erased =
                    CalleeTypeParamBindings::stated(fixed.iter().map(|param| (*param, unknown)));
                given
                    .params
                    .iter()
                    .map(|ty| {
                        crate::generic_bindings::substituted_type_id_interning(
                            self.mir, *ty, &erased,
                        )
                        .unwrap_or(*ty)
                    })
                    .collect()
            };
            let wanted = Wanted {
                abi: &given,
                params: crossing.clone(),
                result: given.return_ty,
                lasts_one_call: false,
                takes_vector: false,
            };
            let wrapped = Wrapped {
                abi: &taken,
                params: &taken_params,
                held: Held::Written,
            };
            for (index, param) in own_params.iter().enumerate() {
                let name = self.local_name(*param)?;
                let own = RustExpr::path(name.as_ref()).cloned_value();
                let value = match (given.params.get(index), crossing.get(index)) {
                    (Some(from), Some(to)) if from != to => {
                        self.rendered_at_type(&own, *from, *to, scope)?
                    }
                    _ => own,
                };
                bound.push_str(&format!("let smelt_arg{index} = {}; ", value.delimited()));
            }
            for argument in self.adapter_plan(wrapped, &wanted)?.arguments {
                args.push(self.write_adapter_argument(&argument, &wanted, scope)?);
            }
        }
        let by_position = if bound.is_empty() && args.is_empty() {
            target.params.get(1..).unwrap_or_default()
        } else {
            &[]
        };
        for (index, param) in by_position.iter().enumerate() {
            let target_ty = in_owner_scope(self.function_local_decl(target, *param)?.ty);
            let target_mut = self.parameter_needs_mutable_reference_in(target, *param);
            let Some(own) = own_params.get(index) else {
                if target_mut {
                    return Ok(None);
                }
                args.push(self.missing_argument_value(target_ty)?.into_string());
                continue;
            };
            let own_ty = self.function_local_decl(self.function, *own)?.ty;
            if self.parameter_needs_mutable_reference_in(self.function, *own) != target_mut {
                return Ok(None);
            }
            let name = self.local_name(*own)?.into_owned();
            let mut own_params_mentioned = HashSet::new();
            crate::generic_bindings::collect_type_param_occurrences(
                self.mir,
                own_ty,
                &mut own_params_mentioned,
            );
            if own_ty == target_ty
                || target_mut
                || matches!(self.mir.types.get(own_ty), Some(Type::Function(_)))
            {
                args.push(name);
            } else if self.polymorphic_downcast_expr(own_ty, target_ty)?.is_none()
                && own_params_mentioned
                    .iter()
                    .any(|mentioned| scope.spells(*mentioned))
            {
                // A value typed at the owner's own parameters (`x: T` where
                // the override takes `string`) is that type only at run time:
                // it crosses as an erased value and is recovered at the
                // override's type.
                let erased = RustExpr::atom(format!(
                    "IntoSmeltUnknown::into_smelt_unknown({name}.clone())"
                ));
                args.push(
                    self.extract_rendered(&erased, target_ty, scope)?
                        .into_string(),
                );
            } else {
                args.push(
                    self.rendered_at_type(&RustExpr::path(name), own_ty, target_ty, scope)?
                        .into_string(),
                );
            }
        }
        let call = format!(
            "{callee}({}){}",
            args.join(", "),
            if target_throws { "?" } else { "" }
        );
        let target_return_ty = in_owner_scope(target.return_ty);
        let answer = if target_return_ty == self.function.return_ty {
            call
        } else {
            self.rendered_at_type(
                &RustExpr::atom(call),
                target_return_ty,
                self.function.return_ty,
                scope,
            )?
            .into_string()
        };
        let value = if own_throws {
            format!("Ok({answer})")
        } else {
            answer
        };
        Ok(Some(if bound.is_empty() {
            value
        } else {
            format!("{{ {bound}{value} }}")
        }))
    }

    /// The type of the method `method` bound to its receiver.
    fn receiver_bound_type(
        &self,
        method: &MirFunction,
        may_throw: bool,
    ) -> Result<smelt_hir::FunctionType, EmitError> {
        let params = method.params.get(1..).unwrap_or_default();
        Ok(smelt_hir::FunctionType {
            params: params
                .iter()
                .map(|param| Ok(self.function_local_decl(method, *param)?.ty))
                .collect::<Result<_, EmitError>>()?,
            rest: method.rest.and_then(|rest| rest.checked_sub(1)),
            required_params: method
                .required_params
                .map(|required| required.min(params.len())),
            mutable_params: Vec::new(),
            return_ty: method.return_ty,
            is_async: method.is_async,
            may_throw,
        })
    }
}
