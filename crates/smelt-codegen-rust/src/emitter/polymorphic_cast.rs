//! Casts between the classes of a polymorphic hierarchy
//! (`crate::class_polymorphism`): an upcast re-views the same shared cell, a
//! downcast checks the cell's concrete class.

use super::coercion::{Argument, Held, Passing, Wanted, Wrapped};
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

/// An override a method of a polymorphic class forwards to.
struct Override {
    /// The class whose instances it answers for.
    concrete: Symbol,
    /// The override.
    implementation: FuncId,
    /// The type arguments of that class, as written after its name.
    generics: String,
    /// How the types of the override follow from those of the method that
    /// forwards.
    types: OverrideTypes,
    /// How the call is passed on.
    forward: OverrideForward,
}

/// How a call is passed on to an override.
struct OverrideForward {
    /// The arguments.
    arguments: ForwardedArguments,
    /// The type the override answers.
    answer: TypeId,
    /// Whether that is this method's own return type in the override's class.
    is_answer_fixed: bool,
    /// Whether the override can throw.
    throws: bool,
}

/// The arguments of a call that is passed on to an override.
enum ForwardedArguments {
    /// Each parameter for the one in its place.
    Each(Vec<ForwardedArgument>),
    /// One of the two methods collects arguments where the other takes them one
    /// by one: the call is the one a function at another function type makes.
    Adapted(AdaptedArguments),
}

/// The arguments of a call passed on as an adapter passes them.
struct AdaptedArguments {
    /// The parameters the call has an argument for.
    given: Vec<GivenParameter>,
    /// The type of this method bound to its receiver, with those parameters.
    abi: smelt_hir::FunctionType,
    /// The arguments of the override.
    arguments: Vec<Argument>,
}

/// A parameter an adapted call hands over.
struct GivenParameter {
    /// The parameter.
    local: LocalId,
    /// Its type.
    own: TypeId,
    /// The type it crosses at: erased where the override fixes a type parameter
    /// of this class (`T` where it takes `number`), which is that type only at
    /// run time.
    crossing: TypeId,
}

