//! Casts between the classes of a polymorphic hierarchy
//! (`crate::class_polymorphism`): an upcast re-views the same shared cell, a
//! downcast checks the cell's concrete class.

use super::coercion::{Held, Wanted, Wrapped};
use super::*;
use crate::class_polymorphism::{
    asks_more, concrete_classes, descendant_binding, descendant_handles, polymorphic_ancestors,
};
use crate::rust::RustExpr;
use std::collections::HashMap;

/// The classes that make an instance of a class one of a class below it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Downcast {
    /// Each concrete class, with the argument of the class below that each of its
    /// own type parameters is.
    classes: Vec<(Symbol, Vec<usize>)>,
}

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

    /// Whether `source` is a class type and `target` a polymorphic strict ancestor
    /// of it, at the type arguments `source` has for it.
    pub(super) fn is_upcast(&self, source: TypeId, target: TypeId) -> bool {
        self.reference_class_pair(source, target)
            .is_some_and(|(from, to)| {
                self.context.is_polymorphic_class(to)
                    && self.has_ancestor(from, to)
                    && self.upcast_keeps_type_arguments(source, target)
            })
    }

    /// Whether `ancestor` is a polymorphic ancestor of the class `class`.
    fn has_ancestor(&self, class: Symbol, ancestor: Symbol) -> bool {
        polymorphic_ancestors(self.mir, self.context.polymorphic_classes(), class)
            .contains(&ancestor)
    }

    /// `value` (of class type `source`) viewed as its polymorphic ancestor
    /// `target` ([`Self::is_upcast`]): the same `Rc`, unsized into the ancestor's
    /// cell trait object, or re-viewed through a polymorphic source's upcast
    /// method.
    pub(super) fn write_upcast(
        &self,
        value: &RustExpr,
        source: TypeId,
        target: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let constructor = self.handle_constructor_path(target)?;
        let cell = self.upcast_cell_text(value, source, target)?;
        Ok(RustExpr::atom(format!("{constructor}({cell})")))
    }

    /// The `Rc` of `value` (of class type `source`) as a cell of the class of its
    /// polymorphic ancestor `target`: the same `Rc` unsized, or re-viewed
    /// through a polymorphic source's upcast method. A widened source that
    /// may be a placeholder (`crate::class_widening`) is upcast through its
    /// view, which upcasts the object it stands for.
    fn upcast_cell_text(
        &self,
        value: &RustExpr,
        source: TypeId,
        target: TypeId,
    ) -> Result<String, EmitError> {
        let (from, to) = self
            .reference_class_pair(source, target)
            .ok_or_else(|| EmitError::new("internal: an upcast between no two classes"))?;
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

    /// Whether `target` is a widened class type (`crate::class_widening`) and
    /// `source` its class, or one below it, at other type arguments.
    pub(super) fn is_widened_elsewhere(
        &self,
        source: TypeId,
        target: TypeId,
    ) -> Result<bool, EmitError> {
        let (Some(Type::Class { name: from, .. }), Some(Type::Class { name: to, .. })) =
            (self.mir.types.get(source), self.mir.types.get(target))
        else {
            return Ok(false);
        };
        if !self.context.is_widened_class(*to) {
            return Ok(false);
        }
        // An argument left to inference (`Node<_>` from `new Node()`) is the
        // target's own: the handle is taken as it is.
        let (held, wanted) = self.without_erasure_records(|| {
            Ok::<_, EmitError>((self.rendered_type(source)?, self.rendered_type(target)?))
        })?;
        Ok(!held.is_inferred()
            && !wanted.is_inferred()
            && if from == to {
                held.differs_from(&wanted)
            } else {
                self.has_ancestor(*from, *to) && !self.upcast_keeps_type_arguments(source, target)
            })
    }

    /// `value` (of class type `source`) as the widened class type `target` at
    /// other type arguments ([`Self::is_widened_elsewhere`]): the same object,
    /// first viewed as `target`'s class at the arguments it has (an upcast of a
    /// subclass), then retargeted, which hands out the same cell when it is at
    /// `target`'s arguments and a converting view of it otherwise.
    pub(super) fn write_widened(
        &self,
        value: &RustExpr,
        source: TypeId,
        target: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let constructor = self.handle_constructor_path(target)?;
        let kept = match self.mir.types.get(target) {
            Some(Type::Class { name, .. })
                if self.reference_class_pair(source, target).is_some() =>
            {
                format!(
                    "{}({})",
                    self.type_rust_name(*name)?,
                    self.upcast_cell_text(value, source, target)?
                )
            }
            _ => value.cloned_value().into_string(),
        };
        Ok(RustExpr::atom(format!(
            "{constructor}::smelt_retarget({kept})"
        )))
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

    /// The classes an instance held at the polymorphic class type `source` may be
    /// of when it is a `target`, a class below; `None` for any other pair.
    ///
    /// A concrete class whose type arguments do not follow from `target`'s
    /// (`descendant_binding`), or that fixes one of them to a type other than
    /// `target`'s, cannot be the class of a `target` instance and is left out.
    pub(super) fn downcast(&self, source: TypeId, target: TypeId) -> Option<Downcast> {
        let (from, to) = self.reference_class_pair(source, target)?;
        let polymorphic = self.context.polymorphic_classes();
        if !self.context.is_polymorphic_class(from) || !self.has_ancestor(to, from) {
            return None;
        }
        let Some(Type::Class { args, .. }) = self.mir.types.get(target) else {
            return None;
        };
        let classes: Vec<_> = concrete_classes(self.mir, polymorphic, to)
            .into_iter()
            .filter_map(|concrete| {
                if concrete == to {
                    return Some((concrete, (0..args.len()).collect()));
                }
                let binding = descendant_binding(self.mir, concrete, to)?;
                let follows = binding
                    .fixed
                    .iter()
                    .all(|(index, ty)| args.get(*index) == Some(ty))
                    && binding
                        .param_sources
                        .iter()
                        .all(|index| *index < args.len());
                follows.then_some((concrete, binding.param_sources))
            })
            .collect();
        (!classes.is_empty()).then_some(Downcast { classes })
    }

    /// The handle bound to `smelt_struct_value` as an `Option` of its `downcast`
    /// to `target`: the same object when its cell is one of those classes.
    pub(super) fn write_downcast(
        &self,
        downcast: &Downcast,
        target: TypeId,
    ) -> Result<String, EmitError> {
        let Some(Type::Class { name, args }) = self.mir.types.get(target) else {
            return Err(EmitError::new("internal: a downcast to no class"));
        };
        let target_args = self.listed_args_here(*name, args)?;
        let constructor = self.handle_constructor_path(target)?;
        let mut body = String::from("let smelt_any = smelt_struct_value.0.clone().smelt_any(); ");
        for (concrete, sources) in &downcast.classes {
            let bound = sources
                .iter()
                .filter_map(|index| target_args.get(*index).cloned())
                .collect::<Vec<_>>();
            let concrete_args = self
                .context
                .type_param_elision()
                .retain_carried(*concrete, bound);
            let generics = if concrete_args.is_empty() {
                String::new()
            } else {
                format!("<{}>", concrete_args.join(", "))
            };
            let inner = format!("{}Inner{generics}", self.type_rust_name(*concrete)?);
            body.push_str(&format!(
                "let smelt_any = match smelt_any.downcast::<::std::cell::RefCell<{inner}>>() {{ Ok(smelt_cell) => return Some({constructor}(smelt_cell)), Err(smelt_other) => smelt_other }}; "
            ));
        }
        body.push_str("let _ = smelt_any; None");
        Ok(format!("(|| {{ {body} }})()"))
    }

    /// Whether `source` and `target` are two classes of one polymorphic hierarchy
    /// that no object is an instance of both of.
    ///
    /// Such a cast is written where a base method narrows `this` to one of the
    /// base's subclasses and a sibling of that subclass inherits the method: in
    /// the sibling's copy the test never holds, so the narrowed branch never
    /// runs.
    pub(super) fn share_no_instance(&self, source: TypeId, target: TypeId) -> bool {
        let Some((from, to)) = self.reference_class_pair(source, target) else {
            return false;
        };
        let polymorphic = self.context.polymorphic_classes();
        let above_target = polymorphic_ancestors(self.mir, polymorphic, to);
        let below_target = concrete_classes(self.mir, polymorphic, to);
        polymorphic_ancestors(self.mir, polymorphic, from)
            .iter()
            .any(|ancestor| above_target.contains(ancestor))
            && !concrete_classes(self.mir, polymorphic, from)
                .iter()
                .any(|class| below_target.contains(class))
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
    /// The override's class is named at the type arguments that follow from the
    /// owner's, or at each the program gives it (`Self::forwarded_classes`).
    /// Empty when nothing is forwarded.
    pub(super) fn override_dispatch_prologue(&self) -> Result<String, EmitError> {
        self.override_dispatch(None)
    }

    /// [`Self::override_dispatch_prologue`], or, for a call that gives only
    /// `given_count` arguments, its part for the overrides that count them
    /// ([`super::given_arguments`]).
    pub(super) fn override_dispatch(
        &self,
        given_count: Option<usize>,
    ) -> Result<String, EmitError> {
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
        if !self.context.is_polymorphic_class(owner) {
            return Ok(String::new());
        }
        let own_generic = !self.method_own_generics_declared().is_empty();
        let Some(owner_class) = crate::classes::find_class(self.mir, owner) else {
            return Ok(String::new());
        };
        let own_implementation = implementing_method(self.mir, owner, method);
        let owner_param_idents = owner_class
            .type_params
            .iter()
            .map(|param| param.name)
            .map(|param| {
                self.mir
                    .symbols
                    .get(param)
                    .map(|name| crate::names::type_param(name).into_string())
                    .ok_or_else(|| EmitError::new("class type parameter has unknown symbol"))
                    .and_then(|ident| {
                        record_absence::listed_param(self.mir, self.context, owner, param, ident)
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
                // One that takes erased what this takes at any type is reached
                // all the same (`say(...all: any[])` for `say<U>(text: U)`).
                || (self.context.is_generic_function(implementation) && !own_generic)
                || (given_count.is_some()
                    && !self
                        .function_by_id(implementation)
                        .is_some_and(counted_calls::counts_arguments))
            {
                continue;
            }
            let concrete_type = self.type_rust_name(concrete)?;
            for ForwardedClass {
                generics,
                mut types,
            } in self.forwarded_classes(owner_class, &owner_param_idents, concrete)?
            {
                let turbofish = if generics.is_empty() {
                    String::new()
                } else {
                    format!("::{generics}")
                };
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
                            types.substitution.insert(target_param.name, own_ty);
                        }
                    }
                }
                // The override answers for the absent values this method was told.
                let absences = match self.function_by_id(implementation) {
                    Some(target) => {
                        let given: Vec<_> = target
                            .type_params
                            .iter()
                            .map(|param| types.substitution.get(&param.name).copied())
                            .collect();
                        self.absence_turbofish(target, &given)?
                    }
                    None => String::new(),
                };
                let Some(forward) = self.override_forward_expr(
                    implementation,
                    &format!("{concrete_type}{turbofish}(smelt_cell).{method_name}{absences}"),
                    (own_throws, given_count),
                    &types,
                    &scope,
                )?
                else {
                    continue;
                };
                arms.push_str(&format!(
                "        let smelt_any = match smelt_any.downcast::<::std::cell::RefCell<{concrete_type}Inner{generics}>>() {{ Ok(smelt_cell) => return {forward}, Err(smelt_other) => smelt_other }};\n"
            ));
            }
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
    /// The class `concrete` below `owner`, as a method of `owner` forwards to
    /// its override.
    ///
    /// Its type arguments follow from `owner`'s ([`descendant_binding`]). One fixing
    /// the owner's parameters (`Sub extends Base<string>`) is forwarded to all
    /// the same: the forward converts each argument and the answer between the
    /// two signatures ([`Self::override_forward_expr`]). One that bounds a
    /// parameter by more than `owner` does (`class Kennel[D: Dog](Stack[D])`),
    /// or has one that `owner` does not tell (`class Held[T](Plain)`), cannot be
    /// named at `owner`'s own parameters: it is each instantiation the program
    /// names, which fixes the parameters the same way.
    fn forwarded_classes(
        &self,
        owner: &MirClass,
        owner_args: &[String],
        concrete: Symbol,
    ) -> Result<Vec<ForwardedClass>, EmitError> {
        let Some(below) = crate::classes::find_class(self.mir, concrete) else {
            return Ok(Vec::new());
        };
        let binding = descendant_binding(self.mir, concrete, owner.name)
            .filter(|found| !asks_more(self.mir, self.context, owner, (concrete, found)));
        let Some(binding) = binding else {
            let handles = descendant_handles(self.mir, self.context, owner, concrete)?;
            return Ok(handles
                .into_iter()
                .map(|handle| {
                    let params = below.type_params.iter().map(|param| param.name);
                    let above = owner.type_params.iter().map(|param| param.name);
                    let substitution = params.zip(handle.given).collect();
                    let fixed = above.zip(handle.given_above).collect();
                    ForwardedClass {
                        generics: handle.args,
                        types: OverrideTypes {
                            substitution,
                            fixed,
                        },
                    }
                })
                .collect());
        };
        let sources = &binding.param_sources;
        let Some(bound_args) = sources
            .iter()
            .map(|index| owner_args.get(*index).cloned())
            .collect::<Option<Vec<_>>>()
        else {
            return Ok(Vec::new());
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
        let owner_param = |index: &usize| owner.type_params.get(*index).map(|param| param.name);
        // The override's types are spelled in its class's scope; its class
        // parameters are the owner's they follow from.
        let substitution = below
            .type_params
            .iter()
            .zip(sources)
            .filter_map(|(param, source)| {
                let name = owner_param(source)?;
                Some((param.name, self.existing_type_id(Type::TypeParam { name })?))
            })
            .collect();
        let fixed = binding
            .fixed
            .iter()
            .filter_map(|(index, ty)| Some((owner_param(index)?, *ty)))
            .collect();
        Ok(vec![ForwardedClass {
            generics,
            types: OverrideTypes {
                substitution,
                fixed,
            },
        }])
    }

    /// The call forwarding this method's own arguments to the override
    /// `implementation` (`callee` is its receiver-bound path), with its answer
    /// converted to this method's return type; `None` when the two ABIs
    /// cannot meet (one takes a parameter by mutable reference the other takes
    /// by value, or only the override can throw).
    ///
    /// JavaScript passes arguments by position: an argument the override does
    /// not declare is dropped, a parameter it adds takes its default. With a
    /// `given_count` the call has only that many.
    fn override_forward_expr(
        &self,
        implementation: FuncId,
        callee: &str,
        (own_throws, given_count): (bool, Option<usize>),
        types: &OverrideTypes,
        scope: &RenderScope,
    ) -> Result<Option<String>, EmitError> {
        let bindings = CalleeTypeParamBindings::stated(
            types.substitution.iter().map(|(param, ty)| (*param, *ty)),
        );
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
        let declared_params = self.function.params.get(1..).unwrap_or_default();
        let given_params = given_count.unwrap_or(declared_params.len());
        let own_params = declared_params
            .get(..given_params)
            .unwrap_or(declared_params);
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
            let mut given = self.receiver_bound_type(self.function, own_throws)?;
            given.params.truncate(own_params.len());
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
            } else if self.is_fixed_type(own_ty, target_ty, &types.fixed, scope) {
                let given = format!("{name}.clone()");
                args.push(self.at_fixed_type(&given, target_ty)?);
            } else if self.downcast(own_ty, target_ty).is_none()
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
        let own_return_ty = self.answered_type(self.function, self.function.return_ty);
        let target_return_ty = self.answered_type(target, in_owner_scope(target.return_ty));
        let answer = if target_return_ty == own_return_ty {
            call
        } else if self.is_fixed_type(own_return_ty, target_return_ty, &types.fixed, scope) {
            self.at_fixed_type(&call, own_return_ty)?
        } else {
            self.rendered_at_type(
                &RustExpr::atom(call),
                target_return_ty,
                own_return_ty,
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

    /// What a call of `method` answers, which declares `settled`: an async one
    /// answers a promise of it.
    fn answered_type(&self, method: &MirFunction, settled: TypeId) -> TypeId {
        if method.is_async && !method.is_generator {
            self.mir.types.intern_late(Type::Future(settled))
        } else {
            settled
        }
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

    /// Whether `own`, a type of this method, is `target` in a class that gives
    /// this one's parameters the types in `fixed`: `Seq<T>` is a `Seq<int>` in
    /// `class Nums(Seq[int])`.
    fn is_fixed_type(
        &self,
        own: TypeId,
        target: TypeId,
        fixed: &HashMap<Symbol, TypeId>,
        scope: &RenderScope,
    ) -> bool {
        let mut mentioned = HashSet::new();
        crate::generic_bindings::collect_type_param_occurrences(self.mir, own, &mut mentioned);
        let bindings =
            CalleeTypeParamBindings::stated(fixed.iter().map(|(param, ty)| (*param, *ty)));
        !mentioned.is_empty()
            && mentioned.iter().all(|param| scope.spells(*param))
            && crate::generic_bindings::substituted_type_id_interning(self.mir, own, &bindings)
                == Some(target)
    }

    /// `value` at the type `ty`, which is its own type once the class of the
    /// instance is known: only a `Seq<int>` holds a `Nums`, so there `T` is
    /// `int`, and rustc has to be told.
    fn at_fixed_type(&self, value: &str, ty: TypeId) -> Result<String, EmitError> {
        Ok(format!(
            "<dyn ::std::any::Any>::downcast_ref::<{}>(&{value}).cloned().expect(\"the class fixes the type\")",
            self.rendered_type(ty)?
        ))
    }
}

/// A class below that of a method, as the method forwards to its override.
struct ForwardedClass {
    /// Its type arguments, as `<A, B>` or nothing.
    generics: String,
    /// How the types of the override follow from those of the method.
    types: OverrideTypes,
}

/// How the types of an override follow from those of the method it overrides.
struct OverrideTypes {
    /// The type here of each type parameter the override may name.
    substitution: HashMap<Symbol, TypeId>,
    /// The type that the override's class gives each parameter it fixes of the
    /// class here.
    fixed: HashMap<Symbol, TypeId>,
}