/// How an argument reaches an override.
enum ForwardedArgument {
    /// The parameter itself.
    Same(LocalId),
    /// The parameter, converted between the two declared types.
    Converted {
        /// The parameter.
        local: LocalId,
        /// Its type.
        own: TypeId,
        /// The type the override takes.
        target: TypeId,
    },
    /// The parameter, erased and recovered at the type the override takes.
    Recovered {
        /// The parameter.
        local: LocalId,
        /// The type the override takes.
        target: TypeId,
    },
    /// The parameter, whose type is the one the override takes in the
    /// override's class.
    Fixed {
        /// The parameter.
        local: LocalId,
        /// The type the override takes.
        target: TypeId,
    },
    /// What a parameter without an argument has.
    Missing(TypeId),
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
        let may_be_view = crate::class_widening::handle_may_be_view(self.mir, self.context, source);
        if may_be_view && !value.is_trivial_place() {
            // The handle is asked for its view first, so it is made once.
            let bound = RustExpr::path("smelt_upcast");
            return Ok(format!(
                "{{ let smelt_upcast = {}; {} }}",
                value.delimited(),
                self.upcast_cell_text(&bound, source, target)?
            ));
        }
        let held = crate::structural_views::cases::held_by(self.mir, self.context, from, value);
        let direct = if self.context.is_polymorphic_class(from) {
            format!("{}.{method}()", held.tight())
        } else {
            held.into_string()
        };
        Ok(if may_be_view {
            format!(
                "match {}.smelt_view() {{ Some(smelt_view) => smelt_view.{method}(), None => {direct} }}",
                value.tight()
            )
        } else {
            direct
        })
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
            let cell = crate::record_cell::cell_type(&self.type_rust_name(*concrete)?, &generics);
            body.push_str(&format!(
                "let smelt_any = match smelt_any.downcast::<{cell}>() {{ Ok(smelt_cell) => return Some({constructor}(smelt_cell)), Err(smelt_other) => smelt_other }}; "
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
    /// owner's, or at each the program gives it ([`Self::forwarded_classes`]).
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
        let method_name = self.method_rust_name(method)?;
        let of_views = self
            .method_impl_owner()
            .is_some_and(|owner| self.runs_on_views(owner, self.function));
        let mut arms = String::new();
        let mut view_arms = String::new();
        for found in self.overrides(given_count)? {
            let Override {
                concrete,
                implementation,
                generics,
                types,
                forward,
            } = &found;
            let concrete_type = self.type_rust_name(*concrete)?;
            let turbofish = if generics.is_empty() {
                String::new()
            } else {
                format!("::{generics}")
            };
            // The override answers for the absent values this method was told.
            let absences = match self.function_by_id(*implementation) {
                Some(target) => {
                    let given: Vec<_> = target
                        .type_params
                        .iter()
                        .map(|param| types.substitution.get(&param.name).copied())
                        .collect();
                    self.absence_turbofish(target, &given, target.params.len())?
                }
                None => String::new(),
            };
            let answer = self.write_override_forward(
                forward,
                false,
                &format!("{concrete_type}{turbofish}(smelt_cell).{method_name}{absences}"),
            )?;
            arms.push_str(&format!(
                "        let smelt_any = match smelt_any.downcast::<{record_cell}>() {{ Ok(smelt_cell) => return {answer}, Err(smelt_other) => smelt_other }};\n",
                record_cell = crate::record_cell::cell_type(&concrete_type, generics)
            ));
            if of_views && self.is_below_of_one_type(*concrete) {
                let answer_of_object = self.write_override_forward(
                    forward,
                    true,
                    &format!("{concrete_type}(smelt_cell).{method_name}{absences}"),
                )?;
                view_arms.push_str(&format!(
                    "        if let Ok(smelt_cell) = ::std::rc::Rc::clone(&smelt_own).downcast::<{object_cell}>() {{ return {answer_of_object}; }}\n",
                    object_cell = crate::record_cell::cell_type(&concrete_type, "")
                ));
            } else if of_views {
                let answer_of_view = self.write_override_forward(
                    forward,
                    false,
                    &format!("smelt_handle.{method_name}{absences}"),
                )?;
                view_arms.push_str(&format!(
                    "        if let Some(smelt_handle) = smelt_own.downcast_ref::<{concrete_type}{generics}>() {{ return {answer_of_view}; }}\n"
                ));
            }
        }
        if arms.is_empty() {
            return Ok(String::new());
        }
        // A view has its object as one of the object's own class.
        let through_view = if of_views {
            format!(
                "    if let Some(smelt_view) = self.smelt_view() {{\n        let smelt_own = smelt_view.{}();\n{view_arms}    }}\n",
                crate::class_widening::overrides::OWN_CLASS
            )
        } else {
            String::new()
        };
        Ok(format!(
            "{through_view}    {{\n        let smelt_any = self.0.clone().smelt_any();\n{arms}        let _ = smelt_any;\n    }}\n"
        ))
    }

    /// What the forwards of [`Self::override_dispatch_prologue`] move; `None`
    /// when one of them passes a value through the erased boundary.
    pub(super) fn override_moves(&self) -> Result<Option<Vec<(TypeId, TypeId)>>, EmitError> {
        let mut moves = Vec::new();
        for found in self.overrides(None)? {
            let each = match &found.forward.arguments {
                ForwardedArguments::Each(arguments) => arguments.as_slice(),
                ForwardedArguments::Adapted(adapted) => {
                    if self.adapted_arguments_need(adapted)? {
                        return Ok(None);
                    }
                    &[]
                }
            };
            for argument in each {
                match argument {
                    ForwardedArgument::Same(_) | ForwardedArgument::Fixed { .. } => {}
                    ForwardedArgument::Converted { own, target, .. } => {
                        moves.push((*own, *target));
                    }
                    ForwardedArgument::Missing(ty) if self.default_is_typed(*ty) => {}
                    ForwardedArgument::Missing(_) | ForwardedArgument::Recovered { .. } => {
                        return Ok(None);
                    }
                }
            }
            if !found.forward.is_answer_fixed
                && self.mir.types.get(self.own_answer()) != Some(&Type::UNDEFINED)
            {
                moves.push((found.forward.answer, self.own_answer()));
            }
        }
        Ok(Some(moves))
    }

    /// Whether passing `adapted` on needs the erased runtime.
    fn adapted_arguments_need(&self, adapted: &AdaptedArguments) -> Result<bool, EmitError> {
        if adapted
            .given
            .iter()
            .any(|param| param.own != param.crossing)
        {
            return Ok(true);
        }
        for argument in &adapted.arguments {
            if self.adapter_argument_needs(argument)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The overrides [`Self::override_dispatch`] forwards to.
    fn overrides(&self, given_count: Option<usize>) -> Result<Vec<Override>, EmitError> {
        let HirOrigin::ClassMethod { method, .. } = self.function.origin else {
            return Ok(Vec::new());
        };
        // A copy emitted under another name is one specific class's body, the
        // one a `super` call or a class prototype's method names: JavaScript
        // runs exactly that body, never the receiver's override.
        if self.method_name.is_some() {
            return Ok(Vec::new());
        }
        // Every call of a Python `__init__` names its body, unless the source
        // calls it again on a finished instance.
        let called_again = self.context.initializers_called_again(self.mir);
        if crate::classes::is_python_initializer(self.mir, self.function)
            && !called_again.contains(&self.function.id)
        {
            return Ok(Vec::new());
        }
        let Some(owner) = self.method_impl_owner() else {
            return Ok(Vec::new());
        };
        if !self.context.is_polymorphic_class(owner) {
            return Ok(Vec::new());
        }
        let own_generic = !self.method_own_generics_declared().is_empty();
        let Some(owner_class) = crate::classes::find_class(self.mir, owner) else {
            return Ok(Vec::new());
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
        let polymorphic = self.context.polymorphic_classes();
        let mut overrides = Vec::new();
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
            for ForwardedClass {
                generics,
                mut types,
            } in self.forwarded_classes(owner_class, &owner_param_idents, concrete)?
            {
                self.add_inherited_type_params(concrete, implementation, &mut types);
                self.add_own_type_params(implementation, &mut types);
                let Some(forward) = self.override_forward(implementation, &types, given_count)?
                else {
                    continue;
                };
                overrides.push(Override {
                    concrete,
                    implementation,
                    generics,
                    types,
                    forward,
                });
            }
        }
        Ok(overrides)
    }
}

impl FunctionEmitter<'_> {
    /// The class `concrete` below `owner`, as a method of `owner` forwards to
    /// its override.
    ///
    /// Its type arguments follow from `owner`'s ([`descendant_binding`]). One fixing
    /// the owner's parameters (`Sub extends Base<string>`) is forwarded to all
    /// the same: the forward converts each argument and the answer between the
    /// two signatures ([`Self::write_override_forward`]). One that bounds a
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

    /// Adds to `types` what the type parameters of the class that declares
    /// `implementation` stand for, where `concrete` inherits it.
    fn add_inherited_type_params(
        &self,
        concrete: Symbol,
        implementation: FuncId,
        types: &mut OverrideTypes,
    ) {
        let Some(HirOrigin::ClassMethod { class, .. }) = self
            .function_by_id(implementation)
            .map(|target| &target.origin)
        else {
            return;
        };
        if *class == concrete {
            return;
        }
        let bindings = CalleeTypeParamBindings::stated(
            types.substitution.iter().map(|(param, ty)| (*param, *ty)),
        );
        let inherited = crate::classes::inherited_type_substitution(self.mir, concrete, *class);
        types
            .substitution
            .extend(inherited.into_iter().map(|(param, ty)| {
                let here =
                    crate::generic_bindings::substituted_type_id_interning(self.mir, ty, &bindings);
                (param, here.unwrap_or(ty))
            }));
    }

    /// Adds to `types` what the type parameters of the method `implementation`
    /// itself stand for.
    ///
    /// They are its own symbols (`Expr.accept<R>` and `Num.accept<R>` declare two
    /// `R`s); an override is checked against the overridden signature position
    /// by position, so inside a forward the override's `R` is the owner's.
    /// Without this the forward saw `Visitor<R>` and `Visitor<R'>` as different
    /// types and round-tripped the argument through the erased boundary, which
    /// a record of closures does not survive (`visitNum` came back "not a
    /// function").
    fn add_own_type_params(&self, implementation: FuncId, types: &mut OverrideTypes) {
        let Some(target) = self.function_by_id(implementation) else {
            return;
        };
        for (target_param, own_param) in target.type_params.iter().zip(&self.function.type_params) {
            if let Some(own_ty) = self.existing_type_id(Type::TypeParam {
                name: own_param.name,
            }) {
                types.substitution.insert(target_param.name, own_ty);
            }
        }
    }

    /// How this method's own arguments reach the override `implementation`, whose
    /// types follow from `types`; `None` when the two ABIs
    /// cannot meet (one takes a parameter by mutable reference the other takes
    /// by value, or only the override can throw).
    ///
    /// JavaScript passes arguments by position: an argument the override does
    /// not declare is dropped, a parameter it adds takes its default. With a
    /// `given_count` the call has only that many.
    fn override_forward(
        &self,
        implementation: FuncId,
        types: &OverrideTypes,
        given_count: Option<usize>,
    ) -> Result<Option<OverrideForward>, EmitError> {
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
        let throws = self.call_is_throwing(target);
        if throws && !self.call_is_throwing(self.function) {
            return Ok(None);
        }
        let declared = self.function.params.get(1..).unwrap_or_default();
        let own_params = given_count
            .and_then(|given| declared.get(..given))
            .unwrap_or(declared);
        let arguments = if target.rest == self.function.rest {
            self.forwarded_arguments(target, own_params, (types, &in_owner_scope))?
                .map(ForwardedArguments::Each)
        } else {
            self.adapted_arguments(target, own_params, &in_owner_scope)?
                .map(ForwardedArguments::Adapted)
        };
        let Some(arguments) = arguments else {
            return Ok(None);
        };
        let answer = self.answered_type(target, in_owner_scope(target.return_ty));
        let own_answer = self.own_answer();
        Ok(Some(OverrideForward {
            arguments,
            answer,
            is_answer_fixed: answer != own_answer
                && self.is_fixed_type(own_answer, answer, &types.fixed),
            throws,
        }))
    }

    /// How `own_params` of this method reach the parameters of `target` in the
    /// same places, whose types `in_owner_scope` spells here; `None` where only
    /// one of the two takes a parameter by mutable reference.
    fn forwarded_arguments(
        &self,
        target: &MirFunction,
        own_params: &[LocalId],
        (types, in_owner_scope): (&OverrideTypes, &dyn Fn(TypeId) -> TypeId),
    ) -> Result<Option<Vec<ForwardedArgument>>, EmitError> {
        let mut arguments = Vec::new();
        for (index, param) in target.params.iter().skip(1).enumerate() {
            let target_ty = in_owner_scope(self.function_local_decl(target, *param)?.ty);
            let target_mut = self.parameter_needs_mutable_reference_in(target, *param);
            let Some(own) = own_params.get(index).copied() else {
                if target_mut {
                    return Ok(None);
                }
                arguments.push(ForwardedArgument::Missing(target_ty));
                continue;
            };
            if self.parameter_needs_mutable_reference_in(self.function, own) != target_mut {
                return Ok(None);
            }
            arguments.push(self.forwarded_argument(own, target_ty, target_mut, &types.fixed)?);
        }
        Ok(Some(arguments))
    }

    /// How `own_params` of this method reach `target`, where only one of the two
    /// collects arguments; `None` where either takes one by mutable reference.
    fn adapted_arguments(
        &self,
        target: &MirFunction,
        own_params: &[LocalId],
        in_owner_scope: &dyn Fn(TypeId) -> TypeId,
    ) -> Result<Option<AdaptedArguments>, EmitError> {
        let taken_locals = target.params.get(1..).unwrap_or_default();
        let lends = |function: &MirFunction, params: &[LocalId]| {
            params
                .iter()
                .any(|param| self.parameter_needs_mutable_reference_in(function, *param))
        };
        if lends(target, taken_locals) || lends(self.function, own_params) {
            return Ok(None);
        }
        let taken = self.receiver_bound_type(target)?;
        let taken_params: Vec<TypeId> = taken.params.iter().map(|ty| in_owner_scope(*ty)).collect();
        let mut abi = self.receiver_bound_type(self.function)?;
        abi.params.truncate(own_params.len());
        let mentioned = |params: &[TypeId]| {
            let mut found = HashSet::new();
            for ty in params {
                crate::generic_bindings::collect_type_param_occurrences(self.mir, *ty, &mut found);
            }
            found
        };
        let kept = mentioned(&taken_params);
        let unknown = self.mir.types.intern_late(Type::Unknown);
        let erased = CalleeTypeParamBindings::stated(
            mentioned(&abi.params)
                .into_iter()
                .filter(|param| !kept.contains(param))
                .map(|param| (param, unknown)),
        );
        let given: Vec<GivenParameter> = own_params
            .iter()
            .zip(&abi.params)
            .map(|(local, own)| GivenParameter {
                local: *local,
                own: *own,
                crossing: crate::generic_bindings::substituted_type_id_interning(
                    self.mir, *own, &erased,
                )
                .unwrap_or(*own),
            })
            .collect();
        let wrapped = Wrapped {
            abi: &taken,
            params: &taken_params,
            held: Held::Written,
        };
        let arguments = self
            .adapter_plan(wrapped, &adapted_call(&abi, &given))?
            .arguments;
        Ok(Some(AdaptedArguments {
            given,
            abi,
            arguments,
        }))
    }

    /// How the parameter `own` of this method reaches one of type `target`, which
    /// `is_mutable` says is a mutable reference, in a class that gives this one's
    /// parameters the types in `fixed`.
    fn forwarded_argument(
        &self,
        own: LocalId,
        target: TypeId,
        is_mutable: bool,
        fixed: &HashMap<Symbol, TypeId>,
    ) -> Result<ForwardedArgument, EmitError> {
        let own_ty = self.function_local_decl(self.function, own)?.ty;
        if own_ty == target
            || is_mutable
            || matches!(self.mir.types.get(own_ty), Some(Type::Function(_)))
        {
            return Ok(ForwardedArgument::Same(own));
        }
        if self.is_fixed_type(own_ty, target, fixed) {
            return Ok(ForwardedArgument::Fixed { local: own, target });
        }
        let mut mentioned = HashSet::new();
        crate::generic_bindings::collect_type_param_occurrences(self.mir, own_ty, &mut mentioned);
        let scope = self.render_scope();
        // A value typed at the owner's own parameters (`x: T` where the
        // override takes `string`) is that type only at run time: it crosses
        // as an erased value and is recovered at the override's type.
        let is_recovered = self.downcast(own_ty, target).is_none()
            && mentioned.iter().any(|param| scope.spells(*param));
        Ok(if is_recovered {
            ForwardedArgument::Recovered { local: own, target }
        } else {
            ForwardedArgument::Converted {
                local: own,
                own: own_ty,
                target,
            }
        })
    }

    /// Whether `concrete`, a class below that of this method, is of one type only.
    fn is_below_of_one_type(&self, concrete: Symbol) -> bool {
        self.method_impl_owner()
            .and_then(|owner| crate::classes::find_class(self.mir, owner))
            .is_some_and(|owner| {
                crate::class_widening::overrides::is_of_one_type(
                    self.mir,
                    self.context,
                    owner,
                    concrete,
                )
            })
    }

    /// The call of `callee`, the receiver-bound path of an override, that
    /// `forward` describes, with its answer at this method's return type. `of_view`
    /// where this method runs on a view of the object: a type that the class of the
    /// object fixes is then not the one this method has.
    fn write_override_forward(
        &self,
        forward: &OverrideForward,
        of_view: bool,
        callee: &str,
    ) -> Result<String, EmitError> {
        let scope = self.render_scope();
        let mut bound = String::new();
        let each = match &forward.arguments {
            ForwardedArguments::Each(arguments) => arguments.as_slice(),
            ForwardedArguments::Adapted(_) => &[],
        };
        let mut args = each
            .iter()
            .map(|argument| {
                Ok(match argument {
                    ForwardedArgument::Same(local) => self.local_name(*local)?.into_owned(),
                    ForwardedArgument::Missing(target) => {
                        self.missing_argument_value(*target)?.into_string()
                    }
                    ForwardedArgument::Fixed { local, target } if !of_view => {
                        let name = RustExpr::path(self.local_name(*local)?.into_owned());
                        self.at_fixed_type(&name.cloned_value(), *target)?
                    }
                    ForwardedArgument::Fixed { local, target }
                    | ForwardedArgument::Recovered { local, target } => {
                        let name = RustExpr::path(self.local_name(*local)?.into_owned());
                        let erased = RustExpr::atom(format!(
                            "IntoSmeltUnknown::into_smelt_unknown({})",
                            name.cloned_value().delimited()
                        ));
                        self.extract_rendered(&erased, *target, &scope)?
                            .into_string()
                    }
                    ForwardedArgument::Converted { local, own, target } => {
                        let name = RustExpr::path(self.local_name(*local)?.into_owned());
                        self.rendered_at_type(&name, *own, *target, &scope)?
                            .into_string()
                    }
                })
            })
            .collect::<Result<Vec<_>, EmitError>>()?;
        if let ForwardedArguments::Adapted(adapted) = &forward.arguments {
            for (index, param) in adapted.given.iter().enumerate() {
                let name = self.local_name(param.local)?;
                let own = if self.local_binding_is_borrowed(&Place::Local(param.local))? {
                    RustExpr::reference(name.as_ref())
                } else {
                    RustExpr::path(name.as_ref())
                }
                .cloned_value();
                let value = if param.own == param.crossing {
                    own
                } else {
                    self.rendered_at_type(&own, param.own, param.crossing, &scope)?
                };
                // The binding stands for the adapter's parameter, so it is what
                // the adapter would be given.
                let given = match self.parameter_passed(&adapted.abi, index, param.crossing) {
                    Passing::Value | Passing::Arguments => value,
                    Passing::Shared => value.lent(),
                    Passing::Mutable => RustExpr::loose(format!("&mut {}", value.tight())),
                };
                bound.push_str(&format!("let smelt_arg{index} = {}; ", given.delimited()));
            }
            let wanted = adapted_call(&adapted.abi, &adapted.given);
            for argument in &adapted.arguments {
                args.push(self.write_adapter_argument(argument, &wanted, &scope)?);
            }
        }
        let call = format!(
            "{callee}({}){}",
            args.join(", "),
            if forward.throws { "?" } else { "" }
        );
        let own_answer = self.own_answer();
        let answer = if forward.answer == own_answer {
            call
        } else if self.mir.types.get(own_answer) == Some(&Type::UNDEFINED) {
            format!("{{ let _ = {call}; }}")
        } else if forward.is_answer_fixed && !of_view {
            self.at_fixed_type(&RustExpr::atom(call), own_answer)?
        } else {
            self.rendered_at_type(&RustExpr::atom(call), forward.answer, own_answer, &scope)?
                .into_string()
        };
        let value = if self.call_is_throwing(self.function) {
            format!("Ok({answer})")
        } else {
            answer
        };
        Ok(if bound.is_empty() {
            value
        } else {
            format!("{{ {bound}{value} }}")
        })
    }

    /// What a call of this method answers.
    pub(super) fn own_answer(&self) -> TypeId {
        self.answered_type(self.function, self.function.return_ty)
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
    ) -> Result<smelt_hir::FunctionType, EmitError> {
        let params = method.params.get(1..).unwrap_or_default();
        let types = params
            .iter()
            .map(|param| Ok(self.function_local_decl(method, *param)?.ty))
            .collect::<Result<_, EmitError>>()?;
        Ok(smelt_hir::FunctionType {
            rest: method.rest.and_then(|rest| rest.checked_sub(1)),
            required_params: method
                .required_params
                .map(|required| required.min(params.len())),
            is_async: method.is_async,
            may_throw: self.call_is_throwing(method),
            ..smelt_hir::FunctionType::new(types, method.return_ty)
        })
    }

    /// Whether `own`, a type of this method, is `target` in a class that gives
    /// this one's parameters the types in `fixed`: `Seq<T>` is a `Seq<int>` in
    /// `class Nums(Seq[int])`.
    fn is_fixed_type(&self, own: TypeId, target: TypeId, fixed: &HashMap<Symbol, TypeId>) -> bool {
        let scope = self.render_scope();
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
    fn at_fixed_type(&self, value: &RustExpr, ty: TypeId) -> Result<String, EmitError> {
        Ok(format!(
            "<dyn ::std::any::Any>::downcast_ref::<{}>({}).cloned().expect(\"the class fixes the type\")",
            self.rendered_type(ty)?,
            value.looked_at().delimited()
        ))
    }
}

/// The call of a method of type `abi` that hands over `given`, as an adapter of
/// that type makes it.
fn adapted_call<'a>(abi: &'a smelt_hir::FunctionType, given: &[GivenParameter]) -> Wanted<'a> {
    Wanted {
        abi,
        params: given.iter().map(|param| param.crossing).collect(),
        result: abi.return_ty,
        answered_union: None,
        lasts_one_call: false,
        takes_vector: false,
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
